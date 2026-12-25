import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../project/project_gateway.dart';

/// A draggable time-by-value graph for one animated channel.
///
/// The compact chip row stays for reading every keyframe at a glance; this graph
/// is where a shape is shaped. A press on a handle grabs it, a press elsewhere
/// adds one there, and dragging moves both time and value. The curve is sampled
/// with the engine's own easing functions so the line the person sees is the
/// line the renderer plays.
class KeyframeGraph extends StatefulWidget {
  const KeyframeGraph({
    super.key,
    required this.points,
    required this.clipSeconds,
    required this.playheadSeconds,
    required this.minimum,
    required this.maximum,
    required this.fieldKey,
    required this.onChanged,
    required this.displayValue,
    required this.humanRange,
    this.enabled = true,
    this.width = 264,
    this.height = 116,
  });

  final List<ProjectKeyframe> points;
  final double clipSeconds;
  final double playheadSeconds;
  final int minimum;
  final int maximum;
  final String fieldKey;
  final ValueChanged<List<ProjectKeyframe>> onChanged;
  final String Function(int value) displayValue;
  final String humanRange;
  final bool enabled;
  final double width;
  final double height;

  @override
  State<KeyframeGraph> createState() => _KeyframeGraphState();
}

class _KeyframeGraphState extends State<KeyframeGraph> {
  List<ProjectKeyframe>? _working;
  int? _selected;
  int? _dragging;

  List<ProjectKeyframe> get _points => _working ?? widget.points;

  double get _span => widget.clipSeconds > 0 ? widget.clipSeconds : 1;

  double _x(double seconds) => (seconds.clamp(0, _span) / _span) * widget.width;

  double _y(int value) {
    final range = widget.maximum - widget.minimum;
    final normalised = range == 0 ? 0.5 : (value - widget.minimum) / range;
    return (1.0 - normalised.clamp(0.0, 1.0)) * widget.height;
  }

  double _timeAt(double dx) => (dx / widget.width).clamp(0.0, 1.0) * _span;

  int _valueAt(double dy) {
    final normalised = (1.0 - dy / widget.height).clamp(0.0, 1.0);
    return (widget.minimum + normalised * (widget.maximum - widget.minimum))
        .round()
        .clamp(widget.minimum, widget.maximum);
  }

  ProjectRationalTime _rational(double seconds) =>
      ProjectRationalTime(BigInt.from((seconds * 1000).round()), 1000);

  int? _handleNear(Offset local) => _nearestIndex(_points, local);

  int? _nearestIndex(List<ProjectKeyframe> points, Offset local) {
    int? best;
    var bestDistance = double.infinity;
    for (var i = 0; i < points.length; i++) {
      final point = points[i];
      final offset = Offset(_x(point.at.secondsForDisplay), _y(point.value));
      final distance = (offset - local).distance;
      if (distance < bestDistance) {
        bestDistance = distance;
        best = i;
      }
    }
    return bestDistance <= 14 ? best : null;
  }

  void _down(Offset local) {
    if (!widget.enabled) return;
    final points = [...widget.points];
    var index = _handleNear(local);
    if (index != null) {
      _working = points;
      _dragging = index;
      setState(() => _selected = index);
      return;
    }
    if (points.length >= 64) return;
    final at = _rational(_timeAt(local.dx));
    // A press on the same instant as an existing point but outside the handle's
    // radius selects that point instead of creating a duplicate the engine would
    // refuse.
    final sameTime = points.indexWhere(
      (point) =>
          (point.at.secondsForDisplay - at.secondsForDisplay).abs() < 0.002,
    );
    if (sameTime >= 0) {
      _working = points;
      _dragging = sameTime;
      setState(() => _selected = sameTime);
      return;
    }
    final added = ProjectKeyframe(at: at, value: _valueAt(local.dy));
    points.add(added);
    points.sort((a, b) => a.at.compareTo(b.at));
    index = points.indexOf(added);
    _working = points;
    _dragging = index;
    setState(() => _selected = index);
  }

  void _move(Offset local) {
    final index = _dragging;
    if (index == null) return;
    final points = [..._points];
    if (index >= points.length) return;
    var seconds = _timeAt(local.dx);
    final lower = index == 0
        ? 0.0
        : points[index - 1].at.secondsForDisplay + 0.001;
    final upper = index == points.length - 1
        ? _span
        : points[index + 1].at.secondsForDisplay - 0.001;
    seconds = seconds.clamp(lower, upper);
    points[index] = points[index].copyWith(
      at: _rational(seconds),
      value: _valueAt(local.dy),
    );
    _working = points;
    setState(() {});
  }

  void _up() {
    final points = _working;
    _dragging = null;
    if (points == null) return;
    _working = null;
    widget.onChanged(List.unmodifiable(points));
  }

