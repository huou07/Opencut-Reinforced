# A room, and the validation bug that only running the verb could find

Priority 3's missing half was "reverb/chorus/pitch". Reverb now ships: a domain type,
a DSP stage in the clip chain, persistence through the durable mirror, a CLI surface,
and seven lanes.

## The DSP

`ReverbSettings { decay_milliseconds, mix_hundredths, size_hundredths, damping_hundredths }`
— four numbers a person can reason about, deliberately not a preset list. A preset
called "Cathedral" says nothing about what it does to dialogue; "decay 1.8 s, size
60 %" does.

`Reverb` is the classic Schroeder–Moorer topology, chosen because each stage has a
meaning:

| stage | what it does | why it is not a band |
|---|---|---|
| pre-delay (8–70 ms, scaled by size) | the first reflection travels to the wall | this is what tells a listener how far away the walls are |
| four parallel combs, mutually prime lengths (1 557 / 1 613 / 1 691 / 1 777 samples) | the tail | mutually prime so they cannot reinforce into a ringing pitch — the metal-pipe failure of a cheap reverb |
| damping inside each comb's loop | darkens each pass | real rooms absorb high frequencies first, so a tail that keeps its bandwidth sounds like a copy |
| two allpasses in series | scatters the combs | without them the output is four audible echoes |

The feedback coefficient **is** the decay: `g = 10^(-3 · delay / decay)` makes each
repeat, one delay long, fall 60 dB over the stated time. Room size scales the delays
(0.5×–2×) rather than selecting a different set, so there is one room model instead of
five that could drift apart. Every buffer is allocated once at its maximum, because a
reverb that reallocated while a person dragged the size slider would click.

It is a **send and return**, like the echo: the dry signal passes unchanged and the
wet is added. A crossfade would make a person hear a quieter version of their words.

`ClipDsp` runs it **after** the echo. The room is the outermost thing a listener
hears, so a repeat reaches the room; a room that then gets echoed is what a delay send
in a real mix does, and the reverse would sound pasted on.

## The bug that running the verb found, and no lane could

`ReverbSettings::is_valid` was first written as:

```rust
&& self.mix_hundredths <= 100
&& self.size_hundredths <= 100
&& self.damping_hundredths <= 100
```

Those three fields are **hundredths of a percent**, so 10 000 is 100 %. `<= 100` is one
percent. The DEFAULT is `mix_hundredths: 2_000`, so **the default value was invalid**,
and a real write answered:

```
$ or timeline set-clip-audio --clip … --reverb-mix 3500 --json
{ "error": { "category": "application", "code": "INVALID_ARGUMENTS",
  "message": "operation arguments are invalid" } }
```

Every lane passed while this was broken, because they all construct
`ReverbSettings { … }` directly and never go through `is_valid`. The defect was in the
gap between the DSP lanes and the verb.

The fix is `<= 10_000`, and the lane that closes the gap goes through the CLI:
`a_reverb_is_writable_at_its_defaults_and_at_the_edges_of_its_range` writes the
defaults, writes 10 000 on all three amounts plus a 10 000 ms decay, and confirms a
10 001 ms decay is **refused** rather than clamped. Proven red by restoring `<= 100`:

```
a reverb at its own defaults must be writable: { "error": { …
```

## Seven lanes

| lane | what it holds |
|---|---|
| `a_silent_reverb_is_the_identity` | a mix of zero is `assert_eq!(output, signal)` |
| `a_room_leaves_a_tail_after_the_sound_stops` | the claim a reverb makes: sound after the source stops |
| `the_decay_time_controls_how_long_the_tail_lasts` | 3 s room is >2× louder than 0.3 s late in the tail |
| `the_dry_signal_is_not_turned_down_by_the_room` | send, not crossfade |
| `a_centred_sound_stays_centred` | feedback mirrored across channels, so the image does not wander |
| `a_loud_burst_does_not_run_away` | an 8 s decay at 100 % mix on a full-scale burst stays finite and bounded |
| `a_reverb_reaches_the_mix_through_the_clip_chain` | **through `ClipDsp`**, not through `Reverb` |

The last one exists because the first six were **all green with the stage deleted from
`ClipDsp`** — they build a `Reverb` and call it, which proves the DSP and not that a
person can reach it. Proven red by removing the stage from `ClipDsp`:
`a reverb set on a clip must be heard after the sound stops, got 0`.

## Persistence and surfaces

- `AudioSettings.reverb: Option<ReverbSettings>`, omitted when absent so a project
  written before reverb opens unchanged; `DurableAudioSettings` mirrors it and the
  key-set lane from `076cc6e0` covers the new field because its fixture sets every
  optional field.
- CLI: `--reverb-decay-ms`, `--reverb-mix`, `--reverb-size`, `--reverb-damping`,
  `--clear-reverb`. A partial write never resets the fields it did not name, and a mix
  of zero stores nothing.
- Real project proof (`/tmp/rev-test`): the four flags wrote
  `{"decay_milliseconds":1800,"mix_hundredths":3500,"size_hundredths":7000,"damping_hundredths":5000}`
  into the clip's settings, and `--clear-reverb` removed the key.

## What is still missing from priority 3

- **Named buses and routing.** Reverb and echo are per-clip stages, not shared sends:
  two clips cannot feed one room, so a scene cannot sound like one space.
- **Chorus and pitch.** Neither exists.
- **An impulse-response mode.** The model is algorithmic; a convolution reverb would
  need IR files and a licence for each.

## The room reached the inspector

The DSP and the CLI shipped first, which is the order that keeps a claim honest but
not the order a person can use. The same vertical slice is now closed through the
surface a person actually touches:

- **Bridge view.** `ProjectTimelineAudioSettingsView` carries `reverb_present`,
  `reverb_decay_milliseconds`, `reverb_mix_hundredths`, `reverb_size_hundredths`,
  `reverb_damping_hundredths` and `update_reverb`. The presence flag exists for the
  same reason the voice one does: every field below it has a default, so reading them
  without it cannot tell "dry" from "a room at 0 %".
- **Panel.** A `ROOM` section after `VOICE ENHANCE`, keyed
  `inspector-reverb-toggle`, `inspector-reverb_mix`, `inspector-reverb_decay`,
  `inspector-reverb_size`, `inspector-reverb_damping`. Switching it on states
  `ProjectTimelineReverb()` — a small room at 20 % — because a panel that opened with
  a hall engaged would change how a project sounds before anyone asked. Switching it
  off stores nothing.
- **The controls are labelled in the units they mean.** The decay slider runs to
  10 000 ms in 500 ms steps and reads `1.5s`; the other three run to 100 % and read
  percent. One slider shape, two scales, so a hundredths value cannot be sent through
  a millisecond range by mistake.
- **Lanes.** Four Dart round-trip lanes (`reverb round trip` group) and one widget
  lane, `the room section reaches the clip only when it is switched on`, which applies
  three times: untouched → the clip stays dry, toggled on → the clip carries a room,
  toggled off → the clip is dry again. Proven red by dropping `reverb: _reverb,` from
  the panel's write path, which failed with `an engaged room must reach the clip`.

A test-writing note worth keeping: the inspector's key convention is
`inspector-<field>` with UNDERSCORES inside a field name, and the lane first looked
for `inspector-reverb-mix`. The finder returned nothing and the failure read like a
missing control rather than a wrong key — the panel was correct the whole time.
