import 'acp_client.dart';

/// The desktop's client is the child process itself.
AssistantClient createAssistantClient({
  required void Function(Map<String, Object?> update) onUpdate,
  required Future<String?> Function(Map<String, Object?> request)
  onPermissionRequest,
  required void Function(int exitCode, String stderrTail) onExit,
}) => AcpClient(
  onUpdate: onUpdate,
  onPermissionRequest: onPermissionRequest,
  onExit: onExit,
);
