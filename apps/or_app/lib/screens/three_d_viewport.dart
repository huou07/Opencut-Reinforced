import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import 'three_d_model.dart';

enum ThreeDSelection { object, camera }

/// A lightweight interactive viewport over the SAME mesh, transform and camera
/// that [buildThreeJsSceneGltf] writes for the Three.js renderer.
///
/// OR still owns no 3D runtime: this is presentation of the edited values so a
/// person can select, orbit, frame and move before rendering. The delivered
/// frames come from the host's renderer; the viewport never pretends to be one.
class ThreeDViewport extends StatefulWidget {
  const ThreeDViewport({
    super.key,
    required this.shape,
    required this.colorRgb,
    required this.transform,
    required this.camera,
    required this.selection,
    required this.onSelect,
    required this.onTransformChanged,
    required this.onCameraChanged,
    this.maxHeight = 220,
  });

  final String shape;
  final int colorRgb;
  final ThreeDTransform transform;
  final ThreeDCamera camera;
  final ThreeDSelection selection;
  final ValueChanged<ThreeDSelection> onSelect;
  final ValueChanged<ThreeDTransform> onTransformChanged;
  final ValueChanged<ThreeDCamera> onCameraChanged;
  final double maxHeight;

  @override
  State<ThreeDViewport> createState() => _ThreeDViewportState();
}

enum _Gesture { none, orbit, moveObject, cameraZoomPan }

class _ThreeDViewportState extends State<ThreeDViewport> {
  Size _size = Size.zero;
  _Gesture _gesture = _Gesture.none;
  Offset _startFocal = Offset.zero;
  ThreeDTransform _startTransform = ThreeDTransform.identity;
  ThreeDCamera _startCamera = ThreeDCamera.initial;
  Rect? _lastObjectRect;

  void _start(ScaleStartDetails details) {
    _startFocal = details.localFocalPoint;
    _startTransform = widget.transform;
    _startCamera = widget.camera;
    if (details.pointerCount >= 2) {
      _gesture = _Gesture.cameraZoomPan;
      return;
    }
    final rect = _lastObjectRect;
    if (rect != null && rect.inflate(8).contains(details.localFocalPoint)) {
      widget.onSelect(ThreeDSelection.object);
      _gesture = _Gesture.moveObject;
    } else {
      _gesture = _Gesture.orbit;
    }
  }

  void _update(ScaleUpdateDetails details) {
    final width = _size.width;
    final height = _size.height;
    if (width <= 0 || height <= 0) return;
    if (details.pointerCount >= 2) _gesture = _Gesture.cameraZoomPan;
    final basis = _CameraBasis.of(_startCamera, _startFocal);
    final focal = details.localFocalPoint;
    final delta = focal - _startFocal;
    final worldPerPixel = basis != null
        ? 2 *
              _startCamera.distance *
              math.tan(_startCamera.fov * math.pi / 360) /
              height
        : 0.01;
    switch (_gesture) {
      case _Gesture.orbit:
        final next = _startCamera.copyWith(
          azimuth: _startCamera.azimuth + delta.dx * 0.45,
          elevation: (_startCamera.elevation - delta.dy * 0.45).clamp(-85, 85),
        );
        widget.onCameraChanged(next);
      case _Gesture.moveObject:
        if (basis == null) return;
        final right = basis.right;
        final up = basis.up;
        final dx = delta.dx * worldPerPixel;
        final dy = -delta.dy * worldPerPixel;
        final movement = right * dx + up * dy;
        widget.onTransformChanged(
          _startTransform.copyWith(
            x: _startTransform.x + movement.x,
            y: _startTransform.y + movement.y,
            z: _startTransform.z + movement.z,
          ),
        );
      case _Gesture.cameraZoomPan:
        if (basis == null) return;
        final scale = details.scale <= 0 ? 1.0 : details.scale;
        final distance = (_startCamera.distance / scale).clamp(1.2, 30.0);
        final right = basis.right;
        final up = basis.up;
        final pan =
            right * (delta.dx * worldPerPixel) -
            up * (delta.dy * worldPerPixel);
        widget.onCameraChanged(
          _startCamera.copyWith(
            distance: distance,
            targetX: _startCamera.targetX - pan.x,
            targetY: _startCamera.targetY - pan.y,
            targetZ: _startCamera.targetZ - pan.z,
          ),
        );
      case _Gesture.none:
        break;
    }
  }

