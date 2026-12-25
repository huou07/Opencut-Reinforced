# The browser owns the project and uses the host's tools

Date: 2026-12-16. Host: the Debian development host (Linux x86_64, Xvfb `:99`
for the desktop window). Code: `95c881cd` (project ownership, the shared live
project handle, the host Assistant/TTS/Whisper services and host action routes)
through `d3b03f86` (the Assistant reconnect increment). The host for this receipt
was PID `1800175`, launched at 16:32 from the staged Linux bundle. Later same-day
commits add installed local-engine voices (`e2582901`), host-owned engine controls
(`452aa3b1`), browser voice enrolment (`2f6065e7`) and browser recording
(`a980e0f6`; see [the recording receipt](./the-page-records-a-take.md)). See
[the local-voice receipt](./the-local-voice-reaches-the-page.md),
[the local-engine receipt](./the-host-owns-the-local-engine.md) and
[the voice-enrolment receipt](./the-page-enrols-a-voice.md). The page for this
receipt was served at `http://127.0.0.1:8737/`. Staged `main.dart.js` for this
receipt: 4,498,091 bytes, SHA-1
`ad2d8e8e26b2c6f1ecbea993c6cd83dfe9b6f394`, matching the release web build and the
bundle's `data/web/main.dart.js`.

This receipt records real page and desktop-window interactions plus the
resulting canonical host state. Classes used here: `VERIFIED_BEHAVIORAL` for
observed interaction and state, `VERIFIED_VISUAL` for named screenshots read by
OCR, `VERIFIED_SOURCE` for test/lint lanes, and explicit `UNVERIFIED` or missing
page features. A screenshot or a widget lane is not promoted to a journey.
This is one Debian host; nothing here is a claim about macOS or Windows.

## Final host and smoke

```
$ curl -s http://127.0.0.1:8737/api/session
{"dirty":false,"name":"OpenCut Reinforced Showcase",
 "path":"/home/huou07/or-demo/showcase.orproj",
 "project_id":"ef0f79b0-54f4-4cec-8860-3f210c7663ef",
 "project_instance_id":"1f73a039-d238-4f2e-a76a-2e0a4947cae7",
 "project_revision":169,"query_id":"project.summary","schema_version":1}
```

The final smoke (`/tmp/or-final-smoke.js`, log `/tmp/or-final4-smoke.log`) read
449 `flt-semantics` nodes. The labels contained the project name and the real
timeline line `6 tracks · 123 clips` (the scanner's regex counts nested repeats of
the text as 7). There were no page errors and no response at or above 400 in this
run. Earlier runs could see the expected
`409 /api/preview/frame?numerator=0&denominator=1&max_width=1920` while a frame was
still unpublished. The host was restarted from the final bundle at 16:32 after PID
1723358 was stopped; it was serving by 16:33.

Local gates and acceptance at `d3b03f86`: `cargo fmt --all -- --check`,
`cargo clippy --workspace --all-targets --locked -- -D warnings`,
`cargo test -p or_ipc -p or_app_bridge -p or_web --locked` (with the FFmpeg
8.1.3/gpl codec libraries on `LD_LIBRARY_PATH`), `flutter analyze --no-pub`,
`flutter test --no-pub --concurrency=8` and `bash scripts/check-repo.sh`
(2,101 files) all passed. `scripts/acceptance.sh` returned
`PROJECT_ACCEPTANCE=PASS` at 16:43 with seven UNVERIFIED hosted-CI/owner lanes (log
`/tmp/or-acceptance-reconnect.log`). The previous acceptance at `f246c52c` passed
at 16:10 with 1,544 tests; the run at `776412b5` passed at 15:27 with 1,543 tests;
its first run at `2b885f3d` failed only Dart formatting after the two files were
formatted in `776412b5`. The dated 2026-12-15 result at `b4c09c65` remains in git
history.

## Project ownership, creation and recents

The page now starts and runs the host server without a desktop window hosting
an open project. With `OR_OPEN_PROJECT` absent the server came up at Home;
`/api/session` returned null project fields, `GET /api/projects` returned an
empty list, and a project created from the page's own New Project path became
the host's active project and then `/api/close` returned it to Home. The same
run also opened the desktop project from the page.

