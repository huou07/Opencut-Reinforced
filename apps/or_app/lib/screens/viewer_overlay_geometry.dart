import 'dart:math' as math;

import 'package:flutter/widgets.dart';

import '../project/project_gateway.dart';

/// The geometry the three viewer overlays share.
///
/// The transform box, the mask and the corner pin all sit on the same drawn
/// frame and all convert a pointer into that frame's coordinates, keep a handle
/// inside it, and rotate a point around a centre. Each wrote its own copy of
/// those four functions — `_displaySize`, `_localPosition`, `_clampTo` and
/// `_rotatePoint`/`rotatePoint` — and the copies were identical to the character.
/// A viewer whose three overlays disagree by a pixel about where the frame starts
/// is a drag that lands somewhere else than the handle the person aimed at, so
/// the rules are here, once.

/// The size of the box this overlay is laid out in.
Size overlayDisplaySize(BuildContext context) {
  final renderBox = context.findRenderObject() as RenderBox?;
  return renderBox?.size ?? Size.zero;
}

/// A pointer position in the overlay's own coordinates.
///
/// A gesture reports global positions and the overlays work in the frame's local
/// space. The transform box never noticed because it only uses the *difference*
/// between two pointer samples, where the offset cancels; a mask and a pin place
/// absolute points, so the conversion is mandatory — without it every drag is
/// displaced by wherever the viewer sits on screen.
Offset overlayLocalPosition(BuildContext context, Offset global) {
  final renderBox = context.findRenderObject() as RenderBox?;
  if (renderBox == null) return global;
  return renderBox.globalToLocal(global);
}

/// [point], kept far enough inside [display] that a handle centred on it stays
/// grabbable.
///
/// A clip larger than the frame puts its corners outside the stage, where the
/// clip region makes them unreachable; clamping keeps every corner reachable even
/// when the box overflows.
Offset clampToDisplay(Size display, Offset point, double handleRadius) {
  final inset = handleRadius + 2;
  return Offset(
    point.dx.clamp(inset, math.max(inset, display.width - inset)),
    point.dy.clamp(inset, math.max(inset, display.height - inset)),
  );
}

/// [point] turned by [rotation] radians around [centre].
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

/// Where the layer's anchor lands on the displayed frame.
///
/// `y_milli_canvas` is a screen measurement: positive y moves the layer DOWN,
/// matching the renderer's own negation into clip space.
Offset transformAnchorPoint(
  Size display,
  ProjectTimelineVisualSettings settings,
) {
  final anchor = Offset(
    display.width * settings.anchorXBasisPoints / 10000,
    display.height * settings.anchorYBasisPoints / 10000,
  );
  return Offset(
    anchor.dx + settings.xMilliCanvas / 1000 * display.width,
    anchor.dy + settings.yMilliCanvas / 1000 * display.height,
  );
}

/// Applies the clip transform to one point of the displayed frame.
///
/// Scale and rotation happen around the stored anchor, then translation moves
/// the layer; this is the same order the layer shader applies.
Offset transformPoint(
  Offset point,
  Size display,
  ProjectTimelineVisualSettings settings,
) {
  final anchor = Offset(
    display.width * settings.anchorXBasisPoints / 10000,
    display.height * settings.anchorYBasisPoints / 10000,
  );
  final scaled = Offset(
    (point.dx - anchor.dx) * settings.scaleXMilli / 1000,
    (point.dy - anchor.dy) * settings.scaleYMilli / 1000,
  );
  final angle = settings.rotationMilliDegrees / 1000 * math.pi / 180;
  final turned = rotatePoint(anchor + scaled, anchor, angle);
  return Offset(
    turned.dx + settings.xMilliCanvas / 1000 * display.width,
    turned.dy + settings.yMilliCanvas / 1000 * display.height,
  );
}

/// The four transformed corners of [base], in top-left, top-right,
/// bottom-right, bottom-left order.
List<Offset> transformCorners(
  Rect base,
  Size display,
  ProjectTimelineVisualSettings settings,
) => [
  transformPoint(base.topLeft, display, settings),
  transformPoint(base.topRight, display, settings),
  transformPoint(base.bottomRight, display, settings),
  transformPoint(base.bottomLeft, display, settings),
];

/// Axis-aligned bounds of transformed points.
Rect boundingRectOf(List<Offset> points) {
  var left = points.first.dx;
  var top = points.first.dy;
  var right = points.first.dx;
  var bottom = points.first.dy;
  for (final point in points.skip(1)) {
    left = math.min(left, point.dx);
    top = math.min(top, point.dy);
    right = math.max(right, point.dx);
    bottom = math.max(bottom, point.dy);
  }
  return Rect.fromLTRB(left, top, right, bottom);
}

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
