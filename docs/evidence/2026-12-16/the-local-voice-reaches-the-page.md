# The local voice reaches the page

Date: 2026-12-16. Host: the Debian development host. Code: `e2582901`
('Let the browser speak through the host local voice engine'), followed the same day
by `452aa3b1` (host-owned engine controls; see
[the local-engine receipt](./the-host-owns-the-local-engine.md)). A clean-tree
acceptance gate at that commit returned
`PROJECT_ACCEPTANCE=PASS with 7 UNVERIFIED lane(s)` (log
`/tmp/or-acceptance-localtts.log`); the seven were or_render, or_audio, or_ai,
or_whisper_provider, platform-verification, release-gate and packaging. The
final host after the commit was PID `1914763`, launched at 17:27 with
`OR_OPEN_PROJECT=/home/huou07/or-demo/showcase.orproj`; `/api/session` reported
project `ef0f79b0-54f4-4cec-8860-3f210c7663ef`, instance
`0812ea84-9e30-4d11-b8e6-fb0ee9958a3b`, revision 169, clean. The staged served
`main.dart.js` SHA-1 is `ad2d8e8e26b2c6f1ecbea993c6cd83dfe9b6f394` (also in the
bundle's `data/web`). Classes: `VERIFIED_BEHAVIORAL` for host states, API
responses, page interactions and file reads; `VERIFIED_VISUAL` for OCR'd
screenshots; `VERIFIED_SOURCE` for tests/lints; `UNVERIFIED` for lanes not run on
this host.

The local speech engine was already running on `127.0.0.1:8000` (VieNeu-TTS server, ONNX CPU, PID 1113943; `/health` reported `status: ok`, backend `onnx`, sample rate 48000, max streams 1, active 0, waiting 0; its `/v1/voices` returned 25 Vietnamese voices). `crates/or_web/Cargo.toml` had no HTTP client crate, so `crates/or_web/src/tts.rs` gained a std `TcpStream` client (`local_request`, chunked `read_chunked`), merged the local engine's voices into `/api/tts/voices`, and routed local-prefixed voices in `/api/tts/synthesize` and `/api/tts/preview` to `POST /v1/audio/speech`. Voice display names carry the `Local · ` prefix and `vi_VN` locale; `Local · Ngọc Huyền` and `Local · Adam bựa` were present. System espeak-ng voices remained available, so the final host returned 165 voices (25 local + 140 system). There was no system-voice fallback when a local voice failed; errors return their own HTTP status/message.

The first live local synthesis returned impossible durations (44,739,242ms and 89,478,734ms for a 2.16s file). The server writes a streaming WAV whose RIFF and `data` sizes are `0xFFFFFFFF`; the initial `wav_duration_ms` trusted that value. A `normalize_wav_header` step now patches `RIFF` and `data` sizes from the bytes present in local host audio, and duration clamps to the bytes present. After the fix: line 1 2,080ms (199,724 bytes), line 2 1,280ms (238,124 bytes); a preview was an 84,524-byte RIFF/WAVE 16-bit mono 48kHz file. The system `en-us` path still produced its own WAV through espeak-ng.

The page path was exercised at code `e2582901`: on a fresh `TTS Local Web Test` project the Audio → Generate voiceover dialog showed the installed-voice picker reading `Voice
Local · Adam bựa (vi_VN)` (screenshot/OCR evidence `/tmp/or-ui-tts-local-probe.log`). A two-line script (`Xin chào, đây là giọng địa phương.` / `Câu thứ hai được đọc bằng máy ngay trên máy.`) generated; the dialog closed after 4s, and the ordinary host save path recorded revision 6. The host media query returned the two WAV media under `~/.local/share/opencut-reinforced/voiceover/`; the generated page state showed one audio track with 2 clips and one caption track with 2 clips. A later clean-host rerun on the final host reached revision 12 with a second audio/caption pair; that rerun was discarded without saving, while the revision-6 project `/home/huou07/or-demo/tts-local-web-test.orproj` remained on disk. The final host was returned to the showcase at revision 169 (instance `0812ea84-9e30-4d11-b8e6-fb0ee9958a3b`). A final page smoke after that restart saw 449 semantics nodes, the `6 tracks · 123 clips` label, no page errors and only the expected `409` preview-frame response; log `/tmp/or-smoke-tts-final.log`.

`flutter analyze --no-pub` passed. `cargo test -p or_web --lib --locked` passed 14 tests including streaming-WAV size and local-voice prefix cases; `cargo clippy` exited 0. The full acceptance gate at `e2582901` passed every selected lane (repository hygiene 2101 files, Rust fmt/clippy/tests, media probes, performance budget, Dart format/analyze, Flutter widget tests, bounded Linux UI preflight, pinned secret scan) with the seven hosted-lane caveats above. Current-tree evidence is in commit `e2582901` with docs updated in a follow-up commit.

What remained outside the page at `e2582901`: installing/starting/stopping a local engine, custom-server fields, voice cloning, cloud voice providers and recording were still desktop-only; the page exposed engine voices only when an already-running local server answered. The later `452aa3b1` follow-up gives the host the engine lifecycle (install/start/stop, custom start command and log), `2f6065e7` adds browser enrolment of a reference clip as a cloned voice through the running host engine, and `a980e0f6` adds browser recording through the host-staged upload (see [the local-engine receipt](./the-host-owns-the-local-engine.md), [the voice-enrolment receipt](./the-page-enrols-a-voice.md) and [the recording receipt](./the-page-records-a-take.md)). Cloud voice providers still remain outside the page. No hosted CI or non-Debian platform was exercised here; the server itself was not started by the page in this run. No claim is made for those lanes or for a browser-only local server lifecycle.
