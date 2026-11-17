import 'package:flutter/material.dart';

import 'project_tabs.dart';

/// The strip of open projects above the editor.
///
/// It is a view over [ProjectTabs] and owns no state: every gesture reports an
/// intent and the shell applies it, so the rules that decide whether switching
/// tabs loses work live in one testable place instead of in a `setState`.
class ProjectTabStrip extends StatelessWidget {
  const ProjectTabStrip({
    super.key,
    required this.tabs,
    required this.onActivate,
    required this.onClose,
    required this.onMove,
  });

  final ProjectTabs tabs;
  final ValueChanged<String> onActivate;
  final ValueChanged<String> onClose;

  /// Called with the tab id and its new index after a drag.
  final void Function(String id, int to) onMove;

  @override
  Widget build(BuildContext context) {
    if (tabs.isEmpty) return const SizedBox.shrink();
    final theme = Theme.of(context);
    return Container(
      height: 38,
      decoration: BoxDecoration(
        color: theme.colorScheme.surfaceContainerHighest,
        border: Border(
          bottom: BorderSide(color: theme.colorScheme.outlineVariant),
        ),
      ),
      child: ReorderableListView.builder(
        scrollDirection: Axis.horizontal,
        buildDefaultDragHandles: false,
        itemCount: tabs.tabs.length,
        // `onReorderItem` rather than `onReorder`: the newer callback already
        // adjusts the destination for the removed item, so the shift this widget
        // used to do by hand is now the framework's job and doing it twice would
        // move a dragged tab one place too far left.
        onReorderItem: (from, to) => onMove(tabs.tabs[from].id, to),
        itemBuilder: (context, index) {
          final tab = tabs.tabs[index];
          final active = tab.id == tabs.activeId;
          return ReorderableDragStartListener(
            key: ValueKey<String>(tab.id),
            index: index,
            child: _ProjectTabChip(
              tab: tab,
              active: active,
              onActivate: () => onActivate(tab.id),
              onClose: () => onClose(tab.id),
            ),
          );
        },
      ),
    );
  }
}

class _ProjectTabChip extends StatelessWidget {
  const _ProjectTabChip({
    required this.tab,
    required this.active,
    required this.onActivate,
    required this.onClose,
  });

  final ProjectTab tab;
  final bool active;
  final VoidCallback onActivate;
  final VoidCallback onClose;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 1, vertical: 3),
      child: Material(
        color: active ? theme.colorScheme.surface : Colors.transparent,
        borderRadius: BorderRadius.circular(6),
        child: InkWell(
          key: ValueKey<String>('project-tab-${tab.id}'),
          borderRadius: BorderRadius.circular(6),
          onTap: onActivate,
          child: Padding(
            padding: const EdgeInsets.only(left: 10, right: 4),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                if (tab.activity != null) ...[
                  const SizedBox(
                    key: ValueKey<String>('project-tab-activity'),
                    width: 10,
                    height: 10,
                    child: CircularProgressIndicator(strokeWidth: 1.5),
                  ),
                  const SizedBox(width: 6),
                ],
                Text(
                  tab.title,
                  style: theme.textTheme.labelMedium?.copyWith(
                    fontWeight: active ? FontWeight.w600 : FontWeight.w400,
                    color: active
                        ? theme.colorScheme.onSurface
                        : theme.colorScheme.onSurfaceVariant,
                  ),
                ),
                if (tab.dirty)
                  Padding(
                    padding: const EdgeInsets.only(left: 6),
                    child: Tooltip(
                      message: 'Unsaved changes',
                      child: Icon(
                        Icons.circle,
                        key: ValueKey<String>('project-tab-dirty-${tab.id}'),
                        size: 7,
                        color: theme.colorScheme.primary,
                      ),
                    ),
                  ),
                const SizedBox(width: 2),
                IconButton(
                  key: ValueKey<String>('project-tab-close-${tab.id}'),
                  iconSize: 14,
                  visualDensity: VisualDensity.compact,
                  tooltip: 'Close ${tab.title}',
                  onPressed: onClose,
                  icon: const Icon(Icons.close),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
