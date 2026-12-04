# A group, a master, and two branches that stay independent

The workspace manifest from the previous round could *hold* groups, projects and
branch lineage — four enforced rules, a version marker, an atomic write — and
nothing in the product could create any of it. `or workspace inspect` could read a
manifest that only a text editor could produce. This round adds the verbs, and the
interesting part is what a fork had to mean for the promises to hold.

## The gap `workspace add` closed by reading the file

The first draft copied the project's identity out of whatever the manifest already
said. That is circular: a stale record is exactly how a workspace comes to name the
wrong project, and the audit would then report a disagreement the tool created
itself. `workspace add` now decodes the file and records **its** identity, which is
the same rule `scan` applies — both sides read the file, so a disagreement means a
file actually changed.

## A fork is a new identity, not a copied file

`ProjectDocument::forked_as(name)` keeps the given name, the media library and the
whole timeline, and takes a **fresh `ProjectId`** and the **initial revision**.

Both halves are load-bearing:

- Keeping the content is what makes it a branch rather than a new project.
- A fresh identity is what makes two branches two files. Two projects sharing one
  identity is a workspace where every revision check answers about the wrong file,
  and the manifest refuses it — which is not an opinion, it is verified: swapping
  the fork's writer for `fs::copy` of the parent made the lane fail with
  `the manifest and the folder must agree, got ["…portrait/project.orproj says it
  is 13a0b49e…, but the workspace recorded 223c8697…", "…episode-01/project.orproj
  says it is 13a0b49e…"]` — two branches both claiming the master's identity, caught
  by `scan` rather than by a reviewer reading the diff.
- The initial revision is what keeps history local. A branch that inherited the
  parent's revision count would let an optimistic-concurrency check accept an edit
  aimed at the parent's state.

The lineage is stored in the **manifest**, not the project file, because a project
has to stay openable on its own with no workspace around it.

## A directory the layout needs and nothing created

The documented layout puts a project at
`groups/<group>/projects/<name>/project.orproj`, and the first real run failed with
`temporary project file creation failed: No such file or directory`. The storage
primitive refuses a missing parent on purpose — it is a file writer, not a folder
layout — so `project create` and `workspace fork` now create the parent themselves.
Putting the convenience at the CLI layer keeps the strictness where it belongs: a
library caller still cannot silently create a tree.

## What was proven, on a real folder

Run by hand in `/tmp/ws-fork`, then by the lane:

| step | result |
|---|---|
| `workspace group --name "Geometry Series" --tags series,math` | `groups/geometry-series` created, manifest updated |
| `project create --file groups/geometry-series/projects/master/project.orproj` | id `ff89b1dd-…`, revision 0 |
| `workspace add --group "Geometry Series"` | stored as a **relative** path |
| `workspace fork --to …/portrait/project.orproj --name "Master 9:16"` | new id `3d34c708-…`, `forked_from {parent, revision: 0}` |
| second fork to `episode-01` | third identity, same parent |
| `workspace scan` | `Workspace agrees with its folder (3 project(s))` |
| rename the portrait branch | branch says `Portrait short`, **master still says `Master 16:9`, revision 0** |
| fork onto an existing branch | refused: `… already exists; a fork does not overwrite` |
| re-add a project already recorded | refused: `the workspace names two projects twice` |
| add a file outside the root | refused: `… is not inside the workspace root …` |
| `cp -R` the workspace and scan the copy | `Workspace agrees with its folder (3 project(s))` |

## Gates

| gate | result |
|---|---|
| `cargo test -p or_cli --test semantic_cli a_group_holds` | **1 passed** (proven red by copying the parent instead of forking) |
| `cargo test -p or_core --lib a_fork_keeps` | **1 passed** (proven red by keeping the parent's `ProjectId`) |
| `or --help` | lists the three verbs |
| doc routing / links | PASS (274 documents / 326 files) |

## Limits

- **No merge.** Two branches of one master cannot be reconciled; there is no
  change detection and no conflict report. The mission asks for explicit approval
  before any propagation, and the honest statement is that propagation does not
  exist yet — not that it is forbidden.
- **No shared media store.** A fork copies the project document, and the project
  document references media by path; nothing is duplicated on disk today because
  nothing was ever copied per project. A content-addressed shared store is still
  unbuilt, and the matrix says so.
- **No GUI.** The verbs make the structure; tabs, drag-to-group and
  restore-on-launch are the missing half of priority row 9.
