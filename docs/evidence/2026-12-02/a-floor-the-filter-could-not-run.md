# A floor the filter could not run

**Date:** 2026-12-02
**Defects, two in one function:**
1. the noise-floor range the product VALIDATED (-120..=-1) was wider than the range the filter it
   calls accepts (-80..=-20), so a measured floor outside the filter's range was valid input and a
   failed run;
2. the failure paths deleted the DESTINATION, so a failed clean-up destroyed a previous result.

Both were found by chasing a third thing, and neither was what I was looking for.

## How it surfaced

I was fixing a guard that compared path SPELLINGS instead of files, and had written in the commit
message that "an unrelated destination can STILL be truncated by a failed cleanup". I went to confirm
that sentence.

Confirming it produced a surprise: a clean-up of an ordinary 440 Hz test tone failed with
`CLEANUP_GENERATION_FAILED`. Turning on the child's stderr (temporarily, with an env hook since
removed) gave the real reason:

    [Parsed_afftdn_0] Value -19.000000 for parameter 'nf' out of range [-80 - -20]
    Error opening output file /tmp/tv/.or-cleanup-3889615-out.wav
    Error opening output files: Numerical result out of range

**The floor the product measured was `-19`, and `afftdn` accepts `-80..-20`.** The validator admitted
`-120..=-1`.

I then checked the range against the SHIPPED binary rather than the documentation: `-80` and `-20` run,
`-19`/`-10`/`-1` are refused, and `-81`/`-90`/`-100`/`-120` are refused too. So both ends of the
product's range were wrong, in opposite directions.

**What a person hits:** a very quiet but not silent source. A 440 Hz tone at −72 dB measured a floor
below −80 and the clean-up failed. That is ordinary material — a quiet room tone, a take recorded hot
and turned down — not a corrupt file. Digital silence has its own refusal (`CLEANUP_SILENT_SOURCE`),
which is what hid this: the case everyone tests is silent, and it is refused for a different reason.

## Fixed, both

    const MIN_NOISE_FLOOR_DB: i32 = FILTER_MIN_NOISE_FLOOR_DB;   // -80
    const MAX_NOISE_FLOOR_DB: i32 = FILTER_MAX_NOISE_FLOOR_DB;   // -20

The accepted range is now the INTERSECTION of what this build can run. A caller asking for a floor the
filter cannot do gets `InvalidArguments`, not a failed render.

And the filter now writes to a STAGING file beside the destination, published by rename only on
success:

    let staging = request.destination.with_file_name(format!(
        ".or-cleanup-{}-{}", std::process::id(), <destination file name>
    ));

Every failure path removes the STAGING file and nothing else. **The staging name must keep its
extension**: the first version ended it in `.part` and every run failed, because ffmpeg infers its
container from the file name.

Measured after: the quiet source that failed now writes **176 478 bytes**; `--noise-floor-db -10` is
`INVALID_ARGUMENTS`; and a destination holding a previous result survives a failed run byte for byte.

## Lanes, and the one that had to become a source check

- `the_accepted_floor_range_is_the_one_the_filter_accepts` — pins both constants to the filter's, and
  requires a floor OUTSIDE the range at EITHER END to be a bad argument. **Proven red** by restoring
  `-120`/`-1`: `left: -120 / right: -80`.
- `a_cleanup_never_removes_the_destination_it_was_given` — reads this crate's own source and requires
  that `clean_audio` never calls `remove_file` on its destination, does call it on its staging file,
  and that the staging name adds no suffix.

**The second lane was a fixture first, and the fixture lied.** I built a destination holding an older
result, ran a clean-up whose source was not audio, and asserted the older result survived — then
deleted the staging change and the lane stayed GREEN. The reason is worth keeping: **ffmpeg opens its
output LAST**, so a bad input never reaches the truncation. A fixture cannot reach the destructive path
deterministically with the tools this host has, so the property moved to the source, which is what the
render-pool lane does for the same reason.

## What this does NOT claim

- That `-80..-20` is what `afftdn` accepts in every FFmpeg build. It is what the binary this project
  SHIPS accepts, checked by running it; a system ffmpeg could differ, and this code would be wrong for
  it.
- That a failure can no longer damage anything. The staging file is removed on every path this
  function knows about, but a kill -9 during a run leaves it behind — a `.or-cleanup-*` file in the
  destination's folder, not a lost result.
- That the range is the only mismatch between this module and the filter. I checked `nf`; I did not
  check `nr` against the binary the same way.
