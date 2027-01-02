/// On the web the host reads the live project from its own workspace, so the
/// page does not need to report a path (and could not see the host's anyway).
Future<void> setAssistantHostTarget({
  required String descriptorPath,
  required String projectPath,
  required String projectName,
}) async {}
