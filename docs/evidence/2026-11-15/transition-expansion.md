# Ten transitions, and the two places a pick could not reach the file

Date: 2026-11-15. Revision before this round: `a0384773`.
Scope: `crates/or_core/src/timeline.rs`, `crates/or_render/src/lib.rs`,
`crates/or_render/tests/effect_golden_frames.rs`, `crates/or_cli/{src/commands,src/main}.rs`,
`crates/or_app_bridge/src/api/project.rs`, `apps/or_app/lib/{project,screens}/**`.

## What shipped

Seven new kinds beside the original three: `FadeThroughWhite`, `WipeDiagonal`,
`IrisCircle`, `BarnDoor`, `WipeRadial`, `PushLeft`, `Glitch`. Each has a stable
wire name and a human label on the kind itself, and **one list** —
`TransitionKind::ALL` — that the CLI parser, the bridge code table and the
inspector's picker and dropdown all read.

## The claims that are tested

Not one test per kind. Three claims across the whole set, because they are the
claims that fail silently:

1. **At progress 1 the picture is complete.** Asserted as zero bytes differing
   from the source frame for all ten kinds. A reveal that ends one step short
   leaves a permanent stripe at the frame edge on every frame of the clip.
2. **At progress 0 it contributes nothing** — either alpha cut everywhere (the
   reveals and the cross dissolve) or the whole frame at its target colour with
   alpha intact (the two colour fades).
3. **Each spatial reveal measures what its name says.** A linear wipe ignores the
   row; a diagonal reaches the near corner first and the far corner last; an iris
   opens from the centre and not the corner; a barn door parts in the middle.
   Four names that measure the same thing would be one transition sold four
   times.

`Glitch` gets its own claim: **the same progress draws the same bytes, twice.**
A random displacement would make preview and export disagree on every frame,
which is the one thing a transition may not do.

## Defects this round found

### 1. Fade-through-black was mixed inverted (`a0384773`..`e0770969`)

The first version blended `value * (1 - progress) + target * progress`, so at
progress 0 the frame was normal and at progress 1 it was black — a fade **in**.
The both-ends test caught it immediately. Fixed to
`value * progress + target * (1 - progress)`: `visibility` is how much of the
picture remains, so the target colour is what the frame reads when visibility is
zero.

It also found that the diagonal and radial reveals were inclusive at their
boundary, leaving exactly **1 of 1024 pixels** uncovered at progress 0, and that
`Glitch` displaced rows while showing the whole picture at progress 0. The
displacement now fades in over the displaced picture, so the invariant holds for
a creative transition too.

### 2. The inspector's dropdown enumerated three kinds while the picker listed ten

Choosing any of the seven new transitions threw
`'items.where(...).length == 1': There should be exactly one item with
[DropdownButton]'s value: 6`. The dropdown now builds its items from
`ProjectTimelineTransition.values`, so the two controls cannot drift again.

### 3. A pick wrote the field but never marked it modified

The most important one. `_applyTransitionPreset` set the kind and the duration in
the text fields but left `_updateTransitionIn` false — and the update only writes
what the caller asked for. Result: the dialog read **Iris**, the journey's
`wait_label` passed, and the saved project stayed at **revision 4** with
`transition_in: null`.

The journey now asserts the saved project. That assertion is what found it, and
it is the same lesson as the track-mixer round: **a dialog's own words are not
evidence that anything was written.**

After the fix the same run writes
`{"kind": "iris_circle", "duration": {"numerator": 1, "denominator": 2}}` at
revision 5.

## Verified

| Check | Result |
|---|---|
| `crates/or_render/tests/effect_golden_frames.rs` | 17 passed (3 new, covering all ten kinds) |
| `crates/or_core --lib` / `or_render --lib` | 451 / 67 passed |
| `scripts/ui_scenarios/transition-picker.json` | PASS 25/25; project at revision 5 holds `iris_circle` |
| `cargo clippy … -D warnings` | clean on `or_core`, `or_render`, `or_cli`, `or_app_bridge` |
| `flutter analyze --no-pub` | clean |

## Limits

- Transitions are per clip (`transition_in`/`transition_out`), not a
  cross-track compositing object. A transition between two clips on different
  tracks is still expressed as two clips' own transitions plus a layer order.
- Direction is a flag on `Wipe` in the existing API (`entering`); the new
  movement kinds always enter from one side. A general direction parameter is
  not implemented.
- The per-kind pixels are verified on macOS; the Rust rules run on all three
  hosts. The Windows GUI journey for this round did not run (Task Scheduler
  wedged on that host again — `OrGrade` and `OrMix` both sat `Queued`).
