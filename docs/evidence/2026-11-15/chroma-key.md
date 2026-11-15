# Chroma key: the third compositing primitive

Date: 2026-11-15. Revision: `6e51f7a3` + this change set. Host: macOS M5.

## What was missing

A layer could be shaped by a mask and combined by a blend mode, but there was no
way to remove a colour from it. A green screen had to be cut out by hand with a
rectangle mask, which is not a key: it cannot follow hair, it cannot keep a hand
that crosses the screen, and it has no spill control.

## What changed

**State.** `or_core::ChromaKey { red, green, blue, similarity_basis_points,
smoothness_basis_points, spill_basis_points }`, carried as
`VisualSettings::chroma_key` and omitted from the file when absent.

**The matte is computed in chroma, not RGB.** That is the load-bearing decision:
a green screen is never evenly lit, and two pixels that differ only in brightness
belong to the same screen. Computing the distance in BT.601 CbCr makes a dim
green and a bright green produce the same matte, which an RGB distance cannot do.
`similarity` is the matte's inner edge, `smoothness` widens it into a ramp, and a
key with both at zero removes nothing and is stored as absent.

**Spill is a separate control, deliberately.** The matte answers *where* a pixel
exists; spill answers *what colour* a surviving pixel is. A pixel on someone's
shoulder may be far enough from the key to stay opaque while still carrying the
screen's green, and cutting it would eat the shoulder. Suppression desaturates
toward the pixel's own luma only when its chroma leans towards the key, so it
removes the cast without changing what the pixel is a picture of.

**Surface.** `timeline set-clip-visual --key-color #RRGGBB|none` plus
`--key-similarity`, `--key-smoothness`, `--key-spill`; the bridge carries the
colour, the three numbers and a `chroma_key_present` flag (the numeric fields have
defaults, so without the flag "no key" and "a green key" would be the same
message); the inspector shows a CHROMA KEY section with three screen swatches.

## How it was verified

**On real pixels** (`crates/or_render/tests/chroma_key.rs`, six lanes): a keyed
layer composites over an opaque blue base and the centre pixel is read back.
Proven red by adding 100 to the matte distance, which puts every pixel far from
the key:

```
the_key_colour_goes_transparent          FAILED
brightness_does_not_protect_the_key_colour FAILED
similarity_decides_how_much_keys_out      FAILED
a_distant_colour_survives                 ok
an_inert_key_changes_nothing              ok
spill_suppression_desaturates_towards_the_key ok
```

The three that still passed are the ones whose claim is "this pixel keeps its
colour", which a broken matte satisfies by keeping everything.

**Through the real export pipeline.** A 64×64 project with a dark-blue base layer
and a foreground of half flat green / half orange, the green keyed with
`#00DC00` and similarity 3 000, exported as FFV1+PCM mkv and decoded:

```
green-screen area   (20, 20, 120)   the base shows through — the screen is gone
subject area        (240, 140, 40)  untouched
```

**A defect this measurement caught in itself.** The first shader draft declared
`chroma_coverage(rgb, key_chroma, params: vec4<f32>)` while every call site passed
`settings.key_chroma.zw`, a `vec2`. `wgpu` rejected the whole module
(`Entry point fs_main at Fragment is invalid … Argument 2 value doesn't match the
type`), which surfaced as all six lanes failing rather than as a wrong picture —
the right failure mode, but it is why the lanes exist: a shader that does not
compile is only loud if something actually runs it.

## What is not done

Luma key, alpha key and a per-pixel matte export (a real alpha channel in the
delivered file) are separate rows. Keyframeable key parameters, matte blur beyond
the feather ramp, and a keyer with edge-shape control are not in this change.
