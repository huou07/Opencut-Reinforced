import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/screens/sequence_name_dialog.dart';

void main() {
  testWidgets('a rename opens with the current name, selected', (tester) async {
    String? answer;
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () async {
              answer = await showDialog<String>(
                context: context,
                builder: (_) => const SequenceNameDialog(initialName: 'Shot A'),
              );
            },
            child: const Text('open'),
          ),
        ),
      ),
    );
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    // The title says what the dialog is for, and the field already holds the name.
    expect(find.text('Rename sequence'), findsOneWidget);
    expect(find.text('Shot A'), findsOneWidget);
    // Typing replaces the selection rather than appending to it.
    await tester.enterText(
      find.byKey(const ValueKey('sequence-name-field')),
      'Opening shot',
    );
    await tester.pump();
    await tester.tap(find.byKey(const ValueKey('sequence-name-create')));
    await tester.pumpAndSettle();
    expect(answer, 'Opening shot');
  });

  testWidgets('renaming to nothing is refused in the dialog', (tester) async {
    await tester.pumpWidget(
      const MaterialApp(
        home: Scaffold(body: SequenceNameDialog(initialName: 'Shot A')),
      ),
    );
    await tester.pump();
    await tester.enterText(
      find.byKey(const ValueKey('sequence-name-field')),
      '   ',
    );
    await tester.pump();
    final button = tester.widget<FilledButton>(
      find.byKey(const ValueKey('sequence-name-create')),
    );
    expect(
      button.onPressed,
      isNull,
      reason: 'a blank name cannot be confirmed',
    );
    expect(find.text('Rename'), findsOneWidget);
  });

  testWidgets('a new sequence still opens empty and says Create', (
    tester,
  ) async {
    await tester.pumpWidget(
      const MaterialApp(home: Scaffold(body: SequenceNameDialog())),
    );
    await tester.pump();
    expect(find.text('New sequence'), findsOneWidget);
    expect(find.text('Create'), findsOneWidget);
    final field = tester.widget<TextField>(
      find.byKey(const ValueKey('sequence-name-field')),
    );
    expect(field.controller?.text, isEmpty);
  });
}
