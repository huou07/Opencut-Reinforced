/// The one list of keyboard shortcuts the app shows anywhere.
///
/// It lives here, not in `lib/shell/shortcut_sheet.dart`, because two surfaces
/// draw it: the sheet (`?`) and the Library guide. Both read this list, so a
/// chord is written once and cannot say one thing in the sheet and another in
/// the guide — which is what happened when the guide kept its own 24-row copy
/// and told a first-time user the bracket keys zoom (they seek five seconds).
///
/// The source of truth for what a key DOES is still the two maps in
/// `lib/shell/app_shell.dart` (`_alwaysShortcuts`, `_editingShortcuts`); this is
/// the readable mirror, and `test/shortcut_sheet_test.dart` checks the mirror in
/// both directions: every bound key is listed, and every chord listed dispatches.
///
/// Nothing here imports Flutter, so `lib/library/usage_guide.dart` can use it
/// without taking an edge to `lib/shell/`.
library;

/// One row of the keyboard list.
class OrShortcut {
  const OrShortcut(this.keys, this.action);

  /// How the key is written on screen, in the order a user presses it.
  final String keys;
  final String action;
}

/// One named group of rows.
class OrShortcutGroup {
  const OrShortcutGroup(this.title, this.rows);

  final String title;
  final List<OrShortcut> rows;
}

/// Everything the app binds, written the way a beginner reads a keyboard.
///
/// A new binding belongs in both this list and the two maps; the mirror was
/// silent about its second direction for a year, so `test/shortcut_sheet_test.dart`
/// now presses every chord written here rather than trusting the spelling.
const List<OrShortcutGroup> orShortcutGroups = [
  OrShortcutGroup('Start', [
    OrShortcut('Ctrl/⌘ K', 'Command palette'),
    OrShortcut('Ctrl/⌘ N', 'New project'),
    OrShortcut('Ctrl/⌘ O', 'Open project'),
    OrShortcut('Ctrl/⌘ I', 'Import media'),
    OrShortcut('Ctrl/⌘ ⇧ I', 'Import a folder'),
    OrShortcut('Ctrl/⌘ ,', 'Settings'),
  ]),
  OrShortcutGroup('While editing', [
    OrShortcut('Ctrl/⌘ S', 'Save'),
    OrShortcut('Ctrl/⌘ ⇧ S', 'Save as a new project'),
    OrShortcut('Ctrl/⌘ E', 'Export'),
    OrShortcut('Ctrl/⌘ Z', 'Undo'),
    OrShortcut('Ctrl/⌘ ⇧ Z', 'Redo'),
    OrShortcut('Ctrl/⌘ D', 'Duplicate the selected clip'),
    OrShortcut('Ctrl/⌘ ⇧ A', 'Show the assistant'),
    OrShortcut('Ctrl/⌘ B  or  S', 'Split at the playhead'),
    OrShortcut('Delete', 'Delete the selected clip'),
    OrShortcut('⇧ Delete', 'Ripple delete the selected clip'),
    OrShortcut('C  /  V', 'Blade mode  /  select mode'),
    // The command forms are the ones that copy a clip rather than arm the
    // blade. They were bound (`CopyClipIntent`/`PasteClipIntent`) and printed
    // nowhere — not here, not in a menu label — so a person could only find
    // them by guessing the chord the rest of the world uses.
    OrShortcut('Ctrl/⌘ C  /  Ctrl/⌘ V', 'Copy  /  paste the selected clip'),
    OrShortcut('M', 'Add a marker at the playhead'),
    OrShortcut('A', 'Stagger the selected clips'),
    OrShortcut('Esc', 'Clear the selection'),
  ]),
  OrShortcutGroup('Playback', [
    OrShortcut('Space', 'Play or pause'),
    OrShortcut('←  /  →', 'Move one second'),
    OrShortcut('⇧ ←  /  ⇧ →', 'Step one frame'),
    OrShortcut('[  /  ]', 'Move five seconds'),
    OrShortcut(',  /  .', 'Step one frame'),
  ]),
  OrShortcutGroup('Timeline and view', [
    OrShortcut('+  /  −', 'Zoom the timeline'),
    OrShortcut('F5', 'Fit the timeline'),
    OrShortcut('G', 'Composition guides'),
    OrShortcut('⇧ M', 'Place the selected clip\'s mask'),
    OrShortcut('P', 'Place the selected clip\'s corners'),
    OrShortcut('Alt ← ↑ → ↓', 'Nudge the selected clip'),
    OrShortcut('1 2 3 4', 'Media, Text, Audio, Motion'),
    OrShortcut('Shift + scroll', 'Scroll the timeline sideways'),
  ]),
  OrShortcutGroup('Help', [OrShortcut('?  or  Ctrl/⌘ /', 'This list')]),
];

/// The same chord, with the command modifier written for one host.
///
/// The rows above spell the modifier "Ctrl/⌘" because one sheet serves every
/// platform; a page that has already told the reader which machine they are on
/// should not keep saying both. Nothing else in a chord changes.
String shortcutKeysForHost(String keys, {required bool isMacOS}) =>
    keys.replaceAll('Ctrl/⌘', isMacOS ? 'Cmd' : 'Ctrl');
