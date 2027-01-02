#!/usr/bin/env python3
"""Check the full production: the parts, the reopen, and what an edit changed.

The claims are the mission's own success sentence, turned into measurements: the
project holds every kind of content, it survives a save/reopen, one caption and one
clip can be changed afterwards, the export carries all of it, and the change is
visible in the picture without the rest of the piece moving.
"""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

from orproj_document import project_body

FFMPEG = "ffmpeg"
WIDTH, HEIGHT = 1920, 1080


def frame(path: str, seconds: float) -> bytes:
    raw = subprocess.run(
        [FFMPEG, "-v", "error", "-ss", str(seconds), "-i", path, "-frames:v", "1",
         "-f", "rawvideo", "-pix_fmt", "rgb24", "-"],
        capture_output=True,
    ).stdout
    if len(raw) < WIDTH * HEIGHT * 3:
        raise SystemExit(f"FAIL: {path} gave {len(raw)} bytes at {seconds}s")
    return raw


def mean(path: str, seconds: float, step: int = 8) -> float:
    pixels = frame(path, seconds)
    total = 0
    count = 0
    for y in range(0, HEIGHT, step):
        for x in range(0, WIDTH, step):
            offset = (y * WIDTH + x) * 3
            total += pixels[offset] + pixels[offset + 1] + pixels[offset + 2]
            count += 3
    return total / count


def rms(path: str, at: float, duration: float) -> float:
    result = subprocess.run(
        [FFMPEG, "-hide_banner", "-nostats", "-ss", str(at), "-t", str(duration),
         "-i", path, "-map", "0:a", "-af", "astats=metadata=1:reset=0", "-f", "null", "-"],
        capture_output=True, text=True,
    )
    for line in result.stderr.splitlines():
        if "RMS level dB:" in line:
            value = line.split("RMS level dB:", 1)[1].strip()
            return -200.0 if value == "-inf" else float(value)
    return -200.0


