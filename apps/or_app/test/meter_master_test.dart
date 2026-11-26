import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/meter_panel.dart';

/// The master's two controls, and the reason they exist: the meter reports that
/// the summed mix reaches full scale, so something beside it has to be able to
/// hold the mix under a ceiling.
void main() {
  group('loudness readout', loudnessReadoutTests);
  group('loudness correction', loudnessCorrectionTests);
  group('true peak statement', truePeakWordsTests);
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

  testWidgets('a group reads below the tracks that feed it', (tester) async {
    // The whole reason a bus owns a fader: its row must report what the group
    // contributes to the mix, which is NOT what any track above it reports.
    const quietGroup = ProjectTrackLevel(
      trackId: 'bus:Room',
      peakDb: -16.0,
      rmsDb: -22.0,
      clippedSamples: 0,
    );
    await tester.pumpWidget(
      host(const MeterPanel(levels: [trackRow], buses: [quietGroup])),
    );
    await tester.pumpAndSettle();

    expect(
      find.byKey(const ValueKey('meter-track-bus:Room')),
      findsOneWidget,
      reason: 'a bus needs a row of its own, or a group cannot be read',
    );
    expect(
      find.text('Room'),
      findsOneWidget,
      reason: 'the row must say the group\'s name, not the bridge\'s prefix',
    );
    expect(
      find.text('Room'),
      findsOneWidget,
      reason: 'the bus: prefix is a wire detail and must not be drawn',
    );
    expect(find.byKey(const ValueKey('meter-value-bus:Room')), findsOneWidget);
    // Both rows are present and they disagree: the track reads -3, the group
    // reads -16, so a person can see that the group's fader is what is quiet.
    expect(find.text('-3.0 dBFS'), findsOneWidget);
    expect(find.text('-16.0 dBFS'), findsOneWidget);
  });

  testWidgets('the wire prefix a bus id carries is never drawn', (
    tester,
  ) async {
    // A group nothing feeds has no contribution to report, so the panel must
    // draw no row rather than a bar at silence.
    // `bus:` is how one meter list carries both kinds; a row printing it would
    // show a person a word they never typed.
    expect(MeterPanel.busLabel('bus:Room'), 'Room');
    expect(MeterPanel.busLabel('track-a'), 'track-a');
    await tester.pumpWidget(host(const MeterPanel(levels: [trackRow])));
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('meter-track-bus:Room')),
      findsNothing,
      reason: 'a panel given no bus rows must not invent one',
    );
  });

  testWidgets('the master states its gain and ceiling as values', (
    tester,
  ) async {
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
    expect(
      find.byKey(const ValueKey('meter-master-gain-label')),
      findsOneWidget,
    );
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
    expect(
      find.byKey(const ValueKey('meter-master-ceiling-label')),
      findsOneWidget,
    );
    expect(find.text('Off'), findsWidgets);
  });

  testWidgets('dragging the gain writes decibels, not slider units', (
    tester,
  ) async {
    // The slider runs -24..12 dB over 72 divisions, and the engine's field is
    // MILLIdecibels. The conversion is the whole risk — a slider unit written
    // straight through would move the master by a factor of a thousand — and
    // nothing drove this control before: the lane beside this one taps a ceiling
    // chip and asserts the gain it did NOT touch.
    var writtenGain = 0;
    int? writtenCeiling;
    await tester.pumpWidget(
      host(
        MeterPanel(
          levels: const [trackRow],
          master: clipping,
          masterGainMillidecibels: -3000,
          masterCeilingMillidecibels: -1000,
          onSetMaster: ({required int gain, required int? ceiling}) async {
            writtenGain = gain;
            writtenCeiling = ceiling;
          },
        ),
      ),
    );
    await tester.pumpAndSettle();
    // Drag to the far right of the track: the value is whatever the slider
    // reports, so the assertion is on the RELATIONSHIP the control promises
    // rather than on a pixel.
    await tester.drag(
      find.byKey(const ValueKey('meter-master-gain')),
      const Offset(400, 0),
    );
    await tester.pumpAndSettle();
    expect(
      writtenGain,
      12_000,
      reason: 'the right end of the track is +12 dB, in millidecibels',
    );
    expect(
      writtenCeiling,
      -1000,
      reason: 'moving the gain must leave the ceiling alone',
    );
    expect(
      find.text('12.0 dB'),
      findsWidgets,
      reason: 'the label must read the same number that was written',
    );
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
    expect(
      writtenCeiling,
      -3000,
      reason: 'the chip names the ceiling it writes',
    );
    expect(
      writtenGain,
      0,
      reason: 'changing the ceiling must leave the gain alone',
    );
  });

  testWidgets('the controls are absent when there is no session', (
    tester,
  ) async {
    await tester.pumpWidget(
      host(MeterPanel(levels: const [trackRow], master: clipping)),
    );
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('meter-master-controls')), findsNothing);
  });
}

