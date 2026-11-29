# A module page reaches the adapter

Occurred: 2026-11-30

## The claim that was too wide

Row 143 said: "no Motion Canvas, Revideo, Manim, PixiJS, p5.js, D3/Vega-Lite, Three.js,
Blender, Bevy ADAPTER — and `or tools` composes through a companion's job only".

That reads as if each of those libraries would need its own adapter. It does not: p5.js, D3,
Three.js and PixiJS are JavaScript **libraries**, not renderers. They draw into a canvas (or
the DOM) from a page the person writes, and the HTML adapter already runs pages.

The question was whether the capture path can reach the way those libraries are *loaded*.
Every one of them ships as an ES module.

## The measurement

A fixture whose drawing code is `<script type="module">` and draws into a `<canvas>`
(`scripts/html-render/or-module-title.html`), captured by the shipped adapter:

```text
$ OR_CHROME_PATH=/usr/bin/chromium node scripts/html-render/render.js \
    scripts/html-render/or-module-title.html /tmp/esmfinal 6 320 180
rendered 6 frames into /tmp/esmfinal
$ md5sum /tmp/esmfinal/*.png | awk '{print $1}' | sort -u | wc -l
6
```

**Six distinct frames.** The module ran, its `window.frame` was found, and every capture saw
its index — so the adapter reaches a module page exactly as it reaches a classic one.

Three details worth recording:

* **a module runs in its own scope**, so `window.frame` must be assigned explicitly rather
  than declared bare. That is the fixture's shape and the reason the contract is worth writing
  down.
* **a canvas is captured the same way the DOM is** — `tab.screenshot` reads the composited
  page, so a library that draws into a canvas needs nothing extra.
* **the page is loaded from its own folder**, so a module's relative `import` resolves the way
  it does when a person opens the file.

## What that changes

Row 143's "what does not exist" now says the narrower true thing: those libraries need a PAGE,
not an adapter, and what does not exist is a page somebody has written. Motion Canvas,
Revideo, Manim, Blender and Bevy are different — each is a renderer or a scene engine with its
own authoring format, so each genuinely would need an adapter, and none has one.

## What this does NOT claim

* **No p5.js, D3, Three.js or PixiJS run is shipped as a fixture.** The fixture uses plain
  canvas 2D. What is proved is the LOADING and CAPTURE path, which is the shared precondition;
  proving a specific library would mean shipping that library, and the adapter's contract is
  that the person's page brings its own.
* **The lane that ships with the build is a shape assertion, not a browser run.** A lib test
  cannot start Chromium; the capture above was run by hand and is recorded here. A lane that
  skipped without a browser would be a green lane on the machines that never run it, so the
  lane asserts the fixture is a module that draws to a canvas and defines `window.frame`, and
  the script says which shape it reaches.
