import 'assistant_stop_sentence.dart';

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';

import 'acp_client.dart';
import 'assistant_client_factory.dart';
import 'agent_workspace.dart';
import 'assistant_host_target.dart';
import 'assistant_models.dart';
import 'assistant_session_store.dart';
import 'assistant_settings.dart';
import '../support/host_platform.dart';

import 'acp_json.dart';

/// One closed lifecycle for an assistant turn.
enum AssistantRunPhase { idle, submitting, running, stopping, error }

/// One conversation the panel can switch between.
///
/// The transcript, model choices, busy flag and pending permission belong to the
/// conversation rather than to the panel, so switching sessions neither stops a
/// running turn nor drops what it has already produced.
class _Conversation {
  _Conversation({required this.id, required this.name});

  String id;
  String name;
  final List<AssistantEntry> entries = [];
  int entrySequence = 0;
  String? openAssistantEntryId;
  String? openThoughtEntryId;
  String? openAssistantMessageId;
  String? openThoughtMessageId;
  bool localBusy = false;
  bool hostBusy = false;
  List<Map<String, Object?>> configOptions = const [];
  String selectedModel = '';
  String selectedReasoning = '';
  int usageUsed = 0;
  int usageSize = 0;
  AssistantTokenUsage tokenUsage = AssistantTokenUsage.empty;
  final List<AssistantUsageTurn> usageTurns = [];
  AssistantPermissionRequest? pendingPermission;
  Completer<String?>? permissionCompleter;
  int permissionSequence = 0;
  String status = 'ready';
  String hostStatus = 'ready';
  String model = '';
  String modelName = '';
  String provider = '';
  String reasoning = '';
  String reasoningName = '';
  int createdAt = 0;
  int updatedAt = 0;
  int messageCount = 0;
  String? errorMessage;
  String? selectionError;
  AssistantRunPhase runPhase = AssistantRunPhase.idle;
  int runToken = 0;
  Timer? stopTimer;

  bool get busy =>
      runPhase == AssistantRunPhase.submitting ||
      runPhase == AssistantRunPhase.running ||
      runPhase == AssistantRunPhase.stopping ||
      localBusy ||
      hostBusy;

  void clearTranscript() {
    entries.clear();
    openAssistantEntryId = null;
    openThoughtEntryId = null;
    openAssistantMessageId = null;
    openThoughtMessageId = null;
    usageUsed = 0;
    usageSize = 0;
    tokenUsage = AssistantTokenUsage.empty;
    usageTurns.clear();
    selectionError = null;
  }
}

/// Owns the assistant conversations: the harness process, its ACP sessions, the
/// transcripts, and the session pointer the shared Agent workspace's `tools/or`
/// CLI reads.
///
/// The controller never mutates project state itself. Edits happen because the
/// agent calls OpenCut tools, which attach to the app over local IPC and use
/// the same validated command path as every other client.
class AssistantController extends ChangeNotifier {
  AssistantController({
    AssistantSettingsStore? settingsStore,
    AssistantSessionStore? sessionStore,
    Future<Directory> Function()? supportDirectory,
    AssistantClient Function({
      required void Function(String? sessionId, Map<String, Object?> update)
      onUpdate,
      required Future<String?> Function(
        String? sessionId,
        Map<String, Object?> request,
      )
      onPermissionRequest,
      required void Function(int exitCode, String stderrTail) onExit,
    })?
    clientFactory,
    bool? useHostAssistant,
  }) : _settingsStore = settingsStore ?? AssistantSettingsStore(),
       _sessionStore =
           sessionStore ??
           AssistantSessionStore(supportDirectory: supportDirectory),
       _supportDirectory = supportDirectory ?? defaultSupportDirectory,
       _clientFactory = clientFactory ?? _defaultClient,
       _hostBacked =
           useHostAssistant ??
           (kIsWeb ||
               (clientFactory == null &&
                   settingsStore == null &&
                   sessionStore == null &&
                   supportDirectory == null));

  static AssistantClient _defaultClient({
    required void Function(String? sessionId, Map<String, Object?> update)
    onUpdate,
    required Future<String?> Function(
      String? sessionId,
      Map<String, Object?> request,
    )
    onPermissionRequest,
    required void Function(int exitCode, String stderrTail) onExit,
  }) => createAssistantClient(
    onUpdate: onUpdate,
    onPermissionRequest: onPermissionRequest,
    onExit: onExit,
  );

  final AssistantSettingsStore _settingsStore;
  final AssistantSessionStore _sessionStore;
  final Future<Directory> Function() _supportDirectory;
  final AssistantClient Function({
    required void Function(String? sessionId, Map<String, Object?> update)
    onUpdate,
    required Future<String?> Function(
      String? sessionId,
      Map<String, Object?> request,
    )
    onPermissionRequest,
    required void Function(int exitCode, String stderrTail) onExit,
  })
  _clientFactory;
  final bool _hostBacked;

  /// The in-flight agent-workspace install (single-flight, see
  /// `_ensureAgentWorkspace`).
  Future<void>? _agentWorkspaceInstall;

  /// Whether this controller drives the host-owned Rust assistant service
  /// (desktop production and every browser) rather than a test-injected
  /// local client.
  bool get hostBacked => _hostBacked;

  AssistantClient? _client;
  AssistantConnectionState _state = AssistantConnectionState.idle;
  AssistantSettings _settings = const AssistantSettings();
  Future<void>? _loadingSettings;
  bool _settingsReady = false;
  final List<_Conversation> _conversations = [];
  _Conversation? _active;
  int _sessionNumber = 0;
  String? _errorMessage;
  String? _errorHint;
  String _projectPath = '';
  String _projectName = '';
  String _descriptorPath = '';
  String? _pointerPath;
  AgentWorkspace? _agentWorkspace;
  String _agentWorkspacePath = '';
  String? _harnessPath;
  String _harnessLabel = '';

  /// The workspace the host opened the session in. A browser has no local
  /// Directory to resolve this from, and the host already made the choice.
  String _remoteWorkspace = '';

  /// What the wait state says while a harness process starts.
  String get connectingLabel => _harnessLabel.isEmpty
      ? 'Starting the assistant harness…'
      : 'Starting $_harnessLabel…';
  String? _orCliPath;
  String? _overlayProfile;
  AssistantEditorContext _context = const AssistantEditorContext();
  List<Map<String, Object?>> _lastMcpServers = const [];
  String _lastCwd = '';
  bool _disposed = false;
  bool _closing = false;
  List<AssistantStoredSession> _storedSessions = const [];
  Future<void>? _storedSessionsLoad;
  bool _storedSessionsLoaded = false;
  Future<void> _sessionWriteChain = Future<void>.value();
  Timer? _sessionPersistTimer;

  _Conversation get _current {
    final active = _active;
    if (active != null) return active;
    final created = _newConversationRecord(id: 'session-local');
    _conversations.add(created);
    _active = created;
    return created;
  }

  _Conversation _newConversationRecord({String? id, String? name}) {
    _sessionNumber++;
    return _Conversation(
      id: id ?? 'session-local-$_sessionNumber',
      name: name ?? 'Session $_sessionNumber',
    );
  }

  static bool _isLocalPlaceholderId(String id) =>
      id == 'session-local' || id.startsWith('session-local-');

  _Conversation? _conversationFor(String? id) {
    if (id == null || id.isEmpty) return _active;
    for (final conversation in _conversations) {
      if (conversation.id == id) return conversation;
    }
    return null;
  }

  List<AssistantEntry> get _entries => _current.entries;

  String get _selectedModel => _current.selectedModel;

  String get _selectedReasoning => _current.selectedReasoning;

  int get _usageUsed => _current.usageUsed;

  int get _usageSize => _current.usageSize;

  AssistantPermissionRequest? get _pendingPermission =>
      _current.pendingPermission;

  AssistantConnectionState get state => _state;
  AssistantSettings get settings => _settings;
  bool get settingsReady => _settingsReady;
  bool get busy => _current.busy;
  String? get errorMessage => _errorMessage ?? _current.errorMessage;
  String? get errorHint => _errorHint;

  /// The directory the harness session starts in.
  ///
  /// The agent workspace is the default because its AGENTS.md routes the agent to
  /// the one guide a task needs. The project folder and a chosen folder remain
  /// selectable in Assistant settings.
  String get workspace => _hostBacked
      ? (_remoteWorkspace.isNotEmpty
            ? _remoteWorkspace
            : _settings.workspaceMode == AssistantWorkspaceMode.custom &&
                  _settings.workspacePath.isNotEmpty
            ? _settings.workspacePath
            : _projectPath.isNotEmpty
            ? _directoryOf(_projectPath)
            : 'the host workspace')
      : switch (_settings.workspaceMode) {
          AssistantWorkspaceMode.agent =>
            _agentWorkspacePath.isNotEmpty
                ? _agentWorkspacePath
                : _defaultWorkspace(),
          AssistantWorkspaceMode.project =>
            _projectPath.isNotEmpty
                ? _directoryOf(_projectPath)
                : _defaultWorkspace(),
          AssistantWorkspaceMode.custom =>
            _settings.workspacePath.isNotEmpty
                ? _settings.workspacePath
                : _defaultWorkspace(),
        };

  /// The installed agent workspace, empty until [initialize] finishes or when
  /// installation failed and the panel fell back to another folder.
  String get agentWorkspacePath => _agentWorkspacePath;
  AssistantWorkspaceMode get workspaceMode => _settings.workspaceMode;
  String get projectName => _projectName;
  String get projectPath => _projectPath;
  String get descriptorPath => _descriptorPath;
  bool get hasProject => _descriptorPath.isNotEmpty;
  String? get harnessPath => _harnessPath;
  String get harnessLabel => _harnessLabel;
  String? get orCliPath => _orCliPath;
  String? get overlayProfile => _overlayProfile;
  int get usageUsed => _usageUsed;
  int get usageSize => _usageSize;
  AssistantTokenUsage get tokenUsage => _current.tokenUsage;
  List<AssistantUsageTurn> get tokenUsageTurns =>
      List.unmodifiable(_current.usageTurns);
  String? get selectionError => _current.selectionError;
  AssistantEditorContext get context => _context;
  AssistantPermissionRequest? get pendingPermission => _pendingPermission;
  List<AssistantEntry> get entries => List.unmodifiable(_entries);
  bool get canSend =>
      _state == AssistantConnectionState.ready &&
      _current.hostStatus != 'offline';

  /// Host-confirmed run phase for the active conversation.
  AssistantRunPhase get runPhase => _current.runPhase;
  String get selectedModel => _selectedModel;
  String get selectedReasoning => _selectedReasoning;

  AssistantModelChoice? get selectedModelChoice {
    for (final choice in modelChoices) {
      if (choice.value == selectedModel) return choice;
    }
    return null;
  }

  AssistantModelChoice? get selectedReasoningChoice {
    for (final choice in reasoningChoices) {
      if (choice.value == selectedReasoning) return choice;
    }
    return null;
  }

