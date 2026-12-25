import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/viewer_caption_overlay.dart';

void main() {
  ProjectTimelineClip caption() => ProjectTimelineClip(
    clipId: 'caption-1',
    contentKind: ProjectTimelineClipContentKind.caption,
    text: 'Xin chào',
    formatting: ProjectTextFormatting.captionDefaults,
    timelineStart: ProjectRationalTime(BigInt.zero, 1),
    timelineDuration: ProjectRationalTime(BigInt.from(3), 1),
  );

  Widget harness(
    ValueChanged<ProjectTimelineVisualSettings> onCommit, {
    VoidCallback? onEditText,
  }) => MaterialApp(
    home: Scaffold(
      body: Center(
        child: SizedBox(
          width: 800,
          height: 600,
          child: Stack(
            children: [
              ViewerCaptionOverlay(
                canvasSize: const Size(1920, 1080),
                clip: caption(),
                settings: ProjectTimelineVisualSettings.identity,
                onCommit: onCommit,
                onEditText: onEditText,
              ),
            ],
          ),
        ),
      ),
    ),
  );

  testWidgets('dragging the caption moves its clip transform and commits once', (
    tester,
  ) async {
    final committed = <ProjectTimelineVisualSettings>[];
    await tester.pumpWidget(harness(committed.add));
    await tester.drag(
      find.byKey(const ValueKey('viewer-caption-move')),
      const Offset(80, 40),
    );
    await tester.pumpAndSettle();
    expect(committed, hasLength(1));
    // 80 px of 800 is +100 milli-canvas; positive y is down, 40 of 600 is +66.
    expect(committed.single.xMilliCanvas, closeTo(100, 1));
    expect(committed.single.yMilliCanvas, closeTo(67, 1));
  });

  testWidgets('dragging the corner handle scales the text clip', (
    tester,
  ) async {
    final committed = <ProjectTimelineVisualSettings>[];
    await tester.pumpWidget(harness(committed.add));
    await tester.drag(
      find.byKey(const ValueKey('viewer-caption-resize')),
      const Offset(30, 30),
    );
    await tester.pumpAndSettle();
    expect(committed, hasLength(1));
    expect(committed.single.scaleXMilli, greaterThan(1000));
    expect(committed.single.scaleYMilli, greaterThan(1000));
  });

  testWidgets('dragging the rotate handle turns the text clip', (tester) async {
    final committed = <ProjectTimelineVisualSettings>[];
    await tester.pumpWidget(harness(committed.add));
    await tester.drag(
      find.byKey(const ValueKey('viewer-caption-handle-rotate')),
      const Offset(40, 0),
    );
    await tester.pumpAndSettle();
    expect(committed, hasLength(1));
    expect(committed.single.rotationMilliDegrees, isNot(0));
  });

  testWidgets('double clicking the caption asks to edit its text', (
    tester,
  ) async {
    var edits = 0;
    final committed = <ProjectTimelineVisualSettings>[];
    await tester.pumpWidget(
      harness(committed.add, onEditText: () => edits += 1),
    );
    final target = find.byKey(const ValueKey('viewer-caption-move'));
    await tester.tap(target);
    await tester.pump(const Duration(milliseconds: 80));
    await tester.tap(target);
    await tester.pumpAndSettle();
    expect(edits, 1);
    expect(
      committed,
      isEmpty,
      reason: 'a double click is not a transform edit',
    );
  });
}