  void _end(ScaleEndDetails details) {
    _gesture = _Gesture.none;
  }

  void _scroll(PointerSignalEvent event) {
    if (event is! PointerScrollEvent) return;
    final factor = math.exp(event.scrollDelta.dy / 400);
    final distance = (widget.camera.distance * factor).clamp(1.2, 30.0);
    widget.onCameraChanged(widget.camera.copyWith(distance: distance));
  }

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        final width = constraints.maxWidth;
        if (width <= 0 || !width.isFinite) return const SizedBox.shrink();
        final height = math.min(width * 9 / 16, widget.maxHeight);
        _size = Size(width, height);
        return Semantics(
          container: true,
          label:
              '3D viewport: ${widget.shape}, '
              '${widget.selection == ThreeDSelection.camera ? 'camera selected' : 'object selected'}',
          hint:
              'Drag the empty viewport to orbit, drag the object to move it, '
              'pinch or scroll to zoom.',
          child: ClipRRect(
            borderRadius: BorderRadius.circular(8),
            child: SizedBox(
              key: const ValueKey('three-d-viewport'),
              width: width,
              height: height,
              child: Listener(
                onPointerSignal: _scroll,
                child: GestureDetector(
                  behavior: HitTestBehavior.opaque,
                  onScaleStart: _start,
                  onScaleUpdate: _update,
                  onScaleEnd: _end,
                  child: CustomPaint(
                    painter: _ThreeDViewportPainter(
                      shape: widget.shape,
                      colorRgb: widget.colorRgb,
                      transform: widget.transform,
                      camera: widget.camera,
                      selection: widget.selection,
                      onObjectRect: (rect) => _lastObjectRect = rect,
                    ),
                  ),
                ),
              ),
            ),
          ),
        );
      },
    );
  }
}

class _V3 {
  const _V3(this.x, this.y, this.z);

  final double x;
  final double y;
  final double z;

  _V3 operator +(_V3 other) => _V3(x + other.x, y + other.y, z + other.z);
  _V3 operator -(_V3 other) => _V3(x - other.x, y - other.y, z - other.z);
  _V3 operator *(double scale) => _V3(x * scale, y * scale, z * scale);

  double dot(_V3 other) => x * other.x + y * other.y + z * other.z;
  _V3 cross(_V3 other) => _V3(
    y * other.z - z * other.y,
    z * other.x - x * other.z,
    x * other.y - y * other.x,
  );
  double length() => math.sqrt(dot(this));
  _V3 normalised() {
    final length = this.length();
    return length <= 1e-9 ? const _V3(0, 0, 1) : this * (1 / length);
  }
}

class _CameraBasis {
  const _CameraBasis({
    required this.position,
    required this.right,
    required this.up,
    required this.forward,
    required this.target,
  });

  final _V3 position;
  final _V3 right;
  final _V3 up;
  final _V3 forward;
  final _V3 target;

  static _CameraBasis? of(ThreeDCamera camera, Offset focal) {
    final target = _V3(camera.targetX, camera.targetY, camera.targetZ);
    final az = camera.azimuth * math.pi / 180;
    final el = camera.elevation * math.pi / 180;
    final position =
        target +
        _V3(
          camera.distance * math.cos(el) * math.sin(az),
          camera.distance * math.sin(el),
          camera.distance * math.cos(el) * math.cos(az),
        );
    final forward = (target - position).normalised();
    var right = forward.cross(const _V3(0, 1, 0)).normalised();
    if (right.length() < 1e-6) right = const _V3(1, 0, 0);
    final up = right.cross(forward).normalised();
    return _CameraBasis(
      position: position,
      right: right,
      up: up,
      forward: forward,
      target: target,
    );
  }
}

class _TransformBasis {
  _TransformBasis(ThreeDTransform transform)
    : quaternion = threeDEulerQuaternion(
        transform.rotationX,
        transform.rotationY,
        transform.rotationZ,
      ),
      scale = transform.scale,
      offset = _V3(transform.x, transform.y, transform.z);

  final List<double> quaternion;
  final double scale;
  final _V3 offset;

  _V3 rotate(_V3 v) {
    final qx = quaternion[0],
        qy = quaternion[1],
        qz = quaternion[2],
        qw = quaternion[3];
    final ix = qw * v.x + qy * v.z - qz * v.y;
    final iy = qw * v.y + qz * v.x - qx * v.z;
    final iz = qw * v.z + qx * v.y - qy * v.x;
    final iw = -qx * v.x - qy * v.y - qz * v.z;
    return _V3(
      ix * qw + iw * -qx + iy * -qz - iz * -qy,
      iy * qw + iw * -qy + iz * -qx - ix * -qz,
      iz * qw + iw * -qz + ix * -qy - iy * -qx,
    );
  }

