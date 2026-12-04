import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/viewer_corner_pin_overlay.dart';
import 'package:or_app/screens/viewer_transform_overlay.dart'
    show withTransform;

/// The corner pin is the third place a pointer writes model state, and the one
/// where a wrong number is hardest to see: a pin that has drifted still looks
/// like a picture, just not the picture the person placed. These lanes pin the
/// four corners to the frame, pin the quad the drag produces, and pin the
/// refusal of a quad the compositor could not solve.
void main() {
  const display = Size(640, 360);

  ProjectTimelineVisualSettings settings({
    double x = 0,
    double y = 0,
    double scaleX = 1000,
    double scaleY = 1000,
    double rotation = 0,
    ProjectTimelineCornerPin? pin = ProjectTimelineCornerPin.identity,
  }) => withTransform(
    ProjectTimelineVisualSettings.identity.copyWith(cornerPin: pin),
    xMilliCanvas: x,
    yMilliCanvas: y,
    scaleXMilli: scaleX,
    scaleYMilli: scaleY,
    rotationMilliDegrees: rotation,
  );

  group('the pin model', () {
    test('the identity puts every corner on the frame', () {
      const pin = ProjectTimelineCornerPin.identity;
      expect(pin.isIdentity, isTrue);
      expect(pin.corners[0], const ProjectCorner());
      expect(
        pin.corners[1],
        const ProjectCorner(xBasisPoints: 10000, yBasisPoints: 0),
      );
      expect(
        pin.corners[2],
        const ProjectCorner(xBasisPoints: 10000, yBasisPoints: 10000),
      );
      expect(
        pin.corners[3],
        const ProjectCorner(xBasisPoints: 0, yBasisPoints: 10000),
      );
    });

    test('a corner may sit outside the layer', () {
      const pin = ProjectTimelineCornerPin(
        topLeft: ProjectCorner(xBasisPoints: -4000, yBasisPoints: -2000),
        topRight: ProjectCorner(xBasisPoints: 12000, yBasisPoints: 1000),
        bottomRight: ProjectCorner(xBasisPoints: 9000, yBasisPoints: 14000),
        bottomLeft: ProjectCorner(xBasisPoints: 500, yBasisPoints: 12000),
      );
      expect(pin.isValid, isTrue, reason: 'a leaning surface is still a quad');
    });

    test('a folded quad is refused rather than stored', () {
      // The top edge runs right to left: no projective transform carries the
      // unit square onto a crossed quadrilateral, so the bridge would answer
      // INVALID_CORNER_PIN and nothing would move.
      const bowtie = ProjectTimelineCornerPin(
        topLeft: ProjectCorner(xBasisPoints: 0, yBasisPoints: 9000),
        topRight: ProjectCorner(xBasisPoints: 10000, yBasisPoints: 9000),
        bottomRight: ProjectCorner(xBasisPoints: 10000, yBasisPoints: 1000),
        bottomLeft: ProjectCorner(xBasisPoints: 0, yBasisPoints: 1000),
      );
      expect(bowtie.isValid, isFalse);
    });

    test('three corners on one line are refused', () {
      const collapsed = ProjectTimelineCornerPin(
        topLeft: ProjectCorner(),
        topRight: ProjectCorner(xBasisPoints: 5000, yBasisPoints: 0),
        bottomRight: ProjectCorner(xBasisPoints: 10000, yBasisPoints: 0),
        bottomLeft: ProjectCorner(xBasisPoints: 0, yBasisPoints: 10000),
      );
      expect(collapsed.isValid, isFalse);
    });

    test('withCorner replaces one corner and leaves the rest', () {
      const pin = ProjectTimelineCornerPin.identity;
      final moved = pin.withCorner(2, const ProjectCorner());
      expect(moved.bottomRight, const ProjectCorner());
      expect(moved.topLeft, pin.topLeft);
      expect(moved.topRight, pin.topRight);
      expect(moved.bottomLeft, pin.bottomLeft);
    });
  });

  group('the pin overlay', () {
    Future<List<ProjectTimelineVisualSettings>> mount(
      WidgetTester tester, {
      ProjectTimelineVisualSettings? initial,
      bool enabled = true,
    }) async {
      final commits = <ProjectTimelineVisualSettings>[];
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Center(
              child: SizedBox(
                width: display.width,
                height: display.height,
                child: ViewerCornerPinOverlay(
                  key: const ValueKey('viewer-corner-pin-overlay'),
                  canvasSize: display,
                  settings: initial ?? settings(),
                  onCommit: commits.add,
                  enabled: enabled,
                ),
              ),
            ),
          ),
        ),
      );
      return commits;
    }

    testWidgets('the identity pin draws its four handles on the frame', (
      tester,
    ) async {
      await mount(tester);
      for (final key in const [
        'viewer-corner-pin-handle-tl',
        'viewer-corner-pin-handle-tr',
        'viewer-corner-pin-handle-br',
        'viewer-corner-pin-handle-bl',
      ]) {
        expect(find.byKey(ValueKey(key)), findsOneWidget);
      }
      expect(
        find.byKey(const ValueKey('viewer-corner-pin-shape')),
        findsOneWidget,
      );
    });

    testWidgets('dragging a corner moves that corner and no other', (
      tester,
    ) async {
      final commits = await mount(tester);
      final handle = tester.getCenter(
        find.byKey(const ValueKey('viewer-corner-pin-handle-tl')),
      );
      final gesture = await tester.startGesture(handle);
      await gesture.moveBy(const Offset(64, 36));
      await gesture.up();
      await tester.pumpAndSettle();
      expect(commits, hasLength(1), reason: 'one command per gesture');
      final pin = commits.single.cornerPin!;
      // 64 px of 640 is a tenth of the layer, and 36 px of 360 likewise.
      // The corner was at (0, 0) and its handle sits 8 px inside the frame so
      // it stays reachable, so the drag is measured from the pointer's own
      // start and lands 64 px right and 36 px down of where the corner was.
      expect(pin.topLeft.xBasisPoints, closeTo(1000, 40));
      expect(pin.topLeft.yBasisPoints, closeTo(1000, 40));
      expect(
        pin.topRight,
        const ProjectCorner(xBasisPoints: 10000, yBasisPoints: 0),
        reason: 'the corners that were not dragged stay put',
      );
      expect(commits.single.updateCornerPin, isTrue);
    });

    testWidgets('dragging the interior moves all four corners together', (
      tester,
    ) async {
      final commits = await mount(
        tester,
        initial: settings(
          pin: const ProjectTimelineCornerPin(
            topLeft: ProjectCorner(xBasisPoints: 1000, yBasisPoints: 1000),
            topRight: ProjectCorner(xBasisPoints: 9000, yBasisPoints: 1000),
            bottomRight: ProjectCorner(xBasisPoints: 9000, yBasisPoints: 9000),
            bottomLeft: ProjectCorner(xBasisPoints: 1000, yBasisPoints: 9000),
          ),
        ),
      );
      final centre = tester.getCenter(
        find.byKey(const ValueKey('viewer-corner-pin-overlay')),
      );
      final gesture = await tester.startGesture(centre);
      await gesture.moveBy(const Offset(32, -18));
      await gesture.up();
      await tester.pumpAndSettle();
      final pin = commits.single.cornerPin!;
      // The press was at the layer's centre, so 32 px of 640 is +500 basis
      // points on x and 18 px of 360 is -500 on y — every corner shifted by the
      // same amount, because that is what moving a pin without reshaping it
      // means.
      for (final (index, corner) in pin.corners.indexed) {
        final start = const [
          ProjectCorner(xBasisPoints: 1000, yBasisPoints: 1000),
          ProjectCorner(xBasisPoints: 9000, yBasisPoints: 1000),
          ProjectCorner(xBasisPoints: 9000, yBasisPoints: 9000),
          ProjectCorner(xBasisPoints: 1000, yBasisPoints: 9000),
        ][index];
        expect(corner.xBasisPoints, closeTo(start.xBasisPoints + 500, 40));
        expect(corner.yBasisPoints, closeTo(start.yBasisPoints - 500, 40));
      }
    });

    testWidgets('a drag that would fold the quad commits nothing', (
      tester,
    ) async {
      // Dragging the top-left corner straight down past the bottom-left one
      // folds the quad. The overlay stops publishing before that point, so the
      // engine is never handed a shape it would refuse.
      final commits = await mount(tester);
      final handle = tester.getCenter(
        find.byKey(const ValueKey('viewer-corner-pin-handle-tl')),
      );
      final gesture = await tester.startGesture(handle);
      await gesture.moveBy(const Offset(0, 400));
      await gesture.up();
      await tester.pumpAndSettle();
      expect(commits, isEmpty, reason: 'a folded pin is not a command');
    });

    testWidgets('a click with no movement commits nothing', (tester) async {
      final commits = await mount(tester);
      await tester.tapAt(
        tester.getCenter(
          find.byKey(const ValueKey('viewer-corner-pin-overlay')),
        ),
      );
      await tester.pumpAndSettle();
      expect(commits, isEmpty, reason: 'a click is not a pin edit');
    });

    testWidgets('a disabled overlay ignores the pointer', (tester) async {
      final commits = await mount(tester, enabled: false);
      final handle = tester.getCenter(
        find.byKey(const ValueKey('viewer-corner-pin-handle-tl')),
      );
      final gesture = await tester.startGesture(handle);
      await gesture.moveBy(const Offset(50, 20));
      await gesture.up();
      await tester.pumpAndSettle();
      expect(commits, isEmpty);
    });

    testWidgets('a clip with no pin draws nothing at all', (tester) async {
      await mount(tester, initial: settings(pin: null));
      expect(
        find.byKey(const ValueKey('viewer-corner-pin-shape')),
        findsNothing,
      );
      expect(
        find.byKey(const ValueKey('viewer-corner-pin-overlay')),
        findsOneWidget,
        reason: 'the widget is mounted; it simply has nothing to draw',
      );
    });
  });

  group('withCornerPin', () {
    test('a pin edit leaves the mask, the grade and the key alone', () {
      final key = ProjectTimelineChromaKey(
        red: 0,
        green: 255,
        blue: 0,
        similarityBasisPoints: 4100,
      );
      final before = ProjectTimelineVisualSettings.identity.copyWith(
        mask: const ProjectTimelineMask(featherBasisPoints: 1200),
        chromaKey: key,
        exposureStopsMilli: 350,
        curveMaster: '0:0,255:240',
        blend: ProjectTimelineBlend.screen,
      );
      final after = withCornerPin(
        before,
        const ProjectTimelineCornerPin(
          topLeft: ProjectCorner(xBasisPoints: 500, yBasisPoints: 500),
        ),
      );
      expect(after.cornerPin!.topLeft.xBasisPoints, 500);
      expect(after.updateCornerPin, isTrue);
      expect(after.mask, before.mask);
      expect(after.chromaKey, key);
      expect(after.exposureStopsMilli, 350);
      expect(after.curveMaster, '0:0,255:240');
      expect(after.blend, ProjectTimelineBlend.screen);
    });
  });
}
