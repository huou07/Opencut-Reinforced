import 'dart:async';
import 'dart:io';

import 'package:or_app_bridge/or_app_bridge.dart' as rust;

import 'three_d_model.dart';
import 'three_d_scene_service_base.dart';

ThreeDSceneService createThreeDSceneService() => _NativeThreeDSceneService();

class _NativeThreeDSceneService implements ThreeDSceneService {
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
      String input;
      final explicit = modelPath?.trim() ?? '';
      if (explicit.isNotEmpty) {
        input = explicit;
      } else {
        final directory = projectPath.isEmpty
            ? Directory.current
            : File(projectPath).parent;
        final scenes = Directory(
          '${directory.path}${Platform.pathSeparator}threejs-scenes',
        );
        await scenes.create(recursive: true);
        final file = File(
          '${scenes.path}${Platform.pathSeparator}scene-${DateTime.now().millisecondsSinceEpoch}.gltf',
        );
        await file.writeAsString(
          buildThreeJsSceneGltf(
            shape: shape,
            colorRgb: colorRgb,
            motion: motion,
            transform: transform,
            camera: camera,
          ),
        );
        input = file.path;
      }
      final run = await rust.startCompanionJobWithInput(
        id: 'gltf',
        inputPath: input,
      );
      return ThreeDRenderState(
        tool: 'gltf',
        input: input,
        running: run.running,
        output: run.output,
        detail: run.detail,
        lastLine: run.lastLine,
        exitCode: run.exitCode,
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
      final runs = await rust.companionRuns();
      for (final run in runs) {
        if (run.id != tool) continue;
        return ThreeDRenderState(
          tool: tool,
          input: null,
          running: run.running,
          output: run.output,
          detail: run.detail,
          lastLine: run.lastLine,
          exitCode: run.exitCode,
        );
      }
      return ThreeDRenderState(
        tool: tool,
        errorCode: 'THREE_D_NO_JOB',
        message: 'The renderer has no recorded run for $tool.',
      );
    } catch (error) {
      return ThreeDRenderState(
        tool: tool,
        errorCode: 'THREE_D_STATUS_FAILED',
        message: '$error',
      );
    }
  }
}
