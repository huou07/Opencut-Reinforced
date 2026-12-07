import 'dart:math' as math;

import 'package:flutter/widgets.dart';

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
