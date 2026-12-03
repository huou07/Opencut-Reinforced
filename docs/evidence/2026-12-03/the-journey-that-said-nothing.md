# The journey that said nothing

**Date:** 2026-12-03

## The failure

The Linux native build runs the packaged desktop journey — a ~10-minute integration test
that launches the real bundled app three times. On the first run of this branch with the
desktop matrix enabled it failed:

```
Timed out waiting for project history after application restart.
```

That is the whole message. The home screen may have been empty; the project file may have
been missing; the row may have been off-screen; the app may have been sitting on a different
screen entirely. `_pumpUntil` has a `diagnostic` hook for exactly this and the restart wait
was the one call that did not pass it.

## Not yet claimed as a product defect

The same job passed the `create` phase of the same test minutes earlier, so the app launched,
opened a project, imported media and exported. Whether the restart wait is slow on a
two-core runner or genuinely broken is UNKNOWN, and this page does not guess.

What it records is that the wait now reports:

```
recent_rows=3 home=true project_file=true
```

— how many recent-project rows were on screen, whether the home screen was up, and whether
the project file still existed. One of those three answers names the cause; none of them
were available before.

## Why this is in the record rather than a fix

A timeout is not a defect until it has been seen twice with different evidence. Making the
failure legible is the change that makes the second observation worth having, and it is
smaller than any of the three guesses available today (raise the timeout, assume the runner,
assume the product).

## The pattern, third time this session

`packet_splice` failed three times with one sentence and the answer arrived only when the
helper started printing ffmpeg's stderr. The lesson is not "add diagnostics" — it is that
**an assertion which reports a TIMEOUT reports the absence of a fact, and the fact is
usually one cheap measurement away.**
