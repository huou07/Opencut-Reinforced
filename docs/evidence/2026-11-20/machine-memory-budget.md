# One memory allowance for the whole machine

The handoff's remaining scheduler gap read: "no shared GPU/memory budget across
projects". The export gate (2026-11-19) had already bounded *encoders*; nothing
bounded the memory that the previews, decoders and audio queues of several open
projects charge at the same time.

## The defect

`PreviewRuntime` is created once per project — `start_project_host` builds one at
`crates/or_app_bridge/src/api/project.rs:113` — and its constructor minted a
fresh `RuntimeBudgets`:

```rust
let budgets = RuntimeBudgets::new(
    BudgetLimits::new(4, 256 * 1024 * 1024).expect("nonzero render budget"),
    BudgetLimits::new(AUDIO_DECODE_QUEUE_CAPACITY, 32 * 1024 * 1024)
        .expect("nonzero audio budget"),
    BudgetLimits::new(16, 256 * 1024 * 1024).expect("nonzero decode budget"),
);
```

`RuntimeBudgets` holds `ResourceBudget { limits, state: Arc<Mutex<BudgetState>> }`,
so two calls build two *separate* sets of counters. Three open projects therefore
had three 256 MiB decode allowances, three 256 MiB render allowances and three
audio queues: the numbers were per-project caps wearing the name of machine
limits. The WGPU device was already process-global (`RENDER_DEVICE`), which made
the mismatch visible — one GPU, three memory ceilings.

This is the same shape the export gate fixed for encoders, so it takes the same
fix: one set of counters, shared.

## The fix

`crates/or_runtime/src/lib.rs`:

- Six named constants — `MACHINE_RENDER_FRAMES = 4`, `MACHINE_RENDER_BYTES = 256 MiB`,
  `MACHINE_DECODE_FRAMES = 16`, `MACHINE_DECODE_BYTES = 256 MiB`,
  `MACHINE_AUDIO_IN_FLIGHT = 256`, `MACHINE_AUDIO_BYTES = 32 MiB`. They are the
  numbers a single project was already allowed, written down once instead of
  being spelled inline in a constructor.
- `pub fn machine_budgets() -> RuntimeBudgets`, backed by a
  `static MACHINE: OnceLock<RuntimeBudgets>`. The `OnceLock` holds the *value*,
  and `RuntimeBudgets` derives `Clone` over `Arc`-backed budgets, so every clone
  shares one set of counters.
- `RuntimeBudgets::machine()` as the readable name production calls.
- `RuntimeBudgets::new` is untouched: a lane that wants its own counters still
  gets them, which is why all the existing budget lanes keep their meaning.

`crates/or_app_bridge/src/preview.rs`, the constructor:
`let budgets = RuntimeBudgets::machine();`

### Why ceilings and not reservations

A budget here is a lease the decoder or renderer takes when it holds bytes, not
an allocation made on behalf of a project that is idle. One project may use the
whole machine when nothing else is running — a lane asserts exactly that — and a
project that holds nothing costs nothing. The bound is on the *sum*, which is the
only thing several projects can violate together.

### What deliberately did NOT change

`crates/or_media/src/lib.rs::video_frame_decodes` keeps private counters. It is a
one-shot import probe — one session, one frame — and charging it to the machine
allowance would let an import crowd out the preview somebody is watching. The
comment there previously said the probe ran beside "the preview runtime, which
owns its own budgets"; that sentence was the defect written down, and is now
replaced with the reason the probe is deliberate.

`prepare_export_audio_cache` (crates/or_app_bridge/src/preview.rs:5199) keeps its
own counters too, sized from the worker count. It is export-only work that runs
while the viewer may still hold leases, and its comment already says so.

## Proof

Three lanes, each proven red against the code it guards.

| lane | file | what it pins |
|---|---|---|
| `the_machine_budgets_are_one_allowance_not_many` | crates/or_runtime/src/lib.rs | A lease taken through one handle is visible through the other; the machine can be filled by one project; the release returns to zero. |
| `explicit_budgets_are_independent_of_the_machine` | crates/or_runtime/src/lib.rs | A lane's own `RuntimeBudgets::new` does not charge the machine — `new` still isolates. |
| `two_runtimes_share_one_memory_allowance_instead_of_one_each` | crates/or_app_bridge/src/preview.rs | Two `PreviewRuntime::new()` values — the production constructor, not a test one — see each other's bytes. |

Proven red, verbatim:

- Dropping the `OnceLock` and returning a fresh `RuntimeBudgets` each call:
  `assertion left == right failed: a second handle must see the bytes the first one charged`
  with `left: 0, right: 1024`.
- Restoring the four-inline-limits constructor in `PreviewRuntime::with_export_gate`:
  `assertion left == right failed: the second project must see the memory the first one is holding`

The second mutant is the *original* code, which is the point: the lane fails on
the defect it was written for, not on a synthetic edit.

## What this is not

- **Not a GPU budget.** WGPU exposes no portable way to ask how much memory an
  adapter is using, so there is nothing to count. The GPU device is shared; its
  memory is not measured.
- **Not a scheduler.** There is still no queue that decides *which* project's
  decode goes next — the export gate limits encoders, and these budgets bound
  bytes held, but an active project does not yet win arbitration for a CPU core.
  Priority lives in the job queues (`JobPriority`), not here.
- **Not a per-project quota.** One project can use the whole allowance. That is
  deliberate: a fair-share quota would refuse work to the only project open.
