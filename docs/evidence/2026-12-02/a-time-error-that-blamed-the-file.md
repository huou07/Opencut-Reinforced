# A time error that blamed the file

**Date:** 2026-12-02
**Defect:** every `or_core::TimeError` reaching `mapped_source_time` was reported as
`INVALID_SOURCE_TIME`, whose sentence is "That part of the clip is not in the file. Trim the clip or
relink its source."

`TimeError` has exactly six variants, and every one is arithmetic:

    ZeroDenominator | ZeroRateNumerator | ZeroRateDenominator
    ArithmeticOverflow | NegativeDuration | NegativeTime

Not one of them means "that part of the clip is not in the file", and neither remedy the sentence offers
— trim the clip, relink its source — can fix any of them.

## What a person actually sees

Driven through the shipped binary, an ordinary past-the-end source range does NOT reach this code:

    $ or timeline insert-clip --source-start 9999/1 …
    TIMELINE_SOURCE_RANGE_OUTSIDE_MEDIA: a clip cannot use more of its source than the source has

That is the engine's own, correct sentence. So `INVALID_SOURCE_TIME` was left covering the arithmetic
cases — the ones it describes worst. The reachable instance is a time computation that leaves the
supported range on a long timeline at a high rate, where a person was told to relink a file that had
nothing wrong with it.

## Fixed

    let invalid = |error: or_core::TimeError| {
        PreviewError::new("INVALID_TIMELINE_NUMBER", error.to_string())
    };

`INVALID_SOURCE_TIME` stopped being produced by anything (`grep` across `crates/` after the change:
only the Dart table), so its sentence was **removed** rather than left as a table entry no code can
reach. The new entry says what went wrong and where to look:

    'One of the numbers this edit runs on cannot be computed: a rate or a span of zero, or a time
     too large to hold. Check the clip rate and the times you entered.'

## The lane, and two fixtures that were wrong before it was right

`an_arithmetic_refusal_does_not_blame_the_clip` requires the code AND that the message still names the
number that is wrong — the point is to move the blame, not to hide the detail.

Writing it cost two rounds, and both were my error rather than the product's:

1. **`RationalRate::new(0, 1)`** — I assumed a zero rate was constructible so I could pass one in. It
   returns `Err(ZeroRateNumerator)`: the type refuses the value at construction, so a zero rate can
   never reach this mapping. The failure was the lane telling me the reachable arithmetic error is not
   that one.
2. **`u32::MAX` as a rate over one second** — still representable. A single large factor does not
   overflow; the overflow needs a large OFFSET and a large rate together, which is the shape a long
   timeline at a high rate has. With both large, it fails as claimed.

**Proven red** by restoring `INVALID_SOURCE_TIME`:

    left: "INVALID_SOURCE_TIME"
    right: "INVALID_TIMELINE_NUMBER"
    …: PreviewError { code: "INVALID_SOURCE_TIME", message: "rational time result is outside the
    supported range" }

## What this does NOT claim

- That `INVALID_SOURCE_TIME` was reachable in the window before the change. I did not reproduce it
  through the UI, and the engine's own source-range refusal answers the past-the-end case correctly;
  what I established is that the code's SENTENCE describes a cause no reachable `TimeError` has.
- That `INVALID_TIMELINE_TIME` is right either. It is raised for `checked_sub`/`checked_add` failures
  around a clip's span and its sentence is "The edit lands outside the timeline" — closer, but it is
  the same arithmetic family and was not audited.
- That every code in the Dart table is reachable. This one was not, after the change. That is the
  question worth asking of the rest of the table and I have asked it of only this entry.