def main(argv: list[str]) -> int:
    if len(argv) != 4:
        raise SystemExit("usage: acceptance_full_production_check.py BEFORE AFTER PROJECT WORKDIR")
    before, after, project, work = argv
    work_dir = Path(work)
    document = project_body(project)
    failures = 0

    # 1. Every kind of content is in one project.
    kinds = {
        "video": sum(1 for track in document["timeline"]["tracks"] if track["kind"] == "video"),
        "audio": sum(1 for track in document["timeline"]["tracks"] if track["kind"] == "audio"),
        "text": sum(1 for track in document["timeline"]["tracks"] if track["kind"] == "text"),
        "caption": sum(1 for track in document["timeline"]["tracks"] if track["kind"] == "caption"),
    }
    clips = sum(len(track["clips"]) for track in document["timeline"]["tracks"])
    print(f"   tracks: {kinds}, {clips} clips")
    for kind, count in kinds.items():
        if count == 0:
            print(f"FAIL: the project has no {kind} track")
            failures += 1

    # 2. The features are on the clips: a blend, a mask, a transition, an effect
    # stack, a keyframe, a duck, a compressor, a caption word.
    visual = [clip for track in document["timeline"]["tracks"] for clip in track["clips"]
              if clip["settings"]["kind"] == "visual"]
    audio = [clip for track in document["timeline"]["tracks"] for clip in track["clips"]
             if clip["settings"]["kind"] == "audio"]
    features = {
        "blend": sum(1 for clip in visual if clip["settings"]["value"].get("blend")),
        "mask": sum(1 for clip in visual if clip["settings"]["value"].get("mask")),
        "transition": sum(1 for clip in visual if clip["settings"]["value"].get("transition_in")),
        "effects": sum(len(clip["settings"]["value"].get("effects") or []) for clip in visual),
        "keyframes": sum(
            len(channel["keyframes"])
            for clip in visual
            for channel in clip["settings"]["value"].get("animation", {}).values()
            if isinstance(channel, dict) and channel.get("keyframes")
        ),
        "gain": sum(1 for clip in audio if clip["settings"]["value"].get("gain_millidecibels")),
        "eq": sum(1 for clip in audio if clip["settings"]["value"].get("eq")),
        "compressor": sum(1 for clip in audio if clip["settings"]["value"].get("compressor")),
    }
    print("   features: " + ", ".join(f"{name} {count}" for name, count in features.items()))
    for name, count in features.items():
        if count == 0:
            print(f"FAIL: nothing in the project carries a {name}")
            failures += 1

    # 3. The reopened project kept every media item and every clip.
    media = len(document["media"])
    print(f"   media items after reopen: {media}")
    if media < 10:
        print(f"FAIL: expected at least ten media items, found {media}")
        failures += 1

    # 4. The edit reached the caption and the clip.
    captions = [
        clip for track in document["timeline"]["tracks"] if track["kind"] == "caption"
        for clip in track["clips"]
    ]
    edited = [clip for clip in captions
              if clip["content"]["text"] == "edited after reopening"]
    print(f"   captions: {len(captions)}, edited: {len(edited)}")
    if not edited:
        print("FAIL: the caption edit after the reopen is not in the project")
        failures += 1
    desaturated = [
        clip for clip in visual
        # Saturation 0 is the neutral value, and a neutral value removes the entry
        # rather than storing an effect that does nothing — so the check looks for
        # an entry that is nearly grey instead of exactly zero.
        # An effect's controls are a KEYED MAP since schema 14 (`b8a2add8`), not a
        # per-kind struct: `{"kind": "saturation", "parameters": {"amount_milli": 0}}`.
        # This checker still read `["value"]["amount_milli"]` and crashed with
        # `KeyError: 'value'` on a real project — a script outside the gate, broken by
        # a change the gate covered everywhere it looked.
        if any(effect["kind"] == "saturation"
               and effect.get("parameters", {}).get("amount_milli", 1000) < 50
               for effect in clip["settings"]["value"].get("effects") or [])
    ]
    if not desaturated:
        print("FAIL: the clip edit after the reopen is not in the project")
        failures += 1

    # 5. The export carries all of it: picture at every scene, audio throughout,
    # and the caption text visible where it was placed.
    for seconds in (1.0, 5.0, 9.0, 13.0):
        level = mean(before, seconds)
        if level < 4.0:
            print(f"FAIL: the export is black at {seconds}s ({level:.1f})")
            failures += 1
    for at in (1.0, 7.0, 13.0):
        level = rms(before, at, 1.0)
        if level < -60.0:
            print(f"FAIL: the export has no audio at {at}s ({level:.1f} dB)")
            failures += 1

    # 6. Each edit changed its own place and nothing else.
    #
    # The caption spans 1.0-3.5 s, so the "untouched" sample sits at 3.8 s: the
    # first version compared a frame at 1.0 s and correctly reported that it had
    # changed — because the caption edit lives there. A claim has to sample
    # somewhere the claim is actually about.
    changed = sum(1 for left, right in zip(frame(before, 13.5), frame(after, 13.5)) if left != right)
    caption_change = sum(
        1 for left, right in zip(frame(before, 2.0), frame(after, 2.0)) if left != right
    )
    untouched = sum(1 for left, right in zip(frame(before, 3.8), frame(after, 3.8)) if left != right)
    print(f"   after the edit: last cut differs in {changed} byte(s), the retitled caption "
          f"in {caption_change}, an untouched moment in {untouched}")
    if changed == 0:
        print("FAIL: the clip edit did not reach the export")
        failures += 1
    if caption_change == 0:
        print("FAIL: the caption edit did not reach the export")
        failures += 1
    if untouched > 0:
        print("FAIL: an edit changed a moment it did not touch")
        failures += 1

    if failures:
        print(f"RESULT: {failures} full-production claim(s) failed")
        return 1
    print("RESULT: one project holds every pillar, survives a reopen, and one edit "
          "changes only what it touched")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
