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
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct JobFailure {
    message: Option<String>,
}

impl JobFailure {
    pub const fn new() -> Self {
        Self { message: None }
    }

    pub fn with_message(message: impl Into<String>) -> Self {
        Self {
            message: Some(message.into()),
        }
    }
}

/// Cooperative cancellation context handed to a running job body.
#[derive(Clone)]
pub struct JobContext {
    cancelled: Arc<std::sync::atomic::AtomicBool>,
    progress: Arc<Mutex<Option<JobProgress>>>,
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

    /// Records one human-readable fact about the running job, such as the
    /// encoder it opened. The first value wins, so the reason is not replaced by
    /// later progress notes, and a snapshot can read it while the job runs.
    pub fn report_detail(&self, detail: impl Into<String>) {
        let mut current = self
            .detail
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if current.is_none() {
            *current = Some(detail.into());
        }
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

    /// Whether [`Self::mark_committed`] has been called for this job.
    pub fn is_committed(&self) -> bool {
        self.committed.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Reports bounded monotonic work progress when a total is known.
    pub fn report_progress(&self, completed: u64, total: u64) {
        if total == 0 {
            return;
        }
        let progress = JobProgress {
            completed: completed.min(total),
            total,
        };
        let mut current = self
            .progress
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if current.is_none_or(|previous| {
            previous.total != progress.total || progress.completed >= previous.completed
        }) {
            *current = Some(progress);
        }
    }
}

/// Exact completed and total work units for a bounded background job.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct JobProgress {
    pub completed: u64,
    pub total: u64,
}

/// Read-only snapshot of one tracked job.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct JobSnapshot {
    pub id: JobId,
    pub kind: JobKind,
    pub state: JobState,
    pub sequence: u64,
    pub progress: Option<JobProgress>,
    /// One job-specific fact, when the job reported one (the export encoder).
    #[serde(default)]
    pub detail: Option<String>,
    pub failure_message: Option<String>,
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
    state: JobState,
    sequence: u64,
    cancel: Arc<std::sync::atomic::AtomicBool>,
    progress: Arc<Mutex<Option<JobProgress>>>,
    detail: Arc<Mutex<Option<String>>>,
    committed: Arc<std::sync::atomic::AtomicBool>,
    failure_message: Option<String>,
}

#[derive(Default)]
struct SharedState {
    records: HashMap<JobId, JobRecord>,
    pending: VecDeque<JobId>,
    tasks: HashMap<JobId, Box<JobBody>>,
    completions: HashMap<JobId, Box<JobCompletion>>,
    shutdown: bool,
    next_sequence: u64,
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
        self.submit_with_completion(kind, body, |_| {})
    }

    pub(crate) fn submit_with_completion<F, C>(
        &self,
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
                state: JobState::Queued,
                sequence,
                cancel,
                progress,
                detail,
                committed,
                failure_message: None,
            },
        );
        state.tasks.insert(id, Box::new(body));
        state.completions.insert(id, Box::new(completion));
        state.pending.push_back(id);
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
                state.pending.retain(|queued| *queued != id);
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

    /// Stops accepting work, skips queued jobs, signals running jobs, and joins
    /// every worker thread. Safe to call more than once.
    pub fn shutdown(&self) {
        let completions = {
            let mut state = lock(&self.shared);
            state.shutdown = true;
            let pending: Vec<JobId> = state.pending.drain(..).collect();
            let mut completions = Vec::new();
            for id in pending {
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
            let Some(id) = state.pending.pop_front() else {
                continue;
            };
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
        let (final_state, failure_message) = match (outcome, was_cancelled) {
            (Ok(Ok(())), _) if was_committed => (JobState::Succeeded, None),
            (_, true) => (JobState::Cancelled, None),
            (Ok(Ok(())), false) => (JobState::Succeeded, None),
            (Ok(Err(failure)), false) => (JobState::Failed, failure.message),
            (Err(_), false) => (JobState::Failed, Some("job worker panicked".to_owned())),
        };
        let completion = {
            let mut state = lock(&shared);
            if let Some(record) = state.records.get_mut(&id) {
                record.state = final_state;
                record.failure_message = failure_message;
            }
            state.completions.remove(&id)
        };
        if let Some(completion) = completion {
            notify_completion(completion, final_state);
        }
    }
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
}
