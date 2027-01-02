# Tooling Inventory

Last reviewed: 2026-12-26

Purpose: repository scripts and machine-local tools, and which one answers a task.
Host commands: [operations/local-macos.md](../operations/local-macos.md),
[operations/local-lab.md](../operations/local-lab.md).

## Core loop tools

| Script | Use / output |
|---|---|
| `scripts/repo_state.sh` | branch, HEAD, upstream delta, changed/untracked paths, worktrees in one call; `--json` for parsers |
| `scripts/check-repo.sh` | source gate: required files, whitespace, licence, links/freshness/routing/claims, `or_core` deps, hermetic suites; quiet on pass (~10 lines), detail on fail. Finds `~/.cargo/bin` if PATH misses cargo. `OR_SKIP_ANDROID=1` skips Android suites (~13 s saved); `OR_REQUIRE_SHELLCHECK`/`OR_REQUIRE_NODE` fail on missing tools |
| `scripts/check-crate.sh <crate>` | targeted Rust gate: `fmt --check`, `check --all-targets`, tests; options `--filter <name>`, `--test <target>`, `--no-test`; auto `--test-threads=1` for `or_app_bridge`; loads FFmpeg libs from `FFMPEG_DIR`/cargo config; one line per stage, log tail only on fail |
| `scripts/acceptance.sh` | source gate + documented Rust/Flutter lanes + local performance budget |
| `scripts/check-locks.sh` | every committed `Cargo.lock` resolves `--locked --offline` |
| `scripts/check_doc_links.py`, `check_doc_freshness.sh`, `check_doc_routing.py`, `check_claims.py` | documentation/routing/claim gates (already run by `check-repo.sh`) |
| `scripts/check_or_core_deps.py` | keeps `or_core` free of GPU/media/audio/text/AI deps |
| `scripts/check_os_boundary.py` + `scripts/os-boundary-allowlist.txt` | fails new `cfg(target_os)` / `LD_LIBRARY_PATH` outside adapters/composition root; allowlist only shrinks |
| `scripts/check-lane-attributes.py`, `check-dart-doc-comments.py` | missing `#[test]`; detached Dart `///` blocks |
| `scripts/verify_pinned_assets.py` | pinned runtime download URL/size/SHA check; `--only`, `--check` |
| `scripts/or-garbage-clean.py` (installed `~/.local/bin/or-garbage-clean`) | reclaims OR's own build/dev garbage only: cargo `target/debug/incremental`, superseded `<lane>-<hash>` deps (newest per lane kept), `apps/or_app/build`, `.dart_tool/flutter_build`, dead `/tmp/or-*` entries and transport bundles whose heads are in the repo; `--deep` adds `hooks_runner` + `aeh-pub-cache`; `--dry-run` lists sizes; `--root` restricts to named verified OR checkouts; never touches sources, `.git`, projects, backups, toolchains, `/opt` or the running app |

## Measurement and probing

| Script | Use / gotcha |
|---|---|
| `scripts/or_ui.py` | drive real app by semantics, record transcript; `--target macos\|linux\|windows` (Windows needs `flutter.bat` + FFmpeg prefix on PATH; no raster surface) |
| `scripts/or_tree_outline.py` | one line per semantics node with rect/actions |
| `scripts/packaged_drive.py` | CoreGraphics mouse/keyboard driving of packaged macOS app |
| `scripts/or_export_probe.py`, `scripts/or-showcase-bench.py` | small export/showcase probes |
| `scripts/bench_quality.py` | local performance budget rows on macOS/Linux/Windows; Windows needs `FFMPEG_DIR` prefix; unmeasurable rows say UNVERIFIED |
| `scripts/bench_export.py` | portable export/render benchmark via bridge `export_media_benchmark`; exits 3 when a row cannot be measured |
| `scripts/probe_media_matrix.py` | container/codec fixture matrix through shipped FFmpeg + Rust import profile; codec truth read from `or_core/src/media_probe.rs` |

## Build, package, stage

