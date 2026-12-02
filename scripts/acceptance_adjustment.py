"""Acceptance: an adjustment layer grades what is under it, in the delivered file.

This is an end-to-end claim, not a unit test. It builds a real project through
the CLI, exports it through the real NV12 exporter, and reads the pixel back out
of the file. A grade that reached the compositor but not the encoder — the
shortcut that skipped it, the seventh of that class — shows up here as the base
value and nowhere else.

Usage: python3 scripts/acceptance_adjustment.py [--work DIR]
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import tempfile

import atexit
from pathlib import Path

from bench_binary import bench_binary, newest_source

ROOT = Path(__file__).resolve().parent.parent
OR = ROOT / "target" / "debug" / "or"
BASELINE = 40  # 0x282828, a flat grey that a one-stop exposure doubles


def _transient_directory(prefix: str) -> Path:
    """A directory that removes itself, whatever way the script leaves.

    `tempfile.mkdtemp` in a builder is a leak by default: these scripts exit through `return`,
    through `raise SystemExit`, and through an uncaught exception, and only the first is easy to
    hook. Measured after five builders ran green: seven `or-export-bench-*` directories with
    nothing in them, which is the same "cleaned up only on the happy path" shape the product's
    own fixtures had.
    """
    directory = Path(tempfile.mkdtemp(prefix=prefix))
    atexit.register(shutil.rmtree, directory, True)
    return directory


def ffmpeg_binary() -> str:
    """The ffmpeg this host has, named once so a missing one is one message.

    A bare `ffmpeg` resolved through PATH is what the rest of the scripts use, but
    on this machine the homebrew build is not on the default PATH the acceptance
    runner sees, and the failure it produces is an exit status with no reason.
    """
    import shutil

    for candidate in ("/opt/homebrew/bin/ffmpeg", "ffmpeg"):
        found = shutil.which(candidate) or (candidate if os.access(candidate, os.X_OK) else None)
        if found:
            return found
    raise SystemExit("ffmpeg is not on PATH; pass OR_FFMPEG or install it")


def run(arguments: list[str]) -> dict:
    result = subprocess.run(arguments, capture_output=True, text=True)
    if result.returncode != 0:
        raise SystemExit(f"{' '.join(arguments)}\n{result.stderr or result.stdout}")
    return json.loads(result.stdout)




def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--work")
    arguments = parser.parse_args()
    work = Path(arguments.work) if arguments.work else Path(tempfile.mkdtemp(prefix="or-adj-"))
    work.mkdir(parents=True, exist_ok=True)

    base_png = work / "base.png"
    subprocess.run(
        [
            ffmpeg_binary(), "-v", "quiet", "-f", "lavfi", "-i",
            f"color=c=0x{BASELINE:02x}{BASELINE:02x}{BASELINE:02x}:s=320x240",
            "-frames:v", "1", "-y", str(base_png),
        ],
        check=True,
    )

    project = work / "adjustment.orproj"
    run([str(OR), "project", "create", "--file", str(project), "--name", "Adjustment", "--json"])
    run([str(OR), "timeline", "set-frame-rate", "--project", str(project), "--rate", "30/1", "--json"])
    run([str(OR), "timeline", "set-canvas", "--project", str(project), "--width", "320", "--height", "240", "--json"])
    media = run([str(OR), "media", "add", "--project", str(project), "--source", str(base_png), "--json"])
    media_id = json.loads(json.dumps(media)) if isinstance(media, dict) else media
    # The media id is read back rather than parsed out of the command reply, whose
    # shape differs between verbs.
    listed = run([str(OR), "media", "list", "--project", str(project), "--json"])
    media_id = listed["media_page"]["items"][0]["id"]

    lower = run([str(OR), "timeline", "add-track", "--project", str(project), "--kind", "video", "--json"])
    lower_track = lower["command"]["change_set"]["changes"][0]["track_id"]
    run([
        str(OR), "timeline", "insert-clip", "--project", str(project), "--track", lower_track,
        "--media", media_id, "--at", "0/1", "--source-start", "0/1", "--duration", "1/1", "--json",
    ])
    upper = run([str(OR), "timeline", "add-track", "--project", str(project), "--kind", "video", "--json"])
    upper_track = upper["command"]["change_set"]["changes"][0]["track_id"]
    run([
        str(OR), "timeline", "insert-clip", "--project", str(project), "--track", upper_track,
        "--media", media_id, "--at", "0/1", "--source-start", "0/1", "--duration", "1/1", "--json",
    ])

    page = run([str(OR), "timeline", "clips", "--project", str(project), "--track", upper_track, "--json"])
    upper_clip = page["timeline_clip_page_v2"]["items"][0]["clip_id"]
    run([
        str(OR), "timeline", "set-clip-visual", "--project", str(project),
        "--clip", upper_clip, "--adjustment", "true", "--exposure", "1000", "--json",
    ])

    environment = dict(os.environ)
    environment["OR_PROJECT_BENCH"] = str(project)
    # The directory is chosen HERE and both halves name it: the exporter writes into it and this
    # script reads out of it. Two literals would agree only until one of them stopped being the
    # literal, which is what happened when the exporter was given a private directory.
    bench_dir = _transient_directory("or-export-bench-")
    environment["OR_EXPORT_BENCH_DIR"] = str(bench_dir)
    environment["OR_PROJECT_BENCH_PROFILE"] = "mkv"
    # The release test binary links FFmpeg through @rpath and the build leaves no
    # LC_RPATH for it, so the loader needs the staged prefix to find libav*.
    prefix = os.environ.get("OR_FFMPEG_LIB_DIR")
    if prefix is None:
        staged = Path.home() / "Library/Caches/OpencutReinforced/ffmpeg-8.1.3-macos-image-support/ffmpeg-install/lib"
        prefix = str(staged) if staged.is_dir() else None
    if prefix:
        environment["DYLD_LIBRARY_PATH"] = prefix + (
            ":" + environment["DYLD_LIBRARY_PATH"]
            if environment.get("DYLD_LIBRARY_PATH")
            else ""
        )
    exported = subprocess.run(
        [str(bench_binary()), "export_project_benchmark", "--ignored", "--nocapture"],
        capture_output=True, text=True, env=environment,
    )
    if exported.returncode != 0:
        raise SystemExit(f"export failed:\n{exported.stdout}\n{exported.stderr}")

    output = bench_dir / "project.mkv"
    frame = work / "frame.rgb"
    subprocess.run(
        [ffmpeg_binary(), "-v", "quiet", "-ss", "0.5", "-i", str(output), "-frames:v", "1",
         "-f", "rawvideo", "-pix_fmt", "rgb24", "-y", str(frame)],
        check=True,
    )
    pixels = frame.read_bytes()
    measured = tuple(pixels[:3])
    expected = BASELINE * 2
    ok = all(abs(channel - expected) <= 2 for channel in measured)
    print(f"adjustment layer: base {BASELINE} -> exported {measured}, expected ~{expected}")
    if not ok:
        print("FAIL: the delivered file does not carry the grade")
        return 1
    # The same clip as a *picture* layer must be its own picture, doubled by its
    # own exposure — the control that proves the flag, not the exported file's
    # history, is what made the difference.
    run([
        str(OR), "timeline", "set-clip-visual", "--project", str(project),
        "--clip", upper_clip, "--adjustment", "false", "--json",
    ])
    exported = subprocess.run(
        [str(bench_binary()), "export_project_benchmark", "--ignored", "--nocapture"],
        capture_output=True, text=True, env=environment,
    )
    if exported.returncode != 0:
        raise SystemExit(f"control export failed:\n{exported.stdout}\n{exported.stderr}")
    subprocess.run(
        [ffmpeg_binary(), "-v", "quiet", "-ss", "0.5", "-i", str(output), "-frames:v", "1",
         "-f", "rawvideo", "-pix_fmt", "rgb24", "-y", str(frame)],
        check=True,
    )
    control = tuple(frame.read_bytes()[:3])
    print(f"same clip as a picture layer: {control}, expected ~{expected}")
    if not all(abs(channel - expected) <= 2 for channel in control):
        print("FAIL: the control did not behave as a picture layer")
        return 1

    # And a layer with no picture at all must deliver black: a shortcut that
    # returned its decoded source would deliver the source instead, which is the
    # seventh shortcut defect class.
    run([
        str(OR), "timeline", "set-clip-visual", "--project", str(project),
        "--clip", upper_clip, "--adjustment", "true", "--clear-effects", "--json",
    ])
    only = work / "only.orproj"
    subprocess.run(["cp", str(project), str(only)], check=True)
    # Remove the lower picture: an adjustment layer alone has nothing under it.
    lower_track_id = lower_track
    clips = run([str(OR), "timeline", "clips", "--project", str(only), "--track", lower_track_id, "--json"])
    for item in clips["timeline_clip_page_v2"]["items"]:
        run([str(OR), "timeline", "delete-clip", "--project", str(only), "--clip", item["clip_id"], "--json"])
    environment["OR_PROJECT_BENCH"] = str(only)
    exported = subprocess.run(
        [str(bench_binary()), "export_project_benchmark", "--ignored", "--nocapture"],
        capture_output=True, text=True, env=environment,
    )
    if exported.returncode != 0:
        raise SystemExit(f"blank export failed:\n{exported.stdout}\n{exported.stderr}")
    subprocess.run(
        [ffmpeg_binary(), "-v", "quiet", "-ss", "0.5", "-i", str(output), "-frames:v", "1",
         "-f", "rawvideo", "-pix_fmt", "rgb24", "-y", str(frame)],
        check=True,
    )
    blank = tuple(frame.read_bytes()[:3])
    print(f"an adjustment layer with nothing under it: {blank}, expected (0, 0, 0)")
    if any(channel > 2 for channel in blank):
        print("FAIL: an adjustment layer drew a picture of its own")
        return 1

    print("PASS: an adjustment layer grades what is beneath it, draws nothing itself,")
    print("      and the same clip as a picture layer is unaffected — in the delivered file.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
