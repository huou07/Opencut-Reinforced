# A scene engine that turned out to be a library

Date: 2026-11-30
Host: Debian 13.

## The wrong conclusion, recorded first

Earlier today I wrote, in the matrix and in an evidence page:

> *Manim cannot be installed on this host at all: `pycairo` needs a Python development install
> (`/usr/include/python3.13/Python.h` is absent) before any Manim code runs, so reaching it means
> owning a CPython build dependency on every platform.*

The observation was true. **The conclusion was not.** `python3-dev` is a package, not a property of
Manim, and one `apt-get install python3-dev` later:

```
$ /tmp/mvenv/bin/pip install manim && /tmp/mvenv/bin/manim --version
Manim Community v0.22.1
```

A missing build dependency on ONE host is not evidence about a product. I had already used that
reasoning correctly for Revideo — which fails on its own project layout, in its own code, on a host
where everything it needs is present — and then applied it incorrectly here.

## What Manim actually is

Round two, with the headers installed:

```
$ manim -ql --format=mp4 --media_dir /tmp/x scene.py OrgTitle
INFO  Rendered OrgTitle    Played 4 animations
$ ffprobe media/videos/scene/480p15/OrgTitle.mp4
h264, 854x480, 45 frames
```

A real video, from a real CLI, at a path **derived from the scene name**. That is the shape the
lottie, glTF and HTML companions already have: give the renderer a file, get a picture back. It is
not a second authoring format the product would have to own — it is a renderer you install.

So the distinguishing question was never "is this a video library or a scene engine". It is:

> **Can it be driven by giving it a file and reading a file back, or does it insist on owning the
> project the file lives in?**

Three.js: yes (proven — 6 frames, 6 distinct checksums). Manim: yes, with a wrapper. Revideo: no.
Blender and Bevy: no.

## The adapter

`scripts/manim-render/render.py` exists for the ONE thing Manim's CLI will not do: name its output
FILE. Manim derives a media directory from the scene name, so a caller cannot say where the result
goes. The script runs Manim's own documented command and moves the result.

Two defects it had, both found by running it:

1. **`MANIM_MEDIA_DIR` is not a variable Manim reads.** The first version set it and got
   `manim reported success but wrote no video under /tmp/or-manim-…` — because Manim had rendered
   happily into `./media` beside the person's scene. Fixed with `--media_dir` on the command line.
2. **The output path went nowhere.** The job's argument list passes `{output}`, and Manim's CLI has
   no such concept; the wrapper is what makes the promise true.

The catalogue entry (`id: "manim"`) claims `JobOutput::File` and `stitch: None`, because Manim muxes
one video itself — no frames to collect, nothing to stitch. That claim is the one the lane pins,
**proven red** by switching it to `JobOutput::Folder`:

```
assertion `left == right` failed: Manim muxes the video itself, so the job promises a file rather
than a folder
  left: Folder
 right: File
```

## End to end, through the shipped verbs

```
$ or tools check manim
manim: ready 0.22.1 — Manim renderer answered.

$ or tools start manim --input scripts/manim-render/or-scene.py
log: ~/.or/companions/manim/run.log
$ tail run.log
~/.or/companions/manim/out/manim-1796048439687.mp4
OR_EXIT=0

$ ffprobe … manim-1796048439687.mp4
h264, 854x480, 45 frames, 31 001 bytes
```

And the animation is REAL, not a still: frame 0 is 2 326 bytes and frame 44 is 17 494 bytes, with
different hashes. A renderer that captured one frame repeatedly would produce identical images and
report success — which is why the fixture has two animations in it.

## What is NOT claimed

- No Manim scene is editable as OR objects. The output is a video, inserted as media; the scene file
  stays the source, recorded beside the render.
- `or tools setup manim` runs `python3 -m pip install manim`, which fails on a host whose system
  Python has no `pip` (this one). That is the catalogue's documented install command and it is
  honest about what it runs; a person with a virtualenv or a Homebrew Python gets a different answer.
  The adapter itself does not care WHICH `manim` it finds — it asks `PATH`.
