import 'dart:async';
import 'dart:io';
import 'dart:math' as math;

import 'package:file_selector/file_selector.dart';
import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show ScrollDirection;
import 'package:flutter/services.dart';

import '../support/assistant_draft.dart';
import '../support/composer_text_controller.dart';
import '../support/host_platform.dart';
import '../support/or_scroll_behavior.dart';
import '../support/web_keyboard_inset.dart';
import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import 'assistant_controller.dart';
import 'assistant_models.dart';
import 'assistant_settings.dart';
import 'assistant_settings_dialog.dart';
import 'assistant_workspace_dialog.dart';
import '../support/file_name.dart';
import '../widgets/or_widgets.dart';

/// The right-hand assistant surface: connection state, workspace and model
/// choices, the transcript, permission prompts, and the composer.
class AssistantPanel extends StatefulWidget {
  const AssistantPanel({
    super.key,
    required this.controller,
    this.compact = false,
  });

  final AssistantController controller;
  final bool compact;

  @override
  State<AssistantPanel> createState() => _AssistantPanelState();
}

class _AssistantPanelState extends State<AssistantPanel> {
  final _input = ComposerTextEditingController();
  final _scroll = ScrollController();
  final _focus = FocusNode();
  final _draftStore = assistantDraftStore();
  String _draftSessionId = '';
  bool _autoStarted = false;
  bool _followLatest = true;
  String _scrollSessionId = '';
  final Map<String, double> _sessionOffsets = {};
  bool _restoringScroll = false;
  Timer? _draftWriteTimer;
  String? _pendingDraftSessionId;
  final ValueNotifier<bool> _inputHasText = ValueNotifier<bool>(false);
  bool _scrollToEndScheduled = false;
  double _lastWebInset = 0;
  final ValueNotifier<int> _transcriptRevision = ValueNotifier(0);
  final Map<String, ({int fingerprint, Widget widget})> _entryWidgetCache = {};
  int _uiSignature = 0;

  AssistantController get controller => widget.controller;

