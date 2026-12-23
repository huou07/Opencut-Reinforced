import 'dart:convert';
import 'dart:math' as math;
import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../widgets/or_widgets.dart';
import 'three_d_model.dart';

const _docColors = [
  ('Blue', 0x3B82F6),
  ('Coral', 0xFB7185),
  ('Amber', 0xF59E0B),
  ('Emerald', 0x10B981),
  ('Violet', 0x8B5CF6),
  ('Silver', 0xE5E7EB),
];

const _docKinds = [
  'box',
  'sphere',
  'cylinder',
  'cone',
  'torus',
  'capsule',
  'group',
  'model',
];

const _docViews = {
  'current': 'Current camera',
  'front': 'Front',
  'back': 'Back',
  'left': 'Left',
  'right': 'Right',
  'top': 'Top',
  'iso': 'Isometric',
};

class _DocNode {
  _DocNode(this.id, this.parent, this.depth, this.object);

  final String id;
  final String? parent;
  final int depth;
  final Map<String, dynamic> object;
}

/// Editable scene-document panel for native 3D scenes.
///
/// Unlike the fixed sunset starter form, every object in the document is
/// selectable and editable: Assistant-authored scenes pasted as JSON show their
/// hierarchy, transforms, geometry, materials, camera and environment here, and
/// new parts can be added, duplicated, grouped or removed without regenerating
/// the whole scene from code.
class ThreeDDocumentPanel extends StatefulWidget {
  const ThreeDDocumentPanel({
    super.key,
    required this.initialDocumentJson,
    required this.onPreviewScene,
    required this.onAddScene,
    required this.onUpdateScene,
    this.pickModel,
  });

  final String initialDocumentJson;
  final Future<Uint8List> Function(
    String sceneJson,
    int timeMs,
    int width,
    int height,
  )?
  onPreviewScene;
  final Future<String?> Function(String sceneJson)? onAddScene;
  final Future<void> Function(String mediaId, String sceneJson)? onUpdateScene;
  final Future<String?> Function()? pickModel;

  @override
  State<ThreeDDocumentPanel> createState() => _ThreeDDocumentPanelState();
}

class _ThreeDDocumentPanelState extends State<ThreeDDocumentPanel> {
  late Map<String, dynamic> _document;
  final TextEditingController _jsonController = TextEditingController();
  final TextEditingController _geometryController = TextEditingController();
  String? _selectedId;
  String? _mediaId;
  String _newKind = 'box';
  String _view = 'current';
  double _timeMs = 4000;
  bool _busy = false;
  String? _error;
  String? _done;
  String? _status;
  Uint8List? _preview;
  List<ThreeDDocumentIssue> _issues = const [];
  int _fieldGeneration = 0;

  @override
  void initState() {
    super.initState();
    _document = _decodeDocument(widget.initialDocumentJson);
    _jsonController.text = const JsonEncoder.withIndent('  ').convert(_document);
    final nodes = _flatNodes();
    if (nodes.isNotEmpty) {
      _selectedId = nodes.first.id;
    }
    _syncGeometryText();
  }

  @override
  void dispose() {
    _jsonController.dispose();
    _geometryController.dispose();
    super.dispose();
  }

  Map<String, dynamic> _decodeDocument(String text) {
    try {
      final decoded = jsonDecode(text);
      if (decoded is Map<String, dynamic>) {
        return decoded;
      }
    } catch (_) {
      // Fall through to a minimal document.
    }
    return <String, dynamic>{
      'format': 'or.scene3d/1',
      'name': 'Scene',
      'width': 1280,
      'height': 720,
      'fps': 30,
      'duration_ms': 4000,
      'environment': <String, dynamic>{
        'sky_top': [0.03, 0.04, 0.08],
        'sky_horizon': [0.08, 0.09, 0.12],
        'ground_color': [0.05, 0.05, 0.06],
        'sun_direction': [0.4, 0.7, 0.6],
        'sun_color': [1.0, 0.95, 0.88],
        'sun_intensity': 4.0,
        'ambient_intensity': 0.6,
        'fog_color': [0.0, 0.0, 0.0],
        'fog_density': 0.0,
        'exposure': 1.0,
      },
      'camera': <String, dynamic>{
        'fov_degrees': 40.0,
        'near': 0.1,
        'far': 500.0,
        'keyframes': [
          <String, dynamic>{
            'at_ms': 0,
            'position': [0.0, 2.0, 6.0],
            'target': [0.0, 0.0, 0.0],
            'fov_degrees': 40.0,
          },
        ],
      },
      'objects': <dynamic>[],
    };
  }

  String _json() => jsonEncode(_document);

  List<_DocNode> _flatNodes() {
    final out = <_DocNode>[];
    void walk(dynamic rawList, String? parent, int depth) {
      if (rawList is! List) return;
      for (final raw in rawList) {
        if (raw is! Map<String, dynamic>) continue;
        final id = raw['id'] is String ? raw['id'] as String : '';
        if (id.isNotEmpty) {
          out.add(_DocNode(id, parent, depth, raw));
        }
        walk(raw['children'], id, depth + 1);
      }
    }

    walk(_document['objects'], null, 0);
    return out;
  }

  _DocNode? _node(String? id) {
    if (id == null) return null;
    for (final node in _flatNodes()) {
      if (node.id == id) return node;
    }
    return null;
  }

  List<dynamic> _rootObjects() {
    final existing = _document['objects'];
    if (existing is List<dynamic>) return existing;
    final created = <dynamic>[];
    _document['objects'] = created;
    return created;
  }

  String _uniqueId(String base) {
    final ids = _flatNodes().map((node) => node.id).toSet();
    if (!ids.contains(base)) return base;
    var index = 2;
    while (ids.contains('$base-$index')) {
      index += 1;
    }
    return '$base-$index';
  }

  Map<String, dynamic>? _extractObject(dynamic list, String id) {
    if (list is! List) return null;
    for (var i = 0; i < list.length; i++) {
      final item = list[i];
      if (item is! Map<String, dynamic>) continue;
      if (item['id'] == id) {
        list.removeAt(i);
        return item;
      }
      final found = _extractObject(item['children'], id);
      if (found != null) return found;
    }
    return null;
  }

  List<dynamic>? _siblingList(dynamic list, String id) {
    if (list is! List) return null;
    for (final item in list) {
      if (item is! Map<String, dynamic>) continue;
      if (item['id'] == id) return list;
      final found = _siblingList(item['children'], id);
      if (found != null) return found;
    }
    return null;
  }

  void _addObjectTo(dynamic list, Map<String, dynamic> object) {
    if (list is List<dynamic>) {
      list.add(object);
    }
  }

  void _syncGeometryText() {
    final node = _node(_selectedId);
    final geometry = node?.object['geometry'];
    _geometryController.text = geometry == null
        ? ''
        : const JsonEncoder.withIndent('  ').convert(geometry);
  }

  void _select(String id) {
    setState(() {
      _selectedId = id;
      _fieldGeneration += 1;
      _syncGeometryText();
    });
  }

  Map<String, dynamic>? _selected() => _node(_selectedId)?.object;

  Map<String, dynamic>? _defaultGeometry(String kind) => switch (kind) {
    'box' => <String, dynamic>{
      'type': 'box',
      'size': [1.0, 1.0, 1.0],
      'bevel': 0.0,
    },
    'sphere' => <String, dynamic>{
      'type': 'sphere',
      'radius': 0.5,
      'rings': 24,
      'sectors': 32,
    },
    'cylinder' => <String, dynamic>{
      'type': 'cylinder',
      'radius': 0.5,
      'height': 1.0,
      'segments': 32,
    },
    'cone' => <String, dynamic>{
      'type': 'cone',
      'radius': 0.5,
      'height': 1.0,
      'segments': 32,
    },
    'torus' => <String, dynamic>{
      'type': 'torus',
      'major_radius': 1.0,
      'minor_radius': 0.25,
      'major_segments': 32,
      'minor_segments': 16,
    },
    'capsule' => <String, dynamic>{
      'type': 'capsule',
      'radius': 0.3,
      'height': 1.0,
      'segments': 24,
      'rings': 8,
    },
    _ => null,
  };

