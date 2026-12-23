import 'dart:async';
import 'dart:convert';
import 'dart:math' as math;
import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../widgets/or_widgets.dart';
import 'editor_panel_header.dart';
import 'three_d_model.dart';
import 'three_d_scene_service.dart';
import 'three_d_document_panel.dart';
import 'three_d_viewport.dart';

const _shapes = ['cube', 'sphere', 'torus'];
const _motions = {
  'turntable': 'Turntable',
  'spin': 'Spin (animation)',
  'pulse': 'Pulse (animation)',
  'wave': 'Wave (animation)',
};
const _colors = [
  ('Blue', 0x3B82F6),
  ('Coral', 0xFB7185),
  ('Amber', 0xF59E0B),
  ('Emerald', 0x10B981),
  ('Violet', 0x8B5CF6),
  ('Silver', 0xE5E7EB),
];

/// Creates a Three.js scene or runs a model file through the host renderer and
/// places the finished clip on the timeline.
class ThreeDPanel extends StatefulWidget {
  const ThreeDPanel({
    super.key,
    required this.service,
    required this.projectPath,
    required this.onImportOutput,
    this.pickModel,
    this.onPreviewScene,
    this.onAddScene,
    this.onUpdateScene,
  });

  final ThreeDSceneService service;
  final String projectPath;
  final Future<void> Function(String path) onImportOutput;
  final Future<String?> Function()? pickModel;
  final Future<Uint8List> Function(
    String sceneJson,
    int timeMs,
    int width,
    int height,
  )?
  onPreviewScene;
  final Future<String?> Function(String sceneJson)? onAddScene;
  final Future<void> Function(String mediaId, String sceneJson)? onUpdateScene;

  @override
  State<ThreeDPanel> createState() => _ThreeDPanelState();
}

class _ThreeDPanelState extends State<ThreeDPanel> {
  String _mode = 'native';
  bool get _useModel => _mode == 'model';
  bool get _native => _mode == 'native';
  bool get _isScene => _mode == 'scene';
  final TextEditingController _sceneModel = TextEditingController();
  Uint8List? _scenePreview;
  double _sceneTimeMs = 4000;
  double _sceneSun = 0.155;
  int _sceneColor = 0x780809;
  ThreeDTransform _nativeObject = const ThreeDTransform(
    x: 1.6,
    y: 0.78,
    rotationY: 180,
    scale: 1.85,
  );
  double _nativeMetallic = 0.70;
  double _nativeRoughness = 0.28;
  double _nativeSpeed = 7.5;
  double _nativeSunIntensity = 5.2;
  double _nativeAmbientIntensity = 0.36;
  double _nativeExposure = 1.08;
  double _nativeFogDensity = 0.0015;
  double _nativeCameraStartX = -8.0;
  double _nativeCameraStartY = 1.28;
  double _nativeCameraStartZ = 1.15;
  double _nativeCameraEndX = -2.1;
  double _nativeCameraEndY = 2.25;
  double _nativeCameraEndZ = 7.6;
  double _nativeFovStart = 30.0;
  double _nativeFovEnd = 41.0;
  String? _sceneMediaId;
  String _shape = 'cube';
  int _color = 0x3B82F6;
  String _motion = 'turntable';
  final TextEditingController _model = TextEditingController();
  bool _busy = false;
  String? _jobTool;
  ThreeDRenderState? _state;
  String? _error;
  String? _done;
  Timer? _poll;
  ThreeDTransform _transform = ThreeDTransform.identity;
  ThreeDCamera _camera = ThreeDCamera.initial;
  ThreeDSelection _selection = ThreeDSelection.object;

  @override
  void dispose() {
    _poll?.cancel();
    _model.dispose();
    _sceneModel.dispose();
    super.dispose();
  }

  double _shapeRadius(String shape) => switch (shape) {
    'cube' => 1.75,
    'sphere' => 1.15,
    _ => 1.35,
  };

  void _frameObject() {
    setState(() {
      _camera = ThreeDCamera.framing(
        x: _transform.x,
        y: _transform.y,
        z: _transform.z,
        radius: _shapeRadius(_shape) * math.max(_transform.scale, 0.4),
      );
    });
  }

  void _resetCamera() {
    setState(() {
      _camera = ThreeDCamera.initial.copyWith(
        targetX: _transform.x,
        targetY: _transform.y,
        targetZ: _transform.z,
      );
    });
  }

