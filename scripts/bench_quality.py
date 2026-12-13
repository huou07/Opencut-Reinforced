#!/usr/bin/env python3
"""Bounded local performance budget for OR's named host class.

One small, explicit budget instead of none. Every row is measured end to end on
the host named below, reports the distribution it observed, states what it does
not establish, and fails the gate when a deliberate regression is injected.

Rows
----
``cli-cold-start``      a fresh ``or version --json`` process.
``ffmpeg-export``       the ignored ``software_export`` WebM lane.
``export-throughput``   frames per second derived from that same lane.
``command.*``           the canonical command path on a 200-clip project:
                        create, import, add track, add clip, trim, split, undo
                        and the two reads a seek performs.
``project-open``        loading that project file from disk.
``project-save``        publishing it atomically.
``render-frame-time``   a 640x360 offscreen ``or_render`` frame (submission plus
                        readback) on the host's real GPU.
``queue-priority``      that same frame while the job pool runs CPU-bound
                        opportunistic work, so "playback outranks analysis" is
                        measured rather than asserted.

Method and limits
-----------------
* ``best-of-N`` for the process rows, ``p95`` for the in-process ones. A
  best-case bound stays honest on a host busy with sibling builds while a
  systematic regression still trips; a p95 bound is what a user feels.
* Command, project and render rows run in-process debug builds. They are a
  regression guard for OR's own code, not a claim about a release build.
* A software rasteriser is reported as software and is never a GPU or device
  performance claim. The adapter name, driver and backend are printed with the
  render rows.
* A breached row beside a contended host is a measurement to repeat, not
  automatically a product regression; the report prints MemAvailable and any
  foreign Gradle/Kotlin daemon so the difference is visible.

Calibration host (named in ``docs/reference/quality.md``): Debian 13 (trixie) x86_64
OptiPlex-class workstation, 13th Gen Intel Core i5-13500T, 15 GiB RAM, NVMe SSD,
Intel UHD 770 through Vulkan. Baselines measured 2026-10-18. Hosted runners keep
their own thresholds and this script never runs there.

Testing the budget itself: ``OR_BENCH_INJECT_SLEEP_MS=<ms>`` adds a real delay in
front of the timed CLI command, and ``OR_BENCH_ONLY=<row,row>`` selects rows.
``scripts/test_bench_quality.py`` uses the first to prove a genuine regression
trips the unmodified thresholds.

Exit codes: 0 every measured row is inside budget, 1 a row breached it or a lane
failed, 3 a row could not be measured on this host.
"""
from __future__ import annotations

import argparse
import glob
import json
import os
import platform
import shutil
import statistics
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# The prebuilt test binaries link FFmpeg dynamically and carry no rpath, so a
# run started outside `cargo test` needs the build prefix on the library search
# path. Reuse the resolution `bench_export.py` already owns instead of keeping a
# second copy of the prefix rules.
sys.path.insert(0, str(Path(__file__).resolve().parent))
from bench_export import _configured_prefix, _runtime_env  # noqa: E402

_RUNTIME_ENV = _runtime_env(_configured_prefix())
# A row may launch a *different* ffmpeg (the clean-up fixture generator), and
# forcing our prefix through DYLD_LIBRARY_PATH would make that child load the
# wrong libav set. A fallback path satisfies our own test binaries without
# overriding a child's own resolution.
# The shared helper also prepends the FFmpeg prefix's `bin` to PATH. That would
# shadow the host's own `ffmpeg` for rows that need a general-purpose helper
# (the clean-up fixture), so keep the caller's PATH and only add libraries.
_runtime_path = os.environ.get("PATH", _RUNTIME_ENV.get("PATH", ""))
if os.name == "nt":
    # Windows resolves DLLs through PATH and has no LD_LIBRARY_PATH equivalent, so
    # the FFmpeg prefix has to stay reachable or the test binaries fail with
    # STATUS_DLL_NOT_FOUND. It is appended, so a general-purpose `ffmpeg` earlier
    # on the caller's PATH still wins for the rows that need one.
    _configured = _configured_prefix()
    _ffmpeg_bin = str(_configured / "bin") if _configured is not None else ""
    if _ffmpeg_bin and _ffmpeg_bin not in _runtime_path:
        # Prepended, not appended: a toolchain directory earlier on PATH can carry a
        # different `avcodec-*.dll`, and the loader then finds the wrong soname set
        # first and fails with STATUS_DLL_NOT_FOUND.
        _runtime_path = (
            _ffmpeg_bin + os.pathsep + _runtime_path if _runtime_path else _ffmpeg_bin
        )
_RUNTIME_ENV["PATH"] = _runtime_path

# `media.add` spawns an ffprobe, and WHICH one decides the row's number by more than an
# order of magnitude. Measured on the Debian host: the packaged helper links ten shared
# libraries and answers in 0.55 ms, while the distribution's own `/usr/bin/ffprobe` links
# **212** and answers in 38.8 ms — the dynamic loader, not the probe. Unpinned, the row
# therefore measures whatever the host happens to have on PATH and read 40.6 ms p50
# against a 14.3 ms baseline, which looks like a 2.8x regression in the product and is
# entirely the host's ffprobe.
#
# The row claims to measure `media.add after a real ffprobe`, so it pins the helper this
# build would SHIP — the same one `media_helpers::ffprobe_executable` prefers beside the
# binary. A host without the prefix keeps its own PATH and its own number.
_configured_for_probe = _configured_prefix()
if _configured_for_probe is not None:
    _shipped_probe = _configured_for_probe / "bin" / ("ffprobe.exe" if os.name == "nt" else "ffprobe")
    if _shipped_probe.is_file():
        _RUNTIME_ENV["OR_FFPROBE_PATH"] = str(_shipped_probe)
_forced_dyld = _RUNTIME_ENV.pop("DYLD_LIBRARY_PATH", "")
if _forced_dyld:
    _existing = _RUNTIME_ENV.get("DYLD_FALLBACK_LIBRARY_PATH", "")
    _RUNTIME_ENV["DYLD_FALLBACK_LIBRARY_PATH"] = _forced_dyld + (
        os.pathsep + _existing if _existing else ""
    )

