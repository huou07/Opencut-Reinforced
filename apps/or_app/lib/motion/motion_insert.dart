/// One materialise-and-place attempt, in the words a person reads.
///
/// Three places do this: the library panel's **Add to timeline**, the same
/// panel's **Render again**, and a drag of a library asset onto the timeline in
/// `apps/or_app/lib/screens/editor_shell_preview_screen.dart`. Until 2026-12-09
/// each carried its own copy of the same three sentences — `'Open a project
/// before adding a motion clip.'`, `'Motion clip added to the timeline.'`,
/// `'The rendered clip could not be inserted.'` — and its own copy of the output
/// naming rule, which is the shape `busySentence` (evidence §56) and
/// `EXPORT_DESTINATION_IS_A_FOLDER` (§112) were each extracted to stop: two
/// spellings of one answer drift the first time somebody rewords one of them.
///
/// The control flow stays where it was. What is shared is the naming rule and
/// the sentences, not the panel's busy flag or the screen's drag data.
library;

/// Said when a motion clip is asked for with no project open, because the
/// rendered file needs somewhere to go.
const String motionNeedsProject = 'Open a project before adding a motion clip.';

/// Said when the clip landed on the timeline.
const String motionClipAdded = 'Motion clip added to the timeline.';

/// Said when the render landed but the timeline refused the clip that came out
/// of it — a different fact from a failed render, and a different sentence.
const String motionClipNotInserted = 'The rendered clip could not be inserted.';

/// Where one rendered motion clip goes, or null with no directory to put it in.
///
/// Milliseconds since the epoch, because two renders of the same asset in the
/// same second must not overwrite each other and the file is kept after the clip
/// is placed (see `MotionInsertLog`). The label is sanitised rather than trusted:
/// it comes from a library entry's name and ends up in a path.
String? motionOutputPath(String? directory, String label) {
  if (directory == null || directory.isEmpty) return null;
  final safe = label.replaceAll(RegExp(r'[^A-Za-z0-9_-]'), '-');
  final separator = directory.contains('\\') ? '\\' : '/';
  return '$directory$separator'
      'motion-$safe-${DateTime.now().millisecondsSinceEpoch}.mkv';
}

/// The sentence for a placed-or-refused motion clip.
String motionInsertSentence({required bool added}) =>
    added ? motionClipAdded : motionClipNotInserted;
