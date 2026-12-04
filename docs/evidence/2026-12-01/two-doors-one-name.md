# Two doors, one name, two answers

**Date:** 2026-12-01
**Defect:** an imported sequence was never classified.

## What happened

The motion library classifies an asset from its name and tags — `logo_background.png` becomes
a `background`. The still door does it. The sequence door never did:

    or motion asset import --source logo_background_0000.png   -> background / filename
    or motion asset import --source logo_background/ --frames 2 -> object     / default

Same name, same library, two answers. A folder of rendered frames filed as an object is not
merely mislabelled: every filter, preset suggestion and category count downstream reads that
field.

## Why it was invisible

`MotionSequenceImport` had no `category` field at all, so the sequence door could not have
expressed a category even if someone had remembered to classify. The omission was in the
TYPE, which is why reading the two import functions side by side did not show it — the still
door passes `import.category` into `classify_motion_asset`, and the sequence door has no such
variable to pass.

## The fix

`MotionSequenceImport` gained `category: Option<MotionAssetCategory>`, and the sequence import
now calls the same `classify_motion_asset` the still door calls, with
`MotionAssetKind::Sequence` so a kind-specific rule can differ later if one is ever needed.

## The lane

`a_still_and_a_sequence_of_one_name_are_classified_the_same` imports both and compares
`category` AND `category_source`. **Proven red** by deleting the classification call:

    assertion `left == right` failed: one name, two doors, one category
      left: Background
     right: Object

## What this does NOT claim

- No new category rule was invented for sequences. If a sequence should ever classify
  differently from a still of the same name, that is a decision nobody has made.
- The seven call sites of `MotionSequenceImport` pass `category: None`, i.e. "classify me".
  Only the CLI exposes `--category`, through the same flag the still door uses.
