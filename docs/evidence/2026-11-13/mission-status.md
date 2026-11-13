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
| 2 | Preview/export parity specified and verified with golden frames | **CONFIRMED for effects and transitions; DEFERRED for animation** | `crates/or_render/tests/effect_golden_frames.rs`, spec AC11/AC12 with a three-row tolerance table. Animation parity is covered only indirectly (animated clips reach the compositor, animated titles are not scissored). | A golden frame for a keyframed clip sampled at two times does not exist. |
| 3 | Reversed-audio behaviour decided by the owner | **BLOCKED on the owner** | The analysis, three options, the recommendation (option 3: reverse the picture, silence the clip), the trade-off and an illustrated table are written in `docs/specs/features/effects-audio/spec.md` under Open decisions. AC13 deliberately has no test. | An owner decision. Implementing before that would encode a guess. |
| 4 | Debian real-device audio verified, or its limit stated | **CONFIRMED at the device; UNVERIFIED at the speaker** | `debian-audio-device-verification.md`: the device opens, 120 s of clock drift at −14.1 ppm, 5 631 callbacks with a 111 µs worst case against a 21.33 ms period, and loopback capture of OR's own signal at the measured frequencies and levels, SNR 153.9 dB. | Nothing audible: that box has no internal speaker, the front headphone jack is empty, and `Master` was at 0 %. Mixer restored after measuring. |
| 5 | Windows SIMD A/B verified, or the obstacle recorded | **CONFIRMED** | A strictly flag-only A/B (recovered configure line, same dependencies, same components, assembly proven present by 87 NASM invocations and 145 `x86` objects versus 0 and 0). Decode→RGBA 1.240x, VP9 encode-only 2.029x, H.264 MP4 1.008x because that row is Media Foundation-bound. | Nothing, but the MP4 row must not be quoted as "SIMD does nothing"; the fidelity caveat (RGBA differs by ≤3 levels between arms) is recorded. |
| 6 | Save retry and cancellation past stress/concurrency | **CONFIRMED** | `windows-save-sharing-stress.md`: lock matrix, 34.03 ms empirical ceiling against a ~36 ms wall, 6.5x margin, atomicity over 24 198 concurrent reads, and the two wrong messages that were replaced. | — (see the closing note below: the audit found two defects, both fixed and pinned) |
| 7 | UI journeys and repository gates on every available host | **PARTIAL** | All three hosts at one revision: workspace tests 964/963/942 passed with zero failures, `flutter analyze` clean, `flutter test` `+639`/`+634 ~5`/`+634 ~5`, `check-repo.sh` PASS, documentation gates PASS. Four real-app journeys PASS on macOS (`export-text`, `save-reopen`, `clip-reverse`, `caption-style`), with the exported file probed independently — `h264` 1440×1080, 150 decoded frames, `aac`, `yuv420p` `tv` `bt709`, 5.013 s — and two frames extracted and inspected. See [ui-journeys-macos.md](ui-journeys-macos.md). | **No journey was run on Debian or Windows.** Windows additionally needs `schtasks /IT` for a GUI, since an SSH session has no window station. Two of three hosts are gate-only. |
| 8 | Rust through BeautifulRust review | **PARTIAL** | The new code follows the rules the review asks for — a typed `RenderScale` instead of a bare multiplier, integer maths where a float would make a result host-dependent, `scale_milli` saturating instead of wrapping, no `unsafe`, no clone added where a borrow does. | A full review pass over the ten audited module areas did not happen; only the areas the defects touched were reviewed. |
| 9 | No regression in performance, quality, data integrity | **CONFIRMED where measured** | Blur 50.2 → 27.6 ms per 1080p frame (a speedup, not a cost), stage rows recorded, `cargo test --workspace` green after every commit, repo gates green. | No full three-host benchmark re-run at this revision, so the export rows in `docs/reference/export-performance.md` still describe `0b49616f`. |
| 10 | Three hosts on one final revision, clean tree, docs updated | **CONFIRMED for the revision and the tree** | All three at one revision, each with its own gate run there, trees clean apart from the Windows `.cargo/` that predates this mission and is gitignored. | An earlier draft of this page recorded FAIL because Debian and Windows were still at `1bfd72e4`; they were synced and re-gated afterwards, and the row is updated rather than quietly rewritten. |

## Additional items the brief asked for

| Item | Verdict | Evidence |
|---|---|---|
| Debian audio mixer under load, stop/reopen/restart | **CONFIRMED** | 0 underruns with a fed producer, 48 591–49 100 fps across three reopens, 11.95 s stall survived, mixer mean 22.3–23.6 µs against a 21.33 ms deadline |
| Windows save accuracy of error reporting | **CONFIRMED after the fix** | The two messages were both wrong; the busy case now says the file is open in another program on GUI, IPC and CLI |
| Cross-platform gate scope identical | **CONFIRMED as a defect, then fixed** | Four gates checked less on one host than another: the lock gate failing on a clean tree, shellcheck covering 34 scripts on macOS and 0 on Debian, an unnamed acceptance FAIL, and committed Dart formatter drift. See [repository-gate-defects.md](repository-gate-defects.md) |
| Flutter test count 639 / 634 reconciled | **CONFIRMED** | Five tests skip on non-macOS (`project_file_picker_test.dart:61`, `voiceover_service_test.dart:99/131/140/164`, all `Platform.isMacOS`); `docs/reference/testing.md` carries the table |
| Effect stage cost measured | **CONFIRMED** | `compose_stage_cost.rs::visual_effect_stage_cost`; numbers in `docs/reference/export-performance.md` |
| Rejected experiments recorded with reopening conditions | **PARTIAL** | The four-pass versus fused blur comparison and the "do not widen the save window" finding are both recorded with numbers. | A consolidated rejected-experiments list does not exist; the findings sit in their own pages. |

## What this pass did not do

- It did not sync Debian or Windows, so item 10 fails and items 7 and 9 are
  narrower than they look.
- It did not get the export-cancellation audit back, so item 6 is half done.
- It did not decide reversed audio, because that is the owner's call.
- It did not re-run the three-host export benchmark at this revision, so the
  performance rows still belong to `0b49616f`.
- It did not review all ten audited module areas for Rust quality; three of them
  were touched by defects and reviewed as part of fixing them.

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
