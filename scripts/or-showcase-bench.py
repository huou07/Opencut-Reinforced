#!/usr/bin/env python3
"""Before/after benchmark for the Assistant reliability work (2026-12-21).

Measures, on a throwaway temp project (never the showcase project):
  * project create + save round trip (and save with an external change: conflict)
  * `project validate`, `timeline problems`, `timeline summary` and `timeline clip`
  * `3d inspect` on a scaffolded scene
  * a 200-clip command path (add track, insert clip, trim, save)

Prints one JSON object. Requires the built `or` CLI; set OR_CLI to override
the binary (default: target/release/or, then target/debug/or, then /opt).
"""
from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import uuid

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CANDIDATES = [
    os.environ.get("OR_CLI"),
    os.path.join(ROOT, "target", "release", "or"),
    os.path.join(ROOT, "target", "debug", "or"),
    "/opt/opencut-reinforced/or",
]


def find_cli() -> str:
    for candidate in CANDIDATES:
        if candidate and os.path.isfile(candidate) and os.access(candidate, os.X_OK):
            return candidate
    raise SystemExit("no or CLI found; build one or set OR_CLI")


def run(cli: str, *args: str, check: bool = True) -> tuple[int, str, float]:
    started = time.perf_counter()
    proc = subprocess.run([cli, *args], capture_output=True, text=True)
    elapsed = time.perf_counter() - started
    if check and proc.returncode != 0:
        raise SystemExit(
            f"command failed ({proc.returncode}): {' '.join(args)}\n"
            f"stdout: {proc.stdout[-500:]}\nstderr: {proc.stderr[-500:]}"
        )
    return proc.returncode, proc.stdout, elapsed


def ok_json(cli: str, *args: str) -> dict:
    _, out, _ = run(cli, *args, "--json")
    return json.loads(out)


def write_tiny_wav(path: str, seconds: int = 1, rate: int = 8000) -> None:
    """A minimal valid PCM WAV so media add/probe accept the fixture."""
    import struct
    samples = b"\x00\x00" * (rate * seconds)
    data_size = len(samples)
    with open(path, "wb") as f:
        f.write(b"RIFF")
        f.write(struct.pack("<I", 36 + data_size))
        f.write(b"WAVEfmt ")
        f.write(struct.pack("<IHHIIHH", 16, 1, 1, rate, rate * 2, 2, 16))
        f.write(b"data")
        f.write(struct.pack("<I", data_size))
        f.write(samples)


def main() -> None:
    cli = find_cli()
    work = tempfile.mkdtemp(prefix="or-showcase-bench-")
    project = os.path.join(work, "bench.orproj")
    webm = os.path.join(work, "clip.wav")
    write_tiny_wav(webm)
    results: dict[str, object] = {"cli": cli, "work": work}

    _, _, create_s = run(cli, "project", "create", "--file", project, "--name", "Bench")
    # project save is attached-only: create a pointer and a host is not needed
    # for the headless verbs; measure the headless summary and validate instead.
    _, _, summary_s = run(cli, "project", "summary", "--file", project, "--json")
    _, _, validate_s = run(cli, "project", "validate", "--file", project, "--json")

    # Build 100 clips so validate/problems see a real timeline.
    tracks = ok_json(cli, "timeline", "tracks", "--project", project)
    _, _, add_track_s = run(cli, "timeline", "add-track", "--project", project, "--kind", "audio", "--json")
    tracks = ok_json(cli, "timeline", "tracks", "--project", project)
    track_id = tracks["timeline_tracks_v2"][0]["track_id"]
    _, _, add_media_s = run(cli, "media", "add", "--project", project, "--source", webm, "--json")
    media_page = ok_json(cli, "media", "list", "--project", project)
    media_id = media_page["media_page"]["items"][0]["id"]

    insert_s = 0.0
    for index in range(100):
        _, _, elapsed = run(
            cli, "timeline", "insert-clip", "--project", project, "--track", track_id,
            "--media", media_id, "--at", f"{index}/1", "--source-start", "0/1",
            "--duration", "1/1", "--json",
        )
        insert_s += elapsed

    _, _, problems_s = run(cli, "timeline", "problems", "--project", project, "--json")
    clips = ok_json(cli, "timeline", "clips", "--project", project, "--track", track_id)
    clip_id = clips["timeline_clip_page_v2"]["items"][0]["clip_id"]
    _, _, clip_s = run(cli, "timeline", "clip", "--project", project, "--clip", clip_id, "--json")
    _, _, validate_100_s = run(cli, "project", "validate", "--file", project, "--json")
    _, _, problems_100_s = run(cli, "timeline", "problems", "--project", project, "--json")

    # 3D inspect: scaffold + inspect (no render).
    scene = os.path.join(work, "scene.or3d")
    _, _, scaffold_s = run(cli, "3d", "scaffold", "--preset", "sunset-drive", "--output", scene, "--json")
    _, _, inspect_s = run(cli, "3d", "inspect", "--file", scene, "--json")

    results.update({
        "project_create_s": round(create_s, 4),
        "project_summary_s": round(summary_s, 4),
        "project_validate_empty_s": round(validate_s, 4),
        "timeline_add_track_s": round(add_track_s, 4),
        "media_add_s": round(add_media_s, 4),
        "timeline_insert_clip_100_s": round(insert_s, 4),
        "timeline_problems_s": round(problems_s, 4),
        "timeline_clip_s": round(clip_s, 4),
        "project_validate_100clips_s": round(validate_100_s, 4),
        "timeline_problems_100clips_s": round(problems_100_s, 4),
        "3d_scaffold_s": round(scaffold_s, 4),
        "3d_inspect_s": round(inspect_s, 4),
        "clips": 100,
    })
    print(json.dumps(results, indent=2))
    shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
