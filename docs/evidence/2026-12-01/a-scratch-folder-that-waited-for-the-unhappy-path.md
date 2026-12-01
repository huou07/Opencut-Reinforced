# A scratch folder that waited for the unhappy path

**Date:** 2026-12-01
**Defect:** `motion asset insert` leaked its staging folder on every EARLY RETURN.

## What I first claimed, wrongly

I read `run_motion_asset_insert` and reported that it created
`/tmp/or-motion-asset-insert-<uuid>` and never deleted it. Then I wrote a sabotage that
replaced the guard with the plain path and the lane **stayed green**, which means the lane was
not testing my claim.

It was not testing it because the claim was wrong. There WAS a cleanup — an explicit
`let _ = std::fs::remove_dir_all(&scratch);` on the happy path, at the end of the function.

## The real defect

That line is reached only when the command SUCCEEDS. Between creating the folder and reaching
it there are **nine early returns**: a relative `--output`, a bad `--track`, a frame the
library cannot read, a refused materialisation, and so on. Each one left the folder behind,
and because the folder name carries a fresh UUID every call, they never collided — the pile
only grew.

Measured, before the fix:

    or motion asset insert ... --output relative.mkv
    -> INVALID_ARGUMENTS: --output must be an absolute destination path
    ls -d /tmp/or-scratch-motion-asset-insert-*  ->  1  (ba12db65-d4d4-4852-bc66-41e67457e9c8)

## The fix

`or_scratch::Scratch` — the guard this project already built for exactly this shape — owns
the path, and `Drop` runs on every return. `drop(scratch)` replaces the explicit removal, and
the path is taken from the guard so no separate `PathBuf` can outlive it.

Measured after the fix: the refusing command leaves **0**, and a successful insert leaves **0**.

## The lane, and why its first version was worthless

The assertion was added to `motion_publish_saves_an_asset_materialises_imports_and_inserts_in_one_call`,
which already has the session, project and library `insert` needs. But it only checked the
SUCCESS path — which the original code handled — so the sabotage stayed green. That green was
the signal: **a sabotage that does not fail is a statement about the lane, not about the
product.**

The lane now asserts BOTH: nothing after a successful insert, and nothing after a REFUSED one
(a relative `--output`, the cheapest early return to reach). Restoring the original shape —
plain path, explicit removal on success only — fails with:

    assertion `left == right` failed: a REFUSED insert left nothing behind either

while the success assertion passes, which is exactly the defect.

## What this does NOT claim

- The other staging sites were not re-audited here. `asset publish` and `motion publish` stage
  through the same `materialize_and_insert_motion` door and were not measured for this.
