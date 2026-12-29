# Schema 22 compatibility, missing media relink, and the desktop edit burst

**Date:** 2026-12-29
**Question:** after schema 22 (compact JSON header + binary blob store, media
over 2 MiB kept in the project's `media/` folder), what still read a `.orproj`
as plain JSON text, does the missing-media / relink flow work for a v22 file
whose `media/` folder is gone, and what actually made the desktop edit burst
climb RSS and stall commands?

## 1. Plain-JSON `.orproj` readers still present after schema 22

A scan of `crates/`, `scripts/` and `tools/` found four Python acceptance
checks and one ignored Rust lane reading the file as text:

| Reader | Fix |
|---|---|
| `scripts/acceptance_full_production_check.py`, `acceptance_code_video_check.py`, `acceptance_cinematic_check.py`, `acceptance_compositing.py` | read through the new `scripts/orproj_document.py` (`project_json` / `project_body`): whole-file JSON for schema ≤ 21, the header line before the first `\n` for schema 22 |
| `crates/or_core/tests/project_settings_roundtrip.rs` (ignored) | reads via `or_core::project_json_text` |
| `crates/or_ipc/tests/live_host.rs::direct_access_and_attached_ipc_share_one_session_history_save_and_events` | asserted on raw text `"name": "D"`, which a compact schema-22 file no longer contains; now parses `project_json_text` |

The CLI already decoded every `.orproj` path through `load_project_file` /
`ProjectFileSession` and `or_core::project_json_text`.

## 2. Real app open + save + reopen (copies under `/tmp`, isolated profile)

Desktop build, isolated `HOME`/`XDG_*`, `OR_OPEN_PROJECT` on the copy, web API
`/api/session`, `/api/project/snapshot`, `/api/save`:

| Project | v21 file → save | counts before → after | reopen v22 |
|---|---|---|---|
| Minh hoạ về AI | 13.3 MB → 392 KB, schema 22 | 3 tracks, 310 clips, 60 media, 5 markers | same ids, save again 49 ms |
| Features clone 2D to 3D | 5.0 MB → 3.7 MB, schema 22 | 5 tracks, 47 clips, 41 media, 3 scene3d | same ids, save again 49 ms |
| racing60 | → 5.5 MB, schema 22 | 1 track, 1 clip, 1 media (scene3d) | same id, save again 267 ms |
| last-lantern | → 1.5 MB, schema 22 | 4 tracks, 11 clips, 7 media, 1 scene3d | same, save again 38 ms |

(Clip counts in the snapshot are capped at 100 per track by the core page cap:
Minh hoạ reports 154 of 310 across 3 tracks.)

Saved files decode through `scripts/orproj_document.py` and through the app;
no parse error in the app log.

## 3. Missing `media/` folder on a v22 copy (> 2 MiB media)

`Minh hoạ về AI` saved to v22, then the `.orproj` copied alone to another `/tmp`
folder (no `media/`):

- The app opened it without error (session up, no crash, app log free of error
  lines). `media.list` reports **2 missing** rows (`c3f96118…`, `a5b6f7bc…` — the
  two project-owned WAVs over 2 MiB, now pointing at `/tmp/.../media/…` which is
  absent).
- `POST /api/media/relink-missing` with the files of the original `media/`
  folder: **relinked 2, skipped 0** in 110 ms; `media.list` then shows 0
  missing.
- The page's media rows now carry `source_available` (the query answers and
  `/api/media`/`/api/project/snapshot` annotate it; the remote gateway reads
  it), so the web page shows the same "Source file is missing" row and the
  "Relink N Missing…" batch the window does — before this it defaulted to
  available and offered no repair.

## 4. Desktop edit burst: RSS and command spikes

Instrumented the host lock (temporary `OR_LOCK_TRACE`, removed before commit)
while driving edits through the desktop app's web API (`project.rename` on a
`Minh hoạ về AI` copy, 250 ms apart).

Leftover before the fix (10 edits): RSS 589 → 682 streaming, HWM 718; commands
200–1100 ms.

Two root causes under the host lock:

1. `project.summary` → `ProjectFileSession::status_snapshot` decoded the
   canonical `.orproj` **twice** (`disk_revision()` then
   `inspect_project_recovery`) and the recovery sidecar once, on every call.
   `describe()` is called by the viewer's 16 ms `preview_tick`
   (`ensure_program` → `host.describe()`), so a 13 MB v21 project held the host
   lock ~35–40 ms of every 16 ms tick and any command queued behind it.
   `ORHOLD describe` 35–40 ms × 100+/s; `ORLOCK wait` up to 632 ms.
2. `_queueMediaPreviews` handed `_mediaPreviewQueue` the **whole media page** on
   every `project_changed`: the shell re-requested and re-read every thumbnail
   of the page (≈50 PNG decodes per edit).

Fixes: `status_snapshot` caches `disk_revision`/`recovery_status` by canonical
and sidecar file stamps and a miss loads the canonical once
(`inspect_recovery_against`); `_queueMediaPreviews` only queues the items whose
preview is missing (the plan already kept a ready preview of the same kind).

### After (same bench, desktop release build, 100 edits at 250 ms)

- command latency: min 9 ms, **p50 13 ms, p95 20 ms, max 42 ms**
- RSS: opens 578 MB; climbs during the burst with `RssAnon` (456 → ~640 MB) to
  a high-water mark **822–846 MB (HWM 887)** between edits 50–90, dips to 594
  at edit 100 (GC ran), and **settles to 558 MB** three seconds after the last
  edit — below the opening 578 MB.
- 30-edit burst: 589 → peak ~730, HWM 758, settle 547 MB.
- The climb is the Dart/Flutter heap the refresh allocates (clip pages, media
  page, rebuilds) and the AOT GC's lazy high-water mark, not a retained
  reference: it plateaus (822 / 846 / 838 / 806 / 846 / 839 for edits 50–90),
  a GC cycle returns it, and idle settles below the opening RSS. Repeated
  30-edit bursts open at the same 578–589 MB.

Headless (`--headless-web`, no Flutter UI) 25 edits: RSS flat 299–301 MB
(9–18 ms per command).
