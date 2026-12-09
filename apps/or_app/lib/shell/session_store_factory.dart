// Where the window's tab list lives on the running platform.
//
// Native: one JSON file in the support directory, read and written through the Rust
// session model (`or_core::workspace_session`), which is where the format and the
// validation live. Browser: nowhere. The page did not open these projects and cannot
// restore a tab that belongs to a window on another machine; what it shows is the
// project the host has open, which it learns from `/api/session`. A browser that
// wrote a tab list of its own would be the second editor this work exists to avoid.
export 'session_store_factory_native.dart'
    if (dart.library.js_interop) 'session_store_factory_web.dart';
