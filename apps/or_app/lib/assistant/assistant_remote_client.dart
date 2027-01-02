import 'dart:async';

import '../project/project_error_message.dart';
import '../project/project_gateway.dart';
import '../project/remote_project_gateway.dart';
import 'acp_client.dart';
import 'acp_json.dart';
import 'assistant_models.dart';

/// One ACP conversation, driven by the host process that owns the harness.
///
/// The page cannot start `dsh` or read the host's home directory. This client
/// sends the same operations [AcpClient] sends to stdio over the host's HTTP
/// surface instead; the host runs the one ACP process and the one `or mcp`
/// server, so browser and desktop assistant edits use the same project host.
class RemoteAssistantClient implements AssistantClient, AssistantRunStopper {
  RemoteAssistantClient({
    required this.transport,
    this.onUpdate,
    this.onPermissionRequest,
    this.onExit,
  });

  final RemoteProjectTransport transport;
  final void Function(String? sessionId, Map<String, Object?> update)? onUpdate;
  final Future<String?> Function(
    String? sessionId,
    Map<String, Object?> request,
  )?
  onPermissionRequest;
  final void Function(int exitCode, String stderrTail)? onExit;

  @override
  String? sessionId;

  @override
  List<Map<String, Object?>> configOptions = const [];

  @override
  Map<String, Object?>? agentInfo;

  String _label = '';
  String _workspace = '';
  String _workspaceMode = 'agent';
  String _workspacePath = '';
  String _harnessPath = '';
  String _overlayProfile = '';
  String _provider = '';
  String _model = '';
  String? _requestedKind;
  String? _requestedPath;
  bool _started = false;
  final Map<String, int> _afterBySession = {};
  Timer? _pollTimer;
  bool _polling = false;
  bool _disposed = false;

  /// True: this client drives the host-owned Rust assistant service (the
  /// desktop bridge or the Web Remote HTTP surface).
  bool get hostOwned => true;

  @override
  String get label => _label;

  @override
  String get workspace => _workspace;

  @override
  bool get isRunning => _started && sessionId != null && !_disposed;

  /// The harness binary the host launched, once it has answered.
  String get harnessPath => _harnessPath;

  @override
  String get remoteHarnessPath => _harnessPath;

  /// The DSH profile whose provider was copied into the session, when any.
  String get overlayProfile => _overlayProfile;

  @override
  String get remoteOverlayProfile => _overlayProfile;

  @override
  String get remoteWorkspaceMode => _workspaceMode;

  @override
  String get remoteWorkspacePath => _workspacePath;

  /// The provider and model the host reports for this session.
  String get provider => _provider;
  String get model => _model;

  @override
  void configureRemoteHarness({String? kind, String? path}) {
    _requestedKind = kind;
    _requestedPath = path;
  }

  @override
  Future<Map<String, Object?>> remoteStatus() async {
    try {
      return await transport.get('/api/assistant/status');
    } on ProjectGatewayException catch (error) {
      throw AcpException(projectErrorMessage(error), error.code);
    }
  }

  /// Installs the ACP adapter for [kind] into OR's managed folder on the host
  /// (`<app_data_root>/assistant/adapters/<kind>`) and connects in one step
  /// when [connect] is true. The host runs npm itself, so the page needs no
  /// local Node runtime and no admin rights; a failed install answers the
  /// host's real stderr tail as the exception message.
  @override
  Future<Map<String, Object?>> installAcpAdapter({
    required String kind,
    bool connect = true,
  }) async {
    try {
      return await transport.post('/api/assistant/install-adapter', {
        'harness_kind': kind,
        'connect': connect,
      });
    } on ProjectGatewayException catch (error) {
      throw AcpException(projectErrorMessage(error), error.code);
    }
  }

  @override
  Future<void> start({
    required String executable,
    required List<String> arguments,
    required String workingDirectory,
    required String cwd,
    required List<Map<String, Object?>> mcpServers,
  }) async {
    final Map<String, Object?> answer;
    try {
      answer = await transport.post('/api/assistant/connect', {
        if (_requestedKind != null && _requestedKind!.isNotEmpty)
          'harness': _requestedKind,
        'harness_kind': _requestedKind?.isNotEmpty == true
            ? _requestedKind
            : 'auto',
        if (_requestedPath != null && _requestedPath!.isNotEmpty)
          'harness_path': _requestedPath,
      });
    } on ProjectGatewayException catch (error) {
      throw AcpException(projectErrorMessage(error), error.code);
    }
    _started = true;
    _adoptSession(answer, resetCursor: false);
    _startPolling();
  }

