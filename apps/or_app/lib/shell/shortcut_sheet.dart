import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../library/shortcut_rows.dart';

export '../library/shortcut_rows.dart';

/// Shows the shortcut sheet.
Future<void> showOrShortcutSheet(BuildContext context) => showDialog<void>(
  context: context,
  builder: (_) => const _ShortcutSheetDialog(),
);

class _ShortcutSheetDialog extends StatelessWidget {
  const _ShortcutSheetDialog();

  @override
  Widget build(BuildContext context) {
    // A fixed 520x460 content box is taller than a phone has: measured
    // 2026-12-07 at 320x440 with a 200 % text setting the sheet drew `A
    // RenderFlex overflowed by 8.0 pixels on the bottom.` — the last row was cut
    // off and the Close button sat on top of it.
    //
    // Two bindings can do the same thing — both `⇧ ←/→` and `,/.` step one
    // frame — and the sheet prints both, because a person who learned one of
    // them needs to find it. Their rows therefore need distinct keys; the
    // ordinal is stable because this walk is ordered.
    final seen = <String, int>{};
    String rowKey(String action) {
      final ordinal = (seen[action] ?? 0) + 1;
      seen[action] = ordinal;
      return ordinal == 1 ? action : '$action #$ordinal';
    }

    return AlertDialog(
      // `scrollable: true` is the framework's answer for a dialog whose body can
      // outgrow the window: it wraps the content in a scroll view and caps the
      // dialog at the screen. The content must therefore be a `Column` and not a
      // lazily built `ListView`, because the scroll view asks its child for an
      // intrinsic width and a viewport cannot answer that — with a `ListView`
      // here the sheet threw sixteen times before drawing anything.
      scrollable: true,
      key: const ValueKey('shortcut-sheet'),
      title: const Text('Keyboard shortcuts'),
      content: SizedBox(
        width: OrDialogSizes.width(context, 520),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            for (final group in orShortcutGroups) ...[
              Padding(
                padding: const EdgeInsets.only(
                  top: OrSpacing.x2,
                  bottom: OrSpacing.x1,
                ),
                child: Text(group.title, style: OrType.control),
              ),
              for (final row in group.rows)
                Padding(
                  key: ValueKey('shortcut-sheet-row-${rowKey(row.action)}'),
                  padding: const EdgeInsets.symmetric(vertical: 3),
                  child: Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      SizedBox(
                        width: 150,
                        child: Text(
                          row.keys,
                          style: OrType.metadata.copyWith(
                            color: OrColors.textSecondary,
                          ),
                        ),
                      ),
                      const SizedBox(width: OrSpacing.x2),
                      Expanded(child: Text(row.action, style: OrType.body)),
                    ],
                  ),
                ),
            ],
          ],
        ),
      ),
      actions: [
        TextButton(
          key: const ValueKey('shortcut-sheet-close'),
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Close'),
        ),
      ],
    );
  }
}