# The calibration host is still the Debian box the thresholds were first set on.
# A budget that only ever names that machine would either mislabel a Mac run as
# a Debian one or fail a Mac for being a Mac, so the report states the host it
# actually ran on and rows may carry a per-platform threshold.
HOST_CLASS = (
    "Debian 13 (trixie) x86_64 OptiPlex-class workstation "
    "(13th Gen Intel Core i5-13500T, 15 GiB RAM, NVMe SSD, Intel UHD 770/Vulkan)"
)
HOST_PLATFORM = platform.system()
HOST_MEASURED = (
    f"{platform.platform()} · {platform.machine()} · "
    f"{os.cpu_count() or 0} logical cores · Python {platform.python_version()}"
)


def row_threshold(row: dict, key: str) -> float:
    """Read one threshold, preferring a value measured on this platform.

    A row may carry e.g. ``threshold_p95_ms_by_host = {"Darwin": 12.0}`` when the
    cost is dominated by the host's filesystem or timer rather than by OR's own
    work. The default stays the calibration-host figure; the override records
    its own measured baseline, and both are printed with the verdict so the
    difference is auditable instead of hidden.
    """
    overrides = row.get(f"{key}_by_host") or {}
    return float(overrides.get(HOST_PLATFORM, row[key]))

# One entry per enforced row. `baseline` records the measurement the threshold
# was set from, so the margin is auditable rather than folklore.
ROWS = {
    "cli-cold-start": {
        "description": "or version --json (fresh process)",
        "runs": 15,
        "threshold_ms": 200.0,
        "baseline": {"date": "2026-10-18", "min_ms": 1.1, "median_ms": 2.0},
        "settle": "cargo build -p or_cli --locked && python3 scripts/bench_quality.py",
    },
    "ffmpeg-export": {
        "description": "software_export ignored WebM fixture (64x48, 10 frames, VP9/Opus)",
        "runs": 5,
        "threshold_ms": 1500.0,
        "baseline": {"date": "2026-10-18", "min_ms": 35.1, "median_ms": 42.1},
        "settle": (
            "cargo test -p or_media --test software_export --no-run --locked && "
            "python3 scripts/bench_quality.py"
        ),
    },
    "export-throughput": {
        "description": "frames per second through the same WebM export lane",
        "threshold_fps": 60.0,
        "baseline": {"date": "2026-10-18", "fps": 285.0},
        "settle": "same as ffmpeg-export",
    },
    "command.create": {
        "description": "project create on a fresh path",
        "threshold_p95_ms": 5.0,
        # APFS costs ~8 ms of atomic publish for the same command that costs
        # 0.09 ms on the Debian calibration host. Measured twice: 8.07 ms on this
        # branch and 8.03 ms on unmodified main at 2cf1b96, so the 12 ms ceiling
        # is this host class's own baseline with headroom, not a loosened one.
        # Windows pays the same class of cost: a 256 KiB flush-and-rename probe on
        # that host's volume measured p50 4.0 / p95 20.7 ms, and Defender inspects
        # each published file. Measured 3.96 / 5.998 ms there.
        "threshold_p95_ms_by_host": {"Darwin": 12.0, "Windows": 12.0},
        "baseline": {"date": "2026-10-18", "p50_ms": 0.052, "p95_ms": 0.089},
        "baseline_by_host": {
            "Darwin": {"date": "2026-11-05", "p50_ms": 8.03, "p95_ms": 8.20},
            "Windows": {"date": "2026-11-06", "p50_ms": 3.964, "p95_ms": 5.998},
        },
    },
    "command.import": {
        # What this row times is the FALLBACK: the app and the CLI ask the reader
        # the linked runtime installs first, and only spawn a helper when none is
        # installed or `OR_FFPROBE_PATH` names one — measured at 4.5 ms end to end
        # including process start, of which the probe itself is about half a
        # millisecond (`or_cli`'s `media_probe_cost_is_measured` lane). This lane
        # runs in `or_core`, which cannot link FFmpeg, so the spawn is what is left
        # to measure here. Keep it: it is the path a host without the linked
        # runtime still has to keep working.
        "description": "media.add with the ffprobe FALLBACK answering (the product imports in-process)",
        "threshold_p95_ms": 60.0,
        # The row's cost is dominated by starting the ffprobe helper once per
        # import, and process creation plus Defender's scan of each freshly copied
        # source is far more expensive on Windows than on Linux: 58 ms at p50 and
        # 64 ms at p95 there against 36/41 on the 4.5 GHz Debian host, with the
        # same host measuring as low as 34-36 ms when nothing else is running.
        # The 120 ms ceiling is that host class's own baseline with headroom.
        "threshold_p95_ms_by_host": {"Windows": 120.0},
        # Rebased 2026-11-29: the row now pins the helper this build SHIPS, and that
        # helper links ten shared libraries against the distribution's 212. Measured
        # p50 2.553 / p95 2.953 here, against the old figures which were really the
        # host's `/usr/bin/ffprobe` (p50 40.6 / p95 45.8 on the same host the same day).
        # A baseline from a different program is not a baseline.
        "baseline": {"date": "2026-11-29", "p50_ms": 2.553, "p95_ms": 2.953},
        "baseline_by_host": {
            "Windows": {"date": "2026-11-06", "p50_ms": 57.970, "p95_ms": 64.402}
        },
    },
    "command.add_track": {
        "description": "timeline.track.add on a 200-clip project",
        "threshold_p95_ms": 2.0,
        "baseline": {"date": "2026-10-18", "p50_ms": 0.013, "p95_ms": 0.016},
    },
    "command.add_clip": {
        "description": "timeline.clip.insert, 200 of them",
        "threshold_p95_ms": 2.0,
        "baseline": {"date": "2026-10-18", "p50_ms": 0.027, "p95_ms": 0.038},
    },
    "command.overwrite_insert": {
        "description": "timeline.clip.insert in overwrite mode, replacing one clip",
        "threshold_p95_ms": 6.0,
        "baseline": {"date": "2026-10-19", "p50_ms": 0.260, "p95_ms": 0.286},
    },
    "command.ripple_trim": {
        "description": "timeline.clip.trim with ripple, shifting every later clip",
        "threshold_p95_ms": 6.0,
        "baseline": {"date": "2026-10-19", "p50_ms": 0.295, "p95_ms": 0.312},
    },
    "command.track_move": {
        "description": "timeline.track.move on a project with two tracks",
        "threshold_p95_ms": 2.0,
        "baseline": {"date": "2026-10-20", "p50_ms": 0.002, "p95_ms": 0.003},
    },
    "command.slip": {
        "description": "timeline.clip.slip, moving one clip's source window",
        "threshold_p95_ms": 4.0,
        "baseline": {"date": "2026-10-20", "p50_ms": 0.131, "p95_ms": 0.136},
    },
    "command.roll": {
        "description": "timeline.clip.roll, moving a boundary between two clips",
        "threshold_p95_ms": 4.0,
        "baseline": {"date": "2026-10-20", "p50_ms": 0.229, "p95_ms": 0.238},
    },
    "command.slide": {
        "description": "timeline.clip.slide, moving a clip between two neighbours",
        "threshold_p95_ms": 5.0,
        "baseline": {"date": "2026-10-20", "p50_ms": 0.271, "p95_ms": 0.291},
    },
    "command.trim": {
        "description": "timeline.clip.trim on a 200-clip project",
        "threshold_p95_ms": 5.0,
        "baseline": {"date": "2026-10-18", "p50_ms": 0.139, "p95_ms": 0.195},
    },
    "command.split": {
        "description": "timeline.clip.split on a 200-clip project",
        "threshold_p95_ms": 5.0,
        "baseline": {"date": "2026-10-18", "p50_ms": 0.175, "p95_ms": 0.203},
    },
    "command.undo": {
        "description": "history.undo on a 200-clip project",
        "threshold_p95_ms": 5.0,
        "baseline": {"date": "2026-10-18", "p50_ms": 0.150, "p95_ms": 0.165},
    },
    "command.seek_summary": {
        "description": "project.summary, the read a seek performs",
        "threshold_p95_ms": 1.0,
        "baseline": {"date": "2026-10-18", "p50_ms": 0.000, "p95_ms": 0.000},
    },
    "command.seek_clip_page": {
        "description": "timeline.clips page of 100 on a 200-clip track",
        "threshold_p95_ms": 2.0,
        "baseline": {"date": "2026-10-18", "p50_ms": 0.006, "p95_ms": 0.007},
    },
    "command.caption_import": {
        "description": (
            "parse a two-hundred-cue SubRip file and apply it in one command, which is "
            "what a reviewed transcription proposal applies through"
        ),
        "threshold_p95_ms": 60.0,
        "baseline": {"date": "2026-10-20", "p50_ms": 6.0, "p95_ms": 7.8},
    },
    "command.audio_cleanup": {
        "description": (
            "derived-floor noise reduction over a three-second fixture, including "
            "the helper process start and the statistics pass that derives the floor"
        ),
        "threshold_p95_ms": 1000.0,
        "baseline": {"date": "2026-10-20", "p50_ms": 136.1, "p95_ms": 141.0},
    },
    "project-open": {
        "description": "ProjectFileSession::open of the 200-clip project file",
        "threshold_p95_ms": 60.0,
        "baseline": {"date": "2026-10-18", "p50_ms": 8.829, "p95_ms": 9.005},
    },
    "project-save": {
        "description": "ProjectFileSession::save (atomic publish)",
        "threshold_p95_ms": 80.0,
        # The row loads the file, re-serialises a two-hundred-clip project and
        # publishes it atomically. On the Windows host that is 72 ms at p50 and
        # 102 ms at p95 against 14.8 ms of work on the 4.5 GHz calibration host: the
        # CPU here is a 1400 MHz part, and a bare 256 KiB flush-and-rename probe on
        # the same volume costs 4 ms at p50 and 21 ms at p95 by itself. The 160 ms
        # ceiling is that host class's baseline with headroom; Debian keeps 80 ms.
        "threshold_p95_ms_by_host": {"Windows": 160.0},
        "baseline": {"date": "2026-10-18", "p50_ms": 15.018, "p95_ms": 15.239},
        "baseline_by_host": {
            "Windows": {"date": "2026-11-06", "p50_ms": 72.008, "p95_ms": 101.986}
        },
    },
    "motion-rasterize-frame": {
        "description": (
            "evaluate and rasterise a forty-node 1920x1080 MotionScene frame, then "
            "encode it as a PNG; pure CPU, no GPU adapter"
        ),
        "threshold_p95_ms": 250.0,
        # This row is single-threaded CPU work, so it tracks clock speed rather than
        # core count. The Windows host is a ten-core laptop whose own firmware
        # reports MaxClockSpeed 1400 MHz with no sustained boost; measured twice at
        # p50 258/270 ms and p95 313/317 ms, with the PNG encode at 400 ms next to
        # 105 ms on an Apple M5. The 450 ms ceiling is that host class's own baseline
        # with headroom, not a loosened default — Debian still enforces 250 ms.
        "threshold_p95_ms_by_host": {"Windows": 450.0},
        # The 2026-10-20 row of 59.4 ms stopped describing this lane on 2026-11-15,
        # when `ce5de262` gave the scene audit per-node ink and routed the ordinary
        # render through it: every blended pixel then cloned a `String` and walked a
        # `BTreeMap`, and this row quietly became 204.4 ms — 3.4x its own baseline,
        # under a 250 ms ceiling that hid it. `ba34dc36`+ removed that cost (the
        # ordinary path no longer asks for ink at all), which is why the row is
        # 52.6 ms today and why the baseline is re-recorded here rather than
        # loosened: a baseline is what the code did, and this is what it does.
        "baseline": {"date": "2026-11-17", "p50_ms": 52.6, "p95_ms": 53.1},
        "baseline_by_host": {
            "Windows": {"date": "2026-11-06", "p50_ms": 270.0, "p95_ms": 317.0}
        },
    },

    # The release-mode row that sees the product path rather than a synthetic
    # forty-node frame: the real authored scenes, the real rasteriser, one sample
    # per frame. It exists because the row above cannot see a regression of the
    # size it just had (204.4 ms against a 250 ms ceiling) and because a debug
    # build's numbers are its own shape. Deliberately generous: eight scenes of
    # twenty-four samples each is under a minute on the fastest host and a few
    # minutes on the slowest, and its purpose is a red signal on a 2x move, not a
    # micro-budget.
    "motion-scene-profile": {
        "description": (
            "rasterise authored MotionScene frames in release mode and report the "
            "per-frame p50; the product path, not a synthetic scene"
        ),
        # TWO budgets, one per class of host, because the baseline is a macOS number and
        # this row measures the CPU rasteriser directly.
        #
        # The recorded baseline (27.6 ms p50) came from the macOS host. Measured on the
        # Debian host — i5-13500T, 20 threads — the SAME tree answers 77.7–80.4 ms, and
        # it answered 78.3 ms at `3077facf`, the commit the baseline was recorded at. So
        # the difference is the host and not the code, and a single 60 ms budget imported
        # from one machine failed the gate on the other for a reason that had nothing to
        # do with the change under test. The Debian budget is stated as 2.2× its own
        # measurement, the same multiple the macOS budget was set at, so the row still
        # catches a doubling on either host. The Linux figure is 2.0x its measurement
        # rather than 2.17x, precisely because 2.17x of 78.2 is 169.7 — a budget that a
        # clean doubling (156.4 ms) would slip under. The macOS row keeps its own
        # multiple; this one is stated against the purpose the row's comment gives it.
        "threshold_p50_ms": 60.0,
        "threshold_p50_ms_by_host": {"Linux": 157.0, "Windows": 200.0},
        "baseline": {"date": "2026-11-17", "p50_ms": 27.6, "p95_ms": 29.1},
        "baseline_by_host": {
            "Linux": {"date": "2026-11-29", "p50_ms": 78.2, "p95_ms": 80.4},
            # Measured 2026-12-08 on the win11 host (Intel Core 5 120U, 12 logical
            # cores) at `7ecf7241`, three solo runs of this row alone: 105.700,
            # 107.244, 106.579 and 111.248 ms p50. The 60 ms budget inherited from
            # macOS failed every one of them, which is the same mistake the Linux
            # entry above exists to stop: a CPU-rasteriser row measured on a
            # different machine, judged by another machine's number. 200 ms is
            # 1.9x the best measurement and BELOW a clean doubling of it (211.4),
            # so a regression that doubles this row still trips here.
            "Windows": {"date": "2026-12-08", "p50_ms": 105.7, "p95_ms": 111.2},
        },
        "settle": (
            "cargo test -p or_render --release --test motion_scene_profile "
            "--no-run --locked && python3 scripts/bench_quality.py"
        ),
    },
    # THE 250 ms CEILING ABOVE IS 4.7x TODAY'S 52.6 ms, which is exactly the
    # headroom that let a 3.4x regression pass this gate for two days. It is not
    # tightened here because tightening a per-host budget without measuring every
    # host is how a gate starts failing on a machine nobody is looking at: the
    # Debian and Windows rows in this file are budgets, not fresh measurements, and
    # this round only ran the macOS host. The tighter signal is the release-mode
    # `motion-scene-profile` lane (29.1 ms/frame over 32 real scenes); tightening
    # this row is a named follow-up, not a silent default.

    "render-frame-time": {
        "description": "640x360 offscreen or_render frame plus readback (Vulkan, UHD 770)",
        "threshold_p95_ms": 16.7,
        "baseline": {"date": "2026-10-18", "p50_ms": 1.962, "p95_ms": 2.183},
    },
    "queue-priority": {
        "description": "render-frame p95 ratio while the job pool runs CPU-bound opportunistic work",
        # The product bound is the loaded p95 (a 30 fps frame budget); the ratio
        # guards against a pathological coupling between the two paths. Measured
        # ratios on an idle host were 2.14-3.16, so the ratio budget is 6.0: far
        # enough out that scheduler noise on a busy host does not fail the gate,
        # near enough in that a lock or a priority inversion would trip it.
        "threshold_ratio": 6.0,
        "threshold_loaded_p95_ms": 33.3,
        "baseline": {"date": "2026-10-18", "idle_p95_ms": 2.768, "loaded_p95_ms": 6.295,
                     "ratio_p95": 2.274},
    },
}

