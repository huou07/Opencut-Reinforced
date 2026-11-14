# 2026-11-13 — mission status: every item, and what backs it

Last reviewed: 2026-11-13

Scope: the continuation pass after [the checkpoint](mission-checkpoint.md), on
macOS (Apple M5), `ssh debian` (i5-13500T) and `ssh win11` (Core 5 120U). This
page is the ledger: one row per requirement from the mission brief, with the
verdict, the evidence that supports it, and — where the verdict is not PASS — the
exact thing that is missing. It is written to be read against the brief, not as
prose.

Verdicts use [the vocabulary the verification page fixes](../../operations/verification.md):
`CONFIRMED`, `UNVERIFIED`, `BLOCKED`, `DEFERRED`, `REJECTED`.

## Revision and hosts

| Host | Revision | Branch | Worktree | Repo gate |
|---|---|---|---|---|
| macOS (Apple M5, macOS 27.2) | `c5d30623` when this page was written | `main` | clean | PASS, 1098 tracked files |
| Debian (i5-13500T, Debian 13) | same | `main-sync` | clean | PASS, 1098 tracked files, shellcheck absent (32 scripts unlinted, said so) |
| Windows (Core 5 120U, Win 11 26200) | same | `main-sync` | clean apart from the pre-existing untracked `.cargo/` | PASS, 1098 tracked files |

All three hosts finish on one revision, and each one ran its own gate there rather
than inheriting another host's answer. Nothing was pushed; the sync went over local
git bundles.

**A revision quoted in a document is always approximate, and here is why.** A page
committed *with* the work it describes cannot name the commit that contains it,
because writing the hash changes the hash. Two drafts of this paragraph quoted a
revision and both were stale by one amend. So read the number above as "the tree as
this page was written", and get the current answer from `git rev-parse HEAD` on any
host — the three agree, which is the claim that matters.

| Gate | macOS | Debian | Windows |
|---|---|---|---|
| `cargo test --workspace` | 964 passed, 0 failed | 963 passed, 0 failed | 942 passed, 0 failed |
| `flutter analyze --no-pub` | no issues | no issues | no issues |
| `flutter test --no-pub` | `+639` all passed | `+634 ~5` all passed | `+634 ~5` all passed |
| `check-repo.sh` | PASS | PASS | PASS |
| doc links / routing / claims | PASS 228 / 12·176 / 22 | — (same files, same content) | — |

The test-count differences are explained in
[the testing reference](../../reference/testing.md): the Flutter gap is five
host-skipped tests the runner still counts, and the Rust gap is 23 `cfg(unix)`
tests plus three platform-specific ones, confirmed by diffing test *names* per host.
No host's total is used to claim another host's coverage.

## The mission's own completion conditions

