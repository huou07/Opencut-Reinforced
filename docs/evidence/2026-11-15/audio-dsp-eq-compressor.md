# An EQ and a compressor, each pinned to the units it states

Date: 2026-11-15. Revision before this round: `6d26fcb2`.
Scope: `crates/or_core/src/timeline.rs`, `crates/or_audio/src/lib.rs`,
`crates/or_app_bridge/src/preview.rs`, `crates/or_cli/src/commands.rs`.

## The gap

The audio engine could do exactly four things to a clip: gain, pan, a linear
fade, and a noise gate. There was **no EQ and no dynamics**, which is the whole of
"clean up a voice" and half of "make a mix sit together". The capability matrix
had audio DSP as the weakest area in the product, and the mission's §9 asks for
the full set.

## What shipped

- **`EqSettings`**: three bands — low shelf, peaking mid, high shelf — in hertz
  and decibels. Three rather than a full parametric surface because three fixes
  the common problems (rumble under a voice, a boxy mid, a dull top) and every
  extra band is two more biquads per sample in the real-time callback.
- **`CompressorSettings`**: peak detector with a soft six-decibel knee, ratio in
  hundredths, attack/release in milliseconds, makeup in decibels.
- **`ClipDsp`**: one chain per clip in one order — noise reduction → EQ →
  compression — with every stage's state carried across blocks.
- Both stages are optional on the wire and omitted when absent, so a project
  written before they existed opens and reserialises identically.

## The decision that mattered

**The filter state is carried across blocks and the coefficients are recomputed
only when the parameters change.** A biquad rebuilt per block rings at every
boundary; a coefficient calculation per sample is impossible in a real-time
callback. One cached pair of coefficients plus four state variables per band per
channel gives an EQ that is both stable and block-size invariant, which is the
property `the_eq_state_carries_across_blocks_so_the_output_is_block_size_invariant`
measures directly.

## Defects and dead ends this round found

### 1. The shelf formula was wrong, and only one direction showed it

The first implementation wrote both shelves as one formula with a `sign`
parameter. The high shelf came out with two of its six signs wrong: a **+9 dB**
boost moved a 12 kHz tone by **+0.78 dB** while the matching **-9 dB** cut moved
it by **-2.8 dB**. Both numbers are wrong, but the asymmetry is what made the
defect obvious — `a_cut_and_a_boost_are_symmetric` failed with
`6.196 vs -8.222` before the fix.

Rewritten as two explicit functions (`low_shelf`, `high_shelf`) sharing only
`shelf_terms`. The same test then read `±8.2 dB` and passes.

### 2. Three tests were measuring the wrong thing, not finding bugs

Worth recording because each cost real time and none was a product defect:

- **Peak vs RMS.** A filter shifts phase, so a sampled 12 kHz tone lands its
  samples anywhere around the crest; a peak measurement then reads up to 3 dB low
  depending on the sampling phase. The shelf looked asymmetric until the claim was
  measured as RMS.
- **A sine ripples its own detector.** `|sin|` falls to zero twice a period, so a
  compressor detector with a 5 ms attack settles below the true peak. The gain
  computer is what a reduction figure is about, so the compressor claims are
  measured on a **square wave**, which holds `|x|` constant.
- **Arithmetic in the test, not the code.** "12 dB over a -12 dB threshold at 4:1
  leaves 3 dB over" — it leaves **9 dB** over, so the expected reduction is 9 dB
  and the makeup that neutralises it is 9 dB. The code was right.

## Measured end to end

A 1 kHz tone clip exported to FFV1+PCM, measured with `volumedetect` on the
decoded file:

| Setting | Peak level |
|---|---|
| flat | -21.1 dB |
| `--eq-mid-db 12000` | **-9.1 dB** (exactly +12 dB) |
| compressor -20 dB / 4:1 / +8 dB makeup | -13.1 dB |

The EQ's +12 dB is the number its parameter states, in the file a person plays.

## Reachable

`or timeline set-clip-audio --eq-low-hz --eq-low-db --eq-mid-hz --eq-mid-db
--eq-mid-q --eq-high-hz --eq-high-db --clear-eq --compressor-threshold-db
--compressor-ratio --compressor-attack-ms --compressor-release-ms
--compressor-makeup-db --clear-compressor`. Both surfaces keep the clip's
existing values as defaults, so setting one band never resets another, and a
flat EQ is stored as **no EQ** rather than a stage that costs samples and changes
nothing.

## Verified

| Check | Result |
|---|---|
| `crates/or_audio` | 31 passed (7 EQ/compressor lanes, 3 chain lanes) |
| `crates/or_app_bridge --lib` | 89 passed |
| `cargo clippy … -D warnings` | clean on `or_core`, `or_audio`, `or_render`, `or_cli`, `or_app_bridge` |
| Export measurement | EQ +12 dB lands at +12.0 dB; makeup restores the reduction |

## The inspector, and a journey that reads the file

The EQ and the compressor are now in the inspector's audio section: an
`EQUALISER` row with an `Off`/`On` chip (`inspector-eq-toggle`) and one field per
gain (`inspector-eq_low_db`, `eq_mid_db`, `eq_high_db`), and a `COMPRESSOR` row
with its own toggle (`inspector-compressor-toggle`), a summary line
(`inspector-compressor-summary`) and a threshold and ratio field. Turning a stage
on gives it sensible defaults rather than an empty filter, and turning it off
removes it — a flat EQ is stored as **no EQ**.

`scripts/ui_scenarios/audio-eq.json` (34 steps) drives it end to end: a new
project, a clip, the EQ on, low `+6 dB`, mid `-4 dB`, the compressor on, Apply,
save. It then **reads the saved project** and asserts
`…audio.eq.low_gain_millidecibels == 6000`,
`…audio.eq.mid_gain_millidecibels == -4000` and
`…audio.compressor.ratio_hundredths == 400`.

That last part exists because of this round: the harness could only see files
exist, not what is in them, and **a UI assertion is not a persistence assertion**
— the track-mixer defect of 2026-11-15 passed a UI journey while the file stayed
at unity. The harness gained an `expect_file_json` op (a dot path into the staged
project file, numeric segments indexing lists) and it was **proven able to fail**:
pointing it at `-4001` while the app wrote `-4000` produced
`wrong_value: … expected … mid_gain_millidecibels to be -4001 but it is -4000`.

## Limits

- The EQ has three bands and the compressor has no sidechain input, so "duck the
  music under the voice" is still the timeline's `duck-clip` command rather than a
  bus compressor.
- The UI exposes band **gains** but not band frequencies or the mid Q. The engine
  supports them and the CLI sets them; the panel does not, so a mix whose bands
  need moving is a CLI job today.
- The compressor has no sidechain input, so "duck the music under the voice" is
  still the timeline's `duck-clip` command rather than a bus compressor.
- **A real defect this measurement found:** `target/release/deps/or_app_bridge-*`
  is a prebuilt test binary. `cargo build --release -p or_app_bridge --tests` did
  **not** relink after an `or_audio` change until `cargo build --release -p
  or_audio` was run first, so the first two measurements silently ran old code and
  reported the EQ doing nothing. The rule is: rebuild the dependency explicitly,
  and treat "the effect changed nothing" as "check the binary's timestamp" before
  believing it.
