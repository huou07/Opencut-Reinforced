import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';

/// One handle of a tone curve: the level that goes in and the level that comes
/// out.
///
/// A local value type rather than the wire type, because the panel keeps curves
/// as the `input:output` text a person types and a script emits. The editor is
/// the second way to write that text, not a second place to store it — so it
/// reads points and answers points, and one conversion site turns either form
/// into the string the engine stores.
class ProjectCurvePoint {
  const ProjectCurvePoint({required this.input, required this.output});

  final int input;
  final int output;

  @override
  bool operator ==(Object other) =>
      other is ProjectCurvePoint &&
      other.input == input &&
      other.output == output;

  @override
  int get hashCode => Object.hash(input, output);

  @override
  String toString() => '$input:$output';
}

/// Parses `0:0,128:150,255:255` into points, tolerating spaces.
///
/// Empty text is the identity — two points on the diagonal — because that is
/// what an untouched curve means everywhere else in the engine.
List<ProjectCurvePoint> parseCurvePoints(String text) {
  final points = <ProjectCurvePoint>[];
  for (final pair in text.split(',')) {
    final trimmed = pair.trim();
    if (trimmed.isEmpty) continue;
    final parts = trimmed.split(':');
    if (parts.length != 2) continue;
    final input = int.tryParse(parts[0].trim());
    final output = int.tryParse(parts[1].trim());
    if (input == null || output == null) continue;
    if (input < 0 || input > 255 || output < 0 || output > 255) continue;
    points.add(ProjectCurvePoint(input: input, output: output));
  }
  if (points.length < 2) {
    return const [
      ProjectCurvePoint(input: 0, output: 0),
      ProjectCurvePoint(input: 255, output: 255),
    ];
  }
  points.sort((left, right) => left.input.compareTo(right.input));
  return points;
}

/// Writes points back as the text the engine stores.
String formatCurvePoints(List<ProjectCurvePoint> points) =>
    points.map((point) => '${point.input}:${point.output}').join(',');

/// Whether a curve is the diagonal, in which case the engine wants it absent.
bool curvePointsAreIdentity(List<ProjectCurvePoint> points) {
  for (final point in points) {
    if (point.input != point.output) return false;
  }
  return points.length == 2 || _samplesAreDiagonal(points);
}

bool _samplesAreDiagonal(List<ProjectCurvePoint> points) {
  for (var level = 0; level <= 255; level++) {
    if (_CurvePainter.sample(points, level) != level) return false;
  }
  return true;
}

/// A tone curve as a shape a person can drag.
///
/// The inspector's text field is the storage form — `0:0,128:150,255:255` — and
/// it stays, because a curve a script writes has to be typed or pasted somewhere.
/// But a curve is a shape, and asking somebody to express a shape as a list of
/// numbers is asking them to do the interpolator's job. The editor draws the same
/// curve the renderer draws (both sample by input level, so the picture and the
/// graph cannot disagree), and a drag writes the points back through the same
/// validation the field uses.
///
/// The curve is drawn from 0 to 255 on both axes with no gridlines, because the
/// diagonal is the only reference a grader reads: everything above it is lifted
/// and everything below is crushed, which the diagonal states on its own.
class CurveEditor extends StatefulWidget {
  const CurveEditor({
    super.key,
    required this.points,
    required this.onChanged,
    this.fieldKey,
    this.width = 240,
    this.height = 160,
    this.enabled = true,
  });

  /// The curve's handles, at least two, sorted by input.
  final List<ProjectCurvePoint> points;

  /// Called with the new points after a drag, already sorted and clamped.
  final ValueChanged<List<ProjectCurvePoint>> onChanged;

  /// Which field this graph edits, used in its keys so four graphs on one panel
  /// are four distinguishable widgets to a person, a test and an assistive
  /// technology — a duplicate key means the first one wins, and a journey would
  /// drag the master curve while naming the blue one.
  final String? fieldKey;

  final double width;
  final double height;
  final bool enabled;

  @override
  State<CurveEditor> createState() => _CurveEditorState();
}

class _CurveEditorState extends State<CurveEditor> {
  /// Which handle the current gesture holds, or null when it is not dragging.
  int? _dragging;

