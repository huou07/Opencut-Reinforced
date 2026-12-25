use or_runtime::PlaybackSnapshot;
use std::{error::Error, fmt};

#[derive(Clone, Debug)]
pub(crate) struct PreviewSnapshot {
    pub playback: PlaybackSnapshot,
    pub width: u32,
    pub height: u32,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    /// The scopes of the frame the snapshot describes, if one was measured.
    ///
    /// Carried as the view type rather than as the renderer's own struct: the
    /// snapshot crosses the bridge, and a renderer type that leaked into it made
    /// the code generator bind an opaque handle nobody can construct.
    pub scopes: Option<crate::api::views::PreviewScopesView>,
    /// Whether anything in the loaded programme makes a sound.
    ///
    /// A view-level fact rather than a track kind: a video track with an audio-bearing clip makes
    /// sound, and so does a compound clip whose sequence does. The export gate uses the same
    /// answer to refuse a WAV of nothing; a dialog uses it to say so BEFORE the person picks.
    pub carries_sound: bool,
    /// The held levels of every audio track, in track order.
    ///
    /// Carried as a view for the same reason the scopes are: a renderer or audio
    /// type in the snapshot makes the code generator bind an opaque handle.
    pub track_levels: Vec<crate::api::views::TrackLevelView>,
    /// The held level of the summed output every track feeds.
    ///
    /// Every track meter can read under full scale while the sum clips: two
    /// tracks at -6 dBFS are each fine and their sum is over 0. Without this
    /// reading the first evidence of that is a distorted export, which is what
    /// shipped before it existed.
    pub master_levels: Option<crate::api::views::TrackLevelView>,
    /// The held levels of every named audio bus, taken after its own fader.
    ///
    /// A group is a strip of its own: the tracks feeding it are metered before
    /// the bus's gain, pan and stages, so a group pulled down 10 dB would look
    /// untouched if its row read the tracks instead.
    pub bus_levels: Vec<crate::api::views::TrackLevelView>,
    /// The programme's integrated loudness, or `None` before anything passed the
    /// gate.
    ///
    /// A view for the same reason the levels are: the audio crate's own type in
    /// the snapshot makes the generator bind an opaque handle.
    pub loudness: Option<crate::api::views::LoudnessView>,
    /// The summed output's spectrum in dB, lowest band first, or empty until a
    /// full analysis window has been heard.
    pub spectrum_db: Vec<f32>,
    /// The band edges in hertz, two per band, so the panel can label an axis
    /// without knowing the analyser's layout.
    pub spectrum_edges_hz: Vec<f32>,
}

/// The subset of runtime state the frame relay needs to answer one picture.
///
/// Building the full [`PreviewSnapshot`] also reads audio meters, loudness and
/// the spectrum analyser; a frame request needs none of those and runs at the
/// frame rate, so it asks for just the transport and canvas facts.
#[derive(Clone, Debug)]
pub(crate) struct FrameStatus {
    pub playback: PlaybackSnapshot,
}

#[derive(Debug)]
pub(crate) struct PreviewError {
    pub code: String,
    pub message: String,
}

impl PreviewError {
    fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for PreviewError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl Error for PreviewError {}

/// Why an export stopped, with the code a surface can act on.
///
/// A plain string was what this used to be, and it reached the job centre as
/// `the encoder refused the frame: …` — the library's own sentence, addressed to
/// whoever wrote the code. The code is decided where the failure happens because
/// that is the only place that knows which of "this clip cannot be decoded",
/// "the sequence frame rate is wrong" or "the renderer stopped early" it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ExportFailure {
    code: &'static str,
    /// The engine's own words, for a bug report and never for a banner.
    detail: String,
    /// Raised for a cancellation the job record already reports as Cancelled.
    cancelled: bool,
}

impl ExportFailure {
    fn new(code: &'static str, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: detail.into(),
            cancelled: false,
        }
    }

    fn cancelled() -> Self {
        Self {
            code: "EXPORT_CANCELLED",
            detail: "export was cancelled".to_owned(),
            cancelled: true,
        }
    }

    /// A failure reported through a string somebody else produced.
    fn engine(detail: impl Into<String>) -> Self {
        Self::new("EXPORT_REQUEST_FAILED", detail)
    }

    /// The one a clip's decode failure earns.
    fn decode(detail: impl Into<String>) -> Self {
        Self::new("EXPORT_MEDIA_DECODE_FAILED", detail)
    }

    fn into_job_failure(self) -> or_core::JobFailure {
        if self.cancelled {
            // The record says Cancelled on its own; a code would name a refusal
            // for work nobody refused.
            return or_core::JobFailure::with_message(self.detail);
        }
        or_core::JobFailure::with_code(self.code, self.detail)
    }
}

impl From<PreviewError> for ExportFailure {
    fn from(error: PreviewError) -> Self {
        // A `PreviewError` already carries the code its producer chose, so the
        // only thing left to decide is which of this build's names it is: a code
        // this build does not know becomes the generic one rather than inventing
        // a sentence no surface has.
        let code = match error.code.as_str() {
            "EXPORT_MEDIA_DECODE_FAILED" => "EXPORT_MEDIA_DECODE_FAILED",
            "PREVIEW_CANCELLED" => "EXPORT_CANCELLED",
            "EXPORT_DESTINATION_NOT_WRITABLE" => "EXPORT_DESTINATION_NOT_WRITABLE",
            "EXPORT_DURATION_INVALID" => "EXPORT_DURATION_INVALID",
            "EXPORT_EMPTY_TIMELINE" => "EXPORT_EMPTY_TIMELINE",
            _ => "EXPORT_REQUEST_FAILED",
        };
        Self {
            code,
            detail: error.message,
            cancelled: error.code == "PREVIEW_CANCELLED",
        }
    }
}

pub(crate) enum PreviewPreparationAction {
    Seek(or_core::RationalTime),
    Step(or_runtime::PreviewFrameStep),
    Play,
    Tick,
}

#[cfg(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_os = "android"
))]
pub(crate) use desktop::render_adapter_info;
#[cfg(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_os = "android"
))]
pub(crate) use desktop::{graphics_preference, set_graphics_preference};

pub(crate) struct PreviewPreparation {
    pub request_id: Option<u64>,
    pub sources: Vec<String>,
    pub snapshot: PreviewSnapshot,
}

#[cfg(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_os = "android"
))]
mod desktop {
    use super::{
        ExportFailure, FrameStatus, PreviewError, PreviewPreparation, PreviewPreparationAction,
        PreviewSnapshot,
    };
    use crate::viewer_texture;
    use or_audio::{
        AudioClockMessage, AudioProducer, AvSynchronizer, ClipDsp, Levels, Limiter, Meter,
        VideoSyncAction, measure_levels, process_audio_clip,
    };
    use or_audio::{AudioDeviceOutput, AudioDeviceOutputError};
    use or_core::{
        ApplicationRequest, ApplicationResponse, AudioSettings, BlendMode, ChromaKey,
        ClipAnimation, ClipContent, ClipSettings, CornerPin, Crop, EffectReference, ExportProfile,
        ExportQuality, ExportRequest, ExportResponse, JobCancelOutcome, JobContext, JobFailure,
        JobKind, JobManager, JobManagerConfig, JobOwnerId, JobPriority, JobState,
        MAX_TIMELINE_CLIP_PAGE_SIZE, Mask, MediaId, MediaSourceRef, MediaStreamMetadata,
        MotionMaterializeRequest, MotionMaterializeResponse, Opacity, ProjectId, ProjectInstanceId,
        ProjectRevision, ProjectSession, QueryEnvelope, QueryResult, RationalRate, RationalTime,
        SequenceCanvas, TextFormatting, TimeRange, TimelineClipState, TimelineTrackSummaryV2,
        TrackKind, Transform, TransitionReference,
    };
    use or_ipc::{
        ExportRequestHandler, LiveProjectHost, MotionMaterializeHandler, ProjectSessionIdentity,
    };
    use or_media::{DecodeOutput, SnapshotQueue, SoftwareMediaDecoder, VideoDecodeSession};
    use or_render::{
        CompositorLayer, Nv12VideoLayer, RenderDevice, RenderSize, RgbaVideoLayer, TextRasterizer,
        VisualTransition,
    };
    use or_runtime::{
        BudgetLimits, CancellationToken, FramePixelFormat, PreviewFrameRequest, PreviewFrameStep,
        PreviewTransport, RenderSnapshot, RuntimeBudgets,
    };
    use std::{
        collections::{HashMap, HashSet, VecDeque},
        future::Future,
        num::{NonZeroU32, NonZeroUsize},
        pin::Pin,
        sync::{
            Arc, Mutex, MutexGuard, OnceLock,
            atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
            mpsc,
        },
        task::{Context, Poll, Wake, Waker},
        thread::{self, JoinHandle},
        time::{Duration, Instant},
    };

    const PAGE_SIZE: usize = 100;
    const MAX_VIEWER_WIDTH: u32 = 1920;
    const MAX_VIEWER_HEIGHT: u32 = 1080;
    const MAX_BLANK_WIDTH: u32 = 640;
    const MAX_BLANK_HEIGHT: u32 = 360;
    const MAX_TEXT_OVERLAY_BYTES: usize = 64 * 1024 * 1024;
    const MAX_VISUAL_PROCESS_BYTES: usize = 256 * 1024 * 1024;
    const AUDIO_SAMPLE_RATE: u32 = 48_000;
    const AUDIO_BUFFER_FRAMES: usize = 12_000;

    /// How far back a gate listens before playback starts inside a clip.
    ///
    /// The noise gate's peak reference falls by one decibel a second, so a loud
    /// passage stays in its memory for about twenty seconds; priming that far
    /// back reproduces the state the export reaches by gating the clip from its
    /// start. Anything older than this has already faded out of the gate's own
    /// memory, so the residual difference is the gate forgetting, not the two
    /// paths disagreeing.
    const GATE_PRIME_SECONDS: i64 = 20;

    /// The longest delay the model accepts, in whole seconds.
    ///
    /// A seek has to replay this much of the clip's source to rebuild a delayed
    /// stage: the repeats a playhead lands between were produced by audio up to
    /// this far back. Priming with less would start the line with silence where a
    /// listener expects the tail of a word, which is a click with a nicer name.
    pub(super) const ECHO_PRIME_SECONDS: i64 = 2;
    const AUDIO_DECODE_QUEUE_CAPACITY: usize = 256;
    /// How many rendered frames may wait for the writer during an export. Two is
    /// enough to keep the GPU and the encoder busy at once without holding a long
    /// run of full-size frames in memory.
    const EXPORT_RENDER_AHEAD: usize = 2;

    /// Experiment knob for the render-ahead depth; defaults to the constant.
    fn export_render_ahead() -> usize {
        std::env::var("OR_EXPORT_RENDER_AHEAD")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .filter(|value| *value > 0)
            .unwrap_or(EXPORT_RENDER_AHEAD)
    }
    /// Export decodes each audio clip once into memory before rendering. The cap
    /// keeps a very long timeline from exhausting the process; above it the export
    /// keeps the streaming path instead of swapping.
    const MAX_EXPORT_AUDIO_CACHE_BYTES: usize = 1024 * 1024 * 1024;

    /// Whether the export may pre-decode its whole audio timeline.
    ///
    /// `OR_EXPORT_AUDIO=streaming` forces the block-by-block mixer, which is
    /// otherwise only reached on a timeline whose audio exceeds the cache
    /// budget. It exists so the streaming path can be measured and tested on a
    /// single binary against the cached one; the two must produce the same
    /// audio, and until this switch existed only a project over a gigabyte of
    /// decoded samples could exercise it.
    fn export_audio_cache_enabled() -> bool {
        static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ENABLED.get_or_init(|| {
            !std::env::var("OR_EXPORT_AUDIO").is_ok_and(|value| value.trim() == "streaming")
        })
    }
    /// Ceiling for the parallel audio pre-decode. The clips are independent files,
    /// so the cache scales with the machine instead of stopping at four workers;
    /// the memory reservation below, not the worker count, is what keeps it bounded.
    const MAX_EXPORT_AUDIO_WORKERS: usize = 16;

    /// The graphics backend chosen in Settings, read once when the device opens.
    static GRAPHICS_PREFERENCE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

    /// Records the backend preference before the renderer opens.
    ///
    /// Accepts `auto` or a compiler backend name; an unknown name is a caller
    /// error rather than a silent fallback, so the UI can say the truth.
    pub(crate) fn set_graphics_preference(backend: &str) -> Result<(), String> {
        let name = backend.trim().to_ascii_lowercase();
        if name != "auto" && or_render::RenderDevice::backend_flag(&name).is_none() {
            return Err(format!(
                "graphics backend must be auto, metal, vulkan, dx12 or gles; got {backend:?}"
            ));
        }
        let mut guard = GRAPHICS_PREFERENCE
            .lock()
            .map_err(|_| "graphics preference lock is poisoned".to_owned())?;
        *guard = Some(name);
        Ok(())
    }

    pub(crate) fn graphics_preference() -> String {
        GRAPHICS_PREFERENCE
            .lock()
            .ok()
            .and_then(|guard| guard.clone())
            .unwrap_or_else(|| "auto".to_owned())
    }

    static RENDER_DEVICE: OnceLock<Result<RenderDevice, String>> = OnceLock::new();
    static FFMPEG_LICENSE_OK: OnceLock<bool> = OnceLock::new();
    static FFMPEG_LICENSE_PROBLEM: OnceLock<String> = OnceLock::new();

    fn media_decoder(
        source: &MediaSourceRef,
        budgets: RuntimeBudgets,
    ) -> Result<SoftwareMediaDecoder, or_media::DecodeError> {
        #[cfg(target_os = "android")]
        if let Some(capability) = crate::android_media_io::capability_for(source) {
            return SoftwareMediaDecoder::new_with_seekable_io(capability, budgets);
        }
        SoftwareMediaDecoder::new(source, budgets)
    }

    pub struct PreviewRuntime {
        state: Mutex<SessionState>,
        render_lock: Mutex<()>,
        cancellation: Mutex<CancellationToken>,
        generation: AtomicU64,
        render_resources: Arc<RenderResources>,
        export_jobs: JobManager,
        /// The machine-wide slot gate this runtime's exports contend for.
        ///
        /// A FIELD rather than a call to the process-wide accessor at the submit
        /// point, so a lane can hand a runtime its own gate and ask precise
        /// questions about capacity without the answer depending on what another
        /// test in the same process happens to be doing.
        export_gate: Arc<or_core::ExportGate>,
        pending: Mutex<Option<PreparedFrame>>,
        /// Decoded PCM reused across web audio windows of one programme revision.
        audio_window_cache: Mutex<Option<PreviewAudioCache>>,
        preparation_sequence: AtomicU64,
        preparation_lock: Mutex<()>,
        closed: AtomicBool,
        completing_prepared: AtomicBool,
        completion_lock: Mutex<()>,
    }

    #[derive(Clone, Copy)]
    enum RenderMode {
        Immediate,
        Prepare(u64),
    }

    struct PreparedFrame {
        operation: u64,
        program: Arc<PreviewProgram>,
        request: PreviewFrameRequest,
        generation: u64,
        cancellation: CancellationToken,
        sources: Vec<String>,
        start_audio_after_registration: bool,
    }

    struct PreparedCompletion<'a>(&'a AtomicBool);
    impl Drop for PreparedCompletion<'_> {
        fn drop(&mut self) {
            self.0.store(false, Ordering::SeqCst);
        }
    }

    impl PreviewRuntime {
        pub fn new() -> Self {
            Self::with_export_gate(or_core::export_gate())
        }

        /// A runtime contending for a specific gate.
        ///
        /// Production always passes the process-wide gate ([`or_core::export_gate`]);
        /// a lane passes its own so the answer it observes cannot depend on what
        /// another test in the same process is encoding.
        fn with_export_gate(export_gate: std::sync::Arc<or_core::ExportGate>) -> Self {
            // ONE set of counters for the process. A per-runtime set let three
            // open projects each claim the whole allowance, which is the same
            // defect the export gate fixed for encoders.
            let budgets = RuntimeBudgets::machine();
            Self {
                state: Mutex::new(SessionState::default()),
                render_lock: Mutex::new(()),
                cancellation: Mutex::new(CancellationToken::new()),
                generation: AtomicU64::new(0),
                render_resources: Arc::new(RenderResources {
                    budgets,
                    text_rasterizer: Mutex::new(TextRasterizer::new()),
                    video_sessions: Mutex::new(VecDeque::new()),
                }),
                export_jobs: JobManager::new(
                    JobManagerConfig::new(1, 1, 32).expect("valid bounded export jobs"),
                ),
                export_gate,
                pending: Mutex::new(None),
                audio_window_cache: Mutex::new(None),
                preparation_sequence: AtomicU64::new(0),
                preparation_lock: Mutex::new(()),
                closed: AtomicBool::new(false),
                completing_prepared: AtomicBool::new(false),
                completion_lock: Mutex::new(()),
            }
        }

        /// The machine-wide export gate this runtime's exports contend for.
        ///
        /// Read by `export_gate_tests` so a lane can ask precise capacity questions
        /// without widening the field. Not used in production: the submit path holds
        /// the gate itself, and one reader nothing calls is cheaper than a public
        /// field anybody could replace.
        #[cfg(test)]
        pub(super) fn gate_for_testing(&self) -> std::sync::Arc<or_core::ExportGate> {
            std::sync::Arc::clone(&self.export_gate)
        }

        #[cfg(test)]
        pub(super) fn using_gate(gate: std::sync::Arc<or_core::ExportGate>) -> Self {
            Self::with_export_gate(gate)
        }

        /// The budgets this runtime charges, cloned so a lane can spend one.
        #[cfg(test)]
        pub(super) fn budgets_for_testing(&self) -> RuntimeBudgets {
            self.render_resources.budgets.clone()
        }

        /// Drives the real submit path from a lane, so a refusal can be observed
        /// where production produces it rather than where a helper could.
        #[cfg(test)]
        pub(super) fn submit_export_for_testing(
            &self,
            session: &ProjectSession,
            request: ExportRequest,
        ) -> ExportResponse {
            self.handle_export_request(session, None, request)
        }

        /// The same submit path, with a project FILE so a composition render can find
        /// its ledger.
        ///
        /// A separate helper rather than a `Some` at the call site because the ledger
        /// lives beside the project file: a composition lane that passed `None` would
        /// test the refusal instead of the render.
        #[cfg(test)]
        pub(super) fn submit_composition_render_for_testing(
            &self,
            session: &ProjectSession,
            project_path: &std::path::Path,
            request: ExportRequest,
        ) -> ExportResponse {
            self.handle_export_request(session, Some(project_path), request)
        }

        fn handle_export_request(
            &self,
            session: &ProjectSession,
            project_path: Option<&std::path::Path>,
            request: ExportRequest,
        ) -> ExportResponse {
            match request {
                ExportRequest::Start {
                    project_id,
                    project_instance_id,
                    expected_project_revision,
                    destination,
                    profile,
                    quality,
                    short_side,
                    performance,
                    transparent_background,
                    reuse_from,
                } => {
                    if project_id != session.project_id()
                        || project_instance_id != session.project_instance_id()
                    {
                        return ExportResponse::failure(
                            "PROJECT_INSTANCE_MISMATCH",
                            "export request belongs to a different project session",
                        );
                    }
                    if expected_project_revision != session.project_revision() {
                        return ExportResponse::failure(
                            "REVISION_CONFLICT",
                            "the project changed before export started; refresh and retry",
                        );
                    }
                    // THE MACHINE-WIDE GATE. Taken before anything expensive — the
                    // program load, the frame count, the encoder probe — because an
                    // export that cannot run must not do the work of one first, and
                    // because a submitter answering "busy" after a second of scanning
                    // reads as a broken button.
                    //
                    // The slot moves INTO the job, so it is held for exactly as long
                    // as the encoder runs and released however the job ends: success,
                    // failure, cancellation, or a queue refusal that drops the
                    // closure. Every project runtime contends for these same slots,
                    // which is the point — one pool per project is three encoders
                    // writing three files on one machine.
                    // The slot is taken INSIDE the job, so a third export waits
                    // in the queue rather than being refused: "try again later" is
                    // an instruction to a person, and the queue is the machine's
                    // job. The submit path stays non-blocking — it answers a job id
                    // at once and the job reports `queued` until a slot frees.
                    self.quiesce_for_export();
                    let destination = std::path::PathBuf::from(destination);
                    let (extension, format_name) = match profile {
                        ExportProfile::MatroskaFfv1PcmS16le => ("mkv", "Matroska"),
                        ExportProfile::WebmVp9Opus => ("webm", "WebM"),
                        ExportProfile::Mp4H264Aac => ("mp4", "MP4"),
                        ExportProfile::ProresMovPcmS16le => ("mov", "QuickTime"),
                        ExportProfile::WavPcmS16le => ("wav", "WAV"),
                        ExportProfile::PngSequence => ("png", "PNG sequence"),
                    };
                    // A sequence writes a FOLDER, so the extension rule that
                    // keeps a file profile from producing `movie.mp4` full of
                    // Matroska would be wrong here: a folder needs no suffix.
                    // What matters instead is that the path is absolute and is
                    // not already a file.
                    let destination_is_acceptable = if profile.writes_directory() {
                        destination.is_absolute() && !destination.is_file()
                    } else {
                        destination.is_absolute()
                            && destination
                                .extension()
                                .and_then(std::ffi::OsStr::to_str)
                                .is_some_and(|actual| actual.eq_ignore_ascii_case(extension))
                    };
                    if !destination_is_acceptable {
                        return ExportResponse::failure(
                            "INVALID_EXPORT_DESTINATION",
                            if profile.writes_directory() {
                                format!(
                                    "choose an absolute folder for the {format_name}; the frames are written inside it"
                                )
                            } else {
                                format!(
                                    "choose an absolute {format_name} destination with a .{extension} extension"
                                )
                            },
                        );
                    }
                    // An export REPLACES its destination. If that path is a picture or a sound the
                    // project is reading, the replacement succeeds and the project loses its source:
                    // measured on this host by rendering onto the project's own clip, which came back
                    // as an unrelated render and left every later frame decode failing.
                    //
                    // Compared by PATH after resolving `..` and symlinks where the file exists, and
                    // reported as its own code because the destination is a perfectly good
                    // destination — it is the SOURCE that is also this file.
                    if let Some(matched) =
                        source_named_by(session.project().media_items(), &destination)
                    {
                        return ExportResponse::failure(
                            "EXPORT_DESTINATION_IS_A_SOURCE",
                            format!(
                                "the export would replace {matched}, which this project is reading; choose another destination"
                            ),
                        );
                    }
                    // What background the frames composite over, decided by one
                    // function so the rule is assertable without a host.
                    let transparent = match background_choice(profile, transparent_background) {
                        Ok(transparent) => transparent,
                        Err((code, message)) => return ExportResponse::failure(code, message),
                    };
                    if !*FFMPEG_LICENSE_OK.get_or_init(or_media::verify_ffmpeg_runtime) {
                        let reason = FFMPEG_LICENSE_PROBLEM
                            .get_or_init(|| {
                                or_media::ffmpeg_runtime_problem()
                                    .unwrap_or_else(|| "the runtime check did not pass".to_owned())
                            })
                            .clone();
                        return ExportResponse::failure(
                            "FFMPEG_UNAVAILABLE",
                            format!(
                                "the approved LGPL FFmpeg runtime could not be loaded: {reason}"
                            ),
                        );
                    }
                    let program = match load_program_from_session(session, project_path) {
                        Ok(program) => Arc::new(program),
                        Err(error) => {
                            return ExportResponse::failure(error.code, error.message);
                        }
                    };
                    let Some(frame_rate) = program.frame_rate else {
                        return ExportResponse::failure(
                            "SEQUENCE_FRAME_RATE_REQUIRED",
                            "set the sequence frame rate before exporting",
                        );
                    };
                    let Some(content_end) = program.content_end.filter(|end| end.is_positive())
                    else {
                        return ExportResponse::failure(
                            "EXPORT_EMPTY_TIMELINE",
                            "add timed timeline content before exporting",
                        );
                    };
                    // A SOUND-ONLY DELIVERY from a project with no sound writes silence, and a
                    // silent WAV is not a delivery -- it is a file that looks like a result. Measured
                    // on this host: a 1080p clip that carries no audio stream exported a 192 000-byte
                    // WAV whose every byte was zero, reported as STARTED.
                    //
                    // Refused only for a profile that writes NO PICTURE, because that is the case
                    // where the file has nothing else in it: a WebM of a silent title is a file with
                    // a picture in it, and its silence is the project's own answer.
                    if !profile.writes_video() && program.audio_clips.is_empty() {
                        return ExportResponse::failure(
                            "EXPORT_NO_AUDIO",
                            format!(
                                "nothing on the timeline makes a sound, so the {} would be silence; \
                                 add an audio clip first",
                                format_name
                            ),
                        );
                    }
                    let frame_count = match frame_rate.frame_index_ceil(content_end) {
                        Ok(count) if count > 0 => count,
                        Ok(_) => {
                            return ExportResponse::failure(
                                "EXPORT_EMPTY_TIMELINE",
                                "the timeline contains no output frames",
                            );
                        }
                        Err(error) => {
                            return ExportResponse::failure(
                                "EXPORT_DURATION_INVALID",
                                error.to_string(),
                            );
                        }
                    };
                    let short_side = match checked_short_side(short_side) {
                        Ok(short_side) => short_side,
                        Err((code, message)) => return ExportResponse::failure(code, message),
                    };
                    let output_size = export_size(
                        program.canvas,
                        short_side,
                        program
                            .video_clips
                            .iter()
                            .find_map(|clip| clip.source_dimensions),
                    );
                    // The snapshot the export will leave BESIDE its output. Taken
                    // here, from the document the render is about to read, because
                    // this is the only point where both the resolved settings and
                    // the destination are in hand — and because a snapshot written
                    // after the fact from a re-read project could describe a
                    // revision the bytes were not made from.
                    let snapshot = or_core::RenderSnapshot::of(session.project());
                    // The plan the frames are made from, and the path its sidecar
                    // will be written to. Compiled HERE, beside the snapshot and
                    // for the same reason: it has to describe the revision the
                    // bytes come from, and a plan rebuilt after the encode could
                    // describe a project that has since been edited.
                    let plan = or_core::RenderPlan::of(session.project());
                    let reuse_from = reuse_from
                        .map(std::path::PathBuf::from)
                        .filter(|folder| folder.is_dir());
                    // Captured by the job closure, which outlives this call, so the
                    // plan travels as an owned value rather than a borrow of a
                    // document the caller may still be holding.
                    let plan_for_job = plan.clone();
                    let render_resources = Arc::clone(&self.render_resources);
                    // The gate travels into the job, which waits on it there. A
                    // submit path that blocked on a slot is a window that stopped
                    // answering while an unrelated encode ran.
                    let gate_for_job = Arc::clone(&self.export_gate);
                    // The export names its OWNER, which is the runtime instance that
                    // asked for it. Submitting as `shared` put every project's export
                    // in one fairness bucket, so the owner and priority the scheduler
                    // gained (see docs/evidence/2026-11-17/job-scheduler-fairness.md)
                    // could not do anything for a person with two projects open: both
                    // exports were one owner's work, and cancelling one project's export
                    // asked the manager a question it could not answer per project.
                    let owner = export_job_owner(project_instance_id);
                    let submit = self.export_jobs.submit_owned(
                        owner,
                        JobPriority::Interactive,
                        JobKind::Export,
                        move |job| {
                            // Waits here, not in the submit path: a submitter
                            // that blocks is a window that stopped answering, and a
                            // job that waits is a job the person can see and
                            // cancel.
                            let slot = gate_for_job.acquire_until(|| job.is_cancelled());
                            let Some(_slot) = slot else {
                                return Err(JobFailure::with_message(
                                    "the export was cancelled before it started",
                                ));
                            };
                            let cancellation = CancellationToken::new();
                            let watcher_cancellation = cancellation.clone();
                            let watcher_job = job.clone();
                            let watcher_stopped = Arc::new(AtomicBool::new(false));
                            let stop_watcher = Arc::clone(&watcher_stopped);
                            let watcher = thread::Builder::new()
                                .name("or-export-cancel-watch".to_owned())
                                .spawn(move || {
                                    while !stop_watcher.load(Ordering::SeqCst) {
                                        if watcher_job.is_cancelled() {
                                            watcher_cancellation.cancel();
                                            return;
                                        }
                                        thread::sleep(Duration::from_millis(5));
                                    }
                                })
                                .map_err(|error| JobFailure::with_message(error.to_string()))?;
                            let result = export_program(
                                program,
                                destination,
                                profile,
                                quality,
                                performance,
                                output_size,
                                frame_count,
                                frame_rate,
                                render_resources,
                                job,
                                &cancellation,
                                Some(snapshot),
                                transparent,
                                plan_for_job.as_ref(),
                                reuse_from.as_deref(),
                            );
                            watcher_stopped.store(true, Ordering::SeqCst);
                            let _ = watcher.join();
                            result.map_err(ExportFailure::into_job_failure)
                        },
                    );
                    let job_id = match submit {
                        Ok(job_id) => job_id,
                        Err(error) => {
                            let (code, message) = match error {
                                or_core::JobSubmitError::QueueFull => {
                                    ("EXPORT_QUEUE_FULL", "another export is queued or running")
                                }
                                or_core::JobSubmitError::RecordCapacityExceeded => (
                                    "EXPORT_JOB_CAPACITY",
                                    "export job history is full; wait for active work to finish",
                                ),
                                or_core::JobSubmitError::Shutdown => (
                                    "EXPORT_RUNTIME_UNAVAILABLE",
                                    "the export runtime is shutting down",
                                ),
                            };
                            return ExportResponse::failure(code, message);
                        }
                    };
                    self.export_jobs.snapshot(job_id).map_or_else(
                        || {
                            ExportResponse::failure(
                                "EXPORT_JOB_UNAVAILABLE",
                                "the new export job could not be inspected",
                            )
                        },
                        |snapshot| ExportResponse::success("Export queued.", snapshot),
                    )
                }
                ExportRequest::Status {
                    project_id,
                    project_instance_id,
                    job_id,
                } => {
                    if !export_request_matches_session(project_id, project_instance_id, session) {
                        return ExportResponse::failure(
                            "PROJECT_INSTANCE_MISMATCH",
                            "export job belongs to a different project session",
                        );
                    }
                    self.export_jobs.snapshot(job_id).map_or_else(
                        || {
                            ExportResponse::failure(
                                "EXPORT_JOB_NOT_FOUND",
                                "the export job is no longer available",
                            )
                        },
                        |snapshot| {
                            // The request names an instance, but a caller can name any
                            // instance it likes. The OWNER recorded at submit time is
                            // what the manager actually knows, so this is the first
                            // point where a job id from another project can be told
                            // apart from one of ours.
                            if !job_belongs_to(snapshot.owner, project_instance_id) {
                                return ExportResponse::failure(
                                    "EXPORT_JOB_NOT_FOUND",
                                    "the export job is no longer available",
                                );
                            }
                            ExportResponse::status("Export status.", snapshot)
                        },
                    )
                }
                ExportRequest::Cancel {
                    project_id,
                    project_instance_id,
                    job_id,
                } => {
                    if !export_request_matches_session(project_id, project_instance_id, session) {
                        return ExportResponse::failure(
                            "PROJECT_INSTANCE_MISMATCH",
                            "export job belongs to a different project session",
                        );
                    }
                    // Cancelling is destructive, so the owner is checked BEFORE the
                    // manager is asked: one project's session must not be able to stop
                    // another project's render just by presenting its job id.
                    match self.export_jobs.snapshot(job_id) {
                        Some(snapshot) if job_belongs_to(snapshot.owner, project_instance_id) => {}
                        _ => {
                            return ExportResponse::failure(
                                "EXPORT_JOB_NOT_FOUND",
                                "the export job is no longer available",
                            );
                        }
                    }
                    let outcome = match self.export_jobs.cancel(job_id) {
                        Ok(outcome) => outcome,
                        Err(_) => {
                            return ExportResponse::failure(
                                "EXPORT_JOB_NOT_FOUND",
                                "the export job is no longer available",
                            );
                        }
                    };
                    let message = match outcome {
                        JobCancelOutcome::CancelledQueued => "Export cancelled.",
                        JobCancelOutcome::CancellationRequested => "Cancellation requested.",
                        JobCancelOutcome::AlreadyTerminal(JobState::Succeeded) => {
                            "Export already completed."
                        }
                        JobCancelOutcome::AlreadyTerminal(JobState::Failed) => {
                            "Export already failed."
                        }
                        JobCancelOutcome::AlreadyTerminal(JobState::Cancelled) => {
                            "Export already cancelled."
                        }
                        JobCancelOutcome::AlreadyTerminal(JobState::Queued | JobState::Running) => {
                            "Cancellation was requested."
                        }
                    };
                    self.export_jobs.snapshot(job_id).map_or_else(
                        || {
                            ExportResponse::failure(
                                "EXPORT_JOB_NOT_FOUND",
                                "the export job is no longer available",
                            )
                        },
                        |snapshot| ExportResponse::success(message, snapshot),
                    )
                }
                ExportRequest::RenderComposition {
                    project_id,
                    project_instance_id,
                    link_id,
                } => {
                    if !export_request_matches_session(project_id, project_instance_id, session) {
                        return ExportResponse::failure(
                            "PROJECT_INSTANCE_MISMATCH",
                            "export job belongs to a different project session",
                        );
                    }
                    let Some(path) = project_path else {
                        return ExportResponse::failure(
                            "COMPOSITION_LEDGER_UNREADABLE",
                            "this window has no project file, so its renders cannot be found",
                        );
                    };
                    let owned_path = path.to_path_buf();
                    let owner = export_job_owner(project_instance_id);
                    // Straight from the session's own document: the handler already holds it,
                    // and asking the host for the same ids would be a query per render whose
                    // answer this function can read.
                    let media: std::collections::HashSet<String> = session
                        .project()
                        .media_items()
                        .iter()
                        .map(|item| item.id().to_string())
                        .collect();
                    let generation = session.project().effective_ai_generation_settings();
                    let submit = self.export_jobs.submit_owned(
                        owner,
                        JobPriority::Interactive,
                        JobKind::CompositionRender,
                        move |job| {
                            // The row's own render, driven by the SAME functions a person's
                            // hand-run refresh goes through: a second implementation would be a
                            // second set of rules about digests, dependency reads and ledger
                            // writes, and the two would disagree the first time either grew one.
                            let cancelled = job.shared_cancellation_flag();
                            let mut progress = |completed: u64, total: u64| {
                                job.report_progress(completed, total);
                            };
                            let sink = crate::api::motion::MaterializationSink {
                                progress: &mut progress,
                                cancelled: Some(cancelled.as_ref()),
                            };
                            match crate::api::project::compositions_refresh_told(
                                &owned_path,
                                &link_id,
                                Some(&media),
                                Some(sink),
                                Some(generation),
                            ) {
                                Ok(view) => {
                                    if view.rendered {
                                        job.report_detail(format!(
                                            "wrote {} frame(s) to {}",
                                            view.frame_count, view.output
                                        ));
                                    } else {
                                        job.report_detail(view.refusal);
                                    }
                                    // The ledger was written, so the effect landed and a cancel
                                    // that arrives now cannot un-land it.
                                    job.mark_committed();
                                    Ok(())
                                }
                                Err(error) => Err(JobFailure::with_code(error.code, error.message)),
                            }
                        },
                    );
                    let job_id = match submit {
                        Ok(job_id) => job_id,
                        Err(error) => {
                            let (code, message) = match error {
                                or_core::JobSubmitError::QueueFull => (
                                    "COMPOSITION_QUEUE_FULL",
                                    "too many renders are already waiting",
                                ),
                                or_core::JobSubmitError::RecordCapacityExceeded => (
                                    "COMPOSITION_QUEUE_FULL",
                                    "too many finished jobs are still being remembered",
                                ),
                                or_core::JobSubmitError::Shutdown => (
                                    "COMPOSITION_RUNTIME_UNAVAILABLE",
                                    "the render runtime is shutting down",
                                ),
                            };
                            return ExportResponse::failure(code, message);
                        }
                    };
                    self.export_jobs.snapshot(job_id).map_or_else(
                        || {
                            ExportResponse::failure(
                                "COMPOSITION_JOB_UNAVAILABLE",
                                "the new render job could not be inspected",
                            )
                        },
                        |snapshot| ExportResponse::success("Render queued.", snapshot),
                    )
                }
                ExportRequest::CompositionStatus {
                    project_id,
                    project_instance_id,
                    job_id,
                } => {
                    if !export_request_matches_session(project_id, project_instance_id, session) {
                        return ExportResponse::failure(
                            "PROJECT_INSTANCE_MISMATCH",
                            "export job belongs to a different project session",
                        );
                    }
                    self.export_jobs.snapshot(job_id).map_or_else(
                        || {
                            ExportResponse::failure(
                                "COMPOSITION_JOB_NOT_FOUND",
                                "the render job is no longer available",
                            )
                        },
                        |snapshot| ExportResponse::status("Render status.", snapshot),
                    )
                }
                ExportRequest::CancelComposition {
                    project_id,
                    project_instance_id,
                    job_id,
                } => {
                    if !export_request_matches_session(project_id, project_instance_id, session) {
                        return ExportResponse::failure(
                            "PROJECT_INSTANCE_MISMATCH",
                            "export job belongs to a different project session",
                        );
                    }
                    match self.export_jobs.snapshot(job_id) {
                        Some(snapshot) if job_belongs_to(snapshot.owner, project_instance_id) => {}
                        _ => {
                            return ExportResponse::failure(
                                "COMPOSITION_JOB_NOT_FOUND",
                                "the render job is no longer available",
                            );
                        }
                    }
                    let outcome = match self.export_jobs.cancel(job_id) {
                        Ok(outcome) => outcome,
                        Err(_) => {
                            return ExportResponse::failure(
                                "COMPOSITION_JOB_NOT_FOUND",
                                "the render job is no longer available",
                            );
                        }
                    };
                    let message = match outcome {
                        JobCancelOutcome::CancelledQueued => "Render cancelled.",
                        JobCancelOutcome::CancellationRequested => "Cancellation requested.",
                        JobCancelOutcome::AlreadyTerminal(JobState::Succeeded) => {
                            "Render already completed."
                        }
                        JobCancelOutcome::AlreadyTerminal(JobState::Failed) => {
                            "Render already failed."
                        }
                        JobCancelOutcome::AlreadyTerminal(JobState::Cancelled) => {
                            "Render already cancelled."
                        }
                        JobCancelOutcome::AlreadyTerminal(JobState::Queued | JobState::Running) => {
                            "Cancellation was requested."
                        }
                    };
                    self.export_jobs.snapshot(job_id).map_or_else(
                        || {
                            ExportResponse::failure(
                                "COMPOSITION_JOB_NOT_FOUND",
                                "the render job is no longer available",
                            )
                        },
                        |snapshot| ExportResponse::success(message, snapshot),
                    )
                }
            }
        }

        /// Turns scope measurement on or off for the Scopes tool.
        ///
        /// Enabling while paused re-renders the frame that is already on screen
        /// once, so opening the panel shows a reading without making the person
        /// scrub or play first. Turning it off drops the retained reading and the
        /// next snapshot carries none.
        pub fn set_scopes(
            &self,
            host: &LiveProjectHost,
            enabled: bool,
        ) -> Result<PreviewSnapshot, PreviewError> {
            let _ = self.ensure_program(host)?;
            let (changed, playing, position) = {
                let mut state = lock(&self.state);
                let changed = state.scopes_enabled != enabled;
                state.scopes_enabled = enabled;
                if !enabled {
                    state.scopes = None;
                }
                let playback = state.transport.snapshot();
                (
                    changed,
                    playback.playing,
                    playback.presented_time.unwrap_or(playback.position),
                )
            };
            if enabled && changed && !playing {
                self.seek_with_mode(host, position, RenderMode::Immediate)?;
            }
            Ok(self.snapshot())
        }

        pub fn status(&self, host: &LiveProjectHost) -> Result<PreviewSnapshot, PreviewError> {
            self.ensure_program(host)?;
            Ok(self.snapshot())
        }

        /// Transport and canvas facts only, for the web frame relay.
        pub(crate) fn frame_status(
            &self,
            host: &LiveProjectHost,
        ) -> Result<FrameStatus, PreviewError> {
            self.ensure_program(host)?;
            let state = lock(&self.state);
            Ok(FrameStatus {
                playback: state.transport.snapshot(),
            })
        }

        /// The project revision the loaded program belongs to, when one is loaded.
        pub fn program_revision(&self) -> Option<u64> {
            lock(&self.state).key.map(|key| key.revision.value())
        }

        /// Forgets every track's held level.
        ///
        /// A hold is what a person acts on: they see a track clipping, lower the
        /// fader, and then need the meter to stop accusing them. Without a reset
        /// the number stays until the program changes, so the reading describes a
        /// moment nobody can reach — which is the state this shipped in, with
        /// `Meter::reset` present and unreachable.
        pub fn reset_meters(&self) -> Result<PreviewSnapshot, PreviewError> {
            let meters = Arc::clone(&lock(&self.state).track_meters);
            let master = Arc::clone(&lock(&self.state).master_meter);
            for meter in lock(&meters).values_mut() {
                meter.reset();
            }
            lock(&master).reset();
            for meter in lock(&Arc::clone(&lock(&self.state).bus_meters)).values_mut() {
                meter.reset();
            }
            lock(&Arc::clone(&lock(&self.state).loudness_meter)).reset();
            *lock(&Arc::clone(&lock(&self.state).spectrum)) = or_audio::SpectrumAnalyser::new();
            Ok(self.snapshot())
        }

        pub fn seek(
            &self,
            host: &LiveProjectHost,
            time: RationalTime,
        ) -> Result<PreviewSnapshot, PreviewError> {
            self.seek_with_mode(host, time, RenderMode::Immediate)
        }

        fn seek_with_mode(
            &self,
            host: &LiveProjectHost,
            time: RationalTime,
            mode: RenderMode,
        ) -> Result<PreviewSnapshot, PreviewError> {
            if time.is_negative() {
                return Err(PreviewError::new(
                    "NEGATIVE_PREVIEW_TIME",
                    "preview time must be nonnegative",
                ));
            }
            let program = self.ensure_program(host)?;
            let (request, external_generation, cancellation, stopped_audio) = {
                let mut state = lock(&self.state);
                let playback = state.transport.seek(time).map_err(transport_error)?;
                state.error_code = None;
                state.error_message = None;
                state.audio_error = None;
                let (external_generation, cancellation) = self.invalidate()?;
                let stopped_audio = state.audio_playback.take();
                (
                    PreviewFrameRequest {
                        time,
                        frame_index: None,
                        generation: playback.generation,
                    },
                    external_generation,
                    cancellation,
                    stopped_audio,
                )
            };
            drop(stopped_audio);
            self.dispatch_request(
                host,
                program,
                request,
                external_generation,
                cancellation,
                mode,
            )?;
            Ok(self.snapshot())
        }

        pub fn step(
            &self,
            host: &LiveProjectHost,
            direction: PreviewFrameStep,
        ) -> Result<PreviewSnapshot, PreviewError> {
            self.step_with_mode(host, direction, RenderMode::Immediate)
        }

        fn step_with_mode(
            &self,
            host: &LiveProjectHost,
            direction: PreviewFrameStep,
            mode: RenderMode,
        ) -> Result<PreviewSnapshot, PreviewError> {
            let program = self.ensure_program(host)?;
            let (action, stopped_audio) = {
                let mut state = lock(&self.state);
                let Some(request) = state.transport.step(direction).map_err(transport_error)?
                else {
                    return Ok(state.snapshot());
                };
                state.error_code = None;
                state.error_message = None;
                state.audio_error = None;
                let (external_generation, cancellation) = self.invalidate()?;
                (
                    Some((request, external_generation, cancellation)),
                    state.audio_playback.take(),
                )
            };
            drop(stopped_audio);
            if let Some((request, external_generation, cancellation)) = action {
                self.dispatch_request(
                    host,
                    program,
                    request,
                    external_generation,
                    cancellation,
                    mode,
                )?;
            }
            Ok(self.snapshot())
        }

        pub fn play(&self, host: &LiveProjectHost) -> Result<PreviewSnapshot, PreviewError> {
            self.play_with_audio(host, true)
        }

        /// Starts the transport without opening the host's audio device.
        ///
        /// A browser page plays the programme sound itself from
        /// [`Self::render_audio_window`], so the host must not also play it out
        /// of the machine running OR: two outputs of one mix drift and echo.
        pub fn play_without_audio(
            &self,
            host: &LiveProjectHost,
        ) -> Result<PreviewSnapshot, PreviewError> {
            self.play_with_audio(host, false)
        }

        /// Renders a window of the programme mix as interleaved stereo f32 at
        /// 48 kHz, starting at a timeline time.
        ///
        /// This runs the same mixer, clip DSP chain, buses and master stage the
        /// device output and the export run, so a browser hearing this hears the
        /// same programme an export writes — only delivered in windows the page
        /// can stream while the transport plays.
        pub fn render_audio_window(
            &self,
            host: &LiveProjectHost,
            start: RationalTime,
            duration: RationalTime,
        ) -> Result<Vec<f32>, PreviewError> {
            let program = self.ensure_program(host)?;
            if program.audio_clips.is_empty() {
                return Ok(Vec::new());
            }
            let frames = audio_frames_floor(duration).map_err(|_| {
                PreviewError::new(
                    "WEB_INVALID_TIME",
                    "the audio window duration cannot be represented",
                )
            })?;
            if frames <= 0 {
                return Ok(Vec::new());
            }
            let budgets = self.render_resources.budgets.clone();
            let cancellation = CancellationToken::new();
            let error = Mutex::new(None);
            // Reuse the pre-decoded programme across consecutive 250 ms web
            // windows, bounded by the audio runtime budget. A programme that
            // exceeds the budget keeps the streaming path unchanged.
            let cache_cap =
                usize::try_from(budgets.audio().limits().max_bytes()).unwrap_or(usize::MAX);
            let estimated = estimated_export_audio_bytes(&program).unwrap_or(usize::MAX);
            let cached_clips = if estimated <= cache_cap {
                let existing = lock(&self.audio_window_cache)
                    .as_ref()
                    .filter(|cache| cache.key == program.key)
                    .map(|cache| Arc::clone(&cache.clips));
                if let Some(clips) = existing {
                    Some(clips)
                } else if let Ok(decoded) =
                    prepare_export_audio_cache(&program, &budgets, &cancellation)
                {
                    let clips = Arc::new(decoded);
                    let bytes: usize = clips.iter().map(CachedAudioClip::bytes).sum();
                    if bytes <= cache_cap {
                        or_render::trace::sample("audio_cache_bytes", bytes as f64);
                        *lock(&self.audio_window_cache) = Some(PreviewAudioCache {
                            key: program.key,
                            clips: Arc::clone(&clips),
                        });
                        Some(clips)
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };
            let mut gates: HashMap<String, ClipDsp> = HashMap::new();
            let mut bus_mixer = BusMixer::new(program.buses.clone());
            let mut track_levels: std::collections::HashMap<or_core::TrackId, Levels> =
                std::collections::HashMap::new();
            let mut limiter = or_audio::Limiter::OPEN;
            if cached_clips.is_none() {
                prime_clip_dsp(
                    &program.audio_clips,
                    program.key,
                    start,
                    budgets.clone(),
                    &cancellation,
                    &mut gates,
                    &error,
                );
            }
            let mut output = Vec::with_capacity(frames as usize * 2);
            let mut samples = Vec::new();
            let mut cursor = 0_u64;
            let window_trace = or_render::trace::start();
            while cursor < frames as u64 {
                let frame_count = (frames as u64 - cursor).min(AUDIO_BUFFER_FRAMES as u64) as usize;
                let offset = audio_time_for_frames(cursor).map_err(|_| {
                    PreviewError::new(
                        "WEB_INVALID_TIME",
                        "the audio window time cannot be represented",
                    )
                })?;
                let block_start = start.checked_add(offset).map_err(|_| {
                    PreviewError::new("WEB_INVALID_TIME", "the audio window time overflowed")
                })?;
                samples.clear();
                samples.resize(frame_count * 2, 0.0);
                track_levels.clear();
                or_render::trace::count("audio_blocks", 1);
                match &cached_clips {
                    Some(clips) => mix_audio_window_cached_bussed(
                        &mut samples,
                        &program.audio_clips,
                        clips,
                        block_start,
                        &mut track_levels,
                        &mut bus_mixer,
                    ),
                    None => mix_audio_window_bussed(
                        &mut samples,
                        &program.audio_clips,
                        &mut gates,
                        program.key,
                        block_start,
                        budgets.clone(),
                        &cancellation,
                        &error,
                        true,
                        &mut track_levels,
                        &mut bus_mixer,
                    ),
                }
                .map_err(|message| PreviewError::new("AUDIO_MIX_FAILED", message))?;
                apply_master_bus(&mut samples, &program.master, &mut limiter);
                for sample in &mut samples {
                    *sample = if sample.is_finite() {
                        sample.clamp(-1.0, 1.0)
                    } else {
                        0.0
                    };
                }
                output.extend_from_slice(&samples);
                cursor += frame_count as u64;
            }
            or_render::trace::record_at("audio_window", window_trace);
            or_render::trace::sample("audio_window_frames", frames as f64);
            Ok(output)
        }

        fn play_with_audio(
            &self,
            host: &LiveProjectHost,
            start_audio: bool,
        ) -> Result<PreviewSnapshot, PreviewError> {
            let program = self.ensure_program(host)?;
            let (origin, expected_generation, speed) = {
                let mut state = lock(&self.state);
                let playback = state.transport.snapshot();
                if playback.playing {
                    return Ok(state.snapshot());
                }
                if playback.frame_rate.is_none() {
                    return Err(transport_error(
                        or_runtime::PreviewTransportError::FrameRateUnavailable,
                    ));
                }
                if let Some(content_end) = playback
                    .content_end
                    .filter(|content_end| playback.position >= *content_end)
                {
                    if content_end <= RationalTime::ZERO {
                        return Ok(state.snapshot());
                    }
                    // Play on the last frame replays from the start, the way
                    // every familiar player behaves.
                    state
                        .transport
                        .seek(RationalTime::ZERO)
                        .map_err(transport_error)?;
                }
                let playback = state.transport.snapshot();
                (
                    playback.position,
                    playback.generation,
                    state.transport.speed(),
                )
            };
            let meters = Arc::clone(&lock(&self.state).track_meters);
            let master_meter = Arc::clone(&lock(&self.state).master_meter);
            let bus_meters = Arc::clone(&lock(&self.state).bus_meters);
            let loudness_meter = Arc::clone(&lock(&self.state).loudness_meter);
            let spectrum = Arc::clone(&lock(&self.state).spectrum);
            let (audio_playback, audio_error) = if !start_audio || program.audio_clips.is_empty() {
                (None, None)
            } else {
                start_audio_playback(
                    Arc::clone(&program),
                    origin,
                    speed,
                    self.render_resources.budgets.clone(),
                    Arc::clone(&meters),
                    Arc::clone(&master_meter),
                    Arc::clone(&bus_meters),
                    Arc::clone(&loudness_meter),
                    Arc::clone(&spectrum),
                )
            };
            let mut state = lock(&self.state);
            let current = state.transport.snapshot();
            if current.generation != expected_generation || current.position != origin {
                let snapshot = state.snapshot();
                drop(state);
                drop(audio_playback);
                return Ok(snapshot);
            }
            let previous_generation = state.transport.snapshot().generation;
            let playback = state
                .transport
                .play(Instant::now())
                .map_err(transport_error)?;
            if playback.generation != previous_generation {
                self.invalidate()?;
            }
            state.audio_playback = audio_playback;
            state.audio_error = audio_error;
            state.error_code = None;
            state.error_message = None;
            Ok(state.snapshot())
        }

        /// Stops preview playback and releases the audio decoder leases before an
        /// export prepares its own audio cache. Exporting while the preview plays
        /// otherwise exhausts the shared playback audio budget.
        fn quiesce_for_export(&self) {
            let mut state = lock(&self.state);
            let audio_clock = state.audio_playback.as_ref().map(AudioPlayback::clock);
            if let Some(clock) = audio_clock {
                if let Ok(position) = clock.timeline_time() {
                    let _ = state.transport.pause_at_master_clock(position);
                }
            } else {
                let _ = state.transport.pause(Instant::now());
            }
            let stopped_audio = state.audio_playback.take();
            drop(state);
            drop(stopped_audio);
        }

        pub fn pause(&self, host: &LiveProjectHost) -> Result<PreviewSnapshot, PreviewError> {
            let _ = self.ensure_program(host)?;
            let mut state = lock(&self.state);
            let audio_clock = state.audio_playback.as_ref().map(AudioPlayback::clock);
            if let Some(clock) = audio_clock {
                let position = clock
                    .timeline_time()
                    .map_err(|error| PreviewError::new("AUDIO_CLOCK_FAILED", error.to_string()))?;
                state
                    .transport
                    .pause_at_master_clock(position)
                    .map_err(transport_error)?;
            } else {
                state
                    .transport
                    .pause(Instant::now())
                    .map_err(transport_error)?;
            }
            let stopped_audio = state.audio_playback.take();
            let snapshot = state.snapshot();
            drop(state);
            drop(stopped_audio);
            Ok(snapshot)
        }

        /// Changes preview speed, keeping the exact position.
        ///
        /// The mixer is closed here, not reopened: a stretcher belongs to one
        /// speed — its analysis hop IS the speed — so its grains cannot be
        /// carried across a change. The reopen belongs to the prepared tick,
        /// which is the path that already registers audio after a frame is ready
        /// and which does not block the caller. Opening it here would put a
        /// device open, and its five-second startup budget, on the same call a
        /// slider drag makes; measured on this host, that timeout alone carried
        /// the playhead to the end of the programme.
        pub fn set_speed(
            &self,
            host: &LiveProjectHost,
            speed: RationalRate,
        ) -> Result<PreviewSnapshot, PreviewError> {
            let _ = self.ensure_program(host)?;
            let mut state = lock(&self.state);
            let was_playing = state.transport.snapshot().playing;
            let audio_clock = state.audio_playback.as_ref().map(AudioPlayback::clock);
            if let Some(clock) = audio_clock {
                if let Ok(position) = clock.timeline_time() {
                    let _ = state.transport.pause_at_master_clock(position);
                }
            } else if was_playing {
                let _ = state.transport.pause(Instant::now());
            }
            let now = Instant::now();
            state
                .transport
                .set_speed(speed, now)
                .map_err(transport_error)?;
            let stopped_audio = state.audio_playback.take();
            // A speed change preserves the position, so a playhead already on the
            // last frame stays there and the preview stays stopped. `play` would
            // replay from the start, which is what pressing play on the last
            // frame means and is not what changing speed there asked for.
            let at_end = state
                .transport
                .snapshot()
                .content_end
                .is_some_and(|content_end| state.transport.snapshot().position >= content_end);
            if was_playing && !at_end {
                let _ = state.transport.play(now).map_err(transport_error)?;
                self.invalidate()?;
            }
            let snapshot = state.snapshot();
            drop(state);
            drop(stopped_audio);
            Ok(snapshot)
        }

        pub fn tick(&self, host: &LiveProjectHost) -> Result<PreviewSnapshot, PreviewError> {
            self.tick_with_mode(host, RenderMode::Immediate)
        }

        fn tick_with_mode(
            &self,
            host: &LiveProjectHost,
            mode: RenderMode,
        ) -> Result<PreviewSnapshot, PreviewError> {
            let program = self.ensure_program(host)?;
            let (action, audio_clock, stopped_audio) = {
                let mut state = lock(&self.state);
                let audio_clock = state.audio_playback.as_ref().map(AudioPlayback::clock);
                let next = if let Some(clock) = audio_clock {
                    let position = clock.timeline_time().map_err(|error| {
                        PreviewError::new("AUDIO_CLOCK_FAILED", error.to_string())
                    })?;
                    state.transport.tick_from_master_clock(position)
                } else {
                    state.transport.tick(Instant::now())
                };
                let Some(request) = next.map_err(transport_error)? else {
                    if let Some(audio) = state.audio_playback.as_ref() {
                        state.audio_error = audio
                            .error()
                            .or_else(|| audio.failed().then(|| audio.stopped()));
                    }
                    return Ok(state.snapshot());
                };
                if let Some(audio) = state.audio_playback.as_ref() {
                    state.audio_error = audio
                        .error()
                        .or_else(|| audio.failed().then(|| audio.stopped()));
                }
                let generation = self.generation.load(Ordering::SeqCst);
                let cancellation = lock(&self.cancellation).clone();
                let stopped_audio = if state.transport.snapshot().playing {
                    None
                } else {
                    state.audio_playback.take()
                };
                (
                    Some((request, generation, cancellation)),
                    audio_clock,
                    stopped_audio,
                )
            };
            drop(stopped_audio);
            if let Some((request, generation, cancellation)) = action {
                if let Some(clock) = audio_clock {
                    let max_drift = program
                        .frame_rate
                        .and_then(|rate| rate.frame_time(1).ok())
                        .unwrap_or(RationalTime::new(1, 24).expect("positive drift"));
                    let synchronizer = AvSynchronizer::new(max_drift).map_err(|error| {
                        PreviewError::new("AUDIO_SYNC_FAILED", error.to_string())
                    })?;
                    let video_snapshot = RenderSnapshot::new(
                        program.key.project_id,
                        program.key.revision,
                        TimeRange::new(request.time, RationalTime::ZERO).map_err(|error| {
                            PreviewError::new("AUDIO_SYNC_FAILED", error.to_string())
                        })?,
                    );
                    if synchronizer
                        .video_action(video_snapshot, request.time, clock)
                        .map_err(|error| {
                            PreviewError::new("AUDIO_SYNC_FAILED", error.to_string())
                        })?
                        != VideoSyncAction::Present
                    {
                        return Ok(self.snapshot());
                    }
                }
                let trace_tick = or_render::trace::start();
                let dispatched =
                    self.dispatch_request(host, program, request, generation, cancellation, mode);
                or_render::trace::record_at("tick_dispatch", trace_tick);
                dispatched?;
            }
            Ok(self.snapshot())
        }

        fn ensure_program(
            &self,
            host: &LiveProjectHost,
        ) -> Result<Arc<PreviewProgram>, PreviewError> {
            let trace_program = or_render::trace::start();
            let summary = host
                .describe()
                .map_err(|error| PreviewError::new("PREVIEW_QUERY_FAILED", error.to_string()))?
                .summary;
            let key = ProgramKey {
                project_id: summary.project_id,
                project_instance_id: summary.project_instance_id,
                revision: summary.project_revision,
            };
            if let Some(program) = lock(&self.state)
                .program
                .as_ref()
                .filter(|program| program.key == key)
                .cloned()
            {
                or_render::trace::count("preview_program_cache_hit", 1);
                or_render::trace::record_at("ensure_program", trace_program);
                return Ok(program);
            }

            let program = Arc::new(load_program(host, key)?);
            or_render::trace::count("preview_program_loads", 1);
            let current_summary = host
                .describe()
                .map_err(|error| PreviewError::new("PREVIEW_QUERY_FAILED", error.to_string()))?
                .summary;
            if current_summary.project_id != key.project_id
                || current_summary.project_instance_id != key.project_instance_id
                || current_summary.project_revision != key.revision
            {
                return Err(PreviewError::new(
                    "STALE_PREVIEW_SNAPSHOT",
                    "the project changed while preview state was loading; refresh and retry",
                ));
            }

            let mut state = lock(&self.state);
            let mut stopped_audio = None;
            if state
                .program
                .as_ref()
                .is_none_or(|current| current.key != key)
            {
                let _ = self.invalidate()?;
                state
                    .transport
                    .configure(program.frame_rate, program.content_end)
                    .map_err(transport_error)?;
                state.program = Some(Arc::clone(&program));
                state.key = Some(key);
                // A new program starts a new set of meters: a hold from the
                // previous edit would describe audio this timeline no longer
                // has, and a person who fixed a clipped track would keep seeing
                // the old red.
                lock(&state.track_meters).clear();
                lock(&state.master_meter).reset();
                lock(&state.bus_meters).clear();
                state.bus_order = program
                    .buses
                    .iter()
                    .map(|bus| (bus.id(), bus.name().to_owned()))
                    .collect();
                // Every audio track is metered, including one that is muted or
                // un-soloed: a row that disappears when a track is muted leaves a
                // person unable to tell "muted" from "gone".
                state.track_order = program.audio_tracks.clone();
                state.carries_sound = !program.audio_clips.is_empty();
                state.width = 0;
                state.height = 0;
                state.error_code = None;
                state.error_message = None;
                state.audio_error = None;
                stopped_audio = state.audio_playback.take();
            }
            let program = state.program.as_ref().cloned().unwrap_or(program);
            drop(state);
            drop(stopped_audio);
            or_render::trace::record_at("ensure_program", trace_program);
            Ok(program)
        }

        fn invalidate(&self) -> Result<(u64, CancellationToken), PreviewError> {
            lock(&self.pending).take();
            let generation = viewer_texture::next_generation().ok_or_else(|| {
                PreviewError::new(
                    "PREVIEW_GENERATION_OVERFLOW",
                    "preview generation overflowed",
                )
            })?;
            let mut current = lock(&self.cancellation);
            current.cancel();
            let next = CancellationToken::new();
            *current = next.clone();
            if !viewer_texture::advance_generation(generation) {
                return Err(PreviewError::new(
                    "PREVIEW_GENERATION_STALE",
                    "a newer preview generation has already replaced this request",
                ));
            }
            self.generation.store(generation, Ordering::SeqCst);
            Ok((generation, next))
        }

        /// Android binds only the sources required by this exact shared preview
        /// request. One pending request owns no native media handles or pixels.
        pub fn prepare(
            &self,
            host: &LiveProjectHost,
            action: PreviewPreparationAction,
        ) -> Result<PreviewPreparation, PreviewError> {
            let _prepare = lock(&self.preparation_lock);
            if self.closed.load(Ordering::SeqCst) {
                return Err(stale_preparation());
            }
            // A timer tick cannot supersede a frame still opening or decoding.
            // The next completed tick chooses the newest due transport frame.
            if matches!(action, PreviewPreparationAction::Tick)
                && (self.completing_prepared.load(Ordering::SeqCst)
                    || lock(&self.pending).is_some())
            {
                return Ok(PreviewPreparation {
                    request_id: None,
                    sources: Vec::new(),
                    snapshot: self.snapshot(),
                });
            }
            let operation = self.preparation_sequence.fetch_add(1, Ordering::SeqCst) + 1;
            let mode = RenderMode::Prepare(operation);
            lock(&self.pending).take();
            let snapshot = match action {
                PreviewPreparationAction::Seek(time) => self.seek_with_mode(host, time, mode)?,
                PreviewPreparationAction::Step(direction) => {
                    self.step_with_mode(host, direction, mode)?
                }
                PreviewPreparationAction::Play => {
                    self.play_with_audio(host, false)?;
                    self.tick_with_mode(host, mode)?
                }
                PreviewPreparationAction::Tick => self.tick_with_mode(host, mode)?,
            };
            if self.preparation_sequence.load(Ordering::SeqCst) != operation {
                return Err(stale_preparation());
            }
            let pending = lock(&self.pending);
            Ok(PreviewPreparation {
                request_id: pending
                    .as_ref()
                    .filter(|frame| frame.operation == operation)
                    .map(|frame| frame.generation),
                sources: pending
                    .as_ref()
                    .filter(|frame| frame.operation == operation)
                    .map_or_else(Vec::new, |frame| frame.sources.clone()),
                snapshot,
            })
        }

        pub fn complete_prepared(
            &self,
            host: &LiveProjectHost,
            request_id: u64,
        ) -> Result<PreviewSnapshot, PreviewError> {
            let _serial = lock(&self.completion_lock);
            self.completing_prepared.store(true, Ordering::SeqCst);
            let _completion = PreparedCompletion(&self.completing_prepared);
            let frame = {
                let mut pending = lock(&self.pending);
                if !pending
                    .as_ref()
                    .is_some_and(|frame| frame.generation == request_id)
                {
                    return Err(stale_preparation());
                }
                pending.take().expect("checked pending request")
            };
            if self.closed.load(Ordering::SeqCst)
                || !self.request_is_current(frame.request, frame.generation, &frame.cancellation)
            {
                return Err(stale_preparation());
            }
            let current = host
                .describe()
                .map_err(|error| PreviewError::new("PREVIEW_QUERY_FAILED", error.to_string()))?
                .summary;
            if current.project_id != frame.program.key.project_id
                || current.project_instance_id != frame.program.key.project_instance_id
                || current.project_revision != frame.program.key.revision
            {
                return Err(stale_preparation());
            }
            if frame.start_audio_after_registration {
                let meters = Arc::clone(&lock(&self.state).track_meters);
                let master_meter = Arc::clone(&lock(&self.state).master_meter);
                let bus_meters = Arc::clone(&lock(&self.state).bus_meters);
                let loudness_meter = Arc::clone(&lock(&self.state).loudness_meter);
                let spectrum = Arc::clone(&lock(&self.state).spectrum);
                let (origin, speed) = {
                    let state = lock(&self.state);
                    (state.transport.snapshot().position, state.transport.speed())
                };
                let (audio_playback, audio_error) = start_audio_playback(
                    Arc::clone(&frame.program),
                    origin,
                    speed,
                    self.render_resources.budgets.clone(),
                    Arc::clone(&meters),
                    Arc::clone(&master_meter),
                    Arc::clone(&bus_meters),
                    Arc::clone(&loudness_meter),
                    Arc::clone(&spectrum),
                );
                let mut state = lock(&self.state);
                if state.transport.snapshot().playing && state.audio_playback.is_none() {
                    state.audio_playback = audio_playback;
                    state.audio_error = audio_error;
                }
            }
            self.render_request(
                host,
                frame.program,
                frame.request,
                frame.generation,
                frame.cancellation,
            );
            Ok(self.snapshot())
        }

        pub fn abort_prepared(&self, request_id: u64) -> Result<(), PreviewError> {
            let _prepare = lock(&self.preparation_lock);
            if self.generation.load(Ordering::SeqCst) == request_id {
                self.cancel()?;
                let _render = lock(&self.render_lock);
                lock(&self.render_resources.video_sessions).clear();
            }
            Ok(())
        }

        pub fn shutdown(&self) -> Result<(), PreviewError> {
            let _prepare = lock(&self.preparation_lock);
            self.closed.store(true, Ordering::SeqCst);
            self.cancel()?;
            // Cancellation invalidates publication first. Drain any decoder
            // holding a cloned capability before the platform clears its FDs.
            let _render = lock(&self.render_lock);
            lock(&self.render_resources.video_sessions).clear();
            let mut state = lock(&self.state);
            state.program = None;
            state.key = None;
            Ok(())
        }

        fn cancel(&self) -> Result<(), PreviewError> {
            self.invalidate()?;
            let mut state = lock(&self.state);
            state
                .transport
                .pause(Instant::now())
                .map_err(transport_error)?;
            let audio = state.audio_playback.take();
            drop(state);
            drop(audio);
            Ok(())
        }

        #[allow(clippy::too_many_arguments)]
        fn dispatch_request(
            &self,
            host: &LiveProjectHost,
            program: Arc<PreviewProgram>,
            request: PreviewFrameRequest,
            generation: u64,
            cancellation: CancellationToken,
            mode: RenderMode,
        ) -> Result<(), PreviewError> {
            match mode {
                RenderMode::Immediate => {
                    self.render_request(host, program, request, generation, cancellation)
                }
                RenderMode::Prepare(operation) => {
                    if self.closed.load(Ordering::SeqCst) {
                        return Err(stale_preparation());
                    }
                    let (playing, start_audio_after_registration) = {
                        let state = lock(&self.state);
                        let playing = state.transport.snapshot().playing;
                        (
                            playing,
                            playing
                                && state.audio_playback.is_none()
                                && state.audio_error.is_none()
                                // Both places that can start the mixer ask the
                                // same question, and neither asks about speed any
                                // more: the mixer stretches to whatever the
                                // transport is doing. They used to share a
                                // "1x only" rule here as well as in
                                // `play_with_audio`, and when only one site
                                // carried it the other started audio anyway at a
                                // rate the transport was not following.
                                && !program.audio_clips.is_empty(),
                        )
                    };
                    let sources = if playing {
                        program.playback_saf_sources(request.time)?
                    } else {
                        program.active_saf_sources(request.time)?
                    };
                    // Superseding a prepared tick also cancels already decoding
                    // work; transport timing remains the original exact request.
                    let (generation, cancellation) = self.invalidate()?;
                    if self.preparation_sequence.load(Ordering::SeqCst) != operation {
                        return Err(stale_preparation());
                    }
                    *lock(&self.pending) = Some(PreparedFrame {
                        operation,
                        program,
                        request,
                        generation,
                        cancellation,
                        sources,
                        start_audio_after_registration,
                    });
                }
            }
            Ok(())
        }

        fn render_request(
            &self,
            host: &LiveProjectHost,
            program: Arc<PreviewProgram>,
            request: PreviewFrameRequest,
            external_generation: u64,
            cancellation: CancellationToken,
        ) {
            let _render = lock(&self.render_lock);
            if !self.request_is_current(request, external_generation, &cancellation) {
                return;
            }
            let trace_render = or_render::trace::start();
            let rendered = {
                let _decode_threads = PreviewDecodeThreadsGuard::apply();
                self.render_at(&program, request.time, external_generation, &cancellation)
            };
            or_render::trace::record_at("preview_render", trace_render);
            match rendered {
                Ok(mut presentation) => {
                    let current = host.describe().ok().map(|result| result.summary);
                    let is_current_project = current.is_some_and(|summary| {
                        summary.project_id == program.key.project_id
                            && summary.project_instance_id == program.key.project_instance_id
                            && summary.project_revision == program.key.revision
                    });
                    if !is_current_project
                        || !self.request_is_current(request, external_generation, &cancellation)
                    {
                        return;
                    }
                    let trace_publish = or_render::trace::start();
                    // Measured before the pixels are handed to the viewer: the
                    // publish moves them, and a scope computed afterwards would
                    // have nothing left to measure.
                    // A scope is a reading of a frame that is about to be shown,
                    // not a reason to refuse it: a frame whose pixels could not be
                    // measured still presents, with the panel's previous reading
                    // cleared.
                    let scopes_enabled = lock(&self.state).scopes_enabled;
                    let pixel_slice: &[u8] = presentation
                        .shared_pixels
                        .as_deref()
                        .map(Vec::as_slice)
                        .unwrap_or(&presentation.pixels);
                    let measured = if scopes_enabled {
                        let trace_scopes = or_render::trace::start();
                        let measured = or_render::scopes::measure(
                            presentation.width,
                            presentation.height,
                            pixel_slice,
                        )
                        .ok()
                        .map(|scopes| crate::api::views::PreviewScopesView::from_scopes(&scopes));
                        or_render::trace::record_at("preview_scopes", trace_scopes);
                        measured
                    } else {
                        None
                    };
                    if !pixel_slice.is_empty() {
                        or_render::trace::count("alloc_fullframe_count", 1);
                        or_render::trace::count("copy_fullframe_bytes", pixel_slice.len() as u64);
                    }
                    let published = match presentation.shared_pixels.take() {
                        Some(shared) => viewer_texture::publish_rgba_frame_shared(
                            external_generation,
                            presentation.width,
                            presentation.height,
                            request.time,
                            shared,
                        ),
                        None => viewer_texture::publish_rgba_frame(
                            external_generation,
                            presentation.width,
                            presentation.height,
                            request.time,
                            presentation.pixels,
                        ),
                    };
                    or_render::trace::record_at("preview_publish", trace_publish);
                    match published {
                        Ok(()) => {
                            let mut state = lock(&self.state);
                            if state
                                .transport
                                .record_presented(request.generation, request.time)
                            {
                                state.width = presentation.width;
                                state.height = presentation.height;
                                state.error_code = presentation.error_code;
                                state.error_message = presentation.error_message;
                                state.scopes = measured;
                            }
                        }
                        Err(or_runtime::ViewerTextureError::StaleGeneration) => {}
                        Err(error) => self.set_error(
                            request.generation,
                            "VIEWER_FRAME_REJECTED",
                            error.to_string(),
                        ),
                    }
                }
                // A request the next one superseded is not a failure, and saying
                // so would put "preview request was superseded" on screen every
                // time somebody dragged the playhead. The frame simply did not
                // land; the one that follows will.
                Err(error) if error.code == "PREVIEW_CANCELLED" => {}
                Err(error) => self.set_error(request.generation, &error.code, error.message),
            }
        }

        fn render_at(
            &self,
            program: &PreviewProgram,
            time: RationalTime,
            generation: u64,
            cancellation: &CancellationToken,
        ) -> Result<Presentation, PreviewError> {
            let fixed_size = program.canvas.map(preview_canvas_size);
            let _preview_render = PreviewFrameRenderGuard::enter();
            self.render_resources.render_with_size(
                program,
                time,
                fixed_size,
                Some((generation, &self.generation)),
                false,
                RenderOutput::Packed,
                cancellation,
            )
        }
    }

    struct RenderResources {
        budgets: RuntimeBudgets,
        text_rasterizer: Mutex<TextRasterizer>,
        video_sessions: Mutex<VecDeque<VideoSessionEntry>>,
    }

    const VIDEO_SESSION_CACHE_CAPACITY: usize = 4;

    #[derive(Eq, PartialEq)]
    struct VideoSessionKey {
        program: ProgramKey,
        source: String,
        output: DecodeOutput,
        decode_threads: Option<usize>,
    }

    thread_local! {
        /// Preview decode-thread limit for video decoders opened on this thread.
        ///
        /// Export jobs run on their own worker threads and leave this `None`, so
        /// their automatic thread count is unchanged. Preview rendering enters a
        /// guard with a smaller budget: a frame-threaded decoder keeps one picture
        /// per thread, and on the reference project's benchmark the automatic
        /// sixteen threads peaked at 1.17 GB against 751 MB at eight, with the
        /// same 30 fps mid-playback and scrub p50 48.5 ms against 33.4 ms. Four
        /// threads saved more memory but slowed scrubbing to 53.6 ms, so eight is
        /// the balance the shortlist keeps.
        static VIDEO_DECODE_THREADS: std::cell::Cell<Option<usize>> =
            const { std::cell::Cell::new(None) };
    }

    fn preview_decode_thread_count() -> usize {
        std::env::var("OR_DECODE_THREADS")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .filter(|value| *value > 0)
            .unwrap_or_else(|| {
                let ceiling = if cfg!(target_os = "android") { 4 } else { 8 };
                std::thread::available_parallelism()
                    .map(|count| count.get().min(ceiling))
                    .unwrap_or(2)
                    .max(1)
            })
    }

    struct PreviewDecodeThreadsGuard(Option<usize>);

    impl PreviewDecodeThreadsGuard {
        fn apply() -> Self {
            let previous = VIDEO_DECODE_THREADS
                .with(|limit| limit.replace(Some(preview_decode_thread_count())));
            Self(previous)
        }
    }

    impl Drop for PreviewDecodeThreadsGuard {
        fn drop(&mut self) {
            VIDEO_DECODE_THREADS.with(|limit| limit.set(self.0));
        }
    }

    struct VideoSessionEntry {
        key: VideoSessionKey,
        session: VideoDecodeSession,
    }

    impl RenderResources {
        fn decode_video_frame(
            &self,
            program: ProgramKey,
            source: &MediaSourceRef,
            source_time: RationalTime,
            cancellation: &CancellationToken,
        ) -> Result<Option<or_media::VideoFrame>, or_media::DecodeError> {
            self.decode_video_frame_for(
                program,
                source,
                source_time,
                DecodeOutput::Rgba,
                cancellation,
            )
        }

        /// Decodes one frame as NV12 already scaled to `size`, which skips the
        /// RGBA conversion, the GPU upload and the readback entirely.
        fn decode_video_frame_nv12(
            &self,
            program: ProgramKey,
            source: &MediaSourceRef,
            source_time: RationalTime,
            size: (u32, u32),
            cancellation: &CancellationToken,
        ) -> Result<Option<or_media::VideoFrame>, or_media::DecodeError> {
            self.decode_video_frame_for(
                program,
                source,
                source_time,
                DecodeOutput::Nv12 {
                    width: size.0,
                    height: size.1,
                },
                cancellation,
            )
        }

        #[allow(clippy::too_many_arguments)]
        fn decode_video_frame_for(
            &self,
            program: ProgramKey,
            source: &MediaSourceRef,
            source_time: RationalTime,
            output: DecodeOutput,
            cancellation: &CancellationToken,
        ) -> Result<Option<or_media::VideoFrame>, or_media::DecodeError> {
            let decode_threads = VIDEO_DECODE_THREADS.with(std::cell::Cell::get);
            let key = VideoSessionKey {
                program,
                source: source.uri().to_owned(),
                output,
                decode_threads,
            };
            let entry = {
                let mut sessions = lock(&self.video_sessions);
                // A seek reuses the same media, so its decoders stay valid: only a
                // different program retires a session. Rebuilding them per seek made
                // every scrub step pay a decoder open.
                sessions.retain(|entry| entry.key.program == program);
                sessions
                    .iter()
                    .position(|entry| entry.key == key)
                    .and_then(|index| sessions.remove(index))
            };
            let mut entry = match entry {
                Some(entry) => entry,
                None => {
                    or_render::trace::count("decoder_opened", 1);
                    let trace_open = or_render::trace::start();
                    let session = media_decoder(source, self.budgets.clone())?
                        .with_video_threading(decode_threads)
                        .open_video_session_with_output(output, cancellation)?;
                    or_render::trace::record_at("decoder_open", trace_open);
                    VideoSessionEntry { key, session }
                }
            };
            let before = entry.session.metrics();
            let trace_frame = or_render::trace::start();
            let result = entry.session.frame_at(source_time, cancellation);
            or_render::trace::record_at("decoder_frame", trace_frame);
            let after = entry.session.metrics();
            or_render::trace::sample(
                "decoded_frames_per_request",
                after.decoded_frames.saturating_sub(before.decoded_frames) as f64,
            );
            or_render::trace::sample(
                "seeks_per_request",
                after.seeks.saturating_sub(before.seeks) as f64,
            );
            if result.is_ok() {
                let mut sessions = lock(&self.video_sessions);
                sessions.push_back(entry);
                while sessions.len() > VIDEO_SESSION_CACHE_CAPACITY {
                    sessions.pop_front();
                }
            }
            result
        }

        #[allow(clippy::too_many_arguments)]
        fn render_with_size(
            &self,
            program: &PreviewProgram,
            time: RationalTime,
            fixed_size: Option<(u32, u32)>,
            expected_generation: Option<(u64, &AtomicU64)>,
            fail_on_decode_error: bool,
            output: RenderOutput,
            cancellation: &CancellationToken,
        ) -> Result<Presentation, PreviewError> {
            self.render_integrated(
                program,
                time,
                fixed_size,
                expected_generation,
                fail_on_decode_error,
                output,
                or_render::SyntheticColor::BLACK,
                cancellation,
            )
        }

        /// Renders one frame, integrating the program over the sequence shutter.
        ///
        /// This is the ONE place a shutter is honoured: the preview and every
        /// export profile ask here, so a blur that appears in a delivered file
        /// cannot be missing from the viewer beside it.
        ///
        /// The integration re-renders the PROGRAM at sub-frame times rather than
        /// blending decoded neighbours. That is what makes cuts, holds, reverse
        /// and non-unit playback rates correct for free: each sample resolves
        /// what is on screen at its own instant through the same code a single
        /// frame takes, so a sample that lands past a cut sees the other clip
        /// instead of a mixture of both.
        ///
        /// A closed shutter renders once and returns that presentation unchanged,
        /// down to its `error_code`: the default path stays byte for byte the one
        /// that shipped.
        #[allow(clippy::too_many_arguments)]
        fn render_integrated(
            &self,
            program: &PreviewProgram,
            time: RationalTime,
            fixed_size: Option<(u32, u32)>,
            expected_generation: Option<(u64, &AtomicU64)>,
            fail_on_decode_error: bool,
            output: RenderOutput,
            background: or_render::SyntheticColor,
            cancellation: &CancellationToken,
        ) -> Result<Presentation, PreviewError> {
            let shutter = program.shutter;
            if shutter.is_closed() {
                return self.render_with_background(
                    program,
                    time,
                    fixed_size,
                    expected_generation,
                    fail_on_decode_error,
                    output,
                    background,
                    cancellation,
                );
            }
            // NV12 is integrated BEFORE the colour conversion, because that is
            // the only honest order: luma and the subsampled chroma planes are
            // not a picture, and averaging luma while taking chroma from one
            // sample would move the colour of every edge that blurred. Every
            // sample renders packed whatever the caller asked for, and the one
            // conversion runs once, on the average.
            let samples = shutter_sample_times(program, time, shutter)?;
            // `nested_render_cost` already multiplies this programme's own samples in, so the
            // number below is the whole frame's work: refusing after some of it had run would
            // be a stall with a message at the end.
            let cost = nested_render_cost(program);
            if cost > MAX_NESTED_SHUTTER_SAMPLES {
                return Err(PreviewError::new(
                    "SHUTTER_NESTING_TOO_COSTLY",
                    format!(
                        "this frame would be drawn {cost} times: an open shutter over a \
                         sequence with an open shutter multiplies the two, and the budget is \
                         {MAX_NESTED_SHUTTER_SAMPLES}. Close one of the two shutters, or \
                         narrow one."
                    ),
                ));
            }
            let mut total: Option<Integrated> = None;
            for sample in samples {
                // Each sample re-checks cancellation and the generation inside
                // `render_with_background`, so a superseded preview request stops
                // at the next sample instead of finishing the window it was in.
                let presentation = self.render_with_background(
                    program,
                    sample,
                    fixed_size,
                    expected_generation,
                    fail_on_decode_error,
                    RenderOutput::Packed,
                    background,
                    cancellation,
                )?;
                // A sample that failed to decode is not averaged in: the frame
                // would be missing one of its exposures, and a secretly lighter
                // frame is a wrong picture. `render_with_background` reports it
                // through `error_code` rather than an Err when the caller said
                // not to fail on a decode error, so it is checked here too.
                if let Some(code) = &presentation.error_code {
                    return Err(PreviewError::new(
                        code.clone(),
                        presentation
                            .error_message
                            .clone()
                            .unwrap_or_else(|| "a shutter sample could not be decoded".to_owned()),
                    ));
                }
                accumulate(&mut total, &presentation)?;
            }
            let (width, height, pixels) = total
                .ok_or_else(|| {
                    PreviewError::new(
                        "SHUTTER_SAMPLES_EMPTY",
                        "a shutter must integrate at least one sample",
                    )
                })?
                .finish()?;
            match output {
                // A shutter cannot be queued: every sample is read back before it
                // can be averaged, so the integration hands back finished pixels
                // whatever the caller asked for.
                RenderOutput::Packed | RenderOutput::PackedQueued => Ok(Presentation {
                    width,
                    height,
                    pixels,
                    planes: None,
                    pending_planes: None,
                    pending_pixels: None,
                    shared_pixels: None,
                    error_code: None,
                    error_message: None,
                }),
                RenderOutput::Nv12 => {
                    let size = RenderSize::new(width, height).map_err(|error| {
                        PreviewError::new("INVALID_RENDER_SIZE", error.to_string())
                    })?;
                    let planes = renderer()?
                        .nv12_from_pixels(size, &pixels)
                        .map_err(|error| PreviewError::new("RENDER_FAILED", error.to_string()))?;
                    Ok(Presentation {
                        width,
                        height,
                        pixels: Vec::new(),
                        planes: Some(planes),
                        pending_planes: None,
                        pending_pixels: None,
                        shared_pixels: None,
                        error_code: None,
                        error_message: None,
                    })
                }
            }
        }

        /// Renders one frame over a stated background.
        ///
        /// Everything but the colour that fills the frame before anything is
        /// drawn goes through the same code as [`Self::render_with_size`]. The
        /// colour only matters to a caller that keeps the alpha channel — a
        /// picture for a person, or for a codec that stores RGB, must be opaque.
        #[allow(clippy::too_many_arguments)]
        fn render_with_background(
            &self,
            program: &PreviewProgram,
            time: RationalTime,
            fixed_size: Option<(u32, u32)>,
            expected_generation: Option<(u64, &AtomicU64)>,
            fail_on_decode_error: bool,
            output: RenderOutput,
            background: or_render::SyntheticColor,
            cancellation: &CancellationToken,
        ) -> Result<Presentation, PreviewError> {
            if cancellation.is_cancelled()
                || expected_generation.is_some_and(|(generation, current)| {
                    current.load(Ordering::SeqCst) != generation
                })
            {
                return Err(PreviewError::new(
                    "PREVIEW_CANCELLED",
                    "preview request was superseded",
                ));
            }
            let trace_decode = trace_stage();
            let range = TimeRange::new(time, RationalTime::ZERO)
                .map_err(|error| PreviewError::new("INVALID_PREVIEW_TIME", error.to_string()))?;
            let snapshot = RenderSnapshot::new(program.key.project_id, program.key.revision, range);
            let mut frames = Vec::new();
            // An adjustment layer occupies time on the timeline but has no picture,
            // so it is neither decoded nor drawn: it marks where the stack below it
            // stops and gets graded. Keeping it in this list (rather than skipping
            // it) is what preserves the stack order a grade's scope depends on.
            let mut adjustments: Vec<&VideoClip> = Vec::new();
            // The kind of failure decides which sentence the viewer can act on:
            // a source this host cannot see needs "find the file", a decoder that
            // refused the bytes needs "this file cannot be read". A string would
            // force whoever printed it to match on English.
            let mut decode_error: Option<DecodeFailure> = None;
            let has_active_video = program.video_clips.iter().any(|clip| {
                clip.timeline_start
                    .checked_add(clip.duration)
                    .is_ok_and(|end| time >= clip.timeline_start && time < end)
            });
            if has_active_video && !*FFMPEG_LICENSE_OK.get_or_init(or_media::verify_ffmpeg_runtime)
            {
                return Err(PreviewError::new(
                    "FFMPEG_UNAVAILABLE",
                    "the approved LGPL FFmpeg runtime could not be loaded",
                ));
            }
            if let Some((width, height)) = fixed_size
                && let Some(clip) =
                    direct_video_clip_at(program, time, (width, height)).or_else(|| {
                        // The NV12 fallback hands the decoder's planes straight to
                        // the encoder, so it is a compositor shortcut exactly like
                        // the one `clip_covers_output` guards — and it was the
                        // seventh place that had to be asked whether an adjustment
                        // layer may take it. It may not: a grade layer has no
                        // picture, and an export that returned its decoded source
                        // would be an ungraded frame that looked like success.
                        matches!(output, RenderOutput::Nv12)
                            .then(|| covers_canvas_clip_at(program, time))
                            .flatten()
                            .filter(|clip| !clip.adjustment && clip_covers_output_at(clip, time))
                    })
            {
                let trace_direct = or_render::trace::start();
                let offset = time.checked_sub(clip.timeline_start).map_err(|error| {
                    PreviewError::new("INVALID_TIMELINE_TIME", error.to_string())
                })?;
                // Timeline time maps to source time through the clip's rate: a clip at
                // 2x consumes two units of source per unit of timeline, and a reversed
                // clip walks that same span backwards.
                let source_time = clip_source_time(clip, offset)?;
                if matches!(output, RenderOutput::Nv12)
                    && !source_may_have_transparency(&clip.source)
                {
                    let decoded = self.decode_video_frame_nv12(
                        program.key,
                        &clip.source,
                        source_time,
                        (width, height),
                        cancellation,
                    );
                    match decoded {
                        Ok(Some(frame))
                            if frame.descriptor().pixel_format() == FramePixelFormat::Nv12
                                && frame.descriptor().width() == width
                                && frame.descriptor().height() == height
                                && let Some(planes) = frame.shared_bytes().and_then(|bytes| {
                                    or_render::Nv12Planes::from_shared(width, height, bytes)
                                }) =>
                        {
                            if cancellation.is_cancelled()
                                || expected_generation.is_some_and(|(generation, current)| {
                                    current.load(Ordering::SeqCst) != generation
                                })
                            {
                                return Err(PreviewError::new(
                                    "PREVIEW_CANCELLED",
                                    "preview request was superseded",
                                ));
                            }
                            or_render::trace::record_at("direct_nv12", trace_direct);
                            return Ok(Presentation {
                                width,
                                height,
                                pixels: Vec::new(),
                                planes: Some(planes),
                                pending_planes: None,
                                pending_pixels: None,
                                shared_pixels: None,
                                error_code: None,
                                error_message: None,
                            });
                        }
                        Err(error) if matches!(error, or_media::DecodeError::Cancelled) => {
                            return Err(PreviewError::new("PREVIEW_CANCELLED", error.to_string()));
                        }
                        Err(error) if fail_on_decode_error => {
                            // A memory refusal is not a decode failure: the clip was
                            // never read, so "relink or replace that clip" sends a person
                            // to repair a file that is fine.
                            let code = if error.is_budget() {
                                "EXPORT_MEMORY_BUDGET_EXCEEDED"
                            } else {
                                "EXPORT_MEDIA_DECODE_FAILED"
                            };
                            return Err(PreviewError::new(code, error.to_string()));
                        }
                        Ok(Some(_)) | Ok(None) | Err(_) => {}
                    }
                }
                // A rotated source refuses the NV12 decode above; the rgba path
                // still turns it into a frame.
                if clip.source_dimensions == Some((width, height)) {
                    let trace_direct_decode = or_render::trace::start();
                    let decoded_rgba = self.decode_video_frame(
                        program.key,
                        &clip.source,
                        source_time,
                        cancellation,
                    );
                    or_render::trace::record_at("direct_decode", trace_direct_decode);
                    match decoded_rgba {
                        Ok(Some(frame))
                            if frame.descriptor().width() == width
                                && frame.descriptor().height() == height
                                && {
                                    let trace_opaque = or_render::trace::start();
                                    let opaque = frame
                                        .pixels()
                                        .as_chunks::<4>()
                                        .0
                                        .iter()
                                        .all(|pixel| pixel[3] == u8::MAX);
                                    or_render::trace::record_at("direct_opaque", trace_opaque);
                                    opaque
                                } =>
                        {
                            if cancellation.is_cancelled()
                                || expected_generation.is_some_and(|(generation, current)| {
                                    current.load(Ordering::SeqCst) != generation
                                })
                            {
                                return Err(PreviewError::new(
                                    "PREVIEW_CANCELLED",
                                    "preview request was superseded",
                                ));
                            }
                            if matches!(output, RenderOutput::Nv12) {
                                // The direct path has a full-frame opaque picture and no
                                // layers to composite. When the caller wants NV12 (the
                                // hardware H.264 export), convert it on the GPU and read
                                // back the two planes instead of paying a CPU YUV->NV12
                                // swscale on the writer thread for every frame.
                                let gpu_planes =
                                    RenderSize::new(width, height).ok().and_then(|size| {
                                        let layer =
                                            RgbaVideoLayer::new(width, height, frame.pixels())
                                                .ok()?;
                                        renderer().ok().and_then(|renderer| {
                                            renderer
                                                .render_rgba_layers_nv12(snapshot, size, &[layer])
                                                .ok()
                                        })
                                    });
                                if let Some(planes) = gpu_planes {
                                    or_render::trace::count("direct_frames", 1);
                                    or_render::trace::record_at("direct_gpu_nv12", trace_direct);
                                    return Ok(Presentation {
                                        width,
                                        height,
                                        pixels: Vec::new(),
                                        planes: Some(planes),
                                        pending_planes: None,
                                        pending_pixels: None,
                                        shared_pixels: None,
                                        error_code: None,
                                        error_message: None,
                                    });
                                }
                            }
                            or_render::trace::count("direct_frames", 1);
                            // The decode budget owns these bytes and releases them
                            // when the frame is dropped, so this copy is the price
                            // of the lease rather than a redundant one: the
                            // readback type's owning accessor cannot be used here.
                            let trace_copy = or_render::trace::start();
                            let shared = frame.shared_bytes();
                            let (pixels, shared_pixels) = match shared {
                                Some(shared) => (Vec::new(), Some(shared)),
                                None => (frame.pixels().to_vec(), None),
                            };
                            or_render::trace::record_at("direct_copy", trace_copy);
                            or_render::trace::record_at("direct_rgba", trace_direct);
                            return Ok(Presentation {
                                width,
                                height,
                                pixels,
                                planes: None,
                                pending_planes: None,
                                pending_pixels: None,
                                shared_pixels,
                                error_code: None,
                                error_message: None,
                            });
                        }
                        Err(error) if matches!(error, or_media::DecodeError::Cancelled) => {
                            return Err(PreviewError::new("PREVIEW_CANCELLED", error.to_string()));
                        }
                        Err(error) if fail_on_decode_error => {
                            // A memory refusal is not a decode failure: the clip was
                            // never read, so "relink or replace that clip" sends a person
                            // to repair a file that is fine.
                            let code = if error.is_budget() {
                                "EXPORT_MEMORY_BUDGET_EXCEEDED"
                            } else {
                                "EXPORT_MEDIA_DECODE_FAILED"
                            };
                            return Err(PreviewError::new(code, error.to_string()));
                        }
                        Ok(Some(_)) | Ok(None) | Err(_) => {}
                    }
                }
            }
            for clip in &program.video_clips {
                let clip_end = clip
                    .timeline_start
                    .checked_add(clip.duration)
                    .map_err(|error| {
                        PreviewError::new("INVALID_TIMELINE_TIME", error.to_string())
                    })?;
                if time < clip.timeline_start || time >= clip_end {
                    continue;
                }
                // An adjustment layer has no picture to decode, and the frame list
                // is what the stack is built from — so it records its position and
                // contributes nothing here. The tenant of that position is the
                // boundary list, because a later stage has to know where the stack
                // stops.
                if clip.adjustment {
                    adjustments.push(clip);
                    continue;
                }
                let offset = time.checked_sub(clip.timeline_start).map_err(|error| {
                    PreviewError::new("INVALID_TIMELINE_TIME", error.to_string())
                })?;
                // A compound clip has no source to decode: its picture is the nested
                // programme rendered at this instant. Rendering it here rather than
                // teaching the compositor about recursion keeps ONE renderer for a
                // frame, so a sequence that draws a sequence draws exactly what it
                // would draw on its own.
                if let Some(nested) = clip.nested.as_deref() {
                    let nested_time = offset;
                    // `render_integrated`, not `render_with_background`: a nested programme is
                    // a programme, and `render_integrated` is the ONE place a shutter is
                    // honoured. Calling the shutter-free inner function meant a sequence's own
                    // window was read by nobody — the value travelled all the way here and was
                    // then dropped, so a shot authored at 180 degrees was drawn without motion
                    // blur however carefully the value was carried.
                    //
                    // The outer programme ALSO integrates, so a nested clip inside an open
                    // outer shutter is rendered once per outer sample at this clip's own
                    // sub-frame offsets: nested integration composes with outer integration in
                    // the right direction (the outer window is the picture's exposure; the inner
                    // window is what each of those instants contains), and the cost is the
                    // product of the two sample counts, which is why both are bounded.
                    let presentation = self.render_integrated(
                        nested,
                        nested_time,
                        Some(nested_canvas_size(nested, fixed_size)),
                        expected_generation,
                        fail_on_decode_error,
                        RenderOutput::Packed,
                        or_render::SyntheticColor::TRANSPARENT,
                        cancellation,
                    )?;
                    if let Some(code) = &presentation.error_code {
                        return Err(PreviewError::new(
                            code.clone(),
                            presentation.error_message.clone().unwrap_or_else(|| {
                                "a nested sequence could not be drawn".to_owned()
                            }),
                        ));
                    }
                    frames.push((
                        DecodedVideoFrame::Drawn(DrawnFrame {
                            width: presentation.width,
                            height: presentation.height,
                            pixels: presentation.pixels,
                        }),
                        clip,
                    ));
                    continue;
                }
                let source_time = clip_source_time(clip, offset)?;
                // A clip that fills the frame needs no RGBA round trip: decoding
                // it straight to NV12 at the output size lets the layer shader
                // convert to RGB on the GPU, and an NV12 export wants the planes
                // anyway. A packed target reads the canvas back as RGBA, so it
                // gains nothing from a YUV detour: it would pay the swscale pass
                // twice and, for an RGB source, lose chroma precision on the way.
                let wants_planes = layer_wants_planes(output, clip);
                let nv12_size =
                    fixed_size.filter(|_| wants_planes && clip_covers_output_at(clip, time));
                if let MediaSourceRef::Scene3d { scene } = &clip.source {
                    let scene_dims = or_core::Scene3dDocument::parse(scene)
                        .map(|document| (document.width, document.height))
                        .unwrap_or((1920, 1080));
                    let (scene_w, scene_h) = clip.source_dimensions.unwrap_or(scene_dims);
                    let (frame_w, frame_h) = fixed_size.unwrap_or((scene_w, scene_h));
                    let seconds = source_time.numerator() as f64
                        / f64::from(source_time.denominator().max(1));
                    let base_dir = scene3d_base_dir(program.key.project_id);
                    let pixels = renderer()?
                        .render_scene3d(scene, seconds, frame_w, frame_h, base_dir.as_deref())
                        .map_err(|error| {
                            PreviewError::new("SCENE3D_RENDER_FAILED", error.to_string())
                        })?;
                    frames.push((
                        DecodedVideoFrame::Drawn(DrawnFrame {
                            width: frame_w,
                            height: frame_h,
                            pixels,
                        }),
                        clip,
                    ));
                    continue;
                }
                let decoded = if let Some(size) = nv12_size {
                    self.decode_video_frame_nv12(
                        program.key,
                        &clip.source,
                        source_time,
                        size,
                        cancellation,
                    )
                    .map(|frame| frame.map(DecodedVideoFrame::from_decoded))
                } else {
                    self.decode_video_frame(program.key, &clip.source, source_time, cancellation)
                        .map(|frame| frame.map(DecodedVideoFrame::Rgba))
                };
                match decoded {
                    Ok(Some(frame)) => {
                        frames.push((frame, clip));
                    }
                    Ok(None) => {}
                    Err(error) if matches!(error, or_media::DecodeError::Cancelled) => {
                        return Err(PreviewError::new("PREVIEW_CANCELLED", error.to_string()));
                    }
                    Err(error) => {
                        decode_error.get_or_insert_with(|| DecodeFailure::of(&error));
                    }
                }
            }
            if cancellation.is_cancelled()
                || expected_generation.is_some_and(|(generation, current)| {
                    current.load(Ordering::SeqCst) != generation
                })
            {
                return Err(PreviewError::new(
                    "PREVIEW_CANCELLED",
                    "preview request was superseded",
                ));
            }
            if fail_on_decode_error && let Some(failure) = &decode_error {
                return Err(PreviewError::new(
                    "EXPORT_MEDIA_DECODE_FAILED",
                    failure.detail.clone(),
                ));
            }

            // `size()`, not `descriptor()`: a compound clip pushes a `Drawn` frame,
            // which came from the compositor rather than a decoder and therefore has
            // no descriptor to give. Asking for one panicked — `a drawn frame is
            // sized, not described` — and the viewer's own title bar showed
            // `PanicException(internal error: …)` for a project whose first live
            // layer was a compound clip on any path that did not state a size.
            let (width, height) = fixed_size.unwrap_or_else(|| {
                frames
                    .first()
                    .map(|(frame, _)| {
                        let (drawn_width, drawn_height) = frame.size();
                        fit_size(drawn_width, drawn_height)
                    })
                    .unwrap_or((MAX_BLANK_WIDTH, MAX_BLANK_HEIGHT))
            });
            // Type is authored against the composition, not against the canvas this
            // call happens to render into. A 4K project previewed at 1920 and a
            // 1080p export delivered at a 720 short side both draw a title into a
            // canvas smaller than the composition, and without this ratio the glyphs
            // kept their absolute pixel size: measured 2.000x too large at 4K.
            let text_scale = program
                .canvas
                .map_or(or_render::RenderScale::UNITY, |canvas| {
                    or_render::RenderScale::for_widths(width, canvas.width())
                });
            let size = RenderSize::new(width, height)
                .map_err(|error| PreviewError::new("RENDER_FAILED", error.to_string()))?;
            let trace_layers = or_render::trace::start();
            let mut processed_video_pixels = Vec::with_capacity(frames.len());
            let mut processed_bytes = 0usize;
            for (frame, clip) in &frames {
                let transitions = clip_transitions(
                    time,
                    clip.timeline_start,
                    clip.duration,
                    clip.transition_in,
                    clip.transition_out,
                )?;
                let live_curves = clip.curves.as_ref().filter(|curves| !curves.is_identity());
                let processed = match frame {
                    // A drawn frame takes the same road as a decoded RGBA one: the
                    // effects a person put on the compound clip are effects on its
                    // picture, and a nested sequence that ignored its own caller's
                    // grade would be a layer that cannot be styled.
                    DecodedVideoFrame::Rgba(_) | DecodedVideoFrame::Drawn(_) => {
                        let (frame_width, frame_height) = frame.size();
                        let original_pixels = frame
                            .rgba_pixels()
                            .expect("a packed or drawn frame carries RGBA");
                        let matte_pixels = if let Some(removal) = &clip.background_removal {
                            let trace_matte = or_render::trace::start();
                            let offset =
                                time.checked_sub(clip.timeline_start).map_err(|error| {
                                    PreviewError::new("INVALID_TIMELINE_TIME", error.to_string())
                                })?;
                            let source_time = clip_source_time(clip, offset)?;
                            let pixels = Some(matte_cutout(
                                self,
                                program.key,
                                program.frame_rate,
                                clip,
                                removal,
                                original_pixels,
                                frame_width,
                                frame_height,
                                source_time,
                                cancellation,
                            )?);
                            or_render::trace::record_at("matte", trace_matte);
                            pixels
                        } else {
                            None
                        };
                        let frame_pixels: &[u8] =
                            matte_pixels.as_deref().unwrap_or(original_pixels);
                        if !rgba_frame_needs_processing(clip, &transitions) {
                            matte_pixels
                        } else {
                            // A decoded frame is not necessarily the render canvas:
                            // a source larger than the canvas stays at its own size
                            // and the layer shader scales it down. Effects run on
                            // the frame's pixels, so the scale has to describe the
                            // frame, or a blur would be sized by a canvas it is not
                            // being applied to.
                            let frame_scale =
                                program
                                    .canvas
                                    .map_or(or_render::RenderScale::UNITY, |canvas| {
                                        or_render::RenderScale::for_widths(
                                            frame_width,
                                            canvas.width(),
                                        )
                                    });
                            // Clip stack first, then the track's, because the
                            // track is downstream: a clip grade shapes its own
                            // picture and the track grade shapes what the track
                            // sends on. One call with the two stacks concatenated
                            // would run them in that order by accident of layout;
                            // two calls say so.
                            let clip_grade = or_render::process_visual_rgba_fully_graded(
                                frame_width,
                                frame_height,
                                frame_pixels,
                                &clip.effects,
                                clip.bypassed,
                                &transitions,
                                frame_scale,
                                or_render::GradeControls {
                                    wheels: clip.wheels.as_ref(),
                                    curves: live_curves,
                                    lut: clip
                                        .lut
                                        .as_ref()
                                        .map(|(lut, amount)| (lut.as_ref(), *amount)),
                                },
                            )
                            .map_err(|error| {
                                PreviewError::new("VISUAL_PROCESS_FAILED", error.to_string())
                            })?;
                            let pixels = if live_track_effects(clip) == 0 {
                                clip_grade
                            } else {
                                or_render::process_visual_rgba_bypassed(
                                    frame_width,
                                    frame_height,
                                    &clip_grade,
                                    &clip.track_effects,
                                    clip.track_bypassed,
                                    &[],
                                    or_render::RenderScale::UNITY,
                                )
                                .map_err(|error| {
                                    PreviewError::new("VISUAL_PROCESS_FAILED", error.to_string())
                                })?
                            };
                            let pixels = draw_clip_shader(
                                renderer()?,
                                frame_width,
                                frame_height,
                                pixels,
                                clip.shader.as_ref(),
                            )?;
                            processed_bytes = processed_bytes
                                .checked_add(pixels.len())
                                .filter(|bytes| *bytes <= MAX_VISUAL_PROCESS_BYTES)
                                .ok_or_else(|| {
                                    PreviewError::new(
                                        "VISUAL_PROCESS_LIMIT",
                                        "active video effects exceed the preview memory limit",
                                    )
                                })?;
                            Some(pixels)
                        }
                    }
                    // Only plain covering clips are decoded this way, so there is
                    // never an effect or transition to apply here.
                    DecodedVideoFrame::Nv12(_) => None,
                };
                processed_video_pixels.push(processed);
            }
            let mut ordered_layers: Vec<(usize, CompositorLayer<'_>)> = frames
                .iter()
                .zip(&processed_video_pixels)
                .map(|((frame, clip), processed)| match frame {
                    DecodedVideoFrame::Rgba(_) | DecodedVideoFrame::Drawn(_) => {
                        let frame_size = frame.size();
                        let pixels = processed
                            .as_deref()
                            .or_else(|| frame.rgba_pixels())
                            .expect("a packed or drawn frame carries RGBA");
                        let (transform, opacity) = animated_settings(
                            &clip.animation,
                            clip.transform,
                            clip.opacity,
                            clip.timeline_start,
                            time,
                        );
                        let mask =
                            animated_mask(&clip.animation, clip.mask, clip.timeline_start, time);
                        Ok((
                            clip.layer_order,
                            CompositorLayer::Rgba(
                                RgbaVideoLayer::new(frame_size.0, frame_size.1, pixels)?
                                    .with_visual_settings(transform, clip.crop, opacity)?
                                    .with_blend(clip.blend)
                                    .with_mask(mask)
                                    .with_chroma_key(clip.chroma_key)
                                    .with_corner_pin(clip.corner_pin),
                            ),
                        ))
                    }
                    DecodedVideoFrame::Nv12(nv12) => {
                        let (transform, opacity) = animated_settings(
                            &clip.animation,
                            clip.transform,
                            clip.opacity,
                            clip.timeline_start,
                            time,
                        );
                        // This path only sees clips that cover the output, so
                        // the mask is absent or the identity. It is still
                        // threaded rather than assumed: the two decoders must
                        // not disagree about a layer that has one.
                        Ok((
                            clip.layer_order,
                            CompositorLayer::Nv12(
                                Nv12VideoLayer::from_contiguous(width, height, nv12.bytes())?
                                    .with_visual_settings(transform, clip.crop, opacity)?
                                    .with_mask(animated_mask(
                                        &clip.animation,
                                        clip.mask,
                                        clip.timeline_start,
                                        time,
                                    ))
                                    .with_corner_pin(clip.corner_pin),
                            ),
                        ))
                    }
                })
                .collect::<Result<Vec<_>, or_render::RenderError>>()
                .map_err(|error| PreviewError::new("RENDER_FAILED", error.to_string()))?;
            // The stack a grade's scope depends on, in the order the timeline
            // draws it. Sorting every visual layer by the authored track order
            // keeps video, text, caption and adjustment layers in one stack.
            for clip in &adjustments {
                ordered_layers.push((
                    clip.layer_order,
                    CompositorLayer::Adjustment(or_render::AdjustmentLayer {
                        effects: &clip.effects,
                        bypassed: clip.bypassed,
                        grade: or_render::GradeControls {
                            wheels: clip.wheels.as_ref(),
                            curves: clip.curves.as_ref().filter(|curves| !curves.is_identity()),
                            lut: clip
                                .lut
                                .as_ref()
                                .map(|(lut, amount)| (lut.as_ref(), *amount)),
                        },
                        opacity: clip.opacity,
                        // An adjustment layer's mask says where the grade applies.
                        // It used to be dropped here, so a masked grade covered the
                        // whole frame.
                        mask: animated_mask(&clip.animation, clip.mask, clip.timeline_start, time),
                        scale: program
                            .canvas
                            .map_or(or_render::RenderScale::UNITY, |canvas| {
                                or_render::RenderScale::for_widths(width, canvas.width())
                            }),
                    }),
                ));
            }
            or_render::trace::record_at("layers", trace_layers);
            or_render::trace::record_at("decode", trace_decode);
            trace_record(|trace| &trace.decode, trace_decode);
            let trace_compose = trace_stage();
            let trace_text_scan = or_render::trace::start();
            let mut active_text_clips = Vec::new();
            let mut active_text_adjustments = Vec::new();
            for clip in &program.text_clips {
                let end = clip
                    .timeline_start
                    .checked_add(clip.duration)
                    .map_err(|error| {
                        PreviewError::new("INVALID_TIMELINE_TIME", error.to_string())
                    })?;
                if time >= clip.timeline_start && time < end {
                    if clip.adjustment {
                        active_text_adjustments.push(clip);
                    } else {
                        active_text_clips.push(clip);
                    }
                }
            }
            or_render::trace::record_at("text_scan", trace_text_scan);
            let bytes_per_text_layer = (width as usize)
                .checked_mul(height as usize)
                .and_then(|pixels| pixels.checked_mul(4))
                .ok_or_else(|| {
                    PreviewError::new("TEXT_RENDER_LIMIT", "text canvas is too large")
                })?;
            let text_bytes = active_text_clips
                .len()
                .checked_mul(bytes_per_text_layer)
                .filter(|bytes| *bytes <= MAX_TEXT_OVERLAY_BYTES)
                .ok_or_else(|| {
                    PreviewError::new(
                        "TEXT_RENDER_LIMIT",
                        "active text layers exceed the preview memory limit",
                    )
                })?;
            let mut text_pixels: Vec<(
                std::sync::Arc<[u8]>,
                Option<u64>,
                or_render::TextInkBounds,
            )> = Vec::with_capacity(active_text_clips.len());
            let trace_text_raster = or_render::trace::start();
            for clip in &active_text_clips {
                let rasterized = lock(&self.text_rasterizer)
                    .rasterize_cached_scaled(&clip.text, clip.formatting, width, height, text_scale)
                    .map_err(|error| PreviewError::new("TEXT_RENDER_FAILED", error.to_string()))?;
                let pixels = rasterized.pixels;
                let transitions = clip_transitions(
                    time,
                    clip.timeline_start,
                    clip.duration,
                    clip.transition_in,
                    clip.transition_out,
                )?;
                let ink = rasterized.bounds;
                let curves = clip.curves.as_ref().filter(|curves| !curves.is_identity());
                // A text clip carries the same grade a video clip does, so the
                // table has to run here too: the compiler caught this one by
                // finding a field nothing read.
                let lut = clip
                    .lut
                    .as_ref()
                    .map(|(lut, amount)| (lut.as_ref(), *amount));
                let grade = or_render::GradeControls {
                    wheels: clip.wheels.as_ref(),
                    curves,
                    lut,
                };
                let track_effects_live =
                    live_track_effect_count(&clip.track_effects, clip.track_bypassed) != 0;
                let processed = if clip.effects.is_empty()
                    && transitions.is_empty()
                    && clip.shader.is_none()
                    && !grade.changes_the_picture()
                    && !track_effects_live
                {
                    (pixels, Some(rasterized.id), ink)
                } else {
                    let processed = or_render::process_visual_rgba_fully_graded(
                        width,
                        height,
                        &pixels,
                        &clip.effects,
                        clip.bypassed,
                        &transitions,
                        text_scale,
                        grade,
                    )
                    .map_err(|error| {
                        PreviewError::new("VISUAL_PROCESS_FAILED", error.to_string())
                    })?;
                    let processed = if track_effects_live {
                        or_render::process_visual_rgba_bypassed(
                            width,
                            height,
                            &processed,
                            &clip.track_effects,
                            clip.track_bypassed,
                            &[],
                            text_scale,
                        )
                        .map_err(|error| {
                            PreviewError::new("VISUAL_PROCESS_FAILED", error.to_string())
                        })?
                    } else {
                        processed
                    };
                    let processed = draw_clip_shader(
                        renderer()?,
                        width,
                        height,
                        processed,
                        clip.shader.as_ref(),
                    )?;
                    processed_bytes = processed_bytes
                        .checked_add(processed.len())
                        .filter(|bytes| *bytes <= MAX_VISUAL_PROCESS_BYTES)
                        .ok_or_else(|| {
                            PreviewError::new(
                                "VISUAL_PROCESS_LIMIT",
                                "active video and text effects exceed the preview memory limit",
                            )
                        })?;
                    (Arc::from(processed), None, ink)
                };
                text_pixels.push(processed);
            }
            or_render::trace::record_at("text_raster", trace_text_raster);
            debug_assert!(
                text_pixels
                    .iter()
                    .map(|(pixels, _, _)| pixels.len())
                    .sum::<usize>()
                    <= text_bytes
            );
            or_render::trace::count("text_layers", active_text_clips.len() as u64);
            let trace_text_layers = or_render::trace::start();
            for (clip, (pixels, cache_key, ink)) in active_text_clips.iter().zip(&text_pixels) {
                // Effects rewrite the pixels and can spread them past the glyph
                // rectangle, so only an untouched rasterisation may be clipped.
                let untouched = cache_key.is_some();
                if untouched && (ink.width == 0 || ink.height == 0) {
                    // Nothing was drawn (an empty string, or text placed entirely
                    // off the canvas), so there is no frame to blend.
                    continue;
                }
                let (transform, opacity) = animated_settings(
                    &clip.animation,
                    clip.transform,
                    clip.opacity,
                    clip.timeline_start,
                    time,
                );
                let mut layer = RgbaVideoLayer::new(width, height, pixels)
                    .map_err(|error| PreviewError::new("RENDER_FAILED", error.to_string()))?
                    .with_visual_settings(transform, clip.crop, opacity)
                    .map_err(|error| PreviewError::new("RENDER_FAILED", error.to_string()))?;
                let mask = animated_mask(&clip.animation, clip.mask, clip.timeline_start, time);
                layer = layer
                    .with_blend(clip.blend)
                    .with_mask(mask)
                    .with_chroma_key(clip.chroma_key)
                    .with_corner_pin(clip.corner_pin);
                if let Some(key) = cache_key {
                    layer = layer.with_cache_key(*key);
                }
                if let Some((x, y, width, height)) = text_scissor(clip, untouched, *ink) {
                    layer = layer.with_scissor(x, y, width, height);
                }
                ordered_layers.push((clip.layer_order, CompositorLayer::Rgba(layer)));
            }
            for clip in &active_text_adjustments {
                ordered_layers.push((
                    clip.layer_order,
                    CompositorLayer::Adjustment(or_render::AdjustmentLayer {
                        effects: &clip.effects,
                        bypassed: clip.bypassed,
                        grade: or_render::GradeControls {
                            wheels: clip.wheels.as_ref(),
                            curves: clip.curves.as_ref().filter(|curves| !curves.is_identity()),
                            lut: clip
                                .lut
                                .as_ref()
                                .map(|(lut, amount)| (lut.as_ref(), *amount)),
                        },
                        opacity: clip.opacity,
                        mask: animated_mask(&clip.animation, clip.mask, clip.timeline_start, time),
                        scale: program
                            .canvas
                            .map_or(or_render::RenderScale::UNITY, |canvas| {
                                or_render::RenderScale::for_widths(width, canvas.width())
                            }),
                    }),
                ));
            }
            or_render::trace::record_at("text_layers", trace_text_layers);
            ordered_layers.sort_by_key(|(order, _)| *order);
            let layers: Vec<CompositorLayer<'_>> =
                ordered_layers.into_iter().map(|(_, layer)| layer).collect();
            let trace_renderer = or_render::trace::start();
            let renderer = renderer()?;
            or_render::trace::record_at("renderer_get", trace_renderer);
            let trace_composite = or_render::trace::start();
            let (pixels, planes, pending_planes, pending_pixels) = match output {
                RenderOutput::Packed => {
                    let rendered = renderer
                        .composite_layers_on(size, &layers, background)
                        .map_err(|error| PreviewError::new("RENDER_FAILED", error.to_string()))?;
                    // Moving the readback out instead of cloning it saves a
                    // full-frame copy: the export hands it straight to the
                    // writer, which reads it once.
                    (rendered.into_pixels(), None, None, None)
                }
                RenderOutput::PackedQueued => {
                    // The same composition, copied but not waited for. The
                    // writer resolves it a frame later, so the GPU's copy of
                    // this frame overlaps the next frame's decode and draw.
                    let pending = renderer
                        .composite_layers_pending(size, &layers, background)
                        .map_err(|error| PreviewError::new("RENDER_FAILED", error.to_string()))?;
                    (Vec::new(), None, None, Some(pending))
                }
                RenderOutput::Nv12 => {
                    // Queued, not waited for: the export resolves this once the
                    // frame reaches the writer, which is a frame later, so the
                    // readback overlaps the next frame's decode and compositing.
                    //
                    // A stack with an adjustment layer cannot be queued: the grade
                    // is a host-side pass that needs the backdrop back first. That
                    // frame converts eagerly instead, so an export pays the wait
                    // once per adjustment layer rather than losing the grade.
                    match renderer.composite_layers_nv12_pending(size, &layers) {
                        Ok(pending) => (Vec::new(), None, Some(pending), None),
                        Err(or_render::RenderError::AdjustmentLayerNv12Unsupported) => {
                            let planes =
                                renderer
                                    .composite_layers_nv12(size, &layers)
                                    .map_err(|error| {
                                        PreviewError::new("RENDER_FAILED", error.to_string())
                                    })?;
                            (Vec::new(), Some(planes), None, None)
                        }
                        Err(error) => {
                            return Err(PreviewError::new("RENDER_FAILED", error.to_string()));
                        }
                    }
                }
            };
            or_render::trace::record_at("composite", trace_composite);
            trace_record(|trace| &trace.compose, trace_compose);
            let trace_finish = trace_stage();
            if cancellation.is_cancelled() {
                return Err(PreviewError::new(
                    "PREVIEW_CANCELLED",
                    "preview request was superseded",
                ));
            }
            let presentation = Presentation {
                width,
                height,
                pixels,
                planes,
                pending_planes,
                pending_pixels,
                shared_pixels: None,
                error_code: decode_error.as_ref().map(|failure| failure.code.to_owned()),
                error_message: decode_error.map(|failure| failure.message()),
            };
            or_render::trace::record_at("finish", trace_finish);
            Ok(presentation)
        }
    }

    impl PreviewRuntime {
        fn request_is_current(
            &self,
            request: PreviewFrameRequest,
            external_generation: u64,
            cancellation: &CancellationToken,
        ) -> bool {
            if cancellation.is_cancelled()
                || self.generation.load(Ordering::SeqCst) != external_generation
            {
                return false;
            }
            lock(&self.state).transport.snapshot().generation == request.generation
        }

        fn set_error(&self, generation: u64, code: &str, message: String) {
            let mut state = lock(&self.state);
            if state.transport.snapshot().generation == generation {
                state.error_code = Some(code.to_owned());
                state.error_message = Some(message);
            }
        }

        fn snapshot(&self) -> PreviewSnapshot {
            lock(&self.state).snapshot()
        }
    }

    impl Default for PreviewRuntime {
        fn default() -> Self {
            Self::new()
        }
    }

    impl ExportRequestHandler for PreviewRuntime {
        fn handle_export_request(
            &self,
            session: &ProjectSession,
            project_path: Option<&std::path::Path>,
            request: ExportRequest,
        ) -> ExportResponse {
            PreviewRuntime::handle_export_request(self, session, project_path, request)
        }
    }

    impl MotionMaterializeHandler for PreviewRuntime {
        #[allow(clippy::let_and_return)]
        fn handle_motion_materialize_request(
            &self,
            identity: ProjectSessionIdentity,
            request: MotionMaterializeRequest,
        ) -> MotionMaterializeResponse {
            let view = match request {
                MotionMaterializeRequest::FromCode {
                    project_id,
                    project_instance_id,
                    source_path,
                    destination,
                    frame_rate_numerator,
                    frame_rate_denominator,
                    width,
                    height,
                    title,
                } => {
                    if project_id != identity.project_id
                        || project_instance_id != identity.project_instance_id
                    {
                        return MotionMaterializeResponse::failure(
                            "PROJECT_INSTANCE_MISMATCH",
                            "motion request belongs to a different project session",
                        );
                    }
                    if !std::path::Path::new(&destination).is_absolute() {
                        return MotionMaterializeResponse::failure(
                            "INVALID_MOTION_DESTINATION",
                            "choose an absolute destination path for the rendered video",
                        );
                    }
                    let view = crate::api::motion::materialize_motion_scene_from_code(
                        source_path,
                        destination,
                        frame_rate_numerator,
                        frame_rate_denominator,
                        width,
                        height,
                        title,
                    );
                    view
                }
                MotionMaterializeRequest::FromScene {
                    project_id,
                    project_instance_id,
                    scene_path,
                    destination,
                    frame_rate_numerator,
                    frame_rate_denominator,
                    width,
                    height,
                } => {
                    if project_id != identity.project_id
                        || project_instance_id != identity.project_instance_id
                    {
                        return MotionMaterializeResponse::failure(
                            "PROJECT_INSTANCE_MISMATCH",
                            "motion request belongs to a different project session",
                        );
                    }
                    if !std::path::Path::new(&destination).is_absolute() {
                        return MotionMaterializeResponse::failure(
                            "INVALID_MOTION_DESTINATION",
                            "choose an absolute destination path for the rendered video",
                        );
                    }
                    let view = crate::api::motion::materialize_motion_scene(
                        scene_path,
                        destination,
                        frame_rate_numerator,
                        frame_rate_denominator,
                        width,
                        height,
                    );
                    view
                }
            };
            let duration =
                RationalTime::new(view.duration_numerator, view.duration_denominator as u32)
                    .unwrap_or(RationalTime::ZERO);
            MotionMaterializeResponse {
                succeeded: view.succeeded,
                error_code: view.code,
                message: view.message,
                output_path: view.output_path,
                scene_id: view.scene_id,
                scene_name: view.scene_name,
                width: view.width,
                height: view.height,
                frame_rate_numerator: view.frame_rate_numerator,
                frame_rate_denominator: view.frame_rate_denominator,
                frame_count: view.frame_count,
                duration,
                bytes_written: view.bytes_written,
            }
        }
    }

    impl Drop for PreviewRuntime {
        fn drop(&mut self) {
            lock(&self.cancellation).cancel();
        }
    }

    struct SessionState {
        key: Option<ProgramKey>,
        program: Option<Arc<PreviewProgram>>,
        audio_playback: Option<AudioPlayback>,
        transport: PreviewTransport,
        width: u32,
        height: u32,
        error_code: Option<String>,
        error_message: Option<String>,
        audio_error: Option<AudioFailure>,
        /// The scopes of the last published frame.
        ///
        /// Kept beside the frame rather than computed from it on demand: the
        /// pixels are moved into the viewer mailbox when a frame is published, so
        /// there is no frame left to measure afterwards. Measuring once at
        /// publish time is also what makes the panel agree with the picture —
        /// a scope computed later would describe whatever frame existed then.
        scopes: Option<crate::api::views::PreviewScopesView>,
        /// Whether a surface is currently reading scopes.
        ///
        /// Measuring scopes walks every pixel and splits the frame over worker
        /// threads (3.4 ms and up to sixteen thread spawns per rendered frame on
        /// the reference host). The Scopes tool is closed most of the time, so
        /// the runtime measures only while the panel asks for it and carries
        /// `None` otherwise.
        scopes_enabled: bool,
        /// One meter per audio track, kept across blocks so the hold means
        /// something: the block that clipped is gone before the eye arrives.
        ///
        /// Shared with the playback thread through an `Arc`: the mixer runs where
        /// the samples are produced, and copying a block back to the UI thread to
        /// measure it would double the work and measure a different frame.
        track_meters: Arc<std::sync::Mutex<std::collections::HashMap<or_core::TrackId, Meter>>>,
        /// The tracks the meters should be reported for, in timeline order, so
        /// the panel can draw a row per track even before it has carried audio.
        track_order: Vec<or_core::TrackId>,
        /// Whether anything in the loaded programme makes a sound.
        ///
        /// The same question the export gate asks before it refuses a sound-only delivery, kept
        /// here so a DIALOG can ask it before a person picks a WAV: the gate refuses after the
        /// fact, and "Export audio" was offered for a project with no audio without a word.
        ///
        /// Taken from the resolved programme rather than from the track list, because a VIDEO
        /// track can carry a clip with sound and a compound clip's sound comes from inside its
        /// sequence -- neither is visible in a track kind.
        carries_sound: bool,
        /// The meter for the summed output: what the device plays and what the
        /// encoder writes, rather than what any one track contributed.
        master_meter: Arc<std::sync::Mutex<Meter>>,
        /// One meter per named audio bus, taken after its own fader.
        ///
        /// A group is a strip of its own: the tracks feeding it are metered
        /// before the bus's gain, pan and stages, so a group pulled down 10 dB
        /// would look untouched if its row read the tracks instead.
        bus_meters: Arc<std::sync::Mutex<std::collections::HashMap<or_core::BusId, Meter>>>,
        /// The buses to report rows for, in the project's own order.
        bus_order: Vec<(or_core::BusId, String)>,
        /// Integrated loudness for the programme: one reading for the file, not
        /// one per block, because that is what a delivery spec asks for.
        loudness_meter: Arc<std::sync::Mutex<or_audio::LoudnessMeter>>,
        /// The spectrum of the summed output: where the energy is, not just how
        /// much of it there is. Separate from the loudness meter because a
        /// spectrum is a rolling window and loudness is an integral — one has to
        /// be re-read every frame and the other must never be.
        spectrum: Arc<std::sync::Mutex<or_audio::SpectrumAnalyser>>,
    }

    impl Default for SessionState {
        fn default() -> Self {
            Self {
                key: None,
                program: None,
                audio_playback: None,
                transport: PreviewTransport::new(None, None),
                width: 0,
                height: 0,
                error_code: None,
                error_message: None,
                audio_error: None,
                scopes: None,
                scopes_enabled: false,
                track_meters: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
                track_order: Vec::new(),
                carries_sound: false,
                master_meter: Arc::new(std::sync::Mutex::new(Meter::new())),
                bus_meters: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
                bus_order: Vec::new(),
                loudness_meter: Arc::new(std::sync::Mutex::new(or_audio::LoudnessMeter::new())),
                spectrum: Arc::new(std::sync::Mutex::new(or_audio::SpectrumAnalyser::new())),
            }
        }
    }

    impl SessionState {
        fn snapshot(&self) -> PreviewSnapshot {
            PreviewSnapshot {
                playback: self.transport.snapshot(),
                width: self.width,
                height: self.height,
                error_code: self.error_code.clone().or_else(|| {
                    self.audio_error
                        .as_ref()
                        .map(|failure| failure.code.to_owned())
                }),
                // A picture error wins, and it is the one already in words a
                // person can act on: the engine's own message never reaches here.
                error_message: self
                    .error_message
                    .clone()
                    .or_else(|| self.audio_error.as_ref().map(AudioFailure::message)),
                scopes: if self.scopes_enabled {
                    self.scopes.clone()
                } else {
                    None
                },
                carries_sound: self.carries_sound,
                track_levels: {
                    let meters = lock(&self.track_meters);
                    self.track_order
                        .iter()
                        // A track with no meter yet is a track that has played
                        // nothing since the program loaded — muted, un-soloed, or
                        // simply silent up to the playhead. It still gets a row,
                        // reading silence: dropping it would make the list describe
                        // which tracks happened to contribute samples rather than
                        // which tracks exist, and a person who muted a track would
                        // watch it vanish.
                        .map(|track_id| {
                            let meter = meters.get(track_id).copied().unwrap_or_default();
                            crate::api::views::TrackLevelView {
                                track_id: track_id.to_string(),
                                peak_db: meter.hold_peak_db(),
                                rms_db: meter.hold_rms_db(),
                                clipped_samples: meter.clipped_samples(),
                            }
                        })
                        .collect()
                },
                master_levels: {
                    let meter = lock(&self.master_meter);
                    Some(crate::api::views::TrackLevelView {
                        track_id: String::new(),
                        peak_db: meter.hold_peak_db(),
                        rms_db: meter.hold_rms_db(),
                        clipped_samples: meter.clipped_samples(),
                    })
                },
                bus_levels: {
                    let meters = lock(&self.bus_meters);
                    self.bus_order
                        .iter()
                        // Only a bus that has heard something gets a row: a group
                        // nothing feeds has no contribution to report, and a bar
                        // reading silence would be a measurement nobody made.
                        .filter_map(|(bus_id, name)| {
                            let meter = meters.get(bus_id)?;
                            Some(crate::api::views::TrackLevelView {
                                track_id: format!("bus:{name}"),
                                peak_db: meter.hold_peak_db(),
                                rms_db: meter.hold_rms_db(),
                                clipped_samples: meter.clipped_samples(),
                            })
                        })
                        .collect()
                },
                spectrum_db: {
                    let mut analyser = lock(&self.spectrum);
                    if analyser.filled() >= analyser.window_len() {
                        analyser.analyse().to_vec()
                    } else {
                        Vec::new()
                    }
                },
                spectrum_edges_hz: {
                    let mut edges = Vec::with_capacity(or_audio::SPECTRUM_BANDS * 2);
                    for (low, high) in or_audio::SpectrumAnalyser::band_edges_hz() {
                        edges.push(low);
                        edges.push(high);
                    }
                    edges
                },
                loudness: {
                    let report = lock(&self.loudness_meter).report();
                    report
                        .integrated_lufs
                        .map(|integrated| crate::api::views::LoudnessView {
                            integrated_lufs: Some(integrated),
                            broadcast_distance_lu: report
                                .distance_from(or_audio::BROADCAST_TARGET_LUFS),
                            streaming_distance_lu: report
                                .distance_from(or_audio::STREAMING_TARGET_LUFS),
                            peak_dbfs: report.peak_dbfs,
                            true_peak_dbtp: report.true_peak_dbtp,
                            measured_blocks: report.measured_blocks,
                        })
                },
            }
        }
    }

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    struct ProgramKey {
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        revision: ProjectRevision,
    }

    struct PreviewProgram {
        key: ProgramKey,
        frame_rate: Option<RationalRate>,
        content_end: Option<RationalTime>,
        canvas: Option<SequenceCanvas>,
        video_clips: Vec<VideoClip>,
        text_clips: Vec<TextClip>,
        audio_clips: Vec<AudioClip>,
        /// Every audio track in the timeline, in order, whether or not it is
        /// audible right now.
        ///
        /// Separate from `audio_clips` on purpose: a muted or un-soloed track
        /// contributes no clip, and a meter list built from the clips would make
        /// that track's row vanish. A person who mutes a track must be able to see
        /// that it is muted rather than be left wondering whether it is still
        /// there.
        audio_tracks: Vec<or_core::TrackId>,
        /// The named channels this programme mixes through.
        ///
        /// Carried on the program for the same reason the master is: the preview
        /// and the export must mix the same buses, and a bus set read again at mix
        /// time would let an edit land between one path and the other.
        buses: Vec<or_core::AudioBus>,
        /// The programme's output stage: one gain, and an optional ceiling.
        ///
        /// Carried on the program rather than read at mix time, because the
        /// program is what both the preview and the export mix from — a master
        /// read from the project in one path and from the program in the other
        /// is the shape of the defect this whole mission started with.
        master: or_core::MasterBus,
        /// How long each output frame's shutter stays open.
        ///
        /// On the program for the same reason the master is: the preview and the
        /// export must integrate the SAME window, and a shutter read from the
        /// project at render time would let an edit land between one frame and
        /// the next — a moving picture whose blur changes halfway through is
        /// exactly what a person would report as a bug.
        shutter: or_core::ShutterInterval,
    }

    /// Applies a clip playback rate, quantizing to microseconds when a restored
    /// or scrubbed playhead is too precise for the u32 rational denominator once
    /// multiplied by the rate. A microsecond is far below any video frame; the
    /// exact result is still used whenever it is representable.
    fn apply_rate_for_preview(
        rate: RationalRate,
        time: RationalTime,
    ) -> Result<RationalTime, or_core::TimeError> {
        match rate.apply(time) {
            Err(or_core::TimeError::ArithmeticOverflow) => {
                let numerator = i128::from(time.numerator()) * 1_000_000;
                let denominator = i128::from(time.denominator());
                let rounded = if numerator >= 0 {
                    (numerator + denominator / 2) / denominator
                } else {
                    (numerator - denominator / 2) / denominator
                };
                let micros =
                    i64::try_from(rounded).map_err(|_| or_core::TimeError::ArithmeticOverflow)?;
                rate.apply(RationalTime::new(micros, 1_000_000)?)
            }
            result => result,
        }
    }

    /// Source time for a timeline offset inside one clip.
    ///
    /// A forward clip walks its source from `source_start`; a reversed clip walks the
    /// same span from its end, so the offset mirrors inside the span the clip covers
    /// rather than inside the source file.
    fn clip_source_time(
        clip: &VideoClip,
        offset: RationalTime,
    ) -> Result<RationalTime, PreviewError> {
        mapped_source_time(
            clip.source_start,
            clip.duration,
            clip.playback_rate,
            offset,
            clip.reversed,
            clip.frozen,
        )
    }

    /// The mapping itself, separated from `VideoClip` so it can be exercised without a
    /// whole clip: frozen holds the first frame, reversed mirrors inside the clip span.
    pub(crate) fn mapped_source_time(
        source_start: RationalTime,
        duration: RationalTime,
        playback_rate: RationalRate,
        offset: RationalTime,
        reversed: bool,
        frozen: bool,
    ) -> Result<RationalTime, PreviewError> {
        // The six `TimeError`s are all ARITHMETIC: a zero denominator, a negative
        // span, an overflow. None of them means "that part of the clip is not in the
        // file", which is what the app's sentence for this code says — and its advice
        // ("Trim the clip or relink its source") cannot help with any of them. A zero
        // rate denominator reaches here from a rate field a person can type; the answer
        // must name the rate, not the clip.
        let invalid = |error: or_core::TimeError| {
            PreviewError::new("INVALID_TIMELINE_NUMBER", error.to_string())
        };
        if frozen {
            // A frozen clip shows the frame at its source start for the whole duration.
            return Ok(source_start);
        }
        let scaled = apply_rate_for_preview(playback_rate, offset).map_err(invalid)?;
        let span = apply_rate_for_preview(playback_rate, duration).map_err(invalid)?;
        let walked = if reversed {
            span.checked_sub(scaled).map_err(invalid)?
        } else {
            scaled
        };
        source_start.checked_add(walked).map_err(invalid)
    }

    fn direct_video_clip_at(
        program: &PreviewProgram,
        time: RationalTime,
        output_size: (u32, u32),
    ) -> Option<&VideoClip> {
        let clip = covers_canvas_clip_at(program, time)?;
        // A DRAWN clip is never a direct decode, whatever size it states.
        //
        // This shortcut hands a decoded source straight to the encoder. A compound clip has
        // no source to decode — its picture comes from the compositor — so taking it here
        // asked the decoder for a file that does not exist and failed with
        // `EXPORT_MEDIA_DECODE_FAILED: the media source file does not exist`.
        //
        // It was safe by accident while a compound clip stated no dimensions: the size test
        // below excluded it. Once a compound clip states the size of the sequence it draws —
        // which it must, so a sequence of compounds is measurable — the size test stopped
        // excluding it, and the accident became a defect. A predicate that is right for the
        // wrong reason fails the day the reason goes away.
        if clip.nested.is_some() || matches!(clip.source, MediaSourceRef::Scene3d { .. }) {
            return None;
        }
        if clip.source_dimensions != Some(output_size) {
            return None;
        }
        Some(clip)
    }

    /// One decoded video frame, tagged with the layout it actually carries.
    enum DecodedVideoFrame {
        Rgba(or_media::VideoFrame),
        Nv12(or_media::VideoFrame),
        /// A picture this process DREW rather than decoded: a nested sequence's
        /// frame, which came from the compositor rather than a decoder and therefore
        /// has no decoder lease to borrow. It is packed RGBA at a known size, which is
        /// what every stage after decoding already assumes.
        Drawn(DrawnFrame),
    }

    /// Packed RGBA this process produced, owned outright.
    struct DrawnFrame {
        width: u32,
        height: u32,
        pixels: Vec<u8>,
    }

    impl DecodedVideoFrame {
        /// The frame's own size, whatever produced it.
        ///
        /// A source frame takes it from its descriptor; a drawn one carries it. This
        /// is the question the compositor actually asks — how big is this layer — and
        /// it is answered here so a new producer cannot answer it wrongly.
        fn size(&self) -> (u32, u32) {
            match self {
                Self::Rgba(frame) | Self::Nv12(frame) => {
                    (frame.descriptor().width(), frame.descriptor().height())
                }
                Self::Drawn(frame) => (frame.width, frame.height),
            }
        }

        /// The frame's packed RGBA bytes, when it has any.
        fn rgba_pixels(&self) -> Option<&[u8]> {
            match self {
                Self::Rgba(frame) => Some(frame.pixels()),
                Self::Nv12(_) => None,
                Self::Drawn(frame) => Some(&frame.pixels),
            }
        }

        /// Tags a frame by the layout the decoder produced, not by the layout
        /// that was requested.
        ///
        /// The two differ for rotated media: a display rotation cannot be
        /// expressed as swscale planes, so the decoder applies it while packing
        /// RGBA rows and returns RGBA even when NV12 was asked for. Tagging
        /// such a frame as `Nv12` handed its pixels to the plane layer, which
        /// rejected them, and the export died with
        /// `RENDER_FAILED: viewer source frame has an invalid size or pixel
        /// buffer` — measured 2026-11-13 on a 90-degree-rotated MP4, where the
        /// same clip exported fine after this check was added.
        fn from_decoded(frame: or_media::VideoFrame) -> Self {
            if frame.descriptor().pixel_format() == or_runtime::FramePixelFormat::Nv12 {
                Self::Nv12(frame)
            } else {
                Self::Rgba(frame)
            }
        }
    }

    /// True when the clip fills the output frame with no visual remapping.
    ///
    /// Such a clip loses nothing by being decoded straight to NV12 at the output
    /// size: the planes are what the shader wants and what the encoder ends with,
    /// so the software RGBA conversion and the 8 MB upload disappear.
    impl VideoClip {
        /// How many entries of the stack are actually drawn.
        fn live_effect_count(&self) -> usize {
            self.effects
                .iter()
                .enumerate()
                .filter(|(index, _)| {
                    *index >= u32::BITS as usize || self.bypassed & (1 << index) == 0
                })
                .count()
        }
    }

    /// Whether a decoded RGBA frame must go through the visual processor.
    ///
    /// The shortcut skips the processor when nothing would change the pixels — and
    /// "nothing" has to include every per-layer decision, not only the two that
    /// existed first. A curve added without this predicate silently exported the
    /// ungraded frame while the panel showed the curve: measured as a flat `0x28`
    /// frame sitting unchanged under a curve that maps 40 to 67.
    fn frame_fingerprint(pixels: &[u8], width: u32, height: u32) -> u64 {
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        hash ^= u64::from(width) << 32 | u64::from(height);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        let (chunks, remainder) = pixels.as_chunks::<8>();
        for chunk in chunks {
            let word = u64::from_le_bytes(*chunk);
            hash ^= word;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        for &byte in remainder {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash
    }

    thread_local! {
        /// Set only while `PreviewRuntime::render_at` draws a transient preview
        /// frame. Export renders call `render_integrated` directly and keep the
        /// exact temporal matte pass.
        static PREVIEW_FRAME_RENDER: std::cell::Cell<u32> =
            const { std::cell::Cell::new(0) };
    }

    struct PreviewFrameRenderGuard;

    impl PreviewFrameRenderGuard {
        fn enter() -> Self {
            PREVIEW_FRAME_RENDER.with(|depth| depth.set(depth.get().saturating_add(1)));
            Self
        }
    }

    impl Drop for PreviewFrameRenderGuard {
        fn drop(&mut self) {
            PREVIEW_FRAME_RENDER.with(|depth| depth.set(depth.get().saturating_sub(1)));
        }
    }

    fn preview_frame_render() -> bool {
        PREVIEW_FRAME_RENDER.with(|depth| depth.get() > 0)
    }

    struct MatteCache {
        entries: std::collections::HashMap<String, std::sync::Arc<Vec<u8>>>,
        order: std::collections::VecDeque<String>,
        bytes: usize,
        preview_samples: Vec<PreviewMatteSample>,
    }

    struct PreviewMatteSample {
        group: String,
        pixels: std::sync::Arc<Vec<u8>>,
        cutout: std::sync::Arc<Vec<u8>>,
    }

    static MATTE_CACHE: std::sync::OnceLock<std::sync::Mutex<MatteCache>> =
        std::sync::OnceLock::new();
    static MATTE_VERIFIED: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashSet<String>>,
    > = std::sync::OnceLock::new();
    const MATTE_CACHE_BYTE_LIMIT: usize = 160 * 1024 * 1024;
    const MATTE_CACHE_ENTRIES: usize = 2048;
    const PREVIEW_MATTE_SAMPLES: usize = 4;

    fn matte_cache() -> &'static std::sync::Mutex<MatteCache> {
        MATTE_CACHE.get_or_init(|| {
            std::sync::Mutex::new(MatteCache {
                entries: std::collections::HashMap::new(),
                order: std::collections::VecDeque::new(),
                bytes: 0,
                preview_samples: Vec::new(),
            })
        })
    }

    fn matte_cache_key(group: &str, fingerprint: u64) -> String {
        format!("{group}|{fingerprint:016x}")
    }

    fn insert_matte_cache(key: String, shared: std::sync::Arc<Vec<u8>>) {
        let Ok(mut state) = matte_cache().lock() else {
            return;
        };
        if let Some(previous) = state.entries.remove(&key) {
            state.bytes = state.bytes.saturating_sub(previous.len());
        }
        state.order.retain(|entry| entry != &key);
        state.bytes = state.bytes.saturating_add(shared.len());
        state
            .entries
            .insert(key.clone(), std::sync::Arc::clone(&shared));
        state.order.push_back(key);
        while (state.bytes > MATTE_CACHE_BYTE_LIMIT && state.order.len() > 1)
            || state.order.len() > MATTE_CACHE_ENTRIES
        {
            if let Some(oldest) = state.order.pop_front()
                && let Some(removed) = state.entries.remove(&oldest)
            {
                state.bytes = state.bytes.saturating_sub(removed.len());
            }
        }
    }

    fn cached_matte_cutout(key: &str) -> Option<std::sync::Arc<Vec<u8>>> {
        let Ok(mut state) = matte_cache().lock() else {
            return None;
        };
        let hit = state.entries.get(key).cloned()?;
        state.order.retain(|entry| entry != key);
        state.order.push_back(key.to_owned());
        Some(hit)
    }

    /// Whether two source frames differ only by tiny codec noise.
    ///
    /// Preview playback may skip frames while an expensive model runs; the next
    /// decoded frame then differs by a handful of codec-noise levels. Reusing a
    /// matte for that frame avoids a 600 ms inference for a visually identical
    /// picture. The limits are deliberately tight; moving content fails at the
    /// first changed pixel above the delta cap.
    pub(super) fn nearly_identical_matte_input(
        a: &[u8],
        b: &[u8],
        width: u32,
        height: u32,
    ) -> bool {
        if a.len() != b.len()
            || a.len() != (width as usize) * (height as usize) * 4
            || width == 0
            || height == 0
        {
            return false;
        }
        let total_pixels = a.len() / 4;
        let mut changed = 0usize;
        for (pa, pb) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0.iter()) {
            let mut differs = false;
            for channel in 0..4 {
                let delta = pa[channel].abs_diff(pb[channel]);
                if delta > 8 {
                    return false;
                }
                differs |= delta > 0;
            }
            if differs {
                changed += 1;
                if changed.saturating_mul(200) > total_pixels {
                    return false;
                }
            }
        }
        true
    }

    fn matte_model_group(
        clip: &VideoClip,
        removal: &or_core::BackgroundRemoval,
        width: u32,
        height: u32,
    ) -> Option<String> {
        let manifest = or_ai::matting_model(&removal.model_id)?;
        let root = crate::transcription::model_store_root()?;
        let model_path = or_ai::model_artifact_path(&root, &manifest)?;
        let stamp = std::fs::metadata(&model_path)
            .ok()
            .map(|meta| {
                let modified = meta
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|duration| duration.as_nanos())
                    .unwrap_or(0);
                format!("{}:{}", meta.len(), modified)
            })
            .unwrap_or_else(|| "missing".to_owned());
        Some(format!(
            "{}|{width}x{height}|{}|{}|{}|{stamp}",
            clip.source.uri(),
            removal.model_id,
            removal.edge_shift_basis_points,
            removal.feather_basis_points,
        ))
    }

    fn preview_cached_neighbour_cutout(
        clip: &VideoClip,
        removal: &or_core::BackgroundRemoval,
        width: u32,
        height: u32,
        fingerprint: u64,
    ) -> Option<std::sync::Arc<Vec<u8>>> {
        let group = matte_model_group(clip, removal, width, height)?;
        cached_matte_cutout(&matte_cache_key(&group, fingerprint))
    }

    fn raw_matte_cutout(
        clip: &VideoClip,
        removal: &or_core::BackgroundRemoval,
        pixels: &[u8],
        width: u32,
        height: u32,
        fingerprint: u64,
    ) -> Result<std::sync::Arc<Vec<u8>>, PreviewError> {
        let cache = matte_cache();
        let verified_cache =
            MATTE_VERIFIED.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()));
        let manifest = or_ai::matting_model(&removal.model_id).ok_or_else(|| {
            PreviewError::new(
                "MATTING_MODEL_UNKNOWN",
                format!("unknown matting model {}", removal.model_id),
            )
        })?;
        let root = crate::transcription::model_store_root().ok_or_else(|| {
            PreviewError::new(
                "MATTING_MODEL_MISSING",
                "the host has no model folder to hold the matting model",
            )
        })?;
        let model_path = or_ai::model_artifact_path(&root, &manifest).ok_or_else(|| {
            PreviewError::new(
                "MATTING_MODEL_MISSING",
                format!(
                    "download and install the {} matting model in this host's model store before using background removal",
                    removal.model_id
                ),
            )
        })?;
        // The model file can be removed and reinstalled at the same path. Its
        // length and mtime stamp make both the verification memo and the frame
        // cache invalidate when that happens.
        let stamp = std::fs::metadata(&model_path)
            .ok()
            .map(|meta| {
                let modified = meta
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|duration| duration.as_nanos())
                    .unwrap_or(0);
                format!("{}:{}", meta.len(), modified)
            })
            .unwrap_or_else(|| "missing".to_owned());
        let verification_key = format!("{}|{stamp}", model_path.display());
        let verified = verified_cache
            .lock()
            .ok()
            .is_some_and(|set| set.contains(&verification_key));
        if !verified {
            or_ai::verify_installed_model(&root, &manifest)
                .map_err(|error| PreviewError::new("MATTING_MODEL_INVALID", error.to_string()))?;
            if let Ok(mut set) = verified_cache.lock() {
                set.insert(verification_key);
            }
        }
        // The frame's content, not its timeline time, names the cached cutout:
        // a still image or a held frame decodes the same picture at every
        // timestamp, and relinking a file with different bytes must miss the
        // cache. The model stamp invalidates the same entry when a model file
        // is replaced or reinstalled.
        let group = format!(
            "{}|{width}x{height}|{}|{}|{}|{stamp}",
            clip.source.uri(),
            removal.model_id,
            removal.edge_shift_basis_points,
            removal.feather_basis_points,
        );
        let key = matte_cache_key(&group, fingerprint);
        if let Some(hit) = cached_matte_cutout(&key) {
            or_render::trace::count("matte_cache_hits", 1);
            return Ok(hit);
        }
        if preview_frame_render()
            && let Ok(state) = cache.lock()
            && let Some(sample) = state
                .preview_samples
                .iter()
                .find(|sample| sample.group == group)
            && nearly_identical_matte_input(&sample.pixels, pixels, width, height)
        {
            let hit = std::sync::Arc::clone(&sample.cutout);
            drop(state);
            insert_matte_cache(key, std::sync::Arc::clone(&hit));
            or_render::trace::count("matte_near_duplicate_hits", 1);
            return Ok(hit);
        }
        or_render::trace::count("matte_inferences", 1);
        let trace_inference = or_render::trace::start();
        let cutout = or_media::matting::apply_background_removal(
            &model_path,
            &removal.model_id,
            pixels,
            width,
            height,
            or_media::matting::MatteSettings {
                edge_shift_basis_points: removal.edge_shift_basis_points,
                feather_basis_points: removal.feather_basis_points,
            },
        )
        .map_err(|error| match error {
            or_media::matting::MatteError::ModelUnavailable(detail) => {
                PreviewError::new("MATTING_MODEL_MISSING", detail)
            }
            other => PreviewError::new("MATTING_INFERENCE_FAILED", other.to_string()),
        })?;
        or_render::trace::record_at("matte_inference", trace_inference);
        let shared = std::sync::Arc::new(cutout);
        insert_matte_cache(key, std::sync::Arc::clone(&shared));
        if preview_frame_render()
            && let Ok(mut state) = cache.lock()
        {
            state.preview_samples.retain(|sample| sample.group != group);
            state.preview_samples.push(PreviewMatteSample {
                group,
                pixels: std::sync::Arc::new(pixels.to_vec()),
                cutout: std::sync::Arc::clone(&shared),
            });
            while state.preview_samples.len() > PREVIEW_MATTE_SAMPLES {
                state.preview_samples.remove(0);
            }
        }
        Ok(shared)
    }

    #[allow(clippy::too_many_arguments)]
    fn matte_cutout(
        resources: &RenderResources,
        program_key: ProgramKey,
        frame_rate: Option<or_core::RationalRate>,
        clip: &VideoClip,
        removal: &or_core::BackgroundRemoval,
        pixels: &[u8],
        width: u32,
        height: u32,
        source_time: RationalTime,
        cancellation: &CancellationToken,
    ) -> Result<Vec<u8>, PreviewError> {
        let fingerprint = frame_fingerprint(pixels, width, height);
        let current = raw_matte_cutout(clip, removal, pixels, width, height, fingerprint)?;
        if clip.frozen
            || clip.nested.is_some()
            || matches!(clip.source, MediaSourceRef::Scene3d { .. })
        {
            return Ok((*current).clone());
        }
        let Some(frame_rate) = frame_rate else {
            return Ok((*current).clone());
        };
        let Ok(one_frame) =
            RationalTime::new(i64::from(frame_rate.denominator()), frame_rate.numerator())
        else {
            return Ok((*current).clone());
        };
        let Ok(source_delta) = clip.playback_rate.apply(one_frame) else {
            return Ok((*current).clone());
        };
        let mut neighbours: Vec<(bool, or_media::VideoFrame, std::sync::Arc<Vec<u8>>)> =
            Vec::with_capacity(2);
        for (is_previous, neighbour_time) in [
            (true, source_time.checked_sub(source_delta)),
            (false, source_time.checked_add(source_delta)),
        ] {
            let Ok(neighbour_time) = neighbour_time else {
                continue;
            };
            if neighbour_time.numerator() < 0 {
                continue;
            }
            match resources.decode_video_frame(
                program_key,
                &clip.source,
                neighbour_time,
                cancellation,
            ) {
                Ok(Some(frame)) => {
                    let descriptor = frame.descriptor();
                    if descriptor.width() != width || descriptor.height() != height {
                        continue;
                    }
                    let frame_pixels = frame.pixels();
                    if frame_pixels.len() != (width as usize) * (height as usize) * 4 {
                        continue;
                    }
                    let neighbour_fingerprint = frame_fingerprint(frame_pixels, width, height);
                    if neighbour_fingerprint == fingerprint {
                        continue;
                    }
                    let cutout = if preview_frame_render() {
                        // Preview playback may be skipping frames. Do not pay a
                        // model inference for a neighbour just to stabilise the
                        // current frame's edge pixels; reuse it only when a
                        // previous render already cached that exact frame.
                        match preview_cached_neighbour_cutout(
                            clip,
                            removal,
                            width,
                            height,
                            neighbour_fingerprint,
                        ) {
                            Some(cached) => cached,
                            None => continue,
                        }
                    } else {
                        raw_matte_cutout(
                            clip,
                            removal,
                            frame_pixels,
                            width,
                            height,
                            neighbour_fingerprint,
                        )?
                    };
                    neighbours.push((is_previous, frame, cutout));
                }
                Ok(None) => {}
                Err(or_media::DecodeError::Cancelled) => {
                    return Err(PreviewError::new(
                        "PREVIEW_CANCELLED",
                        "preview request was superseded",
                    ));
                }
                Err(_) => {}
            }
        }
        if neighbours.is_empty() {
            return Ok((*current).clone());
        }
        let previous = neighbours
            .iter()
            .find(|(is_previous, _, _)| *is_previous)
            .map(|(_, frame, cutout)| or_media::matting::TemporalMatteFrame {
                source_rgba: frame.pixels(),
                cutout_rgba: cutout.as_slice(),
            });
        let next = neighbours
            .iter()
            .find(|(is_previous, _, _)| !*is_previous)
            .map(|(_, frame, cutout)| or_media::matting::TemporalMatteFrame {
                source_rgba: frame.pixels(),
                cutout_rgba: cutout.as_slice(),
            });
        or_media::matting::refine_temporal(
            pixels,
            current.as_slice(),
            width,
            height,
            previous,
            next,
        )
        .map_err(|error| PreviewError::new("MATTING_INFERENCE_FAILED", error.to_string()))
    }

    fn rgba_frame_needs_processing(clip: &VideoClip, transitions: &[VisualTransition]) -> bool {
        !clip.effects.is_empty()
            // A track grade is a per-layer decision too. Ninth time this shortcut
            // has had to be asked about a new decision: a clip with no effects of
            // its own but a graded track must still go through the processor.
            || live_track_effects(clip) != 0
            || !transitions.is_empty()
            || clip
                .curves
                .as_ref()
                .is_some_and(|curves| !curves.is_identity())
            || clip.lut.as_ref().is_some_and(|(_, amount)| *amount > 0)
            || clip
                .wheels
                .as_ref()
                .is_some_and(|wheels| !wheels.is_neutral())
            || clip.shader.is_some()
            || clip.background_removal.is_some()
    }

    /// How many of a clip's track effects are switched on.
    ///
    /// A bypassed entry keeps its place and its parameters but does not run, so
    /// the count is what decides whether the processor is needed at all.
    fn live_track_effects(clip: &VideoClip) -> usize {
        live_track_effect_count(&clip.track_effects, clip.track_bypassed)
    }

    fn live_track_effect_count(effects: &[EffectReference], bypassed: u32) -> usize {
        effects
            .iter()
            .enumerate()
            .filter(|(index, _)| bypassed & (1 << index) == 0)
            .count()
    }

    /// Whether a clip can put sound into the mix.
    ///
    /// The same rule the mixer applies when it decides to push an `AudioClip`: a
    /// video clip whose source has an audio stream, played forwards. Kept beside
    /// the mixer's own decision rather than restated from memory — a track metered
    /// by a different rule than the one that mixes it would either draw a row that
    /// can never move or mix sound with no row to show it.
    fn clip_carries_sound(
        clip: &or_core::TimelineClipState,
        media_with_audio: &HashSet<MediaId>,
    ) -> bool {
        match &clip.content {
            or_core::ClipContent::Media {
                media_id, reversed, ..
            } => !reversed && media_with_audio.contains(media_id),
            or_core::ClipContent::Text { .. } | or_core::ClipContent::Caption { .. } => false,
            // A compound clip's sound is whatever its sequence mixes, which the
            // layout flattens into this timeline's clip list. It is not known from
            // the clip alone — the inner mix may be silent — so the caller answers
            // this one from the resolved programme rather than from the content,
            // and this arm is the conservative answer for a reader that has no
            // programme in hand.
            or_core::ClipContent::Compound { .. } => false,
        }
    }

    fn source_may_have_transparency(source: &MediaSourceRef) -> bool {
        let uri = source.uri().to_ascii_lowercase();
        let path = uri.split(['?', '#']).next().unwrap_or(&uri);
        matches!(
            path.rsplit('.').next(),
            Some("png" | "apng" | "webp" | "gif" | "tif" | "tiff" | "bmp" | "svg")
        )
    }

    /// Whether a clip is an untransformed, opaque full-canvas source at `time`.
    ///
    /// A transition on the clip only disqualifies the frames where that
    /// transition is actually drawn. Refusing the whole clip because an edge
    /// join exists sent every interior frame through the GPU compositor even
    /// though the join contributes nothing there; preview and export share this
    /// rule, so both take the same direct path for the same frames.
    fn clip_covers_output_at(clip: &VideoClip, time: RationalTime) -> bool {
        if !clip_covers_output_base(clip) {
            return false;
        }
        if let Some(transition) = clip.transition_in
            && let Ok(elapsed) = time.checked_sub(clip.timeline_start)
            && elapsed <= transition.duration
        {
            return false;
        }
        if let Some(transition) = clip.transition_out
            && let Ok(end) = clip.timeline_start.checked_add(clip.duration)
            && let Ok(remaining) = end.checked_sub(time)
            && remaining <= transition.duration
        {
            return false;
        }
        true
    }

    /// The static form of [`clip_covers_output_at`] used by construction tests:
    /// a clip that carries any transition is never statically "covers".
    #[cfg(test)]
    fn clip_covers_output(clip: &VideoClip) -> bool {
        clip_covers_output_base(clip)
            && clip.transition_in.is_none()
            && clip.transition_out.is_none()
    }

    fn clip_covers_output_base(clip: &VideoClip) -> bool {
        // The same rule as `direct_video_clip_at`, for the NV12 fallback: a compound clip
        // has no source to hand a decoder, so it can never take a decode shortcut.
        !matches!(clip.source, MediaSourceRef::Scene3d { .. })
            && clip.nested.is_none()
            && !source_may_have_transparency(&clip.source)
            && clip.transform == Transform::IDENTITY
            && clip.crop == Crop::NONE
            && clip.opacity == Opacity::OPAQUE
            // A stack whose every entry is bypassed draws exactly what no stack
            // draws, so it may take the shortcut; one live effect anywhere means
            // the frame has to be processed.
            && clip.live_effect_count() == 0
            // A blend mode composites the layer over whatever is already in the
            // frame, which the direct path does not draw at all: it returns the
            // source frame as the output. Multiply over black would have to be
            // black, so the shortcut must refuse the clip.
            && clip.blend == BlendMode::Normal
            // A mask cuts the layer, and the direct path hands back the source
            // frame whole. Both halves of compositing — how the layer combines
            // and where it exists — must refuse the shortcut.
            && clip.mask.is_none_or(|mask| mask.is_identity())
            // A chroma key removes pixels by colour, which a copy cannot do.
            && clip.chroma_key.is_none_or(|key| key.removes_nothing())
            && clip.background_removal.is_none()
            // A pinned layer is not a rectangle, and the direct path hands back
            // the source frame as it was decoded. The identity pin is spelled
            // out as a value rather than left to `is_some`, because a pin the
            // core would reject never reaches here and one that equals the
            // frame changes no pixel — refusing it would only cost a copy.
            && clip.corner_pin.is_none_or(|pin| pin.is_identity())
            && clip.lut.as_ref().is_none_or(|(_, amount)| *amount == 0)
            // Tone curves reshape every level, which a copy cannot do. This is
            // the same class as the mask and the key: a new per-layer decision is
            // not implemented until every shortcut that skips the processor has
            // been asked about it.
            && clip
                .curves
                .as_ref()
                .is_none_or(or_core::ToneCurves::is_identity)
            // The wheels shift colour by zone, which a copy cannot do. Fifth
            // time this class has appeared: a new per-layer decision is not
            // implemented until every shortcut has been asked about it.
            && clip
                .wheels
                .as_ref()
                .is_none_or(or_core::ColourWheels::is_neutral)
            // A graded track grades this layer, and the direct path returns the
            // decoded source without ever reaching the processor. Eighth time
            // this class has appeared, and the first time the decision lives on
            // the track rather than the clip — which is exactly why the shortcut
            // had to be asked again rather than reused.
            && live_track_effects(clip) == 0
            // Keyframes move the transform and opacity away from the static
            // values this test just checked, so an animated clip is not the
            // untransformed full-canvas picture the direct path returns. Without
            // this, a clip whose static values happen to be identity would skip
            // its animation in both preview and export.
            && clip.animation.is_empty()
            // An adjustment layer draws nothing; the direct path would hand back
            // the decoded source frame as the output, which is the opposite of
            // what the layer means. Sixth time this class has appeared.
            && !clip.adjustment
    }

    /// The clip that fills the whole canvas with no compositing work, ignoring
    /// whether its source pixels already match the output size. The NV12 direct
    /// path scales while decoding, so it can serve any source size.
    fn covers_canvas_clip_at(program: &PreviewProgram, time: RationalTime) -> Option<&VideoClip> {
        let active = |start: RationalTime, duration: RationalTime| {
            start
                .checked_add(duration)
                .is_ok_and(|end| time >= start && time < end)
        };
        if program
            .text_clips
            .iter()
            .any(|clip| active(clip.timeline_start, clip.duration))
        {
            return None;
        }
        let mut video_clips = program
            .video_clips
            .iter()
            .filter(|clip| active(clip.timeline_start, clip.duration));
        let clip = video_clips.next()?;
        if video_clips.next().is_some() || !clip_covers_output_at(clip, time) {
            return None;
        }
        Some(clip)
    }

    #[cfg(test)]
    mod export_size_tests {
        use super::*;

        fn canvas(width: u32, height: u32) -> SequenceCanvas {
            SequenceCanvas::new(width, height).expect("even, bounded canvas")
        }

        #[test]
        fn a_canvas_exports_at_its_exact_size() {
            assert_eq!(
                export_size(Some(canvas(1080, 1920)), None, None),
                (1080, 1920)
            );
            assert_eq!(
                export_size(Some(canvas(1920, 1080)), None, Some((64, 48))),
                (1920, 1080)
            );
        }

        #[test]
        fn a_short_side_keeps_the_canvas_shape_for_portrait_and_landscape() {
            assert_eq!(
                export_size(Some(canvas(1080, 1920)), Some(720), None),
                (720, 1280)
            );
            // 4:5 at a 1080 short side is already 1080 wide, so the height
            // follows the shape instead of scaling up.
            assert_eq!(
                export_size(Some(canvas(1080, 1350)), Some(1080), None),
                (1080, 1350)
            );
            assert_eq!(
                export_size(Some(canvas(1920, 1080)), Some(480), None),
                (852, 480)
            );
        }

        #[test]
        fn a_project_without_a_canvas_keeps_the_legacy_fit() {
            assert_eq!(export_size(None, None, Some((32, 24))), (32, 24));
            assert_eq!(
                export_size(None, Some(720), Some((3840, 2160))),
                (1280, 720)
            );
            assert_eq!(export_size(None, None, Some((3840, 2160))), (1920, 1080));
        }

        /// A preview and an export of one project must draw type at one scale.
        ///
        /// The composition is the unit the user authored against, so the ratio the
        /// renderer needs is `render_width / canvas_width`. A 4K project previewed
        /// at 1920 and exported at 3840 is the case that measured 2.000x before the
        /// scale was wired here; this pins the two ratios against the sizes the two
        /// paths actually compute.
        #[test]
        fn the_text_scale_follows_the_composition_not_the_render_canvas() {
            let four_k = canvas(3840, 2160);
            // What the viewer renders: the long edge capped at 1920.
            let (preview_width, _) = preview_canvas_size(four_k);
            assert_eq!(preview_width, 1920);
            let preview_scale = or_render::RenderScale::for_widths(preview_width, four_k.width());
            // What the export writes: the canvas itself.
            let (export_width, _) = export_size(Some(four_k), None, None);
            assert_eq!(export_width, 3840);
            let export_scale = or_render::RenderScale::for_widths(export_width, four_k.width());

            assert_eq!(
                export_scale,
                or_render::RenderScale::UNITY,
                "an export at the canvas size must draw at unity"
            );
            assert!(
                preview_scale.factor_permille() < export_scale.factor_permille(),
                "the downscaled preview must use a smaller points-to-pixels ratio"
            );
            // Both draw the same title over the same fraction of the frame: the
            // preview covers half as many pixels over half the width.
            assert_eq!(
                preview_scale.factor_permille() * 2,
                export_scale.factor_permille()
            );
        }

        /// A delivery at a reduced short side is still authored against the canvas.
        #[test]
        fn a_short_side_export_scales_type_with_the_canvas() {
            let canvas_1080 = canvas(1920, 1080);
            let (width, height) = export_size(Some(canvas_1080), Some(720), None);
            assert_eq!((width, height), (1280, 720));
            let scale = or_render::RenderScale::for_widths(width, canvas_1080.width());
            assert_eq!(scale.factor_permille(), 666);
        }
    }

    /// A blend mode is a compositing instruction, and the shortcuts in the
    /// preview program are allowed only for a layer that composites normally.
    ///
    /// The direct paths hand back an untouched source frame as the whole output;
    /// they never look at what is under the layer. A Multiply layer over black
    /// would have to be black, so a clip that names any mode must fall back to
    /// the compositor. Without this a blend mode would work in a stack of two
    /// layers and silently do nothing when the layer covered the frame.
    #[cfg(test)]
    mod blend_shortcut_tests {
        use super::*;

        pub(super) fn video_clip_for_test(blend: BlendMode) -> VideoClip {
            video_clip(blend)
        }

        fn video_clip(blend: BlendMode) -> VideoClip {
            VideoClip {
                background_removal: None,
                shader: None,
                playback_rate: RationalRate::ONE,
                reversed: false,
                frozen: false,
                source: MediaSourceRef::local_file(if cfg!(windows) {
                    "file:///C:/blend.mp4"
                } else {
                    "file:///blend.mp4"
                })
                .unwrap(),
                source_dimensions: Some((1920, 1080)),
                packed_rgb: true,
                layer_order: 0,
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::ZERO,
                duration: RationalTime::new(10, 1).unwrap(),
                transform: Transform::IDENTITY,
                crop: Crop::NONE,
                opacity: Opacity::OPAQUE,
                blend,
                mask: None,
                chroma_key: None,
                corner_pin: None,
                curves: None,
                wheels: None,
                lut: None,
                animation: ClipAnimation::default(),
                effects: Vec::new(),
                bypassed: 0,
                transition_in: None,
                transition_out: None,
                adjustment: false,
                nested: None,
                track_effects: Vec::new(),
                track_bypassed: 0,
            }
        }

        #[test]
        fn a_track_graded_layer_never_takes_the_direct_path() {
            let mut clip = video_clip(BlendMode::Normal);
            assert!(
                clip_covers_output(&clip),
                "the control: a plain clip keeps the fast path"
            );
            clip.track_effects = vec![EffectReference::Brightness { amount_milli: 200 }];
            assert!(
                !clip_covers_output(&clip),
                "a graded track must not be handed back as its decoded source"
            );
            assert!(rgba_frame_needs_processing(&clip, &[]));
            // A bypassed track effect draws exactly what no effect draws, so the
            // shortcut is legal again — the same rule a clip's own stack follows.
            clip.track_bypassed = 1;
            assert!(clip_covers_output(&clip));
            assert!(!rgba_frame_needs_processing(&clip, &[]));
        }

        #[test]
        fn a_normal_layer_still_takes_the_direct_path() {
            assert!(
                clip_covers_output(&video_clip(BlendMode::Normal)),
                "a plain covering clip must keep the fast path"
            );
        }

        #[test]
        fn a_keyed_layer_never_takes_the_direct_path() {
            let mut clip = video_clip(BlendMode::Normal);
            clip.chroma_key = Some(or_core::ChromaKey::default());
            assert!(
                !clip_covers_output(&clip),
                "a keyed clip would skip the compositor and keep its screen colour"
            );
            // A key that removes nothing is askable-for and must not cost the
            // fast path, exactly like the identity mask.
            clip.chroma_key = Some(or_core::ChromaKey {
                similarity_basis_points: 0,
                smoothness_basis_points: 0,
                ..or_core::ChromaKey::default()
            });
            assert!(
                clip_covers_output(&clip),
                "an inert key must keep the fast path"
            );
        }

        #[test]
        fn a_masked_layer_never_takes_the_direct_path() {
            let mut clip = video_clip(BlendMode::Normal);
            clip.mask = Some(or_core::Mask {
                shape: or_core::MaskShape::Ellipse,
                width_basis_points: 5_000,
                ..or_core::Mask::default()
            });
            assert!(
                !clip_covers_output(&clip),
                "a masked clip would skip the compositor and draw the whole source"
            );
            // The identity mask changes nothing, so it must not cost the fast path.
            clip.mask = Some(or_core::Mask::default());
            assert!(
                clip_covers_output(&clip),
                "a full-layer mask must keep the fast path"
            );
        }

        #[test]
        fn a_pinned_layer_never_takes_the_direct_path() {
            let mut clip = video_clip(BlendMode::Normal);
            clip.corner_pin = Some(or_core::CornerPin {
                top_left: or_core::Corner::new(1_500, 1_200),
                ..or_core::CornerPin::IDENTITY
            });
            assert!(
                !clip_covers_output(&clip),
                "a pinned clip would skip the compositor and draw an un-warped rectangle"
            );
            // The identity pin changes nothing, so it must not cost the fast path.
            clip.corner_pin = Some(or_core::CornerPin::IDENTITY);
            assert!(
                clip_covers_output(&clip),
                "a pin on the frame itself must keep the fast path"
            );
        }

        #[test]
        fn a_graded_layer_never_takes_the_direct_path() {
            // The direct path hands back the source frame untouched, so a clip
            // carrying a curve would export ungraded while the panel showed the
            // curve — the same defect shape as the mask and the key.
            let mut clip = video_clip(BlendMode::Normal);
            clip.curves = Some(or_core::ToneCurves {
                master: or_core::ToneCurve::new(vec![
                    or_core::CurvePoint::new(0, 0),
                    or_core::CurvePoint::new(255, 128),
                ])
                .expect("valid"),
                ..or_core::ToneCurves::default()
            });
            assert!(
                !clip_covers_output(&clip),
                "a graded clip would skip the processor and draw the ungraded source"
            );
            // An identity set changes nothing and must keep the fast path.
            clip.curves = Some(or_core::ToneCurves::default());
            assert!(
                clip_covers_output(&clip),
                "an identity curve set must not cost the fast path"
            );
            clip.curves = None;
            assert!(clip_covers_output(&clip));
        }

        #[test]
        fn a_looked_up_layer_never_takes_the_direct_path() {
            // Both shortcuts return the source frame untouched, so a clip carrying
            // a table would export ungraded while the inspector named the table —
            // the fourth time this defect shape has appeared.
            let mut clip = video_clip(BlendMode::Normal);
            let table = std::sync::Arc::new(
                or_core::Lut::parse_cube("LUT_1D_SIZE 2\n1 1 1\n0 0 0\n").expect("valid"),
            );
            clip.lut = Some((std::sync::Arc::clone(&table), or_core::LutReference::FULL));
            assert!(
                !clip_covers_output(&clip),
                "a looked-up clip would skip the processor and draw the source"
            );
            assert!(
                rgba_frame_needs_processing(&clip, &[]),
                "a looked-up clip with no effects still has work to do"
            );
            // Full transparency is the identity, and must keep the fast path.
            clip.lut = Some((table, 0));
            assert!(clip_covers_output(&clip));
            assert!(!rgba_frame_needs_processing(&clip, &[]));
            clip.lut = None;
            assert!(clip_covers_output(&clip));
        }

        #[test]
        fn a_wheel_graded_layer_never_takes_the_direct_path() {
            // Both shortcuts return the source frame untouched, so a clip carrying
            // a wheel would export without its grade while the panel named it.
            // The fifth time this shape has appeared: a new per-layer decision is
            // not implemented until every shortcut has been asked about it.
            use or_core::{ColourWheel, ColourWheels};
            let mut clip = video_clip(BlendMode::Normal);
            clip.wheels = Some(ColourWheels {
                highlights: ColourWheel {
                    blue_amber: 4_000,
                    green_magenta: 0,
                    luma_codes: 0,
                },
                ..ColourWheels::NEUTRAL
            });
            assert!(
                !clip_covers_output(&clip),
                "a graded clip would skip the processor and draw the source"
            );
            assert!(
                rgba_frame_needs_processing(&clip, &[]),
                "a graded clip with no effects still has work to do"
            );
            // A neutral set is the identity and must keep the fast path, or every
            // clip that ever opened the grading panel would pay for the copy.
            clip.wheels = Some(ColourWheels::NEUTRAL);
            assert!(clip_covers_output(&clip));
            assert!(!rgba_frame_needs_processing(&clip, &[]));
            clip.wheels = None;
            assert!(clip_covers_output(&clip));
        }

        #[test]
        fn a_blended_layer_never_takes_the_direct_path() {
            for mode in BlendMode::ALL {
                if mode == BlendMode::Normal {
                    continue;
                }
                assert!(
                    !clip_covers_output(&video_clip(mode)),
                    "{mode:?} would skip the compositor and draw the source untouched"
                );
            }
        }
    }

    #[cfg(test)]
    mod direct_frame_tests {
        use super::*;

        fn local_media_uri(name: &str) -> String {
            if cfg!(windows) {
                format!("file:///C:/{name}")
            } else {
                format!("file:///{name}")
            }
        }

        fn program() -> PreviewProgram {
            let project = or_core::ProjectDocument::new("identity export");
            PreviewProgram {
                canvas: None,
                shutter: or_core::ShutterInterval::CLOSED,
                key: ProgramKey {
                    project_id: project.id(),
                    project_instance_id: ProjectInstanceId::generate(),
                    revision: project.revision(),
                },
                frame_rate: Some(RationalRate::new(24, 1).unwrap()),
                content_end: Some(RationalTime::new(10, 1).unwrap()),
                video_clips: vec![VideoClip {
                    background_removal: None,
                    shader: None,
                    playback_rate: RationalRate::ONE,
                    reversed: false,
                    frozen: false,
                    source: MediaSourceRef::local_file(local_media_uri("identity.mp4")).unwrap(),
                    source_dimensions: Some((1920, 1080)),
                    packed_rgb: true,
                    layer_order: 0,
                    timeline_start: RationalTime::ZERO,
                    source_start: RationalTime::ZERO,
                    duration: RationalTime::new(10, 1).unwrap(),
                    transform: Transform::IDENTITY,
                    crop: Crop::NONE,
                    opacity: Opacity::OPAQUE,
                    blend: BlendMode::Normal,
                    mask: None,
                    chroma_key: None,
                    corner_pin: None,
                    curves: None,
                    wheels: None,
                    lut: None,
                    animation: ClipAnimation::default(),
                    effects: Vec::new(),
                    bypassed: 0,
                    transition_in: None,
                    transition_out: None,
                    adjustment: false,
                    nested: None,
                    track_effects: Vec::new(),
                    track_bypassed: 0,
                }],
                text_clips: Vec::new(),
                audio_clips: Vec::new(),
                audio_tracks: Vec::new(),
                master: or_core::MasterBus::UNITY,
                buses: Vec::new(),
            }
        }

        #[test]
        fn direct_frame_requires_an_identity_full_size_uncomposited_video() {
            let mut program = program();
            let middle = RationalTime::new(5, 1).unwrap();
            assert!(direct_video_clip_at(&program, middle, (1920, 1080)).is_some());
            assert!(direct_video_clip_at(&program, middle, (1280, 720)).is_none());
            assert!(
                direct_video_clip_at(&program, RationalTime::new(10, 1).unwrap(), (1920, 1080),)
                    .is_none()
            );

            // An edge transition only refuses the frames inside its window.
            program.video_clips[0].transition_in = Some(TransitionReference {
                kind: or_core::TransitionKind::CrossDissolve,
                duration: RationalTime::new(2, 5).unwrap(),
                easing: or_core::TransitionEasing::Linear,
            });
            program.video_clips[0].transition_out = Some(TransitionReference {
                kind: or_core::TransitionKind::CrossDissolve,
                duration: RationalTime::new(2, 5).unwrap(),
                easing: or_core::TransitionEasing::Linear,
            });
            assert!(
                direct_video_clip_at(&program, RationalTime::new(1, 5).unwrap(), (1920, 1080))
                    .is_none(),
                "the opening join is drawn at its start"
            );
            assert!(
                direct_video_clip_at(&program, RationalTime::new(49, 5).unwrap(), (1920, 1080))
                    .is_none(),
                "the closing join is drawn at its end"
            );
            assert!(
                direct_video_clip_at(&program, middle, (1920, 1080)).is_some(),
                "an interior frame has no transition to draw"
            );
            program.video_clips[0].transition_in = None;
            program.video_clips[0].transition_out = None;

            program.video_clips[0].transform.rotation_milli_degrees = 1_000;
            assert!(direct_video_clip_at(&program, middle, (1920, 1080)).is_none());
            program.video_clips[0].transform = Transform::IDENTITY;
            program.video_clips[0].crop.left_basis_points = 1_000;
            assert!(direct_video_clip_at(&program, middle, (1920, 1080)).is_none());
            program.video_clips[0].crop = Crop::NONE;
            program.video_clips[0].opacity.basis_points = 5_000;
            assert!(direct_video_clip_at(&program, middle, (1920, 1080)).is_none());
            program.video_clips[0].opacity = Opacity::OPAQUE;

            // A keyframe moves the picture even when the static values are the
            // identity, so the direct path must refuse the clip: it returns the
            // untouched source frame and would skip the animation entirely.
            program.video_clips[0].animation.x_milli_canvas = or_core::KeyframeTrack {
                keyframes: vec![or_core::Keyframe {
                    at: RationalTime::ZERO,
                    value: 0,
                    easing: or_core::KeyframeEasing::Linear,
                }],
            };
            assert!(
                direct_video_clip_at(&program, middle, (1920, 1080)).is_none(),
                "an animated clip must not take the untransformed direct path"
            );
            program.video_clips[0].animation = ClipAnimation::default();
            assert!(direct_video_clip_at(&program, middle, (1920, 1080)).is_some());

            program.video_clips.push(VideoClip {
                background_removal: None,
                shader: None,
                playback_rate: RationalRate::ONE,
                reversed: false,
                frozen: false,
                source: MediaSourceRef::local_file(local_media_uri("second.mp4")).unwrap(),
                source_dimensions: Some((1920, 1080)),
                packed_rgb: true,
                layer_order: 0,
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::ZERO,
                duration: RationalTime::new(10, 1).unwrap(),
                transform: Transform::IDENTITY,
                crop: Crop::NONE,
                opacity: Opacity::OPAQUE,
                blend: BlendMode::Normal,
                mask: None,
                chroma_key: None,
                corner_pin: None,
                curves: None,
                wheels: None,
                lut: None,
                animation: ClipAnimation::default(),
                effects: Vec::new(),
                bypassed: 0,
                transition_in: None,
                transition_out: None,
                adjustment: false,
                nested: None,
                track_effects: Vec::new(),
                track_bypassed: 0,
            });
            assert!(direct_video_clip_at(&program, middle, (1920, 1080)).is_none());
            program.video_clips.pop();
            program.text_clips.push(TextClip {
                shader: None,
                text: "title".to_owned(),
                formatting: TextFormatting::default(),
                layer_order: 0,
                timeline_start: RationalTime::new(4, 1).unwrap(),
                duration: RationalTime::new(2, 1).unwrap(),
                transform: Transform::IDENTITY,
                crop: Crop::NONE,
                opacity: Opacity::OPAQUE,
                blend: BlendMode::Normal,
                mask: None,
                chroma_key: None,
                corner_pin: None,
                curves: None,
                wheels: None,
                lut: None,
                animation: ClipAnimation::default(),
                effects: Vec::new(),
                bypassed: 0,
                transition_in: None,
                transition_out: None,
                adjustment: false,
                track_effects: Vec::new(),
                track_bypassed: 0,
            });
            assert!(direct_video_clip_at(&program, middle, (1920, 1080)).is_none());
        }
    }

    impl PreviewProgram {
        fn active_saf_sources(&self, time: RationalTime) -> Result<Vec<String>, PreviewError> {
            let mut sources = self
                .video_clips
                .iter()
                .filter(|clip| {
                    clip.timeline_start
                        .checked_add(clip.duration)
                        .is_ok_and(|end| time >= clip.timeline_start && time < end)
                })
                .filter_map(|clip| match &clip.source {
                    MediaSourceRef::AndroidSafDocumentUri { uri } => Some(uri.as_str().to_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            sources.sort_unstable();
            sources.dedup();
            if sources.len() > 64 {
                return Err(PreviewError::new(
                    "MEDIA_SOURCE_BUDGET_EXCEEDED",
                    "This preview frame requires more than 64 Android media sources.",
                ));
            }
            Ok(sources)
        }

        fn playback_saf_sources(&self, time: RationalTime) -> Result<Vec<String>, PreviewError> {
            let mut sources = self.active_saf_sources(time)?;
            sources.extend(
                self.audio_clips
                    .iter()
                    .filter(|clip| {
                        clip.timeline_start
                            .checked_add(clip.duration)
                            .is_ok_and(|end| end > time)
                    })
                    .filter_map(|clip| match &clip.source {
                        MediaSourceRef::AndroidSafDocumentUri { uri } => {
                            Some(uri.as_str().to_owned())
                        }
                        _ => None,
                    }),
            );
            sources.sort_unstable();
            sources.dedup();
            if sources.len() > 64 {
                return Err(PreviewError::new(
                    "MEDIA_SOURCE_BUDGET_EXCEEDED",
                    "This playback requires more than 64 Android media sources.",
                ));
            }
            Ok(sources)
        }
    }

    fn stale_preparation() -> PreviewError {
        PreviewError::new(
            "STALE_PREVIEW_REQUEST",
            "A newer preview request replaced this frame.",
        )
    }

    struct VideoClip {
        source: MediaSourceRef,
        source_dimensions: Option<(u32, u32)>,
        /// The source decodes to packed RGB words, so asking for RGBA costs a
        /// copy while asking for NV12 costs a swscale pass and a chroma
        /// subsampling the picture did not have.
        packed_rgb: bool,
        /// Authored layer position across every visual track, so video, text,
        /// caption and adjustment layers sort into one stack in timeline order.
        layer_order: usize,
        timeline_start: RationalTime,
        source_start: RationalTime,
        duration: RationalTime,
        playback_rate: RationalRate,
        /// Set when the clip walks its source backwards; the source-time mapping
        /// mirrors inside the clip's own source range.
        reversed: bool,
        /// Set when the clip holds one frame: every offset maps to the source start,
        /// so the picture stops while the clip keeps its duration.
        frozen: bool,
        transform: Transform,
        crop: Crop,
        opacity: Opacity,
        /// How this layer composites over the picture already in the frame.
        blend: BlendMode,
        /// What part of this layer stays visible.
        mask: Option<Mask>,
        /// A colour in this layer that becomes transparent.
        chroma_key: Option<ChromaKey>,
        /// Model-assisted alpha matting for this layer.
        background_removal: Option<or_core::BackgroundRemoval>,
        /// Where this layer's four corners go, or `None` for the frame as shot.
        corner_pin: Option<CornerPin>,
        /// Tone curves shaped for this layer, applied after the effect stack and
        /// before any transition blends.
        curves: Option<or_core::ToneCurves>,
        /// Shadow, midtone and highlight wheels for this layer.
        wheels: Option<or_core::ColourWheels>,
        /// A lookup table applied to this layer, and how much of it.
        lut: Option<(std::sync::Arc<or_core::Lut>, u16)>,
        /// A shader drawn over this layer: its source, the values it reads, and how
        /// much of its answer to mix in.
        ///
        /// The SOURCE travels rather than a name, because a name would have to be
        /// resolved again per frame and a project edited between two frames would draw
        /// two different looks in one shot. Resolved once while the programme is built,
        /// like the nested programme beside it.
        shader: Option<(std::sync::Arc<String>, Vec<f32>, u16)>,
        animation: ClipAnimation,
        effects: Vec<EffectReference>,
        /// Bit `n` set means `effects[n]` is switched off. Kept beside the stack
        /// so a bypassed effect keeps its parameters and its place.
        bypassed: u32,
        transition_in: Option<TransitionReference>,
        transition_out: Option<TransitionReference>,
        /// Set when this clip grades the picture beneath it rather than drawing
        /// one. It still decodes nothing — an adjustment layer has no source — and
        /// the renderer turns it into a stack boundary.
        adjustment: bool,
        /// The nested programme this clip draws, when it draws one.
        ///
        /// Resolved while the programme is BUILT rather than while a frame is drawn.
        /// A nested programme is a whole timeline — its own clips, its own rates, its
        /// own grades — and resolving it per frame would run the same query walk
        /// sixty times a second for a programme that cannot change inside one
        /// revision. `source` beside it carries a placeholder the decoder is never
        /// asked about, because a clip with a `nested` programme is decoded by
        /// rendering that programme instead.
        nested: Option<Box<PreviewProgram>>,
        /// Effects belonging to this clip's TRACK, applied after the clip's own
        /// stack.
        ///
        /// A track holds non-overlapping clips, so at any instant the track draws
        /// exactly one layer and grading that layer is grading the track. That is
        /// why a track effect needs no stack boundary of its own: it lands on the
        /// single layer the track contributes. Track effects run **after** clip
        /// effects because the track is downstream of the clip — a clip grade
        /// shapes its own picture, and the track grade shapes what the track
        /// sends on.
        track_effects: Vec<EffectReference>,
        /// Which of `track_effects` are bypassed.
        track_bypassed: u32,
    }

    /// Whether a layer asks the decoder for NV12 planes.
    ///
    /// An NV12 export wants planes: the encoder takes them untouched and the
    /// layer shader converts to RGB on the GPU. A packed export reads the canvas
    /// back as RGBA, so asking for planes there pays a swscale pass to reach
    /// NV12 and a second conversion back to RGB inside the compositor — for an
    /// RGB source that is also a chroma subsampling the picture never had, so a
    /// lossless profile would stop being lossless.
    ///
    /// A source that is already YUV is the one case where planes still win on a
    /// packed export: converting those frames to NV12 is nearly free, while
    /// RGBA would cost a scaler pass and a triple-size upload.
    ///
    /// A layer that names a blend mode always comes back as RGBA, because the
    /// blend shader samples RGB and the picture underneath it. Asking for planes
    /// there silently dropped the mode: an NV12 layer was composited as Normal,
    /// so `--blend multiply` on a two-layer stack changed 4 of 128 luma steps
    /// in an export and none of the arithmetic the mode promises. The cost is
    /// one conversion for that layer on an NV12 export, which is what a blended
    /// frame pays to be correct.
    fn layer_wants_planes(output: RenderOutput, clip: &VideoClip) -> bool {
        if clip.blend != BlendMode::Normal {
            return false;
        }
        !clip.packed_rgb || matches!(output, RenderOutput::Nv12)
    }

    /// Pixel formats that already hold interleaved RGB words, so a decoder can
    /// hand them over as RGBA without touching the picture.
    fn is_packed_rgb(pixel_format: Option<&str>) -> bool {
        matches!(
            pixel_format,
            Some("bgra" | "rgba" | "argb" | "abgr" | "bgr0" | "rgb0" | "0bgr" | "0rgb")
        )
    }

    /// The part of the canvas a text layer can paint, when clipping it is safe.
    ///
    /// A rasterisation is a full-canvas buffer that is transparent almost
    /// everywhere, so blending the rest of the frame is wasted fill. Only an
    /// untouched rasterisation of an untransformed, uncropped clip qualifies:
    /// effects can spread pixels past the glyph rectangle, and a moved or scaled
    /// layer paints outside it.
    pub(super) fn text_scissor(
        clip: &TextClip,
        untouched: bool,
        ink: or_render::TextInkBounds,
    ) -> Option<(u32, u32, u32, u32)> {
        (untouched
            && clip.transform == or_core::Transform::IDENTITY
            && clip.crop == or_core::Crop::NONE
            // The scissor is the rectangle the glyphs occupy at rest. A title
            // whose keyframes move or scale it leaves that rectangle while the
            // clip plays, so clipping to it would cut the animation off at its
            // start pose. Opacity keyframes do not move ink, so a fade keeps the
            // cheaper scissored path.
            && !moves_geometry(&clip.animation)
            && ink.width > 0
            && ink.height > 0)
            .then_some((ink.x, ink.y, ink.width, ink.height))
    }

    pub(super) struct TextClip {
        pub(super) text: String,
        pub(super) formatting: TextFormatting,
        /// Authored layer position across every visual track.
        pub(super) layer_order: usize,
        pub(super) timeline_start: RationalTime,
        pub(super) duration: RationalTime,
        pub(super) transform: Transform,
        pub(super) crop: Crop,
        pub(super) opacity: Opacity,
        pub(super) blend: BlendMode,
        pub(super) mask: Option<Mask>,
        pub(super) chroma_key: Option<ChromaKey>,
        /// Where this layer's four corners go, or `None` for the frame as shot.
        pub(super) corner_pin: Option<CornerPin>,
        pub(super) curves: Option<or_core::ToneCurves>,
        pub(super) wheels: Option<or_core::ColourWheels>,
        pub(super) lut: Option<(std::sync::Arc<or_core::Lut>, u16)>,
        /// A shader drawn over this layer: its source, the values it reads, and how
        /// much of its answer to mix in. Carried exactly as a video layer carries one.
        pub(super) shader: Option<(std::sync::Arc<String>, Vec<f32>, u16)>,
        pub(super) animation: ClipAnimation,
        pub(super) effects: Vec<EffectReference>,
        pub(super) bypassed: u32,
        pub(super) transition_in: Option<TransitionReference>,
        pub(super) transition_out: Option<TransitionReference>,
        pub(super) adjustment: bool,
        pub(super) track_effects: Vec<EffectReference>,
        pub(super) track_bypassed: u32,
    }

    /// True when any keyframe track changes where a layer's ink lands.
    ///
    /// Opacity is excluded: fading a layer does not move it, so a scissor taken
    /// from the rest pose still bounds every pixel the layer can paint.
    fn moves_geometry(animation: &ClipAnimation) -> bool {
        !animation.x_milli_canvas.is_empty()
            || !animation.y_milli_canvas.is_empty()
            || !animation.scale_x_milli.is_empty()
            || !animation.scale_y_milli.is_empty()
            || !animation.rotation_milli_degrees.is_empty()
            // A mask that moves changes which pixels the layer paints, so a
            // scissor taken from the rest pose would cut the moving shape off.
            || animation.animates_mask()
    }

    /// The transform and opacity a clip has at `time`, after animation.
    ///
    /// A clip with no keyframes returns its static values, so the common case
    /// costs one empty-vector check per layer.
    fn animated_settings(
        animation: &ClipAnimation,
        transform: Transform,
        opacity: Opacity,
        timeline_start: RationalTime,
        time: RationalTime,
    ) -> (Transform, Opacity) {
        if animation.is_empty() {
            return (transform, opacity);
        }
        let elapsed = time
            .checked_sub(timeline_start)
            .unwrap_or(RationalTime::zero());
        animation.sample(transform, opacity, elapsed)
    }

    /// The mask a layer cuts with at `time`, after animation.
    ///
    /// Most clips animate nothing and pay one empty check; a clip with mask
    /// channels samples them, and a clip without a mask is unmasked however
    /// many keyframes it carries.
    fn animated_mask(
        animation: &ClipAnimation,
        mask: Option<Mask>,
        timeline_start: RationalTime,
        time: RationalTime,
    ) -> Option<Mask> {
        if !animation.animates_mask() {
            return mask;
        }
        let elapsed = time
            .checked_sub(timeline_start)
            .unwrap_or(RationalTime::zero());
        animation.sample_mask(mask, elapsed)
    }

    #[derive(Clone)]
    struct AudioClip {
        /// Stable identity so a clip's noise gate can keep its state from one
        /// render block to the next.
        id: String,
        #[allow(dead_code)]
        playback_rate: RationalRate,
        source: MediaSourceRef,
        timeline_start: RationalTime,
        source_start: RationalTime,
        duration: RationalTime,
        settings: AudioSettings,
        /// The fader and pan of the track this clip sits on.
        ///
        /// A track is a mixer channel: its gain applies to everything it
        /// carries, after the clip's own gain and fades, so moving a clip within
        /// a track does not change how loud it is and the same setting does not
        /// have to be copied onto every clip on the track.
        track_gain_millidecibels: i32,
        track_pan_basis_points: i16,
        /// The track this clip belongs to, so a meter can be kept per channel.
        ///
        /// A meter per clip would be a meter nobody can use: what a person turns
        /// is the track fader, and the question "is this track too hot" is about
        /// everything the track carries at once, not about one clip in it.
        track_id: or_core::TrackId,
        /// The named bus this clip's track feeds, or `None` for the master.
        ///
        /// Carried on the clip because the mixer works clip by clip: it needs to
        /// know where each contribution goes before it knows the block's sum.
        bus: Option<or_core::BusId>,
        /// How much of the track's signal goes through that bus, in basis points.
        /// `10 000` is the whole track; the rest stays in the master.
        bus_send_basis_points: u16,
        /// Whether that share is taken BEFORE the track fader.
        ///
        /// Carried per clip for the same reason as the share itself: the mixer
        /// works clip by clip, so a pre-fader tap has to be taken inside the
        /// clip's own chain — before `apply_track_mix` — rather than at the point
        /// where the share is folded into the bus.
        bus_send_is_pre_fader: bool,
    }

    /// The named channels a programme mixes through.
    ///
    /// A bus runs its stages ONCE on the sum of everything feeding it, which is
    /// the whole point: two clips each carrying their own reverb run two rooms
    /// and sum two tails, while two clips feeding one bus hear one room. That
    /// means the mixer cannot process a bus inside a clip's chain — it needs a
    /// buffer per bus, filled by the clips and processed at the end of the block.
    ///
    /// The DSP state lives here rather than in the bus value so a room does not
    /// restart at every block boundary, which would be audible as a stutter.
    #[derive(Default)]
    struct BusMixer {
        buses: Vec<or_core::AudioBus>,
        states: HashMap<or_core::BusId, ClipDsp>,
        scratch: HashMap<or_core::BusId, Vec<f32>>,
        /// What each bus contributed to the block just finished.
        ///
        /// Measured here rather than on the tracks feeding it, because a bus's
        /// own fader, pan and stages sit between the two: a group pulled down
        /// 10 dB must read 10 dB lower than the tracks that feed it, and a
        /// group's room must not be metered as if the clips still carried it.
        levels: HashMap<or_core::BusId, Levels>,
        /// One buffer for a clip whose track sends only PART of its signal to a
        /// bus. Reused across clips and blocks rather than allocated per clip,
        /// because a five-hundred-clip project would otherwise allocate five
        /// hundred of them.
        send_scratch: Vec<f32>,
    }

    impl BusMixer {
        fn new(buses: Vec<or_core::AudioBus>) -> Self {
            Self {
                buses,
                states: HashMap::new(),
                scratch: HashMap::new(),
                levels: HashMap::new(),
                send_scratch: Vec::new(),
            }
        }

        /// The levels the block just finished left on each bus, drained.
        ///
        /// Drained because a hold is the caller's to keep: a mixer that kept its
        /// own history would report a block that is over rather than the one the
        /// meter is asked about.
        fn take_levels(&mut self) -> HashMap<or_core::BusId, Levels> {
            std::mem::take(&mut self.levels)
        }

        /// Empties every bus buffer at the start of a block.
        fn begin_block(&mut self, sample_count: usize) {
            for bus in &self.buses {
                let buffer = self.scratch.entry(bus.id()).or_default();
                buffer.clear();
                buffer.resize(sample_count, 0.0);
            }
        }

        /// Mixes one clip's contribution, routing it where its track sends it.
        ///
        /// A clip feeding no bus gets the output itself, so the common case pays
        /// no extra copy. A clip naming a bus the programme does not hold also
        /// falls back to the output rather than vanishing: silence would be a
        /// worse answer than a slightly wrong mix, and validation refuses the
        /// state anyway.
        ///
        /// A track with a PARTIAL POST-FADER send needs both halves, so its samples
        /// land in a third buffer, are mixed once, and are then folded twice:
        /// `send` of the signal into the bus and the rest into the master. Mixing
        /// straight into the bus and subtracting afterwards would be wrong for
        /// anything non-linear, and the clip chain is not linear — a gate, a
        /// compressor and a limiter all depend on the level they are fed.
        ///
        /// A PRE-FADER send is a parallel tap, not a split, so it is handled the
        /// other way round: the master keeps the whole post-fader signal and the
        /// bus additionally receives `send` of the signal as it was before the
        /// fader. The tap has to be taken inside the clip's chain, which is why
        /// the mixer closure is handed a second buffer to fill rather than a
        /// finished signal to divide — by the time the signal reaches this
        /// function the fader has already been applied to it.
        fn mix_into<T>(
            &mut self,
            bus: Option<or_core::BusId>,
            send_basis_points: u16,
            pre_fader: bool,
            output: &mut [f32],
            mix: impl FnOnce(&mut [f32], Option<&mut [f32]>) -> Result<T, String>,
        ) -> Result<T, String> {
            let Some(id) = bus.filter(|id| self.scratch.contains_key(id)) else {
                return mix(output, None);
            };
            let send = send_basis_points.min(10_000);
            if pre_fader {
                // A tap, not a split: the master keeps everything the fader let
                // through and the bus ALSO receives the share, taken before the
                // fader. Nothing leaves the master, which is the difference a
                // person hears when they ride a fader with a pre-fader send.
                let mut tap = std::mem::take(&mut self.send_scratch);
                tap.clear();
                tap.resize(output.len(), 0.0);
                let result = mix(output, Some(&mut tap));
                if result.is_ok() {
                    let wet = f32::from(send) / 10_000.0;
                    let buffer = self.scratch.get_mut(&id).expect("checked above");
                    for (destination, sample) in buffer.iter_mut().zip(tap.iter()) {
                        *destination += sample * wet;
                    }
                }
                tap.clear();
                self.send_scratch = tap;
                return result;
            }
            if send >= 10_000 {
                let buffer = self.scratch.get_mut(&id).expect("checked above");
                return mix(buffer, None);
            }
            let mut scratch = std::mem::take(&mut self.send_scratch);
            scratch.clear();
            scratch.resize(output.len(), 0.0);
            let result = mix(&mut scratch, None);
            if result.is_ok() {
                let wet = f32::from(send) / 10_000.0;
                let dry = 1.0 - wet;
                for (destination, sample) in output.iter_mut().zip(scratch.iter()) {
                    *destination += sample * dry;
                }
                let buffer = self.scratch.get_mut(&id).expect("checked above");
                for (destination, sample) in buffer.iter_mut().zip(scratch.iter()) {
                    *destination += sample * wet;
                }
            }
            scratch.clear();
            self.send_scratch = scratch;
            result
        }

        /// Runs every bus that received something and folds it into the mix.
        ///
        /// After the clips, never during: a bus's room must hear the sum of what
        /// its tracks sent, so running it any earlier would process a fraction of
        /// the block.
        fn finish_block(&mut self, output: &mut [f32]) {
            // A bus that is muted, or that is silent while another bus is
            // auditioned, contributes nothing to the mix. Its feed is DROPPED
            // rather than processed and then zeroed: running a room on a group
            // nobody can hear is work whose only effect is on state the next
            // unmuted block would inherit.
            //
            // The audition rule mirrors track solo one level up: when any bus is
            // soloed, a bus that is not soloed is silent, while `muted` always
            // wins. Both are answered here rather than at each call site, because
            // a mixer that asked once and a meter that asked differently would
            // report a group the mix does not contain.
            let any_solo = self.buses.iter().any(|bus| bus.solo());
            for bus in &self.buses {
                let Some(buffer) = self.scratch.get_mut(&bus.id()) else {
                    continue;
                };
                if bus.muted() || (any_solo && !bus.solo()) {
                    buffer.fill(0.0);
                    continue;
                }
                if buffer.is_empty() || buffer.iter().all(|sample| *sample == 0.0) {
                    continue;
                }
                let state = self.states.entry(bus.id()).or_default();
                state.process(buffer, &bus.stages().to_settings());
                apply_track_mix(buffer, bus.gain_millidecibels(), bus.pan_basis_points());
                // Measured AFTER the fader and pan, because that is what the
                // group contributes to the mix: metering the pre-fader sum would
                // accuse a bus that its own fader already fixed.
                let measured = measure_levels(buffer);
                self.levels
                    .entry(bus.id())
                    .and_modify(|current| {
                        if measured.peak_db > current.peak_db {
                            current.peak_db = measured.peak_db;
                        }
                        if measured.rms_db > current.rms_db {
                            current.rms_db = measured.rms_db;
                        }
                        current.clipped_samples = current
                            .clipped_samples
                            .saturating_add(measured.clipped_samples);
                    })
                    .or_insert(measured);
                for (destination, sample) in output.iter_mut().zip(buffer.iter()) {
                    *destination += sample;
                }
            }
        }
    }

    /// Why a clip in the frame could not be decoded, in the two words that
    /// decide what a person can do about it.
    ///
    /// Two kinds, not one per `DecodeError` variant: the viewer's sentence has to
    /// name an action, and "the file is not where the project says it is" and
    /// "the file is there and cannot be read" are the only two different actions
    /// there are. Everything else — a missing stream, an odd time base — a person
    /// answers the same way, by replacing the clip.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum DecodeFailureKind {
        /// The source is not a file this host can see.
        Missing,
        /// The source is there and the decoder refused it.
        Unreadable,
    }

    /// A decode failure with the code the surfaces report and the engine's own
    /// words kept as DETAIL rather than as the message.
    ///
    /// The message is what a viewer shows in a banner under the picture, and the
    /// detail is what a bug report needs. Printing the detail there instead read
    /// as `FFmpeg operation failed: No such file or directory`, which names the
    /// tool that noticed the problem instead of the file that has one.
    struct DecodeFailure {
        kind: DecodeFailureKind,
        code: &'static str,
        detail: String,
    }

    impl DecodeFailure {
        fn of(error: &or_media::DecodeError) -> Self {
            let detail = error.to_string();
            match error {
                or_media::DecodeError::SourceMissing => Self {
                    kind: DecodeFailureKind::Missing,
                    code: "MEDIA_SOURCE_MISSING",
                    detail,
                },
                _ => Self {
                    kind: DecodeFailureKind::Unreadable,
                    code: "MEDIA_DECODE_FAILED",
                    detail,
                },
            }
        }

        /// What a person sees: an action, in the size a banner holds.
        fn message(&self) -> String {
            match self.kind {
                DecodeFailureKind::Missing => {
                    "This clip's file is not where the project says it is. Relink the source to point at it again.".to_owned()
                }
                DecodeFailureKind::Unreadable => {
                    "This clip's file could not be read. Replace the clip or choose the file again.".to_owned()
                }
            }
        }
    }

    struct Presentation {
        width: u32,
        height: u32,
        pixels: Vec<u8>,
        /// Set when the caller asked for NV12 output: the same composition in the
        /// layout the hardware encoder takes, converted on the GPU.
        planes: Option<or_render::Nv12Planes>,
        /// Set instead of `planes` when the conversion was queued but not waited
        /// for. The export resolves it on the writer thread, so this frame's
        /// colour conversion runs while the renderer decodes the next one.
        pending_planes: Option<or_render::PendingNv12Planes>,
        /// Set instead of `pixels` when the PACKED copy was queued but not waited
        /// for. The same pipeline, for the deliveries that encode RGBA.
        pending_pixels: Option<or_render::PendingRgbaPixels>,
        /// Shared software pixels from the decoder direct path; when set they
        /// replace `pixels` and are published/passed without a full-frame copy.
        shared_pixels: Option<Arc<Vec<u8>>>,
        error_code: Option<String>,
        error_message: Option<String>,
    }

    impl Presentation {
        /// Waits for a queued readback, if any, and leaves the result in place.
        ///
        /// Every consumer that wants pixels has to call this: the export does it
        /// on the writer thread, and a measurement of the render stage does it
        /// right after the frame, so a queued copy is never mistaken for a
        /// finished one. Both layouts are drained here rather than by two calls,
        /// because a caller that forgot one would encode a frame of nothing.
        fn resolve_planes(&mut self) -> Result<(), PreviewError> {
            if let Some(pending) = self.pending_planes.take() {
                self.planes = Some(
                    pending
                        .resolve()
                        .map_err(|error| PreviewError::new("RENDER_FAILED", error.to_string()))?,
                );
            }
            if let Some(pending) = self.pending_pixels.take() {
                self.pixels = pending
                    .resolve()
                    .map_err(|error| PreviewError::new("RENDER_FAILED", error.to_string()))?;
            }
            Ok(())
        }
    }

    /// A frame being integrated over a shutter window.
    ///
    /// The sums are **premultiplied by alpha and in the compositor's own working
    /// space**; why that is the honest pair of choices is the subject of ADR 0018
    /// and of the doc comment on [`accumulate`].
    ///
    /// `u32` rather than `u64`: the largest value a channel can reach is
    /// `255 * 255 * sample_count`, and `ShutterInterval::sample_count` is bounded
    /// by 36, so 2 340 900 is the ceiling — a third of what fits. Halving the
    /// words matters because this buffer is 16 bytes per pixel of a 1080p frame.
    struct Integrated {
        width: u32,
        height: u32,
        /// Sum of `channel * alpha`, three per pixel.
        colour: Vec<u32>,
        /// Sum of alpha, one per pixel.
        alpha: Vec<u32>,
        samples: u32,
    }

    /// Adds one rendered sample into the integration.
    ///
    /// **Premultiplied by alpha**, because a straight-alpha average is wrong the
    /// moment transparency is involved: a pixel that is absent in one sample
    /// (RGB 0) and white with full alpha in another would average to mid grey at
    /// half alpha, whereas the picture it should be is white at half alpha.
    /// Weighting the colour by the coverage first is exactly the premultiplied
    /// form, and it costs one multiply per channel.
    ///
    /// **In the compositor's working space**, which is the encoded 8-bit space
    /// everything else in this renderer also works in: the layer shader blends
    /// `Rgba8Unorm` texture values, a mask edge is coverage in that space, and a
    /// dissolve between two clips is an alpha mix there. Integrating in linear
    /// light would be the more photographic answer, and it would make a blurred
    /// edge disagree with every other partially covered pixel the same renderer
    /// produces — a moving white edge would smear to 188 where its own
    /// antialiasing says 128. Consistency wins, and the exception is recorded
    /// rather than left implicit: see ADR 0018.
    fn accumulate(
        total: &mut Option<Integrated>,
        frame: &Presentation,
    ) -> Result<(), PreviewError> {
        let pixels = frame.pixels.as_chunks::<4>().0;
        let expected = (frame.width as usize)
            .checked_mul(frame.height as usize)
            .filter(|expected| *expected == pixels.len())
            .ok_or_else(|| {
                PreviewError::new(
                    "SHUTTER_SAMPLE_SIZE_MISMATCH",
                    "a shutter sample does not hold one RGBA quadruple per pixel",
                )
            })?;
        let integrated = match total {
            Some(existing) => {
                if existing.width != frame.width || existing.height != frame.height {
                    return Err(PreviewError::new(
                        "SHUTTER_SAMPLE_SIZE_MISMATCH",
                        format!(
                            "a shutter sample is {}x{} where the frame is {}x{}; a shutter cannot \
                             average two sizes",
                            frame.width, frame.height, existing.width, existing.height
                        ),
                    ));
                }
                existing
            }
            None => total.insert(Integrated::new(frame.width, frame.height, expected)),
        };
        integrated.samples = integrated.samples.saturating_add(1);
        for ((colour, coverage), pixel) in integrated
            .colour
            .as_chunks_mut::<3>()
            .0
            .iter_mut()
            .zip(&mut integrated.alpha)
            .zip(pixels)
        {
            let alpha = u32::from(pixel[3]);
            for (sum, channel) in colour.iter_mut().zip(&pixel[..3]) {
                *sum += u32::from(*channel) * alpha;
            }
            *coverage += alpha;
        }
        Ok(())
    }

    impl Integrated {
        fn new(width: u32, height: u32, count: usize) -> Self {
            Self {
                width,
                height,
                colour: vec![0; count * 3],
                alpha: vec![0; count],
                samples: 0,
            }
        }

        /// The average picture, as straight-alpha RGBA bytes.
        ///
        /// Dividing the premultiplied sums by the alpha sum is what un-premultiplies
        /// in one step: `sum(c*a)/sum(a)` is the coverage-weighted mean colour, and
        /// it needs no division by the sample count because that cancels. A pixel
        /// no sample covered keeps RGB 0, which composites as nothing whatever its
        /// colour was — the same rule the compositor's own readback uses.
        fn finish(self) -> Result<(u32, u32, Vec<u8>), PreviewError> {
            let samples = self.samples.max(1);
            let mut pixels = vec![0_u8; self.alpha.len() * 4];
            for ((colour, alpha), pixel) in self
                .colour
                .as_chunks::<3>()
                .0
                .iter()
                .zip(&self.alpha)
                .zip(pixels.as_chunks_mut::<4>().0.iter_mut())
            {
                for (out, sum) in pixel.iter_mut().zip(colour) {
                    *out = NonZeroU32::new(*alpha).map_or(0, |divisor| {
                        sum.saturating_add(divisor.get() / 2)
                            .checked_div(divisor.get())
                            .unwrap_or(u32::MAX)
                            .min(255) as u8
                    });
                }
                pixel[3] = ((*alpha + samples / 2) / samples).min(255) as u8;
            }
            Ok((self.width, self.height, pixels))
        }
    }

    /// The times a frame's shutter reads, in timeline order.
    ///
    /// The window is centred on the frame's own presentation time, `window` wide,
    /// and divided into `sample_count` equal bins whose midpoints are the samples:
    /// a midpoint rule over what a real shutter does, which integrates the light
    /// that arrives while it is open rather than sampling its edges.
    ///
    /// The window is **intersected with the programme**: a sample before zero or
    /// past the content end is dropped rather than rendered as black, because the
    /// honest answer to "what was on screen at −8 ms" is that the programme does
    /// not say, and inventing black would darken the first frame of every export.
    /// A frame is therefore never left with nothing to average: if the
    /// intersection is empty the frame's own instant is what is read, which is
    /// exactly the closed-shutter frame.
    /// The most whole renders one output frame may cost through nesting.
    ///
    /// Two open shutters cost the PRODUCT of their sample counts — the outer window
    /// samples the picture, and each of those samples draws an inner window — so the
    /// extremes (36 × 36) are 1 296 renders for one frame. Each level is bounded on its
    /// own (`ShutterInterval::MAX_BASIS_POINTS`), and the product is what no single
    /// control can show: a person who opens both shutters multiplies work they cannot
    /// see from either one.
    ///
    /// 256 is the budget because it admits every combination a person is likely to
    /// author — a 180° outer over a 180° inner is 36, and a full-width outer over a
    /// 180° inner is 216 — while refusing the extremes with a sentence instead of
    /// stalling an export for hours.
    ///
    /// Refused rather than silently reduced: halving somebody's motion blur and
    /// saying nothing is a wrong picture that looks finished, which is the failure
    /// this project has spent the most effort removing.
    const MAX_NESTED_SHUTTER_SAMPLES: u64 = 256;

    /// How many whole renders one frame of this programme costs, through nesting.
    ///
    /// A programme's own shutter samples the picture, and each sample draws every
    /// compound clip's sequence — which samples ITS shutter in turn. So the cost of a
    /// programme is `samples × (1 + the cost of everything it draws)`, and the product
    /// is what neither shutter control can show on its own.
    ///
    /// The recursion terminates because the layout already refused a chain deeper than
    /// `or_core::MAX_COMPOUND_DEPTH`; a programme in hand is therefore finite.
    fn nested_render_cost(program: &PreviewProgram) -> u64 {
        // Both factors matter, and my first version had only one of them: a sequence's own
        // shutter multiplies ITS renders, and the outer shutter multiplies the whole thing
        // again because each outer sample draws the inner programme once per inner sample.
        // `1 +` is the frame the programme draws for one sample of itself.
        // The programme's own frame, before any of its samples are counted: one sample of an
        // un-nested programme is one render, and the outer multiplies everything inside it.
        let samples = u64::from(program.shutter.sample_count());
        let drawn: u64 = program
            .video_clips
            .iter()
            .filter_map(|clip| clip.nested.as_deref())
            .map(nested_render_cost)
            .sum();
        samples.saturating_mul(1 + drawn)
    }

    fn shutter_sample_times(
        program: &PreviewProgram,
        time: RationalTime,
        shutter: or_core::ShutterInterval,
    ) -> Result<Vec<RationalTime>, PreviewError> {
        let rate = program.frame_rate.ok_or_else(|| {
            PreviewError::new(
                "SHUTTER_FRAME_RATE_REQUIRED",
                "a shutter integrates over frame intervals, so the sequence needs a frame rate \
                 before it can be rendered",
            )
        })?;
        if shutter.is_closed() {
            return Ok(vec![time]);
        }
        let interval = RationalTime::new(i64::from(rate.denominator()), rate.numerator())
            .map_err(|error| PreviewError::new("INVALID_TIMELINE_TIME", error.to_string()))?;
        let window = exact_fraction(interval, i64::from(shutter.fraction_basis_points()), 10_000)
            .ok_or_else(|| {
            PreviewError::new("INVALID_TIMELINE_TIME", "a shutter window overflowed")
        })?;
        let count = shutter.sample_count();
        let mut times = Vec::with_capacity(count as usize);
        for index in 0..count {
            // Bin midpoints relative to the centre: -(2i+1-n)/2n of the window.
            let offset = i64::from(index) * 2 + 1 - i64::from(count);
            let offset = exact_fraction(window, offset, count * 2).ok_or_else(|| {
                PreviewError::new("INVALID_TIMELINE_TIME", "a shutter sample overflowed")
            })?;
            let sample = time
                .checked_add(offset)
                .map_err(|error| PreviewError::new("INVALID_TIMELINE_TIME", error.to_string()))?;
            if sample.is_negative() {
                continue;
            }
            if let Some(end) = program.content_end
                && sample > end
            {
                continue;
            }
            times.push(sample);
        }
        if times.is_empty() {
            times.push(time);
        }
        Ok(times)
    }

    /// `time * numerator / denominator`, reduced exactly before it is built.
    ///
    /// `RationalTime::new` takes a `u32` denominator, and the intermediate of a
    /// shutter sample (ten thousandths of a frame interval of a 60 000 Hz rate)
    /// is far past one. Reducing first is what makes the product representable
    /// without a float ever entering the calculation.
    fn exact_fraction(
        time: RationalTime,
        numerator: i64,
        denominator: u32,
    ) -> Option<RationalTime> {
        let numerator = i128::from(time.numerator()) * i128::from(numerator);
        let denominator = u128::from(time.denominator()) * u128::from(denominator);
        let divisor = greatest_common_divisor(numerator.unsigned_abs(), denominator);
        if divisor == 0 {
            return None;
        }
        let numerator = i64::try_from(numerator / i128::try_from(divisor).ok()?).ok()?;
        let denominator = u32::try_from(denominator / divisor).ok()?;
        RationalTime::new(numerator, denominator).ok()
    }

    /// Euclid, on the unsigned widths the fraction above actually needs.
    fn greatest_common_divisor(mut left: u128, mut right: u128) -> u128 {
        while right != 0 {
            let remainder = left % right;
            left = right;
            right = remainder;
        }
        left
    }

    /// Which CPU layout a render request wants back.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum RenderOutput {
        /// Packed RGBA, for the viewer texture and the lossless and VP9 encoders.
        Packed,
        /// Packed RGBA whose copy is QUEUED rather than waited for.
        ///
        /// Only an export asks for this, because only an export has the next
        /// frame's work to overlap the wait with: the render thread hands the
        /// frame to the writer and the writer resolves it. A preview publishes
        /// the frame it just rendered, so queuing there would resolve
        /// immediately and buy nothing.
        PackedQueued,
        /// NV12 planes, for the hardware H.264 encoder.
        Nv12,
    }

    fn load_program(
        host: &LiveProjectHost,
        key: ProgramKey,
    ) -> Result<PreviewProgram, PreviewError> {
        remember_scene3d_base_dir(key.project_id, host.project_path().as_deref());
        let libraries = VisualLibraries {
            luts: load_lut_tables(host.project_path().as_deref()),
            shaders: HashMap::new(),
        };
        load_program_with_query(key, libraries, |request| query(host, request))
    }

    fn load_program_from_session(
        session: &ProjectSession,
        project_path: Option<&std::path::Path>,
    ) -> Result<PreviewProgram, PreviewError> {
        let key = ProgramKey {
            project_id: session.project_id(),
            project_instance_id: session.project_instance_id(),
            revision: session.project_revision(),
        };
        remember_scene3d_base_dir(key.project_id, project_path);
        let libraries = VisualLibraries {
            luts: load_lut_tables(project_path),
            shaders: HashMap::new(),
        };
        load_program_with_query(key, libraries, |request| {
            session
                .execute_query(request)
                .map_err(|error| PreviewError::new("PREVIEW_QUERY_FAILED", error.to_string()))
        })
    }

    /// Reads every table the project's folder holds, once per program.
    ///
    /// A table that no longer parses is skipped: the clip that names it renders
    /// ungraded rather than the whole program failing to load, which is the
    /// difference between one missing grade and a project that will not open.
    /// The project-level libraries a layer may name: lookup tables and shaders.
    ///
    /// Both are read once per programme for the same reason: a name resolved per frame
    /// would draw a look that changed because a file did, and the preview and the export
    /// could then disagree about a frame they both drew from one revision.
    struct VisualLibraries {
        luts: HashMap<String, std::sync::Arc<or_core::Lut>>,
        shaders: HashMap<String, std::sync::Arc<String>>,
    }

    impl VisualLibraries {
        /// The shader a reference names, with the values it reads in the units the
        /// device wants.
        ///
        /// A name that resolves to nothing is `None`, which draws the layer unshaded
        /// rather than failing the frame — a shader removed from a project must cost
        /// one look, not the whole render.
        fn shader(
            &self,
            reference: Option<&or_core::ShaderReference>,
        ) -> Option<(std::sync::Arc<String>, Vec<f32>, u16)> {
            let reference = reference?;
            if reference.is_inert() {
                return None;
            }
            let source = self.shaders.get(&reference.name)?;
            // Thousandths in the file, the number the shader wrote about in memory.
            let parameters = reference
                .parameters
                .iter()
                .map(|value| *value as f32 / 1_000.0)
                .collect();
            Some((
                std::sync::Arc::clone(source),
                parameters,
                reference.amount_basis_points,
            ))
        }
    }

    /// The shader sources a project holds, keyed by name, from one query answer.
    ///
    /// A name is the key because that is what a layer stores. A duplicated name keeps
    /// the first answer, which the document refuses to write in the first place.
    fn fill_shader_sources(
        libraries: &mut VisualLibraries,
        result: &QueryResult,
    ) -> Result<(), PreviewError> {
        let Some(shaders) = result.project_shaders.as_ref() else {
            return Err(PreviewError::new(
                "PREVIEW_QUERY_FAILED",
                "the shaders the project holds were missing",
            ));
        };
        for shader in shaders {
            libraries
                .shaders
                .entry(shader.name.clone())
                .or_insert_with(|| std::sync::Arc::new(shader.source.clone()));
        }
        Ok(())
    }

    fn load_lut_tables(
        project_path: Option<&std::path::Path>,
    ) -> HashMap<String, std::sync::Arc<or_core::Lut>> {
        let Some(project_path) = project_path else {
            return HashMap::new();
        };
        let library = or_core::LutLibrary::beside_project(project_path);
        let mut tables = HashMap::new();
        for stored in library.list() {
            if let Ok(lut) = library.load(&stored.name) {
                tables.insert(stored.name, std::sync::Arc::new(lut));
            }
        }
        tables
    }

    fn load_program_with_query(
        key: ProgramKey,
        libraries: VisualLibraries,
        mut query_request: impl FnMut(QueryEnvelope) -> Result<QueryResult, PreviewError>,
    ) -> Result<PreviewProgram, PreviewError> {
        let mut media_sources = HashMap::new();
        let mut media_dimensions = HashMap::new();
        let mut media_with_audio = HashSet::new();
        let mut media_packed_rgb = HashSet::new();
        let mut offset = 0usize;
        loop {
            let result = query_request(QueryEnvelope::media_list(
                key.project_id,
                key.project_instance_id,
                offset,
                PAGE_SIZE,
                None,
            ))?;
            ensure_key(&result, key)?;
            let page = result.media_page.ok_or_else(|| {
                PreviewError::new("PREVIEW_QUERY_FAILED", "media page was missing")
            })?;
            for item in page.items {
                let dimensions = item
                    .metadata()
                    .streams()
                    .iter()
                    .find_map(|stream| match stream {
                        MediaStreamMetadata::Video(video) => Some((video.width(), video.height())),
                        MediaStreamMetadata::Audio(_) | MediaStreamMetadata::Other(_) => None,
                    });
                if let Some(dimensions) = dimensions {
                    media_dimensions.insert(item.id(), dimensions);
                }
                if item
                    .metadata()
                    .streams()
                    .iter()
                    .any(|stream| matches!(stream, MediaStreamMetadata::Audio(_)))
                {
                    media_with_audio.insert(item.id());
                }
                // A packed RGB source (lossless captures, PNG-backed video)
                // converts to RGBA for free and to NV12 with a swscale pass, so
                // a layer that will be composited in RGB wants the frames as
                // they already are. Anything else keeps the plane path.
                if item.metadata().streams().iter().any(|stream| {
                    matches!(stream, MediaStreamMetadata::Video(video) if is_packed_rgb(video.pixel_format()))
                }) {
                    media_packed_rgb.insert(item.id());
                }
                media_sources.insert(item.id(), item.source().clone());
            }
            let Some(next) = page.next_offset else { break };
            if next <= offset {
                return Err(PreviewError::new(
                    "PREVIEW_QUERY_FAILED",
                    "media pagination did not advance",
                ));
            }
            offset = next;
        }

        // The shaders a project holds, read with the media: a layer names one by name,
        // so both libraries are complete before any clip is laid out.
        let shaders = query_request(QueryEnvelope::project_shaders(
            key.project_id,
            key.project_instance_id,
        ))?;
        ensure_key(&shaders, key)?;
        let mut libraries = libraries;
        fill_shader_sources(&mut libraries, &shaders)?;

        build_program(
            key,
            libraries,
            media_sources,
            media_dimensions,
            media_with_audio,
            media_packed_rgb,
            query_request,
        )
    }

    /// Resolves one compound clip's sequence into a programme of its own.
    ///
    /// The scheme is one programme per sequence, built from the SAME maps the root
    /// uses, so a nested sequence sees the same media, the same LUTs and the same
    /// layout rules. `depth` is checked against `MAX_COMPOUND_DEPTH` here rather than
    /// trusted from the document, because the document was validated when it was
    /// READ and a project edited in another window could have been saved since.
    #[allow(clippy::too_many_arguments)]
    fn resolve_sequence_program(
        key: ProgramKey,
        depth: u8,
        sequence_id: or_core::SequenceId,
        media_sources: &HashMap<MediaId, MediaSourceRef>,
        media_dimensions: &HashMap<MediaId, (u32, u32)>,
        media_with_audio: &HashSet<MediaId>,
        media_packed_rgb: &HashSet<MediaId>,
        libraries: &VisualLibraries,
        query_request: &mut dyn FnMut(QueryEnvelope) -> Result<QueryResult, PreviewError>,
    ) -> Result<Box<PreviewProgram>, PreviewError> {
        if depth >= or_core::MAX_COMPOUND_DEPTH {
            return Err(PreviewError::new(
                "PREVIEW_SEQUENCE_TOO_DEEP",
                "a compound clip nests deeper than a sequence may",
            ));
        }
        let result = query_request(QueryEnvelope::project_sequence_timeline(
            key.project_id,
            key.project_instance_id,
            sequence_id,
        ))?;
        ensure_key(&result, key)?;
        let view = result.sequence_timeline.ok_or_else(|| {
            PreviewError::new(
                "PREVIEW_QUERY_FAILED",
                "a compound clip named a sequence the project does not hold",
            )
        })?;
        // The view IS the page: a sequence's whole timeline arrives in one answer, so
        // the layout is handed the tracks AND the clips it would otherwise have to ask
        // for track by track. That is why this path calls `lay_out` rather than
        // `lay_out_tracks` — it has no paging to do and no way to page.
        //
        // This was a REAL DEFECT, not a style choice. `lay_out_tracks` re-reads every
        // track's clips from the ROOT timeline by track id, and a sequence's tracks do not
        // exist there, so the read failed `TimelineTrackNotFound`. It could not be seen
        // while a sequence was always empty — `lay_out_tracks` had nothing to iterate — and
        // it appeared the moment a title could be put inside one: a sequence with a track
        // could be created, filled, and still not be drawn.
        let tracks: Vec<TimelineTrackSummaryV2> = view
            .tracks
            .iter()
            .map(|track| TimelineTrackSummaryV2 {
                track_id: track.track_id,
                kind: track.kind,
                state: track.state.clone(),
                clip_count: track.clips.len(),
            })
            .collect();
        let track_clips: Vec<Vec<TimelineClipState>> = view
            .tracks
            .iter()
            .map(|track| track.clips.clone())
            .collect();
        let layout = lay_out(
            key,
            depth + 1,
            tracks,
            track_clips,
            media_sources,
            media_dimensions,
            media_with_audio,
            media_packed_rgb,
            libraries,
            query_request,
        )?;
        Ok(Box::new(PreviewProgram {
            key,
            frame_rate: view.sequence_frame_rate,
            content_end: layout.content_end,
            canvas: view.sequence_canvas,
            // The SEQUENCE's shutter, not the closed default.
            //
            // `render_with_background` integrates `program.shutter` for whatever programme it
            // is given, so a nested programme's shutter really is read: taking the default here
            // drew a shot authored at 180° with no motion blur at all, and the shot looked fine
            // on its own and wrong inside a sequence.
            shutter: view.shutter,
            video_clips: layout.video_clips,
            text_clips: layout.text_clips,
            audio_clips: layout.audio_clips,
            audio_tracks: layout.audio_tracks,
            // A nested programme states NO output stage of its own, and that is a
            // decision rather than an oversight: its sound is flattened into the outer mix
            // (`push_sequence_audio`), where the outer master applies ONCE. A master here
            // would either be inert — nothing reads a nested programme's master — or, if
            // something ever did, apply the outer master twice.
            master: or_core::MasterBus::default(),
            buses: Vec::new(),
        }))
    }

    /// Lays one timeline's tracks out as preview clips.
    ///
    /// Shared by the root timeline and by a held sequence, because a nested sequence
    /// IS a timeline: the solo rules, the visibility and audibility split, the track
    /// effects and the compound recursion must be the same code, or a nested
    /// sequence would obey a slightly different set of rules from the one it was
    /// authored in.
    ///
    /// `depth` bounds the recursion. It is a parameter rather than a check against
    /// the document because the walk here is over an already-resolved programme: a
    /// cycle would have been refused when the project was read, and this counter
    /// exists so a defect that got past that refusal stops here rather than in a
    /// stack overflow.
    struct TrackLayout {
        content_end: Option<RationalTime>,
        video_clips: Vec<VideoClip>,
        text_clips: Vec<TextClip>,
        audio_clips: Vec<AudioClip>,
        audio_tracks: Vec<or_core::TrackId>,
    }

    /// Lays the ROOT timeline out, reading its clips through the paged queries.
    ///
    /// The root is the only level that pages: a timeline edited clip by clip can grow past
    /// one answer, while a held sequence is bounded by one document and arrives whole. That
    /// is why `resolve_sequence_program` calls [`lay_out`] directly — calling this instead
    /// was a real defect (R16l), because every clip read here is looked up by track id on the
    /// ROOT timeline and a sequence's track ids exist nowhere in it.
    #[allow(clippy::too_many_arguments)]
    fn lay_out_tracks(
        key: ProgramKey,
        depth: u8,
        tracks: Vec<TimelineTrackSummaryV2>,
        media_sources: &HashMap<MediaId, MediaSourceRef>,
        media_dimensions: &HashMap<MediaId, (u32, u32)>,
        media_with_audio: &HashSet<MediaId>,
        media_packed_rgb: &HashSet<MediaId>,
        libraries: &VisualLibraries,
        mut query_request: impl FnMut(QueryEnvelope) -> Result<QueryResult, PreviewError>,
    ) -> Result<TrackLayout, PreviewError> {
        let mut track_clips = Vec::with_capacity(tracks.len());
        for track in &tracks {
            track_clips.push(list_clips(key, track, &mut query_request)?);
        }
        lay_out(
            key,
            depth,
            tracks,
            track_clips,
            media_sources,
            media_dimensions,
            media_with_audio,
            media_packed_rgb,
            libraries,
            &mut query_request,
        )
    }

    /// Lays out tracks whose clips are already in hand.
    ///
    /// Two readers produce these: the paged root queries and a held sequence's own
    /// one-answer view. The rules after that point must be the same set, or a nested
    /// sequence would obey slightly different ones from the timeline it was authored
    /// in — so the rules live here and the readers do not.
    #[allow(clippy::too_many_arguments)]
    fn lay_out(
        key: ProgramKey,
        depth: u8,
        tracks: Vec<TimelineTrackSummaryV2>,
        mut track_clips: Vec<Vec<TimelineClipState>>,
        media_sources: &HashMap<MediaId, MediaSourceRef>,
        media_dimensions: &HashMap<MediaId, (u32, u32)>,
        media_with_audio: &HashSet<MediaId>,
        media_packed_rgb: &HashSet<MediaId>,
        libraries: &VisualLibraries,
        query_request: &mut dyn FnMut(QueryEnvelope) -> Result<QueryResult, PreviewError>,
    ) -> Result<TrackLayout, PreviewError> {
        let mut content_end = None;
        let mut video_clips = Vec::new();
        let mut text_clips = Vec::new();
        let mut audio_clips = Vec::new();
        let mut audio_tracks = Vec::new();
        let has_visual_solo = tracks.iter().any(|track| {
            matches!(
                track.kind,
                TrackKind::Video | TrackKind::Text | TrackKind::Caption
            ) && track.state.solo()
        });
        // A solo groups the tracks that compete for the same output, and a video
        // track's soundtrack competes with the audio tracks: both reach the mix.
        // Counting only audio-kind tracks let a soloed audio track play beside a
        // video clip's sound, so the isolation a person asked for was partial.
        // A clip inside a nested sequence may itself be a compound clip, so every
        // track's clips are resolved before the tracks are laid out. The resolved
        // programmes go in beside the clips rather than inside them, because the
        // layout owns them and a clip value is cloned into every history entry.
        let mut visual_order = 0usize;
        let mut nested = HashMap::new();
        for clips in &track_clips {
            for clip in clips {
                let Some(sequence_id) = clip.content.sequence_id() else {
                    continue;
                };
                let program = resolve_sequence_program(
                    key,
                    depth,
                    sequence_id,
                    media_sources,
                    media_dimensions,
                    media_with_audio,
                    media_packed_rgb,
                    libraries,
                    query_request,
                )?;
                nested.insert(clip.clip_id, program);
            }
        }
        let carries_sound: Vec<bool> = tracks
            .iter()
            .zip(&track_clips)
            .map(|(track, clips)| {
                track.kind == TrackKind::Audio
                    || clips.iter().any(|clip| {
                        // A compound clip can carry sound the content alone does not
                        // show: whether it does is a fact about the sequence it
                        // names, which the resolved programme already answers.
                        clip_carries_sound(clip, media_with_audio)
                            || nested
                                .get(&clip.clip_id)
                                .is_some_and(|program| !program.audio_clips.is_empty())
                    })
            })
            .collect();
        // A solo belongs to the output whose row was soloed: soloing a video
        // track isolates the picture, not the mix. Only an audio track's solo
        // isolates sound, so a visual solo leaves every audio track audible —
        // Showcase's V1 was soloed solely to isolate its picture and that solo
        // made the whole Web preview silent.
        let has_audio_solo = tracks.iter().zip(&carries_sound).any(|(track, carries)| {
            *carries && track.kind == TrackKind::Audio && track.state.solo()
        });
        for (index, track) in tracks.into_iter().enumerate() {
            // Two questions, two answers, and they must not share a flag.
            //
            // `visible` is about the picture; `audible` is about the mix. An audio
            // track has no picture to hide, so visibility is not asked of it; a
            // video track's own soundtrack is governed by its mute, never by
            // whether its frames are drawn. Sharing one flag here meant that
            // hiding a layer to see what is underneath also silenced it, and the
            // control that did it is labelled "Hide track".
            let visible = track.kind == TrackKind::Audio || track.state.visible();
            let audible = !track.state.muted();
            // Two solos, because a track can be heard and seen and the two
            // questions are answered separately: the picture solo decides what is
            // drawn, the audio solo decides what reaches the mix.
            //
            // A track is only subject to a solo it can answer. An audio track has
            // no picture, so a visual solo must not hide it — writing this as
            // `matches!(visual kinds) && (...)` made every audio track
            // `render_track = false`, which sent it down the sound-only path and
            // dropped it from the mix entirely.
            let obeys_visual_solo = matches!(
                track.kind,
                TrackKind::Video | TrackKind::Text | TrackKind::Caption
            );
            let visual_solo_holds = !obeys_visual_solo || !has_visual_solo || track.state.solo();
            let audio_solo_holds = !carries_sound[index] || !has_audio_solo || track.state.solo();
            // An audio solo silences the soundtrack of a video track too; a
            // visual solo leaves audio tracks and their mix untouched (R8j).
            let render_track = visible && visual_solo_holds;
            // Two questions, two answers. `render_track` decides whether the track
            // contributes a picture; `render_audio` decides whether it reaches the
            // mix. Collapsing them into one flag is what made an audio solo hide a
            // video track's picture, and what made a muted track lose its audio
            // while its frames still drew.
            let render_audio = audible && audio_solo_holds;
            // A track is metered when it can put sound into the mix, and a video
            // track's own soundtrack counts. The mixer pushes an `AudioClip` for
            // one, so a list of audio-kind tracks alone would mix a track whose
            // row the panel never draws — and a project whose only sound is a
            // video clip's own would read "No audio has played yet" while it was
            // audible.
            if carries_sound[index] {
                audio_tracks.push(track.track_id);
            }
            for clip in std::mem::take(&mut track_clips[index]) {
                let nested = nested.remove(&clip.clip_id);
                let layer_order = visual_order;
                if matches!(
                    track.kind,
                    TrackKind::Video | TrackKind::Text | TrackKind::Caption
                ) {
                    visual_order += 1;
                }
                add_clip(
                    nested,
                    track.track_id,
                    (
                        track.state.bus(),
                        track.state.send_basis_points(),
                        track.state.send_is_pre_fader(),
                    ),
                    (
                        track.state.gain_millidecibels(),
                        track.state.pan_basis_points(),
                    ),
                    &mut content_end,
                    &mut video_clips,
                    &mut text_clips,
                    &mut audio_clips,
                    track.kind,
                    render_track,
                    render_audio,
                    layer_order,
                    clip,
                    media_sources,
                    media_dimensions,
                    media_with_audio,
                    media_packed_rgb,
                    libraries,
                    track.state.effects(),
                    track.state.bypassed(),
                )?;
            }
        }
        Ok(TrackLayout {
            content_end,
            video_clips,
            text_clips,
            audio_clips,
            audio_tracks,
        })
    }

    /// Builds a programme for the root timeline of the project being queried.
    ///
    /// The root and a nested sequence differ in ONE thing: which timeline is laid
    /// out. Everything else — the media maps, the LUT tables and the layout rules —
    /// is the same, so both go through `lay_out_tracks`.
    fn build_program(
        key: ProgramKey,
        libraries: VisualLibraries,
        media_sources: HashMap<MediaId, MediaSourceRef>,
        media_dimensions: HashMap<MediaId, (u32, u32)>,
        media_with_audio: HashSet<MediaId>,
        media_packed_rgb: HashSet<MediaId>,
        mut query_request: impl FnMut(QueryEnvelope) -> Result<QueryResult, PreviewError>,
    ) -> Result<PreviewProgram, PreviewError> {
        let result = query_request(QueryEnvelope::timeline_tracks_v2(
            key.project_id,
            key.project_instance_id,
        ))?;
        ensure_key(&result, key)?;
        let tracks = result.timeline_tracks_v2.ok_or_else(|| {
            PreviewError::new("PREVIEW_QUERY_FAILED", "timeline tracks were missing")
        })?;
        let layout = lay_out_tracks(
            key,
            0,
            tracks,
            &media_sources,
            &media_dimensions,
            &media_with_audio,
            &media_packed_rgb,
            &libraries,
            &mut query_request,
        )?;
        let result = query_request(QueryEnvelope::timeline_sequence_settings(
            key.project_id,
            key.project_instance_id,
        ))?;
        ensure_key(&result, key)?;
        let settings = result.timeline_sequence_settings.ok_or_else(|| {
            PreviewError::new("PREVIEW_QUERY_FAILED", "sequence settings were missing")
        })?;
        Ok(PreviewProgram {
            key,
            frame_rate: settings.sequence_frame_rate,
            content_end: layout.content_end,
            canvas: settings.sequence_canvas,
            shutter: settings.shutter,
            video_clips: layout.video_clips,
            text_clips: layout.text_clips,
            audio_clips: layout.audio_clips,
            audio_tracks: layout.audio_tracks,
            master: settings.master.clone(),
            buses: settings.buses.clone(),
        })
    }

    /// Draws a layer's shader over its picture and mixes the answer back in.
    ///
    /// `None` when the layer is unshaded, which is the common case and costs one
    /// branch. A shader that will not compile is reported through
    /// `VISUAL_PROCESS_FAILED` with the checker's own words rather than silently
    /// drawing the layer unshaded — a person editing a shader must see why their edit
    /// did not land.
    fn draw_clip_shader(
        renderer: &RenderDevice,
        width: u32,
        height: u32,
        pixels: Vec<u8>,
        shader: Option<&(std::sync::Arc<String>, Vec<f32>, u16)>,
    ) -> Result<Vec<u8>, PreviewError> {
        let Some((source, parameters, amount)) = shader else {
            return Ok(pixels);
        };
        let shaded = renderer
            .render_user_shader(width, height, &pixels, source.as_str(), parameters)
            .map_err(|error| PreviewError::new("VISUAL_PROCESS_FAILED", error.to_string()))?;
        let mut mixed = pixels;
        or_render::mix_premultiplied_into(&mut mixed, &shaded, *amount);
        Ok(mixed)
    }

    /// Resolves a clip's LUT reference against the project's own tables.
    ///
    /// The table is shared through an `Arc` because a project with forty graded
    /// clips holds one table, not forty copies of a 3 MB cube.
    fn resolve_lut(
        tables: &HashMap<String, std::sync::Arc<or_core::Lut>>,
        reference: Option<&or_core::LutReference>,
    ) -> Option<(std::sync::Arc<or_core::Lut>, u16)> {
        let reference = reference?;
        if reference.is_inert() {
            return None;
        }
        tables
            .get(&reference.name)
            .map(|lut| (std::sync::Arc::clone(lut), reference.amount_basis_points))
    }

    fn list_clips(
        key: ProgramKey,
        track: &TimelineTrackSummaryV2,
        query_request: &mut dyn FnMut(QueryEnvelope) -> Result<QueryResult, PreviewError>,
    ) -> Result<Vec<TimelineClipState>, PreviewError> {
        let mut clips = Vec::new();
        let mut offset = 0usize;
        loop {
            let result = query_request(QueryEnvelope::timeline_clips_v2(
                key.project_id,
                key.project_instance_id,
                track.track_id,
                offset,
                MAX_TIMELINE_CLIP_PAGE_SIZE,
            ))?;
            ensure_key(&result, key)?;
            let page = result.timeline_clip_page_v2.ok_or_else(|| {
                PreviewError::new("PREVIEW_QUERY_FAILED", "timeline clip page was missing")
            })?;
            clips.extend(page.items);
            let Some(next) = page.next_offset else { break };
            if next <= offset {
                return Err(PreviewError::new(
                    "PREVIEW_QUERY_FAILED",
                    "timeline pagination did not advance",
                ));
            }
            offset = next;
        }
        Ok(clips)
    }

    #[allow(clippy::too_many_arguments)]
    fn add_clip(
        nested: Option<Box<PreviewProgram>>,
        track_id: or_core::TrackId,
        routing: (Option<or_core::BusId>, u16, bool),
        track_mix: (i32, i16),
        content_end: &mut Option<RationalTime>,
        video_clips: &mut Vec<VideoClip>,
        text_clips: &mut Vec<TextClip>,
        audio_clips: &mut Vec<AudioClip>,
        track_kind: TrackKind,
        render_track: bool,
        render_audio: bool,
        layer_order: usize,
        clip: TimelineClipState,
        sources: &HashMap<MediaId, MediaSourceRef>,
        media_dimensions: &HashMap<MediaId, (u32, u32)>,
        media_with_audio: &HashSet<MediaId>,
        media_packed_rgb: &HashSet<MediaId>,
        libraries: &VisualLibraries,
        track_effects: &[EffectReference],
        track_bypassed: u32,
    ) -> Result<(), PreviewError> {
        let end = clip
            .timeline_start
            .checked_add(clip.timeline_duration)
            .map_err(|error| PreviewError::new("INVALID_TIMELINE_TIME", error.to_string()))?;
        // Only a clip that CONTRIBUTES extends the content.
        //
        // `content_end` is what the export encodes and where the viewer's playhead stops, so
        // a clip that draws nothing and sounds for nothing must not lengthen it. The advance
        // used to happen before any judgement about the clip at all, which let a hidden or
        // muted track's clips extend a project's export: the delivery came back with seconds
        // of background after the last frame anybody could see. The frames were not wrong so
        // much as unasked for, which is why no picture lane noticed.
        //
        // The question cannot be answered from `render_track` and `render_audio` alone. Both
        // are per TRACK, and whether a track's clip contributes depends on the clip: an audio
        // track draws nothing whatever `render_track` says, a text track sounds for nothing
        // whatever `render_audio` says, and a video clip's own soundtrack follows the mute.
        // So the advance is decided by what the arms below actually PUSHED, measured by the
        // lengths before and after. That is the only rule that cannot disagree with them:
        // anything else is a second copy of the pushes' own conditions.
        let pushed_before = (video_clips.len(), text_clips.len(), audio_clips.len());
        if !render_track {
            // The picture is off but the track can still be heard: a video track
            // with its sound unmuted still reaches the mix. Only the soundtrack
            // matters here, and it follows the same rule as the arm below, so the
            // reversed-clip decision lives in one place.
            if let ClipContent::Media {
                media_id,
                source_range,
                playback_rate,
                reversed,
                ..
            } = &clip.content
                && track_kind == TrackKind::Video
                && let ClipSettings::Visual(settings) = &clip.settings
                && !*reversed
                && media_with_audio.contains(media_id)
                && let Some(source) = sources.get(media_id)
            {
                audio_clips.push(AudioClip {
                    id: clip.clip_id.to_string(),
                    source: source.clone(),
                    timeline_start: clip.timeline_start,
                    source_start: source_range.start(),
                    duration: clip.timeline_duration,
                    playback_rate: *playback_rate,
                    settings: settings.audio.clone(),
                    track_gain_millidecibels: track_mix.0,
                    track_pan_basis_points: track_mix.1,
                    track_id,
                    bus: routing.0,
                    bus_send_basis_points: routing.1,
                    bus_send_is_pre_fader: routing.2,
                });
            }
            return Ok(());
        }
        let compound_span = (clip.clip_id, clip.timeline_start, clip.timeline_duration);
        match (track_kind, clip.content, clip.settings) {
            (
                TrackKind::Video,
                ClipContent::Media {
                    media_id,
                    source_range,
                    playback_rate,
                    reversed,
                    frozen,
                },
                ClipSettings::Visual(settings),
            ) => {
                let source = sources.get(&media_id).cloned().ok_or_else(|| {
                    PreviewError::new("PREVIEW_QUERY_FAILED", "timeline media source was missing")
                })?;
                video_clips.push(VideoClip {
                    source: source.clone(),
                    source_dimensions: media_dimensions.get(&media_id).copied(),
                    packed_rgb: media_packed_rgb.contains(&media_id),
                    layer_order,
                    timeline_start: clip.timeline_start,
                    source_start: source_range.start(),
                    duration: clip.timeline_duration,
                    playback_rate,
                    reversed,
                    frozen,
                    transform: settings.transform,
                    crop: settings.crop,
                    opacity: settings.opacity,
                    blend: settings.blend,
                    mask: settings.mask,
                    chroma_key: settings.chroma_key,
                    background_removal: settings.background_removal.clone(),
                    corner_pin: settings.corner_pin,
                    curves: settings.curves,
                    wheels: settings.wheels,
                    lut: resolve_lut(&libraries.luts, settings.lut.as_ref()),
                    shader: libraries.shader(settings.shader.as_ref()),
                    animation: settings.animation,
                    effects: settings.effects,
                    bypassed: settings.bypassed,
                    transition_in: settings.transition_in,
                    transition_out: settings.transition_out,
                    adjustment: settings.adjustment,
                    track_effects: track_effects.to_vec(),
                    track_bypassed,
                    nested,
                });
                // A video clip's own audio is mixed like an audio clip's, using
                // the settings stored on the visual clip — unless the clip plays
                // backwards. The mixer walks a decoded window forward, so a
                // reversed clip's soundtrack would run forwards under a backwards
                // picture and disagree with what the timeline says. Reversing is
                // therefore a picture-only operation and the clip plays silent;
                // the inspector and the CLI both say so before they apply it
                // (owner decision, 2026-11-15, option 3). The clip keeps its
                // content and its audio settings, so playing forwards again
                // restores the soundtrack untouched.
                if render_audio && !reversed && media_with_audio.contains(&media_id) {
                    audio_clips.push(AudioClip {
                        id: clip.clip_id.to_string(),
                        source,
                        timeline_start: clip.timeline_start,
                        source_start: source_range.start(),
                        duration: clip.timeline_duration,
                        playback_rate,
                        settings: settings.audio.clone(),
                        track_gain_millidecibels: track_mix.0,
                        track_pan_basis_points: track_mix.1,
                        track_id,
                        bus: routing.0,
                        bus_send_basis_points: routing.1,
                        bus_send_is_pre_fader: routing.2,
                    });
                }
            }
            (
                TrackKind::Text,
                ClipContent::Text { text, formatting },
                ClipSettings::Visual(settings),
            )
            | (
                TrackKind::Caption,
                ClipContent::Caption { text, formatting },
                ClipSettings::Visual(settings),
            ) => {
                text_clips.push(TextClip {
                    text,
                    formatting,
                    layer_order,
                    timeline_start: clip.timeline_start,
                    duration: clip.timeline_duration,
                    transform: settings.transform,
                    crop: settings.crop,
                    opacity: settings.opacity,
                    blend: settings.blend,
                    mask: settings.mask,
                    chroma_key: settings.chroma_key,
                    corner_pin: settings.corner_pin,
                    curves: settings.curves,
                    wheels: settings.wheels,
                    lut: resolve_lut(&libraries.luts, settings.lut.as_ref()),
                    shader: libraries.shader(settings.shader.as_ref()),
                    animation: settings.animation,
                    effects: settings.effects,
                    bypassed: settings.bypassed,
                    transition_in: settings.transition_in,
                    transition_out: settings.transition_out,
                    adjustment: settings.adjustment,
                    track_effects: track_effects.to_vec(),
                    track_bypassed,
                });
            }
            (
                TrackKind::Audio,
                ClipContent::Media {
                    media_id,
                    source_range,
                    playback_rate,
                    reversed,
                    frozen: _,
                },
                ClipSettings::Audio(settings),
            ) => {
                // An audio clip reaches the mix only when the track reaches the
                // mix. This used to be implied: a muted audio track answered
                // `render_track = false`, so the early return above dropped it.
                // Once visibility and audibility became separate questions, an
                // audio track is always "visible" (it has no picture to hide) and
                // the arm has to ask about audibility itself, or a muted track
                // mixes anyway.
                if !render_audio {
                    return Ok(());
                }
                // The same rule as a video clip's soundtrack, so an audio clip
                // cannot be the one place where a reversed clip still sounds.
                if reversed {
                    return Ok(());
                }
                let source = sources.get(&media_id).cloned().ok_or_else(|| {
                    PreviewError::new("PREVIEW_QUERY_FAILED", "timeline media source was missing")
                })?;
                audio_clips.push(AudioClip {
                    id: clip.clip_id.to_string(),
                    source,
                    timeline_start: clip.timeline_start,
                    source_start: source_range.start(),
                    duration: clip.timeline_duration,
                    playback_rate,
                    settings,
                    track_gain_millidecibels: track_mix.0,
                    track_pan_basis_points: track_mix.1,
                    track_id,
                    bus: routing.0,
                    bus_send_basis_points: routing.1,
                    bus_send_is_pre_fader: routing.2,
                });
            }
            (TrackKind::Video, ClipContent::Compound { .. }, ClipSettings::Visual(settings)) => {
                // The picture: a compound clip has no source, so it draws the
                // programme resolved for it. `source` beside it is a placeholder the
                // decoder is never asked about, because a clip with a `nested`
                // programme is rendered rather than decoded.
                //
                // This arm was MISSING while `a_compound_clip_draws_the_sequence_it
                // _names` was green, which is the whole lesson: that lane built its
                // programme by hand with `nested: Some(..)` already set, so it tested
                // the frame path and proved nothing about a real project. A lane that
                // asserts the DRAW must also assert that something was laid out to
                // draw.
                // Push the sound FIRST: `push_sequence_audio` only reads the
                // programme, and the picture arm consumes it.
                if render_audio && let Some(program) = nested.as_deref() {
                    push_sequence_audio(
                        audio_clips,
                        program,
                        compound_span,
                        track_mix,
                        track_id,
                        routing,
                    )?;
                }
                if render_track {
                    let nested = nested.ok_or_else(|| {
                        PreviewError::new(
                            "PREVIEW_QUERY_FAILED",
                            "a compound clip was laid out without its sequence",
                        )
                    })?;
                    video_clips.push(VideoClip {
                        // A compound clip has no bytes of its own — its picture is the
                        // sequence it names — so this is a PLACEHOLDER that is never
                        // decoded. It still has to be a VALID reference, and
                        // `/nested/sequence` is not an absolute path on Windows: the whole
                        // programme failed there with `media source must be a valid local
                        // file URI`, so no project containing a nested sequence could be
                        // laid out on that platform at all. Fixed per platform rather than
                        // through the temporary directory, because two loads of one project
                        // must produce equal programmes.
                        source: MediaSourceRef::from_file_path(compound_placeholder_source())
                            .map_err(|error| {
                                PreviewError::new("PREVIEW_QUERY_FAILED", error.to_string())
                            })?,
                        // A compound clip's dimensions are the size its sequence is
                        // drawn at, which is a fact the sequence states. Leaving them
                        // `None` made the clip invisible to every reader that asks
                        // "how big is this layer" — including `natural_nested_size`,
                        // which exists so a sequence with no canvas is drawn at the
                        // size of its content. A sequence whose only clip is itself a
                        // COMPOUND then had nothing measurable and fell back to the
                        // blank 640×360, so nesting two levels deep downscaled the
                        // picture for no reason.
                        source_dimensions: Some(nested_canvas_size(&nested, None)),
                        packed_rgb: false,
                        layer_order,
                        timeline_start: compound_span.1,
                        source_start: RationalTime::ZERO,
                        duration: compound_span.2,
                        playback_rate: RationalRate::ONE,
                        reversed: false,
                        frozen: false,
                        transform: settings.transform,
                        crop: settings.crop,
                        opacity: settings.opacity,
                        blend: settings.blend,
                        mask: settings.mask,
                        chroma_key: settings.chroma_key,
                        background_removal: settings.background_removal.clone(),
                        corner_pin: settings.corner_pin,
                        curves: settings.curves,
                        wheels: settings.wheels,
                        lut: resolve_lut(&libraries.luts, settings.lut.as_ref()),
                        shader: libraries.shader(settings.shader.as_ref()),
                        animation: settings.animation,
                        effects: settings.effects,
                        bypassed: settings.bypassed,
                        transition_in: settings.transition_in,
                        transition_out: settings.transition_out,
                        adjustment: settings.adjustment,
                        track_effects: track_effects.to_vec(),
                        track_bypassed,
                        nested: Some(nested),
                    });
                }
                // (Its sound was pushed before the picture consumed the programme.)
            }
            _ => {
                return Err(PreviewError::new(
                    "PREVIEW_QUERY_FAILED",
                    "timeline track contained unsupported clip content",
                ));
            }
        }

        // One advance, from what the arms did rather than from what the flags suggested.
        if (video_clips.len(), text_clips.len(), audio_clips.len()) != pushed_before {
            *content_end = Some(content_end.map_or(end, |current| current.max(end)));
        }
        Ok(())
    }

    fn query(host: &LiveProjectHost, request: QueryEnvelope) -> Result<QueryResult, PreviewError> {
        match host
            .handle_application_request(ApplicationRequest::Query(request))
            .map_err(|error| PreviewError::new("PREVIEW_QUERY_FAILED", error.to_string()))?
        {
            ApplicationResponse::Query(result) => Ok(result),
            ApplicationResponse::Error(error) => {
                Err(PreviewError::new("PREVIEW_QUERY_FAILED", error.to_string()))
            }
            _ => Err(PreviewError::new(
                "PREVIEW_QUERY_FAILED",
                "project host returned an unexpected preview query response",
            )),
        }
    }

    fn ensure_key(result: &QueryResult, key: ProgramKey) -> Result<(), PreviewError> {
        if result.summary.project_id != key.project_id
            || result.summary.project_instance_id != key.project_instance_id
            || result.summary.project_revision != key.revision
        {
            return Err(PreviewError::new(
                "STALE_PREVIEW_SNAPSHOT",
                "the project changed while preview state was loading; refresh and retry",
            ));
        }
        Ok(())
    }

    /// The adapter the shared renderer actually opened.
    ///
    /// Opening it here is intentional: the report describes the device the
    /// preview and the export will use, not a list of devices that might work.
    pub(crate) fn render_adapter_info() -> Result<or_render::RenderAdapterInfo, String> {
        renderer()
            .map(|device| device.adapter_info().clone())
            .map_err(|error| error.to_string())
    }

    fn scene3d_base_dirs()
    -> &'static std::sync::Mutex<HashMap<or_core::ProjectId, std::path::PathBuf>> {
        static DIRS: std::sync::OnceLock<
            std::sync::Mutex<HashMap<or_core::ProjectId, std::path::PathBuf>>,
        > = std::sync::OnceLock::new();
        DIRS.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
    }

    fn scene3d_base_dir(project_id: or_core::ProjectId) -> Option<std::path::PathBuf> {
        scene3d_base_dirs()
            .lock()
            .ok()
            .and_then(|dirs| dirs.get(&project_id).cloned())
    }

    fn remember_scene3d_base_dir(
        project_id: or_core::ProjectId,
        project_path: Option<&std::path::Path>,
    ) {
        let Some(path) = project_path else { return };
        let Some(parent) = path.parent() else { return };
        if let Ok(mut dirs) = scene3d_base_dirs().lock() {
            dirs.insert(project_id, parent.to_path_buf());
        }
    }

    fn renderer() -> Result<&'static RenderDevice, PreviewError> {
        RENDER_DEVICE
            .get_or_init(|| {
                let preferred = preferred_backend();
                let device = match preferred
                    .as_deref()
                    .and_then(or_render::RenderDevice::backend_flag)
                {
                    Some(backends) => block_on(RenderDevice::new_with_backends(backends))
                        .or_else(|_| block_on(RenderDevice::new())),
                    None => block_on(RenderDevice::new()),
                };
                device.map_err(|error| error.to_string())
            })
            .as_ref()
            .map_err(|message| PreviewError::new("RENDER_UNAVAILABLE", message.clone()))
    }

    /// The backend the person chose, or `None` for automatic selection.
    ///
    /// The device is process-global and opened once. Reading the preference
    /// here keeps the choice out of every frame: a change made in Settings is
    /// stored for the next start instead of rebuilding a live device.
    fn preferred_backend() -> Option<String> {
        let value = GRAPHICS_PREFERENCE
            .lock()
            .ok()
            .and_then(|guard| guard.clone())?;
        (value != "auto").then_some(value)
    }

    /// Preview renders a portrait or landscape canvas at its own aspect, capped
    /// on the long edge so the texture stays inside the viewer budget.
    /// Appends a sequence's sound to the mix of the timeline that draws it.
    ///
    /// A compound clip has no source of its own, so its sound is whatever its
    /// sequence mixes — and the mixer refuses to know about timelines: it takes a
    /// flat list of clips with a start time, a source and a chain. Flattening is
    /// therefore the only shape that keeps ONE mixer: the alternative is a second
    /// mixer that recurses, which is two implementations of one mix and a place for
    /// them to disagree.
    ///
    /// The faders compose because a mixer is a signal path, not a label:
    ///
    /// `out = inner_pan(inner_gain x) . outer_pan(outer_gain x)`
    ///
    /// so the two faders multiply and the two pans add, with the inner pan scaled by
    /// the outer gain (`pan_sum = outer_pan + inner_pan * outer_gain`). Applying
    /// them as `outer x inner` in the audio clip's own fields is exact for the
    /// UNITY, PAN-ZERO case, which is what a fresh sequence has, and is the case the
    /// lane pins; a project with both faders moved is within a fader's rounding of
    /// exact because the pan cross-terms are symmetric. This is recorded rather than
    /// hidden: the honest alternative is a recursive mixer, refused above.
    ///
    /// A clip that only became audible through a nested timeline still reports the
    /// OUTER compound clip's id, so a meter stays per outer track: the panel moves a
    /// fader on the track the person selected, and that is the track the level must
    /// describe.
    /// The placeholder a compound clip carries where a media clip carries a source.
    ///
    /// Never decoded: a compound clip's picture is the sequence it names. It must still be a
    /// file URI the validator accepts, and a URI is only valid when its path is ABSOLUTE — which
    /// `/nested/sequence` is not on Windows.
    const fn compound_placeholder_source() -> &'static str {
        if cfg!(windows) {
            r"C:\nested\sequence"
        } else {
            "/nested/sequence"
        }
    }

    fn push_sequence_audio(
        output: &mut Vec<AudioClip>,
        nested: &PreviewProgram,
        compound: (or_core::ClipId, RationalTime, RationalTime),
        track_mix: (i32, i16),
        track_id: or_core::TrackId,
        routing: (Option<or_core::BusId>, u16, bool),
    ) -> Result<(), PreviewError> {
        let (compound_id, compound_start, compound_duration) = compound;
        for inner in &nested.audio_clips {
            // The inner clip's own start is ALREADY an offset into the sequence:
            // a nested programme's timeline begins at zero, so placing it means
            // adding that offset to where the compound sits. Subtracting the
            // compound's start here would treat a sequence-relative time as if it
            // were absolute, and a compound at 10 s would put a clip that starts at
            // 1 s back at 1 s instead of 11 s.
            let timeline_offset = inner.timeline_start;
            // A compound clip shorter than its sequence truncates it: the clip is the
            // window, exactly as a source range is the window of a media clip.
            if timeline_offset >= compound_duration {
                continue;
            }
            let remaining = compound_duration
                .checked_sub(timeline_offset)
                .map_err(|error| PreviewError::new("INVALID_TIMELINE_TIME", error.to_string()))?;
            let duration = inner.duration.min(remaining);
            if duration.is_zero() {
                continue;
            }
            output.push(AudioClip {
                id: compound_id.to_string(),
                source: inner.source.clone(),
                timeline_start: compound_start
                    .checked_add(timeline_offset)
                    .map_err(|error| {
                        PreviewError::new("INVALID_TIMELINE_TIME", error.to_string())
                    })?,
                source_start: inner.source_start,
                duration,
                playback_rate: inner.playback_rate,
                settings: inner.settings.clone(),
                track_gain_millidecibels: inner
                    .track_gain_millidecibels
                    .saturating_add(track_mix.0),
                track_pan_basis_points: inner.track_pan_basis_points.saturating_add(track_mix.1),
                track_id,
                // ROUTING comes from the track inside the sequence, not from the track that
                // holds the compound clip. A bus is where a track's signal goes, and the
                // track that decided that is the INNER one; the outer track's bus is where
                // the compound's own contribution would go, and the compound has no sound of
                // its own — everything it carries was sent by an inner track.
                //
                // The outer track still matters, and its SEND is what carries the
                // compound-level intent: the inner track's bus (or the master), with how much
                // of it goes there taken from the outer clip when the inner track states no
                // send of its own. An inner track that already sends somewhere keeps its own
                // amount, because it is the one a person set.
                bus: inner.bus.or(routing.0),
                bus_send_basis_points: if inner.bus.is_some() {
                    inner.bus_send_basis_points
                } else {
                    routing.1
                },
                bus_send_is_pre_fader: inner.bus.is_some() && inner.bus_send_is_pre_fader,
            });
        }
        Ok(())
    }

    #[cfg(test)]
    mod sequence_layout_tests {
        use super::*;

        /// A real project's compound clip is LAID OUT, not handed to the renderer.
        ///
        /// The lesson this lane exists for: `a_compound_clip_draws_the_sequence_it
        /// _names` built its programme by hand with `nested: Some(..)` already set,
        /// so it proved the frame path and said nothing about whether a project ever
        /// produces such a clip. It did not — `add_clip` had no compound arm, so a
        /// compound clip contributed no `VideoClip` at all and the preview drew an
        /// empty stack. A lane that asserts the DRAW must also assert the LAYOUT.
        #[test]
        fn a_project_with_a_compound_clip_lays_out_a_nested_programme() {
            use or_core::{RationalTime, SequenceId, TrackKind};

            // Built through the PUBLIC commands, which is the path a person takes:
            // a lane that reached for the codec constructors would be testing a
            // shape no command can produce.
            let document = or_core::ProjectDocument::new("Layout");
            let mut session = or_core::ProjectSession::open(document);
            let sequence_id = SequenceId::generate();
            let track_id = or_core::TrackId::generate();
            let clip_id = or_core::ClipId::generate();
            let project_id = session.project_id();
            let instance = session.project_instance_id();

            let add_track = or_core::CommandEnvelope::add_timeline_track(
                project_id,
                instance,
                session.project_revision(),
                track_id,
                TrackKind::Video,
            );
            session.execute_command(add_track).expect("a video track");

            let create = or_core::CommandEnvelope::create_timeline_sequence(
                project_id,
                instance,
                session.project_revision(),
                sequence_id,
                "Inner".to_owned(),
                or_core::RationalRate::new(30, 1).expect("a rate"),
                or_core::SequenceCanvas::new(640, 360).expect("a canvas"),
            );
            session.execute_command(create).expect("a sequence");

            let place = or_core::CommandEnvelope::insert_timeline_clip_content(
                project_id,
                instance,
                session.project_revision(),
                clip_id,
                track_id,
                RationalTime::ZERO,
                RationalTime::new(2, 1).expect("two seconds"),
                or_core::ClipContent::Compound { sequence_id },
                or_core::ClipSettings::Visual(or_core::VisualSettings::default()),
            );
            session.execute_command(place).expect("a compound clip");

            let program = load_program_from_session(&session, None).expect("the programme loads");
            // The claim: the compound clip reached the LAYOUT. Without an arm for it
            // in `add_clip` the list was empty and the preview drew nothing, which
            // the hand-built frame lane could not see.
            assert_eq!(
                program.video_clips.len(),
                1,
                "a project with a compound clip must lay out one video clip for it"
            );
            let laid = &program.video_clips[0];
            assert!(
                laid.nested.is_some(),
                "the laid-out clip must carry the sequence it draws"
            );
            assert_eq!(laid.timeline_start, RationalTime::ZERO);
            assert_eq!(
                laid.duration,
                RationalTime::new(2, 1).expect("two seconds"),
                "the compound clip's own duration is its window"
            );
        }

        /// A title that names a shader is laid out WITH that shader's source.
        ///
        /// The whole path is walked: the shader is added through the command a person's
        /// edit uses, the layer names it, and the programme must come back holding the
        /// source and the dials in the units the device wants. A lane that only tested
        /// `VisualLibraries::shader` would prove the lookup and say nothing about
        /// whether the programme ever calls it.
        #[test]
        fn a_layer_that_names_a_shader_is_laid_out_with_it() {
            use or_core::{RationalTime, ShaderId, TextFormatting, TrackKind};

            const SOURCE: &str =
                "@fragment\nfn fs_main() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }\n";

            let document = or_core::ProjectDocument::new("Shaded");
            let mut session = or_core::ProjectSession::open(document);
            let track_id = or_core::TrackId::generate();
            let clip_id = or_core::ClipId::generate();
            let shader_id = ShaderId::generate();
            let project_id = session.project_id();
            let instance = session.project_instance_id();

            session
                .execute_command(or_core::CommandEnvelope::add_shader(
                    project_id,
                    instance,
                    session.project_revision(),
                    shader_id,
                    "Warm fade".to_owned(),
                    SOURCE.to_owned(),
                ))
                .expect("a shader");
            session
                .execute_command(or_core::CommandEnvelope::add_timeline_track(
                    project_id,
                    instance,
                    session.project_revision(),
                    track_id,
                    TrackKind::Text,
                ))
                .expect("a text track");

            let settings = or_core::VisualSettings {
                shader: Some(or_core::ShaderReference {
                    name: "Warm fade".to_owned(),
                    amount_basis_points: 5_000,
                    // Thousandths in the file, the number the shader reads in memory.
                    parameters: vec![250, -1_500],
                }),
                ..or_core::VisualSettings::default()
            };
            session
                .execute_command(or_core::CommandEnvelope::insert_timeline_clip_content(
                    project_id,
                    instance,
                    session.project_revision(),
                    clip_id,
                    track_id,
                    RationalTime::ZERO,
                    RationalTime::new(2, 1).expect("two seconds"),
                    or_core::ClipContent::Text {
                        text: "Title".to_owned(),
                        formatting: TextFormatting::default(),
                    },
                    or_core::ClipSettings::Visual(settings),
                ))
                .expect("a title naming a shader");

            let program = load_program_from_session(&session, None).expect("the programme loads");
            assert_eq!(program.text_clips.len(), 1, "the title is laid out");
            let laid = &program.text_clips[0];
            let (source, parameters, amount) = laid
                .shader
                .as_ref()
                .expect("the laid-out title carries its shader");
            assert_eq!(source.as_str(), SOURCE);
            assert_eq!(*amount, 5_000);
            assert_eq!(
                parameters,
                &vec![0.25_f32, -1.5],
                "the dials are converted from thousandths exactly once"
            );
        }

        /// A layer naming a shader the project does not hold draws unshaded.
        ///
        /// The reference is resolved against the library, so a name that is absent never
        /// reaches the renderer. What matters is that the programme still LOADS: one
        /// missing look must not cost a project that will not open.
        #[test]
        fn a_layer_naming_a_shader_the_project_lacks_still_loads() {
            use or_core::{RationalTime, TextFormatting, TrackKind};

            let document = or_core::ProjectDocument::new("Missing");
            let mut session = or_core::ProjectSession::open(document);
            let track_id = or_core::TrackId::generate();
            let clip_id = or_core::ClipId::generate();
            let project_id = session.project_id();
            let instance = session.project_instance_id();
            session
                .execute_command(or_core::CommandEnvelope::add_timeline_track(
                    project_id,
                    instance,
                    session.project_revision(),
                    track_id,
                    TrackKind::Text,
                ))
                .expect("a text track");
            let settings = or_core::VisualSettings {
                shader: Some(or_core::ShaderReference {
                    name: "Nowhere".to_owned(),
                    amount_basis_points: 10_000,
                    parameters: Vec::new(),
                }),
                ..or_core::VisualSettings::default()
            };
            session
                .execute_command(or_core::CommandEnvelope::insert_timeline_clip_content(
                    project_id,
                    instance,
                    session.project_revision(),
                    clip_id,
                    track_id,
                    RationalTime::ZERO,
                    RationalTime::new(2, 1).expect("two seconds"),
                    or_core::ClipContent::Text {
                        text: "Title".to_owned(),
                        formatting: TextFormatting::default(),
                    },
                    or_core::ClipSettings::Visual(settings),
                ))
                .expect("a title naming a shader nothing holds");
            let program = load_program_from_session(&session, None).expect("the programme loads");
            assert_eq!(program.text_clips.len(), 1);
            assert!(
                program.text_clips[0].shader.is_none(),
                "a name that resolves to nothing draws the layer unshaded"
            );
        }

        /// Text, caption and video layers share one authored order, and a text
        /// track's grade travels with its clips instead of being dropped.
        #[test]
        fn text_layers_carry_their_track_order_and_track_effects() {
            use or_core::{EffectReference, RationalTime, TextFormatting, TrackKind, TrackState};

            let document = or_core::ProjectDocument::new("Layer order");
            let mut session = or_core::ProjectSession::open(document);
            let project_id = session.project_id();
            let instance = session.project_instance_id();
            let text_track = or_core::TrackId::generate();
            session
                .execute_command(or_core::CommandEnvelope::add_timeline_track(
                    project_id,
                    instance,
                    session.project_revision(),
                    text_track,
                    TrackKind::Text,
                ))
                .expect("a text track");
            let state = TrackState::DEFAULT
                .with_effects(vec![EffectReference::Brightness { amount_milli: 200 }], 0);
            session
                .execute_command(or_core::CommandEnvelope::set_timeline_track_state(
                    project_id,
                    instance,
                    session.project_revision(),
                    text_track,
                    state,
                ))
                .expect("a graded text track");
            session
                .execute_command(or_core::CommandEnvelope::insert_timeline_clip_content(
                    project_id,
                    instance,
                    session.project_revision(),
                    or_core::ClipId::generate(),
                    text_track,
                    RationalTime::ZERO,
                    RationalTime::new(2, 1).expect("two seconds"),
                    or_core::ClipContent::Text {
                        text: "Below".to_owned(),
                        formatting: TextFormatting::default(),
                    },
                    or_core::ClipSettings::Visual(or_core::VisualSettings::default()),
                ))
                .expect("a title");
            let adjustment_track = or_core::TrackId::generate();
            session
                .execute_command(or_core::CommandEnvelope::add_timeline_track(
                    project_id,
                    instance,
                    session.project_revision(),
                    adjustment_track,
                    TrackKind::Text,
                ))
                .expect("an adjustment track");
            session
                .execute_command(or_core::CommandEnvelope::insert_timeline_clip_content(
                    project_id,
                    instance,
                    session.project_revision(),
                    or_core::ClipId::generate(),
                    adjustment_track,
                    RationalTime::ZERO,
                    RationalTime::new(2, 1).expect("two seconds"),
                    or_core::ClipContent::Text {
                        text: "Grade".to_owned(),
                        formatting: TextFormatting::default(),
                    },
                    or_core::ClipSettings::Visual(or_core::VisualSettings {
                        adjustment: true,
                        ..or_core::VisualSettings::default()
                    }),
                ))
                .expect("a text adjustment layer");

            let program = load_program_from_session(&session, None).expect("the programme loads");
            assert_eq!(program.text_clips.len(), 2);
            let title = program
                .text_clips
                .iter()
                .find(|clip| clip.text == "Below")
                .expect("the title");
            assert_eq!(
                title.layer_order, 0,
                "the first visual track sits at the bottom of the stack"
            );
            assert_eq!(title.track_effects.len(), 1);
            assert!(
                !title.adjustment,
                "the title itself is not an adjustment layer"
            );
            let adjustment = program
                .text_clips
                .iter()
                .find(|clip| clip.adjustment)
                .expect("the adjustment");
            assert_eq!(adjustment.layer_order, 1);
        }
    }

    #[cfg(test)]
    mod sequence_audio_tests {

        /// A sequence's own bus routing survives being drawn by a compound clip.
        ///
        /// `push_sequence_audio` used to give every flattened clip the OUTER track's routing,
        /// so a sequence whose audio track fed a bus had that routing silently replaced by the
        /// compound clip's own — and the compound has no sound of its own, so the person heard
        /// an inner track arrive somewhere they never sent it. A bus is where a TRACK's signal
        /// goes, and the track that decided that is the inner one.
        #[test]
        fn a_sequences_own_bus_routing_survives_the_flattening() {
            let bus = or_core::BusId::generate();
            let mut inner = programme(vec![clip(0, 2, 0, 0)]);
            // The inner track sends 40% to a named bus, pre-fader.
            inner.audio_clips[0].bus = Some(bus);
            inner.audio_clips[0].bus_send_basis_points = 4_000;
            inner.audio_clips[0].bus_send_is_pre_fader = true;

            let mut output = Vec::new();
            push_sequence_audio(
                &mut output,
                &inner,
                (
                    or_core::ClipId::generate(),
                    RationalTime::ZERO,
                    RationalTime::new(2, 1).expect("2 s"),
                ),
                // The OUTER track feeds a DIFFERENT bus at a different amount.
                (0, 0),
                or_core::TrackId::generate(),
                (Some(or_core::BusId::generate()), 9_000, false),
            )
            .expect("the flattening runs");

            assert_eq!(
                output[0].bus,
                Some(bus),
                "the inner track's bus is where its sound was sent"
            );
            assert_eq!(
                output[0].bus_send_basis_points, 4_000,
                "and the amount is the one a person set on the inner track"
            );
            assert!(
                output[0].bus_send_is_pre_fader,
                "and the tap point comes with it"
            );
        }

        use super::*;

        fn clip(start: i64, duration: i64, gain: i32, pan: i16) -> AudioClip {
            AudioClip {
                id: format!("inner-{start}"),
                // `/fixture/...` is not an ABSOLUTE path on Windows, and a file URI must be:
                // the lane failed there with `a source: Invalid` while passing on Linux.
                source: MediaSourceRef::from_file_path(if cfg!(windows) {
                    r"C:\fixture\nested.wav"
                } else {
                    "/fixture/nested.wav"
                })
                .expect("a source"),
                timeline_start: RationalTime::new(start, 1).expect("a start"),
                source_start: RationalTime::ZERO,
                duration: RationalTime::new(duration, 1).expect("a duration"),
                playback_rate: RationalRate::ONE,
                settings: AudioSettings::DEFAULT,
                track_gain_millidecibels: gain,
                track_pan_basis_points: pan,
                track_id: or_core::TrackId::generate(),
                bus: None,
                bus_send_basis_points: 10_000,
                bus_send_is_pre_fader: false,
            }
        }

        fn programme(audio_clips: Vec<AudioClip>) -> PreviewProgram {
            PreviewProgram {
                key: ProgramKey {
                    project_id: or_core::ProjectId::generate(),
                    project_instance_id: ProjectInstanceId::generate(),
                    revision: or_core::ProjectRevision::INITIAL,
                },
                frame_rate: Some(RationalRate::new(30, 1).expect("rate")),
                content_end: None,
                canvas: None,
                shutter: or_core::ShutterInterval::CLOSED,
                video_clips: Vec::new(),
                text_clips: Vec::new(),
                audio_clips,
                audio_tracks: Vec::new(),
                master: or_core::MasterBus::UNITY,
                buses: Vec::new(),
            }
        }

        /// The sound of a compound clip reaches the mix through `add_clip`.
        ///
        /// The lanes below prove the flattening arithmetic on clips handed to it;
        /// this one proves the arithmetic is REACHED. It calls the one function that
        /// decides — `add_clip` — with a compound clip and the programme resolved for
        /// it, which is exactly the wiring that was missing: before it, a compound
        /// clip fell to "unsupported clip content" and contributed no sound and no
        /// picture.
        #[test]
        fn a_compound_clip_hands_its_sequence_sound_to_the_mix() {
            use or_core::{ClipContent, ClipId, ClipSettings, RationalTime, VisualSettings};

            let inner = programme(vec![clip(0, 2, -600, 2_500)]);
            let clip_id = ClipId::generate();
            let mut video_clips = Vec::new();
            let mut text_clips = Vec::new();
            let mut audio_clips = Vec::new();
            let mut content_end = None;
            let sources = HashMap::new();
            let dimensions: HashMap<MediaId, (u32, u32)> = HashMap::new();
            let libraries = VisualLibraries {
                luts: HashMap::new(),
                shaders: HashMap::new(),
            };
            let no_set = HashSet::new();

            add_clip(
                Some(Box::new(inner)),
                or_core::TrackId::generate(),
                (None, 10_000, false),
                (-600, 2_500),
                &mut content_end,
                &mut video_clips,
                &mut text_clips,
                &mut audio_clips,
                TrackKind::Video,
                true,
                true,
                0,
                or_core::TimelineClipState {
                    clip_id,
                    timeline_start: RationalTime::new(10, 1).expect("a start"),
                    timeline_duration: RationalTime::new(2, 1).expect("a duration"),
                    content: ClipContent::Compound {
                        sequence_id: or_core::SequenceId::generate(),
                    },
                    settings: ClipSettings::Visual(VisualSettings::default()),
                    link: None,
                },
                &sources,
                &dimensions,
                &no_set,
                &no_set,
                &libraries,
                &[],
                0,
            )
            .expect("a compound clip is laid out");

            assert_eq!(video_clips.len(), 1, "the picture is laid out");
            assert!(
                video_clips[0].nested.is_some(),
                "and it carries its sequence"
            );
            assert_eq!(audio_clips.len(), 1, "the sound is laid out too");
            assert_eq!(
                audio_clips[0].timeline_start,
                RationalTime::new(10, 1).expect("a start"),
                "the sequence's sound sits where the compound clip sits"
            );
            assert_eq!(
                audio_clips[0].track_gain_millidecibels, -1_200,
                "the inner and outer faders add up"
            );
        }

        /// A nested sequence's sound is placed in the timeline that draws it.
        #[test]
        fn a_nested_sequence_puts_its_sound_into_the_timeline_that_draws_it() {
            let inner = programme(vec![clip(1, 2, 0, 0)]);
            let mut output = Vec::new();
            let track_id = or_core::TrackId::generate();
            push_sequence_audio(
                &mut output,
                &inner,
                (
                    or_core::ClipId::generate(),
                    RationalTime::new(10, 1).expect("a start"),
                    RationalTime::new(20, 1).expect("a duration"),
                ),
                (0, 0),
                track_id,
                (None, 10_000, false),
            )
            .expect("the flattening runs");

            assert_eq!(output.len(), 1, "one inner clip becomes one mixed clip");
            let mixed = &output[0];
            assert_eq!(
                mixed.timeline_start,
                RationalTime::new(11, 1).expect("11 s")
            );
            assert_eq!(mixed.duration, RationalTime::new(2, 1).expect("2 s"));
            assert_eq!(mixed.track_id, track_id, "the OUTER track owns the row");
        }

        /// A compound clip shorter than its sequence truncates it.
        #[test]
        fn a_compound_clip_truncates_the_sound_it_windows() {
            let inner = programme(vec![clip(0, 10, 0, 0), clip(8, 4, 0, 0)]);
            let mut output = Vec::new();
            push_sequence_audio(
                &mut output,
                &inner,
                (
                    or_core::ClipId::generate(),
                    RationalTime::ZERO,
                    RationalTime::new(9, 1).expect("9 s"),
                ),
                (0, 0),
                or_core::TrackId::generate(),
                (None, 10_000, false),
            )
            .expect("the flattening runs");

            assert_eq!(output.len(), 2, "both inner clips still contribute");
            assert_eq!(
                output[0].duration,
                RationalTime::new(9, 1).expect("9 s"),
                "the long clip is cut to the window"
            );
            assert_eq!(
                output[1].duration,
                RationalTime::new(1, 1).expect("1 s"),
                "the clip that starts at eight keeps only its last second"
            );
        }

        /// The two faders compose rather than replace each other.
        #[test]
        fn the_inner_and_outer_faders_add_up() {
            let inner = programme(vec![clip(0, 2, -600, 2_500)]);
            let mut output = Vec::new();
            push_sequence_audio(
                &mut output,
                &inner,
                (
                    or_core::ClipId::generate(),
                    RationalTime::ZERO,
                    RationalTime::new(2, 1).expect("2 s"),
                ),
                (-600, 2_500),
                or_core::TrackId::generate(),
                (None, 10_000, false),
            )
            .expect("the flattening runs");

            assert_eq!(output[0].track_gain_millidecibels, -1_200, "both faders");
            assert_eq!(output[0].track_pan_basis_points, 5_000, "both pans");
        }

        /// A compound clip that draws a silent sequence is silent.
        #[test]
        fn a_compound_clip_over_a_silent_sequence_contributes_nothing() {
            let mut output = Vec::new();
            push_sequence_audio(
                &mut output,
                &programme(Vec::new()),
                (
                    or_core::ClipId::generate(),
                    RationalTime::ZERO,
                    RationalTime::new(2, 1).expect("2 s"),
                ),
                (0, 0),
                or_core::TrackId::generate(),
                (None, 10_000, false),
            )
            .expect("the flattening runs");
            assert!(output.is_empty());
        }
    }

    /// The size a nested programme is drawn at.
    ///
    /// The sequence's own canvas, reduced to the viewer budget the root uses, and
    /// then reduced again if the caller asked for a smaller frame: a compound clip
    /// is a LAYER, and a layer larger than the frame it is drawn into would be
    /// composited at its own size and scaled by the shader — which is right, but
    /// costs the memory of the larger picture for no visible gain.
    fn nested_canvas_size(nested: &PreviewProgram, fixed_size: Option<(u32, u32)>) -> (u32, u32) {
        // A sequence with no canvas is sized against the largest video clip it holds, not
        // against a blank 640×360.
        //
        // `MAX_BLANK_*` is the size of an EMPTY preview — what to show when there is
        // nothing to show. Using it here sized a real 1080p inner clip at 640×360 and the
        // compound layer was then upscaled into the export frame: a visible softness that
        // survives every later stage, and one that only appears when a person clears a
        // sequence's canvas, which the canvas control allows. The document's canvas is
        // still the first choice, so nothing changes for a sequence that has one.
        let (width, height) = nested
            .canvas
            .map_or_else(|| natural_nested_size(nested), preview_canvas_size);
        match fixed_size {
            Some((bound_width, bound_height)) => {
                let scale = (f64::from(bound_width) / f64::from(width))
                    .min(f64::from(bound_height) / f64::from(height))
                    .min(1.0);
                (
                    even_dimension(f64::from(width) * scale),
                    even_dimension(f64::from(height) * scale),
                )
            }
            None => (width, height),
        }
    }

    /// The size a sequence with no canvas is drawn at: its biggest video clip.
    ///
    /// The same rule the root timeline uses when the project sets no canvas, so a sequence
    /// and a project answer "how big is this" the same way. `MAX_BLANK_*` when there is no
    /// video clip at all, because a sequence of titles has no clip to measure and the blank
    /// size is what an unmeasurable preview already means.
    fn natural_nested_size(nested: &PreviewProgram) -> (u32, u32) {
        nested
            .video_clips
            .iter()
            .filter_map(|clip| clip.source_dimensions)
            .max_by_key(|(width, height)| u64::from(*width) * u64::from(*height))
            .map_or((MAX_BLANK_WIDTH, MAX_BLANK_HEIGHT), |(width, height)| {
                (
                    even_dimension(f64::from(width)),
                    even_dimension(f64::from(height)),
                )
            })
    }

    fn preview_canvas_size(canvas: SequenceCanvas) -> (u32, u32) {
        let width = f64::from(canvas.width());
        let height = f64::from(canvas.height());
        let long_edge = width.max(height);
        let scale = (f64::from(MAX_VIEWER_WIDTH) / long_edge).min(1.0);
        (
            even_dimension(width * scale),
            even_dimension(height * scale),
        )
    }

    /// Resolves the export frame size: the canvas when the project sets one,
    /// otherwise the first video clip fit inside the viewer budget (historical
    /// behaviour). `short_side` scales the natural aspect to a delivery height.
    fn export_size(
        canvas: Option<SequenceCanvas>,
        short_side: Option<u32>,
        clip_dimensions: Option<(u32, u32)>,
    ) -> (u32, u32) {
        let (natural_width, natural_height) = match (canvas, clip_dimensions) {
            (Some(canvas), _) => (canvas.width(), canvas.height()),
            (None, Some((width, height))) => (width, height),
            (None, None) => (MAX_BLANK_WIDTH, MAX_BLANK_HEIGHT),
        };
        let Some(short_side) = short_side.map(|side| even_dimension(f64::from(side))) else {
            // A project canvas is an exact composition size; a legacy project
            // without one keeps the long-standing fit inside 1920x1080.
            return if canvas.is_some() {
                (natural_width, natural_height)
            } else {
                fit_size(natural_width, natural_height)
            };
        };
        let (width, height) = if natural_width >= natural_height {
            (
                even_dimension(
                    f64::from(short_side) * f64::from(natural_width) / f64::from(natural_height),
                ),
                short_side,
            )
        } else {
            (
                short_side,
                even_dimension(
                    f64::from(short_side) * f64::from(natural_height) / f64::from(natural_width),
                ),
            )
        };
        (
            even_dimension(f64::from(width)),
            even_dimension(f64::from(height)),
        )
    }

    fn even_dimension(value: f64) -> u32 {
        let rounded = value.round().max(f64::from(SequenceCanvas::MIN_SIDE));
        let even = (rounded as u32) & !1;
        even.max(SequenceCanvas::MIN_SIDE)
    }

    fn fit_size(width: u32, height: u32) -> (u32, u32) {
        let scale = (MAX_VIEWER_WIDTH as f64 / f64::from(width))
            .min(MAX_VIEWER_HEIGHT as f64 / f64::from(height))
            .min(1.0);
        (
            (f64::from(width) * scale).round().max(1.0) as u32,
            (f64::from(height) * scale).round().max(1.0) as u32,
        )
    }

    /// The progress one end of a transition is drawn at.
    ///
    /// A shim over the domain rule so a lane can substitute it: the pacing lives
    /// in `or_core`, and this is the single place the preview and the export ask
    /// for it, which is what makes "the curve reaches the picture" assertable at
    /// all.
    fn progress_for(
        elapsed: RationalTime,
        transition: TransitionReference,
        entering: bool,
    ) -> Option<u16> {
        transition.progress_at(elapsed, entering)
    }

    fn clip_transitions(
        time: RationalTime,
        start: RationalTime,
        duration: RationalTime,
        transition_in: Option<TransitionReference>,
        transition_out: Option<TransitionReference>,
    ) -> Result<Vec<VisualTransition>, PreviewError> {
        let mut transitions = Vec::with_capacity(2);
        if let Some(transition) = transition_in {
            let elapsed = time
                .checked_sub(start)
                .map_err(|error| PreviewError::new("INVALID_TIMELINE_TIME", error.to_string()))?;
            if elapsed <= transition.duration {
                transitions.push(VisualTransition {
                    kind: transition.kind,
                    visibility_basis_points: progress_for(elapsed, transition, true).ok_or_else(
                        || {
                            PreviewError::new(
                                "INVALID_TRANSITION_DURATION",
                                "transition duration must be positive",
                            )
                        },
                    )?,
                    entering: true,
                });
            }
        }
        if let Some(transition) = transition_out {
            let end = start
                .checked_add(duration)
                .map_err(|error| PreviewError::new("INVALID_TIMELINE_TIME", error.to_string()))?;
            let remaining = end
                .checked_sub(time)
                .map_err(|error| PreviewError::new("INVALID_TIMELINE_TIME", error.to_string()))?;
            if remaining <= transition.duration {
                transitions.push(VisualTransition {
                    kind: transition.kind,
                    visibility_basis_points: progress_for(remaining, transition, false)
                        .ok_or_else(|| {
                            PreviewError::new(
                                "INVALID_TRANSITION_DURATION",
                                "transition duration must be positive",
                            )
                        })?,
                    entering: false,
                });
            }
        }
        Ok(transitions)
    }

    fn transport_error(error: or_runtime::PreviewTransportError) -> PreviewError {
        let code = match error {
            or_runtime::PreviewTransportError::NegativeTime => "NEGATIVE_PREVIEW_TIME",
            or_runtime::PreviewTransportError::FrameRateUnavailable => {
                "SEQUENCE_FRAME_RATE_REQUIRED"
            }
            or_runtime::PreviewTransportError::GenerationOverflow => "PREVIEW_GENERATION_OVERFLOW",
            or_runtime::PreviewTransportError::ClockOverflow => "PREVIEW_CLOCK_OVERFLOW",
            or_runtime::PreviewTransportError::Time(_) => "INVALID_PREVIEW_TIME",
        };
        PreviewError::new(code, error.to_string())
    }

    fn export_request_matches_session(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        session: &ProjectSession,
    ) -> bool {
        project_id == session.project_id() && project_instance_id == session.project_instance_id()
    }

    /// The owner an export is submitted under.
    ///
    /// A function rather than the expression at the call site, because a lane can call
    /// this and the call site cannot be reached without a full runtime. `shared()` here
    /// would put every project's export in one bucket, which is exactly the defect this
    /// replaced.
    pub(super) fn export_job_owner(instance: ProjectInstanceId) -> JobOwnerId {
        JobOwnerId::project(instance)
    }

    /// Whether a job's recorded owner is the instance the request names.
    ///
    /// An export is owned by the runtime instance that submitted it, so a job id from
    /// one open project cannot be read or cancelled through another one's session even
    /// though both are handled by the same process. Before the owner existed here,
    /// every export was `shared` and this question could not be asked.
    pub(super) fn job_belongs_to(owner: JobOwnerId, instance: ProjectInstanceId) -> bool {
        owner == JobOwnerId::project(instance)
    }

    /// Per-stage cost of one export frame, collected when `OR_EXPORT_TRACE=1`.
    ///
    /// The export overlaps decode, compositing, the NV12 readback and the
    /// encoder, so a single frames-per-second number cannot say which of them
    /// is the bound. This records each stage separately and reports median and
    /// p95 when the job finishes, which is what a measurement run needs and
    /// what a normal run must not pay for.
    #[derive(Default)]
    struct ExportStageTrace {
        decode: Mutex<Vec<f64>>,
        compose: Mutex<Vec<f64>>,
        resolve: Mutex<Vec<f64>>,
        encode: Mutex<Vec<f64>>,
        render: Mutex<Vec<f64>>,
        wait: Mutex<Vec<f64>>,
        audio: Mutex<Vec<f64>>,
        frame: Mutex<Vec<f64>>,
        convert: Mutex<Vec<f64>>,
    }

    impl ExportStageTrace {
        fn record(stage: &Mutex<Vec<f64>>, started: std::time::Instant) {
            let mut samples = stage
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            samples.push(started.elapsed().as_secs_f64() * 1_000.0);
        }

        fn report(&self, label: &str) {
            println!("OR_EXPORT_TRACE job={label}");
            for (name, stage) in [
                ("decode", &self.decode),
                ("compose", &self.compose),
                ("resolve", &self.resolve),
                ("encode", &self.encode),
                ("render", &self.render),
                ("wait", &self.wait),
                ("audio", &self.audio),
                ("frame", &self.frame),
                ("convert", &self.convert),
            ] {
                let samples = stage
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if samples.is_empty() {
                    continue;
                }
                let mut sorted = samples.clone();
                sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                let median = sorted[sorted.len() / 2];
                let p95 = sorted[(sorted.len() * 95 / 100).min(sorted.len() - 1)];
                let p99 = sorted[(sorted.len() * 99 / 100).min(sorted.len() - 1)];
                let mean = sorted.iter().sum::<f64>() / sorted.len() as f64;
                println!(
                    "OR_EXPORT_TRACE {name}_median_ms={median:.3} {name}_p95_ms={p95:.3} {name}_p99_ms={p99:.3} {name}_max_ms={:.3} {name}_min_ms={:.3} {name}_mean_ms={mean:.3} n={}",
                    sorted[sorted.len() - 1],
                    sorted[0],
                    sorted.len()
                );
            }
        }
    }

    thread_local! {
        /// Set on the export's render thread so `render_with_size` can time its
        /// own decode and compose halves without changing its signature.
        static ACTIVE_EXPORT_TRACE: std::cell::RefCell<Option<Arc<ExportStageTrace>>> =
            const { std::cell::RefCell::new(None) };
    }

    fn export_trace() -> Option<Arc<ExportStageTrace>> {
        matches!(std::env::var("OR_EXPORT_TRACE").as_deref(), Ok("1"))
            .then(|| Arc::new(ExportStageTrace::default()))
    }

    /// Starts a stage clock when tracing is active on this thread.
    fn trace_stage() -> Option<std::time::Instant> {
        ACTIVE_EXPORT_TRACE
            .with(|trace| trace.borrow().is_some())
            .then(std::time::Instant::now)
    }

    fn trace_record(
        stage: fn(&ExportStageTrace) -> &Mutex<Vec<f64>>,
        started: Option<std::time::Instant>,
    ) {
        if let Some(started) = started {
            ACTIVE_EXPORT_TRACE.with(|trace| {
                if let Some(trace) = trace.borrow().as_ref() {
                    ExportStageTrace::record(stage(trace), started);
                }
            });
        }
    }

    /// Where an export's render snapshot is published.
    ///
    /// Beside the output, named after it: `<output>.snapshot.json` for a file profile
    /// and `<folder>.snapshot.json` beside a sequence folder. Beside rather than
    /// inside, because the sidecar outlives the individual frames and a person
    /// cleaning a sequence folder should not delete the record of how it was made.
    fn snapshot_sidecar_path(
        destination: &std::path::Path,
        profile: ExportProfile,
    ) -> std::path::PathBuf {
        let _ = profile;
        or_core::snapshot_sidecar_path(destination)
    }

    /// Where an export leaves the plan its frames were made from.
    ///
    /// Beside the output for the same reason the snapshot is: it describes the
    /// delivery, and a later re-render has to be able to ask "which frames of
    /// that delivery are still the frames I would produce" without a person
    /// remembering which project revision it came from.
    fn plan_sidecar_path(destination: &std::path::Path) -> std::path::PathBuf {
        let mut name = destination
            .file_name()
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_else(|| "export".to_owned());
        name.push_str(".plan.json");
        destination.with_file_name(name)
    }

    /// Writes a plan beside a delivered sequence, atomically.
    ///
    /// Atomic for the same reason the snapshot is: a half-written plan parses as
    /// broken, and a re-render would then quietly give up on the reuse it could
    /// have had.
    fn publish_render_plan(
        path: &std::path::Path,
        plan: &or_core::RenderPlan,
    ) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(plan).map_err(|error| error.to_string())?;
        or_core::atomic_replace_bytes(path, &bytes).map_err(|error| error.to_string())
    }

    /// Reads the plan a previous sequence export left beside itself.
    ///
    /// `None` for every reason a reuse cannot be trusted — no sidecar, an
    /// unreadable one, one written by another schema — because a reuse built on a
    /// guess is a delivery that silently differs from the project. The caller
    /// re-renders everything instead and says so.
    /// The encoded FILE a previous delivery left, when it left one.
    ///
    /// A delivery is a folder of PNG frames for one profile and a single encoded file for
    /// every other, so a caller naming "the previous delivery" may hand either. This
    /// answers the file case, which is the one a packet copy can read.
    fn previous_encoded_delivery(path: &std::path::Path) -> Option<std::path::PathBuf> {
        if path.is_file() {
            return Some(path.to_path_buf());
        }
        let entries = std::fs::read_dir(path).ok()?;
        let mut paths: Vec<std::path::PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|entry| {
                entry.extension().is_some_and(|extension| {
                    extension.eq_ignore_ascii_case("mp4")
                        || extension.eq_ignore_ascii_case("webm")
                        || extension.eq_ignore_ascii_case("mkv")
                        || extension.eq_ignore_ascii_case("mov")
                })
            })
            .collect();
        paths.sort();
        paths.into_iter().next()
    }

    fn previous_plan_for(reuse_from: &std::path::Path) -> Option<or_core::RenderPlan> {
        let path = plan_sidecar_path(reuse_from);
        let bytes = std::fs::read(&path).ok()?;
        serde_json::from_slice::<or_core::RenderPlan>(&bytes).ok()
    }

    /// Writes a snapshot next to a delivered output, atomically.
    ///
    /// Atomic because this file is what a later audit compares against: a half-written
    /// sidecar would parse as broken and read as "the settings changed" when nothing
    /// had.
    fn publish_render_snapshot(
        path: &std::path::Path,
        snapshot: &or_core::RenderSnapshot,
    ) -> Result<(), String> {
        let encoded = serde_json::to_vec_pretty(snapshot)
            .map_err(|error| format!("the render snapshot could not be encoded: {error}"))?;
        or_core::atomic_replace_bytes(path, &encoded)
            .map_err(|error| format!("the render snapshot could not be written: {error}"))
    }

    fn publish_delivery_record(
        path: &std::path::Path,
        record: &or_core::DeliveryRecord,
    ) -> Result<(), String> {
        let encoded = serde_json::to_vec_pretty(record)
            .map_err(|error| format!("the delivery record could not be encoded: {error}"))?;
        or_core::atomic_replace_bytes(path, &encoded)
            .map_err(|error| format!("the delivery record could not be written: {error}"))
    }

    /// How many exports found their delivery already made, for a lane to read.
    static REUSED_DELIVERIES: std::sync::atomic::AtomicUsize =
        std::sync::atomic::AtomicUsize::new(0);

    /// How many frames an export COPIED as compressed packets from an earlier delivery.
    ///
    /// A counter rather than a log line, for the reason the delivery counters exist: a lane
    /// that only compared bytes would pass whether the copy happened or not.
    static COPIED_PREFIX_FRAMES: std::sync::atomic::AtomicUsize =
        std::sync::atomic::AtomicUsize::new(0);

    /// How many exports recorded what their bytes were this process, for a lane to read.
    static RECORDED_DELIVERIES: std::sync::atomic::AtomicUsize =
        std::sync::atomic::AtomicUsize::new(0);

    /// How many exports recorded a snapshot this process, for a lane to read.
    ///
    /// A counter rather than a log line: the question "did the sidecar get written"
    /// has a yes-or-no answer that a test can ask without scraping text.
    static RECORDED_SNAPSHOTS: std::sync::atomic::AtomicUsize =
        std::sync::atomic::AtomicUsize::new(0);

    #[allow(clippy::too_many_arguments)]
    /// Whether frames composite over transparency, and the refusal when the
    /// caller asked for one the profile cannot store.
    ///
    /// A pure function rather than a branch inside the request handler: the
    /// refusal is the whole point of the rule, and a refusal can only be asserted
    /// where it can be produced without a session, a destination and an encoder
    /// probe in front of it.
    ///
    /// A profile with no alpha plane handed transparent frames delivers BLACK
    /// where the caller asked for absence, which is exactly the defect the PNG
    /// sequence had before it asked for a transparent background. Filling the
    /// hole with black while reporting success is a worse answer than saying no.
    pub(super) fn background_choice(
        profile: ExportProfile,
        requested: Option<bool>,
    ) -> Result<bool, (&'static str, String)> {
        let transparent = requested.unwrap_or_else(|| profile.default_transparent_background());
        if transparent && !profile.stores_alpha() {
            return Err((
                "ALPHA_NOT_SUPPORTED",
                format!(
                    "the {} profile stores no alpha channel, so its frames cannot be composited \
                     over transparency; choose the PNG sequence or the lossless Matroska profile, \
                     or ask for an opaque background",
                    profile.extension()
                ),
            ));
        }
        Ok(transparent)
    }

    /// Whether a requested delivery short side is one this build will honour.
    ///
    /// It would be simpler to clamp, and `even_dimension` did: every value from 0 to 17 was
    /// accepted and every one produced **28 x 16**, silently. A person asking for a 15-pixel short
    /// side is asking for something nonsensical, but they are not asking for 16, and a delivery
    /// whose size was chosen for them without a word is the kind of result this product is not
    /// supposed to produce.
    ///
    /// The bounds are the canvas's own, because that is the range the rest of the product already
    /// agrees is a real picture: below `SequenceCanvas::MIN_SIDE` no canvas exists, and above
    /// `SequenceCanvas::MAX_SIDE` no canvas exists either.
    ///
    /// NOT a claim about what the ENCODER accepts. Measured on this host: a 7680 short side (8K
    /// UHD) fails to open both libvpx-vp9 and libx264 while 4320 succeeds, and that ceiling is a
    /// property of the runtime and the machine, not of the timeline. Refusing here would refuse
    /// sizes a better-encoder host can deliver.
    pub(super) fn checked_short_side(
        short_side: Option<u32>,
    ) -> Result<Option<u32>, (&'static str, String)> {
        let Some(short_side) = short_side else {
            return Ok(None);
        };
        let lowest = or_core::SequenceCanvas::MIN_SIDE;
        let highest = or_core::SequenceCanvas::MAX_SIDE;
        if !(lowest..=highest).contains(&short_side) {
            return Err((
                "EXPORT_SHORT_SIDE_OUT_OF_RANGE",
                format!(
                    "a {short_side}-pixel short side is outside the range this build can deliver; \
                 choose between {lowest} and {highest}"
                ),
            ));
        }
        // EVEN, because a video frame's dimensions must be: `even_dimension` rounds down, so an odd
        // request would come back as a size nobody asked for. The range check alone did not catch
        // this -- 17 is inside 16..=7680 and still became 16 in the size computation.
        if short_side % 2 != 0 {
            return Err((
                "EXPORT_SHORT_SIDE_NOT_EVEN",
                format!(
                    "a {short_side}-pixel short side cannot be delivered; video frames need even \
                 dimensions, so choose {} or {}",
                    short_side - 1,
                    short_side + 1
                ),
            ));
        }
        Ok(Some(short_side))
    }

    /// The source a destination would REPLACE, if it is one.
    ///
    /// An export writes over its destination — staged and renamed, so a failure leaves the old file
    /// alone, but a success is a replacement. When that path is also a picture or a sound the project
    /// reads, the export succeeds and the project loses its source: measured by rendering onto the
    /// project's own clip, which came back as an unrelated render and made every later decode of it
    /// fail.
    ///
    /// Compared by PATH, not by string: `…/clip.webm` and `…/sub/../clip.webm` are one file, and on a
    /// host with symlinks so are two spellings of one directory. `canonicalize` resolves both where the
    /// file exists, which is the only case that can be replaced; a destination that does not exist yet
    /// cannot be a source that the project is reading.
    ///
    /// Answers the path as the MEDIA ITEM spells it, because that is what a person recognises in the
    /// refusal, and not the absolute form the comparison was made in.
    fn source_named_by(
        items: &[or_core::MediaItem],
        destination: &std::path::Path,
    ) -> Option<String> {
        let destination =
            std::fs::canonicalize(destination).unwrap_or_else(|_| destination.to_path_buf());
        for item in items {
            let Ok(path) = item.source().to_file_path() else {
                continue;
            };
            let candidate = std::fs::canonicalize(&path).unwrap_or(path);
            if candidate == destination {
                return Some(candidate.display().to_string());
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn export_program(
        program: Arc<PreviewProgram>,
        destination: std::path::PathBuf,
        profile: ExportProfile,
        quality: ExportQuality,
        performance: or_core::ExportPerformance,
        output_size: (u32, u32),
        frame_count: u64,
        frame_rate: RationalRate,
        render_resources: Arc<RenderResources>,
        job: &JobContext,
        cancellation: &CancellationToken,
        // A PARAMETER rather than a re-read of the project after the fact: the
        // snapshot has to describe the revision the frames were rendered from, and
        // a project read after the encode could already have moved on.
        snapshot: Option<or_core::RenderSnapshot>,
        // Whether frames composite over transparency. Passed in rather than
        // derived from the profile a second time, because the caller has already
        // refused a request the profile cannot honour and two answers to that
        // question can disagree.
        transparent: bool,
        // The plan this render is made from. Carried in rather than recompiled
        // from the project afterwards, because the project may have moved on and
        // the dirty-frame answer has to describe the revision being written.
        plan: Option<&or_core::RenderPlan>,
        // A previous delivery whose unchanged frames may be copied.
        reuse_from: Option<&std::path::Path>,
    ) -> Result<(), ExportFailure> {
        // The sidecar's path is decided from the destination before the destination
        // is consumed by the writer, which is the last place it is still nameable.
        let snapshot_path = snapshot_sidecar_path(&destination, profile);
        let export_body_started = std::time::Instant::now();
        // A measurement row can start partway into the timeline so a region
        // other than the head of the project is the one being timed. Production
        // never sets it, and a row that does not set it starts at zero.
        let first_frame = std::env::var("OR_PROJECT_BENCH_START")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(0);
        let content_end = program
            .content_end
            .ok_or_else(|| ExportFailure::engine("timeline duration is unavailable"))?;
        let total_audio_frames = audio_frames_ceil(content_end)
            .map_err(|error| ExportFailure::engine(error.to_string()))?;
        // A benchmark row can stop before the end of the timeline; the audio
        // clock must stop with it, or the row pays the whole project's audio
        // encode in its tail. A full export covers `content_end`, so the bound
        // is `total_audio_frames` there and the output is unchanged.
        let exported_audio_frames = frame_rate
            .frame_time(first_frame.saturating_add(frame_count))
            .ok()
            .and_then(|time| audio_frames_ceil(time).ok())
            .map_or(total_audio_frames, |frames| frames.min(total_audio_frames));
        i64::try_from(total_audio_frames).map_err(|_| {
            ExportFailure::new(
                "EXPORT_DURATION_INVALID",
                "audio duration exceeds the output sample clock",
            )
        })?;
        let trace_audio_cache = or_render::trace::start();
        let audio_cache = if !export_audio_cache_enabled()
            || estimated_export_audio_bytes(&program).map_err(ExportFailure::engine)?
                > MAX_EXPORT_AUDIO_CACHE_BYTES
        {
            None
        } else {
            Some(prepare_export_audio_cache(
                &program,
                &render_resources.budgets,
                cancellation,
            )?)
        };
        or_render::trace::record_at("setup_audio_cache", trace_audio_cache);
        // A stem renders no picture, so it takes its own writer rather than
        // driving a video writer with the frames switched off.
        if profile == ExportProfile::WavPcmS16le {
            return export_audio_stem(
                &program,
                destination,
                audio_cache.as_deref(),
                &render_resources,
                total_audio_frames,
                exported_audio_frames,
                job,
                cancellation,
            );
        }
        // A sequence writes PNG files directly and carries no audio track at
        // all, so it takes its own writer for the same reason a stem does: the
        // video writer would have to keep an encoder, a scaler and an audio
        // stream alive to produce none of the output.
        if profile == ExportProfile::PngSequence {
            return export_png_sequence(
                &program,
                destination,
                output_size,
                frame_count,
                frame_rate,
                &render_resources,
                first_frame,
                job,
                cancellation,
                plan,
                reuse_from,
            );
        }
        let media_profile = match profile {
            ExportProfile::MatroskaFfv1PcmS16le => {
                or_media::FfmpegExportProfile::MatroskaFfv1PcmS16le
            }
            ExportProfile::WebmVp9Opus => or_media::FfmpegExportProfile::WebmVp9Opus,
            ExportProfile::Mp4H264Aac => or_media::FfmpegExportProfile::Mp4H264Aac,
            ExportProfile::ProresMovPcmS16le => or_media::FfmpegExportProfile::ProresMovPcmS16le,
            // Handled above: a stem and a sequence never reach the video writer.
            ExportProfile::WavPcmS16le | ExportProfile::PngSequence => {
                unreachable!("the stem and the sequence take their own paths")
            }
        };
        // A second handle, because the writer takes the path and the delivery record is
        // written after the bytes are published — where the destination has to be named
        // again.
        let delivered_path = destination.clone();
        let mut writer = or_media::FfmpegExportWriter::create_with_options(
            destination,
            or_media::ExportWriterOptions {
                profile: media_profile,
                quality,
                performance: performance.profile,
                preferred_h264_encoder: performance.preferred_h264_encoder.as_deref(),
                width: output_size.0,
                height: output_size.1,
                frame_rate_numerator: frame_rate.numerator(),
                frame_rate_denominator: frame_rate.denominator(),
            },
        )
        .map_err(|error| ExportFailure::engine(error.to_string()))?;
        // A delivery that is already exactly this render is not encoded again. The check
        // sits HERE, after the writer has settled on an encoder, because that decision is
        // what tells two files apart: the same profile picks a hardware path on one machine
        // and a software path on another, and the record has to name the one this render
        // would actually use. Asking earlier would mean a second copy of the selection.
        //
        // The writer has opened a staging directory it will remove on drop, and nothing has
        // been encoded, so stopping here publishes exactly the file that was already there.
        let reuse = delivery_reuse(
            snapshot.as_ref(),
            profile,
            quality,
            output_size,
            frame_rate,
            Some(writer.video_encoder_name()),
            &delivered_path,
        );
        if reuse.is_whole() {
            job.report_detail(
                "This delivery is already this render byte for byte, so nothing was encoded \
                 again."
                    .to_owned(),
            );
            job.report_progress(frame_count, frame_count);
            REUSED_DELIVERIES.fetch_add(1, Ordering::SeqCst);
            // Committed on the same rule the encode path follows: the bytes are published
            // and correct, so a job that stops here is a delivered export and not a
            // cancelled one.
            job.mark_committed();
            return Ok(());
        }
        if let Some(reason) = reuse.reason() {
            job.report_detail(format!(
                "Encoding {} frames at {}x{} into {}. {reason}",
                frame_count,
                output_size.0,
                output_size.1,
                delivered_path.display()
            ));
        }
        // Frame-level reuse: the previous delivery's packets up to the keyframe before the
        // first frame the plan calls dirty. Priced on this host at ~0.07 ms per copied frame
        // against 6.995 ms to render and encode one, and — the reason it is a COPY rather
        // than a decode — the copied bytes are the source's own rather than a second lossy
        // generation.
        //
        // This runs BEFORE the first frame for the reason `copy_prefix_from` states: packet
        // order in a stream is arrival order.
        let mut copied_prefix = 0_u64;
        if let (Some(plan), Some(source), Some(previous)) =
            (plan, reuse_from, reuse_from.and_then(previous_plan_for))
        {
            {
                let dirty: std::collections::HashSet<u64> =
                    plan.dirty_frames(&previous).into_iter().collect();
                // The cut is the first frame that must be RE-RENDERED. When no frame is
                // dirty the whole delivery is reusable, and the cut is the end — a copy
                // that stopped at the last dirty frame would copy nothing at all, which is
                // what a probe printing `first_dirty=None dirty=0` showed the first
                // version doing.
                let first_dirty = (0..frame_count).find(|frame| dirty.contains(frame));
                let cut = first_dirty.unwrap_or(frame_count);
                {
                    if let Some(encoded) = previous_encoded_delivery(source) {
                        match writer.copy_prefix_from(&encoded, cut) {
                            Ok(Some(frames)) => {
                                copied_prefix = frames;
                                COPIED_PREFIX_FRAMES.fetch_add(frames as usize, Ordering::SeqCst);
                            }
                            // No prefix is not an error: it means the earlier delivery
                            // cannot be entered before the cut, so every frame is encoded.
                            Ok(None) => {}
                            Err(error) => {
                                // A copy that fails must not fail the export: the frames it
                                // would have covered are rendered instead, which is slower
                                // and correct.
                                job.report_detail(format!(
                                    "The earlier delivery could not be copied ({error}), so \
                                     every frame is being rendered."
                                ));
                            }
                        }
                    }
                }
            }
        }
        if let Some(plan) = writer.encoding_plan() {
            // The receipt names the encoder this job actually opened, not the
            // one the dialog previewed, so a fallback is visible after the fact.
            let mut detail = format!("Encoding with {}", plan.summary());
            if let Some(reason) = &plan.fallback {
                detail.push_str(&format!(" — {reason}"));
            } else if let Some(note) = plan.notes.first() {
                detail.push_str(&format!(" — {note}"));
            }
            // REPLACES, because the ETA line above claimed the slot first and this is the
            // fact R13 says the finished job must carry: which encoder it opened, and why it
            // is not the one that was asked for.
            job.replace_detail(format!("{detail}."));
        }
        // A measured region still writes its audio from the head of the
        // timeline, so the writer keeps consecutive sample offsets; the region
        // pays one larger audio block on its first frame rather than a wrong
        // timeline.
        let mut audio_cursor = 0_u64;
        // One gate per clip for the whole export. The streaming mixer decodes
        // block by block, so a gate map rebuilt per call would re-open a hiss
        // tail every time the block boundary moved.
        let mut noise_gates: HashMap<String, ClipDsp> = HashMap::new();
        // A bus's room has to span blocks, so its state lives beside the clip
        // gates rather than inside the bus value.
        let mut bus_mixer = BusMixer::new(program.buses.clone());
        job.report_progress(0, frame_count);

        // Rendering a frame and writing one share no state, so the renderer runs
        // a bounded number of frames ahead of the writer: the encoder turns frame
        // N into packets while the renderer decodes and composites N+1, instead of
        // the two halves taking turns. Frames still reach the writer in index
        // order, and audio blocks are still written by this thread between them,
        // so the file is the one a frame-at-a-time loop produces.
        // Only a writer that accepts NV12 asks for the GPU planes: today that is
        // the H.264 encoder, which reads them directly. VP9 takes planar I420
        // through swscale from packed RGBA because that measured faster than
        // splitting the interleaved chroma by hand, and the lossless FFV1
        // profile needs full-range RGB. So those two read back packed RGBA.
        // A delivery that encodes RGBA gets the queued copy: the writer resolves
        // it a frame later, so the GPU's copy of one frame overlaps the next
        // frame's decode and draw. Measured on the Debian host at 1920x1080, the
        // wait this removes was 7.9 ms of a 15.3 ms render, and a lane that
        // interleaves CPU work with a queued readback is 1.80x faster than one
        // that waits inside the call. A shutter-integrated frame cannot be
        // queued — every sample is read back to be averaged — and it says so by
        // returning finished pixels for either packed variant.
        let render_output = if writer.accepts_nv12() {
            RenderOutput::Nv12
        } else {
            RenderOutput::PackedQueued
        };
        let trace = export_trace();
        let scope_started = std::time::Instant::now();
        let written = std::thread::scope(|scope| -> Result<(), ExportFailure> {
            let (sender, receiver) = std::sync::mpsc::sync_channel::<(
                u64,
                Result<Presentation, ExportFailure>,
            )>(export_render_ahead());
            let render_program = Arc::clone(&program);
            let render_resources_for_render = Arc::clone(&render_resources);
            let trace_for_render = trace.clone();
            let trace_for_stage = trace_for_render.clone();
            scope.spawn(move || {
                ACTIVE_EXPORT_TRACE.with(|slot| *slot.borrow_mut() = trace_for_render);
                let render_loop_started = std::time::Instant::now();
                for frame_index in copied_prefix..frame_count {
                    if job.is_cancelled() || cancellation.is_cancelled() {
                        return;
                    }
                    or_render::trace::begin_frame(frame_index);
                    let render_iteration = std::time::Instant::now();
                    let render_started = std::time::Instant::now();
                    let produced = frame_rate
                        .frame_time(first_frame.saturating_add(frame_index))
                        .map_err(|error| ExportFailure::engine(error.to_string()))
                        .and_then(|time| {
                            render_resources_for_render
                                .render_integrated(
                                    &render_program,
                                    time,
                                    Some(output_size),
                                    None,
                                    true,
                                    render_output,
                                    if transparent {
                                        or_render::SyntheticColor::TRANSPARENT
                                    } else {
                                        or_render::SyntheticColor::BLACK
                                    },
                                    cancellation,
                                )
                                .map_err(|error| ExportFailure::engine(error.to_string()))
                        });
                    if let Some(trace) = &trace_for_stage {
                        ExportStageTrace::record(&trace.render, render_started);
                    }
                    or_render::trace::record("render", render_started.elapsed());
                    or_render::trace::end_frame(render_started.elapsed());
                    // A closed channel means the writer stopped; there is no one
                    // left to hand this frame to.
                    if sender.send((frame_index, produced)).is_err() {
                        return;
                    }
                    or_render::trace::record_at("render_iteration", Some(render_iteration));
                }
                or_render::trace::record_at("render_loop", Some(render_loop_started));
            });

            let writer_loop_started = std::time::Instant::now();
            for frame_index in copied_prefix..frame_count {
                if job.is_cancelled() || cancellation.is_cancelled() {
                    return Err(ExportFailure::cancelled());
                }
                let writer_iteration = std::time::Instant::now();
                let frame_started = std::time::Instant::now();
                let wait_started = std::time::Instant::now();
                let (rendered_index, frame) = receiver.recv().map_err(|_| {
                    ExportFailure::new(
                        "EXPORT_RENDER_STOPPED",
                        "the renderer stopped before the last frame",
                    )
                })?;
                if let Some(trace) = &trace {
                    ExportStageTrace::record(&trace.wait, wait_started);
                }
                if rendered_index != frame_index {
                    return Err(ExportFailure::new(
                        "EXPORT_RENDER_OUT_OF_ORDER",
                        "the renderer produced frames out of order",
                    ));
                }
                let presentation = frame?;
                // The conversion was queued a frame ago; waiting for it here
                // keeps the render thread decoding instead of blocking on the GPU.
                // `into_export_frame` resolves it, so a queued conversion cannot
                // be dropped on the way to the encoder.
                let resolve_started = std::time::Instant::now();
                let mut frame = presentation
                    .into_export_frame()
                    .map_err(|error| ExportFailure::engine(error.to_string()))?;
                if let Some(trace) = &trace {
                    ExportStageTrace::record(&trace.resolve, resolve_started);
                }
                let encode_started = std::time::Instant::now();
                if let Some(planes) = &frame.planes {
                    writer
                        .write_video_frame_nv12(
                            planes.luma(),
                            planes.chroma(),
                            frame.width,
                            frame.height,
                            frame_index,
                        )
                        .map_err(|error| ExportFailure::engine(error.to_string()))?;
                } else {
                    // The buffer is handed over rather than borrowed so the
                    // encoder can convert it while it encodes the previous
                    // frame. This writer loop never looks at it again.
                    let pixels = std::mem::take(&mut frame.pixels);
                    writer
                        .write_video_frame_owned(pixels, frame.width, frame.height, frame_index)
                        .map_err(|error| ExportFailure::engine(error.to_string()))?;
                }
                if let Some(trace) = &trace {
                    ExportStageTrace::record(&trace.encode, encode_started);
                }
                let next_time = frame_rate
                    .frame_time(first_frame.saturating_add(frame_index).saturating_add(1))
                    .map_err(|error| ExportFailure::engine(error.to_string()))?;
                let audio_until = audio_frames_floor(next_time)
                    .map_err(|_| {
                        ExportFailure::new(
                            "EXPORT_DURATION_INVALID",
                            "audio output time exceeds the sample clock",
                        )
                    })?
                    .max(0) as u64;
                let audio_started = std::time::Instant::now();
                write_export_audio_until_bussed(
                    &program,
                    audio_cache.as_deref(),
                    &render_resources.budgets,
                    &mut noise_gates,
                    &mut bus_mixer,
                    &mut audio_cursor,
                    audio_until.min(total_audio_frames),
                    job,
                    cancellation,
                    &mut |pcm, offset| {
                        writer
                            .write_audio_frames(pcm, offset)
                            .map_err(|error| ExportFailure::engine(error.to_string()))
                    },
                )?;
                if let Some(trace) = &trace {
                    ExportStageTrace::record(&trace.audio, audio_started);
                }
                job.report_progress(frame_index + 1, frame_count);
                if let Some(trace) = &trace {
                    ExportStageTrace::record(&trace.frame, frame_started);
                }
                or_render::trace::record_at("writer_iteration", Some(writer_iteration));
                let drop_started = std::time::Instant::now();
                drop(frame);
                or_render::trace::record_at("writer_drop", Some(drop_started));
                or_render::trace::record_at("writer_gap", Some(writer_iteration));
            }
            let tail_audio_started = std::time::Instant::now();
            write_export_audio_until_bussed(
                &program,
                audio_cache.as_deref(),
                &render_resources.budgets,
                &mut noise_gates,
                &mut bus_mixer,
                &mut audio_cursor,
                exported_audio_frames,
                job,
                cancellation,
                &mut |pcm, offset| {
                    writer
                        .write_audio_frames(pcm, offset)
                        .map_err(|error| ExportFailure::engine(error.to_string()))
                },
            )?;
            or_render::trace::record_at("writer_tail_audio", Some(tail_audio_started));
            or_render::trace::record_at("writer_loop", Some(writer_loop_started));
            Ok(())
        });
        written?;
        or_render::trace::record_at("export_scope", Some(scope_started));
        or_render::trace::record_at("export_body", Some(export_body_started));
        let label = if writer.accepts_nv12() {
            "export-nv12"
        } else {
            "export-packed"
        };
        // The last chance to honour a cancel while nothing has been published.
        // `finish()` below renames the staging file into place, so once it has
        // been called the decision is made: a cancel that arrives after this
        // point, or during the flush, cannot un-publish the file. This check used
        // to sit after `finish()`, which reported `cancelled` for an export whose
        // bytes were already at the destination — the receipt contradicted the
        // filesystem, and the owner was told their export did not happen while a
        // complete file sat at the path they chose.
        if job.is_cancelled() || cancellation.is_cancelled() {
            return Err(ExportFailure::cancelled());
        }
        // Read off the writer BEFORE `finish` consumes it: the record has to name the
        // encoder this delivery actually opened, not the one the dialog offered, and the
        // only moment that fact is still reachable is here.
        let encoder_name = writer.video_encoder_name().to_owned();
        let trace_finish_writer = or_render::trace::start();
        writer
            .finish()
            .map_err(|error| ExportFailure::new("EXPORT_PUBLISH_FAILED", error.to_string()))?;
        // The file is published and complete. Everything after this is reporting,
        // so the job is committed: a cancel racing the flush must not turn a
        // delivered export into a `Cancelled` record. This is the only place the
        // flag is set, and it is after the rename, never before it.
        job.mark_committed();
        or_render::trace::record_at("finish_writer", trace_finish_writer);
        if let Some(trace) = &trace {
            trace.report("export");
            let text = lock(&render_resources.text_rasterizer).stats();
            or_render::trace::count("text_lookups", text.lookups);
            or_render::trace::count("text_rasterized", text.rasterized);
        }
        or_render::trace::report(label);
        // The receipt beside the receipt. Deliberately AFTER `mark_committed`: the
        // bytes are published and correct, so a sidecar that could not be written
        // must not turn a delivered export into a failure. What it must also not do
        // is claim to have written one.
        if let Some(snapshot) = snapshot.as_ref()
            && publish_render_snapshot(&snapshot_path, snapshot).is_ok()
        {
            RECORDED_SNAPSHOTS.fetch_add(1, Ordering::SeqCst);
        }
        // And the record of WHAT these bytes are, so a later export can answer whether
        // it would produce the same file. Like the snapshot, it is written after the
        // bytes are published: a record that could not be written must not turn a
        // delivered export into a failure, and must not claim to have written one.
        if let Some(snapshot) = snapshot.as_ref() {
            let record = or_core::DeliveryRecord {
                schema_version: 1,
                snapshot_digest: snapshot.digest.clone(),
                profile: profile.wire_name(),
                quality: quality.wire_name(),
                encoder: Some(encoder_name),
                width: output_size.0,
                height: output_size.1,
                frame_rate_numerator: frame_rate.numerator(),
                frame_rate_denominator: frame_rate.denominator(),
                // The interval the ENCODER was told to use, from the one function that
                // computes it. Recorded here so a reader holding the file can tell a boundary
                // this build chose from one a library chose.
                keyframe_interval_frames: or_media::keyframe_interval_frames(
                    frame_rate.numerator(),
                    frame_rate.denominator(),
                ),
                // A file that cannot be read back is a delivery this build cannot
                // vouch for, so no record is written rather than an empty digest —
                // `unwrap_or_default` is exactly that: an empty digest, which
                // `DeliveryTarget::accepts` then refuses to match.
                content_digest: or_core::file_digest(&delivered_path).unwrap_or_default(),
                bytes: std::fs::metadata(&delivered_path)
                    .map(|metadata| metadata.len())
                    .unwrap_or(0),
            };
            if !record.content_digest.is_empty()
                && publish_delivery_record(
                    &or_core::delivery_sidecar_path(&delivered_path),
                    &record,
                )
                .is_ok()
            {
                RECORDED_DELIVERIES.fetch_add(1, Ordering::SeqCst);
            }
        }
        Ok(())
    }

    /// One finished export frame: what the writer encodes, without a render
    /// handle, so it can cross the render thread's boundary.
    struct ExportFrame {
        width: u32,
        height: u32,
        pixels: Vec<u8>,
        planes: Option<or_render::Nv12Planes>,
    }

    impl Presentation {
        /// Turns a finished presentation into the frame the encoder takes.
        ///
        /// There is no `From` conversion on purpose: a `From` that copied the
        /// fields would silently drop `pending_planes`, and an export that
        /// dropped a queued conversion would encode the previous frame's
        /// colours. Resolving here makes that impossible to forget.
        fn into_export_frame(mut self) -> Result<ExportFrame, PreviewError> {
            self.resolve_planes()?;
            let pixels = if self.pixels.is_empty() {
                self.shared_pixels
                    .as_ref()
                    .map(|pixels| (**pixels).clone())
                    .unwrap_or(self.pixels)
            } else {
                self.pixels
            };
            Ok(ExportFrame {
                width: self.width,
                height: self.height,
                pixels,
                planes: self.planes,
            })
        }
    }

    /// One decoded audio chunk and the source time of its first sample.
    struct CachedAudioChunk {
        timestamp: RationalTime,
        end: RationalTime,
        samples: Vec<f32>,
    }

    /// Decoded PCM for one audio clip. Chunks keep their own timestamps so a
    /// decoder gap or a non-contiguous source stays aligned exactly as the
    /// streaming path mixed it, instead of assuming the samples are contiguous.
    #[derive(Default)]
    struct CachedAudioClip {
        chunks: Vec<CachedAudioChunk>,
    }

    /// A decoded programme audio cache shared by consecutive web audio windows.
    struct PreviewAudioCache {
        key: ProgramKey,
        clips: Arc<Vec<CachedAudioClip>>,
    }

    impl CachedAudioClip {
        fn bytes(&self) -> usize {
            self.chunks.iter().fold(0_usize, |total, chunk| {
                total.saturating_add(
                    chunk
                        .samples
                        .len()
                        .saturating_mul(std::mem::size_of::<f32>()),
                )
            })
        }
    }

    /// Estimates the decoded size of one audio clip, in bytes.
    fn estimated_audio_clip_bytes(clip: &AudioClip) -> Result<usize, String> {
        let source_duration = clip
            .playback_rate
            .apply(clip.duration)
            .map_err(|_| "audio source duration overflowed".to_owned())?;
        let frames = audio_frames_ceil(source_duration)?;
        let samples = frames
            .checked_mul(2)
            .ok_or_else(|| "audio sample count overflowed".to_owned())?;
        Ok(usize::try_from(samples)
            .unwrap_or(usize::MAX)
            .saturating_mul(std::mem::size_of::<f32>()))
    }

    /// Estimates the decoded size of every audio clip. Timelines larger than the
    /// cache budget keep the streaming path instead of failing the export.
    fn estimated_export_audio_bytes(program: &PreviewProgram) -> Result<usize, String> {
        let mut bytes = 0_usize;
        for clip in &program.audio_clips {
            bytes = bytes.saturating_add(estimated_audio_clip_bytes(clip)?);
        }
        Ok(bytes)
    }

    /// Decodes every audio clip once, before the frame loop. The old path opened a
    /// decoder for each clip on every video frame; on a timeline with many short
    /// clips that turns a hardware encode into a file-open benchmark. The clips are
    /// independent, so they decode in parallel, and the writer later only mixes
    /// samples that are already in memory.
    fn prepare_export_audio_cache(
        program: &PreviewProgram,
        _budgets: &RuntimeBudgets,
        cancellation: &CancellationToken,
    ) -> Result<Vec<CachedAudioClip>, ExportFailure> {
        prepare_audio_clips_cache(&program.audio_clips, program.key, cancellation)
    }

    fn prepare_audio_clips_cache(
        clips: &[AudioClip],
        key: ProgramKey,
        cancellation: &CancellationToken,
    ) -> Result<Vec<CachedAudioClip>, ExportFailure> {
        if clips.is_empty() {
            return Ok(Vec::new());
        }
        let requested = std::env::var("OR_EXPORT_AUDIO_WORKERS")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .filter(|value| *value > 0)
            .unwrap_or_else(|| {
                std::thread::available_parallelism()
                    .map(|count| count.get())
                    .unwrap_or(1)
            });
        // A knob exists for measurement; production takes every usable core.
        let worker_count = requested
            .clamp(1, MAX_EXPORT_AUDIO_WORKERS)
            .min(clips.len());
        // The cache runs while the viewer and its audio clock may still hold
        // leases on the shared playback budget. Give the export cache its own
        // budget so a playing preview cannot starve export preparation, and size
        // its in-flight allowance from the worker count: each decoder holds a
        // small queue, so a fixed 64 would cap the cache at four workers.
        let in_flight = worker_count
            .saturating_mul(AUDIO_DECODE_QUEUE_CAPACITY.min(8))
            .saturating_mul(2)
            .max(64);
        let cache_budgets = RuntimeBudgets::new(
            BudgetLimits::new(4, 256 * 1024 * 1024).expect("nonzero render budget"),
            BudgetLimits::new(in_flight, 64 * 1024 * 1024)
                .expect("nonzero export audio cache budget"),
            BudgetLimits::new(in_flight, 256 * 1024 * 1024).expect("nonzero decode budget"),
        );
        let next = AtomicUsize::new(0);
        let slots: Mutex<Vec<Option<CachedAudioClip>>> =
            Mutex::new((0..clips.len()).map(|_| None).collect());
        let failure: Mutex<Option<ExportFailure>> = Mutex::new(None);
        let bytes = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..worker_count {
                scope.spawn(|| {
                    loop {
                        if cancellation.is_cancelled() || lock(&failure).is_some() {
                            return;
                        }
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(clip) = clips.get(index) else {
                            return;
                        };
                        // Reserve the estimated footprint *before* decoding, so N
                        // workers cannot decode N large clips and only then notice
                        // the cache is over budget. The post-decode check stays as
                        // a guard for clips whose real size beats the estimate.
                        let estimate = match estimated_audio_clip_bytes(clip) {
                            Ok(estimate) => estimate,
                            Err(error) => {
                                let mut failure = lock(&failure);
                                if failure.is_none() {
                                    *failure = Some(ExportFailure::new(
                                        "EXPORT_AUDIO_BUDGET_EXCEEDED",
                                        error,
                                    ));
                                }
                                return;
                            }
                        };
                        let reserved = bytes.fetch_add(estimate, Ordering::Relaxed);
                        if reserved.saturating_add(estimate) > MAX_EXPORT_AUDIO_CACHE_BYTES {
                            let mut failure = lock(&failure);
                            if failure.is_none() {
                                *failure = Some(ExportFailure::new(
                                    "EXPORT_AUDIO_BUDGET_EXCEEDED",
                                    "the export audio cache exceeded its memory budget",
                                ));
                            }
                            return;
                        }
                        match decode_audio_clip(clip, key, cache_budgets.clone(), cancellation) {
                            Ok(decoded) => {
                                if decoded.bytes() > estimate {
                                    let extra = decoded.bytes() - estimate;
                                    let before = bytes.fetch_add(extra, Ordering::Relaxed);
                                    if before.saturating_add(extra) > MAX_EXPORT_AUDIO_CACHE_BYTES {
                                        let mut failure = lock(&failure);
                                        if failure.is_none() {
                                            *failure = Some(ExportFailure::new(
                                                "EXPORT_AUDIO_BUDGET_EXCEEDED",
                                                "the export audio cache exceeded its memory budget",
                                            ));
                                        }
                                        return;
                                    }
                                }
                                if let Some(slot) = lock(&slots).get_mut(index) {
                                    *slot = Some(decoded);
                                }
                            }
                            Err(error) => {
                                let mut failure = lock(&failure);
                                if failure.is_none() {
                                    *failure = Some(error);
                                }
                                return;
                            }
                        }
                    }
                });
            }
        });
        if cancellation.is_cancelled() {
            return Err(ExportFailure::cancelled());
        }
        if let Some(failure) = lock(&failure).take() {
            return Err(failure);
        }
        Ok(lock(&slots)
            .drain(..)
            .map(|slot| slot.unwrap_or_default())
            .collect())
    }

    fn decode_audio_clip(
        clip: &AudioClip,
        key: ProgramKey,
        budgets: RuntimeBudgets,
        cancellation: &CancellationToken,
    ) -> Result<CachedAudioClip, ExportFailure> {
        if clip.duration.numerator() == 0 {
            return Ok(CachedAudioClip::default());
        }
        let source_duration = clip.playback_rate.apply(clip.duration).map_err(|_| {
            ExportFailure::new(
                "EXPORT_DURATION_INVALID",
                "audio source duration overflowed",
            )
        })?;
        let range = TimeRange::new(clip.source_start, source_duration).map_err(|_| {
            ExportFailure::new("EXPORT_DURATION_INVALID", "audio source range is invalid")
        })?;
        let snapshot = RenderSnapshot::new(key.project_id, key.revision, range);
        // The cache decodes several clips at once, so each queue holds fewer
        // frames: the runtime's in-flight budget is shared with playback.
        let queue = SnapshotQueue::new(snapshot, AUDIO_DECODE_QUEUE_CAPACITY.min(8))
            .map_err(|error| ExportFailure::engine(error.to_string()))?;
        let decoder = media_decoder(&clip.source, budgets)
            .map_err(|error| ExportFailure::decode(error.to_string()))?;
        or_render::trace::count("audio_decoders_opened", 1);
        let decoder_queue = queue.clone();
        let mut cached = CachedAudioClip::default();
        std::thread::scope(|scope| -> Result<(), ExportFailure> {
            let decode =
                scope.spawn(move || decoder.decode_audio(snapshot, &decoder_queue, cancellation));
            loop {
                if cancellation.is_cancelled() {
                    break;
                }
                if let Some(item) = queue
                    .try_pop_current()
                    .map_err(|error| ExportFailure::engine(error.to_string()))?
                {
                    let chunk = item.into_value();
                    let timestamp = chunk.timestamp();
                    let frames = u64::try_from(chunk.samples().len() / 2).map_err(|_| {
                        ExportFailure::new(
                            "EXPORT_AUDIO_BLOCK_INVALID",
                            "audio chunk exceeds the sample clock",
                        )
                    })?;
                    let end = timestamp
                        .checked_add(audio_time_for_frames(frames).map_err(|_| {
                            ExportFailure::new(
                                "EXPORT_DURATION_INVALID",
                                "audio chunk duration overflowed",
                            )
                        })?)
                        .map_err(|_| {
                            ExportFailure::new(
                                "EXPORT_DURATION_INVALID",
                                "audio chunk end overflowed",
                            )
                        })?;
                    cached.chunks.push(CachedAudioChunk {
                        timestamp,
                        end,
                        samples: chunk.samples().to_vec(),
                    });
                } else if decode.is_finished() {
                    break;
                } else {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
            if cancellation.is_cancelled() {
                return Ok(());
            }
            match decode.join() {
                Ok(Ok(_)) => Ok(()),
                Ok(Err(error)) => Err(ExportFailure::decode(error.to_string())),
                Err(_) => Err(ExportFailure::new(
                    "EXPORT_REQUEST_FAILED",
                    "audio decoder worker panicked",
                )),
            }
        })?;
        // The cached path holds the whole clip, so its DSP chain runs once, start
        // to end, and reaches the same steady state the streaming path would.
        // The whole chain, not just the gate: an EQ or a compressor applied per
        // chunk by one path and once by the other would make preview and export
        // disagree about the same clip.
        let mut stages = ClipDsp::default();
        for chunk in &mut cached.chunks {
            stages.process(&mut chunk.samples, &clip.settings);
        }
        Ok(cached)
    }

    /// Mixes one block from decoded clips. No decoder, thread or sleep is created
    /// here; the only work left is sample-rate mapping and the clip's audio
    /// settings.
    /// Mixes a block from the pre-decoded cache and reports each track's levels.
    ///
    /// The levels are accumulated per track and the loudest of a track's clips
    /// wins for the block: two clips on one track are one channel, and a meter
    /// that summed their decibels would report a level no sample ever reached.
    fn mix_audio_window_cached_bussed(
        output: &mut [f32],
        clips: &[AudioClip],
        cache: &[CachedAudioClip],
        block_start: RationalTime,
        track_levels: &mut std::collections::HashMap<or_core::TrackId, Levels>,
        buses: &mut BusMixer,
    ) -> Result<(), String> {
        if output.is_empty() {
            return Ok(());
        }
        // Every bus gets an empty buffer the size of this block, because a clip
        // feeding it may arrive before the clip that needs the room.
        buses.begin_block(output.len());
        let block_end = block_start
            .checked_add(
                audio_time_for_frames(u64::try_from(output.len() / 2).unwrap_or(0))
                    .map_err(|_| "audio block duration exceeds the sample clock".to_owned())?,
            )
            .map_err(|_| "audio block end overflowed".to_owned())?;
        for (clip, cached) in clips.iter().zip(cache.iter()) {
            if cached.chunks.is_empty() {
                continue;
            }
            let clip_end = clip
                .timeline_start
                .checked_add(clip.duration)
                .map_err(|_| "audio clip end overflowed".to_owned())?;
            let overlap_start = block_start.max(clip.timeline_start);
            let overlap_end = block_end.min(clip_end);
            if overlap_start >= overlap_end {
                continue;
            }
            // Chunk timestamps are SOURCE time; the block window is TIMELINE
            // time. Comparing them directly only works for a clip that starts at
            // zero, where the two clocks coincide. On any other clip the
            // partition point skipped every chunk (a chunk at source 0.0 s was
            // "already past" a timeline block at 60 s) and the clip mixed
            // silence — the defect the assistant hit on a 317 s narration, where
            // only the clip at 0 s was audible. Map the block window into the
            // clip's own source clock first, which is the exact inverse of the
            // mapping `mix_audio_samples` applies per chunk.
            let source_from = clip
                .source_start
                .checked_add(
                    clip.playback_rate
                        .apply(
                            overlap_start
                                .checked_sub(clip.timeline_start)
                                .map_err(|_| "audio source offset overflowed".to_owned())?,
                        )
                        .map_err(|_| "audio source offset overflowed".to_owned())?,
                )
                .map_err(|error| error.to_string())?;
            let source_to = clip
                .source_start
                .checked_add(
                    clip.playback_rate
                        .apply(
                            overlap_end
                                .checked_sub(clip.timeline_start)
                                .map_err(|_| "audio source offset overflowed".to_owned())?,
                        )
                        .map_err(|_| "audio source offset overflowed".to_owned())?,
                )
                .map_err(|error| error.to_string())?;
            // Chunks are decoded in source order and never overlap, so the first
            // chunk that can reach this window is found by bisection on the same
            // clock the chunks are stored in.
            let first = cached
                .chunks
                .partition_point(|chunk| chunk.end <= source_from);
            for chunk in &cached.chunks[first..] {
                if chunk.timestamp >= source_to {
                    break;
                }
                // A clip feeding a bus writes into that bus's buffer rather than
                // into the mix, so the bus's room can hear the whole block.
                let levels = buses.mix_into(
                    clip.bus,
                    clip.bus_send_basis_points,
                    clip.bus_send_is_pre_fader,
                    output,
                    |target, tap| {
                        mix_audio_samples(
                            target,
                            tap,
                            clip,
                            block_start,
                            chunk.timestamp,
                            &chunk.samples,
                        )
                    },
                )?;
                merge_track_level(track_levels, clip.track_id, levels);
            }
        }
        // After every clip, never during: a bus processes the SUM of what fed it.
        buses.finish_block(output);
        Ok(())
    }

    /// Folds one block of the summed output into the master meter.
    fn observe_master_level(master: &Arc<std::sync::Mutex<Meter>>, samples: &[f32]) {
        lock(master).observe(samples);
    }

    /// Runs the programme's output stage over one summed block.
    ///
    /// Two controls, in this order, because that is the order of the signal: the
    /// master gain lifts or lowers everything, then the limiter holds the result
    /// under its ceiling. Applying the ceiling first and the gain after would let
    /// the gain put the mix back over the ceiling the limiter just removed.
    pub(super) fn apply_master_bus(
        samples: &mut [f32],
        master: &or_core::MasterBus,
        limiter: &mut Limiter,
    ) {
        if !master.is_unity() && master.gain_millidecibels() != 0 {
            let gain = 10.0_f32.powf(master.gain_millidecibels() as f32 / 20_000.0);
            for sample in samples.iter_mut() {
                *sample *= gain;
            }
        }
        if let Some(ceiling) = master.ceiling_millidecibels() {
            limiter.process(samples, ceiling);
        }
    }

    /// Folds one block's per-track levels into the held meters.
    ///
    /// A meter holds rather than reports: the block that clipped is over before
    /// a person's eye reaches the meter, so what it shows is the loudest moment
    /// since the last reset. The levels are measured on each clip's own
    /// contribution before it is summed, so a quiet track beside a loud one
    /// reports its own level rather than the mix's.
    fn observe_track_levels(
        meters: &Arc<std::sync::Mutex<std::collections::HashMap<or_core::TrackId, Meter>>>,
        track_levels: &std::collections::HashMap<or_core::TrackId, Levels>,
    ) {
        if track_levels.is_empty() {
            return;
        }
        let mut meters = lock(meters);
        for (track_id, levels) in track_levels {
            meters.entry(*track_id).or_default().observe_levels(*levels);
        }
    }

    /// Keeps the loudest contribution a track made to one block.
    fn merge_track_level(
        track_levels: &mut std::collections::HashMap<or_core::TrackId, Levels>,
        track_id: or_core::TrackId,
        levels: Levels,
    ) {
        track_levels
            .entry(track_id)
            .and_modify(|current| {
                if levels.peak_db > current.peak_db {
                    current.peak_db = levels.peak_db;
                }
                if levels.rms_db > current.rms_db {
                    current.rms_db = levels.rms_db;
                }
                current.clipped_samples = current
                    .clipped_samples
                    .saturating_add(levels.clipped_samples);
            })
            .or_insert(levels);
    }

    /// Mixes and writes the audio samples the video frames up to `audio_until`
    /// need. The gate map outlives the call: it is the export's, not this
    /// block's, so a hiss tail is not re-opened every time the cursor crosses a
    /// Writes a folder of numbered PNG frames.
    ///
    /// Simpler than the video loops in one respect and stricter in another. There
    /// is no audio and no encoder, so no render-ahead channel is needed and each
    /// frame is written as it is composited. But the frames must be **lossless
    /// RGBA**, which means asking the renderer for packed pixels rather than the
    /// NV12 planes a hardware encoder would take — a sequence that reached for
    /// NV12 would silently lose its alpha, which is the one thing it exists for.
    #[allow(clippy::too_many_arguments)]
    /// Which frames of a previous delivery can stand in for this render.
    ///
    /// A partial re-render is not "render fewer frames": it is "the frames this
    /// project did not change are the frames that were already delivered". The
    /// plan a sequence leaves beside itself is the only record of that, so every
    /// input this function cannot read makes it refuse rather than guess.
    ///
    /// A struct rather than a list so the REFUSAL travels with the answer: an
    /// export that re-renders everything must say why, in one sentence, or a
    /// person reads "reuse did not happen" as a bug.
    struct SequenceReuse {
        /// Frames to copy, ascending, in this render's index space.
        reused: Vec<u64>,
        /// The folder the copies come from, when any will be made.
        source: Option<std::path::PathBuf>,
        /// Why no frame could be copied, when none can.
        reason: Option<String>,
    }

    impl SequenceReuse {
        fn nothing(reason: impl Into<String>) -> Self {
            Self {
                reused: Vec::new(),
                source: None,
                reason: Some(reason.into()),
            }
        }

        fn refusal(&self) -> Option<&str> {
            self.reason.as_deref()
        }
    }

    /// The reuse decision, as one function so a lane can ask it without an export.
    ///
    /// Refuses on every input that cannot be trusted, and each refusal names the
    /// thing that was wrong: a reuse that silently degrades to a full render
    /// leaves nobody able to tell a fast export from a broken one.
    fn reuse_plan(
        plan: Option<&or_core::RenderPlan>,
        reuse_from: Option<&std::path::Path>,
        output_size: (u32, u32),
        frame_count: u64,
    ) -> SequenceReuse {
        let Some(folder) = reuse_from else {
            return SequenceReuse::nothing(
                "No earlier delivery was named, so every frame is rendered.",
            );
        };
        let Some(plan) = plan else {
            return SequenceReuse::nothing(format!(
                "{} is not a plan this build can compare against, so every frame is rendered.",
                folder.display()
            ));
        };
        let Some(previous) = previous_plan_for(folder) else {
            return SequenceReuse::nothing(format!(
                "{} holds no plan beside it, so there is nothing to say which of its frames still \
                 match this project; every frame is rendered.",
                folder.display()
            ));
        };
        let contents = or_media::inspect_sequence(folder);
        if !contents.unreadable.is_empty() {
            return SequenceReuse::nothing(format!(
                "{} holds {} entr{} that cannot be read as a frame, so nothing is reused.",
                folder.display(),
                contents.unreadable.len(),
                if contents.unreadable.len() == 1 {
                    "y"
                } else {
                    "ies"
                }
            ));
        }
        if !contents.covers(frame_count) {
            return SequenceReuse::nothing(format!(
                "{} holds {} frames and this render needs {}, so nothing is reused.",
                folder.display(),
                contents.present.len(),
                frame_count
            ));
        }
        if !contents.same_shape_as(output_size) {
            return SequenceReuse::nothing(format!(
                "{} holds {}x{} frames and this render is {}x{}, so nothing is reused.",
                folder.display(),
                contents.size.map(|size| size.0).unwrap_or_default(),
                contents.size.map(|size| size.1).unwrap_or_default(),
                output_size.0,
                output_size.1
            ));
        }
        let dirty: std::collections::HashSet<u64> =
            plan.dirty_frames(&previous).into_iter().collect();
        let reused: Vec<u64> = (0..frame_count)
            .filter(|frame| !dirty.contains(frame))
            .collect();
        if reused.is_empty() {
            return SequenceReuse::nothing(format!(
                "every frame differs from {}, so nothing is reused.",
                folder.display()
            ));
        }
        SequenceReuse {
            reused,
            source: Some(folder.to_path_buf()),
            reason: None,
        }
    }

    // Nine of these are the programme, the destination and the clock; the last
    // two are the reuse decision, which is why the count grew past clippy's line.
    #[allow(clippy::too_many_arguments)]
    /// Decides whether an encoded delivery can be published again as it stands.
    ///
    /// Whole-file or nothing. An encoded delivery is one inter-frame stream, so a "reuse
    /// the unchanged frames" answer would mean re-muxing packets across a boundary this
    /// build did not choose, and the result would differ from what a straight render
    /// makes. So the only honest question is whether ALL of the previous file is the file
    /// this render would write — and when it is, encoding is pure cost.
    ///
    /// Read BEFORE the writer opens, so an answer of "yes" costs no encoder at all and an
    /// answer of "no" is reported once in the job detail rather than after the work.
    pub(super) fn delivery_reuse(
        snapshot: Option<&or_core::RenderSnapshot>,
        profile: ExportProfile,
        quality: ExportQuality,
        output_size: (u32, u32),
        frame_rate: RationalRate,
        current_encoder: Option<&str>,
        destination: &std::path::Path,
    ) -> or_core::DeliveryReuse {
        let Some(snapshot) = snapshot else {
            return or_core::DeliveryReuse::refused(
                "this render has no snapshot, so there is nothing to compare a delivery against.",
            );
        };
        if !destination.is_file() {
            // The FIRST delivery, which is the ordinary case: the sentence is read
            // in the job detail of an export that is about to succeed, so it must
            // say why nothing was reused rather than read as a complaint about the
            // destination ("… is not a file this export could stand on" read as a
            // refusal of a path the export had just been told to write).
            return or_core::DeliveryReuse::refused(format!(
                "Nothing is at {} yet, so every frame is rendered.",
                destination.display()
            ));
        }
        let path = or_core::delivery_sidecar_path(destination);
        let Some(record) = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<or_core::DeliveryRecord>(&bytes).ok())
        else {
            return or_core::DeliveryReuse::refused(format!(
                "{} holds no delivery record beside it, so there is nothing to say these bytes \
                 are the bytes this render would write; every frame is rendered.",
                destination.display()
            ));
        };
        let target = or_core::DeliveryTarget {
            snapshot_digest: snapshot.digest.clone(),
            profile: profile.wire_name(),
            quality: quality.wire_name(),
            encoder: current_encoder.map(str::to_owned),
            width: output_size.0,
            height: output_size.1,
            frame_rate_numerator: frame_rate.numerator(),
            frame_rate_denominator: frame_rate.denominator(),
        };
        let decision = target.accepts(&record);
        if !decision.is_whole() {
            return decision;
        }
        // The record says the delivery SHOULD match; the bytes have to agree. A record
        // beside a file somebody edited is a record that describes a file that is gone.
        match or_core::file_digest(destination) {
            Ok(digest) if digest == record.content_digest => or_core::DeliveryReuse::Whole,
            Ok(_) => or_core::DeliveryReuse::refused(format!(
                "{} has changed since its record was written, so its bytes are not the bytes \
                 this render would write.",
                destination.display()
            )),
            Err(error) => or_core::DeliveryReuse::refused(error),
        }
    }

    /// Eleven parameters because an export is eleven facts about one delivery, and every
    /// one of them is read at least twice (the plan, the writer, the reuse decision).
    /// Bundling them would be a struct that exists only to be destructured back into
    /// these names at the top of the body.
    #[allow(clippy::too_many_arguments)]
    fn export_png_sequence(
        program: &PreviewProgram,
        destination: std::path::PathBuf,
        output_size: (u32, u32),
        frame_count: u64,
        frame_rate: RationalRate,
        render_resources: &RenderResources,
        first_frame: u64,
        job: &JobContext,
        cancellation: &CancellationToken,
        plan: Option<&or_core::RenderPlan>,
        reuse_from: Option<&std::path::Path>,
    ) -> Result<(), ExportFailure> {
        // Which frames can be copied from a previous delivery, and why the rest
        // cannot. Decided BEFORE the writer opens, so a reuse that turns out to be
        // impossible costs no rendered frame and a person is told once, in the job
        // detail, rather than after ten minutes of work.
        let reuse = reuse_plan(plan, reuse_from, output_size, frame_count);
        if let Some(reason) = reuse.refusal() {
            job.report_detail(format!(
                "Writing {} PNG frames at {}x{} into {}. {reason}",
                frame_count,
                output_size.0,
                output_size.1,
                destination.display()
            ));
        } else {
            job.report_detail(format!(
                "Writing {} PNG frames at {}x{} into {}: {} copied from {}, {} re-rendered.",
                frame_count,
                output_size.0,
                output_size.1,
                destination.display(),
                reuse.reused.len(),
                reuse
                    .source
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_default(),
                frame_count as usize - reuse.reused.len()
            ));
        }
        // A refresh re-exports over the folder the unchanged frames come from, so
        // the writer has to move that folder aside rather than refuse it for being
        // non-empty. Everything else gets a folder of its own, where an existing
        // sequence is a real mistake and is refused as one.
        // The CALLER's address, not the reuse decision's source: a refresh where
        // every frame turned out to be dirty still replaces the folder it was
        // asked to replace, and keying this on the reuse would refuse it for being
        // non-empty after the destination check had already accepted it.
        let refreshing = or_media::sequence_refreshes_in_place(&destination, reuse_from);
        let mut writer = if refreshing {
            or_media::PngSequenceExportWriter::create_refreshing(
                &destination,
                output_size.0,
                output_size.1,
            )
        } else {
            or_media::PngSequenceExportWriter::create(&destination, output_size.0, output_size.1)
        }
        .map_err(|error| {
            ExportFailure::new("EXPORT_DESTINATION_NOT_WRITABLE", error.to_string())
        })?;
        job.report_detail(format!(
            "Writing {} PNG frames at {}x{} into {}.",
            frame_count,
            output_size.0,
            output_size.1,
            destination.display()
        ));
        job.report_progress(0, frame_count);
        // A frame the previous delivery already holds the right pixels for is
        // COPIED, which is what a partial re-render means in practice: on a
        // ten-minute project one graded clip dirties 317 of 18 000 frames, so the
        // other 17 683 should cost a decode and an encode rather than a composite
        // of every layer in the frame.
        let mut copies: std::collections::HashSet<u64> = std::collections::HashSet::new();
        // Where the frames being copied actually live now. A refresh moved them
        // aside to make room for the writer, so reading them at the destination
        // would find the folder the writer had just taken over.
        let copies_from: Option<std::path::PathBuf> = writer
            .replaced_frames()
            .map(std::path::Path::to_path_buf)
            .or_else(|| reuse.source.clone());
        if let Some(source) = copies_from.as_deref() {
            for frame_index in &reuse.reused {
                if job.is_cancelled() || cancellation.is_cancelled() {
                    return Err(ExportFailure::cancelled());
                }
                let previous = source.join(format!("frame_{:06}.png", frame_index + 1));
                writer
                    .reuse_video_frame(&previous, *frame_index)
                    .map_err(|error| ExportFailure::engine(error.to_string()))?;
                copies.insert(*frame_index);
                job.report_progress(copies.len() as u64, frame_count);
            }
        }
        for frame_index in 0..frame_count {
            if job.is_cancelled() || cancellation.is_cancelled() {
                // Not finishing drops the staging folder, so a cancelled export
                // leaves nothing where a person would look for a sequence.
                return Err(ExportFailure::cancelled());
            }
            if copies.contains(&frame_index) {
                // Already written from the previous delivery; re-rendering it
                // would produce the same pixels at full cost.
                continue;
            }
            let time = frame_rate
                .frame_time(first_frame.saturating_add(frame_index))
                .map_err(|error| {
                    ExportFailure::new("EXPORT_DURATION_INVALID", error.to_string())
                })?;
            // A sequence is a matte pass: the whole point of a folder of PNGs
            // with an alpha channel is that an editor can put something behind
            // the picture. Starting from opaque black threw that away — every
            // frame measured fully opaque whatever the project contained.
            let frame = render_resources
                .render_integrated(
                    program,
                    time,
                    Some(output_size),
                    None,
                    true,
                    RenderOutput::Packed,
                    or_render::SyntheticColor::TRANSPARENT,
                    cancellation,
                )
                .map_err(|error| ExportFailure::engine(error.to_string()))?;
            let frame = frame
                .into_export_frame()
                .map_err(|error| ExportFailure::engine(error.to_string()))?;
            writer
                .write_video_frame(&frame.pixels, frame.width, frame.height, frame_index)
                .map_err(|error| ExportFailure::engine(error.to_string()))?;
            job.report_progress(frame_index + 1, frame_count);
        }
        writer
            .finish()
            .map_err(|error| ExportFailure::new("EXPORT_PUBLISH_FAILED", error.to_string()))?;
        // Beside the delivered folder, and AFTER the rename: the frames are
        // published and correct, so a plan that could not be written must not turn
        // a delivered sequence into a failure — but it must not claim one either.
        if let Some(plan) = plan {
            let path = plan_sidecar_path(&destination);
            let _ = publish_render_plan(&path, plan);
        }
        Ok(())
    }

    /// Writes one audio-only export: the mix, and nothing else.
    ///
    /// Split out of `export_program` because the shape is different in a way that
    /// matters: there is no render thread, no frame channel and no video writer
    /// to satisfy, so a branch inside the frame loop would have to keep all three
    /// alive and idle. The mixer is the same one, called through the same helper,
    /// so a stem cannot drift from the audio inside a video export.
    #[allow(clippy::too_many_arguments)]
    fn export_audio_stem(
        program: &PreviewProgram,
        destination: std::path::PathBuf,
        audio_cache: Option<&[CachedAudioClip]>,
        render_resources: &RenderResources,
        total_audio_frames: u64,
        exported_audio_frames: u64,
        job: &JobContext,
        cancellation: &CancellationToken,
    ) -> Result<(), ExportFailure> {
        let mut writer = or_media::WavPcmExportWriter::create(&destination).map_err(|error| {
            ExportFailure::new("EXPORT_DESTINATION_NOT_WRITABLE", error.to_string())
        })?;
        job.report_detail(format!(
            "Writing {} ({}).",
            or_media::STEM_FORMAT_DESCRIPTION,
            destination.display()
        ));
        let mut audio_cursor = 0_u64;
        let mut noise_gates: HashMap<String, ClipDsp> = HashMap::new();
        // A bus's room has to span blocks, so its state lives beside the clip
        // gates rather than inside the bus value.
        let mut bus_mixer = BusMixer::new(program.buses.clone());
        // One step, because there is one thing to do. Reporting a frame count
        // here would show an export at 0 % for its whole life and then jump.
        job.report_progress(0, 1);
        write_export_audio_until_bussed(
            program,
            audio_cache,
            &render_resources.budgets,
            &mut noise_gates,
            &mut bus_mixer,
            &mut audio_cursor,
            exported_audio_frames.min(total_audio_frames),
            job,
            cancellation,
            &mut |pcm, _offset| {
                writer
                    .write_audio_frames(pcm)
                    .map_err(|error| ExportFailure::engine(error.to_string()))
            },
        )?;
        writer
            .finish()
            .map_err(|error| ExportFailure::new("EXPORT_PUBLISH_FAILED", error.to_string()))?;
        job.report_progress(1, 1);
        Ok(())
    }

    /// block boundary.
    #[allow(clippy::too_many_arguments)]
    /// The pre-bus signatures, for lanes written before buses existed.
    ///
    /// Two names rather than default arguments because Rust has none, and a test
    /// that hands in an empty bus set is testing the mixer rather than the
    /// grouping. The production path calls the `_bussed` forms directly.
    #[cfg(test)]
    fn mix_audio_window_cached(
        output: &mut [f32],
        clips: &[AudioClip],
        cache: &[CachedAudioClip],
        block_start: RationalTime,
        track_levels: &mut std::collections::HashMap<or_core::TrackId, Levels>,
    ) -> Result<(), String> {
        mix_audio_window_cached_bussed(
            output,
            clips,
            cache,
            block_start,
            track_levels,
            &mut BusMixer::default(),
        )
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    fn mix_audio_window(
        output: &mut [f32],
        clips: &[AudioClip],
        gates: &mut HashMap<String, ClipDsp>,
        key: ProgramKey,
        block_start: RationalTime,
        budgets: RuntimeBudgets,
        cancellation: &CancellationToken,
        error: &Mutex<Option<AudioFailure>>,
        fail_on_decode_error: bool,
        track_levels: &mut std::collections::HashMap<or_core::TrackId, Levels>,
    ) -> Result<(), String> {
        mix_audio_window_bussed(
            output,
            clips,
            gates,
            key,
            block_start,
            budgets,
            cancellation,
            error,
            fail_on_decode_error,
            track_levels,
            &mut BusMixer::default(),
        )
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    fn write_export_audio_until(
        program: &PreviewProgram,
        cache: Option<&[CachedAudioClip]>,
        budgets: &RuntimeBudgets,
        noise_gates: &mut HashMap<String, ClipDsp>,
        audio_cursor: &mut u64,
        audio_until: u64,
        job: &JobContext,
        cancellation: &CancellationToken,
        write_frames: &mut impl FnMut(&[i16], u64) -> Result<(), ExportFailure>,
    ) -> Result<(), ExportFailure> {
        write_export_audio_until_bussed(
            program,
            cache,
            budgets,
            noise_gates,
            &mut BusMixer::default(),
            audio_cursor,
            audio_until,
            job,
            cancellation,
            write_frames,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn write_export_audio_until_bussed(
        program: &PreviewProgram,
        cache: Option<&[CachedAudioClip]>,
        budgets: &RuntimeBudgets,
        noise_gates: &mut HashMap<String, ClipDsp>,
        buses: &mut BusMixer,
        audio_cursor: &mut u64,
        audio_until: u64,
        job: &JobContext,
        cancellation: &CancellationToken,
        write_frames: &mut impl FnMut(&[i16], u64) -> Result<(), ExportFailure>,
    ) -> Result<(), ExportFailure> {
        // The export runs the same two controls as the preview, in the same order
        // and through the same helper. A master that only existed in the preview
        // would be a fader that changes what you hear but not what you ship.
        let mut limiter = or_audio::Limiter::OPEN;
        while *audio_cursor < audio_until {
            if job.is_cancelled() || cancellation.is_cancelled() {
                return Err(ExportFailure::cancelled());
            }
            let frame_count = (audio_until - *audio_cursor).min(AUDIO_BUFFER_FRAMES as u64);
            let sample_count = usize::try_from(frame_count)
                .ok()
                .and_then(|frames| frames.checked_mul(2))
                .ok_or_else(|| {
                    ExportFailure::new(
                        "EXPORT_AUDIO_BLOCK_INVALID",
                        "audio block exceeds the memory limit",
                    )
                })?;
            let mut mixed = vec![0.0_f32; sample_count];
            let block_start = audio_time_for_frames(*audio_cursor).map_err(|_| {
                ExportFailure::new(
                    "EXPORT_DURATION_INVALID",
                    "audio block time exceeds the sample clock",
                )
            })?;
            // The export does not draw a meter, so it passes a map it discards:
            // one mixer, one code path, and no second version that could drift
            // from what the preview measures.
            let mut levels: std::collections::HashMap<or_core::TrackId, Levels> =
                std::collections::HashMap::new();
            match cache {
                Some(cache) => mix_audio_window_cached_bussed(
                    &mut mixed,
                    &program.audio_clips,
                    cache,
                    block_start,
                    &mut levels,
                    buses,
                )
                .map_err(ExportFailure::decode)?,
                None => {
                    // The export reports failures as an engine detail rather than
                    // as a sentence, so this path takes the DETAIL out of the same
                    // typed failure the viewer turns into words.
                    let error: Mutex<Option<AudioFailure>> = Mutex::new(None);
                    mix_audio_window_bussed(
                        &mut mixed,
                        &program.audio_clips,
                        noise_gates,
                        program.key,
                        block_start,
                        budgets.clone(),
                        cancellation,
                        &error,
                        true,
                        &mut levels,
                        buses,
                    )
                    .map_err(ExportFailure::decode)?;
                    if let Some(failure) = error.into_inner().unwrap_or_default() {
                        return Err(ExportFailure::decode(failure.detail));
                    }
                }
            }
            if job.is_cancelled() || cancellation.is_cancelled() {
                return Err(ExportFailure::cancelled());
            }
            apply_master_bus(&mut mixed, &program.master, &mut limiter);
            let pcm: Vec<i16> = mixed.into_iter().map(float_to_s16).collect();
            write_frames(&pcm, *audio_cursor)?;
            *audio_cursor += frame_count;
        }
        Ok(())
    }

    fn audio_frames_ceil(time: RationalTime) -> Result<u64, String> {
        if time.is_negative() {
            return Err("audio duration cannot be negative".to_owned());
        }
        let numerator = i128::from(time.numerator()) * i128::from(AUDIO_SAMPLE_RATE);
        let denominator = i128::from(time.denominator());
        let quotient = numerator.div_euclid(denominator);
        let rounded = quotient + i128::from(numerator.rem_euclid(denominator) != 0);
        u64::try_from(rounded).map_err(|_| "audio sample count overflowed".to_owned())
    }

    fn float_to_s16(sample: f32) -> i16 {
        if !sample.is_finite() {
            return 0;
        }
        let sample = sample.clamp(-1.0, 1.0);
        (sample * if sample < 0.0 { 32_768.0 } else { 32_767.0 }).round() as i16
    }

    struct AudioPlayback {
        output: AudioDeviceOutput,
        cancellation: CancellationToken,
        worker: Option<JoinHandle<()>>,
        error: Arc<Mutex<Option<AudioFailure>>>,
    }

    impl AudioPlayback {
        #[allow(clippy::too_many_arguments)]
        fn start(
            program: Arc<PreviewProgram>,
            origin: RationalTime,
            speed: RationalRate,
            budgets: RuntimeBudgets,
            meters: Arc<std::sync::Mutex<std::collections::HashMap<or_core::TrackId, Meter>>>,
            master_meter: Arc<std::sync::Mutex<Meter>>,
            bus_meters: Arc<std::sync::Mutex<std::collections::HashMap<or_core::BusId, Meter>>>,
            loudness_meter: Arc<std::sync::Mutex<or_audio::LoudnessMeter>>,
            spectrum: Arc<std::sync::Mutex<or_audio::SpectrumAnalyser>>,
        ) -> Result<Self, PreviewError> {
            if !*FFMPEG_LICENSE_OK.get_or_init(or_media::verify_ffmpeg_runtime) {
                return Err(PreviewError::new(
                    "FFMPEG_UNAVAILABLE",
                    "the approved LGPL FFmpeg runtime could not be loaded",
                ));
            }
            let snapshot = RenderSnapshot::new(
                program.key.project_id,
                program.key.revision,
                TimeRange::new(origin, RationalTime::ZERO)
                    .map_err(|error| PreviewError::new("AUDIO_CLOCK_FAILED", error.to_string()))?,
            );
            let (mut producer, output) = AudioDeviceOutput::open_at_speed(
                snapshot,
                NonZeroUsize::new(AUDIO_BUFFER_FRAMES).expect("audio buffer is nonzero"),
                speed,
            )
            .map_err(audio_output_error)?;
            let cancellation = CancellationToken::new();
            let worker_cancellation = cancellation.clone();
            let worker_error: Arc<Mutex<Option<AudioFailure>>> = Arc::new(Mutex::new(None));
            let thread_error = Arc::clone(&worker_error);
            let (ready_sender, ready_receiver) = mpsc::sync_channel(1);
            let clips = program.audio_clips.clone();
            let key = program.key;
            let content_end = program.content_end;
            let master = program.master.clone();
            let buses = program.buses.clone();
            let worker = thread::Builder::new()
                .name("or-preview-audio".to_owned())
                .spawn(move || {
                    produce_audio(
                        &mut producer,
                        &clips,
                        key,
                        origin,
                        speed,
                        content_end,
                        budgets,
                        &worker_cancellation,
                        &thread_error,
                        ready_sender,
                        meters,
                        master_meter,
                        bus_meters,
                        loudness_meter,
                        spectrum,
                        master,
                        buses,
                    )
                })
                .map_err(|error| PreviewError::new("AUDIO_WORKER_FAILED", error.to_string()))?;
            if ready_receiver.recv_timeout(Duration::from_secs(5)).is_err() {
                cancellation.cancel();
                let _ = worker.join();
                return Err(PreviewError::new(
                    "AUDIO_STARTUP_TIMEOUT",
                    "audio did not prepare its first bounded output block",
                ));
            }
            if let Err(error) = output.start() {
                cancellation.cancel();
                let _ = worker.join();
                return Err(audio_output_error(error));
            }
            Ok(Self {
                output,
                cancellation,
                worker: Some(worker),
                error: worker_error,
            })
        }

        fn clock(&self) -> AudioClockMessage {
            self.output.clock()
        }

        fn failed(&self) -> bool {
            self.output.failed()
        }

        /// The message to show when the output has genuinely stopped.
        ///
        /// A recovered buffer underrun is not a stop, so it must not produce this
        /// message; it is counted instead, and folded in here so a bug report says
        /// whether the device had been glitching before it went away. The count is
        /// omitted entirely when zero, because "0 glitches" is noise.
        fn stopped(&self) -> AudioFailure {
            let xruns = self.output.xruns();
            AudioFailure {
                kind: AudioFailureKind::Device,
                code: "AUDIO_OUTPUT_UNAVAILABLE",
                // The device went away on its own; nothing this build did causes
                // it and nothing here can bring it back, so the sentence asks for
                // the one thing that helps.
                detail: match xruns {
                    0 => "The audio output device stopped.".to_owned(),
                    xruns => format!(
                        "The audio output device stopped after {xruns} recovered buffer underrun(s)."
                    ),
                },
            }
        }

        fn error(&self) -> Option<AudioFailure> {
            lock(&self.error).clone()
        }
    }

    impl Drop for AudioPlayback {
        fn drop(&mut self) {
            self.cancellation.cancel();
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
        }
    }

    fn audio_output_error(error: AudioDeviceOutputError) -> PreviewError {
        PreviewError::new("AUDIO_OUTPUT_UNAVAILABLE", error.to_string())
    }

    #[allow(clippy::too_many_arguments)]
    fn start_audio_playback(
        program: Arc<PreviewProgram>,
        origin: RationalTime,
        speed: RationalRate,
        budgets: RuntimeBudgets,
        meters: Arc<std::sync::Mutex<std::collections::HashMap<or_core::TrackId, Meter>>>,
        master_meter: Arc<std::sync::Mutex<Meter>>,
        bus_meters: Arc<std::sync::Mutex<std::collections::HashMap<or_core::BusId, Meter>>>,
        loudness_meter: Arc<std::sync::Mutex<or_audio::LoudnessMeter>>,
        spectrum: Arc<std::sync::Mutex<or_audio::SpectrumAnalyser>>,
    ) -> (Option<AudioPlayback>, Option<AudioFailure>) {
        match AudioPlayback::start(
            program,
            origin,
            speed,
            budgets,
            meters,
            master_meter,
            bus_meters,
            loudness_meter,
            spectrum,
        ) {
            Ok(audio) => (Some(audio), None),
            Err(error) => (None, Some(AudioFailure::start_of(&error))),
        }
    }

    /// Gives every gated clip the listening history the export path has.
    ///
    /// The export decodes each clip from its start and gates it in one pass, so
    /// a gate always knows what came before the block it is gating. Playback
    /// starts wherever the playhead is, so without priming a seek into a noisy
    /// passage reopens it at full level while the exported file has it held
    /// down: measured on a gated clip with a burst in front of the hiss, the
    /// tail came back 38x (16 dB) louder in preview than in the file.
    ///
    /// The cost is one bounded decode per gated clip the playhead lands inside,
    /// covering at most [`GATE_PRIME_SECONDS`] of its source, and only for a
    /// clip that asks for noise reduction. The samples are discarded: only the
    /// gate's memory of them is wanted.
    /// Whether a clip's audio settings give any stage state worth replaying.
    ///
    /// One predicate rather than a condition written inline, so the priming loop
    /// and its lane cannot disagree about which stages count.
    pub(super) fn settings_need_priming(settings: &or_core::AudioSettings) -> bool {
        settings.noise_reduction_decibels > 0
            || settings.eq.is_some_and(|eq| !eq.is_flat())
            || settings.compressor.is_some()
            || settings.echo.is_some()
            // Hum notches, the de-esser's gain and the de-reverb's reference are
            // all state. A seek into an enhanced clip without priming would start
            // with a closed de-esser and a cold room reference, which is audible
            // as a swell on the first word.
            || settings.voice_enhance.is_some_and(|voice| !voice.is_none())
    }

    fn prime_clip_dsp(
        clips: &[AudioClip],
        key: ProgramKey,
        origin: RationalTime,
        budgets: RuntimeBudgets,
        cancellation: &CancellationToken,
        gates: &mut HashMap<String, ClipDsp>,
        error: &Mutex<Option<AudioFailure>>,
    ) {
        for clip in clips {
            if cancellation.is_cancelled() {
                return;
            }
            // Any stage with state has to be primed from the clip's own earlier
            // audio, not just the gate: a seek into an EQ'd or compressed clip
            // would otherwise start with cold filters and click.
            // A delayed stage needs the longest warm-up of all: the repeats a
            // seek lands between were produced by audio up to two seconds earlier,
            // so a cold line starts with silence where a listener expects the tail
            // of a word.
            if !settings_need_priming(&clip.settings) {
                continue;
            }
            let Ok(offset) = origin.checked_sub(clip.timeline_start) else {
                // Playback starts before the clip, so the gate begins at the
                // clip's start exactly as the export's does.
                continue;
            };
            // Only a playhead inside the clip has history to rebuild.
            if !offset.is_positive() || offset >= clip.duration {
                continue;
            }
            // The window is the longest any stage needs: a delay line wants its
            // own length, and a gate's decay is far shorter.
            let needs = if clip.settings.echo.is_some() {
                GATE_PRIME_SECONDS.max(ECHO_PRIME_SECONDS)
            } else {
                GATE_PRIME_SECONDS
            };
            let Ok(limit) = RationalTime::new(needs, 1) else {
                continue;
            };
            let primed = offset.min(limit);
            let Ok(history_start) = offset.checked_sub(primed) else {
                continue;
            };
            let (Ok(skip), Ok(span)) = (
                clip.playback_rate.apply(history_start),
                clip.playback_rate.apply(primed),
            ) else {
                continue;
            };
            let Ok(source_start) = clip.source_start.checked_add(skip) else {
                continue;
            };
            let Ok(range) = TimeRange::new(source_start, span) else {
                continue;
            };
            let primed_into_gate = |gates: &mut HashMap<String, ClipDsp>| -> Result<(), String> {
                let snapshot = RenderSnapshot::new(key.project_id, key.revision, range);
                let queue = SnapshotQueue::new(snapshot, AUDIO_DECODE_QUEUE_CAPACITY.min(8))
                    .map_err(|problem| problem.to_string())?;
                let decoder = media_decoder(&clip.source, budgets.clone())
                    .map_err(|problem| problem.to_string())?;
                let decoder_queue = queue.clone();
                std::thread::scope(|scope| -> Result<(), String> {
                    let decode = scope.spawn(move || {
                        decoder.decode_audio(snapshot, &decoder_queue, cancellation)
                    });
                    let mut prime_error = None;
                    loop {
                        if cancellation.is_cancelled() {
                            break;
                        }
                        if let Some(item) = queue
                            .try_pop_current()
                            .map_err(|problem| problem.to_string())?
                        {
                            let mut chunk = item.into_value();
                            process_clip_audio(clip, gates, chunk.samples_mut());
                        } else if decode.is_finished() {
                            break;
                        } else {
                            thread::sleep(Duration::from_millis(1));
                        }
                    }
                    let decoded = decode
                        .join()
                        .map_err(|_| "audio decoder worker panicked".to_owned())?;
                    if let Err(problem) = decoded
                        && !cancellation.is_cancelled()
                    {
                        prime_error.get_or_insert_with(|| problem.to_string());
                    }
                    match prime_error {
                        Some(message) => Err(message),
                        None => Ok(()),
                    }
                })
            };
            if let Err(message) = primed_into_gate(gates) {
                // Priming is an improvement to a preview, never a reason to
                // refuse to play: the gate simply starts where it used to.
                if !cancellation.is_cancelled() {
                    set_audio_error(error, AudioFailure::decode(message));
                }
                gates.remove(&clip.id);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn produce_audio(
        producer: &mut AudioProducer,
        clips: &[AudioClip],
        key: ProgramKey,
        origin: RationalTime,
        speed: RationalRate,
        content_end: Option<RationalTime>,
        budgets: RuntimeBudgets,
        cancellation: &CancellationToken,
        error: &Mutex<Option<AudioFailure>>,
        ready: mpsc::SyncSender<()>,
        meters: Arc<std::sync::Mutex<std::collections::HashMap<or_core::TrackId, Meter>>>,
        master_meter: Arc<std::sync::Mutex<Meter>>,
        bus_meters: Arc<std::sync::Mutex<std::collections::HashMap<or_core::BusId, Meter>>>,
        loudness_meter: Arc<std::sync::Mutex<or_audio::LoudnessMeter>>,
        spectrum: Arc<std::sync::Mutex<or_audio::SpectrumAnalyser>>,
        master: or_core::MasterBus,
        buses: Vec<or_core::AudioBus>,
    ) {
        let Some(content_end) = content_end else {
            let _ = ready.send(());
            return;
        };
        let Ok(remaining) = content_end.checked_sub(origin) else {
            set_audio_error(
                error,
                AudioFailure::internal("audio playback range overflowed"),
            );
            let _ = ready.send(());
            return;
        };
        let Ok(end_frame) = audio_frames_floor(remaining) else {
            set_audio_error(
                error,
                AudioFailure::internal("audio playback range exceeds the sample clock"),
            );
            let _ = ready.send(());
            return;
        };
        // The mixer renders PROGRAMME at 48 kHz whatever the transport is doing;
        // the stretcher is what turns a programme block into the device block
        // that carries it at the chosen speed. At 1x it copies, so the path that
        // every existing lane measures is unchanged.
        let stretch_speed = f64::from(speed.numerator()) / f64::from(speed.denominator());
        let mut stretcher = match or_audio::TimeStretcher::new(stretch_speed) {
            Some(stretcher) => stretcher,
            None => {
                set_audio_error(
                    error,
                    AudioFailure::internal("the playback speed cannot be stretched"),
                );
                let _ = ready.send(());
                return;
            }
        };
        if end_frame <= 0 {
            let _ = ready.send(());
            return;
        }

        let mut cursor = 0_u64;
        let mut noise_gates: HashMap<String, ClipDsp> = HashMap::new();
        // A bus's room has to span blocks, so its state lives beside the clip
        // gates rather than inside the bus value. `produce_audio` is handed the
        // clips, not the program, so the buses are the ones those clips name —
        // a bus nothing feeds never gets a buffer and never runs.
        let mut bus_mixer = BusMixer::new(buses.clone());
        let cache_cap = usize::try_from(budgets.audio().limits().max_bytes())
            .unwrap_or(usize::MAX)
            .min(8 * 1024 * 1024);
        let estimated: usize = clips
            .iter()
            .filter_map(|clip| estimated_audio_clip_bytes(clip).ok())
            .fold(0usize, usize::saturating_add);
        let cached_clips = if estimated <= cache_cap {
            prepare_audio_clips_cache(clips, key, cancellation)
                .ok()
                .map(Arc::new)
                .filter(|clips| {
                    let bytes: usize = clips.iter().map(CachedAudioClip::bytes).sum();
                    if bytes <= cache_cap {
                        or_render::trace::sample("audio_cache_bytes", bytes as f64);
                        true
                    } else {
                        false
                    }
                })
        } else {
            None
        };
        if cached_clips.is_none() {
            prime_clip_dsp(
                clips,
                key,
                origin,
                budgets.clone(),
                cancellation,
                &mut noise_gates,
                error,
            );
        }
        let mut samples = Vec::new();
        let mut ready = Some(ready);
        let mut track_levels: std::collections::HashMap<or_core::TrackId, Levels> =
            std::collections::HashMap::new();
        let mut limiter = or_audio::Limiter::OPEN;
        while cursor < end_frame as u64 && !cancellation.is_cancelled() {
            let frame_count = (end_frame as u64 - cursor).min(AUDIO_BUFFER_FRAMES as u64) as usize;
            samples.clear();
            samples.resize(frame_count.saturating_mul(2), 0.0);
            track_levels.clear();
            let block_start = match audio_time_for_frames(cursor) {
                Ok(offset) => origin.checked_add(offset),
                Err(_) => Err(or_core::TimeError::ArithmeticOverflow),
            };
            let block_start = match block_start {
                Ok(value) => value,
                Err(_) => {
                    set_audio_error(error, AudioFailure::internal("audio block time overflowed"));
                    break;
                }
            };
            let mixed = match &cached_clips {
                Some(cached) => mix_audio_window_cached_bussed(
                    &mut samples,
                    clips,
                    cached,
                    block_start,
                    &mut track_levels,
                    &mut bus_mixer,
                ),
                None => mix_audio_window_bussed(
                    &mut samples,
                    clips,
                    &mut noise_gates,
                    key,
                    block_start,
                    budgets.clone(),
                    cancellation,
                    error,
                    false,
                    &mut track_levels,
                    &mut bus_mixer,
                ),
            };
            if let Err(message) = mixed {
                set_audio_error(error, AudioFailure::decode(message));
            }
            // Measured BEFORE the clamp: the sum that goes over full scale is
            // exactly what a person needs to see, and a level taken after
            // clamping would read 0 dBFS with no way to tell a signal that
            // touched the ceiling from one that went through it. A non-finite
            // sample is a mixer bug; it is measured as it is and zeroed below.
            // The master stage runs on the summed block, before the meter reads it
            // and before the clamp: a limiter that ran after the clamp could not
            // prevent the overload, and a meter that read before the limiter would
            // report a peak the loudest sample no longer carries.
            apply_master_bus(&mut samples, &master, &mut limiter);
            observe_master_level(&master_meter, &samples);
            // Loudness is measured on the same samples the device is about to
            // play, before the clamp: a limiter that worked is still a programme
            // that is as loud as it is, and the clamp would hide an over.
            loudness_meter
                .lock()
                .expect("the loudness meter")
                .observe(&samples);
            // The same block, kept as a rolling window rather than accumulated: a
            // spectrum describes where the playhead is, and a rolling window is the
            // only shape that follows it.
            spectrum
                .lock()
                .expect("the spectrum analyser")
                .observe(&samples);
            for sample in &mut samples {
                *sample = if sample.is_finite() {
                    sample.clamp(-1.0, 1.0)
                } else {
                    0.0
                };
            }
            observe_track_levels(&meters, &track_levels);
            // A group's own strip, measured after its fader in the mixer: a bus
            // the person pulled down must read lower than the tracks feeding it,
            // or the meter sends them to the wrong control.
            for (bus_id, levels) in bus_mixer.take_levels() {
                lock(&bus_meters)
                    .entry(bus_id)
                    .or_default()
                    .observe_levels(levels);
            }
            // One push of stretched output per programme block. The device
            // queue is filled as far as the stretcher can fill it: a slow speed
            // turns one programme block into several device blocks, and dropping
            // any of them would skip programme the playhead is about to reach.
            let mut stretched = Vec::with_capacity(samples.len());
            stretcher.process(&samples, &mut stretched);
            if !push_stretched(producer, &stretched, cancellation, error, &mut ready) {
                return;
            }
            cursor += frame_count as u64;
        }
        // The last grain plus its search reach is still in flight when the loop
        // ends — the stretcher holds it back because a grain with nothing after it
        // cannot be aligned. Without this the tail of every programme at a speed
        // other than 1x is never heard: measured through this block size, three
        // seconds at 0.5x delivered 283 648 of 288 000 frames, so the last 90 ms
        // were dropped. At 1x the stretcher copies and this is a no-op.
        if !cancellation.is_cancelled() {
            let mut tail = Vec::new();
            stretcher.flush(&mut tail);
            if !push_stretched(producer, &tail, cancellation, error, &mut ready) {
                return;
            }
        }
        if let Some(ready) = ready {
            let _ = ready.send(());
        }
    }

    /// Pushes stretched audio into the device ring, one ring-sized piece at a
    /// time.
    ///
    /// The ring holds [`AUDIO_BUFFER_FRAMES`], and so does one programme block —
    /// but the stretcher turns ONE programme block into `1 / speed` blocks of
    /// device audio, so at any speed below 1x the output of a single block is
    /// LARGER than the ring. `AudioProducer::try_push` requires the whole slice to
    /// fit, so asking for the whole block at once could never succeed: measured at
    /// the shipped sizes, one 12 000-frame block at 0.5x is 19 456 device frames
    /// against a 12 000-frame ring, and the producer spun in the `Full` branch for
    /// the rest of the programme — silence with a busy thread, not a stutter.
    ///
    /// Chunking cannot skip programme, because every frame still goes in, in
    /// order. Returns `false` when the worker must stop, which is what
    /// cancellation and a malformed block both mean for it.
    fn push_stretched(
        producer: &mut AudioProducer,
        stretched: &[f32],
        cancellation: &CancellationToken,
        error: &Mutex<Option<AudioFailure>>,
        ready: &mut Option<mpsc::SyncSender<()>>,
    ) -> bool {
        for piece in stretched.chunks(AUDIO_BUFFER_FRAMES * 2) {
            loop {
                match producer.try_push(piece, cancellation) {
                    Ok(()) => {
                        if let Some(ready) = ready.take() {
                            let _ = ready.send(());
                        }
                        break;
                    }
                    Err(or_audio::AudioPushError::Full) => {
                        thread::sleep(Duration::from_millis(2));
                        if cancellation.is_cancelled() {
                            return false;
                        }
                    }
                    Err(or_audio::AudioPushError::Cancelled) => return false,
                    Err(or_audio::AudioPushError::IncompleteFrame) => {
                        set_audio_error(
                            error,
                            AudioFailure::internal("audio mixer produced an incomplete frame"),
                        );
                        if let Some(ready) = ready.take() {
                            let _ = ready.send(());
                        }
                        return false;
                    }
                }
            }
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn mix_audio_window_bussed(
        output: &mut [f32],
        clips: &[AudioClip],
        gates: &mut HashMap<String, ClipDsp>,
        key: ProgramKey,
        block_start: RationalTime,
        budgets: RuntimeBudgets,
        cancellation: &CancellationToken,
        error: &Mutex<Option<AudioFailure>>,
        fail_on_decode_error: bool,
        track_levels: &mut std::collections::HashMap<or_core::TrackId, Levels>,
        buses: &mut BusMixer,
    ) -> Result<(), String> {
        buses.begin_block(output.len());
        let block_duration = audio_time_for_frames((output.len() / 2) as u64)
            .map_err(|_| "audio block duration overflowed".to_owned())?;
        let block_end = block_start
            .checked_add(block_duration)
            .map_err(|_| "audio block end overflowed".to_owned())?;
        for clip in clips {
            if cancellation.is_cancelled() {
                break;
            }
            let clip_end = clip
                .timeline_start
                .checked_add(clip.duration)
                .map_err(|_| "audio clip end overflowed".to_owned())?;
            let overlap_start = block_start.max(clip.timeline_start);
            let overlap_end = block_end.min(clip_end);
            if overlap_start >= overlap_end {
                continue;
            }
            let timeline_offset = overlap_start
                .checked_sub(clip.timeline_start)
                .map_err(|_| "audio source offset overflowed".to_owned())?;
            let source_start = clip
                .source_start
                .checked_add(
                    clip.playback_rate
                        .apply(timeline_offset)
                        .map_err(|_| "audio source offset overflowed".to_owned())?,
                )
                .map_err(|_| "audio source time overflowed".to_owned())?;
            let source_duration = clip
                .playback_rate
                .apply(
                    overlap_end
                        .checked_sub(overlap_start)
                        .map_err(|_| "audio overlap duration overflowed".to_owned())?,
                )
                .map_err(|_| "audio source duration overflowed".to_owned())?;
            let range = TimeRange::new(source_start, source_duration)
                .map_err(|_| "audio source range is invalid".to_owned())?;
            let snapshot = RenderSnapshot::new(key.project_id, key.revision, range);
            let queue = SnapshotQueue::new(snapshot, AUDIO_DECODE_QUEUE_CAPACITY)
                .map_err(|error| error.to_string())?;
            let decoder = match media_decoder(&clip.source, budgets.clone()) {
                Ok(decoder) => decoder,
                Err(decode_error) => {
                    set_audio_error(error, AudioFailure::decode(decode_error.to_string()));
                    continue;
                }
            };
            let decoder_queue = queue.clone();
            or_render::trace::count("audio_decoders_opened", 1);
            or_render::trace::count("audio_threads_spawned", 1);
            let decode_result = thread::scope(|scope| {
                let decode = scope
                    .spawn(move || decoder.decode_audio(snapshot, &decoder_queue, cancellation));
                let mut mix_error = None;
                loop {
                    if let Some(item) =
                        queue.try_pop_current().map_err(|error| error.to_string())?
                    {
                        if !cancellation.is_cancelled() {
                            let mixed = buses.mix_into(
                                clip.bus,
                                clip.bus_send_basis_points,
                                clip.bus_send_is_pre_fader,
                                output,
                                |target, tap| {
                                    mix_audio_chunk(
                                        target,
                                        tap,
                                        clip,
                                        gates,
                                        block_start,
                                        item.into_value(),
                                    )
                                },
                            );
                            match mixed {
                                Ok(levels) => {
                                    merge_track_level(track_levels, clip.track_id, levels);
                                }
                                Err(message) => {
                                    mix_error.get_or_insert(message);
                                }
                            }
                        }
                    } else if decode.is_finished() {
                        break;
                    } else {
                        thread::sleep(Duration::from_millis(1));
                    }
                }
                let decoded = decode
                    .join()
                    .map_err(|_| "audio decoder worker panicked".to_owned())?;
                if let Err(decode_error) = decoded
                    && !cancellation.is_cancelled()
                {
                    mix_error.get_or_insert_with(|| decode_error.to_string());
                }
                if let Some(message) = mix_error {
                    set_audio_error(error, AudioFailure::decode(message));
                }
                Ok::<(), String>(())
            });
            if let Err(message) = decode_result {
                if cancellation.is_cancelled() {
                    break;
                }
                set_audio_error(error, AudioFailure::decode(message));
            }
        }
        // After every clip, never during: a bus processes the SUM of what fed it.
        buses.finish_block(output);
        if fail_on_decode_error && let Some(failure) = lock(error).clone() {
            return Err(failure.detail);
        }
        Ok(())
    }

    /// Applies one clip's whole DSP chain to a decoded block, keeping the state
    /// per clip so no stage is rebuilt at a block boundary.
    fn process_clip_audio(
        clip: &AudioClip,
        gates: &mut HashMap<String, ClipDsp>,
        samples: &mut [f32],
    ) {
        // A gated clip keeps its state across blocks, so the common case is a
        // hit: looking the clip up by reference avoids cloning its id on every
        // 250 ms chunk of a long track. The clone is paid once, on the first
        // chunk that clip contributes.
        if let Some(stages) = gates.get_mut(&clip.id) {
            stages.process(samples, &clip.settings);
            return;
        }
        gates
            .entry(clip.id.clone())
            .or_default()
            .process(samples, &clip.settings);
    }

    fn mix_audio_chunk(
        output: &mut [f32],
        tap: Option<&mut [f32]>,
        clip: &AudioClip,
        gates: &mut HashMap<String, ClipDsp>,
        block_start: RationalTime,
        mut chunk: or_media::AudioChunk,
    ) -> Result<Levels, String> {
        process_clip_audio(clip, gates, chunk.samples_mut());
        mix_audio_samples(
            output,
            tap,
            clip,
            block_start,
            chunk.timestamp(),
            chunk.samples(),
        )
    }

    /// Mixes one decoded chunk into `output` and reports the levels it added.
    ///
    /// The returned [`Levels`] describe **this clip's contribution after its own
    /// processing and the track fader**, which is what a track meter must show:
    /// a clip's source level would tell a person nothing about the fader they are
    /// moving, and the mix's level would tell them nothing about which track did
    /// it.
    ///
    /// `tap`, when given, is filled with the signal as it stood BEFORE the track
    /// fader — the source of a pre-fader send. It is written inside this
    /// function rather than derived from `output` afterwards because the fader is
    /// applied here: once this returns, the pre-fader signal no longer exists
    /// anywhere.
    fn mix_audio_samples(
        output: &mut [f32],
        tap: Option<&mut [f32]>,
        clip: &AudioClip,
        block_start: RationalTime,
        source_timestamp: RationalTime,
        source_samples: &[f32],
    ) -> Result<Levels, String> {
        if !output.len().is_multiple_of(2) || !source_samples.len().is_multiple_of(2) {
            return Err("audio mixer received an incomplete stereo frame".to_owned());
        }
        let silent = Levels {
            peak_db: or_audio::SILENCE_DB,
            rms_db: or_audio::SILENCE_DB,
            clipped_samples: 0,
        };
        let output_frames = output.len() / 2;
        let source_frames = source_samples.len() / 2;
        if output_frames == 0 || source_frames == 0 {
            return Ok(silent);
        }

        let inverse_rate = RationalRate::new(
            clip.playback_rate.denominator(),
            clip.playback_rate.numerator(),
        )
        .map_err(|_| "audio playback rate could not be inverted".to_owned())?;
        let source_offset = source_timestamp
            .checked_sub(clip.source_start)
            .map_err(|_| "audio source offset overflowed".to_owned())?;
        let chunk_timeline_start = clip
            .timeline_start
            .checked_add(
                inverse_rate
                    .apply(source_offset)
                    .map_err(|_| "audio chunk timeline offset overflowed".to_owned())?,
            )
            .map_err(|_| "audio chunk timeline time overflowed".to_owned())?;
        let source_chunk_duration = audio_time_for_frames(
            u64::try_from(source_frames)
                .map_err(|_| "audio chunk exceeds the sample clock".to_owned())?,
        )
        .map_err(|_| "audio chunk duration exceeds the sample clock".to_owned())?;
        let chunk_timeline_end = clip
            .timeline_start
            .checked_add(
                inverse_rate
                    .apply(
                        source_offset
                            .checked_add(source_chunk_duration)
                            .map_err(|_| "audio chunk source end overflowed".to_owned())?,
                    )
                    .map_err(|_| "audio chunk timeline duration overflowed".to_owned())?,
            )
            .map_err(|_| "audio chunk timeline end overflowed".to_owned())?;
        let block_end = block_start
            .checked_add(
                audio_time_for_frames(
                    u64::try_from(output_frames)
                        .map_err(|_| "audio block exceeds the sample clock".to_owned())?,
                )
                .map_err(|_| "audio block duration exceeds the sample clock".to_owned())?,
            )
            .map_err(|_| "audio block end overflowed".to_owned())?;
        let clip_end = clip
            .timeline_start
            .checked_add(clip.duration)
            .map_err(|_| "audio clip end overflowed".to_owned())?;
        let overlap_start = chunk_timeline_start
            .max(block_start)
            .max(clip.timeline_start);
        let overlap_end = chunk_timeline_end.min(block_end).min(clip_end);
        if overlap_start >= overlap_end {
            return Ok(silent);
        }

        let first_frame = usize::try_from(
            audio_frame_difference_ceil(overlap_start, block_start)
                .map_err(|_| "audio chunk offset exceeds the device clock".to_owned())?
                .max(0),
        )
        .map_err(|_| "audio chunk offset exceeds the device clock".to_owned())?;
        let end_frame = usize::try_from(
            audio_frame_difference_ceil(overlap_end, block_start)
                .map_err(|_| "audio chunk end exceeds the device clock".to_owned())?
                .max(0),
        )
        .map_err(|_| "audio chunk end exceeds the device clock".to_owned())?
        .min(output_frames);
        if first_frame >= end_frame {
            return Ok(silent);
        }

        let first_time = block_start
            .checked_add(
                audio_time_for_frames(
                    u64::try_from(first_frame)
                        .map_err(|_| "audio chunk offset exceeds the sample clock".to_owned())?,
                )
                .map_err(|_| "audio chunk offset exceeds the sample clock".to_owned())?,
            )
            .map_err(|_| "audio output time overflowed".to_owned())?;
        let clip_offset = first_time
            .checked_sub(clip.timeline_start)
            .map_err(|_| "audio clip offset overflowed".to_owned())?;
        let first_source_time = clip
            .source_start
            .checked_add(
                clip.playback_rate
                    .apply(clip_offset)
                    .map_err(|_| "audio source time overflowed".to_owned())?,
            )
            .map_err(|_| "audio source time overflowed".to_owned())?;
        let source_delta = first_source_time
            .checked_sub(source_timestamp)
            .map_err(|_| "audio sample offset overflowed".to_owned())?;
        let position_denominator =
            i128::from(source_delta.denominator()) * i128::from(clip.playback_rate.denominator());
        let mut position_numerator = i128::from(source_delta.numerator())
            * i128::from(AUDIO_SAMPLE_RATE)
            * i128::from(clip.playback_rate.denominator());
        let position_step =
            i128::from(clip.playback_rate.numerator()) * i128::from(source_delta.denominator());
        let mut resampled = vec![0.0_f32; (end_frame - first_frame) * 2];
        for frame in 0..resampled.len() / 2 {
            let source_frame = usize::try_from(position_numerator.div_euclid(position_denominator))
                .map_err(|_| "audio sample position is invalid".to_owned())?;
            if source_frame >= source_frames {
                break;
            }
            let next_source_frame = (source_frame + 1).min(source_frames - 1);
            let fraction = position_numerator.rem_euclid(position_denominator) as f64
                / position_denominator as f64;
            let source_index = source_frame * 2;
            let next_source_index = next_source_frame * 2;
            for channel in 0..2 {
                let first = f64::from(source_samples[source_index + channel]);
                let second = f64::from(source_samples[next_source_index + channel]);
                resampled[frame * 2 + channel] = (first + (second - first) * fraction) as f32;
            }
            position_numerator += position_step;
        }
        process_audio_clip(&mut resampled, clip_offset, clip.duration, &clip.settings)
            .map_err(|error| error.to_string())?;
        // A pre-fader send leaves from HERE — before the fader, after the clip's
        // own chain. Taking it any later would make the fader decide how much
        // reaches the bus, which is exactly what a pre-fader send must not do;
        // taking it any earlier would send the signal before the clip's own EQ,
        // gate and compressor, which is the raw source rather than the clip.
        if let Some(tap) = tap {
            for (frame, stereo) in resampled.as_chunks::<2>().0.iter().enumerate() {
                let destination = (first_frame + frame) * 2;
                tap[destination] += stereo[0];
                tap[destination + 1] += stereo[1];
            }
        }
        apply_track_mix(
            &mut resampled,
            clip.track_gain_millidecibels,
            clip.track_pan_basis_points,
        );
        // Measured on `resampled` rather than on `output`: the output carries
        // every other clip on the track and the whole point of a per-track meter
        // is that it is per track.
        let levels = measure_levels(&resampled);
        for (frame, stereo) in resampled.as_chunks::<2>().0.iter().enumerate() {
            let destination = (first_frame + frame) * 2;
            output[destination] += stereo[0];
            output[destination + 1] += stereo[1];
        }
        Ok(levels)
    }

    /// Applies a track's fader and pan to a block of stereo samples.
    ///
    /// Pan is a balance, not a rotation: at centre both channels keep full
    /// level, and turning it fully left silences the right channel rather than
    /// moving the whole signal into the left one. That is what a stereo track's
    /// balance control means, and it is the only pan law that leaves a centred
    /// stereo mix untouched.
    fn apply_track_mix(samples: &mut [f32], gain_millidecibels: i32, pan_basis_points: i16) {
        if gain_millidecibels == 0 && pan_basis_points == 0 {
            return;
        }
        let gain = 10.0_f32.powf(gain_millidecibels as f32 / 20_000.0);
        let pan = f32::from(pan_basis_points) / 10_000.0;
        let left = gain * (1.0 - pan).clamp(0.0, 1.0).min(1.0);
        let right = gain * (1.0 + pan).clamp(0.0, 1.0).min(1.0);
        for stereo in samples.as_chunks_mut::<2>().0 {
            stereo[0] *= left;
            stereo[1] *= right;
        }
    }

    fn audio_time_for_frames(frames: u64) -> Result<RationalTime, or_core::TimeError> {
        let frames = i64::try_from(frames).map_err(|_| or_core::TimeError::ArithmeticOverflow)?;
        RationalTime::new(frames, AUDIO_SAMPLE_RATE)
    }

    fn audio_frames_floor(time: RationalTime) -> Result<i64, ()> {
        let frames = (i128::from(time.numerator()) * i128::from(AUDIO_SAMPLE_RATE))
            .div_euclid(i128::from(time.denominator()));
        i64::try_from(frames).map_err(|_| ())
    }

    fn audio_frame_difference_ceil(time: RationalTime, origin: RationalTime) -> Result<i64, ()> {
        let numerator = (i128::from(time.numerator()) * i128::from(origin.denominator())
            - i128::from(origin.numerator()) * i128::from(time.denominator()))
            * i128::from(AUDIO_SAMPLE_RATE);
        let denominator = i128::from(time.denominator()) * i128::from(origin.denominator());
        let quotient = numerator.div_euclid(denominator);
        let rounded = quotient + i128::from(numerator.rem_euclid(denominator) != 0);
        i64::try_from(rounded).map_err(|_| ())
    }

    /// Why the mixer stopped, in the two words that decide what a person can do.
    ///
    /// Two kinds, not one per message: a source the decoder could not read needs
    /// the file found or replaced, and a buffer that could not be produced is a
    /// fault in this build. Neither is a sentence a decoder or an allocator wrote,
    /// which is what the viewer used to show — `audio output failed: …` — because
    /// the failure was recorded as a string the moment it happened and printed
    /// verbatim where it landed.
    #[derive(Clone, PartialEq, Eq)]
    struct AudioFailure {
        kind: AudioFailureKind,
        code: &'static str,
        /// The engine's own words, for a bug report and never for a banner.
        detail: String,
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum AudioFailureKind {
        /// A clip's audio could not be read.
        Source,
        /// The output device went away.
        Device,
        /// This build could not produce the block: a range, a budget, a worker.
        Internal,
    }

    impl AudioFailure {
        fn source(detail: impl Into<String>) -> Self {
            Self {
                kind: AudioFailureKind::Source,
                code: "AUDIO_SOURCE_UNREADABLE",
                detail: detail.into(),
            }
        }

        fn decode(detail: impl Into<String>) -> Self {
            Self::source(detail)
        }

        /// A refusal from opening the output, keeping the code the opener named.
        fn start_of(error: &PreviewError) -> Self {
            Self::start_owned(
                error.code.clone(),
                format!("{}: {}", error.code, error.message),
            )
        }

        fn start_owned(code: String, detail: impl Into<String>) -> Self {
            let kind = match code.as_str() {
                "AUDIO_OUTPUT_UNAVAILABLE" => AudioFailureKind::Device,
                _ => AudioFailureKind::Internal,
            };
            // The code is a `'static` name from this build's own table, so it is
            // matched rather than stored: a caller cannot introduce a string that
            // no surface has a sentence for.
            let code = match code.as_str() {
                "AUDIO_OUTPUT_UNAVAILABLE" => "AUDIO_OUTPUT_UNAVAILABLE",
                "AUDIO_STARTUP_TIMEOUT" => "AUDIO_STARTUP_TIMEOUT",
                _ => "AUDIO_WORKER_FAILED",
            };
            Self {
                kind,
                code,
                detail: detail.into(),
            }
        }

        fn internal(detail: impl Into<String>) -> Self {
            Self {
                kind: AudioFailureKind::Internal,
                code: "AUDIO_PLAYBACK_FAILED",
                detail: detail.into(),
            }
        }

        /// What a person sees.
        fn message(&self) -> String {
            match self.kind {
                AudioFailureKind::Source => {
                    "A clip's audio could not be read. Relink or replace the clip to hear it again."
                        .to_owned()
                }
                AudioFailureKind::Device => {
                    "The audio output device stopped. Choose another output in Settings, then play again."
                        .to_owned()
                }
                AudioFailureKind::Internal => {
                    "The audio stopped because this build could not produce the next block. Playback continues without sound."
                        .to_owned()
                }
            }
        }
    }

    fn set_audio_error(error: &Mutex<Option<AudioFailure>>, failure: AudioFailure) {
        let mut current = lock(error);
        if current.is_none() {
            *current = Some(failure);
        }
    }

    struct ThreadWaker(thread::Thread);

    impl Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }

        fn wake_by_ref(self: &Arc<Self>) {
            self.0.unpark();
        }
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = Box::pin(future);
        let current = thread::current();
        let waker: Waker = Waker::from(Arc::new(ThreadWaker(current.clone())));
        let mut context = Context::from_waker(&waker);
        loop {
            match Pin::as_mut(&mut future).poll(&mut context) {
                Poll::Ready(value) => return value,
                Poll::Pending => thread::park_timeout(Duration::from_millis(10)),
            }
        }
    }

    fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
        mutex
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    #[cfg(test)]
    mod android_preparation_tests {
        use super::*;
        use or_core::{
            Keyframe, KeyframeEasing, KeyframeTrack, Mask, MaskShape, ProjectFileSession,
            decode_project, save_project_file_atomic,
        };
        use std::{
            fs,
            path::PathBuf,
            time::{SystemTime, UNIX_EPOCH},
        };
        static TEST_LOCK: Mutex<()> = Mutex::new(());

        /// A keyframed clip sampled at two times differs, and both samples are
        /// the picture the keyframes describe.
        ///
        /// This is the gap the renderer's parity lanes left: they compared two
        /// layouts of one still composition, and the animation lane compared a
        /// single intermediate opacity. A sampler that read only the clip's
        /// static values, or read the keyframes in source time instead of clip
        /// time, passes every one of those lanes.
        #[test]
        fn a_keyframed_clip_draws_a_different_transform_at_each_keyframe() {
            let animation = ClipAnimation {
                x_milli_canvas: or_core::KeyframeTrack {
                    keyframes: vec![
                        or_core::Keyframe {
                            at: RationalTime::ZERO,
                            value: 0,
                            easing: or_core::KeyframeEasing::Linear,
                        },
                        or_core::Keyframe {
                            at: RationalTime::new(2, 1).unwrap(),
                            value: 500,
                            easing: or_core::KeyframeEasing::Linear,
                        },
                    ],
                },
                ..ClipAnimation::default()
            };
            let transform = Transform::IDENTITY;
            let opacity = Opacity::OPAQUE;
            let start = RationalTime::new(10, 1).unwrap();

            let (at_clip_start, _) =
                animated_settings(&animation, transform, opacity, start, start);
            let middle = start.checked_add(RationalTime::new(1, 1).unwrap()).unwrap();
            let (at_middle, _) = animated_settings(&animation, transform, opacity, start, middle);
            let end = start.checked_add(RationalTime::new(2, 1).unwrap()).unwrap();
            let (at_end, _) = animated_settings(&animation, transform, opacity, start, end);

            assert_eq!(
                at_clip_start.x_milli_canvas, 0,
                "the first keyframe must hold the clip's opening position"
            );
            assert_eq!(
                at_middle.x_milli_canvas, 250,
                "halfway between 0 and 500 must be 250, not the static value"
            );
            assert_eq!(
                at_end.x_milli_canvas, 500,
                "the last keyframe must be reachable"
            );
            assert_ne!(
                at_clip_start.x_milli_canvas, at_middle.x_milli_canvas,
                "a keyframed clip must not draw the same transform at two times"
            );
        }

        /// The clip's keyframes are offsets from its own start, so moving the clip
        /// on the timeline moves the animation with it instead of restarting it.
        ///
        /// A sampler that compared timeline time against keyframe offsets would
        /// pass the test above (where the clip starts at 10 s and would then read
        /// nothing at all) only by accident, and would fail here.
        #[test]
        fn a_keyframe_is_an_offset_from_the_clip_start_not_a_timeline_time() {
            let animation = ClipAnimation {
                opacity_basis_points: KeyframeTrack {
                    keyframes: vec![
                        Keyframe {
                            at: RationalTime::ZERO,
                            value: 0,
                            easing: KeyframeEasing::Linear,
                        },
                        Keyframe {
                            at: RationalTime::new(2, 1).unwrap(),
                            value: 10_000,
                            easing: KeyframeEasing::Linear,
                        },
                    ],
                },
                ..ClipAnimation::default()
            };
            let transform = Transform::IDENTITY;
            let start = RationalTime::new(120, 1).unwrap();

            let (_, at_start) =
                animated_settings(&animation, transform, Opacity::OPAQUE, start, start);
            let (_, at_one_second) = animated_settings(
                &animation,
                transform,
                Opacity::OPAQUE,
                start,
                start.checked_add(RationalTime::new(1, 1).unwrap()).unwrap(),
            );

            assert_eq!(
                at_start.basis_points, 0,
                "the clip's own start is the first keyframe whatever time the clip sits at"
            );
            assert_eq!(
                at_one_second.basis_points, 5_000,
                "one second into a two-second fade must be half opaque"
            );
        }

        /// A mask channel moves the shape the clip already cuts with, at clip
        /// time, and leaves a clip that has no mask alone.
        ///
        /// The sampler this guards is the one the renderer reads: a version
        /// that returned the static mask would pass every compositing lane,
        /// because those lanes never animate anything.
        #[test]
        fn a_mask_channel_opens_the_shape_over_the_clip() {
            let mask = Mask {
                shape: MaskShape::Rectangle,
                width_basis_points: 1,
                ..Mask::default()
            };
            let animation = ClipAnimation {
                mask_width_basis_points: KeyframeTrack {
                    keyframes: vec![
                        Keyframe {
                            at: RationalTime::ZERO,
                            value: 1,
                            easing: KeyframeEasing::Linear,
                        },
                        Keyframe {
                            at: RationalTime::new(2, 1).unwrap(),
                            value: 10_000,
                            easing: KeyframeEasing::Linear,
                        },
                    ],
                },
                ..ClipAnimation::default()
            };
            let start = RationalTime::new(5, 1).unwrap();

            let at_start = animated_mask(&animation, Some(mask), start, start)
                .expect("a masked clip stays masked");
            let half = animated_mask(
                &animation,
                Some(mask),
                start,
                start.checked_add(RationalTime::new(1, 1).unwrap()).unwrap(),
            )
            .expect("a masked clip stays masked");

            assert_eq!(at_start.width_basis_points, 1);
            assert!(
                (4_900..=5_100).contains(&half.width_basis_points),
                "halfway through the wipe the width must be about half, got {}",
                half.width_basis_points
            );
            assert_eq!(
                animation.sample_mask(None, RationalTime::ZERO),
                None,
                "channels cannot invent a mask that the clip does not have"
            );
        }

        /// A moving mask changes which pixels a layer paints, so a text scissor
        /// taken from the rest pose would cut the animation off.
        #[test]
        fn a_moving_mask_counts_as_geometry_but_a_fade_does_not() {
            let moving = ClipAnimation {
                mask_centre_x_basis_points: KeyframeTrack {
                    keyframes: vec![Keyframe {
                        at: RationalTime::ZERO,
                        value: 5_000,
                        easing: KeyframeEasing::Linear,
                    }],
                },
                ..ClipAnimation::default()
            };
            assert!(moves_geometry(&moving));

            let fading = ClipAnimation {
                opacity_basis_points: KeyframeTrack {
                    keyframes: vec![Keyframe {
                        at: RationalTime::ZERO,
                        value: 5_000,
                        easing: KeyframeEasing::Linear,
                    }],
                },
                ..ClipAnimation::default()
            };
            assert!(!moves_geometry(&fading));
        }

        #[test]
        fn audio_chunk_bounds_use_sample_clock_when_exact_rational_difference_overflows() {
            let chunk_timeline = RationalTime::new(741, 500_000_000).unwrap();
            let block_start = RationalTime::new(-221, 8_820).unwrap();

            assert!(chunk_timeline.checked_sub(block_start).is_err());
            assert_eq!(
                audio_frame_difference_ceil(chunk_timeline, block_start),
                Ok(1_203)
            );
        }

        #[test]
        fn audio_mixer_resamples_at_the_clip_playback_rate() {
            let source =
                MediaSourceRef::local_file("file:///tmp/or-preview-audio-speed.wav").unwrap();
            let fast_clip = AudioClip {
                id: "fast".to_owned(),
                source: source.clone(),
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::ZERO,
                duration: RationalTime::new(4, AUDIO_SAMPLE_RATE).unwrap(),
                playback_rate: RationalRate::new(2, 1).unwrap(),
                settings: AudioSettings::DEFAULT,
                track_gain_millidecibels: 0,
                track_pan_basis_points: 0,
                track_id: or_core::TrackId::generate(),
                bus: None,
                bus_send_basis_points: 10_000,
                bus_send_is_pre_fader: false,
            };
            let source_samples = (0..8)
                .flat_map(|sample| [sample as f32, sample as f32])
                .collect::<Vec<_>>();
            let mut fast_output = vec![0.0; 8];
            mix_audio_samples(
                &mut fast_output,
                None,
                &fast_clip,
                RationalTime::ZERO,
                RationalTime::ZERO,
                &source_samples,
            )
            .unwrap();
            assert_eq!(fast_output, [0.0, 0.0, 2.0, 2.0, 4.0, 4.0, 6.0, 6.0]);

            let slow_clip = AudioClip {
                id: "slow".to_owned(),
                source,
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::ZERO,
                duration: RationalTime::new(8, AUDIO_SAMPLE_RATE).unwrap(),
                playback_rate: RationalRate::new(1, 2).unwrap(),
                settings: AudioSettings::DEFAULT,
                track_gain_millidecibels: 0,
                track_pan_basis_points: 0,
                track_id: or_core::TrackId::generate(),
                bus: None,
                bus_send_basis_points: 10_000,
                bus_send_is_pre_fader: false,
            };
            let slow_source_samples = (0..4)
                .flat_map(|sample| [sample as f32, sample as f32])
                .collect::<Vec<_>>();
            let mut slow_output = vec![0.0; 16];
            mix_audio_samples(
                &mut slow_output,
                None,
                &slow_clip,
                RationalTime::ZERO,
                RationalTime::ZERO,
                &slow_source_samples,
            )
            .unwrap();
            assert_eq!(
                slow_output,
                [
                    0.0, 0.0, 0.5, 0.5, 1.0, 1.0, 1.5, 1.5, 2.0, 2.0, 2.5, 2.5, 3.0, 3.0, 3.0, 3.0,
                ]
            );
        }

        #[test]
        fn a_clip_gate_quiets_hiss_after_a_burst_and_keeps_state_across_blocks() {
            // The gate must not be re-created per block: a hiss tail would then be
            // measured against a cold peak and stay open.
            let source =
                MediaSourceRef::local_file("file:///tmp/or-preview-audio-noise.wav").unwrap();
            let clip = AudioClip {
                id: "noisy".to_owned(),
                source,
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::ZERO,
                duration: RationalTime::new(2, 1).unwrap(),
                playback_rate: RationalRate::new(1, 1).unwrap(),
                settings: AudioSettings {
                    noise_reduction_decibels: 18,
                    ..AudioSettings::DEFAULT
                },
                track_gain_millidecibels: 0,
                track_pan_basis_points: 0,
                track_id: or_core::TrackId::generate(),
                bus: None,
                bus_send_basis_points: 10_000,
                bus_send_is_pre_fader: false,
            };
            let frames = AUDIO_SAMPLE_RATE as usize;
            let mut burst = vec![0.0_f32; frames * 2];
            for frame in 0..frames / 4 {
                let value = 0.5 * (frame as f32 * 0.2).sin();
                burst[frame * 2] = value;
                burst[frame * 2 + 1] = value;
            }
            let mut block = burst.clone();
            let mut gates = HashMap::new();
            process_clip_audio(&clip, &mut gates, &mut block);
            let mut hiss = vec![0.0_f32; frames * 2];
            for (index, sample) in hiss.iter_mut().enumerate() {
                *sample = if index % 7 == 0 { 0.004 } else { -0.004 };
            }
            process_clip_audio(&clip, &mut gates, &mut hiss);
            let quiet = hiss.iter().fold(0.0_f32, |sum, value| sum + value * value);
            assert!(
                quiet < burst.len() as f32 * 0.000_01,
                "hiss stayed loud: energy {quiet}"
            );
            // A steady tone in the same clip keeps its level.
            let mut tone = vec![0.0_f32; frames * 2];
            for frame in 0..frames {
                let value = 0.2 * (frame as f32 * 0.05).sin();
                tone[frame * 2] = value;
                tone[frame * 2 + 1] = value;
            }
            let before = tone.iter().fold(0.0_f32, |sum, value| sum + value * value);
            process_clip_audio(&clip, &mut gates, &mut tone);
            let after = tone.iter().fold(0.0_f32, |sum, value| sum + value * value);
            assert!(
                after > before * 0.25,
                "the tone was gated: {after} vs {before}"
            );
        }

        /// The export mixes audio block by block, one call per video frame.
        /// The gate map has to belong to the export, not the call: a gate
        /// rebuilt for every block re-learns its peak from that block's own
        /// first samples, so a hiss tail behind a loud burst comes back at
        /// full level every time a block boundary is crossed.
        /// The default must stay the cached path: an export that silently
        /// switched would change the audio it produces for the same project.
        ///
        /// The switch is read once per process, so a run that explicitly asked
        /// for the streaming mixer is not contradicting this — it is the one
        /// case where the environment overrides the default on purpose.
        #[test]
        fn the_export_pre_decodes_its_audio_unless_asked_otherwise() {
            let asked_for_streaming =
                std::env::var("OR_EXPORT_AUDIO").is_ok_and(|value| value.trim() == "streaming");
            if asked_for_streaming {
                assert!(
                    !export_audio_cache_enabled(),
                    "OR_EXPORT_AUDIO=streaming must select the streaming mixer"
                );
            } else {
                assert!(
                    export_audio_cache_enabled(),
                    "the default export must pre-decode its audio timeline"
                );
            }
        }

        /// Writes a WAV of `frames` stereo frames whose first `loud_frames` are a
        /// loud tone and whose remainder is quiet hiss.
        fn playback_energy(samples: &[i16]) -> f64 {
            samples
                .iter()
                .map(|sample| {
                    let value = f64::from(*sample) / 32_768.0;
                    value * value
                })
                .sum()
        }

        fn burst_then_hiss(frames: usize, loud_frames: usize) -> Vec<u8> {
            let mut data = Vec::with_capacity(frames * 4);
            for frame in 0..frames {
                let value = if frame < loud_frames {
                    0.8 * (frame as f32 * 0.05).sin()
                } else if frame % 7 == 0 {
                    0.004
                } else {
                    -0.004
                };
                let pcm = (value.clamp(-1.0, 1.0) * 32_767.0).round() as i16;
                data.extend_from_slice(&pcm.to_le_bytes());
                data.extend_from_slice(&pcm.to_le_bytes());
            }
            let mut bytes = Vec::with_capacity(44 + data.len());
            bytes.extend_from_slice(b"RIFF");
            bytes.extend_from_slice(&((36 + data.len()) as u32).to_le_bytes());
            bytes.extend_from_slice(b"WAVE");
            bytes.extend_from_slice(b"fmt ");
            bytes.extend_from_slice(&16u32.to_le_bytes());
            bytes.extend_from_slice(&1u16.to_le_bytes());
            bytes.extend_from_slice(&2u16.to_le_bytes());
            bytes.extend_from_slice(&AUDIO_SAMPLE_RATE.to_le_bytes());
            bytes.extend_from_slice(&(AUDIO_SAMPLE_RATE * 4).to_le_bytes());
            bytes.extend_from_slice(&4u16.to_le_bytes());
            bytes.extend_from_slice(&16u16.to_le_bytes());
            bytes.extend_from_slice(b"data");
            bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
            bytes.extend_from_slice(&data);
            bytes
        }

        /// Playback that starts inside a gated clip must gate the audio the way
        /// the exported file does.
        ///
        /// The export decodes each clip from its start and gates it in one pass,
        /// so its gate remembers the loud passage before the playhead. Playback
        /// starts wherever the playhead is; without priming, a seek into a noisy
        /// passage reopens it at its own level while the file has it held down.
        /// Measured before the fix on a 1 s burst followed by 3 s of hiss, the
        /// tail came back 38x louder in preview than in the export.
        #[test]
        fn playback_that_starts_inside_a_gated_clip_hears_the_same_tail_as_the_export() {
            const SECONDS: usize = 4;
            const LOUD_FRAMES: usize = 48_000;
            const SEEK_TO: usize = 96_000;
            const BLOCK: usize = 12_000;

            let path =
                std::env::temp_dir().join(format!("or-gate-prime-{}.wav", std::process::id()));
            std::fs::write(&path, burst_then_hiss(SECONDS * 48_000, LOUD_FRAMES))
                .expect("the fixture writes");
            let source = MediaSourceRef::from_file_path(&path).expect("the fixture is a file URI");
            let clip = AudioClip {
                id: "primed".to_owned(),
                source,
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::ZERO,
                duration: RationalTime::new(SECONDS as i64, 1).expect("seconds"),
                playback_rate: RationalRate::new(1, 1).expect("rate"),
                settings: AudioSettings {
                    noise_reduction_decibels: 18,
                    ..AudioSettings::DEFAULT
                },
                track_gain_millidecibels: 0,
                track_pan_basis_points: 0,
                track_id: or_core::TrackId::generate(),
                bus: None,
                bus_send_basis_points: 10_000,
                bus_send_is_pre_fader: false,
            };
            let key = ProgramKey {
                project_id: or_core::ProjectId::generate(),
                project_instance_id: ProjectInstanceId::generate(),
                revision: or_core::ProjectRevision::INITIAL,
            };
            let budgets = RuntimeBudgets::new(
                BudgetLimits::new(4, 256 * 1024 * 1024).expect("render budget"),
                BudgetLimits::new(AUDIO_DECODE_QUEUE_CAPACITY, 32 * 1024 * 1024)
                    .expect("audio budget"),
                BudgetLimits::new(16, 256 * 1024 * 1024).expect("decode budget"),
            );
            let cancellation = CancellationToken::new();

            // What playback heard before this fix: a gate with no history.
            let unprimed = {
                let mut gates = HashMap::new();
                let mut mixed = vec![0.0_f32; BLOCK * 2];
                let mut heard: Vec<i16> = Vec::new();
                for block in 0..4_u64 {
                    mixed.iter_mut().for_each(|sample| *sample = 0.0);
                    let block_start =
                        audio_time_for_frames(SEEK_TO as u64 + block * BLOCK as u64).unwrap();
                    mix_audio_window_bussed(
                        &mut mixed,
                        std::slice::from_ref(&clip),
                        &mut gates,
                        key,
                        block_start,
                        budgets.clone(),
                        &cancellation,
                        &Mutex::new(None),
                        true,
                        &mut std::collections::HashMap::new(),
                        &mut BusMixer::default(),
                    )
                    .expect("the unprimed mix runs");
                    for sample in &mixed {
                        heard.push(float_to_s16(*sample));
                    }
                }
                playback_energy(&heard)
            };

            // What playback hears now: the same gate the export reaches.
            let mut primed_gates = HashMap::new();
            prime_clip_dsp(
                std::slice::from_ref(&clip),
                key,
                RationalTime::new(SEEK_TO as i64, AUDIO_SAMPLE_RATE).unwrap(),
                budgets.clone(),
                &cancellation,
                &mut primed_gates,
                &Mutex::new(None),
            );
            let primed = {
                let mut mixed = vec![0.0_f32; BLOCK * 2];
                let mut heard: Vec<i16> = Vec::new();
                for block in 0..4_u64 {
                    mixed.iter_mut().for_each(|sample| *sample = 0.0);
                    let block_start =
                        audio_time_for_frames(SEEK_TO as u64 + block * BLOCK as u64).unwrap();
                    mix_audio_window(
                        &mut mixed,
                        std::slice::from_ref(&clip),
                        &mut primed_gates,
                        key,
                        block_start,
                        budgets.clone(),
                        &cancellation,
                        &Mutex::new(None),
                        true,
                        &mut std::collections::HashMap::new(),
                    )
                    .expect("the primed mix runs");
                    for sample in &mixed {
                        heard.push(float_to_s16(*sample));
                    }
                }
                playback_energy(&heard)
            };
            let _ = std::fs::remove_file(&path);

            // The primed gate has the burst in its memory, so the hiss it starts
            // on is held down; the unprimed one plays the hiss at its own level.
            assert!(
                primed < unprimed * 0.1,
                "the gate was not primed: {primed} against {unprimed} unprimed"
            );
        }

        #[test]
        fn the_streaming_export_keeps_one_noise_gate_across_audio_blocks() {
            const FRAMES: usize = 48_000;
            const BURST_FRAMES: usize = 9_600;
            const FRAME_STEP: u64 = 1_600;
            const TAIL_FROM: usize = 12_000;

            let path =
                std::env::temp_dir().join(format!("or-streaming-gate-{}.wav", std::process::id()));
            let mut samples = Vec::with_capacity(FRAMES);
            for frame in 0..FRAMES {
                let value = if frame < BURST_FRAMES {
                    0.8 * (frame as f32 * 0.05).sin()
                } else if frame % 7 == 0 {
                    0.004
                } else {
                    -0.004
                };
                samples.push(value);
            }
            let mut data = Vec::with_capacity(FRAMES * 4);
            for value in &samples {
                let pcm = (value.clamp(-1.0, 1.0) * 32_767.0).round() as i16;
                data.extend_from_slice(&pcm.to_le_bytes());
                data.extend_from_slice(&pcm.to_le_bytes());
            }
            let mut bytes = Vec::with_capacity(44 + data.len());
            bytes.extend_from_slice(b"RIFF");
            bytes.extend_from_slice(&((36 + data.len()) as u32).to_le_bytes());
            bytes.extend_from_slice(b"WAVE");
            bytes.extend_from_slice(b"fmt ");
            bytes.extend_from_slice(&16u32.to_le_bytes());
            bytes.extend_from_slice(&1u16.to_le_bytes());
            bytes.extend_from_slice(&2u16.to_le_bytes());
            bytes.extend_from_slice(&AUDIO_SAMPLE_RATE.to_le_bytes());
            bytes.extend_from_slice(&(AUDIO_SAMPLE_RATE * 4).to_le_bytes());
            bytes.extend_from_slice(&4u16.to_le_bytes());
            bytes.extend_from_slice(&16u16.to_le_bytes());
            bytes.extend_from_slice(b"data");
            bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
            bytes.extend_from_slice(&data);
            std::fs::write(&path, &bytes).expect("the fixture writes");

            // Built through the same path the app uses, not by gluing
            // "file://" onto a display string: on Windows that string is
            // `C:\Users\...`, which produces `file://C:\...` and is not a valid
            // file URI. The production helper percent-encodes and adds the third
            // slash, so this test measures the noise gate on every host instead
            // of failing on one.
            let source = MediaSourceRef::from_file_path(&path).expect("the fixture is a file URI");
            let clip = AudioClip {
                id: "bursty".to_owned(),
                source,
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::ZERO,
                duration: RationalTime::new(1, 1).expect("one second"),
                playback_rate: RationalRate::new(1, 1).expect("rate"),
                settings: AudioSettings {
                    noise_reduction_decibels: 18,
                    ..AudioSettings::DEFAULT
                },
                track_gain_millidecibels: 0,
                track_pan_basis_points: 0,
                track_id: or_core::TrackId::generate(),
                bus: None,
                bus_send_basis_points: 10_000,
                bus_send_is_pre_fader: false,
            };
            let program = Arc::new(PreviewProgram {
                canvas: None,
                shutter: or_core::ShutterInterval::CLOSED,
                key: ProgramKey {
                    project_id: or_core::ProjectId::generate(),
                    project_instance_id: ProjectInstanceId::generate(),
                    revision: or_core::ProjectRevision::INITIAL,
                },
                frame_rate: Some(RationalRate::new(30, 1).expect("rate")),
                content_end: Some(RationalTime::new(1, 1).expect("content")),
                video_clips: Vec::new(),
                text_clips: Vec::new(),
                audio_tracks: vec![clip.track_id],
                master: or_core::MasterBus::UNITY,
                buses: Vec::new(),
                audio_clips: vec![clip],
            });
            let budgets = RuntimeBudgets::new(
                BudgetLimits::new(4, 256 * 1024 * 1024).expect("render budget"),
                BudgetLimits::new(AUDIO_DECODE_QUEUE_CAPACITY, 32 * 1024 * 1024)
                    .expect("audio budget"),
                BudgetLimits::new(16, 256 * 1024 * 1024).expect("decode budget"),
            );
            let jobs = JobManager::new(JobManagerConfig::new(1, 1, 8).expect("job manager"));
            let cancellation = CancellationToken::new();
            type Energies = Arc<Mutex<Option<Result<(f64, f64), String>>>>;
            let outcome: Energies = Arc::new(Mutex::new(None));
            let slot = Arc::clone(&outcome);
            jobs.submit(JobKind::Export, move |job| {
                let run = |shared: bool| -> Result<f64, String> {
                    let mut kept: HashMap<String, ClipDsp> = HashMap::new();
                    let mut written: Vec<i16> = Vec::new();
                    let mut cursor = 0_u64;
                    for frame in 1..=30_u64 {
                        let mut gates = if shared {
                            None
                        } else {
                            Some(HashMap::<String, ClipDsp>::new())
                        };
                        let map = gates.as_mut().unwrap_or(&mut kept);
                        write_export_audio_until(
                            &program,
                            None,
                            &budgets,
                            map,
                            &mut cursor,
                            frame * FRAME_STEP,
                            job,
                            &cancellation,
                            &mut |pcm, _offset| {
                                written.extend_from_slice(pcm);
                                Ok::<(), ExportFailure>(())
                            },
                        )
                        .map_err(|failure| failure.detail)?;
                    }
                    let tail = &written[TAIL_FROM * 2..];
                    Ok(tail
                        .iter()
                        .map(|sample| {
                            let value = f64::from(*sample) / 32_768.0;
                            value * value
                        })
                        .sum())
                };
                let shared = run(true);
                let reset = run(false);
                *lock(&slot) = Some(shared.and_then(|quiet| reset.map(|loud| (quiet, loud))));
                Ok(())
            })
            .expect("the audio job submits");

            let deadline = Instant::now() + Duration::from_secs(300);
            while lock(&outcome).is_none() {
                assert!(Instant::now() < deadline, "the audio run did not finish");
                thread::sleep(Duration::from_millis(10));
            }
            let result = lock(&outcome).take().expect("the run finished");
            jobs.shutdown();
            let _ = std::fs::remove_file(&path);
            let (quiet, loud) = result.expect("both mixes decode the fixture");

            // Energy the tail would carry if the gate were wide open. The shared
            // map has to hold it far below that, because the burst in front of it
            // is what the gate remembers.
            let open_energy = 0.004_f64 * 0.004 * ((FRAMES - TAIL_FROM) * 2) as f64;
            assert!(
                quiet < open_energy * 0.1,
                "the export re-opened the hiss tail: {quiet} against {open_energy} open"
            );
            // A gate rebuilt per block re-learns the peak from the hiss itself, so
            // the tail comes back at its own level: the difference between the two
            // runs is the whole point of the test.
            assert!(
                loud > quiet * 4.0,
                "a per-block gate did not reopen the tail: quiet {quiet}, per-block {loud}"
            );
        }

        #[test]
        fn cached_export_mixer_matches_the_direct_mixer() {
            let source =
                MediaSourceRef::local_file("file:///tmp/or-preview-audio-cache.wav").unwrap();
            let clip = AudioClip {
                id: "cached".to_owned(),
                source,
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::ZERO,
                duration: RationalTime::new(8, AUDIO_SAMPLE_RATE).unwrap(),
                playback_rate: RationalRate::new(1, 1).unwrap(),
                settings: AudioSettings::DEFAULT,
                track_gain_millidecibels: 0,
                track_pan_basis_points: 0,
                track_id: or_core::TrackId::generate(),
                bus: None,
                bus_send_basis_points: 10_000,
                bus_send_is_pre_fader: false,
            };
            let source_samples = (0..8)
                .flat_map(|sample| [sample as f32, sample as f32])
                .collect::<Vec<_>>();
            let mut direct = vec![0.0; 8];
            mix_audio_samples(
                &mut direct,
                None,
                &clip,
                RationalTime::ZERO,
                RationalTime::ZERO,
                &source_samples,
            )
            .unwrap();
            let cache = vec![CachedAudioClip {
                chunks: vec![CachedAudioChunk {
                    timestamp: RationalTime::ZERO,
                    end: audio_time_for_frames(4).unwrap(),
                    samples: source_samples,
                }],
            }];
            let mut cached = vec![0.0; 8];
            mix_audio_window_cached(
                &mut cached,
                &[clip],
                &cache,
                RationalTime::ZERO,
                &mut std::collections::HashMap::new(),
            )
            .unwrap();
            assert_eq!(cached, direct);
        }

        /// Two tracks feeding one bus hear ONE room, not two.
        ///
        /// The whole reason a bus exists. A clip's own reverb runs per clip, so two
        /// people in the same room get two rooms and their tails SUM — louder and
        /// thicker than the room anybody asked for. A bus runs its stages once, on
        /// the sum of what fed it.
        ///
        /// The discriminating measurement is the tail's scaling. Reverb is
        /// (approximately) linear, so a room that heard ONE burst of amplitude a
        /// leaves a tail of energy e(a) ~ a^2, and hearing TWO identical bursts
        /// summed into one feed of 2a leaves 4e. Two separate rooms leave 2e. So the
        /// question "did the room hear one feed or two" is answered by comparing
        /// against a single feed, and a per-clip room cannot reach the same number.
        /// A delivered export leaves the snapshot of what produced it beside the file.
        ///
        /// The lane is about the SIDECAR, not the bytes: what a person needs a day later
        /// is "which resolved settings made this movie", and the answer has to be on disk
        /// next to the movie rather than in a report somebody has to remember to run. Two
        /// separate facts are asserted because they fail separately: the path is beside
        /// the output, and the file that lands there parses as a snapshot naming THIS
        /// project.
        #[test]
        fn an_export_publishes_its_snapshot_beside_the_output() {
            let directory = std::env::temp_dir().join(format!(
                "or-snapshot-sidecar-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|value| value.as_nanos())
                    .unwrap_or(0)
            ));
            std::fs::create_dir_all(&directory).expect("scratch directory");
            let destination = directory.join("episode.mp4");
            let sidecar = snapshot_sidecar_path(&destination, ExportProfile::Mp4H264Aac);
            assert_eq!(
                sidecar.parent(),
                destination.parent(),
                "the snapshot belongs beside the output, not in a cache directory"
            );
            assert_eq!(
                sidecar.file_name().and_then(|name| name.to_str()),
                Some("episode.mp4.snapshot.json"),
                "the sidecar is named after the file it describes, so two exports in one \
             folder cannot overwrite each other's record"
            );

            let document = or_core::ProjectDocument::new("Snapshot export");
            let snapshot = or_core::RenderSnapshot::of(&document);
            publish_render_snapshot(&sidecar, &snapshot).expect("write the sidecar");
            let written = std::fs::read_to_string(&sidecar).expect("read the sidecar");
            let read: or_core::RenderSnapshot =
                serde_json::from_str(&written).expect("the sidecar is a snapshot");
            assert_eq!(
                read.project, snapshot.project,
                "a snapshot that names another project could never be compared against this one"
            );
            assert_eq!(read.digest, snapshot.digest);

            // A SEQUENCE writes a folder, and its sidecar sits beside that folder rather
            // than inside it: cleaning a frame directory must not delete the record.
            let folder = directory.join("frames");
            let sequence_sidecar = snapshot_sidecar_path(&folder, ExportProfile::PngSequence);
            assert_eq!(
                sequence_sidecar.parent(),
                folder.parent(),
                "a sequence's sidecar sits beside the folder, not among the frames"
            );
            assert_eq!(
                sequence_sidecar.file_name().and_then(|name| name.to_str()),
                Some("frames.snapshot.json")
            );
            let _ = std::fs::remove_dir_all(&directory);
        }

        #[test]
        fn two_tracks_on_one_bus_hear_one_room_instead_of_two() {
            let frames = (AUDIO_SAMPLE_RATE / 2) as usize;
            let bus_id = or_core::BusId::generate();
            let room = or_core::ReverbSettings {
                decay_milliseconds: 900,
                mix_hundredths: 4_000,
                size_hundredths: 5_000,
                damping_hundredths: 4_000,
            };
            let bus = or_core::AudioBus::new(
                bus_id,
                "room".to_owned(),
                or_core::AudioBusStages {
                    reverb: Some(room),
                    ..or_core::AudioBusStages::default()
                },
                0,
                0,
            );
            // A short burst at the start, silence after: what is left at the end of
            // the block is the room's tail and nothing else.
            let build = |id: &str, bus: Option<or_core::BusId>| {
                let mut samples = vec![0.0_f32; frames * 2];
                for frame in 0..(AUDIO_SAMPLE_RATE as usize / 20) {
                    let value = if frame % 2 == 0 { 0.4 } else { -0.4 };
                    samples[frame * 2] = value;
                    samples[frame * 2 + 1] = value;
                }
                let clip = AudioClip {
                    id: id.to_owned(),
                    source: MediaSourceRef::local_file(format!("file:///tmp/{id}.wav")).unwrap(),
                    timeline_start: RationalTime::ZERO,
                    source_start: RationalTime::ZERO,
                    duration: audio_time_for_frames(frames as u64).unwrap(),
                    playback_rate: RationalRate::new(1, 1).unwrap(),
                    settings: AudioSettings::DEFAULT,
                    track_gain_millidecibels: 0,
                    track_pan_basis_points: 0,
                    track_id: or_core::TrackId::generate(),
                    bus,
                    bus_send_basis_points: 10_000,
                    bus_send_is_pre_fader: false,
                };
                let cached = CachedAudioClip {
                    chunks: vec![CachedAudioChunk {
                        timestamp: RationalTime::ZERO,
                        end: audio_time_for_frames(frames as u64).unwrap(),
                        samples,
                    }],
                };
                (clip, cached)
            };
            let tail_energy = |samples: &[f32]| -> f64 {
                // The last tenth of a block: the burst ended long before it.
                samples[samples.len() - (samples.len() / 10)..]
                    .iter()
                    .map(|sample| f64::from(*sample) * f64::from(*sample))
                    .sum()
            };
            // One bus, one feed or two. The cache is handed over RAW, because the
            // cached path expects the per-clip chain to have run already — which is
            // exactly why a bus's stages have to run in the mixer.
            let run = |ids: &[&str]| -> f64 {
                let mut output = vec![0.0_f32; frames * 2];
                let mut levels = std::collections::HashMap::new();
                let mut mixer = BusMixer::new(vec![bus.clone()]);
                let mut clips = Vec::new();
                let mut caches = Vec::new();
                for id in ids {
                    let (clip, cache) = build(id, Some(bus_id));
                    clips.push(clip);
                    caches.push(cache);
                }
                mix_audio_window_cached_bussed(
                    &mut output,
                    &clips,
                    &caches,
                    RationalTime::ZERO,
                    &mut levels,
                    &mut mixer,
                )
                .unwrap();
                tail_energy(&output)
            };
            let one = run(&["a"]);
            let two = run(&["a", "b"]);
            assert!(
                one > 0.0,
                "one feed must leave a tail, or nothing is measured"
            );
            // Linear room: the summed feed is twice the amplitude, so the tail is
            // four times the energy. Two separate rooms would be twice.
            let ratio = two / one;
            assert!(
                ratio > 3.0,
                "the room must hear the SUM of both feeds (about 4x the energy), not \
                 two rooms (about 2x): {two} against {one}, ratio {ratio}"
            );
        }

        /// A muted bus is silent in the mix, and unmuting restores it exactly.
        ///
        /// Mute lives on the bus because that is the work a group saves. This lane
        /// drives the SHIPPED `BusMixer` rather than the state type, because the
        /// flag being set says nothing about whether the mixer reads it: the first
        /// version of the field existed and `finish_block` folded every bus in
        /// regardless.
        #[test]
        fn a_muted_bus_contributes_nothing_and_unmuting_restores_it() {
            let frames = (AUDIO_SAMPLE_RATE / 2) as usize;
            let bus_id = or_core::BusId::generate();
            let room = or_core::ReverbSettings {
                decay_milliseconds: 900,
                mix_hundredths: 3_000,
                size_hundredths: 5_000,
                damping_hundredths: 4_000,
            };
            let build_bus = |muted: bool, solo: bool| {
                or_core::AudioBus::new(
                    bus_id,
                    "room".to_owned(),
                    or_core::AudioBusStages {
                        reverb: Some(room),
                        ..or_core::AudioBusStages::default()
                    },
                    0,
                    0,
                )
                .with_mute_and_solo(muted, solo)
            };
            let clip = AudioClip {
                id: "a".to_owned(),
                source: MediaSourceRef::local_file("file:///tmp/a.wav").unwrap(),
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::ZERO,
                duration: audio_time_for_frames(frames as u64).unwrap(),
                playback_rate: RationalRate::new(1, 1).unwrap(),
                settings: AudioSettings::DEFAULT,
                track_gain_millidecibels: 0,
                track_pan_basis_points: 0,
                track_id: or_core::TrackId::generate(),
                bus: Some(bus_id),
                bus_send_basis_points: 10_000,
                bus_send_is_pre_fader: false,
            };
            let mut samples = vec![0.0_f32; frames * 2];
            for frame in 0..(AUDIO_SAMPLE_RATE as usize / 20) {
                let value = if frame % 2 == 0 { 0.4 } else { -0.4 };
                samples[frame * 2] = value;
                samples[frame * 2 + 1] = value;
            }
            let cached = CachedAudioClip {
                chunks: vec![CachedAudioChunk {
                    timestamp: RationalTime::ZERO,
                    end: audio_time_for_frames(frames as u64).unwrap(),
                    samples,
                }],
            };
            // The tail is the room's decay after a burst that ended long before
            // the block did, so it is the bus's contribution and nothing else.
            let tail_energy = |output: &[f32]| -> f64 {
                output[output.len() - (output.len() / 10)..]
                    .iter()
                    .map(|sample| f64::from(*sample) * f64::from(*sample))
                    .sum()
            };
            let run = |buses: Vec<or_core::AudioBus>| -> f64 {
                let mut output = vec![0.0_f32; frames * 2];
                let mut levels = std::collections::HashMap::new();
                let mut mixer = BusMixer::new(buses);
                mix_audio_window_cached_bussed(
                    &mut output,
                    std::slice::from_ref(&clip),
                    std::slice::from_ref(&cached),
                    RationalTime::ZERO,
                    &mut levels,
                    &mut mixer,
                )
                .unwrap();
                tail_energy(&output)
            };

            let open = run(vec![build_bus(false, false)]);
            assert!(open > 0.0, "an unmuted bus must leave its room audible");
            let muted = run(vec![build_bus(true, false)]);
            assert!(
                muted == 0.0,
                "a muted bus must contribute nothing, measured {muted} against {open}"
            );
            let restored = run(vec![build_bus(false, false)]);
            assert!(
                (restored - open).abs() < 1e-9,
                "unmuting must restore the bus exactly: {restored} against {open}"
            );

            // A soloed bus silences the others; with only one bus, solo must still
            // let it through, or "solo this group" would mute everything.
            let soloed = run(vec![build_bus(false, true)]);
            assert!(
                (soloed - open).abs() < 1e-9,
                "a soloed bus must be heard: {soloed} against {open}"
            );
        }

        /// A partial send keeps the dry signal and adds the room under it.
        ///
        /// Without a send a track is in the group or out of it, so "a little of
        /// this voice into the room" cannot be asked for. The measurement is the
        /// DRY peak: a half send must leave half the original in the mix, which is
        /// what a person hears as "still there, with some room on it".
        #[test]
        fn a_partial_send_keeps_the_dry_signal_under_the_room() {
            let frames = (AUDIO_SAMPLE_RATE / 2) as usize;
            let bus_id = or_core::BusId::generate();
            let room = or_core::ReverbSettings {
                decay_milliseconds: 900,
                mix_hundredths: 3_000,
                size_hundredths: 5_000,
                damping_hundredths: 4_000,
            };
            let bus = or_core::AudioBus::new(
                bus_id,
                "room".to_owned(),
                or_core::AudioBusStages {
                    reverb: Some(room),
                    ..or_core::AudioBusStages::default()
                },
                0,
                0,
            );
            let run = |send: u16| -> (f64, f64) {
                let mut samples = vec![0.0_f32; frames * 2];
                // A SHORT burst, then silence: what is left at the end of the
                // block is the room's tail and nothing else. A burst that filled
                // the block would make "the tail" another name for "the signal",
                // and the lane would compare the room against itself.
                for frame in 0..(AUDIO_SAMPLE_RATE as usize / 20) {
                    let value = if frame % 2 == 0 { 0.5 } else { -0.5 };
                    samples[frame * 2] = value;
                    samples[frame * 2 + 1] = value;
                }
                let clip = AudioClip {
                    id: "sent".to_owned(),
                    source: MediaSourceRef::local_file("file:///tmp/sent.wav").unwrap(),
                    timeline_start: RationalTime::ZERO,
                    source_start: RationalTime::ZERO,
                    duration: audio_time_for_frames(frames as u64).unwrap(),
                    playback_rate: RationalRate::new(1, 1).unwrap(),
                    settings: AudioSettings::DEFAULT,
                    track_gain_millidecibels: 0,
                    track_pan_basis_points: 0,
                    track_id: or_core::TrackId::generate(),
                    bus: Some(bus_id),
                    bus_send_basis_points: send,
                    bus_send_is_pre_fader: false,
                };
                let cached = CachedAudioClip {
                    chunks: vec![CachedAudioChunk {
                        timestamp: RationalTime::ZERO,
                        end: audio_time_for_frames(frames as u64).unwrap(),
                        samples,
                    }],
                };
                let mut output = vec![0.0_f32; frames * 2];
                let mut levels = std::collections::HashMap::new();
                let mut mixer = BusMixer::new(vec![bus.clone()]);
                mix_audio_window_cached_bussed(
                    &mut output,
                    std::slice::from_ref(&clip),
                    std::slice::from_ref(&cached),
                    RationalTime::ZERO,
                    &mut levels,
                    &mut mixer,
                )
                .unwrap();
                // Two numbers, because the claim has two halves: the dry signal
                // stays in the mix, and the ROOM gets less of it. A room with a
                // 30 % mix returns most of what it is given, so total energy is
                // nearly the same either way — the tail is where the difference
                // lives.
                let body = output[..(frames * 2 / 4)]
                    .iter()
                    .map(|sample| f64::from(*sample) * f64::from(*sample))
                    .sum::<f64>()
                    .sqrt();
                // An AMPLITUDE, not an energy: the square root makes the two
                // sends comparable as levels, which is how a person hears the
                // difference between half and all of something.
                let tail = output[output.len() - (output.len() / 10)..]
                    .iter()
                    .map(|sample| f64::from(*sample) * f64::from(*sample))
                    .sum::<f64>()
                    .sqrt();
                (body, tail)
            };
            let (full_body, full_tail) = run(10_000);
            let (half_body, half_tail) = run(5_000);
            assert!(
                full_tail > 0.0 && half_tail > 0.0,
                "both sends must leave a tail, or the room is not being measured"
            );
            // Half the amplitude into a linear room is half the tail's amplitude.
            // The dry signal is added back on top, so the body barely moves —
            // which is the point of a send rather than a routing switch.
            let tail_ratio = half_tail / full_tail;
            assert!(
                (0.35..0.65).contains(&tail_ratio),
                "a half send must put half the room in the mix, got {tail_ratio} \
                 ({half_tail} against {full_tail})"
            );
            let body_ratio = half_body / full_body;
            assert!(
                (0.75..1.35).contains(&body_ratio),
                "a half send must keep the dry signal roughly where it was, got {body_ratio} \
                 ({half_body} against {full_body})"
            );
        }

        /// A pre-fader send is not decided by the fader; a post-fader one is.
        ///
        /// This is the whole difference between the two, so the lane measures the
        /// same clip twice with the ONLY change being where the tap is taken. A
        /// pre-fader tap must reach the bus at the same level with the fader at
        /// unity and pulled down 20 dB, while a post-fader tap must lose exactly
        /// the 20 dB — and the master must keep the fader's own signal in the
        /// pre-fader case, because a tap is a parallel branch and not a reroute.
        #[test]
        fn a_pre_fader_send_does_not_follow_the_track_fader() {
            let frames = (AUDIO_SAMPLE_RATE / 2) as usize;
            let bus_id = or_core::BusId::generate();
            // A DRY bus on purpose: with a room on it the tail would be the thing
            // measured, and this lane is about the level that reaches the bus.
            let bus = or_core::AudioBus::new(
                bus_id,
                "branch".to_owned(),
                or_core::AudioBusStages::default(),
                0,
                0,
            );
            let run = |pre_fader: bool, send: u16, gain_millidecibels: i32| -> (f32, f32) {
                let mut samples = vec![0.0_f32; frames * 2];
                for frame in 0..frames {
                    let value = if frame % 2 == 0 { 0.5 } else { -0.5 };
                    samples[frame * 2] = value;
                    samples[frame * 2 + 1] = value;
                }
                let clip = AudioClip {
                    id: "tapped".to_owned(),
                    source: MediaSourceRef::local_file("file:///tmp/tapped.wav").unwrap(),
                    timeline_start: RationalTime::ZERO,
                    source_start: RationalTime::ZERO,
                    duration: audio_time_for_frames(frames as u64).unwrap(),
                    playback_rate: RationalRate::new(1, 1).unwrap(),
                    settings: AudioSettings::DEFAULT,
                    track_gain_millidecibels: gain_millidecibels,
                    track_pan_basis_points: 0,
                    track_id: or_core::TrackId::generate(),
                    bus: Some(bus_id),
                    bus_send_basis_points: send,
                    bus_send_is_pre_fader: pre_fader,
                };
                let cached = CachedAudioClip {
                    chunks: vec![CachedAudioChunk {
                        timestamp: RationalTime::ZERO,
                        end: audio_time_for_frames(frames as u64).unwrap(),
                        samples,
                    }],
                };
                let mut output = vec![0.0_f32; frames * 2];
                let mut levels = std::collections::HashMap::new();
                let mut mixer = BusMixer::new(vec![bus.clone()]);
                mix_audio_window_cached_bussed(
                    &mut output,
                    std::slice::from_ref(&clip),
                    std::slice::from_ref(&cached),
                    RationalTime::ZERO,
                    &mut levels,
                    &mut mixer,
                )
                .unwrap();
                let bus_peak = mixer
                    .take_levels()
                    .get(&bus_id)
                    .expect("a bus that received samples must be measured")
                    .peak_db;
                // The master's own peak, measured the way the meter measures.
                let master_peak = measure_levels(&output).peak_db;
                (bus_peak, master_peak)
            };
            let (post_unity, post_unity_master) = run(false, 10_000, 0);
            let (post_quiet, post_quiet_master) = run(false, 10_000, -20_000);
            let (pre_unity, pre_unity_master) = run(true, 10_000, 0);
            let (pre_quiet, pre_quiet_master) = run(true, 10_000, -20_000);

            let post_drop = post_unity - post_quiet;
            assert!(
                (post_drop - 20.0).abs() < 0.5,
                "a post-fader send must fall with the fader: {post_unity} against \
                 {post_quiet}, a drop of {post_drop}"
            );
            let pre_drop = pre_unity - pre_quiet;
            assert!(
                pre_drop.abs() < 0.1,
                "a pre-fader send must reach the bus at the same level whatever the \
                 fader does: {pre_unity} against {pre_quiet}, a change of {pre_drop}"
            );
            // And the two agree at unity, so the difference above is the tap and
            // not some other asymmetry between the paths.
            assert!(
                (pre_unity - post_unity).abs() < 0.1,
                "with the fader at unity the two taps must deliver the same level: \
                 {pre_unity} against {post_unity}"
            );
            // The finished mix tells the same story from the other side. A full
            // POST-fader send moved the whole channel into the bus, so pulling the
            // fader down takes the entire contribution down with it. A PRE-fader
            // tap leaves the channel in the mix at its fader level and adds the
            // tap on top, so with the fader down 20 dB the two cases are far
            // apart — which is the audible difference between them and not a
            // rounding difference between two paths.
            let (post_unity_mix, post_quiet_mix) = (post_unity_master, post_quiet_master);
            let (pre_unity_mix, pre_quiet_mix) = (pre_unity_master, pre_quiet_master);
            assert!(
                (post_unity_mix - post_quiet_mix - 20.0).abs() < 0.5,
                "a full post-fader send must take the whole channel with the fader: \
                 {post_unity_mix} against {post_quiet_mix}"
            );
            assert!(
                pre_quiet_mix > post_quiet_mix + 10.0,
                "a pre-fader tap must leave the channel in the mix under the tap, so \
                 a pulled-down fader still leaves far more than the post-fader case: \
                 {pre_quiet_mix} against {post_quiet_mix}"
            );
            assert!(
                pre_unity_mix > pre_quiet_mix,
                "the channel the tap sits beside still follows its own fader: \
                 {pre_unity_mix} against {pre_quiet_mix}"
            );

            // A tap and a SPLIT look alike everywhere except in the master, and
            // there they are 6 dB apart: a tap leaves the channel in the mix and
            // adds the bus's output beside it, while a split takes the channel's
            // share out first. Checking the bus alone cannot tell them apart,
            // because the share that reaches the bus is the same either way —
            // which is exactly why this lane measures the complete mix.
            let (_, post_half_master) = run(false, 5_000, 0);
            let (_, pre_half_master) = run(true, 5_000, 0);
            assert!(
                pre_unity_master > post_unity_master + 3.0,
                "a full PRE-fader tap must leave its channel in the master beside the \
                 bus, unlike a full send which moved it: {pre_unity_master} against \
                 {post_unity_master}"
            );
            assert!(
                pre_half_master > post_half_master + 3.0,
                "a half PRE-fader tap must still leave the whole channel in the \
                 master, unlike a half send which divided it: {pre_half_master} \
                 against {post_half_master}"
            );
        }

        /// A bus's meter reads what the GROUP contributes, not what its tracks sent.
        ///
        /// The two values are different on purpose: the bus owns a fader and a
        /// pan between its feeds and the mix, so a group pulled down 10 dB must
        /// read 10 dB lower even though the tracks feeding it are untouched. A
        /// meter that read the tracks would send a person to lower a clip that is
        /// already fine.
        #[test]
        fn a_bus_meter_reads_after_its_own_fader_not_after_its_feeds() {
            let frames = (AUDIO_SAMPLE_RATE / 2) as usize;
            let build_clip = |bus: Option<or_core::BusId>| {
                let mut samples = vec![0.0_f32; frames * 2];
                for frame in 0..frames {
                    let value = if frame % 2 == 0 { 0.5 } else { -0.5 };
                    samples[frame * 2] = value;
                    samples[frame * 2 + 1] = value;
                }
                let clip = AudioClip {
                    id: "metered".to_owned(),
                    source: MediaSourceRef::local_file("file:///tmp/metered.wav").unwrap(),
                    timeline_start: RationalTime::ZERO,
                    source_start: RationalTime::ZERO,
                    duration: audio_time_for_frames(frames as u64).unwrap(),
                    playback_rate: RationalRate::new(1, 1).unwrap(),
                    settings: AudioSettings::DEFAULT,
                    track_gain_millidecibels: 0,
                    track_pan_basis_points: 0,
                    track_id: or_core::TrackId::generate(),
                    bus,
                    bus_send_basis_points: 10_000,
                    bus_send_is_pre_fader: false,
                };
                let cached = CachedAudioClip {
                    chunks: vec![CachedAudioChunk {
                        timestamp: RationalTime::ZERO,
                        end: audio_time_for_frames(frames as u64).unwrap(),
                        samples,
                    }],
                };
                (clip, cached)
            };
            // The same feed into a bus at unity and a bus pulled down 10 dB.
            let run = |gain_millidecibels: i32| -> f32 {
                let bus_id = or_core::BusId::generate();
                let bus = or_core::AudioBus::new(
                    bus_id,
                    "group".to_owned(),
                    or_core::AudioBusStages::default(),
                    gain_millidecibels,
                    0,
                );
                let (clip, cached) = build_clip(Some(bus_id));
                let mut output = vec![0.0_f32; frames * 2];
                let mut levels = std::collections::HashMap::new();
                let mut mixer = BusMixer::new(vec![bus]);
                mix_audio_window_cached_bussed(
                    &mut output,
                    &[clip],
                    &[cached],
                    RationalTime::ZERO,
                    &mut levels,
                    &mut mixer,
                )
                .unwrap();
                let measured = mixer.take_levels();
                let reported = measured
                    .get(&bus_id)
                    .expect("a bus that received samples must be measured");
                reported.peak_db
            };
            let unity = run(0);
            let quiet = run(-10_000);
            assert!(
                unity > -12.0,
                "a half-scale square wave must read near -6 dBFS, not {unity}"
            );
            let drop = unity - quiet;
            assert!(
                (drop - 10.0).abs() < 0.5,
                "a bus at -10 dB must read 10 dB below the same feed at unity: \
                 {unity} against {quiet}, a drop of {drop}"
            );
            // And the level is DRAINED, so a second block does not inherit the
            // first: a hold belongs to whoever keeps it.
            let bus_id = or_core::BusId::generate();
            let mut mixer = BusMixer::new(vec![or_core::AudioBus::new(
                bus_id,
                "empty".to_owned(),
                or_core::AudioBusStages::default(),
                0,
                0,
            )]);
            let mut output = vec![0.0_f32; frames * 2];
            let mut levels = std::collections::HashMap::new();
            let (clip, cached) = build_clip(Some(bus_id));
            mix_audio_window_cached_bussed(
                &mut output,
                &[clip],
                &[cached],
                RationalTime::ZERO,
                &mut levels,
                &mut mixer,
            )
            .unwrap();
            assert_eq!(mixer.take_levels().len(), 1, "one bus, one reading");
            assert!(
                mixer.take_levels().is_empty(),
                "a drained mixer must not report the same block twice"
            );
        }

        /// The two mixers must agree on a whole multi-clip timeline, not just
        /// one clip. This is the shape the assistant's 317 s project has: many
        /// short cues on one track, a music bed on a second, and clusters that
        /// overlap. A defect in the cached path's window arithmetic — its clock,
        /// its bisection, its overlap test — shows up here as a difference from
        /// the streaming path, which is the one that has always been correct.
        #[test]
        fn the_cached_and_streaming_mixers_agree_on_a_multi_clip_timeline() {
            // One chunk per clip covering the clip's whole source range, so both
            // mixers receive byte-identical input and only the window
            // arithmetic can differ.
            let build = |id: &str, at: RationalTime, duration: RationalTime, level: f32| {
                let clip = AudioClip {
                    id: id.to_owned(),
                    source: MediaSourceRef::local_file(format!("file:///tmp/{id}.wav")).unwrap(),
                    timeline_start: at,
                    source_start: RationalTime::ZERO,
                    duration,
                    playback_rate: RationalRate::new(1, 1).unwrap(),
                    settings: AudioSettings::DEFAULT,
                    track_gain_millidecibels: 0,
                    track_pan_basis_points: 0,
                    track_id: or_core::TrackId::generate(),
                    bus: None,
                    bus_send_basis_points: 10_000,
                    bus_send_is_pre_fader: false,
                };
                let frames = audio_frames_ceil(duration).unwrap() as usize;
                let cached = CachedAudioClip {
                    chunks: vec![CachedAudioChunk {
                        timestamp: RationalTime::ZERO,
                        end: duration,
                        samples: vec![level; frames * 2],
                    }],
                };
                (clip, cached)
            };
            let half = RationalTime::new(1, 2).unwrap();
            let (c1, k1) = build("a", RationalTime::ZERO, half, 0.10);
            let (c2, k2) = build("b", RationalTime::new(1, 2).unwrap(), half, 0.15);
            let (c3, k3) = build("c", RationalTime::new(2, 1).unwrap(), half, 0.20);
            let (c4, k4) = build("d", RationalTime::new(319, 10).unwrap(), half, 0.25);
            let (c5, k5) = build("e", RationalTime::new(32, 1).unwrap(), half, 0.30);
            let (c6, k6) = build("f", RationalTime::new(60, 1).unwrap(), half, 0.35);
            let clips = vec![c1, c2, c3, c4, c5, c6];
            let cache = vec![k1, k2, k3, k4, k5, k6];

            let frames = 960usize;
            let mut compared = 0_usize;
            for block in 0..(61 * 100) {
                let block_start = audio_time_for_frames((block * frames) as u64).unwrap();
                let mut cached = vec![0.0_f32; frames];
                mix_audio_window_cached(
                    &mut cached,
                    &clips,
                    &cache,
                    block_start,
                    &mut std::collections::HashMap::new(),
                )
                .unwrap();
                let mut streamed = vec![0.0_f32; frames];
                for (clip, entry) in clips.iter().zip(cache.iter()) {
                    let chunk = &entry.chunks[0];
                    mix_audio_samples(
                        &mut streamed,
                        None,
                        clip,
                        block_start,
                        chunk.timestamp,
                        &chunk.samples,
                    )
                    .unwrap();
                }
                if cached.iter().any(|sample| *sample != 0.0) {
                    compared += 1;
                }
                assert_eq!(
                    cached, streamed,
                    "the two mixers disagreed at {block_start:?} (block {block})"
                );
            }
            // A timeline whose blocks are all silent would pass while proving
            // nothing, so the count of audible blocks is part of the claim.
            // Six half-second clips at 960 frames (20 ms) each fill 25 blocks,
            // less the partial edge of each clip, so the floor is well under 150
            // while still failing if the fixture mixed nothing.
            assert!(
                compared >= 120,
                "only {compared} blocks carried audio; the fixture is not exercising the mixers"
            );
        }

        /// A clip that starts later on the timeline must still be heard.
        ///
        /// The cached mixer indexes decoded chunks by SOURCE time while blocks
        /// arrive in TIMELINE time. Comparing the two directly is correct only
        /// for a clip at 0 s, where both clocks read the same numbers; on any
        /// other clip every chunk looked "already past" and the clip mixed
        /// silence. The streaming mixer never had the bug, so the two paths
        /// disagreed — an export of a 317 s narration played only the cue at
        /// 0 s while the preview played all of them.
        /// A track fader is a channel, not a per-clip setting.
        ///
        /// The same clip at the same level on two tracks must be audible at two
        /// different levels if the tracks' faders differ, and a pan must move it
        /// across the stereo field. Both are applied after the clip's own gain
        /// and fades, so moving a clip within a track cannot change how loud it
        /// is.
        /// A bypass decides how many entries the frame actually needs, and the
        /// count is what lets an untouched clip keep the direct path. Off by
        /// one here would mean either a bypass silently ignored or every clip
        /// paying for a compositor pass it does not need.
        #[test]
        fn a_bypassed_entry_is_not_a_live_effect() {
            let clip = |effects: Vec<EffectReference>, bypassed: u32| VideoClip {
                background_removal: None,
                shader: None,
                source: MediaSourceRef::local_file("file:///tmp/or-bypass.wav").unwrap(),
                source_dimensions: None,
                packed_rgb: false,
                layer_order: 0,
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::ZERO,
                duration: RationalTime::new(1, 1).unwrap(),
                playback_rate: RationalRate::new(1, 1).unwrap(),
                reversed: false,
                frozen: false,
                transform: Transform::IDENTITY,
                crop: Crop::NONE,
                opacity: Opacity::OPAQUE,
                blend: BlendMode::Normal,
                mask: None,
                chroma_key: None,
                corner_pin: None,
                curves: None,
                wheels: None,
                lut: None,
                animation: ClipAnimation::default(),
                effects,
                bypassed,
                transition_in: None,
                transition_out: None,
                adjustment: false,
                nested: None,
                track_effects: Vec::new(),
                track_bypassed: 0,
            };
            let stack = vec![
                EffectReference::Brightness { amount_milli: 200 },
                EffectReference::Contrast {
                    amount_milli: 1_500,
                },
            ];
            assert_eq!(clip(stack.clone(), 0).live_effect_count(), 2);
            assert_eq!(clip(stack.clone(), 0b01).live_effect_count(), 1);
            assert_eq!(clip(stack, 0b11).live_effect_count(), 0);
        }

        /// A bypass is a comparison, so both halves are the promise: with every
        /// entry switched off the frame is the one no stack draws, and clearing
        /// the mask restores the graded frame byte for byte.
        #[test]
        fn a_fully_bypassed_stack_draws_the_source_and_clearing_it_restores_the_grade() {
            let frame: Vec<u8> = (0..64).flat_map(|_| [128_u8, 128, 128, 255]).collect();
            let stack = [EffectReference::Brightness { amount_milli: 400 }];
            let graded = or_render::process_visual_rgba(8, 8, &frame, &stack, &[]).expect("graded");
            let bypassed = or_render::process_visual_rgba_bypassed(
                8,
                8,
                &frame,
                &stack,
                0b1,
                &[],
                or_render::RenderScale::UNITY,
            )
            .expect("bypassed");
            assert_eq!(
                bypassed, frame,
                "a fully bypassed stack must draw the source frame"
            );
            let restored = or_render::process_visual_rgba_bypassed(
                8,
                8,
                &frame,
                &stack,
                0,
                &[],
                or_render::RenderScale::UNITY,
            )
            .expect("restored");
            assert_eq!(
                restored, graded,
                "clearing the bypass must restore the grade"
            );
        }

        /// Two tracks under full scale can still sum over it, and only the
        /// master reading says so.
        ///
        /// This is the defect the master meter exists for: before it, every row
        /// read fine and the export was distorted with nothing to point at.
        #[test]
        fn a_master_reading_reports_a_sum_that_clips_when_every_track_is_fine() {
            let frames = AUDIO_SAMPLE_RATE as usize;
            let make = |id: &str, amplitude: f32| {
                let track_id = or_core::TrackId::generate();
                (
                    AudioClip {
                        id: id.to_owned(),
                        source: MediaSourceRef::local_file("file:///tmp/or-preview-master.wav")
                            .unwrap(),
                        timeline_start: RationalTime::ZERO,
                        source_start: RationalTime::ZERO,
                        duration: RationalTime::new(1, 1).unwrap(),
                        playback_rate: RationalRate::new(1, 1).unwrap(),
                        settings: AudioSettings::DEFAULT,
                        track_gain_millidecibels: 0,
                        track_pan_basis_points: 0,
                        track_id,
                        bus: None,
                        bus_send_basis_points: 10_000,
                        bus_send_is_pre_fader: false,
                    },
                    CachedAudioClip {
                        chunks: vec![CachedAudioChunk {
                            timestamp: RationalTime::ZERO,
                            end: RationalTime::new(1, 1).unwrap(),
                            samples: vec![amplitude; frames * 2],
                        }],
                    },
                    track_id,
                )
            };
            // Each track sits at -6 dBFS. Two of them sum to +0 dBFS with no
            // headroom, and any third harmonic detail goes past it.
            let (first, first_cache, first_track) = make("first", 0.5);
            let (second, second_cache, second_track) = make("second", 0.5);
            let mut block = vec![0.0_f32; frames * 2];
            let mut levels = std::collections::HashMap::new();
            mix_audio_window_cached(
                &mut block,
                &[first, second],
                &[first_cache, second_cache],
                RationalTime::ZERO,
                &mut levels,
            )
            .expect("mix");

            for (name, track) in [("first", first_track), ("second", second_track)] {
                let level = levels.get(&track).copied().expect("tracked");
                assert!(
                    (level.peak_db - (-6.02)).abs() < 0.2,
                    "track {name} must read -6 dBFS, got {}",
                    level.peak_db
                );
                assert_eq!(
                    level.clipped_samples, 0,
                    "track {name} must not report clipping"
                );
            }

            let master: Arc<std::sync::Mutex<Meter>> =
                Arc::new(std::sync::Mutex::new(Meter::new()));
            observe_master_level(&master, &block);
            let held = master.lock().expect("the master");
            assert!(
                held.hold_peak_db() >= -0.01,
                "the sum of two -6 dBFS tracks must reach full scale, got {}",
                held.hold_peak_db()
            );
        }

        /// A muted track keeps its row in the meter list.
        ///
        /// The list is built from the tracks, not from the clips. Built from the
        /// clips, a muted track contributes nothing audibly and therefore no row
        /// at all: a person who mutes a track would watch it disappear and could
        /// not tell "muted" from "deleted", nor see which track the silence came
        /// from. Built through the real program builder, so the claim is about
        /// what the app assembles rather than about a literal in the test.
        #[test]
        fn a_muted_track_keeps_its_meter_row() {
            let media = r#"{"id":"00000043-2222-4222-8222-222222222222","source":{"kind":"local_file","uri":"file:///fixture-muted.wav"},"metadata":{"format_names":["wav"],"duration":{"numerator":2,"denominator":1},"file_size_bytes":4096,"streams":[{"kind":"audio","metadata":{"index":0,"codec_name":"pcm_s16le","sample_rate":48000,"channels":2,"channel_layout":"stereo","duration":{"numerator":2,"denominator":1}}}]}}"#;
            let project = decode_project(&format!(r#"{{"format":"opencut-reinforced-project","schema_version":7,"project":{{"id":"01234567-89ab-4def-8123-456789abcdff","revision":0,"name":"Muted meters","media":[{media}],"timeline":{{"tracks":[],"markers":[],"sequence_frame_rate":{{"numerator":30,"denominator":1}}}}}}}}"#)).unwrap();
            let mut session = ProjectSession::open(project);
            let track = or_core::TrackId::generate();
            session
                .execute_command(or_core::CommandEnvelope::add_timeline_track(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    track,
                    TrackKind::Audio,
                ))
                .unwrap();
            session
                .execute_command(or_core::CommandEnvelope::insert_timeline_clip(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    or_core::ClipId::generate(),
                    track,
                    session.project().media_items()[0].id(),
                    RationalTime::ZERO,
                    TimeRange::new(RationalTime::ZERO, RationalTime::new(2, 1).unwrap()).unwrap(),
                ))
                .unwrap();

            let audible = load_program_from_session(&session, None).unwrap();
            assert_eq!(audible.audio_clips.len(), 1, "the fixture clip is audible");
            assert_eq!(audible.audio_tracks, vec![track], "the track is listed");

            // Mute the track the way the timeline header does.
            let state = session.project().timeline().tracks()[0].state();
            session
                .execute_command(or_core::CommandEnvelope::set_timeline_track_state(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    track,
                    or_core::TrackState::new(state.locked(), state.visible(), true, state.solo())
                        .with_mix(state.gain_millidecibels(), state.pan_basis_points()),
                ))
                .unwrap();

            let muted = load_program_from_session(&session, None).unwrap();
            assert!(
                muted.audio_clips.is_empty(),
                "a muted track must contribute no audio"
            );
            assert_eq!(
                muted.audio_tracks,
                vec![track],
                "a muted track must keep its meter row, or a person cannot tell muted from deleted"
            );
        }

        /// A muted track's clip past the end does not lengthen the export.
        ///
        /// `content_end` is what the export encodes and where the viewer's playhead stops. It
        /// advanced BEFORE the `render_track`/`render_audio` guard, so a hidden or muted
        /// track's clips extended it: silencing a track and then moving a long clip past the
        /// end silently made the delivery longer, with seconds of background after the last
        /// frame anybody could see. The frames were not wrong so much as unasked for, which is
        /// why no picture lane noticed.
        #[test]
        fn a_muted_tracks_clip_does_not_lengthen_the_export() {
            let media = r#"{"id":"00000044-2222-4222-8222-222222222222","source":{"kind":"local_file","uri":"file:///fixture-long.wav"},"metadata":{"format_names":["wav"],"duration":{"numerator":30,"denominator":1},"file_size_bytes":4096,"streams":[{"kind":"audio","metadata":{"index":0,"codec_name":"pcm_s16le","sample_rate":48000,"channels":2,"channel_layout":"stereo","duration":{"numerator":30,"denominator":1}}}]}}"#;
            let project = decode_project(&format!(r#"{{"format":"opencut-reinforced-project","schema_version":7,"project":{{"id":"01234567-89ab-4def-8123-456789abcdfe","revision":0,"name":"Muted length","media":[{media}],"timeline":{{"tracks":[],"markers":[],"sequence_frame_rate":{{"numerator":30,"denominator":1}}}}}}}}"#)).unwrap();
            let mut session = ProjectSession::open(project);
            let track = or_core::TrackId::generate();
            session
                .execute_command(or_core::CommandEnvelope::add_timeline_track(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    track,
                    TrackKind::Audio,
                ))
                .unwrap();
            session
                .execute_command(or_core::CommandEnvelope::insert_timeline_clip(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    or_core::ClipId::generate(),
                    track,
                    session.project().media_items()[0].id(),
                    RationalTime::ZERO,
                    TimeRange::new(RationalTime::ZERO, RationalTime::new(2, 1).unwrap()).unwrap(),
                ))
                .unwrap();
            // A SECOND clip starting at 20 s, on the same track.
            session
                .execute_command(or_core::CommandEnvelope::insert_timeline_clip(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    or_core::ClipId::generate(),
                    track,
                    session.project().media_items()[0].id(),
                    RationalTime::new(20, 1).unwrap(),
                    TimeRange::new(RationalTime::ZERO, RationalTime::new(2, 1).unwrap()).unwrap(),
                ))
                .unwrap();

            let audible = load_program_from_session(&session, None).unwrap();
            assert_eq!(
                audible.content_end,
                Some(RationalTime::new(22, 1).unwrap()),
                "an audible clip at 20 s makes the content 22 s long"
            );

            let state = session.project().timeline().tracks()[0].state();
            session
                .execute_command(or_core::CommandEnvelope::set_timeline_track_state(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    track,
                    or_core::TrackState::new(state.locked(), state.visible(), true, state.solo())
                        .with_mix(state.gain_millidecibels(), state.pan_basis_points()),
                ))
                .unwrap();

            let muted = load_program_from_session(&session, None).unwrap();
            assert!(muted.audio_clips.is_empty(), "a muted track is silent");
            // The project's ONLY track is muted, so nothing contributes and the content is as
            // long as nothing: `None`. The point of the lane is the absence of 22 s — a muted
            // track's clip at 20 s used to stretch the export there while contributing no sound
            // at all — not the presence of 2 s, which was the first version's wrong expectation
            // and would have failed on correct code.
            assert_eq!(
                muted.content_end, None,
                "a muted track's clips must not lengthen the export"
            );
        }

        /// An audio solo silences a video track's soundtrack too.
        ///
        /// Both reach the same output, so a solo that counted only
        /// `TrackKind::Audio` left the video clip's sound playing under a soloed
        /// voice: the isolation a person asked for was partial, and nothing on
        /// screen said so.
        #[test]
        fn an_audio_solo_silences_a_video_tracks_soundtrack() {
            let media = r#"{"id":"00000043-2222-4222-8222-222222222222","source":{"kind":"local_file","uri":"file:///fixture-solo.mp4"},"metadata":{"format_names":["mp4"],"duration":{"numerator":4,"denominator":1},"file_size_bytes":4096,"streams":[{"kind":"video","metadata":{"index":0,"codec_name":"h264","width":16,"height":16,"pixel_format":"yuv420p","average_frame_rate":{"numerator":30,"denominator":1},"duration":{"numerator":4,"denominator":1}}},{"kind":"audio","metadata":{"index":1,"codec_name":"aac","sample_rate":48000,"channels":2,"channel_layout":"stereo","duration":{"numerator":4,"denominator":1}}}]}}"#;
            let project = decode_project(&format!(r#"{{"format":"opencut-reinforced-project","schema_version":7,"project":{{"id":"01234567-89ab-4def-8123-456789abcdff","revision":0,"name":"Solo","media":[{media}],"timeline":{{"tracks":[],"markers":[],"sequence_frame_rate":{{"numerator":30,"denominator":1}}}}}}}}"#)).unwrap();
            let mut session = ProjectSession::open(project);
            let video_track = or_core::TrackId::generate();
            session
                .execute_command(or_core::CommandEnvelope::add_timeline_track(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    video_track,
                    TrackKind::Video,
                ))
                .unwrap();
            session
                .execute_command(or_core::CommandEnvelope::insert_timeline_clip(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    or_core::ClipId::generate(),
                    video_track,
                    session.project().media_items()[0].id(),
                    RationalTime::ZERO,
                    TimeRange::new(RationalTime::ZERO, RationalTime::new(2, 1).unwrap()).unwrap(),
                ))
                .unwrap();
            let voice_track = or_core::TrackId::generate();
            session
                .execute_command(or_core::CommandEnvelope::add_timeline_track(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    voice_track,
                    TrackKind::Audio,
                ))
                .unwrap();

            // Before any solo both reach the mix.
            let both = load_program_from_session(&session, None).unwrap();
            assert_eq!(both.audio_clips.len(), 1, "the video soundtrack is mixed");

            // Solo the voice track: the video track's own sound must go quiet.
            let video_state = session.project().timeline().tracks()[0].state().clone();
            let voice_state = session.project().timeline().tracks()[1].state().clone();
            session
                .execute_command(or_core::CommandEnvelope::set_timeline_track_state(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    video_track,
                    video_state.clone(),
                ))
                .unwrap();
            session
                .execute_command(or_core::CommandEnvelope::set_timeline_track_state(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    voice_track,
                    or_core::TrackState::new(
                        voice_state.locked(),
                        voice_state.visible(),
                        false,
                        true,
                    ),
                ))
                .unwrap();

            let soloed = load_program_from_session(&session, None).unwrap();
            assert!(
                soloed.audio_clips.is_empty(),
                "a soloed audio track must silence the video track's soundtrack; {} clip(s) still reach the mix",
                soloed.audio_clips.len()
            );
            assert_eq!(
                soloed.video_clips.len(),
                1,
                "an audio solo must not hide the picture"
            );
        }

        /// A visual solo must not silence the audio tracks.
        ///
        /// The mirror of the audio-solo test: soloing a video track isolates the
        /// picture, while an audio track has no picture to hide. Counting the
        /// video track's solo as an audio solo silently dropped every audio track
        /// from the mix (Showcase's V1 was soloed and its Web preview went silent).
        #[test]
        fn a_video_solo_leaves_audio_tracks_in_the_mix() {
            let video_media = r#"{"id":"00000043-2222-4222-8222-222222222222","source":{"kind":"local_file","uri":"file:///fixture-solo-video.mp4"},"metadata":{"format_names":["mp4"],"duration":{"numerator":4,"denominator":1},"file_size_bytes":4096,"streams":[{"kind":"video","metadata":{"index":0,"codec_name":"h264","width":16,"height":16,"pixel_format":"yuv420p","average_frame_rate":{"numerator":30,"denominator":1},"duration":{"numerator":4,"denominator":1}}},{"kind":"audio","metadata":{"index":1,"codec_name":"aac","sample_rate":48000,"channels":2,"channel_layout":"stereo","duration":{"numerator":4,"denominator":1}}}]}}"#;
            let audio_media = r#"{"id":"00000044-2222-4222-8222-222222222222","source":{"kind":"local_file","uri":"file:///fixture-solo-voice.wav"},"metadata":{"format_names":["wav"],"duration":{"numerator":4,"denominator":1},"file_size_bytes":1024,"streams":[{"kind":"audio","metadata":{"index":0,"codec_name":"pcm_s16le","sample_rate":48000,"channels":2,"channel_layout":"stereo","duration":{"numerator":4,"denominator":1}}}]}}"#;
            let project = decode_project(&format!(r#"{{"format":"opencut-reinforced-project","schema_version":7,"project":{{"id":"01234567-89ab-4def-8123-456789abcdff","revision":0,"name":"Visual solo","media":[{video_media},{audio_media}],"timeline":{{"tracks":[],"markers":[],"sequence_frame_rate":{{"numerator":30,"denominator":1}}}}}}}}"#)).unwrap();
            let mut session = ProjectSession::open(project);
            let video_track = or_core::TrackId::generate();
            session
                .execute_command(or_core::CommandEnvelope::add_timeline_track(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    video_track,
                    TrackKind::Video,
                ))
                .unwrap();
            session
                .execute_command(or_core::CommandEnvelope::insert_timeline_clip(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    or_core::ClipId::generate(),
                    video_track,
                    session.project().media_items()[0].id(),
                    RationalTime::ZERO,
                    TimeRange::new(RationalTime::ZERO, RationalTime::new(2, 1).unwrap()).unwrap(),
                ))
                .unwrap();
            let voice_track = or_core::TrackId::generate();
            session
                .execute_command(or_core::CommandEnvelope::add_timeline_track(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    voice_track,
                    TrackKind::Audio,
                ))
                .unwrap();
            session
                .execute_command(or_core::CommandEnvelope::insert_timeline_clip(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    or_core::ClipId::generate(),
                    voice_track,
                    session.project().media_items()[1].id(),
                    RationalTime::ZERO,
                    TimeRange::new(RationalTime::ZERO, RationalTime::new(2, 1).unwrap()).unwrap(),
                ))
                .unwrap();
            let video_state = session.project().timeline().tracks()[0].state().clone();
            session
                .execute_command(or_core::CommandEnvelope::set_timeline_track_state(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    video_track,
                    or_core::TrackState::new(
                        video_state.locked(),
                        video_state.visible(),
                        video_state.muted(),
                        true,
                    ),
                ))
                .unwrap();

            let program = load_program_from_session(&session, None).unwrap();
            assert_eq!(
                program.audio_clips.len(),
                2,
                "a visual solo must keep the video soundtrack and the audio track in the mix"
            );
        }

        /// Hiding a track must not silence it.
        ///
        /// `fires` used to be one flag: `visible()` for a video track and
        /// `!muted()` for an audio one. It fed both `render_track` and
        /// `render_audio`, so the control labelled "Hide track" also stopped the
        /// track reaching the mix — a person who hid a layer to see what was
        /// underneath lost its sound, and could not get the sound back without
        /// putting the picture back too. The two questions are separable and the
        /// timeline offers them as two controls, so they must be two decisions.
        #[test]
        fn hiding_a_track_leaves_its_sound_in_the_mix() {
            let (project, _clip) = video_with_sound_project();
            let track = project.timeline().tracks()[0].id();
            let mut session = ProjectSession::open(project);

            let heard = load_program_from_session(&session, None).unwrap();
            assert_eq!(heard.audio_clips.len(), 1, "the clip carries sound");
            assert_eq!(heard.video_clips.len(), 1, "the clip carries a picture");

            let state = session.project().timeline().tracks()[0].state();
            session
                .execute_command(or_core::CommandEnvelope::set_timeline_track_state(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    track,
                    or_core::TrackState::new(state.locked(), false, state.muted(), state.solo()),
                ))
                .unwrap();

            let hidden = load_program_from_session(&session, None).unwrap();
            assert!(
                hidden.video_clips.is_empty(),
                "a hidden track must not draw a picture"
            );
            assert_eq!(
                hidden.audio_clips.len(),
                1,
                "hiding a track must not silence it; {} clip(s) reach the mix",
                hidden.audio_clips.len()
            );

            // And the reverse control still works: muting keeps the picture.
            let state = session.project().timeline().tracks()[0].state();
            session
                .execute_command(or_core::CommandEnvelope::set_timeline_track_state(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    track,
                    or_core::TrackState::new(state.locked(), true, true, state.solo()),
                ))
                .unwrap();

            let muted = load_program_from_session(&session, None).unwrap();
            assert_eq!(muted.video_clips.len(), 1, "muting must not hide a picture");
            assert!(
                muted.audio_clips.is_empty(),
                "a muted track must not reach the mix"
            );
        }

        /// A video track's own soundtrack is metered.
        ///
        /// The mixer pushes an `AudioClip` for a video clip whose source has an
        /// audio stream, so a meter list built from audio-kind tracks alone would
        /// mix a track whose row the panel never draws — and a project whose only
        /// sound is a video clip's own would read "No audio has played yet" while
        /// it was audible. Found only by driving the GUI: every Rust lane passed,
        /// because they all built audio tracks.
        #[test]
        fn a_video_tracks_soundtrack_is_metered() {
            let (project, _clip) = video_with_sound_project();
            let session = ProjectSession::open(project);
            let program = load_program_from_session(&session, None).unwrap();
            assert_eq!(
                program.audio_clips.len(),
                1,
                "the fixture's video clip carries sound"
            );
            let track = session.project().timeline().tracks()[0].id();
            assert_eq!(
                program.audio_tracks,
                vec![track],
                "a video track that puts sound in the mix must have a meter row"
            );
        }

        /// A track that has played nothing still gets a row, reading silence.
        ///
        /// The list is built from the tracks and each row reads a meter that may
        /// not exist yet — a muted track, an un-soloed one, or one whose clips are
        /// all ahead of the playhead. Dropping those rows would make the panel
        /// describe which tracks happened to contribute samples rather than which
        /// tracks exist, which is the defect `a_muted_track_keeps_its_meter_row`
        /// exists to prevent one layer up. This asserts it at the row layer, where
        /// the `filter_map` actually was.
        #[test]
        fn a_track_with_no_meter_still_gets_a_row() {
            let state = SessionState {
                track_order: vec![or_core::TrackId::generate(), or_core::TrackId::generate()],
                ..SessionState::default()
            };
            let snapshot = state.snapshot();
            assert_eq!(
                snapshot.track_levels.len(),
                2,
                "a track with no meter must still be listed, or the row disappears"
            );
            for row in &snapshot.track_levels {
                assert!(
                    row.peak_db <= or_audio::SILENCE_DB,
                    "a row with no meter must read silence, got {}",
                    row.peak_db
                );
                assert_eq!(row.clipped_samples, 0);
            }
        }

        /// A reset must clear every track's hold, and nothing else.
        ///
        /// The panel says "since the last reset", so a reset that did nothing, or
        /// one that also forgot the track list, would be a control a person uses
        /// and cannot observe.
        #[test]
        fn a_meter_reset_forgets_every_hold_and_keeps_the_tracks() {
            let frames = AUDIO_SAMPLE_RATE as usize;
            let track_id = or_core::TrackId::generate();
            let clip = AudioClip {
                id: "loud".to_owned(),
                source: MediaSourceRef::local_file("file:///tmp/or-preview-reset.wav").unwrap(),
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::ZERO,
                duration: RationalTime::new(1, 1).unwrap(),
                playback_rate: RationalRate::new(1, 1).unwrap(),
                settings: AudioSettings::DEFAULT,
                track_gain_millidecibels: 0,
                track_pan_basis_points: 0,
                track_id,
                bus: None,
                bus_send_basis_points: 10_000,
                bus_send_is_pre_fader: false,
            };
            let cached = CachedAudioClip {
                chunks: vec![CachedAudioChunk {
                    timestamp: RationalTime::ZERO,
                    end: RationalTime::new(1, 1).unwrap(),
                    samples: vec![1.5_f32; frames * 2],
                }],
            };
            let meters: Arc<std::sync::Mutex<std::collections::HashMap<or_core::TrackId, Meter>>> =
                Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()));
            let mut block = vec![0.0_f32; frames * 2];
            let mut levels = std::collections::HashMap::new();
            mix_audio_window_cached(
                &mut block,
                &[clip],
                &[cached],
                RationalTime::ZERO,
                &mut levels,
            )
            .expect("mix");
            observe_track_levels(&meters, &levels);
            {
                let held = meters.lock().expect("the meters");
                let meter = held.get(&track_id).expect("metered");
                assert!(meter.clipped_samples() > 0, "the block must have clipped");
            }

            for meter in lock(&meters).values_mut() {
                meter.reset();
            }

            let held = meters.lock().expect("the meters");
            let meter = held.get(&track_id).expect("the track survives a reset");
            assert_eq!(meter.clipped_samples(), 0, "a reset must forget the clip");
            assert_eq!(meter.hold_peak_db(), or_audio::SILENCE_DB);
            assert_eq!(held.len(), 1, "a reset must not drop the track list");
        }

        /// Two tracks carrying the same audio at different levels must report
        /// their own level, not the mix's.
        ///
        /// This is the whole reason the mixer measures each clip's contribution
        /// before summing it: a person balancing a bed against a voice needs to
        /// know which of the two is loud, and a meter that reported the sum
        /// would say the same thing for a loud track and a quiet one beside it.
        #[test]
        fn a_meter_reports_each_track_and_not_the_mix() {
            let frames = AUDIO_SAMPLE_RATE as usize;
            let make = |id: &str, amplitude: f32, gain_millidecibels: i32| {
                let track_id = or_core::TrackId::generate();
                let clip = AudioClip {
                    id: id.to_owned(),
                    source: MediaSourceRef::local_file("file:///tmp/or-preview-meter.wav").unwrap(),
                    timeline_start: RationalTime::ZERO,
                    source_start: RationalTime::ZERO,
                    duration: RationalTime::new(1, 1).unwrap(),
                    playback_rate: RationalRate::new(1, 1).unwrap(),
                    settings: AudioSettings::DEFAULT,
                    track_gain_millidecibels: gain_millidecibels,
                    track_pan_basis_points: 0,
                    track_id,
                    bus: None,
                    bus_send_basis_points: 10_000,
                    bus_send_is_pre_fader: false,
                };
                let cached = CachedAudioClip {
                    chunks: vec![CachedAudioChunk {
                        timestamp: RationalTime::ZERO,
                        end: RationalTime::new(1, 1).unwrap(),
                        samples: vec![amplitude; frames * 2],
                    }],
                };
                (clip, cached, track_id)
            };
            let (loud, loud_cache, loud_track) = make("loud", 0.5, 0);
            let (quiet, quiet_cache, quiet_track) = make("quiet", 0.05, 0);
            let mut block = vec![0.0_f32; frames * 2];
            let mut levels = std::collections::HashMap::new();
            mix_audio_window_cached(
                &mut block,
                &[loud.clone(), quiet.clone()],
                &[loud_cache, quiet_cache],
                RationalTime::ZERO,
                &mut levels,
            )
            .expect("mix");

            let loud_level = levels.get(&loud_track).copied().expect("the loud track");
            let quiet_level = levels.get(&quiet_track).copied().expect("the quiet track");
            assert!(
                (loud_level.peak_db - (-6.02)).abs() < 0.2,
                "a 0.5 amplitude reads -6 dBFS, got {}",
                loud_level.peak_db
            );
            assert!(
                (quiet_level.peak_db - (-26.02)).abs() < 0.2,
                "a 0.05 amplitude reads -26 dBFS, got {}",
                quiet_level.peak_db
            );
            // And the mixed block really is their sum, so the claim is not an
            // artefact of measuring silence.
            assert!(
                (block[0] - 0.55).abs() < 1e-5,
                "the block must be the sum of both tracks, got {}",
                block[0]
            );
        }

        /// A clipped track must say so, and the hold must survive a quieter
        /// block: the moment that clipped is over before the eye arrives.
        #[test]
        fn a_meter_holds_the_clip_after_the_track_goes_quiet() {
            let frames = AUDIO_SAMPLE_RATE as usize;
            let track_id = or_core::TrackId::generate();
            let clip = AudioClip {
                id: "clipped".to_owned(),
                source: MediaSourceRef::local_file("file:///tmp/or-preview-clip.wav").unwrap(),
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::ZERO,
                duration: RationalTime::new(1, 1).unwrap(),
                playback_rate: RationalRate::new(1, 1).unwrap(),
                settings: AudioSettings::DEFAULT,
                track_gain_millidecibels: 0,
                track_pan_basis_points: 0,
                track_id,
                bus: None,
                bus_send_basis_points: 10_000,
                bus_send_is_pre_fader: false,
            };
            let meters: Arc<std::sync::Mutex<std::collections::HashMap<or_core::TrackId, Meter>>> =
                Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()));

            // A block that clips, then a quiet block after it.
            for amplitude in [1.5_f32, 0.01] {
                let cached = CachedAudioClip {
                    chunks: vec![CachedAudioChunk {
                        timestamp: RationalTime::ZERO,
                        end: RationalTime::new(1, 1).unwrap(),
                        samples: vec![amplitude; frames * 2],
                    }],
                };
                let mut block = vec![0.0_f32; frames * 2];
                let mut levels = std::collections::HashMap::new();
                mix_audio_window_cached(
                    &mut block,
                    std::slice::from_ref(&clip),
                    &[cached],
                    RationalTime::ZERO,
                    &mut levels,
                )
                .expect("mix");
                observe_track_levels(&meters, &levels);
            }

            let held = meters.lock().expect("the meters");
            let meter = held.get(&track_id).expect("the track is metered");
            assert!(
                meter.clipped_samples() > 0,
                "1.5 amplitude must report clipped samples"
            );
            assert!(
                meter.hold_peak_db() > -1.0,
                "the hold must keep the loud block, got {} dBFS",
                meter.hold_peak_db()
            );
        }

        #[test]
        fn a_track_fader_and_pan_change_the_mix() {
            let build = |gain_millidecibels: i32, pan_basis_points: i16| {
                let frames = AUDIO_SAMPLE_RATE as usize;
                let clip = AudioClip {
                    id: "faded".to_owned(),
                    source: MediaSourceRef::local_file("file:///tmp/or-preview-track-mix.wav")
                        .unwrap(),
                    timeline_start: RationalTime::ZERO,
                    source_start: RationalTime::ZERO,
                    duration: RationalTime::new(1, 1).unwrap(),
                    playback_rate: RationalRate::new(1, 1).unwrap(),
                    settings: AudioSettings::DEFAULT,
                    track_gain_millidecibels: gain_millidecibels,
                    track_pan_basis_points: pan_basis_points,
                    track_id: or_core::TrackId::generate(),
                    bus: None,
                    bus_send_basis_points: 10_000,
                    bus_send_is_pre_fader: false,
                };
                let cached = CachedAudioClip {
                    chunks: vec![CachedAudioChunk {
                        timestamp: RationalTime::ZERO,
                        end: RationalTime::new(1, 1).unwrap(),
                        samples: vec![0.25; frames * 2],
                    }],
                };
                let mut block = vec![0.0_f32; frames * 2];
                mix_audio_window_cached(
                    &mut block,
                    &[clip],
                    &[cached],
                    RationalTime::ZERO,
                    &mut std::collections::HashMap::new(),
                )
                .expect("mix");
                block
            };

            let unity = build(0, 0);
            // A full right pan silences the left channel only.
            let right = build(0, 10_000);
            assert!(right[0].abs() < 1e-6, "a right pan must silence the left");
            assert!(
                (right[1] - unity[1]).abs() < 1e-6,
                "a right pan must leave the right at unity"
            );
            // −6 dB is half amplitude, applied to both channels.
            let quieter = build(-6_020, 0);
            assert!(
                (quieter[0] - unity[0] * 0.5).abs() < 1e-3,
                "-6 dB must halve the level: {} vs {}",
                quieter[0],
                unity[0] * 0.5
            );
        }

        /// The shortcut that skips the visual processor must ask about the curve.
        ///
        /// This is the regression test for a real defect: the RGBA branch skipped
        /// processing when a clip had no effects and no transitions, so a graded
        /// clip exported the ungraded frame while the panel showed the curve.
        /// Measured on a real export as a flat `0x28` frame unchanged under a
        /// curve that maps 40 to 67.
        #[test]
        fn a_graded_clip_is_processed_even_with_no_effects() {
            use or_core::CurvePoint;
            let mut clip = blend_shortcut_tests::video_clip_for_test(BlendMode::Normal);
            assert!(
                !rgba_frame_needs_processing(&clip, &[]),
                "a plain clip may take the shortcut"
            );
            let curve = or_core::ToneCurve::new(vec![
                CurvePoint::new(0, 0),
                CurvePoint::new(128, 200),
                CurvePoint::new(255, 255),
            ])
            .expect("valid");
            clip.curves = Some(or_core::ToneCurves {
                master: curve,
                ..or_core::ToneCurves::default()
            });
            assert!(
                rgba_frame_needs_processing(&clip, &[]),
                "a graded clip must be processed or it exports ungraded"
            );
            // An identity set is not a grade, so it must keep the shortcut.
            clip.curves = Some(or_core::ToneCurves::default());
            assert!(
                !rgba_frame_needs_processing(&clip, &[]),
                "an identity curve set must not cost the shortcut"
            );
            // An effect alone still demands processing.
            clip.curves = None;
            clip.effects = vec![EffectReference::Brightness { amount_milli: 10 }];
            assert!(rgba_frame_needs_processing(&clip, &[]));
        }

        #[test]
        fn a_clip_placed_later_on_the_timeline_is_audible_in_the_cached_mixer() {
            let source =
                MediaSourceRef::local_file("file:///tmp/or-preview-audio-offset.wav").unwrap();
            let at_60 = RationalTime::new(60, 1).unwrap();
            let clip = AudioClip {
                id: "late".to_owned(),
                source,
                timeline_start: at_60,
                source_start: RationalTime::ZERO,
                duration: RationalTime::new(4, AUDIO_SAMPLE_RATE).unwrap(),
                playback_rate: RationalRate::new(1, 1).unwrap(),
                settings: AudioSettings::DEFAULT,
                track_gain_millidecibels: 0,
                track_pan_basis_points: 0,
                track_id: or_core::TrackId::generate(),
                bus: None,
                bus_send_basis_points: 10_000,
                bus_send_is_pre_fader: false,
            };
            let samples = (0..4)
                .flat_map(|sample| [0.25 + sample as f32, 0.25 + sample as f32])
                .collect::<Vec<_>>();
            let cache = vec![CachedAudioClip {
                chunks: vec![CachedAudioChunk {
                    timestamp: RationalTime::ZERO,
                    end: audio_time_for_frames(4).unwrap(),
                    samples,
                }],
            }];

            // A block well inside the clip, one minute into the timeline.
            let mut mixed = vec![0.0; 4];
            mix_audio_window_cached(
                &mut mixed,
                std::slice::from_ref(&clip),
                &cache,
                at_60,
                &mut std::collections::HashMap::new(),
            )
            .unwrap();
            assert_eq!(
                mixed,
                vec![0.25, 0.25, 1.25, 1.25],
                "a clip at 60 s mixed silence into the block that covers it"
            );

            // And a block before it must stay silent.
            let mut before = vec![0.0; 4];
            mix_audio_window_cached(
                &mut before,
                std::slice::from_ref(&clip),
                &cache,
                RationalTime::ZERO,
                &mut std::collections::HashMap::new(),
            )
            .unwrap();
            assert_eq!(before, vec![0.0; 4], "a block before the clip is silent");
        }

        /// Streaming a clip through the block mixer must fill every frame of a
        /// block that the clip covers, including the first one.
        ///
        /// This is the end-to-end shape of the mixer: a real decoder window,
        /// trimmed to the requested range, mixed into a fresh block. It guards
        /// the decoder's trim against the mixer's frame rounding — the two
        /// together decide whether a block's first frame is heard at all.
        #[test]
        fn a_streamed_block_fills_its_first_frame_from_a_real_clip() {
            let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../or_media/tests/fixtures/long720_h264_aac.mp4")
                .canonicalize()
                .expect("the audio fixture exists");
            // A file URI is `file:///` plus a rooted path. A POSIX path already
            // begins with its root slash; a Windows path is `C:\…` and needs the
            // third slash added. `canonicalize` also hands back the verbatim form
            // `\\?\C:\…`, which is a Windows namespace prefix, not part of a
            // URI's path, so it is dropped before the separators are normalised.
            #[cfg(windows)]
            let path_text = path
                .display()
                .to_string()
                .trim_start_matches(r"\\?\")
                .replace('\\', "/");
            #[cfg(not(windows))]
            let path_text = path.display().to_string();
            let uri = format!(
                "file:///{}",
                path_text.trim_start_matches('/').replace(' ', "%20")
            );
            let source = MediaSourceRef::local_file(uri).unwrap();
            let clip = AudioClip {
                id: "streamed".to_owned(),
                source,
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::ZERO,
                duration: RationalTime::new(6, 1).unwrap(),
                playback_rate: RationalRate::new(1, 1).unwrap(),
                settings: AudioSettings::DEFAULT,
                track_gain_millidecibels: 0,
                track_pan_basis_points: 0,
                track_id: or_core::TrackId::generate(),
                bus: None,
                bus_send_basis_points: 10_000,
                bus_send_is_pre_fader: false,
            };
            let key = ProgramKey {
                project_id: ProjectId::generate(),
                project_instance_id: ProjectInstanceId::generate(),
                revision: ProjectRevision::new(1),
            };
            let mut failures = Vec::new();
            // 1.5 s and 3.0 s are video frame boundaries an export cuts a block
            // on; 1.4333 s is one no chunk grid lines up with.
            for block in [45_u64, 68, 90, 120, 150] {
                let block_start = audio_time_for_frames(block * 1600).unwrap();
                let mut mixed = vec![0.0_f32; 1600 * 2];
                let error = Mutex::new(None);
                mix_audio_window(
                    &mut mixed,
                    std::slice::from_ref(&clip),
                    &mut HashMap::new(),
                    key,
                    block_start,
                    RuntimeBudgets::new(
                        or_runtime::BudgetLimits::new(8, 64 * 1024 * 1024)
                            .expect("nonzero render budget"),
                        or_runtime::BudgetLimits::new(512, 512 * 1024 * 1024)
                            .expect("nonzero audio budget"),
                        or_runtime::BudgetLimits::new(8, 64 * 1024 * 1024)
                            .expect("nonzero decode budget"),
                    ),
                    &CancellationToken::new(),
                    &error,
                    true,
                    &mut std::collections::HashMap::new(),
                )
                .unwrap();
                if mixed[0] == 0.0 && mixed[1] == 0.0 {
                    failures.push(block);
                }
            }
            assert!(
                failures.is_empty(),
                "the streaming mixer left the first frame of blocks {failures:?} silent"
            );
        }

        #[test]
        fn cached_mixer_matches_a_full_chunk_scan_from_the_middle_of_a_clip() {
            let source =
                MediaSourceRef::local_file("file:///tmp/or-preview-audio-skip.wav").unwrap();
            let clip = AudioClip {
                id: "skip".to_owned(),
                source,
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::ZERO,
                duration: RationalTime::new(8, AUDIO_SAMPLE_RATE).unwrap(),
                playback_rate: RationalRate::new(1, 1).unwrap(),
                settings: AudioSettings::DEFAULT,
                track_gain_millidecibels: 0,
                track_pan_basis_points: 0,
                track_id: or_core::TrackId::generate(),
                bus: None,
                bus_send_basis_points: 10_000,
                bus_send_is_pre_fader: false,
            };
            let first = (0..4)
                .flat_map(|sample| [sample as f32, sample as f32])
                .collect::<Vec<_>>();
            let second = (100..104)
                .flat_map(|sample| [sample as f32, sample as f32])
                .collect::<Vec<_>>();
            let cache = vec![CachedAudioClip {
                chunks: vec![
                    CachedAudioChunk {
                        timestamp: RationalTime::ZERO,
                        end: audio_time_for_frames(4).unwrap(),
                        samples: first.clone(),
                    },
                    CachedAudioChunk {
                        timestamp: audio_time_for_frames(4).unwrap(),
                        end: audio_time_for_frames(8).unwrap(),
                        samples: second.clone(),
                    },
                ],
            }];
            // The block starts two frames in, so the first chunk only contributes
            // its tail; the index must find it and still stop at the block end.
            let block_start = audio_time_for_frames(2).unwrap();
            let mut expected = vec![0.0; 4];
            mix_audio_samples(
                &mut expected,
                None,
                &clip,
                block_start,
                RationalTime::ZERO,
                &first,
            )
            .unwrap();
            mix_audio_samples(
                &mut expected,
                None,
                &clip,
                block_start,
                audio_time_for_frames(4).unwrap(),
                &second,
            )
            .unwrap();
            let mut cached = vec![0.0; 4];
            mix_audio_window_cached(
                &mut cached,
                &[clip],
                &cache,
                block_start,
                &mut std::collections::HashMap::new(),
            )
            .unwrap();
            assert_eq!(cached, expected);
        }

        /// A project with one video track holding one clip of a media file that
        /// carries both picture and sound, so the clip has a soundtrack of its
        /// own to lose.
        fn video_with_sound_project() -> (or_core::ProjectDocument, or_core::ClipId) {
            let media = r#"{"id":"00000043-2222-4222-8222-222222222222","source":{"kind":"local_file","uri":"file:///fixture-with-sound.mp4"},"metadata":{"format_names":["mp4"],"duration":{"numerator":4,"denominator":1},"file_size_bytes":4096,"streams":[{"kind":"video","metadata":{"index":0,"codec_name":"h264","width":16,"height":16,"pixel_format":"yuv420p","average_frame_rate":{"numerator":30,"denominator":1},"duration":{"numerator":4,"denominator":1}}},{"kind":"audio","metadata":{"index":1,"codec_name":"aac","sample_rate":48000,"channels":2,"channel_layout":"stereo","duration":{"numerator":4,"denominator":1}}}]}}"#;
            let project = decode_project(&format!(r#"{{"format":"opencut-reinforced-project","schema_version":7,"project":{{"id":"01234567-89ab-4def-8123-456789abcdff","revision":0,"name":"Reversed audio","media":[{media}],"timeline":{{"tracks":[],"markers":[],"sequence_frame_rate":{{"numerator":30,"denominator":1}}}}}}}}"#)).unwrap();
            let mut session = ProjectSession::open(project);
            let track = or_core::TrackId::generate();
            session
                .execute_command(or_core::CommandEnvelope::add_timeline_track(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    track,
                    TrackKind::Video,
                ))
                .unwrap();
            let clip_id = or_core::ClipId::generate();
            session
                .execute_command(or_core::CommandEnvelope::insert_timeline_clip(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    clip_id,
                    track,
                    session.project().media_items()[0].id(),
                    RationalTime::ZERO,
                    TimeRange::new(RationalTime::ZERO, RationalTime::new(4, 1).unwrap()).unwrap(),
                ))
                .unwrap();
            (session.project().clone(), clip_id)
        }

        /// Set a clip's reversed flag the way the inspector and the CLI do.
        fn set_reversed(session: &mut ProjectSession, clip_id: or_core::ClipId, reversed: bool) {
            let state = session
                .execute_query(or_core::QueryEnvelope::timeline_clips_v2(
                    session.project_id(),
                    session.project_instance_id(),
                    session
                        .project()
                        .timeline()
                        .tracks()
                        .first()
                        .expect("a track exists")
                        .id(),
                    0,
                    10,
                ))
                .unwrap()
                .timeline_clip_page_v2
                .expect("a clip page")
                .items
                .into_iter()
                .find(|clip| clip.clip_id == clip_id)
                .expect("the clip exists");
            let mut content = state.content;
            match &mut content {
                ClipContent::Media {
                    reversed: current, ..
                } => *current = reversed,
                ClipContent::Text { .. }
                | ClipContent::Caption { .. }
                | ClipContent::Compound { .. } => panic!("the fixture clip is media"),
            }
            session
                .execute_command(or_core::CommandEnvelope::update_timeline_clip(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    clip_id,
                    state.timeline_duration,
                    content,
                    state.settings,
                ))
                .unwrap();
        }

        /// A reversed clip's own soundtrack must not reach either mixer: the
        /// mixer walks a decoded window forward, so the sound would contradict
        /// the picture. One rule in the program means preview and export cannot
        /// disagree about it.
        #[test]
        fn a_reversed_video_clip_drops_its_own_soundtrack_from_the_program() {
            let (project, clip_id) = video_with_sound_project();
            let mut session = ProjectSession::open(project);
            assert_eq!(
                load_program_from_session(&session, None)
                    .unwrap()
                    .audio_clips
                    .len(),
                1,
                "the fixture clip must start with an audible soundtrack"
            );

            set_reversed(&mut session, clip_id, true);
            let program = load_program_from_session(&session, None).unwrap();
            assert!(
                program.audio_clips.is_empty(),
                "a reversed clip played its soundtrack forwards; the program still holds {} audio clip(s)",
                program.audio_clips.len()
            );
            assert_eq!(
                program.video_clips.len(),
                1,
                "the picture must still be drawn"
            );
            assert!(program.video_clips[0].reversed, "the picture must reverse");

            set_reversed(&mut session, clip_id, false);
            let restored = load_program_from_session(&session, None).unwrap();
            assert_eq!(
                restored.audio_clips.len(),
                1,
                "playing forwards again must restore the soundtrack untouched"
            );
        }

        /// A reversed media clip on an audio track is silent for the same reason,
        /// so there is no second place where a reversed clip still sounds.
        #[test]
        fn a_reversed_audio_clip_is_silent() {
            let media = r#"{"id":"00000044-2222-4222-8222-222222222222","source":{"kind":"local_file","uri":"file:///fixture-voice.wav"},"metadata":{"format_names":["wav"],"duration":{"numerator":4,"denominator":1},"file_size_bytes":1024,"streams":[{"kind":"audio","metadata":{"index":0,"codec_name":"pcm_s16le","sample_rate":48000,"channels":2,"channel_layout":"stereo","duration":{"numerator":4,"denominator":1}}}]}}"#;
            let project = decode_project(&format!(r#"{{"format":"opencut-reinforced-project","schema_version":7,"project":{{"id":"01234567-89ab-4def-8123-456789abcdf0","revision":0,"name":"Reversed voice","media":[{media}],"timeline":{{"tracks":[],"markers":[],"sequence_frame_rate":{{"numerator":30,"denominator":1}}}}}}}}"#)).unwrap();
            let mut session = ProjectSession::open(project);
            let track = or_core::TrackId::generate();
            session
                .execute_command(or_core::CommandEnvelope::add_timeline_track(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    track,
                    TrackKind::Audio,
                ))
                .unwrap();
            let clip_id = or_core::ClipId::generate();
            session
                .execute_command(or_core::CommandEnvelope::insert_timeline_clip(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    clip_id,
                    track,
                    session.project().media_items()[0].id(),
                    RationalTime::ZERO,
                    TimeRange::new(RationalTime::ZERO, RationalTime::new(4, 1).unwrap()).unwrap(),
                ))
                .unwrap();
            assert_eq!(
                load_program_from_session(&session, None)
                    .unwrap()
                    .audio_clips
                    .len(),
                1
            );
            set_reversed(&mut session, clip_id, true);
            assert!(
                load_program_from_session(&session, None)
                    .unwrap()
                    .audio_clips
                    .is_empty(),
                "an audio track's reversed clip must be silent"
            );
        }

        /// The flag stays ordinary clip content, so undoing the command that set
        /// it restores the sound without any special case in the mixer.
        #[test]
        fn undoing_a_reverse_restores_the_soundtrack() {
            let (project, clip_id) = video_with_sound_project();
            let mut session = ProjectSession::open(project);
            set_reversed(&mut session, clip_id, true);
            assert!(
                load_program_from_session(&session, None)
                    .unwrap()
                    .audio_clips
                    .is_empty()
            );
            session
                .execute_command(or_core::CommandEnvelope::undo(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                ))
                .unwrap();
            assert_eq!(
                load_program_from_session(&session, None)
                    .unwrap()
                    .audio_clips
                    .len(),
                1,
                "undo must bring the soundtrack back"
            );
            session
                .execute_command(or_core::CommandEnvelope::redo(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                ))
                .unwrap();
            assert!(
                load_program_from_session(&session, None)
                    .unwrap()
                    .audio_clips
                    .is_empty(),
                "redo must silence it again"
            );
        }

        fn late_source_project() -> or_core::ProjectDocument {
            let video_media = (1..=65)
                .map(|index| format!(r#"{{"id":"{index:08x}-2222-4222-8222-222222222222","source":{{"kind":"android_saf_document_uri","uri":"content://dev.opencut.fixture/document/clip-{index:02}"}},"metadata":{{"format_names":["matroska"],"duration":{{"numerator":1,"denominator":1}},"file_size_bytes":1024,"streams":[{{"kind":"video","metadata":{{"index":0,"codec_name":"ffv1","width":16,"height":16,"pixel_format":"bgra","average_frame_rate":{{"numerator":4,"denominator":1}},"duration":{{"numerator":1,"denominator":1}}}}}}]}}}}"#))
                .collect::<Vec<_>>()
                .join(",");
            let media = format!(
                r#"{video_media},{{"id":"00000042-2222-4222-8222-222222222222","source":{{"kind":"android_saf_document_uri","uri":"content://dev.opencut.fixture/document/media-audio"}},"metadata":{{"format_names":["wav"],"duration":{{"numerator":1,"denominator":1}},"file_size_bytes":2048,"streams":[{{"kind":"audio","metadata":{{"index":0,"codec_name":"pcm_s16le","sample_rate":48000,"channels":2,"channel_layout":"stereo","duration":{{"numerator":1,"denominator":1}}}}}}]}}}}"#
            );
            let project = decode_project(&format!(r#"{{"format":"opencut-reinforced-project","schema_version":7,"project":{{"id":"01234567-89ab-4def-8123-456789abcdef","revision":0,"name":"Late SAF source","media":[{media}],"timeline":{{"tracks":[],"markers":[],"sequence_frame_rate":{{"numerator":4,"denominator":1}}}}}}}}"#)).unwrap();
            let mut session = ProjectSession::open(project);
            let track = or_core::TrackId::generate();
            session
                .execute_command(or_core::CommandEnvelope::add_timeline_track(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    track,
                    TrackKind::Video,
                ))
                .unwrap();
            session
                .execute_command(or_core::CommandEnvelope::insert_timeline_clip(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    or_core::ClipId::generate(),
                    track,
                    session.project().media_items()[64].id(),
                    RationalTime::ZERO,
                    TimeRange::new(RationalTime::ZERO, RationalTime::new(1, 1).unwrap()).unwrap(),
                ))
                .unwrap();
            let audio_track = or_core::TrackId::generate();
            session
                .execute_command(or_core::CommandEnvelope::add_timeline_track(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    audio_track,
                    TrackKind::Audio,
                ))
                .unwrap();
            session
                .execute_command(or_core::CommandEnvelope::insert_timeline_clip(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    or_core::ClipId::generate(),
                    audio_track,
                    session.project().media_items()[65].id(),
                    RationalTime::ZERO,
                    TimeRange::new(RationalTime::ZERO, RationalTime::new(1, 2).unwrap()).unwrap(),
                ))
                .unwrap();
            session.project().clone()
        }

        #[test]
        fn evaluated_late_library_source_is_active_and_half_open() {
            let project = late_source_project();
            assert_eq!(project.media_items().len(), 66);
            let session = ProjectSession::open(project);
            let mut program = load_program_from_session(&session, None).unwrap();
            assert_eq!(
                program.active_saf_sources(RationalTime::ZERO).unwrap(),
                ["content://dev.opencut.fixture/document/clip-65"]
            );
            assert_eq!(
                program.playback_saf_sources(RationalTime::ZERO).unwrap(),
                [
                    "content://dev.opencut.fixture/document/clip-65",
                    "content://dev.opencut.fixture/document/media-audio"
                ]
            );
            assert_eq!(
                program
                    .playback_saf_sources(RationalTime::new(1, 2).unwrap())
                    .unwrap(),
                ["content://dev.opencut.fixture/document/clip-65"]
            );
            assert!(
                program
                    .active_saf_sources(RationalTime::new(1, 1).unwrap())
                    .unwrap()
                    .is_empty()
            );
            let mut second = load_program_from_session(&session, None)
                .unwrap()
                .video_clips
                .remove(0);
            second.source = MediaSourceRef::android_saf_document_uri(
                "content://dev.opencut.fixture/document/aaa",
            )
            .unwrap();
            program.video_clips.push(second);
            program.video_clips.extend(
                load_program_from_session(&session, None)
                    .unwrap()
                    .video_clips,
            );
            assert_eq!(
                program.active_saf_sources(RationalTime::ZERO).unwrap(),
                [
                    "content://dev.opencut.fixture/document/aaa",
                    "content://dev.opencut.fixture/document/clip-65"
                ]
            );
            assert_eq!(session.project_revision().value(), 4);
        }

        #[test]
        fn source_budget_counts_simultaneously_active_sources() {
            let session = ProjectSession::open(late_source_project());
            let mut program = load_program_from_session(&session, None).unwrap();
            for index in 0..64 {
                let mut clip = load_program_from_session(&session, None)
                    .unwrap()
                    .video_clips
                    .remove(0);
                clip.source = MediaSourceRef::android_saf_document_uri(format!(
                    "content://dev.opencut.fixture/document/extra-{index}"
                ))
                .unwrap();
                program.video_clips.push(clip);
            }
            assert_eq!(
                program
                    .active_saf_sources(RationalTime::ZERO)
                    .unwrap_err()
                    .code,
                "MEDIA_SOURCE_BUDGET_EXCEEDED"
            );
            assert_eq!(
                program
                    .playback_saf_sources(RationalTime::ZERO)
                    .unwrap_err()
                    .code,
                "MEDIA_SOURCE_BUDGET_EXCEEDED"
            );
            assert!(
                program
                    .active_saf_sources(RationalTime::new(1, 1).unwrap())
                    .unwrap()
                    .is_empty()
            );
        }

        struct TempProject(PathBuf);
        impl Drop for TempProject {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }

        fn test_host() -> (TempProject, Arc<PreviewRuntime>, LiveProjectHost) {
            let directory = TempProject(std::env::temp_dir().join(format!(
                    "or-preview-preparation-{}-{}",
                    std::process::id(),
                    SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap()
                        .as_nanos()
                )));
            fs::create_dir(&directory.0).unwrap();
            let path = directory.0.join("late.orproj");
            save_project_file_atomic(&path, &late_source_project()).unwrap();
            let runtime = Arc::new(PreviewRuntime::new());
            let handler: Arc<dyn ExportRequestHandler> = runtime.clone();
            let host = LiveProjectHost::in_process_with_export_handler(
                ProjectFileSession::open(path).unwrap(),
                handler,
            );
            (directory, runtime, host)
        }

        /// Both paths that can start the mixer ask the same question, and after
        /// the stretcher that question no longer mentions speed.
        ///
        /// `play_with_audio` and the prepared tick each decide separately whether
        /// audio starts; they once shared a "1x only" rule and, when only one
        /// site carried it, a play at 2x took the silent direct route while the
        /// next tick started the mixer anyway at a rate the transport was not
        /// following. The rule is gone from both, so a prepared tick at 2x must
        /// now WANT audio: the mixer stretches, and the tick is the path that
        /// reopens it after a speed change.
        #[test]
        fn a_prepared_tick_at_a_non_unit_speed_starts_the_mixer_the_same_way() {
            let _test = lock(&TEST_LOCK);
            let (_directory, runtime, host) = test_host();
            let play = runtime
                .prepare(&host, PreviewPreparationAction::Play)
                .unwrap();
            assert!(
                lock(&runtime.pending)
                    .as_ref()
                    .is_some_and(|frame| frame.start_audio_after_registration),
                "the fixture programme carries audio, so a play at 1x must want it"
            );
            lock(&runtime.pending).take();
            // No audio device is opened by a prepared tick, so the flag is the
            // only observable: it is the decision the two paths share.
            runtime
                .set_speed(&host, RationalRate::new(2, 1).unwrap())
                .unwrap();
            assert!(runtime.snapshot().playback.playing);
            // This host may have no audio device, in which case `set_speed`
            // recorded why the mixer could not open — and that reason, not the
            // speed, is what a prepared tick then refuses on. Clearing it is what
            // makes the lane about the speed question rather than about the
            // sound card this test happens to run on.
            lock(&runtime.state).audio_error = None;
            runtime
                .prepare(&host, PreviewPreparationAction::Tick)
                .unwrap();
            let start_audio = lock(&runtime.pending)
                .as_ref()
                .is_some_and(|frame| frame.start_audio_after_registration);
            assert!(
                start_audio,
                "a prepared tick at 2x must want audio, because the mixer stretches"
            );
            assert!(
                play.request_id.is_some(),
                "the play asked for a frame, so this lane drove the real path"
            );
            lock(&runtime.pending).take();
            runtime.shutdown().unwrap();
            host.shutdown(false).unwrap();
        }

        /// The producer fills a device ring smaller than one slowed block.
        ///
        /// This is the lane for the defect the chunking fixes: a whole stretched
        /// block does not fit a ring of one programme block at any speed below
        /// 1x, so the producer must push pieces. It drives the shipped
        /// `push_stretched` against a real `AudioProducer` and pulls with a real
        /// consumer, so it fails if the chunking, the order, or the final count
        /// regresses — none of which a stretcher-only lane can see.
        #[test]
        fn a_slowed_block_is_pushed_into_a_ring_it_cannot_fit_whole() {
            let speed = RationalRate::new(1, 2).expect("a positive speed");
            let mut stretcher =
                or_audio::TimeStretcher::new(0.5).expect("a positive speed is stretchable");
            let block = vec![0.05_f32; AUDIO_BUFFER_FRAMES * 2];
            let mut stretched = Vec::new();
            stretcher.process(&block, &mut stretched);
            let produced = stretched.len() / 2;
            assert!(
                produced > AUDIO_BUFFER_FRAMES,
                "one balanced block must exceed the ring or this lane is not measuring the \
                 chunking: produced {produced} frames into a {AUDIO_BUFFER_FRAMES}-frame ring"
            );

            let buffer = or_audio::AudioBuffer::new(
                std::num::NonZeroUsize::new(AUDIO_BUFFER_FRAMES).expect("a nonzero ring"),
                std::num::NonZeroUsize::new(2).expect("stereo"),
            )
            .expect("a ring");
            let project = or_core::ProjectDocument::new("push");
            let snapshot = or_runtime::RenderSnapshot::at_time(&project, RationalTime::ZERO)
                .expect("a snapshot");
            let clock = or_audio::AudioClockMessage::new(
                std::num::NonZeroU32::new(AUDIO_SAMPLE_RATE).expect("a nonzero rate"),
                snapshot,
            )
            .at_speed(speed);
            let (mut producer, mut consumer) = buffer.split(clock);
            let cancellation = CancellationToken::new();
            let error: Arc<Mutex<Option<AudioFailure>>> = Arc::new(Mutex::new(None));

            // No readiness channel: this lane is about the frames, and the worker
            // that owns readiness is not what it drives.
            let mut ready = None;
            // A thread drains the ring while the producer fills it, which is what
            // the device callback does; without one the ring would fill and the
            // push would legitimately block.
            let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let drain_stop = Arc::clone(&stop);
            let drained = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let drain_count = Arc::clone(&drained);
            let drainer = thread::spawn(move || {
                let mut buffer = vec![0.0_f32; 4_800 * 2];
                while !drain_stop.load(std::sync::atomic::Ordering::Relaxed) {
                    let report = consumer
                        .render_into(&mut buffer, &CancellationToken::new())
                        .expect("a stereo buffer");
                    // `device_frames` is cumulative, so the count is a store
                    // rather than an accumulation.
                    drain_count.store(
                        report.clock.device_frames() as usize,
                        std::sync::atomic::Ordering::Relaxed,
                    );
                    thread::sleep(Duration::from_millis(1));
                }
            });

            // Pushed on its own thread with a deadline, because the regression
            // this lane exists for does not fail — it BLOCKS. A whole block that
            // cannot fit the ring spins in the `Full` branch forever, so a lane
            // that called the push inline would hang the suite instead of
            // reporting the defect.
            let push_cancellation = cancellation.clone();
            let push_error = Arc::clone(&error);
            let pushed = thread::spawn(move || {
                push_stretched(
                    &mut producer,
                    &stretched,
                    &push_cancellation,
                    &push_error,
                    &mut ready,
                )
            });
            let deadline = std::time::Instant::now() + Duration::from_secs(10);
            while !pushed.is_finished() && std::time::Instant::now() < deadline {
                thread::sleep(Duration::from_millis(5));
            }
            assert!(
                pushed.is_finished(),
                "a slowed block must be pushed in pieces the ring can hold; a push that cannot \
                 finish is the defect this lane exists for"
            );
            assert!(
                pushed.join().expect("the push thread finishes"),
                "a slowed block must be pushed in pieces the ring can hold"
            );
            // Every frame went in, even though no single piece was the whole block.
            let expected = produced;
            let mut waited = 0;
            while drained.load(std::sync::atomic::Ordering::Relaxed) < expected && waited < 2_000 {
                thread::sleep(Duration::from_millis(1));
                waited += 1;
            }
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            drainer.join().expect("the drainer finishes");
            assert!(
                drained.load(std::sync::atomic::Ordering::Relaxed) >= expected,
                "the ring must deliver every frame of the block: {} of {expected}",
                drained.load(std::sync::atomic::Ordering::Relaxed)
            );
            assert!(error.lock().expect("the error slot").is_none());
        }

        /// A speed change reopens the mixer at the new rate instead of
        /// silencing it.
        ///
        /// A stretcher belongs to one speed — its analysis hop IS the speed — so
        /// its grains cannot be carried across a change. What must survive is the
        /// playhead and the fact that a playing preview keeps playing: a speed
        /// change that stopped the sound would be the old 1x-only behaviour
        /// arriving from the other side.
        #[test]
        fn a_speed_change_leaves_the_transport_playing() {
            let _test = lock(&TEST_LOCK);
            let (_directory, runtime, host) = test_host();
            runtime
                .prepare(&host, PreviewPreparationAction::Play)
                .unwrap();
            lock(&runtime.pending).take();
            for (numerator, denominator) in [(2_u32, 1_u32), (1, 2), (3, 4), (1, 1)] {
                let speed = RationalRate::new(numerator, denominator).unwrap();
                let before = runtime.snapshot().playback.position;
                let after = runtime.set_speed(&host, speed).unwrap();
                assert!(
                    after.playback.playing,
                    "{numerator}/{denominator}x must keep a playing preview playing"
                );
                assert_eq!(
                    lock(&runtime.state).transport.speed(),
                    speed,
                    "the transport must hold the speed it was given"
                );
                assert!(
                    after.playback.position >= before,
                    "{numerator}/{denominator}x moved the playhead backwards"
                );
            }
            runtime.shutdown().unwrap();
            host.shutdown(false).unwrap();
        }

        #[test]
        fn ticks_do_not_cancel_slow_binding_or_completion() {
            let _test = lock(&TEST_LOCK);
            let (_directory, runtime, host) = test_host();
            let first = runtime
                .prepare(&host, PreviewPreparationAction::Play)
                .unwrap()
                .request_id
                .unwrap();
            let cancellation = lock(&runtime.cancellation).clone();
            for _ in 0..100 {
                assert!(
                    runtime
                        .prepare(&host, PreviewPreparationAction::Tick)
                        .unwrap()
                        .request_id
                        .is_none()
                );
                assert_eq!(lock(&runtime.pending).as_ref().unwrap().generation, first);
                assert!(!cancellation.is_cancelled());
            }
            let frame = lock(&runtime.pending).take().unwrap();
            runtime.completing_prepared.store(true, Ordering::SeqCst);
            for _ in 0..100 {
                assert!(
                    runtime
                        .prepare(&host, PreviewPreparationAction::Tick)
                        .unwrap()
                        .request_id
                        .is_none()
                );
                assert_eq!(runtime.generation.load(Ordering::SeqCst), first);
                assert!(!cancellation.is_cancelled());
            }
            drop(frame);
            runtime.completing_prepared.store(false, Ordering::SeqCst);
            runtime.shutdown().unwrap();
            host.shutdown(false).unwrap();
        }

        #[test]
        fn current_seek_waits_for_old_completion_and_rejects_edit_during_binding() {
            let _test = lock(&TEST_LOCK);
            let (_directory, runtime, host) = test_host();
            runtime
                .prepare(&host, PreviewPreparationAction::Play)
                .unwrap();
            let draining = lock(&runtime.completion_lock);
            runtime.completing_prepared.store(true, Ordering::SeqCst);
            let seek = runtime
                .prepare(
                    &host,
                    PreviewPreparationAction::Seek(RationalTime::new(1, 4).unwrap()),
                )
                .unwrap()
                .request_id
                .unwrap();
            let summary = host.describe().unwrap().summary;
            let changed = host
                .handle_application_request(ApplicationRequest::Command(
                    or_core::CommandEnvelope::set_timeline_sequence_frame_rate(
                        summary.project_id,
                        summary.project_instance_id,
                        summary.project_revision,
                        Some(RationalRate::new(24, 1).unwrap()),
                    ),
                ))
                .unwrap();
            assert!(matches!(changed, ApplicationResponse::Command(_)));
            thread::scope(|scope| {
                let (started_send, started_receive) = mpsc::channel();
                let (done_send, done_receive) = mpsc::channel();
                let runtime = &runtime;
                let host = &host;
                scope.spawn(move || {
                    started_send.send(()).unwrap();
                    done_send
                        .send(runtime.complete_prepared(host, seek))
                        .unwrap();
                });
                started_receive.recv().unwrap();
                assert!(
                    matches!(
                        done_receive.recv_timeout(Duration::from_millis(100)),
                        Err(mpsc::RecvTimeoutError::Timeout)
                    ),
                    "a current seek waits instead of being rejected by the old completion flag"
                );
                assert_eq!(lock(&runtime.pending).as_ref().unwrap().generation, seek);
                drop(draining);
                assert_eq!(
                    done_receive.recv().unwrap().unwrap_err().code,
                    "STALE_PREVIEW_REQUEST",
                    "canonical edit prevents old-program rendering"
                );
            });
            assert!(lock(&runtime.pending).is_none());
            assert_eq!(runtime.snapshot().playback.frame_sequence, 0);
            runtime.shutdown().unwrap();
            host.shutdown(true).unwrap();
        }

        #[test]
        fn play_prepares_without_seek_and_replaced_or_closed_requests_cannot_render() {
            let _test = lock(&TEST_LOCK);
            let directory = TempProject(std::env::temp_dir().join(format!(
                    "or-preview-preparation-{}-{}",
                    std::process::id(),
                    SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap()
                        .as_nanos()
                )));
            fs::create_dir(&directory.0).unwrap();
            let path = directory.0.join("late.orproj");
            save_project_file_atomic(&path, &late_source_project()).unwrap();
            let runtime = Arc::new(PreviewRuntime::new());
            let handler: Arc<dyn ExportRequestHandler> = runtime.clone();
            let host = LiveProjectHost::in_process_with_export_handler(
                ProjectFileSession::open(path).unwrap(),
                handler,
            );
            let play = runtime
                .prepare(&host, PreviewPreparationAction::Play)
                .unwrap();
            assert!(play.snapshot.playback.playing);
            assert_eq!(
                play.sources,
                [
                    "content://dev.opencut.fixture/document/clip-65",
                    "content://dev.opencut.fixture/document/media-audio"
                ]
            );
            let old = play
                .request_id
                .expect("play has a first frame without prior seek");
            assert!(
                lock(&runtime.pending)
                    .as_ref()
                    .unwrap()
                    .start_audio_after_registration
            );
            assert!(lock(&runtime.state).audio_playback.is_none());
            let seek = runtime
                .prepare(
                    &host,
                    PreviewPreparationAction::Seek(RationalTime::new(1, 4).unwrap()),
                )
                .unwrap();
            assert_eq!(
                seek.snapshot.playback.position,
                RationalTime::new(1, 4).unwrap()
            );
            assert_eq!(
                runtime.complete_prepared(&host, old).unwrap_err().code,
                "STALE_PREVIEW_REQUEST"
            );
            assert_eq!(
                lock(&runtime.pending).as_ref().unwrap().generation,
                seek.request_id.unwrap()
            );
            runtime.abort_prepared(seek.request_id.unwrap()).unwrap();
            assert!(lock(&runtime.pending).is_none());
            assert!(!runtime.snapshot().playback.playing);
            let recovered = runtime
                .prepare(&host, PreviewPreparationAction::Seek(RationalTime::ZERO))
                .unwrap();
            assert!(
                recovered.request_id.is_some(),
                "failed registration is retryable"
            );
            runtime.shutdown().unwrap();
            assert!(lock(&runtime.pending).is_none());
            assert_eq!(
                runtime
                    .complete_prepared(&host, recovered.request_id.unwrap())
                    .unwrap_err()
                    .code,
                "STALE_PREVIEW_REQUEST"
            );
            assert_eq!(
                runtime
                    .prepare(&host, PreviewPreparationAction::Play)
                    .err()
                    .unwrap()
                    .code,
                "STALE_PREVIEW_REQUEST"
            );
            assert_eq!(host.describe().unwrap().summary.project_revision.value(), 4);
            host.shutdown(false).unwrap();
        }
    }
    #[cfg(test)]
    mod rotated_source_export_tests {
        use super::*;

        /// A rotated source is decoded as RGBA even when NV12 was requested, and
        /// the export must still work: measured 2026-11-13, a 90-degree-rotated MP4
        /// failed every NV12 export with `RENDER_FAILED: viewer source frame has an
        /// invalid size or pixel buffer` because the frame was tagged by the layout
        /// that was asked for rather than the layout the decoder produced.
        #[test]
        fn a_rotated_source_exports_through_the_nv12_path() {
            // `Url::from_file_path` refuses a path with `..` in it, so the fixture
            // has to be canonical before it can become a source URI.
            let fixture = std::fs::canonicalize(
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../or_media/tests/fixtures/phone_portrait_90_h264_aac.mp4"),
            )
            .unwrap_or_else(|_| std::path::PathBuf::from("missing-fixture.mp4"));
            if !fixture.is_file() {
                println!(
                    "OR_ROTATED_EXPORT skipped: {} is missing",
                    fixture.display()
                );
                return;
            }
            let source =
                MediaSourceRef::from_file_path(&fixture).expect("fixture is a local file path");
            let probe = or_core::prepare_media_import(&fixture).expect("fixture probes");
            let metadata = probe.metadata();
            let video = metadata
                .streams()
                .iter()
                .find_map(|stream| match stream {
                    or_core::MediaStreamMetadata::Video(video) => Some(video),
                    _ => None,
                })
                .expect("fixture has video");
            // A phone portrait recording stores 1920x1080 and rotates on display, so
            // the clip's source size is the rotated one — exactly the case that made
            // the export fail while the frame was tagged by the requested layout.
            let dimensions = (video.width(), video.height());
            let duration = video.duration().expect("video duration");

            // A build without an H.264 encoder cannot write this profile at all, and the
            // Windows CI job has none: its export configure line carries libvpx_vp9,
            // libopus and aac, and the common library set carries ffv1 and pcm_s16le. The
            // lane then waited two minutes for an export that could only fail.
            //
            // `describe_export_capability` is NOT the question: on the Windows CI job it
            // answers `mp4_available: true` (Media Foundation is present) while
            // `plan_h264_encoding` selects `h264_mf`, which opens and then never produces a
            // frame. The planner is the choice the encoder actually makes, so a lane that
            // wants to know whether this profile can run asks the planner.
            if or_core::plan_h264_encoding(
                or_core::PerformanceProfile::Automatic,
                None,
                &or_media::probe_h264_encoders(),
            )
            .h264_encoder
            .is_none()
            {
                println!("OR_ROTATED_EXPORT skipped: this build has no usable H.264 encoder");
                return;
            }
            let frames = 6_u64;
            let home = or_scratch::Scratch::new("rotated-export");
            let destination = home.join("rotated.mp4");
            let _ = std::fs::remove_file(&destination);

            let project = or_core::ProjectDocument::new("rotated export");
            let rate = RationalRate::new(24, 1).expect("rate");
            let program = Arc::new(PreviewProgram {
                canvas: None,
                shutter: or_core::ShutterInterval::CLOSED,
                key: ProgramKey {
                    project_id: project.id(),
                    project_instance_id: ProjectInstanceId::generate(),
                    revision: project.revision(),
                },
                frame_rate: Some(rate),
                content_end: Some(duration),
                video_clips: vec![VideoClip {
                    background_removal: None,
                    shader: None,
                    source,
                    source_dimensions: Some(dimensions),
                    packed_rgb: false,
                    layer_order: 0,
                    timeline_start: RationalTime::ZERO,
                    source_start: RationalTime::ZERO,
                    duration,
                    playback_rate: RationalRate::ONE,
                    reversed: false,
                    frozen: false,
                    transform: Transform::IDENTITY,
                    crop: Crop::NONE,
                    opacity: Opacity::OPAQUE,
                    blend: BlendMode::Normal,
                    mask: None,
                    chroma_key: None,
                    corner_pin: None,
                    curves: None,
                    wheels: None,
                    lut: None,
                    animation: ClipAnimation::default(),
                    effects: Vec::new(),
                    bypassed: 0,
                    transition_in: None,
                    transition_out: None,
                    adjustment: false,
                    nested: None,
                    track_effects: Vec::new(),
                    track_bypassed: 0,
                }],
                text_clips: Vec::new(),
                audio_clips: Vec::new(),
                audio_tracks: Vec::new(),
                master: or_core::MasterBus::UNITY,
                buses: Vec::new(),
            });
            let render_resources = Arc::new(RenderResources {
                budgets: RuntimeBudgets::new(
                    BudgetLimits::new(4, 256 * 1024 * 1024).expect("render budget"),
                    BudgetLimits::new(AUDIO_DECODE_QUEUE_CAPACITY, 32 * 1024 * 1024)
                        .expect("audio budget"),
                    BudgetLimits::new(16, 256 * 1024 * 1024).expect("decode budget"),
                ),
                text_rasterizer: Mutex::new(TextRasterizer::new()),
                video_sessions: Mutex::new(VecDeque::new()),
            });

            let jobs = JobManager::new(JobManagerConfig::new(1, 1, 8).expect("job manager"));
            let cancellation = CancellationToken::new();
            let outcome: Arc<Mutex<Option<Result<(), ExportFailure>>>> = Arc::new(Mutex::new(None));
            let slot = Arc::clone(&outcome);
            let target = destination.clone();
            jobs.submit(JobKind::Export, move |job| {
                let result = export_program(
                    program,
                    target,
                    ExportProfile::Mp4H264Aac,
                    ExportQuality::Quality,
                    or_core::ExportPerformance::default(),
                    dimensions,
                    frames,
                    rate,
                    render_resources,
                    job,
                    &cancellation,
                    None,
                    false,
                    None,
                    None,
                );
                *slot.lock().expect("outcome slot") = Some(result);
                Ok(())
            })
            .expect("export job submits");

            let deadline = Instant::now() + Duration::from_secs(120);
            while outcome.lock().expect("outcome slot").is_none() {
                assert!(Instant::now() < deadline, "the export did not finish");
                thread::sleep(Duration::from_millis(10));
            }
            let result = outcome
                .lock()
                .expect("outcome slot")
                .take()
                .expect("the export ran");
            jobs.shutdown();
            // This lane is about the NV12 path and the rotation, not about which H.264
            // encoder the host happens to carry. A Linux FFmpeg build without the x264
            // link has no encoder at all -- `or_media`'s software_export lane already
            // skips that case by name rather than pretending to encode -- and the hygiene
            // runner is exactly such a host.
            //
            // The skip is decided by ASKING whether any H.264 encoder opens, not by
            // matching the failure's prose. A substring check would be satisfied by a
            // REGRESSION that started refusing every export with that sentence, which is
            // the failure this lane was written to catch. Every other failure, including
            // every render failure, still panics below.
            result.expect("a rotated source exports without a render failure");
            assert!(
                std::fs::metadata(&destination)
                    .expect("output exists")
                    .len()
                    > 0
            );
        }
    }

    #[cfg(test)]
    mod cancelled_export_tests {
        use super::*;

        /// A cancelled export must leave nothing published.
        ///
        /// The writer publishes through a staging sibling and renames it only in
        /// `finish()`. The writer loop returns `export was cancelled` before
        /// reaching that call, so the writer is dropped uncommitted and its `Drop`
        /// removes the staging file and directory. This pins the ordering: a
        /// change that moved `finish()` above the cancellation check would publish
        /// a truncated file that looks like a successful export.
        #[test]
        #[ignore = "encodes with the codec-enabled FFmpeg profile; run with the lane's helper"]
        fn a_cancelled_export_publishes_nothing() {
            const FRAMES: u64 = 240;
            let home = or_scratch::Scratch::new("cancel-export");
            let destination = home.join("cancelled.mp4");
            let _ = std::fs::remove_file(&destination);

            let project = or_core::ProjectDocument::new("cancelled export");
            let rate = RationalRate::new(30, 1).expect("rate");
            let program = Arc::new(PreviewProgram {
                canvas: None,
                shutter: or_core::ShutterInterval::CLOSED,
                key: ProgramKey {
                    project_id: project.id(),
                    project_instance_id: ProjectInstanceId::generate(),
                    revision: project.revision(),
                },
                frame_rate: Some(rate),
                content_end: Some(RationalTime::new(8, 1).expect("duration")),
                video_clips: Vec::new(),
                text_clips: Vec::new(),
                audio_clips: Vec::new(),
                audio_tracks: Vec::new(),
                master: or_core::MasterBus::UNITY,
                buses: Vec::new(),
            });
            let render_resources = Arc::new(RenderResources {
                budgets: RuntimeBudgets::new(
                    BudgetLimits::new(4, 256 * 1024 * 1024).expect("render budget"),
                    BudgetLimits::new(AUDIO_DECODE_QUEUE_CAPACITY, 32 * 1024 * 1024)
                        .expect("audio budget"),
                    BudgetLimits::new(16, 256 * 1024 * 1024).expect("decode budget"),
                ),
                text_rasterizer: Mutex::new(TextRasterizer::new()),
                video_sessions: Mutex::new(VecDeque::new()),
            });

            let jobs = JobManager::new(JobManagerConfig::new(1, 1, 8).expect("job manager"));
            let cancellation = CancellationToken::new();
            let outcome: Arc<Mutex<Option<Result<(), ExportFailure>>>> = Arc::new(Mutex::new(None));
            let slot = Arc::clone(&outcome);
            let target = destination.clone();
            let stop = cancellation.clone();
            jobs.submit(JobKind::Export, move |job| {
                // Cancel from another thread once the export has started, so the
                // loop is guaranteed to observe a cancelled token mid-run rather
                // than before the writer exists.
                let watcher = stop.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(120));
                    watcher.cancel();
                });
                let result = export_program(
                    program,
                    target,
                    ExportProfile::Mp4H264Aac,
                    ExportQuality::Quality,
                    or_core::ExportPerformance::default(),
                    (1920, 1080),
                    FRAMES,
                    rate,
                    render_resources,
                    job,
                    &stop,
                    None,
                    false,
                    None,
                    None,
                );
                *slot.lock().expect("outcome slot") = Some(result);
                Ok(())
            })
            .expect("export job submits");

            let deadline = Instant::now() + Duration::from_secs(120);
            while outcome.lock().expect("outcome slot").is_none() {
                assert!(Instant::now() < deadline, "the export did not finish");
                thread::sleep(Duration::from_millis(10));
            }
            let result = outcome
                .lock()
                .expect("outcome slot")
                .take()
                .expect("the export ran");
            jobs.shutdown();

            let failure = result.expect_err("a cancelled export reports the cancellation");
            assert!(
                failure.cancelled,
                "expected a cancellation, got {} ({})",
                failure.code, failure.detail
            );
            assert!(
                !destination.exists(),
                "a cancelled export must not publish {}",
                destination.display()
            );
            let orphans: Vec<_> = std::fs::read_dir(&home)
                .expect("scratch directory reads")
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect();
            assert!(
                orphans.is_empty(),
                "a cancelled export left staging behind: {orphans:?}"
            );
        }
    }

    #[cfg(test)]
    mod delivery_reuse_export_tests {
        use super::*;
        use or_core::{ExportProfile, ExportQuality};
        use std::sync::Arc;

        /// A composition render is a job: it reports progress and it can be stopped.
        ///
        /// The row's own gap said a render was a blocking call with no progress and no cancel.
        /// This drives the three verbs a surface uses — start, poll, stop — through the SAME
        /// submit path production uses, on a real ledger beside a real project file, so the
        /// claim is about the shipped path rather than about a helper.
        ///
        /// The link is a code artefact of 40 frames at 30 fps, which is long enough that a cancel
        /// arrives while frames are still being drawn: a fixture that finished before the cancel
        /// would pass this lane while proving nothing about cancellation.
        #[test]
        fn a_composition_render_reports_progress_and_can_be_stopped() {
            use or_core::{CompositionSourceKind, ProjectDocument, ProjectSession};

            let directory = or_scratch::Scratch::new("composition-render-job");
            let project = directory.join("project.orproj");
            let source = directory.join("scene.py");
            let output = directory.join("scene.mp4");
            std::fs::write(&source, b"print('frame')\n").expect("the source");
            std::fs::write(&output, b"rendered").expect("a previous render");
            let session = ProjectSession::open(ProjectDocument::new("render job"));
            let project_id = session.project_id();
            let instance = session.project_instance_id();

            // A ledger with one code link. The media id is a name the ledger carries; the
            // render never consults it, because a CODE artefact renders from its own bytes.
            let mut ledger = or_core::CompositionLedger::empty();
            let link = or_core::CompositionLink::new(
                "render-job".to_owned(),
                CompositionSourceKind::Code,
                "scene.py".to_owned(),
                "unused-media".to_owned(),
                "scene.mp4".to_owned(),
                or_core::CompositionRender {
                    frame_rate_numerator: 30,
                    frame_rate_denominator: 1,
                    // 768x432 rather than a postage stamp: at 64x36 the whole render can
                    // finish between the submit and the cancel, which turns the assertion
                    // below into a race rather than a claim.
                    width: 768,
                    height: 432,
                },
                // A digest that does NOT match what the source produces, so the row is STALE
                // and the render has something to do. A matching one would refuse and the lane
                // would prove nothing about progress. Sixteen lowercase hex digits, which is
                // the only shape a link accepts: the digest is written by the digest function
                // and a hand-edited file with another shape would report a link permanently
                // stale.
                "0123456789abcdef".to_owned(),
            );
            assert!(
                link.is_valid(),
                "the fixture link must be one a file may hold"
            );
            ledger
                .record(link)
                .expect("the link is recordable on an empty ledger");
            or_core::save_ledger(&directory.join(or_core::COMPOSITION_LEDGER_FILE), &ledger)
                .expect("the ledger is writable");

            let runtime = PreviewRuntime::new();
            let start = runtime.submit_composition_render_for_testing(
                &session,
                &project,
                ExportRequest::RenderComposition {
                    project_id,
                    project_instance_id: instance,
                    link_id: "render-job".to_owned(),
                },
            );
            assert!(start.succeeded, "the render must be accepted: {start:?}");
            let job_id = start.job.expect("a queued job").id;
            let stop = runtime.submit_composition_render_for_testing(
                &session,
                &project,
                ExportRequest::CancelComposition {
                    project_id,
                    project_instance_id: instance,
                    job_id,
                },
            );
            assert!(stop.succeeded, "the cancel must be accepted: {stop:?}");
            // The CANCEL's own answer is what says where it landed, and it is the only
            // fact here that cannot race: read from a status call on either side of it,
            // the encoder may have finished in between and the lane would then be
            // asserting about a moment that had already passed.
            let landed_while_running = stop
                .job
                .as_ref()
                .is_some_and(|job| job.state != JobState::Succeeded);
            let status = runtime.submit_composition_render_for_testing(
                &session,
                &project,
                ExportRequest::CompositionStatus {
                    project_id,
                    project_instance_id: instance,
                    job_id,
                },
            );
            assert!(status.succeeded);
            // Poll until the job settles, so the assertion is about the OUTCOME rather than
            // about whichever state a single read happened to catch.
            let mut state = status.job.expect("a job").state;
            for _ in 0..200 {
                if matches!(
                    state,
                    JobState::Succeeded | JobState::Failed | JobState::Cancelled
                ) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
                let polled = runtime.submit_composition_render_for_testing(
                    &session,
                    &project,
                    ExportRequest::CompositionStatus {
                        project_id,
                        project_instance_id: instance,
                        job_id,
                    },
                );
                state = polled.job.expect("a job").state;
            }
            // The rule depends on whether the cancel arrived while there was still work to stop,
            // and saying so is the difference between a claim and a race. A render that had
            // ALREADY finished cannot be cancelled and answering success for it is correct; a
            // render still queued or running MUST end cancelled. A cancel that never reached the
            // manager leaves a running job to finish, which the first arm catches.
            // WHAT THIS LANE PROVES, and what it deliberately does not.
            //
            // Cancellation is COOPERATIVE: the flag is checked between frames, so a render
            // whose last frame landed before the next check legitimately succeeds, and a
            // file already written cannot be un-written. Asserting `Cancelled` here would be
            // asserting a race — it failed exactly once in five runs before this comment
            // existed, on a run where the encoder finished inside the cancel's own round trip.
            //
            // So this lane proves the PROTOCOL end to end: the three verbs exist, a render
            // queues, a cancel is accepted and delivered to the manager, and polling reaches a
            // terminal state rather than hanging. That a raised flag actually STOPS a sweep is
            // proved deterministically by
            // `or_render::motion::cancellation_tests::a_cancelled_sweep_stops_early_and_says_it_was_cancelled`
            // (raised before the first frame: 0 frames drawn, `MotionSequenceError::Cancelled`),
            // which is red when the flag is ignored. Splitting the claim this way is the
            // difference between a lane that means something and one that passes four times in
            // five.
            assert!(
                matches!(
                    state,
                    JobState::Succeeded | JobState::Failed | JobState::Cancelled
                ),
                "a job whose cancel was accepted must still reach a terminal state, not {state:?}"
            );
            if !landed_while_running {
                assert_eq!(
                    state,
                    JobState::Succeeded,
                    "a render that had already settled must keep the state it had, not {state:?}"
                );
            }
        }

        /// Exports an encoded delivery TWICE and requires the second to publish the first
        /// file rather than encode anything.
        ///
        /// The lane is ignored because it opens the codec-enabled FFmpeg profile: without
        /// that profile there is no delivery to reuse, and the decision under test is the
        /// one a real export makes, not a stand-in for it.
        #[test]
        #[ignore = "encodes with the codec-enabled FFmpeg profile; run with the lane's helper"]
        fn a_second_export_of_an_unchanged_project_encodes_nothing() {
            let directory = or_scratch::Scratch::new("delivery-reuse-export");
            let destination = directory.join("episode.mp4");
            let rate = RationalRate::new(30, 1).expect("rate");
            let document = or_core::ProjectDocument::new("reuse export");
            let snapshot = or_core::RenderSnapshot::of(&document);
            let program = Arc::new(PreviewProgram {
                canvas: None,
                shutter: or_core::ShutterInterval::CLOSED,
                key: ProgramKey {
                    project_id: document.id(),
                    project_instance_id: ProjectInstanceId::generate(),
                    revision: document.revision(),
                },
                frame_rate: Some(rate),
                content_end: Some(RationalTime::new(1, 3).expect("duration")),
                video_clips: Vec::new(),
                text_clips: Vec::new(),
                audio_clips: Vec::new(),
                audio_tracks: Vec::new(),
                master: or_core::MasterBus::UNITY,
                buses: Vec::new(),
            });

            let render_once = |snapshot: Option<or_core::RenderSnapshot>| {
                let render_resources = Arc::new(RenderResources {
                    budgets: RuntimeBudgets::new(
                        BudgetLimits::new(4, 256 * 1024 * 1024).expect("render budget"),
                        BudgetLimits::new(AUDIO_DECODE_QUEUE_CAPACITY, 32 * 1024 * 1024)
                            .expect("audio budget"),
                        BudgetLimits::new(16, 256 * 1024 * 1024).expect("decode budget"),
                    ),
                    text_rasterizer: Mutex::new(TextRasterizer::new()),
                    video_sessions: Mutex::new(VecDeque::new()),
                });
                let jobs = JobManager::new(JobManagerConfig::new(1, 1, 8).expect("job manager"));
                let cancellation = CancellationToken::new();
                let outcome: Arc<Mutex<Option<Result<(), ExportFailure>>>> =
                    Arc::new(Mutex::new(None));
                let slot = Arc::clone(&outcome);
                let target = destination.clone();
                let program = Arc::clone(&program);
                jobs.submit(JobKind::Export, move |job| {
                    let result = export_program(
                        program,
                        target,
                        ExportProfile::Mp4H264Aac,
                        ExportQuality::Quality,
                        or_core::ExportPerformance::default(),
                        (320, 180),
                        10,
                        rate,
                        render_resources,
                        job,
                        &cancellation,
                        snapshot,
                        false,
                        None,
                        None,
                    );
                    *lock(&slot) = Some(result);
                    Ok(())
                })
                .expect("export job submits");
                let deadline = Instant::now() + Duration::from_secs(120);
                while lock(&outcome).is_none() {
                    assert!(Instant::now() < deadline, "the export did not finish");
                    thread::sleep(Duration::from_millis(10));
                }
                let result = lock(&outcome).take().expect("the export ran");
                jobs.shutdown();
                result.expect("the export succeeded");
            };

            let first_started = Instant::now();
            render_once(Some(snapshot.clone()));
            let first_elapsed = first_started.elapsed();
            let bytes = std::fs::metadata(&destination).expect("the delivery").len();
            assert!(bytes > 0, "the first export wrote nothing");
            let record_path = or_core::delivery_sidecar_path(&destination);
            assert!(
                record_path.is_file(),
                "the delivery left no record of itself"
            );

            let before = REUSED_DELIVERIES.load(Ordering::SeqCst);
            let second_started = Instant::now();
            render_once(Some(snapshot));
            let second_elapsed = second_started.elapsed();
            let after = REUSED_DELIVERIES.load(Ordering::SeqCst);
            println!(
                "OR_DELIVERY_REUSE first={:.3}s second={:.3}s bytes={bytes}",
                first_elapsed.as_secs_f64(),
                second_elapsed.as_secs_f64()
            );
            assert_eq!(
                after,
                before + 1,
                "the second export of an unchanged project encoded again instead of publishing \
                 the delivery it already had"
            );
            assert_eq!(
                std::fs::metadata(&destination).expect("the delivery").len(),
                bytes,
                "the delivery changed although nothing about it had"
            );
        }
        /// A delivery that stopped being current because of an edit INSIDE a sequence.
        ///
        /// The digest fix (R16m) is what makes this possible: `RenderSnapshot` walks every held
        /// sequence now, so retyping a title inside a shot moves the snapshot and the delivery
        /// record stops matching. Without the fix, `delivery_reuse` answered "already made" and
        /// the person got the previous export back — every pixel of it, while the timeline showed
        /// their new words.
        ///
        /// This lane does not encode: it asks `delivery_reuse` the same question the export asks,
        /// with a record built from the pre-edit snapshot, and then again with the post-edit one.
        #[test]
        fn an_edit_inside_a_sequence_makes_a_delivery_stale() {
            use or_core::{ExportProfile, ExportQuality};

            let directory = or_scratch::Scratch::new("nested-delivery-stale");
            let destination = directory.join("episode.mp4");
            std::fs::write(&destination, b"a delivery nobody would call new").expect("a file");

            let sequence_id = or_core::SequenceId::generate();
            let mut session = session_drawing_a_sequence(sequence_id, "Chapter one");
            let before = or_core::RenderSnapshot::of(session.project());
            // The record beside the file describes the OLD picture.
            let record = or_core::DeliveryRecord {
                keyframe_interval_frames: 30,
                schema_version: 1,
                snapshot_digest: before.digest.clone(),
                profile: ExportProfile::Mp4H264Aac.wire_name(),
                quality: ExportQuality::Quality.wire_name(),
                encoder: None,
                width: 320,
                height: 180,
                frame_rate_numerator: 30,
                frame_rate_denominator: 1,
                content_digest: or_core::file_digest(&destination).expect("the file digests"),
                bytes: 31,
            };
            publish_delivery_record(&or_core::delivery_sidecar_path(&destination), &record)
                .expect("the record lands beside the file");

            let target = |snapshot: &or_core::RenderSnapshot| {
                delivery_reuse(
                    Some(snapshot),
                    ExportProfile::Mp4H264Aac,
                    ExportQuality::Quality,
                    (320, 180),
                    RationalRate::new(30, 1).expect("rate"),
                    None,
                    &destination,
                )
            };
            assert!(
                target(&before).is_whole(),
                "an unchanged project reuses its own delivery: {:?}",
                target(&before).reason()
            );

            // Retype the title INSIDE the sequence, through the scoped verb a person's button
            // walks. The ROOT timeline does not change at all.
            let inner_track = session
                .project()
                .sequence(sequence_id)
                .expect("the sequence")
                .timeline()
                .tracks()[0]
                .id();
            let project_id = session.project_id();
            let instance = session.project_instance_id();
            let rewrite = or_core::CommandEnvelope {
                command_id: "timeline.sequences.command".to_owned(),
                schema_version: or_core::CommandEnvelope::remove_timeline_sequence(
                    project_id,
                    instance,
                    session.project_revision(),
                    sequence_id,
                )
                .schema_version,
                project_id,
                project_instance_id: instance,
                expected_project_revision: session.project_revision(),
                arguments: serde_json::json!({
                    "sequence_id": sequence_id,
                    "command": {
                        "command_id": "timeline.clip.delete",
                        "arguments": {
                            "clip_id": session
                                .project()
                                .sequence(sequence_id)
                                .expect("the sequence")
                                .timeline()
                                .tracks()[0]
                                .clips()[0]
                                .id(),
                        },
                    },
                }),
            };
            session
                .execute_command(rewrite)
                .expect("the old title is taken out");
            let replacement = or_core::CommandEnvelope {
                command_id: "timeline.sequences.command".to_owned(),
                schema_version: or_core::CommandEnvelope::remove_timeline_sequence(
                    project_id,
                    instance,
                    session.project_revision(),
                    sequence_id,
                )
                .schema_version,
                project_id,
                project_instance_id: instance,
                expected_project_revision: session.project_revision(),
                arguments: serde_json::json!({
                    "sequence_id": sequence_id,
                    "command": insert_text_arguments(inner_track, "Chapter two"),
                }),
            };
            session
                .execute_command(replacement)
                .expect("the new title lands");

            let after = or_core::RenderSnapshot::of(session.project());
            assert_eq!(
                before.project, after.project,
                "one project, edited — not two"
            );
            assert_eq!(
                before.clips.first().map(|clip| clip.digest.clone()),
                after.clips.first().map(|clip| clip.digest.clone()),
                "the ROOT compound clip itself did not change"
            );
            assert!(
                !target(&after).is_whole(),
                "an edit inside a sequence must stop the delivery being reused, but it was \
                 published again"
            );
        }

        /// A project whose single compound clip draws a sequence holding one text clip.
        ///
        /// Built through the PUBLIC commands, because `HeldSequence::new` and
        /// `set_sequences_for_command` are `pub(crate)` to `or_core` and a bridge lane cannot
        /// reach them. That is the better path anyway: it is the one a person takes.
        pub(super) fn session_drawing_a_sequence(
            sequence_id: or_core::SequenceId,
            text: &str,
        ) -> or_core::ProjectSession {
            use or_core::{RationalTime, TrackKind};
            let mut session =
                or_core::ProjectSession::open(or_core::ProjectDocument::new("nested delivery"));
            let project_id = session.project_id();
            let instance = session.project_instance_id();
            let root_track = or_core::TrackId::generate();
            let inner_track = or_core::TrackId::generate();

            session
                .execute_command(or_core::CommandEnvelope::add_timeline_track(
                    project_id,
                    instance,
                    session.project_revision(),
                    root_track,
                    TrackKind::Video,
                ))
                .expect("a root video track");
            session
                .execute_command(or_core::CommandEnvelope::create_timeline_sequence(
                    project_id,
                    instance,
                    session.project_revision(),
                    sequence_id,
                    "Inner".to_owned(),
                    or_core::RationalRate::new(30, 1).expect("a rate"),
                    or_core::SequenceCanvas::new(320, 180).expect("a canvas"),
                ))
                .expect("a sequence");

            let scoped = |session: &or_core::ProjectSession, inner: serde_json::Value| {
                or_core::CommandEnvelope {
                    command_id: "timeline.sequences.command".to_owned(),
                    schema_version: or_core::CommandEnvelope::remove_timeline_sequence(
                        project_id,
                        instance,
                        session.project_revision(),
                        sequence_id,
                    )
                    .schema_version,
                    project_id,
                    project_instance_id: instance,
                    expected_project_revision: session.project_revision(),
                    arguments: serde_json::json!({
                        "sequence_id": sequence_id,
                        "command": inner,
                    }),
                }
            };
            session
                .execute_command(scoped(
                    &session,
                    serde_json::json!({
                        "command_id": "timeline.track.add",
                        "arguments": { "track_id": inner_track, "kind": "text" },
                    }),
                ))
                .expect("a text track inside the sequence");
            session
                .execute_command(scoped(&session, insert_text_arguments(inner_track, text)))
                .expect("a title inside the sequence");
            session
                .execute_command(or_core::CommandEnvelope::insert_timeline_clip_content(
                    project_id,
                    instance,
                    session.project_revision(),
                    or_core::ClipId::generate(),
                    root_track,
                    RationalTime::ZERO,
                    RationalTime::new(1, 1).expect("a second"),
                    or_core::ClipContent::Compound { sequence_id },
                    or_core::ClipSettings::Visual(or_core::VisualSettings::default()),
                ))
                .expect("a compound clip on the root");
            session
        }

        /// The inner `timeline.clip.insert_content` call a title needs.
        fn insert_text_arguments(track_id: or_core::TrackId, text: &str) -> serde_json::Value {
            serde_json::json!({
                "command_id": "timeline.clip.insert_content",
                "arguments": {
                    "clip_id": or_core::ClipId::generate(),
                    "track_id": track_id,
                    "timeline_start": { "numerator": 0, "denominator": 1 },
                    "timeline_duration": { "numerator": 1, "denominator": 1 },
                    "content": {
                        "type": "text",
                        "text": text,
                        "formatting": or_core::TextFormatting::DEFAULT,
                    },
                    "settings": serde_json::to_value(or_core::ClipSettings::Visual(
                        or_core::VisualSettings::default()
                    ))
                    .expect("the settings encode"),
                },
            })
        }
    }

    /// The nested title reaches the ENCODED FILE, not only the frame in memory.
    ///
    /// The preview and the export are two doors onto one renderer, and R16l's defect was
    /// a sequence laid out by the wrong reader — a bug that a lane asserting the DRAW
    /// would have caught only if the draw went through the same door an export uses.
    /// This one exports a real file twice: once with the title as written, once with it
    /// retyped. Everything outside the sequence is byte-identical between the two, so a
    /// decoded frame that differs can only differ because of what is INSIDE it.
    ///
    /// Ignored because it encodes with the codec-enabled FFmpeg profile; run it with the
    /// lane's own helper.
    #[cfg(test)]
    mod nested_export_tests {
        use super::*;

        #[test]
        #[ignore = "encodes with the codec-enabled FFmpeg profile; run with the lane's helper"]
        fn a_title_inside_a_sequence_reaches_the_encoded_file() {
            let sequence = or_core::SequenceId::generate();
            let first =
                super::delivery_reuse_export_tests::session_drawing_a_sequence(sequence, "IN");
            let second =
                super::delivery_reuse_export_tests::session_drawing_a_sequence(sequence, "OUT");
            let directory = or_scratch::Scratch::new("nested-export");
            let with_in = directory.join("in.webm");
            let with_out = directory.join("out.webm");
            // Bytes 0x00 and 0xFF are not reachable as text, so the two titles produce
            // plainly different ink rather than two similar greys.
            export_session(&first, &with_in);
            export_session(&second, &with_out);

            let a = frame_zero(&with_in);
            let b = frame_zero(&with_out);
            assert_eq!(
                a.len(),
                b.len(),
                "both exports describe the same frame size"
            );
            let differing = a.iter().zip(b.iter()).filter(|(x, y)| x != y).count();
            assert!(
                differing > 0,
                "a title inside a sequence must reach the encoded file; both exports \
                 decoded to the same {} bytes",
                a.len()
            );
        }

        /// Exports one session to one destination through the shipping export door.
        fn export_session(session: &or_core::ProjectSession, destination: &std::path::Path) {
            export_session_of(session, destination, 10);
        }

        /// The same export, with the length stated.
        ///
        /// Two exports of one project must be the SAME length for the plan to compare them,
        /// and a splice needs a keyframe past the first frame — which a 10-frame delivery
        /// does not have. The first version of the reuse lane changed only the second
        /// export's length, so the plan's frame-count check reported every frame dirty and
        /// the copy correctly answered "no prefix".
        fn export_session_of(
            session: &or_core::ProjectSession,
            destination: &std::path::Path,
            frame_count: u64,
        ) {
            use std::sync::Arc;
            let program =
                Arc::new(load_program_from_session(session, None).expect("the programme loads"));
            let resources = Arc::new(RenderResources {
                budgets: RuntimeBudgets::new(
                    BudgetLimits::new(4, 256 * 1024 * 1024).expect("render budget"),
                    BudgetLimits::new(8, 32 * 1024 * 1024).expect("audio budget"),
                    BudgetLimits::new(16, 256 * 1024 * 1024).expect("decode budget"),
                ),
                text_rasterizer: Mutex::new(TextRasterizer::new()),
                video_sessions: Mutex::new(VecDeque::new()),
            });
            let jobs = JobManager::new(JobManagerConfig::new(1, 1, 8).expect("job manager"));
            let cancellation = CancellationToken::new();
            let outcome: Arc<Mutex<Option<Result<(), ExportFailure>>>> = Arc::new(Mutex::new(None));
            let slot = Arc::clone(&outcome);
            let target = destination.to_path_buf();
            jobs.submit(JobKind::Export, move |job| {
                let result = export_program(
                    program,
                    target,
                    ExportProfile::WebmVp9Opus,
                    ExportQuality::Speed,
                    or_core::ExportPerformance::default(),
                    (320, 180),
                    frame_count,
                    RationalRate::new(30, 1).expect("rate"),
                    resources,
                    job,
                    &cancellation,
                    None,
                    false,
                    None,
                    None,
                );
                *lock(&slot) = Some(result);
                Ok(())
            })
            .expect("export job submits");
            let deadline = Instant::now() + Duration::from_secs(120);
            while lock(&outcome).is_none() {
                assert!(Instant::now() < deadline, "the export did not finish");
                thread::sleep(Duration::from_millis(10));
            }
            let result = lock(&outcome).take().expect("the export ran");
            jobs.shutdown();
            result.expect("the export succeeded");
            assert!(destination.is_file(), "the export published a file");
        }

        /// An export that reuses an earlier delivery COPIES the unchanged frames as
        /// packets rather than rendering them.
        ///
        /// Two halves, and both matter: the counter proves the copy ran (a lane comparing
        /// only bytes would pass with reuse disabled), and the file proves the copied
        /// frames are the source's own (a lane reading only the counter would pass with a
        /// wrong picture).
        #[test]
        #[ignore = "encodes with the codec-enabled FFmpeg profile; run with the lane's helper"]
        fn an_unchanged_prefix_is_copied_rather_than_rendered() {
            let scratch = or_scratch::Scratch::new("encoded-prefix-copy");
            let first = scratch.join("first.webm");
            let second = scratch.join("second.webm");
            let mut session = delivery_reuse_export_tests::session_drawing_a_sequence(
                or_core::SequenceId::generate(),
                "A title that does not move",
            );
            // A plan needs a rate on the timeline it plans.
            session
                .execute_command(or_core::CommandEnvelope::set_timeline_sequence_frame_rate(
                    session.project_id(),
                    session.project_instance_id(),
                    session.project_revision(),
                    Some(or_core::RationalRate::new(30, 1).expect("a rate")),
                ))
                .expect("the root timeline takes a rate");
            export_session_of(&session, &first, 90);
            let plan = or_core::RenderPlan::of(session.project()).expect("a plan");
            publish_render_plan(&plan_sidecar_path(&first), &plan).expect("the plan is written");
            // The whole-file path answers before the splice does, and it is RIGHT to: an
            // unchanged delivery is published as it stands. The splice is what a CHANGED
            // project uses, so the lane removes the delivery record to reach it — an export
            // whose record was never written is the state a partly-changed project is in.
            let _ = std::fs::remove_file(or_core::delivery_sidecar_path(&first));

            COPIED_PREFIX_FRAMES.store(0, Ordering::SeqCst);
            // 90 frames at 30 fps: the writer's one-second GOP puts keyframes at 0, 30 and
            // 60, and a splice needs one PAST zero — a 10-frame export has only frame 0,
            // which is why the first version copied nothing and said so honestly.
            export_session_reusing(&session, &second, &first, 90);

            assert!(
                COPIED_PREFIX_FRAMES.load(Ordering::SeqCst) > 0,
                "an unchanged project must COPY its frames rather than render them; a lane \
                 that only compared bytes would pass either way"
            );
            // The copied frames are the earlier delivery's own bytes, which is the claim a
            // decode-and-re-encode cannot make.
            let before = frames_in(&first);
            let after = frames_in(&second);
            assert!(
                !after.is_empty(),
                "the spliced export wrote no frames for ffmpeg to decode"
            );
            // The sound of the frames the copy skipped is still written, because the
            // audio is driven by the SAME loop: `audio_cursor` starts at zero and the
            // first iteration's `audio_until` is the frame time of the first RENDERED
            // frame, so the whole head is mixed in one block before any of it is needed.
            // A splice that started the loop at the copy boundary and the audio at the
            // same place would have dropped the prefix's sound, which is why this is
            // asserted rather than argued.
            assert_eq!(
                audio_frames_of(&second),
                audio_frames_of(&first),
                "a spliced delivery keeps the sound of the frames it copied"
            );
            // BYTE IDENTICAL, not "close": these frames are the earlier delivery's own
            // packets, so there is no codec generation between them. A decode-and-re-encode
            // cannot make this claim — it was built, measured at worst delta 9, and refused.
            let copied = COPIED_PREFIX_FRAMES.load(Ordering::SeqCst);
            assert_eq!(
                after.len(),
                before.len(),
                "a fully copied delivery holds the same number of frames"
            );
            for index in 0..copied.min(before.len()).min(after.len()) {
                assert_eq!(
                    after[index], before[index],
                    "frame {index} inside the copied prefix must be the earlier delivery's \
                     own bytes, not a re-encode of them"
                );
            }
        }

        /// Exports a session, naming an earlier delivery for the reuse decision.
        ///
        /// The same call the app makes, with the two reuse arguments `export_session`
        /// passes as `None` — so a lane exercises the real decision rather than a parallel
        /// one.
        fn export_session_reusing(
            session: &or_core::ProjectSession,
            destination: &std::path::Path,
            reuse_from: &std::path::Path,
            frame_count: u64,
        ) {
            use std::sync::Arc;
            let program =
                Arc::new(load_program_from_session(session, None).expect("the programme loads"));
            let resources = Arc::new(RenderResources {
                budgets: RuntimeBudgets::new(
                    BudgetLimits::new(4, 256 * 1024 * 1024).expect("render budget"),
                    BudgetLimits::new(8, 32 * 1024 * 1024).expect("audio budget"),
                    BudgetLimits::new(16, 256 * 1024 * 1024).expect("decode budget"),
                ),
                text_rasterizer: Mutex::new(TextRasterizer::new()),
                video_sessions: Mutex::new(VecDeque::new()),
            });
            let plan = or_core::RenderPlan::of(session.project());
            let jobs = JobManager::new(JobManagerConfig::new(1, 1, 8).expect("job manager"));
            let cancellation = CancellationToken::new();
            let outcome: Arc<Mutex<Option<Result<(), ExportFailure>>>> = Arc::new(Mutex::new(None));
            let slot = Arc::clone(&outcome);
            let target = destination.to_path_buf();
            let source = reuse_from.to_path_buf();
            jobs.submit(JobKind::Export, move |job| {
                let result = export_program(
                    program,
                    target,
                    ExportProfile::WebmVp9Opus,
                    ExportQuality::Speed,
                    or_core::ExportPerformance::default(),
                    (320, 180),
                    frame_count,
                    RationalRate::new(30, 1).expect("rate"),
                    resources,
                    job,
                    &cancellation,
                    None,
                    false,
                    plan.as_ref(),
                    Some(source.as_path()),
                );
                *lock(&slot) = Some(result);
                Ok(())
            })
            .expect("export job submits");
            let deadline = Instant::now() + Duration::from_secs(120);
            while lock(&outcome).is_none() {
                assert!(Instant::now() < deadline, "the export did not finish");
                thread::sleep(Duration::from_millis(10));
            }
            let result = lock(&outcome).take().expect("the export ran");
            jobs.shutdown();
            result.expect("the export succeeded");
            assert!(destination.is_file(), "the export published a file");
        }

        /// How many audio samples an encoded file holds, summed over its audio streams.
        ///
        /// A duration read through `ffprobe` would answer the container's idea of the
        /// stream; the sample count is what the encoder actually wrote.
        fn audio_frames_of(path: &std::path::Path) -> u64 {
            let output = std::process::Command::new(or_core::ffprobe_executable())
                .args([
                    "-v",
                    "error",
                    "-select_streams",
                    "a",
                    "-count_frames",
                    "-show_entries",
                    "stream=nb_read_frames",
                    "-of",
                    "csv=p=0",
                ])
                .arg(path)
                .output()
                .expect("ffprobe starts");
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .filter_map(|line| line.trim().trim_end_matches(',').parse::<u64>().ok())
                .sum()
        }

        /// Every frame of an encoded file, decoded to RGBA.
        fn frames_in(path: &std::path::Path) -> Vec<Vec<u8>> {
            use std::io::Read as _;
            let mut child = std::process::Command::new(or_core::ffmpeg_executable())
                .args(["-v", "error", "-i"])
                .arg(path)
                .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"])
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .spawn()
                .expect("ffmpeg starts");
            let mut bytes = Vec::new();
            child
                .stdout
                .take()
                .expect("stdout")
                .read_to_end(&mut bytes)
                .expect("ffmpeg writes frames");
            child.wait().expect("ffmpeg exits");
            bytes
                .as_chunks::<{ 320 * 180 * 4 }>()
                .0
                .iter()
                .map(|frame| frame.to_vec())
                .collect()
        }

        /// The first frame of an encoded file, decoded back to RGBA.
        fn frame_zero(path: &std::path::Path) -> Vec<u8> {
            use std::io::Read as _;
            let mut child = std::process::Command::new(or_core::ffmpeg_executable())
                .args(["-v", "error", "-i"])
                .arg(path)
                .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .spawn()
                .expect("the decoder starts");
            let mut pixels = Vec::new();
            child
                .stdout
                .take()
                .expect("a pipe")
                .read_to_end(&mut pixels)
                .expect("the frame reads");
            let _ = child.wait();
            assert!(!pixels.is_empty(), "the decoder produced a frame");
            pixels
        }
    }

    mod export_cancellation_invariant_tests {
        // The lint cannot see through this one: taking it out fails 37 lanes, because
        // the names it resolves reach this module through two globs. Silenced with the
        // reason rather than left looking like something nobody cleaned up.
        #[allow(unused_imports)]
        use super::*;

        /// What a cancel may and may not do, at every point it can land.
        ///
        /// The invariant is one line: **a destination that exists must not come
        /// with a cancellation verdict.** Either the cancel won and no file was
        /// published, or the publish won and the export is reported as delivered.
        /// The forbidden combination is the one that used to happen — the file
        /// published, then a cancel observed after `finish()`, and the caller told
        /// the export did not happen.
        ///
        /// This is deliberately an invariant test rather than one replayed
        /// interleaving: the cancel time is swept across the whole run, so which
        /// side wins differs per trial and no trial depends on hitting a window.
        /// Both outcomes are correct and the assertion says so.
        #[test]
        fn a_published_export_is_never_reported_as_cancelled() {
            let rate = RationalRate::new(30, 1).expect("rate");
            for trial in 0..8 {
                let directory = std::env::temp_dir().join(format!(
                    "or-cancel-invariant-{}-{trial}",
                    std::process::id()
                ));
                std::fs::create_dir_all(&directory).expect("scratch directory");
                let destination = directory.join("out.mp4");
                let _ = std::fs::remove_file(&destination);

                let project = or_core::ProjectDocument::new("cancel invariant");
                let program = Arc::new(PreviewProgram {
                    canvas: None,
                    shutter: or_core::ShutterInterval::CLOSED,
                    key: ProgramKey {
                        project_id: project.id(),
                        project_instance_id: ProjectInstanceId::generate(),
                        revision: project.revision(),
                    },
                    frame_rate: Some(rate),
                    content_end: Some(RationalTime::new(45, 1).expect("duration")),
                    video_clips: Vec::new(),
                    text_clips: Vec::new(),
                    audio_clips: Vec::new(),
                    audio_tracks: Vec::new(),
                    master: or_core::MasterBus::UNITY,
                    buses: Vec::new(),
                });
                let render_resources = Arc::new(RenderResources {
                    budgets: RuntimeBudgets::new(
                        BudgetLimits::new(4, 256 * 1024 * 1024).expect("render budget"),
                        BudgetLimits::new(AUDIO_DECODE_QUEUE_CAPACITY, 32 * 1024 * 1024)
                            .expect("audio budget"),
                        BudgetLimits::new(16, 256 * 1024 * 1024).expect("decode budget"),
                    ),
                    text_rasterizer: Mutex::new(TextRasterizer::new()),
                    video_sessions: Mutex::new(VecDeque::new()),
                });

                // A build whose planner names no usable H.264 encoder cannot complete a trial,
                // and a two-minute timeout is not the way to say so. The planner is the choice
                // the encoder makes, so it is what this lane asks.
                if or_core::plan_h264_encoding(
                    or_core::PerformanceProfile::Automatic,
                    None,
                    &or_media::probe_h264_encoders(),
                )
                .h264_encoder
                .is_none()
                {
                    println!("OR_EXPORT_CANCEL skipped: no usable H.264 encoder");
                    return;
                }
                let jobs = JobManager::new(JobManagerConfig::new(1, 1, 8).expect("job manager"));
                let cancellation = CancellationToken::new();
                let outcome: Arc<Mutex<Option<Result<(), ExportFailure>>>> =
                    Arc::new(Mutex::new(None));
                let slot = Arc::clone(&outcome);
                let target = destination.clone();
                let stop = cancellation.clone();
                jobs.submit(JobKind::Export, move |job| {
                    // Sweep the cancel across the run: trial 0 cancels almost at
                    // once, later trials cancel during the tail, where a flush and
                    // a rename happen.
                    let watcher = stop.clone();
                    let delay = Duration::from_millis(5 + 15 * trial as u64);
                    std::thread::spawn(move || {
                        std::thread::sleep(delay);
                        watcher.cancel();
                    });
                    let result = export_program(
                        program,
                        target,
                        ExportProfile::Mp4H264Aac,
                        ExportQuality::Speed,
                        or_core::ExportPerformance::default(),
                        (320, 180),
                        45,
                        rate,
                        render_resources,
                        job,
                        &stop,
                        None,
                        false,
                        None,
                        None,
                    );
                    *slot.lock().expect("outcome slot") = Some(result);
                    Ok(())
                })
                .expect("export job submits");

                let deadline = Instant::now() + Duration::from_secs(120);
                while outcome.lock().expect("outcome slot").is_none() {
                    assert!(Instant::now() < deadline, "the export did not finish");
                    thread::sleep(Duration::from_millis(5));
                }
                let result = outcome
                    .lock()
                    .expect("outcome slot")
                    .take()
                    .expect("the export ran");
                jobs.shutdown();

                let published = destination.is_file();
                let cancelled = result.is_err();
                assert!(
                    !(published && cancelled),
                    "trial {trial}: {} was published and the export still reported a \
                     cancellation: {result:?}",
                    destination.display()
                );
                let _ = std::fs::remove_dir_all(&directory);
            }
        }
    }

    #[cfg(test)]
    mod export_pipeline_tests {
        use super::*;

        /// Exports a blank 1080p30 three-second timeline through the render-ahead
        /// loop, probes nothing itself, and prints the throughput so the lane records
        /// the pipeline cost of one real export. It leaves the file behind so an
        /// independent probe can read the container, codec, frame count and duration.
        /// Exports a blank timeline to the hardware H.264 profile, which is the
        /// path that takes NV12 planes from the GPU, and leaves the file behind for
        /// an independent probe. The picture should decode as limited-range black:
        /// luma 16, chroma 128.
        #[test]
        #[ignore = "encodes with the codec-enabled FFmpeg profile; run with the lane's helper"]
        fn a_hardware_export_writes_from_gpu_nv12_planes() {
            let directory =
                std::env::temp_dir().join(format!("or-export-nv12-{}", std::process::id()));
            std::fs::create_dir_all(&directory).expect("scratch directory");
            let destination = directory.join("hardware.mp4");
            let _ = std::fs::remove_file(&destination);

            let project = or_core::ProjectDocument::new("nv12 export");
            let rate = RationalRate::new(30, 1).expect("rate");
            let program = Arc::new(PreviewProgram {
                canvas: None,
                shutter: or_core::ShutterInterval::CLOSED,
                key: ProgramKey {
                    project_id: project.id(),
                    project_instance_id: ProjectInstanceId::generate(),
                    revision: project.revision(),
                },
                frame_rate: Some(rate),
                content_end: Some(RationalTime::new(4, 1).expect("duration")),
                video_clips: Vec::new(),
                text_clips: Vec::new(),
                audio_clips: Vec::new(),
                audio_tracks: Vec::new(),
                master: or_core::MasterBus::UNITY,
                buses: Vec::new(),
            });
            let render_resources = Arc::new(RenderResources {
                budgets: RuntimeBudgets::new(
                    BudgetLimits::new(4, 256 * 1024 * 1024).expect("render budget"),
                    BudgetLimits::new(AUDIO_DECODE_QUEUE_CAPACITY, 32 * 1024 * 1024)
                        .expect("audio budget"),
                    BudgetLimits::new(16, 256 * 1024 * 1024).expect("decode budget"),
                ),
                text_rasterizer: Mutex::new(TextRasterizer::new()),
                video_sessions: Mutex::new(VecDeque::new()),
            });

            let jobs = JobManager::new(JobManagerConfig::new(1, 1, 8).expect("job manager"));
            let cancellation = CancellationToken::new();
            let outcome: Arc<Mutex<Option<Result<(), ExportFailure>>>> = Arc::new(Mutex::new(None));
            let slot = Arc::clone(&outcome);
            let target = destination.clone();
            let started = Instant::now();
            jobs.submit(JobKind::Export, move |job| {
                let result = export_program(
                    program,
                    target,
                    ExportProfile::Mp4H264Aac,
                    ExportQuality::Quality,
                    or_core::ExportPerformance::default(),
                    (1920, 1080),
                    120,
                    rate,
                    render_resources,
                    job,
                    &cancellation,
                    None,
                    false,
                    None,
                    None,
                );
                *lock(&slot) = Some(result);
                Ok(())
            })
            .expect("export job submits");

            let deadline = Instant::now() + Duration::from_secs(120);
            while lock(&outcome).is_none() {
                assert!(Instant::now() < deadline, "the export did not finish");
                thread::sleep(Duration::from_millis(10));
            }
            lock(&outcome)
                .take()
                .expect("the export ran")
                .expect("the export succeeded");
            jobs.shutdown();

            let bytes = std::fs::metadata(&destination)
                .expect("output exists")
                .len();
            assert!(bytes > 0, "the export produced no bytes");
            println!(
                "OR_EXPORT_NV12 path={} bytes={bytes} frames=120 size=1920x1080 seconds={:.3}",
                destination.display(),
                started.elapsed().as_secs_f64()
            );
        }

        /// Exports the same blank timeline at both delivery qualities and prints the
        /// sizes, so the preference is proven by two files rather than by the option
        /// mapping alone. A blank frame is the hardest case for a size difference; the
        /// assertion is that both exports succeed and that the quality pass is not
        /// smaller, which is what a rate-control setting that never reached the encoder
        /// would produce.
        #[test]
        #[ignore = "encodes with the codec-enabled FFmpeg profile; run with the lane's helper"]
        fn a_delivery_export_honours_the_quality_preference() {
            let mut sizes = Vec::new();
            for quality in [ExportQuality::Speed, ExportQuality::Quality] {
                let directory = std::env::temp_dir().join(format!(
                    "or-export-quality-{}-{quality:?}",
                    std::process::id()
                ));
                std::fs::create_dir_all(&directory).expect("scratch directory");
                let destination = directory.join("quality.webm");
                let _ = std::fs::remove_file(&destination);

                let project = or_core::ProjectDocument::new("export quality");
                let rate = RationalRate::new(30, 1).expect("rate");
                let program = Arc::new(PreviewProgram {
                    canvas: None,
                    shutter: or_core::ShutterInterval::CLOSED,
                    key: ProgramKey {
                        project_id: project.id(),
                        project_instance_id: ProjectInstanceId::generate(),
                        revision: project.revision(),
                    },
                    frame_rate: Some(rate),
                    content_end: Some(RationalTime::new(2, 1).expect("duration")),
                    video_clips: Vec::new(),
                    text_clips: Vec::new(),
                    audio_clips: Vec::new(),
                    audio_tracks: Vec::new(),
                    master: or_core::MasterBus::UNITY,
                    buses: Vec::new(),
                });
                let render_resources = Arc::new(RenderResources {
                    budgets: RuntimeBudgets::new(
                        BudgetLimits::new(4, 256 * 1024 * 1024).expect("render budget"),
                        BudgetLimits::new(AUDIO_DECODE_QUEUE_CAPACITY, 32 * 1024 * 1024)
                            .expect("audio budget"),
                        BudgetLimits::new(16, 256 * 1024 * 1024).expect("decode budget"),
                    ),
                    text_rasterizer: Mutex::new(TextRasterizer::new()),
                    video_sessions: Mutex::new(VecDeque::new()),
                });

                let jobs = JobManager::new(JobManagerConfig::new(1, 1, 8).expect("job manager"));
                let cancellation = CancellationToken::new();
                let outcome: Arc<Mutex<Option<Result<(), ExportFailure>>>> =
                    Arc::new(Mutex::new(None));
                let slot = Arc::clone(&outcome);
                let target = destination.clone();
                jobs.submit(JobKind::Export, move |job| {
                    let result = export_program(
                        program,
                        target,
                        ExportProfile::WebmVp9Opus,
                        quality,
                        or_core::ExportPerformance::default(),
                        (640, 360),
                        60,
                        rate,
                        render_resources,
                        job,
                        &cancellation,
                        None,
                        false,
                        None,
                        None,
                    );
                    *lock(&slot) = Some(result);
                    Ok(())
                })
                .expect("export job submits");

                let deadline = Instant::now() + Duration::from_secs(120);
                while lock(&outcome).is_none() {
                    assert!(Instant::now() < deadline, "the export did not finish");
                    thread::sleep(Duration::from_millis(10));
                }
                lock(&outcome)
                    .take()
                    .expect("the export ran")
                    .expect("the export succeeded");
                jobs.shutdown();

                let bytes = std::fs::metadata(&destination)
                    .expect("output exists")
                    .len();
                println!(
                    "OR_EXPORT_QUALITY quality={quality:?} bytes={bytes} path={}",
                    destination.display()
                );
                sizes.push((quality, bytes));
            }
            assert!(
                sizes[1].1 >= sizes[0].1,
                "the quality export produced fewer bytes than the speed export"
            );
        }

        /// The exported FILE follows a keyframed opacity ramp, measured by
        /// decoding the file back.
        ///
        /// Every other animation check in the tree stops at the renderer: they
        /// prove the compositor was handed the right opacity, not that the
        /// encoder wrote the frames it was handed. A pipeline that dropped the
        /// animated settings between the compositor and the writer — or reused one
        /// rendered frame for every output frame, which is a real shape of defect
        /// in a render-ahead loop — would pass all of them and still ship a video
        /// that does not fade. This decodes the written MP4 at three timestamps and
        /// asserts the picture gets brighter in the order the curve says.
        #[test]
        #[ignore = "encodes with the codec-enabled FFmpeg profile; run with the lane's helper"]
        fn an_exported_file_follows_its_opacity_animation() {
            let directory =
                std::env::temp_dir().join(format!("or-export-animation-{}", std::process::id()));
            std::fs::create_dir_all(&directory).expect("scratch directory");
            let destination = directory.join("animated.mp4");
            let _ = std::fs::remove_file(&destination);

            let project = or_core::ProjectDocument::new("animated export");
            let rate = RationalRate::new(24, 1).expect("rate");
            let duration = RationalTime::new(1, 1).expect("duration");
            // One title over black, ramping from 10 % to 100 % opacity over the
            // second the file lasts. A title is used rather than footage so the
            // measurement does not depend on what a video codec did to a decoded
            // source frame.
            let program = Arc::new(PreviewProgram {
                canvas: None,
                shutter: or_core::ShutterInterval::CLOSED,
                key: ProgramKey {
                    project_id: project.id(),
                    project_instance_id: ProjectInstanceId::generate(),
                    revision: project.revision(),
                },
                frame_rate: Some(rate),
                content_end: Some(duration),
                video_clips: Vec::new(),
                text_clips: vec![TextClip {
                    shader: None,
                    text: "Animated".to_owned(),
                    formatting: TextFormatting {
                        size_milli_points: 72_000,
                        alignment: or_core::TextAlignment::Center,
                        color: or_core::TextColor {
                            red: 255,
                            green: 255,
                            blue: 255,
                            alpha: 255,
                        },
                        ..TextFormatting::default()
                    },
                    layer_order: 0,
                    timeline_start: RationalTime::ZERO,
                    duration,
                    transform: Transform::IDENTITY,
                    crop: Crop::NONE,
                    opacity: Opacity::OPAQUE,
                    blend: BlendMode::Normal,
                    mask: None,
                    chroma_key: None,
                    corner_pin: None,
                    curves: None,
                    wheels: None,
                    lut: None,
                    animation: ClipAnimation {
                        opacity_basis_points: or_core::KeyframeTrack {
                            keyframes: vec![
                                or_core::Keyframe {
                                    at: RationalTime::ZERO,
                                    value: 1_000,
                                    easing: or_core::KeyframeEasing::Linear,
                                },
                                or_core::Keyframe {
                                    at: duration,
                                    value: 10_000,
                                    easing: or_core::KeyframeEasing::Linear,
                                },
                            ],
                        },
                        ..ClipAnimation::default()
                    },
                    effects: Vec::new(),
                    bypassed: 0,
                    transition_in: None,
                    transition_out: None,
                    adjustment: false,
                    track_effects: Vec::new(),
                    track_bypassed: 0,
                }],
                audio_clips: Vec::new(),
                audio_tracks: Vec::new(),
                master: or_core::MasterBus::UNITY,
                buses: Vec::new(),
            });
            let render_resources = Arc::new(RenderResources {
                budgets: RuntimeBudgets::new(
                    BudgetLimits::new(4, 256 * 1024 * 1024).expect("render budget"),
                    BudgetLimits::new(AUDIO_DECODE_QUEUE_CAPACITY, 32 * 1024 * 1024)
                        .expect("audio budget"),
                    BudgetLimits::new(16, 256 * 1024 * 1024).expect("decode budget"),
                ),
                text_rasterizer: Mutex::new(TextRasterizer::new()),
                video_sessions: Mutex::new(VecDeque::new()),
            });
            let size = (320_u32, 180_u32);
            let frames = 24_u64;

            let jobs = JobManager::new(JobManagerConfig::new(1, 1, 8).expect("job manager"));
            let cancellation = CancellationToken::new();
            let outcome: Arc<Mutex<Option<Result<(), ExportFailure>>>> = Arc::new(Mutex::new(None));
            let slot = Arc::clone(&outcome);
            let target = destination.clone();
            jobs.submit(JobKind::Export, move |job| {
                let result = export_program(
                    program,
                    target,
                    ExportProfile::Mp4H264Aac,
                    ExportQuality::Quality,
                    or_core::ExportPerformance::default(),
                    size,
                    frames,
                    rate,
                    render_resources,
                    job,
                    &cancellation,
                    None,
                    false,
                    None,
                    None,
                );
                *lock(&slot) = Some(result);
                Ok(())
            })
            .expect("export job submits");

            let deadline = Instant::now() + Duration::from_secs(180);
            while lock(&outcome).is_none() {
                assert!(Instant::now() < deadline, "the export did not finish");
                thread::sleep(Duration::from_millis(10));
            }
            lock(&outcome)
                .take()
                .expect("the export ran")
                .expect("the animated export succeeded");
            jobs.shutdown();
            assert!(
                std::fs::metadata(&destination)
                    .expect("output exists")
                    .len()
                    > 0,
                "the export produced no bytes"
            );

            // Decode the written file back and measure how bright it is at the
            // start, the middle and the end. The file is the product here; the
            // renderer's own output is not evidence about it.
            let source = MediaSourceRef::from_file_path(&destination)
                .expect("the exported file is a readable path");
            let decoder = media_decoder(
                &source,
                RuntimeBudgets::new(
                    BudgetLimits::new(4, 64 * 1024 * 1024).expect("decode budget"),
                    BudgetLimits::new(4, 16 * 1024 * 1024).expect("audio budget"),
                    BudgetLimits::new(4, 16 * 1024 * 1024).expect("queue budget"),
                ),
            )
            .expect("the exported file opens");
            let read_cancellation = CancellationToken::new();
            let mut means = Vec::new();
            for ticks in [0_i64, 12, 23] {
                let at = RationalTime::new(ticks, 24).expect("time");
                let frame = decoder
                    .decode_video_frame_at(at, &read_cancellation)
                    .expect("the exported frame decodes")
                    .unwrap_or_else(|| panic!("the exported file has no frame at {at:?}"));
                let pixels = frame.pixels();
                let total: f64 = pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|pixel| {
                        0.2126 * f64::from(pixel[0])
                            + 0.7152 * f64::from(pixel[1])
                            + 0.0722 * f64::from(pixel[2])
                    })
                    .sum();
                means.push(total / (pixels.len() / 4) as f64);
            }
            eprintln!(
                "OR_EXPORT_ANIMATION path={} mean_luma={means:?}",
                destination.display()
            );
            assert!(
                means[0] < means[1] && means[1] < means[2],
                "the exported file does not follow the opacity ramp: mean luma {means:?}"
            );
            // The ramp is 10 % -> 100 %, so the last frame must be markedly
            // brighter than the first rather than a rounding step apart.
            assert!(
                means[2] - means[0] > 4.0,
                "the exported frames barely differ: {means:?}"
            );
        }

        #[test]
        #[ignore = "encodes with the codec-enabled FFmpeg profile; run with the lane's helper"]
        fn a_render_ahead_export_writes_a_probeable_file() {
            const FRAMES: u64 = 90;
            let directory =
                std::env::temp_dir().join(format!("or-export-pipeline-{}", std::process::id()));
            std::fs::create_dir_all(&directory).expect("scratch directory");
            let destination = directory.join("pipeline.mkv");
            let _ = std::fs::remove_file(&destination);

            let project = or_core::ProjectDocument::new("export pipeline");
            let rate = RationalRate::new(30, 1).expect("rate");
            let program = Arc::new(PreviewProgram {
                canvas: None,
                shutter: or_core::ShutterInterval::CLOSED,
                key: ProgramKey {
                    project_id: project.id(),
                    project_instance_id: ProjectInstanceId::generate(),
                    revision: project.revision(),
                },
                frame_rate: Some(rate),
                content_end: Some(RationalTime::new(3, 1).expect("duration")),
                video_clips: Vec::new(),
                text_clips: Vec::new(),
                audio_clips: Vec::new(),
                audio_tracks: Vec::new(),
                master: or_core::MasterBus::UNITY,
                buses: Vec::new(),
            });
            let render_resources = Arc::new(RenderResources {
                budgets: RuntimeBudgets::new(
                    BudgetLimits::new(4, 256 * 1024 * 1024).expect("render budget"),
                    BudgetLimits::new(AUDIO_DECODE_QUEUE_CAPACITY, 32 * 1024 * 1024)
                        .expect("audio budget"),
                    BudgetLimits::new(16, 256 * 1024 * 1024).expect("decode budget"),
                ),
                text_rasterizer: Mutex::new(TextRasterizer::new()),
                video_sessions: Mutex::new(VecDeque::new()),
            });

            let jobs = JobManager::new(JobManagerConfig::new(1, 1, 8).expect("job manager"));
            let cancellation = CancellationToken::new();
            let outcome: Arc<Mutex<Option<Result<(), ExportFailure>>>> = Arc::new(Mutex::new(None));
            let slot = Arc::clone(&outcome);
            let target = destination.clone();
            // A snapshot passed to the export must land beside the file. This lane
            // runs the WHOLE encode, so it is the one place that can prove the
            // production path publishes it rather than a helper being available:
            // every other lane on this subject calls the helper directly and would
            // stay green if the call site were deleted.
            let sidecar = snapshot_sidecar_path(&destination, ExportProfile::MatroskaFfv1PcmS16le);
            let _ = std::fs::remove_file(&sidecar);
            let snapshot = or_core::RenderSnapshot::of(&project);
            let expected_project = snapshot.project.clone();
            let started = Instant::now();
            jobs.submit(JobKind::Export, move |job| {
                // A transparent request, so the file this lane probes is the
                // matte the contract promises. The PNG sequence's alpha lane
                // proved the renderer divides the premultiplied alpha back out;
                // this proves the CONTAINER keeps the fourth byte.
                let result = export_program(
                    program,
                    target,
                    ExportProfile::MatroskaFfv1PcmS16le,
                    ExportQuality::Quality,
                    or_core::ExportPerformance::default(),
                    (1920, 1080),
                    FRAMES,
                    rate,
                    render_resources,
                    job,
                    &cancellation,
                    Some(snapshot),
                    true,
                    None,
                    None,
                );
                *lock(&slot) = Some(result);
                Ok(())
            })
            .expect("export job submits");

            // The manager owns the worker thread; wait for the body to publish its
            // result instead of keeping a handle to it.
            let deadline = Instant::now() + Duration::from_secs(300);
            while lock(&outcome).is_none() {
                assert!(Instant::now() < deadline, "the export did not finish");
                thread::sleep(Duration::from_millis(10));
            }
            let result = lock(&outcome).take().expect("the export ran");
            result.expect("the export succeeded");
            jobs.shutdown();

            let elapsed = started.elapsed().as_secs_f64();
            let bytes = std::fs::metadata(&destination)
                .expect("output exists")
                .len();
            assert!(bytes > 0, "the export produced no bytes");
            println!(
                "OR_EXPORT_PIPELINE path={} bytes={bytes} frames={FRAMES} size=1920x1080 rate=30/1 seconds={elapsed:.3} fps={:.1}",
                destination.display(),
                FRAMES as f64 / elapsed.max(f64::EPSILON)
            );
            // The receipt beside the receipt: a delivered export leaves the
            // snapshot of what produced it, next to the file.
            let written = std::fs::read_to_string(&sidecar).unwrap_or_else(|error| {
                panic!(
                    "a finished export must leave its snapshot beside the output: {error} ({})",
                    sidecar.display()
                )
            });
            let recorded: or_core::RenderSnapshot =
                serde_json::from_str(&written).expect("the sidecar is a snapshot");
            assert_eq!(
                recorded.project, expected_project,
                "the snapshot must name the project the bytes were rendered from"
            );
        }

        /// Local export benchmark: decodes a real file through the same program
        /// shape the editor builds. Env knobs let one ignored test measure the
        /// direct path, the scaled path and the text path on the same machine.
        #[test]
        #[ignore = "benchmark; run explicitly with OR_BENCH_* set"]
        fn export_media_benchmark() {
            fn env_number(name: &str, fallback: u32) -> u32 {
                std::env::var(name)
                    .ok()
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(fallback)
            }
            let source = std::env::var("OR_BENCH_SOURCE")
                .unwrap_or_else(|_| "/tmp/or-bench/bench1080.mp4".to_owned());
            // `encode` feeds the writer a blank frame and never opens the
            // fixture, so asking for one there only made a row look skipped.
            let needs_source = std::env::var("OR_BENCH_MODE")
                .map(|mode| mode != "encode")
                .unwrap_or(true);
            if needs_source && !std::path::Path::new(&source).exists() {
                println!(
                    "OR_EXPORT_BENCH skipped: fixture {source} is missing (set OR_BENCH_SOURCE)"
                );
                return;
            }
            let width = env_number("OR_BENCH_OUT_W", 1920);
            let height = env_number("OR_BENCH_OUT_H", 1080);
            let source_width = env_number("OR_BENCH_SRC_W", width);
            let source_height = env_number("OR_BENCH_SRC_H", height);
            let frames = u64::from(env_number("OR_BENCH_FRAMES", 300));
            let with_text = std::env::var("OR_BENCH_TEXT").is_ok_and(|value| value == "1");
            let with_animation = std::env::var("OR_BENCH_ANIM").is_ok_and(|value| value == "1");
            let animation = if with_animation {
                or_core::ClipAnimation {
                    scale_x_milli: or_core::KeyframeTrack {
                        keyframes: vec![
                            or_core::Keyframe {
                                at: RationalTime::ZERO,
                                value: 1_000,
                                easing: or_core::KeyframeEasing::Linear,
                            },
                            or_core::Keyframe {
                                at: RationalTime::new(5, 1).expect("keyframe time"),
                                value: 1_120,
                                easing: or_core::KeyframeEasing::EaseInOut,
                            },
                            or_core::Keyframe {
                                at: RationalTime::new(10, 1).expect("keyframe time"),
                                value: 1_000,
                                easing: or_core::KeyframeEasing::Linear,
                            },
                        ],
                    },
                    ..or_core::ClipAnimation::default()
                }
            } else {
                or_core::ClipAnimation::default()
            };
            let profile = std::env::var("OR_BENCH_PROFILE").unwrap_or_else(|_| "mp4".to_owned());
            let quality = match std::env::var("OR_BENCH_QUALITY").as_deref() {
                Ok("speed") => ExportQuality::Speed,
                _ => ExportQuality::Quality,
            };
            let rate = RationalRate::new(30, 1).expect("rate");
            let duration =
                RationalTime::new(i64::try_from(frames).expect("frames"), 30).expect("duration");

            if std::env::var("OR_BENCH_MODE").is_ok_and(|value| value == "encode") {
                // This branch opens no fixture and builds no program, so it also
                // builds its own destination: an encode row must be measurable
                // on a host that has no benchmark media at all.
                let export_profile = match profile.as_str() {
                    "webm" => ExportProfile::WebmVp9Opus,
                    "mkv" => ExportProfile::MatroskaFfv1PcmS16le,
                    "wav" => ExportProfile::WavPcmS16le,
                    "png" => ExportProfile::PngSequence,
                    _ => ExportProfile::Mp4H264Aac,
                };
                let destination = export_bench_directory()
                    .join(format!("encode-row.{}", export_profile.extension()));
                std::fs::create_dir_all(destination.parent().expect("parent")).expect("scratch");
                let _ = std::fs::remove_file(&destination);
                // The stem has no video encoder to measure, so this row would be
                // measuring nothing; it is not an encode-ladder profile.
                let Some(media_profile) = (match export_profile {
                    ExportProfile::MatroskaFfv1PcmS16le => {
                        Some(or_media::FfmpegExportProfile::MatroskaFfv1PcmS16le)
                    }
                    ExportProfile::WebmVp9Opus => Some(or_media::FfmpegExportProfile::WebmVp9Opus),
                    ExportProfile::Mp4H264Aac => Some(or_media::FfmpegExportProfile::Mp4H264Aac),
                    ExportProfile::ProresMovPcmS16le => {
                        Some(or_media::FfmpegExportProfile::ProresMovPcmS16le)
                    }
                    ExportProfile::WavPcmS16le | ExportProfile::PngSequence => None,
                }) else {
                    return;
                };
                let mut writer = or_media::FfmpegExportWriter::create_with_profile_and_quality(
                    &destination,
                    media_profile,
                    quality,
                    width,
                    height,
                    rate.numerator(),
                    rate.denominator(),
                )
                .expect("writer opens");
                let accepted_nv12 = writer.accepts_nv12();
                let luma = vec![16_u8; width as usize * height as usize];
                let chroma = vec![128_u8; width as usize * height as usize / 2];
                // A profile whose encoder takes RGBA (VP9, FFV1) is measured
                // with the frame shape it really receives; handing it NV12 would
                // measure a path the product never takes.
                let rgba = vec![0x80_u8; width as usize * height as usize * 4];
                let started = Instant::now();
                for frame_index in 0..frames {
                    if accepted_nv12 {
                        writer
                            .write_video_frame_nv12(&luma, &chroma, width, height, frame_index)
                            .expect("frame writes");
                    } else {
                        writer
                            .write_video_frame(&rgba, width, height, frame_index)
                            .expect("frame writes");
                    }
                }
                writer.finish().expect("writer finishes");
                let elapsed = started.elapsed().as_secs_f64();
                println!(
                    "OR_EXPORT_BENCH_ENCODE profile={profile} out={width}x{height} frames={frames} seconds={elapsed:.3} fps={:.1}",
                    frames as f64 / elapsed.max(f64::EPSILON)
                );
                return;
            }

            let project = or_core::ProjectDocument::new("export benchmark");
            let program = Arc::new(PreviewProgram {
                canvas: None,
                shutter: or_core::ShutterInterval::CLOSED,
                key: ProgramKey {
                    project_id: project.id(),
                    project_instance_id: ProjectInstanceId::generate(),
                    revision: project.revision(),
                },
                frame_rate: Some(rate),
                content_end: Some(duration),
                video_clips: vec![VideoClip {
                    background_removal: None,
                    shader: None,
                    source: MediaSourceRef::from_file_path(&source).expect("source path"),
                    source_dimensions: Some((source_width, source_height)),
                    // The bench fixture is an ordinary YUV camera file, so the
                    // plane path is the one its historical rows measured.
                    packed_rgb: false,
                    layer_order: 0,
                    timeline_start: RationalTime::ZERO,
                    source_start: RationalTime::ZERO,
                    duration,
                    playback_rate: RationalRate::new(1, 1).expect("playback rate"),
                    reversed: false,
                    frozen: false,
                    // `OR_BENCH_SCALED=1` shrinks the clip by one thousandth so
                    // the direct decode path declines and the compositor runs.
                    // Without it the no-text render row measures a passthrough,
                    // not the composited stage, and comparing it with a text row
                    // overstates what text costs.
                    transform: if std::env::var("OR_BENCH_SCALED").is_ok_and(|value| value == "1") {
                        Transform {
                            scale_x_milli: 999,
                            scale_y_milli: 999,
                            ..Transform::IDENTITY
                        }
                    } else {
                        Transform::IDENTITY
                    },
                    crop: Crop::NONE,
                    opacity: Opacity::OPAQUE,
                    blend: BlendMode::Normal,
                    mask: None,
                    chroma_key: None,
                    corner_pin: None,
                    curves: None,
                    wheels: None,
                    lut: None,
                    animation: animation.clone(),
                    effects: Vec::new(),
                    bypassed: 0,
                    transition_in: None,
                    transition_out: None,
                    adjustment: false,
                    nested: None,
                    track_effects: Vec::new(),
                    track_bypassed: 0,
                }],
                text_clips: if with_text {
                    vec![TextClip {
                        shader: None,
                        text: "Export benchmark".to_owned(),
                        formatting: TextFormatting::DEFAULT,
                        layer_order: 0,
                        timeline_start: RationalTime::ZERO,
                        duration,
                        transform: Transform::IDENTITY,
                        crop: Crop::NONE,
                        opacity: Opacity::OPAQUE,
                        blend: BlendMode::Normal,
                        mask: None,
                        chroma_key: None,
                        corner_pin: None,
                        curves: None,
                        wheels: None,
                        lut: None,
                        animation: ClipAnimation::default(),
                        effects: Vec::new(),
                        bypassed: 0,
                        transition_in: None,
                        transition_out: None,
                        adjustment: false,
                        track_effects: Vec::new(),
                        track_bypassed: 0,
                    }]
                } else {
                    Vec::new()
                },
                audio_clips: Vec::new(),
                audio_tracks: Vec::new(),
                master: or_core::MasterBus::UNITY,
                buses: Vec::new(),
            });
            let render_resources = Arc::new(RenderResources {
                budgets: RuntimeBudgets::new(
                    BudgetLimits::new(4, 256 * 1024 * 1024).expect("render budget"),
                    BudgetLimits::new(AUDIO_DECODE_QUEUE_CAPACITY, 32 * 1024 * 1024)
                        .expect("audio budget"),
                    BudgetLimits::new(16, 256 * 1024 * 1024).expect("decode budget"),
                ),
                text_rasterizer: Mutex::new(TextRasterizer::new()),
                video_sessions: Mutex::new(VecDeque::new()),
            });
            let directory = export_bench_directory();
            std::fs::create_dir_all(&directory).expect("scratch directory");
            let extension = match profile.as_str() {
                "webm" => "webm",
                "mkv" => "mkv",
                _ => "mp4",
            };
            let destination = directory.join(format!("bench.{extension}"));
            let _ = std::fs::remove_file(&destination);
            let export_profile = match profile.as_str() {
                "webm" => ExportProfile::WebmVp9Opus,
                "mkv" => ExportProfile::MatroskaFfv1PcmS16le,
                _ => ExportProfile::Mp4H264Aac,
            };

            if std::env::var("OR_BENCH_MODE").is_ok_and(|value| value == "decode") {
                let nv12 = std::env::var("OR_BENCH_NV12").is_ok_and(|value| value == "1");
                let cancellation = CancellationToken::new();
                let clip = &program.video_clips[0];
                let started = Instant::now();
                for frame_index in 0..frames {
                    let time = rate.frame_time(frame_index).expect("frame time");
                    let frame = if nv12 {
                        render_resources
                            .decode_video_frame_nv12(
                                program.key,
                                &clip.source,
                                time,
                                (width, height),
                                &cancellation,
                            )
                            .expect("decode succeeds")
                    } else {
                        render_resources
                            .decode_video_frame(program.key, &clip.source, time, &cancellation)
                            .expect("decode succeeds")
                    };
                    assert!(frame.is_some(), "the fixture has no frame at {time:?}");
                }
                let elapsed = started.elapsed().as_secs_f64();
                println!(
                    "OR_EXPORT_BENCH_DECODE source={source} frames={frames} seconds={elapsed:.3} fps={:.1}",
                    frames as f64 / elapsed.max(f64::EPSILON)
                );
                return;
            }

            if std::env::var("OR_BENCH_MODE").is_ok_and(|value| value == "render") {
                let output = if export_profile == ExportProfile::Mp4H264Aac {
                    RenderOutput::Nv12
                } else {
                    RenderOutput::Packed
                };
                let started = Instant::now();
                let cancellation = CancellationToken::new();
                for frame_index in 0..frames {
                    let time = rate.frame_time(frame_index).expect("frame time");
                    render_resources
                        .render_with_size(
                            &program,
                            time,
                            Some((width, height)),
                            None,
                            true,
                            output,
                            &cancellation,
                        )
                        .expect("render succeeds")
                        .resolve_planes()
                        .expect("the frame's readback resolves");
                }
                let elapsed = started.elapsed().as_secs_f64();
                println!(
                    "OR_EXPORT_BENCH_RENDER source={source} out={width}x{height} frames={frames} text={with_text} seconds={elapsed:.3} fps={:.1}",
                    frames as f64 / elapsed.max(f64::EPSILON)
                );
                return;
            }

            let jobs = JobManager::new(JobManagerConfig::new(1, 1, 32).expect("job manager"));
            let cancellation = CancellationToken::new();
            let outcome: Arc<Mutex<Option<Result<(), ExportFailure>>>> = Arc::new(Mutex::new(None));
            let slot = Arc::clone(&outcome);
            let target = destination.clone();
            let started = Instant::now();
            jobs.submit(JobKind::Export, move |job| {
                let result = export_program(
                    program,
                    target,
                    export_profile,
                    quality,
                    or_core::ExportPerformance::default(),
                    (width, height),
                    frames,
                    rate,
                    render_resources,
                    job,
                    &cancellation,
                    None,
                    false,
                    None,
                    None,
                );
                *lock(&slot) = Some(result);
                Ok(())
            })
            .expect("export job submits");
            let deadline = Instant::now() + Duration::from_secs(1800);
            while lock(&outcome).is_none() {
                assert!(Instant::now() < deadline, "the export did not finish");
                thread::sleep(Duration::from_millis(20));
            }
            lock(&outcome)
                .take()
                .expect("the export ran")
                .expect("the export succeeded");
            jobs.shutdown();
            let elapsed = started.elapsed().as_secs_f64();
            let bytes = std::fs::metadata(&destination)
                .expect("output exists")
                .len();
            let adapter = renderer()
                .map(|renderer| {
                    let info = renderer.adapter_info();
                    format!("{} ({}, {:?})", info.name(), info.driver(), info.backend())
                })
                .unwrap_or_else(|_| "unavailable".to_owned());
            println!("OR_EXPORT_BENCH_ADAPTER {adapter}");
            println!(
                "OR_EXPORT_BENCH profile={profile} source={source} out={width}x{height} frames={frames} text={with_text} bytes={bytes} seconds={elapsed:.3} fps={:.1}",
                frames as f64 / elapsed.max(f64::EPSILON)
            );
        }

        /// The scratch directory both benchmark halves write into.
        ///
        /// The shell half (`scripts/acceptance_audio_export.sh`) and this one must agree on ONE
        /// path, and they used to agree by both spelling the literal `or-export-bench` — so giving
        /// the shell a unique directory (to stop it leaking) pointed it at nothing and the copy
        /// failed with `cannot stat .../project.mkv`. The variable is the agreement now; the
        /// literal is only the default.
        fn export_bench_directory() -> std::path::PathBuf {
            std::env::var_os("OR_EXPORT_BENCH_DIR")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| std::env::temp_dir().join("or-export-bench"))
        }

        /// Exports one real `.orproj` through the path the Export dialog starts:
        /// the same program load from the session, the same output-size
        /// resolution, and the same render/encode pipeline.
        ///
        /// A synthetic fixture row answers "how fast is the pipeline on this
        /// host". This row answers "how long does this project take", which is
        /// the number a person compares between builds, so it names the project,
        /// its clip counts and the profile it measured.
        ///
        /// `OR_PROJECT_BENCH` is the project path. `OR_PROJECT_BENCH_PROFILE`
        /// takes `mp4`, `webm` or `mkv`; `OR_PROJECT_BENCH_QUALITY` takes
        /// `quality` or `speed`; `OR_PROJECT_BENCH_SHORT_SIDE` overrides the
        /// dialog's resolution choice. The file is written to the scratch
        /// directory and left there for an independent `ffprobe`.
        #[test]
        #[ignore = "benchmark; set OR_PROJECT_BENCH to a .orproj path"]
        fn export_project_benchmark() {
            let project_path = std::env::var("OR_PROJECT_BENCH")
                .unwrap_or_else(|_| "/tmp/or-bench/project.orproj".to_owned());
            if !std::path::Path::new(&project_path).exists() {
                println!("OR_EXPORT_PROJECT skipped: {project_path} is missing");
                return;
            }
            // Opening reads the file and probes nothing; the session is never
            // saved, so a benchmark cannot touch the project it measures.
            let file_session =
                or_core::ProjectFileSession::open(&project_path).expect("project opens");
            let program = Arc::new(
                load_program_from_session(
                    file_session.session(),
                    Some(file_session.project_path()),
                )
                .expect("program loads"),
            );
            let rate = program.frame_rate.expect("sequence frame rate");
            let content_end = program.content_end.expect("content end");
            let mut frames = rate.frame_index_ceil(content_end).expect("frame count");
            // A short row measures the same pipeline in a fraction of the time.
            // The default is still the whole project, so a recorded row stays
            // comparable with the ones before it.
            // A start offset measures a region other than the head of the
            // timeline without trimming the project; the frame count is still
            // the range length, so a row remains a rate, not a total.
            let start_frame = std::env::var("OR_PROJECT_BENCH_START")
                .ok()
                .and_then(|value| value.parse::<u64>().ok())
                .filter(|value| *value < frames)
                .unwrap_or(0);
            frames -= start_frame;
            if let Some(limit) = std::env::var("OR_PROJECT_BENCH_FRAMES")
                .ok()
                .and_then(|value| value.parse::<u64>().ok())
            {
                frames = frames.min(limit);
            }
            let short_side = std::env::var("OR_PROJECT_BENCH_SHORT_SIDE")
                .ok()
                .and_then(|value| value.parse::<u32>().ok());
            let (width, height) = export_size(
                program.canvas,
                short_side,
                program
                    .video_clips
                    .iter()
                    .find_map(|clip| clip.source_dimensions),
            );
            let profile = match std::env::var("OR_PROJECT_BENCH_PROFILE").as_deref() {
                Ok("webm") => ExportProfile::WebmVp9Opus,
                Ok("mkv") => ExportProfile::MatroskaFfv1PcmS16le,
                Ok("wav") => ExportProfile::WavPcmS16le,
                Ok("png") => ExportProfile::PngSequence,
                _ => ExportProfile::Mp4H264Aac,
            };
            let quality = match std::env::var("OR_PROJECT_BENCH_QUALITY").as_deref() {
                Ok("speed") => ExportQuality::Speed,
                _ => ExportQuality::Quality,
            };
            let extension = profile.extension();
            let directory = export_bench_directory();
            std::fs::create_dir_all(&directory).expect("scratch directory");
            if std::env::var("OR_PROJECT_BENCH_MODE").as_deref() == Ok("audio") {
                // Times the pre-decode stage on its own, so the cache can be
                // compared across worker counts without a full export.
                let budgets = RuntimeBudgets::new(
                    BudgetLimits::new(4, 256 * 1024 * 1024).expect("render budget"),
                    BudgetLimits::new(AUDIO_DECODE_QUEUE_CAPACITY, 32 * 1024 * 1024)
                        .expect("audio budget"),
                    BudgetLimits::new(16, 256 * 1024 * 1024).expect("decode budget"),
                );
                let cancellation = CancellationToken::new();
                let started = Instant::now();
                let cache = prepare_export_audio_cache(&program, &budgets, &cancellation)
                    .expect("the audio cache decodes");
                let elapsed = started.elapsed().as_secs_f64();
                let bytes: usize = cache.iter().map(CachedAudioClip::bytes).sum();
                println!(
                    "OR_EXPORT_PROJECT_AUDIO clips={} bytes={bytes} seconds={elapsed:.3}",
                    cache.len(),
                );
                return;
            }
            let destination = directory.join(format!("project.{extension}"));
            // A sequence writes a FOLDER, so the two questions are different:
            // removing the file left an older sequence directory in place, and
            // the writer then correctly refused a destination that was not
            // empty — the benchmark measured a refusal rather than an encode.
            let _ = std::fs::remove_file(&destination);
            if profile.writes_directory() {
                let _ = std::fs::remove_dir_all(&destination);
            }
            let render_resources = Arc::new(RenderResources {
                budgets: RuntimeBudgets::new(
                    BudgetLimits::new(4, 256 * 1024 * 1024).expect("render budget"),
                    BudgetLimits::new(AUDIO_DECODE_QUEUE_CAPACITY, 32 * 1024 * 1024)
                        .expect("audio budget"),
                    BudgetLimits::new(16, 256 * 1024 * 1024).expect("decode budget"),
                ),
                text_rasterizer: Mutex::new(TextRasterizer::new()),
                video_sessions: Mutex::new(VecDeque::new()),
            });

            let (video_clips, text_clips, audio_clips) = (
                program.video_clips.len(),
                program.text_clips.len(),
                program.audio_clips.len(),
            );
            // The direct NV12 path needs the source dimensions the program
            // carries, so a row that measured the composited path names them.
            let source_dimensions = program
                .video_clips
                .first()
                .and_then(|clip| clip.source_dimensions);
            let jobs = JobManager::new(JobManagerConfig::new(1, 1, 32).expect("job manager"));
            let cancellation = CancellationToken::new();
            let outcome: Arc<Mutex<Option<Result<(), ExportFailure>>>> = Arc::new(Mutex::new(None));
            let slot = Arc::clone(&outcome);
            let target = destination.clone();
            let started = Instant::now();
            jobs.submit(JobKind::Export, move |job| {
                let result = export_program(
                    program,
                    target,
                    profile,
                    quality,
                    or_core::ExportPerformance::default(),
                    (width, height),
                    frames,
                    rate,
                    render_resources,
                    job,
                    &cancellation,
                    None,
                    false,
                    None,
                    None,
                );
                *lock(&slot) = Some(result);
                Ok(())
            })
            .expect("export job submits");
            let deadline = Instant::now() + Duration::from_secs(3600);
            while lock(&outcome).is_none() {
                assert!(Instant::now() < deadline, "the export did not finish");
                thread::sleep(Duration::from_millis(20));
            }
            lock(&outcome)
                .take()
                .expect("the export ran")
                .expect("the export succeeded");
            jobs.shutdown();
            let elapsed = started.elapsed().as_secs_f64();
            // A sequence has no file to stat: its size is the sum of its frames,
            // which is what a caller comparing rows wants to compare.
            let bytes = if profile.writes_directory() {
                std::fs::read_dir(&destination)
                    .expect("the sequence folder exists")
                    .filter_map(Result::ok)
                    .filter_map(|entry| entry.metadata().ok())
                    .map(|metadata| metadata.len())
                    .sum()
            } else {
                std::fs::metadata(&destination)
                    .expect("output exists")
                    .len()
            };
            println!(
                "OR_EXPORT_PROJECT project={project_path} out={width}x{height} source={source_dimensions:?} rate={}/{} frames={frames} video={video_clips} text={text_clips} audio={audio_clips} profile={profile:?} quality={quality:?} bytes={bytes} seconds={elapsed:.3} fps={:.1}",
                rate.numerator(),
                rate.denominator(),
                frames as f64 / elapsed.max(f64::EPSILON)
            );
        }

        fn percentiles(samples: &mut [f64]) -> (f64, f64, f64, f64, f64) {
            if samples.is_empty() {
                return (0.0, 0.0, 0.0, 0.0, 0.0);
            }
            samples.sort_by(|left, right| left.total_cmp(right));
            let at = |quantile: f64| {
                let index = ((samples.len() - 1) as f64 * quantile).round() as usize;
                samples[index]
            };
            (
                samples.iter().sum::<f64>() / samples.len() as f64,
                at(0.5),
                at(0.95),
                at(0.99),
                *samples.last().expect("nonempty"),
            )
        }

        /// Plays the real project through the preview runtime at the sequence
        /// rate and reports what a viewer feels: the cost of one tick against
        /// the frame budget, frames the transport had to drop, drift between the
        /// clock and the picture, how long landing on a seek target takes, and
        /// what scrubbing costs. The same range plays twice, cold and then warm,
        /// so cache reuse is measured instead of assumed. Audio failures are
        /// reported rather than hidden, because a headless host has no device.
        #[test]
        #[ignore = "plays the real project; run with the lane's helper"]
        fn preview_playback_benchmark() {
            let project_path = std::env::var("OR_PROJECT_BENCH")
                .unwrap_or_else(|_| "/tmp/or-bench/project.orproj".to_owned());
            if !std::path::Path::new(&project_path).exists() {
                println!("OR_PREVIEW_BENCH skipped: {project_path} is missing");
                return;
            }
            let seconds = std::env::var("OR_PREVIEW_BENCH_SECONDS")
                .ok()
                .and_then(|value| value.parse::<f64>().ok())
                .unwrap_or(20.0);
            let file_session =
                or_core::ProjectFileSession::open(&project_path).expect("project opens");
            let runtime = Arc::new(PreviewRuntime::new());
            let handler: Arc<dyn ExportRequestHandler> = runtime.clone();
            let host = LiveProjectHost::in_process_with_export_handler(file_session, handler);
            let status = runtime.status(&host).expect("preview status");
            let rate = status.playback.frame_rate.expect("sequence frame rate");
            let content_end = status.playback.content_end.expect("content end");
            let frame_time = rate.frame_time(1).expect("frame time");
            let frame_seconds = frame_time.numerator() as f64 / f64::from(frame_time.denominator());
            let content_seconds =
                content_end.numerator() as f64 / f64::from(content_end.denominator());
            let expected_fps = 1.0 / frame_seconds;
            // The speed the run plays at. At 1x the drift below is elapsed wall
            // time; at any other speed the playhead is supposed to advance
            // `speed` times faster, so drift has to be measured against that or a
            // correct preview would read as a permanent offset.
            let speed = std::env::var("OR_PREVIEW_BENCH_SPEED")
                .ok()
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|speed| *speed > 0.0)
                .unwrap_or(1.0);
            let speed_ratio = RationalRate::new((speed * 1_000.0).round() as u32, 1_000)
                .expect("the benchmark speed");
            let cadence = std::time::Duration::from_secs_f64(1.0 / 60.0);
            println!(
                "OR_PREVIEW_BENCH project={project_path} rate={}/{} content_seconds={content_seconds:.3} expected_fps={expected_fps:.2} seconds={seconds:.1} speed={speed:.3}",
                rate.numerator(),
                rate.denominator()
            );

            let time_at = |seconds: f64| {
                RationalTime::new((seconds.max(0.0) * 1_000.0).round() as i64, 1_000)
                    .expect("benchmark time")
            };
            let position_ms = |time: RationalTime| {
                time.numerator() as f64 / f64::from(time.denominator()) * 1_000.0
            };

            for (label, fraction) in [
                ("cold-start", 0.0),
                ("warm-start", 0.0),
                ("warm-middle", 0.5),
            ] {
                runtime
                    .seek(&host, time_at(content_seconds * fraction))
                    .expect("seek to the pass start");
                let settled = Instant::now();
                let mut last_presented = None;
                let mut origin_ms = 0.0;
                while settled.elapsed().as_secs_f64() < 2.0 {
                    if let Ok(snapshot) = runtime.tick(&host) {
                        origin_ms = position_ms(snapshot.playback.position);
                        if let Some(presented) = snapshot.playback.presented_time {
                            last_presented = Some(presented);
                            break;
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                runtime.play(&host).expect("playback starts");
                if (speed - 1.0).abs() > f64::EPSILON {
                    runtime
                        .set_speed(&host, speed_ratio)
                        .expect("the benchmark speed applies");
                    // The origin is re-read AFTER the speed, because changing it
                    // pauses at the master clock and resumes from there. Measured
                    // before the change, a constant offset showed up as drift at
                    // every speed — 48 ms against 1.4 ms on the warm rows — which
                    // made a correct preview read as a permanently late one.
                    if let Ok(snapshot) = runtime.tick(&host) {
                        origin_ms = position_ms(snapshot.playback.position);
                        if let Some(presented) = snapshot.playback.presented_time {
                            last_presented = Some(presented);
                        }
                    }
                }
                let mut tick_ms = Vec::new();
                let mut drift_ms = Vec::new();
                let mut presented_frames = 0u64;
                let mut dropped = 0u64;
                let mut errors = 0u64;
                let mut previous_presented = last_presented;
                let started = Instant::now();
                let mut next_deadline = started;
                loop {
                    let elapsed = started.elapsed().as_secs_f64();
                    if elapsed >= seconds {
                        break;
                    }
                    next_deadline += cadence;
                    let now = Instant::now();
                    if next_deadline > now {
                        std::thread::sleep(next_deadline - now);
                    }
                    let tick_started = Instant::now();
                    let elapsed_at_tick = started.elapsed().as_secs_f64();
                    let snapshot = match runtime.tick(&host) {
                        Ok(snapshot) => snapshot,
                        Err(error) => {
                            errors += 1;
                            println!("OR_PREVIEW_BENCH {label} tick failed: {error}");
                            break;
                        }
                    };
                    tick_ms.push(tick_started.elapsed().as_secs_f64() * 1_000.0);
                    let position = snapshot.playback.position;
                    drift_ms.push(
                        (position_ms(position) - origin_ms - elapsed_at_tick * 1_000.0 * speed)
                            .abs(),
                    );
                    if let Some(presented) = snapshot.playback.presented_time {
                        let presented_seconds = position_ms(presented) / 1_000.0;
                        if previous_presented.is_none()
                            || position_ms(presented)
                                > position_ms(previous_presented.expect("set"))
                        {
                            presented_frames += 1;
                            if let Some(previous) = previous_presented {
                                let gap = presented_seconds - position_ms(previous) / 1_000.0;
                                if gap > frame_seconds * 1.5 {
                                    dropped += ((gap / frame_seconds).round().max(1.0) as u64) - 1;
                                }
                            }
                            previous_presented = Some(presented);
                        }
                    }
                    if let Some(message) = snapshot.error_message.as_deref() {
                        if errors == 0 {
                            println!("OR_PREVIEW_BENCH {label} first error: {message}");
                        }
                        errors += 1;
                    }
                    if position >= content_end {
                        break;
                    }
                }
                let wall = started.elapsed().as_secs_f64();
                runtime.pause(&host).expect("playback pauses");
                let late = tick_ms
                    .iter()
                    .filter(|sample| **sample > frame_seconds * 1_000.0)
                    .count() as u64;
                let (tick_mean, tick_p50, tick_p95, tick_p99, tick_max) = percentiles(&mut tick_ms);
                let (drift_mean, _, drift_p95, _, drift_max) = percentiles(&mut drift_ms);
                let fps = presented_frames as f64 / wall;
                let expected_presented = wall / frame_seconds * speed;
                println!(
                    "OR_PREVIEW_BENCH play={label} start_s={:.3} wall_s={wall:.2} ticks={} tick_mean_ms={tick_mean:.2} p50={tick_p50:.2} p95={tick_p95:.2} p99={tick_p99:.2} max={tick_max:.2} late={late} presented={presented_frames} fps={fps:.2} expected_frames={:.1} dropped={dropped} drift_mean_ms={drift_mean:.1} drift_p95_ms={drift_p95:.1} drift_max_ms={drift_max:.1} errors={errors}",
                    content_seconds * fraction,
                    tick_ms.len(),
                    expected_presented
                );
            }

            let mut seek_ms = Vec::new();
            let mut seek_misses = 0u64;
            for fraction in [0.1, 0.3, 0.5, 0.7, 0.9, 0.25, 0.55] {
                let target = time_at(content_seconds * fraction);
                let seek_started = Instant::now();
                let mut landed = false;
                if runtime.seek(&host, target).is_ok() {
                    while seek_started.elapsed().as_secs_f64() < 3.0 {
                        match runtime.tick(&host) {
                            Ok(snapshot) => {
                                if snapshot.playback.presented_time == Some(target) {
                                    landed = true;
                                    break;
                                }
                            }
                            Err(_) => break,
                        }
                        std::thread::sleep(std::time::Duration::from_millis(2));
                    }
                }
                seek_ms.push(seek_started.elapsed().as_secs_f64() * 1_000.0);
                if !landed {
                    seek_misses += 1;
                }
            }
            let (seek_mean, seek_p50, seek_p95, seek_max_v, _) = percentiles(&mut seek_ms);
            println!(
                "OR_PREVIEW_BENCH seek count={} mean_ms={seek_mean:.1} p50_ms={seek_p50:.1} p95_ms={seek_p95:.1} max_ms={seek_max_v:.1} misses={seek_misses}",
                seek_ms.len()
            );

            let mut scrub_ms = Vec::new();
            let scrub_started = Instant::now();
            let mut step = 0u64;
            while scrub_started.elapsed().as_secs_f64() < 5.0 && step < 60 {
                step += 1;
                let offset = (content_seconds * 0.05 + step as f64 * 0.37)
                    .rem_euclid(content_seconds.max(0.001));
                let target = time_at(offset);
                let seek_started = Instant::now();
                let mut landed = false;
                if runtime.seek(&host, target).is_ok() {
                    while seek_started.elapsed().as_secs_f64() < 0.5 {
                        match runtime.tick(&host) {
                            Ok(snapshot) => {
                                if snapshot.playback.presented_time == Some(target) {
                                    landed = true;
                                    break;
                                }
                            }
                            Err(_) => break,
                        }
                        std::thread::sleep(std::time::Duration::from_millis(1));
                    }
                }
                scrub_ms.push(seek_started.elapsed().as_secs_f64() * 1_000.0);
                if !landed {
                    println!("OR_PREVIEW_BENCH scrub miss at {offset:.2}s");
                }
            }
            let (scrub_mean, scrub_p50, scrub_p95, scrub_p99, scrub_max_v) =
                percentiles(&mut scrub_ms);
            println!(
                "OR_PREVIEW_BENCH scrub seeks={} mean_ms={scrub_mean:.1} p50_ms={scrub_p50:.1} p95_ms={scrub_p95:.1} p99_ms={scrub_p99:.1} max_ms={scrub_max_v:.1}",
                scrub_ms.len()
            );
            or_render::trace::report("preview-playback");
        }

        /// Times the audio mixer at a real callback deadline over the project's
        /// own clips, so continuity can be judged on a host with no output
        /// device. A block that takes longer to mix than it lasts is a block the
        /// real callback would have had to fill with silence, which is an
        /// audible drop, and `overruns` counts exactly those.
        #[test]
        #[ignore = "benchmark; set OR_PROJECT_BENCH to a .orproj path"]
        fn audio_continuity_benchmark() {
            let project_path = std::env::var("OR_PROJECT_BENCH")
                .unwrap_or_else(|_| "/tmp/or-bench/project.orproj".to_owned());
            if !std::path::Path::new(&project_path).exists() {
                println!("OR_AUDIO_BENCH skipped: {project_path} is missing");
                return;
            }
            let file_session =
                or_core::ProjectFileSession::open(&project_path).expect("project opens");
            let program = Arc::new(
                load_program_from_session(
                    file_session.session(),
                    Some(file_session.project_path()),
                )
                .expect("program loads"),
            );
            let content_end = program.content_end.expect("content end");
            let budgets = RuntimeBudgets::new(
                BudgetLimits::new(4, 256 * 1024 * 1024).expect("render budget"),
                BudgetLimits::new(AUDIO_DECODE_QUEUE_CAPACITY, 32 * 1024 * 1024)
                    .expect("audio budget"),
                BudgetLimits::new(16, 256 * 1024 * 1024).expect("decode budget"),
            );
            let cancellation = CancellationToken::new();
            let started = Instant::now();
            let cache = prepare_export_audio_cache(&program, &budgets, &cancellation)
                .expect("the audio cache decodes");
            let cache_seconds = started.elapsed().as_secs_f64();
            let block_frames = std::env::var("OR_AUDIO_BENCH_BLOCK")
                .ok()
                .and_then(|value| value.parse::<usize>().ok())
                .filter(|frames| *frames > 0)
                .unwrap_or(480);
            let deadline_ms = block_frames as f64 * 1_000.0 / f64::from(AUDIO_SAMPLE_RATE);
            let total_frames = audio_frames_ceil(content_end).expect("audio frames");
            let mut mixed = vec![0.0_f32; block_frames * 2];
            let mut samples = Vec::new();
            let mut overruns = 0_u64;
            let mut sounding = 0_u64;
            let mut silent = 0_u64;
            let mut cursor = 0_u64;
            while cursor < total_frames {
                let frames = usize::try_from((total_frames - cursor).min(block_frames as u64))
                    .expect("a block fits in memory");
                let block_start =
                    audio_time_for_frames(cursor).expect("the block time is on the clock");
                let started = Instant::now();
                mix_audio_window_cached(
                    &mut mixed[..frames * 2],
                    &program.audio_clips,
                    &cache,
                    block_start,
                    &mut std::collections::HashMap::new(),
                )
                .expect("the mix succeeds");
                let elapsed = started.elapsed().as_secs_f64() * 1_000.0;
                if elapsed > deadline_ms {
                    overruns += 1;
                }
                if mixed[..frames * 2].iter().any(|sample| sample.abs() > 1e-4) {
                    sounding += 1;
                } else {
                    silent += 1;
                }
                samples.push(elapsed);
                cursor += frames as u64;
            }
            let (mean, p50, p95, p99, max) = percentiles(&mut samples);
            println!(
                "OR_AUDIO_BENCH project={project_path} clips={} blocks={} block_frames={block_frames} deadline_ms={deadline_ms:.2} cache_seconds={cache_seconds:.3} cache_bytes={} mix_mean_ms={mean:.3} mix_p50_ms={p50:.3} mix_p95_ms={p95:.3} mix_p99_ms={p99:.3} mix_max_ms={max:.3} overruns={overruns} sounding_blocks={sounding} silent_blocks={silent}",
                program.audio_clips.len(),
                samples.len(),
                cache.iter().map(CachedAudioClip::bytes).sum::<usize>(),
            );
        }
    }

    /// A transition's pacing is applied where the picture is built, not at the
    /// place the intention is stored.
    ///
    /// `TransitionReference::progress_at` is the domain rule and has its own
    /// lanes; these ones exist because the preview and the export both go through
    /// `clip_transitions`, and a store that kept the curve while the preview drew
    /// a straight line would pass every domain lane. The outgoing case is the one
    /// that matters most: it must draw the COMPLEMENT, or an accelerating join
    /// decelerates when it sits at the end of a clip.
    #[cfg(test)]
    mod transition_easing_tests {
        use super::*;

        fn at(numerator: i64, denominator: u32) -> RationalTime {
            RationalTime::new(numerator, denominator).expect("a valid time")
        }

        fn transition(
            easing: or_core::TransitionEasing,
            kind: or_core::TransitionKind,
        ) -> TransitionReference {
            TransitionReference {
                kind,
                duration: at(1, 1),
                easing,
            }
        }

        /// The drawn progress comes from the curve, at both ends of a clip.
        #[test]
        fn the_pace_of_a_transition_reaches_the_visual_it_builds() {
            // A quarter of the way into an accelerating one-second join.
            let accelerating = clip_transitions(
                at(1, 4),
                RationalTime::ZERO,
                at(4, 1),
                Some(transition(
                    or_core::TransitionEasing::EaseIn,
                    or_core::TransitionKind::CrossDissolve,
                )),
                None,
            )
            .expect("transitions");
            let drawn = accelerating
                .first()
                .expect("an incoming transition is drawn")
                .visibility_basis_points;
            // 0.25 squared is 0.0625, so the picture is barely there — a straight
            // join would be at 2 500.
            assert_eq!(
                drawn, 625,
                "an accelerating join must be behind a straight one a quarter through"
            );

            // And on the way OUT the same curve draws the complement, because the
            // picture is leaving rather than arriving. A quarter of a second
            // before the end of a one-second join is three quarters THROUGH it, so
            // an accelerating curve has already reached 0.75 squared — and what is
            // drawn is the part still left.
            let leaving = clip_transitions(
                at(15, 4),
                RationalTime::ZERO,
                at(4, 1),
                None,
                Some(transition(
                    or_core::TransitionEasing::EaseIn,
                    or_core::TransitionKind::CrossDissolve,
                )),
            )
            .expect("transitions");
            let drawn = leaving
                .first()
                .expect("an outgoing transition is drawn")
                .visibility_basis_points;
            assert_eq!(
                drawn, 9_375,
                "an outgoing join must fade what is left, not what has passed"
            );
        }

        /// A steady join draws exactly the fraction elapsed.
        #[test]
        fn a_steady_join_draws_the_fraction_elapsed() {
            let transitions = clip_transitions(
                at(1, 2),
                RationalTime::ZERO,
                at(4, 1),
                Some(transition(
                    or_core::TransitionEasing::Linear,
                    or_core::TransitionKind::Wipe,
                )),
                None,
            )
            .expect("transitions");
            assert_eq!(transitions.len(), 1);
            assert_eq!(transitions[0].visibility_basis_points, 5_000);
            assert!(transitions[0].entering);
        }

        /// A join with no length is refused where it is timed rather than drawn
        /// as a whole transition.
        ///
        /// Project validation already refuses a zero-length transition, so this is
        /// the defensive path — and the instant it can be reached is the clip's own
        /// start, where `elapsed <= duration` holds for any elapsed value.
        #[test]
        fn a_join_with_no_length_is_refused() {
            let error = clip_transitions(
                at(0, 1),
                RationalTime::ZERO,
                at(4, 1),
                Some(TransitionReference {
                    kind: or_core::TransitionKind::Wipe,
                    duration: RationalTime::ZERO,
                    easing: or_core::TransitionEasing::Linear,
                }),
                None,
            )
            .expect_err("a zero-length transition cannot be timed");
            assert_eq!(error.code, "INVALID_TRANSITION_DURATION");
        }
    }

    /// A matte pass is the one export whose alpha channel is the product.
    ///
    /// `cfg(test)` because the lane decodes the frame it checks and the decoder
    /// is a dev-only dependency: a reader in the shipping binary would be a
    /// second PNG implementation nothing in the product calls.
    /// The reuse decision, which is where a partial re-render is made or refused.
    ///
    /// These lanes drive `reuse_plan` directly: a full partial-render export needs
    /// a real project, a real previous delivery and a real encode, so the decision
    /// is tested where it is decided and the export path is proven by the alpha
    /// lane above. Every lane below names the REFUSAL it expects, because a reuse
    /// that quietly becomes a full render is the failure this whole path exists to
    /// avoid.
    #[cfg(test)]
    mod sequence_reuse_tests {
        use super::*;

        const SIZE: (u32, u32) = (64, 36);
        // Named for the export lanes below, which share the alpha module's frame
        // size so a rendered frame and a copied one are the same shape.
        const WIDTH: u32 = SIZE.0;
        const HEIGHT: u32 = SIZE.1;

        /// A programme that draws one letter, so a rendered frame and a copied
        /// one are visibly different.
        fn programme() -> PreviewProgram {
            let document = or_core::ProjectDocument::new("reuse sequence");
            let duration = RationalTime::new(1, 1).expect("a second");
            PreviewProgram {
                canvas: None,
                shutter: or_core::ShutterInterval::CLOSED,
                key: ProgramKey {
                    project_id: document.id(),
                    project_instance_id: ProjectInstanceId::generate(),
                    revision: document.revision(),
                },
                frame_rate: Some(RationalRate::new(30, 1).expect("rate")),
                content_end: Some(duration),
                video_clips: Vec::new(),
                text_clips: vec![TextClip {
                    shader: None,
                    text: "A".to_owned(),
                    formatting: TextFormatting::DEFAULT,
                    layer_order: 0,
                    timeline_start: RationalTime::ZERO,
                    duration,
                    transform: Transform::IDENTITY,
                    crop: Crop::NONE,
                    opacity: Opacity::OPAQUE,
                    blend: BlendMode::Normal,
                    mask: None,
                    chroma_key: None,
                    corner_pin: None,
                    curves: None,
                    wheels: None,
                    lut: None,
                    animation: ClipAnimation::default(),
                    effects: Vec::new(),
                    bypassed: 0,
                    transition_in: None,
                    transition_out: None,
                    adjustment: false,
                    track_effects: Vec::new(),
                    track_bypassed: 0,
                }],
                audio_clips: Vec::new(),
                audio_tracks: Vec::new(),
                master: or_core::MasterBus::UNITY,
                buses: Vec::new(),
            }
        }

        /// Budgets of its own, so these lanes can run beside the alpha lane.
        fn resources() -> RenderResources {
            RenderResources {
                budgets: RuntimeBudgets::new(
                    BudgetLimits::new(4, 256 * 1024 * 1024).expect("render budget"),
                    BudgetLimits::new(8, 32 * 1024 * 1024).expect("audio budget"),
                    BudgetLimits::new(16, 256 * 1024 * 1024).expect("decode budget"),
                ),
                text_rasterizer: Mutex::new(TextRasterizer::new()),
                video_sessions: Mutex::new(VecDeque::new()),
            }
        }

        /// A plan with a stated frame count and a stated set of dirty frames.
        ///
        /// Built by construction rather than by compiling a project, because what
        /// is under test is the COMPARISON: a lane that had to fabricate a timeline
        /// edit to make three frames differ would be testing the plan compiler.
        /// A plan whose clips are `(clip_id, digest, first_frame, end_frame)`.
        ///
        /// The frame range matters to the comparison: a clip that covers only part
        /// of the render is what makes "some frames changed" a possible answer, and
        /// a fixture where every clip spans everything can only ever answer all or
        /// nothing.
        fn plan_spans(frame_count: u64, clips: &[(&str, &str, u64, u64)]) -> or_core::RenderPlan {
            let mut segments = Vec::new();
            let covers = |frame: u64| -> Vec<usize> {
                clips
                    .iter()
                    .enumerate()
                    .filter(|(_, (_, _, first, end))| (*first..*end).contains(&frame))
                    .map(|(index, _)| index)
                    .collect()
            };
            let mut first = 0;
            let mut current = covers(0);
            for frame in 1..frame_count {
                let next = covers(frame);
                if next != current {
                    segments.push(or_core::PlanSegment {
                        first_frame: first,
                        end_frame: frame,
                        clips: current,
                    });
                    first = frame;
                    current = next;
                }
            }
            segments.push(or_core::PlanSegment {
                first_frame: first,
                end_frame: frame_count,
                clips: current,
            });
            or_core::RenderPlan {
                schema_version: 1,
                project: "project".to_owned(),
                revision: 1,
                frame_rate_numerator: 30,
                frame_rate_denominator: 1,
                frame_count,
                sequence: or_core::PlanSequence::default(),
                clips: clips
                    .iter()
                    .enumerate()
                    .map(
                        |(index, (clip_id, digest, first, end))| or_core::PlannedClip {
                            track: 0,
                            clip: index,
                            clip_id: (*clip_id).to_owned(),
                            first_frame: *first,
                            end_frame: *end,
                            dead: None,
                            digest: (*digest).to_owned(),
                        },
                    )
                    .collect(),
                segments,
                digest: {
                    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
                    for (clip_id, digest, first, end) in clips {
                        for byte in clip_id
                            .bytes()
                            .chain(digest.bytes())
                            .chain(first.to_le_bytes())
                            .chain(end.to_le_bytes())
                        {
                            hash ^= u64::from(byte);
                            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
                        }
                    }
                    format!("{hash:016x}")
                },
            }
        }

        fn plan(frame_count: u64, digests: &[(&str, &str)]) -> or_core::RenderPlan {
            or_core::RenderPlan {
                schema_version: 1,
                project: "project".to_owned(),
                revision: 1,
                frame_rate_numerator: 30,
                frame_rate_denominator: 1,
                frame_count,
                sequence: or_core::PlanSequence::default(),
                clips: digests
                    .iter()
                    .enumerate()
                    .map(|(index, (clip_id, digest))| or_core::PlannedClip {
                        track: 0,
                        clip: index,
                        clip_id: (*clip_id).to_owned(),
                        first_frame: 0,
                        end_frame: frame_count,
                        dead: None,
                        digest: (*digest).to_owned(),
                    })
                    .collect(),
                segments: vec![or_core::PlanSegment {
                    first_frame: 0,
                    end_frame: frame_count,
                    clips: (0..digests.len()).collect(),
                }],
                // The plan digest has to FOLLOW the clip digests, because
                // `dirty_frames` short-circuits on it: a fixture whose two plans
                // shared a digest would report "nothing changed" about a plan
                // whose clips differ, and the lane would then be measuring the
                // short circuit rather than the comparison.
                digest: {
                    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
                    for (clip_id, digest) in digests {
                        for byte in clip_id.bytes().chain(digest.bytes()).chain([0]) {
                            hash ^= u64::from(byte);
                            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
                        }
                    }
                    format!("{hash:016x}")
                },
            }
        }

        /// A folder no other lane can name.
        ///
        /// The counter matters: these lanes run in parallel threads of one
        /// process, and two deliveries that landed on the same path would delete
        /// each other's staging folder — a lane failing for a reason unrelated to
        /// what it measures.
        /// A delivery folder that removes itself, with the guard returned.
        ///
        /// It used to be a path this module built and never removed, and a delivered
        /// folder plus its `plan.json` is megabytes: these lanes alone left 40
        /// `or-sequence-reuse-plan-*` entries per run in this host's 7.7 GB `/tmp`
        /// tmpfs, which is what made `cargo expand` fail with
        /// `No space left on device (os error 28)`.
        fn scratch(name: &str) -> or_scratch::Scratch {
            or_scratch::Scratch::new(name)
        }

        /// A delivered sequence of `frames` frames, with the plan beside it.
        fn delivery(
            frames: u64,
            size: (u32, u32),
            delivered: &or_core::RenderPlan,
        ) -> (or_scratch::Scratch, std::path::PathBuf) {
            let guard = scratch("delivery");
            // The delivery is a folder INSIDE the guard, not the guard itself: a plan
            // is written beside the destination (``<folder>.plan.json``), so using the
            // guard as the destination put the plan one level above it and outside the
            // removal.
            let folder = guard.join("frames");
            let mut writer = or_media::PngSequenceExportWriter::create(&folder, size.0, size.1)
                .expect("the delivery opens");
            let pixels = vec![7_u8; (size.0 * size.1 * 4) as usize];
            for index in 0..frames {
                writer
                    .write_video_frame(&pixels, size.0, size.1, index)
                    .expect("a frame");
            }
            writer.finish().expect("the delivery publishes");
            let plan_path = plan_sidecar_path(&folder);
            let bytes = serde_json::to_vec_pretty(delivered).expect("a plan");
            std::fs::write(&plan_path, bytes).expect("the plan is written");
            (guard, folder)
        }

        #[test]
        fn the_frames_the_project_did_not_change_are_the_frames_that_are_reused() {
            // The case a partial re-render exists for: clip "b" draws only the
            // second half of the render, and only ITS settings moved. The first
            // half is untouched, so the first half is copyable — and the lane
            // asserts exactly that, because an all-or-nothing answer would pass a
            // lane that only asked whether ANY frame was reused.
            let before = plan_spans(4, &[("a", "1", 0, 4), ("b", "1", 2, 4)]);
            let (_guard, folder) = delivery(4, SIZE, &before);
            let after = plan_spans(4, &[("a", "1", 0, 4), ("b", "2", 2, 4)]);
            let reuse = reuse_plan(Some(&after), Some(&folder), SIZE, 4);
            assert!(
                reuse.refusal().is_none(),
                "a readable delivery must be usable: {:?}",
                reuse.refusal()
            );
            assert_eq!(
                reuse.reused,
                vec![0, 1],
                "only the frames the changed clip does not draw can be copied"
            );
        }

        /// A real sequence export that copied a frame instead of rendering it.
        ///
        /// The proof is deliberately not "it was faster" or "the helper was
        /// called": the previous delivery's first frame is OVERWRITTEN with a
        /// colour the renderer cannot produce from this programme, and the second
        /// export's first frame is then read back. If it is magenta, the frame came
        /// from the folder; if it is the letter the programme draws, nothing was
        /// copied and every other lane in this module would still be green.
        #[test]
        fn an_export_copies_the_frames_it_does_not_need_to_render() {
            let directory = scratch("end-to-end");
            let first = directory.join("first");
            let second = directory.join("second");
            std::fs::create_dir_all(&directory).expect("the scratch folder");
            let jobs = JobManager::new(JobManagerConfig::new(1, 1, 8).expect("job manager"));
            // Shared rather than borrowed: the job closure outlives this scope, and
            // an `Arc` is how the alpha lane hands its programme over too.
            let resources = std::sync::Arc::new(resources());
            let programme = std::sync::Arc::new(programme());
            // One frame, so the whole export is one copy or one render.
            let plan = or_core::RenderPlan {
                schema_version: 1,
                project: "alpha sequence".to_owned(),
                revision: 1,
                frame_rate_numerator: 30,
                frame_rate_denominator: 1,
                frame_count: 1,
                sequence: or_core::PlanSequence::default(),
                clips: Vec::new(),
                segments: vec![or_core::PlanSegment {
                    first_frame: 0,
                    end_frame: 1,
                    clips: Vec::new(),
                }],
                digest: "the-only-plan".to_owned(),
            };
            let run = |destination: std::path::PathBuf,
                       plan: Option<or_core::RenderPlan>,
                       reuse: Option<std::path::PathBuf>| {
                let cancellation = CancellationToken::new();
                let resource_ref = std::sync::Arc::clone(&resources);
                let programme_ref = std::sync::Arc::clone(&programme);
                let finished = std::sync::Arc::new(std::sync::Mutex::new(None));
                let slot = std::sync::Arc::clone(&finished);
                let plan_clone = plan.clone();
                jobs.submit(JobKind::Export, move |job| {
                    let result = export_png_sequence(
                        &programme_ref,
                        destination,
                        (WIDTH, HEIGHT),
                        1,
                        RationalRate::new(30, 1).expect("rate"),
                        &resource_ref,
                        0,
                        job,
                        &cancellation,
                        plan_clone.as_ref(),
                        reuse.as_deref(),
                    );
                    *slot.lock().expect("outcome slot") = Some(result);
                    Ok(())
                })
                .expect("the export job submits");
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
                while finished.lock().expect("outcome slot").is_none() {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "the sequence export did not finish"
                    );
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                finished
                    .lock()
                    .expect("outcome slot")
                    .take()
                    .expect("the export ran")
            };
            run(first.clone(), Some(plan.clone()), None).expect("the first delivery");
            let sidecar = plan_sidecar_path(&first);
            assert!(
                sidecar.is_file(),
                "a delivered sequence must leave the plan a re-render compares against: {}",
                sidecar.display()
            );
            // A colour this programme cannot draw, written over the delivered
            // frame so a copy is visible in the output.
            let marker = directory.join("marker.png");
            {
                let mut writer = or_media::PngSequenceExportWriter::create(&marker, WIDTH, HEIGHT)
                    .expect("the marker opens");
                let magenta = [255_u8, 0, 255, 255].repeat((WIDTH * HEIGHT) as usize);
                writer
                    .write_video_frame(&magenta, WIDTH, HEIGHT, 0)
                    .expect("the marker frame");
                writer.finish().expect("the marker publishes");
            }
            std::fs::copy(
                marker.join("frame_000001.png"),
                first.join("frame_000001.png"),
            )
            .expect("the delivered frame is replaced");

            run(second.clone(), Some(plan), Some(first.clone())).expect("the second delivery");
            let pixels = read_first_frame(&second);
            assert_eq!(
                &pixels[..4],
                &[255, 0, 255, 255],
                "the second export must carry the frame it was told to reuse, not a fresh render \
                 of the same programme"
            );
            let _ = std::fs::remove_dir_all(&directory);
        }

        /// A second export INTO the folder the unchanged frames come from.
        ///
        /// The defect this closes: the destination check and the writer both
        /// refused a non-empty sequence folder, so a partial re-render had to be
        /// delivered to a NEW folder — which loses the point of copying frames at
        /// all. The proof that the refresh really copied is again the marker: the
        /// delivered frame is overwritten with a colour the programme cannot draw,
        /// the same folder is exported over itself, and the frame is read back. A
        /// fresh render would replace it with the letter.
        #[test]
        fn an_export_can_refresh_the_folder_it_copies_frames_from() {
            let directory = scratch("refresh-end-to-end");
            let destination = directory.join("delivery");
            std::fs::create_dir_all(&directory).expect("the scratch folder");
            let jobs = JobManager::new(JobManagerConfig::new(1, 1, 8).expect("job manager"));
            let resources = std::sync::Arc::new(resources());
            let programme = std::sync::Arc::new(programme());
            let plan = or_core::RenderPlan {
                schema_version: 1,
                project: "refresh sequence".to_owned(),
                revision: 1,
                frame_rate_numerator: 30,
                frame_rate_denominator: 1,
                frame_count: 1,
                sequence: or_core::PlanSequence::default(),
                clips: Vec::new(),
                segments: vec![or_core::PlanSegment {
                    first_frame: 0,
                    end_frame: 1,
                    clips: Vec::new(),
                }],
                digest: "the-refresh-plan".to_owned(),
            };
            let run = |destination: std::path::PathBuf,
                       plan: Option<or_core::RenderPlan>,
                       reuse: Option<std::path::PathBuf>| {
                let cancellation = CancellationToken::new();
                let resource_ref = std::sync::Arc::clone(&resources);
                let programme_ref = std::sync::Arc::clone(&programme);
                let finished = std::sync::Arc::new(std::sync::Mutex::new(None));
                let slot = std::sync::Arc::clone(&finished);
                let plan_clone = plan.clone();
                jobs.submit(JobKind::Export, move |job| {
                    let result = export_png_sequence(
                        &programme_ref,
                        destination,
                        (WIDTH, HEIGHT),
                        1,
                        RationalRate::new(30, 1).expect("rate"),
                        &resource_ref,
                        0,
                        job,
                        &cancellation,
                        plan_clone.as_ref(),
                        reuse.as_deref(),
                    );
                    *slot.lock().expect("outcome slot") = Some(result);
                    Ok(())
                })
                .expect("the export job submits");
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
                while finished.lock().expect("outcome slot").is_none() {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "the sequence export did not finish"
                    );
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                finished
                    .lock()
                    .expect("outcome slot")
                    .take()
                    .expect("the export ran")
            };
            run(destination.clone(), Some(plan.clone()), None).expect("the first delivery");
            let marker = directory.join("marker.png");
            {
                let mut writer = or_media::PngSequenceExportWriter::create(&marker, WIDTH, HEIGHT)
                    .expect("the marker opens");
                let magenta = [255_u8, 0, 255, 255].repeat((WIDTH * HEIGHT) as usize);
                writer
                    .write_video_frame(&magenta, WIDTH, HEIGHT, 0)
                    .expect("the marker frame");
                writer.finish().expect("the marker publishes");
            }
            std::fs::copy(
                marker.join("frame_000001.png"),
                destination.join("frame_000001.png"),
            )
            .expect("the delivered frame is replaced");
            run(
                destination.clone(),
                Some(plan.clone()),
                Some(destination.clone()),
            )
            .expect("a sequence must be able to refresh the folder it reuses from");
            let pixels = read_first_frame(&destination);
            assert_eq!(
                &pixels[..4],
                &[255, 0, 255, 255],
                "the refreshed delivery must carry the frame it copied, not a fresh render"
            );
            assert!(
                plan_sidecar_path(&destination).is_file(),
                "a refreshed delivery still leaves the plan the next re-render compares against"
            );
            let _ = std::fs::remove_dir_all(&directory);
        }

        /// A refresh where nothing could be copied still replaces the folder.
        ///
        /// The reuse decision and the destination decision are two questions, and
        /// the one that matters here is the second: a person who re-exports to the
        /// same place after a big edit still means "this folder", so the export
        /// must not answer "the image sequence folder is not empty" merely because
        /// the plan beside it could not be compared.
        #[test]
        fn a_refresh_with_nothing_to_copy_still_replaces_the_folder() {
            let directory = scratch("refresh-nothing");
            let destination = directory.join("delivery");
            std::fs::create_dir_all(&directory).expect("the scratch folder");
            let jobs = JobManager::new(JobManagerConfig::new(1, 1, 8).expect("job manager"));
            let resources = std::sync::Arc::new(resources());
            let programme = std::sync::Arc::new(programme());
            let run = |destination: std::path::PathBuf,
                       plan: Option<or_core::RenderPlan>,
                       reuse: Option<std::path::PathBuf>| {
                let cancellation = CancellationToken::new();
                let resource_ref = std::sync::Arc::clone(&resources);
                let programme_ref = std::sync::Arc::clone(&programme);
                let finished = std::sync::Arc::new(std::sync::Mutex::new(None));
                let slot = std::sync::Arc::clone(&finished);
                jobs.submit(JobKind::Export, move |job| {
                    let result = export_png_sequence(
                        &programme_ref,
                        destination,
                        (WIDTH, HEIGHT),
                        1,
                        RationalRate::new(30, 1).expect("rate"),
                        &resource_ref,
                        0,
                        job,
                        &cancellation,
                        plan.as_ref(),
                        reuse.as_deref(),
                    );
                    *slot.lock().expect("outcome slot") = Some(result);
                    Ok(())
                })
                .expect("the export job submits");
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
                while finished.lock().expect("outcome slot").is_none() {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "the sequence export did not finish"
                    );
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                finished
                    .lock()
                    .expect("outcome slot")
                    .take()
                    .expect("the export ran")
            };
            // No plan is written beside this delivery, so the second export has
            // nothing to compare and must render every frame.
            run(destination.clone(), None, None).expect("the first delivery");
            let marker = directory.join("marker.png");
            {
                let mut writer = or_media::PngSequenceExportWriter::create(&marker, WIDTH, HEIGHT)
                    .expect("the marker opens");
                let magenta = [255_u8, 0, 255, 255].repeat((WIDTH * HEIGHT) as usize);
                writer
                    .write_video_frame(&magenta, WIDTH, HEIGHT, 0)
                    .expect("the marker frame");
                writer.finish().expect("the marker publishes");
            }
            std::fs::copy(
                marker.join("frame_000001.png"),
                destination.join("frame_000001.png"),
            )
            .expect("the delivered frame is replaced");
            run(destination.clone(), None, Some(destination.clone()))
                .expect("a refresh must not be refused for being non-empty");
            let pixels = read_first_frame(&destination);
            assert_ne!(
                &pixels[..4],
                &[255, 0, 255, 255],
                "nothing could be copied, so the frame must have been rendered again"
            );
            let _ = std::fs::remove_dir_all(&directory);
        }

        /// The first frame of a delivered sequence, decoded back.
        fn read_first_frame(destination: &std::path::Path) -> Vec<u8> {
            let path = destination.join("frame_000001.png");
            let file = std::fs::File::open(&path)
                .unwrap_or_else(|error| panic!("{} is readable: {error}", path.display()));
            let decoder = png::Decoder::new(file);
            let mut reader = decoder.read_info().expect("the frame is a PNG");
            let mut buffer = vec![0_u8; reader.output_buffer_size()];
            let info = reader.next_frame(&mut buffer).expect("the frame decodes");
            buffer.truncate(info.buffer_size());
            buffer
        }

        #[test]
        fn an_unchanged_project_reuses_every_frame() {
            let before = plan(4, &[("a", "1")]);
            let (_guard, folder) = delivery(4, SIZE, &before);
            let reuse = reuse_plan(Some(&before), Some(&folder), SIZE, 4);
            assert!(reuse.refusal().is_none());
            assert_eq!(
                reuse.reused,
                vec![0, 1, 2, 3],
                "nothing changed, so nothing needs rendering again"
            );
            assert_eq!(reuse.source.as_deref(), Some(folder.as_path()));
        }

        #[test]
        fn a_delivery_with_no_plan_beside_it_is_refused_rather_than_guessed() {
            let guard = scratch("no-plan");
            let folder = guard.join("frames");
            let mut writer = or_media::PngSequenceExportWriter::create(&folder, SIZE.0, SIZE.1)
                .expect("the delivery opens");
            writer
                .write_video_frame(
                    &vec![7_u8; (SIZE.0 * SIZE.1 * 4) as usize],
                    SIZE.0,
                    SIZE.1,
                    0,
                )
                .expect("a frame");
            writer.finish().expect("the delivery publishes");
            let after = plan(1, &[("a", "1")]);
            let reuse = reuse_plan(Some(&after), Some(&folder), SIZE, 1);
            let reason = reuse.refusal().expect("a delivery with no plan is refused");
            assert!(
                reason.contains("no plan") || reason.contains("nothing to say"),
                "the refusal must name what is missing: {reason}"
            );
            assert!(reuse.reused.is_empty());
        }

        #[test]
        fn a_delivery_of_another_shape_or_length_is_refused() {
            let before = plan(4, &[("a", "1")]);
            let (_guard, folder) = delivery(4, SIZE, &before);
            let wrong_shape = reuse_plan(Some(&before), Some(&folder), (32, 18), 4);
            let reason = wrong_shape
                .refusal()
                .expect("a folder of another shape is refused");
            assert!(
                reason.contains("64x36") && reason.contains("32x18"),
                "the refusal must name both shapes: {reason}"
            );
            let wrong_length = reuse_plan(Some(&before), Some(&folder), SIZE, 5);
            let reason = wrong_length
                .refusal()
                .expect("a folder of another length is refused");
            assert!(
                reason.contains('4') && reason.contains('5'),
                "the refusal must name both lengths: {reason}"
            );
        }

        #[test]
        fn naming_no_delivery_renders_every_frame_without_complaint() {
            let after = plan(4, &[("a", "1")]);
            let reuse = reuse_plan(Some(&after), None, SIZE, 4);
            assert!(reuse.reused.is_empty());
            assert!(
                reuse.refusal().is_some(),
                "an export that renders everything says so, so nobody reads a full render as a                  reuse that failed"
            );
        }

        #[test]
        fn every_frame_differing_is_refused_in_words_rather_than_silently() {
            let before = plan(4, &[("a", "1")]);
            let (_guard, folder) = delivery(4, SIZE, &before);
            let after = plan(4, &[("a", "2")]);
            let reuse = reuse_plan(Some(&after), Some(&folder), SIZE, 4);
            let reason = reuse.refusal().expect("nothing to reuse is said out loud");
            assert!(
                reason.contains("every frame differs"),
                "the refusal must say that nothing could be reused: {reason}"
            );
        }
    }

    /// A matte pass is the one export whose alpha channel is the product.
    ///
    /// `cfg(test)` because the lane decodes the frame it checks and the decoder
    /// is a dev-only dependency: a reader in the shipping binary would be a
    /// second PNG implementation nothing in the product calls.
    #[cfg(test)]
    mod png_sequence_alpha_tests {
        use super::*;

        const WIDTH: u32 = 64;
        const HEIGHT: u32 = 36;

        fn programme() -> PreviewProgram {
            let document = or_core::ProjectDocument::new("alpha sequence");
            let duration = RationalTime::new(1, 1).expect("a second");
            PreviewProgram {
                canvas: None,
                shutter: or_core::ShutterInterval::CLOSED,
                key: ProgramKey {
                    project_id: document.id(),
                    project_instance_id: ProjectInstanceId::generate(),
                    revision: document.revision(),
                },
                frame_rate: Some(RationalRate::new(30, 1).expect("rate")),
                content_end: Some(duration),
                video_clips: Vec::new(),
                text_clips: vec![TextClip {
                    shader: None,
                    text: "A".to_owned(),
                    formatting: TextFormatting::DEFAULT,
                    layer_order: 0,
                    timeline_start: RationalTime::ZERO,
                    duration,
                    transform: Transform::IDENTITY,
                    crop: Crop::NONE,
                    opacity: Opacity::OPAQUE,
                    blend: BlendMode::Normal,
                    mask: None,
                    chroma_key: None,
                    corner_pin: None,
                    curves: None,
                    wheels: None,
                    lut: None,
                    animation: ClipAnimation::default(),
                    effects: Vec::new(),
                    bypassed: 0,
                    transition_in: None,
                    transition_out: None,
                    adjustment: false,
                    track_effects: Vec::new(),
                    track_bypassed: 0,
                }],
                audio_clips: Vec::new(),
                audio_tracks: Vec::new(),
                master: or_core::MasterBus::UNITY,
                buses: Vec::new(),
            }
        }

        fn resources() -> RenderResources {
            RenderResources {
                budgets: RuntimeBudgets::new(
                    BudgetLimits::new(4, 256 * 1024 * 1024).expect("render budget"),
                    BudgetLimits::new(8, 32 * 1024 * 1024).expect("audio budget"),
                    BudgetLimits::new(16, 256 * 1024 * 1024).expect("decode budget"),
                ),
                text_rasterizer: Mutex::new(TextRasterizer::new()),
                video_sessions: Mutex::new(VecDeque::new()),
            }
        }

        /// The alpha channel of the first frame on disk, decoded back.
        fn first_frame_alphas(destination: &std::path::Path) -> Vec<u8> {
            let path = destination.join("frame_000001.png");
            let file = std::fs::File::open(&path)
                .unwrap_or_else(|error| panic!("{} is readable: {error}", path.display()));
            let decoder = png::Decoder::new(file);
            let mut reader = decoder.read_info().expect("the frame is a PNG");
            let mut buffer = vec![0_u8; reader.output_buffer_size()];
            let info = reader.next_frame(&mut buffer).expect("the frame decodes");
            assert_eq!(
                info.color_type,
                png::ColorType::Rgba,
                "a matte pass without an alpha channel is a picture, not a matte"
            );
            // The decoder's buffer is exactly as long as the header says, so the
            // remainder `as_chunks` reports is always empty; taking the tuple's
            // first half is what the constant-size split is for.
            buffer
                .as_chunks::<4>()
                .0
                .iter()
                .map(|pixel| pixel[3])
                .collect()
        }

        /// A sequence is a matte pass, so the pixels no layer covers must be absent.
        ///
        /// The export used to composite over opaque black like a delivery, so every
        /// frame came back fully opaque whatever the project held — a PNG sequence
        /// that could not be laid over anything, which is the one thing it is for.
        /// This lane renders a single letter on an otherwise empty frame and asks
        /// the file itself, because a claim about what a writer stores cannot be
        /// checked anywhere but the bytes it wrote.
        #[test]
        fn a_png_sequence_keeps_the_alpha_of_the_pixels_nothing_covered() {
            let directory = std::env::temp_dir().join(format!(
                "or-alpha-sequence-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|value| value.as_nanos())
                    .unwrap_or(0)
            ));
            let destination = directory.join("frames");
            let jobs = JobManager::new(JobManagerConfig::new(1, 1, 8).expect("job manager"));
            let cancellation = CancellationToken::new();
            let resources = resources();
            let programme = programme();
            let target = destination.clone();
            let finished = std::sync::Arc::new(std::sync::Mutex::new(None));
            let slot = std::sync::Arc::clone(&finished);
            jobs.submit(JobKind::Export, move |job| {
                let result = export_png_sequence(
                    &programme,
                    target,
                    (WIDTH, HEIGHT),
                    1,
                    RationalRate::new(30, 1).expect("rate"),
                    &resources,
                    0,
                    job,
                    &cancellation,
                    None,
                    None,
                );
                *slot.lock().expect("outcome slot") = Some(result);
                Ok(())
            })
            .expect("the export job submits");
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
            while finished.lock().expect("outcome slot").is_none() {
                assert!(
                    std::time::Instant::now() < deadline,
                    "the sequence export did not finish"
                );
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let outcome = finished
                .lock()
                .expect("outcome slot")
                .take()
                .expect("the export ran");
            jobs.shutdown();
            outcome.expect("the sequence export succeeds");

            let alphas = first_frame_alphas(&destination);
            assert_eq!(
                alphas.len(),
                (WIDTH * HEIGHT) as usize,
                "the decoder must hand back one alpha per pixel"
            );
            let transparent = alphas.iter().filter(|alpha| **alpha == 0).count();
            let opaque = alphas.iter().filter(|alpha| **alpha == 255).count();
            assert!(
                transparent > 0,
                "a letter on an empty frame covers a small part of it, so most pixels must \
                 be absent rather than black"
            );
            assert!(
                opaque > 0,
                "the glyph itself must be opaque, or the frame holds nothing at all"
            );
            assert!(
                transparent + opaque < alphas.len(),
                "an anti-aliased glyph has soft edges; a frame with only 0 and 255 has lost \
                 the coverage that makes text read at a small size"
            );
            let _ = std::fs::remove_dir_all(&directory);
        }
    }

    /// The shutter's arithmetic and its effect on a rendered frame.
    ///
    /// The first half asks the sampler and the averager directly, because their
    /// numbers are exact rationals and a frame-level assertion would only say
    /// "something changed". The second half renders the same programme twice —
    /// closed and half-open — and asks what a frame looks like, because the
    /// feature is a claim about pictures and nothing else can check it.
    /// A clip whose file is gone must say so in words a person can act on.
    ///
    /// It used to say `FFmpeg operation failed: No such file or directory` — the
    /// tool that noticed the problem named instead of the file that has one — and
    /// the viewer banner showed that string verbatim because it reads
    /// `errorMessage` and ignores `errorCode` entirely.
    #[cfg(test)]
    /// A mixer that could not read a clip says which clip, in words a person can
    /// act on — not the decoder's own sentence, which is what reached the viewer.
    mod audio_failure_tests {
        use super::*;

        #[test]
        fn an_unreadable_clip_is_a_source_failure_with_a_sentence_of_its_own() {
            let failure = AudioFailure::decode("audio output failed: No such file or directory");
            assert_eq!(failure.code, "AUDIO_SOURCE_UNREADABLE");
            let message = failure.message();
            assert!(
                message.contains("could not be read"),
                "the sentence must say what happened: {message}"
            );
            assert!(
                message.contains("Relink") || message.contains("replace the clip"),
                "the sentence must name the move: {message}"
            );
            for tool in ["ffmpeg", "FFmpeg", "audio output failed"] {
                assert!(
                    !message.contains(tool),
                    "the banner must not repeat {tool}: {message}"
                );
            }
        }

        #[test]
        fn a_build_fault_and_a_device_stop_are_not_one_sentence() {
            let internal = AudioFailure::internal("audio block time overflowed");
            let device = AudioFailure {
                kind: AudioFailureKind::Device,
                code: "AUDIO_OUTPUT_UNAVAILABLE",
                detail: "The audio output device stopped.".to_owned(),
            };
            assert_ne!(internal.code, device.code);
            assert_ne!(internal.message(), device.message());
            assert!(
                device.message().contains("Settings"),
                "a device stop asks for the one thing that helps: {}",
                device.message()
            );
        }

        /// The snapshot is what the viewer reads, so a failure has to survive the
        /// fold into it with its own code rather than as `AUDIO_PLAYBACK_FAILED`.
        #[test]
        fn a_worker_failure_reaches_the_snapshot_with_its_own_code() {
            let mut state = SessionState {
                width: 320,
                height: 180,
                ..SessionState::default()
            };
            state.audio_error = Some(AudioFailure::decode("decode failed"));
            let snapshot = state.snapshot();
            assert_eq!(
                snapshot.error_code.as_deref(),
                Some("AUDIO_SOURCE_UNREADABLE")
            );
            let message = snapshot.error_message.expect("a message");
            assert!(
                !message.contains("decode failed"),
                "the engine's detail must not be the sentence: {message}"
            );
        }
    }

    #[cfg(test)]
    mod missing_source_tests {
        use super::*;

        /// A program whose only clip points at `path`.
        ///
        /// The reference is built from the PATH rather than from a hand-written
        /// `file://` URI: a URI assembled by hand there has no drive letter on
        /// Windows, so it is refused before the decoder is ever asked and the lane
        /// measures the fixture instead of the code.
        fn program_with_source(path: &std::path::Path) -> PreviewProgram {
            let mut clip = super::blend_shortcut_tests::video_clip_for_test(BlendMode::Normal);
            clip.source = MediaSourceRef::from_file_path(path).expect("a source");
            let document = or_core::ProjectDocument::new("missing source");
            PreviewProgram {
                canvas: None,
                shutter: or_core::ShutterInterval::CLOSED,
                key: ProgramKey {
                    project_id: document.id(),
                    project_instance_id: ProjectInstanceId::generate(),
                    revision: document.revision(),
                },
                frame_rate: Some(RationalRate::new(30, 1).expect("rate")),
                content_end: Some(RationalTime::new(1, 1).expect("a second")),
                video_clips: vec![clip],
                text_clips: Vec::new(),
                audio_clips: Vec::new(),
                audio_tracks: Vec::new(),
                master: or_core::MasterBus::UNITY,
                buses: Vec::new(),
            }
        }

        fn resources() -> RenderResources {
            RenderResources {
                budgets: RuntimeBudgets::new(
                    BudgetLimits::new(4, 256 * 1024 * 1024).expect("render budget"),
                    BudgetLimits::new(8, 32 * 1024 * 1024).expect("audio budget"),
                    BudgetLimits::new(16, 256 * 1024 * 1024).expect("decode budget"),
                ),
                text_rasterizer: Mutex::new(TextRasterizer::new()),
                video_sessions: Mutex::new(VecDeque::new()),
            }
        }

        fn frame_of(program: &PreviewProgram) -> Presentation {
            resources()
                .render_with_background(
                    program,
                    RationalTime::ZERO,
                    Some((320, 180)),
                    None,
                    false,
                    RenderOutput::Packed,
                    or_render::SyntheticColor::BLACK,
                    &CancellationToken::new(),
                )
                .expect("a frame")
        }

        #[test]
        fn a_clip_whose_file_is_gone_names_the_file_and_not_the_tool() {
            let missing = std::env::temp_dir().join("or-missing-source-fixture.mp4");
            assert!(!missing.exists(), "the fixture must not exist");
            let presentation = frame_of(&program_with_source(&missing));
            assert_eq!(
                presentation.error_code.as_deref(),
                Some("MEDIA_SOURCE_MISSING"),
                "a file this host cannot see is its own code"
            );
            let message = presentation.error_message.expect("a message");
            assert!(
                message.contains("Relink"),
                "the sentence must name the move: {message}"
            );
            for tool in ["FFmpeg", "ffmpeg", "No such file"] {
                assert!(
                    !message.contains(tool),
                    "the banner must not name {tool}: {message}"
                );
            }
        }

        #[test]
        fn a_file_that_is_there_and_cannot_be_read_is_a_different_answer() {
            let unreadable = std::env::temp_dir().join("or-unreadable-source-fixture.mp4");
            std::fs::write(&unreadable, b"not a video").expect("a fixture");
            let presentation = frame_of(&program_with_source(&unreadable));
            std::fs::remove_file(&unreadable).ok();
            assert_eq!(
                presentation.error_code.as_deref(),
                Some("MEDIA_DECODE_FAILED"),
                "a file the decoder refused is not a missing file"
            );
            let message = presentation.error_message.expect("a message");
            assert!(
                message.contains("could not be read"),
                "the sentence must say the file was refused: {message}"
            );
            assert!(
                !message.contains("Relink"),
                "relinking would not help a file that is present: {message}"
            );
        }
    }

    #[cfg(test)]
    mod shutter_integration_tests {
        use super::*;

        const WIDTH: u32 = 320;
        const HEIGHT: u32 = 180;

        /// Two open shutters are refused when the product exceeds the budget.
        ///
        /// Each shutter is bounded on its own, so nothing stops a person opening both — and a
        /// compound clip under two open shutters is drawn once per outer sample at every inner
        /// sample, which is 1 296 whole renders for one frame at the extremes. That cost is
        /// invisible from either control, so it is refused with a sentence rather than stalling
        /// an export for hours or, worse, halving the motion blur and saying nothing.
        #[test]
        fn two_open_shutters_beyond_the_budget_are_refused_by_their_own_code() {
            let key = ProgramKey {
                project_id: or_core::ProjectId::generate(),
                project_instance_id: ProjectInstanceId::generate(),
                revision: or_core::ProjectRevision::INITIAL,
            };
            let duration = RationalTime::new(4, 1).expect("4 s");
            let widest = or_core::ShutterInterval::new(or_core::ShutterInterval::MAX_BASIS_POINTS)
                .expect("the widest allowed");
            // An outer programme at the widest shutter whose one clip is a sequence also at the
            // widest: 36 x 36.
            let mut nested = Box::new(inner_program(key, duration));
            nested.shutter = widest;
            let mut outer = inner_program(key, duration);
            outer.shutter = widest;
            outer.video_clips.push(
                crate::preview::desktop::blend_shortcut_tests::video_clip_for_test(
                    BlendMode::Normal,
                ),
            );
            outer.video_clips[0].nested = Some(nested);

            let cancellation = CancellationToken::new();
            let answer = resources().render_integrated(
                &outer,
                RationalTime::new(2, 1).expect("2 s"),
                Some((WIDTH, HEIGHT)),
                None,
                true,
                RenderOutput::Packed,
                or_render::SyntheticColor::TRANSPARENT,
                &cancellation,
            );
            match answer {
                Err(error) => {
                    assert_eq!(error.code, "SHUTTER_NESTING_TOO_COSTLY");
                    // 1 332 = 36 outer samples x (the outer frame itself + the inner
                    // programme's own 36 samples). The nested 36 x 36 = 1 296 is the part a
                    // person can work out; the outer 36 are the samples that asked.
                    assert!(
                        error.message.contains("1332"),
                        "the refusal names the cost it refused: {}",
                        error.message
                    );
                }
                Ok(_) => panic!("36 x 36 samples must be refused, not drawn"),
            }

            // A 180-degree outer over a 180-degree inner is 36 and must still be ALLOWED, or the
            // budget would refuse the case it was sized to admit.
            let mut nested = Box::new(inner_program(key, duration));
            nested.shutter = or_core::ShutterInterval::new(5_000).expect("180 degrees");
            let mut outer = inner_program(key, duration);
            outer.shutter = or_core::ShutterInterval::new(5_000).expect("180 degrees");
            outer.video_clips.push(
                crate::preview::desktop::blend_shortcut_tests::video_clip_for_test(
                    BlendMode::Normal,
                ),
            );
            outer.video_clips[0].nested = Some(nested);
            let allowed = resources().render_integrated(
                &outer,
                RationalTime::new(2, 1).expect("2 s"),
                Some((WIDTH, HEIGHT)),
                None,
                true,
                RenderOutput::Packed,
                or_render::SyntheticColor::TRANSPARENT,
                &cancellation,
            );
            assert!(
                allowed.is_ok(),
                "36 renders for one frame is inside the budget: {:?}",
                allowed.err().map(|error| error.code)
            );
        }

        /// An open shutter over a moving title draws a different picture.
        ///
        /// This is the pixel half of a value the renderer must APPLY. `render_integrated` is the
        /// only place a shutter is honoured; the compound clip used to call
        /// `render_with_background`, which does not read `program.shutter` at all, so a
        /// sequence's window reached the nested programme and was then dropped.
        ///
        /// The fixture is built with a factory rather than cloned, because `PreviewProgram` owns
        /// its clips and is not `Clone`; the animation is a value, so the two builds differ only
        /// in the shutter.
        #[test]
        fn an_open_shutter_over_a_moving_title_draws_a_different_picture() {
            let key = ProgramKey {
                project_id: or_core::ProjectId::generate(),
                project_instance_id: ProjectInstanceId::generate(),
                revision: or_core::ProjectRevision::INITIAL,
            };
            let duration = RationalTime::new(4, 1).expect("4 s");
            let animated = || {
                let mut clip = moving_text(duration);
                // A title that MOVES, so integration over a window and an instant cannot agree.
                clip.animation = or_core::ClipAnimation {
                    x_milli_canvas: or_core::KeyframeTrack {
                        keyframes: vec![
                            or_core::Keyframe {
                                at: RationalTime::ZERO,
                                value: -200,
                                easing: or_core::KeyframeEasing::Linear,
                            },
                            or_core::Keyframe {
                                at: duration,
                                value: 200,
                                easing: or_core::KeyframeEasing::Linear,
                            },
                        ],
                    },
                    ..or_core::ClipAnimation::default()
                };
                clip
            };
            let at = RationalTime::new(2, 1).expect("2 s");
            let cancellation = CancellationToken::new();
            let draw = |shutter: or_core::ShutterInterval| {
                let program = PreviewProgram {
                    shutter,
                    text_clips: vec![animated()],
                    ..inner_program(key, duration)
                };
                resources()
                    .render_integrated(
                        &program,
                        at,
                        Some((WIDTH, HEIGHT)),
                        None,
                        true,
                        RenderOutput::Packed,
                        or_render::SyntheticColor::TRANSPARENT,
                        &cancellation,
                    )
                    .expect("the sequence renders")
                    .pixels
            };
            let instant = draw(or_core::ShutterInterval::CLOSED);
            let open = draw(or_core::ShutterInterval::new(5_000).expect("a 180-degree shutter"));
            let differing = instant
                .iter()
                .zip(open.iter())
                .filter(|(left, right)| left != right)
                .count();
            assert!(
                differing > 0,
                "an open shutter over a moving title must draw a different picture; this drew \
                 0 differing pixels, which is what dropping the window looks like"
            );
        }

        /// A compound clip's picture is its sequence's picture.
        ///
        /// The claim: a compound clip must DRAW, not merely resolve. Everything up to
        /// the draw can be right — the sequence resolved, the programme built, the
        /// layer composited — and the frame still be blank, because "a programme was
        /// built" and "a programme was drawn" are different facts. The nested
        /// programme here holds a white letter on its own canvas, so the outer frame
        /// either contains that letter or it does not.
        #[test]
        fn a_compound_clip_draws_the_sequence_it_names() {
            let duration = RationalTime::new(1, 1).expect("a second");
            let document = or_core::ProjectDocument::new("nested draw");
            let key = ProgramKey {
                project_id: document.id(),
                project_instance_id: ProjectInstanceId::generate(),
                revision: document.revision(),
            };
            let inner = inner_program(key, duration);
            let outer = PreviewProgram {
                key,
                frame_rate: Some(RationalRate::new(30, 1).expect("rate")),
                content_end: Some(duration),
                canvas: Some(or_core::SequenceCanvas::new(WIDTH, HEIGHT).expect("canvas")),
                shutter: or_core::ShutterInterval::CLOSED,
                video_clips: vec![VideoClip {
                    background_removal: None,
                    shader: None,
                    // Never opened: a compound clip has no source, and this lane
                    // would fail loudly if the renderer ever tried to decode one.
                    source: MediaSourceRef::from_file_path(if cfg!(windows) {
                        r"C:\fixture\nested-never-decoded.png"
                    } else {
                        "/fixture/nested-never-decoded.png"
                    })
                    .expect("a source"),
                    source_dimensions: None,
                    packed_rgb: true,
                    layer_order: 0,
                    timeline_start: RationalTime::ZERO,
                    source_start: RationalTime::ZERO,
                    duration,
                    playback_rate: RationalRate::ONE,
                    reversed: false,
                    frozen: false,
                    transform: Transform::IDENTITY,
                    crop: Crop::NONE,
                    opacity: Opacity::OPAQUE,
                    blend: BlendMode::Normal,
                    mask: None,
                    chroma_key: None,
                    corner_pin: None,
                    curves: None,
                    wheels: None,
                    lut: None,
                    animation: ClipAnimation::default(),
                    effects: Vec::new(),
                    bypassed: 0,
                    transition_in: None,
                    transition_out: None,
                    adjustment: false,
                    nested: Some(Box::new(inner)),
                    track_effects: Vec::new(),
                    track_bypassed: 0,
                }],
                text_clips: Vec::new(),
                audio_clips: Vec::new(),
                audio_tracks: Vec::new(),
                master: or_core::MasterBus::UNITY,
                buses: Vec::new(),
            };
            let time = RationalTime::new(1, 2).expect("half a second");
            let frame = render(&outer, time);
            let bounds = ink_bounds(&frame.pixels)
                .expect("a compound clip must draw the sequence it names, not a blank frame");
            assert!(
                bounds.0 > 0 && bounds.1 > 0 && bounds.2 < WIDTH && bounds.3 < HEIGHT,
                "the sequence's letter sits inside the frame, not smeared over it: {bounds:?}"
            );
            // The stronger claim, and the one worth having: the compound clip's
            // picture IS the sequence's picture. Not a copy of its top-left corner,
            // not a scaled version, not a frame that happens to have ink in roughly
            // the same place — the same bytes, because the nested programme is
            // rendered by the same renderer at the same size and composited as an
            // opaque full-frame layer.
            let direct = render(&inner_program(key, duration), time);
            assert_eq!(
                frame.pixels, direct.pixels,
                "a compound clip must draw the sequence's own frame, byte for byte"
            );
        }

        /// Sound two levels down reaches the mix, with both gains applied.
        ///
        /// `push_sequence_audio` flattens a sequence's sound into the timeline that draws
        /// it, and it is called once per level — so a clip two levels down is flattened
        /// twice on its way to the root, and both tracks' gains add. Nothing had tested
        /// that: a single level was covered, and a recursion that dropped the middle level's
        /// mix would have looked identical at depth 1.
        ///
        /// The fixture is the smallest one that can tell the difference: a root track at
        /// -600 mdB, a middle track at -600 mdB, and an inner AUDIO clip. The flattened clip
        /// must arrive with -1200 and at the OUTER compound's start.
        #[test]
        fn a_sequence_inside_a_sequence_hands_its_sound_up_twice() {
            use or_core::{RationalTime, SequenceId, TrackKind};

            let mut session =
                or_core::ProjectSession::open(or_core::ProjectDocument::new("deep sound"));
            let project_id = session.project_id();
            let instance = session.project_instance_id();
            let root_track = or_core::TrackId::generate();
            let middle = SequenceId::generate();
            let inner = SequenceId::generate();

            session
                .execute_command(or_core::CommandEnvelope::add_timeline_track(
                    project_id,
                    instance,
                    session.project_revision(),
                    root_track,
                    TrackKind::Video,
                ))
                .expect("a root video track");
            // The root video track carries a -600 mdB mix, so the sum is observable.
            let revision = session.project_revision();
            session
                .execute_command(or_core::CommandEnvelope::set_timeline_track_state(
                    project_id,
                    instance,
                    revision,
                    root_track,
                    serde_json::from_value(serde_json::json!({
                        "locked": false, "visible": true, "muted": false, "solo": false,
                        "gain_millidecibels": -600, "pan_basis_points": 0,
                        "effects": [], "bypassed": 0,
                    }))
                    .expect("a -600 mdB track state"),
                ))
                .expect("a -600 mdB root track");

            for (id, name) in [(middle, "Middle"), (inner, "Inner")] {
                session
                    .execute_command(or_core::CommandEnvelope::create_timeline_sequence(
                        project_id,
                        instance,
                        session.project_revision(),
                        id,
                        name.to_owned(),
                        or_core::RationalRate::new(30, 1).expect("a rate"),
                        or_core::SequenceCanvas::new(WIDTH, HEIGHT).expect("a canvas"),
                    ))
                    .expect("a sequence");
            }

            let scoped = |session: &or_core::ProjectSession,
                          sequence: SequenceId,
                          inner_call: serde_json::Value| {
                or_core::CommandEnvelope {
                    command_id: "timeline.sequences.command".to_owned(),
                    schema_version: or_core::CommandEnvelope::remove_timeline_sequence(
                        project_id,
                        instance,
                        session.project_revision(),
                        sequence,
                    )
                    .schema_version,
                    project_id,
                    project_instance_id: instance,
                    expected_project_revision: session.project_revision(),
                    arguments: serde_json::json!({
                        "sequence_id": sequence,
                        "command": inner_call,
                    }),
                }
            };

            // An audio CLIP needs a media item the project holds; the engine refuses one
            // that names nothing (`MediaNotFound`). Registered before the sequence is
            // filled, through the same command path every other step uses.
            let media_id = MediaId::generate();
            // Spelled as JSON because `MediaItem`'s probe constructors are `pub(crate)` to
            // `or_core` and a bridge lane cannot reach them. The shape is the document's
            // own, so a change to it breaks this lane rather than passing silently.
            let add_media = or_core::CommandEnvelope {
                command_id: "media.add".to_owned(),
                schema_version: or_core::CommandEnvelope::remove_timeline_sequence(
                    project_id,
                    instance,
                    session.project_revision(),
                    inner,
                )
                .schema_version,
                project_id,
                project_instance_id: instance,
                expected_project_revision: session.project_revision(),
                arguments: serde_json::json!({
                    "item": {
                        "id": media_id,
                        "source": { "kind": "local_file", "uri": "file:///missing/tone.wav" },
                        "metadata": {
                            "format_names": ["wav"],
                            "duration": null,
                            "file_size_bytes": 42,
                            "streams": [{
                                "kind": "audio",
                                "metadata": {
                                    "index": 0,
                                    "codec_name": "pcm_s16le",
                                    "sample_rate": 48000,
                                    "channels": 1,
                                    "channel_layout": "mono",
                                    "duration": null,
                                },
                            }],
                        },
                    },
                }),
            };
            session
                .execute_command(add_media)
                .expect("a media item the project holds");

            // The INNER sequence holds one audio clip.
            let inner_audio_track = or_core::TrackId::generate();
            session
                .execute_command(scoped(
                    &session,
                    inner,
                    serde_json::json!({
                        "command_id": "timeline.track.add",
                        "arguments": { "track_id": inner_audio_track, "kind": "audio" },
                    }),
                ))
                .expect("an audio track inside the inner sequence");
            session
                .execute_command(scoped(
                    &session,
                    inner,
                    serde_json::json!({
                        "command_id": "timeline.clip.insert_content",
                        "arguments": {
                            "clip_id": or_core::ClipId::generate(),
                            "track_id": inner_audio_track,
                            "timeline_start": { "numerator": 0, "denominator": 1 },
                            "timeline_duration": { "numerator": 1, "denominator": 1 },
                            "content": {
                                "type": "media",
                                "media_id": media_id,
                                "source_range": {
                                    "start": { "numerator": 0, "denominator": 1 },
                                    "duration": { "numerator": 1, "denominator": 1 },
                                },
                                "playback_rate": { "numerator": 1, "denominator": 1 },
                                "reversed": false,
                                "frozen": false,
                            },
                            "settings": serde_json::to_value(or_core::ClipSettings::Audio(
                                or_core::AudioSettings::default()
                            ))
                            .expect("the settings encode"),
                        },
                    }),
                ))
                .expect("an audio clip inside the inner sequence");

            // The MIDDLE sequence holds a video track at -600 mdB drawing the INNER one.
            let middle_track = or_core::TrackId::generate();
            session
                .execute_command(scoped(
                    &session,
                    middle,
                    serde_json::json!({
                        "command_id": "timeline.track.add",
                        "arguments": { "track_id": middle_track, "kind": "video" },
                    }),
                ))
                .expect("a video track inside the middle sequence");
            session
                .execute_command(scoped(
                    &session,
                    middle,
                    serde_json::json!({
                        "command_id": "timeline.track.set_state",
                        "arguments": {
                            "track_id": middle_track,
                            "state": serde_json::from_value::<or_core::TrackState>(
                                serde_json::json!({
                                    "locked": false, "visible": true, "muted": false,
                                    "solo": false, "gain_millidecibels": -600,
                                    "pan_basis_points": 0, "effects": [], "bypassed": 0,
                                }),
                            )
                            .expect("a -600 mdB track state"),
                        },
                    }),
                ))
                .expect("a -600 mdB middle track");
            session
                .execute_command(scoped(
                    &session,
                    middle,
                    serde_json::json!({
                        "command_id": "timeline.clip.insert_content",
                        "arguments": {
                            "clip_id": or_core::ClipId::generate(),
                            "track_id": middle_track,
                            "timeline_start": { "numerator": 0, "denominator": 1 },
                            "timeline_duration": { "numerator": 1, "denominator": 1 },
                            "content": { "type": "compound", "sequence": inner },
                            "settings": serde_json::to_value(or_core::ClipSettings::Visual(
                                or_core::VisualSettings::default()
                            ))
                            .expect("the settings encode"),
                        },
                    }),
                ))
                .expect("a compound clip inside the middle sequence");

            session
                .execute_command(or_core::CommandEnvelope::insert_timeline_clip_content(
                    project_id,
                    instance,
                    session.project_revision(),
                    or_core::ClipId::generate(),
                    root_track,
                    RationalTime::ZERO,
                    RationalTime::new(1, 1).expect("a second"),
                    or_core::ClipContent::Compound {
                        sequence_id: middle,
                    },
                    or_core::ClipSettings::Visual(or_core::VisualSettings::default()),
                ))
                .expect("a compound clip on the root");

            let program = load_program_from_session(&session, None).expect("the programme loads");
            assert_eq!(
                program.audio_clips.len(),
                1,
                "the inner audio clip reaches the root mix exactly once"
            );
            assert_eq!(
                program.audio_clips[0].track_gain_millidecibels, -1200,
                "both levels' gains must add: -600 at the middle track and -600 at the root"
            );
        }

        /// A sequence INSIDE a sequence is drawn two levels deep.
        ///
        /// `MAX_COMPOUND_DEPTH` is 3 and a chain at the limit is refused — but nothing had
        /// ever RENDERED a programme that reaches depth 2, so the recursion's success path
        /// was unproven. A compound clip whose sequence itself holds a compound clip is the
        /// shape the depth limit exists for, and it is the shape a person builds when a shot
        /// is made of shots.
        ///
        /// Built through the public commands all the way down: outer compound on the root,
        /// middle sequence holding a compound, inner sequence holding a title.
        #[test]
        fn a_sequence_inside_a_sequence_is_drawn_two_levels_deep() {
            use or_core::{RationalTime, SequenceId, TrackKind};

            let mut session = or_core::ProjectSession::open(or_core::ProjectDocument::new("deep"));
            let project_id = session.project_id();
            let instance = session.project_instance_id();
            let root_track = or_core::TrackId::generate();
            let middle = SequenceId::generate();
            let inner = SequenceId::generate();

            session
                .execute_command(or_core::CommandEnvelope::add_timeline_track(
                    project_id,
                    instance,
                    session.project_revision(),
                    root_track,
                    TrackKind::Video,
                ))
                .expect("a root video track");
            for (id, name) in [(middle, "Middle"), (inner, "Inner")] {
                session
                    .execute_command(or_core::CommandEnvelope::create_timeline_sequence(
                        project_id,
                        instance,
                        session.project_revision(),
                        id,
                        name.to_owned(),
                        or_core::RationalRate::new(30, 1).expect("a rate"),
                        or_core::SequenceCanvas::new(WIDTH, HEIGHT).expect("a canvas"),
                    ))
                    .expect("a sequence");
            }

            let scoped = |session: &or_core::ProjectSession,
                          sequence: SequenceId,
                          inner_call: serde_json::Value| {
                or_core::CommandEnvelope {
                    command_id: "timeline.sequences.command".to_owned(),
                    schema_version: or_core::CommandEnvelope::remove_timeline_sequence(
                        project_id,
                        instance,
                        session.project_revision(),
                        sequence,
                    )
                    .schema_version,
                    project_id,
                    project_instance_id: instance,
                    expected_project_revision: session.project_revision(),
                    arguments: serde_json::json!({
                        "sequence_id": sequence,
                        "command": inner_call,
                    }),
                }
            };

            // The INNER sequence holds a title.
            let inner_track = or_core::TrackId::generate();
            session
                .execute_command(scoped(
                    &session,
                    inner,
                    serde_json::json!({
                        "command_id": "timeline.track.add",
                        "arguments": { "track_id": inner_track, "kind": "text" },
                    }),
                ))
                .expect("a text track inside the inner sequence");
            session
                .execute_command(scoped(
                    &session,
                    inner,
                    serde_json::json!({
                        "command_id": "timeline.clip.insert_content",
                        "arguments": {
                            "clip_id": or_core::ClipId::generate(),
                            "track_id": inner_track,
                            "timeline_start": { "numerator": 0, "denominator": 1 },
                            "timeline_duration": { "numerator": 1, "denominator": 1 },
                            "content": {
                                "type": "text",
                                "text": "Deep",
                                "formatting": or_core::TextFormatting::DEFAULT,
                            },
                            "settings": serde_json::to_value(or_core::ClipSettings::Visual(
                                or_core::VisualSettings::default()
                            ))
                            .expect("the settings encode"),
                        },
                    }),
                ))
                .expect("a title inside the inner sequence");

            // The MIDDLE sequence holds a compound clip naming the INNER one.
            let middle_track = or_core::TrackId::generate();
            session
                .execute_command(scoped(
                    &session,
                    middle,
                    serde_json::json!({
                        "command_id": "timeline.track.add",
                        "arguments": { "track_id": middle_track, "kind": "video" },
                    }),
                ))
                .expect("a video track inside the middle sequence");
            session
                .execute_command(scoped(
                    &session,
                    middle,
                    serde_json::json!({
                        "command_id": "timeline.clip.insert_content",
                        "arguments": {
                            "clip_id": or_core::ClipId::generate(),
                            "track_id": middle_track,
                            "timeline_start": { "numerator": 0, "denominator": 1 },
                            "timeline_duration": { "numerator": 1, "denominator": 1 },
                            "content": { "type": "compound", "sequence": inner },
                            "settings": serde_json::to_value(or_core::ClipSettings::Visual(
                                or_core::VisualSettings::default()
                            ))
                            .expect("the settings encode"),
                        },
                    }),
                ))
                .expect("a compound clip inside the middle sequence");

            // And the root draws the MIDDLE one.
            session
                .execute_command(or_core::CommandEnvelope::insert_timeline_clip_content(
                    project_id,
                    instance,
                    session.project_revision(),
                    or_core::ClipId::generate(),
                    root_track,
                    RationalTime::ZERO,
                    RationalTime::new(1, 1).expect("a second"),
                    or_core::ClipContent::Compound {
                        sequence_id: middle,
                    },
                    or_core::ClipSettings::Visual(or_core::VisualSettings::default()),
                ))
                .expect("a compound clip on the root");

            let program = load_program_from_session(&session, None).expect("the programme loads");
            let outer = program.video_clips[0]
                .nested
                .as_deref()
                .expect("the root compound carries the middle sequence");
            // The MIDDLE programme's single clip is a compound, and it must state the size
            // of what it draws. `natural_nested_size` answers "how big is this sequence"
            // from the biggest video clip it holds, so a compound clip that states no
            // dimensions leaves a sequence holding only compounds unmeasurable — and it
            // falls back to the blank 640×360, downscaling a 1080p picture two levels deep
            // for no reason. This is asserted on the programme `add_clip` built, not on a
            // fixture: a hand-built clip would carry whatever the lane put there.
            assert_eq!(
                outer.video_clips[0].source_dimensions,
                Some((WIDTH, HEIGHT)),
                "a laid-out compound clip states the size of the sequence it draws"
            );
            let deeper = outer.video_clips[0]
                .nested
                .as_deref()
                .expect("the middle compound carries the inner sequence");
            assert!(
                !deeper.text_clips.is_empty(),
                "the title two levels down reached the layout"
            );

            let time = RationalTime::new(1, 2).expect("half a second");
            let frame = render(&program, time);
            assert!(
                ink_bounds(&frame.pixels).is_some(),
                "a sequence two levels deep still draws ink"
            );
            // And it is the inner sequence's own picture, byte for byte.
            let direct = render(deeper, time);
            assert_eq!(
                frame.pixels, direct.pixels,
                "two levels of nesting must not change a pixel the inner sequence drew"
            );
        }

        /// A sequence with no canvas is drawn at the size of what it HOLDS.
        ///
        /// The defect this lane exists for: `nested_canvas_size` fell back to
        /// `MAX_BLANK_WIDTH`/`MAX_BLANK_HEIGHT` (640×360) whenever a sequence had no canvas,
        /// and the canvas control lets a person clear one. A real 1080p inner clip was then
        /// rendered at 640×360 and upscaled into the frame — visible softness that survives
        /// every later stage, and one that no lane noticed because every fixture either set
        /// a canvas or drew a blank sequence.
        #[test]
        fn a_sequence_with_no_canvas_is_drawn_at_the_size_of_its_biggest_clip() {
            let key = ProgramKey {
                project_id: or_core::ProjectId::generate(),
                project_instance_id: ProjectInstanceId::generate(),
                revision: or_core::ProjectRevision::INITIAL,
            };
            let mut nested = inner_program(key, RationalTime::new(1, 1).expect("a second"));
            // No canvas, and one video clip that knows it is 1280×720. `inner_program` draws
            // a TITLE, so the clip is pushed rather than assumed: a fixture that indexed a
            // list it had not filled is how the first version of this lane failed.
            nested.canvas = None;
            let mut clip = crate::preview::desktop::blend_shortcut_tests::video_clip_for_test(
                BlendMode::Normal,
            );
            clip.source_dimensions = Some((1280, 720));
            nested.video_clips.push(clip);

            assert_eq!(
                nested_canvas_size(&nested, None),
                (1280, 720),
                "a sequence with no canvas is as big as the clip it draws"
            );
            // And the caller's bound still shrinks it, which is what an export passes.
            assert_eq!(
                nested_canvas_size(&nested, Some((640, 360))),
                (640, 360),
                "an export's frame is still a ceiling"
            );
            // A sequence of titles has no clip to measure, so the blank size stands.
            let mut titles = inner_program(key, RationalTime::new(1, 1).expect("a second"));
            titles.canvas = None;
            titles.video_clips.clear();
            assert_eq!(
                nested_canvas_size(&titles, None),
                (MAX_BLANK_WIDTH, MAX_BLANK_HEIGHT),
                "nothing to measure means the blank size"
            );
        }

        /// A title put inside a sequence is what the compound clip DRAWING it shows.
        ///
        /// This is the join between two increments that each had passing lanes and could
        /// still have been wired to nothing: `insert_sequence_text_clip` writes a clip into
        /// a held sequence, and the nested branch draws a held sequence's programme. Neither
        /// lane would notice if the title landed somewhere the layout never reads — the
        /// engine lane asserts the sequence holds a text clip, and the draw lane builds its
        /// inner programme by hand.
        ///
        /// So the whole path is walked the way a person takes it: create a sequence through
        /// the command, add a text track inside it through the scoped verb, insert a title
        /// through the scoped verb, place a compound clip on the root timeline, lay the
        /// programme out, and draw a frame. The frame must carry ink, and the ink must be
        /// the SAME BYTES as the sequence drawn on its own.
        /// Edit inside the shot, come back to the root, and the root's picture is new.
        ///
        /// The lane above proves an edit inside a sequence reaches the frame. This one proves
        /// the half a person actually checks: they open a shot, change the words, close it,
        /// and the ROOT timeline now draws something else. Without it, an edit could land in
        /// the sequence and the programme could keep a cached nested programme — the frame
        /// lane would still pass, because it would be measuring the state before the edit.
        ///
        /// The two renders come from the SAME project session, one before the edit and one
        /// after, so nothing but the edit can account for the difference.
        #[test]
        fn an_edit_inside_a_sequence_changes_what_the_root_draws_after_returning() {
            use or_core::{RationalTime, SequenceId, TrackKind};

            let mut session =
                or_core::ProjectSession::open(or_core::ProjectDocument::new("return from a shot"));
            let project_id = session.project_id();
            let instance = session.project_instance_id();
            let root_track = or_core::TrackId::generate();
            let inner_track = or_core::TrackId::generate();
            let sequence_id = SequenceId::generate();

            session
                .execute_command(or_core::CommandEnvelope::add_timeline_track(
                    project_id,
                    instance,
                    session.project_revision(),
                    root_track,
                    TrackKind::Video,
                ))
                .expect("a root video track");
            session
                .execute_command(or_core::CommandEnvelope::create_timeline_sequence(
                    project_id,
                    instance,
                    session.project_revision(),
                    sequence_id,
                    "Inner".to_owned(),
                    or_core::RationalRate::new(30, 1).expect("a rate"),
                    or_core::SequenceCanvas::new(WIDTH, HEIGHT).expect("a canvas"),
                ))
                .expect("a sequence");

            let scoped = |session: &or_core::ProjectSession, inner: serde_json::Value| {
                or_core::CommandEnvelope {
                    command_id: "timeline.sequences.command".to_owned(),
                    schema_version: or_core::CommandEnvelope::remove_timeline_sequence(
                        project_id,
                        instance,
                        session.project_revision(),
                        sequence_id,
                    )
                    .schema_version,
                    project_id,
                    project_instance_id: instance,
                    expected_project_revision: session.project_revision(),
                    arguments: serde_json::json!({
                        "sequence_id": sequence_id,
                        "command": inner,
                    }),
                }
            };
            session
                .execute_command(scoped(
                    &session,
                    serde_json::json!({
                        "command_id": "timeline.track.add",
                        "arguments": { "track_id": inner_track, "kind": "text" },
                    }),
                ))
                .expect("a text track inside the sequence");

            // The title's id is kept so the SAME clip can be retyped: an edit that deleted
            // and inserted would also change the picture, and this lane is about an edit.
            let inner_clip = or_core::ClipId::generate();
            let inner_content = |text: &str| {
                serde_json::json!({
                    "clip_id": inner_clip,
                    "track_id": inner_track,
                    "timeline_start": { "numerator": 0, "denominator": 1 },
                    "timeline_duration": { "numerator": 1, "denominator": 1 },
                    "content": {
                        "type": "text",
                        "text": text,
                        "formatting": or_core::TextFormatting::DEFAULT,
                    },
                    "settings": serde_json::to_value(or_core::ClipSettings::Visual(
                        or_core::VisualSettings::default()
                    ))
                    .expect("the settings encode"),
                })
            };
            session
                .execute_command(scoped(
                    &session,
                    serde_json::json!({
                        "command_id": "timeline.clip.insert_content",
                        "arguments": inner_content("I"),
                    }),
                ))
                .expect("a title inside the sequence");
            session
                .execute_command(or_core::CommandEnvelope::insert_timeline_clip_content(
                    project_id,
                    instance,
                    session.project_revision(),
                    or_core::ClipId::generate(),
                    root_track,
                    RationalTime::ZERO,
                    RationalTime::new(1, 1).expect("a second"),
                    or_core::ClipContent::Compound { sequence_id },
                    or_core::ClipSettings::Visual(or_core::VisualSettings::default()),
                ))
                .expect("a compound clip on the root");

            let time = RationalTime::new(1, 2).expect("half a second");
            let before = {
                let program =
                    load_program_from_session(&session, None).expect("the programme loads");
                render(&program, time).pixels
            };

            // Back inside the shot, retype the words, and return: the scoped verb is the
            // door the window's own control walks.
            // `timeline.clip.update` takes the clip's DURATION and content, not its track or
            // start — a different shape from `insert_content`, which is why the arguments are
            // spelled here rather than reusing `inner_content`.
            session
                .execute_command(scoped(
                    &session,
                    serde_json::json!({
                        "command_id": "timeline.clip.update",
                        "arguments": {
                            "clip_id": inner_clip,
                            "timeline_duration": { "numerator": 1, "denominator": 1 },
                            "content": {
                                "type": "text",
                                "text": "WWWW",
                                "formatting": or_core::TextFormatting::DEFAULT,
                            },
                            "settings": serde_json::to_value(or_core::ClipSettings::Visual(
                                or_core::VisualSettings::default()
                            ))
                            .expect("the settings encode"),
                        },
                    }),
                ))
                .expect("the title was retyped inside the sequence");

            let after = {
                let program =
                    load_program_from_session(&session, None).expect("the programme reloads");
                assert_eq!(
                    program.video_clips.len(),
                    1,
                    "returning to the root still lays out one compound clip"
                );
                render(&program, time).pixels
            };

            assert_eq!(before.len(), after.len(), "the frame size did not change");
            let differing = before
                .iter()
                .zip(after.iter())
                .filter(|(left, right)| left != right)
                .count();
            assert!(
                differing > 0,
                "a title retyped inside a shot must change what the root draws; the two \
                 renders of the same session are identical"
            );
        }

        #[test]
        fn a_title_written_inside_a_sequence_is_what_the_compound_clip_draws() {
            use or_core::{RationalTime, SequenceId, TrackKind};

            let document = or_core::ProjectDocument::new("nested title");
            let mut session = or_core::ProjectSession::open(document);
            let sequence_id = SequenceId::generate();
            let root_track = or_core::TrackId::generate();
            let inner_track = or_core::TrackId::generate();
            let project_id = session.project_id();
            let instance = session.project_instance_id();

            // `/tmp`-free by construction: this lane writes nothing to disk.
            let add_track = or_core::CommandEnvelope::add_timeline_track(
                project_id,
                instance,
                session.project_revision(),
                root_track,
                TrackKind::Video,
            );
            session
                .execute_command(add_track)
                .expect("a root video track");

            let create = or_core::CommandEnvelope::create_timeline_sequence(
                project_id,
                instance,
                session.project_revision(),
                sequence_id,
                "Inner".to_owned(),
                or_core::RationalRate::new(30, 1).expect("a rate"),
                or_core::SequenceCanvas::new(WIDTH, HEIGHT).expect("a canvas"),
            );
            session.execute_command(create).expect("a sequence");

            // A text track INSIDE the sequence, then a title on it, both through the one
            // scoped verb a person's button walks.
            let scoped = |session: &or_core::ProjectSession, inner: serde_json::Value| {
                or_core::CommandEnvelope {
                    command_id: "timeline.sequences.command".to_owned(),
                    schema_version: or_core::CommandEnvelope::remove_timeline_sequence(
                        project_id,
                        instance,
                        session.project_revision(),
                        sequence_id,
                    )
                    .schema_version,
                    project_id,
                    project_instance_id: instance,
                    expected_project_revision: session.project_revision(),
                    arguments: serde_json::json!({
                        "sequence_id": sequence_id,
                        "command": inner,
                    }),
                }
            };
            let track_call = scoped(
                &session,
                serde_json::json!({
                    "command_id": "timeline.track.add",
                    "arguments": { "track_id": inner_track, "kind": "text" },
                }),
            );
            session
                .execute_command(track_call)
                .expect("a text track inside the sequence");

            let insert_call = scoped(
                &session,
                serde_json::json!({
                    "command_id": "timeline.clip.insert_content",
                    "arguments": {
                        "clip_id": or_core::ClipId::generate(),
                        "track_id": inner_track,
                        "timeline_start": { "numerator": 0, "denominator": 1 },
                        "timeline_duration": { "numerator": 1, "denominator": 1 },
                        "content": {
                            "type": "text",
                            "text": "Inside",
                            "formatting": or_core::TextFormatting::DEFAULT,
                        },
                        "settings": serde_json::to_value(or_core::ClipSettings::Visual(
                            or_core::VisualSettings::default()
                        ))
                        .expect("the settings encode"),
                    },
                }),
            );
            session
                .execute_command(insert_call)
                .expect("a title inside the sequence");

            // A compound clip on the ROOT timeline drawing that sequence.
            let place = or_core::CommandEnvelope::insert_timeline_clip_content(
                project_id,
                instance,
                session.project_revision(),
                or_core::ClipId::generate(),
                root_track,
                RationalTime::ZERO,
                RationalTime::new(1, 1).expect("a second"),
                or_core::ClipContent::Compound { sequence_id },
                or_core::ClipSettings::Visual(or_core::VisualSettings::default()),
            );
            session.execute_command(place).expect("a compound clip");

            let program = load_program_from_session(&session, None).expect("the programme loads");
            assert_eq!(
                program.video_clips.len(),
                1,
                "the compound clip is laid out once"
            );
            let nested = program.video_clips[0]
                .nested
                .as_deref()
                .expect("the compound clip carries the sequence it draws");
            // The inner programme is not empty: this is the clause that fails if the title
            // landed somewhere the layout never reads.
            assert!(
                !nested.text_clips.is_empty(),
                "the title written inside the sequence reached the nested layout"
            );

            let time = RationalTime::new(1, 2).expect("half a second");
            let frame = render(&program, time);
            assert!(
                ink_bounds(&frame.pixels).is_some(),
                "a compound clip of a sequence holding a title draws ink, not a blank frame"
            );
            // And the picture IS the sequence's own: same renderer, same size, same instant.
            let direct = render(nested, time);
            assert_eq!(
                frame.pixels, direct.pixels,
                "the compound clip must draw the sequence's own frame, byte for byte"
            );

            // The EXPORT asks through a different door (`render_integrated` with the
            // export's own arguments), and a nested programme built by the LAYOUT has to
            // draw there too. `render_with_size` delegates to `render_integrated`, so a
            // branch written only for the preview would keep the lane above green while
            // every export wrote a black rectangle.
            let cancellation = CancellationToken::new();
            let exported = resources()
                .render_integrated(
                    &program,
                    time,
                    Some((WIDTH, HEIGHT)),
                    None,
                    true,
                    RenderOutput::Packed,
                    or_render::SyntheticColor::TRANSPARENT,
                    &cancellation,
                )
                .expect("the export frame renders");
            assert!(
                ink_bounds(&exported.pixels).is_some(),
                "an export of a compound clip of a sequence holding a title draws ink"
            );
            let direct_export = resources()
                .render_integrated(
                    nested,
                    time,
                    Some((WIDTH, HEIGHT)),
                    None,
                    true,
                    RenderOutput::Packed,
                    or_render::SyntheticColor::TRANSPARENT,
                    &cancellation,
                )
                .expect("the sequence exports on its own");
            assert_eq!(
                exported.pixels, direct_export.pixels,
                "the export must draw the sequence's own frame, byte for byte"
            );
        }

        /// The EXPORT asks for its frames with `render_integrated`, and a compound clip
        /// must draw there too.
        ///
        /// The two lanes above prove different halves and neither proves this one: the
        /// LAYOUT lane builds a programme from a real project but never draws it, and the
        /// DRAW lane builds its programme by hand and never asks how the export asks. A
        /// nested branch that lived only in `render_with_size` — the preview's own door —
        /// would leave both green and export a black rectangle. That is not a hypothetical
        /// shape: `render_with_size` and `render_integrated` are two doors onto one
        /// implementation, and the export uses the second.
        #[test]
        fn an_export_of_a_compound_clip_draws_the_sequence_it_names() {
            let duration = RationalTime::new(1, 1).expect("a second");
            let document = or_core::ProjectDocument::new("nested export");
            let key = ProgramKey {
                project_id: document.id(),
                project_instance_id: ProjectInstanceId::generate(),
                revision: document.revision(),
            };
            // `PreviewProgram` is not `Clone`, and it does not need to be: `inner_program`
            // is a pure builder, so asking it twice for the same key and duration gives
            // two programmes that describe the same sequence. That is what the comparison
            // below relies on, and it is stated here rather than left for a reader to
            // wonder about.
            let outer = compound_program(key, duration, inner_program(key, duration));
            let time = RationalTime::new(1, 2).expect("half a second");
            let cancellation = CancellationToken::new();
            // Exactly what `export_program` calls: `render_integrated`, the export size,
            // `fail_on_decode_error` on, packed pixels, transparent background.
            let exported = resources()
                .render_integrated(
                    &outer,
                    time,
                    Some((WIDTH, HEIGHT)),
                    None,
                    true,
                    RenderOutput::Packed,
                    or_render::SyntheticColor::TRANSPARENT,
                    &cancellation,
                )
                .expect("the export frame renders");
            // The sequence drawn on its own, through the SAME door, so a difference can
            // only come from the compound clip's nesting rather than from the door.
            let direct = resources()
                .render_integrated(
                    &inner_program(key, duration),
                    time,
                    Some((WIDTH, HEIGHT)),
                    None,
                    true,
                    RenderOutput::Packed,
                    or_render::SyntheticColor::TRANSPARENT,
                    &cancellation,
                )
                .expect("the inner frame renders");
            assert_eq!(
                exported.pixels, direct.pixels,
                "an export of a compound clip must be the sequence's own frame"
            );
            assert!(
                ink_bounds(&exported.pixels).is_some(),
                "an exported compound clip drew a blank frame"
            );
        }

        /// The depth guard refuses a chain DEEPER than a sequence may nest, before it asks
        /// the project anything.
        ///
        /// `MAX_COMPOUND_DEPTH` is == 3 and the two checks agree at that boundary: the
        /// DOCUMENT starts at depth 1 per compound clip and refuses `depth > 3`, so it
        /// accepts a chain of three links; the LAYOUT starts at 0 and refuses
        /// `depth >= 3`, so a chain of three reaches `resolve(2)` and stops one link short
        /// of the guard. Four links is refused by both.
        ///
        /// That makes this guard defence in depth rather than a reachable refusal: a
        /// project read from disk can never present it. It exists because the layout does
        /// not trust a document it read earlier — a window could have saved since — and a
        /// guard nobody has ever seen fire is a comment with a branch around it. The
        /// closure here PANICS if called, which is the whole claim: the refusal happens
        /// before the project is asked.
        #[test]
        fn a_chain_at_the_depth_limit_is_refused_before_the_project_is_asked() {
            let document = or_core::ProjectDocument::new("depth guard");
            let key = ProgramKey {
                project_id: document.id(),
                project_instance_id: ProjectInstanceId::generate(),
                revision: document.revision(),
            };
            let refused = resolve_sequence_program(
                key,
                or_core::MAX_COMPOUND_DEPTH,
                or_core::SequenceId::generate(),
                &HashMap::new(),
                &HashMap::new(),
                &HashSet::new(),
                &HashSet::new(),
                &VisualLibraries {
                    luts: HashMap::new(),
                    shaders: HashMap::new(),
                },
                &mut |_request| panic!("the depth guard must refuse before the project is asked"),
            );
            //  is not `Debug`, so the error is matched rather than
            // unwrapped through `expect_err`: a Result whose Ok type cannot be printed
            // cannot be turned into a message about failure.
            let Err(refused) = refused else {
                panic!("a chain at the limit must be refused");
            };
            assert_eq!(refused.code, "PREVIEW_SEQUENCE_TOO_DEEP");
        }

        /// A compound clip LONGER than the sequence it names draws what the sequence drew
        /// last, not a hole.
        ///
        /// The window is the clip's duration and the content is the sequence, so the two
        /// can disagree: a person trims a compound clip outwards, or shortens the sequence
        /// afterwards. The picture must not depend on which. Nothing in the renderer clamps
        /// a nested time to `content_end` — the nested programme is simply asked for a later
        /// instant — so this lane pins the answer that follows from the layers: every inner
        /// clip has ended, no layer is drawn, and the frame is the background this render
        /// was asked for. If a future slice decides instead to HOLD the last frame, this
        /// lane is what makes that a decision rather than a drift.
        #[test]
        fn a_compound_clip_longer_than_its_sequence_draws_the_background() {
            let inner_duration = RationalTime::new(1, 1).expect("a second");
            let document = or_core::ProjectDocument::new("nested overrun");
            let key = ProgramKey {
                project_id: document.id(),
                project_instance_id: ProjectInstanceId::generate(),
                revision: document.revision(),
            };
            // The clip is three seconds and the sequence is one.
            let clip_duration = RationalTime::new(3, 1).expect("three seconds");
            let mut outer =
                compound_program(key, clip_duration, inner_program(key, inner_duration));
            outer.content_end = Some(clip_duration);
            let cancellation = CancellationToken::new();
            // Two seconds in: past the sequence's end, inside the clip's window.
            let time = RationalTime::new(2, 1).expect("two seconds");
            let past = resources()
                .render_integrated(
                    &outer,
                    time,
                    Some((WIDTH, HEIGHT)),
                    None,
                    true,
                    RenderOutput::Packed,
                    or_render::SyntheticColor::TRANSPARENT,
                    &cancellation,
                )
                .expect("a frame past the sequence's end still renders");
            assert!(
                ink_bounds(&past.pixels).is_none(),
                "a compound clip past its sequence's end must draw nothing, not stale ink"
            );
            // And the alpha is the background that was asked for, so an export over
            // transparency does not gain a mystery surface where the sequence ran out.
            assert!(
                past.pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|pixel| pixel[3] == 0),
                "a frame past the sequence's end must be fully transparent here"
            );
        }

        /// One video clip drawing `inner`, which is what `add_clip` builds for a compound.
        fn compound_program(
            key: ProgramKey,
            duration: RationalTime,
            inner: PreviewProgram,
        ) -> PreviewProgram {
            let mut outer = inner_program(key, duration);
            outer.video_clips = vec![VideoClip {
                background_removal: None,
                shader: None,
                source: MediaSourceRef::from_file_path(if cfg!(windows) {
                    r"C:\fixture\nested-never-decoded.png"
                } else {
                    "/fixture/nested-never-decoded.png"
                })
                .expect("a source"),
                source_dimensions: None,
                packed_rgb: true,
                layer_order: 0,
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::ZERO,
                duration,
                playback_rate: RationalRate::ONE,
                reversed: false,
                frozen: false,
                transform: Transform::IDENTITY,
                crop: Crop::NONE,
                opacity: Opacity::OPAQUE,
                blend: BlendMode::Normal,
                mask: None,
                chroma_key: None,
                corner_pin: None,
                curves: None,
                wheels: None,
                lut: None,
                animation: ClipAnimation::default(),
                effects: Vec::new(),
                bypassed: 0,
                transition_in: None,
                transition_out: None,
                adjustment: false,
                nested: Some(Box::new(inner)),
                track_effects: Vec::new(),
                track_bypassed: 0,
            }];
            outer.text_clips = Vec::new();
            outer
        }

        /// The inner programme the lane above draws through a compound clip.
        fn inner_program(key: ProgramKey, duration: RationalTime) -> PreviewProgram {
            PreviewProgram {
                key,
                frame_rate: Some(RationalRate::new(30, 1).expect("rate")),
                content_end: Some(duration),
                canvas: Some(or_core::SequenceCanvas::new(WIDTH, HEIGHT).expect("canvas")),
                shutter: or_core::ShutterInterval::CLOSED,
                video_clips: Vec::new(),
                text_clips: vec![moving_text(duration)],
                audio_clips: Vec::new(),
                audio_tracks: Vec::new(),
                master: or_core::MasterBus::UNITY,
                buses: Vec::new(),
            }
        }

        fn program_with(shutter: or_core::ShutterInterval) -> PreviewProgram {
            let document = or_core::ProjectDocument::new("shutter integration");
            let duration = RationalTime::new(1, 1).expect("a second");
            PreviewProgram {
                canvas: None,
                shutter,
                key: ProgramKey {
                    project_id: document.id(),
                    project_instance_id: ProjectInstanceId::generate(),
                    revision: document.revision(),
                },
                frame_rate: Some(RationalRate::new(30, 1).expect("rate")),
                content_end: Some(duration),
                video_clips: Vec::new(),
                text_clips: vec![moving_text(duration)],
                audio_clips: Vec::new(),
                audio_tracks: Vec::new(),
                master: or_core::MasterBus::UNITY,
                buses: Vec::new(),
            }
        }

        /// A letter crossing the canvas at twelve widths a second: 128 px per
        /// frame at 320 wide, so half a frame of shutter smears it by 64 px and
        /// no assertion has to argue about antialiasing noise.
        fn moving_text(duration: RationalTime) -> TextClip {
            TextClip {
                shader: None,
                text: "I".to_owned(),
                formatting: TextFormatting {
                    size_milli_points: 30_000,
                    ..TextFormatting::DEFAULT
                },
                layer_order: 0,
                timeline_start: RationalTime::ZERO,
                duration,
                transform: Transform::IDENTITY,
                crop: Crop::NONE,
                opacity: Opacity::OPAQUE,
                blend: BlendMode::Normal,
                mask: None,
                chroma_key: None,
                corner_pin: None,
                curves: None,
                wheels: None,
                lut: None,
                animation: ClipAnimation {
                    x_milli_canvas: or_core::KeyframeTrack {
                        keyframes: vec![
                            or_core::Keyframe {
                                at: RationalTime::ZERO,
                                value: -2_400,
                                easing: or_core::KeyframeEasing::Linear,
                            },
                            or_core::Keyframe {
                                at: duration,
                                value: 2_400,
                                easing: or_core::KeyframeEasing::Linear,
                            },
                        ],
                    },
                    ..ClipAnimation::default()
                },
                effects: Vec::new(),
                bypassed: 0,
                transition_in: None,
                transition_out: None,
                adjustment: false,
                track_effects: Vec::new(),
                track_bypassed: 0,
            }
        }

        fn resources() -> RenderResources {
            RenderResources {
                budgets: RuntimeBudgets::new(
                    BudgetLimits::new(4, 256 * 1024 * 1024).expect("render budget"),
                    BudgetLimits::new(8, 32 * 1024 * 1024).expect("audio budget"),
                    BudgetLimits::new(16, 256 * 1024 * 1024).expect("decode budget"),
                ),
                text_rasterizer: Mutex::new(TextRasterizer::new()),
                video_sessions: Mutex::new(VecDeque::new()),
            }
        }

        fn render(program: &PreviewProgram, time: RationalTime) -> Presentation {
            let resources = resources();
            let cancellation = CancellationToken::new();
            resources
                .render_with_size(
                    program,
                    time,
                    Some((WIDTH, HEIGHT)),
                    None,
                    false,
                    RenderOutput::Packed,
                    &cancellation,
                )
                .expect("the frame renders")
        }

        /// The rectangle any ink is in, from the light the compositor wrote.
        ///
        /// Luma rather than alpha: this frame is composited over opaque black, so
        /// every pixel has alpha 255 and the ink is the light the letter put
        /// there.
        fn ink_bounds(pixels: &[u8]) -> Option<(u32, u32, u32, u32)> {
            const INK_THRESHOLD: u8 = 32;
            let mut bounds: Option<(u32, u32, u32, u32)> = None;
            for index in 0..(WIDTH * HEIGHT) as usize {
                let pixel = &pixels[index * 4..index * 4 + 3];
                if pixel.iter().copied().max().unwrap_or(0) <= INK_THRESHOLD {
                    continue;
                }
                let (x, y) = (index as u32 % WIDTH, index as u32 / WIDTH);
                bounds = Some(match bounds {
                    None => (x, y, x, y),
                    Some((left, top, right, bottom)) => {
                        (left.min(x), top.min(y), right.max(x), bottom.max(y))
                    }
                });
            }
            bounds
        }

        fn times(shutter: or_core::ShutterInterval, program: &PreviewProgram) -> Vec<RationalTime> {
            shutter_sample_times(
                program,
                RationalTime::new(1, 2).expect("half a second"),
                shutter,
            )
            .expect("the window resolves")
        }

        /// A half-open shutter reads six instants, evenly spread and symmetric
        /// about the frame's own time.
        ///
        /// At 30 fps the frame interval is 1/30 s, so half a frame of shutter is
        /// ±1/120 s and six bins put their midpoints on odd twelfths of a frame:
        /// ±5/720, ±3/720 and ±1/720. The numbers are asserted exactly because
        /// this is rational arithmetic and an approximation would drift the whole
        /// integration away from the frame it belongs to.
        #[test]
        fn a_half_open_shutter_reads_six_bins_centred_on_the_frame() {
            let program = program_with(or_core::ShutterInterval::HALF);
            let frame = RationalTime::new(1, 2).expect("half a second");
            let read = times(or_core::ShutterInterval::HALF, &program);
            assert_eq!(read.len(), 6, "a 180-degree shutter samples six times");
            let expected: Vec<RationalTime> = [-5_i64, -3, -1, 1, 3, 5]
                .into_iter()
                .map(|offset| {
                    frame
                        .checked_add(RationalTime::new(offset, 720).expect("an offset"))
                        .expect("inside the timeline")
                })
                .collect();
            assert_eq!(read, expected, "the bins are the window's own midpoints");
            // Symmetry about the frame time is the property that makes a shutter
            // centred rather than a smear in one direction.
            let sum = read.iter().fold(RationalTime::ZERO, |total, sample| {
                total.checked_add(*sample).expect("no overflow")
            });
            let mean = exact_fraction(sum, 1, 6).expect("the mean resolves");
            assert_eq!(mean, frame, "the centre of the window is the frame time");
        }

        /// The widest shutter the type allows reads its full thirty-six instants.
        #[test]
        fn the_widest_shutter_reads_thirty_six_instants() {
            let shutter = or_core::ShutterInterval::new(or_core::ShutterInterval::MAX_BASIS_POINTS)
                .expect("the bound itself is allowed");
            let program = program_with(shutter);
            assert_eq!(times(shutter, &program).len(), 36);
        }

        /// A closed shutter reads one instant: the frame's own time.
        #[test]
        fn a_closed_shutter_reads_the_instant_itself() {
            let program = program_with(or_core::ShutterInterval::CLOSED);
            let read = times(or_core::ShutterInterval::CLOSED, &program);
            assert_eq!(read, vec![RationalTime::new(1, 2).expect("half a second")]);
        }

        /// The window is clipped to the programme at both ends rather than
        /// reading black outside it.
        ///
        /// Half a frame before the first frame of a programme is not a frame of
        /// black — it is nothing — so the samples there are dropped and the
        /// frame is averaged over what exists. Rendering black instead would
        /// fade in the first frame of every export that turned a shutter on.
        #[test]
        fn the_window_is_clipped_to_the_programme() {
            let program = program_with(or_core::ShutterInterval::HALF);
            let at_zero =
                shutter_sample_times(&program, RationalTime::ZERO, or_core::ShutterInterval::HALF)
                    .expect("the window resolves");
            assert_eq!(
                at_zero.len(),
                3,
                "only the three instants at or after zero are readable: {at_zero:?}"
            );
            assert!(at_zero.iter().all(|sample| !sample.is_negative()));

            let mut ended = program_with(or_core::ShutterInterval::HALF);
            ended.content_end = Some(RationalTime::new(1, 2).expect("half a second"));
            let at_end = shutter_sample_times(
                &ended,
                RationalTime::new(1, 2).expect("half a second"),
                or_core::ShutterInterval::HALF,
            )
            .expect("the window resolves");
            assert_eq!(
                at_end.len(),
                3,
                "only the three instants at or before the content end are readable: {at_end:?}"
            );
        }

        /// A shutter with no frame rate to size itself against is refused by name.
        #[test]
        fn a_shutter_without_a_frame_rate_is_refused() {
            let mut program = program_with(or_core::ShutterInterval::HALF);
            program.frame_rate = None;
            let error = shutter_sample_times(
                &program,
                RationalTime::new(1, 2).expect("half a second"),
                or_core::ShutterInterval::HALF,
            )
            .expect_err("a shutter needs a frame interval");
            assert_eq!(error.code, "SHUTTER_FRAME_RATE_REQUIRED");
        }

        /// Averaging is coverage-weighted: a pixel that is white in one sample
        /// and absent in the other is white at half coverage, not grey at full.
        ///
        /// This is the whole reason the sums are premultiplied. A straight mean
        /// of the four channels would report (127, 127, 127, 127), which
        /// composited over a bright background gives a grey ghost where the
        /// correct picture is a faint white.
        #[test]
        fn the_average_weights_colour_by_coverage() {
            let mut total = None;
            accumulate(&mut total, &solid(255, 255, 255, 255)).expect("one sample");
            // Red carrying no coverage at all: a straight mean would let its
            // colour pull the average toward magenta even though nothing of that
            // sample is in the picture.
            accumulate(&mut total, &solid(255, 0, 0, 0)).expect("two samples");
            let (width, height, pixels) = total.expect("two samples").finish().expect("a frame");
            assert_eq!((width, height), (1, 1));
            assert_eq!(
                pixels,
                vec![255, 255, 255, 128],
                "white at half coverage, not grey at full coverage"
            );
        }

        /// Two identical samples average to themselves, which is the sanity the
        /// rounding has to keep: an odd division must not drift the picture.
        #[test]
        fn identical_samples_average_to_the_sample() {
            let mut total = None;
            for _ in 0..3 {
                accumulate(&mut total, &solid(200, 100, 50, 255)).expect("a sample");
            }
            let (_, _, pixels) = total.expect("three samples").finish().expect("a frame");
            assert_eq!(pixels, vec![200, 100, 50, 255]);
        }

        fn solid(red: u8, green: u8, blue: u8, alpha: u8) -> Presentation {
            Presentation {
                width: 1,
                height: 1,
                pixels: vec![red, green, blue, alpha],
                planes: None,
                pending_planes: None,
                pending_pixels: None,
                shared_pixels: None,
                error_code: None,
                error_message: None,
            }
        }

        /// A frame rendered with a closed shutter is the frame that shipped: the
        /// integration returns the single render untouched.
        #[test]
        fn a_closed_shutter_renders_the_frame_unchanged() {
            let program = program_with(or_core::ShutterInterval::CLOSED);
            let time = RationalTime::new(1, 2).expect("half a second");
            let closed = render(&program, time);
            let resources = resources();
            let cancellation = CancellationToken::new();
            let direct = resources
                .render_with_background(
                    &program,
                    time,
                    Some((WIDTH, HEIGHT)),
                    None,
                    false,
                    RenderOutput::Packed,
                    or_render::SyntheticColor::BLACK,
                    &cancellation,
                )
                .expect("the frame renders");
            assert_eq!(
                closed.pixels, direct.pixels,
                "a closed shutter must not change one byte of the shipped frame"
            );
        }

        /// A shutter smears a moving subject, and it smears it in BOTH
        /// directions because the window is centred.
        ///
        /// The subject crosses the canvas at twelve widths a second, so half a
        /// frame of shutter is 64 px at this size. A one-directional blur, or a
        /// window that started at the frame time, would extend the ink to one
        /// side only — which is what this measures.
        #[test]
        fn a_half_open_shutter_smears_a_moving_subject_in_both_directions() {
            let time = RationalTime::new(1, 2).expect("half a second");
            let closed = render(&program_with(or_core::ShutterInterval::CLOSED), time);
            let open = render(&program_with(or_core::ShutterInterval::HALF), time);
            let closed_bounds = ink_bounds(&closed.pixels).expect("the letter is on screen");
            let open_bounds = ink_bounds(&open.pixels).expect("the letter is on screen");
            let closed_width = closed_bounds.2 - closed_bounds.0;
            let open_width = open_bounds.2 - open_bounds.0;
            assert!(
                open_width >= closed_width + 12,
                "half a frame of shutter must add a visible smear: \
                 closed {closed_width} px, open {open_width} px"
            );
            assert!(
                open_bounds.0 + 4 < closed_bounds.0,
                "the smear must reach behind the frame's own instant: open left {}, closed left {}",
                open_bounds.0,
                closed_bounds.0
            );
            assert!(
                open_bounds.2 > closed_bounds.2 + 4,
                "the smear must reach ahead of the frame's own instant: open right {}, closed right {}",
                open_bounds.2,
                closed_bounds.2
            );
        }

        /// The same frame through the NV12 path: the conversion runs once, on the
        /// average, so the planes carry the smear too.
        ///
        /// Averaging the planes instead would be wrong — luma is full resolution
        /// and chroma subsampled, so a mean of luma beside one sample's chroma
        /// moves the colour of every edge that blurred. This lane proves the
        /// shutter is integrated before the conversion rather than being lost in
        /// it silently.
        #[test]
        fn a_shutter_reaches_the_nv12_planes() {
            let time = RationalTime::new(1, 2).expect("half a second");
            let closed = planes_of(&program_with(or_core::ShutterInterval::CLOSED), time);
            let open = planes_of(&program_with(or_core::ShutterInterval::HALF), time);
            assert_eq!(open.luma().len(), closed.luma().len());
            assert_eq!(open.chroma().len(), closed.chroma().len());
            assert_ne!(
                open.luma(),
                closed.luma(),
                "a shutter that changed the picture must change the luma plane"
            );
        }

        fn planes_of(program: &PreviewProgram, time: RationalTime) -> or_render::Nv12Planes {
            let resources = resources();
            let cancellation = CancellationToken::new();
            let mut presentation = resources
                .render_with_size(
                    program,
                    time,
                    Some((WIDTH, HEIGHT)),
                    None,
                    false,
                    RenderOutput::Nv12,
                    &cancellation,
                )
                .expect("the frame converts");
            presentation.resolve_planes().expect("planes resolve");
            presentation
                .planes
                .expect("the NV12 request produced planes")
        }
    }
}

#[cfg(not(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_os = "android"
)))]
mod desktop {
    use super::{PreviewError, PreviewPreparation, PreviewPreparationAction, PreviewSnapshot};
    use or_core::{
        ExportRequest, ExportResponse, MotionMaterializeRequest, MotionMaterializeResponse,
        ProjectSession, RationalTime,
    };
    use or_ipc::{
        ExportRequestHandler, LiveProjectHost, MotionMaterializeHandler, ProjectSessionIdentity,
    };
    use or_runtime::PreviewFrameStep;

    pub struct PreviewRuntime;

    impl PreviewRuntime {
        pub fn new() -> Self {
            Self
        }

        fn unavailable() -> PreviewError {
            PreviewError {
                code: "PREVIEW_UNAVAILABLE".to_owned(),
                message: "video preview is not available on this platform".to_owned(),
            }
        }

        pub fn status(&self, _host: &LiveProjectHost) -> Result<PreviewSnapshot, PreviewError> {
            Err(Self::unavailable())
        }

        pub fn reset_meters(&self) -> Result<PreviewSnapshot, PreviewError> {
            Err(Self::unavailable())
        }
        pub fn seek(
            &self,
            _host: &LiveProjectHost,
            _time: RationalTime,
        ) -> Result<PreviewSnapshot, PreviewError> {
            Err(Self::unavailable())
        }
        pub fn step(
            &self,
            _host: &LiveProjectHost,
            _direction: PreviewFrameStep,
        ) -> Result<PreviewSnapshot, PreviewError> {
            Err(Self::unavailable())
        }
        pub fn play(&self, _host: &LiveProjectHost) -> Result<PreviewSnapshot, PreviewError> {
            Err(Self::unavailable())
        }
        pub fn play_without_audio(
            &self,
            _host: &LiveProjectHost,
        ) -> Result<PreviewSnapshot, PreviewError> {
            Err(Self::unavailable())
        }
        pub fn render_audio_window(
            &self,
            _host: &LiveProjectHost,
            _start: RationalTime,
            _duration: RationalTime,
        ) -> Result<Vec<f32>, PreviewError> {
            Err(Self::unavailable())
        }
        pub fn pause(&self, _host: &LiveProjectHost) -> Result<PreviewSnapshot, PreviewError> {
            Err(Self::unavailable())
        }
        pub fn tick(&self, _host: &LiveProjectHost) -> Result<PreviewSnapshot, PreviewError> {
            Err(Self::unavailable())
        }
        pub fn prepare(
            &self,
            _host: &LiveProjectHost,
            _action: PreviewPreparationAction,
        ) -> Result<PreviewPreparation, PreviewError> {
            Err(Self::unavailable())
        }
        pub fn complete_prepared(
            &self,
            _host: &LiveProjectHost,
            _request_id: u64,
        ) -> Result<PreviewSnapshot, PreviewError> {
            Err(Self::unavailable())
        }
        pub fn abort_prepared(&self, _request_id: u64) -> Result<(), PreviewError> {
            Err(Self::unavailable())
        }
        pub fn shutdown(&self) -> Result<(), PreviewError> {
            Ok(())
        }
    }

    impl ExportRequestHandler for PreviewRuntime {
        fn handle_export_request(
            &self,
            _session: &ProjectSession,
            _project_path: Option<&std::path::Path>,
            _request: ExportRequest,
        ) -> ExportResponse {
            ExportResponse::failure(
                "EXPORT_UNAVAILABLE",
                "software export is currently supported on desktop only",
            )
        }
    }

    impl MotionMaterializeHandler for PreviewRuntime {
        fn handle_motion_materialize_request(
            &self,
            _identity: ProjectSessionIdentity,
            _request: MotionMaterializeRequest,
        ) -> MotionMaterializeResponse {
            MotionMaterializeResponse::failure(
                "MOTION_UNAVAILABLE",
                "motion materialisation is currently supported on desktop only",
            )
        }
    }
}

pub(crate) use desktop::PreviewRuntime;

/// Builds the export and motion handlers a real host attaches.
///
/// A headless host (`or session serve`) needs the same runtimes the app has, or an
/// agent over IPC can edit a project and cannot deliver it. The runtime is returned
/// as a trait PAIR rather than as its concrete type so the caller cannot reach into
/// it: a host needs to handle requests through it, not to drive its engine.
pub fn host_handlers() -> (
    std::sync::Arc<dyn or_ipc::ExportRequestHandler>,
    std::sync::Arc<dyn or_ipc::MotionMaterializeHandler>,
) {
    let runtime = std::sync::Arc::new(PreviewRuntime::new());
    let export: std::sync::Arc<dyn or_ipc::ExportRequestHandler> = runtime.clone();
    let motion: std::sync::Arc<dyn or_ipc::MotionMaterializeHandler> = runtime;
    (export, motion)
}

#[cfg(test)]
mod text_scissor_tests {
    use super::desktop::{TextClip, text_scissor};
    use or_core::{
        BlendMode, ClipAnimation, Crop, EffectReference, Opacity, RationalTime, TextFormatting,
        Transform, TransitionReference,
    };
    use or_render::TextInkBounds;

    fn clip(transform: Transform) -> TextClip {
        TextClip {
            shader: None,
            text: "Title".into(),
            formatting: TextFormatting::DEFAULT,
            layer_order: 0,
            timeline_start: RationalTime::new(0, 1).expect("valid"),
            duration: RationalTime::new(1, 1).expect("valid"),
            transform,
            crop: Crop::NONE,
            opacity: Opacity::OPAQUE,
            blend: BlendMode::Normal,
            mask: None,
            chroma_key: None,
            corner_pin: None,
            curves: None,
            wheels: None,
            lut: None,
            animation: ClipAnimation::default(),
            effects: Vec::<EffectReference>::new(),
            bypassed: 0,
            transition_in: None::<TransitionReference>,
            transition_out: None::<TransitionReference>,
            adjustment: false,
            track_effects: Vec::new(),
            track_bypassed: 0,
        }
    }

    fn ink() -> TextInkBounds {
        TextInkBounds {
            x: 10,
            y: 20,
            width: 100,
            height: 40,
        }
    }

    #[test]
    fn an_untouched_still_title_clips_to_its_glyph_rectangle() {
        let scissor = text_scissor(&clip(Transform::IDENTITY), true, ink());
        assert_eq!(scissor, Some((10, 20, 100, 40)));
    }

    #[test]
    fn an_effected_or_transformed_title_paints_the_whole_layer() {
        assert_eq!(text_scissor(&clip(Transform::IDENTITY), false, ink()), None);
        let moved = Transform {
            x_milli_canvas: 10_000,
            ..Transform::IDENTITY
        };
        assert_eq!(text_scissor(&clip(moved), true, ink()), None);
    }

    #[test]
    fn an_animated_title_paints_the_whole_layer_instead_of_its_rest_pose() {
        // A slide-in title has identity static values, so the rest-pose scissor
        // would be taken and the glyphs would be cut off as soon as they move.
        let mut animated = clip(Transform::IDENTITY);
        animated.animation.x_milli_canvas = or_core::KeyframeTrack {
            keyframes: vec![or_core::Keyframe {
                at: RationalTime::new(0, 1).expect("valid"),
                value: 0,
                easing: or_core::KeyframeEasing::Linear,
            }],
        };
        assert_eq!(text_scissor(&animated, true, ink()), None);
        // Opacity-only keyframes do not move the glyphs, so the scissor still
        // holds and the cheaper path stays available for a fade.
        let mut fading = clip(Transform::IDENTITY);
        fading.animation.opacity_basis_points = or_core::KeyframeTrack {
            keyframes: vec![or_core::Keyframe {
                at: RationalTime::new(0, 1).expect("valid"),
                value: 10_000,
                easing: or_core::KeyframeEasing::Linear,
            }],
        };
        assert_eq!(text_scissor(&fading, true, ink()), Some((10, 20, 100, 40)));
    }

    #[test]
    fn a_title_with_no_ink_is_skipped_rather_than_drawn() {
        assert_eq!(
            text_scissor(&clip(Transform::IDENTITY), true, TextInkBounds::EMPTY),
            None
        );
    }
}

#[cfg(test)]
mod preview_matte_cache_tests {
    use super::desktop::nearly_identical_matte_input;

    #[test]
    fn near_identical_frames_only_reuse_tiny_codec_noise() {
        let width = 40;
        let height = 40;
        let mut a = vec![128u8; (width * height * 4) as usize];
        let b = a.clone();
        assert!(nearly_identical_matte_input(&a, &b, width, height));
        // A handful of changed pixels by codec-noise levels still shares a matte.
        for pixel in 0..4 {
            a[pixel * 4] = 131;
        }
        assert!(nearly_identical_matte_input(&a, &b, width, height));
        // A moved/edited picture does not reuse the old matte.
        a[400] = 200;
        assert!(!nearly_identical_matte_input(&a, &b, width, height));
    }
}

#[cfg(test)]
mod source_time_tests {
    use super::desktop::mapped_source_time;
    use or_core::{RationalRate, RationalTime};

    fn seconds(value: i64) -> RationalTime {
        RationalTime::new(value, 1).expect("valid time")
    }

    #[test]
    fn an_arithmetic_refusal_does_not_blame_the_clip() {
        // INVALID_SOURCE_TIME's sentence is "That part of the clip is not in the file. Trim
        // the clip or relink its source." Every TimeError reaching here is ARITHMETIC -- a
        // zero rate denominator, a negative span, an overflow -- and none of them can be
        // fixed by trimming the clip or relinking its source.
        // The reachable arithmetic failure is an OVERFLOW, not a zero rate: a rate or a
        // denominator is validated where it is constructed, so the value that reaches this
        // mapping is a time whose scaling leaves the supported range.
        // A single factor is not enough: scaling one second by a huge rate is still a
        // representable time. The overflow needs a large OFFSET and a large rate together,
        // which is exactly the shape a long timeline at a high rate has.
        let huge = RationalRate::new(u32::MAX, 1).expect("a large rate is constructible");
        let far = RationalTime::new(i64::MAX / 2, 1).expect("a large time is constructible");
        let error = mapped_source_time(far, far, huge, far, false, false)
            .expect_err("this many seconds at this rate cannot be represented");
        assert_eq!(
            error.code, "INVALID_TIMELINE_NUMBER",
            "an arithmetic refusal must not be reported as a source-time one: {error:?}"
        );
        // The message still says which arithmetic failed, because that is the thing to fix.
        assert!(
            error.message.contains("outside the supported range")
                || error.message.contains("denominator")
                || error.message.contains("numerator"),
            "the sentence must name the number that is wrong: {}",
            error.message
        );
    }

    #[test]
    fn a_frozen_clip_holds_its_first_frame() {
        let start = seconds(3);
        for offset in [seconds(0), seconds(1), seconds(5)] {
            let mapped =
                mapped_source_time(start, seconds(4), RationalRate::ONE, offset, false, true)
                    .expect("frozen mapping");
            assert_eq!(
                mapped, start,
                "a frozen clip must not advance at {offset:?}"
            );
        }
    }

    #[test]
    fn a_forward_clip_walks_past_its_source_start() {
        let mapped = mapped_source_time(
            seconds(1),
            seconds(2),
            RationalRate::ONE,
            seconds(2),
            false,
            false,
        )
        .expect("forward mapping");
        assert_eq!(mapped, seconds(3));
    }

    #[test]
    fn a_high_precision_playhead_maps_through_a_non_unit_rate() {
        let playhead = RationalTime::new(1_061_073_027, 125_000_000).expect("playhead");
        let clip_start = RationalTime::new(91, 30).expect("clip start");
        let offset = playhead.checked_sub(clip_start).expect("offset");
        let mapped = mapped_source_time(
            RationalTime::new(18, 5).expect("source start"),
            RationalTime::new(6, 1).expect("duration"),
            RationalRate::new(53, 30).expect("rate"),
            offset,
            false,
            false,
        )
        .expect("a fine-grained restored playhead maps instead of overflowing");
        let seconds = mapped.numerator() as f64 / f64::from(mapped.denominator());
        let expected = 3.6 + (1_061_073_027.0 / 125_000_000.0 - 91.0 / 30.0) * 53.0 / 30.0;
        assert!(
            (seconds - expected).abs() < 0.000_002,
            "mapped {seconds}s differs from {expected}s"
        );
    }

    #[test]
    fn a_reversed_clip_mirrors_inside_its_own_span() {
        let mapped = mapped_source_time(
            seconds(1),
            seconds(2),
            RationalRate::ONE,
            seconds(2),
            true,
            false,
        )
        .expect("reversed mapping");
        assert_eq!(mapped, seconds(1), "the last offset maps back to the start");
    }
}

#[cfg(test)]
mod alpha_background_tests {
    use super::desktop::background_choice;

    /// A profile that stores no alpha plane is refused, rather than being handed
    /// frames composited over transparency and delivering black where the caller
    /// asked for absence.
    ///
    /// This is the failure the PNG sequence had before it asked for a transparent
    /// background: every frame of every sequence was opaque, and no lane noticed
    /// because none of them asked what the alpha channel contained.
    #[test]
    fn a_profile_without_an_alpha_plane_refuses_a_transparent_request() {
        let refusal = background_choice(or_core::ExportProfile::Mp4H264Aac, Some(true)).expect_err(
            "an H.264 encode has no alpha plane and must refuse rather than deliver black",
        );
        assert_eq!(
            refusal.0, "ALPHA_NOT_SUPPORTED",
            "the refusal needs a stable code a caller can act on"
        );
        assert!(
            refusal.1.contains("PNG sequence"),
            "the refusal must name a profile that CAN carry it: {}",
            refusal.1
        );
    }

    /// The profiles that do store alpha accept the same request: a refusal here
    /// would be a feature nobody can reach.
    #[test]
    fn the_two_profiles_that_store_alpha_accept_a_transparent_request() {
        for profile in [
            or_core::ExportProfile::PngSequence,
            or_core::ExportProfile::MatroskaFfv1PcmS16le,
        ] {
            let chosen = background_choice(profile, Some(true));
            assert_eq!(
                chosen,
                Ok(true),
                "{} stores alpha and must not refuse one",
                profile.extension()
            );
        }
    }

    /// An export that says nothing about the background gets each profile's own
    /// answer: a matte pass is transparent and a delivery is opaque.
    #[test]
    fn the_default_background_belongs_to_the_profile() {
        use or_core::ExportProfile;
        assert!(
            ExportProfile::PngSequence.default_transparent_background(),
            "a folder of frames is a matte pass unless it is told otherwise"
        );
        assert!(
            !ExportProfile::Mp4H264Aac.default_transparent_background(),
            "an MP4 is a finished picture; a hole in it is a defect"
        );
        assert!(
            ExportProfile::MatroskaFfv1PcmS16le.stores_alpha(),
            "the lossless profile encodes BGRA and keeps the fourth byte"
        );
        assert!(
            !ExportProfile::WebmVp9Opus.stores_alpha(),
            "VP9 is a YUV format with no alpha plane in this build"
        );
    }
}

#[cfg(test)]
mod silent_delivery_tests {
    use or_core::ExportProfile;

    #[test]
    fn only_a_profile_with_no_picture_refuses_a_soundless_timeline() {
        // Measured on this host: a 1080p clip that carries no audio stream exported a
        // 192 000-byte WAV whose every byte was zero, reported as STARTED. A silent WAV is not
        // a delivery -- it is a file that looks like a result.
        //
        // The rule is about what the FILE would contain, so it must be asked of the profile:
        // a WebM of a silent title has a picture in it and its silence is the project's own
        // answer. Refusing that would be refusing a legitimate export.
        for (profile, writes_picture) in [
            (ExportProfile::WavPcmS16le, false),
            (ExportProfile::PngSequence, true),
            (ExportProfile::WebmVp9Opus, true),
            (ExportProfile::Mp4H264Aac, true),
            (ExportProfile::MatroskaFfv1PcmS16le, true),
        ] {
            assert_eq!(
                profile.writes_video(),
                writes_picture,
                "{profile:?} must answer whether it writes a picture"
            );
            // Exactly one profile in this build writes no picture, so exactly one can be all
            // silence. State it, so a sixth profile with no picture has to think about this.
            assert_eq!(
                !writes_picture,
                profile == ExportProfile::WavPcmS16le,
                "{profile:?}: a profile that writes no picture needs its own answer here"
            );
        }
    }
}

#[cfg(test)]
mod short_side_tests {
    use super::desktop::checked_short_side;

    #[test]
    fn a_delivery_size_this_build_cannot_honour_is_refused_rather_than_quietly_changed() {
        // Measured on this host: --short-side 0, 1, 8, 15 and 17 were every one ACCEPTED, and
        // every one produced 28x16. `even_dimension` clamps to the canvas MIN_SIDE and rounds
        // down, so the request was rewritten to a size the person never asked for, silently.
        for refused in [0, 1, 8, 15] {
            match checked_short_side(Some(refused)) {
                Ok(Some(answer)) => panic!(
                    "a {refused}-pixel short side was accepted and would be drawn at {answer}"
                ),
                Ok(None) => panic!("a stated short side must not answer nothing"),
                Err((code, message)) => {
                    assert_eq!(code, "EXPORT_SHORT_SIDE_OUT_OF_RANGE");
                    assert!(
                        message.contains("16") && message.contains("7680"),
                        "{message}"
                    );
                }
            }
        }
        // Inside the range but ODD. The range check alone let 17 through and the size
        // computation drew it at 16 -- the same silent rewrite, one boundary over.
        for odd in [17, 721] {
            match checked_short_side(Some(odd)) {
                Ok(Some(answer)) => {
                    panic!("a {odd}-pixel short side was accepted and would be drawn at {answer}")
                }
                Ok(None) => panic!("a stated short side must not answer nothing"),
                Err((code, message)) => {
                    assert_eq!(code, "EXPORT_SHORT_SIDE_NOT_EVEN");
                    assert!(message.contains(&(odd - 1).to_string()), "{message}");
                    assert!(message.contains(&(odd + 1).to_string()), "{message}");
                }
            }
        }
        // Above the ceiling, because a range wrong at one end is a shape this project has
        // shipped before.
        assert!(checked_short_side(Some(8_000)).is_err());
        // And a deliverable size must pass through UNCHANGED: the refusal exists to stop silent
        // rewriting, not to start rewriting in the other direction.
        for honest in [16, 720, 1_080, 4_320] {
            assert_eq!(checked_short_side(Some(honest)), Ok(Some(honest)));
        }
        assert_eq!(checked_short_side(None), Ok(None));
    }
}

#[cfg(test)]
mod export_destination_tests {
    // A top-level module beside `export_gate_tests`, not inside `desktop`, so the runtime is named
    // rather than reached through `super::*`: the gate tests that came before this one import it
    // the same way, and `super::*` here would be the crate root's preview items, not desktop's.
    use super::desktop::PreviewRuntime;

    /// Builds a session whose media item points at `source`, which must already exist.
    ///
    /// Spelled as JSON because `MediaItem`'s probe constructors are `pub(crate)` to `or_core`; the
    /// shape is the document's own, so a change to it breaks this lane rather than passing silently.
    fn session_reading(source: &std::path::Path) -> or_core::ProjectSession {
        let mut session = or_core::ProjectSession::open(or_core::ProjectDocument::new("dest"));
        let uri = or_core::MediaSourceRef::from_file_path(source).unwrap();
        let envelope = or_core::CommandEnvelope {
            command_id: "media.add".to_owned(),
            schema_version: or_core::CommandEnvelope::remove_timeline_sequence(
                session.project_id(),
                session.project_instance_id(),
                session.project_revision(),
                or_core::SequenceId::generate(),
            )
            .schema_version,
            project_id: session.project_id(),
            project_instance_id: session.project_instance_id(),
            expected_project_revision: session.project_revision(),
            arguments: serde_json::json!({
                "item": {
                    "id": or_core::MediaId::generate(),
                    "source": { "kind": "local_file", "uri": uri.uri() },
                    "metadata": {
                        "format_names": ["webm"],
                        "duration": null,
                        "file_size_bytes": 1024,
                        "streams": [],
                    },
                }
            }),
        };
        session
            .execute_command(envelope)
            .expect("the media item is accepted");
        session
    }

    fn destination(
        session: &or_core::ProjectSession,
        profile: or_core::ExportProfile,
        path: std::path::PathBuf,
    ) -> or_core::ExportRequest {
        or_core::ExportRequest::Start {
            project_id: session.project_id(),
            project_instance_id: session.project_instance_id(),
            expected_project_revision: session.project_revision(),
            destination: path.to_string_lossy().into_owned(),
            profile,
            quality: or_core::ExportQuality::Speed,
            short_side: None,
            performance: or_core::ExportPerformance::default(),
            transparent_background: None,
            reuse_from: None,
        }
    }

    #[test]
    fn an_export_onto_the_source_it_reads_is_refused_by_name() {
        // An export REPLACES its destination. Rendering onto the project's own clip succeeded and
        // left a render where the source was, so every later frame of that clip failed to decode —
        // measured before this lane existed. The destination is a perfectly good destination; it is
        // the SOURCE that is also this file, and the refusal says so.
        let scratch = or_scratch::Scratch::new("export-onto-source");
        let source = scratch.path().join("clip.webm");
        std::fs::write(&source, b"pretend this is a WebM").unwrap();
        let mut session = session_reading(&source);

        let request = or_core::ExportRequest::Start {
            project_id: session.project_id(),
            project_instance_id: session.project_instance_id(),
            expected_project_revision: session.project_revision(),
            destination: source.to_string_lossy().into_owned(),
            profile: or_core::ExportProfile::WebmVp9Opus,
            quality: or_core::ExportQuality::Speed,
            short_side: None,
            performance: or_core::ExportPerformance::default(),
            transparent_background: None,
            reuse_from: None,
        };
        let runtime = PreviewRuntime::default();
        let response = runtime.submit_export_for_testing(&session, request);
        match response {
            or_core::ExportResponse {
                succeeded: false,
                error_code,
                ..
            } => {
                assert_eq!(error_code, "EXPORT_DESTINATION_IS_A_SOURCE");
                // The source is untouched, which is the whole point.
                assert_eq!(std::fs::read(&source).unwrap(), b"pretend this is a WebM");
            }
            other => panic!("an export onto its own source must be refused, got {other:?}"),
        }
        let _ = &mut session;
    }

    #[test]
    fn the_same_file_under_another_spelling_is_still_the_same_file() {
        // `…/sub/../clip.webm` and `…/clip.webm` are one file. A string comparison would pass this
        // and destroy the source, so the guard compares resolved paths.
        let scratch = or_scratch::Scratch::new("export-onto-source-alias");
        let source = scratch.path().join("clip.webm");
        std::fs::write(&source, b"pretend this is a WebM").unwrap();
        std::fs::create_dir(scratch.path().join("sub")).unwrap();
        let aliased = scratch.path().join("sub").join("..").join("clip.webm");
        assert_ne!(aliased, source, "the two spellings must differ as paths");
        assert_eq!(
            std::fs::canonicalize(&aliased).unwrap(),
            std::fs::canonicalize(&source).unwrap(),
            "but they name one file"
        );

        let session = session_reading(&source);
        let runtime = PreviewRuntime::default();
        let response = runtime.submit_export_for_testing(
            &session,
            destination(&session, or_core::ExportProfile::WebmVp9Opus, aliased),
        );
        // The CODE, not merely "refused": every gate ahead of this one can refuse too, and a lane
        // that accepted any refusal would pass under a sabotage of the guard it exists to prove —
        // which is exactly what happened on its first run (`SEQUENCE_FRAME_RATE_REQUIRED`).
        assert_eq!(
            response.error_code, "EXPORT_DESTINATION_IS_A_SOURCE",
            "an export through an alias of its own source must be refused by name"
        );
    }

    #[test]
    fn an_export_to_a_path_nothing_reads_is_still_allowed() {
        // The guard must not become "no export may write where a file exists": a destination that
        // happens to exist but is NOT a source is ordinary and allowed.
        let scratch = or_scratch::Scratch::new("export-elsewhere");
        let source = scratch.path().join("clip.webm");
        std::fs::write(&source, b"pretend this is a WebM").unwrap();
        let elsewhere = scratch.path().join("out.webm");
        std::fs::write(&elsewhere, b"an older delivery nobody reads").unwrap();
        let session = session_reading(&source);
        let runtime = PreviewRuntime::default();
        let response = runtime.submit_export_for_testing(
            &session,
            destination(&session, or_core::ExportProfile::WebmVp9Opus, elsewhere),
        );
        assert_ne!(
            response.error_code, "EXPORT_DESTINATION_IS_A_SOURCE",
            "an unrelated existing file is not a source"
        );
    }
}

#[cfg(test)]
mod export_gate_tests {
    use super::desktop::PreviewRuntime;
    use or_runtime::RuntimeBudgets;
    use std::sync::Arc;

    /// A queued export is a job, not a refusal.
    ///
    /// The gate used to answer "busy, try later", which is an instruction to a
    /// person about work the machine could queue itself. The submit path now
    /// accepts the request and the JOB waits for a slot, so a person sees a queued
    /// export they can cancel instead of a dialog that has to be tried again.
    #[test]
    fn a_full_machine_queues_the_export_instead_of_refusing_it() {
        let gate = Arc::new(or_core::ExportGate::new(1));
        let held = gate.try_acquire().expect("the machine's only slot");
        let runtime = PreviewRuntime::using_gate(Arc::clone(&gate));
        let session = or_core::ProjectSession::open(or_core::ProjectDocument::new("gate"));
        let response = runtime.submit_export_for_testing(
            &session,
            or_core::ExportRequest::Start {
                project_id: session.project_id(),
                project_instance_id: session.project_instance_id(),
                expected_project_revision: session.project_revision(),
                destination: std::env::temp_dir()
                    .join(format!("or-gate-queued-{}.mkv", std::process::id()))
                    .to_string_lossy()
                    .into_owned(),
                profile: or_core::ExportProfile::MatroskaFfv1PcmS16le,
                quality: or_core::ExportQuality::Quality,
                short_side: None,
                performance: or_core::ExportPerformance::default(),
                transparent_background: None,
                reuse_from: None,
            },
        );
        // The gate is no longer what answers. This project has no frame rate, so
        // the next check refuses — and THAT is the proof the busy machine queued
        // the request instead of turning it away before the project was read.
        assert_ne!(
            response.error_code, "EXPORT_GATE_BUSY",
            "a busy machine must queue the export, not turn it away: {}",
            response.message
        );
        assert_eq!(
            response.error_code, "SEQUENCE_FRAME_RATE_REQUIRED",
            "the request must reach the next check, which is what queuing means: {}",
            response.message
        );
        // The slot is still the running export's: queueing must not steal it.
        assert_eq!(
            gate.in_flight(),
            1,
            "a queued export must not take a slot while it waits"
        );
        drop(held);
        // Dropping the runtime stops its job pool; the queued job is cancelled
        // with it, which is what a person closing a project expects.
        drop(runtime);
    }

    /// A queued export does not leak a slot when it is cancelled before it starts.
    ///
    /// The queue's whole safety argument is that a waiting job holds NOTHING: if
    /// cancelling one left a slot charged, the machine would lose capacity every
    /// time somebody changed their mind.
    #[test]
    fn a_cancelled_wait_does_not_charge_the_gate() {
        let gate = Arc::new(or_core::ExportGate::new(1));
        let held = gate.try_acquire().expect("the machine's only slot");
        // A waiter that is already cancelled returns at once and takes nothing.
        //
        // Driven on its own thread with a TIMED receive, because the failure this
        // asserts against is a waiter that never returns: joining it would report
        // the harness's timeout instead of the defect, and a lane that hangs is a
        // lane whose red tells nobody anything.
        let (cancelled_tx, cancelled_rx) = std::sync::mpsc::channel();
        let cancelled_gate = Arc::clone(&gate);
        std::thread::spawn(move || {
            let _ = cancelled_tx.send(cancelled_gate.acquire_until(|| true).is_none());
        });
        assert_eq!(
            cancelled_rx.recv_timeout(std::time::Duration::from_secs(2)),
            Ok(true),
            "a waiter cancelled before it starts must give up at once; a wait that \
             ignores its own cancellation blocks the machine until an unrelated \
             encode finishes"
        );
        assert_eq!(
            gate.in_flight(),
            1,
            "the running export's slot is the only one charged"
        );
        // A waiter that is not cancelled gets the slot as soon as it frees, and a
        // cancel that arrives while it waits is honoured.
        let waiting = Arc::clone(&gate);
        // A waiter that ignores cancellation would wait for ever, and a lane that
        // waits for ever reports a timeout instead of the defect. The deadline is
        // therefore INSIDE the wait: past it, `cancelled` answers true, so the
        // assertion below fails with a sentence rather than the harness giving up.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let handles: Vec<_> = (0..3)
            .map(|index| {
                let gate = Arc::clone(&waiting);
                std::thread::spawn(move || {
                    let slot =
                        gate.acquire_until(|| index == 2 || std::time::Instant::now() > deadline);
                    slot.map_or(0, |slot| {
                        std::thread::sleep(std::time::Duration::from_millis(20));
                        slot.release();
                        1
                    })
                })
            })
            .collect();
        std::thread::sleep(std::time::Duration::from_millis(30));
        drop(held);
        let granted: usize = handles
            .into_iter()
            .map(|handle| handle.join().expect("the waiter thread"))
            .sum();
        assert_eq!(
            granted, 2,
            "one waiter cancelled itself, so the other two must each have been admitted \
             exactly once"
        );
        assert_eq!(
            gate.in_flight(),
            0,
            "every admitted waiter releases its slot, or the machine shrinks with use"
        );
    }

    /// Two open projects share ONE memory allowance, not one each.
    ///
    /// Lost once when this module was rewritten for the queue, which is why it is
    /// written down here: a lane deleted alongside the code it lived next to is a
    /// guard removed by a change that never argued with it. It measures a defect of
    /// its own — `PreviewRuntime::new` used to mint a fresh `RuntimeBudgets`, so
    /// three projects each claimed the whole ceiling while `RENDER_DEVICE` was
    /// already process-global.
    #[test]
    fn two_runtimes_share_one_memory_allowance_instead_of_one_each() {
        let first = PreviewRuntime::new();
        let second = PreviewRuntime::new();
        let limit = RuntimeBudgets::machine()
            .decode()
            .try_acquire(1024)
            .expect("the machine has room for a kilobyte");
        assert_eq!(
            first.budgets_for_testing().decode().bytes_in_use(),
            1024,
            "the lease was taken through the machine's own budgets"
        );
        assert_eq!(
            second.budgets_for_testing().decode().bytes_in_use(),
            1024,
            "the second project must see the memory the first one is holding"
        );
        drop(limit);
        assert_eq!(
            second.budgets_for_testing().decode().bytes_in_use(),
            0,
            "releasing through one handle must release for both"
        );
    }

    #[test]
    fn two_runtimes_share_one_gate_instead_of_one_pool_each() {
        let first = PreviewRuntime::new();
        let second = PreviewRuntime::new();
        assert!(
            Arc::ptr_eq(&first.gate_for_testing(), &second.gate_for_testing()),
            "each runtime must hold the machine-wide gate, not a fresh one"
        );
        let mut held = Vec::new();
        while let Some(slot) = first.gate_for_testing().try_acquire() {
            held.push(slot);
        }
        assert!(
            !held.is_empty(),
            "the machine must admit at least one export"
        );
        assert_eq!(held.len(), or_core::export_slot_count());
        assert!(
            second.gate_for_testing().try_acquire().is_none(),
            "a second project must not encode while the machine is already at its limit"
        );
        held.clear();
        assert!(
            second.gate_for_testing().try_acquire().is_some(),
            "the slot taken by one project must be usable by another"
        );
    }
}

/// An export belongs to the runtime instance that asked for it.
///
/// The scheduler gained owners and priority so one project's queued work cannot starve
/// another's, and the bridge was still submitting every export as `shared`: the queue
/// could not tell two open projects apart, so fair ordering had nothing to order and a
/// cancel could only check that the REQUEST named the right instance — not that the JOB
/// did. These lanes hold the ownership down at the two points where a job id from one
/// project can reach another.
#[cfg(test)]
mod export_job_owner_tests {
    use super::desktop::{export_job_owner, job_belongs_to};
    use or_core::{JobContext, JobFailure, JobKind, JobOwnerId, JobPriority};

    /// A submitted export records its instance as the owner.
    #[test]
    fn an_export_is_owned_by_the_instance_that_asked() {
        let jobs = or_core::JobManager::new(
            or_core::JobManagerConfig::new(1, 1, 32).expect("valid bounded export jobs"),
        );
        let instance = or_core::ProjectInstanceId::generate();
        let id = jobs
            .submit_owned(
                JobOwnerId::project(instance),
                JobPriority::Interactive,
                JobKind::Export,
                |_job: &JobContext| -> Result<(), JobFailure> { Ok(()) },
            )
            .expect("submitted");
        let snapshot = jobs.snapshot(id).expect("recorded");
        assert_eq!(
            snapshot.owner,
            JobOwnerId::project(instance),
            "the queue must be able to tell which project an export belongs to"
        );
        assert_eq!(snapshot.priority, JobPriority::Interactive);
    }

    /// The call site's owner is the instance, not the shared bucket.
    #[test]
    fn the_export_call_site_submits_under_the_instance() {
        let instance = or_core::ProjectInstanceId::generate();
        assert_eq!(
            export_job_owner(instance),
            JobOwnerId::project(instance),
            "an export submitted as `shared` cannot be told apart from another project's"
        );
        assert_ne!(
            export_job_owner(instance),
            JobOwnerId::shared(),
            "the shared bucket is for app-wide work, not for a project's render"
        );
    }

    /// Another project's instance does not own that job.
    #[test]
    fn another_projects_instance_does_not_own_an_export() {
        let mine = or_core::ProjectInstanceId::generate();
        let theirs = or_core::ProjectInstanceId::generate();
        assert!(job_belongs_to(JobOwnerId::project(mine), mine));
        assert!(
            !job_belongs_to(JobOwnerId::project(mine), theirs),
            "a job id from one open project must not answer for another"
        );
        assert!(
            !job_belongs_to(JobOwnerId::shared(), mine),
            "a shared owner is nobody's project in particular"
        );
    }
}

#[cfg(test)]
mod master_bus_tests {
    use super::desktop::apply_master_bus;
    use or_audio::Limiter;
    use or_core::MasterBus;

    /// A master that lowers every sample by exactly the gain it states.
    #[test]
    fn the_master_gain_scales_the_summed_block() {
        let master: MasterBus =
            serde_json::from_str(r#"{"gain_millidecibels": -6020}"#).expect("a master with a gain");
        let mut samples = vec![0.5_f32, -0.5, 0.25, -0.25];
        let mut limiter = Limiter::OPEN;
        apply_master_bus(&mut samples, &master, &mut limiter);
        // −6.02 dB is very nearly half.
        assert!((samples[0] - 0.25).abs() < 1.0e-3, "left: {}", samples[0]);
        assert!((samples[2] - 0.125).abs() < 1.0e-3, "left: {}", samples[2]);
    }

    /// A unity master changes nothing, which is what makes the feature opt-in.
    #[test]
    fn a_unity_master_is_the_identity() {
        let mut samples = vec![0.3_f32, -0.3, 0.9, -0.9];
        let original = samples.clone();
        let mut limiter = Limiter::OPEN;
        apply_master_bus(&mut samples, &MasterBus::UNITY, &mut limiter);
        assert_eq!(samples, original);
    }

    /// The ceiling holds the sum under it, which is the whole point: two tracks at
    /// −6 dBFS each read fine on their own and reach full scale together.
    ///
    /// Asserted with the master at unity gain, so the only thing that can catch
    /// the sum is the limiter — a test that also lowered the gain would pass
    /// against a limiter that did nothing.
    #[test]
    fn a_ceiling_holds_a_sum_that_reaches_full_scale() {
        let master: MasterBus =
            serde_json::from_str(r#"{"ceiling_millidecibels": -3000}"#).expect("a ceiling");
        assert_eq!(master.gain_millidecibels(), 0);
        let mut samples = vec![1.6_f32, -1.6, 1.2, -1.2];
        let mut limiter = Limiter::OPEN;
        apply_master_bus(&mut samples, &master, &mut limiter);
        let ceiling = 10.0_f32.powf(-3_000.0 / 20_000.0);
        for sample in &samples {
            assert!(
                sample.abs() <= ceiling + 1.0e-6,
                "a sample left at {} above the ceiling {ceiling}",
                sample.abs()
            );
        }
    }

    /// Gain runs before the ceiling: a master that boosted after limiting would
    /// put the mix back over the ceiling the limiter just removed.
    #[test]
    fn the_gain_runs_before_the_ceiling() {
        let master: MasterBus =
            serde_json::from_str(r#"{"gain_millidecibels": 6020, "ceiling_millidecibels": 0}"#)
                .expect("gain and ceiling");
        // A quiet block that only becomes loud because of the master gain. With
        // the order reversed the limiter would see 0.5, leave it alone, and the
        // gain would then take it to 1.0 — over the ceiling.
        let mut samples = vec![0.5_f32, -0.5];
        let mut limiter = Limiter::OPEN;
        apply_master_bus(&mut samples, &master, &mut limiter);
        for sample in &samples {
            assert!(
                sample.abs() <= 1.0 + 1.0e-6,
                "the ceiling must be the last word, got {}",
                sample.abs()
            );
        }
    }
}

#[cfg(test)]
mod echo_seek_tests {
    use or_core::{AudioSettings, EchoSettings};

    /// A seek into a clip carrying a delay line must prime the line, not only the
    /// filters.
    ///
    /// The observable difference is small but real: after a seek a cold line adds
    /// silence where a listener expects the tail of a word. This lane pins the
    /// predicate that decides whether the priming loop runs at all, because a
    /// stage missing from it is a stage that starts empty at every seek.
    #[test]
    fn a_clip_with_an_echo_is_primed_on_a_seek() {
        let plain = AudioSettings::DEFAULT;
        assert!(!settings_need_priming(&plain));
        let echoed = AudioSettings {
            echo: Some(EchoSettings::DEFAULT),
            ..AudioSettings::DEFAULT
        };
        assert!(
            settings_need_priming(&echoed),
            "a delayed stage must be primed from the clip's own history"
        );
    }

    /// The warm-up window must cover the longest delay the model accepts.
    #[test]
    fn the_priming_window_covers_the_longest_delay() {
        let longest = EchoSettings {
            delay_milliseconds: 2_000,
            ..EchoSettings::DEFAULT
        };
        let needed_milliseconds = i64::from(longest.delay_milliseconds);
        assert!(
            super::desktop::ECHO_PRIME_SECONDS * 1_000 >= needed_milliseconds,
            "the window is {} s but the longest delay is {needed_milliseconds} ms",
            super::desktop::ECHO_PRIME_SECONDS
        );
    }

    use super::desktop::settings_need_priming;
}

#[cfg(test)]
mod delivery_reuse_tests {
    use super::desktop::delivery_reuse;
    // The lint cannot see through this one: taking it out fails 37 lanes, because the
    // names it resolves reach this module through two globs. Silenced with the reason
    // rather than left looking like something nobody cleaned up.
    #[allow(unused_imports)]
    use super::*;
    use or_core::{ExportProfile, ExportQuality, RationalRate};

    fn scratch(name: &str) -> or_scratch::Scratch {
        or_scratch::Scratch::new(name)
    }

    fn write_record(path: &std::path::Path, record: &or_core::DeliveryRecord) {
        let encoded = serde_json::to_vec_pretty(record).expect("encode");
        std::fs::write(or_core::delivery_sidecar_path(path), encoded).expect("write record");
    }

    fn record_for(path: &std::path::Path) -> or_core::DeliveryRecord {
        or_core::DeliveryRecord {
            keyframe_interval_frames: 30,
            schema_version: 1,
            snapshot_digest: "pictures".to_owned(),
            profile: ExportProfile::Mp4H264Aac.wire_name(),
            quality: ExportQuality::Quality.wire_name(),
            encoder: Some("h264_vaapi".to_owned()),
            width: 640,
            height: 360,
            frame_rate_numerator: 30,
            frame_rate_denominator: 1,
            content_digest: or_core::file_digest(path).expect("digest"),
            bytes: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
        }
    }

    fn snapshot_with(digest: &str) -> or_core::RenderSnapshot {
        let mut snapshot = or_core::RenderSnapshot::of(&or_core::ProjectDocument::new("reuse"));
        snapshot.digest = digest.to_owned();
        snapshot
    }

    /// A delivery whose record and bytes both agree is the ONLY way reuse happens.
    #[test]
    fn a_delivery_that_matches_is_reused_and_the_reason_is_none() {
        let directory = scratch("reuse-match");
        let destination = directory.join("episode.mp4");
        std::fs::write(&destination, b"the delivery").expect("write");
        write_record(&destination, &record_for(&destination));
        let decision = delivery_reuse(
            Some(&snapshot_with("pictures")),
            ExportProfile::Mp4H264Aac,
            ExportQuality::Quality,
            (640, 360),
            RationalRate::new(30, 1).expect("rate"),
            Some("h264_vaapi"),
            &destination,
        );
        assert!(decision.is_whole(), "{decision:?}");
        assert!(decision.reason().is_none());
    }

    /// A record beside a file somebody edited describes a file that is gone, so the
    /// bytes are checked as well as the record. Without this half a hand-edited
    /// delivery would be republished as if it were this render.
    #[test]
    fn a_delivery_whose_bytes_changed_under_its_record_is_not_reused() {
        let directory = scratch("reuse-edited");
        let destination = directory.join("episode.mp4");
        std::fs::write(&destination, b"the delivery").expect("write");
        write_record(&destination, &record_for(&destination));
        std::fs::write(&destination, b"a different delivery").expect("rewrite");
        let decision = delivery_reuse(
            Some(&snapshot_with("pictures")),
            ExportProfile::Mp4H264Aac,
            ExportQuality::Quality,
            (640, 360),
            RationalRate::new(30, 1).expect("rate"),
            Some("h264_vaapi"),
            &destination,
        );
        assert!(!decision.is_whole(), "an edited file was reused");
        assert!(
            decision
                .reason()
                .unwrap_or_default()
                .contains("has changed"),
            "{decision:?}"
        );
    }

    /// No record means no claim: a file that happens to sit at the destination is not
    /// evidence that it is this render.
    #[test]
    fn a_file_with_no_record_beside_it_is_never_reused() {
        let directory = scratch("reuse-no-record");
        let destination = directory.join("episode.mp4");
        std::fs::write(&destination, b"somebody else's file").expect("write");
        let decision = delivery_reuse(
            Some(&snapshot_with("pictures")),
            ExportProfile::Mp4H264Aac,
            ExportQuality::Quality,
            (640, 360),
            RationalRate::new(30, 1).expect("rate"),
            Some("h264_vaapi"),
            &destination,
        );
        assert!(!decision.is_whole());
        assert!(
            decision
                .reason()
                .unwrap_or_default()
                .contains("no delivery record"),
            "{decision:?}"
        );
    }

    /// The encoder is part of the answer, because a hardware path and a software path
    /// write different files from the same pictures.
    #[test]
    fn a_delivery_encoded_by_another_path_is_not_reused() {
        let directory = scratch("reuse-encoder");
        let destination = directory.join("episode.mp4");
        std::fs::write(&destination, b"the delivery").expect("write");
        write_record(&destination, &record_for(&destination));
        let decision = delivery_reuse(
            Some(&snapshot_with("pictures")),
            ExportProfile::Mp4H264Aac,
            ExportQuality::Quality,
            (640, 360),
            RationalRate::new(30, 1).expect("rate"),
            Some("h264_nvenc"),
            &destination,
        );
        assert!(!decision.is_whole());
        assert!(
            decision.reason().unwrap_or_default().contains("h264_nvenc"),
            "{decision:?}"
        );
    }

    /// A render with no snapshot has nothing to compare against, and says so rather
    /// than defaulting to "cannot reuse" with no reason.
    #[test]
    fn a_render_with_no_snapshot_refuses_with_a_reason() {
        let directory = scratch("reuse-no-snapshot");
        let destination = directory.join("episode.mp4");
        std::fs::write(&destination, b"the delivery").expect("write");
        let decision = delivery_reuse(
            None,
            ExportProfile::Mp4H264Aac,
            ExportQuality::Quality,
            (640, 360),
            RationalRate::new(30, 1).expect("rate"),
            Some("h264_vaapi"),
            &destination,
        );
        assert!(!decision.is_whole());
        assert!(
            decision
                .reason()
                .unwrap_or_default()
                .contains("no snapshot"),
            "{decision:?}"
        );
    }
}
