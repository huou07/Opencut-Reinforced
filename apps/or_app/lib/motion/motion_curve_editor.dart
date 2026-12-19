import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import 'motion_curves.dart';
import 'motion_library_controller.dart';

/// Shapes one animation or camera track as a real graph.
///
/// Control points are the scene's keyframes; a custom interpolation exposes
/// cubic Bézier handles that edit the same `easing_curve` the renderer reads.
/// Every commit goes through the controller's validated scene edit and returns
/// a rendered preview, so the graph never edits a copy nobody renders.
class MotionCurveEditor extends StatefulWidget {
  const MotionCurveEditor({super.key, required this.controller});

  final MotionLibraryController controller;

  @override
  State<MotionCurveEditor> createState() => _MotionCurveEditorState();
}

class _MotionCurveEditorState extends State<MotionCurveEditor> {
  String _trackId = 'camera';
  String _cameraChannel = 'zoom';
  int _selectedKey = 0;
  List<MotionCurveKey>? _dragKeys;
  List<MotionCameraKey>? _dragCameraKeys;
  int? _dragIndex;
  ({double min, double max})? _dragRange;
  bool _dragChanged = false;
  List<double>? _workingCurve;
  int? _dragHandle;
  Size _graphSize = Size.zero;
  Size _easingSize = Size.zero;

  MotionLibraryController get controller => widget.controller;

  @override
  void initState() {
    super.initState();
    controller.addListener(_onController);
  }

  @override
  void dispose() {
    controller.removeListener(_onController);
    super.dispose();
  }

  void _onController() {
    if (mounted) setState(() {});
  }

  String _effectiveTrackId(MotionSceneCurves curves) {
    if (_trackId == 'camera') {
      if (curves.camera != null || curves.animations.isEmpty) return 'camera';
      return curves.animations.first.id;
    }
    if (curves.animations.any((track) => track.id == _trackId)) {
      return _trackId;
    }
    return curves.animations.isNotEmpty ? curves.animations.first.id : 'camera';
  }

  MotionAnimationCurve? _animationFor(MotionSceneCurves curves, String id) {
    for (final track in curves.animations) {
      if (track.id == id) return track;
    }
    return null;
  }

