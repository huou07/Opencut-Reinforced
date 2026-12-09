// Where the editor's preferences live on the running platform.
//
// A native target has a support directory from `path_provider`. A browser has no
// file system at all: `getApplicationSupportDirectory()` answers
// "Unsupported operation: _Namespace" the moment it is asked, which is what a
// `flutter test --platform chrome` run of `test/editor_settings_test.dart` showed
// on 2026-12-09 for three lanes. The store already accepts a loader and a saver,
// so the browser supplies those instead of a directory and the store itself is
// unchanged.
export 'editor_settings_factory_native.dart'
    if (dart.library.js_interop) 'editor_settings_factory_web.dart';
