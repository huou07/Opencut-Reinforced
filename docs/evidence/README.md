# Evidence — routing

Last reviewed: 2026-11-14

Scope: dated receipts, measurements, verification claims and investigation history.
Everything here is a record of what was observed at a revision, on a host, at a
time. It is not a work selector and not a contract — current requirements are in
[specs/](../specs/README.md), durable numbers are in
[reference/](../reference/README.md), and per-OS method is in
[platforms/](../platforms/README.md).

| Name and purpose | When to read | Filepath |
|---|---|---|
| 2026-11-12 documentation corrective pass — the audit, the export-performance split, the ADR renumber, the nine new specs and the gate results | You need the reasoning and the numbers behind a 2026-11-12 documentation change | `docs/evidence/2026-11-12/documentation-corrective-pass.md` |
| 2026-11-12 correctness fixes — the stale external-tools assertion, the unreachable caption format code, the streaming export's re-opened noise-gate tail, and the SIMD prefix defect they sit beside | You need the evidence behind a 2026-11-12 correctness change | `docs/evidence/2026-11-12/correctness-and-simd-fixes.md` |
| 2026-11-15 mission status — the AI production workflow pass: the five defects closed with their red tests, the before/after of the real 317 s film, the three-host gate counts, and the five items still open with their reasons | You need this pass's outcome rather than one of its findings | `docs/evidence/2026-11-15/mission-status.md` |
| 2026-11-15 production workflow end to end — the real 317 s film assembled as 542 editable clips (46 scenes, 124 separate narration cues, a ducked bed, one caption track), exported at 268.9 fps with 124/124 cues audible and an 11.5 dB measured duck | You are changing the assistant's assemble path, the audio timeline, ducking or caption import | `docs/evidence/2026-11-15/production-workflow-end-to-end.md` |
| 2026-11-15 audio timeline export — three defects in one path: only the clip at 0 s was audible because the cached mixer compared source-time chunks against timeline-time blocks; a windowed decode started without codec history; and the range trim discarded the samples straddling each boundary. Includes the eight-tone fixture, the before/after error tables, the 317 s production re-export and the two-mixer parity lanes | You are changing the audio mixer, the decoder's seek/trim, the export audio cache or the timeline/source clock mapping | `docs/evidence/2026-11-15/audio-timeline-export-defect.md` |
| 2026-11-15 caption paging — `set-text` read only page zero, so a caption past the hundredth answered "the clip is not on that track" and a long narration had to be split across tracks | You are changing clip lookup in the CLI, or asking why a long caption track needed several tracks | `docs/evidence/2026-11-15/caption-paging.md` |
| 2026-11-14 regression sweep — 44 journeys run one at a time on an idle host at the round's final revision, all passing, and the list of what a sweep cannot own | You are asking whether the round's changes broke a journey, or which journeys need host state | `docs/evidence/2026-11-14/regression-sweep.md` |
| 2026-11-14 review findings disposition — every remaining P2/P3 row from the two read-only reviews, with the fix, the measurement that decided it, or the reason it was declined | You are asking whether the BeautifulRust review's findings were acted on | `docs/evidence/2026-11-14/review-findings-disposition.md` |
| 2026-11-14 transition GUI and parity — the first journey that puts a transition on a clip through the inspector, and the missing lane that compares a transitioned layer between the two output layouts | You are changing transitions, the inspector's visual form or the parity lanes | `docs/evidence/2026-11-14/transition-gui-and-parity.md` |
| 2026-11-14 undo to saved — a comparison that included the revision counter reported a reversed edit as unsaved work, so the only way to return a project to "saved" was to save it again | You are changing the dirty rule, the close guard or autosave, or asking why the workspace said Unsaved after an undo | `docs/evidence/2026-11-14/undo-to-saved-is-saved.md` |
| 2026-11-14 autosave and recovery journeys — a save that left its own checkpoint behind, so the next open reported a stale recovery copy for a project saved cleanly, plus the three journeys and the on-disk assertions that pin it | You are changing autosave, save-time cleanup or the recovery prompts, or asking whether crash recovery was ever driven through the app | `docs/evidence/2026-11-14/autosave-and-recovery-journeys.md` |
| 2026-11-14 large text and the track header — a 200 % system text size overflowed the 58 px track lane by 7 px on every editor frame, the clamp derived from the lane geometry, and the harness field that made a text-size preference expressible | You are changing the track header, the timeline lane height, or asking whether a large system font is supported | `docs/evidence/2026-11-14/large-text-and-track-header.md` |
| 2026-11-14 export cancellation journey — pressing the `×` mid-export on a 60-second lossless job, what the workspace states afterwards, and the three shorter drafts that failed because the export had already finished | You are changing the export cancel path or its status line, or asking whether a person can cancel and know it | `docs/evidence/2026-11-14/export-cancellation-journey.md` |
| 2026-11-14 narrow-window states — the save word and the export status both vanished below 1100 px, so a 1024 px window carried "is my work on disk" and "did the export finish" as a hue and a tooltip | You are changing the top bar, its responsive gates, or asking why a 1024 px window looked finished when it was not | `docs/evidence/2026-11-14/narrow-window-states.md` |
| 2026-11-14 Linux viewer texture lifetime — the Debian viewer that read `Viewer texture unavailable` because the plugin anchored its state to a registrar the registrant drops immediately, and the journey step that now proves a picture reached the panel | You are asking why Linux showed no picture, or changing the viewer texture plugin | `docs/evidence/2026-11-14/linux-viewer-texture-lifetime.md` |
| 2026-11-13 timeline scroll bar and journey drift — a controllerless Scrollbar that asserted on every clip click, and a journey that could no longer reach the sound fields it was written for | You are changing the timeline's scroll views, or asking why a clip click raised framework errors | `docs/evidence/2026-11-13/timeline-scrollbar-and-journey-drift.md` |
| 2026-11-13 UI journeys on macOS — four real-app journeys at the closing revision, plus an independent probe and two extracted frames of the exported file | You need to know whether a person could use the thing, not whether a gate passed | `docs/evidence/2026-11-13/ui-journeys-macos.md` |
| 2026-11-13 mission status — one row per mission requirement with its verdict, the evidence behind it, and the exact thing missing where the verdict is not PASS | You need the current state of the continuation pass, or you are checking a claim that a gate was green | `docs/evidence/2026-11-13/mission-status.md` |
| 2026-11-13 mission checkpoint — every defect this pass found and fixed, the numbers that justify each one, and the three claims the hosts could not support | You are picking this work up, or asking what it did not verify | `docs/evidence/2026-11-13/mission-checkpoint.md` |
| 2026-11-13 reversed audio decision request — the three answers, what each costs on preview, timeline, undo/redo and export, and why one is recommended; nothing changed pending the owner | You are answering the open reversed-audio decision, or asking what it blocks | `docs/evidence/2026-11-13/reversed-audio-decision-request.md` |
| 2026-11-13 three-host export benchmark — the export throughput rows on all three hosts at this revision, why the Windows leg measured nothing before, and the two hazards in reading a 90-frame probe | You need a current export number, or you are asking whether the Windows benchmark is real | `docs/evidence/2026-11-13/three-host-export-benchmark.md` |
| 2026-11-13 inspector refusal was invisible — an Apply that refused an out-of-range value reported inside the scrolling body while the button lives in a pinned footer, so the button looked dead | You are changing the inspector commit bar, or asking why a validation message had to move | `docs/evidence/2026-11-13/inspector-refusal-was-invisible.md` |
| 2026-11-13 clip names and the paged library — a timeline that named its clips `Media 86c49dd7` because the library arrives fifty items at a time, and why the name now travels with the clip | You are asking why a clip shows a file name rather than an id, or changing the timeline clip view | `docs/evidence/2026-11-13/clip-names-and-paged-library.md` |
| 2026-11-13 seek gate parity and frame leases — a seek that played the noise an export held down (38x / 16 dB), and two pooled leases released on an error path (a short picture accepted by the frame lease, an NV12 scratch entry returned still mapped) | You are asking why preview audio changed after a seek, or why a pooled buffer would fail every frame after one error | `docs/evidence/2026-11-13/seek-gate-parity-and-frame-leases.md` |
| 2026-11-13 recut fidelity and IPC hardening — the rebase that bent every eased curve it cut through, the overshoot pin that still produced an invalid clip, the keyframe bound that dropped the closing value, an IPC host with no read deadline or connection ceiling, and the journey whose speech-server stand-in was never committed | You need the evidence behind R6a's curvature and clamping rules, or the reasoning behind the IPC limits | `docs/evidence/2026-11-13/recut-fidelity-and-ipc-hardening.md` |
| 2026-11-13 edit arithmetic and Escape — an animated clip that could not be split, trimmed, sped up or shortened, the two-halves-replay-the-entrance bug beside it, the shortcut sheet that ignored Escape, and the missing animation parity lane | You need the evidence behind R6a, the recut rule, or the shell's Escape handling | `docs/evidence/2026-11-13/edit-arithmetic-and-escape.md` |
| 2026-11-13 parity and edit arithmetic — the blur that dimmed the picture, the type scale that ignored the canvas, the split/trim/slip rate defect they exposed, and the effect stage costs | You need the evidence behind a 2026-11-13 renderer or timeline-arithmetic change | `docs/evidence/2026-11-13/parity-and-edit-arithmetic.md` |
| 2026-11-13 Windows save sharing stress — lock-duration matrix, the 34 ms empirical ceiling against a 36 ms wall, atomicity over 24 198 concurrent reads, and the "access denied" message that named the wrong cause | You are asking whether the save retry is the right size, or why a locked file reports a permission problem | `docs/evidence/2026-11-13/windows-save-sharing-stress.md` |
| 2026-11-13 repository gate defects — a lock gate that failed on a clean tree since 3131a8f5, a shell lint that covered 34 scripts on one host and 0 on another, an aggregate FAIL that named no lane, and the 639/634 reconciliation | You are trusting a green gate, or asking why one of them lied | `docs/evidence/2026-11-13/repository-gate-defects.md` |
| 2026-11-13 Debian audio device verification — device identity, 120 s drift, callback deadlines, a bit-exact loopback capture, the recovered-xrun false alarm it found, and the audibility limit this host cannot cross | You need the evidence behind the Debian audio claim, or are asking what that host can and cannot prove | `docs/evidence/2026-11-13/debian-audio-device-verification.md` |
| Claims — schema and rules for committed verification claim records | You are recording, auditing or superseding a hosted verification claim | `docs/evidence/claims/README.md` |
| 2026-11-11 performance mission checkpoint — the session's original measurements, rejected experiments and open states | You need the raw record behind a 2026-11-11 row before the durable copies were written | `docs/evidence/2026-11-11/performance-mission-checkpoint.md` |
| 2026-11-10 local-perfection checkpoint — the state and findings of that pass | You need that pass's detail | `docs/evidence/2026-11-10/local-perfection-checkpoint.md` |
| 2026-11-10 local-perfection handover — what was left open and why | You are resuming the local-perfection thread | `docs/evidence/2026-11-10/local-perfection-handover.md` |
| 2026-11-09 receipts index — per-host packaging and native-view receipts at `b8feb51f` | You are checking a 2026-11-09 packaging or visual claim | `docs/evidence/2026-11-09/README.md` |
| 2026-11-09 local-perfection checkpoint — the state and commits of that pass | You need that pass's detail before 2026-11-10 | `docs/evidence/2026-11-09/local-perfection-checkpoint.md` |
| 2026-11-09 local-perfection handover — what was open when that session ran out | You are resuming the local-perfection thread from its start | `docs/evidence/2026-11-09/local-perfection-handover.md` |
| 2026-11-09 next-session prompt — the brief written for the following pass | You need the original framing of the following pass, as history | `docs/evidence/2026-11-09/next-session-prompt.md` |
| 2026-11-09 public release evidence — what was checked before the 0.1.27 tag at `9f86d514` | You are checking a 0.1.27 release claim | `docs/evidence/2026-11-09/public-release.md` |
| Roadmap history — preserved run-by-run receipts moved out of the active roadmap | You need the history behind a roadmap item; read it as history, not current scope | `docs/evidence/PRODUCT_ROADMAP_HISTORY.md` |

## Where a finding belongs

A finding is written once, in the document that owns it, and linked from here when
the date matters:

- a product behaviour or quality standard → the matching `docs/specs/**/spec.md`
- an architecture decision, trade-off or limit → `docs/architecture/` or `docs/adr/`
- a verified procedure → `docs/operations/`
- a tool option, config or profiling method → `docs/reference/` or `docs/platforms/`
- an OS-specific fact → `docs/platforms/<os>/`
- a benchmark number and its environment → `docs/reference/export-performance.md` or
  `docs/reference/media-capability-matrix.md`
- a failed experiment → the reference or platform document it belonged to, with the
  numbers and the condition that would reopen it
- a dated session record → a folder here, named by date

The rule is in [operations/docs-maintenance.md](../operations/docs-maintenance.md);
the reporting vocabulary (CONFIRMED, UNVERIFIED, BLOCKED, DEFERRED, REJECTED) is in
[operations/verification.md](../operations/verification.md).
