import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_typography.dart';

/// One point of a gain or pan curve: seconds from the clip start, and a value in
/// the parameter's own unit.
class AutomationPoint {
  const AutomationPoint(this.seconds, this.value);

  final double seconds;
  final int value;

  @override
  bool operator ==(Object other) =>
      other is AutomationPoint &&
      other.seconds == seconds &&
      other.value == value;

  @override
  int get hashCode => Object.hash(seconds, value);

  @override
  String toString() => '${seconds}s: $value';
}

/// Reads the `seconds:value` text the engine stores.
///
/// Malformed pairs are dropped rather than repaired: this is the same text the
/// command line writes, and inventing a point the person did not type would put a
/// shape in the file that they never drew. An unreadable curve becomes the flat
/// line it would have been before automation existed.
List<AutomationPoint> parseAutomationPoints(String text) {
  final points = <AutomationPoint>[];
  for (final pair in text.split(',')) {
    final trimmed = pair.trim();
    if (trimmed.isEmpty) continue;
    final colon = trimmed.indexOf(':');
    if (colon <= 0) continue;
    final seconds = double.tryParse(trimmed.substring(0, colon).trim());
    final value = int.tryParse(trimmed.substring(colon + 1).trim());
    if (seconds == null || value == null || !seconds.isFinite || seconds < 0) {
      continue;
    }
    points.add(AutomationPoint(seconds, value));
  }
  points.sort((left, right) => left.seconds.compareTo(right.seconds));
  // Two points at one instant have no single value there; keep the first, which is
  // the one the engine's parser would also refuse.
  final unique = <AutomationPoint>[];
  for (final point in points) {
    if (unique.isNotEmpty && unique.last.seconds == point.seconds) continue;
    unique.add(point);
  }
  return unique;
}

/// Writes the text form, at the precision the seconds actually need.
String formatAutomationPoints(List<AutomationPoint> points) {
  final parts = <String>[];
  for (final point in points) {
    var seconds = point.seconds.toStringAsFixed(3);
    if (seconds.contains('.')) {
      seconds = seconds.replaceFirst(RegExp(r'0+$'), '');
      if (seconds.endsWith('.')) {
        seconds = seconds.substring(0, seconds.length - 1);
      }
    }
    parts.add('$seconds:${point.value}');
  }
  return parts.join(',');
}

/// A draggable curve for one audio parameter.
///
/// The horizontal axis is time inside the clip and the vertical axis is the
/// parameter's own range, so a gain curve reads as a level and a pan curve reads
/// as a position. Dragging a handle moves both; pressing the line adds a handle
/// where the finger landed and drags it in the same gesture.
class AutomationEditor extends StatefulWidget {
  const AutomationEditor({
    super.key,
    required this.points,
    required this.onChanged,
    required this.fieldKey,
    required this.clipSeconds,
    required this.minimum,
    required this.maximum,
    this.width = 240,
    this.height = 120,
    this.enabled = true,
    this.label = '',
  });

  /// The handles, sorted by time. An empty list is a flat line at the neutral
  /// value, which is what "no automation" means.
  final List<AutomationPoint> points;
  final ValueChanged<List<AutomationPoint>> onChanged;

  /// Which field this graph edits, used in its keys so two graphs on one panel
  /// are two distinguishable widgets to a person, a test and an assistive
  /// technology.
  final String fieldKey;

  /// The clip's length, so the axis is the clip's own time.
  final double clipSeconds;
  final int minimum;
  final int maximum;
  final double width;
  final double height;
  final bool enabled;
  final String label;

  static const double _handleRadius = 5;

  @override
  State<AutomationEditor> createState() => _AutomationEditorState();
}

class _AutomationEditorState extends State<AutomationEditor> {
  /// The list this gesture edits.
  ///
  /// A pointer move can arrive before the parent has rebuilt with the points the
  /// previous move produced, so a drag that read `widget.points` each time would
  /// write back the list from before the press — losing the handle the press
  /// created. Seeding once per gesture makes one gesture one statement regardless
  /// of how the frames fall.
  List<AutomationPoint>? _working;

  List<AutomationPoint> get _points => _working ?? widget.points;

