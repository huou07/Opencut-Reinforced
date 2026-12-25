import 'dart:async';

import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../project/project_error_message.dart';
import '../project/project_gateway.dart';
import 'clip_motion_presets.dart';
import 'keyframe_graph.dart';

/// Keyframes for the selected clip, edited at the playhead.
///
/// The panel is deliberately a small table rather than a graph: adding the
/// value the fields already hold at the playhead, then moving the playhead and
/// adding another, is the whole beginner workflow. The easing list names what
/// it does, and every keyframe can be edited or removed in place.
class ClipAnimationPanel extends StatefulWidget {
  const ClipAnimationPanel({
    super.key,
    required this.gateway,
    required this.session,
    required this.project,
    required this.trackId,
    required this.clipId,
    required this.clipStart,
    required this.clipDuration,
    this.playhead,
    this.staticSettings,
    this.enabled = true,
  });

  final ProjectGateway gateway;
  final ProjectSessionHandle session;
  final ProjectReadModel project;
  final String trackId;
  final String clipId;
  final ProjectRationalTime clipStart;
  final ProjectRationalTime clipDuration;
  final ProjectRationalTime? playhead;
  final ProjectTimelineVisualSettings? staticSettings;
  final bool enabled;

  @override
  State<ClipAnimationPanel> createState() => _ClipAnimationPanelState();
}

class _ClipAnimationPanelState extends State<ClipAnimationPanel> {
  ProjectClipAnimation _animation = ProjectClipAnimation.empty;
  bool _loading = false;
  bool _saving = false;
  String? _error;
  int _generation = 0;

