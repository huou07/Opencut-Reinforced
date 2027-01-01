import 'dart:async';

import 'package:file_selector/file_selector.dart';
import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../support/host_platform.dart';
import '../widgets/or_widgets.dart';
import 'assistant_controller.dart';
import 'assistant_models.dart';
import 'assistant_settings.dart';
import 'assistant_workspace_dialog.dart';
import '../updates/resource_center.dart';

Future<void> showAssistantSettingsDialog({
  required BuildContext context,
  required AssistantController controller,
}) async {
  // The stored harness must be loaded before the selector renders and before
  // detection runs, otherwise Auto-detect can read a default and overwrite the
  // person's saved choice.
  if (!controller.settingsReady) await controller.initialize();
  if (!context.mounted) return;
  await showDialog<void>(
    context: context,
    builder: (context) => AssistantSettingsDialog(controller: controller),
  );
}

class AssistantSettingsDialog extends StatefulWidget {
  const AssistantSettingsDialog({super.key, required this.controller});

  final AssistantController controller;

  @override
  State<AssistantSettingsDialog> createState() =>
      _AssistantSettingsDialogState();
}

class _AssistantSettingsDialogState extends State<AssistantSettingsDialog> {
  late final TextEditingController _harness = TextEditingController(
    text: widget.controller.settings.harnessPath,
  );
  late final TextEditingController _orCli = TextEditingController(
    text: widget.controller.settings.orCliPath,
  );
  late final TextEditingController _workspace = TextEditingController(
    text:
        widget.controller.settings.workspaceMode ==
            AssistantWorkspaceMode.custom
        ? widget.controller.settings.workspacePath
        : widget.controller.workspace,
  );
  late AssistantHarnessKind _harnessKind =
      widget.controller.settings.harnessKind;
  late AssistantWorkspaceMode _workspaceMode =
      widget.controller.settings.workspaceMode;
  late bool _autoApprove = widget.controller.settings.autoApprove;
  late String _reasoning = () {
    final selected = widget.controller.selectedReasoning;
    if (selected.isNotEmpty &&
        widget.controller.reasoningChoices.any(
          (choice) => choice.value == selected,
        )) {
      return selected;
    }
    return widget.controller.settings.reasoningValue;
  }();
  String _detection = '';
  bool _detecting = false;
  String? _saveError;

  /// The harness kind whose ACP adapter can be installed in place right now
  /// (reported by the host status: a CLI without its adapter, or a harness
  /// whose adapter OR installs into its own folder). Empty when none.
  String _installableAdapterKind = '';
  String _installableAdapterLabel = '';
  bool _installingAdapter = false;
  String _installMessage = '';

  @override
  void initState() {
    super.initState();
    // Detecting when the dialog opens means the answer is on screen without a
    // button press; the button stays for a re-check after installing a harness.
    unawaited(_detect());
  }

  @override
  void dispose() {
    _harness.dispose();
    _orCli.dispose();
    _workspace.dispose();
    super.dispose();
  }

  Future<void> _downloadHarness() async {
    final url = harnessDownloadUrl(_harnessKind);
    try {
      if (kIsWeb) {
        await const ResourceCenterService().openUrl(url);
      } else {
        await HostPlatform.current().openExternal(url);
      }
    } catch (_) {
      // No browser or no default handler. Opening a download page is a
      // convenience, so a host that cannot do it must not break the dialog.
    }
  }

