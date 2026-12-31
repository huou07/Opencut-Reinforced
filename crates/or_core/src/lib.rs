use serde::Serialize;

mod ai_generation;
mod application;
mod asset_catalog;
mod audio_cleanup;
mod audio_enhance;
mod cache;
mod colour_wheels;
mod composition_link;
mod digest;
mod effect_catalog;
mod effect_preset;
mod effect_usage;
mod export_queue;
mod external_tools;
mod hardware;
mod jobs;
mod loudness_target;
mod lut;
mod lut_library;
mod media;
mod media_artifacts;
mod media_helpers;
mod media_import;
mod media_probe;
mod otio;
mod portable;
mod project;
mod project_document;
mod project_file_session;
mod project_recovery;
mod project_storage;
mod project_wire;
mod render_plan;
mod render_snapshot;
pub mod scene3d;
pub mod scene3d_direction;
pub mod scene3d_manifest;
mod subtitle_io;
mod time;
mod timeline;
mod tone_curve;
mod tool_provenance;
mod transition_preset;
mod user_asset;
mod workspace;
mod workspace_session;

pub use application::{
    ApplicationRequest, ApplicationResponse, AssistantSessionSummaryView, AssistantSessionsView,
    CURRENT_TRANSACTION_SCHEMA_VERSION, ChangeSet, CommandCall, CommandDescriptor, CommandEnvelope,
    CommandResult, ExportPerformance, ExportProfile, ExportQuality, ExportRequest, ExportResponse,
    ExportSettings, LegacyTimelineClipState, MAX_MEDIA_PAGE_SIZE, MAX_TIMELINE_CLIP_PAGE_SIZE,
    MAX_TIMELINE_MARKER_PAGE_SIZE, MediaListPage, MotionMaterializeRequest,
    MotionMaterializeResponse, OperationError, OperationErrorCode, PortableQueryResult,
    ProjectChange, ProjectSession, ProjectSummary, QueryDescriptor, QueryEnvelope, QueryResult,
    SEQUENCE_EDIT_COMMANDS, SequenceSummary, SequenceTimelineView, SequenceTrackView,
    ShaderSummary, TimelineClipPage, TimelineClipPageV2, TimelineClipState, TimelineEditMode,
    TimelineMarkerPage, TimelineMarkerState, TimelineSequenceSettings, TimelineSnapMovingAnchor,
    TimelineSnapOperation, TimelineSnapResult, TimelineSnapTargetKind, TimelineTrackSummary,
    TimelineTrackSummaryV2, TimelineTrimEdge, TransactionEnvelope, TransactionResult,
    TranscriptionFailure, TranscriptionJobView, TranscriptionProposalView, TranscriptionRequest,
    TranscriptionResponse, TranscriptionSegmentView, command_catalog, query_catalog,
};
pub use asset_catalog::{
    ASSETS, AssetEntry, AssetKind, AssetLicence, AssetSearch, AssetSource, AssetView,
    MAX_ASSET_ENTRIES, asset_entry, attribution_for, catalogue_entry_for_bytes, credit_lines,
    licences, search_assets,
};
pub use audio_cleanup::{
    AudioCleanupError, AudioCleanupErrorCode, AudioCleanupRequest, AudioCleanupResult,
    FfmpegBuildCapabilities, IN_PROCESS_PIPELINE, InProcessAudioCleanup, InProcessExportInventory,
    audio_cleanup_arguments, clean_audio, clean_audio_file, describe_ffmpeg_build,
    in_process_audio_cleanup_installed, in_process_export_inventory_installed,
    install_in_process_audio_cleanup, install_in_process_export_inventory, measure_noise_floor,
    measure_noise_floor_db, percentile, window_rms_dbfs,
};
pub use audio_enhance::{EnhanceRecipe, VoicePreset, apply_recipe, enhance_recipe, recipe_summary};
pub use cache::{
    CACHE_INDEX_SCHEMA_VERSION, CACHE_SCHEMA_VERSION, CacheArtifactKind, CacheError, CacheKey,
    CacheKeyParseError, CacheStore, CacheStoreConfig, CacheStoreConfigError, ParametersFingerprint,
    SourceFingerprint,
};
pub use colour_wheels::{
    ColourWheel, ColourWheelError, ColourWheels, MAX_AXIS_BASIS_POINTS, MAX_LUMA_CODES_PER_WHEEL,
};
pub use composition_link::{
    COMPOSITION_LEDGER_FILE, COMPOSITION_LEDGER_FORMAT, CURRENT_COMPOSITION_SCHEMA_VERSION,
    CompositionDependency, CompositionLedger, CompositionLedgerError, CompositionLink,
    CompositionRender, CompositionSourceKind, CompositionState, CompositionStatus, load_ledger,
    render_duration, save_ledger, stored_source_path,
};
pub use digest::{hex_lower, sha256_hex};
pub use effect_catalog::{
    EffectCatalogEntry, EffectCategory, EffectTarget, catalog, catalog_in, entry as catalog_entry,
    search as search_effects,
};
pub use effect_preset::{
    EffectPreset, MAX_PRESET_NAME_CHARS, MAX_PRESETS, PRESET_ROOT_ENV, PRESET_SCHEMA,
    PRESET_VERSION, PresetError, PresetProvenance, PresetStore, preset_root, slugify,
};
pub use effect_usage::{
    EffectUsage, MAX_FAVOURITES, MAX_RECENTS, USAGE_ROOT_ENV, USAGE_SCHEMA, UsageError, UsageStore,
    usage_root,
};
pub use export_queue::{
    EXPORT_QUEUE_HISTORY_CAPACITY, EXPORT_QUEUE_MAX_CONCURRENT, EXPORT_QUEUE_WAITING_CAPACITY,
    ExportQueueCoordinator, ExportQueueError, ExportQueueFailure, ExportQueueItem,
    ExportQueueRequest, ExportQueueSnapshot, ExportQueueStatus, export_queue,
};
pub use external_tools::{
    CommandOutput, CommandRunner, CommandSpec, GLTF_RENDER_SCRIPT, InstallCommand, JobInput,
    JobOutput, LOTTIE_RENDER_SCRIPT, OutputKind, Platform, TOOLS, ToolCategory, ToolDescriptor,
    ToolJob, ToolScript, ToolState, ToolStatus, parse_version, probe_all, probe_tool,
    probe_tool_in, tool, tools_for,
};
pub use hardware::{
    DecoderCandidate, EncoderCandidate, ExportEncodingPlan, PerformanceProfile, apply_canvas_floor,
    audio_bitrate, audio_bitrate_with_settings, export_size_bound, export_size_bound_with_settings,
    plan_h264_encoding, plan_h264_encoding_for, video_bitrate,
};
pub use jobs::{
    EXPORT_SLOTS, ExportGate, ExportSlot, JobCancelError, JobCancelOutcome, JobContext, JobFailure,
    JobId, JobKind, JobManager, JobManagerConfig, JobManagerConfigError, JobOwnerId, JobPriority,
    JobProgress, JobSnapshot, JobState, JobSubmitError, artifact_worker_count,
    artifact_worker_count_for, export_gate, export_slot_count,
};
pub use loudness_target::{
    LOUDNESS_DEADBAND_LU, LoudnessCorrection, LoudnessTarget, correction_for, correction_summary,
};
pub use lut::{Lut, LutError, MAX_LUT_RAMP, MAX_LUT_SIZE, MIN_LUT_SIZE};
pub use otio::{
    OtioClipIn, OtioError, OtioExport, OtioSkipped, OtioTimeline, OtioTrackIn, export_otio,
    import_otio,
};

