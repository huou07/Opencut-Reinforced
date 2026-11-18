use serde::Serialize;

mod application;
mod asset_catalog;
mod audio_cleanup;
mod cache;
mod colour_wheels;
mod effect_catalog;
mod effect_preset;
mod effect_usage;
mod external_tools;
mod hardware;
mod jobs;
mod lut;
mod lut_library;
mod media;
mod media_artifacts;
mod media_helpers;
mod media_import;
mod media_probe;
mod project;
mod project_document;
mod project_file_session;
mod project_recovery;
mod project_storage;
mod render_snapshot;
mod subtitle_io;
mod time;
mod timeline;
mod tone_curve;
mod tool_provenance;
mod workspace;
mod workspace_session;

pub use application::{
    ApplicationRequest, ApplicationResponse, CURRENT_TRANSACTION_SCHEMA_VERSION, ChangeSet,
    CommandCall, CommandDescriptor, CommandEnvelope, CommandResult, ExportPerformance,
    ExportProfile, ExportQuality, ExportRequest, ExportResponse, LegacyTimelineClipState,
    MAX_MEDIA_PAGE_SIZE, MAX_TIMELINE_CLIP_PAGE_SIZE, MAX_TIMELINE_MARKER_PAGE_SIZE, MediaListPage,
    MotionMaterializeRequest, MotionMaterializeResponse, OperationError, OperationErrorCode,
    ProjectChange, ProjectSession, ProjectSummary, QueryDescriptor, QueryEnvelope, QueryResult,
    TimelineClipPage, TimelineClipPageV2, TimelineClipState, TimelineEditMode, TimelineMarkerPage,
    TimelineMarkerState, TimelineSequenceSettings, TimelineSnapMovingAnchor, TimelineSnapOperation,
    TimelineSnapResult, TimelineSnapTargetKind, TimelineTrackSummary, TimelineTrackSummaryV2,
    TimelineTrimEdge, TransactionEnvelope, TransactionResult, TranscriptionFailure,
    TranscriptionJobView, TranscriptionProposalView, TranscriptionRequest, TranscriptionResponse,
    TranscriptionSegmentView, command_catalog, query_catalog,
};
pub use asset_catalog::{
    ASSETS, AssetEntry, AssetKind, AssetLicence, AssetSearch, AssetSource, AssetView,
    MAX_ASSET_ENTRIES, asset_entry, attribution_for, licences, search_assets,
};
pub use audio_cleanup::{
    AudioCleanupError, AudioCleanupErrorCode, AudioCleanupRequest, AudioCleanupResult,
    FfmpegBuildCapabilities, audio_cleanup_arguments, clean_audio, clean_audio_file,
    describe_ffmpeg_build, measure_noise_floor, measure_noise_floor_db, percentile,
    window_rms_dbfs,
};
pub use cache::{
    CACHE_INDEX_SCHEMA_VERSION, CACHE_SCHEMA_VERSION, CacheArtifactKind, CacheError, CacheKey,
    CacheKeyParseError, CacheStore, CacheStoreConfig, CacheStoreConfigError, ParametersFingerprint,
    SourceFingerprint,
};
pub use colour_wheels::{
    ColourWheel, ColourWheelError, ColourWheels, MAX_AXIS_BASIS_POINTS, MAX_LUMA_CODES_PER_WHEEL,
};
pub use effect_catalog::{
    EffectCatalogEntry, EffectCategory, EffectTarget, catalog, catalog_in, entry as catalog_entry,
    search as search_effects,
};
pub use effect_preset::{
    EffectPreset, MAX_PRESET_NAME_CHARS, MAX_PRESETS, PRESET_ROOT_ENV, PRESET_SCHEMA,
    PRESET_VERSION, PresetError, PresetStore, preset_root, slugify,
};
pub use effect_usage::{
    EffectUsage, MAX_FAVOURITES, MAX_RECENTS, USAGE_ROOT_ENV, USAGE_SCHEMA, UsageError, UsageStore,
    usage_root,
};
pub use external_tools::{
    CommandOutput, CommandRunner, CommandSpec, GLTF_RENDER_SCRIPT, InstallCommand, JobInput,
    JobOutput, LOTTIE_RENDER_SCRIPT, OutputKind, Platform, TOOLS, ToolCategory, ToolDescriptor,
    ToolJob, ToolScript, ToolState, ToolStatus, parse_version, probe_all, probe_tool,
    probe_tool_in, tool, tools_for,
};
pub use hardware::{
    DecoderCandidate, EncoderCandidate, ExportEncodingPlan, PerformanceProfile, apply_canvas_floor,
    plan_h264_encoding,
};
pub use jobs::{
    JobCancelError, JobCancelOutcome, JobContext, JobFailure, JobId, JobKind, JobManager,
    JobManagerConfig, JobManagerConfigError, JobOwnerId, JobPriority, JobProgress, JobSnapshot,
    JobState, JobSubmitError, artifact_worker_count, artifact_worker_count_for,
};
pub use lut::{Lut, LutError, MAX_LUT_RAMP, MAX_LUT_SIZE, MIN_LUT_SIZE};
pub use lut_library::{
    LUT_LIBRARY_SUFFIX, LutLibrary, LutLibraryError, MAX_LUT_FILE_BYTES, StoredLut,
    library_root as lut_library_root,
};
pub use media::{
    AndroidSafDocumentUri, AudioStreamMetadata, MAX_MEDIA_CHANNEL_LAYOUT_BYTES,
    MAX_MEDIA_CODEC_NAME_BYTES, MAX_MEDIA_CODEC_TYPE_BYTES, MAX_MEDIA_FORMAT_NAME_BYTES,
    MAX_MEDIA_FORMAT_NAMES, MAX_MEDIA_PIXEL_FORMAT_BYTES, MAX_MEDIA_SOURCE_URI_BYTES,
    MAX_MEDIA_STREAMS, MediaId, MediaItem, MediaMetadata, MediaMetadataValidationError,
    MediaSourceRef, MediaSourceUri, MediaSourceUriError, MediaStreamMetadata, OtherStreamMetadata,
    VideoStreamMetadata,
};
pub use media_artifacts::{
    MediaArtifactErrorCode, MediaArtifactEvent, MediaArtifactEventState,
    MediaArtifactNotApplicableReason, MediaArtifactRequest, MediaArtifactRequestError,
    MediaArtifactRequestState, MediaArtifactService, MediaArtifactServiceConfig,
    MediaArtifactServiceInitError, SOURCE_FINGERPRINT_MAX_TOTAL_SAMPLE_BYTES,
    SOURCE_FINGERPRINT_SAMPLE_WINDOW_BYTES, SourceFingerprintError,
    ffmpeg_executable_from_environment, fingerprint_media_source,
};
pub use media_helpers::{
    FFMPEG_PATH_ENVIRONMENT_VARIABLE, FFPROBE_PATH_ENVIRONMENT_VARIABLE, ffmpeg_executable,
    ffprobe_executable, packaged_helper_directory, resolve_helper_executable,
};
pub use media_import::{
    MediaImportError, prepare_media_import, prepare_media_import_from_probe,
    prepare_media_import_with_probe,
};
pub use media_probe::{
    MediaProbeError, MediaProbeErrorCode, parse_media_probe_output, probe_media_file,
};
pub use project::{
    ProjectId, ProjectInstanceId, ProjectRevision, ProjectRevisionOverflow, UuidV4ParseError,
};
pub use project_document::{
    CURRENT_PROJECT_SCHEMA_VERSION, ProjectCodecError, ProjectDocument, decode_project,
    encode_project,
};
pub use project_file_session::{
    ProjectFileMediaImportError, ProjectFileMediaRelinkError, ProjectFileSession,
    ProjectFileSessionError, ProjectFileSessionErrorCode,
};
pub use project_recovery::{
    CURRENT_RECOVERY_SCHEMA_VERSION, MAX_RECOVERY_FILE_BYTES, ProjectRecoveryError,
    RecoveryApplyOutcome, RecoveryCandidate, RecoveryConflictReason, RecoveryInspection,
    RecoveryMetadata, apply_project_recovery, discard_project_recovery, inspect_project_recovery,
    write_recovery_checkpoint,
};
pub use project_storage::{
    MAX_PROJECT_FILE_BYTES, ProjectStorageError, TempFileOperation, load_project_file,
    replace_published_file, save_project_file_atomic,
};
pub use render_snapshot::{
    ClipSnapshot, RENDER_SNAPSHOT_SCHEMA_VERSION, RenderSnapshot, SnapshotDifference,
};
pub use subtitle_io::{
    CaptionExportError, CaptionFileFormat, CaptionImportError, CaptionImportPlan, ImportedCaption,
    MAX_CAPTION_EXPORT_BYTES, MAX_CAPTION_FILE_BYTES, MAX_IMPORTED_CAPTIONS, encode_caption_file,
    parse_caption_file,
};
pub use time::{RationalRate, RationalTime, TimeError, TimeRange};
pub use timeline::{
    AudioSettings, BlendMode, ChorusSettings, ChromaKey, ClipAnimation, ClipContent, ClipId,
    ClipSettings, CompressorSettings, Crop, DEFAULT_TEXT_LINE_HEIGHT_PERMILLE, EchoSettings,
    EffectReference, EqSettings, FontIdentity, GLOW_THRESHOLD_BASIS_POINTS, Keyframe,
    KeyframeEasing, KeyframeTrack, LutReference, MAX_AUDIO_GAIN_MILLIDECIBELS, MAX_CLIP_EFFECTS,
    MAX_KEYFRAMES_PER_CHANNEL, MAX_MOTION_BLUR_DISTANCE_MILLI, MAX_NOISE_REDUCTION_DECIBELS,
    MAX_TEXT_LETTER_SPACING_MILLI_POINTS, MAX_TEXT_LINE_HEIGHT_PERMILLE,
    MAX_TEXT_SIZE_MILLI_POINTS, MAX_TIMELINE_CAPTION_BYTES, MAX_TIMELINE_CLIPS,
    MAX_TIMELINE_CLIPS_PER_TRACK, MAX_TIMELINE_MARKER_LABEL_BYTES, MAX_TIMELINE_MARKERS,
    MAX_TIMELINE_TEXT_BYTES, MAX_TIMELINE_TRACKS, MAX_TRANSFORM_POSITION_MILLI_CANVAS,
    MAX_TRANSFORM_SCALE_MILLI, MAX_ZOOM_BLUR_BASIS_POINTS, MIN_AUDIO_GAIN_MILLIDECIBELS,
    MIN_TEXT_LETTER_SPACING_MILLI_POINTS, MIN_TEXT_LINE_HEIGHT_PERMILLE,
    MIN_TEXT_SIZE_MILLI_POINTS, MarkerId, Mask, MaskShape, MasterBus, Opacity, ProjectTimeline,
    ReverbSettings, SequenceCanvas, SequenceTimingError, TextAlignment, TextBackground, TextColor,
    TextFormatting, TextVerticalAnchor, TextWeight, TimelineClip, TimelineIdParseError,
    TimelineMarker, TimelineTrack, TrackId, TrackKind, TrackState, Transform, TransitionArrival,
    TransitionKind, TransitionReference, VisualSettings, VoiceEnhanceSettings,
};
pub use tone_curve::{
    CurvePoint, MAX_CURVE_POINTS, MIN_CURVE_POINTS, ToneCurve, ToneCurveError, ToneCurves,
};
pub use tool_provenance::{PROVENANCE_SCHEMA, ProvenanceError, ToolProvenance};
pub use workspace::{
    CURRENT_WORKSPACE_SCHEMA_VERSION, GroupId, MAX_WORKSPACE_FILE_BYTES, MAX_WORKSPACE_GROUPS,
    MAX_WORKSPACE_NAME_BYTES, MAX_WORKSPACE_PATH_BYTES, MAX_WORKSPACE_PROJECTS,
    ProjectBranchOrigin, WORKSPACE_MANIFEST_FILE_NAME, Workspace, WorkspaceError, WorkspaceFinding,
    WorkspaceGroup, WorkspaceId, WorkspaceProject, load_workspace, save_workspace, scan_workspace,
};
pub use workspace_session::{
    CURRENT_SESSION_SCHEMA_VERSION, MAX_SESSION_FILE_BYTES, MAX_SESSION_TABS, SESSION_FILE_NAME,
    SESSION_FORMAT, SessionError, SessionTab, TabViewState, WorkspaceSession, load_session,
    save_session,
};

