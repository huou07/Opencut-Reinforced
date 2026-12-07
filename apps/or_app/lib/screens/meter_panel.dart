import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../project/project_gateway.dart';
import 'spectrum_panel.dart';

/// One track's level, drawn as a horizontal bar with a numbers row.
///
/// Three decisions shape this panel, and all three are about telling the truth
/// about a moving signal:
///
/// * **It shows a hold, not a snapshot.** The block that clipped is over before
///   a person's eye reaches the meter, so the reading is the loudest moment
///   since the last reset. A meter that only showed the current block would
///   flicker through a clip nobody saw.
/// * **Peak and RMS are separate bars.** A peak says how close the track came to
///   full scale; RMS says how loud it is. A track can be loud with quiet peaks
///   and quiet with one sharp transient, and one bar cannot say both.
/// * **Silence is a word, not a bar at zero.** An empty bar and a bar at -120
///   dBFS look identical, and one of them means "this track is playing nothing"
///   while the other means "this track has never played".
/// The master's gain row: a label and a slider that agree at every step of a drag.
///
/// Both live in one widget because they must share the in-flight value. A slider
/// whose value comes straight from the panel's field lags its own thumb —
/// `onChanged` fires per step, the write that follows is async, and the panel is
/// only rebuilt when the engine answers — and a label built by the PARENT cannot
/// be lifted by a `setState` inside the slider. A lane that dragged the control
/// found it: the number WRITTEN was right and the number SHOWN was the one from
/// before the drag.
class _MasterGainRow extends StatefulWidget {
  const _MasterGainRow({
    required this.gainMillidecibels,
    required this.onChanged,
  });

  final int gainMillidecibels;
  final ValueChanged<int> onChanged;

  @override
  State<_MasterGainRow> createState() => _MasterGainRowState();
}

class _MasterGainRowState extends State<_MasterGainRow> {
  int? _dragging;

  @override
  void didUpdateWidget(covariant _MasterGainRow oldWidget) {
    super.didUpdateWidget(oldWidget);
    // A value that arrives from anywhere — the engine answering this write, an
    // undo, a loudness correction — ends the local override, so the control can
    // never drift from the project.
    if (oldWidget.gainMillidecibels != widget.gainMillidecibels) {
      _dragging = null;
    }
  }

  @override
  Widget build(BuildContext context) {
    final gain = _dragging ?? widget.gainMillidecibels;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: Text(
                'Master gain',
                style: TextStyle(
                  fontSize: OrType.tinySize,
                  color: OrColors.textMuted,
                ),
              ),
            ),
            Text(
              '${(gain / 1000.0).toStringAsFixed(1)} dB',
              key: const ValueKey('meter-master-gain-label'),
              style: TextStyle(fontSize: OrType.tinySize),
            ),
          ],
        ),
        Slider(
          key: const ValueKey('meter-master-gain'),
          min: -24.0,
          max: 12.0,
          divisions: 72,
          value: (gain / 1000.0).clamp(-24.0, 12.0),
          onChanged: (value) {
            final millidecibels = (value * 1000).round();
            setState(() => _dragging = millidecibels);
            widget.onChanged(millidecibels);
          },
        ),
      ],
    );
  }
}

class MeterPanel extends StatelessWidget {
  const MeterPanel({
    super.key,
    required this.levels,
    this.buses = const [],
    this.master,
    this.labels = const {},
    this.compact = false,
    this.onReset,
    this.masterGainMillidecibels = 0,
    this.masterCeilingMillidecibels,
    this.onSetMaster,
    this.loudness,
    this.loudnessCorrection,
    this.onAskLoudnessCorrection,
    this.onApplyLoudnessCorrection,
    this.spectrumDb = const [],
    this.spectrumEdgesHz = const [],
  });

  final List<ProjectTrackLevel> levels;

  /// The held level of every named audio bus, after its own fader.
  ///
  /// A group is its own strip: the tracks feeding it are metered BEFORE its
  /// gain, pan and stages, so a group pulled down 10 dB reads 10 dB lower here
  /// and the tracks above keep their own readings. Without this row a person
  /// who grouped five tracks had no way to see what the group did.
  final List<ProjectTrackLevel> buses;

  /// The summed output, drawn apart from the tracks because it answers a
  /// different question: not "is this track too loud" but "is the mix over".
  final ProjectTrackLevel? master;

  /// Track id to the name a person sees, so a row says "A1" and not a UUID.
  final Map<String, String> labels;

  final bool compact;

  /// Forgets every hold. Null when there is nothing to reset against, so the
  /// control is absent rather than present and inert.
  final Future<void> Function()? onReset;

  /// Gain applied to the summed mix, in millidecibels. Zero is unity.
  final int masterGainMillidecibels;

