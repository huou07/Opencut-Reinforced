# Documentation corrective pass — 2026-11-12

Base: `6277ed25` on `main` (`docs: restructure routing into a domain tree and
establish spec.md`). Local only: no push, no PR, no tag, no release, and no
product code touched. Every change in this pass is documentation, the two
documentation gate scripts, or the gate registration lists that name documents.

## What this pass was asked to do

1. Audit all 203 tracked Markdown files, classify them, and route what is active
   without dragging archive material into the routing tree.
2. Split `docs/reference/export-performance.md` (1 949 lines) — index plus
   topic pages, with no number, history or comparison lost and no second copy of
   the data.
3. Resolve the two ADRs numbered `0011`.
4. Decide, from the content, whether `docs/reference/quality.md` (799 lines) and
   `docs/reference/mission-report.md` (975 lines) should be split.
5. Complete specs for capabilities that exist but had none, and independently
   audit the ten that were already `READY`.
6. Review documentation freshness without back-dating anything.

## 1. Markdown audit and routing

Measured with `scripts/check_doc_routing.py`, which is the only check that can
see an orphan: the link gate proves a link resolves, not that a document is
reachable from `AGENTS.md`.

Before: 102 reachable, 101 unreachable. After: **171 reachable, 52 unreachable,
every one of the 52 under `docs/archive/`** — archive material is excluded by
design and keeps its historical paths.

Two catalogue kinds were the reason the count could not simply be pushed to
"everything reachable":

- `tooling/or-agent-workspace/**` (36 files) is a **satellite catalogue**: it
  ships into an installed workspace, so its `AGENTS.md` uses paths relative to
  its own root (`docs/workspace.md`, `.agents/skills/<name>/SKILL.md`,
  `templates/*/README.md`). Resolving those against the repository root is wrong,
  and merging them into the repository tree would break on copy-out.
- `tooling/dsh-or-skills/**` is the same shape: a plugin with its own README and
  seven skills.

`scripts/check_doc_routing.py` therefore learned satellites rather than the
documents learning a fake prefix: `SATELLITE_INDEXES` names the index of each
satellite, the index is reached by exactly one repository-root routing entry, its
entries resolve against the satellite root, and every `.md` under a reached
satellite counts as reachable. `SATELLITE_STAGED` covers `tools/or`, which the
index routes but which is staged per install and never committed
(`tooling/or-agent-workspace/build.mjs:50`).

Files that had no routing entry and now have one:

| File | Routed from |
|---|---|
| `tooling/or-agent-workspace/AGENTS.md` | `docs/features/README.md` — installed workspace catalogue |
| `SECURITY.md` | `docs/reference/README.md` — security policy |
| `crates/or_media/tests/fixtures/README.md` | `docs/reference/README.md` — media fixture provenance |
| `.github/PULL_REQUEST_TEMPLATE.md` | `docs/operations/README.md` — pull request template |
| `CHANGELOG.md`, `CONTRIBUTING.md`, `tooling/dsh-or-skills/README.md` | reached by relative links once the walk follows links outside `docs/` |

The regression test grew a seventh case:
`scripts/test_check_doc_routing.py::test_a_satellite_catalogue_routes_its_own_tree`
builds a fixture satellite, asserts it passes, deletes one of its documents and
asserts the failure. `python3 scripts/test_check_doc_routing.py` → 7 tests, OK.

## 2. `export-performance.md` split

The 1 949-line page became an index plus seven pages under
`docs/reference/performance/`:

| Page | Carries |
|---|---|
| `2026-11-06-compositing-and-stages.md` | GPU text compositing, the text-row correction, copy-free plane handoff, ink scissor, hardware decode not adopted, stage concurrency |
| `2026-11-07-conversion-and-matrix.md` | keyframe baseline, one-pass NV12 conversion, queued NV12 readback, the `480e0a53` matrix |
| `2026-11-08-stage-trace-and-profiles.md` | where the pipeline waits, rejected readback experiments, encoder work that shipped, per-profile encoders, the 4K split, three hosts at one revision |
| `2026-11-10-owner-project.md` | the owner's project on three hosts, what bounds each format, copies and cores, the encoder stage, the render-call breakdown |
| `2026-11-10-preview-and-audio.md` | preview and playback measurements, what a Windows frame is made of, the audio callback deadline, preview at the final revision |
| `2026-11-11-webm-writer.md` | the writer-thread fix, three interleaved runs per arm, whole-project rows, byte and hash identity, what is left on WebM |
| `rejected-experiments.md` | every measured-then-dropped path with the numbers, why it was dropped and what would reopen it, plus the five measured dead ends moved out of `quality.md` |

The index (`docs/reference/export-performance.md`, same path so every inbound
link still resolves) keeps the measuring method, the machines, the current
ceilings, "what the rows prove" and the known limits, and carries the campaign
table.

