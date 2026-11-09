# Local-perfection pass — handover to the next session

Written 2026-11-10 00:47 (+07) because this session is nearly out of context.
Goal: `goal-cf6a8457-045c-4f3c-afa5-3250bf56f145` (paused, not complete).
Mission text: owner message of 2026-11-09 23:14 (six items, local only, no GitHub
release until the owner says the local result is complete).

## Where the tree is

- `origin/main` = `50d20202bf…` (the last published state, tag `v0.1.29`).
- Local `main` = `69b1a798` plus one uncommitted doc change (this file and the
  "Platform technology layer" section of `local-perfection-checkpoint.md`).
- 13 local commits, none pushed, none released:
  `3131a8f5`, `aea97b4d`, `4254938e`, `9d1d0055`, `03abc1d3`, `1781adc3`,
  `6cd919e7`, `bc7effe2`, `eb62c348`, `469734b1`, `55801e0e`, `9da24165`,
  `69b1a798`.
- Debian `~/or-mission` and Windows `C:/Users/hp/src/or-mission` were synced to
  `69b1a798` with a local bundle (`git bundle create /tmp/x.bundle HEAD`, then
  `git fetch /tmp/x.bundle HEAD && git merge --ff-only FETCH_HEAD`). This is a
  local file copy, not a push.

## Goal items, honestly

1. **SVG in-product — DONE.** `crates/or_media/src/svg.rs` (resvg 0.49,
   shrink-only, 4 tests), `MediaImportError::Vector` /
   `VECTOR_IMPORT_FAILED`, `rasterize_if_vector` in
   `crates/or_app_bridge/src/api/project.rs`, `svg` in the folder picker,
   journey `scripts/ui_scenarios/vector-import.json` PASS. The catalog was cut
   from ten rows to the four the product runs (`ffmpeg`, `node`, `lottie`,
   `gltf`).
2. **Companion UI — PARTIAL.** One-click `Set up here` / `Run setup again`
   with streamed output, `Setting up…`, `Uninstall`, install into
   `<app support>/companions/<id>` and renderers resolving from there
   (`OR_COMPANION_DIR`). Still missing: **start / stop / background running**
   for a long-lived companion (needs a Rust `CompanionProcess` record), and a
   ready-state that says what the tool is for once installed.
3. **Native technology layer — DONE and recorded.** Encoder candidates are
   `cfg(target_os)`-gated (`crates/or_media/src/encoder.rs:58-64`), VAAPI is
   unreachable off Linux, graphics backends come from
   `RenderDevice::compiled_backend_names()` with unknown names rejected, and
   decode has no hardware path at all (see the checkpoint section).
4. **Three-host UI/UX walk — NOT STARTED this round.** The earlier 22-journey
   pass belongs to `bd6f6f11`; the local commits above changed the tools panel,
   the motion panel, the vector import and the export failure copy, so those
   surfaces need re-walking on all three hosts.
5. **Real-project benchmark — IN PROGRESS.** See the table below.
6. **Local only — kept.** No push, tag, PR or release from this session.

## Real-project benchmark (`/Users/meomeo/Movies/13.orproj`)

Project: schema 9, 93 media (34 FFV1 1920x1080 30 fps video, 194 captions,
audio), 9000 frames, 30/1.

| host | profile | quality | fps | seconds | bytes |
| --- | --- | --- | --- | --- | --- |
| macOS M5 | MP4 H.264/AAC | Quality | **89.9** | 100.096 | 43,001,495 |
| macOS M5 | WebM VP9/Opus | Quality | **12.7** | 706.244 | 15,361,141 |
| macOS M5 | WebM VP9/Opus | Speed | **14.4** | 624.737 | 21,312,730 |
| macOS M5 | FFV1/PCM | Quality | **13.0** | 693.354 | 528,705,520 |
| Debian i5-13500T | MP4 H.264/AAC | Quality | **77.3** | 116.382 | 52,455,422 |

