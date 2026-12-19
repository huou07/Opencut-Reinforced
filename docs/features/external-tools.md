# External Tools and Companion Programs

Last reviewed: 2026-12-19

Scope: how OR detects, explains, launches and records the external programs a
project can use, and what a result has to satisfy before it counts as part of a
project. Install policy and licence posture are in
[security-licensing.md](../reference/security-licensing.md); packaging is in
[platforms.md](../architecture/platforms.md).

## Principle

An external tool stays outside OR. OR calls its CLI, opens its companion window
or exchanges a file with it; it does not copy the tool's source, runtime or
renderer into the core. The value OR adds is the integration: one place that
answers what the tool is for, whether this machine can run it, what it costs in
space and licence, how to install it, how to remove it, and how its output
becomes an editable part of a project.

## Catalog

`or_core::external_tools` is the single catalog. It is data plus pure policy:
no process is spawned there, so the app, the CLI and an agent answer with the
same facts. Each entry carries:

- identity: `id`, `name`, `category`, `summary`, `benefit`;
- cost: `license`, `license_note`, `size_hint`, `runtime`;
- install: `homepage`, `install_page`, one `install_command` per platform with
  a note, and `update_hint`;
- invocation: `probe` (a version flag), optional `gui_program`, `outputs`;
- scope: `project_scoped`, `platforms`, `removable`, `remove_hint`.

The catalog is curated, not a filesystem scan. Opening Settings runs one short
version probe per supported tool; nothing else is touched.

## States

| State | Meaning |
|---|---|
| `ready` | The probe ran, exited zero and printed a version. OR may launch it. |
| `missing` | The probe could not start the program. |
| `failed` | The program started but did not answer a version. |
| `unsupported` | The catalog knows it, but not on this platform. |
| `project_scoped` | The catalog knows it installs into a project, and the surface has no folder to probe. The app always has one, so app rows read `ready`, `missing` or `failed`. |

A launch requires `ready`. A broken install reports why instead of flashing a
window and dying.

## Surfaces

- **Settings → Resources → Companion tools** lists every entry with its state,
  version, licence, size, runtime, outputs, the exact install command, the
  official page and the update/removal steps. Expanding a row is read-only;
  nothing downloads or installs from the screen. `Check all` re-probes.
- **`or tools <action> … [--json]`** — one usage line per action: `list`,
  `check <id>`, `launch <id>`, `run <id> [-- args…]`, `start <id> [--input
  PATH] [--artboard NAME] [--state-machine NAME] [--animation NAME] [-- args…]`,
  `status [<id>]`, `stop <id>`, `setup <id>`, `remove <id>`, `provenance
  read|write`. Each answers `--help` about itself and the group lists all ten;
  before 2026-12-05 six of them answered `no help for` and the block advertised
  them as one bracketed word, so the job flags (`--input`, `--artboard`,
  `--state-machine`, `--animation`) were documented nowhere the terminal could
  reach. `list` prints the same states the panel draws, `launch` opens a
  companion window, `run` executes a ready tool's CLI, `start` launches the
  one-click job in the background, `status` reads the same record the panel
  reads, and `stop` ends it — so an agent drives exactly what a person would
  click. `or tools check <id>` exits non-zero for an unknown id, not for a
  missing tool; `or tools run` refuses an id outside the catalog and a tool that
  is not ready, so a typo never spawns something else. Arguments after `--` are
  passed to the process, never through a shell, and `--json` BEFORE the `--` is
  `or`'s while `--json` after it is the tool's — the whole list used to be
  scanned, so `or tools run node -- script.js --json` took the flag away from
  node and answered in an envelope nobody asked for. An action also refuses a
  flag it does not take (`unknown option: --jsonn; or tools list takes no
  options`) instead of dropping it; `--attach` is refused outright because no
  `tools` action reaches a session.
- **`or mcp`** exposes `tools_list` and `tools_check`, so an agent can ask which
  companion tools are installed before promising a workflow.
- **`or_tools`** is the only crate that spawns a tool. Probes are bounded
  (`PROBE_TIMEOUT`, 4 s); a run is bounded by `RUN_TIMEOUT` (600 s) and a tool
  that overruns is killed and reported.