  @override
  void initState() {
    super.initState();
    controller.addListener(_onChanged);
    _input.addListener(_onInputChanged);
    _lastWebInset = webKeyboardOverlayInset.value;
    webKeyboardOverlayInset.addListener(_onWebInsetChanged);
    _scroll.addListener(_onScroll);
    _scrollSessionId = controller.activeSessionId;
    _uiSignature = _computeUiSignature();
    unawaited(controller.initialize());
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      if (_autoStarted) return;
      _autoStarted = true;
      if (controller.state == AssistantConnectionState.idle) {
        unawaited(controller.connect());
      }
    });
  }

  @override
  void dispose() {
    _flushDraftWrite();
    controller.removeListener(_onChanged);
    _transcriptRevision.dispose();
    webKeyboardOverlayInset.removeListener(_onWebInsetChanged);
    _inputHasText.dispose();
    _input.dispose();
    _scroll.dispose();
    _focus.dispose();
    super.dispose();
  }

  int _computeUiSignature() {
    final contextInfo = controller.context;
    final usage = controller.tokenUsage;
    final permission = controller.pendingPermission;
    final sessions = controller.sessions;
    final active = sessions.where((session) => session.active).firstOrNull;
    return Object.hashAll([
      controller.state,
      controller.busy,
      controller.settingsReady,
      controller.errorMessage,
      controller.errorHint,
      permission?.id,
      permission?.title,
      sessions.length,
      controller.activeSessionId,
      controller.activeSessionName,
      active?.name,
      active?.offline,
      active?.busy,
      active?.status,
      controller.selectedModel,
      controller.selectedReasoning,
      Object.hashAll(
        controller.modelChoices.map(
          (choice) =>
              Object.hash(choice.value, choice.name, choice.description),
        ),
      ),
      Object.hashAll(
        controller.reasoningChoices.map(
          (choice) => Object.hash(choice.value, choice.name),
        ),
      ),
      controller.workspace,
      controller.selectionError,
      controller.usageSize,
      controller.usageUsed,
      contextInfo.clipId,
      contextInfo.clipLabel,
      contextInfo.trackKind,
      contextInfo.playheadSeconds,
      usage.inputTokens,
      usage.outputTokens,
      usage.totalTokens,
      usage.thoughtTokens,
      usage.cachedReadTokens,
      usage.cachedWriteTokens,
      controller.canSend,
      controller.entries.isEmpty,
      controller.entries.length,
    ]);
  }

  void _onChanged() {
    if (!mounted) return;
    _restoreDraftForActiveSession();
    _handleSessionScrollChange();
    final follow = _followLatest;
    // Streaming mutates the last entry dozens of times a second. Rebuilding
    // only the transcript for those updates keeps the header, selectors and
    // composer out of the hot path; structural or connection changes still
    // rebuild the whole panel.
    _transcriptRevision.value++;
    final signature = _computeUiSignature();
    if (signature != _uiSignature) {
      _uiSignature = signature;
      setState(() {});
    }
    if (follow) _scrollToEnd();
  }

  void _onScroll() {
    if (!_scroll.hasClients || _restoringScroll) return;
    final position = _scroll.position;
    final atBottom = position.maxScrollExtent - position.pixels < 48;
    if (atBottom != _followLatest) {
      setState(() => _followLatest = atBottom);
    }
    final session = controller.activeSessionId;
    if (session.isNotEmpty) {
      _sessionOffsets[session] = position.pixels;
    }
  }

  /// Saves the outgoing session's offset and decides whether the incoming
  /// session should start at its own remembered place or follow the latest
  /// output.
  void _handleSessionScrollChange() {
    final session = controller.activeSessionId;
    if (session.isEmpty || session == _scrollSessionId) return;
    if (_scrollSessionId.isEmpty) {
      _scrollSessionId = session;
      return;
    }
    if (_scroll.hasClients) {
      _sessionOffsets[_scrollSessionId] = _scroll.position.pixels;
    }
    final previous = _scrollSessionId;
    _scrollSessionId = session;
    _entryWidgetCache.clear();
    final saved = _sessionOffsets[session];
    _followLatest = saved == null;
    if (saved != null) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted || !_scroll.hasClients || _scrollSessionId != session) {
          return;
        }
        _restoringScroll = true;
        final target = saved.clamp(0.0, _scroll.position.maxScrollExtent);
        _scroll.jumpTo(target);
        _restoringScroll = false;
      });
    } else if (previous.isNotEmpty) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted || !_scroll.hasClients || _scrollSessionId != session) {
          return;
        }
        _scroll.jumpTo(_scroll.position.maxScrollExtent);
      });
    }
  }

  void _writeDraft(String sessionId, String text) {
    if (text.isEmpty) {
      _draftStore.clear(sessionId);
    } else {
      _draftStore.write(sessionId, text);
    }
  }

  void _flushDraftWrite() {
    _draftWriteTimer?.cancel();
    _draftWriteTimer = null;
    final sessionId = _pendingDraftSessionId;
    _pendingDraftSessionId = null;
    if (sessionId != null && sessionId.isNotEmpty) {
      _writeDraft(sessionId, _input.text);
    }
  }

  void _onInputChanged() {
    // Persist the prompt draft per session (web: localStorage) so a sudden
    // refresh does not lose what is being typed in the composer. Writing on
    // every keystroke blocked the UI thread in localStorage; debounce it and
    // only rebuild when the send button's enabled state actually changes.
    final sessionId = controller.activeSessionId;
    final hasText = _input.text.trim().isNotEmpty;
    if (sessionId.isNotEmpty) {
      _pendingDraftSessionId = sessionId;
      _draftWriteTimer?.cancel();
      _draftWriteTimer = Timer(const Duration(milliseconds: 220), () {
        _draftWriteTimer = null;
        final pending = _pendingDraftSessionId;
        _pendingDraftSessionId = null;
        if (pending != null && pending.isNotEmpty) {
          _writeDraft(pending, _input.text);
        }
      });
    }
    if (hasText != _inputHasText.value) {
      _inputHasText.value = hasText;
    }
  }

  /// When the keyboard or Gboard's suggestion row grows, the transcript loses
  /// height from the bottom. Keep the latest message above the composer for a
  /// reader who was already following the end, without touching focus/IME.
  void _onWebInsetChanged() {
    final next = webKeyboardOverlayInset.value;
    final grew = next > _lastWebInset + 0.5;
    _lastWebInset = next;
    if (!grew || !_followLatest) return;
    _scrollToEnd();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !_followLatest) return;
      _scrollToEnd();
    });
  }

  /// Restores the saved draft when the active session changes.
  void _restoreDraftForActiveSession() {
    final sessionId = controller.activeSessionId;
    if (sessionId.isEmpty || _draftSessionId == sessionId) return;
    final switched = _draftSessionId.isNotEmpty;
    _draftSessionId = sessionId;
    // A different session is not an echo of the one just submitted. The very
    // first id (empty -> session) is just a late connection, not a switch.
    if (switched) _input.endEchoGuard();
    final saved = _draftStore.read(sessionId);
    if (saved != null && saved.isNotEmpty && _input.text.isEmpty) {
      _input.text = saved;
    }
  }

  void _scrollToEnd() {
    // Jump on the next layout rather than starting a new animation per token:
    // continuous streaming restarted the 120 ms animation before it could land,
    // so the view never reached the bottom and the scroll listener concluded
    // the user had scrolled away. Coalesce several tokens arriving in one
    // frame into a single jump.
    if (_scrollToEndScheduled) return;
    _scrollToEndScheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _scrollToEndScheduled = false;
      if (!mounted || !_scroll.hasClients || !_followLatest) return;
      final target = _scroll.position.maxScrollExtent;
      if ((target - _scroll.position.pixels).abs() < 1) return;
      _restoringScroll = true;
      _scroll.jumpTo(target);
      _restoringScroll = false;
      // A lazily built new entry can extend the bottom after this jump;
      // one more frame settles on the true bottom.
      if (!_scrollToEndScheduled) _scrollToEnd();
    });
  }

  void _jumpToLatest() {
    if (!_scroll.hasClients) return;
    _restoringScroll = true;
    _scroll.jumpTo(_scroll.position.maxScrollExtent);
    _restoringScroll = false;
    if (!_followLatest) setState(() => _followLatest = true);
    _scrollToEnd();
  }

  bool _onScrollNotification(ScrollNotification notification) {
    if (notification.metrics.axis != Axis.vertical) return false;
    // Only the transcript's own scroll notifications count; nested editors and
    // tool output keep their gestures.
    if (notification.depth != 0) return false;
    final atBottom =
        notification.metrics.maxScrollExtent - notification.metrics.pixels < 48;
    if (notification is UserScrollNotification &&
        notification.direction != ScrollDirection.idle) {
      final away = notification.direction == ScrollDirection.forward;
      if (away && _followLatest) {
        setState(() => _followLatest = false);
      } else if (!away && atBottom && !_followLatest) {
        setState(() => _followLatest = true);
      }
    } else if (!_followLatest && atBottom) {
      setState(() => _followLatest = true);
    }
    return false;
  }

  Future<void> _send() async {
    final text = _input.text;
    if (text.trim().isEmpty || !controller.canSend) return;
    // Clear immediately with an explicit empty TextEditingValue (no composing
    // range): `clear()` keeps the platform editing state on some
    // Android/Flutter Web IMEs, and the word reappears on the next frame.
    // `clearSubmitted` additionally arms a short echo guard so the IME or the
    // DOM cannot write the sent sentence back into the empty field.
    _draftWriteTimer?.cancel();
    _draftWriteTimer = null;
    _pendingDraftSessionId = null;
    _input.clearSubmitted(text);
    if (_inputHasText.value) _inputHasText.value = false;
    final sessionId = controller.activeSessionId;
    if (sessionId.isNotEmpty) _writeDraft(sessionId, '');
    _dismissKeyboardAfterSend();
    final sent = await controller.send(text);
    if (!sent) {
      // Nothing left the device: put the text back so nothing is lost.
      if (mounted && _input.text.trim().isEmpty) {
        _input.restoreRefused(text);
      }
      return;
    }
  }

  /// On the web, closes the soft keyboard and reconciles the keyboard
  /// geometry after a prompt was sent.
  ///
  /// The keyboard would otherwise stay up (Enter/Done on the soft keyboard
  /// inserts into the multi-line field rather than leaving it) and, worse, on
  /// Android Chrome the layout can remain lifted after the keyboard closes:
  /// clearing the field mid-composition races the browser, the keyboard
  /// disappears without the engine's cached `viewInsets` / page offset being
  /// recomputed. Unfocusing closes the IME connection deterministically, and
  /// the page script's reconciliation re-measures the viewport right away and
  /// again once the keyboard has finished hiding.
  void _dismissKeyboardAfterSend() {
    if (!kIsWeb) return;
    if (_focus.hasFocus) _focus.unfocus();
    reconcileWebKeyboardGeometry();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      reconcileWebKeyboardGeometry();
    });
    // The keyboard hide animation settles later; reconcile once more.
    Future<void>.delayed(const Duration(milliseconds: 320), () {
      if (!mounted) return;
      reconcileWebKeyboardGeometry();
    });
  }

  Future<void> _retryEntry(AssistantEntry entry) async {
    if (entry.retryText.isEmpty || !controller.canSend) return;
    _input.value = TextEditingValue(
      text: entry.retryText,
      selection: TextSelection.collapsed(offset: entry.retryText.length),
      composing: TextRange.empty,
    );
    _inputHasText.value = true;
    await _send();
  }

  Future<void> _pickModel() async {
    final models = controller.modelChoices;
    if (models.isEmpty ||
        controller.sessions.any((s) => s.active && s.offline)) {
      return;
    }
    final chosen = await showDialog<String>(
      context: context,
      builder: (dialogContext) => _ChoiceDialog(
        title: 'Choose model',
        icon: Icons.memory,
        choices: models,
        selectedValue: controller.selectedModel,
        showIdentity: true,
      ),
    );
    if (chosen == null || chosen == controller.selectedModel) return;
    await controller.setModel(chosen);
  }

  Future<void> _pickReasoning() async {
    final choices = controller.reasoningChoices;
    if (choices.isEmpty ||
        controller.sessions.any((s) => s.active && s.offline)) {
      return;
    }
    final chosen = await showDialog<String>(
      context: context,
      builder: (dialogContext) => _ChoiceDialog(
        title: 'Choose reasoning level',
        icon: Icons.psychology_outlined,
        choices: choices,
        selectedValue: controller.selectedReasoning,
      ),
    );
    if (chosen == null || chosen == controller.selectedReasoning) return;
    await controller.setReasoning(chosen);
  }

  Future<void> _openUsageDetails() async {
    await showDialog<void>(
      context: context,
      builder: (_) => _AssistantUsageDialog(
        sessionName: controller.activeSessionName,
        usage: controller.tokenUsage,
        turns: controller.tokenUsageTurns,
        contextUsed: controller.usageSize > 0 ? controller.usageUsed : null,
        contextSize: controller.usageSize > 0 ? controller.usageSize : null,
      ),
    );
  }

  String _modelIdentityLine(AssistantModelChoice choice) =>
      assistantModelIdentityLabel(choice);

  Future<void> _pickWorkspace() async {
    if (kIsWeb) {
      final picked = await showAssistantWorkspaceDialog(
        context: context,
        controller: controller,
      );
      if (picked == null || !mounted) return;
      final saved = await controller.updateSettings(
        (current) => current.copyWith(
          workspaceMode: picked.mode,
          workspacePath: picked.path,
        ),
      );
      if (!saved && mounted) {
        OrSnackBar.show(
          context,
          controller.errorMessage ?? 'The workspace could not be changed.',
        );
      }
      return;
    }
    final path = await getDirectoryPath(
      confirmButtonText: 'Use workspace',
      initialDirectory: controller.workspace,
    );
    if (path == null || path.isEmpty) return;
    await controller.changeWorkspace(path);
  }

  String _workspaceLabel() => switch (controller.workspaceMode) {
    AssistantWorkspaceMode.agent => 'Agent workspace',
    AssistantWorkspaceMode.project => 'Project folder',
    AssistantWorkspaceMode.custom =>
      controller.workspace.isNotEmpty
          ? fileNameOf(controller.workspace)
          : 'Choose folder',
  };

  Future<void> _openSettings() async {
    await showAssistantSettingsDialog(context: context, controller: controller);
  }

  Future<void> _openSessions() async {
    await controller.refreshSessions();
    if (!mounted) return;
    await showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      backgroundColor: OrColors.backgroundRaised,
      shape: const RoundedRectangleBorder(
        borderRadius: BorderRadius.vertical(top: Radius.circular(14)),
      ),
      builder: (sheetContext) => _AssistantSessionsSheet(
        controller: controller,
        compact: widget.compact,
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    return RepaintBoundary(
      child: LayoutBuilder(
        builder: (context, constraints) {
          final shortHeight =
              constraints.hasBoundedHeight && constraints.maxHeight < 520;
          final singleRow =
              constraints.hasBoundedHeight &&
              constraints.maxHeight < 400 &&
              controller.modelChoices.isEmpty &&
              controller.selectedModel.isEmpty;
          final textScale = MediaQuery.textScalerOf(context).scale(1);
          final largeText = textScale > 1.7;
          final contextBar = _contextBar(
            context,
            shortHeight: shortHeight,
            singleRow: singleRow,
            largeText: largeText,
          );
          return Container(
            key: const ValueKey('assistant-panel'),
            color: OrColors.background,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                _header(context),
                if (largeText)
                  ConstrainedBox(
                    constraints: BoxConstraints(
                      maxHeight: constraints.hasBoundedHeight
                          ? math.min(120, constraints.maxHeight * 0.25)
                          : 140,
                    ),
                    child: SingleChildScrollView(child: contextBar),
                  )
                else
                  contextBar,
                const Divider(height: 1),
                if (controller.pendingPermission != null)
                  _PermissionCard(
                    request: controller.pendingPermission!,
                    onAnswer: (optionId) =>
                        unawaited(controller.answerPermission(optionId)),
                  ),
                Expanded(
                  child:
                      controller.state == AssistantConnectionState.idle ||
                          controller.state ==
                              AssistantConnectionState.connecting
                      ? _WaitingState(controller: controller)
                      : controller.state == AssistantConnectionState.error &&
                            controller.entries.isEmpty
                      ? _ErrorState(
                          controller: controller,
                          onRetry: () => unawaited(controller.connect()),
                          onSettings: _openSettings,
                        )
                      : controller.entries.isEmpty
                      ? _EmptyState(
                          onExample: (prompt) {
                            _input.text = prompt;
                            _focus.requestFocus();
                            setState(() {});
                          },
                        )
                      : ValueListenableBuilder<int>(
                          valueListenable: _transcriptRevision,
                          builder: (context, _, _) => _transcript(context),
                        ),
                ),
                _statusRow(context, largeText: largeText),
                KeyedSubtree(
                  key: const ValueKey('assistant-composer-slot'),
                  child: _composer(context),
                ),
              ],
            ),
          );
        },
      ),
    );
  }

  Widget _header(BuildContext context) {
    final state = controller.state;
    final label = switch (state) {
      AssistantConnectionState.ready => 'Assistant',
      AssistantConnectionState.connecting => 'Connecting',
      AssistantConnectionState.error => 'Assistant unavailable',
      AssistantConnectionState.stopped => 'Assistant stopped',
      AssistantConnectionState.idle => 'Assistant',
    };
    // A 38 px FLOOR, not a height: the panel is a Column whose middle is the
    // only flexible child, so a fixed header that outgrows its box is drawn past
    // the panel's own bottom edge. Measured 2026-12-08 on a 320x440 window at the
    // largest text setting: `A RenderFlex overflowed by 89 pixels on the bottom`
    // from this Column, because the label and the three 32 px actions needed more
    // than 38 px of height at 3.0.
    return ConstrainedBox(
      constraints: const BoxConstraints(minHeight: 38),
      child: Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: OrSpacing.x2,
          vertical: OrSpacing.x1,
        ),
        child: Row(
          children: [
            Container(
              width: 6,
              height: 6,
              decoration: BoxDecoration(
                color: assistantStateColor(state),
                shape: BoxShape.circle,
              ),
            ),
            const SizedBox(width: OrSpacing.x2),
            Expanded(
              child: Text(
                label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: const TextStyle(
                  color: OrColors.text,
                  fontSize: OrType.metadataSize,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
            _HeaderAction(
              keyName: 'assistant-new-conversation',
              icon: Icons.add_comment_outlined,
              tooltip: 'New conversation',
              onPressed: () => unawaited(controller.newConversation()),
            ),
            _HeaderAction(
              keyName: 'assistant-reconnect',
              icon: Icons.refresh,
              tooltip: 'Reconnect',
              onPressed: state == AssistantConnectionState.connecting
                  ? null
                  : () => unawaited(controller.reconnect()),
            ),
            _HeaderAction(
              keyName: 'assistant-settings',
              icon: Icons.tune,
              tooltip: 'Assistant settings',
              onPressed: _openSettings,
            ),
          ],
        ),
      ),
    );
  }

  /// Session, workspace, model and reasoning stay compact while giving the
  /// model full width on its own row. A long model name wraps instead of being
  /// ellipsized; the provider and model id sit under it so two similarly named
  /// choices cannot be confused.
  Widget _contextBar(
    BuildContext context, {
    required bool shortHeight,
    required bool singleRow,
    required bool largeText,
  }) {
    final sessions = controller.sessions;
    final active = sessions.where((session) => session.active).firstOrNull;
    final name = active?.name ?? controller.activeSessionName;
    final status = controller.busy
        ? 'working'
        : controller.state == AssistantConnectionState.ready
        ? 'ready'
        : controller.state.name;
    final count = sessions.length > 1 ? ' · ${sessions.length} sessions' : '';
    final offline = active?.offline == true;
    final models = controller.modelChoices;
    final reasoning = controller.reasoningChoices;
    final selectedModelChoice = controller.selectedModelChoice;
    final selectedReasoningChoice = controller.selectedReasoningChoice;
    final modelLabel =
        selectedModelChoice?.name ??
        (controller.selectedModel.isEmpty
            ? 'Model'
            : assistantModelIdentity(controller.selectedModel).modelId);
    final identityLine = selectedModelChoice == null
        ? ''
        : _modelIdentityLine(selectedModelChoice);
    final reasoningLabel = reasoning.isEmpty
        ? (controller.state == AssistantConnectionState.ready
              ? (shortHeight ? 'No reasoning' : 'Reasoning: not supported')
              : (shortHeight ? 'No reasoning' : 'Reasoning: connect to choose'))
        : (selectedReasoningChoice?.name ??
              (controller.selectedReasoning.isEmpty
                  ? 'Model default'
                  : controller.selectedReasoning));
    final reasoningDetail = selectedReasoningChoice?.description ?? '';
    final modelButton = _SelectorButton(
      keyName: 'assistant-model',
      icon: Icons.memory,
      label: modelLabel,
      detail: identityLine,
      dense: shortHeight || largeText,
      tooltip:
          'Model: $modelLabel'
          '${identityLine.isEmpty ? '' : '\n$identityLine'}'
          '${selectedModelChoice == null || selectedModelChoice.description.isEmpty ? '' : '\n${selectedModelChoice.description}'}',
      onPressed: models.isEmpty || offline ? null : _pickModel,
    );
    final reasoningControl = reasoning.isEmpty
        ? _SelectorStatus(
            keyName: 'assistant-reasoning',
            icon: Icons.psychology_outlined,
            label: reasoningLabel,
            dense: shortHeight || largeText,
            tooltip: controller.state == AssistantConnectionState.ready
                ? 'This model does not advertise a reasoning level.'
                : 'Reasoning levels appear when the assistant connects.',
          )
        : _SelectorButton(
            keyName: 'assistant-reasoning',
            icon: Icons.psychology_outlined,
            label: reasoningLabel,
            detail: '',
            dense: shortHeight || largeText,
            tooltip:
                'Reasoning level: $reasoningLabel'
                '${reasoningDetail.isEmpty ? '' : '\n$reasoningDetail'}',
            onPressed: offline ? null : _pickReasoning,
          );
    final sessionButton = _ContextButton(
      keyName: 'assistant-session-selector',
      icon: Icons.forum_outlined,
      label: '${offline ? 'Offline · ' : ''}$name$count',
      tooltip:
          'Assistant sessions — active session is $status\n'
          'Workspace: ${_workspaceLabel()}',
      onPressed: () => unawaited(_openSessions()),
    );
    final workspaceButton = _IconButton(
      keyName: 'assistant-workspace',
      icon: Icons.folder_outlined,
      tooltip:
          '${_workspaceLabel()}\n${controller.workspace}\n'
          'Change in Assistant settings',
      onPressed: _pickWorkspace,
    );
    return Padding(
      padding: const EdgeInsets.fromLTRB(
        OrSpacing.x2,
        0,
        OrSpacing.x2,
        OrSpacing.x1,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (singleRow)
            // A window shorter than 400 px cannot spare two rows and still
            // leave the transcript room to be usable.
            Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Expanded(flex: 3, child: sessionButton),
                const SizedBox(width: OrSpacing.x1),
                workspaceButton,
                const SizedBox(width: OrSpacing.x1),
                Expanded(flex: 4, child: modelButton),
                const SizedBox(width: OrSpacing.x1),
                Expanded(flex: largeText ? 4 : 5, child: reasoningControl),
              ],
            )
          else ...[
            Row(
              children: [
                Expanded(child: sessionButton),
                const SizedBox(width: OrSpacing.x1),
                workspaceButton,
              ],
            ),
            const SizedBox(height: OrSpacing.x1),
            Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Expanded(flex: 4, child: modelButton),
                const SizedBox(width: OrSpacing.x1),
                Expanded(flex: 2, child: reasoningControl),
              ],
            ),
          ],
          if (controller.selectionError != null)
            Padding(
              padding: const EdgeInsets.only(top: OrSpacing.x1),
              child: Text(
                controller.selectionError!,
                key: const ValueKey('assistant-selection-error'),
                softWrap: true,
                style: const TextStyle(
                  color: OrColors.danger,
                  fontSize: OrType.tinySize,
                  height: 1.3,
                ),
              ),
            ),
          if (offline)
            const Padding(
              padding: EdgeInsets.only(top: OrSpacing.x1),
              child: Text(
                'Saved from an earlier run · usage is preserved. Drafting still works; reconnect before sending.',
                key: ValueKey('assistant-offline-note'),
                softWrap: true,
                style: TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                  height: 1.3,
                ),
              ),
            ),
        ],
      ),
    );
  }

  int _entryFingerprint(AssistantEntry entry) => Object.hash(
    entry.kind,
    entry.state,
    entry.text,
    entry.title,
    entry.toolName,
    entry.toolKind,
    entry.detail,
    entry.images.length,
    entry.expanded,
    entry.retryText,
  );

  Widget _buildTranscriptEntry(BuildContext context, int index) {
    final entries = controller.entries;
    if (index < 0 || index >= entries.length) {
      return const SizedBox.shrink();
    }
    final entry = entries[index];
    final fingerprint = _entryFingerprint(entry);
    final cached = _entryWidgetCache[entry.id];
    if (cached != null && cached.fingerprint == fingerprint) {
      return cached.widget;
    }
    final widget = _EntryView(
      entry: entry,
      onRetry: entry.retryText.isEmpty ? null : () => _retryEntry(entry),
    );
    _entryWidgetCache[entry.id] = (fingerprint: fingerprint, widget: widget);
    if (_entryWidgetCache.length > entries.length + 128) {
      final live = {for (final item in entries) item.id};
      _entryWidgetCache.removeWhere((key, _) => !live.contains(key));
    }
    return widget;
  }

  Widget _transcript(BuildContext context) {
    return Stack(
      children: [
        ScrollConfiguration(
          behavior: const OrPanScrollBehavior(),
          child: NotificationListener<ScrollNotification>(
            onNotification: _onScrollNotification,
            child: ListView.builder(
              key: const ValueKey('assistant-transcript'),
              controller: _scroll,
              physics: const AlwaysScrollableScrollPhysics(),
              padding: const EdgeInsets.fromLTRB(
                OrSpacing.x3,
                OrSpacing.x2,
                OrSpacing.x3,
                OrSpacing.x2,
              ),
              itemCount: controller.entries.length,
              itemBuilder: _buildTranscriptEntry,
            ),
          ),
        ),
        if (!_followLatest)
          Positioned(
            right: OrSpacing.x2,
            bottom: OrSpacing.x2,
            child: Tooltip(
              message: 'Go to the latest message',
              child: Material(
                color: OrColors.surface,
                elevation: 2,
                shape: const CircleBorder(),
                child: IconButton(
                  key: const ValueKey('assistant-scroll-latest'),
                  icon: const Icon(Icons.arrow_downward, size: 18),
                  onPressed: _jumpToLatest,
                ),
              ),
            ),
          ),
      ],
    );
  }

  String _usageText(AssistantTokenUsage usage) => assistantUsageText(usage);

  Widget _statusRow(BuildContext context, {required bool largeText}) {
    final contextInfo = controller.context;
    final contextUsage = controller.usageSize > 0
        ? 'Context ${_compactTokens(controller.usageUsed)} / '
              '${_compactTokens(controller.usageSize)}'
        : '';
    final contextLabel = contextInfo.clipId == null
        ? 'Playhead ${contextInfo.playheadSeconds?.toStringAsFixed(2) ?? '0.00'} s'
        : 'Selected clip · ${contextInfo.trackKind ?? 'timeline'}';
    final error = controller.errorMessage;
    final usage = _usageText(controller.tokenUsage);
    if (largeText) {
      final showError =
          error != null &&
          controller.entries.isNotEmpty &&
          controller.state == AssistantConnectionState.error;
      return Padding(
        padding: const EdgeInsets.fromLTRB(
          OrSpacing.x3,
          0,
          OrSpacing.x2,
          OrSpacing.x1,
        ),
        child: SingleChildScrollView(
          scrollDirection: Axis.horizontal,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              if (showError)
                Text(
                  error,
                  key: const ValueKey('assistant-inline-error'),
                  maxLines: 1,
                  softWrap: false,
                  style: const TextStyle(
                    color: OrColors.danger,
                    fontSize: OrType.tinySize,
                  ),
                )
              else ...[
                Icon(
                  contextInfo.clipId == null
                      ? Icons.schedule
                      : Icons.movie_outlined,
                  size: 12,
                  color: OrColors.textMuted,
                ),
                const SizedBox(width: OrSpacing.x1),
                Text(
                  contextLabel,
                  maxLines: 1,
                  softWrap: false,
                  style: const TextStyle(
                    color: OrColors.textMuted,
                    fontSize: OrType.tinySize,
                  ),
                ),
              ],
              if (contextInfo.clipId != null) ...[
                const SizedBox(width: OrSpacing.x1),
                _IconButton(
                  keyName: 'assistant-clear-context',
                  icon: Icons.close,
                  tooltip: 'Clear selection context',
                  onPressed: () => controller.setContext(
                    AssistantEditorContext(
                      playheadSeconds: contextInfo.playheadSeconds,
                    ),
                  ),
                ),
              ],
              if (contextUsage.isNotEmpty) ...[
                const SizedBox(width: OrSpacing.x2),
                Text(
                  contextUsage,
                  key: const ValueKey('assistant-context-usage'),
                  maxLines: 1,
                  softWrap: false,
                  style: const TextStyle(
                    color: OrColors.textMuted,
                    fontSize: OrType.tinySize,
                  ),
                ),
              ],
              const SizedBox(width: OrSpacing.x2),
              Tooltip(
                message: 'Token usage details',
                child: InkWell(
                  key: const ValueKey('assistant-usage'),
                  onTap: () => unawaited(_openUsageDetails()),
                  borderRadius: BorderRadius.circular(OrRadii.small),
                  child: Padding(
                    padding: const EdgeInsets.symmetric(vertical: 2),
                    child: Text(
                      usage,
                      key: const ValueKey('assistant-usage-text'),
                      maxLines: 1,
                      softWrap: false,
                      style: const TextStyle(
                        color: OrColors.textMuted,
                        fontSize: OrType.tinySize,
                      ),
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      );
    }
    return LayoutBuilder(
      builder: (context, constraints) => Padding(
        padding: const EdgeInsets.fromLTRB(
          OrSpacing.x3,
          0,
          OrSpacing.x2,
          OrSpacing.x1,
        ),
        child: Wrap(
          crossAxisAlignment: WrapCrossAlignment.center,
          spacing: OrSpacing.x2,
          runSpacing: 0,
          children: [
            if (error != null &&
                controller.entries.isNotEmpty &&
                controller.state == AssistantConnectionState.error)
              ConstrainedBox(
                constraints: BoxConstraints(maxWidth: constraints.maxWidth),
                child: Text(
                  error,
                  key: const ValueKey('assistant-inline-error'),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(
                    color: OrColors.danger,
                    fontSize: OrType.tinySize,
                  ),
                ),
              )
            else
              Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Icon(
                    contextInfo.clipId == null
                        ? Icons.schedule
                        : Icons.movie_outlined,
                    size: 12,
                    color: OrColors.textMuted,
                  ),
                  const SizedBox(width: OrSpacing.x1),
                  ConstrainedBox(
                    constraints: BoxConstraints(
                      maxWidth: math.max(60, constraints.maxWidth * 0.5),
                    ),
                    child: Text(
                      contextLabel,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(
                        color: OrColors.textMuted,
                        fontSize: OrType.tinySize,
                      ),
                    ),
                  ),
                ],
              ),
            if (contextInfo.clipId != null)
              _IconButton(
                keyName: 'assistant-clear-context',
                icon: Icons.close,
                tooltip: 'Clear selection context',
                onPressed: () => controller.setContext(
                  AssistantEditorContext(
                    playheadSeconds: contextInfo.playheadSeconds,
                  ),
                ),
              ),
            if (contextUsage.isNotEmpty)
              Text(
                contextUsage,
                key: const ValueKey('assistant-context-usage'),
                style: const TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                ),
              ),
            Tooltip(
              message: 'Token usage details',
              child: InkWell(
                key: const ValueKey('assistant-usage'),
                onTap: () => unawaited(_openUsageDetails()),
                borderRadius: BorderRadius.circular(OrRadii.small),
                child: Padding(
                  padding: const EdgeInsets.symmetric(vertical: 2),
                  child: Text(
                    usage,
                    key: const ValueKey('assistant-usage-text'),
                    softWrap: true,
                    style: const TextStyle(
                      color: OrColors.textMuted,
                      fontSize: OrType.tinySize,
                      height: 1.25,
                    ),
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }

  /// How many lines the composer may grow to before it scrolls.
  ///
  /// Two at the largest text setting, six at the smallest: the panel's height is
  /// the window's, so a budget written in LINES has to be divided by the scale or
  /// the input grows exactly as much as the room for the transcript shrinks.
  int _composerLinesOf(BuildContext context) {
    final scale = MediaQuery.textScalerOf(context).scale(1).clamp(1.0, 3.0);
    final ceiling = widget.compact ? 4 : 6;
    final lines = (ceiling / scale).round();
    return lines < 1 ? 1 : lines;
  }

  Widget _composer(BuildContext context) {
    final offline = controller.sessions.any(
      (session) => session.active && session.offline,
    );
    // Width-based, never viewport-height-based: shrinking the composer when the
    // soft keyboard animates must not rebuild/remount the text field or touch
    // Gboard's IME session. Narrow portrait compact panels put the send control
    // beside the field and drop the descriptive footer row to save height.
    final tight = widget.compact && MediaQuery.sizeOf(context).width <= 520;
    final field = Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onKeyEvent: (node, event) {
        if (event is! KeyDownEvent) return KeyEventResult.ignored;
        // An IME uses Enter/Process to commit a composition (Vietnamese
        // Telex/VNI input does this); sending here would split the word and
        // dispatch a half-written prompt.
        if (event.logicalKey == LogicalKeyboardKey.process ||
            _input.value.composing.isValid) {
          return KeyEventResult.ignored;
        }
        final isEnter = event.logicalKey == LogicalKeyboardKey.enter;
        final shift = HardwareKeyboard.instance.isShiftPressed;
        if (isEnter && !shift) {
          unawaited(_send());
          return KeyEventResult.handled;
        }
        return KeyEventResult.ignored;
      },
      child: TextField(
        key: const ValueKey('assistant-composer'),
        controller: _input,
        focusNode: _focus,
        minLines: 1,
        // A line budget in LINES, divided by the text scale, so the composer
        // cannot take the transcript's height. Measured 2026-12-08 on a
        // 320x440 window at the largest text setting: six lines of 13 px text
        // at 3.0 measured 291 px inside a 440 px panel, and the panel's own
        // Column drew `A RenderFlex overflowed by 134 pixels on the bottom`.
        // Two lines at 3.0 is the same physical height as six at 1.0, and the
        // field still scrolls what is longer than that.
        maxLines: _composerLinesOf(context),
        maxLength: 16000,
        style: const TextStyle(
          color: OrColors.text,
          fontSize: OrType.metadataSize,
          height: 1.4,
        ),
        decoration: const InputDecoration(
          isDense: true,
          border: InputBorder.none,
          counterText: '',
          hintText: 'Ask to edit this project…',
          hintStyle: TextStyle(
            color: OrColors.textMuted,
            fontSize: OrType.metadataSize,
          ),
        ),
      ),
    );
    String disabledReason(bool hasText) => !controller.settingsReady
        ? 'Loading assistant settings…'
        : controller.state == AssistantConnectionState.connecting
        ? 'Connecting to the assistant…'
        : controller.state == AssistantConnectionState.error
        ? 'The assistant is unavailable. Retry or check settings.'
        : controller.state == AssistantConnectionState.stopped
        ? 'The assistant stopped. Reconnect to send.'
        : offline
        ? 'This session is offline. Reconnect to send.'
        : !hasText
        ? 'Type a message first.'
        : 'Sending is unavailable right now.';
    final send = ValueListenableBuilder<bool>(
      valueListenable: _inputHasText,
      builder: (context, hasText, _) {
        final sendButton = _SendButton(
          enabled: controller.canSend && hasText,
          onPressed: _send,
          disabledTooltip: disabledReason(hasText),
        );
        if (!controller.busy) return sendButton;
        final stopButton = _IconButton(
          keyName: 'assistant-stop',
          icon: Icons.stop_circle_outlined,
          tooltip: 'Stop',
          onPressed: controller.cancel,
        );
        if (!hasText) return stopButton;
        // Running with text shows both Send/Steer and Stop so a follow-up can
        // steer the current run without pressing Stop first.
        return Row(
          mainAxisSize: MainAxisSize.min,
          children: [sendButton, const SizedBox(width: 4), stopButton],
        );
      },
    );
    return Container(
      decoration: const BoxDecoration(
        border: Border(top: BorderSide(color: OrColors.border)),
      ),
      padding: tight
          ? const EdgeInsets.fromLTRB(OrSpacing.x2, 4, OrSpacing.x2, 4)
          : const EdgeInsets.fromLTRB(
              OrSpacing.x2,
              OrSpacing.x2,
              OrSpacing.x2,
              OrSpacing.x2,
            ),
      child: Container(
        decoration: BoxDecoration(
          color: OrColors.surface,
          borderRadius: BorderRadius.circular(OrRadii.control),
          border: Border.all(color: OrColors.border),
        ),
        padding: tight
            ? const EdgeInsets.fromLTRB(OrSpacing.x2, 2, OrSpacing.x1, 2)
            : const EdgeInsets.fromLTRB(
                OrSpacing.x2,
                OrSpacing.x1,
                OrSpacing.x1,
                OrSpacing.x1,
              ),
        child: tight
            ? Row(
                crossAxisAlignment: CrossAxisAlignment.end,
                children: [
                  Expanded(child: field),
                  const SizedBox(width: 4),
                  send,
                ],
              )
            : Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  field,
                  Row(
                    children: [
                      const Expanded(
                        child: Text(
                          'Edits go through the project’s command path',
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            color: OrColors.textMuted,
                            fontSize: OrType.tinySize,
                          ),
                        ),
                      ),
                      send,
                    ],
                  ),
                ],
              ),
      ),
    );
  }
}

String assistantUsageText(AssistantTokenUsage usage) {
  if (!usage.isReported) return 'Tokens: not reported';
  final input = usage.inputTokens;
  final output = usage.outputTokens;
  final total = usage.effectiveTotal;
  final parts = <String>[
    if (input != null) 'Input $input',
    if (output != null) 'Output $output',
    if (total != null) 'Total $total',
  ];
  if (parts.isEmpty) return 'Tokens: not reported';
  return parts.join(' · ');
}

String _compactTokens(int value) {
  if (value >= 1000000) {
    return '${(value / 1000000).toStringAsFixed(1)}M';
  }
  if (value >= 1000) return '${(value / 1000).toStringAsFixed(1)}k';
  return '$value';
}

class _HeaderAction extends StatelessWidget {
  const _HeaderAction({
    required this.keyName,
    required this.icon,
    required this.tooltip,
    required this.onPressed,
  });

  final String keyName;
  final IconData icon;
  final String tooltip;
  final VoidCallback? onPressed;

  @override
  Widget build(BuildContext context) {
    return IconButton(
      key: ValueKey(keyName),
      icon: Icon(icon, size: 16),
      color: OrColors.textSecondary,
      disabledColor: OrColors.textMuted,
      tooltip: tooltip,
      visualDensity: VisualDensity.compact,
      constraints: const BoxConstraints(minWidth: 32, minHeight: 32),
      onPressed: onPressed,
    );
  }
}

class _IconButton extends StatelessWidget {
  const _IconButton({
    required this.keyName,
    required this.icon,
    required this.tooltip,
    required this.onPressed,
  });

  final String keyName;
  final IconData icon;
  final String tooltip;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    return IconButton(
      key: ValueKey(keyName),
      icon: Icon(icon, size: 15),
      color: OrColors.textSecondary,
      tooltip: tooltip,
      visualDensity: VisualDensity.compact,
      constraints: const BoxConstraints(minWidth: 28, minHeight: 28),
      padding: EdgeInsets.zero,
      onPressed: onPressed,
    );
  }
}

class _SendButton extends StatelessWidget {
  const _SendButton({
    required this.enabled,
    required this.onPressed,
    this.disabledTooltip = 'Send',
  });

  final bool enabled;
  final VoidCallback onPressed;
  final String disabledTooltip;

  @override
  Widget build(BuildContext context) {
    return IconButton(
      key: const ValueKey('assistant-send'),
      icon: const Icon(Icons.arrow_upward, size: 16),
      style: IconButton.styleFrom(
        backgroundColor: enabled ? OrColors.primary : OrColors.surfaceHover,
        foregroundColor: enabled ? OrColors.primaryText : OrColors.textMuted,
        minimumSize: const Size(28, 28),
        padding: EdgeInsets.zero,
      ),
      tooltip: enabled ? 'Send' : disabledTooltip,
      onPressed: enabled ? onPressed : null,
    );
  }
}

class _ContextButton extends StatelessWidget {
  const _ContextButton({
    required this.keyName,
    required this.icon,
    required this.label,
    required this.tooltip,
    required this.onPressed,
  });

  final String keyName;
  final IconData icon;
  final String label;
  final String tooltip;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    return Tooltip(
      message: tooltip,
      child: InkWell(
        key: ValueKey(keyName),
        onTap: onPressed,
        borderRadius: BorderRadius.circular(OrRadii.small),
        child: Container(
          height: 30,
          padding: const EdgeInsets.symmetric(horizontal: OrSpacing.x2),
          decoration: BoxDecoration(
            border: Border.all(color: OrColors.border),
            borderRadius: BorderRadius.circular(OrRadii.small),
          ),
          child: Row(
            children: [
              Icon(icon, size: 14, color: OrColors.textSecondary),
              const SizedBox(width: OrSpacing.x2),
              Expanded(
                child: Text(
                  label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(
                    color: OrColors.textSecondary,
                    fontSize: OrType.tinySize,
                  ),
                ),
              ),
              const Icon(
                Icons.unfold_more,
                size: 13,
                color: OrColors.textMuted,
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _SelectorButton extends StatelessWidget {
  const _SelectorButton({
    required this.keyName,
    required this.icon,
    required this.label,
    required this.tooltip,
    required this.onPressed,
    this.detail = '',
    this.dense = false,
  });

  final String keyName;
  final IconData icon;
  final String label;
  final String detail;
  final String tooltip;
  final VoidCallback? onPressed;
  final bool dense;

  @override
  Widget build(BuildContext context) {
    final enabled = onPressed != null;
    return Tooltip(
      message: tooltip,
      child: Semantics(
        button: true,
        enabled: enabled,
        label: '$label${detail.isEmpty ? '' : '\n$detail'}',
        child: Material(
          color: Colors.transparent,
          child: InkWell(
            key: ValueKey(keyName),
            onTap: onPressed,
            borderRadius: BorderRadius.circular(OrRadii.small),
            child: Container(
              constraints: BoxConstraints(minHeight: dense ? 28 : 32),
              padding: EdgeInsets.symmetric(
                horizontal: dense ? OrSpacing.x1 : OrSpacing.x2,
                vertical: dense ? 3 : 5,
              ),
              decoration: BoxDecoration(
                border: Border.all(
                  color: enabled
                      ? OrColors.border
                      : OrColors.border.withValues(alpha: 0.55),
                ),
                borderRadius: BorderRadius.circular(OrRadii.small),
              ),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Padding(
                    padding: const EdgeInsets.only(top: 1),
                    child: Icon(
                      icon,
                      size: dense ? 12 : 13,
                      color: enabled ? OrColors.textMuted : OrColors.textMuted,
                    ),
                  ),
                  const SizedBox(width: OrSpacing.x1),
                  Expanded(
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          label,
                          softWrap: true,
                          style: TextStyle(
                            color: enabled ? OrColors.text : OrColors.textMuted,
                            fontSize: OrType.tinySize,
                            fontWeight: FontWeight.w500,
                            height: 1.25,
                          ),
                        ),
                        if (detail.isNotEmpty)
                          Padding(
                            padding: const EdgeInsets.only(top: 2),
                            child: Text(
                              detail,
                              softWrap: true,
                              style: const TextStyle(
                                color: OrColors.textMuted,
                                fontSize: OrType.tinySize,
                                height: 1.25,
                              ),
                            ),
                          ),
                      ],
                    ),
                  ),
                  Padding(
                    padding: const EdgeInsets.only(left: 4, top: 1),
                    child: Icon(
                      Icons.expand_more,
                      size: dense ? 12 : 14,
                      color: OrColors.textMuted,
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _SelectorStatus extends StatelessWidget {
  const _SelectorStatus({
    required this.keyName,
    required this.icon,
    required this.label,
    required this.tooltip,
    this.dense = false,
  });

  final String keyName;
  final IconData icon;
  final String label;
  final String tooltip;
  final bool dense;

  @override
  Widget build(BuildContext context) {
    return Tooltip(
      message: tooltip,
      child: Container(
        key: ValueKey(keyName),
        constraints: BoxConstraints(minHeight: dense ? 28 : 32),
        padding: EdgeInsets.symmetric(
          horizontal: dense ? OrSpacing.x1 : OrSpacing.x2,
          vertical: dense ? 3 : 5,
        ),
        decoration: BoxDecoration(
          border: Border.all(color: OrColors.border.withValues(alpha: 0.55)),
          borderRadius: BorderRadius.circular(OrRadii.small),
        ),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Padding(
              padding: const EdgeInsets.only(top: 1),
              child: Icon(icon, size: 13, color: OrColors.textMuted),
            ),
            const SizedBox(width: OrSpacing.x1),
            Expanded(
              child: Text(
                label,
                softWrap: true,
                style: const TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                  height: 1.25,
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _ChoiceDialog extends StatelessWidget {
  const _ChoiceDialog({
    required this.title,
    required this.icon,
    required this.choices,
    required this.selectedValue,
    this.showIdentity = false,
  });

  final String title;
  final IconData icon;
  final List<AssistantModelChoice> choices;
  final String selectedValue;
  final bool showIdentity;

  @override
  Widget build(BuildContext context) {
    final media = MediaQuery.of(context);
    final maxHeight = math.max(180.0, math.min(560.0, media.size.height - 48));
    return Dialog(
      key: const ValueKey('assistant-choice-dialog'),
      backgroundColor: OrColors.surface,
      insetPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 24),
      child: ConstrainedBox(
        constraints: BoxConstraints(maxWidth: 560, maxHeight: maxHeight),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(
                OrSpacing.x3,
                OrSpacing.x2,
                OrSpacing.x1,
                OrSpacing.x1,
              ),
              child: Row(
                children: [
                  Icon(icon, size: 18, color: OrColors.textSecondary),
                  const SizedBox(width: OrSpacing.x2),
                  Expanded(
                    child: Text(
                      title,
                      softWrap: true,
                      style: const TextStyle(
                        color: OrColors.text,
                        fontSize: OrType.metadataSize,
                        fontWeight: FontWeight.w600,
                      ),
                    ),
                  ),
                  IconButton(
                    key: const ValueKey('assistant-choice-close'),
                    tooltip: 'Close',
                    constraints: const BoxConstraints(
                      minWidth: 44,
                      minHeight: 44,
                    ),
                    icon: const Icon(Icons.close, size: 18),
                    onPressed: () => Navigator.of(context).pop(),
                  ),
                ],
              ),
            ),
            const Divider(height: 1),
            Flexible(
              child: ListView.separated(
                key: const ValueKey('assistant-choice-list'),
                shrinkWrap: true,
                padding: const EdgeInsets.symmetric(vertical: 4),
                itemCount: choices.length,
                separatorBuilder: (_, _) =>
                    const Divider(height: 1, indent: 12),
                itemBuilder: (context, index) {
                  final choice = choices[index];
                  final selected = choice.value == selectedValue;
                  final identity = showIdentity
                      ? assistantModelIdentityLabel(choice)
                      : '';
                  return Semantics(
                    button: true,
                    selected: selected,
                    label:
                        '${choice.name}'
                        '${identity.isEmpty ? '' : ', $identity'}'
                        '${choice.description.isEmpty ? '' : ', ${choice.description}'}',
                    child: Material(
                      color: selected
                          ? OrColors.surfaceSelected
                          : Colors.transparent,
                      child: InkWell(
                        key: ValueKey('assistant-choice-option-$index'),
                        onTap: () => Navigator.of(context).pop(choice.value),
                        child: ConstrainedBox(
                          constraints: const BoxConstraints(minHeight: 56),
                          child: Padding(
                            padding: const EdgeInsets.symmetric(
                              horizontal: OrSpacing.x3,
                              vertical: OrSpacing.x2,
                            ),
                            child: Row(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                Padding(
                                  padding: const EdgeInsets.only(top: 1),
                                  child: Icon(
                                    selected
                                        ? Icons.check_circle
                                        : Icons.circle_outlined,
                                    size: 18,
                                    color: selected
                                        ? OrColors.primary
                                        : OrColors.textMuted,
                                  ),
                                ),
                                const SizedBox(width: OrSpacing.x2),
                                Expanded(
                                  child: Column(
                                    mainAxisSize: MainAxisSize.min,
                                    crossAxisAlignment:
                                        CrossAxisAlignment.start,
                                    children: [
                                      Text(
                                        choice.name,
                                        softWrap: true,
                                        style: TextStyle(
                                          color: OrColors.text,
                                          fontSize: OrType.metadataSize,
                                          fontWeight: selected
                                              ? FontWeight.w600
                                              : FontWeight.w400,
                                          height: 1.3,
                                        ),
                                      ),
                                      if (identity.isNotEmpty)
                                        Padding(
                                          padding: const EdgeInsets.only(
                                            top: 2,
                                          ),
                                          child: Text(
                                            identity,
                                            softWrap: true,
                                            style: const TextStyle(
                                              color: OrColors.textSecondary,
                                              fontSize: OrType.tinySize,
                                              height: 1.3,
                                            ),
                                          ),
                                        ),
                                      if (choice.description.isNotEmpty)
                                        Padding(
                                          padding: const EdgeInsets.only(
                                            top: 2,
                                          ),
                                          child: Text(
                                            choice.description,
                                            softWrap: true,
                                            style: const TextStyle(
                                              color: OrColors.textMuted,
                                              fontSize: OrType.tinySize,
                                              height: 1.3,
                                            ),
                                          ),
                                        ),
                                    ],
                                  ),
                                ),
                              ],
                            ),
                          ),
                        ),
                      ),
                    ),
                  );
                },
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _AssistantUsageDialog extends StatelessWidget {
  const _AssistantUsageDialog({
    required this.sessionName,
    required this.usage,
    required this.turns,
    this.contextUsed,
    this.contextSize,
  });

  final String sessionName;
  final AssistantTokenUsage usage;
  final List<AssistantUsageTurn> turns;
  final int? contextUsed;
  final int? contextSize;

  String _value(int? value) => value == null ? 'Not reported' : '$value';

  String _turnSummary(AssistantTokenUsage turn) {
    final parts = <String>[
      if (turn.inputTokens != null) 'Input ${turn.inputTokens}',
      if (turn.outputTokens != null) 'Output ${turn.outputTokens}',
      if (turn.effectiveTotal != null) 'Total ${turn.effectiveTotal}',
      if (turn.thoughtTokens != null) 'Reasoning ${turn.thoughtTokens}',
      if (turn.cachedReadTokens != null) 'Cached read ${turn.cachedReadTokens}',
      if (turn.cachedWriteTokens != null)
        'Cached write ${turn.cachedWriteTokens}',
    ];
    return parts.isEmpty ? 'Not reported' : parts.join(' · ');
  }

  Widget _line(String label, String value, {Key? key}) => Padding(
    padding: const EdgeInsets.only(bottom: OrSpacing.x1),
    child: Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        SizedBox(
          width: 120,
          child: Text(
            label,
            style: const TextStyle(
              color: OrColors.textMuted,
              fontSize: OrType.tinySize,
            ),
          ),
        ),
        Expanded(
          child: Text(
            value,
            key: key,
            softWrap: true,
            style: const TextStyle(
              color: OrColors.textSecondary,
              fontSize: OrType.tinySize,
              fontWeight: FontWeight.w500,
            ),
          ),
        ),
      ],
    ),
  );

  @override
  Widget build(BuildContext context) {
    final media = MediaQuery.of(context);
    final turnHeight = math.min(240.0, media.size.height * 0.28);
    return AlertDialog(
      key: const ValueKey('assistant-usage-dialog'),
      backgroundColor: OrColors.surface,
      scrollable: true,
      title: const Text('Token usage'),
      content: SizedBox(
        width: OrDialogSizes.width(context, 440),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(
              sessionName,
              softWrap: true,
              style: const TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
              ),
            ),
            const SizedBox(height: OrSpacing.x2),
            if (!usage.isReported)
              const Padding(
                padding: EdgeInsets.only(bottom: OrSpacing.x2),
                child: Text(
                  'This harness did not report token usage for this session. OR '
                  'shows only counts the provider returns and never estimates '
                  'them.',
                  key: ValueKey('assistant-usage-unreported'),
                  style: TextStyle(
                    color: OrColors.warning,
                    fontSize: OrType.tinySize,
                    height: 1.35,
                  ),
                ),
              ),
            _line('Input tokens', _value(usage.inputTokens)),
            _line('Output tokens', _value(usage.outputTokens)),
            _line('Total tokens', _value(usage.effectiveTotal)),
            if (usage.thoughtTokens != null)
              _line('Reasoning tokens', _value(usage.thoughtTokens)),
            if (usage.cachedReadTokens != null)
              _line('Cached read tokens', _value(usage.cachedReadTokens)),
            if (usage.cachedWriteTokens != null)
              _line('Cached write tokens', _value(usage.cachedWriteTokens)),
            _line(
              'Context window',
              contextSize == null
                  ? 'Not reported'
                  : '${contextUsed ?? 0} / $contextSize tokens',
            ),
            const SizedBox(height: OrSpacing.x2),
            const Divider(height: 1),
            const SizedBox(height: OrSpacing.x2),
            const Text(
              'Per turn',
              style: TextStyle(
                color: OrColors.text,
                fontSize: OrType.metadataSize,
                fontWeight: FontWeight.w600,
              ),
            ),
            const SizedBox(height: OrSpacing.x1),
            if (turns.isEmpty)
              const Text(
                'Per-turn usage was not reported.',
                key: ValueKey('assistant-usage-turns-empty'),
                style: TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                ),
              )
            else
              SizedBox(
                height: turnHeight,
                child: ListView.separated(
                  key: const ValueKey('assistant-usage-turns'),
                  shrinkWrap: true,
                  itemCount: turns.length,
                  separatorBuilder: (_, _) => const Divider(height: 1),
                  itemBuilder: (context, index) {
                    final turn = turns[index];
                    return Padding(
                      key: ValueKey('assistant-usage-turn-${turn.index}'),
                      padding: const EdgeInsets.symmetric(vertical: 4),
                      child: Row(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          SizedBox(
                            width: 56,
                            child: Text(
                              'Turn ${turn.index}',
                              style: const TextStyle(
                                color: OrColors.textMuted,
                                fontSize: OrType.tinySize,
                              ),
                            ),
                          ),
                          Expanded(
                            child: Text(
                              _turnSummary(turn.usage),
                              softWrap: true,
                              style: const TextStyle(
                                color: OrColors.textSecondary,
                                fontSize: OrType.tinySize,
                              ),
                            ),
                          ),
                        ],
                      ),
                    );
                  },
                ),
              ),
          ],
        ),
      ),
      actions: [
        TextButton(
          key: const ValueKey('assistant-usage-close'),
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Close'),
        ),
      ],
    );
  }
}

String assistantModelIdentityLabel(AssistantModelChoice choice) {
  final provider = choice.providerLabel;
  final modelId = choice.modelIdentifier;
  final parts = <String>[];
  if (provider.isNotEmpty) {
    final providerId = choice.providerId;
    parts.add(
      'Provider: $provider'
      '${providerId.isNotEmpty && providerId != provider ? ' ($providerId)' : ''}',
    );
  }
  if (modelId.isNotEmpty) parts.add('ID: $modelId');
  return parts.join(' · ');
}

class _WaitingState extends StatelessWidget {
  const _WaitingState({required this.controller});

  final AssistantController controller;

  @override
  Widget build(BuildContext context) {
    // The mark and the sentence are centred when there is room and SCROLL when
    // there is not: the sentence is the harness's own name, so its length is not
    // this file's to bound, and at the largest text setting on a short window it
    // is taller than the space the transcript's slot leaves. Measured 2026-12-08
    // in a 320x440 rail at 3.0: `A RenderFlex overflowed by 312 pixels on the
    // bottom` — 312 px of a sentence nobody could read.
    return Center(
      key: const ValueKey('assistant-waiting'),
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(OrSpacing.x6),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            // A static mark, not a spinner: this state can last as long as the
            // harness takes to start, and a repeating animation makes the whole
            // editor unable to settle (and is visual noise in a rail).
            const Icon(Icons.auto_awesome, size: 16, color: OrColors.ai),
            const SizedBox(height: OrSpacing.x3),
            Text(
              controller.state == AssistantConnectionState.connecting
                  ? controller.connectingLabel
                  : 'Preparing the assistant…',
              textAlign: TextAlign.center,
              style: const TextStyle(
                color: OrColors.textSecondary,
                fontSize: OrType.metadataSize,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _ErrorState extends StatelessWidget {
  const _ErrorState({
    required this.controller,
    required this.onRetry,
    required this.onSettings,
  });

  final AssistantController controller;
  final VoidCallback onRetry;
  final VoidCallback onSettings;

  @override
  Widget build(BuildContext context) {
    return ListView(
      key: const ValueKey('assistant-error'),
      padding: const EdgeInsets.all(OrSpacing.x4),
      children: [
        const Icon(Icons.error_outline, size: 22, color: OrColors.danger),
        const SizedBox(height: OrSpacing.x3),
        Text(
          controller.errorMessage ?? 'The assistant could not start.',
          style: const TextStyle(
            color: OrColors.text,
            fontSize: OrType.metadataSize,
            height: 1.4,
          ),
        ),
        if (controller.errorHint != null) ...[
          const SizedBox(height: OrSpacing.x2),
          Text(
            controller.errorHint!,
            style: const TextStyle(
              color: OrColors.textMuted,
              fontSize: OrType.tinySize,
              height: 1.4,
            ),
          ),
        ],
        const SizedBox(height: OrSpacing.x4),
        Wrap(
          spacing: OrSpacing.x2,
          runSpacing: OrSpacing.x1,
          children: [
            FilledButton.tonal(
              key: const ValueKey('assistant-retry'),
              onPressed: onRetry,
              child: const Text('Try again'),
            ),
            TextButton(
              key: const ValueKey('assistant-open-settings'),
              onPressed: onSettings,
              child: const Text('Settings'),
            ),
          ],
        ),
      ],
    );
  }
}

class _EmptyState extends StatelessWidget {
  const _EmptyState({required this.onExample});

  final ValueChanged<String> onExample;

  static const _examples = [
    'What is on the timeline right now?',
    'Add a 4-second title at 2 s that says “First cut”.',
    'Create an illustration from src/main.rs and append it to the timeline.',
  ];

  @override
  Widget build(BuildContext context) {
    return ListView(
      key: const ValueKey('assistant-empty'),
      padding: const EdgeInsets.all(OrSpacing.x4),
      children: [
        const Text(
          'Ask for an edit',
          style: TextStyle(
            color: OrColors.text,
            fontSize: OrType.metadataSize,
            fontWeight: FontWeight.w600,
          ),
        ),
        const SizedBox(height: OrSpacing.x2),
        const Text(
          'The assistant reads this project and edits it through the same '
          'commands as the editor. “This clip” and the playhead are shared '
          'with it.',
          style: TextStyle(
            color: OrColors.textSecondary,
            fontSize: OrType.tinySize,
            height: 1.45,
          ),
        ),
        const SizedBox(height: OrSpacing.x4),
        for (final example in _examples)
          Padding(
            padding: const EdgeInsets.only(bottom: OrSpacing.x2),
            child: InkWell(
              key: ValueKey('assistant-example-${_examples.indexOf(example)}'),
              onTap: () => onExample(example),
              borderRadius: BorderRadius.circular(OrRadii.small),
              child: Container(
                padding: const EdgeInsets.symmetric(
                  horizontal: OrSpacing.x3,
                  vertical: OrSpacing.x2,
                ),
                decoration: BoxDecoration(
                  border: Border.all(color: OrColors.border),
                  borderRadius: BorderRadius.circular(OrRadii.small),
                ),
                child: Text(
                  example,
                  style: const TextStyle(
                    color: OrColors.textSecondary,
                    fontSize: OrType.tinySize,
                    height: 1.4,
                  ),
                ),
              ),
            ),
          ),
      ],
    );
  }
}

class _PermissionCard extends StatelessWidget {
  const _PermissionCard({required this.request, required this.onAnswer});

  final AssistantPermissionRequest request;
  final ValueChanged<String> onAnswer;

  @override
  Widget build(BuildContext context) {
    return Container(
      key: const ValueKey('assistant-permission'),
      margin: const EdgeInsets.fromLTRB(
        OrSpacing.x3,
        OrSpacing.x1,
        OrSpacing.x3,
        OrSpacing.x2,
      ),
      padding: const EdgeInsets.all(OrSpacing.x3),
      decoration: BoxDecoration(
        color: OrColors.surface,
        border: Border.all(color: OrColors.borderStrong),
        borderRadius: BorderRadius.circular(OrRadii.control),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              const Icon(
                Icons.verified_user_outlined,
                size: 14,
                color: OrColors.warning,
              ),
              const SizedBox(width: OrSpacing.x2),
              Expanded(
                child: Text(
                  request.title,
                  style: const TextStyle(
                    color: OrColors.text,
                    fontSize: OrType.metadataSize,
                    fontWeight: FontWeight.w500,
                  ),
                ),
              ),
            ],
          ),
          if (request.detail.isNotEmpty) ...[
            const SizedBox(height: OrSpacing.x2),
            ConstrainedBox(
              constraints: const BoxConstraints(maxHeight: 96),
              child: SingleChildScrollView(
                child: Text(
                  request.detail,
                  style: const TextStyle(
                    color: OrColors.textSecondary,
                    fontSize: OrType.tinySize,
                    fontFamily: 'monospace',
                    height: 1.35,
                  ),
                ),
              ),
            ),
          ],
          const SizedBox(height: OrSpacing.x3),
          Wrap(
            spacing: OrSpacing.x2,
            runSpacing: OrSpacing.x1,
            children: [
              for (final option in request.options)
                option.isAllow
                    ? FilledButton.tonal(
                        onPressed: () => onAnswer(option.optionId),
                        child: Text(option.name),
                      )
                    : OutlinedButton(
                        onPressed: () => onAnswer(option.optionId),
                        child: Text(option.name),
                      ),
            ],
          ),
        ],
      ),
    );
  }
}

class _EntryView extends StatelessWidget {
  const _EntryView({required this.entry, this.onRetry});

  final AssistantEntry entry;
  final VoidCallback? onRetry;

  @override
  Widget build(BuildContext context) {
    return switch (entry.kind) {
      AssistantEntryKind.user => _user(context),
      AssistantEntryKind.assistant => _assistant(context),
      AssistantEntryKind.thought => _ThoughtEntry(entry: entry),
      AssistantEntryKind.tool => _ToolEntry(entry: entry),
      AssistantEntryKind.error => _error(context),
      AssistantEntryKind.note => _note(context),
    };
  }

  Widget _user(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(bottom: OrSpacing.x3),
      child: Align(
        alignment: Alignment.centerRight,
        child: Container(
          constraints: BoxConstraints(
            maxWidth: MediaQuery.sizeOf(context).width * 0.72,
          ),
          padding: const EdgeInsets.symmetric(
            horizontal: OrSpacing.x3,
            vertical: OrSpacing.x2,
          ),
          decoration: BoxDecoration(
            color: OrColors.surface,
            border: Border.all(color: OrColors.border),
            borderRadius: BorderRadius.circular(OrRadii.control),
          ),
          child: _CopyableText(
            text: entry.text,
            style: const TextStyle(
              color: OrColors.text,
              fontSize: OrType.metadataSize,
              height: 1.4,
            ),
          ),
        ),
      ),
    );
  }

  Widget _assistant(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(bottom: OrSpacing.x3),
      child: _AssistantText(text: entry.text),
    );
  }

  Widget _error(BuildContext context) {
    return Container(
      margin: const EdgeInsets.only(bottom: OrSpacing.x3),
      padding: const EdgeInsets.all(OrSpacing.x3),
      decoration: BoxDecoration(
        border: Border.all(color: OrColors.danger.withValues(alpha: 0.6)),
        borderRadius: BorderRadius.circular(OrRadii.control),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          _CopyableText(
            text: entry.text,
            style: const TextStyle(
              color: OrColors.danger,
              fontSize: OrType.tinySize,
              height: 1.4,
            ),
          ),
          if (onRetry != null) ...[
            const SizedBox(height: OrSpacing.x1),
            TextButton.icon(
              key: ValueKey('assistant-entry-retry-${entry.id}'),
              onPressed: onRetry,
              icon: const Icon(Icons.refresh, size: 14),
              label: const Text('Retry'),
            ),
          ],
        ],
      ),
    );
  }

  Widget _note(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(bottom: OrSpacing.x3),
      child: Text(
        entry.text,
        style: const TextStyle(
          color: OrColors.textMuted,
          fontSize: OrType.tinySize,
          height: 1.4,
        ),
      ),
    );
  }
}

class _AssistantText extends StatelessWidget {
  const _AssistantText({required this.text});

  final String text;

  @override
  Widget build(BuildContext context) {
    final parts = _splitFences(text);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final part in parts)
          if (part.isCode)
            Container(
              margin: const EdgeInsets.only(bottom: OrSpacing.x2),
              padding: const EdgeInsets.all(OrSpacing.x2),
              decoration: BoxDecoration(
                color: OrColors.backgroundRaised,
                border: Border.all(color: OrColors.border),
                borderRadius: BorderRadius.circular(OrRadii.small),
              ),
              child: SingleChildScrollView(
                scrollDirection: Axis.horizontal,
                child: _CopyableText(
                  text: part.text,
                  style: const TextStyle(
                    color: OrColors.textSecondary,
                    fontSize: OrType.tinySize,
                    fontFamily: 'monospace',
                    height: 1.4,
                  ),
                ),
              ),
            )
          else if (part.text.trim().isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(bottom: OrSpacing.x2),
              child: _CopyableText(
                // Preserve the message's exact whitespace: trimming each fenced
                // part rewrote intentional indentation and paragraph breaks.
                text: _stripSingleEdgeNewline(part.text),
                style: const TextStyle(
                  color: OrColors.text,
                  fontSize: OrType.metadataSize,
                  height: 1.45,
                ),
              ),
            ),
      ],
    );
  }
}

/// Transcript copy without a selection gesture recognizer.
///
/// A [SelectableText] installs drag/long-press recognizers that compete with
/// the transcript's single vertical [Scrollable] on touch. On mobile web a
/// slightly slow or diagonal one-finger swipe could be claimed by text
/// selection instead of scrolling (a second finger opened another arena and
/// scrolled smoothly, which is why two fingers felt better). Plain [Text] plus
/// a tap-only Copy action leaves the transcript as the only drag owner.
class _CopyableText extends StatelessWidget {
  const _CopyableText({required this.text, required this.style});

  final String text;
  final TextStyle style;

  Future<void> _copy(BuildContext context) async {
    await Clipboard.setData(ClipboardData(text: text));
    if (!context.mounted) return;
    OrSnackBar.show(context, 'Copied');
  }

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(text, style: style),
        Align(
          alignment: Alignment.centerRight,
          child: Tooltip(
            message: 'Copy text',
            child: InkWell(
              onTap: () => unawaited(_copy(context)),
              borderRadius: BorderRadius.circular(OrRadii.small),
              child: const Padding(
                padding: EdgeInsets.all(3),
                child: Icon(
                  Icons.copy_rounded,
                  size: 12,
                  color: OrColors.textMuted,
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }
}

class _TextPart {
  const _TextPart(this.text, {this.isCode = false});

  final String text;
  final bool isCode;
}

/// Removes at most one boundary newline on each side of a text part. Those
/// newlines belong to the ``` fence syntax, not to the message; everything
/// inside the message is kept byte-for-byte.
String _stripSingleEdgeNewline(String text) {
  var value = text;
  if (value.startsWith('\r\n')) {
    value = value.substring(2);
  } else if (value.startsWith('\n')) {
    value = value.substring(1);
  }
  if (value.endsWith('\r\n')) {
    value = value.substring(0, value.length - 2);
  } else if (value.endsWith('\n')) {
    value = value.substring(0, value.length - 1);
  }
  return value;
}

List<_TextPart> _splitFences(String text) {
  final parts = <_TextPart>[];
  final pattern = RegExp(r'```[^\n]*\n([\s\S]*?)```');
  var start = 0;
  for (final match in pattern.allMatches(text)) {
    if (match.start > start) {
      parts.add(_TextPart(text.substring(start, match.start)));
    }
    parts.add(_TextPart(match.group(1) ?? '', isCode: true));
    start = match.end;
  }
  if (start < text.length) {
    final rest = text.substring(start);
    final open = RegExp(r'^```[^\n]*\n([\s\S]*)$').firstMatch(rest);
    if (open != null) {
      // An unfinished fence while streaming still renders as code instead of
      // flashing back to prose and then to a code block when it closes.
      parts.add(_TextPart(open.group(1) ?? '', isCode: true));
    } else {
      parts.add(_TextPart(rest));
    }
  }
  return parts;
}

class _ThoughtEntry extends StatefulWidget {
  const _ThoughtEntry({required this.entry});

  final AssistantEntry entry;

  @override
  State<_ThoughtEntry> createState() => _ThoughtEntryState();
}

class _ThoughtEntryState extends State<_ThoughtEntry> {
  bool _expanded = false;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(bottom: OrSpacing.x2),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          InkWell(
            onTap: () => setState(() => _expanded = !_expanded),
            child: Row(
              children: [
                Icon(
                  _expanded ? Icons.expand_less : Icons.expand_more,
                  size: 14,
                  color: OrColors.textMuted,
                ),
                const SizedBox(width: OrSpacing.x1),
                Text(
                  widget.entry.title,
                  style: const TextStyle(
                    color: OrColors.textMuted,
                    fontSize: OrType.tinySize,
                  ),
                ),
              ],
            ),
          ),
          if (_expanded)
            Padding(
              padding: const EdgeInsets.only(top: OrSpacing.x1),
              child: _CopyableText(
                text: widget.entry.text,
                style: const TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                  height: 1.4,
                ),
              ),
            ),
        ],
      ),
    );
  }
}

class _ToolEntry extends StatefulWidget {
  const _ToolEntry({required this.entry});

  final AssistantEntry entry;

  @override
  State<_ToolEntry> createState() => _ToolEntryState();
}

class _ToolEntryState extends State<_ToolEntry> {
  bool _expanded = false;

  Future<File?> _writeImage(AssistantImage image, int index) async {
    try {
      final temp = HostPlatform.current().temporaryDirectoryPath;
      if (temp.isEmpty) return null;
      final file = File(
        '$temp/or-assistant-${widget.entry.id}-$index-'
        '${DateTime.now().microsecondsSinceEpoch}.${image.extension}',
      );
      await file.writeAsBytes(image.bytes, flush: true);
      return file;
    } on FileSystemException {
      return null;
    }
  }

  Future<void> _openImage(AssistantImage image, int index) async {
    final file = await _writeImage(image, index);
    if (file == null) return;
    await HostPlatform.current().openExternal(file.path);
  }

  Future<void> _revealImage(AssistantImage image, int index) async {
    final file = await _writeImage(image, index);
    if (file == null) return;
    await HostPlatform.current().revealFile(file.path);
  }

  Widget _imageTile(AssistantImage image, int index) {
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Tooltip(
          message: 'Open image',
          child: InkWell(
            key: ValueKey('assistant-image-${widget.entry.id}-$index'),
            onTap: () => unawaited(_openImage(image, index)),
            child: ClipRRect(
              borderRadius: BorderRadius.circular(OrRadii.control),
              child: Container(
                width: 132,
                height: 84,
                color: OrColors.backgroundRaised,
                child: Image.memory(
                  image.bytes,
                  fit: BoxFit.cover,
                  gaplessPlayback: true,
                ),
              ),
            ),
          ),
        ),
        InkWell(
          onTap: () => unawaited(_revealImage(image, index)),
          child: Padding(
            padding: const EdgeInsets.only(top: 2),
            child: Text(
              HostPlatform.current().revealLabel,
              style: const TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
              ),
            ),
          ),
        ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final entry = widget.entry;
    final (icon, color, statusLabel) = switch (entry.state) {
      AssistantToolState.pending => (
        Icons.radio_button_unchecked,
        OrColors.textMuted,
        'Queued',
      ),
      AssistantToolState.running => (Icons.autorenew, OrColors.ai, 'Running'),
      AssistantToolState.done when entry.isBackgroundJob => (
        Icons.hourglass_top_outlined,
        OrColors.ai,
        'Background',
      ),
      AssistantToolState.done => (
        Icons.check_circle_outline,
        OrColors.success,
        'Done',
      ),
      AssistantToolState.failed => (
        Icons.error_outline,
        OrColors.danger,
        'Failed',
      ),
    };
    final toolLabel = entry.toolName.replaceFirst('mcp__or__', '');
    return Container(
      margin: const EdgeInsets.only(bottom: OrSpacing.x2),
      decoration: BoxDecoration(
        border: Border.all(color: OrColors.border),
        borderRadius: BorderRadius.circular(OrRadii.control),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          InkWell(
            key: ValueKey('assistant-tool-${entry.id}'),
            onTap: () => setState(() => _expanded = !_expanded),
            child: Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: OrSpacing.x2,
                vertical: OrSpacing.x2,
              ),
              child: Row(
                children: [
                  Icon(icon, size: 14, color: color),
                  const SizedBox(width: OrSpacing.x2),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          entry.title,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: const TextStyle(
                            color: OrColors.text,
                            fontSize: OrType.tinySize,
                            fontWeight: FontWeight.w500,
                          ),
                        ),
                        if (toolLabel.isNotEmpty)
                          Text(
                            toolLabel,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: const TextStyle(
                              color: OrColors.textMuted,
                              fontSize: OrType.tinySize,
                              fontFamily: 'monospace',
                            ),
                          ),
                      ],
                    ),
                  ),
                  Text(
                    statusLabel,
                    style: TextStyle(color: color, fontSize: OrType.tinySize),
                  ),
                ],
              ),
            ),
          ),
          if (entry.images.isNotEmpty)
            Padding(
              padding: const EdgeInsets.fromLTRB(
                OrSpacing.x2,
                0,
                OrSpacing.x2,
                OrSpacing.x2,
              ),
              child: Wrap(
                spacing: OrSpacing.x2,
                runSpacing: OrSpacing.x2,
                children: [
                  for (var index = 0; index < entry.images.length; index++)
                    _imageTile(entry.images[index], index),
                ],
              ),
            ),
          if (_expanded && entry.detail.isNotEmpty)
            Container(
              width: double.infinity,
              padding: const EdgeInsets.all(OrSpacing.x2),
              decoration: const BoxDecoration(
                color: OrColors.backgroundRaised,
                border: Border(top: BorderSide(color: OrColors.border)),
              ),
              child: _CopyableText(
                text: entry.detail,
                style: const TextStyle(
                  color: OrColors.textSecondary,
                  fontSize: OrType.tinySize,
                  fontFamily: 'monospace',
                  height: 1.35,
                ),
              ),
            ),
        ],
      ),
    );
  }
}

/// Lists the assistant conversations and lets a person create, switch, rename
/// and delete them without losing the outgoing transcript.
class _AssistantSessionsSheet extends StatefulWidget {
  const _AssistantSessionsSheet({
    required this.controller,
    required this.compact,
  });

  final AssistantController controller;
  final bool compact;

  @override
  State<_AssistantSessionsSheet> createState() =>
      _AssistantSessionsSheetState();
}

class _AssistantSessionsSheetState extends State<_AssistantSessionsSheet> {
  @override
  void initState() {
    super.initState();
    widget.controller.addListener(_onChanged);
    unawaited(widget.controller.refreshSessions());
  }

  @override
  void dispose() {
    widget.controller.removeListener(_onChanged);
    super.dispose();
  }

  void _onChanged() {
    if (mounted) setState(() {});
  }

  Future<void> _newSession() async {
    await widget.controller.newConversation();
    if (mounted) Navigator.of(context).pop();
  }

  Future<void> _switchTo(AssistantSessionSummary session) async {
    await widget.controller.switchSession(session.id);
    if (mounted) Navigator.of(context).pop();
  }

  Future<void> _rename(AssistantSessionSummary session) async {
    final input = TextEditingController(text: session.name);
    final next = await showDialog<String>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        scrollable: true,
        title: const Text('Rename session'),
        content: TextField(
          key: const ValueKey('assistant-session-rename-input'),
          controller: input,
          autofocus: true,
          maxLength: 120,
          decoration: const InputDecoration(
            labelText: 'Session name',
            isDense: true,
          ),
          onSubmitted: (value) => Navigator.of(dialogContext).pop(value),
        ),
        actions: [
          TextButton(
            key: const ValueKey('assistant-session-rename-cancel'),
            onPressed: () => Navigator.of(dialogContext).pop(),
            child: const Text('Cancel'),
          ),
          FilledButton(
            key: const ValueKey('assistant-session-rename-save'),
            onPressed: () => Navigator.of(dialogContext).pop(input.text.trim()),
            child: const Text('Save'),
          ),
        ],
      ),
    );
    input.dispose();
    if (next == null || next.isEmpty || !mounted) return;
    final saved = await widget.controller.renameSession(session.id, next);
    if (!saved && mounted) {
      OrSnackBar.show(context, 'A session name needs 1 to 120 characters.');
    }
  }

  Future<void> _delete(AssistantSessionSummary session) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        scrollable: true,
        title: const Text('Delete session?'),
        content: Text(
          '"${session.name}" and its transcript will be removed. '
          'Project edits stay in the project and remain undoable.',
        ),
        actions: [
          TextButton(
            key: const ValueKey('assistant-session-delete-cancel'),
            onPressed: () => Navigator.of(dialogContext).pop(false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            key: const ValueKey('assistant-session-delete-confirm'),
            onPressed: () => Navigator.of(dialogContext).pop(true),
            child: const Text('Delete'),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted) return;
    await widget.controller.deleteSession(session.id);
  }

  String _statusText(AssistantSessionSummary session) {
    if (session.offline) return 'Saved offline';
    if (session.busy || session.status == 'working') return 'Working';
    return switch (session.status) {
      'stopped' => 'Stopped',
      'error' => 'Error',
      'connecting' => 'Connecting',
      _ => 'Ready',
    };
  }

  @override
  Widget build(BuildContext context) {
    final controller = widget.controller;
    final sessions = controller.sessions;
    final media = MediaQuery.of(context);
    final maxHeight = media.size.height * (widget.compact ? 0.78 : 0.66);
    return ValueListenableBuilder<double>(
      valueListenable: webKeyboardOverlayInset,
      builder: (context, webOverlayInset, _) => ConstrainedBox(
        key: const ValueKey('assistant-sessions-sheet'),
        constraints: BoxConstraints(maxHeight: maxHeight, maxWidth: 560),
        child: SafeArea(
          top: false,
          child: Padding(
            padding: EdgeInsets.only(
              bottom: effectiveKeyboardBottomInset(
                viewInsetsBottom: media.viewInsets.bottom,
                webOverlayInset: webOverlayInset,
              ),
            ),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Center(
                  child: Container(
                    margin: const EdgeInsets.only(top: 8),
                    width: 36,
                    height: 4,
                    decoration: BoxDecoration(
                      color: OrColors.border,
                      borderRadius: BorderRadius.circular(2),
                    ),
                  ),
                ),
                Padding(
                  padding: const EdgeInsets.fromLTRB(
                    OrSpacing.x3,
                    OrSpacing.x2,
                    OrSpacing.x2,
                    OrSpacing.x1,
                  ),
                  child: Row(
                    children: [
                      const Expanded(
                        child: Text(
                          'Assistant sessions',
                          style: TextStyle(
                            color: OrColors.text,
                            fontSize: OrType.metadataSize,
                            fontWeight: FontWeight.w600,
                          ),
                        ),
                      ),
                      IconButton(
                        key: const ValueKey('assistant-session-new'),
                        tooltip: 'New session',
                        icon: const Icon(Icons.add_comment_outlined, size: 18),
                        constraints: const BoxConstraints(
                          minWidth: 40,
                          minHeight: 40,
                        ),
                        onPressed:
                            controller.state ==
                                AssistantConnectionState.connecting
                            ? null
                            : () => unawaited(_newSession()),
                      ),
                      IconButton(
                        key: const ValueKey('assistant-session-close'),
                        tooltip: 'Close',
                        icon: const Icon(Icons.close, size: 18),
                        constraints: const BoxConstraints(
                          minWidth: 40,
                          minHeight: 40,
                        ),
                        onPressed: () => Navigator.of(context).pop(),
                      ),
                    ],
                  ),
                ),
                const Divider(height: 1),
                Flexible(
                  child: sessions.isEmpty
                      ? Padding(
                          key: const ValueKey('assistant-sessions-empty'),
                          padding: const EdgeInsets.all(OrSpacing.x4),
                          child: Column(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              const Text(
                                'No assistant session is open.',
                                style: TextStyle(
                                  color: OrColors.textSecondary,
                                  fontSize: OrType.metadataSize,
                                ),
                              ),
                              const SizedBox(height: OrSpacing.x2),
                              FilledButton.tonal(
                                key: const ValueKey(
                                  'assistant-sessions-empty-new',
                                ),
                                onPressed: () => unawaited(_newSession()),
                                child: const Text('Start a session'),
                              ),
                            ],
                          ),
                        )
                      : ListView.separated(
                          key: const ValueKey('assistant-sessions-list'),
                          shrinkWrap: true,
                          padding: const EdgeInsets.symmetric(
                            vertical: OrSpacing.x1,
                          ),
                          itemCount: sessions.length,
                          separatorBuilder: (_, _) =>
                              const Divider(height: 1, indent: OrSpacing.x3),
                          itemBuilder: (context, index) {
                            final session = sessions[index];
                            return _sessionRow(context, session);
                          },
                        ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _sessionRow(BuildContext context, AssistantSessionSummary session) {
    final controller = widget.controller;
    final model = controller.sessionModelLabel(session);
    final identity = controller.sessionModelIdentityLabel(session);
    final status = _statusText(session);
    final turns = session.messageCount > 0
        ? ' · ${session.messageCount} ${session.messageCount == 1 ? 'turn' : 'turns'}'
        : '';
    final subtitle = [
      if (session.active) 'Active',
      status,
      if (model.isNotEmpty) model,
    ].join(' · ');
    final reasoningName = session.reasoningName.isNotEmpty
        ? session.reasoningName
        : session.reasoning;
    final hasReasoning = reasoningName.isNotEmpty;
    final usageText = assistantUsageText(session.usage);
    return Semantics(
      button: true,
      selected: session.active,
      label:
          '${session.name}, $status${model.isEmpty ? '' : ', $model'}'
          '${session.usage.isReported ? ', $usageText' : ''}',
      child: InkWell(
        key: ValueKey('assistant-session-row-${session.id}'),
        onTap: () => unawaited(_switchTo(session)),
        child: Container(
          color: session.active
              ? OrColors.surfaceSelected.withValues(alpha: 0.55)
              : null,
          padding: const EdgeInsets.fromLTRB(
            OrSpacing.x3,
            OrSpacing.x2,
            OrSpacing.x1,
            OrSpacing.x2,
          ),
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Padding(
                padding: const EdgeInsets.only(top: 2),
                child: Icon(
                  session.active
                      ? Icons.check_circle
                      : (session.busy
                            ? Icons.autorenew
                            : Icons.chat_bubble_outline),
                  size: 16,
                  color: session.active ? OrColors.primary : OrColors.textMuted,
                ),
              ),
              const SizedBox(width: OrSpacing.x2),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Row(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Expanded(
                          child: Text(
                            session.name,
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              color: OrColors.text,
                              fontSize: OrType.metadataSize,
                              fontWeight: session.active
                                  ? FontWeight.w600
                                  : FontWeight.w500,
                              height: 1.25,
                            ),
                          ),
                        ),
                        if (session.active)
                          const Padding(
                            padding: EdgeInsets.only(
                              left: OrSpacing.x2,
                              top: 1,
                            ),
                            child: Text(
                              'ACTIVE',
                              key: ValueKey('assistant-session-active-badge'),
                              style: TextStyle(
                                color: OrColors.primary,
                                fontSize: OrType.tinySize,
                                fontWeight: FontWeight.w700,
                                letterSpacing: 0.6,
                              ),
                            ),
                          ),
                      ],
                    ),
                    const SizedBox(height: 2),
                    Text(
                      '$subtitle$turns',
                      key: ValueKey('assistant-session-status-${session.id}'),
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(
                        color: OrColors.textMuted,
                        fontSize: OrType.tinySize,
                        height: 1.25,
                      ),
                    ),
                    if (identity.isNotEmpty && identity != model) ...[
                      const SizedBox(height: 2),
                      Text(
                        identity,
                        key: ValueKey(
                          'assistant-session-identity-${session.id}',
                        ),
                        softWrap: true,
                        style: const TextStyle(
                          color: OrColors.textSecondary,
                          fontSize: OrType.tinySize,
                          height: 1.25,
                        ),
                      ),
                    ],
                    if (hasReasoning || session.offline) ...[
                      const SizedBox(height: 2),
                      Text(
                        'Reasoning: ${hasReasoning ? reasoningName : 'not recorded'}',
                        key: ValueKey(
                          'assistant-session-reasoning-${session.id}',
                        ),
                        softWrap: true,
                        style: const TextStyle(
                          color: OrColors.textMuted,
                          fontSize: OrType.tinySize,
                          height: 1.25,
                        ),
                      ),
                    ],
                    const SizedBox(height: 2),
                    Text(
                      usageText,
                      key: ValueKey('assistant-session-usage-${session.id}'),
                      softWrap: true,
                      style: const TextStyle(
                        color: OrColors.textMuted,
                        fontSize: OrType.tinySize,
                        height: 1.25,
                      ),
                    ),
                  ],
                ),
              ),
              IconButton(
                key: ValueKey('assistant-session-rename-${session.id}'),
                tooltip: 'Rename ${session.name}',
                icon: const Icon(Icons.edit_outlined, size: 16),
                constraints: const BoxConstraints(minWidth: 40, minHeight: 40),
                onPressed: () => unawaited(_rename(session)),
              ),
              IconButton(
                key: ValueKey('assistant-session-delete-${session.id}'),
                tooltip: 'Delete ${session.name}',
                icon: const Icon(Icons.delete_outline, size: 16),
                constraints: const BoxConstraints(minWidth: 40, minHeight: 40),
                onPressed: () => unawaited(_delete(session)),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
