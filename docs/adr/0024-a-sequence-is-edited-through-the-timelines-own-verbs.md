# 0024 — A sequence is edited through the timeline's own verbs

Status: Accepted (2026-11-29)

## Context

A sequence became a first-class value on 2026-11-29: a project holds `Vec<HeldSequence>`,
a clip may name one (`ClipContent::Compound`), and the preview draws it byte for byte.
One gap remained, and it made the whole feature inert: **nothing could put a clip inside a
sequence**. A sequence could be created, named, drawn and removed; a compound clip drew an
empty timeline until the file was edited by hand, and the encoder refuses a registry it
cannot validate.

The obvious shape is a second family of verbs — `timeline.sequence.clip.insert`,
`timeline.sequence.track.add`, and 22 more — and it is the wrong one. Every rule the root
timeline enforces (no overlapping clip, no edit to a locked track, no compound deeper than
`MAX_COMPOUND_DEPTH`, no text clip on a video track, capacity bounds, history shape) lives
in the existing handlers. A second family would be a second copy of all of it, and two
copies of a rule are two rules that will disagree.

## Decision

One scoped verb, `timeline.sequences.command`, carrying `{ sequence_id, command }` where
`command` is one ordinary command call. The handler:

1. refuses any inner command not in `SEQUENCE_EDIT_COMMANDS` with
   `TIMELINE_SEQUENCE_COMMAND_NOT_ALLOWED`. The list is the timeline's own verbs —
   tracks, clips, captions, markers, a held sequence's own shutter, rate and canvas —
   and nothing that edits the project, the media or a registry, because those are
   document-level facts rather than timeline ones;
2. takes the held sequence's timeline and puts it in the document's root slot
   (`ProjectDocument::swap_timeline_for_command`), runs the SAME handler through the SAME
   table (`ProjectSession::dispatch_command`, extracted from `execute_command`), and swaps
   the root back out;

3. discards the history the inner handler wrote, because it names track and clip indices
   in a timeline that is not the root one, and writes one `TimelineSequencesChanged`
   entry carrying the whole edited sequence instead;

4. validates the edited registry before installing it, and restores the revision, so a
   refused edit has not happened rather than being rolled back.

The inner command's `schema_version` is **optional**, and an absent one means the version
this build publishes for that command. Stating one is still checked. That is the
difference between a client negotiating a schema and a build calling its own table.

## Validation now walks every sequence, not only the root

The registry check used to walk from the root timeline. That reached only the sequences
some clip draws, so a cycle among unreferenced sequences was invisible — acceptable while
the registry could only be written whole, and wrong now that a sequence can be filled
before anything draws it: `A` could be given a clip naming `A` and the cycle would surface
later, on an unrelated edit or on save. `validate_sequence_registry` now walks each held
sequence from itself as well.

## Alternatives rejected

- **A second family of verbs for the inside of a sequence** — a second copy of 24 verbs'
  validation that would drift from the first.
- **Thread a "which timeline" parameter through the handlers** — 42 `self.project.timeline()`
  sites and 156 `self.project` sites in one file; the change would touch every handler and
  every helper to express one wrapper.
- **Copy the sequence into a temporary `ProjectDocument`** — the handlers also read project
  media (a clip must reference an item that exists) and write registries; a detached copy
  would have to carry all of that and would then need reconciling back.
- **Edit the sequence from the UI by writing the file** — bypasses the validated command
  path, the revision and the recovery journal.
- **Make the inner command a full `CommandEnvelope`** (project id, instance id, expected
  revision) — the outer envelope already proved all three, and repeating them lets the
  inner call contradict the outer one.

## Consequences

Adding a timeline verb makes it usable inside a sequence by adding one name to
`SEQUENCE_EDIT_COMMANDS`; no handler is duplicated.

The list is public (`or_core::SEQUENCE_EDIT_COMMANDS`) and is printed wherever a caller
has to guess it: `or timeline in-sequence --help` lists every id, and both of that verb's
refusals name the id that was passed and point at that help — `unknown command:
timeline.nonsense; run `or timeline in-sequence --help` for the 26 commands a sequence may
run`. The JSON refusal carries the same list as `details.allowed_commands`. It is read
from the constant rather than restated, and a lane in `crates/or_cli/tests/commands.rs`
asserts every id is one `or_core::command_catalog()` holds.

**A correction, 2026-12-05**: the list carried `timeline.sequence.settings` from the day
it was written, and that id is a QUERY (`QUERIES`), not a command — so the door looked it
up in `COMMANDS` and answered `unknown command`: an entry in an allow-list that could
never run, which reads to a caller as "this verb exists and I am not allowed to use it".
The catalog lane above is what found it. Reading a held sequence's own rate, canvas and
shutter is `project.sequence.timeline`, which is a read and needs no door. The swap is visible in exactly one
place (`swap_timeline_for_command`), so a future command that forgets to restore it fails
one obvious assertion rather than corrupting a project quietly. Undo granularity is per
scoped command, which is what a person expects from one edit, and coarser than the root
timeline's per-operation undo — a deliberate difference, because the inner operations do
not have document-level indices to restore.
