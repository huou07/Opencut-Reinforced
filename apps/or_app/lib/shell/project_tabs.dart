import 'dart:convert';

import 'package:flutter/foundation.dart';

import '../project/project_gateway.dart';

/// One open project, as the tab strip shows it.
///
/// A tab owns its own session handle, its own last-known summary and its own
/// unsaved flag. That is the whole point of the type: the shell used to hold one
/// `_activeSession`, so opening a second project replaced the first and every
/// per-project question ("is this one dirty?", "which one is exporting?") had no
/// place to live.
@immutable
class ProjectTab {
  const ProjectTab({
    required this.id,
    required this.path,
    required this.session,
    this.name,
    this.dirty = false,
    this.activity,
    this.groupId,
  });

  /// Stable identity for the tab.
  ///
  /// The project's own id once the session reports one, because a tab that was
  /// closed and reopened is the *same* project and restoring it should land on
  /// the same tab. Until a summary arrives this is the path, which is the only
  /// thing known at open time.
  final String id;

  /// The project file this tab was opened from.
  final String path;

  /// The live session behind this tab.
  final ProjectSessionHandle session;

  /// The project's display name, once known.
  final String? name;

  /// Whether this tab holds unsaved changes.
  final bool dirty;

  /// What this tab is currently doing, when it is doing something visible.
  final String? activity;

  /// The group this tab was put in, when it was put in one.
  ///
  /// An ID, not a name: renaming a group is normal, and a tab holding the old name
  /// would be stranded by the rename.
  final String? groupId;

  /// The tab's label: the project's name once known, else the file's name.
  ///
  /// The fallback splits on **both** separators rather than on
  /// `Platform.pathSeparator`. A path can arrive with either: the Rust session
  /// file stores what the picker gave it, and a project opened on one platform and
  /// copied to another keeps its own shape. Splitting on the local separator alone
  /// meant that on Windows a `/`-separated path was never split at all, so the tab
  /// showed the whole path — caught by this lane failing on the Windows host only.
  String get title {
    final known = name;
    if (known != null && known.isNotEmpty) return known;
    final cut = path.lastIndexOf(RegExp(r'[/\\]'));
    return cut < 0 ? path : path.substring(cut + 1);
  }

  ProjectTab copyWith({
    String? name,
    bool? dirty,
    String? activity,
    bool clearActivity = false,
    String? groupId,
    bool clearGroup = false,
  }) {
    return ProjectTab(
      id: id,
      path: path,
      session: session,
      name: name ?? this.name,
      dirty: dirty ?? this.dirty,
      activity: clearActivity ? null : (activity ?? this.activity),
      groupId: clearGroup ? null : (groupId ?? this.groupId),
    );
  }
}

/// A named set of tabs in the strip.
///
/// A LABEL, not a container. A container would have to own an order inside itself,
/// so collapsing it would have to remember where its tabs sat among the ungrouped
/// ones, and deleting it would have to decide what happens to the tabs inside. As a
/// label, collapsing changes only what is drawn and DELETING A GROUP CANNOT CLOSE A
/// TAB — the tabs become ungrouped, which is the only outcome that cannot lose
/// unsaved work. Same decision as the Rust session model, for the same reason.
@immutable
class ProjectTabGroup {
  const ProjectTabGroup({
    required this.id,
    required this.name,
    this.collapsed = false,
  });

  final String id;
  final String name;
  final bool collapsed;

  ProjectTabGroup copyWith({String? name, bool? collapsed}) => ProjectTabGroup(
    id: id,
    name: name ?? this.name,
    collapsed: collapsed ?? this.collapsed,
  );
}

/// One drawn item in the strip: a group heading, or a tab.
///
/// The strip cannot be built from the tab list alone once groups exist: a group's
/// heading belongs BETWEEN tabs, and a collapsed group has no drawn tab at all, so
/// its heading has to be its own item or the only control that can expand the group
/// disappears with it.
@immutable
class ProjectTabStripEntry {
  const ProjectTabStripEntry.heading(ProjectTabGroup this.group) : tab = null;
  const ProjectTabStripEntry.tab(ProjectTab this.tab) : group = null;

