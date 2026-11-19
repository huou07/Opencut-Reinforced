# Tab groups: a label, not a container

Date: 2026-11-19. Host: macOS (Apple M5). Revision: the tab-groups slice.

## The gap this closes

The capability matrix listed "tab groups in the strip" as the first thing still missing
from the multi-project workspace: the session model had tabs, the strip drew them, and
thirty open projects were one undifferentiated row. Everything else in that row —
tabs, restore, playhead, groups in the MANIFEST — already shipped.

## The decision that shapes the whole slice

A group is a **label on a tab**, not a container of tabs.

A container would have to own an order inside itself, so collapsing it would have to
remember where its tabs sat among the ungrouped ones; and deleting it would have to
decide what happens to the tabs inside. As a label:

- collapsing changes only what is DRAWN — nothing closes, nothing reorders;
- **deleting a group cannot close a tab.** The tabs become ungrouped, which is the only
  outcome that cannot lose somebody's unsaved work.

That second property is the one the lanes exist for. It is asserted three times, in
three places, because it is the promise the control's own tooltip makes: *"Delete
Episode 01 (its tabs stay open)"*.

## Model (`crates/or_core/src/workspace_session.rs`)

`SessionTabGroup { id, name, collapsed }`, `SessionTab.group: Option<String>`,
`WorkspaceSession.groups: Vec<SessionTabGroup>`.

- **The id is minted, not derived from the name.** Renaming a group is normal, and a tab
  that stored the old NAME would be stranded by the rename. `rename_group` keeps every
  tab pointing at it; that is a lane.
- `create_group` refuses a blank name and a name longer than `MAX_GROUP_NAME_BYTES` (48),
  and refuses to pass `MAX_SESSION_GROUPS` (32) rather than silently dropping the request.
- `delete_group` removes the group and clears every tab's reference to it, and
  **touches no tab otherwise**.
- `restore_group(id, name, collapsed)` exists for the SAVE path only. The bridge rebuilds
  a stored session through the model's own methods rather than writing JSON, and
  `create_group` mints a new id — so a save would have replaced the group with a
  different group on every write. Proven red: swapping `restore_group` for
  `create_group` in the bridge fails two lanes with
  `the session is not usable: that group does not exist`.
- `validate()` refuses two groups sharing an id, and **refuses a tab naming a group that
  is not in the file**. Repairing it silently would be a file edit the person did not
  make; leaving it would draw a heading with no control that can remove it.

### The compatible addition

`groups` and `group` are `#[serde(default, skip_serializing_if = ...)]`, and the schema
number does **not** move. A file written before groups existed opens unchanged, and
re-writing it emits neither key. A lane asserts exactly that by stripping both keys from
an encoded session and then checking the re-encoded bytes carry no `groups` key at all —
because an older build's `deny_unknown_fields` would refuse the whole file.

## The strip (`apps/or_app/lib/shell/project_tab_strip.dart`)

The strip stopped being a list of tabs and became a list of ENTRIES: a heading, or a tab.
That was forced by a defect this slice's own lane found — the first version drew a
heading only in front of the first drawn tab of a group, so **collapsing a group made its
heading disappear with it**, leaving no control that could expand it again. Collapsing
would have been a one-way action. Proven red by skipping the heading when the group is
collapsed.

The drag handler translates an entry slot into a tab slot: a heading occupies an entry
but no tab, and the model orders TABS. With no groups the two lists are the same and the
translation is the identity, which is why the existing drag lane still passes.

Controls, each absent rather than inert when the shell cannot apply it:

- `project-group-toggle-<id>` — the chevron, whose tooltip says **hide**, not close;
- `project-group-delete-<id>` — whose tooltip is the promise;
- `project-tab-new-group` — absent when there is nothing to group;
- `project-tab-group-<tab>` — offered only when a group exists, and it reports the way
  OUT (null) for a tab that is already in one. A control that can only ever add is not a
  control.

`AppShell._createTabGroup` asks for a name in a dialog and puts the tab in front into the
new group immediately: a group created next to the tabs it was made for, holding nothing,
is a heading the person then has to fill by hand.

## The CLI

`or workspace session show | group-create | group-rename | group-collapse | group-assign
| group-delete`, in the dispatch table, `is_semantic_command` and the usage block.

`group-delete` answers with `open_before` and `open_after` so a caller can SEE the
promise kept rather than infer it.

**A FLAG-LIST DEFECT THE REAL VERB FOUND**: `group-assign --leave` still demanded `--id`,
because the id was read before the `--leave` check. The way out of a group was asking for
the name of the thing being left. Fixed so `--id` is required only when joining; proven
red by restoring the unconditional read. This is the fourth time in this mission that
`Options::parse`'s split between value flags and boolean flags produced a verb that
advertised something it could not do.

## Proof

- `crates/or_core/src/workspace_session.rs`, `mod tab_group_tests` (8) and
  `mod group_restore_tests` (2).
- `crates/or_app_bridge/src/api/workspace_session.rs`, `mod group_bridge_tests` (4).
- `crates/or_cli/tests/commands.rs`: two lanes, driving the REAL binary.
- `apps/or_app/test/project_tab_groups_test.dart` (10),
  `apps/or_app/test/project_tab_strip_test.dart` (+9 in this slice),
  `apps/or_app/test/session_restore_test.dart` (+4).

**Proven red**: deleting a group closes its tabs (`deleting a group must not close a tab`,
`left: 0 right: 2` and `Expected: <3> Actual: <1>`); dropping the dangling-group check
(`a tab naming a group that is not in the file must be refused`); minting a new group id
on save (two bridge lanes); a collapsed group's heading not drawn; the assign control
shown with no groups to join; the assign control that can only add; remembering a group
whose every tab was skipped (`Expected: empty`); `--id` demanded unconditionally.

## What this is not

- No nesting: a group holds tabs, and a group cannot hold a group.
- No colour or ordering control beyond position: a group's tabs are contiguous because
  the person put them there, and assigning a tab does not MOVE it.
- No drag BETWEEN groups: dragging changes position, and putting a tab in a group is the
  folder control. A drag that also reassigned would make one gesture do two things.
- The manifest's own `Workspace.groups` (a folder of projects on disk) is a DIFFERENT
  thing from these strip groups (a label on an open tab). The CLI keeps them apart:
  `workspace group` edits the folder layout, `workspace session group-create` edits the
  window.
- No per-group activity: a collapsed group does not summarise what its hidden tabs are
  doing, so an export running inside one is invisible until it is expanded.
