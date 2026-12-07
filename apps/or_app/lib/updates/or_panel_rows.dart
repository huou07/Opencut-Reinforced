import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../widgets/or_widgets.dart';

/// The rows every Settings panel is built from.
///
/// Four panels each drew their own loading line, four more their own
/// label-beside-value row, and two their own icon-beside-words-and-a-button row.
/// A body-hash scan over `apps/or_app/lib` found each of those bodies duplicated
/// byte for byte, which is how the app ended up with a 96 px label column here, a
/// 132 px one there and a 16 px spinner against a 14 px one somewhere else.
///
/// The one place a settings panel says it is still reading.
///
/// Four panels under Settings — Resources, Export formats, Performance and the
/// system check — each drew the same fourteen-line `SizedBox`/`Align`/
/// `SizedBox.square`/`CircularProgressIndicator` block while their future was
/// pending, byte for byte. A spinner is the smallest thing in the app to get
/// wrong four times over: a stroke width that differs, a height that changes the
/// panel's own layout, or a missing key so no lane can wait for the state.
class OrLoadingLine extends StatelessWidget {
  const OrLoadingLine({super.key});

  @override
  Widget build(BuildContext context) {
    return const SizedBox(
      height: 20,
      child: Align(
        alignment: Alignment.centerLeft,
        child: SizedBox.square(
          dimension: 16,
          child: CircularProgressIndicator(strokeWidth: 2),
        ),
      ),
    );
  }
}

/// A label beside a value, at the one width Settings uses for such rows.
///
/// The Performance panel and the system check each drew this row too (a 132 px
/// and a 96 px label column, `OrType.metadataSize` against `OrType.bodySize`).
/// They are kept as two because the widths and the type sizes are genuinely
/// different choices, but the shape — a fixed label column, a value that takes
/// the rest — is one widget so a third panel cannot invent a third width.
class OrFactRow extends StatelessWidget {
  const OrFactRow({
    super.key,
    required this.label,
    required this.value,
    this.labelWidth = 96,
    this.valueStyle,
    this.valueKey,
    this.verticalPadding = OrSpacing.x1,
  });

  final String label;
  final String value;
  final double labelWidth;
  final TextStyle? valueStyle;
  final Key? valueKey;
  final double verticalPadding;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: EdgeInsets.symmetric(vertical: verticalPadding),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(
            width: labelWidth,
            child: Text(
              label,
              style: const TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.metadataSize,
              ),
            ),
          ),
          Expanded(
            child: Text(
              value,
              key: valueKey,
              style:
                  valueStyle ??
                  const TextStyle(
                    color: OrColors.text,
                    fontSize: OrType.metadataSize,
                  ),
            ),
          ),
        ],
      ),
    );
  }
}

/// An icon, a title with a sentence under it, and an optional action.
///
/// The Resources panel and the External tools panel drew this row twice, byte for
/// byte. It is the shape that carries every installable thing in Settings, so a
/// panel that invented a third copy would be a third place for the action to end
/// up outside the panel at a large text setting.
class OrIconRow extends StatelessWidget {
  const OrIconRow({
    super.key,
    required this.icon,
    required this.title,
    required this.detail,
    this.action,
  });

  final IconData icon;
  final String title;
  final String detail;
  final Widget? action;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: OrSpacing.x2),
      // The button goes under the words rather than off the panel: at 320 wide
      // with a 200 % text setting this row drew `A RenderFlex overflowed by 540
      // pixels on the right.` (measured 2026-12-07), and the label it was
      // carrying is the whole reason a person is on this screen.
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Icon(icon, size: 18, color: OrColors.textSecondary),
          const SizedBox(width: OrSpacing.x3),
          Expanded(
            child: OrWordsWithAction(
              words: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    title,
                    style: const TextStyle(
                      fontSize: OrType.metadataSize,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                  const SizedBox(height: 2),
                  Text(
                    detail,
                    style: const TextStyle(
                      color: OrColors.textSecondary,
                      fontSize: OrType.metadataCompactSize,
                    ),
                  ),
                ],
              ),
              action: action,
              gap: OrSpacing.x2,
            ),
          ),
        ],
      ),
    );
  }
}
