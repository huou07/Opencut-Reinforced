# The banner that showed Rust

**Date:** 2026-12-02
**Defect:** 14 of the preview's 21 error codes had no sentence, and the banner's fallback is the
engine's own message — so a person dragging the playhead saw Rust debug lines.

## What a person saw

`previewErrorMessage` in `apps/or_app/lib/project/project_error_message.dart` ends with

    _ => message,

and `message` is the engine's prose. For most preview codes that prose is a debug line:
`negative time`, `clock overflow`, `preview request was superseded`. The banner draws over the
picture while somebody is scrubbing, so this is the most-seen sentence surface in the app.

Covered until now: the codes that were easy to think of — a missing source, a decode failure, a
renderer that could not open. Uncovered: every one that describes the ENGINE getting confused
about time or about its own state.

## Why nothing caught it

`crates/or_app_bridge/tests/refusal_sentences.rs` holds the gate for the COMMAND table. The file
`project_error_message.dart` holds TWO tables — `projectErrorMessage` and `previewErrorMessage` —
and only the first was read. The comment at the top of the gate even says "the window turns a
refusal code into a sentence in ONE table", which was true when it was written and stopped being
true when the banner table was added.

## The fix

Seventeen codes now answer with something a person can act on: a playhead before the sequence
start, a sequence with no frame rate, a shutter nested inside a shutter, a transition longer than
the clips it joins, an audio engine that lost step. Where the engine's own sentence was a Rust
debug line, the sentence says what happened and the next step.

A new lane, `every_preview_code_has_a_sentence_in_the_banner_table`, reads the preview's source
for every code it can hand the banner and requires each to appear in the banner table. The
`EXPORT_*` codes are excluded BY NAME with the reason stated: they are answered by the export
panel in `export_flow.dart` and never reach the viewer.

## Two reader bugs, both found by running it

1. **Line by line.** The first reader walked `source.lines()`, and `PreviewError::new(` and its
   code sit on DIFFERENT lines wherever rustfmt wraps them — so it silently missed the shutter
   and nested-sequence codes and then reported that "the preview's codes must still be found"
   with a list of only 24. The floor assertion is what said the reader was broken rather than the
   table.
2. **A prefix that was no longer a grouping.** Widening the COMMAND gate to every code made
   `MEDIA_SOURCE_BUDGET_EXCEEDED` look stale in the command table, because the staleness check
   filters by the `MEDIA_` prefix. It is a preview code that happens to share the prefix; the
   exclusion is now by name with the reason written down.

## Proven red

With `SHUTTER_NESTING_TOO_COSTLY` renamed out of the banner table:

    the viewer banner would show the engine's own words for ["SHUTTER_NESTING_TOO_COSTLY"]

## What this does NOT claim

- **Corrected the same day:** this page first said the EXPORT_* table in `export_flow.dart` was
  ungated. That was wrong. `crates/or_app_bridge/tests/export_refusal_sentences.rs` has gated it
  since before this change, and `crates/or_app_bridge/tests/project_refusal_sentences.rs` gates
  the project host's six codes too. So the app has FOUR sentence surfaces and four gates, and
  the banner was the one that had none. Writing "still ungated" without running
  `ls crates/or_app_bridge/tests/` is the same mistake as the gate itself: a claim about a file
  made without reading the file.
- The sentences are written from the codes and their engine messages, not from watching each
  failure happen. Three of them (the audio trio) describe states I have not reproduced on this
  host.
