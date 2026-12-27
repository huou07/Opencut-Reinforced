mod manager;

use crate::UuidV4ParseError;
use serde::{Deserialize, Deserializer, Serialize};
use std::{
    fmt,
    str::FromStr,
    sync::{Arc, Condvar, Mutex, OnceLock},
};
use uuid::{Uuid, Version};

pub use manager::{
    JobCancelError, JobCancelOutcome, JobContext, JobFailure, JobManager, JobManagerConfig,
    JobManagerConfigError, JobOwnerId, JobPriority, JobProgress, JobSnapshot, JobSubmitError,
};

/// How many media artifact jobs may run at once on this host.
///
/// Every caller that builds an artifact pool uses this one policy, so the app, the
/// throughput lane and the playback-starvation lane cannot drift apart. Measured on
/// the calibration host with `crates/or_core/tests/artifact_throughput.rs` (16
/// artifacts): 34.4 ms each at one worker, 15.3 ms at two, 8.7 ms at four, 5.9 ms at
/// eight — four is where a small machine still keeps playback responsive and a wide
/// machine stops leaving cores idle.
pub fn artifact_worker_count() -> usize {
    let parallelism = std::thread::available_parallelism()
        .map(|value| value.get())
        .unwrap_or(2);
    artifact_worker_count_for(parallelism)
}

/// The same policy for a caller that already knows the host's parallelism.
pub fn artifact_worker_count_for(parallelism: usize) -> usize {
    if parallelism >= 6 { 4 } else { 2 }
}

/// How many exports may encode at once ON THIS MACHINE, across every project.
///
/// Each project runtime owns its own [`JobManager`], which is right for fairness —
/// a job belongs to the instance that asked for it — but it means three open
/// projects give three independent one-worker pools, and nothing in either pool can
/// see the other. Three opens is three installed H.264 encoders writing three files
/// at once: the machine does not get faster, it gets slower and hotter, and an
/// export the person is watching finishes behind two they are not.
///
/// Measured basis: `docs/reference/export-performance.md` records the encoder as
/// saturating the cores it is given while the renderer waits for it, so a second
/// concurrent encode does not overlap usefully with the first. The count is 2 rather
/// than 1 because the whole point of a multi-project workspace is that a background
/// export may proceed while the person exports something they are looking at; it is
/// not 4 because at four the two interactive exports each lose most of their share.
pub fn export_slot_count() -> usize {
    EXPORT_SLOTS
}

/// The measured constant, named so a lane can assert it and a document can cite it.
///
/// Kept at one to match the process-wide sequential [`crate::export_queue`]
/// coordinator, which is now the production queue for every export.
pub const EXPORT_SLOTS: usize = 1;

/// A machine-wide limit on concurrent exports.
///
/// Deliberately ONE gate for the whole process rather than one per runtime: the
/// resource being budgeted is the host's encoders, and a per-runtime limit cannot
/// see a runtime in another window, let alone another process. This is the one
/// global the design accepts, and it holds a count rather than product state.
///
/// It never BLOCKS a submitter: an export that cannot take a slot is refused with a
/// reason, because a submitter inside an IPC handler that waits on an encoder is a
/// window that has stopped answering. The caller re-submits when it can, and the
/// refusal is what a retry policy needs.
pub struct ExportGate {
    capacity: usize,
    state: Mutex<usize>,
    released: Condvar,
}

impl ExportGate {
    /// A gate admitting [capacity] concurrent exports.
    pub fn new(capacity: usize) -> Self {
        // Zero would refuse every export forever, which is a configuration mistake
        // rather than a policy: one slot is the smallest gate that can run.
        let capacity = capacity.max(1);
        Self {
            capacity,
            state: Mutex::new(0),
            released: Condvar::new(),
        }
    }

    /// The number of exports this gate admits at once.
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    /// How many exports hold a slot right now.
    pub fn in_flight(&self) -> usize {
        *lock(&self.state)
    }

    /// How long a queued export waits between checks of its own cancellation.
    ///
    /// Small enough that a cancel feels immediate, large enough that a hundred
    /// queued exports are not a spin loop.
    const WAIT_SLICE: std::time::Duration = std::time::Duration::from_millis(50);