  void _setEasing(ProjectKeyframeEasing easing) {
    final index = _selected;
    if (index == null || !widget.enabled) return;
    final points = [...widget.points];
    if (index < 0 || index >= points.length) return;
    points[index] = points[index].copyWith(easing: easing);
    widget.onChanged(List.unmodifiable(points));
  }

  void _removeSelected() {
    final index = _selected;
    if (index == null || !widget.enabled) return;
    final points = [...widget.points];
    if (index < 0 || index >= points.length) return;
    points.removeAt(index);
    setState(
      () =>
          _selected = points.isEmpty ? null : index.clamp(0, points.length - 1),
    );
    widget.onChanged(List.unmodifiable(points));
  }

  @override
  Widget build(BuildContext context) {
    final points = _points;
    final selected =
        _selected != null && _selected! < points.length && _selected! >= 0
        ? points[_selected!]
        : null;
    return SizedBox(
      width: widget.width,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          SizedBox(
            width: widget.width,
            height: widget.height,
            child: Semantics(
              container: true,
              label: 'Keyframe graph ${widget.fieldKey}',
              hint: 'Drag a point to change its time and value; touch empty space to add one.',
              child: Listener(
                key: ValueKey('animation-graph-${widget.fieldKey}'),
                behavior: HitTestBehavior.opaque,
                onPointerDown: (event) => _down(event.localPosition),
                onPointerMove: (event) => _move(event.localPosition),
                onPointerUp: (_) => _up(),
                onPointerCancel: (_) => _up(),
                child: CustomPaint(
                  size: Size(widget.width, widget.height),
                  painter: _GraphPainter(
                    points: points,
                    clipSeconds: _span,
                    playheadSeconds: widget.playheadSeconds,
                    minimum: widget.minimum,
                    maximum: widget.maximum,
                    selected: _selected,
                    enabled: widget.enabled,
                  ),
                ),
              ),
            ),
          ),
          const SizedBox(height: 2),
          Wrap(
            spacing: OrSpacing.x2,
            runSpacing: 2,
            children: [
              Text(
                selected == null
                    ? '${points.length} keyframes · ${widget.humanRange}'
                    : '${selected.at.secondsForDisplay.toStringAsFixed(2)}s · '
                          '${widget.displayValue(selected.value)}',
                key: ValueKey('animation-graph-readout-${widget.fieldKey}'),
                style: TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                ),
              ),
              if (selected != null)
                TextButton(
                  key: ValueKey('animation-graph-remove-${widget.fieldKey}'),
                  onPressed: widget.enabled ? _removeSelected : null,
                  style: TextButton.styleFrom(
                    visualDensity: VisualDensity.compact,
                    padding: const EdgeInsets.symmetric(
                      horizontal: OrSpacing.x1,
                    ),
                    minimumSize: Size.zero,
                  ),
                  child: const Text('Remove point'),
                ),
            ],
          ),
          if (selected != null)
            Wrap(
              spacing: 4,
              runSpacing: 4,
              children: [
                for (final easing in ProjectKeyframeEasing.values)
                  ChoiceChip(
                    key: ValueKey(
                      'animation-graph-easing-${widget.fieldKey}-${easing.wireName}',
                    ),
                    label: Text(_easingName(easing)),
                    selected: selected.easing == easing,
                    onSelected: widget.enabled
                        ? (_) => _setEasing(easing)
                        : null,
                    visualDensity: VisualDensity.compact,
                  ),
              ],
            ),
        ],
      ),
    );
  }
}

String _easingName(ProjectKeyframeEasing easing) => switch (easing) {
  ProjectKeyframeEasing.linear => 'Linear',
  ProjectKeyframeEasing.easeIn => 'Ease in',
  ProjectKeyframeEasing.easeOut => 'Ease out',
  ProjectKeyframeEasing.easeInOut => 'Ease in/out',
  ProjectKeyframeEasing.easeOutBack => 'Overshoot',
  ProjectKeyframeEasing.easeOutBounce => 'Bounce',
  ProjectKeyframeEasing.constant => 'Hold',
};

/// Mirrors `or_core::KeyframeEasing::shape`, in the same cubic/back/bounce form.
double keyframeEasingShape(ProjectKeyframeEasing easing, double t) {
  final clamped = t.clamp(0.0, 1.0);
  return switch (easing) {
    ProjectKeyframeEasing.linear => clamped,
    ProjectKeyframeEasing.easeIn => clamped * clamped * clamped,
    ProjectKeyframeEasing.easeOut => 1.0 - _pow3(1.0 - clamped),
    ProjectKeyframeEasing.easeInOut =>
      clamped < 0.5
          ? 4.0 * clamped * clamped * clamped
          : 1.0 - _pow3(-2.0 * clamped + 2.0) / 2.0,
    ProjectKeyframeEasing.easeOutBack =>
      1.0 +
          2.70158 * _pow3(clamped - 1.0) +
          1.70158 * (clamped - 1.0) * (clamped - 1.0),
    ProjectKeyframeEasing.constant => clamped >= 1.0 ? 1.0 : 0.0,
    ProjectKeyframeEasing.easeOutBounce => _bounce(clamped),
  };
}