The page's own lifecycle was exercised at the final and preceding builds:

| Interaction | Result |
|---|---|
| New Project from the window's page (the dialog asks for a name and frame rate) | a real `.orproj` was created by `/api/projects/create`; the page moved to its editor and `/api/session` reported its path, id and instance |
| Close a clean/saved project | `/api/close` returned the page to Home with null session; the file stayed on disk and a recent row could reopen it |
| Save As from the page (`Ctrl+Shift+S`, and the `Save Project As…` command) | the host copied the project to the chosen path; the page switched to the copy (`assistant-web-saveas2.orproj` in the test) and the new file existed |
| Reopen after a page reload | the host's active project was recovered from `/api/session`; the page's `HostSessionStore` starts a tab for that path |
| Recent list | `localStorage` under `or.recent-projects.v1` recorded the opened project; after closing to Home the Recent Projects row was present and clicking it opened the showcase again |

The stale-dirty defect found on the way is fixed: the page had cached the first
`/api/session` result, so a clean save followed by an edit could close without
asking. Project summaries now refresh before the close decision, while internal
command replies use a snapshot built from the already-known session fields (so
a save still reports the revision it produced, not an extra `/api/session`
round trip).

The page and window attach to the same live host handle. On the 13:15 build
the desktop window opened the Web-created `otio-ui-test.orproj` from its own
File → Open dialog and landed on the same `project_instance_id`
(`0d741fe4-8065-4af7-b506-34c022f7a341`). The desktop added a marker labelled
`Desktop edit` (revision 3 → 4); the page then added `Web edit` (revision 4 →
5), queried both markers, and saved from the page. The desktop showed the new
marker on its open project. The desktop window's open operation reused the
same host handle; the Web-created project did not get a second project file
or a second core state.

## The Assistant, from the page

The Assistant panel now runs the host Assistant service
([`crates/or_web/src/assistant.rs`](../../../crates/or_web/src/assistant.rs)).
Opening the panel starts a host session; the page displays the installed agent
workspace (the `agent-workspace` under the application-support directory), not
the project's parent folder. `GET /api/assistant/status` reported the DSH agent
`deepseek-harness-acp 0.0.1`, overlay profile `web`, provider `commandcode`, and
a model. The host resolved credentials in the DSH credential store; only
provider and model names reached the page.

At the final host, `/api/assistant/config` selected
`commandcode / deepseek/deepseek-v4.1-flash-ultrafast`, then
`/api/assistant/prompt` returned `ok` with `stopReason: end_turn` in one
second. The browser UI run at 14:11–14:15 opened the Assistant with
`Ctrl+Shift+A`, auto-connected the panel to the host session
(`e6ebccc6-b18a-4616-a980-1b8d69ca1549`), typed
`Reply with the single word ready, without using any tools.` through the
panel's textarea and clicked Send. OCR of
`/tmp/or-ui-assistant-prompt.png` reads the prompt and the reply `ready`; the
project stayed at revision 169 and the host was disconnected at the end. A
separate earlier browser session used the packaged MCP tools
`mcp__or__project_status`, `mcp__or__timeline_overview` and a project-scoped
CLI command: the assistant added one video track to
`assistant-web-test.orproj` (revision 2), and the recorded project state showed
that track. That confirms tool execution from a page-started Assistant, not
only a text reply.

Reconnect was fixed in `d3b03f86`: with a host session already open, a second
`POST /api/assistant/connect` returned `200` in `0.00 s` and the same session id
(`4a8de098-a473-4a3f-bfad-a16b82d419a5`) where it had previously refused with
`ASSISTANT_ALREADY_CONNECTED` (log `/tmp/or-assistant-reconnect-api.log`). A fresh
page that opened the Assistant panel adopted the host session
(`5dfba2dd-de44-495f-9045-f71e9146d3cc`) without an error and exposed `Reconnect`
as a disabled button (`aria-disabled=true`; log `/tmp/or-ui-assistant-reconnect.log`).

