import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/assistant/assistant_controller.dart';
import 'package:or_app/assistant/assistant_models.dart';
import 'package:or_app/assistant/assistant_panel.dart';
import 'package:or_app/design/or_theme.dart';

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
}
