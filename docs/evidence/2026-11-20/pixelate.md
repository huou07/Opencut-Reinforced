# Pixelate: blocks, the average, and the alpha channel

Date: 2026-11-20. Revision: the commit that carries this page.

## The gap

The capability matrix's Stylize row said "posterize only", and that was true:
`EffectReference` carried 19 kinds and not one of them turned a picture into
blocks. Pixelate is the smallest honest member of that family — it needs no
neighbour-frame history, no focus model and no edge detector — so it is the one
that shows whether the effect pipeline can carry a stylize control end to end.

## The implementation

`EffectReference::Pixelate { size_milli: u32 }` in
`crates/or_core/src/timeline.rs`, beside `Clarity`. One parameter, in
milli-pixels of the composition, declared once in `parameters()`:

    EffectParameterSpec { name: "size_milli", label: "Block size", min: 1_000, max: 200_000, unit: "milli" }

The renderer (`crates/or_render/src/lib.rs`) walks the frame in blocks, sums
each block's four channels in `u32`, writes the average back:

    let flat = [
        (total[0] / count) as u8,
        (total[1] / count) as u8,
        (total[2] / count) as u8,
        (total[3] / count) as u8,
    ];

Three decisions in that short block are the whole slice:

1. **The average, not a corner sample.** A corner sample makes a block's colour
   depend on where the grid happens to land, so a subject moving one pixel
   repaints every block. The average moves by the fraction of the block that
   changed. The lane measures exactly that: shifting the fixture's gradient by
   one step moves the block's red by exactly 4 out of a 16-step block, and a
   corner-sample implementation fails the mean lane outright.
2. **Alpha is averaged with the colour.** A matte pass whose matte keeps sharp
   block edges has not been pixelated on the one channel a compositor reads.
   Forcing alpha to 255 fails `an absent block stays absent`.
3. **A sub-pixel block is not a state a project can hold.** The first version of
   the lane asked the renderer for `size_milli: 500` and got
   `InvalidVideoSettings`: `process_visual_rgba` validates against the effect's
   own schema, whose minimum is 1 000. The lane was testing a state no project
   can express, so it now asserts both halves — the smallest LEGAL block is the
   identity, and the illegal one is refused before rendering.

The wire shape puts the size in the RADIUS slot (`from_wire_values` reads
`radius_milli` for a one-number effect), which is why both bridge mappers and
the round-trip lane had to be extended rather than only the enum.

## Surfaces

| Layer | Reached |
|---|---|
| Domain | `EffectReference::Pixelate`, `parameters()`, `parameter_values()`, `applies_anything()`, `wire_name()` (`"pixelate"`), `from_wire_values` |
| Renderer | `crates/or_render/src/lib.rs` arm, block average including alpha |
| Catalogue | `EffectCategory::Stylize`, tags pixelate/pixel/mosaic/block/blocks/8bit/retro/censor/stylize/stylise/glitch/abstract |
| Kind code | `effect_kind_code` → 20, `LAST_EFFECT_KIND` = 20, lane table extended |
| Bridge view | `pixelate_size_milli`, `update_pixelate`; gather, view and translate arms |
| Effect library | both `entry_view`/`effect_values` mappers |
| CLI | `or timeline set-clip-visual --pixelate MILLI_PX` (value-flag array, usage line, `upsert_effect` neutral arm at ≤ 1 000) |
| Inspector | field `pixelate_size`, range 1–200 px, in `_visualFieldKeys`, marks `ProjectTimelineEffectKind.pixelate` modified while typing |

Measured on a real project (`/tmp/px/p.orproj`, 640x360, one text clip):

    or timeline set-clip-visual --pixelate 24000
    → [{'kind': 'pixelate', 'value': {'size_milli': 24000}}]
    or timeline set-clip-visual --pixelate 1000
    → effects now: []

`or effects list --query pixelate --json` reports the parameter with its real
bounds, and `or timeline set-clip-visual --help` advertises the flag.

## The lanes

`crates/or_render/tests/pixelate.rs` (four lanes) plus three extended
invariants that already existed and would have caught an enum-only addition:
the schema-coverage count (19 → 20), the wire round-trip sample list, and
`every_kind_the_writer_knows_is_appended_by_the_loop` (the kind table, which
failed immediately with `the table has [1..19] but LAST_EFFECT_KIND is 20` until
Pixelate was added to it — the guard working as designed).

The widget lane `a pixelate block reaches the clip through the inspector` types
24 into the field and asserts `pixelateSizeMilli == 24000` AND that
`modifiedEffects` contains the kind. The second assertion is the one that
matters: a size alone changes nothing unless the effect is marked as set, which
is the same rule every other effect follows.

## What this is not

- Not a screen-space pixelate. The block grid is in composition pixels, so a
  scaled or rotated layer pixelates with the picture rather than with the
  screen.
- No glitch, edge detect, sketch or VHS: those need either a second buffer's
  worth of state or an edge model, and none of them is here.
- No size animation beyond the keyframe machinery every numeric effect already
  shares, and no per-block dithering.
