# Undoing back to the saved picture is saved

Date: 2026-11-14
Host: macOS M5 (real app through `scripts/or_ui.py`, click-through not mocked)
Revision: `8630a8fe` before the fix, `e6d367f2` plus the fix

## What a person saw

Duplicate a clip, change their mind, press ⌘Z, and the top bar still reads
**`Undo dirty probe • Unsaved`**. Press ⌘S and it says `Saved` again — so the
only way to return to a saved project was to save it a second time. Closing the
project raised the "unsaved changes" question about changes that did not exist.

The screenshot after undo is `/tmp/or-undodirty/artifacts/shot-after-undo-23.png`
(before the fix) and `/tmp/or-undodirty2/artifacts/shot-after-undo-23.png` (after).

## Root cause

`ProjectFileSession::is_dirty` compared whole documents:

```rust
self.session.project() != &self.last_saved_project
```

`ProjectDocument` derives `PartialEq` over `id`, `revision`, `name`, `media` and
`timeline` (`crates/or_core/src/project_document.rs:21-27`), and `revision` is a
counter that every command and every undo increments
(`crates/or_core/src/application/history.rs`, `apply_history`). After one edit and
one undo the content is exactly the file's, but the revision is two higher, so the
comparison is permanently unequal. The same comparison decided three things:

| Site | Question it answered |
|---|---|
| `project_file_session.rs:162` | does the top bar say Unsaved |
| `project_file_session.rs:172` | does autosave have anything to write |
| `app_shell.dart:2811`, `:3331` | may the project close without asking |

## The fix

New `fn holds_same_content(left, right) -> bool` in
`crates/or_core/src/project_file_session.rs` compares `id`, `name`,
`media_items()` and `timeline()` — everything the file stores except the
revision counter. `is_dirty` and the autosave early-out both use it. Nothing else
changed: save still writes the whole document including its current revision, and
the exact-base check against disk (`save`, `:309`) still compares whole documents,
because there the question is genuinely whether the bytes on disk are the ones this
session loaded.

## Tests

- `crates/or_core/src/project_file_session.rs::undoing_back_to_the_saved_content_is_not_unsaved_work`
  — rename, assert dirty, undo, assert the file matches the original, assert not
  dirty, assert `autosave_checkpoint()` returns `false`. **Proven red** by
  restoring the whole-document comparison (`assertion failed:
  !session.is_dirty()`), green with it.
- `crates/or_cli/tests/semantic_cli.rs::attached_media_commands_share_history_and_wait_for_explicit_save`
  now asserts the rule at each step over IPC: add → dirty; remove the only item →
  not dirty (the library is back to what the file holds); undo → dirty; redo →
  not dirty; undo → dirty. It failed against the old comparison with
  `assertion failed: host.is_dirty().unwrap()` at the remove step.
- `scripts/ui_scenarios/undo-to-saved.json` (35 steps, `hosts` unset so it runs
  everywhere): save → duplicate → the top bar says `Unsaved` → ⌘Z → the top bar
  says `Saved` and not `Unsaved` → no `.or-recovery` sidecar in the project
  directory → close the project → no "Save changes?" question.
  **Proven red against the old comparison** at step 22 (`wait "Saved" timeout`).

## Limits

- The journey proves the two states a person meets; it does not enumerate every
  document field. The unit test covers the rule directly, and
  `holds_same_content` names every field the file stores, so a new field added to
  `ProjectDocument` must be added there — that is the one maintenance risk and it
  is a compile-visible omission only if the field is added to the comparison by
  hand.
- The rule deliberately ignores the revision, so two sessions at different
  revisions report the same dirty state. That is intended: the file is chosen by
  path, not by revision.
