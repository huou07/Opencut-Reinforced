# Round 24 status: the schema version now identifies a build

Date: 2026-11-17
Revision: `925db2e8`

## What this round closed

**A project saved by today's build was reported as damaged by an older one.**
`CURRENT_PROJECT_SCHEMA_VERSION` had been 11 since `c7870902` while the compositing
and grading rounds added 49 public fields to the clip model. Each is
`serde(default)`, so older projects open — but `VisualSettings` is
`deny_unknown_fields`, so an older build refuses a newer file and answers
"project schema version 11 data is invalid": a false diagnosis of damage rather
than a true one of age.

Version 12 makes the same file read "project schema version 12 is not supported".
`ProjectFileV12` exists beside `ProjectFileV11` and reuses its payload, because
every added field is `serde(default)`; the version identifies **which build wrote
the file**, not a distinct structure. `docs/architecture/project-format.md` now
states the rule instead of leaving it implied: the version must move whenever an
added field would make an older build refuse the file.

Evidence: `docs/evidence/2026-11-16/schema-version-discipline.md`.

## Two defects in that fix, both caught by lanes

1. `unknown_name_from_v12` fell back to `InvalidV11Data`, so a **version 12** file
   with a damaged field was reported against version 11. The fallback is now a
   parameter — it is not a constant, which the first version assumed. Lane
   `a_version_twelve_file_never_reports_itself_as_version_eleven`, proven red by
   restoring the v11 fallback.
2. A find/replace over a 450-line test region changed lanes whose fixtures build a
   **v11** envelope deliberately. Those lanes were right and the patch was wrong.

## Recorded, not fixed — and this is the larger find

`TimelineClipV6.settings` is typed as the **domain** `ClipSettings`:

```rust
struct TimelineClipV6 {
    id: ClipId,
    settings: ClipSettings,   // the live type, not a versioned mirror
    …
}
```

Every earlier version has its own payload types so a shape can change without
breaking old files — except clip settings. So "version 11" never identified a
settings shape; the codec reads whatever `ClipSettings` is today. A field renamed
or removed would break every stored project with **no migration path**, and no
envelope number can help because there is no older type to migrate from.

That is the real content of matrix priority #1 ("typed effect graph with scope and
versioning"): the graph needs a pinned, versioned representation in the codec, not
only a number on the envelope. It needs one pinned settings mirror per version plus
a migration for each — the shape the other payload types already use — so it is a
design change rather than an edit.

## Gates at this revision

| Gate | macOS | Debian | Windows |
|---|---|---|---|
| `cargo test --workspace` | **1 223 passed / 0 failed / 35 ignored** | `or_core` 521 and `semantic_cli` 54, both 0 failed | **1 202 passed / 0 failed / 35 ignored**, log's first line `925db2e8` |
| `flutter analyze` | clean | clean | clean |
| `flutter test` | 675 | — | — |
| `check-repo.sh` | PASS (1 265 files) | — | — |
| `cargo fmt --check` | clean | — | — |
| `clippy -D warnings` | 0 errors | — | — |

**A gate is only evidence for the commit its log names.** The first Windows run of
this round reported `passed=1201 failed=0 ignored=35` while the host was still at
`09139127`; its first log line said so, and the result was discarded. The task was
then found missing (`ERROR: The system cannot find the file specified`) and had to
be recreated before the host could be measured at all — a scheduler that silently
loses a task is not the same failure as a gate that fails, and it looks like
silence either way.

No push, PR, tag or release.
