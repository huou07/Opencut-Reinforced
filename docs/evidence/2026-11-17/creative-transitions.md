# Four creative transitions, and the contract that says what a transition is

Date: 2026-11-17
Revision: `2beb8b69` (measured and changed on this tree)

## The gap

`docs/reference/capability-matrix.md` carried the transition library as PARTIAL:

> ten kinds ship; push and glitch exist, but whip pan, light leak, film burn,
> morph and image-mask wipes do not

Four of those are implementable with what the renderer already has. Image-mask
wipes need an authored matte asset, which is a different feature.

## What was added

`TransitionKind` grew from 10 to 14, each with a wire name, aliases, a label, a
catalogue entry with search tags and a bridge code:

| Kind | What it does, in the renderer |
|---|---|
| `WhipPan` | 8-sample exponential smear along the travel direction, the trail shrinking with progress so at 1 the frame is byte-identical |
| `LightLeak` | warm colour mix from two off-centre sources, `(1 - progress)` scaled, so the clip arrives out of light |
| `FilmBurn` | a hot advancing front + scorched base, complete at progress 0 and gone at 1 |
| `Morph` | inward displacement (scale 0.72 → 1.0) plus an alpha dissolve |

## The contract, moved into the types

The existing lane `every_transition_is_whole_at_both_ends_of_its_progress`
required a transition to be byte-identical at progress 1 and either alpha-cut or a
uniform target colour at 0. It carried **its own list** of which kinds fade
through a colour:

```rust
let through_colour = [TransitionKind::FadeThroughBlack, TransitionKind::FadeThroughWhite];
```

That is the same shape of defect the effect-bounds round removed: a second place
that must be updated by hand whenever the set grows. A new kind that faded through
a colour would have been silently classified as a reveal.

The declaration now lives on the type:

```rust
pub enum TransitionArrival { AlphaCut, TargetColour(u8, u8, u8) }
TransitionKind::arrival() -> TransitionArrival
```

The renderer reads it (`film_burn_base()` takes the scorched colour from
`FilmBurn.arrival()`) and the lane reads it, so a kind cannot disagree with itself.

## Three bugs the contract lane caught, all mine

Written the first time, three of the four kinds failed the lane it was written
against:

1. **`WhipPan` was smeared at progress 1** — a constant trail left a permanent
   blur instead of passing the frame through. The trail now scales with
   `(1 - progress)`.
2. **`WhipPan` panicked** at `index out of bounds: the len is 4096 but the index
   is 4096`: `source.round()` on a value under the width rounds *up* to the width,
   one past the row. The float bounds test cannot catch that; the index is clamped
   after rounding. The same bug then appeared in `Morph` and was fixed the same way.
3. **`LightLeak` and `FilmBurn` had the direction of progress inverted** — the leak
   was present at the end and the burn consumed the picture as it *arrived*. Both
   were written from the visual idea instead of from the contract.

None of these were subtle once the lane spoke, which is the point: the contract is
cheap to satisfy and expensive to guess.

## The lane that stops four names being one effect

`the_four_creative_transitions_do_not_render_the_same_picture` renders all four at
mid progress on a **gradient** frame (a flat frame makes a spatial effect
invisible), and asserts every pair differs and that each differs from the source.

**Proven able to fail.** Giving `Morph` the same body as `WhipPan`:

```
whip_pan and morph render the same picture at mid progress
```

A second lane asserts the distinguishing *properties*, not just difference: a whip
pan turns crisp stripes into more than four intermediate values on one row, and a
morph leaves the outer column with less coverage than the centre.

## Reachability

A kind that the picker cannot offer and the file cannot store is not shipped. All
five paths were extended, and three of them are compiler-enforced:

- `TransitionKind::parse`/`wire_name`/`label`/`ALL` — a `match` on the enum, so a
  missing arm does not compile.
- `or_core::catalog` — the existing lane
  `every_transition_the_renderer_draws_is_in_the_catalog` failed with
  `the catalogue has no entry for whip_pan_transition` until the four entries
  existed.
- The bridge's `transition_kind_code`/`transition_from_view` — numeric codes 11–14,
  appended so the ten existing codes keep their meaning.
- Dart `ProjectTimelineTransition` and `_rustTransition` — an exhaustive switch,
  so the analyzer failed with
  `isn't exhaustively matched ... whipPan` until it was extended.
- `_transitionWireName` in the inspector — a third exhaustive switch the analyzer
  also caught. **This is the argument for exhaustive switches:** the alternative is
  a `_ => 'unknown'` arm that silently ships a transition whose picker entry does
  nothing.

One over-specified lane had to be corrected rather than the code: the bridge's
`filters_narrow_and_unknown_filters_do_not_fail` asserted `warm` returned exactly
one entry. Adding the tag `warm` to the light leak made it two. The lane now asserts
that the search *finds temperature* and *narrows the list*, which is the property it
was always trying to state.

## What this does not do

- No image-mask transitions: those need an authored matte, which is a separate
  feature with its own asset story.
- No name-level symmetry everywhere: the four new kinds are drawn by the same
  compositing pass as the others, so they work in preview and export identically,
  but the renderer still draws one composited picture at a time — hence `Morph`
  being a displacement rather than optical flow.
- No GUI screenshot in this round. The picker reads the enum through the wire-name
  switch the analyzer now checks exhaustively, but the visual result of each new
  transition has not been inspected by eye.
- macOS only; Debian and Windows have not run these lanes at this revision.
