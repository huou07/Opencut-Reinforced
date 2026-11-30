# A caption the lane would not offer

Date: 2026-11-30
Host: Debian 13.

## What was wrong

The timeline lane's add menu hid **Add caption** inside a drill-in, and refused a caption added
by keyboard shortcut with a sentence telling the person to use the sequence's own panel.

Both were written for a real reason, once. The menu's comment said offering a caption inside a
sequence "would append a clip to the project while the rows on screen are the sequence's". That
was true when written: the lane's handlers all addressed the ROOT timeline. It stopped being true
when the scoped verbs landed, and the comment outlived its truth — the same way the marker
control's comment outlived a type that does not exist.

The evidence the comment was stale was already in the tree: `insert_sequence_caption_clip` exists,
the contents panel offers **Add a caption**, and `(Caption, Caption)` is one of the four legal
pairs in `validate_clip_state`. So a person could put a caption into a sequence from one panel and
not from the timeline they were staring at — and a caption TRACK in a shot had no way to receive
anything from the lane, which is a track that exists and cannot be used.

## The rule, extracted

`apps/or_app/lib/screens/timeline_menu_rule.dart` — `timelineMenuItems(...)` returning a
`TimelineMenuItems` with one boolean per item, plus `hasTrack`, `hasBelowTracks` and `isEmpty`.

The rule is about **handlers**, not about kinds. Re-deriving "may a sequence hold a caption?" in
the menu would be a second copy of an answer the engine already owns, and the second copy is how
this class of defect keeps happening. The screen passes a handler for the level it drew; the rule
decides whether to offer it.

Two items genuinely cannot be scoped and are root only, each for its own stated reason:

| Item | Why root only |
|---|---|
| Add sequence clip | a compound inside a shot would nest one level past `MAX_COMPOUND_DEPTH`, which the engine refuses |
| Import / export captions | a subtitle FILE is the project's, and neither verb takes a track |

## Why this needed three attempts to write

This is the third time the same sentence has been re-derived inside the widget:

1. The **marker** control, hidden inside a drill-in and excused by `CompositionFrame::record` — a
   type that exists nowhere in this tree.
2. The **marker menu**, whose move/rename/delete reached ROOT verbs while the panel drew a shot.
3. The **caption**, hidden at a level that could honour it.

Each was fixed by hand, in place, and each fix left the next branch to be written by hand too. The
extraction is the fix that does not need to be repeated: there is now one place that answers "what
does this menu offer", and it has four lanes.

## The lanes

`apps/or_app/test/timeline_menu_rule_test.dart`:

| Lane | Claim |
|---|---|
| a sequence offers a title, a caption and a marker it can honour | all four track kinds, both clip kinds and the marker are offered when handlers exist |
| the two things that genuinely cannot be scoped are root only | the compound clip and the subtitle file |
| no handler means no item, at either level | `isEmpty` is true with six absent handlers |
| the dividers are drawn only around items that exist | tracks-only and marker-only both put one divider in the right place |

A **fifth** attempt was written and abandoned, and that is the useful part: `sequence_lane_controls_test.dart`
tried to build `EditorTimelinePanel` in a widget test and could not — the panel takes seventeen
required parameters, because it is a real editor rather than a list. That is exactly the reason the
rule had to come OUT of the widget before it could be proven.

## What is NOT claimed

The rule does not decide whether a SEQUENCE may hold a caption or a title; the engine does, and has
always said yes. The rule decides only what to OFFER, and offering is the half the app owns.

Nothing here asserts that a menu item, once offered, works: the handlers themselves are proven by
the verb lanes (`a_caption_inserted_inside_a_sequence_lands_on_its_caption_track` and the title
half). A menu lane that ran the whole insert would have to build the panel, which is the thing
this slice worked around.
