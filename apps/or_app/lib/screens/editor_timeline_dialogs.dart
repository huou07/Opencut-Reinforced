import 'dart:async';
import 'dart:convert';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:or_app_bridge/or_app_bridge.dart' as rust;

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../project/project_gateway.dart';
import '../project/track_effect_fields.dart';
import '../widgets/or_color_field.dart';
import 'effect_browser_panel.dart';
import '../support/timeline_labels.dart';
import 'editor_timeline_shared.dart';

class TimelineTextClipEdit {
  const TimelineTextClipEdit({required this.content, required this.duration});

  final ProjectTimelineTextContent content;
  final ProjectRationalTime duration;
}

Future<void> editTimelineTextClip({
  required BuildContext context,
  required ProjectReadModel? project,
  required ProjectTimelineTrack track,
  required ProjectTimelineClip clip,
  required Future<void> Function(
    ProjectReadModel,
    ProjectTimelineTrack,
    ProjectTimelineClip,
    ProjectRationalTime,
    ProjectTimelineTextContent,
  )?
  onUpdate,
}) async {
  if (project == null || onUpdate == null) return;
  final edit = await showTimelineTextClipDialog(
    context: context,
    contentKind: clip.contentKind,
    text: clip.text ?? '',
    duration: clip.timelineDuration,
    formatting: clip.formatting ?? ProjectTextFormatting.defaults,
  );
  if (edit != null) {
    await onUpdate(project, track, clip, edit.duration, edit.content);
  }
}

int greatestCommonDivisor(int left, int right) {
  var a = left.abs();
  var b = right.abs();
  while (b != 0) {
    final remainder = a % b;
    a = b;
    b = remainder;
  }
  return a == 0 ? 1 : a;
}

String playbackSpeedLabel(ProjectRationalRate rate) {
  final value = rate.numerator / rate.denominator;
  if (rate.numerator == rate.denominator) return '1×';
  return '${value.toStringAsFixed(value == value.roundToDouble() ? 0 : 2)}×';
}

/// The playback-rate range the core accepts: 1/16× through 16×.
bool _playbackRateInBounds(ProjectRationalRate rate) =>
    rate.numerator > 0 &&
    rate.denominator > 0 &&
    rate.numerator <= 16 * rate.denominator &&
    rate.denominator <= 16 * rate.numerator;

ProjectRationalRate? _parsePlaybackRate(String text) {
  final raw = text.trim().replaceAll('×', '').replaceAll('x', '');
  if (raw.isEmpty) return null;
  int? numerator;
  int? denominator;
  final slash = raw.indexOf('/');
  if (slash >= 0) {
    numerator = int.tryParse(raw.substring(0, slash).trim());
    denominator = int.tryParse(raw.substring(slash + 1).trim());
  } else {
    final value = double.tryParse(raw);
    if (value == null || !value.isFinite || value <= 0) return null;
    var decimals = 0;
    final dot = raw.indexOf('.');
    if (dot >= 0) decimals = raw.length - dot - 1;
    final scale = math.pow(10, decimals.clamp(0, 6)).toInt();
    numerator = (value * scale).round();
    denominator = scale;
  }
  if (numerator == null ||
      denominator == null ||
      numerator <= 0 ||
      denominator <= 0) {
    return null;
  }
  final divisor = greatestCommonDivisor(numerator, denominator);
  final rate = ProjectRationalRate(
    numerator ~/ divisor,
    denominator ~/ divisor,
  );
  return _playbackRateInBounds(rate) ? rate : null;
}

String _playbackRateText(ProjectRationalRate rate) {
  final value = rate.numerator / rate.denominator;
  if (rate.denominator == 1) return '${rate.numerator}';
  return value.toStringAsFixed(4).replaceFirst(RegExp(r'\.?0+$'), '');
}

Future<double?> showClipVolumeDialog(
  BuildContext context,
  double initialDecibels,
) async {
  var decibels = initialDecibels.clamp(-24.0, 12.0).toDouble();
  return showDialog<double>(
    context: context,
    builder: (context) => StatefulBuilder(
      builder: (context, setDialogState) => AlertDialog(
        // Value, slider and the quiet-until line: short at 100 %, taller than
        // a phone's dialog box at 200 %.
        scrollable: true,
        title: const Text('Clip volume'),
        content: SizedBox(
          width: 340,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(
                '${decibels.toStringAsFixed(1)} dB',
                key: const ValueKey('timeline-volume-value'),
                style: const TextStyle(
                  fontSize: 24,
                  fontWeight: FontWeight.w600,
                ),
              ),
              Slider(
                key: const ValueKey('timeline-volume-slider'),
                value: decibels,
                min: -24,
                max: 12,
                divisions: 72,
                label: '${decibels.toStringAsFixed(1)} dB',
                onChanged: (value) => setDialogState(() => decibels = value),
              ),
              Text(
                '0 dB is the original level. −12 dB is a quiet background.',
                style: TextStyle(color: OrColors.textSecondary, fontSize: 12),
              ),
            ],
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(),
            child: const Text('Cancel'),
          ),
          FilledButton(
            key: const ValueKey('timeline-volume-save'),
            onPressed: () => Navigator.of(context).pop(decibels),
            child: const Text('Apply'),
          ),
        ],
      ),
    ),
  );
}

Future<ProjectRationalRate?> showPlaybackSpeedDialog(
  BuildContext context,
  ProjectRationalRate initial,
) => showDialog<ProjectRationalRate>(
  context: context,
  builder: (_) => _PlaybackSpeedDialog(initial: initial),
);

class _PlaybackSpeedDialog extends StatefulWidget {
  const _PlaybackSpeedDialog({required this.initial});

  final ProjectRationalRate initial;

  @override
  State<_PlaybackSpeedDialog> createState() => _PlaybackSpeedDialogState();
}

class _PlaybackSpeedDialogState extends State<_PlaybackSpeedDialog> {
  static const _presets = [
    ProjectRationalRate(1, 16),
    ProjectRationalRate(1, 8),
    ProjectRationalRate(1, 4),
    ProjectRationalRate(1, 2),
    ProjectRationalRate(1, 1),
    ProjectRationalRate(3, 2),
    ProjectRationalRate(2, 1),
    ProjectRationalRate(4, 1),
    ProjectRationalRate(8, 1),
    ProjectRationalRate(16, 1),
  ];

  late ProjectRationalRate _rate = _playbackRateInBounds(widget.initial)
      ? widget.initial
      : const ProjectRationalRate(1, 1);
  late double _value = (_rate.numerator / _rate.denominator)
      .clamp(1 / 16, 16.0)
      .toDouble();
  late final TextEditingController _controller = TextEditingController(
    text: _playbackRateText(_rate),
  );
  String? _error;

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  void _setRate(ProjectRationalRate next) {
    setState(() {
      _rate = next;
      _value = (next.numerator / next.denominator)
          .clamp(1 / 16, 16.0)
          .toDouble();
      _controller.text = _playbackRateText(next);
      _error = null;
    });
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      // The family rule every dialog here follows: a `Column` of fields long
      // enough to outgrow a short window scrolls instead of clipping.
      scrollable: true,
      title: const Text('Clip speed'),
      content: SizedBox(
        width: 360,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(
              '${_playbackRateText(_rate)}×',
              key: const ValueKey('timeline-speed-value'),
              textAlign: TextAlign.center,
              style: const TextStyle(fontSize: 24, fontWeight: FontWeight.w600),
            ),
            Slider(
              key: const ValueKey('timeline-speed-slider'),
              value: _value,
              min: 1 / 16,
              max: 16,
              divisions: 255,
              label: '${_value.toStringAsFixed(2)}×',
              onChanged: (next) => _setRate(
                _parsePlaybackRate(next.toStringAsFixed(4)) ?? _rate,
              ),
            ),
            TextField(
              key: const ValueKey('timeline-speed-exact'),
              controller: _controller,
              keyboardType: const TextInputType.numberWithOptions(
                decimal: true,
              ),
              decoration: InputDecoration(
                labelText: 'Exact speed (e.g. 1.5 or 5/2)',
                isDense: true,
                errorText: _error,
                helperText: 'Between 1/16× and 16×. Fractions stay exact.',
              ),
              onChanged: (text) {
                final parsed = _parsePlaybackRate(text);
                setState(() {
                  if (parsed == null) {
                    _error = 'Enter a speed from 0.0625 to 16 (or a fraction).';
                  } else {
                    _rate = parsed;
                    _value = (parsed.numerator / parsed.denominator)
                        .clamp(1 / 16, 16.0)
                        .toDouble();
                    _error = null;
                  }
                });
              },
            ),
            const SizedBox(height: OrSpacing.x1),
            Wrap(
              spacing: OrSpacing.x1,
              alignment: WrapAlignment.center,
              children: [
                for (final preset in _presets)
                  ChoiceChip(
                    key: ValueKey(
                      'timeline-speed-preset-${preset.numerator}-${preset.denominator}',
                    ),
                    label: Text(playbackSpeedLabel(preset)),
                    selected:
                        preset.numerator * _rate.denominator ==
                        _rate.numerator * preset.denominator,
                    onSelected: (_) => _setRate(preset),
                  ),
              ],
            ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        FilledButton(
          key: const ValueKey('timeline-speed-save'),
          onPressed: _error != null
              ? null
              : () => Navigator.of(context).pop(_rate),
          child: const Text('Apply'),
        ),
      ],
    );
  }
}

