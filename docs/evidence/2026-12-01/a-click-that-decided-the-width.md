# A click that decided the width

**Date:** 2026-12-01
**Defect:** clicking a two-digit frame in a mixed-width folder derived a pattern naming a file
that is not there.

## What happened

The panel derives a sequence's pattern and count from ONE file the person picks. Two of those
numbers come from the CLICKED name and two are computed over the whole folder:

- `width` — the number of digits in the clicked file's number (`f10.png` → 2)
- `first`, `count` — computed over every matching file in the folder

A folder holding `f0, f1, f2, f10, f11` is mixed-width, so the two disagree. Measured:

    clicked f2   -> pattern=f%01d.png count=3 first=0
    clicked f10  -> pattern=f%02d.png count=3 first=0   <-- asks for f00.png

The second line is the defect. `first` is 0 and the pattern is `%02d`, so the import reads
`f00.png` — a file that does not exist, in a folder the person can see and just clicked in.

## The fix

The width comes from the frame at the FIRST index of the contiguous run, not from the clicked
file. With a zero-padded folder every frame at that width agrees, so the common case is
unchanged; the mixed case now derives the width that actually names the run's first file. The
listing keeps each index's own digit string (`Map<int, String>` instead of a bare `Set<int>`),
so the width is read rather than re-derived.

## The lane

`motion_library_test.dart` gains a mixed-width folder and asserts the pattern, count, first AND
orphan count for a click on `f10.png`. **Proven red** by making the width come from the clicked
name:

    Expected: 'f%01d.png'
      Actual: 'f%02d.png'

## What this does NOT claim

- The folder is still, by the reader's own rule, THREE frames with two orphans — a mixed-width
  folder has a gap as far as `frame-%0Nd` is concerned. The panel already refuses that by name
  ("not next to them"), and this fix does not change the refusal; it makes the pattern the
  refusal is ABOUT correct.
- The CLI's `--pattern` is the caller's own statement and is validated exactly as before; this
  was only ever the panel's derivation.
