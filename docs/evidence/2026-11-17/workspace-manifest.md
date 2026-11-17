# The workspace above the project: a manifest that survives being moved

Date: 2026-11-17
Revision: `1341cd2f` (the tree this was built and driven on)

## Why this exists

The mission's Part B asks for many projects open at once, grouped into series and
campaigns, with branches that never write over their master. None of that can be
built on an ad-hoc list kept by the Flutter shell: a list that lives only in the
UI cannot be read by the CLI, cannot be restored after a crash, and cannot be
moved to another machine.

So the first slice is the durable level below the UI: a `workspace.json` manifest
in `crates/or_core`, with the same discipline as the project envelope — a format
marker, a schema version, bounded sizes and validation on both read and write.

This slice is **the foundation, not the feature**. There is no tab bar, no group
navigation and no session scheduler yet; those are the next slices and are not
claimed here.

## What the contract enforces

`crates/or_core/src/workspace.rs`:

| Rule | Why it is a rule rather than a convention |
|---|---|
| Every stored path is relative to the manifest | A workspace whose meaning changed when it moved is not portable. Absolute paths, `..`, and a Windows drive prefix are refused on write **and** on read. |
| A project may not be claimed twice | By identity, or by path compared case-insensitively — macOS and Windows treat `A.ORPROJ` and `a.orproj` as one file, so one of the two entries would be unreachable. |
| A project may not name a group that is not there | A dangling `group` is a project that belongs nowhere; refusing it keeps every project reachable from the tree. |
| A branch records its parent **and** the revision | The revision is what makes a fork auditable years later. Two branches from one master at revision 7 are two files; neither can write the other. |
| A newer manifest says "not supported" | The version probe runs before the payload is parsed, exactly as the project envelope does, so a file from a newer build is reported as age rather than as damage. |

`scan_workspace` is deliberately separate from `load_workspace`: opening a
workspace must not cost a read of every project inside it, and a workspace whose
files have drifted is still a workspace a person may want to repair.

## Proving it against a real folder, not a fixture

A manifest that no CLI can read is not discoverable, so the slice has a public
face: `or workspace inspect` and `or workspace scan`.

```console
$ or workspace inspect --root /tmp/ws-acceptance --json
{"group_count":2,"project_count":3, ... "projects":[
  {"id":"3b4e...","path":"groups/geometry-series/projects/master/project.orproj",
   "group":"1b4e...","forked_from":null},
  {"id":"4b4e...","path":"groups/geometry-series/projects/portrait/project.orproj",
   "group":"1b4e...","forked_from":{"parent":"3b4e...","revision":7}}]}
```

Then a real project was created inside it with the product's own writer
(`or project create`), and the scan was asked whether the manifest still told the
truth. It did not, and said so:

```console
$ or workspace scan --root /tmp/ws-acceptance
groups/geometry-series/projects/master/project.orproj says it is 65c09788-…, but the
workspace recorded 3b4e28ba-…
groups/geometry-series/projects/portrait/project.orproj is named by the workspace but is not there
groups/season-2/projects/ep-01/project.orproj is named by the workspace but is not there
```

That is the report being *correct*: the manifest was written by hand for the test,
and the scan compares it to the files rather than trusting it. After repairing the
manifest to match the folder:

```console
$ or workspace scan --root /tmp/ws-acceptance
Workspace agrees with its folder (1 project(s))
```

**Portability was checked by moving it**, which is the property the relative-path
rule exists for:

```console
$ cp -R /tmp/ws-acceptance /tmp/ws-moved
$ or workspace inspect --root /tmp/ws-moved
Workspace: Acceptance workspace (8f14e45f-…)
Groups: 2
Projects: 3
```

## Lanes, and one proven able to fail

`crates/or_core/src/workspace.rs` carries nine lanes. The two that matter most:

- `a_path_that_leaves_the_workspace_is_refused` — five shapes, including
  `../outside.orproj`, `groups/../../outside.orproj` and `C:/Users/a.orproj`.
  **Proven red** by disabling the `..` component check: it then reported
  `../outside.orproj must be refused, got Ok(())`.
- `a_scan_reports_what_the_folder_disagrees_with` — a wrong identity, a missing
  file and a damaged file in one folder, asserting all three are reported.
  **Proven red** by short-circuiting the identity comparison: the finding list
  then held only the missing project and the damaged file.

The others cover the filesystem round trip (including that a second save replaces
rather than appends), duplicate identity and duplicate path, a dangling group
reference, a newer schema version, a hand-edited duplicate refused at open, branch
lineage, and names that cannot be folder names.

## A defect found while wiring the CLI

`workspace` was added to the dispatch table but not to `is_semantic_command` in
`crates/or_cli/src/main.rs`, so `or workspace inspect --root …` answered
`unexpected argument` and printed the usage block. The verb existed and was
unreachable. Both the allowlist and the usage text now name it, and the two verbs
above are copied from a real run.

## What this does not do

- No tabs, tab groups, or restore-on-launch. The manifest is what those will
  restore *from*; the runtime state (open tabs, playhead, selection, dirty flags)
  is deliberately not stored here.
- No shared asset store, no style kit, no copy-on-write media. `groups/<name>/`
  is a convention in the manifest, not yet an enforced layout with a media index.
- No group or project mutations over the CLI beyond create/inspect — renaming,
  moving and forking are the next slice.
- No GUI. The TabBar, group tree and multi-project shell are not built.

## Gates

macOS, this host, at the tree this page describes:

| Gate | Result |
|---|---|
| `cargo test --workspace` | 56 binaries, **0 failed** |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 0 errors |
| `cargo fmt --all -- --check` | clean |
| `or_core` unit lanes | 533 passed |
| `check_doc_links.py` | PASS (320 files) |
| `check_doc_routing.py` | PASS |

Debian and Windows are **UNVERIFIED for this revision** and are not claimed.