Widget textStyleSlider({
  required String keyName,
  required String label,
  required double value,
  required double min,
  required double max,
  required String display,
  required ValueChanged<double> onChanged,
  int? divisions,
}) => Row(
  children: [
    SizedBox(
      width: 104,
      child: Text(label, style: const TextStyle(fontSize: OrType.tinySize)),
    ),
    Expanded(
      child: Slider(
        key: ValueKey(keyName),
        value: value.clamp(min, max),
        min: min,
        max: max,
        divisions: divisions ?? (max - min).round(),
        onChanged: onChanged,
      ),
    ),
    SizedBox(
      width: 48,
      child: Text(
        display,
        textAlign: TextAlign.end,
        style: TextStyle(
          color: OrColors.textSecondary,
          fontSize: OrType.tinySize,
        ),
      ),
    ),
  ],
);

Future<TimelineTextClipEdit?> showTimelineTextClipDialog({
  required BuildContext context,
  required ProjectTimelineClipContentKind contentKind,
  String text = '',
  required ProjectRationalTime duration,
  required ProjectTextFormatting formatting,
}) async {
  if (contentKind == ProjectTimelineClipContentKind.media) return null;
  final textController = TextEditingController(text: text);
  final durationController = TextEditingController(text: duration.canonical);
  final sizeController = TextEditingController(
    text: (formatting.sizeMilliPoints / 1000)
        .toStringAsFixed(3)
        .replaceFirst(RegExp(r'\.?0+$'), ''),
  );
  var font = formatting.font;
  var weight = formatting.weight;
  var alignment = formatting.alignment;
  var textColor = formatting.color;
  var anchor = formatting.anchor;
  var offsetX = formatting.offsetXBasisPoints.toDouble();
  var offsetY = formatting.offsetYBasisPoints.toDouble();
  var opacityPercent = formatting.opacityBasisPoints / 100.0;
  var lineHeight = formatting.lineHeightPermille / 1000.0;
  var trackingPoints = formatting.letterSpacingMilliPoints / 1000.0;
  var backgroundEnabled = formatting.background != null;
  var backgroundPercent = (formatting.background?.color.alpha ?? 170) / 2.55;
  var backgroundRed = formatting.background?.color.red ?? 0;
  var backgroundGreen = formatting.background?.color.green ?? 0;
  var backgroundBlue = formatting.background?.color.blue ?? 0;
  var backgroundPadding =
      (formatting.background?.paddingMilliPoints ?? 8000) / 1000.0;
  bool fieldsAreValid() {
    final durationValue = ProjectRationalTime.tryParse(durationController.text);
    final sizePoints = double.tryParse(sizeController.text.trim());
    final maxTextBytes = contentKind == ProjectTimelineClipContentKind.caption
        ? 4096
        : 65536;
    return textController.text.trim().isNotEmpty &&
        utf8.encode(textController.text).length <= maxTextBytes &&
        durationValue != null &&
        durationValue.numerator > BigInt.zero &&
        sizePoints != null &&
        sizePoints.isFinite &&
        sizePoints >= 4 &&
        sizePoints <= 256;
  }

  final canSave = ValueNotifier(fieldsAreValid());
  void updateValidity() => canSave.value = fieldsAreValid();
  textController.addListener(updateValidity);
  durationController.addListener(updateValidity);
  sizeController.addListener(updateValidity);
  final title = switch (contentKind) {
    ProjectTimelineClipContentKind.text =>
      text.isEmpty ? 'Add Title' : 'Edit Title',
    ProjectTimelineClipContentKind.caption =>
      text.isEmpty ? 'Add Manual Caption' : 'Edit Manual Caption',
    ProjectTimelineClipContentKind.media => '',
    // This dialog edits TEXT; reaching it for a compound clip would be a
    // caller's mistake, and an empty title is the honest answer rather than a
    // sentence about sequences in a box meant for words.
    ProjectTimelineClipContentKind.compound => '',
  };
  try {
    return await showDialog<TimelineTextClipEdit>(
      context: context,
      builder: (dialogContext) => StatefulBuilder(
        builder: (dialogContext, setDialogState) => AlertDialog(
          title: Text(title),
          content: SingleChildScrollView(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                TextField(
                  key: const ValueKey('timeline-text-content'),
                  controller: textController,
                  autofocus: true,
                  minLines: 2,
                  maxLines: 4,
                  decoration: InputDecoration(
                    labelText:
                        contentKind == ProjectTimelineClipContentKind.text
                        ? 'Title text'
                        : 'Caption text',
                    hintText: 'Enter text',
                    isDense: true,
                  ),
                ),
                ExactRationalField(
                  fieldKey: const ValueKey('timeline-text-duration'),
                  label: 'Duration (NUM/DEN seconds)',
                  controller: durationController,
                  onChanged: updateValidity,
                ),
                Padding(
                  padding: const EdgeInsets.only(top: OrSpacing.x2),
                  child: TextField(
                    key: const ValueKey('timeline-text-size'),
                    controller: sizeController,
                    keyboardType: const TextInputType.numberWithOptions(
                      decimal: true,
                    ),
                    decoration: const InputDecoration(
                      labelText: 'Font size (pt)',
                      isDense: true,
                    ),
                  ),
                ),
                const SizedBox(height: OrSpacing.x2),
                DropdownButtonFormField<ProjectFontIdentity>(
                  isExpanded: true,
                  key: const ValueKey('timeline-text-font'),
                  initialValue: font,
                  decoration: const InputDecoration(
                    labelText: 'Font',
                    isDense: true,
                  ),
                  items: const [
                    DropdownMenuItem(
                      value: ProjectFontIdentity.bundledInter,
                      child: Text('Inter'),
                    ),
                    DropdownMenuItem(
                      value: ProjectFontIdentity.beVietnamPro,
                      child: Text('Be Vietnam Pro'),
                    ),
                  ],
                  onChanged: (value) {
                    if (value == null) return;
                    setDialogState(() => font = value);
                  },
                ),
                const SizedBox(height: OrSpacing.x2),
                DropdownButtonFormField<ProjectTextWeight>(
                  isExpanded: true,
                  key: const ValueKey('timeline-text-weight'),
                  initialValue: weight,
                  decoration: const InputDecoration(
                    labelText: 'Weight',
                    isDense: true,
                  ),
                  items: const [
                    DropdownMenuItem(
                      value: ProjectTextWeight.regular,
                      child: Text('Regular'),
                    ),
                    DropdownMenuItem(
                      value: ProjectTextWeight.medium,
                      child: Text('Medium'),
                    ),
                    DropdownMenuItem(
                      value: ProjectTextWeight.semibold,
                      child: Text('Semibold'),
                    ),
                    DropdownMenuItem(
                      value: ProjectTextWeight.bold,
                      child: Text('Bold'),
                    ),
                  ],
                  onChanged: (value) {
                    if (value == null) return;
                    setDialogState(() => weight = value);
                    updateValidity();
                  },
                ),
                const SizedBox(height: OrSpacing.x2),
                DropdownButtonFormField<ProjectTextAlignment>(
                  isExpanded: true,
                  key: const ValueKey('timeline-text-alignment'),
                  initialValue: alignment,
                  decoration: const InputDecoration(
                    labelText: 'Alignment',
                    isDense: true,
                  ),
                  items: const [
                    DropdownMenuItem(
                      value: ProjectTextAlignment.start,
                      child: Text('Left'),
                    ),
                    DropdownMenuItem(
                      value: ProjectTextAlignment.center,
                      child: Text('Center'),
                    ),
                    DropdownMenuItem(
                      value: ProjectTextAlignment.end,
                      child: Text('Right'),
                    ),
                  ],
                  onChanged: (value) {
                    if (value == null) return;
                    setDialogState(() => alignment = value);
                    updateValidity();
                  },
                ),
                const SizedBox(height: OrSpacing.x2),
                OrColorField(
                  label: 'Text colour',
                  color: textColor,
                  onChanged: (value) => setDialogState(() => textColor = value),
                ),
                DropdownButtonFormField<ProjectTextVerticalAnchor>(
                  isExpanded: true,
                  key: const ValueKey('timeline-text-anchor'),
                  initialValue: anchor,
                  decoration: const InputDecoration(
                    labelText: 'Position',
                    isDense: true,
                  ),
                  items: const [
                    DropdownMenuItem(
                      value: ProjectTextVerticalAnchor.top,
                      child: Text('Top'),
                    ),
                    DropdownMenuItem(
                      value: ProjectTextVerticalAnchor.center,
                      child: Text('Middle'),
                    ),
                    DropdownMenuItem(
                      value: ProjectTextVerticalAnchor.bottom,
                      child: Text('Bottom'),
                    ),
                  ],
                  onChanged: (value) {
                    if (value == null) return;
                    setDialogState(() => anchor = value);
                  },
                ),
                textStyleSlider(
                  keyName: 'timeline-text-offset-x',
                  label: 'Horizontal',
                  value: offsetX,
                  min: -100,
                  max: 100,
                  display: '${offsetX.round()}%',
                  onChanged: (value) => setDialogState(() => offsetX = value),
                ),
                textStyleSlider(
                  keyName: 'timeline-text-offset-y',
                  label: 'Vertical',
                  value: offsetY,
                  min: -100,
                  max: 100,
                  display: '${offsetY.round()}%',
                  onChanged: (value) => setDialogState(() => offsetY = value),
                ),
                textStyleSlider(
                  keyName: 'timeline-text-opacity',
                  label: 'Text opacity',
                  value: opacityPercent,
                  min: 0,
                  max: 100,
                  display: '${opacityPercent.round()}%',
                  onChanged: (value) =>
                      setDialogState(() => opacityPercent = value),
                ),
                textStyleSlider(
                  keyName: 'timeline-text-line-height',
                  label: 'Line height',
                  value: lineHeight,
                  min: 0.8,
                  max: 3,
                  divisions: 22,
                  display: '${lineHeight.toStringAsFixed(2)}×',
                  onChanged: (value) =>
                      setDialogState(() => lineHeight = value),
                ),
                textStyleSlider(
                  keyName: 'timeline-text-tracking',
                  label: 'Tracking',
                  value: trackingPoints,
                  min: -5,
                  max: 20,
                  divisions: 50,
                  display: trackingPoints.toStringAsFixed(1),
                  onChanged: (value) =>
                      setDialogState(() => trackingPoints = value),
                ),
                SwitchListTile(
                  key: const ValueKey('timeline-text-background'),
                  contentPadding: EdgeInsets.zero,
                  dense: true,
                  title: const Text('Background box'),
                  value: backgroundEnabled,
                  onChanged: (value) =>
                      setDialogState(() => backgroundEnabled = value),
                ),
                if (backgroundEnabled)
                  OrColorField(
                    label: 'Background colour',
                    color: ProjectTextColor(
                      red: backgroundRed,
                      green: backgroundGreen,
                      blue: backgroundBlue,
                      alpha: (backgroundPercent * 2.55).round(),
                    ),
                    onChanged: (value) => setDialogState(() {
                      backgroundRed = value.red;
                      backgroundGreen = value.green;
                      backgroundBlue = value.blue;
                      backgroundPercent = value.alpha / 2.55;
                    }),
                  ),
                if (backgroundEnabled)
                  textStyleSlider(
                    keyName: 'timeline-text-background-opacity',
                    label: 'Box opacity',
                    value: backgroundPercent,
                    min: 0,
                    max: 100,
                    display: '${backgroundPercent.round()}%',
                    onChanged: (value) =>
                        setDialogState(() => backgroundPercent = value),
                  ),
                if (backgroundEnabled)
                  textStyleSlider(
                    keyName: 'timeline-text-background-padding',
                    label: 'Box padding',
                    value: backgroundPadding.clamp(0.0, 200.0),
                    min: 0,
                    max: 200,
                    display: '${backgroundPadding.toStringAsFixed(1)} pt',
                    onChanged: (value) =>
                        setDialogState(() => backgroundPadding = value),
                  ),
                const SizedBox(height: OrSpacing.x1),
                const Text(
                  'New clips start at the preview playhead.',
                  style: TextStyle(
                    color: OrColors.textSecondary,
                    fontSize: OrType.tinySize,
                  ),
                ),
              ],
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(dialogContext).pop(),
              child: const Text('Cancel'),
            ),
            ValueListenableBuilder<bool>(
              valueListenable: canSave,
              builder: (context, valid, _) => FilledButton(
                key: const ValueKey('timeline-save-text'),
                onPressed: valid
                    ? () {
                        final parsedDuration = ProjectRationalTime.tryParse(
                          durationController.text,
                        );
                        final sizePoints = double.tryParse(
                          sizeController.text.trim(),
                        );
                        if (parsedDuration == null || sizePoints == null) {
                          return;
                        }
                        final content = ProjectTimelineTextContent(
                          kind: contentKind,
                          text: textController.text,
                          formatting: ProjectTextFormatting(
                            font: font,
                            sizeMilliPoints: (sizePoints * 1000).round(),
                            weight: weight,
                            alignment: alignment,
                            color: textColor,
                            anchor: anchor,
                            offsetXBasisPoints: offsetX.round(),
                            offsetYBasisPoints: offsetY.round(),
                            opacityBasisPoints: opacityPercent.round() * 100,
                            lineHeightPermille: (lineHeight * 1000).round(),
                            letterSpacingMilliPoints: (trackingPoints * 1000)
                                .round(),
                            background: backgroundEnabled
                                ? ProjectTextBackground(
                                    color: ProjectTextColor(
                                      red: backgroundRed,
                                      green: backgroundGreen,
                                      blue: backgroundBlue,
                                      alpha: (backgroundPercent * 2.55).round(),
                                    ),
                                    paddingMilliPoints:
                                        (backgroundPadding * 1000).round(),
                                  )
                                : null,
                          ),
                        );
                        Navigator.of(dialogContext).pop(
                          TimelineTextClipEdit(
                            content: content,
                            duration: parsedDuration,
                          ),
                        );
                      }
                    : null,
                child: Text(text.isEmpty ? 'Add' : 'Save'),
              ),
            ),
          ],
        ),
      ),
    );
  } finally {
    await Future<void>.delayed(const Duration(milliseconds: 250));
    textController.removeListener(updateValidity);
    durationController.removeListener(updateValidity);
    sizeController.removeListener(updateValidity);
    textController.dispose();
    durationController.dispose();
    sizeController.dispose();
    canSave.dispose();
  }
}