EXPORT_TEST = "writer_publishes_webm_with_vp9_and_opus_streams"
EXPORT_FRAMES = 10
COMMAND_LATENCY_TEST = "command_latency_on_a_two_hundred_clip_project"
MOTION_RASTER_TEST = "motion_raster_time"
MOTION_SCENE_PROFILE_TEST = "motion_scene_profile"
RENDER_TEST = "offscreen_frame_time_is_measurable_on_this_host"
PRIORITY_TEST = "playback_critical_frame_time_survives_a_saturated_job_pool"


class Unmeasurable(Exception):
    """The host cannot produce an honest number for a row."""

    def __init__(self, row_id: str, reason: str, settle: str) -> None:
        super().__init__(reason)
        self.row_id = row_id
        self.reason = reason
        self.settle = settle


class RowResult:
    def __init__(self, row_id: str, verdict: str, detail: str,
                 data: dict | None = None, reason: str | None = None) -> None:
        self.row_id = row_id
        self.verdict = verdict          # PASS / FAIL / UNVERIFIED
        self.detail = detail
        self.data = data or {}
        self.reason = reason


def selected(row_id: str) -> bool:
    only = os.environ.get("OR_BENCH_ONLY", "").strip()
    if not only:
        return True
    return row_id in {part.strip() for part in only.split(",")}


