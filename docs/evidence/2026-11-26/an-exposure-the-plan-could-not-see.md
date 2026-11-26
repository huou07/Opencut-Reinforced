# An exposure the plan could not see

The shutter increment shipped a sequence setting that reaches every frame of a
render. The plan that decides which frames a re-render may skip, and the receipt
that records what a delivered file was rendered with, both digested only the
clip list — and neither setting belongs to a clip. So a delivery could be
re-exposed and both records would say nothing had moved.

This page is the defect, the proof it was real, and the fix.

## The defect

`RenderPlan` digested the project id, the frame rate, the frame count, every
clip's effective-settings digest and the segment table. `RenderSnapshot` digested
the clip list and nothing else.

Opening a 180° shutter on the 144-frame fixture left both digests **unchanged**.
Three surfaces read them, and all three were wrong in the same direction:

- `or timeline plan --since plan-a.json` answered **0 of 144 frames changed**.
- `export_png_sequence` decides reuse with `reuse_plan(plan, previous, …)`, so it
  copied the previous delivery's frames over a project that would now smear.
- `or project receipt --sidecar delivered.snapshot.json --project P` found no clip
  difference and printed *"this project would render the same settings"*.

The plan's own comment already stated the rule it was breaking: R28 exists
because "a grade, a mask or an opacity that moves changes the picture without
moving a single frame boundary". A shutter moves no boundary and no clip either.

## The proof, written red first

`crates/or_core/src/application/tests/plan.rs::a_shutter_change_dirties_every_frame_because_it_changes_every_frame`

```
assertion `left != right` failed: a shutter must change the plan, or nothing
downstream can see it
  left: "3f7c…"
 right: "3f7c…"
```

The digest was identical, which is exactly the defect. The canvas lane was added
in the same way and failed the same way.

## The fix

`PlanSequence { shutter_basis_points, canvas }` and
`SnapshotSequence { shutter_basis_points, canvas_width, canvas_height }` are
part of both records, and both digests cover them. `dirty_frames` answers the
sequence **before** any per-clip comparison:

```rust
if self.digest == other.digest {
    return Vec::new();
}
// A sequence-level change reaches every frame, so it is answered before
// any per-clip comparison: no clip's digest moved, and every frame differs.
if self.sequence != other.sequence {
    return (0..self.frame_count).collect();
}
```

A receipt reports the exposure as **names** (`"shutter"`, `"canvas"`) rather than
as a boolean or a count, because the sentence it prints has to say which one:
*"every clip agrees, but the delivery was exposed differently (shutter changed)"*.
The export dialog prints the same sentence from the same rule, in Dart, from the
same field — `DeliveryReceipt.sequenceDifferences` — so two surfaces cannot
disagree about one receipt.

Both records default the new block on read. A plan or receipt written before the
fields existed reads as the defaults, so a project that states otherwise is
reported as differing: "redo it" is the safe answer for a record that never
claimed the two renders agreed. Refusing the file would have made every stored
plan and every receipt on disk unreadable.

The audio-side sequence settings (master gain and ceiling) are deliberately
excluded. They change no picture, and including them would dirty eighteen
thousand frames for a fader move.

## Measured, through the real binary

```
or timeline plan --project /tmp/e2eblur/plan-demo.orproj --save plan-a.json
or timeline set-shutter --project …/plan-demo.orproj --basis-points 5000
or timeline plan --project …/plan-demo.orproj --since plan-a.json
```

Before the fix: `0 of 144 frames changed (0.0 %)`.
After the fix:

```
sequence: {'canvas': None, 'shutter': '180° shutter (6 samples per frame)',
           'shutter_basis_points': 5000}
dirty_frame_count: 144 of 144
144 frames at 24/1 · 180° shutter (6 samples per frame), no sequence canvas ·
1 segments · frame 0 draws 1 clip(s)
144 of 144 frames changed since that plan (100.0 %)
```

The receipt, on a project whose only change is the exposure and whose clip edit
was undone first:

```
comparison.matches: false
comparison.differences: []
comparison.sequence: ["shutter"]
every clip agrees, but the delivery was exposed differently (shutter changed)
```

## Mutants

| Mutant | Lane that failed |
|---|---|
| Drop `if self.sequence != other.sequence` from `dirty_frames` | both the shutter and the canvas plan lanes |
| Hash `[0u8; 2]` where the shutter goes | the shutter plan lane |
| Hash a constant for both canvas arms (`[0u8; 8]` for `Some` too) | the canvas plan lane |
| Drop the sequence from `overall_digest` | the receipt lane |
| Report `"canvas"` where the shutter moved | the receipt lane |
| `DeliveryReceipt.agrees` ignores `sequenceDifferences` | the widget lane |
| The summary sentence ignores `sequenceDifferences` | the widget lane |

**One mutant survived and taught the rule**: replacing the `Some(canvas)` arm with
nothing at all (`Some(_canvas) => {}`) kept both digests different, because
`None` hashes eight zero bytes and `Some` hashed none — a length difference, not a
content one. A lane that compares two digests can only catch a mutant that stays
*equal* when it should differ; the mutant that had to be written was one that
hashed a **constant in both arms**. Anything weaker than that is untested.

## What this does NOT establish

- Not a cache in the renderer: the plan decides reuse; it does not make a dirty
  frame cheaper.
- Not a claim about encoded profiles: `--reuse-from` is still refused for anything
  but `--profile png`, so the exposure now dirties frames that only the sequence
  exporter could have copied.
- Not retroactive: a plan saved before this build names no sequence, so it is read
  as the defaults and diffs against every project that states one. That is the
  intended cost of having never recorded it.
- The audio master gain is still outside the plan on purpose, so a gain move
  correctly dirties nothing.
