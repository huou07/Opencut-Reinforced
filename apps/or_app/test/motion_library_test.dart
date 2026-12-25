import 'dart:convert';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app_bridge/or_app_bridge.dart';
import 'package:or_app/design/or_theme.dart';
import 'package:or_app/motion/motion_curve_editor.dart';
import 'package:or_app/motion/motion_curves.dart';
import 'package:or_app/motion/motion_insert_log.dart';
import 'package:or_app/motion/motion_library_controller.dart';
import 'package:or_app/motion/motion_library_models.dart';
import 'package:or_app/motion/motion_library_panel.dart';
import 'package:or_app/motion/motion_scene_editor.dart';
import 'package:or_app/motion/motion_starters.dart';

final Uint8List _png = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==',
);

const _sceneJson = '''
{
  "format": "opencut-reinforced-motion-scene",
  "schema_version": 1,
  "scene_id": "7a2b3c4d-5e6f-4a1b-8c9d-0e1f2a3b4c5d",
  "name": "Composition",
  "duration": {"numerator": 5, "denominator": 1},
  "canvas": {"width": 1920, "height": 1080},
  "assets": [],
  "nodes": [
    {
      "node_id": "title",
      "kind": "text",
      "text": "Hello",
      "position": {"x": 100, "y": 200},
      "font_size": 72,
      "fill": {"red": 245, "green": 245, "blue": 245, "alpha": 255}
    }
  ],
  "animations": []
}
''';

/// A test double for the scene editor: the fake applies the same closed operation
/// set the Rust bridge does, so a widget test can prove a gesture reached a real
/// scene change rather than only that a call was made.
Map<String, dynamic> _applyFakeEdit(
  Map<String, dynamic> scene,
  Map<String, dynamic> edit,
) {
  final nodes = (scene['nodes'] as List).cast<Map<String, dynamic>>();
  Map<String, dynamic>? find(String id) {
    for (final node in nodes) {
      if (node['node_id'] == id) return node;
    }
    return null;
  }

  final op = edit['op'] as String;
  final id = edit['node_id'] as String?;
  switch (op) {
    case 'move':
      final node = find(id!)!;
      node['position'] = {'x': edit['x'], 'y': edit['y']};
    case 'move_many':
      for (final target
          in (edit['nodes'] as List).cast<Map<String, dynamic>>()) {
        final node = find(target['node_id'] as String)!;
        node['position'] = {'x': target['x'], 'y': target['y']};
      }
    case 'resize':
      final node = find(id!)!;
      node['size'] = {'width': edit['width'], 'height': edit['height']};
      if (edit['x'] != null && edit['y'] != null) {
        node['position'] = {'x': edit['x'], 'y': edit['y']};
      }
    case 'rotate':
      find(id!)!['rotation_degrees'] = edit['degrees'];
    case 'set_stroke':
      final node = find(id!)!;
      if (edit['color'] == null) {
        node.remove('stroke');
        node.remove('stroke_width');
      } else {
        node['stroke'] = edit['color'];
        node['stroke_width'] = edit['width'] ?? 4;
      }
    case 'set_fill_many':
      for (final target in (edit['node_ids'] as List).cast<String>()) {
        find(target)!['fill'] = edit['color'];
      }
    case 'set_text':
      find(id!)!['text'] = edit['text'];
    case 'set_fill':
      find(id!)!['fill'] = edit['color'];
    case 'set_font_size':
      find(id!)!['font_size'] = edit['font_size'];
    case 'set_font_family':
      final node = find(id!)!;
      if (edit['font'] == null) {
        node.remove('font');
      } else {
        node['font'] = edit['font'];
      }
    case 'set_font_weight':
      final node = find(id!)!;
      if (edit['weight'] == null) {
        node.remove('font_weight');
      } else {
        node['font_weight'] = edit['weight'];
      }
    case 'set_text_align':
      final node = find(id!)!;
      if (edit['align'] == null) {
        node.remove('text_align');
      } else {
        node['text_align'] = edit['align'];
      }
    case 'set_line_height':
      final node = find(id!)!;
      if (edit['line_height'] == null) {
        node.remove('line_height');
      } else {
        node['line_height'] = edit['line_height'];
      }
    case 'set_letter_spacing':
      final node = find(id!)!;
      if (edit['letter_spacing'] == null) {
        node.remove('letter_spacing');
      } else {
        node['letter_spacing'] = edit['letter_spacing'];
      }
    case 'set_corner_radius':
      final node = find(id!)!;
      if (edit['corner_radius'] == null) {
        node.remove('corner_radius');
      } else {
        node['corner_radius'] = edit['corner_radius'];
      }
    case 'delete':
      nodes.removeWhere((node) => node['node_id'] == id);
    case 'delete_many':
      final ids = (edit['node_ids'] as List).cast<String>();
      nodes.removeWhere((node) => ids.contains(node['node_id']));
    case 'add_text':
      nodes.add({
        'node_id': id,
        'kind': 'text',
        'text': edit['text'],
        'position': {'x': edit['x'], 'y': edit['y']},
        'font_size': edit['font_size'] ?? 64,
        'fill':
            edit['fill'] ??
            {'red': 245, 'green': 245, 'blue': 245, 'alpha': 255},
      });
    case 'apply_preset':
      final animations = (scene['animations'] as List?) ?? <dynamic>[];
      animations.removeWhere(
        (animation) =>
            (animation as Map<String, dynamic>)['node_id'] == id &&
            animation['property'] == edit['property'],
      );
      animations.add({
        'node_id': id,
        'property': edit['property'],
        'keyframes': edit['keyframes'],
        'easing': edit['easing'],
      });
      scene['animations'] = animations;
    case 'set_animation':
      final animations = (scene['animations'] as List?) ?? <dynamic>[];
      animations.removeWhere(
        (animation) =>
            (animation as Map<String, dynamic>)['node_id'] == id &&
            animation['property'] == edit['property'],
      );
      if (((edit['keyframes'] as List?) ?? const []).isNotEmpty) {
        final row = <String, dynamic>{
          'node_id': id,
          'property': edit['property'],
          'keyframes': edit['keyframes'],
          'easing': edit['easing'] ?? 'linear',
        };
        if (edit['easing_curve'] != null) {
          row['easing_curve'] = edit['easing_curve'];
        }
        animations.add(row);
      }
      scene['animations'] = animations;
    case 'set_camera':
      if (((edit['keyframes'] as List?) ?? const []).isEmpty) {
        scene.remove('camera');
      } else {
        final camera = <String, dynamic>{
          'keyframes': edit['keyframes'],
          'easing': edit['easing'] ?? 'linear',
        };
        if (edit['easing_curve'] != null) {
          camera['easing_curve'] = edit['easing_curve'];
        }
        scene['camera'] = camera;
      }
  }
  return scene;
}

List<MotionSceneNodeView> _fakeNodes(Map<String, dynamic> scene) {
  final nodes = (scene['nodes'] as List).cast<Map<String, dynamic>>();
  return [
    for (final node in nodes)
      () {
        final position = node['position'] as Map<String, dynamic>? ?? const {};
        final fill = node['fill'] as Map<String, dynamic>? ?? const {};
        final fontSize = (node['font_size'] as num?)?.toDouble() ?? 0;
        final text = node['text'] as String? ?? '';
        final kind = node['kind'] as String? ?? 'text';
        final isText = kind == 'text';
        final size = node['size'] as Map<String, dynamic>? ?? const {};
        final stroke = node['stroke'] as Map<String, dynamic>? ?? const {};
        final strokeWidth = (node['stroke_width'] as num?)?.toDouble() ?? 0;
        return MotionSceneNodeView(
          nodeId: node['node_id'] as String,
          kind: kind,
          text: text,
          x: (position['x'] as num?)?.toDouble() ?? 0,
          y: (position['y'] as num?)?.toDouble() ?? 0,
          width: isText
              ? text.length * fontSize * 0.56
              : (size['width'] as num?)?.toDouble() ?? 0,
          height: isText
              ? fontSize * 1.25
              : (size['height'] as num?)?.toDouble() ?? 0,
          fontSize: fontSize,
          opacity: 1,
          hasFill: fill.isNotEmpty,
          fillRed: (fill['red'] as num?)?.toInt() ?? 255,
          fillGreen: (fill['green'] as num?)?.toInt() ?? 255,
          fillBlue: (fill['blue'] as num?)?.toInt() ?? 255,
          fillAlpha: (fill['alpha'] as num?)?.toInt() ?? 255,
          hasStroke: stroke.isNotEmpty,
          strokeRed: (stroke['red'] as num?)?.toInt() ?? 255,
          strokeGreen: (stroke['green'] as num?)?.toInt() ?? 255,
          strokeBlue: (stroke['blue'] as num?)?.toInt() ?? 255,
          strokeAlpha: (stroke['alpha'] as num?)?.toInt() ?? 255,
          strokeWidth: strokeWidth,
          rotationDegrees: (node['rotation_degrees'] as num?)?.toDouble() ?? 0,
          resizable:
              kind == 'rectangle' || kind == 'ellipse' || kind == 'image',
          // A path draws its own stroke from its segments, so the bridge reports it
          // as strokeable; it is NOT resizeable, because its shape comes from
          // coordinates. The fake copies both rules or a widget test would be
          // asserting against a double that disagrees with the engine.
          strokeable:
              kind == 'rectangle' ||
              kind == 'ellipse' ||
              kind == 'arrow' ||
              kind == 'path',
          depth: 0,
          animated: false,
        );
      }(),
  ];
}

MotionAssetEntryView _entry(
  String id,
  String name,
  String category, {
  String kind = 'scene',
}) => MotionAssetEntryView(
  assetId: id,
  name: name,
  category: category,
  categorySource: 'filename',
  kind: kind,
  tags: const [],
  canvasWidth: 1920,
  canvasHeight: 1080,
  durationMilliseconds: 4000,
  previewPath: '',
);

