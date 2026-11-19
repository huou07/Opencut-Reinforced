# Reading a delivered file's receipt

Date: 2026-11-19. Host: macOS (Apple M5). Revision: the render-receipt slice.

## The gap this closes

Since `ca079eed` every delivered export writes `<output>.snapshot.json` beside the file:
the settings a render RESOLVED, with every omitted field merged over the build's default.
The export-snapshot evidence page ended with a plain admission — *no CLI verb reads or
compares a delivered sidecar* — and the capability matrix said the same. A receipt nobody
can open is not a receipt: the file existed to make a delivery probeable, and the only way
to read one was `python -c`.

## The verb

`or project receipt --sidecar OUTPUT.snapshot.json [--project PROJECT.orproj] [--json]`.

Without `--project` it reports what the file was rendered with: the project id, the clip
count, the digest, and each clip's own digest.

With `--project` it answers the question a re-delivery actually asks — *has this project
moved on since the file I shipped* — through the same `RenderSnapshot::differences` the
audit verb uses, so the two cannot disagree about what "moved" means. The answer is a list
of clip ids and a kind (`settings`/`added`/`removed`), not "the output looks different".

## The refusal that matters

`RenderSnapshot::differences` returns an EMPTY list when the two project ids disagree. It
has to: two different projects share no clip ids, so there is nothing to compare, and an
empty list is the only honest answer at that layer. But the CLI then reports "this project
would render the same settings as the receipt", which is a statement of AGREEMENT between
two files that have nothing to do with each other.

So the verb checks the project id FIRST and refuses:

```
this receipt was written for project 6eccc834-…, not 79c04213-…
```

Proven red by deleting the check: the lane fails with
`a receipt for another project must be refused, not reported as a match`.

## Proof

- `crates/or_cli/tests/commands.rs::a_receipt_says_what_a_delivered_file_rendered_and_whether_the_project_moved_on`
  — a real project, a real clip, the receipt written to a file and read back, agreeing;
  then one clip's noise reduction changed and the receipt naming exactly that clip.
- `::a_receipt_from_another_project_is_refused_rather_than_read_as_agreement`.

Measured on `/Users/meomeo/Movies/10.orproj` (139 clips): `or project audit` piped to a
file, then `or project receipt --sidecar … --project 10.orproj` reports
`139 clip(s) resolved to e7b3e2c3… when this file was delivered` and
`this project would render the same settings as the receipt`. The same receipt against
`11.orproj` is refused by id.

## What this is not

- The receipt digests resolved SETTINGS, not output bytes. A decoder or hardware-encoder
  difference between two machines is invisible to it, and the verb inherits that limit
  rather than papering over it.
- No GUI: the receipt is a CLI-only surface, and the export dialog does not say one will
  be written. The evidence says so instead of implying otherwise.
- No history: the verb reads one sidecar. There is no list of past deliveries, and no way
  to ask "which of my five exports came from this project version".