  /// The points this gesture is shaping.
  ///
  /// A drag is a continuous adjustment, so it must not read `widget.points`
  /// between events: that list only becomes this gesture's list on the next
  /// frame, and a press that adds a handle then moves would read the *old* two
  /// points and write them back over the handle it just created. Measured before
  /// this existed: a press-and-drag on an untouched curve ended with two points
  /// and the added handle gone. The working copy is what makes one gesture one
  /// statement regardless of how the frames fall.
  List<ProjectCurvePoint>? _working;

  List<ProjectCurvePoint> get _points => _working ?? widget.points;

  /// Where the last sampled curve left each level, so the painter and the
  /// gesture agree about what the handle is attached to.
  Offset _toLocal(ProjectCurvePoint point) => Offset(
    point.input / 255 * widget.width,
    widget.height - point.output / 255 * widget.height,
  );

  ProjectCurvePoint _fromLocal(Offset local) => ProjectCurvePoint(
    input: (local.dx / widget.width * 255).round().clamp(0, 255),
    output: ((widget.height - local.dy) / widget.height * 255).round().clamp(
      0,
      255,
    ),
  );

  int? _handleNear(Offset position) {
    final points = _points;
    for (var index = 0; index < points.length; index++) {
      if ((_toLocal(points[index]) - position).distance <= 12) {
        return index;
      }
    }
    return null;
  }

  /// Applies a drag, keeping the points a function.
  ///
  /// A curve may not hold two handles at one input, so a handle is squeezed
  /// between its neighbours rather than allowed to pass them. Letting it pass
  /// would produce a list the validator refuses, and a drag that silently does
  /// nothing feels broken: clamping is the honest behaviour and it is what the
  /// person meant by dragging toward the neighbour.
  void _dragTo(Offset local) {
    final index = _dragging;
    if (index == null) return;
    final moved = _fromLocal(local);
    final points = [..._points];
    final lower = index == 0 ? 0 : points[index - 1].input + 1;
    final upper = index == points.length - 1
        ? 255
        : points[index + 1].input - 1;
    points[index] = ProjectCurvePoint(
      input: moved.input.clamp(lower, upper),
      output: moved.output,
    );
    _working = points;
    widget.onChanged(points);
  }

  /// Adds a handle at [local] and answers its index in the list that was sent,
  /// or null when nothing was added.
  ///
  /// The index is computed here rather than by searching `widget.points`
  /// afterwards, because the parent rebuilds from `onChanged` and until it does
  /// `widget.points` is still the old list — a search would answer null and the
  /// press that created a handle would not be able to drag it.
  void _endGesture() {
    setState(() {
      _dragging = null;
      // The parent has taken the last list it was given, so the working copy has
      // done its job; keeping it would hide a later change made from outside.
      _working = null;
    });
  }

  int? _addHandle(Offset local) {
    final added = _fromLocal(local);
    final points = [..._points, added]
      ..sort((left, right) => left.input.compareTo(right.input));
    // A press that lands on an existing input would make the list invalid, so it
    // is treated as a grab of that handle instead of a new one.
    if (points.where((point) => point.input == added.input).length > 1) {
      return null;
    }
    if (points.length > 16) return null;
    _working = points;
    widget.onChanged(points);
    return points.indexWhere(
      (point) => point.input == added.input && point.output == added.output,
    );
  }