  Future<void> _addAnimation() async {
    final nodes = controller.sceneNodes.where((node) => node.kind != 'group');
    if (nodes.isEmpty) return;
    String nodeId = nodes.first.nodeId;
    String property = motionProperties.first.$1;
    final result = await showDialog<({String nodeId, String property})?>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        scrollable: true,
        title: const Text('Add animation curve'),
        content: StatefulBuilder(
          builder: (context, setDialogState) => Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              DropdownButtonFormField<String>(
                key: const ValueKey('motion-curve-add-node'),
                initialValue: nodeId,
                isExpanded: true,
                decoration: const InputDecoration(
                  labelText: 'Object',
                  isDense: true,
                ),
                items: [
                  for (final node in nodes)
                    DropdownMenuItem(
                      value: node.nodeId,
                      child: Text(
                        node.text.isEmpty || node.kind != 'text'
                            ? '${node.nodeId} (${node.kind})'
                            : '${node.nodeId} · ${node.text}',
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                ],
                onChanged: (value) {
                  if (value != null) setDialogState(() => nodeId = value);
                },
              ),
              const SizedBox(height: OrSpacing.x2),
              DropdownButtonFormField<String>(
                key: const ValueKey('motion-curve-add-property'),
                initialValue: property,
                isExpanded: true,
                decoration: const InputDecoration(
                  labelText: 'Property',
                  isDense: true,
                ),
                items: [
                  for (final entry in motionProperties)
                    DropdownMenuItem(value: entry.$1, child: Text(entry.$2)),
                ],
                onChanged: (value) {
                  if (value != null) setDialogState(() => property = value);
                },
              ),
            ],
          ),
        ),
        actions: [
          TextButton(
            key: const ValueKey('motion-curve-add-cancel'),
            onPressed: () => Navigator.of(dialogContext).pop(),
            child: const Text('Cancel'),
          ),
          FilledButton(
            key: const ValueKey('motion-curve-add-confirm'),
            onPressed: () =>
                Navigator.of(dialogContext)
                    .pop((nodeId: nodeId, property: property)),
            child: const Text('Add curve'),
          ),
        ],
      ),
    );
    if (result == null || !mounted) return;
    final curves = controller.sceneCurves;
    final existing = curves.animationFor(result.nodeId, result.property);
    if (existing != null) {
      setState(() {
        _trackId = existing.id;
        _selectedKey = 0;
        _dragKeys = null;
        _dragCameraKeys = null;
        _dragRange = null;
        _dragChanged = false;
        _workingCurve = null;
      });
      return;
    }
    final node = controller.nodeById(result.nodeId);
    final duration = controller.sceneDurationSeconds;
    final value = motionDefaultPropertyValue(
      result.property,
      width: node?.width ?? 0,
      height: node?.height ?? 0,
    );
    final track = MotionAnimationCurve(
      nodeId: result.nodeId,
      property: result.property,
      keyframes: [
        MotionCurveKey(at: const MotionRational(0, 1000), value: value),
        MotionCurveKey(at: MotionRational.fromSeconds(duration), value: value),
      ],
    );
    setState(() {
      _trackId = track.id;
      _selectedKey = 0;
      _dragKeys = null;
      _dragCameraKeys = null;
      _dragRange = null;
      _dragChanged = false;
      _workingCurve = null;
    });
    await controller.setAnimationCurve(track);
  }

  Future<void> _addCamera() async {
    final duration = controller.sceneDurationSeconds;
    final camera = MotionCameraCurve(
      keyframes: [
        const MotionCameraKey(at: MotionRational(0, 1000)),
        MotionCameraKey(at: MotionRational.fromSeconds(duration)),
      ],
    );
    setState(() {
      _trackId = 'camera';
      _selectedKey = 0;
      _dragKeys = null;
      _dragCameraKeys = null;
      _dragRange = null;
      _dragChanged = false;
      _workingCurve = null;
    });
    await controller.setCameraCurve(camera);
  }

  Future<void> _clearCamera() async {
    setState(() {
      _dragCameraKeys = null;
      _dragIndex = null;
      _dragRange = null;
      _dragChanged = false;
      _workingCurve = null;
      _selectedKey = 0;
    });
    await controller.setCameraCurve(null);
  }

  void _commitAnimation(
    MotionAnimationCurve track,
    List<MotionCurveKey> keys, {
    String? easing,
    List<double>? easingCurve,
    bool clearCurve = false,
  }) {
    final next = track.copyWith(
      keyframes: List.unmodifiable(keys),
      easing: easing,
      easingCurve: easingCurve,
      clearEasingCurve: clearCurve,
    );
    unawaited(controller.setAnimationCurve(next));
  }

  void _commitCamera(
    MotionCameraCurve camera,
    List<MotionCameraKey> keys, {
    String? easing,
    List<double>? easingCurve,
    bool clearCustom = false,
  }) {
    final next = camera.copyWith(
      keyframes: List.unmodifiable(keys),
      easing: easing,
      easingCurve: easingCurve,
      clearEasingCurve: clearCustom,
    );
    unawaited(controller.setCameraCurve(next));
  }

  double _valueFromPointer(
    double dy,
    double top,
    double bottom,
    double minimum,
    double maximum,
  ) {
    final fraction = (top - dy) / (bottom - top);
    return minimum + fraction * (maximum - minimum);
  }

  void _graphDown(
    Offset local,
    double duration, {
    MotionAnimationCurve? track,
    MotionCameraCurve? camera,
  }) {
    if (controller.busy || _graphSize.width <= 0) return;
    final width = _graphSize.width;
    final height = _graphSize.height;
    final seconds = duration <= 0
        ? 0.0
        : (local.dx / width).clamp(0.0, 1.0) * duration;
    if (track != null) {
      final keys = _dragKeys ?? track.keyframes;
      if (keys.isEmpty) return;
      final range = motionDataRange(keys.map((key) => key.value).toList());
      double xOf(double time) =>
          duration <= 0 ? 0 : (time / duration).clamp(0.0, 1.0) * width;
      double yOf(double value) =>
          height -
          ((value - range.min) / (range.max - range.min)).clamp(0.0, 1.0) *
              height;
      var hit = -1;
      var best = 16.0;
      for (var i = 0; i < keys.length; i++) {
        final distance =
            (Offset(xOf(keys[i].seconds), yOf(keys[i].value)) - local).distance;
        if (distance < best) {
          best = distance;
          hit = i;
        }
      }
      if (hit >= 0) {
        setState(() {
          _selectedKey = hit;
          _dragIndex = hit;
          _dragKeys = keys;
          _dragRange = range;
          _dragChanged = false;
          _workingCurve = null;
        });
        return;
      }
      if (keys.length >= 64) return;
      final value = _valueFromPointer(
        local.dy,
        0,
        height,
        range.min,
        range.max,
      );
      final added = MotionCurveKey(
        at: MotionRational.fromSeconds(seconds),
        value: clampMotionProperty(track.property, value),
      );
      final next = [...keys, added]
        ..sort((a, b) => a.at.seconds.compareTo(b.at.seconds));
      final index = next.indexOf(added);
      setState(() {
        _dragKeys = next;
        _dragIndex = index;
        _selectedKey = index;
        _dragRange = range;
        _dragChanged = true;
        _workingCurve = null;
      });
      return;
    }
    final cam = camera!;
    final keys = _dragCameraKeys ?? cam.keyframes;
    if (keys.isEmpty) return;
    final range = motionDataRange(
      keys.map((key) => key.channel(_cameraChannel)).toList(),
    );
    double xOf(double time) =>
        duration <= 0 ? 0 : (time / duration).clamp(0.0, 1.0) * width;
    double yOf(double value) =>
        height -
        ((value - range.min) / (range.max - range.min)).clamp(0.0, 1.0) *
            height;
    var hit = -1;
    var best = 16.0;
    for (var i = 0; i < keys.length; i++) {
      final value = keys[i].channel(_cameraChannel);
      final distance =
          (Offset(xOf(keys[i].seconds), yOf(value)) - local).distance;
      if (distance < best) {
        best = distance;
        hit = i;
      }
    }
    if (hit >= 0) {
      setState(() {
        _selectedKey = hit;
        _dragIndex = hit;
        _dragCameraKeys = keys;
        _dragRange = range;
        _dragChanged = false;
        _workingCurve = null;
      });
      return;
    }
    if (keys.length >= 64) return;
    final value = _valueFromPointer(local.dy, 0, height, range.min, range.max);
    final added =
        MotionCameraKey(
          at: MotionRational.fromSeconds(seconds),
          panX: cam.sampleChannel('pan_x', seconds),
          panY: cam.sampleChannel('pan_y', seconds),
          zoom: cam.sampleChannel('zoom', seconds),
          rotationDegrees: cam.sampleChannel('rotation_degrees', seconds),
        ).withChannel(
          _cameraChannel,
          clampMotionCameraChannel(_cameraChannel, value),
        );
    final next = [...keys, added]
      ..sort((a, b) => a.at.seconds.compareTo(b.at.seconds));
    final index = next.indexOf(added);
    setState(() {
      _dragCameraKeys = next;
      _dragIndex = index;
      _selectedKey = index;
      _dragRange = range;
      _dragChanged = true;
      _workingCurve = null;
    });
  }

  void _graphMove(
    Offset local,
    double duration, {
    MotionAnimationCurve? track,
    MotionCameraCurve? camera,
  }) {
    final index = _dragIndex;
    if (index == null || _graphSize.width <= 0) return;
    final width = _graphSize.width;
    final height = _graphSize.height;
    final range =
        _dragRange ??
        (track != null
            ? motionDataRange(track.keyframes.map((key) => key.value).toList())
            : motionDataRange(
                (camera?.keyframes ?? const <MotionCameraKey>[])
                    .map((key) => key.channel(_cameraChannel))
                    .toList(),
              ));
    final value = _valueFromPointer(local.dy, 0, height, range.min, range.max);
    if (track != null) {
      final keys = _dragKeys ?? track.keyframes;
      if (index < 0 || index >= keys.length) return;
      var seconds = duration <= 0
          ? 0.0
          : (local.dx / width).clamp(0.0, 1.0) * duration;
      final lower = index == 0 ? 0.0 : keys[index - 1].seconds + 0.001;
      final upper = index == keys.length - 1
          ? duration
          : keys[index + 1].seconds - 0.001;
      seconds = seconds.clamp(lower, upper <= lower ? lower : upper);
      final next = [...keys];
      next[index] = next[index].copyWith(
        at: MotionRational.fromSeconds(seconds),
        value: clampMotionProperty(track.property, value),
      );
      setState(() {
        _dragKeys = next;
        _dragChanged = true;
      });
    } else {
      final keys = _dragCameraKeys ?? camera!.keyframes;
      if (index < 0 || index >= keys.length) return;
      var seconds = duration <= 0
          ? 0.0
          : (local.dx / width).clamp(0.0, 1.0) * duration;
      final lower = index == 0 ? 0.0 : keys[index - 1].seconds + 0.001;
      final upper = index == keys.length - 1
          ? duration
          : keys[index + 1].seconds - 0.001;
      seconds = seconds.clamp(lower, upper <= lower ? lower : upper);
      final next = [...keys];
      final current = next[index];
      next[index] = MotionCameraKey(
        at: MotionRational.fromSeconds(seconds),
        panX: _cameraChannel == 'pan_x'
            ? clampMotionCameraChannel('pan_x', value)
            : current.panX,
        panY: _cameraChannel == 'pan_y'
            ? clampMotionCameraChannel('pan_y', value)
            : current.panY,
        zoom: _cameraChannel == 'zoom'
            ? clampMotionCameraChannel('zoom', value)
            : current.zoom,
        rotationDegrees: _cameraChannel == 'rotation_degrees'
            ? clampMotionCameraChannel('rotation_degrees', value)
            : current.rotationDegrees,
      );
      setState(() {
        _dragCameraKeys = next;
        _dragChanged = true;
      });
    }
  }

  void _graphUp(
    double duration, {
    MotionAnimationCurve? track,
    MotionCameraCurve? camera,
  }) {
    if (_dragIndex == null) return;
    final index = _dragIndex!;
    final dragKeys = _dragKeys;
    final dragCamera = _dragCameraKeys;
    final changed = _dragChanged;
    setState(() {
      _dragIndex = null;
      _dragKeys = null;
      _dragCameraKeys = null;
      _dragRange = null;
      _dragChanged = false;
    });
    if (!changed) return;
    if (track != null && dragKeys != null) {
      _selectedKey = index.clamp(0, dragKeys.length - 1);
      _commitAnimation(track, dragKeys);
    } else if (camera != null && dragCamera != null) {
      _selectedKey = index.clamp(0, dragCamera.length - 1);
      _commitCamera(camera, dragCamera);
    }
  }

  void _setNamedEasing(
    String easing, {
    MotionAnimationCurve? track,
    MotionCameraCurve? camera,
  }) {
    setState(() => _workingCurve = null);
    if (track != null) {
      final keys = _dragKeys ?? track.keyframes;
      if (keys.isEmpty) return;
      final index = _selectedKey.clamp(0, keys.length - 1).toInt();
      final next = [...keys];
      next[index] = next[index].copyWith(easing: easing, easingCurve: null);
      _commitAnimation(track, next);
    } else if (camera != null) {
      _commitCamera(
        camera,
        _dragCameraKeys ?? camera.keyframes,
        easing: easing,
        clearCustom: true,
      );
    }
  }

  void _setCustomCurve({
    MotionAnimationCurve? track,
    MotionCameraCurve? camera,
  }) {
    final curve = [
      ...(_workingCurve ??
          (track != null
              ? track.effectiveCurve(_selectedKey)
              : camera?.easingCurve) ??
          motionDefaultEasingCurve),
    ];
    setState(() => _workingCurve = curve);
    if (track != null) {
      final keys = _dragKeys ?? track.keyframes;
      if (keys.isEmpty) return;
      final index = _selectedKey.clamp(0, keys.length - 1).toInt();
      final next = [...keys];
      next[index] = next[index].copyWith(easingCurve: curve);
      _commitAnimation(track, next);
    } else if (camera != null) {
      _commitCamera(
        camera,
        _dragCameraKeys ?? camera.keyframes,
        easingCurve: curve,
      );
    }
  }

  void _handleDown(Offset local, List<double> curve) {
    if (_easingSize.width <= 0 || _easingSize.height <= 0) return;
    Offset toScreen(double x, double y) =>
        Offset(x * _easingSize.width, (2 - y) / 3 * _easingSize.height);
    var hit = 0;
    var best = 22.0;
    for (var handle = 0; handle < 2; handle++) {
      final point = motionCurveHandlePoint(curve, handle);
      final distance = (toScreen(point.dx, point.dy) - local).distance;
      if (distance < best) {
        best = distance;
        hit = handle;
      }
    }
    setState(() {
      _workingCurve = [...curve];
      _dragHandle = hit;
    });
  }

  void _handleMove(Offset local) {
    final curve = _workingCurve;
    final handle = _dragHandle;
    if (curve == null || handle == null || _easingSize.width <= 0) return;
    setState(() {
      _workingCurve = motionCurveWithHandle(curve, handle, local, _easingSize);
    });
  }

  void _handleUp({MotionAnimationCurve? track, MotionCameraCurve? camera}) {
    final curve = _workingCurve;
    final handle = _dragHandle;
    if (curve == null || handle == null) return;
    setState(() => _dragHandle = null);
    if (track != null) {
      final keys = _dragKeys ?? track.keyframes;
      if (keys.isEmpty) return;
      final index = _selectedKey.clamp(0, keys.length - 1).toInt();
      final next = [...keys];
      next[index] = next[index].copyWith(easingCurve: curve);
      _commitAnimation(track, next);
    } else if (camera != null) {
      _commitCamera(
        camera,
        _dragCameraKeys ?? camera.keyframes,
        easingCurve: curve,
      );
    }
  }

  @override
  Widget build(BuildContext context) {
    final curves = controller.sceneCurves;
    final trackId = _effectiveTrackId(curves);
    final animation = trackId == 'camera'
        ? null
        : _animationFor(curves, trackId);
    final camera = trackId == 'camera' ? curves.camera : null;
    final selectionCount = animation != null
        ? (_dragKeys ?? animation.keyframes).length
        : (camera != null ? (_dragCameraKeys ?? camera.keyframes).length : 0);
    final keyIndex = selectionCount == 0
        ? -1
        : _selectedKey.clamp(0, selectionCount - 1);

    return Column(
      key: const ValueKey('motion-curve-editor'),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Wrap(
          spacing: OrSpacing.x2,
          runSpacing: OrSpacing.x1,
          crossAxisAlignment: WrapCrossAlignment.center,
          alignment: WrapAlignment.spaceBetween,
          children: [
            const Text(
              'Animation & camera curves',
              style: TextStyle(
                color: OrColors.text,
                fontSize: OrType.metadataSize,
                fontWeight: FontWeight.w600,
              ),
            ),
            TextButton(
              key: const ValueKey('motion-curve-add-animation'),
              onPressed: controller.busy || controller.sceneNodes.isEmpty
                  ? null
                  : () => unawaited(_addAnimation()),
              style: TextButton.styleFrom(
                visualDensity: VisualDensity.compact,
                minimumSize: Size.zero,
              ),
              child: const Text('Add curve…'),
            ),
          ],
        ),
        const SizedBox(height: OrSpacing.x1),
        Row(
          children: [
            Expanded(
              child: DropdownButtonFormField<String>(
                key: const ValueKey('motion-curve-track'),
                initialValue: trackId,
                isExpanded: true,
                decoration: const InputDecoration(
                  labelText: 'Track',
                  isDense: true,
                ),
                items: [
                  const DropdownMenuItem(
                    value: 'camera',
                    child: Text('Camera'),
                  ),
                  for (final track in curves.animations)
                    DropdownMenuItem(
                      value: track.id,
                      child: Text(track.label, overflow: TextOverflow.ellipsis),
                    ),
                ],
                onChanged: (value) {
                  if (value == null) return;
                  setState(() {
                    _trackId = value;
                    _selectedKey = 0;
                    _dragKeys = null;
                    _dragCameraKeys = null;
                    _dragRange = null;
                    _dragChanged = false;
                    _workingCurve = null;
                  });
                },
              ),
            ),
            if (animation == null && camera != null) ...[
              const SizedBox(width: OrSpacing.x2),
              Expanded(
                child: DropdownButtonFormField<String>(
                  key: const ValueKey('motion-curve-channel'),
                  initialValue: _cameraChannel,
                  isExpanded: true,
                  decoration: const InputDecoration(
                    labelText: 'Channel',
                    isDense: true,
                  ),
                  items: [
                    for (final entry in motionCameraChannels)
                      DropdownMenuItem(value: entry.$1, child: Text(entry.$2)),
                  ],
                  onChanged: (value) {
                    if (value == null) return;
                    setState(() {
                      _cameraChannel = value;
                      _selectedKey = 0;
                      _workingCurve = null;
                    });
                  },
                ),
              ),
            ],
          ],
        ),
        const SizedBox(height: OrSpacing.x1),
        if (animation == null && camera == null)
          Padding(
            padding: const EdgeInsets.symmetric(vertical: OrSpacing.x2),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                const Text(
                  'No animation or camera curve yet. Add one to shape motion '
                  'and judge it at a chosen instant.',
                  style: TextStyle(
                    color: OrColors.textMuted,
                    fontSize: OrType.tinySize,
                    height: 1.35,
                  ),
                ),
                const SizedBox(height: OrSpacing.x1),
                Wrap(
                  spacing: OrSpacing.x1,
                  runSpacing: OrSpacing.x1,
                  children: [
                    OutlinedButton(
                      key: const ValueKey('motion-curve-add-camera'),
                      onPressed: controller.busy
                          ? null
                          : () => unawaited(_addCamera()),
                      child: const Text('Add camera move'),
                    ),
                    OutlinedButton(
                      key: const ValueKey('motion-curve-add-first-animation'),
                      onPressed:
                          controller.busy || controller.sceneNodes.isEmpty
                          ? null
                          : () => unawaited(_addAnimation()),
                      child: const Text('Add animation'),
                    ),
                  ],
                ),
              ],
            ),
          )
        else ...[
          _previewTimeRow(curveDuration: curves.durationSeconds),
          const SizedBox(height: OrSpacing.x1),
          _graph(
            curves,
            animation: animation,
            camera: camera,
            selected: keyIndex,
            duration: curves.durationSeconds,
          ),
          const SizedBox(height: OrSpacing.x2),
          if (animation == null && camera != null)
            Align(
              alignment: Alignment.centerLeft,
              child: TextButton(
                key: const ValueKey('motion-curve-clear-camera'),
                onPressed: controller.busy
                    ? null
                    : () => unawaited(_clearCamera()),
                style: TextButton.styleFrom(
                  visualDensity: VisualDensity.compact,
                  minimumSize: Size.zero,
                ),
                child: const Text('Remove camera move'),
              ),
            ),
          if (selectionCount > 0)
            _easingControls(
              animation: animation,
              camera: camera,
              selected: keyIndex,
            ),
        ],
        if (controller.error != null) ...[
          const SizedBox(height: OrSpacing.x1),
          Text(
            controller.error!,
            key: const ValueKey('motion-curve-error'),
            style: const TextStyle(
              color: OrColors.danger,
              fontSize: OrType.tinySize,
            ),
          ),
        ],
      ],
    );
  }

  Widget _previewTimeRow({required double curveDuration}) {
    final seconds = controller.scenePreviewMilliseconds / 1000;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            const Text(
              'Preview',
              style: TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
              ),
            ),
            Expanded(
              child: Semantics(
                label: 'Preview time',
                child: Slider(
                  key: const ValueKey('motion-curve-preview-time'),
                  value: seconds
                      .clamp(0, math.max(0.001, curveDuration))
                      .toDouble(),
                  min: 0,
                  max: math.max(0.001, curveDuration),
                  onChanged: controller.busy
                      ? null
                      : controller.setScenePreviewTime,
                ),
              ),
            ),
          ],
        ),
        Text(
          '${seconds.toStringAsFixed(2)} / ${curveDuration.toStringAsFixed(2)} s',
          textAlign: TextAlign.right,
          style: const TextStyle(
            color: OrColors.textSecondary,
            fontSize: OrType.tinySize,
          ),
        ),
      ],
    );
  }

  Widget _graph(
    MotionSceneCurves curves, {
    required MotionAnimationCurve? animation,
    required MotionCameraCurve? camera,
    required int selected,
    required double duration,
  }) {
    final keys = animation != null
        ? (_dragKeys ?? animation.keyframes)
        : (_dragCameraKeys ?? camera?.keyframes ?? const <MotionCameraKey>[]);
    final values = <double>[
      for (final key in keys)
        if (animation != null)
          (key as MotionCurveKey).value
        else
          (key as MotionCameraKey).channel(_cameraChannel),
    ];
    final range = _dragRange ?? motionDataRange(values);
    final playhead = controller.scenePreviewMilliseconds / 1000;
    return LayoutBuilder(
      builder: (context, constraints) {
        final width = constraints.maxWidth.isFinite
            ? constraints.maxWidth
            : 360.0;
        _graphSize = Size(width, 150);
        return Semantics(
          container: true,
          label: 'Animation curve graph',
          hint: 'Drag a control point or tap an empty spot to add one.',
          child: SizedBox(
            height: 150,
            child: Listener(
              key: const ValueKey('motion-curve-graph'),
              behavior: HitTestBehavior.opaque,
              onPointerDown: (event) => _graphDown(
                event.localPosition,
                duration,
                track: animation,
                camera: camera,
              ),
              onPointerMove: (event) => _graphMove(
                event.localPosition,
                duration,
                track: animation,
                camera: camera,
              ),
              onPointerUp: (_) =>
                  _graphUp(duration, track: animation, camera: camera),
              onPointerCancel: (_) =>
                  _graphUp(duration, track: animation, camera: camera),
              child: CustomPaint(
                painter: _CurveGraphPainter(
                  animation: animation,
                  camera: camera,
                  cameraChannel: _cameraChannel,
                  animationKeys: animation != null
                      ? (_dragKeys ?? animation.keyframes)
                      : null,
                  cameraKeys: animation == null
                      ? (_dragCameraKeys ?? camera?.keyframes)
                      : null,
                  duration: duration,
                  playhead: playhead,
                  range: range,
                  selected: selected,
                ),
              ),
            ),
          ),
        );
      },
    );
  }

  Widget _easingControls({
    required MotionAnimationCurve? animation,
    required MotionCameraCurve? camera,
    required int selected,
  }) {
    final count = animation != null
        ? (_dragKeys ?? animation.keyframes).length
        : ((_dragCameraKeys ?? camera?.keyframes)?.length ?? 0);
    final segmentAvailable = animation == null || selected < count - 1;
    final woven = animation != null
        ? animation.effectiveCurve(selected)
        : camera?.easingCurve;
    final curve = _workingCurve ?? woven;
    final easing = animation != null
        ? animation.effectiveEasing(selected)
        : (camera?.easing ?? 'linear');
    final effectiveCurve = curve;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: Text(
                segmentAvailable
                    ? 'Interpolation · segment ${selected + 1} → ${selected + 2}'
                    : 'Select an earlier key to shape its following segment',
                style: const TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                ),
              ),
            ),
          ],
        ),
        const SizedBox(height: OrSpacing.x1),
        Wrap(
          spacing: OrSpacing.x1,
          runSpacing: OrSpacing.x1,
          children: [
            for (final entry in motionEasings)
              ChoiceChip(
                key: ValueKey('motion-curve-easing-${entry.$1}'),
                label: Text(entry.$2),
                selected:
                    segmentAvailable &&
                    effectiveCurve == null &&
                    easing == entry.$1,
                visualDensity: VisualDensity.compact,
                onSelected: controller.busy || !segmentAvailable
                    ? null
                    : (_) => _setNamedEasing(
                        entry.$1,
                        track: animation,
                        camera: camera,
                      ),
              ),
            ChoiceChip(
              key: const ValueKey('motion-curve-easing-custom'),
              label: const Text('Custom handles'),
              selected: effectiveCurve != null,
              visualDensity: VisualDensity.compact,
              onSelected: controller.busy || !segmentAvailable
                  ? null
                  : (_) => _setCustomCurve(track: animation, camera: camera),
            ),
          ],
        ),
        const SizedBox(height: OrSpacing.x1),
        if (effectiveCurve != null)
          Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              SizedBox(
                width: 180,
                height: 110,
                child: LayoutBuilder(
                  builder: (context, constraints) {
                    _easingSize = Size(
                      constraints.maxWidth,
                      constraints.maxHeight,
                    );
                    return Semantics(
                      container: true,
                      label: 'Cubic Bézier handles',
                      hint: 'Drag either handle to shape the easing curve.',
                      child: Listener(
                        key: const ValueKey('motion-curve-handles'),
                        behavior: HitTestBehavior.opaque,
                        onPointerDown: (event) =>
                            _handleDown(event.localPosition, effectiveCurve),
                        onPointerMove: (event) =>
                            _handleMove(event.localPosition),
                        onPointerUp: (_) =>
                            _handleUp(track: animation, camera: camera),
                        onPointerCancel: (_) =>
                            _handleUp(track: animation, camera: camera),
                        child: CustomPaint(
                          painter: _EasingPainter(curve: effectiveCurve),
                        ),
                      ),
                    );
                  },
                ),
              ),
              const SizedBox(width: OrSpacing.x2),
              Expanded(
                child: Text(
                  'Drag the two handles to shape the cubic Bézier. '
                  'x stays in 0..1; y may overshoot.',
                  style: const TextStyle(
                    color: OrColors.textMuted,
                    fontSize: OrType.tinySize,
                    height: 1.35,
                  ),
                ),
              ),
            ],
          ),
        if (effectiveCurve == null)
          SizedBox(
            height: 62,
            child: CustomPaint(
              key: const ValueKey('motion-curve-easing-preview'),
              painter: _EasingPainter(curve: null, easing: easing),
            ),
          ),
      ],
    );
  }
}

