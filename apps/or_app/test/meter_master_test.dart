import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/meter_panel.dart';

/// The master's two controls, and the reason they exist: the meter reports that
/// the summed mix reaches full scale, so something beside it has to be able to
/// hold the mix under a ceiling.
void main() {
  const clipping = ProjectTrackLevel(
    trackId: '',
    peakDb: 0.0,
    rmsDb: -6.0,
    clippedSamples: 12,
  );

  /// A track row, which needs its own id: the master's row is keyed by an empty
  /// id, so a track with an empty id would share its key.
  const trackRow = ProjectTrackLevel(
    trackId: 'track-a',
    peakDb: -3.0,
    rmsDb: -9.0,
    clippedSamples: 0,
  );

  Widget host(MeterPanel panel) => MaterialApp(
    home: Scaffold(body: SingleChildScrollView(child: panel)),
  );

  testWidgets('the master states its gain and ceiling as values', (tester) async {
    await tester.pumpWidget(
      host(
        MeterPanel(
          levels: const [trackRow],
          master: clipping,
          masterGainMillidecibels: -3000,
          masterCeilingMillidecibels: -3000,
          onSetMaster: ({required int gain, required int? ceiling}) async {},
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.byKey(const ValueKey('meter-master-controls')), findsOneWidget);
    expect(find.byKey(const ValueKey('meter-master-gain-label')), findsOneWidget);
    expect(
      find.text('-3.0 dB'),
      findsWidgets,
      reason: 'a slider position cannot say what it is set to',
    );
    // A ceiling of none says so rather than drawing an empty slider.
    await tester.pumpWidget(
      host(
        MeterPanel(
          levels: const [trackRow],
          master: clipping,
          onSetMaster: ({required int gain, required int? ceiling}) async {},
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('meter-master-ceiling-label')), findsOneWidget);
    expect(find.text('Off'), findsWidgets);
  });

  testWidgets('a ceiling chip writes the ceiling it names', (tester) async {
    var writtenGain = 0;
    int? writtenCeiling;
    await tester.pumpWidget(
      host(
        MeterPanel(
          levels: const [trackRow],
          master: clipping,
          onSetMaster: ({required int gain, required int? ceiling}) async {
            writtenGain = gain;
            writtenCeiling = ceiling;
          },
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('meter-master-ceiling--3000')));
    await tester.pumpAndSettle();
    expect(writtenCeiling, -3000, reason: 'the chip names the ceiling it writes');
    expect(writtenGain, 0, reason: 'changing the ceiling must leave the gain alone');
  });

  testWidgets('the controls are absent when there is no session', (tester) async {
    await tester.pumpWidget(
      host(MeterPanel(levels: const [trackRow], master: clipping)),
    );
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('meter-master-controls')), findsNothing);
  });
}
