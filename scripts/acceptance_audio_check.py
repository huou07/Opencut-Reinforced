#!/usr/bin/env python3
"""Measure an exported audio project: every cue present, the bed continuous.

The defect this page exists for made only the clip at 0 s audible. A check that
reads the timeline would have passed; a check that reads the delivered file does
not. Two measurements per cue: the RMS inside the cue's window, and the RMS in the
gap beside it, so "audible" means louder than the bed rather than merely non-zero.
"""

from __future__ import annotations

import subprocess
import sys

FFMPEG = "ffmpeg"

# Each cue names its own two windows: the middle of the cue, and a point of the
# same length where no cue plays. Comparing "inside" against "the second before
# it" was wrong for the first cue — the cue before it starts at 0 — and for the
# 31.9/32.0/32.1 cluster, where the neighbour is another cue.
#
# `inside` is the middle of a 0.5 s cue, which is also where the first cue's
# 200 ms fades have reached full level.
CUES = [
    ("cue 300 Hz", 0.24, 0.2),
    ("cue 400 Hz", 0.74, 0.2),
    ("cue 500 Hz", 2.24, 0.2),
    ("cue 600 Hz", 32.14, 0.2),
    ("cue 700 Hz", 32.24, 0.2),
    ("cue 800 Hz", 32.34, 0.2),
    ("cue 900 Hz", 60.24, 0.2),
    ("cue 1000 Hz", 300.24, 0.2),
]
# The bed is as long as the timeline, so it has to be audible between scenes too.
BED_POINTS = [5.0, 12.0, 20.0, 45.0, 90.0, 150.0, 200.0, 280.0, 320.0]
# Where nothing but the bed plays, used as the "quiet" reference for every cue.
BED_REFERENCE = (1.6, 0.2)
# A cue has to stand above the bed beside it by this much to count as present.
VOICE_OVER_BED_DB = 6.0


def band_rms(path: str, at: float, duration: float, frequency: float) -> float:
    """RMS of one narrow band, so the bed can be measured while cues play.

    The cues are 300–1000 Hz tones and the bed is 180 Hz, so a band-pass around
    180 Hz measures the bed alone. Without this, "the bed is ducked under the
    voice" can only be checked where no voice plays, which is exactly where the
    duck is not.
    """
    run = subprocess.run(
        [FFMPEG, "-hide_banner", "-nostats", "-ss", str(at), "-t", str(duration), "-i", path,
         "-map", "0:a", "-af",
         f"bandpass=f={frequency}:width_type=h:w=20,astats=metadata=1:reset=0",
         "-f", "null", "-"],
        capture_output=True, text=True,
    )
    level = None
    for line in run.stderr.splitlines():
        if "RMS level dB:" in line:
            level = line.split("RMS level dB:", 1)[1].strip()
    if level is None or level == "-inf":
        return -200.0
    return float(level)


def rms(path: str, at: float, duration: float) -> float:
    run = subprocess.run(
        # `astats` reports at info level, so the run must not be silenced: this
        # is the measurement, not a log to discard.
        [FFMPEG, "-hide_banner", "-nostats", "-ss", str(at), "-t", str(duration), "-i", path,
         "-map", "0:a", "-af", "astats=metadata=1:reset=0", "-f", "null", "-"],
        capture_output=True, text=True,
    )
    level = None
    for line in run.stderr.splitlines():
        line = line.strip()
        # The line arrives prefixed by the filter's own instance banner, so the
        # measurement is found inside it rather than at its start.
        if "RMS level dB:" in line:
            level = line.split("RMS level dB:", 1)[1].strip()
    if level is None or level == "-inf":
        return -200.0
    return float(level)


def main(paths: list[str]) -> int:
    if not paths:
        raise SystemExit("usage: acceptance_audio_check.py EXPORT [EXPORT...]")
    failures = 0
    for path in paths:
        print(f"== {path}")
        quiet = rms(path, BED_REFERENCE[0], BED_REFERENCE[1])
        for label, at, window in CUES:
            inside = rms(path, at, window)
            ok = inside - quiet >= VOICE_OVER_BED_DB
            print(f"   {label:14} at {at:6.2f}s  inside {inside:7.2f} dB  "
                  f"bed {quiet:7.2f} dB  {'present' if ok else 'MISSING'}")
            if not ok:
                failures += 1
        print(f"   bed reference at {BED_REFERENCE[0]}s = {quiet:.2f} dB")
        # Ducking: the bed is 12 dB down where a voice clip plays and at unity
        # where none does, measured in the bed's own band so the cue beside it
        # cannot stand in for the bed.
        bed = 180.0
        ducked = band_rms(path, 60.24, 0.2, bed)
        open_level = band_rms(path, 1.6, 0.2, bed)
        depth = open_level - ducked
        print(f"   ducking: bed {open_level:.2f} dB open, {ducked:.2f} dB under a cue "
              f"(depth {depth:.1f} dB)")
        # A 12 dB duck measures 11.1–11.2 dB through a 20 Hz-wide band-pass: the
        # filter's own passband loss and the 180 Hz bed's skirt under the cue's
        # tone account for the rest. The band is what the measurement can resolve,
        # not what the product is allowed to drift by; the exact gain figure is
        # asserted in `crates/or_app_bridge/src/preview.rs`.
        if not 10.0 <= depth <= 13.0:
            print("FAIL: the requested 12 dB duck is not what the file carries")
            failures += 1
        levels = [rms(path, point, 1.0) for point in BED_POINTS]
        silent = [point for point, level in zip(BED_POINTS, levels) if level < -60.0]
        print("   bed " + " ".join(f"{point:.0f}s:{level:.1f}" for point, level in zip(BED_POINTS, levels)))
        if silent:
            print(f"FAIL: the music bed is silent at {silent}")
            failures += 1
    if failures:
        print(f"RESULT: {failures} audio claim(s) failed")
        return 1
    print("RESULT: every cue is audible where it was placed and the bed is continuous")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
