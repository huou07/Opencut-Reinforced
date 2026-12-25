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
    this.onRenameGroup,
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

  /// Renames a group without touching the tabs that point at it.
  final ValueChanged<String>? onRenameGroup;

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
                    onRename: onRenameGroup,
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
    this.onRename,
  });

  final ProjectTabGroup group;
  final void Function(String groupId, bool collapsed)? onToggle;
  final ValueChanged<String>? onDelete;
  final ValueChanged<String>? onRename;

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
          if (onRename != null)
            IconButton(
              key: ValueKey<String>('project-group-rename-${group.id}'),
              iconSize: 12,
              visualDensity: VisualDensity.compact,
              tooltip: 'Rename ${group.name}',
              onPressed: () => onRename!(group.id),
              icon: const Icon(Icons.edit_outlined),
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
                  if (tabs.groups.length == 1)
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
                    )
                  else
                    PopupMenuButton<String>(
                      key: ValueKey<String>('project-tab-group-${tab.id}'),
                      tooltip: tab.groupId == null
                          ? 'Put ${tab.title} in a group'
                          : 'Move ${tab.title} to another group',
                      padding: EdgeInsets.zero,
                      iconSize: 14,
                      icon: Icon(
                        tab.groupId == null
                            ? Icons.folder_outlined
                            : Icons.folder_open_outlined,
                      ),
                      onSelected: (value) =>
                          onAssignGroup!(tab.id, value.isEmpty ? null : value),
                      itemBuilder: (context) => [
                        for (final group in tabs.groups)
                          PopupMenuItem<String>(
                            value: group.id,
                            child: Row(
                              children: [
                                Icon(
                                  group.id == tab.groupId
                                      ? Icons.check_circle
                                      : Icons.folder_outlined,
                                  size: 16,
                                ),
                                const SizedBox(width: 8),
                                Flexible(child: Text(group.name)),
                              ],
                            ),
                          ),
                        if (tab.groupId != null) ...[
                          const PopupMenuDivider(),
                          const PopupMenuItem<String>(
                            value: '',
                            child: Text('Remove from group'),
                          ),
                        ],
                      ],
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

/// The phone-width project switcher: the same tab and group model as the desktop
/// strip, arranged as a bottom sheet instead of a one-line horizontal bar.
class ProjectTabsSheet extends StatelessWidget {
  const ProjectTabsSheet({
    super.key,
    required this.tabs,
    required this.onActivate,
    required this.onClose,
    required this.onToggleGroup,
    required this.onDeleteGroup,
    required this.onRenameGroup,
    required this.onCreateGroup,
    required this.onAssignGroup,
    required this.onNewProject,
    required this.onOpenProject,
  });

  final ProjectTabs tabs;
  final ValueChanged<String> onActivate;
  final ValueChanged<String> onClose;
  final void Function(String groupId, bool collapsed) onToggleGroup;
  final ValueChanged<String> onDeleteGroup;
  final ValueChanged<String> onRenameGroup;
  final VoidCallback onCreateGroup;
  final void Function(String tabId, String? groupId) onAssignGroup;
  final VoidCallback onNewProject;
  final VoidCallback onOpenProject;

  static const _touch = BoxConstraints(minWidth: 44, minHeight: 44);

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final entries = tabs.stripEntries;
    final media = MediaQuery.of(context);
    return ConstrainedBox(
      key: const ValueKey('project-tabs-sheet'),
      constraints: BoxConstraints(
        maxHeight: media.size.height * 0.78,
        maxWidth: 560,
      ),
      child: SafeArea(
        top: false,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Center(
              child: Container(
                margin: const EdgeInsets.only(top: 8),
                width: 36,
                height: 4,
                decoration: BoxDecoration(
                  color: theme.colorScheme.outlineVariant,
                  borderRadius: BorderRadius.circular(2),
                ),
              ),
            ),
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 8, 4, 4),
              child: Row(
                children: [
                  Expanded(
                    child: Text(
                      'Open projects',
                      style: theme.textTheme.titleSmall,
                    ),
                  ),
                  IconButton(
                    key: const ValueKey('project-tabs-sheet-close'),
                    tooltip: 'Close',
                    constraints: _touch,
                    icon: const Icon(Icons.close, size: 19),
                    onPressed: () => Navigator.of(context).pop(),
                  ),
                ],
              ),
            ),
            const Divider(height: 1),
            Flexible(
              child: entries.isEmpty
                  ? Padding(
                      key: const ValueKey('project-tabs-sheet-empty'),
                      padding: const EdgeInsets.all(24),
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          Text(
                            'No project is open.',
                            style: theme.textTheme.bodyMedium,
                          ),
                          const SizedBox(height: 12),
                          Wrap(
                            spacing: 8,
                            runSpacing: 8,
                            children: [
                              FilledButton.tonal(
                                key: const ValueKey('tabs-sheet-new-project'),
                                onPressed: onNewProject,
                                child: const Text('New project'),
                              ),
                              OutlinedButton(
                                key: const ValueKey('tabs-sheet-open-project'),
                                onPressed: onOpenProject,
                                child: const Text('Open project'),
                              ),
                            ],
                          ),
                        ],
                      ),
                    )
                  : ListView(
                      key: const ValueKey('project-tabs-sheet-list'),
                      shrinkWrap: true,
                      padding: const EdgeInsets.symmetric(vertical: 4),
                      children: [
                        for (final entry in entries)
                          if (entry.group != null)
                            _sheetGroup(context, entry.group!)
                          else
                            _sheetTab(context, entry.tab!),
                      ],
                    ),
            ),
            const Divider(height: 1),
            Padding(
              padding: EdgeInsets.fromLTRB(
                12,
                8,
                12,
                12 + media.viewInsets.bottom,
              ),
              child: Wrap(
                spacing: 8,
                runSpacing: 8,
                children: [
                  FilledButton.tonalIcon(
                    key: const ValueKey('tabs-sheet-new-project'),
                    onPressed: onNewProject,
                    icon: const Icon(Icons.add, size: 17),
                    label: const Text('New project'),
                  ),
                  OutlinedButton.icon(
                    key: const ValueKey('tabs-sheet-open-project'),
                    onPressed: onOpenProject,
                    icon: const Icon(Icons.folder_open_outlined, size: 17),
                    label: const Text('Open project'),
                  ),
                  TextButton.icon(
                    key: const ValueKey('tabs-sheet-new-group'),
                    onPressed: tabs.tabs.isEmpty ? null : onCreateGroup,
                    icon: const Icon(
                      Icons.create_new_folder_outlined,
                      size: 17,
                    ),
                    label: const Text('New group'),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _sheetGroup(BuildContext context, ProjectTabGroup group) {
    final theme = Theme.of(context);
    final count = tabs.tabs.where((tab) => tab.groupId == group.id).length;
    return Padding(
      padding: const EdgeInsets.fromLTRB(8, 4, 4, 0),
      child: Row(
        children: [
          IconButton(
            key: ValueKey('tabs-sheet-toggle-${group.id}'),
            tooltip: group.collapsed
                ? 'Show the tabs in ${group.name}'
                : 'Hide the tabs in ${group.name}',
            constraints: _touch,
            icon: Icon(
              group.collapsed ? Icons.expand_more : Icons.expand_less,
              size: 18,
            ),
            onPressed: () => onToggleGroup(group.id, !group.collapsed),
          ),
          Expanded(
            child: Text(
              '${group.name} · $count',
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.labelLarge?.copyWith(
                color: theme.colorScheme.onSurfaceVariant,
              ),
            ),
          ),
          IconButton(
            key: ValueKey('tabs-sheet-rename-${group.id}'),
            tooltip: 'Rename ${group.name}',
            constraints: _touch,
            icon: const Icon(Icons.edit_outlined, size: 17),
            onPressed: () => onRenameGroup(group.id),
          ),
          IconButton(
            key: ValueKey('tabs-sheet-delete-${group.id}'),
            tooltip: 'Delete ${group.name} (its tabs stay open)',
            constraints: _touch,
            icon: const Icon(Icons.delete_outline, size: 17),
            onPressed: () => onDeleteGroup(group.id),
          ),
        ],
      ),
    );
  }

  Widget _sheetTab(BuildContext context, ProjectTab tab) {
    final theme = Theme.of(context);
    final active = tab.id == tabs.activeId;
    final group = tabs.groupFor(tab.id);
    return Semantics(
      button: true,
      selected: active,
      label: 'Open ${tab.title}${group == null ? '' : ' in ${group.name}'}',
      child: InkWell(
        key: ValueKey('tabs-sheet-tab-${tab.id}'),
        onTap: () => onActivate(tab.id),
        child: Container(
          color: active
              ? theme.colorScheme.secondaryContainer.withValues(alpha: 0.35)
              : null,
          padding: const EdgeInsets.fromLTRB(16, 2, 4, 2),
          child: Row(
            children: [
              Icon(
                active ? Icons.check_circle : Icons.circle_outlined,
                size: 17,
                color: active
                    ? theme.colorScheme.primary
                    : theme.colorScheme.onSurfaceVariant,
              ),
              const SizedBox(width: 10),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Text(
                      tab.title,
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.bodyMedium?.copyWith(
                        fontWeight: active ? FontWeight.w600 : FontWeight.w400,
                      ),
                    ),
                    if (active ||
                        tab.dirty ||
                        tab.activity != null ||
                        group != null ||
                        tab.path.isNotEmpty)
                      Padding(
                        padding: const EdgeInsets.only(top: 2),
                        child: Row(
                          children: [
                            if (active) ...[
                              Text(
                                'Active',
                                key: ValueKey('tabs-sheet-active-${tab.id}'),
                                style: theme.textTheme.labelSmall?.copyWith(
                                  color: theme.colorScheme.primary,
                                  fontWeight: FontWeight.w600,
                                ),
                              ),
                              if (tab.dirty ||
                                  tab.activity != null ||
                                  group != null)
                                const SizedBox(width: 8),
                            ],
                            if (tab.activity != null) ...[
                              const SizedBox(
                                width: 10,
                                height: 10,
                                child: CircularProgressIndicator(
                                  strokeWidth: 1.5,
                                ),
                              ),
                              const SizedBox(width: 6),
                            ],
                            if (tab.dirty)
                              Text(
                                'Unsaved',
                                style: theme.textTheme.labelSmall?.copyWith(
                                  color: theme.colorScheme.primary,
                                ),
                              ),
                            if (tab.dirty &&
                                (group != null || tab.activity != null))
                              const SizedBox(width: 8),
                            if (group != null)
                              Flexible(
                                child: Text(
                                  group.name,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: theme.textTheme.labelSmall,
                                ),
                              ),
                          ],
                        ),
                      ),
                  ],
                ),
              ),
              if (tabs.groups.isNotEmpty)
                if (tabs.groups.length == 1)
                  IconButton(
                    key: ValueKey('tabs-sheet-group-${tab.id}'),
                    tooltip: tab.groupId == null
                        ? 'Put ${tab.title} in a group'
                        : 'Take ${tab.title} out of its group',
                    constraints: _touch,
                    icon: Icon(
                      tab.groupId == null
                          ? Icons.folder_outlined
                          : Icons.folder_open_outlined,
                      size: 17,
                    ),
                    onPressed: () => onAssignGroup(
                      tab.id,
                      tab.groupId == null ? tabs.groups.first.id : null,
                    ),
                  )
                else
                  PopupMenuButton<String>(
                    key: ValueKey('tabs-sheet-group-${tab.id}'),
                    tooltip: tab.groupId == null
                        ? 'Put ${tab.title} in a group'
                        : 'Move ${tab.title} to another group',
                    icon: Icon(
                      tab.groupId == null
                          ? Icons.folder_outlined
                          : Icons.folder_open_outlined,
                      size: 17,
                    ),
                    onSelected: (value) =>
                        onAssignGroup(tab.id, value.isEmpty ? null : value),
                    itemBuilder: (context) => [
                      for (final option in tabs.groups)
                        PopupMenuItem<String>(
                          value: option.id,
                          child: Row(
                            children: [
                              Icon(
                                option.id == tab.groupId
                                    ? Icons.check_circle
                                    : Icons.folder_outlined,
                                size: 16,
                              ),
                              const SizedBox(width: 8),
                              Flexible(child: Text(option.name)),
                            ],
                          ),
                        ),
                      if (tab.groupId != null) ...[
                        const PopupMenuDivider(),
                        const PopupMenuItem<String>(
                          value: '',
                          child: Text('Remove from group'),
                        ),
                      ],
                    ],
                  ),
              IconButton(
                key: ValueKey('tabs-sheet-close-tab-${tab.id}'),
                tooltip: 'Close ${tab.title}',
                constraints: _touch,
                icon: const Icon(Icons.close, size: 17),
                onPressed: () => onClose(tab.id),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