Future<void> showTrimTimelineClipDialog({
  required BuildContext context,
  required ProjectReadModel? project,
  required ProjectTimelineClip clip,
  required Future<void> Function(
    ProjectReadModel,
    ProjectTimelineClip,
    ProjectTimelineTrimEdge,
    ProjectRationalTime,
    bool,
  )?
  onTrim,
}) async {
  if (project == null || onTrim == null) return;
  var selectedEdge = ProjectTimelineTrimEdge.start;
  // Presentation-local: the ripple choice travels with the command and is never
  // written into the project. It only means anything for an end edge, because a
  // ripple-in has two defensible meanings and the command refuses it.
  var ripple = false;
  var userEditedTimelineEdge = false;
  final timelineEdgeController = TextEditingController(
    text: clip.timelineStart.canonical,
  );
  bool edgeIsValid() {
    final target = ProjectRationalTime.tryParse(timelineEdgeController.text);
    if (target == null || target.numerator < BigInt.zero) return false;
    return selectedEdge == ProjectTimelineTrimEdge.start
        ? compareProjectRational(target, clip.timelineEnd) < 0
        : compareProjectRational(target, clip.timelineStart) > 0;
  }

  final canTrim = ValueNotifier(edgeIsValid());
  void updateTrimValidity() => canTrim.value = edgeIsValid();

  timelineEdgeController.addListener(updateTrimValidity);
  try {
    await showDialog<void>(
      context: context,
      builder: (dialogContext) => StatefulBuilder(
        builder: (dialogContext, setDialogState) => AlertDialog(
          scrollable: true,
          title: const Text('Trim Clip'),
          content: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text(
                'Current timing: ${clip.timelineStart.canonical} – ${clip.timelineEnd.canonical}',
                style: const TextStyle(color: OrColors.textSecondary),
              ),
              const SizedBox(height: OrSpacing.x2),
              DropdownButtonFormField<ProjectTimelineTrimEdge>(
                isExpanded: true,
                key: const ValueKey('timeline-trim-edge'),
                initialValue: selectedEdge,
                decoration: const InputDecoration(labelText: 'Edge'),
                items: const [
                  DropdownMenuItem(
                    value: ProjectTimelineTrimEdge.start,
                    child: Text('Start'),
                  ),
                  DropdownMenuItem(
                    value: ProjectTimelineTrimEdge.end,
                    child: Text('End'),
                  ),
                ],
                onChanged: (value) {
                  if (value == null) return;
                  setDialogState(() {
                    selectedEdge = value;
                    if (!userEditedTimelineEdge) {
                      timelineEdgeController.text =
                          value == ProjectTimelineTrimEdge.start
                          ? clip.timelineStart.canonical
                          : clip.timelineEnd.canonical;
                    }
                  });
                },
              ),
              CheckboxListTile(
                key: const ValueKey('timeline-trim-ripple'),
                value: ripple && selectedEdge == ProjectTimelineTrimEdge.end,
                onChanged: selectedEdge == ProjectTimelineTrimEdge.end
                    ? (value) => setDialogState(() => ripple = value ?? false)
                    : null,
                contentPadding: EdgeInsets.zero,
                dense: true,
                title: const Text('Ripple later clips'),
                subtitle: Text(
                  selectedEdge == ProjectTimelineTrimEdge.end
                      ? 'Move every later clip on this track by the same amount.'
                      : 'Only an end trim can ripple.',
                ),
              ),
              ExactRationalField(
                fieldKey: const ValueKey('timeline-trim-time'),
                label: 'Timeline edge',
                controller: timelineEdgeController,
                onChanged: () {
                  userEditedTimelineEdge = true;
                  setDialogState(() {});
                },
              ),
            ],
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(dialogContext).pop(),
              child: const Text('Cancel'),
            ),
            ValueListenableBuilder<bool>(
              valueListenable: canTrim,
              builder: (context, valid, child) => FilledButton(
                key: const ValueKey('timeline-confirm-trim'),
                onPressed: valid
                    ? () {
                        final target = ProjectRationalTime.tryParse(
                          timelineEdgeController.text,
                        );
                        if (target == null || !edgeIsValid()) return;
                        Navigator.of(dialogContext).pop();
                        unawaited(
                          onTrim(
                            project,
                            clip,
                            selectedEdge,
                            target,
                            ripple &&
                                selectedEdge == ProjectTimelineTrimEdge.end,
                          ),
                        );
                      }
                    : null,
                child: const Text('Trim'),
              ),
            ),
          ],
        ),
      ),
    );
  } finally {
    await Future<void>.delayed(const Duration(milliseconds: 250));
    timelineEdgeController.removeListener(updateTrimValidity);
    timelineEdgeController.dispose();
    canTrim.dispose();
  }
}

