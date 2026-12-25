import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/viewer_overlay_geometry.dart';
import 'package:or_app/screens/viewer_transform_overlay.dart';
import 'package:or_app/screens/viewer_transform_snap.dart';

void main() {
  const display = Size(640, 360);
  const baseRect = Rect.fromLTWH(0, 0, 640, 360);

  ProjectTimelineVisualSettings settings({
    double x = 0,
    double y = 0,
    double scaleX = 1000,
    double scaleY = 1000,
    double rotation = 0,
  }) => withTransform(
    ProjectTimelineVisualSettings.identity,
    xMilliCanvas: x,
    yMilliCanvas: y,
    scaleXMilli: scaleX,
    scaleYMilli: scaleY,
    rotationMilliDegrees: rotation,
  );

  group('ViewerTransformSnapper raw vs snapped', () {
    test('move enters a snap zone, holds through hysteresis, then escapes', () {
      final snapper = ViewerTransformSnapper();
      final base = settings();

      // Raw pointer offset in display pixels. Starting at +20 px is outside
      // every canvas guide; moving toward the left edge enters the 8 px zone.
      var snappedAt = <double>[];
      var escaped = false;
      for (var dx = 20.0; dx >= -30.0; dx -= 2.0) {
        final raw = withTransform(
          base,
          xMilliCanvas: dx / display.width * 1000,
          yMilliCanvas: 0,
        );
        final result = snapper.snapMove(
          raw: raw,
          baseRect: baseRect,
          display: display,
        );
        if (dx <= 8 && dx >= -10) {
          // Inside the snap window (8 px entry, 10 px release hysteresis) the
          // box is pinned to the canvas edge, even though raw keeps moving.
          expect(result.settings.xMilliCanvas, 0, reason: 'dx=$dx');
          expect(result.snappedX, isTrue, reason: 'dx=$dx');
          snappedAt.add(dx);
        }
        if (dx <= -12) {
          final expected = dx / display.width * 1000;
          expect(
            result.settings.xMilliCanvas,
            closeTo(expected, 1),
            reason: 'dx=$dx must track raw again, not stick at the guide',
          );
          expect(result.snappedX, isFalse, reason: 'dx=$dx');
          escaped = true;
        }
      }
      expect(snappedAt, isNotEmpty);
      expect(escaped, isTrue);
    });

    test('move snaps to another clip edge as well as the canvas', () {
      final snapper = ViewerTransformSnapper();
      final base = settings();
      // Another clip's left edge sits at x=200 px, centre at 260 px.
      const other = Rect.fromLTWH(200, 100, 120, 80);
      // Full-frame box can align its left edge with x=200 by moving +200 px.
      final dx = 203.0;
      final raw = withTransform(base, xMilliCanvas: dx / display.width * 1000);
      final result = snapper.snapMove(
        raw: raw,
        baseRect: baseRect,
        display: display,
        otherBounds: const [other],
      );
      expect(result.settings.xMilliCanvas, closeTo(200 / 640 * 1000, 1));
      expect(result.snappedX, isTrue);
    });

    test('resize enters a corner snap and escapes when dragged past it', () {
      final snapper = ViewerTransformSnapper();
      final base = settings();
      final anchor = transformAnchorPoint(display, base);
      final corner = transformCorners(baseRect, display, base).last;
      final startDistance = (corner - anchor).distance;

      // Drag the bottom-right corner inward in 2 px steps. It enters the 8 px
      // zone around the canvas right/bottom edges at -8 px, stays snapped
      // through the 10 px hysteresis, and must release at -12 px.
      for (var d = -20.0; d >= -40.0; d -= 2.0) {
        final rawCorner = corner + Offset(d, d);
        final result = snapper.snapResize(
          base: base,
          rawCorner: rawCorner,
          anchor: anchor,
          startDistance: startDistance,
          display: display,
        );
        if (d == -8 || d == -10) {
          expect(result.settings.scaleXMilli, 1000, reason: 'd=$d');
          expect(result.settings.scaleYMilli, 1000, reason: 'd=$d');
          expect(result.snappedX, isTrue);
          expect(result.snappedY, isTrue);
        }
        if (d <= -12) {
          final factor = (rawCorner - anchor).distance / startDistance;
          final expected = (1000 * factor).clamp(1.0, 8000.0).round();
          expect(
            result.settings.scaleXMilli,
            closeTo(expected, 1),
            reason: 'd=$d must follow the raw corner after release',
          );
          expect(result.snappedX, isFalse, reason: 'd=$d');
          expect(result.snappedY, isFalse, reason: 'd=$d');
        }
      }
    });

    test('rotate snaps to angle guides and escapes after a few degrees', () {
      final snapper = ViewerTransformSnapper();
      var snappedAt = <double>[];
      var escaped = false;
      // Raw angle sweeps down through 15 degrees in 1 degree steps.
      for (var raw = 30.0; raw >= 0.0; raw -= 1.0) {
        final angle = snapper.snapRotation(rawDegrees: raw);
        if (raw <= 20 && raw >= 9) {
          expect(angle, 15, reason: 'raw=$raw');
          snappedAt.add(raw);
        }
        if (raw <= 8 && raw >= 6) {
          // Escaped from the 15 degree guide and has not reached the 5 degree
          // entry zone of the 0 degree guide yet.
          expect(angle, raw, reason: 'raw=$raw must escape the angle guide');
          escaped = true;
        }
      }
      expect(snappedAt, isNotEmpty);
      expect(escaped, isTrue);
      // 0, 45, 90, 180, 270 are on the 15 degree grid.
      expect(snapper.snapRotation(rawDegrees: 1), 0);
      expect(snapper.snapRotation(rawDegrees: 89), 90);
      expect(snapper.snapRotation(rawDegrees: 181), 180);
    });

    test('bypass leaves the raw transform untouched', () {
      final snapper = ViewerTransformSnapper();
      final base = settings();
      final raw = withTransform(base, xMilliCanvas: 5);
      final result = snapper.snapMove(
        raw: raw,
        baseRect: baseRect,
        display: display,
        bypass: true,
      );
      expect(result.settings.xMilliCanvas, 5);
      expect(result.snappedX, isFalse);
      expect(snapper.snapRotation(rawDegrees: 14, bypass: true), 14);
    });
  });

  group('ViewerTransformOverlay multi-step drags', () {
    testWidgets('small move steps through a guide do not stick', (
      tester,
    ) async {
      final previews = <ProjectTimelineVisualSettings>[];
      final commits = <ProjectTimelineVisualSettings>[];
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Center(
              child: SizedBox(
                width: display.width,
                height: display.height,
                child: ViewerTransformOverlay(
                  key: const ValueKey('viewer-transform-overlay'),
                  canvasSize: display,
                  settings: settings(),
                  onPreview: previews.add,
                  onCommit: commits.add,
                ),
              ),
            ),
          ),
        ),
      );
      final centre = tester.getCenter(
        find.byKey(const ValueKey('viewer-transform-overlay')),
      );
      final gesture = await tester.startGesture(centre);
      // First cross the pan slop to the left, outside the snap zone.
      await gesture.moveBy(const Offset(-40, 0));
      await tester.pump();
      expect(previews.last.xMilliCanvas, lessThan(0));
      // Walk back toward the centre in 2 px steps. At -8 px total the box is
      // inside the guide zone and pins to 0; it stays there through +10 px.
      for (var i = 0; i < 20; i++) {
        await gesture.moveBy(const Offset(2, 0));
        await tester.pump();
      }
      expect(previews.last.xMilliCanvas, 0);
      // Six more +2 px steps pass the 10 px release hysteresis to +12 px.
      for (var i = 0; i < 6; i++) {
        await gesture.moveBy(const Offset(2, 0));
        await tester.pump();
        if (i < 4) {
          expect(previews.last.xMilliCanvas, 0, reason: 'still in hysteresis');
        }
      }
      expect(previews.last.xMilliCanvas, closeTo(12 / display.width * 1000, 1));
      await gesture.up();
      await tester.pumpAndSettle();
      expect(commits, hasLength(1));
      expect(commits.single.xMilliCanvas, closeTo(18.75, 0.6));
    });
  });
}