def threshold_scale() -> float:
    """A documented seam that tightens every budget by one factor.

    `scripts/test_bench_quality.py` sets a tiny scale so that real, measured
    numbers breach the *enforcement path* of every row kind, which is otherwise
    only reachable by introducing a genuine product regression. It never loosens
    a budget: values above 1.0 are ignored.
    """
    try:
        scale = float(os.environ.get("OR_BENCH_THRESHOLD_SCALE", "1") or 1)
    except ValueError:
        return 1.0
    return scale if 0 < scale < 1 else 1.0


def budget(threshold: float) -> float:
    """Resolve one upper-bound threshold (a ceiling) through the scale seam."""
    return threshold * threshold_scale()


def budget_floor(threshold: float) -> float:
    """Resolve one lower-bound threshold (a floor) through the scale seam.

    Tightening a floor means raising it, so the scale divides here instead of
    multiplying. A seam that loosened as it "tightened" would make the injected
    regression proof meaningless for the throughput row.
    """
    return threshold / threshold_scale()


def inject_sleep_ms() -> float:
    """A documented seam that makes a measured command genuinely slower.

    `scripts/test_bench_quality.py` uses it to prove that a real regression trips
    the unmodified thresholds, rather than only exercising the comparison in
    isolation.
    """
    try:
        return float(os.environ.get("OR_BENCH_INJECT_SLEEP_MS", "0") or 0)
    except ValueError:
        return 0.0


