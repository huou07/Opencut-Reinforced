import 'dart:convert';

import 'package:or_app_bridge/or_app_bridge.dart' as rust;

import '../project/project_gateway.dart';
import '../project/remote_project_gateway.dart';
import 'acp_client.dart';
import 'assistant_remote_client.dart';

/// Desktop's transport to the one Rust-owned assistant service in this process.
///
/// The same `AssistantService` serves the embedded Web Remote over HTTP; the
/// desktop calls it directly through the bridge, so both surfaces share one
/// harness process, one transcript and one session state.
class HostAssistantTransport implements RemoteProjectTransport {
  @override
  Future<Map<String, Object?>> get(String path) async {
    try {
      return _decode(await rust.assistantHostGet(path: path));
    } on Object catch (error) {
      throw _failure(error);
    }
  }

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async {
    try {
      return _decode(
        await rust.assistantHostPost(path: path, body: jsonEncode(body)),
      );
    } on Object catch (error) {
      throw _failure(error);
    }
  }

  @override
  Stream<Map<String, Object?>> events() => const Stream.empty();

  Map<String, Object?> _decode(String text) {
    final value = jsonDecode(text);
    return value is Map<String, Object?> ? value : const {};
  }

  ProjectGatewayException _failure(Object error) {
    if (error is ProjectGatewayException) return error;
    final text = '$error';
    final separator = text.indexOf('\u001f');
    if (separator > 0) {
      return ProjectGatewayException(
        text.substring(0, separator),
        text.substring(separator + 1),
      );
    }
    return ProjectGatewayException(
      'ASSISTANT_HOST_FAILED',
      text.replaceFirst('AnyhowException(', '').replaceFirst(')', ''),
    );
  }
}

/// The desktop's client is the host-owned Rust assistant service, the same one
/// the browser reaches over the embedded server.
AssistantClient createAssistantClient({
  required void Function(String? sessionId, Map<String, Object?> update)
  onUpdate,
  required Future<String?> Function(
    String? sessionId,
    Map<String, Object?> request,
  )
  onPermissionRequest,
  required void Function(int exitCode, String stderrTail) onExit,
}) => RemoteAssistantClient(
  transport: HostAssistantTransport(),
  onUpdate: onUpdate,
  onPermissionRequest: onPermissionRequest,
  onExit: onExit,
);