/// The loudness readout: a number a delivery spec asks for, not a peak.
void loudnessReadoutTests() {
  const measured = ProjectLoudness(
    integratedLufs: -18.4,
    broadcastDistanceLu: 4.6,
    streamingDistanceLu: -4.4,
    peakDbfs: -1.2,
    truePeakDbtp: -0.8,
    measuredBlocks: 21,
  );

  testWidgets('the loudness readout states its number and both distances', (
    tester,
  ) async {
    await tester.pumpWidget(
      const MaterialApp(
        home: Scaffold(
          body: MeterPanel(
            levels: [],
            loudness: measured,
            master: ProjectTrackLevel(
              trackId: '',
              peakDb: -1.2,
              rmsDb: -14.0,
              clippedSamples: 0,
            ),
          ),
        ),
      ),
    );
    expect(find.byKey(const ValueKey('meter-loudness-value')), findsOneWidget);
    expect(
      tester
          .widget<Text>(find.byKey(const ValueKey('meter-loudness-value')))
          .data,
      '${measured.integratedLufs!.toStringAsFixed(1)} LUFS integrated',
    );
    final distance = tester
        .widget<Text>(find.byKey(const ValueKey('meter-loudness-distance')))
        .data!;
    // Both targets, signed, and the true peak: a mixer reads "how far and which
    // way", so a bare number would be a number to interpret rather than a job.
    expect(distance, contains('+4.6 LU'));
    expect(distance, contains('-4.4 LU'));
    // Both peaks, because a delivery spec asks about the second one: a file can
    // pass a sample-peak limit and still clip between its samples.
    expect(distance, contains('true peak -0.8 dBTP'));
    expect(distance, contains('sample peak -1.2 dBFS'));
  });

  testWidgets('a programme with nothing above the gate says so', (
    tester,
  ) async {
    await tester.pumpWidget(
      const MaterialApp(
        home: Scaffold(
          body: MeterPanel(
            levels: [],
            loudness: ProjectLoudness(
              integratedLufs: null,
              peakDbfs: -120.0,
              measuredBlocks: 0,
            ),
          ),
        ),
      ),
    );
    expect(find.byKey(const ValueKey('meter-loudness-empty')), findsOneWidget);
    expect(find.byKey(const ValueKey('meter-loudness-value')), findsNothing);
  });
}

/// The peak statement, before and after an inter-sample measurement exists.
void truePeakWordsTests() {
  test(
    'a programme with no inter-sample measurement states only the sample peak',
    () {
      const loudness = ProjectLoudness(
        integratedLufs: -18.4,
        peakDbfs: -1.2,
        measuredBlocks: 21,
      );
      expect(
        MeterPanel.peakWords(loudness),
        'sample peak -1.2 dBFS',
        reason: 'an unmeasured true peak must be omitted, not shown as -120',
      );
    },
  );

  test('a measured programme states both peaks, the spec one first', () {
    const loudness = ProjectLoudness(
      integratedLufs: -18.4,
      peakDbfs: -1.2,
      truePeakDbtp: 0.4,
      measuredBlocks: 21,
    );
    final words = MeterPanel.peakWords(loudness);
    expect(words, 'true peak 0.4 dBTP · sample peak -1.2 dBFS');
    expect(
      words.indexOf('true peak'),
      lessThan(words.indexOf('sample peak')),
      reason: 'a delivery spec asks about the true peak, so it comes first',
    );
  });
}

