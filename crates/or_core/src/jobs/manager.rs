use super::{JobId, JobKind, JobState};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    error::Error,
    fmt,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread::{self, JoinHandle},
};
use uuid::Uuid;

/// Explicit bounded configuration for a [`JobManager`].
///
/// Every value must be non-zero; there is no unbounded default and no
/// CPU-count-derived product policy in this foundation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct JobManagerConfig {
    max_workers: usize,
    queue_capacity: usize,
    max_records: usize,
}

impl JobManagerConfig {
    /// Validates and constructs a bounded configuration.
    pub fn new(
        max_workers: usize,
        queue_capacity: usize,
        max_records: usize,
    ) -> Result<Self, JobManagerConfigError> {
        if max_workers == 0 || queue_capacity == 0 || max_records == 0 {
            return Err(JobManagerConfigError);
        }
        Ok(Self {
            max_workers,
            queue_capacity,
            max_records,
        })
    }

    pub const fn max_workers(self) -> usize {
        self.max_workers
    }

    pub const fn queue_capacity(self) -> usize {
        self.queue_capacity
    }

    pub const fn max_records(self) -> usize {
        self.max_records
    }
}

/// A [`JobManagerConfig`] value was zero.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct JobManagerConfigError;

impl fmt::Display for JobManagerConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("job manager configuration values must be non-zero")
    }
}

impl Error for JobManagerConfigError {}

/// Failure returned by a job body with a bounded public diagnostic.
///
/// The CODE is what a surface can act on and the MESSAGE is what a person reads,
/// and they travel together because the moment to decide the first is the moment
/// the failure happens: a body that reported only a message left every caller
/// matching on English to tell "this file is not there" from "the encoder died",
/// and the export job centre printed the encoder's own text for both.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct JobFailure {
    code: Option<String>,
    message: Option<String>,
}

impl JobFailure {
    pub const fn new() -> Self {
        Self {
            code: None,
            message: None,
        }
    }

    pub fn with_message(message: impl Into<String>) -> Self {
        Self {
            code: None,
            message: Some(message.into()),
        }
    }

    /// A failure a surface can name, with the engine's own words kept as detail.
    pub fn with_code(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: Some(code.into()),
            message: Some(message.into()),
        }
    }

    pub fn code(&self) -> Option<&str> {
        self.code.as_deref()
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }
}

/// Cooperative cancellation context handed to a running job body.
#[derive(Clone)]
pub struct JobContext {
    cancelled: Arc<std::sync::atomic::AtomicBool>,
    progress: Arc<Mutex<Option<JobProgress>>>,
    /// Instant and completed count of the last accepted progress report, for
    /// the short-window throughput estimate carried by [`JobProgress::fps`].
    fps_window: Arc<Mutex<Option<(std::time::Instant, u64)>>>,
    detail: Arc<Mutex<Option<String>>>,
    /// Set by a body once its irreversible effect has landed. A cancel that
    /// arrives after that point cannot un-land it, so the record must report
    /// what actually happened rather than a cancellation.
    committed: Arc<std::sync::atomic::AtomicBool>,
}

