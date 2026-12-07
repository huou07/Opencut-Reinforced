import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/screens/spectrum_panel.dart';

/// The spectrum panel's contract: a scale that is comparable between readings, and
/// a statement instead of bars when there is nothing measured yet.
///
/// The arithmetic is asserted directly rather than through a pixel comparison,
/// because the mapping from a decibel to a bar height IS the contract — a picture
/// only its own render can check is a test of Flutter's canvas.
void main() {
  group('spectrum scale', () {
    test(
      'a level under the floor draws nothing and full scale draws a full bar',
      () {
        expect(SpectrumPanel.fraction(-120), 0);
        expect(SpectrumPanel.fraction(-240), 0);
        expect(SpectrumPanel.fraction(0), 1);
        expect(
          SpectrumPanel.fraction(6),
          1,
          reason: 'a level above full scale must clamp rather than overdraw',
        );
      },
    );

    test('half scale is half a bar, so two readings are comparable', () {
      expect(SpectrumPanel.fraction(-60), closeTo(0.5, 1e-9));
      expect(SpectrumPanel.fraction(-90), closeTo(0.25, 1e-9));
      expect(
        SpectrumPanel.fraction(-30),
        greaterThan(SpectrumPanel.fraction(-60)),
        reason: 'a louder band must draw taller',
      );
    });

    test('a non-finite level draws nothing rather than a full bar', () {
      expect(SpectrumPanel.fraction(double.nan), 0);
      expect(
        SpectrumPanel.fraction(double.negativeInfinity),
        0,
        reason:
            'a width factor of -infinity would throw; the analyser floors, but a '
            'panel must not depend on that',
      );
    });
  });

  group('spectrum labels', () {
    test('band centres are the geometric middle of their edges', () {
      final centres = SpectrumPanel.centresHz([100, 400, 400, 1600]);
      expect(centres.length, 2);
      expect(centres[0], closeTo(200, 1e-9));
      expect(centres[1], closeTo(800, 1e-9));
    });

    test('a frequency is stated in the unit a person reads it in', () {
      expect(SpectrumPanel.frequencyWords(120), '120 Hz');
      expect(SpectrumPanel.frequencyWords(1500), '1.5 kHz');
      expect(SpectrumPanel.frequencyWords(16000), '16.0 kHz');
    });

    test('the loudest band is the one named', () {
      expect(SpectrumPanel.loudestBand(const []), isNull);
      expect(SpectrumPanel.loudestBand(const [-60.0, -12.0, -40.0]), 1);
    });

    test('a spectrum with no bands is not given a peak to name', () {
      expect(SpectrumPanel.loudestBand(const []), isNull);
    });
  });

  group('spectrum panel', () {
    testWidgets('an unmeasured spectrum says so instead of drawing bars', (
      tester,
    ) async {
      await tester.pumpWidget(
        const MaterialApp(
          home: Scaffold(
            body: SpectrumPanel(bandsDb: [], edgesHz: []),
          ),
        ),
      );
      expect(find.byKey(const ValueKey('spectrum-empty')), findsOneWidget);
      expect(find.byKey(const ValueKey('spectrum')), findsNothing);
      expect(find.textContaining('waiting for a full window'), findsOneWidget);
    });

    testWidgets('a measured spectrum names its loudest band and its range', (
      tester,
    ) async {
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: SpectrumPanel(
              bandsDb: const [-70.0, -20.0, -55.0, -80.0],
              edgesHz: const [40, 100, 100, 250, 250, 630, 630, 1600],
            ),
          ),
        ),
      );
      expect(find.byKey(const ValueKey('spectrum')), findsOneWidget);
      expect(find.byKey(const ValueKey('spectrum-empty')), findsNothing);
      expect(
        find.textContaining('loudest band 158 Hz at -20.0 dB'),
        findsOneWidget,
        reason: 'the second band is loudest, and its centre is sqrt(100*250) = 158 Hz',
      );
      expect(find.text('63 Hz'), findsOneWidget);
      expect(find.text('1.0 kHz'), findsOneWidget);
    });

    testWidgets('both ends of the range are still readable on a narrow panel', (
      tester,
    ) async {
      // Measured against the shipped panel: at 240 px with 200 % text the two
      // labels sat in a Row that drew 49 pixels past its own edge, which is the
      // panel the master strip gives the spectrum at a phone width. Both ends
      // are facts, so they wrap rather than being elided.
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(240, 700);
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          home: MediaQuery(
            data: const MediaQueryData(textScaler: TextScaler.linear(2)),
            child: Scaffold(
              body: SingleChildScrollView(
                child: SpectrumPanel(
                  bandsDb: List<double>.generate(31, (i) => -60.0 + i * 2),
                  edgesHz: List<double>.generate(62, (i) => 100.0 + i * 640),
                ),
              ),
            ),
          ),
        ),
      );
      expect(tester.takeException(), isNull);
      expect(find.byKey(const ValueKey('spectrum-low')), findsOneWidget);
      expect(find.byKey(const ValueKey('spectrum-high')), findsOneWidget);
    });
  });
}