## Background runs

A long job — a render, an encode — should not need the window or a terminal.
Each entry may declare a `job`: program, arguments, a label, and the output
extension. Every job that exists needs a source file, so each also declares an
`input` (what the dialog asks for — "Video", "Lottie animation", "glTF model" —
and the extensions it offers). A job that writes a sequence states
`output: folder`: the run renders frame by frame into a folder of its own and
then runs its `stitch` command — a second command line that turns those frames
into the one file the run promises. The glTF renderer is that case: Chromium
draws `frame-0000.png` upwards and FFmpeg binds them into a VP9/WebM clip, with
`{frames}` naming the folder and `{output}` the clip. The frames are removed
only when the whole chain succeeded, so a failed stitch keeps what it made. FFmpeg's re-encodes the clip the person picks as the
smallest WebM it can make (VP9 at `-deadline best -cpu-used 0`), which is a real
use of the tool and — because that preset is the slow one — a run that outlives
the moment the Stop button appears. The Lottie renderer's job also declares a
`script`: the renderer OR writes into the companion folder.

Neither job can synthesise its input. The FFmpeg build OR links is a minimal one
(`scripts/ffmpeg_configure_args.py`: `--disable-everything` with an explicit
whitelist, and `--disable-avdevice`), so it has no `lavfi` input: a
"20-second test pattern" preset only worked where a fuller ffmpeg happened to be
first on PATH, and on Windows the same preset failed in a second with
`Unknown input format: 'lavfi'`. Encoding a file uses only whitelisted decoders
and encoders, so the button means the same thing on every host. **Choose a file and run…** opens the app's own file dialog, and the
picked file is handed to the renderer where it lies — OR never copies a source
the person owns. Arguments may hold `{input}`, `{output}` and `{script}` tokens,
filled at start, so the catalog — not a button — says what runs. A folder job
has a fourth, `{frames}`.

Either way, a start writes a wrapper script into `~/.or/companions/<id>`, starts
it detached, and records `process.json` with the pid, command, log path, output
path and start time. Several commands become one line joined by `&&`, so a failed
render stops before the stitch runs and the exit code that survives is the first
failure's rather than the last command's. On Windows an argument's `%` is written
`%%`, which is how a batch file passes a literal percent and how FFmpeg's
`frame-%04d.png` pattern survives. A folder-installed job's wrapper exports
`OR_COMPANION_DIR`, which is how the renderer finds the packages the panel
installed for it rather than something on PATH. The wrapper appends
`OR_EXIT=<code>` to `run.log` after the command, so an exit code survives a
process that is reaped rather than waited on. The panel polls the record once a
second, shows the last output line and where the output went, and offers
**Stop**, which terminates the child, gives the wrapper a moment to record the
exit code, then terminates the wrapper. The sentence afterwards is what
happened, not what was hoped: `Finished successfully`, `Failed with exit code N`,
`Stopped after Ns.` (a run stopped on request is not a failure), or `Ended after
Ns without reporting an exit code`. A finished run keeps the duration it ended
with. `or tools start|status|stop` operate the same record, so the assistant and
the panel never disagree; `or tools start lottie --input PATH` runs the same
file-based job from the CLI. `PATH` may be relative to the folder you are standing
in: it is turned absolute before it reaches the argument vector, because the job
runs with the companion folder as its working directory. Until 2026-11-29 it was
not, so `--input scripts/render/x.html` had the renderer answer
`ERR_FILE_NOT_FOUND` for a file that was exactly where it was said to be — the
button never hit it, because a file picker always answers absolutely.

## What counts as a result

A result is usable when it can be brought into the project without pretending
it is more than it is:

- video, image or audio → an ordinary media item, inserted as a clip;
- subtitle → an ordinary caption import;
- MotionScene → the native scene path;
- an image sequence or a scene that only a companion can render → the rendered
  media plus the source project, manifest and the command that produced it.
  `or tools provenance write --tool ID --output PATH [--source-project P]
  [--manifest M] -- CMD...` writes `<PATH>.orprovenance.json` beside the media;
  `or tools provenance read --file SIDECAR` prints it again. Both verbs answer
  `--json`; `write` returns `{"file": SIDECAR, "record": …}` so a caller learns
  what it recorded without re-reading the sidecar. The same two operations are
  MCP tools (`tools_provenance_write`, `tools_provenance_read`)
  so an agent records the origin as part of the job it just ran. The record carries
  the catalog id and name, the version, the exact argument vector, the source
  project and manifest, and the output path. Re-rendering the tool to the same
  output path replaces the bytes the timeline already points at, so clips,
  undo history and project references stay valid; a new path is a new media
  item, not a silent swap. The media library reads the sidecar when it lists an
  item and shows `From <tool> <version>` in the row, so a rendered result is
  recognisable without opening anything else; `Where This Came From…` in the
  item's menu opens the whole record — source project, manifest, result file,
  command and the sidecar's path — and `Copy command` puts the argument vector
  on the clipboard so the render can be repeated.

### The two rendered routes that exist today

Both are sidecars: OR runs a tool, takes the media, and keeps the source file
beside it. Neither adds a renderer or a runtime to the core.

- **Lottie** — catalog id `lottie`, MIT (`puppeteer-lottie`, `lottie-web`).
  `scripts/lottie-render` installs the npm package and draws the animation in a
  browser, and `scripts/make_lottie_fixture.sh` renders
  `scripts/lottie-render/or-badge.json` through it and records the result. The
  animation file is the source: it is what the record's `source_manifest`
  points at, so it can be reopened in the app that authored it and rendered
  again to the same output path. `scripts/ui_scenarios/companion-lottie.json`
  proves the round trip in the real app — import, `From Lottie`, the origin
  dialog with the animation and the command, insert into the timeline, and the
  origin still there afterwards.
- **HTML** — catalog id `html`, MIT (`puppeteer`). `scripts/html-render` loads a
  page in a browser and captures `frame-0000.png` …, which FFmpeg stitches into one
  clip, and `scripts/html-render/or-title.html` is the fixture: a title card that
  animates in CSS *and* through `window.frame(index)`, so a capture that ignores the
  frame index produces ninety identical images and is visibly wrong. A page may define
  `window.frame(index)` to drive its own animation; a page that defines nothing is
  captured as a still, which is what a static page is rather than an error. The page
  is loaded from its own folder so a relative stylesheet, script or image resolves the
  way it does when a person opens the file, and a page that reports a script error is
  reported non-clean with its frames kept, because a page that fails to parse still
  loads and would otherwise be a silent success. This is the HTML/CSS/JS adapter the
  code-to-video row names — and it is still a sidecar, because a browser is a
  JavaScript runtime *and* a second renderer.
- **Rive** — catalog id `rive`, MIT (`rive-runtime`). `scripts/rive-render` is not a
  script: the official runtime is C++, so the project ships a **build recipe**
  (`build_rive_companion.sh`) that turns a checkout pinned at `runtime-v0.1.830` into a
  compiled helper, `rive-render`. The helper loads the file, picks a state machine (or
  an animation, or a still artboard), advances it at a FIXED 1/120 s step, fits the
  artboard with `Fit::contain` and writes `frame-0000.png` …, which FFmpeg stitches into
  one clip exactly as the glTF and HTML routes do. Fixed steps are not a preference: the
  runtime documents state machines as deterministic only at fixed steps, so a variable
  step would render one file two different ways on two machines. It draws through a
  **headless** GL context — EGL's surfaceless platform on Linux, CGL on macOS, a pbuffer
  on Windows — so `or tools start rive` works over ssh and in CI, and `--version` reports
  the runtime tag the helper was built against, because that is what decides whether a
  file is readable. Nothing of Rive reaches `or_core`, `or_render` or the Flutter
  process; ADR 0025 records why this is a companion rather than an in-process dependency,
  and why it is nonetheless the *official* runtime rather than a reimplementation.
- **glTF** — catalog id `gltf`, MIT (`three.js`). `scripts/gltf-render` renders
  a `.gltf` or `.glb` to a PNG sequence in a browser, `or tools run ffmpeg`
  turns the frames into a clip, and `scripts/make_gltf_fixture.sh` records both
  the model and the render. `scripts/ui_scenarios/companion-gltf.json` runs the
  same journey as the Lottie one.