**Why campaign pages, not one page per codec.** The brief listed MP4, WebM, FFV1,
preview, audio and methodology. Keyword scoring of the dated sections showed they
interleave formats inside a single session (`1086` reads mp4:28, webm:24,
ffv1:15; `1205` reads webm:18, ffv1:15, mp4:9), so a codec split would separate
arms that were measured back to back and destroy exactly the comparison the rows
exist to make. Splitting by campaign keeps each session whole; the formats are
still separable through the index, the ceilings table and the per-format "what
bounds it" sections.

**Verification that nothing was lost.** A `collections.Counter` diff of
blank-stripped lines between `git show HEAD:docs/reference/export-performance.md`
and the concatenation of index + seven pages: 1 634 old non-blank lines against
1 707 new, with **13 missing distinct lines only**, all of them prose that was
deliberately reworded or renamed (the old scope paragraph, `## Measuring` →
`## Measuring method`, `### Rejected at 2026-11-11` → its own page heading, and
one intro paragraph). No measured row, table or hash is missing.

## 3. ADR 0011

Two records claimed `0011`: the frame-handoff and zero-copy record of 2026-10-27
and the Linux delivery-encoder record of 2026-11-03. The index listed both, and
labelled the first `Proposed` while its own file said `Implemented` — a second
defect.

Resolution: the **Linux encoder keeps `0011`**, because nine places outside the
documentation resolve that filename directly —
`tools/ffmpeg-link-probe/src/main.rs:31`, `crates/or_media/src/lib.rs:69`,
`docs/features/export.md:114`, `docs/reference/security-licensing.md:25`,
`docs/reference/technology-review.md:86`, `docs/reference/release.md:137`,
`docs/reference/media-capability-matrix.md:118`,
`scripts/build_desktop_export_codecs.sh:252`, `scripts/verify_ffmpeg_helpers.py:73`
— and renaming it would break code comments and build scripts to satisfy a
document number. The frame-handoff record became
`docs/adr/0015-export-frame-handoff-and-hardware-colour.md`, which also fixes the
wrong index label. Bare "ADR 0011" references that meant the frame-handoff record
were repointed: `docs/architecture/realtime-plane.md`,
`docs/reference/quality.md`, `docs/specs/components/renderer/spec.md`. Also fixed:
`docs/adr/0014-motion-easing-curves.md` had no `Date:` line.

## 4. `quality.md` and `mission-report.md`

- `docs/reference/quality.md` — **kept, one move**. An aggressive split (all
  budget rows into their own page) was drafted and rejected: the dated budget rows
  are one continuous series that serves the attribute table, and separating each
  row from the attribute it proves loses the reason the row exists. The only
  content moved is `### Measured dead ends (2026-10-27)`, which belongs with the
  other rejected experiments; the section is now a pointer to
  `docs/reference/performance/rejected-experiments.md`, and the assembly finding
  there records that the 2026-11-11 measurement supersedes it in part.
- `docs/reference/mission-report.md` — **kept whole**. It is a dated delivery
  log: 0.1.22, 0.1.23, 0.1.27 receipts, per-host rows, installer checks and GUI
  journeys in order. Splitting a chronological log by topic would break the
  sequence that makes it readable and would duplicate the numbers that already
  live in the reference pages.

## 5. Specs

Nine capabilities had an implementation and no spec. All nine now have a
`Status: READY` spec with numbered requirements, acceptance criteria, a test
mapping and a recorded test-gap paragraph:

| Spec | Requirements | Acceptance criteria | Basis |
|---|---|---|---|
| `docs/specs/features/text-captions/spec.md` | 18 | 10 | formatting bounds, SRT/WebVTT refusal codes, transcription provenance |
| `docs/specs/features/effects-audio/spec.md` | 18 | 10 | closed effect set, keyframes, ducking, noise gate |
| `docs/specs/features/assistant/spec.md` | 17 | 10 | ACP contract, states, bounds, mutation-vs-runtime split |
| `docs/specs/features/assistant-plans/spec.md` | 15 | 9 | `or.edit-plan/1` parsing and the write path |
| `docs/specs/features/workspace-ui/spec.md` | 17 | 10 | shell, library, settings, guided mode, interaction rules |
| `docs/specs/features/motionscene/spec.md` | 18 | 10 | declarative document, bounds, deterministic raster path |
| `docs/specs/features/templates/spec.md` | 12 | 10 | the three kinds, review and apply |
| `docs/specs/features/external-tools/spec.md` | 15 | 10 | catalog states, spawn bounds, provenance |
| `docs/specs/features/agent-workspace/spec.md` | 16 | 10 | install, versioned refresh, project binding |

Audit of the ten existing `READY` specs (the fifth brief item) found three real
defects and two structural gaps, all fixed:

- `docs/specs/components/audio-mixer/spec.md` R2 stated the current mechanism
  (`partition_point` over `CachedAudioChunk.end`) as the requirement. Rewritten as
  the standard — lookup cost follows the overlapping chunks, not the cache size —
  with the mechanism named as one acceptable implementation.
