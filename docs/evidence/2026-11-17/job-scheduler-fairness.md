# The job queue was first-come-first-served, so one project could starve another

Date: 2026-11-17
Revision: `52d2d33e` (measured and changed on this tree)

## What the mission asks and what the code did

Part B of the mission requires that several projects and several AI agents can work
at once, with *"per-project job queues, concurrency limits, priority for the active
project, fair scheduling for background projects, and job identity and ownership"*.

`crates/or_core/src/jobs/manager.rs` had a correct bounded worker pool and none of
that. Its own architecture page said so:

> This is not a realtime scheduler: playback-critical decode, audio and render work
> must eventually outrank opportunistic thumbnail, waveform, proxy and AI work.
> There is no job progress API, job persistence or priority system yet.

The queue was a `VecDeque<JobId>` popped from the front. A job had a `JobKind` and
nothing else: no statement of who submitted it, and no statement of how badly anyone
wanted it. Two consequences, both of them the mission's stated failure mode:

1. **Starvation.** A project that queued thirty background analyses first kept the
   workers. A tab a person was actively looking at waited behind all thirty.
2. **No isolation.** Nothing could answer "which jobs are this project's", so a
   closing tab had no safe way to cancel its own work — the only available filter
   was `JobKind`, and cancelling "the thumbnails" would cancel another project's
   thumbnails.

## The change

Two scheduler facts on every job:

- **`JobOwnerId`** — either `JobOwnerId::shared()` for application-wide work, or
  `JobOwnerId::project(ProjectInstanceId)` for one loaded runtime instance. The
  project owner is keyed on the *instance*, not the project id, because one project
  can be open twice and the two instances are not the same work. `shared()` is a
  fixed constant, not generated: two runs must agree on what "shared" means or a job
  record cannot be compared with a previous one.
- **`JobPriority`** — `Interactive`, `Normal`, `Background`, ordered by urgency.

`PendingJob::order_key` returns `(priority, times this owner has been started,
arrival sequence)`. The middle key is the fairness; the last keeps the order
deterministic so a lane can assert it. `take_next_pending` is a linear scan over a
queue bounded in the tens — chosen over a binary heap whose keys would need updating
whenever the served counts change, and the scan keeps the whole rule in one readable
place.

`jobs_of_owner(owner)` returns that owner's snapshots oldest-first. The media
artifact service now submits as `shared`/`Normal`, which is the honest answer: a
thumbnail or waveform belongs to the cache, and several projects may be waiting on
the same key.

Priority orders the **queue**; it does not preempt a running job. An encode cannot be
interrupted at an arbitrary point without losing the file, so claiming preemption
would be claiming something the code does not do.

## The lanes, and the two mistakes made writing them

**`two_owners_take_turns_instead_of_queueing_behind_each_other`** — A submits three,
then B submits three, behind one blocking job. Requires at least four owner switches.

- First draft submitted `A,B,A,B,A,B` and passed **with fairness disabled**. The
  probe run caught it: interleaved submission lets plain arrival order look fair, so
  the lane asserted nothing. Rewritten to submit all of A's first.
- Proven red with the fairness key removed:

  ```
  six queued jobs from two owners switched owner only 1 times:
    ['F', 'A', 'A', 'A', 'B', 'B', 'B']
  ```

  That is the starvation, reproduced exactly: B waits behind everything A queued.

**`an_interactive_job_starts_before_queued_background_work`** — proven red by
pinning the priority key to `Normal`: `left: ["background","interactive"]`.

**`owner_lookup_never_returns_another_owners_jobs`** — two projects and one shared
owner, asserting the closing owner sees exactly its own job and the survivor sees its
two. This lane also found a bug in *itself*: the first version asserted while a
blocking job still held the worker, so a failed assertion unwound into
`JobManager::drop`, which joins the workers, and the test binary **hung instead of
failing**. It had to be killed. The body now copies the snapshots out and releases the
gate *before* asserting, so a failure reports rather than deadlocks. That is recorded
here because a lane that hangs on failure is worse than no lane: it hides the failure
and stalls the suite.

## What this does and does not buy

**Bought:** the queue-level answer Part B asks for inside one process — priority
ordering, per-owner fairness, and an owner filter that makes a closing project's
cancellation safe.

**Not bought:** playback-critical work still cannot preempt an export already
running; there is no GPU or memory budget in the scheduler; jobs do not survive a
restart; and two app processes are not coordinated. Multi-project *sessions*, tabs
and groups in the UI are separate work and are still PARTIAL in the matrix — this
slice is the scheduler layer underneath them, proven at the layer it lives in.

## Not verified here

macOS only. Debian and Windows have not run these lanes at this revision.
