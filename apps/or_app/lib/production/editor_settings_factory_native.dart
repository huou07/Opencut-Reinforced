import 'editor_settings.dart';

/// The store a native target uses: one JSON file in the application's support
/// directory.
///
/// One process-wide instance, so a read at launch and every later surface read
/// share the store's file-stamp cache instead of each surface constructing its
/// own store and re-reading `editor-settings.json` (measured 2026-12-28: the
/// shell and `main()` each read it, and Settings/Export read it again).
EditorSettingsStore defaultEditorSettingsStore() =>
    _defaultStore ??= EditorSettingsStore();

EditorSettingsStore? _defaultStore;