  Widget _sliderRow({
    required String keyName,
    required String label,
    required double value,
    required double minimum,
    required double maximum,
    required String readout,
    required ValueChanged<double> onChanged,
  }) {
    final clamped = value.clamp(minimum, maximum).toDouble();
    return Row(
      children: [
        SizedBox(
          width: 72,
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
            value: readout,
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
          width: 46,
          child: Text(
            readout,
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

  Widget _objectControls() {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            const Expanded(
              child: Text(
                'Object transform',
                style: TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
            TextButton(
              key: const ValueKey('three-d-reset-object'),
              onPressed: _busy
                  ? null
                  : () => setState(() => _transform = ThreeDTransform.identity),
              style: TextButton.styleFrom(
                visualDensity: VisualDensity.compact,
                minimumSize: Size.zero,
              ),
              child: const Text('Reset object'),
            ),
          ],
        ),
        _sliderRow(
          keyName: 'three-d-pos-x',
          label: 'Position X',
          value: _transform.x,
          minimum: -3,
          maximum: 3,
          readout: _transform.x.toStringAsFixed(2),
          onChanged: (value) =>
              setState(() => _transform = _transform.copyWith(x: value)),
        ),
        _sliderRow(
          keyName: 'three-d-pos-y',
          label: 'Position Y',
          value: _transform.y,
          minimum: -3,
          maximum: 3,
          readout: _transform.y.toStringAsFixed(2),
          onChanged: (value) =>
              setState(() => _transform = _transform.copyWith(y: value)),
        ),
        _sliderRow(
          keyName: 'three-d-pos-z',
          label: 'Position Z',
          value: _transform.z,
          minimum: -3,
          maximum: 3,
          readout: _transform.z.toStringAsFixed(2),
          onChanged: (value) =>
              setState(() => _transform = _transform.copyWith(z: value)),
        ),
        _sliderRow(
          keyName: 'three-d-rot-x',
          label: 'Rotate X',
          value: _transform.rotationX,
          minimum: -180,
          maximum: 180,
          readout: '${_transform.rotationX.round()}°',
          onChanged: (value) => setState(
            () => _transform = _transform.copyWith(rotationX: value),
          ),
        ),
        _sliderRow(
          keyName: 'three-d-rot-y',
          label: 'Rotate Y',
          value: _transform.rotationY,
          minimum: -180,
          maximum: 180,
          readout: '${_transform.rotationY.round()}°',
          onChanged: (value) => setState(
            () => _transform = _transform.copyWith(rotationY: value),
          ),
        ),
        _sliderRow(
          keyName: 'three-d-rot-z',
          label: 'Rotate Z',
          value: _transform.rotationZ,
          minimum: -180,
          maximum: 180,
          readout: '${_transform.rotationZ.round()}°',
          onChanged: (value) => setState(
            () => _transform = _transform.copyWith(rotationZ: value),
          ),
        ),
        _sliderRow(
          keyName: 'three-d-scale',
          label: 'Scale',
          value: _transform.scale,
          minimum: 0.3,
          maximum: 3,
          readout: _transform.scale.toStringAsFixed(2),
          onChanged: (value) =>
              setState(() => _transform = _transform.copyWith(scale: value)),
        ),
      ],
    );
  }

  Widget _cameraControls() {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            const Expanded(
              child: Text(
                'Camera',
                style: TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
            TextButton(
              key: const ValueKey('three-d-frame-object'),
              onPressed: _busy ? null : _frameObject,
              style: TextButton.styleFrom(
                visualDensity: VisualDensity.compact,
                minimumSize: Size.zero,
              ),
              child: const Text('Frame object'),
            ),
            TextButton(
              key: const ValueKey('three-d-reset-camera'),
              onPressed: _busy ? null : _resetCamera,
              style: TextButton.styleFrom(
                visualDensity: VisualDensity.compact,
                minimumSize: Size.zero,
              ),
              child: const Text('Reset camera'),
            ),
          ],
        ),
        _sliderRow(
          keyName: 'three-d-cam-azimuth',
          label: 'Azimuth',
          value: _camera.azimuth,
          minimum: -180,
          maximum: 180,
          readout: '${_camera.azimuth.round()}°',
          onChanged: (value) =>
              setState(() => _camera = _camera.copyWith(azimuth: value)),
        ),
        _sliderRow(
          keyName: 'three-d-cam-elevation',
          label: 'Elevation',
          value: _camera.elevation,
          minimum: -85,
          maximum: 85,
          readout: '${_camera.elevation.round()}°',
          onChanged: (value) =>
              setState(() => _camera = _camera.copyWith(elevation: value)),
        ),
        _sliderRow(
          keyName: 'three-d-cam-distance',
          label: 'Distance',
          value: _camera.distance,
          minimum: 1.2,
          maximum: 15,
          readout: _camera.distance.toStringAsFixed(1),
          onChanged: (value) =>
              setState(() => _camera = _camera.copyWith(distance: value)),
        ),
        _sliderRow(
          keyName: 'three-d-cam-fov',
          label: 'Field of view',
          value: _camera.fov,
          minimum: 20,
          maximum: 80,
          readout: '${_camera.fov.round()}°',
          onChanged: (value) =>
              setState(() => _camera = _camera.copyWith(fov: value)),
        ),
        _sliderRow(
          keyName: 'three-d-cam-target-x',
          label: 'Target X',
          value: _camera.targetX,
          minimum: -3,
          maximum: 3,
          readout: _camera.targetX.toStringAsFixed(2),
          onChanged: (value) =>
              setState(() => _camera = _camera.copyWith(targetX: value)),
        ),
        _sliderRow(
          keyName: 'three-d-cam-target-y',
          label: 'Target Y',
          value: _camera.targetY,
          minimum: -3,
          maximum: 3,
          readout: _camera.targetY.toStringAsFixed(2),
          onChanged: (value) =>
              setState(() => _camera = _camera.copyWith(targetY: value)),
        ),
        _sliderRow(
          keyName: 'three-d-cam-target-z',
          label: 'Target Z',
          value: _camera.targetZ,
          minimum: -3,
          maximum: 3,
          readout: _camera.targetZ.toStringAsFixed(2),
          onChanged: (value) =>
              setState(() => _camera = _camera.copyWith(targetZ: value)),
        ),
      ],
    );
  }

  Future<void> _pickModel() async {
    final pick = widget.pickModel;
    if (pick == null) {
      setState(
        () => _error = 'This window has no file picker for a model file.',
      );
      return;
    }
    final path = await pick();
    if (path == null || path.isEmpty || !mounted) return;
    setState(() {
      _mode = 'model';
      _model.text = path;
    });
  }

  void _resetNativeScene() {
    setState(() {
      _sceneModel.clear();
      _sceneTimeMs = 4000;
      _sceneSun = 0.155;
      _sceneColor = 0x780809;
      _nativeObject = const ThreeDTransform(
        x: 1.6,
        y: 0.78,
        rotationY: 180,
        scale: 1.85,
      );
      _nativeMetallic = 0.70;
      _nativeRoughness = 0.28;
      _nativeSpeed = 7.5;
      _nativeSunIntensity = 5.2;
      _nativeAmbientIntensity = 0.36;
      _nativeExposure = 1.08;
      _nativeFogDensity = 0.0015;
      _nativeCameraStartX = -8.0;
      _nativeCameraStartY = 1.28;
      _nativeCameraStartZ = 1.15;
      _nativeCameraEndX = -2.1;
      _nativeCameraEndY = 2.25;
      _nativeCameraEndZ = 7.6;
      _nativeFovStart = 30.0;
      _nativeFovEnd = 41.0;
    });
  }

  String _sceneJson() {
    final channel = ((_sceneColor >> 16) & 0xFF) / 255.0;
    final green = ((_sceneColor >> 8) & 0xFF) / 255.0;
    final blue = (_sceneColor & 0xFF) / 255.0;
    final model = _sceneModel.text.trim();
    final object = _nativeObject;
    double lerp(double from, double to, double t) => from + (to - from) * t;
    final car = <String, Object?>{
      'id': 'car',
      'kind': model.isEmpty ? 'car' : 'model',
      if (model.isNotEmpty) 'model': model,
      'transform': {
        'position': [object.x, object.y, object.z],
        'rotation': [object.rotationX, object.rotationY, object.rotationZ],
        'scale': [object.scale, object.scale, object.scale],
      },
      'color': [channel, green, blue],
      'metallic': _nativeMetallic,
      'roughness': _nativeRoughness,
      'motion': {
        'kind': 'drive',
        'speed': _nativeSpeed,
        'distance': 0.0,
        'axis': [0.0, 0.0, -1.0],
        'loop_motion': false,
      },
      'params': <String, Object?>{},
    };
    final document = <String, Object?>{
      'format': 'or.scene3d/1',
      'name': 'Sunset drive',
      'width': 1920,
      'height': 1080,
      'fps': 30,
      'duration_ms': 8000,
      'environment': {
        'sky_top': [0.030, 0.025, 0.120],
        'sky_horizon': [1.05, 0.30, 0.08],
        'ground_color': [0.060, 0.040, 0.050],
        'sun_direction': [-0.24, _sceneSun, -1.0],
        'sun_color': [1.0, 0.52, 0.20],
        'sun_intensity': _nativeSunIntensity,
        'ambient_intensity': _nativeAmbientIntensity,
        'fog_color': [0.56, 0.20, 0.16],
        'fog_density': _nativeFogDensity,
        'exposure': _nativeExposure,
      },
      'camera': {
        'fov_degrees': _nativeFovStart,
        'near': 0.1,
        'far': 2000.0,
        'keyframes': [
          {
            'at_ms': 0,
            'position': [
              _nativeCameraStartX,
              _nativeCameraStartY,
              _nativeCameraStartZ,
            ],
            'target': [0.0, 0.72, 0.0],
            'fov_degrees': _nativeFovStart,
            'easing': 'ease_in_out',
          },
          {
            'at_ms': 3200,
            'position': [
              lerp(_nativeCameraStartX, _nativeCameraEndX, 0.4),
              lerp(_nativeCameraStartY, _nativeCameraEndY, 0.4),
              lerp(_nativeCameraStartZ, _nativeCameraEndZ, 0.4),
            ],
            'target': [0.06, 0.756, -0.64],
            'fov_degrees': lerp(_nativeFovStart, _nativeFovEnd, 0.4),
            'easing': 'ease_in_out',
          },
          {
            'at_ms': 8000,
            'position': [
              _nativeCameraEndX,
              _nativeCameraEndY,
              _nativeCameraEndZ,
            ],
            'target': [0.15, 0.78, -1.6],
            'fov_degrees': _nativeFovEnd,
            'easing': 'linear',
          },
        ],
      },
      'objects': [
        {
          'id': 'road',
          'kind': 'road',
          'transform': {
            'position': [0.0, 0.0, 0.0],
            'rotation': [0.0, 0.0, 0.0],
            'scale': [1.0, 1.0, 1.0],
          },
          'color': [0.085, 0.085, 0.10],
          'metallic': 0.0,
          'roughness': 0.86,
          'params': {'width': 15.0, 'length': 360.0, 'lanes': 2.0},
        },
        car,
        {
          'id': 'scenery',
          'kind': 'scenery',
          'transform': {
            'position': [0.0, 0.0, 0.0],
            'rotation': [0.0, 0.0, 0.0],
            'scale': [1.0, 1.0, 1.0],
          },
          'color': [0.16, 0.10, 0.12],
          'metallic': 0.0,
          'roughness': 0.9,
          'params': {'trees': 36.0, 'buildings': 10.0, 'seed': 7.0},
        },
      ],
    };
    return jsonEncode(document);
  }

  Future<void> _previewNativeScene() async {
    final preview = widget.onPreviewScene;
    if (preview == null) {
      setState(() => _error = 'This window cannot render a 3D preview.');
      return;
    }
    setState(() {
      _busy = true;
      _error = null;
      _done = null;
    });
    try {
      final bytes = await preview(_sceneJson(), _sceneTimeMs.round(), 640, 360);
      if (!mounted) return;
      setState(() {
        _scenePreview = bytes;
        _busy = false;
        _done = 'Previewed the real native renderer output.';
      });
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _error = '$error';
      });
    }
  }

  Future<void> _addNativeScene() async {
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
      final mediaId = await add(_sceneJson());
      if (!mounted) return;
      setState(() {
        _sceneMediaId = mediaId;
        _busy = false;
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

  Future<void> _updateNativeScene() async {
    final update = widget.onUpdateScene;
    final mediaId = _sceneMediaId;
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
      await update(mediaId, _sceneJson());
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

  Widget _nativeControls() {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (_scenePreview != null)
          AspectRatio(
            aspectRatio: 16 / 9,
            child: ClipRRect(
              borderRadius: BorderRadius.circular(8),
              child: Image.memory(
                _scenePreview!,
                key: const ValueKey('three-d-native-preview'),
                fit: BoxFit.cover,
                gaplessPlayback: true,
              ),
            ),
          )
        else
          Container(
            key: const ValueKey('three-d-native-placeholder'),
            padding: const EdgeInsets.all(OrSpacing.x2),
            decoration: BoxDecoration(
              color: OrColors.backgroundRecessed,
              borderRadius: BorderRadius.circular(8),
              border: Border.all(color: OrColors.border),
            ),
            child: const Text(
              'The preview is a real frame rendered by OR\'s native 3D '
              'renderer (car, sunset road, scenery, lighting, shadows and '
              'camera reveal). Add the scene as a live clip and edit it later.',
              style: TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
                height: 1.35,
              ),
            ),
          ),
        const SizedBox(height: OrSpacing.x2),
        TextField(
          key: const ValueKey('three-d-native-model'),
          controller: _sceneModel,
          enabled: !_busy,
          decoration: const InputDecoration(
            labelText: 'Model file beside project (optional .glb)',
            isDense: true,
          ),
        ),
        const SizedBox(height: OrSpacing.x1),
        _sliderRow(
          keyName: 'three-d-native-time',
          label: 'Time',
          value: _sceneTimeMs,
          minimum: 0,
          maximum: 8000,
          readout: '${(_sceneTimeMs / 1000).toStringAsFixed(1)}s',
          onChanged: (value) => setState(() => _sceneTimeMs = value),
        ),
        Row(
          children: [
            const Expanded(
              child: Text(
                'Object and material',
                style: TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
            TextButton(
              key: const ValueKey('three-d-native-reset'),
              onPressed: _busy ? null : _resetNativeScene,
              style: TextButton.styleFrom(
                visualDensity: VisualDensity.compact,
                minimumSize: Size.zero,
              ),
              child: const Text('Reset scene'),
            ),
          ],
        ),
        _sliderRow(
          keyName: 'three-d-native-pos-x',
          label: 'Pos X',
          value: _nativeObject.x,
          minimum: -10,
          maximum: 10,
          readout: _nativeObject.x.toStringAsFixed(2),
          onChanged: (value) =>
              setState(() => _nativeObject = _nativeObject.copyWith(x: value)),
        ),
        _sliderRow(
          keyName: 'three-d-native-pos-y',
          label: 'Pos Y',
          value: _nativeObject.y,
          minimum: -5,
          maximum: 10,
          readout: _nativeObject.y.toStringAsFixed(2),
          onChanged: (value) =>
              setState(() => _nativeObject = _nativeObject.copyWith(y: value)),
        ),
        _sliderRow(
          keyName: 'three-d-native-pos-z',
          label: 'Pos Z',
          value: _nativeObject.z,
          minimum: -10,
          maximum: 10,
          readout: _nativeObject.z.toStringAsFixed(2),
          onChanged: (value) =>
              setState(() => _nativeObject = _nativeObject.copyWith(z: value)),
        ),
        _sliderRow(
          keyName: 'three-d-native-rot-y',
          label: 'Rotate Y',
          value: _nativeObject.rotationY,
          minimum: -180,
          maximum: 180,
          readout: '${_nativeObject.rotationY.round()}°',
          onChanged: (value) => setState(
            () => _nativeObject = _nativeObject.copyWith(rotationY: value),
          ),
        ),
        _sliderRow(
          keyName: 'three-d-native-scale',
          label: 'Scale',
          value: _nativeObject.scale,
          minimum: 0.3,
          maximum: 4,
          readout: _nativeObject.scale.toStringAsFixed(2),
          onChanged: (value) => setState(
            () => _nativeObject = _nativeObject.copyWith(scale: value),
          ),
        ),
        _sliderRow(
          keyName: 'three-d-native-metallic',
          label: 'Metallic',
          value: _nativeMetallic,
          minimum: 0,
          maximum: 1,
          readout: _nativeMetallic.toStringAsFixed(2),
          onChanged: (value) => setState(() => _nativeMetallic = value),
        ),
        _sliderRow(
          keyName: 'three-d-native-roughness',
          label: 'Roughness',
          value: _nativeRoughness,
          minimum: 0.05,
          maximum: 1,
          readout: _nativeRoughness.toStringAsFixed(2),
          onChanged: (value) => setState(() => _nativeRoughness = value),
        ),
        _sliderRow(
          keyName: 'three-d-native-speed',
          label: 'Motion',
          value: _nativeSpeed,
          minimum: 0,
          maximum: 30,
          readout: _nativeSpeed.toStringAsFixed(1),
          onChanged: (value) => setState(() => _nativeSpeed = value),
        ),
        const SizedBox(height: OrSpacing.x1),
        Text(
          'Light and atmosphere',
          style: TextStyle(
            color: OrColors.textMuted,
            fontSize: OrType.tinySize,
            fontWeight: FontWeight.w600,
          ),
        ),
        _sliderRow(
          keyName: 'three-d-native-sun',
          label: 'Sun height',
          value: _sceneSun,
          minimum: 0.05,
          maximum: 0.50,
          readout: _sceneSun.toStringAsFixed(2),
          onChanged: (value) => setState(() => _sceneSun = value),
        ),
        _sliderRow(
          keyName: 'three-d-native-sun-intensity',
          label: 'Sun power',
          value: _nativeSunIntensity,
          minimum: 0,
          maximum: 10,
          readout: _nativeSunIntensity.toStringAsFixed(2),
          onChanged: (value) => setState(() => _nativeSunIntensity = value),
        ),
        _sliderRow(
          keyName: 'three-d-native-ambient',
          label: 'Ambient',
          value: _nativeAmbientIntensity,
          minimum: 0,
          maximum: 3,
          readout: _nativeAmbientIntensity.toStringAsFixed(2),
          onChanged: (value) => setState(() => _nativeAmbientIntensity = value),
        ),
        _sliderRow(
          keyName: 'three-d-native-exposure',
          label: 'Exposure',
          value: _nativeExposure,
          minimum: 0.3,
          maximum: 3,
          readout: _nativeExposure.toStringAsFixed(2),
          onChanged: (value) => setState(() => _nativeExposure = value),
        ),
        _sliderRow(
          keyName: 'three-d-native-fog',
          label: 'Fog',
          value: _nativeFogDensity,
          minimum: 0,
          maximum: 0.01,
          readout: _nativeFogDensity.toStringAsFixed(4),
          onChanged: (value) => setState(() => _nativeFogDensity = value),
        ),
        const SizedBox(height: OrSpacing.x1),
        Text(
          'Camera keyframes (0 s to 8 s)',
          style: TextStyle(
            color: OrColors.textMuted,
            fontSize: OrType.tinySize,
            fontWeight: FontWeight.w600,
          ),
        ),
        _sliderRow(
          keyName: 'three-d-native-cam-start-x',
          label: 'Start X',
          value: _nativeCameraStartX,
          minimum: -20,
          maximum: 20,
          readout: _nativeCameraStartX.toStringAsFixed(2),
          onChanged: (value) => setState(() => _nativeCameraStartX = value),
        ),
        _sliderRow(
          keyName: 'three-d-native-cam-start-y',
          label: 'Start Y',
          value: _nativeCameraStartY,
          minimum: 0.1,
          maximum: 15,
          readout: _nativeCameraStartY.toStringAsFixed(2),
          onChanged: (value) => setState(() => _nativeCameraStartY = value),
        ),
        _sliderRow(
          keyName: 'three-d-native-cam-start-z',
          label: 'Start Z',
          value: _nativeCameraStartZ,
          minimum: -20,
          maximum: 20,
          readout: _nativeCameraStartZ.toStringAsFixed(2),
          onChanged: (value) => setState(() => _nativeCameraStartZ = value),
        ),
        _sliderRow(
          keyName: 'three-d-native-cam-end-x',
          label: 'End X',
          value: _nativeCameraEndX,
          minimum: -20,
          maximum: 20,
          readout: _nativeCameraEndX.toStringAsFixed(2),
          onChanged: (value) => setState(() => _nativeCameraEndX = value),
        ),
        _sliderRow(
          keyName: 'three-d-native-cam-end-y',
          label: 'End Y',
          value: _nativeCameraEndY,
          minimum: 0.1,
          maximum: 15,
          readout: _nativeCameraEndY.toStringAsFixed(2),
          onChanged: (value) => setState(() => _nativeCameraEndY = value),
        ),
        _sliderRow(
          keyName: 'three-d-native-cam-end-z',
          label: 'End Z',
          value: _nativeCameraEndZ,
          minimum: -20,
          maximum: 20,
          readout: _nativeCameraEndZ.toStringAsFixed(2),
          onChanged: (value) => setState(() => _nativeCameraEndZ = value),
        ),
        _sliderRow(
          keyName: 'three-d-native-fov-start',
          label: 'Start FOV',
          value: _nativeFovStart,
          minimum: 15,
          maximum: 90,
          readout: '${_nativeFovStart.round()}°',
          onChanged: (value) => setState(() => _nativeFovStart = value),
        ),
        _sliderRow(
          keyName: 'three-d-native-fov-end',
          label: 'End FOV',
          value: _nativeFovEnd,
          minimum: 15,
          maximum: 90,
          readout: '${_nativeFovEnd.round()}°',
          onChanged: (value) => setState(() => _nativeFovEnd = value),
        ),
        Text(
          'Car colour',
          style: TextStyle(
            color: OrColors.textMuted,
            fontSize: OrType.tinySize,
            fontWeight: FontWeight.w600,
          ),
        ),
        const SizedBox(height: OrSpacing.x1),
        Wrap(
          spacing: OrSpacing.x1,
          runSpacing: OrSpacing.x1,
          children: [
            for (final option in _colors)
              ChoiceChip(
                key: ValueKey(
                  'three-d-native-color-${option.$1.toLowerCase()}',
                ),
                label: Text(option.$1),
                selected: _sceneColor == option.$2,
                onSelected: _busy
                    ? null
                    : (_) => setState(() => _sceneColor = option.$2),
              ),
          ],
        ),
        const SizedBox(height: OrSpacing.x2),
        Row(
          children: [
            Expanded(
              child: OutlinedButton(
                key: const ValueKey('three-d-native-preview-button'),
                onPressed: _busy ? null : _previewNativeScene,
                child: const Text('Preview real frame'),
              ),
            ),
            const SizedBox(width: OrSpacing.x1),
            Expanded(
              child: FilledButton(
                key: const ValueKey('three-d-native-add'),
                onPressed: _busy ? null : _addNativeScene,
                child: const Text('Add scene'),
              ),
            ),
          ],
        ),
        if (_sceneMediaId != null) ...[
          const SizedBox(height: OrSpacing.x1),
          OutlinedButton(
            key: const ValueKey('three-d-native-update'),
            onPressed: _busy ? null : _updateNativeScene,
            child: const Text('Update linked scene'),
          ),
        ],
      ],
    );
  }

  Future<void> _render() async {
    if (_busy) return;
    if (widget.projectPath.isEmpty) {
      setState(() => _error = 'Open a project before rendering a 3D scene.');
      return;
    }
    setState(() {
      _busy = true;
      _error = null;
      _done = null;
      _state = null;
      _jobTool = null;
    });
    final state = await widget.service.render(
      projectPath: widget.projectPath,
      shape: _shape,
      colorRgb: _color,
      motion: _motion,
      modelPath: _useModel ? _model.text.trim() : null,
      transform: _transform,
      camera: _camera,
    );
    if (!mounted) return;
    setState(() => _state = state);
    final failure = state.errorCode != null || state.message != null;
    if (failure && !state.running) {
      setState(() {
        _busy = false;
        _error = state.message ?? state.errorCode;
      });
      return;
    }
    _jobTool = state.tool;
    if (state.running) {
      _poll?.cancel();
      _poll = Timer.periodic(
        const Duration(seconds: 1),
        (_) => unawaited(_pollStatus()),
      );
    } else {
      await _finish(state);
    }
  }

  Future<void> _pollStatus() async {
    final tool = _jobTool;
    if (tool == null || !mounted) return;
    final state = await widget.service.status(tool);
    if (!mounted) return;
    setState(() => _state = state);
    if (state.running) return;
    _poll?.cancel();
    _poll = null;
    if (state.errorCode != null && state.output == null) {
      setState(() {
        _busy = false;
        _error = state.message ?? state.errorCode;
      });
      return;
    }
    await _finish(state);
  }

  Future<void> _finish(ThreeDRenderState state) async {
    _poll?.cancel();
    _poll = null;
    if (state.failed || (state.output == null && state.exitCode != 0)) {
      setState(() {
        _busy = false;
        _error = state.lastLine.isNotEmpty
            ? '${state.detail}: ${state.lastLine}'
            : state.detail;
      });
      return;
    }
    final output = state.output;
    if (output == null || output.isEmpty) {
      setState(() {
        _busy = false;
        _error = 'The render finished without naming an output file.';
      });
      return;
    }
    try {
      await widget.onImportOutput(output);
      if (!mounted) return;
      setState(() {
        _busy = false;
        _done = 'Rendered and added to the timeline.';
      });
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _error = 'The render finished but could not be imported: $error';
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final state = _state;
    return ColoredBox(
      color: OrColors.backgroundRaised,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const EditorPanelHeader(title: '3D scene'),
          const Divider(height: 1),
          Expanded(
            child: SingleChildScrollView(
              key: const ValueKey('three-d-scroll'),
              padding: const EdgeInsets.all(OrSpacing.x2),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Text(
                    _native
                        ? 'Author a live native 3D scene: real wgpu rendering, '
                              'sunset lighting, shadows, camera keyframes and '
                              'timeline compositing. Preview frames come from '
                              'the same renderer the export uses.'
                        : _isScene
                        ? 'Edit the live scene document from the hierarchy: '
                              'select any object, change transforms, geometry, '
                              'materials, lights and camera, preview several '
                              'angles, and validate before adding it.'
                        : _useModel
                        ? 'Run a glTF or GLB model through the host Three.js '
                              'renderer. The result is an ordinary video clip, '
                              'so preview and export use it like any other.'
                        : 'Build a Three.js shot here: orbit the viewport, drag '
                              'the object or use its transforms, then render it '
                              'through the host companion onto the timeline.',
                    style: TextStyle(
                      color: OrColors.textSecondary,
                      fontSize: OrType.metadataCompactSize,
                      height: 1.4,
                    ),
                  ),
                  const SizedBox(height: OrSpacing.x2),
                  SegmentedButton<String>(
                    key: const ValueKey('three-d-mode'),
                    segments: const [
                      ButtonSegment(value: 'native', label: Text('Native 3D')),
                      ButtonSegment(value: 'scene', label: Text('Scene')),
                      ButtonSegment(
                        value: 'primitive',
                        label: Text('Three.js'),
                      ),
                      ButtonSegment(value: 'model', label: Text('Model file')),
                    ],
                    selected: {_mode},
                    onSelectionChanged: _busy
                        ? null
                        : (values) => setState(() => _mode = values.first),
                  ),
                  const SizedBox(height: OrSpacing.x2),
                  if (_native) ...[
                    _nativeControls(),
                  ] else if (_isScene) ...[
                    ThreeDDocumentPanel(
                      initialDocumentJson: _sceneJson(),
                      onPreviewScene: widget.onPreviewScene,
                      onAddScene: widget.onAddScene,
                      onUpdateScene: widget.onUpdateScene,
                      pickModel: widget.pickModel,
                    ),
                  ] else if (_useModel) ...[
                    TextField(
                      key: const ValueKey('three-d-model-path'),
                      controller: _model,
                      enabled: !_busy,
                      decoration: const InputDecoration(
                        labelText: 'glTF or GLB file on the host',
                        isDense: true,
                      ),
                    ),
                    const SizedBox(height: OrSpacing.x1),
                    Align(
                      alignment: Alignment.centerLeft,
                      child: OutlinedButton(
                        key: const ValueKey('three-d-pick-model'),
                        onPressed: _busy ? null : _pickModel,
                        child: const Text('Choose model…'),
                      ),
                    ),
                    const SizedBox(height: OrSpacing.x2),
                    Container(
                      key: const ValueKey('three-d-model-placeholder'),
                      padding: const EdgeInsets.all(OrSpacing.x2),
                      decoration: BoxDecoration(
                        color: OrColors.backgroundRecessed,
                        borderRadius: BorderRadius.circular(8),
                        border: Border.all(color: OrColors.border),
                      ),
                      child: const Text(
                        'Model files are framed by the host renderer. '
                        'Pick a glTF/GLB on the host and render it to see the '
                        'result on the timeline and in the viewer.',
                        style: TextStyle(
                          color: OrColors.textMuted,
                          fontSize: OrType.tinySize,
                          height: 1.35,
                        ),
                      ),
                    ),
                  ] else ...[
                    ThreeDViewport(
                      shape: _shape,
                      colorRgb: _color,
                      transform: _transform,
                      camera: _camera,
                      selection: _selection,
                      onSelect: (selection) =>
                          setState(() => _selection = selection),
                      onTransformChanged: (transform) =>
                          setState(() => _transform = transform),
                      onCameraChanged: (camera) =>
                          setState(() => _camera = camera),
                    ),
                    const SizedBox(height: OrSpacing.x1),
                    const Text(
                      'Drag the viewport to orbit · drag the object to move it · '
                      'pinch or scroll to zoom',
                      style: TextStyle(
                        color: OrColors.textMuted,
                        fontSize: OrType.tinySize,
                      ),
                    ),
                    const SizedBox(height: OrSpacing.x2),
                    DropdownButtonFormField<String>(
                      key: const ValueKey('three-d-shape'),
                      initialValue: _shape,
                      isExpanded: true,
                      decoration: const InputDecoration(
                        labelText: 'Shape',
                        isDense: true,
                      ),
                      items: [
                        for (final shape in _shapes)
                          DropdownMenuItem(
                            value: shape,
                            child: Text(
                              shape[0].toUpperCase() + shape.substring(1),
                            ),
                          ),
                      ],
                      onChanged: _busy
                          ? null
                          : (value) {
                              if (value != null) setState(() => _shape = value);
                            },
                    ),
                    const SizedBox(height: OrSpacing.x2),
                    DropdownButtonFormField<String>(
                      key: const ValueKey('three-d-motion'),
                      initialValue: _motion,
                      isExpanded: true,
                      decoration: const InputDecoration(
                        labelText: 'Animation',
                        isDense: true,
                      ),
                      items: [
                        for (final entry in _motions.entries)
                          DropdownMenuItem(
                            value: entry.key,
                            child: Text(entry.value),
                          ),
                      ],
                      onChanged: _busy
                          ? null
                          : (value) {
                              if (value != null) {
                                setState(() => _motion = value);
                              }
                            },
                    ),
                    const SizedBox(height: OrSpacing.x2),
                    Text(
                      'Colour',
                      style: TextStyle(
                        color: OrColors.textMuted,
                        fontSize: OrType.tinySize,
                        fontWeight: FontWeight.w600,
                      ),
                    ),
                    const SizedBox(height: OrSpacing.x1),
                    Wrap(
                      spacing: OrSpacing.x1,
                      runSpacing: OrSpacing.x1,
                      children: [
                        for (final option in _colors)
                          ChoiceChip(
                            key: ValueKey(
                              'three-d-color-${option.$1.toLowerCase()}',
                            ),
                            label: Text(option.$1),
                            selected: _color == option.$2,
                            onSelected: _busy
                                ? null
                                : (_) => setState(() => _color = option.$2),
                          ),
                      ],
                    ),
                    const SizedBox(height: OrSpacing.x2),
                    SegmentedButton<ThreeDSelection>(
                      key: const ValueKey('three-d-select'),
                      segments: const [
                        ButtonSegment(
                          value: ThreeDSelection.object,
                          label: Text('Object'),
                          icon: Icon(Icons.view_in_ar_outlined, size: 16),
                        ),
                        ButtonSegment(
                          value: ThreeDSelection.camera,
                          label: Text('Camera'),
                          icon: Icon(Icons.videocam_outlined, size: 16),
                        ),
                      ],
                      selected: {_selection},
                      onSelectionChanged: _busy
                          ? null
                          : (values) =>
                                setState(() => _selection = values.first),
                    ),
                    const SizedBox(height: OrSpacing.x1),
                    if (_selection == ThreeDSelection.object)
                      _objectControls()
                    else
                      _cameraControls(),
                  ],
                  const SizedBox(height: OrSpacing.x3),
                  if (!_native && !_isScene)
                    FilledButton(
                      key: const ValueKey('three-d-render'),
                      onPressed: _busy ? null : _render,
                      child: Text(
                        _busy ? 'Rendering…' : 'Render and add to timeline',
                      ),
                    ),
                  if (_busy) ...[
                    const SizedBox(height: OrSpacing.x2),
                    const LinearProgressIndicator(),
                  ],
                  if (state != null) ...[
                    const SizedBox(height: OrSpacing.x2),
                    Text(
                      state.detail.isEmpty
                          ? (state.running
                                ? 'Rendering the scene…'
                                : 'Render finished.')
                          : state.detail,
                      key: const ValueKey('three-d-status'),
                      style: TextStyle(
                        color: OrColors.textSecondary,
                        fontSize: OrType.tinySize,
                      ),
                    ),
                    if (state.lastLine.isNotEmpty)
                      Text(
                        state.lastLine,
                        maxLines: 3,
                        overflow: TextOverflow.ellipsis,
                        style: const TextStyle(
                          fontFamily: 'monospace',
                          fontSize: OrType.tinySize,
                          color: OrColors.textMuted,
                        ),
                      ),
                    if (state.input != null)
                      Text(
                        'Source: ${state.input}',
                        style: const TextStyle(
                          fontSize: OrType.tinySize,
                          color: OrColors.textMuted,
                        ),
                      ),
                  ],
                  if (_done != null) ...[
                    const SizedBox(height: OrSpacing.x2),
                    Text(
                      _done!,
                      key: const ValueKey('three-d-done'),
                      style: const TextStyle(
                        color: OrColors.success,
                        fontSize: OrType.metadataCompactSize,
                      ),
                    ),
                  ],
                  if (_error != null) ...[
                    const SizedBox(height: OrSpacing.x2),
                    OrBadge('Failed', color: OrColors.danger),
                    const SizedBox(height: OrSpacing.x1),
                    Text(
                      _error!,
                      key: const ValueKey('three-d-error'),
                      style: TextStyle(
                        color: OrColors.danger,
                        fontSize: OrType.tinySize,
                        height: 1.35,
                      ),
                    ),
                  ],
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }
}