  /// Whether a walk is running, and what the last one measured.
  ///
  /// Tracking is slower than a keyframe edit — it decodes the clip — so the two
  /// buttons are disabled while it runs rather than left to queue a second walk
  /// behind the first.
  bool _tracking = false;
  ProjectClipTracking? _tracked;
  String? _patternProblem;

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void didUpdateWidget(covariant ClipAnimationPanel oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.clipId != widget.clipId ||
        oldWidget.trackId != widget.trackId ||
        oldWidget.project.projectId != widget.project.projectId ||
        oldWidget.project.projectInstanceId !=
            widget.project.projectInstanceId ||
        oldWidget.project.revision != widget.project.revision) {
      _load();
    }
  }

  @override
  void dispose() {
    _generation++;
    super.dispose();
  }

  Future<void> _load() async {
    final generation = ++_generation;
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      final animation = await widget.gateway.getTimelineClipAnimation(
        widget.session,
        widget.project,
        trackId: widget.trackId,
        clipId: widget.clipId,
      );
      if (!mounted || generation != _generation) return;
      setState(() {
        _animation = animation;
        _loading = false;
      });
    } on ProjectGatewayException catch (error) {
      if (!mounted || generation != _generation) return;
      setState(() {
        _error = projectErrorMessage(error);
        _loading = false;
      });
    }
  }

  Future<void> _save(ProjectClipAnimation next) async {
    if (_saving) return;
    setState(() {
      _saving = true;
      _error = null;
    });
    try {
      final result = await widget.gateway.updateTimelineClipAnimation(
        widget.session,
        widget.project,
        trackId: widget.trackId,
        clipId: widget.clipId,
        animation: next,
      );
      if (!mounted) return;
      if (!result.succeeded) {
        setState(() {
          _saving = false;
          _error = projectErrorMessage(
            ProjectGatewayException(result.errorCode, result.message),
          );
        });
        return;
      }
      setState(() {
        _animation = next;
        _saving = false;
      });
    } on ProjectGatewayException catch (error) {
      if (!mounted) return;
      setState(() {
        _saving = false;
        _error = projectErrorMessage(error);
      });
    }
  }

  double get _clipSeconds => widget.clipDuration.secondsForDisplay;

  double get _elapsedSeconds {
    final playhead = widget.playhead;
    if (playhead == null) return 0;
    final elapsed =
        playhead.secondsForDisplay - widget.clipStart.secondsForDisplay;
    return elapsed.clamp(0, _clipSeconds);
  }

  ProjectRationalTime _timeAt(double seconds) =>
      ProjectRationalTime(BigInt.from((seconds * 1000).round()), 1000);

  void _addKeyframe(_AnimationChannel channel) {
    final elapsed = _timeAt(_elapsedSeconds);
    final existing = channel
        .read(_animation)
        .where(
          (keyframe) =>
              (keyframe.at.secondsForDisplay - elapsed.secondsForDisplay)
                  .abs() <
              0.002,
        )
        .toList();
    if (existing.isNotEmpty) {
      // A keyframe already sits on this frame: edit it instead of adding a
      // second one at the same time, which the model rejects.
      unawaited(_editKeyframe(channel, existing.first));
      return;
    }
    final value = channel.valueFromStatic(widget.staticSettings);
    final next = channel.write(
      _animation,
      [...channel.read(_animation), ProjectKeyframe(at: elapsed, value: value)]
        ..sort((a, b) => a.at.compareTo(b.at)),
    );
    unawaited(_save(next));
  }

  void _removeKeyframe(_AnimationChannel channel, ProjectKeyframe keyframe) {
    final next = channel.write(
      _animation,
      channel
          .read(_animation)
          .where((candidate) => !identical(candidate, keyframe))
          .toList(),
    );
    unawaited(_save(next));
  }

  /// Measures the clip's picture and writes where it went.
  ///
  /// The result is not applied from here: the bridge dispatches the same
  /// `timeline.clip.update` an inspector edit uses, so the host announces a new
  /// revision, `didUpdateWidget` fires on the new project, and the keyframe list
  /// below reloads from the project rather than from this widget's own idea of
  /// what it just wrote.
  Future<void> _track({required bool stabilise}) async {
    if (_tracking || _saving) return;
    setState(() {
      _tracking = true;
      _error = null;
      _tracked = null;
    });
    try {
      final result = await widget.gateway.trackTimelineClip(
        widget.session,
        widget.project,
        trackId: widget.trackId,
        clipId: widget.clipId,
        stabilise: stabilise,
      );
      if (!mounted) return;
      // A refused walk is not an error in the panel: the view carries the code
      // and the sentence, and showing both here would say it twice.
      setState(() {
        _tracking = false;
        _tracked = result;
      });
    } on ProjectGatewayException catch (error) {
      if (!mounted) return;
      setState(() {
        _tracking = false;
        _error = projectErrorMessage(error);
      });
    }
  }

  Future<void> _loopPattern({required bool mirror}) async {
    final next = loopPatternMotion(
      _animation,
      clipSeconds: _clipSeconds,
      mirror: mirror,
    );
    if (next == null) {
      setState(() {
        _patternProblem =
            'The pattern would exceed 64 keyframes before the clip ends. '
            'Shorten the clip or the pattern, or delete a channel first.';
      });
      return;
    }
    setState(() {
      _patternProblem = null;
    });
    await _save(next);
  }

  Future<void> _applyPreset(MotionPreset preset) async {
    final clipSeconds = widget.clipDuration.secondsForDisplay;
    final span = motionSpanFor(clipSeconds);
    await _save(
      preset.build(_animation, span: span, delay: 0, clipSeconds: clipSeconds),
    );
  }

  @override
  Widget build(BuildContext context) {
    final masked = widget.staticSettings?.mask != null;
    final channels = [
      for (final channel in _channelDefinitions)
        if (!channel.needsMask || masked) channel,
    ];
    final hasKeyframes = !_animation.isEmpty;
    return Column(
      key: const ValueKey('animation-section'),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: Text(
                'ANIMATION',
                style: TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
            if (hasKeyframes)
              TextButton(
                key: const ValueKey('animation-clear'),
                onPressed: widget.enabled && !_saving
                    ? () => unawaited(_save(ProjectClipAnimation.empty))
                    : null,
                child: const Text('Clear'),
              ),
          ],
        ),
        Text(
          _loading
              ? 'Reading the keyframes on this clip…'
              : hasKeyframes
              ? 'Keyframes override the values above for the frames they cover. '
                    'Add another at a different playhead position to animate.'
              : 'Add a keyframe at the playhead to start animating this clip. '
                    'Move the playhead, change the value above, then add again.',
          style: TextStyle(
            color: OrColors.textMuted,
            fontSize: OrType.tinySize,
          ),
        ),
        const SizedBox(height: OrSpacing.x1),
        Row(
          children: [
            Expanded(
              child: Text(
                'MOTION PRESETS',
                style: TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
            TextButton(
              key: const ValueKey('animation-copy'),
              onPressed: _animation.isEmpty
                  ? null
                  : () {
                      ProjectClipAnimation.copied = _animation;
                      setState(() {});
                    },
              child: const Text('Copy'),
            ),
            TextButton(
              key: const ValueKey('animation-paste'),
              onPressed:
                  widget.enabled &&
                      !_saving &&
                      ProjectClipAnimation.copied != null
                  ? () => unawaited(
                      _save(
                        _animation.pasteChannelsFrom(
                          ProjectClipAnimation.copied!,
                        ),
                      ),
                    )
                  : null,
              child: const Text('Paste'),
            ),
          ],
        ),
        const SizedBox(height: OrSpacing.x1),
        Wrap(
          spacing: OrSpacing.x1,
          runSpacing: OrSpacing.x1,
          children: [
            for (final preset in motionPresets)
              ActionChip(
                key: ValueKey('animation-preset-${preset.wire}'),
                label: Text(preset.label),
                onPressed: widget.enabled && !_saving
                    ? () => unawaited(_applyPreset(preset))
                    : null,
              ),
            for (final preset in motionExitPresets)
              ActionChip(
                key: ValueKey('animation-preset-${preset.wire}'),
                label: Text(preset.label),
                onPressed: widget.enabled && !_saving
                    ? () => unawaited(_applyPreset(preset))
                    : null,
              ),
            // The loop is not an entrance or an exit: it repeats for as long as
            // the clip plays, so it sits after both groups and takes no delay
            // from the stagger.
            for (final preset in motionLoopPresets)
              ActionChip(
                key: ValueKey('animation-preset-${preset.wire}'),
                label: Text(preset.label),
                onPressed: widget.enabled && !_saving
                    ? () => unawaited(_applyPreset(preset))
                    : null,
              ),
          ],
        ),
        const SizedBox(height: OrSpacing.x2),
        Text(
          'PATTERN',
          style: TextStyle(
            color: OrColors.textMuted,
            fontSize: OrType.tinySize,
            fontWeight: FontWeight.w600,
          ),
        ),
        Text(
          'Tiles the keyframes this clip already has so they run to its end.',
          style: TextStyle(
            color: OrColors.textMuted,
            fontSize: OrType.tinySize,
          ),
        ),
        const SizedBox(height: OrSpacing.x1),
        Wrap(
          spacing: OrSpacing.x1,
          runSpacing: OrSpacing.x1,
          children: [
            ActionChip(
              key: const ValueKey('animation-loop-repeat'),
              label: const Text('Repeat to end'),
              onPressed: widget.enabled && !_saving && !_animation.isEmpty
                  ? () => unawaited(_loopPattern(mirror: false))
                  : null,
            ),
            ActionChip(
              key: const ValueKey('animation-loop-mirror'),
              label: const Text('Ping-pong to end'),
              onPressed: widget.enabled && !_saving && !_animation.isEmpty
                  ? () => unawaited(_loopPattern(mirror: true))
                  : null,
            ),
          ],
        ),
        if (_patternProblem != null)
          Text(
            _patternProblem!,
            key: const ValueKey('animation-loop-problem'),
            style: TextStyle(color: OrColors.danger, fontSize: OrType.tinySize),
          ),
        Text(
          'A preset replaces the keyframes on the channels it animates.',
          style: TextStyle(
            color: OrColors.textMuted,
            fontSize: OrType.tinySize,
          ),
        ),
        const SizedBox(height: OrSpacing.x2),
        Row(
          children: [
            Expanded(
              child: Text(
                'FOLLOW THE PICTURE',
                style: TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
          ],
        ),
        Text(
          _tracking
              ? 'Reading the clip frame by frame…'
              : 'Measures how the picture moves and writes it as keyframes on '
                    'position, replacing any this clip already has.',
          key: const ValueKey('animation-track-description'),
          style: TextStyle(
            color: OrColors.textMuted,
            fontSize: OrType.tinySize,
          ),
        ),
        const SizedBox(height: OrSpacing.x1),
        Wrap(
          spacing: OrSpacing.x1,
          runSpacing: OrSpacing.x1,
          children: [
            ActionChip(
              key: const ValueKey('animation-track'),
              label: const Text('Follow motion'),
              onPressed: widget.enabled && !_tracking && !_saving
                  ? () => unawaited(_track(stabilise: false))
                  : null,
            ),
            ActionChip(
              key: const ValueKey('animation-stabilise'),
              label: const Text('Steady the shot'),
              onPressed: widget.enabled && !_tracking && !_saving
                  ? () => unawaited(_track(stabilise: true))
                  : null,
            ),
          ],
        ),
        if (_tracked != null) ...[
          const SizedBox(height: OrSpacing.x1),
          Text(
            _tracked!.summary,
            key: const ValueKey('animation-track-result'),
            style: TextStyle(
              color: _tracked!.succeeded
                  ? OrColors.textSecondary
                  : OrColors.danger,
              fontSize: OrType.tinySize,
            ),
          ),
        ],
        if (_error != null) ...[
          const SizedBox(height: OrSpacing.x1),
          Text(
            _error!,
            key: const ValueKey('animation-error'),
            style: TextStyle(color: OrColors.danger, fontSize: OrType.tinySize),
          ),
        ],
        const SizedBox(height: OrSpacing.x1),
        for (final channel in channels) ...[
          _channelRow(channel),
          const SizedBox(height: OrSpacing.x1),
        ],
      ],
    );
  }

  Widget _channelRow(_AnimationChannel channel) {
    final keyframes = channel.read(_animation);
    final canAdd = widget.enabled && !_saving;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: Text(
                channel.label,
                style: TextStyle(
                  color: OrColors.text,
                  fontSize: OrType.metadataSize,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
            TextButton(
              key: ValueKey('animation-add-${channel.wire}'),
              onPressed: canAdd ? () => _addKeyframe(channel) : null,
              child: Text(
                keyframes.isEmpty
                    ? 'Add at ${_secondsLabel(_elapsedSeconds)}'
                    : 'Add',
              ),
            ),
          ],
        ),
        if (keyframes.isNotEmpty) ...[
          const SizedBox(height: OrSpacing.x1),
          // The chips stay first: they are the compact, always-visible controls a
          // panel test and a small window reach without scrolling; the graph is the
          // shape editor below them.
          Wrap(
            spacing: OrSpacing.x1,
            runSpacing: OrSpacing.x1,
            children: [
              for (final (index, keyframe) in keyframes.indexed)
                InputChip(
                  key: ValueKey('animation-keyframe-${channel.wire}-$index'),
                  label: Text(
                    '${_secondsLabel(keyframe.at.secondsForDisplay)} · '
                    '${channel.display(keyframe.value)} · '
                    '${_easingLabel(keyframe.easing)}',
                  ),
                  onPressed: widget.enabled && !_saving
                      ? () => _editKeyframe(channel, keyframe)
                      : null,
                  onDeleted: widget.enabled && !_saving
                      ? () => _removeKeyframe(channel, keyframe)
                      : null,
                ),
            ],
          ),
          const SizedBox(height: OrSpacing.x1),
          KeyframeGraph(
            points: keyframes,
            clipSeconds: _clipSeconds,
            playheadSeconds: _elapsedSeconds,
            minimum: channel.minimum,
            maximum: channel.maximum,
            fieldKey: channel.wire,
            enabled: widget.enabled && !_saving,
            onChanged: (next) {
              unawaited(_save(channel.write(_animation, next)));
            },
            displayValue: channel.display,
            humanRange: channel.humanRange,
          ),
        ],
      ],
    );
  }

  Future<void> _editKeyframe(
    _AnimationChannel channel,
    ProjectKeyframe keyframe,
  ) async {
    final result = await showDialog<_KeyframeEdit>(
      context: context,
      builder: (context) => _KeyframeDialog(
        channel: channel,
        keyframe: keyframe,
        clipSeconds: _clipSeconds,
      ),
    );
    if (result == null || !mounted) return;
    if (result.delete) {
      _removeKeyframe(channel, keyframe);
      return;
    }
    final edited = keyframe.copyWith(
      at: result.at,
      value: result.value,
      easing: result.easing,
    );
    final next = channel.write(
      _animation,
      [
        for (final candidate in channel.read(_animation))
          if (identical(candidate, keyframe)) edited else candidate,
      ]..sort((a, b) => a.at.compareTo(b.at)),
    );
    unawaited(_save(next));
  }
}

