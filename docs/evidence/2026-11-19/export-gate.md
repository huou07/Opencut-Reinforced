# The export gate — one encoder budget for the whole machine

**Date:** 2026-11-19
**Revision:** the named-buses slice onward (`d1afd96c` .. this commit)
**Host:** macOS M5 (10 cores), Debian i5-13500T/UHD 770, Windows Core 5 120U

## The defect

Every project runtime builds its own scheduler:

```rust
export_jobs: JobManager::new(JobManagerConfig::new(1, 1, 32).expect("valid bounded export jobs"))
```

One pool per runtime is right for FAIRNESS — a job belongs to the instance that
asked for it, so one project's queued work cannot starve another's, and a cancel
can be scoped to the project that requested it (see
[`job-scheduler-fairness.md`](../2026-11-17/job-scheduler-fairness.md)). It is
wrong for CAPACITY: the pool counts its own worker, and a second pool in the same
process cannot see the first. Three projects open is three one-worker pools, and
three encoders writing three files at once on a machine that does not become
three times faster. What it becomes is slower and hotter, with the export the
person is watching finishing behind two they are not.

The mission states the requirement directly (Part B §7): no project may create an
unbounded worker pool that makes everything contend for CPU, GPU and RAM. A
per-project pool of one is bounded within the project and unbounded across the
workspace, which is the same failure one level up.

## The fix

`crates/or_core/src/jobs.rs` gained a process-wide `ExportGate`: a capacity
counter with a `Condvar`, admitting `EXPORT_SLOTS = 2` concurrent exports.

- The gate is ONE global (`static GATE: OnceLock<Arc<ExportGate>>`, behind
  `export_gate()`), not one per runtime, because the resource being budgeted is
  the host's encoders. This is the only process global the design accepts, and it
  holds a COUNT — not project state.
- `try_acquire()` never blocks. An export that cannot take a slot is REFUSED with
  `EXPORT_GATE_BUSY`, because a submitter inside an IPC handler that waits on an
  encoder is a window that has stopped answering. `acquire_timeout` exists for
  callers that are not inside such a handler (a batch driver, and the lanes).
- `ExportSlot` releases in `Drop`, not on a happy path, so a cancelled, failed or
  queue-refused export gives its slot back. A happy-path release would leak a slot
  per cancelled export and the machine would slowly stop exporting.
- The slot is taken BEFORE the program load, the frame count and the encoder
  probe: an export that cannot run must not do the work of one first.

### Why two slots

Not one: the whole point of a multi-project workspace is that a background export
may proceed while the person exports something they are watching. Not four:
`docs/reference/export-performance.md` records the encoder saturating the cores
it is given while the renderer waits for it, so a second concurrent encode does
not overlap usefully, and at four the two interactive exports each lose most of
their share. Two is measured policy, named as a constant so a lane can assert it
and a document can cite it — not a number invented per call site.

## Surfaces

- **Bridge**: `PreviewRuntime` holds `export_gate: Arc<or_core::ExportGate>`
  (`export_gate()` in production, `using_gate(...)` in a lane) and returns
  `ExportResponse::failure("EXPORT_GATE_BUSY", "…try again when a running export
  finishes")` from the real submit path.
- **GUI**: `exportJobLabel` in `apps/or_app/lib/shell/export_flow.dart` maps
  `EXPORT_GATE_BUSY` to "Another export is using the machine — try again when it
  finishes". The generic path would have shown the engine's own sentence, which
  reads like a broken format rather than a busy machine.
- No new CLI verb: `or export start` already surfaces a failed start as an
  application failure carrying the host's `error_code`, so the code reaches an
  agent unchanged and a retry loop can key on it.

## Lanes

`crates/or_core/src/jobs.rs` — four:

- `the_export_gate_admits_exactly_its_capacity` asserts the COUNT of successful
  acquisitions, not a boolean about the first refusal: "one at a time" and "two"
  both answer `Some` then `None`, and only the number separates them.
- `an_export_slot_is_released_by_drop_and_by_hand_and_never_below_zero`
  (its first draft bound the slot as a temporary expression, which was dropped on
  the same line, so the count read zero for the wrong reason).
- `acquiring_a_held_slot_times_out_then_succeeds_once_it_frees` releases from
  another thread, so the waiting call must be woken by the condvar rather than
  finding the slot already free.
- `a_zero_capacity_gate_still_admits_one_export` — a zero gate would refuse every
  export forever, which is a broken policy, not a bounded one.
- `every_runtime_shares_one_gate` holds `Arc::ptr_eq` and the capacity constant.

`crates/or_app_bridge/src/preview.rs` — three:

- `a_full_machine_refuses_an_export_instead_of_queueing_it`
- `two_runtimes_share_one_gate_instead_of_one_pool_each` — the defect itself: a
  slot taken by one runtime must be refused by another runtime's gate.
- `a_full_machine_makes_the_submit_path_refuse_with_a_retryable_code` — drives
  `handle_export_request` itself. The two above ask the gate directly and would
  stay green if the submit path never called it, which is exactly the shape of the
  original defect: every project already had a working `JobManager` and a green
  suite while three of them encoded at once.

`apps/or_app/test/export_flow_test.dart` —
`a busy machine says so, and the next attempt is not blocked` asserts the label,
that a refusal holds no slot (`isActive` false), and that a later attempt reaches
the gateway again rather than latching the refusal.

### Proven red

- Capacity off by one (`>= self.capacity + 1`):
  `a third export must be refused: the machine has two slots`.
- `Drop` no longer releasing: `an_export_slot_is_released_by_drop_and_by_hand_and_never_below_zero`.
- Submit path bypassing the gate (taking a slot from a private one-worker gate
  when the real gate is full): `the refusal needs a stable code a caller can
  retry on: set the sequence frame rate before exporting` — left
  `"SEQUENCE_FRAME_RATE_REQUIRED"`, right `"EXPORT_GATE_BUSY"`, which is the
  refusal the person never sees.
- The GUI label deleted: `Expected: 'Another export is using the machine — try
  again when it finishes' Actual: 'this machine is already encoding'`.

## What this is not

- Not a scheduler change: priority and ownership still order the QUEUE inside one
  runtime, and a running export is never preempted to make room.
- Not a memory or CPU budget for preview, decode or AI jobs — those have their own
  budgets (`RuntimeBudgets`) and the gate covers encoders only.
- Not per-host tuning: the count is a constant. A slower machine with two cores
  still admits two, and evidence for a host-specific count would need a measured
  row per host rather than a guess.
- Not a queue: a refused start is not remembered, so the person or the agent
  retries. A remember-and-start-later queue would need its own progress and cancel
  semantics beside the job manager's.
