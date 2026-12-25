import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/design/or_spacing.dart';
import 'package:or_app/design/or_theme.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/viewer_caption_overlay.dart';
import 'package:or_app/screens/viewer_corner_pin_overlay.dart';
import 'package:or_app/screens/viewer_mask_overlay.dart';
import 'package:or_app/screens/viewer_transform_overlay.dart';

/// Every control that writes a clip's geometry through the pointer must be
/// reachable by the pointer.
///
/// The three viewer overlays drew their marks at their own size — 12 px for a
/// corner, 16 px for the rotate handle — and used that same size as the hit
/// area, so the only way to place a corner, resize a mask or turn a transform
/// was to land inside a dozen pixels. `docs/design/design-language.md` asks for
/// 24 px from a pointer and 44 px from touch, and the timeline's trim handles
/// had honoured that since they were written; these had not, measured 2026-12-07
/// at 1280x800 and 390x300.
void main() {
  Widget host(Widget child) => MaterialApp(
    theme: OrTheme.dark,
    home: Scaffold(body: child),
  );

  Future<void> mountAt(WidgetTester tester, Size size, Widget overlay) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = size;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(host(overlay));
    await tester.pump();
  }

  ProjectTimelineVisualSettings masked() => withMask(
    ProjectTimelineVisualSettings.identity,
    centreXBasisPoints: 5000,
    centreYBasisPoints: 5000,
    widthBasisPoints: 4000,
    heightBasisPoints: 4000,
  );

  ProjectTimelineVisualSettings pinned() => ProjectTimelineVisualSettings
      .identity
      .copyWith(cornerPin: ProjectTimelineCornerPin.identity);

  group('a pointer target', () {
    testWidgets('around a transform corner is the desktop floor', (
      tester,
    ) async {
      await mountAt(
        tester,
        const Size(1280, 800),
        ViewerTransformOverlay(
          canvasSize: const Size(1920, 1080),
          settings: ProjectTimelineVisualSettings.identity,
          onCommit: (_) {},
        ),
      );
      for (final key in const [
        'viewer-transform-handle-tl',
        'viewer-transform-handle-tr',
        'viewer-transform-handle-bl',
        'viewer-transform-handle-br',
        'viewer-transform-handle-rotate',
      ]) {
        expect(
          tester.getSize(find.byKey(ValueKey(key))).height,
          greaterThanOrEqualTo(OrTouchTargets.minimum),
          reason: '$key must be at least the pointer floor high',
        );
      }
    });

    testWidgets('around a mask handle is the desktop floor', (tester) async {
      await mountAt(
        tester,
        const Size(1280, 800),
        ViewerMaskOverlay(
          canvasSize: const Size(1920, 1080),
          settings: masked(),
          onCommit: (_) {},
        ),
      );
      for (final key in const [
        'viewer-mask-handle-tl',
        'viewer-mask-handle-tr',
        'viewer-mask-handle-bl',
        'viewer-mask-handle-br',
        'viewer-mask-handle-rotate',
      ]) {
        expect(
          tester.getSize(find.byKey(ValueKey(key))).height,
          greaterThanOrEqualTo(OrTouchTargets.minimum),
          reason: '$key must be at least the pointer floor high',
        );
      }
    });

    testWidgets('around a pinned corner is the desktop floor', (tester) async {
      await mountAt(
        tester,
        const Size(1280, 800),
        ViewerCornerPinOverlay(
          canvasSize: const Size(1920, 1080),
          settings: pinned(),
          onCommit: (_) {},
        ),
      );
      expect(
        tester
            .getSize(find.byKey(const ValueKey('viewer-corner-pin-handle-tl')))
            .height,
        greaterThanOrEqualTo(OrTouchTargets.minimum),
      );
    });

    testWidgets('around a caption resize corner is the desktop floor', (
      tester,
    ) async {
      await mountAt(
        tester,
        const Size(1280, 800),
        ViewerCaptionOverlay(
          canvasSize: const Size(1920, 1080),
          clip: ProjectTimelineClip(
            clipId: 'caption-clip',
            timelineStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
            text: 'A line of the caption',
          ),
          settings: ProjectTimelineVisualSettings.identity,
          onCommit: (_) {},
        ),
      );
      expect(
        tester
            .getSize(find.byKey(const ValueKey('viewer-caption-resize')))
            .height,
        greaterThanOrEqualTo(OrTouchTargets.minimum),
      );
    });

    testWidgets('grows to the touch floor on a phone-sized window', (
      tester,
    ) async {
      await mountAt(
        tester,
        const Size(390, 300),
        ViewerTransformOverlay(
          canvasSize: const Size(1920, 1080),
          settings: ProjectTimelineVisualSettings.identity,
          onCommit: (_) {},
        ),
      );
      expect(
        tester
            .getSize(find.byKey(const ValueKey('viewer-transform-handle-tl')))
            .height,
        OrTouchTargets.comfortable,
      );
    });

    testWidgets('never swallows the interior that moves the shape', (
      tester,
    ) async {
      // A target that covered a small shape would make it impossible to move:
      // pressing anywhere on the box would resize it. Each corner is capped at a
      // third of the shape's shorter side, the rule the trim handles follow.
      final commits = <ProjectTimelineVisualSettings>[];
      await mountAt(
        tester,
        const Size(390, 300),
        ViewerMaskOverlay(
          canvasSize: const Size(1920, 1080),
          settings: masked(),
          onCommit: commits.add,
        ),
      );
      final handle = tester
          .getSize(find.byKey(const ValueKey('viewer-mask-handle-tl')))
          .height;
      expect(handle, greaterThanOrEqualTo(OrTouchTargets.minimum));
      expect(
        handle,
        lessThan(OrTouchTargets.comfortable),
        reason: 'a 40 % mask on a 300 px stage leaves room for the cap',
      );
      // The middle of the shape is still the move gesture, not a corner.
      final gesture = await tester.startGesture(
        tester.getCenter(find.byType(ViewerMaskOverlay)),
      );
      await gesture.moveBy(const Offset(12, 8));
      await gesture.up();
      await tester.pumpAndSettle();
      expect(commits, hasLength(1));
      expect(
        commits.single.mask!.widthBasisPoints,
        4000,
        reason: 'a press in the middle moves the mask, it does not resize it',
      );
    });
  });
}
