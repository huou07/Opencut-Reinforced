import 'recent_projects.dart';

/// The index a native target uses: one file in the application's support directory.
RecentProjectStore defaultRecentProjectStore() =>
    PersistentRecentProjectStore();
