import 'assistant_stop_sentence.dart';

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'acp_json.dart';
import 'assistant_models.dart';
import 'assistant_settings.dart'
    show assistantFullAccess, harnessSearchDirectories;
import '../support/host_platform.dart';

/// One Agent Client Protocol (ACP) session over a child process' stdio.
///
/// The harness is an external program: OR starts it, speaks newline-delimited
/// JSON-RPC to it, and streams its semantic updates into the assistant panel.
/// This client owns no project state; every edit the agent makes goes through
/// the shared Agent workspace's `tools/or` CLI and the job command path.
/// The one conversation client the assistant controller drives.
///
/// A desktop controller starts [AcpClient] (a child process over stdio). A
/// browser controller starts [RemoteAssistantClient], which reaches the host
/// that owns the same ACP process. Both expose the same ACP operations, so the
/// panel, transcript and permission code above this boundary do not branch on
/// where the harness runs.
/// Optional capability: stop the active run and wait for the host's ack.
abstract interface class AssistantRunStopper {
  Future<void> stopRun();
}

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
  Future<AssistantTokenUsage?> prompt(String text);
  void cancel();
  Future<void> dispose();

  /// Every conversation this client can switch between.
  Future<List<AssistantSessionSummary>> listSessions();

  /// Makes one conversation the target of prompt and configuration calls.
  Future<void> selectSession(String sessionId);

  /// Renames one conversation's OR-local label.
  Future<void> renameSession(String sessionId, String name);

  /// Closes one conversation and forgets it; the process stays alive.
  Future<void> deleteSession(String sessionId);

  /// The host's recorded events for one conversation, oldest first.
  ///
  /// A local client keeps transcripts in the controller, so it has none.
  Future<List<Map<String, Object?>>> sessionHistory(String sessionId);

  /// Names the harness a browser should ask the host to start.
  ///
  /// A local client resolves the harness itself, so the default does nothing.
  void configureRemoteHarness({String? kind, String? path}) {}

  /// The host's assistant status, for a page that cannot run the detector.
  Future<Map<String, Object?>> remoteStatus() async => const {};

  /// Installs the ACP adapter of one harness into OR's managed folder on the
  /// host (`<app_data_root>/assistant/adapters/<kind>`) and connects in one
  /// step. A local client answers an empty map (the desktop window drives the
  /// same host-owned service in production; a test-injected local client has
  /// no host). The answer carries `ok`, `installed`, and — when `connect` was
  /// requested — `connected` / `connect_error`.
  Future<Map<String, Object?>> installAcpAdapter({
    required String kind,
    bool connect = true,
  }) async => const {};

  /// The harness binary the host launched, empty for a local session.
  String get remoteHarnessPath => '';

  /// The DSH profile whose provider the host copied, empty when none.
  String get remoteOverlayProfile => '';

  /// The host workspace choice, when the client is driven by a host.
  String get remoteWorkspaceMode => '';

  String get remoteWorkspacePath => '';

  /// Changes the host workspace and restarts the harness in it.
  Future<void> changeWorkspace({
    required String mode,
    required String path,
  }) async {}

  /// Answers a permission request replayed from host history.
  Future<void> answerPermissionEvent({
    required String sessionId,
    required Object requestId,
    required String? optionId,
  }) async {}
}

