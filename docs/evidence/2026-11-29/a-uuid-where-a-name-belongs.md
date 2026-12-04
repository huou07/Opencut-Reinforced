# A UUID where a name belongs

Date: 2026-11-29

## The defect

A compound clip inside a sequence was labelled:

```
Sequence 02426a3e-bc39-41f3-96b2-38e3db6eeb3f
```

The contents panel exists for one purpose — to say what a sequence holds — and it showed an
internal identifier in the place where it should have said `Shot A`.

The rule against this already existed. `ProjectTimelineClipView.media_name` carries a doc
comment saying exactly why:

> The timeline draws its clip titles from this rather than looking the media up in the
> library: the library arrives one page at a time, so a clip whose media sat on an unloaded
> page fell back to `Media <id>`, and a media id is an internal identifier a person must
> never be shown.

The rule was applied to media and not to sequences, because `sequence_id` was added for a
different caller (something that needed to OPEN the sequence) and the panel reused it for
display. Both facts were individually reasonable; together they shipped a UUID.

## The fix

`sequence_name: Option<String>` beside `sequence_id`, filled from the `project.sequences`
query through a `sequence_names()` helper shaped exactly like the existing `media_names()` —
same reason, same shape, so the next surface that needs a name has a pattern to copy rather
than a lesson to relearn. The id is STILL carried, because a caller that opens the sequence
needs it; the two answer different questions.

A sequence the project no longer holds answers no name, so a dangling reference reads as
`Sequence` rather than falling back to the identifier. That is the behaviour the widget lane
pins.

## The lanes

| claim | lane |
|---|---|
| the view carries the name AND the id | `a_compound_clip_carries_its_sequence_name_and_not_only_its_id` |
| a dangling reference carries no name | same lane, second half |
| the panel shows the name | `a compound clip is labelled with the sequence NAME` |
| …and never the identifier | same lane's `find.textContaining('02426a3e')` |
| a dangling reference reads as `Sequence` | `a sequence the project no longer holds reads as Sequence` |

**Proven red** by setting `sequence_name: None` in the builder: `left: None`, `right:
Some("Shot A")`.

## An existing lane was pinning the defect

`apps/or_app/test/sequence_contents_panel_test.dart::a compound clip is named by the sequence
it draws` asserted `find.text('Sequence sequence-2')` — the identifier — and it passed for as
long as the defect shipped. Its COMMENT was right ("two compounds of two different sequences
are two different pictures, and a row reading only `Sequence` would make them the same shape
on screen"); its assertion pinned the implementation rather than the contract.

That is worth recording separately: a lane written from the behaviour it saw will defend that
behaviour. The fixture now carries `sequenceName: 'Shot 2'` and the lane requires
`find.text('Shot 2')` AND `find.textContaining('sequence-2')` to find nothing, so it would
fail on either half of the mistake.

The widget lanes assert the ABSENCE of the identifier as well as the presence of the name. A
lane that only checked for `Shot A` would pass on a surface that showed both.

## What this does NOT claim

- **Not that every id is hidden.** A render receipt, a job id and a sequence id passed to a
  verb are all identifiers a person may legitimately need to copy. The rule is about LABELS.
- **Not that the panel now reads complete.** Its drill-in half is still missing (R16, the 53
  callback note), and this change is about the surface it already has.
