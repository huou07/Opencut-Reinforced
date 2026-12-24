import 'dart:convert';
import 'dart:math' as math;
import 'dart:typed_data';

/// A node transform for the one generated scene. Angles are in degrees.
class ThreeDTransform {
  const ThreeDTransform({
    this.x = 0,
    this.y = 0,
    this.z = 0,
    this.rotationX = 0,
    this.rotationY = 0,
    this.rotationZ = 0,
    this.scale = 1,
  });

  final double x;
  final double y;
  final double z;
  final double rotationX;
  final double rotationY;
  final double rotationZ;
  final double scale;

  static const identity = ThreeDTransform();

  bool get isIdentity =>
      x == 0 &&
      y == 0 &&
      z == 0 &&
      rotationX == 0 &&
      rotationY == 0 &&
      rotationZ == 0 &&
      scale == 1;

  ThreeDTransform copyWith({
    double? x,
    double? y,
    double? z,
    double? rotationX,
    double? rotationY,
    double? rotationZ,
    double? scale,
  }) => ThreeDTransform(
    x: x ?? this.x,
    y: y ?? this.y,
    z: z ?? this.z,
    rotationX: rotationX ?? this.rotationX,
    rotationY: rotationY ?? this.rotationY,
    rotationZ: rotationZ ?? this.rotationZ,
    scale: scale ?? this.scale,
  );
}

/// The interactive viewport camera, and the same values written into the
/// generated glTF so the Three.js render sees the shot the person framed.
class ThreeDCamera {
  const ThreeDCamera({
    this.azimuth = 35,
    this.elevation = 24,
    this.distance = 4.8,
    this.fov = 35,
    this.targetX = 0,
    this.targetY = 0,
    this.targetZ = 0,
  });

  final double azimuth;
  final double elevation;
  final double distance;
  final double fov;
  final double targetX;
  final double targetY;
  final double targetZ;

  static const initial = ThreeDCamera();

  ThreeDCamera copyWith({
    double? azimuth,
    double? elevation,
    double? distance,
    double? fov,
    double? targetX,
    double? targetY,
    double? targetZ,
  }) => ThreeDCamera(
    azimuth: azimuth ?? this.azimuth,
    elevation: elevation ?? this.elevation,
    distance: distance ?? this.distance,
    fov: fov ?? this.fov,
    targetX: targetX ?? this.targetX,
    targetY: targetY ?? this.targetY,
    targetZ: targetZ ?? this.targetZ,
  );

  /// A camera that frames a mesh of [radius] around [x], [y], [z].
  static ThreeDCamera framing({
    required double x,
    required double y,
    required double z,
    required double radius,
  }) => ThreeDCamera(
    azimuth: 35,
    elevation: 24,
    distance: math.max(radius * 2.8, 1.5),
    fov: 35,
    targetX: x,
    targetY: y,
    targetZ: z,
  );
}

/// Euler XYZ degrees to a glTF quaternion `[x, y, z, w]`.
List<double> threeDEulerQuaternion(double xDeg, double yDeg, double zDeg) {
  final hx = xDeg * math.pi / 360;
  final hy = yDeg * math.pi / 360;
  final hz = zDeg * math.pi / 360;
  final qx = <double>[math.sin(hx), 0, 0, math.cos(hx)];
  final qy = <double>[0, math.sin(hy), 0, math.cos(hy)];
  final qz = <double>[0, 0, math.sin(hz), math.cos(hz)];
  return threeDQuaternionMultiply(threeDQuaternionMultiply(qx, qy), qz);
}

List<double> threeDQuaternionMultiply(List<double> a, List<double> b) {
  final ax = a[0], ay = a[1], az = a[2], aw = a[3];
  final bx = b[0], by = b[1], bz = b[2], bw = b[3];
  return [
    aw * bx + ax * bw + ay * bz - az * by,
    aw * by - ax * bz + ay * bw + az * bx,
    aw * bz + ax * by - ay * bx + az * bw,
    aw * bw - ax * bx - ay * by - az * bz,
  ];
}

