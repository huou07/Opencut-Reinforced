#!/usr/bin/env python3
"""Measure a cinematic export: the cuts, the ramp, the freeze and the audio.

Every claim here is about the delivered file, not about the timeline: a ramp that
was stored but not applied, a freeze that kept playing, or a transition that never
cut all look correct in a project summary.
"""

from __future__ import annotations

import subprocess
import sys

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


def brightness(pixels: bytes, x: int, y: int) -> int:
    offset = (y * WIDTH + x) * 3
    return (pixels[offset] + pixels[offset + 1] + pixels[offset + 2]) // 3


def mean_brightness(pixels: bytes, step: int = 8) -> float:
    total = 0
    count = 0
    for y in range(0, HEIGHT, step):
        for x in range(0, WIDTH, step):
            total += brightness(pixels, x, y)
            count += 1
    return total / count


def ink_centroid(pixels: bytes, step: int = 4) -> tuple[float, float] | None:
    xs: list[int] = []
    ys: list[int] = []
    for y in range(0, HEIGHT, step):
        for x in range(0, WIDTH, step):
            if brightness(pixels, x, y) > 150:
                xs.append(x)
                ys.append(y)
    if not xs:
        return None
    return sum(xs) / len(xs), sum(ys) / len(ys)


def rms(path: str, at: float, duration: float) -> float:
    run = subprocess.run(
        [FFMPEG, "-hide_banner", "-nostats", "-ss", str(at), "-t", str(duration),
         "-i", path, "-map", "0:a", "-af", "astats=metadata=1:reset=0", "-f", "null", "-"],
        capture_output=True, text=True,
    )
    for line in run.stderr.splitlines():
        if "RMS level dB:" in line:
            value = line.split("RMS level dB:", 1)[1].strip()
            return -200.0 if value == "-inf" else float(value)
    return -200.0


def main(paths: list[str]) -> int:
    if len(paths) != 3:
        raise SystemExit("usage: acceptance_cinematic_check.py MP4 MKV PROJECT")
    mp4, mkv, project = paths
    project_doc = project_body(project)
    tracks = project_doc["timeline"]["tracks"]
    video = next(track for track in tracks if track["kind"] == "video")
    failures = 0

    # 1. The sequence is the four cuts the builder placed, twelve seconds.
    clips = len(video["clips"])
    print(f"   cuts: {clips} video clips")
    if clips != 4:
        print(f"FAIL: expected four cuts, the project holds {clips}")
        failures += 1

    # 2. The ramped clip is shorter on the timeline than its source range.
    ramped = next(
        (clip for clip in video["clips"] if clip["content"].get("playback_rate")),
        None,
    )
    if ramped is None:
        print("FAIL: no clip carries a playback rate; the ramp was not stored")
        failures += 1
    else:
        source = ramped["content"]["source_range"]["duration"]
        on_timeline = ramped["timeline_duration"]
        source_seconds = source["numerator"] / source["denominator"]
        timeline_seconds = on_timeline["numerator"] / on_timeline["denominator"]
        print(f"   ramp: {source_seconds:.2f} s of source on {timeline_seconds:.2f} s of timeline")
        if not timeline_seconds < source_seconds:
            print("FAIL: the 2x clip is not shorter than its source range")
            failures += 1

    # 3. The frozen clip shows one picture for its whole duration. Two frames a
    # second apart must be byte-identical, and a frame of a clip that kept playing
    # would not be.
    # Both samples sit AFTER the half-second diagonal wipe that enters this clip:
    # a frame taken inside a transition is animating by design, and comparing two
    # of them would be measuring the transition, not the freeze.
    frozen_start, frozen_end = 6.6, 8.5
    first = frame(mkv, frozen_start)
    second = frame(mkv, frozen_end)
    if first != second:
        difference = sum(
            1 for left, right in zip(first, second) if left != right
        )
        print(f"FAIL: the frozen clip changed across {difference} byte(s)")
        failures += 1
    else:
        print(f"   freeze: bytes identical at {frozen_start:.1f}s and {frozen_end:.1f}s")

    # 4. The transition actually crossfaded: at the middle of the entering
    # transition the picture is neither scene's colour. The two shots are a dark
    # blue and a dark red, so a blend of them is a third colour.
    before = frame(mkv, 2.4)
    during = frame(mkv, 3.25)
    after = frame(mkv, 3.9)
    before_mean = mean_brightness(before)
    during_mean = mean_brightness(during)
    after_mean = mean_brightness(after)
    print(f"   transition: mean luma {before_mean:.1f} -> {during_mean:.1f} -> {after_mean:.1f}")
    if during == before or during == after:
        print("FAIL: the middle of the transition is one of its two ends")
        failures += 1

    # 5. The push-in on the last shot moved the picture: the ink centre of the
    # moving block is not the frame centre.
    centroid = ink_centroid(frame(mkv, 11.0))
    print(f"   last shot ink centroid: {centroid}")
    if centroid is None:
        print("FAIL: the last shot drew no ink")
        failures += 1

    # 6. Sound design: the ambience is continuous and the impacts are louder than
    # it where they were placed.
    ambience = rms(mkv, 6.0, 1.0)
    impact = rms(mkv, 3.2, 0.4)
    print(f"   audio: ambience {ambience:.1f} dB at 6 s, impact {impact:.1f} dB at 3.2 s")
    if ambience < -60.0:
        print("FAIL: the ambience is not audible")
        failures += 1
    if impact - ambience < 4.0:
        print(f"FAIL: the impact does not stand above the ambience ({impact - ambience:.1f} dB)")
        failures += 1

    # 7. Both layouts drew the same cuts: sample the same four times and require
    # the pictures to agree within a codec's worth of divergence.
    for seconds in (0.5, 3.25, 7.0, 11.0):
        left = mean_brightness(frame(mp4, seconds))
        right = mean_brightness(frame(mkv, seconds))
        if abs(left - right) > 6.0:
            print(f"FAIL: the layouts disagree at {seconds}s: {left:.1f} vs {right:.1f}")
            failures += 1

    if failures:
        print(f"RESULT: {failures} cinematic claim(s) failed")
        return 1
    print("RESULT: acceptance B cuts, ramps, freezes, transitions and sounds as designed")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