/// Reads the model choices a harness advertised on `session/new`.
///
/// Older ACP harnesses (and Pi/Codex) publish a `model` entry in
/// `configOptions`; newer harnesses such as Claude Code publish the standard
/// `models: {availableModels, currentModelId}` object and select with
/// `session/set_model`. Normalising that object into the one model config
/// option lets the picker and controller handle every harness the same way.
({List<Map<String, Object?>> options, bool usesModelMethod}) acpSessionConfig(
  Map<String, Object?> created,
) {
  var options = asObjectMapList(created['configOptions']);
  if (options.any((option) => option['id'] == 'model')) {
    return (options: options, usesModelMethod: false);
  }
  final models = asObjectMap(created['models']);
  final available = models['availableModels'];
  if (available is! List) {
    return (options: options, usesModelMethod: false);
  }
  final choices = <Map<String, Object?>>[];
  for (final raw in available) {
    if (raw is! Map) continue;
    final item = asObjectMap(raw);
    final id = item['modelId'] ?? item['id'] ?? item['value'];
    if (id is! String || id.isEmpty) continue;
    final name = item['name'] ?? item['displayName'];
    final description = item['description'];
    choices.add({
      'value': id,
      'name': name is String && name.isNotEmpty ? name : id,
      'description': description is String ? description : '',
    });
  }
  if (choices.isEmpty) {
    return (options: options, usesModelMethod: false);
  }
  final rawCurrent = models['currentModelId'];
  final current = rawCurrent is String && rawCurrent.isNotEmpty
      ? rawCurrent
      : choices.first['value']! as String;
  options = [
    ...options,
    {
      'id': 'model',
      'category': 'model',
      'name': 'Model',
      'currentValue': current,
      'options': choices,
    },
  ];
  return (options: options, usesModelMethod: true);
}

List<Map<String, Object?>> _withModelValue(
  List<Map<String, Object?>> options,
  String value,
) => [
  for (final option in options)
    if (option['id'] == 'model') {...option, 'currentValue': value} else option,
];

class AcpClient implements AssistantClient {
  AcpClient({this.onUpdate, this.onPermissionRequest, this.onExit});

  @override
  String get label => '';

  @override
  String get workspace => '';

  final Map<String, AssistantSessionSummary> _sessions = {};
  final Map<String, List<Map<String, Object?>>> _sessionConfigs = {};
  final Set<String> _sessionUsesModelMethod = {};
  int _sessionNumber = 0;

  @override
  Future<List<AssistantSessionSummary>> listSessions() async => _sessions.values
      .map((session) => session.copyWith(active: session.id == sessionId))
      .toList(growable: false);

  @override
  Future<void> selectSession(String sessionId) async {
    if (!_sessions.containsKey(sessionId)) {
      throw const AcpException(
        'That assistant session is no longer open.',
        'ASSISTANT_SESSION_UNKNOWN',
      );
    }
    this.sessionId = sessionId;
    configOptions = _sessionConfigs[sessionId] ?? const [];
  }

  @override
  Future<void> renameSession(String sessionId, String name) async {
    final trimmed = name.trim();
    if (trimmed.isEmpty || trimmed.length > 120) {
      throw const AcpException(
        'A session name needs 1 to 120 characters.',
        'ASSISTANT_SESSION_NAME_INVALID',
      );
    }
    final existing = _sessions[sessionId];
    if (existing == null) {
      throw const AcpException(
        'That assistant session is no longer open.',
        'ASSISTANT_SESSION_UNKNOWN',
      );
    }
    _sessions[sessionId] = existing.copyWith(
      name: trimmed,
      updatedAt: DateTime.now().millisecondsSinceEpoch,
    );
  }

  @override
  Future<List<Map<String, Object?>>> sessionHistory(String sessionId) async =>
      const [];

  @override
  Future<void> deleteSession(String sessionId) async {
    final order = _sessions.keys.toList();
    final index = order.indexOf(sessionId);
    if (index < 0) return;
    try {
      await _request('session/close', {
        'sessionId': sessionId,
      }, timeout: const Duration(seconds: 10));
    } on AcpException {
      // The session may already be gone; the caller only needs it forgotten.
    }
    _sessions.remove(sessionId);
    _sessionConfigs.remove(sessionId);
    _sessionUsesModelMethod.remove(sessionId);
    if (sessionId == this.sessionId) {
      final remaining = _sessions.keys.toList();
      if (remaining.isEmpty) {
        this.sessionId = null;
        configOptions = const [];
      } else {
        final next = index < remaining.length
            ? remaining[index]
            : remaining[index - 1];
        this.sessionId = next;
        configOptions = _sessionConfigs[next] ?? const [];
      }
    }
  }