| Script | Use |
|---|---|
| `scripts/build_macos_release.sh`, `build_macos_dmg.sh`, `package_local_macos_app.sh` | macOS build/bundle/DMG; local package is non-distributable |
| `scripts/stage_macos_ffmpeg.sh`, `configure_macos_cargo_for_ffmpeg.sh` | pinned LGPL FFmpeg 8.1.3 prefix and absolute rpath/FFMPEG_DIR |
| `scripts/build_linux_ffmpeg.sh`, `package_linux_deb.sh`, `package_linux_flatpak.sh` | Linux prefix/package; Flatpak sandbox runtime BLOCKED on this lab |
| `scripts/build_windows_ffmpeg.sh`, `stage_windows_bundle.ps1`, `windows_installer.iss` | Windows prefix/bundle/Inno installer |
| `scripts/stage_desktop_runtime.py` | stage Whisper engine, speech adapter, `or` CLI into any bundle; smoke starts when target matches host |
| `scripts/stage_codec_licences.sh` + `test_stage_codec_licences.py` | third-party licence tree in packages; x264 text only when linked |
| `scripts/build_desktop_export_codecs.sh`, `build_android_case_apks.sh` | desktop codec set; Android case APKs |
| `scripts/run_local_lane.sh`, `run_android_lane.sh`, `run_linux_ui_preflight.py`, `run_browser_lanes.sh`, `run_browser_boot.sh` | platform/preview lanes; readiness uses condition waits, not fixed sleeps |
| `scripts/record-hosted-evidence.sh` | record hosted run for current commit |
| `or build <deb|mac|windows>` (`crates/or_cli/src/commands/build.rs`) | one-command package per target: owns the adapter/codec/verifier/packager profile, fail-fast preflight, `--plan`/`--dry-run`/`--json`/`--ssh`; drives the per-OS scripts above |
| `scripts/or_build_and_test.py <deb|mac|windows>` | `or build` → stage a fresh app dir from the package → `or test`; `--install` after a passing test; one Python 3 file on all three hosts; `--fast` passes `or test --fast` |
| `scripts/or_fleet.py --deb --mac-ssh HOST --win-ssh HOST [--fast] [--json]` | optional parallel build+test on several hosts; ~5 s ssh probe reports a sleeping host `offline` at once, merges one JSON (`targets[]`, summary); local target default |
| `or test <os> --fast` | daily-dev loop: core checks in ~9 s; JSON `mode: "fast"`, heavy checks `skipped_fast` (never `pass`); full `or test` unchanged |

## Acceptance builders

Each builds a real project, exports it, measures the delivered file, prints one
`RESULT:` line, exits non-zero on failure. Shared prologue:
`scripts/acceptance-common.sh`; `OR_ACCEPTANCE_DIR`, `OR_ACCEPTANCE_OR`, `FFMPEG`.

| Builder | Proves |
|---|---|
| `acceptance_compositing.sh` | layers, stills, title, blend, mask, grade, transition survive two export layouts (pixel-asserted) |
| `acceptance_cinematic.sh` | cuts, ramps, freeze, transition, sound design in delivered file |
| `acceptance_audio.sh` | cue audibility, continuous bed, ducking/EQ on decoded samples |
| `acceptance_code_video.sh` | four code sources become scenes, enter timeline, accept edit verbs |
| `acceptance_full_production.sh` | all pillars in one project, reopen, one edit changes only what it touched |

## Machine-local

| Tool | Use |
|---|---|
| CodeGraph (`codegraph`) | indexed symbol/source/relationship lookup; `.codegraph/` untracked |
| `dsh-tool-router` plugin | keep heavy schemas/skill catalogues out of every request |
| Playwright (`playwright-cli`) | inspect rendered page instead of guessing |
| Ponytail | small necessary implementation with correctness checks |

Third-party agent tooling is reviewed before installation; do not stack overlapping
instruction suites.

## Hosted CI

`install-smoke.yml` (published package install/start), `repo-hygiene.yml`
(repo gate), `release-gate`; platform verification matrix runs cheap lanes and
native builds per release tag. See [operations/local-gate.md](../operations/local-gate.md).

## Related

- [testing.md](testing.md)
- [operations/local-macos.md](../operations/local-macos.md)
- [operations/ui-harness.md](../operations/ui-harness.md)
