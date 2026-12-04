# A render that can happen again

Last reviewed: 2026-11-25

The capability matrix row `Linked composition (re-render on demand)` had one gap
that was a missing **verb** rather than a missing answer:

> no "refresh this link" verb that drives materialize

Everything else on that row's list was information. A row could say `stale`, name
the source, name the image that moved, and open the clip it is about. Nothing could
act on any of it. Recovering from an edit to a scene meant re-recording the link by
hand — a person doing bookkeeping to get back to where they already were.

## The shape of the verb

`or composition refresh --project PATH --attach DESCRIPTOR (--id LINK_ID | --all)`

`--id` is one link and refuses what it cannot do; `--all` is a sweep that renders
what moved and accounts for what did not. The `--attach` is the live app, because a
render is a job the app runs — the CLI ships no renderer, the same rule `motion
publish` follows (`R17`).

## Four things measurement decided

These were not obvious, and the lanes exist because each one is a way the verb could
have been built and been wrong.

### 1. A refresh that does not re-record leaves the row stale forever

The first version rendered and stopped. The lane read back:

```
a refreshed link must be current again:
{"detail":"","id":"link-f7e147938b95","needs_attention":true,
 "observed_digest":"3fdcd760d1233e1a","state":"stale"}
  left: String("stale")
 right: String("current")
```

The render was correct — the file on disk was the new one — and the row still said
stale, because the digest it compares against was the pre-edit digest. A control
that appears to work and never settles is worse than no control: the second tap
re-renders the same unchanged file.

So the verb re-reads the source, recomputes the digest **and the dependency list**
from the bytes it just produced, and records that. The lane proves it by editing the
source a second time and requiring `stale` again — the re-record is what made it
current, not the render.

### 2. Rendering a current link reports a change that did not happen

```
refreshing a current render must be refused: {"composition_count": 1,
 "refreshed": [ … ]}
```

Re-rendering a link whose source has not moved writes the same bytes, takes the same
time, and answers "refreshed" about a file that was already there. The state is the
only thing that says whether a re-render is what the row needs, so it decides:

- `--id` **refuses** a link that is anything but stale, in the row's own words.
- `--all` **skips** it and says why in the same words.

### 3. A sweep must consider every link, or "the others are fine" is an absence

The first sweep collected `stale_in_project` and rendered that. The lane asked for
the second link — current, untouched — and got nothing back about it:

```
the link that did not move must be accounted for rather than rendered:
{"composition_count":2,"refreshed":[{"id":"link-f7e147938b95",…}],"skipped":[]}
  left: Some(0)
 right: Some(1)
```

A sweep that only visits the stale links cannot distinguish "the rest are current"
from "the rest were never looked at", and on a shared project the second is exactly
what somebody wants to know. The sweep now walks every link and answers for each one,
and a sweep where nothing moved succeeds with a message rather than failing — that is
precisely the moment a person reaches for it.

### 4. A caller must resolve a path the way the ledger refuses one

`status_in` resolves paths for itself, and the refusal of a `..` climb lives in that
private resolution. A refresh that joined `root` onto a stored path at the call site
would have followed a path the ledger itself refuses. The first attempt to sabotage
that way did not even compile —

```
error[E0616]: field `source` of struct `CompositionLink` is private
```

— which is the reason the accessors exist rather than being a defect a lane caught.
`resolved_source` and `resolved_output` hand out the same resolution the state is
judged with, and their lane asserts the refusal at the accessor a caller would reach
for: a climb resolves to a path that neither starts outside the project nor exists.

## The states, and what each asks for

| The row says | `--id` | `--all` |
|---|---|---|
| `current` | refused: its source has not moved, so a render would write the same file again | skipped, with that sentence as the reason |
| `stale` | re-rendered, and re-recorded → `current` | re-rendered, and re-recorded |
| `missing` | refused: restore the file, then refresh | skipped, naming the cause |
| `detached` | refused: bring the clip back first | skipped, naming the cause |

A failed render leaves the ledger untouched. A recorded digest after a write that did
not happen would report a file current that was never written.

## What the lane goes through

`crates/or_cli/tests/semantic_cli.rs::motion_publish_refreshes_a_render_whose_source_moved`
does not call the refresh function. It runs the binary, against a live project host
with a fixture materialiser, and reads the JSON each verb answers:

1. a current link → refused with `has not moved`, and **no file written**;
2. edit the source → `stale` from `composition status`;
3. refresh → the rendered id, and the output file exists;
4. `composition status` → `current`;
5. edit again → `stale` — the digest was recomputed, not left alone;
6. a second link into a **second** clip, untouched, then `--all` → one refreshed, one
   skipped with its reason, and the untouched output still absent;
