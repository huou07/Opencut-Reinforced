//! One process-wide, sequential export queue shared by every project window.
//!
//! The host owns the encoder, so the host owns the queue. A per-project queue
//! could not see another tab's render and ran two encodes at once; this module
//! keeps every export in one bounded FIFO with one running slot, a reorderable
//! waiting list, cancellation, and a bounded recent history.
// Queue errors carry the latest snapshot by design: the UI updates from the
// refusal response without a second round trip, so the `Err` may be large and
// the type is part of the public crate API.
#![allow(clippy::large_enum_variant, clippy::result_large_err)]

use crate::jobs::{JobContext, JobFailure, JobId, JobProgress};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, Weak},
    thread,
};

/// Only one export may encode at a time across the whole process.
pub const EXPORT_QUEUE_MAX_CONCURRENT: usize = 1;
/// Enough waiting room for a batch across several open projects.
pub const EXPORT_QUEUE_WAITING_CAPACITY: usize = 64;
/// Recent finished jobs kept for the queue panel's Finished section.
pub const EXPORT_QUEUE_HISTORY_CAPACITY: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportQueueStatus {
    Waiting,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl ExportQueueStatus {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed | Self::Cancelled)
    }
}

/// One export as the queue panel draws it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExportQueueItem {
    pub job_id: JobId,
    pub project_id: String,
    pub project_instance_id: String,
    pub project_name: String,
    pub sequence_name: String,
    pub project_revision: u64,
    pub profile: String,
    pub quality: String,
    pub resolution: String,
    pub fps: String,
    pub output_path: String,
    pub status: ExportQueueStatus,
    pub current_frame: u64,
    pub total_frames: u64,
    /// 1-based position in the waiting list; 0 for the running or finished item.
    pub position_in_queue: usize,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub detail: Option<String>,
    /// Full per-job snapshot added for the extended export dialog. Defaults on
    /// old records so a stored/serialized queue item still reads.
    #[serde(default)]
    pub codec: String,
    #[serde(default)]
    pub video_quality: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default)]
    pub fps_numerator: u32,
    #[serde(default)]
    pub fps_denominator: u32,
    #[serde(default)]
    pub bit_depth: u32,
    #[serde(default)]
    pub audio_codec: String,
    #[serde(default)]
    pub audio_bitrate_bps: u32,
    #[serde(default)]
    pub audio_sample_rate: u32,
    #[serde(default)]
    pub audio_bit_depth: String,
    #[serde(default)]
    pub audio_channels: u32,
    #[serde(default)]
    pub prores_profile: String,
    /// Measured export throughput in frames per second over a short window,
    /// `None` while the job is preparing or has not reported two ticks yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fps_now: Option<f32>,
}

/// Everything known about the queue at one instant.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ExportQueueSnapshot {
    pub running: Option<ExportQueueItem>,
    pub waiting: Vec<ExportQueueItem>,
    pub history: Vec<ExportQueueItem>,
}

impl ExportQueueSnapshot {
    /// Total jobs still waiting or running.
    pub fn active_count(&self) -> usize {
        usize::from(self.running.is_some()) + self.waiting.len()
    }

    pub fn item(&self, job_id: JobId) -> Option<&ExportQueueItem> {
        self.running
            .iter()
            .chain(self.waiting.iter())
            .chain(self.history.iter())
            .find(|item| item.job_id == job_id)
    }
}

/// What a queue failure means for the caller.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExportQueueFailure {
    pub code: Option<String>,
    pub message: Option<String>,
    pub cancelled: bool,
}

impl ExportQueueFailure {
    pub fn failed(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: Some(code.into()),
            message: Some(message.into()),
            cancelled: false,
        }
    }

    pub fn cancelled(message: impl Into<String>) -> Self {
        Self {
            code: Some("EXPORT_CANCELLED".to_owned()),
            message: Some(message.into()),
            cancelled: true,
        }
    }

    #[allow(dead_code)]
    pub(crate) fn from_job_failure(failure: JobFailure, cancelled: bool) -> Self {
        let message = failure.message().map(str::to_owned);
        let code = if cancelled {
            Some("EXPORT_CANCELLED".to_owned())
        } else {
            failure.code().map(str::to_owned)
        };
        Self {
            code,
            message,
            cancelled,
        }
    }
}

