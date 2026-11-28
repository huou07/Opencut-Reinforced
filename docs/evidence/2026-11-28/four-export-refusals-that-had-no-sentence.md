# Four export refusals that had no sentence

Date: 2026-11-28
Host: Debian, i5-13500T

## The claim and the audit

`apps/or_app/lib/shell/export_flow.dart` carried this paragraph beside the table:

> Every code the export bridge can return has a sentence here, not just the one that
> happened to be noticed.

An audit of `crates/or_app_bridge/src/preview.rs` found four codes the table did not
answer:

```
EXPORT_QUEUE_FULL            a job submission when the queue is full
EXPORT_JOB_CAPACITY          a job submission when the history is full
EXPORT_RUNTIME_UNAVAILABLE   a job submission during shutdown
EXPORT_CANCELLED             a job cancelled through ExportFailure::cancelled()
```

A person saw the engine's own words for each: "export job history is full; wait for
active work to finish" is a log line, not an answer to somebody who pressed Export.

## Why the earlier audits missed them

There are THREE shapes that carry an export code:

| shape | where |
|---|---|
| `ExportResponse::failure("CODE", ...)` | a request refused before a job exists |
| `("CODE", "message")` tuples | `JobSubmitError` return, inside the request handler |
| `ExportFailure::new("CODE", ...)` / `::cancelled()` | a failure once the job is running |

The previous round's audit grepped the first shape and the second shape's predecessors.
The submit tuples and the constructor-only codes were outside it. An audit that models
the shapes it expects finds the codes it expects.

## What shipped

Four sentences, each naming the move:

| code | the sentence |
|---|---|
| `EXPORT_QUEUE_FULL` | another export is already queued or running; wait for it, then export again |
| `EXPORT_JOB_CAPACITY` | this window has run as many as it remembers; wait, then export again |
| `EXPORT_RUNTIME_UNAVAILABLE` | the engine is shutting down; reopen the project and export again |
| `EXPORT_CANCELLED` | that export was cancelled before it finished, so nothing new was written |

## The lane, and the extractor that had to be rewritten twice

`crates/or_app_bridge/tests/export_refusal_sentences.rs` reads every ALL-CAPS literal
that names an export out of the bridge's source and requires one in the app's table.

Two earlier versions of the extractor were WRONG in a way the lane itself reported:

1. Line-prefix matching (`ExportResponse::failure("`) — found 4 codes, because the
   literal usually sits on the line AFTER the call. The floor assertion caught it.
2. Text scanning after each opener — found 5, missing the two that are built by a
   constructor whose name ends the line.

The shipped version stops modelling the shapes: a refusal code is all capitals and
underscores, a message in that file never is, so the shape IS the filter. That is the
lesson — an extractor that knows the shapes it wrote will always miss the shape it did
not write.

## The mutant

| mutant | result |
|---|---|
| delete the three submit clauses | `a person would read the engine's own words for ["EXPORT_QUEUE_FULL", "EXPORT_JOB_CAPACITY", "EXPORT_RUNTIME_UNAVAILABLE"]; add them to exportRefusalSentence` |

## What this does NOT establish

- A code with a sentence is not a code whose REFUSAL is reasonable: `EXPORT_QUEUE_FULL`
  now reads well and still means an export was refused rather than queued. The queue
  this build ships inside the job makes that path a legacy one, which the comment in
  `exportJobLabel` already records.
- The lane reads literals, so a code built by `format!` or passed through a variable
  would be invisible to it.
- `EXPORT_GATE_BUSY` is named as an exception: it is the OLD host's busy answer, kept
  for a stale host. The reverse lane was DELETED rather than tuned, because codes also
  reach a job through `ExportFailure` and the derivation could not be made exact.