  @override
  Widget build(BuildContext context) {
    return SizedBox(
      width: widget.width,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          // The header wraps instead of growing: this control's width is the
          // graph's width (a `Column` would stretch it), so a row of a label, a
          // count and a button cannot ask for more room. A `Spacer` takes what is
          // LEFT after the two bare texts and the button, and at a 200 % text
          // setting there is nothing left — measured 2026-12-07 at 304 px wide,
          // `A RenderFlex overflowed by 55 pixels on the right.`
          Wrap(
            spacing: 8,
            runSpacing: 4,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              Text(
                widget.label,
                style: OrType.metadata.copyWith(color: OrColors.textMuted),
              ),
              Text(
                widget.points.isEmpty ? 'flat' : '${widget.points.length} pts',
                key: ValueKey('automation-count-${widget.fieldKey}'),
                style: OrType.metadataCompact.copyWith(
                  color: OrColors.textMuted,
                ),
              ),
              if (widget.points.isNotEmpty)
                TextButton(
                  key: ValueKey('automation-clear-${widget.fieldKey}'),
                  onPressed: widget.enabled
                      ? () => widget.onChanged(const [])
                      : null,
                  child: const Text('Clear'),
                ),
            ],
          ),
          SizedBox(
            height: widget.height,
            child: Listener(
              onPointerDown: (event) => _pointer(event, start: true),
              onPointerMove: (event) => _pointer(event, start: false),
              onPointerUp: (_) => _working = null,
              onPointerCancel: (_) => _working = null,
              child: CustomPaint(
                key: ValueKey('automation-graph-${widget.fieldKey}'),
                size: Size(widget.width, widget.height),
                painter: _AutomationPainter(
                  points: _points,
                  seconds: widget.clipSeconds,
                  minimum: widget.minimum,
                  maximum: widget.maximum,
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }

  void _pointer(PointerEvent event, {required bool start}) {
    if (!widget.enabled) return;
    final local = event.localPosition;
    final seconds = (local.dx / widget.width * widget.clipSeconds).clamp(
      0.0,
      widget.clipSeconds,
    );
    final normalised = 1.0 - (local.dy / widget.height).clamp(0.0, 1.0);
    final value =
        (widget.minimum + normalised * (widget.maximum - widget.minimum))
            .round();

    if (start) {
      _working = List.of(widget.points);
      // A press on a handle grabs it; a press anywhere else adds one, so the two
      // gestures a person expects both work without a modifier.
      final grabbed = _nearest(local);
      if (grabbed == null) {
        _working!.add(AutomationPoint(seconds, value));
        _working!.sort((left, right) => left.seconds.compareTo(right.seconds));
      }
      widget.onChanged(List.of(_working!));
      return;
    }
    if (_working == null) return;
    final index = _nearest(local);
    if (index != null) {
      _working![index] = AutomationPoint(seconds, value);
      _working!.sort((left, right) => left.seconds.compareTo(right.seconds));
      widget.onChanged(List.of(_working!));
    }
  }

  int? _nearest(Offset position) {
    if (_points.isEmpty) return null;
    var best = 0;
    var bestDistance = double.infinity;
    for (var index = 0; index < _points.length; index++) {
      final point = _points[index];
      final dx = point.seconds / widget.clipSeconds * widget.width;
      final normalised =
          (point.value - widget.minimum) / (widget.maximum - widget.minimum);
      final dy = (1.0 - normalised) * widget.height;
      final distance = (Offset(dx, dy) - position).distance;
      if (distance < bestDistance) {
        bestDistance = distance;
        best = index;
      }
    }
    // A press more than 24 px from every handle adds a new one rather than
    // dragging the nearest handle across the panel, which would destroy a point
    // the person did not mean to touch.
    return bestDistance <= 24 ? best : null;
  }
}

class _AutomationPainter extends CustomPainter {
  _AutomationPainter({
    required this.points,
    required this.seconds,
    required this.minimum,
    required this.maximum,
  });

  final List<AutomationPoint> points;
  final double seconds;
  final int minimum;
  final int maximum;

  double _x(double at) => seconds == 0 ? 0 : at / seconds * size.width;
  double _y(int value) {
    final normalised = (value - minimum) / (maximum - minimum);
    return (1.0 - normalised) * size.height;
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
    final neutral = _y((minimum + maximum) ~/ 2);
    canvas.drawLine(
      Offset(0, neutral),
      Offset(canvasSize.width, neutral),
      Paint()
        ..color = OrColors.borderStrong
        ..strokeWidth = 1,
    );

    final line = Path();
    if (points.isEmpty) {
      line.moveTo(0, neutral);
      line.lineTo(canvasSize.width, neutral);
    } else {
      line.moveTo(0, _y(points.first.value));
      line.lineTo(_x(points.first.seconds), _y(points.first.value));
      for (var index = 1; index < points.length; index++) {
        line.lineTo(_x(points[index].seconds), _y(points[index].value));
      }
      line.lineTo(canvasSize.width, _y(points.last.value));
    }
    canvas.drawPath(
      line,
      Paint()
        ..color = OrColors.selection
        ..strokeWidth = 2
        ..style = PaintingStyle.stroke,
    );

    final handle = Paint()..color = OrColors.text;
    for (final point in points) {
      canvas.drawCircle(
        Offset(_x(point.seconds), _y(point.value)),
        AutomationEditor._handleRadius,
        handle,
      );
    }
  }

  @override
  bool shouldRepaint(_AutomationPainter oldDelegate) =>
      oldDelegate.points != points ||
      oldDelegate.seconds != seconds ||
      oldDelegate.minimum != minimum ||
      oldDelegate.maximum != maximum;
}
