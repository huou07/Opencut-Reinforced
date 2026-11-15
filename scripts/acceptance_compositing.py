#!/usr/bin/env python3
"""Export one project through both output layouts and assert the composite.

The two layouts are the RGBA readback (an MP4, whose encoder wants RGB) and the
NV12 readback (an FFV1 Matroska, which takes the planes). A compositor that
handled a blend, a mask or a key on only one of them would still pass every
single-layout test, so this compares them and prints the pixels it measured.

Exit status is 1 when a claim fails, so a shell wrapper can use it as a gate.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OR = ROOT / "target" / "debug" / "or"
FFMPEG = os.environ.get("FFMPEG", "ffmpeg")

# The benchmark lane is the app's own exporter; there is no CLI export that
# links FFmpeg, because the release CLI archives do not ship the libraries.
PROFILES = {"mp4": "mp4", "mkv": "mkv"}
TOLERANCE = 6  # 8-bit steps: two codecs, two colour conversions, one composite


def benchmark_binary() -> Path:
    candidates = sorted(
        (ROOT / "target" / "release" / "deps").glob("or_app_bridge-*"),
        key=lambda path: path.stat().st_mtime,
        reverse=True,
    )
    for candidate in candidates:
        if candidate.is_file() and not candidate.name.endswith(".d"):
            return candidate
    raise SystemExit("FAIL: no release or_app_bridge test binary; run cargo build --release -p or_app_bridge --tests")


def export(project: Path, profile: str, library_path: str | None, keep: Path) -> tuple[Path, str]:
    out_dir = Path(tempfile.gettempdir()) / "or-export-bench"
    if out_dir.exists():
        for stale in out_dir.glob("*"):
            stale.unlink()
    environment = dict(os.environ)
    environment["OR_PROJECT_BENCH"] = str(project)
    environment["OR_PROJECT_BENCH_PROFILE"] = profile
    if library_path:
        environment["DYLD_LIBRARY_PATH"] = library_path
    run = subprocess.run(
        [str(benchmark_binary()), "export_project_benchmark", "--ignored", "--nocapture"],
        capture_output=True,
        text=True,
        env=environment,
    )
    line = next((row for row in run.stdout.splitlines() if row.startswith("OR_EXPORT_PROJECT")), None)
    if line is None:
        detail = run.stdout[-2000:] + "\n" + run.stderr[-2000:]
        raise SystemExit("FAIL: the exporter printed no summary\n" + detail)
    # The summary names the file it wrote; the directory may also hold the other
    # layout's output, so the summary is the authority.
    name = line.split(" out=", 1)[1].split(" ", 1)[0] if " out=" in line else ""
    produced = out_dir / Path(name).name if name else None
    if produced is None or not produced.is_file():
        candidates = sorted(out_dir.glob("*"), key=lambda path: path.stat().st_mtime, reverse=True)
        if not candidates:
            raise SystemExit("FAIL: the exporter wrote no file")
        produced = candidates[0]
    # The scratch directory is shared by every run and each export clears it, so
    # the file is moved out before the next layout is written. Without this the
    # second export deletes the first one's output and the comparison reads a
    # path that no longer exists.
    kept = keep / f"export-{profile}{produced.suffix}"
    kept.write_bytes(produced.read_bytes())
    return kept, line


def frame_at(path: Path, seconds: float, width: int = 1920, height: int = 1080) -> bytes:
    raw = subprocess.run(
        [FFMPEG, "-v", "error", "-ss", str(seconds), "-i", str(path), "-frames:v", "1",
         "-f", "rawvideo", "-pix_fmt", "rgb24", "-"],
        capture_output=True,
    ).stdout
    if len(raw) < width * height * 3:
        raise SystemExit(f"FAIL: {path.name} gave {len(raw)} bytes for a frame at {seconds}s")
    return raw


def pixel(frame: bytes, x: int, y: int, width: int = 1920) -> tuple[int, int, int]:
    offset = (y * width + x) * 3
    return (frame[offset], frame[offset + 1], frame[offset + 2])


def close(left: tuple[int, int, int], right: tuple[int, int, int], tolerance: int = TOLERANCE) -> bool:
    return all(abs(a - b) <= tolerance for a, b in zip(left, right))


# Where each claim is sampled. The PiP centre is 300/1000 of half the canvas to
# the right and 250/1000 of half the canvas up: 288 px right, 240 px up.
SAMPLES = [
    ("base below the stack", 0.2, (960, 1000)),
    ("picture in picture", 0.2, (1248, 300)),
    ("outside the picture in picture", 0.2, (60, 60)),
    ("masked still centre", 2.0, (960, 540)),
    ("outside the masked still", 2.0, (60, 60)),
    ("second scene after the cut", 5.0, (960, 1000)),
]


def main() -> int:
    if len(sys.argv) != 3:
        raise SystemExit("usage: acceptance_compositing.py PROJECT WORKDIR")
    project = Path(sys.argv[1])
    library_path = os.environ.get("OR_FFMPEG_LIB_DIR")
    summaries = {
        name: export(project, profile, library_path, project.parent)
        for name, profile in PROFILES.items()
    }
    outputs = {name: produced for name, (produced, _) in summaries.items()}
    for name, (path, line) in summaries.items():
        print(f"   {name}: {path.name} {path.stat().st_size} bytes")
        print(f"        {line}")

    failures = 0
    measured: dict[str, dict[str, tuple[int, int, int]]] = {}
    for profile, path in outputs.items():
        measured[profile] = {}
        for label, seconds, (x, y) in SAMPLES:
            value = pixel(frame_at(path, seconds), x, y)
            measured[profile][label] = value
            print(f"   {profile:3} {label:32} ({x:4},{y:4}) = {value}")

    for label, _, _ in SAMPLES:
        mp4 = measured["mp4"][label]
        mkv = measured["mkv"][label]
        if not close(mp4, mkv):
            print(f"FAIL: the two output layouts disagree about {label}: mp4 {mp4} vs mkv {mkv}")
            failures += 1

    # The claims a compositing project has to make about its own picture.
    base = measured["mp4"]["base below the stack"]
    pip = measured["mp4"]["picture in picture"]
    outside = measured["mp4"]["outside the picture in picture"]
    still = measured["mp4"]["masked still centre"]
    still_corner = measured["mp4"]["outside the masked still"]
    cut = measured["mp4"]["second scene after the cut"]
    if not close(base, outside):
        print(f"FAIL: the picture-in-picture escapes its rectangle: inside {base} vs outside {outside}")
        failures += 1
    if close(pip, base):
        print(f"FAIL: the picture-in-picture layer is not visible (both read {base})")
        failures += 1
    if close(still, still_corner, 0):
        print(f"FAIL: the masked still did not change the picture under it")
        failures += 1
    if close(cut, base, 24):
        print(f"FAIL: the second scene is the first scene's colour ({cut} vs {base})")
        failures += 1

    if failures:
        print(f"RESULT: {failures} composite claim(s) failed")
        return 1
    print("RESULT: acceptance A composites in both output layouts and its claims hold")
    return 0


if __name__ == "__main__":
    sys.exit(main())
