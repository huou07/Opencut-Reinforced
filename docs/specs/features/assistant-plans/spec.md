# Specification — Assistant edit plans

Status: READY
Last reviewed: 2026-11-12

Scope: the `or.edit-plan/1` document an agent writes, the validation applied
before any of it is shown, the review surface, and the exact edits applying it
produces. It does not govern the assistant transport
([assistant spec](../assistant/spec.md)) or the edit styles and creative
directions that may supply a brief ([templates spec](../templates/spec.md)).

Owning documents: [assistant-plans.md](../../../features/assistant-plans.md).
Implementation: `apps/or_app/lib/library/agent_edit_plan.dart` (parser and
brief), the plan import and review dialogs, and the ordinary timeline commands
used to write the result.

## Purpose

Let an agent propose a cut in a form OR can check, and let a person approve every
shot before it reaches the timeline. OR never calls a model for this workflow and
never pretends a rule-based planner is one.

## User-visible behaviour

- A plan arrives as text the person pastes, or as a file an agent wrote; OR
  either accepts it whole or refuses it with the shot number and the reason.
- The review dialog shows the summary (`N shots · T s`), the optional title, each
  shot's file name, length, source start and its `why`, plus the plan's notes.
- Apply is the only action that writes; Cancel writes nothing.
- After applying, the shot clips are ordinary clips: they can be trimmed, moved,
  split, deleted, saved and exported.

## Requirements

- **R1** The document is exactly the `or.edit-plan/1` schema:
  `{schema, frameRate, title, notes, shots[{mediaId, name, sourceStartFrame,
  frameCount, why}]}`. A different schema string is refused.
- **R2** The plan is one JSON object. A list, a bare value or invalid JSON is
  refused with an actionable sentence.
- **R3** `frameRate` is an integer 1–240 and is the plan's own time base; it need
  not equal the project's sequence rate.
- **R4** `shots` is non-empty and holds at most 500 entries.
- **R5** Each shot names a `mediaId` or a `name`; a shot with neither, or with a
  non-text value in either field, is refused naming the shot number.
- **R6** `frameCount` is a positive integer no longer than ten minutes at the
  plan's rate (`frameRate * 600`); `sourceStartFrame` is a non-negative integer
  defaulting to 0; `why` is optional text.
- **R7** `title` is text of at most 200 characters; `notes` holds at most 20 short
  strings. Unknown extra keys are ignored so a newer agent can add commentary
  without breaking an older OR.
- **R8** A `mediaId` that does not exist in the open project, or a `name` that
  matches more than one item, is refused naming the shot; OR never guesses.
- **R9** Shot frames are scaled from the plan rate to the project's sequence rate,
  so a 24 fps plan applied to a 30 fps project keeps its intended durations.
- **R10** Applying writes each shot as an ordinary video clip on the first
  unlocked video track — creating a video track when the project has none — after
  the existing content, and the optional title as a three-second text clip on a
  text track.
- **R11** Every insert is its own command and its own history entry, so Undo
  removes the cut one clip at a time.
- **R12** Applying re-reads the project revision before each command and sends it
  against the revision the previous command returned. A stale revision ends the
  plan as rejected, never as a silently partial cut.
- **R13** OR calls no provider in this workflow; a creative direction or an edit
  style reaches the agent only as text in a brief.
- **R14** The import surface can produce a brief containing the schema, the rules
  and the project's media ids, names and durations, and states so when the project
  has no media.
- **R15** A plan can be written by hand or copied from elsewhere: nothing in the
  review or apply path requires a configured harness or a cloud provider.

## Data model and invariants

- A parsed plan is immutable for the duration of the review: editing the text
  means parsing again.
- The applied cut is ordered by the plan's shot order; no shot is dropped or
  reordered to make another fit.
- The title clip never overlaps the first shot; it is placed on its own text
  track.
- A plan never carries project ids, revisions or history: those exist only after
  applying.

## Component responsibilities and contracts

- `agent_edit_plan.dart` owns parsing, validation and brief generation, and knows
  nothing about the timeline.
- The review dialog owns presentation and the Apply/Cancel decision.
- The writer owns sequencing: it resolves media, keeps the running revision and
  issues ordinary clip commands.