The layer and keyframe structure is not imported in either route: what arrives
is a render plus the source, which is the agreement the catalog makes for every
companion. An image sequence is the alternative when a caller wants frames
rather than a clip, and `scripts/lottie_frames.py` is a python-lottie variant
that keeps the frames' alpha: `python3 scripts/lottie_frames.py
scripts/lottie-render/or-badge.json OUT --frames 90 --fps 30` writes PNGs with
`python-lottie` 0.7.2 and cairo (macOS needs
`DYLD_FALLBACK_LIBRARY_PATH=/opt/homebrew/lib`), and `or tools run ffmpeg`
turns them into a clip. Neither route imports layers or keyframes.

A flat render is never described as an editable composition. The source stays
beside the output so it can be reopened in the companion and re-rendered; the
project keeps the reference and the provenance.

## Boundaries

- No automatic download, install, media upload or permission grant. The screen
  shows the command and the official page; the person runs it.
- A companion that lives outside a Flatpak sandbox is named and documented; OR
  does not assume a host tool can be executed inside the sandbox.
- Project-scoped tools are checked in the project that contains them, never
  globally.

## The twenty candidates, judged as tools

The 2026-11-06 review asked whether each repository should become an
in-process dependency and answered no for almost all of them. That is not the
same question as "can a person use it from OR". This table asks the second
question: what job it does, how OR can reach it without owning its runtime, and
what the result can become. Licence and version facts stay in
[technology-review.md](../reference/technology-review.md); nothing below is
bundled with OR.

| Candidate | The job it does for a person | How OR can reach it | Result and editability | Verdict |
|---|---|---|---|---|
| Remotion | React-authored video templates, titles and data-driven scenes | `npx remotion render` inside the person's own project, then import the file | MP4/WebM/PNG sequence; the source project is kept beside the clip as provenance | Companion candidate (project-scoped); licence excludes bundling |
| Motion Canvas | Animated explainers from TypeScript scenes | `npx motion-canvas render` in the person's project, then import | Video or image sequence plus the source scene | Companion candidate (project-scoped, MIT) |
| GSAP | Timeline animation with easing and stagger | Its licence allows code in the person's project, not a bundled editor feature | Rendered through Remotion or another project; no direct asset format | Excluded from OR; licence forbids an editor-class product |
| GSAP skills | Easing and stagger craft as instructions | Agent skill text (MIT) | Informs a plan or MotionScene by hand | Agent skill |
| Anime.js | Keyframe and stagger animation in a browser | Only through an external project | Rendered video | Reference only; MotionScene already expresses the model |
| Motion (Framer) | Spring and gesture animation in React | Only through an external project | Rendered video | Reference only |
| Satori | JSX-to-SVG title and card layout | Node CLI/script in the person's project | SVG or PNG; OR can import the PNG as a still, not edit its layers | Companion candidate only after an SVG path; deferred |
| SVGO | Smaller, cleaner SVG files | `svgo` CLI on a chosen file | Optimised SVG; OR has no SVG importer today | Deferred on the same importer gap |
| Rive | Interactive vector motion with a state machine | Native runtime needed; editor is proprietary | `.riv` playback, not an editable OR object | Excluded |
| dotLottie | Lottie-format vector animation | `dotlottie-rs` could parse, but OR has no Lottie renderer | Would need a new asset pipeline | Deferred |
| Three.js | 3D scenes, camera moves, motion graphics | **Native Rust/wgpu implementation in OR Core** now owns editable 3D scene clips, real preview and export; useful Three.js algorithms/shaders/scene semantics are ported with MIT notices, not a headless Chromium render | `or.scene3d/1` project scene documents and live timeline clips; `.glb` models stay project assets | Ported capabilities; no JavaScript runtime or companion job is used for 3D scenes (legacy companion remains only for its own tools) |
| React Three Fiber | React binding over Three.js | Only inside a browser project | Same as Three.js | Not standalone |
| Drei | Helpers and assets for R3F | Only inside a browser project; fetches remote assets | Same as Three.js, plus offline-determinism risk | Not standalone |
| react-three-rapier | Physics for R3F scenes | Rust `rapier3d` is the native path | — | Not adopted |
| react-postprocessing | Effect stacks for R3F | OR's wgpu compositor owns effects | — | Not adopted |
| Howler | Web Audio playback wrapper | OR already plays audio in Rust | — | Not adopted |
| Mediabunny | Browser muxing and demuxing | Needs a Node/browser host | — | Not adopted |
| FFmpeg | Decode, encode, mux, probe | Bundled runtime and `ffmpeg`/`ffprobe` beside the app | The media foundation of every clip and export | Adopted |

Two consequences follow. First, a companion that only renders video is still
useful: OR inserts it as an ordinary media clip and keeps the source project
path, so the person can reopen the companion, change it, render again and
replace the clip. Second, the importer is the gate: SVG, Lottie and glTF
results have no editable path until OR grows one, which is why those rows say
deferred rather than done.

## Gaps

- The provenance record for a rendered result and its "update from source"
  action are not implemented yet.
- Lottie/dotLottie still has no importer of its own; its companion job renders
  it, and a finished companion output is imported automatically when a project
  is open.
- A companion job started while no project is open still only reports its output
  path, because there is no timeline to place it on.

## A finished job reaches the timeline

When a job started from Settings → External tools completes and names an output
file, the panel calls back into the window once. The window imports that file
through the ordinary media probe and `media.add`, then places it at the end of
the first unlocked video track with `timeline.clip.insert`; preview and export
then see a normal clip. On the Web surface the same flow runs through
`/api/3d/render` and `/api/3d/status` for the 3D panel, and the editor's **3D**
tool creates a glTF scene in-app (shape, colour, motion), or takes an existing
glTF/GLB path, and adds the rendered clip to the timeline.

The glTF renderer now parses `.glb` bytes as well as `.gltf`, uses the requested
canvas size for its camera and renderer, fits the camera to the model's bounding
box, and plays the model's own glTF animation clips when present; a model with
no animation keeps the turntable. The companion job descriptor renders 90 frames
at 30 fps to a WebM.

### Setting a tool up from the app

The panel states each tool's own command, and that same string is what the
**Set up here** button runs (`apps/or_app/lib/updates/companion_setup.dart`):
`/bin/sh -lc` on macOS and Linux so a Homebrew or npm install on `PATH` is
found, `cmd /c` on Windows because `npm` is a `.cmd` shim. The command's output
streams into the row, the exit code decides the message, and a successful run
re-checks the tool — the state shown afterwards is what the probe found, never
an assumption that the install worked.

Removal is offered only where it can be derived: `npm install -g <pkg>` →
`npm uninstall -g <pkg>`, and a folder install → `npm uninstall --prefix
"<folder>" <pkg>`. Every other tool keeps its written removal steps, because a
guessed uninstall is worse than an honest instruction. The same two operations
are on the command line as `or tools setup <id>` and `or tools remove <id>`
(`crates/or_tools/src/lib.rs` `run_setup`).

### Where a project-scoped tool installs

The Lottie and glTF renderers used to ask the owner to open a terminal, find the
project folder and run `npm install` there. The panel now installs them into one
folder the app owns — `~/.or/companions/<id>` (`%USERPROFILE%\.or\companions\<id>`
on Windows), overridable with `OR_COMPANION_ROOT` — by rewriting the catalog's
plain `npm install <package>` into `npm install --prefix "<folder>"
<package>`. The app, the CLI and an agent all resolve that one path
(`or_tools::process::companion_root`), which the platform support directory could
not be without a bundle identifier. A project-scoped probe runs inside that
folder (`probe_tool_in`), so an install that worked reads `ready` with its
version instead of a state that only says "installs per project"; a folder that
does not exist reads `missing` with the folder named. A
global install or a vendor installer is passed through untouched, because those
already work from anywhere, and `Uninstall` keeps removing what it installed.

The catalog's install command has to name everything its renderer needs.
`npm install three` installed the library the glTF script reads and left it
unable to start, because the script also drives a browser through `puppeteer`;
the command is now `npm install three@0.137.0 puppeteer@13.7.0`, and the pinned
versions are the ones the script in `scripts/gltf-render/` was written against.

## Related

- [../specs/features/external-tools/spec.md](../specs/features/external-tools/spec.md) — the normative contract this document describes
