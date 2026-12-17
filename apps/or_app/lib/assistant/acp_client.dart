import 'assistant_stop_sentence.dart';

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'acp_json.dart';

/// One Agent Client Protocol (ACP) session over a child process' stdio.
///
/// The harness is an external program: OR starts it, speaks newline-delimited
/// JSON-RPC to it, and streams its semantic updates into the assistant panel.
/// This client owns no project state; every edit the agent makes goes through
/// the OpenCut MCP server and the shared command path.
/// The one conversation client the assistant controller drives.
///
/// A desktop controller starts [AcpClient] (a child process over stdio). A
/// browser controller starts [RemoteAssistantClient], which reaches the host
/// that owns the same ACP process. Both expose the same ACP operations, so the
/// panel, transcript and permission code above this boundary do not branch on
/// where the harness runs.
abstract class AssistantClient {
  String? get sessionId;
  set sessionId(String? value);
  List<Map<String, Object?>> get configOptions;
  set configOptions(List<Map<String, Object?>> value);
  Map<String, Object?>? get agentInfo;
  bool get isRunning;

  /// The human harness label the host reported, empty on a local client until
  /// the controller resolves it itself.
  String get label;

  /// The working directory the host opened the session in, empty locally.
  String get workspace;

  Future<void> start({
    required String executable,
    required List<String> arguments,
    required String workingDirectory,
    required String cwd,
    required List<Map<String, Object?>> mcpServers,
  });
  Future<void> newSession({
    required String cwd,
    required List<Map<String, Object?>> mcpServers,
  });
  Future<void> closeSession();
  Future<void> setConfigOption(String configId, String value);
  Future<void> prompt(String text);
  void cancel();
  Future<void> dispose();

  /// Names the harness a browser should ask the host to start.
  ///
  /// A local client resolves the harness itself, so the default does nothing.
  void configureRemoteHarness({String? kind, String? path}) {}

  /// The host's assistant status, for a page that cannot run the detector.
  Future<Map<String, Object?>> remoteStatus() async => const {};

  /// The harness binary the host launched, empty for a local session.
  String get remoteHarnessPath => '';

  /// The DSH profile whose provider the host copied, empty when none.
  String get remoteOverlayProfile => '';
}

class AcpClient implements AssistantClient {
  AcpClient({this.onUpdate, this.onPermissionRequest, this.onExit});

  @override
  String get label => '';

  @override
  String get workspace => '';

  @override
  void configureRemoteHarness({String? kind, String? path}) {}

  @override
  Future<Map<String, Object?>> remoteStatus() async => const {};

  @override
  String get remoteHarnessPath => '';

  @override
  String get remoteOverlayProfile => '';

  /// Called for every `session/update` notification.
  final void Function(Map<String, Object?> update)? onUpdate;

  /// Called for `session/request_permission`; resolves to an option id, or
  /// null when the user dismissed the request.
  final Future<String?> Function(Map<String, Object?> request)?
  onPermissionRequest;

  /// Called once when the child process ends, with its exit code (or -1).
  final void Function(int exitCode, String stderrTail)? onExit;

  Process? _process;
  StreamSubscription<String>? _stdoutSubscription;
  StreamSubscription<String>? _stderrSubscription;
  final _pending = <int, Completer<Map<String, Object?>>>{};
  final _stderr = StringBuffer();
  int _nextId = 0;
  bool _closed = false;
  bool _exited = false;

  @override
  String? sessionId;
  @override
  List<Map<String, Object?>> configOptions = const [];
  @override
  Map<String, Object?>? agentInfo;

  @override
  bool get isRunning => _process != null && !_exited;

