# Round six: what a person reaches for, and the harness that could not travel

Last reviewed: 2026-11-16
Revision: `5b85257d`

## Closed this round

| # | Defect or gap | Class | How it was found |
|---|---|---|---|
| 1 | Debian `blend_modes` crashed with SIGSEGV roughly one run in ten | test infrastructure | the full gate failed twice at two revisions |
| 2 | `scroll_until` gave up after a fixed drag budget, silently breaking `effect-reset` once later slices grew the inspector | harness | a journey that had passed stopped passing |
| 3 | `tone-curve` typed into a field a later slice had pushed out of the built rows | harness | the Windows run of a pre-existing journey |
| 4 | A `file:` URI whose path this host could not convert was reported **available**, so a project made on macOS lost its missing-media warning on Windows | product, data trust | `missing-media.json` passing on macOS and failing on Windows |
| 5 | The effect library could find and apply but could not learn | capability gap | §7 of the mission brief |

## The one that mattered

**Defect 4** was the only product defect of the five, and it was invisible on the
host it was written on. `source_available` computed

```rust
item.source().to_file_path().map(|path| path.exists()).unwrap_or(true)
```

where the `unwrap_or(true)` was meant for an Android content URI — a source this
host genuinely cannot look up. Because it was written on the **conversion** rather
than on the **kind**, every failed conversion borrowed the excuse. A project made on
macOS records `file:///private/tmp/clip.mp4`; Windows refuses to turn that into a
path without a drive letter; the deleted file was reported available and the
library drew nothing. macOS drew the badge. Same project, two hosts, and the wrong
answer was the quiet one — the person would have learned about the missing media at
export time, from a decoder error that names neither the file nor the fix.

The excuse now follows the source kind: a `file:` URI is always checkable, and an
unresolvable one is missing.

## The harness change worth keeping

`scroll_until` used to drag a list a fixed number of times. `effect-reset` asked for
16 × 260 px = 4 160 px of travel against an 11 152 px list, so once the colour
wheels, the tone curves and the key grew **above** the effects section, the
brightness field moved out of reach and the scenario could no longer get there. Two
measurements shaped the fix: a pointer drag is swallowed by a pointer-capturing
patch (a curve graph, a wheel pad), and the content height grows as rows
materialise (3 561.9 px, then 11 152.7 px). The op now travels by scroll position
and stops when the target exists or a jump moves nothing — an honest failure naming
the selector, never a timeout.

## Capability added

Effect **favourites** and **recents** (§7): two lists with deliberately different
rules — stars never reorder because a list that reorders itself is a list you cannot
learn, recents are newest-first, unique and capped, and a use is recorded only after
the apply succeeded. An id the catalogue no longer holds is dropped on read; a
broken history file is an empty history that is still writable. Two widget keys,
because a shortcut tile and the catalogue tile are two widgets.

## Gates at `5b85257d`

| host | Rust | failed | ignored | Flutter |
|---|---|---|---|---|
| macOS | **1 197** | 0 | 33 | **666** |
| Debian | **1 196** | 0 | 33 | 661 + 5 skipped |
| Windows | **1 176** | 0 | 33 | 660 + 6 skipped |

`check-repo.sh` PASS (1 237 tracked files); `cargo fmt --check` clean; `flutter
analyze` clean on all three; clippy clean on the touched crates.

## Journeys verified on all three hosts

`scopes-panel`, `curve-editor`, `effect-reset`, `tone-curve`, `lut-look`,
`colour-wheels`, `track-mixer`, `chroma-key`, `blend-mode`, `mask-shape`,
`missing-media`, `effect-library`, `effect-preset`, `export-cancel`,
`effect-favourites` — **PASS** on macOS, Debian and Windows, in interactive desktop
sessions on macOS and Windows.

## A note on the build directory

Two `cargo test` failures in this round were **not** code: a `kill -9` of a running
build corrupted `target/debug/incremental`, and later a stale fingerprint claimed a
dependency was built whose rlib was gone. Both cleared with `cargo clean` and a
single clean run — 1 197 passed. Recorded because a red gate that is not a defect
still costs a person an hour if it is not written down.

## Still open

Preset favourites are done but the **asset library**, **adjustment layers with real
track scope**, **nested sequences**, **audio buses and metering**, **code-to-video
engine adapters with linked composition**, the **BeautifulRust ten-domain review**
and a **release-build benchmark table on all three hosts** remain. No push, PR, tag
or release.
