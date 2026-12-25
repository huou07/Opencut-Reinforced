import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';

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
///
/// A unique temporary name is not enough on its own: POSIX lets twenty renames
/// onto one path run at once, but Windows answers
/// `PathAccessException: Cannot rename file to '…/editor-settings.json'
/// (OS Error: Access is denied, errno = 5)` when a second replace reaches a
/// destination another write is still holding — measured on the Windows gate of
/// 2026-12-08, on the lane that saves from twenty stores at once, while Debian and
/// macOS passed. So writes to ONE path are serialised inside the process, which is
/// where the four `EditorSettingsStore` instances live. Two PROCESSES writing the
/// same preference file still race, and that is a different problem (there is one
/// app per user).

int _sequence = 0;

/// The write in flight for each path, so a second save waits for the first.
final Map<String, Future<void>> _inFlight = <String, Future<void>>{};

/// Runs [body] after every earlier write to [file] has finished.
Future<void> _serialised(File file, Future<void> Function() body) {
  final key = file.path;
  final previous = _inFlight[key] ?? Future<void>.value();
  final next = previous.then((_) => body(), onError: (_) => body());
  _inFlight[key] = next;
  return next.whenComplete(() {
    if (identical(_inFlight[key], next)) _inFlight.remove(key);
  });
}

/// Writes [json] to [file] so a reader sees either the previous content or the
/// new content, never a truncated file.
Future<void> writeJsonAtomically(File file, Object? json) {
  final content = jsonEncode(json);
  return _serialised(file, () => _replace(file, content));
}

/// The same one-step replace for content that is already a string.
Future<void> writeStringAtomically(File file, String content) {
  return _serialised(file, () => _replace(file, content));
}

/// How long a refused replace keeps trying before it is reported.
///
/// Windows refuses `MoveFileEx` onto a destination another handle has open
/// (`Access is denied, errno = 5`), and this app's own readers hold that handle
/// for as long as it takes to parse a small JSON file. Measured on the Windows
/// gate of 2026-12-08: `a save is one step, so a reader never sees half a file`
/// failed with exactly that error while Debian and macOS passed, because POSIX
/// lets the rename through and the reader keeps the old inode.
///
/// A budget rather than a count, because the count is what got this wrong: eight
/// attempts from 4 ms waited half a second in total, and a lane whose reader loops
/// back to back never leaves a half-second gap — it failed again on the next gate.
/// Four seconds is longer than any parse a person waits through and still finite,
/// so a file another PROGRAM holds is reported instead of hanging the save.
@visibleForTesting
const Duration replaceBudget = Duration(seconds: 4);

/// The longest one retry waits.
///
/// This is the number that decides whether the retry works at all on Windows, and
/// a growing backoff is the wrong shape here: the handle denying the rename is
/// held for the microseconds a read takes, so a reader that reopens the file as
/// fast as it can close it will be missed by almost every sparse retry. Measured
/// on the Windows gate of 2026-12-08 with a cap of 250 ms — the same two lanes
/// failed twice in a row — while a tight, frequent retry inside the same budget
/// has hundreds of chances to land in the gap.
@visibleForTesting
const Duration replaceBackoffCap = Duration(milliseconds: 25);

/// How long the first retry waits; each further attempt doubles it up to
/// [replaceBackoffCap].
@visibleForTesting
const Duration replaceBackoff = Duration(milliseconds: 4);

/// How long an ABSENT file is treated as "the name is momentarily gone".
///
/// Two different failures hide behind one `FileSystemException`. A sharing
/// refusal means the file is there and another handle has it — retried for the
/// whole [replaceBudget]. Absence means the name is not there, which is a first
/// run on a healthy machine and a replace on Windows: `File.rename` there is
/// remove-then-rename, so between the two the destination does not exist.
/// Measured on the Windows gate of 2026-12-08: `Actual: [22, 91, 155, 170, 215,
/// 218]` — six of 230 reads answered "no directions" with nothing refused,
/// because `exists()` was asked in that gap.
///
/// Short on purpose: a first run pays it once, and a replace that takes longer
/// than this is not a replace, it is a missing file.
///
/// A DURATION ALONE was wrong, and the Windows gate of 2026-12-10 said so: the same
/// lane that exists for this gap failed there with `absences: 2` while Debian and
/// macOS passed, because 25 ms of wall clock is two attempts on a host running fourteen
/// hundred tests at once and the third attempt never happened. The gap is real on that
/// host in the first attempt or two, so the rule is a floor on ATTEMPTS as well as a
/// ceiling on time: the retry keeps asking for [absentAttempts] tries however slow the
/// host is, and stops as soon as both the grace and the floor are met.
@visibleForTesting
const Duration absentGrace = Duration(milliseconds: 25);