/// A 3D scene defined by a person in the editor and written as a real glTF 2.0
/// file for the Three.js companion to draw.
///
/// OR owns no 3D runtime: the generated file is the source, the pinned Three.js
/// sidecar renders it, and the result becomes an ordinary media clip. The
/// editable object transform and camera travel in the file itself, with the
/// camera also named in top-level `extras.orCamera` for the renderer.
String buildThreeJsSceneGltf({
  required String shape,
  required int colorRgb,
  required String motion,
  ThreeDTransform transform = ThreeDTransform.identity,
  ThreeDCamera camera = ThreeDCamera.initial,
}) {
  final mesh = threeDMesh(shape);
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
    final baseQuaternion = threeDEulerQuaternion(
      transform.rotationX,
      transform.rotationY,
      transform.rotationZ,
    );
    switch (motion) {
      case 'spin':
        path = 'rotation';
        type = 'VEC4';
        final angles = [0.0, 90.0, 180.0, 270.0, 360.0];
        values = [
          for (final degrees in angles) ...[
            ...threeDQuaternionMultiply(baseQuaternion, [
              0,
              math.sin(degrees * math.pi / 360),
              0,
              math.cos(degrees * math.pi / 360),
            ]),
          ],
        ];
      case 'pulse':
        path = 'scale';
        type = 'VEC3';
        final pulses = [1.0, 1.25, 1.0, 1.25, 1.0];
        values = [
          for (final pulse in pulses) ...[
            transform.scale * pulse,
            transform.scale * pulse,
            transform.scale * pulse,
          ],
        ];
      default:
        path = 'translation';
        type = 'VEC3';
        final offsets = [-0.35, 0.35, -0.35, 0.35, -0.35];
        values = [
          for (final offset in offsets) ...[
            transform.x + offset,
            transform.y,
            transform.z,
          ],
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
  final rotation = threeDEulerQuaternion(
    transform.rotationX,
    transform.rotationY,
    transform.rotationZ,
  );
  final node = <String, Object?>{
    'mesh': 0,
    'name': 'OR Scene',
    if (transform.x != 0 || transform.y != 0 || transform.z != 0)
      'translation': [transform.x, transform.y, transform.z],
    if (transform.rotationX != 0 ||
        transform.rotationY != 0 ||
        transform.rotationZ != 0)
      'rotation': rotation,
    if (transform.scale != 1)
      'scale': [transform.scale, transform.scale, transform.scale],
  };
  final gltf = <String, Object?>{
    'asset': {'version': '2.0', 'generator': 'Opencut Reinforced'},
    'scene': 0,
    'scenes': [
      {
        'nodes': [0],
      },
    ],
    'nodes': [node],
    'extras': {
      'orCamera': {
        'azimuth_degrees': camera.azimuth,
        'elevation_degrees': camera.elevation,
        'distance': camera.distance,
        'fov_degrees': camera.fov,
        'target': [camera.targetX, camera.targetY, camera.targetZ],
      },
    },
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

class ThreeDMesh {
  ThreeDMesh(this.positions, this.normals, this.indices);

  final List<double> positions;
  final List<double> normals;
  final List<int> indices;
}

ThreeDMesh threeDMesh(String shape) => switch (shape) {
  'sphere' => _sphere(),
  'torus' => _torus(),
  _ => _cube(),
};

ThreeDMesh _cube() {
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
  return ThreeDMesh(positions, normals, indices);
}

ThreeDMesh _sphere() {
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
  return ThreeDMesh(positions, normals, indices);
}

ThreeDMesh _torus() {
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
  return ThreeDMesh(positions, normals, indices);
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

/// One structural issue found while editing a 3D scene document in the UI.
class ThreeDDocumentIssue {
  const ThreeDDocumentIssue({
    required this.error,
    required this.code,
    required this.message,
  });

  final bool error;
  final String code;
  final String message;
}

const _supportedDocGeometry = {
  'box',
  'sphere',
  'cylinder',
  'cone',
  'torus',
  'capsule',
  'lathe',
  'extrude',
  'loft',
  'sweep',
  'mesh',
  'repeat',
  'boolean',
  'subdivide',
  'transform',
};

/// Object kinds accepted by the native `or.scene3d/1` schema.
///
/// The add-object menu and this validator must agree with Rust's
/// `SceneObjectKind`; torus and capsule are geometry overrides on a primitive,
/// not object kinds of their own.
const supportedThreeDObjectKinds = [
  'box',
  'sphere',
  'cylinder',
  'cone',
  'group',
  'model',
  'car',
  'road',
  'scenery',
  'tree',
  'mountain',
  'building',
];

const threeDObjectKindLabels = {
  'box': 'Box',
  'sphere': 'Sphere',
  'cylinder': 'Cylinder',
  'cone': 'Cone',
  'group': 'Group',
  'model': 'Model (glTF/GLB/OBJ/STL/PLY)',
  'car': 'Car assembly',
  'road': 'Road assembly',
  'scenery': 'Scenery assembly',
  'tree': 'Tree assembly',
  'mountain': 'Mountain assembly',
  'building': 'Building assembly',
};

const _supportedDocModelExtensions = ['glb', 'gltf', 'obj', 'stl', 'ply'];

bool _docFiniteList(dynamic value, int length, {bool nonzero = false}) {
  if (value is! List || value.length != length) return false;
  for (final item in value) {
    if (item is! num || !item.isFinite) return false;
    if (nonzero && item == 0) return false;
  }
  return true;
}

bool _docNumberInRange(dynamic value, double min, double max) =>
    value is num && value.isFinite && value >= min && value <= max;

/// Validate a live `or.scene3d/1` document as edited in the UI. This mirrors
/// the Rust validator's structural rules without needing file access, so the
/// person sees mistakes before preview/add and Assistant-authored objects stay
/// editable.
List<ThreeDDocumentIssue> validateThreeDSceneDocument(
  Map<String, dynamic> document,
) {
  final issues = <ThreeDDocumentIssue>[];
  void error(String code, String message) => issues.add(
    ThreeDDocumentIssue(error: true, code: code, message: message),
  );
  void warn(String code, String message) => issues.add(
    ThreeDDocumentIssue(error: false, code: code, message: message),
  );

  if (document['format'] != 'or.scene3d/1') {
    error('UNSUPPORTED_FORMAT', 'format must be or.scene3d/1');
  }
  final name = document['name'];
  if (name is! String || name.trim().isEmpty) {
    error('INVALID_FIELD', 'scene name is required');
  }
  if (!_docNumberInRange(document['width'], 1, 7680)) {
    error('INVALID_FIELD', 'canvas width must be between 1 and 7680');
  }
  if (!_docNumberInRange(document['height'], 1, 4320)) {
    error('INVALID_FIELD', 'canvas height must be between 1 and 4320');
  }
  if (!_docNumberInRange(document['fps'], 1, 120)) {
    error('INVALID_FIELD', 'fps must be between 1 and 120');
  }
  if (!(document['duration_ms'] is num &&
      (document['duration_ms'] as num) > 0)) {
    error('INVALID_FIELD', 'duration_ms must be positive');
  }

  final camera = document['camera'];
  if (camera is! Map<String, dynamic>) {
    error('INVALID_CAMERA', 'camera is required');
  } else {
    if (!_docNumberInRange(camera['fov_degrees'], 5, 150)) {
      error('INVALID_CAMERA', 'camera fov_degrees must be between 5 and 150');
    }
    if (!(camera['near'] is num && (camera['near'] as num) > 0)) {
      error('INVALID_CAMERA', 'camera near plane must be positive');
    }
    if (!(camera['far'] is num && (camera['far'] as num) > 10)) {
      error('INVALID_CAMERA', 'camera far plane must be greater than 10');
    }
    final projection = camera['projection'];
    if (projection != null &&
        projection != 'perspective' &&
        projection != 'orthographic') {
      error('INVALID_CAMERA', 'projection must be perspective or orthographic');
    }
    final keys = camera['keyframes'];
    if (keys is! List || keys.isEmpty) {
      error('INVALID_CAMERA', 'camera needs at least one keyframe');
    } else {
      var previous = 0;
      for (final key in keys) {
        if (key is! Map<String, dynamic>) {
          error('INVALID_CAMERA', 'camera keyframes must be objects');
          continue;
        }
        final at = key['at_ms'];
        if (at is num && at.toInt() >= previous) {
          previous = at.toInt();
        } else if (at is! num) {
          error('INVALID_CAMERA', 'keyframe at_ms must be a number');
        }
        if (!_docFiniteList(key['position'], 3)) {
          error('INVALID_CAMERA', 'keyframe position needs 3 finite numbers');
        }
        if (!_docFiniteList(key['target'], 3)) {
          error('INVALID_CAMERA', 'keyframe target needs 3 finite numbers');
        }
      }
    }
  }

  final environment = document['environment'];
  if (environment is! Map<String, dynamic>) {
    error('INVALID_ENVIRONMENT', 'environment is required');
  } else {
    if (!_docNumberInRange(environment['sun_intensity'], 0, 20)) {
      error('INVALID_ENVIRONMENT', 'sun_intensity must be between 0 and 20');
    }
    if (!_docNumberInRange(environment['ambient_intensity'], 0, 4)) {
      error('INVALID_ENVIRONMENT', 'ambient_intensity must be between 0 and 4');
    }
    if (!_docNumberInRange(environment['exposure'], 0.05, 8)) {
      error('INVALID_ENVIRONMENT', 'exposure must be between 0.05 and 8');
    }
  }

  final ids = <String>{};
  var objectCount = 0;
  void walk(dynamic rawList, int depth) {
    if (rawList is! List) return;
    if (depth > 32) {
      error('DEPTH_EXCEEDED', 'object hierarchy is deeper than 32 levels');
      return;
    }
    for (final raw in rawList) {
      if (raw is! Map<String, dynamic>) {
        error('INVALID_OBJECT', 'objects must be JSON objects');
        continue;
      }
      objectCount += 1;
      final id = raw['id'];
      if (id is! String || id.trim().isEmpty) {
        error('INVALID_ID', 'every object needs a non-empty id');
      } else if (!ids.add(id)) {
        error('DUPLICATE_ID', 'duplicate object id "$id"');
      }
      final kind = raw['kind'];
      if (kind is! String || kind.isEmpty) {
        error('INVALID_OBJECT', 'object "$id" needs a kind');
      } else if (!supportedThreeDObjectKinds.contains(kind)) {
        error(
          'INVALID_OBJECT',
          'object "$id" has unsupported kind "$kind"; use one of ${supportedThreeDObjectKinds.join(', ')}',
        );
      }
      final transform = raw['transform'];
      if (transform is! Map<String, dynamic>) {
        error('INVALID_TRANSFORM', 'object "$id" has no transform');
      } else {
        if (!_docFiniteList(transform['position'], 3)) {
          error('INVALID_TRANSFORM', 'object "$id" position is invalid');
        }
        if (!_docFiniteList(transform['rotation'], 3)) {
          error('INVALID_TRANSFORM', 'object "$id" rotation is invalid');
        }
        if (!_docFiniteList(transform['scale'], 3, nonzero: true)) {
          error(
            'INVALID_TRANSFORM',
            'object "$id" scale must be finite and nonzero',
          );
        }
      }
      final model = raw['model'];
      if (kind == 'model' && (model is! String || model.isEmpty)) {
        error('MISSING_MODEL', 'model object "$id" needs a model path');
      }
      if (model is String && model.isNotEmpty) {
        if (model.startsWith('/') ||
            model.startsWith('\\') ||
            model.contains('://') ||
            model.split('/').any((part) => part == '..')) {
          error(
            'INVALID_MODEL_PATH',
            'model "$model" must be a relative path inside the scene folder',
          );
        }
        final dot = model.lastIndexOf('.');
        final extension = dot < 0 ? '' : model.substring(dot + 1).toLowerCase();
        if (!_supportedDocModelExtensions.contains(extension)) {
          error(
            'UNSUPPORTED_MODEL_FORMAT',
            'model "$model" extension ".$extension" is not supported (glb, gltf, obj, stl, ply)',
          );
        }
      }
      final geometry = raw['geometry'];
      if (geometry != null) {
        if (geometry is! Map<String, dynamic>) {
          error('INVALID_GEOMETRY', 'object "$id" geometry must be an object');
        } else {
          final type = geometry['type'];
          if (type is! String || !_supportedDocGeometry.contains(type)) {
            error(
              'INVALID_GEOMETRY',
              'object "$id" has unsupported geometry type "$type"',
            );
          }
        }
      }
      final material = raw['material'];
      if (material is Map<String, dynamic>) {
        if (!_docNumberInRange(material['metallic'] ?? 0.0, 0, 1)) {
          error('INVALID_MATERIAL', 'object "$id" metallic must be 0..1');
        }
        if (!_docNumberInRange(material['roughness'] ?? 0.5, 0, 1)) {
          error('INVALID_MATERIAL', 'object "$id" roughness must be 0..1');
        }
        if (!_docNumberInRange(material['alpha'] ?? 1.0, 0, 1)) {
          error('INVALID_MATERIAL', 'object "$id" alpha must be 0..1');
        }
        final alphaMode = material['alpha_mode'];
        if (alphaMode != null &&
            alphaMode != 'opaque' &&
            alphaMode != 'mask' &&
            alphaMode != 'blend') {
          error('INVALID_MATERIAL', 'object "$id" alpha_mode is invalid');
        }
      }
      walk(raw['children'], depth + 1);
    }
  }

  final objects = document['objects'];
  if (objects is! List) {
    error('INVALID_OBJECTS', 'objects must be a list');
  } else {
    walk(objects, 0);
    if (objectCount > 4096) {
      error('TOO_MANY_OBJECTS', 'scene has more than 4096 objects');
    }
    if (objectCount == 0) {
      warn('EMPTY_SCENE', 'scene has no objects');
    }
  }
  return issues;
}
