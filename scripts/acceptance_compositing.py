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
import shutil
import subprocess
import sys
import time
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OR = ROOT / "target" / "debug" / "or"
FFMPEG = os.environ.get("FFMPEG", "ffmpeg")

# The benchmark lane is the app's own exporter; there is no CLI export that
# links FFmpeg, because the release CLI archives do not ship the libraries.
PROFILES = {"mp4": "mp4", "mkv": "mkv"}
TOLERANCE = 6  # 8-bit steps: two codecs, two colour conversions, one composite


def newest_source() -> float:
    """The newest mtime under `crates/`, which is what a binary must postdate."""
    newest = 0.0
    for crate in (ROOT / "crates").rglob("*.rs"):
        try:
            newest = max(newest, crate.stat().st_mtime)
        except OSError:
            continue
    return newest


def benchmark_binary() -> Path:
    candidates = sorted(
        (ROOT / "target" / "release" / "deps").glob("or_app_bridge-*"),
        key=lambda path: path.stat().st_mtime,
        reverse=True,
    )
    for candidate in candidates:
        if candidate.is_file() and not candidate.name.endswith(".d"):
            # A release binary older than the newest source measures the tree as
            # it was, not as it is. That is not a hypothesis: this script read as
            # PASSING against a binary from before a signed-coordinate fix, which
            # is how a wrong `--y` in the project it builds survived. Cargo will
            # not rebuild a `--tests` binary that nothing asked for, so the check
            # belongs here rather than in the caller's memory.
            source = newest_source()
            if source and candidate.stat().st_mtime < source:
                age = source - candidate.stat().st_mtime
                raise SystemExit(
                    "FAIL: the release or_app_bridge test binary is "
                    f"{age / 60.0:.1f} min older than the newest source, so it "
                    "would measure a tree that no longer exists. Rebuild it: "
                    "cargo build --release -p or_app_bridge --tests"
                )
            return candidate
    raise SystemExit("FAIL: no release or_app_bridge test binary; run cargo build --release -p or_app_bridge --tests")


def export(project: Path, profile: str, library_path: str | None, keep: Path) -> tuple[Path, str]:
    out_dir = Path(tempfile.gettempdir()) / "or-export-bench"
    if out_dir.exists():
        # A stale *directory* in this shared temp path used to abort the run with
        # PermissionError: the sweep assumed every entry was a file. The path is
        # shared between runs and hosts, so treat both kinds.
        for stale in out_dir.iterdir():
            if stale.is_dir() and not stale.is_symlink():
                shutil.rmtree(stale)
            else:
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


# Where each claim is sampled.
#
# The PiP centre: `x_milli_canvas` is a fraction of HALF the canvas — the shader
# divides by 500 (`crates/or_render/src/lib.rs`, `x_milli_canvas as f32 / 500.0`)
# and the unit lane pins that a 500 moves a 2x2 layer by exactly half its width.
# So x 300 is 0.6 of 960 = 576 px right, and y -250 (negative is UP, because
# `y_milli_canvas` is a screen measurement the shader negates) is 0.5 of 540 =
# 270 px up: the layer's centre lands at (1536, 270) on a 1920x1080 canvas.
#
# These numbers were previously 1248/300, from a comment that read 300 as
# "300/1000 of half the canvas". Both were off, and the sample landed on the
# layer's EDGE, where two codecs round a boundary differently: the layout
# comparison then failed on an artefact rather than on a defect.
SAMPLES = [
    ("base below the stack", 0.2, (960, 1000)),
    ("picture in picture", 0.2, (1536, 270)),
    ("outside the picture in picture", 0.2, (60, 60)),
    ("masked still centre", 2.0, (960, 540)),
    ("outside the masked still", 2.0, (60, 60)),
    ("second scene after the cut", 5.0, (960, 1000)),
]


def run(arguments: list[str]) -> subprocess.CompletedProcess[str]:
    """Runs one CLI verb and fails loudly with its own stderr."""
    finished = subprocess.run(arguments, capture_output=True, text=True)
    if finished.returncode != 0:
        raise SystemExit(
            "FAIL: " + " ".join(arguments[:3]) + " failed: "
            + (finished.stderr or finished.stdout)[-800:]
        )
    return finished


