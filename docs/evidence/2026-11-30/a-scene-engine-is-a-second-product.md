# A scene engine is a second product

Date: 2026-11-30
Host: Debian 13, Node 24.21.0, npm reachable.

## The question

Row 175 named five things that did not exist as adapters: Motion Canvas, Revideo, Manim, Blender,
Bevy. Two of those (Motion Canvas, Revideo) are Node libraries, and this product already has a
proven pattern for a Node sidecar that renders a page — the HTML adapter. So the honest question
was not "does Revideo work" but **"is Revideo the same SHAPE as a page"**.

## What was measured

`npm install @revideo/renderer@0.11.0` in a scratch folder: it installs, it is MIT, and it pulls
`@revideo/core`, `@revideo/2d`, `@revideo/ffmpeg`, `@revideo/telemetry`, `@revideo/vite-plugin`
and `puppeteer`.

Three attempts to render, each failing one layer deeper:

| Attempt | Failure | What it meant |
|---|---|---|
| `scene.tsx` exporting `makeScene2D(...)` | `Cannot find module '@revideo/vite-plugin'` | the renderer needs its own build pipeline |
| after installing it | `Cannot find module '@revideo/ui'` | and its own UI bundle |
| after that | `project.scenes is not iterable` | **and a PROJECT, not a scene** |

The last one is decisive. `renderVideo({projectFile})` reads `project.scenes`, so `projectFile` is a
`project.ts` that declares a project — with its own scaffolding, its own vite config and its own
scene registry. The documented entry point is `Path to the project.ts file`.

A `.ts` scene written to look like the docs' `makeScene2D` example also failed to parse, because the
project's own transform config is what teaches vite to read JSX in `.ts`; outside a Revideo project
there is no such config.

## Why that is the boundary, not a bug to work around

The HTML adapter works because a PAGE is the interface: `render.js` opens `file://…/or-title.html`,
calls `window.frame(i)` and screenshots. The page owns nothing — the author writes HTML.

Revideo owns a project layout. Supporting it means the product ships and maintains that layout:
`project.ts`, the vite config, the scene registry, the dependency versions that make them agree. That
is a second authoring format the product would have to OWN, and it is exactly what the technology
review refuses ("no animation, design, 3D or video-generation library is added to the Rust or
Flutter process") for in-process code and what makes a sidecar different from an adapter-over-a-
format.

Manim, Blender and Bevy are the same answer for a stronger reason: each is a whole application.

## What changed in the record

Row 175's gap clause now separates the two kinds:

* a LIBRARY that draws into a page — Three.js, p5.js, D3, PixiJS — is reachable through the HTML
  adapter, proven with a real `three@0.180.0` page;
* a scene ENGINE that owns its project layout — Motion Canvas, Revideo, Manim, Blender, Bevy — is a
  second product to host, and Revideo's `project.scenes` is the measurement that says so.

The row stays PARTIAL, and now says why in terms a reader can check rather than in terms of taste.

## What is NOT claimed

No Revideo render was ever produced — the attempt stopped at `project.scenes`, and this page says
so rather than implying a working integration that was then declined. Nothing here says Revideo is
unsuitable software; it says the shape does not match.

## Manim, probed the same way

Revideo failed on its project layout. The obvious question was whether Manim is different — it has a
real CLI (`manim render`), which is the interface the companion catalog wants.

It is not different, and it fails EARLIER:

```
$ python3 -m venv /tmp/mvenv && /tmp/mvenv/bin/pip install manim
  Collecting pycairo ...
  ../cairo/meson.build:51:15: ERROR: Python dependency not found
  error: metadata-generation-failed

$ ls /usr/include/python3.13/Python.h
NO Python.h
```

`pycairo` is a C extension and needs a Python **development** install to build against. This host has
the runtime and not the headers, so Manim cannot be installed here at all — before any Manim code
runs, before any scene is authored, before any frame is drawn.

That is the same conclusion as Revideo from the opposite direction. Revideo asks the product to own
a **project layout** (vite config, scene registry, transform pipeline). Manim asks it to own a
**CPython build dependency** on every platform OR ships. Both are "a second product wearing an
adapter's clothes", and neither is a page.

The distinguishing question is therefore not "is this a video library?" but **"can it be driven by
giving it a file that describes a picture?"** Three.js can — that is what the shipped HTML adapter
proves (6 frames, 6 distinct checksums). A scene engine cannot, because the file it wants is its own
project.