double _pow3(double value) => value * value * value;

double _bounce(double t) {
  const n1 = 7.5625;
  const d1 = 2.75;
  if (t < 1.0 / d1) {
    return n1 * t * t;
  }
  if (t < 2.0 / d1) {
    final shifted = t - 1.5 / d1;
    return n1 * shifted * shifted + 0.75;
  }
  if (t < 2.5 / d1) {
    final shifted = t - 2.25 / d1;
    return n1 * shifted * shifted + 0.9375;
  }
  final shifted = t - 2.625 / d1;
  return n1 * shifted * shifted + 0.984375;
}

/// The channel's value at a clip-relative time, matching the engine sampler.
int keyframeTrackValue(
  List<ProjectKeyframe> points,
  double seconds, {
  required int fallback,
}) {
  if (points.isEmpty) return fallback;
  if (seconds <= points.first.at.secondsForDisplay) return points.first.value;
  if (seconds >= points.last.at.secondsForDisplay) return points.last.value;
  for (var i = 0; i + 1 < points.length; i++) {
    final left = points[i];
    final right = points[i + 1];
    final start = left.at.secondsForDisplay;
    final end = right.at.secondsForDisplay;
    if (seconds < end) {
      final span = end - start;
      if (span <= 0) return left.value;
      final t = ((seconds - start) / span).clamp(0.0, 1.0);
      final shaped = keyframeEasingShape(left.easing, t);
      return (left.value + (right.value - left.value) * shaped).round();
    }
  }
  return points.last.value;
}

class _GraphPainter extends CustomPainter {
  _GraphPainter({
    required this.points,
    required this.clipSeconds,
    required this.playheadSeconds,
    required this.minimum,
    required this.maximum,
    required this.selected,
    required this.enabled,
  });

  final List<ProjectKeyframe> points;
  final double clipSeconds;
  final double playheadSeconds;
  final int minimum;
  final int maximum;
  final int? selected;
  final bool enabled;

  double _x(double seconds) =>
      (seconds.clamp(0.0, clipSeconds) / clipSeconds) * size.width;

  double _y(int value) {
    final range = maximum - minimum;
    final normalised = range == 0 ? 0.5 : (value - minimum) / range;
    return (1.0 - normalised.clamp(0.0, 1.0)) * size.height;
  }

  Size size = Size.zero;

  @override
  void paint(Canvas canvas, Size canvasSize) {
    size = canvasSize;
    canvas.drawRect(
      Offset.zero & canvasSize,
      Paint()..color = OrColors.backgroundRecessed,
    );
    final grid = Paint()
      ..color = OrColors.border
      ..strokeWidth = 1;
    for (var step = 1; step < 4; step++) {
      final y = canvasSize.height * step / 4;
      canvas.drawLine(Offset(0, y), Offset(canvasSize.width, y), grid);
    }
    // Playhead: where a new keyframe would land.
    final playheadX = _x(playheadSeconds);
    canvas.drawLine(
      Offset(playheadX, 0),
      Offset(playheadX, canvasSize.height),
      Paint()
        ..color = OrColors.selection.withValues(alpha: 0.6)
        ..strokeWidth = 1,
    );
    if (points.isEmpty) return;
    final fallback = points.first.value;
    final path = Path();
    for (var x = 0; x <= canvasSize.width.round(); x++) {
      final seconds = canvasSize.width == 0
          ? 0.0
          : x / canvasSize.width * clipSeconds;
      final value = keyframeTrackValue(points, seconds, fallback: fallback);
      final y = _y(value);
      if (x == 0) {
        path.moveTo(x.toDouble(), y);
      } else {
        path.lineTo(x.toDouble(), y);
      }
    }
    canvas.drawPath(
      path,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.6
        ..color = enabled ? OrColors.selection : OrColors.textMuted,
    );
    for (var i = 0; i < points.length; i++) {
      final point = points[i];
      final centre = Offset(_x(point.at.secondsForDisplay), _y(point.value));
      canvas.drawCircle(
        centre,
        i == selected ? 5 : 3.5,
        Paint()
          ..color = i == selected
              ? OrColors.selection
              : (enabled ? OrColors.text : OrColors.textMuted),
      );
    }
  }

  @override
  bool shouldRepaint(_GraphPainter oldDelegate) =>
      oldDelegate.points != points ||
      oldDelegate.clipSeconds != clipSeconds ||
      oldDelegate.playheadSeconds != playheadSeconds ||
      oldDelegate.minimum != minimum ||
      oldDelegate.maximum != maximum ||
      oldDelegate.selected != selected ||
      oldDelegate.enabled != enabled;
}