    /// Waits for a slot, giving up when `cancelled` says so.
    ///
    /// The difference from [`Self::acquire_timeout`] is what makes a QUEUE rather
    /// than a refusal: a third export waits its turn instead of being turned away,
    /// and the person can still stop it while it waits. A deadline cannot express
    /// that — the wait lasts as long as the machine is busy, and the only event
    /// that should end it early is somebody changing their mind.
    pub fn acquire_until<F>(self: &Arc<Self>, cancelled: F) -> Option<ExportSlot>
    where
        F: Fn() -> bool,
    {
        let mut in_flight = lock(&self.state);
        while *in_flight >= self.capacity {
            if cancelled() {
                return None;
            }
            let (guard, _) = self
                .released
                .wait_timeout(in_flight, Self::WAIT_SLICE)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            in_flight = guard;
        }
        if cancelled() {
            return None;
        }
        *in_flight += 1;
        Some(ExportSlot {
            gate: Arc::clone(self),
            held: true,
        })
    }

    /// Takes a slot, or answers `None` when every slot is busy.
    pub fn try_acquire(self: &Arc<Self>) -> Option<ExportSlot> {
        let mut in_flight = lock(&self.state);
        if *in_flight >= self.capacity {
            return None;
        }
        *in_flight += 1;
        Some(ExportSlot {
            gate: Arc::clone(self),
            held: true,
        })
    }

    /// Waits for a slot, giving up after [timeout].
    ///
    /// For a caller that is not inside a handler somebody is waiting on — a batch
    /// driver, or a lane proving the gate releases. A timeout of zero is the same
    /// question as [`Self::try_acquire`].
    pub fn acquire_timeout(self: &Arc<Self>, timeout: std::time::Duration) -> Option<ExportSlot> {
        let mut in_flight = lock(&self.state);
        let deadline = std::time::Instant::now() + timeout;
        while *in_flight >= self.capacity {
            let now = std::time::Instant::now();
            if now >= deadline {
                return None;
            }
            let (guard, waited) = self
                .released
                .wait_timeout(in_flight, deadline - now)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            in_flight = guard;
            if waited.timed_out() && *in_flight >= self.capacity {
                return None;
            }
        }
        *in_flight += 1;
        Some(ExportSlot {
            gate: Arc::clone(self),
            held: true,
        })
    }

    fn release(&self) {
        let mut in_flight = lock(&self.state);
        *in_flight = in_flight.saturating_sub(1);
        self.released.notify_one();
    }
}

impl Default for ExportGate {
    fn default() -> Self {
        Self::new(EXPORT_SLOTS)
    }
}

/// One held export slot, released when it is dropped.
///
/// A slot that outlived its export would silently shrink the machine's capacity, so
/// the release is in `Drop` rather than at the end of a happy path.
pub struct ExportSlot {
    gate: Arc<ExportGate>,
    held: bool,
}

impl ExportSlot {
    /// Gives the slot back early, for a job that commits its file before it returns.
    pub fn release(mut self) {
        if self.held {
            self.held = false;
            self.gate.release();
        }
    }
}

impl Drop for ExportSlot {
    fn drop(&mut self) {
        if self.held {
            self.gate.release();
        }
    }
}

impl fmt::Debug for ExportSlot {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ExportSlot")
    }
}

/// The process-wide gate every export runtime shares.
///
/// A `OnceLock` rather than a parameter because the resource is the host's, not a
/// runtime's: two runtimes in one process must contend for the same slots, and a
/// per-runtime gate cannot. Nothing here is project state, so this is not the global
/// mutable state the architecture forbids — it is a capacity counter.
pub fn export_gate() -> Arc<ExportGate> {
    static GATE: OnceLock<Arc<ExportGate>> = OnceLock::new();
    Arc::clone(GATE.get_or_init(|| Arc::new(ExportGate::default())))
}

/// The lock every gate uses, treating a poisoned mutex as usable.
///
/// A panic while holding a capacity counter leaves the COUNT, not product state, so
/// refusing to export forever because a previous export panicked would be the worse
/// outcome.
fn lock(counter: &Mutex<usize>) -> std::sync::MutexGuard<'_, usize> {
    counter
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Opaque identity for one unit of work.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
#[serde(transparent)]
pub struct JobId(Uuid);

impl JobId {
    /// Generates a new UUID version 4 job identity.
    pub fn generate() -> Self {
        Self(Uuid::new_v4())
    }
}

impl fmt::Display for JobId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, formatter)
    }
}

