Future<List<Map<String, Object?>>> fetchCompanionTools() async => const [];
Future<Map<String, Object?>> checkCompanionTool(String id) async => const {};
Future<Map<String, Object?>> launchCompanionTool(String id) async => const {};
Future<List<Map<String, Object?>>> fetchCompanionRuns() async => const [];
Future<Map<String, Object?>> startCompanionJob(
  String id, {
  String? inputPath,
  String? artboard,
  String? stateMachine,
  String? animation,
}) async => const {};
Future<Map<String, Object?>> stopCompanionJob(String id) async => const {};
Future<String?> describeCompanionInput(String id, String inputPath) async =>
    null;
Future<Map<String, Object?>> runCompanionSetup(
  String id, {
  required bool remove,
}) async => const {
  'succeeded': false,
  'summary': 'Companion setup only runs on the host.',
};