  /// The ceiling the limiter holds the mix under, or null when there is none.
  final int? masterCeilingMillidecibels;

  /// Writes both master controls. Null when there is no session, so the controls
  /// are absent rather than present and inert.
  final Future<void> Function({required int gain, required int? ceiling})?
  onSetMaster;

  /// The programme's integrated loudness, or null before anything passed the gate.
  final ProjectLoudness? loudness;

  /// What the master would have to do to land on a delivery target.
  ///
  /// Asked for rather than computed here: the distance is measured AFTER the
  /// master gain and the limiter, so only the engine knows what the mix is now.
  final ProjectLoudnessCorrection? loudnessCorrection;

  /// Asks the engine for a correction against a target. Null when there is no
  /// session, so the control is absent rather than present and inert.
  final Future<void> Function(ProjectLoudnessTarget target)?
  onAskLoudnessCorrection;

  /// Applies the correction the panel was given. Null when there is nothing to
  /// apply or no session to write with.
  final Future<void> Function(ProjectLoudnessCorrection correction)?
  onApplyLoudnessCorrection;

  /// The summed output's spectrum in dB, lowest band first, or empty until a full
  /// window has been heard.
  final List<double> spectrumDb;
  final List<double> spectrumEdgesHz;

  static const double _floorDb = -60.0;

  /// Where a level sits between the floor and full scale, as 0..1.
  ///
  /// A dB scale, not a linear amplitude one: linear puts everything below -20
  /// dBFS in the last fifth of the bar, which is where a person needs the most
  /// resolution because that is where a quiet track lives.
  static double fraction(double db) {
    if (db <= _floorDb) return 0.0;
    if (db >= 0.0) return 1.0;
    return (db - _floorDb) / -_floorDb;
  }