/// The work a queued export will run once it reaches the single slot.
/// Callback a queued export runs when its turn starts.
pub type ExportQueueJob =
    Box<dyn FnOnce(&JobContext) -> Result<(), ExportQueueFailure> + Send + 'static>;

pub struct ExportQueueRequest {
    pub project_id: String,
    pub project_instance_id: String,
    pub project_name: String,
    pub sequence_name: String,
    pub project_revision: u64,
    pub profile: String,
    pub quality: String,
    pub resolution: String,
    pub fps: String,
    pub output_path: String,
    pub total_frames: u64,
    pub initial_detail: Option<String>,
    pub codec: String,
    pub video_quality: String,
    pub width: u32,
    pub height: u32,
    pub fps_numerator: u32,
    pub fps_denominator: u32,
    pub bit_depth: u32,
    pub audio_codec: String,
    pub audio_bitrate_bps: u32,
    pub audio_sample_rate: u32,
    pub audio_bit_depth: String,
    pub audio_channels: u32,
    pub prores_profile: String,
    pub run: ExportQueueJob,
}

/// Errors from queue mutations, carrying the latest snapshot so a UI can update
/// from the answer even when the requested action lost a race.
#[derive(Clone, Debug, PartialEq)]
pub enum ExportQueueError {
    QueueFull {
        message: String,
        snapshot: ExportQueueSnapshot,
    },
    DuplicateOutputPath {
        message: String,
        output_path: String,
        existing_job_id: JobId,
        snapshot: ExportQueueSnapshot,
    },
    JobNotFound {
        job_id: JobId,
        snapshot: ExportQueueSnapshot,
    },
    JobNotWaiting {
        job_id: JobId,
        message: String,
        snapshot: ExportQueueSnapshot,
    },
    JobRunning {
        job_id: JobId,
        message: String,
        snapshot: ExportQueueSnapshot,
    },
    InvalidWaitingIndex {
        requested: usize,
        waiting_len: usize,
        snapshot: ExportQueueSnapshot,
    },
    JobAlreadyFinished {
        job_id: JobId,
        message: String,
        snapshot: ExportQueueSnapshot,
    },
}

impl ExportQueueError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::QueueFull { .. } => "EXPORT_QUEUE_FULL",
            Self::DuplicateOutputPath { .. } => "EXPORT_DESTINATION_IN_USE",
            Self::JobNotFound { .. } => "EXPORT_JOB_NOT_FOUND",
            Self::JobNotWaiting { .. } => "EXPORT_JOB_NOT_WAITING",
            Self::JobRunning { .. } => "EXPORT_JOB_RUNNING",
            Self::InvalidWaitingIndex { .. } => "EXPORT_QUEUE_INDEX_INVALID",
            Self::JobAlreadyFinished { .. } => "EXPORT_JOB_ALREADY_FINISHED",
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::QueueFull { message, .. }
            | Self::DuplicateOutputPath { message, .. }
            | Self::JobNotWaiting { message, .. }
            | Self::JobRunning { message, .. }
            | Self::JobAlreadyFinished { message, .. } => message.clone(),
            Self::JobNotFound { job_id, .. } => {
                format!("the export job {job_id} is not in the queue")
            }
            Self::InvalidWaitingIndex {
                requested,
                waiting_len,
                ..
            } => {
                format!("waiting index {requested} is outside the {waiting_len} item waiting list")
            }
        }
    }

    pub fn snapshot(&self) -> ExportQueueSnapshot {
        match self {
            Self::QueueFull { snapshot, .. }
            | Self::DuplicateOutputPath { snapshot, .. }
            | Self::JobNotFound { snapshot, .. }
            | Self::JobNotWaiting { snapshot, .. }
            | Self::JobRunning { snapshot, .. }
            | Self::InvalidWaitingIndex { snapshot, .. }
            | Self::JobAlreadyFinished { snapshot, .. } => snapshot.clone(),
        }
    }
}

struct RunningJob {
    item: ExportQueueItem,
    control: JobContext,
}

struct WaitingJob {
    item: ExportQueueItem,
    control: JobContext,
    run: ExportQueueJob,
}

struct State {
    running: Option<RunningJob>,
    waiting: VecDeque<WaitingJob>,
    history: VecDeque<ExportQueueItem>,
}

struct Inner {
    state: Mutex<State>,
    cv: Condvar,
    waiting_capacity: usize,
    history_capacity: usize,
}

