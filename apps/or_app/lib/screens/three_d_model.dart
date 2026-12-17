import 'dart:convert';
import 'dart:math' as math;
import 'dart:typed_data';

/// A 3D scene defined by a person in the editor and written as a real glTF 2.0
/// file for the Three.js companion to draw.
///
/// OR owns no 3D runtime: the generated file is the source, the pinned Three.js
/// sidecar renders it, and the result becomes an ordinary media clip. This
/// function is the "create a scene" half of that workflow — shape, colour and one
/// animation are enough for a starter shot, and the file stays editable in Blender
/// or any glTF tool afterwards.
String buildThreeJsSceneGltf({
  required String shape,
  required int colorRgb,
  required String motion,
}) {
  final mesh = _mesh(shape);
  final buffer = _BufferBuilder();
  final positions = buffer.addFloats(mesh.positions);
  final normals = buffer.addFloats(mesh.normals);
  final indices = buffer.addIndices(mesh.indices);

  final color = _linearColor(colorRgb);
  final animations = <Map<String, Object?>>[];
  final accessors = <Map<String, Object?>>[
    {
      'bufferView': positions,
      'componentType': 5126,
      'count': mesh.positions.length ~/ 3,
      'type': 'VEC3',
      'min': _minTriples(mesh.positions),
      'max': _maxTriples(mesh.positions),
    },
    {
      'bufferView': normals,
      'componentType': 5126,
      'count': mesh.normals.length ~/ 3,
      'type': 'VEC3',
    },
    {
      'bufferView': indices,
      'componentType': 5123,
      'count': mesh.indices.length,
      'type': 'SCALAR',
    },
  ];
  if (motion != 'turntable') {
    final times = <double>[0, 0.75, 1.5, 2.25, 3];
    final timeView = buffer.addFloats(times);
    final timeAccessor = accessors.length;
    accessors.add({
      'bufferView': timeView,
      'componentType': 5126,
      'count': times.length,
      'type': 'SCALAR',
      'min': [0],
      'max': [3],
    });
    late final List<double> values;
    late final String path;
    late final String type;
    switch (motion) {
      case 'spin':
        path = 'rotation';
        type = 'VEC4';
        final angles = [0.0, 90.0, 180.0, 270.0, 360.0];
        values = [
          for (final degrees in angles) ...[
            0,
            math.sin(degrees * math.pi / 360),
            0,
            math.cos(degrees * math.pi / 360),
          ],
        ];
      case 'pulse':
        path = 'scale';
        type = 'VEC3';
        values = [
          1,
          1,
          1,
          1.25,
          1.25,
          1.25,
          1,
          1,
          1,
          1.25,
          1.25,
          1.25,
          1,
          1,
          1,
        ];
      default:
        path = 'translation';
        type = 'VEC3';
        values = [
          -0.35,
          0,
          0,
          0.35,
          0,
          0,
          -0.35,
          0,
          0,
          0.35,
          0,
          0,
          -0.35,
          0,
          0,
        ];
    }
    final valueView = buffer.addFloats(values);
    final valueAccessor = accessors.length;
    accessors.add({
      'bufferView': valueView,
      'componentType': 5126,
      'count': times.length,
      'type': type,
    });
    animations.add({
      'name': 'Scene Animation',
      'samplers': [
        {
          'input': timeAccessor,
          'output': valueAccessor,
          'interpolation': 'LINEAR',
        },
      ],
      'channels': [
        {
          'sampler': 0,
          'target': {'node': 0, 'path': path},
        },
      ],
    });
  }
  final bytes = buffer.finish();
  final gltf = <String, Object?>{
    'asset': {'version': '2.0', 'generator': 'Opencut Reinforced'},
    'scene': 0,
    'scenes': [
      {
        'nodes': [0],
      },
    ],
    'nodes': [
      {'mesh': 0, 'name': 'OR Scene'},
    ],
    'meshes': [
      {
        'name': 'OR Shape',
        'primitives': [
          {
            'attributes': {'POSITION': 0, 'NORMAL': 1},
            'indices': 2,
            'material': 0,
          },
        ],
      },
    ],
    'materials': [
      {
        'name': 'OR Material',
        'pbrMetallicRoughness': {
          'baseColorFactor': [color[0], color[1], color[2], 1],
          'metallicFactor': 0.25,
          'roughnessFactor': 0.4,
        },
      },
    ],
    'animations': animations,
    'buffers': [
      {
        'byteLength': bytes.length,
        'uri': 'data:application/octet-stream;base64,${base64Encode(bytes)}',
      },
    ],
    'bufferViews': buffer.views,
    'accessors': accessors,
  };
  return const JsonEncoder.withIndent('  ').convert(gltf);
}

List<double> _linearColor(int rgb) {
  double channel(int shift) {
    final srgb = ((rgb >> shift) & 0xff) / 255.0;
    return math.pow(srgb, 2.2).toDouble();
  }

  return [channel(16), channel(8), channel(0)];
}

List<double> _minTriples(List<double> values) {
  final min = [double.infinity, double.infinity, double.infinity];
  for (var i = 0; i < values.length; i += 3) {
    for (var axis = 0; axis < 3; axis++) {
      if (values[i + axis] < min[axis]) min[axis] = values[i + axis];
    }
  }
  return min;
}

List<double> _maxTriples(List<double> values) {
  final max = [
    double.negativeInfinity,
    double.negativeInfinity,
    double.negativeInfinity,
  ];
  for (var i = 0; i < values.length; i += 3) {
    for (var axis = 0; axis < 3; axis++) {
      if (values[i + axis] > max[axis]) max[axis] = values[i + axis];
    }
  }
  return max;
}

