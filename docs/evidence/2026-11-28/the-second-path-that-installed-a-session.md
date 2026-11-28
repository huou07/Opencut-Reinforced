# The second path that installed a session

Date: 2026-11-28
Host: Debian, i5-13500T
App: `apps/or_app`

## The question

The previous round cleared the remembered search when a project was opened. The shell
has **two** paths that install a session:

- `_startProject` — a project file is opened (or created);
- `_refreshAfterTabSwitch` / `_activateTab` — a tab that is already live comes to the
  front.

The rule went into the first alone. So switching tabs carried the filter into the
other project, which is the same absence-with-no-cause the previous round fixed, one
gesture over.

## The second defect, found while fixing the first

The tab path also did this:

```dart
_mediaPage = null;
_mediaPreviews.clear();
…
setState(() => _activeProject = view);   // the summary, and nothing else
```

It cleared the page and never read a new one. A tab switch therefore emptied the
library panel and left it showing the "Import a video, image or audio file to start."
hint for a project that plainly has files — and since it also cleared the filter, the
only way to make the panel fill again was to press something.

Neither defect was visible to the previous round's lane, which exercised the OPEN path
only.

## What shipped

`_refreshAfterTabSwitch` now clears the filter and its timer like `_startProject`
does, and calls `_refreshProjectState(session, known: view)` after the summary, so the
page and the timeline are read for the tab that just came forward.

## The lane

`switching tabs forgets the search of the tab just left`: search `clip` in tab one,
open a second project so the strip exists, search `interview` in tab two, then return
to tab one by the strip and require the last request to carry no filter.

Writing it took four attempts, all recorded because they are the cost of driving this
widget: `pumpAndSettle` times out (the strip keeps a frame scheduled while a tab
loads), the search field does not exist until a page does (so the first draft typed at
nothing and got `Bad state: No element`), and a first assertion on the whole query
history instead of the last element failed against the CORRECT fix.

## The mutants

| mutant | result |
|---|---|
| the tab path keeps the remembered filter | `Expected: '' / Actual: 'interview'` |
| the tab path clears the page and does not refill it | the same failure — the last request is then the one the tab that went out of front made |

## What this does NOT establish

- The strip's frame scheduling is worked around with bounded pumps rather than
  understood; no one has measured why it never settles.
- This lane drives the fake gateway, so "refilled" means "asked for", not "drew the
  rows".
- The audit that found this compared the two session-install paths by hand. Nothing
  enumerates the shell's paths that install a session, so a third one would be found
  the same way — by a person reading it.