impl JobContext {
    /// Returns whether cancellation has been requested for this job.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// A fresh context for a job owned by the global export queue.
    pub(crate) fn new_for_export_queue() -> Self {
        Self {
            cancelled: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            progress: Arc::new(Mutex::new(None)),
            fps_window: Arc::new(Mutex::new(None)),
            detail: Arc::new(Mutex::new(None)),
            committed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }

    /// Requests cooperative cancellation of this job.
    pub(crate) fn request_cancel(&self) {
        self.cancelled
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// The latest recorded progress, when one exists.
    pub(crate) fn progress(&self) -> Option<JobProgress> {
        *self
            .progress
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The latest measured throughput (work units per second), if the job has
    /// already reported progress across a measurable interval.
    pub(crate) fn fps(&self) -> Option<f32> {
        self.progress().and_then(|progress| progress.fps)
    }

    /// The latest recorded detail line, when one exists.
    pub(crate) fn detail_line(&self) -> Option<String> {
        self.detail
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Whether the job body already committed its result.
    pub(crate) fn is_committed(&self) -> bool {
        self.committed.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Records one human-readable fact about the running job, such as the
    /// encoder it opened. The first value wins, so the reason is not replaced by
    /// later progress notes, and a snapshot can read it while the job runs.
    /// Records what the job is doing, or — for the LAST writer — what it did.
    ///
    /// FIRST WINS, deliberately, and the constraint is real: the first detail an export posts is
    /// the one a progress bar can still be showing seconds later, and a job that rewrote it on
    /// every frame would turn a stable line into a flicker. That is why an ETA line stays put.
    ///
    /// The cost is that a line written EARLIER keeps the slot forever, so anything that must be
    /// true of the FINISHED job has to be written with [`Self::replace_detail`] rather than read
    /// the first-wins rule as "the last word is the finished state". Measured: an export whose
    /// requested encoder this build did not carry reported the ETA line and never the encoder
    /// it actually opened, which R13 requires the detail to name.
    pub fn report_detail(&self, detail: impl Into<String>) {
        let mut current = self
            .detail
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if current.is_none() {
            *current = Some(detail.into());
        }
    }

    /// Replaces the job's detail, for a fact that is only known once the job is under way.
    ///
    /// The receipt line an export writes — which encoder it actually opened, and why it is not
    /// the one that was asked for — is exactly such a fact: the fallback cannot be known before
    /// the encoder is opened, and R13 requires the finished job's detail to name it.
    pub fn replace_detail(&self, detail: impl Into<String>) {
        let mut current = self
            .detail
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *current = Some(detail.into());
    }

    /// Shares this job's cancellation state with bounded runtime work.
    pub fn shared_cancellation_flag(&self) -> Arc<std::sync::atomic::AtomicBool> {
        Arc::clone(&self.cancelled)
    }

    /// Declares that this job's irreversible effect has already happened.
    ///
    /// Cancellation is cooperative, so a cancel lands wherever the body happens
    /// to be. Once a body has published its result there is nothing left to
    /// cancel: the world already holds the effect. Reporting `Cancelled` at
    /// that point makes a caller discard a result that exists, so the record
    /// reports success instead. Call this at the commit point, after the
    /// effect, never before it.
    pub fn mark_committed(&self) {
        self.committed
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// Reports bounded monotonic work progress when a total is known.
    ///
    /// Also measures throughput: the frames (or other work units) completed per
    /// second over a short sliding window, carried in [`JobProgress::fps`] so a
    /// progress badge can say how fast an export is running. The estimate is
    /// `None` until at least two accepted reports with distinct counts span a
    /// measurable interval, so a freshly queued job never shows `0.0 fps`.
    pub fn report_progress(&self, completed: u64, total: u64) {
        if total == 0 {
            return;
        }
        let accepted = completed.min(total);
        let mut current = self
            .progress
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let monotonic = current
            .is_none_or(|previous| previous.total != total || accepted >= previous.completed);
        if !monotonic {
            return;
        }
        let fps = self.record_fps_sample(accepted);
        let previous_fps = current.and_then(|previous| previous.fps);
        *current = Some(JobProgress {
            completed: accepted,
            total,
            fps: fps.or(previous_fps),
        });
    }

    /// Measures completed work units per second over a short window and keeps
    /// the last sample it saw. Every accepted progress report moves the window,
    /// so a long export averages over the last few hundred milliseconds rather
    /// than over the whole run, and a burst of frames does not make the number
    /// jitter from one tick to the next.
    fn record_fps_sample(&self, completed: u64) -> Option<f32> {
        let now = std::time::Instant::now();
        let mut slot = self
            .fps_window
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some((started, started_completed)) = *slot else {
            *slot = Some((now, completed));
            return None;
        };
        let elapsed = now.saturating_duration_since(started).as_secs_f64();
        if elapsed < 0.15 {
            return None;
        }
        let frames = completed.saturating_sub(started_completed);
        *slot = Some((now, completed));
        if frames == 0 {
            return None;
        }
        let rate = frames as f64 / elapsed;
        if rate.is_finite() && rate > 0.0 {
            Some(rate as f32)
        } else {
            None
        }
    }
}

/// Exact completed and total work units for a bounded background job.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct JobProgress {
    pub completed: u64,
    pub total: u64,
    /// Measured work units per second over a short window, when the job has
    /// reported at least two accepted progress ticks far enough apart. `None`
    /// while preparing or when no throughput can be measured yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fps: Option<f32>,
}

/// Read-only snapshot of one tracked job.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JobSnapshot {
    pub id: JobId,
    pub kind: JobKind,
    pub state: JobState,
    /// Whose work this is, so a caller can tell its own jobs from another tab's.
    pub owner: JobOwnerId,
    /// The urgency the job was submitted with.
    pub priority: JobPriority,
    pub sequence: u64,
    pub progress: Option<JobProgress>,
    /// One job-specific fact, when the job reported one (the export encoder).
    #[serde(default)]
    pub detail: Option<String>,
    /// What a surface can act on, when the body named one.
    ///
    /// Beside the message rather than derived from it: a caller that had to match
    /// on the text to name a refusal is a caller that breaks when the wording
    /// improves.
    #[serde(default)]
    pub failure_code: Option<String>,
    pub failure_message: Option<String>,
}

/// Who a job belongs to.
///
/// The scheduler needs this to answer "whose work has waited longest", which is the
/// difference between a fair queue and a queue where the project that submitted
/// first wins forever. App-wide work (probing a file before any project owns it) uses
/// [`JobOwnerId::shared`]; project work uses the project's runtime instance, because a
/// project can be open twice and the two instances are not the same owner.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct JobOwnerId(Uuid);

impl JobOwnerId {
    /// The owner for work that belongs to the application rather than a project.
    pub const fn shared() -> Self {
        // A fixed value, not a generated one: two runs must agree on what "shared"
        // means, and a job record that names a different shared owner each time
        // cannot be compared with a previous one. The version and variant nibbles are
        // set so it is a well-formed v4 UUID rather than a number that merely parses
        // — `JobOwnerId` is compared and logged, and a malformed-looking id in a log
        // is a distraction.
        Self(Uuid::from_u128(0x6f72_5f73_4861_7265_845f_6f77_6e65_7231))
    }

    /// The owner for one loaded runtime instance of a project.
    pub const fn project(instance: crate::ProjectInstanceId) -> Self {
        Self(instance.uuid())
    }
}

impl fmt::Display for JobOwnerId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, formatter)
    }
}

/// How soon a job's result is needed, which is all the scheduler is allowed to know
/// about intent.
///
/// Ordering is by urgency: `Interactive` first. A priority orders the *queue* — it does
/// not preempt a running job, because the work here is not interruptible at an
/// arbitrary point and pretending otherwise would mean killing an encode mid-file.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobPriority {
    /// Work a person is waiting on: the preview of the tab they are looking at.
    Interactive,
    /// Ordinary background work with no deadline.
    #[default]
    Normal,
    /// Work that should yield to everything else: analysis of a project nobody has
    /// open, a batch re-render an agent started and will poll later.
    Background,
}

/// Non-blocking submission failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JobSubmitError {
    /// The bounded pending queue is full. No worker or thread was created.
    QueueFull,
    /// All tracked record slots hold non-terminal jobs that cannot be evicted.
    RecordCapacityExceeded,
    /// The manager has been shut down and accepts no new work.
    Shutdown,
}

/// Cancelling an unknown job identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JobCancelError {
    NotFound,
}

/// Deterministic outcome of a cancel request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JobCancelOutcome {
    /// A queued job was cancelled before execution; its body will not run.
    CancelledQueued,
    /// A running job was signalled and becomes cancelled when it acknowledges.
    CancellationRequested,
    /// The job already finished; its terminal state is unchanged.
    AlreadyTerminal(JobState),
}

type JobBody = dyn FnOnce(&JobContext) -> Result<(), JobFailure> + Send + 'static;
type JobCompletion = dyn FnOnce(JobState) + Send + 'static;

struct JobRecord {
    kind: JobKind,
    owner: JobOwnerId,
    priority: JobPriority,
    state: JobState,
    sequence: u64,
    cancel: Arc<std::sync::atomic::AtomicBool>,
    progress: Arc<Mutex<Option<JobProgress>>>,
    detail: Arc<Mutex<Option<String>>>,
    committed: Arc<std::sync::atomic::AtomicBool>,
    /// What a surface can act on, when the body named one.
    failure_code: Option<String>,
    failure_message: Option<String>,
}

/// One queued job, as the scheduler needs to see it.
///
/// The queue holds jobs rather than bare ids because choosing the next job requires
/// more than arrival order, and re-deriving owner and priority from the record on
/// every pick would mean a lock-order dependency between two maps for no benefit.
#[derive(Clone, Copy)]
struct PendingJob {
    id: JobId,
    owner: JobOwnerId,
    priority: JobPriority,
    sequence: u64,
}

