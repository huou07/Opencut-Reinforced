import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/assistant/assistant_controller.dart';
import 'package:or_app/assistant/assistant_models.dart';
import 'package:or_app/assistant/assistant_panel.dart';
import 'package:or_app/design/or_theme.dart';

const _mobile = TargetPlatformVariant(<TargetPlatform>{
  TargetPlatform.android,
  TargetPlatform.iOS,
});

List<AssistantEntry> _fillerAfter(AssistantEntry first) => [
  first,
  for (var index = 0; index < 24; index++)
    AssistantEntry(
      id: 'filler-$index',
      kind: AssistantEntryKind.assistant,
      text: 'Message $index\n${'line of text ' * 12}',
    ),
];

Future<ScrollableState> _mountTranscript(
  WidgetTester tester,
  List<AssistantEntry> entries,
) async {
  final controller = AssistantController()
    ..debugSeedConversation(
      state: AssistantConnectionState.ready,
      entries: entries,
    );
  addTearDown(controller.dispose);
  await tester.pumpWidget(
    MaterialApp(
      theme: OrTheme.dark,
      home: Scaffold(
        body: SizedBox(
          width: 360,
          height: 420,
          child: AssistantPanel(controller: controller),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  final finder = find.byKey(const ValueKey('assistant-transcript'));
  final scrollable = tester.state<ScrollableState>(
    find.descendant(of: finder, matching: find.byType(Scrollable)).first,
  );
  // Seeded conversations start at the latest message; bring the first target
  // into the lazy list before locating it.
  scrollable.position.jumpTo(0);
  await tester.pump();
  return scrollable;
}

/// One finger, one continuous gesture: every frame moves in the drag direction
/// (never stalls/reverses mid-swipe), and release carries a fling.
Future<void> _expectSingleFingerTouchSwipe(
  WidgetTester tester,
  ScrollableState scrollable,
  Offset start, {
  double dy = -16,
}) async {
  scrollable.position.jumpTo(0);
  await tester.pump();
  final before = scrollable.position.pixels;
  final gesture = await tester.startGesture(
    start,
    kind: PointerDeviceKind.touch,
  );
  var previous = before;
  var advancedFrames = 0;
  var timeStamp = Duration.zero;
  for (var i = 0; i < 10; i++) {
    timeStamp += const Duration(milliseconds: 16);
    await gesture.moveBy(Offset(0, dy), timeStamp: timeStamp);
    await tester.pump(const Duration(milliseconds: 16));
    final current = scrollable.position.pixels;
    expect(
      current,
      greaterThanOrEqualTo(previous - 0.5),
      reason:
          'single-finger touch swipe must not reverse mid-gesture at $start',
    );
    if (current > previous + 0.01) advancedFrames++;
    previous = current;
  }
  expect(
    previous,
    greaterThan(before + 40),
    reason: 'single-finger touch drag at $start must move the transcript',
  );
  expect(
    advancedFrames,
    greaterThanOrEqualTo(6),
    reason: 'scroll deltas must be continuous across frames at $start',
  );
  timeStamp += const Duration(milliseconds: 16);
  await gesture.up(timeStamp: timeStamp);
  await tester.pump();
  final atRelease = scrollable.position.pixels;
  await tester.pump(const Duration(milliseconds: 50));
  expect(
    scrollable.position.pixels,
    greaterThan(atRelease),
    reason: 'single-finger flick at $start must fling after release',
  );
  await tester.pumpAndSettle();
  expect(tester.takeException(), isNull);
}

void main() {
  testWidgets('dragging the transcript background with a mouse pans it', (
    tester,
  ) async {
    final entries = [
      for (var index = 0; index < 24; index++)
        AssistantEntry(
          id: 'entry-$index',
          kind: AssistantEntryKind.assistant,
          text: 'Message $index\n${'line of text ' * 12}',
        ),
    ];
    final controller = AssistantController()
      ..debugSeedConversation(
        state: AssistantConnectionState.ready,
        entries: entries,
      );
    addTearDown(controller.dispose);
    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Scaffold(
          body: SizedBox(
            width: 360,
            height: 420,
            child: AssistantPanel(controller: controller),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    final finder = find.byKey(const ValueKey('assistant-transcript'));
    final scrollable = tester.state<ScrollableState>(
      find.descendant(of: finder, matching: find.byType(Scrollable)).first,
    );
    scrollable.position.jumpTo(scrollable.position.maxScrollExtent);
    await tester.pump();
    final before = scrollable.position.pixels;
    expect(before, greaterThan(0));
    expect(
      scrollable.position.pixels,
      closeTo(scrollable.position.maxScrollExtent, 1),
    );

    // The left padding is blank background, not a message or a control.
    final rect = tester.getRect(finder);
    final start = Offset(rect.left + 4, rect.center.dy);
    final gesture = await tester.startGesture(
      start,
      kind: PointerDeviceKind.mouse,
    );
    for (var i = 0; i < 8; i++) {
      await gesture.moveBy(const Offset(0, 15));
      await tester.pump(const Duration(milliseconds: 16));
    }
    await gesture.up();
    await tester.pumpAndSettle();

    expect(scrollable.position.pixels, lessThan(before));
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'single-finger touch drag on transcript background scrolls and flings',
    (tester) async {
      final entries = _fillerAfter(
        AssistantEntry(
          id: 'first',
          kind: AssistantEntryKind.assistant,
          text: 'First message',
        ),
      );
      final scrollable = await _mountTranscript(tester, entries);
      final finder = find.byKey(const ValueKey('assistant-transcript'));
      final rect = tester.getRect(finder);
      await _expectSingleFingerTouchSwipe(
        tester,
        scrollable,
        Offset(rect.left + 4, rect.center.dy),
      );
    },
    variant: _mobile,
  );

  testWidgets(
    'single-finger touch drag on an assistant text bubble scrolls and flings',
    (tester) async {
      const bubble = 'Bubble text for the swipe';
      final scrollable = await _mountTranscript(
        tester,
        _fillerAfter(
          AssistantEntry(
            id: 'bubble',
            kind: AssistantEntryKind.assistant,
            text: bubble,
          ),
        ),
      );
      await _expectSingleFingerTouchSwipe(
        tester,
        scrollable,
        tester.getCenter(find.text(bubble)),
      );
    },
    variant: _mobile,
  );

  testWidgets('single-finger touch drag on a user bubble scrolls and flings', (
    tester,
  ) async {
    const bubble = 'User bubble text';
    final scrollable = await _mountTranscript(
      tester,
      _fillerAfter(
        AssistantEntry(
          id: 'user-bubble',
          kind: AssistantEntryKind.user,
          text: bubble,
        ),
      ),
    );
    await _expectSingleFingerTouchSwipe(
      tester,
      scrollable,
      tester.getCenter(find.text(bubble)),
    );
  }, variant: _mobile);

  testWidgets(
    'single-finger touch drag on a fenced code block scrolls and flings',
    (tester) async {
      const code = 'final value = 1;';
      final scrollable = await _mountTranscript(
        tester,
        _fillerAfter(
          AssistantEntry(
            id: 'code',
            kind: AssistantEntryKind.assistant,
            text: 'Run this:\n```dart\n$code\n```',
          ),
        ),
      );
      await _expectSingleFingerTouchSwipe(
        tester,
        scrollable,
        tester.getCenter(find.textContaining(code)),
      );
    },
    variant: _mobile,
  );

  testWidgets(
    'single-finger touch drag on a tool card header and detail scrolls and flings',
    (tester) async {
      const detail = 'tool output line';
      final entry = AssistantEntry(
        id: 'tool-swipe',
        kind: AssistantEntryKind.tool,
        title: 'Tool title',
        toolName: 'read',
        state: AssistantToolState.done,
        detail: detail,
      );
      final scrollable = await _mountTranscript(tester, _fillerAfter(entry));
      final header = find.byKey(const ValueKey('assistant-tool-tool-swipe'));
      await _expectSingleFingerTouchSwipe(
        tester,
        scrollable,
        tester.getCenter(header),
      );

      scrollable.position.jumpTo(0);
      await tester.pump();
      await tester.tap(header);
      await tester.pumpAndSettle();
      await _expectSingleFingerTouchSwipe(
        tester,
        scrollable,
        tester.getCenter(find.text(detail)),
      );
    },
    variant: _mobile,
  );

  testWidgets(
    'single-finger touch drag on an expanded reasoning card scrolls and flings',
    (tester) async {
      const detail = 'reasoning detail line';
      final entry = AssistantEntry(
        id: 'thought-swipe',
        kind: AssistantEntryKind.thought,
        title: 'Reasoning steps',
        text: detail,
      );
      final scrollable = await _mountTranscript(tester, _fillerAfter(entry));
      final title = find.text('Reasoning steps');
      await _expectSingleFingerTouchSwipe(
        tester,
        scrollable,
        tester.getCenter(title),
      );

      scrollable.position.jumpTo(0);
      await tester.pump();
      await tester.tap(title);
      await tester.pumpAndSettle();
      await _expectSingleFingerTouchSwipe(
        tester,
        scrollable,
        tester.getCenter(find.text(detail)),
      );
    },
    variant: _mobile,
  );
}