Choosing a model from the page's Assistant picker was first done through
`/api/assistant/config` (the page labels reflected the chosen model); the page
picker itself was exercised on 2026-12-16 and is recorded in the Addendum below.

## Speech, transcription and captions

`GET /api/tts/voices` on the final host returned 140 installed voices (the
host's `espeak-ng` languages, read through
[`crates/or_web/src/tts.rs`](../../../crates/or_web/src/tts.rs)). The page's
Audio → Generate voiceover dialog on the earlier 2026-12-16 build showed only
the `Installed voices (offline)` source, a voice, rate and gap, then generated
a two-line script. It wrote `line-1.wav` (102,666 bytes, 2.327 s) and
`line-2.wav` (87,306 bytes, 1.979 s) under
`~/.local/share/opencut-reinforced/voiceover/`, added two audio clips and two
caption clips to a new audio/caption track pair, and the project was saved at
revision 7. This is the host's system TTS path. At this revision the Web page deliberately did
not offer local VieNeu servers or cloud providers: those sources were hidden in
the dialog, and the page exposed no route for starting a local TTS server or
storing a cloud key. Later the same day, commit `e2582901` added the installed
local engine voices to the installed-voice picker (`Local · ` prefix), the later
commit `452aa3b1` adds host-owned engine install/start/stop, the custom start command
and the engine log on the page, `2f6065e7` moves browser enrolment of a reference
clip to the host engine, and `a980e0f6` adds browser voice recording (see
[the recording receipt](./the-page-records-a-take.md)). Cloud providers remain
desktop-only; the later commit `0e2ddd59` keeps cloned voice references on the host
and re-enrols a missing one when the voice list is read after an engine restart (see
[the clone-persistence receipt](../2026-12-17/the-host-remembers-a-clone.md)). See
[the local-voice receipt](./the-local-voice-reaches-the-page.md),
[the local-engine receipt](./the-host-owns-the-local-engine.md),
[the voice-enrolment receipt](./the-page-enrols-a-voice.md) and
[the recording receipt](./the-page-records-a-take.md). The showcase narration used
the local VieNeu server outside this dialog (see
[the showcase receipt](./the-showcase-ships.md)).

Whisper is a host route with real local model files. On the final host
`GET /api/transcription/models` returned five models and a real active,
installed entry. On the Whisper Web Test project the page's media menu offered
`Generate Captions`; the run converted the 7 s synthesized English
`speech-test.mp4` through the local large-v3-turbo-q5 model, showed the review
dialog with `2 captions will be added to a new caption track`, and imported
two caption clips. The project went from revision 2 to revision 3 and was saved
clean. This was a page-driven run; the earlier API-only transcription probe
and the corpus test are in the previous day's evidence.

Generated music also runs on the page. Audio tools → **Generate music…**
opened with the `Describe the music` field, the interpreted prompt controls, and
`Cancel`/`Generate and add`. With `nhạc nền nhẹ nhàng 8 giây, không trống`, the
page's own `MusicService` synthesized the WAV in memory, the page uploaded it
through the host media path, and the import placed an 8 s audio clip. `/api/session`
reported revision 3 dirty and `/api/save` wrote revision 3 clean. The host media
query returned media `15806bb4-bdc5-48c1-82d9-8bf210a0babb`, source
`file:///home/huou07/or-demo/imports/bed-calm-62-1797410736204.wav` (1,411,244
bytes, PCM s16le, 44.1 kHz stereo); `ffprobe` measured 8.000000 s. This is the
`VERIFIED_BEHAVIORAL` and `VERIFIED_VISUAL` run (`/tmp/or-ui-music-result.png`;
the result was also queried through the host API). The music dialog reuses the
same pure-Dart generator as the desktop; only the destination changed. After the
final bundle was rebuilt at `f246c52c`, the same dialog was repeated on a fresh
`Music Rebuild Test` project (`/home/huou07/or-demo/music-rebuild-test.orproj`):
it advanced to revision 3 dirty with one uploaded 8 s bed; that test project was
discarded without saving and the showcase was reopened. Log
`/tmp/or-ui-music-rebuild.log`.

