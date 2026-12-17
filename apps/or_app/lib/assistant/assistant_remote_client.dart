import 'dart:async';

import '../project/project_error_message.dart';
import '../project/project_gateway.dart';
import '../project/remote_project_gateway.dart';
import 'acp_client.dart';
import 'acp_json.dart';

/// One ACP conversation, driven by the host process that owns the harness.
///
/// The page cannot start `dsh` or read the host's home directory. This client
/// sends the same operations [AcpClient] sends to stdio over the host's HTTP
/// surface instead; the host runs the one ACP process and the one `or mcp`
/// server, so browser and desktop assistant edits use the same project host.
class RemoteAssistantClient implements AssistantClient {
  RemoteAssistantClient({
    required this.transport,
    this.onUpdate,
    this.onPermissionRequest,
    this.onExit,
  });

  final RemoteProjectTransport transport;
  final void Function(Map<String, Object?> update)? onUpdate;
  final Future<String?> Function(Map<String, Object?> request)?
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
  String _harnessPath = '';
  String _overlayProfile = '';
  String _provider = '';
  String _model = '';
  String? _requestedKind;
  String? _requestedPath;
  int _after = 0;
  Timer? _pollTimer;
  bool _polling = false;
  bool _disposed = false;

  @override
  String get label => _label;

  @override
  String get workspace => _workspace;

  @override
  bool get isRunning => sessionId != null && !_disposed;

  /// The harness binary the host launched, once it has answered.
  String get harnessPath => _harnessPath;

  @override
  String get remoteHarnessPath => _harnessPath;

  /// The DSH profile whose provider was copied into the session, when any.
  String get overlayProfile => _overlayProfile;

  @override
  String get remoteOverlayProfile => _overlayProfile;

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
        if (_requestedPath != null && _requestedPath!.isNotEmpty)
          'harness_path': _requestedPath,
      });
    } on ProjectGatewayException catch (error) {
      throw AcpException(projectErrorMessage(error), error.code);
    }
    _adoptSession(answer);
    _startPolling();
  }

  void _adoptSession(Map<String, Object?> answer) {
    sessionId = answer['session_id'] as String?;
    configOptions = asObjectMapList(answer['config_options']);
    agentInfo = asObjectMap(answer['agent_info']);
    _label = (answer['harness_label'] as String?) ?? '';
    _workspace = (answer['workspace'] as String?) ?? '';
    _harnessPath = (answer['harness_path'] as String?) ?? '';
    _overlayProfile = (answer['overlay_profile'] as String?) ?? '';
    _provider = (answer['provider'] as String?) ?? '';
    _model = (answer['model'] as String?) ?? '';
    _after = (answer['event_sequence'] as int?) ?? _after;
    if (sessionId == null || sessionId!.isEmpty) {
      throw const AcpException(
        'The host created no assistant session.',
        'ACP_SESSION_MISSING',
      );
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
    sessionId = answer['session_id'] as String?;
    configOptions = asObjectMapList(answer['config_options']);
    _after = (answer['event_sequence'] as int?) ?? 0;
    if (sessionId == null || sessionId!.isEmpty) {
      throw const AcpException(
        'The host created no assistant session.',
        'ACP_SESSION_MISSING',
      );
    }
  }

  @override
  Future<void> closeSession() async {
    try {
      await transport.post('/api/assistant/close-session', const {});
    } on ProjectGatewayException {
      // A session that is already gone is not an error for the caller: the
      // next session is what the panel asked for.
    }
    sessionId = null;
    configOptions = const [];
  }

  @override
  Future<void> setConfigOption(String configId, String value) async {
    final Map<String, Object?> answer;
    try {
      answer = await transport.post('/api/assistant/config', {
        'config_id': configId,
        'value': value,
      });
    } on ProjectGatewayException catch (error) {
      throw AcpException(projectErrorMessage(error), error.code);
    }
    configOptions = asObjectMapList(answer['config_options']);
  }

  @override
  Future<void> prompt(String text) async {
    try {
      await transport.post('/api/assistant/prompt', {'text': text});
    } on ProjectGatewayException catch (error) {
      throw AcpException(projectErrorMessage(error), error.code);
    }
  }

  @override
  void cancel() {
    unawaited(
      transport.post('/api/assistant/cancel', const {}).catchError((_) {
        return <String, Object?>{};
      }),
    );
  }

  @override
  Future<void> dispose() async {
    if (_disposed) return;
    _disposed = true;
    _pollTimer?.cancel();
    if (sessionId != null) {
      try {
        await transport.post('/api/assistant/disconnect', const {});
      } on ProjectGatewayException {
        // The host may already be gone, or the page is navigating away.
      }
    }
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
    _polling = true;
    try {
      final answer = await transport.get('/api/assistant/events?after=$_after');
      final raw = answer['events'];
      if (raw is List) {
        for (final item in raw) {
          if (item is! Map<String, Object?>) continue;
          final sequence = item['sequence'];
          if (sequence is int && sequence > _after) _after = sequence;
          switch (item['kind']) {
            case 'update':
              final update = item['update'];
              if (update is Map<String, Object?>) onUpdate?.call(update);
            case 'permission':
              unawaited(_answerPermission(item));
            case 'exit':
              _pollTimer?.cancel();
              sessionId = null;
              configOptions = const [];
              final stderr = (item['stderr'] as String?) ?? '';
              onExit?.call(-1, stderr);
          }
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

  Future<void> _answerPermission(Map<String, Object?> event) async {
    final request = event['request'];
    final requestId = event['request_id'];
    if (request is! Map<String, Object?> || requestId == null) return;
    String? optionId;
    try {
      optionId = await onPermissionRequest?.call(request);
    } catch (_) {
      optionId = null;
    }
    try {
      await transport.post('/api/assistant/permission', {
        'request_id': requestId,
        'option_id': optionId,
      });
    } on ProjectGatewayException {
      // The session may have ended while the person was answering.
    }
  }
}
