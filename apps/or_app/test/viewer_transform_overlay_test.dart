import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/viewer_transform_overlay.dart';

/// The viewer overlay is the one place where a pointer writes model state, so
/// its geometry and its command count are both worth asserting: a wrong box
/// puts the handles somewhere the compositor does not draw, and a drag that
/// commits per sample floods the undo stack.
void main() {
  const display = Size(640, 360);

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

  group('transformBox', () {
    test('identity fills the frame', () {
      final box = transformBox(display, settings());
      expect(box.left, closeTo(0, 0.01));
      expect(box.top, closeTo(0, 0.01));
      expect(box.width, closeTo(640, 0.01));
      expect(box.height, closeTo(360, 0.01));
    });

    test('scale shrinks around the centre', () {
      final box = transformBox(display, settings(scaleX: 500, scaleY: 500));
      expect(box.width, closeTo(320, 0.01));
      expect(box.height, closeTo(180, 0.01));
      expect(box.center.dx, closeTo(320, 0.01));
      expect(box.center.dy, closeTo(180, 0.01));
    });

    test('positive x moves right and positive y moves down', () {
      // The renderer treats x and y as screen measurements, with positive y
      // moving the layer down. Getting either sign backwards silently mirrors
      // every drag against the exported frame.
      final box = transformBox(display, settings(x: 250, y: 250));
      expect(box.center.dx, closeTo(320 + 160, 0.01));
      expect(box.center.dy, closeTo(180 + 90, 0.01));
    });
  });

  group('withTransform', () {
    test('replaces only the transform fields', () {
      final base = ProjectTimelineVisualSettings(
        xMilliCanvas: 0,
        yMilliCanvas: 0,
        scaleXMilli: 1000,
        scaleYMilli: 1000,
        rotationMilliDegrees: 0,
        anchorXBasisPoints: 5000,
        anchorYBasisPoints: 5000,
        cropLeftBasisPoints: 250,
        cropTopBasisPoints: 0,
        cropRightBasisPoints: 0,
        cropBottomBasisPoints: 0,
        opacityBasisPoints: 4000,
      );
      final next = withTransform(base, xMilliCanvas: 120);
      expect(next.xMilliCanvas, 120);
      expect(next.cropLeftBasisPoints, 250);
      expect(next.opacityBasisPoints, 4000);
      expect(next.scaleXMilli, 1000);
    });

    test('a move keeps a mask, a blend, a key and a grade', () {
      // The gesture that moves the picture used to rebuild the whole value
      // field by field, so every field its author did not enumerate arrived at
      // its default and the bridge wrote that default back: dragging a clip
      // cleared its mask, its blend mode, its chroma key and every extended
      // grade. Asserting only the transform fields is what let that ship — a
      // vacuous test of a lossy copy.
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
      const key = ProjectTimelineChromaKey(
        red: 12,
        green: 200,
        blue: 30,
        similarityBasisPoints: 2500,
      );
      final base = ProjectTimelineVisualSettings(
        xMilliCanvas: 0,
        yMilliCanvas: 0,
        scaleXMilli: 1000,
        scaleYMilli: 1000,
        rotationMilliDegrees: 0,
        anchorXBasisPoints: 5000,
        anchorYBasisPoints: 5000,
        cropLeftBasisPoints: 0,
        cropTopBasisPoints: 0,
        cropRightBasisPoints: 0,
        cropBottomBasisPoints: 0,
        opacityBasisPoints: 10000,
        blend: ProjectTimelineBlend.screen,
        mask: mask,
        chromaKey: key,
        exposureStopsMilli: 350,
        temperatureAmountMilli: 120,
        tintAmountMilli: -80,
        vibranceAmountMilli: 400,
        vignetteAmountMilli: 250,
        sharpenAmountMilli: 300,
        posterizeLevels: 12,
        hueRotateDegreesMilli: 45000,
        glowRadiusMilli: 6000,
        glowAmountBasisPoints: 2000,
        grainAmountBasisPoints: 300,
        shadowLiftBasisPoints: 500,
        highlightRecoverBasisPoints: 400,
        clarityAmountBasisPoints: 900,
        pixelateSizeMilli: 12000,
        curveMaster: '0:0,128:140,255:255',
        updateCurves: true,
        wheelShadowsBlueAmber: 120,
        updateWheels: true,
        lutName: 'warm',
        lutAmountBasisPoints: 7000,
        updateLut: true,
        adjustment: true,
        updateAdjustment: true,
        modifiedEffects: const {ProjectTimelineEffectKind.exposure},
      );
      final next = withTransform(base, xMilliCanvas: 220, scaleXMilli: 1500);
      expect(next.xMilliCanvas, 220);
      expect(next.scaleXMilli, 1500);
      expect(next.mask, mask);
      expect(next.blend, ProjectTimelineBlend.screen);
      expect(next.chromaKey, key);
      expect(next.exposureStopsMilli, 350);
      expect(next.temperatureAmountMilli, 120);
      expect(next.tintAmountMilli, -80);
      expect(next.vibranceAmountMilli, 400);
      expect(next.vignetteAmountMilli, 250);
      expect(next.posterizeLevels, 12);
      expect(next.hueRotateDegreesMilli, 45000);
      expect(next.glowAmountBasisPoints, 2000);
      expect(next.curveMaster, '0:0,128:140,255:255');
      expect(next.wheelShadowsBlueAmber, 120);
      expect(next.lutName, 'warm');
      expect(next.adjustment, isTrue);
      expect(next.updateAdjustment, isTrue);
      expect(next.updateCurves, isTrue, reason: 'a flag is a field too');
      expect(next.updateWheels, isTrue);
      expect(next.updateLut, isTrue);
      expect(next.modifiedEffects, {ProjectTimelineEffectKind.exposure});
    });
  });

  group('ViewerTransformOverlay gestures', () {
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
                child: ViewerTransformOverlay(
                  key: const ValueKey('viewer-transform-overlay'),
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

    testWidgets('a move drag commits exactly once', (tester) async {
      final commits = await mount(tester);
      final centre = tester.getCenter(
        find.byKey(const ValueKey('viewer-transform-overlay')),
      );
      final gesture = await tester.startGesture(centre);
      await gesture.moveBy(const Offset(20, 0));
      await gesture.moveBy(const Offset(20, 0));
      await gesture.moveBy(const Offset(20, 0));
      expect(commits, isEmpty, reason: 'a drag in progress sends no command');
      await gesture.up();
      await tester.pumpAndSettle();
      expect(commits, hasLength(1));
      // 60 px of a 640 px canvas is +93.75 milli-canvas.
      expect(commits.single.xMilliCanvas, closeTo(93.75, 0.6));
      expect(commits.single.yMilliCanvas, 0);
    });

    testWidgets('a click with no movement commits nothing', (tester) async {
      // `DragStartBehavior.down` opens the pan at pointer-down so a drag loses
      // no travel, which also means a plain click passes through the begin and
      // finish handlers. Committing there pushed a command that changed nothing
      // and left an undo entry behind for selecting a clip.
      final commits = await mount(tester);
      await tester.tapAt(
        tester.getCenter(
          find.byKey(const ValueKey('viewer-transform-overlay')),
        ),
      );
      await tester.pumpAndSettle();
      expect(commits, isEmpty, reason: 'a click is not a transform edit');
    });

    testWidgets('a drag that ends near the centre snaps to it', (tester) async {
      final commits = await mount(tester);
      final centre = tester.getCenter(
        find.byKey(const ValueKey('viewer-transform-overlay')),
      );
      final gesture = await tester.startGesture(centre);
      await gesture.moveBy(const Offset(3, 2));
      await gesture.up();
      await tester.pumpAndSettle();
      expect(commits.single.xMilliCanvas, 0);
      expect(commits.single.yMilliCanvas, 0);
    });
  });
}