class _KeyframeEdit {
  const _KeyframeEdit({
    required this.at,
    required this.value,
    required this.easing,
    this.delete = false,
  });

  final ProjectRationalTime at;
  final int value;
  final ProjectKeyframeEasing easing;
  final bool delete;
}

class _KeyframeDialog extends StatefulWidget {
  const _KeyframeDialog({
    required this.channel,
    required this.keyframe,
    required this.clipSeconds,
  });

  final _AnimationChannel channel;
  final ProjectKeyframe keyframe;
  final double clipSeconds;

  @override
  State<_KeyframeDialog> createState() => _KeyframeDialogState();
}

class _KeyframeDialogState extends State<_KeyframeDialog> {
  late final TextEditingController _time = TextEditingController(
    text: widget.keyframe.at.secondsForDisplay.toStringAsFixed(3),
  );
  late final TextEditingController _value = TextEditingController(
    text: widget.channel
        .toHuman(widget.keyframe.value)
        .toStringAsFixed(widget.channel.decimals),
  );
  late ProjectKeyframeEasing _easing = widget.keyframe.easing;
  String? _error;

  @override
  void dispose() {
    _time.dispose();
    _value.dispose();
    super.dispose();
  }

  void _submit() {
    final seconds = double.tryParse(_time.text.trim());
    final human = double.tryParse(_value.text.trim());
    if (seconds == null || seconds < 0 || seconds > widget.clipSeconds) {
      setState(() => _error = 'Time must be between 0 and the clip end.');
      return;
    }
    final value = human == null ? null : widget.channel.fromHuman(human);
    if (value == null ||
        value < widget.channel.minimum ||
        value > widget.channel.maximum) {
      setState(
        () => _error =
            '${widget.channel.label} must be ${widget.channel.humanRange}.',
      );
      return;
    }
    Navigator.of(context).pop(
      _KeyframeEdit(
        at: ProjectRationalTime(BigInt.from((seconds * 1000).round()), 1000),
        value: value,
        easing: _easing,
      ),
    );
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    scrollable: true,
    title: Text('${widget.channel.label} keyframe'),
    content: Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        TextField(
          key: const ValueKey('animation-dialog-time'),
          controller: _time,
          decoration: const InputDecoration(
            labelText: 'Seconds from clip start',
          ),
          keyboardType: const TextInputType.numberWithOptions(decimal: true),
        ),
        const SizedBox(height: OrSpacing.x1),
        TextField(
          key: const ValueKey('animation-dialog-value'),
          controller: _value,
          decoration: InputDecoration(
            labelText: '${widget.channel.label} (${widget.channel.unit})',
          ),
          keyboardType: const TextInputType.numberWithOptions(
            signed: true,
            decimal: true,
          ),
        ),
        const SizedBox(height: OrSpacing.x1),
        // Six curves stay visible as chips: no menu route to dismiss and the
        // shape of each choice is one tap away.
        Wrap(
          spacing: OrSpacing.x1,
          runSpacing: OrSpacing.x1,
          children: [
            for (final easing in ProjectKeyframeEasing.values)
              ChoiceChip(
                key: ValueKey('animation-dialog-easing-${easing.wireName}'),
                label: Text(_easingLabel(easing)),
                selected: _easing == easing,
                onSelected: (_) => setState(() => _easing = easing),
              ),
          ],
        ),
        if (_error != null) ...[
          const SizedBox(height: OrSpacing.x1),
          Text(
            _error!,
            style: TextStyle(color: OrColors.danger, fontSize: OrType.tinySize),
          ),
        ],
      ],
    ),
    actions: [
      TextButton(
        key: const ValueKey('animation-dialog-remove'),
        onPressed: () => Navigator.of(context).pop(
          _KeyframeEdit(
            at: widget.keyframe.at,
            value: widget.keyframe.value,
            easing: widget.keyframe.easing,
            delete: true,
          ),
        ),
        child: const Text('Remove'),
      ),
      TextButton(
        key: const ValueKey('animation-dialog-cancel'),
        onPressed: () => Navigator.of(context).pop(),
        child: const Text('Cancel'),
      ),
      FilledButton(
        key: const ValueKey('animation-dialog-save'),
        onPressed: _submit,
        child: const Text('Save'),
      ),
    ],
  );
}

