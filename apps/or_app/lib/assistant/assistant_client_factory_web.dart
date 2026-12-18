import '../project/web_surface_transport.dart';
import 'acp_client.dart';
import 'assistant_remote_client.dart';

/// The browser has no process, so it talks to the host that owns the session.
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
  transport: WebSurfaceTransport(),
  onUpdate: onUpdate,
  onPermissionRequest: onPermissionRequest,
  onExit: onExit,
);
