# A shutter only the root could set

Date: 2026-11-29

## The defect

Two halves, each invisible without the other.

**The renderer already reads a nested programme's shutter.** `render_with_background` does
`let shutter = program.shutter;` and integrates that window for whatever programme it is given,
including one a compound clip resolves to. But `resolve_sequence_program` built the nested
programme with `shutter: or_core::ShutterInterval::default()`, and `Default` for a shutter is
**CLOSED**. So a shot authored at a 180° shutter was drawn with no motion blur inside a sequence,
and correctly on its own. A shot that looks right alone and wrong inside a sequence is a bug
report nobody writes well.

**Nothing could set one anyway.** `timeline.sequence.set_shutter` existed as a command, but it
was not in `SEQUENCE_EDIT_COMMANDS`, so the scoped verb refused it — and the root's `shutter`
was the only one the product could change. The two halves were the same shape as the master and
buses: a value the format can hold on a sequence, which the product cannot set, while the
renderer may or may not honour it.

They are NOT the same case, and that is the point of recording both:

| value | a sequence may hold it | the renderer honours it |
|---|---|---|
| `master`, `buses` | file could, product could not | **no** — flattened into the outer mix → **refused** |
| `shutter` | file could, product could not | **yes** — the nested programme's window is integrated → **allowed** |

A shared answer ("sequences may not have either") would have been wrong for the shutter and a
shared answer ("sequences may have both") would have been wrong for the master. The rule is not
"sequences are second-class", it is **a value a sequence holds must be a value the renderer
applies**.

## The fix

`TIMELINE_SEQUENCE_SET_SHUTTER_ID` added to `SEQUENCE_EDIT_COMMANDS` (24 → 25), and the nested
programme built from `view.shutter` instead of the default.

## The lane

Runs `timeline.sequence.set_shutter` with `{"fraction_basis_points": 5000}` inside a sequence,
reads the held timeline back at 5 000 bp, then round-trips the whole project through
`encode_project`/`decode_project` and requires the value to survive — a shutter nobody can save
is a shutter nobody can use.

**Proven red** by removing the verb from the allow-list:
`OperationError { code: TimelineSequenceCommandNotAllowed }`.

## What this does NOT claim

- **Not that the frame looks different in a test.** The engine half is asserted on the PROGRAMME
  (`view.shutter` reaching `PreviewProgram.shutter`), because that is the value the integration
  reads; a frame comparison on a nearly-static fixture would pass either way.
- **Not that every sequence setting is now settable.** Frame rate and canvas have their own
  verbs on the root and remain a gap here; they change the sequence's SIZE and RATE, which the
  nested programme also carries, and they have not been audited the same way.
