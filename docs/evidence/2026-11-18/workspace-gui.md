# The series a project belongs to, and what "a workspace" was missing

Revisions: `c28b2c8c` plus this round, macOS (Apple M5), 2026-11-18.

## What existed and what did not

`or_core::Workspace` had a format, four validated rules, a scan and five CLI verbs, and
`or_core::WorkspaceSession` had tabs, group membership and a JSON record. **Nothing in the
app read either one.** The Projects screen showed an active project and a flat list of
recent files: it could not tell a master from a branch, could not say which series a
project belonged to, and could not open a second project of a series without the file
dialog. A workspace lived in the terminal.

This round is the drawing half: a bridge view, a panel, and the one piece of knowledge
that makes the panel reachable without asking anyone a question — where the series root
is.

## Finding the series from the project

A project inside a workspace is `…/groups/<group>/projects/<name>/project.orproj`, and
`workspace.json` sits above `groups/`. Nothing in the project file records its series
root, so `workspaceRootFor(projectPath)` walks UP from the project's own file, bounded at
six levels, and returns the nearest folder holding a manifest. That bound is not a
security measure; it is the observation that the documented layout cannot nest deeper, so
a walk from the bottom of a very long path stops instead of climbing to `/`.

Nearest-wins is deliberate: a workspace inside a workspace belongs to the inner one.

`AppShell.workspaceRoot` and `AppShell.workspaceReader` are injectable, because a widget
lane must be able to describe a series without writing folders and a build with no
filesystem must be able to answer "none" rather than throw on every open.

## The bridge

`crates/or_app_bridge/src/api/workspace.rs`: `WorkspaceView`, `WorkspaceGroupRecord`,
`WorkspaceProjectRecord`, `WorkspaceFindingView`, `load_workspace_view`,
`scan_workspace_view`, `load_workspace_group_projects`.

Two decisions worth keeping:

- **The scan is a separate call from the load**, for the reason the core keeps them apart:
  opening a workspace must not read every project in it. A workspace of a thousand
  projects would otherwise cost a thousand decodes before the first pixel.
- **The view carries one flat `projects` list AND `loose_projects`.** The panel groups
  them; a caller that wants a count, an id lookup or a search should not have to walk a
  tree to get it.
- `workspace_projects_in` takes the core's `Workspace` and is therefore **private**: a
  public function with a domain type in its signature makes the binding generator treat
  the model as an opaque handle the app would have to own. `cargo build` fails with
  `cannot find type 'Workspace' in this scope` when that rule is broken — it was broken
  once in this round and fixed by making the function private.

Lanes (4, in the bridge module): a group reports how many projects it holds; a branch
reports its parent and the revision it parted at; an unknown group holds nothing; a
folder without a manifest is an error. Proven red by counting every project per group:
`left: 3, right: 2`.

## The panel

`apps/or_app/lib/screens/workspace_panel.dart`: `WorkspaceTree`, `WorkspaceGroupItem`,
`WorkspaceProjectItem`, `WorkspaceReadResult`, `workspaceRootFor`, and `WorkspacePanel`
drawing groups, their tags, the projects inside them, loose projects, a summary
(`3 projects · 2 branches`) and the scan's findings.

It is mounted on the Projects screen inside a "Workspace" panel, above Recent Projects.
It is not a destination of its own: a series is a way of looking at projects, and a
multi-project workspace in its own tab would be a place a person has to remember to
visit.

An empty workspace with nothing to report draws NOTHING rather than an empty shell — the
screen already says "No active project", and a second empty panel would be noise. A
workspace that could not be read says why, and a workspace with findings shows the series
AND the problems: a broken group must not hide the working ones.

Tapping a project opens it through the same path the file dialog uses, recovery included:
a crash-recovered project opened from a series needs the same repair it would get from the
picker. That refactor is why `_openProjectLocation` and `_openWorkspaceProject` now share
`_openProjectPath`.

## Lanes

- 12 in `apps/or_app/test/workspace_panel_test.dart`: discovery (inside a series, alone,
  nested nearest-wins), the tree arithmetic, the summary wording, a branch marked with the
  revision it parted at, tapping a project, an unreadable workspace, an empty one, and
  findings shown beside a working tree. **Proven red** by not drawing groups:
  `Found 0 widgets with key ['workspace-group-geometry']`.
- 2 in `apps/or_app/test/widget_test.dart`: opening a project of a series reads the series
  and the Projects screen draws it (`2 projects · 1 branch`); a project kept on its own
  reads nothing and draws no panel. **Proven red** by deleting the read:
  `Expected: <1> Actual: <0> opening a project must read the series it belongs to`.

## What this does not do

- **No drag-and-drop reordering of tabs**, no tab groups beyond what the session model
  already records, and no "move this tab to that group": the panel shows the manifest's
  groups, it does not edit them. Creating, renaming and forking are CLI verbs.
- **The panel does not run two sessions at once.** The session model has a tab list and
  the shell draws a tab strip, but the scheduler's fairness and the per-project isolation
  are exercised by the core lanes, not by two windows of this GUI.
- **No screenshot of the running APP was taken.** What exists instead is a golden of the
  panel itself (`apps/or_app/test/goldens/workspace_panel.png`, produced by
  `workspace_panel_golden_test.dart`), and it changed the code twice:
  1. A narrow-window lane found `A RenderFlex overflowed by 156 pixels on the right` in
     the group header, then by 225 px once the tags were made `Flexible` inside a
     `Row` — a `Row` gives its children unbounded width, so a row of chips cannot shrink
     and CLIPPING THE PAINT would have hidden the overflow from a person while still
     failing layout. The tags are now one ellipsised string and the branch chip is
     `Flexible`.
  2. Reading the PNG confirmed the layout: ten separate content bands, no overlap,
     27 px of margin on both sides. That is the check a widget assertion cannot make.
  The golden is proven non-vacuous: dropping the branch marker fails it with
  `3.49%, 12681px diff detected`.
  3. **It failed on Debian**, with `2.29%, 8298px diff detected`, because the two hosts
     rasterise text with different hinting. It is now `skip: !Platform.isMacOS` and says
     why: a golden shared across hosts is a gate that fails for a reason nobody is
     looking at. The layout is still held down on every host by the overflow lane, which
     asserts no exception rather than pixels.
- The panel is drawn against the app's own colours but inside a test harness, not inside
  the real shell with its top bar, tab strip and panels around it. A person's first look
  at the shipped screen is still owed.
