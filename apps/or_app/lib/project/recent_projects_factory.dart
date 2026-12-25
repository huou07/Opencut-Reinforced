// Where the recent-projects index lives on the running platform.
//
// The store keeps one JSON object: a version, and up to twelve locations. A native
// target writes it beside the editor's settings; a browser has no support
// directory, so it keeps the same object under one `localStorage` key. The store
// itself is unchanged — it already took its storage as two hooks.
export 'recent_projects_factory_native.dart'
    if (dart.library.js_interop) 'recent_projects_factory_web.dart';