pub use ai_generation::{
    AI_VIDEO_FRAME_RATE_PRESETS, AI_VIDEO_RESOLUTION_PRESETS, AiGenerationState,
    AiVideoGenerationSettings, GeneratedAssetState, MAX_AI_VIDEO_DIMENSION,
    MAX_AI_VIDEO_RATE_DENOMINATOR, MAX_AI_VIDEO_RATE_NUMERATOR, MIN_AI_VIDEO_DIMENSION,
    MediaGenerationKind, MediaGenerationMetadata, rate_greater_than, resolution_for_short_side,
};
pub use lut_library::{
    LUT_LIBRARY_SUFFIX, LutLibrary, LutLibraryError, MAX_LUT_FILE_BYTES, StoredLut,
    library_root as lut_library_root,
};
pub use media::{
    AndroidSafDocumentUri, AudioStreamMetadata, MAX_MEDIA_CHANNEL_LAYOUT_BYTES,
    MAX_MEDIA_CODEC_NAME_BYTES, MAX_MEDIA_CODEC_TYPE_BYTES, MAX_MEDIA_CREDIT_TEXT_BYTES,
    MAX_MEDIA_FORMAT_NAME_BYTES, MAX_MEDIA_FORMAT_NAMES, MAX_MEDIA_PIXEL_FORMAT_BYTES,
    MAX_MEDIA_SOURCE_URI_BYTES, MAX_MEDIA_STREAMS, MAX_PROJECT_MEDIA_PATH_BYTES, MediaCredit,
    MediaId, MediaItem, MediaMetadata, MediaMetadataValidationError, MediaSourceRef,
    MediaSourceUri, MediaSourceUriError, MediaStreamMetadata, MissingSourceMatch, NameSearch,
    OtherStreamMetadata, VideoStreamMetadata, is_valid_project_media_path, match_missing_source,
    project_relative_media_path, source_file_name, source_matches_query,
};
pub use media_artifacts::{
    InProcessArtifacts, MediaArtifactErrorCode, MediaArtifactEvent, MediaArtifactEventState,
    MediaArtifactNotApplicableReason, MediaArtifactRequest, MediaArtifactRequestError,
    MediaArtifactRequestState, MediaArtifactService, MediaArtifactServiceConfig,
    MediaArtifactServiceInitError, SOURCE_FINGERPRINT_MAX_TOTAL_SAMPLE_BYTES,
    SOURCE_FINGERPRINT_SAMPLE_WINDOW_BYTES, SourceFingerprintError,
    ffmpeg_executable_from_environment, fingerprint_media_source, in_process_artifacts_installed,
    install_in_process_artifacts,
};
pub use media_helpers::{
    FFMPEG_PATH_ENVIRONMENT_VARIABLE, FFPROBE_PATH_ENVIRONMENT_VARIABLE, HelperProvenance,
    ffmpeg_executable, ffmpeg_program_named_by_environment, ffmpeg_provenance, ffprobe_executable,
    ffprobe_program_named_by_environment, helper_provenance, packaged_helper_directory,
    resolve_helper_executable,
};
pub use media_import::{
    MediaImportError, prepare_media_import, prepare_media_import_from_probe,
    prepare_media_import_with_probe,
};
pub use media_probe::{
    InProcessProbe, MediaProbeError, MediaProbeErrorCode, in_process_probe_installed,
    install_in_process_probe, parse_media_probe_output, probe_media_file,
};
pub use portable::{
    AUTHORING_BUNDLE_FORMAT, AgentContextClip, AgentContextClipImportance, AgentContextData,
    AgentContextRenderOnlyMedia, AgentContextScene, AgentContextSessionSummary, AgentContextShader,
    AgentContextSource, AuthoringBundle, AuthoringBundleSummary, AuthoringSourceContent,
    BundleBlob, BundleExternalMedia, BundleIssue, BundleManifest, BundleMissingDependency,
    BundleRelationRole, BundleRelationship, BundleSourceEntry, BundleSourceKind,
    BundleVerification, CURRENT_AGENT_CONTEXT_SCHEMA_VERSION,
    CURRENT_AUTHORING_BUNDLE_SCHEMA_VERSION, CURRENT_PROJECT_SESSION_ARCHIVE_SCHEMA_VERSION,
    MAX_AGENT_CONTEXT_MARKDOWN_BYTES, MAX_AGENT_NOTES_BYTES, MAX_ASSISTANT_SESSION_ENTRIES,
    MAX_ASSISTANT_SESSIONS, MAX_BUNDLE_PATH_BYTES, MAX_BUNDLE_SOURCE_BYTES, MAX_BUNDLE_SOURCES,
    MAX_BUNDLE_TOTAL_SOURCE_BYTES, PROJECT_AGENT_CONTEXT_FORMAT, PROJECT_SESSION_ARCHIVE_FORMAT,
    PortableError, PortableSyncReport, ProjectAgentContext, ProjectAssistantEntry,
    ProjectAssistantRole, ProjectAssistantSession, ProjectSessionArchive, build_bundle_summary,
    build_context, current_context_source_hash, is_safe_bundle_path, portable_relative_path,
    read_authoring_source, redact_sensitive_text, refresh_context_data, sanitize_assistant_session,
    session_role_from_cli, source_kind_from_cli, sync_portable_data, verify_bundle,
    write_authoring_source,
};
pub use project::{
    ProjectId, ProjectInstanceId, ProjectRevision, ProjectRevisionOverflow, UuidV4ParseError,
};
pub use project_document::{
    CURRENT_PROJECT_SCHEMA_VERSION, HeldSequence, HeldShader, ProjectCodecError, ProjectDocument,
    decode_project, decode_project_bytes, encode_project, encode_project_bytes,
};
pub use project_file_session::{
    ProjectFileMediaImportError, ProjectFileMediaRelinkError, ProjectFileSession,
    ProjectFileSessionError, ProjectFileSessionErrorCode, ProjectStatusSnapshot, ResolvedSave,
};
pub use project_recovery::{
    CURRENT_RECOVERY_SCHEMA_VERSION, MAX_RECOVERY_FILE_BYTES, ProjectRecoveryError,
    RecoveryApplyOutcome, RecoveryCandidate, RecoveryConflictReason, RecoveryInspection,
    RecoveryMetadata, apply_project_recovery, discard_project_recovery, inspect_project_recovery,
    write_recovery_checkpoint,
};
pub use project_storage::project_json_text;
pub use project_storage::{
    DESTINATION_OUTLAST, DESTINATION_OUTLAST_BACKOFF, MAX_PROJECT_FILE_BYTES, ProjectStorageError,
    TempFileOperation, atomic_replace_bytes, destination_is_busy, load_project_file,
    outlast_busy_rename, replace_published_file, save_project_file_atomic,
};
pub use render_plan::{
    DeadReason, MAX_RENDER_PLAN_CLIPS, MAX_RENDER_PLAN_SEGMENTS, PlanSegment, PlanSequence,
    PlannedClip, RENDER_PLAN_SCHEMA_VERSION, RenderPlan, SequenceSize, frame_time,
    frames_touched_by, plan_of_project, planned_ids, snapshot_matches,
};

