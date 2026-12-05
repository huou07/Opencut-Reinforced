# Specification — Companion tools

Status: READY
Last reviewed: 2026-11-12

Scope: the companion-tool catalog, its probe states, the Settings and CLI
surfaces, background runs, and what an output must satisfy before it counts as
part of a project. It does not govern packaging or the FFmpeg build
([platforms spec](../../../architecture/platforms.md)) or the licence posture
([security-licensing.md](../../../reference/security-licensing.md)).

Owning documents: [external-tools.md](../../../features/external-tools.md).
Implementation: `crates/or_core/src/external_tools.rs` (catalog and policy),
`crates/or_core/src/tool_provenance.rs` (sidecar), `crates/or_tools/`
(`PROBE_TIMEOUT = 4 s`, `RUN_TIMEOUT = 600 s`, the only crate that spawns),
`crates/or_cli` (`or tools …`), the Settings companion-tools panel.

## Purpose

A person or agent should learn from one place whether a tool is usable here, what
it costs, how to install or remove it, and how its output becomes editable — and a
broken install should say why instead of opening a window that dies.

## User-visible behaviour

- Settings → Resources → Companion tools lists every known tool with its state,
  version, licence, size, runtime, outputs, exact install command, official page
  and removal steps. Expanding a row is read-only; nothing installs from that
  screen.
- `Check all` re-probes; the CLI prints the same states.
- A run shows its last output line and where the output went, and offers Stop.
- The sentence after a run states what happened, not what was hoped.

## Requirements

- **R1** The catalog lives in `or_core::external_tools` as data plus pure policy:
  no process is spawned there, so the app, the CLI and an agent answer with the
  same facts.
- **R2** Every entry carries identity (`id`, `name`, `category`, `summary`,
  `benefit`), cost (`license`, `license_note`, `size_hint`, `runtime`), install
  (`homepage`, `install_page`, one `install_command` per platform with a note,
  `update_hint`), invocation (`probe`, optional `gui_program`, `outputs`) and
  scope (`project_scoped`, `platforms`, `removable`, `remove_hint`). Catalog ids
  are unique.
- **R3** The catalog is curated, never a filesystem scan; a probe is one short
  version invocation per tool, bounded by `PROBE_TIMEOUT` (4 s).
- **R4** The states are exactly `ready` (probe exited zero and printed a version),
  `missing` (could not start), `failed` (started but printed no version),
  `unsupported` (not on this platform) and `project_scoped` (installs into a
  project and the surface has no folder to probe). A launch requires `ready`.
- **R5** A project-scoped tool without a folder is never reported as installed.
- **R6** `or tools run` refuses an id outside the catalog and a tool that is not
  ready, so a typo never spawns something else; `or tools check <id>` exits
  non-zero for an unknown id but not for a missing tool. Every ACTION answers
  `--help` about itself, the group lists all of them, and an action refuses a flag
  it does not take instead of dropping it: `or tools list --jsonn` answered with the
  whole table until 2026-12-05, and `--attach` — which no `tools` action takes,
  because none of them reaches a session — was silently discarded for as long as
  the family existed. `--json` before a `--` is `or`'s; after it, it belongs to the
  tool (R7).
- **R7** Arguments reach the process as an argument vector, never through a
  shell; a user-supplied path is passed where it lies and OR does not copy it. A
  user-supplied input path MUST be turned ABSOLUTE first, because a job runs with the
  companion folder as its working directory: `std::path::absolute` (not `canonicalize` —
  the file need not exist, and a symlink must not be rewritten), so a path the person
  typed relative to their own folder still names that file.
- **R8** A background run is described by the entry: `job` (program, arguments,
  label, output extension), `input` (what the dialog asks for and which extensions
  it offers), and optionally `stitch` or `script`. Rendering a sequence writes
  frames into the run's own folder and stitches them only after the render
  succeeded; a failed stitch keeps what it made.
- **R9** A run is bounded by `RUN_TIMEOUT` (600 s); an overrunning tool is killed
  and reported. The wrapper records `OR_EXIT=<code>` so the exit code survives a
  reaped process.
