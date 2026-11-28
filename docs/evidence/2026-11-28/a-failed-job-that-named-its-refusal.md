# A failed job that could name its refusal

Date: 2026-11-28
Host: Debian, i5-13500T
Crates: `or_core` (jobs, application), `or_app_bridge`, `apps/or_app`

## What was wrong

The previous rounds taught the preview banner and then the mixer to say which
failure had happened. The export job centre was the remaining surface with the same
shape, and the audit that found it also found why it had no sentence to show:

```rust
pub struct JobFailure { message: Option<String> }          // no code
pub struct JobSnapshot { …, failure_message: Option<String> } // no code
```

and the status answer, which is what the job centre reads:

```rust
ExportResponse::success("Export status.", snapshot)  // error_code always ""
```

So a failed export arrived as an empty `error_code` and
`the encoder refused the frame: …` — a sentence written for whoever wrote the
encoder, shown to a person who wanted to know what to do.

Every other export refusal already had a sentence in
`apps/or_app/lib/shell/export_flow.dart`; the one code that never reached it was the
one a *job* produces, because a job had nowhere to keep a code.

## What shipped

- `JobFailure::with_code(code, message)`, with an accessor pair, and
  `failure_code: Option<String>` on both the record and the snapshot. A failure
  that carries only a message keeps `None`: inventing a code would name a refusal
  nobody made.
- `ExportResponse::status(message, job)` — the answer to a status request now
  reports the job's code when the job failed. `succeeded` stays true because the
  question was answered.
- `ExportFailure` in `preview.rs`: the export path returns a record with a
  `&'static str` code, its detail, and a `cancelled` flag. The code is decided
  where the failure happens, which is the only place that knows which refusal it
  was: `EXPORT_MEDIA_DECODE_FAILED`, `EXPORT_ENCODE_FAILED`,
  `EXPORT_PUBLISH_FAILED`, `EXPORT_RENDER_STOPPED`, `EXPORT_RENDER_OUT_OF_ORDER`,
  `EXPORT_DURATION_INVALID`, `EXPORT_AUDIO_BUDGET_EXCEEDED`,
  `EXPORT_AUDIO_BLOCK_INVALID`, `EXPORT_DESTINATION_NOT_WRITABLE`.
- Eight new sentences in the app's table, each naming a move.

## A duplicate this round found and removed

The bridge view first read the job's `failure_code` as a fallback beside
`response.error_code`. A mutant that made the view ignore the record **survived**:
`ExportResponse::status` had already copied the code into `error_code`, so the
fallback was a second implementation of one rule. It was deleted rather than kept
with a comment. That is the fifth time a surviving mutant has been the finding.

## The mutants

| mutant | result |
|---|---|
| the record drops the code its body chose | `left: None / right: Some("EXPORT_MEDIA_DECODE_FAILED")` |
| a status answer reports no code | `left: "" / right: "EXPORT_MEDIA_DECODE_FAILED"` |
| the app's table falls through for the decode code | `EXPORT_MEDIA_DECODE_FAILED must read as a sentence a person can act on` |
| the view reads the record instead of `error_code` | **SURVIVED** — the duplicate was removed |

## What this is not

- Not exhaustive: the codes cover the failures this build names. A failure from a
  path not listed falls to `EXPORT_REQUEST_FAILED`, whose sentence is generic.
- The sentences are assertions about what helps. No lane plays a real failed decode
  end to end and confirms the job centre reads the new sentence; the lanes drive
  the record, the status answer and the table separately.
- `EXPORT_CANCELLED` is never reported as a code: a cancelled job's record says
  `Cancelled`, and a refusal code there would name work nobody refused.