/// How many times an absent name is asked about before it is answered empty.
///
/// Four attempts cost about 28 ms at [replaceBackoff]'s doubling, which a first run
/// pays once — and which outlasts a Windows replace even when the machine is loaded.
@visibleForTesting
const int absentAttempts = 4;

/// Renames [temporary] onto [target], retrying a refusal.
///
/// Exposed so the retry can be tested without a second operating system: Linux
/// lets a rename land over a file a reader has open and Windows refuses it, so a
/// lane on the Linux host cannot produce the failure the Windows gate found. The
/// [rename] argument is the seam — the real one is used everywhere in the app —
/// and the property under test is that a refusal inside the budget is retried
/// and a refusal past it is reported.
@visibleForTesting
Future<void> replaceWithRetry(
  File temporary,
  File target, {
  Future<void> Function(File temporary, File target)? rename,
}) async {
  final perform = rename ?? (File from, File to) => from.rename(to.path);
  final clock = Stopwatch()..start();
  var wait = replaceBackoff;
  for (var attempt = 1; ; attempt++) {
    try {
      await perform(temporary, target);
      return;
    } on FileSystemException {
      if (clock.elapsed >= replaceBudget) rethrow;
      await Future<void>.delayed(wait);
      if (wait < replaceBackoffCap) {
        wait *= 2;
        if (wait > replaceBackoffCap) wait = replaceBackoffCap;
      }
    }
  }
}

/// Writes [content] beside [file] and renames it over the top.
///
/// A refused rename is retried, because the only reason it is refused on a
/// healthy machine is a reader that is about to close. Give up only when the
/// attempts are spent, and delete the temporary either way: a write that cannot
/// land must leave the previous document intact and no debris beside it.
Future<void> _replace(File file, String content) async {
  await file.parent.create(recursive: true);
  final temporary = File(
    '${file.path}.$pid-${++_sequence}-${DateTime.now().microsecondsSinceEpoch}.tmp',
  );
  try {
    await temporary.writeAsString(content, flush: true);
    await replaceWithRetry(temporary, file);
  } finally {
    if (await temporary.exists()) {
      try {
        await temporary.delete();
      } on FileSystemException {
        // A temporary left behind is litter, not data loss, and failing here
        // would report the failure as the write's own.
      }
    }
  }
}

/// Reads [file] as text, retrying a read the operating system refused.
///
/// The other half of the replace: Windows refuses a READ while another handle is
/// replacing the file, and every store in the app answers defaults for a read it
/// cannot complete — so a person who saved while a surface was reading could find
/// the list gone, with no error anywhere. Measured on the Windows gate of
/// 2026-12-08: `a save is one step, so a reader never sees half a file` failed with
/// `Actual: [160, 163, 166, 174]` — four of the reader's answers came back EMPTY,
/// not torn, because the read was refused rather than truncated.
///
/// Answers null when the file is absent for longer than [absentGrace] — a first
/// run has no file — and rethrows a SHARING refusal that outlasts
/// [replaceBudget], so a genuinely unreadable file is still reported. The [read] argument is the seam the lane uses — the real one
/// is used everywhere in the app — because a Linux host cannot produce the Windows
/// refusal, exactly as [replaceWithRetry] explains for the rename.
Future<String?> readStringRetrying(
  File file, {
  Future<String?> Function(File file)? read,
}) async {
  final perform = read ?? _readOrNull;
  final clock = Stopwatch()..start();
  var wait = replaceBackoff;
  var attempts = 0;
  while (true) {
    attempts++;
    try {
      final answer = await perform(file);
      if (answer != null) return answer;
      // Absent: either a first run or the gap inside a Windows replace.
      if (clock.elapsed >= absentGrace && attempts >= absentAttempts) {
        return null;
      }
    } on FileSystemException {
      // A sharing refusal: the file is there, another handle has it.
      if (clock.elapsed >= replaceBudget) rethrow;
    }
    await Future<void>.delayed(wait);
    if (wait < replaceBackoffCap) {
      wait *= 2;
      if (wait > replaceBackoffCap) wait = replaceBackoffCap;
    }
  }
}

/// A file that is not there is not a failure: a first run has no file.
Future<String?> _readOrNull(File file) async {
  if (!await file.exists()) return null;
  return file.readAsString();
}
