# A send taken before the fader

Last reviewed: 2026-11-25
Revision audited: `51281fc5`

The capability matrix row `Buses and routing` named five gaps, and the first of
them was the one every mixer has and OR did not: **a pre-fader send**. A track
could join a group and send a share of itself, but the share was always taken
after the track's own fader, so the fader decided how much reached the room.

That is the wrong answer for the case a send exists for. A voice that must stay
audible in a room while the front-of-house fader rides cannot be built out of a
post-fader send: pulling the fader down pulls the room down with it. The two taps
are not a refinement of each other — they answer different questions.

## Why the tap could not be bolted on afterwards

The fader is applied INSIDE the clip chain. In `crates/or_app_bridge/src/preview.rs`
the order is:

```text
process_audio_clip(&mut resampled, clip_offset, clip.duration, &clip.settings)
apply_track_mix(&mut resampled, clip.track_gain_millidecibels, clip.track_pan_basis_points)
let levels = measure_levels(&resampled);
```

`BusMixer::mix_into` receives the finished samples and decides where they go. By
the time it runs, the fader has already been applied and the pre-fader signal no
longer exists. So `mix_into` had to hand the clip its own destination buffer, and
`mix_audio_samples` had to write the tap in the one place the unfaded signal is
still available — between `process_audio_clip` and `apply_track_mix`:

```rust
process_audio_clip(...)?;
if let Some(tap) = tap {
    for (frame, stereo) in resampled.as_chunks::<2>().0.iter().enumerate() {
        let destination = (first_frame + frame) * 2;
        tap[destination] += stereo[0];
        tap[destination + 1] += stereo[1];
    }
}
apply_track_mix(&mut resampled, ...);
```

The three paths through `mix_into` are now distinct on purpose:

| case | samples go to | the master gets |
|---|---|---|
| no bus | the output | everything |
| post-fader, full send | the bus buffer | nothing |
| post-fader, partial send | a scratch buffer, then `wet` into the bus and `dry` into the output | the dry remainder |
| pre-fader, any share | the output, PLUS a tap buffer folded into the bus | everything the fader let through |

## A tap is not a split

The first version of the lane proved this the hard way. Making the pre-fader
branch subtract a dry share from the master — behaving like a split — left the
lane GREEN, because at a full `10_000` send the dry remainder is zero and the two
implementations are identical. That is the one value a careless test uses.

The lane was strengthened with a half-send pair, which is where the two differ:
a half PRE-fader tap must still leave the WHOLE channel in the master, while a
half POST-fader send divides it. With that, the sabotage failed correctly:

```text
a half PRE-fader tap must still leave the whole channel in the master, unlike
a half send which divided it: -6.0206003 against -6.0206003
```

## What the lanes measure

`a_pre_fader_send_does_not_follow_the_track_fader` runs the same feed four times
on a DRY bus, changing only the tap and the fader, and reports the bus's own meter
plus the finished mix:

| fader | post-fader bus | pre-fader bus |
|---|---|---|
| unity | −6.02 dB | −6.02 dB |
| −20 dB | −26.02 dB | −6.02 dB |

So the post-fader drop is 20 dB, the pre-fader change is under 0.1 dB, and the two
agree at unity — which is what makes the difference the tap and not some other
asymmetry between the paths.

## The state

`TrackState` gained one field, before any surface could ask for it:

```rust
#[serde(default, skip_serializing_if = "is_false")]
send_is_pre_fader: bool,
```

The default is `false` — the post-fader send every project written before the field
had — so an older file opens and sounds unchanged, and no schema version bump is
needed because `TimelineTrackV6` stores the live `TrackState` rather than a frozen
mirror. `is_valid` gained `&& (self.bus.is_some() || !self.send_is_pre_fader)`: a
tap is a place a send is taken from, so a track with no send cannot have one.

That validation forced a real fix in the verb. `set-track-state --bus none` on a
track that had been tapping would have kept the flag and written a state the next
read refuses; the writer now clears it:

```rust
.with_send_pre_fader(
    bus.is_some()
        && optional_bool(&options, "--send-pre-fader", json)?
            .unwrap_or_else(|| existing.send_is_pre_fader()),
)
```

The bridge derives the same rule from the routing a write produced, reading the
stored value rather than defaulting to "post" — a fader move must not quietly turn
a tap into a split.

## What travels where

| surface | how the tap is named |
|---|---|
| engine | `TrackState::send_is_pre_fader()` / `with_send_pre_fader(bool)`, written as `send_is_pre_fader` only when true |
| mixer | `AudioClip.bus_send_is_pre_fader`, routed through `add_clip`'s `(bus, send, pre_fader)` tuple |
| bridge view | `send_is_pre_fader` + `update_send_pre_fader`, the same flag rule `update_bus` follows |
| CLI | `--send-pre-fader BOOL`, defaulting to what the track already had and cleared when the bus goes |
| window | `timeline-track-mix-send-tap` row with `timeline-track-mix-send-pre`, drawn only inside a group |

## Proven red

| sabotage | result |
|---|---|
| tap taken AFTER `apply_track_mix` | `a pre-fader send must reach the bus at the same level whatever the fader does: -6.0206003 against -26.020601, a change of 20` |
| pre-fader branch made a split, at a full send | GREEN — the lesson, not a proof |
| the same split, with the half-send pair | `a half PRE-fader tap must still leave the whole channel in the master, unlike a half send which divided it: -6.0206003 against -6.0206003` |
| `if false && pre_fader` | the first assertion again |
| the dialog dropping `updateSendPreFader` | `Found 0 widgets with text "Tap before the fader"` |
| the dialog also writing `updateSend` | `Expected: <4000> / Actual: <0>`, `moving the tap must not move the level` |
| the send block drawn outside every group | `a tap with no send is a setting with no signal` |
| `--send-pre-fader` defaulting to `unwrap_or(false)` | `moving the level must not turn a tap into a split` |
| the tap forced on | `a track that just joined a group sends after its fader` |
| the bus guard dropped | `INVALID_ARGUMENTS` on `--bus none` — the state became one the engine refuses |

## A defect found on the way

`apps/or_app/lib/project/rust_project_gateway.dart` read a track's state without
`sendBasisPoints` at all. Reopening the mixer after setting a share showed 0 %,
and the next Apply would have written that zero. The read path now carries both
the share and the tap:

```dart
sendBasisPoints: track.state.sendBasisPoints,
sendIsPreFader: track.state.sendIsPreFader,
```

A control that forgets its own value is a control that makes the next edit an
overwrite.

## Verification

- `cargo test -p or_core --offline --lib send_` → 2 passed.
- `LD_LIBRARY_PATH=… cargo test -p or_app_bridge --offline --lib send` → 2 passed.
- `LD_LIBRARY_PATH=… cargo test -p or_cli --offline --test semantic_cli send_is_taken` → 1 passed.
- `flutter test --no-pub test/track_bus_picker_test.dart` → 10 passed.
- Workspace: **1809 passed, 0 failed, 40 ignored**.
- `cargo clippy --workspace --all-targets --offline -- -D warnings` → clean.
- `cargo fmt --all -- --check` → `FMT_OK`.
- `flutter analyze --no-pub` → "No issues found!".

## What is not claimed

Still missing from the row, and unchanged by this round: a send level in dB, two
sends from one track, bus-to-bus routing, and a sidechain.
