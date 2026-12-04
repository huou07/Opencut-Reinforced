# A group you can mute

Date: 2026-11-27
Host: Debian, i5-13500T, Linux 6.x

## The gap

`docs/reference/capability-matrix.md` row 4 listed the audio graph's remaining
work and named `solo/mute on a bus row` among it. The reason it matters is not
symmetry with a track's mute: a group exists so that several tracks can be
handled as one, and a group nobody can silence is a group a person still has to
open.

## What shipped

- `or_core::AudioBus` carries `muted` and `solo`, both `#[serde(default,
  skip_serializing_if = "is_false")]`, so an older build opens the file and a
  project that never muted a group writes nothing extra. `is_audible()` answers
  false for a muted group; `summary()` names both flags after the fader.
- `BusMixer::finish_block` answers both questions in one place. A muted group's
  feed is DROPPED, not processed and then zeroed, and a group that is not soloed
  is dropped while any group is. `muted` wins.
- `or timeline set-bus --muted/--solo` keeps every field it does not name, and
  `or timeline buses` reports both flags.
- The bridge carries `muted`, `solo`, `gain_millidecibels` and
  `pan_basis_points` as FLAGS on the view, not as a word inside the sentence,
  because a surface that parsed "muted" back out of `summary` would be inventing
  a second definition of the state it is drawing. `set_timeline_bus_state` writes
  both together.
- The track mixer draws two chips beside the group it acts on.

## The measurement that makes it a fact

The lane drives the SHIPPED `BusMixer`, not the state type:

`crates/or_app_bridge/src/preview.rs::a_muted_bus_contributes_nothing_and_unmuting_restores_it`

It mixes a 50 ms burst through a group holding a 900 ms room and measures the
tail — the last tenth of a half-second block, which is the room's own decay after
the burst ended and therefore the group's contribution and nothing else:

```
unmuted    tail = 0.00003067973855834146
muted      tail = 0.0
unmuted    tail = 0.00003067973855834146   (within 1e-9)
soloed     tail = 0.00003067973855834146   (one group soloed is still heard)
```

**Proven red** by replacing the branch with `if false`:

```
a muted bus must contribute nothing, measured 0.00003067973855834146 against
0.00003067973855834146
```

A field the mixer never reads is a setting no person has, which is why the lane
is not on `AudioBus::muted()`.

## The four places, and what each one would have missed

| Surface | Lane | What it pins |
|---|---|---|
| state | `crates/or_core/src/timeline.rs::{a_muted_bus_is_silent_even_when_it_holds_a_room, a_bus_mute_and_solo_are_written_only_when_they_are_set}` | a muted group keeps its room and unmuting restores equality; the keys are written only when set |
| mixer | the lane above | the FLAG reaches the mix, and the room's own tail is the measurement |
| bridge | `crates/or_app_bridge/src/api/timeline.rs::editing_a_room_leaves_the_mute_and_solo_alone` | a room edit rebuilds the group from named accessors, so a forgotten field reverts to `AudioBus::new`'s default with nothing in the type system noticing |
| verb | `crates/or_cli/tests/commands.rs::a_bus_can_be_muted_and_soloed_without_losing_its_room` | a mute keeps `-600` and the 900 ms room; solo does not clear the mute; re-setting the same value is not an edit; an unknown bus is refused |
| panel | `apps/or_app/test/track_bus_picker_test.dart::{muting a group sends both flags, and only mute changed, a group with no mute control where a track has no group}` | the chips send BOTH flags, and a track in no group is offered no switch |

## End to end through the delivered binary

`or timeline add-bus --name Drums --gain -600` then `set-bus --muted true` then
`set-bus --solo true`, read back through `or timeline buses`:

```
changed: True revision: 7
muted: True solo: True gain: -600
```

The fader survived both writes, and `solo` did not clear `mute`.

## A lane defect this increment found

`crates/or_runtime/src/lib.rs::tests::explicit_budgets_are_independent_of_the_machine`
failed in a full workspace run with

```
assertion `left == right` failed: a lane's own budget must not charge the machine
  left: 268435456
 right: 0
```

and passed every time on its own. `RuntimeBudgets::machine()` is ONE set of
process-global counters, and `the_machine_budgets_are_one_allowance_not_many`
holds a lease while this lane asserts the machine is empty — so the two lanes were
never independent, and which one won was the harness's scheduling. Both now take a
`MACHINE_BUDGET_LOCK`, recovered from poisoning so a failed lane does not fail
every later one. After the fix the full workspace ran twice: **1991 passed / 0
failed / 41 ignored** both times.

## A defect this increment shipped and then found

The first version of the two chips read `selected` from the list the dialog opened
with — the same list the busy group chips read. Pressing Mute sent the right flags
and left the chip unlit, and a second press sent `muted: true` a second time, so a
group could be muted from the panel and not unmuted from it.

That is the defect class this project keeps paying for: a control that looks like
it works. The panel now keeps its own copy of the group's two flags and folds each
write back into it, so the chip moves with the finger.

`apps/or_app/test/track_bus_picker_test.dart::the mute switch is lit between
presses` taps twice and reads the widget between the taps. **Proven red** by
removing the fold-back:

```
the mute switch is lit between presses
Expected: true
  Actual: <false>
```

The first version of the lane asserted only the SENT pair, which the broken build
also satisfied — a lane that reads what a control sends cannot see what it draws.

## What this does NOT establish

- A mute is a cut, not a fade. Nothing here measures a click at the transition.
- The audition rule is per-project, not per-session: two windows on one project
  see the same solo, because the flags are stored.
- The mixer measurement is one programme at one speed. Playback at a speed other
  than 1× runs the stretcher BEFORE the bus stage, so a muted group is silent
  there too, but no lane measures that combination.
- Nothing here says a muted group's stages stop running in the EXPORT: the export
  mixes through the same `BusMixer`, so the same branch applies, and the lane
  drives that type rather than the export path end to end.
