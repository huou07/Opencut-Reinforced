# 2026-11-15 — the AI production workflow pass: what changed and what is still open

Date: 2026-11-15
Revision: `add6d373`, all three hosts synced, working trees clean
Mission: make OR able to produce a long AI-narrated video **inside OR**, with no
external baking and no scripts patching basic gaps.

## Defects found and closed

| # | Defect | Root cause | Fixed in | Regression test |
|---|---|---|---|---|
| 1 | **P0** Only the audio clip at 0 s was audible in an export. A 124-cue film exported one cue. | `mix_audio_window_cached` bisected source-time chunks against timeline-time blocks. | `079e1b83` | `a_clip_placed_later_on_the_timeline_is_audible_in_the_cached_mixer` (red: `[0,0,0,0]`), `the_cached_and_streaming_mixers_agree_on_a_multi_clip_timeline` (red at block 25) |
| 2 | A caption past the hundredth could not be restyled; long narration needed several tracks. | `set-text` searched page zero only, unlike every other clip command. | `558a18e7` | `headless_set_text_reaches_a_caption_past_the_first_page` (red: "the clip is not on that track") |
| 3 | `tools/or` could be a zero-byte launcher that exits 0 for every command. | Truncating write; `exec` on a dead path with no check. | `3990348c` | `a launcher whose CLI is gone says so and fails` (red: exit 126 not 127), `an empty CLI path still yields a launcher that fails loudly` (red: zero-byte file) |
| 4 | A scene with a character the bundled faces lack validated, published and materialised with the character missing. | Only `motion validate` asked; publish/materialize/MCP/app had their own structural gates. | `ce5de262`, `3f48fd41` | `motion_validate_names_text_the_bundled_faces_cannot_draw`, `every_scene_authoring_verb_refuses_text_that_cannot_be_drawn` |
| 5 | A scene audit needed rendered PNGs to answer "does text leave the frame / collide / sit in the subtitle band". | `motion layout` reported a character-count estimate, not ink. | `ce5de262` | `ink_reports_where_the_pixels_are_not_where_the_box_is`, `ink_outside_the_frame_is_reported_instead_of_clamped`, `motion_layout_measures_ink_beside_the_declared_box` |
| 6 | An assembled project could not be exported at all. | Neither `project create` nor the script set a sequence frame rate. | `6e6a1e79` | the assembled-production run (export refuses with `SEQUENCE_FRAME_RATE_REQUIRED` before the fix) |

## Capability added

- **Audio timeline semantics: preview and export now agree.** The two mixers had
  never been compared on a timeline with more than one clip at zero. One test now
  walks six clips through both and requires byte equality per block.
- **`motion layout` reports ink.** Per node: signed canvas box, `clipped_pixels`,
  `inside_canvas`, `draws_nothing`, `box_outside_canvas`, plus `findings` rolled up
  as `text_clipped_by_frame`, `text_in_subtitle_band`, `text_overlaps_text`. Shape
  bleed is not a finding: a background rectangle reaches past every edge on
  purpose.
- **`motion validate` answers glyph coverage** and every authoring verb applies the
  same answer. `motion render` still draws a still of such a scene, because
  refusing would hide the defect.
- **`tools/or` fails loudly** with exit 127 and the missing path instead of letting
  a script read success from a dead launcher.

## The production workflow, before and after

Real project: `videos/bai-toan-83-5phut` — 46 scenes, 124 narration sentences, a
music bed, 124 captions, 317 s, 1920×1080.

| | Before | After |
|---|---|---|
| Audio clips in the project | 1 (a 60 MB `final_mix.wav` mixed outside OR) | **124 separate narration clips** + 248 ducked bed segments |
| Caption tracks | 2 (a 100-cue limit split the list) | **1** |
| External scripts to fix a gap | `mix.mjs` (101 lines) + the caption chunking in `assemble.mjs` | none |
| Editable after assemble | the whole soundtrack was one object | one sentence can be moved, trimmed, re-levelled or replaced |
| Assemble cost | 1 insert | **354 CLI calls in 15.6 s** (46 scenes 2.7 s, 124 cues 12.6 s) |
| Export | one audio clip mixed | **418 clips mixed**, `9510 frames`, `35.4 s` at `268.9 fps` |
| Cues audible in the export | 1 / 124 | **124 / 124** |
| Duck depth | n/a (baked) | **11.5 dB measured** for a requested 12 dB |

`final_mix.wav` is still on disk; nothing was deleted. The old script is preserved
as `assemble.flat-bake.mjs.retired` beside the new one.

## Three hosts

At `afdae2aa`, working trees clean (Windows carries only its pre-existing
gitignored `.cargo/`):

| Lane | macOS M5 | Debian i5-13500T | Windows Core 5 120U |
|---|---|---|---|
| Rust discovered | 1 048 | 1 047 | 1 027 |
| Rust passed / failed / ignored | 1 015 / 0 / 33 | 1 014 / 0 / 33 | 994 / 0 / 33 |
| Flutter passed (+skipped) | 649 | 644 (+5) | 640 (+9) |
| `flutter analyze` | clean | clean | clean |
| `check-repo.sh` | PASS | PASS | PASS |
| `cargo fmt --check` | clean | — | — |
| `cargo clippy -D warnings` | clean | — | — |

