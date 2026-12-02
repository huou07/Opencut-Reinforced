# A warning that explained half its cases

**Date:** 2026-12-03

## How it surfaced

CI's `Rust checks`, on a runner where the workflow sets `OR_FFMPEG_PATH` to a helper
outside the linked loader path:

```
thread 'export_formats_says_which_program_answered_and_warns_when_it_is_not_the_packaged_one'
panicked at crates/or_cli/tests/commands.rs:5763:
the warning must say why the rows do not describe this product: OR_FFMPEG_PATH named
`/home/runner/work/_temp/ffmpeg`. These rows describe that program; whether it is the one
a packaged release ships is not something this verb can check
```

The lane requires every non-packaged answer to carry the sentence "export writer links".
It is not an environment-only failure and it is not a host quirk: the lane was right.

## The defect

`or export formats` reports what a program on the machine can encode, and refuses to let
that be read as what OR can export. It had two warnings, and only one explained the reason:

| provenance | warning before | says why? |
|---|---|---|
| `path` | "no packaged FFmpeg sits beside this binary … **The export writer links its OWN FFmpeg**, so these rows describe a different build" | yes |
| `override` | "OR_FFMPEG_PATH named `X`. These rows describe that program; whether it is the one a packaged release ships is not something this verb can check" | **no** |

The `override` warning says the rows are about a different program and that this verb
cannot prove which one a release ships. Both true, and neither is the reason a reader
needs. The reason is the same in both cases and structural: **the export writer links its
own FFmpeg**, so `OR_FFMPEG_PATH` changes what this verb *reports* and does not change what
this program can *export*. A person who sets the override by hand is exactly the person
most likely to over-read the rows.

## The fix

One sentence added to the `override` arm, naming the same structural reason the `path` arm
names. Verified both ways on this host:

```
$ or export formats --json | jq -r .provenance        → path
$ or export formats --json | jq -r .caution           → "… The export writer links its OWN FFmpeg …"

$ OR_FFMPEG_PATH=/usr/bin/ffmpeg or export formats --json | jq -r .provenance  → override
$ OR_FFMPEG_PATH=/usr/bin/ffmpeg or export formats --json | jq -r .caution     → "OR_FFMPEG_PATH
  named `/usr/bin/ffmpeg`. … The export writer links its OWN FFmpeg, so an override changes
  what this verb REPORTS without changing what this program can export"
```

and both states of the lane green:

```
cargo test -p or_cli --test commands export_formats                          → 1 passed
OR_FFMPEG_PATH=/usr/bin/ffmpeg cargo test … export_formats_says             → 1 passed
```

The second run is the one that matters — it reproduces the CI condition locally instead of
waiting for the runner to say it again.

## Not claimed

That this was the only place the two arms disagreed. `provenance` also drives `packaged`
and the `schema_version: 2` document, and no lane compares the two warnings to each other;
this one compares each to a required phrase. A rule such as "both non-packaged arms must
name the writer's own linkage" would have caught it without anybody reading the sentence.
