# A sequence you can make from the window

Date: 2026-11-29
Matrix row: 37, nested/compound sequences

## What was wrong

The engine could create a sequence, and the app could place a compound clip that draws
one. What the app could not do is MAKE one. Every sequence in a real project therefore
had to be created from the terminal first, and a person who opened the timeline menu and
chose **Add sequence clip…** in a fresh project was told: "This project has no sequences
yet. Create one before placing a sequence clip." That sentence is an instruction about
the code, not about their edit.

## What shipped

- `ProjectHostHandle::create_timeline_sequence(name, rate_num, rate_den, width, height)` and
  `::remove_timeline_sequence(sequence_id)` in `crates/or_app_bridge/src/api/timeline.rs`,
  each dispatching the command the core already had.
- `ProjectGateway::createTimelineSequence` / `::removeTimelineSequence` on the Dart side,
  plus the two implementations the fake gateways needed.
- `apps/or_app/lib/screens/sequence_name_dialog.dart`: a name dialog whose Create control is
  DISABLED until the name has something in it, and whose answer is the TRIMMED name.
- The picker's empty state now offers to make one; a project that could not be read is
  said to be unknown, which is a different answer from "it has no sequences".

## Why the canvas is the caller's

The first draft defaulted the canvas inside the bridge, and it was wrong for a reason that
is easy to miss: the CLI already states a default (1920x1080 at 24 fps), so a second
default in the bridge would have been one more place for the two to disagree — and the
canvas is what a nested sequence is COMPOSED at, so a disagreement changes the picture.
The two bridge verbs now take both sides, and the one place that picks a default is the
caller.

The lane that caught this was written to assert the canvas the sequence was made with, and
sabotaging the verb to use a fixed 1920x1080 made the REFUSAL lane fail instead — a canvas
of zero width was accepted. Both halves came from the same mutant, which is why the lane
asserts the shape rather than only the success.

## What the lanes prove

| Claim | Lane |
|---|---|
| a sequence the window makes is one the project lists, with the canvas it was made with | `crates/or_app_bridge/src/api/timeline.rs::a_sequence_the_window_makes_is_one_the_project_lists` |
| a name, rate or canvas the engine cannot show is refused and nothing is stored | `...::a_sequence_refuses_a_name_the_engine_cannot_show` |
| a sequence nothing draws is removed | `...::a_sequence_nothing_draws_can_be_removed_and_one_that_is_drawn_cannot` |
| a padded name is trimmed before it is answered | `apps/or_app/test/sequence_name_dialog_test.dart` |
| Create is disabled until the name has something in it | same file |
| Cancel answers nothing at all | same file |

## What this does NOT claim

- There is still no DRILL-IN editor: the sequence's inner timeline is edited through
  `timeline.sequences.command` / `or timeline in-sequence`, which the window does not
  surface yet. The picker places a sequence clip; it does not open the sequence.
- The creation dialog does not offer a frame rate or a canvas. 24 fps at 1920x1080 is what
  it asks for, and an inner timeline at another rate or shape needs the CLI.
- Renaming a sequence has no verb yet on any surface.
