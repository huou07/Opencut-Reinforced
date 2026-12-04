# 2026-11-15 — reversing a clip silences it, and says so first

Date: 2026-11-15
Decision: owner chose **option 3** of
[2026-11-13/reversed-audio-decision-request.md](../2026-11-13/reversed-audio-decision-request.md)
— reverse the picture, mute the clip's own sound, with a **required** disclosure
dialog when the clip has audio.
Spec: [effects-audio/spec.md](../../specs/features/effects-audio/spec.md) AC13.

## The defect this closes

`timeline set-clip-playback --reversed true` was documented to the model and to
the user as flipping "direction for video and audio", and the UI offered the same
promise. The picture honoured it; the audio path did not. `AudioClip` carried no
`reversed` field and both construction sites in the preview program dropped it,
so a reversed clip played its picture backwards over a soundtrack that still ran
forwards. The capability text and the behaviour disagreed, and neither preview
nor export could be trusted about which one a user would get.

## What the product does now

Both audio construction sites in `crates/or_app_bridge/src/preview.rs` skip a
reversed clip, so:

- **preview and export cannot disagree** — they read one program, so the rule is
  one line rather than two matching implementations;
- an **audio-track** clip is silenced by the same rule, so there is no second
  place a reversed clip can still be heard;
- the clip keeps its content, its `source_range` and its `settings.audio`, so
  `reversed: false` restores the sound with no audible change — the export is
  byte-identical to the pre-reverse file;
- undo and redo are ordinary clip history, because the flag never stopped being
  ordinary content.

## The disclosure

The clip view now carries `has_audio`, populated from the library's own stream
metadata (`api/project.rs::media_with_audio`), so the UI answers "is there
anything to lose?" without paging the library itself. All four entry points —
inspector switch, timeline context menu, command palette, keyboard shortcut —
route through `confirmReverseTimelineClip`
(`apps/or_app/lib/screens/editor_timeline_dialogs.dart`) when the clip has sound:

| | clip with audio | clip without audio |
|---|---|---|
| label | `Play backwards (silent)` | `Play backwards` |
| reversed label | `Play forwards` | `Play forwards` |
| on apply | dialog, then one command | one command, no dialog |
| on cancel | nothing written: no command, no revision, no history | n/a |

Dialog copy: *"Its sound is muted while it plays backwards, because reversed
audio is not mixed. Nothing is deleted: the clip keeps its audio and playing it
forwards again restores the sound."*

## Verified

**Unit (Rust), all proven red against the previous code:**

- `a_reversed_video_clip_drops_its_own_soundtrack_from_the_program` — red with
  `a reversed clip played its soundtrack forwards; the program still holds 1
  audio clip(s)`; also asserts the soundtrack returns when played forwards.
- `a_reversed_audio_clip_is_silent` — red with `an audio track's reversed clip
  must be silent`.
- `undoing_a_reverse_restores_the_soundtrack` — undo brings it back, redo silences
  it again.

**Widget (Flutter), all proven red:**

- `reversing a clip with sound asks before it silences it` — red with `Found 0
  widgets with key [<'timeline-confirm-reverse'>]` when the dialog branch is
  disabled; asserts `reversedCalls == 0` before the dialog, and that cancelling
  leaves the switch off.
- `turning the switch off plays the clip forwards again` — red with
  `Expected: false / Actual: <true>` when the commit path hardcodes `true`
  (a defect this change introduced and then caught).
- `a clip with no sound reverses without asking` — no dialog, one command.

**Product (real export through the project's own pipeline, 1280×720, 6 s,
30 fps):**

| project state | host | program audio clips | decoded audio |
|---|---|---|---|
| reversed | macOS M5 | **0** | 288 768 samples, **peak 0** — digital silence |
| reversed | Debian i5-13500T | **0** | 288 768 samples, **peak 0** — digital silence |
| forwards again | macOS M5 | 1 | 288 768 samples, peak 3096 (identical to the pre-reverse export) |

