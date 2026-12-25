import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/design/or_colors.dart';
import 'package:or_app/shell/command_palette.dart';

/// Mounts the palette over a bare screen and answers which commands ran.
Future<List<String>> _open(WidgetTester tester) async {
  final ran = <String>[];
  await tester.pumpWidget(
    MaterialApp(
      home: Builder(
        builder: (context) => Scaffold(
          body: TextButton(
            onPressed: () => showOrCommandPalette(
              context,
              (_) {},
              actions: [
                CommandPaletteAction(
                  label: 'Zulu Save',
                  onSelected: () => ran.add('save'),
                ),
                CommandPaletteAction(
                  label: 'Zulu Split',
                  onSelected: () => ran.add('split'),
                ),
                CommandPaletteAction(
                  label: 'Zulu Close',
                  onSelected: () => ran.add('close'),
                ),
              ],
            ),
            child: const Text('open'),
          ),
        ),
      ),
    ),
  );
  await tester.tap(find.text('open'));
  await tester.pumpAndSettle();
  return ran;
}

Finder get _field => find.byKey(const ValueKey('command-palette-query'));

/// The colour a row is painted, read off the `Container` inside it.
Color? _rowColour(WidgetTester tester, String key) {
  final container = tester.widget<Container>(
    find.descendant(
      of: find.byKey(ValueKey(key)),
      matching: find.byType(Container),
    ),
  );
  return (container.decoration as BoxDecoration?)?.color;
}

void main() {
  testWidgets('Enter runs the highlighted command', (tester) async {
    final ran = await _open(tester);
    await tester.enterText(_field, 'zulu');
    await tester.pumpAndSettle();
    expect(
      _rowColour(tester, 'command-zulu-save'),
      OrColors.surfaceSelected,
      reason: 'the row Enter would run has to look different from the others',
    );
    expect(
      _rowColour(tester, 'command-zulu-split'),
      isNot(OrColors.surfaceSelected),
    );

    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();

    expect(ran, ['save']);
    expect(
      _field,
      findsNothing,
      reason: 'running a command closes the palette',
    );
  });

  testWidgets(
    'the arrows move the highlight, and Enter runs what it points at',
    (tester) async {
      final ran = await _open(tester);
      await tester.enterText(_field, 'zulu');
      await tester.pumpAndSettle();
      // The three actions are the only matches, in the order they were passed:
      // the first is the highlight until an arrow moves it.
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.pumpAndSettle();
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(ran, ['split']);

      final ran2 = await _open(tester);
      await tester.enterText(_field, 'zulu');
      await tester.pumpAndSettle();
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowUp);
      await tester.pumpAndSettle();
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(ran2, [
        'close',
      ], reason: 'ArrowUp from the first row wraps to the last');
    },
  );

  testWidgets('typing again puts the highlight back on the first match', (
    tester,
  ) async {
    final ran = await _open(tester);
    await tester.enterText(_field, 'zulu');
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.pumpAndSettle();
    await tester.enterText(_field, 'zulu s');
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(
      ran,
      ['save'],
      reason:
          'the highlight follows the list, so narrowing it has to put the '
          'highlight back on the first match rather than on a stale index',
    );
  });

  testWidgets('Enter on an empty result list closes nothing and runs nothing', (
    tester,
  ) async {
    final ran = await _open(tester);
    await tester.enterText(_field, 'zzzz');
    await tester.pumpAndSettle();
    expect(find.text('No matching commands'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(ran, isEmpty);
    expect(_field, findsOneWidget, reason: 'an empty list is not a decision');
  });

  testWidgets('Escape still closes the palette', (tester) async {
    final ran = await _open(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(ran, isEmpty);
    expect(_field, findsNothing);
  });
}
