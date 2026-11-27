# A filter that spoke for the library

Last reviewed: 2026-11-27

## What was wrong

The media panel loads fifty items at a time and the search field filters the rows it
has loaded. With two hundred and twelve items in the library, searching for something
absent from the first page answered:

```
No media matches "nothing-matches-this".
```

No count, no hedge, no way to tell that a hundred and sixty-two items had never been
looked at. A person reads that sentence and stops searching — which is exactly the
failure the CLI's bounded folder walk had to stop making, where a walk that hit its
entry limit returned what it had and the report printed "no file of that name".

## The fix

`_emptySearchSentence(String needle, ProjectMediaPage? page)` in
`apps/or_app/lib/screens/editor_media_library.dart` decides from two facts the panel
already holds — how many rows are in hand and whether another page exists:

| state | sentence |
|---|---|
| more pages exist | `No match among the 50 of 212 items loaded so far. Load more to keep searching.` |
| everything loaded, needle given | `No media matches "<needle>".` |
| everything loaded, no needle | `No media matches this search.` |

No new plumbing: `page.totalCount` was already carried on every page and
`page.nextOffset` already decided whether the Load more button is drawn. The panel had
both numbers and used neither for this sentence.

## The lane

`apps/or_app/test/widget_test.dart::a search that finds nothing names the part it searched`
mounts the real panel with 212 items and 50 loaded, types a needle that matches
nothing, and requires `of 212 items loaded so far` while requiring the
whole-library sentence to be ABSENT — the second assertion is the one that would pass
on the buggy build if it only checked that *some* sentence appeared.

A first draft of the lane left `searchController` unset. The panel filters through a
controller its OWNER holds, so without one it draws the unfiltered list and the lane
measured nothing; the fixture now supplies it the way the shell does.

## Proven red

Disabling the bounded branch (`if (false)`):

```
Expected: exactly one matching candidate
  Actual: _TextContainingWidgetFinder:<Found 0 widgets with text containing of 212 items loaded so
```

## What this does NOT establish

That the FILTER is complete — it is not, and it cannot be without asking the core to
search the whole library. A person with two hundred items still has to load pages to
search them; what changed is that the panel now says so instead of claiming an answer
it did not have. A server-side search is the real fix and is not in this round.