def host_notes() -> list[str]:
    notes = []
    meminfo = Path("/proc/meminfo")
    if meminfo.is_file():
        for line in meminfo.read_text(encoding="utf-8").splitlines():
            if line.startswith("MemAvailable:"):
                notes.append(f"MemAvailable {int(line.split()[1]) / 1048576:.2f} GiB")
                break
    # `pgrep` is a Unix tool: on Windows the probe would raise FileNotFoundError
    # and take the whole budget run down before a single row was measured.
    pgrep = shutil.which("pgrep")
    if pgrep is not None:
        daemons = subprocess.run([pgrep, "-af", "GradleDaemon|KotlinCompileDaemon"],
                                 capture_output=True, text=True, check=False)
        for line in daemons.stdout.splitlines():
            notes.append("foreign build process: " + line.strip()[:120])
    return notes


# -- shared helpers --------------------------------------------------------
def build_cli_if_missing() -> Path:
    # Windows builds carry the suffix, and `os.access(..., os.X_OK)` is a plain
    # existence check there, so the name has to be right before it is asked about.
    binary = ROOT / "target" / "debug" / ("or.exe" if os.name == "nt" else "or")
    if os.access(binary, os.X_OK):
        return binary
    cargo = shutil.which("cargo")
    if cargo is None:
        raise Unmeasurable("cli-cold-start", "no built target/debug/or and cargo is not on PATH",
                           ROWS["cli-cold-start"]["settle"])
    print("bench: target/debug/or is absent; running `cargo build -p or_cli --locked`")
    completed = subprocess.run([cargo, "build", "-p", "or_cli", "--locked"], cwd=ROOT,
                               capture_output=True, text=True, timeout=600, check=False)
    if completed.returncode != 0:
        tail = (completed.stderr or completed.stdout or "").strip().splitlines()[-15:]
        raise Unmeasurable("cli-cold-start",
                           "`cargo build -p or_cli --locked` failed:\n    " + "\n    ".join(tail),
                           ROWS["cli-cold-start"]["settle"])
    if not os.access(binary, os.X_OK):
        raise Unmeasurable("cli-cold-start",
                           "cargo reported success but target/debug/or still does not exist",
                           ROWS["cli-cold-start"]["settle"])
    return binary


def find_release_test_binary(prefix: str, row_id: str, settle: str) -> Path:
    """Return the newest prebuilt **release** test binary for one lane.

    A row that measures throughput has to be a release build, and
    `find_test_binary` deliberately looks only in `target/debug`. Finding the debug
    binary and printing its numbers as a release row is how a 15x gap gets
    attributed to the code: this row measured 427 ms of debug work the first time
    it ran, against a 27.6 ms baseline.
    """
    executable_suffix = ".exe" if os.name == "nt" else ""
    candidates = [
        Path(path)
        for path in glob.glob(str(ROOT / "target" / "release" / "deps" / f"{prefix}-*"))
        if not path.endswith(".d")
        and path.endswith(executable_suffix or path)
        and Path(path).is_file()
        and os.access(path, os.X_OK)
    ]
    if not candidates:
        raise Unmeasurable(row_id, f"no prebuilt release {prefix} test binary", settle)
    newest = max(candidates, key=lambda path: path.stat().st_mtime)
    # A binary built from a tree that has since changed measures the code as it WAS, and a
    # benchmark is exactly the place where that reads as a real number rather than as a
    # mistake: `acceptance_compositing.py` reported PASS on a stale binary and hid a wrong
    # sign in a project it built. So this row refuses to report instead.
    #
    # The question is asked of CARGO, which is the only thing that knows what a binary was
    # built from. Comparing the binary's mtime against the newest `.rs` anywhere under
    # `crates/` was the first attempt and it was wrong in BOTH directions:
    #
    #  * too strict — a change to `or_core` that `or_render` does not rebuild made a fresh
    #    binary look stale, so the row self-marked UNVERIFIED after any edit anywhere and the
    #    gate silently stopped measuring the budget it exists to protect;
    #  * too loose in the way that matters — it looked at mtimes, and a checkout or a copy
    #    can set an mtime to anything.
    #
    # `cargo test ... --no-run --message-format=json` answers `fresh: true` when the binary
    # is up to date with every input Cargo tracks, which is the actual question. The settle
    # command is the row's own build line, so this asks Cargo to re-decide rather than
    # trusting a timestamp.
    if not _cargo_says_fresh(prefix, release=True):
        raise Unmeasurable(
            row_id,
            f"the prebuilt release {prefix} binary is older than its inputs",
            settle,
        )
    return newest


# Which crate owns each bench lane, so the freshness question is asked of the right one.
#
# `or_render` is the default because most lanes live there; the two that do not are named
# here, and a lane absent from this map is answered by Cargo for `or_render`, which fails
# honestly ("not fresh") rather than pretending.
_PACKAGE_OF_LANE = {
    "command_latency": "or_core",
    "software_export": "or_media",
}


def _cargo_says_fresh(prefix: str, release: bool = False) -> bool:
    """Whether Cargo considers the test binary for `prefix` up to date.

    `release` states WHICH profile the caller reads, because asking Cargo about the wrong
    one answers a question nobody asked: a debug row whose release sibling is fresh would
    be reported fresh while its own binary is stale, and a release row whose debug sibling
    is fresh would be refused for a reason that is not true of it.

    Answers `False` when Cargo cannot be asked at all, because a check that cannot run must
    not turn an unverifiable measurement into a verified one.
    """
    # The lane's own package and test name, taken from the prefix: every row in this file
    # names its lane that way, so one parser is enough and a new row needs no entry.
    completed = subprocess.run(
        [
            "cargo", "test", "-p", _PACKAGE_OF_LANE.get(prefix, "or_render"),
            *(["--release"] if release else []),
            "--test", prefix,
            "--no-run", "--locked", "--offline", "--message-format=json",
        ],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
        env=_RUNTIME_ENV,
    )
    if completed.returncode != 0:
        return False
    for line in completed.stdout.splitlines():
        try:
            message = json.loads(line)
        except ValueError:
            continue
        if (
            message.get("reason") == "compiler-artifact"
            and message.get("target", {}).get("name") == prefix
        ):
            return bool(message.get("fresh"))
    return False


