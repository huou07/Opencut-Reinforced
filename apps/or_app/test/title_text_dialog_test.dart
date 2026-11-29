import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/screens/title_text_dialog.dart';

/// A title must be WORDS the person typed, and nothing at all when they backed out.
void main() {
  /// Opens the dialog and puts the answer where the caller can read it.
  ///
  /// The answer is written into a box rather than returned as a pending future: Flutter's
  /// test guard requires every guarded call to be awaited before the next one, and a
  /// returned future would let the caller's `enterText` run while `pumpWidget` was still
  /// in flight — which is the "guarded function conflict" this lane first hit.
  Future<void> ask(WidgetTester tester, List<String?> answer) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => Scaffold(
            body: TextButton(
              onPressed: () async {
                answer[0] = await showDialog<String>(
                  context: context,
                  builder: (_) => const TitleTextDialog(),
                );
              },
              child: const Text('ask'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('ask'));
    await tester.pumpAndSettle();
  }

  testWidgets('the words that were typed are the answer, trimmed', (
    tester,
  ) async {
    final answer = <String?>[null];
    await ask(tester, answer);
    await tester.enterText(
      find.byKey(const ValueKey('title-text-field')),
      '  Chapter one  ',
    );
    await tester.pump();
    await tester.tap(find.byKey(const ValueKey('title-text-add')));
    await tester.pumpAndSettle();

    expect(
      answer[0],
      'Chapter one',
      reason: 'the engine trims too, so the dialog trims rather than sending spaces',
    );
  });

  testWidgets('a blank title cannot be added', (tester) async {
    await ask(tester, <String?>[null]);
    // The button starts disabled and stays disabled while the field is empty, so a
    // press that does nothing is never offered in the first place.
    final add = tester.widget<FilledButton>(
      find.byKey(const ValueKey('title-text-add')),
    );
    expect(add.onPressed, isNull);

    await tester.enterText(
      find.byKey(const ValueKey('title-text-field')),
      '   ',
    );
    await tester.pump();
    expect(
      tester
          .widget<FilledButton>(find.byKey(const ValueKey('title-text-add')))
          .onPressed,
      isNull,
      reason: 'spaces are not a title',
    );
  });

  testWidgets(
    'backing out answers null, which is not the same as a blank title',
    (tester) async {
      final answer = <String?>['not null to begin with'];
      await ask(tester, answer);
      await tester.tap(find.byKey(const ValueKey('title-text-cancel')));
      await tester.pumpAndSettle();
      expect(answer[0], isNull);
    },
  );
}
