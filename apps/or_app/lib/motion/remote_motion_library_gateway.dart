import 'dart:convert';
import 'dart:typed_data';

import 'package:or_app_bridge/or_app_bridge.dart';

import '../project/project_error_message.dart';
import '../project/project_gateway.dart' show ProjectGatewayException;
import '../project/remote_project_gateway.dart' show RemoteProjectTransport;
import '../support/rust_i64.dart';
import 'motion_library_controller.dart';

/// Runs the MotionScene library and renderer on the host for a browser page.
///
/// A page has no filesystem, no font/text rasteriser and no FFmpeg, so every
/// operation that reads the library folder, edits a scene, renders a preview or
/// materialises a clip travels through `/api/motion/call` and returns the same
/// view shapes the desktop bridge returns.
class RemoteMotionLibraryGateway implements MotionLibraryGateway {
  const RemoteMotionLibraryGateway({required this.transport});

  final RemoteProjectTransport transport;

  Future<Map<String, Object?>> _call(
    String operation,
    Map<String, Object?> request,
  ) async {
    try {
      return await transport.post('/api/motion/call', {
        'operation': operation,
        'request': request,
      });
    } on ProjectGatewayException catch (error) {
      throw Exception(projectErrorMessage(error));
    }
  }

  Future<String> rootPath() async {
    final answer = await _call('root', const {});
    return _str(answer['root']);
  }

  @override
  Future<MotionAssetLibraryView> library(String root) async {
    final answer = await _call('library', {'root': root});
    return MotionAssetLibraryView(
      ok: _bool(answer['ok']),
      code: _str(answer['code']),
      message: _str(answer['message']),
      root: _str(answer['root']),
      entries: _entries(answer['entries']),
    );
  }

  @override
  Future<MotionAssetView> load(String root, String assetId) async {
    final answer = await _call('load', {'root': root, 'asset_id': assetId});
    return _assetView(answer);
  }

  @override
  Future<MotionAssetView> save(
    String root,
    String documentJson,
    String? category,
  ) async {
    final answer = await _call('save', {
      'root': root,
      'document_json': documentJson,
      'category': category,
    });
    return _assetView(answer);
  }

  @override
  Future<MotionAssetMutationView> remove(String root, String assetId) async {
    final answer = await _call('remove', {'root': root, 'asset_id': assetId});
    return MotionAssetMutationView(
      ok: _bool(answer['ok']),
      code: _str(answer['code']),
      message: _str(answer['message']),
      removed: _bool(answer['removed']),
    );
  }

  @override
  Future<MotionAssetView> importImage({
    required String root,
    required String sourcePath,
    required String name,
    String? category,
    required List<String> tags,
    required int width,
    required int height,
    required int seconds,
  }) async {
    final answer = await _call('import_image', {
      'root': root,
      'source_path': sourcePath,
      'name': name,
      'category': category,
      'tags': tags,
      'width': width,
      'height': height,
      'seconds': seconds,
    });
    return _assetView(answer);
  }

  @override
  Future<MotionAssetView> importSequence({
    required String root,
    required String sourcePath,
    required String name,
    required List<String> tags,
    required int width,
    required int height,
    required int seconds,
    required int count,
    required int firstIndex,
    required int frameRateNumerator,
    required int frameRateDenominator,
    required String pattern,
    String? category,
  }) async {
    final answer = await _call('import_sequence', {
      'root': root,
      'source_path': sourcePath,
      'name': name,
      'tags': tags,
      'width': width,
      'height': height,
      'seconds': seconds,
      'count': count,
      'first_index': firstIndex,
      'frame_rate_numerator': frameRateNumerator,
      'frame_rate_denominator': frameRateDenominator,
      'pattern': pattern,
      'category': category,
    });
    return _assetView(answer);
  }

  @override
  Future<MotionSceneView> assetScene({
    required String root,
    required String assetId,
    required String valuesJson,
    String? sceneId,
    String? name,
  }) async {
    final answer = await _call('asset_scene', {
      'root': root,
      'asset_id': assetId,
      'values_json': valuesJson,
      'scene_id': sceneId,
      'name': name,
    });
    return _sceneView(answer);
  }

  @override
  Future<MotionSceneView> newScene({
    required String name,
    required int width,
    required int height,
    required int seconds,
  }) async {
    final answer = await _call('new_scene', {
      'name': name,
      'width': width,
      'height': height,
      'seconds': seconds,
    });
    return _sceneView(answer);
  }