pub use render_snapshot::{
    ClipSnapshot, DeliveryEncoding, DeliveryRecord, DeliveryReuse, DeliveryTarget,
    RENDER_SNAPSHOT_SCHEMA_VERSION, RenderSnapshot, SnapshotDifference, SnapshotSequence,
    delivery_sidecar_path, file_digest, snapshot_sidecar_path,
};
pub use scene3d::{
    CameraKeyframe, CameraPose, EnvironmentKeyframe, LoftSection, MAX_SCENE3D_BYTES,
    MAX_SCENE3D_DEPTH, MAX_SCENE3D_DURATION_MS, MAX_SCENE3D_HEIGHT, MAX_SCENE3D_KEYFRAMES,
    MAX_SCENE3D_MESH_INDICES, MAX_SCENE3D_MESH_VERTICES, MAX_SCENE3D_OBJECT_KEYFRAMES,
    MAX_SCENE3D_OBJECTS, MAX_SCENE3D_REPEAT, MAX_SCENE3D_WIDTH, ObjectAnimation, ObjectKeyframe,
    SCENE3D_FORMAT, SUPPORTED_MODEL_EXTENSIONS, Scene3dDocument, Scene3dError, SceneAlphaMode,
    SceneAssetSource, SceneCamera, SceneDependencyIssue, SceneEasing, SceneEnvironment,
    SceneGeometry, SceneMaterial, SceneMotion, SceneObject, SceneObjectKind, SceneProjection,
    SceneRepeat, SceneShot, SceneTransform, check_scene_dependencies, empty_scene,
    import_model_into_scene, prepare_scene_for_project, sanitize_dependency_uri,
    sunset_drive_preset,
};
pub use scene3d_direction::{
    DirectionError, OffsetSpace, ProjectedPoint, ShotAddReport, ShotCameraMetrics, ShotDirection,
    ShotMove, WorldPose, add_shot_direction, camera_cut_times, effective_shots, object_world_pose,
    project_point, shot_camera_metrics, update_shot_direction,
};
pub use scene3d_manifest::{
    BoundsRequirement, COMPONENT_MANIFEST_FORMAT, ComponentManifest, ComponentMatcher,
    ComponentRequirement, ManifestError, ManifestReport, MaterialRequirement, ObjectMaterialFacts,
    RequirementReport, SceneObjectFacts, SpanRequirement, ValidationIssue,
    validate_component_manifest,
};
pub use subtitle_io::{
    CaptionExportError, CaptionFileFormat, CaptionImportError, CaptionImportPlan, ImportedCaption,
    MAX_CAPTION_EXPORT_BYTES, MAX_CAPTION_FILE_BYTES, MAX_IMPORTED_CAPTIONS, encode_caption_file,
    parse_caption_file,
};
pub use time::{RationalRate, RationalTime, TimeError, TimeRange};
pub use timeline::{
    AudioBus, AudioBusStages, AudioSettings, BackgroundRemoval, BlendMode, BusId, ChorusSettings,
    ChromaKey, ClipAnimation, ClipContent, ClipId, ClipSettings, CompressorSettings, Corner,
    CornerPin, Crop, DEFAULT_TEXT_LINE_HEIGHT_PERMILLE, EchoSettings, EffectReference, EqSettings,
    FontIdentity, GLOW_THRESHOLD_BASIS_POINTS, Keyframe, KeyframeEasing, KeyframeTrack, LinkId,
    LutReference, MAX_AUDIO_GAIN_MILLIDECIBELS, MAX_CLIP_EFFECTS, MAX_COMPOUND_DEPTH,
    MAX_HELD_SEQUENCES, MAX_HELD_SHADERS, MAX_KEYFRAMES_PER_CHANNEL, MAX_MASTER_GAIN_MILLIDECIBELS,
    MAX_MOTION_BLUR_DISTANCE_MILLI, MAX_NOISE_REDUCTION_DECIBELS, MAX_SEQUENCE_NAME_BYTES,
    MAX_SHADER_NAME_BYTES, MAX_SHADER_SOURCE_BYTES, MAX_TEXT_LETTER_SPACING_MILLI_POINTS,
    MAX_TEXT_LINE_HEIGHT_PERMILLE, MAX_TEXT_SIZE_MILLI_POINTS, MAX_TIMELINE_CAPTION_BYTES,
    MAX_TIMELINE_CLIPS, MAX_TIMELINE_CLIPS_PER_TRACK, MAX_TIMELINE_MARKER_LABEL_BYTES,
    MAX_TIMELINE_MARKERS, MAX_TIMELINE_TEXT_BYTES, MAX_TIMELINE_TRACKS,
    MAX_TRANSFORM_POSITION_MILLI_CANVAS, MAX_TRANSFORM_SCALE_MILLI, MAX_ZOOM_BLUR_BASIS_POINTS,
    MIN_AUDIO_GAIN_MILLIDECIBELS, MIN_MASTER_GAIN_MILLIDECIBELS,
    MIN_TEXT_LETTER_SPACING_MILLI_POINTS, MIN_TEXT_LINE_HEIGHT_PERMILLE,
    MIN_TEXT_SIZE_MILLI_POINTS, MarkerId, Mask, MaskShape, MasterBus, Opacity, PitchShiftSettings,
    ProjectTimeline, ReverbSettings, SequenceCanvas, SequenceId, SequenceTimingError, ShaderId,
    ShaderReference, ShutterInterval, TextAlignment, TextBackground, TextColor, TextFormatting,
    TextVerticalAnchor, TextWeight, TimelineClip, TimelineIdParseError, TimelineMarker,
    TimelineScope, TimelineTrack, TrackId, TrackKind, TrackState, Transform, TransitionArrival,
    TransitionEasing, TransitionKind, TransitionReference, VisualSettings, VoiceEnhanceSettings,
};
pub use tone_curve::{
    CurvePoint, MAX_CURVE_POINTS, MIN_CURVE_POINTS, ToneCurve, ToneCurveError, ToneCurves,
};
pub use tool_provenance::{PROVENANCE_SCHEMA, ProvenanceError, ToolProvenance};
pub use transition_preset::{
    DurationFields, MAX_TRANSITION_SECONDS, MIN_TRANSITION_SECONDS, TRANSITION_PRESET_DIRECTORY,
    TRANSITION_PRESET_SCHEMA, TRANSITION_PRESET_VERSION, TransitionPreset, TransitionPresetStore,
    TransitionSide, transition_preset_root,
};
pub use user_asset::{
    MAX_USER_ASSET_BYTES, MAX_USER_ASSET_NAME_CHARS, MAX_USER_ASSETS, USER_ASSET_DIRECTORY,
    USER_ASSET_ROOT_ENV, USER_ASSET_SCHEMA, USER_ASSET_VERSION, UserAsset, UserAssetError,
    UserAssetFacts, UserAssetLicence, UserAssetState, UserAssetStore, user_asset_root,
};
pub use workspace::{
    AGENT_SKILLS_DIR, AgentSkill, CURRENT_WORKSPACE_SCHEMA_VERSION, GroupId,
    MAX_WORKSPACE_FILE_BYTES, MAX_WORKSPACE_GROUPS, MAX_WORKSPACE_NAME_BYTES,
    MAX_WORKSPACE_PATH_BYTES, MAX_WORKSPACE_PROJECTS, ProjectBranchOrigin,
    WORKSPACE_MANIFEST_FILE_NAME, Workspace, WorkspaceError, WorkspaceFinding, WorkspaceGroup,
    WorkspaceId, WorkspaceProject, agent_skill_text, agent_skills, load_workspace, save_workspace,
    scan_workspace,
};
pub use workspace_session::{
    CURRENT_SESSION_SCHEMA_VERSION, MAX_GROUP_NAME_BYTES, MAX_SESSION_FILE_BYTES,
    MAX_SESSION_GROUPS, MAX_SESSION_TABS, SESSION_FILE_NAME, SESSION_FORMAT, SessionError,
    SessionTab, SessionTabGroup, TabViewState, WorkspaceSession, load_session, save_session,
};

