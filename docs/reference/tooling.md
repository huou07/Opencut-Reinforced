# Tooling Inventory

Last reviewed: 2026-12-05

Scope: the scripts and machine-local tools an agent uses, and what each is for.
Host-specific commands are in [operations/local-macos.md](../operations/local-macos.md).

## Repository scripts

| Script | Purpose |
|---|---|
| `scripts/repo_state.sh` | the checkout state the work loop opens with — branch, HEAD subject, upstream ahead/behind, changed paths, untracked paths and worktrees — in one call and ~25 lines; `--json` for a parsing caller. It answers "what is the state of this tree" in one step instead of the `git status` / `git log` / `git diff` round trip |
| `scripts/check-repo.sh` | source gate: required files, whitespace, licence, link/freshness/claim checks, `or_core` dependency boundary, shellcheck. Prints one line per gate and none per passing document, so a clean run is ~95 lines and ~23 s on a 1,425-file tree; it answers "did anything break" in one call, which is why `check_doc_links.py`, `check_doc_routing.py` and `check_claims.py` do not need to be run again beside it. Android-specific hermetic suites (SAF report, JNI bridge, registration epoch, emulator start, preview runner) sit behind `OR_SKIP_ANDROID=1`: with it set the gate finishes in ~5 s instead of ~23 s and prints one SKIP line naming what went unverified. The default stays "run", so a hosted lane cannot lose Android coverage by forgetting a flag. The two satellite catalogues' own suites (`node --test test` in `tooling/or-agent-workspace` and `tooling/dsh-or-skills`) run here too, because nothing else ran them: the agent bundle shipped three releases behind its source (evidence section 126). `node` absent warns, `OR_REQUIRE_NODE` fails. The shell lint is only as broad as the host: with the tool installed it lints every `scripts/*.sh` (following `source` directives), without it prints a WARN naming how many went unlinted, and under `OR_REQUIRE_SHELLCHECK` it fails instead of warning, so a hosted lane cannot pass on an unlinted tree. |
| `scripts/acceptance.sh` | source gate plus documented Rust/Flutter lanes and the local performance budget |
| `scripts/check-locks.sh` | resolve every committed `Cargo.lock` with `cargo metadata --locked --offline`, so a workspace version bump that was not carried into `tools/ffmpeg-link-probe/Cargo.lock` fails here instead of in the hosted Rust lane |
| `scripts/verify_pinned_assets.py` | check every pinned runtime download against the release it names: it reads the URL, byte count and SHA-256 out of `apps/or_app/lib/updates/resource_center.dart` and streams each archive from GitHub, so a stale constant fails here instead of when a user clicks Install; `--only` narrows to one archive and `--check` prints the recorded values without touching the network |
| `scripts/or_ui.py` | drive the real app by semantics and record a transcript; `--target macos|linux|windows`, where the Windows run needs `flutter.bat` and the FFmpeg prefix on `PATH` and records `shot-*.png.unavailable.txt` in place of an image (no raster surface in that test binding) |
| `scripts/or_tree_outline.py` | one line per semantics node with rect and actions |
| `scripts/packaged_drive.py` | CoreGraphics mouse/keyboard driving of the packaged app |
| `scripts/bench_quality.py` | local performance budget rows on macOS, Linux and Windows; on Windows the FFmpeg prefix `bin` must be reachable (the tool prepends it) or the export lane dies with `STATUS_DLL_NOT_FOUND`, and `command.*` stays unverified unless a helper with lavfi is on `PATH` — rows that cannot be measured say so instead of reporting a number |
| `scripts/probe_media_matrix.py` | measure the media matrix: build one fixture per container/codec, probe and decode it with the shipped FFmpeg, apply the Rust import profile, and emit a table or JSON; codec truth is read out of `crates/or_core/src/media_probe.rs` so the probe cannot drift |
| `scripts/bench_export.py` | portable export/render benchmark: `decode.<profile>`, `render.<profile>` and `full.<profile>` rows for mp4/webm/mkv at one picture size, driven through the bridge test `export_media_benchmark`; resolves the FFmpeg prefix from `FFMPEG_DIR`, the cargo config, or the known prefixes, runs the test binary directly with the library path it needs, and exits 3 when a row cannot be measured |
| `scripts/build_macos_release.sh` | build/package/codesign the macOS bundle with bridge hash check; a packaged local bundle also carries the `or` CLI the assistant edits through |
| `scripts/stage_macos_ffmpeg.sh` | build the pinned LGPL FFmpeg 8.1.3 prefix (codec sources, packaged helpers, VideoToolbox) that macOS app packaging consumes |
| `scripts/configure_macos_cargo_for_ffmpeg.sh` | pin macOS builds to that prefix: writes `~/.cargo/config.toml` with an **absolute** `-Wl,-rpath,<prefix>/lib` plus `FFMPEG_DIR`/`PKG_CONFIG_PATH`, because SIP strips `DYLD_*` from `/bin/bash` and `/usr/bin/timeout` and so from every lane `scripts/acceptance.sh` runs |
| `scripts/build_linux_ffmpeg.sh` | build the Linux FFmpeg 8.1.3 prefix from the repository recipe: pinned x264, VAAPI and NVENC, asserts the encoders compiled in `config_components.h`, verifies the helper binaries and records the build info; the linux CI lane calls it |
| `scripts/build_windows_ffmpeg.sh` | build the Windows prefix with Media Foundation (`h264_mf`), NVENC, VP9 and AAC; requires the codec prefix to carry `ffnvcodec.pc` first |
| `scripts/check_doc_links.py`, `scripts/check_doc_freshness.sh`, `scripts/check_doc_routing.py`, `scripts/check_claims.py` | documentation, routing and claim gates |
| `scripts/check_or_core_deps.py` | keeps `or_core` free of GPU/media/audio/text/AI dependencies |
| `scripts/check-lane-attributes.py` | fails a Rust test function that asserts but lost its `#[test]`, which `cargo test` reports as every OTHER lane green; inserting a function by anchoring on the text above another one is what consumes the attribute |
| `scripts/check-dart-doc-comments.py` | fails a Dart `///` block that is not attached to the declaration it describes: a block followed by a blank line, two blocks above one declaration, or two summaries concatenated with no `///` blank line. `flutter analyze` and `dart format` accept all three silently, and the third makes a function read as documented by two strangers; `scripts/test_check_dart_doc_comments.py` feeds the reader twelve cases |
| `scripts/run_local_lane.sh`, `scripts/run_android_lane.sh` | platform lanes for future/other-platform work |
| `scripts/stage_desktop_runtime.py` | stage the pinned Whisper engine, the speech adapter and the `or` CLI into any desktop bundle, then start the staged binaries when the target matches the host; the one copy rule for macOS, Linux and Windows |
| `scripts/test_stage_desktop_runtime.py` | checks that the stager produces the same payload for Linux and Windows bundles and that its smoke check reports a binary that cannot start |
| `scripts/stage_codec_licences.sh` / `scripts/test_stage_codec_licences.py` | stage the third-party licence tree into a package and check that the x264 text is present only when the Linux build linked it |
| `scripts/windows_installer.iss` | Inno Setup 6 definition for the per-user Windows installer: `{localappdata}\Programs\Opencut Reinforced`, no administrator prompt, close-and-restart support for in-place updates |
| `scripts/record-hosted-evidence.sh` | record a hosted run for the current commit |
| `tooling/or-agent-workspace/build.mjs` | pack the installed assistant workspace into its Flutter asset; `node --test` beside it guards drift |