class _CurveGraphPainter extends CustomPainter {
  _CurveGraphPainter({
    required this.animation,
    required this.camera,
    required this.cameraChannel,
    required this.animationKeys,
    required this.cameraKeys,
    required this.duration,
    required this.playhead,
    required this.range,
    required this.selected,
  });

  final MotionAnimationCurve? animation;
  final MotionCameraCurve? camera;
  final String cameraChannel;
  final List<MotionCurveKey>? animationKeys;
  final List<MotionCameraKey>? cameraKeys;
  final double duration;
  final double playhead;
  final ({double min, double max}) range;
  final int selected;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.drawRect(
      Offset.zero & size,
      Paint()..color = OrColors.backgroundRecessed,
    );
    final grid = Paint()
      ..color = OrColors.border
      ..strokeWidth = 1;
    for (var step = 1; step < 4; step++) {
      final y = size.height * step / 4;
      canvas.drawLine(Offset(0, y), Offset(size.width, y), grid);
      final x = size.width * step / 4;
      canvas.drawLine(Offset(x, 0), Offset(x, size.height), grid);
    }
    final width = size.width;
    final height = size.height;
    double xOf(double seconds) => duration <= 0
        ? 0
        : (seconds / duration).clamp(0.0, 1.0).toDouble() * width;
    double yOf(double value) =>
        height -
        ((value - range.min) / (range.max - range.min))
                .clamp(0.0, 1.0)
                .toDouble() *
            height;