/// Process-wide coordinator with one worker and one running export at a time.
pub struct ExportQueueCoordinator {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for ExportQueueCoordinator {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ExportQueueCoordinator")
            .field("max_concurrent", &EXPORT_QUEUE_MAX_CONCURRENT)
            .finish()
    }
}

impl Default for ExportQueueCoordinator {
    fn default() -> Self {
        Self::new(EXPORT_QUEUE_WAITING_CAPACITY, EXPORT_QUEUE_HISTORY_CAPACITY)
    }
}

impl ExportQueueCoordinator {
    pub fn new(waiting_capacity: usize, history_capacity: usize) -> Self {
        let inner = Arc::new(Inner {
            state: Mutex::new(State {
                running: None,
                waiting: VecDeque::new(),
                history: VecDeque::new(),
            }),
            cv: Condvar::new(),
            waiting_capacity: waiting_capacity.max(1),
            history_capacity: history_capacity.max(1),
        });
        let weak = Arc::downgrade(&inner);
        thread::Builder::new()
            .name("or-global-export-queue".to_owned())
            .spawn(move || worker_loop(weak))
            .expect("the global export queue worker starts");
        Self { inner }
    }

    /// Adds one job at the back of the waiting list.
    pub fn enqueue(
        &self,
        request: ExportQueueRequest,
    ) -> Result<ExportQueueItem, ExportQueueError> {
        let mut state = lock(&self.inner.state);
        if state.waiting.len() >= self.inner.waiting_capacity {
            let snapshot = snapshot_locked(&state);
            return Err(ExportQueueError::QueueFull {
                message: format!(
                    "the export queue already holds {} waiting jobs",
                    self.inner.waiting_capacity
                ),
                snapshot,
            });
        }
        if let Some((existing_job_id, _)) = active_with_output_path(&state, &request.output_path) {
            let snapshot = snapshot_locked(&state);
            return Err(ExportQueueError::DuplicateOutputPath {
                message: format!(
                    "another queued or running export already writes to {}",
                    request.output_path
                ),
                output_path: request.output_path,
                existing_job_id,
                snapshot,
            });
        }
        let job_id = JobId::generate();
        let control = JobContext::new_for_export_queue();
        if let Some(detail) = request.initial_detail.clone() {
            control.report_detail(detail);
        }
        let item = ExportQueueItem {
            job_id,
            project_id: request.project_id,
            project_instance_id: request.project_instance_id,
            project_name: request.project_name,
            sequence_name: request.sequence_name,
            project_revision: request.project_revision,
            profile: request.profile,
            quality: request.quality,
            resolution: request.resolution,
            fps: request.fps,
            output_path: request.output_path,
            status: ExportQueueStatus::Waiting,
            current_frame: 0,
            total_frames: request.total_frames,
            position_in_queue: state.waiting.len() + 1,
            error_code: None,
            error_message: None,
            detail: request.initial_detail,
            codec: request.codec,
            video_quality: request.video_quality,
            width: request.width,
            height: request.height,
            fps_numerator: request.fps_numerator,
            fps_denominator: request.fps_denominator,
            bit_depth: request.bit_depth,
            audio_codec: request.audio_codec,
            audio_bitrate_bps: request.audio_bitrate_bps,
            audio_sample_rate: request.audio_sample_rate,
            audio_bit_depth: request.audio_bit_depth,
            audio_channels: request.audio_channels,
            prores_profile: request.prores_profile,
            fps_now: None,
        };
        state.waiting.push_back(WaitingJob {
            item: item.clone(),
            control,
            run: request.run,
        });
        self.inner.cv.notify_all();
        Ok(item)
    }

    /// A consistent snapshot of running, waiting and recent finished jobs.
    pub fn snapshot(&self) -> ExportQueueSnapshot {
        snapshot_locked(&lock(&self.inner.state))
    }