  final ProjectTabGroup? group;
  final ProjectTab? tab;

  bool get isHeading => group != null;
}

/// The row of open projects, and which one is in front.
///
/// Deliberately a plain model rather than state on the widget: the rules below
/// are the ones that decide whether tab switching loses work, and they have to be
/// testable without a widget tree.
///
/// Order is content — a drag is a decision — and closing the active tab activates
/// its right-hand neighbour, or its left when it was last, which is what every tab
/// strip does. Closing the last tab leaves nothing active rather than an `active`
/// id that names nothing.
@immutable
class ProjectTabs {
  const ProjectTabs({
    this.tabs = const [],
    this.activeId,
    this.groups = const [],
  });

  final List<ProjectTab> tabs;
  final String? activeId;
  final List<ProjectTabGroup> groups;

  static const ProjectTabs empty = ProjectTabs();

  /// Bounds shared with the Rust workspace session model, so the strip cannot
  /// accept a group that fails to persist and disappears on the next launch.
  static const int maxGroups = 32;
  static const int maxGroupNameBytes = 48;

  bool get isEmpty => tabs.isEmpty;
  bool get isNotEmpty => tabs.isNotEmpty;

  ProjectTab? get active {
    final id = activeId;
    if (id == null) return null;
    for (final tab in tabs) {
      if (tab.id == id) return tab;
    }
    return null;
  }

  ProjectTab? tabFor(String id) {
    for (final tab in tabs) {
      if (tab.id == id) return tab;
    }
    return null;
  }

  ProjectTab? tabForPath(String path) {
    for (final tab in tabs) {
      if (tab.path == path) return tab;
    }
    return null;
  }

  int get dirtyCount => tabs.where((tab) => tab.dirty).length;

  /// Opens a project, or brings forward the tab already holding it.
  ///
  /// A project is never open in two tabs. Two tabs on one file would each hold
  /// their own session and the second save would silently discard the first tab's
  /// work — the same rule the Rust session model enforces, for the same reason.
  ProjectTabs open(ProjectTab tab) {
    for (final existing in tabs) {
      if (existing.id == tab.id || existing.path == tab.path) {
        return ProjectTabs(tabs: tabs, activeId: existing.id, groups: groups);
      }
    }
    return ProjectTabs(tabs: [...tabs, tab], activeId: tab.id, groups: groups);
  }

  /// Closes a tab and chooses what becomes active.
  ProjectTabs close(String id) {
    final index = tabs.indexWhere((tab) => tab.id == id);
    if (index < 0) return this;
    final remaining = [...tabs]..removeAt(index);
    if (activeId != id) {
      return ProjectTabs(tabs: remaining, activeId: activeId, groups: groups);
    }
    if (remaining.isEmpty) {
      return ProjectTabs(tabs: remaining, activeId: null, groups: groups);
    }
    final next = index < remaining.length
        ? remaining[index]
        : remaining[index - 1];
    return ProjectTabs(tabs: remaining, activeId: next.id, groups: groups);
  }

  /// Makes a tab active.
  ProjectTabs activate(String id) {
    if (tabFor(id) == null) return this;
    return ProjectTabs(tabs: tabs, activeId: id, groups: groups);
  }

  /// Moves a tab to a new position without changing which tab is in front.
  ///
  /// A drag is a spatial decision, not a focus decision.
  ProjectTabs move(String id, int to) {
    final from = tabs.indexWhere((tab) => tab.id == id);
    if (from < 0) return this;
    final target = to.clamp(0, tabs.length - 1);
    if (from == target) return this;
    final reordered = [...tabs];
    final tab = reordered.removeAt(from);
    reordered.insert(target, tab);
    return ProjectTabs(tabs: reordered, activeId: activeId, groups: groups);
  }