def find_test_binary(prefix: str, row_id: str, settle: str) -> Path:
    """Return the newest prebuilt test binary for one lane.

    The benchmark never builds a lane on its own: whether the pinned toolchain is
    usable is the acceptance lane's decision, and a benchmark must not surprise a
    host with a compile.
    """
    # Windows writes the executable, a `.pdb`, and sometimes a `.d` beside it, and
    # `os.access(..., os.X_OK)` is a plain existence check there, so the suffix has
    # to be part of the filter or the loader is handed a program database.
    executable_suffix = ".exe" if os.name == "nt" else ""
    candidates = [
        Path(path)
        for path in glob.glob(str(ROOT / "target" / "debug" / "deps" / f"{prefix}-*"))
        if not path.endswith(".d")
        and path.endswith(executable_suffix or path)
        and Path(path).is_file()
        and os.access(path, os.X_OK)
    ]
    if not candidates:
        raise Unmeasurable(row_id, f"no prebuilt {prefix} test binary", settle)
    # The same question the RELEASE lookup asks, for the same reason: a debug binary
    # built from a tree that has since changed measures the code as it WAS, and a
    # benchmark is exactly where that reads as a real number rather than as a mistake.
    # This lookup used to return the newest mtime without asking, so four rows could
    # report stale work as a current measurement while the release row refused to.
    if not _cargo_says_fresh(prefix):
        raise Unmeasurable(
            row_id,
            f"the prebuilt {prefix} binary is older than its inputs",
            settle,
        )
    return max(candidates, key=lambda path: path.stat().st_mtime)


def wall_time_ms(argv: list[str]) -> float:
    start = time.perf_counter()
    subprocess.run(argv, cwd=ROOT, capture_output=True, check=True, env=_RUNTIME_ENV)
    return (time.perf_counter() - start) * 1000.0


def best_of(row_id: str, argv: list[str], runs: int) -> tuple[float, float]:
    samples = [wall_time_ms(argv) for _ in range(runs)]
    return min(samples), statistics.median(samples)


def bench_json(binary: Path, test_name: str, row_id: str, settle: str,
               timeout: int = 900) -> dict:
    """Run one ignored measurement lane and return its OR_BENCH_JSON payload."""
    completed = subprocess.run(
        [str(binary), "--ignored", "--exact", test_name, "--test-threads=1", "--nocapture"],
        cwd=ROOT, capture_output=True, text=True, timeout=timeout, check=False,
        env=_RUNTIME_ENV,
    )
    if completed.returncode != 0:
        tail = (completed.stderr or completed.stdout or "").strip().splitlines()[-6:]
        raise Unmeasurable(row_id, f"the lane exited {completed.returncode}: " + " | ".join(tail),
                           settle)
    for line in completed.stdout.splitlines():
        # libtest prefixes the marker with its progress text on the same line
        # ("test <name> ... OR_BENCH_JSON={...}"), so search rather than prefix.
        marker = line.find("OR_BENCH_JSON=")
        if marker >= 0:
            payload = json.loads(line[marker + len("OR_BENCH_JSON="):])
            if payload.get("result") != "MEASURED":
                raise Unmeasurable(row_id, f"the lane reported {payload.get('result')}: "
                                           f"{payload.get('reason', '')}", settle)
            return payload
    raise Unmeasurable(row_id, "the lane printed no OR_BENCH_JSON line", settle)


# -- rows ------------------------------------------------------------------
def row_cli_cold_start() -> RowResult:
    row = ROWS["cli-cold-start"]
    binary = build_cli_if_missing()
    argv = [str(binary), "version", "--json"]
    sleep_ms = inject_sleep_ms()
    if sleep_ms:
        print(f"bench: OR_BENCH_INJECT_SLEEP_MS={sleep_ms:.0f} injected into cli-cold-start")
        argv = ["bash", "-c", f"sleep {sleep_ms / 1000.0}; exec " + " ".join(argv)]
    best, median = best_of("cli-cold-start", argv, int(row["runs"]))
    limit = budget(float(row["threshold_ms"]))
    verdict = "PASS" if best <= limit else "FAIL"
    baseline = row["baseline"]
    detail = (f"best {best:.1f} ms / median {median:.1f} ms (budget {limit:.1f} ms; "
              f"baseline {baseline['min_ms']:.1f} ms on {baseline['date']}, "
              f"margin x{limit / baseline['min_ms']:.0f})")
    return RowResult("cli-cold-start", verdict, detail,
                     {"best_ms": round(best, 1), "median_ms": round(median, 1),
                      "threshold_ms": limit})


def find_export_binary() -> Path:
    settle = ROWS["ffmpeg-export"]["settle"]
    return find_test_binary("software_export", "ffmpeg-export", settle)


def row_ffmpeg_export() -> tuple[RowResult, float]:
    row = ROWS["ffmpeg-export"]
    export = find_export_binary()
    argv = [str(export), "--ignored", "--exact", EXPORT_TEST, "--test-threads=1"]
    best, median = best_of("ffmpeg-export", argv, int(row["runs"]))
    limit = budget(float(row["threshold_ms"]))
    verdict = "PASS" if best <= limit else "FAIL"
    baseline = row["baseline"]
    detail = (f"best {best:.1f} ms / median {median:.1f} ms (budget {limit:.1f} ms; "
              f"baseline {baseline['min_ms']:.1f} ms on {baseline['date']}, "
              f"margin x{limit / baseline['min_ms']:.0f})")
    return RowResult("ffmpeg-export", verdict, detail,
                     {"best_ms": round(best, 1), "median_ms": round(median, 1),
                      "threshold_ms": limit}), best


def row_export_throughput(best_ms: float | None) -> RowResult:
    row = ROWS["export-throughput"]
    if best_ms is None or best_ms <= 0:
        return RowResult("export-throughput", "UNVERIFIED", "the export lane did not produce a time",
                         reason="the ffmpeg-export row did not run")
    fps = EXPORT_FRAMES / (best_ms / 1000.0)
    limit = budget_floor(float(row["threshold_fps"]))
    verdict = "PASS" if fps >= limit else "FAIL"
    baseline = row["baseline"]
    detail = (f"{fps:.0f} frames/s (floor {limit:.0f} frames/s; baseline "
              f"{baseline['fps']:.0f} frames/s on {baseline['date']}, "
              f"margin x{fps / baseline['fps']:.2f} of baseline)")
    return RowResult("export-throughput", verdict, detail,
                     {"fps": round(fps, 1), "threshold_fps": limit})


