import 'dart:async';

import 'package:flutter/foundation.dart' show visibleForTesting;

import 'project_gateway.dart';

/// The channel a browser uses to reach the core running on the host.
///
/// It is an interface, not an HTTP client, so the gateway below can be tested on
/// a machine with no browser and no network: the test hands it a transport that
/// records what it was asked to send.
abstract interface class RemoteProjectTransport {
  /// Sends one request to a host path and returns the decoded JSON object.
  Future<Map<String, Object?>> post(String path, Map<String, Object?> body);

  /// Reads one host path. The handshake is the only reader today: it asks
  /// `/api/session` which project the host has open.
  Future<Map<String, Object?>> get(String path);
}

/// Asks the host which project it has open and returns a gateway pointed at it.
///
/// The three identifiers come from `/api/session`, which the host answers with the
/// flattened `project.summary` query result (`ProjectSummary` in
/// `crates/or_core/src/application/types.rs:2722`): `project_id`,
/// `project_instance_id`, `project_revision`.
Future<RemoteProjectGateway> attachToHostSurface(
  RemoteProjectTransport transport,
) async {
  final session = await transport.get('/api/session');
  final projectId = session['project_id'];
  final instanceId = session['project_instance_id'];
  final revision = session['project_revision'];
  if (projectId is! String || instanceId is! String || revision is! int) {
    throw const ProjectGatewayException(
      'WEB_SESSION_UNREADABLE',
      'the host did not describe the project it has open',
    );
  }
  return RemoteProjectGateway(
    transport: transport,
    projectId: projectId,
    projectInstanceId: instanceId,
    revision: revision,
  );
}

/// The [ProjectGateway] a browser uses.
///
/// The application channel is generic: `POST /api/query` and `POST /api/command`
/// carry the same `ApplicationRequest` envelopes the desktop window's own core
/// deserialises (`#[serde(tag = "kind", content = "request")]`,
/// `crates/or_core/src/application/types.rs:3242`), which is why one transport
/// can reach every command and query without a route per feature.
///
/// Everything not yet routed through [query] and [command] throws: a browser that
/// silently did nothing would look like a browser that worked, and the point of
/// this seam is that the remaining work is visible in one list.
class RemoteProjectGateway implements ProjectGateway {
  RemoteProjectGateway({
    required this.transport,
    required this.projectId,
    required this.projectInstanceId,
    required this.revision,
  });

  final RemoteProjectTransport transport;

  /// Which project on the host this browser is looking at.
  final String projectId;

  /// Which run of that project: a reopened file is a different instance, and the
  /// host refuses a revision from a run that has ended.
  final String projectInstanceId;

  /// The revision the next command will be written against, as the host last
  /// reported it.
  int revision;

  @visibleForTesting
  Future<Map<String, Object?>> query(
    String queryId, [
    Map<String, Object?> arguments = const {},
  ]) async {
    final answer = await transport.post('/api/query', {
      'kind': 'query',
      'request': {
        'query_id': queryId,
        'schema_version': 1,
        'project_id': projectId,
        'project_instance_id': projectInstanceId,
        'arguments': arguments,
      },
    });
    return _resultOf(answer, queryId) ?? (throw _missingAnswer(queryId));
  }

  /// Runs one command against the revision the host last reported.
  ///
  /// The answer carries the revision the command produced, so the next command
  /// does not have to ask for it again: a browser that guessed would be refused
  /// as stale after its own first edit.
  @visibleForTesting
  Future<Map<String, Object?>> command(
    String commandId,
    Map<String, Object?> arguments, {
    int schemaVersion = 1,
  }) async {
    final answer = await transport.post('/api/command', {
      'kind': 'command',
      'request': {
        'command_id': commandId,
        'schema_version': schemaVersion,
        'project_id': projectId,
        'project_instance_id': projectInstanceId,
        'expected_project_revision': revision,
        'arguments': arguments,
      },
    });
    final result =
        _resultOf(answer, commandId) ?? (throw _missingAnswer(commandId));
    final after = result['after_revision'];
    if (after is int) revision = after;
    return result;
  }

  Map<String, Object?>? _resultOf(Map<String, Object?> answer, String id) {
    final result = answer['result'];
    if (result is Map<String, Object?>) return result;
    // A refusal arrives as `{"kind": "error", "code": ..., "message": ...}` or as a
    // bare `{"code": ..., "message": ...}`; both are the host saying no in words a
    // person can read, so they are raised as they are rather than rewritten.
    final code = answer['code'];
    final message = answer['message'];
    if (code is String) {
      throw ProjectGatewayException(
        code,
        message is String ? message : 'the host refused $id',
      );
    }
    return null;
  }

  ProjectGatewayException _missingAnswer(String id) => ProjectGatewayException(
    'REMOTE_NO_RESULT',
    'the host answered $id without a result',
  );

  @override
  dynamic noSuchMethod(Invocation invocation) {
    throw UnsupportedError(
      '${invocation.memberName} is not routed to the host yet: the browser reuses '
      'the desktop UI, and the remaining gateway methods are the work left in '
      'docs/architecture/remote-web-shares-the-window.md',
    );
  }
}
