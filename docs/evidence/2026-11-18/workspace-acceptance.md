# A workspace you could not create without hand-writing the file that describes it

Revision: after `b95c3739`, macOS (Apple M5), 2026-11-18.

## The defect this acceptance run found

`or workspace group --root DIR --name X` on an empty folder answered:

```
"message": "workspace could not be read: the workspace file could not be reached:
No such file or directory (os error 2)"
```

Reading must not invent state — that rule is right, and `load_workspace` keeps it. But
the three verbs that WRITE (`group`, `add`, `fork`) went through the same loader, so the
only way to create a workspace was to hand-write the `workspace.json` that describes it.
Every lane passed, including `a_group_holds_a_master_and_two_branches_that_stay_independent`,
because that lane **hand-writes the manifest in its first three lines**. The test set up
the exact state a person cannot reach.

Fix: `workspace_for_write(root)` in `crates/or_cli/src/commands.rs` — reads the manifest
when there is one, and otherwise creates the folder and returns `Workspace::new(folder
name)`. `inspect` and `scan` keep using `load_workspace`, because a reader that invents a
workspace would report "agrees with its folder" about a folder with no workspace in it.

Named after the folder, because the only true name is one a person has not given yet.

Lane: `a_workspace_can_be_created_from_an_empty_folder` in
`crates/or_cli/tests/semantic_cli.rs`, which asserts the folder starts empty. Proven red
by restoring the `load_workspace` call, which prints the exact message above.

## The acceptance run

Run by hand on a fresh folder, with the product's own verbs:

```
$ or workspace group --root /tmp/or-ws-acc --name geometry-series --tags series,geometry
  {"created":"group","group_count":1,"name":"geometry-series","path":"groups/geometry-series"}
$ or project create --file .../geometry-series/projects/master/master.orproj --name "Master 16:9"
  {"project_id":"27387658-1fe2-481e-bab4-74ad058b4f88"}
$ or workspace add --root ... --file .../master.orproj --group geometry-series
$ or workspace fork --root ... --file .../master.orproj \
      --to .../portrait/portrait.orproj --name "Portrait cut" --group geometry-series
  {"project_id":"58e8b1a9-603a-4201-861a-bfa8430a40bd"}
$ or workspace fork ... --to .../episode-01/episode-01.orproj --name "Episode 01"
  {"project_id":"96b40a48-756a-494f-bf11-9fc5a4b1c4bc"}
$ or workspace group --root ... --name shorts --tags short
$ or workspace scan --root ...
  {"finding_count":0,"findings":[],"project_count":3,"root":"/tmp/or-ws-acc"}
```

| claim | how it was checked |
|---|---|
| a workspace is created by its own verbs | the folder started with no manifest and ended with one |
| branches record their lineage | `workspace inspect` reports 3 projects, **2 with `forked_from`** |
| a project cannot be added twice | the second `add` of the same file answered `the workspace names two projects twice` |
| branches stay independent | an audio track added to `portrait` left `master` with 0 tracks and 0 clips; the three project files keep distinct ids (`27387658`, `58e8b1a9`, `96b40a48`) and their own names |
| the folder is portable | `cp -R /tmp/or-ws-acc /tmp/or-ws-moved2`, then `scan` reported `finding_count: 0` from the new root — every stored path is relative |
| a second group in the same workspace | `shorts` created beside `geometry-series`; `inspect` lists both |

## What this does NOT prove

- **No GUI ran.** The acceptance is the CLI and the files. `workspace.json` is not read
  by the app's shell yet: the shell's tabs come from `tabs.json` (see
  `tab-restore.md`), and nothing draws a group tree. So "organised automatically in one
  folder" is true of the folder and false of the UI.
- **Concurrency WAS exercised, at the process level.** Two `or` processes edited two
  branches of the same workspace at the same time (see below); what is still not proven is
  two GUI sessions in one process, which is the runtime's per-instance isolation.
- **Not run on Debian or Windows by hand** in this pass. The two gates run there cover
  the code (`cargo test` includes the new lane), but the hand acceptance above was
  macOS only.

## Two agents, two branches, at the same time

The mission asks that several AI agents work on several projects in parallel and that each
project stay independent. Run against `/tmp/or-ws-acc` with two `or` processes started in
the same shell and joined:

```
$ or timeline add-track --project .../portrait/portrait.orproj  --kind audio   &  → ok
$ or timeline add-track --project .../episode-01/episode-01.orproj --kind video &  → ok
$ wait
```

Result, read back from the three project files:

| project | tracks after the run |
|---|---|
| `portrait` | `audio`, `audio` (one from the run above, the one its own earlier edit added) |
| `episode-01` | `video` |
| `master` | none |

Both writes landed, neither branch saw the other's edit, and the master was untouched. That
is the containment the mission asks for, at the level two agent processes actually meet:
separate files, separate processes, no shared lock, and the manifest still scanning clean.

**What this does NOT prove.** Two processes are not two GUIs: the runtime's per-instance
isolation (`check_project_preconditions`) and the scheduler's per-owner fairness are
in-process mechanisms, and neither is exercised by two `or` invocations. Two windows of one
app writing two branches, and two exports racing under the scheduler, still have no
end-to-end lane.
