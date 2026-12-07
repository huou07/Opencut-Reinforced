/// The last name in a path, whatever separators it uses.
///
/// The app asked this question in five places and answered it three different
/// ways: `apps/or_app/lib/screens/workspace_panel.dart` split on `[/\\]` and took
/// the last piece, so `/a/b/` answered an empty string; the assistant's two
/// copies filtered empty pieces and the one in
/// `apps/or_app/lib/assistant/assistant_settings.dart` then called `.last`, which
/// throws `StateError` for `/` or an empty path;
/// `apps/or_app/lib/updates/update_installer.dart` looked for the platform's own
/// separator and `/`, so a Windows path read on Linux came back whole. Every one
/// of them is a file name shown to a person — the clip tooltip, the import status
/// line, the workspace list — so three answers is three names for one file.
///
/// A trailing separator names no file, so empty pieces are skipped: `/a/b/`
/// answers `b`, not `''`. A path with no piece at all (`''`, `/`, `..`) answers
/// itself rather than throwing, because every caller draws what it gets and a
/// name is the one thing that must not crash a panel.
String fileNameOf(String path) {
  final pieces = path
      .split(RegExp(r'[\\/]'))
      .where((piece) => piece.isNotEmpty)
      .toList();
  return pieces.isEmpty ? path : pieces.last;
}
