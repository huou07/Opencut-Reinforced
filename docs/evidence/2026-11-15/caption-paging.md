# 2026-11-15 — a caption past the hundredth could not be restyled

Date: 2026-11-15
Fixed in `558a18e7`

## What the assistant had to do

`videos/bai-toan-83-5phut/build/assemble.mjs` carries this comment:

> `timeline set-text` only reaches the first 100 clips of a track (a real limit in
> this build), so a long cue list is split into consecutive chunks of at most 100,
> each imported onto its own caption track. Cues on different tracks never overlap
> in time, so the viewer sees one subtitle at a time exactly as if they shared a
> track.

The result is a 124-cue narration appearing as **two caption tracks** in the
timeline panel, plus a per-track loop in the script, plus the style pass having to
re-read every track to restyle what it just imported. A person opening the project
sees two caption tracks for one logical subtitle sequence.

## Reproduction

130-cue SRT imported with `timeline import-captions`, then `timeline set-text` on
cue 120 with a distinctive size and offset:

```
$ or timeline set-text --track <caption> --clip <cue-120> --size-pt 17 --offset-y -333 --json
{"error": {"category": "usage", "code": "INVALID_ARGUMENTS",
           "message": "the clip is not on that track"}}
```

The clip is on that track. `timeline clips --offset 100` returns it.

## Root cause

`crates/or_cli/src/commands.rs`, the `set-text` arm, requested one page and
searched it:

```rust
let page = timeline_query(&path, attached, "timeline.clips",
    json!({ "track_id": track_id, "offset": 0, "limit": MAX_TIMELINE_CLIP_PAGE_SIZE }), json)?;
let clip = page.items.iter().find(|clip| clip.clip_id == clip_id) ...
```

`MAX_TIMELINE_CLIP_PAGE_SIZE` is 100. Every other clip command resolves its clip
through `find_clip_state`, which loops `offset = next_offset` until the track is
exhausted; `set-text` was the one that did not, so it was the one that could not
reach clip 101.

## The fix

New `fn find_clip_on_track(path, attached, track_id, clip_id, json)` pages until it
finds the clip or the track ends, and returns the clip with a "not on that track"
error only after the whole track has been read. `set-text` now calls it. The
paging loop is the same shape `find_clip_state` already used, so the two cannot
drift apart again by accident.

## Verification

- 130-cue track, `set-text` on cue 120 with `--size-pt 17 --offset-y -333`:
  revision advances, cue 120 reads back `17_000` and `-333`, cue 1 is unchanged at
  `48_000`.
- Test `crates/or_cli/tests/semantic_cli.rs::headless_set_text_reaches_a_caption_past_the_first_page`
  imports 130 cues, reads page two, restyles cue 120 and asserts both the changed
  cue and an untouched neighbour. **Proven red** against the old code:
  `"message": "the clip is not on that track"`.
- `R8a` in `docs/specs/components/audio-mixer/spec.md` states the rule: a page is a
  transport limit, never a ceiling on what a caller may edit.

## Which other commands had the same shape

Every clip command that resolves through `find_clip_state` pages correctly:
`move-clip`, `trim-clip`, `split-clip`, `slip-clip`, `roll-clip`, `slide-clip`,
`delete-clip`, `ripple-delete-clip`, `set-clip-visual`, `set-clip-audio`,
`set-clip-playback`, `add-keyframe`, `clear-animation`, `duck-clip`. `set-text` was
the only one that hand-rolled its lookup, and the committing diff removes that
hand-rolled lookup rather than adding a second paging helper beside it.

## Limits

- The test uses a caption track because that is where the assistant hit it; a
  text track with more than 100 clips would have failed identically, since the
  lookup does not depend on the clip type.
- This does not change how many clips a track may hold; it makes a track of any
  length addressable, which is what R8a now requires.