class _AnimationChannel {
  const _AnimationChannel({
    required this.wire,
    required this.label,
    required this.unit,
    required this.decimals,
    required this.minimum,
    required this.maximum,
    required this.read,
    required this.write,
    required this.toHuman,
    required this.fromHuman,
    required this.staticValue,
    this.needsMask = false,
  });

  final String wire;
  final String label;
  final String unit;
  final int decimals;
  final int minimum;
  final int maximum;
  final List<ProjectKeyframe> Function(ProjectClipAnimation) read;
  final ProjectClipAnimation Function(
    ProjectClipAnimation,
    List<ProjectKeyframe>,
  )
  write;
  final double Function(int) toHuman;
  final int? Function(double) fromHuman;
  final int Function(ProjectTimelineVisualSettings?) staticValue;

  /// A mask channel is only offered on a clip that has a mask: the channels
  /// move a shape, they cannot create one, so an "Add" button beside a mask a
  /// clip does not have would write keyframes that no frame reads.
  final bool needsMask;

  int valueFromStatic(ProjectTimelineVisualSettings? settings) =>
      staticValue(settings);

  String display(int value) =>
      '${toHuman(value).toStringAsFixed(decimals)}$unit';

  String get humanRange =>
      '${toHuman(minimum).toStringAsFixed(decimals)}$unit to '
      '${toHuman(maximum).toStringAsFixed(decimals)}$unit';
}

