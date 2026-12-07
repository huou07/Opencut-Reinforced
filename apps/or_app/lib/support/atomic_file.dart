import 'dart:convert';
import 'dart:io';

/// One JSON file, replaced in a single step.
///
/// Every preference store in the app keeps one small JSON file in the support
/// directory, and each of them wrote it the same way — create the parent, write
/// `'${file.path}.tmp'`, rename — which is correct for ONE writer and wrong the
/// moment there are two. `editor-settings.json` alone is written by four
/// `EditorSettingsStore` instances (`apps/or_app/lib/main.dart`,
/// `apps/or_app/lib/shell/app_shell.dart`,
/// `apps/or_app/lib/screens/settings_screen.dart`,
/// `apps/or_app/lib/screens/editor_shell_preview_screen.dart`), and two saves in
/// the same instant share one temporary name: the first rename takes it and the
/// second answers `PathNotFoundException: Cannot rename file to '…/editor-settings.json',
/// path = '…/editor-settings.json.tmp'` — measured 2026-12-08 through a lane that
/// saves from two stores at once. Each store swallows the failure so the next
/// write still works, which means the preference is lost with no message at all.
///
/// The temporary name carries the process id and a counter, so two writers never
/// collide, and the temporary is removed if the rename fails — the shape
/// `apps/or_app/lib/project/recent_projects.dart` and
/// `apps/or_app/lib/assistant/agent_workspace.dart` already used.

int _sequence = 0;

/// Writes [json] to [file] so a reader sees either the previous content or the
/// new content, never a truncated file.
Future<void> writeJsonAtomically(File file, Object? json) async {
  await file.parent.create(recursive: true);
  final temporary = File(
    '${file.path}.$pid-${++_sequence}-${DateTime.now().microsecondsSinceEpoch}.tmp',
  );
  try {
    await temporary.writeAsString(jsonEncode(json), flush: true);
    await temporary.rename(file.path);
  } finally {
    if (await temporary.exists()) await temporary.delete();
  }
}

/// The same one-step replace for content that is already a string.
Future<void> writeStringAtomically(File file, String content) async {
  await file.parent.create(recursive: true);
  final temporary = File(
    '${file.path}.$pid-${++_sequence}-${DateTime.now().microsecondsSinceEpoch}.tmp',
  );
  try {
    await temporary.writeAsString(content, flush: true);
    await temporary.rename(file.path);
  } finally {
    if (await temporary.exists()) await temporary.delete();
  }
}
