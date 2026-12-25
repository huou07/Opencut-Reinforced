import '../project/project_error_message.dart';
import '../project/project_gateway.dart';
import '../project/web_surface_transport.dart';
import 'three_d_model.dart';
import 'three_d_scene_service_base.dart';

ThreeDSceneService createThreeDSceneService() => _WebThreeDSceneService();

class _WebThreeDSceneService implements ThreeDSceneService {
  final WebSurfaceTransport _transport = WebSurfaceTransport();

  @override
  Future<ThreeDRenderState> render({
    required String projectPath,
    required String shape,
    required int colorRgb,
    required String motion,
    String? modelPath,
    ThreeDTransform transform = ThreeDTransform.identity,
    ThreeDCamera camera = ThreeDCamera.initial,
  }) async {
    try {
      final explicit = modelPath?.trim() ?? '';
      final body = <String, Object?>{
        if (explicit.isNotEmpty) 'model_path': explicit,
        if (explicit.isEmpty)
          'gltf': buildThreeJsSceneGltf(
            shape: shape,
            colorRgb: colorRgb,
            motion: motion,
            transform: transform,
            camera: camera,
          ),
      };
      final answer = await _transport.post('/api/3d/render', body);
      return _stateFrom(answer, fallbackTool: 'gltf');
    } on ProjectGatewayException catch (error) {
      return ThreeDRenderState(
        tool: 'gltf',
        errorCode: error.code,
        message: projectErrorMessage(error),
      );
    } catch (error) {
      return ThreeDRenderState(
        tool: 'gltf',
        errorCode: 'THREE_D_RENDER_FAILED',
        message: '$error',
      );
    }
  }

  @override
  Future<ThreeDRenderState> status(String tool) async {
    try {
      final answer = await _transport.get(
        '/api/3d/status?tool=${Uri.encodeQueryComponent(tool)}',
      );
      return _stateFrom(answer, fallbackTool: tool);
    } on ProjectGatewayException catch (error) {
      return ThreeDRenderState(
        tool: tool,
        errorCode: error.code,
        message: projectErrorMessage(error),
      );
    } catch (error) {
      return ThreeDRenderState(
        tool: tool,
        errorCode: 'THREE_D_STATUS_FAILED',
        message: '$error',
      );
    }
  }

  ThreeDRenderState _stateFrom(
    Map<String, Object?> answer, {
    required String fallbackTool,
  }) {
    final run = answer['run'];
    final runMap = run is Map<String, Object?>
        ? run
        : const <String, Object?>{};
    final tool = answer['tool'];
    final input = answer['input'];
    final output = runMap['output'];
    final exit = runMap['exit_code'];
    return ThreeDRenderState(
      tool: tool is String && tool.isNotEmpty ? tool : fallbackTool,
      input: input is String ? input : null,
      running: runMap['running'] == true,
      output: output is String && output.isNotEmpty ? output : null,
      detail: (runMap['detail'] as String?) ?? '',
      lastLine: (runMap['last_line'] as String?) ?? '',
      exitCode: exit is int ? exit : (exit is num ? exit.toInt() : null),
    );
  }
}