The Library's **Sound → Add to project** path was also driven on the page. On a
fresh `Library UI Test` project (`/home/huou07/or-demo/library-ui-test.orproj`),
selecting Tick's **Add to project** advanced the host session from revision 0 to
revision 1 dirty; the host media list query returned the imported `or-sfx-tick`
item (`f623b2ce-881c-4645-82d9-93f13e9f718e`, 5,804 bytes, 0.06 s WAV, metadata
`asset_id: or-sfx-tick`, source under
`/home/huou07/.local/share/io.github.huou07.or_app/library-sounds/`). The test
project was discarded and the showcase reopened. Logs `/tmp/or-ui-library-add2.log`,
`/tmp/or-ui-library-add2-after.png`.

The Text tool's `Export captions…` wrote a real SRT: the page reported 2 cues
and `ui-captions-export.srt` was 177 bytes. `Import captions…` on that file
showed the review dialog and added a second caption track, moving the project to
revision 8. The two caption tracks then held four clips. Caption export/import
uses the host's `captions.preview`/`captions.export` verbs and the host folder
picker prompt, not a browser file write.

## Media, timeline and interchange

- Timeline clips, waveforms and joins now arrive after the artifact-jobs fix
  (`crates/or_media/src/artifacts.rs` normalizes a decoder frame's channel
  layout before resampling; the host artifact wait loop checks the job rather
  than waiting out a timeout). On the final host the timeline showed the real
  six tracks and 123 clips; the earlier stalled page was caused by eight
  pending waveform requests saturating the browser's connection pool while the
  timeline query queued behind them.
- The page reads `video_streams`/`audio_streams` from media metadata; Decode
  fixes made the media menu offer `Generate Captions`, `Clean up Audio` and
  Add-to-timeline for Web media rows. `Clean up Audio` ran from the menu and
  imported the host's cleaned WAV as a third media item (revision 5 dirty).
  `Relink Source` opened the host-path prompt and moved the project to
  revision 6 with the new `speech-test-ui-relinked.mp4` URI. The host's
  `/api/catalogue/lookup` returned a real catalogue match for a rendered asset
  (`/tmp/or-sfx-tick.wav` → `or-sfx-tick`), while a non-catalogue replacement
  returned a null match.
- A project-scoped relink failed before arriving because a `BigInt` revision
  was placed in a JSON map: `jsonEncode` threw before `transport.post`, and the
  action catch hid it. The fix is `current.revision.toInt()` in the Web relink
  body; the rerun moved the timeline and saved revision 6. This is a verified
  browser behavior now.
- `Import Folder…` on the page shows a host-folder prompt, lists the folder
  through `/api/media/folder`, and imports every host path through the ordinary
  project action. The OTIO UI Test project gained both `folder-picture.png` and
  `folder-sound.wav` and saved revision 7.
- OTIO import from the page works. On a Web-created project, the File menu's
  `Import Timeline from OTIO…` (also reachable from the palette) described the
  one-track, 30 fps, 30-frame `incoming.otio` movie as one clip, one track and
  no unresolved entries; the page then held one video clip and one media item.
  Export from the page already had its own receipt; `Export Timeline as OTIO…`
  and the host-side OTIO test remain as recorded on 2026-12-14/16.
- A secondary click on the page's clip now opens the same clip menu. On the final
  bundle, Playwright's right click on the `01.mkv` clip lane at (398, 841) on the
  1600×1100 page produced `kSecondaryMouseButton` pointer events, and the semantics
  tree contained Split at playhead, Duplicate, Play backwards, Hold this frame,
  Delete, Ripple delete and Advanced clip actions…; log `/tmp/or-secondary-clean.log`.
  The 2026-12-14 no-menu readings elsewhere in the repository are historical.

## Export and receipt

The page's Export sheet ran a real H.264 export on the showcase project at
14:25: it wrote `/home/huou07/or-demo/OpenCut Reinforced Showcase.mp4`
(30,130,461 bytes), showed progress up to 2,220 frames, and the independent
receipt route confirmed the file belongs to the open project: 123 clips,
digest `3c12b84968f9014f94988f6b611ec5a520cfab5851da8a994eef10af2e53929d`
matching the project, no differences, sidecar
`OpenCut Reinforced Showcase.mp4.snapshot.json`. The Web file and the desktop
master have the same 1920×1080 H.264, 30 fps, 2,220 frames, AAC 48 kHz stereo,
74.005 s, and decode clean; see [the showcase receipt](./the-showcase-ships.md)
for the hashes and probes. The sheet's rows and buttons were sometimes outside
the semantics tree while the modal was open; the run located them by OCR and
coordinates, which is a driveability limitation, not a failed export.

