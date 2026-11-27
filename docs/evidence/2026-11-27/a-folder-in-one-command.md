# A folder in one command

Date: 2026-11-27
Lanes: `crates/or_cli/tests/commands.rs::a_media_missing_report_names_each_gone_source_and_its_candidates`,
`::relinking_a_folder_applies_one_match_and_refuses_two`,
`::a_batch_relinks_every_source_not_only_the_first`
Criterion: R20 in `docs/specs/features/media-import/spec.md`

## The gap the last round made visible

`docs/features/media-library.md` has declared it for months: "a broad
offline/bulk-relink workflow" is a known gap. The previous round made it worse by
making it honest — `or media list` now says `MISSING SOURCE` on every broken line —
so a project whose folder moved prints forty warnings and offers forty separate
`media relink` commands to fix them.

## Why the obvious fix is wrong

The obvious batch is "match by file name and relink." It is wrong for a reason
that is invisible until it happens: **two cameras both write `clip.mp4`**. A
relink to the wrong one succeeds — the source is available, the clip resolves, the
project has no gap in it — and the picture has silently changed. Every check the
project has would pass. This is the failure mode that looks like success, which is
why the design has to refuse it rather than pick the first path the walk sees.

So the work is split, and the split is the increment:

| verb | what it does | what it refuses |
|---|---|---|
| `or media missing --project P [--search DIR]` | names each gone source, its file name, and the files under DIR with that name | it moves nothing — a report is a read |
| `or media relink --project P --all-from DIR` | relinks the ONE match per gone source | a name that matches twice, naming both paths |

## The two red proofs

**The verb did not exist.** The report lane failed with
`unknown media action; expected probe, list, get, add, relink, remove, or clean-audio`.

**The ambiguity check is load-bearing.** Replacing "one match or skip" with
"the only-or-first candidate" makes the batch lane fail with:

```
nothing may be relinked when the name is ambiguous:
{"relinked":[{"media_id":"92232b3f-…","source":"…/two-copies/a/or-sfx-tick.wav"}],"skipped":[]}
```

One source, one guess, and a project that reports itself healthy. That line is the
whole argument for refusing.

## What the walk is bounded to

`find_files_named` stops at **sixteen levels** and **two thousand entries**. Both
are there because `--search` takes a directory a person types, and the natural
thing to type is `~`. An unbounded walk of a home folder turns "list what is
missing" into the slowest command in the product. Neither limit truncates
silently in a way that lies: the report says which files it found, and a caller
who gets nothing can point at a narrower folder.

## What a five-thousand-item library actually costs

The spec had carried "large-library cache behaviour under thousands of items is
unmeasured" as an open decision. Measurements replace it, taken on 2026-11-27 with a
project built by importing five thousand one-second WAV files:

| measurement | value |
|---|---|
| project file | **4.2 MB** for 5 003 items |
| `load_project_file` | **11 ms** |
| `encode_project` | **5.5 ms** |
| `project save` (write the whole document) | **4 ms** |
| `project rename` (same write) | **4 ms** |
| `media list`, page of 100 | **18 ms** release / **155 ms** debug |
| `media list`, empty project | **2–3 ms** release |
| `media add` at 5 000 items | **59 ms** |
| `media add` at 0 items | **50 ms** |

Two things in that table are the point.

**A debug binary reads about eight times slow.** The first pass measured `media list`
at 155 ms and the read path looked like it grew badly. Splitting it with a throwaway
example against the library showed `open` 11 ms, `query` 0.03 ms and encode 0.03 ms —
so the 155 ms was the unoptimised binary, and the release build answers in 18 ms. A
performance claim taken only against `target/debug` is a claim about the compiler.

**Nothing here scales with the library.** Adding a source costs 59 ms against 50 ms
at zero, and the difference is the document write the feature already had. The 50 ms
floor is the ffprobe. So the reason a large library is not slow is that the expensive
part of every operation is per-file work that never looks at the list.

The WINDOW was measured next, and it produced the round's most useful correction.

| library | first layout |
|---|---|
| 2 000 rows | **371 ms** |
| 5 000 rows | **367 ms** |

The same wall clock for two and a half times the rows. I had expected the opposite
twice over: first that `ListView(children:)` — the eager constructor, not
`ListView.builder` — would build every row, and then that if it did, the cost would
grow with the count. Both were wrong in the same direction: the framework LAYS OUT
lazily even when the constructor eagerly constructs, so the panel was already doing
the right thing while looking like it was not.

The lane that came out of it pins the property rather than the implementation — a
five-thousand-item library must lay out inside a second — and prints
`MEDIA_ROW_LAYOUT rows=5000 elapsed_ms=367` so a later change has a number to beat.
An earlier version of that lane asserted "fewer than 120 row builds" and PASSED,
which is the tell: an assertion that passes before the change it was written for did
not measure the thing it named.

