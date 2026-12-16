import 'package:web/web.dart' as web;

import 'recent_projects.dart';

/// The recent-projects store a browser uses.
///
/// The list is a convenience the browser can keep without a host filesystem: paths
/// now name projects the host itself can open, and localStorage gives the Home
/// screen the same list across page reloads. The host still validates every path
/// and every file when it opens one.
const String _recentProjectsKey = 'or.recent-projects.v1';

RecentProjectStore defaultRecentProjectStore() => PersistentRecentProjectStore(
  reader: () async => web.window.localStorage.getItem(_recentProjectsKey),
  writer: (text) async {
    web.window.localStorage.setItem(_recentProjectsKey, text);
  },
);
