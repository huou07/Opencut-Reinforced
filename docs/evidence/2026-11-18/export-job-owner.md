# Fair scheduling with one bucket, and a cancel that checked the wrong thing

Revision: after `07a15618`, macOS (Apple M5), 2026-11-18.

## The scheduler that could not schedule

`crates/or_core/src/jobs/manager.rs` gained owners, priority and per-owner fairness
(`docs/evidence/2026-11-17/job-scheduler-fairness.md`): a queue that picks the next job by
`(priority, times-this-owner-was-served, arrival)`, and `jobs_of_owner` to answer "which of
these are mine". The lane proving it works submits six jobs from two owners and requires at
least four owner switches.

**The bridge never used any of it.** `crates/or_app_bridge/src/preview.rs` submitted every
export with `JobManager::submit`, which is `submit_owned(JobOwnerId::shared(), Normal, …)`.
With two projects open, both exports went into the same fairness bucket: the ordering key
had nothing to order, priority could not raise the export someone was waiting for, and the
question a closing project needs to ask — "which queued jobs are mine?" — had one answer
for the whole application. The scheduler was correct and unreachable.

Second defect, found while reading the same three call sites: `Status` and `Cancel` checked
`export_request_matches_session`, which compares the **request's** project and instance
against the open session. That proves the request is about this session; it says nothing
about the **job**. A job id from another project that happened to reach the wrong window
would have been inspected, and worse, cancelled. The check was asking the question the
request already answers.

## The change

- `export_job_owner(instance) -> JobOwnerId` is now the one place the owner is decided:
  `JobOwnerId::project(project_instance_id)`, i.e. the runtime INSTANCE, not the project id
  — a project open twice is two owners, which is what a person sees as two windows.
- Exports submit through `submit_owned(owner, JobPriority::Interactive, JobKind::Export, …)`.
  Interactive because a person is waiting for a render they started; background work that
  is also queued does not belong in front of it.
- `job_belongs_to(owner, instance)` compares the job's RECORDED owner with the instance the
  request names, and `Status`/`Cancel` refuse with `EXPORT_JOB_NOT_FOUND` when it does not
  match. Cancel checks before asking the manager, because cancelling is destructive: a
  `Cancel` that no-ops on a finished job is harmless, one that stops another project's
  render is not.

A refusal, not a new error code: from the caller's point of view the job it named is not
available through this session, which is exactly what `EXPORT_JOB_NOT_FOUND` says. Naming
"it exists but is not yours" would also be a small information leak across projects.

## Lanes (3, `mod export_job_owner_tests` in `crates/or_app_bridge/src/preview.rs`)

- `an_export_is_owned_by_the_instance_that_asked` — submits through the real manager with
  `JobPriority::Interactive` and asserts the recorded `owner` and `priority`.
- `the_export_call_site_submits_under_the_instance` — calls the same function the call site
  calls. This exists because the call site itself cannot be reached without a full runtime,
  so the function was extracted; **proven red** by making it return `shared()`:
  `an export submitted as `shared` cannot be told apart from another project's` with the
  two owner ids printed.
- `another_projects_instance_does_not_own_an_export` — a different instance does not own the
  job, and `shared()` owns nobody's project in particular.

## What is still not true

- **No lane drives two real exports at once.** The ownership is asserted at the manager and
  at the decision function; the end-to-end "two projects render, neither starves" case needs
  two runtimes and a real render, which this round did not run.
- **The queue is still one worker deep for exports** (`JobManagerConfig::new(1, 1, 32)`).
  Ownership fixes the ORDER; it does not add parallelism. Two exports still run one after
  the other — deliberately, because they contend for the same GPU and encoder, and
  measuring that contention is a separate round.
- `media_artifacts` still submits as `shared()`, and that one is correct: a thumbnail or a
  waveform belongs to a cache key several projects may be waiting on, so splitting them per
  project would generate the same artifact twice.
