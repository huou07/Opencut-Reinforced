# A group's meter: what the bus contributes, not what its tracks sent

## The gap

Named buses shipped with their own fader, pan and stages, and the meter panel
drew one row per TRACK plus the master. There was no row for a group, so after
grouping five tracks a person could see what each of the five contributed and
had no reading of what the group did — the five numbers were still the only ones
on screen, and none of them had the group's −10 dB fader in it.

The matrix row for the audio graph also listed "per-bus metering" as missing.

## What shipped

`BusMixer::finish_block` measures each bus AFTER its own stages, gain and pan:

```rust
state.process(buffer, &bus.stages().to_settings());
apply_track_mix(buffer, bus.gain_millidecibels(), bus.pan_basis_points());
// Measured AFTER the fader and pan, because that is what the group
// contributes to the mix: metering the pre-fader sum would accuse a bus
// that its own fader already fixed.
let measured = measure_levels(buffer);
```

- `BusMixer` gained `levels: HashMap<BusId, Levels>` and `take_levels()`, which
  DRAINS it. A hold belongs to whoever keeps it: a mixer that kept its own
  history would report a block that is over rather than the one the meter is
  asked about.
- `SessionState` gained `bus_meters` (one `Meter` per bus) and `bus_order`
  (`(BusId, String)` in the project's own order). Both are cleared when the
  program changes, beside the track meters, for the same reason: a hold from the
  previous edit describes audio this timeline no longer has. `reset_meters()`
  resets them too, so one Reset button forgets every hold on screen.
- `PreviewSnapshot` / `ProjectPreviewStateView` gained `bus_levels:
  Vec<TrackLevelView>`. The row id is `bus:<name>` — one meter list carries both
  kinds without a second type — and the panel shows the group's own name.
- `MeterPanel` gained `buses` and draws each row UNDER the tracks, above nothing.
  `MeterPanel.busLabel` strips the wire prefix — a person never typed `bus:` —
  and is public so a lane can hold that down without mounting a widget.
- Rows are drawn only for buses that have heard something: a group nothing feeds
  has no contribution to report, and a bar reading silence would be a claim
  about a measurement nobody made.

## Measured

`crates/or_app_bridge/src/preview.rs::a_bus_meter_reads_after_its_own_fader_not_after_its_feeds`:
the same half-scale square wave into a bus at unity and a bus pulled down
10 dB reads **-6.02 dBFS** and **-16.02 dBFS** — a drop of 10.0 dB — and a
second `take_levels()` on the same mixer is empty.

**Proven red** by deleting the bus's `apply_track_mix`:

```
a bus at -10 dB must read 10 dB below the same feed at unity:
-6.0206003 against -6.0206003, a drop of 0
```

`apps/or_app/test/meter_master_test.dart::a group reads below the tracks that
feed it` mounts a panel with one track at -3.0 dBFS and one group at
-16.0 dBFS and asserts both rows exist and disagree, which is the reading that
sends a person to the group's fader rather than to a clip that is already fine.
**Proven red** by emptying the `buses` loop:

```
Found 0 widgets with key [<'meter-track-bus:Room'>]: []
a bus needs a row of its own, or a group cannot be read
```

## What this is not

- No per-bus SOLO/mute on the meter row; those are the track mixer's controls.
- No send amount: one track still feeds exactly one bus, so "how much of this
  track went to that group" is not a question the model can answer.
- A bus reading is only drawn while it has received something; a group muted on
  its own fader still reads, because the fader is part of what is measured.
