import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/clip_time_dialog.dart';

/// The clip-time dialog asks in seconds and answers an exact rational.
///
/// A rational is the project's time, not a person's. Asking for numerator and denominator
/// would make everyone who wants "one and a half seconds" do division at the door; asking
/// for seconds and composing the rational from the typed thousandths is the same trick the
/// frame-rate control uses.
void main() {
  test('a whole number of seconds is that many seconds', () {
    expect(
      ClipTimeDialog.parseSeconds('3'),
      ProjectRationalTime(BigInt.from(3), 1),
    );
  });

  test('a fraction of a second becomes an exact rational', () {
    expect(
      ClipTimeDialog.parseSeconds('1.5'),
      ProjectRationalTime(BigInt.from(3), 2),
      reason: '1.5 s is 3/2 s, reduced',
    );
    expect(
      ClipTimeDialog.parseSeconds('0.25'),
      ProjectRationalTime(BigInt.one, 4),
    );
  });

  test('three decimals are exact at a thousandth', () {
    expect(
      ClipTimeDialog.parseSeconds('0.001'),
      ProjectRationalTime(BigInt.one, 1000),
    );
  });

  test('text that is not a time is refused rather than guessed at', () {
    expect(ClipTimeDialog.parseSeconds(''), isNull);
    expect(ClipTimeDialog.parseSeconds('abc'), isNull);
    expect(
      ClipTimeDialog.parseSeconds('1.2345'),
      isNull,
      reason: 'four decimals would be silently truncated',
    );
    expect(ClipTimeDialog.parseSeconds('1.2.3'), isNull);
  });

  test('the initial time is shown as the seconds a person would type', () {
    expect(
      ClipTimeDialog.initialSecondsText(ProjectRationalTime(BigInt.from(3), 1)),
      '3',
    );
    expect(
      ClipTimeDialog.initialSecondsText(ProjectRationalTime(BigInt.from(3), 2)),
      '1.5',
    );
    // Rounded DOWN, so a person never confirms a move bigger than the one they were shown.
    expect(
      ClipTimeDialog.initialSecondsText(
        ProjectRationalTime(BigInt.from(2000), 3),
      ),
      '666.666',
    );
  });

  testWidgets('typing garbage says why instead of closing', (tester) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () => showDialog<ProjectRationalTime>(
              context: context,
              builder: (_) =>
                  ClipTimeDialog(initial: ProjectRationalTime(BigInt.zero, 1)),
            ),
            child: const Text('open'),
          ),
        ),
      ),
    );
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();

    await tester.enterText(find.byKey(const ValueKey('clip-time-field')), 'x');
    await tester.tap(find.byKey(const ValueKey('clip-time-confirm')));
    await tester.pumpAndSettle();
    expect(
      find.textContaining('A time is a number of seconds'),
      findsOneWidget,
      reason: 'the dialog must stay open and say what it wants',
    );
  });

  testWidgets('a negative start is refused with its own sentence', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () => showDialog<ProjectRationalTime>(
              context: context,
              builder: (_) =>
                  ClipTimeDialog(initial: ProjectRationalTime(BigInt.zero, 1)),
            ),
            child: const Text('open'),
          ),
        ),
      ),
    );
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();

    await tester.enterText(find.byKey(const ValueKey('clip-time-field')), '-2');
    await tester.tap(find.byKey(const ValueKey('clip-time-confirm')));
    await tester.pumpAndSettle();
    expect(
      find.textContaining('cannot start before the sequence'),
      findsOneWidget,
    );
  });
}