/// A signed delta in timeline units, which is all a roll and a slide ask for.
Future<void> showBoundaryMoveDialog({
  required BuildContext context,
  required ProjectReadModel? project,
  required ProjectTimelineClip clip,
  required String title,
  required String helper,
  required Key confirmKey,
  required Key fieldKey,
  required Future<void> Function(
    ProjectReadModel,
    ProjectTimelineClip,
    ProjectRationalTime,
  )?
  onConfirm,
}) async {
  if (project == null || onConfirm == null) return;
  final deltaController = TextEditingController(text: '1/4');
  bool deltaIsValid() {
    final delta = ProjectRationalTime.tryParse(deltaController.text);
    return delta != null && delta.numerator != BigInt.zero;
  }

  final canConfirm = ValueNotifier(deltaIsValid());
  void updateValidity() => canConfirm.value = deltaIsValid();
  deltaController.addListener(updateValidity);
  try {
    await showDialog<void>(
      context: context,
      builder: (dialogContext) => StatefulBuilder(
        builder: (dialogContext, setDialogState) => AlertDialog(
          scrollable: true,
          title: Text(title),
          content: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text(helper),
              ExactRationalField(
                fieldKey: fieldKey,
                label: 'Delta',
                controller: deltaController,
                onChanged: () => setDialogState(() {}),
              ),
            ],
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(dialogContext).pop(),
              child: const Text('Cancel'),
            ),
            ValueListenableBuilder<bool>(
              valueListenable: canConfirm,
              builder: (context, valid, child) => FilledButton(
                key: confirmKey,
                onPressed: valid
                    ? () {
                        final delta = ProjectRationalTime.tryParse(
                          deltaController.text,
                        );
                        if (delta == null) return;
                        Navigator.of(dialogContext).pop();
                        unawaited(onConfirm(project, clip, delta));
                      }
                    : null,
                child: const Text('Apply'),
              ),
            ),
          ],
        ),
      ),
    );
  } finally {
    await Future<void>.delayed(const Duration(milliseconds: 250));
    deltaController.removeListener(updateValidity);
    deltaController.dispose();
    canConfirm.dispose();
  }
}

Future<void> showSlipTimelineClipDialog({
  required BuildContext context,
  required ProjectReadModel? project,
  required ProjectTimelineClip clip,
  required Future<void> Function(
    ProjectReadModel,
    ProjectTimelineClip,
    ProjectRationalTime,
  )?
  onSlip,
}) async {
  if (project == null || onSlip == null) return;
  final deltaController = TextEditingController(text: '1/4');
  bool deltaIsValid() {
    final delta = ProjectRationalTime.tryParse(deltaController.text);
    return delta != null && delta.numerator != BigInt.zero;
  }

  final canSlip = ValueNotifier(deltaIsValid());
  void updateValidity() => canSlip.value = deltaIsValid();
  deltaController.addListener(updateValidity);
  try {
    await showDialog<void>(
      context: context,
      builder: (dialogContext) => StatefulBuilder(
        builder: (dialogContext, setDialogState) => AlertDialog(
          scrollable: true,
          title: const Text('Slip Clip'),
          content: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              const Text(
                'Move which part of the source this clip shows. The clip stays '
                'where it is, so no cut moves.',
              ),
              ExactRationalField(
                fieldKey: const ValueKey('timeline-slip-delta'),
                label: 'Source delta',
                controller: deltaController,
                onChanged: () => setDialogState(() {}),
              ),
            ],
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(dialogContext).pop(),
              child: const Text('Cancel'),
            ),
            ValueListenableBuilder<bool>(
              valueListenable: canSlip,
              builder: (context, valid, child) => FilledButton(
                key: const ValueKey('timeline-confirm-slip'),
                onPressed: valid
                    ? () {
                        final delta = ProjectRationalTime.tryParse(
                          deltaController.text,
                        );
                        if (delta == null) return;
                        Navigator.of(dialogContext).pop();
                        unawaited(onSlip(project, clip, delta));
                      }
                    : null,
                child: const Text('Slip'),
              ),
            ),
          ],
        ),
      ),
    );
  } finally {
    await Future<void>.delayed(const Duration(milliseconds: 250));
    deltaController.removeListener(updateValidity);
    deltaController.dispose();
    canSlip.dispose();
  }
}

Future<void> showSplitTimelineClipDialog({
  required BuildContext context,
  required ProjectReadModel? project,
  required ProjectTimelineClip clip,
  required Future<void> Function(
    ProjectReadModel,
    ProjectTimelineClip,
    ProjectRationalTime,
  )?
  onSplit,
}) async {
  if (project == null || onSplit == null) return;
  final splitAtController = TextEditingController();
  bool splitIsValid() {
    final splitAt = ProjectRationalTime.tryParse(splitAtController.text);
    return splitAt != null &&
        splitAt.numerator >= BigInt.zero &&
        compareProjectRational(splitAt, clip.timelineStart) > 0 &&
        compareProjectRational(splitAt, clip.timelineEnd) < 0;
  }

  final canSplit = ValueNotifier(splitIsValid());
  void updateSplitValidity() => canSplit.value = splitIsValid();

  splitAtController.addListener(updateSplitValidity);
  try {
    await showDialog<void>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        scrollable: true,
        title: const Text('Split Clip'),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(
              'Current timing: ${clip.timelineStart.canonical} – ${clip.timelineEnd.canonical}',
              style: const TextStyle(color: OrColors.textSecondary),
            ),
            ExactRationalField(
              fieldKey: const ValueKey('timeline-split-time'),
              label: 'Split at:',
              controller: splitAtController,
              onChanged: () {},
            ),
          ],
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(dialogContext).pop(),
            child: const Text('Cancel'),
          ),
          ValueListenableBuilder<bool>(
            valueListenable: canSplit,
            builder: (context, valid, child) => FilledButton(
              key: const ValueKey('timeline-confirm-split'),
              onPressed: valid
                  ? () {
                      final splitAt = ProjectRationalTime.tryParse(
                        splitAtController.text,
                      );
                      if (splitAt == null || !splitIsValid()) return;
                      Navigator.of(dialogContext).pop();
                      unawaited(onSplit(project, clip, splitAt));
                    }
                  : null,
              child: const Text('Split'),
            ),
          ),
        ],
      ),
    );
  } finally {
    await Future<void>.delayed(const Duration(milliseconds: 250));
    splitAtController.removeListener(updateSplitValidity);
    splitAtController.dispose();
    canSplit.dispose();
  }
}

Future<void> showMoveTimelineClipDialog({
  required BuildContext context,
  required ProjectReadModel project,
  required List<ProjectTimelineTrack> tracks,
  required ProjectTimelineTrack sourceTrack,
  required ProjectTimelineClip clip,
  required Future<void> Function(
    ProjectReadModel,
    ProjectTimelineClip,
    String,
    ProjectRationalTime,
  )
  onMove,
}) async {
  final targets = tracks
      .where(
        (candidate) =>
            candidate.kind == sourceTrack.kind && !candidate.state.locked,
      )
      .toList(growable: false);
  if (targets.isEmpty) return;
  final labels = timelineTrackLabels(tracks);
  var selectedTrackId = sourceTrack.trackId;
  final timeController = TextEditingController(
    text: clip.timelineStart.canonical,
  );
  bool timeIsValid() {
    final start = ProjectRationalTime.tryParse(timeController.text);
    return start != null && start.numerator >= BigInt.zero;
  }

  final canMove = ValueNotifier(timeIsValid());
  void updateMoveValidity() => canMove.value = timeIsValid();

  timeController.addListener(updateMoveValidity);
  try {
    await showDialog<void>(
      context: context,
      builder: (dialogContext) => StatefulBuilder(
        builder: (dialogContext, setDialogState) {
          return AlertDialog(
            scrollable: true,
            title: const Text('Move Clip'),
            content: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                DropdownButtonFormField<String>(
                  isExpanded: true,
                  key: const ValueKey('timeline-move-track'),
                  initialValue: selectedTrackId,
                  decoration: const InputDecoration(labelText: 'Target Track'),
                  items: [
                    for (final track in targets)
                      DropdownMenuItem(
                        value: track.trackId,
                        child: Text(labels[track.trackId]!),
                      ),
                  ],
                  onChanged: (value) => setDialogState(() {
                    selectedTrackId = value ?? selectedTrackId;
                  }),
                ),
                ExactRationalField(
                  fieldKey: const ValueKey('timeline-move-start'),
                  label: 'Timeline Start',
                  controller: timeController,
                  onChanged: () => setDialogState(() {}),
                ),
              ],
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.of(dialogContext).pop(),
                child: const Text('Cancel'),
              ),
              ValueListenableBuilder<bool>(
                valueListenable: canMove,
                builder: (context, valid, child) {
                  return FilledButton(
                    key: const ValueKey('timeline-confirm-move'),
                    onPressed: valid
                        ? () {
                            final submittedStart = ProjectRationalTime.tryParse(
                              timeController.text,
                            );
                            if (submittedStart == null ||
                                submittedStart.numerator < BigInt.zero) {
                              return;
                            }
                            Navigator.of(dialogContext).pop();
                            unawaited(
                              onMove(
                                project,
                                clip,
                                selectedTrackId,
                                submittedStart,
                              ),
                            );
                          }
                        : null,
                    child: const Text('Move'),
                  );
                },
              ),
            ],
          );
        },
      ),
    );
  } finally {
    await Future<void>.delayed(const Duration(milliseconds: 250));
    timeController.removeListener(updateMoveValidity);
    timeController.dispose();
    canMove.dispose();
  }
}

