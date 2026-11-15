# Saved looks: the grade travels, the framing does not

Date: 2026-11-16
Scope: `crates/or_core/src/effect_preset.rs` (new), `crates/or_core/src/timeline.rs`,
`crates/or_cli/src/commands.rs`, `crates/or_app_bridge/src/api/effect_library.rs`,
`crates/or_app_bridge/src/api/project.rs`, `apps/or_app/lib/screens/effect_browser_panel.dart`,
`apps/or_app/lib/screens/editor_inspector_panel.dart`, `scripts/or_ui.py`.

## What was missing

The library of the previous round could find a thing and apply it, and it forgot
everything the moment the panel closed. The mission names presets and favourites
explicitly (§7): someone who wants the same grade for the fifth time had to
re-derive it from three field values they remembered approximately.

## What was built

**A store owned by the engine** (`crates/or_core/src/effect_preset.rs`). One JSON
file per preset under `~/.or/presets` — the same root the companion tools already
use, so the CLI, an agent and the app agree on a path without any of them knowing
a bundle identifier. `OR_PRESET_ROOT` overrides it, which is what makes the store
testable without touching a person's real data.

**A preset is a look, not a layer.** It carries the effects, the bypasses and the
blend mode. It does **not** carry the transform, crop, opacity, mask, chroma key,
animation, transitions or audio, because those describe *this clip in this place*.
A preset that carried them would reframe every clip it landed on, which is not
what "apply my usual grade" means. This is the load-bearing decision of the round
and it has a unit test, a CLI test and a GUI journey behind it.

**A name is a name and a file is a slug.** `Warm Film 01` is shown as typed and
stored as `warm-film-01.json`. Refused names (empty, over 60 characters, or
containing a path separator) fail with a message that says what to type instead.

**A bypass bit that names no entry is refused.** A stale bit would switch off
whatever landed in that slot next, so the store rejects the file rather than
trimming the mask — the same rule the bypass mask already follows on a clip.

**Writes are atomic.** The file goes to a `.tmp` sibling and is renamed into
place, so a preset is either the old one or the new one.

**Three ways in, one meaning:**
- `or effects presets list|save|delete` for the assistant, with `--from-clip`
  capturing what the *project* holds rather than what a screen was showing.
- `timeline set-clip-visual --preset "Warm Film"` to apply one. It runs after the
  individual flags, so a caller passing both gets the preset rather than a merge
  of two opinions about the same stack.
- The inspector's `SAVED LOOKS` row: a `Save this look` button that asks for a
  name, a chip per saved look that applies it on tap, and a delete affordance per
  chip.

## The defect this round found in its own code

The first version of the inspector's apply path set `updateEffectStack = true`
without filling `effectStack`. The bridge reads that flag as "the caller is
stating the arrangement" and rebuilds from the list it carries, so flagging an
empty list **emptied the clip's stack**: the journey saved, read the file, and
found `effects: []` where the preset said `vignette`.

The fix fills the list from the preset's own entries. Worth recording because it
is a shape that will recur: a flag and its payload are two halves of one
statement, and setting the flag alone is a statement that says nothing.

## Proven able to fail

| Claim | How it was proven | What the failure said |
|---|---|---|
| Applying a look does not move the clip | making `apply_to` write the saved transform | `applying a look must not move the clip` (CLI), `nor move it` (unit) |
| The unit claim was not vacuous | the target's `x` was already 0 on the first draft, so zeroing it proved nothing; the target now carries `x = -1500` and `rotation = 45°` before the apply | the assertion now fails for the right reason |
| An unknown name says how to find the real ones | asserting the refusal text | `the refusal must say how to see what exists` |
| The store refuses a stale bypass bit | `preset.bypassed = 0b100` with two effects | `Err(PresetError::InvalidSettings)` |
| A GUI apply writes the grade and leaves the position | the journey reading the saved project | `expected … effects.0.kind to be vignette but it is null` (the flag-without-payload defect above) |

## The GUI journey

`scripts/ui_scenarios/effect-preset.json` (50 steps, `hosts: [macos, linux,
windows]`): new project → import → insert → select the clip → set vignette 40 and
x = 12 → Apply → `Save this look` → name it `Warm Film` → the chip appears → save
→ **wipe the grade and move the clip to x = −20** → Apply → tap the `Warm Film`
chip → Apply runs → save → read the project: `effects.0.kind == "vignette"`,
`amount_milli == 400`, `transform.x_milli_canvas == -200`.

PASS on **macOS and Debian**, 50/50 on both.

**Two harness facts found the hard way:** the inspector's list is lazy, so a field
that scrolled out of view is *not built* and `enter_text` fails with `Bad state: No
element` — every field needs its own `scroll_until` first; and `set-clip-visual`'s
field keys are `inspector-visual-<name>`, so `inspector-vignette` does not exist.

`scripts/or_ui.py` now gives every run its own `OR_PRESET_ROOT` under the report
directory, so a journey that saves a look can never write into the real store.

## Limits

- Favourites and recents are still missing: a look can be saved, applied and
  deleted, and there is no ranking of what someone reaches for most.
- The store is a directory, not a database: it lists at most 200 presets and
  sorts by name. That is enough for a person's own looks and not enough for a
  shipped collection.
- The Windows GUI journey has not run (Task Scheduler on that host still will not
  start a task, and SSH would be session 0). What *is* verified there:
  `cargo test --workspace` **1 087 passed / 0 failed / 33 ignored** at
  `362334dc`, which includes the 13 store tests, the preset round-trip CLI test
  and the bridge test.
- Gate counts after this round: Rust **macOS 1 141 discovered / 1 108 passed**,
  **Debian 1 140 / 1 107**, **Windows 1 120 / 1 087**, all 33 ignored; Flutter
  **653 passed** on macOS and 648 + 5 skipped on Debian.