## Acceptance-project builders

Five scripts build one real project each and measure the exported file, rather
than trusting the timeline. Each prints a `RESULT:` line and exits non-zero when
a claim fails, so one call answers "does this capability still hold end to end".

| Builder | What it proves |
|---|---|
| `scripts/acceptance_compositing.sh` | four layers, six stills, a title, a blend mode, a mask, a grade and a transition survive two export layouts, asserted on the composite's pixels |
| `scripts/acceptance_cinematic.sh` | cuts, ramps, a freeze, a transition and a sound design hold in the delivered file |
| `scripts/acceptance_audio.sh` | every cue is audible where it was placed, a bed is continuous, ducking and EQ reach the decoded samples |
| `scripts/acceptance_code_video.sh` | four code sources become scenes that enter the timeline and still take editing verbs |
| `scripts/acceptance_full_production.sh` | one project holds every pillar, survives a reopen, and one edit changes only what it touched |

All five share `scripts/acceptance-common.sh` (root, `or`, scratch workdir,
FFmpeg lookup, `--keep`), so a change to how they locate the CLI or clean up is
one edit. `OR_ACCEPTANCE_DIR` reuses a workdir, `OR_ACCEPTANCE_OR` points at
another CLI, `FFMPEG` overrides the encoder. The `*_measure.sh` / `*_check.py`
halves stay separate so a measurement can be re-run against an existing project.

## Packaging and journey scripts

| Script | Purpose |
|---|---|
| `scripts/package_local_macos_app.sh` | package the local app bundle without release signing; omits third-party notices, so it is not a distributable |
| `scripts/build_macos_dmg.sh` | the distributable Apple Silicon disk image; refuses a non-arm64 host and a missing pinned FFmpeg prefix |
| `scripts/package_linux_deb.sh` | build the `.deb` around a staged Linux bundle |
| `scripts/build_desktop_export_codecs.sh` | build the desktop export codec set the bundle ships |
| `scripts/run_linux_ui_preflight.py` | one bounded Linux editor journey under Xvfb; `--exec` runs one command in the same prepared environment and never claims acceptance |
| `scripts/run_packaged_desktop_journey.py` | run the desktop product journey twice in a clean helper environment and compare |
| `scripts/ffmpeg_configure_args.py` | print the FFmpeg configure-argument groups the workflow declares |

## Machine-local tools

| Tool | Use |
|---|---|
| CodeGraph (`codegraph`) | indexed symbol/source/relationship lookup; index lives in `.codegraph/` and is never committed |
| `dsh-tool-router` plugin | keeps heavy tool schemas and skill catalogues out of every request; expose them via `tool_search`, `tool_call`, `skill_search` |
| Playwright (`playwright-cli`) | inspect a rendered page (the HTML prototype) instead of guessing |
| Ponytail | prefer small necessary implementations while keeping correctness checks |

Third-party agent tooling must be reviewed before installation; do not install
overlapping instruction suites by default.

## Hosted CI jobs

Repository hygiene; Rust checks; Flutter static and widget checks; macOS native
build and bridge smoke; Linux native build; Windows native build; Android APK
build with SAF preview journey; Developer Preview packaging. These are the
canonical native and packaged evidence.

## Related

- [testing.md](testing.md)
- [operations/local-macos.md](../operations/local-macos.md)
- [operations/ui-harness.md](../operations/ui-harness.md)
