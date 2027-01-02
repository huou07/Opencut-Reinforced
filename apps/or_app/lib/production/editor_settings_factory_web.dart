import 'dart:convert';

import 'package:web/web.dart' as web;

import 'editor_settings.dart';

/// Where the browser copy lives. One key, not one key per field: the file the
/// native store writes is one JSON object, and a person switching between the
/// window and the page must not find two different shapes of the same settings.
const String editorSettingsStorageKey = 'or.editor-settings.json';

/// The store a browser uses: `localStorage`, which outlives the tab exactly as the
/// file outlives the window. One instance per page so the store's cache is
/// shared by the shell and Settings.
EditorSettingsStore defaultEditorSettingsStore() =>
    _defaultStore ??= EditorSettingsStore(
      loader: loadBrowserEditorSettings,
      saver: saveBrowserEditorSettings,
    );

EditorSettingsStore? _defaultStore;

/// Reads the stored JSON, or the defaults when nothing (or nothing readable) is
/// there.
///
/// A corrupt value is treated like a missing one, which is what the native store
/// does with an unparseable file: losing a preference is recoverable, refusing to
/// start Settings is not.
Future<EditorSettings> loadBrowserEditorSettings() async {
  final raw = web.window.localStorage.getItem(editorSettingsStorageKey);
  if (raw == null || raw.isEmpty) return const EditorSettings();
  try {
    return EditorSettings.fromJson(jsonDecode(raw));
  } catch (_) {
    // Same rule as the native read: a value that cannot be understood is treated
    // as absent. Losing a preference is recoverable; refusing to open Settings is
    // not.
    return const EditorSettings();
  }
}

/// Writes the settings as the same JSON object the native store writes.
Future<void> saveBrowserEditorSettings(EditorSettings settings) async {
  web.window.localStorage.setItem(
    editorSettingsStorageKey,
    jsonEncode(settings.toJson()),
  );
}
