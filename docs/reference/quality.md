# Quality Bar

Last reviewed: 2026-12-26

Purpose: attributes OR holds itself to, how each is measured, known gaps.
Detailed dated measurements live in [docs/evidence/](../evidence/README.md); dated
narrative removed from this page is in the archive delivery log.

## Attributes

| Attribute | Target | Measured by | Gate |
|---|---|---|---|
| Correctness | acceptance journeys pass | `bash scripts/acceptance.sh` | acceptance |
| Source hygiene | required files, whitespace, docs/links/routing/claims, `or_core` boundary | `bash scripts/check-repo.sh` | verify |
| Performance | bounded local budget rows (process, command, project file, render frame, queue priority) on named host class | `python3 scripts/bench_quality.py` | acceptance |
| Reliability | save/reopen, undo/redo, autosave/recovery in named journeys | widget + UI journeys | acceptance/hosted |
| Preview/export parity | viewer RGBA and encoder NV12 decode to same picture (PSNR ≥ 30 dB, ink centroid ≤ 0.5 px, black stays black) | `cargo test -p or_render --test preview_export_parity` (62.60 dB M5/Intel UHD 770) | local Rust |
| Accessibility/UX | 4.5:1 text-fill contrast, ≥11 px type, 24/44 px hit areas, keyboard alternatives | `docs/design/ux-invariants.md`, `apps/or_app/test/color_contrast_test.dart` | widget |
| Security | no secrets tracked; dependency boundary enforced | `gitleaks detect`, `check_or_core_deps.py` | acceptance/hosted |
| Compatibility | macOS/Windows/Linux/Android hosted jobs | CI matrix | hosted |
| Maintainability | links resolve, current docs dated, claims resolve to a commit | doc/claim gates | verify |

## Measured anchors (current)

| Claim | Value | Evidence |
|---|---|---|
| 1080p H.264 session round trip | 360 frames, adjacent frames differ, audio AAC stereo; submit 1.521 s (not encode speed) | `docs/evidence/2026-12-02/a-real-1080p-export-through-the-session.md` |
| 2000-clip project open / first clip page | 9.70 ms / 0.01 ms (Debian release `51a5cb96`); debug was 126 ms | `docs/evidence/2026-12-02/what-a-big-project-costs.md` |
| Preview snapshot | 0.09 µs without scopes, 20.16 µs with 151 552-byte payload (M5 `160e4058`) | `docs/evidence/2026-11-16/preview-snapshot-cost.md` |
| Mount-drift guard | 118 widget classes with `on…` params; 8 differing mounts, 6 documented; 2 s source scan | `apps/or_app/test/mount_drift_test.dart` |
| Three-host budget | 13 rows PASS on Debian 13 + macOS M5 at `733d2434`; Windows 30/31 at `7ecf7241` after env fixes | this page below |

### Budget rows at one commit (2026-12-08, debug unless noted)

| Row | Debian 13 (i5-13500T/UHD 770) | macOS (M5/Metal) | Windows 11 (Core 5 120U) |
|---|---|---|---|
| `cli-cold-start` | 3.4 ms best | 5.3 ms best | 78.0 ms best |
| `ffmpeg-export` | 53.4 ms best | 20.1 ms best | 63.3 ms best |
| `export-throughput` | 187 fps | 521 fps | 158 fps |
| `command.create` p95 | 0.071 ms | 9.055 ms (APFS publish) | 4.497 ms (NTFS publish) |
| `command.import` p95 | 3.604 ms | 12.259 ms | 55.766 ms |
| `command.add_clip` p95 | 0.033 ms | 0.031 ms | 0.046 ms |
| `project-save` p95 | 18.310 ms | 22.249 ms | 93.460 ms |
| `project-open` p95 | 11.317 ms | 14.589 ms | 45.668 ms |
| `command.audio_cleanup` p95 | 203.868 ms | 230.605 ms | 257.930 ms |
| `command.slide` p95 | 0.666 ms | 0.375 ms | 2.185 ms |
| `motion-rasterize-frame` p95 | 53.739 ms | 53.691 ms | 253.931 ms |
| `motion-scene-profile` p50 | 83.982 ms | 25.749 ms | 105.700 ms |
| `render-frame-time` p95 | 1.631 ms (UHD 770/Vulkan) | 1.684 ms (M5/Metal) | 1.157 ms (Intel Graphics/Vulkan) |
| `queue-priority` ratio | 1.29 | 1.07 | 1.08 |