The Debian output is 3 528 283 B against macOS's 3 057 844 B — the same
duration and the same silent audio track, encoded by that host's own FFmpeg
build. The file was decoded on macOS because the Debian FFmpeg prefix was
built without the `s16le` muxer, so only the container and stream probe could
run there (`aac,audio,48000,2`, 2 kb/s — an AAC stream carrying silence).

**Product (real GUI, `scripts/ui_scenarios/reverse-audio.json`, 45 steps):**
PASS on **macOS and Debian**. Screenshot OCR of the dialog step reads
`Play backwards (silent)`, `Play this clip backwards?`, the explanation
sentence, `Cancel` and `Play backwards` on both hosts. After confirming, the
same screenshot region reads `Play forwards`, and the saved project carries
`"reversed": true`. `cmd+z` undoes it and the switch returns.

| host | journey | Rust workspace | Flutter |
|---|---|---|---|
| macOS M5 | PASS 45/45 | 1 018 passed, 0 failed, 33 ignored | 652 passed; analyze clean |
| Debian i5-13500T | PASS 45/45 | 1 017 passed, 0 failed, 33 ignored | 647 passed, 5 skipped; analyze clean |
| Windows Core 5 120U | **blocked — Task Scheduler wedged** | 997 passed, 0 failed, 33 ignored | 646 passed, 6 skipped; analyze clean |

## Files

- `crates/or_app_bridge/src/preview.rs` — the two skip sites, plus four tests.
- `crates/or_app_bridge/src/api/views.rs` — `has_audio`.
- `crates/or_app_bridge/src/api/project.rs` — `media_with_audio`.
- `apps/or_app/lib/screens/editor_timeline_dialogs.dart` — the dialog.
- `apps/or_app/lib/screens/editor_inspector_panel.dart`,
  `editor_timeline_panel.dart`, `editor_shell_preview_screen.dart` — the four
  entry points and the labels.
- `crates/or_cli/src/mcp.rs`, `crates/or_cli/src/main.rs` — the capability text
  now says a reversed clip plays silent and that reversal is restorable.
- `scripts/ui_scenarios/reverse-audio.json` — the journey.

## Limits

- **The Windows GUI journey did not run, and the reason is the host, not the
  change.** Measured on 2026-11-15 after the host returned:

  1. `cargo test --workspace` — **PASS**, 997 passed / 0 failed / 33 ignored at
     `c3e06c44`.
  2. `flutter analyze --no-pub` — clean.
  3. `flutter test --no-pub` — **PASS**, 646 passed / 6 skipped. The skip count
     fell from 9 to 6 because this session has Developer Mode, so the three
     symlink tests ran.
  4. The three reversed-audio widget tests, run individually and by filter —
     all **PASS** on Windows (the dialog test, the switch-off test, and the
     no-audio test).
  5. `reverse-audio.json` — **could not run.** Windows Task Scheduler had stopped
     starting *any* task: an interactive task, a non-interactive `/ru hp` task
     and even a `/ru SYSTEM` task running `cmd /c echo` all sat in `Queued` with
     `Last Result: 0`, minutes apart. Run directly over SSH the journey reached
     step 10 and failed with `No Impeller context is available`, which is the
     documented consequence of running a GUI in session 0 and exactly what the
     mission forbids substituting for the interactive desktop.
     `Restart-Service Schedule`, `sc stop Schedule` and `net stop schedule` were
     all denied from this SSH session, so the scheduler could not be revived
     without console access.

  This is an infrastructure block, not a product finding. What it leaves
  unverified on Windows is narrow and stated exactly: that the Flutter dialog
  *renders and accepts a tap* in a real Windows desktop session. The decision
  logic behind it, the Rust rule that silences the clip, and the widget-level
  rendering are all verified there. Re-running the journey on that host is the
  one remaining step.
- The dialog is presentation only and deliberately adds no history entry, so a
  cancelled reverse is not undoable — there is nothing to undo.
