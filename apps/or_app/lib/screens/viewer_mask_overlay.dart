import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../project/project_gateway.dart';
import 'viewer_transform_overlay.dart' show transformBox;

/// Direct manipulation of the selected clip's mask inside the viewer.
///
/// The inspector can type a mask as percentages, which is precise and slow. A
/// mask is geometry a person wants to place while looking at the picture, so
/// this overlay draws the shape where the compositor will cut it and lets the
/// pointer move it, size it and turn it. Every gesture ends with a single
/// committed settings value, so a drag produces one command rather than one per
/// pointer sample — the same rule the transform box follows.
class ViewerMaskOverlay extends StatefulWidget {
  const ViewerMaskOverlay({
    super.key,
    required this.canvasSize,
    required this.settings,
    required this.onCommit,
    this.onPreview,
    this.enabled = true,
  });

  /// Sequence resolution. The overlay is laid over the drawn frame, so this is
  /// the unit the stored transform is expressed in.
  final Size canvasSize;
  final ProjectTimelineVisualSettings settings;

  /// Called once per gesture, on release.
  final ValueChanged<ProjectTimelineVisualSettings> onCommit;

  /// Called during the gesture so the shape follows the pointer without sending
  /// commands; a host that ignores it still gets the committed value.
  final ValueChanged<ProjectTimelineVisualSettings>? onPreview;
  final bool enabled;

  @override
  State<ViewerMaskOverlay> createState() => _ViewerMaskOverlayState();
}

enum _MaskDrag { move, resize, rotate }

class _ViewerMaskOverlayState extends State<ViewerMaskOverlay> {
  static const double _handleRadius = 6;

  /// How large the pointer target around a handle is, at this window's width.
  ///
  /// Same rule as the transform box: the mark keeps its 12 px (16 px for the
  /// rotate handle) and the target grows to the 24 px pointer floor or the 44 px
  /// touch one, measured 2026-12-07 at 1280x800 and 390x300.
  static double _hitSize(BuildContext context) =>
      OrBreakpoints.isCompact(MediaQuery.sizeOf(context).width)
      ? OrTouchTargets.comfortable
      : OrTouchTargets.minimum;

  /// How far the rotate handle sits outside the shape, in display pixels.
  static const double _rotateOffset = 18;

  _MaskDrag? _drag;
  ProjectTimelineVisualSettings? _draft;
  ProjectTimelineVisualSettings? _dragStartSettings;
  Offset? _dragStartUv;
  double _startAngle = 0;

  /// Whether the pointer actually changed the value.
  ///
  /// `DragStartBehavior.down` starts the pan at pointer-down so a drag loses no
  /// travel, which also means a click reaches `_begin` and `_finish` without a
  /// single update. Committing there would push a command that changes nothing
  /// and leave an undo entry for a selection.
  bool _edited = false;

