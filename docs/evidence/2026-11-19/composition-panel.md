# The stale-render surface: saying it where a person is looking

Date: 2026-11-19. Host: macOS (Apple M5). Revision: the composition-panel slice.

## The gap this closes

The composition ledger (`7f5027bb`, docs/evidence/2026-11-18/composition-links.md) can
already answer "does this render still match its source". Only the CLI could ask. So the
answer existed and reached nobody: a person editing a scene in the GUI had no way to
learn that the clip they were watching was rendered from an older version of it. The
evidence page said so in its own "What this is not" list — *no GUI surfaces the ledger*.

That is the shape of gap this mission is about. A capability that only a terminal can
reach is not a product capability; the check ran, and the person still shipped the old
render.

## Why the panel shows nothing when everything is current

The common case is that every render matches. A panel that announces that every time is
a panel people learn to skip, and the one time it matters they have already stopped
reading it. So `CompositionPanel.build` returns `SizedBox.shrink()` when no row needs
attention, and the header counts the rows that DO.

## Why the state is computed on the way out

`CompositionStatus` is never stored. `compositions_for` loads the ledger, then asks each
link's source for its bytes NOW and compares. A ledger that cached its own staleness
would be wrong from the moment somebody edited the source — which is the only moment the
answer is worth anything. The lane
`editing_the_source_turns_the_row_stale_without_the_ledger_changing` writes to the scene
file and reads the ledger again without touching it, which is exactly what a person does.

## Missing and stale are kept apart

They want different actions. Stale means render again; missing means find the file.
`CompositionState` has carried three variants since the core slice and the panel spends
that distinction in two places a person reads without needing colour vision:

- the glyph — `Icons.help_outline` for missing, `Icons.update` for stale;
- the label — "Missing — <source> cannot be read" against "Stale — <source> changed
  since this was rendered".

A LIGHTER MUTANT SURVIVED: collapsing the two colours to one (`OrColors.danger` for both)
left all seven widget lanes green, because the lanes asserted the glyph, not the colour.
That mutant is harmless — the glyph and the sentence both still separate the states — but
it is recorded because it shows where the colour is decoration rather than signal. The
glyph mutant DOES fail: `Icons.update` for both gives
`Found 0 widgets with icon "IconData(U+0E30B)"`.

## The read path

`ProjectHostHandle` gained a `project_path` field, because artefacts beside a project (the
composition ledger, the export sidecars) are FILES and the IPC host speaks queries about
CONTENT. A bridge method cannot ask a `LiveProjectHost` where it lives.

`fn compositions_for(project_path) -> Result<Vec<ProjectCompositionView>, ProjectBridgeError>`
is a free function, not a method body, so the five lanes assert the ANSWER without
standing up a host. `list_compositions` is then a one-line method that calls it.

Two states are deliberately different:

- no ledger file → `Ok(empty)`. Most projects never rendered a composition, and a bridge
  that failed for them would make every caller write an error branch for the normal case.
- a ledger that exists but will not parse → `Err(COMPOSITION_LEDGER_UNREADABLE)`. Reading it
  as empty would hide every render the project has, which is worse than saying the file
  cannot be trusted.

Both are lanes; the second is proven red by `unwrap_or_else(|_| CompositionLedger::empty())`:
`a broken ledger must not read as empty: []`.

## Proof

Five bridge lanes in `crates/or_app_bridge/src/api/project.rs`, `mod composition_view_tests`:
`a_project_with_no_ledger_reports_no_renders_rather_than_failing`,
`a_broken_ledger_is_reported_rather_than_read_as_empty`,
`a_ledger_row_carries_the_state_the_source_is_in_right_now`,
`editing_the_source_turns_the_row_stale_without_the_ledger_changing`,
`deleting_the_source_reports_missing_and_says_why`.

Seven widget lanes in `apps/or_app/test/composition_panel_test.dart`, hosted the way the
Levels tool mounts the panel (a 320x480 raised column inside a scroll view) so an
overflow is a real failure rather than a widget a test gave more room than the product
does: `a project whose renders are current says nothing at all`,
`a stale render is named with the source that moved on`,
`a missing source is not reported as a changed one`,
`only the renders that need attention are listed`,
`refresh is absent rather than inert without a session`,
`refresh re-asks the engine`,
`a long source name does not push the row out of the panel`.

PROVEN RED: listing every row instead of the ones that need attention fails two lanes
(`Expected: no matching candidates / Actual: Found 1 widget with key
[<'composition-explain'>]`); hardcoding `state: "current"` in the bridge fails
`deleting_the_source_reports_missing_and_says_why` with `left: "current" right: "missing"`.

## What this is not

- It does not render anything. There is no Re-render button on the row: a render is a job
  with a progress and a cancel, and putting one behind a 12 px icon in a side panel would
  make a long operation look like a checkbox. `or motion materialize` and
  `or composition record` remain the route.
- It does not watch the filesystem. The list is read when the Levels panel opens and when
  the refresh control is pressed; a scene edited in another window does not animate the
  panel.
- It does not open the clip a row refers to. `output` carries the media id the render
  became, and `onSelect` is wired through the panel, but a click has no destination yet.
- The row shows the source NAME, which is stored relative to the project when inside it.
  Two scenes with the same file name in different folders would read alike.
