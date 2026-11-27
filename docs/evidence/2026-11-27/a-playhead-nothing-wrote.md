# A playhead nothing wrote

Date: 2026-11-27
Host: Debian, i5-13500T, Linux 6.x

## Two defects, one shape

Found by following the strip-persistence defect (`a-strip-that-forgot-its-arrangement.md`)
one step further: which other things does this window promise to remember?

### 1. The map that held the playhead had no writer

`apps/or_app/lib/shell/app_shell.dart:377`:

```dart
  /// Where each open tab's playhead is, so closing and reopening the window returns
  /// the person to the same place.
  final Map<String, ProjectRationalTime?> _rememberedPlayheads = {};
```

It had exactly two references: that declaration, and one WRITE at `:3730`
(`_rememberedPlayheads[path] = _pendingPreviewSeek;`) — the value a restore itself
had just pushed in, so the map could only ever hold what the file already said.

`rememberedFrom` (`apps/or_app/lib/shell/session_restore.dart:278`) built every
remembered tab as `RememberedTab(projectId:, path:, groupId:)`. **No playhead.**
Meanwhile `RememberedTab.fromProject` — the factory whose whole purpose is to carry
one — had **zero callers**.

So the promise, the field, the serialisation, the parse and the restore all existed,
and the value never reached disk. A remembered tab always came back at the start of
its project.

The restore lane passed throughout: `a remembered playhead reaches the editor when
the tab comes back` builds its `RememberedSession` **by hand** in the fixture. It
tests the read, and the write was the untested half.

### 2. A value type with identity equality

`ProjectRationalTime` (`apps/or_app/lib/project/project_gateway.dart:534`) had
`compareTo`, `canonical`, `add`, `tryParse` — and no `==`/`hashCode`. So `a == b`
meant "the same object", and `expect(time, ProjectRationalTime(BigInt.from(7), 3))`
failed on two equal instants. That is how the first defect surfaced: the lane's
assertion could not be satisfied by a correct fix.

The live consequence is a guard that could never be false:
`editor_shell_preview_screen.dart:1231`

```dart
    if (mounted &&
        (previous == null || previous.contentEnd != state.contentEnd)) {
```

`previous` and `state` are separate objects on every report, so this branch was
always taken — the condition describes a rebuild-on-change rule and implemented
"rebuild always".

## The fix

- `ProjectRationalTime` gained value equality:

```dart
  @override
  bool operator ==(Object other) =>
      other is ProjectRationalTime && compareTo(other) == 0;

  @override
  int get hashCode => canonical.hashCode;
```

- `rememberedFrom` takes a `playheadFor` callback, beside `projectIdFor` and for the
  same reason: a tab knows its session, not its view. `RememberedTab.fromProject`
  keeps its place as the factory, and `rememberedFrom` now produces the same shape.
- `_rememberSession()` ASKS each open session where its playhead is before writing
  the row. A save is rare and a state read is cheap, and asking at save time is what
  makes the recorded position the CURRENT one rather than whatever an earlier event
  happened to leave behind. A session that cannot answer falls back to the map, and
  a project that cannot answer costs the row one number rather than the row.

The pushed-callback design was written first and thrown away: a `onPreviewPlayhead`
stream from the preview screen fired only when a state arrived (a play, a seek), so
a window opened and left alone never reported, and the map stayed empty — the same
defect with an extra listener.

## The lane, and the proven-red results

`apps/or_app/test/widget_test.dart::a remembered tab carries the playhead the person
left it at` opens a project with the fake preview at `7/3` and asserts the row's
`playheadTime` is `7/3`.

**Proven red** by making the save write `null`:

```
Expected: <Instance of 'ProjectRationalTime'>
  Actual: <null>
the row must record where the playhead was, not where it started
```

## What this does NOT establish

- The remembered playhead is restored only for the ACTIVE tab at launch; the others
  record their position but the shell re-applies it when they are activated, and no
  lane drives a five-tab restore.
- `hashCode` is the canonical string's hash. `1/2` and `2/4` compare equal and hash
  equal, which is what a value type must do; nothing depends on the hash being cheap.
- The `contentEnd` guard now means what it says, but no lane asserts a rebuild is
  SKIPPED when only unrelated state moved — the comment records the intent, and the
  equality is what makes it expressible.