  /// One-step action: install the missing ACP adapter into OR's own folder on
  /// the host and connect the Assistant with it. The host runs npm itself into
  /// `<app_data_root>/assistant/adapters/<kind>` (no sudo/Admin); afterwards the
  /// status is refreshed and the Assistant connects, or the real stderr tail is
  /// shown.
  Future<void> _installAdapterAndConnect() async {
    if (_installingAdapter) return;
    final kind = _installableAdapterKind;
    if (kind.isEmpty) return;
    setState(() {
      _installingAdapter = true;
      _installMessage = 'Installing the $kind ACP adapter into OR\'s folder…';
    });
    final answer = await widget.controller.installAcpAdapterAndConnect(kind);
    if (!mounted) return;
    final ok = answer['ok'] == true;
    final message = ok
        ? answer['connected'] == true
              ? 'Installed the ACP adapter and connected the Assistant.'
              : answer['connect_error'] is Map
              ? 'Installed the ACP adapter, but connecting failed: '
                    '${(answer['connect_error'] as Map)['message'] ?? ''}'
              : 'Installed the ACP adapter. Connect the Assistant to use it.'
        : '${answer['message'] ?? 'The ACP adapter could not be installed.'}';
    setState(() {
      _installingAdapter = false;
      _installMessage = message;
      if (ok) {
        // The host now has the adapter: refresh the status so the row shows
        // the harness as available and the action goes away.
        _installableAdapterKind = '';
        _installableAdapterLabel = '';
      }
    });
    if (ok) {
      await _detect();
    }
  }

  Future<void> _detect() async {
    if (_detecting) return;
    if (widget.controller.hostBacked) {
      setState(() => _detecting = true);
      try {
        final status = await widget.controller.detectRemoteAssistant();
        final raw = status['harnesses'];
        final found = <String>[];
        final missingAdapters = <String>[];
        // The first harness whose ACP adapter OR can install in place:
        // a separate-adapter kind (`missing_adapter == true`) or a harness the
        // host reports as `acp_installable` that is not available yet.
        String installableKind = '';
        String installableLabel = '';
        if (raw is List) {
          for (final item in raw) {
            if (item is! Map) continue;
            final label = item['label'] ?? item['kind'] ?? 'harness';
            final kind = item['kind'] is String ? item['kind'] as String : '';
            final installable = item['acp_installable'] == true;
            final available = item['available'] == true;
            if (available) {
              final path = item['path'];
              found.add(
                path is String && path.isNotEmpty
                    ? '$label at $path'
                    : '$label',
              );
            } else if (item['missing_adapter'] == true) {
              final adapter = item['adapter_command'];
              final cli = item['base_command'];
              missingAdapters.add(
                installable
                    ? '$cli is installed but the ACP adapter `$adapter` is '
                          'missing — OR can install it for you'
                    : '$cli is installed but the ACP adapter `$adapter` is '
                          'missing (for example: npm install -g $adapter)',
              );
              if (installable && installableKind.isEmpty) {
                installableKind = kind;
                installableLabel = '$label';
              }
            } else if (!available &&
                installable &&
                kind.isNotEmpty &&
                installableKind.isEmpty) {
              // No CLI and no adapter yet, but OR can install the whole package
              // into its own folder: offer the same one-step action.
              installableKind = kind;
              installableLabel = '$label';
            }
          }
        }
        if (!mounted) return;
        final sandboxed = status['sandboxed'] == true;
        setState(() {
          _detecting = false;
          _installableAdapterKind = sandboxed ? '' : installableKind;
          _installableAdapterLabel = sandboxed ? '' : installableLabel;
          _detection = sandboxed
              ? 'The Assistant cannot start an ACP harness inside the Flatpak '
                    'sandbox. Use the .deb build for the Assistant.'
              : found.isEmpty && missingAdapters.isEmpty
              ? 'The host found no ACP harness. Install one where the host '
                    'runs, or choose a custom command there.'
              : [
                  if (found.isNotEmpty)
                    'The host can start: ${found.join('; ')}.',
                  if (missingAdapters.isNotEmpty)
                    'Missing ACP adapter: ${missingAdapters.join('; ')}.',
                ].join(' ');
        });
      } catch (error) {
        if (!mounted) return;
        setState(() {
          _detecting = false;
          _detection = 'The host could not be asked for its harnesses: $error';
        });
      }
      return;
    }
    setState(() => _detecting = true);
    if (HostPlatform.current().isFlatpakSandbox) {
      setState(() {
        _detecting = false;
        _detection =
            'The Assistant cannot start an ACP harness inside the Flatpak '
            'sandbox. Use the .deb build for the Assistant.';
      });
      return;
    }
    final current = widget.controller.settings;
    // Detect for the harness the dropdown is showing, not for the preferred
    // family: choosing Codex and pressing Detect must look for Codex.
    final launch = await resolveHarnessLaunch(
      settings: current.copyWith(harnessKind: _harnessKind, harnessPath: ''),
      patchPath: '',
    );
    final orCli = await resolveOrCliPath(
      settings: current.copyWith(orCliPath: ''),
    );
    if (!mounted) return;
    setState(() {
      _detecting = false;
      if (launch != null) {
        if (_harnessKind == AssistantHarnessKind.auto) {
          _detection = 'Found ${launch.kind.label}. Auto-detect will use it.';
        } else {
          _harness.text = launch.executable;
          _detection = 'Found ${launch.kind.label}.';
        }
      } else if (_harnessKind == AssistantHarnessKind.auto) {
        _detection = 'No ACP harness was found. Set the executable below.';
      } else {
        final host = HostPlatform.current();
        final base = harnessBaseCommandName(_harnessKind);
        final cli = base.isEmpty
            ? null
            : host.findExecutable(
                base,
                extraDirectories: harnessSearchDirectories(host),
              );
        // A CLI without its ACP adapter is the common Windows/macOS case: the
        // tool is installed and usable from a terminal, but OR launches the
        // adapter, so saying "not found" hides the half that is missing.
        _detection = cli == null
            ? '${_harnessKind.label} was not found on this machine'
                  '${_installHint(_harnessKind)}.'
            : '${_harnessKind.label} is installed at $cli, but OR drives a '
                  'harness through its ACP adapter'
                  '${_installHint(_harnessKind)}.';
      }
      if (orCli != null) _orCli.text = orCli;
    });
  }

