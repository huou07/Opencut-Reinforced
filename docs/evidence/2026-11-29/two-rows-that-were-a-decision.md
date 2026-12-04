# Two rows that were a decision, not a gap

Date: 2026-11-29

Increment: `docs/reference/capability-matrix.md` rows 129 (Rive) and 141 (Plugin system),
reclassified **MISSING → BLOCKED** by ADR 0023.

## What was wrong with the classification

A MISSING row means "nothing in the tree does this **yet**" — a work item. Both of these
had already been declined, in writing, in two different documents, and neither row said so:

| row | declined in | the sentence |
|---|---|---|
| Rive | `docs/reference/technology-review.md` | "Rive is still deferred: the C++ runtime would have to be owned." |
| Plugin system | `docs/archive/legacy/SECURITY_LICENSING.md`, "Declarative content and plugins" | "Native and OpenFX compatibility requires a separate trust review." |

The matrix has a class for exactly this and neither row used it: **BLOCKED** — "needs a
decision, a licence or hardware the project cannot assume".

## Why the reasons hold

**Rive.** A Rive file is not a keyframe graph, so importing one is a choice between owning
`rive-runtime` — a C++ build with its own toolchain on Debian, macOS and Windows — or a
second browser sidecar whose output is a baked video. OR already has the sidecar route for
Lottie and glTF, so the incremental product value is one more file extension against a
permanent build-and-licence cost. Note that the Lottie row went the OTHER way this week
(row 128, ADR 0020): a document became *editable* geometry rather than a video, which is
what "Rive support" would have to mean to be worth the runtime.

**The plugin host.** A host that loads an arbitrary `.ofx`/`.vst3`/`.clap` into the
process runs it with the editor's own privileges. It can read the project, the person's
files and their keychain, and it never crosses OR's validated command boundary — which
makes the boundary story beside the point for the code in question. The security policy
asks for "a sandbox and explicit capability permissions"; an in-process native plugin is
the opposite of that sentence.

## What changed

- Two rows, both now naming the document that declined them and the exact condition that
  would reopen them (a licence-clean Rust runtime, or a *baked* Rive import scoped as its
  own feature; an out-of-process sandbox with a capability list).
- Tally: **100 EXISTING_GOOD, 6 PARTIAL, 0 MISSING, 2 BLOCKED** of 108 rows. BLOCKED is
  counted separately on purpose — the capability still does not exist, so folding it into
  the working count would be the one dishonest thing this page could do.

## What this does NOT claim

It does not claim either capability is undesirable forever, nor that a person may not want
them. It claims only that the rows are empty because of a decision, and that a reader
should be able to see which.
