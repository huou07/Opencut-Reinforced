import 'package:flutter/material.dart';

import '../design/or_spacing.dart';
import '../design/or_typography.dart';

/// A tool-panel title row: one line of text with an optional trailing control.
///
/// Shared by the tool panels so every pane spells its heading the same way.
class EditorPanelHeader extends StatelessWidget {
  const EditorPanelHeader({
    super.key,
    required this.title,
    this.height = 38,
    this.trailing,
  });

  final String title;
  final double height;
  final Widget? trailing;

  @override
  Widget build(BuildContext context) {
    // A FLOOR, not a height. Every panel puts this row at the top of a `Column`
    // whose flexible child carries the content, so a fixed 38 px box around a
    // title and a 48 px tap target draws past the panel's own bottom edge the
    // moment the text grows. Measured 2026-12-08 on a 320-wide window at the
    // largest text setting: `A RenderFlex overflowed by 14 pixels on the bottom`
    // from `Column` in `apps/or_app/lib/screens/editor_inspector_panel.dart:4916`,
    // whose only non-flexible children are this header and a 1 px divider.
    return ConstrainedBox(
      constraints: BoxConstraints(minHeight: height),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: OrSpacing.x3),
        child: Row(
          children: [
            Expanded(
              child: Text(
                title,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: const TextStyle(
                  fontSize: OrType.metadataCompactSize,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
            ?trailing,
          ],
        ),
      ),
    );
  }
}
