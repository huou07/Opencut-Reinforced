# A search that cost the library, not the asking

Date: 2026-11-28
Host: Debian, i5-13500T (20 cores)
Crate: `or_core`

## The question

The library search runs in the core, over every item, before a page is cut. The
previous evidence page recorded that fact and left the cost unmeasured — "a
ten-thousand-item library is filtered linearly per keystroke, which has not been
measured". This round measured it.

## The measurement (throwaway `crates/or_core/examples/searchbench.rs`, deleted)

One call of the shipped matcher over a prepared `Vec<MediaSourceRef>`, best of nine,
release build:

```
items=1 000    us=299.3 / 305.5 / 308.7      (three needles)
items=5 000    us=1467.5 / 1361.2 / 1462.2
items=20 000   us=6021.8 / 5812.7 / 6104.1
items=100 000  us=28631.6 / 28677.6 / 29706.5
```

29 ms a keystroke at a hundred thousand items. Splitting the cost:

```
SPLIT items=20000  file_name_only_us=4876.4  full_search_us=4897.8
SPLIT items=100000 file_name_only_us=23436.5 full_search_us=24240.9
TRIP  100k to_file_path_us=19280.1          (a bare Url::parse + to_file_path)
```

So the scan, the folding and the comparison together were **1 ms** of a 24 ms
hundred-thousand-item figure. The rest was obtaining the name: `source_file_name`
parsed the URI, and `Url::parse` plus `to_file_path` costs 193 ns a call.

A first attempt hoisted only the needle fold (`NameSearch`), and a side-by-side
measurement said it saved 7 %:

```
per_item_us=24929.9 hoisted_us=23258.1   (100 000 items, holiday)
```

That was the useful result: the fold was never the problem, so the remaining suspect
was the name. Reading the last segment of the URI text instead measured 5.5× faster
than the parse:

```
NAME items=20000  url_us=4454.7  text_us=807.9   agree=true
NAME items=100000 url_us=22488.8 text_us=3530.2  agree=true
```

## What shipped

- `NameSearch` (`crates/or_core/src/media.rs`): the needle folded once, with
  `matches(&self, source)`. `NameSearch::new` answers `None` for an empty needle — a
  caller with no filter must not walk the library at all.
- `file_name_of_uri`: the last segment of the URI text, returning `None` — "ask the
  parser" — for a percent escape, a query, a fragment, a scheme that is not `file:`,
  or a last segment that is `.` or `..`.
- `source_file_name` tries the text first and falls back to `Url::parse`, so every
  caller (the CLI's library line, the missing-source walk, the app's relink match)
  gets the faster path with no change of its own.
- `media_list` prepares one `NameSearch` for the whole library instead of calling
  the per-item form.

After:

```
SEARCH items=20 000  us=943.1 / 1037.2 / 891.8
SEARCH items=100 000 us=4413.2 / 5008.0 / 4631.0
```

6.4× at 20 000 items, 6.6× at 100 000, with the answers unchanged.

## The lane

`the_file_name_fast_path_agrees_with_the_parser_and_declines_the_rest` compares
`source_file_name` against the parser for every shape the fast path claims, and
asserts the helper returns `None` for the shapes it must not guess at.

**Proven red**: deleting the percent-escape guard makes the fast path answer
`two%20words.mp4` where the parser answers `two words.mp4` —
`left: Some("two%20words.mp4") / right: Some("two words.mp4")`.

Two of the test shapes were dropped rather than made to pass: `MediaSourceRef::
local_file` refuses a URI with a query or with no path of its own (`file:///library/`
becomes the directory `/library`), so those inputs cannot reach the function the lane
tests.

## What this does NOT establish

- The filter is still linear. A hundred thousand items remain 4.4 ms a keystroke, and
  an index would be a different design, not a tweak to this one.
- The measurement is of the MATCHER over a `Vec`, not of the whole `media.list`
  request: deserialising the request, building the page and serialising the answer
  are outside it.
- The app's own path adds a round trip per keystroke over IPC, which this round did
  not measure; the debounce on the field is the only thing bounding that today.
- Windows and macOS were not benchmarked. The fast path is pure string work, but the
  claim is a Debian claim.