const APP_NAME: &str = "Opencut Reinforced";
const CORE_API_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub core_api_version: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HealthStatus {
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Capability {
    pub id: String,
    pub version: u32,
}

pub fn app_info() -> AppInfo {
    AppInfo {
        name: APP_NAME.to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        core_api_version: CORE_API_VERSION,
    }
}

pub fn health() -> HealthStatus {
    HealthStatus {
        status: "ok".to_owned(),
    }
}

pub fn capabilities() -> Vec<Capability> {
    ["core.app_info", "core.health", "core.capabilities"]
        .into_iter()
        .map(|id| Capability {
            id: id.to_owned(),
            version: 1,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{app_info, capabilities, health};
    use std::collections::HashSet;

    #[test]
    fn app_info_has_bootstrap_identity() {
        let info = app_info();

        assert_eq!(info.name, "Opencut Reinforced");
        assert!(!info.version.is_empty());
        assert_eq!(info.core_api_version, 1);
    }

    #[test]
    fn health_is_ok() {
        assert_eq!(health().status, "ok");
    }

    #[test]
    fn capabilities_are_unique_and_limited_to_implemented_core_api() {
        let capabilities = capabilities();
        let ids: Vec<_> = capabilities
            .iter()
            .map(|capability| capability.id.as_str())
            .collect();
        let unique_ids: HashSet<_> = ids.iter().collect();

        assert_eq!(ids, ["core.app_info", "core.health", "core.capabilities"]);
        assert_eq!(unique_ids.len(), capabilities.len());
        assert!(
            capabilities
                .iter()
                .all(|capability| capability.version == 1)
        );
    }
}
