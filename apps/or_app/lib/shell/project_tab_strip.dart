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
    this.onToggleGroup,
    this.onDeleteGroup,
    this.onCreateGroup,
    this.onAssignGroup,
  });

  final ProjectTabs tabs;
  final ValueChanged<String> onActivate;
  final ValueChanged<String> onClose;

  /// Called with the tab id and its new index after a drag.
  final void Function(String id, int to) onMove;

  /// Collapses or expands a group. Absent rather than inert when the shell cannot
  /// apply it: a chevron that does nothing is a control that teaches people to stop
  /// trying.
  final void Function(String groupId, bool collapsed)? onToggleGroup;

  /// Deletes a group WITHOUT closing its tabs.
  final ValueChanged<String>? onDeleteGroup;

  /// Makes a group. Absent when the shell cannot, which is when there is no tab to
  /// put in it: an empty group is a heading that can never hold anything.
  final VoidCallback? onCreateGroup;

  /// Puts one tab in a group, or takes it out when `groupId` is null.
  final void Function(String tabId, String? groupId)? onAssignGroup;

  @override
  Widget build(BuildContext context) {
    if (tabs.isEmpty) return const SizedBox.shrink();
    final entries = tabs.stripEntries;
    final theme = Theme.of(context);
    return Container(
      height: 38,
      decoration: BoxDecoration(
        color: theme.colorScheme.surfaceContainerHighest,
        border: Border(
          bottom: BorderSide(color: theme.colorScheme.outlineVariant),
        ),
      ),
      child: Row(
        children: [
          Expanded(
            child: ReorderableListView.builder(
              scrollDirection: Axis.horizontal,
              buildDefaultDragHandles: false,
              // A heading is its own item. A collapsed group's heading must still be drawn,
              // or the only control that can expand the group disappears with it.
              itemCount: entries.length,
              // `onReorderItem` rather than `onReorder`: the newer callback already
              // adjusts the destination for the removed item, so the shift this widget
              // used to do by hand is now the framework's job and doing it twice would
              // move a dragged tab one place too far left.
              // A heading is not draggable and reports nothing: a drag is about the tab
              // order, and the visible slot map is translated by the model.
              onReorderItem: (from, to) {
                final fromEntry = entries[from];
                if (fromEntry.tab == null) return;
                // `to` is a slot in the ENTRY list, which also holds headings. The model
                // orders TABS, so the destination is how many tabs sit before that slot —
                // with no groups, entries and tabs are the same list and this is `to`.
                final destination = entries
                    .take(to.clamp(0, entries.length))
                    .where((entry) => entry.tab != null)
                    .length;
                onMove(fromEntry.tab!.id, destination);
              },
              itemBuilder: (context, index) {
                final entry = entries[index];
                final group = entry.group;
                if (group != null) {
                  return _GroupHeading(
                    key: ValueKey<String>('project-group-${group.id}'),
                    group: group,
                    onToggle: onToggleGroup,
                    onDelete: onDeleteGroup,
                  );
                }
                final tab = entry.tab!;
                final active = tab.id == tabs.activeId;
                return ReorderableDragStartListener(
                  key: ValueKey<String>(tab.id),
                  index: index,
                  child: _ProjectTabChip(
                    tab: tab,
                    active: active,
                    tabs: tabs,
                    onActivate: () => onActivate(tab.id),
                    onClose: () => onClose(tab.id),
                    onAssignGroup: onAssignGroup,
                  ),
                );
              },
            ),
          ),
          if (onCreateGroup != null)
            Padding(
              padding: const EdgeInsets.only(left: 4, right: 6),
              child: IconButton(
                key: const ValueKey<String>('project-tab-new-group'),
                iconSize: 15,
                visualDensity: VisualDensity.compact,
                // Enabled only when there is something to group.
                onPressed: tabs.tabs.isEmpty ? null : onCreateGroup,
                tooltip: 'Group the open projects',
                icon: const Icon(Icons.create_new_folder_outlined),
              ),
            ),
        ],
      ),
    );
  }
}

/// A group's name, its collapse chevron and its delete control.
class _GroupHeading extends StatelessWidget {
  const _GroupHeading({
    super.key,
    required this.group,
    this.onToggle,
    this.onDelete,
  });

  final ProjectTabGroup group;
  final void Function(String groupId, bool collapsed)? onToggle;
  final ValueChanged<String>? onDelete;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.only(left: 6, right: 2),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          if (onToggle != null)
            IconButton(
              key: ValueKey<String>('project-group-toggle-${group.id}'),
              iconSize: 14,
              visualDensity: VisualDensity.compact,
              tooltip: group.collapsed
                  ? 'Show the tabs in ${group.name}'
                  : 'Hide the tabs in ${group.name}',
              // Collapsing hides rows; it does not close them. The tooltip says
              // "hide" rather than "close" for exactly that reason.
              onPressed: () => onToggle!(group.id, !group.collapsed),
              icon: Icon(
                group.collapsed ? Icons.chevron_right : Icons.expand_more,
              ),
            ),
          Text(
            group.name,
            style: theme.textTheme.labelSmall?.copyWith(
              color: theme.colorScheme.onSurfaceVariant,
              fontWeight: FontWeight.w600,
            ),
          ),
          if (onDelete != null)
            IconButton(
              key: ValueKey<String>('project-group-delete-${group.id}'),
              iconSize: 12,
              visualDensity: VisualDensity.compact,
              // The tooltip is the promise: the tabs stay open.
              tooltip: 'Delete ${group.name} (its tabs stay open)',
              onPressed: () => onDelete!(group.id),
              icon: const Icon(Icons.close),
            ),
          const SizedBox(width: 4),
        ],
      ),
    );
  }
}

class _ProjectTabChip extends StatelessWidget {
  const _ProjectTabChip({
    required this.tab,
    required this.active,
    required this.tabs,
    required this.onActivate,
    required this.onClose,
    this.onAssignGroup,
  });

  final ProjectTab tab;
  final bool active;
  final ProjectTabs tabs;
  final VoidCallback onActivate;
  final VoidCallback onClose;
  final void Function(String tabId, String? groupId)? onAssignGroup;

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
          excludeFromSemantics: true,
          onTap: onActivate,
          child: Padding(
            padding: const EdgeInsets.only(left: 10, right: 4),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                // The title area is its own button so a browser's semantics layer
                // (and a screen reader) can activate the tab. Without it the row was
                // a non-actionable group that swallowed a pointer click on Web while
                // the Close button inside it worked.
                Semantics(
                  container: true,
                  button: true,
                  label: 'Switch to ${tab.title}',
                  onTap: onActivate,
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
                          fontWeight: active
                              ? FontWeight.w600
                              : FontWeight.w400,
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
                              key: ValueKey<String>(
                                'project-tab-dirty-${tab.id}',
                              ),
                              size: 7,
                              color: theme.colorScheme.primary,
                            ),
                          ),
                        ),
                    ],
                  ),
                ),
                const SizedBox(width: 2),
                if (onAssignGroup != null && tabs.groups.isNotEmpty)
                  IconButton(
                    key: ValueKey<String>('project-tab-group-${tab.id}'),
                    iconSize: 14,
                    visualDensity: VisualDensity.compact,
                    tooltip: tab.groupId == null
                        ? 'Put ${tab.title} in a group'
                        : 'Take ${tab.title} out of its group',
                    onPressed: () => onAssignGroup!(
                      tab.id,
                      tab.groupId == null ? tabs.groups.first.id : null,
                    ),
                    icon: Icon(
                      tab.groupId == null
                          ? Icons.folder_outlined
                          : Icons.folder_open_outlined,
                    ),
                  ),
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