/// The one control the loudness readout implies.
///
/// The readout already says "-4.2 LU from broadcast"; until now the only way to
/// act on it was to drag the master fader by an amount the panel never said. The
/// correction is asked of the ENGINE, not recomputed in the widget, because a
/// second copy of the arithmetic is a second answer.
void loudnessCorrectionTests() {
  Widget host(MeterPanel panel) => MaterialApp(
    home: Scaffold(body: SingleChildScrollView(child: panel)),
  );

  testWidgets('a correction says what it will do before it does it', (
    tester,
  ) async {
    final asked = <ProjectLoudnessTarget>[];
    final applied = <ProjectLoudnessCorrection>[];
    const correction = ProjectLoudnessCorrection(
      target: ProjectLoudnessTarget.broadcast,
      measuredLufs: -27.2,
      distanceLu: 4.2,
      gainMillidecibels: 4200,
      clamped: false,
      limiterEngaged: false,
      actionable: true,
      summary: 'Raise 4.2 LU to reach Broadcast (-23.0 LUFS): master +4.2 dB.',
    );
    await tester.pumpWidget(
      host(
        MeterPanel(
          levels: const [],
          loudness: const ProjectLoudness(
            integratedLufs: -27.2,
            peakDbfs: -3.0,
            measuredBlocks: 40,
          ),
          loudnessCorrection: correction,
          onAskLoudnessCorrection: (target) async => asked.add(target),
          onApplyLoudnessCorrection: (value) async => applied.add(value),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('meter-loudness-correction')),
      findsOneWidget,
    );
    expect(
      find.text(
        'Raise 4.2 LU to reach Broadcast (-23.0 LUFS): master +4.2 dB.',
      ),
      findsOneWidget,
      reason: 'the sentence travels with the numbers, not from a widget',
    );
    // Ask for the OTHER target, so the lane proves each button names its own
    // target rather than re-asking for the one already chosen.
    await tester.tap(
      find.byKey(const ValueKey('meter-loudness-target-streaming')),
    );
    await tester.pumpAndSettle();
    expect(asked, [ProjectLoudnessTarget.streaming]);
    await tester.tap(find.byKey(const ValueKey('meter-loudness-apply')));
    await tester.pumpAndSettle();
    expect(applied, hasLength(1));
  });

  testWidgets('a mix inside the deadband offers no Apply', (tester) async {
    await tester.pumpWidget(
      host(
        const MeterPanel(
          levels: [],
          loudness: ProjectLoudness(
            integratedLufs: -23.02,
            peakDbfs: -6.0,
            measuredBlocks: 40,
          ),
          loudnessCorrection: ProjectLoudnessCorrection(
            target: ProjectLoudnessTarget.broadcast,
            measuredLufs: -23.02,
            distanceLu: 0.02,
            gainMillidecibels: 20,
            clamped: false,
            limiterEngaged: false,
            actionable: false,
            summary: 'Already at Broadcast (-23.0 LUFS).',
          ),
          onAskLoudnessCorrection: _ignoreTarget,
          // An Apply callback is OFFERED, so `actionable` is the only thing that
          // can hide the button. Without it the lane passes on the missing
          // callback and proves nothing.
          onApplyLoudnessCorrection: _ignoreCorrection,
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('meter-loudness-apply')),
      findsNothing,
      reason:
          'a button that writes the gain the mix already has reports work '
          'nobody did',
    );
  });

  testWidgets('no correction control without a session', (tester) async {
    await tester.pumpWidget(
      host(
        const MeterPanel(
          levels: [],
          loudness: ProjectLoudness(
            integratedLufs: -27.0,
            peakDbfs: -3.0,
            measuredBlocks: 40,
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('meter-loudness-correction')),
      findsNothing,
      reason: 'a control that cannot write is absent, not inert',
    );
  });
}

Future<void> _ignoreTarget(ProjectLoudnessTarget target) async {}

Future<void> _ignoreCorrection(ProjectLoudnessCorrection correction) async {}