  /// Every conversation the panel can list, with the active one marked.
  List<AssistantSessionSummary> get sessions => [
    for (final conversation in _conversations)
      AssistantSessionSummary(
        id: conversation.id,
        name: conversation.name,
        active: identical(conversation, _active),
        busy: conversation.busy,
        status: conversation.hostStatus == 'offline'
            ? 'offline'
            : !_isConnected && _state != AssistantConnectionState.connecting
            ? 'stopped'
            : conversation.busy
            ? 'working'
            : conversation.hostStatus,
        model: conversation.model.isNotEmpty
            ? conversation.model
            : conversation.selectedModel,
        modelName: conversation.modelName,
        provider: conversation.provider,
        reasoning: conversation.reasoning.isNotEmpty
            ? conversation.reasoning
            : conversation.selectedReasoning,
        reasoningName: conversation.reasoningName,
        createdAt: conversation.createdAt,
        updatedAt: conversation.updatedAt,
        messageCount: conversation.messageCount,
        usage: conversation.tokenUsage,
        usageTurns: List.unmodifiable(conversation.usageTurns),
        contextUsed: conversation.usageSize > 0 ? conversation.usageUsed : null,
        contextSize: conversation.usageSize > 0 ? conversation.usageSize : null,
        offline: conversation.hostStatus == 'offline',
      ),
  ];

  String get activeSessionId => _active?.id ?? '';

  String get activeSessionName => _active?.name ?? _current.name;

  /// The display name for a session's model, using the live picker labels when
  /// the session is the active one and the stored/host name for the rest.
  String sessionModelLabel(AssistantSessionSummary session) {
    if (session.active) {
      for (final choice in modelChoices) {
        if (choice.value == selectedModel) return choice.name;
      }
    }
    if (session.modelName.isNotEmpty) return session.modelName;
    final value = session.model;
    if (value.isEmpty) return '';
    return assistantModelIdentity(value).modelId;
  }

  String sessionModelIdentityLabel(AssistantSessionSummary session) {
    final identity = assistantModelIdentity(session.model);
    final provider = session.provider.isNotEmpty
        ? session.provider
        : identity.providerId;
    final modelId = identity.modelId.isNotEmpty
        ? identity.modelId
        : session.model;
    if (provider.isEmpty) return modelId;
    if (modelId.isEmpty || modelId == provider) return provider;
    return '$provider · $modelId';
  }

  bool get _isConnected => _state == AssistantConnectionState.ready;

  void _syncSelectionFromConfig(_Conversation conversation) {
    var foundModel = false;
    for (final option in conversation.configOptions) {
      if (option['id'] == 'model') {
        foundModel = true;
        final value = (option['currentValue'] as String?) ?? '';
        if (value.isNotEmpty) {
          conversation.selectedModel = value;
          final choice = _choiceFor(conversation, 'model', value);
          if (choice != null) {
            conversation.model = choice.modelIdentifier;
            conversation.modelName = choice.name;
            conversation.provider = choice.providerLabel;
          } else {
            final identity = assistantModelIdentity(value);
            conversation.model = identity.modelId;
            conversation.provider = identity.providerId;
            conversation.modelName = identity.modelId;
          }
        } else {
          conversation.selectedModel = '';
          conversation.model = '';
          conversation.modelName = '';
          conversation.provider = '';
        }
      }
    }
    if (!foundModel) {
      conversation.selectedModel = '';
      conversation.model = '';
      conversation.modelName = '';
      conversation.provider = '';
    }
    final reasoningOption = _reasoningOption(conversation);
    if (reasoningOption != null) {
      final id = (reasoningOption['id'] as String?) ?? 'reasoning_effort';
      var value = (reasoningOption['currentValue'] as String?) ?? '';
      final choices = _choicesFor(conversation, id);
      // A provider that advertises a single effort and omits currentValue has
      // selected that one; keep the UI honest instead of showing a blank.
      if (value.isEmpty && choices.length == 1) {
        value = choices.first.value;
      }
      conversation.selectedReasoning = value;
      conversation.reasoning = value;
      final choice = _choiceFor(conversation, id, value);
      conversation.reasoningName = choice?.name ?? value;
    } else {
      conversation.selectedReasoning = '';
      conversation.reasoning = '';
      conversation.reasoningName = '';
    }
  }

  /// The config option that carries reasoning for this session.
  ///
  /// DSH advertises `reasoning_effort`; other ACP harnesses may name the same
  /// thought-level selector differently (or only mark it with the standard
  /// `thought_level` category). Reading the option's own id keeps the UI and
  /// the write on the same option instead of assuming one harness's spelling.
  Map<String, Object?>? _reasoningOption(_Conversation conversation) {
    for (final option in conversation.configOptions) {
      if (option['id'] == 'reasoning_effort') return option;
    }
    for (final option in conversation.configOptions) {
      if (option['category'] == 'thought_level') return option;
      final id = option['id'];
      if (id is String &&
          (id.contains('reason') || id.contains('thought') || id == 'effort')) {
        return option;
      }
    }
    return null;
  }

  String _reasoningOptionId(_Conversation conversation) {
    final id = _reasoningOption(conversation)?['id'];
    return id is String && id.isNotEmpty ? id : 'reasoning_effort';
  }

  AssistantModelChoice? _choiceFor(
    _Conversation conversation,
    String optionId,
    String value,
  ) {
    for (final option in conversation.configOptions) {
      if (option['id'] != optionId) continue;
      final choices = _flattenSelectOptions(
        option,
        modelOption: optionId == 'model',
      );
      for (final choice in choices) {
        if (choice.value == value) return choice;
      }
    }
    return null;
  }

  List<AssistantModelChoice> _choicesFor(
    _Conversation conversation,
    String optionId,
  ) {
    for (final option in conversation.configOptions) {
      if (option['id'] == optionId) {
        return _flattenSelectOptions(option, modelOption: optionId == 'model');
      }
    }
    return const [];
  }

  String _titleFromPrompt(String text) {
    final line = text.trim().split('\n').first.trim();
    if (line.isEmpty) return 'Session';
    final runes = line.runes.toList(growable: false);
    final prefix = String.fromCharCodes(runes.take(48));
    return runes.length > 48 ? '$prefix…' : prefix;
  }

  Future<void> _ensureStoredSessionsLoaded() async {
    if (_hostBacked || _storedSessionsLoaded) return;
    final load = _storedSessionsLoad ??= () async {
      try {
        _storedSessions = await _sessionStore.load();
      } catch (_) {
        _storedSessions = const [];
      }
      _storedSessionsLoaded = true;
    }();
    await load;
  }

  void _mergeStoredConversations() {
    if (_hostBacked || _storedSessions.isEmpty) return;
    final existingIds = {
      for (final conversation in _conversations) conversation.id,
    };
    for (final stored in _storedSessions) {
      if (stored.id.isEmpty || _isLocalPlaceholderId(stored.id)) continue;
      if (existingIds.contains(stored.id)) continue;
      final conversation = _Conversation(
        id: stored.id,
        name: stored.name.isEmpty ? 'Session' : stored.name,
      );
      _hydrateConversationFromStored(conversation, stored);
      conversation.hostStatus = 'offline';
      conversation.hostBusy = false;
      conversation.status = 'offline';
      _conversations.add(conversation);
      existingIds.add(stored.id);
    }
  }

  void _hydrateConversationFromStored(
    _Conversation conversation,
    AssistantStoredSession stored,
  ) {
    conversation.name = stored.name.isEmpty ? conversation.name : stored.name;
    conversation.model = stored.model;
    conversation.modelName = stored.modelName;
    conversation.provider = stored.provider;
    conversation.selectedModel = stored.selectedModel;
    conversation.reasoning = stored.reasoning;
    conversation.reasoningName = stored.reasoningName;
    conversation.selectedReasoning = stored.selectedReasoning;
    conversation.createdAt = stored.createdAt;
    conversation.updatedAt = stored.updatedAt;
    conversation.messageCount = stored.messageCount;
    conversation.tokenUsage = stored.usage;
    conversation.usageTurns
      ..clear()
      ..addAll(
        stored.usageTurns.take(AssistantSessionStore.maxTurnsPerSession),
      );
    conversation.usageUsed = stored.contextUsed ?? 0;
    conversation.usageSize = stored.contextSize ?? 0;
    conversation.configOptions = stored.configOptions;
    if (conversation.configOptions.isNotEmpty) {
      _syncSelectionFromConfig(conversation);
    }
  }

  void _hydrateConversationFromSummary(
    _Conversation conversation,
    AssistantSessionSummary summary,
  ) {
    if (summary.name.isNotEmpty) {
      final currentIsCustom =
          conversation.name.isNotEmpty &&
          !RegExp(r'^Session \d+$').hasMatch(conversation.name);
      final incomingIsGeneric = RegExp(r'^Session \d+$').hasMatch(summary.name);
      if (!currentIsCustom || !incomingIsGeneric) {
        conversation.name = summary.name;
      }
    }
    conversation.hostStatus = summary.offline ? 'offline' : summary.status;
    conversation.hostBusy = summary.offline ? false : summary.busy;
    if (summary.busy && !summary.offline) {
      conversation.runPhase = AssistantRunPhase.running;
    } else if (conversation.runPhase != AssistantRunPhase.stopping) {
      conversation.runPhase = AssistantRunPhase.idle;
    }
    if (summary.model.isNotEmpty) {
      conversation.model = assistantModelIdentity(summary.model).modelId;
    }
    if (summary.modelName.isNotEmpty) {
      conversation.modelName = summary.modelName;
    } else if (conversation.modelName.isEmpty &&
        conversation.model.isNotEmpty) {
      conversation.modelName = conversation.model;
    }
    if (summary.provider.isNotEmpty) conversation.provider = summary.provider;
    if (summary.reasoning.isNotEmpty || summary.offline) {
      conversation.reasoning = summary.reasoning;
    }
    if (summary.reasoningName.isNotEmpty) {
      conversation.reasoningName = summary.reasoningName;
    }
    if (summary.createdAt > 0) conversation.createdAt = summary.createdAt;
    if (summary.updatedAt > 0) conversation.updatedAt = summary.updatedAt;
    if (summary.messageCount > 0) {
      conversation.messageCount = summary.messageCount;
    }
    if (summary.usage.isReported) conversation.tokenUsage = summary.usage;
    if (summary.usageTurns.isNotEmpty) {
      conversation.usageTurns
        ..clear()
        ..addAll(
          summary.usageTurns.take(AssistantSessionStore.maxTurnsPerSession),
        );
    }
    if (summary.contextUsed != null) {
      conversation.usageUsed = summary.contextUsed!;
    }
    if (summary.contextSize != null) {
      conversation.usageSize = summary.contextSize!;
    }
    if (conversation.configOptions.isEmpty && summary.model.isNotEmpty) {
      final modelName = summary.modelName.isNotEmpty
          ? summary.modelName
          : assistantModelIdentity(summary.model).modelId;
      final provider = summary.provider;
      conversation.configOptions = [
        {
          'id': 'model',
          'currentValue': summary.model,
          'options': [
            {
              'group': provider,
              'name': provider.isNotEmpty ? provider : modelName,
              'options': [
                {'value': summary.model, 'name': modelName},
              ],
            },
          ],
        },
        if (summary.reasoning.isNotEmpty)
          {
            'id': 'reasoning_effort',
            'currentValue': summary.reasoning,
            'options': [
              {
                'value': summary.reasoning,
                'name': summary.reasoningName.isNotEmpty
                    ? summary.reasoningName
                    : summary.reasoning,
              },
            ],
          },
      ];
      _syncSelectionFromConfig(conversation);
    }
  }

  AssistantStoredSession _storedFromConversation(_Conversation conversation) =>
      AssistantStoredSession(
        id: conversation.id,
        name: conversation.name,
        model: conversation.model,
        modelName: conversation.modelName,
        provider: conversation.provider,
        reasoning: conversation.reasoning,
        reasoningName: conversation.reasoningName,
        selectedModel: conversation.selectedModel,
        selectedReasoning: conversation.selectedReasoning,
        createdAt: conversation.createdAt,
        updatedAt: conversation.updatedAt,
        messageCount: conversation.messageCount,
        usage: conversation.tokenUsage,
        usageTurns: List.unmodifiable(conversation.usageTurns),
        contextUsed: conversation.usageSize > 0 ? conversation.usageUsed : null,
        contextSize: conversation.usageSize > 0 ? conversation.usageSize : null,
        configOptions: conversation.configOptions,
      );

