# A licence the snapshot did not know

**Date:** 2026-12-03

## What the macOS build said

```
native bridge diagnostics match the CLI snapshot
  Expected: {name, version, core_api_version, license: 'GPL-3.0-or-later'}
  Actual:   {name, version, core_api_version}
  Which: has different length and is missing map key 'license'
```

The lane compares what the Flutter bridge answers against what `or version --json` answers,
field by field. The two were consistent on `2026-12-02` when the licence key was added to
`or_core::AppInfo` — and inconsistent by 2026-12-03 in exactly one direction: the CLI
emitted `license`, the lane's **expected** map was built from a hard-coded list that did not
include it.

## Why it surfaced here and not before

The three native desktop jobs are skipped on pull requests by default; this branch turned
them on. macOS runs the integration test that does the comparison. The Linux and Windows
jobs run unit lanes only.

## The fix

The lane's expected map now includes `appInfo.license`. That is the right shape for this
lane — it is a **contract test** between two doors into one build, so every field the
snapshot carries must be named, and naming them by hand is what makes an added field
visible.

## Not claimed

That this could not happen again. Adding a sixth field to `AppInfo` will fail this lane on
macOS only, in a job that runs only when the matrix is enabled. A cheaper guard would compare
the two maps wholesale instead of field by field — that is a stronger test and a different
one (it would also fail on ORDER), and it is recorded here rather than changed in a fix
commit that is about a missing key.