- **R10** The result sentence is one of `Finished successfully`, `Failed with exit
  code N`, `Stopped after Ns.` (a requested stop is not a failure) or `Ended
  after Ns without reporting an exit code`. A finished run keeps the duration it
  ended with.
- **R11** The panel and `or tools start|status|stop` read and operate the same
  run record, so the assistant and the panel never disagree.
- **R12** A tool may not synthesise its own input from the linked FFmpeg: the
  linked build is minimal (`--disable-everything` plus a whitelist, no
  `--enable-avdevice`), so a preset that needs `lavfi` MUST NOT be offered. Every
  preset MUST behave identically on every host.
- **R13** An output counts only if it can be brought in without pretending:
  video/image/audio become ordinary media and clips, a subtitle becomes an
  ordinary caption import, a MotionScene takes the native scene path, and a
  companion-only render carries provenance written by
  `or tools provenance write` beside the media, readable back by
  `or tools provenance read`.
- **R14** The provenance record carries the catalog id and name, the version, the
  exact argument vector, the source project, the manifest and the output path; an
  unknown tool is rejected before a record exists.
- **R15** Re-rendering to the same output path replaces the bytes the timeline
  already points at, so clips, history and references stay valid; a new path is a
  new media item.

## Data model and invariants

- `ToolState` is derived per probe and never cached as project state.
- A run record holds pid, command, log path, output path and start time; the log
  ends with `OR_EXIT=<code>`.
- A provenance sidecar sits beside the media as `<PATH>.orprovenance.json` and is
  a foreign-document-rejecting parser, not a free-form JSON blob.

## Component responsibilities and contracts

- `or_core::external_tools` answers catalog and state questions; it must stay
  free of process spawning (the `or_core` dependency boundary).
- `or_tools` owns spawning, timeouts and the run record.
- `or_cli` exposes the verbs; the Settings panel renders the same data.
- The panel never installs; installation is a documented command the person runs.

## Errors, cancellation and recovery

- A broken install reports its state and reason; nothing flashes a window.
- Stop terminates the child, lets the wrapper record the exit code, then
  terminates the wrapper; the closing sentence reports a stop as a stop.
- A failed render stops before the stitch, and the surviving exit code is the
  first failure's.
- A provenance write failure must not delete the rendered media.

## Performance and resources

- Probes are bounded and run on demand (opening Settings or `Check all`), never on
  a timer; a slow tool cannot stall the UI for longer than `PROBE_TIMEOUT`.
- Run polling is once a second and reads the record rather than the process.
- Output size is whatever the tool produces; OR imposes no additional cap beyond
  the media import limits in
  [media-import spec](../media-import/spec.md).

## Cross-platform behaviour

- Per-platform install commands and `platforms` scope are catalog data; a tool
  outside its platforms reads `unsupported` rather than missing.
- On Windows the wrapper joins commands with `&&` and escapes `%` as `%%` so
  FFmpeg's `frame-%04d.png` survives; a folder-installed job exports
  `OR_COMPANION_DIR`.
- The companion surface is desktop only; Android has no companion tools.

## Acceptance criteria

- **AC1** Catalog ids are unique and every entry is described.
- **AC2** Every machine-scoped tool has an install command for every platform it
  claims.
- **AC3** Version parsing handles the real banners of the supported tools.
- **AC4** A tool that answers without a version is `failed`, not `ready`, and
  cannot be launched.
- **AC5** A missing executable is `missing`, not `failed`.
- **AC6** A project-scoped tool without a folder is not claimed installed.
- **AC7** A tool outside its platforms is `unsupported`.
- **AC8** Structured outputs are editable and a plain video output is not
  misclassified.
- **AC9** A provenance record round trips, names its catalog entry, sits beside the
  media, and is refused for an unknown tool or a record without a command or
  output.
- **AC10** A foreign JSON document is not accepted as a provenance record.