  @override
  Future<MotionSceneView> append({
    required String root,
    required String sceneJson,
    required String assetId,
    required String valuesJson,
    required String prefix,
    required double offsetX,
    required double offsetY,
  }) async {
    final answer = await _call('append', {
      'root': root,
      'scene_json': sceneJson,
      'asset_id': assetId,
      'values_json': valuesJson,
      'prefix': prefix,
      'offset_x': offsetX,
      'offset_y': offsetY,
    });
    return _sceneView(answer);
  }

  @override
  Future<MotionScenePreviewView> preview({
    required String root,
    required String sceneJson,
    required int atMilliseconds,
  }) async {
    final answer = await _call('preview', {
      'root': root,
      'scene_json': sceneJson,
      'at_milliseconds': atMilliseconds,
    });
    return MotionScenePreviewView(
      ok: _bool(answer['ok']),
      code: _str(answer['code']),
      message: _str(answer['message']),
      png: _bytes(answer['png']),
      width: _int(answer['width']),
      height: _int(answer['height']),
    );
  }

  @override
  Future<MotionSceneView> editScene({
    required String root,
    required String sceneJson,
    required String editJson,
  }) async {
    final answer = await _call('edit_scene', {
      'root': root,
      'scene_json': sceneJson,
      'edit_json': editJson,
    });
    return _sceneView(answer);
  }

  @override
  Future<MotionMaterializationView> materializeScene({
    required String root,
    required String sceneJson,
    required String outputPath,
    required int frameRateNumerator,
    required int frameRateDenominator,
    required int width,
    required int height,
  }) async {
    final answer = await _call('materialize_scene', {
      'root': root,
      'scene_json': sceneJson,
      'output_path': outputPath,
      'frame_rate_numerator': frameRateNumerator,
      'frame_rate_denominator': frameRateDenominator,
      'width': width,
      'height': height,
    });
    return _materializationView(answer);
  }

  @override
  Future<MotionMaterializationView> materializeAsset({
    required String root,
    required String assetId,
    required String valuesJson,
    required String outputPath,
    required int frameRateNumerator,
    required int frameRateDenominator,
    required int width,
    required int height,
  }) async {
    final answer = await _call('materialize_asset', {
      'root': root,
      'asset_id': assetId,
      'values_json': valuesJson,
      'output_path': outputPath,
      'frame_rate_numerator': frameRateNumerator,
      'frame_rate_denominator': frameRateDenominator,
      'width': width,
      'height': height,
    });
    return _materializationView(answer);
  }

  @override
  Future<MotionAssetView> saveScene({
    required String root,
    required String sceneJson,
    required String name,
    String? category,
  }) async {
    final answer = await _call('save_scene', {
      'root': root,
      'scene_json': sceneJson,
      'name': name,
      'category': category,
    });
    return _assetView(answer);
  }

  @override
  Future<MotionSceneView> readScene({
    required String root,
    required String path,
  }) async {
    final answer = await _call('read_scene', {'root': root, 'path': path});
    return _sceneView(answer);
  }

  @override
  Future<MotionSceneView> readStarter({
    required String root,
    required String sceneJson,
    required String path,
  }) async {
    final answer = await _call('open_scene_json', {
      'root': root,
      'scene_json': sceneJson,
    });
    return _sceneView(answer);
  }

  @override
  Future<MotionSceneView> sceneFromAsset({
    required String root,
    required String assetId,
  }) async {
    final answer = await _call('scene_from_asset', {
      'root': root,
      'asset_id': assetId,
    });
    return _sceneView(answer);
  }
}

bool _bool(Object? value) => value is bool ? value : value == true;

int _int(Object? value) {
  if (value is int) return value;
  if (value is num) return value.toInt();
  return int.tryParse('${value ?? ''}') ?? 0;
}

double _double(Object? value) {
  if (value is num) return value.toDouble();
  return double.tryParse('${value ?? ''}') ?? 0;
}

String _str(Object? value) => value is String ? value : '';

Uint8List _bytes(Object? value) {
  if (value is String && value.isNotEmpty) {
    try {
      return base64Decode(value);
    } on FormatException {
      return Uint8List(0);
    }
  }
  if (value is List) {
    return Uint8List.fromList([
      for (final item in value)
        if (item is num) item.toInt(),
    ]);
  }
  return Uint8List(0);
}

List<String> _strings(Object? value) => [
  if (value is List)
    for (final item in value)
      if (item is String) item,
];

