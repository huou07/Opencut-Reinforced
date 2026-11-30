# What shape this shot is

Date: 2026-11-30
Host: Debian 13, pinned FFmpeg 8.1.3 via `LD_LIBRARY_PATH`.

## What was wrong

The rule R16a1 was recorded a day earlier, in this form: *a value a sequence holds MUST be a
value the renderer applies*. It was written to REFUSE a sequence's own master and buses, and to
ADMIT its frame rate, canvas and shutter — and the three admittees were added to
`SEQUENCE_EDIT_COMMANDS` for exactly that reason.

What nobody checked is the other direction. The renderer read all three, and the window could
state NONE of them:

| Value | Engine verb | Terminal | Window |
|---|---|---|---|
| canvas | `timeline.sequence.set_canvas` | yes | **no** |
| frame rate | `timeline.sequence.set_frame_rate` | yes | **no** |
| shutter | `timeline.sequence.set_shutter` | yes | **no** |

And of the three, the canvas and rate were worse than unreachable: `create_timeline_sequence`
hard-codes 24/1 and 1920×1080, so a sequence made in the window was permanently that shape. A
window that can make a sequence and cannot say what shape it is makes one kind of sequence.

`grep -rn "set_sequence_canvas\|set_sequence_frame_rate\|set_sequence_shutter" crates/or_app_bridge/src apps/or_app/lib`
returned nothing, which is what made this a missing door rather than a hidden control.

## The shape that shipped

| Piece | Where |
|---|---|
| `ProjectHostHandle::set_sequence_output` | `crates/or_app_bridge/src/api/timeline.rs` — three values, each through `run_sequence_command` |
| `ProjectSequenceTimelineView.shutter_basis_points` | `crates/or_app_bridge/src/api/views.rs` — the third of the three the view now carries |
| `ProjectSequenceTimeline.shutterBasisPoints` | `apps/or_app/lib/project/project_gateway.dart` |
| `setSequenceOutput` on the gateway | abstract + `_RustProjectSession` |
| `SequenceOutputDialog` | `apps/or_app/lib/screens/sequence_output_dialog.dart` |
| Contents panel button (key `sequence-contents-output`) | `apps/or_app/lib/screens/sequence_contents_panel.dart` |
| The counts line states rate, shape and shutter | same file |

Three decisions worth recording:

1. **Three values, one door.** The engine records one command per value, so a panel that sent
   three would leave a person undoing one gesture three times. The door applies them in order and
   re-reads the revision between writes, because its own first write makes the caller's revision
   stale — a caller that stated all three in one gesture should not be told `HistoryConflict`
   about a write it did not make.
2. **Blank means "leave it alone", and a half-stated canvas is refused.** The engine already
   spells absence as a missing key, so the door keeps that shape (`Option` in, `Some(None)` never
   invented). But a canvas with a width and no height is a mistake, not a default, and the DIALOG
   refuses it before the engine has to answer "the arguments are invalid" — which names no field.
3. **Degrees at the surface.** A shutter is a fraction of the frame interval in the engine and an
   angle to every camera operator. 360 degrees is one interval, so the conversion is a ratio.
   **This is where I broke it once**: the first version divided by 100, which showed a 180 degree
   shutter as `50.0`. A lane caught it (`Found 0 widgets with text "180.0"`).

## The lanes

| Claim | Lane | Proven red by |
|---|---|---|
| All three land, one at a time is the same door, none is not an edit, a half canvas is `INVALID_ARGUMENTS` | `timeline.rs::sequence_verb_tests::a_sequence_output_stage_can_be_stated_from_the_window` | skipping the shutter write → `left: 0, right: 5000` |
| The fields open on what the sequence is; a shutter asked in degrees is answered in basis points; half a canvas cannot be submitted; a rate that is not `NUM/DEN` is refused in the field | `apps/or_app/test/sequence_output_dialog_test.dart` (4 lanes) | the degrees bug above, caught by the first lane |
| The counts line still leads with what the sequence holds | `sequence_contents_panel_test.dart::the counts say how much the sequence holds` — relaxed to `textContaining` because the line now also states the output | — |

`fraction_basis_points` for 180 degrees is 5 000 and for 90 degrees 2 500, which the dialog lane
asserts directly rather than trusting the formula.

## What is NOT claimed

The dialog asks for a rate as `NUM/DEN` rather than offering a list. A list would be a second
place that knows which rates exist, and the engine accepts any positive rational — a project
mixing 23.976 and 25 is a real project, and a picker of eleven presets would be a picker that
cannot express it.

Changing the canvas does not RESIZE what is already inside the sequence. A nested clip keeps its
own source dimensions and is placed in the new frame by the renderer's own fit, exactly as it
would be if the sequence had been created at that size — moving content around on a canvas
change is an edit nobody asked for.
