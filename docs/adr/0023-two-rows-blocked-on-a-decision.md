# ADR 0023 — Two rows are BLOCKED, not missing

Status: accepted, partly superseded by ADR 0025
Date: 2026-11-29

## Context

`docs/reference/capability-matrix.md` classified two rows as **MISSING**: `Rive` and
`Plugin system (OpenFX/LV2/CLAP/VST3)`. A MISSING row is a promise that nothing in the
tree does the thing *yet*, which is a work item. Neither of these is a work item:

- **Rive** was declined in `docs/reference/technology-review.md`, twice and in writing.
  Decision 1 forbids an animation or 3D runtime in the Rust or Flutter process, and the
  table row is explicit: "Rive is still deferred: the C++ runtime would have to be
  owned." A Rive file is not a keyframe graph; importing one means either owning
  `rive-runtime` (a C++ build with its own toolchain on all three hosts) or adding a
  second browser sidecar whose output is a baked video — and OR already has that sidecar
  route for Lottie and glTF, so the incremental product value is one more file extension
  against a permanent build-and-licence cost.

- **A native plugin host** was declined in the security policy
  (`docs/archive/legacy/SECURITY_LICENSING.md`, "Declarative content and plugins"):
  "Future plugins require a sandbox and explicit capability permissions where practical.
  Do not trust community or native plugins with unrestricted access by default. Native
  and OpenFX compatibility requires a separate trust review." A host that loads an
  arbitrary `.ofx`/`.vst3`/`.clap` into the process is, by construction, the opposite of
  that sentence: the plugin runs with the editor's own privileges and can read the
  project, the person's files and their keychain. OR's whole boundary story — one Rust
  core, one validated command path, a local-only IPC server with no network listener —
  would be beside the point for code that does not cross the boundary at all.

The matrix has a class for this and neither row used it: **BLOCKED** — "needs a decision,
a licence or hardware the project cannot assume".

## Update — 2026-11-29, the owner decided both rows

The owner took both decisions the same day this ADR was written:

- **Rive** is IN SCOPE and ships through the OFFICIAL runtime as an optional companion.
  ADR 0025 supersedes the Rive half of this document: the runtime is MIT, it builds, and
  it draws a `.riv` headlessly. The matrix row moved from BLOCKED to PARTIAL because the
  capability now partly exists rather than waiting on a decision.
- **The plugin system** is OUT OF SCOPE for this mission. No plugin manager, no plugin
  API, no WASM sandbox, no native loader, no marketplace. The row stays **BLOCKED**, and
  the reason is now stronger than "needs a separate trust review": it is a scope decision,
  not a queue item. The architecture stays able to grow one later; nothing is built for a
  need that has not been stated.

## Decision

Row 129 (`Rive`) and row 141 (`Plugin system`) are reclassified **MISSING → BLOCKED**, and
each row's Where-column cites the document that declined it and names precisely what would
have to change for the row to reopen:

- Rive reopens if the runtime becomes a licence-clean Rust crate, or if a person asks for
  Rive import through the existing sidecar route as a *baked* import — which is a different
  feature from "Rive support" and would be scoped as such.
- The plugin row reopens if a sandbox exists that can host untrusted native code out of
  process with an explicit capability list. That is a product in itself, not a row.

Both rows keep their evidence: nothing in the tree did this before, and nothing does now.

## Consequences

- The tally moves two rows from MISSING to BLOCKED. **BLOCKED is not EXISTING_GOOD**: the
  capability still does not exist, and the tally line counts it separately so the number of
  working rows does not change.
- A future reader sees *why* the row is empty instead of assuming nobody got to it, which
  is the difference between a backlog item and a decision.
- The honest total is now: 100 working rows, 6 partial, 0 missing, 2 blocked.

## What this does NOT claim

It does not claim either capability is desirable to have forever, nor that the declines are
permanent. It claims only that the reason these rows are empty is a recorded decision rather
than unfinished work, and that the matrix should say so.