Future<void> confirmDeleteTimelineClip({
  required BuildContext context,
  required ProjectReadModel project,
  required ProjectTimelineClip clip,
  required Future<void> Function(ProjectReadModel, ProjectTimelineClip)
  onDelete,
}) async {
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (dialogContext) => AlertDialog(
      title: const Text('Delete clip?'),
      content: const Text(
        'Later clips and other tracks stay in place. The media remains in the project.',
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(dialogContext).pop(false),
          child: const Text('Cancel'),
        ),
        FilledButton(
          key: ValueKey('timeline-confirm-delete-${clip.clipId}'),
          onPressed: () => Navigator.of(dialogContext).pop(true),
          child: const Text('Delete'),
        ),
      ],
    ),
  );
  if (confirmed == true) await onDelete(project, clip);
}

/// Explains what reversing a clip does to its sound, then applies it.
///
/// Only called when the clip's media actually carries audio. Reversing is a
/// picture-only operation: the mixer walks a decoded window forward, so a
/// soundtrack under a backwards picture would contradict the timeline, and the
/// clip plays silent instead. The clip keeps its content and its audio settings,
/// so playing forwards again restores the sound — which is why the dialog says
/// "mutes" rather than "removes", and why cancelling writes nothing at all.
Future<void> confirmReverseTimelineClip({
  required BuildContext context,
  required ProjectTimelineClip clip,
  required Future<void> Function() onReverse,
}) async {
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (dialogContext) => AlertDialog(
      key: const ValueKey('timeline-confirm-reverse'),
      title: const Text('Play this clip backwards?'),
      content: const Text(
        'Its sound is muted while it plays backwards, because reversed audio is '
        'not mixed. Nothing is deleted: the clip keeps its audio and playing it '
        'forwards again restores the sound.',
      ),
      actions: [
        TextButton(
          key: const ValueKey('timeline-confirm-reverse-cancel'),
          onPressed: () => Navigator.of(dialogContext).pop(false),
          child: const Text('Cancel'),
        ),
        FilledButton(
          key: const ValueKey('timeline-confirm-reverse-apply'),
          onPressed: () => Navigator.of(dialogContext).pop(true),
          child: const Text('Play backwards'),
        ),
      ],
    ),
  );
  if (confirmed == true) await onReverse();
}

Future<void> confirmRippleDeleteTimelineClip({
  required BuildContext context,
  required ProjectReadModel? project,
  required ProjectTimelineClip clip,
  required Future<void> Function(ProjectReadModel, ProjectTimelineClip)?
  onRippleDelete,
}) async {
  if (project == null || onRippleDelete == null) return;
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (dialogContext) => AlertDialog(
      title: const Text('Ripple delete clip?'),
      content: const Text(
        'Delete this clip and shift later clips on this track left by its duration? Other tracks will not move.',
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(dialogContext).pop(false),
          child: const Text('Cancel'),
        ),
        FilledButton(
          key: ValueKey('timeline-confirm-ripple-delete-${clip.clipId}'),
          onPressed: () => Navigator.of(dialogContext).pop(true),
          child: const Text('Ripple Delete'),
        ),
      ],
    ),
  );
  if (confirmed == true) await onRippleDelete(project, clip);
}

