//! Bridge view types and their conversions from `or_core` values.
//!
//! They are data only: the opaque handle, its methods and the error conversion
//! live in `project.rs`, which re-exports this module so the generated bridge
//! keeps the same public paths.

#[cfg(target_os = "android")]
use crate::android_media_io::capability_for;
use crate::transcription::{ModelDownload, TranscriptionModelInfo};
use or_core::{JobSnapshot, JobState};

#[cfg(target_os = "android")]
use or_core::{MediaSourceRef, prepare_media_import_from_probe};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaptionFileFormatView {
    Srt,
    WebVtt,
}

#[derive(Clone, Debug)]
pub struct ProjectView {
    pub project_id: String,
    pub project_instance_id: String,
    pub revision: u64,
    pub name: String,
    pub dirty: bool,
    pub descriptor_path: String,
}

#[derive(Clone, Debug)]
pub struct ProjectActionResult {
    pub succeeded: bool,
    pub error_code: String,
    pub message: String,
    pub view: Option<ProjectView>,
}

/// One clip's full serialized content and settings, as a clipboard carries it.
///
/// The two JSON strings are the core's own wire shapes for `ClipContent` and
/// `ClipSettings`: a paste hands them back unchanged so every clip-level
/// property survives, and a bridge cannot silently drop a field it did not
/// enumerate.
#[derive(Clone, Debug)]
pub struct ProjectTimelineClipSnapshotView {
    pub content_json: String,
    pub settings_json: String,
    pub timeline_duration_numerator: i64,
    pub timeline_duration_denominator: u32,
}

/// What an OpenTimelineIO import added.
///
/// `unresolved` names the references whose files are not on this host: their
/// clips are skipped rather than placed against the wrong reel, and the surface
/// repeats them so the person can relink or find the media.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectOtioImportView {
    pub tracks: u32,
    pub clips: u32,
    pub skipped: u32,
    pub unresolved: Vec<String>,
    /// References that resolved to a file the named track cannot carry.
    ///
    /// A timeline can name a sound file on a Video track, or the reverse; the
    /// clip is skipped and named rather than inserted somewhere it cannot play.
    pub mismatched: Vec<String>,
}

/// What an OpenTimelineIO export produced.
///
/// `skipped` is not a failure: OTIO has no title tool and no compound clip, so
/// those clips are reported instead of being dropped in silence. `complete` is
/// the one flag a surface needs to say whether the file carries the whole cut.
pub struct ProjectOtioExportView {
    pub json: String,
    pub clips: u32,
    pub gaps: u32,
    pub complete: bool,
    pub skipped: Vec<ProjectOtioSkippedView>,
}

/// One clip OTIO could not carry, named by its track and kind.
pub struct ProjectOtioSkippedView {
    pub track: String,
    pub content: String,
}

/// What a batch relink did, file by file.
///
/// `succeeded` says the batch RAN, not that every file was fixed: a folder that
/// matched one of four sources is a useful outcome, and reporting it as a failure
/// would send the person looking for a problem that is not there. The two lists
/// are what the app turns into "relinked 3, left 1 alone because…".
#[derive(Clone, Debug)]
pub struct ProjectMissingMediaRelinkView {
    pub succeeded: bool,
    pub error_code: String,
    pub error_message: String,
    pub relinked: Vec<String>,
    pub skipped: Vec<ProjectMissingMediaSkipView>,
}

