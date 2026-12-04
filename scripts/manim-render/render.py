#!/usr/bin/env python3
"""Renders a Manim scene file to one video file, for OR's companion catalogue.

Usage:
    render.py <scene.py> <output.mp4> [<scene-class>] [<quality>]

Manim is a scene engine with its own CLI, and this script exists for one reason: that CLI
names an OUTPUT DIRECTORY derived from the scene name rather than a file, so a caller
cannot say where the result goes. This runs the same CLI Manim documents and then moves
the file it produced to the path OR asked for.

Exit codes: 2 usage, 3 the scene file is not there, 4 Manim failed, 5 Manim reported
success but wrote nothing, 6 the file could not be copied.

Nothing here re-implements Manim. A scene is written in Manim's own language, with Manim's
own animations, and drawn by Manim's own renderer.
"""
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

# Manim's quality presets, as its CLI spells them. `l` is 854x480 at 15 fps — a preview —
# and `h` is 1920x1080 at 60 fps. OR asks for the lowest by default because a companion
# render is a first look at a scene, not a delivery.
QUALITIES = {"l": "480p15", "m": "720p30", "h": "1080p60"}


def fail(code: int, message: str) -> "NoReturn":
    print(message, file=sys.stderr)
    raise SystemExit(code)


def main(argv: list[str]) -> int:
    if len(argv) < 3:
        fail(2, "usage: render.py <scene.py> <output.mp4> [<scene-class>] [<quality>]")
    scene_path = Path(argv[1]).expanduser()
    output_path = Path(argv[2]).expanduser()
    scene_class = argv[3] if len(argv) > 3 else ""
    quality = argv[4] if len(argv) > 4 else "l"

    if not scene_path.is_file():
        # Named by the path the person typed rather than by Manim's own "File not
        # found", the same rule the HTML adapter's missing page follows.
        fail(3, f"the scene file is not there: {scene_path}")
    if quality not in QUALITIES:
        fail(2, f"quality must be one of {', '.join(sorted(QUALITIES))}, not {quality!r}")

    manim = os.environ.get("OR_MANIM_PROGRAM") or shutil.which("manim")
    if not manim:
        fail(4, "manim is not on PATH; install it with `pip install manim`")

    # A private media directory per run, so two renders of one scene cannot see each
    # other's output and this script never cleans up somebody else's work.
    with tempfile.TemporaryDirectory(prefix="or-manim-") as workspace:
        # `--media_dir` on the COMMAND LINE, not an environment variable: Manim reads no
        # such variable, so the first version of this script rendered happily into
        # `./media` beside the person's scene and then reported that nothing was written.
        command = [
            manim,
            f"-q{quality}",
            "--format=mp4",
            "--disable_caching",
            "--media_dir",
            workspace,
            str(scene_path),
        ]
        if scene_class:
            command.append(scene_class)
        completed = subprocess.run(
            command, capture_output=True, text=True, env=dict(os.environ)
        )
        if completed.returncode != 0:
            # Manim's own words: they name the line of the scene that failed.
            tail = (completed.stderr or completed.stdout or "").strip()
            fail(4, f"manim failed: {tail[-2000:]}")

        produced = Path(workspace) / "videos" / scene_path.stem / QUALITIES[quality]
        stem = scene_class or scene_path.stem
        chosen = produced / f"{stem}.mp4"
        if not chosen.is_file():
            candidates = sorted(produced.glob("*.mp4"))
            if not candidates:
                fail(5, f"manim reported success but wrote no video under {produced}")
            chosen = candidates[0]
        output_path.parent.mkdir(parents=True, exist_ok=True)
        try:
            shutil.copyfile(chosen, output_path)
        except OSError as error:
            fail(6, f"the render could not be written to {output_path}: {error}")

    print(str(output_path))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
