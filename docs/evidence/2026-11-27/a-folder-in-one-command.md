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
