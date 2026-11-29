# A value the renderer applies

Date: 2026-11-29

The rule, stated once: **a value a sequence holds must be a value the renderer applies.**
Everything else is either refused or a silent lie.

That rule settled two findings in one day, in opposite directions.

## Refused: master and buses

A held sequence owns a whole `ProjectTimeline`, so a file can carry a master gain and named
buses on one. The flattening (`push_sequence_audio`) moves a sequence's sound INTO the outer
timeline, where `apply_master_bus` runs once and a bus is resolved in the OUTER programme. So a
sequence's own master would silently sound like no master, and its own bus would send into
nothing.

Both doors closed: the verbs are absent from `SEQUENCE_EDIT_COMMANDS`, and
`validate_sequence_registry` refuses a held timeline carrying either. The root is allowed both,
because it is the programme that applies them.

## Allowed: shutter, frame rate, canvas

`resolve_sequence_program` builds a nested programme out of a `SequenceTimelineView`. That
programme's `shutter` is integrated by `render_with_background`, its `frame_rate` decides how
long a frame is, and its `canvas` decides how big the picture is — so **all three are read**.

Two of them could already be set on a sequence; the shutter could not, and it was also
hard-coded to `ShutterInterval::default()`, which is CLOSED. A shot authored at a 180° shutter
was drawn with no motion blur inside a sequence and correctly on its own, which is a bug report
nobody writes well.

All three verbs now run inside a sequence, and the nested programme is built from the view
instead of from defaults.

## And then the shutter was still not applied

Carrying `view.shutter` into the nested programme and letting a sequence SET it were both real
fixes, and both were incomplete. The compound clip rendered its sequence through
`render_with_background`, and that function — 766 lines — contains **zero** references to
`shutter`. Only `render_integrated` integrates a window, and the nested path never called it.

So the value travelled: file → query answer → nested programme → nothing. The lane that proved
the fix asserted `nested.shutter == open`, which is true and changes no pixel.

Caught by asking the next question instead of stopping at the green: *who reads this field?* The
answer took one brace-counting pass over the function body. The nested render now calls
`render_integrated`, and the new lane asserts PIXELS — a moving title drawn at a closed shutter
and at 5 000 bp must differ, **proven red** by forcing `render_integrated` onto the closed path:
`drew 0 differing pixels, which is what dropping the window looks like`.

Nested integration composes with outer integration in the right direction: the outer window is
the picture's exposure, the inner window is what each of those instants contains. The cost is the
product of the two sample counts, which is why both are bounded.

## Why one answer for both would have been wrong

"Sequences may have either" would have left a master silently ignored. "Sequences may have
neither" would have left a shutter, rate and canvas that the renderer honours and the product
cannot set. The shared question is not *what may a sequence have* — it is *does the renderer use
it*, and the answer differs per value, so the code has to differ per value too.

## Lanes

| claim | lane |
|---|---|
| a sequence cannot be told to set a master | `a_sequence_cannot_be_told_to_set_an_output_stage` |
| a filed sequence holding one is refused | `a_sequence_that_states_an_output_stage_cannot_be_written` |
| a sequence can set its shutter, and it survives the file | `a_sequence_can_state_its_own_shutter` |
| a sequence can re-rate and resize itself | `a_sequence_can_resize_and_re_rate_itself` |

All four **proven red** by their own sabotage: removing the verb from the allow-list (twice),
deleting the registry check, and restoring the root-only scan.

## What this does NOT claim

- **Not that every timeline value is audited this way.** These five were found by reading the
  nested programme's fields one at a time; a sixth field added tomorrow would need the same
  check, and nothing enforces that mechanically.
- **Not that a sequence's own master would be impossible to support.** It would need the mixer to
  apply each level's stage before summing — a recursive mixer, which is the second
  implementation of one mix that `push_sequence_audio`'s doc refuses on purpose.