  @override
  Widget build(BuildContext context) {
    // The empty state used to return before anything else, which would have made
    // the loudness readout disappear exactly when it is most wanted: a programme
    // measured but with no per-track row yet. A programme-level reading does not
    // depend on a track row existing, so the early return now only covers the
    // case where there is nothing at all to say.
    if (levels.isEmpty && buses.isEmpty && master == null && loudness == null) {
      return Padding(
        key: const ValueKey('meter-empty'),
        padding: const EdgeInsets.symmetric(vertical: OrSpacing.x4),
        child: Text(
          'No audio has played yet. Press play, and each audio track reports its level here.',
          style: TextStyle(
            color: OrColors.textMuted,
            fontSize: OrType.tinySize,
          ),
        ),
      );
    }
    return Column(
      key: const ValueKey('meter-tracks'),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (onReset != null) ...[
          Align(
            alignment: Alignment.centerRight,
            child: TextButton.icon(
              key: const ValueKey('meter-reset'),
              onPressed: () => onReset!(),
              icon: const Icon(Icons.restart_alt, size: 14),
              label: Text(
                'Reset holds',
                style: TextStyle(fontSize: OrType.tinySize),
              ),
            ),
          ),
          const SizedBox(height: OrSpacing.x1),
        ],
        // The loudness readout is programme-wide, so it does not depend on a
        // master row existing: a measured programme with no live master reading
        // is still a programme with an integrated loudness.
        if (loudness != null) _loudnessRow(loudness!),
        _loudnessCorrectionRow(),
        // The spectrum sits under the loudness readout because the two answer the
        // same question in different ways: how loud, and loud where.
        SpectrumPanel(
          bandsDb: spectrumDb,
          edgesHz: spectrumEdgesHz,
          compact: compact,
        ),
        if (master != null) ...[
          _row(master!, overrideLabel: 'Master'),
          // The master's own two controls live beside its meter, because the
          // whole reason they exist is the number above them: a person reads
          // "the mix is over" and needs the control in the same glance.
          if (onSetMaster != null) _masterControls(),
          const Divider(height: OrSpacing.x3),
        ],
        for (final level in levels) ...[
          _row(level),
          const SizedBox(height: OrSpacing.x2),
        ],
        // The groups, under the tracks that feed them and above nothing: a bus
        // summarises what several tracks became together, so it belongs below
        // them and beside the master.
        for (final level in buses) ...[
          _row(level, overrideLabel: busLabel(level.trackId)),
          const SizedBox(height: OrSpacing.x2),
        ],
      ],
    );
  }

  /// What a bus row is called.
  ///
  /// The bridge sends `bus:<name>` so one meter list can carry both kinds
  /// without a second type; the row shows the group's own name, because that is
  /// the word the person typed in the mixer.
  static String busLabel(String trackId) =>
      trackId.startsWith('bus:') ? trackId.substring(4) : trackId;

  /// How the programme's peak is stated.
  ///
  /// Two numbers, because they answer different questions and a delivery spec
  /// asks for the second: a **sample** peak is what the converter will write,
  /// and a **true** peak is what a meter will reject, and a file can pass the
  /// first while failing the second. Before the inter-sample measurement existed
  /// this line said "sample peak" and nothing else, which told the truth about
  /// what was measured and left the spec's number out entirely.
  ///
  /// The true peak is omitted rather than shown as zero when it has not been
  /// measured: a programme nobody has played has no inter-sample peak, and
  /// "-120 dBTP" would be a claim about a measurement that did not happen.
  static String peakWords(ProjectLoudness loudness) {
    final sample = 'sample peak ${loudness.peakDbfs.toStringAsFixed(1)} dBFS';
    final truePeak = loudness.truePeakDbtp;
    if (truePeak == null) return sample;
    return 'true peak ${truePeak.toStringAsFixed(1)} dBTP · $sample';
  }

  /// The programme's integrated loudness, said the way a delivery spec asks.
  ///
  /// A peak meter cannot answer this: a programme that peaks at -6 dBFS can be ten
  /// decibels quieter than one that peaks at -10, because loudness follows gated
  /// energy rather than the loudest sample. The distance from each target is shown
  /// signed, so "−4.2 LU from broadcast" reads as a job to do rather than as a
  /// number to interpret.
  Widget _loudnessRow(ProjectLoudness loudness) {
    final integrated = loudness.integratedLufs;
    if (integrated == null) {
      return Padding(
        key: const ValueKey('meter-loudness-empty'),
        padding: const EdgeInsets.only(bottom: OrSpacing.x1),
        child: Text(
          'Loudness: nothing above the gate yet',
          style: TextStyle(
            color: OrColors.textMuted,
            fontSize: OrType.tinySize,
          ),
        ),
      );
    }
    String distance(double? value) => value == null
        ? '—'
        : '${value >= 0 ? '+' : ''}${value.toStringAsFixed(1)} LU';
    return Padding(
      key: const ValueKey('meter-loudness'),
      padding: const EdgeInsets.only(bottom: OrSpacing.x1),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            '${integrated.toStringAsFixed(1)} LUFS integrated',
            key: const ValueKey('meter-loudness-value'),
            style: TextStyle(
              color: OrColors.text,
              fontSize: OrType.tinySize,
              fontWeight: FontWeight.w600,
            ),
          ),
          Text(
            'Broadcast ${distance(loudness.broadcastDistanceLu)} · '
            'Streaming ${distance(loudness.streamingDistanceLu)} · '
            '${peakWords(loudness)}',
            key: const ValueKey('meter-loudness-distance'),
            style: TextStyle(
              color: OrColors.textMuted,
              fontSize: OrType.tinySize,
            ),
          ),
        ],
      ),
    );
  }

  /// The one control the loudness readout implies.
  ///
  /// The meter says "-4.2 LU from broadcast" and, until now, the only way to act
  /// on it was to drag the master fader by an amount the panel never said. The
  /// correction is asked of the ENGINE rather than recomputed here, because a
  /// second copy of the arithmetic is a second answer.
  Widget _loudnessCorrectionRow() {
    final ask = onAskLoudnessCorrection;
    if (ask == null) return const SizedBox.shrink();
    final correction = loudnessCorrection;
    final apply = onApplyLoudnessCorrection;
    return Padding(
      key: const ValueKey('meter-loudness-correction'),
      padding: const EdgeInsets.only(bottom: OrSpacing.x1),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              Expanded(
                child: Text(
                  correction == null ? 'Delivery level' : correction.summary,
                  key: const ValueKey('meter-loudness-correction-summary'),
                  style: TextStyle(
                    color: OrColors.textSecondary,
                    fontSize: OrType.tinySize,
                  ),
                ),
              ),
            ],
          ),
          SizedBox(
            height: 30,
            child: SingleChildScrollView(
              scrollDirection: Axis.horizontal,
              child: Row(
                children: [
                  for (final target in ProjectLoudnessTarget.values)
                    TextButton(
                      key: ValueKey('meter-loudness-target-${target.name}'),
                      onPressed:
                          correction != null && correction.target == target
                          ? null
                          : () => ask(target),
                      child: Text(
                        target.label,
                        style: TextStyle(
                          fontSize: OrType.tinySize,
                          color: correction?.target == target
                              ? OrColors.selection
                              : OrColors.textSecondary,
                        ),
                      ),
                    ),
                  if (correction != null &&
                      correction.actionable &&
                      apply != null)
                    TextButton(
                      key: const ValueKey('meter-loudness-apply'),
                      onPressed: () => apply(correction),
                      child: Text(
                        'Apply',
                        style: TextStyle(
                          fontSize: OrType.tinySize,
                          color: OrColors.selection,
                        ),
                      ),
                    ),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }

  /// The master gain and limiter, stated as values rather than as positions.
  ///
  /// A slider alone cannot say what it is set to, and "−3.0 dB" is exactly what a
  /// person needs after the meter told them the sum clips.
  Widget _masterControls() {
    final ceiling = masterCeilingMillidecibels;
    final ceilingWords = ceiling == null
        ? 'Off'
        : '${(ceiling / 1000.0).toStringAsFixed(1)} dB';
    return Padding(
      key: const ValueKey('meter-master-controls'),
      padding: const EdgeInsets.only(bottom: OrSpacing.x2),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _MasterGainRow(
            gainMillidecibels: masterGainMillidecibels,
            onChanged: (gain) => _write(gain: gain),
          ),
          Row(
            children: [
              Expanded(
                child: Text(
                  'Limiter ceiling',
                  style: TextStyle(
                    fontSize: OrType.tinySize,
                    color: OrColors.textMuted,
                  ),
                ),
              ),
              Text(
                ceilingWords,
                key: const ValueKey('meter-master-ceiling-label'),
                style: TextStyle(fontSize: OrType.tinySize),
              ),
            ],
          ),
          SizedBox(
            height: 32,
            child: SingleChildScrollView(
              scrollDirection: Axis.horizontal,
              child: Row(
                children: [
                  TextButton(
                    key: const ValueKey('meter-master-ceiling-off'),
                    onPressed: ceiling == null
                        ? null
                        : () => _write(ceiling: null),
                    child: const Text('Off'),
                  ),
                  for (final limit in const [-1000, -3000, -6000])
                    TextButton(
                      key: ValueKey('meter-master-ceiling-$limit'),
                      onPressed: ceiling == limit
                          ? null
                          : () => _write(ceiling: limit),
                      child: Text(
                        '${(limit / 1000.0).toStringAsFixed(0)} dB',
                        style: TextStyle(
                          fontSize: OrType.tinySize,
                          color: ceiling == limit
                              ? OrColors.selection
                              : OrColors.textSecondary,
                        ),
                      ),
                    ),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }

  /// Writes the stage, keeping the half the caller did not name.
  void _write({int? gain, int? ceiling, bool clearCeiling = false}) {
    final write = onSetMaster;
    if (write == null) return;
    write(
      gain: gain ?? masterGainMillidecibels,
      ceiling: clearCeiling ? null : (ceiling ?? masterCeilingMillidecibels),
    );
  }

  Widget _row(ProjectTrackLevel level, {String? overrideLabel}) {
    final label = overrideLabel ?? labels[level.trackId] ?? level.trackId;
    // The master has no track id, so its key needs a name of its own or two
    // widgets share an empty one.
    final keyName = level.trackId.isEmpty ? 'master' : level.trackId;
    final clipped = level.clippedSamples > 0;
    return Column(
      key: ValueKey('meter-track-$keyName'),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: Text(
                label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  color: OrColors.text,
                  fontSize: OrType.tinySize,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
            Text(
              level.isSilent
                  ? 'Silent'
                  : '${level.peakDb.toStringAsFixed(1)} dBFS',
              key: ValueKey('meter-value-$keyName'),
              style: TextStyle(
                color: clipped ? OrColors.warning : OrColors.textSecondary,
                fontSize: OrType.tinySize,
              ),
            ),
          ],
        ),
        const SizedBox(height: 2),
        _bar(key: 'meter-peak-$keyName', db: level.peakDb, bold: true),
        if (!compact) ...[
          const SizedBox(height: 2),
          _bar(key: 'meter-rms-$keyName', db: level.rmsDb, bold: false),
        ],
        if (clipped)
          Padding(
            padding: const EdgeInsets.only(top: 2),
            child: Text(
              'Clipped ${level.clippedSamples} ${level.clippedSamples == 1 ? 'sample' : 'samples'} — lower this track\'s level.',
              key: ValueKey('meter-clipped-$keyName'),
              style: TextStyle(
                color: OrColors.warning,
                fontSize: OrType.tinySize,
              ),
            ),
          ),
      ],
    );
  }

  Widget _bar({required String key, required double db, required bool bold}) {
    final fraction = MeterPanel.fraction(db);
    return ClipRRect(
      key: ValueKey(key),
      borderRadius: BorderRadius.circular(2),
      child: SizedBox(
        height: bold ? 8 : 4,
        child: Stack(
          fit: StackFit.expand,
          children: [
            ColoredBox(color: OrColors.backgroundRecessed),
            FractionallySizedBox(
              alignment: Alignment.centerLeft,
              widthFactor: math.max(fraction, 0.001),
              child: ColoredBox(
                color: db > -1.0
                    ? OrColors.warning
                    : bold
                    ? OrColors.selection
                    : OrColors.textSecondary,
              ),
            ),
          ],
        ),
      ),
    );
  }
}
