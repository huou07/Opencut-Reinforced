import 'recent_projects.dart';

/// The one project a browser can offer: the one the window has open.
///
/// A remembered *path* is meaningless here — the page cannot open a file on the host's
/// disk, and a row reading `/home/somebody/demo.orproj` would be an offer the page
/// cannot keep. What it can do is attach to the session the host already has, which is
/// what `/api/session` answers and what `RemoteProjectGateway.openProject` does.
///
/// So this store remembers nothing and offers exactly one row, with an empty `path`:
/// the attach is not a file open.
class HostWindowProjectStore implements RecentProjectStore {
  HostWindowProjectStore({DateTime Function()? now})
    : _now = now ?? DateTime.now;

  final DateTime Function() _now;

  /// What the one row says before the host has been asked anything.
  static const String rowName = 'The project this window has open';

  List<RecentProject> get _rows => [
    RecentProject(path: '', name: rowName, lastOpened: _now().toUtc()),
  ];

  @override
  Future<List<RecentProject>> load() async => _rows;

  @override
  Future<List<RecentProject>> record({
    required String path,
    required String name,
    String? documentUri,
  }) async => _rows;

  @override
  Future<List<RecentProject>> updateName({
    required String path,
    required String name,
    String? documentUri,
  }) async => _rows;
}

/// The recent-projects store a browser uses.
RecentProjectStore defaultRecentProjectStore() => HostWindowProjectStore();
