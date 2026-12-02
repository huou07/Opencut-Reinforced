# A guard that compared spellings

**Date:** 2026-12-02
**Defect:** `clean_audio` refused a destination that EQUALS its source, by comparing two `Path`s.
Two spellings of one file are two `Path`s, so the refusal was bypassable — and the filter opens its
destination, so the source is truncated before the work begins.

## How it surfaced

Found by asking the export question again in a different place. That morning I fixed an export that
replaced a file the project reads; the same shape is "a command that writes over the file it reads",
and `media clean-audio` is a command that takes `--source` and `--out`.

The guard in `crates/or_core/src/audio_cleanup.rs` was:

    if request.destination.as_os_str().is_empty()
        || request.destination == request.source
        || request.destination.is_dir()
    { … InvalidArguments }

Driven on this host with a real 2-second WAV:

    $ or media clean-audio --source /tmp/cb/audio.wav --out /tmp/cb/audio.wav
    -> INVALID_ARGUMENTS                       (refused, as intended)

    $ or media clean-audio --source /tmp/cb/audio.wav --out /tmp/cb/sub/../audio.wav
    -> CLEANUP_GENERATION_FAILED
    after: the file is GONE

**The second spelling passed the equality check.** ffmpeg opened `…/sub/../audio.wav` as its output,
which truncated the source, and then the filter failed — leaving nothing. The refusal that is supposed
to protect the source was protecting only one of its names.

## Fixed

    fn names_the_same_file(left: &Path, right: &Path) -> bool {
        match (std::fs::canonicalize(left), std::fs::canonicalize(right)) {
            (Ok(left), Ok(right)) => left == right,
            _ => left == right,
        }
    }

`canonicalize` resolves `..` and symlinks and needs both paths to exist — which they do in every case
that can be destructive. When either does not exist there is nothing to replace, so the literal
comparison is the right fallback rather than a loosened one.

Re-running the exact bypass: **`INVALID_ARGUMENTS`, source preserved.** The exact-spelling case is
still refused, and an unrelated existing destination is still allowed.

## Two lanes

- `a_destination_that_is_the_source_under_another_spelling_is_refused` — asserts the two spellings
  differ as paths, resolve to one file, and that the call is refused with the source's BYTES intact.
  **Proven red** by restoring the `Path` comparison: `left: GenerationFailed / right: InvalidArguments`
  — and that code is itself the finding, because `GenerationFailed` is what "the file was truncated
  before the filter gave up" looks like from the outside.
- `a_destination_that_is_a_different_file_is_still_allowed` — the guard must not become "no clean-up
  may write where a file exists". It asserts `!names_the_same_file(…)` and does not assert the
  cleanup's outcome, because this host may or may not have a usable ffmpeg and the claim is about the
  PATH CHECK.

## The pattern, now seen three times in one day

1. `Nv12ScratchPool::give_back` compared a SIZE and then skipped the bound its sibling had.
2. Export compared a destination's extension and never asked whether it was a source.
3. `clean_audio` compared two `Path`s and never asked whether they named one file.

Each is a rule stated in one place and applied in a narrower form than it was written. The specific
lesson here: **a path equality check is a check on how a person typed something.**

## What this does NOT claim

- That `names_the_same_file` catches every alias. It resolves symlinks, not hard links or bind
  mounts; two directory entries for one inode still pass.
- That other commands with a source and a destination are covered. `media clean-audio` is the one
  examined; the same question was not put to every verb that takes two paths.
- That a failed cleanup never truncates a destination that is NOT the source. It still can: ffmpeg
  opens its output before it validates its input chain, so an unrelated existing result is lost on a
  failure. That is a separate defect and is NOT fixed here.