  _V3 point(_V3 vertex) => rotate(vertex * scale) + offset;
  _V3 direction(_V3 normal) => rotate(normal);
}

class _ThreeDViewportPainter extends CustomPainter {
  _ThreeDViewportPainter({
    required this.shape,
    required this.colorRgb,
    required this.transform,
    required this.camera,
    required this.selection,
    required this.onObjectRect,
  });

  final String shape;
  final int colorRgb;
  final ThreeDTransform transform;
  final ThreeDCamera camera;
  final ThreeDSelection selection;
  final ValueChanged<Rect> onObjectRect;

  @override
  void paint(Canvas canvas, Size size) {
    final background = Paint()
      ..shader = const LinearGradient(
        begin: Alignment.topCenter,
        end: Alignment.bottomCenter,
        colors: [Color(0xFF12141B), Color(0xFF0A0B0F)],
      ).createShader(Offset.zero & size);
    canvas.drawRect(Offset.zero & size, background);

    final basis = _CameraBasis.of(camera, Offset.zero);
    if (basis == null) return;
    final width = size.width;
    final height = size.height;
    final focal = (height / 2) / math.tan(camera.fov * math.pi / 360);

    Offset? project(_V3 point) {
      final relative = point - basis.position;
      final z = relative.dot(basis.forward);
      if (z <= 0.04) return null;
      final x = relative.dot(basis.right);
      final y = relative.dot(basis.up);
      return Offset(width / 2 + x * focal / z, height / 2 - y * focal / z);
    }

    // Ground grid: gives orbit and distance a visible horizon.
    final grid = Paint()
      ..color = OrColors.border.withValues(alpha: 0.45)
      ..strokeWidth = 1;
    for (var step = -4; step <= 4; step++) {
      final a = project(_V3(step.toDouble(), -1.6, -4));
      final b = project(_V3(step.toDouble(), -1.6, 4));
      if (a != null && b != null) canvas.drawLine(a, b, grid);
      final c = project(_V3(-4, -1.6, step.toDouble()));
      final d = project(_V3(4, -1.6, step.toDouble()));
      if (c != null && d != null) canvas.drawLine(c, d, grid);
    }
    // World axes at the origin.
    final axes = [
      (const _V3(0, 0, 0), const _V3(1.1, 0, 0), const Color(0xFFE05A5A)),
      (const _V3(0, 0, 0), const _V3(0, 1.1, 0), const Color(0xFF47B881)),
      (const _V3(0, 0, 0), const _V3(0, 0, 1.1), const Color(0xFF3FC7FF)),
    ];
    for (final (from, to, color) in axes) {
      final a = project(from);
      final b = project(to);
      if (a != null && b != null) {
        canvas.drawLine(
          a,
          b,
          Paint()
            ..color = color.withValues(alpha: 0.55)
            ..strokeWidth = 1.2,
        );
      }
    }

    final mesh = threeDMesh(shape);
    final transformBasis = _TransformBasis(transform);
    final projected = <Offset?>[];
    final world = <_V3>[];
    for (var i = 0; i < mesh.positions.length; i += 3) {
      final p = transformBasis.point(
        _V3(mesh.positions[i], mesh.positions[i + 1], mesh.positions[i + 2]),
      );
      world.add(p);
      projected.add(project(p));
    }
    var objectRect = Rect.zero;
    var hasRect = false;
    var minX = double.infinity, minY = double.infinity;
    var maxX = double.negativeInfinity, maxY = double.negativeInfinity;
    for (final point in projected) {
      if (point == null) continue;
      minX = math.min(minX, point.dx);
      minY = math.min(minY, point.dy);
      maxX = math.max(maxX, point.dx);
      maxY = math.max(maxY, point.dy);
      hasRect = true;
    }
    if (hasRect) {
      objectRect = Rect.fromLTRB(minX, minY, maxX, maxY);
      onObjectRect(objectRect);
    }

    final bases = (colorRgb >> 16) & 0xff;
    final baseg = (colorRgb >> 8) & 0xff;
    final baseb = colorRgb & 0xff;
    final light =
        (basis.position - basis.target).normalised() + const _V3(0.4, 0.9, 0.3);
    final lightDir = light.normalised();
    final faces =
        <({double depth, Offset a, Offset b, Offset c, Color color})>[];
    for (var i = 0; i < mesh.indices.length; i += 3) {
      final ia = mesh.indices[i];
      final ib = mesh.indices[i + 1];
      final ic = mesh.indices[i + 2];
      final a = projected[ia];
      final b = projected[ib];
      final c = projected[ic];
      if (a == null || b == null || c == null) continue;
      final normal = transformBasis
          .direction(
            _V3(
              mesh.normals[ia * 3],
              mesh.normals[ia * 3 + 1],
              mesh.normals[ia * 3 + 2],
            ),
          )
          .normalised();
      final shade = (0.34 + 0.66 * math.max(0, normal.dot(lightDir))).clamp(
        0.15,
        1.0,
      );
      final depth =
          (world[ia] - basis.position).dot(basis.forward) +
          (world[ib] - basis.position).dot(basis.forward) +
          (world[ic] - basis.position).dot(basis.forward);
      faces.add((
        depth: depth,
        a: a,
        b: b,
        c: c,
        color: Color.fromARGB(
          255,
          (bases * shade).round().clamp(0, 255),
          (baseg * shade).round().clamp(0, 255),
          (baseb * shade).round().clamp(0, 255),
        ),
      ));
    }
    faces.sort((left, right) => right.depth.compareTo(left.depth));
    for (final face in faces) {
      final path = Path()
        ..moveTo(face.a.dx, face.a.dy)
        ..lineTo(face.b.dx, face.b.dy)
        ..lineTo(face.c.dx, face.c.dy)
        ..close();
      canvas.drawPath(path, Paint()..color = face.color);
      canvas.drawPath(
        path,
        Paint()
          ..style = PaintingStyle.stroke
          ..strokeWidth = 0.4
          ..color = const Color(0x22000000),
      );
    }

    if (selection == ThreeDSelection.object && hasRect) {
      final outline = Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.4
        ..color = OrColors.selection;
      canvas.drawRRect(
        RRect.fromRectAndRadius(
          objectRect.inflate(4),
          const Radius.circular(4),
        ),
        outline,
      );
      final origin = transformBasis.offset;
      final originPx = project(origin);
      if (originPx != null) {
        final length = 0.7 * math.max(transform.scale, 0.5);
        final handles = [
          (origin + _V3(length, 0, 0), const Color(0xFFE05A5A)),
          (origin + _V3(0, length, 0), const Color(0xFF47B881)),
          (origin + _V3(0, 0, length), const Color(0xFF3FC7FF)),
        ];
        for (final (point, color) in handles) {
          final px = project(point);
          if (px == null) continue;
          canvas.drawLine(
            originPx,
            px,
            Paint()
              ..color = color
              ..strokeWidth = 2,
          );
          canvas.drawCircle(px, 3, Paint()..color = color);
        }
        canvas.drawCircle(originPx, 4, Paint()..color = OrColors.selection);
      }
    }

    if (selection == ThreeDSelection.camera) {
      final cameraPx = project(basis.position);
      final targetPx = project(basis.target);
      if (cameraPx != null) {
        if (targetPx != null) {
          canvas.drawLine(
            cameraPx,
            targetPx,
            Paint()
              ..color = OrColors.selection.withValues(alpha: 0.7)
              ..strokeWidth = 1.2,
          );
          canvas.drawCircle(
            targetPx,
            3.5,
            Paint()
              ..style = PaintingStyle.stroke
              ..strokeWidth = 1.2
              ..color = OrColors.selection,
          );
        }
        final cameraIcon = Paint()
          ..style = PaintingStyle.stroke
          ..strokeWidth = 1.5
          ..color = OrColors.selection;
        canvas.drawCircle(cameraPx, 8, cameraIcon);
        canvas.drawLine(
          cameraPx + const Offset(-6, -6),
          cameraPx + const Offset(6, 6),
          cameraIcon,
        );
        canvas.drawLine(
          cameraPx + const Offset(6, -6),
          cameraPx + const Offset(-6, 6),
          cameraIcon,
        );
      }
    }
  }

  @override
  bool shouldRepaint(_ThreeDViewportPainter oldDelegate) =>
      oldDelegate.shape != shape ||
      oldDelegate.colorRgb != colorRgb ||
      oldDelegate.transform != transform ||
      oldDelegate.camera != camera ||
      oldDelegate.selection != selection;
}