  String _installHint(AssistantHarnessKind kind) => switch (kind) {
    AssistantHarnessKind.codex =>
      '; install the adapter with npm i -g @agentclientprotocol/codex-acp',
    AssistantHarnessKind.claudeCode =>
      '; install the adapter with npm i -g @zed-industries/claude-code-acp',
    AssistantHarnessKind.opencode => '; install it from opencode.ai',
    AssistantHarnessKind.commandCode => '; install it from commandcode.ai',
    AssistantHarnessKind.antigravity => '; install it with curl -fsSL https://antigravity.google/cli/install.sh | bash',
    AssistantHarnessKind.pi =>
      '; install Pi and its ACP adapter with npm i -g pi-acp',
    AssistantHarnessKind.dsh ||
    AssistantHarnessKind.auto ||
    AssistantHarnessKind.custom => '',
  };

  Future<void> _pickWorkspace() async {
    if (kIsWeb) {
      final initial = _workspace.text.trim();
      final chosen = await showHostWorkspaceFolderDialog(
        context: context,
        initialPath: initial.isEmpty || initial == 'the host workspace'
            ? widget.controller.workspace
            : initial,
      );
      if (chosen == null || chosen.isEmpty) return;
      setState(() {
        _workspaceMode = AssistantWorkspaceMode.custom;
        _workspace.text = chosen;
      });
      return;
    }
    final path = await getDirectoryPath(
      confirmButtonText: 'Use workspace',
      initialDirectory: _workspace.text,
    );
    if (path == null || path.isEmpty) return;
    setState(() {
      _workspaceMode = AssistantWorkspaceMode.custom;
      _workspace.text = path;
    });
  }

