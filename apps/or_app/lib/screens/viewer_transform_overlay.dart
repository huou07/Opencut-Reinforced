import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../project/project_gateway.dart';
import 'viewer_overlay_geometry.dart';

/// Direct manipulation of the selected clip inside the viewer.
///
/// The box shows where the compositor will draw the clip: the clip's rectangle
/// scaled and rotated around its stored anchor and translated by its transform.
/// Dragging the interior moves it, dragging a corner scales it, and dragging the
/// handle above the top edge rotates it. Every gesture ends with a single
/// committed settings value, so a drag produces one command rather than one
/// command per pointer sample.
///
/// Coordinates are expressed in the canvas the clip stores: transformations are
/// computed from the clip's visual settings and the displayed frame's size, so
/// the result stays exact at every preview zoom and window size. Positive
/// `yMilliCanvas` moves the layer DOWN, matching the renderer.
class ViewerTransformOverlay extends StatefulWidget {
  const ViewerTransformOverlay({
    super.key,
    required this.canvasSize,
    required this.settings,
    required this.onCommit,
    this.onPreview,
    this.enabled = true,
    this.baseRectCanvas,
    this.cornerHandleKeys,
    this.rotateHandleKey = 'viewer-transform-handle-rotate',
    this.interiorKey,
    this.onDoubleTap,
  });

  /// Sequence resolution. The overlay itself is laid over the drawn frame, so
  /// this is the unit the stored transform is expressed in.
  final Size canvasSize;
  final ProjectTimelineVisualSettings settings;

  /// Called once per gesture, on release.
  final ValueChanged<ProjectTimelineVisualSettings> onCommit;

  /// Called during the gesture so the box follows the pointer without sending
  /// commands; a host that ignores it still gets the committed value.
  final ValueChanged<ProjectTimelineVisualSettings>? onPreview;
  final bool enabled;

  /// The rectangle to transform, expressed in canvas pixels. Null means the
  /// full frame (video and image clips); a text clip passes its text block.
  final Rect? baseRectCanvas;

  /// Override the four corner handle keys, in top-left, top-right,
  /// bottom-right, bottom-left order.
  final List<String>? cornerHandleKeys;
  final String rotateHandleKey;
  final String? interiorKey;

  /// A double click on the interior (used by text clips to open the editor).
  final VoidCallback? onDoubleTap;

  @override
  State<ViewerTransformOverlay> createState() => _ViewerTransformOverlayState();
}

enum _DragKind { move, scale, rotate }

class _ViewerTransformOverlayState extends State<ViewerTransformOverlay> {
  static const double _handleRadius = 6;

  /// How large the pointer target around a corner is, at this window's width.
  ///
  /// `docs/design/design-language.md` puts the floor at 24 px for a pointer and
  /// 44 px for touch, and the timeline's trim handles already honour it by
  /// growing the hit area while the painted bar stays thin. The transform box
  /// did not: every corner was a 12x12 box and the rotate handle 16x16, measured
  /// 2026-12-07 at both 1280x800 and 390x300. A corner a hand cannot reliably
  /// hit is a corner that does not exist, so the mark stays as it was and the
  /// target grows around it — never the other way round.
  static double _hitSize(BuildContext context) =>
      OrBreakpoints.isCompact(MediaQuery.sizeOf(context).width)
      ? OrTouchTargets.comfortable
      : OrTouchTargets.minimum;

  /// How close, in display pixels, the box edge must be to the canvas centre
  /// before it snaps. Eight pixels is about one text line of travel.
  static const double _snapDistance = 8;

  static const List<String> _defaultCornerKeys = [
    'viewer-transform-handle-tl',
    'viewer-transform-handle-tr',
    'viewer-transform-handle-br',
    'viewer-transform-handle-bl',
  ];

  _DragKind? _drag;
  ProjectTimelineVisualSettings? _draft;
  Offset? _dragStart;
  ProjectTimelineVisualSettings? _dragStartSettings;
  double _startAngle = 0;
  int _activeCorner = 0;
  bool _snappedX = false;
  bool _snappedY = false;

  /// Whether the pointer actually moved the box.
  ///
  /// `DragStartBehavior.down` starts the pan at pointer-down so a drag loses no
  /// travel, which also means a click reaches `_begin` and `_finish` without a
  /// single update. Committing there would push a command that changes nothing
  /// and leave an undo entry for selecting a clip.
  bool _edited = false;

  Offset? _tapDown;
  DateTime? _lastTapAt;
  Offset? _lastTapPosition;

  void _pointerDown(PointerDownEvent event) {
    if (event.buttons & kPrimaryButton == 0) return;
    _tapDown = event.position;
  }

