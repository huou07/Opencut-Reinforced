# An HTML page that becomes a clip

Date: 2026-11-29

## What the row said, and the narrowest honest thing to do about it

Row 143 names HTML/CSS/JS/Three/Manim/D3 as code-to-video sources and recorded that **no
engine adapter exists**: "nothing in the tree evaluates JavaScript or drives an external
animation engine". That statement is still true and must stay true — this project's
technology review refuses a JavaScript runtime and a second renderer beside wgpu inside the
product, because a browser is both.

So the honest move is the one the Lottie and glTF routes already make: **an adapter as a
sidecar**. Catalog id `html`, MIT, `puppeteer`. OR starts a browser, the browser runs the
page's CSS and JavaScript, the script captures frames, FFmpeg stitches them. OR reads the
file it produced and the page stays the source.

## The five pieces, and where each one is

| Piece | Where |
|---|---|
| The renderer | `scripts/html-render/render.js`, embedded as `HTML_RENDER_SCRIPT` |
| The catalog entry | `crates/or_core/src/external_tools.rs` — project-scoped, `puppeteer`, `run: None` |
| The job | program `node`, args `{script} {input} {frames} 90 1280 720`, folder output, VP9 stitch |
| The fixture | `scripts/html-render/or-title.html` |
| The fixture maker | `scripts/make_html_fixture.sh` |

## The fixture is built to fail if the adapter is wrong

`or-title.html` animates **twice**: a CSS `@keyframes` pulse on the dot, and a
`window.frame(index)` that lifts and fades the label. That second one is the point. A
renderer that loads the page, ignores the frame index and screenshots ninety times produces
ninety identical images and reports success — so `scripts/make_html_fixture.sh` compares the
first and last frame and **fails** if they match:

```
FAIL: frame-0000.png and frame-0089.png are identical, so the adapter never reached window.frame
```

The last frame is found with `ls | tail -n 1` rather than spelled `frame-0089.png`: a
hard-coded name would silently compare frame 0 with itself the day somebody captures a
shorter run, which is a check that passes by asking the wrong question.

The frames themselves land under `target/html-fixture-frames`, not a `mktemp` folder,
because the command is recorded in the provenance sidecar: `/tmp/tmp.LlYIBJs427` in an
evidence record is a path nobody can follow, and a fixture's own record has to be
checkable.

## What the real runs found

Run against Chromium on the Debian host with `puppeteer@13.7.0` installed in a scratch
companion folder:

- 10 frames at 320×180 → three distinct checksums across frames 0, 5 and 9, so the page
  really animates per frame.
- 90 frames at 1280×720 → frame 0 is 12 056 bytes and frame 89 is 13 659 bytes; the VP9
  stitch produces a **30 433-byte** WebM, which is the size of the committed fixture
  (`scripts/ui_scenarios/companion-html-title.webm`, beside its
  `.orprovenance.json` naming `tool_id: html`, version 13.7.0 and the exact command).
- The fixture maker run end to end: `scripts/make_html_fixture.sh` with
  `OR_CHROME_PATH=/usr/bin/chromium` on this host, 90 frames captured, the first/last
  comparison passing, the VP9 stitch written, and `or tools provenance write` recording
  the run — the first invocation of the whole chain, not a rehearsal of it.
- An absolute page path works as well as a relative one, because the page is loaded by URL
  from its own folder so a relative stylesheet or image resolves the way it does when a
  person opens the file.
- One frame is accepted, which is a still card and not an error.
- A page that is NOT there exits **2** with `the page is not there: /tmp/…/nope.html` — the
  path the caller gave, not the `ERR_FILE_NOT_FOUND` URL the browser would have named. That
  check was added after the CLI's end-to-end run reported the browser's version of the
  sentence, which names a URL nobody typed.
- A page whose script throws exits **1** with `the page reported 1 script error(s); the
  frames are kept` — kept because a person can look at what did render, and non-zero because
  a page that fails to parse still loads and would otherwise be a silent success.

## One defect the real run caught

The script began with a bare `require('puppeteer')`, which resolves from the SCRIPT's own
folder. The app installs the package into the **companion** folder and runs the script from
there, so the first real invocation failed with `MODULE_NOT_FOUND` — the Lottie script had
already solved this with `OR_COMPANION_DIR` and the HTML one now does the same, falling back
to a plain require only when that variable is unset.

## What this does NOT claim

- **Not that OR runs JavaScript.** It does not, and this slice adds no evaluator. Every
  page is executed by a browser in a separate process, and `or_core` gains a catalog entry
  and a string constant.
- **Not that a page becomes editable layer by layer.** What arrives is a render plus the
  source, exactly the agreement every companion makes. The page stays editable in the tool
  that authored it.
- **Not that Manim, D3, Three.js or Motion Canvas are supported.** They are programs a
  page or a script could use; this adapter runs a PAGE. A D3 chart in a page renders; a
  Manim script does not, and the row keeps saying so.
- **Not that the browser is bundled.** `npm install puppeteer` downloads one; the panel
  states the size and the licence before anybody runs it.
