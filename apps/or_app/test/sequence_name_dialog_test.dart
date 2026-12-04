import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/screens/sequence_name_dialog.dart';

/// Opens the dialog and returns the box its answer lands in.
Future<List<String?>> _open(WidgetTester tester) async {
  final answers = <String?>[];
  await tester.pumpWidget(
    MaterialApp(
      home: Builder(
        builder: (context) => Scaffold(
          body: Center(
            child: ElevatedButton(
              onPressed: () async {
                answers.add(
                  await showDialog<String>(
                    context: context,
                    builder: (_) => const SequenceNameDialog(),
                  ),
                );
              },
              child: const Text('open'),
            ),
          ),
        ),
      ),
    ),
  );
  await tester.tap(find.text('open'));
  await tester.pumpAndSettle();
  return answers;
}

FilledButton _createButton(WidgetTester tester) => tester.widget<FilledButton>(
  find.byKey(const ValueKey('sequence-name-create')),
);

void main() {
  testWidgets('a name with spaces around it is trimmed before it is answered', (
    tester,
  ) async {
    final answers = await _open(tester);
    await tester.enterText(
      find.byKey(const ValueKey('sequence-name-field')),
      '  Title shot  ',
    );
    await tester.pump();
    await tester.tap(find.byKey(const ValueKey('sequence-name-create')));
    await tester.pumpAndSettle();
    expect(find.byType(SequenceNameDialog), findsNothing);
    // The engine trims too, and a dialog that forwarded the spaces would send a name
    // the engine then has to correct — or refuse, when the name was only spaces.
    expect(answers.single, 'Title shot');
  });

  testWidgets('create stays disabled until the name has something in it', (
    tester,
  ) async {
    await _open(tester);
    // Disabled rather than silent: a press that does nothing reads as a broken
    // control, and this is the one place a person learns a name is required.
    expect(_createButton(tester).onPressed, isNull);
    await tester.enterText(
      find.byKey(const ValueKey('sequence-name-field')),
      '   ',
    );
    await tester.pump();
    expect(
      _createButton(tester).onPressed,
      isNull,
      reason: 'spaces are not a name',
    );
    await tester.enterText(
      find.byKey(const ValueKey('sequence-name-field')),
      'Shot',
    );
    await tester.pump();
    expect(_createButton(tester).onPressed, isNotNull);
  });

  testWidgets('cancelling answers nothing at all', (tester) async {
    final answers = await _open(tester);
    await tester.enterText(
      find.byKey(const ValueKey('sequence-name-field')),
      'Shot',
    );
    await tester.pump();
    await tester.tap(find.byKey(const ValueKey('sequence-name-cancel')));
    await tester.pumpAndSettle();
    expect(find.byType(SequenceNameDialog), findsNothing);
    expect(answers.single, isNull);
  });
}