def command_latency_rows() -> list[RowResult]:
    settle = ("cargo test -p or_core --test command_latency --no-run --locked && "
              "python3 scripts/bench_quality.py")
    binary = find_test_binary("command_latency", "command.create", settle)
    payload = bench_json(binary, COMMAND_LATENCY_TEST, "command.create", settle)
    results = []
    for entry in payload["rows"]:
        source = entry["id"]
        # The lane names its project-file rows `project_open` / `project_save`
        # because they are session operations, not commands; the budget names
        # them `project-open` / `project-save`.
        row_id = source.replace("_", "-") if source.startswith("project_") else f"command.{source}"
        row = ROWS.get(row_id)
        if row is None:
            # The lane gained a row this script does not budget yet. Report it
            # rather than silently dropping the measurement.
            results.append(RowResult(row_id, "UNVERIFIED",
                                     f"measured p95 {entry['p95_ms']:.3f} ms but has no budget",
                                     reason="no threshold is declared for this measured row"))
            continue
        limit = budget(row_threshold(row, "threshold_p95_ms"))
        verdict = "PASS" if entry["p95_ms"] <= limit else "FAIL"
        host_baseline = (row.get("baseline_by_host") or {}).get(HOST_PLATFORM)
        baseline = host_baseline or row["baseline"]
        detail = (f"p50 {entry['p50_ms']:.3f} ms / p95 {entry['p95_ms']:.3f} ms "
                  f"(budget p95 {limit:.3f} ms; baseline p95 {baseline['p95_ms']:.3f} ms "
                  f"on {baseline['date']}"
                  + (f", {HOST_PLATFORM} row" if host_baseline else "") + ")")
        results.append(RowResult(row_id, verdict, detail, {
            "min_ms": entry["min_ms"], "p50_ms": entry["p50_ms"], "p95_ms": entry["p95_ms"],
            "max_ms": entry["max_ms"], "count": entry["count"], "threshold_p95_ms": limit,
        }))
    print(f"bench: command lane built a {payload['clips']}-clip project of "
          f"{payload['project_bytes']} bytes; {payload['build']} build; "
          f"{payload['iterations']} iterations per command")
    return results


def render_frame_time_row() -> RowResult:
    settle = ("cargo test -p or_render --test render_frame_time --no-run --locked && "
              "python3 scripts/bench_quality.py")
    binary = find_test_binary("render_frame_time", "render-frame-time", settle)
    payload = bench_json(binary, RENDER_TEST, "render-frame-time", settle)
    row = ROWS["render-frame-time"]
    limit = budget(row_threshold(row, "threshold_p95_ms"))
    verdict = "PASS" if payload["p95_ms"] <= limit else "FAIL"
    detail = (f"p50 {payload['p50_ms']:.3f} ms / p95 {payload['p95_ms']:.3f} ms over "
              f"{payload['frames']} frames (budget p95 {limit:.1f} ms; baseline p95 "
              f"{row['baseline']['p95_ms']:.3f} ms on {row['baseline']['date']}) on "
              f"{payload['adapter']} / {payload['driver']} / {payload['backend']} "
              f"[{payload['adapter_class']}]; {payload['includes']}")
    return RowResult("render-frame-time", verdict, detail, {
        "p50_ms": payload["p50_ms"], "p95_ms": payload["p95_ms"], "frames": payload["frames"],
        "adapter": payload["adapter"], "driver": payload["driver"], "backend": payload["backend"],
        "adapter_class": payload["adapter_class"], "threshold_p95_ms": limit,
    })


def motion_rasterize_row() -> RowResult:
    settle = ("cargo test -p or_render --test motion_raster_time --no-run --locked && "
              "python3 scripts/bench_quality.py")
    binary = find_test_binary("motion_raster_time", "motion-rasterize-frame", settle)
    payload = bench_json(binary, MOTION_RASTER_TEST, "motion-rasterize-frame", settle)
    row = ROWS["motion-rasterize-frame"]
    limit = budget(row_threshold(row, "threshold_p95_ms"))
    verdict = "PASS" if payload["raster_p95_ms"] <= limit else "FAIL"
    detail = (f"p50 {payload['raster_p50_ms']:.3f} ms / p95 {payload['raster_p95_ms']:.3f} ms "
              f"over {payload['frames']} frames of {payload['nodes']} nodes at "
              f"{payload['width']}x{payload['height']} (budget p95 {limit:.1f} ms; baseline p95 "
              f"{row['baseline']['p95_ms']:.3f} ms on {row['baseline']['date']}); PNG encode p50 "
              f"{payload['encode_p50_ms']:.3f} / p95 {payload['encode_p95_ms']:.3f} ms; "
              f"{payload['build']} build, {payload['includes']}")
    return RowResult("motion-rasterize-frame", verdict, detail, {
        "raster_p50_ms": payload["raster_p50_ms"], "raster_p95_ms": payload["raster_p95_ms"],
        "encode_p50_ms": payload["encode_p50_ms"], "encode_p95_ms": payload["encode_p95_ms"],
        "frames": payload["frames"], "nodes": payload["nodes"],
        "threshold_p95_ms": limit,
    })


def motion_scene_profile_row() -> RowResult:
    settle = ROWS["motion-scene-profile"]["settle"]
    binary = find_release_test_binary("motion_scene_profile", "motion-scene-profile", settle)
    payload = bench_json(binary, MOTION_SCENE_PROFILE_TEST, "motion-scene-profile", settle,
                         timeout=1_800)
    row = ROWS["motion-scene-profile"]
    limit = budget(float(row_threshold(row, "threshold_p50_ms")))
    p50 = float(payload["rasterize_p50_ms"])
    verdict = "PASS" if p50 <= limit else "FAIL"
    # The baseline this host's budget was set from, NOT the calibration host's: printing
    # the macOS figure beside a Linux verdict would make a passing row look like a
    # regression and a failing one look like an unexplained mystery.
    baseline = row.get("baseline_by_host", {}).get(HOST_PLATFORM, row["baseline"])
    detail = (f"rasterize p50 {p50:.3f} ms over {payload['sampled_frames']} frames of "
              f"{payload['scenes']} authored scene(s) in a {payload['build']} build "
              f"(budget p50 {limit:.1f} ms on {HOST_PLATFORM}; baseline "
              f"{baseline['p50_ms']:.3f} ms on {baseline['date']}); "
              f"evaluate p50 {payload['evaluate_p50_ms']:.3f} ms")
    return RowResult("motion-scene-profile", verdict, detail, {
        "rasterize_p50_ms": p50,
        "evaluate_p50_ms": payload["evaluate_p50_ms"],
        "scenes": payload["scenes"],
        "sampled_frames": payload["sampled_frames"],
        "threshold_p50_ms": limit,
    })