/// The mixer for one track: its fader and its place in the stereo field.
///
/// A track is a channel, so these are the two numbers a person changes while
/// listening rather than per clip. The dialog shows the resulting level in words
/// as well as millidecibels, because −6 020 is not a number anyone reads.
/// The effect stack a track applies to everything it draws.
///
/// The catalogue is the same one clips use, because an effect is an effect: a
/// separate track list would let the two drift until a name meant different
/// parameters in the two places. Applying from here writes the track's whole
/// stack, which is what the command expects when it is told the stack changed.
Future<void> showTrackEffectsDialog({
  required BuildContext context,
  required ProjectReadModel? project,
  required ProjectTimelineTrack track,
  required String label,
  required Future<void> Function(
    ProjectReadModel,
    ProjectTimelineTrack,
    ProjectTimelineTrackState,
  )?
  onSetState,
  Future<List<rust.EffectCatalogEntryView>> Function({
    required String query,
    String? category,
  })?
  loadEntries,
  Future<rust.EffectPreviewView> Function({
    required String id,
    required int width,
    required int height,
  })?
  loadSwatch,
}) async {
  if (project == null || onSetState == null) return;
  var state = track.state;
  // Why the last pick changed nothing, in the person's words. A catalogue read
  // that fails, or answers with an id the catalogue does not carry, must say so:
  // a dialog that silently applies a DIFFERENT effect is a picture nobody asked
  // for and no message to explain it.
  String? notice;
  final invalidFields = <String>{};

  String summaryOf(List<ProjectTrackEffect> effects) {
    if (effects.isEmpty) return 'No effects on this track';
    final names = effects
        .map(
          (effect) => effect.bypassed
              ? '${trackEffectLabel(effect.id)} (off)'
              : trackEffectLabel(effect.id),
        )
        .join(', ');
    return names;
  }

  await showDialog<void>(
    context: context,
    builder: (dialogContext) => StatefulBuilder(
      builder: (context, setState) => AlertDialog(
        key: const ValueKey('timeline-track-effects'),
        title: Text('Effects on $label'),
        // Scrollable rather than merely tall: the dialog grows a line when a
        // pick has to explain itself, and a fixed column would then overflow
        // the window it is drawn in instead of letting a person scroll.
        content: SizedBox(
          width: 460,
          child: SingleChildScrollView(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Text(
                  summaryOf(state.effects),
                  key: const ValueKey('timeline-track-effects-summary'),
                  style: TextStyle(
                    color: OrColors.textMuted,
                    fontSize: OrType.metadataSize,
                  ),
                ),
                if (notice != null)
                  Padding(
                    padding: const EdgeInsets.only(top: OrSpacing.x1),
                    child: Text(
                      notice!,
                      key: const ValueKey('timeline-track-effects-notice'),
                      style: TextStyle(
                        color: OrColors.warning,
                        fontSize: OrType.metadataSize,
                      ),
                    ),
                  ),
                const SizedBox(height: OrSpacing.x2),
                for (final (index, effect) in state.effects.indexed)
                  Padding(
                    key: ValueKey('timeline-track-effect-${effect.id}'),
                    padding: const EdgeInsets.only(bottom: OrSpacing.x2),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        Row(
                          children: [
                            Expanded(
                              child: Text(
                                trackEffectLabel(effect.id),
                                style: const TextStyle(
                                  color: OrColors.text,
                                  fontSize: OrType.metadataSize,
                                  fontWeight: FontWeight.w600,
                                ),
                              ),
                            ),
                            IconButton(
                              key: ValueKey(
                                'timeline-track-effect-up-${effect.id}',
                              ),
                              tooltip: 'Move earlier',
                              visualDensity: VisualDensity.compact,
                              onPressed: index == 0
                                  ? null
                                  : () => setState(() {
                                      final next = [...state.effects];
                                      final moved = next.removeAt(index);
                                      next.insert(index - 1, moved);
                                      invalidFields.clear();
                                      state = state.copyWith(effects: next);
                                    }),
                              icon: const Icon(Icons.arrow_upward, size: 15),
                            ),
                            IconButton(
                              key: ValueKey(
                                'timeline-track-effect-down-${effect.id}',
                              ),
                              tooltip: 'Move later',
                              visualDensity: VisualDensity.compact,
                              onPressed: index == state.effects.length - 1
                                  ? null
                                  : () => setState(() {
                                      final next = [...state.effects];
                                      final moved = next.removeAt(index);
                                      next.insert(index + 1, moved);
                                      invalidFields.clear();
                                      state = state.copyWith(effects: next);
                                    }),
                              icon: const Icon(Icons.arrow_downward, size: 15),
                            ),
                            // A bypass keeps the entry and its value but stops it
                            // drawing, which is the difference between "not wanted" and
                            // "not wanting it yet".
                            TextButton(
                              key: ValueKey(
                                'timeline-track-effect-bypass-${effect.id}',
                              ),
                              onPressed: () => setState(() {
                                final next = [...state.effects];
                                next[index] = state.effects[index].copyWith(
                                  bypassed: !state.effects[index].bypassed,
                                );
                                state = state.copyWith(effects: next);
                              }),
                              child: Text(
                                effect.bypassed ? 'Turn on' : 'Turn off',
                              ),
                            ),
                            IconButton(
                              key: ValueKey(
                                'timeline-track-effect-remove-${effect.id}',
                              ),
                              tooltip: 'Remove ${trackEffectLabel(effect.id)}',
                              onPressed: () => setState(() {
                                final next = [...state.effects]
                                  ..removeAt(index);
                                invalidFields.clear();
                                state = state.copyWith(effects: next);
                              }),
                              icon: const Icon(Icons.close, size: 16),
                            ),
                          ],
                        ),
                        if (trackEffectFields(effect.id) == null)
                          Text(
                            'This effect keeps its stored values; this build '
                            'has no parameter editor for it.',
                            style: TextStyle(
                              color: OrColors.textMuted,
                              fontSize: OrType.tinySize,
                            ),
                          )
                        else
                          Wrap(
                            spacing: OrSpacing.x2,
                            runSpacing: OrSpacing.x1,
                            children: [
                              for (final spec in trackEffectFields(effect.id)!)
                                SizedBox(
                                  width: 190,
                                  child: TextFormField(
                                    key: ValueKey(
                                      'timeline-track-effect-${effect.id}-${spec.storageName}-$index',
                                    ),
                                    initialValue: trackEffectFieldText(
                                      spec,
                                      switch (spec.slot) {
                                        'amount' => effect.amountMilli,
                                        'radius' => effect.radiusMilli,
                                        'levels' => effect.levels,
                                        _ => null,
                                      }?.toString(),
                                    ),
                                    decoration: InputDecoration(
                                      labelText: spec.label,
                                      isDense: true,
                                    ),
                                    style: const TextStyle(
                                      fontSize: OrType.tinySize,
                                    ),
                                    onChanged: (text) {
                                      final parsed = parseTrackEffectField(
                                        spec,
                                        text,
                                      );
                                      final fieldKey =
                                          '$index:${effect.id}:${spec.storageName}';
                                      if (parsed == null) {
                                        setState(() {
                                          invalidFields.add(fieldKey);
                                          notice =
                                              '${spec.label} must be between '
                                              '${spec.min.toStringAsFixed(0)} and '
                                              '${spec.max.toStringAsFixed(0)}.';
                                        });
                                        return;
                                      }
                                      setState(() {
                                        invalidFields.remove(fieldKey);
                                        notice = null;
                                        final next = [...state.effects];
                                        final current = next[index];
                                        next[index] = switch (spec.slot) {
                                          'amount' => current.copyWith(
                                            amountMilli: parsed,
                                          ),
                                          'radius' => current.copyWith(
                                            radiusMilli: parsed,
                                          ),
                                          'levels' => current.copyWith(
                                            levels: parsed,
                                          ),
                                          _ => current,
                                        };
                                        state = state.copyWith(effects: next);
                                      });
                                    },
                                  ),
                                ),
                            ],
                          ),
                      ],
                    ),
                  ),
                if (state.effects.isEmpty)
                  Text(
                    'Pick one below and it applies to every clip on this track, '
                    'including clips added later.',
                    key: const ValueKey('timeline-track-effects-empty'),
                    style: TextStyle(color: OrColors.textMuted),
                  ),
                const SizedBox(height: OrSpacing.x2),
                ConstrainedBox(
                  constraints: const BoxConstraints(maxHeight: 260),
                  child: EffectBrowserPanel(
                    scrollable: true,
                    loadEntries: loadEntries,
                    loadSwatch: loadSwatch,
                    onApply: (id) async {
                      // The catalogue carries each effect's own default, so a pick
                      // applies something visible rather than the identity. The
                      // entry is FOUND, never substituted: applying the first row
                      // because the named one is absent would draw an effect the
                      // person did not choose, and the track would look graded.
                      final List<rust.EffectCatalogEntryView> entries;
                      try {
                        entries = await (loadEntries ?? rust.listEffects)(
                          query: '',
                          category: null,
                        );
                      } catch (error) {
                        setState(
                          () => notice =
                              'The effect library could not be read, so nothing '
                              'was added: $error',
                        );
                        return;
                      }
                      rust.EffectCatalogEntryView? entry;
                      for (final candidate in entries) {
                        if (candidate.id == id) {
                          entry = candidate;
                          break;
                        }
                      }
                      if (entry == null) {
                        setState(
                          () => notice =
                              'The library no longer carries "$id", so '
                              'nothing was added. Refresh the list and pick again.',
                        );
                        return;
                      }
                      final next = [
                        ...state.effects.where((effect) => effect.id != id),
                        ProjectTrackEffect(
                          id: id,
                          amountMilli: entry.amountMilli,
                          radiusMilli: entry.radiusMilli,
                          levels: entry.levels,
                        ),
                      ];
                      setState(() {
                        state = state.copyWith(effects: next);
                        invalidFields.clear();
                        notice = null;
                      });
                    },
                    onApplyTransition: (_) async {},
                  ),
                ),
              ],
            ),
          ),
        ),
        actions: [
          TextButton(
            key: const ValueKey('timeline-track-effects-clear'),
            onPressed: state.effects.isEmpty
                ? null
                : () =>
                      setState(() => state = state.copyWith(effects: const [])),
            child: const Text('Clear all'),
          ),
          TextButton(
            key: const ValueKey('timeline-track-effects-cancel'),
            onPressed: () => Navigator.of(dialogContext).pop(),
            child: const Text('Cancel'),
          ),
          FilledButton(
            key: const ValueKey('timeline-track-effects-apply'),
            onPressed: invalidFields.isNotEmpty
                ? null
                : () async {
                    Navigator.of(dialogContext).pop();
                    await onSetState(project, track, state);
                  },
            child: const Text('Apply'),
          ),
        ],
      ),
    ),
  );
}