  ProjectTimelineVisualSettings get _current => _draft ?? widget.settings;

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        final display = Size(constraints.maxWidth, constraints.maxHeight);
        final settings = _current;
        final mask = settings.mask;
        if (mask == null) return const SizedBox.shrink();
        final map = maskMap(display, settings);
        if (!map.isUsable) return const SizedBox.shrink();
        final corners = maskShapeCorners(map, mask);
        // A target that covers the whole shape would swallow the interior drag
        // that moves it, so each corner is capped at a third of the shape's
        // shorter side — the same rule the timeline's trim handles follow — and
        // never shrinks below the mark it draws.
        final bounds = Rect.fromPoints(
          corners.reduce(
            (a, b) => Offset(math.min(a.dx, b.dx), math.min(a.dy, b.dy)),
          ),
          corners.reduce(
            (a, b) => Offset(math.max(a.dx, b.dx), math.max(a.dy, b.dy)),
          ),
        );
        final hit = math
            .min(_hitSize(context), math.min(bounds.width, bounds.height) / 3)
            .clamp(2 * _handleRadius, _hitSize(context));
        final centre = map.point(
          mask.centreXBasisPoints / 10000,
          mask.centreYBasisPoints / 10000,
        );
        // Every interactive child stays mounted while `enabled` is false: a
        // rebuild that removed them mid-gesture disposed the recognizer and a
        // drag died after its first sample. The overlay only has to ignore
        // input, not disappear.
        return Stack(
          clipBehavior: Clip.none,
          children: [
            Positioned.fill(
              child: IgnorePointer(
                child: CustomPaint(
                  key: const ValueKey('viewer-mask-shape'),
                  painter: MaskShapePainter(
                    map: map,
                    mask: mask,
                    centre: centre,
                  ),
                ),
              ),
            ),
            _interior(map, corners),
            for (final (index, corner) in corners.indexed)
              _handle(
                handleKey: const [
                  'viewer-mask-handle-tl',
                  'viewer-mask-handle-tr',
                  'viewer-mask-handle-bl',
                  'viewer-mask-handle-br',
                ][index],
                centre: _clampTo(display, corner),
                cursor: index == 0 || index == 3
                    ? SystemMouseCursors.resizeUpLeft
                    : SystemMouseCursors.resizeUpRight,
                hit: hit,
                onStart: (global) => _begin(_MaskDrag.resize, global),
              ),
            _handle(
              handleKey: 'viewer-mask-handle-rotate',
              centre: _clampTo(display, _rotateHandleCentre(map, mask)),
              cursor: SystemMouseCursors.grab,
              rotate: true,
              hit: hit,
              onStart: (global) => _begin(_MaskDrag.rotate, global),
            ),
          ],
        );
      },
    );
  }

  Widget _handle({
    required Offset centre,
    required MouseCursor cursor,
    required ValueChanged<Offset> onStart,
    required double hit,
    bool rotate = false,
    String? handleKey,
  }) {
    final mark = (rotate ? _handleRadius + 2 : _handleRadius) * 2;
    return Positioned(
      key: handleKey == null ? null : ValueKey(handleKey),
      left: centre.dx - hit / 2,
      top: centre.dy - hit / 2,
      width: hit,
      height: hit,
      child: MouseRegion(
        cursor: cursor,
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          dragStartBehavior: DragStartBehavior.down,
          onPanStart: (details) => onStart(details.globalPosition),
          onPanUpdate: _update,
          onPanEnd: (_) => _finish(),
          onPanCancel: _finish,
          // The painted handle keeps its size inside a larger target, so only
          // what the pointer can reach changed.
          child: Center(
            child: SizedBox(
              width: mark,
              height: mark,
              child: DecoratedBox(
                decoration: BoxDecoration(
                  color: rotate ? OrColors.surface : OrColors.background,
                  shape: rotate ? BoxShape.circle : BoxShape.rectangle,
                  border: Border.all(color: OrColors.selection, width: 1.5),
                  borderRadius: rotate
                      ? null
                      : BorderRadius.circular(OrRadii.small / 2),
                ),
                child: rotate
                    ? const Icon(
                        Icons.rotate_right,
                        size: 11,
                        color: OrColors.selection,
                      )
                    : null,
              ),
            ),
          ),
        ),
      ),
    );
  }

  /// The interior drag covers the shape's own footprint, not its axis-aligned
  /// bounding box: a rotated or skewed mask would otherwise swallow pointer
  /// presses that land nowhere near what the person is looking at.
  Widget _interior(MaskMap map, List<Offset> corners) {
    final bounds = Rect.fromLTRB(
      corners.map((corner) => corner.dx).reduce(math.min),
      corners.map((corner) => corner.dy).reduce(math.min),
      corners.map((corner) => corner.dx).reduce(math.max),
      corners.map((corner) => corner.dy).reduce(math.max),
    );
    final area = Rect.fromCenter(
      center: bounds.center,
      width: math.max(bounds.width, 1),
      height: math.max(bounds.height, 1),
    );
    return Positioned.fromRect(
      rect: area,
      child: MouseRegion(
        cursor: SystemMouseCursors.move,
        child: GestureDetector(
          behavior: HitTestBehavior.translucent,
          dragStartBehavior: DragStartBehavior.down,
          onPanStart: (details) =>
              _begin(_MaskDrag.move, details.globalPosition),
          onPanUpdate: _update,
          onPanEnd: (_) => _finish(),
          child: const SizedBox.expand(),
        ),
      ),
    );
  }

  /// A pan reported from the slop-crossing point would lose the first ~36 px of
  /// the gesture, so every detector starts at the pointer-down point and the
  /// shape follows the hand from where it landed.
  void _begin(_MaskDrag kind, Offset global) {
    if (!widget.enabled) return;
    final base = widget.settings;
    final mask = base.mask;
    if (mask == null) return;
    final uv = maskMap(_displaySize(), base).unmap(_localPosition(global));
    if (uv == null) return;
    setState(() {
      _drag = kind;
      _dragStartSettings = base;
      _draft = base;
      _dragStartUv = uv;
      _edited = false;
      _startAngle = math.atan2(
        uv.dy - mask.centreYBasisPoints / 10000,
        uv.dx - mask.centreXBasisPoints / 10000,
      );
    });
  }

  Size _displaySize() {
    final renderBox = context.findRenderObject() as RenderBox?;
    return renderBox?.size ?? Size.zero;
  }

  /// A pointer position in the overlay's own coordinates.
  ///
  /// A gesture reports global positions, and the mask map is in the frame's
  /// local space. The transform overlay never notices because it only ever uses
  /// the *difference* between two pointer samples, where the offset cancels; a
  /// mask has to place an absolute point, so the conversion is mandatory here —
  /// without it every drag is displaced by wherever the viewer sits on screen.
  Offset _localPosition(Offset global) {
    final renderBox = context.findRenderObject() as RenderBox?;
    if (renderBox == null) return global;
    return renderBox.globalToLocal(global);
  }

  void _update(DragUpdateDetails details) {
    final base = _dragStartSettings;
    final startUv = _dragStartUv;
    final drag = _drag;
    final mask = base?.mask;
    if (base == null || startUv == null || drag == null || mask == null) return;
    // Measured against the value the gesture began with, never against the last
    // sample: a mask that resized itself while remapping would feed its own
    // output back into the pointer and drift.
    final uv = maskMap(
      _displaySize(),
      base,
    ).unmap(_localPosition(details.globalPosition));
    if (uv == null) return;
    final centreX = mask.centreXBasisPoints / 10000;
    final centreY = mask.centreYBasisPoints / 10000;
    switch (drag) {
      case _MaskDrag.move:
        // The inspector's own mask fields accept 0–100 %, so a drag stops where
        // they stop. A centre the panel would refuse to parse is a value the
        // person could no longer edit by hand.
        _publish(
          withMask(
            base,
            centreXBasisPoints: ((centreX + uv.dx - startUv.dx) * 10000)
                .clamp(0.0, _maxCentreBasisPoints)
                .round(),
            centreYBasisPoints: ((centreY + uv.dy - startUv.dy) * 10000)
                .clamp(0.0, _maxCentreBasisPoints)
                .round(),
          ),
        );
      case _MaskDrag.resize:
        // Both axes resize about the centre, the same rule the transform box's
        // corner handles follow, so the shape does not jump when the pointer
        // grabs a corner.
        _publish(
          withMask(
            base,
            widthBasisPoints: ((uv.dx - centreX).abs() * 20000)
                .clamp(1.0, _maxSizeBasisPoints)
                .round(),
            heightBasisPoints: ((uv.dy - centreY).abs() * 20000)
                .clamp(1.0, _maxSizeBasisPoints)
                .round(),
          ),
        );
      case _MaskDrag.rotate:
        final angle = math.atan2(uv.dy - centreY, uv.dx - centreX);
        var degrees =
            mask.rotationMilliDegrees / 1000 +
            (angle - _startAngle) * 180 / math.pi;
        if (HardwareKeyboard.instance.isShiftPressed) {
          degrees = (degrees / 15).round() * 15;
        }
        _publish(
          withMask(
            base,
            rotationMilliDegrees: (degrees * 1000)
                .clamp(-360000.0, 360000.0)
                .round(),
          ),
        );
    }
  }

  void _publish(ProjectTimelineVisualSettings next) {
    setState(() {
      _draft = next;
      if (next.mask != _dragStartSettings?.mask) _edited = true;
    });
    widget.onPreview?.call(next);
  }

  void _finish() {
    final committed = _edited ? _draft : null;
    setState(() {
      _drag = null;
      _draft = null;
      _dragStartSettings = null;
      _dragStartUv = null;
      _edited = false;
    });
    if (committed != null && widget.enabled) widget.onCommit(committed);
  }

  /// The shape's top edge midpoint, pushed out along its own normal, so the
  /// rotate handle travels with the mask instead of sitting at a fixed offset
  /// from the layer's centre.
  Offset _rotateHandleCentre(MaskMap map, ProjectTimelineMask mask) {
    final top = map.point(
      mask.centreXBasisPoints / 10000,
      mask.centreYBasisPoints / 10000 - mask.heightBasisPoints / 20000,
    );
    final centre = map.point(
      mask.centreXBasisPoints / 10000,
      mask.centreYBasisPoints / 10000,
    );
    final outward = top - centre;
    final length = outward.distance;
    if (length < 1) return top - const Offset(0, _rotateOffset);
    return top + outward / length * _rotateOffset;
  }

  Offset _clampTo(Size display, Offset point) {
    final inset = _handleRadius + 2;
    return Offset(
      point.dx.clamp(inset, math.max(inset, display.width - inset)),
      point.dy.clamp(inset, math.max(inset, display.height - inset)),
    );
  }
}

