import 'assistant_host_target_stub.dart'
    if (dart.library.js_interop) 'assistant_host_target_web.dart'
    as implementation;

/// Hands the desktop's live project to the shared Rust assistant service.
Future<void> setAssistantHostTarget({
  required String descriptorPath,
  required String projectPath,
  required String projectName,
}) => implementation.setAssistantHostTarget(
  descriptorPath: descriptorPath,
  projectPath: projectPath,
  projectName: projectName,
);
