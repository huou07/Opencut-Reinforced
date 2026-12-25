import 'three_d_model.dart';

/// One render job's state for the 3D workflow.
class ThreeDRenderState {
  const ThreeDRenderState({
    required this.tool,
    this.input,
    this.running = false,
    this.output,
    this.detail = '',
    this.lastLine = '',
    this.exitCode,
    this.errorCode,
    this.message,
  });

  final String tool;
  final String? input;
  final bool running;
  final String? output;
  final String detail;
  final String lastLine;
  final int? exitCode;
  final String? errorCode;
  final String? message;

  bool get failed => !running && (exitCode != null && exitCode != 0);
}

/// Runs the host's Three.js renderer for a scene created in the editor, or a
/// model file the person already owns.
abstract interface class ThreeDSceneService {
  Future<ThreeDRenderState> render({
    required String projectPath,
    required String shape,
    required int colorRgb,
    required String motion,
    String? modelPath,
    ThreeDTransform transform = ThreeDTransform.identity,
    ThreeDCamera camera = ThreeDCamera.initial,
  });

  Future<ThreeDRenderState> status(String tool);
}
