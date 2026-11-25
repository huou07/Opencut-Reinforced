# A render whose clip left the project

Last reviewed: 2026-11-25
Revision audited: `1d7eec31`

The capability matrix row `Linked composition (re-render on demand)` listed seven
gaps. One of them was not a missing feature but a wrong answer:

> no verification that the `media_id` still exists

A composition link is a statement that a render went INTO a media item. The
ledger stored that id and never looked at it again. Delete the clip, and the row
still said `current`: a render reported as up to date that the timeline is not
showing at all, because the thing it was rendered into is gone.

## What the wrong answer looked like

The state came from the source file alone:

```text
status_in(root) → compare the source bytes against the recorded digest
                → also compare the render parameters
                → Current / Stale, or Missing when the source cannot be read
```

Nothing in that path knows what the project holds, so a deleted clip is
indistinguishable from an untouched one. The two states could not be told apart
because the second question was never asked.

## The state had to be its own, not a flavour of stale

The tempting fix is to report a deleted clip as `stale`, since "the timeline does
not show what the source says" is true of both. That fix is worse than no fix: a
stale row asks a person to **render again**, and re-rendering a detached link
writes a fresh file that lands nowhere. The source is fine, the render is fine,
and the only thing wrong is that there is nothing in the project to put the
result into. So `CompositionState` gained a fourth variant:

```rust
Self::Current => "current",
Self::Stale => "stale",
Self::Missing => "missing",
Self::Detached => "detached",
```

Detached **wins over stale**. A person whose clip is gone can see that before
they go looking for a problem with their source, because the source is not where
the problem is.

## The check, and the question it refuses to answer

`CompositionLink::status_in_project(root, media)` runs the source check first,
then:

```rust
if media.is_some_and(|ids| !ids.contains(&self.media_id)) {
    status.state = CompositionState::Detached;
    status.detail = format!(
        "the media item {} this render went into is no longer in the project",
        self.media_id
    );
}
```

`media: Option<&HashSet<String>>` is the whole design. `None` means the caller
cannot read the project, and it claims **nothing** about the media — not
"detached" and not "current", but the answer the source alone supports. This is
the distinction the module already existed to keep: "the source moved on" and "I
could not read the source" are `stale` and `missing` for exactly this reason, and
`detached` follows the same rule. A build that turned a failed query into an
empty set would report every render as detached at once, which is a panel that
has decided the user deleted their whole project.

`CompositionLedger::{status_of_in_project, statuses_in_project,
stale_in_project}` are the ledger-wide forms, so the panel and the verb cannot
disagree with the single-link answer.

## The write side refuses what the read side would condemn

Reading the verb to plumb the media set through found a second defect: nothing
stopped `or composition record` from writing a link against an id the project
does not hold. That row would be `detached` the instant it was written — a person
who has just rendered a scene is told their clip has gone.

```text
this project holds no media item {media_id}; import the render first, or pass the
id `media add` answered
```

Refused at the write, where the mistake is, rather than reported at every read
after it.

## What travels where

| surface | how the media check arrives |
|---|---|
| engine | `CompositionLink::status_in_project(root, media)`, `CompositionLedger::*_in_project` |
| bridge | `list_compositions` passes `Some(&self.media_ids())`; `media_ids()` pages the WHOLE media list rather than the first page |
| CLI | `composition_media_ids(project) -> Option<HashSet<String>>`, `None` when the project will not decode; `record` refuses an id it does not hold |
| window | `ProjectComposition.isDetached`, the label `Detached — the clip this rendered into is gone`, glyph `Icons.link_off` |

The bridge pages with `or_core::MAX_MEDIA_PAGE_SIZE` in a loop: a project with
more media than one page would otherwise report every clip past the first page as
gone. That is the same shape of defect as the one being fixed, one page down.

## Proven red

| sabotage | result |
|---|---|
| the media check `if false` | `left: Current / right: Detached`, and `left: ["current", "current"] / right: ["current", "detached"]` |
| the lookup treating `None` as an empty set (`media.is_none_or(...)`) | `left: Detached / right: Missing` — "not being able to look is not the same answer as having looked" |
| `list_compositions` passing `None` | stayed GREEN on the two helper lanes, which call `compositions_against` directly — see below |
| the CLI `list` path dropping the media set | `left: String("current") / right: String("detached")` |
| the CLI `status` path doing the same | the same pair |
| the write-time refusal disabled | "a render into a media item this project does not hold must be refused" |
| the panel's colour change alone | survived, recorded as decoration |

The third row is the useful one. Passing `None` from the METHOD left both helper
lanes green, because they never go through the method — so the lane that can fail
is one that asks the method:

```text
crates/or_app_bridge/src/api/project.rs::composition_view_tests::
    the_bridge_method_asks_the_project_about_its_media
```

It builds a real `ProjectHostHandle` over a project holding NO media and a ledger
naming `11111111-1111-4111-8111-111111111111`, and requires `"detached"`. After
it existed, the sabotage failed: `left: "current" / right: "detached"`.

The same lesson shaped the panel: two of its lanes change colour between states,
and the colour mutation survived, because colour is not what a person reading the
panel relies on. The glyph (`link_off` against `update`) and the sentence are.

## A lane that had to move to a real media item

`crates/or_cli/tests/commands.rs::a_composition_link_reports_a_stale_source_and_a_refresh_keeps_one_row`
used a hand-written media id, which the new write-time refusal rejects. The
fixture now imports a real one through the verb:

```text
or media add --project … --source audit.wav --json   → imported["media"]["media_id"]
```

The JSON key is `media`, not a top-level `media_id`; reading the wrong key cost a
run with `panicked … the import answers the id it created`.

## Verification

- `cargo test -p or_core --offline --lib composition_link` → **12 passed**.
- `LD_LIBRARY_PATH=… cargo test -p or_app_bridge --offline --lib composition_view` → **8 passed**.
- `LD_LIBRARY_PATH=… cargo test -p or_cli --offline --test commands composition` → **2 passed**.
- `flutter test --no-pub test/composition_panel_test.dart` → **9 passed**.
- Workspace: **1837 passed, 0 failed, 40 ignored**.
- `cargo clippy --workspace --all-targets --offline -- -D warnings` → clean.
- `cargo fmt --all -- --check` → `FMT_OK`.
- `flutter analyze --no-pub` → "No issues found!".

## What is not claimed

The rest of the row is unchanged and still missing: nothing re-renders or
re-imports automatically, there is no Re-render control on a row, the list is
read on open and on Refresh rather than watched, a row cannot open the clip it
rendered into, two scenes sharing a file name in different folders read alike, no
dependency graph, and no "refresh this link" verb that drives materialize.
