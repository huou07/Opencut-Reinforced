# Load more that asked a different question

Date: 2026-11-28
Host: Debian, i5-13500T
App: `apps/or_app`

## The defect

A search page is a page of MATCHES. The engine walks the whole library, filters, then
cuts — and its `next_offset` counts matches, because that is the list it cut from:

```rust
let matched: Vec<&MediaItem> = …filter…;
// total_count = matched.len(), then offset/limit onto `matched`
```

The window's "Load more" asked for the next page **without the filter**:

```dart
final next = await widget.projectGateway.listMediaPage(
  session,
  offset: offset,        // an offset into matches
  limit: _mediaPageSize, // …of the whole library
);
```

So on a filtered list, loading the second page appended rows the search had excluded
and never fetched the matches the search had not reached. The result was neither the
matches nor the library, and the count above it — which counts matches — described a
list that no longer existed.

The defect needs a library longer than one page to appear at all, which is why every
search lane so far passed: the fixtures searched libraries that fit on page one, so
`nextOffset` was null and the button was never drawn.

## What shipped

- `_mediaSearchQuery` on the shell: the filter the last request was made with, set in
  `_searchMedia` and sent by `_loadMoreMedia`.
- The shell keeps it rather than re-reading the search field, because the field
  belongs to the editor screen. The surface that makes a request is the surface that
  has to be able to repeat it.

## The lane

`loading more rows keeps the search that asked for them`: 120 items, a search for
`clip` (all 120 match, so there is a second page), scroll the list to the button, tap
it, and require the next request to carry `clip`.

Two things the lane had to get right, both of which failed first:

- **The button is past the viewport.** The list lays its rows out lazily, so the
  control at its end has no element until the list is scrolled to it:
  `Found 0 widgets with key [<'media-load-more'>]`.
- **The search has to match more than one page.** A first attempt searched for
  `clip-1`, which matches 111 of 120 items — but the fake cuts the page to 50, so the
  first page held a subset and the assertion about the second page never ran.

## The mutants

| mutant | result |
|---|---|
| drop `query` from the load-more request | `Expected: 'clip' / Actual: ''` — `loading more rows must ask for more MATCHES, not the library` |
| never remember the query the search asked for | the same failure, because the request then has nothing to carry |

## What this does NOT establish

- Only the PNG-free path is covered: the lane drives the fake gateway, not a real
  engine over IPC. The fake filters over the whole library before the page cut, which
  is the property that matters, but it is still a fake.
- The same question was NOT asked of the other paged surfaces (timeline clips,
  history, jobs). They may have the same shape; nobody looked.
- A search that matches nothing leaves `nextOffset` null, so that case never had the
  defect and is not what this lane proves.
