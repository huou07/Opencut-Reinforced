import 'acp_client.dart';

/// The desktop's client is the child process itself.
AssistantClient createAssistantClient({
  required void Function(String? sessionId, Map<String, Object?> update)
  onUpdate,
  required Future<String?> Function(
    String? sessionId,
    Map<String, Object?> request,
  )
  onPermissionRequest,
  required void Function(int exitCode, String stderrTail) onExit,
}) => AcpClient(
  onUpdate: onUpdate,
  onPermissionRequest: onPermissionRequest,
  onExit: onExit,
);
