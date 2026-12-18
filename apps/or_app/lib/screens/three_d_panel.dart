import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../widgets/or_widgets.dart';
import 'editor_panel_header.dart';
import 'three_d_model.dart';
import 'three_d_scene_service.dart';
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
  });

  final ThreeDSceneService service;
  final String projectPath;
  final Future<void> Function(String path) onImportOutput;
  final Future<String?> Function()? pickModel;

  @override
  State<ThreeDPanel> createState() => _ThreeDPanelState();
}

class _ThreeDPanelState extends State<ThreeDPanel> {
  bool _useModel = false;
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
      _useModel = true;
      _model.text = path;
    });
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
                    _useModel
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
                  SegmentedButton<bool>(
                    key: const ValueKey('three-d-mode'),
                    segments: const [
                      ButtonSegment(value: false, label: Text('Build scene')),
                      ButtonSegment(value: true, label: Text('Model file')),
                    ],
                    selected: {_useModel},
                    onSelectionChanged: _busy
                        ? null
                        : (values) => setState(() => _useModel = values.first),
                  ),
                  const SizedBox(height: OrSpacing.x2),
                  if (_useModel) ...[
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
