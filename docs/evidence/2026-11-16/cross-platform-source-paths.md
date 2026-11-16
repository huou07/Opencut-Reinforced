# A file URI that resolved on the machine that wrote it

Last reviewed: 2026-11-16

## The symptom, and which one it really was

`scripts/ui_scenarios/missing-media.json` passes on macOS and failed on Windows:

```
step 5 (expect) not_found: {'key_regex': '^media-missing-.*$'}
  - no widget matched {key_regex: ^media-missing-.*$}
```

The obvious reading — "the Windows GUI is different" — is wrong. The badge was
absent because the **project reported its deleted source as available**.

## Root cause

`crates/or_app_bridge/src/api/project.rs` computed the flag like this:

```rust
// A file URI resolves to a path; anything else (a stream, an Android
// content URI) is not something this host can check, so it is reported
// available rather than falsely missing.
source_available: item.source().to_file_path().map(|path| path.exists()).unwrap_or(true),
```

`unwrap_or(true)` was meant for the Android content-URI case, and the comment says
so. But it is written on the **conversion**, not on the **kind**, so every failed
conversion borrows the same excuse.

The fixture is a real project whose media was deleted, and its media records
`file:///private/tmp/missui-media/clip.mp4` — a path a macOS user would have. On
Windows, `url::Url::to_file_path()` refuses a `file:` URI whose path does not begin
with a drive letter, so the conversion fails, `unwrap_or(true)` answers
**available**, and the library draws nothing. On macOS the conversion succeeds,
`path.exists()` answers false, and the badge appears.

So the same project file gave two different answers on two hosts, and the wrong one
was silent. A person opening that project on Windows would have learned about the
missing media at export time, from a decoder error that names neither the file nor
the fix — which is the exact failure R19 exists to prevent.

## The fix

The excuse moved from the conversion to the kind:

```rust
fn source_is_available(source: &or_core::MediaSourceRef) -> bool {
    match source {
        or_core::MediaSourceRef::FileUri { .. } => source
            .to_file_path()
            .map(|path| path.exists())
            // A `file:` URI that this platform cannot parse as a path is still a
            // file this host cannot see, and saying so is the honest answer.
            .unwrap_or(false),
        or_core::MediaSourceRef::AndroidSafDocumentUri { .. } => true,
    }
}
```

A `file:` URI names a file, so it is always checkable and an unresolvable one is
missing. A content URI names a document this host has no way to look up, so it is
excused — the case the old comment was protecting.

## Why the unit test cannot reproduce the Windows half

`or_core::MediaSourceUri::parse` already refuses a `file:` URI whose path does not
start with `/` or whose host is not empty/`localhost`, so on any host every
*accepted* URI yields a path and the old code only ever saw real paths. The Windows
failure is a refusal at the **conversion** step, one layer lower, which this host
cannot construct. Writing a test that claims to cover it would be a test of a
condition that cannot arise here.

What the unit tests do pin, on every platform:

- `a_file_uri_for_a_missing_file_is_missing_on_every_platform` — a deleted file and
  a never-existing file both report missing.
- `a_source_this_host_cannot_inspect_is_not_called_missing` — a `content://` URI
  still reports available, so the Android path is not broken by the change.

The Windows half is pinned where it actually happens: `missing-media.json`, which
failed there before this change (`step 5 not_found`) and reports
`RESULT: OR_UI=PASS` with all nine steps after it, on the synced revision
`a63d03be`.

## Verification

| host | before | after |
|---|---|---|
| macOS (`/tmp/ui-ev-mm2`) | PASS | **PASS** |
| Windows (`C:\Users\hp\ui-ev-missing-media`) | FAIL `step 5 not_found` | **PASS**, 9 steps, `exit=0` |
| unit tests (`or_app_bridge --lib`) | — | 108 passed / 0 failed / 12 ignored |
| `cargo clippy -p or_app_bridge --all-targets -D warnings` | — | clean |

## The lesson

A fallback written on an **operation** silently extends its excuse to every case
that operation can fail for. Written on the **kind**, it excuses exactly the cases
that were named. This one cost a platform difference that looked like a UI bug and
was a data-trust bug: the product knew the file was gone and told the user it was
fine.
