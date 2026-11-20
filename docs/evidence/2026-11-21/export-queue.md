# An export that waits instead of an export that is refused

The machine-wide gate (`docs/evidence/2026-11-19/export-gate.md`) fixed three open
projects running three encoders at once. It fixed it by **refusing** the third:

```
EXPORT_GATE_BUSY: this machine is already encoding as many exports as it can;
the export was not queued — try again when a running export finishes
```

That sentence is an instruction to a person about work the machine can schedule
itself. Part H asks for an export QUEUE, and a queue is not a nicer refusal: it is
a different place for the wait.

## The wait moves into the job

`ExportGate::acquire_until(cancelled) -> Option<ExportSlot>` replaces
`try_acquire` on the submit path. Two properties matter more than the API:

- **The submit path never blocks.** `handle_export_request` still answers a job id
  at once, because a submitter waiting inside an IPC handler is a window that
  stopped answering — the reason the gate was non-blocking to begin with. The
  request is accepted, the job reports `queued`, and the SLOT is taken inside the
  job closure.
- **A waiting job can be cancelled.** The wait is a condvar loop with a 50 ms
  slice, and each wake asks `job.is_cancelled()`. The person is not told to come
  back later; they are shown a queued export they can stop.

## Two safety properties, each with a lane

1. **A waiting job holds nothing.** `a_full_machine_queues_the_export_instead_of_refusing_it`
   takes the machine's only slot, submits a second export, and asserts
   `gate.in_flight() == 1` — the queued request charged nothing. It also asserts
   the request got PAST the gate, because a queue that is really a refusal would
   answer `EXPORT_GATE_BUSY`: the lane asserts the next check's code
   (`SEQUENCE_FRAME_RATE_REQUIRED`), which is reachable only by a request the gate
   admitted.
2. **A cancel costs no capacity.** `a_cancelled_wait_does_not_charge_the_gate`
   checks a waiter cancelled before it starts takes nothing, then admits three
   waiters of whom one cancels itself while the other two must each be admitted
   exactly once, ending at `in_flight() == 0`.

Both proven red:

- charging the slot before it is free → `the running export's slot is the only one
  charged`, `left: 2 right: 1`;
- ignoring the cancellation flag → `a waiter cancelled before it starts must give
  up at once; a wait that ignores its own cancellation blocks the machine until an
  unrelated encode finishes`, `left: Err(Timeout) right: Ok(true)`.

**The second mutant hung the first version of the lane**, which is itself the
finding: a lane that joins a thread waiting for ever reports the harness's timeout,
not the defect. The assertion now runs the wait on its own thread and receives with
`recv_timeout(2 s)`, so the defect fails in two seconds with a sentence. A lane
whose red is a timeout is a lane nobody can read.

## Surfaces

- Bridge/GUI: a queued job is `isActive` (it is work the person can cancel) and
  the status line reads `Waiting for the machine to finish another export`, keyed
  off `state == 'queued'`. Folding it into `Exporting` would say the encoder is
  working on your file when it is working on somebody else's. Lane
  `a queued export says it is waiting for the machine` (**proven red** by restoring
  the old `Export queued` label).
- `EXPORT_GATE_BUSY` stays in `exportJobLabel` for a host that predates the queue;
  the comment says so, because a stale code with no comment reads as dead code.

## What this is not

- **No queue length or position.** The manager owns the ordering, the UI shows
  "waiting" without saying "second in line".
- **No priority between exports.** The job scheduler's priority orders the queue,
  but an export that has been admitted to the job pool and is waiting on a slot is
  not reordered by project activity.
- **No admission control on the queue itself.** A hundred submitted exports are a
  hundred jobs; only `EXPORT_QUEUE_FULL` from the job manager bounds that, and it
  is per runtime.
