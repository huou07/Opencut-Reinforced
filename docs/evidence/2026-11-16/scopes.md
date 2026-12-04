# Three scopes, measured from the frame the viewer shows

Last reviewed: 2026-11-16

A histogram, a waveform and a vectorscope answer three different questions:
how the levels are distributed, **where** on the picture each level sits, and
which hues are present with how much saturation. A grading panel that shows only
one of them is guessing at the other two, so all three now read the same frame in
one pass.

## Where the measurement happens, and why there

The scopes are computed at the moment a frame is **published to the viewer**, not
when a panel asks for them. Two reasons, both structural:

1. The publish **moves** the pixel buffer into the viewer's mailbox, so afterwards
   there is no frame left to measure. A panel-triggered measurement would need a
   second copy of every frame kept alive for a scope that may never be opened.
2. A scope is a reading of a **specific frame**. Computed later, it would describe
   whatever frame existed at that moment, and a person comparing it to the picture
   beside it would be comparing two different moments.

This is the same rule the mixer parity work produced: two things that must agree
are computed from one value, not from two paths to it.

The conversion from the renderer's `Scopes` to the view type is `pub(crate)`. A
public one became a bridge function, and the code generator then bound `Scopes` as
an opaque handle with no constructor — a compile error three hundred lines into
generated code.

## The arithmetic that had to be pinned

**Rec.601's weights must sum to the range's ceiling.** The first draft used
`299/587/114` scaled by 1024 — plausible numbers, and wrong: they sum to 1000, so
white read **249** and every clipped highlight looked unclipped. The weights are
now `306/601/117`, which sum to exactly 1024; white reads 255, and the clipping
count can reach the top of the scale. Caught by a test that asserts the five
extremes rather than by looking at a picture.

**A tied histogram names the brighter level.** A picture that is half black and
half white has two equally populated bins. `max_by_key` returns the last maximum,
which is the bright one — deliberately, and now pinned, because reporting the
black bin would put the panel's marker at the left while the eye sees the
brightest thing on screen.

**Transparent pixels are not counted.** A masked layer's invisible pixels
contribute nothing to the picture; counting their colour would make the scope
disagree with the frame beside it. The count is of *visible* pixels, which is also
why `pixels == 0` is a distinct state the panel shows as "No frame yet" rather
than as three flat lines — a flat line at value zero would read as a measurement
of a black frame, which is a different fact.

**The waveform averages columns but not levels.** 256 columns is one per column of
an SD frame and eight of a 1080p one; more would draw detail a 300 px panel cannot
show, fewer would hide a vertical clipping line, which is exactly what a waveform
is for.

## Proven able to fail

- `scripts/ui_scenarios/scopes-panel.json` opens the Scopes tool on a real clip and
  asserts all three scopes plus the clipping line. It **fails at step 15**
  (`no widget matched {key: scopes-histogram}`) when the bridge stops storing the
  measurement.
- `crates/or_render/src/scopes.rs` (eight tests) pins: a flat frame lands in one
  level and one vectorscope cell; a transparent pixel is not counted; a partly
  transparent frame counts only what is visible; white and black are the clipping
  counts; **mirroring a picture leaves the histogram identical and moves the
  waveform**; a saturated colour sits away from the vectorscope centre; a
  wrong-length frame is refused; and rec.601's five extremes.
- `apps/or_app/test/scopes_panel_test.dart` (five tests) pins that an absent or
  empty reading says so instead of drawing flat lines, that all three scopes draw
  when there is a frame, that clipping is a percentage, and that a single clipped
  pixel in ten thousand does not turn the warning colour on.

## Limits

- The scopes read the **preview** frame, which is capped at 1920×1080. An export
  at a larger size measures the same grade at a finer sampling; the panel is a
  reading of the picture, not a measurement instrument.
- There is no per-parade split (separate R/G/B waveforms) and no RGB parade or
  false colour. The three scopes answer the three questions the panel needs; a
  parade is the next control, not a correction.
- The journey ran on **macOS, Debian and Windows**. On Windows the Task Scheduler
  had been refusing to start any task for a day (`Queued`, `Last result: 0`, no
  log); the host recovered, and `scopes-panel.json` then reported
  `RESULT: OR_UI=PASS` with all twenty steps, so the panel is verified in a real
  desktop session there rather than inferred.