What this does NOT establish: SCROLLING such a list. A widget test mounts and lays
out once; a person drags, and that is a running window.

## What this does NOT establish: the WINDOW at that size. Scrolling five thousand rows
and painting their thumbnails needs a running app, and that is what the gap now says
instead of a blanket "unmeasured".

## The decision had to move into the core

While looking for the app's half of this, I found a reason a button there would
have been a lie: `ProjectFilePicker.openMediaFolderSources` returns a LIST OF FILES
(the picker walks the folder itself), not a directory. So the app can never hand
`--all-from` a path, and a "Relink all" button it grew would have had to apply its
own matching — a second copy of the rule whose difference would be a relinked file
rather than a sentence.

I built that button and then withdrew it. What shipped instead is the piece both
surfaces can share: `match_missing_source(source, candidates) -> MissingSourceMatch`
in `crates/or_core/src/media.rs`, with `One`, `None` and `Ambiguous(paths)`. The CLI
walks and then asks it; the app's picker already produces the candidate list and can
ask the same function through the bridge whenever that control is built.

Two details in the matcher are load-bearing and both have a lane:

- **The same path twice is one candidate**, not an ambiguity. A picker that returned
  a duplicate is not a second copy of the file, and treating it as one would refuse
  a relink that is perfectly well determined.
- **A content URI has no name to match**, so it answers `None` rather than being
  folded into "not found". A SAF document is available by policy (see the previous
  round), so it never reaches the matcher — but the case is stated rather than
  assumed.

Proven red by returning the first match for an ambiguous case:

```
left: One("/a/clip.mp4")
right: Ambiguous(["/a/clip.mp4", "/b/clip.mp4"])
```

## The batch cost, measured so it need not be guessed

20 media files, 20 moves, `--all-from` in one command: **913 ms**, of which most is
one ffprobe per file plus a read and write of the project document per relink. That
is ~45 ms per file and ~1.8 s at forty. It is paid once, when a person has just
moved a folder, so it was measured and left alone rather than optimised — a batched
write would save about a second on an operation nobody runs in a loop.

## The bound that would have lied

The first version of the walk returned whatever it had found when it hit two
thousand entries. The report then said "no file of that name" — a claim about the
WHOLE folder, made after reading part of it. This is the same defect class as the
`or media list` line that described a deleted file: every individual fact true, the
sentence false.

`find_files_named` now returns `NameSearch { found, stopped }`, the entry carries
`search_stopped`, and the plain text says the folder was not read to the end rather
than that the file is absent. Proven red by returning `stopped: false`:

```
the walk must say it stopped:
{"missing":[{"candidates":[],"file_name":"or-sfx-tick.wav",…,"search_stopped":false}]}
```

## The revision question, and what the second lane actually proves

My first draft of this page claimed a trap: that a batch reusing one session would
be refused on its second file as a stale-base conflict. I built the mutant and it
did not compile, which turned out to be the interesting part — `save()` sets
`last_saved_project = current_project` (`crates/or_core/src/project_session.rs:384`),
so a session that saves advances its own base. There was no trap, and the claim was
wrong.

What the two-source lane proves is smaller and true: a batch really does relink both
files, and the project reports no gaps afterwards. That is the property a caller
needs — "one command fixes the whole folder" — and it is the one a version that
stopped after its first success would fail. Keeping the wrong explanation in the
page would have been the exact defect this project keeps finding: a sentence
asserting a guarantee that nothing tests.

## Proven red: the second lane's own value

It is the lane that would catch "relink the first match and stop", which is the
shape a loop written too carefully takes (a `break` after one success, an early
return on the first error). Two sources make that visible; one cannot.

## Surface agreement

Adding a verb means adding it in four places, and the previous rounds of this work
established lanes that check three of them:

- the dispatcher (`"missing" => run_media_missing(...)`),
- the refusal sentence (`… add, relink, missing, remove, or clean-audio`),
- the help block (two `or media relink` lines and one `or media missing` line).

`every_noun_help_and_refusal_name_the_same_surface` and
`every_flag_a_timeline_usage_line_prints_is_a_flag_that_verb_accepts` both pass
with the new verb, which is the point of having them: the third place is the one
that gets forgotten.

## What this does NOT establish

- Matching is by FILE NAME only. A file that was also renamed is not found, and
  saying "no file of that name" is the honest answer rather than a guess at
  similarity.
- There is no `--dry-run`. The report is the dry run.
- It does not watch the filesystem; a person runs the report after moving a folder,
  which is when they know they moved it.
