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
  }) {
    return ProjectTab(
      id: id,
      path: path,
      session: session,
      name: name ?? this.name,
      dirty: dirty ?? this.dirty,
      activity: clearActivity ? null : (activity ?? this.activity),
    );
  }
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
  const ProjectTabs({this.tabs = const [], this.activeId});

  final List<ProjectTab> tabs;
  final String? activeId;

  static const ProjectTabs empty = ProjectTabs();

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
        return ProjectTabs(tabs: tabs, activeId: existing.id);
      }
    }
    return ProjectTabs(tabs: [...tabs, tab], activeId: tab.id);
  }

  /// Closes a tab and chooses what becomes active.
  ProjectTabs close(String id) {
    final index = tabs.indexWhere((tab) => tab.id == id);
    if (index < 0) return this;
    final remaining = [...tabs]..removeAt(index);
    if (activeId != id) {
      return ProjectTabs(tabs: remaining, activeId: activeId);
    }
    if (remaining.isEmpty) {
      return ProjectTabs(tabs: remaining, activeId: null);
    }
    final next = index < remaining.length
        ? remaining[index]
        : remaining[index - 1];
    return ProjectTabs(tabs: remaining, activeId: next.id);
  }

  /// Makes a tab active.
  ProjectTabs activate(String id) {
    if (tabFor(id) == null) return this;
    return ProjectTabs(tabs: tabs, activeId: id);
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
    return ProjectTabs(tabs: reordered, activeId: activeId);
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
    return ProjectTabs(tabs: updated, activeId: activeId);
  }

  /// The tabs whose work would be lost if the app closed now.
  ///
  /// A shell asks this before quitting rather than asking each session: the
  /// question "is anything unsaved" must be one question with one answer, or a
  /// prompt ends up firing for the wrong tab or for none.
  List<ProjectTab> get unsaved => tabs.where((tab) => tab.dirty).toList();
}
