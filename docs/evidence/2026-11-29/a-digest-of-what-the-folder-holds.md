# A digest of what the folder holds

Date: 2026-11-29
Matrix row: 142, linked composition (re-render on demand)

## What was wrong

A composition link records a digest over its source bytes, its render parameters and
its dependencies. `CompositionStatus` carries two different digests:

- `digest` — what the link RECORDED when it was rendered.
- `observed_digest` — documented as what the source produces NOW, and printed by
  `or composition status --json`, so it is the field a script would diff.

`observed_digest` was computed by `digest_of_inputs(&bytes, render, dependencies)`,
which folds each dependency's **recorded** digest in. Dependencies were only read to
decide which of them had moved, and that answer went into `state` and `detail` — not
into the digest.

So a scene whose image was edited reported:

```
state: "stale"
detail: "images/logo.png changed since this was rendered"
observed_digest: <equal to digest>
```

Two answers to one question, and the machine-readable one was the wrong one. A caller
comparing `observed_digest` against `digest` to decide whether to re-render was told
"nothing changed" about a render the same status called stale.

## What changed

`dependency_states_and_digests` walks the dependency folder ONCE and answers both
questions: which paths moved, and what each file holds. `digest_of_reads` takes those
digests and folds them in; `digest_of_inputs` remains as the recorded-digest form, so
existing callers and the ledger's own comparison keep their meaning.

Two details matter more than the refactor:

- **A missing file folds in as an EMPTY digest**, not as the value it used to have.
  Otherwise a deleted image would keep the `observed_digest` at its recorded value,
  which is the same class of defect one state over.
- **One walk, not two.** The obvious fix reads the folder twice — once for the states
  and once for the digest. `observed_digest` is asked on every panel refresh, for every
  link, so a render folder of images would be read twice per row to answer one
  question.

## The lane

`a_dependency_is_read_once_for_both_its_state_and_its_digest` walks a real scratch
folder through four states:

| State | What it asserts |
|---|---|
| Current | Nothing moved; `digest_of_reads` with the digests just read equals `digest_of_inputs` with the same files on disk. The two routes agree when there is nothing to disagree about. |
| Image edited | One read answers both. `observed_digest` MOVES — this is the assertion the defect fails — and `status_in` reports exactly the digest the lane computed. |
| Image deleted | The digest slot is `String::new()`, not the recorded value. |
| State after | `status_in` reports `Missing`, agreeing with the walk. |

**Proven red** by folding the recorded digests back in (`let digest =
dependency.digest.as_str();`): the lane fails on the equality with
`digest_of_inputs` and on the `observed_digest` assertion behind it.

One correction the lane itself forced: the comparison against `digest_of_inputs` has
to hand it the digests the walk READ, not the recorded ones. That is not a weakening —
handing it the recorded digests is asking about the render, while the lane is asking
about the folder, which is the distinction the whole slice is about.

## What this does NOT claim

- Nothing re-renders automatically. The ledger still REPORTS; row 142's residual —
  "nothing re-renders or re-imports automatically" — is unchanged, and a filesystem
  watcher is a design decision rather than a missing call.
- The digest is FNV-1a over bytes, not a cryptographic hash. It answers "did this
  change", not "did someone forge this".
- One flaky result was seen while gating this slice: `an_export_of_an_undrawable_grade_still_takes_the_host_route`
  failed once and then passed on six consecutive runs of its own binary and three of
  the whole workspace. That lane's fixture base had already expired once (a blur, then
  a glow, both now drawable), and this failure was a byte comparison rather than the
  device counter — the shape of a GPU-route race, not of this change, which touches
  nothing in the renderer. It is recorded here rather than dismissed because a lane
  that fails once in seven runs is a lane whose green does not yet mean much.
