import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';

/// The frames one transition is drawn at, in the order it arrives.
///
/// A join is a movement, and a movement cannot be judged from a still: a whip pan
/// and a wipe both look like "some of the picture in, some out" at their midpoint,
/// which is the only frame a list of names ever showed. This widget asks the
/// RENDERER for the frames — the same `or_render::transition_preview` pass an
/// export runs — so what a person watches is what the file will do.
///
/// Two decisions worth stating:
///
/// * **It counts in basis points, not seconds.** A transition is a shape over
///   *progress*, not over wall time; a slow preview of a fast join is the same
///   join, and the readout says where in the join the frame came from.
/// * **A failed frame is a sentence, not a blank tile.** "This join could not be
///   drawn" and "this join is empty" are different claims, and a picker that
///   showed the same grey square for both would be lying about one of them.
class TransitionPreview extends StatefulWidget {
  const TransitionPreview({
    super.key,
    required this.kind,
    required this.loadFrame,
    this.paused = false,
    this.steps = 16,
    this.period = const Duration(milliseconds: 1800),
    this.height = 72,
  });

  /// The transition's engine wire name, or empty for none.
  final String kind;

  /// Where one frame comes from. Called with the widget's own basis points so a
  /// fake can answer without a bridge, and a bridge call needs no second table.
  final Future<Uint8List?> Function(String kind, int progressBasisPoints)
  loadFrame;

  /// Stops the animation without unmounting it, for a person who wants one frame.
  final bool paused;

  /// How many frames one pass is cut into. A transition is a shape, so sixteen
  /// samples draw a curve where two would draw a jump.
  final int steps;

  /// How long one pass takes when it plays.
  final Duration period;

  final double height;

  @override
  State<TransitionPreview> createState() => TransitionPreviewState();
}

