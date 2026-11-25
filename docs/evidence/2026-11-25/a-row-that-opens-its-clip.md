# A row that opens its own clip

Last reviewed: 2026-11-25

The capability matrix row `Linked composition (re-render on demand)` listed seven
things it does not do. One of them was small enough to close honestly and sharp
enough to be worth closing first:

> a row cannot open the clip it rendered into

The panel told a person that a render's source had moved on, and then left them to
find the clip by eye on a timeline that may be long. The report was true and
useless at the same moment.

## What the fix had to be

The link records a **media item**, not a clip (`CompositionLink::media_id`). That
distinction is the whole design:

- A clip id would be a stale handle. A clip can be deleted and re-added while the
  render is the same render; the ledger deliberately keys on the media item, and
  `record()` replaces by media item for exactly that reason.
- The output PATH would be a guess. Two clips can hold the same file, and the
  ledger's `output` is the file a render wrote, not an identity. A window that
  searched the visible clips by path would pick whichever came first and call it
  the answer.

So the media id travels from the ledger to the row, and the window is the only
layer that knows which clip currently holds it.

## The three layers

**The view carries it.** `ProjectCompositionView` gained `media_id`, filled in
`compositions_against` from `link.media_id()`. The field exists on the view rather
than being derived in the window because the ledger is what knows, and every
consumer that re-derived it would be re-deriving a guess.

**The panel names it.** `CompositionPanel.onSelect` was already declared and had
never been wired. It now carries the media id — it previously would have carried
the link id — and the row passes `row.mediaId`.

**The window resolves and selects.** `_openCompositionClip(mediaId)` walks the clip
pages the screen already holds, finds the clip whose `mediaId` matches, and calls
the timeline's new `selectClipById(clipId)`. Selecting IS opening: the inspector and
the viewer both follow the selection, so there is nothing else to do. The timeline
scrolls the clip's lane into view because the clip may be off screen.

`EditorTimelinePanelState.selectClipById` returns `false` when the clip is not in a
loaded page. That answer matters: a clip on a track whose page has not been loaded
is the honest state of a long timeline before it is scrolled, and it is neither
"the clip is gone" nor a reason to do nothing quietly. The window says so in words.

## Proven red

Four sabotages, each restored from a copy taken before the edit:

| Sabotage | What went red |
|---|---|
| the row opens `row.id` instead of `row.mediaId` | `Expected: ['media-42']` / `Actual: ['link-1']` |
| the Levels panel mounts with `onSelect: null` | `Found 0 widgets with key [<'timeline-selection-duplicate'>]` |
| the timeline selects the clip but never announces it | `Found 0 widgets with key [<'inspector-audio-gain_db'>]` |
| the unresolvable branch becomes a quiet no-op | `Found 0 widgets with text containing has not loaded yet` |
| the view carries `link.id()` where the media item goes | `left: "link-1"` / `right: "media-1"` |

The third is the one that changed the test rather than the code. The first version
of the shell lane asserted only the timeline's own marker — `timeline-selection-duplicate`
— and stayed **GREEN** while `selectClipById` made the selection without announcing
it. A selection the shell never hears about marks the clip and leaves the panes on
nothing, which is not "opening". The lane now requires the audio clip's own
inspector field, which only a selection the shell processed can bring up.

That lesson is the same one this repository has recorded before in other words: a
lane green under a sabotage is a statement about the sabotage first. Here it was a
statement about the assertion, and the assertion was too weak to see the defect it
was written for.

## What is still not proven

`EditorTimelinePanelState.selectClipById` returning `true` when the clip is not
found — the mutation `return false` → `return true` stayed green, because every lane
reaches the window first and the window filters by the same lookup. Two layers
answer the same question and only the outer one is exercised. Closing it needs a
lane that calls the timeline state directly with an id no loaded page holds, which
needs a timeline-panel test host this suite does not have yet. Recorded rather than
papered over.

## What the row still does not do

The rest of row 125's sentence stands, and the matrix row keeps it: nothing
re-renders or re-imports automatically, there is no Re-render control on a row, the
list is read when the panel opens and on Refresh rather than watched, two scenes
sharing a file name in different folders still read alike, there is no dependency
graph, and there is no "refresh this link" verb that drives materialize.

## Verification

- `crates/or_app_bridge/src/api/project.rs::composition_view_tests` — 9 lanes,
  including the new `a_row_carries_the_media_item_its_render_went_into`.
- `apps/or_app/test/composition_panel_test.dart` — 11 lanes, including
  `a row opens the clip its render went into` and
  `a row that cannot open anything is not drawn as openable`.
- `apps/or_app/test/widget_test.dart` — `a stale render opens the clip it went into`
  (through the whole shell: rail → Levels → row → selection → inspector) and
  `a row whose clip cannot be found says so instead of nothing`.
- Debian: workspace **1851 passed, 0 failed, 40 ignored**; `flutter test`
  **976 passed, 6 skipped**; `flutter analyze` clean; `dart format` 256 files
  0 changed;
  clippy clean; `FMT_OK`; `check-repo.sh` passed; `acceptance.sh`
  `PROJECT_ACCEPTANCE=PASS`.

## Where this is written down

- `docs/specs/features/motionscene/spec.md` — R20's opening clause and **AC12**.
- `docs/features/motionscene.md` — `## Opening the clip a row is about`.
- `docs/reference/capability-matrix.md` row `Linked composition (re-render on demand)`.
