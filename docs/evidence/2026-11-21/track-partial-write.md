# Naming one field of a track reset the others

Part 22 asks for a real AI-production workflow — build a scene, grade a shot, put
two voices in one room, enhance a voice, caption, audit, export, save and reopen.
Running it with the shipped verbs found a data-loss defect in the mixer.

## What happened

```
$ or timeline set-track-state --track T --gain -6000 --pan -2500
$ or timeline set-track-state --track T --bus <BUS>
$ or timeline tracks --track T
  gain_millidecibels: null    ← was -6000
  pan_basis_points:  null     ← was -2500
```

`--bus` is documented as defaulting to what the track already feeds "so adding a
grade does not silently un-group the track", and `--send` follows the same rule.
Every OTHER field was rebuilt from a fresh value:

```rust
TrackState::new(
    required_bool(&options, "--locked", json)?,   // had to be passed
    required_bool(&options, "--visible", json)?,  // had to be passed
    ...
)
.with_mix(
    optional_i32(&options, "--gain", json)?.unwrap_or(0),   // ← 0, not the track's
    optional_i16(&options, "--pan", json)?.unwrap_or(0),    // ← 0, not the track's
)
```

So routing a track into a group — the ordinary way to share one room between two
voices — reset its fader to unity and its pan to centre. The value somebody set was
discarded by a command that never mentioned it.

## Why it survived a green suite

The bus lanes (`a_bus_groups_tracks_and_refuses_to_vanish_while_one_still_feeds_it`,
`a_text_track_cannot_feed_an_audio_bus`) create a track, name a bus, and read the
bus back. Nothing in them ever sets a fader first, so there is no value for the bug
to destroy — the same vacuity as the rest of this mission's bad lanes: **the fixture
never held the thing the code was about to lose.**

## The fix

Every switch defaults to what the track already has, and `--locked`/`--visible`/
`--muted`/`--solo` became optional (`optional_bool`), because requiring a caller to
repeat four values in order to change one is itself the reason to pass a wrong
value. A command that names one field now changes exactly that field.

Lane `naming_one_field_of_a_track_leaves_the_others_where_they_were` sets a gain, a
pan and a hidden-ness in three separate calls, then writes `--bus` alone and asserts
all three survived and the bus is the only thing that changed. **Proven red** by
restoring the `unwrap_or(0)` defaults: `a bus write must not move the fader`,
`left: Null right: -6000`.

## Measured after the fix, on the real project

```
after bus-only write: -6000 -2500 bus c7accf41
```

## What this is not

- The ENGINE command (`timeline.track.set_state`) still takes a whole `TrackState`,
  which is the right contract for a program that has one: it is the CLI that was
  fabricating the missing parts. A bridge caller sets `update_*` flags and already
  had this rule.
- No audit of the other verbs for the same shape was made in this slice. The
  pattern to look for is `optional_x(...).unwrap_or(<a fresh value>)` next to a
  field the caller did not name.
