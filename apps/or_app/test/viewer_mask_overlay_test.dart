import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/viewer_mask_overlay.dart';
import 'package:or_app/screens/viewer_transform_overlay.dart'
    show withTransform;

/// The mask overlay is the second place a pointer writes model state, and the
/// one where the geometry is easiest to get wrong: the mask lives in the
/// layer's own space, the layer scales and rotates that space, and the shader
/// measures the shape with its own rotation. These lanes pin the map so the
/// handles land where the compositor cuts, and pin the command count so a drag
/// does not flood the undo stack.
void main() {
  const display = Size(640, 360);

  ProjectTimelineVisualSettings settings({
    double x = 0,
    double y = 0,
    double scaleX = 1000,
    double scaleY = 1000,
    double rotation = 0,
    ProjectTimelineMask? mask = const ProjectTimelineMask(),
  }) => withTransform(
    ProjectTimelineVisualSettings.identity.copyWith(mask: mask),
    xMilliCanvas: x,
    yMilliCanvas: y,
    scaleXMilli: scaleX,
    scaleYMilli: scaleY,
    rotationMilliDegrees: rotation,
  );

  group('maskMap', () {
    test('an identity clip maps layer space onto the whole frame', () {
      final map = maskMap(display, settings());
      expect(map.point(0, 0).dx, closeTo(0, 0.01));
      expect(map.point(0, 0).dy, closeTo(0, 0.01));
      expect(map.point(1, 1).dx, closeTo(640, 0.01));
      expect(map.point(1, 1).dy, closeTo(360, 0.01));
    });

    test('a scaled clip shrinks the space the mask is measured in', () {
      final map = maskMap(display, settings(scaleX: 500, scaleY: 500));
      expect(map.point(0, 0).dx, closeTo(160, 0.01));
      expect(map.point(0, 0).dy, closeTo(90, 0.01));
      expect(map.point(1, 1).dx, closeTo(480, 0.01));
      expect(map.point(1, 1).dy, closeTo(270, 0.01));
    });

    test('v runs down, so a mask near the top stays near the top', () {
      // The compositor's `mask_coverage` reads uv with v downward. Getting this
      // backwards would place every mask mirrored vertically, which looks
      // plausible on a centred shape and wrong on every other one.
      const mask = ProjectTimelineMask(
        centreXBasisPoints: 5000,
        centreYBasisPoints: 1000,
      );
      final map = maskMap(display, settings(mask: mask));
      final centre = map.point(0.5, 0.1);
      expect(centre.dx, closeTo(320, 0.01));
      expect(centre.dy, closeTo(36, 0.01));
    });

    test('unmap is the inverse of point', () {
      final map = maskMap(
        display,
        settings(scaleX: 700, scaleY: 400, x: 120, y: -80, rotation: 22000),
      );
      for (final uv in const [Offset(0, 0), Offset(1, 1), Offset(0.25, 0.8)]) {
        final there = map.point(uv.dx, uv.dy);
        final back = map.unmap(there);
        expect(back!.dx, closeTo(uv.dx, 1e-9));
        expect(back.dy, closeTo(uv.dy, 1e-9));
      }
    });

    test('a clip scaled to nothing is refused rather than dividing by zero', () {
      final map = maskMap(display, settings(scaleX: 1, scaleY: 1));
      // A 1/1000 scale still has area, so it is usable; the degenerate case is
      // a zero-extent box, which the renderer never produces but a stale value
      // could.
      expect(map.isUsable, isTrue);
      final empty = MaskMap(
        origin: const Offset(10, 10),
        axisX: Offset.zero,
        axisY: Offset.zero,
      );
      expect(empty.isUsable, isFalse);
      expect(empty.unmap(const Offset(12, 12)), isNull);
    });
  });

  group('maskShapeUv', () {
    test('a full-layer mask covers 0..1', () {
      final corners = maskShapeUv(const ProjectTimelineMask());
      expect(corners[0].dx, closeTo(0, 1e-9));
      expect(corners[0].dy, closeTo(0, 1e-9));
      expect(corners[3].dx, closeTo(1, 1e-9));
      expect(corners[3].dy, closeTo(1, 1e-9));
    });

    test('a half-width mask centred left spans the left half', () {
      const mask = ProjectTimelineMask(
        centreXBasisPoints: 2500,
        widthBasisPoints: 5000,
      );
      final corners = maskShapeUv(mask);
      expect(corners[0].dx, closeTo(0, 1e-9));
      expect(corners[3].dx, closeTo(0.5, 1e-9));
      expect(corners[0].dy, closeTo(0, 1e-9));
      expect(corners[3].dy, closeTo(1, 1e-9));
    });

    test('a quarter turn swaps which axis is long', () {
      const upright = ProjectTimelineMask(
        widthBasisPoints: 6000,
        heightBasisPoints: 1000,
      );
      const turned = ProjectTimelineMask(
        widthBasisPoints: 6000,
        heightBasisPoints: 1000,
        rotationMilliDegrees: 90000,
      );
      final before = maskShapeUv(upright);
      final after = maskShapeUv(turned);
      // Upright, the shape reaches further across than down.
      expect(
        (before[3].dx - before[0].dx).abs(),
        greaterThan((before[3].dy - before[0].dy).abs()),
      );
      // Turned a quarter, the same shape reaches further down than across.
      expect(
        (after[3].dy - after[0].dy).abs(),
        greaterThan((after[3].dx - after[0].dx).abs()),
      );
    });

    test('a layer rotation turns the corners with the picture', () {
      // The mask is layer geometry, so rotating the clip must rotate the shape
      // on screen even though the mask itself did not change.
      final upright = maskMap(display, settings());
      final turned = maskMap(display, settings(rotation: 90000));
      final before = maskShapeCorners(upright, const ProjectTimelineMask());
      final after = maskShapeCorners(turned, const ProjectTimelineMask());
      expect(before[0].dx, closeTo(0, 0.01));
      // A quarter turn about the frame centre sends the top-left corner to the
      // top-right side of the frame.
      expect(after[0].dx, greaterThan(before[0].dx));
    });
  });

  group('withMask', () {
    test('writes the mask and states that it writes it', () {
      const mask = ProjectTimelineMask(
        shape: ProjectMaskShape.ellipse,
        centreXBasisPoints: 3000,
        centreYBasisPoints: 7000,
        widthBasisPoints: 4000,
        heightBasisPoints: 2500,
        rotationMilliDegrees: 15000,
        featherBasisPoints: 800,
        inverted: true,
      );
      final base = settings().copyWith(mask: mask);
      final next = withMask(base, centreXBasisPoints: 6000);
      expect(next.mask!.centreXBasisPoints, 6000);
      expect(next.mask!.centreYBasisPoints, 7000);
      expect(next.mask!.shape, ProjectMaskShape.ellipse);
      expect(next.mask!.featherBasisPoints, 800);
      expect(next.mask!.inverted, isTrue);
      // The viewer never showed a mask before, so it has to say it means this
      // one. A value that left the flag false would be a command the bridge
      // correctly refuses to apply.
      expect(next.updateMask, isTrue);
    });

    test('a mask gesture keeps the grade, the key and the transform', () {
      const key = ProjectTimelineChromaKey(
        red: 12,
        green: 200,
        blue: 30,
        similarityBasisPoints: 2500,
      );
      final base = settings(x: 220, scaleX: 1500).copyWith(
        blend: ProjectTimelineBlend.screen,
        chromaKey: key,
        exposureStopsMilli: 350,
        vibranceAmountMilli: 400,
        curveMaster: '0:0,128:140,255:255',
        updateCurves: true,
        lutName: 'warm',
        updateLut: true,
        adjustment: true,
        updateAdjustment: true,
      );
      final next = withMask(base, widthBasisPoints: 5000);
      expect(next.mask!.widthBasisPoints, 5000);
      expect(next.xMilliCanvas, 220);
      expect(next.scaleXMilli, 1500);
      expect(next.blend, ProjectTimelineBlend.screen);
      expect(next.chromaKey, key);
      expect(next.exposureStopsMilli, 350);
      expect(next.vibranceAmountMilli, 400);
      expect(next.curveMaster, '0:0,128:140,255:255');
      expect(next.lutName, 'warm');
      expect(next.adjustment, isTrue);
      expect(next.updateCurves, isTrue, reason: 'a flag is a field too');
      expect(next.updateLut, isTrue);
    });
  });

  group('ViewerMaskOverlay gestures', () {
    Future<List<ProjectTimelineVisualSettings>> mount(
      WidgetTester tester, {
      ProjectTimelineVisualSettings? initial,
    }) async {
      final commits = <ProjectTimelineVisualSettings>[];
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Center(
              child: SizedBox(
                width: display.width,
                height: display.height,
                child: ViewerMaskOverlay(
                  key: const ValueKey('viewer-mask-overlay'),
                  canvasSize: display,
                  settings: initial ?? settings(),
                  onCommit: commits.add,
                ),
              ),
            ),
          ),
        ),
      );
      return commits;
    }

    testWidgets('a drag on the shape commits exactly once', (tester) async {
      final commits = await mount(tester);
      final centre = tester.getCenter(
        find.byKey(const ValueKey('viewer-mask-overlay')),
      );
      final gesture = await tester.startGesture(centre);
      await gesture.moveBy(const Offset(20, 0));
      await gesture.moveBy(const Offset(20, 0));
      expect(commits, isEmpty, reason: 'a drag in progress sends no command');
      await gesture.up();
      await tester.pumpAndSettle();
      expect(commits, hasLength(1));
      // 40 px of a 640 px layer is +625 basis points from the centre.
      expect(commits.single.mask!.centreXBasisPoints, closeTo(5625, 8));
      expect(commits.single.mask!.centreYBasisPoints, 5000);
      expect(commits.single.updateMask, isTrue);
    });

    testWidgets('the mask leaves the transform overlay alone', (tester) async {
      // A mask drag must not move the clip. Both gestures live on the same
      // stage, and a mask that dragged the picture with it would be the exact
      // defect the transform box's own lane caught for grades.
      final commits = await mount(
        tester,
        initial: settings(x: 300, scaleX: 800),
      );
      final centre = tester.getCenter(
        find.byKey(const ValueKey('viewer-mask-overlay')),
      );
      final gesture = await tester.startGesture(centre);
      await gesture.moveBy(const Offset(-30, 25));
      await gesture.up();
      await tester.pumpAndSettle();
      expect(commits.single.xMilliCanvas, 300);
      expect(commits.single.scaleXMilli, 800);
    });

    testWidgets('a corner handle resizes instead of moving', (tester) async {
      final commits = await mount(tester);
      final handle = tester.getCenter(
        find.byKey(const ValueKey('viewer-mask-handle-br')),
      );
      final gesture = await tester.startGesture(handle);
      await gesture.moveBy(const Offset(-40, -30));
      await gesture.up();
      await tester.pumpAndSettle();
      final mask = commits.single.mask!;
      expect(
        mask.widthBasisPoints,
        lessThan(10000),
        reason: 'dragging the corner inward must shrink the shape',
      );
      expect(mask.heightBasisPoints, lessThan(10000));
      // Resizing is about the centre, so the centre does not wander.
      expect(mask.centreXBasisPoints, 5000);
      expect(mask.centreYBasisPoints, 5000);
    });

    testWidgets('a click with no movement commits nothing', (tester) async {
      final commits = await mount(tester);
      await tester.tapAt(
        tester.getCenter(find.byKey(const ValueKey('viewer-mask-overlay'))),
      );
      await tester.pumpAndSettle();
      expect(commits, isEmpty, reason: 'a click is not a mask edit');
    });

    testWidgets('a disabled overlay ignores the pointer', (tester) async {
      final commits = <ProjectTimelineVisualSettings>[];
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Center(
              child: SizedBox(
                width: display.width,
                height: display.height,
                child: ViewerMaskOverlay(
                  key: const ValueKey('viewer-mask-overlay'),
                  canvasSize: display,
                  settings: settings(),
                  onCommit: commits.add,
                  enabled: false,
                ),
              ),
            ),
          ),
        ),
      );
      final centre = tester.getCenter(
        find.byKey(const ValueKey('viewer-mask-overlay')),
      );
      final gesture = await tester.startGesture(centre);
      await gesture.moveBy(const Offset(30, 0));
      await gesture.up();
      await tester.pumpAndSettle();
      expect(commits, isEmpty);
    });
  });
}