/// One source a batch relink could not apply, and why.
#[derive(Clone, Debug)]
pub struct ProjectMissingMediaSkipView {
    pub media_id: String,
    pub reason: String,
    /// The files that made the choice ambiguous, when that is the reason.
    pub candidates: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ProjectCaptionImportPreviewView {
    pub format_name: String,
    pub cue_count: u64,
    pub formatting_loss_count: u64,
    pub empty_cues_skipped: u64,
    pub max_caption_text_bytes: u64,
    pub cues: Vec<ProjectCaptionCueView>,
}

#[derive(Clone, Debug)]
pub struct ProjectCaptionCueView {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct ProjectExportQueueItemView {
    pub job_id: String,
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
    pub status: String,
    pub current_frame: u64,
    pub total_frames: u64,
    pub position_in_queue: u32,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub detail: Option<String>,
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
    /// Measured export throughput in frames per second over a short window,
    /// `None` while the job is waiting or has not reported two ticks yet.
    pub fps_now: Option<f32>,
}

/// Per-job extended export settings crossing the bridge.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExportSettingsView {
    pub export_frame_rate_numerator: Option<u32>,
    pub export_frame_rate_denominator: Option<u32>,
    pub custom_width: Option<u32>,
    pub custom_height: Option<u32>,
    pub video_bit_depth: u32,
    pub video_bitrate_bps: Option<u64>,
    pub video_crf: Option<u32>,
    pub encode_preset: Option<String>,
    pub prores_profile: Option<String>,
    pub audio_codec: Option<String>,
    pub audio_bitrate_bps: Option<u32>,
    pub audio_sample_rate: u32,
    pub audio_bit_depth: String,
    pub audio_channels: u32,
}

impl Default for ExportSettingsView {
    fn default() -> Self {
        let defaults = or_core::ExportSettings::default();
        Self {
            export_frame_rate_numerator: defaults.export_frame_rate_numerator,
            export_frame_rate_denominator: defaults.export_frame_rate_denominator,
            custom_width: defaults.custom_width,
            custom_height: defaults.custom_height,
            video_bit_depth: u32::from(defaults.video_bit_depth),
            video_bitrate_bps: defaults.video_bitrate_bps,
            video_crf: defaults.video_crf,
            encode_preset: defaults.encode_preset,
            prores_profile: defaults.prores_profile,
            audio_codec: defaults.audio_codec,
            audio_bitrate_bps: defaults.audio_bitrate_bps,
            audio_sample_rate: defaults.audio_sample_rate,
            audio_bit_depth: defaults.audio_bit_depth,
            audio_channels: defaults.audio_channels,
        }
    }
}

impl From<ExportSettingsView> for or_core::ExportSettings {
    fn from(view: ExportSettingsView) -> Self {
        Self {
            export_frame_rate_numerator: view.export_frame_rate_numerator,
            export_frame_rate_denominator: view.export_frame_rate_denominator,
            custom_width: view.custom_width,
            custom_height: view.custom_height,
            video_bit_depth: view.video_bit_depth as u8,
            video_bitrate_bps: view.video_bitrate_bps,
            video_crf: view.video_crf,
            encode_preset: view.encode_preset,
            prores_profile: view.prores_profile,
            audio_codec: view.audio_codec,
            audio_bitrate_bps: view.audio_bitrate_bps,
            audio_sample_rate: view.audio_sample_rate,
            audio_bit_depth: view.audio_bit_depth,
            audio_channels: view.audio_channels,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ProjectExportQueueSnapshotView {
    pub running: Option<ProjectExportQueueItemView>,
    pub waiting: Vec<ProjectExportQueueItemView>,
    pub history: Vec<ProjectExportQueueItemView>,
}

#[derive(Clone, Debug)]
pub struct ProjectExportQueueResultView {
    pub succeeded: bool,
    pub error_code: String,
    pub message: String,
    pub snapshot: ProjectExportQueueSnapshotView,
}

#[derive(Clone, Debug)]
pub struct ProjectExportJobView {
    pub succeeded: bool,
    pub error_code: String,
    pub message: String,
    pub job_id: String,
    pub state: String,
    pub progress_completed: Option<u64>,
    pub progress_total: Option<u64>,
    /// Measured export throughput in frames per second over a short window,
    /// `None` while preparing or before two progress ticks have landed.
    pub progress_fps: Option<f32>,
    /// The encoder this job opened, when it reached that decision.
    pub detail: Option<String>,
    pub failure_message: Option<String>,
}

/// One speech model, as the app's picker and the chosen model both read it.
///
/// There used to be a second type beside this one — `ProjectTranscriptionModelOptionView` —
/// with the same ten fields and its own conversion function, because the picker
/// reads a LIST and the selection reads ONE. The Dart side folded both into the
/// same `ProjectTranscriptionModel`, so the second type only ever existed in the
/// bindings; one type answers both questions (evidence §119).
#[derive(Clone, Debug)]
pub struct ProjectTranscriptionModelView {
    pub model_id: String,
    pub label: String,
    pub version: String,
    pub license: String,
    pub language: String,
    pub size_bytes: u64,
    pub source: String,
    pub installed: bool,
    pub provider_available: bool,
    pub active: bool,
}

#[derive(Clone, Debug)]
pub struct ProjectModelDownloadView {
    pub download_id: String,
    pub model_id: String,
    pub destination: String,
    pub source: String,
    pub size_bytes: u64,
    pub license: String,
}

#[derive(Clone, Debug)]
pub struct ProjectTranscriptionJobView {
    pub job_id: String,
    pub state: String,
    pub progress_completed: Option<u64>,
    pub progress_total: Option<u64>,
    pub failure_message: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ProjectTranscriptSegmentView {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    pub confidence: f32,
}

#[derive(Clone, Debug)]
pub struct ProjectTranscriptProposalView {
    pub project_id: String,
    pub project_revision: u64,
    pub media_id: String,
    pub media_sha256: String,
    pub provider_id: String,
    pub model_id: String,
    pub model_version: String,
    pub model_license: String,
    pub language: String,
    pub max_caption_text_bytes: u64,
    pub segments: Vec<ProjectTranscriptSegmentView>,
}

pub(crate) fn transcription_model_view(
    info: TranscriptionModelInfo,
) -> ProjectTranscriptionModelView {
    ProjectTranscriptionModelView {
        model_id: info.model_id,
        label: info.label,
        version: info.version,
        license: info.license,
        language: info.language,
        size_bytes: info.size_bytes,
        source: info.source,
        installed: info.installed,
        provider_available: info.provider_available,
        active: info.active,
    }
}

pub(crate) fn model_download_view(download: ModelDownload) -> ProjectModelDownloadView {
    ProjectModelDownloadView {
        download_id: download.download_id,
        model_id: download.model_id,
        destination: download.destination,
        source: download.source,
        size_bytes: download.size_bytes,
        license: download.license,
    }
}

pub(crate) fn transcription_job_view(job: JobSnapshot) -> ProjectTranscriptionJobView {
    ProjectTranscriptionJobView {
        job_id: job.id.to_string(),
        state: job_state_name(job.state).to_owned(),
        progress_completed: job.progress.map(|progress| progress.completed),
        progress_total: job.progress.map(|progress| progress.total),
        failure_message: job.failure_message,
    }
}

/// The job state's name, for the callers inside this crate that used to spell it.
///
/// Kept as a function rather than deleted so the two modules that already import
/// it (`project_transcription.rs`) keep their call sites; the arms live in
/// `or_core::JobState::name`.
pub(crate) fn job_state_name(state: JobState) -> &'static str {
    state.name()
}

pub(crate) fn transcription_proposal_view(
    proposal: or_ai::TranscriptProposal,
) -> ProjectTranscriptProposalView {
    ProjectTranscriptProposalView {
        project_id: proposal.project_id.to_string(),
        project_revision: proposal.project_revision,
        media_id: proposal.media_id.to_string(),
        media_sha256: proposal.media_sha256,
        provider_id: proposal.provider_id,
        model_id: proposal.model_id,
        model_version: proposal.model_version,
        model_license: proposal.model_license,
        language: proposal.language,
        max_caption_text_bytes: or_core::MAX_TIMELINE_CAPTION_BYTES as u64,
        segments: proposal
            .segments
            .into_iter()
            .map(|segment| ProjectTranscriptSegmentView {
                start_ms: segment.start_ms,
                end_ms: segment.end_ms,
                text: segment.text,
                confidence: segment.confidence,
            })
            .collect(),
    }
}

pub(crate) fn transcription_error(
    error: crate::transcription::TranscriptionServiceError,
) -> ProjectBridgeError {
    ProjectBridgeError {
        code: "TRANSCRIPTION_UNAVAILABLE".to_owned(),
        message: error.to_string(),
    }
}

#[derive(Clone, Debug)]
pub struct ProjectMediaItemView {
    pub media_id: String,
    pub source_uri: String,
    pub format_names: Vec<String>,
    pub duration: Option<String>,
    pub video_details: Option<String>,
    pub audio_details: Option<String>,
    /// The companion tool recorded beside the media, when a sidecar exists.
    pub provenance_tool: Option<String>,
    pub provenance_version: Option<String>,
    /// The tool's own project file, so the source can be reopened.
    pub provenance_source_project: Option<String>,
    /// The exact argument vector, joined for display.
    pub provenance_command: Option<String>,
    /// A manifest or scene file that describes the result.
    pub provenance_manifest: Option<String>,
    /// The file the record describes, as the tool wrote it.
    pub provenance_output: Option<String>,
    /// The sidecar that carries the record, so a person can find it again.
    pub provenance_record: Option<String>,
    /// Whether the source file is still where the project says it is.
    ///
    /// A project records a URI, not a copy: a file that was moved, renamed or
    /// deleted leaves a clip that plays nothing. The editor has to say so, because
    /// the alternative is a decoder error in the viewer — "FFmpeg operation
    /// failed: No such file or directory" — which names neither the cause nor the
    /// one action that fixes it.
    pub source_available: bool,
    /// The catalogue asset this file is, when OR produced it.
    ///
    /// Absent for an ordinary import. The app uses it to say where a file came from
    /// and to answer which credit the project owes, without asking a command line.
    pub asset_id: Option<String>,
    /// The credit line the catalogue owes for `asset_id`, in the catalogue's words.
    ///
    /// Resolved here rather than in the app, so a licence corrected in a later build
    /// reaches every project that already used the asset.
    pub asset_credit: Option<String>,
    pub container_duration: Option<RationalTimeView>,
    pub first_video_duration: Option<RationalTimeView>,
    pub first_audio_duration: Option<RationalTimeView>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RationalTimeView {
    pub numerator: i64,
    pub denominator: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RationalRateView {
    pub numerator: u32,
    pub denominator: u32,
}

#[derive(Clone, Debug)]
pub struct ProjectTimelineSequenceSettingsView {
    pub project_id: String,
    pub project_instance_id: String,
    pub project_revision: u64,
    pub sequence_frame_rate: Option<RationalRateView>,
    pub sequence_canvas: Option<SequenceCanvasView>,
    /// How long each output frame's shutter stays open, in ten-thousandths of one
    /// frame interval.
    ///
    /// A number rather than the summary string: the app draws the control, and a
    /// string the bridge formatted would have to be parsed again to move a slider.
    pub shutter_basis_points: u16,
    /// The master gain, in millidecibels.
    pub master_gain_millidecibels: i32,
    /// The limiter ceiling below full scale, or `None` when there is no limiter.
    pub master_ceiling_millidecibels: Option<i32>,
}

/// Composition canvas exposed to the Flutter shell.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SequenceCanvasView {
    pub width: u32,
    pub height: u32,
}

/// The project-level AI video generation settings, plus every generated asset's
/// compatibility with them.
#[derive(Clone, Debug)]
pub struct ProjectAiGenerationView {
    pub project_id: String,
    pub project_instance_id: String,
    pub project_revision: u64,
    /// Whether the project file stores an explicit value (false means the 1920×
    /// 1080 @ 30 default every surface already used).
    pub stored: bool,
    pub width: u32,
    pub height: u32,
    pub frame_rate_numerator: u32,
    pub frame_rate_denominator: u32,
    pub generated_assets: Vec<ProjectGeneratedAssetView>,
    /// A sentence shown at export when regenerating a slower source is needed
    /// for true motion at the sequence frame rate.
    pub export_warning: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ProjectGeneratedAssetView {
    pub media_id: String,
    pub kind: String,
    pub source: Option<String>,
    pub width: u32,
    pub height: u32,
    pub frame_rate_numerator: u32,
    pub frame_rate_denominator: u32,
    pub compatible: bool,
    pub differences: Vec<String>,
    pub export_needs_regeneration: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PreviewFrameStepView {
    Previous,
    Next,
}

#[derive(Clone, Copy, Debug)]
pub enum PreviewPreparationActionView {
    Seek,
    Play,
    StepPrevious,
    StepNext,
    Tick,
}

#[derive(Clone, Debug)]
pub struct ProjectPreviewPreparationView {
    pub request_id: Option<u64>,
    pub sources: Vec<String>,
    pub state: ProjectPreviewStateView,
}

#[derive(Clone, Debug)]
pub struct ProjectPreviewStateView {
    pub position: RationalTimeView,
    pub presented_time: Option<RationalTimeView>,
    pub sequence_frame_rate: Option<RationalRateView>,
    pub content_end: Option<RationalTimeView>,
    pub playing: bool,
    pub generation: u64,
    pub frame_sequence: u64,
    pub width: u32,
    pub height: u32,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    /// The scopes of the presented frame, or `None` before any frame is shown.
    pub scopes: Option<PreviewScopesView>,
    /// Whether anything in the loaded programme makes a sound.
    ///
    /// The same answer the export gate uses to refuse a sound-only delivery of nothing, exposed so
    /// a dialog can say it BEFORE a person picks "Export audio" for a project that has none.
    /// Deliberately not derived from the track list: a video track with an audio-bearing clip makes
    /// sound, and a compound clip's sound comes from inside its sequence.
    pub carries_sound: bool,
    /// The held levels of every audio track, in track order.
    ///
    /// Empty until the first block has been mixed, which is the honest state: a
    /// meter that showed silence before any audio arrived could not be told from
    /// a meter reading a silent track.
    pub track_levels: Vec<TrackLevelView>,
    /// The held level of the summed output, or `None` before any block played.
    ///
    /// Every track can read under full scale while the sum clips; two tracks at
    /// -6 dBFS are each fine and together they are over. This is the only reading
    /// that says so.
    pub master_levels: Option<TrackLevelView>,
    /// The held levels of every named audio bus, in the project's own order.
    ///
    /// A group has its own fader, pan and stages between its tracks and the
    /// mix, so a group pulled down 10 dB must read 10 dB below the tracks that
    /// feed it. Measuring the tracks and calling it the group would accuse a
    /// bus its own fader already fixed, which is why these are taken after the
    /// fader in `BusMixer::finish_block`.
    ///
    /// Empty until a bus has received something: a group nothing feeds has no
    /// contribution to report, and a row reading 0 dBFS would be a claim about
    /// a measurement nobody made.
    pub bus_levels: Vec<TrackLevelView>,
    /// The programme's integrated loudness, or `None` before any audio.
    pub loudness: Option<LoudnessView>,
    /// The summed output's spectrum, in dB, lowest band first.
    ///
    /// Empty until a full analysis window has been heard, because a spectrum of a
    /// half-filled window is a spectrum of a step: the zeros it was initialised with
    /// are programme that never played.
    pub spectrum_db: Vec<f32>,
    /// The band edges in hertz, one `(low, high)` per entry of `spectrum_db`.
    ///
    /// Sent with the levels rather than hard-coded in the panel: the analyser owns
    /// the band layout, and a display that assumed a different one would draw its
    /// own axis labels over someone else's data.
    pub spectrum_edges_hz: Vec<f32>,
}

/// One frame's histogram, waveform and vectorscope.
///
/// One audio track's held levels.
///
/// The hold is what a person reads: a peak that only described the current block
/// would be gone before the eye arrived. `peak_db` is the loudest sample since the
/// last reset and `rms_db` the loudest block average, both in dBFS with -120 for
/// silence. `clipped_samples` counts samples at or above full scale, because one
/// clipped sample in a minute and a block of nothing but clipping are different
/// reports.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackLevelView {
    pub track_id: String,
    pub peak_db: f32,
    pub rms_db: f32,
    pub clipped_samples: u32,
}

/// The programme's integrated loudness, measured the way a delivery spec means it.
///
/// Separate from [`TrackLevelView`] because it answers a different question: a
/// track row says how loud a moment is, and this says how loud the **file** is
/// once everything has been summed and gated.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoudnessView {
    /// Integrated loudness in LUFS, or `None` when nothing passed the gate.
    pub integrated_lufs: Option<f32>,
    /// The distance from the broadcast target, positive when the programme is
    /// louder than it. `None` when nothing was measured.
    pub broadcast_distance_lu: Option<f32>,
    /// The same distance from the streaming target.
    pub streaming_distance_lu: Option<f32>,
    /// The largest **sample** peak, in dBFS.
    pub peak_dbfs: f32,
    /// The largest **inter-sample** peak, in dBTP, or `None` before anything was
    /// heard.
    ///
    /// A delivery spec asks about this number, not the one above: a file can
    /// pass a sample-peak limit and still clip between its samples. Measured by
    /// oversampling 4x with BS.1770-4's own interpolation filter, so it is
    /// comparable to `ffmpeg ebur128` rather than to a filter of our own design.
    pub true_peak_dbtp: Option<f32>,
    pub measured_blocks: u32,
}

/// Flat vectors rather than nested types: each is a grid of counts whose shape is
/// stated by its own length constant, and a nested type per scope would add three
/// generated Dart classes for three arrays.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PreviewScopesView {
    /// 256 counts of the luma distribution.
    pub luma: Vec<u32>,
    pub red: Vec<u32>,
    pub green: Vec<u32>,
    pub blue: Vec<u32>,
    /// `waveform_columns * waveform_bands` counts, column-major.
    pub waveform: Vec<u32>,
    pub waveform_columns: u32,
    pub waveform_bands: u32,
    /// `vectorscope_size * vectorscope_size` counts, row-major over (Cb, Cr).
    pub vectorscope: Vec<u32>,
    pub vectorscope_size: u32,
    /// How many visible pixels were counted. Zero means nothing is visible.
    pub pixels: u32,
    /// The most populated luma level and its count, so the panel can mark the
    /// level the picture actually sits at rather than the first bin.
    pub peak_level: u32,
    pub peak_count: u32,
    /// Visible pixels at level 0 and at level 255: a count, not a flag, because
    /// one specular highlight is not a clipped picture.
    pub clipped_low: u32,
    pub clipped_high: u32,
}

impl PreviewScopesView {
    /// Not `pub`: a public function in this module becomes a bridge call, and
    /// the code generator then binds the renderer's `Scopes` as an opaque handle
    /// nobody can construct. This is a conversion the bridge does internally.
    pub(crate) fn from_scopes(scopes: &or_render::scopes::Scopes) -> Self {
        let (level, count) = scopes.luma_peak();
        let (clipped_low, clipped_high) = scopes.clipped();
        Self {
            luma: scopes.luma.clone(),
            red: scopes.red.clone(),
            green: scopes.green.clone(),
            blue: scopes.blue.clone(),
            waveform: scopes.waveform.clone(),
            waveform_columns: or_render::scopes::WAVEFORM_COLUMNS as u32,
            waveform_bands: or_render::scopes::WAVEFORM_BANDS as u32,
            vectorscope: scopes.vectorscope.clone(),
            vectorscope_size: or_render::scopes::VECTORSCOPE_SIZE as u32,
            pixels: scopes.pixels,
            peak_level: level as u32,
            peak_count: count,
            clipped_low,
            clipped_high,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimelineTrackKindView {
    Video,
    Audio,
    Text,
    Caption,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimelineTrimEdgeView {
    Start,
    End,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimelineSnapOperationView {
    Move,
    TrimStart,
    TrimEnd,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimelineSnapMovingAnchorView {
    None,
    Start,
    End,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimelineSnapTargetKindView {
    None,
    TimelineZero,
    ClipStart,
    ClipEnd,
    Marker,
}

#[derive(Clone, Debug)]
pub struct ProjectTimelineTrackView {
    pub track_id: String,
    pub kind: TimelineTrackKindView,
    pub state: ProjectTimelineTrackStateView,
    pub clip_count: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectTimelineTrackStateView {
    pub locked: bool,
    pub visible: bool,
    pub muted: bool,
    pub solo: bool,
    /// The track's fader, in millidecibels, applied to everything it carries
    /// after the clip's own gain and fades.
    pub gain_millidecibels: i32,
    /// Where the track sits in the stereo field, in basis points.
    pub pan_basis_points: i16,
    /// Effects the track applies to everything it draws, in evaluation order.
    ///
    /// Carried as the bridge's own entry shape rather than `EffectReference`
    /// because the generator cannot represent a foreign enum: an `EffectReference`
    /// field becomes an opaque handle with no constructor, and the binding does not
    /// compile. The entry shape is the same one a saved look uses, so a track stack
    /// and a preset travel the same way.
    pub effects: Vec<crate::api::effect_library::EffectPresetEntryView>,
    /// Whether an update writes `effects` as the track's whole stack.
    ///
    /// A flag rather than an empty list meaning "none": a control that moves the
    /// fader must leave the grade alone, and an empty list is also what a track
    /// with no grade looks like.
    pub update_effects: bool,
    /// The named bus this track feeds, or `None` for the master.
    ///
    /// A string because a bus id is a UUID and the bridge's own views spell every
    /// id as text; `None` is the master, which is a real answer and not a missing
    /// one.
    pub bus: Option<String>,
    /// Whether an update writes `bus`, including writing `None` for the master.
    ///
    /// The same rule `update_effects` follows, and for the same reason: without it
    /// "back to the master" and "do not touch the grouping" are one value, so
    /// choosing Master in the mixer would answer "kept what was there" and a person
    /// would watch the chip change and hear no difference.
    pub update_bus: bool,
    /// How much of this track goes through `bus`, in basis points of its own
    /// signal. `10_000` for a track in a group is "all of it", which is what every
    /// project written before sends existed expects to hear.
    pub send_basis_points: u16,
    /// Whether an update writes `send_basis_points`.
    ///
    /// The same flag rule as `update_bus`: a send left out of a write means "keep
    /// the share this track has", and writing zero instead would silence a group
    /// every time somebody moved a fader.
    pub update_send: bool,
    /// Whether that share leaves before this track's fader rather than after it.
    ///
    /// `false` is the post-fader send every project written before the field had:
    /// the room follows the fader. `true` is a parallel tap — the fader stops
    /// deciding how much reaches the bus, and its own output still reaches the
    /// master in full.
    pub send_is_pre_fader: bool,
    /// Whether an update writes `send_is_pre_fader`.
    ///
    /// A third flag rather than a value folded into the share, because how much
    /// leaves and where it leaves from are separate decisions: a control that
    /// moved the send level must not silently make a tap a split.
    pub update_send_pre_fader: bool,
}

/// The answer to a group being created.
///
/// Carries the new id so a surface can select the group it just made rather than
/// asking which entry is new — a screen that re-reads the list and guesses is a
/// screen that can guess wrong when two calls land together.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectBusResult {
    pub succeeded: bool,
    pub error_code: String,
    pub message: String,
    pub bus_id: String,
}

/// A named channel several tracks feed.
///
/// The bridge's own shape rather than `or_core::AudioBus` for the same reason a
/// track's effects are: the generator cannot represent a foreign type with
/// private fields, and a view is the boundary where that is decided.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectAudioBusView {
    pub id: String,
    pub name: String,
    /// What the bus does to the sound in one line, so a picker can say it without
    /// a second call per row.
    pub summary: String,
    /// The room's decay, or `0` when the bus has no room.
    ///
    /// Carried as NUMBERS beside the sentence so the editor can open a slider where
    /// the group actually is. A panel that started every group at the default would
    /// make the first slider drag silently reset a room somebody chose on the
    /// command line.
    pub room_decay_milliseconds: u16,
    /// The room's mix on the same terms.
    pub room_mix_hundredths: u16,
    /// Whether the group's output is silenced.
    ///
    /// A flag rather than a word inside `summary`, because the mixer draws it as a
    /// switch: a surface that had to parse "muted" back out of a sentence would be
    /// inventing a second definition of the state it is displaying.
    pub muted: bool,
    /// Whether the group is the one being auditioned.
    pub solo: bool,
    /// The group's fader, in millidecibels.
    ///
    /// Carried beside the room's numbers for the same reason they are: a control
    /// that started every group at unity would reset a fader somebody set on the
    /// command line the first time it was touched.
    pub gain_millidecibels: i32,
    /// Where the group sits in the stereo field, in basis points.
    pub pan_basis_points: i16,
}

#[derive(Clone, Debug)]
pub struct ProjectTimelineTracksView {
    pub project_id: String,
    pub project_instance_id: String,
    pub project_revision: u64,
    pub items: Vec<ProjectTimelineTrackView>,
    /// The named buses this project mixes through, in creation order.
    ///
    /// Carried on the TRACK LIST rather than in a call of its own because the
    /// thing a surface does with them is explain the tracks it is already
    /// drawing: a bus picker with no buses, or a track naming a bus the list did
    /// not arrive with, is a screen that has to ask twice for one answer.
    pub buses: Vec<ProjectAudioBusView>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimelineClipContentKindView {
    Media,
    Text,
    Caption,
    /// A clip whose content is a sequence, named by [`ProjectTimelineClipView::sequence_id`].
    Compound,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FontIdentityView {
    BundledInter,
    BeVietnamPro,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextWeightView {
    Regular,
    Medium,
    Semibold,
    Bold,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextAlignmentView {
    Start,
    Center,
    End,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProjectTextColorView {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    pub alpha: u8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextVerticalAnchorView {
    Top,
    Center,
    Bottom,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProjectTextBackgroundView {
    pub color: ProjectTextColorView,
    pub padding_milli_points: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProjectTextFormattingView {
    pub font: FontIdentityView,
    pub size_milli_points: u32,
    pub weight: TextWeightView,
    pub alignment: TextAlignmentView,
    pub color: ProjectTextColorView,
    pub anchor: TextVerticalAnchorView,
    pub offset_x_basis_points: i16,
    pub offset_y_basis_points: i16,
    pub background: Option<ProjectTextBackgroundView>,
    pub opacity_basis_points: u16,
    /// Line height as per-mille of the type size; 1320 is the historical value.
    pub line_height_permille: u16,
    /// Tracking in milli-points; 0 keeps the shipped spacing.
    pub letter_spacing_milli_points: i32,
}

/// What the linked export engine carries on this host.
///
/// Presence comes from the encoder lookup the writer itself uses, so the dialog
/// cannot claim a profile the writer would refuse.
///
/// Serialized as the JSON body of `GET /api/export/capabilities` for the Web
/// surface: the browser reads the same measured capability the desktop window
/// reads through the Rust bridge, not a compiled-in assumption.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct ExportCapabilityView {
    /// The H.264 encoder this build picks first, by FFmpeg name.
    pub h264_encoder: Option<String>,
    /// True when that encoder reads GPU surfaces.
    pub h264_hardware: bool,
    pub mp4_available: bool,
    pub webm_available: bool,
    pub lossless_available: bool,
    pub prores_available: bool,
    /// The profile a new export dialog should select, by wire name.
    pub preferred_profile: String,
    pub h265_encoder: Option<String>,
    pub h265_available: bool,
    pub av1_encoder: Option<String>,
    pub av1_available: bool,
    pub webm_av1_available: bool,
    pub mp4_av1_available: bool,
    pub h264_max_dimension: u32,
    pub h265_max_dimension: u32,
    pub h264_10bit: bool,
    pub h265_10bit: bool,
    /// Whether the hardware encoder itself takes 10-bit (not only a software
    /// fallback such as libx264). `h264_10bit` can be true while this is false.
    pub h264_10bit_hardware: bool,
    pub h265_10bit_hardware: bool,
    pub vp9_10bit: bool,
    pub av1_10bit: bool,
    pub aac_available: bool,
    pub opus_available: bool,
    pub flac_available: bool,
    pub alac_available: bool,
    pub pcm24_available: bool,
    pub pcm_f32_available: bool,
    pub aac_max_bitrate_bps: u32,
    pub opus_max_bitrate_bps: u32,
    pub aac_max_sample_rate: u32,
    pub opus_max_sample_rate: u32,
}

#[derive(Clone, Debug)]
pub struct ProjectTimelineClipView {
    pub clip_id: String,
    /// The group this clip moves with, or `None` when it moves alone.
    ///
    /// The id is carried so the timeline can draw the joins between a picture
    /// and its sound, and so an inspector can say what a drag will take with it.
    /// It is not drawn: a group id is an internal identifier.
    pub link: Option<String>,
    pub content_kind: TimelineClipContentKindView,
    /// The media file's own name, e.g. `mo1.wav`, for a media clip.
    ///
    /// The timeline draws its clip titles from this rather than looking the
    /// media up in the library: the library arrives one page at a time, so a
    /// clip whose media sat on an unloaded page fell back to `Media <id>`, and
    /// a media id is an internal identifier a person must never be shown.
    pub media_name: Option<String>,
    pub playback_rate: RationalRateView,
    /// True when the clip walks its source backwards.
    ///
    /// A reversed clip plays silent: the mixer walks a decoded window forward, so
    /// a soundtrack under a backwards picture would contradict the timeline. The
    /// UI reads this to say so before the toggle is applied, and reads
    /// [`Self::has_audio`] to know whether there is anything to disclose.
    pub reversed: bool,
    /// True when the clip's media carries an audio stream.
    ///
    /// A reversed clip with sound loses that sound, so the reverse control names
    /// the consequence and confirms it first. A clip whose media has no audio has
    /// nothing to disclose and applies straight away.
    pub has_audio: bool,
    pub frozen: bool,
    pub media_id: Option<String>,
    pub text: Option<String>,
    pub formatting: Option<ProjectTextFormattingView>,
    pub timeline_start: RationalTimeView,
    pub timeline_duration: RationalTimeView,
    pub source_start: Option<RationalTimeView>,
    /// True when the clip carries keyframes on any transform or opacity channel.
    pub animated: bool,
    /// The sequence a compound clip draws, as an opaque id string.
    ///
    /// `None` for every other kind. It is carried so the timeline can say what
    /// the clip is made of without a second query, and so a surface that cannot
    /// yet open a sequence can still NAME it rather than showing a blank clip.
    pub sequence_id: Option<String>,
    /// The sequence's own name, e.g. `Shot A`, for a compound clip.
    ///
    /// Filled for the same reason `media_name` is: `sequence_id` is an internal identifier,
    /// and the contents panel labelled a compound clip `Sequence 02426a3e-bc39-…` — a UUID
    /// shown to a person in the one place that exists to tell them what a clip contains. A
    /// name the project no longer holds answers `None`, so a dangling reference reads as
    /// "Sequence" rather than as an identifier.
    pub sequence_name: Option<String>,
}

/// One sequence the project holds, as the picker needs it.
///
/// A summary, not the sequence: a list carrying every inner timeline would make
/// opening the picker cost as much as opening every sequence in the project.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectSequenceView {
    pub id: String,
    pub name: String,
    pub tracks: u64,
    pub clips: u64,
    pub sequence_frame_rate: Option<RationalRateView>,
    pub sequence_canvas: Option<SequenceCanvasView>,
}

/// One shader a project holds, as a picker needs it: an id, a name and the source.
///
/// The SOURCE travels because the editor is where a person reads and edits it, and a
/// second round trip per shader would be a query for a document bounded at
/// `MAX_HELD_SHADERS` entries.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectShaderView {
    pub id: String,
    pub name: String,
    pub source: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectShaderListView {
    pub project_id: String,
    pub project_instance_id: String,
    pub project_revision: u64,
    pub items: Vec<ProjectShaderView>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectSequenceListView {
    pub project_id: String,
    pub project_instance_id: String,
    pub project_revision: u64,
    pub items: Vec<ProjectSequenceView>,
}

/// One held sequence's timeline, as a drill-in editor draws it.
///
/// The tracks arrive WHOLE, clips included, unlike the root timeline's paged reads: a
/// sequence is bounded by what fits in one document, and a drill-in that paged its
/// clips would need its own paging UI for a timeline a person can see at once.
#[derive(Clone, Debug)]
pub struct ProjectSequenceTimelineView {
    pub project_id: String,
    pub project_instance_id: String,
    pub project_revision: u64,
    pub sequence_id: String,
    pub name: String,
    pub sequence_frame_rate: Option<RationalRateView>,
    pub sequence_canvas: Option<SequenceCanvasView>,
    pub tracks: Vec<ProjectSequenceTrackView>,
    /// The markers the sequence carries.
    ///
    /// The window hid its marker control inside a drill-in because this view could not answer
    /// the question, and the comment excusing it named a type that does not exist in this tree.
    /// A sequence MAY be marked; the answer travels with the rest of it.
    pub markers: Vec<ProjectTimelineMarkerView>,
    /// How long the sequence's own shutter stays open, in ten-thousandths of a frame.
    ///
    /// The renderer integrates this window when it draws a compound clip, so a shot authored
    /// at 180 degrees really is motion-blurred. The window could not see or set it: the view
    /// carried the rate and the canvas and not the third value the same nested programme
    /// reads, so "a value a sequence holds MUST be a value the renderer applies" (R16a1) was
    /// true of the engine and unstateable in the app.
    pub shutter_basis_points: u16,
}

/// One track inside a held sequence.
#[derive(Clone, Debug)]
pub struct ProjectSequenceTrackView {
    pub track_id: String,
    pub kind: TimelineTrackKindView,
    pub state: ProjectTimelineTrackStateView,
    pub clips: Vec<ProjectTimelineClipView>,
}

pub struct ProjectTimelineClipPageView {
    pub project_id: String,
    pub project_instance_id: String,
    pub project_revision: u64,
    pub track_id: String,
    pub items: Vec<ProjectTimelineClipView>,
    pub total_count: u64,
    pub offset: u64,
    pub limit: u64,
    pub next_offset: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectTimelineVisualSettingsView {
    pub x_milli_canvas: i32,
    pub y_milli_canvas: i32,
    pub scale_x_milli: u32,
    pub scale_y_milli: u32,
    pub rotation_milli_degrees: i32,
    pub anchor_x_basis_points: u16,
    pub anchor_y_basis_points: u16,
    pub crop_left_basis_points: u16,
    pub crop_top_basis_points: u16,
    pub crop_right_basis_points: u16,
    pub crop_bottom_basis_points: u16,
    pub opacity_basis_points: u16,
    /// How the layer composites over the picture already in the frame, as the
    /// compositor's own code (0 normal … 9 soft light). `update_blend` decides
    /// whether an update writes it, so a caller that only moves the picture
    /// never resets a mode the user picked.
    pub blend_kind: u8,
    pub update_blend: bool,
    /// Whether the clip grades the picture beneath it instead of drawing one.
    /// `update_adjustment` decides whether an update writes it, so a caller that
    /// only moves the picture never switches the layer's kind.
    pub adjustment: bool,
    pub update_adjustment: bool,
    /// `0` no mask, `1` rectangle, `2` ellipse. `update_mask_shape` decides
    /// whether an update writes the whole mask, so a caller that only moves the
    /// picture never resets it.
    pub mask_shape_kind: u8,
    pub mask_centre_x_basis_points: u16,
    pub mask_centre_y_basis_points: u16,
    pub mask_width_basis_points: u16,
    pub mask_height_basis_points: u16,
    pub mask_rotation_milli_degrees: i32,
    pub mask_feather_basis_points: u16,
    pub mask_inverted: bool,
    pub update_mask: bool,
    /// A colour that becomes transparent in this layer. `key_red`/`green`/`blue`
    /// are the key colour; `update_chroma_key` decides whether an update writes
    /// it, and `key_removed` asks for it to be cleared.
    /// Whether the clip currently carries a chroma key. The colour fields below
    /// carry defaults, so reading them without this flag cannot tell "no key"
    /// from "a green key".
    pub chroma_key_present: bool,
    pub key_red: u8,
    pub key_green: u8,
    pub key_blue: u8,
    pub key_similarity_basis_points: u16,
    pub key_smoothness_basis_points: u16,
    pub key_spill_basis_points: u16,
    pub update_chroma_key: bool,
    /// Model-assisted alpha matting for this layer. `background_removal_model`
    /// is empty when absent; `update_background_removal` decides whether an
    /// update writes it, so a caller that only moves the picture cannot erase it.
    pub background_removal_present: bool,
    pub background_removal_model: String,
    pub background_removal_edge_shift_basis_points: i16,
    pub background_removal_feather_basis_points: u16,
    pub update_background_removal: bool,
    /// Whether the clip's corners are pinned. The eight numbers below carry the
    /// identity when there is no pin, so a reader that skipped this flag could
    /// not tell "no pin" from "a pin exactly on the frame".
    pub corner_pin_present: bool,
    /// Where each corner goes, in basis points of the layer's own width and
    /// height. The order is clockwise from the top left, which is the order the
    /// four handles are drawn in.
    pub corner_pin_top_left_x_basis_points: i32,
    pub corner_pin_top_left_y_basis_points: i32,
    pub corner_pin_top_right_x_basis_points: i32,
    pub corner_pin_top_right_y_basis_points: i32,
    pub corner_pin_bottom_right_x_basis_points: i32,
    pub corner_pin_bottom_right_y_basis_points: i32,
    pub corner_pin_bottom_left_x_basis_points: i32,
    pub corner_pin_bottom_left_y_basis_points: i32,
    pub update_corner_pin: bool,
    /// Tone curves as `input:output` pairs per curve. A string rather than a
    /// list of structs because the form a person types and a script emits is the
    /// same form, and the panel shows it back verbatim.
    pub curve_master: String,
    pub curve_red: String,
    pub curve_green: String,
    pub curve_blue: String,
    /// Whether an update writes the curve set at all, so a caller that only
    /// moves a crop does not blank a grade it never meant to touch.
    pub update_curves: bool,
    /// Shadow, midtone and highlight wheels, two axes each plus a brightness
    /// slider. Nine plain numbers rather than a nested type: the caller numbers
    /// its fields the same way, and a nested view would add a layer to the
    /// generated bindings for no reader's benefit.
    pub wheel_shadows_blue_amber: i16,
    pub wheel_shadows_green_magenta: i16,
    pub wheel_shadows_luma_codes: i16,
    pub wheel_midtones_blue_amber: i16,
    pub wheel_midtones_green_magenta: i16,
    pub wheel_midtones_luma_codes: i16,
    pub wheel_highlights_blue_amber: i16,
    pub wheel_highlights_green_magenta: i16,
    pub wheel_highlights_luma_codes: i16,
    /// Whether an update writes the wheels at all, so a caller that only moves a
    /// crop does not blank a grade it never meant to touch.
    pub update_wheels: bool,
    /// The lookup table this clip names, empty for none, and how much of it.
    pub lut_name: String,
    pub lut_amount_basis_points: u16,
    /// Whether an update writes the table reference at all. A name the project's
    /// folder does not hold is refused rather than stored, so a reference is
    /// never a grade that silently renders ungraded.
    pub update_lut: bool,
    /// The shader this clip names, empty for none, how much of it to mix in, and the
    /// values it reads in thousandths.
    pub shader_name: String,
    pub shader_amount_basis_points: u16,
    pub shader_parameters_milli: Vec<i32>,
    /// Whether an update writes the shader reference at all. A name the project does
    /// not hold is refused rather than stored, so the panel can never show a shader
    /// that silently draws nothing.
    pub update_shader: bool,
    pub brightness_amount_milli: i16,
    pub contrast_amount_milli: u16,
    pub saturation_amount_milli: u16,
    pub gaussian_blur_radius_milli: u32,
    /// Photographic exposure in milli-stops, a multiplier of 2^stops.
    pub exposure_stops_milli: i16,
    /// White balance along blue-to-amber and green-to-magenta.
    pub temperature_amount_milli: i16,
    pub tint_amount_milli: i16,
    /// Saturation weighted by how saturated a pixel already is.
    pub vibrance_amount_milli: i16,
    pub vignette_amount_milli: u16,
    /// Unsharp mask: the amount and the radius of the blur it subtracts.
    pub sharpen_amount_milli: u16,
    pub sharpen_radius_milli: u32,
    pub posterize_levels: u8,
    pub hue_rotate_degrees_milli: i32,
    /// How far a motion-blur streak reaches, in milli-pixels of the composition.
    pub motion_blur_distance_milli: u32,
    /// Whether the picture is smeared along an arc, and how far, in milli-degrees.
    pub spin_blur_sweep_milli_degrees: i32,
    pub update_spin_blur: bool,
    /// Whether the picture is smeared along its radii, and how far, in basis points.
    pub zoom_blur_amount_basis_points: u16,
    pub update_zoom_blur: bool,
    /// Whether bright areas are lifted into a glow, and how far and how much.
    pub glow_radius_milli: u32,
    pub glow_amount_basis_points: u16,
    pub update_glow: bool,
    /// Whether the frame carries film grain, and how strong and how coarse.
    pub grain_amount_basis_points: u16,
    pub grain_size_hundredths: u8,
    pub update_grain: bool,
    /// Whether the shadows are lifted and the highlights rolled, and how far each.
    pub shadow_lift_basis_points: u16,
    pub highlight_recover_basis_points: u16,
    pub update_shadow_highlight: bool,
    /// Local contrast: how much of each pixel's difference from its wide
    /// neighbourhood to add back, in basis points of 1.0.
    pub clarity_amount_basis_points: u16,
    /// Radius of that neighbourhood, in milli-pixels of the composition.
    pub clarity_radius_milli: u32,
    pub update_clarity: bool,
    /// Block edge for the pixelate look, in milli-pixels of the composition.
    pub pixelate_size_milli: u32,
    pub update_pixelate: bool,
    /// How far a displaced band of the glitch look may travel, in milli-pixels of
    /// the composition, and how tall the bands are, in thousandths of the picture
    /// height.
    pub glitch_distance_milli: u32,
    pub glitch_band_milli: u32,
    pub update_glitch: bool,
    /// How much of the sobel gradient the edge detector keeps, in basis points.
    pub edge_detect_amount_basis_points: u16,
    pub update_edge_detect: bool,
    /// How dark the pencil lines of the sketch go, in basis points.
    pub sketch_amount_basis_points: u16,
    pub update_sketch: bool,
    /// How far the tape look separates chroma from luma, in milli-pixels, and how
    /// strongly its scanlines darken alternate rows, in basis points.
    pub vhs_chroma_shift_milli: u32,
    pub vhs_scanline_basis_points: u16,
    pub update_vhs: bool,
    /// Which way the streak runs, in milli-degrees clockwise from the right.
    pub motion_blur_angle_milli_degrees: i32,
    /// The clip's effect stack in evaluation order, as `effect_kind_code` values.
    ///
    /// A bypass mask is meaningless without the order it indexes, so the stack
    /// travels with the mask. Without this the UI could only guess which bit is
    /// which effect, and a wrong guess switches off a grade nobody asked about.
    pub effect_stack: Vec<u8>,
    /// Whether an update writes `effect_stack` as the clip's whole stack.
    ///
    /// Writing it whole is the only way to say "in this order" or "without that
    /// one": the per-kind flags can change values and add, never reorder or
    /// remove.
    pub update_effect_stack: bool,
    /// One bit per entry of `effect_stack`, set when that entry is switched off.
    pub effect_bypassed_mask: u32,
    pub update_effect_bypass: bool,
    pub update_brightness: bool,
    pub update_contrast: bool,
    pub update_saturation: bool,
    pub update_gaussian_blur: bool,
    pub update_exposure: bool,
    pub update_temperature: bool,
    pub update_tint: bool,
    pub update_vibrance: bool,
    pub update_vignette: bool,
    pub update_sharpen: bool,
    pub update_posterize: bool,
    pub update_hue_rotate: bool,
    pub update_motion_blur: bool,
    pub transition_in_kind: u8,
    pub transition_in_duration: RationalTimeView,
    /// How the incoming join spends its time: `0` steady, `1` accelerating,
    /// `2` settling, `3` deliberate. A number rather than a string because the
    /// panel selects it from a fixed list, and a code cannot be misspelled.
    pub transition_in_easing: u8,
    pub transition_out_kind: u8,
    pub transition_out_duration: RationalTimeView,
    pub transition_out_easing: u8,
    pub update_transition_in: bool,
    pub update_transition_out: bool,
    /// Audio settings of the clip's own media. `None` on an update means "leave
    /// them as they are", so a caller that only moves picture does not rewrite
    /// sound.
    pub audio: Option<ProjectTimelineAudioSettingsView>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectTimelineAudioSettingsView {
    pub gain_millidecibels: i32,
    pub pan_basis_points: i16,
    pub fade_in: RationalTimeView,
    pub fade_out: RationalTimeView,
    pub noise_reduction_decibels: u32,
    /// Whether the clip carries an EQ. The seven band fields carry defaults, so
    /// reading them without this flag cannot tell "no EQ" from "a flat one".
    pub eq_present: bool,
    pub eq_low_frequency_hz: u16,
    pub eq_low_gain_millidecibels: i16,
    pub eq_mid_frequency_hz: u16,
    pub eq_mid_gain_millidecibels: i16,
    pub eq_mid_q_hundredths: u16,
    pub eq_high_frequency_hz: u16,
    pub eq_high_gain_millidecibels: i16,
    pub update_eq: bool,
    /// Whether the clip carries a compressor.
    pub compressor_present: bool,
    pub compressor_threshold_millidecibels: i32,
    pub compressor_ratio_hundredths: u16,
    pub compressor_attack_milliseconds: u16,
    pub compressor_release_milliseconds: u16,
    pub compressor_makeup_millidecibels: i16,
    pub update_compressor: bool,
    /// Whether the clip carries an echo.
    pub echo_present: bool,
    pub echo_delay_milliseconds: u16,
    pub echo_feedback_hundredths: u16,
    pub echo_mix_hundredths: u16,
    pub echo_damping_hz: u16,
    pub update_echo: bool,
    /// Whether the clip's gain follows a curve. The pairs below carry defaults,
    /// so reading them without this flag cannot tell "no curve" from one point.
    pub gain_curve_present: bool,
    /// `seconds:millidecibels` pairs, the same text the CLI takes. Text rather
    /// than a list of structs because it is what a person types, edits and reads
    /// back, and a malformed curve must be refused with the position it broke at
    /// rather than silently rounded into a valid one.
    pub gain_curve: String,
    pub update_gain_curve: bool,
    pub pan_curve_present: bool,
    /// `seconds:basis_points` pairs.
    pub pan_curve: String,
    pub update_pan_curve: bool,
    /// Whether the clip carries voice enhancement. The three fields below carry
    /// defaults, so reading them without this flag cannot tell "no enhancement"
    /// from "hum removal engaged at 0 Hz".
    pub voice_enhance_present: bool,
    /// The mains frequency the recording picked up: 0, 50 or 60.
    pub hum_hz: u16,
    pub de_ess_hundredths: u8,
    pub de_reverb_hundredths: u8,
    pub update_voice_enhance: bool,
    /// Whether the clip carries a room. Like `voice_enhance_present`, this flag
    /// distinguishes "dry" from "reverb engaged at 0 % mix", which the four fields
    /// below cannot do on their own because they all have defaults.
    pub reverb_present: bool,
    /// The tail's decay time in milliseconds.
    pub reverb_decay_milliseconds: u16,
    pub reverb_mix_hundredths: u16,
    pub reverb_size_hundredths: u16,
    pub reverb_damping_hundredths: u16,
    pub update_reverb: bool,
    /// Whether the clip carries doubled voices.
    pub chorus_present: bool,
    /// How fast the sweep runs, in millihertz.
    pub chorus_rate_millihertz: u16,
    pub chorus_depth_hundredths_ms: u16,
    pub chorus_mix_hundredths: u16,
    pub chorus_voices: u8,
    pub update_chorus: bool,
    /// Whether the clip carries a pitch shift.
    pub pitch_present: bool,
    /// How far the pitch sits from the recorded one, in hundredths of a semitone.
    pub pitch_semitones_hundredths: i16,
    pub pitch_mix_hundredths: u16,
    /// Whether the shift keeps the recording's spectral envelope where it was.
    ///
    /// Read only when `update_pitch` is set, like every other value in this stage:
    /// the caller that names the shift states the whole of it. A `false` here is a
    /// real answer — "let the character move with the pitch" — not "unset", which
    /// is why it is not an `Option`.
    pub pitch_preserve_formants: bool,
    pub update_pitch: bool,
}

#[derive(Clone, Debug)]
pub struct ProjectTimelineMarkerView {
    pub marker_id: String,
    pub timeline_time: RationalTimeView,
    pub label: String,
}

#[derive(Clone, Debug)]
pub struct ProjectTimelineMarkerPageView {
    pub project_id: String,
    pub project_instance_id: String,
    pub project_revision: u64,
    pub items: Vec<ProjectTimelineMarkerView>,
    pub total_count: u64,
    pub offset: u64,
    pub limit: u64,
    pub next_offset: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct ProjectTimelineSnapView {
    pub project_id: String,
    pub project_instance_id: String,
    pub project_revision: u64,
    pub raw_target_time: RationalTimeView,
    pub resolved_target_time: RationalTimeView,
    pub snapped: bool,
    pub moving_anchor: TimelineSnapMovingAnchorView,
    pub target_kind: TimelineSnapTargetKindView,
    pub target_time: RationalTimeView,
    pub target_track_id: Option<String>,
    pub target_clip_id: Option<String>,
    pub target_marker_id: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ProjectMediaPageView {
    pub project_id: String,
    pub project_instance_id: String,
    pub project_revision: u64,
    pub items: Vec<ProjectMediaItemView>,
    pub total_count: u64,
    pub offset: u64,
    pub limit: u64,
    pub next_offset: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct ProjectHostEventView {
    pub sequence: u64,
    pub kind: String,
    pub project_id: String,
    pub project_instance_id: String,
    pub revision: u64,
    pub dirty: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MediaArtifactKindView {
    Thumbnail,
    Waveform,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MediaArtifactRequestStateView {
    Ready,
    Queued,
    Running,
    NotApplicable,
    Failed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MediaArtifactEventStateView {
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug)]
pub struct MediaArtifactRequestView {
    pub media_id: String,
    pub kind: MediaArtifactKindView,
    pub cache_key: Option<String>,
    pub job_id: Option<String>,
    pub state: MediaArtifactRequestStateView,
    pub error_code: Option<String>,
    pub message: Option<String>,
}

#[derive(Clone, Debug)]
pub struct MediaArtifactBytesView {
    pub bytes: Vec<u8>,
    pub mime_type: String,
}

#[derive(Clone, Debug)]
pub struct MediaArtifactEventView {
    pub sequence: u64,
    pub media_id: String,
    pub kind: MediaArtifactKindView,
    pub cache_key: String,
    pub job_id: String,
    pub state: MediaArtifactEventStateView,
    pub error_code: Option<String>,
}

#[derive(Clone, Debug)]
pub struct RecoveryInspectionView {
    pub status: String,
    pub project_id: String,
    pub base_revision: u64,
    pub recovery_revision: u64,
    pub recovery_name: String,
    pub conflict_reason: String,
    pub message: String,
}

#[derive(Clone, Debug)]
pub struct RecoveryActionResult {
    pub succeeded: bool,
    pub changed: bool,
    pub message: String,
}

/// The outcome of reducing noise in a media file.
///
/// A failure carries the caller-facing code and message; a success carries what was
/// written and the floor the filter was given, so a client can show both and a test
/// can assert the derivation.
#[derive(Clone, Debug)]
/// One clip that renders differently between a delivery and the project now.
///
/// A clip id and a kind, not a boolean: "the output looks different" is what a person
/// already suspects, and what they cannot work out on their own is WHICH clip moved.
pub struct DeliveryDifferenceView {
    pub clip_id: String,
    /// `settings`, `added` or `removed` — the words the receipt itself uses.
    pub kind: String,
    pub track: u32,
    pub clip: u32,
}

/// What a delivered file was rendered with, and whether this project still agrees.
///
/// A receipt for another project is carried as an explicit
/// `belongs_to_this_project: false` with no differences, because an empty difference
/// list otherwise reads as agreement between two unrelated files.
pub struct DeliveryReceiptView {
    /// The delivered file or sequence folder the receipt sits beside.
    pub path: String,
    /// The sidecar that was read, so a person can open it themselves.
    pub sidecar: String,
    pub readable: bool,
    pub clips: usize,
    /// The digest the delivered file recorded.
    pub digest: String,
    /// The digest this project resolves to now.
    pub current_digest: String,
    pub belongs_to_this_project: bool,
    pub differences: Vec<DeliveryDifferenceView>,
    /// Which EXPOSURE settings moved, as names (`"shutter"`, `"canvas"`).
    ///
    /// Separate from `differences` because it answers a separate question: a
    /// delivery can have every clip unchanged and still not look the same, because
    /// the shutter that gathered light for each frame or the canvas every clip was
    /// scaled into changed — and neither belongs to a clip.
    pub sequence_differences: Vec<String>,
    /// Whether the delivered settings could be compared at all.
    ///
    /// False when the host had gone by the time the receipt was opened: the file's own
    /// facts still answer, and "no differences" would otherwise claim an agreement
    /// nobody checked.
    pub compared: bool,
    /// Full delivery facts from the `.delivery.json` sidecar (empty/zero when an old
    /// delivery never recorded them).
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub frame_rate_numerator: u32,
    pub frame_rate_denominator: u32,
    pub encoder: String,
    pub video_quality: String,
    pub bit_depth: u32,
    pub audio_codec: String,
    pub audio_bitrate_bps: u32,
    pub audio_sample_rate: u32,
    pub audio_bit_depth: String,
    pub audio_channels: u32,
    pub prores_profile: String,
    pub video_bitrate_bps: u64,
    pub video_crf: Option<u32>,
    pub encode_preset: Option<String>,
}

pub struct MediaCleanupResultView {
    pub succeeded: bool,
    pub error_code: String,
    pub message: String,
    pub destination: String,
    pub noise_floor_db: i32,
    pub reduction_db: u32,
    pub bytes_written: u64,
}

impl MediaCleanupResultView {
    pub(crate) fn failure(code: &str, message: impl Into<String>) -> Self {
        Self {
            succeeded: false,
            error_code: code.to_owned(),
            message: message.into(),
            destination: String::new(),
            noise_floor_db: 0,
            reduction_db: 0,
            bytes_written: 0,
        }
    }
}

#[derive(Debug)]
pub struct ProjectBridgeError {
    pub code: String,
    pub message: String,
}

impl std::fmt::Display for ProjectBridgeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for ProjectBridgeError {}

/// The delivery level a loudness correction aims at, as a wire value.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum LoudnessTargetView {
    /// EBU R128 / ATSC A/85.
    #[default]
    Broadcast,
    /// What a platform normalises to.
    Streaming,
}

/// The domain target a view names.
///
/// A FREE function rather than a method: the generator exposes inherent methods
/// on a bridged enum as async Dart extensions, so `target.core()` would reach the
/// app as a remote call that maps one enum to another — a round trip across the
/// bridge to answer a question nobody outside Rust asked.
pub(crate) const fn target_core(target: LoudnessTargetView) -> or_core::LoudnessTarget {
    match target {
        LoudnessTargetView::Broadcast => or_core::LoudnessTarget::Broadcast,
        LoudnessTargetView::Streaming => or_core::LoudnessTarget::Streaming,
    }
}

/// What the master would have to do to land on a delivery target.
///
/// The SENTENCE travels with the numbers rather than being built in a widget, so
/// the panel, a CLI verb and an agent's report cannot describe the same
/// arithmetic three ways.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectLoudnessCorrectionView {
    pub target: LoudnessTargetView,
    /// What the meter measured, in LUFS.
    pub measured_lufs: f32,
    /// How far the mix has to move. Positive means it is too quiet.
    pub distance_lu: f32,
    /// The ABSOLUTE master gain that would land on target, in millidecibels.
    pub gain_millidecibels: i32,
    /// Whether the master's own range stopped the answer short.
    pub clamped: bool,
    /// Whether a limiter ceiling means the next measurement is the truth.
    pub limiter_engaged: bool,
    /// Whether pressing the control would change anything.
    pub actionable: bool,
    /// The one sentence a surface shows before a person presses it.
    pub summary: String,
}

/// Metadata shown before a GIF is converted to an ordinary video.
#[derive(Clone, Debug)]
pub struct GifInfoView {
    pub succeeded: bool,
    pub error_code: String,
    pub message: String,
    pub width: u32,
    pub height: u32,
    pub frames: u32,
    pub duration_ms: u64,
    pub loop_count: u32,
    pub loop_infinite: bool,
    pub has_transparency: bool,
    pub webm_alpha_supported: bool,
    pub matroska_alpha_supported: bool,
}

/// The ordinary video produced from a GIF.
#[derive(Clone, Debug)]
pub struct GifConversionView {
    pub succeeded: bool,
    pub error_code: String,
    pub message: String,
    pub source: String,
    pub destination: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub frames: u64,
    pub duration_ms: u64,
    pub plays: u32,
    pub has_transparency: bool,
    pub transparency_preserved: bool,
    pub transparent_background: bool,
    pub format: String,
}