## What was repaired along the way

The end-to-end page required these fixes; each is committed in `95c881cd`:
the desktop's lifecycle guard on Web; the host's dynamic project runtime and
`/api/projects`/save-as routes; the shared `ProjectHostHandle` and in-process
IPC keepalive; the Web session store starting from the host's open project;
the `ProjectReadModel` snapshot for internal writes while public summaries
refresh; the missing `dart:io`-derived workspace root throwing on Web; the
artifact-channel-layout starvation; Web media detail flags for stream-only
media; the host catalogue lookup; the BigInt JSON revision; and the rename of
`CAPTION_FORMAT_UNSUPPORTED` to a sentence that serves both import and export
refusals (dart-only fix in `2d4a593a`). These were verified by Rust/Flutter
tests and by the page/desktop runs above, not only by code reading.

## Not delivered or not verified on the page

These gaps were deliberately left outside a passing claim:

| Area | Observed state |
|---|---|
| Cloud providers on Web | `452aa3b1` adds host-owned engine install/start/stop, the custom start command and the engine log on the page; `e2582901` lists and synthesizes reachable local-engine voices; `2f6065e7` adds browser enrolment of a reference clip as a cloned voice while the host engine runs. Cloud providers remain desktop-only; the later commit `0e2ddd59` stores a reference clip on the host and re-enrols a missing clone when the voice list is read after an engine restart (see [the clone-persistence receipt](../2026-12-17/the-host-remembers-a-clone.md)). |
| Recording on Web | at this receipt the page's `_hostOwnsAudioFiles` guard still stopped recording; the later `a980e0f6` adds browser recording through the host-staged upload and the duration-parser repair (see [the recording receipt](./the-page-records-a-take.md)). The browser take goes to the timeline; **Save as sample** remains desktop-only. |
| PNG sequence export on the page | as of 2026-12-17 the sheet offers PNG sequence and downloads one host-built ZIP archive; see [the sequence receipt](../2026-12-17/the-page-downloads-a-sequence.md). The later commit `64aef1cc` gives each Web sequence export a fresh sibling folder, so a rerun no longer collides with a filled folder; folder memory and frame reuse remain absent. |
| Composition routes | list/fingerprint/dependencies were exercised on the final host, but a non-empty composition render, status and cancel were not driven from the page |
| Assistant model picker in the panel | selected a model in the page list on 2026-12-16 (30 choices): the Assistant session switched from DeepSeek V4.1 Flash to V4 Flash, no page errors (see Addendum below) |
| Export and some caption dialogs | partially missing from the semantics tree; OCR/coordinates were needed to drive them |
| `scripts/acceptance.sh` | passed at `452aa3b1` (PASS with 7 UNVERIFIED lanes; log `/tmp/or-acceptance-engine.log`), `d3b03f86`, `776412b5` and `f246c52c`; the first run at `2b885f3d` failed only Dart formatting. The recording increment `a980e0f6` also passed with 7 UNVERIFIED lanes (log `/tmp/or-acceptance-record.log`). The PNG-sequence increment at `8a75148c` failed only the core temp-path policy; `9277c7a7` added the cleanup guard and reviewed entry and passed with 7 UNVERIFIED lanes (log `/tmp/or-acceptance-pngseq2.log`). The clone-persistence increment `0e2ddd59` also passed with 7 UNVERIFIED lanes (log `/tmp/or-acceptance-clonepersist.log`). The fresh Web sequence destination change at `64aef1cc` passed with 7 UNVERIFIED lanes (log `/tmp/or-acceptance-pngdest.log`). |
| Non-Debian hosts, human listening/visual review | not measured here |

## Reproduce

