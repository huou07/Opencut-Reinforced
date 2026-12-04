import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/design/or_theme.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/meter_panel.dart';

Widget _host(Widget child) => MaterialApp(
  theme: OrTheme.dark,
  home: Scaffold(body: SingleChildScrollView(child: child)),
);

ProjectTrackLevel _level(
  String id,
  double peak,
  double rms, {
  int clipped = 0,
}) => ProjectTrackLevel(
  trackId: id,
  peakDb: peak,
  rmsDb: rms,
  clippedSamples: clipped,
);

void main() {
  testWidgets('a meter with no audio says so instead of drawing silence', (
    tester,
  ) async {
    await tester.pumpWidget(_host(const MeterPanel(levels: [])));
    // A bar at zero and a bar reading nothing look the same; the word is the
    // only thing that tells a person which state they are in.
    expect(find.byKey(const ValueKey('meter-empty')), findsOneWidget);
    expect(find.byKey(const ValueKey('meter-tracks')), findsNothing);
  });

  testWidgets(
    'each track reports its own level under the name a person knows',
    (tester) async {
      await tester.pumpWidget(
        _host(
          MeterPanel(
            levels: [
              _level('track-a', -6.0, -12.0),
              _level('track-b', -26.0, -30.0),
            ],
            labels: const {'track-a': 'A1', 'track-b': 'A2'},
          ),
        ),
      );
      expect(find.text('A1'), findsOneWidget);
      expect(find.text('A2'), findsOneWidget);
      expect(find.text('-6.0 dBFS'), findsOneWidget);
      expect(find.text('-26.0 dBFS'), findsOneWidget);
      // The rows are separate widgets, so a reordering bug would be visible.
      expect(find.byKey(const ValueKey('meter-track-track-a')), findsOneWidget);
      expect(find.byKey(const ValueKey('meter-track-track-b')), findsOneWidget);
    },
  );

  testWidgets(
    'a silent track says Silent rather than minus one hundred twenty',
    (tester) async {
      await tester.pumpWidget(
        _host(MeterPanel(levels: [_level('track-a', -120.0, -120.0)])),
      );
      expect(find.text('Silent'), findsOneWidget);
      expect(find.textContaining('dBFS'), findsNothing);
    },
  );

  testWidgets('a clipped track warns and names the count', (tester) async {
    await tester.pumpWidget(
      _host(MeterPanel(levels: [_level('track-a', 0.2, -3.0, clipped: 137)])),
    );
    expect(find.byKey(const ValueKey('meter-clipped-track-a')), findsOneWidget);
    expect(find.textContaining('137 samples'), findsOneWidget);
  });

  testWidgets('a reset control appears only when there is something to reset', (
    tester,
  ) async {
    // Absent rather than inert: a Reset button that cannot reset is the exact
    // defect this round removed.
    await tester.pumpWidget(
      _host(MeterPanel(levels: [_level('track-a', -6.0, -12.0)])),
    );
    expect(find.byKey(const ValueKey('meter-reset')), findsNothing);

    var resets = 0;
    await tester.pumpWidget(
      _host(
        MeterPanel(
          levels: [_level('track-a', -6.0, -12.0)],
          onReset: () async => resets++,
        ),
      ),
    );
    await tester.tap(find.byKey(const ValueKey('meter-reset')));
    await tester.pumpAndSettle();
    expect(resets, 1, reason: 'the control must reach the callback');
  });

  testWidgets(
    'the master sits apart from the tracks and can be over on its own',
    (tester) async {
      await tester.pumpWidget(
        _host(
          MeterPanel(
            levels: [
              _level('track-a', -6.0, -9.0),
              _level('track-b', -6.0, -9.0),
            ],
            master: _level('', 0.3, -1.0),
            labels: const {'track-a': 'A1', 'track-b': 'A2'},
          ),
        ),
      );
      // Both tracks fine, the mix over: the row a person needs is a separate one.
      expect(find.text('Master'), findsOneWidget);
      expect(find.byKey(const ValueKey('meter-track-master')), findsOneWidget);
      expect(find.text('0.3 dBFS'), findsOneWidget);
      // The value carries its own key, so a test can assert the master's reading
      // rather than "some row shows a number".
      expect(find.byKey(const ValueKey('meter-value-master')), findsOneWidget);
      expect(find.text('-6.0 dBFS'), findsNWidgets(2));
    },
  );

  test('the bar is a decibel scale, where a quiet track still has room', () {
    // Linear amplitude would put -30 dBFS at 3 % of the bar, which is where a
    // person needs the most resolution.
    expect(MeterPanel.fraction(0.0), 1.0);
    expect(MeterPanel.fraction(-60.0), 0.0);
    expect(MeterPanel.fraction(-120.0), 0.0);
    expect(MeterPanel.fraction(-30.0), closeTo(0.5, 0.001));
    expect(MeterPanel.fraction(-6.0), closeTo(0.9, 0.001));
  });
}