  void _adoptSession(Map<String, Object?> answer, {bool resetCursor = true}) {
    final nextId = answer['session_id'] as String?;
    if (nextId == null || nextId.isEmpty) {
      throw const AcpException(
        'The host created no assistant session.',
        'ACP_SESSION_MISSING',
      );
    }
    sessionId = nextId;
    configOptions = asObjectMapList(answer['config_options']);
    agentInfo = asObjectMap(answer['agent_info']);
    _label = (answer['harness_label'] as String?) ?? _label;
    _workspace = (answer['workspace'] as String?) ?? _workspace;
    final workspaceMode = answer['workspace_mode'];
    if (workspaceMode is String && workspaceMode.isNotEmpty) {
      _workspaceMode = workspaceMode;
    }
    final workspacePath = answer['workspace_path'];
    if (workspacePath is String) {
      _workspacePath = workspacePath;
    }
    _harnessPath = (answer['harness_path'] as String?) ?? _harnessPath;
    _overlayProfile = (answer['overlay_profile'] as String?) ?? _overlayProfile;
    _provider = (answer['provider'] as String?) ?? _provider;
    _model = (answer['model'] as String?) ?? _model;
    final sequence = (answer['event_sequence'] as int?) ?? 0;
    if (resetCursor || !_afterBySession.containsKey(nextId)) {
      _afterBySession[nextId] = sequence;
    }
  }

  @override
  Future<List<AssistantSessionSummary>> listSessions() async {
    try {
      final answer = await transport.get('/api/assistant/sessions');
      final summaries = <AssistantSessionSummary>[];
      final seen = <String>{};
      final raw = answer['sessions'];
      if (raw is List) {
        for (final item in raw) {
          if (item is! Map) continue;
          final summary = AssistantSessionSummary.fromJson(asObjectMap(item));
          if (summary.id.isNotEmpty) seen.add(summary.id);
          summaries.add(summary);
        }
      }
      final saved = answer['saved_sessions'];
      if (saved is List) {
        for (final item in saved) {
          if (item is! Map) continue;
          final map = asObjectMap(item);
          final id = map['session_id'];
          if (id is! String || id.isEmpty || seen.contains(id)) continue;
          final archived = <String, Object?>{
            ...map,
            'offline': true,
            'active': false,
            'busy': false,
            'status': 'offline',
          };
          seen.add(id);
          summaries.add(AssistantSessionSummary.fromJson(archived));
        }
      }
      return summaries;
    } on ProjectGatewayException catch (error) {
      throw AcpException(projectErrorMessage(error), error.code);
    }
  }

  @override
  Future<void> selectSession(String id) async {
    final Map<String, Object?> answer;
    try {
      answer = await transport.post('/api/assistant/sessions/select', {
        'session_id': id,
      });
    } on ProjectGatewayException catch (error) {
      throw AcpException(projectErrorMessage(error), error.code);
    }
    _adoptSession(answer, resetCursor: false);
    unawaited(_poll());
  }

  @override
  Future<void> renameSession(String id, String name) async {
    try {
      await transport.post('/api/assistant/sessions/rename', {
        'session_id': id,
        'name': name,
      });
    } on ProjectGatewayException catch (error) {
      throw AcpException(projectErrorMessage(error), error.code);
    }
  }

  @override
  Future<List<Map<String, Object?>>> sessionHistory(String sessionId) async {
    final answer = await transport.get(
      '/api/assistant/events?after=0&history=1&session_id=${Uri.encodeQueryComponent(sessionId)}',
    );
    final raw = answer['events'];
    if (raw is! List) return const [];
    return [
      for (final event in raw)
        if (event is Map) Map<String, Object?>.from(event),
    ];
  }

