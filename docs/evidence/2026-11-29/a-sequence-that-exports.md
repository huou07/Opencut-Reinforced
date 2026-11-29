# A sequence that exports

Date: 2026-11-29

## The gap this closes

The nested-sequence row was finished in pieces, and each piece had a lane:

| claim | lane | door it used |
|---|---|---|
| a compound clip is LAID OUT with its sequence | `a_project_with_a_compound_clip_lays_out_a_nested_programme` | `load_program_from_session` |
| a compound clip DRAWS its sequence | `a_compound_clip_draws_the_sequence_it_names` | `render_with_size` (the preview's) |
| the sequence's sound reaches the mix | `a_compound_clip_hands_its_sequence_sound_to_the_mix` | `add_clip` |

Two doors onto a frame exist, and the export uses the OTHER one:

```rust
// the preview
resources.render_with_size(program, time, size, …, RenderOutput::Packed, &cancellation)
// the export, from export_program
resources.render_integrated(&render_program, time, Some(output_size), None, true,
                            render_output, background, cancellation)
```

`render_with_size` calls `render_integrated`, so today they share one implementation and the
nested branch inside it serves both. That is exactly why the missing lane mattered: if the
nested branch had been written in `render_with_size` — the door the draw lane used — both
existing lanes would stay green while every export of a compound clip wrote a black
rectangle. The layout lane never draws; the draw lane never uses the export's door.

## The lane

`an_export_of_a_compound_clip_draws_the_sequence_it_names` asks for a frame the way
`export_program` does — `render_integrated`, the export's size, `fail_on_decode_error` on,
`RenderOutput::Packed`, `SyntheticColor::TRANSPARENT` — and requires it to be the sequence's
own frame **byte for byte**, plus a non-blank ink test. The sequence is also drawn through
the SAME door, so a difference can only come from the nesting rather than from the doorway.

`PreviewProgram` is not `Clone`, and does not need to be: `inner_program(key, duration)` is a
pure builder, so asking it twice gives two programmes describing one sequence. That is
stated in the lane rather than left for a reader to work out.

**Proven red** by disabling the nested branch (`if false && let Some(nested) = …`):

```
the export frame renders: PreviewError { code: "EXPORT_MEDIA_DECODE_FAILED",
  message: "the media source file does not exist" }
```

That sentence is worth reading twice: it is what exporting a compound clip looks like when
the nested branch is absent — the renderer falls through to the placeholder source, which
does not exist because a compound clip has no source. The failure is loud here only because
this lane turns `fail_on_decode_error` on, which the export also does; the preview path
tolerates a decode error, which is why a missing arm could exist without a visible symptom.

## What this does NOT claim

- **Not that a compound clip may nest three levels deep in an export.** `MAX_COMPOUND_DEPTH`
  is enforced where a programme is built, and this lane uses one level.
- **Not that a nested sequence's audio is re-encoded per sequence.** The mix is flattened into
  the outer programme (R16d), so an export mixes one level and the flattening is what the
  audio row's lanes cover.
- **Not that the export was ever broken.** It is not: `render_with_size` delegates, so the
  nested branch was already reachable from both doors on the day it was written. The lane
  exists so that the next person who moves that branch — or adds a second frame doorway —
  finds out from a red lane instead of from a black export.
