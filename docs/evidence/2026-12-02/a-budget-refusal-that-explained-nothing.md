# A budget refusal that explained nothing

**Date:** 2026-12-02
**Defect:** `runtime byte budget exceeded (limit 268435456, request 56428200)` — a request that FITS
the stated limit, refused, with no number saying why.

## How it surfaced

I was mapping where `--short-side` stops working. `4600` failed; the message was:

    EXPORT_MEDIA_DECODE_FAILED: runtime media budget exceeded:
    runtime byte budget exceeded (limit 268435456, request 56428200)

Two things are wrong with that line, and only one of them is the code.

**The arithmetic is inexplicable as printed.** 56 428 200 is well under 268 435 456. The number that
explains the refusal is what OTHER work already holds — and it was not in the sentence, so a person
reading it can only conclude the budget is broken.

**The code is a lie.** `EXPORT_MEDIA_DECODE_FAILED` says a decode failed. This is a memory-budget
refusal in `ResourceBudget::try_acquire`, reached through `DecodeError::Budget`; the export path maps
every non-cancelled `DecodeError` to that one code, so a budget refusal and a corrupt frame arrive
through the same door.

## Fixed: the sentence

    runtime byte budget exceeded (limit {limit}, in use {in_use}, request {requested_bytes},
    short by {(in_use + requested_bytes) - limit})

`BudgetAcquireError::ByteLimit` gained `in_use`, filled from `state.bytes` at the refusal site. The
lane asserts the case that matters: a request of 300 against a limit of 1 000 is refused because 800
is already held, and the message says `in use 800` and `short by 100`. **Proven red** by restoring the
old sentence: `runtime byte budget exceeded (limit 1000, request 300)` — the same
fits-but-refused shape, at test scale.

Two existing lanes matched `ByteLimit { limit, requested_bytes }` exhaustively, so the new field made
them fail to COMPILE. That is the right outcome: the shape of a refusal is part of what they prove,
and their expected `in_use: 0` is now stated rather than assumed.

## Verified on the real path

The refusal itself no longer reproduces on demand, and that is worth recording honestly: after
restarting the session — a fresh server holding no frames — **the same `--short-side 4600` export
SUCCEEDED and wrote 2 791 423 bytes.** The budget refusal needs accumulated in-use bytes, so a clean
session has none. The sentence is therefore proven by the unit lane at test scale, not by a live
reproduction of the 56 MB case.

## NOT fixed, and named as the remainder

- **The misclassified code.** A budget refusal still reaches a person as `EXPORT_MEDIA_DECODE_FAILED`.
  Fixing it properly means giving `DecodeError` an export-facing code per variant (or at least
  `Budget` → its own), which touches every `matches!` on that enum plus the Dart table — a slice of
  its own, not a line.
- **Whether the refusal is even correct.** 56 MB for a 4600-pixel short side at 1080p is plausible
  (the target is roughly 8 280 × 4 660), but the budget is a FIXED 256 MiB for the whole process, so
  the export size at which a delivery becomes impossible depends on what else is open. Nothing in the
  product tells a person the largest delivery size their machine will take, and I have not measured
  where that line is.
- **The upper bound on `short_side`.** There is none: `even_dimension` clamps to the canvas floor
  (`SequenceCanvas::MIN_SIDE`) and never to a ceiling. `SequenceCanvas::MAX_SIDE` is 7 680, and a
  7 680 short side — 8K UHD — fails on both VP9 and H.264 on this host while 4 320 succeeds.  The
  product validates the SIZE a person asks for only through whatever the encoder happens to open at.
