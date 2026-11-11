# Specification — Templates: project formats, edit styles, creative directions

Status: READY
Last reviewed: 2026-11-12

Scope: the three template kinds, how each is applied, and the review that stands
between a style and the timeline. It does not govern the plan document an agent
writes ([assistant-plans spec](../assistant-plans/spec.md)) or the Library shell
([workspace-ui spec](../workspace-ui/spec.md)).

Owning documents: [templates.md](../../../features/templates.md).
Implementation: `apps/or_app/lib/library/{project_templates,edit_styles,creative_directions}.dart`,
`apps/or_app/lib/screens/edit_style_plan_dialog.dart`, the Library screen.

## Purpose

Three different questions — what shape is the video, how is it paced, how should it
feel — must not collapse into one "template" that only makes starter projects. A
person with footage needs a cutting rule; a person with a script needs a brief.

## User-visible behaviour

- `Library → Templates` renders project formats, edit styles and creative
  directions in that order, plus **My directions** once a copy is kept.
- A project format writes a canvas, a frame rate and starter titles; the card says
  no media is added and nothing is pre-cut.
- A style card states that it cuts media already there and that the plan is
  reviewed before anything is written.
- The editor can reach the style picker from the palette; the plan is always shown
  for review before it is applied.

## Requirements

- **R1** The three kinds stay distinct: a project format decides a canvas and a
  rate, an edit style decides pacing, a creative direction decides how a video
  feels and is built.
- **R2** The Library shows them in the fixed order formats → styles → directions,
  with user-kept directions last.
- **R3** Applying a project format creates a project with the template's canvas and
  frame rate, places its starter text overlays as ordinary text clips through the
  ordinary command, adds no media, and never asks for a rate it already supplies.
- **R4** Applying an edit style requires an open project with audio or video
  media; without one every card states "Open a project first" and explains why.
- **R5** A style produces a plan that is shown for review — every shot with its own
  reason, the plan summary, what the style had to compromise on, and the title clip
  it will add — and only **Build the cut** applies it.
- **R6** A style never cuts more shots than it wants, never leaves a gap or an
  overlap between shots, and skips a clip too short to be seen; it reports what it
  skipped instead of silently producing fewer shots.
- **R7** A style's ordering rule is part of its contract: documentary opens on the
  longest material, a fast style on the shortest usable material, a vlog keeps the
  import order.
- **R8** A creative direction answers all seven brief questions and reads in the
  order a video is decided; a kept copy round trips through JSON and is marked as
  the person's own.
- **R9** A direction or style reaches an assistant only as text in a brief; OR
  calls no provider, so choosing one produces nothing until an assistant runs.
- **R10** The editor entry point and the Library cards run the same apply path; a
  second implementation is a defect.
- **R11** The title clip a style adds carries the project name when there is one.
- **R12** Nothing in this path writes project state without a review step.

## Data model and invariants

- `ProjectTemplate` holds canvas, frame rate and starter overlay text.
- An edit style holds its pacing rules (shot length, hook length, shot cap,
  ordering, captions/title, sound placement) and produces a plan, not a project.
- A creative direction holds the seven brief answers; a kept copy is stored as the
  person's own with its identity preserved.
- Template and style ids are unique; a starter overlay resolves to an existing text
  preset.

## Component responsibilities and contracts

- `apps/or_app/lib/library/` owns catalogue data and the plan arithmetic; it holds
  no project state.
- The dialog owns the review surface; the shell applies the plan through ordinary
  timeline commands.
- `or_core` validates every command the plan produces.

## Errors, cancellation and recovery

- Cancelling the review writes nothing.
- A style applied to a project with no usable media explains what to import.
- A template whose overlay names an unknown text preset fails the catalogue test
  rather than rendering an empty title.

## Performance and resources

- Plan generation is client-side arithmetic over the project's media list; it must
  not decode media or call a provider.
- A style's shot cap bounds the plan, so review cost is bounded.

## Cross-platform behaviour

- Catalogue data, plan arithmetic and dialogs are shared Dart with no platform
  branch.
- The style journey is driven through the UI harness on macOS
  (`scripts/ui_scenarios/templates-edit-style.json`); Linux and Windows runs are
  recorded when exercised and are currently **UNVERIFIED**.

## Acceptance criteria

- **AC1** Every template has a unique id and a usable canvas.
- **AC2** Every starter overlay resolves to a text preset.
- **AC3** A documentary style opens on its longest material, a fast style on the
  shortest usable material, and a vlog keeps the import order.
- **AC4** Shots follow each other with no gap or overlap.
- **AC5** A style cuts no more shots than it wants and says so when it stops early.
- **AC6** A clip too short to see is skipped instead of cut.
- **AC7** Applying a style with nothing usable imported explains what to do.
- **AC8** The title clip carries the project name when there is one.
- **AC9** Every creative direction answers all seven brief questions, and a saved
  copy round trips through JSON as the person's own.
- **AC10** The palette → picker → plan → cancel journey stays reachable in the
  running app.

## Test mapping

| Criterion | Check | Kind |
|---|---|---|
| AC1, AC2 | `apps/or_app/test/library_catalog_test.dart::every template has a unique id and a usable canvas`, `::every starter overlay resolves to a text preset` | unit |
| AC3–AC7 | `apps/or_app/test/edit_styles_test.dart::{a documentary opens on its longest material, a fast style opens on its shortest usable material, a vlog keeps the order the person imported, shots follow each other without a gap or an overlap, a style cuts no more shots than it wants and says so, a clip too short to see is skipped instead of cut, importing nothing usable explains what to do}` | unit |
| AC8 | `apps/or_app/test/edit_styles_test.dart::the title clip carries the project name when there is one` | unit |
| AC9 | `apps/or_app/test/edit_styles_test.dart::{every direction answers all seven brief questions, a brief reads in the order a video is decided, a saved copy round-trips through JSON and is marked mine}`; `apps/or_app/test/creative_direction_plan_test.dart` | unit |
| AC10 | `scripts/ui_scenarios/templates-edit-style.json`; `apps/or_app/test/edit_style_picker_test.dart`, `edit_style_dialog_test.dart` | journey + widget |

Recorded test gaps: no automated check that the Library card path and the palette
path produce an identical plan for the same project; no Linux or Windows style
journey recorded.

## Non-goals and rejected alternatives

- Templates do not bundle media, and no template writes a project without review.
- OR does not call a provider to fill a creative direction.
- Rejected: one "template" kind covering canvas, pacing and feeling (it made the
  Library useless to anyone who already had footage); a style that applies
  directly without a plan review; a style that pads a short cut to reach its shot
  count.

## Open decisions

- **Two-path equality.** The Library card and the palette both reach the same
  apply function, but no test asserts they produce an identical plan for the same
  project. A shared-plan test would answer it.
- **Style catalogue growth.** Whether the shipped style set is a fixed product
  list or an extensible catalogue is undecided; today it is a compiled Dart list.
- **Cross-platform journeys.** Only macOS runs are recorded; Linux and Windows are
  UNVERIFIED.
