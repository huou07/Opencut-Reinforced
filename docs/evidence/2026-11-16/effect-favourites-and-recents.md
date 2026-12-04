# What a person reaches for, remembered

Last reviewed: 2026-11-16

The library could find an effect by what it does, preview it, apply it and save a
whole look. It could not **learn**. Somebody who grades with the same three effects
every day opened the same category and read the same list every time, and the
effect they used ten seconds ago sat wherever the alphabet put it.

## Two lists, and why they are different

**Favourites** are starred explicitly and never reordered. A list that reorders
itself is a list you cannot learn: after a week of use the third star is still the
third star.

**Recents** are recorded automatically, newest first, capped at 8 and unique. Using
the same effect twice moves it to the front rather than filling the list with
duplicates — a recent list full of one entry would be a list of nothing.

Both are shortcuts above the categories, so the first screen of the panel answers
"what do I usually reach for" before it answers "what exists".

## The decisions that shaped it

**A use is recorded only after the apply succeeded.** Recording on the tap would
put a shortcut in front of the person to a command that had just been refused, and
the next tap would refuse again. The `_apply` path calls `_recordUse` after
`onApply`, so a recent always names something that worked.

**An id the catalogue no longer holds is dropped on read.** A store outlives the
build that wrote it: an effect can be renamed or withdrawn. `retain_known` prunes on
the way out, so a favourite for a withdrawn effect never becomes a tile that can
only fail. This is the same rule the preset store already follows with `Retain`.

**A broken history file is an empty history, not a failed panel.** The store parses
defensively: a file that is not JSON, or JSON from another shape, yields an empty
history and is then overwritten by the next star. The alternative — surfacing a
parse error — is a panel that cannot open until a file nobody knows about is
deleted. Pinned by `a_broken_file_is_an_empty_history_not_a_failed_panel`.

**Two widgets, two keys.** A shortcut tile and the same effect's catalogue tile show
one effect; sharing a key made `find.byKey` match both, and the first draft of the
widget test failed with *"Found 2 widgets with key [<'effect-browser-star-contrast'>]"*.
Tiles now carry a `keyPrefix` — `effect-browser`, `effect-browser-favourite`,
`effect-browser-recent` — so "the tile in Favourites" is addressable separately from
"the tile in Colour", for a test, for a finder and for an assistive technology.

**An implausible id never reaches the file.** Ids are bounded to 64 ASCII
alphanumerics and underscores. The bound is not cosmetic: the id becomes a widget
key and a file entry, and an unbounded string from a hand-edited file is a way to
make the panel allocate on every frame.

## Where the history lives

`~/.or/usage/effects.json`, beside `~/.or/presets` — the same root the companion
tools use, so the CLI, an agent and the app agree on one place without either of
them knowing a bundle identifier. `OR_USAGE_ROOT` overrides it, and `scripts/or_ui.py`
now sets that for every journey in all three runners, so a journey can never read or
write a person's real history.

Files are written to a temporary sibling and renamed into place, so the file is
always the old history or the new one.

## Proven able to fail

- `scripts/ui_scenarios/effect-favourites.json` — opens a project, adds a clip,
  asserts there is **no** FAVOURITES group before the star, taps
  `effect-browser-star-temperature`, then asserts both
  `effect-browser-group-favourites` and
  `effect-browser-favourite-entry-temperature` exist. **PASS on macOS, Debian and
  Windows**, 22 steps on each.
- `apps/or_app/test/widget_test.dart` "the effect library remembers what a person
  stars and used" — starring adds the group, a second tap removes it (a star is a
  toggle, not a one-way door), and applying records a use that raises the RECENT
  group. **Proven red** by replacing the shortcut groups with `const <Widget>[]`:
  `Found 0 widgets with key [<'effect-browser-group-favourites'>]` with the reason
  `starring an effect must add it to the shortcuts`.
- `crates/or_core/src/effect_usage.rs` — ten tests on the store's own rules.

## Limits

- The recents are not per-project. A look used on one project appears while grading
  another, because the effect is the same effect; a person who wants project
  isolation has favourites.
- The history is not edited from the ledger: unfavouriting is the star, and clearing
  the recents is deleting the file. A "clear history" control is an addition, not a
  gap, and is listed in the capability matrix.
- The journey ran on **macOS, Debian and Windows**, `RESULT: OR_UI=PASS` with all 22
  steps on each, all three at `5b2cc9ab`.