MotionAssetView _asset(String id, String name, String category) =>
    MotionAssetView(
      ok: true,
      code: 'OK',
      message: '',
      assetId: id,
      name: name,
      category: category,
      categorySource: 'filename',
      kind: 'scene',
      tags: const [],
      canvasWidth: 1920,
      canvasHeight: 1080,
      durationMilliseconds: 4000,
      previewPath: '',
      documentJson: jsonEncode({
        'format': 'opencut-reinforced-motion-asset',
        'schema_version': 1,
        'asset_id': id,
        'name': name,
        'category': category,
        'category_source': 'filename',
        'kind': 'scene',
        'canvas': {'width': 1920, 'height': 1080},
        'duration': {'numerator': 4, 'denominator': 1},
        'parameters': [],
        'scene': {'assets': [], 'nodes': [], 'animations': []},
      }),
      parameters: [
        MotionAssetParameterView(
          id: 'title',
          label: 'Title',
          kind: 'text',
          nodeId: 'title',
          field: 'text',
          defaultJson: '"Hello"',
          min: null,
          max: null,
          choices: const [],
        ),
      ],
    );

MotionAssetView _presetAsset(String id, String name) => MotionAssetView(
  ok: true,
  code: 'OK',
  message: '',
  assetId: id,
  name: name,
  category: 'motion',
  categorySource: 'filename',
  kind: 'motion',
  tags: const [],
  canvasWidth: 1920,
  canvasHeight: 1080,
  durationMilliseconds: 4000,
  previewPath: '',
  documentJson: jsonEncode({
    'format': 'opencut-reinforced-motion-asset',
    'schema_version': 1,
    'asset_id': id,
    'name': name,
    'category': 'motion',
    'category_source': 'filename',
    'kind': 'motion',
    'canvas': {'width': 1920, 'height': 1080},
    'duration': {'numerator': 4, 'denominator': 1},
    'parameters': [],
    'preset': {
      'property': 'opacity',
      'keyframes': [
        {
          'at': {'numerator': 0, 'denominator': 1},
          'value': 0,
        },
        {
          'at': {'numerator': 1, 'denominator': 1},
          'value': 1,
        },
      ],
      'easing': 'ease_out',
    },
  }),
  parameters: const [],
);

class _FakeMotionGateway implements MotionLibraryGateway {
  final List<String> insertedCategories = [];
  int removes = 0;
  int appends = 0;
  String? lastMaterializedOutput;
  String? lastAppendedAsset;
  String? lastReadPath;
  final List<Map<String, dynamic>> edits = [];
  final List<int> previewTimes = [];
  Map<String, dynamic> scene = jsonDecode(_sceneJson) as Map<String, dynamic>;

  /// Adds a resizable, strokeable rectangle to the fake composition so a test can
  /// drive grips and outlines without an editor-only fixture scene.
  void seedRectangle({
    String nodeId = 'panel',
    double x = 900,
    double y = 600,
    double width = 400,
    double height = 200,
  }) {
    (scene['nodes'] as List).add({
      'node_id': nodeId,
      'kind': 'rectangle',
      'position': {'x': x, 'y': y},
      'size': {'width': width, 'height': height},
      'fill': {'red': 30, 'green': 30, 'blue': 30, 'alpha': 255},
    });
  }

  /// What `library()` answers instead, when a test is about a refusal.
  MotionAssetLibraryView? libraryRefusal;

  /// What the two materialise doors answer instead, when a test is about a
  /// render that the rasteriser or the encoder refused.
  MotionMaterializationView? materializeRefusal;

  @override
  Future<MotionAssetLibraryView> library(String root) async =>
      libraryRefusal ??
      MotionAssetLibraryView(
        ok: true,
        code: 'OK',
        message: '',
        root: root,
        entries: [
          _entry(
            '6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f',
            'Mountain background',
            'background',
          ),
          _entry('0b9d2f6e-5c1a-4f3b-9d8e-7a6b5c4d3e2f', 'Car', 'vehicle'),
          _entry(
            '9a1b2c3d-4e5f-4a6b-8c7d-6e5f4a3b2c1d',
            'Fade in',
            'motion',
            kind: 'motion',
          ),
        ],
      );

  @override
  Future<MotionAssetView> load(String root, String assetId) async {
    if (assetId == '9a1b2c3d-4e5f-4a6b-8c7d-6e5f4a3b2c1d') {
      return _presetAsset(assetId, 'Fade in');
    }
    return _asset(
      assetId,
      assetId == '0b9d2f6e-5c1a-4f3b-9d8e-7a6b5c4d3e2f'
          ? 'Car'
          : 'Mountain background',
      assetId == '0b9d2f6e-5c1a-4f3b-9d8e-7a6b5c4d3e2f'
          ? 'vehicle'
          : 'background',
    );
  }

  @override
  Future<MotionAssetView> save(
    String root,
    String documentJson,
    String? category,
  ) async {
    insertedCategories.add(category ?? '');
    final decoded = jsonDecode(documentJson) as Map<String, dynamic>;
    return _asset(
      decoded['asset_id'] as String,
      decoded['name'] as String,
      category ?? decoded['category'] as String,
    );
  }

  @override
  Future<MotionAssetMutationView> remove(String root, String assetId) async {
    removes += 1;
    return const MotionAssetMutationView(
      ok: true,
      code: 'OK',
      message: '',
      removed: true,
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
  }) async =>
      _asset('5d0c3b2a-1f4e-4a6b-9c8d-7e6f5a4b3c2d', name, 'background');

  /// What the panel asked for, so a lane can prove the COUNT and PATTERN it derived
  /// from the frames on disk reached the gateway.
  ({int count, int first, String pattern, String? category})?
  lastSequenceImport;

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
    lastSequenceImport = (
      count: count,
      first: firstIndex,
      pattern: pattern,
      category: category,
    );
    // The fake answers the category the door was GIVEN, so a lane can tell a controller
    // that passes one from a controller that drops it.
    return _asset(
      '7a1b2c3d-4e5f-4a6b-8c9d-0e1f2a3b4c5d',
      name,
      category ?? 'background',
    );
  }

  @override
  Future<MotionSceneView> assetScene({
    required String root,
    required String assetId,
    required String valuesJson,
    String? sceneId,
    String? name,
  }) async => MotionSceneView(
    ok: true,
    code: 'OK',
    message: '',
    sceneJson: _sceneJson,
    sceneId: '7a2b3c4d-5e6f-4a1b-8c9d-0e1f2a3b4c5d',
    name: 'Preview',
    width: 1920,
    height: 1080,
    durationMilliseconds: 4000,
    previewPng: _png,
    nodes: _fakeNodes(scene),
  );

  @override
  Future<MotionSceneView> newScene({
    required String name,
    required int width,
    required int height,
    required int seconds,
  }) async => MotionSceneView(
    ok: true,
    code: 'OK',
    message: '',
    sceneJson: _sceneJson,
    sceneId: '7a2b3c4d-5e6f-4a1b-8c9d-0e1f2a3b4c5d',
    name: name,
    width: width,
    height: height,
    durationMilliseconds: seconds * 1000,
    previewPng: _png,
    nodes: _fakeNodes(scene),
  );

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
    lastAppendedAsset = assetId;
    appends += 1;
    return MotionSceneView(
      ok: true,
      code: 'OK',
      message: '',
      sceneJson: _sceneJson,
      sceneId: '7a2b3c4d-5e6f-4a1b-8c9d-0e1f2a3b4c5d',
      name: 'Composition',
      width: 1920,
      height: 1080,
      durationMilliseconds: 5000,
      previewPng: _png,
      nodes: _fakeNodes(scene),
    );
  }

  @override
  Future<MotionSceneView> editScene({
    required String root,
    required String sceneJson,
    required String editJson,
  }) async {
    final edit = jsonDecode(editJson) as Map<String, dynamic>;
    edits.add(edit);
    final next = jsonDecode(jsonEncode(scene)) as Map<String, dynamic>;
    _applyFakeEdit(next, edit);
    scene = next;
    return MotionSceneView(
      ok: true,
      code: 'OK',
      message: '',
      sceneJson: jsonEncode(next),
      sceneId: '7a2b3c4d-5e6f-4a1b-8c9d-0e1f2a3b4c5d',
      name: 'Composition',
      width: 1920,
      height: 1080,
      durationMilliseconds: 5000,
      previewPng: _png,
      nodes: _fakeNodes(next),
    );
  }

  @override
  Future<MotionScenePreviewView> preview({
    required String root,
    required String sceneJson,
    required int atMilliseconds,
  }) async {
    previewTimes.add(atMilliseconds);
    return MotionScenePreviewView(
      ok: true,
      code: 'OK',
      message: '',
      png: _png,
      width: 1920,
      height: 1080,
    );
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
    lastMaterializedOutput = outputPath;
    if (materializeRefusal case final refusal?) return refusal;
    return MotionMaterializationView(
      succeeded: true,
      code: 'OK',
      message: '',
      outputPath: outputPath,
      sceneId: '7a2b3c4d-5e6f-4a1b-8c9d-0e1f2a3b4c5d',
      sceneName: 'Composition',
      width: width,
      height: height,
      frameRateNumerator: frameRateNumerator,
      frameRateDenominator: frameRateDenominator,
      frameCount: BigInt.from(150),
      durationNumerator: 5,
      durationDenominator: 1,
      bytesWritten: BigInt.from(1024),
    );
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
    lastMaterializedOutput = outputPath;
    if (materializeRefusal case final refusal?) return refusal;
    return MotionMaterializationView(
      succeeded: true,
      code: 'OK',
      message: '',
      outputPath: outputPath,
      sceneId: '7a2b3c4d-5e6f-4a1b-8c9d-0e1f2a3b4c5d',
      sceneName: 'Asset',
      width: width,
      height: height,
      frameRateNumerator: frameRateNumerator,
      frameRateDenominator: frameRateDenominator,
      frameCount: BigInt.from(150),
      durationNumerator: 5,
      durationDenominator: 1,
      bytesWritten: BigInt.from(1024),
    );
  }

  @override
  Future<MotionAssetView> saveScene({
    required String root,
    required String sceneJson,
    required String name,
    String? category,
  }) async => _asset(
    '1c8e3a7f-6d2b-4a4c-8e9f-0b1c2d3e4f5a',
    name,
    category ?? 'object',
  );

  @override
  Future<MotionSceneView> readScene({
    required String root,
    required String path,
  }) async {
    lastReadPath = path;
    return MotionSceneView(
      ok: true,
      code: 'OK',
      message: '',
      sceneJson: jsonEncode(scene),
      sceneId: '7a2b3c4d-5e6f-4a1b-8c9d-0e1f2a3b4c5d',
      name: 'Imported demo',
      width: 1920,
      height: 1080,
      durationMilliseconds: 5000,
      previewPng: _png,
      nodes: _fakeNodes(scene),
    );
  }

  @override
  Future<MotionSceneView> readStarter({
    required String root,
    required String sceneJson,
    required String path,
  }) => readScene(root: root, path: path);

  @override
  Future<MotionSceneView> sceneFromAsset({
    required String root,
    required String assetId,
  }) async => readScene(root: root, path: assetId);
}

