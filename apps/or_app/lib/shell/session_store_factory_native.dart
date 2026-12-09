import 'session_restore.dart';

/// The session store a native target uses: the support directory, through Rust.
SessionStore defaultSessionStore() => PersistentSessionStore();