  /// Starts the harness and creates a session.
  ///
  /// [workingDirectory] is the process working directory; [cwd] is the ACP
  /// session workspace (absolute). [mcpServers] is passed to `session/new`.
  @override
  Future<void> start({
    required String executable,
    required List<String> arguments,
    required String workingDirectory,
    required String cwd,
    required List<Map<String, Object?>> mcpServers,
  }) async {
    if (_process != null) {
      throw StateError('the ACP client is already started');
    }
    final environment = Map<String, String>.from(Platform.environment)
      ..removeWhere((key, _) => key.startsWith('DSH_'));
    final process = await Process.start(
      executable,
      arguments,
      workingDirectory: workingDirectory,
      environment: environment,
      includeParentEnvironment: false,
    );
    _process = process;
    _stdoutSubscription = process.stdout
        .transform(utf8.decoder)
        .transform(const LineSplitter())
        .listen(_handleLine, onError: _handleTransportError);
    _stderrSubscription = process.stderr.transform(utf8.decoder).listen((
      chunk,
    ) {
      // Keep a bounded tail: the process can be chatty and the panel only
      // needs the reason it failed.
      _stderr.write(chunk);
      if (_stderr.length > 4000) {
        final text = _stderr.toString();
        _stderr
          ..clear()
          ..write(text.substring(text.length - 4000));
      }
    });
    unawaited(
      process.exitCode.then((code) {
        _handleExit(code);
      }),
    );
    final initialized = await _request('initialize', {
      'protocolVersion': 1,
      'clientCapabilities': {
        'fs': {'readTextFile': false, 'writeTextFile': false},
      },
      'clientInfo': {'name': 'opencut-reinforced', 'version': '0.1.2'},
    }, timeout: const Duration(seconds: 30));
    agentInfo = asObjectMap(initialized['agentInfo']);
    await newSession(cwd: cwd, mcpServers: mcpServers);
  }

  /// Closes the current session (if any) and creates a fresh one.
  @override
  Future<void> newSession({
    required String cwd,
    required List<Map<String, Object?>> mcpServers,
  }) async {
    await closeSession();
    final created = await _request('session/new', {
      'cwd': cwd,
      'mcpServers': mcpServers,
    }, timeout: const Duration(seconds: 60));
    sessionId = created['sessionId'] as String?;
    configOptions = asObjectMapList(created['configOptions']);
    if (sessionId == null || sessionId!.isEmpty) {
      throw const AcpException(
        'The harness created no session.',
        'ACP_SESSION_MISSING',
      );
    }
  }

  /// Ends the current session but keeps the process alive.
  @override
  Future<void> closeSession() async {
    final id = sessionId;
    if (id == null) return;
    sessionId = null;
    try {
      await _request('session/close', {
        'sessionId': id,
      }, timeout: const Duration(seconds: 10));
    } on AcpException {
      // A closing session may already be gone; the next session is what matters.
    }
  }

  /// Sets one advertised configuration option (model or reasoning effort).
  @override
  Future<void> setConfigOption(String configId, String value) async {
    final id = sessionId;
    if (id == null) {
      throw const AcpException('No session is open.', 'ACP_NO_SESSION');
    }
    final result = await _request('session/set_config_option', {
      'sessionId': id,
      'configId': configId,
      'value': value,
    }, timeout: const Duration(seconds: 20));
    configOptions = asObjectMapList(result['configOptions']);
  }

  /// Sends one prompt turn and resolves when the agent finishes it.
  @override
  Future<void> prompt(String text) async {
    final id = sessionId;
    if (id == null) {
      throw const AcpException('No session is open.', 'ACP_NO_SESSION');
    }
    await _request('session/prompt', {
      'sessionId': id,
      'prompt': [
        {'type': 'text', 'text': text},
      ],
    });
  }

  /// Asks the agent to cancel the turn in flight.
  @override
  void cancel() {
    final id = sessionId;
    if (id == null) return;
    _notify('session/cancel', {'sessionId': id});
  }

  /// Stops the child process. Safe to call more than once.
  @override
  Future<void> dispose() async {
    if (_closed) return;
    _closed = true;
    final process = _process;
    if (process == null) return;
    await closeSession();
    await _stdoutSubscription?.cancel();
    await _stderrSubscription?.cancel();
    try {
      await process.stdin.flush();
      await process.stdin.close();
    } catch (_) {
      // The child may already be gone.
    }
    if (!_exited) {
      process.kill(ProcessSignal.sigterm);
      final ended = await process.exitCode.timeout(
        const Duration(seconds: 5),
        onTimeout: () {
          process.kill(ProcessSignal.sigkill);
          return -1;
        },
      );
      _handleExit(ended);
    }
  }

