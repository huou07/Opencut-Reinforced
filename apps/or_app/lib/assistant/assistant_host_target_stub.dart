import 'package:or_app_bridge/or_app_bridge.dart' as rust;

Future<void> setAssistantHostTarget({
  required String descriptorPath,
  required String projectPath,
  required String projectName,
}) async {
  try {
    await rust.assistantHostSetTarget(
      descriptorPath: descriptorPath,
      projectPath: projectPath,
      projectName: projectName,
    );
  } on StateError {
    // The Rust bridge is not initialised (an isolated widget test that builds
    // the shell without `RustLib.init()`). The desktop host only needs the
    // pointer when an assistant prompt is sent; there is no host in this
    // process, so the update is a no-op rather than an uncaught exception.
  }
}