/// Draws the shape exactly where `mask_coverage` in the compositor will cut.
class MaskShapePainter extends CustomPainter {
  const MaskShapePainter({
    required this.map,
    required this.mask,
    required this.centre,
  });

  final MaskMap map;
  final ProjectTimelineMask mask;
  final Offset centre;

  @override
  void paint(Canvas canvas, Size size) {
    final path = Path();
    if (mask.shape == ProjectMaskShape.ellipse) {
      const steps = 64;
      final uv = maskShapeUv(mask, ellipseSegments: steps);
      for (var index = 0; index < uv.length; index++) {
        final point = map.point(uv[index].dx, uv[index].dy);
        if (index == 0) {
          path.moveTo(point.dx, point.dy);
        } else {
          path.lineTo(point.dx, point.dy);
        }
      }
    } else {
      final corners = maskShapeCorners(map, mask);
      path.moveTo(corners.first.dx, corners.first.dy);
      for (final corner in corners.skip(1)) {
        path.lineTo(corner.dx, corner.dy);
      }
    }
    path.close();
    canvas.drawPath(
      path,
      Paint()..color = OrColors.selection.withValues(alpha: 0.12),
    );
    canvas.drawPath(
      path,
      Paint()
        ..color = OrColors.selection
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.5,
    );
    // The centre cross marks what the interior drag moves, so the shape does
    // not read as draggable only at its edges.
    final cross = Paint()..color = OrColors.selection;
    canvas.drawLine(
      Offset(centre.dx - 5, centre.dy),
      Offset(centre.dx + 5, centre.dy),
      cross,
    );
    canvas.drawLine(
      Offset(centre.dx, centre.dy - 5),
      Offset(centre.dx, centre.dy + 5),
      cross,
    );
  }

