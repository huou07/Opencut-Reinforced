# The workspace handed out a name it would not take back

Part 21 of the mission asks for a real multi-project workspace used end to end:
groups, branches, shared assets, concurrent work, recovery, a move. Building one
with the shipped verbs found a defect on its **second command**.

## What happened

```
$ or workspace group --root . --name "Geometry Series"
{ "created": "group", "path": "groups/geometry-series", ... }

$ or workspace add --root . --file …/master/project.orproj --group geometry-series
{ "error": { "code": "INVALID_ARGUMENT",
             "message": "no group called geometry-series" } }
```

The first command PRINTS the folder (`groups/geometry-series`, last segment
`geometry-series`); the second answered with it; the third refused it. A person
following the output in front of them is told, one command later, that the thing
they just made does not exist.

`workspace fork` had the same lookup, so the branch half of the acceptance blocked
on the same string.

## Why it was missed

The existing lane (`a_group_holds_a_master_and_two_branches_that_stay_independent`)
creates the group and then always passes `--group "Geometry Series"` — the display
name. It never tries the identifier the create verb printed, so the only spelling
the program GIVES AWAY was the one spelling untested. This is the eighth vacuous
lane of the mission and it failed the same way as the others: **the fixture used a
value the code path under test could not receive**.

## The fix

`resolve_group` accepts the four things a caller can actually hold:

- the display name (`Geometry Series`, case-insensitive),
- the folder path (`groups/geometry-series`),
- the last path segment (`geometry-series`),
- the group's id (a UUID),

and a slug match catches a name that differs only in punctuation. The refusal now
NAMES what exists:

```
no group called No Such Group; known groups: Geometry Series (groups/geometry-series)
```

because "no group called X" with no list sends a person to read a file to find out
what to type. Both `workspace add` and `workspace fork` use it — one lookup, so the
two verbs cannot disagree about which names work.

Lane `a_group_answers_to_the_folder_and_the_id_it_was_printed_with` adds a project
through all three spellings and asserts the refusal names the existing group. Proven
red by restoring the display-name-only match: the first spelling fails with
`a group printed as "groups/geometry-series" must be usable as "groups/geometry-series"`.

## The acceptance run itself

Built on macOS with the shipped binary, one workspace, two groups:

```
OR-Workspace/
  workspace.json
  groups/geometry-series/projects/{master,landscape-long,portrait-short,episode-01}
  groups/product-campaign/projects/{long-form,short-cut}
```

| Part 21 step | Result |
|---|---|
| 1. open several projects at once | `or workspace inspect` → `project_count 6`, `findings 0` |
| 2. switching does not lose state | the session model (`workspace_session.rs`) and its restore lanes; not re-measured here |
| 3. two agents on two projects | two `or session serve` hosts, one per project, edited independently |
| 4. preview one, export another | **NOT MEASURED**: `export start --attach` answers `EXPORT_RUNTIME_UNAVAILABLE` on a headless `session serve` host (see `docs/specs/features/export/spec.md:451`) |
| 5. fork and edit without touching the master | `episode-01` gained a text track; `master` still had **0** tracks; lineage recorded `{'parent': 7e967bb1-…, 'revision': 1}` |
| 6. shared asset changed under control | the workspace has no shared-asset store yet (matrix row 6, "no bytes"); nothing to propagate |
| 7. close and reopen | the session row and its two-flag restore; covered by `tab-restore.md`, not re-measured |
| 8. move the workspace | copied the whole tree to another parent → `project_count 6, findings 0`; every path in the manifest is relative, which is what makes this true |
| 9. no project id or output crossed | two hosts, two descriptors, two distinct `project_instance_id` values; the exports that would prove output isolation are the same unmeasured step as 4 |
| 10. resource use stays stable | `ExportGate` (2 slots) and `machine_budgets()` bound the encoders and the memory; the multi-export half is again step 4 |

## What this run did NOT establish

- **No GUI ran.** This acceptance was the CLI and the files. The workspace panel,
  the tab strip and the job centre have their own widget and golden lanes, but no
  three-host GUI journey was made in this round.
- **Concurrent ENCODE was not exercised on this host** because a headless host
  refuses to export at all. The gate and the queue are proven by lanes
  (`export-gate.md`, `export-queue.md`), not by this run.
- **No shared artifact store**, so step 6 could not be performed as written.
- One workspace, one machine, one process at a time: the two sessions were
  independent processes, which is the case step 3 asks about, but nothing here
  proves two windows of the same app.