String _easingLabel(ProjectKeyframeEasing easing) => switch (easing) {
  ProjectKeyframeEasing.linear => 'Linear',
  ProjectKeyframeEasing.easeIn => 'Ease in',
  ProjectKeyframeEasing.easeOut => 'Ease out',
  ProjectKeyframeEasing.easeInOut => 'Ease in and out',
  ProjectKeyframeEasing.easeOutBack => 'Overshoot',
  ProjectKeyframeEasing.easeOutBounce => 'Bounce',
  ProjectKeyframeEasing.constant => 'Constant (hold)',
};

String _secondsLabel(double seconds) => '${seconds.toStringAsFixed(2)}s';

double _percentHuman(int basisPoints) => basisPoints / 100;
int? _percentCanonical(double value) => (value * 100).round();
double _positionHuman(int milliCanvas) => milliCanvas / 1000;
int? _positionCanonical(double value) => (value * 1000).round();
double _scaleHuman(int milli) => milli / 1000;
int? _scaleCanonical(double value) => (value * 1000).round();
double _rotationHuman(int milliDegrees) => milliDegrees / 1000;
int? _rotationCanonical(double value) => (value * 1000).round();

const List<_AnimationChannel> _channelDefinitions = [
  _AnimationChannel(
    wire: 'opacity',
    label: 'Opacity',
    unit: '%',
    decimals: 1,
    minimum: 0,
    maximum: 10000,
    read: _opacityKeyframes,
    write: _withOpacityKeyframes,
    toHuman: _percentHuman,
    fromHuman: _percentCanonical,
    staticValue: _staticOpacity,
  ),
  _AnimationChannel(
    wire: 'x',
    label: 'Position X',
    unit: '',
    decimals: 2,
    minimum: -100000,
    maximum: 100000,
    read: _xKeyframes,
    write: _withXKeyframes,
    toHuman: _positionHuman,
    fromHuman: _positionCanonical,
    staticValue: _staticX,
  ),
  _AnimationChannel(
    wire: 'y',
    label: 'Position Y',
    unit: '',
    decimals: 2,
    minimum: -100000,
    maximum: 100000,
    read: _yKeyframes,
    write: _withYKeyframes,
    toHuman: _positionHuman,
    fromHuman: _positionCanonical,
    staticValue: _staticY,
  ),
  _AnimationChannel(
    wire: 'scale_x',
    label: 'Scale X',
    unit: '×',
    decimals: 3,
    minimum: 1,
    maximum: 100000,
    read: _scaleXKeyframes,
    write: _withScaleXKeyframes,
    toHuman: _scaleHuman,
    fromHuman: _scaleCanonical,
    staticValue: _staticScaleX,
  ),
  _AnimationChannel(
    wire: 'scale_y',
    label: 'Scale Y',
    unit: '×',
    decimals: 3,
    minimum: 1,
    maximum: 100000,
    read: _scaleYKeyframes,
    write: _withScaleYKeyframes,
    toHuman: _scaleHuman,
    fromHuman: _scaleCanonical,
    staticValue: _staticScaleY,
  ),
  _AnimationChannel(
    wire: 'rotation',
    label: 'Rotation',
    unit: '°',
    decimals: 1,
    minimum: -360000,
    maximum: 360000,
    read: _rotationKeyframes,
    write: _withRotationKeyframes,
    toHuman: _rotationHuman,
    fromHuman: _rotationCanonical,
    staticValue: _staticRotation,
  ),
  _AnimationChannel(
    wire: 'mask_centre_x',
    label: 'Mask X',
    unit: '%',
    decimals: 1,
    minimum: 0,
    maximum: 10000,
    read: _maskCentreXKeyframes,
    write: _withMaskCentreXKeyframes,
    toHuman: _percentHuman,
    fromHuman: _percentCanonical,
    staticValue: _staticMaskCentreX,
    needsMask: true,
  ),
  _AnimationChannel(
    wire: 'mask_centre_y',
    label: 'Mask Y',
    unit: '%',
    decimals: 1,
    minimum: 0,
    maximum: 10000,
    read: _maskCentreYKeyframes,
    write: _withMaskCentreYKeyframes,
    toHuman: _percentHuman,
    fromHuman: _percentCanonical,
    staticValue: _staticMaskCentreY,
    needsMask: true,
  ),
  _AnimationChannel(
    wire: 'mask_width',
    label: 'Mask W',
    unit: '%',
    decimals: 1,
    minimum: 1,
    maximum: 20000,
    read: _maskWidthKeyframes,
    write: _withMaskWidthKeyframes,
    toHuman: _percentHuman,
    fromHuman: _percentCanonical,
    staticValue: _staticMaskWidth,
    needsMask: true,
  ),
  _AnimationChannel(
    wire: 'mask_height',
    label: 'Mask H',
    unit: '%',
    decimals: 1,
    minimum: 1,
    maximum: 20000,
    read: _maskHeightKeyframes,
    write: _withMaskHeightKeyframes,
    toHuman: _percentHuman,
    fromHuman: _percentCanonical,
    staticValue: _staticMaskHeight,
    needsMask: true,
  ),
  _AnimationChannel(
    wire: 'mask_rotation',
    label: 'Mask rotation',
    unit: '°',
    decimals: 1,
    minimum: -360000,
    maximum: 360000,
    read: _maskRotationKeyframes,
    write: _withMaskRotationKeyframes,
    toHuman: _rotationHuman,
    fromHuman: _rotationCanonical,
    staticValue: _staticMaskRotation,
    needsMask: true,
  ),
];