class _MeshData {
  _MeshData(this.positions, this.normals, this.indices);

  final List<double> positions;
  final List<double> normals;
  final List<int> indices;
}

_MeshData _mesh(String shape) => switch (shape) {
  'sphere' => _sphere(),
  'torus' => _torus(),
  _ => _cube(),
};

_MeshData _cube() {
  final positions = <double>[];
  final normals = <double>[];
  final indices = <int>[];
  void face(List<double> normal, List<List<double>> corners) {
    final base = positions.length ~/ 3;
    for (final corner in corners) {
      positions.addAll(corner);
      normals.addAll(normal);
    }
    indices.addAll([base, base + 1, base + 2, base, base + 2, base + 3]);
  }

  face(
    [0.0, 0.0, 1.0],
    [
      [-1, -1, 1],
      [1, -1, 1],
      [1, 1, 1],
      [-1, 1, 1],
    ],
  );
  face(
    [0.0, 0.0, -1.0],
    [
      [1, -1, -1],
      [-1, -1, -1],
      [-1, 1, -1],
      [1, 1, -1],
    ],
  );
  face(
    [1.0, 0.0, 0.0],
    [
      [1, -1, 1],
      [1, -1, -1],
      [1, 1, -1],
      [1, 1, 1],
    ],
  );
  face(
    [-1.0, 0.0, 0.0],
    [
      [-1, -1, -1],
      [-1, -1, 1],
      [-1, 1, 1],
      [-1, 1, -1],
    ],
  );
  face(
    [0.0, 1.0, 0.0],
    [
      [-1, 1, 1],
      [1, 1, 1],
      [1, 1, -1],
      [-1, 1, -1],
    ],
  );
  face(
    [0.0, -1.0, 0.0],
    [
      [-1, -1, -1],
      [1, -1, -1],
      [1, -1, 1],
      [-1, -1, 1],
    ],
  );
  return _MeshData(positions, normals, indices);
}

_MeshData _sphere() {
  const rings = 14;
  const sectors = 24;
  final positions = <double>[];
  final normals = <double>[];
  final indices = <int>[];
  for (var ring = 0; ring <= rings; ring++) {
    final v = ring / rings;
    final phi = v * math.pi;
    for (var sector = 0; sector <= sectors; sector++) {
      final u = sector / sectors;
      final theta = u * math.pi * 2;
      final x = math.sin(phi) * math.cos(theta);
      final y = math.cos(phi);
      final z = math.sin(phi) * math.sin(theta);
      positions.addAll([x, y, z]);
      normals.addAll([x, y, z]);
    }
  }
  final stride = sectors + 1;
  for (var ring = 0; ring < rings; ring++) {
    for (var sector = 0; sector < sectors; sector++) {
      final a = ring * stride + sector;
      final b = a + stride;
      indices.addAll([a, b, a + 1, b, b + 1, a + 1]);
    }
  }
  return _MeshData(positions, normals, indices);
}

_MeshData _torus() {
  const major = 32;
  const minor = 16;
  const bigRadius = 0.85;
  const smallRadius = 0.34;
  final positions = <double>[];
  final normals = <double>[];
  final indices = <int>[];
  for (var i = 0; i <= major; i++) {
    final u = i / major * math.pi * 2;
    final cu = math.cos(u);
    final su = math.sin(u);
    for (var j = 0; j <= minor; j++) {
      final v = j / minor * math.pi * 2;
      final cv = math.cos(v);
      final sv = math.sin(v);
      final radius = bigRadius + smallRadius * cv;
      positions.addAll([radius * cu, smallRadius * sv, radius * su]);
      normals.addAll([cv * cu, sv, cv * su]);
    }
  }
  final stride = minor + 1;
  for (var i = 0; i < major; i++) {
    for (var j = 0; j < minor; j++) {
      final a = i * stride + j;
      final b = a + stride;
      indices.addAll([a, b, a + 1, b, b + 1, a + 1]);
    }
  }
  return _MeshData(positions, normals, indices);
}

class _BufferBuilder {
  final BytesBuilder _bytes = BytesBuilder();
  final List<Map<String, Object?>> views = [];
  int _offset = 0;

  void _pad() {
    while (_offset % 4 != 0) {
      _bytes.addByte(0);
      _offset++;
    }
  }

  int addFloats(List<double> values) {
    _pad();
    final viewIndex = views.length;
    final start = _offset;
    final data = Float32List.fromList(values);
    final raw = data.buffer.asUint8List(data.offsetInBytes, data.lengthInBytes);
    _bytes.add(raw);
    _offset += raw.length;
    views.add({'buffer': 0, 'byteOffset': start, 'byteLength': raw.length});
    return viewIndex;
  }

  int addIndices(List<int> values) {
    _pad();
    final viewIndex = views.length;
    final start = _offset;
    final data = Uint16List.fromList(values);
    final raw = data.buffer.asUint8List(data.offsetInBytes, data.lengthInBytes);
    _bytes.add(raw);
    _offset += raw.length;
    views.add({
      'buffer': 0,
      'byteOffset': start,
      'byteLength': raw.length,
      'target': 34963,
    });
    return viewIndex;
  }

  Uint8List finish() {
    _pad();
    final bytes = _bytes.toBytes();
    // Mark position/normal views as ARRAY_BUFFER targets for better loader
    // behaviour; keeping them unmarked is also legal, so this stays internal.
    return bytes;
  }
}