  @override
  Widget build(BuildContext context) {
    return SizedBox(
      key: ValueKey(
        'inspector-curve-editor${widget.fieldKey == null ? '' : '-${widget.fieldKey}'}',
      ),
      // The whole control is as wide as the graph, not as wide as the panel.
      // A `Column` stretches to its parent's cross-axis width, so a control that
      // looked 240 px wide had a 304 px hit box: a press at the middle of it read
      // as level 162 instead of 128, and a person aiming at the drawn curve would
      // have missed it. Fixing the box is what makes the picture and the pointer
      // agree.
      width: widget.width,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          Align(
            alignment: Alignment.centerLeft,
            child: SizedBox(
              width: widget.width,
              height: widget.height,
              child: Listener(
                // The graph carries its own key because a gesture has to land on
                // the graph, not on the control: the control also holds the point
                // count and the Straighten button, so its centre is below the
                // curve's middle and a press there would read a different level
                // than the picture shows.
                key: ValueKey(
                  'inspector-curve-graph${widget.fieldKey == null ? '' : '-${widget.fieldKey}'}',
                ),
                behavior: HitTestBehavior.opaque,
                // Raw pointer events rather than a gesture: this graph lives
                // inside the inspector's scroll view, and a vertical pan is
                // claimed by the scroll recogniser before the curve ever sees it
                // — the same defect the wheel pad had. A listener sees the
                // pointer regardless of who wins the arena, so a drag inside the
                // graph always shapes the curve.
                onPointerDown: widget.enabled
                    ? (event) {
                        _working = [...widget.points];
                        final nearest = _handleNear(event.localPosition);
                        if (nearest != null) {
                          setState(() => _dragging = nearest);
                          return;
                        }
                        // Pressing off a handle adds one there, so a person can
                        // grab the curve anywhere rather than finding a dot first.
                        final added = _addHandle(event.localPosition);
                        setState(() => _dragging = added);
                      }
                    : null,
                onPointerMove: widget.enabled
                    ? (event) => _dragTo(event.localPosition)
                    : null,
                onPointerUp: widget.enabled ? (_) => _endGesture() : null,
                onPointerCancel: widget.enabled ? (_) => _endGesture() : null,
                child: CustomPaint(
                  size: Size(widget.width, widget.height),
                  painter: _CurvePainter(
                    points: _points,
                    dragging: _dragging,
                    enabled: widget.enabled,
                  ),
                ),
              ),
            ),
          ),
          const SizedBox(height: OrSpacing.x1),
          // The footer lives inside the control's FIXED width, so it wraps
          // rather than growing: a row with a `Spacer` cannot give space back to
          // either a `Text` or a `TextButton`, and at a 200 % text setting the
          // count and `Straighten` needed 289 px in the 240 px box — measured
          // 2026-12-07 in the inspector at 304 px wide, `A RenderFlex overflowed
          // by 49 pixels on the right.`, four times, once per curve graph.
          Wrap(
            spacing: OrSpacing.x2,
            runSpacing: OrSpacing.x1,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              Text(
                '${_points.length} points',
                key: ValueKey(
                  'inspector-curve-points${widget.fieldKey == null ? '' : '-${widget.fieldKey}'}',
                ),
                style: TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                ),
              ),
              TextButton(
                key: ValueKey(
                  'inspector-curve-remove${widget.fieldKey == null ? '' : '-${widget.fieldKey}'}',
                ),
                onPressed: widget.enabled && _points.length > 2
                    ? () => widget.onChanged([_points.first, _points.last])
                    : null,
                style: TextButton.styleFrom(
                  visualDensity: VisualDensity.compact,
                  padding: const EdgeInsets.symmetric(horizontal: OrSpacing.x1),
                  minimumSize: Size.zero,
                ),
                child: const Text('Straighten'),
              ),
            ],
          ),
        ],
      ),
    );
  }
}

/// Draws the diagonal, the sampled curve and the handles.
///
/// The curve is sampled at every horizontal pixel rather than drawn as spline
/// segments: the engine evaluates a monotone cubic per input level, and a painter
/// that drew the same cubic as Bézier control points would be a second
/// implementation of the same shape, free to drift. Sampling is what makes the
/// graph the renderer's own curve.
abstract final class CurveEditorSampler {
  /// The monotone cubic the engine uses, evaluated for one level.
  ///
  /// This mirrors `or_core::ToneCurve::sample`; it lives in its own class because
  /// the arithmetic is not about drawing — a shape that only exists inside a
  /// `paint` callback cannot be asserted on.
  static int sample(List<ProjectCurvePoint> points, int input) =>
      _CurvePainter.sample(points, input);
}

class _CurvePainter extends CustomPainter {
  const _CurvePainter({
    required this.points,
    required this.dragging,
    required this.enabled,
  });

  final List<ProjectCurvePoint> points;
  final int? dragging;
  final bool enabled;

