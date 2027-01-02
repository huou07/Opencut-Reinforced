import 'dart:convert';

import 'package:web/web.dart' as web;

import '../project/remote_project_gateway.dart';
import '../project/web_surface_transport.dart';
import 'session_restore.dart';

/// What a browser restores: the project the host has open.
///
/// A page did not open these projects and has no directory to restore a tab list
/// from, so its session is not a memory — it is a read of `/api/session`. One tab,
/// named by the host's own path, is what makes the window's editor the page's
/// editor: the shell's ordinary restore path opens it, and every screen behind it
/// is the same screen the desktop runs.
///
/// Saving is deliberately a no-op. The tab list belongs to the window on the host;
/// a page that wrote one would be naming projects it cannot open, and a host
/// restart would then restore a second window that does not exist.
SessionStore defaultSessionStore() => HostSessionStore(WebSurfaceTransport());

/// Reads the host's open projects as the tabs this page shows.
///
/// The host is a workspace now: `/api/session` carries every open project and
/// which one is in front, so a reload restores the strip instead of collapsing
/// to one tab. The flat fields remain the fallback for a host that predates it.
class HostSessionStore implements SessionStore {
  HostSessionStore(this._transport);

  final RemoteProjectTransport _transport;

  static const _groupsKey = 'or.workspace.groups.v1';

  List<RememberedGroup> _storedGroups() {
    try {
      final raw = web.window.localStorage.getItem(_groupsKey);
      if (raw == null || raw.isEmpty) return const [];
      final decoded = jsonDecode(raw);
      if (decoded is! Map) return const [];
      final groups = decoded['groups'];
      if (groups is! List) return const [];
      final result = <RememberedGroup>[];
      for (final item in groups) {
        if (item is! Map) continue;
        final id = item['id'];
        final name = item['name'];
        if (id is! String || id.isEmpty || name is! String || name.isEmpty) {
          continue;
        }
        result.add(
          RememberedGroup(
            id: id,
            name: name,
            collapsed: item['collapsed'] == true,
          ),
        );
      }
      return result;
    } catch (_) {
      return const [];
    }
  }

  Map<String, String> _storedAssignments() {
    try {
      final raw = web.window.localStorage.getItem(_groupsKey);
      if (raw == null || raw.isEmpty) return const {};
      final decoded = jsonDecode(raw);
      if (decoded is! Map) return const {};
      final assignments = decoded['assignments'];
      if (assignments is! Map) return const {};
      return {
        for (final entry in assignments.entries)
          if (entry.key is String && entry.value is String)
            entry.key as String: entry.value as String,
      };
    } catch (_) {
      return const {};
    }
  }

  String? _groupFor(String projectId, Set<String> validIds) {
    final id = _storedAssignments()[projectId];
    return id != null && validIds.contains(id) ? id : null;
  }

  Map<String, Object?> _storedWorkspace() {
    try {
      final raw = web.window.localStorage.getItem(_groupsKey);
      if (raw == null || raw.isEmpty) return const {};
      final decoded = jsonDecode(raw);
      return decoded is Map ? Map<String, Object?>.from(decoded) : const {};
    } catch (_) {
      return const {};
    }
  }

  List<String> _storedOrder() {
    final raw = _storedWorkspace()['order'];
    if (raw is! List) return const [];
    return [
      for (final id in raw)
        if (id is String && id.isNotEmpty) id,
    ];
  }

  Map<String, Map<String, Object?>> _storedViews() {
    final raw = _storedWorkspace()['views'];
    if (raw is! Map) return const {};
    final result = <String, Map<String, Object?>>{};
    for (final entry in raw.entries) {
      if (entry.key is String && entry.value is Map) {
        result[entry.key as String] = Map<String, Object?>.from(
          entry.value as Map,
        );
      }
    }
    return result;
  }

  RememberedTab _rememberedTab({
    required String project,
    required String path,
    required String? projectInstanceId,
    required String? name,
    required String? groupId,
    required Map<String, Map<String, Object?>> views,
  }) {
    final view = views[project];
    return RememberedTab(
      projectId: project,
      projectInstanceId: projectInstanceId,
      path: path,
      name: name,
      groupId: groupId,
      playhead: view?['playhead'] is String
          ? view!['playhead'] as String
          : null,
      selectedClipId: view?['selectedClipId'] is String
          ? view!['selectedClipId'] as String
          : null,
      selectedTrackId: view?['selectedTrackId'] is String
          ? view!['selectedTrackId'] as String
          : null,
      scrollPixels: view?['scrollPixels'] is int
          ? view!['scrollPixels'] as int
          : 0,
      zoomPerMille: view?['zoomPerMille'] is int
          ? view!['zoomPerMille'] as int
          : 0,
    );
  }

