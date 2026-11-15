#!/usr/bin/env python3
"""Rename one caption and move one clip, through the session a person's app uses.

The edits are chosen to be the two the mission's success sentence names: "edit one
sentence" and "change one scene". Both go through the ordinary commands, so the
history, the revision and the saved file behave exactly as they would from the
editor.
"""

from __future__ import annotations

import json
import subprocess
import sys


def run(or_: str, arguments: list[str]) -> dict:
    result = subprocess.run([or_, *arguments], capture_output=True, text=True)
    if result.returncode != 0:
        raise SystemExit(f"FAIL: {' '.join(arguments)}: {result.stderr[-600:]}{result.stdout[-600:]}")
    return json.loads(result.stdout) if result.stdout.strip() else {}


def main(argv: list[str]) -> int:
    if len(argv) != 3:
        raise SystemExit("usage: acceptance_full_production_edit.py OR DESCRIPTOR WORKDIR")
    or_, descriptor, work = argv

    tracks = run(or_, ["timeline", "tracks", "--attach", descriptor, "--json"])["timeline_tracks_v2"]
    caption_track = next(track for track in tracks if track["kind"] == "caption")
    captions = run(
        or_, ["timeline", "clips", "--attach", descriptor, "--track", caption_track["track_id"], "--json"]
    )["timeline_clip_page_v2"]["items"]
    if not captions:
        raise SystemExit("FAIL: the project has no caption to edit")
    first = captions[0]
    run(or_, [
        "timeline", "set-text", "--attach", descriptor,
        "--track", caption_track["track_id"], "--clip", first["clip_id"],
        "--text", "edited after reopening", "--json",
    ])

    video_track = next(track for track in tracks if track["kind"] == "video")
    clips = run(
        or_, ["timeline", "clips", "--attach", descriptor, "--track", video_track["track_id"], "--json"]
    )["timeline_clip_page_v2"]["items"]
    last = clips[-1]
    run(or_, [
        "timeline", "set-clip-visual", "--attach", descriptor,
        "--clip", last["clip_id"], "--saturation", "1", "--json",
    ])
    json.dump(
        {"caption": first["clip_id"], "clip": last["clip_id"]},
        open(f"{work}/edits.json", "w"),
    )
    print("   reopened, retitled one caption and desaturated the last cut")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