- `docs/specs/components/renderer/spec.md` R3 gave PSNR ≥30 dB, ink centroid
  ≤0.5 px and "black stays black" with no workload, backend or aggregation
  attached. It now names the composition, the test that measures it, the real
  backends it was measured on (Metal and Mesa, 62.60 dB on both) and the rule that
  a backend that cannot reach the floor does not get a parity claim.
- `docs/specs/features/export/spec.md` had no `## Performance and resources`
  section at all, so the throughput rules lived only in prose elsewhere. Added:
  a claim is per `(profile, host, lane, workload)`, at least three interleaved
  runs on one binary, idle host with the load figure stated, bounded queues and
  streaming audio — with the measured ceilings linked rather than copied.
- Nine specs were missing `## Open decisions`; added, each naming what is
  genuinely undecided and what evidence would settle it (transcription latency,
  permission-opt-in negative test, non-macOS runs, background-run automation,
  per-version golden frames, palette coverage, two-path plan equality, and so on).
- Requirement and acceptance-criterion ordering and numbering verified across all
  19 specs: `R1..Rn` and `AC1..ACm` are contiguous, every AC appears in the test
  mapping, and no requirement is written in lowercase "must" while its siblings
  use `MUST`.

Test-reference check: a script over all 19 specs resolves every
`` `path::test_name` `` citation — file exists, and each (brace-expanded, comma
split) test name is a substring of the file. Result: **0 problems** after
prefixing bare filenames with their real paths.

## 6. Freshness

No bulk date bump. Review dates were changed only where the content changed:

- `2026-11-12` on the nine new specs, the seven new performance pages, the
  rewritten index, `docs/reference/quality.md`, `docs/specs/README.md`,
  `docs/specs/components/{audio-mixer,renderer}/spec.md`,
  `docs/specs/features/export/spec.md`, the three updated routers and
  `docs/operations/docs-maintenance.md`.
- Unchanged: `docs/reference/mission-report.md` (2026-11-08 receipt log; the only
  edit was one link, so the date stays), `docs/architecture/realtime-plane.md`
  (reviewed 2026-10-26; the edit is an ADR number), and every specification whose
  reviewed content did not change.

Two groups are routed but deliberately out of the freshness scope, now stated in
`docs/operations/docs-maintenance.md`:

- **Satellite catalogues** — reviewed when their own content changes, not against
  this repository's window.
- **Repository-policy files** — `SECURITY.md`, `.github/PULL_REQUEST_TEMPLATE.md`,
  `crates/or_media/tests/fixtures/README.md`. They state a policy, a form and a
  provenance record. Adding a review date would be a stamp with nothing to review.
  Excluded is not unverified: `scripts/check_doc_routing.py` still requires every
  routed path to exist.

## Gates

| Gate | Result |
|---|---|
| `bash scripts/check-repo.sh` | PASS — 1 086 tracked files, whitespace, paths, size, licence, key-file, docs, claims, dependency boundary, host-appropriate hermetic suites, shellcheck |
| `python3 scripts/check_doc_links.py` | PASS — 219 Markdown files |
| `bash scripts/check_doc_freshness.sh` | PASS — window 120 days |
| `python3 scripts/check_doc_routing.py` | PASS — 12 routing pages, 171 reachable documents |
| `python3 scripts/test_check_doc_routing.py` | PASS — 7 tests |

The link checker reads `git ls-files`, so it only sees tracked files: it reports
203 files before staging and 219 after.

## What is still missing, and why

- **`docs/specs/features/motion-assets/spec.md` is `DRAFT`, not written.** The
  reusable asset document, the classifier and the library store exist and are
  documented, but the normative contract would restate ADR 0010 until the deferred
  live-clip gate is decided. The catalogue says `DRAFT` with that basis instead of
  publishing an empty heading.
- **`or_core` and the IPC local transport have no separate spec, on purpose.**
  Their invariants are `docs/specs/architecture/spec.md` R1–R22 and their
  behaviour is proven by `crates/or_core/src/application/tests/` and
  `crates/or_ipc/tests/`. A second spec would be a second source of truth for the
  same contract.
- **Cross-platform verification is thin in places, and the specs say so.** The
  macOS host is the only one this session controls. Transcription, MotionScene
  materialisation, template journeys, external-tool background runs and the
  installed workspace on Linux/Windows are marked `UNVERIFIED` in their specs
  rather than assumed.
- **Two structural test gaps are recorded, not hidden.** Assistant permission
  opt-in has no negative test, and there is no test proving every palette entry
  opens a surface. Both are named in the spec's test-gap paragraph and in its open
  decisions.
- **`docs/reference/quality.md` and `mission-report.md` stay long.** Their length
  is data density, not mixed concerns: a continuous measurement series and a
  continuous delivery log. Splitting either was considered and rejected above.
