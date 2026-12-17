import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';

/// The two ends a person picks for a speed ramp.
typedef SpeedRampChoice = ({double start, double end});

const List<double> speedRampRates = [0.25, 0.5, 0.75, 1, 1.25, 1.5, 2, 4];

String _rateLabel(double rate) => '$rate×';

Future<SpeedRampChoice?> showSpeedRampDialog(BuildContext context) {
  return showDialog<SpeedRampChoice>(
    context: context,
    builder: (context) => const _SpeedRampDialog(),
  );
}

class _SpeedRampDialog extends StatefulWidget {
  const _SpeedRampDialog();

  @override
  State<_SpeedRampDialog> createState() => _SpeedRampDialogState();
}

class _SpeedRampDialogState extends State<_SpeedRampDialog> {
  double _start = 1;
  double _end = 2;

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      key: const ValueKey('speed-ramp-dialog'),
      backgroundColor: OrColors.surface,
      title: const Text('Speed ramp'),
      content: SingleChildScrollView(
        child: SizedBox(
          width: 360,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              const Text(
                'The clip is split into four equal pieces and each piece gets the '
                'speed its place on the ramp asks for. Every piece stays an '
                'ordinary clip, so preview and export play it as shown and undo '
                'steps back through the pieces.',
                style: TextStyle(
                  color: OrColors.textMuted,
                  fontSize: 12,
                  height: 1.4,
                ),
              ),
              const SizedBox(height: OrSpacing.x4),
              DropdownButtonFormField<double>(
                key: const ValueKey('speed-ramp-start'),
                initialValue: _start,
                decoration: const InputDecoration(
                  labelText: 'Start speed',
                  isDense: true,
                ),
                items: [
                  for (final rate in speedRampRates)
                    DropdownMenuItem(
                      value: rate,
                      child: Text(_rateLabel(rate)),
                    ),
                ],
                onChanged: (value) {
                  if (value != null) setState(() => _start = value);
                },
              ),
              const SizedBox(height: OrSpacing.x2),
              DropdownButtonFormField<double>(
                key: const ValueKey('speed-ramp-end'),
                initialValue: _end,
                decoration: const InputDecoration(
                  labelText: 'End speed',
                  isDense: true,
                ),
                items: [
                  for (final rate in speedRampRates)
                    DropdownMenuItem(
                      value: rate,
                      child: Text(_rateLabel(rate)),
                    ),
                ],
                onChanged: (value) {
                  if (value != null) setState(() => _end = value);
                },
              ),
              const SizedBox(height: OrSpacing.x3),
              Text(
                'Ramp: ${_rateLabel(_start)} → ${_rateLabel(_end)}',
                key: const ValueKey('speed-ramp-summary'),
                style: const TextStyle(color: OrColors.textMuted, fontSize: 12),
              ),
            ],
          ),
        ),
      ),
      actions: [
        TextButton(
          key: const ValueKey('speed-ramp-cancel'),
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        FilledButton(
          key: const ValueKey('speed-ramp-apply'),
          onPressed: () =>
              Navigator.of(context).pop((start: _start, end: _end)),
          child: const Text('Apply ramp'),
        ),
      ],
    );
  }
}
