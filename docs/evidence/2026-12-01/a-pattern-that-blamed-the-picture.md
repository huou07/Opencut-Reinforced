# A pattern that blamed the picture

**Date:** 2026-12-01
**Defect:** a sequence whose PATTERN was wrong was refused as a corrupt PNG.

## What happened

`motion asset import --frames 3 --pattern 'static.png'` asks for a sequence whose pattern has
no conversion, so every frame would have the same name. That is refused — correctly — but it
was refused with

    MOTION_LIBRARY_INVALID_IMAGE:
    the image is not a PNG this version imports:
    MOTION_INVALID_SEQUENCE_PATTERN: a sequence pattern needs exactly one %0Nd conversion

Two things are wrong with that sentence, and the second is the one that wastes a person's
time. The code says the IMAGE is bad, and the prose says the image is not a PNG — so a reader
goes to look at a picture that is perfectly fine, and the actual instruction is buried in
prose that looks like machine output appended by accident.

## Why it was one code

`import_sequence` builds a scene, validates it, and turns the FIRST diagnostic into an error.
Every diagnostic from that validation was mapped to `InvalidImage`, because the nearest thing
the function already did was read pictures. The pattern check, the frame-rate check and the
frame-count check all arrive through that one door.

## The fix

`MotionLibraryError::InvalidSequence` — code `MOTION_LIBRARY_INVALID_SEQUENCE`, sentence "the
sequence does not describe itself: …". The two send a reader to different places: a bad PNG is
about a FILE they chose, and this is about a sequence they DESCRIBED.

Measured after: `MOTION_LIBRARY_INVALID_SEQUENCE: the sequence does not describe itself:
MOTION_INVALID_SEQUENCE_PATTERN: a sequence pattern needs exactly one %0Nd conversion, such as
frame-%04d.png`.

## The lane

`a_sequence_that_does_not_describe_itself_is_refused_by_its_own_code` asserts the CODE, that the
sentence names the pattern, and — the assertion that carries the point — that the sentence does
NOT contain "not a PNG". **Proven red** by mapping it back to `InvalidImage`:

    left: "MOTION_LIBRARY_INVALID_IMAGE"
   right: "MOTION_LIBRARY_INVALID_SEQUENCE"

## What this does NOT claim

- Nothing is validated differently. This is the same refusal as before, reported where it
  belongs; a pattern without a conversion was refused yesterday and is refused today.
- Only the SEQUENCE door was reclassified. A bad PNG from the still import still says
  `MOTION_LIBRARY_INVALID_IMAGE`, which is true of it.
