# A name you could not change

Date: 2026-11-30
Host: Debian 13, i5-13500T, `LD_LIBRARY_PATH` pointed at the pinned FFmpeg 8.1.3 install.
Commit under test: the one that added `timeline.sequences.rename`.

## What was wrong

A sequence was named once, at creation, and never again. Row 85's note listed the app's
sequence surface as complete — create, open, read, add a track, put a title or a caption in,
take a clip out, move and trim, even markers — and none of it was false. What no sentence
mentioned was that a first guess was permanent.

The consequence is not cosmetic. A picker lists sequences by name; the identifier is never
shown. A project with three attempts at the same opening shot therefore held three rows called
"Shot A", and the only way to tell them apart was to open each one. Renaming by recreating is
not a workaround either: a compound clip names a sequence by id, so remove-then-create would
leave every clip that drew the old one dangling, and the engine refuses that removal for
exactly that reason (`TIMELINE_SEQUENCE_IN_USE`).

`grep -rn "sequences.rename"` over `crates/` returned nothing, which is what made this a
missing verb rather than a hidden control.

## The shape that shipped

| Piece | Where |
|---|---|
| `HeldSequence::with_name` | `crates/or_core/src/project_document.rs` |
| `apply_timeline_sequences_rename` | `crates/or_core/src/application/timeline.rs` |
| `TimelineSequencesRenameArguments { sequence_id, name }` | same file, with the other argument structs |
| `CommandEnvelope::rename_timeline_sequence` + descriptor | `crates/or_core/src/application/types.rs` (`COMMANDS` 40 → 41) |
| `ProjectHostHandle::rename_timeline_sequence` | `crates/or_app_bridge/src/api/timeline.rs` |
| `ProjectGateway::renameTimelineSequence` | `apps/or_app/lib/project/project_gateway.dart` + the Rust gateway |
| Pencil on the contents panel | `apps/or_app/lib/screens/sequence_contents_panel.dart` (key `sequence-contents-rename`) |
| One dialog for both questions | `apps/or_app/lib/screens/sequence_name_dialog.dart`, `initialName` |
| `or timeline rename-sequence --id … --name …` | `crates/or_cli/src/commands.rs`, help in `main.rs` |

Three decisions worth recording, because each had a plausible alternative:

1. **The name rule is creation's rule, at creation's sentence.** Blank and oversized answer
   `TIMELINE_SEQUENCE_NAME_INVALID`, whose sentence is "a sequence needs a name of 1 to 200
   bytes". The alternative was a fresh code for renames; that would be two rules about one
   word, and the one nobody tested would be the second.
2. **Two sequences may share a name.** A name is not an identifier — the picker disambiguates
   by what a sequence holds, which is what the panel shows. Refusing a duplicate would make the
   verb refuse a legitimate project.
3. **The rename is trimmed, and that is asserted rather than assumed.** `"  Opening shot  "`
   and `"Opening shot"` are one name; a list that showed them as two would be a list with two
   identical rows.

## The lanes

| Claim | Lane | Proven red by |
|---|---|---|
| A rename lands, trimmed, keeps its id, leaves the timeline alone, and is one undo step | `sequences.rs::a_sequence_can_be_renamed_after_it_is_created` | replacing the mutation with `let _ = name;` → `left: 0, right: 1` changes |
| Blank and oversized answer the name code; an unheld id answers the not-found code; nothing lands | `sequences.rs::a_rename_a_creation_would_refuse_is_refused_the_same_way` | (covered by the same mutation) |
| The window's door reaches it and reports the engine's own code | `timeline.rs::sequence_verb_tests::a_sequence_the_window_makes_can_be_renamed` | — |
| The terminal reaches it, trims, and refuses a blank name by code | `semantic_cli.rs::timeline_a_sequence_can_be_renamed_after_it_is_created` | — |
| The dialog opens with the current name SELECTED, refuses a blank answer, and still says Create for a new sequence | `apps/or_app/test/sequence_rename_test.dart` (3 lanes) | — |

Verified by hand on a scratch project as well:

```
$ or project create --file /tmp/rn/p.orproj --name Rename
Revision: 0
$ or timeline add-sequence --project /tmp/rn/p.orproj --name "Shot A" --id 7777…
Updated timeline sequence_id 77777777-… at revision 1.
$ or timeline rename-sequence --project /tmp/rn/p.orproj --id 7777… --name "Opening shot"
Updated timeline at revision 2.
$ or timeline sequences --project /tmp/rn/p.orproj
77777777-7777-4777-8777-777777777777  Opening shot  0 track(s), 0 clip(s)
$ or timeline rename-sequence --project /tmp/rn/p.orproj --id 7777… --name "   "
a sequence needs a name of 1 to 200 bytes
$ or timeline rename-sequence --project /tmp/rn/p.orproj --id 9999… --name "Nope"
the sequence this command names is not held by the project
```

## A wording defect the verb exposed

`TIMELINE_SEQUENCE_NOT_FOUND` said "the sequence **this clip** names is not held by the
project". That was true of the only caller that existed when it was written — placing a
compound clip — and false for a rename, where no clip is involved. It now says "the sequence
**this command** names", which is true of all four callers (create's duplicate check does not
use it, but placement, removal, the scoped command and the rename all do). The app's own
sentence for the code was already neutral ("That sequence is no longer in this project"), so
only the engine and terminal wording moved.

## What is NOT claimed

The rename does not touch the OUTPUT — a sequence's name appears nowhere in a rendered file, a
delivery record or the composition ledger, so renaming does not invalidate a delivery and the
`RenderSnapshot` digest is deliberately not folded into it. That is a property of names, not an
omission: a rename changes what the project calls a shot, not what it draws.