- `or_core` owns every timeline rule (see
  [editing spec](../editing/spec.md)); the plan path may not bypass validation.

## Errors, cancellation and recovery

- A refused plan changes nothing and leaves no history.
- A failure part-way through applying stops and reports what was written; the
  written clips stay as ordinary, undoable edits rather than being rolled back by
  a hidden transaction, because a second hidden history would contradict R11.
- Cancelling the review writes nothing.
- A plan whose media is offline is refused before any clip is written, naming the
  shot.

## Performance and resources

- Parsing is bounded by the 500-shot and ten-minute-per-shot caps, so a hostile
  plan cannot make the dialog allocate without limit.
- Applying issues one command per shot; a 500-shot plan is therefore 500 commands
  and their history entries, which is the deliberate cost of per-clip undo.

## Cross-platform behaviour

- The parser and writer are shared Dart and Rust code with no platform branch.
- The review journey is proven on macOS through the debug UI harness; Linux and
  Windows journeys are recorded when those hosts are exercised and are currently
  **UNVERIFIED**.

## Acceptance criteria

- **AC1** A valid plan parses, totals its shots and yields the expected summary.
- **AC2** Invalid JSON, a wrong schema, a bad frame rate, an empty shot list and a
  shot without a media id or name are each refused with an actionable sentence.
- **AC3** A shot longer than ten minutes at the plan rate is refused naming the
  shot.
- **AC4** A negative `sourceStartFrame` and malformed `notes` are refused.
- **AC5** The generated brief names the schema, the plan rate and every media id,
  and says so when the project has no media.
- **AC6** Applying writes the shots in order on the first unlocked video track and
  the title as a three-second text clip.
- **AC7** Each applied clip is one undo step, and undo removes them one at a time.
- **AC8** A revision changed under the writer rejects the plan instead of writing
  a partial cut.
- **AC9** A plan using an unknown media id writes nothing.

## Test mapping

| Criterion | Check | Kind |
|---|---|---|
| AC1 | `apps/or_app/test/agent_edit_plan_test.dart::parses a valid plan and totals its shots`, `::an empty title becomes no title` | unit |
| AC2 | `apps/or_app/test/agent_edit_plan_test.dart::{rejects invalid JSON with an actionable sentence, rejects a different schema, rejects a frame rate outside 1..240, rejects an empty shot list, rejects a shot without a media id or with a zero length}` | unit |
| AC3 | `agent_edit_plan_test.dart` long-shot case | unit |
| AC4 | `apps/or_app/test/agent_edit_plan_test.dart::rejects a negative source start and malformed notes` | unit |
| AC5 | `apps/or_app/test/agent_edit_plan_test.dart::{the brief names the schema, the rate and every media id, the brief says so when the project has no media}` | unit |
| AC6, AC7, AC8, AC9 | `apps/or_app/test/agent_plan_dialog_test.dart`; `crates/or_core/src/application/tests/clips.rs` for the underlying insert rules | widget + unit |

Recorded test gaps: no automated test applies a plan against a live project and
asserts the revision sequence; the 500-shot and stale-revision paths are covered
by parser and unit tests only, not by a journey.

## Non-goals and rejected alternatives

- The plan is a first cut: no transitions, effects, music or captions.
- OR does not call a provider and does not plan from rules; the agent decides and
  OR validates.
- Rejected: applying a plan inside one hidden transaction (it would make undo an
  all-or-nothing operation over hundreds of clips and contradict per-clip undo);
  auto-resolving an ambiguous media name (it would silently choose the wrong
  footage); accepting a schema-less or versionless plan.

## Open decisions

- **Write-path test depth.** The parser and the review dialog are unit tested, but
  no automated test drives the apply path against a live session and asserts the
  revision sequence per command. A bridge-level test that applies a two-shot plan
  and inspects the resulting history would answer it.
- **Large-plan cost.** The 500-shot bound is enforced, but no measurement records
  apply time at that bound. A recorded run would set the expectation.
- **Recorded journeys.** The stale-revision path has no journey; whether it needs
  one or is adequately covered by the unit test is undecided.
