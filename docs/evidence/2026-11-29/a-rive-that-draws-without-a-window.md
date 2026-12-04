# A Rive that draws without a window

Date: 2026-11-29
Commit: `5c27f4e1`, `bf1b6c67`
Rows: Rive (matrix), ADR 0025

## What was asked

The owner took the decision ADR 0023 was waiting for, with four conditions: official
runtime rather than a reimplementation; optional, pinned and compatibility-checked, so OR
starts and edits video without it; licence, buildability and renderer support checked
before choosing; and the plugin system out of scope.

## What was checked before anything was written

| Question | Answer | How |
|---|---|---|
| Licence | MIT | the raw `LICENSE` file of `rive-app/rive-runtime`, not the repository badge |
| Newest tag | `runtime-v0.1.830` | `git ls-remote --tags` |
| Builds on Debian 13 | **yes** | its own `build/build_rive.sh release` produced `librive.a`, `librive_pls_renderer.a`, `librive_decoders.a` and the rest |
| Builds on macOS 27.2 | toolchain present | Xcode 27.2, Apple clang 21 |
| Builds on Windows 11 | toolchain present | VS 2022 BuildTools, MSVC 14.44, Windows SDK; its docs ask for the *C++ Clang Compiler for Windows* component |
| Which backends a default build carries | GL only | `nm` over `librive_pls_renderer.a` finds `RenderContextGLImpl` and nothing else |
| Headless on a display-less host | **yes** | a surfaceless EGL context (`EGL_PLATFORM_SURFACELESS_MESA`) initialises against Mesa and reports EGL 1.5 |
| Is there a wgpu backend? | yes, opt-in | `rive::ore::ContextWGPU::Make(wgpu::Device, wgpu::Queue, …)`, shipped behind Dawn-derived headers and `with-webgpu` |

The wgpu backend was the tempting choice — OR already owns a device — and it was rejected
for the reason the whole ADR turns on: it exists only in a build configured for it, and an
optional dependency that OR must be able to start without cannot be a `cargo` dependency of
the process that has to start.

## What was built

`scripts/rive-render/` holds the companion: `main.cpp` (load, choose, advance, fit, write),
`egl_context.hpp` (one headless context per platform), `png_writer.hpp` (a PNG writer with
no dependency at all, using stored deflate blocks) and `build_rive_companion.sh` (the
recipe, with the tag pinned in one place). The catalog entry is id `rive`, category
Animation, `package: None`, a job that writes `frame-NNNN.png` and an FFmpeg VP9 stitch —
the same shape as glTF and HTML.

## Three defects the build found, and what each teaches

1. **`llvm-ar` is not `ar` on this host.** The runtime's archive step calls it by name; a
   Debian install has `ar` and, without the `llvm` package, nothing at that path. Symptom:
   `llvm-ar: not found` at the end of a twenty-minute compile.
2. **The release objects are LLVM bitcode.** Linking without `-flto` reports
   `file format not recognized`, which reads like a corrupt archive rather than a missing
   flag.
3. **A feature macro defined on one side only is an ODR violation.** The first working
   render aborted with `std::bad_alloc` inside the first artboard. The cause was not
   memory: `rive.make` shows the library compiled with `WITH_RIVE_TOOLS`, `RIVE_CANVAS`,
   `RIVE_DESKTOP_GL`, `WITH_RIVE_LAYOUT` and friends, and a class whose layout those macros
   change had two different layouts across the ABI. The build script now copies that list
   from the build that produced the archives, and the lane asserts the list is there —
   because the symptom is an allocation failure, not a link error.

## Proof it draws

```
rive-render additive_blendmode_test.riv /tmp/riveframes 3 30 128 96
drawing state machine State Machine 1
wrote 3 frame(s) at 128x96 into /tmp/riveframes

frame-0000: 128x96 depth=8 ctype=6 opaque=0/12288     distinct_colours=0
frame-0001: 128x96 depth=8 ctype=6 opaque=9216/12288  distinct_colours=80
frame-0002: 128x96 depth=8 ctype=6 opaque=9216/12288  distinct_colours=84
```

The PNGs were decoded back and counted rather than trusted: correct signature, correct
depth and colour type, and real pictures whose opaque area and colour count change between
frames. Frame 0 being transparent is the asset's own first frame, not a failure.

`rive-render --version` answers `rive-render (rive-runtime runtime-v0.1.830)`.

## End to end, through the product

The helper alone is not the claim. `or tools check rive` and `or tools start rive` were
run on this host against a companion folder holding only the built helper:

```
$ or tools check rive
rive: ready 0.1.830 — Rive renderer is installed in OR's companion folder: /tmp/orcomp/rive.

$ or tools start rive --input additive_blendmode_test.riv
rive Running for 0s as process 2904108.
rive-render … /tmp/orcomp/rive/out/rive-1795954788606 90 30 1280 720
# then ffmpeg … -c:v libvpx-vp9 … rive-1795954788606.webm
writes: /tmp/orcomp/rive/out/rive-1795954788606.webm
```

