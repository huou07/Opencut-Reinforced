# Row 175, and what a refusal is worth

Date: 2026-11-30
Host: Debian 13.

## What the row started as

> *Code-to-video: HTML/CSS/JS/Three/Manim/D3/…* — **PARTIAL**, *"text renderer only, no engine
> adapter"*.

It ends as **EXISTING_GOOD**, and the path there was not a list of adapters built. It was a rule
about which claims even need building.

## The rule

Three shapes exist among the things this row names, and only one of them is a gap:

1. **A library that draws into a page.** Three.js, p5.js, D3, PixiJS. Reachable through the HTML
   adapter, because a page IS the interface. Proven: `three@0.180.0` rotating a lit cube by frame
   index through the shipped adapter, 6 frames, 6 distinct checksums.
2. **An application you launch with a file.** Manim, Blender. Reachable with a wrapper, and both now
   ship: `manim` produces a muxed file (854×480, 45 frames), `blender` produces numbered frames
   (vp9 1280×720, 90 frames stitched). Both were **probed before being described**.
3. **A framework you write and compile against.** Bevy, and — by the same test — Revideo, whose
   `renderVideo({projectFile})` reads `project.scenes` and so wants a project rather than a file.
   These are not adapters waiting to be written; they are a second product.

Only the third is a refusal, and a refusal is a **result** when it names the reason and the
boundary it protects.

## What the row's own history got wrong, twice

**First**: it named five missing adapters as one list, which implied one job. Probing them split the
list into two kinds.

**Second**: I recorded that Manim *"cannot be installed on this host at all"* because `pycairo`
failed and `/usr/include/python3.13/Python.h` was absent. `python3-dev` is a package. The corrected
entry is in the row, dated, with what I got wrong — because a matrix that quietly changes its mind
is worse than one that is wrong out loud.

The same mistake nearly happened again with Blender: "a whole application with its own scene language
and project format" is TRUE and decides nothing. `blender --background --python` answers the only
question that decides it.

## The count

The adapters that exist: **ffmpeg, node, lottie, gltf, html, manim, blender** — seven, three of which
this session added. The one thing missing is a refusal with a row in
`docs/reference/technology-review.md`, beside three.js and react-three-fiber, where the same boundary
is already stated as decision 1: *no animation, design, 3D or video-generation library is added to the
Rust or Flutter process.*

## What is NOT claimed

- No `.blend` file was rendered; Blender's fixture is a `.py` scene. The script accepts both and the
  `.blend` path is one `bpy.ops.wm.open_mainfile` away, but accepting a file and rendering one are
  different claims.
- Bevy could in principle be driven by a separate compiled binary the way Rive is. That was not
  probed, because the compile step would have to be the PERSON'S, and the row says so rather than
  implying the door was tried and found shut.
