# A memory refusal that blamed the clip

**Date:** 2026-12-02
**Defect:** a runtime memory-budget refusal reached a person as `EXPORT_MEDIA_DECODE_FAILED`, whose
sentence is "A clip could not be decoded, so the export stopped. Relink or replace that clip."

No clip was read. The media was fine. The advice was to repair a file that had nothing wrong with it.

## The chain

1. `ResourceBudget::try_acquire` refuses (the byte budget is full) →
   `BudgetAcquireError::ByteLimit`.
2. `crates/or_media/src/decoder.rs` wraps it as `DecodeError::Budget`.
3. Both decode sites in `crates/or_app_bridge/src/preview.rs` map **every** non-cancelled
   `DecodeError` to one code:
   `.map_err(|error| PreviewError::new("EXPORT_MEDIA_DECODE_FAILED", error.to_string()))`.
4. The export banner looks that code up and tells a person to relink or replace the clip.

## Fixed

`DecodeError::is_budget()` — a `const fn` matching the `Budget` variant — and both export sites now
choose the code:

    let code = if error.is_budget() {
        "EXPORT_MEMORY_BUDGET_EXCEEDED"
    } else {
        "EXPORT_MEDIA_DECODE_FAILED"
    };

The Dart table gained:

    'EXPORT_MEMORY_BUDGET_EXCEEDED' =>
      'This delivery needs more memory than OR is allowed to hold, so the export stopped before
       reading any clip. Choose a smaller delivery size, or close another project, then export again.',

The new sentence names the SIZE and the OTHER PROJECT because those are the two things a person can
actually do; "relink or replace that clip" was neither available nor relevant.

## The lane, and why the second half matters

`a_budget_refusal_is_not_a_decode_failure` (in `crates/or_media/src/decoder.rs::budget_classification_tests`)
takes a real budget, fills it, gets a real `DecodeError::Budget`, and requires `is_budget()`. It then
requires the OPPOSITE for three other kinds — `MissingVideoStream`, `SourceMissing`, `SourceUri`.

**That second half is the lane.** A predicate that answers `true` for everything would satisfy the
first assertion, turn every corrupt frame into "choose a smaller delivery size", and be a worse defect
than the one being fixed. **Proven red** by making `is_budget` return `true` unconditionally:

    assertion failed: !DecodeError::MissingVideoStream.is_budget()

## Why this is the right size of fix, and what it is not

The honest full fix is an export-facing code per `DecodeError` variant, so a missing file, a demuxer
refusal and a memory ceiling reach a person as three different sentences. That touches every `matches!`
on the enum, the bridge's code mapping and the Dart table — a slice of its own.

What shipped is the one branch where the CURRENT advice is actively false: the clip is never opened, so
no repair to it can help. The other decode failures still share one sentence, and that sentence is at
least true for them.

## NOT CLAIMED

- That the budget refusal is CORRECT. 56 MB for a 4 600-pixel short side at 1080p is plausible
  (roughly 8 280 × 4 660), but the budget is a fixed 256 MiB for the whole process, so the delivery size
  at which an export becomes impossible moves with what else is open. Nothing in the product tells
  someone the largest delivery their machine will take, and I have not measured where that line is.
- That `short_side` is bounded. It is not: `even_dimension` clamps to `SequenceCanvas::MIN_SIDE` and
  never to a ceiling, while `SequenceCanvas::MAX_SIDE` is 7 680 — and a 7 680 short side (8K UHD) fails
  on both VP9 and H.264 on this host while 4 320 succeeds.
- That other memory refusals are classified. `ByteLimit` is reached from four `DecodeError::Budget`
  sites; I routed the shared export mapping, which covers all four, but no surface outside the export
  path was examined.
