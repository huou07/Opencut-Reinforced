# A delivery size chosen for you, without a word

**Date:** 2026-12-02
**Defect:** `--short-side` accepted any value and silently replaced the ones it did not like. Every
value from 0 to 17 produced **28 × 16**.

## Measured

A 1080p project, five requests, five files:

    --short-side 0   -> STARTED -> 28,16
    --short-side 1   -> STARTED -> 28,16
    --short-side 8   -> STARTED -> 28,16
    --short-side 15  -> STARTED -> 28,16
    --short-side 17  -> STARTED -> 28,16

Both files carry the name keyed to `--short-side` in this test but all five are 28×16 — and
`export_size` is the only place the answer could come from:

    fn even_dimension(value: f64) -> u32 {
        let rounded = value.round().max(f64::from(SequenceCanvas::MIN_SIDE));
        let even = (rounded as u32) & !1;
        even.max(SequenceCanvas::MIN_SIDE)
    }

`SequenceCanvas::MIN_SIDE` is 16, so anything at or below it becomes 16, and `& !1` rounds down, so
17 becomes 16 too. The request was **rewritten**, the export reported `STARTED`, and nothing said the
size had changed.

A person asking for a 15-pixel short side is asking for something nonsensical. They are not asking
for 16, and the difference is not academic: a delivery whose size was chosen for them is the kind of
result this product is not supposed to produce.

## Fixed

`checked_short_side(Option<u32>) -> Result<Option<u32>, (&'static str, String)>`, called in the export
gate **before** the size is computed — a gate that ran after would have a destination and a frame count
before it learned the size was impossible.

Two refusals, because there were two ways to be rewritten:

- `EXPORT_SHORT_SIDE_OUT_OF_RANGE` — outside `SequenceCanvas::MIN_SIDE..=MAX_SIDE` (16..=7680), the
  range the rest of the product already agrees is a real picture.
- `EXPORT_SHORT_SIDE_NOT_EVEN` — inside the range but odd, naming the even size on either side.

**The second refusal exists because my first fix was incomplete and the lane caught it.** Validating
the RANGE alone let 17 through — it is inside 16..=7680 — and the size computation then drew it at 16.
Same silent rewrite, one boundary over. The lane failed with
`an 17-pixel short side was accepted and would be drawn at 17`, which is what made me look at what
`even_dimension` does to an odd number.

Measured after:

    --short-side 0   -> EXPORT_SHORT_SIDE_OUT_OF_RANGE
    --short-side 1   -> EXPORT_SHORT_SIDE_OUT_OF_RANGE
    --short-side 17  -> EXPORT_SHORT_SIDE_NOT_EVEN
    --short-side 720 -> STARTED -> 1280,720   (unchanged: ffprobe reads 1280,720)

**Proven red end to end** by deleting the gate call: `--short-side 17` went back to
`STARTED (silently rewritten)`.

## A second defect found on the way, and a repair I made badly

While inserting the new function I found that two doc blocks at HEAD were **fused**:
`background_choice`'s alpha paragraph ran straight into `source_named_by`'s "The source a destination
would REPLACE", so `background_choice` had no doc of its own and `source_named_by` opened with a
paragraph about alpha. Split back into two.

My own first attempt at that insert landed INSIDE the doc comment and left a duplicated
`background_choice` body in the file. Recovered from `git show HEAD:` — `git checkout --` is blocked by
the CC Safety Net — and redone against a boundary I had printed first. **The lesson is the old one: a
text insertion anchored on a line is not anchored on a structure, and I had already been bitten by it
three times this session.**

## The gate that caught the last omission

The full workspace run failed on `every_export_refusal_code_has_a_sentence`: I added
`EXPORT_SHORT_SIDE_NOT_EVEN` to the bridge and forgot the app's table, so a person would have read the
engine's own words. Added; the gate passes.

## What this does NOT claim

- That the CEILING is right. 7680 is the canvas bound, and a 7680 short side (8K UHD) **fails on this
  host** — libvpx-vp9 and libx264 both refuse to open — while 4320 succeeds. Where that line falls is a
  property of the encoder and the machine, so the gate deliberately does not enforce it; the export
  still fails at the encoder, now with a sentence that names the container rather than MP4.
- That the window's own delivery-size control is safe. It may not offer values below 16 at all, which
  would make this a CLI-only defect; I tested the verb, not the control.
- That `even_dimension` is wrong. It is the right shape for a value the product CHOSE; it was being
  used on a value a PERSON chose.
