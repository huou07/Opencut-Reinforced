# The search where the library is

Occurred: 2026-11-27. Host: Debian, `x86_64`, `target/debug/or` for the CLI
measurements and a release-class debug build for the engines.

## The limitation this closed

`docs/features/media-library.md` declared it in writing, and the previous round's
evidence page ended on it: **no server-side search**. The panel loaded fifty items a
page and filtered the rows it had; `media.list` could page but not filter. So with 212
items a search answered for the fifty in hand, and the sentence that said so
(`No match among the 50 of 212 items loaded so far`) was an improvement in honesty,
not in capability — a person still had to load pages to search a library.

Two surfaces held one page each and each filtered its own. Neither could ever answer
"is there anything else", because the rows it did not load are rows it never receives.

## What shipped

The filter runs in the CORE, over every item, BEFORE the page is cut:

```rust
let needle = arguments.query.as_deref().unwrap_or_default();
let matched: Vec<&MediaItem> = self.project.media_items().iter()
    .filter(|item| crate::source_matches_query(item.source(), needle))
    .collect();
let total_count = matched.len();
```

The rule itself lives beside `source_file_name`, which the relink matcher already uses:

```rust
pub fn source_matches_query(source: &MediaSourceRef, needle: &str) -> bool {
    let needle = needle.trim();
    if needle.is_empty() { return true; }
    let Some(name) = source_file_name(source) else { return false; };
    let name = name.to_string_lossy().to_ascii_lowercase();
    name.contains(&needle.to_ascii_lowercase())
}
```

Three decisions, each load-bearing:

1. **`total_count` counts MATCHES.** It is the number a surface draws, and a count of
   rows seen would answer a question nobody asked.
2. **The field is `#[serde(default)] Option<String>` and is written only when there is
   a search.** The schema version stays 1: an absent optional field is an addition,
   not a break, and every other caller (import indexing, relink, the preview's media
   scan) sends byte-identical requests to the ones it always sent.
3. **Matching is on the file NAME, case-insensitively (ASCII).** A name is the only
   part every kind of source can answer for; a content URI has no name and therefore
   matches nothing rather than silently missing every search. ASCII folding is
   deliberate: `to_lowercase` on a Turkish dotless i would make the search behave
   differently on one host.

Surfaces: `or media list --query TEXT`, `ProjectHostHandle::list_media_page(.., query)`
and the panel's field (every keystroke, because a search a person must press Enter for
is not the same control as a filter that answers as they type).

## Two defects this increment found in itself

**The count line lied about what the number meant.** The filtered line read
`1 of 2 items` — the number beside it was the size of the LIBRARY while the search had
returned matches. After the filter moved into the core, one match out of a 120-item
library read `1 of 2 items`, which is a sentence about a library that no longer
describes what was searched. The line now reads `1 match`, and only the unfiltered view
speaks about a slice of everything.

**Clearing the field left the old answer on screen.** Setting a `TextEditingController`'s
text programmatically does not fire `onChanged`, so clearing emptied the field, the
local filter drew every loaded row, and the engine's page stayed the one it returned for
the search just erased. `clearSearch` now calls `onSearch?.call('')` itself.

A third finding was in the fake, not the product: the widget fake computed
`nextOffset` from the whole library rather than from the matches, so a filtered page
offered "Load more" for rows the search had excluded. Fixing the fake was necessary to
make the lane mean what it says — and it is the same mistake the panel made, one layer
down.

## The lanes, and what made each go red

| lane | what it pins | red proof |
|---|---|---|
| `crates/or_core/src/application/tests/media.rs::media_list_searches_the_whole_library_before_cutting_a_page` | two 1-row pages of a 3-item library, so the second match is one the caller could not have seen; case folding; a fragment; no match; absent filter; empty filter; the project unchanged | core ignores the filter → `both holidays match / left: 3 right: 2`; core filters the id → `left: 0 right: 2` |
| `crates/or_cli/tests/commands.rs::a_media_search_finds_a_source_beyond_the_first_page` | page two is the OTHER match; the empty search does not read as an empty library | `--query` dropped from the accepted flags → `unknown option: --query`; parsed then omitted from the request → `left: Number(3) right: 2`; the empty sentence folded into the empty library → `an empty search must not read as an empty library: No media items (0 total).` |
| `apps/or_app/test/widget_test.dart::a search reaches the engine and finds a row beyond the loaded page` | 120 rows with the only match at index 117, so a panel filtering what it had cannot pass | the shell never asks → `Expected: 'holiday' / Actual: ''`; the field never notifies → same |

The widget lane also asserts the REQUEST (`mediaListQueries.last == 'holiday'`), not
only the picture: a panel that filtered perfectly in memory and never asked would draw
the same list for a small fixture, and this defect only appears once the library is
longer than one page.

## What this does NOT establish

- **No index.** A ten-thousand-item library is filtered linearly on every keystroke.
  The list itself is cheap (`load_project_file` 11 ms at 5 003 items, measured last
  round), but the filter's cost per keystroke on a library that size has not been
  measured, and no debounce ships with the field.
- **No ranked or fuzzy search.** Substring only, on the name only. Searching by codec,
  duration or date is not built, and the metadata that would answer it is already
  stored.
- **One name rule for one purpose.** `source_matches_query` answers the library search;
  the relink matcher (`match_missing_source`) uses the same `source_file_name` but a
  stricter equality, deliberately, because a relink must not guess.
- **The preview's media scan is unfiltered and must stay so.** It builds the dimensions
  map every frame draws from; a filtered scan would drop the metadata for clips
  outside the search.