  Future<void> _persistSessions() async {
    if (_hostBacked) return;
    await _ensureStoredSessionsLoaded();
    final records = <AssistantStoredSession>[];
    for (final conversation in _conversations) {
      if (conversation.id.isEmpty || _isLocalPlaceholderId(conversation.id)) {
        continue;
      }
      records.add(_storedFromConversation(conversation));
    }
    final bounded = records.length > AssistantSessionStore.maxSessions
        ? records.sublist(records.length - AssistantSessionStore.maxSessions)
        : records;
    _storedSessions = List.unmodifiable(bounded);
    final snapshot = _storedSessions;
    final next = _sessionWriteChain
        .then((_) => _sessionStore.save(snapshot))
        .catchError((Object _) {});
    _sessionWriteChain = next;
    await next;
  }

  void _schedulePersistSessions() {
    if (_hostBacked || _disposed) return;
    _sessionPersistTimer?.cancel();
    _sessionPersistTimer = Timer(const Duration(milliseconds: 250), () {
      _sessionPersistTimer = null;
      if (!_disposed) unawaited(_persistSessions());
    });
  }

  int? _deltaCount(int? current, int? previous) {
    if (current == null) return null;
    if (previous == null) return current;
    final delta = current - previous;
    if (delta < 0) return null;
    return delta;
  }

  int? _sumCount(int? previous, int? reported) {
    if (previous == null) return reported;
    if (reported == null) return previous;
    return previous + reported;
  }

  bool _sameCounts(AssistantTokenUsage a, AssistantTokenUsage b) =>
      a.inputTokens == b.inputTokens &&
      a.outputTokens == b.outputTokens &&
      a.totalTokens == b.totalTokens &&
      a.thoughtTokens == b.thoughtTokens &&
      a.cachedReadTokens == b.cachedReadTokens &&
      a.cachedWriteTokens == b.cachedWriteTokens;

  bool _reportedLooksCumulative(
    AssistantTokenUsage previous,
    AssistantTokenUsage reported,
  ) {
    if (!previous.isReported) return true;
    bool notSmaller(int? before, int? after) =>
        before == null || after == null || after >= before;
    return notSmaller(previous.inputTokens, reported.inputTokens) &&
        notSmaller(previous.outputTokens, reported.outputTokens) &&
        notSmaller(previous.totalTokens, reported.totalTokens) &&
        notSmaller(previous.thoughtTokens, reported.thoughtTokens) &&
        notSmaller(previous.cachedReadTokens, reported.cachedReadTokens) &&
        notSmaller(previous.cachedWriteTokens, reported.cachedWriteTokens);
  }

  /// Applies a provider-reported usage value to one conversation.
  ///
  /// ACP's `PromptResponse.usage` is documented as a session cumulative
  /// snapshot; a harness that sends a per-turn value smaller than what we
  /// already saw is accumulated instead of replacing the session total. A
  /// harness that sends nothing leaves the previous totals untouched and the
  /// UI says usage was not reported.
  void _applyReportedUsage(
    _Conversation conversation,
    AssistantTokenUsage reported,
  ) {
    if (!reported.isReported) return;
    final previous = conversation.tokenUsage;
    final cumulative = _reportedLooksCumulative(previous, reported);
    AssistantTokenUsage totals;
    AssistantTokenUsage turn;
    if (cumulative) {
      totals = AssistantTokenUsage(
        inputTokens: reported.inputTokens ?? previous.inputTokens,
        outputTokens: reported.outputTokens ?? previous.outputTokens,
        totalTokens: reported.totalTokens ?? previous.totalTokens,
        thoughtTokens: reported.thoughtTokens ?? previous.thoughtTokens,
        cachedReadTokens:
            reported.cachedReadTokens ?? previous.cachedReadTokens,
        cachedWriteTokens:
            reported.cachedWriteTokens ?? previous.cachedWriteTokens,
      );
      turn = AssistantTokenUsage(
        inputTokens: _deltaCount(reported.inputTokens, previous.inputTokens),
        outputTokens: _deltaCount(reported.outputTokens, previous.outputTokens),
        totalTokens: _deltaCount(reported.totalTokens, previous.totalTokens),
        thoughtTokens: _deltaCount(
          reported.thoughtTokens,
          previous.thoughtTokens,
        ),
        cachedReadTokens: _deltaCount(
          reported.cachedReadTokens,
          previous.cachedReadTokens,
        ),
        cachedWriteTokens: _deltaCount(
          reported.cachedWriteTokens,
          previous.cachedWriteTokens,
        ),
      );
    } else {
      totals = AssistantTokenUsage(
        inputTokens: _sumCount(previous.inputTokens, reported.inputTokens),
        outputTokens: _sumCount(previous.outputTokens, reported.outputTokens),
        totalTokens: _sumCount(previous.totalTokens, reported.totalTokens),
        thoughtTokens: _sumCount(
          previous.thoughtTokens,
          reported.thoughtTokens,
        ),
        cachedReadTokens: _sumCount(
          previous.cachedReadTokens,
          reported.cachedReadTokens,
        ),
        cachedWriteTokens: _sumCount(
          previous.cachedWriteTokens,
          reported.cachedWriteTokens,
        ),
      );
      turn = reported;
    }
    conversation.tokenUsage = totals;
    if (cumulative && previous.isReported && _sameCounts(previous, reported)) {
      return;
    }
    if (!turn.isReported) return;
    conversation.usageTurns.add(
      AssistantUsageTurn(
        index: conversation.usageTurns.length + 1,
        usage: turn,
        at: DateTime.now().millisecondsSinceEpoch,
      ),
    );
    while (conversation.usageTurns.length >
        AssistantSessionStore.maxTurnsPerSession) {
      conversation.usageTurns.removeAt(0);
    }
  }

  /// Merges the client's session list into the local conversation records,
  /// keeping each existing transcript by id rather than replacing it.
  Future<void> _reloadSessions({
    bool reset = false,
    bool allowPlaceholder = true,
  }) async {
    final client = _client;
    if (!_hostBacked) {
      await _ensureStoredSessionsLoaded();
      _mergeStoredConversations();
    }
    // A placeholder the panel read before a real session connected is not a
    // session to keep as offline: it has never spoken to the harness.
    _conversations.removeWhere(
      (conversation) => _isLocalPlaceholderId(conversation.id),
    );
    if (_active != null && !_conversations.contains(_active)) _active = null;
    if (reset) {
      // A harness switch or reconnect starts a new client: keep the previous
      // conversations as offline records instead of dropping them, so the
      // session list survives the switch (read-only, marked offline). Cap the
      // retained list so it cannot grow without bound.
      if (_conversations.isEmpty) {
        _active = null;
      } else {
        for (final conversation in _conversations) {
          conversation.hostStatus = 'offline';
          conversation.hostBusy = false;
        }
        if (_conversations.length > 40) {
          final excess = _conversations.length - 40;
          _conversations.removeRange(0, excess);
        }
        if (_active != null && !_conversations.contains(_active)) {
          _active = null;
        }
      }
    }
    if (client == null) return;
    List<AssistantSessionSummary> summaries = const [];
    try {
      summaries = await client.listSessions();
    } catch (_) {
      // Keep what the controller knows when a list cannot be read.
    }
    if (summaries.isEmpty) {
      final id = client.sessionId;
      if (id != null && id.isNotEmpty) {
        final current = _active;
        summaries = [
          AssistantSessionSummary(
            id: id,
            name: current?.name ?? 'Session 1',
            active: true,
            busy: current?.hostBusy ?? false,
            status: (current?.hostBusy ?? false) ? 'working' : 'ready',
            model: current?.model ?? '',
            modelName: current?.modelName ?? '',
            provider: current?.provider ?? '',
            reasoning: current?.reasoning ?? '',
            reasoningName: current?.reasoningName ?? '',
            updatedAt: current?.updatedAt ?? 0,
            messageCount: current?.messageCount ?? 0,
            usage: current?.tokenUsage ?? AssistantTokenUsage.empty,
            usageTurns: current == null
                ? const []
                : List.unmodifiable(current.usageTurns),
            contextUsed: (current?.usageSize ?? 0) > 0
                ? current?.usageUsed
                : null,
            contextSize: (current?.usageSize ?? 0) > 0
                ? current?.usageSize
                : null,
          ),
        ];
      }
    }
    if (summaries.isEmpty && !allowPlaceholder) {
      // A harness switch or reconnect can leave the new harness with no
      // sessions while the previous conversation records still exist. Do not
      // silently drop them: keep them listed (read-only, marked offline) so a
      // harness switch never loses the conversation list.
      if (_conversations.isEmpty) {
        _active = null;
        return;
      }
      for (final conversation in _conversations) {
        conversation.hostStatus = 'offline';
        conversation.hostBusy = false;
      }
      return;
    }
    if (summaries.isNotEmpty) {
      final existing = {for (final c in _conversations) c.id: c};
      final merged = <_Conversation>[];
      for (final summary in summaries) {
        if (summary.id.isEmpty) continue;
        final conversation =
            existing.remove(summary.id) ??
            _Conversation(id: summary.id, name: summary.name);
        _hydrateConversationFromSummary(conversation, summary);
        merged.add(conversation);
      }
      // Conversations the current harness no longer lists (a harness switch or
      // a restart) stay listed read-only, marked offline, after the live ones.
      for (final conversation in existing.values) {
        conversation.hostStatus = 'offline';
        conversation.hostBusy = false;
        merged.add(conversation);
      }
      _conversations
        ..clear()
        ..addAll(merged);
    }
    String? target;
    for (final summary in summaries) {
      if (summary.active && summary.id.isNotEmpty) target = summary.id;
    }
    final clientId = client.sessionId;
    if ((target == null || !_conversations.any((c) => c.id == target)) &&
        clientId != null) {
      if (_conversations.any((c) => c.id == clientId)) target = clientId;
    }
    if (target != null) {
      _active = _conversations.where((c) => c.id == target).firstOrNull;
    }
    _active ??= _conversations.isEmpty ? null : _conversations.first;
    final active = _active;
    if (active != null) {
      if (client.configOptions.isNotEmpty) {
        active.configOptions = client.configOptions;
      }
      _syncSelectionFromConfig(active);
    }
    if (_conversations.isEmpty && allowPlaceholder) {
      final placeholder = _newConversationRecord();
      _conversations.add(placeholder);
      _active = placeholder;
    }
  }

  /// Re-reads the sessions from the client; the sessions sheet calls this
  /// before drawing so names, busy flags and models are current.
  Future<void> refreshSessions() async {
    if (_client == null || !_isConnected) {
      _notify();
      return;
    }
    await _reloadSessions(allowPlaceholder: false);
    _notify();
  }

