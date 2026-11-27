# Seventeen refusals, one sentence

Date: 2026-11-27
Lane: `apps/or_app/test/export_flow_test.dart::every refusal code the bridge returns reads as a sentence`
and `apps/or_app/test/job_center_test.dart::one code reads the same in the centre and the panel`
Criterion: AC16

## The count

`crates/or_app_bridge` can return seventeen distinct codes from an export. The
app mapped exactly one:

```
lib/shell/export_flow.dart:392   if (job.errorCode == 'EXPORT_GATE_BUSY') { … }
                                 return job.message.isEmpty ? 'Export failed' : job.message;
```

The other sixteen reached the person as whatever string the bridge wrote, and
those strings are written for whoever is reading a log:

| code | what the app showed |
|---|---|
| `EXPORT_EMPTY_TIMELINE` | add timed timeline content before exporting |
| `SEQUENCE_FRAME_RATE_REQUIRED` | set the sequence frame rate before exporting |
| `REVISION_CONFLICT` | the project changed before export started; refresh and retry |
| `FFMPEG_UNAVAILABLE` | (a bare identifier as the message) |
| `EXPORT_JOB_NOT_FOUND` | the export job is no longer available |

The first two are instructions to the person who composed the programme, delivered
to the person who pressed Export. The fourth is not a sentence at all.

## The second surface

`OrJobEntry.failureMessage` is built in `_jobEntries()` from
`job.failureMessage` — so the job centre, which draws the same refusal beside the
project's name, printed the engine's text too, and would have kept doing it after
the panel was fixed. Two surfaces for one code is the shape the project lifecycle
already names (`PROJECT_FILE_CHANGED` read two ways depending on which button
produced it).

Both now read one table:

```dart
String? exportRefusalSentence(String code) => switch (code) { …  _ => null };
```

`null` for an unknown code is deliberate. The panel composes it as
`exportRefusalSentence(code) ?? job.message` and the shell as
`exportRefusalSentence(job.errorCode) ?? job.failureMessage`, so a code this build
has never seen still shows something, and the lane's explicit `isNull` assertion
means a new code is visible rather than silently folded into an apology.

## Why the mapping belongs in the app and not the bridge

The bridge is the wrong place by the rule the project already follows: it prints
one sentence per code and the app decides how to say it. Moving the wording down
would mean a bridge string that has to be rewritten for a UI it does not know it
has. The `message` field stays — it is what a CLI or a log needs — and stops being
what a person reads.

## Proven red, twice

| mutant | result |
|---|---|
| no `EXPORT_EMPTY_TIMELINE` entry | `Expected: 'There is nothing to export yet — add a clip to the timeline first.' / Actual: 'the engine sentence this code used to show'` |
| same, seen from the centre | `Expected: not null / the table must know this code` |

The first lane asserts both halves for all seventeen codes — that the sentence is
the table's, and that the engine text did not win — so a fallback that happens to be
readable cannot pass by accident.

## What this does NOT establish

- It covers the codes the export BRIDGE returns. `or_core` has more error codes
  (audio, captions, assets, compositions) and they reach the app through other
  paths with their own wording; the same audit has not been run for them.
- It proves the app has a sentence for each code, not that each sentence is right.
  The wording is a first draft written from the message each code carries.
- `FFMPEG_UNAVAILABLE` carries a bare identifier as its `message`, which the table
  now hides. Anything else that reads `message` — a CLI caller, a log — still sees
  the identifier, and that is unchanged.
