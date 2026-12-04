# A file that had a name, and a banner that named a tool

Date: 2026-11-28
Host: Debian, i5-13500T
Crates: `or_media`, `or_app_bridge`, `apps/or_app`

## What was wrong

Deleting a clip's source file and asking the viewer for a frame produced a banner
reading:

```
FFmpeg operation failed: No such file or directory
```

Those are the decoder's own words. They name the library that noticed the
problem, not the file that has one, and they do not say what a person can do —
which for this failure is one of exactly two things, and the two are different.

Two independent defects made that sentence reach the screen:

1. **The decoder could not say which failure it was.** `format::input` returns a
   generic FFmpeg error, and "this file does not exist" and "this file is not
   video" arrive in that same class. Every surface that wanted to tell them apart
   would have had to match on English.
2. **The viewer never read the error code at all.** `_acceptState` assigned
   `_error = state.errorMessage` and drew it; `state.errorCode` was carried
   through the bridge, the FFI and the Dart model and then ignored.

Measured with a lane that renders a program whose only clip points at a path that
does not exist:

```
PROBE code=Some("MEDIA_DECODE_FAILED") message=Some("FFmpeg operation failed: No such file or directory")
```

## What shipped

**`crates/or_media/src/decoder.rs`** — `DecodeError::SourceMissing`, a variant of
its own, returned from `open_input` before the demuxer is asked:

```rust
if !self.path.exists() {
    return Err(DecodeError::SourceMissing);
}
```

Asked before opening rather than mapped from the error afterwards, because after
the fact the two cases are the same string.

**`crates/or_app_bridge/src/preview.rs`** — `decode_error` stopped being an
`Option<String>` and became `Option<DecodeFailure>`, a two-kind record:

```rust
enum DecodeFailureKind { Missing, Unreadable }
struct DecodeFailure { kind, code: &'static str, detail: String }
```

Two kinds and not one per `DecodeError` variant: the banner has to name an action,
and the only two different actions are "find the file" and "replace the clip". The
engine's own words are kept in `detail` for a bug report and never shown.

**`apps/or_app/lib/project/project_error_message.dart`** — `previewErrorMessage`,
one table keyed by code, and the banner now asks it. `PREVIEW_CANCELLED` and the
generation codes return `null`: dragging the playhead replaces its own requests, so
a cancelled request is ordinary and a red line on every gesture is a line people
learn to ignore.

## The four mutants

| mutant | result |
|---|---|
| the old single `MEDIA_DECODE_FAILED` code and the raw detail as the message | both preview lanes RED — `a file this host cannot see is its own code` |
| `SourceMissing` classified as `Unreadable` | the missing lane RED, the unreadable lane still green |
| the banner reads `state.errorMessage` again | banner lane RED — `Actual: 'FFmpeg operation failed: No such file or directory'` |
| `PREVIEW_CANCELLED` maps to a sentence | cancellation lane RED — `a drag replaces its own request and that is not a failure` |

The second mutant is worth keeping: it shows the two preview lanes are not one
lane counted twice, because only the missing one moves.

## What this does NOT establish

- Not a decode fix: a file that is present and refused still fails, and the
  sentence says so. Nothing here makes a broken file play.
- No relink from the banner. It names the move; the library row is where relinking
  happens, and the batch that does it lives in `or media relink --all-from`.
- The audio path has codes of its own (`AUDIO_OUTPUT_UNAVAILABLE`,
  `AUDIO_STARTUP_TIMEOUT`, …) and still reaches a person through the same
  `errorMessage` field, with the bridge's sentences rather than a table. That is
  unmapped work, not corrected work.
- The banner shows two lines and truncates; a longer sentence is judged by whether
  its first clause names the action, which is a design rule this page states and
  does not measure.
