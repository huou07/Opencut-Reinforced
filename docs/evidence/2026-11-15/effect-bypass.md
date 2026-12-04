# A bypass keeps the grade it switches off

Date: 2026-11-15. Revision before this round: `c1da079e`.
Scope: `crates/or_core/src/timeline.rs`, `crates/or_render/src/lib.rs`,
`crates/or_cli/src/commands.rs`, `crates/or_app_bridge/src/{preview.rs,api/**}`,
`apps/or_app/lib/{project,screens}/**`.

## The gap

An effect stack existed but could only be edited by rewriting it. Turning one
effect off meant removing the entry — which loses the parameters, so an A/B
comparison was one-way. Every editor has a per-effect bypass for exactly this
reason, and the capability matrix had it `MISSING`.

## What shipped

`VisualSettings::bypassed: u32`, one bit per entry of `effects`. Four decisions:

1. **A mask, not a field inside each effect.** `EffectReference` is `Copy` and
   149 sites depend on that; adding a `bypassed` variant would have forced `Box`
   and a `Copy` removal across the workspace for no product gain.
2. **Omitted at zero on the wire.** A project written before bypass existed opens
   and reserialises byte-identically.
3. **Refused, not trimmed, when a bit names no entry.** A stale bit would apply to
   whatever effect lands in that slot next, which is a grade nobody asked about.
   `INVALID_EFFECT_BYPASS` at the bridge, `INVALID_ARGUMENTS` at the command.
4. **A fully bypassed stack is a clip with no effects** for the purposes of the
   direct path (`live_effect_count`). Without that, the "off" state would pay for
   a compositor pass it does not need — or, worse, the fast path would ignore the
   bypass and draw the graded frame anyway.

Reachable three ways: `--bypass <kind>` and `--clear-effects` on
`set-clip-visual`, an `effect_bypassed_mask` + `update_effect_bypass` pair in the
bridge view, and an **EFFECT STACK** list in the inspector with one switch per
entry.

## What the tests state

`a_bypassed_effect_keeps_its_place_and_its_parameters` is three claims in one
lanes, because each one is a way to get a bypass wrong:

- a fully bypassed stack draws **byte-identically** to no stack;
- bypassing the **middle** entry differs from bypassing the **last** one, and
  each equals the picture drawn by the stack without that entry — so the order is
  preserved and the mask indexes what it says it indexes;
- clearing the mask restores the graded frame **exactly**, so the round trip loses
  nothing.

`a_bypassed_entry_is_not_a_live_effect` pins the count the direct path reads:
2 live, 1 live, 0 live for the same stack at mask 0, 0b01, 0b11.

## The defect the journey caught

The first inspector version rendered the bypass list from a stack the bridge never
sent. The switch appeared, flipped on screen, and the mask it wrote indexed a
stack the inspector had invented — so it would have switched off a *different*
effect. The bridge now carries `effect_stack` (the kind codes in evaluation
order) beside the mask, and the mask is meaningless without it.

The journey then proved the outcome rather than the dialog: after grading with
brightness 20 % + contrast 30 % and bypassing contrast, the saved project holds

```
effects: ['brightness', 'contrast'] bypassed: 2
```

Both effects are still there with their parameters, and only the mask changed.
That is the difference between an A/B and a deletion.

## Verified

| Check | Result |
|---|---|
| `crates/or_render/tests/effect_golden_frames.rs` | 18 passed (1 new, three claims) |
| `crates/or_app_bridge --lib` | 88 passed (2 new) |
| `scripts/ui_scenarios/effect-bypass.json` | PASS 37/37; project at revision 6 with `bypassed: 2` |
| `cargo clippy … -D warnings` | clean on `or_core`, `or_render`, `or_cli`, `or_app_bridge` |
| `flutter analyze --no-pub` | clean |

## Limits

- A bypass is per effect, not per stack: "show me the whole clip ungraded" is one
  click per entry today, not one switch for the stack.
- The inspector's stack list shows the entries that exist; adding an effect is
  still done through the fields above it, not by picking from a library.
- Verified in the GUI on macOS in this round; the Rust rules run on all three
  hosts.
