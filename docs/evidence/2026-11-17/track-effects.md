# A grade that belongs to the track

Date: 2026-11-17
Matrix row: track-level effect stack (`MISSING` → `EXISTING_GOOD`)

## What was missing

Effects lived on clips only. A look that belongs to a whole track — a slight
desaturation on every b-roll shot, a contrast lift on the whole interview layer —
had to be copied onto each clip, and a clip inserted later silently escaped it.

## The model, and why it needs no new stack boundary

`TrackState` gained:

```rust
#[serde(default, skip_serializing_if = "Vec::is_empty")]
effects: Vec<EffectReference>,
#[serde(default, skip_serializing_if = "is_empty_effect_bypass")]
bypassed: u32,
```

**A track holds non-overlapping clips** — the timeline refuses two clips on one
track at the same instant with `TIMELINE_OVERLAP`. So at any moment a track draws
exactly one layer, and grading that layer *is* grading the track. That is why this
needed no `CompositorLayer::Adjustment` boundary: the boundary already exists
between tracks, and a track effect rides the single layer the track contributes.

**Track effects run after clip effects**, because the track is downstream: a clip
grade shapes its own picture, and the track grade shapes what the track sends on.
Written as two calls rather than one call with two concatenated stacks — one call
would run them in that order by accident of layout, and two calls say so.

## The eighth instance of one class

`clip_covers_output` and `rgba_frame_needs_processing` both had to be asked about
the new decision. A clip with no effects of its own but a graded track would
otherwise have been handed back as its decoded source, bypassing the processor
entirely. This is the eighth time a new per-layer decision was not implemented
until every shortcut that skips the processor had been asked about it — and the
first time the decision lives on the **track** rather than the clip, which is
exactly why the shortcut could not be reused by analogy.

Lane `a_track_graded_layer_never_takes_the_direct_path`, **proven red** by
replacing the new clause with `&& true`:
`a graded track must not be handed back as its decoded source`. It also pins the
other half — a fully bypassed track stack draws what no stack draws, so the
shortcut is legal again.

## A control that would have erased the grade

`timeline set-track-state` built its state with `TrackState::new(...).with_mix(...)`,
so any invocation would have dropped a track's effects. This is the same defect
shape as the track fader before it: **a command that writes one field must start
from the state the project holds.** The command now reads the track first and only
changes what its flags name, and it gained the effect flags themselves:

```
--brightness --contrast --saturation --blur-radius --clear-effects
```

Verified round trip on a real project: setting `--brightness 400` stores
`[{'kind': 'brightness', 'value': {'amount_milli': 400}}]`; a later
`--gain -3000` keeps that stack and stores the fader beside it.

## Measured in the delivered file

A 320×240 clip of flat `0x404040` (64), 2 s, exported as FFV1+PCM mkv and decoded:

| state | centre pixel |
|---|---|
| `--brightness 400` on the track | **(166, 166, 166)** |
| `--clear-effects` (control) | **(64, 64, 64)** |

64 + 0.4 × 255 = 166, exactly. The control is the base colour, which is what makes
the first row evidence rather than coincidence: the only difference between the
runs is the track stack.

## Rust quality note

`TrackState` lost `Copy` when it gained a `Vec`-holding field. Consequences paid
once, deliberately:

- `TrackState::is_valid` and every accessor (`locked`, `visible`, `muted`, `solo`,
  `gain_millidecibels`, `pan_basis_points`) take `&self`;
- `TimelineTrack::state` now returns `&TrackState`, so a caller that only reads a
  flag does not clone;
- the call sites that genuinely need an owned state clone, and they are few:
  history staging, the change-set builder, and the codec.

`is_valid` also grew the same bypass rule the clip stack has — a bit that names no
effect is refused rather than left to apply to whatever lands in that slot.

## Limits

- The inspector has no track-effect UI yet: the CLI writes the stack, the renderer
  applies it, and the saved project round-trips it. That is a UI gap, recorded in
  the matrix as the row's note rather than hidden.
- Only the four effects with scalar parameters are reachable from the CLI
  (`brightness`, `contrast`, `saturation`, `blur-radius`). The eight colour effects
  carry their own camera-ready flags on `set-clip-visual` and would need the same
  on the track command.
- No GUI journey exists for this slice yet. A person cannot yet see or edit a
  track's grade; the CLI writes it and the renderer applies it.

## Gates

| Gate | macOS | Debian | Windows |
|---|---|---|---|
| Rust | **1 228 passed / 0 failed / 35 ignored** | **692 passed / 0 failed** (`or_core` + `or_app_bridge`) | **1 207 passed / 0 failed / 35 ignored**, log's first line `8a680c0b` |
| `or_app_bridge --lib` | 120 passed / 12 ignored | — | — |
| `cargo fmt --all -- --check` | clean | — | — |
| `clippy -D warnings` | 0 errors | — | — |
| `check-repo.sh` | PASS (1 271 files) | — | — |

The Windows count is read from the log's own `test result` lines after confirming
the log's first line names this revision; a gate is only evidence for the commit
its log names.
