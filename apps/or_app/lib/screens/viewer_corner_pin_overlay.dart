import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../project/project_gateway.dart';
import 'viewer_mask_overlay.dart' show MaskMap, maskMap;

/// Direct manipulation of the selected clip's four corners inside the viewer.
///
/// This is the gesture corner pin exists for. A pin typed as eight percentages
/// in the inspector is a guess about a surface the person is looking at; a pin
/// placed on the preview is the corners of the thing on screen. Each handle is
/// one corner, the interior moves all four together, and the picture is not sent
/// anywhere until the pointer is released — the same discipline the mask and
/// transform overlays follow, so a drag is one command rather than one per
/// sample.
class ViewerCornerPinOverlay extends StatefulWidget {
  const ViewerCornerPinOverlay({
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

  /// Called during the gesture so the corners follow the pointer without sending
  /// commands; a host that ignores it still gets the committed value.
  final ValueChanged<ProjectTimelineVisualSettings>? onPreview;
  final bool enabled;

  @override
  State<ViewerCornerPinOverlay> createState() => _ViewerCornerPinOverlayState();
}

enum _PinDrag { move, corner }

class _ViewerCornerPinOverlayState extends State<ViewerCornerPinOverlay> {
  static const double _handleRadius = 6;

  /// How large the pointer target around a corner is, at this window's width.
  ///
  /// A pinned corner is the only way to state where a corner goes, so the same
  /// floor the transform box and the mask overlay now honour applies here too:
  /// the mark stays 12 px and the target grows to 24 px for a pointer and 44 px
  /// for touch, measured 2026-12-07 at 1280x800 and 390x300.
  static double _hitSize(BuildContext context) =>
      OrBreakpoints.isCompact(MediaQuery.sizeOf(context).width)
      ? OrTouchTargets.comfortable
      : OrTouchTargets.minimum;

  /// Which corner the current gesture holds, or null when it moves all four.
  int? _corner;
  _PinDrag? _drag;
  ProjectTimelineVisualSettings? _draft;
  ProjectTimelineVisualSettings? _dragStartSettings;
  Offset? _dragStartUv;

  /// Whether the pointer actually changed the value.
  ///
  /// `DragStartBehavior.down` starts the pan at pointer-down so a drag loses no
  /// travel, which also means a click reaches `_begin` and `_finish` without an
  /// update. Committing there would push a command that changes nothing and
  /// leave an undo entry for a selection.
  bool _edited = false;

  ProjectTimelineVisualSettings get _current => _draft ?? widget.settings;

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        final display = Size(constraints.maxWidth, constraints.maxHeight);
        final settings = _current;
        final pin = settings.cornerPin;
        if (pin == null) return const SizedBox.shrink();
        final map = maskMap(display, settings);
        if (!map.isUsable) return const SizedBox.shrink();
        final corners = _screenCorners(map, pin);
        // A target that covers the whole quad would swallow the interior drag
        // that moves it, so each corner is capped at a third of the quad's
        // shorter side, and never shrinks below the mark it draws.
        final bounds = corners.isEmpty
            ? Rect.zero
            : Rect.fromPoints(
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
                  key: const ValueKey('viewer-corner-pin-shape'),
                  painter: CornerPinPainter(corners: corners),
                ),
              ),
            ),
            _interior(corners),
            for (final (index, corner) in corners.indexed)
              _handle(
                handleKey: const [
                  'viewer-corner-pin-handle-tl',
                  'viewer-corner-pin-handle-tr',
                  'viewer-corner-pin-handle-br',
                  'viewer-corner-pin-handle-bl',
                ][index],
                centre: _clampTo(display, corner),
                hit: hit,
                onStart: (global) => _begin(_PinDrag.corner, global, index),
              ),
          ],
        );
      },
    );
  }

  /// Where each pinned corner lands on screen.
  ///
  /// A pin's numbers are basis points of the layer's own untransformed space,
  /// and the compositor applies the pin there before the layer is moved, scaled
  /// or turned — so the same affine that carries a mask's layer coordinates to
  /// the frame carries these, and a pin and a mask on one clip stay in the same
  /// space.
  List<Offset> _screenCorners(MaskMap map, ProjectTimelineCornerPin pin) => [
    for (final corner in pin.corners)
      map.point(corner.xBasisPoints / 10000, corner.yBasisPoints / 10000),
  ];

  Widget _handle({
    required Offset centre,
    required ValueChanged<Offset> onStart,
    required double hit,
    String? handleKey,
  }) {
    return Positioned(
      key: handleKey == null ? null : ValueKey(handleKey),
      left: centre.dx - hit / 2,
      top: centre.dy - hit / 2,
      width: hit,
      height: hit,
      child: MouseRegion(
        cursor: SystemMouseCursors.precise,
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          dragStartBehavior: DragStartBehavior.down,
          onPanStart: (details) => onStart(details.globalPosition),
          onPanUpdate: _update,
          onPanEnd: (_) => _finish(),
          onPanCancel: _finish,
          // The square the person sees stays 12 px; only the area their finger
          // can find grew.
          child: Center(
            child: SizedBox(
              width: _handleRadius * 2,
              height: _handleRadius * 2,
              child: DecoratedBox(
                decoration: BoxDecoration(
                  color: OrColors.surface,
                  border: Border.all(color: OrColors.selection, width: 1.5),
                  borderRadius: BorderRadius.circular(OrRadii.small / 2),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  /// The interior drag moves all four corners, which is how a pin is positioned
  /// once its shape is right. It covers the quad's own footprint rather than its
  /// axis-aligned bounding box: a pinned layer is not a rectangle, and a box
  /// would swallow presses that land nowhere near what the person is looking at.
  Widget _interior(List<Offset> corners) {
    final path = Path()..moveTo(corners.first.dx, corners.first.dy);
    for (final corner in corners.skip(1)) {
      path.lineTo(corner.dx, corner.dy);
    }
    path.close();
    final bounds = path.getBounds();
    return Positioned.fromRect(
      rect: Rect.fromCenter(
        center: bounds.center,
        width: math.max(bounds.width, 1),
        height: math.max(bounds.height, 1),
      ),
      child: MouseRegion(
        cursor: SystemMouseCursors.move,
        child: GestureDetector(
          behavior: HitTestBehavior.translucent,
          dragStartBehavior: DragStartBehavior.down,
          onPanStart: (details) =>
              _begin(_PinDrag.move, details.globalPosition, null),
          onPanUpdate: _update,
          onPanEnd: (_) => _finish(),
          child: const SizedBox.expand(),
        ),
      ),
    );
  }

  /// A pan reported from the slop-crossing point would lose the first ~36 px of
  /// the gesture, so every detector starts at the pointer-down point and the
  /// corners follow the hand from where it landed.
  void _begin(_PinDrag kind, Offset global, int? corner) {
    if (!widget.enabled) return;
    final base = widget.settings;
    if (base.cornerPin == null) return;
    final uv = maskMap(_displaySize(), base).unmap(_localPosition(global));
    if (uv == null) return;
    setState(() {
      _drag = kind;
      _corner = corner;
      _dragStartSettings = base;
      _draft = base;
      _dragStartUv = uv;
      _edited = false;
    });
  }

  Size _displaySize() {
    final renderBox = context.findRenderObject() as RenderBox?;
    return renderBox?.size ?? Size.zero;
  }

  /// A pointer position in the overlay's own coordinates.
  ///
  /// A gesture reports global positions and the pin is in the frame's local
  /// space, so the conversion is mandatory: without it every drag is displaced
  /// by wherever the viewer sits on the screen.
  Offset _localPosition(Offset global) {
    final renderBox = context.findRenderObject() as RenderBox?;
    if (renderBox == null) return global;
    return renderBox.globalToLocal(global);
  }

  void _update(DragUpdateDetails details) {
    final base = _dragStartSettings;
    final startUv = _dragStartUv;
    final drag = _drag;
    final pin = base?.cornerPin;
    if (base == null || startUv == null || drag == null || pin == null) return;
    // Measured against the value the gesture began with, never against the last
    // sample: a pin that warped its own mapping would feed its output back into
    // the pointer and drift.
    final uv = maskMap(
      _displaySize(),
      base,
    ).unmap(_localPosition(details.globalPosition));
    if (uv == null) return;
    switch (drag) {
      case _PinDrag.move:
        final delta = uv - startUv;
        final moved = pin.copyWith(
          topLeft: _shift(pin.topLeft, delta),
          topRight: _shift(pin.topRight, delta),
          bottomRight: _shift(pin.bottomRight, delta),
          bottomLeft: _shift(pin.bottomLeft, delta),
        );
        _publish(moved, base);
      case _PinDrag.corner:
        final index = _corner;
        if (index == null) return;
        // Measured from the corner the gesture grabbed rather than set to the
        // pointer's absolute position. The two differ only because a corner
        // outside the frame has its handle pinned inside it for reachability,
        // and there the absolute form would snap the corner onto the pointer by
        // however far it was off-screen — a jump the hand did not ask for.
        _publish(
          pin.withCorner(index, _shift(pin.corners[index], uv - startUv)),
          base,
        );
    }
  }

  static ProjectCorner _shift(ProjectCorner corner, Offset delta) => _fromUv(
    Offset(
      corner.xBasisPoints / 10000 + delta.dx,
      corner.yBasisPoints / 10000 + delta.dy,
    ),
  );

  /// Layer coordinates to a stored corner, bounded where the core bounds it.
  ///
  /// The limit is `CornerPin::MAX_BASIS_POINTS`, ten layer widths: far enough
  /// that a pin may lean a corner well off the frame, close enough that a slip
  /// of the hand cannot store a number no one can recognise as a mistake.
  static ProjectCorner _fromUv(Offset uv) => ProjectCorner(
    xBasisPoints: (uv.dx * 10000)
        .clamp(-_maxBasisPoints, _maxBasisPoints)
        .round(),
    yBasisPoints: (uv.dy * 10000)
        .clamp(-_maxBasisPoints, _maxBasisPoints)
        .round(),
  );

  void _publish(
    ProjectTimelineCornerPin next,
    ProjectTimelineVisualSettings base,
  ) {
    // A quad the compositor cannot solve is not published: the shape would jump
    // back on release, so the corners stop where they stop being a quad rather
    // than sliding to a place the engine refuses.
    if (!next.isValid) return;
    final value = withCornerPin(base, next);
    setState(() {
      _draft = value;
      if (next != _dragStartSettings?.cornerPin) _edited = true;
    });
    widget.onPreview?.call(value);
  }

  void _finish() {
    final committed = _edited ? _draft : null;
    setState(() {
      _drag = null;
      _corner = null;
      _draft = null;
      _dragStartSettings = null;
      _dragStartUv = null;
      _edited = false;
    });
    if (committed != null && widget.enabled) widget.onCommit(committed);
  }

  Offset _clampTo(Size display, Offset point) {
    final inset = _handleRadius + 2;
    return Offset(
      point.dx.clamp(inset, math.max(inset, display.width - inset)),
      point.dy.clamp(inset, math.max(inset, display.height - inset)),
    );
  }
}

/// `CornerPin::MAX_BASIS_POINTS` in Rust, which is ten layer widths.
const int _maxBasisPoints = 100000;

/// Draws the pinned quad where the compositor will put it.
class CornerPinPainter extends CustomPainter {
  const CornerPinPainter({required this.corners});

  final List<Offset> corners;

  @override
  void paint(Canvas canvas, Size size) {
    if (corners.length != 4) return;
    final path = Path()..moveTo(corners.first.dx, corners.first.dy);
    for (final corner in corners.skip(1)) {
      path.lineTo(corner.dx, corner.dy);
    }
    path.close();
    canvas.drawPath(
      path,
      Paint()..color = OrColors.selection.withValues(alpha: 0.08),
    );
    canvas.drawPath(
      path,
      Paint()
        ..color = OrColors.selection
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.5,
    );
  }

  @override
  bool shouldRepaint(covariant CornerPinPainter oldDelegate) =>
      !_sameCorners(oldDelegate.corners, corners);

  static bool _sameCorners(List<Offset> a, List<Offset> b) {
    if (a.length != b.length) return false;
    for (var index = 0; index < a.length; index++) {
      if (a[index] != b[index]) return false;
    }
    return true;
  }
}

/// A visual settings value with only the pin replaced.
///
/// Like `withTransform` and `withMask` this is `copyWith`: a gesture touches four
/// corners and must not write back a grade, a key, a curve or a mask it never
/// showed. The write flag is stated here rather than inherited, because a value
/// that left `updateCornerPin` false would be a command the bridge correctly
/// refuses to apply.
ProjectTimelineVisualSettings withCornerPin(
  ProjectTimelineVisualSettings base,
  ProjectTimelineCornerPin pin,
) => base.copyWith(cornerPin: pin, updateCornerPin: true);
