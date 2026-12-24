import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/screens/three_d_model.dart';
import 'package:or_app/screens/three_d_viewport.dart';

void main() {
  test('a generated scene is a valid glTF 2.0 document with its buffer', () {
    final text = buildThreeJsSceneGltf(
      shape: 'cube',
      colorRgb: 0x3B82F6,
      motion: 'spin',
    );
    final doc = jsonDecode(text) as Map<String, dynamic>;
    expect((doc['asset'] as Map)['version'], '2.0');
    expect((doc['meshes'] as List).length, 1);
    final buffer = (doc['buffers'] as List).single as Map;
    final uri = buffer['uri'] as String;
    expect(uri.startsWith('data:application/octet-stream;base64,'), isTrue);
    final bytes = base64Decode(uri.substring(uri.indexOf(',') + 1));
    expect(bytes.length, buffer['byteLength']);
    final accessors = doc['accessors'] as List;
    final position = accessors[0] as Map;
    expect(position['componentType'], 5126);
    expect(position['type'], 'VEC3');
    expect((position['min'] as List).length, 3);
    final animations = doc['animations'] as List;
    expect(animations.length, 1);
    final channel =
        ((animations.single as Map)['channels'] as List).single as Map;
    expect(((channel['target'] as Map)['path']), 'rotation');
    final views = doc['bufferViews'] as List;
    for (final view in views) {
      expect(
        (view as Map)['byteOffset'] % 4,
        0,
        reason: 'glTF views are 4-aligned',
      );
    }
  });

  test('motion picks the channel and turntable carries no clip', () {
    Map<String, dynamic> doc(String motion) => jsonDecode(
      buildThreeJsSceneGltf(
        shape: 'sphere',
        colorRgb: 0xFF8800,
        motion: motion,
      ),
    ) as Map<String, dynamic>;

    expect((doc('turntable')['animations'] as List), isEmpty);
    final pulseChannel =
        (((doc('pulse')['animations'] as List).single as Map)['channels']
                    as List)
                .single
            as Map;
    expect((pulseChannel['target'] as Map)['path'], 'scale');
    final waveChannel =
        (((doc('wave')['animations'] as List).single as Map)['channels']
                    as List)
                .single
            as Map;
    expect((waveChannel['target'] as Map)['path'], 'translation');
  });

  Map<String, dynamic> sceneWithKind(String kind) => {
    'format': 'or.scene3d/1',
    'name': 'Kinds',
    'width': 640,
    'height': 360,
    'fps': 30,
    'duration_ms': 4000,
    'camera': {
      'fov_degrees': 40.0,
      'near': 0.1,
      'far': 500.0,
      'keyframes': [
        {
          'at_ms': 0,
          'position': [0.0, 2.0, 6.0],
          'target': [0.0, 0.0, 0.0],
        },
      ],
    },
    'environment': {
      'sky_top': [0.0, 0.0, 0.0],
      'sky_horizon': [0.0, 0.0, 0.0],
      'ground_color': [0.0, 0.0, 0.0],
      'sun_direction': [0.0, 1.0, 0.0],
      'sun_color': [1.0, 1.0, 1.0],
      'sun_intensity': 1.0,
      'ambient_intensity': 0.5,
      'fog_color': [0.0, 0.0, 0.0],
      'fog_density': 0.0,
      'exposure': 1.0,
    },
    'objects': [
      {
        'id': 'object',
        'kind': kind,
        'transform': {
          'position': [0.0, 0.0, 0.0],
          'rotation': [0.0, 0.0, 0.0],
          'scale': [1.0, 1.0, 1.0],
        },
      },
    ],
  };

  test('the add-object kinds match the native scene schema', () {
    expect(supportedThreeDObjectKinds, contains('car'));
    expect(supportedThreeDObjectKinds, contains('building'));
    expect(supportedThreeDObjectKinds, isNot(contains('torus')));
    expect(supportedThreeDObjectKinds, isNot(contains('capsule')));
    for (final kind in supportedThreeDObjectKinds) {
      final issues = validateThreeDSceneDocument(sceneWithKind(kind));
      expect(
        issues.where((issue) => issue.code == 'INVALID_OBJECT'),
        isEmpty,
        reason: kind,
      );
    }
    final invalid = validateThreeDSceneDocument(sceneWithKind('torus'));
    expect(
      invalid.where((issue) => issue.code == 'INVALID_OBJECT'),
      isNotEmpty,
    );
  });

  test('each shape produces non-empty geometry with enough indices', () {
    for (final shape in const ['cube', 'sphere', 'torus']) {
      final doc = jsonDecode(
        buildThreeJsSceneGltf(
          shape: shape,
          colorRgb: 0xFFFFFF,
          motion: 'turntable',
        ),
      ) as Map<String, dynamic>;
      final accessors = doc['accessors'] as List;
      final positions = accessors[0] as Map;
      final indices = accessors[2] as Map;
      expect(positions['count'], greaterThan(8), reason: shape);
      expect((indices['count'] as int) % 3, 0, reason: shape);
    }
  });

  test('object transform and camera travel into the generated glTF', () {
    final doc = jsonDecode(
      buildThreeJsSceneGltf(
        shape: 'cube',
        colorRgb: 0x3B82F6,
        motion: 'pulse',
        transform: const ThreeDTransform(
          x: 1,
          y: 2,
          z: -1,
          rotationY: 90,
          scale: 1.5,
        ),
        camera: const ThreeDCamera(
          azimuth: 12,
          elevation: -18,
          distance: 6.5,
          fov: 48,
          targetX: 1,
          targetY: 0.5,
          targetZ: -1,
        ),
      ),
    ) as Map<String, dynamic>;
    final node = (doc['nodes'] as List).single as Map;
    expect(node['translation'], [1, 2, -1]);
    expect(node['scale'], [1.5, 1.5, 1.5]);
    final rotation = node['rotation'] as List;
    expect(rotation.length, 4);
    expect((rotation[1] as num).abs(), closeTo(0.7071, 0.001));
    expect((rotation[3] as num).abs(), closeTo(0.7071, 0.001));
    final extra = (doc['extras'] as Map)['orCamera'] as Map;
    expect(extra['azimuth_degrees'], 12);
    expect(extra['elevation_degrees'], -18);
    expect(extra['distance'], 6.5);
    expect(extra['fov_degrees'], 48);
    expect(extra['target'], [1, 0.5, -1]);
    final accessors = doc['accessors'] as List;
    final animationAccessor = accessors[4] as Map;
    final buffer = (doc['buffers'] as List).single as Map;
    final uri = buffer['uri'] as String;
    final bytes = base64Decode(uri.substring(uri.indexOf(',') + 1));
    final view =
        (doc['bufferViews'] as List)[animationAccessor['bufferView'] as int]
            as Map;
    final start = view['byteOffset'] as int;
    final first = ByteData.sublistView(bytes, start, start + 12);
    expect(first.getFloat32(0, Endian.little), closeTo(1.5, 0.001));
  });

  testWidgets('the viewport orbits from the background and moves the object', (
    tester,
  ) async {
    var transform = ThreeDTransform.identity;
    var camera = ThreeDCamera.initial;
    var selection = ThreeDSelection.object;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: StatefulBuilder(
            builder: (context, setState) => SizedBox(
              width: 400,
              child: ThreeDViewport(
                shape: 'cube',
                colorRgb: 0x3B82F6,
                transform: transform,
                camera: camera,
                selection: selection,
                onSelect: (value) => setState(() => selection = value),
                onTransformChanged: (value) =>
                    setState(() => transform = value),
                onCameraChanged: (value) => setState(() => camera = value),
              ),
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    final viewport = find.byKey(const ValueKey('three-d-viewport'));
    expect(viewport, findsOneWidget);
    final origin = tester.getTopLeft(viewport);
    final size = tester.getSize(viewport);

    // A drag from the empty corner orbits the camera, not the object.
    await tester.dragFrom(origin + const Offset(6, 6), const Offset(40, 0));
    await tester.pump();
    expect(camera.azimuth, isNot(ThreeDCamera.initial.azimuth));
    expect(transform.x, 0);

    // A drag at the object's centre moves the object in the camera plane.
    await tester.dragFrom(
      origin + Offset(size.width / 2, size.height / 2),
      const Offset(30, 0),
    );
    await tester.pump();
    expect(
      transform.x.abs() + transform.y.abs() + transform.z.abs(),
      greaterThan(0.01),
    );
    // A 30 px drag stays proportional to the viewport; mixing global and local
    // focal points used to throw the object several units off screen.
    expect(
      transform.x.abs() + transform.y.abs() + transform.z.abs(),
      lessThan(1.0),
    );
  });
}