  @override
  Future<void> deleteSession(String id) async {
    final Map<String, Object?> answer;
    try {
      answer = await transport.post('/api/assistant/sessions/delete', {
        'session_id': id,
      });
    } on ProjectGatewayException catch (error) {
      throw AcpException(projectErrorMessage(error), error.code);
    }
    _afterBySession.remove(id);
    final nextId = answer['session_id'];
    if (nextId is String && nextId.isNotEmpty) {
      _adoptSession(answer, resetCursor: false);
    } else if (sessionId == id || sessionId == null) {
      sessionId = null;
      configOptions = const [];
      _provider = '';
      _model = '';
    }
  }

  @override
  Future<void> newSession({
    required String cwd,
    required List<Map<String, Object?>> mcpServers,
  }) async {
    final Map<String, Object?> answer;
    try {
      answer = await transport.post('/api/assistant/new-session', const {});
    } on ProjectGatewayException catch (error) {
      throw AcpException(projectErrorMessage(error), error.code);
    }
    _adoptSession(answer, resetCursor: true);
    unawaited(_poll());
  }

  @override
  Future<void> closeSession() async {
    final closing = sessionId;
    try {
      final answer = await transport.post('/api/assistant/close-session', {
        if (closing != null && closing.isNotEmpty) 'session_id': closing,
      });
      if (closing != null) _afterBySession.remove(closing);
      final nextId = answer['session_id'];
      if (nextId is String && nextId.isNotEmpty) {
        _adoptSession(answer, resetCursor: false);
      } else {
        sessionId = null;
        configOptions = const [];
      }
    } on ProjectGatewayException {
      // A session that is already gone is not an error for the caller.
      if (closing != null) _afterBySession.remove(closing);
      if (sessionId == closing) sessionId = null;
    }
  }

  @override
  Future<void> setConfigOption(String configId, String value) async {
    final active = sessionId;
    final Map<String, Object?> answer;
    try {
      answer = await transport.post('/api/assistant/config', {
        'config_id': configId,
        'value': value,
        if (active != null && active.isNotEmpty) 'session_id': active,
      });
    } on ProjectGatewayException catch (error) {
      throw AcpException(projectErrorMessage(error), error.code);
    }
    configOptions = asObjectMapList(answer['config_options']);
  }

  @override
  Future<AssistantTokenUsage?> prompt(String text) async {
    final active = sessionId;
    final Map<String, Object?> answer;
    try {
      answer = await transport.post('/api/assistant/prompt', {
        'text': text,
        if (active != null && active.isNotEmpty) 'session_id': active,
      });
    } on ProjectGatewayException catch (error) {
      throw AcpException(projectErrorMessage(error), error.code);
    }
    final result = answer['result'];
    return AssistantTokenUsage.fromWire(
      answer['usage'] ?? (result is Map ? result['usage'] : null),
    );
  }

  @override
  void cancel() {
    final active = sessionId;
    unawaited(
      transport
          .post('/api/assistant/cancel', {
            if (active != null && active.isNotEmpty) 'session_id': active,
          })
          .then<void>((_) {}, onError: (_) {}),
    );
  }

  @override
  Future<void> stopRun() async {
    final active = sessionId;
    try {
      await transport.post('/api/assistant/cancel', {
        if (active != null && active.isNotEmpty) 'session_id': active,
      });
    } on ProjectGatewayException catch (error) {
      throw AcpException(projectErrorMessage(error), error.code);
    }
  }

  @override
  Future<void> changeWorkspace({
    required String mode,
    required String path,
  }) async {
    final Map<String, Object?> answer;
    try {
      answer = await transport.post('/api/assistant/workspace', {
        'mode': mode,
        'path': path,
        if (_requestedKind != null && _requestedKind!.isNotEmpty)
          'harness': _requestedKind,
        'harness_kind': _requestedKind?.isNotEmpty == true
            ? _requestedKind
            : 'auto',
        if (_requestedPath != null && _requestedPath!.isNotEmpty)
          'harness_path': _requestedPath,
      });
    } on ProjectGatewayException catch (error) {
      throw AcpException(projectErrorMessage(error), error.code);
    }
    _workspace = (answer['workspace'] as String?) ?? _workspace;
    final nextMode = answer['workspace_mode'];
    if (nextMode is String && nextMode.isNotEmpty) {
      _workspaceMode = nextMode;
    }
    final nextPath = answer['workspace_path'];
    if (nextPath is String) {
      _workspacePath = nextPath;
    }
    final nextId = answer['session_id'];
    if (nextId is String && nextId.isNotEmpty) {
      _afterBySession.clear();
      _adoptSession(answer, resetCursor: true);
      _started = true;
      _startPolling();
    } else {
      sessionId = null;
      configOptions = const [];
      _pollTimer?.cancel();
      _pollTimer = null;
    }
  }