Reading: MP4 is hardware-assisted on macOS (VideoToolbox) and roughly 7× faster
than VP9. WebM cannot use hardware at all — Apple Silicon has no VP9 encoder and
libvpx is already told `threads` (≤16) + `row-mt=1` with `cpu-used 4`,
`deadline good`; the Speed profile (`cpu-used 8`, `realtime`) only moves 12.7 →
14.4 fps, so the ceiling is the encoder itself, not the pipeline. FFV1/PCM is
lossless and lands at 13.0 fps with a 528 MB file, i.e. archiving a 5-minute
project costs ~11.5 minutes and half a gigabyte. Debian's MP4 is software
(libx264, no VAAPI path on that Intel host at Quality) at 77.3 fps.

Still missing for item 5: Debian WebM and FFV1 (running at handover time), and
the whole Windows column.

### How to reproduce on Debian (the media are not on that host)

```bash
# from macOS
rsync -az "<app support>/…/build/renders" debian:/home/huou07/bench-media/build/
rsync -az "<app support>/…/build/narration" debian:/home/huou07/bench-media/build/
scp "<app support>/…/work/deepseek-harness/bed-minus6.wav" debian:/home/huou07/bench-media/build/
# rewrite file:///Users/meomeo/…/build/  ->  file:///home/huou07/bench-media/build/
scp /tmp/13-debian.orproj debian:/home/huou07/bench-media/13-debian.orproj
# on Debian
cd ~/or-mission && cargo test -q -p or_app_bridge --lib --no-run
LD_LIBRARY_PATH=$HOME/or-build/ffmpeg-8.1.3-install/lib \
FFMPEG_INSTALL_PREFIX=$HOME/or-build/ffmpeg-8.1.3-install \
OR_PROJECT_BENCH=/home/huou07/bench-media/13-debian.orproj \
OR_PROJECT_BENCH_PROFILE=mp4 \
  target/debug/deps/or_app_bridge-<hash> --ignored --nocapture export_project_benchmark
```

Result prefix is `OR_EXPORT_PROJECT ` (not `OR_PROJECT_BENCH`), with
`profile=`, `frames=`, `bytes=`, `seconds=`, `fps=`. `OR_PROJECT_BENCH_QUALITY`
takes `quality|speed`, `OR_PROJECT_BENCH_SHORT_SIDE` shrinks the canvas.

## Running jobs at handover

- Debian `/tmp/deb_proj.sh` is working through `mp4 → webm → mkv` and writes
  `/tmp/pbdeb-<profile>.log` (`EXIT_<profile>=` marks a finished row). mp4 is
  done at 77.3 fps; webm was encoding when this was written; mkv follows.
- Nothing is running on macOS or Windows.

## Next steps in order

1. Read the Debian webm/mkv rows from `/tmp/pbdeb-*.log`, then run the same
   three profiles on Windows (media + rewritten project, same recipe; the
   scheduled-task colour of the Windows host is documented in
   `docs/operations/local-lab.md`).
2. Write the three-host table into `docs/reference/export-performance.md` with
   the conditions (same project, same fixture revision, debug bench binary) and
   the WebM ceiling explanation above. Do not compare these numbers with the
   1080p-fixture rows without saying the workload differs.
3. Finish item 2's missing half: a Rust `CompanionProcess` record plus
   start/stop in `apps/or_app/lib/updates/external_tools_panel.dart`, with a
   journey that starts and stops a companion through the UI.
4. Re-walk the app on all three hosts (item 4) with the harness, one journey at
   a time, and screenshot the surfaces the local commits touched: tools panel,
   motion panel, vector import, export failure notice.
5. Only after the owner says the local result is complete: the release path is
   the `release-0.1.30` throwaway branch + PR + `release-gate` +
   `git push origin <sha>:refs/heads/main`, exactly as for 0.1.29.

## Traps that cost time in this session

- `grep '^OR_EXPORT_BENCH'` misses the project benchmark: it prints
  `OR_EXPORT_PROJECT`.
- macOS drops `DYLD_*` when the parent is a protected binary; export
  `DYLD_FALLBACK_LIBRARY_PATH` from inside the script.
- `br#"…"#` in Rust ends at `"#` inside an SVG attribute — use `br##"…"##`.
- Never regex-strip instrumentation out of a function body; it deleted two
  packet filters and cost a file restore.
- `git checkout -- <paths>` is blocked by the safety net; use `git stash push`.
- A journey run fails with `Failed to foreground app; open returned 1` when an
  installed `/Applications/.../or_app` is open, and two concurrent runs lock
  `XCBuildData/build.db`.
