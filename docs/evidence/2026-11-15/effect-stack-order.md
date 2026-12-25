# The effect stack can be reordered and emptied, and the file proves it

Date: 2026-11-15. Revision before this round: `e8f7e275`.

## The gap

A clip's effects were a list, but every surface that wrote it could only append
or change a value in place: the inspector's per-kind fields, `effects_from_view`
in the bridge, and the CLI's per-effect flags. So a person could add a blur and a
sharpen and never say **which comes first**, and could never remove one except by
zeroing every field of that kind and hoping the zero was understood as "absent".

Order is not cosmetic. Blur then sharpen is a softer picture with a crisp edge;
sharpen then blur is a picture with no edge left. The stack was a set wearing a
list's clothes.

## What shipped

- **`update_effect_stack`** on the bridge's visual-settings view: the caller
  states the stack it wants, and each entry is rebuilt from the same view's
  per-kind values, so a moved effect keeps its own parameters.
- `stack_from_view` (`crates/or_app_bridge/src/api/project.rs`) returns the
  caller's order, capped at `MAX_CLIP_EFFECTS`, and `None` when the caller only
  named values — which keeps every existing caller's additive behaviour.
- The inspector's EFFECT STACK rows gained **move earlier**, **move later** and
  **remove**, keyed `inspector-effect-up-<kind>`, `-down-<kind>`, `-remove-<kind>`.
- **The bypass mask is a bit per position**, so a move swaps the two bits with
  their effects and a removal shifts the higher bits down. Swapping the entries
  and leaving the mask alone would silently switch the *other* effect off; that
  arithmetic is in `_moveEffect` / `_removeEffect` and both raise the stack and
  the bypass flags in one Apply.

## Tests

Three in `crates/or_app_bridge/src/api/project.rs::stack_tests`:

- `a_stack_written_whole_is_the_order_the_caller_named` — the reorder keeps each
  entry's value rather than arriving at a default;
- `a_stack_written_whole_can_drop_an_entry` — the remaining entries keep their
  places;
- `a_view_without_a_stack_still_updates_values_in_place` — the ordinary Apply is
  unchanged.

**Proven red** by reversing the stack inside `stack_from_view`: the first two
fail with `a whole-stack write must keep the caller's order and each entry's
value`, the third still passes.

## The journey, and the two assertions it needed

`scripts/ui_scenarios/effect-stack-order.json` (41 steps; **renamed to
`scripts/ui_scenarios/effect-reorder-remove.json` in the same commit that made reset
remove every effect, `43b8f7f4`, where the step count is 44**): add brightness 10 and
contrast 20, apply; move contrast in front of brightness, apply, **save**; then
remove brightness, apply, save. It reads the saved project after each save:
`effects.0.kind == contrast`, `effects.1.kind == brightness`,
`effects.1.value.amount_milli == 100`, and finally `effects.1` **absent**.

Two harness abilities were added for this, both because a value comparison cannot
say what this journey claims:

- `expect_file_json` reads a dot path into the staged project. Before it, the
  harness could only say a file existed — and the track-mixer defect of
  2026-11-15 is the proof that a UI journey can pass while the file is unchanged.
- `"absent": true` asserts the address does not exist. The negative control that
  prompted it: running the same journey **without** the removal taps and with the
  last assertion written as `effects.1 == null` **passed**, because a missing
  value and a missing entry both read as null. With `absent`, the same run fails:
  `expected … effects.1 to be absent but it is {kind: brightness, value:
  {amount_milli: 100}}`.

## Two mistakes in the journey itself

1. The first assertion read `effects.1.amount_milli`; an effect serialises as
   `{kind, value: {…}}`, so the amount is one level deeper. And `10` in the panel
   is `100` in the file: the model's unit is per-mille of full scale.
2. The first version asserted the file **before** saving the reorder, so it read
   the pre-reorder stack. A journey that reads the file has to save first — the
   assertions are about what the project keeps, not about what the panel holds.

## Limits

- The rows move one position at a time. Dragging a row is the gesture a person
  expects; buttons are what the harness can drive honestly today, and the
  arrangement they produce is the same.
- Removing an effect drops its values, so re-adding it starts from the default.
  Presets (saving a stack with its values) are a separate, still-missing row in
  the capability matrix.