  @override
  bool shouldRepaint(covariant MaskShapePainter oldDelegate) =>
      oldDelegate.map != map ||
      oldDelegate.mask != mask ||
      oldDelegate.centre != centre;
}

/// The affine map from a mask's layer coordinates to the drawn frame.
///
/// A mask is geometry in the layer's untransformed space — its centre and size
/// are basis points of the layer — and its own rotation turns the shape inside
/// that space. The layer then scales and rotates the whole space, so a
/// non-uniform scale turns a rotated mask into a parallelogram. Carrying the
/// frame (`(0, 0)` in layer coordinates and the two full-extent screen vectors)
/// keeps that exact, and makes [unmap] the same inverse the shader's
/// `mask_coverage` applies in the other direction.
@immutable
class MaskMap {
  const MaskMap({
    required this.origin,
    required this.axisX,
    required this.axisY,
  });

  /// Screen point of layer coordinate `(0, 0)`: the clip's top-left corner.
  final Offset origin;

  /// Screen vector from `(0, 0)` to `(1, 0)`: one full clip width.
  final Offset axisX;

  /// Screen vector from `(0, 0)` to `(0, 1)`: one full clip height, downward.
  final Offset axisY;

  Offset point(double u, double v) => origin + axisX * u + axisY * v;

  /// False when the clip is scaled or rotated to nothing, where no pointer
  /// position has a mask coordinate and every gesture would divide by zero.
  bool get isUsable => determinant.abs() > 1e-6;

  double get determinant => axisX.dx * axisY.dy - axisX.dy * axisY.dx;

  /// The layer coordinates of a screen point, or null when degenerate.
  Offset? unmap(Offset point) {
    final det = determinant;
    if (!isUsable) return null;
    final dx = point.dx - origin.dx;
    final dy = point.dy - origin.dy;
    return Offset(
      (axisY.dy * dx - axisY.dx * dy) / det,
      (-axisX.dy * dx + axisX.dx * dy) / det,
    );
  }

  @override
  bool operator ==(Object other) =>
      other is MaskMap &&
      other.origin == origin &&
      other.axisX == axisX &&
      other.axisY == axisY;

  @override
  int get hashCode => Object.hash(origin, axisX, axisY);
}

