import 'package:web/web.dart' as web;

import 'recent_projects.dart';

/// The key the index lives under. Named after the file the native store writes so
/// a reader can tell the two apart from the browser's own storage list.
const String recentProjectsStorageKey = 'or.recent-projects.v1.json';

/// The index a browser uses.
RecentProjectStore defaultRecentProjectStore() => PersistentRecentProjectStore(
  reader: () async => web.window.localStorage.getItem(recentProjectsStorageKey),
  writer: (String text) async =>
      web.window.localStorage.setItem(recentProjectsStorageKey, text),
);
