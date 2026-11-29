# A sequence you can edit from inside

Date: 2026-11-29
Matrix row: 37, nested/compound sequences

## What was wrong

`HeldSequence` had shipped, `ClipContent::Compound` had shipped, and the preview drew a
nested sequence byte for byte. None of it was usable: a sequence could be created and
drawn, but **no command could put a clip inside one**. A compound clip drew an empty
timeline, and the only way to fill a sequence was to hand-edit a JSON file that the
command path would then refuse to re-save if the result did not validate.

## The decision

One scoped verb, `timeline.sequences.command`, that runs an ordinary timeline command
against a held sequence. `docs/adr/0024-a-sequence-is-edited-through-the-timelines-own-verbs.md`
records why a second family of verbs was rejected: 24 verbs' worth of validation would
have been copied, and a copied rule is a rule that drifts.

## What the lanes prove

| Claim | Lane | Proven red by |
|---|---|---|
| a sequence can be filled from inside, and the root timeline stays empty | `crates/or_core/src/application/tests/sequences.rs::a_sequence_can_be_filled_from_inside_itself` | not restoring the root (the root gained the sequence's tracks) |
| one inner edit is one undo step, and the track survives its clip's undo | `...::an_edit_inside_a_sequence_is_one_undo_step` | — |
| a document-level verb cannot reach the inside of a sequence | `...::a_command_that_is_not_a_timeline_edit_cannot_run_inside_a_sequence` | `if false &&` on the allow-list (the shader was added) |
| a sequence the project lacks is refused | `...::an_edit_to_a_sequence_the_project_lacks_is_refused` | — |
| a self-containing sequence is refused from inside, and nothing lands | `...::an_inner_edit_the_timeline_refuses_lands_nothing` | dropping the per-sequence walk (the cycle was accepted) |
| the verb is reachable from the CLI and the edit really lands inside | `crates/or_cli/tests/semantic_cli.rs::a_sequence_can_be_filled_without_leaving_the_sequence` | — |

## A real defect the lanes found

The registry check walked nesting from the ROOT timeline. That reaches only sequences
some clip draws, so `A` could be filled with a clip naming `A` before anything drew `A`,
and the cycle would surface later — on an unrelated edit, or on save. The third sabotage
above is exactly that mutant, and it stayed green until the walk was changed to check
every held sequence from itself.

## Two smaller decisions worth naming

**The inner version is optional.** The first draft demanded a `schema_version` on the
inner call, which meant the CLI had to carry a copy of a number the core already
publishes — and it went stale on the first `timeline.track.add` (schema 2). A build calling
its own dispatch table states the version it publishes; a caller that states one anyway is
still held to it.

**The change set is the registry change, not the inner one.** A caller already knows which
clip it asked to add. What it cannot know is that the document-level truth is now "this
sequence is different", which is what undo needs and what a second window watching the
project needs.

## What this does NOT claim

- No drill-in EDITOR in the app: the verb and the CLI are the surface, and the app's
  sequence picker still only places a compound clip.
- Undo granularity inside a sequence is per scoped command, not per inner operation.
- A nested sequence's sound is still flattened by `push_sequence_audio` rather than mixed
  as its own bus.