/// Where a clip's mask lands inside the drawn frame.
///
/// Layer coordinate `(0, 0)` is the clip's top-left and `v` runs down — the
/// same convention `mask_coverage` reads, so a drag and a render agree about
/// where the shape is.
MaskMap maskMap(Size display, ProjectTimelineVisualSettings settings) {
  final box = transformBox(display, settings);
  final rotation = settings.rotationMilliDegrees / 1000 * math.pi / 180;
  return MaskMap(
    origin: rotatePoint(box.topLeft, box.center, rotation),
    axisX: rotateVector(Offset(box.width, 0), rotation),
    axisY: rotateVector(Offset(0, box.height), rotation),
  );
}

/// The four corners of a mask in layer coordinates, in the order the handles are
/// keyed: top-left, top-right, bottom-left, bottom-right.
///
/// The shader rotates the offset from the centre by the mask's angle and then
/// measures normalised distance, so the shape's own axes are that rotated
/// basis. A non-uniform layer scale maps them to a parallelogram, which is what
/// the compositor draws.
List<Offset> maskShapeUv(ProjectTimelineMask mask, {int ellipseSegments = 0}) {
  final centre = Offset(
    mask.centreXBasisPoints / 10000,
    mask.centreYBasisPoints / 10000,
  );
  final angle = mask.rotationMilliDegrees / 1000 * math.pi / 180;
  final cos = math.cos(angle);
  final sin = math.sin(angle);
  final halfWidth = mask.widthBasisPoints / 20000;
  final halfHeight = mask.heightBasisPoints / 20000;
  final axisX = Offset(cos * halfWidth, sin * halfWidth);
  final axisY = Offset(-sin * halfHeight, cos * halfHeight);
  if (ellipseSegments > 0) {
    return [
      for (var step = 0; step <= ellipseSegments; step++)
        centre +
            axisX * math.cos(step / ellipseSegments * 2 * math.pi) +
            axisY * math.sin(step / ellipseSegments * 2 * math.pi),
    ];
  }
  return [
    centre - axisX - axisY,
    centre + axisX - axisY,
    centre - axisX + axisY,
    centre + axisX + axisY,
  ];
}

/// The same corners in screen space.
List<Offset> maskShapeCorners(MaskMap map, ProjectTimelineMask mask) => [
  for (final corner in maskShapeUv(mask)) map.point(corner.dx, corner.dy),
];

/// A visual settings value with only the mask fields replaced.
///
/// Like `withTransform` this is `copyWith`: the gesture mentions a few numbers
/// of a shape and must not write back a grade, a key or a curve it never showed.
/// The write flag is stated here rather than inherited, because the viewer never
/// displayed a mask before — a value that left `updateMask` false would be a
/// command the bridge correctly refuses to apply.
ProjectTimelineVisualSettings withMask(
  ProjectTimelineVisualSettings base, {
  int? centreXBasisPoints,
  int? centreYBasisPoints,
  int? widthBasisPoints,
  int? heightBasisPoints,
  int? rotationMilliDegrees,
}) {
  final mask = base.mask ?? const ProjectTimelineMask();
  return base.copyWith(
    mask: mask.copyWith(
      centreXBasisPoints: centreXBasisPoints,
      centreYBasisPoints: centreYBasisPoints,
      widthBasisPoints: widthBasisPoints,
      heightBasisPoints: heightBasisPoints,
      rotationMilliDegrees: rotationMilliDegrees,
    ),
    updateMask: true,
  );
}

/// The mask centre's limit, in basis points. The inspector's own fields accept
/// 0–100 %, so a drag stops where they stop.
const double _maxCentreBasisPoints = 10000;

/// `Mask::MAX_SIZE_BASIS_POINTS` in Rust: a shape may exceed the layer so a mask
/// can cover the whole picture with room to slide.
const double _maxSizeBasisPoints = 20000;

Offset rotatePoint(Offset point, Offset centre, double rotation) {
  final dx = point.dx - centre.dx;
  final dy = point.dy - centre.dy;
  final cos = math.cos(rotation);
  final sin = math.sin(rotation);
  return Offset(
    centre.dx + dx * cos - dy * sin,
    centre.dy + dx * sin + dy * cos,
  );
}

Offset rotateVector(Offset vector, double rotation) {
  final cos = math.cos(rotation);
  final sin = math.sin(rotation);
  return Offset(
    vector.dx * cos - vector.dy * sin,
    vector.dx * sin + vector.dy * cos,
  );
}
