# A clip that can grow a new kind

Date: 2026-11-29

Host: `debian` (i5-13500T, Debian 13, `cargo test --offline`).

Increment: the prerequisite for capability-matrix row 37 (nested/compound
sequences). No matrix row changes class here; what changes is that a new clip kind
can be added at all.

## The defect this closes

`crates/or_core/src/project_document.rs` held

```rust
struct TimelineClipV6 {
    …
    content: ClipContent,   // the LIVE domain type
    settings: DurableClipSettings,  // a frozen mirror
}
```

The settings beside it were already frozen for a recorded reason: a domain rename
must not move the file. The content was not, and the reason it looked safe is that
`ClipContent` carries `#[serde(deny_unknown_fields)]`, which reads as "strict".
It is strict in both directions at once: a build that does not have a variant
refuses the file as **damaged**, when the honest answer is "written by a newer
build".

That is the identical defect an effect row had before it became a keyed map, and
it would have blocked row 37 outright: a compound clip is a new `ClipContent`
variant, and shipping it would have made every older OR call every project that
contains one corrupt.

## What changed

- `DurableClipContent` is a new frozen mirror with one arm per variant, written out
  by hand, with its own copies of the two format predicates (`durable_identity_rate`,
  `durable_rate_is_identity`) rather than importing the live type's.
- `TimelineClipV6.content` is now `DurableClipContent`; the read path converts with
  `.into_domain()` and the write path with `DurableClipContent::from(clip.content())`.
- The on-disk bytes are unchanged: the mirror's serde attributes are the live type's,
  `type`-tagged with the same names, and the same fields omitted at their defaults.

## The two lanes

| Claim | Lane | Proof |
|---|---|---|
| The mirror encodes what the live type encodes | `the_durable_content_mirror_still_matches_the_live_type` | every variant with every field at a NON-default (rate 3/2, both flags true, real text), comparing `serde_json::to_value` on both sides and converting back |
| A clip kind this build lacks is a newer writer's file | `a_clip_kind_a_newer_writer_added_reads_as_a_newer_writer` | a real encoded project patched from `"type": "text"` to `"type": "compound"` reports `UnknownNamedValue` naming the kind |

**The non-default part is the load-bearing half.** The settings mirror's lane was
green for weeks while `#[serde(rename = "voice_enhance_v2")]` changed the format,
because it compared two values that were both `None` in every optional field. This
lane sets a non-identity playback rate and both booleans for the media arm for
exactly that reason.

**Proven red:** renaming the mirror's `text` key to `words` reports
`the durable content mirror drifted from the live type`. Restored from a copy of the
file taken before the edit.

## What this does NOT claim

- No compound clip exists yet. This increment makes one possible; row 37 stays
  MISSING until the variant, its validation, its rendering and its undo entry ship.
- A clip kind a NEWER build adds still fails to open in THIS build, by design — the
  point is that the sentence names the kind instead of calling the file damaged.
- No version bump: the payload shape did not move, so `CURRENT_PROJECT_SCHEMA_VERSION`
  stays 14. The bump belongs to the increment that adds the kind.

## Cost

None on any render path. The mirror adds one match per clip on read and one on
write, both of which already allocate the clip's text.