```
# from /home/huou07/Projects/OR
flutter build web --release
scripts/stage_web_bundle.sh \
  apps/or_app/build/linux/x64/release/bundle apps/or_app/build/web
DISPLAY=:99 OR_OPEN_PROJECT=/home/huou07/or-demo/showcase.orproj \
  OR_RECOVERY=discard \
  LD_LIBRARY_PATH=... ./apps/or_app/build/linux/x64/release/bundle/or_app
curl -s http://127.0.0.1:8737/api/session
NODE_PATH=/home/huou07/Projects/H07P/node_modules \
  node /tmp/or-final-smoke.js
```

The browser probes used `/usr/bin/chromium` through Playwright from the
`H07P/node_modules` tree; the desktop window was on Xvfb `:99`. The specific
probes and logs are `/tmp/or-ui-assistant-prompt.js` and
`/tmp/or-ui-assistant-prompt.log`, `/tmp/or-ui-whisper-generate2.js` and
`/tmp/or-ui-whisper-generate2.log`, `/tmp/or-ui-caption-export.js`,
`/tmp/or-ui-caption-import.js`, `/tmp/or-ui-cleanup.js`, `/tmp/or-ui-relink.js`,
`/tmp/or-ui-otio-import3.js`, `/tmp/or-ui-folder-import.js`,
`/tmp/or-ui-export-start3.js`, `/tmp/or-ui-music-open.js`,
`/tmp/or-ui-library-add2.js`, `/tmp/or-ui-assistant-reconnect.js`,
`/tmp/or-final-smoke.js`. The final log is `/tmp/or-final4-smoke.log`. The API
checks wrote `/tmp/or-assistant-reconnect-api.log`,
`/tmp/or-final2-assistant-connect.json`,
`/tmp/or-final2-assistant-config.json`, `/tmp/or-final2-assistant-prompt.json`,
`/tmp/or-final2-tts-voices.json` and `/tmp/or-final2-whisper-models.json`.
See [the Web surface feature](../../features/remote-web-surface.md) for the
current capability list and [the showcase receipt](./the-showcase-ships.md) for
the final film.

## Addendum 2026-12-16: the model picker selects on the page

After the recording receipt, the Assistant panel was opened on the browser surface
against the host build (PID 2205997, code `a980e0f6`). With the Assistant session
running (`deepseek/deepseek-v4.1-flash`, provider `commandcode`), clicking the model
button opened a menu with 30 options, including GPT-5.6 Luna, DeepSeek V4.1 Flash
(latest), Kimi K3.1 Pro, GLM-5.4 and MiniMax M4. The model button was reported at
`{x:1314, y:214, width:269, height:24}`.

Playwright had to force the click because a semantics overlay intercepted it; no page errors were recorded. The first probe opened and closed the list; the second chose DeepSeek V4 Flash (latest), changed the session model to `deepseek/deepseek-v4-flash`, updated the visible label, then disconnected.

Logs: `/tmp/or-model-open.log` and `/tmp/or-model-select2.log`. Screenshot: `/tmp/or-model-open.png`. No product code changed for this check; the earlier table row that said the picker had not been clicked is superseded by this addendum.

## Addendum 2026-12-17: PNG sequences download as one ZIP

On 2026-12-17 the Web export sheet again offered **PNG sequence**. A browser run of
the project `PNG Probe Export 2` at 30 fps exported 96 640x360 frames; the host
packed the folder as one ZIP and the page downloaded `PNG Probe Export 2-frames.zip`
(3,978,550 bytes, 96 valid PNG entries, first frame RGBA). Commit `8a75148c` added
the ZIP route; the first clean-tree gate failed only because the temporary ZIP was
not in the reviewed temp-path list, and `9277c7a7` fixed that. The final gate at
`9277c7a7` passed with seven UNVERIFIED hosted lanes. The page still has no folder
chooser and does not remember the previous sequence folder after reload; see
[the sequence receipt](../2026-12-17/the-page-downloads-a-sequence.md). The
2026-12-14 note above about the hidden row describes that earlier build only.

Logs: `/tmp/or-ui-png-export-run5.log`; screenshot `/tmp/or-png-receipt.png`.
