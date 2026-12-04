# 2026-11-13 — a timeline edit changed the picture, and refused to happen at all

Last reviewed: 2026-11-13

Scope: one session on the macOS host on top of `bd5fd2c2`, verified in the running
desktop app through `scripts/or_ui.py`. The durable rule this produced is R6a in
[effects-audio/spec.md](../../specs/features/effects-audio/spec.md); this page is
the receipt for how the defect was found, what it cost a user, and what was
measured after the fix. The Escape defect below is the second finding of the same
session and lives in the same receipt because both are "the app refused a gesture
it should have accepted".

## How it was found

Not by a failing test. The whole workspace was green at `bd5fd2c2` — 963 Rust
tests and 639 Flutter tests — and stayed green while the defect was present. It
was found by driving the product through the CLI matrix the mission asks for and
then reproducing the failure in the real app: a clip with an opacity keyframe at
3 s of a 4 s clip could not be split at 2 s. The app answered

```json
{"error":{"category":"application","code":"INVALID_ARGUMENTS",
          "message":"operation arguments are invalid"}}
```

with no state change and no explanation of what was wrong. That message is the
only thing a user would have seen.

## Defect 1 — every duration-changing edit refused an animated clip

### Reproduction matrix

Clip 0..4 s on a 6 s source (`crates/or_media/tests/fixtures/long720_h264_aac.mp4`),
through `target/debug/or`. "ERR" is the refusal above.

| # | Edit | Settings on the clip | Result |
|---|---|---|---|
| A | split at 2 s | none | OK |
| B | split at 2 s | keyframes at 0.5 s and 1.5 s | OK |
| C | split at 2 s | keyframes at 1.0 s and 3.0 s | **ERR** |
| C2 | trim end to 2 s | keyframe at 3.0 s | **ERR** |
| D | split at 0.5 s | `transition_in cross_dissolve:1/1` | **ERR** |
| D2 | split at 2 s | same transition | OK |
| E | trim end to 0.5 s | `transition_out fade_through_black:1/1` | **ERR** |
| F | trim end to 2 s | same transition | OK |
| G | split at 2 s | a blur effect | OK |
| H | trim an audio clip 2 s → 0.5 s | `fade_in 1/1` | **ERR** |
| I | `set-clip-playback --rate 2/1` | keyframe at 3 s | **ERR** |
| J | `set-text --duration 1/1` | opacity keyframe at 3 s | **ERR** |
| K | overwrite insert 1 s..2 s | clip with a keyframe at 3 s | **ERR** |

The pattern is exact: an edit is refused when the piece it produces is shorter
than a keyframe, a transition or a fade the clip already carries. Effects are
duration-independent and never caused a refusal (row G).

### Root cause

Every re-cut site copied the clip's settings verbatim while replacing the
duration:

```rust
TimelineClipState { timeline_duration: duration, ..before.clone() }
```

at trim (`crates/or_core/src/application/timeline.rs`), split
(`apply_timeline_clip_split`), overwrite insert
(`apply_timeline_overwrite_insert`), roll, slide and ducking's segmentation. The
result was then validated against its own new duration by
`validate_track_states` → `validate_clip_state` → `ClipSettings::is_valid_for`,
which reaches `VisualSettings::is_valid_for_duration`
(`crates/or_core/src/timeline.rs:642-657`) and
`AudioSettings::is_valid_for_duration` (`:997-1006`). Those require
`keyframe.at <= duration`, `transition.duration <= duration`,
`fade_in <= duration` and `fade_out <= duration`. A verbatim copy of a four-second
clip's settings on a two-second piece violates all four, so a legal split point
became an invalid command.

### Second defect in the same code

The copy was also wrong when it *passed*. `apply_timeline_clip_split` gave both
halves `..before.clone()`, so the right half replayed the original animation from
its own frame zero and repeated the original entrance. Splitting a clip that
faded in therefore produced two fade-ins and a visible flash at the cut. The
right half also kept `transition_in`, so a cross dissolve played twice on one
boundary.

### The fix

One rule, one place. `ClipSettings::recut(head, duration, keeps_entrance,
keeps_exit)` on the domain type, reached through
`TimelineClipState::recut` / `TimelineClipState::reflowed`
(`crates/or_core/src/application/types.rs`), and every re-cut site now goes
through it instead of `..before.clone()`:

- `KeyframeTrack::recut` pins the piece's first frame on the value the original
  showed at `head`, rebases the original points strictly inside the piece, pins
  the piece's last frame on the value at `head + duration`, and carries the
  easing of the segment that was running at each boundary. A piece that holds a
  single value keeps one keyframe at zero rather than emptying the channel — an
  empty channel falls back to the clip's static field, which is a different
  picture, and it also drops the timeline's animated badge.
- `TransitionReference::fitted_to` shrinks a transition to the piece instead of
  refusing the edit.
- `AudioSettings::recut` keeps gain, pan and noise reduction on every piece, keeps
  a fade only on the piece that still owns that clip edge, and shortens a fade
  that no longer fits.
