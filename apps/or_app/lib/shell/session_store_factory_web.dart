import 'session_restore.dart';

/// The session store a browser uses: none.
///
/// It answers an empty session and accepts a save without keeping it, because the
/// tab list describes windows this page is not. Restoring it would offer a person a
/// project the host does not have open.
SessionStore defaultSessionStore() => MemorySessionStore();
