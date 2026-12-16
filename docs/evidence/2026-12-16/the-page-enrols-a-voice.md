# The page enrols a voice and narrates with it

Date: 2026-12-16. Host: the Debian development host (Linux x86_64, Xvfb `:99`).
Code: `2f6065e7` ('Let the page enrol a cloned local voice'), on top of
`8eaef353`. This receipt records browser enrolment of a reference clip as a local
cloned voice, the running host it was demonstrated on, and the limits that remain.

Commit `2f6065e7` carries a browser-chosen reference clip to the host engine
without giving the page `dart:io` or a host path. `crates/or_web/src/server.rs`
accepts `POST /api/tts/voices/enroll?engine=…&name=…&filename=…&denoise=…` on the
same raw-upload branch as media import and reads the body bytes;
`tts::local_voice_enroll` in `crates/or_web/src/tts.rs` validates the engine id,
plain name and non-empty clip, safe-filters the filename, posts multipart
`POST /v1/voices` to the loopback engine declaring the clip's real type (MP3,
FLAC, OGG, M4A or WAV), and returns `{id, name}`. The response does not carry a
host path.

On the page, `apps/or_app/lib/project/local_tts_engine_gateway.dart` adds
`LocalTtsEngineGateway.enrollLocalTtsVoice`, implemented by
`RemoteProjectGateway` with the raw-byte `RemoteUploadTransport.postBytes` call.
`apps/or_app/lib/production/voiceover_dialog.dart` adds the browser file picker
(`apps/or_app/lib/support/browser_file_picker_web.dart`), the rights acknowledgement
and a **Clone a voice** section under the Local speech engine panel: a name field,
**Choose clip…**, **Enrol voice**, error/notice text, and a refresh of the installed
voice picker that selects the new `Local · ` voice. The desktop local cloning
controls are unchanged.

Host API evidence, on host PID `2073605` (staged Linux/Web build of the feature
tree; the browser run predates the whitespace-only Dart format in the commit; the
acceptance gate below ran on the clean commit):

- `/tmp/or-clone-api.log`: after `POST /api/tts/engine/start` for `vieneu`, the
  engine became healthy in 10–11 s and at that point `/api/tts/voices` returned 165
  voices (25 `Local · ` + 140 system). `/tmp/or-clone-api-enroll.log`: `POST
  /api/tts/voices/enroll` for `Demo Clone` with the 3.2 s clip returned HTTP 200
  `{"id":"Demo Clone","name":"Demo Clone"}` in 14.935 s; the voice list then held
  166 voices, 26 local, including `Local · Demo Clone`; a synthesis request for
  `Local · Demo Clone` returned HTTP 200 in 1.804 s (line 1 duration 2,720 ms,
  output directory `/home/huou07/.local/share/opencut-reinforced/voiceover/1797429699549/`).
- The reference clip was `/home/huou07/.local/share/opencut-reinforced/voiceover/1797419777689/line-1.wav`
  (ffprobe 3.20 s); the engine logged `Reference audio is only 2.8 s; cloning
  quality may degrade (3–8 s of clean speech recommended)` and still enrolled it.
  No human listening review was performed.

Browser evidence, via Playwright/Chromium on `http://127.0.0.1:8737/`
(`/tmp/or-ui-clone-open.log`, `/tmp/or-ui-clone-enroll.log`,
`/tmp/or-ui-clone-enrolled.png`, `/tmp/or-ui-clone-generated.png`):

- A fresh host project `Clone UI Test` (`/home/huou07/or-demo/clone-ui-test.orproj`,
  project `479546ab-b6af-4d37-9cb8-07310d4d7008`, instance
  `028cc017-1d67-4dbb-8a13-088cd2619872`, revision 0) was created through
  `/api/projects/create`; `Clone UI Test` was the active session.
- The real page opened **Audio tools → Generate voiceover**. Its Local speech
  engine panel exposed the clone controls; the probe found one `Voice name`
  field, one `Choose clip…` button, the `I have the right to use this voice and
  clip.` checkbox (false before the click, true after), and `Enrol voice`.