List<ProjectKeyframe> _opacityKeyframes(ProjectClipAnimation a) =>
    a.opacityBasisPoints;
List<ProjectKeyframe> _xKeyframes(ProjectClipAnimation a) => a.xMilliCanvas;
List<ProjectKeyframe> _yKeyframes(ProjectClipAnimation a) => a.yMilliCanvas;
List<ProjectKeyframe> _scaleXKeyframes(ProjectClipAnimation a) => a.scaleXMilli;
List<ProjectKeyframe> _scaleYKeyframes(ProjectClipAnimation a) => a.scaleYMilli;
List<ProjectKeyframe> _rotationKeyframes(ProjectClipAnimation a) =>
    a.rotationMilliDegrees;

ProjectClipAnimation _withOpacityKeyframes(
  ProjectClipAnimation a,
  List<ProjectKeyframe> k,
) => a.copyWith(opacityBasisPoints: k);
ProjectClipAnimation _withXKeyframes(
  ProjectClipAnimation a,
  List<ProjectKeyframe> k,
) => a.copyWith(xMilliCanvas: k);
ProjectClipAnimation _withYKeyframes(
  ProjectClipAnimation a,
  List<ProjectKeyframe> k,
) => a.copyWith(yMilliCanvas: k);
ProjectClipAnimation _withScaleXKeyframes(
  ProjectClipAnimation a,
  List<ProjectKeyframe> k,
) => a.copyWith(scaleXMilli: k);
ProjectClipAnimation _withScaleYKeyframes(
  ProjectClipAnimation a,
  List<ProjectKeyframe> k,
) => a.copyWith(scaleYMilli: k);
ProjectClipAnimation _withRotationKeyframes(
  ProjectClipAnimation a,
  List<ProjectKeyframe> k,
) => a.copyWith(rotationMilliDegrees: k);

