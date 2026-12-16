# The host owns the local speech engine

Date: 2026-12-16. Host: the Debian development host (Linux x86_64, Xvfb `:99`).
Code: `452aa3b1` ('Let the host start and stop local speech engines'). Working
tree at that commit was clean for the gate; this receipt records the engine
controls on the page and the limits that remain.

Commit `452aa3b1` gives the Web page the local speech-engine lifecycle without
giving it a process or a host path. It adds no Cargo dependency: `/api/tts/engines`
(GET) and `/api/tts/engine/install|start|stop` (POST) are served by
`crates/or_web/src/{tts,server}.rs`. The host knows the two catalog entries
(VieNeu-TTS and a custom OpenAI-compatible server), opens the engine under
`/home/huou07/.local/share/io.github.huou07.or_app/tts/<id>`, can clone and
`uv sync` an installable engine, starts it with `uv run python apps/openai_speech.py`
or a custom command, owns only the process it started, streams its last 24 log
lines, and stops its process group. The VieNeu child gets the measured
`VIENEU_BACKEND=onnx`, `VIENEU_DEVICE=cpu`, `VIENEU_PRECISION=fp32`,
`HOST=127.0.0.1`, `PORT=8000`. `apps/or_app/lib/project/local_tts_engine_gateway.dart`
is the Dart seam and `RemoteProjectGateway` implements it; `voiceover_dialog.dart`
puts a **Local speech engine** panel under Installed voices with Refresh,
Download and install, Start server, Stop server, the custom start command and the
log. Local voices continue through `/api/tts/voices` and the installed-voice picker.

On the final host, before any test, `/api/tts/engines` returned the two engines
stopped and `installed: true` for VieNeu. The fresh run log
`/tmp/or-host-engine-final-api.log` records:

- `POST /api/tts/engine/start` for VieNeu returned HTTP 200 in 0.001420 s with
  `owned: true`, `running: true`, `starting: true`; its `/health` answered after
  at most 10 s, and `/api/tts/voices` then returned 165 voices, 25 of them
  `Local · ` voices (sample: `Local · Adam bựa`, `Local · Trúc Ly`,
  `Local · Thiện Minh`).
- `POST /api/tts/engine/install` for the already-installed VieNeu returned the
  engine list with HTTP 200. Installing the custom engine returned HTTP 400,
  `LOCAL_ENGINE_NOT_INSTALLABLE`, `this engine is started from a command and
  cannot be downloaded`.
- `POST /api/tts/engine/stop` returned HTTP 200 in 0.302496 s; afterward both
  engines reported `running: false, healthy: false, owned: false`.

The earlier browser run on the same engine-control code drove the real page. It
opened the Generate voiceover dialog on the Engine UI Test project, found the
Local speech engine panel and installed-voice picker, started the host engine from
the panel, watched it become healthy, generated two local-voice lines through the
host, and saved the resulting Engine UI Test project at revision 4 with an audio
track and a caption track. The start/stop probe measured healthy after 8 s and
stopped after 1 s; the generation probe recorded the default installed voice
`Local · Adam bựa (vi_VN)` and the dialog closing after 4 s. The evidence images
are `/tmp/or-ui-engine-panel.png` and `/tmp/or-ui-engine-local.png`. Those browser
runs were made before the final typo-only correction and rebuild; the clean-tree
gate and the final-host API start/stop above were run at commit `452aa3b1`. The
earlier API start/stop run is in `/tmp/or-host-engine-api.log`. This receipt does not claim a fresh engine download
or a custom-server start through the page: the installed check and the custom
install refusal were exercised here, and the existing installed engine was what
the browser started and spoke through.

The clean-tree gate at `452aa3b1` passed every selected lane (`PROJECT_ACCEPTANCE=PASS
with 7 UNVERIFIED lane(s)`, log `/tmp/or-acceptance-engine.log`; repository hygiene
2,103 tracked files, Rust fmt/clippy/tests, media probes, performance budget, Dart
format/analyze, Flutter widget tests, bounded Linux UI preflight, pinned secret scan).
The seven caveats are or_render, or_audio, or_ai, or_whisper_provider,
platform-verification, release-gate and packaging. Unit evidence in the change:
`cargo test -p or_web --lib --locked` passed 15 tests, including the engine catalog
and request-id test; `flutter analyze --no-pub` found no issues. The full Flutter
suite on the engine-change tree passed 1,544 tests with 6 skipped
(`/tmp/or-test-flutter-engine.log`). Earlier browser observations at `e2582901`
that the 25 local voices work are recorded in
[the local-voice receipt](./the-local-voice-reaches-the-page.md).

The final host was built from `452aa3b1`, launched from the staged bundle at
19:37 with PID `2025791` and `OR_OPEN_PROJECT=/home/huou07/or-demo/showcase.orproj`.
`/api/session` reported OpenCut Reinforced Showcase
`ef0f79b0-54f4-4cec-8860-3f210c7663ef`, instance
`15b35190-47c0-48a3-b9e9-a94feebdf7e0`, revision 169, clean. The staged served
`main.dart.js` is 4,509,755 bytes with SHA-1
`c232e02817d68fb684bffbbebcae045127367a24`, the same SHA-1 as the standalone Web
build. A final page smoke after that restart saw 449 semantics nodes, the
`6 tracks · 123 clips` label, no page errors and only the expected `409` preview
response over `/api/preview/frame`; log `/tmp/or-smoke-engine-final.log`. The
engine was returned to stopped before this receipt was written.

What remained outside the page at `452aa3b1`: cloud voice providers and audio
recording were still desktop actions; voice cloning/enrolment is now on the page.
The later commits `2f6065e7` and `0e2ddd59` add browser enrolment of a reference
clip through the host engine panel, host-side storage and automatic re-enrol after
an engine restart (see [the voice-enrolment receipt](./the-page-enrols-a-voice.md)
and [the clone-persistence receipt](../2026-12-17/the-host-remembers-a-clone.md)).
The later `a980e0f6` commit adds browser audio recording through the host-staged
upload (see [the recording receipt](./the-page-records-a-take.md)). The desktop
dialog's **Save as sample** library action is not on the page. Installing a fresh
engine through the page and the custom-server start button were not exercised here. No
hosted CI, non-Debian platform or human listening review was performed.
