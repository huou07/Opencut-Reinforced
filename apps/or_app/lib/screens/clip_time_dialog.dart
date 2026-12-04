import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../project/project_gateway.dart';

/// Asks where a clip should start, in SECONDS.
///
/// A rational is the project's time, not a person's. Asking for `numerator` and
/// `denominator` fields would make everyone who wants "three and a half seconds" do division
/// at the door; asking for seconds and answering an exact rational composed of the typed
/// thousandths is the same trick a frame rate control uses. Two decimals is a hundredth of a
/// second, which is finer than a frame at every rate the engine accepts.
///
/// The answer is `null` when the person backed out, so cancelling is distinct from typing 0.
class ClipTimeDialog extends StatefulWidget {
  const ClipTimeDialog({super.key, required this.initial});

  /// What the field starts with, so asking twice does not lose the value.
  final ProjectRationalTime initial;

  /// The dialog's own reading of the initial time, in seconds.
  static String initialSecondsText(ProjectRationalTime time) {
    final denominator = BigInt.from(time.denominator);
    // Thousandths, rounded DOWN: a value the field cannot show exactly must not be shown as
    // a bigger number than it is, because the person would confirm a move they did not ask
    // for.
    final thousandths = (time.numerator * BigInt.from(1000)) ~/ denominator;
    final whole = thousandths ~/ BigInt.from(1000);
    final fraction = (thousandths % BigInt.from(1000)).abs().toInt();
    if (fraction == 0) return '$whole';
    return '$whole.${fraction.toString().padLeft(3, '0').replaceFirst(RegExp(r'0+$'), '')}';
  }

  /// Parses seconds into an exact rational, or `null` when the text is not a time.
  ///
  /// Thousandths not hundredths: the field shows at most three decimals, and a value with
  /// fewer is exact at a thousandth.
  static ProjectRationalTime? parseSeconds(String text) {
    final trimmed = text.trim();
    if (trimmed.isEmpty) return null;
    final match = RegExp(r'^(-?)(\d+)(?:\.(\d{1,3}))?$').firstMatch(trimmed);
    if (match == null) return null;
    final negative = match.group(1) == '-';
    final whole = BigInt.parse(match.group(2)!);
    final fractionText = match.group(3) ?? '';
    final padded = fractionText.padRight(3, '0');
    final thousandths = whole * BigInt.from(1000) + BigInt.parse(padded);
    if (thousandths == BigInt.zero) {
      return ProjectRationalTime(BigInt.zero, 1);
    }
    final signed = negative ? -thousandths : thousandths;
    // Reduced through `add`, which is the class's own reducer: there is no public
    // `reduced()`, and a numerator of 1500 over 1000 must not reach the engine as a value
    // whose canonical form differs from what a person typed.
    return ProjectRationalTime(
      BigInt.zero,
      1,
    ).add(ProjectRationalTime(signed, 1000));
  }

  @override
  State<ClipTimeDialog> createState() => _ClipTimeDialogState();
}

class _ClipTimeDialogState extends State<ClipTimeDialog> {
  late final TextEditingController _controller = TextEditingController(
    text: ClipTimeDialog.initialSecondsText(widget.initial),
  );

  /// Why the typed text is not a time, or `null` when it is.
  String? _error;

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  void _submit() {
    final time = ClipTimeDialog.parseSeconds(_controller.text);
    if (time == null) {
      setState(() => _error = 'A time is a number of seconds, like 2 or 1.5.');
      return;
    }
    if (time.numerator.isNegative) {
      setState(() => _error = 'A clip cannot start before the sequence does.');
      return;
    }
    Navigator.of(context).pop(time);
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const Text('Move clip'),
      content: TextField(
        key: const ValueKey('clip-time-field'),
        controller: _controller,
        autofocus: true,
        keyboardType: const TextInputType.numberWithOptions(decimal: true),
        inputFormatters: [
          FilteringTextInputFormatter.allow(RegExp(r'[0-9.\-]')),
        ],
        decoration: InputDecoration(
          labelText: 'Start, in seconds',
          hintText: 'e.g. 2 or 1.5',
          errorText: _error,
        ),
        onChanged: (_) {
          if (_error != null) setState(() => _error = null);
        },
        onSubmitted: (_) => _submit(),
      ),
      actions: [
        TextButton(
          key: const ValueKey('clip-time-cancel'),
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        FilledButton(
          key: const ValueKey('clip-time-confirm'),
          onPressed: _submit,
          child: const Text('Move'),
        ),
      ],
    );
  }
}
