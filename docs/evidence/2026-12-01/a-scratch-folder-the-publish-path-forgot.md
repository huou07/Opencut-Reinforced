# A scratch folder the publish path forgot

**Date:** 2026-12-01
**Defect:** `motion publish --source` left `or-motion-publish-<uuid>` behind on EVERY call.

## What happened

`motion publish` takes either a scene file (`--scene`) or CODE (`--source`). A code scene has no
file of its own, so it is written into a scratch folder first and handed to the materialiser as
a path. That folder was created with

    std::env::temp_dir().join(format!("or-motion-publish-{}", new_motion_asset_id()))

and the string `or-motion-publish` appeared **exactly once in the whole file** — created, never
mentioned again, on any path. Each call mints a fresh id, so nothing ever collided and nothing
ever went away.

Measured, before: one `publish --source` left
`/tmp/or-motion-publish-752a0da6-241d-43a7-a636-bddd94818bd2` behind, on the SUCCESS path.
`publish --scene` was clean, because it uses the caller's own file — which is why the defect
was invisible in the two existing `publish` lanes: both pass `--scene`.

## The fix, and the mistake in it

`or_scratch::Scratch` owns the folder. My first attempt put the guard INSIDE the match arm that
builds the path, so it dropped at the end of that arm and deleted the scene BEFORE the
materialiser opened it:

    MOTION_SCENE_UNREADABLE: The scene could not be read: No such file or directory

Held at FUNCTION scope (`original_path.is_none().then(|| Scratch::new(...))`) it lives until the
command that reads the scene has returned, and `Drop` runs on every path — the failing ones
included.

Measured, after: `publish --source` writes a 2 320 576-byte delivery, and leaves **0** scratch
folders.

## The fixture that hid it, and the lane that now does not

`FixtureMaterializer` in `crates/or_cli/tests/semantic_cli.rs` ignored the request's path
entirely: it wrote a canned MP4 to `destination` and never opened `source_path` or `scene_path`.
A stand-in that does not read its input cannot notice that its input was deleted.

It now reads the file the request names, which makes the class of defect visible: with the
guard back inside the match arm, the lane fails on exactly that read —
`read the file the request names: Os { code: 2, kind: NotFound }`.

That failure surfaces as the REQUEST being refused rather than as a clean assertion, because
the materialiser runs on the host thread and its panic crosses that boundary. The honest
statement is therefore the weaker one: **the lane catches the early drop, and it catches it
through the fixture's own assertion rather than as a sentence of its own.**

`motion_publish_from_source_reads_what_it_wrote_and_takes_it_away` also asserts the positive
half — the delivery exists and its byte count is non-zero — so a lane that only counted scratch
folders could not pass with the publish itself broken.

## What this does NOT claim

- The OTHER staging sites were not re-audited for this shape. `asset publish` and the bridge's
  `materialize_*_told` take paths from their callers and were not measured.
