# Hiding a track is not muting it

Date: 2026-11-16
Revision found: `d8e5f26b`

## What the product did

`build_program` computed one flag per track and used it for two questions:

```rust
let fires = match track.kind {
    TrackKind::Audio => !track.state.muted(),
    TrackKind::Video | TrackKind::Text | TrackKind::Caption => track.state.visible(),
};
...
let render_track = fires && visual_solo_holds;
let render_audio = fires && audio_solo_holds;
```

So on a video track the **visibility** toggle decided audibility as well. The
control is labelled `Hide track`, its tooltip says `Hide track` / `Show track`,
and it carries an eye icon. A person who hid a video layer to see what was
underneath it lost that layer's sound, and could not get the sound back without
putting the picture back.

## Why the GUI did not catch it

The header's one toggle is a *different* control per track kind: for a video
track it sets `visible`, for an audio track it sets `muted`. Each looked correct
on its own, and the coupling lived one layer down in the program builder. The
meter panel also could not show it: hiding a track removed its row for a reason
that was already recorded (a hidden track has no picture, so its row is drawn
from the track list, not the clip list).

## The fix

Two questions, two flags:

```rust
let visible = track.kind == TrackKind::Audio || track.state.visible();
let audible = !track.state.muted();
let render_track = visible && visual_solo_holds;
let render_audio = audible && audio_solo_holds;
```

An audio track has no picture to hide, so `visible` is not asked of it; a video
track's soundtrack is governed by its mute, never by whether its frames draw.

## The second half: a mute that could be reached

Splitting the flags removed the only way to silence a video track's soundtrack:
`muted` was set in **exactly one place** in the whole UI
(`editor_timeline_panel.dart`, the header toggle) and that control only rendered
for audio tracks. The mix dialog was audio-only too, and its fader floor is
−96 dB rather than a mute.

The header cannot take a sixth control: with a 101-clip count the fixed lane
already ellipsized the count at 272 px, which the existing
`a bounded track count stays readable inside the fixed lane` test caught on the
first attempt. So the mute went into the track's existing menu:

```
Move up / Move down / ─── / Mute sound (video tracks)
```

and the menu's `enabled` condition had to change with it — it was
`trackCount > 1`, so on a one-track project the mute would have been a menu no
one could open.

The mix dialog also gained explicit `Sound on` / `Muted` chips, so a person can
tell a muted track from a quiet one without reading a fader position.

## One regression this round created, and caught

Making an audio track always `visible` meant `render_track` was now true for it,
so the audio arm of `add_clip` ran and pushed the clip **even when the track was
muted** — a regression the existing
`a_muted_track_keeps_its_meter_row` test caught as `a muted track must contribute
no audio`. The arm had relied on muted tracks never reaching it. It now asks:

```rust
if !render_audio {
    return Ok(());
}
```

The general shape: when one flag becomes two, every arm that used to be gated by
the old flag has to be asked whether it is gated by the new one.

## Evidence

- `hiding_a_track_leaves_its_sound_in_the_mix` (`crates/or_app_bridge/src/preview.rs`)
  asserts all four states: audible + visible, then hidden (no picture, sound
  stays), then muted (picture stays, no sound). **Proven red** against the single
  flag:
  `hiding a track must not silence it; 0 clip(s) reach the mix`.
- `a video track can be muted without being hidden` (`apps/or_app/test/widget_test.dart`)
  opens the track menu, taps `Mute sound`, and asserts `muted: true` with
  `visible: true`. **Proven red** by removing the menu item:
  `Found 0 widgets with text "Mute sound"`.
- `a_muted_track_keeps_its_meter_row` caught the regression above before it
  shipped.

## Through the GUI

`scripts/ui_scenarios/track-hide-mute.json` (32 steps, all three hosts) drives the
real app: import a clip, save, press the header eye, save, read the project file,
then open the track menu, press `Mute sound`, save, read the file again.

| Step | `visible` | `muted` | What it means |
|---|---|---|---|
| after the header eye | `false` | `false` | hiding wrote only the picture |
| after `Mute sound` | `false` | `true` | the mute is reachable and separate |

**Proven red** by removing the menu item: `step 26 (tap) not_found: {'text':
'Mute sound'}`.

PASS on all three hosts, each in a real session:

| Host | Journey | Rust | Flutter |
|---|---|---|---|
| macOS M5 | PASS 32/32 | 1 218 passed / 0 failed / 34 ignored | 675 passed |
| Debian i5-13500T | PASS 32/32 | 1 217 | not re-run |
| Windows Core 5 120U | PASS 32/32 (scheduled task, interactive desktop) | 1 197 / 0 / 34 | not re-run |

The Windows result took three attempts and the first two are worth recording:
running the journey over SSH failed at step 11 with `No Impeller context is
available`, which is the session-0 consequence the mission forbids substituting
for the desktop. The same script through `schtasks /run` in the interactive
session passed. **A GUI claim is only a claim about the session it ran in.**

Two harness facts this journey cost: a clip key is
`^timeline-clip-[0-9a-f-]+$` (not `timeline-clip-0`), and `expect_file_json`
compares against a `value` key — an `equals` key is silently ignored, so a claim
written that way reports `expected … to be null but it is false`.

## Limits

- The mute is asserted through the file, not through audio: the per-track meter
  already proves a muted track contributes no audio
  (`a_muted_track_keeps_its_meter_row`).
- The mute is offered for video tracks only. Text and caption tracks carry no
  sound, so a mute there would be a control that does nothing.