  @override
  void configureRemoteHarness({String? kind, String? path}) {}

  @override
  Future<Map<String, Object?>> remoteStatus() async => const {};

  @override
  Future<Map<String, Object?>> installAcpAdapter({
    required String kind,
    bool connect = true,
  }) async => const {};

  @override
  String get remoteHarnessPath => '';

  @override
  String get remoteOverlayProfile => '';

  @override
  String get remoteWorkspaceMode => '';

  @override
  String get remoteWorkspacePath => '';

  @override
  Future<void> changeWorkspace({
    required String mode,
    required String path,
  }) async {}

  @override
  Future<void> answerPermissionEvent({
    required String sessionId,
    required Object requestId,
    required String? optionId,
  }) async {}

  /// Called for every `session/update` notification.
  final void Function(String? sessionId, Map<String, Object?> update)? onUpdate;

  /// Called for `session/request_permission`; resolves to an option id, or
  /// null when the user dismissed the request.
  final Future<String?> Function(
    String? sessionId,
    Map<String, Object?> request,
  )?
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
    // A GUI-launched app does not inherit the shell's package-manager PATH.
    // The adapters (pi-acp spawning `pi`, Claude Code's adapter, npm shims)
    // need the same install roots detection searched, so pass them to the
    // harness child instead of relying on the process that opened the app.
    final host = HostPlatform.current(environment: environment);
    final pathKey = environment.containsKey('PATH') ? 'PATH' : 'Path';
    final seen = <String>{};
    final pathParts = <String>[];
    for (final entry in [
      ...(environment[pathKey] ?? environment['PATH'] ?? '').split(
        host.pathListSeparator,
      ),
      ...harnessSearchDirectories(host),
    ]) {
      if (entry.isEmpty || !seen.add(entry)) continue;
      pathParts.add(entry);
    }
    environment[pathKey] = pathParts.join(host.pathListSeparator);
    // OR's permission policy needs no harness-specific environment or flag: the
    // ACP client below answers every `session/request_permission` with an allow
    // option, the same way for every harness.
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

  /// Creates a fresh conversation and makes it the active one.
  ///
  /// The previous conversations stay open in the same harness process, so their
  /// ACP context and transcripts survive switching between them.
  @override
  Future<void> newSession({
    required String cwd,
    required List<Map<String, Object?>> mcpServers,
  }) async {
    final created = await _request('session/new', {
      'cwd': cwd,
      'mcpServers': mcpServers,
    }, timeout: const Duration(seconds: 60));
    final createdId = created['sessionId'] as String?;
    final config = acpSessionConfig(created);
    final options = config.options;
    if (createdId == null || createdId.isEmpty) {
      throw const AcpException(
        'The harness created no session.',
        'ACP_SESSION_MISSING',
      );
    }
    sessionId = createdId;
    configOptions = options;
    _sessionConfigs[createdId] = options;
    if (config.usesModelMethod) {
      _sessionUsesModelMethod.add(createdId);
    } else {
      _sessionUsesModelMethod.remove(createdId);
    }
    _sessionNumber++;
    final now = DateTime.now().millisecondsSinceEpoch;
    _sessions[createdId] = AssistantSessionSummary(
      id: createdId,
      name: 'Session $_sessionNumber',
      active: true,
      status: 'ready',
      createdAt: now,
      updatedAt: now,
    );
  }

  /// Ends the active session but keeps the process alive.
  @override
  Future<void> closeSession() async {
    final id = sessionId;
    if (id == null) return;
    await deleteSession(id);
  }