  /// Rebuilds a Web conversation from the host's event log after a reload or
  /// when opening a session that was created in another page. Local clients
  /// keep the transcript in the controller and return no history.
  Future<void> _restoreHistoryIfNeeded(_Conversation conversation) async {
    if (conversation.entries.isNotEmpty) return;
    final client = _client;
    if (client == null) return;
    List<Map<String, Object?>> events;
    try {
      events = await client.sessionHistory(conversation.id);
    } catch (_) {
      return;
    }
    if (events.isEmpty || conversation.entries.isNotEmpty) return;
    for (final event in events) {
      final kind = event['kind'];
      if (kind == 'user') {
        final text = event['text'];
        if (text is String && text.isNotEmpty) {
          conversation.entries.add(
            AssistantEntry(
              id: _nextEntryIdFor(conversation),
              kind: AssistantEntryKind.user,
              text: text,
            ),
          );
        }
      } else if (kind == 'assistant') {
        // A semantic history entry: one complete assistant message (folded
        // from its token chunks), not a replay of every delta.
        final text = event['text'];
        if (text is String && text.isNotEmpty) {
          conversation.entries.add(
            AssistantEntry(
              id: _nextEntryIdFor(conversation),
              kind: AssistantEntryKind.assistant,
              text: text,
            ),
          );
        }
      } else if (kind == 'thought') {
        final text = event['text'];
        if (text is String && text.isNotEmpty) {
          conversation.entries.add(
            AssistantEntry(
              id: _nextEntryIdFor(conversation),
              kind: AssistantEntryKind.thought,
              title: (event['title'] as String?) ?? 'Thinking',
              text: text,
            ),
          );
        }
      } else if (kind == 'tool') {
        final content = event['content'];
        final rawInput = event['raw_input'];
        final detail = rawInput is Map || rawInput is List
            ? const JsonEncoder.withIndent('  ').convert(rawInput)
            : content is String
            ? content
            : '';
        conversation.entries.add(
          AssistantEntry(
            id:
                (event['tool_call_id'] as String?) ??
                _nextEntryIdFor(conversation),
            kind: AssistantEntryKind.tool,
            title: (event['title'] as String?) ?? 'Tool call',
            toolName: (event['tool_name'] as String?) ?? '',
            toolKind: (event['tool_kind'] as String?) ?? 'other',
            state: _toolState(event['status']),
            detail: detail,
          ),
        );
      } else if (kind == 'tool_result') {
        final id = event['tool_call_id'];
        if (id is String) {
          final existing = _entryByIdIn(conversation, id);
          if (existing != null) {
            existing.state = _toolState(event['status']);
          }
        }
      } else if (kind == 'update') {
        final update = event['update'];
        if (update is Map) _onUpdate(conversation.id, asObjectMap(update));
      } else if (kind == 'permission') {
        final requestId = event['request_id'];
        final request = event['request'];
        if (requestId != null && request is Map) {
          final client = _client;
          final session = conversation.id;
          unawaited(
            _onPermissionRequest(session, asObjectMap(request)).then((
              option,
            ) async {
              await client?.answerPermissionEvent(
                sessionId: session,
                requestId: requestId,
                optionId: option,
              );
            }),
          );
        }
      }
    }
    conversation.openAssistantEntryId = null;
    conversation.openThoughtEntryId = null;
    conversation.openAssistantMessageId = null;
    conversation.openThoughtMessageId = null;
    _notify();
  }

  /// Switches the active conversation without discarding the outgoing one.
  Future<void> switchSession(String id) async {
    if (_active?.id == id) return;
    final target = _conversationFor(id);
    if (target == null) return;
    if (target.hostStatus == 'offline') {
      _active = target;
      _errorMessage = null;
      _errorHint = null;
      await _restoreHistoryIfNeeded(target);
      _notify();
      return;
    }
    final client = _client;
    if (client != null && _isConnected) {
      try {
        await client.selectSession(id);
      } catch (error) {
        _errorMessage = error is AcpException
            ? error.message
            : 'The assistant could not switch sessions: $error';
        _notify();
        return;
      }
      target.configOptions = client.configOptions;
      _syncSelectionFromConfig(target);
      target.selectionError = null;
      _state = AssistantConnectionState.ready;
      _errorMessage = null;
    }
    _active = target;
    await _restoreHistoryIfNeeded(target);
    _notify();
  }

  /// Renames one conversation; returns false when the name was refused.
  Future<bool> renameSession(String id, String name) async {
    final trimmed = name.trim();
    if (trimmed.isEmpty || trimmed.length > 120) return false;
    final conversation = _conversationFor(id);
    if (conversation == null) return false;
    final client = _client;
    if (client != null && _isConnected) {
      try {
        await client.renameSession(id, trimmed);
      } catch (error) {
        _errorMessage = error is AcpException
            ? error.message
            : 'The assistant could not rename that session: $error';
        _notify();
        return false;
      }
    }
    conversation.name = trimmed;
    conversation.updatedAt = DateTime.now().millisecondsSinceEpoch;
    unawaited(_persistSessions());
    _notify();
    return true;
  }

  /// Deletes one conversation. A workspace always keeps at least one session,
  /// so deleting the last one starts a fresh conversation rather than a dead end.
  Future<bool> deleteSession(String id) async {
    final conversation = _conversationFor(id);
    if (conversation == null) return false;
    final client = _client;
    if (client != null && _isConnected) {
      try {
        await client.deleteSession(id);
      } catch (error) {
        _errorMessage = error is AcpException
            ? error.message
            : 'The assistant could not delete that session: $error';
        _notify();
        return false;
      }
    }
    conversation.permissionCompleter?.complete(null);
    conversation.permissionCompleter = null;
    conversation.pendingPermission = null;
    _conversations.remove(conversation);
    _storedSessions = _storedSessions
        .where((stored) => stored.id != id)
        .toList(growable: false);
    if (identical(_active, conversation)) _active = null;
    if (client != null && _isConnected) {
      await _reloadSessions(allowPlaceholder: false);
      if (_conversations.isEmpty) {
        await newConversation();
      } else {
        _active ??= _conversations.first;
        await _restoreHistoryIfNeeded(_active!);
      }
    } else if (_conversations.isNotEmpty && _active == null) {
      _active = _conversations.first;
    }
    unawaited(_persistSessions());
    _notify();
    return true;
  }

  List<AssistantModelChoice> get modelChoices => _choicesFor(_current, 'model');

  List<AssistantModelChoice> get reasoningChoices =>
      _choicesFor(_current, _reasoningOptionId(_current));

  Future<void> initialize() {
    final existing = _loadingSettings;
    if (existing != null) return existing;
    final future = _loadSettings();
    _loadingSettings = future;
    return future.catchError((Object error, StackTrace stack) {
      if (identical(_loadingSettings, future)) _loadingSettings = null;
      Error.throwWithStackTrace(error, stack);
    });
  }

  Future<void> _loadSettings() async {
    if (_hostBacked) {
      // The host owns the harness and the workspace preferences; a browser
      // cannot read the app support directory. Ask the host before rendering
      // the selector or connecting, so a saved harness is never replaced by
      // the Auto-detect default on a fresh page load.
      var loaded = const AssistantSettings(autoApprove: true);
      try {
        final status = await detectRemoteAssistant();
        if (status.isNotEmpty) {
          loaded = AssistantSettings.fromRemoteStatus(status);
        }
      } catch (_) {
        // An unreachable host still lets the panel show its connection error;
        // the defaults here are only for this failed read.
      }
      _settings = loaded;
      _settingsReady = true;
      _notify();
      // The host-backed path still owns the agent workspace on disk: the
      // harness runs with it as its working directory and reaches the live
      // project through its `tools/or` launcher. Install/refresh it in the
      // background (not awaited, so the settings-ready frame keeps its
      // existing timing); a fresh machine would otherwise fall back to $HOME
      // with no AGENTS.md and no `tools/or`. The Rust side writes
      // `or-cli.json` and `tools/or` on connect when it finds this workspace.
      unawaited(_ensureAgentWorkspace());
      return;
    }
    _settings = await _settingsStore.load();
    await _ensureAgentWorkspace();
    _settingsReady = true;
    _notify();
  }

  /// Installs the bundled workspace once and keeps its runtime files current.
  ///
  /// A failure is not fatal: the panel falls back to the project folder so the
  /// assistant still works when application support is unavailable (for example
  /// in a widget test).
  Future<void> _ensureAgentWorkspace() {
    if (_agentWorkspacePath.isNotEmpty) return Future<void>.value();
    // Single-flight: the host-backed startup starts the install without
    // awaiting it, and a connect that arrives before it finishes must wait for
    // the SAME install rather than starting a second one (two installers
    // writing the same 87 files can interleave).
    return _agentWorkspaceInstall ??= _installAgentWorkspace();
  }

  Future<void> _installAgentWorkspace() async {
    try {
      final support = await _supportDirectory();
      final bundle = await loadAgentWorkspaceBundle();
      final workspace = await AgentWorkspace.install(
        directory: Directory(
          '${support.path}${Platform.pathSeparator}$agentWorkspaceDirectoryName',
        ),
        bundle: bundle,
      );
      _agentWorkspace = workspace;
      _agentWorkspacePath = workspace.path;
      await _writeWorkspaceRuntimeFiles();
    } catch (_) {
      _agentWorkspace = null;
      _agentWorkspacePath = '';
    } finally {
      _agentWorkspaceInstall = null;
    }
  }

  /// Keeps `project.json`, `or-cli.json` and `tools/or` in step with the app.
  Future<void> _writeWorkspaceRuntimeFiles() async {
    final workspace = _agentWorkspace;
    if (workspace == null) return;
    try {
      if (_projectPath.isNotEmpty || _descriptorPath.isNotEmpty) {
        await workspace.writeProjectMarker(
          projectName: _projectName,
          projectPath: _projectPath,
          descriptorPath: _descriptorPath,
        );
      }
      final orCli = _orCliPath;
      if (orCli != null && orCli.isNotEmpty) {
        await workspace.writeOrCli(orCli);
      }
    } catch (_) {
      // The workspace stays usable; the agent reports a missing tool if it is
      // asked for before the next connection rewrites it.
    }
  }

  /// Records the open project and writes the MCP pointer. The workspace choice is
  /// independent of the project, so opening another project does not silently
  /// move the agent's files.
  Future<void> updateProject({
    required String descriptorPath,
    required String projectPath,
    required String projectName,
  }) async {
    final changed =
        descriptorPath != _descriptorPath ||
        projectPath != _projectPath ||
        projectName != _projectName;
    if (!changed && (_pointerPath != null || _hostBacked)) return;
    _descriptorPath = descriptorPath;
    _projectPath = projectPath;
    _projectName = projectName;
    // The host rewrites its own session pointer before every prompt; the page
    // must not try to write files, and it also cannot read the host's
    // descriptor path. Project identity still reaches the controller for the
    // prompt appendix and the panel's project label.
    if (_hostBacked) {
      await setAssistantHostTarget(
        descriptorPath: descriptorPath,
        projectPath: projectPath,
        projectName: projectName,
      );
      // Keep the installed workspace's `project.json` and `tools/or` in step
      // with the project the window is editing, as the non-host path does.
      await _writeWorkspaceRuntimeFiles();
      _notify();
      return;
    }
    await _ensureAgentWorkspace();
    await _writeWorkspaceRuntimeFiles();
    await _writePointer();
    _notify();
  }

  /// Publishes the editor focus, skipping a context the panel already has.
  void setContext(AssistantEditorContext context) {
    if (_context == context) return;
    _context = context;
    _notify();
  }

  /// Changes the session workspace and restarts the conversation so the
  /// agent's working directory and file tools match the choice.
  Future<void> changeWorkspace(String path) async {
    if (_hostBacked) {
      // A browser cannot hand the host a folder; the host uses the open
      // project's folder. The panel hides this control on the web.
      _notify();
      return;
    }
    if (path.isEmpty || path == workspace) return;
    _settings = await _settingsStore.update(
      (current) => current.copyWith(
        workspaceMode: AssistantWorkspaceMode.custom,
        workspacePath: path,
      ),
    );
    _notify();
    if (_isConnected) {
      // The harness process cwd and its overlay persona are fixed when it starts,
      // so a new session alone would keep editing the old folder. Restart it.
      await _restartClientForSettings();
    }
  }