List<MotionAssetParameterView> _parameters(Object? value) {
  if (value is! List) return const [];
  return [
    for (final item in value)
      if (item is Map)
        MotionAssetParameterView(
          id: _str(item['id']),
          label: _str(item['label']),
          kind: _str(item['kind']),
          nodeId: _str(item['node_id']),
          field: _str(item['field']),
          defaultJson: _str(item['default_json']),
          min: item['min'] == null ? null : _double(item['min']),
          max: item['max'] == null ? null : _double(item['max']),
          choices: _strings(item['choices']),
        ),
  ];
}

List<MotionAssetEntryView> _entries(Object? value) {
  if (value is! List) return const [];
  return [
    for (final item in value)
      if (item is Map)
        MotionAssetEntryView(
          assetId: _str(item['asset_id']),
          name: _str(item['name']),
          category: _str(item['category']),
          categorySource: _str(item['category_source']),
          kind: _str(item['kind']),
          tags: _strings(item['tags']),
          canvasWidth: _int(item['canvas_width']),
          canvasHeight: _int(item['canvas_height']),
          durationMilliseconds: rustI64(_int(item['duration_milliseconds'])),
          previewPath: _str(item['preview_path']),
        ),
  ];
}

MotionAssetView _assetView(Map<String, Object?> json) => MotionAssetView(
  ok: _bool(json['ok']),
  code: _str(json['code']),
  message: _str(json['message']),
  assetId: _str(json['asset_id']),
  name: _str(json['name']),
  category: _str(json['category']),
  categorySource: _str(json['category_source']),
  kind: _str(json['kind']),
  tags: _strings(json['tags']),
  canvasWidth: _int(json['canvas_width']),
  canvasHeight: _int(json['canvas_height']),
  durationMilliseconds: rustI64(_int(json['duration_milliseconds'])),
  previewPath: _str(json['preview_path']),
  documentJson: _str(json['document_json']),
  parameters: _parameters(json['parameters']),
);

List<MotionSceneNodeView> _nodes(Object? value) {
  if (value is! List) return const [];
  return [
    for (final item in value)
      if (item is Map)
        MotionSceneNodeView(
          nodeId: _str(item['node_id']),
          kind: _str(item['kind']),
          text: _str(item['text']),
          x: _double(item['x']),
          y: _double(item['y']),
          width: _double(item['width']),
          height: _double(item['height']),
          fontSize: _double(item['font_size']),
          opacity: _double(item['opacity']),
          hasFill: _bool(item['has_fill']),
          fillRed: _int(item['fill_red']),
          fillGreen: _int(item['fill_green']),
          fillBlue: _int(item['fill_blue']),
          fillAlpha: _int(item['fill_alpha']),
          hasStroke: _bool(item['has_stroke']),
          strokeRed: _int(item['stroke_red']),
          strokeGreen: _int(item['stroke_green']),
          strokeBlue: _int(item['stroke_blue']),
          strokeAlpha: _int(item['stroke_alpha']),
          strokeWidth: _double(item['stroke_width']),
          rotationDegrees: _double(item['rotation_degrees']),
          resizable: _bool(item['resizable']),
          strokeable: _bool(item['strokeable']),
          depth: _int(item['depth']),
          animated: _bool(item['animated']),
        ),
  ];
}

MotionSceneView _sceneView(Map<String, Object?> json) => MotionSceneView(
  ok: _bool(json['ok']),
  code: _str(json['code']),
  message: _str(json['message']),
  sceneJson: _str(json['scene_json']),
  sceneId: _str(json['scene_id']),
  name: _str(json['name']),
  width: _int(json['width']),
  height: _int(json['height']),
  durationMilliseconds: rustI64(_int(json['duration_milliseconds'])),
  previewPng: _bytes(json['preview_png']),
  nodes: _nodes(json['nodes']),
);

MotionMaterializationView _materializationView(Map<String, Object?> json) =>
    MotionMaterializationView(
      succeeded: _bool(json['succeeded']),
      code: _str(json['code']),
      message: _str(json['message']),
      outputPath: _str(json['output_path']),
      sceneId: _str(json['scene_id']),
      sceneName: _str(json['scene_name']),
      width: _int(json['width']),
      height: _int(json['height']),
      frameRateNumerator: _int(json['frame_rate_numerator']),
      frameRateDenominator: _int(json['frame_rate_denominator']),
      frameCount: BigInt.from(_int(json['frame_count'])),
      durationNumerator: rustI64(_int(json['duration_numerator'])),
      durationDenominator: rustI64(_int(json['duration_denominator'])),
      bytesWritten: BigInt.from(_int(json['bytes_written'])),
    );