  Future<void> _save() async {
    setState(() => _saveError = null);
    final customPath = _workspace.text.trim();
    final mode =
        _workspaceMode == AssistantWorkspaceMode.custom && customPath.isEmpty
        ? AssistantWorkspaceMode.agent
        : _workspaceMode;
    // Applied to what the file holds now: this dialog does not own the model,
    // the reasoning effort or the harness the runtime panel pins, so it states
    // only the fields on screen.
    final saved = await widget.controller.updateSettings(
      (current) => current.copyWith(
        harnessKind: _harnessKind,
        harnessPath: _harness.text.trim(),
        orCliPath: _orCli.text.trim(),
        workspaceMode: mode,
        workspacePath: mode == AssistantWorkspaceMode.custom ? customPath : '',
        reasoningValue: _reasoning,
        autoApprove: _autoApprove,
      ),
    );
    if (!mounted) return;
    if (!saved) {
      setState(
        () => _saveError =
            widget.controller.errorMessage ??
            'The settings could not be saved.',
      );
      return;
    }
    Navigator.of(context).pop();
  }

  String _workspaceDescription() {
    if (widget.controller.hostBacked) {
      return switch (_workspaceMode) {
        AssistantWorkspaceMode.agent =>
          "The host's installed agent workspace with AGENTS.md, guides, "
              'skills and tools.',
        AssistantWorkspaceMode.project =>
          'The host folder containing the open project.',
        AssistantWorkspaceMode.custom =>
          _workspace.text.trim().isEmpty
              ? 'Enter a folder path on the host.'
              : _workspace.text.trim(),
      };
    }
    switch (_workspaceMode) {
      case AssistantWorkspaceMode.agent:
        final path = widget.controller.agentWorkspacePath;
        return path.isEmpty
            ? 'The app installs its AGENTS.md, guides, skills and tools here on connect.'
            : 'AGENTS.md, guides, skills and tools installed by the app.\n$path';
      case AssistantWorkspaceMode.project:
        final path = widget.controller.projectPath;
        return path.isEmpty
            ? 'The open project folder. No project is open right now.'
            : 'The open project folder.\n$path';
      case AssistantWorkspaceMode.custom:
        return _workspace.text.trim().isEmpty
            ? 'Choose a folder for this session.'
            : _workspace.text.trim();
    }
  }