impl PendingJob {
    /// What "goes first" means.
    ///
    /// Urgency first, then the owner that has been served *fewest times*, then
    /// arrival order. The middle key is the fairness: two projects with a hundred
    /// jobs each take turns instead of the first one running its whole batch. The
    /// last key makes the order deterministic, so a test can assert it and two runs
    /// of the same submission order behave the same way.
    fn order_key(self, served: &HashMap<JobOwnerId, u64>) -> (JobPriority, u64, u64) {
        (
            self.priority,
            served.get(&self.owner).copied().unwrap_or(0),
            self.sequence,
        )
    }
}

#[derive(Default)]
struct SharedState {
    records: HashMap<JobId, JobRecord>,
    pending: VecDeque<PendingJob>,
    tasks: HashMap<JobId, Box<JobBody>>,
    completions: HashMap<JobId, Box<JobCompletion>>,
    shutdown: bool,
    next_sequence: u64,
    /// How many jobs each owner has been *started* on, which is what fairness
    /// balances. Counted at start rather than at completion so a slow job does not
    /// hold back an owner that is ready to run another.
    served_by_owner: HashMap<JobOwnerId, u64>,
}

struct Shared {
    state: Mutex<SharedState>,
    available: Condvar,
    config: JobManagerConfig,
}

/// A bounded background control-plane job manager.
///
/// The manager owns exactly `max_workers` worker threads, a bounded pending
/// queue, and a bounded set of tracked job records. It never mutates canonical
/// project state, never increments `ProjectRevision`, and is not a realtime
/// media scheduler.
pub struct JobManager {
    shared: Arc<Shared>,
    workers: Mutex<Vec<JoinHandle<()>>>,
}

impl JobManager {
    /// Starts a manager with exactly `config.max_workers()` worker threads.
    ///
    /// The configuration is already validated, so the number of spawned threads
    /// is bounded by a caller-chosen value.
    pub fn new(config: JobManagerConfig) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(SharedState::default()),
            available: Condvar::new(),
            config,
        });

        let mut workers = Vec::with_capacity(config.max_workers());
        for index in 0..config.max_workers() {
            let shared = Arc::clone(&shared);
            let handle = thread::Builder::new()
                .name(format!("or-job-worker-{index}"))
                .spawn(move || worker_loop(shared))
                .expect("failed to spawn a bounded job worker thread");
            workers.push(handle);
        }

        Self {
            shared,
            workers: Mutex::new(workers),
        }
    }

    /// Submits one task. Returns immediately with a backpressure error when the
    /// pending queue is full; it never blocks and never spawns a worker.
    pub fn submit<F>(&self, kind: JobKind, body: F) -> Result<JobId, JobSubmitError>
    where
        F: FnOnce(&JobContext) -> Result<(), JobFailure> + Send + 'static,
    {
        self.submit_owned(JobOwnerId::shared(), JobPriority::Normal, kind, body)
    }

    /// Submits one task that names its owner and its urgency.
    ///
    /// Ownership is what makes fairness possible: without it the queue only knows
    /// arrival order, so a project that submitted a hundred jobs first keeps the
    /// workers and a tab a person is looking at waits behind all of them. The owner
    /// is also what a caller filters by when it asks which of these jobs are *its*
    /// jobs — a project that is closing must not cancel another project's export.
    pub fn submit_owned<F>(
        &self,
        owner: JobOwnerId,
        priority: JobPriority,
        kind: JobKind,
        body: F,
    ) -> Result<JobId, JobSubmitError>
    where
        F: FnOnce(&JobContext) -> Result<(), JobFailure> + Send + 'static,
    {
        self.submit_with_completion(owner, priority, kind, body, |_| {})
    }

    pub(crate) fn submit_with_completion<F, C>(
        &self,
        owner: JobOwnerId,
        priority: JobPriority,
        kind: JobKind,
        body: F,
        completion: C,
    ) -> Result<JobId, JobSubmitError>
    where
        F: FnOnce(&JobContext) -> Result<(), JobFailure> + Send + 'static,
        C: FnOnce(JobState) + Send + 'static,
    {
        let id = JobId::generate();
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(None));
        let detail = Arc::new(Mutex::new(None));
        let committed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let config = self.shared.config;

        let mut state = lock(&self.shared);
        if state.shutdown {
            return Err(JobSubmitError::Shutdown);
        }
        if state.pending.len() >= config.queue_capacity() {
            return Err(JobSubmitError::QueueFull);
        }
        if state.records.len() >= config.max_records() {
            let needed = state.records.len() - config.max_records() + 1;
            if count_terminal(&state.records) < needed {
                return Err(JobSubmitError::RecordCapacityExceeded);
            }
            evict_oldest_terminal(&mut state.records, needed);
        }

        let sequence = state.next_sequence;
        state.next_sequence += 1;
        state.records.insert(
            id,
            JobRecord {
                kind,
                owner,
                priority,
                state: JobState::Queued,
                sequence,
                cancel,
                progress,
                detail,
                committed,
                failure_code: None,
                failure_message: None,
            },
        );
        state.tasks.insert(id, Box::new(body));
        state.completions.insert(id, Box::new(completion));
        state.pending.push_back(PendingJob {
            id,
            owner,
            priority,
            sequence,
        });
        drop(state);

        self.shared.available.notify_all();
        Ok(id)
    }

    /// Reads one tracked job snapshot, or `None` when it is not tracked
    /// (unknown or already reclaimed).
    pub fn snapshot(&self, id: JobId) -> Option<JobSnapshot> {
        let state = lock(&self.shared);
        state.records.get(&id).map(|record| JobSnapshot {
            id,
            kind: record.kind,
            state: record.state,
            owner: record.owner,
            priority: record.priority,
            sequence: record.sequence,
            progress: *record
                .progress
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
            detail: record
                .detail
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone(),
            failure_code: record.failure_code.clone(),
            failure_message: record.failure_message.clone(),
        })
    }

    /// Number of currently tracked job records.
    pub fn record_count(&self) -> usize {
        lock(&self.shared).records.len()
    }

    /// Requests cooperative cancellation.
    pub fn cancel(&self, id: JobId) -> Result<JobCancelOutcome, JobCancelError> {
        let mut state = lock(&self.shared);
        let current = state
            .records
            .get(&id)
            .map(|record| record.state)
            .ok_or(JobCancelError::NotFound)?;

        let (outcome, completion) = match current {
            JobState::Queued => {
                state.pending.retain(|queued| queued.id != id);
                state.tasks.remove(&id);
                if let Some(record) = state.records.get_mut(&id) {
                    record.state = JobState::Cancelled;
                    record
                        .cancel
                        .store(true, std::sync::atomic::Ordering::SeqCst);
                }
                (
                    JobCancelOutcome::CancelledQueued,
                    state.completions.remove(&id),
                )
            }
            JobState::Running => {
                if let Some(record) = state.records.get_mut(&id) {
                    record
                        .cancel
                        .store(true, std::sync::atomic::Ordering::SeqCst);
                }
                (JobCancelOutcome::CancellationRequested, None)
            }
            terminal => return Ok(JobCancelOutcome::AlreadyTerminal(terminal)),
        };
        drop(state);
        if let Some(completion) = completion {
            notify_completion(completion, JobState::Cancelled);
        }
        Ok(outcome)
    }

    /// Every tracked job belonging to one owner, oldest first.
    ///
    /// A closing tab asks this question to find its own work. It exists so the answer
    /// is "the jobs I submitted", not "every job whose kind looks similar": several
    /// projects in one window generate thumbnails and exports, and cancelling by kind
    /// would cancel another project's work.
    pub fn jobs_of_owner(&self, owner: JobOwnerId) -> Vec<JobSnapshot> {
        let state = lock(&self.shared);
        let mut jobs: Vec<JobSnapshot> = state
            .records
            .iter()
            .filter(|(_, record)| record.owner == owner)
            .map(|(id, record)| JobSnapshot {
                id: *id,
                kind: record.kind,
                state: record.state,
                owner: record.owner,
                priority: record.priority,
                sequence: record.sequence,
                progress: *record
                    .progress
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()),
                detail: record
                    .detail
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .clone(),
                failure_code: record.failure_code.clone(),
                failure_message: record.failure_message.clone(),
            })
            .collect();
        jobs.sort_by_key(|job| job.sequence);
        jobs
    }

    /// Stops accepting work, skips queued jobs, signals running jobs, and joins
    /// every worker thread. Safe to call more than once.
    pub fn shutdown(&self) {
        let completions = {
            let mut state = lock(&self.shared);
            state.shutdown = true;
            let pending: Vec<PendingJob> = state.pending.drain(..).collect();
            let mut completions = Vec::new();
            for id in pending {
                let id = id.id;
                state.tasks.remove(&id);
                if let Some(record) = state.records.get_mut(&id)
                    && record.state == JobState::Queued
                {
                    record.state = JobState::Cancelled;
                    record
                        .cancel
                        .store(true, std::sync::atomic::Ordering::SeqCst);
                    if let Some(completion) = state.completions.remove(&id) {
                        completions.push(completion);
                    }
                }
            }
            for record in state.records.values() {
                if record.state == JobState::Running {
                    record
                        .cancel
                        .store(true, std::sync::atomic::Ordering::SeqCst);
                }
            }
            self.shared.available.notify_all();
            completions
        };
        for completion in completions {
            notify_completion(completion, JobState::Cancelled);
        }
        self.join_workers();
    }

    fn join_workers(&self) {
        let handles = std::mem::take(&mut *lock_workers(&self.workers));
        for handle in handles {
            let _ = handle.join();
        }
    }
}