    if (duration > 0) {
      final px = xOf(playhead);
      canvas.drawLine(
        Offset(px, 0),
        Offset(px, height),
        Paint()
          ..color = OrColors.selection.withValues(alpha: 0.65)
          ..strokeWidth = 1,
      );
    }

    final curveKeys = animation != null
        ? (animationKeys ?? animation!.keyframes)
        : (cameraKeys ?? camera?.keyframes ?? const <MotionCameraKey>[]);
    if (curveKeys.isEmpty) {
      _rangeLabels(canvas, size);
      return;
    }
    final path = Path();
    final samples = 140;
    final source = animation;
    final workingAnimation = source == null
        ? null
        : MotionAnimationCurve(
            nodeId: source.nodeId,
            property: source.property,
            keyframes: animationKeys ?? source.keyframes,
            easing: source.easing,
            easingCurve: source.easingCurve,
          );
    for (var i = 0; i <= samples; i++) {
      final seconds = duration <= 0 ? 0.0 : duration * i / samples;
      final double value;
      if (workingAnimation != null) {
        value = workingAnimation.sampleAt(seconds);
      } else {
        final cam = camera!;
        value = _sampleCameraKeys(
          cam,
          cameraKeys ?? cam.keyframes,
          cameraChannel,
          seconds,
        );
      }
      final point = Offset(xOf(seconds), yOf(value));
      if (i == 0) {
        path.moveTo(point.dx, point.dy);
      } else {
        path.lineTo(point.dx, point.dy);
      }
    }
    canvas.drawPath(
      path,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.7
        ..color = OrColors.selection,
    );
    // A second faint line for the camera's other channels is noise; the main
    // curve is the chosen channel.