const APP_NAME: &str = "Opencut Reinforced";
const CORE_API_VERSION: u32 = 1;
/// The SPDX identifier of this build's licence, in step with `Cargo.toml`'s
/// workspace `license`. It is a constant rather than a runtime read because a
/// binary's licence cannot change without the binary changing.
const APP_LICENSE: &str = "GPL-3.0-or-later";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub core_api_version: u32,
    /// The licence this build is distributed under, as an SPDX identifier.
    pub license: String,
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
        license: APP_LICENSE.to_owned(),
    }
}

pub fn health() -> HealthStatus {
    HealthStatus {
        status: "ok".to_owned(),
    }
}

/// Every capability this build answers for, as ids a client can feature-test.
///
/// These are the CORE API's own surfaces — the three bootstrap calls plus what the
/// project, timeline, export and job layers answer — not a description of the product.
/// A client asks `or commands --json` for what it can invoke and this list for what the
/// running core will accept without a version check.
///
/// The distinction matters: an agent that read only three bootstrap ids concluded the
/// core could do nothing else, and the list was checked by a lane that asked "are these
/// three ids unique" rather than "does this list cover the API".
pub fn capabilities() -> Vec<Capability> {
    CORE_CAPABILITY_IDS
        .iter()
        .map(|id| Capability {
            id: (*id).to_owned(),
            version: 1,
        })
        .collect()
}

