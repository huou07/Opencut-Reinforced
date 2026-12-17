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

  @override
  Future<RememberedSession> load() async {
    try {
      final session = await _transport.get('/api/session');
      final tabs = <RememberedTab>[];
      String? activeId;
      final rawTabs = session['tabs'];
      if (rawTabs is List) {
        for (final item in rawTabs) {
          if (item is! Map) continue;
          final project = item['project_id'];
          if (project is! String || project.isEmpty) continue;
          final path = item['path'];
          tabs.add(
            RememberedTab(
              projectId: project,
              path: path is String && path.isNotEmpty ? path : 'host://open',
            ),
          );
          if (item['active'] == true) activeId = project;
        }
      }
      if (tabs.isNotEmpty) {
        return RememberedSession(tabs: tabs, activeProjectId: activeId);
      }
      final project = session['project_id'];
      if (project is! String || project.isEmpty) return RememberedSession.empty;
      final path = session['path'];
      return RememberedSession(
        tabs: [
          RememberedTab(
            projectId: project,
            // A host that opened a project from bytes has no path, and a tab keyed
            // by the empty string would collide with "no project"; the scheme-shaped
            // name is unambiguous and never checked against the file system.
            path: path is String && path.isNotEmpty ? path : 'host://open',
          ),
        ],
        activeProjectId: project,
      );
    } catch (_) {
      // A host still opening answers nothing useful; the shell shows its home
      // surface, which names the state rather than pretending a project is open.
      return RememberedSession.empty;
    }
  }

  @override
  Future<void> save(RememberedSession session) async {}
}