  /// Moves a tab to a position in the VISIBLE order.
  ///
  /// Needed because a collapsed group hides rows: the strip reports a drag between
  /// two visible slots, and the model stores the FULL order. Translating here rather
  /// than in the widget is what makes the two agree, and it is the only place that
  /// can be tested without a tree.
  ProjectTabs moveWithinVisible(String id, int to) {
    final visible = this.visible;
    final from = visible.indexWhere((tab) => tab.id == id);
    if (from < 0) return this;
    final target = to.clamp(0, visible.length - 1);
    if (from == target) return this;
    final movingIndex = tabs.indexWhere((tab) => tab.id == id);
    final rest = [...visible]..removeAt(from);
    final int insertAt;
    if (target == 0) {
      insertAt = 0;
    } else {
      // Land immediately after the tab that now precedes it, in FULL order.
      final anchorIndex = tabs.indexWhere(
        (tab) => tab.id == rest[target - 1].id,
      );
      insertAt =
          (anchorIndex > movingIndex ? anchorIndex - 1 : anchorIndex) + 1;
    }
    final reordered = [...tabs];
    reordered.insert(insertAt, reordered.removeAt(movingIndex));
    return ProjectTabs(tabs: reordered, activeId: activeId, groups: groups);
  }

  /// Replaces one tab's derived state, keeping its position and session.
  ProjectTabs update(String id, ProjectTab Function(ProjectTab tab) change) {
    var changed = false;
    final updated = tabs.map((tab) {
      if (tab.id != id) return tab;
      changed = true;
      return change(tab);
    }).toList();
    if (!changed) return this;
    return ProjectTabs(tabs: updated, activeId: activeId, groups: groups);
  }

  /// The group a tab is in, when it is in one that still exists.
  ProjectTabGroup? groupFor(String id) {
    final groupId = tabFor(id)?.groupId;
    if (groupId == null) return null;
    for (final group in groups) {
      if (group.id == groupId) return group;
    }
    return null;
  }

  /// Makes a group and returns the new model with it.
  ///
  /// The ID is derived from the name and a counter rather than random, so a lane can
  /// assert it. Two groups with the same name are allowed on purpose: the ID is what
  /// identifies a group, and two people sharing a workspace may both have an "Episode".
  ProjectTabs createGroup(String name) {
    final trimmed = name.trim();
    if (trimmed.isEmpty ||
        utf8.encode(trimmed).length > maxGroupNameBytes ||
        groups.length >= maxGroups) {
      return this;
    }
    var suffix = 1;
    var id = 'group-${_slug(trimmed)}';
    while (groups.any((group) => group.id == id)) {
      id = 'group-${_slug(trimmed)}-${++suffix}';
    }
    return ProjectTabs(
      tabs: tabs,
      activeId: activeId,
      groups: [
        ...groups,
        ProjectTabGroup(id: id, name: trimmed),
      ],
    );
  }

  /// Deletes a group, leaving every tab in it OPEN and ungrouped.
  ///
  /// The decision the type exists to make possible: the person asked to tidy the
  /// STRIP, and closing a project is a different gesture that can discard unsaved work.
  ProjectTabs deleteGroup(String id) {
    if (!groups.any((group) => group.id == id)) return this;
    return ProjectTabs(
      tabs: [
        for (final tab in tabs)
          tab.groupId == id ? tab.copyWith(clearGroup: true) : tab,
      ],
      activeId: activeId,
      groups: [
        for (final group in groups)
          if (group.id != id) group,
      ],
    );
  }

  /// Renames a group, keeping every tab that points at it.
  ProjectTabs renameGroup(String id, String name) {
    final trimmed = name.trim();
    if (trimmed.isEmpty || utf8.encode(trimmed).length > maxGroupNameBytes) {
      return this;
    }
    return ProjectTabs(
      tabs: tabs,
      activeId: activeId,
      groups: [
        for (final group in groups)
          group.id == id ? group.copyWith(name: trimmed) : group,
      ],
    );
  }