  void _addObject({required bool asChild}) {
    final kind = _newKind;
    final id = _uniqueId(
      kind == 'model' ? 'model' : kind == 'group' ? 'group' : kind,
    );
    final object = <String, dynamic>{
      'id': id,
      'kind': kind,
      'transform': <String, dynamic>{
        'position': [0.0, 0.0, 0.0],
        'rotation': [0.0, 0.0, 0.0],
        'scale': [1.0, 1.0, 1.0],
      },
      'color': [0.8, 0.8, 0.8],
      'metallic': 0.0,
      'roughness': 0.5,
    };
    if (kind == 'model') {
      object['model'] = 'model.glb';
    }
    if (kind == 'group') {
      object['children'] = <dynamic>[];
    } else {
      final geometry = _defaultGeometry(kind);
      if (geometry != null) {
        object['geometry'] = geometry;
      }
    }
    if (asChild) {
      final parent = _selected();
      if (parent != null) {
        final children = parent['children'];
        if (children is List<dynamic>) {
          children.add(object);
        } else {
          parent['children'] = <dynamic>[object];
        }
      } else {
        _rootObjects().add(object);
      }
    } else {
      _rootObjects().add(object);
    }
    setState(() {
      _selectedId = id;
      _fieldGeneration += 1;
      _syncGeometryText();
    });
  }

  void _assignFreshIds(Map<String, dynamic> object) {
    final base = object['id'] is String ? object['id'] as String : 'object';
    object['id'] = _uniqueId('$base-copy');
    final children = object['children'];
    if (children is List) {
      for (final child in children) {
        if (child is Map<String, dynamic>) {
          _assignFreshIds(child);
        }
      }
    }
  }

  void _duplicateSelected() {
    final id = _selectedId;
    if (id == null) return;
    final node = _node(id);
    if (node == null) return;
    final copy =
        jsonDecode(jsonEncode(node.object)) as Map<String, dynamic>;
    _assignFreshIds(copy);
    final list = _siblingList(_document['objects'], id);
    if (list == null) return;
    final index = list.indexWhere(
      (item) => item is Map<String, dynamic> && item['id'] == id,
    );
    if (index < 0) return;
    list.insert(index + 1, copy);
    setState(() {
      _selectedId = copy['id'] as String;
      _fieldGeneration += 1;
      _syncGeometryText();
    });
  }

  void _deleteSelected() {
    final id = _selectedId;
    if (id == null) return;
    _extractObject(_document['objects'], id);
    final nodes = _flatNodes();
    setState(() {
      _selectedId = nodes.isEmpty ? null : nodes.first.id;
      _fieldGeneration += 1;
      _syncGeometryText();
    });
  }

  void _groupSelected() {
    final id = _selectedId;
    if (id == null) return;
    final node = _node(id);
    if (node == null) return;
    final parentId = node.parent;
    final extracted = _extractObject(_document['objects'], id);
    if (extracted == null) return;
    final groupId = _uniqueId('group');
    final group = <String, dynamic>{
      'id': groupId,
      'kind': 'group',
      'transform': <String, dynamic>{
        'position': [0.0, 0.0, 0.0],
        'rotation': [0.0, 0.0, 0.0],
        'scale': [1.0, 1.0, 1.0],
      },
      'children': <dynamic>[extracted],
    };
    if (parentId != null) {
      final parent = _node(parentId)?.object;
      if (parent != null) {
        final children = parent['children'];
        if (children is List<dynamic>) {
          children.add(group);
        } else {
          parent['children'] = <dynamic>[group];
        }
      } else {
        _rootObjects().add(group);
      }
    } else {
      _rootObjects().add(group);
    }
    setState(() {
      _selectedId = groupId;
      _fieldGeneration += 1;
      _syncGeometryText();
    });
  }

  List<dynamic> _vec3(Map<String, dynamic> map, String key, List<double> fallback) {
    final existing = map[key];
    if (existing is List && existing.length == 3) return existing;
    final created = <dynamic>[fallback[0], fallback[1], fallback[2]];
    map[key] = created;
    return created;
  }

  void _setVec3Axis(
    Map<String, dynamic> map,
    String key,
    int axis,
    double value,
    List<double> fallback,
  ) {
    final list = _vec3(map, key, fallback);
    list[axis] = value;
    map[key] = list;
  }

  void _setTransformAxis(String key, int axis, double value) {
    final object = _selected();
    if (object == null) return;
    final transform = object['transform'];
    if (transform is! Map<String, dynamic>) return;
    final fallback = key == 'scale' ? [1.0, 1.0, 1.0] : [0.0, 0.0, 0.0];
    setState(() {
      _setVec3Axis(transform, key, axis, value, fallback);
    });
  }

  Map<String, dynamic>? _selectedGeometry() {
    final geometry = _selected()?['geometry'];
    return geometry is Map<String, dynamic> ? geometry : null;
  }

  double _num(dynamic value, double fallback) =>
      value is num && value.isFinite ? value.toDouble() : fallback;

  void _setGeometryNumber(String key, double value) {
    final geometry = _selectedGeometry();
    if (geometry == null) return;
    setState(() {
      geometry[key] = value;
      _syncGeometryText();
    });
  }

  void _setGeometrySizeAxis(int axis, double value) {
    final geometry = _selectedGeometry();
    if (geometry == null) return;
    setState(() {
      final size = _vec3(geometry, 'size', [1.0, 1.0, 1.0]);
      size[axis] = value;
      geometry['size'] = size;
      _syncGeometryText();
    });
  }

  void _applyGeometryJson() {
    final object = _selected();
    if (object == null) return;
    try {
      final decoded = jsonDecode(_geometryController.text.trim());
      if (decoded is! Map<String, dynamic>) {
        throw const FormatException('geometry must be a JSON object');
      }
      setState(() {
        object['geometry'] = decoded;
        _issues = const [];
        _done = 'Applied geometry JSON.';
      });
    } catch (error) {
      setState(() {
        _issues = [
          ThreeDDocumentIssue(
            error: true,
            code: 'INVALID_GEOMETRY_JSON',
            message: '$error',
          ),
        ];
      });
    }
  }

  Map<String, dynamic> _ensureMaterial() {
    final object = _selected()!;
    final existing = object['material'];
    if (existing is Map<String, dynamic>) return existing;
    final created = <String, dynamic>{
      'base_color': object['color'] is List
          ? object['color']
          : <double>[0.8, 0.8, 0.8],
      'metallic': _num(object['metallic'], 0.0),
      'roughness': _num(object['roughness'], 0.5),
    };
    object['material'] = created;
    return created;
  }

  String _alphaMode() {
    final material = _selected()?['material'];
    if (material is Map<String, dynamic>) {
      final mode = material['alpha_mode'];
      if (mode is String) return mode;
    }
    return 'opaque';
  }

  double _materialNumber(String key, double fallback) {
    final material = _selected()?['material'];
    if (material is Map<String, dynamic>) {
      return _num(material[key], fallback);
    }
    return fallback;
  }