Differences are `#[cfg]` and host privilege, not lost coverage; the reasons are in
[testing.md](../../reference/testing.md).

## Round 2 — what the parity check found that the first pass missed

Comparing the cached and streaming mixers on the real 542-clip production, rather
than on the six-clip fixture, exposed two more defects in the same path. Both are
closed and both have red-then-green tests:

| # | Defect | Root cause | Fixed in | Regression test |
|---|---|---|---|---|
| 7 | Every block boundary a clip did not start on clicked; a seeked decode disagreed with a continuous one by up to a tenth of full scale. | `decode_audio` primed a seek with the container's declared priming, and the AAC track of an MP4 declares `initial_padding` 0. | `f0a400fc` | `an_audio_window_decoded_alone_matches_a_continuous_decode` (red: `drifted … by 1.1644004e-1`) |
| 8 | A streamed export left the block's first frame silent at boundaries the chunk grid missed; a cached export clicked at clip starts. | `clip_audio` rounded the range start up and the range end down, discarding the samples that straddle each boundary — the ones covering the range's first and last frame. | `f0a400fc` | `audio_clipping_keeps_the_sample_that_straddles_the_range_start` (red: `left: 1/48000, right: 0/1`), `a_streamed_block_fills_its_first_frame_from_a_real_clip` |

Measured on the same production, both paths rebuilt from one tree:

| Pair | differing samples | worst delta | deltas > 100 |
|---|---|---|---|
| before round 2 | 4 935 373 (16.2 %) | 290 | 126 |
| after both fixes | 2 353 149 (7.7 %) | 397 | **69**, none at a clip start, end or block boundary |

The 69 remaining are all under the 44.1 kHz music bed and are the resampler's
sub-sample phase at −52 dBFS, recorded as a classified limit in
[audio-timeline-export-defect.md](audio-timeline-export-defect.md).

The product now also proves the whole claim through its own UI:
`scripts/ui_scenarios/production-export.json` opens the 317 s production, asserts
`542 clips`, presses Export, picks the lossless intent and waits for
`Export complete` — **PASS on macOS in 80.8 s**, with 248 of 248 narration clips
audible and 0 of 124 caption cues silent in the output.

## Still open, with the reason

1. **Reversed audio — owner decision.** No behaviour changed. The request document
   still stands at
   [2026-11-13/reversed-audio-decision-request.md](../2026-11-13/reversed-audio-decision-request.md);
   it recommends reversing the picture and silencing the clip.
2. **The 9510-frame export was measured on macOS only.** The mixer defect was
   shared arithmetic and its parity test runs on all three hosts, but the full
   317 s export was not re-run on Debian or Windows for this pass — neither host
   has the media tree the production references. What must be re-run is a full
   export of a large per-clip project on each host; the decode tests that decide
   the arithmetic (`software_decode` 26, `or_app_bridge --lib` 80) do run there.
3. **`motion layout` ink is measured at the sampled time only.** It answers where
   the ink lands at `--at T`; it does not sweep a scene. A collision that exists
   only mid-animation still needs several samples, and the assistant's
   `audit-scenes.mjs` samples four times per scene for that reason.
4. **Transactions remain unreachable from the CLI.** `ProjectSession::execute_transaction`
   exists and `allowed_in_transaction` is true for exactly one command
   (`project.rename`). This is spec R11 (one insert = one history entry), not a
   bug, so opening it would be a product decision about undo granularity, not a
   gap to fill.
5. **The narration and scenes were not regenerated.** This pass re-used the
   existing per-sentence WAVs and rendered MKVs. Narration generation, scene
   rendering and caption transcription are separate surfaces that this pass did
   not exercise end to end.

## The local build handed over

`scripts/build_macos_dmg.sh` built with `OR_WHISPER_CLI_PATH=$PWD/dist/whisper-cli-macos13`:

| | |
|---|---|
| file | `dist/Opencut-Reinforced-0.1.30-arm64.dmg` |
| size | 38 953 768 B |
| sha256 | `a5a4f8d8aa389f258df642259887e446b200ae13cf57c283eb3f725d4ce18bfa` |
| `CFBundleShortVersionString` | `0.1.30` |
| bundled `or version` | `Opencut Reinforced 0.1.30` |
| gate | `hdiutil verify` reports the checksum VALID |

The version was bumped because **0.1.29 is already published and it carries the
defect this pass fixed**; a build from this tree must not claim that number.
Nothing was pushed, tagged or released: the tag `v0.1.29` still points at
`bd6f6f11` and `main` is 232 commits ahead of `origin/main` locally.

The app is ad-hoc signed, so the first launch needs right-click → Open, or
`xattr -d com.apple.quarantine` on the copy in `/Applications`.