def round_trip(project: Path) -> dict:
    """Writes the document through the wire format once and returns what it kept.

    Opening a session decodes the file; issuing a command that changes nothing and
    saving re-encodes it. A field the bridge forgets to carry — a mask, a blend, a
    key — is present before and absent after, which no amount of pixel sampling of
    the original file would show.
    """
    descriptor = project.parent / "round-trip.descriptor.json"
    if descriptor.exists():
        descriptor.unlink()
    before = json.loads(project.read_text())
    untouched = project.parent / "before-round-trip.json"
    untouched.write_text(json.dumps(before, indent=1))
    server = subprocess.Popen(
        [str(OR), "session", "serve", "--file", str(project), "--descriptor", str(descriptor), "--json"],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    try:
        for _ in range(80):
            if descriptor.exists() and descriptor.stat().st_size > 0:
                break
            time.sleep(0.1)
        else:
            raise SystemExit("FAIL: the session never published a descriptor")
        # Every clip's whole visual state is written back as it stands, which is
        # the path a person takes when they open a project, study it and save.
        listing = json.loads(run(
            [str(OR), "timeline", "tracks", "--attach", str(descriptor), "--json"]
        ).stdout)
        for track in listing["timeline_tracks_v2"]:
            clips = json.loads(run(
                [str(OR), "timeline", "clips", "--attach", str(descriptor),
                 "--track", track["track_id"], "--json"]
            ).stdout)["timeline_clip_page_v2"]["items"]
            for clip in clips:
                settings = clip["settings"]
                if settings.get("kind") != "visual":
                    continue
                run([str(OR), "timeline", "set-clip-visual", "--attach", str(descriptor),
                     "--clip", clip["clip_id"],
                     "--opacity", str(settings["value"]["opacity"]["basis_points"]),
                     "--json"])
        run([str(OR), "project", "save", "--attach", str(descriptor), "--json"])
    finally:
        server.terminate()
        server.wait(timeout=20)
    after = json.loads(project.read_text())
    return {"before": json.loads(untouched.read_text())["project"], "after": after["project"]}


def compare_round_trip(documents: dict) -> int:
    """Compares every field except the revision the write itself advances."""
    failures = 0
    before = dict(documents["before"])
    after = dict(documents["after"])
    before.pop("revision", None)
    after.pop("revision", None)
    if before != after:
        # Report the first differing media or track rather than a wall of JSON.
        for key in sorted(set(before) | set(after)):
            if before.get(key) != after.get(key):
                left = json.dumps(before.get(key))[:400]
                right = json.dumps(after.get(key))[:400]
                print(f"FAIL: save/reopen changed {key}:")
                print(f"      before {left}")
                print(f"      after  {right}")
                failures += 1
    return failures


def animation_travel(project: Path, library_path: str | None) -> int:
    """The ink of one keyframed layer must move, and move monotonically.

    Measured on its own project, where the animated layer is the only ink: an
    overlay inside the full composite cannot be measured this way, because the
    base video fills the frame and the frame's ink centre is the frame's centre.
    """
    failures = 0
    output = export(project, "mkv", library_path, project.parent)[0]
    centres: list[float] = []
    for seconds in (0.15, 0.5, 0.85, 1.5, 2.85):
        raw = frame_at(output, seconds, width=640, height=360)
        xs = [
            x
            for y in range(0, 360, 2)
            for x in range(0, 640, 2)
            if any(channel > 40 for channel in pixel(raw, x, y, width=640))
        ]
        centres.append(sum(xs) / len(xs) if xs else 0.0)
    print("   animation: ink centre at 0.15/0.50/0.85/1.50/2.85 s = "
          + " / ".join(f"{centre:.1f}" for centre in centres))
    ordered = all(left < right for left, right in zip(centres, centres[1:]))
    if not ordered:
        print(f"FAIL: the keyframed layer did not travel monotonically: {centres}")
        failures += 1
    # The keyframes ask for 800 milli-canvas across a 3 s clip, which is 0.4 of the
    # half-width at each end: 0.8 * 320 = 256 px of travel on a 640 px canvas.
    if centres[-1] - centres[0] < 100:
        print(f"FAIL: the travel is far short of the keyframes: {centres}")
        failures += 1
    return failures


def main() -> int:
    if len(sys.argv) != 4:
        raise SystemExit("usage: acceptance_compositing.py PROJECT WORKDIR ANIMATION_PROJECT")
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

    # Save/reopen must not change the project. Comparing pixels would not see a
    # dropped field that happens not to matter at these six samples; comparing the
    # document the wire format kept does.
    failures += compare_round_trip(round_trip(project))
    failures += animation_travel(Path(sys.argv[3]), library_path)

    if failures:
        print(f"RESULT: {failures} composite claim(s) failed")
        return 1
    print("RESULT: acceptance A composites in both output layouts and its claims hold")
    return 0


if __name__ == "__main__":
    sys.exit(main())