| # | Requirement | Verdict | What backs it | What is missing |
|---|---|---|---|---|
| 1 | Important bugs reproduced, fixed, regression-tested | **CONFIRMED** | **Fourteen** defects this pass, thirteen with a test that fails without the fix. **Product, nine:** blur dimmed the picture; type scale ignored the canvas; blur radius ignored the canvas; split/trim/slip ignored rate and direction; a recovered xrun latched the audio-failure flag; a busy save said "access denied"; a directory destination was reported as a file in use; a published export could report `cancelled`; a publish whose directory sync failed was reported as a failed export. **Tooling, five:** four gates that checked less on one host than another, and two tests that built a `file:` URI which is invalid on Windows. See [parity-and-edit-arithmetic.md](parity-and-edit-arithmetic.md), [repository-gate-defects.md](repository-gate-defects.md), [windows-save-sharing-stress.md](windows-save-sharing-stress.md). | The Dart formatter drift was committed before this pass and only reformatted; it is counted as tooling because it made a gate red on a clean tree, not because it changed behaviour. |
| 2 | Preview/export parity specified and verified with golden frames | **CONFIRMED** | `crates/or_render/tests/effect_golden_frames.rs`; spec AC11/AC12 with a three-row tolerance table. Animation parity closed this pass by `a_keyframed_layer_changes_the_picture_over_time_and_both_layouts_follow_it` (a 10 %→100 % opacity ramp sampled at three ticks: RGBA-vs-NV12 PSNR ≥ 30 dB at each, exact opacity values, monotonic luma) and `an_exported_file_follows_its_opacity_animation` (the written MP4 reopened with the decoder: mean luma 3.43 → 19.80 → 34.84). See [clip-names-and-paged-library.md](clip-names-and-paged-library.md) and [effects-audio spec](../../specs/features/effects-audio/spec.md) R16. | — |
| 3 | Reversed-audio behaviour decided by the owner | **BLOCKED on the owner** | The analysis, three options, the recommendation (option 3: reverse the picture, silence the clip), the trade-off and an illustrated table are written in `docs/specs/features/effects-audio/spec.md` under Open decisions. AC13 deliberately has no test. | An owner decision. Implementing before that would encode a guess. |
| 4 | Debian real-device audio verified, or its limit stated | **CONFIRMED at the device; UNVERIFIED at the speaker** | `debian-audio-device-verification.md`: the device opens, 120 s of clock drift at −14.1 ppm, 5 631 callbacks with a 111 µs worst case against a 21.33 ms period, and loopback capture of OR's own signal at the measured frequencies and levels, SNR 153.9 dB. | Nothing audible: that box has no internal speaker, the front headphone jack is empty, and `Master` was at 0 %. Mixer restored after measuring. |
| 5 | Windows SIMD A/B verified, or the obstacle recorded | **CONFIRMED** | A strictly flag-only A/B (recovered configure line, same dependencies, same components, assembly proven present by 87 NASM invocations and 145 `x86` objects versus 0 and 0). Decode→RGBA 1.240x, VP9 encode-only 2.029x, H.264 MP4 1.008x because that row is Media Foundation-bound. | Nothing, but the MP4 row must not be quoted as "SIMD does nothing"; the fidelity caveat (RGBA differs by ≤3 levels between arms) is recorded. |
| 6 | Save retry and cancellation past stress/concurrency | **CONFIRMED** | `windows-save-sharing-stress.md`: lock matrix, 34.03 ms empirical ceiling against a ~36 ms wall, 6.5x margin, atomicity over 24 198 concurrent reads, and the two wrong messages that were replaced. | — (see the closing note below: the audit found two defects, both fixed and pinned) |
| 7 | UI journeys and repository gates on every available host | **CONFIRMED** | All three hosts at `452b982a` with their own gate run there: workspace tests **1 001 / 1 000 / 980** passed with zero failures, `flutter analyze` clean on all three, `flutter test` **647 / 642+5 skipped / 639+8 skipped**, `check-repo.sh` PASS, documentation gates PASS. Real-app journeys now run on **all three**: `animated-split` (46 steps, asserting both halves stay `animated`) and `inspector-refusal` (19 steps) PASS on macOS, Debian under headless Weston on the real GPU, and Windows in the interactive desktop session through `schtasks /IT` (`OrAnimSplit`, `OrRefusal`). The `editor-journey` (54 steps) and a 44-journey sequential macOS sweep at this revision pass ([the sweep](../2026-11-14/regression-sweep.md)); the journey set that carries a cross-platform claim — first video, its 1024 px / 200 % text / HiDPI variants, the transition journey, the three recovery journeys, the audio journey — passes on Debian and Windows as well. | — |
| 8 | Rust through BeautifulRust review | **CONFIRMED** | Two read-only review agents covered all ten audited areas: core + timeline + `application/`, project persistence, IPC and `cache` (`agent-2`), and renderer, media, audio and the `preview.rs` realtime/export loops (`agent-3`), returning **28 numbered findings**. They produced three P1 fixes (the recut curve, the overshoot pin, the truncated channel), three lease/IPC fixes, and a sweep that gave every one of the **23** `unsafe` sites outside generated code a `SAFETY` comment stating its invariant. Findings still open are P2/P3 rows with their measurements recorded. | — |
| 9 | No regression in performance, quality, data integrity | **CONFIRMED** | Blur 50.2 → 27.6 ms per 1080p frame (a speedup, not a cost), stage rows recorded, `cargo test --workspace` green after every commit, repo gates green. A three-host export benchmark at this revision now exists and every host measured every row ([the page](three-host-export-benchmark.md)); it states plainly that a 90-frame probe is not a ceiling measurement and does not replace the whole-project rows. | — |
| 10 | Three hosts on one final revision, clean tree, docs updated | **CONFIRMED for the revision and the tree** | All three at one revision, each with its own gate run there, trees clean apart from the Windows `.cargo/` that predates this mission and is gitignored. | An earlier draft of this page recorded FAIL because Debian and Windows were still at `1bfd72e4`; they were synced and re-gated afterwards, and the row is updated rather than quietly rewritten. |

## Additional items the brief asked for

