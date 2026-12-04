# A field that asked once, and a field that survived its own answer

Date: 2026-11-28
Host: Debian, i5-13500T
App: `apps/or_app`

## What was wrong (two defects, one control)

The previous round measured what one keystroke of the library search costs: 0.94 ms
over 20 000 items and 4.4 ms over 100 000, in the core, before any request has crossed
IPC. That number is the cost of ONE search. The window made one search **per
character**:

```dart
onChanged: onSearch   // → _searchMedia → listMediaPage(query: ...)
```

Typing "holiday" walked the whole library seven times, over IPC, for a word that was
not finished until the seventh.

The second defect only appeared while testing the first. `EditorMediaLibraryPanel`
drew the search field under `if (page != null && library.isNotEmpty)`. While a search
was in flight the page narrowed to nothing, the condition went false, and the field
was removed from the tree — with the cursor, the selection and the rest of the word
inside it. The lane that tried to type one character at a time died with
`Bad state: No element` from `tester.state`, because the field it was typing into no
longer existed.

A search that finds nothing is exactly when a person needs to correct the search.

## What shipped

- `_searchMedia` now arms a 180 ms `Timer` (`_mediaSearchDelay`) and the actual request
  moved to `_searchMediaNow`. The existing `_mediaRefreshGeneration` guard is
  unchanged, so a late answer still cannot overtake a newer one.
- The timer is cancelled in `dispose()` — the same leak shape the save notice had, and
  it would have outlived the window the same way.
- The field is drawn whenever there is a page, not only when the page has rows.

The panel's local filter still narrows the rows as the person types, so the field
never looks unresponsive while the engine is not being asked.

## The lanes

Two new, and five old ones adjusted:

- `a search that is still being typed asks the engine once` — types "h", "ho", "hol",
  "holi", "holid" 20 ms apart and requires the request list to be EMPTY, then types
  the last character and requires exactly `['holiday']` after the quiet interval.
- `a search with no match keeps its field and can be cleared` — searches for
  `nothing-matches-this`, requires the field to still be there and the sentence to
  say so, then clears it and requires the rows back.
- Five earlier search lanes pumped a single frame; they now wait through one
  `_settleSearch(tester)` helper, because a lane that pumps one frame after typing is
  asserting against a request that has not been sent yet.

## The mutants

| mutant | result |
|---|---|
| ask on every keystroke (the old behaviour) | `Expected: empty / Actual: ['h', 'ho', 'hol', 'holi', 'holid']` — `a search mid-word must not reach the engine` |
| draw the field only while the page has rows | `a search that found nothing must not take the field with it` |

The field mutant was found BY the first mutant: with the debounce in place the page
never narrows mid-word, so the vanishing field only appeared once the typing lane put
six requests in flight.

## What this does NOT establish

- The 180 ms interval is a judgement, not a measurement. It is long enough that typing
  at normal speed is one request and short enough not to be noticed; nobody measured
  typing speed on this product.
- The IPC round trip itself is still unmeasured. The 0.94 / 4.4 ms figures are the
  core's own cost.
- A search that arrives while the previous one is still in flight is not cancelled at
  the gateway — it is merely not asked. A very slow engine still spends the work of a
  request whose answer will be discarded by the generation guard.
