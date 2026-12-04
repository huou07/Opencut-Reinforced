# Seventeen codes a person could read as engine prose

Occurred: 2026-11-30

## The measurement

The bridge maps fifty `OperationErrorCode` variants onto wire codes. The app's one sentence
table answered thirty-three of them. Seventeen had no sentence, so what reached a banner was the
engine's own lowercase line — `expected project revision is stale`, `unsupported command schema`,
`there is no project change to undo`.

The gate that exists for this (`crates/or_app_bridge/tests/refusal_sentences.rs`) only checked
codes whose variant name starts with `Timeline` or `Media`, on the argument that those are the
ones a person can act on. That argument holds for which codes deserve a bespoke sentence. It does
not hold for whether the WINDOW can say anything: a revision conflict, an empty undo and a
half-updated install are all things a person meets.

| code | what it used to read like |
|---|---|
| `REVISION_CONFLICT` | "expected project revision is stale" |
| `HISTORY_CONFLICT` | "the change this one was made on top of is no longer the current one" |
| `NOTHING_TO_UNDO` / `NOTHING_TO_REDO` | "there is no project change to undo" |
| `UNKNOWN_COMMAND` / `UNSUPPORTED_COMMAND_SCHEMA` | "unsupported command schema" |
| `UNKNOWN_QUERY` / `UNSUPPORTED_QUERY_SCHEMA` | "unsupported query schema" |
| `EMPTY_TRANSACTION` / `COMMAND_NOT_ALLOWED_IN_TRANSACTION` / `UNSUPPORTED_TRANSACTION_SCHEMA` | the engine's own prose |
| `JOB_NOT_FOUND` | "job was not found" |
| `TRANSCRIPTION_BUSY` / `MODEL_DOWNLOAD_BUSY` | the engine's own prose |
| `HISTORY_STORAGE_FAILURE` / `REVISION_OVERFLOW` | the engine's own prose |
| `INVALID_ARGUMENTS` | "operation arguments are invalid" |

All seventeen now have a sentence, grouped where one answer serves several: the three
protocol-mismatch codes say the app and its engine are different versions and name the fix; the
two busy codes say another job is running; the transaction codes say the group has to be applied
one edit at a time.

## The gate had a hole of its own

The reader that collects the table's codes took the FIRST quoted string on each line. A grouped
arm — `'A' || 'B' || 'C' => …` — therefore had its second and third codes silently unchecked.
Three transaction codes sat in the table looking covered by a check that could not see them.

The reader now walks every quoted string on a line, and a new lane feeds it the real table and
asserts it sees the MIDDLE and LAST names of a grouped arm. That lane is the one thing here that
could fail for the right reason after a future edit.

## Why this is not cosmetic

Every one of these codes can reach a banner: the shell handles `REVISION_CONFLICT` in its own
branch, but the other sixteen arrive wherever a project action reports its failure. The table's
own doc comment states the rule — "codes that the user can act on get a sentence with the next
step; anything else falls back to the gateway's own message so a specific failure never hides
behind a generic one" — and the fallback is correct only when the gateway message is a sentence,
which for an engine refusal it is not.

## What this does NOT claim

* **The gate still checks only `Timeline`/`Media` variants.** Widening it to every variant would
  demand a sentence for codes that a person never sees (internal transaction limits, decode
  bookkeeping). What changed is the table, not the scope of the demand.
* **The sentences are not translated.** They are English strings beside the English engine, and
  localisation remains a separate concern this build does not have.
