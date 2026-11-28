# Twenty refusals that spoke the engine's language

Date: 2026-11-28
Host: Debian, i5-13500T
App: `apps/or_app`

## The measurement

An audit over the bridge's own code table (`operation_error_code`, the one function that
decides the code carried by every failed command) against the window's one sentence
table:

```
union of codes the core and bridge can emit: 116
codes with a sentence in the window:           35
codes with none:                               81
```

Eighty-one is not eighty-one defects. Most of those codes are query failures, preview
errors and export states with their own surfaces. The part that matters is the twenty
that `operation_error_code` emits for a TIMELINE or MEDIA command, because those travel
the window's action path — `_runProjectActionAtSnapshot` → `projectErrorMessage` — and
none of the twenty had a sentence:

```
MEDIA_ID_ALREADY_EXISTS        TIMELINE_TRACK_ID_ALREADY_EXISTS
MEDIA_SOURCE_ALREADY_EXISTS    TIMELINE_TRACK_NOT_FOUND
MEDIA_NOT_FOUND                TIMELINE_BUS_NOT_FOUND
MEDIA_IN_USE                   TIMELINE_BUS_IN_USE
TIMELINE_LINKED_RIPPLE_UNSUPPORTED   TIMELINE_TRACK_NOT_EMPTY
TIMELINE_TRACK_LOCKED          TIMELINE_CLIP_ID_ALREADY_EXISTS
TIMELINE_CLIP_NOT_FOUND        TIMELINE_MEDIA_INCOMPATIBLE
TIMELINE_OVERLAP               TIMELINE_NOTHING_TO_DUCK
TIMELINE_OVERWRITE_SPLIT_REQUIRES_CLIP_ID
TIMELINE_LIMIT_EXCEEDED
TIMELINE_MARKER_ID_ALREADY_EXISTS
TIMELINE_MARKER_NOT_FOUND
```

So a locked track, a missing clip, a group still fed by tracks, and a drop that lands
inside a clip all reached a person as lowercase engine prose:

> timeline clip overlaps another clip on the same track

That sentence is true and it says nothing about the clip in the person's hand.

## What shipped

Twenty clauses in `projectErrorMessage`, each naming the move that resolves the refusal:

| code | the move |
|---|---|
| `TIMELINE_TRACK_LOCKED` | unlock it in the track header, then try again |
| `TIMELINE_OVERLAP` | move the clip, or trim the clip it runs into |
| `TIMELINE_MEDIA_INCOMPATIBLE` | put it on a track of its own kind |
| `TIMELINE_TRACK_NOT_EMPTY` | remove or move its clips before removing the track |
| `TIMELINE_BUS_IN_USE` | point those tracks elsewhere before removing the group |
| `TIMELINE_LINKED_RIPPLE_UNSUPPORTED` | unlink them first |
| `TIMELINE_NOTHING_TO_DUCK` | move them onto the same span first |
| `TIMELINE_OVERWRITE_SPLIT_REQUIRES_CLIP_ID` | the drop needs the clip it splits |
| `TIMELINE_LIMIT_EXCEEDED` | remove something before adding more |
| `MEDIA_IN_USE` | remove the clip first, or the media with it |
| `MEDIA_SOURCE_ALREADY_EXISTS` | use the existing row instead of importing again |
| (`*_NOT_FOUND`, `*_ID_ALREADY_EXISTS`) | refresh the project to see the current cut |

## The lane

`apps/or_app/test/project_error_message_test.dart::every timeline refusal a command can
return reads as a sentence` — a table over all twenty, asserting BOTH halves for each:
the sentence is present, and the engine's fragment did not win.

The second assertion is the one with teeth. A lane that only checked "not the engine
text" would pass on the empty-message fallback.

## The mutant

| mutant | result |
|---|---|
| drop the twenty clauses | `Expected: contains 'it is locked' / Actual: 'the engine fragment'` — `TIMELINE_TRACK_LOCKED must read as a sentence a person can act on` |

## What this does NOT establish

- The other 61 unmapped codes were NOT audited one by one. Some have their own
  surfaces (the export table, the preview banner); some may be dead; some may have the
  same defect on a path nobody exercised.
- The lane is a Dart unit test over the table. It proves the TABLE answers; it does not
  drive a command into each refusal through the bridge, so a code the bridge never
  actually returns still passes.
- Nothing enumerates this table from the Rust source, so the next code added to
  `operation_error_code` will not fail any lane until someone extends the table by
  hand. That is the same shape as the verb-surface and flag-surface defects already
  recorded, one level further out.