impl Drop for JobManager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn worker_loop(shared: Arc<Shared>) {
    loop {
        let work = {
            let mut state = lock(&shared);
            while !state.shutdown && state.pending.is_empty() {
                state = shared
                    .available
                    .wait(state)
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
            }
            if state.shutdown {
                return;
            }
            let Some(pending) = take_next_pending(&mut state) else {
                continue;
            };
            let id = pending.id;
            let (cancel, progress, detail, committed) = {
                let Some(record) = state.records.get_mut(&id) else {
                    continue;
                };
                if record.state != JobState::Queued {
                    continue;
                }
                record.state = JobState::Running;
                (
                    Arc::clone(&record.cancel),
                    Arc::clone(&record.progress),
                    Arc::clone(&record.detail),
                    Arc::clone(&record.committed),
                )
            };
            let body = state.tasks.remove(&id);
            body.map(|body| (id, cancel, progress, detail, committed, body))
        };

        let Some((id, cancel, progress, detail, committed, body)) = work else {
            continue;
        };
        let context = JobContext {
            cancelled: Arc::clone(&cancel),
            progress,
            fps_window: Arc::new(Mutex::new(None)),
            detail,
            committed: Arc::clone(&committed),
        };
        let outcome = catch_unwind(AssertUnwindSafe(|| body(&context)));
        let was_cancelled = cancel.load(std::sync::atomic::Ordering::SeqCst);
        // A body that published before the cancel arrived succeeded: the effect
        // exists, so a `Cancelled` record would tell the caller to throw away a
        // result that is already on disk. The commit flag is what separates
        // "cancelled before the effect" from "cancelled after it".
        let was_committed = committed.load(std::sync::atomic::Ordering::SeqCst);
        let (final_state, failure_code, failure_message) = match (outcome, was_cancelled) {
            (Ok(Ok(())), _) if was_committed => (JobState::Succeeded, None, None),
            (_, true) => (JobState::Cancelled, None, None),
            (Ok(Ok(())), false) => (JobState::Succeeded, None, None),
            (Ok(Err(failure)), false) => (JobState::Failed, failure.code, failure.message),
            (Err(_), false) => (
                JobState::Failed,
                Some("JOB_WORKER_PANICKED".to_owned()),
                Some("job worker panicked".to_owned()),
            ),
        };
        let completion = {
            let mut state = lock(&shared);
            if let Some(record) = state.records.get_mut(&id) {
                record.state = final_state;
                record.failure_code = failure_code;
                record.failure_message = failure_message;
            }
            state.completions.remove(&id)
        };
        if let Some(completion) = completion {
            notify_completion(completion, final_state);
        }
    }
}

/// Removes and returns the job the scheduler should start next.
///
/// A linear scan of the pending queue, deliberately: the queue is bounded by
/// `queue_capacity` (tens, not thousands), and the scan keeps the ordering rule in
/// one readable place instead of spread across a binary heap whose keys would have to
/// be updated when the served counts change. The scan also skips entries whose record
/// is no longer queued, which a cancelled job can leave behind.
fn take_next_pending(state: &mut SharedState) -> Option<PendingJob> {
    let served = &state.served_by_owner;
    let index = state
        .pending
        .iter()
        .enumerate()
        .filter(|(_, job)| {
            state
                .records
                .get(&job.id)
                .is_some_and(|record| record.state == JobState::Queued)
        })
        .min_by_key(|(_, job)| job.order_key(served))
        .map(|(index, _)| index)?;
    let picked = state.pending.remove(index)?;
    *state.served_by_owner.entry(picked.owner).or_insert(0) += 1;
    Some(picked)
}

