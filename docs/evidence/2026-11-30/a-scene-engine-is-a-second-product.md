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