void main() {
  Future<(MotionLibraryController, _FakeMotionGateway, Directory)>
  buildController() async {
    final support = await Directory.systemTemp.createTemp('or-motion-ui-');
    final gateway = _FakeMotionGateway();
    final controller = MotionLibraryController(
      gateway: gateway,
      supportDirectory: () async => support,
    );
    addTearDown(() async {
      controller.dispose();
      await support.delete(recursive: true);
    });
    await controller.initialize();
    return (controller, gateway, support);
  }

  test(
    'the catalogue, values and composition are driven by the bridge',
    () async {
      final (controller, gateway, _) = await buildController();
      expect(controller.entries, hasLength(3));
      expect(controller.root, endsWith('motion-library'));

      await controller.select(controller.entries.first);
      expect(controller.selected?.name, 'Mountain background');
      expect(controller.values['title'], 'Hello');
      expect(controller.assetPreview, isNotNull);

      controller.setValue('title', 'Changed');
      await controller.refreshPreview();
      expect(controller.values['title'], 'Changed');

      await controller.addSelectedToScene(offsetX: 40, offsetY: 20);
      expect(gateway.lastAppendedAsset, controller.selected?.assetId);
      expect(controller.hasDraft, isTrue);
      expect(controller.draftPreview, isNotNull);

      final output = await controller.materializeDraft('/tmp/out.mkv');
      expect(output?.succeeded, isTrue);
      expect(gateway.lastMaterializedOutput, '/tmp/out.mkv');

      await controller.updateSelectedCategory('nature');
      expect(gateway.insertedCategories.last, 'nature');
    },
  );

  test(
    'a dragged card materialises the values captured at drag start',
    () async {
      final (controller, gateway, _) = await buildController();
      await controller.materializeDrag(
        const MotionAssetDragData(
          assetId: '6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f',
          name: 'Mountain background',
          valuesJson: '{"title":"Dragged"}',
        ),
        '/tmp/drag.mkv',
      );
      expect(gateway.lastMaterializedOutput, '/tmp/drag.mkv');
    },
  );

  test(
    'a starter is copied into the library and opened as the draft',
    () async {
      final (controller, gateway, support) = await buildController();
      final starter = motionStarters.first;
      expect(controller.hasDraft, isFalse);

      final view = await controller.loadStarter(starter);

      expect(view, isNotNull);
      expect(controller.hasDraft, isTrue);
      // The separator is platform-dependent: the app writes a real path.
      expect(
        gateway.lastReadPath!.replaceAll(r'\', '/'),
        endsWith('starters/title-card.ormotion.json'),
      );
      final installed = File(gateway.lastReadPath!);
      expect(installed.existsSync(), isTrue);
      expect(installed.lengthSync(), greaterThan(500));
      expect(
        installed.readAsStringSync(),
        contains('opencut-reinforced-motion-scene'),
      );
      expect(installed.path, startsWith(support.path));
      expect(controller.notice, contains('Title card'));

      // Loading the same starter twice keeps one file and still seeds a draft.
      final again = await controller.loadStarter(starter);
      expect(again, isNotNull);
      final installedFiles =
          Directory('${support.path}/motion-library/starters')
              .listSync()
              .whereType<File>()
              .where((file) => file.path.endsWith('.ormotion.json'));
      expect(
        installedFiles.where(
          (file) => file.path.endsWith('title-card.ormotion.json'),
        ),
        hasLength(1),
      );
    },
  );

  test('a frame name yields the pattern and the frames beside it', () async {
    final directory = await Directory.systemTemp.createTemp('or-frame-names-');
    addTearDown(() => directory.delete(recursive: true));
    for (var index = 0; index < 3; index += 1) {
      await File(
        '${directory.path}${Platform.pathSeparator}shot_${index.toString().padLeft(2, '0')}.png',
      ).writeAsBytes([0]);
    }
    final derived = siblingsOf(
      '${directory.path}${Platform.pathSeparator}shot_01.png',
      Platform.pathSeparator,
    );
    expect(derived, isNotNull);
    expect(derived!.count, 3, reason: 'three files are on disk');
    expect(
      derived.pattern,
      'shot_%02d.png',
      reason: 'the width comes from the name, not from a constant',
    );
    // A folder numbered from ONE: `ffmpeg`'s own default. The count is the number of
    // frames that EXIST rather than one past the highest, which the counting form got
    // wrong by exactly one.
    final oneBased = await Directory.systemTemp.createTemp(
      'or-frame-one-based-',
    );
    addTearDown(() => oneBased.delete(recursive: true));
    for (var index = 1; index <= 4; index += 1) {
      await File(
        '${oneBased.path}${Platform.pathSeparator}frame-${index.toString().padLeft(4, '0')}.png',
      ).writeAsBytes([0]);
    }
    final fromOne = siblingsOf(
      '${oneBased.path}${Platform.pathSeparator}frame-0002.png',
      Platform.pathSeparator,
    );
    expect(fromOne, isNotNull);
    expect(fromOne!.count, 4, reason: 'four frames exist, numbered 1 to 4');
    expect(fromOne.first, 1, reason: 'the folder starts at frame 1');

    // A folder with a GAP: frames 0, 1, 2 and 5. The count is the contiguous run from
    // the first index — three — not the size of the set, because an asset is `count`
    // frames from `first` with no gaps. The orphan is reported so the panel can refuse by
    // name instead of failing later on a file the person can see is there.
    final gapped = await Directory.systemTemp.createTemp('or-frame-gap-');
    addTearDown(() => gapped.delete(recursive: true));
    for (final index in [0, 1, 2, 5]) {
      await File(
        '${gapped.path}${Platform.pathSeparator}frame-${index.toString().padLeft(4, '0')}.png',
      ).writeAsBytes([0]);
    }
    final fromGap = siblingsOf(
      '${gapped.path}${Platform.pathSeparator}frame-0001.png',
      Platform.pathSeparator,
    );
    expect(fromGap, isNotNull);
    expect(fromGap!.count, 3, reason: 'three frames sit next to each other');
    expect(fromGap.first, 0);
    expect(fromGap.orphaned, 1, reason: 'frame 5 is not next to frame 2');

    // A MIXED-width folder: f0, f1, f2, f10, f11. Clicking a two-digit frame must not
    // decide the pattern's width, because `first` and `count` are computed over the whole
    // folder — clicking `f10.png` used to derive `f%02d.png` with `first: 0`, which asks
    // the import for `f00.png`, a file that is not there. The width comes from the frame
    // AT the first index of the run.
    final mixed = await Directory.systemTemp.createTemp('or-frame-mixed-');
    addTearDown(() => mixed.delete(recursive: true));
    for (final name in ['f0', 'f1', 'f2', 'f10', 'f11']) {
      await File('${mixed.path}${Platform.pathSeparator}$name.png')
          .writeAsBytes([0]);
    }
    final pickedWide = siblingsOf(
      '${mixed.path}${Platform.pathSeparator}f10.png',
      Platform.pathSeparator,
    );
    expect(pickedWide, isNotNull);
    expect(
      pickedWide!.pattern,
      'f%01d.png',
      reason: 'the frame at the first index of the run decides the width',
    );
    expect(pickedWide.count, 3, reason: 'f0, f1, f2 sit next to each other');
    expect(pickedWide.first, 0);
    expect(pickedWide.orphaned, 2, reason: 'f10 and f11 are not next to f2');

    // A name with no digits cannot describe a sequence.
    expect(
      siblingsOf(
        '${directory.path}${Platform.pathSeparator}logo.png',
        Platform.pathSeparator,
      ),
      isNull,
    );
  });

  testWidgets('a folder of frames is imported by picking one of them', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(900, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    late MotionLibraryController controller;
    late _FakeMotionGateway gateway;
    late Directory support;
    late Directory frames;
    final notices = <String>[];
    await tester.runAsync(() async {
      (controller, gateway, support) = await buildController();
      frames = await Directory.systemTemp.createTemp('or-motion-frames-');
      addTearDown(() => frames.delete(recursive: true));
      // Four frames named the way a companion writes them.
      for (var index = 0; index < 4; index += 1) {
        await File(
          '${frames.path}${Platform.pathSeparator}frame-${index.toString().padLeft(4, '0')}.png',
        ).writeAsBytes([0x89, 0x50, 0x4e, 0x47]);
      }
    });
    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Scaffold(
          body: SizedBox(
            width: 340,
            height: 2000,
            child: MotionLibraryPanel(
              controller: controller,
              outputDirectory: support.path,
              onInsertClip: (_) async => true,
              onNotice: notices.add,
              onOpenCodeMotion: () {},
              pickImage: () async =>
                  '${frames.path}${Platform.pathSeparator}frame-0000.png',
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    await tester.tap(
      find.byKey(const ValueKey('motion-library-import-sequence')),
    );
    await tester.pumpAndSettle();
    expect(
      gateway.lastSequenceImport,
      isNotNull,
      reason: 'the panel reached the sequence door',
    );
    expect(
      gateway.lastSequenceImport!.count,
      4,
      reason: 'the four frames beside the chosen one are the sequence',
    );
    expect(
      gateway.lastSequenceImport!.pattern,
      'frame-%04d.png',
      reason: 'the width of the digits in the name is the pattern width',
    );
    expect(notices.join(' '), contains('4 frames'));
    // The panel does not choose a category, so it MUST pass null and let the library
    // classify — a controller that invented one would override the name rule.
    expect(
      gateway.lastSequenceImport!.category,
      isNull,
      reason: 'no explicit category means "classify me", the same as the still door',
    );
  });

  testWidgets('an empty composition offers the bundled starters', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(900, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    late MotionLibraryController controller;
    late _FakeMotionGateway gateway;
    late Directory support;
    await tester.runAsync(() async {
      (controller, gateway, support) = await buildController();
    });
    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Scaffold(
          body: SizedBox(
            width: 340,
            height: 2000,
            child: MotionLibraryPanel(
              controller: controller,
              outputDirectory: support.path,
              onInsertClip: (_) async => true,
              onNotice: (_) {},
              onOpenCodeMotion: () {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();

    expect(controller.hasDraft, isFalse);
    for (final starter in motionStarters) {
      expect(
        find.byKey(ValueKey('motion-starter-${starter.id}')),
        findsOneWidget,
      );
    }
    expect(find.text('Start from a starter'), findsOneWidget);

    await tester.runAsync(() async {
      await tester.tap(find.byKey(const ValueKey('motion-starter-end-card')));
      // The starter read is real filesystem work, and a busy full-suite run can
      // take longer than any fixed delay; wait for the state change itself.
      for (var attempt = 0; attempt < 200 && !controller.hasDraft; attempt++) {
        await Future<void>.delayed(const Duration(milliseconds: 10));
      }
    });
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));

    expect(controller.hasDraft, isTrue);
    expect(
      gateway.lastReadPath!.replaceAll(r'\', '/'),
      endsWith('starters/end-card.ormotion.json'),
    );
    // The starters give way to the composition actions once a draft exists.
    expect(find.byKey(const ValueKey('motion-starter-end-card')), findsNothing);
    expect(find.byKey(const ValueKey('motion-insert-draft')), findsOneWidget);
  });

  testWidgets('a phone at 200 % text keeps the assets below the starters', (
    tester,
  ) async {
    // The starter strip is a `Wrap`. At a large text setting its four chips stack
    // to one per row and take the whole list viewport, so the library a person
    // just opened shows four starters and not one asset. Measured 2026-12-07 in
    // the wide editor at 1440x900 with a 200 % text setting: the strip took
    // 306 px of the panel's 323 px list viewport, and
    // `scripts/ui_scenarios/motion-library.json` answered
    // `text "mountain" never appeared within 30000ms`.
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(340, 520);
    addTearDown(tester.view.reset);
    late MotionLibraryController controller;
    late Directory support;
    await tester.runAsync(() async {
      (controller, _, support) = await buildController();
    });
    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: MediaQuery(
          data: const MediaQueryData(textScaler: TextScaler.linear(2)),
          child: Scaffold(
            body: MotionLibraryPanel(
              controller: controller,
              outputDirectory: support.path,
              onInsertClip: (_) async => true,
              onNotice: (_) {},
              onOpenCodeMotion: () {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();

    expect(tester.takeException(), isNull);
    // The strip is one scrolling row rather than four stacked chips.
    expect(find.byKey(const ValueKey('motion-starter-strip')), findsOneWidget);
    // The strip costs less than a quarter of the list's height, which is what
    // leaves room for the library itself: four stacked chips cost more than the
    // whole viewport.
    expect(
      tester.getSize(find.byKey(const ValueKey('motion-starter-strip'))).height,
      lessThan(160),
    );
    // And the library's own first asset is reachable below it.
    await tester.drag(
      find.byKey(const ValueKey('motion-library-panel')).hitTestable().first,
      const Offset(0, -260),
      warnIfMissed: false,
    );
    await tester.pump();
    expect(
      find.byKey(
        const ValueKey('motion-asset-6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f'),
      ),
      findsOneWidget,
    );
  });

  testWidgets('the panel browses, edits, composes and inserts', (tester) async {
    tester.view.physicalSize = const Size(900, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    late MotionLibraryController controller;
    late _FakeMotionGateway gateway;
    late Directory support;
    // testWidgets runs in a fake-async zone; the temporary support directory is
    // real filesystem work and belongs in runAsync.
    await tester.runAsync(() async {
      (controller, gateway, support) = await buildController();
    });
    var inserted = 0;
    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Scaffold(
          body: SizedBox(
            width: 340,
            height: 2000,
            child: MotionLibraryPanel(
              controller: controller,
              outputDirectory: support.path,
              onInsertClip: (path) async {
                inserted += 1;
                return true;
              },
              onNotice: (_) {},
              onOpenCodeMotion: () {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    expect(find.text('Mountain background'), findsOneWidget);

    await tester.tap(
      find.byKey(
        const ValueKey('motion-asset-6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f'),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('motion-param-title')), findsNothing);
    expect(
      find.byKey(
        const ValueKey(
          'motion-param-6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f-title',
        ),
      ),
      findsOneWidget,
    );

    await tester.tap(find.byKey(const ValueKey('motion-add-to-scene')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 500));
    expect(controller.hasDraft, isTrue);

    await tester.tap(find.byKey(const ValueKey('motion-insert-draft')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 800));
    expect(inserted, 1);
    expect(gateway.lastMaterializedOutput, isNotNull);
  });

  testWidgets('a short rail keeps the panel actions under the list', (
    tester,
  ) async {
    // The header is a fixed 38 px row above an Expanded list and a pinned action
    // row, so a panel shorter than the fixed rows overflows before the list is
    // reached. Measured 2026-12-07 in the wide editor's rail at 1024x360 with a
    // 200 % text setting: the panel was given 114.6 px and `A RenderFlex
    // overflowed by 34 pixels on the bottom.` from `motion_library_panel.dart:359`.
    // The tab strip above the panel already names it, so the header is the row
    // that goes and the actions stay.
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 130);
    addTearDown(tester.view.reset);
    late MotionLibraryController controller;
    late Directory support;
    await tester.runAsync(() async {
      (controller, _, support) = await buildController();
    });
    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Scaffold(
          body: SizedBox(
            width: 264,
            height: 114.6,
            child: MotionLibraryPanel(
              controller: controller,
              outputDirectory: support.path,
              onInsertClip: (_) async => true,
              onNotice: (_) {},
              onOpenCodeMotion: () {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    expect(tester.takeException(), isNull);
    // The actions are what a person came for; the header is not drawn.
    expect(find.byKey(const ValueKey('motion-add-text')), findsOneWidget);
    expect(find.byKey(const ValueKey('motion-add-asset')), findsOneWidget);
    expect(
      find.byKey(const ValueKey('motion-library-import-scene')),
      findsNothing,
      reason: 'the header is the row that gives way',
    );
  });

  testWidgets('a dragged card adds to the composition preview', (tester) async {
    tester.view.physicalSize = const Size(900, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    late MotionLibraryController controller;
    late _FakeMotionGateway gateway;
    late Directory support;
    await tester.runAsync(() async {
      (controller, gateway, support) = await buildController();
    });
    await controller.select(controller.entries.first);
    await controller.addSelectedToScene();
    final before = gateway.appends;

    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Scaffold(
          body: SizedBox(
            width: 340,
            height: 2000,
            child: MotionLibraryPanel(
              controller: controller,
              outputDirectory: support.path,
              onInsertClip: (_) async => true,
              onNotice: (_) {},
              onOpenCodeMotion: () {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();

    final start = tester.getCenter(
      find.byKey(
        const ValueKey('motion-asset-6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f'),
      ),
    );
    final end = tester.getCenter(
      find.byKey(const ValueKey('motion-scene-drop')),
    );
    final gesture = await tester.startGesture(start);
    await tester.pump(const Duration(milliseconds: 100));
    await gesture.moveTo(end, timeStamp: const Duration(milliseconds: 200));
    await tester.pump(const Duration(milliseconds: 100));
    await gesture.up();
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 500));

    expect(gateway.appends, before + 1);
  });

  test(
    'scene edits move, retitle, recolour, add and delete through the bridge',
    () async {
      final (controller, gateway, _) = await buildController();
      await controller.select(controller.entries.first);
      await controller.addSelectedToScene();
      expect(controller.sceneNodes, hasLength(1));
      expect(controller.sceneNodes.single.nodeId, 'title');

      await controller.moveNode('title', 640, 360);
      expect(gateway.edits.last['op'], 'move');
      expect(controller.sceneNodes.single.x, 640);
      expect(controller.sceneNodes.single.y, 360);

      await controller.setNodeColor('title', red: 200, green: 40, blue: 90);
      expect(gateway.edits.last['op'], 'set_fill');
      expect(controller.sceneNodes.single.fillRed, 200);
      expect(controller.sceneNodes.single.fillGreen, 40);
      expect(controller.sceneNodes.single.fillBlue, 90);

      await controller.setNodeFontSize('title', 96);
      expect(controller.sceneNodes.single.fontSize, 96);

      await controller.setNodeText('title', 'Changed');
      expect(gateway.edits.last['op'], 'set_text');
      expect(controller.sceneNodes.single.text, 'Changed');

      await controller.addTextNode(text: 'Second line');
      expect(gateway.edits.last['op'], 'add_text');
      expect(controller.sceneNodes, hasLength(2));
      expect(controller.selectedNodeId, 'text-1');
      expect(controller.selectedNode?.text, 'Second line');
      // The new node lands on the canvas, not on top of the existing title.
      expect(controller.selectedNode?.x, greaterThan(0));

      await controller.nudgeSelectedNode(8, 0);
      expect(gateway.edits.last['op'], 'move');

      await controller.deleteNode('text-1');
      expect(gateway.edits.last['op'], 'delete');
      expect(controller.sceneNodes, hasLength(1));
      expect(controller.selectedNodeId, isNull);
    },
  );

  test(
    'a motion preset applies to the selected node through the edit path',
    () async {
      final (controller, gateway, _) = await buildController();
      await controller.addTextNode(text: 'Fade target');
      final preset = controller.entries.firstWhere(
        (entry) => entry.kind == 'motion',
      );
      await controller.select(preset);
      expect(controller.selected?.kind, 'motion');

      await controller.applySelectedPresetToNode();
      expect(gateway.edits.last['op'], 'apply_preset');
      expect(gateway.edits.last['node_id'], 'text-1');
      expect(gateway.edits.last['property'], 'opacity');
      expect(controller.error, isNull);
    },
  );

  test('a library refusal reads as a sentence, not as engine prose', () async {
    // Every site in the controller preferred `view.message` and fell back to
    // `view.code`, so a person saving a scene read prose written for a log: "the motion
    // library catalog is invalid: …", "no asset in the library has id 0b9d2f6e-…". None
    // of the library's own twelve codes had a sentence in the window's table, which is
    // why there was nothing else to show.
    final (controller, gateway, _) = await buildController();
    gateway.libraryRefusal = const MotionAssetLibraryView(
      ok: false,
      code: 'MOTION_LIBRARY_INVALID_CATALOG',
      message: 'the motion library catalog is invalid: duplicate asset id',
      root: '',
      entries: [],
    );
    await controller.refresh();
    expect(
      controller.error,
      isNot(contains('catalog is invalid')),
      reason: 'the engine writes that line for a log, not for a person',
    );
    expect(controller.error, contains('not one this build understands'));
    expect(
      controller.error,
      isNot(contains('MOTION_LIBRARY_INVALID_CATALOG')),
      reason: 'a wire code under a Save button names nothing a person can fix',
    );
  });

  test(
    'a library refusal the table does not know still shows the engine message',
    () async {
      // The fallback is what keeps this from hiding a refusal nobody has written a
      // sentence for yet: an unknown code must still reach the person as something.
      final (controller, gateway, _) = await buildController();
      gateway.libraryRefusal = const MotionAssetLibraryView(
        ok: false,
        code: 'MOTION_LIBRARY_NOT_YET_NAMED',
        message: 'the library answered something new',
        root: '',
        entries: [],
      );
      await controller.refresh();
      expect(controller.error, 'the library answered something new');
    },
  );

  test('add text starts a composition when no draft exists yet', () async {
    final (controller, gateway, _) = await buildController();
    expect(controller.hasDraft, isFalse);

    await controller.addTextNode(text: 'First object');

    expect(controller.hasDraft, isTrue);
    expect(controller.sceneNodes, isNotEmpty);
    expect(controller.selectedNode?.text, 'First object');
    expect(gateway.edits.last['op'], 'add_text');
  });

  test('importing a scene file seeds the editable canvas', () async {
    final (controller, _, _) = await buildController();
    expect(controller.hasDraft, isFalse);

    final view = await controller.importSceneFile('/tmp/demo.ormotion.json');

    expect(view, isNotNull);
    expect(controller.hasDraft, isTrue);
    expect(controller.sceneNodes, isNotEmpty);
    expect(controller.draftPreview, isNotNull);
    expect(controller.notice, contains('Imported'));
    expect(controller.canUndo, isTrue);
  });

  test('a saved scene can be reopened as an editable draft', () async {
    final (controller, _, _) = await buildController();

    final view = await controller.openSceneAsset(
      '1c8e3a7f-6d2b-4a4c-8e9f-0b1c2d3e4f5a',
    );

    expect(view, isNotNull);
    expect(controller.hasDraft, isTrue);
    expect(controller.sceneNodes, isNotEmpty);
    expect(controller.notice, contains('Opened'));
  });

  testWidgets('dragging a handle on the scene canvas moves the object', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(900, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    late MotionLibraryController controller;
    late _FakeMotionGateway gateway;
    late Directory support;
    await tester.runAsync(() async {
      (controller, gateway, support) = await buildController();
    });
    await controller.select(controller.entries.first);
    await controller.addSelectedToScene();

    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Scaffold(
          body: SizedBox(
            width: 340,
            height: 2000,
            child: MotionLibraryPanel(
              controller: controller,
              outputDirectory: support.path,
              onInsertClip: (_) async => true,
              onNotice: (_) {},
              onOpenCodeMotion: () {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();

    final handle = find.byKey(const ValueKey('motion-node-title'));
    expect(handle, findsOneWidget);
    final before = tester.getTopLeft(handle);

    await tester.drag(handle, const Offset(40, 20));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));

    expect(gateway.edits.last['op'], 'move_many');
    expect(controller.selectedNodeId, 'title');
    expect(controller.sceneNodes.single.x, greaterThan(100));
    expect(controller.sceneNodes.single.y, greaterThan(200));
    expect(tester.getTopLeft(handle).dx, greaterThan(before.dx));

    // Tapping the canvas background clears the selection.
    await tester.tap(find.byKey(const ValueKey('motion-scene-surface')));
    await tester.pump();
    expect(controller.selectedNodeId, isNull);
  });

  testWidgets('the inline inspector binds to the selected object', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(900, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    late MotionLibraryController controller;
    late _FakeMotionGateway gateway;
    late Directory support;
    await tester.runAsync(() async {
      (controller, gateway, support) = await buildController();
    });
    await controller.select(controller.entries.first);
    await controller.addSelectedToScene();

    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Scaffold(
          body: SizedBox(
            width: 340,
            height: 2000,
            child: MotionLibraryPanel(
              controller: controller,
              outputDirectory: support.path,
              onInsertClip: (_) async => true,
              onNotice: (_) {},
              onOpenCodeMotion: () {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();

    expect(
      find.byKey(const ValueKey('motion-node-inspector')),
      findsNothing,
      reason: 'nothing is selected yet',
    );

    await tester.tap(find.byKey(const ValueKey('motion-node-title')));
    await tester.pump();
    expect(find.byKey(const ValueKey('motion-node-inspector')), findsOneWidget);
    expect(find.byKey(const ValueKey('motion-node-text')), findsOneWidget);

    await tester.enterText(
      find.byKey(const ValueKey('motion-node-text')),
      'Inline edit',
    );
    await tester.pump(const Duration(milliseconds: 600));
    expect(gateway.edits.last['op'], 'set_text');
    expect(controller.sceneNodes.single.text, 'Inline edit');
  });

  testWidgets('an imported drawing is listed and named as a drawing', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(900, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    late MotionLibraryController controller;
    late _FakeMotionGateway gateway;
    late Directory support;
    await tester.runAsync(() async {
      (controller, gateway, support) = await buildController();
    });
    // A scene like the one an imported SVG produces: a path node carrying
    // geometry, with no `size` and no text.
    gateway.scene
      ..remove('nodes')
      ..['nodes'] = [
        {
          'node_id': 'shape-0',
          'kind': 'path',
          'position': {'x': 0, 'y': 0},
          'fill': {'red': 32, 'green': 64, 'blue': 128, 'alpha': 255},
          'path': {
            'segments': [
              {'op': 'move_to', 'x': 10, 'y': 10},
              {'op': 'line_to', 'x': 110, 'y': 10},
              {'op': 'line_to', 'x': 110, 'y': 110},
              {'op': 'close'},
            ],
          },
        },
      ];
    await controller.importSceneFile('/tmp/logo.svg');

    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Scaffold(
          body: SizedBox(
            width: 340,
            height: 2000,
            child: MotionLibraryPanel(
              controller: controller,
              outputDirectory: support.path,
              onInsertClip: (_) async => true,
              onNotice: (_) {},
              onOpenCodeMotion: () {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();

    await tester.tap(find.byKey(const ValueKey('motion-node-shape-0')));
    await tester.pump();

    // The kind the engine reports is `path`, and the editor names it in words a
    // person reads rather than falling through to "Object".
    expect(find.text('Drawing'), findsOneWidget);
    expect(find.text('Object'), findsNothing);
    // A path carries an outline, so the control is offered. Without the engine's
    // own strokeable rule this whole row is absent for a drawing.
    expect(
      find.byKey(const ValueKey('motion-node-outline-none')),
      findsOneWidget,
    );
  });

  testWidgets('the expanded editor retitles, recolours, resizes and deletes', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(1200, 900);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    late MotionLibraryController controller;
    late _FakeMotionGateway gateway;
    late Directory support;
    await tester.runAsync(() async {
      (controller, gateway, support) = await buildController();
    });
    await controller.select(controller.entries.first);
    await controller.addSelectedToScene();

    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Scaffold(
          body: SizedBox(
            width: 1200,
            height: 900,
            child: MotionLibraryPanel(
              controller: controller,
              outputDirectory: support.path,
              onInsertClip: (_) async => true,
              onNotice: (_) {},
              onOpenCodeMotion: () {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();

    await tester.tap(find.byKey(const ValueKey('motion-scene-expand')));
    await tester.pumpAndSettle();
    expect(find.text('Edit scene'), findsOneWidget);

    await tester.tap(find.byKey(const ValueKey('motion-editor-layer-title')));
    await tester.pump();
    expect(
      find.byKey(const ValueKey('motion-editor-node-inspector')),
      findsOneWidget,
    );

    await tester.enterText(
      find.byKey(const ValueKey('motion-editor-node-text')),
      'Edited title',
    );
    await tester.pump(const Duration(milliseconds: 600));
    expect(gateway.edits.last['op'], 'set_text');
    expect(controller.sceneNodes.single.text, 'Edited title');

    await tester.tap(
      find.byKey(const ValueKey('motion-editor-node-swatch-224-90-90')),
    );
    await tester.pump();
    expect(gateway.edits.last['op'], 'set_fill');
    expect(controller.sceneNodes.single.fillRed, 224);

    await tester.tap(find.byKey(const ValueKey('motion-editor-node-size-up')));
    await tester.pump();
    expect(gateway.edits.last['op'], 'set_font_size');
    expect(controller.sceneNodes.single.fontSize, greaterThan(72));

    await tester.tap(
      find.byKey(const ValueKey('motion-editor-node-nudge-right')),
    );
    await tester.pump();
    expect(gateway.edits.last['op'], 'move');
    expect(controller.sceneNodes.single.x, greaterThan(100));

    await tester.tap(find.byKey(const ValueKey('motion-editor-node-delete')));
    await tester.pump();
    expect(gateway.edits.last['op'], 'delete');
    expect(controller.sceneNodes, isEmpty);
  });

  testWidgets('the expanded editor adds text and an asset from the library', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(1200, 900);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    late MotionLibraryController controller;
    late _FakeMotionGateway gateway;
    late Directory support;
    await tester.runAsync(() async {
      (controller, gateway, support) = await buildController();
    });
    await controller.select(controller.entries.first);
    await controller.addSelectedToScene();
    final appendsBefore = gateway.appends;

    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Scaffold(
          body: SizedBox(
            width: 1200,
            height: 900,
            child: MotionLibraryPanel(
              controller: controller,
              outputDirectory: support.path,
              onInsertClip: (_) async => true,
              onNotice: (_) {},
              onOpenCodeMotion: () {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();

    await tester.tap(find.byKey(const ValueKey('motion-scene-expand')));
    await tester.pumpAndSettle();
    expect(find.text('Edit scene'), findsOneWidget);
    expect(find.byKey(const ValueKey('motion-node-title')), findsWidgets);

    await tester.tap(find.byKey(const ValueKey('motion-editor-add-text')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    expect(controller.sceneNodes, hasLength(2));
    expect(controller.selectedNodeId, 'text-1');

    await tester.tap(find.byKey(const ValueKey('motion-editor-add-asset')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('motion-add-asset-0')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    expect(gateway.appends, appendsBefore + 1);

    await tester.tap(find.byKey(const ValueKey('motion-editor-close')));
    await tester.pumpAndSettle();
    expect(find.text('Edit scene'), findsNothing);
  });

  test(
    'a selection moves, recolours and deletes as one undoable step',
    () async {
      final (controller, gateway, _) = await buildController();
      await gateway.scene['nodes']
          as List; // keep the analyzer quiet about the field
      gateway.seedRectangle();
      await controller.select(controller.entries.first);
      await controller.addSelectedToScene();
      expect(controller.sceneNodes, hasLength(2));

      controller.selectAllNodes();
      expect(controller.selectionCount, 2);
      expect(
        controller.selectedNodeId,
        isNull,
        reason: 'a multiple selection has no single node',
      );

      final title = controller.nodeById('title')!;
      await controller.moveNodes({
        for (final node in controller.selectedNodes)
          node.nodeId: (x: node.x + 40, y: node.y + 20),
      });
      expect(gateway.edits.last['op'], 'move_many');
      expect(controller.nodeById('title')!.x, closeTo(title.x + 40, 0.001));

      await controller.setSelectionColor(red: 63, green: 199, blue: 255);
      expect(gateway.edits.last['op'], 'set_fill_many');
      expect(controller.nodeById('title')!.fillRed, 63);
      expect(controller.nodeById('panel')!.fillRed, 63);

      // One gesture is one history step, not one per bridge call.
      controller.undoScene();
      expect(controller.nodeById('title')!.fillRed, isNot(63));
      expect(controller.nodeById('panel')!.fillRed, 30);
      expect(controller.canRedo, isTrue);

      controller.redoScene();
      expect(controller.nodeById('title')!.fillRed, 63);

      await controller.deleteSelectedNodes();
      expect(controller.sceneNodes, isEmpty);
      expect(controller.hasNodeSelection, isFalse);

      controller.undoScene();
      expect(controller.sceneNodes, hasLength(2));
    },
  );

  test(
    'resize, rotate and outline reach the bridge and are undoable',
    () async {
      final (controller, gateway, _) = await buildController();
      gateway.seedRectangle();
      await controller.select(controller.entries.first);
      await controller.addSelectedToScene();

      await controller.resizeNode(
        'panel',
        x: 900,
        y: 600,
        width: 640,
        height: 360,
      );
      expect(gateway.edits.last['op'], 'resize');
      expect(controller.nodeById('panel')!.width, 640);

      await controller.rotateNode('panel', 45);
      expect(gateway.edits.last['op'], 'rotate');
      expect(controller.nodeById('panel')!.rotationDegrees, 45);

      controller.selectNode('panel');
      await controller.setSelectionStroke(red: 224, green: 90, blue: 90);
      expect(gateway.edits.last['op'], 'set_stroke');
      expect(controller.nodeById('panel')!.hasStroke, isTrue);
      expect(controller.nodeById('panel')!.strokeRed, 224);

      await controller.clearSelectionStroke();
      expect(controller.nodeById('panel')!.hasStroke, isFalse);

      // Undo walks back through each of those edits.
      expect(controller.canUndo, isTrue);
      controller.undoScene();
      expect(controller.nodeById('panel')!.hasStroke, isTrue);
    },
  );

  test(
    'the library deletes and adds a multi-selection in one action',
    () async {
      final (controller, gateway, _) = await buildController();
      expect(controller.entries, hasLength(3));

      controller.toggleAssetSelection(controller.entries.first.assetId);
      controller.toggleAssetSelection(controller.entries[1].assetId);
      expect(controller.selectedAssetIds, hasLength(2));

      await controller.deleteSelectedAssets();
      expect(gateway.removes, 2);
      expect(controller.selectedAssetIds, isEmpty);
      expect(controller.notice, contains('2 assets'));

      controller.toggleAssetSelection(controller.entries.first.assetId);
      controller.toggleAssetSelection(controller.entries[1].assetId);
      await controller.addSelectedAssetsToScene();
      expect(gateway.appends, 2);
      expect(controller.hasDraft, isTrue);
    },
  );

  testWidgets('the expanded editor fits a phone at 200 % text', (tester) async {
    // The dialog puts the canvas and a FIXED 260 px properties column side by
    // side, and its action row was a `Row` with a `Spacer`. Measured 2026-12-07 in
    // the real dialog at a 320 px window with a 200 % text setting: `A RenderFlex
    // overflowed by 16 pixels on the right.` from the outer row — the properties
    // panel drawn past the dialog's own edge — and `… by 576 pixels` from the
    // action row inside it. Neither could be scrolled to, so a person editing a
    // scene on a phone could not reach the properties at all.
    tester.view.physicalSize = const Size(320, 640);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    late MotionLibraryController controller;
    late Directory support;
    await tester.runAsync(() async {
      (controller, _, support) = await buildController();
    });
    await controller.select(controller.entries.first);
    await controller.addSelectedToScene();
    final overflows = <String>[];
    final previous = FlutterError.onError;
    FlutterError.onError = (details) {
      final text = details.toString();
      final match = RegExp(r'overflowed by ([0-9.]+) pixels[^.]*')
          .firstMatch(text);
      if (match == null) return;
      final creator = text
          .split('\n')
          .firstWhere(
            (line) => line.contains('file:///home/huou07/Projects/OR/apps'),
            orElse: () => '',
          )
          .trim();
      overflows.add('${match.group(0)} @ $creator');
    };
    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Scaffold(
          body: SizedBox(
            width: 320,
            height: 640,
            child: MotionLibraryPanel(
              controller: controller,
              outputDirectory: support.path,
              onInsertClip: (_) async => true,
              onNotice: (_) {},
              onOpenCodeMotion: () {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    await tester.tap(find.byKey(const ValueKey('motion-scene-expand')));
    await tester.pumpAndSettle();
    FlutterError.onError = previous;
    tester.takeException();

    expect(overflows, isEmpty);
    expect(find.text('Edit scene'), findsOneWidget);
    for (final key in const [
      'motion-editor-add-text',
      'motion-editor-add-asset',
      'motion-editor-select-all',
      'motion-editor-close',
    ]) {
      expect(
        find.byKey(ValueKey(key), skipOffstage: false),
        findsOneWidget,
        reason: '$key must survive a phone at 200 % text',
      );
    }
  });

  testWidgets('the library bar appears for a ticked or select-all row', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(900, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    late MotionLibraryController controller;
    late Directory support;
    await tester.runAsync(() async {
      (controller, _, support) = await buildController();
    });

    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Scaffold(
          body: SizedBox(
            width: 340,
            height: 2000,
            child: MotionLibraryPanel(
              controller: controller,
              outputDirectory: support.path,
              onInsertClip: (_) async => true,
              onNotice: (_) {},
              onOpenCodeMotion: () {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    expect(find.byKey(const ValueKey('motion-library-bulk')), findsNothing);

    await tester.tap(find.byKey(const ValueKey('motion-library-select-all')));
    await tester.pump();
    expect(find.byKey(const ValueKey('motion-library-bulk')), findsOneWidget);
    expect(controller.selectedAssetIds, hasLength(3));

    await tester.tap(find.byKey(const ValueKey('motion-library-bulk-clear')));
    await tester.pump();
    expect(find.byKey(const ValueKey('motion-library-bulk')), findsNothing);
  });

  testWidgets('a marquee selects several objects and drags them together', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(900, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    late MotionLibraryController controller;
    late _FakeMotionGateway gateway;
    late Directory support;
    await tester.runAsync(() async {
      (controller, gateway, support) = await buildController();
    });
    gateway.seedRectangle();
    await controller.select(controller.entries.first);
    await controller.addSelectedToScene();

    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Scaffold(
          body: SizedBox(
            width: 340,
            height: 2000,
            child: MotionLibraryPanel(
              controller: controller,
              outputDirectory: support.path,
              onInsertClip: (_) async => true,
              onNotice: (_) {},
              onOpenCodeMotion: () {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();

    final surface = find.byKey(const ValueKey('motion-scene-surface'));
    await tester.dragFrom(
      tester.getTopLeft(surface) + const Offset(4, 4),
      const Offset(260, 140),
    );
    await tester.pump();
    expect(controller.selectionCount, 2, reason: 'the marquee covers both');

    final before = controller.nodeById('title')!.x;
    await tester.drag(
      find.byKey(const ValueKey('motion-node-title')),
      const Offset(24, 12),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));

    expect(gateway.edits.last['op'], 'move_many');
    expect(
      (gateway.edits.last['nodes'] as List),
      hasLength(2),
      reason: 'one gesture moves the whole selection',
    );
    expect(controller.nodeById('title')!.x, greaterThan(before));
    expect(controller.nodeById('panel')!.x, greaterThan(900));
  });

  testWidgets('corner grips resize and the rotate grip turns a shape', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(900, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    late MotionLibraryController controller;
    late _FakeMotionGateway gateway;
    late Directory support;
    await tester.runAsync(() async {
      (controller, gateway, support) = await buildController();
    });
    gateway.seedRectangle();
    await controller.select(controller.entries.first);
    await controller.addSelectedToScene();

    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Scaffold(
          body: SizedBox(
            width: 340,
            height: 2000,
            child: MotionLibraryPanel(
              controller: controller,
              outputDirectory: support.path,
              onInsertClip: (_) async => true,
              onNotice: (_) {},
              onOpenCodeMotion: () {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();

    await tester.tap(find.byKey(const ValueKey('motion-node-panel')));
    await tester.pump();
    final resized = controller.nodeById('panel')!;
    expect(resized.width, 400);

    await tester.drag(
      find.byKey(const ValueKey('motion-resize-panel-0')),
      const Offset(20, 10),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));

    expect(gateway.edits.last['op'], 'resize');
    expect(controller.nodeById('panel')!.width, greaterThan(400));
    expect(controller.nodeById('panel')!.height, greaterThan(200));

    await tester.drag(
      find.byKey(const ValueKey('motion-rotate-panel')),
      const Offset(18, 18),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));

    expect(gateway.edits.last['op'], 'rotate');
    expect(controller.nodeById('panel')!.rotationDegrees, isNot(0));
  });

  testWidgets('the outline control adds and clears a stroke', (tester) async {
    tester.view.physicalSize = const Size(1200, 900);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    late MotionLibraryController controller;
    late _FakeMotionGateway gateway;
    late Directory support;
    await tester.runAsync(() async {
      (controller, gateway, support) = await buildController();
    });
    gateway.seedRectangle();
    await controller.select(controller.entries.first);
    await controller.addSelectedToScene();

    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Scaffold(
          body: SizedBox(
            width: 1200,
            height: 900,
            child: MotionLibraryPanel(
              controller: controller,
              outputDirectory: support.path,
              onInsertClip: (_) async => true,
              onNotice: (_) {},
              onOpenCodeMotion: () {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();

    await tester.tap(find.byKey(const ValueKey('motion-scene-expand')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('motion-editor-layer-panel')));
    await tester.pump();

    await tester.tap(
      find.byKey(const ValueKey('motion-editor-node-outline-224-90-90')),
    );
    await tester.pump();
    expect(gateway.edits.last['op'], 'set_stroke');
    expect(controller.nodeById('panel')!.hasStroke, isTrue);

    await tester.tap(
      find.byKey(const ValueKey('motion-editor-node-outline-none')),
    );
    await tester.pump();
    expect(controller.nodeById('panel')!.hasStroke, isFalse);
  });

  testWidgets('the panel undo and redo buttons walk the draft history', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(900, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    late MotionLibraryController controller;
    late _FakeMotionGateway gateway;
    late Directory support;
    await tester.runAsync(() async {
      (controller, gateway, support) = await buildController();
    });
    gateway.seedRectangle();
    await controller.select(controller.entries.first);
    await controller.addSelectedToScene();

    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Scaffold(
          body: SizedBox(
            width: 340,
            height: 2000,
            child: MotionLibraryPanel(
              controller: controller,
              outputDirectory: support.path,
              onInsertClip: (_) async => true,
              onNotice: (_) {},
              onOpenCodeMotion: () {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();

    await tester.tap(find.byKey(const ValueKey('motion-node-panel')));
    await tester.pump();
    final before = controller.nodeById('panel')!.x;
    await tester.drag(
      find.byKey(const ValueKey('motion-node-panel')),
      const Offset(30, 0),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    expect(controller.nodeById('panel')!.x, greaterThan(before));

    await tester.tap(find.byKey(const ValueKey('motion-undo')));
    await tester.pump();
    expect(controller.nodeById('panel')!.x, closeTo(before, 0.001));

    await tester.tap(find.byKey(const ValueKey('motion-redo')));
    await tester.pump();
    expect(controller.nodeById('panel')!.x, greaterThan(before));
  });

  testWidgets('a rendered clip stays visible and can be rendered again', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(900, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final log = MotionInsertLog();
    late MotionLibraryController controller;
    late _FakeMotionGateway gateway;
    late Directory supportDir;
    await tester.runAsync(() async {
      supportDir = await Directory.systemTemp.createTemp('or-motion-row-');
      gateway = _FakeMotionGateway();
      controller = MotionLibraryController(
        gateway: gateway,
        supportDirectory: () async => supportDir,
        insertLog: log,
      );
      await controller.initialize();
    });
    addTearDown(() async {
      controller.dispose();
      await supportDir.delete(recursive: true);
    });
    await controller.select(controller.entries.first);
    await controller.addSelectedToScene();

    var inserted = 0;
    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Scaffold(
          body: SizedBox(
            width: 340,
            height: 2000,
            child: MotionLibraryPanel(
              controller: controller,
              outputDirectory: supportDir.path,
              onInsertClip: (_) async {
                inserted += 1;
                return true;
              },
              onNotice: (_) {},
              onOpenCodeMotion: () {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    expect(
      find.byKey(const ValueKey('motion-scene-on-timeline')),
      findsNothing,
    );

    await tester.tap(find.byKey(const ValueKey('motion-insert-draft')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 800));
    expect(inserted, 1);
    expect(
      find.byKey(const ValueKey('motion-scene-on-timeline')),
      findsOneWidget,
    );
    expect(
      find.textContaining(
        'On timeline \u00b7 1920\u00d71080 \u00b7 150 frames',
      ),
      findsOneWidget,
    );

    final firstOutput = log.last!.outputPath;
    await tester.tap(find.byKey(const ValueKey('motion-scene-rerender')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 800));
    expect(inserted, 2);
    expect(log.last!.outputPath, isNot(firstOutput));
    expect(log.last!.frameCount, 150);
  });
  testWidgets('a refused render says why in words, not in a wire code', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(900, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    late MotionLibraryController controller;
    late _FakeMotionGateway gateway;
    late Directory supportDir;
    final notices = <String>[];
    await tester.runAsync(() async {
      supportDir = await Directory.systemTemp.createTemp('or-motion-refused-');
      gateway = _FakeMotionGateway();
      controller = MotionLibraryController(
        gateway: gateway,
        supportDirectory: () async => supportDir,
      );
      await controller.initialize();
    });
    addTearDown(() async {
      controller.dispose();
      await supportDir.delete(recursive: true);
    });
    await controller.select(controller.entries.first);
    await controller.addSelectedToScene();
    // The bridge forwards the rasteriser's refusals as
    // `failure(error.code(), error.code().to_owned(), …)`, so the message IS the
    // code — exactly what a person used to read under the render button.
    gateway.materializeRefusal = MotionMaterializationView(
      succeeded: false,
      code: 'MOTION_INVALID_JSON',
      message: 'MOTION_INVALID_JSON',
      outputPath: '',
      sceneId: '',
      sceneName: '',
      width: 0,
      height: 0,
      frameRateNumerator: 0,
      frameRateDenominator: 0,
      frameCount: BigInt.zero,
      durationNumerator: 0,
      durationDenominator: 0,
      bytesWritten: BigInt.zero,
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Scaffold(
          body: SizedBox(
            width: 340,
            height: 2000,
            child: MotionLibraryPanel(
              controller: controller,
              outputDirectory: supportDir.path,
              onInsertClip: (_) async => true,
              onNotice: notices.add,
              onOpenCodeMotion: () {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    await tester.tap(find.byKey(const ValueKey('motion-insert-draft')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 800));
    final said = notices.join(' ');
    expect(
      said,
      contains('not JSON this build understands'),
      reason:
          'the panel says what happened, in the table the rest of the app uses',
    );
    expect(
      said,
      isNot(contains('MOTION_INVALID_JSON')),
      reason: 'a wire code is not a sentence',
    );
  });

  testWidgets(
    'the inspector edits scene typography without a bridge regeneration',
    (tester) async {
      late MotionLibraryController controller;
      late _FakeMotionGateway gateway;
      await tester.runAsync(() async {
        (controller, gateway, _) = await buildController();
        await controller.importSceneFile('/tmp/composition.ormotion.json');
      });
      controller.selectNode('title');
      await tester.pumpWidget(
        MaterialApp(
          theme: OrTheme.dark,
          home: Scaffold(
            body: SizedBox(
              width: 320,
              height: 1200,
              child: MotionSceneInspector(
                controller: controller,
                scope: 'probe',
              ),
            ),
          ),
        ),
      );
      await tester.pump();

      // A scene written before version 2 shows the automatic choices.
      final before = controller.nodeTypography('title');
      expect(before, isNotNull);
      expect(before!.font, isNull);
      expect(before.weight, isNull);

      await tester.tap(find.byKey(const ValueKey('probe-node-weight-bold')));
      await tester.pump();
      expect(gateway.edits.last['op'], 'set_font_weight');
      expect(gateway.edits.last['weight'], 'bold');
      expect(controller.nodeTypography('title')!.weight, 'bold');

      await tester.tap(find.byKey(const ValueKey('probe-node-align-end')));
      await tester.pump();
      expect(gateway.edits.last['op'], 'set_text_align');
      expect(controller.nodeTypography('title')!.align, 'end');

      await tester.tap(find.byKey(const ValueKey('probe-node-font-inter')));
      await tester.pump();
      expect(gateway.edits.last['op'], 'set_font_family');
      expect(controller.nodeTypography('title')!.font, 'inter');

      await tester.tap(find.byKey(const ValueKey('probe-node-line-height-up')));
      await tester.pump();
      expect(gateway.edits.last['op'], 'set_line_height');
      expect(
        controller.nodeTypography('title')!.lineHeight,
        closeTo(1.38, 0.001),
      );

      await tester.tap(find.byKey(const ValueKey('probe-node-tracking-up')));
      await tester.pump();
      expect(gateway.edits.last['op'], 'set_letter_spacing');
      expect(
        controller.nodeTypography('title')!.letterSpacing,
        closeTo(0.5, 0.001),
      );
    },
  );

  testWidgets('the inspector rounds a shape without a bridge regeneration', (
    tester,
  ) async {
    late MotionLibraryController controller;
    late _FakeMotionGateway gateway;
    await tester.runAsync(() async {
      (controller, gateway, _) = await buildController();
      // The fake gateway answers every import with its own scene, so the card is
      // added there; the import then seeds the draft exactly as a user's scene
      // file would.
      (gateway.scene['nodes'] as List).add({
        'node_id': 'card',
        'kind': 'rectangle',
        'position': {'x': 120, 'y': 160},
        'size': {'width': 520, 'height': 300},
        'fill': {'red': 32, 'green': 32, 'blue': 36, 'alpha': 255},
      });
      await controller.importSceneFile('/tmp/round-cards.ormotion.json');
    });
    controller.selectNode('card');
    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Scaffold(
          body: SizedBox(
            width: 320,
            height: 1200,
            child: MotionSceneInspector(
              controller: controller,
              scope: 'corner',
            ),
          ),
        ),
      ),
    );
    await tester.pump();

    expect(controller.nodeCornerRadius('card'), 0);
    expect(
      find.byKey(const ValueKey('corner-node-corner-radius-value')),
      findsOneWidget,
    );

    await tester.tap(
      find.byKey(const ValueKey('corner-node-corner-radius-up')),
    );
    await tester.pump();
    expect(gateway.edits.last['op'], 'set_corner_radius');
    expect(controller.nodeCornerRadius('card'), 4);

    await tester.tap(
      find.byKey(const ValueKey('corner-node-corner-radius-down')),
    );
    await tester.pump();
    expect(controller.nodeCornerRadius('card'), 0);
  });

  testWidgets('Enter in the scene-name field saves the scene', (tester) async {
    tester.view.physicalSize = const Size(900, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    late MotionLibraryController controller;
    late Directory support;
    await tester.runAsync(() async {
      (controller, _, support) = await buildController();
    });
    await controller.select(controller.entries.first);
    await controller.addSelectedToScene();
    final notices = <String>[];

    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Scaffold(
          body: SizedBox(
            width: 340,
            height: 2000,
            child: MotionLibraryPanel(
              controller: controller,
              outputDirectory: support.path,
              onInsertClip: (_) async => true,
              onNotice: notices.add,
              onOpenCodeMotion: () {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();

    await tester.ensureVisible(find.byKey(const ValueKey('motion-save-scene')));
    await tester.tap(find.byKey(const ValueKey('motion-save-scene')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('motion-scene-name')), findsOneWidget);

    await tester.enterText(
      find.byKey(const ValueKey('motion-scene-name')),
      'Entered name',
    );
    await tester.pump();
    // A TextField learns about Enter from the platform's text-input action
    // rather than from a key event in the tree; measured first, a
    // `sendKeyEvent(enter)` never reaches `onSubmitted`.
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();

    expect(
      find.byKey(const ValueKey('motion-scene-name')),
      findsNothing,
      reason: 'Enter in the name field has to close the dialog',
    );
    expect(
      notices.join(' '),
      contains('Saved Entered name'),
      reason: 'Enter has to save the scene the button would have saved',
    );
  });

  test('curve parsing and easing mirror the scene engine', () {
    final curves = MotionSceneCurves.parse(
      jsonEncode({
        'duration': {'numerator': 2000, 'denominator': 1000},
        'animations': [
          {
            'node_id': 'title',
            'property': 'opacity',
            'easing': 'linear',
            'easing_curve': [0.42, 0.0, 0.58, 1.0],
            'keyframes': [
              {
                'at': {'numerator': 0, 'denominator': 1000},
                'value': 0.0,
              },
              {
                'at': {'numerator': 2000, 'denominator': 1000},
                'value': 1.0,
                'easing_curve': <double>[0.2, 0.9, 0.4, 1.0],
              },
            ],
          },
        ],
        'camera': {
          'easing': 'ease_out',
          'keyframes': [
            {
              'at': {'numerator': 0, 'denominator': 1000},
              'zoom': 1.0,
            },
            {
              'at': {'numerator': 2000, 'denominator': 1000},
              'zoom': 2.0,
            },
          ],
        },
      }),
    );
    expect(curves.durationSeconds, 2);
    final track = curves.animations.single;
    expect(track.effectiveCurve(0), [0.42, 0.0, 0.58, 1.0]);
    expect(track.effectiveCurve(1), [0.2, 0.9, 0.4, 1.0]);
    expect(
      track.sampleAt(1),
      closeTo(motionEaseCurve([0.42, 0.0, 0.58, 1.0], 0.5), 1e-9),
    );
    final camera = curves.camera!;
    expect(camera.sampleChannel('zoom', 1), closeTo(1.75, 1e-9));
    final moved = motionCurveWithHandle(
      [0.42, 0.0, 0.58, 1.0],
      0,
      Offset(10, 20),
      const Size(100, 100),
    );
    expect(moved[0], closeTo(0.1, 1e-9));
    expect(moved[1], closeTo(1.4, 1e-9));
  });

  testWidgets(
    'the curve editor creates a track, adds a control point and shapes handles',
    (tester) async {
      tester.view.physicalSize = const Size(1000, 1800);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      late MotionLibraryController controller;
      late _FakeMotionGateway gateway;
      await tester.runAsync(() async {
        (controller, gateway, _) = await buildController();
        await controller.select(controller.entries.first);
        await controller.addSelectedToScene();
      });
      await tester.pumpWidget(
        MaterialApp(
          theme: OrTheme.dark,
          home: Scaffold(
            body: SingleChildScrollView(
              child: SizedBox(
                width: 640,
                child: MotionCurveEditor(controller: controller),
              ),
            ),
          ),
        ),
      );
      await tester.pump();

      await tester.tap(
        find.byKey(const ValueKey('motion-curve-add-animation')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('motion-curve-add-confirm')));
      await tester.pumpAndSettle();
      expect(
        gateway.edits.where((edit) => edit['op'] == 'set_animation'),
        isNotEmpty,
      );
      final created = gateway.edits.last;
      expect((created['keyframes'] as List).length, 2);

      // Drag in the graph: pressing between keys adds a control point and moving
      // it changes the value.
      final graph = find.byKey(const ValueKey('motion-curve-graph'));
      expect(graph, findsOneWidget);
      final graphBox = tester.getRect(graph);
      final gesture = await tester.startGesture(graphBox.center);
      await gesture.moveTo(graphBox.center + const Offset(0, -30));
      await gesture.up();
      await tester.pumpAndSettle();
      final afterPoint = gateway.edits.last;
      expect(afterPoint['op'], 'set_animation');
      final afterKeys = afterPoint['keyframes'] as List;
      expect(afterKeys.length, 3);
      final addedValue = ((afterKeys[1] as Map)['value'] as num).toDouble();
      expect(addedValue.abs(), lessThan(1));

      // A custom cubic curve is created and its handle drag changes the curve.
      await tester.tap(
        find.byKey(const ValueKey('motion-curve-easing-custom')),
      );
      await tester.pumpAndSettle();
      final withCurve = gateway.edits.last;
      expect(withCurve['op'], 'set_animation');
      final keyed = withCurve['keyframes'] as List;
      expect((keyed[1] as Map)['easing_curve'], motionDefaultEasingCurve);
      final handles = find.byKey(const ValueKey('motion-curve-handles'));
      expect(handles, findsOneWidget);
      final handleBox = tester.getRect(handles);
      final firstHandle = Offset(
        handleBox.left + motionDefaultEasingCurve[0] * handleBox.width,
        handleBox.top +
            (2 - motionDefaultEasingCurve[1]) / 3 * handleBox.height,
      );
      final drag = await tester.startGesture(firstHandle);
      await drag.moveBy(const Offset(-20, -12));
      await drag.up();
      await tester.pumpAndSettle();
      final curved = gateway.edits.last;
      expect(curved['op'], 'set_animation');
      expect(
        ((curved['keyframes'] as List)[1] as Map)['easing_curve'].first,
        isNot(closeTo(motionDefaultEasingCurve[0], 1e-6)),
      );

      // Choosing a named easing clears the custom curve from the UI and commit.
      await tester.tap(
        find.byKey(const ValueKey('motion-curve-easing-linear')),
      );
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('motion-curve-handles')), findsNothing);
      final named = gateway.edits.last;
      expect(named['op'], 'set_animation');
      final namedKey = (named['keyframes'] as List)[1] as Map;
      expect(namedKey['easing'], 'linear');
      expect(namedKey.containsKey('easing_curve'), isFalse);

      // The preview scrub renders a frame at the chosen instant.
      controller.setScenePreviewTime(2);
      await tester.pump(const Duration(milliseconds: 150));
      await tester.pump();
      expect(gateway.previewTimes, contains(2000));
    },
  );
}