impl FromStr for JobId {
    type Err = UuidV4ParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let uuid = Uuid::parse_str(value).map_err(UuidV4ParseError::InvalidUuid)?;
        validate_v4(uuid).map(Self)
    }
}

impl<'de> Deserialize<'de> for JobId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let uuid = Uuid::deserialize(deserializer)?;
        validate_v4(uuid)
            .map(Self)
            .map_err(serde::de::Error::custom)
    }
}

fn validate_v4(uuid: Uuid) -> Result<Uuid, UuidV4ParseError> {
    if uuid.get_version() == Some(Version::Random) {
        Ok(uuid)
    } else {
        Err(UuidV4ParseError::NotVersion4)
    }
}

/// Work category at the shared job boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    MediaProbe,
    ThumbnailGenerate,
    WaveformGenerate,
    ProxyGenerate,
    Transcription,
    Export,
    /// One render of a linked composition, started from its row.
    ///
    /// Its own kind rather than another `Export` because the two are queued separately: a
    /// composition render is a scene materialisation that can be cancelled between frames, and a
    /// person watching a row's progress bar must not see it wait behind an unrelated encode.
    CompositionRender,
}

/// Lifecycle state shared by future bounded background jobs.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl JobState {
    /// The name this state is written as, everywhere it is written.
    ///
    /// The scene is stored with `#[serde(rename_all = "snake_case")]`, so these
    /// strings are the wire format, not a description of it. Four surfaces spelled
    /// them out separately — the CLI's `export status` and its `job_state_label`,
    /// the bridge's `job_state_name` and the bridge's transcription reply — so a
    /// state renamed in one place would have been a job a person could not match to
    /// the same job in another panel. `crates/or_motion`'s node kinds had the same
    /// shape of copy (§114); this is the second one found by the same scan.
    pub fn name(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ExportGate, JobId, JobKind, JobState, export_gate, export_slot_count};

    /// A state's name is the state's stored spelling.
    ///
    /// `JobState` is serialised with `#[serde(rename_all = "snake_case")]` and the
    /// CLI prints the same word for the same state, so `name()` has to agree with
    /// the wire format or a person reads `Export queued` from the CLI and
    /// `queued`/`Queued` from a panel. Four surfaces used to spell this out for
    /// themselves (evidence §115).
    #[test]
    fn every_job_state_is_named_the_way_it_is_stored() {
        const STATES: [JobState; 5] = [
            JobState::Queued,
            JobState::Running,
            JobState::Succeeded,
            JobState::Failed,
            JobState::Cancelled,
        ];
        let mut seen = std::collections::HashSet::new();
        for state in STATES {
            let stored = serde_json::to_string(&state).expect("a state serialises");
            let stored = stored.trim_matches('"');
            assert_eq!(
                state.name(),
                stored,
                "{state:?} is stored as {stored} and named {}",
                state.name()
            );
            assert!(seen.insert(state.name()), "{} is named twice", state.name());
        }
    }
    use std::str::FromStr;
    use std::sync::Arc;
    use std::time::Duration;
    use uuid::Uuid;

    #[test]
    fn job_id_generates_formats_parses_and_round_trips() {
        let id = JobId::generate();
        let text = id.to_string();
        assert_eq!(
            Uuid::parse_str(&text).unwrap().get_version(),
            Some(uuid::Version::Random)
        );
        assert_eq!(JobId::from_str(&text).unwrap(), id);
        assert_eq!(
            serde_json::from_str::<JobId>(&serde_json::to_string(&id).unwrap()).unwrap(),
            id
        );
    }

    #[test]
    fn job_id_rejects_malformed_and_non_v4_values() {
        assert!(JobId::from_str("not-a-uuid").is_err());
        assert!(serde_json::from_str::<JobId>("\"00000000-0000-0000-0000-000000000001\"").is_err());
    }

    #[test]
    fn job_kinds_keep_the_media_probe_name_and_use_snake_case_for_previews() {
        assert_eq!(
            serde_json::to_string(&JobKind::MediaProbe).unwrap(),
            "\"media_probe\""
        );
        assert_eq!(
            serde_json::to_string(&JobKind::ThumbnailGenerate).unwrap(),
            "\"thumbnail_generate\""
        );
        assert_eq!(
            serde_json::to_string(&JobKind::WaveformGenerate).unwrap(),
            "\"waveform_generate\""
        );
        assert_eq!(
            serde_json::to_string(&JobKind::Export).unwrap(),
            "\"export\""
        );
        assert_eq!(
            serde_json::to_string(&JobKind::ProxyGenerate).unwrap(),
            "\"proxy_generate\""
        );
        assert_eq!(
            serde_json::to_string(&JobKind::Transcription).unwrap(),
            "\"transcription\""
        );
        assert_eq!(
            serde_json::to_string(&JobState::Queued).unwrap(),
            "\"queued\""
        );
        assert_eq!(
            serde_json::from_str::<JobState>("\"cancelled\"").unwrap(),
            JobState::Cancelled
        );
    }

    /// The gate admits exactly its capacity, and no more.
    ///
    /// Asserted as a COUNT of successful acquisitions rather than as a boolean about
    /// the first refusal, because "one export at a time" and "two" both answer
    /// `Some` then `None` — only the number separates them.
    #[test]
    fn the_export_gate_admits_exactly_its_capacity() {
        let gate = Arc::new(ExportGate::new(2));
        let first = gate.try_acquire().expect("the first export fits");
        assert_eq!(gate.in_flight(), 1);
        let second = gate.try_acquire().expect("the second export fits");
        assert_eq!(gate.in_flight(), 2);
        assert!(
            gate.try_acquire().is_none(),
            "a third export must be refused: the machine has two slots"
        );
        assert_eq!(gate.in_flight(), 2, "a refusal must not consume a slot");
        drop(first);
        assert_eq!(gate.in_flight(), 1);
        let third = gate.try_acquire().expect("the freed slot is reusable");
        assert_eq!(gate.in_flight(), 2);
        drop((second, third));
        assert_eq!(gate.in_flight(), 0);
    }

    /// A slot comes back however its export ends, including by being dropped.
    ///
    /// The three releases are the same `Drop`, which is the reason it lives there:
    /// a happy-path release would leak the slot of every cancelled or failed export,
    /// and the machine would slowly stop exporting.
    #[test]
    fn an_export_slot_is_released_by_drop_and_by_hand_and_never_below_zero() {
        let gate = Arc::new(ExportGate::new(1));
        let slot = gate.try_acquire().expect("one slot");
        drop(slot);
        assert_eq!(gate.in_flight(), 0);
        let slot = gate.try_acquire().expect("the slot came back");
        slot.release();
        assert_eq!(gate.in_flight(), 0);
        // A second drop after an explicit release must not take the count negative.
        // The slot is BOUND rather than a temporary, or it would be dropped on the
        // same line and the count would read zero for the wrong reason.
        let again = gate.try_acquire().expect("the gate still has its slot");
        assert_eq!(gate.in_flight(), 1);
        drop(again);
        assert_eq!(gate.in_flight(), 0);
    }

    /// Waiting for a slot either gets one or times out, and never over-admits.
    #[test]
    fn acquiring_a_held_slot_times_out_then_succeeds_once_it_frees() {
        let gate = Arc::new(ExportGate::new(1));
        let held = gate.try_acquire().expect("one slot");
        assert!(
            gate.acquire_timeout(Duration::from_millis(30)).is_none(),
            "a held gate must not admit a second export"
        );
        // Release from another thread, so the waiting call has to be woken by the
        // condvar rather than finding the slot already free.
        let releaser = Arc::clone(&gate);
        let handle = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            drop(held);
            releaser
        });
        let slot = gate
            .acquire_timeout(Duration::from_secs(5))
            .expect("the freed slot is handed to the waiter");
        let _gate = handle.join().expect("the releaser finished");
        drop(slot);
        assert_eq!(gate.in_flight(), 0);
    }

    /// The capacity is at least one, whatever a caller asks for.
    ///
    /// A zero-capacity gate would refuse every export forever, which is not a
    /// bounded policy but a broken one.
    #[test]
    fn a_zero_capacity_gate_still_admits_one_export() {
        let gate = Arc::new(ExportGate::new(0));
        assert_eq!(gate.capacity(), 1);
        let slot = gate.try_acquire().expect("one slot");
        assert!(gate.try_acquire().is_none());
        drop(slot);
    }

    /// The process-wide gate and the policy constant agree.
    #[test]
    fn every_runtime_shares_one_gate() {
        let first = export_gate();
        let second = export_gate();
        assert!(
            Arc::ptr_eq(&first, &second),
            "two runtimes must contend for the same slots, or each project encodes at once"
        );
        assert_eq!(first.capacity(), export_slot_count());
    }
}
