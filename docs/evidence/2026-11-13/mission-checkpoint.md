# 2026-11-13 — mission checkpoint: what this pass fixed and what it could not verify

Last reviewed: 2026-11-13

**Superseded in part.** This page is the record at `0b49616f` and stays as it was
written, because a checkpoint that is quietly rewritten is not a checkpoint. The
pass that followed it is recorded in
[parity-and-edit-arithmetic.md](parity-and-edit-arithmetic.md),
[debian-audio-device-verification.md](debian-audio-device-verification.md),
[windows-save-sharing-stress.md](windows-save-sharing-stress.md) and
[repository-gate-defects.md](repository-gate-defects.md); the items below that are
now closed, and the ones that are still open, are listed in
[mission-status.md](mission-status.md) rather than edited into this page.

Scope: the state of the OR Deep Optimization mission at revision `0b49616f`, on
the three local hosts. Every defect below was reproduced before it was fixed, and
each has a regression test that fails without the fix. The limits at the end are
as important as the fixes: two of them mean a claim this page would like to make
is not available.

## The mission's shape

The work ran as audit → reproduce → profile → root cause → spec → fix →
regression test → paired measurement → verify on each host → docs. Twenty-two
commits landed on `main` in the checkout, none pushed. Three of them are
performance campaigns; the rest are correctness.

## Defects found and fixed, in the order they were found

1. **The shipped FFmpeg prefix had no SIMD** (`3e54eda8`). `configure:8193` turns
   `--disable-asm` into `arch=c`, so the packaged macOS and Debian prefixes had no
   NEON, SSE or AVX. Measured on macOS with a control prefix rebuilt from the same
   recipe carrying only the old flag: whole-project MP4 170.2 → 243.4 fps,
   synthetic WebM encode 1.59x, decode-to-RGBA 2.28x. On Debian the whole-project
   MP4 row moved 93.2 → 188.1 fps. The flag is gone from all four recipes and
   `scripts/verify_ffmpeg_helpers.py` rejects it, so a prefix that carries it
   cannot be shipped.

2. **A stale external-tools assertion** (first commit). The test asserted
   behaviour the product had outgrown; the product was right and the test was
   wrong.

3. **`CAPTION_FORMAT_UNSUPPORTED` was unreachable** (`9bc9ca77`). Every parse
   failure collapsed to `CAPTION_FILE_INVALID`, so importing an ASS, TTML, SBV,
   SRT-shaped-but-broken or otherwise foreign subtitle reported "could not be
   parsed" instead of naming the format. Bounded sniff of 256 KiB, and the Flutter
   gateway now translates the error so its sentence reaches the user instead of a
   generic "could not be imported".

4. **A streaming export re-opened the noise gate every 250 ms** (`20007ac7`). The
   gate map was rebuilt per video frame, so each audio block restarted at unity
   gain with a peak learned from its own first samples — the exact pumping the
   gate exists to prevent. The map now belongs to the export. Measured through a
   real export: hiss tail at 0.015 of open energy with the fix against 0.999 with
   a per-call map.

5. **Four gates passed on the machine they were written on and not on Windows**
   (`e9fe3cec`, `0c396661`, `21e8a1b5`, `85b387be`). Path separators, git-ignored
   files, host-default encodings and `git ls-files` resolving against the cwd.
   After the fixes all three hosts report 222 documents, 12 routing pages and 170
   reachable documents identically.

6. **Animated clips bypassed the compositor** (`37f47dc5`). `clip_covers_output`
   checked the static transform, crop, opacity, effects and transitions but not
   whether the clip was animated, so a slide, zoom or fade whose static values
   were the identity skipped its keyframes in preview *and* export. Proven end to
   end on a real exported frame: content x-range 312–1912 with the guard, 0–1912
   without it, same project and revision.

7. **Animated titles were scissored to their rest pose** (`a47558c7`). A title
   whose keyframes move it kept the scissor rectangle from its rest pose and was
   cut off when it moved. Opacity-only keyframes still take the cheaper scissored
   path, because a fade does not move ink.

8. **The shell left the keyboard ownerless** (`2d926812`). A blade-cut journey
   failed one run in five. The evidence named the mechanism: the semantics tree
   had no `isFocused` node, and a probe showed the intent handler either never ran
   or ran with a real primary focus. The shell root had `Focus(autofocus: true)`,
   which runs once at mount; when focus is dropped later, `primaryFocus` falls back
   to the enclosing modal scope, and `Shortcuts` dispatch walks *upward* from the
   focused node, so a map below that scope is never reached. The key is not
   swallowed and does not error — it does nothing.

