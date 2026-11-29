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
