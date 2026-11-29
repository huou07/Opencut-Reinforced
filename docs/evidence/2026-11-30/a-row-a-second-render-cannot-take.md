# A row a second render cannot take

Occurred: 2026-11-30

## Found by using it

A project held a scene render in one clip. Recording a code card against the **same media
item** afterwards produced:

```text
$ or composition record --project p.orproj --source mod_a.rs --kind code \
    --media 8ea2778e-… --output render3.webm --json
{ "auto_refresh": false, "composition_count": 2, "digest": "069c3de1d6e106d2",
  "id": "link-069c3de1d6e1" }
```

`composition_count` said **2** before and **2** after. The scene's row was gone:

```text
$ or composition list --project p.orproj --json | grep '"source"'
  "source": "mod_a.rs"          <- the code card
  "source": "mod_a.rs"          <- the older code card
```

Two renders had been asked for; one row existed for each source, and the second call silently
took the first source's row because it named the same media item. Nothing said anything, and
the count was not even a way to notice.

## Why the keying exists, and why it was too wide

`CompositionLedger::record` replaces by **media item**, and that is right for the case it was
written for: a re-render produces a new digest and therefore a new id, so replacing by id left
the stale row beside the current one and one composition reported two states. A media item
reaches the timeline once, so it holds one link.

The mistake was treating "one link per item" as "the newest render wins". Replacing is only
honest for the **same** render.

## The fix

```rust
if existing.id() != link.id()
    && (existing.source() != link.source() || existing.output() != link.output())
{
    return Err(CompositionLedgerError::MediaAlreadyLinked {
        existing: existing.id().to_owned(),
        source: existing.source().to_owned(),
    });
}
```

Three cases, and the lane covers all three:

| what the caller did | what happens |
|---|---|
| recorded a DIFFERENT source against a linked item | **refused**, naming the row and its source |
| re-recorded the SAME source, whatever the id | replaces — this is what a refresh does |
| named the row (passing its id) | replaces — a deliberate replacement is obeyed |

`CompositionLedgerError` lost its `Copy` to carry the two strings; `message` became `&self`.

## The second defect, found by obeying the first

The refusal's own sentence says *"pass the id its row answered to replace it deliberately"*.
Doing that was refused **too**, because the check looked only at source and output. Advice a
verb will not follow is worse than no advice, so an id the caller states now beats the
refusal — which is also what the table above says.

## What this does NOT claim

* **Nothing enumerates which renders a media item has had.** One item holds one row; a person
  who wants the previous render of the same clip back re-renders it.
* **`composition_count` is not a staleness signal.** It counts rows, and the defect above is
  exactly why it was not a way to notice.

## A third defect, found the same afternoon

`composition refresh --project p.orproj` refused with **"choose an absolute destination path
for the rendered video"** while the identical command with `--project /tmp/comp1/p.orproj`
worked. The sentence blames the renderer; the fault was in the argument.

`Path::new("p.orproj").parent()` is `Some("")`, not `None` — so every `unwrap_or_else(|| ".")`
never fired, `root` was the EMPTY path, `link.resolved_output(&root)` was `render.webm`, and
the materialiser correctly refused a relative destination. Six sites in
`crates/or_cli/src/commands.rs` read `project.parent()` this way: `list`, `status`,
`dependencies`, `watch`, `record` and `refresh`.

One helper now answers it, and it absolute-ises first:

```rust
fn project_root(project: &Path) -> PathBuf {
    let absolute = std::path::absolute(project).unwrap_or_else(|_| project.to_path_buf());
    absolute.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."))
}
```

Two lanes: `a_project_named_by_a_bare_file_name_still_finds_what_hangs_off_it` walks `status`
and `dependencies` with the project named the way somebody standing in that folder would name
it, and `project_root_tests` pins the platform behaviour itself
(`parent() == Some("")`, `!= Some(".")`) so a reader cannot conclude the old call was merely
untidy. Unit lane proven red by removing the absolute-ise; the verb lane stays green under it
because it runs from the project's own folder, where `""` and `.` happen to coincide — which is
exactly why this survived every existing lane.

## A fourth defect: the sweep that said everything was fine

`or composition refresh --auto` with one watched link whose source had been deleted answered:

```text
{ "message": "No watched render has moved on, so there is nothing to refresh.",
  "refreshed": [], "skipped": [] }
```

while `composition status` on that same link said `missing`. A person's own watched render was
gone and the sweep's only sentence was about what had *moved*.

Three states ask for three different things — `stale` wants another render, `missing` wants the
file back, `detached` wants the clip back — and the sweep can act on exactly one of them. So the
other two are now NAMED instead of swallowed:

```text
{ "message": "No watched render has moved on, but 1 watched render(s) need you rather than
             another attempt: link-51fca2ed7cd0 is missing (No such file or directory …)",
  "needs_attention": [{ "detail": "… restore the file, then refresh",
                        "id": "link-51fca2ed7cd0", "state": "missing" }],
  "refreshed": [], "skipped": [] }
```

`CompositionLedger::watched_links_needing_attention(root, media)` is the list; it is carried on
**every** answer of the sweep, not only the empty-candidate one, because a sweep that refreshed
something can still be leaving two renders stranded.

A caller that cannot see the project makes no claim about the media, so the list falls back to
what the files say — covered in the lane by passing `None`.

The lane `a_watch_reaches_a_render_whose_source_moved_and_nothing_else` grew both halves;
**proven red** by adding `Stale` to the filter (`left: [("aaa", Stale), ("ccc", Missing)]`), which
is the mistake the requirement exists to prevent: a list of everything watched says nothing.

# A claim that was never checked: the emptied sequence

Different subject, same afternoon, same habit of reading rather than running.

Row 75 (nested sequences) ended with:

> Not yet: removing the last clip or track from a sequence is refused rather than cascading.

That sentence was written from `apply_timeline_track_remove`
(`crates/or_core/src/application/timeline.rs:121`), which refuses a track whose `clips()` is not
empty. It was never checked against a SEQUENCE.

Run on a scratch project through the verbs, in order:

```text
timeline in-sequence --do timeline.clip.delete        -> after_revision 6
timeline in-sequence --do timeline.track.remove        -> after_revision 7
timeline sequences --json                              -> "tracks": 0, "clips": 0
project summary --file …                               -> project_revision 7
```

Nothing was refused and nothing cascaded. `ripple_delete` on an only clip behaves the same. The
claim was false in the direction that matters: it made the drill-in sound like it would trap a
person with a track they could not take out.

The confusion is understandable and now stated in the row: the refusal that exists is
`TIMELINE_TRACK_NOT_EMPTY`, which is about the clips in a track and applies to the ROOT exactly
as it does to a sequence. It is not a nesting rule.

Lane `a_sequence_may_be_emptied_to_no_tracks_at_all` (`crates/or_core/src/application/tests/
sequences.rs`) proves the sequence, the refusal that DOES exist, and the round trip — an emptied
sequence is written and read back rather than dropped, which is what a "refused rather than
cascading" rule would have been protecting if it had been real.