def queue_priority_row() -> RowResult:
    settle = ("cargo test -p or_render --test queue_priority --no-run --locked && "
              "python3 scripts/bench_quality.py")
    binary = find_test_binary("queue_priority", "queue-priority", settle)
    payload = bench_json(binary, PRIORITY_TEST, "queue-priority", settle)
    row = ROWS["queue-priority"]
    ratio_budget = budget(float(row["threshold_ratio"]))
    loaded_budget = budget(float(row["threshold_loaded_p95_ms"]))
    breached = []
    if payload["ratio_p95"] > ratio_budget:
        breached.append(f"p95 ratio {payload['ratio_p95']:.2f} > {ratio_budget:.2f}")
    if payload["loaded_p95_ms"] > loaded_budget:
        breached.append(f"loaded p95 {payload['loaded_p95_ms']:.2f} ms > {loaded_budget:.1f} ms")
    verdict = "PASS" if not breached else "FAIL"
    detail = (f"idle p95 {payload['idle_p95_ms']:.3f} ms -> loaded p95 "
              f"{payload['loaded_p95_ms']:.3f} ms, ratio {payload['ratio_p95']:.2f} "
              f"(ratio budget {ratio_budget:.2f}, loaded budget {loaded_budget:.1f} ms; "
              f"baseline ratio {row['baseline']['ratio_p95']:.2f} on {row['baseline']['date']}) "
              f"with {payload['submitted']} opportunistic jobs on {payload['workers']} workers"
              + (f"; BREACH: {', '.join(breached)}" if breached else ""))
    return RowResult("queue-priority", verdict, detail, {
        "idle_p95_ms": payload["idle_p95_ms"], "loaded_p95_ms": payload["loaded_p95_ms"],
        "ratio_p95": payload["ratio_p95"], "workers": payload["workers"],
        "submitted": payload["submitted"], "adapter_class": payload["adapter_class"],
        "threshold_ratio": ratio_budget, "threshold_loaded_p95_ms": loaded_budget,
    })


def run_row(row_id: str, work) -> RowResult:
    """Run one row, converting a host limitation into an UNVERIFIED result."""
    try:
        return work()
    except Unmeasurable as error:
        print(f"row {row_id:<20}: UNVERIFIED — {error.reason}")
        print(f"    settle with: {error.settle}")
        return RowResult(row_id, "UNVERIFIED", error.reason, reason=error.reason)
    except subprocess.CalledProcessError as error:
        print(f"row {row_id:<20}: FAIL — the lane exited {error.returncode}")
        return RowResult(row_id, "FAIL", f"the lane exited {error.returncode}",
                         reason="lane failure")
    except subprocess.TimeoutExpired:
        print(f"row {row_id:<20}: FAIL — the lane exceeded its time budget")
        return RowResult(row_id, "FAIL", "the lane exceeded its time budget",
                         reason="lane timeout")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--json", action="store_true",
                        help="also print one machine-readable summary object")
    args = parser.parse_args(argv)

    print("== Performance budget (local, bounded) ==")
    print(f"host class : {HOST_CLASS}")
    print(f"host run   : {HOST_MEASURED}")
    for note in host_notes():
        print(f"host note  : {note}")

    if not any(selected(row_id) for row_id in ROWS):
        print("bench: no budget row was selected by OR_BENCH_ONLY; nothing to measure")
        return 2

    results: list[RowResult] = []
    export_best: float | None = None

    if selected("cli-cold-start"):
        results.append(run_row("cli-cold-start", row_cli_cold_start))
    # The export row needs its best time for the throughput row, so it is measured
    # once and both verdicts are derived from that one measurement.
    if selected("ffmpeg-export") or selected("export-throughput"):
        try:
            export_row, export_best = row_ffmpeg_export()
        except Unmeasurable as error:
            export_row = RowResult("ffmpeg-export", "UNVERIFIED", error.reason,
                                   reason=error.reason)
            print(f"row {'ffmpeg-export':<20}: UNVERIFIED — {error.reason}")
            print(f"    settle with: {error.settle}")
        results = [entry for entry in results if entry.row_id != "ffmpeg-export"]
        if selected("ffmpeg-export"):
            results.append(export_row)
        if selected("export-throughput"):
            results.append(row_export_throughput(export_best))
    if any(selected(row_id) for row_id in
           ("command.create", "command.import", "command.add_track", "command.add_clip",
            "command.overwrite_insert", "command.ripple_trim", "command.track_move",
            "command.slip",
            "command.roll", "command.slide", "command.trim", "command.split",
            "command.undo",
            "command.seek_summary",
            "command.seek_clip_page", "project-open", "project-save")):
        try:
            results.extend(command_latency_rows())
        except Unmeasurable as error:
            print(f"row {'command.*':<20}: UNVERIFIED — {error.reason}")
            print(f"    settle with: {error.settle}")
            results.append(RowResult(error.row_id, "UNVERIFIED", error.reason,
                                     reason=error.reason))
    if selected("motion-rasterize-frame"):
        results.append(run_row("motion-rasterize-frame", motion_rasterize_row))
    if selected("motion-scene-profile"):
        results.append(run_row("motion-scene-profile", motion_scene_profile_row))
    if selected("render-frame-time"):
        results.append(run_row("render-frame-time", render_frame_time_row))
    if selected("queue-priority"):
        results.append(run_row("queue-priority", queue_priority_row))

    for result in results:
        if result.verdict != "UNVERIFIED":
            print(f"row {result.row_id:<20}: {result.verdict} — {result.detail}")

    if args.json:
        print("BENCH_JSON=" + json.dumps({
            "host_class": HOST_CLASS,
            "host_notes": host_notes(),
            "rows": [{"id": r.row_id, "result": r.verdict, "detail": r.detail, **r.data}
                     for r in results],
        }))

    if any(result.verdict == "FAIL" for result in results):
        print("RESULT: PERFORMANCE_BUDGET=FAIL")
        return 1
    if any(result.verdict == "UNVERIFIED" for result in results):
        print("RESULT: PERFORMANCE_BUDGET=UNVERIFIED")
        return 3
    print("RESULT: PERFORMANCE_BUDGET=PASS")
    return 0


if __name__ == "__main__":
    sys.exit(main())