    for (var i = 0; i < curveKeys.length; i++) {
      final key = curveKeys[i];
      final seconds = animation != null
          ? (key as MotionCurveKey).seconds
          : (key as MotionCameraKey).seconds;
      final value = animation != null
          ? (key as MotionCurveKey).value
          : (key as MotionCameraKey).channel(cameraChannel);
      final centre = Offset(xOf(seconds), yOf(value));
      if (i == selected) {
        final handle = Paint()..color = OrColors.selection;
        canvas.drawCircle(centre, 7, Paint()..color = OrColors.selection);
        canvas.drawCircle(
          centre,
          5.5,
          Paint()..color = OrColors.backgroundRecessed,
        );
        canvas.drawCircle(centre, 4.5, handle);
      } else {
        canvas.drawCircle(centre, 4, Paint()..color = OrColors.text);
      }
    }
    _rangeLabels(canvas, size);
  }

  double _sampleCameraKeys(
    MotionCameraCurve camera,
    List<MotionCameraKey> keys,
    String channel,
    double seconds,
  ) {
    if (keys.isEmpty) return channel == 'zoom' ? 1 : 0;
    if (seconds <= keys.first.seconds) return keys.first.channel(channel);
    if (seconds >= keys.last.seconds) return keys.last.channel(channel);
    for (var i = 0; i + 1 < keys.length; i++) {
      final start = keys[i];
      final end = keys[i + 1];
      if (seconds >= start.seconds && seconds <= end.seconds) {
        final span = end.seconds - start.seconds;
        if (span <= 0) return start.channel(channel);
        final progress = ((seconds - start.seconds) / span).clamp(0.0, 1.0);
        final eased = camera.easingCurve != null
            ? motionEaseCurve(camera.easingCurve!, progress)
            : motionEase(camera.easing, progress);
        final from = start.channel(channel);
        final to = end.channel(channel);
        return from + (to - from) * eased;
      }
    }
    return keys.last.channel(channel);
  }

  void _rangeLabels(Canvas canvas, Size size) {
    void label(String text, Offset at, Alignment align) {
      final painter = TextPainter(
        text: TextSpan(
          text: text,
          style: const TextStyle(
            color: OrColors.textMuted,
            fontSize: OrType.tinySize,
          ),
        ),
        textDirection: TextDirection.ltr,
      )..layout();
      final dx = switch (align.x) {
        -1 => at.dx,
        1 => at.dx - painter.width,
        _ => at.dx - painter.width / 2,
      };
      painter.paint(canvas, Offset(dx, at.dy));
    }

    label(motionCurveReadout(range.max), Offset(4, 3), Alignment.centerLeft);
    label(
      motionCurveReadout(range.min),
      Offset(4, size.height - 14),
      Alignment.centerLeft,
    );
  }

  @override
  bool shouldRepaint(_CurveGraphPainter oldDelegate) =>
      oldDelegate.animation != animation ||
      oldDelegate.camera != camera ||
      oldDelegate.cameraChannel != cameraChannel ||
      oldDelegate.animationKeys != animationKeys ||
      oldDelegate.cameraKeys != cameraKeys ||
      oldDelegate.duration != duration ||
      oldDelegate.playhead != playhead ||
      oldDelegate.range != range ||
      oldDelegate.selected != selected;
}

