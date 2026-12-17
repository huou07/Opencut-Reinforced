import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/screens/three_d_model.dart';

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
}
