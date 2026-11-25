# A render knows the files it read

Last reviewed: 2026-11-25

The capability matrix row `Linked composition (re-render on demand)` named a gap
that was different in kind from the others:

> no dependency graph (editing an imported module is invisible)

Every other gap on that list was a *missing* answer. This one was a **wrong** one.
The ledger digested the source file, so a render whose source was untouched read
`current` — confidently, and wrongly, whenever something the source reads had
changed underneath it.

## Why the digest could not see it

A MotionScene can name image assets:

```json
"assets": [{"asset_id": "logo", "path": "images/logo.png"}]
```

and `crates/or_render/src/motion_image.rs::load_motion_scene_images` reads each one
relative to the **scene file's own directory**. So replacing `images/logo.png`
changes every frame of the render while the scene's bytes stay identical.

`CompositionLink::digest_of` hashed the source bytes and the render parameters.
Nothing else existed to hash. The file was one indirection away and the ledger had
no way to name it.

## What was built

A dependency is a file the source reads, recorded with what it held when the render
ran:

```rust
pub struct CompositionDependency {
    path: String,    // relative to the SOURCE, which is where the renderer reads it
    digest: String,  // 16 lowercase hex, FNV-1a over the bytes
}
```

On the link, `#[serde(default, skip_serializing_if = "Vec::is_empty")]`, capped at
`MAX_DEPENDENCIES = 64`. Three details carry the design:

- **The path is folded into the digest, not only the content.** Two files holding
  the same bytes are not interchangeable: the scene reads one path, so pointing the
  asset at the other is a change. `digest_of_inputs` writes `\x00or-dep\x00`, then
  the path, then the digest, per dependency.
- **`digest_of(bytes, render)` still exists** and delegates with an empty list, so a
  source that reads nothing digests exactly as it did before this existed — which
  is what keeps every existing ledger valid without a migration.
- **The field is omitted when empty.** A project full of code renders writes the
  same document it always did rather than the same document with `dependencies: []`
  on every row.

## The answer split in two

A dependency can fail in two ways, and they ask for different work:

| State | Detail | What a person does |
|---|---|---|
| `stale` | `images/logo.png changed since this was rendered` | render again |
| `missing` | `images/logo.png this render reads is gone` | put the file back |

Calling a deleted image `stale` would offer a render button that cannot succeed:
re-rendering a scene whose asset is gone either fails or silently drops the layer.
The first version of `status_in` did exactly that, and the lane
`an_image_a_scene_reads_that_is_gone_asks_for_the_file_not_a_render` is why the code
splits them.

`or composition record` walks a scene's `assets[]` when the kind is `scene`. A code
artefact records nothing, because it is executed as text and reads no file. A scene
that does not parse records nothing rather than failing: a broken scene is the
render path's diagnostic with the format's own code, and `record` is not where a
person was looking for it. A path the renderer itself refuses — absolute, a URL, or
one that climbs out with `..` — is skipped, because no render read it and watching
it would keep the row stale forever over a file nothing opens.

## The surface

- `or composition list` gained `dependencies` per row (the COUNT).
- `or composition dependencies --project PATH --id LINK_ID` names each file with
  `unchanged`, `changed` or `gone`.
- `ProjectCompositionView.dependencies: u32` puts the count on the row;
  `ProjectHostHandle::composition_dependencies(id)` answers the list.
- The panel draws `Reads 2 files beside the source` under the row — absent when the
  count is zero, because a line that always says nothing teaches people to stop
  reading lines — and a folder button that lists the files on demand. Asked on
  expand rather than on open: stating every dependency of every link would read the
  whole folder each time the panel is drawn for an answer the row already carries.

The row's sentence had to change with it. It said `Stale — <source> changed since
this was rendered`, which is now only one of the ways a render goes stale. It uses
the engine's detail when there is one, so an edited image is named as the image.

## What was proven red

Sixteen mutants, each restored from a backup copy:

| Mutation | Observed |
|---|---|
| the judge ignoring the dependency list | `left: Current / right: Stale` and `left: Current / right: Missing` |
| a deleted image reported as stale | `left: Stale / right: Missing` |
| the digest folding the path but not the content | `left: "717cd0ce15e22fb8" / right: "717cd0ce15e22fb8"` |
| the dependency caps dropped from `is_valid` | `left: Ok(()) / right: Err(InvalidLink)` |
| the field made mandatory | `an older ledger loads: UnsupportedFormat` |
| the empty list always written | `...\"dependencies\":[]` in the serialised link |
| the CLI collecting no dependencies | `"dependencies":0` where 1 was expected |
| the CLI's `..` guard removed | `"dependencies":1` where 0 was expected |
| the row's count hardcoded to 0 | `left: 0 / right: 1` |
| the view never reporting a change | `the second answer says WHICH file moved` |
| the row's sentence naming the source again | `Expected: 'Stale — images/logo.png …' / Actual: 'Stale — title.ormotion.json …'` |
| the panel never drawing the count | `Bad state: No element` |
| the list drawn as a bare path | `Found 0 widgets with text "images/logo.png — changed"` |
| the list offered when there is nothing to read | the `reads nothing offers no list` lane failed |
| the staleness judge made blind to its own digest | `the whole ledger answers the way one link does` |

Two mutants stayed **green**, and they are recorded rather than papered over:

1. Dropping `skip_serializing_if = "Vec::is_empty"` on its own. The first version of
   the digest lane did not assert the omission, so nothing noticed. An assertion was
   added to `a_dependency_path_is_part_of_the_digest` and the mutant then failed with
   `a link with no dependencies writes no key: {...}`. **A green run under a sabotage
   is a statement about the sabotage, not about the code.**
2. The first dependency-blind mutant was `let (changed, missing) = (Vec::new(), …)`,
   which did not compile (type inference) and so proved nothing until it was typed.

## What is not claimed

A dependency is a file the **scene** names in `assets[]`. A code artefact that
imports another module still has no graph: the renderer executes text and nothing
walks what that text names. The remaining gaps on the matrix row are unchanged —
nothing re-renders automatically, there is no Re-render control on a row, the list
does not watch the filesystem, and there is no "refresh this link" verb.

## Verification

- `crates/or_core/src/composition_link.rs` — 17 lanes (5 new).
- `crates/or_cli/tests/commands.rs` — `a_scene_render_notices_an_image_the_scene_reads`
  and `a_scene_asset_that_leaves_the_scene_folder_is_not_watched`, both through the
  verb, because only the record path can see a scene's asset list.
- `crates/or_app_bridge/src/api/project.rs::composition_view_tests` — 11 lanes (2 new).
- `apps/or_app/test/composition_panel_test.dart` — 17 lanes (4 new).
- `apps/or_app/test/widget_test.dart` — `a scene row names the image that moved, not
  the scene`, through the whole shell.

## Where this is written down

- `docs/specs/features/motionscene/spec.md` — **AC14** and its test-mapping row.
- `docs/features/motionscene.md` — `## What a render read, not only what it ran`.
- `docs/reference/capability-matrix.md` row `Linked composition (re-render on demand)`.