  int _materialColorRgb() {
    final object = _selected();
    if (object == null) return 0xCCCCCC;
    final material = object['material'];
    dynamic color;
    if (material is Map<String, dynamic> && material['base_color'] is List) {
      color = material['base_color'];
    } else if (object['color'] is List) {
      color = object['color'];
    }
    if (color is List && color.length >= 3) {
      final r = _num(color[0], 0.8);
      final g = _num(color[1], 0.8);
      final b = _num(color[2], 0.8);
      return ((r.clamp(0, 1) * 255).round() << 16) |
          ((g.clamp(0, 1) * 255).round() << 8) |
          (b.clamp(0, 1) * 255).round();
    }
    return 0xCCCCCC;
  }

  void _setMaterialColor(int rgb) {
    if (_selected() == null) return;
    setState(() {
      final material = _ensureMaterial();
      material['base_color'] = <double>[
        ((rgb >> 16) & 0xFF) / 255.0,
        ((rgb >> 8) & 0xFF) / 255.0,
        (rgb & 0xFF) / 255.0,
      ];
    });
  }

  void _setMaterialNumber(String key, double value) {
    if (_selected() == null) return;
    setState(() {
      _ensureMaterial()[key] = value;
    });
  }

  void _setMaterialBool(String key, bool value) {
    if (_selected() == null) return;
    setState(() {
      _ensureMaterial()[key] = value;
    });
  }

  void _setAlphaMode(String mode) {
    if (_selected() == null) return;
    setState(() {
      _ensureMaterial()['alpha_mode'] = mode;
    });
  }

  void _setTexture(String key, String value) {
    if (_selected() == null) return;
    setState(() {
      final material = _ensureMaterial();
      if (value.trim().isEmpty) {
        material.remove(key);
      } else {
        material[key] = value.trim();
      }
    });
  }

  String _textureValue(String key) {
    final material = _selected()?['material'];
    if (material is Map<String, dynamic> && material[key] is String) {
      return material[key] as String;
    }
    return '';
  }

  Map<String, dynamic> _environment() {
    final env = _document['environment'];
    if (env is Map<String, dynamic>) return env;
    final created = <String, dynamic>{};
    _document['environment'] = created;
    return created;
  }

  double _envNumber(String key, double fallback) =>
      _num(_environment()[key], fallback);

  void _setEnvNumber(String key, double value) {
    setState(() => _environment()[key] = value);
  }

  Map<String, dynamic> _camera() {
    final camera = _document['camera'];
    if (camera is Map<String, dynamic>) return camera;
    final created = <String, dynamic>{
      'fov_degrees': 40.0,
      'near': 0.1,
      'far': 500.0,
      'keyframes': <dynamic>[],
    };
    _document['camera'] = created;
    return created;
  }

  List<dynamic> _keyframes() {
    final camera = _camera();
    final keys = camera['keyframes'];
    if (keys is List<dynamic> && keys.isNotEmpty) return keys;
    final created = <dynamic>[
      <String, dynamic>{
        'at_ms': 0,
        'position': [0.0, 2.0, 6.0],
        'target': [0.0, 0.0, 0.0],
        'fov_degrees': _num(camera['fov_degrees'], 40.0),
      },
    ];
    camera['keyframes'] = created;
    return created;
  }

  Map<String, dynamic> _keyframe(int index) {
    final keys = _keyframes();
    final safe = index < 0 ? 0 : index >= keys.length ? keys.length - 1 : index;
    final key = keys[safe];
    if (key is Map<String, dynamic>) return key;
    final created = <String, dynamic>{
      'at_ms': 0,
      'position': [0.0, 2.0, 6.0],
      'target': [0.0, 0.0, 0.0],
    };
    keys[safe] = created;
    return created;
  }

  void _setKeyframeAxis(int index, String field, int axis, double value) {
    setState(() {
      final key = _keyframe(index);
      _setVec3Axis(
        key,
        field,
        axis,
        value,
        field == 'position' ? [0.0, 2.0, 6.0] : [0.0, 0.0, 0.0],
      );
    });
  }

  void _setKeyframeFov(int index, double value) {
    setState(() {
      final key = _keyframe(index);
      key['fov_degrees'] = value;
    });
  }

  void _setCameraNumber(String key, double value) {
    setState(() {
      _camera()[key] = value;
      if (key == 'fov_degrees') {
        for (final entry in _keyframes()) {
          if (entry is Map<String, dynamic>) {
            entry['fov_degrees'] = value;
          }
        }
      }
    });
  }

  void _setCameraProjection(String projection) {
    setState(() {
      _camera()['projection'] = projection;
    });
  }

  void _addKeyframe() {
    setState(() {
      final keys = _keyframes();
      final last = _keyframe(keys.length - 1);
      final copy =
          jsonDecode(jsonEncode(last)) as Map<String, dynamic>;
      copy['at_ms'] = (_num(_document['duration_ms'], 4000)).round();
      keys.add(copy);
    });
  }

  void _removeKeyframe() {
    setState(() {
      final keys = _keyframes();
      if (keys.length > 1) keys.removeLast();
    });
  }

  String _documentJsonForView(String view) {
    if (view == 'current') return _json();
    final copy =
        jsonDecode(_json()) as Map<String, dynamic>;
    final camera = copy['camera'];
    if (camera is! Map<String, dynamic>) return jsonEncode(copy);
    final keys = camera['keyframes'];
    if (keys is! List || keys.isEmpty) return jsonEncode(copy);
    final first = keys.first;
    if (first is! Map<String, dynamic>) return jsonEncode(copy);
    final position = first['position'];
    final target = first['target'];
    if (position is! List || target is! List || position.length < 3 || target.length < 3) {
      return jsonEncode(copy);
    }
    final p = [
      _num(position[0], 0.0),
      _num(position[1], 2.0),
      _num(position[2], 6.0),
    ];
    final t = [
      _num(target[0], 0.0),
      _num(target[1], 0.0),
      _num(target[2], 0.0),
    ];
    final dx = p[0] - t[0];
    final dy = p[1] - t[1];
    final dz = p[2] - t[2];
    final distance = math
        .sqrt(dx * dx + dy * dy + dz * dz)
        .clamp(0.5, 500.0);
    final offset = switch (view) {
      'front' => [0.0, 0.0, distance],
      'back' => [0.0, 0.0, -distance],
      'left' => [-distance, 0.0, 0.0],
      'right' => [distance, 0.0, 0.0],
      'top' => [0.0, distance, distance * 0.001],
      'iso' => [distance * 0.72, distance * 0.62, distance * 0.72],
      _ => [dx, dy, dz],
    };
    camera['keyframes'] = <dynamic>[
      <String, dynamic>{
        'at_ms': 0,
        'position': [
          t[0] + offset[0],
          t[1] + offset[1],
          t[2] + offset[2],
        ],
        'target': t,
        'fov_degrees': _num(camera['fov_degrees'], 40.0),
        'easing': 'linear',
      },
    ];
    return jsonEncode(copy);
  }