  /// The monotone cubic the engine uses, evaluated for one level.
  ///
  /// This mirrors `or_core::ToneCurve::sample`: Fritsch–Carlson tangents, flat at
  /// an extremum and otherwise the mean of the neighbouring slopes capped at
  /// three times the smaller. It is duplicated here because Dart cannot call the
  /// Rust sampler per pixel in a paint callback; the journey and the golden lanes
  /// are what keep the two honest, and the editor's own test compares this curve
  /// against the points the field would write.
  static int sample(List<ProjectCurvePoint> points, int input) {
    if (points.isEmpty) return input;
    if (input <= points.first.input) return points.first.output;
    if (input >= points.last.input) return points.last.output;
    final tangents = <double>[];
    for (var index = 0; index < points.length; index++) {
      if (index == 0) {
        final slope =
            (points[1].output - points[0].output) /
            (points[1].input - points[0].input);
        tangents.add(slope);
      } else if (index == points.length - 1) {
        final slope =
            (points[index].output - points[index - 1].output) /
            (points[index].input - points[index - 1].input);
        tangents.add(slope);
      } else {
        final before =
            (points[index].output - points[index - 1].output) /
            (points[index].input - points[index - 1].input);
        final after =
            (points[index + 1].output - points[index].output) /
            (points[index + 1].input - points[index].input);
        if (before * after <= 0) {
          tangents.add(0);
        } else {
          tangents.add((before + after) / 2);
        }
      }
    }
    // Fritsch–Carlson: cap each tangent at three times the smaller neighbouring
    // slope, which is what keeps the interpolant inside the interval.
    for (var index = 0; index < points.length - 1; index++) {
      final width = (points[index + 1].input - points[index].input).toDouble();
      if (width <= 0) continue;
      final delta = (points[index + 1].output - points[index].output) / width;
      if (delta == 0) {
        tangents[index] = 0;
        tangents[index + 1] = 0;
        continue;
      }
      final alpha = tangents[index] / delta;
      final beta = tangents[index + 1] / delta;
      final magnitude = alpha * alpha + beta * beta;
      if (magnitude > 9) {
        final scale = 3 / magnitude;
        tangents[index] = scale * alpha * delta;
        tangents[index + 1] = scale * beta * delta;
      }
    }
    var segment = 0;
    while (segment + 1 < points.length && points[segment + 1].input < input) {
      segment++;
    }
    final x0 = points[segment].input.toDouble();
    final x1 = points[segment + 1].input.toDouble();
    final width = x1 - x0;
    if (width <= 0) return points[segment].output;
    final y0 = points[segment].output.toDouble();
    final y1 = points[segment + 1].output.toDouble();
    final t = (input - x0) / width;
    final t2 = t * t;
    final t3 = t2 * t;
    final value =
        (2 * t3 - 3 * t2 + 1) * y0 +
        (t3 - 2 * t2 + t) * width * tangents[segment] +
        (-2 * t3 + 3 * t2) * y1 +
        (t3 - t2) * width * tangents[segment + 1];
    return value.round().clamp(0, 255);
  }

  @override
  void paint(Canvas canvas, Size size) {
    final frame = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1
      ..color = OrColors.border;
    canvas.drawRect(Offset.zero & size, frame);
    final diagonal = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1
      ..color = OrColors.border.withValues(alpha: 0.7);
    canvas.drawLine(Offset(0, size.height), Offset(size.width, 0), diagonal);
    if (points.isEmpty) return;
    final path = Path();
    for (var x = 0; x <= size.width.round(); x++) {
      final input = (x / size.width * 255).round().clamp(0, 255);
      final output = sample(points, input);
      final y = size.height - output / 255 * size.height;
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
        ..strokeWidth = 1.5
        ..color = enabled ? OrColors.selection : OrColors.textMuted,
    );
    for (var index = 0; index < points.length; index++) {
      final point = points[index];
      final centre = Offset(
        point.input / 255 * size.width,
        size.height - point.output / 255 * size.height,
      );
      canvas.drawCircle(
        centre,
        index == dragging ? 5 : 3.5,
        Paint()..color = enabled ? OrColors.text : OrColors.textMuted,
      );
    }
  }

  @override
  bool shouldRepaint(_CurvePainter oldDelegate) =>
      oldDelegate.points != points ||
      oldDelegate.dragging != dragging ||
      oldDelegate.enabled != enabled;
}
