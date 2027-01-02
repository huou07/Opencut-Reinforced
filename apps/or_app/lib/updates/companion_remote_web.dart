import '../project/project_gateway.dart';
import '../project/web_surface_transport.dart';

final WebSurfaceTransport _transport = WebSurfaceTransport();

Never _failed(Object error) {
  if (error is ProjectGatewayException) {
    throw ProjectGatewayException(error.code, error.message);
  }
  throw ProjectGatewayException('WEB_COMPANION_FAILED', '$error');
}

Future<Map<String, Object?>> _get(String path) async {
  try {
    return await _transport.get(path);
  } on Object catch (error) {
    _failed(error);
  }
}

Future<Map<String, Object?>> _post(
  String path,
  Map<String, Object?> body,
) async {
  try {
    return await _transport.post(path, body);
  } on Object catch (error) {
    _failed(error);
  }
}

Future<List<Map<String, Object?>>> fetchCompanionTools() async {
  final answer = await _get('/api/companion/tools');
  final raw = answer['tools'];
  if (raw is! List) return const [];
  return [
    for (final item in raw)
      if (item is Map) Map<String, Object?>.from(item),
  ];
}

Future<Map<String, Object?>> checkCompanionTool(String id) async {
  final answer = await _post('/api/companion/tools/check', {'id': id});
  final raw = answer['tool'];
  if (raw is Map) return Map<String, Object?>.from(raw);
  return const {};
}

Future<Map<String, Object?>> launchCompanionTool(String id) async {
  final answer = await _post('/api/companion/tools/launch', {'id': id});
  final raw = answer['launch'];
  if (raw is Map) return Map<String, Object?>.from(raw);
  return const {};
}

Future<List<Map<String, Object?>>> fetchCompanionRuns() async {
  final answer = await _get('/api/companion/runs');
  final raw = answer['runs'];
  if (raw is! List) return const [];
  return [
    for (final item in raw)
      if (item is Map) Map<String, Object?>.from(item),
  ];
}

Future<Map<String, Object?>> startCompanionJob(
  String id, {
  String? inputPath,
  String? artboard,
  String? stateMachine,
  String? animation,
}) async {
  final answer = await _post('/api/companion/jobs/start', {
    'id': id,
    if (inputPath != null && inputPath.isNotEmpty) 'input_path': inputPath,
    if (artboard != null && artboard.isNotEmpty) 'artboard': artboard,
    if (stateMachine != null && stateMachine.isNotEmpty)
      'state_machine': stateMachine,
    if (animation != null && animation.isNotEmpty) 'animation': animation,
  });
  final raw = answer['run'];
  if (raw is Map) return Map<String, Object?>.from(raw);
  return const {};
}

Future<Map<String, Object?>> stopCompanionJob(String id) async {
  final answer = await _post('/api/companion/jobs/stop', {'id': id});
  final raw = answer['run'];
  if (raw is Map) return Map<String, Object?>.from(raw);
  return const {};
}

Future<String?> describeCompanionInput(String id, String inputPath) async {
  final answer = await _post('/api/companion/describe', {
    'id': id,
    'input_path': inputPath,
  });
  final raw = answer['described'];
  return raw is String ? raw : null;
}

Future<Map<String, Object?>> runCompanionSetup(
  String id, {
  required bool remove,
}) => _post('/api/companion/tools/setup', {'id': id, 'remove': remove});
