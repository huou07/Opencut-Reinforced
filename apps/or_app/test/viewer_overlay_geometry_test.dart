import 'dart:math' as math;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:or_app/screens/viewer_overlay_geometry.dart';

/// The geometry the three viewer overlays share.
///
/// These four functions used to exist three times over — once in the transform
/// box, once in the mask and once in the corner pin — identical to the character.
/// The lanes below pin the behaviour that made them identical, so a change to one
/// viewer control is a change to all three on purpose rather than by accident.
void main() {
  test('a point is turned around its centre', () {
    const centre = Offset(100, 100);
    final turned = rotatePoint(const Offset(100, 40), centre, math.pi / 2);
    expect(turned.dx, closeTo(160, 1e-9));
    expect(turned.dy, closeTo(100, 1e-9));
  });

  test('a quarter turn four times is the point again', () {
    const point = Offset(37, -12);
    const centre = Offset(4, 9);
    var turned = point;
    for (var quarter = 0; quarter < 4; quarter++) {
      turned = rotatePoint(turned, centre, math.pi / 2);
    }
    expect(turned.dx, closeTo(point.dx, 1e-9));
    expect(turned.dy, closeTo(point.dy, 1e-9));
  });

  test('no rotation changes nothing', () {
    const point = Offset(-5, 300);
    expect(rotatePoint(point, const Offset(1, 1), 0), point);
  });

  test('a handle stays a handle-width inside the frame', () {
    const display = Size(200, 120);
    const radius = 6.0;
    expect(
      clampToDisplay(display, const Offset(-40, -40), radius),
      const Offset(radius + 2, radius + 2),
      reason:
          'a clip larger than the frame puts its corners outside the stage, '
          'where the clip region makes them unreachable',
    );
    expect(
      clampToDisplay(display, const Offset(400, 400), radius),
      Offset(display.width - radius - 2, display.height - radius - 2),
    );
    expect(
      clampToDisplay(display, const Offset(100, 60), radius),
      const Offset(100, 60),
      reason: 'a point already inside is left exactly where it is',
    );
  });

  test('a frame smaller than the handle still answers a usable point', () {
    // `clamp(low, high)` throws when high < low, so the inset is bounded by the
    // frame rather than the other way round. A 4x4 frame is a preview squeezed
    // into a strip; it must not crash the overlay.
    expect(
      clampToDisplay(const Size(4, 4), const Offset(3, 3), 6),
      const Offset(8, 8),
    );
  });
}