int _staticOpacity(ProjectTimelineVisualSettings? s) =>
    s?.opacityBasisPoints ?? 10000;
int _staticX(ProjectTimelineVisualSettings? s) => s?.xMilliCanvas ?? 0;
int _staticY(ProjectTimelineVisualSettings? s) => s?.yMilliCanvas ?? 0;
int _staticScaleX(ProjectTimelineVisualSettings? s) => s?.scaleXMilli ?? 1000;
int _staticScaleY(ProjectTimelineVisualSettings? s) => s?.scaleYMilli ?? 1000;
int _staticRotation(ProjectTimelineVisualSettings? s) =>
    s?.rotationMilliDegrees ?? 0;

List<ProjectKeyframe> _maskCentreXKeyframes(ProjectClipAnimation a) =>
    a.maskCentreXBasisPoints;
List<ProjectKeyframe> _maskCentreYKeyframes(ProjectClipAnimation a) =>
    a.maskCentreYBasisPoints;
List<ProjectKeyframe> _maskWidthKeyframes(ProjectClipAnimation a) =>
    a.maskWidthBasisPoints;
List<ProjectKeyframe> _maskHeightKeyframes(ProjectClipAnimation a) =>
    a.maskHeightBasisPoints;
List<ProjectKeyframe> _maskRotationKeyframes(ProjectClipAnimation a) =>
    a.maskRotationMilliDegrees;