  @override
  Widget build(BuildContext context) {
    final reasoning = widget.controller.reasoningChoices;
    return AlertDialog(
      key: const ValueKey('assistant-settings-dialog'),
      backgroundColor: OrColors.surface,
      title: const Text('Assistant'),
      content: SizedBox(
        width: OrDialogSizes.width(context, 460),
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              const Text(
                'The assistant runs an ACP harness locally — DSH, Command Code, '
                'Claude Code, Codex, OpenCode, Antigravity, Pi or your own '
                'command — and edits '
                'the open project through its command path. It never receives '
                'provider credentials from this app.',
                style: TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                  height: 1.4,
                ),
              ),
              const SizedBox(height: OrSpacing.x4),
              DropdownButtonFormField<AssistantHarnessKind>(
                key: const ValueKey('assistant-settings-harness-kind'),
                initialValue: _harnessKind,
                isExpanded: true,
                dropdownColor: OrColors.surface,
                decoration: const InputDecoration(
                  labelText: 'Harness',
                  isDense: true,
                ),
                items: [
                  for (final kind in AssistantHarnessKind.values)
                    DropdownMenuItem(value: kind, child: Text(kind.label)),
                ],
                onChanged: (value) {
                  if (value == null) return;
                  setState(() {
                    _harnessKind = value;
                    // A path belongs to the harness it was detected for; a new
                    // selection starts from discovery again.
                    _harness.clear();
                    _detection = '';
                  });
                  _detect();
                },
              ),
              const SizedBox(height: OrSpacing.x2),
              _field(
                keyName: 'assistant-settings-harness',
                label: 'Harness executable',
                controller: _harness,
                hint: widget.controller.hostBacked
                    ? 'Resolved on the host — leave empty to auto-detect'
                    : 'Found automatically when empty',
                enabled: true,
              ),
              if (_detection.isNotEmpty) ...[
                const SizedBox(height: OrSpacing.x1),
                Text(
                  _detection,
                  key: const ValueKey('assistant-settings-detection'),
                  style: const TextStyle(
                    color: OrColors.textMuted,
                    fontSize: OrType.tinySize,
                  ),
                ),
              ],
              if (widget.controller.hostBacked &&
                  _installableAdapterKind.isNotEmpty) ...[
                const SizedBox(height: OrSpacing.x2),
                Row(
                  children: [
                    FilledButton(
                      key: const ValueKey('assistant-settings-install-acp'),
                      onPressed: _installingAdapter
                          ? null
                          : _installAdapterAndConnect,
                      child: Text(
                        _installingAdapter
                            ? 'Installing ACP adapter…'
                            : 'Install ACP & Connect',
                      ),
                    ),
                    const SizedBox(width: OrSpacing.x2),
                    Expanded(
                      child: Text(
                        'Installs $_installableAdapterLabel and its ACP adapter '
                        'into OR\'s own folder, then connects the Assistant.',
                        style: const TextStyle(
                          color: OrColors.textMuted,
                          fontSize: OrType.tinySize,
                        ),
                      ),
                    ),
                  ],
                ),
              ],
              if (_installMessage.isNotEmpty) ...[
                const SizedBox(height: OrSpacing.x1),
                Text(
                  _installMessage,
                  key: const ValueKey('assistant-settings-install-message'),
                  style: const TextStyle(
                    color: OrColors.textMuted,
                    fontSize: OrType.tinySize,
                  ),
                ),
              ],
              const SizedBox(height: OrSpacing.x3),
              _field(
                keyName: 'assistant-settings-or-cli',
                label: 'or CLI',
                controller: _orCli,
                hint: widget.controller.hostBacked
                    ? 'Resolved on the host — found beside the app or on PATH'
                    : 'Auto-detected from the checkout or PATH',
                enabled: !widget.controller.hostBacked,
              ),
              const SizedBox(height: OrSpacing.x3),
              DropdownButtonFormField<AssistantWorkspaceMode>(
                key: const ValueKey('assistant-settings-workspace-mode'),
                initialValue: _workspaceMode,
                isExpanded: true,
                dropdownColor: OrColors.surface,
                decoration: const InputDecoration(
                  labelText: 'Workspace',
                  isDense: true,
                ),
                items: const [
                  DropdownMenuItem(
                    value: AssistantWorkspaceMode.agent,
                    child: Text('Agent workspace'),
                  ),
                  DropdownMenuItem(
                    value: AssistantWorkspaceMode.project,
                    child: Text('Project folder'),
                  ),
                  DropdownMenuItem(
                    value: AssistantWorkspaceMode.custom,
                    child: Text('Choose a folder'),
                  ),
                ],
                onChanged: (value) =>
                    setState(() => _workspaceMode = value ?? _workspaceMode),
              ),
              const SizedBox(height: OrSpacing.x2),
              Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Expanded(
                    child: Text(
                      _workspaceDescription(),
                      style: const TextStyle(
                        color: OrColors.textMuted,
                        fontSize: OrType.tinySize,
                        height: 1.4,
                      ),
                    ),
                  ),
                  if (_workspaceMode == AssistantWorkspaceMode.custom) ...[
                    const SizedBox(width: OrSpacing.x2),
                    OutlinedButton(
                      key: const ValueKey(
                        'assistant-settings-workspace-choose',
                      ),
                      onPressed: _pickWorkspace,
                      child: const Text('Choose'),
                    ),
                  ],
                ],
              ),
              const SizedBox(height: OrSpacing.x3),
              if (reasoning.isNotEmpty)
                DropdownButtonFormField<String>(
                  key: const ValueKey('assistant-settings-reasoning'),
                  initialValue:
                      reasoning.any((choice) => choice.value == _reasoning)
                      ? _reasoning
                      : null,
                  isExpanded: true,
                  dropdownColor: OrColors.surface,
                  decoration: const InputDecoration(
                    labelText: 'Reasoning effort',
                    isDense: true,
                  ),
                  items: [
                    for (final choice in reasoning)
                      DropdownMenuItem(
                        value: choice.value,
                        child: Text(
                          choice.name,
                          style: const TextStyle(fontSize: OrType.tinySize),
                        ),
                      ),
                  ],
                  onChanged: (value) =>
                      setState(() => _reasoning = value ?? ''),
                ),
              if (reasoning.isNotEmpty) const SizedBox(height: OrSpacing.x2),
              if (reasoning.isEmpty &&
                  widget.controller.state == AssistantConnectionState.ready)
                const Padding(
                  padding: EdgeInsets.only(bottom: OrSpacing.x2),
                  child: Text(
                    'The selected model does not advertise reasoning levels.',
                    key: ValueKey('assistant-settings-reasoning-unavailable'),
                    style: TextStyle(
                      color: OrColors.textMuted,
                      fontSize: OrType.tinySize,
                    ),
                  ),
                ),
              SwitchListTile(
                key: const ValueKey('assistant-settings-auto-approve'),
                contentPadding: EdgeInsets.zero,
                value: _autoApprove,
                onChanged: (value) => setState(() => _autoApprove = value),
                title: const Text(
                  'Allow tool calls without asking',
                  style: TextStyle(
                    color: OrColors.text,
                    fontSize: OrType.metadataSize,
                  ),
                ),
                subtitle: const Text(
                  'File edits and commands run without a permission prompt. '
                  'Prefer off unless you trust the request.',
                  style: TextStyle(
                    color: OrColors.textMuted,
                    fontSize: OrType.tinySize,
                    height: 1.35,
                  ),
                ),
              ),
              const SizedBox(height: OrSpacing.x2),
              // The shared words-beside-actions shape, not a Row: at the
              // largest text setting the two button labels grow and the Row
              // drew them 162 px past the dialog's own edge (measured 2026-12-08
              // on a 1440x900 window at 3.0, from this line). The actions drop
              // below the sentence instead of either being clipped.
              OrWordsWithAction(
                words: const Text(
                  'Changes to the workspace start a new conversation.',
                  style: TextStyle(
                    color: OrColors.textMuted,
                    fontSize: OrType.tinySize,
                  ),
                ),
                action: Wrap(
                  spacing: OrSpacing.x1,
                  runSpacing: OrSpacing.x1,
                  alignment: WrapAlignment.end,
                  children: [
                    TextButton(
                      onPressed: _downloadHarness,
                      child: const Text('Get a harness'),
                    ),
                    TextButton(
                      key: const ValueKey('assistant-settings-detect'),
                      onPressed: _detecting ? null : _detect,
                      child: Text(_detecting ? 'Detecting…' : 'Detect paths'),
                    ),
                  ],
                ),
                gap: OrSpacing.x2,
              ),
              if (_saveError != null) ...[
                const SizedBox(height: OrSpacing.x2),
                Text(
                  _saveError!,
                  key: const ValueKey('assistant-settings-save-error'),
                  style: const TextStyle(
                    color: OrColors.danger,
                    fontSize: OrType.tinySize,
                  ),
                ),
              ],
            ],
          ),
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        FilledButton(
          key: const ValueKey('assistant-settings-save'),
          onPressed: _save,
          child: const Text('Save'),
        ),
      ],
    );
  }

  Widget _field({
    required String keyName,
    required String label,
    required TextEditingController controller,
    required String hint,
    bool enabled = true,
  }) {
    return TextField(
      key: ValueKey(keyName),
      controller: controller,
      enabled: enabled,
      style: const TextStyle(
        color: OrColors.text,
        fontSize: OrType.metadataSize,
      ),
      decoration: InputDecoration(
        labelText: label,
        hintText: hint,
        isDense: true,
      ),
    );
  }
}