    /// Moves one WAITING job to a new zero-based waiting index.
    ///
    /// A job that is running is never moved or cancelled. If the worker picked
    /// the item up between the caller's read and this call, the mutation is
    /// refused with the latest snapshot instead of corrupting either list.
    pub fn reorder_waiting(
        &self,
        job_id: JobId,
        new_waiting_index: usize,
    ) -> Result<ExportQueueSnapshot, ExportQueueError> {
        let mut state = lock(&self.inner.state);
        if state
            .running
            .as_ref()
            .is_some_and(|r| r.item.job_id == job_id)
        {
            let snapshot = snapshot_locked(&state);
            return Err(ExportQueueError::JobRunning {
                job_id,
                message: "a running export cannot be reordered".to_owned(),
                snapshot,
            });
        }
        let Some(old_index) = state
            .waiting
            .iter()
            .position(|waiting| waiting.item.job_id == job_id)
        else {
            let snapshot = snapshot_locked(&state);
            if state.history.iter().any(|item| item.job_id == job_id) {
                return Err(ExportQueueError::JobAlreadyFinished {
                    job_id,
                    message: "a finished export cannot be reordered".to_owned(),
                    snapshot,
                });
            }
            return Err(ExportQueueError::JobNotFound { job_id, snapshot });
        };
        // After removing the item there are `len - 1` entries, so the valid
        // insertion indices are 0..=(len - 1).
        let resulting_len = state.waiting.len() - 1;
        if new_waiting_index > resulting_len {
            let snapshot = snapshot_locked(&state);
            return Err(ExportQueueError::InvalidWaitingIndex {
                requested: new_waiting_index,
                waiting_len: resulting_len,
                snapshot,
            });
        }
        let Some(job) = state.waiting.remove(old_index) else {
            unreachable!("the index came from the same locked queue");
        };
        state.waiting.insert(new_waiting_index, job);
        Ok(snapshot_locked(&state))
    }

    /// Cancels a running job cooperatively, or removes a waiting one at once.
    pub fn cancel(&self, job_id: JobId) -> Result<ExportQueueSnapshot, ExportQueueError> {
        let mut state = lock(&self.inner.state);
        if let Some(running) = state.running.as_ref()
            && running.item.job_id == job_id
        {
            running.control.request_cancel();
            return Ok(snapshot_locked(&state));
        }
        if let Some(index) = state
            .waiting
            .iter()
            .position(|waiting| waiting.item.job_id == job_id)
        {
            let Some(waiting) = state.waiting.remove(index) else {
                unreachable!("the index came from the same locked queue");
            };
            let mut item = waiting.item;
            item.status = ExportQueueStatus::Cancelled;
            item.position_in_queue = 0;
            item.error_code = None;
            item.error_message = Some("Cancelled before it started.".to_owned());
            push_history(&mut state, item, self.inner.history_capacity);
            let snapshot = snapshot_locked(&state);
            drop(state);
            self.inner.cv.notify_all();
            return Ok(snapshot);
        }
        let snapshot = snapshot_locked(&state);
        if state.history.iter().any(|item| item.job_id == job_id) {
            return Err(ExportQueueError::JobAlreadyFinished {
                job_id,
                message: "that export is already finished".to_owned(),
                snapshot,
            });
        }
        Err(ExportQueueError::JobNotFound { job_id, snapshot })
    }

