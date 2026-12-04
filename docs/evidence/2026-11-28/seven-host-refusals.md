# Seven host refusals that read as engine fragments

Date: 2026-11-28
Host: Debian, i5-13500T

## The measurement

The window's sentence table answered the command refusals it had been taught and none of
the PROJECT HOST's. A scan of `crates/or_app_bridge/src/api/project.rs` for
project-level codes found six the host's error mapping writes plus two the transcription
path writes, and the table answered **one** of them (`PROJECT_INSTANCE_MISMATCH`, via the
export table):

```
PROJECT_HOST_UNAVAILABLE    "project host state is unavailable"
PROJECT_CLOSING             "project host is closing"
PROJECT_UNAVAILABLE          the host is not answering
PROJECT_SESSION_MISMATCH    "The transcription request belongs to another project session."
PROJECT_REVISION_CONFLICT   "The project changed before transcription started."
PROJECT_ID_MISMATCH          a command aimed at another project
PROJECT_INSTANCE_MISMATCH   a project reopened since the action was prepared
```

Six of the seven had no sentence in the project table. Each reached a person as the
engine's own fragment, and "project host is closing" beside a save button that has
already been pressed is the kind of sentence that makes an ordinary desktop event look
like a malfunction.

## What shipped

Seven clauses in `projectErrorMessage`, each saying whether the work survived and what
to do:

| code | the sentence's claim |
|---|---|
| `PROJECT_HOST_UNAVAILABLE` | save and reopen; nothing on disk changed |
| `PROJECT_CLOSING` | the action did not run; wait for the window to finish |
| `PROJECT_UNAVAILABLE` | close and reopen to reconnect |
| `PROJECT_SESSION_MISMATCH` | prepared for a project no longer open here; reopen |
| `PROJECT_REVISION_CONFLICT` | the project changed; state refreshed, try again |
| `PROJECT_ID_MISMATCH` | belongs to another project; reopen this one |
| `PROJECT_INSTANCE_MISMATCH` | reopened since prepared; state refreshed |

## The lane, and the extractor mistake it avoided

`crates/or_app_bridge/tests/project_refusal_sentences.rs` scans the project API for
project-level literals and requires a sentence for each.

The FIRST version of that extractor modelled the functions — it read only the body of
`host_error` — and found 4 of the 8. That is the same mistake the export refusal lane had
made an hour earlier, where modelling the shapes found 4 of 18. The shipped version scans
the whole file, which is the lesson: an extractor that knows the shapes it wrote will
always miss the shape it did not write.

## The mutant

| mutant | result |
|---|---|
| delete the `PROJECT_CLOSING` clause | `a person would read the engine's own words for ["PROJECT_CLOSING"]; add them to projectErrorMessage` |

The first attempt at the mutant was a no-op: `sed` on the pattern `'PROJECT_CLOSING' =>`
failed because `dart format` had folded the clause onto one line, so the assertion in my
edit script aborted before writing and the lane stayed green. The mutant that shipped
deleted the line by number after reading the formatted file.

## A defect this round found in the previous round's commit

AC15 was appended to `docs/specs/features/agent-workspace/spec.md` under "Non-goals and
rejected alternatives" rather than "Acceptance criteria" — it was inserted by matching
the first `- **AC12**` and the file's sections had moved. A criterion filed as a
non-goal is a criterion no gate will read. It now sits in the acceptance criteria, and
the host-refusal rule was appended to it there.