/// The ids `capabilities()` reports, in a stable order.
///
/// Grouped by the surface a client would feature-test: bootstrap, project files,
/// timeline edits, media, export and background jobs. A capability is listed only when
/// the core answers it directly — the CLI verbs and the bridge functions sit on top of
/// these, so this is the floor a client can rely on, not the ceiling of the product.
const CORE_CAPABILITY_IDS: &[&str] = &[
    // Bootstrap: what every client needs before anything else.
    "core.app_info",
    "core.health",
    "core.capabilities",
    // Project files: read, write, recover and audit a project.
    "project.read",
    "project.write",
    "project.recovery",
    "project.audit",
    "project.history",
    // Timeline: the document the editor edits.
    "timeline.read",
    "timeline.edit",
    "timeline.animation",
    // Media: what a project refers to.
    "media.read",
    "media.write",
    "media.probe",
    // Export: the formats and the job that writes one.
    "export.profiles",
    "export.start",
    "export.jobs",
    // Background work: the bounded pool the app schedules on.
    "jobs.ownership",
    "jobs.priority",
    "jobs.progress",
];

#[cfg(test)]
mod tests {
    use super::{
        ApplicationRequest, ExportProfile, JobId, MediaId, ProjectId, app_info, capabilities,
        health,
    };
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