  /// Restarts the local harness with the current settings and workspace.
  Future<void> _restartClientForSettings() async {
    if (_state == AssistantConnectionState.connecting) return;
    final client = _client;
    if (client != null) {
      _closing = true;
      try {
        await client.dispose();
      } catch (_) {
        // A harness already gone is still safe to replace.
      }
      _closing = false;
    }
    _client = null;
    _state = AssistantConnectionState.idle;
    _errorMessage = null;
    _errorHint = null;
    _notify();
    await connect();
  }

  /// Explicitly restarts the assistant, keeping the current workspace.
  Future<void> reconnect() async {
    if (_disposed || _state == AssistantConnectionState.connecting) return;
    if (_hostBacked) {
      if (_client == null || !_isConnected) {
        _state = AssistantConnectionState.idle;
        await connect();
        return;
      }
      try {
        await _applyRemoteWorkspace(
          _settings.workspaceMode,
          _settings.workspacePath,
        );
      } catch (error) {
        _state = AssistantConnectionState.error;
        _errorMessage = error is AcpException
            ? error.message
            : 'The assistant could not reconnect: $error';
        _notify();
      }
      return;
    }
    await _restartClientForSettings();
  }

  Future<void> connect() async {
    if (_state == AssistantConnectionState.connecting || _isConnected) return;
    if (_hostBacked) {
      await _connectRemote();
      return;
    }
    _state = AssistantConnectionState.connecting;
    _errorMessage = null;
    _errorHint = null;
    _notify();
    try {
      await initialize();
      // ADR 0009: the harness is an external host program that boots with the
      // user's provider credentials, needs the host's Node/runtime toolchain
      // and edits the project through the host's local IPC bridge. A Flatpak
      // sandbox has none of that (its `/tmp` is private and its home is
      // ~/.var/app/<id>), so say so truthfully instead of reporting a session
      // that could never edit the project.
      if (HostPlatform.current().isFlatpakSandbox) {
        throw const AssistantHarnessFailure(
          'The Assistant cannot start an ACP harness inside the Flatpak '
          'sandbox.',
          hint:
              'The harness needs the host\'s runtime, credentials and IPC '
              'bridge. Use the .deb build to run the Assistant.',
        );
      }
      final directory = await _assistantDirectory();
      final patchFile = File(
        '${directory.path}${Platform.pathSeparator}harness.patch.yml',
      );
      final launch = await resolveHarnessLaunch(
        settings: _settings,
        patchPath: patchFile.path,
      );
      if (launch == null) {
        throw const AssistantHarnessFailure(
          'No ACP harness was found where the assistant can start it.',
          hint:
              'Choose a harness in Assistant settings, install DeepSeek Harness, '
              'Claude Code, Codex, OpenCode, Antigravity or Pi, or point at '
              'another ACP command.',
        );
      }
      final orCli = await resolveOrCliPath(settings: _settings);
      if (orCli == null) {
        throw const AssistantHarnessFailure(
          'The or CLI was not found, so the assistant cannot edit the project.',
          hint: 'Use a packaged build that ships the CLI, build it once with `cargo build -p or_cli`, or set its path in Assistant settings.',
        );
      }
      final cliFailure = await probeOrCli(orCli);
      if (cliFailure != null) {
        throw AssistantHarnessFailure(
          'The or CLI at $orCli could not run.',
          hint:
              '$cliFailure\nChoose a working CLI in Assistant settings, or use '
              'the packaged build whose CLI sits beside the app.',
        );
      }
      _harnessPath = launch.executable;
      _harnessLabel = launch.label;
      _orCliPath = orCli;
      await _ensureAgentWorkspace();
      await _writeWorkspaceRuntimeFiles();
      final overlay = await findHarnessOverlay();
      _overlayProfile = overlay?.profile;
      await patchFile.writeAsString(
        buildHarnessPatch(
          overlay: overlay,
          workspace: workspace,
          projectName: _projectName.isEmpty ? 'Untitled project' : _projectName,
        ),
      );
      await _writePointer();
      final pointerPath = _pointerPath;
      if (pointerPath == null) {
        throw const AssistantHarnessFailure(
          'The assistant could not write its session pointer.',
        );
      }
      final cwd = Directory(workspace).existsSync()
          ? workspace
          : Directory.current.path;
      _lastCwd = cwd;
      // No MCP server is registered: the shared Agent workspace's `tools/or`
      // CLI is the one surface for every ACP harness. Point the workspace
      // wrapper at this build's CLI.
      _lastMcpServers = const [];
      final installedWorkspace = _agentWorkspace;
      if (installedWorkspace != null && installedWorkspace.path.isNotEmpty) {
        try {
          await installedWorkspace.writeOrCli(orCli);
        } catch (_) {
          // The wrapper is rewritten on the next connection; the CLI may still
          // be reachable through an existing pointer.
        }
      }
      final client = _clientFactory(
        onUpdate: _onUpdate,
        onPermissionRequest: _onPermissionRequest,
        onExit: _onExit,
      );
      _client = client;
      await client.start(
        executable: launch.executable,
        arguments: launch.arguments,
        workingDirectory: cwd,
        cwd: cwd,
        mcpServers: _lastMcpServers,
      );
      _state = AssistantConnectionState.ready;
      _errorMessage = null;
      _errorHint = null;
      await _reloadSessions(reset: true);
      await _restoreHistoryIfNeeded(_current);
      await _applyPreferredOptions();
      _notify();
    } catch (error) {
      _closing = true;
      await _client?.dispose();
      _closing = false;
      _client = null;
      _state = AssistantConnectionState.error;
      _errorMessage = error is AssistantHarnessFailure
          ? error.message
          : error is AcpException
          ? error.message
          : 'The assistant could not start: $error';
      final message = _errorMessage ?? '';
      final authFailure =
          error is AcpException &&
          (message.toLowerCase().contains('authentication') ||
              message.toLowerCase().contains('sign in') ||
              message.toLowerCase().contains('login'));
      _errorHint = error is AssistantHarnessFailure
          ? error.hint
          : authFailure
          ? 'Sign in to the harness with its own terminal login, then retry.'
          : null;
      _notify();
    }
  }

  /// Installs the ACP adapter of one harness into OR's managed folder on the
  /// host and connects the Assistant with it in one step.
  ///
  /// The host runs `npm install` itself into `<app_data_root>/assistant/adapters/<kind>`
  /// (no sudo/Admin) and then connects; this returns the host's answer so the
  /// settings dialog can show the result or the real stderr tail. The selected
  /// harness is remembered so a later reconnect uses it.
  Future<Map<String, Object?>> installAcpAdapterAndConnect(String kind) async {
    if (!_hostBacked) {
      return const {
        'ok': false,
        'code': 'ASSISTANT_HOST_UNAVAILABLE',
        'message':
            'Installing an ACP adapter in place is a host action; this build '
            'has no host Assistant service.',
      };
    }
    final probe = _clientFactory(
      onUpdate: (_, _) {},
      onPermissionRequest: (_, _) async => null,
      onExit: (_, _) {},
    );
    Map<String, Object?> answer = const {};
    try {
      answer = await probe.installAcpAdapter(kind: kind, connect: true);
    } on Object catch (error) {
      answer = {
        'ok': false,
        'code': 'ASSISTANT_ADAPTER_INSTALL_FAILED',
        'message': error is AcpException ? error.message : '$error',
      };
    } finally {
      await probe.dispose();
    }
    if (answer['ok'] == true) {
      // Remember the harness so the next connect (and the status read the
      // dialog does after this) uses the adapter that was just installed.
      await _rememberHarnessKind(kind);
      if (answer['connected'] == true) {
        // The host already opened the session; adopt it rather than starting a
        // second one.
        await _connectRemote();
      }
    }
    return answer;
  }

  Future<void> _rememberHarnessKind(String kind) async {
    final parsed = assistantHarnessKindFromPreference(kind);
    if (parsed == AssistantHarnessKind.auto) return;
    await updateSettings((current) => current.copyWith(harnessKind: parsed));
  }

  /// Asks the host which ACP harnesses it can actually start.
  ///
  /// A browser cannot look in `~/.local/bin`; the host already publishes the
  /// same detection the desktop uses at `/api/assistant/status`. Returns an
  /// empty map on a desktop build, where the local detector is the truth.
  Future<Map<String, Object?>> detectRemoteAssistant() async {
    if (!_hostBacked) return const {};
    final probe = _clientFactory(
      onUpdate: (_, _) {},
      onPermissionRequest: (_, _) async => null,
      onExit: (_, _) {},
    );
    try {
      return await probe.remoteStatus();
    } finally {
      await probe.dispose();
    }
  }

  /// Starts the host-owned ACP session for a browser page.
  ///
  /// Everything that needs the host's filesystem — finding the harness,
  /// installing the workspace and writing the session pointer — happens
  /// behind `/api/assistant/connect`. The page receives
  /// only what the panel draws: the session id, model choices, agent info and
  /// the workspace the host selected.
  Future<void> _connectRemote() async {
    _state = AssistantConnectionState.connecting;
    _errorMessage = null;
    _errorHint = null;
    _notify();
    try {
      await initialize();
      // The host resolves the harness working directory from the installed
      // agent workspace; a connect that arrives while the startup install is
      // still running must wait for it (single-flight) or the harness would
      // start in $HOME with no tools/or.
      await _ensureAgentWorkspace();
      final client = _clientFactory(
        onUpdate: _onUpdate,
        onPermissionRequest: _onPermissionRequest,
        onExit: _onExit,
      );
      _client = client;
      // The page cannot detect a harness itself. It sends the kind the person
      // chose so the host does not silently fall back to its own order.
      client.configureRemoteHarness(
        kind: _settings.harnessKind.wireName,
        path: _settings.harnessPath,
      );
      await client.start(
        executable: '',
        arguments: const [],
        workingDirectory: '',
        cwd: '',
        mcpServers: const [],
      );
      _harnessLabel = client.label;
      _remoteWorkspace = client.workspace;
      final workspaceMode = switch (client.remoteWorkspaceMode) {
        'project' => AssistantWorkspaceMode.project,
        'custom' => AssistantWorkspaceMode.custom,
        _ => AssistantWorkspaceMode.agent,
      };
      _settings = _settings.copyWith(
        workspaceMode: workspaceMode,
        workspacePath: workspaceMode == AssistantWorkspaceMode.custom
            ? client.remoteWorkspacePath
            : '',
      );
      _harnessPath = client.remoteHarnessPath.isEmpty
          ? null
          : client.remoteHarnessPath;
      _overlayProfile = client.remoteOverlayProfile.isEmpty
          ? null
          : client.remoteOverlayProfile;
      _orCliPath = null;
      _lastCwd = '';
      _lastMcpServers = const [];
      _state = AssistantConnectionState.ready;
      _errorMessage = null;
      _errorHint = null;
      await _reloadSessions(reset: true);
      await _restoreHistoryIfNeeded(_current);
      await _applyPreferredOptions();
      _notify();
    } catch (error) {
      _closing = true;
      await _client?.dispose();
      _closing = false;
      _client = null;
      _state = AssistantConnectionState.error;
      _errorMessage = error is AcpException
          ? error.message
          : 'The assistant could not start: $error';
      final message = (_errorMessage ?? '').toLowerCase();
      final authFailure =
          message.contains('authentication') ||
          message.contains('sign in') ||
          message.contains('login') ||
          message.contains('api key') ||
          message.contains('unauthorized');
      _errorHint = authFailure
          ? 'Sign in or configure credentials directly in the harness '
                '(${_settings.harnessKind.label}) from its own terminal, then retry.'
          : null;
      _notify();
    }
  }

