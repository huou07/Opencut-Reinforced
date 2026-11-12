# 2026-11-12 — correctness fixes beside the SIMD build change

Last reviewed: 2026-11-12

Scope: the defects this session found by audit, the evidence that each one was
real, the fix and the regression test that now holds it. Performance work that
came from the same session lives in
[2026-11-12-simd-build.md](../../reference/performance/2026-11-12-simd-build.md);
this page is the correctness half.

## The shipped FFmpeg prefix had no SIMD

Already recorded in the campaign page. One line here because it is the reason
several measurements below were retaken: FFmpeg `configure:8193` turns
`--disable-asm` into `arch=c`, so the packaged prefix had no NEON, no SSE and no
AVX — `config.h` read `ARCH_AARCH64 0`, `HAVE_NEON 0` on macOS and `ARCH_X86_64 0`
on Debian. The flag is gone from every recipe and
`scripts/verify_ffmpeg_helpers.py` now rejects it, so a prefix that carries it
cannot be shipped or short-circuited as valid.

## An external-tools test asserted behaviour the product had outgrown

`crates/or_app_bridge/src/api/external_tools.rs` held
`a_job_that_needs_a_file_says_which_file`, which asserted
`ffmpeg.job_input_label.is_none()` with the message "a job that needs nothing must
not ask for a file". Commit `1954af08` gave FFmpeg a compress job that does need a
source video (`input: Some(JobInput { label: "Video", extensions: &["mp4", "mov",
"m4v", "mkv", "webm"] })` at `crates/or_core/src/external_tools.rs:405-412`), so
the assertion was stale, not the product: `docs/specs/features/external-tools/spec.md`
R8 requires `input` to state what the dialog asks for and which extensions.

Renamed to `a_job_says_which_file_it_needs_and_a_jobless_tool_says_nothing`. It now
pins the whole shape: Lottie asks for "Lottie animation" over `["json"]`, FFmpeg
asks for "Video" and its extensions contain `mp4`, and the jobless `node` tool has
neither a job label nor an input label. This was the one pre-existing failure in
`cargo test -p or_app_bridge`; the workspace is green now.

## A refused subtitle file said "could not be parsed" instead of naming the format

`CaptionImportError::UnsupportedFormat` → `CAPTION_FORMAT_UNSUPPORTED` was declared
in `crates/or_core/src/subtitle_io.rs` and never constructed anywhere in the
repository. `parse_caption_file` collapsed every parse failure into
`InvalidFile`, so an ASS/SSA, TTML/iTT/DFXP, SBV, LRC, SAMI, MPL2, MicroDVD,
SubViewer, SCC or EBU STL file — all of them well-formed subtitles a person might
drag in — were reported as corrupt.

Root cause is in the dependency, not in OR's own code: `subtitler` is built with
only the `srt` and `vtt` features (`crates/or_core/Cargo.toml:13`), its
`parse_bytes` calls `detect_format(data).ok_or(ParseError::UnknownFormat)`, and
`detect_format` only probes the compiled-in formats. A format the build does not
support is therefore indistinguishable from junk at the parser's boundary.

Fix: `import_error_for` maps `ParseError::UnknownFormat` through a bounded sniff
(`looks_like_foreign_subtitle_format`, at most 256 KiB and 400 lines, over
`subtitler::encoding::try_decode_for_detection`) that recognises a known family's
signature and returns `UnsupportedFormat`; anything else stays `InvalidFile`. The
sniff runs only after the parser has already failed, so it cannot take a file the
engine can read.

The second half was in the app. `rust_project_gateway.dart`'s
`previewTimelineCaptions` was the one throwing method in that file that did not
translate `rust.ProjectBridgeError` into `ProjectGatewayException`, and
`app_shell.dart::_importTimelineCaptions` ended in `catch (_)` with a fixed
sentence, so even a correct code arrived as "The selected caption file could not
be imported." Both are fixed; the shell now shows the engine's own sentence.

Evidence that the tests hold the behaviour: `reports_a_recognised_but_unsupported_subtitle_format`
fails with `Err(InvalidFile)` when the sniff is stubbed out, and
`a refused caption file says why it was refused` fails at
`apps/or_app/test/widget_test.dart:2638` when the shell arm is reverted. Flutter
suite 638 tests pass (one more than before), `flutter analyze` clean.

## The streaming export re-opened every noise-gate tail

`docs/specs/features/effects-audio/spec.md` R15 requires the streaming mixer to
keep gate state across blocks "so a hiss tail is not re-opened per block", and
`docs/specs/components/audio-mixer/spec.md` requires one gate per clip that keeps
state across render blocks. The preview path honoured it — `produce_audio` hoists
its `HashMap<String, NoiseGate>` outside the playback loop. The export path did
not: `write_export_audio_until` declared the map as its first statement, and the
writer calls that function once per video frame, so every 250 ms
(`AUDIO_BUFFER_FRAMES = 12_000`) block started each clip's gate from
`NoiseGate::default()`.

The audible effect is mechanical: an unstarted gate sets `gain = 1.0` and learns
`peak` from its block's own first envelope value, so a hiss tail arrives at
`ratio ≈ 1` → `openness = 1` → `target = 1.0` and is passed through untouched. The
first 250 ms after any block boundary was therefore ungated.

This only affects the streaming path, which the export takes when the estimated
audio cache would exceed `MAX_EXPORT_AUDIO_CACHE_BYTES` (1 GiB) — a long timeline,
not a small project. The cached path gates once over the whole clip before
splitting it into chunks, which is why the defect did not show in ordinary exports.

Fix: the map is hoisted to `export_program`, next to `audio_cursor` and mirroring
`produce_audio`, and `write_export_audio_until` takes `&mut HashMap<String,
NoiseGate>` plus a frame sink. The sink is not cosmetic — it is what lets the
regression test drive the real streaming mixer without an encoder.

Measured on the real mixer with a real decoded WAV (1 s: a 0.8-amplitude sine for
the first 9 600 frames, then ±0.004 hiss; 18 dB reduction; 30 mixer calls of 1 600
frames each):

| Run | Tail energy | Meaning |
|---|---|---|
| one map across all calls (fixed) | 0.0172 | gate holds the tail down |
| a fresh map per call (pre-fix shape) | 1.1507 | gate re-opens at unity |

Open energy for that tail is 1.152, so the pre-fix run passes the tail through at
essentially full level — the test's failure message is "the export re-opened the
hiss tail: 1.1507347226142883 against 1.152 open". The 67× difference is the
evidence that the map's lifetime is what carries the behaviour.

The negative control is a real one this time: my first attempt cleared the
caller's map inside the function, which broke both runs and produced two identical
numbers — a control that cannot distinguish the two shapes proves nothing. The
control that counts declares a function-local map, exactly the pre-fix shape.

Specs updated: R15 gained the "the gate map belongs to the export, not to a block"
sentence and AC11; `docs/specs/components/audio-mixer/spec.md` gained R11, the
matching invariant and AC9. Both name the same test.

## What this page does not establish

- No Windows run: the host answered ping at 3.4-14.5 ms all session but had SSH
  and RDP closed, so every Windows number and every Windows-only path is BLOCKED,
  not passed.
- No Debian real-device audio: that host has no output device, so the gate fix is
  verified through the mixer and the export path, not through speakers.
- The caption sniff recognises families by signature. A malformed file that
  happens to carry one of those signatures is reported as unsupported rather than
  invalid; that is the intended trade, since the parser has already refused it.
