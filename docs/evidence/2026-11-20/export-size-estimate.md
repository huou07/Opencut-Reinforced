# The export dialog now bounds how large the file will be

Date: 2026-11-20. Revision: the commit that carries this page.

## The gap

Part H of the mission lists "file size estimate if there is one" as a
requirement of the export dialog. The dialog had none: a person chose a format,
a quality and a resolution, and the first time they learned the answer was when
the encoder had already spent eight minutes producing it. Every other export
product in this class says "about 400 MB" before the button, and the reason is
plain — the number decides whether somebody exports at 1080p or 4K, and whether
they wait for the lossless archive now or tonight.

## The measurements that changed the wording

The first version of this slice said "about N MB", because that is what every
export dialog says. Then the estimate was checked against real exports of the
same project — `/Users/meomeo/Movies/17.orproj`, 1920x1080, 30 fps, 32 video
clips, 67 audio clips — through `export_project_benchmark` at 120 frames:

| profile | bytes, 120 frames | bytes/frame | what the first model predicted |
|---|---|---|---|
| MP4 Quality | 912 334 | 7 603 | 40 000 (a 9.33 Mbps target) |
| MP4 Speed | 833 119 | 6 943 | 27 000 (a 6.22 Mbps target) |
| WebM Quality | 364 024 | 3 034 | — |
| FFV1/PCM | 8 058 353 | 67 153 | 8 294 400 (raw RGBA) |
| PNG sequence | 23 860 620 | 198 838 | 6 220 800 (raw RGB) |
| WAV stem | 115 200 078 (18 000 frames) | — | exact, matched |

Two separate failures in one table:

1. **A rate-controlled encoder was told 9.33 Mbps and delivered 1.82.** The
   bitrate is a ceiling the encoder converges DOWN from on a simple picture. The
   600 s MP4 of this project measured 170 607 474 bytes in an earlier slice —
   about 194 MB — where the target allows about 680 MB. A dialog that printed
   "about 680 MB" for a 194 MB file would have been wrong by a factor of three
   and a half, in the direction that makes a person distrust every number the
   product shows.
2. **The two frame-writing profiles were both modelled wrongly, in opposite
   directions.** Raw RGBA (8 294 400 bytes/frame at 1080p) overshot the measured
   FFV1 size by 123x, and my first "measured" constant of `w*h*3` for PNG
   undershot the measured sequence by a factor of 3.2.

So the function is now `export_size_bound`, not `estimate_export_bytes`, and the
row reads **"At most about N MB at this shape, quality and length."** A bound is
a claim the measurements support: the encoder cannot exceed its target bitrate
for long, and the two frame-writing profiles use constants set above what this
tree's own exports produced.

## The arithmetic, and why it is not in the UI

The obvious implementation is a table in the dialog: 1080p is about this many
bits, 4K about that many. That table is a SECOND answer to a question the
encoder already answers, and it drifts the first time the encoder changes. In
this tree the bitrate rule was a private `fn video_bitrate` inside
`crates/or_media/src/encoder.rs`, invisible to anyone else, and the audio
bitrates were two literals inline in the same file.

So the rule moved: `or_core::video_bitrate` and `or_core::audio_bitrate` now
live in `crates/or_core/src/hardware.rs`, the encoder calls them instead of
keeping its own copy, and `or_core::export_size_bound` multiplies them by the
duration. There is one place in the tree that decides how many bits a 1080p
Quality export targets, and both the thing that spends them and the thing that
bounds them read it. `or_core` is also where `ExportQuality` already lived, so
no new dependency edge appeared.

## Each profile answers in the way it can

| Profile | What the bound multiplies | Why |
|---|---|---|
| MP4 (H.264/AAC) | (video bitrate + audio bitrate) x seconds / 8 | rate-controlled; the encoder targets `b=` |
| WebM (VP9/Opus) | the same, with libvpx's CRF mode | still a target the encoder converges on |
| Matroska (FFV1/PCM) | 0.04 bytes per pixel per frame + PCM | lossless: no rate control, so size follows detail; the figure sits a quarter above the 0.032 measured here |
| WAV stem | PCM rate x seconds / 8 | no picture is rendered, so the canvas must not change the answer |
| PNG sequence | 0.1 bytes per pixel per frame | one file per frame; measured 0.096 on this project |

## The lanes, and the two that could not fail

`crates/or_core/src/hardware.rs::estimate_tests` (five lanes) carries the
measurements as constants and asserts the bound against them rather than against
other estimates:

    const MEASURED_FFV1_120: u64 = 8_058_353;
    const MEASURED_PNG_120: u64 = 23_860_620;
    const MEASURED_MP4_120: u64 = 912_334;

The first lane written for this slice asserted `ffv1 > mp4 * 10` — true, and
also true after changing the lossless per-frame factor from four bytes to one,
because 3.7 GB still beats 118 MB tenfold. It survived the mutant. The lanes now
assert that each bound sits ABOVE its own measurement and below twenty times it:

    an FFV1 bound must not undersell the tree's own export:
    1763280 against 8058353
    a PNG bound must not undersell the tree's own export:
    2488320 against 23860620

The second mutant is in the dialog, and it needed two attempts. Comparing the
two sentences for INEQUALITY passed with the dialog bounding the default profile
instead of the chosen one, because the "Keep every pixel" intent also changes
the resolution. The lane now parses the printed size back into bytes:

    Expected: a value greater than BigInt:<1180172290>
      Actual: BigInt:<714289971>

## The short-side defect the numbers exposed

Printing real bytes surfaced a shape bug in the dialog's own arithmetic: it
treated `shortSide` as a WIDTH. On a 1920x1080 canvas the default 1080 named the
shorter edge and is therefore the canvas itself, but the dialog computed
1080x608 — a landscape export silently letterboxed, reported as a smaller file
rather than as the wrong shape. `shortSide` now maps to the shorter edge in both
orientations, as the exporter reads it.

## The widget test caught a design error

The first implementation called `rust.exportSizeBound` straight from the dialog.
The lane failed with

    Bad state: flutter_rust_bridge has not been initialized. Did you forget to
    call `await RustLib.init();`?

which is the same failure a real build without the bridge would hit: the dialog
would throw while being built. The bound is now a `ProjectGateway` method, like
every other engine question, and the fake mirrors the core rule so a widget lane
measures the dialog rather than the bridge.

The row itself is a `FutureBuilder` that recomputes from the CURRENT choices.
Storing the number in the dialog's state would leave a figure about a file
nobody is going to write one tap after the format changed.

## Surfaces

Bridge: `#[frb(sync)] pub fn export_size_bound(profile, width, height, quality,
frames, frame_rate_numerator, frame_rate_denominator) -> Option<u64>` in
`crates/or_app_bridge/src/api/performance.rs`, exported to Dart as
`exportSizeBound`.

Dart: `ProjectGateway.exportSizeBound` (abstract, `RustProjectGateway`, the
widget-test fake, the integration wrapper), `AppShell._frameCount`,
`AppShell.formatByteSize`, and the row keyed `export-size-estimate`.

No CLI verb: `or export start` reports the size it produced, which is a
measurement rather than a bound.

## What this is not

- Not a predicted size. A rate-controlled encode converges on its target from
  above or below; a lossless one follows detail. The constants are set above
  what this tree produced on ONE project, and a project of dense photographic
  footage would sit closer to them than this one does.
- No bound for a project whose sequence settings or preview will not load. The
  dialog still exports; the row is simply absent.
- No bitrate override in the dialog, no "fit under 25 MB", and no estimate for
  a lossless encode at a resolution other than the one measured.