9. **Windows save could fail with a sharing violation** (`9e27bcd3`). A gate run
   failed with "project file replacement failed: Access is denied. (os error 5)"
   and four reruns were clean. `MoveFileExW` refuses while any other handle holds
   the destination, and a scanner opens a freshly written `.orproj` for a few
   milliseconds. `replace_file` now retries `ERROR_ACCESS_DENIED` and
   `ERROR_SHARING_VIOLATION` up to five times inside a 40 ms window, and reports
   everything else at once.

10. **A rotated phone video could not be exported at all** (`c6250fea`). Every
    hardware H.264 export of a display-rotated source failed in 0.03 s with
    `RENDER_FAILED: viewer source frame has an invalid size or pixel buffer`. The
    decoder was correct — swscale cannot turn a picture, so rotated media comes
    back packed — but the bridge tagged the frame by the layout it *requested*.
    `DecodedVideoFrame::from_decoded` now reads the descriptor.

11. **The link gate checked five documents instead of 222 on Windows**
    (`dbb5913c`). MSYS2's git, launched from a Windows process, reads `*.md` as
    root-only; Git for Windows reads it as recursive. Both gates now list every
    tracked file and filter the suffix in Python.

12. **A cancelled export's ordering was unpinned** (`0b49616f`). The staging
    cleanup depends on `finish()` staying below the cancellation check; moving it
    above would publish a truncated file that looks successful.

## Evidence the mission asked for but cannot supply

- **Windows, flag-only.** The Windows host's asm prefix is an ad-hoc build with
  extra components, so a strictly flag-only Windows A/B is **UNVERIFIED**. What is
  measured is the shipped prefix against that build: WebM encode 30.6 → 57.4 fps
  (1.88x), whole-project MP4 40.5 → 85.9 fps, FFV1 and MP4-synthetic unchanged —
  the split a conversion-only win predicts, which is why the confound does not
  explain the result. Rebuilding the control through
  `scripts/build_windows_ffmpeg.sh` failed twice (a missing licence file, then
  `opus not found using pkg-config`) and was not pursued.
- **Debian real-device audio.** That host has no output device, so every preview
  run records `could not inspect audio output device`. The mixer is measured
  directly: mean 0.008 ms, p99 0.016, max 0.135 against a 10 ms deadline, zero
  overruns.
- **The audio callback on Windows.** 30 471 blocks, mean 0.022 ms, p99 0.039, max
  0.917, zero overruns — but this is the mixer timed through the bench harness,
  not a real device callback under load.

## Where the performance stands

Whole project, 9 142 frames, 1920x1080 Quality, at `0b49616f`:

| Host | MKV (FFV1) | WebM (VP9) | MP4 (H.264) |
|---|---:|---:|---:|
| macOS M5 | 164.0-223.2 fps | 94.5-125.7 fps | 266.4-267.6 fps |
| Debian i5-13500T | 67.2-67.5 fps | 54.3-54.7 fps | 181.7-188.4 fps |
| Windows Core 5 120U | 41.6-42.5 fps | 24.6-31.2 fps | 40.5-85.9 fps |

The macOS MP4 row is stable to 0.3 % across three runs at load averages from 1.5
to 2.5. The WebM and FFV1 ranges are the honest dispersion of a sequence whose
host load rose during measurement, not a steady-state figure; the campaign page
prints the load beside each run.

## What is still open

- Effect and transition parity between preview and export has no automated check
  (the compositor parity test covers plain composition only). It needs a tolerance
  decision for blur and gradient rendering.
- Blur and the other spatial effects have no stage-cost row. The noise gate does
  now: 0.004 ms mean at 18 dB against 0.003 ms at 0 dB on a gated clip.
- A reversed clip with audio plays forward under a backwards picture. Two fixes
  are defensible and which ships is a product decision, recorded in the
  effects-audio spec rather than guessed.
- Effect-stack ordering between different effect kinds is fixed by the stored
  vector, not by an explicit product decision.
- Nothing prunes a stale recovery sidecar automatically. Spec R3/R4 require
  explicit user apply/discard, so auto-pruning is a decision, not an oversight.

## What this page does not claim

Every gate on all three hosts is green at `0b49616f`: `cargo fmt`, `cargo clippy
-D warnings`, the four-crate test lane, `flutter analyze`, `flutter test` (639 on
macOS, 634 on Debian and Windows with 5 host-skipped), `check-repo.sh`, the three
documentation gates and the freshness window. Eight UI journeys pass on macOS.

Green gates are not the same as a finished product. The open list above is real
work with named owners in the specs, and Windows remains verified by recipe and
gate rather than by a paired measurement on a pinned build.
