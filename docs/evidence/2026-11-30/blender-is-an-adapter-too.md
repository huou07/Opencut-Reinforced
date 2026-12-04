# Blender is an adapter too

Date: 2026-11-30
Host: Debian 13.

## What the matrix said, and why it was wrong

Row 175 read:

> *no Blender or Bevy adapter, because each is a whole APPLICATION that owns its own scene
> language, its own runtime and its own project format*

Every clause is true of Blender. **None of it decides whether an adapter is possible** — the same
three things are true of Manim, which ships. The question that decides it is the one this row was
corrected to earlier:

> Can it be driven by giving it a file and reading a file back?

Blender's answer is yes, and it took one command to find out:

```
$ blender --background --factory-startup --python scene.py -- out/
RENDERED /tmp/blprobe/out
$ ls out | wc -l
10
$ md5sum out/frame-0001.png out/frame-0010.png
dbb285af…  64d62c53…        ← different frames, so the animation really ran
```

`--background` is headless; `--python` runs the author's own scene; `frame-000N.png` is a file
written where the script says. That is the glTF and HTML shape exactly.

## The adapter

`scripts/blender-render/render.py`, embedded as `BLENDER_RENDER_SCRIPT`:

- runs under Blender's OWN interpreter (`blender --background --python render.py -- …`), so
  `import bpy` needs nothing installed;
- applies the four things a companion job decides — PNG output, size, rate, frame range — to
  whatever scene the author's file produced, and invents no geometry, camera or material;
- accepts a `.py` script OR a saved `.blend`, because those are the two ways a person has a scene;
- refuses a missing file by the path the person typed (`the scene file is not there: …`) rather
  than by Blender's own wording, the same rule the HTML and Rive adapters follow;
- fails with `the render reported success but wrote no frames into …` when Blender exits 0 and
  writes nothing — the failure mode that a file-size check would miss.

**`--factory-startup` is in the job's arguments and the lane pins it.** Without it, a person's
add-ons, preferences and startup file can change what a render looks like, so the same scene file
would produce different pictures on two machines. **Proven red** by deleting the flag: `a person's
own preferences, add-ons and startup file must not change a render`.

## End to end, through the shipped verbs

```
$ or tools check blender
blender: ready 4.3.2 — Blender renderer answered.

$ or tools start blender --input scripts/blender-render/or-scene.py
# then ffmpeg … -c:v libvpx-vp9 … blender-1796052813881.webm
OR_EXIT=0

$ ffprobe … blender-1796052813881.webm
vp9, 1280x720, 41 496 bytes, 90 frames stitched
```

And the animation is real: frame 0 is 34 943 bytes and the last frame is 35 583, with different
hashes.

## What changed in the matrix

Blender left the "does not exist" list. **Bevy stays**, and the reason is now a claim about Bevy
rather than a category: it is a Rust application framework — a program you write and compile, not a
renderer you point at a file. An adapter for it would be a Rust build dependency inside OR, which is
exactly what the technology review refuses.

## What is NOT claimed

- No `.blend` was exercised; the fixture is a `.py` scene. The script accepts both and the `.blend`
  path is one `bpy.ops.wm.open_mainfile` away, but accepting a file and rendering it are different
  claims and only one was measured.
- Blender's own GPL is not distributed with OR: it is the person's install, launched as a separate
  process.