  Future<void> _previewDocument() async {
    final preview = widget.onPreviewScene;
    if (preview == null) {
      setState(() => _error = 'This window cannot render a 3D preview.');
      return;
    }
    setState(() {
      _busy = true;
      _error = null;
      _done = null;
      _status = 'Rendering ${_docViews[_view]} view…';
    });
    try {
      final bytes = await preview(
        _documentJsonForView(_view),
        _timeMs.round(),
        640,
        360,
      );
      if (!mounted) return;
      setState(() {
        _preview = bytes;
        _busy = false;
        _status = 'Rendered a real native frame (${_docViews[_view]}).';
      });
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _error = '$error';
      });
    }
  }

  Future<void> _addDocument() async {
    final add = widget.onAddScene;
    if (add == null) {
      setState(() => _error = 'This window cannot add a 3D scene.');
      return;
    }
    setState(() {
      _busy = true;
      _error = null;
      _done = null;
    });
    try {
      final mediaId = await add(_json());
      if (!mounted) return;
      setState(() {
        _busy = false;
        _mediaId = mediaId;
        _done = mediaId == null
            ? null
            : 'Added the live 3D scene to the project and timeline.';
        _error = mediaId == null
            ? 'The 3D scene could not be added to the project.'
            : null;
      });
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _error = '$error';
      });
    }
  }

  Future<void> _updateDocument() async {
    final update = widget.onUpdateScene;
    final mediaId = _mediaId;
    if (update == null || mediaId == null) {
      setState(() => _error = 'Add the scene first before updating it.');
      return;
    }
    setState(() {
      _busy = true;
      _error = null;
      _done = null;
    });
    try {
      await update(mediaId, _json());
      if (!mounted) return;
      setState(() {
        _busy = false;
        _done = 'Updated the linked 3D scene.';
      });
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _error = '$error';
      });
    }
  }

  void _validateDocument() {
    setState(() {
      _issues = validateThreeDSceneDocument(_document);
      final errors = _issues.where((issue) => issue.error).length;
      _status = errors == 0
          ? 'Scene validation passed (${_issues.length} warning(s)).'
          : 'Scene validation found $errors error(s).';
    });
  }

  void _loadJson() {
    try {
      final decoded = jsonDecode(_jsonController.text);
      if (decoded is! Map<String, dynamic>) {
        throw const FormatException('scene JSON must be an object');
      }
      final nodes = _flatNodesOf(decoded);
      setState(() {
        _document = decoded;
        _selectedId = nodes.isEmpty ? null : nodes.first.id;
        _fieldGeneration += 1;
        _issues = const [];
        _error = null;
        _done = 'Loaded scene document from JSON.';
        _mediaId = null;
        _syncGeometryText();
      });
    } catch (error) {
      setState(() {
        _error = 'Could not load scene JSON: $error';
      });
    }
  }

  List<_DocNode> _flatNodesOf(Map<String, dynamic> document) {
    final out = <_DocNode>[];
    void walk(dynamic rawList, String? parent, int depth) {
      if (rawList is! List) return;
      for (final raw in rawList) {
        if (raw is! Map<String, dynamic>) continue;
        final id = raw['id'] is String ? raw['id'] as String : '';
        if (id.isNotEmpty) out.add(_DocNode(id, parent, depth, raw));
        walk(raw['children'], id, depth + 1);
      }
    }

    walk(document['objects'], null, 0);
    return out;
  }

  Widget _slider({
    required String keyName,
    required String label,
    required double value,
    required double minimum,
    required double maximum,
    required ValueChanged<double>? onChanged,
    String? readout,
    int decimals = 2,
  }) {
    final clamped = value.clamp(minimum, maximum).toDouble();
    final text = readout ?? value.toStringAsFixed(decimals);
    return Row(
      children: [
        SizedBox(
          width: 88,
          child: Text(
            label,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: const TextStyle(
              color: OrColors.textMuted,
              fontSize: OrType.tinySize,
            ),
          ),
        ),
        Expanded(
          child: Semantics(
            label: label,
            value: text,
            child: Slider(
              key: ValueKey(keyName),
              value: clamped,
              min: minimum,
              max: maximum,
              onChanged: _busy ? null : onChanged,
            ),
          ),
        ),
        SizedBox(
          width: 48,
          child: Text(
            text,
            textAlign: TextAlign.right,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: const TextStyle(
              color: OrColors.textSecondary,
              fontSize: OrType.tinySize,
              fontFeatures: [FontFeature.tabularFigures()],
            ),
          ),
        ),
      ],
    );
  }

  Widget _sectionTitle(String title) => Padding(
    padding: const EdgeInsets.only(top: OrSpacing.x2, bottom: OrSpacing.x1),
    child: Text(
      title,
      style: const TextStyle(
        color: OrColors.textMuted,
        fontSize: OrType.tinySize,
        fontWeight: FontWeight.w600,
      ),
    ),
  );

  Widget _geometryControls(Map<String, dynamic> geometry) {
    final type = geometry['type'] is String ? geometry['type'] as String : '';
    final rows = <Widget>[];
    if (type == 'box') {
      final size = _vec3(geometry, 'size', [1.0, 1.0, 1.0]);
      for (var i = 0; i < 3; i++) {
        final axis = ['X', 'Y', 'Z'][i];
        rows.add(
          _slider(
            keyName: 'three-d-doc-geom-size-${axis.toLowerCase()}',
            label: 'Size $axis',
            value: _num(size[i], 1.0),
            minimum: 0.05,
            maximum: 10,
            onChanged: (value) => _setGeometrySizeAxis(i, value),
          ),
        );
      }
      rows.add(
        _slider(
          keyName: 'three-d-doc-geom-bevel',
          label: 'Bevel',
          value: _num(geometry['bevel'], 0.0),
          minimum: 0,
          maximum: 0.5,
          onChanged: (value) => _setGeometryNumber('bevel', value),
        ),
      );
    } else if (type == 'sphere') {
      rows.add(
        _slider(
          keyName: 'three-d-doc-geom-radius',
          label: 'Radius',
          value: _num(geometry['radius'], 0.5),
          minimum: 0.05,
          maximum: 10,
          onChanged: (value) => _setGeometryNumber('radius', value),
        ),
      );
      rows.add(
        _slider(
          keyName: 'three-d-doc-geom-rings',
          label: 'Rings',
          value: _num(geometry['rings'], 24),
          minimum: 3,
          maximum: 128,
          decimals: 0,
          onChanged: (value) =>
              _setGeometryNumber('rings', value.roundToDouble()),
        ),
      );
      rows.add(
        _slider(
          keyName: 'three-d-doc-geom-sectors',
          label: 'Sectors',
          value: _num(geometry['sectors'], 32),
          minimum: 4,
          maximum: 128,
          decimals: 0,
          onChanged: (value) =>
              _setGeometryNumber('sectors', value.roundToDouble()),
        ),
      );
    } else if (type == 'cylinder' || type == 'cone') {
      rows.add(
        _slider(
          keyName: 'three-d-doc-geom-radius',
          label: 'Radius',
          value: _num(geometry['radius'], 0.5),
          minimum: 0.05,
          maximum: 10,
          onChanged: (value) => _setGeometryNumber('radius', value),
        ),
      );
      rows.add(
        _slider(
          keyName: 'three-d-doc-geom-height',
          label: 'Height',
          value: _num(geometry['height'], 1.0),
          minimum: 0.05,
          maximum: 20,
          onChanged: (value) => _setGeometryNumber('height', value),
        ),
      );
      rows.add(
        _slider(
          keyName: 'three-d-doc-geom-segments',
          label: 'Segments',
          value: _num(geometry['segments'], 32),
          minimum: 3,
          maximum: 256,
          decimals: 0,
          onChanged: (value) =>
              _setGeometryNumber('segments', value.roundToDouble()),
        ),
      );
    } else if (type == 'torus') {
      rows.add(
        _slider(
          keyName: 'three-d-doc-geom-major-radius',
          label: 'Major radius',
          value: _num(geometry['major_radius'], 1.0),
          minimum: 0.1,
          maximum: 10,
          onChanged: (value) => _setGeometryNumber('major_radius', value),
        ),
      );
      rows.add(
        _slider(
          keyName: 'three-d-doc-geom-minor-radius',
          label: 'Minor radius',
          value: _num(geometry['minor_radius'], 0.25),
          minimum: 0.02,
          maximum: 5,
          onChanged: (value) => _setGeometryNumber('minor_radius', value),
        ),
      );
      rows.add(
        _slider(
          keyName: 'three-d-doc-geom-major-segments',
          label: 'Major seg',
          value: _num(geometry['major_segments'], 32),
          minimum: 3,
          maximum: 256,
          decimals: 0,
          onChanged: (value) =>
              _setGeometryNumber('major_segments', value.roundToDouble()),
        ),
      );
      rows.add(
        _slider(
          keyName: 'three-d-doc-geom-minor-segments',
          label: 'Minor seg',
          value: _num(geometry['minor_segments'], 16),
          minimum: 3,
          maximum: 128,
          decimals: 0,
          onChanged: (value) =>
              _setGeometryNumber('minor_segments', value.roundToDouble()),
        ),
      );
    } else if (type == 'capsule') {
      rows.add(
        _slider(
          keyName: 'three-d-doc-geom-radius',
          label: 'Radius',
          value: _num(geometry['radius'], 0.3),
          minimum: 0.05,
          maximum: 10,
          onChanged: (value) => _setGeometryNumber('radius', value),
        ),
      );
      rows.add(
        _slider(
          keyName: 'three-d-doc-geom-height',
          label: 'Height',
          value: _num(geometry['height'], 1.0),
          minimum: 0,
          maximum: 20,
          onChanged: (value) => _setGeometryNumber('height', value),
        ),
      );
      rows.add(
        _slider(
          keyName: 'three-d-doc-geom-segments',
          label: 'Segments',
          value: _num(geometry['segments'], 24),
          minimum: 3,
          maximum: 256,
          decimals: 0,
          onChanged: (value) =>
              _setGeometryNumber('segments', value.roundToDouble()),
        ),
      );
    } else if (type.isNotEmpty) {
      rows.add(
        Text(
          'Geometry type "$type" uses the JSON editor below for advanced parameters.',
          style: const TextStyle(
            color: OrColors.textMuted,
            fontSize: OrType.tinySize,
          ),
        ),
      );
    }
    return Column(children: rows);
  }

  Widget _objectEditor() {
    final node = _node(_selectedId);
    if (node == null) {
      return const Padding(
        padding: EdgeInsets.only(top: OrSpacing.x2),
        child: Text(
          'Select an object in the hierarchy or add one above.',
          style: TextStyle(color: OrColors.textMuted, fontSize: OrType.tinySize),
        ),
      );
    }
    final object = node.object;
    final transform = object['transform'] is Map<String, dynamic>
        ? object['transform'] as Map<String, dynamic>
        : <String, dynamic>{
            'position': [0.0, 0.0, 0.0],
            'rotation': [0.0, 0.0, 0.0],
            'scale': [1.0, 1.0, 1.0],
          };
    final position = _vec3(transform, 'position', [0.0, 0.0, 0.0]);
    final rotation = _vec3(transform, 'rotation', [0.0, 0.0, 0.0]);
    final scale = _vec3(transform, 'scale', [1.0, 1.0, 1.0]);
    final kind = object['kind'] is String ? object['kind'] as String : '';
    final geometry = _selectedGeometry();
    final visible = object['visible'] is bool
        ? object['visible'] as bool
        : true;
    final source = object['source'];
    final role = object['role'] is String ? object['role'] as String : '';
    final model = object['model'] is String ? object['model'] as String : '';
    final generation = _fieldGeneration;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _sectionTitle('Selected object · ${node.id} ($kind)'),
        _slider(
          keyName: 'three-d-doc-pos-x',
          label: 'Position X',
          value: _num(position[0], 0.0),
          minimum: -50,
          maximum: 50,
          onChanged: (value) => _setTransformAxis('position', 0, value),
        ),
        _slider(
          keyName: 'three-d-doc-pos-y',
          label: 'Position Y',
          value: _num(position[1], 0.0),
          minimum: -50,
          maximum: 50,
          onChanged: (value) => _setTransformAxis('position', 1, value),
        ),
        _slider(
          keyName: 'three-d-doc-pos-z',
          label: 'Position Z',
          value: _num(position[2], 0.0),
          minimum: -50,
          maximum: 50,
          onChanged: (value) => _setTransformAxis('position', 2, value),
        ),
        _slider(
          keyName: 'three-d-doc-rot-x',
          label: 'Rotate X',
          value: _num(rotation[0], 0.0),
          minimum: -180,
          maximum: 180,
          readout: '${_num(rotation[0], 0.0).round()}°',
          onChanged: (value) => _setTransformAxis('rotation', 0, value),
        ),
        _slider(
          keyName: 'three-d-doc-rot-y',
          label: 'Rotate Y',
          value: _num(rotation[1], 0.0),
          minimum: -180,
          maximum: 180,
          readout: '${_num(rotation[1], 0.0).round()}°',
          onChanged: (value) => _setTransformAxis('rotation', 1, value),
        ),
        _slider(
          keyName: 'three-d-doc-rot-z',
          label: 'Rotate Z',
          value: _num(rotation[2], 0.0),
          minimum: -180,
          maximum: 180,
          readout: '${_num(rotation[2], 0.0).round()}°',
          onChanged: (value) => _setTransformAxis('rotation', 2, value),
        ),
        _slider(
          keyName: 'three-d-doc-scale-x',
          label: 'Scale X',
          value: _num(scale[0], 1.0),
          minimum: 0.05,
          maximum: 20,
          onChanged: (value) => _setTransformAxis('scale', 0, value),
        ),
        _slider(
          keyName: 'three-d-doc-scale-y',
          label: 'Scale Y',
          value: _num(scale[1], 1.0),
          minimum: 0.05,
          maximum: 20,
          onChanged: (value) => _setTransformAxis('scale', 1, value),
        ),
        _slider(
          keyName: 'three-d-doc-scale-z',
          label: 'Scale Z',
          value: _num(scale[2], 1.0),
          minimum: 0.05,
          maximum: 20,
          onChanged: (value) => _setTransformAxis('scale', 2, value),
        ),
        SwitchListTile(
          key: const ValueKey('three-d-doc-visible'),
          dense: true,
          contentPadding: EdgeInsets.zero,
          title: const Text(
            'Visible',
            style: TextStyle(fontSize: OrType.tinySize),
          ),
          value: visible,
          onChanged: _busy
              ? null
              : (value) => setState(() => object['visible'] = value),
        ),
        TextFormField(
          key: ValueKey('three-d-doc-role-$_selectedId-$generation'),
          initialValue: role,
          enabled: !_busy,
          decoration: const InputDecoration(
            labelText: 'Semantic role (manifest component tag)',
            isDense: true,
          ),
          onChanged: (value) {
            if (value.trim().isEmpty) {
              object.remove('role');
            } else {
              object['role'] = value.trim();
            }
          },
        ),
        if (kind == 'model') ...[
          const SizedBox(height: OrSpacing.x1),
          Row(
            children: [
              Expanded(
                child: TextFormField(
                  key: ValueKey('three-d-doc-model-$_selectedId-$generation'),
                  initialValue: model,
                  enabled: !_busy,
                  decoration: const InputDecoration(
                    labelText: 'Model path (relative to scene)',
                    isDense: true,
                  ),
                  onChanged: (value) => setState(() => object['model'] = value.trim()),
                ),
              ),
              const SizedBox(width: OrSpacing.x1),
              OutlinedButton(
                key: const ValueKey('three-d-doc-pick-model'),
                onPressed: _busy ? null : _pickModel,
                child: const Text('Pick'),
              ),
            ],
          ),
          const SizedBox(height: OrSpacing.x1),
        ],
        if (geometry != null) ...[
          _sectionTitle('Geometry · ${
              geometry['type'] is String ? geometry['type'] : ''
          }'),
          _geometryControls(geometry),
          const SizedBox(height: OrSpacing.x1),
          TextField(
            key: ValueKey('three-d-doc-geometry-json-$_selectedId-$generation'),
            controller: _geometryController,
            maxLines: 3,
            style: const TextStyle(
              fontFamily: 'monospace',
              fontSize: OrType.tinySize,
            ),
            decoration: const InputDecoration(
              labelText: 'Geometry JSON (extrude, loft, sweep, boolean, ...)',
              isDense: true,
            ),
          ),
          Align(
            alignment: Alignment.centerLeft,
            child: TextButton(
              key: const ValueKey('three-d-doc-apply-geometry'),
              onPressed: _busy ? null : _applyGeometryJson,
              child: const Text('Apply geometry JSON'),
            ),
          ),
        ],
        _sectionTitle('Material'),
        _slider(
          keyName: 'three-d-doc-metallic',
          label: 'Metallic',
          value: _materialNumber('metallic', _num(object['metallic'], 0.0)),
          minimum: 0,
          maximum: 1,
          onChanged: (value) => _setMaterialNumber('metallic', value),
        ),
        _slider(
          keyName: 'three-d-doc-roughness',
          label: 'Roughness',
          value: _materialNumber('roughness', _num(object['roughness'], 0.5)),
          minimum: 0.01,
          maximum: 1,
          onChanged: (value) => _setMaterialNumber('roughness', value),
        ),
        _slider(
          keyName: 'three-d-doc-alpha',
          label: 'Alpha',
          value: _materialNumber('alpha', 1.0),
          minimum: 0,
          maximum: 1,
          onChanged: (value) => _setMaterialNumber('alpha', value),
        ),
        _slider(
          keyName: 'three-d-doc-emissive-strength',
          label: 'Emissive',
          value: _materialNumber('emissive_strength', 0.0),
          minimum: 0,
          maximum: 20,
          onChanged: (value) => _setMaterialNumber('emissive_strength', value),
        ),
        const SizedBox(height: OrSpacing.x1),
        SegmentedButton<String>(
          key: const ValueKey('three-d-doc-alpha-mode'),
          segments: const [
            ButtonSegment(value: 'opaque', label: Text('Opaque')),
            ButtonSegment(value: 'mask', label: Text('Mask')),
            ButtonSegment(value: 'blend', label: Text('Blend')),
          ],
          selected: {_alphaMode()},
          onSelectionChanged: _busy
              ? null
              : (values) => _setAlphaMode(values.first),
        ),
        const SizedBox(height: OrSpacing.x1),
        Wrap(
          spacing: OrSpacing.x1,
          runSpacing: OrSpacing.x1,
          children: [
            for (final option in _docColors)
              ChoiceChip(
                key: ValueKey(
                  'three-d-doc-color-${option.$1.toLowerCase()}',
                ),
                label: Text(option.$1),
                selected: _materialColorRgb() == option.$2,
                onSelected: _busy
                    ? null
                    : (_) => _setMaterialColor(option.$2),
              ),
          ],
        ),
        SwitchListTile(
          key: const ValueKey('three-d-doc-double-sided'),
          dense: true,
          contentPadding: EdgeInsets.zero,
          title: const Text(
            'Double sided',
            style: TextStyle(fontSize: OrType.tinySize),
          ),
          value:
              (_selected()?['material'] is Map<String, dynamic>) &&
              ((_selected()!['material'] as Map<String, dynamic>)['double_sided']
                      == true),
          onChanged: _busy
              ? null
              : (value) => _setMaterialBool('double_sided', value),
        ),
        SwitchListTile(
          key: const ValueKey('three-d-doc-unlit'),
          dense: true,
          contentPadding: EdgeInsets.zero,
          title: const Text(
            'Unlit',
            style: TextStyle(fontSize: OrType.tinySize),
          ),
          value:
              (_selected()?['material'] is Map<String, dynamic>) &&
              ((_selected()!['material'] as Map<String, dynamic>)['unlit'] ==
                  true),
          onChanged: _busy ? null : (value) => _setMaterialBool('unlit', value),
        ),
        TextFormField(
          key: ValueKey('three-d-doc-texture-base-$_selectedId-$generation'),
          initialValue: _textureValue('base_color_texture'),
          enabled: !_busy,
          decoration: const InputDecoration(
            labelText: 'Base colour texture (relative)',
            isDense: true,
          ),
          onChanged: (value) => _setTexture('base_color_texture', value),
        ),
        TextFormField(
          key: ValueKey('three-d-doc-texture-normal-$_selectedId-$generation'),
          initialValue: _textureValue('normal_texture'),
          enabled: !_busy,
          decoration: const InputDecoration(
            labelText: 'Normal texture',
            isDense: true,
          ),
          onChanged: (value) => _setTexture('normal_texture', value),
        ),
        TextFormField(
          key: ValueKey('three-d-doc-texture-emissive-$_selectedId-$generation'),
          initialValue: _textureValue('emissive_texture'),
          enabled: !_busy,
          decoration: const InputDecoration(
            labelText: 'Emissive texture',
            isDense: true,
          ),
          onChanged: (value) => _setTexture('emissive_texture', value),
        ),
        TextFormField(
          key: ValueKey('three-d-doc-texture-orm-$_selectedId-$generation'),
          initialValue: _textureValue('metallic_roughness_texture'),
          enabled: !_busy,
          decoration: const InputDecoration(
            labelText: 'ORM texture',
            isDense: true,
          ),
          onChanged: (value) =>
              _setTexture('metallic_roughness_texture', value),
        ),
        if (source is Map<String, dynamic> && source.isNotEmpty) ...[
          _sectionTitle('Source and licence'),
          Text(
            source.entries
                .map((entry) => '${entry.key}: ${entry.value}')
                .join('\n'),
            key: const ValueKey('three-d-doc-source'),
            style: const TextStyle(
              color: OrColors.textMuted,
              fontSize: OrType.tinySize,
              height: 1.35,
            ),
          ),
        ],
      ],
    );
  }

  Widget _environmentControls() {
    final sun = _envNumber('sun_intensity', 4.0);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _sectionTitle('Environment'),
        _slider(
          keyName: 'three-d-doc-env-sun',
          label: 'Sun power',
          value: sun,
          minimum: 0,
          maximum: 20,
          onChanged: (value) => _setEnvNumber('sun_intensity', value),
        ),
        _slider(
          keyName: 'three-d-doc-env-ambient',
          label: 'Ambient',
          value: _envNumber('ambient_intensity', 0.6),
          minimum: 0,
          maximum: 4,
          onChanged: (value) => _setEnvNumber('ambient_intensity', value),
        ),
        _slider(
          keyName: 'three-d-doc-env-exposure',
          label: 'Exposure',
          value: _envNumber('exposure', 1.0),
          minimum: 0.05,
          maximum: 4,
          onChanged: (value) => _setEnvNumber('exposure', value),
        ),
        _slider(
          keyName: 'three-d-doc-env-fog',
          label: 'Fog',
          value: _envNumber('fog_density', 0.0),
          minimum: 0,
          maximum: 0.05,
          decimals: 4,
          onChanged: (value) => _setEnvNumber('fog_density', value),
        ),
      ],
    );
  }

  Widget _cameraControls() {
    final camera = _camera();
    final keys = _keyframes();
    final first = _keyframe(0);
    final last = _keyframe(keys.length - 1);
    final startPosition = _vec3(first, 'position', [0.0, 2.0, 6.0]);
    final startTarget = _vec3(first, 'target', [0.0, 0.0, 0.0]);
    final endPosition = _vec3(last, 'position', [0.0, 2.0, 6.0]);
    final endTarget = _vec3(last, 'target', [0.0, 0.0, 0.0]);
    final projection = camera['projection'] == 'orthographic'
        ? 'orthographic'
        : 'perspective';
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _sectionTitle('Camera · ${keys.length} keyframe(s)'),
        Row(
          children: [
            Expanded(
              child: Text('Editing keyframe 0 and ${keys.length - 1}'),
            ),
            TextButton(
              key: const ValueKey('three-d-doc-add-keyframe'),
              onPressed: _busy ? null : _addKeyframe,
              child: const Text('Add key'),
            ),
            TextButton(
              key: const ValueKey('three-d-doc-remove-keyframe'),
              onPressed: _busy || keys.length <= 1 ? null : _removeKeyframe,
              child: const Text('Remove key'),
            ),
          ],
        ),
        SegmentedButton<String>(
          key: const ValueKey('three-d-doc-projection'),
          segments: const [
            ButtonSegment(value: 'perspective', label: Text('Perspective')),
            ButtonSegment(value: 'orthographic', label: Text('Orthographic')),
          ],
          selected: {projection},
          onSelectionChanged: _busy
              ? null
              : (values) => _setCameraProjection(values.first),
        ),
        const SizedBox(height: OrSpacing.x1),
        _slider(
          keyName: 'three-d-doc-fov',
          label: 'FOV',
          value: _num(camera['fov_degrees'], 40.0),
          minimum: 5,
          maximum: 150,
          readout: '${_num(camera['fov_degrees'], 40.0).round()}°',
          onChanged: (value) => _setCameraNumber('fov_degrees', value),
        ),
        _slider(
          keyName: 'three-d-doc-ortho-height',
          label: 'Ortho height',
          value: _num(camera['ortho_height'], 6.0),
          minimum: 0.5,
          maximum: 100,
          onChanged: (value) => _setCameraNumber('ortho_height', value),
        ),
        _slider(
          keyName: 'three-d-doc-cam-start-x',
          label: 'Start X',
          value: _num(startPosition[0], 0.0),
          minimum: -100,
          maximum: 100,
          onChanged: (value) => _setKeyframeAxis(0, 'position', 0, value),
        ),
        _slider(
          keyName: 'three-d-doc-cam-start-y',
          label: 'Start Y',
          value: _num(startPosition[1], 2.0),
          minimum: -100,
          maximum: 100,
          onChanged: (value) => _setKeyframeAxis(0, 'position', 1, value),
        ),
        _slider(
          keyName: 'three-d-doc-cam-start-z',
          label: 'Start Z',
          value: _num(startPosition[2], 6.0),
          minimum: -200,
          maximum: 200,
          onChanged: (value) => _setKeyframeAxis(0, 'position', 2, value),
        ),
        _slider(
          keyName: 'three-d-doc-cam-target-x',
          label: 'Target X',
          value: _num(startTarget[0], 0.0),
          minimum: -100,
          maximum: 100,
          onChanged: (value) => _setKeyframeAxis(0, 'target', 0, value),
        ),
        _slider(
          keyName: 'three-d-doc-cam-target-y',
          label: 'Target Y',
          value: _num(startTarget[1], 0.0),
          minimum: -100,
          maximum: 100,
          onChanged: (value) => _setKeyframeAxis(0, 'target', 1, value),
        ),
        _slider(
          keyName: 'three-d-doc-cam-target-z',
          label: 'Target Z',
          value: _num(startTarget[2], 0.0),
          minimum: -100,
          maximum: 100,
          onChanged: (value) => _setKeyframeAxis(0, 'target', 2, value),
        ),
        _slider(
          keyName: 'three-d-doc-cam-end-x',
          label: 'End X',
          value: _num(endPosition[0], 0.0),
          minimum: -100,
          maximum: 100,
          onChanged: (value) =>
              _setKeyframeAxis(keys.length - 1, 'position', 0, value),
        ),
        _slider(
          keyName: 'three-d-doc-cam-end-y',
          label: 'End Y',
          value: _num(endPosition[1], 2.0),
          minimum: -100,
          maximum: 100,
          onChanged: (value) =>
              _setKeyframeAxis(keys.length - 1, 'position', 1, value),
        ),
        _slider(
          keyName: 'three-d-doc-cam-end-z',
          label: 'End Z',
          value: _num(endPosition[2], 6.0),
          minimum: -200,
          maximum: 200,
          onChanged: (value) =>
              _setKeyframeAxis(keys.length - 1, 'position', 2, value),
        ),
        _slider(
          keyName: 'three-d-doc-cam-end-target-x',
          label: 'End target X',
          value: _num(endTarget[0], 0.0),
          minimum: -100,
          maximum: 100,
          onChanged: (value) =>
              _setKeyframeAxis(keys.length - 1, 'target', 0, value),
        ),
        _slider(
          keyName: 'three-d-doc-cam-end-target-y',
          label: 'End target Y',
          value: _num(endTarget[1], 0.0),
          minimum: -100,
          maximum: 100,
          onChanged: (value) =>
              _setKeyframeAxis(keys.length - 1, 'target', 1, value),
        ),
        _slider(
          keyName: 'three-d-doc-cam-end-target-z',
          label: 'End target Z',
          value: _num(endTarget[2], 0.0),
          minimum: -100,
          maximum: 100,
          onChanged: (value) =>
              _setKeyframeAxis(keys.length - 1, 'target', 2, value),
        ),
      ],
    );
  }

  Future<void> _pickModel() async {
    final pick = widget.pickModel;
    if (pick == null) {
      setState(() => _error = 'This window has no model file picker.');
      return;
    }
    final path = await pick();
    if (!mounted || path == null || path.isEmpty) return;
    final node = _node(_selectedId);
    if (node == null) return;
    final parts = path.replaceAll('\\', '/').split('/');
    setState(() {
      node.object['model'] = parts.isEmpty ? path : parts.last;
      _fieldGeneration += 1;
      _done =
          'Selected ${parts.last}. Keep the model (and its dependencies) in the project folder before adding the scene.';
    });
  }

  @override
  Widget build(BuildContext context) {
    final nodes = _flatNodes();
    final selected = _selected();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (_preview != null)
          AspectRatio(
            aspectRatio: 16 / 9,
            child: ClipRRect(
              borderRadius: BorderRadius.circular(8),
              child: Image.memory(
                _preview!,
                key: const ValueKey('three-d-doc-preview'),
                fit: BoxFit.cover,
                gaplessPlayback: true,
              ),
            ),
          )
        else
          Container(
            key: const ValueKey('three-d-doc-placeholder'),
            padding: const EdgeInsets.all(OrSpacing.x2),
            decoration: BoxDecoration(
              color: OrColors.backgroundRecessed,
              borderRadius: BorderRadius.circular(8),
              border: Border.all(color: OrColors.border),
            ),
            child: const Text(
              'Edit the scene document directly: select any object in the '
              'hierarchy, change its transform, geometry or material, then '
              'preview real frames from several angles before adding it.',
              style: TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
                height: 1.35,
              ),
            ),
          ),
        const SizedBox(height: OrSpacing.x1),
        Row(
          children: [
            Expanded(
              child: DropdownButtonFormField<String>(
                key: const ValueKey('three-d-doc-view'),
                initialValue: _view,
                isExpanded: true,
                decoration: const InputDecoration(
                  labelText: 'Preview view',
                  isDense: true,
                ),
                items: [
                  for (final entry in _docViews.entries)
                    DropdownMenuItem(
                      value: entry.key,
                      child: Text(entry.value),
                    ),
                ],
                onChanged: _busy
                    ? null
                    : (value) {
                        if (value != null) setState(() => _view = value);
                      },
              ),
            ),
            const SizedBox(width: OrSpacing.x1),
            OutlinedButton(
              key: const ValueKey('three-d-doc-preview-button'),
              onPressed: _busy ? null : _previewDocument,
              child: const Text('Preview'),
            ),
          ],
        ),
        _slider(
          keyName: 'three-d-doc-time',
          label: 'Time',
          value: _timeMs,
          minimum: 0,
          maximum: 60000,
          readout: '${(_timeMs / 1000).toStringAsFixed(1)}s',
          onChanged: (value) => setState(() => _timeMs = value),
        ),
        if (_issues.isNotEmpty) ...[
          const SizedBox(height: OrSpacing.x1),
          for (final issue in _issues)
            Padding(
              padding: const EdgeInsets.only(bottom: 2.0),
              child: Text(
                '${issue.error ? 'error' : 'warning'} ${issue.code}: '
                '${issue.message}',
                key: ValueKey('three-d-doc-issue-${issue.code}'),
                style: TextStyle(
                  color: issue.error ? OrColors.danger : OrColors.textMuted,
                  fontSize: OrType.tinySize,
                  height: 1.3,
                ),
              ),
            ),
        ],
        _sectionTitle('Hierarchy · ${nodes.length} object(s)'),
        if (nodes.isEmpty)
          const Text(
            'No objects yet. Add one below.',
            style: TextStyle(color: OrColors.textMuted, fontSize: OrType.tinySize),
          )
        else
          Column(
            children: [
              for (final node in nodes)
                InkWell(
                  key: ValueKey('three-d-doc-object-${node.id}'),
                  onTap: _busy ? null : () => _select(node.id),
                  child: Container(
                    padding: EdgeInsets.only(
                      left: OrSpacing.x1 + node.depth * 12.0,
                      top: 6,
                      bottom: 6,
                      right: OrSpacing.x1,
                    ),
                    color: _selectedId == node.id
                        ? OrColors.backgroundRecessed
                        : Colors.transparent,
                    child: Row(
                      children: [
                        Icon(
                          node.object['kind'] == 'group'
                              ? Icons.folder_outlined
                              : Icons.view_in_ar_outlined,
                          size: 14,
                          color: OrColors.textMuted,
                        ),
                        const SizedBox(width: OrSpacing.x1),
                        Expanded(
                          child: Text(
                            '${node.id} · ${node.object['kind'] ?? ''}'
                            '${node.object['role'] is String ? ' · ${node.object['role']}' : ''}',
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: const TextStyle(
                              color: OrColors.textSecondary,
                              fontSize: OrType.tinySize,
                            ),
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
            ],
          ),
        const SizedBox(height: OrSpacing.x1),
        Row(
          children: [
            Expanded(
              child: DropdownButtonFormField<String>(
                key: const ValueKey('three-d-doc-add-kind'),
                initialValue: _newKind,
                isExpanded: true,
                decoration: const InputDecoration(
                  labelText: 'New object',
                  isDense: true,
                ),
                items: [
                  for (final kind in _docKinds)
                    DropdownMenuItem(value: kind, child: Text(kind)),
                ],
                onChanged: _busy
                    ? null
                    : (value) {
                        if (value != null) setState(() => _newKind = value);
                      },
              ),
            ),
            const SizedBox(width: OrSpacing.x1),
            FilledButton(
              key: const ValueKey('three-d-doc-add-object'),
              onPressed: _busy ? null : () => _addObject(asChild: false),
              child: const Text('Add'),
            ),
          ],
        ),
        Wrap(
          spacing: OrSpacing.x1,
          runSpacing: OrSpacing.x1,
          children: [
            OutlinedButton(
              key: const ValueKey('three-d-doc-add-child'),
              onPressed: _busy || selected == null
                  ? null
                  : () => _addObject(asChild: true),
              child: const Text('Add child'),
            ),
            OutlinedButton(
              key: const ValueKey('three-d-doc-duplicate'),
              onPressed: _busy || selected == null ? null : _duplicateSelected,
              child: const Text('Duplicate'),
            ),
            OutlinedButton(
              key: const ValueKey('three-d-doc-group'),
              onPressed: _busy || selected == null ? null : _groupSelected,
              child: const Text('Group'),
            ),
            OutlinedButton(
              key: const ValueKey('three-d-doc-delete'),
              onPressed: _busy || selected == null ? null : _deleteSelected,
              child: const Text('Delete'),
            ),
          ],
        ),
        _objectEditor(),
        _environmentControls(),
        _cameraControls(),
        const SizedBox(height: OrSpacing.x2),
        Wrap(
          spacing: OrSpacing.x1,
          runSpacing: OrSpacing.x1,
          children: [
            OutlinedButton(
              key: const ValueKey('three-d-doc-validate'),
              onPressed: _busy ? null : _validateDocument,
              child: const Text('Validate scene'),
            ),
            OutlinedButton(
              key: const ValueKey('three-d-doc-add'),
              onPressed: _busy ? null : _addDocument,
              child: const Text('Add scene'),
            ),
            if (_mediaId != null)
              OutlinedButton(
                key: const ValueKey('three-d-doc-update'),
                onPressed: _busy ? null : _updateDocument,
                child: const Text('Update linked scene'),
              ),
          ],
        ),
        const SizedBox(height: OrSpacing.x1),
        ExpansionTile(
          key: const ValueKey('three-d-doc-json-panel'),
          tilePadding: EdgeInsets.zero,
          title: const Text(
            'Scene JSON (paste or inspect)',
            style: TextStyle(fontSize: OrType.tinySize),
          ),
          children: [
            TextField(
              key: const ValueKey('three-d-doc-json'),
              controller: _jsonController,
              maxLines: 8,
              style: const TextStyle(
                fontFamily: 'monospace',
                fontSize: OrType.tinySize,
              ),
              decoration: const InputDecoration(
                labelText: 'or.scene3d/1 JSON',
                isDense: true,
              ),
            ),
            Row(
              children: [
                TextButton(
                  key: const ValueKey('three-d-doc-load-json'),
                  onPressed: _busy ? null : _loadJson,
                  child: const Text('Load JSON'),
                ),
                TextButton(
                  key: const ValueKey('three-d-doc-refresh-json'),
                  onPressed: _busy
                      ? null
                      : () => setState(() {
                          _jsonController.text =
                              const JsonEncoder.withIndent('  ')
                                  .convert(_document);
                        }),
                  child: const Text('Refresh JSON'),
                ),
              ],
            ),
          ],
        ),
        if (_busy) ...[
          const SizedBox(height: OrSpacing.x1),
          const LinearProgressIndicator(),
        ],
        if (_status != null) ...[
          const SizedBox(height: OrSpacing.x1),
          Text(
            _status!,
            key: const ValueKey('three-d-doc-status'),
            style: const TextStyle(
              color: OrColors.textSecondary,
              fontSize: OrType.tinySize,
            ),
          ),
        ],
        if (_done != null) ...[
          const SizedBox(height: OrSpacing.x1),
          Text(
            _done!,
            key: const ValueKey('three-d-doc-done'),
            style: const TextStyle(
              color: OrColors.success,
              fontSize: OrType.metadataCompactSize,
            ),
          ),
        ],
        if (_error != null) ...[
          const SizedBox(height: OrSpacing.x1),
          const OrBadge('Failed', color: OrColors.danger),
          Text(
            _error!,
            key: const ValueKey('three-d-doc-error'),
            style: const TextStyle(
              color: OrColors.danger,
              fontSize: OrType.tinySize,
              height: 1.35,
            ),
          ),
        ],
      ],
    );
  }
}