- **R14** An adapter for a rendering ENGINE MUST be a companion tool, never a
  renderer inside the product, and MUST follow the shape the Lottie and glTF entries
  already have: a catalog entry that states the licence and the runtime, a probe that
  answers "is it installed here", a job whose program is a launcher the entry names, a
  script the project owns, an output that is frames rather than a file, and a stitch
  the build's own whitelisted FFmpeg can run on every host. A page, a model or an
  animation is therefore read by a BROWSER OR's process starts, never evaluated by OR:
  a browser is both a JavaScript runtime and a second renderer beside wgpu, and this
  project refuses both. The job's input extensions MUST be the ones the engine itself
  opens, and an output that is a flat render MUST NOT claim to be structured — the
  source file is what stays editable and it is recorded beside the output.

- **R14c** A companion that renders inside ANOTHER application MUST run under that
  application's own interpreter, MUST isolate itself from the person's own configuration, and
  MUST NOT invent what the scene does not state.

  Blender is the case. `blender --background --python render.py -- …` puts the script inside
  Blender's interpreter, so `import bpy` needs nothing installed; `--factory-startup` keeps a
  person's add-ons, preferences and startup file out of a render, without which the same scene
  file produces different pictures on two machines; and the adapter applies only the four things a
  job decides — PNG output, size, rate, frame range — leaving geometry, camera and material to the
  author. An adapter that added a default cube or a camera would be rendering its own scene.

  A scene is a `.blend` saved from the application or a `.py` script that builds one, because those
  are the two ways a person has a scene.

- **R14b** A companion whose renderer muxes its own video MUST promise a FILE, and MUST NOT
  claim an image sequence or a stitch.

  Manim is the case: `manim -q l --format=mp4 scene.py` writes one muxed file. Promising
  `JobOutput::Folder` would tell the panel to look for frames that never appear, and adding a
  stitch would re-encode a file the renderer already made — twice the work for a worse result.
  The reverse case is HTML, which genuinely writes `frame-0000.png` and genuinely needs the VP9
  stitch. The claim is about what the program DOES, not about how the adapter is built.

  The adapter that makes the promise true exists because Manim's CLI names an output
  DIRECTORY derived from the scene name rather than a file: `scripts/manim-render/render.py`
  runs Manim's own documented command and moves the result to the path OR asked for. Nothing
  is re-implemented — the scene is Manim's language and the drawing is Manim's renderer.

- **R14a** An engine whose runtime is a COMPILED LIBRARY MUST be reached the same way,
  through a helper the project builds from a PINNED runtime rather than through a script
  a package manager supplied. Four things follow, and each is checkable:
  - the catalog entry names NO package, because there is nothing a package manager
    installed and a probe that named one would send a person looking for it;
  - the version the helper was built against MUST be answerable by running it, because a
    helper built for an older runtime refuses a newer file and the person needs to know
    which side to update;
  - the build recipe MUST travel with the product, so the install step is reproducible
    rather than a sequence of commands someone has to reconstruct;
  - the setup step MUST stage the files the recipe compiles, not only the recipe. A
    `render.js` is one self-contained file; a recipe that drives a compiler names a
    translation unit and the headers it includes, and staging only the recipe hands the
    compiler a path that does not exist;
  - the setup step MUST run in the companion folder, and a compiled artifact MUST land
    in the folder the job's `PATH` carries — a helper written into a subfolder of it is
    a helper nothing finds;
  - the catalog's setup command MUST be ONE program with arguments. A shell one-liner
    that chains two commands with `;` makes the second one's program the leftover word,
    so the setup reports success having done nothing;
  - the recipe MUST carry the FEATURE MACROS the runtime's own build used;
  - a compiled helper MUST declare, in its version answer, the options it accepts, and the
    catalog MUST name them: a helper is installed once and outlives the OR that built it, so
    a probe that only asks `--version` calls an old helper "ready" and the failure lands on
    the first question the new build asks. `--version` therefore ends with
    `options: <words>` and `ToolDescriptor.requires_capabilities` lists the words this build
    needs; a helper missing one is `failed` with a sentence naming it and telling the person
    to rebuild, never `ready`;
  - the toolchain MUST be the one the runtime's archives were built with, and the recipe
    MUST find it rather than require a shell somebody has already prepared. A Windows
    runtime built with MSVC is COFF and cannot be linked by clang, so the archive that is
    present decides the compiler; and because `cl` exists only inside a developer
    environment, the recipe asks `vswhere` where Visual Studio is and re-executes itself
    inside that environment. A recipe that said "run this from a Developer Command
    Prompt" is a recipe that fails on the button the panel offers;
  - an entry-point lookup MUST fall back to the library that ships the first version of
    them. Windows' `wglGetProcAddress` answers NULL for every OpenGL 1.1 function because
    those live in `opengl32.dll`, and a loader that only asked the driver crashes before
    the first frame — `GetProcAddress` on the already-loaded module is the documented
    second half;
  - a backend the platform cannot provide MUST be replaced by one it can, and the
    replacement MUST be named by the failure that made it necessary. macOS limits Core
    OpenGL to 4.1 while the GL backend needs 4.2, so Apple draws through Metal; a message
    that said "no render context" would send a reader to the wrong place;
  - a frame that drew NOTHING MUST be distinguishable from a frame that is legitimately
    transparent, which means a per-frame check of non-transparent pixels rather than a
    check of the last file only. Two platform backends of one runtime do not have to
    agree byte for byte, but they do have to agree on whether they drew the artboard. A macro that
    changes a class layout and is defined on one side only is an ODR violation whose
    symptom is an allocation failure inside the engine, not a link error — so a recipe
    that omits them fails in the least diagnosable way available.