    /// Clears the finished history without touching active work.
    pub fn clear_finished(&self) -> ExportQueueSnapshot {
        let mut state = lock(&self.inner.state);
        state.history.clear();
        snapshot_locked(&state)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn worker_loop(weak: Weak<Inner>) {
    loop {
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let work = {
            let mut state = lock(&inner.state);
            loop {
                if state.running.is_some() {
                    let (guard, _) = inner
                        .cv
                        .wait_timeout(state, std::time::Duration::from_millis(50))
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    state = guard;
                    continue;
                }
                if let Some(waiting) = state.waiting.pop_front() {
                    let mut item = waiting.item;
                    item.status = ExportQueueStatus::Running;
                    item.position_in_queue = 0;
                    let control = waiting.control;
                    state.running = Some(RunningJob {
                        item: item.clone(),
                        control: control.clone(),
                    });
                    break Some((item, control, waiting.run));
                }
                let (guard, _) = inner
                    .cv
                    .wait_timeout(state, std::time::Duration::from_millis(100))
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                state = guard;
            }
        };
        let Some((item, control, run)) = work else {
            continue;
        };
        let outcome = catch_unwind(AssertUnwindSafe(|| run(&control)));
        let finished = finish_item(item, &control, outcome);
        let mut state = lock(&inner.state);
        state.running = None;
        push_history(&mut state, finished, inner.history_capacity);
        inner.cv.notify_all();
    }
}

fn finish_item(
    mut item: ExportQueueItem,
    control: &JobContext,
    outcome: Result<Result<(), ExportQueueFailure>, Box<dyn std::any::Any + Send>>,
) -> ExportQueueItem {
    if let Some(JobProgress {
        completed, total, ..
    }) = control.progress()
    {
        item.current_frame = completed;
        if total > 0 {
            item.total_frames = total;
        }
        item.fps_now = control.fps();
    }
    item.detail = control.detail_line().or(item.detail);
    item.position_in_queue = 0;
    let committed = control.is_committed();
    let cancel_requested = control.is_cancelled();
    if committed {
        item.status = ExportQueueStatus::Succeeded;
        item.error_code = None;
        item.error_message = None;
        return item;
    }
    match outcome {
        Ok(Ok(())) => {
            if cancel_requested {
                item.status = ExportQueueStatus::Cancelled;
                item.error_message = Some("Export was cancelled.".to_owned());
            } else {
                item.status = ExportQueueStatus::Succeeded;
            }
        }
        Ok(Err(failure)) => {
            if failure.cancelled || cancel_requested {
                item.status = ExportQueueStatus::Cancelled;
                item.error_code = None;
                item.error_message = failure
                    .message
                    .or_else(|| Some("Export was cancelled.".to_owned()));
            } else {
                item.status = ExportQueueStatus::Failed;
                item.error_code = failure.code;
                item.error_message = failure
                    .message
                    .or_else(|| Some("The export failed.".to_owned()));
            }
        }
        Err(_) => {
            item.status = ExportQueueStatus::Failed;
            item.error_code = Some("EXPORT_REQUEST_FAILED".to_owned());
            item.error_message = Some("The export worker stopped unexpectedly.".to_owned());
        }
    }
    item
}

fn push_history(state: &mut State, item: ExportQueueItem, history_capacity: usize) {
    state.history.push_front(item);
    while state.history.len() > history_capacity {
        state.history.pop_back();
    }
}

fn snapshot_locked(state: &State) -> ExportQueueSnapshot {
    let running = state.running.as_ref().map(|running| {
        let mut item = running.item.clone();
        item.status = ExportQueueStatus::Running;
        item.position_in_queue = 0;
        if let Some(JobProgress {
            completed, total, ..
        }) = running.control.progress()
        {
            item.current_frame = completed;
            if total > 0 {
                item.total_frames = total;
            }
            item.fps_now = running.control.fps();
        }
        if let Some(detail) = running.control.detail_line() {
            item.detail = Some(detail);
        }
        item
    });
    let waiting = state
        .waiting
        .iter()
        .enumerate()
        .map(|(index, waiting)| {
            let mut item = waiting.item.clone();
            item.status = ExportQueueStatus::Waiting;
            item.position_in_queue = index + 1;
            item
        })
        .collect();
    let history = state.history.iter().cloned().collect();
    ExportQueueSnapshot {
        running,
        waiting,
        history,
    }
}

fn active_with_output_path(state: &State, output_path: &str) -> Option<(JobId, String)> {
    let candidate = normalize_path(output_path);
    let matches = |item: &ExportQueueItem| {
        item.output_path == output_path || normalize_path(&item.output_path) == candidate
    };
    if let Some(running) = state.running.as_ref()
        && matches(&running.item)
    {
        return Some((running.item.job_id, running.item.output_path.clone()));
    }
    state
        .waiting
        .iter()
        .find(|waiting| matches(&waiting.item))
        .map(|waiting| (waiting.item.job_id, waiting.item.output_path.clone()))
}

fn normalize_path(path: &str) -> PathBuf {
    let raw = Path::new(path);
    if let (Some(parent), Some(name)) = (raw.parent(), raw.file_name())
        && let Ok(parent) = std::fs::canonicalize(parent)
    {
        return parent.join(name);
    }
    if let Ok(canonical) = std::fs::canonicalize(raw) {
        return canonical;
    }
    raw.to_path_buf()
}

/// The one queue every project window and the web surface share.
pub fn export_queue() -> Arc<ExportQueueCoordinator> {
    static QUEUE: OnceLock<Arc<ExportQueueCoordinator>> = OnceLock::new();
    Arc::clone(QUEUE.get_or_init(|| Arc::new(ExportQueueCoordinator::default())))
}