  /// Collapses or expands a group.
  ///
  /// Nothing is closed: a collapsed group's tabs are still open, they are simply not
  /// drawn, because hiding a row must not be the same gesture as quitting a project.
  ProjectTabs setGroupCollapsed(String id, bool collapsed) {
    return ProjectTabs(
      tabs: tabs,
      activeId: activeId,
      groups: [
        for (final group in groups)
          group.id == id ? group.copyWith(collapsed: collapsed) : group,
      ],
    );
  }

  /// Puts one tab in a group, or takes it out with null.
  ProjectTabs assignGroup(String id, String? groupId) {
    if (tabFor(id) == null) return this;
    if (groupId != null && !groups.any((group) => group.id == groupId)) {
      return this;
    }
    final updated = update(
      id,
      (tab) => groupId == null
          ? tab.copyWith(clearGroup: true)
          : tab.copyWith(groupId: groupId),
    );
    if (groupId == null) return updated;
    final moving = updated.tabFor(id);
    if (moving == null) return updated;
    final rest = [...updated.tabs]..removeWhere((tab) => tab.id == id);
    final lastMember = rest.lastIndexWhere((tab) => tab.groupId == groupId);
    if (lastMember < 0) return updated;
    rest.insert(lastMember + 1, moving);
    return ProjectTabs(tabs: rest, activeId: activeId, groups: groups);
  }

  /// What the strip draws, in order: a heading for each run of grouped tabs, then
  /// the tabs a collapsed group leaves visible.
  ///
  /// A collapsed group's heading is emitted even though none of its tabs are: a strip
  /// that hid the heading too would have no control left to expand the group with, so
  /// collapsing would be a one-way action. That failure was caught by the strip's own
  /// lane, not by the model's.
  List<ProjectTabStripEntry> get stripEntries {
    final entries = <ProjectTabStripEntry>[];
    final emitted = <String>{};
    for (final tab in tabs) {
      final group = _groupOf(tab);
      if (group != null && emitted.add(group.id)) {
        entries.add(ProjectTabStripEntry.heading(group));
      }
      if (tab.id == activeId || group == null || !group.collapsed) {
        entries.add(ProjectTabStripEntry.tab(tab));
      }
    }
    // An empty group is still a label the person made; drawing its heading keeps
    // rename/delete reachable instead of leaving an invisible entity behind.
    for (final group in groups) {
      if (emitted.add(group.id)) {
        entries.add(ProjectTabStripEntry.heading(group));
      }
    }
    return entries;
  }

  ProjectTabGroup? _groupOf(ProjectTab tab) {
    final id = tab.groupId;
    if (id == null) return null;
    for (final group in groups) {
      if (group.id == id) return group;
    }
    return null;
  }

  /// The tabs the strip should draw, honouring every collapsed group.
  ///
  /// The ACTIVE tab is drawn even when its group is collapsed: a strip that hides the
  /// tab in front is a strip that shows nothing while an editor is open behind it.
  List<ProjectTab> get visible => [
    for (final entry in stripEntries)
      if (entry.tab != null) entry.tab!,
  ];

  static String _slug(String text) {
    final buffer = StringBuffer();
    for (final unit in text.toLowerCase().codeUnits) {
      final isWord =
          (unit >= 0x61 && unit <= 0x7a) || (unit >= 0x30 && unit <= 0x39);
      buffer.write(isWord ? String.fromCharCode(unit) : '-');
    }
    final slug = buffer
        .toString()
        .replaceAll(RegExp('-+'), '-')
        .replaceAll(RegExp(r'^-|-$'), '');
    return slug.isEmpty ? 'group' : slug;
  }

  /// The tabs whose work would be lost if the app closed now.
  ///
  /// A shell asks this before quitting rather than asking each session: the
  /// question "is anything unsaved" must be one question with one answer, or a
  /// prompt ends up firing for the wrong tab or for none.
  List<ProjectTab> get unsaved => tabs.where((tab) => tab.dirty).toList();
}