  @override
  Future<void> answerPermissionEvent({
    required String sessionId,
    required Object requestId,
    required String? optionId,
  }) async {
    try {
      await transport.post('/api/assistant/permission', {
        'request_id': requestId,
        'option_id': optionId,
        'session_id': sessionId,
      });
    } on ProjectGatewayException {
      // The session or request may have ended while the person was answering.
    }
  }

  @override
  Future<void> dispose() async {
    if (_disposed) return;
    _disposed = true;
    _pollTimer?.cancel();
    // The host session is shared by every open page. Disposing one page's client
    // detaches it; it must not kill the harness another tab is using.
    _started = false;
    sessionId = null;
  }

  void _startPolling() {
    _pollTimer?.cancel();
    _pollTimer = Timer.periodic(
      const Duration(milliseconds: 250),
      (_) => unawaited(_poll()),
    );
    unawaited(_poll());
  }

  Future<void> _poll() async {
    if (_disposed || _polling) return;
    final requested = sessionId;
    if (requested == null || requested.isEmpty) return;
    _polling = true;
    try {
      final after = _afterBySession[requested] ?? 0;
      final answer = await transport.get(
        '/api/assistant/events?after=$after'
        '&session_id=${Uri.encodeQueryComponent(requested)}',
      );
      final eventSession =
          answer['session_id'] is String &&
              (answer['session_id'] as String).isNotEmpty
          ? answer['session_id'] as String
          : requested;
      var cursor = _afterBySession[requested] ?? 0;
      final raw = answer['events'];
      if (raw is List) {
        for (final item in raw) {
          if (item is! Map<String, Object?>) continue;
          final sequence = item['sequence'];
          if (sequence is int && sequence > cursor) cursor = sequence;
          switch (item['kind']) {
            case 'update':
              final update = item['update'];
              if (update is Map<String, Object?>) {
                onUpdate?.call(requested, update);
              }
            case 'user':
              final text = item['text'];
              if (text is String && text.isNotEmpty) {
                onUpdate?.call(requested, {
                  'sessionUpdate': 'user_message',
                  'text': text,
                  'sequence': item['sequence'],
                });
              }
            case 'permission':
              unawaited(_answerPermission(item, requested));
            case 'exit':
              _pollTimer?.cancel();
              if (sessionId == requested) {
                sessionId = null;
                configOptions = const [];
              }
              final stderr = (item['stderr'] as String?) ?? '';
              onExit?.call(-1, stderr);
          }
        }
      }
      _afterBySession[requested] = cursor;
      final busy = answer['busy'];
      if (busy is bool) {
        onUpdate?.call(requested, {
          'sessionUpdate': 'busy_state',
          'busy': busy,
        });
      }
      // A host that died keeps reporting running=false; deliver one exit so the
      // panel does not sit in "connected" forever.
      if (answer['running'] == false && eventSession == requested) {
        final error = answer['error'];
        if (error is String && error.isNotEmpty && raw is List && raw.isEmpty) {
          _pollTimer?.cancel();
          if (sessionId == requested) {
            sessionId = null;
            configOptions = const [];
          }
          onExit?.call(-1, error);
        }
      }
    } catch (_) {
      // A page that navigates or a host that is restarting can refuse one poll;
      // the next one asks again. If the connection really ended, the host's
      // exit event or the prompt's own failure says so.
    } finally {
      _polling = false;
    }
  }

  Future<void> _answerPermission(
    Map<String, Object?> event,
    String session,
  ) async {
    final request = event['request'];
    final requestId = event['request_id'];
    if (request is! Map<String, Object?> || requestId == null) return;
    String? optionId;
    try {
      optionId = await onPermissionRequest?.call(session, request);
    } catch (_) {
      optionId = null;
    }
    try {
      await transport.post('/api/assistant/permission', {
        'request_id': requestId,
        'option_id': optionId,
        'session_id': session,
      });
    } on ProjectGatewayException {
      // The session may have ended while the person was answering.
    }
  }
}