class TransitionPreviewState extends State<TransitionPreview>
    with SingleTickerProviderStateMixin {
  late final AnimationController _controller;
  final Map<int, Uint8List> _frames = {};
  final Set<int> _loading = {};
  int _step = 0;
  bool _failed = false;

  /// Whether the animation has been stopped by a drag on the scrubber.
  ///
  /// Held apart from `_step` because they answer different questions: `_step`
  /// says which frame is on screen, this says whether the pass is still
  /// running. A preview that is being examined and one that is playing look
  /// identical in a still, and the readout must not claim a join is arriving
  /// while a person is holding it still.
  bool _held = false;

  @override
  void initState() {
    super.initState();
    _controller = AnimationController(vsync: this, duration: widget.period)
      ..addListener(_onTick);
    _start();
  }

  @override
  void didUpdateWidget(covariant TransitionPreview oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.kind != widget.kind) {
      // The frames belong to the kind that produced them. Keeping the cache across
      // a kind change would show the previous join while the new one loads, which
      // is the one thing a picker must never do.
      setState(() {
        _frames.clear();
        _loading.clear();
        _failed = false;
        _step = 0;
        _held = false;
      });
      _start();
    }
    if (oldWidget.period != widget.period) {
      _controller.duration = widget.period;
      _start();
    }
    if (oldWidget.paused != widget.paused) {
      _start();
    }
  }

  void _start() {
    if (!widget.paused) _held = false;
    if (widget.paused || widget.kind.isEmpty || widget.kind == 'none') {
      _controller.stop();
      // A paused preview still shows the frame the join starts from, so the tile
      // is a picture rather than an empty box.
      unawaited(_request(0));
      if (mounted) setState(() => _step = 0);
      return;
    }
    unawaited(_request(0));
    // ONE pass, not a loop. A looping animation in a docked panel repaints
    // forever — and in a test it means `pumpAndSettle` never settles, which
    // turns every lane that touches the inspector into a timeout. A join is a
    // movement you watch once while choosing; the replay button is for watching
    // it again.
    _controller.forward(from: 0);
  }

  void _onTick() {
    if (!mounted) return;
    final step = (_controller.value * widget.steps).floor().clamp(
      0,
      widget.steps - 1,
    );
    if (step == _step) return;
    setState(() => _step = step);
    unawaited(_request(step));
  }

  /// The basis points one step stands for.
  ///
  /// The LAST step is 10 000 rather than one step short of it: a preview whose
  /// final frame never reached the whole picture would end every join on a frame
  /// the export never draws.
  int _progressFor(int step) =>
      widget.steps <= 1 ? 10_000 : (step * 10_000 / (widget.steps - 1)).round();

  Future<void> _request(int step) async {
    if (widget.kind.isEmpty) return;
    if (_frames.containsKey(step) || _loading.contains(step)) return;
    _loading.add(step);
    try {
      final frame = await widget.loadFrame(widget.kind, _progressFor(step));
      if (!mounted) return;
      setState(() {
        _loading.remove(step);
        if (frame == null || frame.isEmpty) {
          _failed = true;
        } else {
          _frames[step] = frame;
          _failed = false;
        }
      });
    } catch (_) {
      if (!mounted) return;
      setState(() {
        _loading.remove(step);
        _failed = true;
      });
    }
  }

  /// Stops the pass on one step so a person can look at it.
  ///
  /// Scrubbing is not a slower replay: it is the only way to see the frame that
  /// matters, which is usually the one where two shapes cross. The controller is
  /// STOPPED rather than left running, because a tick would move the frame out
  /// from under the pointer that is examining it.
  void scrubTo(int step) {
    if (!mounted) return;
    final target = step.clamp(0, widget.steps - 1);
    _controller.stop();
    setState(() {
      _step = target;
      _held = true;
    });
    unawaited(_request(target));
  }

  /// Plays the join again from the start.
  ///
  /// Needed because the animation runs once: without a way to ask for it a second
  /// time, a person who looked away has to change the kind and change it back.
  void replay() {
    if (!mounted) return;
    setState(() => _step = 0);
    _start();
  }

  /// The frame to draw: the current step, or the nearest one already loaded.
  ///
  /// Falling back rather than blanking is what makes a playing preview look like
  /// a join instead of a slideshow with holes in it.
  Uint8List? get frameForNow {
    for (var distance = 0; distance <= widget.steps; distance += 1) {
      final behind = _step - distance;
      if (_frames.containsKey(behind)) return _frames[behind];
      final ahead = _step + distance;
      if (_frames.containsKey(ahead)) return _frames[ahead];
    }
    return null;
  }

  /// What the readout says, or why there is no picture.
  String get statusWords {
    if (widget.paused || widget.kind.isEmpty || widget.kind == 'none') {
      return 'Choose a join to see how it arrives.';
    }
    if (_failed && _frames.isEmpty) return 'This join could not be drawn.';
    if (_frames.isEmpty) return 'Drawing the join…';
    final percent = (_progressFor(_step) / 100).round();
    // The word matters: a held frame and a played one are the same picture, and
    // a readout that said "through the join" while nothing was moving would send
    // a person looking for a broken animation.
    return _held
        ? '$percent% through the join, held'
        : '$percent% through the join';
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return Container(
      key: const ValueKey('transition-preview'),
      padding: const EdgeInsets.all(OrSpacing.x1),
      decoration: BoxDecoration(
        color: OrColors.backgroundRecessed,
        borderRadius: BorderRadius.circular(OrSpacing.x1),
        border: Border.all(color: OrColors.border),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(
            height: widget.height,
            width: double.infinity,
            child: ClipRRect(
              borderRadius: BorderRadius.circular(2),
              // The checkerboard makes transparency read as transparency: a
              // join that clears the frame would otherwise look like a black
              // frame, and black is a colour the picture can actually be.
              child: CustomPaint(
                painter: _CheckerPainter(),
                child: frameForNow == null
                    ? const SizedBox.expand()
                    : Image.memory(
                        frameForNow!,
                        key: const ValueKey('transition-preview-frame'),
                        fit: BoxFit.contain,
                        gaplessPlayback: true,
                        filterQuality: FilterQuality.low,
                      ),
              ),
            ),
          ),
          if (!widget.paused && widget.kind.isNotEmpty && widget.kind != 'none')
            SliderTheme(
              data: SliderTheme.of(context).copyWith(
                trackHeight: 2,
                thumbShape: const RoundSliderThumbShape(enabledThumbRadius: 5),
                overlayShape: SliderComponentShape.noOverlay,
              ),
              child: Slider(
                key: const ValueKey('transition-preview-scrub'),
                value: _step.toDouble(),
                max: (widget.steps - 1).toDouble(),
                divisions: widget.steps > 1 ? widget.steps - 1 : null,
                label: '${(_progressFor(_step) / 100).round()}%',
                onChanged: (value) => scrubTo(value.round()),
              ),
            ),
          const SizedBox(height: 4),
          Row(
            children: [
              Expanded(
                child: Text(
                  statusWords,
                  key: const ValueKey('transition-preview-status'),
                  style: const TextStyle(
                    color: OrColors.textMuted,
                    fontSize: OrType.tinySize,
                  ),
                ),
              ),
              if (!widget.paused &&
                  widget.kind.isNotEmpty &&
                  widget.kind != 'none')
                Semantics(
                  label: 'Play this transition again',
                  button: true,
                  child: InkResponse(
                    key: const ValueKey('transition-preview-replay'),
                    onTap: replay,
                    radius: 12,
                    child: const Icon(
                      Icons.replay,
                      size: 14,
                      color: OrColors.textSecondary,
                    ),
                  ),
                ),
            ],
          ),
        ],
      ),
    );
  }
}

class _CheckerPainter extends CustomPainter {
  static const _cell = 8.0;

  @override
  void paint(Canvas canvas, Size size) {
    final light = Paint()..color = OrColors.backgroundRaised;
    final dark = Paint()..color = OrColors.background;
    for (var y = 0.0; y < size.height; y += _cell) {
      for (var x = 0.0; x < size.width; x += _cell) {
        final even = ((x / _cell).floor() + (y / _cell).floor()).isEven;
        canvas.drawRect(Rect.fromLTWH(x, y, _cell, _cell), even ? light : dark);
      }
    }
  }

  @override
  bool shouldRepaint(covariant _CheckerPainter oldDelegate) => false;
}
