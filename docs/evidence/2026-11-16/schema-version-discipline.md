# A version that stopped identifying anything

Date: 2026-11-16
Found while working on the typed-effect-graph gap (matrix priority #1).

## What the envelope promised and what it delivered

`docs/architecture/project-format.md` said the `schema_version` is the "document
layout version", that an unknown future version "is rejected rather than guessed
at, because silently misreading a project risks data loss", and that
`CURRENT_PROJECT_SCHEMA_VERSION` is authoritative.

The constant had been **11** since `c7870902`. Since then the compositing and
grading rounds added **49 public fields** to the clip model:

```
blend, mask, chroma_key, curves, wheels, lut, adjustment,
plus the effect variants, the mask and chroma-key sub-structs,
the colour-wheel sub-structs and the curve sub-structs
```

Every one of them carries `#[serde(default, skip_serializing_if = …)]`, so older
projects still open — which is why nobody noticed. But `VisualSettings` is
annotated `#[serde(deny_unknown_fields)]`, so the reverse is not true.

Measured on the real build at `09139127`: a project saved after setting
`--adjustment true --blend multiply --mask ellipse --curve-master … --wheel-highlights …`
writes

```
stored fields: ['adjustment', 'audio', 'blend', 'crop', 'curves', 'effects',
                'mask', 'opacity', 'transform', 'transition_in',
                'transition_out', 'wheels']
schema_version: 11
```

A build from before the compositing rounds parses that with `deny_unknown_fields`,
refuses it, and reports **"project schema version 11 data is invalid"** — the same
sentence a truncated file produces. The person is told their file is damaged when
in fact their build is older.

There is a precedent in the repository that says exactly this is wrong:
`6dcbb0f8` *"fix(core): make the noise reduction field a schema version, not a
silent format change"* moved 9 → 10 for adding one field. The rule was known and
the compositing rounds did not follow it.

## The fix

`CURRENT_PROJECT_SCHEMA_VERSION` is now **12**. A `ProjectFileV12` envelope exists
beside `ProjectFileV11`, `from_v12` delegates to the same migration because the
payload is unchanged, and the decode dispatch has a `12 =>` arm.

The behaviour that changes is the message a too-old build gives:

| File | Older build says |
|---|---|
| v11 with new fields, read by a pre-compositing build | `project schema version 11 data is invalid` |
| v12 with new fields, read by the same build | `project schema version 12 is not supported` |

The second is true and tells the person to open it in a newer OR. The first is a
false diagnosis.

`docs/architecture/project-format.md` now states the rule rather than leaving it
implied: **the version must move whenever an added field would make an older build
refuse the file**, and the version identifies which build wrote the file rather
than a different structure to migrate between.

## Two defects in this fix, both caught by lanes

1. **The version 12 path fell back to `InvalidV11Data`.** `unknown_name_from_v12`
   was written as `Self::unknown_name_from_v11(error)`, so a **version 12** file
   with a damaged field was reported as "schema version **11** data is invalid".
   Replaced by `fn unknown_name(error, fallback: Self)` taking the fallback as a
   parameter — it is not a constant, which is what the first version assumed.
   Lane `a_version_twelve_file_never_reports_itself_as_version_eleven`, **proven
   red** by restoring the v11 fallback: `a damaged version 12 file must not be
   reported against version 11`.
2. **A too-broad find/replace in the tests.** Patching every
   `Err(ProjectCodecError::InvalidV11Data)` in a 450-line region to
   `InvalidV12Data` also changed lanes whose fixtures build a **v11** envelope
   deliberately. Those lanes were right and the patch was wrong; they were restored
   to expecting the version their fixture actually claims.

## What is still wrong, and is bigger than the version number

`TimelineClipV6.settings` is typed as the **domain** `ClipSettings`, not a pinned
snapshot:

```rust
struct TimelineClipV6 {
    id: ClipId,
    settings: ClipSettings,   // the live type, not a versioned mirror
    …
}
```

Every earlier version has its own payload types precisely so a shape can change
without breaking old files — except this one. The consequence is that "version 11"
never identified a settings shape at all: the codec reads whatever `ClipSettings`
is today. A field **renamed** or **removed** would therefore break every stored
project with no migration path, and no schema number can help, because there is no
older type to migrate *from*.

That is the real content of matrix priority #1 ("typed effect graph with scope and
versioning"): the effect graph needs a pinned, versioned representation in the
codec, not only a version number on the envelope. Recorded here rather than fixed,
because it is a design change that needs a pinned settings mirror per version and
a migration for each — the shape the other payload types already use.

## Limits

- Only macOS ran the full suite this round; Debian and Windows were synced and
  their `or_core` lane run separately.
- No real v11-era build was built to observe the old message empirically; the
  message is read from the `Display` implementation of the variant that arm
  returns, which is what such a build would print.
