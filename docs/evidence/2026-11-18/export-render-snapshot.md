# An export now leaves its own receipt

Date: 2026-11-18. Host: macOS (Apple M5). Revision: the export-snapshot slice.

## The gap

`render_snapshot.rs` already digested the settings a render RESOLVES, and
`or project audit --file P [--baseline S.json]` could compare two of them. But nothing
wrote a snapshot beside a delivered file, so the capability matrix row said:

> The export path does not yet write its snapshot beside the output.

A person who exported a movie on Monday and re-exported it on Friday had no way to ask
"what changed", because Monday's answer was never recorded anywhere a program could
read.

## What was added

`export_program` takes `snapshot: Option<or_core::RenderSnapshot>` and, after the bytes
are published, writes `<output>.snapshot.json` beside them. For a PNG sequence, whose
output is a FOLDER, the sidecar is `<folder>.snapshot.json` — beside the folder, not
inside it, because a person cleaning a frame directory must not delete the record of how
those frames were made.

The snapshot is built at the START of the export from the session's own document, and
passed in as a PARAMETER rather than re-read afterwards: a project read after the encode
could already have moved on, and the receipt has to describe the revision the bytes came
from.

### A sidecar failure does not fail the export

The write happens AFTER `job.mark_committed()`. The bytes are published and correct at
that point, and turning a delivered file into a failure because a small JSON could not be
written would be a worse outcome than saying nothing. What it must not do is CLAIM to
have written one, which is why `RECORDED_SNAPSHOTS` is incremented only on success and
nobody reads it as an assertion.

The write is atomic (`atomic_replace_bytes`, newly `pub`), because this file is what a
later audit compares against: a half-written sidecar would parse as broken and read as
"the settings changed" when nothing had.

## The lane that matters, and the one that did not

The first version of the lane called `snapshot_sidecar_path` and `publish_render_snapshot`
directly. That proves the HELPERS work and says nothing about whether an export ever calls
them — the exact class of vacuous test this mission keeps paying for. Deleting the call
site would have left it green.

So the assertion moved into `a_render_ahead_export_writes_a_probeable_file`, which runs a
real 90-frame encode and then reads the sidecar off disk:

```
a finished export must leave its snapshot beside the output: No such file or directory
(os error 2) (/var/folders/.../or-export-pipeline-11831/pipeline.mkv.snapshot.json)
```

That failure is the proven-red run, with the call site replaced by
`if let Some(snapshot) = snapshot.as_ref() { let _ = snapshot; }`. The helper lane remains
as a cheaper unit test of the path arithmetic (a mutant that put the sidecar INSIDE the
output folder was killed: `left: Some(".../episode.mp4") right: Some("...")`).

### The measured run

`cargo test -p or_app_bridge --lib a_render_ahead_export_writes_a_probeable_file --
--ignored` on this host:

```
OR_EXPORT_PIPELINE path=/var/folders/.../pipeline.mkv bytes=947529 frames=90
size=1920x1080 rate=30/1 seconds=6.548 fps=13.7
```

and `pipeline.mkv.snapshot.json` beside it, parsing as a `RenderSnapshot` naming the
project the frames were rendered from.

## What this is not

- **No CLI verb writes it.** `or export start` goes through the bridge, so it inherits the
  sidecar; but there is no verb to READ or COMPARE a delivered sidecar against a project.
  `or project audit --baseline` takes a snapshot file, so the two connect by hand.
- **No GUI surface.** Nothing in the export dialog says a receipt will be written, and
  nothing shows one afterwards.
- **Not a guarantee about CONTENT.** The snapshot digests the settings a render resolves;
  it does not hash the output bytes, so a re-export with identical settings that produced
  a different file (a decoder change, a hardware encoder difference) is not detected.
- **No cleanup.** Re-exporting overwrites the sidecar and nothing removes one for a
  deleted output.
