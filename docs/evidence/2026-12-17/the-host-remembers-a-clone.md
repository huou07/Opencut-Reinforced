# The host remembers a cloned voice

Date: 2026-12-17. Host: the Debian development host (Linux x86_64, Xvfb `:99`).
Code: `0e2ddd59` ('Remember cloned voices across local engine restarts'), on top
of `6dfa5a39`. The working tree was clean at the gate.

Commit `0e2ddd59` keeps a successfully enrolled local reference clip on the host
and returns it to the engine when the voice list is read after an engine restart.
No Dart file changed: the page already reads `/api/tts/voices`.

## What changed

`crates/or_web/src/tts.rs` splits the old fetch into `local_voices_raw` and a
`local_voices` wrapper. The wrapper reads the current engine id from
`local_engine_manager().engine`, calls `restore_stored_voice_clones`, and refetches
when that call re-enrolled anything. `stored_clone_root(engine)` is
`app_support_root()/tts/voice-clones/<engine>`; `stored_clone_key(engine, id)` is a
stable FNV-1a 64-bit hash of engine and id. `store_voice_clone` writes
`reference.json` and `reference.bin`; `stored_voice_clones` reads them back. A
stored clone whose id or name is absent from the engine list is posted to `/v1/voices`
through the extracted `local_voice_enroll_post`; the multipart builder is shared
with `local_voice_enroll`, which now writes the store only after the engine accepts
the new voice. No new engine route, no new crate, no store in the project file.

## Evidence on the host

- Reference clip `/home/huou07/.local/share/opencut-reinforced/voiceover/1797419777689/line-1.wav`
  (307,244 bytes) was enrolled with `POST /api/tts/voices/enroll?engine=vieneu&name=Persist%20Test&filename=line-1.wav&denoise=true`
  on host PID 2440507 (built from the code before the final comment edit). The reply
  was HTTP 200 `{"id":"Persist Test","name":"Persist Test"}`. The host wrote
  `/home/huou07/.local/share/io.github.huou07.or_app/tts/voice-clones/vieneu/e46ac38e7c7833d3/reference.bin`
  (307,244 bytes) and `reference.json` (82 bytes). `/api/tts/voices` returned 166
  voices, 26 local, including `Local · Persist Test`.
- The engine was stopped and restarted from the panel's API. The new engine loaded
  25 presets. The first `/api/tts/voices` after restart returned HTTP 200 in 2.93 s
  with the same 26 local voices including `Local · Persist Test`. The engine log
  recorded `Added voice 'Persist Test'` and the host's second `POST /v1/voices`,
  proving the host had re-enroled the stored clip.
- `POST /api/tts/preview` with `Local · Persist Test` returned HTTP 200 and a
  222,764-byte WAV; ffprobe reported 2.32 s. After the restart, the browser probe
  opened **Generate voiceover**; the installed-voice menu included
  `Local · Persist Test (vi_VN)` with no page errors (logs
  `/tmp/or-ui-persist-view.log` and `/tmp/or-ui-persist-list.log`, screenshot
  `/tmp/or-ui-persist-list.png`). The engine log warned that the 2.8 s reference is
  shorter than the recommended 3-8 s, which does not affect the enrolment proof.
- Cleanup: engine stopped, the Persist Test store directory removed, the store left
  empty, and the Showcase project returned to revision 169 clean. A restart of the
  host process itself was not separately exercised; the restart above was the engine
  process inside the same host.

## Gate, final host and limits

The clean-tree gate at `0e2ddd59` passed every selected lane:
`PROJECT_ACCEPTANCE=PASS` with seven UNVERIFIED hosted-CI lanes (or_render,
or_audio, or_ai, or_whisper_provider, platform-verification, release-gate,
packaging). Repository hygiene (2 110 tracked files), Rust fmt/clippy/tests, media
probes, performance budget, Dart formatting (444 files, 0 changed), Dart analysis,
Flutter widget tests, bounded Linux UI preflight, and the pinned secret scan passed
(log `/tmp/or-acceptance-clonepersist.log`).

After the gate, Linux and Web were rebuilt from `0e2ddd59`. Final host PID 2489313
serves OpenCut Reinforced Showcase (project id `ef0f79b0-54f4-4cec-8860-3f210c7663ef`,
instance `87d20d99-2544-47ec-b45d-9d39d222602d`, revision 169 clean). Staged and
served `main.dart.js` matched at SHA-1
`91c0250f79892f02f3e7fbd52ef0db7bb97888ed`. The final page smoke saw 449 semantics
nodes, the `6 tracks · 123 clips` label, no page errors, and only the expected 409 on
`/api/preview/frame` (log `/tmp/or-smoke-clonepersist-final.log`, screenshot
`/tmp/or-final-smoke.png`). The engine was left stopped and the test store empty.

Limits: the host does not restart its own engine automatically; the page must still
start the engine, and the host re-enrols the stored clip on the first voice-list read
after that. Downloading a fresh engine and starting the custom server were not
exercised for this increment. Only the loopback API and browser voice-list evidence
is claimed; no hosted CI or non-Debian platform is claimed.