  Future<void> newConversation() async {
    final client = _client;
    if (client == null || !_isConnected) {
      final current = _active;
      if (current != null) {
        current.clearTranscript();
        current.localBusy = false;
        current.errorMessage = null;
      }
      await connect();
      return;
    }
    try {
      await client.newSession(cwd: _lastCwd, mcpServers: _lastMcpServers);
      _state = AssistantConnectionState.ready;
      _errorMessage = null;
      _errorHint = null;
      final id = client.sessionId;
      await _reloadSessions(reset: false);
      _Conversation? created;
      if (id != null && id.isNotEmpty) {
        created = _conversationFor(id);
      }
      if (created == null) {
        created = _newConversationRecord();
        _conversations.add(created);
      }
      _active = created;
      created.clearTranscript();
      created.localBusy = false;
      created.hostBusy = false;
      created.errorMessage = null;
      created.status = 'ready';
      created.hostStatus = 'ready';
      created.createdAt = DateTime.now().millisecondsSinceEpoch;
      created.updatedAt = created.createdAt;
      created.messageCount = 0;
      created.configOptions = client.configOptions;
      _syncSelectionFromConfig(created);
      if (created.name.isEmpty) created.name = 'Session ${_sessionNumber + 1}';
      await _applyPreferredOptions();
      unawaited(_persistSessions());
    } catch (error) {
      _state = AssistantConnectionState.error;
      _errorMessage =
          'The assistant could not start a new conversation: $error';
    }
    _notify();
  }

  /// Sends [text] as a prompt on the active conversation (or steers a running
  /// turn to it).
  ///
  /// Returns `true` when the prompt was handed to the assistant client, and
  /// `false` when it was refused before anything left this device — offline,
  /// not connected, no client, a superseded stop, or a session the client
  /// could not reach. A caller that clears its composer optimistically uses
  /// this answer to put the refused text back.
  Future<bool> send(String text) async {
    final trimmed = text.trim();
    if (trimmed.isEmpty) return false;
    if (_current.hostStatus == 'offline') return false;
    if (!_isConnected) {
      await connect();
      if (!_isConnected) return false;
    }
    final client = _client;
    if (client == null) return false;
    final conversation = _current;
    // Steer while running: stop the active turn atomically on the host, then
    // submit the new prompt on the same session. Stop wins over the old run.
    if (conversation.busy) {
      final previousToken = conversation.runToken;
      conversation.runToken++;
      conversation.runPhase = AssistantRunPhase.stopping;
      conversation.localBusy = false;
      conversation.hostBusy = false;
      _notify();
      try {
        if (client is AssistantRunStopper) {
          await (client as AssistantRunStopper).stopRun();
        } else {
          client.cancel();
        }
      } on Object {
        // The new prompt below is still the authority; a host that already
        // stopped answers it normally.
      }
      if (conversation.runToken != previousToken + 1) return false;
    }
    if (client.sessionId != conversation.id) {
      try {
        await client.selectSession(conversation.id);
      } catch (error) {
        conversation.entries.add(
          AssistantEntry(
            id: _nextEntryIdFor(conversation),
            kind: AssistantEntryKind.error,
            text: error is AcpException
                ? error.message
                : 'The assistant could not reach that session: $error',
            retryText: trimmed,
          ),
        );
        conversation.runPhase = AssistantRunPhase.error;
        _notify();
        return false;
      }
    }
    if (conversation.messageCount == 0 &&
        conversation.name.startsWith('Session ')) {
      conversation.name = _titleFromPrompt(trimmed);
    }
    conversation.messageCount++;
    conversation.updatedAt = DateTime.now().millisecondsSinceEpoch;
    conversation.entries.add(
      AssistantEntry(
        id: _nextEntryIdFor(conversation),
        kind: AssistantEntryKind.user,
        text: trimmed,
      ),
    );
    conversation.openAssistantEntryId = null;
    conversation.openThoughtEntryId = null;
    conversation.openAssistantMessageId = null;
    conversation.openThoughtMessageId = null;
    final token = ++conversation.runToken;
    conversation.stopTimer?.cancel();
    conversation.stopTimer = null;
    conversation.runPhase = AssistantRunPhase.submitting;
    conversation.localBusy = true;
    _notify();
    try {
      final reported = await client.prompt(
        trimmed + _context.toPromptAppendix(),
      );
      if (token != conversation.runToken) return false;
      conversation.runPhase = AssistantRunPhase.running;
      if (reported != null && identical(_client, client)) {
        _applyReportedUsage(conversation, reported);
      }
    } catch (error) {
      if (token != conversation.runToken) return true;
      conversation.entries.add(
        AssistantEntry(
          id: _nextEntryIdFor(conversation),
          kind: AssistantEntryKind.error,
          text: error is AcpException
              ? '${error.message}${error.stderrTail.isEmpty ? '' : '\n${error.stderrTail}'}'
              : '$error',
          retryText: trimmed,
        ),
      );
      conversation.runPhase = AssistantRunPhase.error;
      if (error is AcpException && error.code == 'ACP_EXITED') {
        _state = AssistantConnectionState.stopped;
      }
    } finally {
      if (token == conversation.runToken) {
        conversation.stopTimer?.cancel();
        conversation.stopTimer = null;
        conversation.localBusy = false;
        conversation.hostBusy = false;
        if (conversation.runPhase != AssistantRunPhase.error) {
          conversation.runPhase = AssistantRunPhase.idle;
        }
        conversation.openAssistantEntryId = null;
        conversation.openThoughtEntryId = null;
        conversation.openAssistantMessageId = null;
        conversation.openThoughtMessageId = null;
        conversation.updatedAt = DateTime.now().millisecondsSinceEpoch;
        _notify();
        unawaited(_persistSessions());
      }
    }
    return true;
  }

  void cancel() {
    final conversation = _current;
    if (!conversation.busy &&
        conversation.runPhase != AssistantRunPhase.error) {
      return;
    }
    final token = ++conversation.runToken;
    conversation.runPhase = AssistantRunPhase.stopping;
    conversation.stopTimer?.cancel();
    conversation.localBusy = false;
    conversation.hostBusy = false;
    _notify();
    final client = _client;
    void finish() {
      if (token != conversation.runToken) return;
      conversation.stopTimer?.cancel();
      conversation.stopTimer = null;
      conversation.localBusy = false;
      conversation.hostBusy = false;
      conversation.openAssistantEntryId = null;
      conversation.openThoughtEntryId = null;
      conversation.openAssistantMessageId = null;
      conversation.openThoughtMessageId = null;
      conversation.runPhase = AssistantRunPhase.idle;
      _notify();
    }

    // Fail-safe: the UI must return to Send even if the host never answers.
    conversation.stopTimer = Timer(const Duration(milliseconds: 1500), finish);
    if (client == null) {
      finish();
      return;
    }
    if (client is AssistantRunStopper) {
      unawaited(
        (client as AssistantRunStopper).stopRun().then<void>(
          (_) => finish(),
          onError: (_) => finish(),
        ),
      );
    } else {
      client.cancel();
      finish();
    }
  }

  String _selectionFailure(Object error) {
    if (error is AcpException) {
      final message = error.message.trim();
      if (message.isNotEmpty) return message;
    }
    return 'The selection could not be changed: $error';
  }

  Future<void> setModel(String value) async {
    if (value.isEmpty || value == _selectedModel) return;
    final conversation = _current;
    if (conversation.hostStatus == 'offline') {
      conversation.selectionError = 'This session was saved from an earlier run. Start a new session to change its model.';
      _notify();
      return;
    }
    final previousSelectedModel = conversation.selectedModel;
    final previousModel = conversation.model;
    final previousModelName = conversation.modelName;
    final previousProvider = conversation.provider;
    final previousReasoning = conversation.selectedReasoning;
    final previousConfig = conversation.configOptions;
    if (_isConnected) {
      final client = _client;
      if (client == null) return;
      try {
        if (client.sessionId != conversation.id) {
          await client.selectSession(conversation.id);
        }
        if (!identical(_client, client) ||
            client.sessionId != conversation.id) {
          return;
        }
        await client.setConfigOption('model', value);
        if (!identical(_client, client) ||
            client.sessionId != conversation.id) {
          return;
        }
        conversation.configOptions = client.configOptions;
        conversation.selectionError = null;
        _syncSelectionFromConfig(conversation);
        final reasoningChoices = _choicesFor(
          conversation,
          _reasoningOptionId(conversation),
        );
        if (reasoningChoices.any(
              (choice) => choice.value == previousReasoning,
            ) &&
            previousReasoning != conversation.selectedReasoning) {
          await setReasoning(previousReasoning);
        }
      } catch (error) {
        conversation.configOptions = previousConfig;
        _syncSelectionFromConfig(conversation);
        conversation.selectedModel = previousSelectedModel;
        conversation.model = previousModel;
        conversation.modelName = previousModelName;
        conversation.provider = previousProvider;
        conversation.selectionError = _selectionFailure(error);
        _notify();
        return;
      }
    } else {
      conversation.selectedModel = value;
      conversation.selectionError = null;
      final choice = _choiceFor(conversation, 'model', value);
      if (choice != null) {
        conversation.model = choice.modelIdentifier;
        conversation.modelName = choice.name;
        conversation.provider = choice.providerLabel;
      } else {
        final identity = assistantModelIdentity(value);
        conversation.model = identity.modelId;
        conversation.modelName = identity.modelId;
        conversation.provider = identity.providerId;
      }
    }
    // A change to the file, not a copy of it: the runtime panel pins a harness
    // path in the same file. A browser keeps the same preference in memory so
    // switching models or sessions within the page reapplies it consistently.
    _settings = _settings.copyWith(modelValue: value);
    if (!_hostBacked) {
      unawaited(
        _settingsStore
            .update((current) => current.copyWith(modelValue: value))
            .then((next) {
              _settings = next;
            })
            .catchError((Object _) {}),
      );
    }
    unawaited(_persistSessions());
    _notify();
  }

  Future<void> setReasoning(String value) async {
    if (value == _selectedReasoning) return;
    final conversation = _current;
    if (conversation.hostStatus == 'offline') {
      conversation.selectionError = 'This session was saved from an earlier run. Start a new session to change its reasoning level.';
      _notify();
      return;
    }
    final previous = conversation.selectedReasoning;
    final previousReasoning = conversation.reasoning;
    final previousReasoningName = conversation.reasoningName;
    final previousConfig = conversation.configOptions;
    if (_isConnected) {
      final client = _client;
      if (client == null) return;
      try {
        if (client.sessionId != conversation.id) {
          await client.selectSession(conversation.id);
        }
        if (!identical(_client, client) ||
            client.sessionId != conversation.id) {
          return;
        }
        await client.setConfigOption(_reasoningOptionId(conversation), value);
        if (!identical(_client, client) ||
            client.sessionId != conversation.id) {
          return;
        }
        conversation.configOptions = client.configOptions;
        conversation.selectionError = null;
        _syncSelectionFromConfig(conversation);
      } catch (error) {
        conversation.configOptions = previousConfig;
        _syncSelectionFromConfig(conversation);
        conversation.selectedReasoning = previous;
        conversation.reasoning = previousReasoning;
        conversation.reasoningName = previousReasoningName;
        conversation.selectionError = _selectionFailure(error);
        _notify();
        return;
      }
    } else {
      conversation.selectedReasoning = value;
      conversation.reasoning = value;
      final optionId = _reasoningOptionId(conversation);
      conversation.reasoningName =
          _choiceFor(conversation, optionId, value)?.name ?? value;
      conversation.selectionError = null;
    }
    _settings = _settings.copyWith(reasoningValue: value);
    if (!_hostBacked) {
      unawaited(
        _settingsStore
            .update((current) => current.copyWith(reasoningValue: value))
            .then((next) {
              _settings = next;
            })
            .catchError((Object _) {}),
      );
    }
    unawaited(_persistSessions());
    _notify();
  }

