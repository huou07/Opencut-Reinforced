# The direction nothing checked

**Date:** 2026-12-02
**Gap:** two lanes asked whether a verb is documented and whether its sentence is templated.
Neither asked whether the table those two are built from matches the arms that actually RUN.

## What it found

Nothing today — and that is the point of writing it down. Seventeen noun tables, all agreeing with
their dispatch arms:

    run_project / run_media / run_motion / run_lut / run_composition / run_assets /
    run_effects / run_captions / run_timeline / run_export / run_recovery / run_workspace /
    run_session / run_assets_user / run_effects_presets / run_transition_presets /
    run_motion_asset

`history` is the seventeenth noun and dispatches from a `matches!` guard rather than a `match`, so
the reader handles both shapes. That is not a corner case to paper over: it is the shape a lane
building its expectations from `match action` alone would have skipped **silently**.

## Three reader mistakes, all found by running it

1. **Unbounded function slice.** The first version searched from the noun's `fn` to the end of the
   FILE, so it found `run_history`'s `matches!` guard inside `run_project` and reported that
   `project` dispatched `undo` and `redo`. Fix: bound the slice at the function's own closing brace.
2. **An option read as an action.** `run_composition`'s `write|watch` arm tests the ARGUMENTS
   (`--on`/`--off`) rather than the action word, and the reader took those as verbs — reporting a
   noun that dispatches flags. Fix: a long option is not an action.
3. **A helper duplicated.** The new code declared `action_constant` a second time, which the
   compiler caught immediately — while the two semantic mistakes above needed runs to appear.

The pattern is worth recording: the two bugs that the compiler could not see both produced a
WRONG LIST rather than a crash, and the only reason they surfaced is that the lane prints what it
read.

## Proven red both ways

- A verb in the table with no arm: `captions`'s table grew `ghost` →
  `run_captions and captions's table disagree: dispatched but not in the table [], in the table but
  not dispatched ["ghost"]`.
- A verb in an arm with no table entry is the same assertion from the other side, and the message
  names which side is which.

## What this does NOT claim

- The reader knows two shapes: `match action` and `matches!(action, …)`. A noun that dispatches
  through a lookup table, a generic helper or a macro would report "dispatches nothing this lane
  can read" — loudly, which is the behaviour I want, but it is a failure of the reader rather than
  of the code, and the message says so.
- It checks the TABLE against the arms. It does not check that the help block says the same words:
  `every_dispatchable_verb_is_documented` owns that half, and the two together are what make the
  table, the arms, the sentence and the help one surface.