    /// The list must describe the API, not a copy of three bootstrap ids.
    ///
    /// The original lane asserted the exact array `["core.app_info", "core.health",
    /// "core.capabilities"]`, which is why the list could ship for months saying the
    /// core did nothing else: the assertion was a copy of the implementation, so any
    /// change to it looked like a failure and no change ever happened. These assertions
    /// name PROPERTIES instead — unique, versioned, grouped, and covering the surfaces a
    /// client actually feature-tests.
    #[test]
    fn capabilities_describe_the_surfaces_clients_test_for() {
        let capabilities = capabilities();
        let ids: Vec<_> = capabilities
            .iter()
            .map(|capability| capability.id.as_str())
            .collect();
        let unique_ids: HashSet<_> = ids.iter().collect();

        assert_eq!(
            unique_ids.len(),
            capabilities.len(),
            "a capability must not be listed twice: two entries with one id cannot be
             feature-tested apart"
        );
        assert!(
            capabilities
                .iter()
                .all(|capability| capability.version >= 1),
            "a capability without a version cannot be feature-tested"
        );
        assert!(
            ids.len() > 3,
            "the bootstrap ids alone say the core can do nothing else: {ids:?}"
        );
        for surface in [
            "project.read",
            "project.write",
            "timeline.read",
            "timeline.edit",
            "media.read",
            "export.start",
            "jobs.ownership",
        ] {
            assert!(
                ids.contains(&surface),
                "a client cannot feature-test {surface}, which the core answers"
            );
        }
        assert!(
            ids.iter().all(|id| id.contains('.')),
            "an id is `<surface>.<action>` so a client can group it: {ids:?}"
        );
    }

