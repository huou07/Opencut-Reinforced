import 'package:flutter/material.dart';

import 'package:or_app/design/or_colors.dart';
import 'package:or_app/design/or_spacing.dart';
import 'package:or_app/design/or_typography.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/editor_panel_header.dart';

/// Which rendered clips no longer match what produced them.
///
/// The reason this panel exists: a generated clip reaches the timeline as BYTES. The
/// code that made it is not on screen, so editing that code leaves a clip showing an
/// old render with nothing to say so, and the person finds out at the premiere. The
/// engine can already answer the question (`or composition list`); this is the answer
/// where the person is looking.
///
/// It shows nothing at all when every link is current. A panel that says "all good"
/// for the common case is a panel people stop reading, and the one time it matters they
/// have already learned to ignore it.
class CompositionPanel extends StatelessWidget {
  const CompositionPanel({
    super.key,
    required this.compositions,
    this.onRefresh,
    this.onSelect,
  });

  final List<ProjectComposition> compositions;

  /// Re-reads the links. Absent rather than inert when there is no session: a
  /// Refresh that cannot refresh is a control that teaches people not to trust it.
  final VoidCallback? onRefresh;

  /// Opens the clip a link rendered into, by the MEDIA ITEM the link names.
  ///
  /// A media id, not a link id: the clip is what the person wants to see, and the
  /// link is how this panel knows about it. The host resolves one to the other.
  final ValueChanged<String>? onSelect;

  /// Only the rows that need attention, which is what the panel draws.
  List<ProjectComposition> get attention =>
      compositions.where((row) => row.needsAttention).toList(growable: false);

  @override
  Widget build(BuildContext context) {
    final rows = attention;
    if (rows.isEmpty) return const SizedBox.shrink();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        EditorPanelHeader(
          title: 'Renders (${rows.length})',
          trailing: onRefresh == null
              ? null
              : IconButton(
                  key: const ValueKey('composition-refresh'),
                  tooltip: 'Check the sources again',
                  onPressed: onRefresh,
                  padding: EdgeInsets.zero,
                  constraints: const BoxConstraints.tightFor(
                    width: 28,
                    height: 28,
                  ),
                  icon: const Icon(
                    Icons.refresh,
                    size: 14,
                    color: OrColors.textSecondary,
                  ),
                ),
        ),
        const Divider(height: 1),
        Padding(
          padding: const EdgeInsets.all(OrSpacing.x2),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              // The sentence that explains why a row is here. A person who has never
              // used a render link has no reason to guess what "stale" means about a
              // clip they can see playing correctly.
              const Text(
                'These clips came from code or a scene. Something they were rendered '
                'from has changed, or the clip they went into is gone, so the timeline '
                'is not showing what the source says.',
                key: ValueKey('composition-explain'),
                style: TextStyle(
                  color: OrColors.textSecondary,
                  fontSize: OrType.metadataCompactSize,
                  height: 1.35,
                ),
              ),
              const SizedBox(height: OrSpacing.x2),
              for (final row in rows)
                _CompositionRow(
                  composition: row,
                  onSelect: onSelect == null
                      ? null
                      : () => onSelect!(row.mediaId),
                ),
            ],
          ),
        ),
      ],
    );
  }
}

class _CompositionRow extends StatelessWidget {
  const _CompositionRow({required this.composition, this.onSelect});

  final ProjectComposition composition;
  final VoidCallback? onSelect;

  @override
  Widget build(BuildContext context) {
    // Three different problems with three different answers, and the colour says which
    // without a sentence. A missing source wants the file found; a changed source wants a
    // re-render; a DETACHED render wants its clip put back, and a re-render is the wrong
    // move because there is nothing left in the project for the result to go into.
    final colour = switch (composition.state) {
      'missing' => OrColors.danger,
      'detached' => OrColors.ai,
      _ => OrColors.warning,
    };
    final glyph = switch (composition.state) {
      'missing' => Icons.help_outline,
      'detached' => Icons.link_off,
      _ => Icons.update,
    };
    return Padding(
      padding: const EdgeInsets.only(bottom: OrSpacing.x2),
      child: InkWell(
        key: ValueKey('composition-${composition.id}'),
        onTap: onSelect,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Row(
              children: [
                Icon(glyph, size: 12, color: colour),
                const SizedBox(width: OrSpacing.x1),
                Expanded(
                  // The NAME first and the folder under it, because the row has
                  // one line and truncates from the end: a long path loses exactly
                  // the part a person recognises, so two scenes in different
                  // folders would render as the same string.
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        composition.sourceName ?? composition.source,
                        key: ValueKey('composition-name-${composition.id}'),
                        style: TextStyle(
                          color: colour,
                          fontSize: OrType.metadataCompactSize,
                          fontWeight: FontWeight.w600,
                        ),
                        overflow: TextOverflow.ellipsis,
                      ),
                      if (composition.sourceFolder.isNotEmpty)
                        Text(
                          composition.sourceFolder,
                          key: ValueKey('composition-folder-${composition.id}'),
                          style: const TextStyle(
                            color: OrColors.textMuted,
                            fontSize: OrType.tinySize,
                          ),
                          overflow: TextOverflow.ellipsis,
                        ),
                    ],
                  ),
                ),
              ],
            ),
            const SizedBox(height: 2),
            Text(
              composition.label,
              style: const TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
                height: 1.3,
              ),
            ),
          ],
        ),
      ),
    );
  }
}
