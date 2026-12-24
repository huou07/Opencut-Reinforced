import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/assistant/assistant_controller.dart';
import 'package:or_app/assistant/assistant_models.dart';
import 'package:or_app/assistant/assistant_panel.dart';
import 'package:or_app/design/or_theme.dart';

void main() {
  testWidgets(
    'scrolling up stops auto-follow and the latest button returns to bottom',
    (tester) async {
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
      expect(finder, findsOneWidget);
      // Start at bottom (auto-follow seeded). Scroll up with a user drag.
      await tester.drag(finder, const Offset(0, 600));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('assistant-scroll-latest')),
        findsOneWidget,
      );

      // Streaming a new chunk while reading older messages must not yank the
      // viewport back to the bottom.
      final scrollable = tester.state<ScrollableState>(
        find.descendant(of: finder, matching: find.byType(Scrollable)).first,
      );
      final positionBefore = scrollable.position.pixels;
      controller.debugSeedConversation(
        state: AssistantConnectionState.ready,
        entries: [
          ...entries,
          AssistantEntry(
            id: 'entry-new',
            kind: AssistantEntryKind.assistant,
            text:
                'A streamed update that arrives while reading older messages.',
          ),
        ],
      );
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 50));
      expect(
        (scrollable.position.pixels - positionBefore).abs(),
        lessThan(4),
        reason: 'auto-follow must not steal scroll while the user reads older messages',
      );

      await tester.tap(find.byKey(const ValueKey('assistant-scroll-latest')));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('assistant-scroll-latest')),
        findsNothing,
      );
      expect(
        scrollable.position.maxScrollExtent - scrollable.position.pixels,
        lessThan(2),
      );
    },
  );
}
