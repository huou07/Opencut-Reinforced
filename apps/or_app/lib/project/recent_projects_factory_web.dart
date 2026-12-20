import 'recent_projects.dart';
import 'remote_project_gateway.dart';
import 'web_surface_transport.dart';

/// The recent-projects index a browser reads: the host's canonical list.
///
/// The desktop window and the page share one `recent-projects.v1.json` on the
/// host, so the browser keeps no second database of project locations. Opening or
/// creating a project records it on the host through the same path; the page only
/// reads the result.
RecentProjectStore defaultRecentProjectStore() =>
    HostRecentProjectStore(WebSurfaceTransport());

class HostRecentProjectStore implements RecentProjectStore {
  HostRecentProjectStore(this.transport);

  final RemoteProjectTransport transport;

  @override
  Future<List<RecentProject>> load() async {
    try {
      final answer = await transport.get('/api/projects/recent');
      final raw = answer['projects'];
      if (raw is! List) return const [];
      final projects = <RecentProject>[];
      final seen = <String>{};
      for (final item in raw) {
        if (item is! Map) continue;
        final path = item['path'];
        if (path is! String || path.isEmpty || !seen.add(path)) continue;
        final name = item['name'];
        final lastOpened = item['lastOpened'];
        final openedAt = lastOpened is String
            ? DateTime.tryParse(lastOpened)
            : null;
        final fallbackName = path
            .split(RegExp(r'[/\\]'))
            .last
            .replaceFirst(RegExp(r'\.orproj$', caseSensitive: false), '');
        final project = RecentProject.tryParse({
          'path': path,
          'name': name is String && name.trim().isNotEmpty
              ? name
              : fallbackName,
          'lastOpened': (openedAt ?? DateTime.now()).toUtc().toIso8601String(),
        });
        if (project != null) projects.add(project);
        if (projects.length >= maxRecentProjects) break;
      }
      return List.unmodifiable(projects);
    } catch (_) {
      return const [];
    }
  }

  /// The host records recent projects when it opens or creates them; there is no
  /// second browser-side list to write.
  @override
  Future<List<RecentProject>> record({
    required String path,
    required String name,
    String? documentUri,
  }) => load();

  @override
  Future<List<RecentProject>> updateName({
    required String path,
    required String name,
    String? documentUri,
  }) => load();
}
