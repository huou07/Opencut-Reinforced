# Specifications

Last reviewed: 2026-11-12

Scope: the normative contract system — what a `spec.md` is, where it lives, how
to write one, and the status of every capability. A spec states what the product
must do and the minimum quality it must reach; it is not a description of the
current code.

A feature or component document in `docs/features/` or `docs/architecture/`
explains what exists and how to use it. The spec states what must be true and
how that is proven. When they disagree, the spec decides whether the code or the
contract is wrong, and one of them has to change with evidence.

## Layout

```text
docs/specs/
  README.md              this document: rules, template, catalogue
  architecture/
    spec.md              system-wide invariants every subsystem inherits
  features/
    <feature>/spec.md    one per user-facing capability
  components/
    <component>/spec.md  one per internal component with its own contract
```

One responsibility per spec. A capability that spans two independent contracts
gets two specs, not one long file. A spec sits next to nothing else: it holds no
procedure, no benchmark table and no history. Link to the document that owns
those instead.

## Rules

1. **Normative, not descriptive.** Write "the mixer MUST mix a 10 ms block
   within the deadline", not "the mixer is fast". A requirement that cannot
   fail is not a requirement.
2. **Verifiable or explicitly unresolved.** Every requirement is either
   measurable or observable in a stated way. When no defensible number exists,
   record the current measurement, the method, the known limit and what must be
   decided — never invent a target.
3. **Quantitative standards carry their conditions.** A performance requirement
   names the workload, the machine class, the build lane, the measurement point
   and the aggregation (mean, median, p95). A single small benchmark never
   stands for the whole user experience.
4. **No weakening to fit the code.** Requirements, acceptance criteria, quality
   targets and edge cases are not deleted or relaxed so an existing
   implementation passes. A contract change needs evidence and a stated impact.
5. **Traceable.** Requirements are numbered (`R1`, `R2`, …) and acceptance
   criteria (`AC1`, `AC2`, …). Every acceptance criterion appears in the test
   mapping with the check that proves it, or is listed as a test gap.
6. **Cross-platform by default.** Where macOS, Linux and Windows genuinely
   differ, say so; where they do not, do not invent a difference. An unverified
   platform is `UNVERIFIED`, never "should work".
7. **Status is public.** A spec that is incomplete says so at the top and in the
   catalogue below. An empty heading is never a finished specification.
8. **No product code in a spec.** Paths and symbols may be cited to make a
   requirement checkable; step-by-step commands belong in operations documents.

## Template

Copy the sections that carry content for this capability; do not fill empty
headings.

```markdown
# Specification — <capability>

Status: READY | DRAFT | NEEDS_EVIDENCE
Last reviewed: YYYY-MM-DD

Scope: what this contract governs, and what it explicitly does not.

Owning documents: feature/architecture docs that explain the implementation.
Implementation: the primary source paths.

## Purpose

The problem this capability solves and who observes the result.

## User-visible behaviour

What a user can observe, including states, boundaries and the conditions that
make an action unavailable.

## Requirements

- **R1** …
- **R2** …

## Data model and invariants

Identities, exact values, half-open ranges and the properties that must hold
across every operation.

## Component responsibilities and contracts

Which component owns which part, and the interface between them.

## Errors, cancellation and recovery

What happens on failure, cancel, retry, stale input and restart.

## Performance and resources

Budget, workload, measurement point, aggregation, resource ceilings.

## Cross-platform behaviour

Per-platform differences that are real, and the ones that are unverified.

## Acceptance criteria

- **AC1** … — verified by <check>.

## Test mapping

| Criterion | Check | Kind |
|---|---|---|

## Non-goals and rejected alternatives

Decided limits, with the reason and the measurement where one exists.

## Open decisions

Questions that cannot be answered safely from evidence yet, and what would
answer them.
```

## Workflow

A spec is read before code and checked after it. The loop, the definition of
done and the rule against weakening a spec live in
[operations/workflow.md](../operations/workflow.md). Evidence classes and how a
result is reported live in
[operations/verification.md](../operations/verification.md).

## Catalogue

`READY` means the normative content is complete and every acceptance criterion
has a check. `DRAFT` means the coverage has a named hole. `NEEDS_EVIDENCE` means
a requirement cannot be stated until a measurement or product decision exists.
`NOT_STARTED` means no spec file exists yet; the capability is owned by the
named document and is listed so the gap is visible.

### Architecture

| Spec | Status | Basis |
|---|---|---|
| [System invariants](architecture/spec.md) | READY | planes, revision, persistence and dependency boundaries are implemented and tested |

### Features

| Spec | Status | Basis |
|---|---|---|
| [Editing](features/editing/spec.md) | READY | command/undo/revision contract is implemented in `or_core` and driven by the timeline journeys |
| [Preview and playback](features/preview-playback/spec.md) | READY | transport and timing contract implemented; pacing measured on three hosts |
| [Export](features/export/spec.md) | READY | profile, encoder and staging contract implemented; artifacts probed independently |
| [Media import](features/media-import/spec.md) | READY | probe matrix, refusal codes and import batch behaviour implemented and journey-tested |
| [Project lifecycle](features/project-lifecycle/spec.md) | READY | save, recovery, conflict and migration contract implemented and tested |
| [Captions and text](features/text-captions/spec.md) | READY | bounds, import/export refusal codes and transcription provenance are implemented and tested |
| [Effects, colour and audio controls](features/effects-audio/spec.md) | READY | closed effect set, keyframe and ducking rules and the noise gate are implemented and tested |
| [Assistant panel](features/assistant/spec.md) | READY | ACP contract, states, bounds and the runtime-vs-mutation split are implemented |
| [Assistant edit plans](features/assistant-plans/spec.md) | READY | the `or.edit-plan/1` parser and the per-clip write path are implemented and tested |
| [Workspace and UI shell](features/workspace-ui/spec.md) | READY | shell, library, settings and interaction rules are implemented and guarded by widget tests |
| [MotionScene](features/motionscene/spec.md) | READY | declarative document, bounds and the deterministic raster path are implemented and tested |
| [Templates](features/templates/spec.md) | READY | the three kinds, the plan review and the apply path are implemented and tested |
| [Companion tools](features/external-tools/spec.md) | READY | catalog states, spawn bounds and provenance are implemented and tested |
| [Installed agent workspace](features/agent-workspace/spec.md) | READY | bundle install, versioned refresh and project binding are implemented and tested |
| Motion assets | DRAFT | the reusable asset document and library exist ([features/motion-assets.md](../features/motion-assets.md)); a normative spec would repeat ADR 0010 until the deferred live-clip gate is decided |

### Components

| Spec | Status | Basis |
|---|---|---|
| [Renderer](components/renderer/spec.md) | READY | preview/export parity gate and compositing measurements exist |
| [Decoder](components/decoder/spec.md) | READY | seek, generation and cancellation behaviour is implemented and traced |
| [Encoder and writer](components/encoder/spec.md) | READY | pipelined writer implemented with byte-identity and decoded-hash checks |
| [Audio mixer](components/audio-mixer/spec.md) | READY | chunk-index fix implemented; deadline and overrun evidence on three hosts |
| Project core (`or_core`) | NOT_STARTED | invariants live in [architecture/spec.md](architecture/spec.md); a separate spec would duplicate them |
| IPC host and local transport | NOT_STARTED | covered by [architecture/spec.md](architecture/spec.md) R6/R7 and `crates/or_ipc/tests/` |
