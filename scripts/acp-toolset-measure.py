#!/usr/bin/env python3
"""Measure the universal ACP toolset (2026-12-22).

On a throwaway temp project (never the showcase project), measures:
  * CLI coverage (command + query counts, and the verbs covering each area).
  * Execution time of the inspection/edit calls an agent uses most.
  * The three OR MCP tools removed and their CLI replacements' timing.
  * Project inspection/editing efficiency: `timeline overview` one-call read
    compared with the per-track clip paging it replaces.

Requires the built `or` CLI (OR_CLI overrides; default release then debug).
Prints one JSON object.
"""
from __future__ import annotations

import json
import os
import shutil
import struct
import subprocess
import tempfile
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CANDIDATES = [
    os.environ.get("OR_CLI"),
    os.path.join(ROOT, "target", "release", "or"),
    os.path.join(ROOT, "target", "debug", "or"),
]


def find_cli() -> str:
    for candidate in CANDIDATES:
        if candidate and os.path.isfile(candidate) and os.access(candidate, os.X_OK):
            return candidate
    raise SystemExit("no or CLI found; build one or set OR_CLI")


def run(cli: str, *args: str) -> tuple[int, str, float]:
    started = time.perf_counter()
    proc = subprocess.run([cli, *args], capture_output=True, text=True)
    return proc.returncode, proc.stdout, time.perf_counter() - started


def ok(cli: str, *args: str) -> tuple[dict, float]:
    code, out, elapsed = run(cli, *args, "--json")
    if code != 0:
        raise SystemExit(f"failed ({code}): {' '.join(args)}\n{out[:500]}")
    return json.loads(out), elapsed


def tiny_wav(path: str) -> None:
    rate = 8000
    samples = b"\x00\x00" * rate
    with open(path, "wb") as f:
        f.write(b"RIFF")
        f.write(struct.pack("<I", 36 + len(samples)))
        f.write(b"WAVEfmt ")
        f.write(struct.pack("<IHHIIHH", 16, 1, 1, rate, rate * 2, 2, 16))
        f.write(b"data")
        f.write(struct.pack("<I", len(samples)))
        f.write(samples)


def main() -> None:
    cli = find_cli()
    work = tempfile.mkdtemp(prefix="or-acp-measure-")
    project = os.path.join(work, "measure.orproj")
    wav = os.path.join(work, "one.wav")
    tiny_wav(wav)
    report: dict[str, object] = {"cli": cli}

    commands, t_cmd = ok(cli, "commands")
    queries, t_q = ok(cli, "queries")
    report["command_count"] = len(commands)
    report["query_count"] = len(queries)
    report["commands_list_s"] = round(t_cmd, 4)

    code, _, create_s = run(cli, "project", "create", "--file", project, "--name", "Measure")
    if code != 0:
        raise SystemExit("project create failed")
    run(cli, "timeline", "add-track", "--project", project, "--kind", "audio")
    code, out, add_media_s = run(cli, "media", "add", "--project", project, "--source", wav, "--json")
    if code != 0:
        raise SystemExit(f"media add failed: {out[:300]}")
    media_id = json.loads(out)["media"]["id"]
    tracks, _ = ok(cli, "timeline", "tracks", "--project", project)
    track_id = tracks["timeline_tracks_v2"][0]["track_id"]

    insert_s = 0.0
    for index in range(60):
        code, out, elapsed = run(
            cli, "timeline", "insert-clip", "--project", project, "--track", track_id,
            "--media", media_id, "--at", f"{index}/1", "--source-start", "0/1",
            "--duration", "1/1", "--json",
        )
        if code != 0:
            raise SystemExit(f"insert-clip failed at {index}: {out[:300]}")
        insert_s += elapsed

    timings: dict[str, float] = {}
    for name, args in {
        "project_summary": ("project", "summary", "--file", project),
        "project_validate": ("project", "validate", "--file", project),
        "timeline_overview": ("timeline", "overview", "--project", project),
        "timeline_problems": ("timeline", "problems", "--project", project),
        "timeline_tracks": ("timeline", "tracks", "--project", project),
        "timeline_settings": ("timeline", "settings", "--project", project),
        "timeline_markers": ("timeline", "markers", "--project", project),
        "media_list": ("media", "list", "--project", project),
        "export_formats": ("export", "formats"),
    }.items():
        code, _, elapsed = run(cli, *args, "--json")
        if code != 0:
            raise SystemExit(f"{name} failed")
        timings[name] = round(elapsed, 4)

    # One-call overview vs the per-track paging the MCP reader used to replace.
    page_s = 0.0
    clips = ok(cli, "timeline", "clips", "--project", project, "--track", track_id, "--limit", "100")[0]
    clip_total = clips["timeline_clip_page_v2"]["total_count"]
    overview, overview_s = ok(cli, "timeline", "overview", "--project", project)
    page_loops = 0
    offset = 0
    start = time.perf_counter()
    while True:
        page, _ = ok(cli, "timeline", "clips", "--project", project, "--track", track_id,
                     "--offset", str(offset), "--limit", "100")
        body = page["timeline_clip_page_v2"]
        page_loops += 1
        if body.get("next_offset") is None:
            break
        offset = body["next_offset"]
    page_s = time.perf_counter() - start

    report.update({
        "clips": clip_total,
        "project_create_s": round(create_s, 4),
        "media_add_s": round(add_media_s, 4),
        "insert_clip_60_s": round(insert_s, 4),
        "insert_clip_each_ms": round(insert_s / 60 * 1000, 2),
        "timings_s": timings,
        "mcp_replaced": {
            "project_status": "or project summary --attach (dirty + saved_revision + disk_revision + recovery_status + salvage_available)",
            "timeline_overview": "or timeline overview --attach",
            "run_cli": "or <verb> --attach ... (every verb is a direct CLI verb)",
        },
        "overview_one_call_s": round(overview_s, 4),
        "overview_tracks": len(overview["timeline_overview"]["tracks"]),
        "paged_clips_loops": page_loops,
        "paged_clips_s": round(page_s, 4),
    })
    print(json.dumps(report, indent=2))
    shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