## Test mapping
| R6 | `crates/or_cli/tests/commands.rs::every_tools_action_answers_help_about_itself` (the action list is read from `run_tools`'s own outer match arms by brace depth, so an action added to the dispatcher without a usage line fails; **proven red** by restoring the old bracketed block → `or tools list --help was refused: no help for \`or tools list\``), `every_tools_action_refuses_a_flag_it_does_not_take` (**proven red** by deleting the `refuse_unknown_tools_flags` call → `or tools list ignores an option it does not take` followed by the whole table), and `the_json_flag_stops_being_ours_at_the_separator` (**proven red** by restoring the whole-list scan → `the tool must receive its own argument, got: { "id": "node", … }`) | unit |
| R14 | `crates/or_core/src/external_tools.rs::tests::the_html_adapter_is_a_sidecar_that_writes_frames_and_stitches_them` — the HTML adapter as the catalog states it: project-scoped, probed through `puppeteer`'s own manifest, `run` None because there is nothing to launch directly, a `node` job whose input extensions are `html`/`htm`, a script the project owns, a FOLDER output and a stitch, and an output set that names Video while `OutputKind::Video::is_structured()` stays false. **Proven red** by giving the entry a `run` (`node`): the lane fails on `there is nothing to launch directly, only a job to start` | unit |
| R14c | `crates/or_core/src/external_tools.rs::tests::the_blender_adapter_renders_frames_headlessly_and_stitches_them` (the program is `blender`, the arguments carry `--background` and `--factory-startup`, the input accepts `blend|py`, the output is a stitched `Folder`; **proven red** by deleting the flag → `a person's own preferences, add-ons and startup file must not change a render`) plus a real render: `or tools start blender --input or-scene.py` → vp9 1280×720, 90 frames, 41 496 bytes, first and last frame differing | unit, integration |
| R14b | `crates/or_core/src/external_tools.rs::tests::the_manim_adapter_drives_its_own_cli_to_one_file` (the program is `python3`, the input is `py`, the output is `JobOutput::File`, there is no stitch, and the descriptor claims `Video` only; **proven red** by switching the output to `Folder` → `Manim muxes the video itself, so the job promises a file rather than a folder`) plus a real render: `or tools start manim --input scene.py` → 854×480 h264, 45 frames, 31 001 bytes, frame 0 and frame 44 differing | unit, integration |
| R14a | `crates/or_core/src/external_tools.rs::tests::the_rive_adapter_draws_with_the_official_runtime_it_builds` — the Rive entry as R14a states it: project-scoped, `package` NONE because the helper is a compiled program, a job whose program is `rive-render` with `riv` input and a FOLDER output and a stitch, a build recipe the product embeds that carries the pinned tag and the runtime's own feature macros, and `--version` able to report that tag. **Proven red** by giving the entry `package: Some("rive")`: `the Rive helper is a compiled program, so there is no package to install` | unit |
| R14a (staging) | `crates/or_tools/src/lib.rs::tests::{a_build_recipe_is_shipped_with_the_files_it_compiles, a_script_that_needs_nothing_else_ships_no_sources, a_setup_command_is_one_program_with_arguments}` — a build recipe ships its translation unit and headers, `main.cpp` includes each header so staging them is not decoration, the other three companions ship no sources, and the catalog's setup command is one program whose environment honours a checkout the person already has. **Proven red twice**: dropping `egl_context.hpp` (`left: ["main.cpp", "png_writer.hpp"]`) and restoring the `;`-chained form (`must not chain two commands: the setup runs ONE`) | unit |

| Criterion | Check | Kind |
|---|---|---|
| AC1, AC2 | `crates/or_core/src/external_tools.rs::catalog_ids_are_unique_and_described`, `::every_platform_has_an_install_command_for_machine_scoped_tools` | unit |
| AC3, AC4 | `::version_parsing_handles_real_banners`, `::a_ready_tool_must_answer_with_a_version` | unit |
| AC5 | `::a_missing_executable_is_reported_as_missing_not_failed` | unit |
| AC6 | `::a_project_scoped_tool_without_a_folder_is_not_claimed_installed`, `::a_folder_scoped_tool_is_answered_from_its_own_folder`, `::a_folder_without_a_package_still_probes_when_it_has_no_package_name` | unit |
| AC7 | `::a_tool_outside_its_platforms_is_unsupported` | unit |
| AC8 | `::structured_outputs_are_editable_and_video_is_not` | unit |
| AC9 | `crates/or_core/src/tool_provenance.rs::{a_record_round_trips_and_names_the_catalog_entry, an_unknown_tool_is_rejected_before_a_record_exists, a_record_without_a_command_or_output_is_rejected, the_sidecar_sits_beside_the_media}` | unit |
| AC10 | `crates/or_core/src/tool_provenance.rs::a_foreign_document_is_not_a_record` | unit |
| Panel | `apps/or_app/test/external_tools_panel_test.dart` (12 tests) | widget |

Recorded test gaps: no automated background-run test (start, poll, stop, exit-code
sentence) — the run record and wrapper behaviour are proven by hand on macOS; no
Windows wrapper run recorded, so the `%` escaping and `OR_COMPANION_DIR` paths are
**UNVERIFIED** there; no `lavfi` negative test asserting a preset is refused.

## Non-goals and rejected alternatives

- OR does not bundle, copy or redistribute a companion tool's runtime.
- No in-app installer and no silent download; installation stays an explicit
  command with its licence text.
- Rejected: probing a tool on a timer (it would spawn processes the user did not
  ask for); scanning the filesystem for executables (it would report tools that
  are not in the curated catalog); offering a `lavfi`-based test-pattern preset
  (it fails on Windows and on the shipped minimal FFmpeg).

## Open decisions

- **Background-run automation.** No automated test starts a job, watches it and
  asserts the closing sentence; the record format and the wrapper are exercised by
  hand. A wrapper-level test with a stand-in program would answer it.
- **Windows wrapper.** The `%`-escaping and `OR_COMPANION_DIR` paths are UNVERIFIED
  on Windows.
- **`lavfi` refusal.** The shipped FFmpeg has no `lavfi`, which is why no
  test-pattern preset exists; no test asserts that such a preset would be refused.
- **Catalog growth policy.** Whether new companion tools need a licence review gate
  in CI, or only in review, is undecided.