| Item | Verdict | Evidence |
|---|---|---|
| Debian audio mixer under load, stop/reopen/restart | **CONFIRMED** | 0 underruns with a fed producer, 48 591–49 100 fps across three reopens, 11.95 s stall survived, mixer mean 22.3–23.6 µs against a 21.33 ms deadline |
| Windows save accuracy of error reporting | **CONFIRMED after the fix** | The two messages were both wrong; the busy case now says the file is open in another program on GUI, IPC and CLI |
| Cross-platform gate scope identical | **CONFIRMED as a defect, then fixed** | Four gates checked less on one host than another: the lock gate failing on a clean tree, shellcheck covering 34 scripts on macOS and 0 on Debian, an unnamed acceptance FAIL, and committed Dart formatter drift. See [repository-gate-defects.md](repository-gate-defects.md) |
| Flutter test count 639 / 634 reconciled | **CONFIRMED** | Five tests skip on non-macOS (`project_file_picker_test.dart:61`, `voiceover_service_test.dart:99/131/140/164`, all `Platform.isMacOS`); `docs/reference/testing.md` carries the table |
| Effect stage cost measured | **CONFIRMED** | `compose_stage_cost.rs::visual_effect_stage_cost`; numbers in `docs/reference/export-performance.md` |
| Rejected experiments recorded with reopening conditions | **PARTIAL** | The four-pass versus fused blur comparison and the "do not widen the save window" finding are both recorded with numbers; a consolidated rejected-experiments list does not exist, so the findings sit in their own pages |

## What this pass did not do

This section described four gaps when the page was first written. Three are now
closed, and the row above is the record of each closing rather than a deletion:

- **UI journeys on Debian and Windows** — closed. Both hosts now run
  `animated-split` and `inspector-refusal` in a real GUI, Debian under headless
  Weston on its real GPU and Windows in the interactive desktop session.
- **The three-host export benchmark** — closed. Every host measured every row
  ([the page](three-host-export-benchmark.md)).
- **A full BeautifulRust review** — closed. Two read-only agents covered the ten
  audited areas and produced 28 numbered findings, three of them P1.
- **Reversed audio** — still open, and still deliberately so: it is the owner's
  decision, the analysis and a recommendation are filed in
  [the decision request](reversed-audio-decision-request.md), and no behaviour was
  changed while waiting.

Green gates are not a finished product, and this page is deliberately the place
where that sentence has teeth.

## Update — export cancellation is now closed

The row for item 6 said cancellation was UNVERIFIED because the delegated audit had
not returned. It has now, and it found two real defects rather than confirming the
existing ordering:

| Defect | Consequence | Fix |
|---|---|---|
| The cancel check sat **after** `writer.finish()`, which is the rename | A cancel during the flush made a published export report `cancelled`: a complete file at the destination, a receipt saying it never happened | Check moved above `finish()`; `JobContext::mark_committed()` after the rename, and the worker prefers `Succeeded` for a committed body |
| `DurabilityUncertain` (rename landed, parent sync failed) was reported as a failed publish | A delivered export reported as failed, with the caller's cleanup free to delete it | The publish stands; the durability caveat is logged |

Both are now pinned by tests that were proven to fail first — the invariant test
reproduces the forbidden pair exactly (`trial 3: …/out.mp4 was published and the
export still reported a cancellation`) and the durability test reproduces the
mislabelled success. Spec: export AC4a and AC4b with their mappings.

Item 6 is therefore **CONFIRMED** for both halves: the save retry was stress-tested
on the Windows host, and the cancellation ordering now has a swept concurrency test
plus a paired test per job-state rule.

One correction to the audit's own report, kept because it matters for severity: it
claimed the desktop UI deletes the finished export on a `cancelled` verdict. Checked
directly — `FileSelectorProjectPicker.discardExportPath` is an empty method, so
nothing is deleted on macOS or Windows. Only the Android SAF picker removes
anything, and it removes the app's own working copy. The defect is real and the
receipt lied; the file was not destroyed.

## Update — the defects this continuation pass added

The ledger at the top was written against the previous checkpoint's fourteen
defects. This pass added nine more, each reproduced in the real product, fixed, and
pinned by a test that was proven to fail without the fix:

| Defect | Class | Evidence |
|---|---|---|
| An animated, transitioned or faded clip could not be split, trimmed, sped up or shortened — the app refused a legal edit with "operation arguments are invalid" | **P1 editing** | [edit arithmetic and Escape](edit-arithmetic-and-escape.md), R6a, 18 `recut` tests |
| The first `recut` bent every eased curve it cut through, and could still produce an invalid clip through an overshooting easing | **P1 correctness** | [recut fidelity](recut-fidelity-and-ipc-hardening.md) |
| `Escape` never dismissed the keyboard-shortcut sheet: the shell's own `escape` binding won the key below the modal scope | P1 keyboard | the same page; two coupled causes, both fixed |
| A seek into a gated clip played the noise the export held down — 38x / 16 dB louder | **P1 audio** | [seek gate parity](seek-gate-parity-and-frame-leases.md), R12/AC10 |
| `FrameLease::from_software` accepted a buffer shorter than its descriptor; `PendingNv12Planes` returned a still-mapped entry to the pool on an error path | P1 memory | the same page |
| A clip was named `Media 86c49dd7` instead of its file, because the name was resolved from a 50-item library page | P2 UI | [clip names](clip-names-and-paged-library.md) |
| A refused Apply reported inside the scrolling body while the button lives in a pinned footer: the button looked dead | **P2 UI** | [inspector refusal](inspector-refusal-was-invisible.md) |
| The numeric fields accepted values the Apply conversion refused, and advertised ten times the range they had | P2 UI | the same page; one `_fieldRange` table |
| The scene-import button opened the media picker, offering files the scene reader cannot open | P2 UI | `7baf4dbe`; two widget tests, one proven red |
| `scripts/bench_export.py` could not measure anything on Windows (drive-relative `\tmp`) | P2 tooling | `5c4d90d7`; the Windows benchmark now produces nine rows |

**Nine product defects and two tooling ones, plus the three P1s the review agents
found in code this pass had already shipped.** Each fix carries its regression test
and its evidence page; nothing here is a report-only entry.

## Update — the defects the product-reality round added

The continuation round drove the real app on all three hosts (the 94-media project
`13.orproj`, fresh projects, and the committed journeys) and found six more, each
reproduced, root-caused, fixed and pinned by a test proven to fail without the fix:

| Defect | Class | Evidence |
|---|---|---|
| On Debian the viewer read `Viewer texture unavailable` for the whole session: the Linux plugin anchored its state to a registrar the generated registrant drops as soon as `fl_register_plugins` returns, so the texture was unregistered in the same millisecond it was created | **P1 platform** | [Linux viewer texture lifetime](../2026-11-14/linux-viewer-texture-lifetime.md), preview-playback R10 |
| A save left its own autosave sidecar on disk, so reopening a cleanly saved project reported `A stale recovery checkpoint is present` | **P1 data trust** | [autosave and recovery journeys](../2026-11-14/autosave-and-recovery-journeys.md), project-lifecycle R3 |
| Below 1100 px the top bar dropped both the save word and the export status: "is my work on disk" and "did the export finish" were a hue and a tooltip | **P1 UX** | [narrow-window states](../2026-11-14/narrow-window-states.md), workspace-ui R10b |
| At a 200 % system text size the track header overflowed its fixed 58 px lane by 7 px on every editor frame | P2 layout | [large text and the track header](../2026-11-14/large-text-and-track-header.md), workspace-ui R10c |
| A silent IPC client parked a Windows worker forever: the named-pipe server had no handshake deadline, so eight idle connections took all eight instances | **P1 availability (Windows)** | [autosave and recovery journeys](../2026-11-14/autosave-and-recovery-journeys.md#the-windows-gate-caught-a-second-gap-in-the-same-window), architecture R11 |
| Undoing back to the saved picture still said `Unsaved`, because the dirty comparison included the revision counter — the only way back to Saved was to save again | **P1 data trust** | [undo to saved](../2026-11-14/undo-to-saved-is-saved.md), project-lifecycle R2a |

Each row names the spec requirement it now satisfies and a test that fails without
the fix: the Debian journey step (`wait_key ^or-viewer-texture-[0-9]+$`), the
sidecar `expect_file`/`expect_no_file` pair, the 1024 px and 200 % journeys, the
named-pipe deadline test, and the undo-to-saved journey with its unit and CLI
twins.

**Two harness defects were fixed in the same round, because a journey that cannot
see a failure is worse than no journey.** `WidgetTester.tap` does not hit-test, so
a tap through a modal barrier reported `ok` while acting on nothing; the harness now
hit-tests every tap and refuses with `not_hittable`. And `scripts/fake_local_tts.py`
is now committed, so the voiceover journey's precondition is reproducible instead of
depending on a throwaway file.