- `apply_timeline_clip_update` reflows the clip's own settings when the caller
  resends them unchanged (which is what every timing-only caller does — the
  inspector's duration field, `set-clip-playback`, `set-text --duration`), and
  keeps the strict R2/R4/R5 bounds when the payload actually differs.

### Verification

- `cargo test -p or_core`: **443 passed, 0 failed** (was 428; the new file adds 15).
- `cargo test --workspace`: **980 passed, 0 failed, 32 ignored** across all crates
  and doc tests.
- The whole reproduction matrix above re-ran green through the CLI after the fix.
- `crates/or_core/src/application/tests/recut.rs` now carries five tests that
  assert the invariant a user cares about rather than the shape of the settings.
  They sample the transform and opacity exactly as preview and export do and
  compare the composition before and after the edit at every half second:
  `a_split_does_not_change_the_picture_at_any_instant`,
  `a_head_trim_does_not_change_the_picture_it_keeps`,
  `a_tail_trim_does_not_change_the_picture_it_keeps`,
  `a_slide_does_not_change_the_picture_of_the_neighbour_it_shortens`,
  `a_speed_change_rereads_the_curve_over_the_span_the_clip_now_has`.
- `scripts/ui_scenarios/animated-split.json` runs the claim through the real app:
  new project, import, insert a four-second clip, step to 3 s, add an opacity
  keyframe, step back to 1 s, split, and assert that the timeline reports
  `Video track V1, 2 clips`, that the halves span `0/1 + 1/1` and `1/1 + 3/1`, and
  that both still report `animated`. It passes (46 steps).

## Defect 2 — Escape did not close the keyboard-shortcut sheet

The `shortcut-sheet` scenario failed at step 6 (`expect_absent` reported
`still_present`) and reproduced twice. The sheet could be closed by its own Close
button and by clicking the barrier, so nothing was trapped, but the key every user
tries first did nothing.

Two coupled causes, both in `apps/or_app/lib/shell/app_shell.dart`:

1. The shell's `Shortcuts` map bound `escape` to `ClearTimelineSelectionIntent`.
   Flutter's modal dismiss-on-Escape works through `DismissIntent`, which the
   route's own `Actions` handles inside its `FocusScope`. Key dispatch walks
   **upward** from the focused node, so a shell map below the modal scope matched
   first, ran a no-op clear-selection, and the dialog's handler never saw the key.
2. `_reclaimShellFocus` treated "only the modal scope has focus" as "nothing owns
   the keyboard" and called `_shellFocus.requestFocus()`, dragging focus back into
   the shell's route while a dialog was open. Measured with the dialog open:
   `primaryFocus = FocusNode#6e1b9(or shell [PRIMARY FOCUS])` while the reclaim
   path logged `primary=FocusScopeNode#d4cf1(_ModalScopeState… routeCurrent=false)`.

The fix makes the shell's Escape binding conditional on its route being current
(`ModalRoute.of(context)?.isCurrent`, refreshed by a `didChangeDependencies`
dependency on `_ModalScopeStatus`) and stops the reclaim path while a modal is
above the shell. Removing only the reclaim guard fails the new test; removing only
the Escape trim passes it, so the focus fix dominates — both are kept because
either one alone leaves a path where the wrong layer can win the key.

Verified by a new widget test at `apps/or_app/test/widget_test.dart:388` (opens the
sheet with Shift+/, presses Escape, asserts the sheet is gone **and** that
selection-duplicate is still present so the key did not leak to clear-selection,
then presses Escape again and asserts the selection clears), by
`flutter analyze` clean, by `flutter test` **640 passed**, and by the real-app
journey `scripts/ui_scenarios/shortcut-sheet.json` → **OR_UI=PASS**.

## Defect 3 — animation parity had no test at all

The checkpoint recorded this as open: "A golden frame for a keyframed clip sampled
at two times does not exist." Every parity lane compared two output layouts of one
*still* composition, so a path that ignored the animation and painted the rest
pose would have passed all of them.

`crates/or_render/tests/preview_export_parity.rs::a_keyframed_layer_changes_the_picture_over_time_and_both_layouts_follow_it`
now samples a keyframed layer at 0, 0.5 and 1.0 s of a 10 % → 100 % opacity ramp
and asserts both claims at once: the RGBA (viewer) and NV12 (encoder) layouts
agree within the 30 dB floor at each instant, and the picture follows the curve
(mean luma rises monotonically, by more than four levels at each segment). The
sampled opacity values are asserted to be exactly `1 000`, `5 500` and `10 000`.

## Defect 4 — nothing proved the exported FILE followed the animation

The three defects above are all in the model or the renderer input. None of them
proves what leaves the encoder, and a render-ahead pipeline has a failure shape
that no renderer-level test can see: the queue hands the writer one rendered frame
twice, or drops the animated settings between the compositor and the writer. Every
existing animation test would still pass, and the shipped video would not fade.

`crates/or_app_bridge/src/preview.rs::an_exported_file_follows_its_opacity_animation`
closes that. It builds a one-second title ramping 10 % → 100 % opacity, exports it
through the real `export_program` path to a real MP4 at 320×180 and 24 fps, then
re-opens the written file with the production decoder and measures mean luma at
three timestamps. Measured on macOS:

```
OR_EXPORT_ANIMATION path=/var/folders/.../animated.mp4
                   mean_luma=[3.4253993055555556, 19.80375, 34.84171875]
```

The file gets brighter in the order the curve says, by 16.4 and 15.0 levels. The
assertion is monotonicity plus a floor of four levels per segment, so a file that
merely carried encoder noise between frames cannot pass.

The lane is `#[ignore]`d behind the codec-enabled FFmpeg profile, like its
neighbours in that module, because it encodes with the packaged H.264 runtime.

## What this session did not do

- The reversed-audio open decision is still open and its behaviour was not
  changed. The proposal and its impact on preview, timeline, undo/redo and export
  are prepared separately for the owner.
- Debian and Windows were not re-run against this revision in this session. The
  three-host gate and the journeys that must repeat there are recorded in
  `mission-status.md`.