ProjectClipAnimation _withMaskCentreXKeyframes(
  ProjectClipAnimation a,
  List<ProjectKeyframe> k,
) => a.copyWith(maskCentreXBasisPoints: k);
ProjectClipAnimation _withMaskCentreYKeyframes(
  ProjectClipAnimation a,
  List<ProjectKeyframe> k,
) => a.copyWith(maskCentreYBasisPoints: k);
ProjectClipAnimation _withMaskWidthKeyframes(
  ProjectClipAnimation a,
  List<ProjectKeyframe> k,
) => a.copyWith(maskWidthBasisPoints: k);
ProjectClipAnimation _withMaskHeightKeyframes(
  ProjectClipAnimation a,
  List<ProjectKeyframe> k,
) => a.copyWith(maskHeightBasisPoints: k);
ProjectClipAnimation _withMaskRotationKeyframes(
  ProjectClipAnimation a,
  List<ProjectKeyframe> k,
) => a.copyWith(maskRotationMilliDegrees: k);

int _staticMaskCentreX(ProjectTimelineVisualSettings? s) =>
    s?.mask?.centreXBasisPoints ?? 5000;
int _staticMaskCentreY(ProjectTimelineVisualSettings? s) =>
    s?.mask?.centreYBasisPoints ?? 5000;
int _staticMaskWidth(ProjectTimelineVisualSettings? s) =>
    s?.mask?.widthBasisPoints ?? 10000;
int _staticMaskHeight(ProjectTimelineVisualSettings? s) =>
    s?.mask?.heightBasisPoints ?? 10000;
int _staticMaskRotation(ProjectTimelineVisualSettings? s) =>
    s?.mask?.rotationMilliDegrees ?? 0;
