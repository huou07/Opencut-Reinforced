# Round 23 status: the matrix against the tree

Date: 2026-11-16
Revision: `8bdf460a`

## What this round did

1. **Re-read the capability matrix against the tree.** Five rows still said
   **MISSING** for work that had shipped: effect favourites and recents, the
   colour-grading workspace (wheels, scopes, the curve graph), the effect browser
   and the effect-stack reorder/remove. A duplicate row also contradicted the
   preset row three lines above it — *transition* presets are what is missing,
   *effect* presets are not.

   One correction of substance came out of the re-read: reorder is **arrow
   buttons, not drag**, because a stack row is keyed by its effect kind code and a
   drag would have to disambiguate two rows of one kind. The matrix now says that,
   and says copy/paste of a stack is not implemented (saving a look and applying
   it is the reachable form). The "What is deliberately not claimed" note now
   records that re-reading the table is part of every round — the table went stale
   because nothing re-read it.

2. **Closed a data-trust defect the typed-effect-graph gap exposed.** A project
   naming an effect, track kind or font family this build has no variant for
   answered only "project schema version 11 data is invalid" — the same sentence a
   truncated file produces — while `serde_json` had already produced the value, the
   expected set and the byte position. `ProjectCodecError::UnknownNamedValue`
   carries it, classified for unknown *variants* only, because an unknown field is a
   damaged file rather than a newer writer. Evidence:
   `docs/evidence/2026-11-16/unknown-values-are-named.md`.

## Where the matrix stands

| Section | EXISTING_GOOD | PARTIAL | MISSING |
|---|---|---|---|
| Timeline and project | 6 | — | nested sequences, track-level effects, group/link A/V |
| Compositing and transform | 8 | — | corner pin, tracking/stabilization, motion blur |
| Effects and colour | 12 | — | glow/grain, stylize, blur variants, a typed graph |
| Transitions | 1 | 1 (families) | — |
| Audio | 4 | 1 (graph) | buses/routing, time-based effects, automation, loudness meter, asset browser |
| Code-to-video | 4 | 1 (adapters) | linked composition, Rive, user shaders |
| Assets and plugins | 1 | — | creative library, plugin host |
| Performance and architecture | 5 | — | GPU effect path, dirty regions, a render-plan compiler |

## Gates at this revision

| Gate | macOS | Debian | Windows |
|---|---|---|---|
| `cargo test --workspace` | **1 222 passed / 0 failed / 35 ignored** | run this round for `or_core` | — |
| `flutter analyze` | clean | clean | clean |
| `flutter test` | 675 | — | — |
| `check-repo.sh` | PASS (1 262 files) | — | — |
| `cargo fmt --check` | clean | — | — |
| `clippy -D warnings` | 0 errors | — | — |

## What is next, in the matrix's own order

The priorities table says #1 is the typed effect graph with scope and versioning.
Adjustment layers gave it the first real scope (`clip` vs `backdrop`) and a closed
set gave it the first real migration problem, which is now diagnosed rather than
silent. What is still missing is a **version stamp on a clip's effect stack** so a
project written by a newer build is recognised before its values are parsed, rather
than after the parse fails.

Then: audio buses and time-based effects, code-to-video adapters with linked
composition, the creative asset library with licences, and the GPU effect path with
a measured before/after.

No push, PR, tag or release.