Ninety frames at 1280x720, stitched, `OR_EXIT=0`, and the delivered file checked rather
than assumed: `ffprobe` reads `codec_name=vp9 width=1280 height=720`, `-count_frames`
reads **90** frames, and a frame extracted from the middle of the delivered video decodes
to 2 764 800 bytes carrying **843 distinct colours**. A clip, not an empty container.

## Two defects that only the end-to-end run could find

Neither is visible to a unit lane, because both are about the seam between the product
and a program that is not a node script:

1. **The companion folder was not on `PATH`.** The job wrapper `cd`s into it — which is
   what every npm companion needs — and stopped there. A compiled program named the way a
   person types it (`rive-render`) is invisible as a bare word unless that folder is on
   the path, so the run would have failed with "command not found" in a log read after
   the render was already reported failed. Fixed in `script_body`, and the probe got the
   same treatment so `or tools check` and `or tools start` answer about the same
   environment. Lane **proven red** by disabling the prepend.
2. **The helper assumed its frames folder existed.** `frame-0000.png` → `cannot write …`.
   The HTML and glTF scripts both create their own output folder
   (`fs.mkdirSync(outDir, { recursive: true })`); the compiled helper did not, and there
   is no reason a caller should have to know that. `make_directory` now does it — `mkdir
   -p` semantics, no dependency — and the failure moved from "the first render of any
   job" to a startup refusal that names the folder.

The second is the more interesting one: two companions doing it correctly is not a rule,
it is a coincidence until something breaks it. What made it a rule was writing it where
the program that writes frames can enforce it.

## The setup step, which also was not what it looked like

`or tools setup rive` is what a person presses before any of the above. It ran, printed
nothing useful and left nothing behind, for four reasons that only running it could
reveal:

1. it ran in the person's current directory, so the recipe it invoked had never been
   written anywhere;
2. it staged only the RECIPE. A `render.js` is one file; a recipe that compiles is not —
   it names `main.cpp`, which includes two headers;
3. the recipe wrote the helper into `./out`, and the folder the job's `PATH` carries is
   the companion folder itself, so the binary existed and nothing found it;
4. the catalog's command was `RIVE_RUNTIME_SRC=$HOME/rive-runtime; export … bash x`,
   whose second command has the leftover word as its program — a setup that reports
   success having done nothing.

Fixed at each owner: the working directory is the companion folder, the job model gained
`sources` and the Rive entry ships its three files, the recipe defaults its output to its
own folder, and the command is one program with an environment.

After the fix, on this host: setup staged four files, built the helper where the job
looks, `or tools check rive` answered `ready 0.1.830`, and `or tools start rive` produced
the 90-frame clip described above.

The pattern across all four is the same one this seam keeps teaching: **two companions
doing a thing correctly is a coincidence, not a rule.** It becomes a rule where the
program that needs it can enforce it, and it stays true only where a lane reads the
structure rather than a happy path.

## Two platforms, two backends, the same picture

macOS caps Core OpenGL at 4.1 and Rive's GL backend requires 4.2, so the Linux path
could never draw on a Mac. The runtime's macOS build carries a Metal backend, which is
what the platform has instead, and it needs no window — a texture and a command queue are
enough, so it works over ssh exactly as the GL path does.

The helper is split along one line. `main.cpp` loads the file, chooses an artboard,
advances a state machine and writes PNGs; it knows nothing about the GPU. `Surface` is the
only thing that does, with one implementation per platform.

Both machines rendered the SAME file:

| Host | Backend | Frame 0 | Frames 1+ | Distinct colours |
|---|---|---|---|---|
| Debian 13, Intel UHD 770 | `opengl` (EGL surfaceless, GL 4.6) | 0 opaque | 9 216 opaque pixels | 80 |
| macOS, Apple silicon | `metal` (MTLTexture + blit) | 0 opaque | 9 216 opaque pixels | 46 |

The opaque area agrees exactly, which is the part that has to — it is the artboard's own
geometry. The colour count differs because the two backends resolve the same gradients
with different dithering; this page does not claim the pictures are byte-identical across
backends, and nothing in the product needs them to be.

### Four defects, three of them mine

1. **`extra_objects` under `set -u`.** bash 5 treats `"${empty[@]}"` as empty; bash 3.2 —
   which is `/bin/bash` on macOS — treats it as unbound and aborts. The array was never
   used; it is gone.
2. **glad given a NULL loader on macOS.** That is not "use the framework": glad
   dereferences it and the process dies before the first frame. The loader is now `dlsym`
   against the OpenGL framework, which is the documented lookup for a CGL context.
3. **Metal's `flush` records into the command buffer it is HANDED.** I passed none, so
   every draw went to nil and the helper wrote four perfectly transparent PNGs and
   reported success. An empty frame and a blank frame are the same bytes.
