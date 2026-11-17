# The meter said the mix was over, and nothing could lower it

Date: 2026-11-17
Revision: `385782a0` + this round

## The loop the product opened itself

The previous round shipped a **master meter**, for a good reason: every track can
read under full scale while the sum is over it. Two tracks at 0.5 amplitude each
read −6.02 dBFS with zero clipped samples, and together they reach full scale,
which the device and the encoder clamp — a distorted export with nothing on screen
to point at.

The meter closed the *visibility* half of that and left the other half open. A
person watching the master go red had **no control that acted on it**. Every other
loudness control in the app is per clip or per track, so the only way to bring a
sum down was to lower every track individually and hope. That is the shape this
round closes: the number and the control now live in the same panel.

## What was built

| surface | what it does |
|---|---|
| `crates/or_core/src/timeline.rs` `MasterBus` | one gain (millidecibels) and one optional limiter ceiling; `is_unity()`, `is_valid()`, `from_parts` |
| `ProjectTimeline::master()` | the stage travels with the timeline, so it serialises and undoes with the project |
| `timeline.master.set` | a command, not a setting written behind the model's back: undo and redo restore it |
| `crates/or_audio/src/lib.rs` `Limiter` | a peak limiter with per-sample attack and gradual release |
| `crates/or_app_bridge/src/preview.rs` `apply_master_bus` | gain then ceiling, called by **both** the preview and the export |
| Level panel | `Master gain` slider and `Limiter ceiling` chips, both stating their value |
| CLI | `or timeline set-master --gain | --ceiling | --clear-ceiling` |

## The decision the feature rests on: the limiter attacks per sample

A compressor and a limiter are both gain cells, and it would have been easy to
reuse the compressor with a high ratio. That is wrong for this job, and the
measurement shows why. A compressor's gain is driven by a **smoothed envelope**, so
when a peak arrives the gain is still on its way down: the loudest sample passes
through unchanged, which is precisely the sample a limiter exists for.

So the limiter computes the gain **this** sample needs and applies it at once, and
only the *release* is gradual. Two lanes pin that:

`samples under test` — the first sample of a peak is already under the ceiling.
**Proven red** by making the gain follow the previous sample, the way a compressor
would:

```
a sample left the limiter at 0.9 above the ceiling 0.5011872
a sample left at 1.8 above full scale
```

The other four claims are that a quiet passage is untouched byte for byte, that the
reduction holds and then recovers rather than snapping back, that a `0 dBFS`
ceiling still catches what the converter would truncate, and that both channels
take the same gain so a loud left cannot move the image.

## Gain before ceiling, and why the order is not a preference

`apply_master_bus` applies the gain first, then the limiter. The reverse order
would let a boost put the mix back over the ceiling the limiter had just removed.
The lane `the_gain_runs_before_the_ceiling` builds exactly that case: a quiet block
that only becomes loud because of the master gain. With the order reversed the
limiter would see 0.5, leave it alone, and the gain would then take it to 1.0.

## Measured through the app's own exporter

Two projects identical except for one field, exported as FFV1+PCM and decoded:

| project | master | measured peak |
|---|---|---|
| `base` | none | **0.000 dBFS** — the converter truncated the sum |
| `cap` | ceiling −3 dB | **−3.000 dBFS** |

The projects were first measured at −7.17 dBFS on both, which proved nothing
because the limiter had no work to do. The two tracks were raised +12 dB until the
sum genuinely went over, and only then did the ceiling become visible. **A lane that
never reaches the condition it tests is not evidence.**

## The generic refusal, refused

`or timeline set-master --gain 30000` first answered
`operation arguments are invalid` — the class of message this mission has flagged
repeatedly. Since the command was being written anyway, the CLI now validates the
ranges locally and names them:

```
--gain must be -96000 to 24000 millidecibels
--ceiling must be -40000 to 0 millidecibels
```

The model still refuses an out-of-range master (a second, independent guard), but a
caller using the CLI is told what to fix.

## Journey and gates

The panel lanes live in `apps/or_app/test/meter_master_test.dart`:

- the master states its gain and ceiling **as values** (`-3.0 dB`, `Off`), because a
  slider position cannot say what it is set to;
- a ceiling chip writes the ceiling it names **and leaves the gain alone** — proven
  red by making `_write` ignore its argument (`Expected: <-3000> Actual: <null>`);
- the controls are **absent** when there is no session, the same rule the Reset
  button follows.

| gate | result |
|---|---|
| `cargo test --workspace` — macOS **1 245 / 0 / 35**, Windows **1 224 / 0 / 35** (`RESULT exit=0`, log's first line `9adc85a0`) | three hosts |
| `or_audio limiter_tests` | 6 passed on macOS and Debian |
| `or_app_bridge master_bus_tests` | 4 passed on macOS and Debian |
| `flutter test` | **682 / 682** |
| `flutter analyze --no-pub` | clean |
| `cargo fmt --all -- --check`, `clippy -D warnings` | clean |
| `scripts/check-repo.sh` | PASS (1 277 tracked files) |

Two lanes elsewhere had to learn the new command and said so loudly, which is the
behaviour a catalog test should have: `catalogs_are_exact_unique_and_deterministic`
and `real_local_transport_runs_semantic_requests_saves_and_shuts_down_cleanly` both
compare the full command list, and both failed until `timeline.master.set` was added
to their expectations.

## Limits

- **The limiter is a peak limiter, not a loudness normaliser.** It holds samples
  under a ceiling; it does not target an LUFS figure and it does not look ahead, so
  a very fast transient is reduced rather than anticipated. That is stated in the
  spec rather than implied by a "loudness" label.
- **No meter of the limiter's own reduction** is shown. `Limiter::reduction_millidecibels`
  exists and is tested, but no surface displays it yet; the master meter shows the
  result, which is what a person acts on.
- **The journey was not written.** The controls are covered by widget lanes and the
  audio path by unit and export measurements; a GUI journey that moves the slider
  and reads the saved project would be better evidence and is the next step.
- No release-build benchmark was re-taken; this round changes audio, not the video
  path.
