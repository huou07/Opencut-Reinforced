# A seek played different audio from the export, and two pooled leases could poison the next frame

Date: 2026-11-13. Hosts: macOS (gate parity, lease fixes) and Debian (gate).

## What a person saw

With `Reduce noise` set on a clip, pressing play in the middle of that clip played
the background noise at its recorded level, while exporting the same project and
watching the same instant played it held down. The editor and the file disagreed
about the most audible property of the clip, and nothing in the UI said so.

## Why

The export gates audio once per clip, in one pass, starting at the clip's first
sample (`decode_audio_clip`, `crates/or_app_bridge/src/preview.rs`): the gate's
peak reference has heard the loud passage before the playhead by the time it
reaches it. Playback started wherever the playhead was with an empty
`HashMap<String, NoiseGate>`, so the gate's first samples were the very hiss it
existed to suppress; its peak reference learned from that hiss and the openness
ratio never fell far enough to close.

Measured through the real mixer on a one second 0.8-amplitude burst followed by
three seconds of 0.004 hiss at 18 dB reduction, seeking 2 s in: `1.5343` energy
in preview against `0.0794` in the export's own gate state, **38x / 16 dB**
louder. The headless numeric model (`ENVELOPE_COEFFICIENT = 0.01`,
`PEAK_DECAY_DECIBELS_PER_SECOND = 1.0`) reproduces the same ratio, which is what
identified the mechanism before any code changed.

## The fix

`prime_noise_gates` in `crates/or_app_bridge/src/preview.rs` runs once before the
playback block loop. For each clip that asks for noise reduction and contains the
playhead, it decodes up to `GATE_PRIME_SECONDS = 20` seconds of that clip's own
audio *before* the playhead, feeds it through the same `NoiseGate` that will gate
the audible blocks, and throws the samples away. Twenty seconds is not a guess:
the peak reference falls one decibel a second and starts 24 dB above the closed
threshold at its widest, so anything older has already faded out of the gate's own
memory - the residual difference is the gate forgetting, which is the same thing
it does in the export.

Priming never refuses playback. A decode failure sets the clip's audio error and
drops its gate entry, so the clip plays exactly as it did before the fix.

Measured after: primed `0.0229` against unprimed `1.5343`, a ratio of **0.0149**,
i.e. within 1.5 % of the export's gated tail.

Regression test:
`crates/or_app_bridge/src/preview.rs::playback_that_starts_inside_a_gated_clip_hears_the_same_tail_as_the_export`.
It keeps the unprimed run as the defect it measures, and it fails
(`1.5343 against 1.5343`) when the priming call is stubbed out, which is how the
assertion was proven to test the fix rather than the fixture.

Spec: [audio-mixer](../../specs/components/audio-mixer/spec.md) R12 and AC10;
[effects-audio](../../specs/features/effects-audio/spec.md) cross-reference;
[features/effects-audio.md](../../features/effects-audio.md) "Reduce noise".

## Two pooled leases that could take the next frame with them

Both came from the read-only BeautifulRust review of the render and runtime
crates, and both are the same shape: a pooled resource released on a path that
believed the release had already happened.

1. **`FrameLease::from_software` accepted any byte count**
   (`crates/or_runtime/src/lib.rs`). A lease whose buffer was shorter than its
   descriptor failed later, inside a consumer, as a read past the end of the
   buffer - a slice panic in release, or a silently truncated picture. The crate's
   own test asserted that four bytes were a valid 2x2 RGBA picture, so the
   contract was not merely unchecked, it was documented wrong.
   `FramePixelFormat::packed_len` now states the size of one picture (4 B/px
   packed, `w*h*3/2` for NV12, twice that for P010), the constructor refuses a
   short buffer with `FrameBytesTooShort { expected, found }`, and three tests
   cover the arithmetic, the refusal and a whole picture being accepted.

2. **`PendingNv12Planes::resolve` marked itself resolved before any fallible
   step** (`crates/or_render/src/lib.rs`). It set `self.resolved = true` and took
   the lease out of `self`, then polled the device and waited for the map. A poll,
   map or repack error returned `Err` with the lease already moved out and the
   buffer still mapped, while `Drop` returned immediately because `resolved` was
   true - so the entry went back to `Nv12ScratchPool` mapped, and the next frame
   that checked it out could not map it. The lease now stays owned by `self`
   until the plane copy succeeds, `resolved` is set only after the unmap, and an
   error path restores the mapping receiver so `Drop` can drain and unmap. An
   abandoned frame whose device never settles its submission (a cancelled export
   dropping an already-queued frame) now drops the pool entry via
   `Nv12ScratchLease::discard` instead of returning a half-mapped buffer.

Tests: `cargo test -p or_runtime --lib frame_lease_length` (3) and
`cargo test -p or_render --lib` (61). Full workspace on macOS after both fixes:
**988 passed, 0 failed, 33 ignored**.

## Gates at this point

| Host | Revision | `cargo test --workspace` |
|---|---|---|
| macOS | `e49eda3f` | 988 passed, 0 failed, 33 ignored |
| Debian | `dd6815ca` | 984 passed, 0 failed |
| Windows | `dd6815ca` | 963 passed, 0 failed, 33 ignored |

Windows and Debian rows predate the gate-parity commit and are re-run before this
mission closes.
