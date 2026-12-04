# The third place a search was dropped

Date: 2026-11-28
Host: Debian, i5-13500T
App: `apps/or_app`

## The question

The previous round fixed "Load more", which asked for the next page of the whole
library while `next_offset` counted matches. That was one of three places the window
re-reads the library. This round asked the same question of the other two.

The answer, for the refresh path:

```dart
// _refreshMediaPage — an import, a relink, or Retry after a failure
final page = await widget.projectGateway.listMediaPage(
  session,
  offset: 0,
  limit: _mediaPageSize,   // no filter
);
```

So a person who searched for `clip`, then imported a file, got the **unfiltered**
list back with their search text still in the field. The imported file — which the
search does not match — appeared under a search it does not satisfy, and the rows the
search had matched were replaced by the first page of everything.

The other two paths (`_findMaterializedMedia`, and the two 500-item collection loops)
also read without a filter, but they are deliberately unfiltered: they are looking for
a specific item by PATH across the whole library, and a filter would make them miss
it. Those were left alone, and the evidence says so rather than implying the audit
was exhaustive.

## What shipped

`_refreshMediaPage` sends `_mediaSearchQuery`, the filter the shell last asked with. No
new field, no second source of truth: the value introduced last round is now read by
all three paths that repeat the request.

## The lane

`refreshing the library keeps the search that is on screen`: 20 items, search `clip`,
then drive a real import of `/tmp/holiday-tape.mp4`, and require the next request to
carry `clip` **and** the imported file not to appear.

The second assertion is the one that matters to a person: a request assertion alone
would pass if the panel filtered locally over an unfiltered page.

## The mutant

| mutant | result |
|---|---|
| refresh reads page one without the filter (the old behaviour) | `Expected: 'clip' / Actual: ''` — `a refresh must re-read the page the field is asking for` |

## What this does NOT establish

- Still the fake gateway, not a real engine over IPC.
- The 500-item collection loops and `_findMaterializedMedia` were READ and judged
  deliberately unfiltered; no lane proves they must stay that way, because no lane
  drives them with a search active.
- The search is not applied to the timeline, markers or job lists. Those pages have no
  filter to carry, and nobody has asked whether they should.
