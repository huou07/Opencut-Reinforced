# A bypass bit named a position, and the stack moved under it

Date: 2026-11-15. Revision before this fix: `54c0a00b`.
Fix: `crates/or_cli/src/commands.rs::upsert_effect` gained the mask.

## The defect

A clip's bypass mask is one bit per **position** in `effects`. The CLI's
`upsert_effect` changed that list — it replaced an entry in place, or **removed**
it when the value became neutral (brightness 0, blur radius 0, posterize 64) —
and never touched the mask. Two user-visible failures came out of that:

- **A legal edit was refused with no explanation.** With `[brightness,
  contrast]` and contrast bypassed (mask `0b10`), setting brightness to 0 removes
  index 0 and leaves mask `0b10`, which now names an entry that does not exist.
  Validation refuses it, and the caller sees
  `{"code":"INVALID_ARGUMENTS","message":"operation arguments are invalid"}` for
  a perfectly ordinary edit.
- **A bypass jumped to the wrong effect and the command succeeded.** With
  `[brightness, contrast, saturation]` and contrast bypassed (mask `0b010`),
  setting brightness to 0 removes index 0 and leaves mask `0b010`, which now
  names **saturation**. The picture changes and nothing says why. This direction
  is the dangerous one precisely because it is silent.

Nothing in the tree covered it: the renderer's bypass lanes build a
`VisualSettings` by hand, and the CLI tests had no bypass case at all.

## The fix

`upsert_effect` now takes `&mut u32` for the mask and matches on
(existing entry, neutral value):

| Case | Effect list | Mask |
|---|---|---|
| entry exists, value not neutral | replaced at its index | unchanged — the bit stays with the effect |
| entry exists, value neutral | removed | that bit dropped, every bit above it shifted down |
| no entry, value not neutral | appended | unchanged — the new entry is live |
| no entry, value neutral | unchanged | unchanged |

The same arithmetic already exists in the inspector's `_moveEffect` /
`_removeEffect` (2026-11-15, `54c0a00b`) and in the bridge's whole-stack write;
this closes the CLI's copy of it.

## Tests, both proven red

- `zeroing_an_effect_below_a_bypassed_one_keeps_the_bypass_on_its_effect` —
  against the mask-blind code the command itself fails with
  `"operation arguments are invalid"`.
- `removing_a_live_effect_does_not_switch_off_a_different_one` — three entries,
  the bypassed one above the removed one; against the mask-blind code the saved
  stack reads `["brightness","saturation"]` where it should read
  `["contrast","saturation"]`.

Both pass with the fix, and `cargo test -p or_cli --test semantic_cli` is 51
passed / 0 failed.

## Why the first test was not enough

The first draft of this page asserted the two-entry case only, and its first test
(pass the mask in, zero the *bypassed* entry) passed against the broken code
because removing the last entry cannot misplace a bit. The version that fails
needed the removal to happen **below** a set bit — a detail worth writing down,
because "the test is green" and "the test can be red" are different claims and
only the second one is worth committing.

## Limits

- A value of exactly the neutral amount removes the entry rather than storing an
  effect that does nothing. That is deliberate (an inert effect costs a pass and
  reads as "on" in the stack), but it means "set brightness to 0" and "remove
  brightness" are one operation, which is why the mask arithmetic had to be
  right here rather than only in the inspector.
