# What a workspace has open is not what a workspace contains

Part B asks for tabs, restore-on-relaunch, and a session model where switching
tabs preserves playhead, selection, zoom and unsaved changes. The manifest from
`b99cc241` records what a workspace **contains** and says so in its own doc
comment: "Open tabs, selection, playhead and unsaved state are runtime and never
stored here; restoring them is a separate concern that reads this manifest."

That concern did not exist. It does now, in `crates/or_core/src/workspace_session.rs`.

## Why a second file rather than a field

Three reasons, and each is a defect the other choice would cause:

- **A tab is not content.** A manifest that stored tabs would make closing a tab
  look like an edit to a shared file, so closing a tab on one machine would
  rewrite the workspace a colleague opens.
- **Two windows.** The manifest is portable; the session is machine-local. Two OR
  windows on one workspace would fight over a shared tab list, and one of them
  would lose.
- **A backup should not carry them.** Restoring someone else's open tabs — with
  their `selected_clip` and playhead — is not what a project backup means.

So: `workspace.json` stays relative-path and portable, and `session.json` is
absolute-path and local. `session.json` lives where the caller puts it, which is
the platform application-data directory rather than the project folder.

## What the model guarantees

`WorkspaceSession { workspace, tabs, active }`, with
`SessionTab { project, path, view }` and
`TabViewState { playhead, selected_clip, selected_track, scroll_pixels, zoom_per_mille }`.

| rule | why |
|---|---|
| a project is never open in two tabs | two tabs on one file each hold their own document, and the second save silently discards the first tab's work. Opening an already-open project reuses its tab and brings it forward |
| closing the active tab activates its right neighbour, or its left when it was last | what every tab strip does; the alternative is a window with no front tab and no error |
| a drag does not change which tab is in front | reordering is a spatial decision, not a focus decision |
| an active project that is not open is refused | that state paints an empty editor and reports nothing |
| a playhead needs a positive denominator | `5/0` is not a time; a restored tab built from it would panic or silently sit at zero |
| at most 64 tabs, session file at most 256 KiB | each tab is a live project with decoders and caches; the file bound stops a damaged file asking for memory before the tab bound is reached |
| an untouched tab stores no view | a session file stays small and its diff shows only what a person changed |
| a newer schema is refused with its version named | starting empty would look like the person's tabs vanished |

`validate()` runs on **both** encode and decode, so a hand-edited duplicate is
refused at open rather than producing a window that half-restores.

`load_session` treats a **missing** file as an empty session — that is the first
launch — and a **present but broken** file as an error, because silently starting
empty is the failure a person would describe as "my tabs disappeared".

## Thirteen lanes, four mutants

Proven red by breaking the implementation on purpose:

| mutation | lane | output |
|---|---|---|
| `open` stops reusing an existing tab | `a_project_is_never_open_in_two_tabs` | `left: 3, right: 2` — three tabs for two projects |
| `close` no longer moves the active tab | `closing_the_active_tab_activates_its_neighbour` | the active id stayed on the closed tab's neighbour-of-nothing |
| `validate` drops the playhead check | (see below) | — |
| `validate` drops the whole-view check | `a_hand_edited_file_cannot_smuggle_a_bad_playhead_past_validation` | `must be refused at encode` with the encoded bytes as the diff |

The third row is the interesting one. `set_view` already refuses a zero
denominator, so **every route into a session went through that check** and deleting
`validate`'s own copy left all twelve lanes green. The check was unreachable from
the API — reachable only from a hand-edited file, which is exactly the case it
exists for. The lane that now covers it builds the bad state directly and also
feeds the same bytes to `decode`, so both halves are held.

That is the fourth time this mission has found a check that could not fail
(`2aecb8a4`'s directory assertion, three sentinels in `a7fc1b00`'s help lane). The
pattern is consistent enough to name: a guard placed where the *constructor*
already guards is a guard nothing tests.

## What this is not

- **Not wired into the app shell yet.** `_activeSession` in
  `apps/or_app/lib/shell/app_shell.dart` is a single nullable session referenced
  115 times, and the shell keeps one editor. The core model is ready and tested;
  the Flutter half — a tab strip, a per-tab session, and restore on launch — is
  the remaining GUI work the matrix calls out. Claiming the workspace is done
  would be claiming 115 call sites were migrated.
- **No unsaved-changes prompt per tab.** `ProjectFileSession::is_dirty` already
  answers per project, but nothing asks it about a tab being closed, because there
  are no tabs in the shell yet.