  Future<void> _applyRemoteWorkspace(
    AssistantWorkspaceMode mode,
    String path,
  ) async {
    final requestedMode = mode.name;
    final requestedPath = mode == AssistantWorkspaceMode.custom
        ? path.trim()
        : '';
    final client = _client;
    if (client != null && _isConnected) {
      client.configureRemoteHarness(
        kind: _settings.harnessKind.wireName,
        path: _settings.harnessPath,
      );
      await client.changeWorkspace(mode: requestedMode, path: requestedPath);
      _conversations.clear();
      _active = null;
      _remoteWorkspace = client.workspace;
      _state = AssistantConnectionState.ready;
      _errorMessage = null;
      _errorHint = null;
      await _reloadSessions(reset: true);
      await _restoreHistoryIfNeeded(_current);
      await _applyPreferredOptions();
      _notify();
      return;
    }
    final probe = _clientFactory(
      onUpdate: (_, _) {},
      onPermissionRequest: (_, _) async => null,
      onExit: (_, _) {},
    );
    try {
      probe.configureRemoteHarness(
        kind: _settings.harnessKind.wireName,
        path: _settings.harnessPath,
      );
      await probe.changeWorkspace(mode: requestedMode, path: requestedPath);
      if (probe.workspace.isNotEmpty) _remoteWorkspace = probe.workspace;
    } finally {
      await probe.dispose();
    }
    _notify();
  }

  /// Applies a change to the stored preferences and adopts the result.
  ///
  /// The input is a change rather than a value on purpose: the Settings screen
  /// pins a harness path in the same file, so a dialog that saved the copy it
  /// opened with would put that copy back over the pin.
  Future<bool> updateSettings(
    AssistantSettings Function(AssistantSettings current) change,
  ) async {
    final previousWorkspace = workspace;
    final before = _settings;
    if (_hostBacked) {
      final next = change(_settings);
      final workspaceChanged =
          next.workspaceMode != before.workspaceMode ||
          next.workspacePath != before.workspacePath;
      final harnessChanged =
          next.harnessKind != before.harnessKind ||
          next.harnessPath != before.harnessPath;
      final reasoningChanged = next.reasoningValue != before.reasoningValue;
      _settings = next;
      _notify();
      if (workspaceChanged || harnessChanged) {
        try {
          await _applyRemoteWorkspace(next.workspaceMode, next.workspacePath);
          return true;
        } catch (error) {
          _settings = before;
          _errorMessage = error is AcpException
              ? error.message
              : 'The workspace could not be changed: $error';
          _notify();
          return false;
        }
      }
      if (reasoningChanged && _isConnected) {
        try {
          await _applyPreferredOptions();
        } catch (_) {
          // The provider may not expose reasoning effort; the session stays usable.
        }
      }
      return true;
    }
    _settings = await _settingsStore.update(change);
    final settings = _settings;
    final workspaceChoiceChanged =
        settings.workspaceMode != before.workspaceMode ||
        settings.workspacePath != before.workspacePath;
    final harnessChanged =
        settings.harnessKind != before.harnessKind ||
        settings.harnessPath != before.harnessPath ||
        settings.orCliPath != before.orCliPath;
    await _ensureAgentWorkspace();
    await _writeWorkspaceRuntimeFiles();
    _notify();
    if ((workspaceChoiceChanged && workspace != previousWorkspace) ||
        harnessChanged) {
      if (_isConnected) await _restartClientForSettings();
      return true;
    }
    if (settings.reasoningValue != before.reasoningValue && _isConnected) {
      try {
        await setReasoning(settings.reasoningValue);
      } catch (_) {
        // The provider may not expose reasoning effort; the session stays usable.
      }
    }
    return true;
  }

  Future<void> answerPermission(String optionId) async {
    final conversation = _current;
    final completer = conversation.permissionCompleter;
    conversation.permissionCompleter = null;
    conversation.pendingPermission = null;
    if (completer != null && !completer.isCompleted) {
      completer.complete(optionId);
    }
    _notify();
  }

  Future<String?> _onPermissionRequest(
    String? sessionId,
    Map<String, Object?> params,
  ) async {
    final conversation = _conversationFor(sessionId) ?? _current;
    final toolCall = asObjectMap(params['toolCall']);
    final title = (toolCall['title'] as String?)?.trim();
    final options = <AssistantPermissionOption>[];
    final rawOptions = params['options'];
    if (rawOptions is List) {
      for (final raw in rawOptions) {
        if (raw is! Map) continue;
        final option = asObjectMap(raw);
        final optionId = option['optionId'];
        if (optionId is! String || optionId.isEmpty) continue;
        options.add(
          AssistantPermissionOption(
            optionId: optionId,
            name: (option['name'] as String?) ?? optionId,
            kind: (option['kind'] as String?) ?? 'other',
          ),
        );
      }
    }
    if (_settings.autoApprove) {
      for (final option in options) {
        if (option.isAllow) return option.optionId;
      }
    }
    if (options.isEmpty) return null;
    final completer = Completer<String?>();
    conversation.permissionCompleter = completer;
    conversation.pendingPermission = AssistantPermissionRequest(
      id: conversation.permissionSequence++,
      title: title == null || title.isEmpty ? 'Allow this action?' : title,
      detail: _permissionDetail(toolCall),
      options: options,
    );
    _notify();
    return completer.future;
  }

  String _permissionDetail(Map<String, Object?> toolCall) {
    final raw = toolCall['rawInput'];
    if (raw is Map || raw is List) {
      try {
        return const JsonEncoder.withIndent('  ').convert(raw);
      } catch (_) {
        return '';
      }
    }
    if (raw is String) return raw;
    return '';
  }

  void _onUpdate(String? sessionId, Map<String, Object?> update) {
    final conversation = _conversationFor(sessionId);
    if (conversation == null) return;
    if (conversation.runPhase == AssistantRunPhase.stopping) return;
    final kind = update['sessionUpdate'] as String?;
    conversation.updatedAt = DateTime.now().millisecondsSinceEpoch;
    switch (kind) {
      case 'user_message':
        // A prompt sent from the other surface (desktop or phone) arrives as a
        // host event. The sender already added its own row, so skip the echo
        // when the last row is the same user prompt.
        final text = update['text'];
        if (text is! String || text.isEmpty) return;
        final last = conversation.entries.isEmpty
            ? null
            : conversation.entries.last;
        if (last != null &&
            last.kind == AssistantEntryKind.user &&
            last.text == text) {
          return;
        }
        conversation.entries.add(
          AssistantEntry(
            id: _nextEntryIdFor(conversation),
            kind: AssistantEntryKind.user,
            text: text,
          ),
        );
        conversation.updatedAt = DateTime.now().millisecondsSinceEpoch;
        _notify();
        break;
      case 'busy_state':
        final busy = update['busy'] == true;
        if (conversation.hostBusy == busy) return;
        conversation.hostBusy = busy;
        if (busy) {
          if (conversation.runPhase == AssistantRunPhase.idle) {
            conversation.runPhase = AssistantRunPhase.running;
          }
        } else if (!conversation.localBusy &&
            (conversation.runPhase == AssistantRunPhase.running ||
                conversation.runPhase == AssistantRunPhase.submitting)) {
          final token = ++conversation.runToken;
          if (token > 0) {
            conversation.openAssistantEntryId = null;
            conversation.openThoughtEntryId = null;
            conversation.openAssistantMessageId = null;
            conversation.openThoughtMessageId = null;
          }
          conversation.runPhase = AssistantRunPhase.idle;
        }
        _notify();
        break;
      case 'agent_message_chunk':
        final text = _contentText(update['content']);
        if (text.isEmpty) return;
        final messageId = update['messageId'] as String?;
        // A messageId identifies the ACP message, not our local entry row.
        // Comparing it with the entry id created a fresh row on every chunk of
        // a real harness message, splitting one answer into fragments.
        if (conversation.openAssistantEntryId == null ||
            (messageId != null &&
                conversation.openAssistantMessageId != null &&
                conversation.openAssistantMessageId != messageId)) {
          final entry = AssistantEntry(
            id: _nextEntryIdFor(conversation),
            kind: AssistantEntryKind.assistant,
          );
          conversation.entries.add(entry);
          conversation.openAssistantEntryId = entry.id;
          conversation.openAssistantMessageId = messageId;
        } else if (messageId != null &&
            conversation.openAssistantMessageId == null) {
          conversation.openAssistantMessageId = messageId;
        }
        _entryByIdIn(conversation, conversation.openAssistantEntryId!)?.text +=
            text;
        _notify();
        break;
      case 'agent_thought_chunk':
        final text = _contentText(update['content']);
        if (text.isEmpty) return;
        final messageId = update['messageId'] as String?;
        if (conversation.openThoughtEntryId == null ||
            (messageId != null &&
                conversation.openThoughtMessageId != null &&
                conversation.openThoughtMessageId != messageId)) {
          final entry = AssistantEntry(
            id: _nextEntryIdFor(conversation),
            kind: AssistantEntryKind.thought,
            title: 'Thinking',
          );
          conversation.entries.add(entry);
          conversation.openThoughtEntryId = entry.id;
          conversation.openThoughtMessageId = messageId;
        } else if (messageId != null &&
            conversation.openThoughtMessageId == null) {
          conversation.openThoughtMessageId = messageId;
        }
        _entryByIdIn(conversation, conversation.openThoughtEntryId!)?.text +=
            text;
        _notify();
        break;
      case 'tool_call':
        conversation.openAssistantEntryId = null;
        conversation.openThoughtEntryId = null;
        conversation.openAssistantMessageId = null;
        conversation.openThoughtMessageId = null;
        final toolCallId = update['toolCallId'] as String?;
        if (toolCallId == null) return;
        conversation.entries.add(
          AssistantEntry(
            id: toolCallId,
            kind: AssistantEntryKind.tool,
            title: (update['title'] as String?) ?? 'Tool call',
            toolName: (update['name'] as String?) ?? '',
            toolKind: (update['kind'] as String?) ?? 'other',
            state: _toolState(update['status']),
            detail: _toolDetail(update),
            images: _toolImages(update),
          ),
        );
        _notify();
        break;
      case 'tool_call_update':
        final toolCallId = update['toolCallId'] as String?;
        if (toolCallId == null) return;
        final entry = _entryByIdIn(conversation, toolCallId);
        if (entry == null) return;
        final title = update['title'];
        if (title is String && title.isNotEmpty) entry.title = title;
        final name = update['name'];
        if (name is String && name.isNotEmpty) entry.toolName = name;
        final toolKind = update['kind'];
        if (toolKind is String && toolKind.isNotEmpty) {
          entry.toolKind = toolKind;
        }
        if (update.containsKey('status')) {
          entry.state = _toolState(update['status']);
        }
        final detail = _toolDetail(update);
        if (detail.isNotEmpty) entry.detail = detail;
        final images = _toolImages(update);
        if (images.isNotEmpty) entry.images = images;
        _notify();
        break;
      case 'usage_update':
        conversation.usageUsed = (asInt(update['used'])).clamp(0, 1 << 62);
        conversation.usageSize = (asInt(update['size'])).clamp(0, 1 << 62);
        final reported = AssistantTokenUsage.fromWire(update);
        if (reported != null) _applyReportedUsage(conversation, reported);
        _notify();
        _schedulePersistSessions();
        break;
      case 'config_option_update':
        final rawOptions = update['configOptions'];
        if (rawOptions is List) {
          conversation.configOptions = asObjectMapList(rawOptions);
          conversation.selectionError = null;
          _syncSelectionFromConfig(conversation);
          _notify();
          _schedulePersistSessions();
        }
        break;
      default:
        break;
    }
  }