- A Chromium file chooser supplied the same reference clip; the page showed the
  filename. **Enrol voice** returned; within the first one-second poll the
  host's `/api/tts/voices` held `Local · Clone UI Voice` and the page showed
  `Enrolled Clone UI Voice. It is ready in the installed-voice list.`. The
  installed-voice button then read `Voice / Local · Clone UI Voice (vi_VN)`, and
  the voice list had 27 local voices.
- With that selected voice, a one-line script generated; the dialog closed after
  3 s and the session became revision 4 dirty. `timeline.tracks` showed one
  audio track with one 3.12 s clip and one caption track with the line
  `Xin chào, đây là giọng nhân bản trên trình duyệt.`; the imported media was
  `/home/huou07/.local/share/opencut-reinforced/voiceover/1797429867474/line-1.wav`
  (299,564 bytes, PCM s16le, 48 kHz, mono). `POST /api/save` returned
  `{"project_revision":4,"status":"saved"}` and the session was clean at
  revision 4. The only failed HTTP response was the expected `409` on
  `/api/preview/frame`; the page produced no `pageerror`.
- Cleanup: `/tmp/or-clone-final-api.log` records `POST /api/tts/engine/stop`
  HTTP 200, after which both engines reported `running: false, healthy: false,
  owned: false`; `/api/close` returned `{"closed":true}`; `/api/projects/open`
  restored OpenCut Reinforced Showcase (`f252987a-7f24-40ca-a8c8-47bd98482973`
  instance, revision 169, clean). The probe project is saved at revision 4 for
  inspection.

The clean-tree gate at `2f6065e7` passed every selected lane:
`PROJECT_ACCEPTANCE=PASS` with seven UNVERIFIED lanes (or_render, or_audio,
or_ai, or_whisper_provider, platform-verification, release-gate, packaging).
Log `/tmp/or-acceptance-clone.log`, report `.hub/gate-report.json`. Selected-lane
details: repository hygiene 2,104 tracked files; Rust fmt, clippy and tests;
media probes; performance budget; Dart formatting 441 files with 0 changed; Dart
analysis clean; Flutter widget tests; bounded Linux UI preflight 1 test passed in
8 s; pinned secret scan (3,149 commits). Unit evidence in the change:
`cargo test -p or_web --lib --locked` passed including the reference
content-type/filename helper test; `flutter analyze --no-pub` was clean; the
targeted `voiceover_dialog_source_test.dart` and `voiceover_dialog_helpers_test.dart`
lanes passed 3 tests.

Limits and what remains
- The page enrolment needs an already running, healthy host engine. This run did
  not exercise a fresh engine download through the page or starting the custom
  engine; both were limits also recorded for `452aa3b1`.
- The loopback engine keeps enrolled voices in process memory. Stopping or
  restarting it forgets every clone; the page did not persist the reference clip
  or re-enrol it at `2f6065e7`. The later commit `0e2ddd59` adds a host voice
  reference store and automatic re-enrol when the voice list is read after a
  restart (see [the clone-persistence receipt](../2026-12-17/the-host-remembers-a-clone.md)).
- Cloud voice providers, export/caption dialog semantics and a non-empty composition
  UI remain outside or unverified as recorded in the pages above. Audio recording was
  still outside at `2f6065e7`; the later `a980e0f6` adds browser recording (see
  [the recording receipt](./the-page-records-a-take.md)). The Assistant model picker
  was verified on 2026-12-16 and PNG-sequence ZIP download on 2026-12-17 (see the
  browser receipt's addendum and the sequence receipt). No hosted CI, non-Debian
  platform or human listening review was performed.

See [the local-engine receipt](./the-host-owns-the-local-engine.md),
[the local-voice receipt](./the-local-voice-reaches-the-page.md) and
[the browser receipt](./the-browser-owns-the-project.md).