fn notify_completion(completion: Box<JobCompletion>, state: JobState) {
    let _ = catch_unwind(AssertUnwindSafe(|| completion(state)));
}

fn lock(shared: &Shared) -> MutexGuard<'_, SharedState> {
    shared
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn lock_workers(workers: &Mutex<Vec<JoinHandle<()>>>) -> MutexGuard<'_, Vec<JoinHandle<()>>> {
    workers
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn is_terminal(state: JobState) -> bool {
    matches!(
        state,
        JobState::Succeeded | JobState::Failed | JobState::Cancelled
    )
}

fn count_terminal(records: &HashMap<JobId, JobRecord>) -> usize {
    records
        .values()
        .filter(|record| is_terminal(record.state))
        .count()
}

fn evict_oldest_terminal(records: &mut HashMap<JobId, JobRecord>, needed: usize) {
    for _ in 0..needed {
        let oldest = records
            .iter()
            .filter(|(_, record)| is_terminal(record.state))
            .min_by_key(|(_, record)| record.sequence)
            .map(|(id, _)| *id);
        match oldest {
            Some(id) => {
                records.remove(&id);
            }
            None => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, AtomicUsize, Ordering},
        },
        time::{Duration, Instant},
    };

    struct Gate {
        released: Mutex<bool>,
        condvar: Condvar,
    }

    impl Gate {
        fn new() -> Self {
            Self {
                released: Mutex::new(false),
                condvar: Condvar::new(),
            }
        }

        fn wait(&self) {
            let mut guard = self.released.lock().unwrap();
            while !*guard {
                guard = self.condvar.wait(guard).unwrap();
            }
        }

        fn release(&self) {
            *self.released.lock().unwrap() = true;
            self.condvar.notify_all();
        }
    }

    fn wait_until(mut predicate: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !predicate() {
            assert!(
                Instant::now() < deadline,
                "condition was not met before the deadlock guard timeout"
            );
            std::thread::yield_now();
        }
    }

    fn state_of(manager: &JobManager, id: JobId) -> JobState {
        manager.snapshot(id).unwrap().state
    }

    fn submit_success(manager: &JobManager) -> JobId {
        manager.submit(JobKind::MediaProbe, |_| Ok(())).unwrap()
    }

    #[test]
    fn progress_reports_a_measured_rate_only_after_two_ticks() {
        let context = JobContext::new_for_export_queue();
        context.report_progress(1, 100);
        // One tick cannot measure a rate yet; the surface must not show 0.0 fps.
        assert_eq!(context.fps(), None);
        std::thread::sleep(Duration::from_millis(180));
        context.report_progress(11, 100);
        let rate = context
            .fps()
            .expect("two ticks across a window measure a rate");
        assert!(
            rate > 10.0 && rate < 200.0,
            "10 frames over ~0.18 s is roughly 55 fps, got {rate}"
        );
        // A second window moves the estimate rather than averaging the whole
        // run: 5 frames in another ~0.18 s is still a positive rate and the
        // carried value never drops back to None once measured.
        std::thread::sleep(Duration::from_millis(180));
        context.report_progress(16, 100);
        let rate = context
            .fps()
            .expect("the rate stays present after a new window");
        assert!(rate > 0.0 && rate.is_finite(), "got {rate}");
        // Non-monotonic reports are refused and do not clobber the estimate.
        context.report_progress(2, 100);
        assert_eq!(
            context.progress().map(|progress| progress.completed),
            Some(16)
        );
        assert!(context.fps().is_some());
    }

    #[test]
    fn a_failure_keeps_the_code_its_body_chose() {
        let manager = JobManager::new(JobManagerConfig::new(1, 4, 8).expect("configuration"));
        let id = manager
            .submit(JobKind::Export, |_| {
                Err(JobFailure::with_code(
                    "EXPORT_MEDIA_DECODE_FAILED",
                    "the encoder refused the frame",
                ))
            })
            .expect("job submits");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            let snapshot = manager.snapshot(id).expect("a record");
            if snapshot.state == JobState::Failed {
                assert_eq!(
                    snapshot.failure_code.as_deref(),
                    Some("EXPORT_MEDIA_DECODE_FAILED"),
                    "the code the body chose must survive the record"
                );
                assert_eq!(
                    snapshot.failure_message.as_deref(),
                    Some("the encoder refused the frame"),
                    "and the words stay beside it, not in place of it"
                );
                break;
            }
            assert!(std::time::Instant::now() < deadline, "the job did not fail");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        manager.shutdown();
    }

    #[test]
    fn a_failure_with_only_a_message_carries_no_code() {
        let manager = JobManager::new(JobManagerConfig::new(1, 4, 8).expect("configuration"));
        let id = manager
            .submit(JobKind::Export, |_| {
                Err(JobFailure::with_message("something went wrong"))
            })
            .expect("job submits");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            let snapshot = manager.snapshot(id).expect("a record");
            if snapshot.state == JobState::Failed {
                assert!(
                    snapshot.failure_code.is_none(),
                    "a message-only failure must not invent a code"
                );
                break;
            }
            assert!(std::time::Instant::now() < deadline, "the job did not fail");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        manager.shutdown();
    }

    #[test]
    fn worker_pool_never_runs_more_than_the_configured_workers() {
        let manager = JobManager::new(JobManagerConfig::new(2, 8, 16).unwrap());
        let gate = Arc::new(Gate::new());
        let running = Arc::new(AtomicUsize::new(0));
        let completed = Arc::new(AtomicUsize::new(0));

        let mut ids = Vec::new();
        for _ in 0..4 {
            let gate = Arc::clone(&gate);
            let running = Arc::clone(&running);
            let completed = Arc::clone(&completed);
            ids.push(
                manager
                    .submit(JobKind::MediaProbe, move |_| {
                        running.fetch_add(1, Ordering::SeqCst);
                        gate.wait();
                        running.fetch_sub(1, Ordering::SeqCst);
                        completed.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    })
                    .unwrap(),
            );
        }

        wait_until(|| running.load(Ordering::SeqCst) == 2);
        let running_count = ids
            .iter()
            .filter(|id| state_of(&manager, **id) == JobState::Running)
            .count();
        let queued_count = ids
            .iter()
            .filter(|id| state_of(&manager, **id) == JobState::Queued)
            .count();
        assert_eq!(running_count, 2);
        assert_eq!(queued_count, 2);

        gate.release();
        wait_until(|| completed.load(Ordering::SeqCst) == 4);
        manager.shutdown();
    }

    #[test]
    fn submission_returns_queue_full_instead_of_blocking() {
        let manager = JobManager::new(JobManagerConfig::new(1, 1, 10).unwrap());
        let gate = Arc::new(Gate::new());
        let first = {
            let gate = Arc::clone(&gate);
            manager
                .submit(JobKind::MediaProbe, move |_| {
                    gate.wait();
                    Ok(())
                })
                .unwrap()
        };
        wait_until(|| state_of(&manager, first) == JobState::Running);

        let second = submit_success(&manager);
        assert_eq!(state_of(&manager, second), JobState::Queued);
        assert_eq!(
            manager.submit(JobKind::MediaProbe, |_| Ok(())),
            Err(JobSubmitError::QueueFull)
        );

        gate.release();
        manager.shutdown();
    }

    #[test]
    fn queued_job_cancelled_before_execution_never_runs() {
        let manager = JobManager::new(JobManagerConfig::new(1, 4, 10).unwrap());
        let gate = Arc::new(Gate::new());
        let first = {
            let gate = Arc::clone(&gate);
            manager
                .submit(JobKind::MediaProbe, move |_| {
                    gate.wait();
                    Ok(())
                })
                .unwrap()
        };
        wait_until(|| state_of(&manager, first) == JobState::Running);

        let ran = Arc::new(AtomicBool::new(false));
        let second = {
            let ran = Arc::clone(&ran);
            manager
                .submit(JobKind::MediaProbe, move |_| {
                    ran.store(true, Ordering::SeqCst);
                    Ok(())
                })
                .unwrap()
        };
        assert_eq!(
            manager.cancel(second),
            Ok(JobCancelOutcome::CancelledQueued)
        );
        assert_eq!(state_of(&manager, second), JobState::Cancelled);

        gate.release();
        wait_until(|| state_of(&manager, first) == JobState::Succeeded);
        assert!(!ran.load(Ordering::SeqCst));
        manager.shutdown();
    }

    #[test]
    fn running_job_observes_cooperative_cancellation() {
        let manager = JobManager::new(JobManagerConfig::new(1, 4, 10).unwrap());
        let observed = Arc::new(AtomicBool::new(false));
        let id = {
            let observed = Arc::clone(&observed);
            manager
                .submit(JobKind::MediaProbe, move |context| {
                    while !context.is_cancelled() {
                        std::thread::yield_now();
                    }
                    observed.store(true, Ordering::SeqCst);
                    Ok(())
                })
                .unwrap()
        };
        wait_until(|| state_of(&manager, id) == JobState::Running);

        assert_eq!(
            manager.cancel(id),
            Ok(JobCancelOutcome::CancellationRequested)
        );
        wait_until(|| state_of(&manager, id) == JobState::Cancelled);
        assert!(observed.load(Ordering::SeqCst));
        manager.shutdown();
    }

    #[test]
    fn a_detail_that_is_only_known_later_can_replace_the_first_line() {
        // report_detail is FIRST-WINS so a progress line does not flicker. The cost is that a
        // line written earlier keeps the slot forever: measured on a real export, a requested
        // encoder this build did not carry reported the ETA line and never the encoder it
        // opened, which R13 requires the finished job's detail to name.
        let manager = JobManager::new(JobManagerConfig::new(1, 1, 10).unwrap());
        let id = manager
            .submit(JobKind::Export, |context| {
                context.report_detail("Encoding 60 frames into out.mp4.");
                // The fallback cannot be known before the encoder is opened, so it arrives after
                // the line above has claimed the slot.
                context.replace_detail("Encoding with libx264 (software) — no hardware encoder.");
                Ok(())
            })
            .expect("a job is accepted");
        wait_until(|| state_of(&manager, id) == JobState::Succeeded);
        let snapshot = manager.snapshot(id).expect("the export is in the list");
        assert_eq!(
            snapshot.detail.as_deref(),
            Some("Encoding with libx264 (software) — no hardware encoder."),
            "the last word must be the one that names the encoder"
        );
        manager.shutdown();
    }

    #[test]
    fn a_job_that_committed_before_the_cancel_succeeded() {
        // Cancellation is cooperative, so a cancel lands wherever the body happens
        // to be. Once the body has published its result there is nothing left to
        // cancel — the world already holds the effect — and reporting `Cancelled`
        // tells the caller to throw away a result that exists. The commit flag is
        // what separates "cancelled before the effect" from "cancelled after it".
        let manager = JobManager::new(JobManagerConfig::new(1, 4, 10).unwrap());
        let committed = Arc::new(AtomicBool::new(false));
        let id = {
            let committed = Arc::clone(&committed);
            manager
                .submit(JobKind::Export, move |context| {
                    context.mark_committed();
                    committed.store(true, Ordering::SeqCst);
                    // Spin until the cancel arrives, so the body returns having
                    // committed and after a cancel was requested — exactly the
                    // interleaving a real export reaches during its flush.
                    while !context.is_cancelled() {
                        std::thread::yield_now();
                    }
                    Ok(())
                })
                .unwrap()
        };
        wait_until(|| committed.load(Ordering::SeqCst));
        assert_eq!(
            manager.cancel(id),
            Ok(JobCancelOutcome::CancellationRequested)
        );
        wait_until(|| {
            matches!(
                state_of(&manager, id),
                JobState::Succeeded | JobState::Cancelled
            )
        });
        assert_eq!(
            state_of(&manager, id),
            JobState::Succeeded,
            "a job whose result was already published must not report a cancellation"
        );
        manager.shutdown();
    }

    #[test]
    fn a_job_cancelled_before_it_committed_is_still_cancelled() {
        // The other half of the pair: without the flag being set the old verdict
        // must stand, or the fix would report every cancelled job as a success.
        let manager = JobManager::new(JobManagerConfig::new(1, 4, 10).unwrap());
        let id = manager
            .submit(JobKind::Export, |context| {
                while !context.is_cancelled() {
                    std::thread::yield_now();
                }
                Ok(())
            })
            .unwrap();
        wait_until(|| state_of(&manager, id) == JobState::Running);
        assert_eq!(
            manager.cancel(id),
            Ok(JobCancelOutcome::CancellationRequested)
        );
        wait_until(|| state_of(&manager, id) == JobState::Cancelled);
        manager.shutdown();
    }

    #[test]
    fn successful_job_reaches_succeeded() {
        let manager = JobManager::new(JobManagerConfig::new(1, 4, 10).unwrap());
        let id = submit_success(&manager);
        wait_until(|| state_of(&manager, id) == JobState::Succeeded);
        manager.shutdown();
    }

    #[test]
    fn progress_is_bounded_monotonic_and_visible_in_snapshots() {
        let manager = JobManager::new(JobManagerConfig::new(1, 4, 10).unwrap());
        let gate = Arc::new(Gate::new());
        let id = {
            let gate = Arc::clone(&gate);
            manager
                .submit(JobKind::Export, move |context| {
                    context.report_progress(3, 10);
                    context.report_progress(2, 10);
                    context.report_progress(20, 10);
                    context.report_progress(0, 0);
                    gate.wait();
                    Ok(())
                })
                .unwrap()
        };
        let expected_progress = Some(JobProgress {
            completed: 10,
            total: 10,
            fps: None,
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        let progress = loop {
            let progress = manager.snapshot(id).and_then(|snapshot| snapshot.progress);
            if progress == expected_progress || Instant::now() >= deadline {
                break progress;
            }
            std::thread::yield_now();
        };
        gate.release();
        assert_eq!(progress, expected_progress);
        wait_until(|| state_of(&manager, id) == JobState::Succeeded);
        manager.shutdown();
    }

    #[test]
    fn failing_job_is_failed_and_worker_continues() {
        let manager = JobManager::new(JobManagerConfig::new(1, 4, 10).unwrap());
        let failing = manager
            .submit(JobKind::MediaProbe, |_| Err(JobFailure::new()))
            .unwrap();
        wait_until(|| state_of(&manager, failing) == JobState::Failed);

        let succeeding = submit_success(&manager);
        wait_until(|| state_of(&manager, succeeding) == JobState::Succeeded);
        manager.shutdown();
    }

    #[test]
    fn panicking_job_is_contained_and_worker_survives() {
        let manager = JobManager::new(JobManagerConfig::new(1, 4, 10).unwrap());
        let panicking = manager
            .submit(JobKind::MediaProbe, |_| panic!("contained job panic"))
            .unwrap();
        wait_until(|| state_of(&manager, panicking) == JobState::Failed);

        let succeeding = submit_success(&manager);
        wait_until(|| state_of(&manager, succeeding) == JobState::Succeeded);
        manager.shutdown();
    }

    #[test]
    fn terminal_records_are_reclaimed_within_the_record_bound() {
        let manager = JobManager::new(JobManagerConfig::new(1, 8, 2).unwrap());
        let first = submit_success(&manager);
        wait_until(|| state_of(&manager, first) == JobState::Succeeded);
        let second = submit_success(&manager);
        wait_until(|| state_of(&manager, second) == JobState::Succeeded);
        assert_eq!(manager.record_count(), 2);

        let third = submit_success(&manager);
        wait_until(|| state_of(&manager, third) == JobState::Succeeded);
        assert_eq!(manager.record_count(), 2);
        assert!(manager.snapshot(first).is_none());
        assert!(manager.snapshot(third).is_some());
        manager.shutdown();
    }

    #[test]
    fn submissions_fail_when_all_records_are_non_terminal() {
        let manager = JobManager::new(JobManagerConfig::new(1, 4, 2).unwrap());
        let gate = Arc::new(Gate::new());
        let running = {
            let gate = Arc::clone(&gate);
            manager
                .submit(JobKind::MediaProbe, move |_| {
                    gate.wait();
                    Ok(())
                })
                .unwrap()
        };
        wait_until(|| state_of(&manager, running) == JobState::Running);

        let queued = submit_success(&manager);
        assert_eq!(state_of(&manager, queued), JobState::Queued);
        assert_eq!(manager.record_count(), 2);
        assert_eq!(
            manager.submit(JobKind::MediaProbe, |_| Ok(())),
            Err(JobSubmitError::RecordCapacityExceeded)
        );

        gate.release();
        manager.shutdown();
    }

    #[test]
    fn snapshots_carry_monotonic_manager_sequence() {
        let manager = JobManager::new(JobManagerConfig::new(2, 8, 16).unwrap());
        let first = submit_success(&manager);
        let second = submit_success(&manager);
        let third = submit_success(&manager);

        let first = manager.snapshot(first).unwrap().sequence;
        let second = manager.snapshot(second).unwrap().sequence;
        let third = manager.snapshot(third).unwrap().sequence;
        assert!(first < second && second < third);
        manager.shutdown();
    }

    #[test]
    fn shutdown_cancels_jobs_and_joins_workers() {
        let manager = JobManager::new(JobManagerConfig::new(2, 4, 8).unwrap());
        let first = manager
            .submit(JobKind::MediaProbe, |context| {
                while !context.is_cancelled() {
                    std::thread::yield_now();
                }
                Ok(())
            })
            .unwrap();
        let second = manager
            .submit(JobKind::MediaProbe, |context| {
                while !context.is_cancelled() {
                    std::thread::yield_now();
                }
                Ok(())
            })
            .unwrap();
        wait_until(|| {
            state_of(&manager, first) == JobState::Running
                && state_of(&manager, second) == JobState::Running
        });

        manager.shutdown();
        assert_eq!(state_of(&manager, first), JobState::Cancelled);
        assert_eq!(state_of(&manager, second), JobState::Cancelled);
        assert_eq!(
            manager.submit(JobKind::MediaProbe, |_| Ok(())),
            Err(JobSubmitError::Shutdown)
        );
    }
    /// Two owners with a queue each take turns, so one project cannot own the workers.
    ///
    /// This is the behaviour the flat FIFO did not have: with four jobs from A queued
    /// before any from B, arrival order runs A's four first and B waits for all of
    /// them. The scheduler balances by how many times each owner has been *started*,
    /// so the order alternates.
    #[test]
    fn two_owners_take_turns_instead_of_queueing_behind_each_other() {
        let manager = JobManager::new(JobManagerConfig::new(1, 16, 32).unwrap());
        let order = Arc::new(Mutex::new(Vec::new()));
        let gate = Arc::new(Gate::new());
        let finite = JobOwnerId::project(crate::ProjectInstanceId::generate());
        let other = JobOwnerId::project(crate::ProjectInstanceId::generate());

        // The first job blocks, so every later job is genuinely queued before the
        // scheduler has to choose. Without this the choice would be a race.
        let first = {
            let gate = Arc::clone(&gate);
            let order = Arc::clone(&order);
            manager
                .submit_owned(finite, JobPriority::Normal, JobKind::Export, move |_| {
                    order.lock().unwrap().push('F');
                    gate.wait();
                    Ok(())
                })
                .unwrap()
        };
        wait_until(|| state_of(&manager, first) == JobState::Running);

        // A's jobs are submitted FIRST, all of them, then B's. That ordering is the
        // whole point of the lane: interleaving the submissions would let plain
        // arrival order look fair, and the lane would pass with no fairness rule at
        // all — it was written that way first and the probe run proved it vacuous.
        let mut ids = Vec::new();
        for _ in 0..3 {
            let for_a = Arc::clone(&order);
            ids.push(
                manager
                    .submit_owned(finite, JobPriority::Normal, JobKind::Export, move |_| {
                        for_a.lock().unwrap().push('A');
                        Ok(())
                    })
                    .unwrap(),
            );
        }
        for _ in 0..3 {
            let for_b = Arc::clone(&order);
            ids.push(
                manager
                    .submit_owned(other, JobPriority::Normal, JobKind::Export, move |_| {
                        for_b.lock().unwrap().push('B');
                        Ok(())
                    })
                    .unwrap(),
            );
        }

        gate.release();
        wait_until(|| ids.iter().all(|id| is_terminal(state_of(&manager, *id))));

        let order = order.lock().unwrap().clone();
        assert_eq!(order[0], 'F');
        // After the blocking job, the two owners must interleave rather than run
        // A,A,A then B,B,B. The exact interleaving is deterministic given the
        // sequence numbers, but asserting "no two adjacent same-owner jobs until
        // one owner is exhausted" is the property that matters and does not pin an
        // implementation detail.
        let tail = &order[1..];
        let mut switches = 0;
        for pair in tail.windows(2) {
            if pair[0] != pair[1] {
                switches += 1;
            }
        }
        assert!(
            switches >= 4,
            "six queued jobs from two owners switched owner only {switches} times: {order:?}"
        );
        manager.shutdown();
    }

    /// An interactive job jumps ahead of background work already queued.
    #[test]
    fn an_interactive_job_starts_before_queued_background_work() {
        let manager = JobManager::new(JobManagerConfig::new(1, 16, 32).unwrap());
        let order = Arc::new(Mutex::new(Vec::new()));
        let gate = Arc::new(Gate::new());
        let owner = JobOwnerId::project(crate::ProjectInstanceId::generate());

        let blocker = {
            let gate = Arc::clone(&gate);
            manager
                .submit_owned(owner, JobPriority::Normal, JobKind::Export, move |_| {
                    gate.wait();
                    Ok(())
                })
                .unwrap()
        };
        wait_until(|| state_of(&manager, blocker) == JobState::Running);

        let background = {
            let order = Arc::clone(&order);
            manager
                .submit_owned(
                    owner,
                    JobPriority::Background,
                    JobKind::Transcription,
                    move |_| {
                        order.lock().unwrap().push("background");
                        Ok(())
                    },
                )
                .unwrap()
        };
        let interactive = {
            let order = Arc::clone(&order);
            manager
                .submit_owned(
                    owner,
                    JobPriority::Interactive,
                    JobKind::ThumbnailGenerate,
                    move |_| {
                        order.lock().unwrap().push("interactive");
                        Ok(())
                    },
                )
                .unwrap()
        };

        gate.release();
        wait_until(|| is_terminal(state_of(&manager, interactive)));
        wait_until(|| is_terminal(state_of(&manager, background)));

        assert_eq!(
            order.lock().unwrap().clone(),
            vec!["interactive", "background"],
            "the interactive job did not start first"
        );
        manager.shutdown();
    }

    /// A snapshot says whose job it is, which is what a closing tab filters by.
    #[test]
    fn snapshots_name_the_owner_and_the_priority() {
        let manager = JobManager::new(JobManagerConfig::new(1, 4, 8).unwrap());
        let owner = JobOwnerId::project(crate::ProjectInstanceId::generate());
        let id = manager
            .submit_owned(owner, JobPriority::Background, JobKind::MediaProbe, |_| {
                Ok(())
            })
            .unwrap();
        let snapshot = manager.snapshot(id).unwrap();
        assert_eq!(snapshot.owner, owner);
        assert_eq!(snapshot.priority, JobPriority::Background);
        assert_ne!(owner, JobOwnerId::shared());
        manager.shutdown();
    }

    /// A closing project finds exactly its own jobs, never another project's.
    ///
    /// This is the isolation the mission asks for: two projects in one window both
    /// generate thumbnails, and cancelling "the thumbnails" would stop the other
    /// project's work. The owner filter is what makes the question answerable.
    #[test]
    fn owner_lookup_never_returns_another_owners_jobs() {
        let manager = JobManager::new(JobManagerConfig::new(1, 8, 16).unwrap());
        let gate = Arc::new(Gate::new());
        let survivor = JobOwnerId::project(crate::ProjectInstanceId::generate());
        let closing = JobOwnerId::project(crate::ProjectInstanceId::generate());

        let blocker = {
            let gate = Arc::clone(&gate);
            manager
                .submit_owned(survivor, JobPriority::Normal, JobKind::Export, move |_| {
                    gate.wait();
                    Ok(())
                })
                .unwrap()
        };
        wait_until(|| state_of(&manager, blocker) == JobState::Running);

        let mine = manager
            .submit_owned(
                closing,
                JobPriority::Normal,
                JobKind::ThumbnailGenerate,
                |_| Ok(()),
            )
            .unwrap();
        let theirs = manager
            .submit_owned(
                survivor,
                JobPriority::Normal,
                JobKind::ThumbnailGenerate,
                |_| Ok(()),
            )
            .unwrap();
        manager
            .submit_owned(
                JobOwnerId::shared(),
                JobPriority::Normal,
                JobKind::MediaProbe,
                |_| Ok(()),
            )
            .unwrap();

        // Copied out and released BEFORE asserting: a failed assertion unwinds, and
        // `JobManager::drop` joins its workers, so asserting while the blocking job is
        // still held deadlocks the whole test binary instead of reporting a failure.
        // The first version of this lane did exactly that and had to be killed.
        let jobs = manager.jobs_of_owner(closing);
        let survivor_jobs = manager.jobs_of_owner(survivor);
        gate.release();
        wait_until(|| is_terminal(state_of(&manager, mine)));

        assert_eq!(
            jobs.len(),
            1,
            "the closing owner has exactly one job: {jobs:?}"
        );
        assert_eq!(jobs[0].id, mine);
        assert_ne!(jobs[0].id, theirs);
        // The same kind under a different owner is not the same work.
        assert_eq!(survivor_jobs.len(), 2, "{survivor_jobs:?}");
        manager.shutdown();
    }
}