  void _onExit(int exitCode, String stderrTail) {
    if (_disposed || _closing) return;
    _state = AssistantConnectionState.stopped;
    if (stderrTail.trim().isNotEmpty) {
      _errorMessage = stderrTail.trim().split('\n').last;
    }
    for (final conversation in _conversations) {
      conversation.localBusy = false;
      conversation.hostBusy = false;
      conversation.status = 'stopped';
      conversation.hostStatus = 'stopped';
      conversation.permissionCompleter?.complete(null);
      conversation.permissionCompleter = null;
      conversation.pendingPermission = null;
    }
    final active = _current;
    active.entries.add(
      AssistantEntry(
        id: _nextEntryIdFor(active),
        kind: AssistantEntryKind.error,
        text: harnessStoppedSentence(exitCode),
      ),
    );
    _notify();
  }

  Future<void> _applyPreferredOptions() async {
    final conversation = _current;
    conversation.selectedModel = '';
    conversation.selectedReasoning = '';
    conversation.selectionError = null;
    _syncSelectionFromConfig(conversation);
    final models = _choicesFor(conversation, 'model');
    final preferred = _settings.modelValue;
    if (preferred.isNotEmpty &&
        models.any((choice) => choice.value == preferred) &&
        preferred != conversation.selectedModel) {
      await setModel(preferred);
    } else if (preferred.isNotEmpty &&
        preferred == conversation.selectedModel) {
      _notify();
    }
    final reasoning = _settings.reasoningValue;
    final choices = _choicesFor(conversation, _reasoningOptionId(conversation));
    // A stored level the new model does not advertise is ignored; the
    // backend's advertised default stays selected and is shown as such.
    if (reasoning.isNotEmpty &&
        choices.any((choice) => choice.value == reasoning) &&
        reasoning != conversation.selectedReasoning) {
      await setReasoning(reasoning);
    }
  }

  /// Seeds a transcript/config/usage for widget tests. It never starts the harness.
  @visibleForTesting
  void debugSeedConversation({
    AssistantConnectionState? state,
    List<AssistantEntry> entries = const [],
    String? error,
    List<Map<String, Object?>> configOptions = const [],
    String? selectedModel,
    String? selectedReasoning,
    String? name,
    AssistantTokenUsage? tokenUsage,
    List<AssistantUsageTurn> usageTurns = const [],
    int? contextUsed,
    int? contextSize,
  }) {
    if (state != null) _state = state;
    final conversation = _current;
    if (name != null) conversation.name = name;
    if (configOptions.isNotEmpty) {
      conversation.configOptions = configOptions;
      _syncSelectionFromConfig(conversation);
    }
    if (selectedModel != null) {
      conversation.selectedModel = selectedModel;
      final choice = _choiceFor(conversation, 'model', selectedModel);
      if (choice != null) {
        conversation.model = choice.modelIdentifier;
        conversation.modelName = choice.name;
        conversation.provider = choice.providerLabel;
      } else {
        final identity = assistantModelIdentity(selectedModel);
        conversation.model = identity.modelId;
        conversation.modelName = identity.modelId;
        conversation.provider = identity.providerId;
      }
    }
    if (selectedReasoning != null) {
      conversation.selectedReasoning = selectedReasoning;
      conversation.reasoning = selectedReasoning;
      final optionId = _reasoningOptionId(conversation);
      conversation.reasoningName =
          _choiceFor(conversation, optionId, selectedReasoning)?.name ??
          selectedReasoning;
    }
    if (tokenUsage != null) conversation.tokenUsage = tokenUsage;
    if (usageTurns.isNotEmpty) {
      conversation.usageTurns
        ..clear()
        ..addAll(usageTurns);
    }
    if (contextUsed != null) conversation.usageUsed = contextUsed;
    if (contextSize != null) conversation.usageSize = contextSize;
    _entries
      ..clear()
      ..addAll(entries);
    _errorMessage = error;
    _notify();
  }

  /// Waits for queued session-metadata writes; tests use it to assert that
  /// usage and configuration survive a restart without sleeping.
  @visibleForTesting
  Future<void> debugFlushSessionStore() => _persistSessions();

  /// Builds a client from the injected factory and attaches it as a ready
  /// session without looking for a real harness. For controller and UI tests.
  @visibleForTesting
  Future<void> debugAttachClient() async {
    final client = _clientFactory(
      onUpdate: _onUpdate,
      onPermissionRequest: _onPermissionRequest,
      onExit: _onExit,
    );
    _client = client;
    await client.start(
      executable: '',
      arguments: const [],
      workingDirectory: '',
      cwd: '',
      mcpServers: const [],
    );
    _state = AssistantConnectionState.ready;
    _errorMessage = null;
    _errorHint = null;
    _lastCwd = HostPlatform.current().temporaryDirectoryPath;
    _lastMcpServers = const [];
    await _reloadSessions(reset: true);
    _notify();
  }

  Future<Directory> _assistantDirectory() async {
    final support = await _supportDirectory();
    final directory = Directory(
      '${support.path}${Platform.pathSeparator}assistant',
    );
    await directory.create(recursive: true);
    return directory;
  }

  Future<void> _writePointer() async {
    try {
      final directory = await _assistantDirectory();
      final file = File(
        '${directory.path}${Platform.pathSeparator}session-pointer.json',
      );
      _pointerPath = file.path;
      final support = await _supportDirectory();
      await file.writeAsString(
        jsonEncode({
          'version': 1,
          'descriptor_path': _descriptorPath,
          'project_path': _projectPath,
          'project_name': _projectName,
          'workspace_path': workspace,
          'motion_library_path':
              '${support.path}${Platform.pathSeparator}motion-library',
        }),
      );
    } catch (_) {
      // The pointer is rewritten on the next project update; the panel shows
      // the tool failure if it stays missing.
    }
  }

  String _nextEntryIdFor(_Conversation conversation) =>
      'entry-${conversation.entrySequence++}';

  AssistantEntry? _entryByIdIn(_Conversation conversation, String id) {
    for (final entry in conversation.entries) {
      if (entry.id == id) return entry;
    }
    return null;
  }

  String _defaultWorkspace() {
    if (_projectPath.isNotEmpty) return _directoryOf(_projectPath);
    return Directory.current.path;
  }

  String _directoryOf(String path) {
    final index = path.lastIndexOf(RegExp(r'[\\/]'));
    if (index <= 0) return path;
    return path.substring(0, index);
  }

  String _contentText(Object? content) {
    final map = asObjectMap(content);
    if (map['type'] == 'text') {
      return (map['text'] as String?) ?? '';
    }
    return '';
  }

  List<AssistantImage> _toolImages(Map<String, Object?> update) {
    final images = <AssistantImage>[];
    final content = update['content'];
    if (content is! List) return images;
    for (final item in content) {
      final map = asObjectMap(item);
      if (map['type'] != 'image') continue;
      final data = map['data'];
      if (data is! String || data.isEmpty) continue;
      try {
        images.add(
          AssistantImage(
            bytes: base64Decode(data),
            mimeType: (map['mimeType'] as String?) ?? 'image/png',
          ),
        );
      } on FormatException {
        // Ignore a malformed image payload; the text transcript still shows.
      }
    }
    return images;
  }

  String _toolDetail(Map<String, Object?> update) {
    final buffer = StringBuffer();
    final content = update['content'];
    if (content is List) {
      for (final item in content) {
        final map = asObjectMap(item);
        switch (map['type']) {
          case 'content':
            final inner = asObjectMap(map['content']);
            final text = inner['text'];
            if (text is String && text.isNotEmpty) buffer.writeln(text);
            break;
          case 'diff':
            final path = map['path'];
            if (path is String) buffer.writeln('---- $path');
            final oldText = map['oldText'];
            final newText = map['newText'];
            if (oldText is String && oldText.isNotEmpty) {
              buffer.writeln('- $oldText');
            }
            if (newText is String && newText.isNotEmpty) {
              buffer.writeln('+ $newText');
            }
            break;
          case 'terminal':
            final terminalId = map['terminalId'];
            if (terminalId is String) {
              buffer.writeln('terminal $terminalId');
            }
            break;
        }
      }
    }
    if (buffer.isEmpty) {
      final raw = update['rawInput'];
      if (raw is Map || raw is List) {
        try {
          buffer.write(const JsonEncoder.withIndent('  ').convert(raw));
        } catch (_) {
          // Ignore an unserializable payload.
        }
      }
    }
    return buffer.toString().trim();
  }

  AssistantToolState _toolState(Object? status) => switch (status) {
    'pending' => AssistantToolState.pending,
    'in_progress' => AssistantToolState.running,
    'failed' => AssistantToolState.failed,
    _ => AssistantToolState.done,
  };

  List<AssistantModelChoice> _flattenSelectOptions(
    Map<String, Object?> option, {
    bool modelOption = false,
  }) {
    final raw = option['options'];
    final choices = <AssistantModelChoice>[];
    if (raw is! List) return choices;
    for (final item in raw) {
      if (item is! Map) continue;
      final map = asObjectMap(item);
      if (map['options'] is List) {
        final groupId = (map['group'] as String?) ?? '';
        final groupName =
            (map['name'] as String?) ?? (groupId.isNotEmpty ? groupId : '');
        for (final nested in map['options'] as List) {
          final optionMap = asObjectMap(nested);
          final value = optionMap['value'];
          if (value is! String) continue;
          final identity = assistantModelIdentity(value);
          choices.add(
            AssistantModelChoice(
              value: value,
              name: (optionMap['name'] as String?) ?? value,
              group: groupName,
              description: (optionMap['description'] as String?) ?? '',
              providerName: groupName,
              providerId: groupId.isNotEmpty ? groupId : identity.providerId,
              modelId: identity.modelId,
            ),
          );
        }
      } else {
        final value = map['value'];
        if (value is! String) continue;
        final identity = assistantModelIdentity(value);
        final providerId = (map['group'] as String?) ?? '';
        choices.add(
          AssistantModelChoice(
            value: value,
            name: (map['name'] as String?) ?? value,
            description: (map['description'] as String?) ?? '',
            providerName: modelOption && providerId.isNotEmpty
                ? providerId
                : '',
            providerId: modelOption
                ? (providerId.isNotEmpty ? providerId : identity.providerId)
                : '',
            modelId: modelOption ? identity.modelId : '',
          ),
        );
      }
    }
    return choices;
  }

  void _notify() {
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _sessionPersistTimer?.cancel();
    _sessionPersistTimer = null;
    if (_conversations.isNotEmpty || _storedSessions.isNotEmpty) {
      unawaited(_persistSessions());
    }
    _disposed = true;
    for (final conversation in _conversations) {
      final completer = conversation.permissionCompleter;
      if (completer != null && !completer.isCompleted) completer.complete(null);
    }
    unawaited(_client?.dispose());
    super.dispose();
  }
}