Future<void> showTrackMixDialog({
  required BuildContext context,
  required ProjectReadModel? project,
  required ProjectTimelineTrack track,
  required String label,
  List<ProjectAudioBus> buses = const [],
  Future<ProjectAudioBus?> Function(ProjectReadModel, String)? onCreateBus,
  Future<void> Function(ProjectReadModel, String, int, int)? onSetBusRoom,
  Future<void> Function(ProjectReadModel, String, int, int)? onSetBusLevel,
  Future<void> Function(ProjectReadModel, String, bool, bool)? onSetBusState,
  required Future<void> Function(
    ProjectReadModel,
    ProjectTimelineTrack,
    ProjectTimelineTrackState,
  )?
  onSetState,
}) async {
  if (project == null || onSetState == null) return;
  var state = track.state;
  // A LOCAL copy, because `buses` is what the project held when the dialog opened:
  // a group made here is not in it, and looking the new id up in the old list is
  // how the chip ends up saying "a group this project no longer lists" about a
  // group the person just made.
  final known = [...buses];
  // The selected group's room, as the SLIDERS hold it. Seeded from the group itself
  // rather than from a default, so opening the panel and pressing Apply cannot quietly
  // replace a room somebody set on the command line.
  var roomDecay = 900;
  var roomMix = 2500;
  var busGain = 0;
  var busPan = 0;

  /// The group the picker shows, refreshed in place after a write.
  ///
  /// `known` is the list the dialog opened with, so a chip that only READ from it
  /// would report the state the group had before the press: a control that looks
  /// like it did nothing. The dialog keeps its own copy of the two flags instead,
  /// so the switch moves with the finger rather than with the next reopen.
  ProjectAudioBus? selectedBus(String? busId) =>
      known.where((bus) => bus.id == busId).firstOrNull;

  void setGroupFlags(String busId, bool muted, bool solo) {
    final index = known.indexWhere((bus) => bus.id == busId);
    if (index < 0) return;
    known[index] = known[index].withMuteAndSolo(muted: muted, solo: solo);
  }

  void seedRoom(String? busId) {
    final selected = known.where((bus) => bus.id == busId).firstOrNull;
    if (selected == null) return;
    busGain = selected.gainMillidecibels;
    busPan = selected.panBasisPoints;
    if (!selected.hasRoom) return;
    roomDecay = selected.roomDecayMilliseconds;
    roomMix = selected.roomMixHundredths;
  }

  void setLevel(String busId, int gain, int pan) {
    final index = known.indexWhere((bus) => bus.id == busId);
    if (index < 0) return;
    known[index] = known[index].withLevel(
      gainMillidecibels: gain,
      panBasisPoints: pan,
    );
  }

  // Seeded on OPEN as well as on every chip press: a track that already feeds a group
  // is the common case, and a panel that only seeded on a press would open at the
  // defaults and quietly replace the room the moment somebody pressed Set.
  seedRoom(state.bus);
  String gainWords(int millidecibels) {
    if (millidecibels == 0) return 'Unity';
    final decibels = (millidecibels / 1000).toStringAsFixed(1);
    return millidecibels > 0 ? '+$decibels dB' : '$decibels dB';
  }

  String panWords(int basisPoints) {
    if (basisPoints == 0) return 'Centre';
    final percent = (basisPoints / 100).abs().toStringAsFixed(0);
    return basisPoints < 0 ? '$percent% left' : '$percent% right';
  }

  String busWords(String? id, List<ProjectAudioBus> buses) {
    if (id == null) return 'Master';
    for (final bus in buses) {
      if (bus.id == id) return bus.label;
    }
    // A track can name a bus this project no longer lists — a half-merged file,
    // or another surface deleting one. Saying so beats showing nothing, which
    // would read as "master" and mislead.
    return 'a group this project no longer lists';
  }

  await showDialog<void>(
    context: context,
    builder: (dialogContext) => StatefulBuilder(
      builder: (dialogContext, setDialogState) {
        return AlertDialog(
          key: const ValueKey('timeline-track-mix'),
          title: Text('Mix $label'),
          // Scrollable because this dialog now carries gain, mute, pan AND the
          // group picker: on a short window the column overflowed by 60 px. A
          // dialog is not a screen, so the answer is a scroll rather than a
          // smaller control — shrinking the picker would put the thing that stops
          // two voices sharing one room out of sight.
          content: SingleChildScrollView(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                const Text(
                  'The fader applies to everything this track carries, after each '
                  'clip\'s own gain and fades.',
                ),
                const SizedBox(height: OrSpacing.x3),
                Text(
                  'Level: ${gainWords(state.gainMillidecibels)}',
                  key: const ValueKey('timeline-track-mix-gain-label'),
                  style: const TextStyle(fontWeight: FontWeight.w600),
                ),
                // A slider cannot be set to an exact level, and a fader is
                // exactly the control where a person wants "−6 dB" rather than
                // "about there". These are the two levels an edit reaches for.
                Wrap(
                  spacing: OrSpacing.x1,
                  children: [
                    for (final (label, millidecibels) in const [
                      ('−6 dB', -6_020),
                      ('−12 dB', -12_040),
                      ('Unity', 0),
                    ])
                      ActionChip(
                        key: ValueKey('timeline-track-mix-gain-$label'),
                        label: Text(
                          label,
                          style: const TextStyle(
                            color: OrColors.textSecondary,
                            fontSize: OrType.tinySize,
                          ),
                        ),
                        visualDensity: VisualDensity.compact,
                        materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
                        backgroundColor: OrColors.backgroundRaised,
                        side: const BorderSide(color: OrColors.border),
                        onPressed: () => setDialogState(
                          () => state = state.copyWith(
                            gainMillidecibels: millidecibels,
                          ),
                        ),
                      ),
                  ],
                ),
                Slider(
                  key: const ValueKey('timeline-track-mix-gain'),
                  value: state.gainMillidecibels.toDouble(),
                  min: -24_000,
                  max: 12_000,
                  divisions: 360,
                  label: gainWords(state.gainMillidecibels),
                  onChanged: (value) => setDialogState(
                    () => state = state.copyWith(
                      gainMillidecibels: value.round(),
                    ),
                  ),
                ),
                const SizedBox(height: OrSpacing.x2),
                // A fader is not a mute. A video track's soundtrack has no other
                // control that can silence it, so without this a person could only
                // reach -96 dB by dragging, and could not tell a muted track from a
                // quiet one.
                Text(
                  state.muted ? 'Sound: muted' : 'Sound: on',
                  key: const ValueKey('timeline-track-mix-mute-label'),
                  style: const TextStyle(fontWeight: FontWeight.w600),
                ),
                Wrap(
                  spacing: OrSpacing.x1,
                  children: [
                    for (final (text, muted) in const [
                      ('Sound on', false),
                      ('Muted', true),
                    ])
                      ActionChip(
                        key: ValueKey('timeline-track-mix-mute-$text'),
                        label: Text(
                          text,
                          style: const TextStyle(
                            color: OrColors.textSecondary,
                            fontSize: OrType.tinySize,
                          ),
                        ),
                        visualDensity: VisualDensity.compact,
                        materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
                        backgroundColor: OrColors.backgroundRaised,
                        side: const BorderSide(color: OrColors.border),
                        onPressed: () => setDialogState(
                          () => state = state.copyWith(muted: muted),
                        ),
                      ),
                  ],
                ),
                const SizedBox(height: OrSpacing.x2),
                Text(
                  'Pan: ${panWords(state.panBasisPoints)}',
                  key: const ValueKey('timeline-track-mix-pan-label'),
                  style: const TextStyle(fontWeight: FontWeight.w600),
                ),
                Wrap(
                  spacing: OrSpacing.x1,
                  children: [
                    for (final (label, basisPoints) in const [
                      ('Left', -10_000),
                      ('Centre', 0),
                      ('Right', 10_000),
                    ])
                      ActionChip(
                        key: ValueKey('timeline-track-mix-pan-$label'),
                        label: Text(
                          label,
                          style: const TextStyle(
                            color: OrColors.textSecondary,
                            fontSize: OrType.tinySize,
                          ),
                        ),
                        visualDensity: VisualDensity.compact,
                        materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
                        backgroundColor: OrColors.backgroundRaised,
                        side: const BorderSide(color: OrColors.border),
                        onPressed: () => setDialogState(
                          () => state = state.copyWith(
                            panBasisPoints: basisPoints,
                          ),
                        ),
                      ),
                  ],
                ),
                Slider(
                  key: const ValueKey('timeline-track-mix-pan'),
                  value: state.panBasisPoints.toDouble(),
                  min: -10_000,
                  max: 10_000,
                  divisions: 200,
                  label: panWords(state.panBasisPoints),
                  onChanged: (value) => setDialogState(
                    () => state = state.copyWith(panBasisPoints: value.round()),
                  ),
                ),
                // Shown when there ARE groups to pick, and also when there are none
                // but one can be made: an empty state with no way forward is a
                // message, not a control.
                if (buses.isNotEmpty || onCreateBus != null) ...[
                  const SizedBox(height: OrSpacing.x3),
                  // A group is what lets two voices share one room. A per-clip
                  // reverb runs the room once per clip, so their tails SUM; a bus
                  // runs it once on the summed feed. The line under the picker
                  // says what the chosen bus actually does, because "Voice room"
                  // alone does not tell a person whether it is a room or a delay.
                  const Text(
                    'Group this track rather than leaving each clip with its own '
                    'effects: a bus runs its room ONCE on everything feeding it.',
                  ),
                  const SizedBox(height: OrSpacing.x2),
                  Text(
                    'Group: ${busWords(state.bus, known)}',
                    key: const ValueKey('timeline-track-mix-bus-label'),
                    style: const TextStyle(fontWeight: FontWeight.w600),
                  ),
                  Wrap(
                    spacing: OrSpacing.x1,
                    children: [
                      ActionChip(
                        key: const ValueKey('timeline-track-mix-bus-master'),
                        label: const Text(
                          'Master',
                          style: TextStyle(
                            color: OrColors.textSecondary,
                            fontSize: OrType.tinySize,
                          ),
                        ),
                        visualDensity: VisualDensity.compact,
                        materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
                        backgroundColor: OrColors.backgroundRaised,
                        side: BorderSide(
                          color: state.bus == null
                              ? OrColors.selection
                              : OrColors.border,
                        ),
                        onPressed: () => setDialogState(
                          () => state = state.copyWith(
                            bus: null,
                            updateBus: true,
                          ),
                        ),
                      ),
                      if (onCreateBus != null)
                        ActionChip(
                          key: const ValueKey('timeline-track-mix-bus-new'),
                          avatar: const Icon(
                            Icons.add,
                            size: 14,
                            color: OrColors.textSecondary,
                          ),
                          label: const Text(
                            'New group',
                            style: TextStyle(
                              color: OrColors.textSecondary,
                              fontSize: OrType.tinySize,
                            ),
                          ),
                          visualDensity: VisualDensity.compact,
                          materialTapTargetSize:
                              MaterialTapTargetSize.shrinkWrap,
                          backgroundColor: OrColors.backgroundRaised,
                          side: const BorderSide(color: OrColors.border),
                          onPressed: () async {
                            final created = await onCreateBus(project, 'Group');
                            if (!dialogContext.mounted || created == null) {
                              return;
                            }
                            known.add(created);
                            // Selecting the group it just made, because a control
                            // that creates something and leaves the selection where
                            // it was makes the person find their own work.
                            setDialogState(
                              () => state = state.copyWith(
                                bus: created.id,
                                updateBus: true,
                              ),
                            );
                          },
                        ),
                      for (final bus in known)
                        ActionChip(
                          key: ValueKey('timeline-track-mix-bus-${bus.id}'),
                          label: Text(
                            bus.label,
                            style: const TextStyle(
                              color: OrColors.textSecondary,
                              fontSize: OrType.tinySize,
                            ),
                          ),
                          visualDensity: VisualDensity.compact,
                          materialTapTargetSize:
                              MaterialTapTargetSize.shrinkWrap,
                          backgroundColor: OrColors.backgroundRaised,
                          side: BorderSide(
                            color: state.bus == bus.id
                                ? OrColors.selection
                                : OrColors.border,
                          ),
                          onPressed: () => setDialogState(() {
                            seedRoom(bus.id);
                            state = state.copyWith(
                              bus: bus.id,
                              updateBus: true,
                            );
                          }),
                        ),
                    ],
                  ),
                  // How much of this track goes through its group. "In the group
                  // or out of it" was the only choice before this, so a voice
                  // could not keep its dry signal while joining a room.
                  if (state.bus != null) ...[
                    const SizedBox(height: OrSpacing.x3),
                    Row(
                      children: [
                        SizedBox(
                          width: 74,
                          child: Text(
                            'Send ${(state.sendBasisPoints / 100).toStringAsFixed(0)}%',
                            key: const ValueKey(
                              'timeline-track-mix-send-label',
                            ),
                            style: const TextStyle(fontSize: OrType.tinySize),
                          ),
                        ),
                        Expanded(
                          child: Slider(
                            key: const ValueKey('timeline-track-mix-send'),
                            min: 0,
                            max: 10000,
                            divisions: 40,
                            value: state.sendBasisPoints
                                .clamp(0, 10000)
                                .toDouble(),
                            onChanged: (value) => setDialogState(
                              () => state = state.copyWith(
                                sendBasisPoints: value.round(),
                                updateSend: true,
                              ),
                            ),
                          ),
                        ),
                      ],
                    ),
                    // Where the send is TAKEN FROM. A post-fader send follows the
                    // fader, which is what a group usually wants; a pre-fader one
                    // is a parallel tap, so riding the fader no longer changes how
                    // much reaches the room. Before this the second was not
                    // expressible at all, and "keep the voice in the room while I
                    // pull it down" — the reason a mixer has both — was a thing
                    // only a different program could do.
                    Row(
                      key: const ValueKey('timeline-track-mix-send-tap'),
                      children: [
                        Expanded(
                          child: Text(
                            state.sendIsPreFader
                                ? 'Tap before the fader'
                                : 'Tap after the fader',
                            style: const TextStyle(
                              fontSize: OrType.tinySize,
                              color: OrColors.textSecondary,
                            ),
                          ),
                        ),
                        Switch(
                          key: const ValueKey('timeline-track-mix-send-pre'),
                          value: state.sendIsPreFader,
                          onChanged: (value) => setDialogState(
                            () => state = state.copyWith(
                              sendIsPreFader: value,
                              updateSendPreFader: true,
                            ),
                          ),
                        ),
                      ],
                    ),
                  ],
                  // The group's own fader: individual track faders stay where
                  // they are, and this scales everything the group feeds.
                  if (onSetBusLevel != null && state.bus != null) ...[
                    const SizedBox(height: OrSpacing.x3),
                    Text(
                      'Group level: ${gainWords(busGain)}',
                      key: const ValueKey('timeline-track-mix-bus-level-label'),
                      style: const TextStyle(fontWeight: FontWeight.w600),
                    ),
                    Wrap(
                      spacing: OrSpacing.x1,
                      children: [
                        for (final (label, millidecibels) in const [
                          ('−6 dB', -6_020),
                          ('−12 dB', -12_040),
                          ('Unity', 0),
                        ])
                          ActionChip(
                            key: ValueKey(
                              'timeline-track-mix-bus-level-$label',
                            ),
                            label: Text(
                              label,
                              style: const TextStyle(
                                color: OrColors.textSecondary,
                                fontSize: OrType.tinySize,
                              ),
                            ),
                            visualDensity: VisualDensity.compact,
                            materialTapTargetSize:
                                MaterialTapTargetSize.shrinkWrap,
                            backgroundColor: OrColors.backgroundRaised,
                            side: const BorderSide(color: OrColors.border),
                            onPressed: () =>
                                setDialogState(() => busGain = millidecibels),
                          ),
                      ],
                    ),
                    Slider(
                      key: const ValueKey('timeline-track-mix-bus-level'),
                      value: busGain.toDouble().clamp(-24000, 12000),
                      min: -24_000,
                      max: 12_000,
                      divisions: 360,
                      label: gainWords(busGain),
                      onChanged: (value) =>
                          setDialogState(() => busGain = value.round()),
                    ),
                    Align(
                      alignment: Alignment.centerLeft,
                      child: TextButton.icon(
                        key: const ValueKey(
                          'timeline-track-mix-bus-level-apply',
                        ),
                        onPressed: () {
                          final busId = state.bus!;
                          setLevel(busId, busGain, busPan);
                          unawaited(
                            onSetBusLevel(project, busId, busGain, busPan),
                          );
                        },
                        icon: const Icon(Icons.check, size: 14),
                        label: const Text('Set group level'),
                      ),
                    ),
                  ],
                  // Who is heard. Mute and solo live on the GROUP because that is
                  // the work grouping saves: pulling three tracks down one at a
                  // time and putting them back is what a person groups them to
                  // avoid. Drawn beside the chip that chose the group for the same
                  // reason the room is — a control a group away from the thing it
                  // acts on is how a person mutes the wrong one.
                  if (onSetBusState != null && state.bus != null) ...[
                    const SizedBox(height: OrSpacing.x2),
                    Row(
                      key: const ValueKey('timeline-track-mix-bus-state'),
                      children: [
                        Builder(
                          builder: (context) {
                            final group = selectedBus(state.bus);
                            return FilterChip(
                              key: const ValueKey(
                                'timeline-track-mix-bus-mute',
                              ),
                              label: const Text('Mute group'),
                              selected: group?.muted ?? false,
                              onSelected: (muted) {
                                final busId = state.bus!;
                                setDialogState(
                                  () => setGroupFlags(
                                    busId,
                                    muted,
                                    group?.solo ?? false,
                                  ),
                                );
                                unawaited(
                                  onSetBusState(
                                    project,
                                    busId,
                                    muted,
                                    group?.solo ?? false,
                                  ),
                                );
                              },
                            );
                          },
                        ),
                        const SizedBox(width: OrSpacing.x2),
                        Builder(
                          builder: (context) {
                            final group = selectedBus(state.bus);
                            return FilterChip(
                              key: const ValueKey(
                                'timeline-track-mix-bus-solo',
                              ),
                              label: const Text('Solo group'),
                              selected: group?.solo ?? false,
                              onSelected: (solo) {
                                final busId = state.bus!;
                                setDialogState(
                                  () => setGroupFlags(
                                    busId,
                                    group?.muted ?? false,
                                    solo,
                                  ),
                                );
                                unawaited(
                                  onSetBusState(
                                    project,
                                    busId,
                                    group?.muted ?? false,
                                    solo,
                                  ),
                                );
                              },
                            );
                          },
                        ),
                      ],
                    ),
                  ],
                  // What the chosen group DOES, editable where it is chosen. The CLI
                  // could already set a room after the group existed; without this the
                  // GUI could make a group and then never change what it sounds like.
                  if (onSetBusRoom != null &&
                      state.bus != null &&
                      (known
                              .where((bus) => bus.id == state.bus)
                              .firstOrNull
                              ?.hasRoom ??
                          false)) ...[
                    const SizedBox(height: OrSpacing.x3),
                    Text(
                      'Room on ${busWords(state.bus, known)}',
                      key: const ValueKey('timeline-track-mix-room-title'),
                      style: const TextStyle(fontWeight: FontWeight.w600),
                    ),
                    const SizedBox(height: OrSpacing.x1),
                    Text(
                      'Every track in this group shares ONE room: its tail decays once, '
                      'not once per clip.',
                      style: const TextStyle(
                        color: OrColors.textMuted,
                        fontSize: OrType.tinySize,
                      ),
                    ),
                    Row(
                      children: [
                        SizedBox(
                          width: 74,
                          child: Text(
                            'Decay ${(roomDecay / 1000).toStringAsFixed(1)}s',
                            style: const TextStyle(fontSize: OrType.tinySize),
                          ),
                        ),
                        Expanded(
                          child: Slider(
                            key: const ValueKey(
                              'timeline-track-mix-room-decay',
                            ),
                            min: 100,
                            max: 5000,
                            divisions: 49,
                            value: roomDecay.clamp(100, 5000).toDouble(),
                            onChanged: (value) =>
                                setDialogState(() => roomDecay = value.round()),
                          ),
                        ),
                      ],
                    ),
                    Row(
                      children: [
                        SizedBox(
                          width: 74,
                          child: Text(
                            'Mix ${(roomMix / 100).toStringAsFixed(0)}%',
                            style: const TextStyle(fontSize: OrType.tinySize),
                          ),
                        ),
                        Expanded(
                          child: Slider(
                            key: const ValueKey('timeline-track-mix-room-mix'),
                            min: 0,
                            max: 10000,
                            divisions: 100,
                            value: roomMix.clamp(0, 10000).toDouble(),
                            onChanged: (value) =>
                                setDialogState(() => roomMix = value.round()),
                          ),
                        ),
                      ],
                    ),
                    Align(
                      alignment: Alignment.centerLeft,
                      child: TextButton.icon(
                        key: const ValueKey('timeline-track-mix-room-apply'),
                        onPressed: () {
                          unawaited(
                            onSetBusRoom(
                              project,
                              state.bus!,
                              roomDecay,
                              roomMix,
                            ),
                          );
                        },
                        icon: const Icon(Icons.check, size: 14),
                        label: const Text('Set the room'),
                      ),
                    ),
                  ],
                ],
              ],
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(dialogContext).pop(),
              child: const Text('Cancel'),
            ),
            FilledButton(
              key: const ValueKey('timeline-track-mix-apply'),
              onPressed: () {
                Navigator.of(dialogContext).pop();
                unawaited(onSetState(project, track, state));
              },
              child: const Text('Apply'),
            ),
          ],
        );
      },
    ),
  );
}