Interpretation rules: filesystem rows (`command.create`, `project-open/save`) are
host filesystem costs (APFS/NTFS vs ext4), not code regressions; `render-frame-time`
is within 3 % across Metal/Vulkan stacks; `export-throughput` reflects the host's
FFmpeg build; harness wall clock is not user latency (debug binding + polls).

## Performance discipline

- A performance claim needs workload, source/build, codec/backend, machine and
  measured result. Never reuse Debian calibration numbers as M5 numbers.
- **A decision that turns on a millisecond must be measured in `--release`, and
  the lane must print its profile.** Two debug-build numbers previously reached a
  decision; release showed CPU effect rows 25× cheaper.
- `scripts/bench_quality.py` rows carry `host run` and recorded per-host
  baselines/ceilings (APFS/NTFS publish, Windows CPU raster). Do not raise a
  default threshold to fit a host; record a per-host baseline with its measurement.
- `queue-priority` compares noisy samples: 120 frames/phase; one breach is a
  rerun signal, not a starvation claim by itself.
- Rejected optimisations and why: [performance/rejected-experiments.md](performance/rejected-experiments.md).

## Cross-cutting invariants

| Invariant | Rule |
|---|---|
| Harness timing | Harness block time includes `_settle()` (~340 ms) and poll loops; use `"settle": false` for measured blocks and in-app timers before claiming open/paging cost. Sink timers to app temp, not `/tmp` |
| Flaky assistant lane | `assistant-motion` can fail once on a cold external harness spawn; rerun once before investigating |
| Local-noise budgets | `command.audio_cleanup` and similar scheduled rows are regression guards, not cross-host comparisons |
| UI invariants | Contrast/type/hit-area/keyboard rules are enforced by widget tests and [design/ux-invariants.md](../design/ux-invariants.md) |
| Native claims | Local host evidence is not a hosted cross-platform claim |

## Known gaps

| Gap | Status / missing condition |
|---|---|
| Flatpak sandbox runtime | BLOCKED on this lab (`bwrap` cannot create namespaces: `CapEff=0`); package builds/installs only. The Flatpak is built from the same staged release bundle as the `.deb` (payload parity enforced by `package_linux_flatpak.sh`), with `--filesystem=home;/media;/run/media`, bundled espeak-ng, and an honest refusal for the ACP harness; none of the in-sandbox flows have been run under `flatpak run` here — they need a host/CI with `bwrap` namespaces |
| Linux `.deb` clean install (2026-12-30) | **verified on this host**: `apt install ./<deb>` from a clean user state — headless web/Web Remote, Desktop GUI, Home panels, v21/v22 projects, timeline edits, recovery, preview/3D, export with fps, upload/download, CLI, assistant, model catalogue; builder paths/RUNPATHs sanitised, no `libdartjni.so`/`libjvm.so`, speech runtime install atomic, TTS/VieNeu without git, one-click caption runtime install, catalog AI-model download, sandbox companion refusal, `WEB_NO_PROJECT` at Home. Flatpak-side equivalents of these flows are unit/static-tested only (see the row above) |
| NVIDIA/AMD rates | UNVERIFIED: no such device on the three hosts; detection/fallback/encoder ladder tested |
| Packaged-app surface | Thinner than debug lane: install, launch, `or version`, `or tools list`, one export |
| Phone-width timeline lane | 48 px lanes at 320 px (4:2 split + 272 px header); two fixes reverted for measured regressions; scroll works |
| Pacing budget | Engine frame timings fail `editor-frames.json` over budget, but under Flutter test binding (no vsync/GPU window budget) |
| Hardware decode/VP9/Android audio | Not implemented; MP4 hardware encode + GPU colour conversion exist (ADR 0011) |
| Media/library/install | Representative camera media, large libraries, physical-device performance, clean-machine install/upgrade/uninstall unverified |
| Largest sources | Active split list in [roadmap.md](roadmap.md); matte cache, render shaders/readback and export destination already extracted |

## Evidence rules

- `scripts/check-repo.sh` is the source gate; `scripts/acceptance.sh` adds Rust and
  Flutter lanes.
- A skipped/missing/unavailable check is `UNVERIFIED`, never PASS.
- Hosted CI is the only authority for native/packaged/cross-platform claims.
- Interface behaviour and interaction performance are part of the bar.

## Related

- [testing.md](testing.md)
- [operations/verification.md](../operations/verification.md)
- [export-performance.md](export-performance.md)
