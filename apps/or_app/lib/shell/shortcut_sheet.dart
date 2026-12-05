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
  Widget build(BuildContext context) => AlertDialog(
    key: const ValueKey('shortcut-sheet'),
    title: const Text('Keyboard shortcuts'),
    content: SizedBox(
      width: 520,
      height: 460,
      child: ListView(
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
                key: ValueKey('shortcut-sheet-row-${row.action}'),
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