7. `--all` again → nothing rendered, and a message saying so.

Step 6 needed a second clip for a reason worth recording: `record` replaces by MEDIA
ITEM, so two links recorded into one clip collapse into one row. The lane found that
by landing at `composition_count` 1 where 2 was expected — the same rule that keeps a
re-record from adding a row.

## Sabotages

Each was applied, run, and restored.

| Sabotage | Result |
|---|---|
| the refresh renders without re-recording | `a refreshed link must be current again: {"state":"stale"}` / `left: String("stale") right: String("current")` |
| the state check removed, so a current link is rendered | `refreshing a current render must be refused` |
| the sweep collects only the stale links | `the link that did not move must be accounted for rather than rendered` / `left: Some(0) right: Some(1)` |
| `resolved_source` joins without the refusal | `and it must name a path that cannot exist, not one a read would succeed on` |
| no message when a sweep renders nothing | `and it says so: {"refreshed":[],"skipped":[…]}` |
| the call site joins `root` onto the stored path | did not compile — `field 'source' of struct 'CompositionLink' is private` |

The last row is not a passing guard; it is a note about why the accessors are the
right shape. Had the fields been public, that mutant would have compiled and been
caught only by the climbing assertion — which is why the climbing assertion exists in
the accessor's own lane rather than being implied by the state lane.

## Where it lives

- `crates/or_cli/src/commands.rs::run_composition_refresh` — the verb, the sweep and
  the refusal sentences.
- `crates/or_core/src/composition_link.rs::resolved_source` / `resolved_output` — the
  paths a caller acts on, resolved the way the state is judged.
- `crates/or_cli/tests/semantic_cli.rs::motion_publish_refreshes_a_render_whose_source_moved`.
- `crates/or_core/src/composition_link.rs::tests::a_link_hands_out_resolved_paths_and_refuses_the_same_ones`.
- `docs/specs/features/motionscene/spec.md` — `R22`, `AC15`.
- `docs/features/motionscene.md` — "Asking a render to happen again" and "The same
  verb, where the row is".
- `crates/or_app_bridge/src/api/project.rs::compositions_refresh` — the button's side of
  the render. The verb asks an attached app over `or_ipc` and this calls the engine in
  process, so the two carry their own requests; what they SHARE is every rule that decides
  what a render means, which is why `CompositionState::refresh_refusal`,
  `CompositionLink::resolved_source`/`resolved_output` and
  `CompositionDependency::read_beside` live in `or_core` rather than at either call site.
- `apps/or_app/lib/screens/composition_panel.dart` — the row's control, its disabled
  state, and the re-read that makes a row settle.

## The button, and the two things it took to make it honest

The verb was a terminal away from the row that needed it. The button that closed the
distance is small; getting it right took two decisions and one deletion.

**The control is only on a stale row.** Every other state asks for something a render
cannot give, and a button drawn anyway is a button that fails. Proven red by offering it
everywhere: `a missing row must not offer a render`.

**The list is re-read after a render, not assumed.** The panel draws from the ledger, so a
shell that rendered and did not re-read left a row saying stale about a render that had
just happened — "looks like it works and never settles", in the panel this time. The first
version of the lane passed without that re-read because the fake gateway's list was
constant; making the fake keep the real contract (a recorded render changes what the next
list says) turned the lane red under the mutant:

```
Expected: no matching candidates
  Actual: Found 1 widget with key [<'composition-link-renderable'>]
a render that was recorded must stop being drawn as needing one
```

**One guard was deleted rather than kept.** The row's `_render` also refused to start when
a render was already running — and a sabotage removing that check stayed GREEN, because the
button's own `_rendering` disable means there is no path to a second call. A second guard
for one rule reads as load bearing and is not, so it went, and the lane now asserts the
mechanism that actually holds:

```
Expected: null
  Actual: <Closure: () => Future<void> from Function '_render@…'>
a render in flight must not be able to be started again
```

## What is still not claimed

- No progress or cancel on the button. A long render is one spinner and one disabled
  control; the job surface that would carry a percentage is the export path's, not this.
- No timer and no watcher. Nothing refreshes on its own; the edit that made a row
  stale is still discovered when somebody looks.
- Nothing re-imports. A refresh re-renders the link's own output; replacing the media
  item's source with the new bytes is a separate decision, and the ledger does not
  make it.
- A dependency is still a file the SCENE names, so an imported module a code artefact
  reads remains invisible to both the report and the refresh.