class _EasingPainter extends CustomPainter {
  _EasingPainter({required this.curve, this.easing = 'linear'});

  final List<double>? curve;
  final String easing;

  static const double _minY = -1;
  static const double _maxY = 2;

  Offset _point(Size size, double x, double y) =>
      Offset(x * size.width, (_maxY - y) / (_maxY - _minY) * size.height);

  @override
  void paint(Canvas canvas, Size size) {
    canvas.drawRect(
      Offset.zero & size,
      Paint()..color = OrColors.backgroundRecessed,
    );
    final grid = Paint()
      ..color = OrColors.border
      ..strokeWidth = 1;
    for (var step = 0; step <= 4; step++) {
      final x = size.width * step / 4;
      canvas.drawLine(Offset(x, 0), Offset(x, size.height), grid);
    }
    final base = _point(size, 0, 0);
    final end = _point(size, 1, 1);
    canvas.drawLine(
      base,
      end,
      Paint()
        ..color = OrColors.border
        ..strokeWidth = 1,
    );

    final active = curve;
    final path = Path();
    for (var i = 0; i <= 60; i++) {
      final t = i / 60;
      final value = active != null
          ? motionEaseCurve(active, t)
          : motionEase(easing, t);
      final point = _point(size, t, value);
      if (i == 0) {
        path.moveTo(point.dx, point.dy);
      } else {
        path.lineTo(point.dx, point.dy);
      }
    }
    canvas.drawPath(
      path,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.7
        ..color = OrColors.selection,
    );

    if (active != null) {
      final p1 = _point(size, active[0], active[1]);
      final p2 = _point(size, active[2], active[3]);
      final handlePaint = Paint()
        ..color = OrColors.textSecondary
        ..strokeWidth = 1.2;
      canvas.drawLine(base, p1, handlePaint);
      canvas.drawLine(end, p2, handlePaint);
      canvas.drawCircle(base, 3, Paint()..color = OrColors.textMuted);
      canvas.drawCircle(end, 3, Paint()..color = OrColors.textMuted);
      canvas.drawCircle(p1, 5.5, Paint()..color = OrColors.selection);
      canvas.drawCircle(p2, 5.5, Paint()..color = OrColors.selection);
    }
  }

  @override
  bool shouldRepaint(_EasingPainter oldDelegate) =>
      oldDelegate.curve != curve || oldDelegate.easing != easing;
}