  @override
  Future<RememberedSession> load() async {
    try {
      final session = await _transport.get('/api/session');
      final groups = _storedGroups();
      final validIds = groups.map((group) => group.id).toSet();
      final views = _storedViews();
      final order = _storedOrder();
      final tabs = <RememberedTab>[];
      String? activeId;
      final rawTabs = session['tabs'];
      if (rawTabs is List) {
        for (final item in rawTabs) {
          if (item is! Map) continue;
          final project = item['project_id'];
          if (project is! String || project.isEmpty) continue;
          final path = item['path'];
          final instance = item['project_instance_id'];
          tabs.add(
            _rememberedTab(
              project: project,
              projectInstanceId: instance is String && instance.isNotEmpty
                  ? instance
                  : null,
              path: path is String && path.isNotEmpty ? path : 'host://open',
              name:
                  item['name'] is String && (item['name'] as String).isNotEmpty
                  ? item['name'] as String
                  : null,
              groupId: _groupFor(project, validIds),
              views: views,
            ),
          );
          if (item['active'] == true) activeId = project;
        }
      }
      if (tabs.isNotEmpty) {
        if (order.isNotEmpty) {
          final rank = <String, int>{
            for (var i = 0; i < order.length; i++) order[i]: i,
          };
          final indexed = tabs.indexed.toList()
            ..sort((left, right) {
              final leftRank = rank[left.$2.projectId] ?? order.length;
              final rightRank = rank[right.$2.projectId] ?? order.length;
              final byRank = leftRank.compareTo(rightRank);
              return byRank != 0 ? byRank : left.$1.compareTo(right.$1);
            });
          tabs
            ..clear()
            ..addAll(indexed.map((entry) => entry.$2));
        }
        return RememberedSession(
          tabs: tabs,
          activeProjectId: activeId,
          groups: groups,
        );
      }
      final project = session['project_id'];
      if (project is! String || project.isEmpty) return RememberedSession.empty;
      final path = session['path'];
      final instance = session['project_instance_id'];
      final groupId = _groupFor(project, validIds);
      return RememberedSession(
        tabs: [
          _rememberedTab(
            project: project,
            projectInstanceId: instance is String && instance.isNotEmpty
                ? instance
                : null,
            // A host that opened a project from bytes has no path, and a tab keyed
            // by the empty string would collide with "no project"; the scheme-shaped
            // name is unambiguous and never checked against the file system.
            path: path is String && path.isNotEmpty ? path : 'host://open',
            name:
                session['name'] is String &&
                    (session['name'] as String).isNotEmpty
                ? session['name'] as String
                : null,
            groupId: groupId,
            views: views,
          ),
        ],
        activeProjectId: project,
        groups: groups,
      );
    } catch (_) {
      // A host still opening answers nothing useful; the shell shows its home
      // surface, which names the state rather than pretending a project is open.
      return RememberedSession.empty;
    }
  }

  /// The browser has no local file to watch: the host's workspace events reach
  /// the page through the Web Remote transport's `workspace_changed` frame,
  /// which the shell already listens to.
  @override
  Stream<void>? watch() => null;

  /// The host owns the open tabs; the browser owns the tab ORDER, GROUP labels
  /// and per-tab view, which are this window's arrangement rather than host
  /// project content.
  @override
  Future<void> save(RememberedSession session) async {
    try {
      final assignments = <String, String>{};
      final views = <String, Object?>{};
      for (final tab in session.tabs) {
        final group = tab.groupId;
        if (group != null && group.isNotEmpty) {
          assignments[tab.projectId] = group;
        }
        views[tab.projectId] = {
          'playhead': tab.playhead ?? '',
          'selectedClipId': tab.selectedClipId ?? '',
          'selectedTrackId': tab.selectedTrackId ?? '',
          'scrollPixels': tab.scrollPixels,
          'zoomPerMille': tab.zoomPerMille,
        };
      }
      final groups = [
        for (final group in session.groups)
          {'id': group.id, 'name': group.name, 'collapsed': group.collapsed},
      ];
      web.window.localStorage.setItem(
        _groupsKey,
        jsonEncode({
          'groups': groups,
          'assignments': assignments,
          'order': [for (final tab in session.tabs) tab.projectId],
          'views': views,
        }),
      );
    } catch (_) {
      // A browser with storage disabled still has the host's tab list; a group
      // label is a convenience and must not break closing or saving a project.
    }
  }
}
