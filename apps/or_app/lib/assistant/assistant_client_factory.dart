import 'assistant_client_factory_native.dart'
    if (dart.library.js_interop) 'assistant_client_factory_web.dart'
    as implementation;
import 'acp_client.dart';

/// Builds the client that matches where this build runs.
AssistantClient createAssistantClient({
  required void Function(String? sessionId, Map<String, Object?> update)
  onUpdate,
  required Future<String?> Function(
    String? sessionId,
    Map<String, Object?> request,
  )
  onPermissionRequest,
  required void Function(int exitCode, String stderrTail) onExit,
}) => implementation.createAssistantClient(
  onUpdate: onUpdate,
  onPermissionRequest: onPermissionRequest,
  onExit: onExit,
);
