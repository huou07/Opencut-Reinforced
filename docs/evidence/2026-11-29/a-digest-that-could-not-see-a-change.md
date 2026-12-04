# A digest that could not see a change

Date: 2026-11-29

## The defect

`RenderSnapshot` is what decides whether a delivery is already made. `delivery_reuse`
compares its digest against the record beside an exported file; `reuse_plan` compares it to
decide which frames are dirty. Both answer "nothing changed".

`clip_settings_digest` hashed `ClipSettings` and nothing else:

```rust
let effective = effective_settings(clip.settings(), &defaults.for_settings(clip.settings()));
let text = serde_json::to_string(&effective).unwrap_or_default();
```

Settings say how a picture is DRAWN — opacity, crop, effects, the grade. Content says WHAT
is drawn: which media, which words, which sequence. So:

| edit | settings | content | digest said |
|---|---|---|---|
| rewrite a title | identical | **different** | unchanged |
| point a compound clip at another sequence | identical | **different** | unchanged |
| edit a clip inside a held sequence | root identical | **root identical** | unchanged |
| resize a held sequence | root identical | root identical | unchanged |

Three edits, two of which change every pixel, and not one of them reached the digest. The
third is worse than it looks: a sequence's clips were not walked at all, so a nested project's
most likely edit — retyping a title inside a shot — was invisible from end to end.

## Why the first lanes passed

The first three lanes compared two documents built by two calls:

```rust
let before = document_with_text("Chapter one");
let after  = document_with_text("Chapter two");
assert_ne!(RenderSnapshot::of(&before).digest, RenderSnapshot::of(&after).digest);
```

They passed. They passed for the wrong reason. `overall_digest` folds the **project id** in,
and two calls mint two ids, so the assertion was true no matter what the digest hashed.

A probe settled it:

```
PROBE project_a=7409fa55-… project_b=5f849f5a-…
PROBE same_clip_digest=true
```

Two different projects, one identical clip digest. The lanes were measuring the fixture.

**The lesson, recorded because it will recur:** a lane that compares two constructed values
must hold everything except the axis under test fixed. The projection had to become one
document read before and after an edit, with an explicit `assert_eq!(before.project,
after.project)` so the comparison could only be about the edit.

## The fix

1. `clip_settings_digest` hashes the clip's **content** as well as its settings, separated by a
   NUL-delimited marker so appending one cannot make two pairs collide.
2. `RenderSnapshot::of_with` walks every held sequence, not only the root, with the clip id
   namespaced by the holding sequence so a sequence's clipping cannot collide with a root
   one's.
3. A held sequence's **canvas** is folded into its first inner clip's digest. Its clips are
   scaled into that canvas, so resizing a sequence changes every pixel of the compound clip
   while every inner clip's own digest stays identical — a fourth edit hiding behind the same
   defect, found by asking what else a sequence decides about the picture.
4. `SnapshotDifference.kind` changed from `"settings"` to `"changed"`. The old label named one
   of two causes and the sentence a person read claimed the settings had moved when the words
   had. `DeliveryDifference.sentence` in the app follows, and the three places that asserted
   the old word were updated — two CLI fixtures and one widget fixture.

## The lanes

| claim | lane |
|---|---|
| rewriting a clip's words moves its own digest | `rewriting_a_clip_s_words_moves_the_snapshot` |
| pointing a compound clip elsewhere moves it | `pointing_a_compound_clip_at_another_sequence_moves_the_snapshot` |
| editing a held sequence moves the whole digest while the root clip does not | `editing_a_held_sequence_moves_the_snapshot` |
| resizing a held sequence moves the digest while its clips do not | `resizing_a_held_sequence_moves_the_snapshot` |
| such an edit makes a DELIVERY stale | `an_edit_inside_a_sequence_makes_a_delivery_stale` |

Each reads ONE document before and after an edit, asserts the project id is unchanged, and
asserts the CLIP's digest moved — not only the project-level one. **All three were red against
the old digest** once the fixture was corrected, and green after.

The last one is the consequence the first three exist for, and it is not a repeat of them:
`an_edit_inside_a_sequence_makes_a_delivery_stale` asks `delivery_reuse` the question an
export asks, with a real record beside a real file, and it walks the edit through the same
scoped verb a person's button walks. **Proven red** by removing the sequence walk from the
snapshot: `an edit inside a sequence must stop the delivery being reused, but it was
published again`.

## What this does NOT claim

- **Not that a snapshot is a picture.** It is a hash of settings and content. An encoder change,
  a hardware path or a source file's own bytes can still make two renders differ with the same
  digest; `differences()` says so in its own doc.
- **Not that a stale record is now impossible.** A file edited on disk is caught by
  `DeliveryRecord.content_digest`, which is a different check.
- **Not that every nested edit is cheap to detect.** Walking every held sequence costs one hash
  per inner clip, not a render.
