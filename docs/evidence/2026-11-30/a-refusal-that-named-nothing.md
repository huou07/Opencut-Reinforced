# Two refusals that named nothing, and one that named the wrong thing

Occurred: 2026-11-30

Four commands were asked the same question — *if this is refused, what will a person read?* — and
three of them answered `operation arguments are invalid`.

## The four

| verb | the mistake | before | after |
|---|---|---|---|
| `timeline insert-text --track <a VIDEO track>` | a clip kind with no track kind | `INVALID_ARGUMENTS` / "operation arguments are invalid" | `TIMELINE_CLIP_KIND_INCOMPATIBLE` / "that kind of clip cannot sit on that kind of track" |
| `timeline link --clip <one id>` | a group of one | **nothing at the time**, then `STORAGE_FAILURE` on the NEXT command | `TIMELINE_LINK_NEEDS_ANOTHER_CLIP` / "a link holds at least two clips, so one clip has nothing to be linked to" |
| `timeline sequences create --name ''` | a blank name, a 201-byte name, a reused id, a full registry | one `INVALID_ARGUMENTS` for all four | four codes, four sentences |
| `timeline plan` | no frame rate / no content | one "no frame rate or no content" | two sentences naming which, and what to do |
| `timeline add-marker --at -1/1` | a marker before the start | `INVALID_ARGUMENTS` / "operation arguments are invalid" | `TIMELINE_MARKER_TIME_INVALID` / "a marker cannot sit before the start of the timeline" |
| `timeline add-marker --label '  '` | a blank label, or one over 256 bytes | the same one code | `TIMELINE_MARKER_LABEL_INVALID` / "a marker needs a label of 1 to 256 bytes" |

## The one that mattered most

`timeline link --clip <one id>` did not refuse at all. It wrote a project its own writer refuses,
so the failure arrived **one command later**:

```text
$ or timeline link --project p.orproj --clip <one id> --json
$ or timeline insert-text …
{ "code": "STORAGE_FAILURE",
  "message": "project document is invalid: project schema version 17 data is invalid" }
```

`ProjectTimeline::validate` has refused a group of one since the feature landed, and its own
comment says why — *"it is refused here so no later command has to reason about it"* — but
`apply_timeline_clips_link` checked only that the named clips **exist**. Validation at the writer
is a net, not a door: it catches the state after the command has already been reported as done.

The lane proves the door and the two legal neighbours: one clip refused with the project
**unchanged**, two clips forming a group, and a third joining that group by naming only itself —
the case a rule that counted the NAMED clips would have refused.

## The line between a bad argument and a wrong pair

The first attempt at the clip-kind refusal returned the new code for a compound clip on an audio
track, and the existing lane failed — correctly. A compound clip carries VISUAL settings, so an
audio track refuses it one check earlier, as a bad settings block. Two lanes that already existed
(`clips::video_visual_settings_…`, `recut::a_keyframe_past_the_new_end_…`) pin that split:

* a settings block that cannot be valid for its **own** track is a bad argument;
* a clip **kind** with no track kind is a wrong pair.

## What the lanes hold

| claim | lane |
|---|---|
| a kind with no track is refused by the pair, not by the arguments | `a_title_on_a_video_track_is_refused_by_the_pair` (**proven red**) |
| a link of one is refused where it is asked for, and the project is untouched | `a_link_of_one_clip_is_refused_where_it_is_asked_for` (**proven red**) |
| three ways to fail a name are three sentences | `a_sequence_refuses_a_name_it_cannot_show` (**proven red**) |
| a project with nothing to plan says which nothing | `a_project_with_nothing_to_plan_says_which_nothing` (**proven red**) |

## A lane can be too WIDE as well as too narrow

`timeline_marker_commands_validate_bounds_duplicates_and_transactions` accepted
`InvalidArguments` **or** `TimelineMarkerIdAlreadyExists` for all four malformed marker rows,
which meant it could not tell a wrong time from a wrong label from a duplicate id. Giving each
mistake its own code made that looseness visible; the lane now pairs every fixture with the ONE
code it should answer, and the duplicate case is pinned as a duplicate rather than "one of two".

The fourth row is the exception that proves the rule: an unknown FIELD is refused by serde before
any marker validator runs, so it is `InvalidArguments` — the bad argument really is the argument.

## What this does NOT claim

* **The engine's validator keeps its rules.** It runs on every read, because a hand-edited file is
  a door no command closes. What changed is that the commands reach the same refusal FIRST.
* **Not every `INVALID_ARGUMENTS` in the tree was audited.** These four were found by running the
  verbs and reading what came back, which is the only method that finds them.
