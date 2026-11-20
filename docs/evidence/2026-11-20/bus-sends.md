# A send is a share, not a switch

The handoff's row 3 named the gap precisely: named buses ship, the mixer runs a
room once on the sum, each bus is metered after its own fader — and **there is no
send amount**. A track was in a group or out of it. "A little of this voice into
the room, keeping the voice" had no spelling anywhere: not in the file, not in
the CLI, not in the mixer, not in the GUI.

That is the difference between a routing switch and a mixer. A switch answers
"where does this go"; a send answers "how much of it goes where", which is how
every room, delay and doubler in use has ever been fed.

## The model

`TrackState.bus` already said where a track goes. The share is one more field on
the same strip:

```rust
#[serde(default, skip_serializing_if = "is_zero_u16")]
send_basis_points: u16,
```

- **Zero is absent from the file**, so every project written before sends existed
  opens unchanged and a save does not grow a field nobody set.
- `send_basis_points()` **answers the effective share** rather than the stored
  number: a track naming a bus and storing zero reads as `10_000`, because a
  group hearing nothing is never what routing a track into it meant. That default
  is what makes the field additive instead of a behaviour change.
- The invariant is enforced in `is_valid`: a send with no bus is refused (a share
  of a signal that goes nowhere), and a share above `10_000` is refused (a share
  larger than the whole). A track on the master answers `0` from the accessor
  while storing `0`, so a reader cannot tell the two cases apart — which is
  correct, because a track on the master has no share to have.

## Why the mixer cannot just scale the bus

The obvious implementation — mix the clip into the bus buffer, then subtract the
part that should have stayed dry — is wrong, and wrong silently. **The clip chain
is not linear.** A gate, a compressor and a limiter all depend on the level they
are fed, and the reverb and echo stages are sends inside the chain. Taking a
share of the OUTPUT and calling the rest "dry" describes a different signal path
than the one that ran.

So `BusMixer::mix_into` mixes the clip ONCE, into a buffer it chooses, and then
folds the result twice:

```rust
let wet = f32::from(send) / 10_000.0;
let dry = 1.0 - wet;
for (destination, sample) in output.iter_mut().zip(scratch.iter()) {
    *destination += sample * dry;
}
for (destination, sample) in buffer.iter_mut().zip(scratch.iter()) {
    *destination += sample * wet;
}
```

The scratch buffer is **one field on the mixer**, reused across clips and blocks:
a five-hundred-clip project must not allocate five hundred of them. A track at a
full send takes the old path unchanged — straight into the bus buffer — so the
common case pays no copy, and a partial send is the only case that pays for one.

`finish_block` is untouched. The bus still runs its stages once on the sum of
what it was SENT, which is now a weighted sum rather than every track in full.

## Surfaces

- CLI: `or timeline set-track-state … --bus BUS_ID --send BASIS_POINTS`. The
  default is deliberate rather than zero: a track joining a group in this same
  call is fully in it, and a track already in that group keeps the share it has,
  so moving a fader cannot silently restore a send to full or empty.
- Bridge: `ProjectTimelineTrackStateView.send_basis_points` and `update_send`,
  the same flag rule as `update_bus` — a share left out of a write means "keep
  the share this track has".
- Mixer dialog: a `Send N%` slider (`timeline-track-mix-send`,
  `timeline-track-mix-send-label`) shown only while a group is chosen, because a
  share only exists inside one.

## Lanes and what they cost

- `crates/or_app_bridge/src/preview.rs::a_partial_send_keeps_the_dry_signal_under_the_room`
  — a 50 ms burst through a 900 ms room, measured twice: the block's BODY and its
  TAIL. A half send must put **half the tail's amplitude** in the mix and leave
  the body where it was. Proven red by forcing `wet = 1.0`:
  `a half send must put half the room in the mix, got 1 (0.0069236615746386615 against 0.0069236615746386615)`.
- `crates/or_cli/tests/commands.rs::a_send_is_a_share_of_the_tracks_signal_and_defaults_to_all_of_it`
  — joins a group with no `--send` and reads back `10_000`; writes `2500`, moves
  the fader, and reads back `2500`; goes back to the master and finds the key
  ABSENT.
- `apps/or_app/test/track_bus_picker_test.dart::a share of the track can go to the group`
  — drags the slider and compares the LABEL to what Apply wrote, then requires
  `update_send`.

**Three attempts were needed to make the mixer lane mean anything**, and each
failure was a measurement mistake rather than a code defect:

1. The first version compared total energy. A room with a 30 % mix returns most
   of what it is given, so the ratio was 1.0 within noise and the lane read
   `got 1 (54.77 against 54.77)`. A send's effect is in the TAIL.
2. The second filled the whole block with the burst, so "the tail" was another
   name for "the signal" — the lane compared the room against itself.
3. The third compared tail ENERGY, which is the square of the amplitude, so a
   half send read `0.5` and the band expected a quarter. Half the amplitude into
   a linear room is half the tail's amplitude; the band now says so.

The widget lane was vacuous TWICE: its fixture started at a zero share, so
dragging left could only reach zero, and "less than full" was satisfied by a
slider that wrote nothing. It now starts at `10_000` and compares the label to
the write.

## What this is not

- **No pre-fader send.** The share is taken AFTER the clip chain and the track
  fader, which is the post-fader send. A pre-fader send (a reverb that ignores the
  channel fader) needs a second tap point and is not built.
- **No send LEVEL in dB.** The share is linear basis points, so `10000` is
  unity; there is no gain on the send itself, only the share and the bus fader.
- **No second destination.** A track has one bus. Two sends from one track needs a
  list and a redesign of the buffer-per-bus accounting, and nothing has asked.
- **No bus-to-bus routing, no sidechain.** Named in the matrix, still absent.