  Future<Map<String, Object?>> _request(
    String method,
    Map<String, Object?> params, {
    Duration? timeout,
  }) {
    final process = _process;
    if (process == null || _exited) {
      throw AcpException(
        'The harness is not running.',
        'ACP_NOT_RUNNING',
        stderrTail: _stderr.toString(),
      );
    }
    final id = ++_nextId;
    final completer = Completer<Map<String, Object?>>();
    _pending[id] = completer;
    try {
      process.stdin.writeln(
        jsonEncode({
          'jsonrpc': '2.0',
          'id': id,
          'method': method,
          'params': params,
        }),
      );
    } catch (error) {
      _pending.remove(id);
      throw AcpException(
        'The harness could not receive a request: $error',
        'ACP_WRITE_FAILED',
      );
    } finally {
      if (_pending.containsKey(id)) {
        unawaited(process.stdin.flush());
      }
    }
    Future<Map<String, Object?>> pending = completer.future;
    if (timeout != null) {
      pending = pending.timeout(
        timeout,
        onTimeout: () {
          _pending.remove(id);
          throw AcpException(
            'The harness did not answer "$method" in time.',
            'ACP_TIMEOUT',
          );
        },
      );
    }
    return pending;
  }

  void _notify(String method, Map<String, Object?> params) {
    final process = _process;
    if (process == null || _exited) return;
    try {
      process.stdin.writeln(
        jsonEncode({'jsonrpc': '2.0', 'method': method, 'params': params}),
      );
      unawaited(process.stdin.flush());
    } catch (_) {
      // A transport failure is reported by the exit handler.
    }
  }

  void _respond(Object id, Map<String, Object?> result) {
    final process = _process;
    if (process == null || _exited) return;
    try {
      process.stdin.writeln(
        jsonEncode({'jsonrpc': '2.0', 'id': id, 'result': result}),
      );
      unawaited(process.stdin.flush());
    } catch (_) {
      // The exit handler owns the failure path.
    }
  }

  void _respondError(Object id, int code, String message) {
    final process = _process;
    if (process == null || _exited) return;
    try {
      process.stdin.writeln(
        jsonEncode({
          'jsonrpc': '2.0',
          'id': id,
          'error': {'code': code, 'message': message},
        }),
      );
      unawaited(process.stdin.flush());
    } catch (_) {
      // The exit handler owns the failure path.
    }
  }

  void _handleLine(String line) {
    if (line.trim().isEmpty) return;
    Map<String, Object?> message;
    try {
      final decoded = jsonDecode(line);
      if (decoded is! Map<String, Object?>) return;
      message = decoded;
    } catch (_) {
      return;
    }
    final id = message['id'];
    final method = message['method'] as String?;
    if (method != null) {
      // A request from the agent. Permission is the only client-side request
      // this client advertises; anything else is refused rather than hanging.
      if (method == 'session/update') {
        final params = asObjectMap(message['params']);
        onUpdate?.call(asObjectMap(params['update']));
        return;
      }
      if (id is int || id is String) {
        if (method == 'session/request_permission') {
          final params = asObjectMap(message['params']);
          unawaited(_answerPermission(id as Object, params));
        } else {
          _respondError(
            id as Object,
            -32601,
            'this client does not support $method',
          );
        }
      }
      return;
    }
    if (id is! int) return;
    final completer = _pending.remove(id);
    if (completer == null || completer.isCompleted) return;
    final error = message['error'];
    if (error is Map) {
      final errorMap = asObjectMap(error);
      completer.completeError(
        AcpException(
          (errorMap['message'] as String?) ??
              'The harness rejected the request.',
          (errorMap['code']?.toString()) ?? 'ACP_ERROR',
        ),
      );
      return;
    }
    final result = message['result'];
    completer.complete(result is Map<String, Object?> ? result : const {});
  }

  Future<void> _answerPermission(Object id, Map<String, Object?> params) async {
    String? optionId;
    final handler = onPermissionRequest;
    if (handler != null) {
      try {
        optionId = await handler(params);
      } catch (_) {
        optionId = null;
      }
    }
    if (optionId == null) {
      _respond(id, {
        'outcome': {'outcome': 'cancelled'},
      });
    } else {
      _respond(id, {
        'outcome': {'outcome': 'selected', 'optionId': optionId},
      });
    }
  }

  void _handleTransportError(Object error) {
    _handleExit(-1, tail: 'stream error: $error');
  }

  void _handleExit(int code, {String? tail}) {
    if (_exited) return;
    _exited = true;
    final message = tail ?? _stderr.toString();
    for (final completer in _pending.values) {
      if (!completer.isCompleted) {
        completer.completeError(
          AcpException(
            harnessStoppedSentence(code),
            'ACP_EXITED',
            stderrTail: message,
          ),
        );
      }
    }
    _pending.clear();
    onExit?.call(code, message);
  }
}

class AcpException implements Exception {
  const AcpException(this.message, this.code, {this.stderrTail = ''});

  final String message;
  final String code;
  final String stderrTail;

  @override
  String toString() => message;
}
