# Workspace tools

Scope: the local commands this workspace exposes. `tools/or` is the way to read
and change the open project in every ACP harness connected to OR. The CLI
covers timeline edits (including speed, volume, group move, effects, transitions,
shaders and export), title/caption styling (`timeline set-text`) and audio
automation (`timeline set-clip-audio`). Operations that belong to the app alone
are microphone recording, cloud narration/voices and the speech-model picker;
say so and let the user make those changes in the app.

| Command | Use |
|---|---|
| `tools/or <verb> --attach project.json --json` | The OR CLI bound to the running app build. Reads and edits the live project through the app-written pointer. `tools/or commands` and `tools/or queries` list the verbs. |
| `tools/or media thumbnail --source IN --out OUT.png` / `media waveform --source IN --out OUT.png` | Write the media's host-generated thumbnail or waveform PNG; works without a project and without vision. |
| `tools/or timeline overview --attach project.json` | All tracks with their clips, markers, frame rate, canvas and duration in one read. |
| `tools/or project summary --attach project.json` | Project state with `dirty`, `saved_revision`, `disk_revision`, `recovery_status`, `salvage_available`. |
| `node tools/inspect.mjs` | One read-only call that runs summary, timeline overview, problems and validate and prints one report. |
| `node tools/validate.mjs` | Read-only pre-delivery check; exits 1 when errors exist. |
| `node tools/batch.mjs --plan plan.json` | Run a list of `or` argument arrays sequentially against the live project; stops at the first failure. |
| `node tools/export-prep.mjs` | Validate, missing media, problems and available export formats before an export. |
| `node tools/preview.mjs --scene PATH --out PATH.png` | Render one MotionScene or 3D scene frame to PNG without touching the project. |
| `tools/or media clean-audio --source IN --out OUT` | Offline noise reduction; writes a new file that you import to use. |
| `tools/or captions transcribe` | Transcribe one media item locally (Vietnamese/English auto-detected); needs the running app. |
| `tools/or timeline import-captions` | Apply a reviewed SRT/WebVTT file as a new caption track. |
| `tools/or motion ...` | Validate, inspect, evaluate, layout, render, from-code, materialize or publish a scene. `publish` saves it to the library, renders, imports **and** inserts in one call. |
| `tools/or motion asset ...` | List, validate, save, instantiate, import, remove or insert from the app's motion library; pass `--attach project.json` and the CLI resolves the folder from the pointer. |
| `node tools/motion-scaffold.mjs` | Write a valid V1 `.ormotion.json` skeleton into `scenes/`. |
| `node tools/voiceover.mjs` | Speak an `or-assistant-script` with the macOS voice, write exact timings and SRT, optionally import and place the result. |
| `node tools/music.mjs` | Synthesise a quiet, royalty-free background music bed offline, from a prompt or explicit flags. |

The app keeps its motion library at `<application support>/motion-library`, and the
workspace `project.json` records that path, so every motion verb resolves it from
`--attach project.json`. `--library PATH` overrides it for one call.

## Examples

```sh
tools/or project summary --attach project.json --json
tools/or timeline tracks --attach project.json --json
tools/or timeline clips --track TRACK_ID --attach project.json --json
tools/or timeline markers --attach project.json --json
tools/or media list --attach project.json --json
tools/or media clean-audio --source /absolute/in.wav --out /absolute/out.wav --json
tools/or project save --attach project.json --json
tools/or motion validate --file scenes/title.ormotion.json --json
tools/or motion inspect --file scenes/title.ormotion.json --json
tools/or motion evaluate --file scenes/title.ormotion.json --at 1/2 --json
tools/or motion layout --file scenes/title.ormotion.json --at 1/2 --json
tools/or motion from-code --source work/sample.rs --output scenes/sample.ormotion.json
tools/or motion render --file scenes/title.ormotion.json --at 1/2 --output work/title.png
tools/or motion publish --attach project.json --scene scenes/title.ormotion.json --json
tools/or motion asset list --attach project.json --json
tools/or motion asset insert --attach project.json --asset-id ASSET_ID --json
node tools/voiceover.mjs --script work/scripts/demo.json --plan --json
node tools/voiceover.mjs --script work/scripts/demo.json --out work/voiceover/demo --apply --attach project.json --json
node tools/music.mjs --out work/music/bed.wav --prompt "nhạc nền nhẹ nhàng 30 giây, không trống" --json
tools/or captions transcribe --attach project.json --media MEDIA_ID --srt-out work/captions/clip.srt --json
tools/or timeline import-captions --attach project.json --file work/captions/clip.srt --json
```

`motion publish` needs the running app: it validates the scene, saves it as a
reusable library asset, renders it, imports the video and inserts an ordinary clip
through validated commands. Pass `--no-library` to skip the asset save on purpose.
`motion materialize` only writes a file; use it when a file is the goal, not as an
insertion path.

## Bounds

- `tools/or` is written by the app on connect; editing it is pointless.
- Scaffold and CLI write only the files you name; nothing else is project state.
- No workspace tool reads a cloud key. Narration keys live in the macOS keychain
  and belong to the app's Settings → Narration panel.