4. **Reallocating the GL texture every frame** destroyed the storage the render target was
   attached to: frame 1 drew, frames 2 onward were empty. My first check looked at the
   LAST frame and saw a pass.

The last two are the lesson this seam keeps repeating: *it ran* and *it drew something* are
different claims, and only a per-frame count of non-transparent pixels tells them apart. A
single-frame check is a lane that can be green while the product is empty.

## What the file holds is a question

`ai_assitant.riv` — the runtime's own test asset — carries FOUR artboards:

    {"bytes": 2929, "artboards": [{"name": "Artboard 3", …}, {"name": "base", …},
                                  {"name": "Artboard", …}, {"name": "Artboard 2", …}]}

Before this, `or tools start rive` meant "render whichever artboard the file lists
first", and nothing said which. That is not a missing feature; it is an export of the
wrong artboard with no way to notice.

So the helper gained `--describe FILE`, printing one JSON object: the file's size, and per
artboard its name, its bounds, its animations and its state machines. The catalog gained
`ToolDescriptor.describe` — a command that ANSWERS what a job's input holds — and only the
Rive entry declares one, because every other companion renders exactly one thing and would
have nothing to say.

The choice reaches the pixels, and that was checked before any UI existed: the same file,
the same frame, two artboards —

    --artboard "Artboard 3"   frame-0001.png  sha256 f4966493…
    --artboard "base"         frame-0001.png  sha256 cb32c036…

Different bytes. A dialog that only relabelled the output would have produced the same
ones.

The panel then asks: artboards when there is more than one, and for the chosen artboard
its state machines or its animation. What it sends is a `CompanionJobChoice` — three
optional names — which Rust turns into the flags the program already accepts. Four limits,
each deliberate:

- one artboard with at most one machine opens no dialog, so the common case is unchanged;
- only what was chosen is sent, because an unset field means "whatever the file opens
  with" and a dialog that always sent a value would become a second default;
- a state machine together with an animation is refused in both layers — two ways to
  advance one artboard would fight, and a silent choice between them is worse than a
  sentence;
- changing the artboard clears the machine picked for the previous one, because those
  names belong to the artboard they were read from.

## A helper that cannot answer is not ready

An installed `rive-render` from an earlier build answered its version and replied "not
enough arguments" to `--describe`, while `or tools check rive` said `ready`. The panel had
already been told the tool was fine, so the failure surfaced on the first question the new
build asks — several clicks later, where it reads as a broken feature rather than a stale
install.

Nothing was wrong with the probe's POLICY; it asked the only question the catalog stated.
The catalog now states more: `--version` ends with the options the helper accepts, and
`ToolDescriptor.requires_capabilities` names what this build needs.

Verified against a real old helper rather than only a fake — a shell script printing the
bare version line:

    rive: failed 0.1.830 — Rive renderer 0.1.830 is older than this build of OR: it does
    not answer describe, artboard, state-machine. Run the setup command again to rebuild it.

    (rebuilt) rive: ready 0.1.830 — Rive renderer is installed in OR's companion folder…

**A two-step the fix itself exposed:** `or tools setup` embeds the recipe and its sources
with `include_str!`, so rebuilding the HELPER without rebuilding `or` reinstalls the OLD
sources. The first rebuild after the change still printed the bare version, which looked
like the change had not taken.

## Windows: what was and was not verified

The Windows host answers a probe and has Git for Windows. It does **not** have `bash` on
PATH — Git keeps it in its own folder — so the catalog's Windows command names the
interpreter by full path, and a lane pins that. The C++ toolchain the runtime needs was
not found on that host during this session, so **no Windows helper was built and no
Windows render was made.** That is readiness with a named gap, not a claim.

## Lanes

| Claim | Lane | Proven red by |
|---|---|---|
| The adapter is a companion shaped like the others, and runs a COMPILED helper so there is no package to install | `crates/or_core/src/external_tools.rs::the_rive_adapter_draws_with_the_official_runtime_it_builds` | giving the entry `package: Some("rive")` → `the Rive helper is a compiled program, so there is no package to install` |
| The pin lives in the recipe, and the tag reaches the compiler | same lane (`RIVE_RUNTIME_TAG=…`, `OR_RIVE_RUNTIME_TAG`) | removing the define |
| The feature macros travel with the recipe | same lane (`-DRIVE_DESKTOP_GL`) | (asserted, not sabotaged: the failure it prevents is a runtime abort this lane cannot reach) |

## What this does NOT claim

- No layer or keyframe import: what arrives is a render plus its source, the agreement
  every companion makes.
- No in-app Rive panel, no per-clip state-machine input control, no MotionScene node.
- The Windows build has not been MADE. Its toolchain is present and the runtime documents
  its prerequisites; that is readiness, not a verified build, and this page does not
  pretend otherwise.
