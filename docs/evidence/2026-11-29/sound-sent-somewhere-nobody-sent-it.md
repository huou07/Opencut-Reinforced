# Sound sent somewhere nobody sent it

Date: 2026-11-29

## The defect

`push_sequence_audio` flattens a sequence's sound into the timeline that draws it, so ONE mixer
serves both levels. Each flattened clip took its routing from the compound clip's own track:

```rust
bus: routing.0,
bus_send_basis_points: routing.1,
bus_send_is_pre_fader: routing.2,
```

A **bus is where a track's signal goes**. The track that decided that is the track *inside* the
sequence — the one a person set. The outer track's bus is where the compound clip's own
contribution would go, and a compound clip has no sound of its own: everything it carries was
sent by an inner track.

So a sequence whose audio track fed a bus had that routing replaced by the compound clip's, and
the audio arrived somewhere nobody had sent it — silently, because a send is not visible on the
timeline and the sound still plays.

The gains and pans had already been made to ADD for exactly this reason (an inner track at −6 dB
under a compound on a track at −6 dB is −12 dB). Routing was the one part of a mixer channel
that was being REPLACED rather than composed, and nothing said so.

## The fix

The inner track's routing wins; the outer clip's send amount applies only when the inner track
states no bus of its own — because in that case the inner track is going to the master and the
outer send is the only intent anybody expressed.

```rust
bus: inner.bus.or(routing.0),
bus_send_basis_points: if inner.bus.is_some() {
    inner.bus_send_basis_points
} else {
    routing.1
},
bus_send_is_pre_fader: inner.bus.is_some() && inner.bus_send_is_pre_fader,
```

## The lane

An inner audio track sends 40 % pre-fader to a bus; the compound clip sits on an outer track that
feeds a DIFFERENT bus at 90 % post-fader. The flattened clip must keep the inner bus, the inner
amount and the inner tap point.

**Proven red** by restoring the outer routing: `left: Some(BusId(65136f68…))` against
`right: Some(BusId(faeb7512…))` — two different buses, which is exactly the defect.

One build mistake worth recording: the lane was first inserted into
`shutter_integration_tests`, which does not own the `programme`/`clip` helpers, and the compiler
said so plainly (`cannot find function programme in this scope`). It moved to
`sequence_audio_tests`, the module that owns them, rather than the helpers being duplicated.

## What this does NOT claim

- **Not that a compound clip can have its own send.** It has no signal of its own to send; the
  outer send is a default that applies only when nothing inside states otherwise.
- **Not that the mixer's bus summing was checked here.** This is about which bus a contribution
  names, not about how a bus mixes what it receives.
