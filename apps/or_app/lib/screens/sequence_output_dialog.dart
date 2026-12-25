import 'package:flutter/material.dart';

/// What a sequence is drawn at: its canvas, its frame rate and its shutter.
///
/// These are the three values the nested programme reads when a compound clip is drawn, so
/// they are the three a person can state. They live in one dialog rather than three corners
/// of the panel because they answer one question — "what is this shot?" — and a sequence
/// whose rate and shape disagree with its contents is a mistake a person makes once, looking
/// at all three at the same time.
///
/// Blank means "leave it alone" for every field: a person who came to change the shutter
/// should not have to restate the frame rate to keep it, and the engine already reads an
/// absent half as "no change". A HALF-stated canvas or rate is refused by the DIALOG rather
/// than by the engine, because the engine's sentence ("the arguments are invalid") is a worse
/// answer than a field that will not let you submit.
class SequenceOutputDialog extends StatefulWidget {
  const SequenceOutputDialog({
    super.key,
    required this.width,
    required this.height,
    required this.rateNumerator,
    required this.rateDenominator,
    required this.shutterBasisPoints,
  });

  final int? width;
  final int? height;
  final int? rateNumerator;
  final int? rateDenominator;
  final int? shutterBasisPoints;

  @override
  State<SequenceOutputDialog> createState() => _SequenceOutputDialogState();
}

/// The shutter angle a sequence's own number states, in degrees.
///
/// One conversion, in one place, because there were two and they disagreed: this
/// file multiplies by `360 / 10_000` (360 degrees IS one frame interval) while the
/// contents panel divided by a hundred, so a 180 degree shutter — 5 000
/// ten-thousandths — was drawn as "50.0° shutter" on the panel a person opens to
/// find out what shape their shot is.
double shutterDegreesOf(int basisPoints) => basisPoints * 360 / 10000;

/// The same angle as a person reads it, one decimal place.
String shutterAngleLabel(int basisPoints) =>
    '${shutterDegreesOf(basisPoints).toStringAsFixed(1)}°';

/// What the dialog answered. Absent means "leave it alone" for that value.
class SequenceOutputAnswer {
  const SequenceOutputAnswer({
    this.width,
    this.height,
    this.rateNumerator,
    this.rateDenominator,
    this.shutterBasisPoints,
  });

  final int? width;
  final int? height;
  final int? rateNumerator;
  final int? rateDenominator;
  final int? shutterBasisPoints;

  bool get isEmpty =>
      width == null &&
      height == null &&
      rateNumerator == null &&
      shutterBasisPoints == null;
}

class _SequenceOutputDialogState extends State<SequenceOutputDialog> {
  late final TextEditingController _width = TextEditingController(
    text: widget.width?.toString() ?? '',
  );
  late final TextEditingController _height = TextEditingController(
    text: widget.height?.toString() ?? '',
  );
  late final TextEditingController _rate = TextEditingController(
    text: widget.rateNumerator == null || widget.rateDenominator == null
        ? ''
        : '${widget.rateNumerator}/${widget.rateDenominator}',
  );
  late final TextEditingController _shutter = TextEditingController(
    text: widget.shutterBasisPoints == null || widget.shutterBasisPoints == 0
        ? '0'
        // Ten-thousandths of a frame interval to degrees: 360 degrees IS one interval, so
        // the conversion is a ratio rather than a shift. Dividing by a hundred is what this
        // line did first, and it showed a 180 degree shutter as "50.0".
        : _degreesOf(widget.shutterBasisPoints!).toStringAsFixed(1),
  );

  @override
  void dispose() {
    _width.dispose();
    _height.dispose();
    _rate.dispose();
    _shutter.dispose();
    super.dispose();
  }

  /// A number a field states, or null when it states nothing.
  static int? _number(String text) =>
      text.trim().isEmpty ? null : int.tryParse(text.trim());

  /// A rate `NUM/DEN` the field states, or null when it states nothing.
  static (int, int)? _rateOf(String text) {
    final trimmed = text.trim();
    if (trimmed.isEmpty) return null;
    final parts = trimmed.split('/');
    if (parts.length != 2) return null;
    final numerator = int.tryParse(parts[0].trim());
    final denominator = int.tryParse(parts[1].trim());
    if (numerator == null || denominator == null) return null;
    if (numerator <= 0 || denominator <= 0) return null;
    return (numerator, denominator);
  }

