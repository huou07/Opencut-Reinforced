# An echo is the first stage whose memory is longer than a block

Date: 2026-11-17
Revision: `42d71be3` + this round

## Why a delay is a different kind of stage

Every audio stage the engine had before this reads samples **near it in time** and
forgets everything else: the gate holds one envelope, the EQ three biquad states,
the compressor one more. A delay line reads samples from **120 to 2000 milliseconds
ago**, so its state is two orders of magnitude larger than the block the engine
hands it.

That difference is not a detail. It means a delay is the stage where the two
questions the audio spec already asks — does the state survive a block boundary
(R8d/R8e), and does a seek rebuild the history (R8g, R3b) — are most visibly
answered wrong. So it ships with its own requirement rather than as another filter.

## What was built

| surface | what it does |
|---|---|
| `crates/or_core/src/timeline.rs` `EchoSettings` | delay, feedback, mix and damping, with the ranges the engine accepts |
| `crates/or_audio/src/lib.rs` `Echo` | a stereo line allocated once at the model's maximum, with a damping filter **inside** the loop |
| `ClipDsp` | gained the echo **last**, after the compressor |
| `timeline set-clip-audio` | `--echo-delay-ms`, `--echo-feedback`, `--echo-mix`, `--echo-damping-hz`, `--clear-echo` |
| Inspector | an `ECHO` section: `inspector-echo-toggle`, a summary line, and four fields |
| Seek priming | the warm-up window and the priming predicate now include the delayed stage |

## The decisions that make it an echo rather than a copy

**Send and return, not a crossfade.** The dry signal keeps its level and the
repeats are added, which is how an echo is used on a voice: the words stay
intelligible and the repeats sit behind them. A crossfade would quiet the voice to
make room for a copy of itself.

**Damping inside the loop.** A real room absorbs high frequencies faster than low
ones, so the filter belongs on the returned signal — then each repeat is duller
than the one before. Filtering the input instead would make every repeat equally
bright, which sounds like a copy rather than a room. The lane
`a_damped_echo_is_duller_than_an_open_one` measures the third repeat at two damping
corners and requires the duller one to be quieter.

**The line is allocated once, at the maximum.** 2 s at 48 kHz is 96 000 frames per
channel — 768 KB of buffer per clip with an echo. A person moving the delay slider
must not cause an allocation in the audio callback, so the buffer is the longest
delay the model accepts and a shorter delay simply reads from further along the
same line. `the_chain_puts_the_echo_last` pins that the buffer is **exactly** the
longest delay, so a future change to either number fails instead of silently
truncating.

**Refusals rather than clamps.** A delay under a millisecond is a comb filter and a
feedback of 100 % never decays; the model refuses both. An echo that mixes nothing
is stored as **absent**, the same rule the EQ and the compressor follow, because
every clip carrying one pays for that buffer to add silence.

## The measurement that first said the feature did not work

Two projects identical except for one clip's echo, exported as FFV1+PCM and decoded
into 50 ms peak windows:

| project | windows 0–4 (dry clip) | windows 5–9 |
|---|---|---|
| `eclean` | 8699 8597 8620 8581 | 8668 8638 8605 8604 |
| `eecho` | 8699 8597 8620 8581 | **11021 10960 10965 10197** |

The first run of this measurement reported **identical envelopes for both
projects**, and I nearly wrote it up as "the echo does not reach the file". It was
the release benchmark binary: `target/release/deps/or_app_bridge-<hash>` is
prebuilt, and it predated the change. Rebuilding changed nothing about the code and
everything about the numbers. **This is the third time in this mission that a
stale test binary produced a false negative**, which is why the rebuild is now the
first step recorded in every measurement note rather than a remembered one.

The second mistake in the same measurement: the first attempt used a project whose
mix was already at full scale, so every window read 32768 in both files — a clip
that clips cannot show an echo. The pair was rebuilt with a quiet source and two
seconds of timeline so the repeats had somewhere to be.

## The defect the seek lane found

`prime_clip_dsp` replays a clip's earlier audio when a seek lands inside it, so the
gate, EQ and compressor do not start cold. Its predicate listed three stages and
not the fourth, and its window was `GATE_PRIME_SECONDS` (20 s, more than a delay
needs) — but a line that is never primed at all plays silence where the tail of a
word should be.

The window is now chosen per clip (`GATE_PRIME_SECONDS.max(ECHO_PRIME_SECONDS)`)
and the predicate is one function, `settings_need_priming`, so the loop and its
lane cannot disagree about which stages count:

- `a_clip_with_an_echo_is_primed_on_a_seek` — **proven red** by dropping the echo
  from the predicate: `a delayed stage must be primed from the clip's own history`;
- `the_priming_window_covers_the_longest_delay` — pins the arithmetic between
  `ECHO_PRIME_SECONDS` and the model's maximum delay, so raising one without the
  other fails.

## Lanes

`crates/or_audio/src/lib.rs::echo_tests`, seven marks:

| claim | how |
|---|---|
| the repeat arrives at the delay and **nowhere earlier** | a 100 ms line with an impulse; silence before the delay, a repeat at it — **proven red** by reading one frame behind the cursor (`the line answered before its delay: 0.92705095`) |
| feedback repeats decay | three successive repeats, each quieter |
| damping softens later repeats | the third repeat at 18 kHz damping vs 400 Hz |
| a reset forgets the line | an old tail must not arrive at the new position |
| a silent mix is the identity | byte for byte |
| block size does not matter | one long block vs 512-frame blocks, compared sample by sample |
| the chain puts the echo last | the echo is audible from `ClipDsp`, and the buffer is exactly the maximum delay |

## Limits

- **Not a reverb.** One delay tap with feedback is an echo; a reverb is many taps
  with diffusion. The matrix keeps "Space (reverb, echo, delay, room simulation)"
  as a family and this closes the echo/delay part of it.
- **No stereo width control** and no ping-pong. Both are additions, not gaps in what
  this claims.
- **The inspector section now has a journey** — `scripts/ui_scenarios/echo-clip.json`,
  PASS on all three hosts and proven able to fail; see
  `docs/evidence/2026-11-17/audio-control-journeys.md`. It proves the stage reaches the
  project; the section above proves it changes the exported samples, and the two are
  separate claims.
- **The two-second window is a cost on every seek** into a clip with an echo: one
  bounded decode of at most two seconds. It is paid only for clips that ask for the
  stage, and only on a seek, but it is not free and is recorded here rather than
  discovered later.

## Gates

| gate | result |
|---|---|
| `cargo test --workspace` — macOS **1 254 / 0 / 35**, Windows **1 233 / 0 / 35** (`RESULT exit=0`, log's first line `a67d398c`) | three hosts |
| `or_audio` | 58 passed (7 echo lanes) on macOS and Debian |
| `or_app_bridge --lib` | 143 passed (2 seek lanes) on macOS and Debian |
| `flutter test` | **682 / 682** |
| `flutter analyze --no-pub` | clean |
| `cargo fmt --all -- --check`, `clippy -D warnings` | clean |
| `scripts/check-repo.sh` | PASS (1 279 tracked files) |