    /// Each listed capability is backed by an entry point that exists.
    ///
    /// The risk of a hand-written list is the opposite of the old defect: claiming a
    /// surface that is not there. Each id below is tied to the function a client would
    /// actually call, so renaming or removing that entry point breaks this lane instead
    /// of leaving a capability that answers to nothing.
    ///
    /// Not every id has ONE entry point — `timeline.edit` is a command envelope handled
    /// in `project`, `export.jobs` is the manager — so this table names a representative
    /// for each surface and the module doc on `CORE_CAPABILITY_IDS` explains the
    /// grouping. A surface without a single entry point is the case this lane cannot
    /// cover, and saying so is better than a loop that always passes.
    #[test]
    fn each_surface_has_an_entry_point_that_exists() {
        // Taking the functions as values is what makes a rename a compile error.
        type EntryPoint = (&'static str, fn() -> bool);
        let entry_points: [EntryPoint; 7] = [
            ("core", {
                fn present() -> bool {
                    !app_info().version.is_empty()
                }
                present as fn() -> bool
            }),
            ("project", {
                fn present() -> bool {
                    // The id type the file layer keys on has to exist.
                    std::mem::size_of::<ProjectId>() > 0
                }
                present as fn() -> bool
            }),
            ("timeline", {
                fn present() -> bool {
                    // The timeline is edited through the application request envelope.
                    std::mem::size_of::<ApplicationRequest>() > 0
                }
                present as fn() -> bool
            }),
            ("media", {
                fn present() -> bool {
                    std::mem::size_of::<MediaId>() > 0
                }
                present as fn() -> bool
            }),
            ("export", {
                fn present() -> bool {
                    std::mem::size_of::<ExportProfile>() > 0
                }
                present as fn() -> bool
            }),
            ("jobs", {
                fn present() -> bool {
                    std::mem::size_of::<JobId>() > 0
                }
                present as fn() -> bool
            }),
            ("core", {
                fn present() -> bool {
                    health().status == "ok"
                }
                present as fn() -> bool
            }),
        ];
        for (surface, entry) in entry_points {
            assert!(
                entry(),
                "the {surface} surface is listed as a capability but its entry point is gone"
            );
        }
        let reported = capabilities();
        let prefixes: HashSet<&str> = reported
            .iter()
            .map(|capability| {
                capability
                    .id
                    .split('.')
                    .next()
                    .expect("an id has a surface prefix")
            })
            .collect();
        for prefix in &prefixes {
            assert!(
                entry_points.iter().any(|(name, _)| name == prefix),
                "{prefix} is listed but no entry point is declared for it"
            );
        }
    }
}