  /// The shutter an angle, from the engine's ten-thousandths of a frame interval.
  static double _degreesOf(int basisPoints) => shutterDegreesOf(basisPoints);

  /// A shutter stated in DEGREES, converted to ten-thousandths of a frame.
  ///
  /// Degrees because that is what a person says ("a 180 degree shutter") and what every
  /// camera viewfinder shows; the engine's number is a fraction of the frame interval, and
  /// 360 degrees IS one interval, so the conversion is `degrees * 10_000 / 360`.
  static int? _shutterOf(String text) {
    final trimmed = text.trim();
    if (trimmed.isEmpty) return 0;
    final degrees = double.tryParse(trimmed);
    if (degrees == null || degrees < 0 || degrees > 360) return null;
    return (degrees * 10000 / 360).round();
  }

  /// Why the fields cannot be submitted, or null when they can.
  String? get _problem {
    final width = _number(_width.text);
    final height = _number(_height.text);
    if ((width == null) != (height == null)) {
      return 'A canvas needs both a width and a height.';
    }
    if ((width ?? 1) <= 0 || (height ?? 1) <= 0) {
      return 'A canvas needs two numbers above zero.';
    }
    if (_rate.text.trim().isNotEmpty && _rateOf(_rate.text) == null) {
      return 'A frame rate is NUM/DEN, like 24/1.';
    }
    if (_shutterOf(_shutter.text) == null) {
      return 'A shutter is an angle from 0 to 360.';
    }
    return null;
  }

  void _submit() {
    if (_problem != null) return;
    final rate = _rateOf(_rate.text);
    Navigator.of(context).pop(
      SequenceOutputAnswer(
        width: _number(_width.text),
        height: _number(_height.text),
        rateNumerator: rate?.$1,
        rateDenominator: rate?.$2,
        shutterBasisPoints: _shutterOf(_shutter.text),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final problem = _problem;
    return AlertDialog(
      scrollable: true,
      key: const ValueKey('sequence-output-dialog'),
      title: const Text('Sequence output'),
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              Expanded(
                child: TextField(
                  key: const ValueKey('sequence-output-width'),
                  controller: _width,
                  decoration: const InputDecoration(labelText: 'Canvas width'),
                  keyboardType: TextInputType.number,
                  onChanged: (_) => setState(() {}),
                ),
              ),
              const SizedBox(width: 12),
              Expanded(
                child: TextField(
                  key: const ValueKey('sequence-output-height'),
                  controller: _height,
                  decoration: const InputDecoration(labelText: 'Canvas height'),
                  keyboardType: TextInputType.number,
                  onChanged: (_) => setState(() {}),
                ),
              ),
            ],
          ),
          const SizedBox(height: 12),
          TextField(
            key: const ValueKey('sequence-output-rate'),
            controller: _rate,
            decoration: const InputDecoration(
              labelText: 'Frame rate',
              hintText: '24/1',
            ),
            onChanged: (_) => setState(() {}),
            onSubmitted: (_) => _submit(),
          ),
          const SizedBox(height: 12),
          TextField(
            key: const ValueKey('sequence-output-shutter'),
            controller: _shutter,
            decoration: const InputDecoration(
              labelText: 'Shutter angle',
              hintText: '0 is closed, 180 blurs like a film camera',
              suffixText: '°',
            ),
            keyboardType: TextInputType.number,
            onChanged: (_) => setState(() {}),
            onSubmitted: (_) => _submit(),
          ),
          if (problem != null) ...[
            const SizedBox(height: 12),
            Text(
              problem,
              key: const ValueKey('sequence-output-problem'),
              style: TextStyle(
                color: Theme.of(context).colorScheme.error,
                fontSize: 12,
              ),
            ),
          ],
        ],
      ),
      actions: [
        TextButton(
          key: const ValueKey('sequence-output-cancel'),
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        FilledButton(
          key: const ValueKey('sequence-output-apply'),
          onPressed: problem == null ? _submit : null,
          child: const Text('Apply'),
        ),
      ],
    );
  }
}
