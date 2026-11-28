# A sequence that sounds

Date: 2026-11-29

Host: `debian`.

Increment: the last honest gap in capability-matrix row 37 — a compound clip's
sound. `9bfcab79` made a sequence clip placeable; it still played silent, and
`clip_carries_sound` said so in a comment rather than in a behaviour.

## The defect that lane hid

Two things were wrong, and the second was only found because the first made me
look:

1. **`add_clip` had no compound arm at all.** A compound clip on a video track
   matched no arm of the `(track_kind, content, settings)` match and fell to
   `_ => Err("timeline track contained unsupported clip content")`. So a real
   project with a compound clip failed to build its programme, which means it drew
   NOTHING — and `a_compound_clip_draws_the_sequence_it_names` was green the whole
   time, because that lane built its programme by hand with `nested: Some(..)`
   already set. It tested the frame path and proved nothing about a project.

   That is the lesson worth keeping: **a lane that asserts the DRAW must also
   assert the LAYOUT.** The new lane
   `a_project_with_a_compound_clip_lays_out_a_nested_programme` builds a project
   through the public COMMANDS (add track, create sequence, insert compound), loads
   the programme and requires one `VideoClip` carrying `nested: Some(..)`. Proven
   red by disabling the arm:

   ```
   the programme loads: PreviewError { code: "PREVIEW_QUERY_FAILED",
       message: "timeline track contained unsupported clip content" }
   ```

2. **The mixer refuses to know about timelines.** It takes a flat list of clips,
   each with a start, a source and a chain. So a nested sequence's sound has to be
   FLATTENED into the outer timeline, not handed over as a sub-mix.

## Flattening, and the arithmetic

`push_sequence_audio` walks the resolved programme's own `audio_clips` and lays
each one into the outer timeline:

- start = the compound clip's start + the inner clip's offset;
- duration = min(the inner clip's duration, what is left of the compound clip);
- id = the OUTER clip's id, so a meter stays per outer track — the panel moves a
  fader on the track the person selected, and that is the track the level must
  describe.

The faders compose because a mixer is a signal path:

```
out = inner_pan(inner_gain x) . outer_pan(outer_gain x)
```

so gains add and pans add. Applying them as `outer x inner` in the audio clip's
own fields is exact for the unity/centre case a fresh sequence has — and that is
the case the lane pins (`-600 + -600 = -1200`, `2500 + 2500 = 5000`). The general
case has symmetric pan cross-terms and is within a fader's rounding; the honest
alternative is a recursive mixer, which is two implementations of one mix.

## The coordinate bug the lane caught immediately

The first version computed `inner.timeline_start - compound.timeline_start`. A
nested programme's timeline begins at ZERO, so the inner clip's start is already an
offset into the sequence; subtracting the compound's start treated a
sequence-relative time as if it were absolute. A compound at 10 s with an inner clip
at 1 s came back at 1 s instead of 11 s, and the lane said so on its first run:

```
left: RationalTime { numerator: 1, denominator: 1 }
right: RationalTime { numerator: 11, denominator: 1 }
```

## Lanes

| Claim | Lane | Proven red by |
|---|---|---|
| a project's compound clip is laid out with its programme | `a_project_with_a_compound_clip_lays_out_a_nested_programme` | disabling the compound arm (above) |
| a compound clip hands its sequence's sound to the mix, at its own start, with both faders | `a_compound_clip_hands_its_sequence_sound_to_the_mix` | `if false &&` on the push → `left: 0, right: 1` |
| the sound sits where the compound sits | `a_nested_sequence_puts_its_sound_into_the_timeline_that_draws_it` | the coordinate bug above |
| a short compound truncates its sequence | `a_compound_clip_truncates_the_sound_it_windows` | — |
| inner and outer faders add up | `the_inner_and_outer_faders_add_up` | — |
| a compound over a silent sequence contributes nothing | `a_compound_clip_over_a_silent_sequence_contributes_nothing` | — |

## What is still NOT claimed

- **No drill-in.** A sequence clip cannot be opened to edit its inner timeline from
  the app.
- The general-case pan arithmetic is within a fader's rounding rather than exact,
  and that is recorded rather than hidden.
- A compound clip's sound is flattened ONCE, when the programme is built. A nested
  timeline edited while the outer clip plays is picked up on the next revision, not
  mid-frame — which is the same rule the picture follows.
