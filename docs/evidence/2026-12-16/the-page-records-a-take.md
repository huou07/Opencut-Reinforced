# The page records a take

Date: 2026-12-16. Host: the Debian development host (Linux x86_64, Xvfb `:99`).
Code: `a980e0f6` ('Let the page record a voice take'), on top of `86bcda44`.
This receipt records recording one take with the browser microphone, the host
staging and importing it, its placement on the timeline, and the limits that remain.

Commit `a980e0f6` keeps the host as the only writer while a browser take comes from
the microphone. `apps/or_app/lib/production/record_voice_dialog_web.dart` is a browser
MediaRecorder dialog selected behind a conditional import in
`apps/or_app/lib/production/audio_tool_flows.dart`; the stub
`apps/or_app/lib/production/record_voice_dialog_web_stub.dart` keeps the native build
compiling. The browser dialog lists the codec candidates
`audio/webm;codecs=opus`, `audio/webm`, `audio/ogg;codecs=opus`, `audio/ogg`,
`audio/mp4;codecs=mp4a.40.2` and `audio/mp4`, lets the browser choose the first one
it supports, requests the microphone with `getUserMedia`, records a take, offers
Play, refuses to close while recording, and returns a `VoiceRecording` with bytes,
file name, and duration instead of a file path. The page never writes a file and
never imports `dart:io` for recording.

`POST /api/media/upload?stage=1` in `crates/or_web/src/server.rs` receives the body,
writes it into `<project dir>/imports/`, and returns `{succeeded, source}` without
importing it. `RemoteProjectGateway.stageUploadedMedia` in
`apps/or_app/lib/project/remote_project_gateway.dart` posts the bytes through
`RemoteUploadTransport.postBytes`; the audio flow then calls
`gateway.importMedia(session, current, take.path)` and the ordinary
`VoiceoverApplier.apply` path adds one audio clip to a new audio track (captions
off). Desktop capture continues to use `RecordVoiceDialog` and the same audio flow.
The desktop-only **Save as sample** action is not offered by the browser dialog.

The media-duration repair is in `RemoteProjectGateway._mediaItem`: it now fills
`containerDuration` and `firstAudioDuration` from the host metadata, with
`_rationalTime` mapping the rational numerator and `int` denominator into
`ProjectRationalTime`. `mediaPlacementMs` therefore receives the measured 2,340 ms
for the browser take instead of measuring from half the recorder duration. The first
run refused `timeline.clip.insert` with HTTP 409
`TIMELINE_SOURCE_RANGE_OUTSIDE_MEDIA` (`a clip cannot use more of its source than the
source has`): the browser dialog had recorded 2,444 ms while the media probe measured
2.340 s. The failure is in `/tmp/or-ui-record.log` and `/tmp/or-ui-record-debug.log`.

## Browser run

The probe used real Flutter semantics and the ordinary **Audio tools → Record
voice…** flow in Playwright Chromium; the browser launch used
`--use-fake-device-for-media-stream` and `--use-fake-ui-for-media-stream`, so the
MediaRecorder/transport/placement path was exercised with Chromium's synthetic audio
input rather than physical microphone hardware.

- The first browser run used `/home/huou07/or-demo/record-ui-test.orproj` (`Record UI
  Test`). The page created the audio track, imported the take, then received 409
  `TIMELINE_SOURCE_RANGE_OUTSIDE_MEDIA`; the project showed a track with zero clips.
  The imported source
  `/home/huou07/or-demo/imports/browser-voice-1797432390109.webm` measured 32,272
  bytes, WebM/Opus 48 kHz mono, duration 117/50 (2.34 s), while the recorder
  reported 2,444 ms.
- After the repair, the successful run used host PID `2144528` and project
  `/home/huou07/or-demo/record-ui-test3.orproj` (`Record UI Test 3`, host project id
  `e8e2a44c-eab0-48d6-8ff8-3259f7d90cce`, instance
  `dbb0a367-45e2-4ccc-8695-715a6a0a1dab`, revision 0). `/tmp/or-ui-record3.log`
  records: the dialog offered **Record voice**, the description `Records one take
  from the browser microphone. The take is uploaded to the host and imported as
  ordinary audio.`, `Duration 00:02`, **Start recording**, **Play**, **Cancel** and
  **Add to timeline**. After 2 s the page pressed **Play**, then **Add to timeline**
  and the dialog closed. `/tmp/or-ui-record3.log` also records:

- `timeline.track.add` (revision 0 to 1, audio track
  `cbe8dbc1-33a5-477e-91c7-0e74f25b97ba`);
- media import of
  `/home/huou07/or-demo/imports/browser-voice-1797434658581.webm` returned `succeeded`
  (revision 1 to 2);
- `timeline.clip.insert` (revision 2 to 3) used media
  `2a7ab875-137e-4a52-8ce6-26e2c2b73373`, clip
  `c5819775-b994-4c1b-ba83-480ceeecfc7e`, timeline start 0, source duration 117/50;
  `/api/save` returned 200 `{project_revision: 3, status: "saved"}`, and the final
  `/api/session` was clean at revision 3.
- The media query showed file size 31,640 bytes, WebM/Opus 48 kHz mono, duration
  117/50 (2.34 s). The only failed HTTP request was the expected 409
  `/api/preview/frame` (`WEB_PREVIEW_NOT_READY`); the page emitted no `pageerror`.

## Code and test checks

The server integration test `a_staged_upload_answers_the_host_path_without_importing`
in `crates/or_web/tests/server.rs` verifies the `stage=1` route writes the bytes
and returns their host path without calling the media importer. Targeted Flutter tests
`test/remote_media_page_test.dart` and `test/remote_media_upload_test.dart` passed 21
tests, including the rational-time and media-placement cases. The rewrite of the
literal CRLF pairs in the server test to `\r\n` source escapes left behavior unchanged;
`cargo fmt --check`, `cargo clippy` and the targeted Rust tests passed.

The clean-tree gate on `a980e0f6` passed every selected lane:
`PROJECT_ACCEPTANCE=PASS` with seven UNVERIFIED lanes (or_render, or_audio, or_ai,
or_whisper_provider, platform-verification, release-gate, packaging). Log
`/tmp/or-acceptance-record.log`, report `.hub/gate-report.json`. Selected-lane details:
repository hygiene 2,108 tracked files; Rust fmt, clippy and tests; media probes;
performance budget; Dart formatting 444 files with 0 changed; Dart analysis clean;
Flutter widget tests; bounded Linux UI preflight 1 test passed in 8 s; pinned secret
scan (3,151 commits).

## Final rebuild and smoke

After the gate, the Linux and Web builds were rebuilt from `a980e0f6`: Web built in
22.8 s, and `scripts/stage_web_bundle.sh` staged 43 M beside the Linux binary. The final
host is PID `2205997`, launched at 23:11:51 and ready at 23:12:40, serving OpenCut
Reinforced Showcase (project id `ef0f79b0-54f4-4cec-8860-3f210c7663ef`, instance
`4d13da12-6991-4327-b4ea-7434998b2a82`, revision 169, clean). Staged and served
`main.dart.js` are 4,527,309 bytes with SHA-1
`4e59d2913456cf337544f3c4bb6cd4c6fcb44600`; the bundle binary SHA-256 is
`483f42218160e395e66c5d8ad0366744055b496375cc04316e47f38d4d3deac9`. The final Web
smoke at `/tmp/or-smoke-record-final.log` found 449 semantics nodes, the
`6 tracks · 123 clips` label, no page errors, and only the expected `409` on
`/api/preview/frame`; the screenshot is `/tmp/or-smoke-record-final.png`.

## Limits and what remains

The browser dialog adds one take to the timeline. **Save as sample** (the library of
recorded voice samples used for personal voices) remains desktop-only, and the Web
dialog does not offer a voice clone from a recording. Cloud TTS providers,
export/caption dialog semantics and a non-empty composition UI remain outside or
unverified; the Assistant model picker was verified on 2026-12-16 and PNG-sequence
ZIP download on 2026-12-17 (see the browser receipt and the sequence receipt). The
recording run used
Chromium's synthetic media stream and measured WebM/Opus at 48 kHz mono; other
browsers, physical microphones and human listening were not tested, and no hosted CI
or non-Debian platform was exercised.
