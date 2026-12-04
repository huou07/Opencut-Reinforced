# Every track says its own level, and the default says silence

Last reviewed: 2026-11-16

The track fader shipped on 2026-11-15 and a person set it **blind**. There was no
metering anywhere in the product: `or_audio` applied gain, pan and fades, the mixer
summed tracks, and nothing ever reported what any track was doing. Balancing a
voice against a music bed meant exporting and listening.

## What was built

`crates/or_audio/src/meter.rs`: `Levels { peak_db, rms_db, clipped_samples }`,
`amplitude_to_db`, `measure(&[f32])`, and `Meter` with a **hold** (`observe`,
`observe_levels`, `hold_peak_db`, `hold_rms_db`, `clipped_samples`, `reset`).
Nine tests, plus the default test below.

The mixer measures each clip's own contribution in `mix_audio_samples`, **before**
the samples are summed into the block, and folds the reading into a per-track
`Meter` shared between the audio thread and the UI. The Levels panel is the sixth
editor tool (`editor-tool-levels`), and it draws one row per track with a peak bar,
an RMS bar and a clip warning.

## The three decisions

**Measured on the track, not on the mix.** A person balancing a voice against a bed
asks which of the two is loud. A meter reading the sum answers neither, and it
would report the same level for a quiet track beside a loud one as for two quiet
tracks. Pinned by `a_meter_reports_each_track_and_not_the_mix`, which asserts
-6.02 dBFS for a 0.5 amplitude and -26.02 for a 0.05 beside it **while** the mixed
block really is their 0.55 sum, so the claim is not an artefact of measuring
silence.

**A hold, not a snapshot.** The block that clipped is over before the eye arrives;
a meter that showed only the current block would flick through exactly the moment a
person needed to see. `a_meter_holds_the_clip_after_the_track_goes_quiet` feeds a
1.5 amplitude block and then a 0.01 one and asserts the hold still reports clipping.

**Silence is a word in the panel, and silence is the default in the type.** These
are two halves of the same rule: a bar at zero and a bar reading nothing look
identical, so the panel prints "Silent", and a *defaulted* reading must therefore
mean silence rather than full scale.

## The defect this round found in its own new code

The first version derived `Default` on both `Levels` and `Meter`. `f32::default()`
is `0.0`, and **0 dBFS is full scale** — so every meter started holding the loudest
level a sample can carry.

It was invisible to the unit tests, which all constructed `Meter::new()`, and it
was visible in the product within one journey run: the fixture's source peaks at
**-17.6 dBFS** (measured with `ffmpeg -af volumedetect`: mean -21.1, max -17.6) and
the panel read **0.0 dBFS** with `V1` selected and no clipping in the material.

The screenshot is what caught it. A number asserted by a test says the code does
what the test believed; a number in a picture says what a person would see.

Fix: hand-written `impl Default` for both types returning silence, and
`a_fresh_meter_holds_silence_and_not_full_scale` — **proven red** by putting the
derived `Default` back (`assert_eq!(block.peak_db, SILENCE_DB)` fails).

A **second trap** hid the fix: the first run after the change still read 0.0 dBFS,
because the app bundle had not been rebuilt and repackaged since. A debug app is
built from the Rust dylib inside it, so `flutter build macos --debug` and
`scripts/package_local_macos_app.sh` are both required before a journey measures
anything. The number above is from the run after both.

## The second defect found the same way

The panel's first run drew its row as a raw UUID. The track carrying the audio was
a **video** track (its own soundtrack), and the label map only named audio tracks.
Every track kind is now labelled `V1` / `A1` / `T1` / `C1` in timeline order,
because a video track's soundtrack is mixed too and a row reading a UUID is a row
nobody can match to the timeline. After the label fix the screenshot read `V1` /
`0.0 dBFS` on a -17.6 dB source, which is how the default defect above was found.

## Measured

| claim | measurement |
|---|---|
| each track reports its own level | 0.5 → **-6.02 dBFS**, 0.05 → **-26.02 dBFS**, block sum 0.55 |
| the hold survives a quiet block | 1.5 amplitude then 0.01 → still clipping |
| the fixture's real level | `ffmpeg -af volumedetect`: mean **-21.1 dB**, max **-17.6 dB** |
| the panel before the fix | **0.0 dBFS** for that fixture |
| the panel after the fix | `V1` / **-20.6 dBFS**, against the source's mean -21.1 and max -17.6 |
| the panel before the default fix | **0.0 dBFS** on that same source |

## Three-host result

| host | Rust | failed | ignored | `audio-levels` journey |
|---|---|---|---|---|
| macOS | **1 209** | 0 | 33 | PASS, 29 steps |
| Debian | **1 208** | 0 | 33 | same revision |
| Windows | **1 189** | 0 | 33 | same revision |

After the vacuous-test fix (`481ae7a0`), the journey passes on **macOS, Debian and
Windows** with 33 steps, and deleting the reset tap fails it on macOS.

At `b1d887e0` the reset slice adds one bridge lane and one widget test: macOS 1 210,
Debian 1 209, Windows 1 189, all 0 failed, and the journey is 32 steps.

## A third defect, found by reading the panel against its own doc comment

`Meter::reset()` existed, was documented, and had a test — and **nothing in the app
or the bridge could call it**. The panel's own doc comment said a reading is "the
loudest moment since the last reset", and there was no reset: a person who saw a
track clipping and lowered the fader watched the same red number until the program
changed, so the meter kept accusing them of a moment they had already fixed.

That is the "control that looks implemented and is not" shape, in reverse: the
*sentence* promised a control that did not exist. Fixed by `PreviewRuntime::
reset_meters`, the bridge method `preview_reset_meters`, `ProjectGateway::
previewResetMeters`, and a `Reset holds` button that is **absent** rather than
inert when there is no session to reset against.

**This journey first passed vacuously.** It played the 6 s clip to the end, then
asserted `dBFS|Silent` and tapped reset — so `Silent` matched the *finished*
playback, and the reset proved nothing. The screenshot gave it away: the timecode
read `00:00:06:00`. The fix is a negated control: pause mid-clip, require a real
reading (`^-?[0-9]+\.[0-9] dBFS$`), then reset. Rerun, the reset happens at
`00:00:02:07` with playback paused, and **deleting the reset tap makes the journey
fail** with `no control labelled /Silent|No audio has played/ appeared within
15000ms` while the rail still shows a level.

Proven able to fail twice over: the bridge lane
`a_meter_reset_forgets_every_hold_and_keeps_the_tracks` fails with `a reset must
forget the clip` when `Meter::reset` forgets only the peak, and the widget test
asserts the button is absent without a callback. The journey taps it and reads
`Silent` afterwards.

## Limits

- The panel shows the held peak; it does not decay. A real console's meter falls
  and holds a peak marker; this one holds both. A release-on-reset is the honest
  minimum and is what shipped.
- There is no loudness (LUFS) integration, only peak and RMS. Loudness normalisation
  is a different measurement with a different standard, and claiming LUFS from an
  RMS sum would be wrong.
- The meter runs on the mix block, so it reports what the **preview** mixed. Export
  passes a map it discards, on purpose: one mixer, one code path.