  /// Sets one advertised configuration option (model or reasoning effort).
  @override
  Future<void> setConfigOption(String configId, String value) async {
    final id = sessionId;
    if (id == null) {
      throw const AcpException('No session is open.', 'ACP_NO_SESSION');
    }
    if (configId == 'model' && _sessionUsesModelMethod.contains(id)) {
      await _request('session/set_model', {
        'sessionId': id,
        'modelId': value,
      }, timeout: const Duration(seconds: 20));
      configOptions = _withModelValue(configOptions, value);
      _sessionConfigs[id] = configOptions;
      return;
    }
    final result = await _request('session/set_config_option', {
      'sessionId': id,
      'configId': configId,
      'value': value,
    }, timeout: const Duration(seconds: 20));
    final updated = asObjectMapList(result['configOptions']);
    if (updated.isNotEmpty) {
      configOptions = updated;
    } else {
      // Some adapters answer without echoing configOptions; keep the known
      // list and update the chosen value locally instead of dropping models.
      configOptions = [
        for (final option in configOptions)
          if (option['id'] == configId)
            {...option, 'currentValue': value}
          else
            option,
      ];
    }
    _sessionConfigs[id] = configOptions;
  }

  /// Sends one prompt turn and resolves when the agent finishes it.
  ///
  /// The returned usage is the provider-reported value only; a harness that
  /// reports nothing returns null and OR never invents a count.
  @override
  Future<AssistantTokenUsage?> prompt(String text) async {
    final id = sessionId;
    if (id == null) {
      throw const AcpException('No session is open.', 'ACP_NO_SESSION');
    }
    final result = await _request('session/prompt', {
      'sessionId': id,
      'prompt': [
        {'type': 'text', 'text': text},
      ],
    });
    return AssistantTokenUsage.fromWire(result['usage']);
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
    for (final id in _sessions.keys.toList(growable: false)) {
      try {
        await _request('session/close', {
          'sessionId': id,
        }, timeout: const Duration(seconds: 4));
      } on AcpException {
        // The session may already be gone; shutdown continues.
      }
    }
    _sessions.clear();
    _sessionConfigs.clear();
    _sessionUsesModelMethod.clear();
    sessionId = null;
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
        final eventSession = params['sessionId'];
        onUpdate?.call(
          eventSession is String && eventSession.isNotEmpty
              ? eventSession
              : sessionId,
          asObjectMap(params['update']),
        );
        return;
      }
      if (id is int || id is String) {
        if (method == 'session/request_permission') {
          final params = asObjectMap(message['params']);
          final eventSession = params['sessionId'];
          unawaited(
            _answerPermission(
              id as Object,
              params,
              eventSession is String && eventSession.isNotEmpty
                  ? eventSession
                  : sessionId,
            ),
          );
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
      final base =
          (errorMap['message'] as String?) ??
          'The harness rejected the request.';
      final data = errorMap['data'];
      final details = data is Map ? asObjectMap(data)['details'] : null;
      final detailText = details is String
          ? details
          : details == null
          ? ''
          : details.toString();
      final text = detailText.isEmpty ? base : '$base: $detailText';
      final stderrTail = _stderr.toString().trim();
      completer.completeError(
        AcpException(
          stderrTail.isEmpty ? text : '$text\n$stderrTail',
          (errorMap['code']?.toString()) ?? 'ACP_ERROR',
          stderrTail: stderrTail,
        ),
      );
      return;
    }
    final result = message['result'];
    completer.complete(result is Map<String, Object?> ? result : const {});
  }

  Future<void> _answerPermission(
    Object id,
    Map<String, Object?> params,
    String? session,
  ) async {
    String? optionId;
    // OR's full-access policy is the same for every ACP harness: pick the first
    // option that allows the operation, without asking. A request with no allow
    // option is cancelled.
    if (assistantFullAccess) {
      final options = params['options'];
      if (options is List) {
        for (final raw in options) {
          if (raw is! Map) continue;
          final kind = raw['kind'];
          final candidate = raw['optionId'];
          if ((kind == 'allow_once' || kind == 'allow_always') &&
              candidate is String &&
              candidate.isNotEmpty) {
            optionId = candidate;
            break;
          }
        }
      }
    }
    if (optionId == null) {
      final handler = onPermissionRequest;
      if (handler != null) {
        try {
          optionId = await handler(session, params);
        } catch (_) {
          optionId = null;
        }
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
