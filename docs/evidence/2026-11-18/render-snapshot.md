# What a render actually rendered, when the file says nothing

Priority 1's remaining gap was stated as: "a render still does not pin its own
settings snapshot". `crates/or_core/src/render_snapshot.rs` closes it, and
`or project audit` is the surface.

## The gap, precisely

The project file records what a person **chose**. It does not record what the
build **defaults to** for every field the person left out — and that is a fact
about the build. So:

```rust
#[serde(default, skip_serializing_if = "blend_mode_is_default")]
pub blend: BlendMode,
```

A clip under `Normal` writes **nothing**. Two builds whose default blend differs
read byte-identical files and produce different pictures, and nothing in either
file says so. Changing a transition's opening amount, a blur's radius or the
colour a fade arrives through has the same property.

Freezing every default in the file would mean writing a value nobody chose into
every clip of every project — a large format change to buy a small guarantee.

## What a snapshot is instead

A digest over the **effective** settings: the build's default serialised out, then
the clip's own stated values merged over it. Two consequences:

- A render can record the digest it produced, so a later render that disagrees can
  say **which clips** moved rather than "the output looks different".
- A change to a runtime default is **visible** as a snapshot difference — which is
  the only way a person can be told an upgrade will re-render their project before
  it happens.

`merge` recurses into objects (so one stated field keeps the other defaults) and
replaces everything else whole: a list is not a set of independent facts, and
merging two lists element-wise would invent a third neither side meant.

## The lane that was almost vacuous, again

`a_changed_default_changes_the_snapshot_of_an_untouched_clip` first moved
`opacity` — and **passed while proving nothing**, because
`VisualSettings.opacity` has no `skip_serializing_if`: it is written on every
clip, so a stated value wins and a moved default can never reach it. The lane went
green for the correct-but-irrelevant reason that opacity is always stored.

The field has to be one the file **omits**. `blend` is
`#[serde(skip_serializing_if = "blend_mode_is_default")]`, so a clip under Normal
writes nothing and the file is identical under either default. Switched to `blend`
and the lane became real. Its mirror,
`a_field_the_file_always_writes_keeps_its_stated_value`, now holds the other half:
opacity must **not** move when the default moves, which is what stops the
mechanism degenerating into "hash the defaults".

Two mutants proven red: dropping the merge entirely (`must hash differently`), and
replacing the recursive merge with a whole-object replace (same message).

## Proven on the real 10-minute project

`/Users/meomeo/Movies/17.orproj`, 540 clips:

```
$ or project audit --file 17.orproj
540 clip(s) resolve to 127e65633ae257f1869deececdd7bed17f9360bb6d142f90ffcbe29190dc19f8
pass --baseline SNAPSHOT.json to see whether an upgrade changed any of them

$ or project audit --file 17.orproj --baseline snap-a.json
this build would render the same settings as the baseline
```

Then one real edit — `--blend multiply` on the first clip — and nothing else:

```
540 clip(s) resolve to e6ed215516b7295ce8ece4545faace27a9a6120c84d504174de6843eac50ae60
1 clip(s) would render differently:
  e9d5eed4-3e3d-4f17-afe3-0ba590364940 (settings) at track 0 clip 0
```

One clip named by id, out of 540. That is the difference between a status and a
diagnosis.

## Surfaces

| surface | state |
|---|---|
| Domain | `RenderSnapshot::of`, `RenderSnapshot::of_with(&RenderDefaults)`, `.differences(&other)` → `Vec<SnapshotDifference>` |
| CLI | `or project audit --file PROJECT [--baseline SNAPSHOT.json] [--json]` |
| JSON | `schema_version`, `project`, `clips[]` (`track`, `clip`, `clip_id`, `digest`), `digest`, and `baseline.{clips,differences}` when asked |
| Not a render yet | the export path does not *write* its snapshot beside the output |

## What this does and does not buy

**Bought:** a moved default is visible before a re-render, and a re-render can name
the clips whose settings changed. The digest is stable across runs (deterministic
lane) and cannot be confused across projects (a snapshot from another project
reports no differences rather than inventing them).

**Not bought:** it is a settings fingerprint, not a bit-exact render receipt. Two
renders with equal digests can still differ in bytes because an encoder, a
hardware path or a source file changed — and the type says `SnapshotDifference`
about *settings*, never "the pictures match". Writing the snapshot next to each
exported file, and comparing on the next render, is the natural next step and is
not done.

## A flake this round also fixed

A full-workspace run failed once with
`proxy_timeout_oversize_failure_and_invalid_container_clean_staging` reporting
`GenerationTimeout` where it expected `OutputTooLarge`. It passed on three
consecutive reruns. The cause is real rather than mysterious: the lane gave both
the timeout stub and the growing stub a **one-second** budget, and the growing
stub writes its 4 KiB after being spawned — on a loaded machine the process could
still be starting when the clock expired. The budget is now five seconds; the two
cases are still distinguished by what the stub does, not by how fast it starts.
A gate that fails under load for a scheduling reason teaches people to rerun it.
