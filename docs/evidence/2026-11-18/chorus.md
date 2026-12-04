# Doubled voices, and a CLI flag that was never read

Revision: after `fd3dc2df`, macOS (Apple M5), 2026-11-18.

## What was missing

The matrix row read "Reverb, chorus, pitch shift — **MISSING** — A reverb is many
diffused taps, not one; chorus and pitch are different pitch-domain work." The reverb
shipped in `d349df26` and the row was corrected to PARTIAL. A chorus is the remaining
item on that row that is not pitch-domain work, so it was next.

## What a chorus is, and why it is not a flanger

A short delay swept slowly, mixed back with the dry signal. The **sweep** is the
effect: a fixed delay is a doubled voice, and a copy that never moves is heard as one
voice at double level rather than as width. Three details make it sound like a chorus:

- **Interpolated reads.** The delay sweeps continuously, so the read head sits
  between two samples almost always. Reading the nearest one quantises the sweep into
  steps, and the steps are audible as roughness on a sustained note.
- **Voices start a third of a cycle apart.** Two voices at the same phase are one
  voice at double level; the phase offsets make the doubling wide rather than loud.
- **A send and return.** The dry signal keeps its level and the copies are added. A
  crossfade would quiet the voice to make room for a copy of itself.

`ChorusSettings { rate_millihertz, depth_hundredths_ms, mix_hundredths, voices }` lives
in `crates/or_core/src/timeline.rs` with `DEFAULT` (0.8 Hz, 15 ms, 30 %, 2 voices),
`NONE`, `MAX_RATE_MILLIHERTZ = 8_000`, `MAX_DEPTH_HUNDREDTHS_MS = 4_000`,
`MAX_VOICES = 3`, `is_silent()` and `is_valid()`. Millihertz for the rate because a
chorus runs below 1 Hz: a hertz field would leave every usable setting with one
significant digit and no way to express 0.8.

`crates/or_audio/src/lib.rs` adds `Chorus`: two delay lines sized for the centre plus
the widest sweep, three voices each with its own phase, a 12 ms centre
(`CHORUS_CENTRE_FRAMES`), and a `reset()`. `ClipDsp` gained `chorus: Chorus`, applied
**after the echo and before the room**: doubling a repeat is not what a chorus is for,
and a room that diffuses the doubled signal is what a send in a real mix does.

## The defect only running the verb found

The first CLI block tested its value flags with `Options::flag`, which only knows
boolean flags:

```rust
} else if options.flag("--chorus-rate")   // never true: it takes a value
```

Every write answered `"changed": false` and stored nothing, while `or --help`
advertised the flags. The six `or_audio` lanes all passed throughout, because they
construct `ChorusSettings` directly and never go through the verb — the same shape of
blind spot the reverb's `is_valid` bug had.

The fix is `options.value(...).is_some()`. The lane that holds it is
`a_chorus_is_written_kept_and_cleared_through_the_verb` in
`crates/or_cli/tests/commands.rs`, and its first assertion is exactly the broken
response: `assert_eq!(written["command"]["changed"], true)` — proven red by putting
`flag` back, which printed `"changed":false` with an empty change set.

## Surfaces

- **File.** `AudioSettings.chorus: Option<ChorusSettings>` (last field, omitted when
  absent) and the `DurableAudioSettings` mirror. The every-field-set fixture from
  `076cc6e0` already covers the new key, so a rename fails a drift lane.
- **CLI.** `--chorus-rate`, `--chorus-depth`, `--chorus-mix`, `--chorus-voices`,
  `--clear-chorus`. A partial write never resets the fields it did not name, and a mix
  of zero stores nothing.
- **Bridge.** `chorus_present`, `chorus_rate_millihertz`,
  `chorus_depth_hundredths_ms`, `chorus_mix_hundredths`, `chorus_voices`,
  `update_chorus`.
- **Inspector.** A `DOUBLE` section after `ROOM`: toggle, mix, rate, depth, voices.
- **Real file.** `/tmp/ch-test/p.orproj` stored
  `{"rate_millihertz":1500,"depth_hundredths_ms":2500,"mix_hundredths":4000,"voices":3}`;
  a zero mix removed the key; a partial reapply kept the other three.

## A unit bug the Dart lane caught

The panel's slider helper was written for the room, whose decay is in milliseconds and
reads in seconds. Reusing its `' ms'` token for a chorus depth — hundredths of a
millisecond — displayed a 15 ms sweep as **1.5 s**. The lane
`a chorus states its voices, rate and depth rather than a preset name` failed with
`Actual: '2× at 0.80Hz · depth 15.0ms · mix 30%'` against the expected `1.5ms`, which
is the display being wrong by a factor of ten rather than the model. The depth now has
its own `' hundredths_ms'` token, with the reason in the source.

## Lanes

| Where | What |
|---|---|
| `crates/or_audio/src/lib.rs` (`chorus_tests`) | a silent chorus is the identity; a send adds width without turning the voice down; the delay sweeps rather than sitting still; the voice count scales the work and past the maximum is refused; the bounds refuse what the engine cannot do; the stage is reached through `ClipDsp` |
| `crates/or_cli/tests/commands.rs` | the flags write, a partial write keeps the rest, a zero mix stores nothing, a rate past the limit is refused |
| `apps/or_app/test/inspector_audio_validation_test.dart` | the round trip, an off stage is null, the summary names the values, `copyWith` leaves the rest alone |
| `apps/or_app/test/widget_test.dart` | the `DOUBLE` section applies three times: untouched → dry, on → a chorus, off → dry |

Proven red three ways: deleting the `ClipDsp` call failed the chain lane with
`an engaged chorus must change the clip's samples; none of 48000 differed`; pinning
the sweep to zero failed the sweep lane; dropping `chorus: _chorus` from the panel's
write path failed the widget lane with `an engaged double must reach the clip`.

## What is still missing from the row

- **Pitch shift.** A chorus moves a copy's pitch by a fraction of a tone; shifting the
  dry signal is different work (a phase vocoder or a resampler plus time alignment).
- **Named buses.** Every stage is per clip, so two clips cannot share one chorus.
- **An LFO shape choice.** The sweep is a sine. A triangle or a random walk are
  different sounds.
