import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/screens/sequence_output_dialog.dart';

void main() {
  testWidgets('the dialog opens on what the sequence is', (tester) async {
    await tester.pumpWidget(
      const MaterialApp(
        home: Scaffold(
          body: SequenceOutputDialog(
            width: 1920,
            height: 1080,
            rateNumerator: 24,
            rateDenominator: 1,
            shutterBasisPoints: 5000,
          ),
        ),
      ),
    );
    await tester.pump();
    expect(find.text('1920'), findsOneWidget);
    expect(find.text('1080'), findsOneWidget);
    // The field's own VALUE, not a hint: `24/1` also appears as the rate field's hint text,
    // so a `find.text` here would pass on the placeholder it was meant to distinguish from.
    final rate = tester.widget<TextField>(
      find.byKey(const ValueKey('sequence-output-rate')),
    );
    expect(rate.controller?.text, '24/1');
    // 5 000 basis points is a 180 degree shutter, which is what a person says.
    expect(find.text('180.0'), findsOneWidget);
  });

  testWidgets(
    'a shutter is asked for in degrees and answered in basis points',
    (tester) async {
      SequenceOutputAnswer? answer;
      await tester.pumpWidget(
        MaterialApp(
          home: Builder(
            builder: (context) => TextButton(
              onPressed: () async {
                answer = await showDialog<SequenceOutputAnswer>(
                  context: context,
                  builder: (_) => const SequenceOutputDialog(
                    width: 1920,
                    height: 1080,
                    rateNumerator: 24,
                    rateDenominator: 1,
                    shutterBasisPoints: 0,
                  ),
                );
              },
              child: const Text('open'),
            ),
          ),
        ),
      );
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const ValueKey('sequence-output-shutter')),
        '90',
      );
      await tester.pump();
      await tester.tap(find.byKey(const ValueKey('sequence-output-apply')));
      await tester.pumpAndSettle();
      // 90 degrees is a quarter of the frame interval: 2 500 ten-thousandths.
      expect(answer?.shutterBasisPoints, 2500);
      // The canvas and rate were not touched, so they are absent rather than restated.
      expect(answer?.width, 1920);
      expect(answer?.rateNumerator, 24);
    },
  );

  testWidgets('half a canvas cannot be submitted', (tester) async {
    await tester.pumpWidget(
      const MaterialApp(
        home: Scaffold(
          body: SequenceOutputDialog(
            width: 1920,
            height: 1080,
            rateNumerator: 24,
            rateDenominator: 1,
            shutterBasisPoints: 0,
          ),
        ),
      ),
    );
    await tester.pump();
    await tester.enterText(
      find.byKey(const ValueKey('sequence-output-height')),
      '',
    );
    await tester.pump();
    expect(
      find.byKey(const ValueKey('sequence-output-problem')),
      findsOneWidget,
    );
    final button = tester.widget<FilledButton>(
      find.byKey(const ValueKey('sequence-output-apply')),
    );
    expect(button.onPressed, isNull);
  });

  testWidgets('a rate that is not NUM/DEN is refused in the field', (
    tester,
  ) async {
    await tester.pumpWidget(
      const MaterialApp(
        home: Scaffold(
          body: SequenceOutputDialog(
            width: 1920,
            height: 1080,
            rateNumerator: 24,
            rateDenominator: 1,
            shutterBasisPoints: 0,
          ),
        ),
      ),
    );
    await tester.pump();
    await tester.enterText(
      find.byKey(const ValueKey('sequence-output-rate')),
      'twenty four',
    );
    await tester.pump();
    expect(find.text('A frame rate is NUM/DEN, like 24/1.'), findsOneWidget);
  });
}