  void _pointerUp(PointerUpEvent event) {
    final down = _tapDown;
    _tapDown = null;
    final onDoubleTap = widget.onDoubleTap;
    if (down == null ||
        onDoubleTap == null ||
        (down - event.position).distance > kTouchSlop) {
      return;
    }
    final now = DateTime.now();
    final lastAt = _lastTapAt;
    final lastPosition = _lastTapPosition;
    final doubleTap =
        lastAt != null &&
        lastPosition != null &&
        now.difference(lastAt) <= const Duration(milliseconds: 350) &&
        (lastPosition - event.position).distance <= kTouchSlop * 2;
    if (doubleTap) {
      _lastTapAt = null;
      _lastTapPosition = null;
      onDoubleTap();
    } else {
      _lastTapAt = now;
      _lastTapPosition = event.position;
    }
  }

  ProjectTimelineVisualSettings get _current => _draft ?? widget.settings;

  Rect _baseRectDisplay(Size display) {
    final base = widget.baseRectCanvas;
    final canvas = widget.canvasSize;
    if (base == null ||
        canvas.width <= 0 ||
        canvas.height <= 0 ||
        canvas.width.isNaN ||
        canvas.height.isNaN) {
      return Offset.zero & display;
    }
    return Rect.fromLTRB(
      base.left / canvas.width * display.width,
      base.top / canvas.height * display.height,
      base.right / canvas.width * display.width,
      base.bottom / canvas.height * display.height,
    );
  }

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        final display = Size(constraints.maxWidth, constraints.maxHeight);
        final baseRect = _baseRectDisplay(display);
        final settings = _current;
        final corners = transformCorners(baseRect, display, settings);
        final bounds = boundingRectOf(corners);
        final centre = Offset(display.width / 2, display.height / 2);
        // A target that covers the whole box would swallow the interior drag
        // that moves it, so each corner is capped at half of the box's shorter
        // side: a caption about one line tall still gets the full pointer floor
        // while its middle stays grabbable.
        final hit = math
            .min(_hitSize(context), math.min(bounds.width, bounds.height) / 2)
            .clamp(2 * _handleRadius, _hitSize(context));
        final cornerKeys = widget.cornerHandleKeys ?? _defaultCornerKeys;
        final handleCentres = _cornerHandleCentres(corners, display);
        return Stack(
          clipBehavior: Clip.none,
          children: [
            // Every interactive child stays mounted while `enabled` is false.
            // A rebuild that removed them mid-gesture disposed the recognizer
            // and a drag died after its first sample; the overlay only has to
            // ignore input, not disappear.
            if (_snappedX)
              _guide(left: centre.dx, top: 0, width: 1, height: display.height),
            if (_snappedY)
              _guide(left: 0, top: centre.dy, width: display.width, height: 1),
            Positioned.fill(
              child: IgnorePointer(
                child: CustomPaint(painter: _BoxOutlinePainter(corners)),
              ),
            ),
            _interior(display, corners, bounds),
            for (var index = 0; index < 4; index += 1)
              _handle(
                handleKey: cornerKeys[index],
                centre: handleCentres[index],
                cursor: _resizeCursor(handleCentres[index], centre),
                kind: _DragKind.scale,
                corner: index,
                hit: hit,
              ),
            _handle(
              handleKey: widget.rotateHandleKey,
              centre: _rotateHandleCentre(corners, display),
              cursor: SystemMouseCursors.grab,
              kind: _DragKind.rotate,
              hit: hit,
              rotate: true,
            ),
          ],
        );
      },
    );
  }

  Widget _guide({
    required double left,
    required double top,
    required double width,
    required double height,
  }) => Positioned(
    left: left,
    top: top,
    width: width,
    height: height,
    child: IgnorePointer(
      child: ColoredBox(color: OrColors.selection.withValues(alpha: 0.55)),
    ),
  );

  Widget _handle({
    required Offset centre,
    required MouseCursor cursor,
    required _DragKind kind,
    required double hit,
    int corner = 0,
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
          onPanStart: (details) =>
              _begin(kind, details.globalPosition, corner: corner),
          onPanUpdate: _update,
          onPanEnd: (_) => _finish(),
          onPanCancel: _finish,
          // The mark keeps its size inside a larger target, so the box looks the
          // same and only what the pointer can reach changed.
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

  MouseCursor _resizeCursor(Offset corner, Offset centre) =>
      corner.dx < centre.dx
      ? (corner.dy < centre.dy
            ? SystemMouseCursors.resizeUpLeft
            : SystemMouseCursors.resizeDownLeft)
      : (corner.dy < centre.dy
            ? SystemMouseCursors.resizeUpRight
            : SystemMouseCursors.resizeDownRight);

  Widget _interior(Size display, List<Offset> corners, Rect bounds) {
    final visible = bounds.intersect(Offset.zero & display);
    if (visible.width <= 0 || visible.height <= 0) {
      return const SizedBox.shrink();
    }
    final localPolygon = [for (final point in corners) point - visible.topLeft];
    final interior = GestureDetector(
      behavior: HitTestBehavior.translucent,
      dragStartBehavior: DragStartBehavior.down,
      onPanStart: (details) => _begin(_DragKind.move, details.globalPosition),
      onPanUpdate: _update,
      onPanEnd: (_) => _finish(),
      onPanCancel: _finish,
      child: const SizedBox.expand(),
    );
    return Positioned.fromRect(
      rect: visible,
      child: ClipPath(
        clipper: _PolygonClipper(localPolygon),
        child: MouseRegion(
          key: widget.interiorKey == null
              ? null
              : ValueKey<String>(widget.interiorKey!),
          cursor: SystemMouseCursors.move,
          child: widget.onDoubleTap == null
              ? interior
              : Listener(
                  behavior: HitTestBehavior.translucent,
                  onPointerDown: _pointerDown,
                  onPointerUp: _pointerUp,
                  child: interior,
                ),
        ),
      ),
    );
  }

  /// A pan reported from the slop-crossing point would lose the first ~36 px of
  /// the gesture, so every detector starts the drag at the pointer-down point
  /// and the box follows the hand from where it landed.
  void _begin(_DragKind kind, Offset global, {int corner = 0}) {
    if (!widget.enabled) return;
    setState(() {
      _drag = kind;
      _dragStart = global;
      _dragStartSettings = widget.settings;
      _draft = widget.settings;
      _edited = false;
      _snappedX = false;
      _snappedY = false;
      _activeCorner = corner;
      final display = overlayDisplaySize(context);
      final anchor = transformAnchorPoint(display, widget.settings);
      _startAngle = math.atan2(global.dy - anchor.dy, global.dx - anchor.dx);
    });
  }

  void _update(DragUpdateDetails details) {
    final start = _dragStart;
    final base = _dragStartSettings;
    if (start == null || base == null) return;
    final display = overlayDisplaySize(context);
    final offset = details.globalPosition - start;
    final shift = HardwareKeyboard.instance.isShiftPressed;
    switch (_drag) {
      case _DragKind.move:
        _publish(_move(base, offset, display, bypassSnap: shift));
      case _DragKind.scale:
        _publish(_scale(base, offset, display));
      case _DragKind.rotate:
        _publish(_rotate(base, details.globalPosition, display, shift));
      case null:
        break;
    }
  }

  ProjectTimelineVisualSettings _move(
    ProjectTimelineVisualSettings base,
    Offset offset,
    Size display, {
    required bool bypassSnap,
  }) {
    var x = base.xMilliCanvas + offset.dx / display.width * 1000;
    var y = base.yMilliCanvas + offset.dy / display.height * 1000;
    var snappedX = false;
    var snappedY = false;
    if (!bypassSnap) {
      final thresholdX = _snapDistance / display.width * 1000;
      final thresholdY = _snapDistance / display.height * 1000;
      if (x.abs() <= thresholdX) {
        x = 0;
        snappedX = true;
      }
      if (y.abs() <= thresholdY) {
        y = 0;
        snappedY = true;
      }
    }
    _snappedX = snappedX;
    _snappedY = snappedY;
    return withTransform(base, xMilliCanvas: x, yMilliCanvas: y);
  }

  ProjectTimelineVisualSettings _scale(
    ProjectTimelineVisualSettings base,
    Offset offset,
    Size display,
  ) {
    final baseRect = _baseRectDisplay(display);
    final corners = transformCorners(baseRect, display, base);
    final anchor = transformAnchorPoint(display, base);
    final corner = corners[_activeCorner];
    final simulated = corner + offset;
    final startDistance = math.max((corner - anchor).distance, 1);
    final factor = math.max(
      (simulated - anchor).distance / startDistance,
      0.001,
    );
    final scaleX = (base.scaleXMilli * factor).clamp(1.0, 8000.0).round();
    final scaleY = (base.scaleYMilli * factor).clamp(1.0, 8000.0).round();
    return withTransform(
      base,
      scaleXMilli: scaleX.toDouble(),
      scaleYMilli: scaleY.toDouble(),
    );
  }

  ProjectTimelineVisualSettings _rotate(
    ProjectTimelineVisualSettings base,
    Offset global,
    Size display,
    bool snap,
  ) {
    final anchor = transformAnchorPoint(display, base);
    final angle = math.atan2(global.dy - anchor.dy, global.dx - anchor.dx);
    var degrees =
        base.rotationMilliDegrees / 1000 +
        (angle - _startAngle) * 180 / math.pi;
    if (snap) degrees = (degrees / 15).round() * 15;
    final milli = (degrees * 1000).clamp(-360000.0, 360000.0);
    return withTransform(base, rotationMilliDegrees: milli);
  }

  void _publish(ProjectTimelineVisualSettings next) {
    setState(() {
      _draft = next;
      _edited = true;
    });
    widget.onPreview?.call(next);
  }

  void _finish() {
    final committed = _edited ? _draft : null;
    setState(() {
      _drag = null;
      _draft = null;
      _dragStart = null;
      _dragStartSettings = null;
      _edited = false;
      _snappedX = false;
      _snappedY = false;
    });
    if (committed != null && widget.enabled) widget.onCommit(committed);
  }

  /// Handles sit on the transformed corners, clamped only at the stage edge.
  ///
  /// Keeping them centred on the corners leaves the middle of even a one-line
  /// caption free for the move and double-click gesture; insetting them toward
  /// the centre made the four targets meet over the middle of a small text box.
  List<Offset> _cornerHandleCentres(List<Offset> corners, Size display) =>
      corners
          // A clip larger than the frame puts its corners outside the stage,
          // where the clip region makes them unreachable. Clamping keeps every
          // corner grabbable even when the box overflows.
          .map((corner) => clampToDisplay(display, corner, _handleRadius))
          .toList();

  Offset _rotateHandleCentre(List<Offset> corners, Size display) {
    final top = (corners[0] + corners[1]) / 2;
    final bottom = (corners[2] + corners[3]) / 2;
    final direction = top - bottom;
    final length = direction.distance;
    final outward = length <= 0 ? top : top + direction / length * 22;
    return clampToDisplay(display, outward, _handleRadius);
  }
}

class _BoxOutlinePainter extends CustomPainter {
  const _BoxOutlinePainter(this.corners);

  final List<Offset> corners;

  @override
  void paint(Canvas canvas, Size size) {
    if (corners.isEmpty) return;
    final paint = Paint()
      ..color = OrColors.selection
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1;
    final path = Path()..moveTo(corners.first.dx, corners.first.dy);
    for (final point in corners.skip(1)) {
      path.lineTo(point.dx, point.dy);
    }
    path.close();
    canvas.drawPath(path, paint);
  }

  @override
  bool shouldRepaint(covariant _BoxOutlinePainter oldDelegate) {
    if (oldDelegate.corners.length != corners.length) return true;
    for (var index = 0; index < corners.length; index += 1) {
      if (oldDelegate.corners[index] != corners[index]) return true;
    }
    return false;
  }
}

class _PolygonClipper extends CustomClipper<Path> {
  const _PolygonClipper(this.points);

  final List<Offset> points;

  @override
  Path getClip(Size size) {
    final path = Path();
    if (points.isEmpty) return path;
    path.moveTo(points.first.dx, points.first.dy);
    for (final point in points.skip(1)) {
      path.lineTo(point.dx, point.dy);
    }
    path.close();
    return path;
  }

  @override
  bool shouldReclip(covariant _PolygonClipper oldClipper) {
    if (oldClipper.points.length != points.length) return true;
    for (var index = 0; index < points.length; index += 1) {
      if (oldClipper.points[index] != points[index]) return true;
    }
    return false;
  }
}

/// Where the clip box lands inside the drawn frame.
///
/// The renderer treats `x_milli_canvas = 1000` as one full canvas width and
/// `y_milli_canvas` as positive DOWN, so the bounds are computed from the
/// transformed corners of the full frame.
Rect transformBox(Size display, ProjectTimelineVisualSettings settings) =>
    boundingRectOf(transformCorners(Offset.zero & display, display, settings));

/// A visual settings value with only the transform fields replaced.
///
/// This is `copyWith`, not a fresh value: the viewer moves the picture, and a
/// value rebuilt field by field silently drops whatever its author did not
/// enumerate — a mask, a key colour, a grade, a curve — on a gesture that never
/// mentioned them. The bridge would then write the dropped ones back as their
/// defaults, so moving a clip also reset its grade.
ProjectTimelineVisualSettings withTransform(
  ProjectTimelineVisualSettings base, {
  double? xMilliCanvas,
  double? yMilliCanvas,
  double? scaleXMilli,
  double? scaleYMilli,
  double? rotationMilliDegrees,
}) => base.copyWith(
  xMilliCanvas: (xMilliCanvas ?? base.xMilliCanvas).round(),
  yMilliCanvas: (yMilliCanvas ?? base.yMilliCanvas).round(),
  scaleXMilli: (scaleXMilli ?? base.scaleXMilli).round(),
  scaleYMilli: (scaleYMilli ?? base.scaleYMilli).round(),
  rotationMilliDegrees: (rotationMilliDegrees ?? base.rotationMilliDegrees)
      .round(),
);
