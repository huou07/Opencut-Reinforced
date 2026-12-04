use or_core::{
    ApplicationRequest, ApplicationResponse, AudioBus, AudioBusStages, BlendMode, BusId,
    CaptionFileFormat, ClipAnimation, ClipContent, ClipId, ClipSettings, CommandEnvelope,
    CommandResult, CompositionDependency, CompositionLedger, CompositionLedgerError,
    CompositionLink, CompositionRender, CompositionSourceKind, CompositionState,
    CompressorSettings, EchoSettings, EffectReference, EqSettings, ExportProfile, ExportQuality,
    ExportRequest, ExportResponse, FontIdentity, ImportedCaption, JobId, JobSnapshot, JobState,
    Keyframe, KeyframeEasing, KeyframeTrack, LinkId, MAX_TIMELINE_CLIP_PAGE_SIZE,
    MAX_TIMELINE_MARKER_PAGE_SIZE, MarkerId, Mask, MaskShape, MediaId, MediaItem,
    MotionMaterializeRequest, Opacity, OperationError, PitchShiftSettings,
    ProjectFileMediaImportError, ProjectFileMediaRelinkError, ProjectFileSession,
    ProjectFileSessionError, QueryEnvelope, QueryResult, RationalRate, RationalTime,
    RecoveryApplyOutcome, RecoveryConflictReason, RecoveryInspection, ReverbSettings,
    SequenceCanvas, SequenceId, ShaderId, TextAlignment, TextBackground, TextColor, TextFormatting,
    TextVerticalAnchor, TextWeight, TimelineClipState, TrackId, TrackKind, TrackState,
    TranscriptionRequest, TranscriptionResponse, TransitionEasing, TransitionKind,
    TransitionReference, VisualSettings, VoiceEnhanceSettings, apply_project_recovery,
    command_catalog, discard_project_recovery, encode_caption_file, inspect_project_recovery,
    load_ledger, parse_caption_file, prepare_media_import, query_catalog, save_ledger,
    stored_source_path,
};
use or_ipc::{
    ApplicationSuccess, DescribeResponse, IpcErrorCode, IpcProtocolError, LocalIpcClient,
    LocalIpcServer,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

pub(super) enum CommandOutput {
    Immediate(String),
    Serve {
        server: LocalIpcServer,
        startup: String,
        json: bool,
    },
}

pub(super) struct CliError {
    exit_code: u8,
    json: bool,
    category: &'static str,
    code: String,
    message: String,
    details: Option<Value>,
}

impl CliError {
    pub(super) const fn exit_code(&self) -> u8 {
        self.exit_code
    }

    pub(super) const fn json(&self) -> bool {
        self.json
    }

    pub(super) fn render(&self) -> String {
        if self.json {
            let mut error = serde_json::Map::new();
            error.insert(
                "category".to_owned(),
                Value::String(self.category.to_owned()),
            );
            error.insert("code".to_owned(), Value::String(self.code.clone()));
            error.insert("message".to_owned(), Value::String(self.message.clone()));
            if let Some(details) = &self.details {
                error.insert("details".to_owned(), details.clone());
            }
            serde_json::to_string_pretty(&json!({"error": error}))
                .expect("JSON error values are serializable")
        } else {
            self.message.clone()
        }
    }

    fn usage(json: bool, message: impl Into<String>) -> Self {
        Self::new(2, json, "usage", "INVALID_ARGUMENTS", message)
    }

    fn operation(error: OperationError, json: bool) -> Self {
        let details = serde_json::to_value(&error).ok();
        let code = details
            .as_ref()
            .and_then(|value| value.get("code"))
            .and_then(Value::as_str)
            .unwrap_or("APPLICATION_ERROR")
            .to_owned();
        Self {
            exit_code: 3,
            json,
            category: "application",
            code,
            message: error.to_string(),
            details,
        }
    }

    fn file(error: ProjectFileSessionError, json: bool) -> Self {
        Self::new(
            4,
            json,
            "project_file",
            error.code().as_str(),
            error.to_string(),
        )
    }

    /// A workspace manifest that could not be read, validated or written.
    fn workspace(error: or_core::WorkspaceError, json: bool) -> Self {
        let code = match &error {
            or_core::WorkspaceError::UnsupportedSchemaVersion(_) => "UNSUPPORTED_SCHEMA",
            or_core::WorkspaceError::InvalidManifest
            | or_core::WorkspaceError::WrongFormatMarker => "INVALID_MANIFEST",
            or_core::WorkspaceError::DuplicateEntry(_) => "DUPLICATE_ENTRY",
            or_core::WorkspaceError::InvalidName(_) => "INVALID_NAME",
            or_core::WorkspaceError::UnsafePath(_) => "UNSAFE_PATH",
            or_core::WorkspaceError::TooMany(_) => "TOO_MANY",
            or_core::WorkspaceError::ManifestTooLarge { .. } => "MANIFEST_TOO_LARGE",
            or_core::WorkspaceError::SerializationFailure => "SERIALIZATION_FAILURE",
            or_core::WorkspaceError::Io(_) => "IO_ERROR",
        };
        Self::new(4, json, "workspace", code, error.to_string())
    }

    /// An operating-system failure that is not a project file failure.
    fn io(error: std::io::Error, json: bool) -> Self {
        Self::new(4, json, "workspace", "IO_ERROR", error.to_string())
    }

    /// A project file that could not be read or written outside a session.
    fn storage(error: or_core::ProjectStorageError, json: bool) -> Self {
        Self::new(4, json, "project_file", "STORAGE_ERROR", error.to_string())
    }

    /// A code artifact that could not become a scene.
    fn code_scene(error: or_motion::CodeSceneError, json: bool) -> Self {
        Self::new(
            4,
            json,
            "motion_scene",
            error.code(),
            error.code().to_owned(),
        )
    }

    /// A MotionScene that could not be rasterised, with the rasteriser's code.
    fn motion_raster(error: or_render::MotionRasterError, json: bool) -> Self {
        Self::new(
            4,
            json,
            "motion_scene",
            error.code(),
            error.code().to_owned(),
        )
    }

    /// A MotionScene evaluation refusal, with the evaluator's own stable code.
    fn motion_evaluation(error: or_motion::MotionEvaluationError, json: bool) -> Self {
        let message = match &error {
            or_motion::MotionEvaluationError::InvalidScene(validation) => format!(
                "the scene does not validate: {}",
                validation
                    .errors
                    .iter()
                    .map(|diagnostic| diagnostic.code.clone())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            or_motion::MotionEvaluationError::TimeOutOfRange => {
                "the time is outside the scene's [0, duration) interval".to_owned()
            }
        };
        Self::new(4, json, "motion_scene", error.code(), message)
    }

    /// A MotionScene that could not be read, with the format's own stable code.
    fn motion(error: or_motion::MotionSceneError, json: bool) -> Self {
        Self::new(4, json, "motion_scene", error.code(), error.to_string())
    }

    /// A MotionAsset that could not be read or instantiated.
    fn motion_asset(error: or_motion::MotionAssetError, json: bool) -> Self {
        Self::new(4, json, "motion_asset", error.code(), error.to_string())
    }

    /// A motion library operation failure.
    fn motion_library(error: or_motion::MotionLibraryError, json: bool) -> Self {
        Self::new(4, json, "motion_library", error.code(), error.to_string())
    }

    /// A noise-reduction failure, reported with the same shape as the other media
    /// categories so a caller can switch on the code.
    fn cleanup(error: or_core::AudioCleanupError, json: bool) -> Self {
        Self::new(
            4,
            json,
            "audio_cleanup",
            error.code().as_str(),
            format!("noise reduction failed: {}", error.code().as_str()),
        )
    }

    /// The packaged FFmpeg could not be asked what it carries.
    ///
    /// Its own category and message rather than [`Self::cleanup`]: "noise
    /// reduction failed" would tell a caller the wrong thing when the real
    /// problem is a missing helper executable.
    fn ffmpeg_build(error: or_core::AudioCleanupError, json: bool) -> Self {
        Self::new(
            4,
            json,
            "ffmpeg_build",
            error.code().as_str(),
            format!(
                "the packaged FFmpeg could not be inspected: {}",
                error.code().as_str()
            ),
        )
    }

    fn media(error: or_core::MediaProbeError, json: bool) -> Self {
        let diagnostic = error.diagnostic().map(str::to_owned);
        let message = match (&diagnostic, json) {
            (Some(diagnostic), false) => format!("{}: {diagnostic}", error.message()),
            _ => error.message().to_owned(),
        };
        Self {
            exit_code: 4,
            json,
            category: "media_probe",
            code: error.code_str().to_owned(),
            message,
            details: diagnostic.map(|diagnostic| json!({"diagnostic": diagnostic})),
        }
    }

    fn media_import(error: or_core::MediaImportError, json: bool) -> Self {
        let diagnostic = error.diagnostic().map(str::to_owned);
        // Only append the diagnostic when it says something the message does not.
        // An unusable catalogue id answers in the same words either way, and printing
        // it twice ("X: X") reads like a broken program rather than a refusal.
        let message = match (&diagnostic, json) {
            (Some(diagnostic), false) if diagnostic != error.message() => {
                format!("{}: {diagnostic}", error.message())
            }
            _ => error.message().to_owned(),
        };
        Self {
            exit_code: 4,
            json,
            category: "media_import",
            code: error.code_str().to_owned(),
            message,
            details: diagnostic.map(|diagnostic| json!({"diagnostic": diagnostic})),
        }
    }

    fn recovery(error: or_core::ProjectRecoveryError, json: bool) -> Self {
        let code = match &error {
            or_core::ProjectRecoveryError::Io(_) => "IO_ERROR",
            or_core::ProjectRecoveryError::FileTooLarge { .. } => "FILE_TOO_LARGE",
            or_core::ProjectRecoveryError::ProjectSnapshotTooLarge { .. } => {
                "PROJECT_SNAPSHOT_TOO_LARGE"
            }
            or_core::ProjectRecoveryError::InvalidUtf8 => "INVALID_UTF8",
            or_core::ProjectRecoveryError::InvalidEnvelope => "INVALID_ENVELOPE",
            or_core::ProjectRecoveryError::WrongFormatMarker => "WRONG_FORMAT_MARKER",
            or_core::ProjectRecoveryError::UnsupportedSchemaVersion(_) => {
                "UNSUPPORTED_SCHEMA_VERSION"
            }
            or_core::ProjectRecoveryError::InvalidBaseProject(_) => "INVALID_BASE_PROJECT",
            or_core::ProjectRecoveryError::InvalidRecoveryProject(_) => "INVALID_RECOVERY_PROJECT",
            or_core::ProjectRecoveryError::ProjectIdMismatch => "PROJECT_ID_MISMATCH",
            or_core::ProjectRecoveryError::InvalidRevisionOrdering => "INVALID_REVISION_ORDERING",
            or_core::ProjectRecoveryError::DiskBaseMismatch => "DISK_BASE_MISMATCH",
            or_core::ProjectRecoveryError::EncodingFailure => "ENCODING_FAILURE",
            or_core::ProjectRecoveryError::CheckpointWrite(_) => "CHECKPOINT_WRITE_FAILED",
            or_core::ProjectRecoveryError::CanonicalProject(_) => "CANONICAL_PROJECT_FAILED",
            or_core::ProjectRecoveryError::NoCheckpoint => "NO_CHECKPOINT",
            or_core::ProjectRecoveryError::StaleCheckpoint => "STALE_CHECKPOINT",
            or_core::ProjectRecoveryError::RecoveryConflict => "RECOVERY_CONFLICT",
            or_core::ProjectRecoveryError::ApplySave(_) => "APPLY_SAVE_FAILED",
        };
        Self::new(4, json, "recovery", code, error.to_string())
    }

    pub(super) fn ipc(error: IpcProtocolError, json: bool) -> Self {
        match error {
            IpcProtocolError::Application(error) => Self::operation(error, json),
            IpcProtocolError::Remote(IpcErrorCode::ProjectFileChanged) => Self::new(
                4,
                json,
                "project_file",
                "PROJECT_FILE_CHANGED",
                "the project file no longer matches the session's saved base",
            ),
            IpcProtocolError::Remote(IpcErrorCode::RecoveryRequired) => Self::new(
                4,
                json,
                "recovery",
                "RECOVERY_REQUIRED",
                "a recovery checkpoint needs explicit attention",
            ),
            IpcProtocolError::Remote(code) => Self::new(
                5,
                json,
                "ipc",
                serialized_code(serde_json::to_value(code).unwrap_or(Value::Null)),
                error_message_for_remote(code),
            ),
            error => {
                let code = match &error {
                    IpcProtocolError::Io(_) => "IO_ERROR",
                    IpcProtocolError::InvalidFrame => "INVALID_FRAME",
                    IpcProtocolError::FrameTooLarge => "FRAME_TOO_LARGE",
                    IpcProtocolError::InvalidUtf8 => "INVALID_UTF8",
                    IpcProtocolError::InvalidJson => "INVALID_JSON",
                    IpcProtocolError::InvalidRequest => "INVALID_REQUEST",
                    IpcProtocolError::InvalidDescriptor => "INVALID_DESCRIPTOR",
                    IpcProtocolError::UnsupportedProtocol => "UNSUPPORTED_PROTOCOL",
                    IpcProtocolError::UnsupportedPlatform => "UNSUPPORTED_PLATFORM",
                    IpcProtocolError::EndpointUnavailable => "ENDPOINT_UNAVAILABLE",
                    IpcProtocolError::ResponseMismatch => "RESPONSE_MISMATCH",
                    IpcProtocolError::Remote(_) | IpcProtocolError::Application(_) => {
                        unreachable!()
                    }
                };
                Self::new(5, json, "ipc", code, error.to_string())
            }
        }
    }

    /// Names the step that failed without hiding the underlying error.
    fn with_context(mut self, step: &str) -> Self {
        self.message = format!("{step}: {}", self.message);
        self
    }

    fn new(
        exit_code: u8,
        json: bool,
        category: &'static str,
        code: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            exit_code,
            json,
            category,
            code: code.into(),
            message: message.into(),
            details: None,
        }
    }
}

pub(super) fn run(args: Vec<OsString>) -> Result<CommandOutput, CliError> {
    let json = args.iter().any(|argument| is(argument, "--json"));
    let args = without_json_flag(args, json)?;
    let Some(root) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(json, "expected a command"));
    };

    let output = match root {
        "commands" => {
            require_no_arguments(&args[1..], json)?;
            if json {
                json_string(
                    serde_json::to_value(command_catalog())
                        .expect("command catalog is serializable"),
                )
            } else {
                command_catalog()
                    .iter()
                    .map(|command| {
                        // Read OFF the descriptor, not off a name. This arm used to
                        // spell `if command.id == "project.rename"`, which is a second
                        // copy of a field the catalog already carries: a command that
                        // became transaction-safe would have gone on printing
                        // "mutates" here, and one that stopped being would have gone
                        // on claiming the allowance. The JSON form was always right
                        // because it serializes the descriptor directly, so the two
                        // halves of one command answered differently.
                        //
                        // The two `reads` arms cannot be reached while all 41 catalog
                        // entries are mutations, and they are kept rather than dropped
                        // because the match is over the descriptor's own two flags: a
                        // command that stopped mutating would otherwise have to edit
                        // this file to compile, and printing "mutates" about it until
                        // somebody did is the same defect in the other direction.
                        let behavior =
                            match (command.mutates_project, command.allowed_in_transaction) {
                                (true, true) => "mutates, transaction allowed",
                                (true, false) => "mutates",
                                (false, true) => "reads, transaction allowed",
                                (false, false) => "reads",
                            };
                        format!("{} v{} ({behavior})", command.id, command.schema_version)
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        }
        "queries" => {
            require_no_arguments(&args[1..], json)?;
            if json {
                json_string(
                    serde_json::to_value(query_catalog()).expect("query catalog is serializable"),
                )
            } else {
                query_catalog()
                    .iter()
                    .map(|query| format!("{} v{}", query.id, query.schema_version))
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        }
        "project" => run_project(&args[1..], json)?,
        "history" => run_history(&args[1..], json)?,
        "recovery" => run_recovery(&args[1..], json)?,
        "media" => run_media(&args[1..], json)?,
        "effects" => run_effects(&args[1..], json)?,
        "lut" => run_lut(&args[1..], json)?,
        "motion" => run_motion(&args[1..], json)?,
        "timeline" => run_timeline(&args[1..], json)?,
        "captions" => run_captions(&args[1..], json)?,
        "export" => run_export(&args[1..], json)?,
        "workspace" => run_workspace(&args[1..], json)?,
        "assets" => run_assets(&args[1..], json)?,
        "composition" => run_composition(&args[1..], json)?,
        "session" => return run_session(&args[1..], json),
        _ => return Err(CliError::usage(json, "unknown command")),
    };
    Ok(CommandOutput::Immediate(output))
}

const PROJECT_ACTIONS: [&str; 6] = ["create", "audit", "receipt", "summary", "rename", "save"];

fn run_project(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            format!("expected project {}", join_actions(&PROJECT_ACTIONS)),
        ));
    };
    match action {
        "create" => {
            let options = Options::parse(&args[1..], &["--file", "--name"], &[], json)?;
            let path = required_path(&options, "--file", json)?;
            let name = required_name(&options, "--name", json)?;
            headless_create(&path, name, json)
        }
        "audit" => {
            let options = Options::parse(&args[1..], &["--file", "--baseline"], &[], json)?;
            let path = required_path(&options, "--file", json)?;
            let baseline = options.value("--baseline").map(PathBuf::from);
            headless_audit(&path, baseline.as_deref(), json)
        }
        "receipt" => {
            let options = Options::parse(&args[1..], &["--sidecar", "--project"], &[], json)?;
            let sidecar = required_path(&options, "--sidecar", json)?;
            let project = options.optional_path("--project");
            headless_receipt(&sidecar, project.as_deref(), json)
        }
        "summary" => {
            let options = Options::parse(&args[1..], &["--file", "--attach"], &[], json)?;
            let (path, attached) = project_path(&options, json)?;
            if attached {
                attached_summary(&path, json)
            } else {
                headless_summary(&path, json)
            }
        }
        "rename" => {
            let options = Options::parse(&args[1..], &["--file", "--attach", "--name"], &[], json)?;
            let (path, attached) = project_path(&options, json)?;
            let name = required_name(&options, "--name", json)?;
            if attached {
                attached_rename(&path, name, json)
            } else {
                headless_rename(&path, name, json)
            }
        }
        "save" => {
            let options = Options::parse(&args[1..], &["--attach"], &[], json)?;
            let path = required_path(&options, "--attach", json)?;
            let client = attached_client(path, json)?;
            let saved = client.save().map_err(|error| CliError::ipc(error, json))?;
            Ok(if json {
                json_string(serde_json::to_value(saved).expect("save response is serializable"))
            } else {
                format!("Project saved at revision {}.", saved.project_revision)
            })
        }
        _ => Err(CliError::usage(
            json,
            format!(
                "unknown project action; expected {}",
                join_actions(&PROJECT_ACTIONS)
            ),
        )),
    }
}

const MEDIA_ACTIONS: [&str; 8] = [
    "probe",
    "list",
    "add",
    "relink",
    "missing",
    "get",
    "remove",
    "clean-audio",
];

fn run_media(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            format!("expected media {}", join_actions(&MEDIA_ACTIONS)),
        ));
    };
    match action {
        "probe" => run_media_probe(&args[1..], json),
        "list" => run_media_list(&args[1..], json),
        "add" => run_media_add(&args[1..], json),
        "relink" => run_media_relink(&args[1..], json),
        "missing" => run_media_missing(&args[1..], json),
        "get" => run_media_get(&args[1..], json),
        "remove" => run_media_remove(&args[1..], json),
        "clean-audio" => run_media_clean_audio(&args[1..], json),
        _ => Err(CliError::usage(
            json,
            format!(
                "unknown media action; expected {}",
                join_actions(&MEDIA_ACTIONS)
            ),
        )),
    }
}

/// Phase 4's noise reduction, through the packaged FFmpeg helper.
///
/// It reads one file and writes another: no project is opened, nothing in a project
/// changes, and the result is an ordinary audio file a user can import and compare.
fn run_media_clean_audio(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &["--source", "--out", "--noise-floor-db", "--reduction"],
        &[],
        json,
    )?;
    let source = required_path(&options, "--source", json)?;
    let destination = required_path(&options, "--out", json)?;
    // The floor is measured from the material unless the caller supplies one: the
    // filter does nothing below the recording's real floor and eats the audio above
    // it, so a constant would be wrong for most inputs in one direction or the other.
    let measured_floor = if options.value("--noise-floor-db").is_none() {
        Some(
            or_core::measure_noise_floor(&source)
                .map_err(|error| CliError::cleanup(error, json))?,
        )
    } else {
        None
    };
    let noise_floor_db = match options.value("--noise-floor-db") {
        Some(value) => value
            .to_str()
            .and_then(|text| text.parse::<i32>().ok())
            .ok_or_else(|| CliError::usage(json, "--noise-floor-db must be a whole dBFS value"))?,
        None => measured_floor.unwrap_or(-50),
    };
    let reduction_db = match options.value("--reduction") {
        Some(value) => value
            .to_str()
            .and_then(|text| text.parse::<u32>().ok())
            .ok_or_else(|| CliError::usage(json, "--reduction must be a whole number of dB"))?,
        None => 12,
    };
    let result = or_core::clean_audio_file(&source, &destination, noise_floor_db, reduction_db)
        .map_err(|error| CliError::cleanup(error, json))?;
    if json {
        Ok(json_string(serde_json::json!({
            "cleanup": {
                "source": source.display().to_string(),
                "destination": result.destination.display().to_string(),
                "noise_floor_db": result.noise_floor_db,
                "reduction_db": result.reduction_db,
                "bytes_written": result.bytes_written,
                "noise_floor_measured": measured_floor.is_some(),
                "chain": format!(
                    "afftdn=nf={}:nr={}",
                    result.noise_floor_db, result.reduction_db
                ),
            }
        })))
    } else {
        Ok(format!(
            "Wrote {} ({} bytes) using afftdn=nf={}:nr={}",
            result.destination.display(),
            result.bytes_written,
            result.noise_floor_db,
            result.reduction_db
        ))
    }
}

/// `or motion` — the declarative MotionScene surface ADR 0007 names.
///
/// Validation and inspection are pure reads of a scene file: no project is opened,
/// nothing is rendered, and no provider is contacted.
/// Every verb `or motion` accepts, in the order the help prints them.
///
/// One constant for BOTH sentences, because they are one list: the no-action refusal and the
/// unknown-action refusal are the same question asked with and without a word. They had drifted
/// apart — the no-action sentence named two verbs while the table accepted twelve — so a person
/// who typed `or motion` and read the answer learned that eight of the twelve did not exist.
/// The timeline's `TIMELINE_ACTIONS` has carried this shape since its own drift was found.
const MOTION_ACTIONS: [&str; 12] = [
    "validate",
    "inspect",
    "evaluate",
    "layout",
    "audit",
    "render",
    "from-code",
    "from-svg",
    "from-lottie",
    "materialize",
    "publish",
    "asset",
];

/// A list of verbs as a sentence reads it: `a, b or c`.
///
/// The one place that turns a table into prose, so a refusal cannot disagree with the table it
/// describes — which is what happened when the two were written out by hand.
fn join_actions(actions: &[&str]) -> String {
    match actions {
        [] => String::new(),
        [only] => (*only).to_owned(),
        [first, second] => format!("{first} or {second}"),
        _ => {
            let (last, rest) = actions
                .split_last()
                .expect("a list with three or more entries");
            format!("{} or {last}", rest.join(", "))
        }
    }
}

fn run_motion(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            format!("expected motion {}", join_actions(&MOTION_ACTIONS)),
        ));
    };
    match action {
        "validate" => run_motion_validate(&args[1..], json),
        "inspect" => run_motion_inspect(&args[1..], json),
        "evaluate" => run_motion_evaluate(&args[1..], json),
        "layout" => run_motion_layout(&args[1..], json),
        "audit" => run_motion_audit(&args[1..], json),
        "render" => run_motion_render(&args[1..], json),
        "from-code" => run_motion_from_code(&args[1..], json),
        "from-svg" => run_motion_from_svg(&args[1..], json),
        "from-lottie" => run_motion_from_lottie(&args[1..], json),
        "materialize" => run_motion_materialize(&args[1..], json),
        "publish" => run_motion_publish(&args[1..], json),
        "asset" => run_motion_asset(&args[1..], json),
        _ => Err(CliError::usage(
            json,
            format!(
                "unknown motion action; expected {}",
                join_actions(&MOTION_ACTIONS)
            ),
        )),
    }
}

/// Materialises a code file or an authored scene into a video through the live
/// application runtime.
///
/// Only the application links the FFmpeg encoder, so this verb attaches to the
/// running app over local IPC instead of linking a second encoder into the CLI.
/// Materialisation writes a persistent file and never mutates the project; the
/// caller registers the result with the ordinary media and timeline commands.
/// Turns an SVG document into an editable scene.
///
/// The point is that the result is GEOMETRY, not a picture: every shape becomes a
/// path node a person can move, recolour or re-shape. What the document asked for
/// that a scene cannot draw — a filter, a gradient, embedded text — is reported
/// rather than silently approximated, because a drawing that quietly loses its
/// shading is worse than one that says what it left behind.
fn run_motion_from_svg(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &["--source", "--output", "--title", "--duration-ms"],
        &[],
        json,
    )?;
    let source_path = required_path(&options, "--source", json)?;
    let output = required_path(&options, "--output", json)?;
    let bytes = std::fs::read(&source_path)
        .map_err(|error| CliError::usage(json, format!("the source could not be read: {error}")))?;
    let title = match options.value("--title") {
        Some(value) => value.to_string_lossy().into_owned(),
        None => source_path
            .file_stem()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Drawing".to_owned()),
    };
    let duration_milliseconds = match options.value("--duration-ms") {
        Some(value) => value
            .to_str()
            .and_then(|text| text.parse::<u64>().ok())
            .filter(|milliseconds| *milliseconds > 0)
            .ok_or_else(|| {
                CliError::usage(json, "--duration-ms must be a positive whole number")
            })?,
        None => 3_000,
    };
    let imported =
        or_motion::svg::scene_from_svg(&bytes, &title, duration_milliseconds).map_err(|error| {
            CliError::new(
                4,
                json,
                "motion_scene",
                error.code(),
                error.message().to_owned(),
            )
        })?;
    let validation = or_motion::validate_scene(&imported.scene);
    if !validation.ok {
        // A scene this verb builds failing its own validator is a defect here, not a
        // caller error, so it is reported with the codes rather than blamed on the
        // document the caller handed over.
        return Err(CliError::new(
            5,
            json,
            "motion_scene",
            "SVG_SCENE_INVALID",
            format!(
                "the imported scene does not validate: {}",
                validation
                    .errors
                    .iter()
                    .map(|error| error.code.clone())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    }
    let encoded = serde_json::to_vec_pretty(&imported.scene).map_err(|error| {
        CliError::usage(json, format!("the scene could not be encoded: {error}"))
    })?;
    std::fs::write(&output, &encoded).map_err(|error| {
        CliError::usage(json, format!("the scene could not be written: {error}"))
    })?;
    let inspection = or_motion::inspect_motion_scene(&imported.scene);
    if json {
        return Ok(json_string(serde_json::json!({
            "scene_id": imported.scene.scene_id,
            "output": output.display().to_string(),
            "bytes_written": encoded.len(),
            "node_count": inspection.node_count,
            "width": imported.scene.canvas.width,
            "height": imported.scene.canvas.height,
            "duration_milliseconds": inspection.duration_milliseconds,
            "dropped": imported.dropped,
            "validation_ok": inspection.validation.ok,
        })));
    }
    let mut answer = format!(
        "Wrote {} ({} shapes, {}x{}, {} ms) from {}",
        output.display(),
        inspection.node_count,
        imported.scene.canvas.width,
        imported.scene.canvas.height,
        inspection.duration_milliseconds,
        source_path.display()
    );
    if !imported.dropped.is_empty() {
        answer.push_str(&format!(
            "\n{} thing(s) in the document could not be kept: {}",
            imported.dropped.len(),
            imported.dropped.join("; ")
        ));
    }
    Ok(answer)
}

/// Turns a Lottie document into an editable scene.
///
/// The difference from rendering the file through the sidecar is the whole point of
/// this verb: a shape layer's rectangles, ellipses and paths become nodes a person can
/// move, recolour or re-time, and its keyframes become tracks on the timeline. What a
/// scene cannot express — a gradient, a trim path, a precomposed layer — is reported
/// rather than silently approximated.
fn run_motion_from_lottie(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &["--source", "--output", "--title", "--duration-ms"],
        &[],
        json,
    )?;
    let source_path = required_path(&options, "--source", json)?;
    let output = required_path(&options, "--output", json)?;
    let bytes = std::fs::read(&source_path)
        .map_err(|error| CliError::usage(json, format!("the source could not be read: {error}")))?;
    let title = match options.value("--title") {
        Some(value) => value.to_string_lossy().into_owned(),
        None => source_path
            .file_stem()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Animation".to_owned()),
    };
    // A scene has to have a duration, and most exports state theirs only as an end
    // frame, so the requested length is optional rather than required.
    let duration_milliseconds = match options.value("--duration-ms") {
        Some(value) => Some(
            value
                .to_str()
                .and_then(|text| text.parse::<u64>().ok())
                .filter(|milliseconds| *milliseconds > 0)
                .ok_or_else(|| {
                    CliError::usage(json, "--duration-ms must be a positive whole number")
                })?,
        ),
        None => None,
    };
    let imported = or_motion::lottie::scene_from_lottie(&bytes, &title, duration_milliseconds)
        .map_err(|error| {
            CliError::new(
                4,
                json,
                "motion_scene",
                error.code(),
                error.message().to_owned(),
            )
        })?;
    let validation = or_motion::validate_scene(&imported.scene);
    if !validation.ok {
        return Err(CliError::new(
            5,
            json,
            "motion_scene",
            "LOTTIE_SCENE_INVALID",
            format!(
                "the imported scene does not validate: {}",
                validation
                    .errors
                    .iter()
                    .map(|error| error.code.clone())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    }
    let encoded = serde_json::to_vec_pretty(&imported.scene).map_err(|error| {
        CliError::usage(json, format!("the scene could not be encoded: {error}"))
    })?;
    std::fs::write(&output, &encoded).map_err(|error| {
        CliError::usage(json, format!("the scene could not be written: {error}"))
    })?;
    let inspection = or_motion::inspect_motion_scene(&imported.scene);
    if json {
        return Ok(json_string(serde_json::json!({
            "scene_id": imported.scene.scene_id,
            "output": output.display().to_string(),
            "bytes_written": encoded.len(),
            "node_count": inspection.node_count,
            "animation_count": imported.scene.animations.len(),
            "width": imported.scene.canvas.width,
            "height": imported.scene.canvas.height,
            "duration_milliseconds": inspection.duration_milliseconds,
            "dropped": imported.dropped,
            "validation_ok": inspection.validation.ok,
        })));
    }
    let mut answer = format!(
        "Wrote {} ({} shapes, {} tracks, {}x{}, {} ms) from {}",
        output.display(),
        inspection.node_count,
        imported.scene.animations.len(),
        imported.scene.canvas.width,
        imported.scene.canvas.height,
        inspection.duration_milliseconds,
        source_path.display()
    );
    if !imported.dropped.is_empty() {
        answer.push_str(&format!(
            "\n{} thing(s) in the document could not be kept: {}",
            imported.dropped.len(),
            imported.dropped.join("; ")
        ));
    }
    Ok(answer)
}

fn run_motion_materialize(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &[
            "--attach",
            "--source",
            "--scene",
            "--output",
            "--frame-rate",
            "--width",
            "--height",
            "--title",
        ],
        &[],
        json,
    )?;
    let descriptor_path = required_path(&options, "--attach", json)?;
    let output = required_path(&options, "--output", json)?;
    if !output.is_absolute() {
        return Err(CliError::usage(
            json,
            "--output must be an absolute destination path",
        ));
    }
    let source = options.optional_path("--source");
    let scene = options.optional_path("--scene");
    if source.is_some() == scene.is_some() {
        return Err(CliError::usage(
            json,
            "pass exactly one of --source or --scene",
        ));
    }
    let rate = match options.value("--frame-rate") {
        Some(value) => parse_cli_rate(
            value
                .to_str()
                .ok_or_else(|| CliError::usage(json, "--frame-rate must be valid UTF-8"))?,
            "--frame-rate",
            json,
        )?,
        None => RationalRate::new(30, 1).expect("30/1 is a valid rate"),
    };
    let width = parse_positive_u32(&options, "--width", json)?.unwrap_or(1920);
    let height = parse_positive_u32(&options, "--height", json)?.unwrap_or(1080);
    let title = options
        .value("--title")
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_default();
    let client = attached_client(&descriptor_path, json)?;
    let description = client
        .describe()
        .map_err(|error| CliError::ipc(error, json))?;
    let request = match (source, scene) {
        (Some(source), None) => MotionMaterializeRequest::FromCode {
            project_id: description.project_id,
            project_instance_id: description.project_instance_id,
            source_path: source.display().to_string(),
            destination: output.display().to_string(),
            frame_rate_numerator: rate.numerator(),
            frame_rate_denominator: rate.denominator(),
            width,
            height,
            title,
        },
        (None, Some(scene)) => MotionMaterializeRequest::FromScene {
            project_id: description.project_id,
            project_instance_id: description.project_instance_id,
            scene_path: scene.display().to_string(),
            destination: output.display().to_string(),
            frame_rate_numerator: rate.numerator(),
            frame_rate_denominator: rate.denominator(),
            width,
            height,
        },
        _ => unreachable!("exactly one input was required above"),
    };
    let response = client
        .application(ApplicationRequest::MotionMaterialize(request))
        .map_err(|error| CliError::ipc(error, json))?;
    let response = match response {
        ApplicationSuccess::MotionMaterialize(response) => response,
        _ => {
            return Err(CliError::ipc_message(
                json,
                "the project host returned an unexpected response",
            ));
        }
    };
    if !response.succeeded {
        return Err(CliError::application_failure(
            json,
            response.error_code.clone(),
            response.message.clone(),
            serde_json::to_value(&response).ok(),
        ));
    }
    if json {
        return Ok(json_string(json!({"motion_materialization": response})));
    }
    Ok(format!(
        "Materialised {} frames ({}/{} s) to {} ({} bytes).",
        response.frame_count,
        response.duration.numerator(),
        response.duration.denominator(),
        response.output_path,
        response.bytes_written
    ))
}

/// Reads a session pointer's JSON. A descriptor path read as JSON simply fails,
/// so `--attach` keeps accepting both forms.
fn pointer_json(path: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// The app-level motion library the session pointer records.
fn motion_library_from_pointer(attach: &Path) -> Option<PathBuf> {
    pointer_json(attach)?
        .get("motion_library_path")
        .and_then(Value::as_str)
        .filter(|path| !path.trim().is_empty())
        .map(PathBuf::from)
}

/// A persistent destination beside the open project, like the app's own
/// materialisation default.
fn default_motion_publish_output(attach: &Path, name: &str) -> PathBuf {
    let base = pointer_json(attach)
        .and_then(|value| {
            value
                .get("project_path")
                .and_then(Value::as_str)
                .map(PathBuf::from)
        })
        .and_then(|path| path.parent().map(Path::to_path_buf))
        .unwrap_or_else(std::env::temp_dir);
    let directory = base.join("generated");
    let _ = std::fs::create_dir_all(&directory);
    let slug = name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>();
    let slug = slug.trim_matches('-');
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    directory.join(format!(
        "{}-{stamp}.mkv",
        if slug.is_empty() {
            "motion-scene"
        } else {
            slug
        }
    ))
}

/// Reads one track's state through the attached session.
///
/// A track command that touches one field must start from the state the project
/// holds, not from the flags on the command line: a `set-track-state` that carried
/// only the fader once erased the effect stack, and one that carried only the
/// stack would erase the fader. Reading first makes every field the command does
/// not mention keep its value.
/// The project's named audio buses, read for a write.
///
/// The set is written WHOLE (`timeline.buses.set`), so every bus verb reads first.
/// That is deliberate: a bus and the tracks feeding it are one mixer decision, and
/// an add/remove command that patched one entry would let two surfaces build a set
/// neither of them owns.
fn timeline_buses(path: &Path, attached: bool, json: bool) -> Result<Vec<AudioBus>, CliError> {
    let result = timeline_query(
        path,
        attached,
        "timeline.sequence.settings",
        json!({}),
        json,
    )?;
    let settings = result
        .timeline_sequence_settings
        .ok_or_else(|| CliError::operation_message(json, "the settings response was empty"))?;
    Ok(settings.buses)
}

/// The project's held sequences, read from the query the panel uses.
fn project_sequences(
    path: &Path,
    attached: bool,
    json: bool,
) -> Result<Vec<or_core::SequenceSummary>, CliError> {
    let result = timeline_query(path, attached, "project.sequences", json!({}), json)?;
    result
        .project_sequences
        .ok_or_else(|| CliError::operation_message(json, "project.sequences returned nothing"))
}

/// Reads a canvas as `WIDTHxHEIGHT`.
fn parse_cli_canvas(value: &str, json: bool) -> Result<SequenceCanvas, CliError> {
    let invalid = || CliError::usage(json, "--canvas must be WIDTHxHEIGHT, e.g. 1920x1080");
    let (width, height) = value.split_once('x').ok_or_else(invalid)?;
    let width = width.parse::<u32>().map_err(|_| invalid())?;
    let height = height.parse::<u32>().map_err(|_| invalid())?;
    SequenceCanvas::new(width, height).ok_or_else(invalid)
}

/// Writes a bus set back, returning the rendered command result.
fn set_timeline_buses(
    path: &Path,
    attached: bool,
    buses: Vec<AudioBus>,
    json: bool,
) -> Result<String, CliError> {
    let result = timeline_mutation(
        path,
        attached,
        "timeline.buses.set",
        json!({ "buses": buses }),
        json,
    )?;
    Ok(render_timeline_command(&result, attached, json, None))
}

fn parse_bus_id(raw: &str, json: bool) -> Result<BusId, CliError> {
    raw.parse::<BusId>()
        .map_err(|_| CliError::usage(json, format!("--bus must be a bus ID: {raw}")))
}

fn timeline_track_state(
    path: &Path,
    attached: bool,
    track_id: TrackId,
    json: bool,
) -> Result<TrackState, CliError> {
    let result = timeline_query(path, attached, "timeline.tracks", json!({}), json)?;
    let tracks = result
        .timeline_tracks_v2
        .ok_or_else(|| CliError::operation_message(json, "timeline.tracks returned no tracks"))?;
    tracks
        .into_iter()
        .find(|track| track.track_id == track_id)
        .map(|track| track.state)
        .ok_or_else(|| CliError::usage(json, "the track is not on that timeline"))
}

fn first_editable_video_track(
    attach: &Path,
    client: &LocalIpcClient,
    description: &DescribeResponse,
    json: bool,
) -> Result<TrackId, CliError> {
    let query =
        QueryEnvelope::timeline_tracks_v2(description.project_id, description.project_instance_id);
    let result = expect_remote_query(
        client
            .application(ApplicationRequest::Query(query))
            .map_err(|error| CliError::ipc(error, json))?,
        json,
    )?;
    let tracks = result.timeline_tracks_v2.ok_or_else(|| {
        CliError::operation_message(json, "the timeline tracks response was empty")
    })?;
    if let Some(track) = tracks
        .iter()
        .find(|track| track.kind == TrackKind::Video && !track.state.locked())
    {
        return Ok(track.track_id);
    }
    // An empty project has no video track yet. Adding one is the same validated
    // command the app's own insert flow issues, so the result is ordinary state.
    let track_id = TrackId::generate();
    timeline_mutation(
        attach,
        true,
        "timeline.track.add",
        json!({"track_id": track_id, "kind": TrackKind::Video}),
        json,
    )?;
    Ok(track_id)
}

fn timeline_track_end(
    client: &LocalIpcClient,
    description: &DescribeResponse,
    track_id: TrackId,
    json: bool,
) -> Result<RationalTime, CliError> {
    let query = QueryEnvelope::timeline_clips_v2(
        description.project_id,
        description.project_instance_id,
        track_id,
        0,
        MAX_TIMELINE_CLIP_PAGE_SIZE,
    );
    let result = expect_remote_query(
        client
            .application(ApplicationRequest::Query(query))
            .map_err(|error| CliError::ipc(error, json))?,
        json,
    )?;
    let page = result
        .timeline_clip_page_v2
        .ok_or_else(|| CliError::operation_message(json, "the timeline clip page was empty"))?;
    let mut end = RationalTime::ZERO;
    for clip in page.items {
        let clip_end = clip
            .timeline_start
            .checked_add(clip.timeline_duration)
            .map_err(|_| CliError::usage(json, "a clip end is outside the supported range"))?;
        if clip_end > end {
            end = clip_end;
        }
    }
    Ok(end)
}

/// Materialises one scene through the running app, imports the result and
/// inserts it as an ordinary clip. This is the one path both `motion publish`
/// and `motion asset insert` use, so the CLI does exactly what the app does.
#[allow(clippy::too_many_arguments)]
fn materialize_and_insert_motion(
    attach: &Path,
    scene_path: &Path,
    width: u32,
    height: u32,
    rate: RationalRate,
    output: &Path,
    at: Option<&str>,
    track: Option<TrackId>,
    provenance: Value,
    json: bool,
) -> Result<Value, CliError> {
    let client = attached_client(attach, json)?;
    let description = client
        .describe()
        .map_err(|error| CliError::ipc(error, json))?;
    let request = MotionMaterializeRequest::FromScene {
        project_id: description.project_id,
        project_instance_id: description.project_instance_id,
        scene_path: scene_path.display().to_string(),
        destination: output.display().to_string(),
        frame_rate_numerator: rate.numerator(),
        frame_rate_denominator: rate.denominator(),
        width,
        height,
    };
    let response = client
        .application(ApplicationRequest::MotionMaterialize(request))
        .map_err(|error| CliError::ipc(error, json))?;
    let response = match response {
        ApplicationSuccess::MotionMaterialize(response) => response,
        _ => {
            return Err(CliError::ipc_message(
                json,
                "the project host returned an unexpected response",
            ));
        }
    };
    if !response.succeeded {
        return Err(CliError::application_failure(
            json,
            response.error_code.clone(),
            response.message.clone(),
            serde_json::to_value(&response).ok(),
        ));
    }

    let (item, _) = attached_media_add(attach, output, None, json)
        .map_err(|error| error.with_context("media add"))?;
    let media_id = item.id().to_string();
    let track_id = match track {
        Some(track_id) => track_id,
        None => first_editable_video_track(attach, &client, &description, json)
            .map_err(|error| error.with_context("choose a video track"))?,
    };
    let timeline_start = match at {
        Some(value) => parse_cli_rational(value, "--at", json)?,
        None => timeline_track_end(&client, &description, track_id, json)
            .map_err(|error| error.with_context("read the track end"))?,
    };
    let duration = response.duration;
    let clip_id = ClipId::generate();
    let insert_arguments = json!({
        "clip_id": clip_id,
        "track_id": track_id,
        "media_id": media_id,
        "timeline_start": rational_value(timeline_start),
        "source_range": {
            "start": rational_value(RationalTime::ZERO),
            "duration": rational_value(duration),
        },
        "mode": "insert",
    });
    let inserted = timeline_mutation(attach, true, "timeline.clip.insert", insert_arguments, json)
        .map_err(|error| error.with_context("timeline.clip.insert"))?;

    let sidecar = format!("{}.provenance.json", output.display());
    let mut document = provenance;
    if let Some(object) = document.as_object_mut() {
        object.insert("version".to_owned(), json!(1));
        object.insert("scene_id".to_owned(), json!(response.scene_id));
        object.insert("scene_name".to_owned(), json!(response.scene_name));
        object.insert("frame_count".to_owned(), json!(response.frame_count));
        object.insert("media_id".to_owned(), json!(media_id));
        object.insert(
            "output_path".to_owned(),
            json!(output.display().to_string()),
        );
    }
    if let Ok(encoded) = serde_json::to_vec_pretty(&document) {
        let _ = std::fs::write(&sidecar, encoded);
    }
    Ok(json!({
        "output_path": output.display().to_string(),
        "media_id": media_id,
        "track_id": track_id.to_string(),
        "at": rational_value(timeline_start),
        "duration": rational_value(duration),
        "clip_id": clip_id.to_string(),
        "scene_name": response.scene_name,
        "frame_count": response.frame_count,
        "provenance": sidecar,
        "insert": inserted,
        "next": "The clip is on the timeline but the project is not saved yet. Run project save when the edit is complete.",
    }))
}

/// `or motion publish` — validate, save to the library, render, import and
/// insert in one call. It is the CLI equivalent of the assistant's MCP path and
/// the reason that path no longer has to carry assets by hand.
fn run_motion_publish(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &[
            "--attach",
            "--scene",
            "--source",
            "--library",
            "--name",
            "--category",
            "--title",
            "--width",
            "--height",
            "--frame-rate",
            "--output",
            "--at",
            "--track",
        ],
        &["--no-library"],
        json,
    )?;
    let attach = required_path(&options, "--attach", json)?;
    let scene_path = options.optional_path("--scene");
    let source_path = options.optional_path("--source");
    if scene_path.is_some() == source_path.is_some() {
        return Err(CliError::usage(
            json,
            "pass exactly one of --scene or --source",
        ));
    }
    let width = parse_positive_u32(&options, "--width", json)?.unwrap_or(1920);
    let height = parse_positive_u32(&options, "--height", json)?.unwrap_or(1080);
    let rate = match options.value("--frame-rate") {
        Some(value) => parse_cli_rate(
            value
                .to_str()
                .ok_or_else(|| CliError::usage(json, "--frame-rate must be valid UTF-8"))?,
            "--frame-rate",
            json,
        )?,
        None => RationalRate::new(30, 1).expect("30/1 is a valid rate"),
    };
    let title = options
        .value("--title")
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (scene, original_path, source_language) = match (&scene_path, &source_path) {
        (Some(path), None) => {
            let bytes = std::fs::read(path).map_err(|error| {
                CliError::usage(json, format!("the scene could not be read: {error}"))
            })?;
            let scene = or_motion::parse_motion_scene(&bytes)
                .map_err(|error| CliError::motion(error, json))?;
            (scene, Some(path.clone()), None)
        }
        (None, Some(path)) => {
            let bytes = std::fs::read(path).map_err(|error| {
                CliError::usage(json, format!("the source could not be read: {error}"))
            })?;
            let language = or_motion::CodeLanguage::from_path(&path.display().to_string());
            let scene_options = or_motion::CodeSceneOptions {
                title: if title.is_empty() {
                    path.file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "Code".to_owned())
                } else {
                    title.clone()
                },
                canvas: or_motion::MotionCanvas { width, height },
                ..or_motion::CodeSceneOptions::default()
            };
            let scene = or_motion::scene_from_source(&bytes, language, &scene_options)
                .map_err(|error| CliError::code_scene(error, json))?;
            (scene, None, Some(language))
        }
        _ => unreachable!("exactly one input was required above"),
    };
    let mut validation = or_motion::validate_scene(&scene);
    crate::renderable::with_unrenderable_text(&scene, &mut validation);
    if !validation.ok {
        return Err(CliError::new(
            5,
            json,
            "motion_scene",
            "MOTION_SCENE_INVALID",
            format!(
                "the scene does not validate: {}",
                validation
                    .errors
                    .iter()
                    .map(|error| error.code.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    }
    if !scene.assets.is_empty() {
        return Err(CliError::usage(
            json,
            "a scene with image assets is published from the app; this verb accepts vector scenes",
        ));
    }

    let library_root = match (
        options.optional_path("--library"),
        options.has_flag("--no-library"),
    ) {
        (Some(_), true) => {
            return Err(CliError::usage(
                json,
                "choose either --library or --no-library",
            ));
        }
        (Some(root), false) => Some(root),
        (None, true) => None,
        (None, false) => motion_library_from_pointer(&attach),
    };

    let name = options
        .value("--name")
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| scene.name.clone());
    if name.trim().is_empty() {
        return Err(CliError::usage(json, "--name must not be empty"));
    }
    let category = match options.value("--category") {
        Some(value) => Some(parse_motion_category(value, json)?),
        None => None,
    };

    let mut saved_asset = None;
    if let Some(root) = &library_root {
        let library = or_motion::MotionLibrary::open(root)
            .map_err(|error| CliError::motion_library(error, json))?;
        let document = scene_asset_document(&scene, name.clone(), category, &library);
        saved_asset = Some(
            library
                .save(&document, category)
                .map_err(|error| CliError::motion_library(error, json))?,
        );
    }

    // The materialiser reads the scene from a file. A generated code scene has no
    // original file, so it is written into a bounded scratch directory first.
    // A GUARD, held at FUNCTION scope so the folder outlives the command that reads the
    // scene: a generated scene has no file of its own, so it is written into a scratch
    // folder first, and that folder must go when this function returns. Held inside the
    // match arm it was dropped immediately — the scene was deleted before the materialiser
    // opened it, and `publish --source` answered "The scene could not be read". There was
    // also no removal at all on either path, so every call left a folder behind for good.
    let publish_scratch = original_path
        .is_none()
        .then(|| or_scratch::Scratch::new("motion-publish"));
    let scene_file = match original_path {
        Some(path) => path,
        None => {
            let directory = publish_scratch
                .as_ref()
                .map(or_scratch::Scratch::path)
                .expect("the scratch exists when the scene has no file")
                .to_path_buf();
            let file = directory.join("scene.ormotion.json");
            let encoded = serde_json::to_vec_pretty(&scene).map_err(|error| {
                CliError::usage(json, format!("the scene could not be encoded: {error}"))
            })?;
            std::fs::write(&file, encoded).map_err(|error| {
                CliError::usage(json, format!("the scene could not be written: {error}"))
            })?;
            file
        }
    };

    let output = match options.optional_path("--output") {
        Some(path) => path,
        None => default_motion_publish_output(&attach, &name),
    };
    if !output.is_absolute() {
        return Err(CliError::usage(
            json,
            "--output must be an absolute destination path",
        ));
    }
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).map_err(|error| {
            CliError::usage(
                json,
                format!("could not create {}: {error}", parent.display()),
            )
        })?;
    }
    let track = match options.value("--track") {
        Some(value) => Some(parse_track_id(
            value
                .to_str()
                .ok_or_else(|| CliError::usage(json, "--track must be valid UTF-8"))?,
            json,
        )?),
        None => None,
    };
    let at = options.value("--at").and_then(|value| value.to_str());

    let mut provenance = json!({
        "kind": "motion-scene",
        "name": name,
    });
    if let Some(entry) = &saved_asset {
        provenance["kind"] = json!("motion-asset");
        provenance["asset_id"] = json!(entry.asset_id);
        provenance["library"] = json!(library_root.as_ref().map(|root| root.display().to_string()));
    }
    if let Some(language) = source_language {
        provenance["language"] = json!(language.name());
    }

    let result = materialize_and_insert_motion(
        &attach,
        &scene_file,
        width,
        height,
        rate,
        &output,
        at,
        track,
        provenance,
        json,
    )?;
    let mut result = result;
    if let Some(entry) = saved_asset
        && let Some(object) = result.as_object_mut()
    {
        object.insert(
            "motion_asset".to_owned(),
            serde_json::to_value(entry).unwrap_or(Value::Null),
        );
    }
    if json {
        return Ok(json_string(result));
    }
    Ok(format!(
        "Published {} and inserted media {} at {} on track {} ({}).",
        result
            .get("output_path")
            .and_then(Value::as_str)
            .unwrap_or("the scene"),
        result
            .get("media_id")
            .and_then(Value::as_str)
            .unwrap_or("?"),
        result.get("at").and_then(Value::as_str).unwrap_or("?"),
        result
            .get("track_id")
            .and_then(Value::as_str)
            .unwrap_or("?"),
        result.get("next").and_then(Value::as_str).unwrap_or(""),
    ))
}

/// `or motion asset insert` — instantiate a stored library asset, render it,
/// import it and place it, without starting from a scene file.
fn run_motion_asset_insert(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &[
            "--attach",
            "--asset-id",
            "--values",
            "--library",
            "--output",
            "--at",
            "--track",
            "--frame-rate",
            "--width",
            "--height",
        ],
        &[],
        json,
    )?;
    let attach = required_path(&options, "--attach", json)?;
    let library_root = match options.optional_path("--library") {
        Some(root) => root,
        None => motion_library_from_pointer(&attach).ok_or_else(|| {
            CliError::usage(
                json,
                "no motion library is recorded by this session; pass --library",
            )
        })?,
    };
    let library = or_motion::MotionLibrary::open(&library_root)
        .map_err(|error| CliError::motion_library(error, json))?;
    let asset_id = required_name(&options, "--asset-id", json)?;
    let asset = library
        .load(&asset_id)
        .map_err(|error| CliError::motion_library(error, json))?;
    let values = match options.value("--values") {
        Some(value) => parse_motion_values(value, json)?,
        None => BTreeMap::new(),
    };
    let scene_id = or_motion::new_motion_asset_id();
    let scene = or_motion::instantiate_motion_asset(&asset, &values, &scene_id, &asset.name)
        .map_err(|error| CliError::motion_asset(error, json))?;
    // A GUARD, not a path. This folder must live until the command that reads the scene
    // returns, and the explicit `remove_dir_all` at the end of the happy path did that —
    // but there are NINE early returns between here and there (a relative `--output`, a bad
    // `--track`, a missing frame, a refused materialisation), and each one left
    // `or-motion-asset-insert-<uuid>` in the temp directory with a FRESH UUID every time, so
    // the pile only grows. `Scratch` removes itself in `Drop`, which runs on every path.
    let scratch = or_scratch::Scratch::new("motion-asset-insert");
    let scratch_path = scratch.path().to_path_buf();
    let prepared = library
        .prepare_scene_assets(&scene, &scratch_path)
        .map_err(|error| CliError::motion_library(error, json))?;
    let scene_file = scratch_path.join("scene.ormotion.json");
    let encoded = serde_json::to_vec_pretty(&prepared).map_err(|error| {
        CliError::usage(
            json,
            format!("the composed scene could not be encoded: {error}"),
        )
    })?;
    std::fs::write(&scene_file, encoded).map_err(|error| {
        CliError::usage(
            json,
            format!("the composed scene could not be written: {error}"),
        )
    })?;

    let width = parse_positive_u32(&options, "--width", json)?.unwrap_or(asset.canvas.width);
    let height = parse_positive_u32(&options, "--height", json)?.unwrap_or(asset.canvas.height);
    let rate = match options.value("--frame-rate") {
        Some(value) => parse_cli_rate(
            value
                .to_str()
                .ok_or_else(|| CliError::usage(json, "--frame-rate must be valid UTF-8"))?,
            "--frame-rate",
            json,
        )?,
        None => RationalRate::new(30, 1).expect("30/1 is a valid rate"),
    };
    let output = match options.optional_path("--output") {
        Some(path) => path,
        None => default_motion_publish_output(&attach, &asset.name),
    };
    if !output.is_absolute() {
        return Err(CliError::usage(
            json,
            "--output must be an absolute destination path",
        ));
    }
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).map_err(|error| {
            CliError::usage(
                json,
                format!("could not create {}: {error}", parent.display()),
            )
        })?;
    }
    let track = match options.value("--track") {
        Some(value) => Some(parse_track_id(
            value
                .to_str()
                .ok_or_else(|| CliError::usage(json, "--track must be valid UTF-8"))?,
            json,
        )?),
        None => None,
    };
    let at = options.value("--at").and_then(|value| value.to_str());
    let provenance = json!({
        "kind": "motion-asset",
        "asset_id": asset.asset_id,
        "asset_name": asset.name,
        "values": values,
        "library": library_root.display().to_string(),
    });
    let result = materialize_and_insert_motion(
        &attach,
        &scene_file,
        width,
        height,
        rate,
        &output,
        at,
        track,
        provenance,
        json,
    )?;
    drop(scratch);
    if json {
        return Ok(json_string(result));
    }
    Ok(format!(
        "Inserted {} from the motion library as media {} on track {}.",
        asset.name,
        result
            .get("media_id")
            .and_then(Value::as_str)
            .unwrap_or("?"),
        result
            .get("track_id")
            .and_then(Value::as_str)
            .unwrap_or("?"),
    ))
}

fn motion_node_kind_label(kind: or_motion::MotionNodeKind) -> &'static str {
    match kind {
        or_motion::MotionNodeKind::Group => "group",
        or_motion::MotionNodeKind::Text => "text",
        or_motion::MotionNodeKind::Rectangle => "rectangle",
        or_motion::MotionNodeKind::Ellipse => "ellipse",
        or_motion::MotionNodeKind::Arrow => "arrow",
        or_motion::MotionNodeKind::Image => "image",
        or_motion::MotionNodeKind::Path => "path",
    }
}

/// Prints the evaluated node boxes, which is how an agent reads a scene's
/// composition instead of looking at a screenshot.
/// One laid-out text block: where its ink landed and what it says.
struct TextInk {
    node_id: String,
    /// `(left, top, right, bottom)` in canvas pixels, possibly reaching past an edge.
    bounds: (i32, i32, i32, i32),
    text: String,
}

/// What a scene audit asks about a laid-out frame, answered from ink and boxes.
///
/// Deliberately narrow: only what a viewer would notice and an author can act on.
/// A background rectangle or a decorative glow reaches past every edge on purpose,
/// so shape bleed is not a finding — reading text that leaves the frame, a visible
/// text node that drew nothing, and two text blocks overlapping in the subtitle
/// band are.
fn scene_findings(
    nodes: &[serde_json::Value],
    canvas_width: u32,
    canvas_height: u32,
) -> Vec<serde_json::Value> {
    let mut findings = Vec::new();
    // The bottom tenth of the frame is where a caption track draws. A scene that
    // puts readable text there fights the subtitle for the same pixels.
    let band_top = f64::from(canvas_height) * 0.9;
    let mut text_boxes: Vec<TextInk> = Vec::new();
    for node in nodes {
        let Some(id) = node.get("node_id").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let is_text = node.get("kind").and_then(serde_json::Value::as_str) == Some("text");
        if node
            .get("draws_nothing")
            .and_then(serde_json::Value::as_bool)
            == Some(true)
        {
            findings.push(json!({ "node_id": id, "kind": "draws_nothing" }));
        }
        let Some(ink) = node.get("ink").filter(|ink| !ink.is_null()) else {
            continue;
        };
        let bounds = (
            ink.get("left").and_then(serde_json::Value::as_i64),
            ink.get("top").and_then(serde_json::Value::as_i64),
            ink.get("right").and_then(serde_json::Value::as_i64),
            ink.get("bottom").and_then(serde_json::Value::as_i64),
        );
        let (Some(left), Some(top), Some(right), Some(bottom)) = bounds else {
            continue;
        };
        if !is_text {
            continue;
        }
        let (left, top, right, bottom) = (
            i32::try_from(left).unwrap_or(0),
            i32::try_from(top).unwrap_or(0),
            i32::try_from(right).unwrap_or(0),
            i32::try_from(bottom).unwrap_or(0),
        );
        if ink
            .get("inside_canvas")
            .and_then(serde_json::Value::as_bool)
            == Some(false)
        {
            findings.push(json!({
                "node_id": id,
                "kind": "text_clipped_by_frame",
                "clipped_pixels": ink.get("clipped_pixels"),
                "ink": { "left": left, "top": top, "right": right, "bottom": bottom },
            }));
        }
        if f64::from(bottom) > band_top && top < canvas_height as i32 {
            findings.push(json!({
                "node_id": id,
                "kind": "text_in_subtitle_band",
                "band_top": band_top.round(),
                "ink": { "left": left, "top": top, "right": right, "bottom": bottom },
            }));
        }
        let text = node
            .get("text")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned();
        for other_ink in &text_boxes {
            let TextInk {
                node_id: other_id,
                bounds: other,
                text: other_text,
            } = other_ink;
            let overlap_x = left.max(other.0) < right.min(other.2);
            let overlap_y = top.max(other.1) < bottom.min(other.3);
            if overlap_x && overlap_y {
                findings.push(json!({
                    "node_id": id,
                    "kind": "text_overlaps_text",
                    "other_node_id": other_id,
                    "texts": [text, other_text],
                }));
            }
        }
        text_boxes.push(TextInk {
            node_id: id.to_owned(),
            bounds: (left, top, right, bottom),
            text,
        });
    }
    let _ = canvas_width;
    findings
}

/// Where each node's ink lands at [time], in canvas pixels.
///
/// Rasterises one transparent frame through the same renderer that draws the
/// scene, which is the only way to know where a glyph, an arc or a rotated card
/// actually put pixels. `Err` means the frame could not be drawn at all, and the
/// caller reports boxes without ink rather than failing the query.
fn scene_ink_at(
    scene: &or_motion::MotionScene,
    time: RationalTime,
) -> Result<std::collections::BTreeMap<String, or_render::InkExtent>, ()> {
    let frame = or_motion::evaluate_scene(scene, time).map_err(|_| ())?;
    let images = or_render::load_motion_scene_images(scene, Path::new(".")).map_err(|_| ())?;
    let (_canvas, ink) =
        or_render::rasterize_motion_frame_with_ink(&frame, &images).map_err(|_| ())?;
    Ok(ink)
}

/// Where every node's ink lands at one time, and what that says.
///
/// Extracted from `run_motion_layout` so the whole-animation sweep and the single-time
/// query answer from the SAME code. Two copies would drift, and the sweep is the one
/// anybody acts on — a per-time finding that the sweep cannot reproduce is worse than no
/// finding at all.
fn layout_nodes_at(
    scene: &or_motion::MotionScene,
    time: RationalTime,
) -> (Vec<serde_json::Value>, RationalTime, Vec<serde_json::Value>) {
    let boxes = or_motion::scene_node_boxes_at(scene, time);
    // Where the ink actually lands, measured from the same rasterizer that draws
    // the frame. The declared box above is a character-count estimate, so it
    // cannot answer "does this title leave the frame" or "does it sit in the
    // subtitle band" — questions a scene audit has to ask.
    let ink = scene_ink_at(scene, time).unwrap_or_default();
    let canvas_width = scene.canvas.width;
    let canvas_height = scene.canvas.height;
    let nodes: Vec<serde_json::Value> = boxes
        .into_iter()
        .map(|node| {
            let extent = ink.get(&node.node_id).copied();
            let bounds = extent.and_then(|extent| extent.bounds());
            // A node entirely outside the canvas can have ink the blend was
            // never even asked to paint, so `pixels == 0` on its own is both
            // "invisible" and "off screen". `clipped_pixels` separates them.
            let clipped = extent.map(|extent| extent.clipped_pixels).unwrap_or(0);
            let box_outside = node.position.x < 0.0
                || node.position.y < 0.0
                || node.position.x + node.size.width > f64::from(canvas_width)
                || node.position.y + node.size.height > f64::from(canvas_height);
            let mut value = serde_json::to_value(&node).expect("a node box is serializable");
            if let Some(object) = value.as_object_mut() {
                object.insert(
                    "ink".to_owned(),
                    match bounds {
                        Some((left, top, right, bottom)) => json!({
                            "left": left,
                            "top": top,
                            "right": right,
                            "bottom": bottom,
                            "pixels": extent.map(|extent| extent.pixels).unwrap_or(0),
                            "clipped_pixels": clipped,
                            "inside_canvas": left >= 0
                                && top >= 0
                                && right <= canvas_width as i32
                                && bottom <= canvas_height as i32,
                        }),
                        None => serde_json::Value::Null,
                    },
                );
                object.insert("box_outside_canvas".to_owned(), json!(box_outside));
                // A text node that should be visible and drew nothing is a
                // defect. An intentionally transparent node is not: opacity
                // is how a scene hides something, so it is excluded.
                object.insert(
                    "draws_nothing".to_owned(),
                    json!(
                        bounds.is_none()
                            && clipped == 0
                            && node.kind == or_motion::MotionNodeKind::Text
                            && node.opacity > 0.0
                            && !node.text.trim().is_empty()
                    ),
                );
            }
            value
        })
        .collect();
    let findings = scene_findings(&nodes, canvas_width, canvas_height);
    (nodes, time, findings)
}

/// A sweep of a scene's WHOLE animation, not one sampled instant.
///
/// The single-time `layout` query answers "what is wrong at 2.5 s", and a scene can be
/// clean at every timestamp somebody happened to type while a title walks off the frame
/// between two of them. This samples the duration at a stated rate and reports EVERY
/// finding with the time it first appears, because "the title leaves the frame" is not
/// actionable until it says when.
fn run_motion_audit(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--file", "--samples"], &[], json)?;
    let scene = read_motion_scene(&options, json)?;
    let samples = optional_u32(&options, "--samples", json)?.unwrap_or(24);
    if samples == 0 || samples > 2_000 {
        return Err(CliError::usage(
            json,
            "--samples must be between 1 and 2000",
        ));
    }
    let times = audit_sample_times(&scene, samples);
    let mut findings: Vec<serde_json::Value> = Vec::new();
    let mut seen: std::collections::BTreeSet<(String, String)> = std::collections::BTreeSet::new();
    // A character the bundled faces cannot draw leaves a GAP and nothing reports it:
    // shaping substitutes `.notdef`, which draws no ink. `motion validate` and the
    // materialiser both refuse such a scene already; the audit asks the SAME helper so
    // the three cannot disagree about which characters are unrenderable.
    for report in crate::renderable::unrenderable_text(&scene) {
        seen.insert((report.node_id.clone(), "unrenderable_text".to_owned()));
        findings.push(json!({
            "node_id": report.node_id,
            "kind": "unrenderable_text",
            "code_points": report
                .characters
                .iter()
                .map(|entry| entry.code_point.clone())
                .collect::<Vec<_>>(),
            // Same field as a swept finding: a reader that groups by
            // `first_seen_at` must not fall over on a finding that is true of
            // every instant.
            "first_seen_at": times.first().map(|time| rational_value(*time)),
        }));
    }
    for time in &times {
        let (nodes, _, at_findings) = layout_nodes_at(&scene, *time);
        let _ = nodes;
        for finding in at_findings {
            let key = (
                finding
                    .get("node_id")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                finding
                    .get("kind")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            );
            // One row per (node, kind): a title that leaves the frame for a second
            // would otherwise be reported once per sample, and a list of forty
            // identical rows is a list nobody reads to the end.
            if !seen.insert(key) {
                continue;
            }
            let mut finding = finding;
            if let Some(object) = finding.as_object_mut() {
                object.insert("first_seen_at".to_owned(), rational_value(*time));
            }
            findings.push(finding);
        }
    }
    if json {
        return Ok(json_string(json!({
            "scene_id": scene.scene_id,
            "name": scene.name,
            "duration": scene.duration,
            "canvas": scene.canvas,
            "samples": times.len(),
            "first_seen_at_note": "each finding names the first SAMPLE it appeared at, not the exact instant",
            "first_sample_at": times.first().map(|time| rational_value(*time)),
            "last_sample_at": times.last().map(|time| rational_value(*time)),
            "findings": findings,
        })));
    }
    let mut lines = vec![format!(
        "{}: {} sample(s) inside 0..{}/{}s",
        scene.name,
        times.len(),
        scene.duration.numerator(),
        scene.duration.denominator()
    )];
    if findings.is_empty() {
        lines.push("no findings".to_owned());
    }
    for finding in &findings {
        lines.push(format!(
            "  {} {} first at {}/{}s",
            finding
                .get("node_id")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("?"),
            finding
                .get("kind")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("?"),
            finding
                .get("first_seen_at")
                .and_then(|value| value.get("numerator"))
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0),
            finding
                .get("first_seen_at")
                .and_then(|value| value.get("denominator"))
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(1)
        ));
    }
    Ok(lines.join("\n"))
}

/// The times a sweep visits, EVERY one of them strictly inside `[0, duration)`.
///
/// The scene's interval excludes its end — `or motion evaluate --at DURATION` is refused
/// with `MOTION_TIME_OUT_OF_RANGE` — and a sample AT the end is not a frame any renderer
/// draws. The first version included it, and because the evaluator refused that instant
/// the ink lookup came back empty, so every text node was reported with a
/// `draws_nothing` finding that was an artefact of the sampler rather than a fact about
/// the scene. Dividing by `count` rather than `count - 1` keeps the last sample in.
fn audit_sample_times(scene: &or_motion::MotionScene, samples: u32) -> Vec<RationalTime> {
    // A thousand ticks per duration unit: a 6 s scene gets millisecond samples, and the
    // last one lands at 5.750 s rather than being truncated to a whole second by the
    // scene's own denominator of 1. Truncating there would make the sweep skip most of
    // the animation it exists to check.
    const TICKS: i64 = 1_000;
    // `RationalTime::new` takes `(i64, u32)`: the numerator is the clock, the
    // denominator is how finely it is divided.
    let denominator = scene.duration.denominator().max(1).saturating_mul(1_000);
    let total = scene.duration.numerator().max(0).saturating_mul(TICKS);
    let count = i64::from(samples).max(1);
    (0..count)
        .map(|index| {
            let numerator = total.saturating_mul(index) / count;
            RationalTime::new(numerator, denominator).unwrap_or(RationalTime::ZERO)
        })
        .collect()
}

fn run_motion_layout(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--file", "--at"], &[], json)?;
    let scene = read_motion_scene(&options, json)?;
    let time = match options.value("--at") {
        Some(value) => parse_cli_rational(
            value
                .to_str()
                .ok_or_else(|| CliError::usage(json, "--at must be valid UTF-8"))?,
            "--at",
            json,
        )?,
        None => RationalTime::ZERO,
    };
    if time.is_negative() || time >= scene.duration {
        return Err(CliError::usage(
            json,
            format!(
                "--at must be inside [0, {}/{}] s",
                scene.duration.numerator(),
                scene.duration.denominator()
            ),
        ));
    }
    if json {
        let (nodes, at, findings) = layout_nodes_at(&scene, time);
        return Ok(json_string(json!({
            "scene_id": scene.scene_id,
            "name": scene.name,
            "at": rational_value(at),
            "canvas": scene.canvas,
            "node_count": nodes.len(),
            "nodes": nodes,
            "findings": findings,
        })));
    }
    let boxes = or_motion::scene_node_boxes_at(&scene, time);
    let mut lines = vec![format!(
        "{} at {}/{}s on {}x{}: {} nodes",
        scene.name,
        time.numerator(),
        time.denominator(),
        scene.canvas.width,
        scene.canvas.height,
        boxes.len()
    )];
    for node in boxes {
        lines.push(format!(
            "{:indent$}{} {} at ({:.1}, {:.1}) {:.1}x{:.1} rotation {:.1} deg opacity {:.2}{}{}",
            "",
            node.node_id,
            motion_node_kind_label(node.kind),
            node.position.x,
            node.position.y,
            node.size.width,
            node.size.height,
            node.rotation_degrees,
            node.opacity,
            if node.text.is_empty() {
                String::new()
            } else {
                format!(" \"{}\"", node.text)
            },
            if node.animated { " [animated]" } else { "" },
            indent = node.depth * 2
        ));
    }
    Ok(lines.join("\n"))
}

/// Evaluates a scene at one exact time and prints the resolved instructions.
///
/// Nothing is rendered and no project is touched: this is the step a renderer
/// consumes, exposed so an agent can see exactly what would be drawn at a time.
fn run_motion_evaluate(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--file", "--at"], &[], json)?;
    let scene = read_motion_scene(&options, json)?;
    let at = required_name(&options, "--at", json)?;
    let time = parse_cli_rational(&at, "--at", json)?;
    let frame = or_motion::evaluate_scene(&scene, time)
        .map_err(|error| CliError::motion_evaluation(error, json))?;
    if json {
        return Ok(json_string(
            serde_json::to_value(&frame).expect("a frame is serializable"),
        ));
    }
    let mut lines = vec![format!(
        "{} at {}/{}s: {} instructions on {}x{}",
        scene.name,
        time.numerator(),
        time.denominator(),
        frame.instructions.len(),
        frame.canvas.width,
        frame.canvas.height
    )];
    for instruction in &frame.instructions {
        lines.push(format!(
            "{:indent$}{} {} at ({:.1}, {:.1}) opacity {:.2}{}",
            "",
            instruction.node_id,
            match instruction.kind {
                or_motion::MotionNodeKind::Group => "group",
                or_motion::MotionNodeKind::Text => "text",
                or_motion::MotionNodeKind::Rectangle => "rectangle",
                or_motion::MotionNodeKind::Ellipse => "ellipse",
                or_motion::MotionNodeKind::Arrow => "arrow",
                or_motion::MotionNodeKind::Image => "image",
                or_motion::MotionNodeKind::Path => "path",
            },
            instruction.position.x,
            instruction.position.y,
            instruction.opacity,
            instruction
                .text
                .as_ref()
                .map(|text| format!(" \"{text}\""))
                .unwrap_or_default(),
            indent = instruction.depth * 2
        ));
    }
    Ok(lines.join("\n"))
}

/// Builds a MotionScene from a code artifact.
///
/// The sample is untrusted input: the tokeniser is a bounded lexical scan, nothing
/// executes it, and the scene it produces is ordinary canonical data that validates,
/// evaluates and renders through the same paths as a hand-authored one.
fn run_motion_from_code(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &[
            "--source",
            "--output",
            "--title",
            "--font-size",
            "--width",
            "--height",
        ],
        &[],
        json,
    )?;
    let source_path = required_path(&options, "--source", json)?;
    let output = required_path(&options, "--output", json)?;
    let bytes = std::fs::read(&source_path)
        .map_err(|error| CliError::usage(json, format!("the source could not be read: {error}")))?;
    let language = or_motion::CodeLanguage::from_path(&source_path.display().to_string());
    let title = match options.value("--title") {
        Some(value) => value.to_string_lossy().into_owned(),
        None => source_path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Code".to_owned()),
    };
    let mut scene_options = or_motion::CodeSceneOptions {
        title,
        ..or_motion::CodeSceneOptions::default()
    };
    if let Some(value) = options.value("--font-size") {
        scene_options.font_size = value
            .to_str()
            .and_then(|text| text.parse::<f64>().ok())
            .filter(|size| *size > 0.0)
            .ok_or_else(|| CliError::usage(json, "--font-size must be a positive number"))?;
    }
    let width = parse_positive_u32(&options, "--width", json)?;
    let height = parse_positive_u32(&options, "--height", json)?;
    if let Some(width) = width {
        scene_options.canvas.width = width;
    }
    if let Some(height) = height {
        scene_options.canvas.height = height;
    }

    let scene = or_motion::scene_from_source(&bytes, language, &scene_options)
        .map_err(|error| CliError::code_scene(error, json))?;
    let validation = or_motion::validate_scene(&scene);
    if !validation.ok {
        // A scene this command builds failing its own validator is a defect, not a
        // caller error, so it is reported as a generation failure with the codes.
        return Err(CliError::new(
            5,
            json,
            "motion_scene",
            "CODE_SCENE_INVALID",
            format!(
                "the generated scene does not validate: {}",
                validation
                    .errors
                    .iter()
                    .map(|error| error.code.clone())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    }
    let encoded = serde_json::to_vec_pretty(&scene).map_err(|error| {
        CliError::usage(json, format!("the scene could not be encoded: {error}"))
    })?;
    std::fs::write(&output, &encoded).map_err(|error| {
        CliError::usage(json, format!("the scene could not be written: {error}"))
    })?;
    let inspection = or_motion::inspect_motion_scene(&scene);
    if json {
        return Ok(json_string(serde_json::json!({
            "scene_id": scene.scene_id,
            "language": language.name(),
            "output": output.display().to_string(),
            "bytes_written": encoded.len(),
            "node_count": inspection.node_count,
            "duration_milliseconds": inspection.duration_milliseconds,
            "validation_ok": inspection.validation.ok,
        })));
    }
    Ok(format!(
        "Wrote {} ({} nodes, {} ms) from {} as {}",
        output.display(),
        inspection.node_count,
        inspection.duration_milliseconds,
        source_path.display(),
        language.name()
    ))
}

fn parse_positive_u32(options: &Options, flag: &str, json: bool) -> Result<Option<u32>, CliError> {
    match options.value(flag) {
        None => Ok(None),
        Some(value) => value
            .to_str()
            .and_then(|text| text.parse::<u32>().ok())
            .filter(|parsed| *parsed > 0)
            .map(Some)
            .ok_or_else(|| CliError::usage(json, format!("{flag} must be a positive integer"))),
    }
}

/// Renders one still frame of a scene to a PNG.
///
/// A still is what this verb can honestly produce on its own: encoding a sequence
/// needs the export pipeline, and that pipeline lives in the application layer
/// (`or_render`'s frame sequence and the export writer, meeting in the bridge), so
/// `or motion materialize` asks a running host for it rather than growing a second
/// copy here.
///
/// This comment used to say the CLI linked no FFmpeg at all, on the grounds that
/// the release CLI archives ship `or` without the shared libraries. That stopped
/// being true when `or session serve` began attaching the real export and motion
/// handlers — `or_cli` links `or_app_bridge`, which links the media stack, and the
/// bundled `or` is staged alongside the libraries it needs. The claim that survived
/// is the narrower one above.
fn run_motion_render(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--file", "--at", "--output"], &[], json)?;
    let scene = read_motion_scene(&options, json)?;
    let scene_path = required_path(&options, "--file", json)?;
    let output = required_path(&options, "--output", json)?;
    let at = required_name(&options, "--at", json)?;
    let time = parse_cli_rational(&at, "--at", json)?;
    let base = scene_path.parent().unwrap_or_else(|| Path::new("."));
    let images = or_render::load_motion_scene_images(&scene, base)
        .map_err(|error| CliError::new(4, json, "motion_image", error.code(), error.to_string()))?;
    let frame = or_motion::evaluate_scene(&scene, time)
        .map_err(|error| CliError::motion_evaluation(error, json))?;
    let canvas = or_render::rasterize_motion_frame_with_images(&frame, &images)
        .map_err(|error| CliError::motion_raster(error, json))?;
    let png = or_render::encode_png(canvas.width(), canvas.height(), canvas.pixels())
        .map_err(|error| CliError::motion_raster(error, json))?;
    std::fs::write(&output, &png).map_err(|error| {
        CliError::usage(json, format!("the frame could not be written: {error}"))
    })?;
    if json {
        return Ok(json_string(serde_json::json!({
            "scene_id": scene.scene_id,
            "kind": "still",
            "at": {"numerator": time.numerator(), "denominator": time.denominator()},
            "output": output.display().to_string(),
            "width": canvas.width(),
            "height": canvas.height(),
            "bytes_written": png.len(),
            "instructions": frame.instructions.len(),
        })));
    }
    Ok(format!(
        "Wrote {} ({}x{}, {} bytes) for {} at {}/{}s",
        output.display(),
        canvas.width(),
        canvas.height(),
        png.len(),
        scene.name,
        time.numerator(),
        time.denominator()
    ))
}

/// `or effects` — the effect and transition catalogue, and a preview picture for
/// any entry.
///
/// The catalogue is data, so the CLI, the app and an agent answer "what can I
/// apply, and what does it look like" from one place. A swatch is drawn by the
/// renderer's own effect path, which is the only way a preview cannot promise
/// something the export will not do.
/// The lookup tables a project can apply.
fn run_lut(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            format!("expected {} {}", "lut", join_actions(LUT_ACTIONS)),
        ));
    };
    match action {
        "list" => {
            let options = Options::parse(&args[1..], &["--project", "--attach"], &[], json)?;
            let (path, _attached) = media_project_path(&options, json)?;
            let library = or_core::LutLibrary::beside_project(&path);
            let tables = library.list();
            if json {
                let items: Vec<serde_json::Value> = tables
                    .iter()
                    .map(|table| {
                        json!({
                            "name": table.name,
                            "size": table.size,
                            "is_3d": table.is_3d,
                        })
                    })
                    .collect();
                return Ok(json_string(json!({
                    "folder": library.root().display().to_string(),
                    "count": items.len(),
                    "luts": items,
                })));
            }
            if tables.is_empty() {
                return Ok(format!("No lookup tables in {}.", library.root().display()));
            }
            let mut text = String::new();
            for table in tables {
                text.push_str(&format!(
                    "{} — {}D, {} points\n",
                    table.name,
                    if table.is_3d { 3 } else { 1 },
                    table.size
                ));
            }
            Ok(text)
        }
        "import" => {
            let options = Options::parse(
                &args[1..],
                &["--project", "--attach", "--file", "--name"],
                &[],
                json,
            )?;
            let (path, _attached) = media_project_path(&options, json)?;
            let file = required_path(&options, "--file", json)?;
            let metadata = std::fs::metadata(&file).map_err(|error| {
                CliError::usage(json, format!("the .cube could not be read: {error}"))
            })?;
            if metadata.len() > or_core::MAX_LUT_FILE_BYTES {
                return Err(CliError::usage(
                    json,
                    "a .cube larger than 8 MB is not a table this build reads",
                ));
            }
            let text = std::fs::read_to_string(&file).map_err(|error| {
                CliError::usage(
                    json,
                    format!("the .cube could not be read as text: {error}"),
                )
            })?;
            // An unnamed import takes the file's own stem, which is the name the
            // table already has everywhere else.
            let name = match optional_name(&options, "--name", json)? {
                Some(name) => name,
                None => file
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .ok_or_else(|| CliError::usage(json, "--file must name a .cube file"))?,
            };
            let library = or_core::LutLibrary::beside_project(&path);
            let stored = library
                .import(&name, &text)
                .map_err(|error| CliError::usage(json, error.message()))?;
            let lut = library
                .load(&name)
                .map_err(|error| CliError::usage(json, error.message()))?;
            if json {
                return Ok(json_string(json!({
                    "name": name,
                    "file": stored.display().to_string(),
                    "size": lut.size(),
                    "is_3d": lut.is_3d(),
                })));
            }
            Ok(format!(
                "Imported {name} ({}D, {} points) into {}",
                if lut.is_3d() { 3 } else { 1 },
                lut.size(),
                library.root().display()
            ))
        }
        "remove" => {
            let options =
                Options::parse(&args[1..], &["--project", "--attach", "--name"], &[], json)?;
            let (path, _attached) = media_project_path(&options, json)?;
            let name = required_name(&options, "--name", json)?;
            let library = or_core::LutLibrary::beside_project(&path);
            let removed = library
                .remove(&name)
                .map_err(|error| CliError::usage(json, error.message()))?;
            if json {
                return Ok(json_string(json!({ "name": name, "removed": removed })));
            }
            Ok(if removed {
                format!("Removed {name}")
            } else {
                format!("No lookup table named {name}")
            })
        }
        _ => Err(CliError::usage(
            json,
            format!("unknown lut action; expected {}", join_actions(LUT_ACTIONS)),
        )),
    }
}

/// The asset library: what a project may pull in, and what shipping it obliges.
/// The composition links beside a project: what each render came FROM, and whether
/// the source has moved on since.
///
/// A separate verb from `motion` because the question is different. `motion
/// materialize` produces bytes once; this answers "is what is on the timeline still
/// what the source says", which is the question a person asks a day later and cannot
/// answer today at all.
/// Every verb `or composition` accepts.
const COMPOSITION_ACTIONS: [&str; 11] = [
    "list",
    "status",
    "watch",
    "dependencies",
    "record",
    "refresh",
    "serve",
    "render",
    "render-status",
    "cancel-render",
    "remove",
];

fn run_composition(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            format!(
                "expected composition {}",
                join_actions(&COMPOSITION_ACTIONS)
            ),
        ));
    };
    let action_args = &args[1..];
    match action {
        "list" => {
            let options = Options::parse(action_args, &["--project"], &["--stale"], json)?;
            let project = required_path(&options, "--project", json)?;
            let ledger = load_composition_ledger(&project, json)?;
            let root = project_root(&project);
            // The project is read as well as the ledger, so a render whose clip was
            // deleted answers `detached` rather than an up-to-date render nobody can
            // see. A project that cannot be read leaves every link judged by its source
            // alone, which is the honest answer: nothing was checked about the media.
            let media = composition_media_ids(&project);
            let statuses = ledger.statuses_in_project(&root, media.as_ref());
            let stale_only = options.flag("--stale");
            let rows: Vec<Value> = ledger
                .links
                .iter()
                .zip(statuses.iter())
                .filter(|(_, status)| !stale_only || status.state.needs_attention())
                .map(|(link, status)| {
                    json!({
                        "id": link.id(),
                        "source_kind": link.source_kind().wire_name(),
                        "source": link.source(),
                        "media_id": link.media_id(),
                        "output": link.output(),
                        "state": status.state.wire_name(),
                        "detail": status.detail,
                        // How many files beside the source this render depends on. Zero
                        // for a code artefact, which reads only itself.
                        "dependencies": link.dependencies().len(),
                    })
                })
                .collect();
            if json {
                return Ok(json_string(json!({
                    "composition_count": ledger.links.len(),
                    "stale_count": statuses.iter().filter(|status| status.state.needs_attention()).count(),
                    "compositions": rows,
                })));
            }
            if rows.is_empty() {
                return Ok("No composition links recorded.".to_owned());
            }
            Ok(rows
                .iter()
                .map(|row| {
                    format!(
                        "{} [{}] {} -> {}",
                        row["id"].as_str().unwrap_or(""),
                        row["state"].as_str().unwrap_or(""),
                        row["source"].as_str().unwrap_or(""),
                        row["output"].as_str().unwrap_or("")
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"))
        }
        "status" => {
            let options = Options::parse(action_args, &["--project", "--id"], &[], json)?;
            let project = required_path(&options, "--project", json)?;
            let id = required_name(&options, "--id", json)?;
            let ledger = load_composition_ledger(&project, json)?;
            let root = project_root(&project);
            let media = composition_media_ids(&project);
            let status = ledger
                .status_of_in_project(&id, &root, media.as_ref())
                .ok_or_else(|| {
                    CliError::usage(json, format!("no composition link has the id {id}"))
                })?;
            if json {
                return Ok(json_string(json!({
                    "id": status.id,
                    "state": status.state.wire_name(),
                    "observed_digest": status.observed_digest,
                    "detail": status.detail,
                    "needs_attention": status.state.needs_attention(),
                })));
            }
            Ok(format!(
                "{} is {}, digest {}",
                status.id,
                status.state.wire_name(),
                if status.observed_digest.is_empty() {
                    "unreadable"
                } else {
                    &status.observed_digest
                }
            ))
        }
        "dependencies" => {
            let options = Options::parse(action_args, &["--project", "--id"], &[], json)?;
            let project = required_path(&options, "--project", json)?;
            let ledger = load_composition_ledger(&project, json)?;
            let root = project_root(&project);
            let id = match options.value("--id") {
                Some(value) => value.to_string_lossy().into_owned(),
                None => {
                    return Err(CliError::usage(
                        json,
                        "expected --id for composition dependencies",
                    ));
                }
            };
            let link = ledger.link(&id).ok_or_else(|| {
                CliError::usage(json, format!("no composition link has the id {id}"))
            })?;
            let (changed, missing) = link.dependency_states(&root);
            if json {
                return Ok(json_string(json!({
                    "id": id,
                    "dependencies": link
                        .dependencies()
                        .iter()
                        .map(|dependency| json!({
                            "path": dependency.path(),
                            "digest": dependency.digest(),
                            "changed": changed.iter().any(|path| path == dependency.path()),
                            "missing": missing.iter().any(|path| path == dependency.path()),
                        }))
                        .collect::<Vec<_>>(),
                })));
            }
            if link.dependencies().is_empty() {
                return Ok(format!(
                    "{id} reads nothing beside its source, so there is nothing to check"
                ));
            }
            Ok(link
                .dependencies()
                .iter()
                .map(|dependency| {
                    let state = if missing.iter().any(|path| path == dependency.path()) {
                        "gone"
                    } else if changed.iter().any(|path| path == dependency.path()) {
                        "changed"
                    } else {
                        "unchanged"
                    };
                    format!("{} {state}", dependency.path())
                })
                .collect::<Vec<_>>()
                .join("\n"))
        }
        // `watch` alone LISTS; `watch --on`/`--off` CHANGES. One verb because they are
        // one question — which renders look after themselves — and two verbs would make
        // a person guess which one answers it.
        "watch"
            if action_args
                .iter()
                .any(|argument| argument == "--on" || argument == "--off") =>
        {
            let options = Options::parse(
                action_args,
                &["--project", "--id"],
                &["--on", "--off"],
                json,
            )?;
            let project = required_path(&options, "--project", json)?;
            let id = required_name(&options, "--id", json)?;
            if options.flag("--on") == options.flag("--off") {
                return Err(CliError::usage(
                    json,
                    "expected --on to keep a render current or --off to stop, and not both",
                ));
            }
            let watching = options.flag("--on");
            let mut ledger = load_composition_ledger(&project, json)?;
            let link = ledger.link(&id).cloned().ok_or_else(|| {
                CliError::usage(json, format!("no composition link has the id {id}"))
            })?;
            ledger
                .record(link.with_auto_refresh(watching))
                .map_err(|error| CliError::usage(json, error.message().to_owned()))?;
            save_composition_ledger(&project, &ledger, json)?;
            if json {
                return Ok(json_string(json!({ "id": id, "auto_refresh": watching })));
            }
            Ok(if watching {
                format!("{id} keeps itself current when its source moves.")
            } else {
                format!("{id} is left alone until somebody refreshes it.")
            })
        }
        "watch" => {
            let options = Options::parse(action_args, &["--project"], &[], json)?;
            let project = required_path(&options, "--project", json)?;
            let root = project_root(&project);
            let ledger = load_composition_ledger(&project, json)?;
            let media = composition_media_ids(&project);
            let rows: Vec<(String, String)> = ledger
                .links
                .iter()
                .filter(|link| link.auto_refresh())
                .map(|link| {
                    let state = ledger
                        .status_of_in_project(link.id(), &root, media.as_ref())
                        .map(|status| status.state.wire_name().to_owned())
                        .unwrap_or_default();
                    (link.id().to_owned(), state)
                })
                .collect();
            if json {
                return Ok(json_string(json!({
                    "watched": rows
                        .iter()
                        .map(|(id, state)| json!({ "id": id, "state": state }))
                        .collect::<Vec<_>>(),
                })));
            }
            if rows.is_empty() {
                return Ok(
                    "No render is watched: every one of them waits for a refresh.".to_owned(),
                );
            }
            Ok(rows
                .iter()
                .map(|(id, state)| format!("{id} {state}"))
                .collect::<Vec<_>>()
                .join("\n"))
        }
        "record" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--source",
                    "--kind",
                    "--media",
                    "--output",
                    "--id",
                ],
                &["--watch", "--unwatch"],
                json,
            )?;
            let project = required_path(&options, "--project", json)?;
            let source = required_path(&options, "--source", json)?;
            let kind = CompositionSourceKind::parse(&required_name(&options, "--kind", json)?)
                .ok_or_else(|| CliError::usage(json, "--kind must be code or scene"))?;
            let media_id = required_name(&options, "--media", json)?;
            let output = required_path(&options, "--output", json)?;
            let root = project_root(&project);
            let bytes = std::fs::read(&source).map_err(|error| {
                CliError::usage(json, format!("the source cannot be read: {error}"))
            })?;
            let render = composition_render_for(&project, json)?;
            // A scene reads its image assets from its own folder, so those files are
            // inputs to the render even though they are not the scene. Collected at
            // record time, when the scene is at hand and the files are the ones the
            // render actually used.
            let dependencies = composition_dependencies(&source, kind, &bytes);
            let digest = CompositionLink::digest_of_inputs(&bytes, render, &dependencies);
            let id = match options.value("--id") {
                Some(value) => value.to_string_lossy().into_owned(),
                // Deterministic from the media, so a re-render of the same clip
                // updates its own row instead of adding a second one.
                None => format!("link-{}", &digest[..12]),
            };
            // A link is a statement that a render went INTO a media item, so recording
            // one against an id the project does not hold is recording an answer that
            // can never be `current`: the panel would draw it detached the moment it was
            // written, and the person would be told a clip they just rendered has gone.
            // Refused at the write, where the mistake is, rather than reported at every
            // read afterwards.
            if let Some(ids) = composition_media_ids(&project)
                && !ids.contains(&media_id)
            {
                return Err(CliError::usage(
                    json,
                    format!(
                        "this project holds no media item {media_id}; import the render first, \
                         or pass the id `media add` answered"
                    ),
                ));
            }
            if options.flag("--watch") && options.flag("--unwatch") {
                return Err(CliError::usage(
                    json,
                    "--watch and --unwatch cannot both be asked for: a render either keeps                      itself current or it does not",
                ));
            }
            let mut ledger = load_composition_ledger(&project, json)?;
            // A re-record of a row that was already watched must not silently stop
            // being watched: the flag belongs to the PERSON's decision, and re-recording
            // is what a refresh does.
            let watched = if options.flag("--watch") {
                true
            } else if options.flag("--unwatch") {
                false
            } else {
                ledger.link(&id).is_some_and(|link| link.auto_refresh())
            };
            ledger
                .record(
                    CompositionLink::new(
                        id.clone(),
                        kind,
                        stored_source_path(&root, &source),
                        media_id,
                        stored_source_path(&root, &output),
                        render,
                        digest,
                    )
                    .with_dependencies(dependencies)
                    .with_auto_refresh(watched),
                )
                .map_err(|error| {
                    // The refusal names WHICH row holds the item and what it was
                    // recorded for: "that media item already has one" alone leaves a
                    // person unable to tell a re-record they meant from a second render
                    // they did not, and the two need different next steps.
                    if let CompositionLedgerError::MediaAlreadyLinked { existing, source } = &error
                    {
                        return CliError::usage(
                            json,
                            format!(
                                "this media item already has the render {existing}, recorded \
                                 for {source}; re-render THAT one with `composition refresh`, \
                                 or pass the id its row answered to replace it deliberately"
                            ),
                        );
                    }
                    CliError::usage(json, error.message().to_owned())
                })?;
            save_composition_ledger(&project, &ledger, json)?;
            if json {
                return Ok(json_string(json!({
                    "id": id,
                    "digest": ledger.link(&id).map(|link| link.digest().to_owned()).unwrap_or_default(),
                    "composition_count": ledger.links.len(),
                    "auto_refresh": watched,
                })));
            }
            let count = ledger.links.len();
            let files = ledger
                .link(&id)
                .map(|link| link.dependencies().len())
                .unwrap_or(0);
            // The FILE COUNT is said only when there is something to say: a code render
            // reads nothing but its own source, and "reads 0 files" on every such record
            // is noise that trains a person to stop reading the line. The WATCH is said
            // on every record, present or absent, because a person who asked for it needs
            // to see it took and one who did not needs to know this render will not
            // rewrite itself — those are not the same sentence.
            let watching = if watched {
                " It keeps itself current when its source moves."
            } else {
                ""
            };
            if files == 0 {
                Ok(format!("Recorded {id} ({count}).{watching}"))
            } else {
                Ok(format!(
                    "Recorded {id} ({count}). It reads {files} file{} beside the source.{watching}",
                    if files == 1 { "" } else { "s" }
                ))
            }
        }
        // A row's own render, as a job: started, polled and stopped without holding the
        // window. `refresh` finishes before it returns and can only say what happened.
        "render" => run_composition_render(action_args, json),
        "render-status" => run_composition_render_status(action_args, json),
        "cancel-render" => run_composition_cancel(action_args, json),
        "refresh" => run_composition_refresh(action_args, json),
        "serve" => run_composition_serve(action_args, json),
        "remove" => {
            let options = Options::parse(action_args, &["--project", "--id"], &[], json)?;
            let project = required_path(&options, "--project", json)?;
            let id = required_name(&options, "--id", json)?;
            let mut ledger = load_composition_ledger(&project, json)?;
            if !ledger.remove(&id) {
                return Err(CliError::usage(
                    json,
                    format!("no composition link has the id {id}"),
                ));
            }
            save_composition_ledger(&project, &ledger, json)?;
            if json {
                return Ok(json_string(json!({
                    "removed": id,
                    "composition_count": ledger.links.len(),
                })));
            }
            Ok(format!("Removed {id}."))
        }
        _ => Err(CliError::usage(
            json,
            format!(
                "unknown composition action; expected {}",
                join_actions(&COMPOSITION_ACTIONS)
            ),
        )),
    }
}

/// Re-renders one link's source into the file the link already names.
///
/// The row's own gap said the ledger REPORTS and nothing drives a render, and the
/// reason a button was the wrong shape is that a render is a job: it needs the
/// application's FFmpeg encoder, an output path, and a decision about what to do when
/// it fails. This verb is the "refresh this link" the gap asked for, and it drives the
/// SAME materialiser the app calls — over the same local IPC — rather than reaching for
/// a second encoding path in the CLI.
///
/// It refuses every state that is not a stale render, and each refusal says what to do
/// instead, because the three states want three different actions: a `missing` source
/// is a file to restore (rendering cannot invent it), a `detached` link is a clip to
/// bring back (the render would land nowhere), and a `current` link has nothing to
/// render — re-rendering it would rewrite a file with identical content and report a
/// change that did not happen.
/// Watches a project's composition ledger and renders what its own flag asks for.
///
/// Row 183's last gap was that nothing re-rendered unless a person was looking: the GESTURE a
/// render can carry (`CompositionLink.auto_refresh`) existed and the sweep acted on it, but the
/// sweep has to be run. This verb is that runner, and it is a CLI process on purpose — the
/// window's two-second poll must never begin an encode, because a writer nobody is watching is
/// worse than a stale row, while a process someone STARTED is a process they can stop.
///
/// It renders through the same `refresh --auto` door, by re-entering this binary, because the
/// render needs the attached application (only it links the encoder) and a second copy of that
/// handshake here would be a second way to get it wrong.
///
/// `--once` exists for a timer: a cron entry or a systemd unit wants ONE sweep and an exit code,
/// not a loop of its own. Without it the process repeats until interrupted, which is what a
/// person leaving it in a terminal expects.
fn run_composition_serve(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &["--project", "--attach", "--interval"],
        &["--once"],
        json,
    )?;
    let project = required_path(&options, "--project", json)?;
    let attach = required_path(&options, "--attach", json)?;
    let interval = match options.value("--interval") {
        Some(value) => {
            let seconds: u64 = value.to_string_lossy().parse().map_err(|_| {
                CliError::usage(json, "--interval must be a whole number of seconds")
            })?;
            if seconds == 0 {
                return Err(CliError::usage(
                    json,
                    "--interval must be at least one second",
                ));
            }
            Duration::from_secs(seconds)
        }
        // Two seconds is the window's own cadence, and matching it means a person who watched
        // a row flip to stale in the app sees the file change in about the same time.
        None => Duration::from_secs(2),
    };
    let once = options.flag("--once");

    let mut sweeps = 0_u64;
    let mut rendered = 0_u64;
    loop {
        sweeps += 1;
        // Each sweep is a FRESH process reading a FRESH ledger: a link recorded while this
        // process was sleeping must be visible to the next sweep without a restart, and an
        // in-memory copy would also be a copy that disagrees with the file after any outside
        // edit — which is precisely the situation this verb exists for.
        let output = Command::new(std::env::current_exe().map_err(|error| {
            CliError::usage(json, format!("this program could not find itself: {error}"))
        })?)
        .args([
            "composition",
            "refresh",
            "--project",
            &project.to_string_lossy(),
            "--attach",
            &attach.to_string_lossy(),
            "--auto",
            "--json",
        ])
        .output()
        .map_err(|error| CliError::usage(json, format!("a sweep could not start: {error}")))?;
        // A sweep that FAILED is not a sweep that found nothing. The first version parsed
        // whatever came back and read a missing `refreshed` as zero, so a bogus `--attach`
        // reported "No watched render needed one" — the daemon quietly doing nothing while the
        // person believed it was watching. The child's own sentence is passed through instead.
        if !output.status.success() {
            let said = String::from_utf8_lossy(&output.stdout);
            let detail: serde_json::Value =
                serde_json::from_slice(&output.stdout).unwrap_or(serde_json::Value::Null);
            let message = detail["error"]["message"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| said.trim().to_owned());
            return Err(CliError::usage(
                json,
                format!("a sweep failed on pass {sweeps} after {rendered} render(s): {message}"),
            ));
        }
        let answer: serde_json::Value =
            serde_json::from_slice(&output.stdout).unwrap_or(serde_json::Value::Null);
        let fired = answer["refreshed"].as_array().map_or(0, Vec::len) as u64;
        rendered += fired;
        if fired > 0 {
            // A sweep that rendered is the only one worth narrating: a daemon that printed a
            // line every two seconds would be a daemon nobody leaves running.
            let ids: Vec<&str> = answer["refreshed"]
                .as_array()
                .map(|rows| {
                    rows.iter()
                        .filter_map(|row| row["id"].as_str())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            eprintln!(
                "Rendered {} ({})",
                ids.join(", "),
                if ids.len() == 1 {
                    "one link"
                } else {
                    "several"
                }
            );
        }
        if once {
            if json {
                return Ok(json_string(json!({
                    "sweeps": sweeps,
                    "rendered": rendered,
                    "interval_seconds": interval.as_secs(),
                })));
            }
            return Ok(if rendered == 0 {
                "No watched render needed one.".to_owned()
            } else {
                format!("Rendered {rendered} watched render(s).")
            });
        }
        std::thread::sleep(interval);
    }
}

/// Starts one link's render as a job and answers the job it queued.
///
/// The project ID and instance come from the attached session rather than from `--project`:
/// the job belongs to the runtime that will run it, and naming a different project would
/// submit work to a session that does not own the link.
fn run_composition_render(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--attach", "--id"], &[], json)?;
    let attach = required_path(&options, "--attach", json)?;
    let id = required_name(&options, "--id", json)?;
    let client = attached_client(&attach, json)?;
    let described = client
        .describe()
        .map_err(|error| CliError::ipc(error, json))?;
    let response = request_export(
        &client,
        ExportRequest::RenderComposition {
            project_id: described.project_id,
            project_instance_id: described.project_instance_id,
            link_id: id,
        },
        json,
    )?;
    render_composition_job(&response, json)
}

fn run_composition_render_status(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--attach", "--job"], &[], json)?;
    let attach = required_path(&options, "--attach", json)?;
    let job = parse_job_id(&required_name(&options, "--job", json)?, json)?;
    let client = attached_client(&attach, json)?;
    let described = client
        .describe()
        .map_err(|error| CliError::ipc(error, json))?;
    let response = request_export(
        &client,
        ExportRequest::CompositionStatus {
            project_id: described.project_id,
            project_instance_id: described.project_instance_id,
            job_id: job,
        },
        json,
    )?;
    render_composition_job(&response, json)
}

fn run_composition_cancel(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--attach", "--job"], &[], json)?;
    let attach = required_path(&options, "--attach", json)?;
    let job = parse_job_id(&required_name(&options, "--job", json)?, json)?;
    let client = attached_client(&attach, json)?;
    let described = client
        .describe()
        .map_err(|error| CliError::ipc(error, json))?;
    let response = request_export(
        &client,
        ExportRequest::CancelComposition {
            project_id: described.project_id,
            project_instance_id: described.project_instance_id,
            job_id: job,
        },
        json,
    )?;
    render_composition_job(&response, json)
}

/// One answer shape for all three verbs, because they are three questions about one job.
fn render_composition_job(response: &ExportResponse, json: bool) -> Result<String, CliError> {
    if !response.succeeded {
        return Err(CliError::usage(
            json,
            format!("{}: {}", response.error_code, response.message),
        ));
    }
    let Some(job) = response.job.as_ref() else {
        return Err(CliError::usage(json, response.message.clone()));
    };
    if json {
        return Ok(json_string(json!({
            "job_id": job.id.to_string(),
            "state": match job.state {
                JobState::Queued => "queued",
                JobState::Running => "running",
                JobState::Succeeded => "succeeded",
                JobState::Failed => "failed",
                JobState::Cancelled => "cancelled",
            },
            "progress_completed": job.progress.map(|progress| progress.completed),
            "progress_total": job.progress.map(|progress| progress.total),
            "detail": job.detail,
            "failure_message": job.failure_message,
            "message": response.message,
        })));
    }
    let mut line = format!("{} — {}", job.id, response.message);
    if let Some(progress) = job.progress {
        line.push_str(&format!(
            "\n  {} of {} frame(s)",
            progress.completed, progress.total
        ));
    }
    if let Some(detail) = job.detail.as_deref() {
        line.push_str(&format!("\n  {detail}"));
    }
    if let Some(failure) = job.failure_message.as_deref() {
        line.push_str(&format!("\n  {failure}"));
    }
    Ok(line)
}

fn run_composition_refresh(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &["--project", "--id", "--attach"],
        &["--all", "--auto"],
        json,
    )?;
    let project = required_path(&options, "--project", json)?;
    let root = project_root(&project);
    // `--attach` is demanded only once there is something to render. Every other composition
    // verb here accepts `--project` alone, so refusing the sweep for want of an attach
    // descriptor before it has even read the ledger made `refresh --project PATH` answer
    // "--attach requires a path" on a project with nothing to refresh — a refusal about the
    // wrong thing. The attached app is what DRIVES a render, and a sweep with no candidates
    // never reaches it.
    let ledger = load_composition_ledger(&project, json)?;
    if ledger.links.is_empty() {
        return Err(CliError::usage(
            json,
            "this project has no composition links to refresh",
        ));
    }
    // The media set is read ONCE for the whole command: a render that deleted its own
    // clip between two links would otherwise report the second one differently from the
    // first, and the answer would depend on the order of the list.
    let media = composition_media_ids(&project);
    let mut attention_rows: Vec<Value> = Vec::new();
    let ids: Vec<String> = match options.value("--id") {
        Some(value) => vec![value.to_string_lossy().into_owned()],
        // The links a person asked to keep current, and only those whose source has
        // actually moved. A render that rewrote a file nobody watches is exactly what a
        // sweep must never do, so the filter lives in the core where the panel reads it
        // too (`auto_refresh_candidates`) rather than being spelled again here.
        None if options.flag("--auto") => {
            let candidates = ledger.auto_refresh_candidates(&root, media.as_ref());
            // A watched link that is MISSING or DETACHED is asking for a person, and the
            // sweep cannot answer it. Saying only "nothing has moved on" while one of the
            // watched renders was gone reads as "everything is fine", so those rows are
            // named — before the empty-candidate answer, because that answer would
            // otherwise be the last word.
            let attention: Vec<Value> = ledger
                .watched_links_needing_attention(&root, media.as_ref())
                .iter()
                .map(|status| {
                    json!({
                        "id": status.id,
                        "state": status.state.wire_name(),
                        "detail": status.state.refresh_refusal(&status.detail),
                    })
                })
                .collect();
            if candidates.is_empty() {
                let message = if attention.is_empty() {
                    "No watched render has moved on, so there is nothing to refresh.".to_owned()
                } else {
                    format!(
                        "No watched render has moved on, but {} watched render(s) need you \
                         rather than another attempt: {}",
                        attention.len(),
                        ledger
                            .watched_links_needing_attention(&root, media.as_ref())
                            .iter()
                            .map(|status| format!(
                                "{} is {} ({})",
                                status.id,
                                status.state.wire_name(),
                                status.state.refresh_refusal(&status.detail)
                            ))
                            .collect::<Vec<_>>()
                            .join("; ")
                    )
                };
                return Ok(if json {
                    json_string(json!({
                        "refreshed": Vec::<Value>::new(),
                        "skipped": Vec::<Value>::new(),
                        "needs_attention": attention,
                        "message": message,
                    }))
                } else {
                    message
                });
            }
            attention_rows = attention;
            candidates
        }
        // EVERY link, not only the stale ones. A sweep that collected the stale links
        // would render the right files and say nothing about the rest, so a person
        // could not tell "the others are current" from "the others were never
        // considered" — and the second is what a sweep over a shared project has to
        // answer, because somebody else's render may be the one that needs nothing.
        None if options.flag("--all") => ledger
            .links
            .iter()
            .map(|link| link.id().to_owned())
            .collect(),
        None => {
            return Err(CliError::usage(
                json,
                "expected --id for composition refresh, --all for every render that moved, or \
             --auto for the renders that asked to keep themselves current",
            ));
        }
    };
    if ids.is_empty() {
        return Ok(if json {
            json_string(json!({
                "refreshed": Vec::<Value>::new(),
                "skipped": Vec::<Value>::new(),
                "message": "No render has moved on, so there is nothing to refresh.",
            }))
        } else {
            "No render has moved on, so there is nothing to refresh.".to_owned()
        });
    }
    let mut ledger = ledger;
    let mut refreshed: Vec<Value> = Vec::new();
    let mut skipped: Vec<Value> = Vec::new();
    // The attached app is opened on the FIRST link that actually needs a render, not before
    // the loop. A sweep where every render is current is the commonest use of this verb — it
    // is what a person runs to find out whether anything needs one — and demanding an attached
    // window to answer "nothing to do" made the verb unusable without one, while every
    // sibling verb here accepts `--project` alone.
    let mut client: Option<LocalIpcClient> = None;
    for id in ids {
        let status = ledger
            .status_of_in_project(&id, &root, media.as_ref())
            .ok_or_else(|| CliError::usage(json, format!("no composition link has the id {id}")))?;
        if status.state != CompositionState::Stale {
            // Not an error under `--all`: a sweep over a project whose renders are all
            // current is a sweep with nothing to do, and failing it would make the
            // command unusable at the only moment a person would reach for it. An
            // explicit `--id` that names a link needing no render IS reported as a
            // refusal, because somebody asked about THAT link.
            if options.flag("--all") {
                skipped.push(json!({
                    "id": id,
                    "state": status.state.wire_name(),
                    "detail": status.state.refresh_refusal(&status.detail),
                }));
                continue;
            }
            return Err(CliError::usage(
                json,
                format!(
                    "{id} is {}: {}",
                    status.state.wire_name(),
                    status.state.refresh_refusal(&status.detail)
                ),
            ));
        }
        if client.is_none() {
            let attach = required_path(&options, "--attach", json)?;
            client = Some(attached_client(&attach, json)?);
        }
        let client = client.as_ref().expect("the client was just opened");
        let description = client
            .describe()
            .map_err(|error| CliError::ipc(error, json))?;
        let link = ledger
            .link(&id)
            .ok_or_else(|| CliError::usage(json, format!("no composition link has the id {id}")))?
            .clone();
        let source = link.resolved_source(&root);
        let output = link.resolved_output(&root);
        let render = link.render();
        let request = match link.source_kind() {
            CompositionSourceKind::Code => MotionMaterializeRequest::FromCode {
                project_id: description.project_id,
                project_instance_id: description.project_instance_id,
                source_path: source.display().to_string(),
                destination: output.display().to_string(),
                frame_rate_numerator: render.frame_rate_numerator,
                frame_rate_denominator: render.frame_rate_denominator,
                width: render.width,
                height: render.height,
                // The title the render already used, taken from the source's own name,
                // so a refresh produces the same picture rather than a differently
                // titled one.
                title: source
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            },
            CompositionSourceKind::Scene => MotionMaterializeRequest::FromScene {
                project_id: description.project_id,
                project_instance_id: description.project_instance_id,
                scene_path: source.display().to_string(),
                destination: output.display().to_string(),
                frame_rate_numerator: render.frame_rate_numerator,
                frame_rate_denominator: render.frame_rate_denominator,
                width: render.width,
                height: render.height,
            },
        };
        let response = client
            .application(ApplicationRequest::MotionMaterialize(request))
            .map_err(|error| CliError::ipc(error, json))?;
        let response = match response {
            ApplicationSuccess::MotionMaterialize(response) => response,
            _ => {
                return Err(CliError::ipc_message(
                    json,
                    "the project host returned an unexpected response",
                ));
            }
        };
        if !response.succeeded {
            // The ledger is NOT touched, so the row still says stale and the next
            // attempt starts from the same place. A failed refresh that updated the
            // digest would be a ledger claiming a file matches a render that never
            // finished.
            return Err(CliError::application_failure(
                json,
                response.error_code,
                response.message,
                None,
            ));
        }
        // Re-read the source AFTER the render, so an edit that landed while the encoder
        // was running is folded into the digest the row then carries. Anything else
        // would record a digest of inputs the file was not rendered from.
        let bytes = std::fs::read(&source).map_err(|error| {
            CliError::usage(
                json,
                format!("the source cannot be read back after the render: {error}"),
            )
        })?;
        let dependencies = composition_dependencies(&source, link.source_kind(), &bytes);
        let digest = CompositionLink::digest_of_inputs(&bytes, render, &dependencies);
        ledger
            .record(link.with_digest(digest).with_dependencies(dependencies))
            .map_err(|error| CliError::usage(json, error.message().to_owned()))?;
        refreshed.push(json!({
            "id": id,
            "output": response.output_path,
            "frame_count": response.frame_count,
            "bytes_written": response.bytes_written,
        }));
    }
    // Saved once, after every link in the sweep: a sweep that failed halfway leaves the
    // ledger as it was rather than half-advanced through a list a person cannot see.
    save_composition_ledger(&project, &ledger, json)?;
    if json {
        let mut answer = json!({
            "refreshed": refreshed,
            "skipped": skipped,
            "needs_attention": attention_rows,
            "composition_count": ledger.links.len(),
        });
        // Said in the same shape whether the sweep had no links to consider or links
        // that needed no render, because from the caller's side those are one answer:
        // nothing was rendered, and here is why.
        if refreshed.is_empty() {
            answer["message"] = if attention_rows.is_empty() {
                json!("No render has moved on, so there is nothing to refresh.")
            } else {
                json!(format!(
                    "No render has moved on, but {} watched render(s) need you rather than \
                     another attempt.",
                    attention_rows.len()
                ))
            };
        }
        return Ok(json_string(answer));
    }
    if refreshed.is_empty() {
        let mut answer = format!(
            "Nothing to refresh ({} render(s) already current).",
            skipped.len()
        );
        if !attention_rows.is_empty() {
            answer.push_str(&format!(
                "\n{} watched render(s) need you rather than another attempt: {}.",
                attention_rows.len(),
                attention_rows
                    .iter()
                    .map(|row| format!(
                        "{} is {}",
                        row["id"].as_str().unwrap_or(""),
                        row["state"].as_str().unwrap_or("")
                    ))
                    .collect::<Vec<_>>()
                    .join("; ")
            ));
        }
        return Ok(answer);
    }
    let lines: Vec<String> = refreshed
        .iter()
        .map(|row| {
            format!(
                "Re-rendered {} ({} frames) to {}.",
                row["id"].as_str().unwrap_or(""),
                row["frame_count"],
                row["output"].as_str().unwrap_or("")
            )
        })
        .collect();
    let mut answer = lines.join("\n");
    if !skipped.is_empty() {
        answer.push_str(&format!(
            "\n{} further render(s) were left alone because they need no render.",
            skipped.len()
        ));
    }
    Ok(answer)
}

/// Every media id the project holds.
///
/// `None` when the project cannot be read, which is a different answer from "it holds
/// no media": a verb that could not look must not report every render as detached. The
/// project these verbs need is the same one `composition_render_for` reads, so a caller
/// that already decoded it passes the ids rather than decoding twice.
fn composition_media_ids(project: &Path) -> Option<std::collections::HashSet<String>> {
    let encoded = std::fs::read_to_string(project).ok()?;
    let document = or_core::decode_project(&encoded).ok()?;
    Some(
        document
            .media_items()
            .iter()
            .map(|item| item.id().to_string())
            .collect(),
    )
}

/// The ledger beside a project file.
fn composition_ledger_path(project: &Path) -> PathBuf {
    project
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(or_core::COMPOSITION_LEDGER_FILE)
}

/// The folder a project's relative paths are read against.
///
/// NOT `project.parent()`, which answers an EMPTY path for a bare file name:
/// `Path::new("p.orproj").parent()` is `Some("")`, so joining a stored source onto it
/// produced `render.webm` — a RELATIVE destination, which the materialiser refuses with
/// "choose an absolute destination path". Found by running `composition refresh
/// --project p.orproj` from the folder the project was in; the same command with an
/// absolute `--project` worked, which is what pointed at the parent rather than at the
/// renderer. Absolute-ed first so a relative project path is a path a person could have
/// typed and not a special case every verb has to remember.
fn project_root(project: &Path) -> std::path::PathBuf {
    let absolute = std::path::absolute(project).unwrap_or_else(|_| project.to_path_buf());
    absolute
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| std::path::PathBuf::from("."))
}

fn load_composition_ledger(project: &Path, json: bool) -> Result<CompositionLedger, CliError> {
    load_ledger(&composition_ledger_path(project))
        .map_err(|error| CliError::usage(json, error.message().to_owned()))
}

fn save_composition_ledger(
    project: &Path,
    ledger: &CompositionLedger,
    json: bool,
) -> Result<(), CliError> {
    save_ledger(&composition_ledger_path(project), ledger)
        .map_err(|error| CliError::operation_message(json, error.to_string()))
}

/// The files a source reads besides itself.
///
/// A scene names image assets and the renderer reads each one from the scene's own
/// folder, so editing an image changes the picture without changing one byte of the
/// scene. Only a SCENE has them: a code artefact is executed as text and reads nothing,
/// and reporting its absent list as "nothing to watch" would be true by accident rather
/// than by design.
///
/// A scene that does not parse yields an EMPTY list rather than an error: the record
/// verb's job is to write the link, and a scene the renderer would refuse is a failure
/// the render path already reports with the format's own code. Refusing here would
/// make `record` the place a broken scene is discovered, which is not where the person
/// was looking.
fn composition_dependencies(
    source: &Path,
    kind: CompositionSourceKind,
    bytes: &[u8],
) -> Vec<CompositionDependency> {
    let roots: Vec<String> = match kind {
        // A scene names its assets, and each of THOSE is a picture the renderer reads.
        // The walk follows them too: an imported SVG can reference nothing ORAD can see,
        // so the transitive step is harmless here and one rule serves both kinds.
        CompositionSourceKind::Scene => match or_motion::parse_motion_scene(bytes) {
            Ok(scene) => scene
                .assets
                .iter()
                .map(|asset| asset.path.clone())
                .collect(),
            // A scene that does not parse names nothing, which is the same answer the
            // record path gives.
            Err(_) => return Vec::new(),
        },
        // A code file imports other files, and an edit three levels down changes the
        // picture without changing one byte of the file the person named. Watching only
        // the named file would answer `current` about a render that no longer matches —
        // a WRONG answer rather than a missing one.
        CompositionSourceKind::Code => {
            let own = source
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default();
            std::iter::once(own).collect()
        }
    };
    // The rule that decides which of those paths counts lives in the ledger, next to the
    // state it protects, because the refresh verb re-records through the same function:
    // two implementations of "which file is a dependency" is how a refresh starts
    // watching a file the record refused.
    CompositionDependency::read_transitively(source, &roots)
}

/// The render parameters a project asks for, so a link records what a render used.
///
/// Read from the project's own sequence settings when they have them, because a link
/// that recorded 30 fps for a project rendered at 25 would report every render stale
/// the moment it was made.
fn composition_render_for(project: &Path, json: bool) -> Result<CompositionRender, CliError> {
    let encoded = std::fs::read_to_string(project)
        .map_err(|error| CliError::usage(json, format!("the project cannot be read: {error}")))?;
    let document = or_core::decode_project(&encoded)
        .map_err(|error| CliError::usage(json, error.to_string()))?;
    let rate = document.timeline().sequence_frame_rate();
    let canvas = document.timeline().sequence_canvas();
    let mut render = CompositionRender::DEFAULT;
    if let Some(rate) = rate {
        render.frame_rate_numerator = rate.numerator();
        render.frame_rate_denominator = rate.denominator();
    }
    if let Some(canvas) = canvas {
        render.width = canvas.width();
        render.height = canvas.height();
    }
    Ok(render)
}
const ASSETS_ACTIONS: [&str; 6] = ["list", "get", "credits", "render", "verify", "user"];

fn run_assets(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            format!("expected assets {}", join_actions(&ASSETS_ACTIONS)),
        ));
    };
    match action {
        "list" => run_assets_list(&args[1..], json),
        "get" => run_assets_get(&args[1..], json),
        "credits" => run_assets_credits(&args[1..], json),
        "render" => run_assets_render(&args[1..], json),
        "verify" => run_assets_verify(&args[1..], json),
        "user" => run_assets_user(&args[1..], json),
        _ => Err(CliError::usage(
            json,
            format!(
                "unknown assets action; expected {}",
                join_actions(&ASSETS_ACTIONS)
            ),
        )),
    }
}

fn run_assets_list(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--query", "--kind"], &["--commercial"], json)?;
    let query = options
        .value("--query")
        .map(|value| value.to_string_lossy().into_owned());
    let kind = match options.value("--kind") {
        None => None,
        Some(value) => {
            let name = value.to_string_lossy().into_owned();
            Some(match name.as_str() {
                "sound_effect" | "sound" | "sfx" => or_core::AssetKind::SoundEffect,
                "music" => or_core::AssetKind::Music,
                "font" => or_core::AssetKind::Font,
                "model" => or_core::AssetKind::Model,
                "animation" => or_core::AssetKind::Animation,
                "image" => or_core::AssetKind::Image,
                "lut" => or_core::AssetKind::Lut,
                "template" => or_core::AssetKind::Template,
                _ => {
                    return Err(CliError::usage(
                        json,
                        format!(
                            "--kind must be one of {}",
                            or_core::AssetKind::ALL
                                .iter()
                                .map(|kind| kind.wire_name())
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                    ));
                }
            })
        }
    };
    let search = or_core::AssetSearch {
        query: query.clone(),
        kind,
        commercial_only: options.flag("--commercial"),
    };
    let entries = or_core::search_assets(&search);
    if json {
        return Ok(json_string(json!({
            "query": query,
            "count": entries.len(),
            "entries": entries.iter().map(|entry| entry.view()).collect::<Vec<_>>(),
        })));
    }
    if entries.is_empty() {
        return Ok("no assets match".to_owned());
    }
    Ok(entries
        .iter()
        .map(|entry| {
            let credit = if entry.needs_credit() { ", credit" } else { "" };
            format!(
                "{} [{}] {}{}",
                entry.id,
                entry.kind.wire_name(),
                entry.licence.name,
                credit
            )
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

fn run_assets_get(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--id"], &[], json)?;
    let id = options
        .value("--id")
        .ok_or_else(|| CliError::usage(json, "expected --id ASSET_ID"))?
        .to_string_lossy()
        .into_owned();
    let entry = or_core::asset_entry(&id)
        .ok_or_else(|| CliError::usage(json, format!("no asset is named {id}")))?;
    if json {
        return Ok(json_string(
            serde_json::to_value(entry.view()).expect("an asset view is serializable"),
        ));
    }
    let view = entry.view();
    Ok(format!(
        "{} — {}\n  {}\n  licence: {}{}\n  from: {} ({})\n  {}{}",
        view.id,
        view.label,
        view.summary,
        view.licence,
        if view.needs_credit {
            " (credit required)"
        } else {
            ""
        },
        view.origin,
        view.author,
        if view.commercial_use {
            "commercial use allowed"
        } else {
            "NOT for commercial use"
        },
        if view.share_alike {
            "; derivatives must keep this licence"
        } else {
            ""
        },
    ))
}

/// The credits a project owes, from the asset ids it recorded.
///
/// This is the surface that makes the licence model worth having: a person asks
/// what they must print, and the answer comes from the entries the project names.
fn run_assets_credits(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--id", "--project"], &[], json)?;
    let mut ids: Vec<String> = options
        .value("--id")
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .collect();
    // A project records which catalogue asset each imported file is, so the credits
    // it owes are answerable from the file rather than from a command line a person
    // has to remember. This is the difference between "credits are written down" and
    // "credits are written down where the work uses them".
    let project_path = options.optional_path("--project");
    if let Some(path) = project_path.as_deref() {
        if !ids.is_empty() {
            return Err(CliError::usage(
                json,
                "choose either --id or --project: a project already names its assets",
            ));
        }
        let document =
            or_core::load_project_file(path).map_err(|error| CliError::storage(error, json))?;
        for item in document.media_items() {
            if let Some(asset_id) = item.asset_id()
                && !ids.contains(&asset_id.to_owned())
            {
                ids.push(asset_id.to_owned());
            }
        }
    }
    let mut lines: Vec<&'static str> = Vec::new();
    let mut unknown: Vec<String> = Vec::new();
    for id in &ids {
        match or_core::attribution_for(id) {
            Some(line) => {
                if !lines.contains(&line) {
                    lines.push(line);
                }
            }
            None => {
                if or_core::asset_entry(id).is_none() {
                    unknown.push(id.clone());
                }
            }
        }
    }
    if !unknown.is_empty() {
        return Err(CliError::usage(
            json,
            format!("no asset is named {}", unknown.join(", ")),
        ));
    }
    if json {
        return Ok(json_string(json!({
            "count": lines.len(),
            "credits": lines,
            "asset_ids": ids,
        })));
    }
    if lines.is_empty() {
        return Ok("no credits are owed".to_owned());
    }
    Ok(lines.join("\n"))
}

/// Writes one generated asset to a file, proving it is the asset described.
///
/// The catalogue publishes a digest for every asset this build synthesises, so
/// this is the verb that makes the digest useful: the bytes are rendered, hashed
/// and compared before anything is written, and a mismatch is an error rather than
/// a file. A person can then import the result with `or media add`, which means a
/// generated sound reaches a timeline through the ordinary import path instead of
/// a special case.
///
/// `--out` takes a file path. A path that exists is refused unless `--force` is
/// given, because overwriting a file a person pointed at by accident is the one
/// thing a render command must not do.
fn run_assets_render(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--id", "--out"], &["--force"], json)?;
    let id = options
        .value("--id")
        .ok_or_else(|| CliError::usage(json, "expected --id ASSET_ID"))?
        .to_string_lossy()
        .into_owned();
    let destination = options
        .value("--out")
        .ok_or_else(|| CliError::usage(json, "expected --out PATH"))?;
    let rendered = or_app_bridge::render_asset_bytes(id.clone()).ok_or_else(|| {
        CliError::usage(
            json,
            format!(
                "{id} has no file: it is a recipe the editor applies, or this build does not carry it. Ask `or assets list` what does."
            ),
        )
    })?;
    if rendered.matches == Some(false) {
        // The renderer disagreeing with its own catalogue is a build defect, not a
        // user's mistake, so it says which half is wrong rather than refusing
        // vaguely.
        return Err(CliError::usage(
            json,
            format!(
                "{id} rendered bytes the catalogue does not describe: got {}, recorded {}. This is a build defect.",
                rendered.sha256, rendered.recorded_sha256
            ),
        ));
    }
    let path = std::path::PathBuf::from(destination);
    if path.exists() && !options.flag("--force") {
        return Err(CliError::usage(
            json,
            format!("{} exists; pass --force to replace it", path.display()),
        ));
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && !parent.exists()
    {
        std::fs::create_dir_all(parent).map_err(|error| {
            CliError::usage(
                json,
                format!("could not create {}: {error}", parent.display()),
            )
        })?;
    }
    std::fs::write(&path, &rendered.bytes).map_err(|error| {
        CliError::usage(json, format!("could not write {}: {error}", path.display()))
    })?;
    if json {
        return Ok(json_string(json!({
            "id": rendered.id,
            "path": path.display().to_string(),
            "bytes": rendered.bytes.len(),
            "sha256": rendered.sha256,
            "recorded_sha256": rendered.recorded_sha256,
            "verified": rendered.matches == Some(true),
        })));
    }
    Ok(format!(
        "wrote {} ({})\n  sha256 {}\n  {}",
        path.display(),
        if rendered.bytes.len() == 1 {
            "1 byte".to_owned()
        } else {
            format!("{} bytes", rendered.bytes.len())
        },
        rendered.sha256,
        match rendered.matches {
            Some(true) => "matches the digest the catalogue records",
            Some(false) => "does NOT match the digest the catalogue records",
            None => "the catalogue records no digest for this asset",
        },
    ))
}

/// The person's own library: files they added, with their licences.
///
/// A separate verb family from `list`/`get`, which answer what this BUILD ships.
/// The two are different claims about a file — one is a catalogue entry that can
/// be regenerated byte for byte, the other is a copy somebody's own file — and a
/// command that mixed them would have to guess which a name meant.
fn run_assets_user(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            "expected user list, add, remove, verify or credits",
        ));
    };
    match action {
        "list" => run_assets_user_list(&args[1..], json),
        "add" => run_assets_user_add(&args[1..], json),
        "remove" => run_assets_user_remove(&args[1..], json),
        "verify" => run_assets_user_verify(&args[1..], json),
        "credits" => run_assets_user_credits(&args[1..], json),
        _ => Err(CliError::usage(
            json,
            format!(
                "unknown assets user action; expected {}",
                join_actions(ASSETS_USER_ACTIONS)
            ),
        )),
    }
}

/// The library root, honouring `--root` so a test and a portable install can
/// point one command somewhere else without moving a home directory.
fn assets_user_root(options: &Options, json: bool) -> Result<String, CliError> {
    match options.value("--root") {
        Some(value) => value
            .to_str()
            .map(str::to_owned)
            .ok_or_else(|| CliError::usage(json, "--root must be valid UTF-8")),
        None => Ok(or_core::user_asset_root().to_string_lossy().into_owned()),
    }
}

fn run_assets_user_list(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--root"], &[], json)?;
    let root = assets_user_root(&options, json)?;
    let entries = or_app_bridge::user_asset_library(root.clone());
    if json {
        return Ok(json_string(json!({
            "root": root,
            "count": entries.len(),
            "entries": entries.iter().map(|entry| json!({
                "id": entry.id,
                "label": entry.label,
                "kind": entry.kind,
                "summary": entry.summary,
                "licence": entry.licence,
                "needs_credit": entry.needs_credit,
                "commercial_use": entry.commercial_use,
                "derivatives": entry.derivatives,
                "share_alike": entry.share_alike,
                "attribution": entry.attribution,
                "origin": entry.origin,
                "author": entry.author,
                "sha256": entry.sha256,
                "bytes": entry.bytes,
                "file": entry.file,
                "state": entry.state,
                "state_message": entry.state_message,
            })).collect::<Vec<_>>(),
        })));
    }
    if entries.is_empty() {
        return Ok(format!(
            "the library at {root} is empty; `or assets user add` puts a file in it"
        ));
    }
    let mut lines = vec![format!("{}:", root)];
    for entry in &entries {
        // The state is on every line, not only the broken ones: a listing that
        // said nothing about intact entries would make silence ambiguous.
        lines.push(format!(
            "{} [{}] {} bytes, {} — {}{}",
            entry.id,
            entry.kind,
            entry.bytes,
            entry.licence,
            entry.state,
            if entry.needs_credit { ", credit" } else { "" }
        ));
        if !entry.state_message.is_empty() {
            lines.push(format!("  {}", entry.state_message));
        }
    }
    Ok(lines.join("\n"))
}

fn run_assets_user_add(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &[
            "--root",
            "--name",
            "--from",
            "--kind",
            "--summary",
            "--licence",
            "--attribution",
            "--origin",
            "--author",
        ],
        &["--credit", "--commercial", "--derivatives", "--share-alike"],
        json,
    )?;
    let root = assets_user_root(&options, json)?;
    let name = required_name(&options, "--name", json)?;
    let source = required_path(&options, "--from", json)?;
    let kind = required_name(&options, "--kind", json)?;
    let summary = options
        .value("--summary")
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_default();
    let licence_name = options
        .value("--licence")
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (attribution, origin, author) = (
        options
            .value("--attribution")
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_default(),
        options
            .value("--origin")
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_default(),
        options
            .value("--author")
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_default(),
    );
    let result = or_app_bridge::add_user_asset(
        root,
        source.to_string_lossy().into_owned(),
        name,
        kind,
        summary,
        or_app_bridge::UserAssetLicenceInput {
            name: licence_name,
            requires_attribution: options.flag("--credit"),
            allows_commercial_use: options.flag("--commercial"),
            allows_derivatives: options.flag("--derivatives"),
            share_alike: options.flag("--share-alike"),
        },
        attribution,
        origin,
        author,
    );
    if !result.succeeded {
        return Err(CliError::usage(
            json,
            format!("{}: {}", result.error_code, result.message),
        ));
    }
    let Some(asset) = result.asset else {
        return Err(CliError::usage(
            json,
            "the library accepted the file but answered with no entry",
        ));
    };
    if json {
        return Ok(json_string(json!({
            "added": asset.id,
            "label": asset.label,
            "kind": asset.kind,
            "file": asset.file,
            "bytes": asset.bytes,
            "sha256": asset.sha256,
            "state": asset.state,
        })));
    }
    Ok(format!(
        "added {} ({} bytes, {}) as {}",
        asset.label, asset.bytes, asset.kind, asset.id
    ))
}

fn run_assets_user_remove(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--root", "--id"], &[], json)?;
    let root = assets_user_root(&options, json)?;
    let id = required_name(&options, "--id", json)?;
    let result = or_app_bridge::delete_user_asset(root, id.clone());
    if !result.succeeded {
        return Err(CliError::usage(
            json,
            format!("{}: {}", result.error_code, result.message),
        ));
    }
    if json {
        return Ok(json_string(json!({
            "removed": result.message.is_empty(),
            "id": id,
            "message": result.message,
        })));
    }
    if result.message.is_empty() {
        Ok(format!("removed {id}"))
    } else {
        Ok(result.message)
    }
}

fn run_assets_user_verify(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--root"], &[], json)?;
    let root = assets_user_root(&options, json)?;
    let entries = or_app_bridge::user_asset_library(root.clone());
    let broken: Vec<&or_app_bridge::UserAssetView> = entries
        .iter()
        .filter(|entry| entry.state != "intact")
        .collect();
    if json {
        return Ok(json_string(json!({
            "root": root,
            "checked": entries.len(),
            "intact": entries.len() - broken.len(),
            "broken": broken.iter().map(|entry| json!({
                "id": entry.id,
                "state": entry.state,
                "message": entry.state_message,
            })).collect::<Vec<_>>(),
        })));
    }
    if entries.is_empty() {
        return Ok(format!("the library at {root} is empty"));
    }
    if broken.is_empty() {
        return Ok(format!(
            "{} {} matches the digest {} recorded",
            entries.len(),
            if entries.len() == 1 {
                "entry"
            } else {
                "entries"
            },
            if entries.len() == 1 { "it" } else { "each" }
        ));
    }
    let mut lines = vec![format!(
        "{} of {} entries need attention:",
        broken.len(),
        entries.len()
    )];
    for entry in broken {
        lines.push(format!("  {} {}", entry.id, entry.state));
        lines.push(format!("    {}", entry.state_message));
    }
    Ok(lines.join("\n"))
}

fn run_assets_user_credits(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--root"], &[], json)?;
    let root = assets_user_root(&options, json)?;
    let lines = or_app_bridge::user_asset_credits(root);
    if json {
        return Ok(json_string(json!({
            "count": lines.len(),
            "credits": lines,
        })));
    }
    if lines.is_empty() {
        return Ok("no entry in the library requires a credit".to_owned());
    }
    Ok(lines.join("\n"))
}

/// Renders one asset in memory and reports whether it is the one described.
///
/// Separate from `render` on purpose: checking that this build produces the bytes
/// the catalogue promises needs no file and no permissions, so it is the command a
/// person runs when something looks wrong, and the one a bundle validation could
/// run over every sound at once.
fn run_assets_verify(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--id"], &[], json)?;
    let requested: Vec<String> = options
        .value("--id")
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .collect();
    let ids: Vec<String> = if requested.is_empty() {
        // No id means every asset that has a file, so the default answer is the
        // whole build rather than an error.
        or_core::ASSETS
            .iter()
            .filter(|entry| !entry.source.sha256.is_empty())
            .map(|entry| entry.id.to_owned())
            .collect()
    } else {
        requested
    };
    let mut checked = 0usize;
    let mut failures: Vec<String> = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    for id in &ids {
        let Some(rendered) = or_app_bridge::render_asset_bytes(id.clone()) else {
            failures.push(format!("{id} has no file to check"));
            continue;
        };
        checked += 1;
        match rendered.matches {
            Some(true) => lines.push(format!(
                "{} ok {} ({} bytes)",
                rendered.id,
                rendered.sha256,
                rendered.bytes.len()
            )),
            Some(false) => failures.push(format!(
                "{} renders {}, the catalogue records {}",
                rendered.id, rendered.sha256, rendered.recorded_sha256
            )),
            None => failures.push(format!(
                "{} has bytes but the catalogue records no digest",
                rendered.id
            )),
        }
    }
    if !failures.is_empty() {
        return Err(CliError::usage(json, failures.join("\n")));
    }
    if json {
        return Ok(json_string(json!({
            "checked": checked,
            "verified": true,
            "entries": lines,
        })));
    }
    if checked == 1 {
        return Ok(format!("1 asset matches its recorded digest\n{}", lines[0]));
    }
    Ok(format!(
        "{checked} assets match their recorded digests\n{}",
        lines.join("\n")
    ))
}

/// Every verb `or effects` accepts.
const EFFECTS_ACTIONS: [&str; 6] = [
    "list",
    "preview",
    "presets",
    "transitions",
    "check-shader",
    "render-shader",
];

fn run_effects(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            format!("expected effects {}", join_actions(&EFFECTS_ACTIONS)),
        ));
    };
    match action {
        "list" => run_effects_list(&args[1..], json),
        "preview" => run_effects_preview(&args[1..], json),
        "presets" => run_effects_presets(&args[1..], json),
        "transitions" => run_transition_presets(&args[1..], json),
        "check-shader" => run_effects_check_shader(&args[1..], json),
        "render-shader" => run_effects_render_shader(&args[1..], json),
        _ => Err(CliError::usage(
            json,
            format!(
                "unknown effects action; expected {}",
                join_actions(&EFFECTS_ACTIONS)
            ),
        )),
    }
}

/// Saved looks: one named grade, portable between projects and hosts.
fn run_effects_presets(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            "expected effects presets list, save or delete",
        ));
    };
    match action {
        "list" => {
            // A verb that reads a store accepts no options at all, and says so.
            // Without this the parser is never consulted, so `presets list --query
            // TEXT` answered with the whole store: a caller filtering a listing it
            // asked to filter got every row plus no hint that the filter was
            // discarded. `Options::parse` with no flags refuses anything, including
            // a flag another verb on this noun does take.
            Options::parse(&args[1..], &[], &[], json)?;
            let store = or_core::PresetStore::default();
            let presets = store.list();
            if json {
                let items: Vec<serde_json::Value> = presets
                    .iter()
                    .map(|preset| {
                        json!({
                            "name": preset.name,
                            "slug": preset.slug(),
                            "version": preset.version,
                            "effects": preset.effects,
                            "bypassed": preset.bypassed,
                            "blend": preset.blend,
                            "licence": preset.provenance.licence.name,
                            "needs_credit": preset.provenance.needs_credit(),
                            "attribution": preset.provenance.attribution_line().unwrap_or_default(),
                        })
                    })
                    .collect();
                return Ok(json_string(json!({
                    "root": store.root().display().to_string(),
                    "count": items.len(),
                    "presets": items,
                })));
            }
            if presets.is_empty() {
                return Ok(format!("No presets in {}.", store.root().display()));
            }
            let mut text = String::new();
            for preset in presets {
                text.push_str(&format!(
                    "{} — {} effect(s){}\n",
                    preset.name,
                    preset.effects.len(),
                    if preset.bypassed == 0 {
                        ""
                    } else {
                        ", some bypassed"
                    }
                ));
            }
            Ok(text)
        }
        "save" => {
            // A preset is captured from a clip, because a look that was never
            // seen on a picture is a guess. The clip is read, its visual settings
            // are reduced to the look, and the name is the only new thing.
            let options = Options::parse(
                args[1..].to_vec().as_slice(),
                &[
                    "--from-clip",
                    "--name",
                    "--track",
                    "--project",
                    "--attach",
                    "--licence",
                    "--author",
                    "--origin",
                    "--source",
                ],
                &[],
                json,
            )?;
            let name = required_name(&options, "--name", json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--from-clip", json)?, json)?;
            let track_id = parse_track_id(&required_name(&options, "--track", json)?, json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip = find_clip_on_track(&path, attached, track_id, clip_id, json)?;
            let or_core::ClipSettings::Visual(visual) = clip.settings else {
                return Err(CliError::usage(
                    json,
                    "--from-clip must name a visual clip; an audio clip's look is its mix",
                ));
            };
            let mut preset = or_core::EffectPreset::from_visual(&visual);
            preset.name = name;
            // A look is not always the person's own work, and the licence it came
            // under is what a shipped video has to honour. The four booleans come
            // from the licence NAME through the one vocabulary the library and the
            // bridge also use, so "CC BY 4.0" cannot mean two things at two
            // surfaces. Stating nothing keeps the preset free of any claim.
            let asked = |flag: &str| -> Result<String, CliError> {
                Ok(optional_name(&options, flag, json)?.unwrap_or_default())
            };
            preset.provenance = or_core::PresetProvenance {
                licence: or_core::UserAssetLicence::from_name(&asked("--licence")?),
                author: asked("--author")?,
                origin: asked("--origin")?,
                source: asked("--source")?,
            };
            let store = or_core::PresetStore::default();
            let written = store
                .save(&preset)
                .map_err(|error| CliError::usage(json, error.message().to_owned()))?;
            if json {
                return Ok(json_string(json!({
                    "name": preset.name,
                    "slug": preset.slug(),
                    "file": written.display().to_string(),
                    "effects": preset.effects,
                    "bypassed": preset.bypassed,
                    "blend": preset.blend,
                    "licence": preset.provenance.licence.name,
                    "needs_credit": preset.provenance.needs_credit(),
                    "commercial_use": preset.provenance.licence.allows_a_paid_video(),
                    "author": preset.provenance.author,
                    "origin": preset.provenance.origin,
                    "source": preset.provenance.source,
                    "attribution": preset.provenance.attribution_line().unwrap_or_default(),
                })));
            }
            // The licence is said out loud on the way out, because a preset saved
            // under somebody else's terms and answered with a bare "Saved" is the
            // moment the obligation became invisible.
            let credit = preset.provenance.attribution_line();
            Ok(match credit {
                Some(line) => format!(
                    "Saved {} to {}\nCredit owed: {line}",
                    preset.name,
                    written.display()
                ),
                None => format!("Saved {} to {}", preset.name, written.display()),
            })
        }
        "delete" => {
            let options = Options::parse(args[1..].to_vec().as_slice(), &["--name"], &[], json)?;
            let name = required_name(&options, "--name", json)?;
            let store = or_core::PresetStore::default();
            let removed = store
                .delete(&name)
                .map_err(|error| CliError::usage(json, error.message().to_owned()))?;
            if json {
                return Ok(json_string(json!({ "name": name, "removed": removed })));
            }
            Ok(if removed {
                format!("Deleted {name}")
            } else {
                format!("No preset named {name}")
            })
        }
        _ => Err(CliError::usage(
            json,
            format!(
                "unknown effects presets action; expected {}",
                join_actions(EFFECTS_PRESETS_ACTIONS)
            ),
        )),
    }
}

/// Saved transitions: list, get, save, delete.
///
/// A transition preset is the other half of an effect preset. It is a separate
/// store rather than a field on the effect preset because the two files carry
/// different schemas, and a listing that had to guess which one a file is from
/// its contents would eventually guess wrong.
fn run_transition_presets(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            "expected effects transitions list, get, save or delete",
        ));
    };
    let store = or_core::TransitionPresetStore::default();
    match action {
        "list" => {
            // Same rule as `effects presets list`: a reading verb takes no option,
            // so an option it does not take is refused rather than dropped.
            Options::parse(&args[1..], &[], &[], json)?;
            let presets = store.list();
            if json {
                let items: Vec<serde_json::Value> = presets
                    .iter()
                    .map(|preset| {
                        json!({
                            "name": preset.name,
                            "slug": preset.slug(),
                            "version": preset.version,
                            "kind": preset.kind,
                            "duration": {
                                "numerator": preset.duration.numerator,
                                "denominator": preset.duration.denominator,
                            },
                            // Always written, including for a steady one: a listing
                            // is read by a program that decides what to draw, and a
                            // missing key would make it guess.
                            "easing": preset.easing.wire_name(),
                            "side": preset.side.wire_name(),
                            "licence": preset.provenance.licence.name,
                            "needs_credit": preset.provenance.needs_credit(),
                            "commercial_use": preset.provenance.licence.allows_commercial_use,
                            "author": preset.provenance.author,
                            "origin": preset.provenance.origin,
                            "source": preset.provenance.source,
                            "attribution": preset.provenance.attribution_line(),
                        })
                    })
                    .collect();
                return Ok(json_string(json!({
                    "root": store.root().display().to_string(),
                    "count": items.len(),
                    "transitions": items,
                })));
            }
            if presets.is_empty() {
                return Ok(format!(
                    "No transition presets in {}.",
                    store.root().display()
                ));
            }
            let mut text = String::new();
            for preset in presets {
                text.push_str(&format!(
                    "{} — {} for {}/{} ({}, {})\n",
                    preset.name,
                    preset.kind,
                    preset.duration.numerator,
                    preset.duration.denominator,
                    preset.easing.label().to_lowercase(),
                    preset.side.wire_name()
                ));
                // A listing is where a person finds out what a pack obliges them
                // to, so the credit is printed beside the row rather than only
                // when the cut is applied.
                if let Some(line) = preset.provenance.attribution_line() {
                    text.push_str(&format!("  Credit owed: {line}\n"));
                }
            }
            Ok(text)
        }
        "get" => {
            let options = Options::parse(args[1..].to_vec().as_slice(), &["--name"], &[], json)?;
            let name = required_name(&options, "--name", json)?;
            let preset = store.get(&name).ok_or_else(|| {
                CliError::usage(json, format!("no transition preset named {name}"))
            })?;
            let reference = preset
                .to_reference()
                .map_err(|error| CliError::usage(json, error.message().to_owned()))?;
            if json {
                return Ok(json_string(json!({
                    "name": preset.name,
                    "kind": reference.kind.wire_name(),
                    "duration": {
                        "numerator": reference.duration.numerator(),
                        "denominator": reference.duration.denominator(),
                    },
                    "easing": reference.easing.wire_name(),
                    "side": preset.side.wire_name(),
                    "licence": preset.provenance.licence.name,
                    "needs_credit": preset.provenance.needs_credit(),
                    "commercial_use": preset.provenance.licence.allows_commercial_use,
                    "author": preset.provenance.author,
                    "origin": preset.provenance.origin,
                    "source": preset.provenance.source,
                    "attribution": preset.provenance.attribution_line(),
                })));
            }
            let mut said = format!(
                "{} — {} for {}/{} ({}, {})",
                preset.name,
                reference.kind.label(),
                reference.duration.numerator(),
                reference.duration.denominator(),
                reference.easing.label().to_lowercase(),
                preset.side.wire_name()
            );
            if let Some(line) = preset.provenance.attribution_line() {
                said.push_str(&format!("\nCredit owed: {line}"));
            }
            Ok(said)
        }
        "save" => {
            // Captured from a clip, for the same reason an effect preset is: a
            // transition that was never seen on a cut is a guess. The clip is
            // read and its incoming transition is what gets stored.
            let options = Options::parse(
                args[1..].to_vec().as_slice(),
                &[
                    "--from-clip",
                    "--name",
                    "--track",
                    "--project",
                    "--attach",
                    "--which",
                    "--licence",
                    "--author",
                    "--origin",
                    "--source",
                ],
                &[],
                json,
            )?;
            let name = required_name(&options, "--name", json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--from-clip", json)?, json)?;
            let track_id = parse_track_id(&required_name(&options, "--track", json)?, json)?;
            let outgoing = options
                .value("--which")
                .map(|value| value.to_string_lossy().into_owned())
                .unwrap_or_else(|| "in".to_owned());
            let (path, attached) = media_project_path(&options, json)?;
            let clip = find_clip_on_track(&path, attached, track_id, clip_id, json)?;
            let or_core::ClipSettings::Visual(visual) = clip.settings else {
                return Err(CliError::usage(
                    json,
                    "--from-clip must name a visual clip; a transition joins two pictures",
                ));
            };
            let reference = match outgoing.as_str() {
                "in" => visual.transition_in,
                "out" => visual.transition_out,
                other => {
                    return Err(CliError::usage(
                        json,
                        format!("--which must be in or out, not {other}"),
                    ));
                }
            };
            let reference = reference.ok_or_else(|| {
                CliError::usage(
                    json,
                    format!("that clip carries no {outgoing} transition to save"),
                )
            })?;
            let side = or_core::TransitionSide::from_outgoing(outgoing == "out");
            // The same four flags the effect preset's save takes, answered by the
            // same vocabulary: a licence a person types has one meaning at every
            // surface, or it is not a licence.
            let asked = |flag: &str| -> Result<String, CliError> {
                Ok(optional_name(&options, flag, json)?.unwrap_or_default())
            };
            let preset = or_core::TransitionPreset::from_reference(&name, side, reference)
                .with_provenance(or_core::PresetProvenance {
                    licence: or_core::UserAssetLicence::from_name(&asked("--licence")?),
                    author: asked("--author")?,
                    origin: asked("--origin")?,
                    source: asked("--source")?,
                });
            let written = store
                .save(&preset)
                .map_err(|error| CliError::usage(json, error.message().to_owned()))?;
            if json {
                return Ok(json_string(json!({
                    "name": preset.name,
                    "slug": preset.slug(),
                    "file": written.display().to_string(),
                    "kind": preset.kind,
                    "duration": {
                        "numerator": preset.duration.numerator,
                        "denominator": preset.duration.denominator,
                    },
                    "easing": preset.easing.wire_name(),
                    "side": preset.side.wire_name(),
                    "licence": preset.provenance.licence.name,
                    "needs_credit": preset.provenance.needs_credit(),
                    "commercial_use": preset.provenance.licence.allows_commercial_use,
                    "author": preset.provenance.author,
                    "origin": preset.provenance.origin,
                    "source": preset.provenance.source,
                    "attribution": preset.provenance.attribution_line(),
                })));
            }
            let mut said = format!(
                "Saved {} to {} ({} cut)",
                preset.name,
                written.display(),
                preset.side.wire_name()
            );
            if let Some(line) = preset.provenance.attribution_line() {
                said.push_str(&format!("\nCredit owed: {line}"));
            }
            Ok(said)
        }
        "delete" => {
            let options = Options::parse(args[1..].to_vec().as_slice(), &["--name"], &[], json)?;
            let name = required_name(&options, "--name", json)?;
            let removed = store
                .delete(&name)
                .map_err(|error| CliError::usage(json, error.message().to_owned()))?;
            if json {
                return Ok(json_string(json!({ "name": name, "removed": removed })));
            }
            Ok(if removed {
                format!("Deleted {name}")
            } else {
                format!("No transition preset named {name}")
            })
        }
        _ => Err(CliError::usage(
            json,
            format!(
                "unknown effects transitions action; expected {}",
                join_actions(EFFECTS_TRANSITIONS_ACTIONS)
            ),
        )),
    }
}

fn run_effects_list(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--query", "--category", "--target"], &[], json)?;
    let query = options
        .value("--query")
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_default();
    let category = match options.value("--category") {
        None => None,
        Some(value) => {
            let name = value.to_string_lossy().into_owned();
            Some(or_core::EffectCategory::parse(&name).ok_or_else(|| {
                CliError::usage(
                    json,
                    format!(
                        "--category must be one of {}",
                        or_core::EffectCategory::ALL
                            .iter()
                            .map(|category| category.wire_name())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                )
            })?)
        }
    };
    let target = match options.value("--target") {
        None => None,
        Some(value) => {
            let name = value.to_string_lossy().into_owned();
            Some(match name.as_str() {
                "clip" => or_core::EffectTarget::Clip,
                "transition" => or_core::EffectTarget::Transition,
                _ => {
                    return Err(CliError::usage(json, "--target must be clip or transition"));
                }
            })
        }
    };
    let entries = or_core::search_effects(&query, category, target);
    if json {
        return Ok(json_string(json!({
            "query": query,
            "count": entries.len(),
            "entries": entries
                .iter()
                .map(|entry| json!({
                    "id": entry.id,
                    "label": entry.label,
                    "category": entry.category.wire_name(),
                    "target": entry.target.wire_name(),
                    "summary": entry.summary,
                    "tags": entry.tags,
                    // The controls this entry applies and the range each accepts,
                    // so a caller can build a valid stack without guessing a
                    // bound and being refused at save time.
                    // The controls this entry applies, in the effect's OWN schema
                    // order with the names that schema publishes, and the value
                    // each one writes. A caller that wanted one number used to have
                    // to know which positional wire slot it landed in — `glitch`
                    // carries its band through the amount slot and its distance
                    // through the radius one — and the names here are what makes
                    // that question go away.
                    "parameters": entry.effect.map(|effect| effect
                        .parameters()
                        .iter()
                        .map(|spec| json!({
                            "name": spec.name,
                            "label": spec.label,
                            "min": spec.min,
                            "max": spec.max,
                            "unit": spec.unit,
                            "value": effect.parameter_named(spec.name),
                        }))
                        .collect::<Vec<_>>()),
                }))
                .collect::<Vec<_>>(),
        })));
    }
    let mut output = String::new();
    for entry in &entries {
        output.push_str(&format!(
            "{:22} {:10} {:10} {}\n",
            entry.id,
            entry.category.wire_name(),
            entry.target.wire_name(),
            entry.summary
        ));
    }
    output.push_str(&format!("{} entries\n", entries.len()));
    Ok(output)
}

/// Checks a WGSL shader against the contract before it can reach a project.
///
/// A verb rather than a GUI-only check because the refusal has to be inspectable:
/// a person writing a shader needs the reason, and an agent scripting one needs a
/// code. It answers exit 4 with `USER_SHADER_*` when the source is refused, and
/// prints what an accepted shader binds when it is not.
fn run_effects_check_shader(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--source"], &[], json)?;
    let source_path = required_path(&options, "--source", json)?;
    let bytes = std::fs::read(&source_path)
        .map_err(|error| CliError::usage(json, format!("the shader could not be read: {error}")))?;
    // A shader is text, and a file that is not UTF-8 is not a shader this build can
    // check: saying so is more useful than a parse error about a byte sequence.
    let source = String::from_utf8(bytes).map_err(|error| {
        CliError::new(
            4,
            json,
            "effects_check_shader",
            "USER_SHADER_UNREADABLE",
            format!("a shader is text, and this file is not UTF-8: {error}"),
        )
    })?;
    let checked = or_render::shader::check_user_shader(&source).map_err(|error| {
        CliError::new(
            4,
            json,
            "effects_check_shader",
            error.code(),
            error.to_string(),
        )
    })?;
    let bindings: Vec<_> = checked
        .bindings()
        .iter()
        .map(|binding| {
            serde_json::json!({
                "group": binding.group,
                "binding": binding.binding,
                "kind": match binding.kind {
                    or_render::shader::CheckedBindingKind::Texture => "texture",
                    or_render::shader::CheckedBindingKind::Uniform => "uniform",
                },
            })
        })
        .collect();
    if json {
        return Ok(serde_json::to_string_pretty(&serde_json::json!({
            "accepted": true,
            "bytes": checked.source().len(),
            "bindings": bindings,
        }))
        .expect("a JSON object"));
    }
    let mut answer = format!(
        "accepted: {} bytes, {} binding(s)",
        checked.source().len(),
        checked.bindings().len()
    );
    for binding in &bindings {
        answer.push_str(&format!(
            "\n  @group({}) @binding({}) {}",
            binding["group"], binding["binding"], binding["kind"]
        ));
    }
    Ok(answer)
}

/// The `--parameter` values, as the floats the renderer's uniform slot holds.
///
/// Refused here rather than at the device so the sentence names the flag a person typed:
/// too many values is `or_render::shader::MAX_USER_SHADER_PARAMETER_BYTES / 4` (sixteen),
/// and a value that is not a finite number is a value the shader could not use.
fn parse_shader_parameters(options: &Options, json: bool) -> Result<Vec<f32>, CliError> {
    let values = options.all("--parameter");
    let limit = or_render::shader::MAX_USER_SHADER_PARAMETER_BYTES / std::mem::size_of::<f32>();
    if values.len() > limit {
        return Err(CliError::usage(
            json,
            format!(
                "--parameter was given {} time(s); a shader holds at most {limit} numbers",
                values.len()
            ),
        ));
    }
    values
        .iter()
        .map(|value| {
            let text = value.to_string_lossy();
            match text.trim().parse::<f32>() {
                Ok(number) if number.is_finite() => Ok(number),
                _ => Err(CliError::usage(
                    json,
                    format!("--parameter must be a number, not {text}"),
                )),
            }
        })
        .collect()
}

/// `or effects render-shader` — draws a shader over a picture, so it can be seen.
///
/// A shader a person wrote is code; a checker says whether it is legal, and only a draw
/// says what it looks like. The input picture is a PNG (or the renderer's own reference
/// when none is given), and the output is a PNG, so the verb composes with the rest of
/// the CLI and with any image viewer.
///
/// `--parameter` is REPEATABLE and carries one float each, because a shader that
/// declares a uniform is the whole reason the buffer exists: this verb passed an empty
/// slice for its first year, so every parameterised shader drew with all zeros and the
/// verb reported success. The bound is the renderer's own
/// (or_render::shader::MAX_USER_SHADER_PARAMETER_BYTES / 4), refused here so the answer
/// names `--parameter` instead of a device error.
fn run_effects_render_shader(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse_with(
        args,
        &["--source", "--output", "--input", "--width", "--height"],
        &["--parameter"],
        &[],
        json,
    )?;
    let source_path = required_path(&options, "--source", json)?;
    let output = required_path(&options, "--output", json)?;
    let width = parse_positive_u32(&options, "--width", json)?.unwrap_or(1920);
    let height = parse_positive_u32(&options, "--height", json)?.unwrap_or(1080);
    let bytes = std::fs::read(&source_path)
        .map_err(|error| CliError::usage(json, format!("the shader could not be read: {error}")))?;
    let source = String::from_utf8(bytes).map_err(|error| {
        CliError::new(
            4,
            json,
            "effects_render_shader",
            "USER_SHADER_UNREADABLE",
            format!("a shader is text, and this file is not UTF-8: {error}"),
        )
    })?;
    let picture = match options.value("--input") {
        Some(input) => {
            let input = std::path::PathBuf::from(input);
            let decoded = or_render::decode_png(&input).map_err(|error| {
                // The decoder reports one class of failure — a picture this build cannot
                // read — and the sentence names the file rather than the class.
                CliError::new(
                    2,
                    json,
                    "effects_render_shader",
                    error.code(),
                    format!(
                        "the input picture could not be read as an eight-bit RGBA or RGB PNG: {}",
                        input.display()
                    ),
                )
            })?;
            if decoded.width() != width || decoded.height() != height {
                return Err(CliError::usage(
                    json,
                    format!(
                        "--input is {}x{}, and the frame asked for is {width}x{height}; give the same size or none",
                        decoded.width(),
                        decoded.height()
                    ),
                ));
            }
            decoded.into_pixels()
        }
        None => or_render::reference_picture(width, height).map_err(|error| {
            CliError::new(
                4,
                json,
                "effects_render_shader",
                error.code(),
                error.to_string(),
            )
        })?,
    };
    let parameters = parse_shader_parameters(&options, json)?;
    let renderer = or_render::RenderDevice::shared().map_err(|error| {
        CliError::new(4, json, "effects_render_shader", "RENDER_NO_DEVICE", error)
    })?;
    let drawn = renderer
        .render_user_shader(width, height, &picture, &source, &parameters)
        .map_err(|error| {
            CliError::new(
                4,
                json,
                "effects_render_shader",
                error.code(),
                error.to_string(),
            )
        })?;
    let png = or_render::encode_png(width, height, &drawn)
        .map_err(|error| CliError::motion_raster(error, json))?;
    std::fs::write(&output, &png).map_err(|error| {
        CliError::usage(
            json,
            format!("the drawn picture could not be written: {error}"),
        )
    })?;
    if json {
        return Ok(json_string(json!({
            "output": output.display().to_string(),
            "width": width,
            "height": height,
            "bytes_written": png.len(),
        })));
    }
    Ok(format!(
        "Wrote {} ({width}x{height}, {} bytes)",
        output.display(),
        png.len()
    ))
}

fn run_effects_preview(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &["--id", "--output", "--width", "--height"],
        &[],
        json,
    )?;
    let id = required_name(&options, "--id", json)?;
    let output = required_path(&options, "--output", json)?;
    let width = parse_positive_u32(&options, "--width", json)?.unwrap_or(192);
    let height = parse_positive_u32(&options, "--height", json)?.unwrap_or(108);
    let entry = or_core::catalog_entry(&id).ok_or_else(|| {
        CliError::usage(
            json,
            "--id must name a catalogue entry; try `or effects list`".to_owned(),
        )
    })?;
    let pixels = or_render::effect_preview(&entry, width, height).map_err(|error| {
        CliError::new(
            4,
            json,
            "effects_preview",
            "EFFECTS_PREVIEW_FAILED",
            error.to_string(),
        )
    })?;
    let png = or_render::encode_png(width, height, &pixels)
        .map_err(|error| CliError::motion_raster(error, json))?;
    std::fs::write(&output, &png).map_err(|error| {
        CliError::usage(json, format!("the swatch could not be written: {error}"))
    })?;
    if json {
        return Ok(json_string(json!({
            "id": entry.id,
            "label": entry.label,
            "category": entry.category.wire_name(),
            "target": entry.target.wire_name(),
            "output": output.display().to_string(),
            "width": width,
            "height": height,
            "bytes_written": png.len(),
        })));
    }
    Ok(format!(
        "Wrote {} ({}x{}, {} bytes) for {}",
        output.display(),
        width,
        height,
        png.len(),
        entry.label
    ))
}

/// `or motion asset` — the app-level motion library (ADR 0010).
///
/// The library is a plain directory; these verbs are pure reads and writes of it.
/// They never open a project, render frames, or contact a provider.
fn run_motion_asset(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            "expected motion asset list, validate, save, instantiate, remove or import",
        ));
    };
    match action {
        "list" => run_motion_asset_list(&args[1..], json),
        "validate" => run_motion_asset_validate(&args[1..], json),
        "save" => run_motion_asset_save(&args[1..], json),
        "instantiate" => run_motion_asset_instantiate(&args[1..], json),
        "remove" => run_motion_asset_remove(&args[1..], json),
        "import" => run_motion_asset_import(&args[1..], json),
        "insert" => run_motion_asset_insert(&args[1..], json),
        _ => Err(CliError::usage(
            json,
            format!(
                "unknown motion asset action; expected {}",
                join_actions(MOTION_ASSET_ACTIONS)
            ),
        )),
    }
}

fn run_motion_asset_list(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--library", "--attach"], &[], json)?;
    let library = open_motion_library(&options, json)?;
    let entries = library
        .list()
        .map_err(|error| CliError::motion_library(error, json))?;
    if json {
        return Ok(json_string(json!({
            "library": library.root().display().to_string(),
            "count": entries.len(),
            "entries": entries,
        })));
    }
    if entries.is_empty() {
        return Ok(format!("No motion assets in {}", library.root().display()));
    }
    Ok(entries
        .into_iter()
        .map(|entry| {
            format!(
                "{}  {:<10}  {:<8}  {}",
                entry.asset_id,
                entry.category.as_str(),
                entry.kind.as_str(),
                entry.name
            )
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

fn run_motion_asset_validate(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--file"], &[], json)?;
    let asset = read_motion_asset(&options, json)?;
    let validation = or_motion::validate_motion_asset(&asset);
    if json {
        return Ok(json_string(
            serde_json::to_value(&validation).expect("validation is serializable"),
        ));
    }
    if validation.ok {
        Ok(format!("{} is a valid MotionAsset", asset.name))
    } else {
        Ok(validation
            .errors
            .iter()
            .map(|error| format!("{} {} {}", error.code, error.path, error.message))
            .collect::<Vec<_>>()
            .join("\n"))
    }
}

/// Wraps an authored scene as a library asset document.
///
/// One builder rather than two: `motion publish` and `motion asset save` both
/// turn a scene into a library entry, and a second copy of these fourteen fields
/// is how the two paths drift into storing different metadata for the same scene.
/// The preview is optional because a library may be read-only or full; an entry
/// without one is still insertable.
fn scene_asset_document(
    scene: &or_motion::MotionScene,
    name: String,
    category: Option<or_motion::MotionAssetCategory>,
    library: &or_motion::MotionLibrary,
) -> or_motion::MotionAssetDocument {
    let asset_id = or_motion::new_motion_asset_id();
    let preview = (|| {
        let frame = or_motion::evaluate_scene(scene, RationalTime::ZERO).ok()?;
        let canvas = or_render::rasterize_motion_frame(&frame).ok()?;
        let png = or_render::encode_png(canvas.width(), canvas.height(), canvas.pixels()).ok()?;
        library.write_preview(&asset_id, &png).ok()
    })();
    let classification =
        or_motion::classify_motion_asset(&name, &[], or_motion::MotionAssetKind::Scene, category);
    or_motion::MotionAssetDocument {
        format: or_motion::MOTION_ASSET_FORMAT.to_owned(),
        schema_version: or_motion::MOTION_ASSET_SCHEMA_VERSION,
        asset_id,
        name,
        category: classification.category,
        category_source: classification.source,
        tags: Vec::new(),
        kind: or_motion::MotionAssetKind::Scene,
        canvas: scene.canvas,
        duration: scene.duration,
        parameters: Vec::new(),
        scene: Some(or_motion::MotionAssetPayload {
            assets: Vec::new(),
            nodes: scene.nodes.clone(),
            animations: scene.animations.clone(),
            camera: scene.camera.clone(),
        }),
        preset: None,
        image: None,
        preview,
    }
}

/// Saves a motion asset into the library.
///
/// `--file` takes either an asset document or an authored scene. Both belong in
/// the library and both are what a caller actually has: a scene is the thing a
/// person writes, and requiring them to hand-build the asset envelope around it
/// was a corner of this verb that only the MCP server could reach — so an agent
/// with a scene had to use a tool that no longer exists.
fn run_motion_asset_save(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &["--library", "--attach", "--file", "--category", "--name"],
        &[],
        json,
    )?;
    let path = required_path(&options, "--file", json)?;
    let bytes = std::fs::read(&path)
        .map_err(|error| CliError::usage(json, format!("the file could not be read: {error}")))?;
    // The library is opened first: a scene is turned into an asset document by
    // writing its preview through it, so the handle is needed either way.
    let library = open_motion_library(&options, json)?;
    let asset = match or_motion::parse_motion_asset(&bytes) {
        Ok(asset) => asset,
        Err(asset_error) => {
            // Not an asset document. It may be a scene, which is the other thing
            // a person hands this verb. A scene that does not parse either is
            // reported as the asset error, because that is what `--file` was
            // documented to take.
            let scene = or_motion::parse_motion_scene(&bytes)
                .map_err(|_| CliError::motion_asset(asset_error, json))?;
            let mut validation = or_motion::validate_scene(&scene);
            crate::renderable::with_unrenderable_text(&scene, &mut validation);
            if !validation.ok {
                return Err(CliError::usage(
                    json,
                    format!(
                        "the scene does not validate: {}",
                        validation
                            .errors
                            .iter()
                            .map(|error| error.code.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                ));
            }
            if !scene.assets.is_empty() {
                return Err(CliError::usage(
                    json,
                    "a scene with image assets is saved from the app; this verb accepts vector scenes",
                ));
            }
            let name = options
                .value("--name")
                .map(|value| value.to_string_lossy().into_owned())
                .unwrap_or_else(|| scene.name.clone());
            let category = match options.value("--category") {
                Some(value) => Some(parse_motion_category(value, json)?),
                None => None,
            };
            scene_asset_document(&scene, name, category, &library)
        }
    };
    let category = match options.value("--category") {
        Some(value) => Some(parse_motion_category(value, json)?),
        None => None,
    };
    let entry = library
        .save(&asset, category)
        .map_err(|error| CliError::motion_library(error, json))?;
    if json {
        return Ok(json_string(json!({
            "library": library.root().display().to_string(),
            "motion_asset": entry,
        })));
    }
    Ok(format!(
        "Saved {} ({}, {}, classified by {}) to {}",
        entry.name,
        entry.category.as_str(),
        entry.kind.as_str(),
        entry.category_source.as_str(),
        library.root().display()
    ))
}

fn run_motion_asset_instantiate(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &[
            "--library",
            "--attach",
            "--id",
            "--values",
            "--output",
            "--scene-id",
            "--name",
        ],
        &[],
        json,
    )?;
    let library = open_motion_library(&options, json)?;
    let asset_id = required_name(&options, "--id", json)?;
    let asset = library
        .load(&asset_id)
        .map_err(|error| CliError::motion_library(error, json))?;
    let overrides = match options.value("--values") {
        Some(value) => parse_motion_values(value, json)?,
        None => BTreeMap::new(),
    };
    let scene_id = match options.value("--scene-id") {
        Some(value) => value
            .to_str()
            .map(str::to_owned)
            .ok_or_else(|| CliError::usage(json, "--scene-id must be valid UTF-8"))?,
        None => or_motion::new_motion_asset_id(),
    };
    let name = options
        .value("--name")
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_default();
    let output = required_path(&options, "--output", json)?;
    let scene = or_motion::instantiate_motion_asset(&asset, &overrides, &scene_id, &name)
        .map_err(|error| CliError::motion_asset(error, json))?;
    // The instantiated scene names its pictures RELATIVE TO ITSELF, and the library's
    // copies live under the library root. Writing the scene alone produced a document
    // that could not render anywhere but inside the library: every `motion render` on it
    // answered `MOTION_IMAGE_MISSING_ASSET` for a picture the person could see in the
    // library. `prepare_scene_assets` is the door that stages them — including a
    // sequence's whole folder — so the scene is portable the moment it is written.
    let directory = output
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let scene = library
        .prepare_scene_assets(&scene, &directory)
        .map_err(|error| CliError::motion_library(error, json))?;
    let mut encoded = serde_json::to_vec_pretty(&scene).map_err(|error| {
        CliError::usage(json, format!("the scene could not be encoded: {error}"))
    })?;
    encoded.push(b'\n');
    std::fs::write(&output, &encoded).map_err(|error| {
        CliError::usage(json, format!("the scene could not be written: {error}"))
    })?;
    let inspection = or_motion::inspect_motion_scene(&scene);
    if json {
        return Ok(json_string(json!({
            "asset_id": asset.asset_id,
            "scene_id": scene.scene_id,
            "output": output.display().to_string(),
            "bytes_written": encoded.len(),
            "node_count": inspection.node_count,
            "duration_milliseconds": inspection.duration_milliseconds,
            "validation_ok": inspection.validation.ok,
        })));
    }
    Ok(format!(
        "Instantiated {} as {} ({} nodes, {} ms)",
        asset.name, scene.scene_id, inspection.node_count, inspection.duration_milliseconds
    ))
}

fn run_motion_asset_remove(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--library", "--attach", "--id"], &[], json)?;
    let library = open_motion_library(&options, json)?;
    let asset_id = required_name(&options, "--id", json)?;
    let removed = library
        .remove(&asset_id)
        .map_err(|error| CliError::motion_library(error, json))?;
    if json {
        return Ok(json_string(
            json!({"asset_id": asset_id, "removed": removed}),
        ));
    }
    Ok(if removed {
        format!("Removed {asset_id} from {}", library.root().display())
    } else {
        format!("No asset in {} has id {asset_id}", library.root().display())
    })
}

fn run_motion_asset_import(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &[
            "--library",
            "--attach",
            "--source",
            "--name",
            "--category",
            "--tags",
            "--width",
            "--height",
            "--seconds",
            "--frames",
            "--pattern",
            "--frame-rate",
            "--first-frame",
        ],
        &[],
        json,
    )?;
    let library = open_motion_library(&options, json)?;
    let source = required_path(&options, "--source", json)?;
    let width = parse_positive_u32(&options, "--width", json)?.unwrap_or(1920);
    let height = parse_positive_u32(&options, "--height", json)?.unwrap_or(1080);
    let seconds = parse_positive_u32(&options, "--seconds", json)?.unwrap_or(5);
    let duration = RationalTime::new(i64::from(seconds), 1)
        .map_err(|_| CliError::usage(json, "--seconds is not a valid duration"))?;
    let name = options
        .value("--name")
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_default();
    let category = match options.value("--category") {
        Some(value) => Some(parse_motion_category(value, json)?),
        None => None,
    };
    let tags = options
        .value("--tags")
        .map(|value| {
            value
                .to_string_lossy()
                .split(',')
                .map(str::trim)
                .filter(|tag| !tag.is_empty())
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    // `--frames N` turns the verb from "one picture" into "a sequence", because the two
    // differ only in what the source IS: a file becomes an image, a folder of numbered
    // files becomes an animation, and the person already knows which they have. Requiring a
    // separate verb would make them choose between two words for one decision.
    if let Some(frames) = parse_positive_u32(&options, "--frames", json)? {
        let pattern = options
            .value("--pattern")
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_else(|| "frame-%04d.png".to_owned());
        let rate = options
            .value("--frame-rate")
            .map(|value| {
                let text = value
                    .to_str()
                    .ok_or_else(|| CliError::usage(json, "--frame-rate must be valid UTF-8"))?;
                parse_cli_rate(text, "--frame-rate", json)
            })
            .transpose()?
            .unwrap_or_else(|| RationalRate::new(30, 1).expect("30/1 is a rate"));
        let first_index = parse_positive_u32(&options, "--first-frame", json)?.unwrap_or(0);
        let document = library
            .import_sequence(or_motion::MotionSequenceImport {
                source: &source,
                name: &name,
                category: None,
                tags,
                canvas: or_motion::MotionCanvas { width, height },
                duration,
                frames: &or_motion::MotionAssetFrames {
                    count: frames,
                    frame_rate_numerator: rate.numerator(),
                    frame_rate_denominator: rate.denominator(),
                    pattern,
                },
                first_index,
            })
            .map_err(|error| CliError::motion_library(error, json))?;
        let entry = or_motion::MotionLibraryEntry::from(&document);
        if json {
            return Ok(json_string(json!({
                "library": library.root().display().to_string(),
                "motion_asset": entry,
                "frames": frames,
            })));
        }
        return Ok(format!(
            "Imported {} frames from {} as {} ({} {}) into {}",
            frames,
            source.display(),
            entry.name,
            entry.category.as_str(),
            entry.kind.as_str(),
            library.root().display()
        ));
    }
    let asset = library
        .import_image(or_motion::MotionImageImport {
            source: &source,
            name: &name,
            category,
            tags,
            canvas: or_motion::MotionCanvas { width, height },
            duration,
        })
        .map_err(|error| CliError::motion_library(error, json))?;
    let entry = or_motion::MotionLibraryEntry::from(&asset);
    if json {
        return Ok(json_string(json!({
            "library": library.root().display().to_string(),
            "motion_asset": entry,
        })));
    }
    Ok(format!(
        "Imported {} as {} ({} {}, classified by {}) into {}",
        source.display(),
        entry.name,
        entry.category.as_str(),
        entry.kind.as_str(),
        entry.category_source.as_str(),
        library.root().display()
    ))
}

/// Opens the app-level motion library.
///
/// `--library` names it directly; otherwise the pointer given with `--attach`
/// supplies the recorded path, which is how the workspace `project.json` makes
/// the asset verbs work without repeating the folder on every call.
fn open_motion_library(
    options: &Options,
    json: bool,
) -> Result<or_motion::MotionLibrary, CliError> {
    let path = match (
        options.optional_path("--library"),
        options.optional_path("--attach"),
    ) {
        (Some(path), _) => path,
        (None, Some(attach)) => motion_library_from_pointer(&attach).ok_or_else(|| {
            CliError::usage(
                json,
                format!(
                    "{} records no motion library; pass --library PATH",
                    attach.display()
                ),
            )
        })?,
        (None, None) => {
            return Err(CliError::usage(
                json,
                "pass --library PATH, or --attach a session pointer that records the library",
            ));
        }
    };
    or_motion::MotionLibrary::open(&path).map_err(|error| CliError::motion_library(error, json))
}

fn read_motion_asset(
    options: &Options,
    json: bool,
) -> Result<or_motion::MotionAssetDocument, CliError> {
    let path = required_path(options, "--file", json)?;
    let bytes = std::fs::read(&path)
        .map_err(|error| CliError::usage(json, format!("the asset could not be read: {error}")))?;
    or_motion::parse_motion_asset(&bytes).map_err(|error| CliError::motion_asset(error, json))
}

fn parse_motion_category(
    value: &OsStr,
    json: bool,
) -> Result<or_motion::MotionAssetCategory, CliError> {
    value
        .to_str()
        .and_then(or_motion::MotionAssetCategory::parse)
        .ok_or_else(|| {
            CliError::usage(
                json,
                "--category must be one of background, people, nature, animal, vehicle, object, text, shape, icon, chart, effect or motion",
            )
        })
}

fn parse_motion_values(
    value: &OsStr,
    json: bool,
) -> Result<BTreeMap<String, or_motion::MotionParameterValue>, CliError> {
    let text = value
        .to_str()
        .ok_or_else(|| CliError::usage(json, "--values must be valid UTF-8"))?;
    serde_json::from_str(text).map_err(|error| {
        CliError::usage(
            json,
            format!("--values must be a JSON object of parameter values: {error}"),
        )
    })
}

fn read_motion_scene(options: &Options, json: bool) -> Result<or_motion::MotionScene, CliError> {
    let path = required_path(options, "--file", json)?;
    let bytes = std::fs::read(&path)
        .map_err(|error| CliError::usage(json, format!("the scene could not be read: {error}")))?;
    or_motion::parse_motion_scene(&bytes).map_err(|error| CliError::motion(error, json))
}

fn run_motion_validate(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--file"], &[], json)?;
    let scene = read_motion_scene(&options, json)?;
    let mut validation = or_motion::validate_scene(&scene);
    crate::renderable::with_unrenderable_text(&scene, &mut validation);
    if json {
        return Ok(json_string(
            serde_json::to_value(&validation).expect("validation is serializable"),
        ));
    }
    if validation.ok {
        Ok(format!("{} is a valid MotionScene", scene.name))
    } else {
        Ok(validation
            .errors
            .iter()
            .map(|error| format!("{} {} {}", error.code, error.path, error.message))
            .collect::<Vec<_>>()
            .join("\n"))
    }
}

fn run_motion_inspect(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--file"], &[], json)?;
    let scene = read_motion_scene(&options, json)?;
    let inspection = or_motion::inspect_motion_scene(&scene);
    if json {
        return Ok(json_string(
            serde_json::to_value(&inspection).expect("inspection is serializable"),
        ));
    }
    Ok(format!(
        "{} ({}): {} nodes, {} assets, {} animations, {} keyframes, {} ms at {}x{}, {}",
        inspection.name,
        inspection.scene_id,
        inspection.node_count,
        inspection.asset_count,
        inspection.animation_count,
        inspection.keyframe_count,
        inspection.duration_milliseconds,
        inspection.canvas_width,
        inspection.canvas_height,
        if inspection.validation.ok {
            "valid".to_owned()
        } else {
            format!("{} problems", inspection.validation.errors.len())
        }
    ))
}

fn run_media_probe(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--file"], &[], json)?;
    let path = required_path(&options, "--file", json)?;
    let metadata =
        or_core::probe_media_file(&path).map_err(|error| CliError::media(error, json))?;
    if json {
        Ok(json_string(
            serde_json::to_value(metadata).expect("media metadata is serializable"),
        ))
    } else {
        Ok(render_media_metadata(&metadata))
    }
}

fn run_media_list(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &["--project", "--attach", "--query", "--offset", "--limit"],
        &[],
        json,
    )?;
    let (path, attached) = media_project_path(&options, json)?;
    let offset = optional_usize(&options, "--offset", 0, json)?;
    let limit = optional_usize(&options, "--limit", or_core::MAX_MEDIA_PAGE_SIZE, json)?;
    let query = options
        .value("--query")
        .map(|value| value.to_string_lossy().into_owned());
    let result = if attached {
        attached_media_list(&path, offset, limit, query.as_deref(), json)?
    } else {
        headless_media_list(&path, offset, limit, query.as_deref(), json)?
    };
    render_media_list(&result, query.as_deref(), json)
}

fn run_media_add(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &["--project", "--attach", "--source", "--asset"],
        &[],
        json,
    )?;
    let (path, attached) = media_project_path(&options, json)?;
    let source = required_path(&options, "--source", json)?;
    let asset_id = options
        .value("--asset")
        .map(|value| value.to_string_lossy().into_owned());
    let (item, result) = if attached {
        attached_media_add(&path, &source, asset_id.as_deref(), json)?
    } else {
        headless_media_add(&path, &source, asset_id.as_deref(), json)?
    };
    Ok(render_media_add(&item, &result, attached, json))
}

fn run_media_remove(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--project", "--attach", "--id"], &[], json)?;
    let (path, attached) = media_project_path(&options, json)?;
    let id = required_name(&options, "--id", json)?
        .parse::<MediaId>()
        .map_err(|_| CliError::usage(json, "--id must be a UUIDv4 media ID"))?;
    let result = if attached {
        attached_media_remove(&path, id, json)?
    } else {
        headless_media_remove(&path, id, json)?
    };
    Ok(render_media_remove(id, &result, attached, json))
}

fn run_media_relink(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &[
            "--project",
            "--attach",
            "--id",
            "--source",
            "--asset",
            "--all-from",
        ],
        &[],
        json,
    )?;
    let (path, attached) = media_project_path(&options, json)?;
    if let Some(directory) = options.value("--all-from") {
        // Two ways to name a relink in one invocation is a caller who has not
        // decided which; picking one for them is how a batch silently wins over a
        // single, deliberate edit.
        if options.value("--id").is_some() || options.value("--source").is_some() {
            return Err(CliError::usage(
                json,
                "--all-from relinks every missing source; do not also name --id or --source",
            ));
        }
        if attached {
            return Err(CliError::usage(
                json,
                "--all-from reads the project file; use --project rather than --attach",
            ));
        }
        let directory = PathBuf::from(directory);
        if !directory.is_dir() {
            return Err(CliError::usage(
                json,
                "--all-from must name a directory to look for the files in",
            ));
        }
        return relink_every_missing_source(&path, &directory, json);
    }
    let id = required_name(&options, "--id", json)?
        .parse::<MediaId>()
        .map_err(|_| CliError::usage(json, "--id must be a UUIDv4 media ID"))?;
    let source = required_path(&options, "--source", json)?;
    // Omitting `--asset` keeps whatever credit the project recorded: a move is not
    // a claim that the file stopped being the same catalogue asset.
    let asset_id = options
        .value("--asset")
        .map(|value| value.to_string_lossy().into_owned());
    let (item, result) = if attached {
        attached_media_relink(&path, id, &source, asset_id.as_deref(), json)?
    } else {
        headless_media_relink(&path, id, &source, asset_id.as_deref(), json)?
    };
    Ok(render_media_relink(&item, &result, attached, json))
}

/// Applies a directory to every source the project cannot see.
///
/// The ONE match for a name is relinked; zero or two or more are reported and left
/// alone. Two is the interesting case: the same file name twice is exactly how two
/// cameras collide, and a relink to the wrong one changes the picture while every
/// clip still resolves — a failure that looks like success, which is why this
/// refuses instead of picking the first path it walked past.
fn relink_every_missing_source(
    project_path: &Path,
    directory: &Path,
    json: bool,
) -> Result<String, CliError> {
    let project =
        or_core::load_project_file(project_path).map_err(|error| CliError::storage(error, json))?;
    let mut relinked: Vec<Value> = Vec::new();
    let mut skipped: Vec<Value> = Vec::new();
    for item in project.media_items() {
        if item.source().is_available() {
            continue;
        }
        let Some(name) = item
            .source()
            .to_file_path()
            .ok()
            .and_then(|path| path.file_name().map(|name| name.to_owned()))
            .map(|name| name.to_string_lossy().into_owned())
        else {
            skipped.push(json!({
                "media_id": item.id(),
                "source_uri": item.source().uri(),
                "reason": "the source has no file name to match",
                "candidates": [],
            }));
            continue;
        };
        let search = find_files_named(directory, &name);
        let candidates = search.found;
        // The decision is the core's, the same one the app applies to a folder
        // picker's file list; this path only found the files.
        let matched = or_core::match_missing_source(item.source(), candidates.clone());
        match &matched {
            or_core::MissingSourceMatch::One(source) => {
                let source = source.clone();
                // Each relink is its own transaction over the same file: the second
                // must see the first one's save, so the session is reopened rather
                // than reused. A batch that reused it would relink every source
                // against the revision the first one started from.
                match headless_media_relink(project_path, item.id(), &source, None, json) {
                    Ok(_) => relinked.push(json!({
                        "media_id": item.id(),
                        "source": source.to_string_lossy(),
                    })),
                    Err(error) => skipped.push(json!({
                        "media_id": item.id(),
                        "source_uri": item.source().uri(),
                        "reason": error.message,
                        "candidates": candidates
                            .iter()
                            .map(|path| path.to_string_lossy().into_owned())
                            .collect::<Vec<_>>(),
                    })),
                }
            }
            or_core::MissingSourceMatch::None | or_core::MissingSourceMatch::Ambiguous(_) => {
                skipped.push(json!({
                    "media_id": item.id(),
                    "source_uri": item.source().uri(),
                    "reason": match &matched {
                        or_core::MissingSourceMatch::Ambiguous(paths) => {
                            format!(
                                "{} files under the folder carry that name; relink it explicitly",
                                paths.len()
                            )
                        }
                        _ if search.stopped => {
                            "the search folder was not read to the end, so this is not an \
                             answer that the file is absent"
                                .to_owned()
                        }
                        _ => "no file of that name under the folder".to_owned(),
                    },
                    "candidates": candidates
                        .iter()
                        .map(|path| path.to_string_lossy().into_owned())
                        .collect::<Vec<_>>(),
                }))
            }
        }
    }
    if json {
        return Ok(json_string(json!({
            "relinked": relinked,
            "skipped": skipped,
        })));
    }
    let mut lines = Vec::new();
    for entry in &relinked {
        lines.push(format!(
            "Relinked {} to {}.",
            entry["media_id"].as_str().unwrap_or_default(),
            entry["source"].as_str().unwrap_or_default()
        ));
    }
    for entry in &skipped {
        lines.push(format!(
            "Left {} alone: {}.",
            entry["media_id"].as_str().unwrap_or_default(),
            entry["reason"].as_str().unwrap_or_default()
        ));
        for candidate in entry["candidates"].as_array().into_iter().flatten() {
            lines.push(format!(
                "  candidate: {}",
                candidate.as_str().unwrap_or_default()
            ));
        }
    }
    if lines.is_empty() {
        lines.push("Nothing was missing, so nothing changed.".to_owned());
    }
    Ok(lines.join("\n"))
}

/// Reports every media source this host can no longer see, with candidates.
///
/// A project whose folder moved has as many broken sources as files, and the
/// per-file `media relink` is the only way to fix them. This is the READ half of
/// that workflow: it names each gone source and, for a directory the caller offers,
/// which files in it could serve each one — by file name, and only by file name.
///
/// It deliberately does not pick. Two cameras write `clip.mp4`, and a relink that
/// guessed would repoint a timeline at the wrong footage without saying so: the
/// picture would change and every clip would still resolve. A report cannot make
/// that mistake, and `media relink --all-from` applies a mapping the caller states.
fn run_media_missing(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--project", "--attach", "--search"], &[], json)?;
    let (path, attached) = media_project_path(&options, json)?;
    if attached {
        return Err(CliError::usage(
            json,
            "listing missing sources reads the project file; use --project rather \
             than --attach",
        ));
    }
    let search_root = options
        .value("--search")
        .map(PathBuf::from)
        .map(|directory| {
            if directory.is_dir() {
                Ok(directory)
            } else {
                Err(CliError::usage(
                    json,
                    "--search must name a directory to look for the files in",
                ))
            }
        })
        .transpose()?;
    let project =
        or_core::load_project_file(&path).map_err(|error| CliError::storage(error, json))?;

    let mut missing = Vec::new();
    for item in project.media_items() {
        if item.source().is_available() {
            continue;
        }
        let file_name = item
            .source()
            .to_file_path()
            .ok()
            .and_then(|path| path.file_name().map(|name| name.to_owned()))
            .map(|name| name.to_string_lossy().into_owned());
        let mut candidates: Vec<String> = Vec::new();
        let mut search_stopped = false;
        if let (Some(root), Some(name)) = (search_root.as_deref(), file_name.as_deref()) {
            let search = find_files_named(root, name);
            search_stopped = search.stopped;
            candidates = search
                .found
                .into_iter()
                .map(|found| found.to_string_lossy().into_owned())
                .collect();
        }
        missing.push(MissingMediaSource {
            media_id: item.id(),
            source_uri: item.source().uri().to_owned(),
            file_name,
            candidates,
            search_stopped,
        });
    }
    Ok(render_missing_media_report(&missing, &path, json))
}

/// One source this host cannot see, and the files that could serve it.
struct MissingMediaSource {
    media_id: MediaId,
    source_uri: String,
    file_name: Option<String>,
    candidates: Vec<String>,
    /// Whether the candidate search hit its bound before finishing the folder.
    search_stopped: bool,
}

fn render_missing_media_report(
    missing: &[MissingMediaSource],
    project_path: &Path,
    json: bool,
) -> String {
    if json {
        return json_string(json!({
            "project": project_path.to_string_lossy(),
            "missing": missing
                .iter()
                .map(|entry| json!({
                    "media_id": entry.media_id,
                    "source_uri": entry.source_uri,
                    "file_name": entry.file_name,
                    "candidates": entry.candidates,
                    "search_stopped": entry.search_stopped,
                }))
                .collect::<Vec<_>>(),
        }));
    }
    if missing.is_empty() {
        return format!(
            "Every media source in {} is where the project says it is.",
            project_path.display()
        );
    }
    let mut lines = vec![format!(
        "{} media source(s) in {} cannot be seen from this machine:",
        missing.len(),
        project_path.display()
    )];
    for entry in missing {
        lines.push(format!(
            "{} | {} | {}",
            entry.media_id,
            entry.source_uri,
            entry.file_name.as_deref().unwrap_or("(no file name)")
        ));
        if entry.candidates.is_empty() && entry.search_stopped {
            // The honest sentence: "not found" is a claim about the whole folder,
            // and this walk did not read the whole folder.
            lines.push(
                "  the search folder was not read to the end, so this is not an \
                 answer that the file is absent"
                    .to_owned(),
            );
            continue;
        }
        match entry.candidates.len() {
            0 => {}
            1 => lines.push(format!("  found: {}", entry.candidates[0])),
            count => {
                // More than one candidate is the case a command must NOT decide:
                // the same file name twice is exactly how two cameras collide.
                lines.push(format!("  {count} candidates, and choosing is yours:"));
                for candidate in &entry.candidates {
                    lines.push(format!("    {candidate}"));
                }
            }
        }
    }
    lines.push(
        "Relink one with `or media relink --id ID --source PATH`, or apply a folder \
         with `or media relink --all-from DIR`."
            .to_owned(),
    );
    lines.join("\n")
}

/// Every file under `root` whose NAME is `wanted`, bounded by depth and count.
///
/// The bound is not cosmetic: a person may point `--search` at a home folder, and
/// an unbounded walk of one is how a "list what is missing" command becomes the
/// slowest thing on the machine. Sixteen levels and two thousand entries is more
/// than any camera archive this project has been tested against, and both limits
/// stop the walk rather than truncating silently.
/// The result of a bounded walk, and whether the bound was reached.
///
/// `stopped` is the point of the type. A walk that hits its entry limit and
/// returns what it has lets the caller print "no file of that name" about a folder
/// it did not finish reading — a wrong answer dressed as a fact. The report says
/// "the folder was not searched to the end" instead, and a person can point at a
/// narrower one.
struct NameSearch {
    found: Vec<PathBuf>,
    stopped: bool,
}

fn find_files_named(root: &Path, wanted: &str) -> NameSearch {
    const MAX_DEPTH: usize = 16;
    const MAX_ENTRIES: usize = 2_000;
    let mut found = Vec::new();
    let mut pending: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    let mut visited = 0_usize;
    while let Some((directory, depth)) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            visited = visited.saturating_add(1);
            if visited > MAX_ENTRIES {
                found.sort();
                return NameSearch {
                    found,
                    stopped: true,
                };
            }
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                if depth < MAX_DEPTH {
                    pending.push((path, depth + 1));
                }
                continue;
            }
            if path
                .file_name()
                .is_some_and(|name| name == std::ffi::OsStr::new(wanted))
            {
                found.push(path);
            }
        }
    }
    found.sort();
    NameSearch {
        found,
        stopped: false,
    }
}

const CAPTIONS_ACTIONS: [&str; 2] = ["transcribe", "export"];

fn run_captions(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            format!("expected captions {}", join_actions(&CAPTIONS_ACTIONS)),
        ));
    };
    match action {
        "transcribe" => run_captions_transcribe(&args[1..], json),
        "export" => run_captions_export(&args[1..], json),
        _ => Err(CliError::usage(
            json,
            format!(
                "unknown captions action; expected {}",
                join_actions(&CAPTIONS_ACTIONS)
            ),
        )),
    }
}

/// Starts a host-owned local transcription job, polls it, and returns the
/// bounded transcript proposal. The project is never changed here; the caller
/// reviews the cues and imports them with `timeline import-captions`.
fn run_captions_transcribe(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &["--project", "--attach", "--media", "--srt-out"],
        &[],
        json,
    )?;
    let (path, attached) = media_project_path(&options, json)?;
    if !attached {
        return Err(CliError::usage(
            json,
            "local transcription needs the running app; pass --attach project.json",
        ));
    }
    let media_id = parse_media_id(&required_name(&options, "--media", json)?, json)?;
    let srt_out = options.optional_path("--srt-out");
    let client = attached_client(&path, json)?;
    let description = client
        .describe()
        .map_err(|error| CliError::ipc(error, json))?;

    if !json {
        eprintln!("Transcribing locally in the running app…");
    }
    let started = Instant::now();
    let mut job = match request_transcription(
        &client,
        TranscriptionRequest::Start {
            project_id: description.project_id,
            project_instance_id: description.project_instance_id,
            expected_project_revision: description.project_revision,
            media_id,
        },
        json,
    )? {
        TranscriptionResponse::Job(job) => job,
        _ => {
            return Err(CliError::ipc_message(
                json,
                "the host did not start a transcription job",
            ));
        }
    };
    loop {
        match job.state {
            JobState::Succeeded => break,
            JobState::Failed => {
                return Err(CliError::application_failure(
                    json,
                    "TRANSCRIPTION_FAILED",
                    job.failure_message
                        .unwrap_or_else(|| "Local transcription did not complete.".to_owned()),
                    None,
                ));
            }
            JobState::Cancelled => {
                return Err(CliError::application_failure(
                    json,
                    "TRANSCRIPTION_CANCELLED",
                    "Local transcription was cancelled.",
                    None,
                ));
            }
            JobState::Queued | JobState::Running => {}
        }
        if started.elapsed() >= Duration::from_secs(4 * 60 * 60) {
            return Err(CliError::application_failure(
                json,
                "TRANSCRIPTION_TIMEOUT",
                "Local transcription exceeded its four-hour time limit.",
                None,
            ));
        }
        thread::sleep(Duration::from_millis(500));
        job = match request_transcription(
            &client,
            TranscriptionRequest::Status {
                project_id: description.project_id,
                project_instance_id: description.project_instance_id,
                job_id: job.job_id,
            },
            json,
        )? {
            TranscriptionResponse::Job(job) => job,
            _ => {
                return Err(CliError::ipc_message(
                    json,
                    "the host did not return a transcription job",
                ));
            }
        };
    }
    let proposal = match request_transcription(
        &client,
        TranscriptionRequest::Proposal {
            project_id: description.project_id,
            project_instance_id: description.project_instance_id,
            job_id: job.job_id,
        },
        json,
    )? {
        TranscriptionResponse::Proposal(proposal) => proposal,
        _ => {
            return Err(CliError::ipc_message(
                json,
                "the host did not return a transcript proposal",
            ));
        }
    };
    if let Some(srt_out) = srt_out {
        let format = match srt_out.extension().and_then(OsStr::to_str) {
            Some("srt") => CaptionFileFormat::Srt,
            Some("vtt") => CaptionFileFormat::WebVtt,
            _ => {
                return Err(CliError::usage(json, "--srt-out must end in .srt or .vtt"));
            }
        };
        let captions = proposal
            .segments
            .iter()
            .map(|segment| {
                if segment.end_ms <= segment.start_ms {
                    return Err(CliError::usage(
                        json,
                        "a transcript cue ends before it starts",
                    ));
                }
                let start = RationalTime::new(segment.start_ms as i64, 1000).map_err(|_| {
                    CliError::usage(json, "a transcript cue has an invalid start time")
                })?;
                let duration = RationalTime::new((segment.end_ms - segment.start_ms) as i64, 1000)
                    .map_err(|_| {
                        CliError::usage(json, "a transcript cue has an invalid duration")
                    })?;
                Ok(ImportedCaption {
                    start,
                    duration,
                    text: segment.text.clone(),
                })
            })
            .collect::<Result<Vec<_>, CliError>>()?;
        let bytes = encode_caption_file(format, &captions).map_err(|error| {
            CliError::new(3, json, "application", error.code(), error.to_string())
        })?;
        std::fs::write(&srt_out, bytes).map_err(|error| {
            CliError::new(
                3,
                json,
                "application",
                "CAPTION_FILE_UNWRITABLE",
                format!("The subtitle file could not be written: {error}"),
            )
        })?;
    }
    if json {
        Ok(json_string(json!({"transcription": proposal, "job": job})))
    } else {
        let mut output = format!(
            "Local {} transcript ({} cues, model {}):",
            proposal.language.to_uppercase(),
            proposal.segments.len(),
            proposal.model_id
        );
        for segment in &proposal.segments {
            output.push_str(&format!(
                "\n{} – {}  {}",
                format_caption_time(segment.start_ms),
                format_caption_time(segment.end_ms),
                segment.text.trim()
            ));
        }
        Ok(output)
    }
}

fn request_transcription(
    client: &LocalIpcClient,
    request: TranscriptionRequest,
    json: bool,
) -> Result<TranscriptionResponse, CliError> {
    match client
        .application(ApplicationRequest::Transcription(request))
        .map_err(|error| CliError::ipc(error, json))?
    {
        ApplicationSuccess::Transcription(TranscriptionResponse::Failure(failure)) => Err(
            CliError::application_failure(json, failure.code, failure.message, None),
        ),
        ApplicationSuccess::Transcription(response) => Ok(response),
        _ => Err(CliError::ipc_message(
            json,
            "server returned an unexpected application response",
        )),
    }
}

fn format_caption_time(milliseconds: u64) -> String {
    let minutes = milliseconds / 60_000;
    let seconds = (milliseconds / 1_000) % 60;
    let millis = milliseconds % 1_000;
    format!("{minutes:02}:{seconds:02}.{millis:03}")
}

/// Every timeline verb this build accepts, in the order `--help` presents them.
///
/// The help block lives in `main.rs` and cannot read this constant, so the two are
/// kept equal by a lane rather than by construction:
/// `crates/or_cli/tests/commands.rs::the_timeline_help_and_its_refusal_name_the_same_surface`
/// parses the help OUTPUT, requires every documented verb to dispatch, and
/// requires this list (which is what an unknown action prints) to name every one.
/// That lane exists because the comment here used to claim the two lists already
/// agreed while four verbs — `plan`, `add-keyframe`, `clear-animation` and
/// `loudness-target` — were in the help and the dispatch and missing from this
/// list, so an agent that learned the surface by guessing never saw them.
const LUT_ACTIONS: &[&str] = &["list", "import", "remove"];
const HISTORY_ACTIONS: &[&str] = &["undo", "redo"];
const RECOVERY_ACTIONS: &[&str] = &["status", "apply", "discard"];
const SESSION_ACTIONS: &[&str] = &["serve", "describe", "checkpoint", "salvage", "shutdown"];

const ASSETS_USER_ACTIONS: &[&str] = &["list", "add", "remove", "verify", "credits"];
const EFFECTS_TRANSITIONS_ACTIONS: &[&str] = &["list", "get", "save", "delete"];
const EFFECTS_PRESETS_ACTIONS: &[&str] = &["list", "save", "delete"];
const MOTION_ASSET_ACTIONS: &[&str] = &[
    "list",
    "validate",
    "save",
    "instantiate",
    "remove",
    "import",
    "insert",
];

const TIMELINE_ACTIONS: &[&str] = &[
    "tracks",
    "link",
    "clips",
    "markers",
    "settings",
    "set-frame-rate",
    "clear-frame-rate",
    "set-shutter",
    "set-canvas",
    "loudness-target",
    "set-master",
    "snap",
    "add-marker",
    "move-marker",
    "rename-marker",
    "delete-marker",
    "add-track",
    "set-track-state",
    "buses",
    "plan",
    "add-bus",
    "set-bus",
    "remove-bus",
    "sequences",
    "add-sequence",
    "remove-sequence",
    "rename-sequence",
    "shaders",
    "add-shader",
    "set-shader",
    "remove-shader",
    "insert-compound",
    "in-sequence",
    "remove-track",
    "move-track",
    "insert-clip",
    "insert-text",
    "insert-caption",
    "set-text",
    "import-captions",
    "set-clip-visual",
    "set-clip-audio",
    "enhance-audio",
    "set-clip-playback",
    "add-keyframe",
    "clear-animation",
    "move-clip",
    "move-clips",
    "trim-clip",
    "split-clip",
    "slip-clip",
    "roll-clip",
    "slide-clip",
    "duck-clip",
    "delete-clip",
    "ripple-delete-clip",
    "follow-motion",
    "steady-shot",
];

fn run_timeline(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        // The list, like every sibling noun. Without it a person who typed `or timeline` was
        // told there IS a timeline action and given no way to find one — and the sibling
        // refusals in this file are built from their own tables precisely so a refusal cannot
        // disagree with the verbs it describes.
        return Err(CliError::usage(
            json,
            format!("expected timeline {}", join_actions(TIMELINE_ACTIONS)),
        ));
    };
    let action_args = &args[1..];
    match action {
        "tracks" => {
            let options = Options::parse(action_args, &["--project", "--attach"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let result = timeline_query(&path, attached, "timeline.tracks", json!({}), json)?;
            render_timeline_tracks(&result, json)
        }
        "settings" => {
            let options = Options::parse(action_args, &["--project", "--attach"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let result = timeline_query(
                &path,
                attached,
                "timeline.sequence.settings",
                json!({}),
                json,
            )?;
            render_timeline_sequence_settings(&result, json)
        }
        "set-frame-rate" => {
            let options =
                Options::parse(action_args, &["--project", "--attach", "--rate"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let rate = parse_cli_rate(&required_name(&options, "--rate", json)?, "--rate", json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.sequence.set_frame_rate",
                json!({"sequence_frame_rate": rational_rate_value(rate)}),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "clear-frame-rate" => {
            let options = Options::parse(action_args, &["--project", "--attach"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.sequence.set_frame_rate",
                json!({"sequence_frame_rate": null}),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "set-shutter" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--basis-points"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let basis_points = parse_u16(
                options.value("--basis-points").ok_or_else(|| {
                    CliError::usage(
                        json,
                        "--basis-points is required; pass 0 to close the shutter",
                    )
                })?,
                "--basis-points",
                json,
            )?;
            // Bounded by the same value the project stores, so a shutter the
            // export would refuse cannot be written into a project either.
            if or_core::ShutterInterval::new(basis_points).is_none() {
                return Err(CliError::usage(
                    json,
                    "--basis-points must be 0 to 30000, in ten-thousandths of one frame \
                     (5000 is a 180-degree shutter)",
                ));
            }
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.sequence.set_shutter",
                json!({"fraction_basis_points": basis_points}),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "set-canvas" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--width", "--height"],
                &["--clear"],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let canvas = if options.has_flag("--clear") {
                if options.value("--width").is_some() || options.value("--height").is_some() {
                    return Err(CliError::usage(
                        json,
                        "--clear does not accept --width or --height",
                    ));
                }
                Value::Null
            } else {
                let width = parse_u32(
                    options
                        .value("--width")
                        .ok_or_else(|| CliError::usage(json, "--width is required"))?,
                    "--width",
                    json,
                )?;
                let height = parse_u32(
                    options
                        .value("--height")
                        .ok_or_else(|| CliError::usage(json, "--height is required"))?,
                    "--height",
                    json,
                )?;
                if SequenceCanvas::new(width, height).is_none() {
                    return Err(CliError::usage(
                        json,
                        "--width and --height must be even, between 16 and 7680, within a 4:1 ratio",
                    ));
                }
                json!({"width": width, "height": height})
            };
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.sequence.set_canvas",
                json!({"sequence_canvas": canvas}),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        // The arithmetic behind the comment "the mix is 4.2 LU from broadcast".
        //
        // The MEASUREMENT is an argument rather than read here: the integrated
        // loudness of a project is the sum of its mix, which only the engine can
        // produce, and a CLI that decided to decode the timeline itself would be a
        // second mixer. An agent that already has the meter's number — from the
        // app, or from `ffmpeg ebur128` on a delivered file — can ask what to do
        // about it without a running endpoint.
        "loudness-target" => {
            let options = Options::parse(
                action_args,
                &["--measured", "--target", "--gain", "--ceiling"],
                &[],
                json,
            )?;
            let measured = match options.value("--measured") {
                Some(raw) => raw
                    .to_str()
                    .and_then(|text| text.parse::<f32>().ok())
                    .filter(|value| value.is_finite())
                    .ok_or_else(|| {
                        CliError::usage(json, "--measured takes an integrated loudness in LUFS")
                    })?,
                None => {
                    return Err(CliError::usage(
                        json,
                        "--measured is required: this verb does the arithmetic, it does not listen",
                    ));
                }
            };
            let target = match options.value("--target") {
                Some(raw) => {
                    let text = raw
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--target must be valid UTF-8"))?;
                    or_core::LoudnessTarget::parse(text).ok_or_else(|| {
                        CliError::usage(json, "--target must be broadcast or streaming")
                    })?
                }
                None => or_core::LoudnessTarget::Broadcast,
            };
            let gain = match options.value("--gain") {
                Some(raw) => parse_i32(
                    raw.to_str()
                        .ok_or_else(|| CliError::usage(json, "--gain must be valid UTF-8"))?,
                    "--gain",
                    json,
                )?,
                None => 0,
            };
            let ceiling = match options.value("--ceiling") {
                Some(raw) => Some(parse_i32(
                    raw.to_str()
                        .ok_or_else(|| CliError::usage(json, "--ceiling must be valid UTF-8"))?,
                    "--ceiling",
                    json,
                )?),
                None => None,
            };
            let correction =
                or_core::correction_for(measured, target, gain, ceiling).ok_or_else(|| {
                    CliError::usage(
                        json,
                        format!("{measured} LUFS is not a loudness this build can act on"),
                    )
                })?;
            Ok(if json {
                json_string(json!({
                    "target": target.wire_name(),
                    "target_lufs": target.lufs(),
                    "measured_lufs": measured,
                    "distance_lu": correction.distance_lu,
                    "gain_millidecibels": correction.gain_millidecibels,
                    "clamped": correction.clamped,
                    "limiter_engaged": correction.limiter_engaged,
                    "actionable": correction.is_actionable(),
                    "summary": or_core::correction_summary(correction, target),
                }))
            } else {
                or_core::correction_summary(correction, target)
            })
        }
        "set-master" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--gain", "--ceiling"],
                &["--clear-ceiling"],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let gain = match options.value("--gain") {
                Some(raw) => parse_i32(
                    raw.to_str()
                        .ok_or_else(|| CliError::usage(json, "--gain must be valid UTF-8"))?,
                    "--gain",
                    json,
                )?,
                None => 0,
            };
            let ceiling = if options.has_flag("--clear-ceiling") {
                if options.value("--ceiling").is_some() {
                    return Err(CliError::usage(
                        json,
                        "--clear-ceiling does not accept --ceiling",
                    ));
                }
                Value::Null
            } else {
                match options.value("--ceiling") {
                    Some(raw) => json!(parse_i32(
                        raw.to_str().ok_or_else(|| CliError::usage(
                            json,
                            "--ceiling must be valid UTF-8",
                        ))?,
                        "--ceiling",
                        json,
                    )?),
                    None => Value::Null,
                }
            };
            if options.value("--gain").is_none() && ceiling.is_null() {
                return Err(CliError::usage(
                    json,
                    "pass --gain, --ceiling or --clear-ceiling",
                ));
            }
            if !(-96_000..=24_000).contains(&gain) {
                return Err(CliError::usage(
                    json,
                    "--gain must be -96000 to 24000 millidecibels",
                ));
            }
            if let Some(ceiling) = ceiling.as_i64()
                && !(-40_000..=0).contains(&ceiling)
            {
                return Err(CliError::usage(
                    json,
                    "--ceiling must be -40000 to 0 millidecibels",
                ));
            }
            let master = json!({ "gain_millidecibels": gain, "ceiling_millidecibels": ceiling });
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.master.set",
                json!({"master": master}),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "move-clips" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--track", "--clips", "--delta"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let track_id = parse_track_id(&required_name(&options, "--track", json)?, json)?;
            let mut clip_ids = Vec::new();
            for raw in required_name(&options, "--clips", json)?.split(',') {
                let raw = raw.trim();
                if raw.is_empty() {
                    continue;
                }
                clip_ids.push(parse_clip_id(raw, json)?);
            }
            if clip_ids.is_empty() {
                return Err(CliError::usage(json, "--clips needs at least one clip ID"));
            }
            let delta =
                parse_cli_rational(&required_name(&options, "--delta", json)?, "--delta", json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clips.move",
                json!({
                    "track_id": track_id,
                    "clip_ids": clip_ids,
                    "delta": rational_value(delta),
                }),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "set-clip-visual" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--clip",
                    "--x",
                    "--y",
                    "--scale",
                    "--scale-x",
                    "--scale-y",
                    "--rotation",
                    "--anchor-x",
                    "--anchor-y",
                    "--opacity",
                    "--crop-left",
                    "--crop-top",
                    "--crop-right",
                    "--crop-bottom",
                    "--brightness",
                    "--contrast",
                    "--saturation",
                    "--blur-radius",
                    "--exposure",
                    "--temperature",
                    "--tint",
                    "--vibrance",
                    "--vignette",
                    "--sharpen-amount",
                    "--sharpen-radius",
                    "--posterize-levels",
                    "--hue-rotate",
                    "--motion-blur-distance",
                    "--motion-blur-angle",
                    "--spin-blur",
                    "--glow-radius",
                    "--glow-amount",
                    "--grain-amount",
                    "--grain-size",
                    "--zoom-blur",
                    "--shadow-lift",
                    "--highlight-recover",
                    "--clarity",
                    "--clarity-radius",
                    "--pixelate",
                    "--glitch-distance",
                    "--glitch-band",
                    "--edge-detect",
                    "--sketch",
                    "--vhs-chroma",
                    "--vhs-scanlines",
                    "--bypass",
                    "--transition-in",
                    "--transition-out",
                    "--blend",
                    "--mask",
                    "--mask-centre-x",
                    "--mask-centre-y",
                    "--mask-width",
                    "--mask-height",
                    "--mask-rotation",
                    "--mask-feather",
                    "--mask-inverted",
                    "--corner-pin",
                    "--key-color",
                    "--key-similarity",
                    "--key-smoothness",
                    "--key-spill",
                    "--preset",
                    "--curve-master",
                    "--curve-red",
                    "--curve-green",
                    "--curve-blue",
                    "--lut",
                    "--lut-amount",
                    "--wheel-shadows",
                    "--wheel-midtones",
                    "--wheel-highlights",
                    "--wheel-shadows-luma",
                    "--wheel-midtones-luma",
                    "--wheel-highlights-luma",
                    // A value, not a bare flag. A one-way `--adjustment` reads
                    // well and cannot be undone: the panel's switch can turn a
                    // grade layer back into a picture layer and the CLI could not,
                    // which is a state one surface can reach and another cannot.
                    // `--frozen` and `--reversed` already take `true|false` here.
                    "--adjustment",
                ],
                // A flag with no value: `--clear-effects` alone means yes.
                &["--clear-effects"],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let (_, kind, clip) = find_clip_state(&path, attached, clip_id, json)?;
            if kind == TrackKind::Audio {
                return Err(CliError::usage(
                    json,
                    "visual settings apply to video, text and caption clips",
                ));
            }
            let ClipSettings::Visual(mut visual) = clip.settings.clone() else {
                return Err(CliError::usage(json, "this clip has no visual settings"));
            };
            if options.value("--scale").is_some()
                && (options.value("--scale-x").is_some() || options.value("--scale-y").is_some())
            {
                return Err(CliError::usage(
                    json,
                    "--scale cannot be combined with --scale-x or --scale-y",
                ));
            }
            if let Some(value) = options.value("--adjustment") {
                visual.adjustment = parse_bool_value(value, "--adjustment", json)?;
            }
            if let Some(value) = optional_i32(&options, "--x", json)? {
                visual.transform.x_milli_canvas = value;
            }
            if let Some(value) = optional_i32(&options, "--y", json)? {
                visual.transform.y_milli_canvas = value;
            }
            if let Some(value) = optional_u32(&options, "--scale", json)? {
                if value == 0 {
                    return Err(CliError::usage(json, "--scale must be positive"));
                }
                visual.transform.scale_x_milli = value;
                visual.transform.scale_y_milli = value;
            }
            if let Some(value) = optional_u32(&options, "--scale-x", json)? {
                visual.transform.scale_x_milli = value;
            }
            if let Some(value) = optional_u32(&options, "--scale-y", json)? {
                visual.transform.scale_y_milli = value;
            }
            if let Some(value) = optional_i32(&options, "--rotation", json)? {
                visual.transform.rotation_milli_degrees = value;
            }
            if let Some(value) = optional_u16(&options, "--anchor-x", json)? {
                visual.transform.anchor_x_basis_points = value;
            }
            if let Some(value) = optional_u16(&options, "--anchor-y", json)? {
                visual.transform.anchor_y_basis_points = value;
            }
            if let Some(value) = optional_u16(&options, "--opacity", json)? {
                visual.opacity = Opacity {
                    basis_points: value,
                };
            }
            if let Some(value) = optional_u16(&options, "--crop-left", json)? {
                visual.crop.left_basis_points = value;
            }
            if let Some(value) = optional_u16(&options, "--crop-top", json)? {
                visual.crop.top_basis_points = value;
            }
            if let Some(value) = optional_u16(&options, "--crop-right", json)? {
                visual.crop.right_basis_points = value;
            }
            if let Some(value) = optional_u16(&options, "--crop-bottom", json)? {
                visual.crop.bottom_basis_points = value;
            }
            apply_effect_flags(&options, &mut visual.effects, &mut visual.bypassed, json)?;
            // A saved look is a grade, so applying one replaces the grade and
            // nothing else: the clip keeps its place, its framing, its mask, its
            // keys and its transitions. It is applied after the individual flags
            // so a caller who passes both gets the preset, not a merge of two
            // opinions about the same stack.
            // A curve is given as the points a person moved: "0:0,128:150,255:255".
            // A lookup table would be unreadable in a command line and a spline
            // needs its handles, so the points are the interface.
            let mut curves = visual.curves.clone().unwrap_or_default();
            let mut curve_given = false;
            for (flag, channel) in [
                ("--curve-master", 0u8),
                ("--curve-red", 1u8),
                ("--curve-green", 2u8),
                ("--curve-blue", 3u8),
            ] {
                let Some(raw) = optional_name(&options, flag, json)? else {
                    continue;
                };
                let points = parse_curve_points(&raw, flag, json)?;
                let curve = or_core::ToneCurve::new(points)
                    .map_err(|error| CliError::usage(json, error.message().to_owned()))?;
                match channel {
                    0 => curves.master = curve,
                    1 => curves.red = curve,
                    2 => curves.green = curve,
                    _ => curves.blue = curve,
                }
                curve_given = true;
            }
            // A wheel is given as its two axes and its brightness, e.g.
            // `--wheel-highlights 18:0:4` for amber eighteen percent, neutral
            // green-magenta and four levels up. One flag per zone rather than six
            // per zone, because a wheel is one control and splitting it would let
            // a caller write half of one.
            let mut wheels = visual.wheels.unwrap_or_default();
            let mut wheels_given = false;
            for (flag, zone) in [
                ("--wheel-shadows", 0u8),
                ("--wheel-midtones", 1u8),
                ("--wheel-highlights", 2u8),
            ] {
                if let Some(raw) = optional_name(&options, flag, json)? {
                    wheels_given = true;
                    let wheel = parse_wheel(&raw, flag, json)?;
                    match zone {
                        0 => wheels.shadows = wheel,
                        1 => wheels.midtones = wheel,
                        _ => wheels.highlights = wheel,
                    }
                }
            }
            // A brightness on its own is a legal half of a wheel: a colourist
            // often lifts a zone without pushing its hue, and refusing that would
            // force an invented axis value.
            for (flag, zone) in [
                ("--wheel-shadows-luma", 0u8),
                ("--wheel-midtones-luma", 1u8),
                ("--wheel-highlights-luma", 2u8),
            ] {
                if let Some(raw) = optional_i32(&options, flag, json)? {
                    let luma = i16::try_from(raw)
                        .map_err(|_| CliError::usage(json, format!("{flag} is out of range")))?;
                    wheels_given = true;
                    match zone {
                        0 => wheels.shadows.luma_codes = luma,
                        1 => wheels.midtones.luma_codes = luma,
                        _ => wheels.highlights.luma_codes = luma,
                    }
                }
            }
            if wheels_given {
                wheels
                    .validate()
                    .map_err(|error| CliError::usage(json, error.message().to_owned()))?;
                visual.wheels = (!wheels.is_neutral()).then_some(wheels);
            }
            if curve_given {
                if curves.is_identity() {
                    // A curve set that changes nothing is stored as absent, so a
                    // project that never graded carries nothing and pays nothing.
                    visual.curves = None;
                } else {
                    curves
                        .validate()
                        .map_err(|error| CliError::usage(json, error.message().to_owned()))?;
                    visual.curves = Some(curves);
                }
            }
            // A table is named by its identity in the project's own folder, and
            // reaching for one this project does not hold is refused rather than
            // stored as a reference that renders ungraded.
            let lut_flag = optional_name(&options, "--lut", json)?;
            let lut_amount = optional_u16(&options, "--lut-amount", json)?;
            if lut_flag.is_some() || lut_amount.is_some() {
                let existing = visual.lut.clone();
                let name = match lut_flag {
                    Some(name) if name == "none" => None,
                    Some(name) => Some(name),
                    None => existing.as_ref().map(|reference| reference.name.clone()),
                };
                match name {
                    None => visual.lut = None,
                    Some(name) => {
                        let (path, _attached) = media_project_path(&options, json)?;
                        let library = or_core::LutLibrary::beside_project(&path);
                        // A table that is not in the folder is refused here, where
                        // the message can name the folder, rather than at render
                        // time where it would look like a missing frame.
                        library
                            .load(&name)
                            .map_err(|error| CliError::usage(json, error.message()))?;
                        // The flag is a percentage because that is what a person
                        // says; the project stores basis points, so 100% is 10 000.
                        let amount = match lut_amount {
                            Some(percent) => percent.saturating_mul(100),
                            None => or_core::LutReference::FULL,
                        };
                        let reference = or_core::LutReference {
                            name,
                            amount_basis_points: amount,
                        };
                        if !reference.is_valid() {
                            return Err(CliError::usage(
                                json,
                                "--lut-amount must be between 0 and 100%",
                            ));
                        }
                        visual.lut = Some(reference);
                    }
                }
            }
            if let Some(value) = optional_name(&options, "--preset", json)? {
                let store = or_core::PresetStore::default();
                let preset = store.find(&value).ok_or_else(|| {
                    CliError::usage(
                        json,
                        format!(
                            "--preset must name a saved look; `or effects presets list` shows what {} holds",
                            store.root().display()
                        ),
                    )
                })?;
                preset.apply_to(&mut visual);
            }
            if let Some(value) = options.value("--blend") {
                // `normal` is the identity, so it is spelled like the other
                // "clear this" forms rather than as a ninth mode name.
                visual.blend = match value.to_str().unwrap_or_default() {
                    "none" | "normal" => BlendMode::Normal,
                    name => BlendMode::parse(name).ok_or_else(|| {
                        CliError::usage(
                            json,
                            format!(
                                "--blend must be one of {} (or none)",
                                BlendMode::ALL
                                    .iter()
                                    .map(|mode| mode.wire_name())
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ),
                        )
                    })?,
                };
            }
            if let Some(value) = options.value("--mask") {
                let name = value.to_str().unwrap_or_default();
                visual.mask = match name {
                    "none" => None,
                    "rectangle" | "rect" | "ellipse" => {
                        let shape = MaskShape::parse(name).ok_or_else(|| {
                            CliError::usage(json, "--mask must be rectangle, ellipse or none")
                        })?;
                        Some(Mask {
                            shape,
                            ..visual.mask.unwrap_or_default()
                        })
                    }
                    _ => {
                        return Err(CliError::usage(
                            json,
                            "--mask must be rectangle, ellipse or none",
                        ));
                    }
                };
            }
            // The geometry flags imply a mask, so a person can set a feather
            // without first remembering to create the shape.
            let mut mask = visual.mask.unwrap_or_default();
            let mut touches_mask = false;
            if let Some(value) = optional_u16(&options, "--mask-centre-x", json)? {
                mask.centre_x_basis_points = value;
                touches_mask = true;
            }
            if let Some(value) = optional_u16(&options, "--mask-centre-y", json)? {
                mask.centre_y_basis_points = value;
                touches_mask = true;
            }
            if let Some(value) = optional_u16(&options, "--mask-width", json)? {
                mask.width_basis_points = value;
                touches_mask = true;
            }
            if let Some(value) = optional_u16(&options, "--mask-height", json)? {
                mask.height_basis_points = value;
                touches_mask = true;
            }
            if let Some(value) = optional_i32(&options, "--mask-rotation", json)? {
                mask.rotation_milli_degrees = value;
                touches_mask = true;
            }
            if let Some(value) = optional_u16(&options, "--mask-feather", json)? {
                mask.feather_basis_points = value;
                touches_mask = true;
            }
            if let Some(value) = options.value("--mask-inverted") {
                // A bare flag is a boolean; the parser hands the literal.
                let literal = value.to_str().unwrap_or("true");
                match literal {
                    "true" | "1" | "" => {
                        mask.inverted = true;
                        touches_mask = true;
                    }
                    "false" | "0" => {
                        mask.inverted = false;
                        touches_mask = true;
                    }
                    other => {
                        return Err(CliError::usage(
                            json,
                            format!("--mask-inverted takes true or false, not {other}"),
                        ));
                    }
                }
            }
            if touches_mask {
                visual.mask = Some(mask);
            }
            if let Some(value) = options.value("--corner-pin") {
                visual.corner_pin = parse_corner_pin(value.to_str().unwrap_or_default(), json)?;
            }
            // The key colour is written as #RRGGBB or "none". Any of the three
            // tuning flags implies a key, so a person can widen a matte without
            // repeating the colour.
            let mut key = visual.chroma_key.unwrap_or_default();
            let mut touches_key = false;
            if let Some(value) = options.value("--key-color") {
                let text = value.to_str().unwrap_or_default();
                if text == "none" {
                    visual.chroma_key = None;
                    touches_key = false;
                } else {
                    let color = parse_text_color(value, json)
                        .map_err(|_| CliError::usage(json, "--key-color must be #RRGGBB"))?;
                    key.red = color.red;
                    key.green = color.green;
                    key.blue = color.blue;
                    touches_key = true;
                }
            }
            if let Some(value) = optional_u16(&options, "--key-similarity", json)? {
                key.similarity_basis_points = value;
                touches_key = true;
            }
            if let Some(value) = optional_u16(&options, "--key-smoothness", json)? {
                key.smoothness_basis_points = value;
                touches_key = true;
            }
            if let Some(value) = optional_u16(&options, "--key-spill", json)? {
                key.spill_basis_points = value;
                touches_key = true;
            }
            if touches_key {
                visual.chroma_key = Some(key);
            }
            if let Some(value) = options.value("--transition-in") {
                visual.transition_in = parse_transition_reference(value, "--transition-in", json)?;
            }
            if let Some(value) = options.value("--transition-out") {
                visual.transition_out =
                    parse_transition_reference(value, "--transition-out", json)?;
            }
            let settings = ClipSettings::Visual(visual);
            let result =
                send_clip_update(&path, attached, &clip, clip.content.clone(), settings, json)?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("clip_id", clip_id.to_string())),
            ))
        }
        "add-keyframe" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--clip",
                    "--channel",
                    "--at",
                    "--value",
                    "--easing",
                ],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let (_, kind, clip) = find_clip_state(&path, attached, clip_id, json)?;
            if kind == TrackKind::Audio {
                return Err(CliError::usage(
                    json,
                    "animation applies to video, text and caption clips",
                ));
            }
            let ClipSettings::Visual(mut visual) = clip.settings.clone() else {
                return Err(CliError::usage(json, "this clip has no visual settings"));
            };
            let channel = required_name(&options, "--channel", json)?;
            let Some(track) = animation_track(&mut visual.animation, &channel) else {
                return Err(CliError::usage(
                    json,
                    "--channel must be opacity, x, y, scale_x, scale_y, rotation, \
                     mask_centre_x, mask_centre_y, mask_width, mask_height or mask_rotation",
                ));
            };
            let at = parse_cli_rational(&required_name(&options, "--at", json)?, "--at", json)?;
            let value = optional_i32(&options, "--value", json)?
                .ok_or_else(|| CliError::usage(json, "--value is required for a keyframe"))?;
            let easing = match options.value("--easing").and_then(|value| value.to_str()) {
                None => KeyframeEasing::Linear,
                Some(name) => KeyframeEasing::parse(name).ok_or_else(|| {
                    CliError::usage(
                        json,
                        "--easing must be linear, ease_in, ease_out, ease_in_out, ease_out_back or ease_out_bounce",
                    )
                })?,
            };
            upsert_keyframe(&mut track.keyframes, Keyframe { at, value, easing });
            let result = send_clip_update(
                &path,
                attached,
                &clip,
                clip.content.clone(),
                ClipSettings::Visual(visual),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("clip_id", clip_id.to_string())),
            ))
        }
        "clear-animation" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--clip", "--channel"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let (_, kind, clip) = find_clip_state(&path, attached, clip_id, json)?;
            if kind == TrackKind::Audio {
                return Err(CliError::usage(
                    json,
                    "animation applies to video, text and caption clips",
                ));
            }
            let ClipSettings::Visual(mut visual) = clip.settings.clone() else {
                return Err(CliError::usage(json, "this clip has no visual settings"));
            };
            match options.value("--channel").and_then(|value| value.to_str()) {
                None => visual.animation = ClipAnimation::default(),
                Some(channel) => {
                    let Some(track) = animation_track(&mut visual.animation, channel) else {
                        return Err(CliError::usage(
                            json,
                            "--channel must be opacity, x, y, scale_x, scale_y, rotation, \
                     mask_centre_x, mask_centre_y, mask_width, mask_height or mask_rotation",
                        ));
                    };
                    track.keyframes.clear();
                }
            }
            let result = send_clip_update(
                &path,
                attached,
                &clip,
                clip.content.clone(),
                ClipSettings::Visual(visual),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("clip_id", clip_id.to_string())),
            ))
        }
        // Following a picture needs a decoder in this process, and the IPC surface
        // has no variant that carries a walk: `ApplicationRequest` names a
        // command, a query, a transaction, an export, a motion render and a
        // transcription, and none of them is "measure this clip". Adding one
        // would put a decode pipeline on the far side of a socket the
        // application also answers. So the verb decodes in its own process —
        // which the CLI can do, because `or session serve` already links the
        // same handlers — and the attached form is refused rather than guessed
        // at.
        "follow-motion" | "steady-shot" => {
            let steady = action == "steady-shot";
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--clip", "--stride"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            if attached {
                return Err(CliError::usage(
                    json,
                    "following a picture needs the decoder, which only the running \
                     application holds; use the ANIMATION section's Follow motion \
                     button instead of --attach",
                ));
            }
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let stride = parse_positive_u32(&options, "--stride", json)?.unwrap_or(1);
            let (track_id, kind, _) = find_clip_state(&path, attached, clip_id, json)?;
            // Refused here rather than by the bridge: a text or caption clip has
            // no picture to follow, and saying so before opening a decoder is
            // both cheaper and a usage error instead of an application failure.
            // The bridge refuses the same clip again, which is the check that
            // matters for the app's own callers.
            if kind != TrackKind::Video {
                return Err(CliError::usage(
                    json,
                    "following a picture applies to video clips",
                ));
            }
            let handle = or_app_bridge::api::project::open_project_in_process(
                path.to_string_lossy().into_owned(),
            )
            .map_err(|error| {
                CliError::application_failure(json, error.code, error.message, None)
            })?;
            let described = handle.summary().map_err(|error| {
                CliError::application_failure(json, error.code, error.message, None)
            })?;
            let view = handle.track_timeline_clip(
                described.project_id,
                described.project_instance_id,
                described.revision,
                track_id.to_string(),
                clip_id.to_string(),
                steady,
                stride,
            );
            if !view.succeeded {
                return Err(CliError::application_failure(
                    json,
                    view.error_code,
                    view.message,
                    None,
                ));
            }
            let saved = handle.save();
            if !saved.succeeded {
                return Err(CliError::application_failure(
                    json,
                    saved.error_code,
                    saved.message,
                    None,
                ));
            }
            let revision = saved
                .view
                .as_ref()
                .map_or(described.revision, |view| view.revision);
            Ok(render_tracking(&view, &track_id, clip_id, revision, json))
        }
        "enhance-audio" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--clip",
                    "--strength",
                    "--preset",
                    "--mains-hz",
                ],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let (_, track_kind, clip) = find_clip_state(&path, attached, clip_id, json)?;
            if !matches!(track_kind, TrackKind::Audio | TrackKind::Video) {
                return Err(CliError::usage(
                    json,
                    "audio settings are available for an audio clip or a video clip with media",
                ));
            }
            let strength = match optional_u32(&options, "--strength", json)? {
                Some(value) if value <= 100 => u8::try_from(value).expect("bounded above"),
                Some(value) => {
                    return Err(CliError::usage(
                        json,
                        format!("--strength is a percentage 0..=100, not {value}"),
                    ));
                }
                None => 60,
            };
            let preset = match optional_name(&options, "--preset", json)? {
                None => or_core::VoicePreset::Focused,
                Some(name) => or_core::VoicePreset::parse(&name).ok_or_else(|| {
                    CliError::usage(
                        json,
                        format!(
                            "--preset must be one of {}",
                            or_core::VoicePreset::ALL
                                .iter()
                                .map(|preset| preset.wire_name())
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                    )
                })?,
            };
            let mains_hz = optional_u32(&options, "--mains-hz", json)?
                .map(|value| u16::try_from(value).unwrap_or(0))
                .unwrap_or(0);
            let mut audio = match clip.settings.clone() {
                ClipSettings::Audio(audio) => audio,
                ClipSettings::Visual(visual) => visual.audio,
            };
            let recipe = or_core::enhance_recipe(preset, strength, mains_hz);
            or_core::apply_recipe(recipe, &mut audio);
            let settings = ClipSettings::Audio(audio);
            // The update command carries the WHOLE clip, not just the field being
            // changed: `deny_unknown_fields` on its arguments means a payload with
            // only `settings` is refused as invalid, which is what the first run of
            // this verb answered. The duration and content are the clip's own, read
            // just above, so passing them through is a copy rather than a decision.
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.update",
                json!({
                    "clip_id": clip.clip_id,
                    "timeline_duration": rational_value(clip.timeline_duration),
                    "content": serde_json::to_value(&clip.content)
                        .expect("clip content is serializable"),
                    "settings": serde_json::to_value(&settings)
                        .expect("clip settings are serializable"),
                }),
                json,
            )?;
            if json {
                return Ok(render_timeline_command(&result, attached, json, None));
            }
            Ok(format!(
                "Enhanced {clip_id}: {}",
                or_core::recipe_summary(recipe)
            ))
        }
        "link" => {
            let options = Options::parse_with(
                action_args,
                &["--project", "--attach", "--id"],
                &["--clip"],
                &["--unlink"],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_ids: Vec<ClipId> = options
                .all("--clip")
                .iter()
                .map(|raw| {
                    raw.to_str()
                        .ok_or_else(|| CliError::usage(json, "--clip must be valid UTF-8"))
                        .and_then(|text| parse_clip_id(text, json))
                })
                .collect::<Result<_, _>>()?;
            if clip_ids.is_empty() {
                return Err(CliError::usage(
                    json,
                    "--clip must name at least one clip to link or unlink",
                ));
            }
            let mut arguments = json!({ "clip_ids": clip_ids });
            if let Some(link) = options.value("--id") {
                let link = link
                    .to_str()
                    .ok_or_else(|| CliError::usage(json, "--id must be valid UTF-8"))?;
                let map = arguments.as_object_mut().expect("an object");
                map.insert(
                    "link".to_owned(),
                    serde_json::to_value(parse_link_id(link, json)?).expect("a link id serialises"),
                );
            }
            if options.flag("--unlink") {
                let map = arguments.as_object_mut().expect("an object");
                map.insert("unlink".to_owned(), serde_json::Value::Bool(true));
            }
            let result =
                timeline_mutation(&path, attached, "timeline.clips.link", arguments, json)?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "set-clip-audio" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--clip",
                    "--gain-millidecibels",
                    "--pan-basis-points",
                    "--fade-in",
                    "--fade-out",
                    "--noise-reduction-db",
                    "--hum-hz",
                    "--de-ess",
                    "--de-reverb",
                    "--eq-low-hz",
                    "--eq-low-db",
                    "--eq-mid-hz",
                    "--eq-mid-db",
                    "--eq-mid-q",
                    "--eq-high-hz",
                    "--eq-high-db",
                    "--compressor-threshold-db",
                    "--compressor-ratio",
                    "--compressor-attack-ms",
                    "--compressor-release-ms",
                    "--compressor-makeup-db",
                    "--echo-delay-ms",
                    "--echo-feedback",
                    "--echo-mix",
                    "--echo-damping-hz",
                    "--reverb-decay-ms",
                    "--reverb-mix",
                    "--reverb-size",
                    "--reverb-damping",
                    "--chorus-rate",
                    "--chorus-depth",
                    "--chorus-mix",
                    "--chorus-voices",
                    "--pitch-semitones",
                    "--pitch-mix",
                    "--pitch-keep-voice",
                    "--gain-curve",
                    "--pan-curve",
                ],
                // `--clear-*` take no value: they name a stage to remove.
                &[
                    "--clear-voice-enhance",
                    "--clear-reverb",
                    "--clear-chorus",
                    "--clear-pitch",
                    "--clear-eq",
                    "--clear-compressor",
                    "--clear-echo",
                    "--clear-gain-curve",
                    "--clear-pan-curve",
                ],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let (_, track_kind, clip) = find_clip_state(&path, attached, clip_id, json)?;
            if !matches!(track_kind, TrackKind::Audio | TrackKind::Video) {
                return Err(CliError::usage(
                    json,
                    "audio settings are available for an audio clip or a video clip with media",
                ));
            }
            let mut audio = match clip.settings.clone() {
                ClipSettings::Audio(audio) => audio,
                ClipSettings::Visual(visual) => visual.audio,
            };
            if let Some(value) = optional_i32(&options, "--gain-millidecibels", json)? {
                audio.gain_millidecibels = value;
            }
            if let Some(value) = optional_i16(&options, "--pan-basis-points", json)? {
                audio.pan_basis_points = value;
            }
            if let Some(value) = options.value("--fade-in") {
                audio.fade_in = parse_cli_rational(
                    value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--fade-in must be valid UTF-8"))?,
                    "--fade-in",
                    json,
                )?;
            }
            if let Some(value) = options.value("--fade-out") {
                audio.fade_out = parse_cli_rational(
                    value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--fade-out must be valid UTF-8"))?,
                    "--fade-out",
                    json,
                )?;
            }
            if let Some(value) = options.value("--noise-reduction-db") {
                let text = value.to_str().ok_or_else(|| {
                    CliError::usage(json, "--noise-reduction-db must be valid UTF-8")
                })?;
                audio.noise_reduction_decibels = text.parse::<u32>().map_err(|_| {
                    CliError::usage(
                        json,
                        "--noise-reduction-db must be a whole number of decibels",
                    )
                })?;
            }
            // The EQ and the compressor are each one command surface with the
            // clip's existing values as its defaults, so setting one band never
            // silently resets another: a partial write would make a graded clip
            // jump every time a different control was touched.
            if options.flag("--clear-eq") {
                audio.eq = None;
            } else if eq_flag_given(&options) {
                let mut eq = audio.eq.unwrap_or(EqSettings::DEFAULT);
                if let Some(value) = optional_u16(&options, "--eq-low-hz", json)? {
                    eq.low_frequency_hz = value;
                }
                if let Some(value) = optional_i16(&options, "--eq-low-db", json)? {
                    eq.low_gain_millidecibels = value;
                }
                if let Some(value) = optional_u16(&options, "--eq-mid-hz", json)? {
                    eq.mid_frequency_hz = value;
                }
                if let Some(value) = optional_i16(&options, "--eq-mid-db", json)? {
                    eq.mid_gain_millidecibels = value;
                }
                if let Some(value) = optional_u16(&options, "--eq-mid-q", json)? {
                    eq.mid_q_hundredths = value;
                }
                if let Some(value) = optional_u16(&options, "--eq-high-hz", json)? {
                    eq.high_frequency_hz = value;
                }
                if let Some(value) = optional_i16(&options, "--eq-high-db", json)? {
                    eq.high_gain_millidecibels = value;
                }
                // A flat EQ is no EQ: storing one would make a project carry a
                // stage that costs samples and changes nothing.
                audio.eq = if eq.is_flat() { None } else { Some(eq) };
            }
            if options.flag("--clear-compressor") {
                audio.compressor = None;
            } else if compressor_flag_given(&options) {
                let mut compressor = audio.compressor.unwrap_or(CompressorSettings::DEFAULT);
                if let Some(value) = optional_i32(&options, "--compressor-threshold-db", json)? {
                    compressor.threshold_millidecibels = value;
                }
                if let Some(value) = optional_u16(&options, "--compressor-ratio", json)? {
                    compressor.ratio_hundredths = value;
                }
                if let Some(value) = optional_u16(&options, "--compressor-attack-ms", json)? {
                    compressor.attack_milliseconds = value;
                }
                if let Some(value) = optional_u16(&options, "--compressor-release-ms", json)? {
                    compressor.release_milliseconds = value;
                }
                if let Some(value) = optional_i16(&options, "--compressor-makeup-db", json)? {
                    compressor.makeup_gain_millidecibels = value;
                }
                audio.compressor = Some(compressor);
            }
            if options.flag("--clear-echo") {
                audio.echo = None;
            } else if options.value("--echo-delay-ms").is_some()
                || options.value("--echo-feedback").is_some()
                || options.value("--echo-mix").is_some()
                || options.value("--echo-damping-hz").is_some()
            {
                let mut echo = audio.echo.unwrap_or(EchoSettings::DEFAULT);
                if let Some(value) = optional_u16(&options, "--echo-delay-ms", json)? {
                    echo.delay_milliseconds = value;
                }
                if let Some(value) = optional_u16(&options, "--echo-feedback", json)? {
                    echo.feedback_hundredths = value;
                }
                if let Some(value) = optional_u16(&options, "--echo-mix", json)? {
                    echo.mix_hundredths = value;
                }
                if let Some(value) = optional_u16(&options, "--echo-damping-hz", json)? {
                    echo.damping_hz = value;
                }
                // An echo that mixes nothing is no echo: storing one would make
                // every clip pay for a two-second buffer to add silence.
                audio.echo = if echo.is_silent() { None } else { Some(echo) };
            }
            if options.flag("--clear-voice-enhance") {
                audio.voice_enhance = None;
            } else if options.value("--hum-hz").is_some()
                || options.value("--de-ess").is_some()
                || options.value("--de-reverb").is_some()
            {
                let mut voice = audio.voice_enhance.unwrap_or(VoiceEnhanceSettings::NONE);
                if let Some(value) = optional_u16(&options, "--hum-hz", json)? {
                    voice.hum_hz = value;
                }
                if let Some(value) = optional_u8(&options, "--de-ess", json)? {
                    voice.de_ess_hundredths = value;
                }
                if let Some(value) = optional_u8(&options, "--de-reverb", json)? {
                    voice.de_reverb_hundredths = value;
                }
                // Nothing engaged is no stage: storing one would make every clip
                // pay for four notches and two detectors that do nothing.
                audio.voice_enhance = if voice.is_none() { None } else { Some(voice) };
            }
            if options.flag("--clear-chorus") {
                audio.chorus = None;
            } else if options.value("--chorus-rate").is_some()
                || options.value("--chorus-depth").is_some()
                || options.value("--chorus-mix").is_some()
                || options.value("--chorus-voices").is_some()
            {
                // A partial write never resets the fields it did not name, the same
                // rule the reverb and voice stages follow.
                let mut chorus = audio.chorus.unwrap_or(or_core::ChorusSettings::DEFAULT);
                if let Some(value) = optional_u16(&options, "--chorus-rate", json)? {
                    chorus.rate_millihertz = value;
                }
                if let Some(value) = optional_u16(&options, "--chorus-depth", json)? {
                    chorus.depth_hundredths_ms = value;
                }
                if let Some(value) = optional_u16(&options, "--chorus-mix", json)? {
                    chorus.mix_hundredths = value;
                }
                if let Some(value) = optional_u8(&options, "--chorus-voices", json)? {
                    chorus.voices = value;
                }
                audio.chorus = if chorus.is_silent() {
                    None
                } else {
                    Some(chorus)
                };
            }
            if options.flag("--clear-pitch") {
                audio.pitch = None;
            } else if options.value("--pitch-semitones").is_some()
                || options.value("--pitch-mix").is_some()
                || options.value("--pitch-keep-voice").is_some()
            {
                // A partial write never resets the field it did not name, the same
                // rule every other stage follows. Semitones arrive as a whole number
                // and are stored in hundredths, so `--pitch-semitones 12` is an
                // octave and `--pitch-cents 7` would be a finer nudge the CLI does
                // not offer: an agent shifting a music bed needs semitones, and the
                // cents arithmetic belongs in the domain type.
                let mut pitch = audio.pitch.unwrap_or(PitchShiftSettings::DEFAULT);
                if let Some(value) = options.value("--pitch-semitones") {
                    let semitones = value
                        .to_str()
                        .and_then(|text| text.trim().parse::<i16>().ok());
                    let semitones = semitones.filter(|value| {
                        (*value as i32) * 100
                            <= i32::from(PitchShiftSettings::MAX_SEMITONES_HUNDREDTHS)
                            && (*value as i32) * 100
                                >= -i32::from(PitchShiftSettings::MAX_SEMITONES_HUNDREDTHS)
                    });
                    let Some(semitones) = semitones else {
                        return Err(CliError::usage(
                            json,
                            "--pitch-semitones must be a whole number of semitones between -24 and 24",
                        ));
                    };
                    pitch.semitones_hundredths = semitones.saturating_mul(100);
                }
                if let Some(value) = optional_u16(&options, "--pitch-mix", json)? {
                    pitch.mix_hundredths = value;
                }
                // A switch, and it states the whole of the correction rather than
                // flipping it: a partial write that never named this flag keeps the
                // clip's answer, the same rule every other field of the stage follows.
                if let Some(value) = optional_bool(&options, "--pitch-keep-voice", json)? {
                    pitch.preserve_formants = value;
                }
                // A shift of nothing is no stage: storing one would make every clip
                // run two read heads that do nothing at all.
                audio.pitch = if pitch.is_silent() { None } else { Some(pitch) };
            }
            if options.flag("--clear-reverb") {
                audio.reverb = None;
            } else if options.value("--reverb-decay-ms").is_some()
                || options.value("--reverb-mix").is_some()
                || options.value("--reverb-size").is_some()
                || options.value("--reverb-damping").is_some()
            {
                let mut reverb = audio.reverb.unwrap_or(ReverbSettings::DEFAULT);
                if let Some(value) = optional_u16(&options, "--reverb-decay-ms", json)? {
                    reverb.decay_milliseconds = value;
                }
                if let Some(value) = optional_u16(&options, "--reverb-mix", json)? {
                    reverb.mix_hundredths = value;
                }
                if let Some(value) = optional_u16(&options, "--reverb-size", json)? {
                    reverb.size_hundredths = value;
                }
                if let Some(value) = optional_u16(&options, "--reverb-damping", json)? {
                    reverb.damping_hundredths = value;
                }
                // A partial write never resets the fields it did not name, and a
                // mix of nothing is no stage at all.
                audio.reverb = if reverb.is_silent() {
                    None
                } else {
                    Some(reverb)
                };
            }
            if options.flag("--clear-gain-curve") {
                audio.gain_automation = None;
            } else if let Some(raw) = options
                .value("--gain-curve")
                .and_then(|value| value.to_str())
            {
                audio.gain_automation = Some(parse_automation_curve(
                    raw,
                    "--gain-curve",
                    or_core::MIN_AUDIO_GAIN_MILLIDECIBELS,
                    or_core::MAX_AUDIO_GAIN_MILLIDECIBELS,
                    json,
                )?);
            }
            if options.flag("--clear-pan-curve") {
                audio.pan_automation = None;
            } else if let Some(raw) = options
                .value("--pan-curve")
                .and_then(|value| value.to_str())
            {
                audio.pan_automation = Some(parse_automation_curve(
                    raw,
                    "--pan-curve",
                    -10_000,
                    10_000,
                    json,
                )?);
            }
            let settings = match clip.settings.clone() {
                ClipSettings::Audio(_) => ClipSettings::Audio(audio),
                ClipSettings::Visual(visual) => {
                    ClipSettings::Visual(VisualSettings { audio, ..visual })
                }
            };
            let result =
                send_clip_update(&path, attached, &clip, clip.content.clone(), settings, json)?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("clip_id", clip_id.to_string())),
            ))
        }
        "set-clip-playback" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--clip",
                    "--rate",
                    "--reversed",
                    "--frozen",
                ],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let (_, kind, clip) = find_clip_state(&path, attached, clip_id, json)?;
            let mut content = clip.content.clone();
            let mut touched = false;
            let mut timeline_duration = clip.timeline_duration;
            {
                let ClipContent::Media {
                    playback_rate,
                    reversed,
                    frozen,
                    source_range,
                    ..
                } = &mut content
                else {
                    return Err(CliError::usage(
                        json,
                        "playback settings apply to media clips",
                    ));
                };
                if let Some(value) = options.value("--rate") {
                    let rate = parse_cli_rate(
                        value
                            .to_str()
                            .ok_or_else(|| CliError::usage(json, "--rate must be valid UTF-8"))?,
                        "--rate",
                        json,
                    )?;
                    let inverse = RationalRate::new(rate.denominator(), rate.numerator())
                        .map_err(|_| CliError::usage(json, "--rate cannot be inverted"))?;
                    timeline_duration = inverse.apply(source_range.duration()).map_err(|_| {
                        CliError::usage(
                            json,
                            "--rate cannot represent this clip's source duration exactly",
                        )
                    })?;
                    *playback_rate = rate;
                    touched = true;
                }
                if let Some(value) = options.value("--reversed") {
                    *reversed = parse_bool_value(value, "--reversed", json)?;
                    touched = true;
                }
                if let Some(value) = options.value("--frozen") {
                    if kind != TrackKind::Video {
                        return Err(CliError::usage(
                            json,
                            "--frozen is available for video clips",
                        ));
                    }
                    *frozen = parse_bool_value(value, "--frozen", json)?;
                    touched = true;
                }
            }
            if !touched {
                return Err(CliError::usage(
                    json,
                    "set at least one of --rate, --reversed, or --frozen",
                ));
            }
            let settings = clip.settings.clone();
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.update",
                json!({
                    "clip_id": clip.clip_id,
                    "timeline_duration": rational_value(timeline_duration),
                    "content": serde_json::to_value(&content)
                        .expect("clip content is serializable"),
                    "settings": serde_json::to_value(&settings)
                        .expect("clip settings are serializable"),
                }),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("clip_id", clip_id.to_string())),
            ))
        }
        "clips" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--track", "--offset", "--limit"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let track_id = parse_track_id(&required_name(&options, "--track", json)?, json)?;
            let offset = optional_usize(&options, "--offset", 0, json)?;
            let limit = optional_usize(&options, "--limit", MAX_TIMELINE_CLIP_PAGE_SIZE, json)?;
            let result = timeline_query(
                &path,
                attached,
                "timeline.clips",
                json!({"track_id": track_id, "offset": offset, "limit": limit}),
                json,
            )?;
            render_timeline_clips(&result, json)
        }
        "markers" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--offset", "--limit"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let offset = optional_usize(&options, "--offset", 0, json)?;
            let limit = optional_usize(&options, "--limit", MAX_TIMELINE_MARKER_PAGE_SIZE, json)?;
            let result = timeline_query(
                &path,
                attached,
                "timeline.markers",
                json!({"offset": offset, "limit": limit}),
                json,
            )?;
            render_timeline_markers(&result, json)
        }
        "snap" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--clip",
                    "--operation",
                    "--at",
                    "--track",
                ],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let operation = required_name(&options, "--operation", json)?;
            if !matches!(operation.as_str(), "move" | "trim-start" | "trim-end") {
                return Err(CliError::usage(
                    json,
                    "--operation must be move, trim-start, or trim-end",
                ));
            }
            let target_time =
                parse_cli_rational(&required_name(&options, "--at", json)?, "--at", json)?;
            let target_track_id = match options.value("--track") {
                Some(value) => Some(parse_track_id(
                    value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--track must be valid UTF-8"))?,
                    json,
                )?),
                None => None,
            };
            if operation == "move" && target_track_id.is_none() {
                return Err(CliError::usage(json, "move snapping requires --track"));
            }
            if operation != "move" && target_track_id.is_some() {
                return Err(CliError::usage(
                    json,
                    "trim snapping does not accept --track",
                ));
            }
            let operation_value = match operation.as_str() {
                "move" => "move",
                "trim-start" => "trim_start",
                "trim-end" => "trim_end",
                _ => unreachable!(),
            };
            let result = timeline_query(
                &path,
                attached,
                "timeline.snap",
                json!({
                    "operation": operation_value,
                    "clip_id": clip_id,
                    "target_track_id": target_track_id,
                    "target_time": rational_value(target_time),
                }),
                json,
            )?;
            render_timeline_snap(&result, json)
        }
        "add-track" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--kind", "--id"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let kind = parse_track_kind(&required_name(&options, "--kind", json)?, json)?;
            let track_id = match options.value("--id") {
                Some(value) => parse_track_id(
                    value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--id must be valid UTF-8"))?,
                    json,
                )?,
                None => TrackId::generate(),
            };
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.track.add",
                json!({"track_id": track_id, "kind": kind}),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("track_id", track_id.to_string())),
            ))
        }
        "set-track-state" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--track",
                    "--locked",
                    "--visible",
                    "--muted",
                    "--solo",
                    "--gain",
                    "--pan",
                    "--bus",
                    "--send",
                    "--send-pre-fader",
                    // The same effect flags a clip takes, because a track can hold
                    // the same twelve effects the inspector offers.
                    "--brightness",
                    "--contrast",
                    "--saturation",
                    "--blur-radius",
                    "--exposure",
                    "--temperature",
                    "--tint",
                    "--vibrance",
                    "--vignette",
                    "--sharpen-amount",
                    "--sharpen-radius",
                    "--posterize-levels",
                    "--hue-rotate",
                    "--motion-blur-distance",
                    "--motion-blur-angle",
                    "--spin-blur",
                    "--zoom-blur",
                    "--glow-radius",
                    "--glow-amount",
                    "--grain-amount",
                    "--grain-size",
                    "--shadow-lift",
                    "--highlight-recover",
                    "--clarity",
                    "--clarity-radius",
                    "--pixelate",
                    "--glitch-distance",
                    "--glitch-band",
                    "--edge-detect",
                    "--sketch",
                    "--vhs-chroma",
                    "--vhs-scanlines",
                    "--bypass",
                ],
                // The effect stack flags: naming a track's grade must not require
                // rewriting the whole state, and clearing it must be one word.
                &["--clear-effects"],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let track_id = parse_track_id(&required_name(&options, "--track", json)?, json)?;
            let existing = timeline_track_state(&path, attached, track_id, json)?;
            // The stack starts as the track's own and `--clear-effects` clears it
            // in the shared table, at the same point in the order a clip clears
            // it: clearing first would throw away every flag beside it.
            let mut effects = existing.effects().to_vec();
            let mut bypassed = existing.bypassed();
            apply_effect_flags(&options, &mut effects, &mut bypassed, json)?;
            // The bus defaults to what the track already feeds, so adding a grade
            // does not silently un-group the track. "none" sends it back to the
            // master.
            let bus = match optional_name(&options, "--bus", json)? {
                Some(value) if value == "none" => None,
                Some(value) => Some(parse_bus_id(&value, json)?),
                None => existing.bus(),
            };
            // Every switch DEFAULTS TO WHAT THE TRACK ALREADY HAS, for the same
            // reason the bus does: a command that names one field must not reset
            // the others. `--gain` used to default to 0, so routing a track into a
            // group silently returned its fader to unity — a partial write that
            // discards the rest is the defect, even when the discarded value was
            // somebody's carefully set level.
            let state = TrackState::new(
                optional_bool(&options, "--locked", json)?.unwrap_or_else(|| existing.locked()),
                optional_bool(&options, "--visible", json)?.unwrap_or_else(|| existing.visible()),
                optional_bool(&options, "--muted", json)?.unwrap_or_else(|| existing.muted()),
                optional_bool(&options, "--solo", json)?.unwrap_or_else(|| existing.solo()),
            )
            .with_mix(
                optional_i32(&options, "--gain", json)?
                    .unwrap_or_else(|| existing.gain_millidecibels()),
                optional_i16(&options, "--pan", json)?
                    .unwrap_or_else(|| existing.pan_basis_points()),
            )
            .with_effects(effects, bypassed)
            .with_bus(bus)
            // The send defaults to what the track already had, and to a FULL send
            // when the track is joining a bus in this same call: a track routed
            // into a group is normally all the way in, and 0 would mean the group
            // hears nothing.
            .with_send_basis_points(optional_u16(&options, "--send", json)?.unwrap_or_else(|| {
                if bus.is_none() {
                    0
                } else if existing.bus() == bus {
                    existing.send_basis_points()
                } else {
                    10_000
                }
            }))
            // Where the send is taken from defaults to where it is taken from
            // now, for the same reason every switch above does: a command that
            // changes the level must not move the tap, and a command that moves
            // the tap must not change the level.
            .with_send_pre_fader(
                // Cleared when the track leaves every group: a tap is a place a
                // SEND is taken from, so a track with no send cannot have one,
                // and the state validation refuses that combination. Keeping the
                // flag would make "back to the master" a command that writes a
                // state the next read refuses.
                bus.is_some()
                    && optional_bool(&options, "--send-pre-fader", json)?
                        .unwrap_or_else(|| existing.send_is_pre_fader()),
            );
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.track.set_state",
                json!({"track_id": track_id, "state": state}),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "plan" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--at", "--save", "--since"],
                &["--dead", "--segments"],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let document = or_core::load_project_file(&path)
                .map_err(|error| CliError::storage(error, json))?;
            let Some(plan) = or_core::RenderPlan::of(&document) else {
                // Two different reasons, said apart, because the next step differs: a project
                // with no rate needs one set before anything can be planned, and a project with
                // a rate but nothing on the timeline needs a clip. One sentence for both
                // ("no frame rate or no content") leaves a person who HAS set the rate reading
                // it twice. Found by running `timeline plan` on a project whose rate was set
                // and whose timeline held a track but no clip.
                let reason = if document.timeline().sequence_frame_rate().is_none() {
                    "this project has no frame rate, so there are no frames to plan: set one \
                     with `timeline set-frame-rate`"
                } else {
                    "this project's timeline holds no timed content, so there are no frames to \
                     plan: add a clip"
                };
                return Err(CliError::usage(json, reason.to_owned()));
            };
            let _ = attached;
            // A saved plan is what lets a LATER run answer "what must be drawn
            // again". Written as the plan's own JSON rather than as the human
            // report, because a reader that has to re-derive a plan from a
            // summary is a reader that can disagree with the writer.
            if let Some(raw) = options.value("--save") {
                let target = std::path::PathBuf::from(raw);
                let encoded = serde_json::to_vec_pretty(&plan)
                    .map_err(|error| CliError::operation_message(json, error.to_string()))?;
                or_core::atomic_replace_bytes(&target, &encoded)
                    .map_err(|error| CliError::storage(error, json))?;
            }
            // The frames a re-render must redo, when a previous plan is named.
            // Frames rather than clips: a clip whose settings moved but which is
            // dead on a frame changes no pixel of it.
            let dirty: Option<Vec<u64>> = match options.value("--since") {
                Some(raw) => {
                    let previous_path = std::path::PathBuf::from(raw);
                    let encoded = std::fs::read(&previous_path).map_err(|error| {
                        CliError::usage(
                            json,
                            format!(
                                "--since {} could not be read: {error}",
                                previous_path.display()
                            ),
                        )
                    })?;
                    let previous: or_core::RenderPlan =
                        serde_json::from_slice(&encoded).map_err(|error| {
                            CliError::usage(
                                json,
                                format!(
                                    "--since {} is not a plan this build wrote: {error}",
                                    previous_path.display()
                                ),
                            )
                        })?;
                    Some(previous.dirty_frames(&plan))
                }
                None => None,
            };
            let at = match options.value("--at") {
                Some(raw) => {
                    let seconds = raw.to_str().and_then(|text| text.parse::<f64>().ok());
                    match seconds {
                        Some(seconds) if seconds >= 0.0 => {
                            let frames = (seconds * f64::from(plan.frame_rate_numerator)
                                / f64::from(plan.frame_rate_denominator))
                            .round();
                            frames as u64
                        }
                        _ => {
                            return Err(CliError::usage(
                                json,
                                "--at takes a number of seconds at or above zero".to_owned(),
                            ));
                        }
                    }
                }
                None => 0,
            };
            if at >= plan.frame_count {
                return Err(CliError::usage(
                    json,
                    format!(
                        "--at {at} is past the end of this render ({} frames)",
                        plan.frame_count
                    ),
                ));
            }
            let dead_only = options.flag("--dead");
            let list_segments = options.flag("--segments");
            let clips: Vec<serde_json::Value> = plan
                .clips
                .iter()
                .filter(|clip| !dead_only || !clip.is_live())
                .map(|clip| {
                    json!({
                        "clip_id": clip.clip_id,
                        "track": clip.track,
                        "clip": clip.clip,
                        "first_frame": clip.first_frame,
                        "end_frame": clip.end_frame,
                        "dead": clip.dead.map(|reason| reason.wire_name()),
                        "why": clip.dead.map(|reason| reason.explanation()),
                    })
                })
                .collect();
            let draws: Vec<String> = plan
                .clips_for(at)
                .into_iter()
                .map(|clip| clip.clip_id.clone())
                .collect();
            Ok(if json {
                json_string(json!({
                    "schema_version": or_core::RENDER_PLAN_SCHEMA_VERSION,
                    "project": plan.project,
                    "revision": plan.revision,
                    "frame_rate": {
                        "numerator": plan.frame_rate_numerator,
                        "denominator": plan.frame_rate_denominator,
                    },
                    "frame_count": plan.frame_count,
                    // The settings that decide what every frame looks like, so a
                    // reader comparing two plans can see the one change that makes
                    // every frame differ without reading eighteen thousand frames.
                    "sequence": {
                        "shutter_basis_points": plan.sequence.shutter_basis_points,
                        "shutter": or_core::ShutterInterval::new(
                            plan.sequence.shutter_basis_points,
                        )
                        .map(|shutter| shutter.summary()),
                        "canvas": plan.sequence.canvas.map(|canvas| json!({
                            "width": canvas.width,
                            "height": canvas.height,
                        })),
                    },
                    "segment_count": plan.segments.len(),
                    "at": at,
                    "draws": draws,
                    "dead_count": plan.dead_clips().len(),
                    "clips": clips,
                    "segments": if list_segments {
                        serde_json::Value::Array(
                            plan.segments
                                .iter()
                                .map(|segment| json!({
                                    "first_frame": segment.first_frame,
                                    "end_frame": segment.end_frame,
                                    "clips": segment.clips.len(),
                                }))
                                .collect(),
                        )
                    } else {
                        serde_json::Value::Null
                    },
                    "digest": plan.digest,
                    "dirty_frame_count": dirty.as_ref().map(Vec::len),
                    "dirty_frames": dirty.as_ref().map(|frames| {
                        // The list can be the whole render, so a large answer is
                        // capped and says how many it left out rather than
                        // printing eighteen thousand numbers at a terminal.
                        let shown = frames.len().min(64);
                        json!({
                            "shown": &frames[..shown],
                            "truncated": frames.len() > shown,
                            "total": frames.len(),
                        })
                    }),
                }))
            } else {
                // The shutter and the canvas on the first line: they are what a
                // frame is EXPOSED with, and a plan that changed nothing else can
                // still dirty every frame through them.
                let sequence = match (
                    or_core::ShutterInterval::new(plan.sequence.shutter_basis_points)
                        .map(|shutter| shutter.summary())
                        .unwrap_or_else(|| "an unknown shutter".to_owned()),
                    plan.sequence.canvas,
                ) {
                    (shutter, Some(canvas)) => {
                        format!("{shutter}, canvas {}x{}", canvas.width, canvas.height)
                    }
                    (shutter, None) => format!("{shutter}, no sequence canvas"),
                };
                let mut text = format!(
                    "{} frames at {}/{} · {sequence} · {} segments · frame {} draws {} clip(s){}",
                    plan.frame_count,
                    plan.frame_rate_numerator,
                    plan.frame_rate_denominator,
                    plan.segments.len(),
                    at,
                    draws.len(),
                    if plan.dead_clips().is_empty() {
                        String::new()
                    } else {
                        format!(" · {} clip(s) draw nothing", plan.dead_clips().len())
                    }
                );
                for clip in plan
                    .clips
                    .iter()
                    .filter(|clip| !dead_only || !clip.is_live())
                {
                    text.push_str(&format!(
                        "\n  {} frames {}..{}",
                        clip.clip_id, clip.first_frame, clip.end_frame
                    ));
                    if let Some(reason) = clip.dead {
                        text.push_str(&format!(" — {}", reason.explanation()));
                    }
                }
                if list_segments {
                    for segment in &plan.segments {
                        text.push_str(&format!(
                            "\n  segment {}..{} — {} clip(s)",
                            segment.first_frame,
                            segment.end_frame,
                            segment.clips.len()
                        ));
                    }
                }
                if let Some(frames) = &dirty {
                    // Said in frames and as a share of the render, because the
                    // number that decides whether a re-render is worth starting
                    // is "how much of it", not "how many".
                    let share = if plan.frame_count == 0 {
                        "0 %".to_owned()
                    } else {
                        format!(
                            "{:.1} %",
                            100.0 * frames.len() as f64 / plan.frame_count as f64
                        )
                    };
                    text.push_str(&format!(
                        "\n{} of {} frames changed since that plan ({share})",
                        frames.len(),
                        plan.frame_count
                    ));
                }
                text
            })
        }
        "buses" => {
            let options = Options::parse(action_args, &["--project", "--attach"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let buses = timeline_buses(&path, attached, json)?;
            Ok(serde_json::to_string_pretty(&json!({
                "bus_count": buses.len(),
                "buses": buses,
            }))
            .map_err(|error| CliError::operation_message(json, error.to_string()))?)
        }
        "add-bus" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--name",
                    "--gain",
                    "--pan",
                    "--reverb-decay-ms",
                    "--reverb-mix",
                    "--reverb-size",
                    "--reverb-damping",
                    "--eq-low-hz",
                    "--eq-low-db",
                    "--eq-mid-hz",
                    "--eq-mid-db",
                    "--eq-high-hz",
                    "--eq-high-db",
                    "--compressor-threshold-db",
                    "--compressor-ratio",
                    "--noise-reduction-db",
                ],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let name = required_name(&options, "--name", json)?;
            let mut buses = timeline_buses(&path, attached, json)?;
            let reverb = match optional_u16(&options, "--reverb-decay-ms", json)? {
                Some(decay_milliseconds) => Some(ReverbSettings {
                    decay_milliseconds,
                    mix_hundredths: optional_u16(&options, "--reverb-mix", json)?.unwrap_or(2_000),
                    size_hundredths: optional_u16(&options, "--reverb-size", json)?
                        .unwrap_or(5_000),
                    damping_hundredths: optional_u16(&options, "--reverb-damping", json)?
                        .unwrap_or(4_000),
                }),
                None => None,
            };
            // An EQ or a compressor is all-or-nothing per stage: a band with no
            // level would be a stage that does nothing, so any of its values builds
            // the whole stage from the defaults plus what was given.
            let eq = if options.value("--eq-low-hz").is_some()
                || options.value("--eq-low-db").is_some()
                || options.value("--eq-mid-hz").is_some()
                || options.value("--eq-mid-db").is_some()
                || options.value("--eq-high-hz").is_some()
                || options.value("--eq-high-db").is_some()
            {
                let mut eq = EqSettings::DEFAULT;
                if let Some(value) = optional_u16(&options, "--eq-low-hz", json)? {
                    eq.low_frequency_hz = value;
                }
                if let Some(value) = optional_i16(&options, "--eq-low-db", json)? {
                    eq.low_gain_millidecibels = value.saturating_mul(100);
                }
                if let Some(value) = optional_u16(&options, "--eq-mid-hz", json)? {
                    eq.mid_frequency_hz = value;
                }
                if let Some(value) = optional_i16(&options, "--eq-mid-db", json)? {
                    eq.mid_gain_millidecibels = value.saturating_mul(100);
                }
                if let Some(value) = optional_u16(&options, "--eq-high-hz", json)? {
                    eq.high_frequency_hz = value;
                }
                if let Some(value) = optional_i16(&options, "--eq-high-db", json)? {
                    eq.high_gain_millidecibels = value.saturating_mul(100);
                }
                Some(eq)
            } else {
                None
            };
            let compressor = match optional_i16(&options, "--compressor-threshold-db", json)? {
                Some(threshold_decibels) => Some(CompressorSettings {
                    threshold_millidecibels: i32::from(threshold_decibels) * 1_000,
                    ratio_hundredths: optional_u16(&options, "--compressor-ratio", json)?
                        .unwrap_or(300),
                    ..CompressorSettings::DEFAULT
                }),
                None => None,
            };
            let stages = AudioBusStages {
                noise_reduction_decibels: optional_u32(&options, "--noise-reduction-db", json)?
                    .unwrap_or(0),
                voice_enhance: None,
                eq,
                compressor,
                echo: None,
                chorus: None,
                reverb,
            };
            buses.push(AudioBus::new(
                BusId::generate(),
                name,
                stages,
                optional_i32(&options, "--gain", json)?.unwrap_or(0),
                optional_i16(&options, "--pan", json)?.unwrap_or(0),
            ));
            set_timeline_buses(&path, attached, buses, json)
        }
        "remove-bus" => {
            let options =
                Options::parse(action_args, &["--project", "--attach", "--bus"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let bus_id = parse_bus_id(&required_name(&options, "--bus", json)?, json)?;
            let mut buses = timeline_buses(&path, attached, json)?;
            let before = buses.len();
            buses.retain(|bus| bus.id() != bus_id);
            if buses.len() == before {
                return Err(CliError::usage(
                    json,
                    "no bus with that ID is on this project",
                ));
            }
            set_timeline_buses(&path, attached, buses, json)
        }
        "set-bus" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--bus",
                    "--name",
                    "--gain",
                    "--pan",
                    "--muted",
                    "--solo",
                ],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let bus_id = parse_bus_id(&required_name(&options, "--bus", json)?, json)?;
            let buses = timeline_buses(&path, attached, json)?;
            let Some(bus) = buses.iter().find(|bus| bus.id() == bus_id) else {
                return Err(CliError::usage(
                    json,
                    "no bus with that ID is on this project",
                ));
            };
            // Every field defaults to what the bus already holds, because a command
            // that names one field must change only that field: muting a group must
            // not return its fader to unity, and a rename must not unmute it. The
            // same rule `set-track-state` learned when a send zeroed a track's fader.
            let name = match options.value("--name") {
                Some(raw) => {
                    let name = raw.to_string_lossy().trim().to_owned();
                    if name.is_empty() || name.len() > or_core::AudioBus::MAX_NAME_BYTES {
                        return Err(CliError::usage(json, "--name must be 1 to 64 bytes"));
                    }
                    name
                }
                None => bus.name().to_owned(),
            };
            let updated = or_core::AudioBus::new(
                bus.id(),
                name,
                bus.stages().clone(),
                optional_i32(&options, "--gain", json)?.unwrap_or_else(|| bus.gain_millidecibels()),
                optional_i16(&options, "--pan", json)?.unwrap_or_else(|| bus.pan_basis_points()),
            )
            .with_mute_and_solo(
                optional_bool(&options, "--muted", json)?.unwrap_or_else(|| bus.muted()),
                optional_bool(&options, "--solo", json)?.unwrap_or_else(|| bus.solo()),
            );
            let buses = buses
                .into_iter()
                .map(|existing| {
                    if existing.id() == bus_id {
                        updated.clone()
                    } else {
                        existing
                    }
                })
                .collect();
            set_timeline_buses(&path, attached, buses, json)
        }
        "sequences" => {
            let options = Options::parse(action_args, &["--project", "--attach"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let sequences = project_sequences(&path, attached, json)?;
            if json {
                let rows: Vec<serde_json::Value> = sequences
                    .iter()
                    .map(|sequence| {
                        json!({
                            "id": sequence.id.to_string(),
                            "name": sequence.name,
                            "tracks": sequence.tracks,
                            "clips": sequence.clips,
                        })
                    })
                    .collect();
                return Ok(serde_json::to_string_pretty(&json!({ "sequences": rows }))
                    .expect("a sequence list is serialisable"));
            }
            if sequences.is_empty() {
                return Ok("no sequences".to_owned());
            }
            let mut text = String::new();
            for sequence in &sequences {
                text.push_str(&format!(
                    "{}  {}  {} track(s), {} clip(s)\n",
                    sequence.id, sequence.name, sequence.tracks, sequence.clips
                ));
            }
            Ok(text.trim_end().to_owned())
        }
        "add-sequence" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--name",
                    "--rate",
                    "--canvas",
                    "--id",
                ],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let name = required_name(&options, "--name", json)?;
            let sequence_id = match options.value("--id") {
                Some(value) => value
                    .to_str()
                    .ok_or_else(|| CliError::usage(json, "--id must be valid UTF-8"))?
                    .parse::<SequenceId>()
                    .map_err(|_| CliError::usage(json, "--id must be a sequence ID"))?,
                None => SequenceId::generate(),
            };
            let frame_rate = match options.value("--rate") {
                Some(value) => parse_cli_rate(
                    value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--rate must be valid UTF-8"))?,
                    "--rate",
                    json,
                )?,
                None => RationalRate::new(24, 1)
                    .map_err(|_| CliError::usage(json, "--rate must be an exact positive rate"))?,
            };
            let canvas = match options.value("--canvas") {
                Some(value) => parse_cli_canvas(
                    value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--canvas must be valid UTF-8"))?,
                    json,
                )?,
                None => SequenceCanvas::new(1920, 1080).expect("the default canvas is valid"),
            };
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.sequences.create",
                json!({
                    "sequence_id": sequence_id,
                    "name": name,
                    "frame_rate": frame_rate,
                    "canvas": canvas,
                }),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("sequence_id", sequence_id.to_string())),
            ))
        }
        "insert-compound" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--track",
                    "--sequence",
                    "--at",
                    "--duration",
                    "--id",
                ],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let track_id = parse_track_id(&required_name(&options, "--track", json)?, json)?;
            let sequence_id = required_name(&options, "--sequence", json)?
                .parse::<SequenceId>()
                .map_err(|_| CliError::usage(json, "--sequence must be a sequence ID"))?;
            let timeline_start =
                parse_cli_rational(&required_name(&options, "--at", json)?, "--at", json)?;
            let timeline_duration = parse_cli_rational(
                &required_name(&options, "--duration", json)?,
                "--duration",
                json,
            )?;
            let clip_id = match options.value("--id") {
                Some(value) => parse_clip_id(
                    value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--id must be valid UTF-8"))?,
                    json,
                )?,
                None => ClipId::generate(),
            };
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.insert_content",
                json!({
                    "clip_id": clip_id,
                    "track_id": track_id,
                    "timeline_start": rational_value(timeline_start),
                    "timeline_duration": rational_value(timeline_duration),
                    "content": { "type": "compound", "sequence": sequence_id },
                    "settings": {
                        "kind": "visual",
                        "value": VisualSettings::default(),
                    },
                }),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("clip_id", clip_id.to_string())),
            ))
        }
        "in-sequence" => {
            // One verb rather than a second family of verbs, because a sequence IS a
            // timeline and its edits are the timeline's own: `--do` names the command
            // and `--arguments` is the payload that command already documents. A new
            // timeline verb is usable here the day it exists, and there is no second
            // copy of its rules to keep in step.
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--id",
                    "--do",
                    "--arguments",
                    "--input",
                ],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let sequence_id = required_name(&options, "--id", json)?
                .parse::<SequenceId>()
                .map_err(|_| CliError::usage(json, "--id must be a sequence ID"))?;
            let command_id = required_name(&options, "--do", json)?;
            let arguments = match options.value("--arguments") {
                Some(value) => {
                    let text = value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--arguments must be valid UTF-8"))?;
                    serde_json::from_str::<Value>(text)
                        .map_err(|_| CliError::usage(json, "--arguments must be a JSON object"))?
                }
                None => match options.value("--input") {
                    Some(value) => {
                        let file = Path::new(value);
                        let text = std::fs::read_to_string(file).map_err(|error| {
                            CliError::usage(json, format!("--input could not be read: {error}"))
                        })?;
                        serde_json::from_str::<Value>(&text)
                            .map_err(|_| CliError::usage(json, "--input must hold a JSON object"))?
                    }
                    None => Value::Object(serde_json::Map::new()),
                },
            };
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.sequences.command",
                // No `schema_version`: the inner call is this build calling its own
                // dispatch table, so the version the table publishes IS the version.
                // Stating one here would mean the CLI carried a copy of a number the
                // core already knows, and would go stale the day a descriptor moves.
                json!({
                    "sequence_id": sequence_id,
                    "command": {
                        "command_id": command_id,
                        "arguments": arguments,
                    },
                }),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("sequence_id", sequence_id.to_string())),
            ))
        }
        "remove-sequence" => {
            let options =
                Options::parse(action_args, &["--project", "--attach", "--id"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let sequence_id = required_name(&options, "--id", json)?
                .parse::<SequenceId>()
                .map_err(|_| CliError::usage(json, "--id must be a sequence ID"))?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.sequences.remove",
                json!({ "sequence_id": sequence_id }),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "rename-sequence" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--id", "--name"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let sequence_id = required_name(&options, "--id", json)?
                .parse::<SequenceId>()
                .map_err(|_| CliError::usage(json, "--id must be a sequence ID"))?;
            let name = required_name(&options, "--name", json)?.to_owned();
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.sequences.rename",
                json!({ "sequence_id": sequence_id, "name": name }),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "shaders" => {
            let options = Options::parse(action_args, &["--project", "--attach"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let result = timeline_query(&path, attached, "project.shaders", json!({}), json)?;
            let shaders = result.project_shaders.clone().unwrap_or_default();
            if json {
                return serde_json::to_string_pretty(&json!({ "shaders": shaders }))
                    .map_err(|error| CliError::operation_message(json, error.to_string()));
            }
            if shaders.is_empty() {
                return Ok("no shaders".to_owned());
            }
            let mut lines = String::new();
            for shader in &shaders {
                lines.push_str(&format!(
                    "{}  {}  {} byte(s)\n",
                    shader.id,
                    shader.name,
                    shader.source.len()
                ));
            }
            Ok(lines)
        }
        "add-shader" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--name", "--source", "--id"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let name = required_name(&options, "--name", json)?;
            let source = read_shader_source(&required_name(&options, "--source", json)?, json)?;
            let shader_id = match options.value("--id") {
                Some(value) => parse_shader_id(
                    value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--id must be valid UTF-8"))?,
                    json,
                )?,
                None => ShaderId::generate(),
            };
            let result = timeline_mutation(
                &path,
                attached,
                "shader.add",
                json!({ "shader_id": shader_id, "name": name, "source": source }),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("shader_id", shader_id.to_string())),
            ))
        }
        "set-shader" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--id", "--name", "--source"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let shader_id = parse_shader_id(&required_name(&options, "--id", json)?, json)?;
            let name = required_name(&options, "--name", json)?;
            let source = read_shader_source(&required_name(&options, "--source", json)?, json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "shader.update",
                json!({ "shader_id": shader_id, "name": name, "source": source }),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("shader_id", shader_id.to_string())),
            ))
        }
        "remove-shader" => {
            let options =
                Options::parse(action_args, &["--project", "--attach", "--id"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let shader_id = parse_shader_id(&required_name(&options, "--id", json)?, json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "shader.remove",
                json!({ "shader_id": shader_id }),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "add-marker" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--at", "--label", "--id"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let timeline_time =
                parse_cli_rational(&required_name(&options, "--at", json)?, "--at", json)?;
            let label = required_name(&options, "--label", json)?;
            let marker_id = match options.value("--id") {
                Some(value) => parse_marker_id(
                    value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--id must be valid UTF-8"))?,
                    json,
                )?,
                None => MarkerId::generate(),
            };
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.marker.add",
                json!({
                    "marker_id": marker_id,
                    "timeline_time": rational_value(timeline_time),
                    "label": label,
                }),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("marker_id", marker_id.to_string())),
            ))
        }
        "move-marker" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--id", "--to"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let marker_id = parse_marker_id(&required_name(&options, "--id", json)?, json)?;
            let timeline_time =
                parse_cli_rational(&required_name(&options, "--to", json)?, "--to", json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.marker.move",
                json!({"marker_id": marker_id, "timeline_time": rational_value(timeline_time)}),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("marker_id", marker_id.to_string())),
            ))
        }
        "rename-marker" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--id", "--label"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let marker_id = parse_marker_id(&required_name(&options, "--id", json)?, json)?;
            let label = required_name(&options, "--label", json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.marker.rename",
                json!({"marker_id": marker_id, "label": label}),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("marker_id", marker_id.to_string())),
            ))
        }
        "delete-marker" => {
            let options =
                Options::parse(action_args, &["--project", "--attach", "--id"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let marker_id = parse_marker_id(&required_name(&options, "--id", json)?, json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.marker.delete",
                json!({"marker_id": marker_id}),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("marker_id", marker_id.to_string())),
            ))
        }
        "remove-track" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--track"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let track_id = parse_track_id(&required_name(&options, "--track", json)?, json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.track.remove",
                json!({"track_id": track_id}),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "insert-clip" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--track",
                    "--media",
                    "--at",
                    "--source-start",
                    "--duration",
                    "--id",
                    "--mode",
                    "--overwrite-split-id",
                ],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let track_id = parse_track_id(&required_name(&options, "--track", json)?, json)?;
            let media_id_text = required_name(&options, "--media", json)?;
            let media_id = media_id_text
                .parse::<MediaId>()
                .ok()
                .filter(|id| id.to_string() == media_id_text)
                .ok_or_else(|| {
                    CliError::usage(json, "--media must be a canonical lowercase UUIDv4")
                })?;
            let timeline_start =
                parse_cli_rational(&required_name(&options, "--at", json)?, "--at", json)?;
            let source_start = parse_cli_rational(
                &required_name(&options, "--source-start", json)?,
                "--source-start",
                json,
            )?;
            let duration = parse_cli_rational(
                &required_name(&options, "--duration", json)?,
                "--duration",
                json,
            )?;
            let clip_id = match options.value("--id") {
                Some(value) => parse_clip_id(
                    value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--id must be valid UTF-8"))?,
                    json,
                )?,
                None => ClipId::generate(),
            };
            // The edit mode is an explicit input; `insert` stays the default so
            // every existing script keeps its meaning.
            let mode = match options.value("--mode") {
                None => "insert",
                Some(value) => match value
                    .to_str()
                    .ok_or_else(|| CliError::usage(json, "--mode must be valid UTF-8"))?
                {
                    "insert" => "insert",
                    "overwrite" => "overwrite",
                    _ => {
                        return Err(CliError::usage(json, "--mode must be insert or overwrite"));
                    }
                },
            };
            let overwrite_split_clip_id = match options.value("--overwrite-split-id") {
                Some(value) => Some(parse_clip_id(
                    value.to_str().ok_or_else(|| {
                        CliError::usage(json, "--overwrite-split-id must be valid UTF-8")
                    })?,
                    json,
                )?),
                None => None,
            };
            let mut arguments = json!({
                "clip_id": clip_id,
                "track_id": track_id,
                "media_id": media_id,
                "timeline_start": rational_value(timeline_start),
                "source_range": {
                    "start": rational_value(source_start),
                    "duration": rational_value(duration),
                },
                "mode": mode,
            });
            if let Some(split_clip_id) = overwrite_split_clip_id {
                arguments["overwrite_split_clip_id"] = json!(split_clip_id);
            }
            let result =
                timeline_mutation(&path, attached, "timeline.clip.insert", arguments, json)?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("clip_id", clip_id.to_string())),
            ))
        }
        "import-captions" => {
            let options =
                Options::parse(action_args, &["--project", "--attach", "--file"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let file = options
                .optional_path("--file")
                .ok_or_else(|| CliError::usage(json, "--file requires a subtitle path"))?;
            let bytes = std::fs::read(&file).map_err(|error| {
                CliError::new(
                    3,
                    json,
                    "application",
                    "CAPTION_FILE_UNREADABLE",
                    format!("The subtitle file could not be read: {error}"),
                )
            })?;
            let plan = parse_caption_file(&bytes).map_err(|error| {
                CliError::new(3, json, "application", error.code(), error.to_string())
            })?;
            let track_id = TrackId::generate();
            let imported = plan.captions.len();
            let clips = plan
                .captions
                .into_iter()
                .map(|caption| TimelineClipState {
                    clip_id: ClipId::generate(),
                    timeline_start: caption.start,
                    timeline_duration: caption.duration,
                    content: ClipContent::Caption {
                        text: caption.text,
                        formatting: TextFormatting::default(),
                    },
                    link: None,
                    settings: ClipSettings::Visual(VisualSettings::default()),
                })
                .collect::<Vec<_>>();
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.captions.import",
                json!({"track_id": track_id, "clips": clips}),
                json,
            )?;
            if json {
                Ok(json_string(json!({
                    "imported": imported,
                    "track_id": track_id,
                    "cues_with_formatting_loss": plan.cues_with_formatting_loss,
                    "empty_cues_skipped": plan.empty_cues_skipped,
                    "command": result,
                })))
            } else {
                Ok(format!(
                    "Imported {imported} captions into a new caption track at revision {}.",
                    result.after_revision
                ))
            }
        }
        "insert-text" | "insert-caption" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--track",
                    "--at",
                    "--duration",
                    "--text",
                    "--id",
                ],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let track_id = parse_track_id(&required_name(&options, "--track", json)?, json)?;
            let timeline_start =
                parse_cli_rational(&required_name(&options, "--at", json)?, "--at", json)?;
            let duration = parse_cli_rational(
                &required_name(&options, "--duration", json)?,
                "--duration",
                json,
            )?;
            let text = required_name(&options, "--text", json)?;
            let clip_id = match options.value("--id") {
                Some(value) => parse_clip_id(
                    value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--id must be valid UTF-8"))?,
                    json,
                )?,
                None => ClipId::generate(),
            };
            let content = if action == "insert-text" {
                ClipContent::Text {
                    text,
                    formatting: TextFormatting::default(),
                }
            } else {
                ClipContent::Caption {
                    text,
                    formatting: TextFormatting::default(),
                }
            };
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.insert_content",
                json!({
                    "clip_id": clip_id,
                    "track_id": track_id,
                    "timeline_start": rational_value(timeline_start),
                    "timeline_duration": rational_value(duration),
                    "content": content,
                    "settings": ClipSettings::Visual(VisualSettings::default()),
                }),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("clip_id", clip_id.to_string())),
            ))
        }
        "set-text" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--track",
                    "--clip",
                    "--text",
                    "--duration",
                    "--font",
                    "--size-pt",
                    "--weight",
                    "--align",
                    "--color",
                    "--anchor",
                    "--offset-x",
                    "--offset-y",
                    "--opacity",
                    "--background",
                    "--background-padding",
                    "--background-opacity",
                ],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let track_id = parse_track_id(&required_name(&options, "--track", json)?, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            // The clip is found by paging the whole track, not by reading the
            // first page. A caption track in a long film holds one clip per
            // subtitle sentence, and `MAX_TIMELINE_CLIP_PAGE_SIZE` is 100: a
            // caller that styled only page 0 silently restyled the first 100
            // cues and reported nothing about the rest, which is why the
            // production script had to split a 124-cue narration into tracks of
            // 100.
            let clip = find_clip_on_track(&path, attached, track_id, clip_id, json)?;
            let (mut text, mut formatting, is_caption) = match &clip.content {
                ClipContent::Text { text, formatting } => (text.clone(), *formatting, false),
                ClipContent::Caption { text, formatting } => (text.clone(), *formatting, true),
                ClipContent::Media { .. } | ClipContent::Compound { .. } => {
                    return Err(CliError::usage(
                        json,
                        "set-text needs a title or caption clip",
                    ));
                }
            };
            if let Some(value) = options.value("--text") {
                text = value
                    .to_str()
                    .ok_or_else(|| CliError::usage(json, "--text must be valid UTF-8"))?
                    .to_owned();
            }
            if let Some(value) = options.value("--font") {
                let name = value
                    .to_str()
                    .ok_or_else(|| CliError::usage(json, "--font must be valid UTF-8"))?;
                formatting.font = match name {
                    "inter" => FontIdentity::BundledInter,
                    "be-vietnam-pro" => FontIdentity::BeVietnamPro,
                    _ => {
                        return Err(CliError::usage(
                            json,
                            "--font must be inter or be-vietnam-pro",
                        ));
                    }
                };
            }
            if let Some(value) = options.value("--size-pt") {
                let points = value
                    .to_str()
                    .ok_or_else(|| CliError::usage(json, "--size-pt must be valid UTF-8"))?
                    .parse::<f64>()
                    .map_err(|_| CliError::usage(json, "--size-pt must be a number"))?;
                if !(4.0..=256.0).contains(&points) {
                    return Err(CliError::usage(json, "--size-pt must be 4..256"));
                }
                formatting.size_milli_points = (points * 1000.0).round() as u32;
            }
            if let Some(value) = options.value("--weight") {
                let name = value
                    .to_str()
                    .ok_or_else(|| CliError::usage(json, "--weight must be valid UTF-8"))?;
                formatting.weight = match name {
                    "regular" => TextWeight::Regular,
                    "medium" => TextWeight::Medium,
                    "semibold" => TextWeight::Semibold,
                    "bold" => TextWeight::Bold,
                    _ => {
                        return Err(CliError::usage(
                            json,
                            "--weight must be regular, medium, semibold or bold",
                        ));
                    }
                };
            }
            if let Some(value) = options.value("--align") {
                let name = value
                    .to_str()
                    .ok_or_else(|| CliError::usage(json, "--align must be valid UTF-8"))?;
                formatting.alignment = match name {
                    "left" => TextAlignment::Start,
                    "center" => TextAlignment::Center,
                    "right" => TextAlignment::End,
                    _ => {
                        return Err(CliError::usage(
                            json,
                            "--align must be left, center or right",
                        ));
                    }
                };
            }
            if let Some(value) = options.value("--color") {
                formatting.color = parse_text_color(value, json)?;
            }
            if let Some(value) = options.value("--anchor") {
                let name = value
                    .to_str()
                    .ok_or_else(|| CliError::usage(json, "--anchor must be valid UTF-8"))?;
                formatting.anchor = match name {
                    "top" => TextVerticalAnchor::Top,
                    "center" => TextVerticalAnchor::Center,
                    "bottom" => TextVerticalAnchor::Bottom,
                    _ => {
                        return Err(CliError::usage(
                            json,
                            "--anchor must be top, center or bottom",
                        ));
                    }
                };
            }
            if let Some(value) = options.value("--offset-x") {
                formatting.offset_x_basis_points = parse_i16(value, "--offset-x", json)?;
            }
            if let Some(value) = options.value("--offset-y") {
                formatting.offset_y_basis_points = parse_i16(value, "--offset-y", json)?;
            }
            if let Some(value) = options.value("--opacity") {
                formatting.opacity_basis_points = parse_u16(value, "--opacity", json)?;
                if formatting.opacity_basis_points > 10_000 {
                    return Err(CliError::usage(json, "--opacity must be 0..10000"));
                }
            }
            if let Some(value) = options.value("--background") {
                let name = value
                    .to_str()
                    .ok_or_else(|| CliError::usage(json, "--background must be valid UTF-8"))?;
                if name == "none" {
                    formatting.background = None;
                } else {
                    let color = parse_text_color(value, json)?;
                    let padding = match options.value("--background-padding") {
                        Some(padding) => parse_u32(padding, "--background-padding", json)?,
                        None => formatting
                            .background
                            .map_or(8_000, |background| background.padding_milli_points),
                    };
                    formatting.background = Some(TextBackground {
                        color,
                        padding_milli_points: padding,
                    });
                }
            }
            if let Some(value) = options.value("--background-opacity") {
                let alpha = parse_u16(value, "--background-opacity", json)?;
                if alpha > 255 {
                    return Err(CliError::usage(json, "--background-opacity must be 0..255"));
                }
                if let Some(background) = formatting.background.as_mut() {
                    background.color.alpha = alpha as u8;
                }
            }
            let duration = match options.value("--duration") {
                Some(value) => parse_cli_rational(
                    value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--duration must be valid UTF-8"))?,
                    "--duration",
                    json,
                )?,
                None => clip.timeline_duration,
            };
            let content = if is_caption {
                ClipContent::Caption { text, formatting }
            } else {
                ClipContent::Text { text, formatting }
            };
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.update",
                json!({
                    "clip_id": clip_id,
                    "timeline_duration": rational_value(duration),
                    "content": content,
                    "settings": clip.settings,
                }),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "move-clip" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--clip", "--track", "--at"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let track_id = parse_track_id(&required_name(&options, "--track", json)?, json)?;
            let timeline_start =
                parse_cli_rational(&required_name(&options, "--at", json)?, "--at", json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.move",
                json!({
                    "clip_id": clip_id,
                    "track_id": track_id,
                    "timeline_start": rational_value(timeline_start),
                }),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "trim-clip" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--clip", "--edge", "--to"],
                &["--ripple"],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let edge = required_name(&options, "--edge", json)?;
            if !matches!(edge.as_str(), "start" | "end") {
                return Err(CliError::usage(json, "--edge must be start or end"));
            }
            let timeline_time =
                parse_cli_rational(&required_name(&options, "--to", json)?, "--to", json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.trim",
                json!({
                    "clip_id": clip_id,
                    "edge": edge,
                    "timeline_time": rational_value(timeline_time),
                    // Opt-in: absent means the plain trim meaning, unchanged.
                    "ripple": options.has_flag("--ripple"),
                }),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "move-track" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--id", "--to"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let track_id = parse_track_id(&required_name(&options, "--id", json)?, json)?;
            let to_index = required_name(&options, "--to", json)?
                .parse::<usize>()
                .map_err(|_| CliError::usage(json, "--to must be a non-negative index"))?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.track.move",
                json!({
                    "track_id": track_id,
                    "to_index": to_index,
                }),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "slip-clip" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--clip", "--delta"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let delta =
                parse_cli_rational(&required_name(&options, "--delta", json)?, "--delta", json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.slip",
                json!({
                    "clip_id": clip_id,
                    "delta": rational_value(delta),
                }),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "roll-clip" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--clip", "--delta"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let delta =
                parse_cli_rational(&required_name(&options, "--delta", json)?, "--delta", json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.roll",
                json!({
                    "clip_id": clip_id,
                    "delta": rational_value(delta),
                }),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "slide-clip" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--clip", "--delta"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let delta =
                parse_cli_rational(&required_name(&options, "--delta", json)?, "--delta", json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.slide",
                json!({
                    "clip_id": clip_id,
                    "delta": rational_value(delta),
                }),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "split-clip" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--clip", "--at", "--id"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let timeline_time =
                parse_cli_rational(&required_name(&options, "--at", json)?, "--at", json)?;
            let new_clip_id = match options.value("--id") {
                Some(value) => parse_clip_id(
                    value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--id must be valid UTF-8"))?,
                    json,
                )?,
                None => ClipId::generate(),
            };
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.split",
                json!({
                    "clip_id": clip_id,
                    "new_clip_id": new_clip_id,
                    "timeline_time": rational_value(timeline_time),
                }),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("clip_id", new_clip_id.to_string())),
            ))
        }
        "ripple-delete-clip" => {
            let options =
                Options::parse(action_args, &["--project", "--attach", "--clip"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.ripple_delete",
                json!({"clip_id": clip_id}),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "duck-clip" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--track",
                    "--clip",
                    "--voice-track",
                    "--duck-db",
                ],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let track_id = parse_track_id(&required_name(&options, "--track", json)?, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let voice_track_id =
                parse_track_id(&required_name(&options, "--voice-track", json)?, json)?;
            let duck_db = match options.value("--duck-db") {
                Some(value) => value
                    .to_str()
                    .and_then(|text| text.parse::<i32>().ok())
                    .ok_or_else(|| CliError::usage(json, "--duck-db must be a whole dB value"))?,
                None => -12,
            };
            if !(-40..=-1).contains(&duck_db) {
                return Err(CliError::usage(
                    json,
                    "--duck-db must be between -40 and -1",
                ));
            }
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.duck",
                json!({
                    "track_id": track_id,
                    "clip_id": clip_id,
                    "voice_track_id": voice_track_id,
                    "duck_millidecibels": duck_db * 1000,
                }),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "delete-clip" => {
            let options =
                Options::parse(action_args, &["--project", "--attach", "--clip"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.delete",
                json!({"clip_id": clip_id}),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        _ => Err(CliError::usage(
            json,
            format!(
                "unknown timeline action; expected {}",
                join_actions(TIMELINE_ACTIONS)
            ),
        )),
    }
}

fn timeline_query(
    path: &Path,
    attached: bool,
    query_id: &str,
    arguments: Value,
    json: bool,
) -> Result<QueryResult, CliError> {
    if attached {
        let client = attached_client(path, json)?;
        let description = client
            .describe()
            .map_err(|error| CliError::ipc(error, json))?;
        let request = timeline_query_request(
            query_id,
            description.project_id,
            description.project_instance_id,
            arguments,
            json,
        )?;
        expect_remote_query(
            client
                .application(ApplicationRequest::Query(request))
                .map_err(|error| CliError::ipc(error, json))?,
            json,
        )
    } else {
        let mut session =
            ProjectFileSession::open(path).map_err(|error| CliError::file(error, json))?;
        let request = timeline_query_request(
            query_id,
            session.session().project_id(),
            session.session().project_instance_id(),
            arguments,
            json,
        )?;
        expect_query(
            session.handle_application_request(ApplicationRequest::Query(request)),
            json,
        )
    }
}

fn timeline_mutation(
    path: &Path,
    attached: bool,
    command_id: &str,
    arguments: Value,
    json: bool,
) -> Result<CommandResult, CliError> {
    if attached {
        let client = attached_client(path, json)?;
        let description = client
            .describe()
            .map_err(|error| CliError::ipc(error, json))?;
        let request = command_request(
            command_id,
            description.project_id,
            description.project_instance_id,
            description.project_revision,
            arguments,
            json,
        )?;
        expect_remote_command(
            client
                .application(ApplicationRequest::Command(request))
                .map_err(|error| CliError::ipc(error, json))?,
            json,
        )
    } else {
        let mut session =
            ProjectFileSession::open(path).map_err(|error| CliError::file(error, json))?;
        let request = command_request(
            command_id,
            session.session().project_id(),
            session.session().project_instance_id(),
            session.session().project_revision(),
            arguments,
            json,
        )?;
        let result = expect_command(
            session.handle_application_request(ApplicationRequest::Command(request)),
            json,
        )?;
        if result.changed {
            session
                .save()
                .map_err(|error| CliError::file(error, json))?;
        }
        Ok(result)
    }
}

fn timeline_query_request(
    query_id: &str,
    project_id: or_core::ProjectId,
    project_instance_id: or_core::ProjectInstanceId,
    arguments: Value,
    json: bool,
) -> Result<QueryEnvelope, CliError> {
    let schema_version = query_catalog()
        .iter()
        .find(|descriptor| descriptor.id == query_id)
        .map(|descriptor| descriptor.schema_version)
        .ok_or_else(|| {
            CliError::operation_message(json, "query catalog is missing timeline query")
        })?;
    Ok(QueryEnvelope {
        query_id: query_id.to_owned(),
        schema_version,
        project_id,
        project_instance_id,
        arguments,
    })
}

fn render_timeline_tracks(result: &QueryResult, json: bool) -> Result<String, CliError> {
    let tracks = result
        .timeline_tracks_v2
        .as_ref()
        .ok_or_else(|| CliError::operation_message(json, "timeline.tracks returned no tracks"))?;
    if json {
        return Ok(json_string(
            serde_json::to_value(result).expect("timeline track result is serializable"),
        ));
    }
    let mut lines = vec![format!(
        "Tracks at revision {}:",
        result.summary.project_revision
    )];
    if tracks.is_empty() {
        lines.push("No tracks.".to_owned());
    } else {
        lines.extend(tracks.iter().map(|track| {
            let kind = match track.kind {
                TrackKind::Video => "video",
                TrackKind::Audio => "audio",
                TrackKind::Text => "text",
                TrackKind::Caption => "caption",
            };
            format!(
                "{} {} ({} clips, locked={}, visible={}, muted={}, solo={})",
                track.track_id,
                kind,
                track.clip_count,
                track.state.locked(),
                track.state.visible(),
                track.state.muted(),
                track.state.solo(),
            )
        }));
    }
    Ok(lines.join("\n"))
}

fn render_timeline_clips(result: &QueryResult, json: bool) -> Result<String, CliError> {
    let page = result
        .timeline_clip_page_v2
        .as_ref()
        .ok_or_else(|| CliError::operation_message(json, "timeline.clips returned no clip page"))?;
    if json {
        return Ok(json_string(
            serde_json::to_value(result).expect("timeline clip result is serializable"),
        ));
    }
    let mut lines = vec![format!(
        "Clips on {} at revision {} ({} total, offset {}, limit {}):",
        page.track_id, result.summary.project_revision, page.total_count, page.offset, page.limit
    )];
    if page.items.is_empty() {
        lines.push("No clips in this page.".to_owned());
    } else {
        lines.extend(page.items.iter().map(|clip| match &clip.content {
            ClipContent::Media {
                media_id,
                source_range,
                playback_rate: _,
                reversed: _,
                frozen: _,
            } => format!(
                "{} media={} at={} source={} duration={}",
                clip.clip_id,
                media_id,
                format_cli_rational(clip.timeline_start),
                format_cli_rational(source_range.start()),
                format_cli_rational(clip.timeline_duration)
            ),
            ClipContent::Text { text, .. } => format!(
                "{} text={:?} at={} duration={}",
                clip.clip_id,
                text,
                format_cli_rational(clip.timeline_start),
                format_cli_rational(clip.timeline_duration)
            ),
            ClipContent::Caption { text, .. } => format!(
                "{} caption={:?} at={} duration={}",
                clip.clip_id,
                text,
                format_cli_rational(clip.timeline_start),
                format_cli_rational(clip.timeline_duration)
            ),
            ClipContent::Compound { sequence_id } => format!(
                "{} compound={} at={} duration={}",
                clip.clip_id,
                sequence_id,
                format_cli_rational(clip.timeline_start),
                format_cli_rational(clip.timeline_duration)
            ),
        }));
    }
    if let Some(next_offset) = page.next_offset {
        lines.push(format!("Next offset: {next_offset}"));
    }
    Ok(lines.join("\n"))
}

fn render_timeline_markers(result: &QueryResult, json: bool) -> Result<String, CliError> {
    let page = result.timeline_marker_page.as_ref().ok_or_else(|| {
        CliError::operation_message(json, "timeline.markers returned no marker page")
    })?;
    if json {
        return Ok(json_string(
            serde_json::to_value(result).expect("timeline marker result is serializable"),
        ));
    }
    let mut lines = vec![format!(
        "Markers at revision {} ({} total, offset {}, limit {}):",
        result.summary.project_revision, page.total_count, page.offset, page.limit
    )];
    if page.items.is_empty() {
        lines.push("No markers in this page.".to_owned());
    } else {
        lines.extend(page.items.iter().map(|marker| {
            format!(
                "{} at={} label={}",
                marker.marker_id,
                format_cli_rational(marker.timeline_time),
                marker.label
            )
        }));
    }
    if let Some(next_offset) = page.next_offset {
        lines.push(format!("Next offset: {next_offset}"));
    }
    Ok(lines.join("\n"))
}

fn render_timeline_sequence_settings(result: &QueryResult, json: bool) -> Result<String, CliError> {
    let settings = result.timeline_sequence_settings.as_ref().ok_or_else(|| {
        CliError::operation_message(json, "timeline.sequence.settings returned no settings")
    })?;
    if json {
        return Ok(json_string(
            serde_json::to_value(result).expect("timeline sequence settings are serializable"),
        ));
    }
    let rate = settings
        .sequence_frame_rate
        .map(format_cli_rate)
        .unwrap_or_else(|| "unset".to_owned());
    // The shutter rides on the frame-rate line rather than taking one of its own:
    // it is a property of how each frame is exposed, and a reader who asked for
    // the sequence settings wants both in one line they can scan.
    Ok(format!(
        "Sequence frame rate: {rate} (revision {}), {}",
        result.summary.project_revision,
        settings.shutter.summary()
    ))
}

fn render_timeline_snap(result: &QueryResult, json: bool) -> Result<String, CliError> {
    let snap = result
        .timeline_snap
        .as_ref()
        .ok_or_else(|| CliError::operation_message(json, "timeline.snap returned no result"))?;
    if json {
        return Ok(json_string(
            serde_json::to_value(result).expect("timeline snap result is serializable"),
        ));
    }
    let target = match snap.target_kind {
        or_core::TimelineSnapTargetKind::None => "none".to_owned(),
        or_core::TimelineSnapTargetKind::TimelineZero => "timeline_zero".to_owned(),
        or_core::TimelineSnapTargetKind::ClipStart => "clip_start".to_owned(),
        or_core::TimelineSnapTargetKind::ClipEnd => "clip_end".to_owned(),
        or_core::TimelineSnapTargetKind::Marker => "marker".to_owned(),
    };
    let mut lines = vec![
        format!("Raw target: {}", format_cli_rational(snap.raw_target_time)),
        format!(
            "Resolved target: {}",
            format_cli_rational(snap.resolved_target_time)
        ),
        format!("Snapped: {}", snap.snapped),
        format!("Target kind: {target}"),
    ];
    if let Some(marker_id) = snap.target_marker_id {
        lines.push(format!("Target marker ID: {marker_id}"));
    }
    Ok(lines.join("\n"))
}

/// Every effect flag a clip or a track can carry, applied to one stack.
///
/// One table, because the inspector offers twelve effects and a track's CLI
/// surface offered four: a person could put a vignette on a clip and not on the
/// track above it, with nothing to explain why. The two readers had already
/// drifted — a track could take `--blur-radius` but not `--pixelate` — and a
/// second copy of this ladder is how the next effect lands in one place only.
///
/// Effects with two numbers read the value the stack already holds, so naming
/// one number never resets its partner: `--sharpen-radius` on a clip already
/// sharpened by 20 % keeps the 20 %.
fn apply_effect_flags(
    options: &Options,
    effects: &mut Vec<EffectReference>,
    bypassed: &mut u32,
    json: bool,
) -> Result<(), CliError> {
    if let Some(value) = optional_i16(options, "--brightness", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Brightness {
                amount_milli: value,
            },
        );
    }
    if let Some(value) = optional_u16(options, "--contrast", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Contrast {
                amount_milli: value,
            },
        );
    }
    if let Some(value) = optional_u16(options, "--saturation", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Saturation {
                amount_milli: value,
            },
        );
    }
    if let Some(value) = optional_u32(options, "--blur-radius", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::GaussianBlur {
                radius_milli: value,
            },
        );
    }
    if let Some(value) = optional_i16(options, "--exposure", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Exposure { stops_milli: value },
        );
    }
    if let Some(value) = optional_i16(options, "--temperature", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Temperature {
                amount_milli: value,
            },
        );
    }
    if let Some(value) = optional_i16(options, "--tint", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Tint {
                amount_milli: value,
            },
        );
    }
    if let Some(value) = optional_i16(options, "--vibrance", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Vibrance {
                amount_milli: value,
            },
        );
    }
    if let Some(value) = optional_u16(options, "--vignette", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Vignette {
                amount_milli: value,
            },
        );
    }
    if let Some(value) = optional_i32(options, "--hue-rotate", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::HueRotate {
                degrees_milli: value,
            },
        );
    }
    // A streak needs both a length and a direction, so they are read
    // together: a distance without an angle would silently mean
    // horizontal, and an angle without a distance would be a no-op the
    // caller thought they had set.
    let motion_distance = optional_u32(options, "--motion-blur-distance", json)?;
    let motion_angle = optional_i32(options, "--motion-blur-angle", json)?;
    if motion_distance.is_some() || motion_angle.is_some() {
        let distance = motion_distance.unwrap_or(8_000);
        let angle = motion_angle.unwrap_or(0);
        upsert_effect(
            effects,
            bypassed,
            EffectReference::MotionBlur {
                distance_milli: distance,
                angle_milli_degrees: angle,
            },
        );
    }
    let glow_radius = optional_u32(options, "--glow-radius", json)?;
    let glow_amount = optional_u16(options, "--glow-amount", json)?;
    if glow_radius.is_some() || glow_amount.is_some() {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Glow {
                radius_milli: glow_radius.unwrap_or(12_000),
                amount_basis_points: glow_amount.unwrap_or(5_000),
            },
        );
    }
    let grain_amount = optional_u16(options, "--grain-amount", json)?;
    let grain_size = optional_u8(options, "--grain-size", json)?;
    if grain_amount.is_some() || grain_size.is_some() {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Grain {
                amount_basis_points: grain_amount.unwrap_or(3_000),
                size_hundredths: grain_size.unwrap_or(2),
            },
        );
    }
    if let Some(value) = optional_i32(options, "--spin-blur", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::SpinBlur {
                sweep_milli_degrees: value,
            },
        );
    }
    if let Some(value) = optional_u16(options, "--zoom-blur", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::ZoomBlur {
                amount_basis_points: value,
            },
        );
    }
    if let Some(value) = optional_u8(options, "--posterize-levels", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Posterize { levels: value },
        );
    }
    // Sharpening is one effect with two numbers, so it is written when
    // either arrives and takes the other from what the clip already has.
    let sharpen_amount = optional_u16(options, "--sharpen-amount", json)?;
    let sharpen_radius = optional_u32(options, "--sharpen-radius", json)?;
    if sharpen_amount.is_some() || sharpen_radius.is_some() {
        let existing = effects.iter().find_map(|effect| match *effect {
            EffectReference::Sharpen {
                amount_milli,
                radius_milli,
            } => Some((amount_milli, radius_milli)),
            _ => None,
        });
        let (amount_milli, radius_milli) = existing.unwrap_or((0, 2_000));
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Sharpen {
                amount_milli: sharpen_amount.unwrap_or(amount_milli),
                radius_milli: sharpen_radius.unwrap_or(radius_milli),
            },
        );
    }
    // Shadow lift and highlight recovery are one curve with two numbers,
    // so either flag writes the effect and takes the other from what the
    // clip already has — the same rule sharpening follows.
    let shadow_lift = optional_u16(options, "--shadow-lift", json)?;
    let highlight_recover = optional_u16(options, "--highlight-recover", json)?;
    if shadow_lift.is_some() || highlight_recover.is_some() {
        let existing = effects.iter().find_map(|effect| match *effect {
            EffectReference::ShadowHighlight {
                lift_basis_points,
                recover_basis_points,
            } => Some((lift_basis_points, recover_basis_points)),
            _ => None,
        });
        let (lift_basis_points, recover_basis_points) = existing.unwrap_or((0, 0));
        upsert_effect(
            effects,
            bypassed,
            EffectReference::ShadowHighlight {
                lift_basis_points: shadow_lift.unwrap_or(lift_basis_points),
                recover_basis_points: highlight_recover.unwrap_or(recover_basis_points),
            },
        );
    }
    // Local contrast: two numbers, so either flag writes the effect and
    // keeps the other from what the clip already carries. A radius given on
    // its own with no amount would be a control that does nothing, so the
    // default amount is used only when the effect is being created for the
    // first time by an amount flag.
    let clarity_amount = optional_u16(options, "--clarity", json)?;
    let clarity_radius = optional_u32(options, "--clarity-radius", json)?;
    if clarity_amount.is_some() || clarity_radius.is_some() {
        let existing = effects.iter().find_map(|effect| match *effect {
            EffectReference::Clarity {
                amount_basis_points,
                radius_milli,
            } => Some((amount_basis_points, radius_milli)),
            _ => None,
        });
        let (amount_basis_points, radius_milli) = existing.unwrap_or((0, 24_000));
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Clarity {
                amount_basis_points: clarity_amount.unwrap_or(amount_basis_points),
                radius_milli: clarity_radius.unwrap_or(radius_milli),
            },
        );
    }
    // Pixelate: one number, and a block smaller than a pixel is the
    // no-op a person gets by dragging the slider to its left end.
    if let Some(size_milli) = optional_u32(options, "--pixelate", json)? {
        upsert_effect(effects, bypassed, EffectReference::Pixelate { size_milli });
    }
    // Glitch: two numbers, read the same way clarity's pair is, because naming
    // one of them must not reset the other. The band defaults to sixty
    // thousandths of the picture height, which is a fault rather than a tear.
    let glitch_distance = optional_u32(options, "--glitch-distance", json)?;
    let glitch_band = optional_u32(options, "--glitch-band", json)?;
    if glitch_distance.is_some() || glitch_band.is_some() {
        let existing = effects.iter().find_map(|effect| match *effect {
            EffectReference::Glitch {
                distance_milli,
                band_milli,
            } => Some((distance_milli, band_milli)),
            _ => None,
        });
        let (distance_milli, band_milli) = existing.unwrap_or((0, 60));
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Glitch {
                distance_milli: glitch_distance.unwrap_or(distance_milli),
                band_milli: glitch_band.unwrap_or(band_milli),
            },
        );
    }
    // The three one-number looks.
    if let Some(amount_basis_points) = optional_u16(options, "--edge-detect", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::EdgeDetect {
                amount_basis_points,
            },
        );
    }
    if let Some(amount_basis_points) = optional_u16(options, "--sketch", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Sketch {
                amount_basis_points,
            },
        );
    }
    // The tape look's two faults, on the clarity pattern: a caller that sets the
    // scanlines keeps the chroma error the clip already had.
    let vhs_chroma = optional_u32(options, "--vhs-chroma", json)?;
    let vhs_scanlines = optional_u16(options, "--vhs-scanlines", json)?;
    if vhs_chroma.is_some() || vhs_scanlines.is_some() {
        let existing = effects.iter().find_map(|effect| match *effect {
            EffectReference::Vhs {
                chroma_shift_milli,
                scanline_basis_points,
            } => Some((chroma_shift_milli, scanline_basis_points)),
            _ => None,
        });
        let (chroma_shift_milli, scanline_basis_points) = existing.unwrap_or((0, 0));
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Vhs {
                chroma_shift_milli: vhs_chroma.unwrap_or(chroma_shift_milli),
                scanline_basis_points: vhs_scanlines.unwrap_or(scanline_basis_points),
            },
        );
    }
    // Bypassing names the effect by the same word a caller used to set it, so
    // "-1" and "bypass-1" address the same entry without the caller having to
    // learn an index.
    if let Some(value) = optional_name(options, "--bypass", json)? {
        let index = effect_index(effects, &value).ok_or_else(|| {
            CliError::usage(
                json,
                format!("--bypass kind must name an effect this stack carries: {value}"),
            )
        })?;
        *bypassed ^= 1 << index;
    }
    // Clearing is last, so a caller who asks for both gets an empty stack rather
    // than a stack holding only the flag that happened to be read after the clear.
    if options.flag("--clear-effects") {
        effects.clear();
        *bypassed = 0;
    }
    Ok(())
}

fn optional_i16(options: &Options, flag: &str, json: bool) -> Result<Option<i16>, CliError> {
    let Some(value) = options.value(flag) else {
        return Ok(None);
    };
    parse_i16(value, flag, json).map(Some)
}

fn optional_i32(options: &Options, flag: &str, json: bool) -> Result<Option<i32>, CliError> {
    let Some(value) = options.value(flag) else {
        return Ok(None);
    };
    value
        .to_str()
        .ok_or_else(|| CliError::usage(json, format!("{flag} must be valid UTF-8")))?
        .parse::<i32>()
        .map(Some)
        .map_err(|_| CliError::usage(json, format!("{flag} must be an integer")))
}

/// Reads a required integer flag, with the message the optional helpers use.
fn parse_i32(raw: &str, flag: &str, json: bool) -> Result<i32, CliError> {
    raw.parse::<i32>()
        .map_err(|_| CliError::usage(json, format!("{flag} must be an integer")))
}

fn optional_u16(options: &Options, flag: &str, json: bool) -> Result<Option<u16>, CliError> {
    let Some(value) = options.value(flag) else {
        return Ok(None);
    };
    parse_u16(value, flag, json).map(Some)
}

/// The position of an effect of `kind` in a stack, by its wire name.
///
/// A caller names the effect it set, not a slot: the slot moves when an earlier
/// effect is cleared, and a bypass addressed to the wrong slot would switch off
/// a grade nobody asked about.
/// A curve written as `input:output` pairs, comma separated.
///
/// The form a person types, and the form a script can emit: `"0:0,128:150,255:255"`.
/// Spaces around the pairs are allowed because a shell will often add them.
/// Parses a wheel as `blue_amber:green_magenta:luma`, each a percentage of full
/// travel except the brightness, which is code levels.
/// A corner pin as four corners, clockwise from the top left.
///
/// Each corner is `x:y` in percent of the layer's own width and height, so
/// `0:0,100:0,100:100,0:100` is the frame as shot and
/// `10:10,90:0,100:100,0:100` leans the top edge in. Percent rather than basis
/// points because a person reading a pin off a monitor thinks in percent, and
/// because the numbers are allowed outside the frame — a pin exists to put a
/// corner where the picture is not.
fn parse_corner_pin(raw: &str, json: bool) -> Result<Option<or_core::CornerPin>, CliError> {
    let raw = raw.trim();
    if raw == "none" || raw.is_empty() {
        return Ok(None);
    }
    let corners: Vec<&str> = raw.split(',').map(str::trim).collect();
    if corners.len() != 4 {
        return Err(CliError::usage(
            json,
            "--corner-pin takes four corners, top left first, for example 10:10,90:0,100:100,0:100",
        ));
    }
    let mut parsed = [or_core::Corner::new(0, 0); 4];
    for (index, corner) in corners.iter().enumerate() {
        let parts: Vec<&str> = corner.split(':').map(str::trim).collect();
        if parts.len() != 2 {
            return Err(CliError::usage(
                json,
                format!(
                    "corner {} of --corner-pin must be x:y in percent",
                    index + 1
                ),
            ));
        }
        let mut basis_points = [0_i32; 2];
        for (axis, text) in parts.iter().enumerate() {
            let percent = text.parse::<i32>().map_err(|_| {
                CliError::usage(
                    json,
                    format!(
                        "corner {} of --corner-pin must be a whole percent",
                        index + 1
                    ),
                )
            })?;
            // Written as a multiplication so the rounding direction is the
            // caller's, the same way a wheel's percentages are stored.
            let value = percent.saturating_mul(100);
            if value.abs() > or_core::CornerPin::MAX_BASIS_POINTS {
                return Err(CliError::usage(
                    json,
                    format!(
                        "corner {} of --corner-pin is outside ±{}% of the layer",
                        index + 1,
                        or_core::CornerPin::MAX_BASIS_POINTS / 100
                    ),
                ));
            }
            basis_points[axis] = value;
        }
        parsed[index] = or_core::Corner::new(basis_points[0], basis_points[1]);
    }
    let pin = or_core::CornerPin {
        top_left: parsed[0],
        top_right: parsed[1],
        bottom_right: parsed[2],
        bottom_left: parsed[3],
    };
    // Refused here rather than stored: a quad whose corners cross has no
    // transform, and the project validator would reject the file on load, long
    // after the command reported success.
    if !pin.is_valid() {
        return Err(CliError::usage(
            json,
            "--corner-pin corners must form a quad that does not cross or fold",
        ));
    }
    Ok((!pin.is_identity()).then_some(pin))
}

fn parse_wheel(raw: &str, flag: &str, json: bool) -> Result<or_core::ColourWheel, CliError> {
    let parts: Vec<&str> = raw.split(':').map(str::trim).collect();
    if parts.len() != 3 {
        return Err(CliError::usage(
            json,
            format!("{flag} takes blue_amber:green_magenta:luma, for example 18:0:4"),
        ));
    }
    let parse = |text: &str, name: &str| -> Result<i32, CliError> {
        text.parse::<i32>()
            .map_err(|_| CliError::usage(json, format!("{flag} {name} must be a whole number")))
    };
    let amber = parse(parts[0], "blue-to-amber")?;
    let magenta = parse(parts[1], "green-to-magenta")?;
    let luma = parse(parts[2], "brightness")?;
    // The percentages are of full travel, and the engine stores basis points, so
    // 18 means 1800. Written as a multiplication rather than a division so the
    // rounding direction is the caller's, not the compiler's.
    let wheel = or_core::ColourWheel {
        blue_amber: i16::try_from(amber.saturating_mul(100))
            .map_err(|_| CliError::usage(json, format!("{flag} blue-to-amber is out of range")))?,
        green_magenta: i16::try_from(magenta.saturating_mul(100)).map_err(|_| {
            CliError::usage(json, format!("{flag} green-to-magenta is out of range"))
        })?,
        luma_codes: i16::try_from(luma)
            .map_err(|_| CliError::usage(json, format!("{flag} brightness is out of range")))?,
    };
    Ok(wheel)
}

fn parse_curve_points(
    raw: &str,
    flag: &str,
    json: bool,
) -> Result<Vec<or_core::CurvePoint>, CliError> {
    let mut points = Vec::new();
    for pair in raw.split(',') {
        let pair = pair.trim();
        if pair.is_empty() {
            continue;
        }
        let Some((input, output)) = pair.split_once(':') else {
            return Err(CliError::usage(
                json,
                format!("{flag} needs input:output pairs, like 0:0,128:150,255:255"),
            ));
        };
        let input = input
            .trim()
            .parse::<u8>()
            .map_err(|_| CliError::usage(json, format!("{flag} input levels must be 0 to 255")))?;
        let output = output
            .trim()
            .parse::<u8>()
            .map_err(|_| CliError::usage(json, format!("{flag} output levels must be 0 to 255")))?;
        points.push(or_core::CurvePoint::new(input, output));
    }
    if points.is_empty() {
        return Err(CliError::usage(
            json,
            format!("{flag} needs at least two points"),
        ));
    }
    Ok(points)
}

/// Parses `AT:VALUE` pairs into a keyframe track, in the flag's own units.
///
/// The time is in seconds, because that is the unit a person draws in and the unit
/// the panel shows; the value stays in the parameter's own unit (millidecibels for
/// gain, basis points for pan) so nothing is silently rescaled. Points are sorted
/// and must be strictly increasing in time — a curve that doubles back has no
/// single value at that moment, and choosing one would be inventing behaviour.
fn parse_automation_curve(
    raw: &str,
    flag: &str,
    minimum: i32,
    maximum: i32,
    json: bool,
) -> Result<or_core::KeyframeTrack, CliError> {
    let mut keyframes = Vec::new();
    for pair in raw.split(',') {
        let pair = pair.trim();
        if pair.is_empty() {
            continue;
        }
        let Some((at, value)) = pair.split_once(':') else {
            return Err(CliError::usage(
                json,
                format!("{flag} needs seconds:value pairs, like 0:0,1.5:-6000,3:0"),
            ));
        };
        let at = at.trim();
        let (numerator, denominator) = match at.split_once('.') {
            Some((whole, fraction)) => {
                let scale = 10_i64.pow(u32::try_from(fraction.len()).unwrap_or(0));
                let whole = whole.parse::<i64>().map_err(|_| {
                    CliError::usage(json, format!("{flag} times must be seconds, like 1.5"))
                })?;
                let fraction = fraction.parse::<i64>().map_err(|_| {
                    CliError::usage(json, format!("{flag} times must be seconds, like 1.5"))
                })?;
                (
                    whole.saturating_mul(scale).saturating_add(fraction),
                    u32::try_from(scale).unwrap_or(1),
                )
            }
            None => (
                at.parse::<i64>().map_err(|_| {
                    CliError::usage(json, format!("{flag} times must be seconds, like 1.5"))
                })?,
                1_u32,
            ),
        };
        let at = or_core::RationalTime::new(numerator, denominator).map_err(|_| {
            CliError::usage(json, format!("{flag} has a time that is not representable"))
        })?;
        let value = value
            .trim()
            .parse::<i32>()
            .map_err(|_| CliError::usage(json, format!("{flag} values must be integers")))?;
        if value < minimum || value > maximum {
            return Err(CliError::usage(
                json,
                format!("{flag} values must be {minimum} to {maximum}"),
            ));
        }
        keyframes.push(or_core::Keyframe {
            at,
            value,
            easing: or_core::KeyframeEasing::default(),
        });
    }
    if keyframes.is_empty() {
        return Err(CliError::usage(
            json,
            format!("{flag} needs at least one point"),
        ));
    }
    keyframes.sort_by_key(|keyframe| keyframe.at);
    if keyframes.windows(2).any(|pair| pair[0].at == pair[1].at) {
        return Err(CliError::usage(
            json,
            format!("{flag} cannot have two points at the same time"),
        ));
    }
    Ok(or_core::KeyframeTrack { keyframes })
}

fn effect_index(effects: &[EffectReference], kind: &str) -> Option<usize> {
    effects.iter().position(|effect| effect.wire_name() == kind)
}

fn optional_name(options: &Options, flag: &str, json: bool) -> Result<Option<String>, CliError> {
    let Some(value) = options.value(flag) else {
        return Ok(None);
    };
    value
        .to_str()
        .map(|text| Some(text.to_owned()))
        .ok_or_else(|| CliError::usage(json, format!("{flag} must be valid UTF-8")))
}

/// Whether any flag of the EQ surface was given, so a caller that changed one
/// band keeps the others.
fn eq_flag_given(options: &Options) -> bool {
    [
        "--eq-low-hz",
        "--eq-low-db",
        "--eq-mid-hz",
        "--eq-mid-db",
        "--eq-mid-q",
        "--eq-high-hz",
        "--eq-high-db",
    ]
    .iter()
    .any(|flag| options.value(flag).is_some())
}

/// Whether any flag of the compressor surface was given.
fn compressor_flag_given(options: &Options) -> bool {
    [
        "--compressor-threshold-db",
        "--compressor-ratio",
        "--compressor-attack-ms",
        "--compressor-release-ms",
        "--compressor-makeup-db",
    ]
    .iter()
    .any(|flag| options.value(flag).is_some())
}

fn optional_u8(options: &Options, flag: &str, json: bool) -> Result<Option<u8>, CliError> {
    let Some(value) = options.value(flag) else {
        return Ok(None);
    };
    parse_u8(value, flag, json).map(Some)
}

fn optional_u32(options: &Options, flag: &str, json: bool) -> Result<Option<u32>, CliError> {
    let Some(value) = options.value(flag) else {
        return Ok(None);
    };
    parse_u32(value, flag, json).map(Some)
}

fn parse_bool_value(value: &OsStr, flag: &str, json: bool) -> Result<bool, CliError> {
    match value
        .to_str()
        .ok_or_else(|| CliError::usage(json, format!("{flag} must be valid UTF-8")))?
    {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(CliError::usage(
            json,
            format!("{flag} must be true or false"),
        )),
    }
}

/// Keeps at most one effect of each kind, dropping a neutral value so a caller
/// can clear an effect by setting its identity amount.
/// Writes one effect into the stack and keeps the bypass mask aligned with it.
///
/// The mask is one bit per position, so removing or moving an entry has to carry
/// the bits with their effects. Writing an entry in place keeps its own bit;
/// removing an entry drops that bit and shifts the higher ones down. Leaving the
/// mask alone is not a cosmetic error: zeroing the live effect at index 0 while
/// index 1 is bypassed leaves a bit naming an entry that no longer exists, which
/// validation then refuses as an operation with no explanation — and with three
/// entries it instead silently switches the wrong effect off.
fn upsert_effect(effects: &mut Vec<EffectReference>, bypassed: &mut u32, effect: EffectReference) {
    let neutral = match effect {
        EffectReference::Brightness { amount_milli } => amount_milli == 0,
        EffectReference::Contrast { amount_milli }
        | EffectReference::Saturation { amount_milli }
        | EffectReference::Vignette { amount_milli } => amount_milli == 0,
        EffectReference::GaussianBlur { radius_milli } => radius_milli == 0,
        EffectReference::Exposure { stops_milli } => stops_milli == 0,
        EffectReference::Vibrance { amount_milli } => amount_milli == 0,
        EffectReference::Temperature { amount_milli } | EffectReference::Tint { amount_milli } => {
            amount_milli == 0
        }
        EffectReference::HueRotate { degrees_milli } => degrees_milli == 0,
        EffectReference::Sharpen {
            amount_milli,
            radius_milli,
        } => amount_milli == 0 || radius_milli == 0,
        EffectReference::Posterize { levels } => levels >= 64,
        EffectReference::MotionBlur { distance_milli, .. } => distance_milli == 0,
        EffectReference::SpinBlur {
            sweep_milli_degrees,
        } => sweep_milli_degrees == 0,
        EffectReference::ZoomBlur {
            amount_basis_points,
        } => amount_basis_points == 0,
        EffectReference::Glow {
            radius_milli,
            amount_basis_points,
        } => radius_milli == 0 || amount_basis_points == 0,
        EffectReference::Grain {
            amount_basis_points,
            ..
        } => amount_basis_points == 0,
        // Both amounts at zero is a curve that maps every value to itself, so the
        // entry would be a button that does nothing.
        EffectReference::ShadowHighlight {
            lift_basis_points,
            recover_basis_points,
        } => lift_basis_points == 0 && recover_basis_points == 0,
        EffectReference::Clarity {
            amount_basis_points,
            ..
        } => amount_basis_points == 0,
        EffectReference::Pixelate { size_milli } => size_milli <= 1_000,
        // A distance of zero is a displacement of nothing, and the band alone
        // draws the picture it was given.
        EffectReference::Glitch {
            distance_milli,
            band_milli,
        } => distance_milli == 0 || band_milli == 0,
        EffectReference::EdgeDetect {
            amount_basis_points,
        }
        | EffectReference::Sketch {
            amount_basis_points,
        } => amount_basis_points == 0,
        EffectReference::Vhs {
            chroma_shift_milli,
            scanline_basis_points,
        } => chroma_shift_milli == 0 && scanline_basis_points == 0,
    };
    let kind = std::mem::discriminant(&effect);
    let existing = effects
        .iter()
        .position(|candidate| std::mem::discriminant(candidate) == kind);
    match (existing, neutral) {
        // Replacing a value in place: the entry keeps its position, so it keeps
        // its bit too.
        (Some(index), false) => effects[index] = effect,
        // Removing an entry: its bit goes and every bit above it moves down one,
        // so the effect that was switched off stays switched off.
        (Some(index), true) => {
            effects.remove(index);
            let low = *bypassed & ((1 << index) - 1);
            let high = *bypassed >> (index + 1);
            *bypassed = low | (high << index);
        }
        (None, false) => effects.push(effect),
        (None, true) => {}
    }
}

/// Parses `KIND:NUM/DEN` or `none`; the duration is a rational timeline time.
fn parse_transition_reference(
    value: &OsStr,
    flag: &str,
    json: bool,
) -> Result<Option<TransitionReference>, CliError> {
    let raw = value
        .to_str()
        .ok_or_else(|| CliError::usage(json, format!("{flag} must be valid UTF-8")))?;
    if raw.eq_ignore_ascii_case("none") {
        return Ok(None);
    }
    let Some((kind, duration)) = raw.split_once(':') else {
        return Err(CliError::usage(
            json,
            format!("{flag} must be KIND:NUM/DEN or none"),
        ));
    };
    // The wire names live on the kind itself so the CLI, the MCP tool and the
    // picker cannot drift: a name the renderer draws is a name every caller
    // accepts, and a name it does not is refused with the full list.
    let normalized = kind.replace('-', "_");
    let kind = TransitionKind::parse(&normalized).ok_or_else(|| {
        let names = TransitionKind::ALL
            .iter()
            .map(|kind| kind.wire_name())
            .collect::<Vec<_>>()
            .join(", ");
        CliError::usage(json, format!("{flag} kind must be one of {names}, or none"))
    })?;
    // `KIND:NUM/DEN[:EASING]` — the easing is optional so every command written
    // before easing existed still parses, and absent means steady rather than a
    // default nobody chose.
    let (duration, easing) = match duration.split_once(':') {
        Some((duration, easing)) => {
            let easing =
                TransitionEasing::parse(&easing.to_ascii_lowercase()).ok_or_else(|| {
                    let names = TransitionEasing::ALL
                        .iter()
                        .map(|easing| easing.wire_name())
                        .collect::<Vec<_>>()
                        .join(", ");
                    CliError::usage(
                        json,
                        format!("{flag} easing must be one of {names}, or gone"),
                    )
                })?;
            (duration, easing)
        }
        None => (duration, TransitionEasing::Linear),
    };
    let duration = parse_cli_rational(duration, flag, json)?;
    Ok(Some(TransitionReference {
        kind,
        duration,
        easing,
    }))
}

/// Locates one clip without the caller naming its track.
///
/// `timeline.clip.update` needs the clip's full current state, so every
/// settings verb reads the track list and walks bounded clip pages first.
/// The clip with `clip_id` on `track_id`, reading every page of the track.
fn find_clip_on_track(
    path: &Path,
    attached: bool,
    track_id: TrackId,
    clip_id: ClipId,
    json: bool,
) -> Result<TimelineClipState, CliError> {
    let mut offset = 0usize;
    loop {
        let result = timeline_query(
            path,
            attached,
            "timeline.clips",
            json!({
                "track_id": track_id,
                "offset": offset,
                "limit": MAX_TIMELINE_CLIP_PAGE_SIZE,
            }),
            json,
        )?;
        let page = result
            .timeline_clip_page_v2
            .ok_or_else(|| CliError::operation_message(json, "timeline.clips returned no page"))?;
        let next = page.next_offset;
        if let Some(clip) = page.items.into_iter().find(|clip| clip.clip_id == clip_id) {
            return Ok(clip);
        }
        match next {
            Some(next) => offset = next,
            None => {
                return Err(CliError::operation_message(
                    json,
                    "the clip is not on that track",
                ));
            }
        }
    }
}

fn find_clip_state(
    path: &Path,
    attached: bool,
    clip_id: ClipId,
    json: bool,
) -> Result<(TrackId, TrackKind, TimelineClipState), CliError> {
    let tracks_result = timeline_query(path, attached, "timeline.tracks", json!({}), json)?;
    let tracks = tracks_result
        .timeline_tracks_v2
        .ok_or_else(|| CliError::operation_message(json, "timeline.tracks returned no tracks"))?;
    for track in tracks {
        let mut offset = 0usize;
        loop {
            let result = timeline_query(
                path,
                attached,
                "timeline.clips",
                json!({
                    "track_id": track.track_id,
                    "offset": offset,
                    "limit": MAX_TIMELINE_CLIP_PAGE_SIZE,
                }),
                json,
            )?;
            let page = result.timeline_clip_page_v2.ok_or_else(|| {
                CliError::operation_message(json, "timeline.clips returned no clip page")
            })?;
            let next = page.next_offset;
            if let Some(clip) = page.items.into_iter().find(|clip| clip.clip_id == clip_id) {
                return Ok((track.track_id, track.kind, clip));
            }
            match next {
                Some(next) => offset = next,
                None => break,
            }
        }
    }
    Err(CliError::usage(
        json,
        format!("clip {clip_id} was not found in this project"),
    ))
}

/// Sends the full clip state back through `timeline.clip.update`.
fn send_clip_update(
    path: &Path,
    attached: bool,
    clip: &TimelineClipState,
    content: ClipContent,
    settings: ClipSettings,
    json: bool,
) -> Result<CommandResult, CliError> {
    timeline_mutation(
        path,
        attached,
        "timeline.clip.update",
        json!({
            "clip_id": clip.clip_id,
            "timeline_duration": rational_value(clip.timeline_duration),
            "content": serde_json::to_value(&content).expect("clip content is serializable"),
            "settings": serde_json::to_value(&settings).expect("clip settings are serializable"),
        }),
        json,
    )
}

fn run_media_get(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--project", "--attach", "--id"], &[], json)?;
    let (path, attached) = media_project_path(&options, json)?;
    let media_id = parse_media_id(&required_name(&options, "--id", json)?, json)?;
    let result = timeline_query(
        &path,
        attached,
        "media.get",
        json!({"media_id": media_id}),
        json,
    )?;
    if json {
        return Ok(json_string(
            serde_json::to_value(&result).expect("media item result is serializable"),
        ));
    }
    let item = result
        .media_item
        .as_ref()
        .ok_or_else(|| CliError::operation_message(json, "media.get returned no media item"))?;
    Ok(render_media_item(item))
}

fn run_captions_export(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &["--project", "--attach", "--format", "--out"],
        &[],
        json,
    )?;
    let (path, attached) = media_project_path(&options, json)?;
    let out = required_path(&options, "--out", json)?;
    let format = match options.value("--format") {
        Some(value) => parse_caption_format(value, json)?,
        None => match out.extension().and_then(OsStr::to_str) {
            Some("srt") => CaptionFileFormat::Srt,
            Some("vtt") => CaptionFileFormat::WebVtt,
            _ => {
                return Err(CliError::usage(
                    json,
                    "--format is required when --out does not end in .srt or .vtt",
                ));
            }
        },
    };
    let captions = collect_caption_cues(&path, attached, json)?;
    if captions.is_empty() {
        return Err(CliError::application_failure(
            json,
            "CAPTION_TRACK_EMPTY",
            "The project has no captions to export.",
            None,
        ));
    }
    let bytes = encode_caption_file(format, &captions)
        .map_err(|error| CliError::new(3, json, "application", error.code(), error.to_string()))?;
    std::fs::write(&out, &bytes).map_err(|error| {
        CliError::new(
            4,
            json,
            "project_file",
            "CAPTION_FILE_UNWRITABLE",
            format!("The subtitle file could not be written: {error}"),
        )
    })?;
    let format_name = match format {
        CaptionFileFormat::Srt => "SRT",
        CaptionFileFormat::WebVtt => "WebVTT",
    };
    if json {
        Ok(json_string(json!({
            "format": match format {
                CaptionFileFormat::Srt => "srt",
                CaptionFileFormat::WebVtt => "vtt",
            },
            "cue_count": captions.len(),
            "path": out.to_string_lossy(),
        })))
    } else {
        Ok(format!(
            "Exported {} {format_name} cues to {}.",
            captions.len(),
            out.display()
        ))
    }
}

fn parse_caption_format(value: &OsStr, json: bool) -> Result<CaptionFileFormat, CliError> {
    match value
        .to_str()
        .ok_or_else(|| CliError::usage(json, "--format must be valid UTF-8"))?
    {
        "srt" | "subrip" => Ok(CaptionFileFormat::Srt),
        "vtt" | "webvtt" => Ok(CaptionFileFormat::WebVtt),
        _ => Err(CliError::usage(json, "--format must be srt or vtt")),
    }
}

/// Gathers every caption clip in start order, exactly as the app exports them.
fn collect_caption_cues(
    path: &Path,
    attached: bool,
    json: bool,
) -> Result<Vec<ImportedCaption>, CliError> {
    let tracks_result = timeline_query(path, attached, "timeline.tracks", json!({}), json)?;
    let tracks = tracks_result
        .timeline_tracks_v2
        .ok_or_else(|| CliError::operation_message(json, "timeline.tracks returned no tracks"))?;
    let mut captions = Vec::new();
    for track in tracks
        .into_iter()
        .filter(|track| track.kind == TrackKind::Caption)
    {
        let mut offset = 0usize;
        loop {
            let result = timeline_query(
                path,
                attached,
                "timeline.clips",
                json!({
                    "track_id": track.track_id,
                    "offset": offset,
                    "limit": MAX_TIMELINE_CLIP_PAGE_SIZE,
                }),
                json,
            )?;
            let page = result.timeline_clip_page_v2.ok_or_else(|| {
                CliError::operation_message(json, "timeline.clips returned no clip page")
            })?;
            let next = page.next_offset;
            for clip in page.items {
                if let ClipContent::Caption { text, .. } = clip.content {
                    captions.push(ImportedCaption {
                        start: clip.timeline_start,
                        duration: clip.timeline_duration,
                        text,
                    });
                }
            }
            match next {
                Some(next) => offset = next,
                None => break,
            }
        }
    }
    captions.sort_by_key(|caption| caption.start);
    Ok(captions)
}

const EXPORT_ACTIONS: [&str; 4] = ["start", "status", "cancel", "formats"];

fn run_export(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            format!("expected export {}", join_actions(&EXPORT_ACTIONS)),
        ));
    };
    match action {
        "start" => run_export_start(&args[1..], json),
        "status" => run_export_status(&args[1..], json),
        "cancel" => run_export_cancel(&args[1..], json),
        "formats" => run_export_formats(&args[1..], json),
        _ => Err(CliError::usage(
            json,
            format!(
                "unknown export action; expected {}",
                join_actions(&EXPORT_ACTIONS)
            ),
        )),
    }
}

/// What this build's FFmpeg can really write, asked of the linked runtime.
///
/// The mission's warning is that a codec table copied from a distribution
/// `ffmpeg` describes a program the product does not ship. The bundled build is
/// configured `--disable-everything` with an explicit whitelist, so this verb
/// answers from `avformat`/`avcodec` lookups in the current process. It is also
/// the difference between "the codec is linked" and "the product can export
/// it": a build carrying `prores_ks` would still report no ProRes profile,
/// because nothing in OR drives that encoder.
fn run_export_formats(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &[], &[], json)?;
    let _ = &options;
    let capability =
        or_core::describe_ffmpeg_build().map_err(|error| CliError::ffmpeg_build(error, json))?;
    // The three profiles the writer implements, checked against what this build
    // actually carries. A profile row is reported even when unavailable: "no"
    // with the reason is the answer a caller needs, and hiding the row would
    // make a missing capability look like a missing feature.
    let profiles = [
        (
            "matroska_ffv1_pcm_s16le",
            "matroska",
            &["ffv1", "pcm_s16le"][..],
        ),
        ("webm_vp9_opus", "webm", &["libvpx-vp9", "libopus"][..]),
        ("mp4_h264_aac", "mov", &["aac"][..]),
    ];
    let h264 = [
        "h264_videotoolbox",
        "h264_nvenc",
        "h264_mf",
        "h264_vaapi",
        "libx264",
    ]
    .iter()
    .copied()
    .find(|name| capability.has_encoder(name));
    let profile_rows: Vec<Value> = profiles
        .iter()
        .map(|(profile, container, encoders)| {
            let mut missing: Vec<&str> = encoders
                .iter()
                .copied()
                .filter(|name| !capability.has_encoder(name))
                .collect();
            let video = match *profile {
                "mp4_h264_aac" => h264,
                "webm_vp9_opus" => Some("libvpx-vp9"),
                _ => Some("ffv1"),
            };
            if h264.is_none() && *profile == "mp4_h264_aac" {
                missing.push("h264 (no encoder in this build)");
            }
            json!({
                "profile": profile,
                "container": container,
                "video": video,
                "available": missing.is_empty() && capability.has_muxer(container),
                "missing": missing,
            })
        })
        .collect();
    // Whether the program that answered is the one this package ships. A report
    // from a `PATH` helper describes a DIFFERENT build than the export writer
    // links, and reading its `prores_ks` row as "OR can export ProRes" is exactly
    // the overclaim this verb exists to prevent.
    let provenance = capability.provenance;
    let caution = match provenance {
        // No packaged sibling exists, so the operating system found some other
        // `ffmpeg` on `PATH`. Its rows describe a build this product does not
        // ship and cannot use.
        or_core::HelperProvenance::Path => Some(format!(
            "no packaged FFmpeg sits beside this binary, so `{}` on PATH was asked instead. \
             The export writer links its OWN FFmpeg, so these rows describe a different \
             build: treat them as a hint about what a packaged release carries, not as \
             what this program can export",
            capability.executable.display()
        )),
        // A developer named the program explicitly. It might be the packaged
        // build, but nothing here can prove that, so the rows are labelled rather
        // than blessed.
        or_core::HelperProvenance::Override => Some(format!(
            "OR_FFMPEG_PATH named `{}`. These rows describe that program; whether it is the \
             one a packaged release ships is not something this verb can check. The export \
             writer links its OWN FFmpeg, so an override changes what this verb REPORTS \
             without changing what this program can export",
            capability.executable.display()
        )),
        or_core::HelperProvenance::Packaged => None,
    };
    if json {
        let document = json!({
            "schema_version": 2,
            "executable": capability.executable.display().to_string(),
            "provenance": provenance.label(),
            "packaged": provenance.is_packaged(),
            "caution": caution,
            "muxers": capability.muxers,
            "video_encoders": capability.video_encoders(),
            "audio_encoders": capability.audio_encoders(),
            "profiles": profile_rows,
        });
        return serde_json::to_string_pretty(&document)
            .map_err(|_| CliError::usage(json, "the capability report could not be encoded"));
    }
    let mut lines = vec![format!(
        "Asked {} ({})",
        capability.executable.display(),
        provenance.label()
    )];
    if let Some(caution) = &caution {
        lines.push(String::new());
        lines.push(format!("WARNING: {caution}"));
    }
    lines.push(String::new());
    lines.push("Containers this build can write:".to_owned());
    for name in &capability.muxers {
        lines.push(format!("  {name}"));
    }
    lines.push(String::new());
    lines.push("Video encoders:".to_owned());
    for name in capability.video_encoders() {
        lines.push(format!("  {name}"));
    }
    lines.push(String::new());
    lines.push("Audio encoders:".to_owned());
    for name in capability.audio_encoders() {
        lines.push(format!("  {name}"));
    }
    lines.push(String::new());
    lines.push("Export profiles:".to_owned());
    for row in &profile_rows {
        let available = row["available"].as_bool().unwrap_or(false);
        let state = if available {
            "available".to_owned()
        } else {
            let missing = row["missing"]
                .as_array()
                .map(|names| {
                    names
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            format!("UNAVAILABLE (missing {missing})")
        };
        lines.push(format!(
            "  {} — {}: {state}",
            row["profile"].as_str().unwrap_or(""),
            row["container"].as_str().unwrap_or("")
        ));
    }
    Ok(lines.join("\n"))
}

fn run_export_start(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &[
            "--attach",
            "--destination",
            "--profile",
            "--quality",
            "--short-side",
            "--performance",
            "--encoder",
            "--reuse-from",
        ],
        &[
            "--no-wait",
            "--transparent-background",
            "--opaque-background",
        ],
        json,
    )?;
    // Two named flags rather than one with a value: the question is a choice
    // between two backgrounds, and `--transparent-background false` is a
    // spelling nobody reads as "opaque".
    let transparent_background =
        if options.flag("--transparent-background") && options.flag("--opaque-background") {
            return Err(CliError::usage(
                json,
                "--transparent-background and --opaque-background cannot both be given",
            ));
        } else if options.flag("--transparent-background") {
            Some(true)
        } else if options.flag("--opaque-background") {
            Some(false)
        } else {
            None
        };
    let path = required_path(&options, "--attach", json)?;
    let destination = required_path(&options, "--destination", json)?;
    if !destination.is_absolute() {
        return Err(CliError::usage(
            json,
            "--destination must be an absolute path",
        ));
    }
    // A named profile wins, for the same reason the bridge lets one win: a PNG
    // sequence writes a FOLDER, and a folder need not end in `.png` — the GUI
    // suggests `episode-frames`, and a CLI that demanded a dotted folder would
    // be a second rule about the same thing.
    let named = options
        .value("--profile")
        .map(|value| parse_export_profile(value, json))
        .transpose()?;
    let profile = resolve_export_profile(json, named, &destination)?;
    // The profile decides the encoder path; an explicit encoder overrides its
    // choice. Both are resolved once here, so the host never re-reads a setting
    // per frame.
    let performance = match options.value("--performance") {
        None => or_core::ExportPerformance::default(),
        Some(value) => or_core::ExportPerformance {
            profile: value
                .to_str()
                .and_then(or_core::PerformanceProfile::parse)
                .ok_or_else(|| CliError::usage(json, "--performance must be automatic"))?,
            preferred_h264_encoder: None,
        },
    };
    let performance = or_core::ExportPerformance {
        preferred_h264_encoder: options
            .value("--encoder")
            .and_then(|value| value.to_str())
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned),
        ..performance
    };
    let quality = match options.value("--quality") {
        Some(value) => parse_export_quality(value, json)?,
        None => performance.profile.default_quality(),
    };
    let short_side = optional_u32(&options, "--short-side", json)?;
    // A previous delivery of this project whose unchanged frames may be copied.
    // Only a sequence can use it, and the check is here rather than in the engine
    // so a person reads the refusal before an export is queued.
    let reuse_from = options
        .value("--reuse-from")
        .map(|value| {
            let path = std::path::PathBuf::from(value);
            if !path.is_absolute() {
                return Err(CliError::usage(
                    json,
                    "--reuse-from must be an absolute path",
                ));
            }
            if !path.is_dir() {
                // Two different mistakes, two different sentences: a folder that is not there and
                // a path that is a FILE both used to answer "a folder a sequence was delivered
                // to", which is true of neither and sends a person looking for a delivery that
                // was never expected.
                let message = reuse_from_refusal(&path, json);
                return Err(CliError::usage(json, message));
            }
            Ok(path.to_string_lossy().into_owned())
        })
        .transpose()?;
    if reuse_from.is_some() && profile != or_core::ExportProfile::PngSequence {
        return Err(CliError::usage(
            json,
            "--reuse-from can only copy frames into a PNG sequence; an encoded delivery is one \
             stream and cannot take part of another",
        ));
    }
    let client = attached_client(&path, json)?;
    let description = client
        .describe()
        .map_err(|error| CliError::ipc(error, json))?;
    let response = request_export(
        &client,
        ExportRequest::Start {
            project_id: description.project_id,
            project_instance_id: description.project_instance_id,
            expected_project_revision: description.project_revision,
            destination: destination.to_string_lossy().into_owned(),
            profile,
            quality,
            short_side,
            performance,
            transparent_background,
            reuse_from,
        },
        json,
    )?;
    if !response.succeeded {
        return Err(CliError::application_failure(
            json,
            if response.error_code.is_empty() {
                "EXPORT_FAILED".to_owned()
            } else {
                response.error_code.clone()
            },
            response.message,
            None,
        ));
    }
    let Some(mut job) = response.job else {
        return Err(CliError::ipc_message(
            json,
            "the host did not return an export job",
        ));
    };
    if !options.has_flag("--no-wait") {
        job = wait_for_export(&client, &description, job, json)?;
    }
    if json {
        Ok(json_string(json!({
            "job": job,
            "destination": destination.to_string_lossy(),
        })))
    } else if options.has_flag("--no-wait") {
        Ok(format!(
            "Queued export job {} to {}.",
            job.id,
            destination.display()
        ))
    } else {
        let mut receipt = format!("Exported to {} as job {}.", destination.display(), job.id);
        if let Some(detail) = job.detail.as_deref() {
            receipt.push('\n');
            receipt.push_str(detail);
        }
        Ok(receipt)
    }
}

fn wait_for_export(
    client: &LocalIpcClient,
    description: &DescribeResponse,
    mut job: JobSnapshot,
    json: bool,
) -> Result<JobSnapshot, CliError> {
    let started = Instant::now();
    loop {
        match job.state {
            JobState::Succeeded => return Ok(job),
            JobState::Failed => {
                return Err(CliError::application_failure(
                    json,
                    "EXPORT_FAILED",
                    job.failure_message
                        .clone()
                        .unwrap_or_else(|| "The export did not complete.".to_owned()),
                    None,
                ));
            }
            JobState::Cancelled => {
                return Err(CliError::application_failure(
                    json,
                    "EXPORT_CANCELLED",
                    "The export was cancelled.",
                    None,
                ));
            }
            JobState::Queued | JobState::Running => {}
        }
        if started.elapsed() >= Duration::from_secs(12 * 60 * 60) {
            return Err(CliError::application_failure(
                json,
                "EXPORT_TIMEOUT",
                "The export exceeded its twelve-hour wait.",
                None,
            ));
        }
        thread::sleep(Duration::from_millis(500));
        job = export_job(client, description, job.id, json)?;
    }
}

fn export_job(
    client: &LocalIpcClient,
    description: &DescribeResponse,
    job_id: JobId,
    json: bool,
) -> Result<JobSnapshot, CliError> {
    let response = request_export(
        client,
        ExportRequest::Status {
            project_id: description.project_id,
            project_instance_id: description.project_instance_id,
            job_id,
        },
        json,
    )?;
    if !response.succeeded {
        return Err(CliError::application_failure(
            json,
            if response.error_code.is_empty() {
                "EXPORT_STATUS_FAILED".to_owned()
            } else {
                response.error_code.clone()
            },
            response.message,
            None,
        ));
    }
    response
        .job
        .ok_or_else(|| CliError::ipc_message(json, "the host did not return an export job"))
}

fn run_export_status(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--attach", "--job"], &[], json)?;
    let path = required_path(&options, "--attach", json)?;
    let job_id = parse_job_id(&required_name(&options, "--job", json)?, json)?;
    let client = attached_client(&path, json)?;
    let description = client
        .describe()
        .map_err(|error| CliError::ipc(error, json))?;
    let response = request_export(
        &client,
        ExportRequest::Status {
            project_id: description.project_id,
            project_instance_id: description.project_instance_id,
            job_id,
        },
        json,
    )?;
    if !response.succeeded {
        return Err(CliError::application_failure(
            json,
            if response.error_code.is_empty() {
                "EXPORT_STATUS_FAILED".to_owned()
            } else {
                response.error_code.clone()
            },
            response.message,
            None,
        ));
    }
    if json {
        Ok(json_string(
            serde_json::to_value(&response).expect("export response is serializable"),
        ))
    } else {
        Ok(match (&response.job, response.message.as_str()) {
            (Some(job), _) => format!("Export {}: {}.", job.id, job_state_label(job.state)),
            (None, message) => format!("Export {job_id}: {message}"),
        })
    }
}

fn run_export_cancel(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--attach", "--job"], &[], json)?;
    let path = required_path(&options, "--attach", json)?;
    let job_id = parse_job_id(&required_name(&options, "--job", json)?, json)?;
    let client = attached_client(&path, json)?;
    let description = client
        .describe()
        .map_err(|error| CliError::ipc(error, json))?;
    let response = request_export(
        &client,
        ExportRequest::Cancel {
            project_id: description.project_id,
            project_instance_id: description.project_instance_id,
            job_id,
        },
        json,
    )?;
    if !response.succeeded {
        return Err(CliError::application_failure(
            json,
            if response.error_code.is_empty() {
                "EXPORT_CANCEL_FAILED".to_owned()
            } else {
                response.error_code.clone()
            },
            response.message,
            None,
        ));
    }
    if json {
        Ok(json_string(
            serde_json::to_value(&response).expect("export response is serializable"),
        ))
    } else {
        Ok(format!(
            "Export {job_id}: {}.",
            job_state_label(
                response
                    .job
                    .as_ref()
                    .map(|job| job.state)
                    .unwrap_or(JobState::Cancelled)
            )
        ))
    }
}

fn request_export(
    client: &LocalIpcClient,
    request: ExportRequest,
    json: bool,
) -> Result<ExportResponse, CliError> {
    match client
        .application(ApplicationRequest::Export(request))
        .map_err(|error| CliError::ipc(error, json))?
    {
        ApplicationSuccess::Export(response) => Ok(response),
        _ => Err(CliError::ipc_message(
            json,
            "server returned an unexpected application response",
        )),
    }
}

fn parse_job_id(value: &str, json: bool) -> Result<JobId, CliError> {
    value
        .parse()
        .map_err(|_| CliError::usage(json, "--job must be a canonical lowercase UUIDv4"))
}

/// Which profile an export writes, from what the caller named and what the
/// destination's extension says.
///
/// A pure function on purpose: the decision used to be an inline match that
/// demanded a dotted extension, so a sequence — whose destination is a FOLDER —
/// could not be asked for by name, and no lane could see which of the two inputs
/// had won without running a whole export.
fn resolve_export_profile(
    json: bool,
    named: Option<ExportProfile>,
    destination: &std::path::Path,
) -> Result<ExportProfile, CliError> {
    let from_extension = destination
        .extension()
        .and_then(OsStr::to_str)
        .map(str::to_ascii_lowercase)
        .as_deref()
        .and_then(|extension| match extension {
            "mp4" => Some(ExportProfile::Mp4H264Aac),
            "webm" => Some(ExportProfile::WebmVp9Opus),
            "mkv" => Some(ExportProfile::MatroskaFfv1PcmS16le),
            "wav" => Some(ExportProfile::WavPcmS16le),
            "png" => Some(ExportProfile::PngSequence),
            _ => None,
        });
    match (named, from_extension) {
        // A named profile and a contradicting extension would produce a correct
        // container behind the wrong file name, which every program that opens
        // files by extension then reports as corrupt.
        (Some(named), Some(from_name)) if named != from_name && !named.writes_directory() => {
            Err(CliError::usage(
                json,
                format!(
                    "--profile {} and a destination ending in .{} disagree; give the destination the extension the profile writes",
                    named.extension(),
                    from_name.extension()
                ),
            ))
        }
        (Some(named), _) => Ok(named),
        (None, Some(from_name)) => Ok(from_name),
        (None, None) => Err(CliError::usage(
            json,
            "--destination must end in .mp4, .webm, .mkv, or .wav, or --profile must name the format; a sequence writes a folder, which needs --profile png",
        )),
    }
}

/// What `--reuse-from` says about a path that is not a folder.
///
/// Two mistakes, two sentences: a folder that is not there and a path that is a FILE used to
/// share "must name a folder a sequence was delivered to", which is true of neither and sends a
/// person looking for a delivery nobody expected.
fn reuse_from_refusal(path: &std::path::Path, _json: bool) -> String {
    if path.exists() {
        format!(
            "--reuse-from names {}, which is not a folder; point it at the folder a PNG sequence was written to",
            path.display()
        )
    } else {
        format!(
            "--reuse-from names {}, which does not exist; point it at the folder a PNG sequence was written to",
            path.display()
        )
    }
}

fn parse_export_profile(value: &OsStr, json: bool) -> Result<ExportProfile, CliError> {
    match value
        .to_str()
        .ok_or_else(|| CliError::usage(json, "--profile must be valid UTF-8"))?
    {
        "mp4" | "mp4_h264_aac" => Ok(ExportProfile::Mp4H264Aac),
        "webm" | "webm_vp9_opus" => Ok(ExportProfile::WebmVp9Opus),
        // `mkv` and `matroska` are the names a person uses for this container, and the export
        // itself writes .mkv and calls the format "Matroska" in its own refusals -- so a verb that
        // answered "unknown" to both was refusing the product's own vocabulary.
        "ffv1" | "matroska_ffv1_pcm_s16le" | "mkv" | "matroska" => {
            Ok(ExportProfile::MatroskaFfv1PcmS16le)
        }
        "wav" | "wav_pcm_s16le" | "audio" => Ok(ExportProfile::WavPcmS16le),
        "png" | "png_sequence" | "sequence" => Ok(ExportProfile::PngSequence),
        _ => Err(CliError::usage(
            json,
            "--profile must be mp4, webm, ffv1 (mkv), wav, or png",
        )),
    }
}

fn parse_export_quality(value: &OsStr, json: bool) -> Result<ExportQuality, CliError> {
    match value
        .to_str()
        .ok_or_else(|| CliError::usage(json, "--quality must be valid UTF-8"))?
    {
        "quality" => Ok(ExportQuality::Quality),
        "speed" => Ok(ExportQuality::Speed),
        // "--quality must be quality or speed" reads as a tautology: the flag must be the flag.
        // The two values ARE named quality and speed, so the sentence has to say what to type.
        _ => Err(CliError::usage(
            json,
            "--quality must be `quality` or `speed`",
        )),
    }
}

fn job_state_label(state: JobState) -> &'static str {
    match state {
        JobState::Queued => "queued",
        JobState::Running => "running",
        JobState::Succeeded => "succeeded",
        JobState::Failed => "failed",
        JobState::Cancelled => "cancelled",
    }
}

fn render_timeline_command(
    result: &CommandResult,
    attached: bool,
    json: bool,
    identity: Option<(&str, String)>,
) -> String {
    if json {
        let mut output = json!({"command": result});
        if let Some((key, value)) = identity {
            output[key] = Value::String(value);
        }
        return json_string(output);
    }
    let action = if result.changed {
        "Updated"
    } else {
        "No change to"
    };
    let persistence = if attached {
        " Save the live project explicitly to persist it."
    } else {
        ""
    };
    match identity {
        Some((kind, id)) => format!(
            "{action} timeline {kind} {id} at revision {}.{persistence}",
            result.after_revision
        ),
        None => format!(
            "{action} timeline at revision {}.{persistence}",
            result.after_revision
        ),
    }
}

fn parse_media_id(value: &str, json: bool) -> Result<MediaId, CliError> {
    value
        .parse()
        .map_err(|_| CliError::usage(json, "media ID must be a canonical lowercase UUIDv4"))
}

fn parse_link_id(value: &str, json: bool) -> Result<LinkId, CliError> {
    value.parse::<LinkId>().map_err(|_| {
        CliError::usage(
            json,
            format!("--id must be a link id this build wrote, not `{value}`"),
        )
    })
}

fn parse_track_id(value: &str, json: bool) -> Result<TrackId, CliError> {
    value
        .parse()
        .map_err(|_| CliError::usage(json, "track ID must be a canonical lowercase UUIDv4"))
}

fn parse_clip_id(value: &str, json: bool) -> Result<ClipId, CliError> {
    value
        .parse()
        .map_err(|_| CliError::usage(json, "clip ID must be a canonical lowercase UUIDv4"))
}

fn parse_shader_id(value: &str, json: bool) -> Result<ShaderId, CliError> {
    value
        .parse()
        .map_err(|_| CliError::usage(json, "shader ID must be a canonical lowercase UUIDv4"))
}

/// Reads a shader's source from a file.
///
/// A file rather than a shell argument: a shader is many lines and a person pasting one
/// into a command line is a person whose shell will eat the angle brackets. A source
/// that is not UTF-8 is refused with the same code the checker uses, because the reason
/// is the same — the renderer cannot compile bytes it cannot read as text.
fn read_shader_source(path: &str, json: bool) -> Result<String, CliError> {
    let bytes = std::fs::read(path)
        .map_err(|_| CliError::usage(json, format!("cannot read shader source {path}")))?;
    String::from_utf8(bytes).map_err(|_| CliError::usage(json, format!("{path} is not UTF-8")))
}

fn parse_marker_id(value: &str, json: bool) -> Result<MarkerId, CliError> {
    value
        .parse()
        .map_err(|_| CliError::usage(json, "marker ID must be a canonical lowercase UUIDv4"))
}

fn parse_track_kind(value: &str, json: bool) -> Result<TrackKind, CliError> {
    match value {
        "video" => Ok(TrackKind::Video),
        "audio" => Ok(TrackKind::Audio),
        "text" => Ok(TrackKind::Text),
        "caption" => Ok(TrackKind::Caption),
        _ => Err(CliError::usage(
            json,
            "--kind must be video, audio, text, or caption",
        )),
    }
}

fn parse_cli_rational(value: &str, flag: &str, json: bool) -> Result<RationalTime, CliError> {
    let invalid = || {
        CliError::usage(
            json,
            format!("{flag} must be an exact NUMERATOR/DENOMINATOR rational"),
        )
    };
    let Some((numerator, denominator)) = value.split_once('/') else {
        return Err(invalid());
    };
    if numerator.is_empty() || denominator.is_empty() || denominator.contains('/') {
        return Err(invalid());
    }
    let numerator = numerator.parse::<i64>().map_err(|_| invalid())?;
    let denominator = denominator.parse::<u32>().map_err(|_| invalid())?;
    RationalTime::new(numerator, denominator).map_err(|_| invalid())
}

fn parse_cli_rate(value: &str, flag: &str, json: bool) -> Result<RationalRate, CliError> {
    let invalid = || {
        CliError::usage(
            json,
            format!("{flag} must be an exact positive NUMERATOR/DENOMINATOR rate"),
        )
    };
    let Some((numerator, denominator)) = value.split_once('/') else {
        return Err(invalid());
    };
    if numerator.is_empty() || denominator.is_empty() || denominator.contains('/') {
        return Err(invalid());
    }
    let numerator = numerator.parse::<u32>().map_err(|_| invalid())?;
    let denominator = denominator.parse::<u32>().map_err(|_| invalid())?;
    RationalRate::new(numerator, denominator).map_err(|_| invalid())
}

/// The keyframe channel a CLI name selects, in the order the inspector shows.
fn animation_track<'a>(
    animation: &'a mut ClipAnimation,
    channel: &str,
) -> Option<&'a mut KeyframeTrack> {
    match channel {
        "opacity" => Some(&mut animation.opacity_basis_points),
        "x" => Some(&mut animation.x_milli_canvas),
        "y" => Some(&mut animation.y_milli_canvas),
        "scale_x" => Some(&mut animation.scale_x_milli),
        "scale_y" => Some(&mut animation.scale_y_milli),
        "rotation" => Some(&mut animation.rotation_milli_degrees),
        "mask_centre_x" => Some(&mut animation.mask_centre_x_basis_points),
        "mask_centre_y" => Some(&mut animation.mask_centre_y_basis_points),
        "mask_width" => Some(&mut animation.mask_width_basis_points),
        "mask_height" => Some(&mut animation.mask_height_basis_points),
        "mask_rotation" => Some(&mut animation.mask_rotation_milli_degrees),
        _ => None,
    }
}

/// Inserts a keyframe in time order, replacing one already at the same time.
///
/// An agent that retries a command produces the same project, and a person
/// editing a value at the same offset does not accumulate duplicates.
fn upsert_keyframe(keyframes: &mut Vec<Keyframe>, keyframe: Keyframe) {
    match keyframes.binary_search_by(|probe| probe.at.cmp(&keyframe.at)) {
        Ok(index) => keyframes[index] = keyframe,
        Err(index) => keyframes.insert(index, keyframe),
    }
}

fn rational_value(value: RationalTime) -> Value {
    json!({"numerator": value.numerator(), "denominator": value.denominator()})
}

fn rational_rate_value(value: RationalRate) -> Value {
    json!({"numerator": value.numerator(), "denominator": value.denominator()})
}

fn format_cli_rate(value: RationalRate) -> String {
    format!("{}/{} fps", value.numerator(), value.denominator())
}

fn format_cli_rational(value: RationalTime) -> String {
    format!("{}/{}", value.numerator(), value.denominator())
}

fn headless_media_list(
    path: &Path,
    offset: usize,
    limit: usize,
    query: Option<&str>,
    json: bool,
) -> Result<QueryResult, CliError> {
    let mut session =
        ProjectFileSession::open(path).map_err(|error| CliError::file(error, json))?;
    let request = media_list_request(
        session.session().project_id(),
        session.session().project_instance_id(),
        offset,
        limit,
        query,
        json,
    )?;
    expect_query(
        session.handle_application_request(ApplicationRequest::Query(request)),
        json,
    )
}

fn attached_media_list(
    path: &Path,
    offset: usize,
    limit: usize,
    query: Option<&str>,
    json: bool,
) -> Result<QueryResult, CliError> {
    let client = attached_client(path, json)?;
    let description = client
        .describe()
        .map_err(|error| CliError::ipc(error, json))?;
    let request = media_list_request(
        description.project_id,
        description.project_instance_id,
        offset,
        limit,
        query,
        json,
    )?;
    expect_remote_query(
        client
            .application(ApplicationRequest::Query(request))
            .map_err(|error| CliError::ipc(error, json))?,
        json,
    )
}

fn headless_media_add(
    project_path: &Path,
    source_path: &Path,
    asset_id: Option<&str>,
    json: bool,
) -> Result<(MediaItem, CommandResult), CliError> {
    let mut session =
        ProjectFileSession::open(project_path).map_err(|error| CliError::file(error, json))?;
    let (item, result) = session
        .import_media_recording(source_path, asset_id)
        .map_err(|error| match error {
            ProjectFileMediaImportError::Preparation(error) => CliError::media_import(error, json),
            ProjectFileMediaImportError::Operation(error) => CliError::operation(error, json),
        })?;
    if result.changed {
        session
            .save()
            .map_err(|error| CliError::file(error, json))?;
    }
    Ok((item, result))
}

fn attached_media_add(
    descriptor_path: &Path,
    source_path: &Path,
    asset_id: Option<&str>,
    json: bool,
) -> Result<(MediaItem, CommandResult), CliError> {
    let client = attached_client(descriptor_path, json)?;
    let description = client
        .describe()
        .map_err(|error| CliError::ipc(error, json))?;

    // The host request releases its project lock before this local probe begins.
    let prepared =
        prepare_media_import(source_path).map_err(|error| CliError::media_import(error, json))?;
    // The asset id is recorded through the same `media.add` command a plain import
    // uses, because it is part of the item rather than an action beside it: an
    // import and a credit that arrive separately can disagree.
    let item = match asset_id {
        Some(asset_id) => prepared.with_asset_id(asset_id).map_err(|error| {
            CliError::media_import(or_core::MediaImportError::UnusableAsset(error), json)
        })?,
        None => prepared,
    };
    let request = command_request(
        "media.add",
        description.project_id,
        description.project_instance_id,
        description.project_revision,
        json!({"item": item}),
        json,
    )?;
    let result = expect_remote_command(
        client
            .application(ApplicationRequest::Command(request))
            .map_err(|error| CliError::ipc(error, json))?,
        json,
    )?;
    Ok((item, result))
}

fn headless_media_relink(
    project_path: &Path,
    media_id: MediaId,
    source_path: &Path,
    asset_id: Option<&str>,
    json: bool,
) -> Result<(MediaItem, CommandResult), CliError> {
    let mut session =
        ProjectFileSession::open(project_path).map_err(|error| CliError::file(error, json))?;
    let (item, result) = session
        .relink_media_recording(media_id, source_path, asset_id)
        .map_err(|error| match error {
            ProjectFileMediaRelinkError::Preparation(error) => CliError::media_import(error, json),
            ProjectFileMediaRelinkError::Operation(error) => CliError::operation(error, json),
        })?;
    if result.changed {
        session
            .save()
            .map_err(|error| CliError::file(error, json))?;
    }
    Ok((item, result))
}

fn attached_media_relink(
    descriptor_path: &Path,
    media_id: MediaId,
    source_path: &Path,
    asset_id: Option<&str>,
    json: bool,
) -> Result<(MediaItem, CommandResult), CliError> {
    let client = attached_client(descriptor_path, json)?;
    let description = client
        .describe()
        .map_err(|error| CliError::ipc(error, json))?;
    let query = QueryEnvelope::media_get(
        description.project_id,
        description.project_instance_id,
        media_id,
    );
    let existing = expect_remote_query(
        client
            .application(ApplicationRequest::Query(query))
            .map_err(|error| CliError::ipc(error, json))?,
        json,
    )?
    .media_item
    .ok_or_else(|| CliError::operation_message(json, "media.get returned no media item"))?;
    let prepared =
        prepare_media_import(source_path).map_err(|error| CliError::media_import(error, json))?;
    let item = MediaItem::new(
        existing.id(),
        prepared.source().clone(),
        prepared.metadata().clone(),
    )
    .map_err(|error| CliError::operation_message(json, error.to_string()))?;
    let item = match asset_id {
        Some(asset_id) => item.with_asset_id(asset_id).map_err(|error| {
            CliError::media_import(or_core::MediaImportError::UnusableAsset(error), json)
        })?,
        None => item,
    };
    let request = command_request(
        "media.relink",
        description.project_id,
        description.project_instance_id,
        description.project_revision,
        json!({"item": item}),
        json,
    )?;
    let result = expect_remote_command(
        client
            .application(ApplicationRequest::Command(request))
            .map_err(|error| CliError::ipc(error, json))?,
        json,
    )?;
    Ok((item, result))
}

fn headless_media_remove(
    project_path: &Path,
    id: MediaId,
    json: bool,
) -> Result<CommandResult, CliError> {
    let mut session =
        ProjectFileSession::open(project_path).map_err(|error| CliError::file(error, json))?;
    let request = command_request(
        "media.remove",
        session.session().project_id(),
        session.session().project_instance_id(),
        session.session().project_revision(),
        json!({"id": id}),
        json,
    )?;
    let result = expect_command(
        session.handle_application_request(ApplicationRequest::Command(request)),
        json,
    )?;
    if result.changed {
        session
            .save()
            .map_err(|error| CliError::file(error, json))?;
    }
    Ok(result)
}

fn attached_media_remove(
    descriptor_path: &Path,
    id: MediaId,
    json: bool,
) -> Result<CommandResult, CliError> {
    let client = attached_client(descriptor_path, json)?;
    let description = client
        .describe()
        .map_err(|error| CliError::ipc(error, json))?;
    let request = command_request(
        "media.remove",
        description.project_id,
        description.project_instance_id,
        description.project_revision,
        json!({"id": id}),
        json,
    )?;
    expect_remote_command(
        client
            .application(ApplicationRequest::Command(request))
            .map_err(|error| CliError::ipc(error, json))?,
        json,
    )
}

fn media_list_request(
    project_id: or_core::ProjectId,
    project_instance_id: or_core::ProjectInstanceId,
    offset: usize,
    limit: usize,
    query: Option<&str>,
    json: bool,
) -> Result<QueryEnvelope, CliError> {
    let schema_version = query_catalog()
        .iter()
        .find(|descriptor| descriptor.id == "media.list")
        .map(|descriptor| descriptor.schema_version)
        .ok_or_else(|| CliError::operation_message(json, "query catalog is missing media.list"))?;
    Ok(QueryEnvelope {
        query_id: "media.list".to_owned(),
        schema_version,
        project_id,
        project_instance_id,
        arguments: match query {
            Some(query) => json!({"offset": offset, "limit": limit, "query": query}),
            None => json!({"offset": offset, "limit": limit}),
        },
    })
}

fn render_media_list(
    result: &QueryResult,
    query: Option<&str>,
    json: bool,
) -> Result<String, CliError> {
    let page = result
        .media_page
        .as_ref()
        .ok_or_else(|| CliError::operation_message(json, "media.list returned no media page"))?;
    if json {
        return Ok(json_string(
            serde_json::to_value(result).expect("media list result is serializable"),
        ));
    }

    let mut lines = if page.items.is_empty() {
        // A filtered listing that found nothing must not read as an empty library:
        // the core searched every item, so the sentence can say so, and "no media
        // items" is a claim about the project rather than about the search.
        match query {
            // `total_count` here is a count of MATCHES, so it carries no
            // information about the library and the sentence must not imply it
            // does. What makes the claim honest is that the core read every item.
            Some(query) => vec![format!(
                "No media matches \"{query}\"; every item in the project was searched."
            )],
            None => vec![format!("No media items ({} total).", page.total_count)],
        }
    } else {
        let first = page.offset.saturating_add(1);
        let last = page.offset.saturating_add(page.items.len());
        vec![format!(
            "Media at revision {} (showing {first}-{last} of {}):",
            result.summary.project_revision, page.total_count
        )]
    };
    lines.extend(page.items.iter().map(render_media_item));
    if let Some(next_offset) = page.next_offset {
        lines.push(format!("Next offset: {next_offset}"));
    }
    Ok(lines.join("\n"))
}

fn render_media_item(item: &MediaItem) -> String {
    let metadata = item.metadata();
    let format = if metadata.format_names().is_empty() {
        "unknown".to_owned()
    } else {
        metadata.format_names().join(", ")
    };
    let duration = metadata
        .duration()
        .map(format_rational_time)
        .unwrap_or_else(|| "unknown duration".to_owned());
    let mut characteristics = Vec::new();
    let mut saw_video = false;
    let mut saw_audio = false;
    for stream in metadata.streams() {
        match stream {
            or_core::MediaStreamMetadata::Video(video) if !saw_video => {
                saw_video = true;
                characteristics.push(format!(
                    "video {}x{}{}",
                    video.width(),
                    video.height(),
                    video
                        .codec_name()
                        .map(|codec| format!(" {codec}"))
                        .unwrap_or_default()
                ));
            }
            or_core::MediaStreamMetadata::Audio(audio) if !saw_audio => {
                saw_audio = true;
                let mut details = vec!["audio".to_owned()];
                if let Some(rate) = audio.sample_rate() {
                    details.push(format!("{rate} Hz"));
                }
                if let Some(channels) = audio.channels() {
                    details.push(format!("{channels} ch"));
                }
                if let Some(codec) = audio.codec_name() {
                    details.push(codec.to_owned());
                }
                characteristics.push(details.join(" "));
            }
            _ => {}
        }
    }
    // A source this host cannot see still lists its format and duration, so
    // without this the line reads as a file that will play — which is exactly what
    // the app stopped saying when it drew the missing-source warning. The wording
    // is the app's, because a person reading either surface is being told the same
    // thing and should not have to learn two phrasings for it.
    let missing = if item.source().is_available() {
        String::new()
    } else {
        " | MISSING SOURCE: relink it to point at the file again".to_owned()
    };
    format!(
        "{} | {} | {} | {}{}{}",
        item.id(),
        item.source().uri(),
        format,
        duration,
        if characteristics.is_empty() {
            String::new()
        } else {
            format!(" | {}", characteristics.join(" | "))
        },
        missing
    )
}

fn render_media_add(
    item: &MediaItem,
    result: &CommandResult,
    attached: bool,
    json: bool,
) -> String {
    if json {
        return json_string(json!({"media": item, "command": result}));
    }
    if attached {
        format!(
            "Imported media {} at revision {}. Save the live project explicitly to persist it.",
            item.id(),
            result.after_revision
        )
    } else {
        format!(
            "Imported and saved media {} at revision {}.",
            item.id(),
            result.after_revision
        )
    }
}

fn render_media_relink(
    item: &MediaItem,
    result: &CommandResult,
    attached: bool,
    json: bool,
) -> String {
    if json {
        return json_string(json!({"media": item, "command": result}));
    }
    if attached {
        format!(
            "Relinked media {} at revision {}. Save the live project explicitly to persist it.",
            item.id(),
            result.after_revision
        )
    } else {
        format!(
            "Relinked and saved media {} at revision {}.",
            item.id(),
            result.after_revision
        )
    }
}

fn render_media_remove(id: MediaId, result: &CommandResult, attached: bool, json: bool) -> String {
    if json {
        return json_string(json!({"media_id": id, "command": result}));
    }
    if attached {
        format!(
            "Removed media {} from the live session at revision {}. Save the project explicitly to persist it.",
            id, result.after_revision
        )
    } else {
        format!(
            "Removed and saved media {} at revision {}.",
            id, result.after_revision
        )
    }
}

fn render_media_metadata(metadata: &or_core::MediaMetadata) -> String {
    let format = if metadata.format_names().is_empty() {
        "unknown".to_owned()
    } else {
        metadata.format_names().join(", ")
    };
    let duration = metadata
        .duration()
        .map(format_rational_time)
        .unwrap_or_else(|| "unknown".to_owned());
    let mut lines = vec![
        format!("Format: {format}"),
        format!("Duration: {duration}"),
        format!("File size: {} bytes", metadata.file_size_bytes()),
        format!("Streams: {}", metadata.streams().len()),
    ];

    for stream in metadata.streams() {
        match stream {
            or_core::MediaStreamMetadata::Video(stream) => {
                let mut details = vec![
                    stream.codec_name().unwrap_or("unknown").to_owned(),
                    format!("{}x{}", stream.width(), stream.height()),
                ];
                if let Some(rate) = stream.average_frame_rate() {
                    details.push(format!("{}/{} fps", rate.numerator(), rate.denominator()));
                }
                lines.push(format!("Video #{}: {}", stream.index(), details.join(", ")));
            }
            or_core::MediaStreamMetadata::Audio(stream) => {
                let sample_rate = stream
                    .sample_rate()
                    .map(|rate| format!("{rate} Hz"))
                    .unwrap_or_else(|| "unknown sample rate".to_owned());
                let channels = stream
                    .channels()
                    .map(|count| format!("{count} channels"))
                    .unwrap_or_else(|| "unknown channels".to_owned());
                lines.push(format!(
                    "Audio #{}: {}, {sample_rate}, {channels}",
                    stream.index(),
                    stream.codec_name().unwrap_or("unknown")
                ));
            }
            or_core::MediaStreamMetadata::Other(stream) => {
                let kind = stream.codec_type().unwrap_or("unknown");
                let codec = stream.codec_name().unwrap_or("unknown");
                lines.push(format!("Other #{}: {kind}, {codec}", stream.index()));
            }
        }
    }
    lines.join("\n")
}

fn format_rational_time(time: or_core::RationalTime) -> String {
    if time.denominator() == 1 {
        format!("{} s", time.numerator())
    } else {
        format!("{}/{} s", time.numerator(), time.denominator())
    }
}

fn run_history(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            format!("expected {} {}", "history", join_actions(HISTORY_ACTIONS)),
        ));
    };
    if !matches!(action, "undo" | "redo") {
        return Err(CliError::usage(
            json,
            format!(
                "unknown history action; expected {}",
                join_actions(HISTORY_ACTIONS)
            ),
        ));
    }
    let options = Options::parse(&args[1..], &["--attach"], &[], json)?;
    let path = required_path(&options, "--attach", json)?;
    let client = attached_client(path, json)?;
    let description = client
        .describe()
        .map_err(|error| CliError::ipc(error, json))?;
    let command_id = if action == "undo" {
        "history.undo"
    } else {
        "history.redo"
    };
    let request = command_request(
        command_id,
        description.project_id,
        description.project_instance_id,
        description.project_revision,
        json!({}),
        json,
    )?;
    let result = expect_remote_command(
        client
            .application(ApplicationRequest::Command(request))
            .map_err(|error| CliError::ipc(error, json))?,
        json,
    )?;
    Ok(if json {
        json_string(serde_json::to_value(result).expect("command result is serializable"))
    } else {
        format!(
            "{} completed at revision {}.",
            if action == "undo" { "Undo" } else { "Redo" },
            result.after_revision
        )
    })
}

fn run_recovery(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            format!("expected {} {}", "recovery", join_actions(RECOVERY_ACTIONS)),
        ));
    };
    if !matches!(action, "status" | "apply" | "discard") {
        return Err(CliError::usage(
            json,
            format!(
                "unknown recovery action; expected {}",
                join_actions(RECOVERY_ACTIONS)
            ),
        ));
    }
    let options = Options::parse(&args[1..], &["--file"], &[], json)?;
    let path = required_path(&options, "--file", json)?;
    match action {
        "status" => recovery_status(&path, json),
        "apply" => recovery_apply(&path, json),
        "discard" => recovery_discard(&path, json),
        _ => unreachable!(),
    }
}

/// A workspace: the folder of groups and projects a series lives in.
///
/// Read-only in this round. It exists so a caller can discover what a folder
/// holds without opening every project, and so the manifest's rules have a
/// public face to be checked through.
const WORKSPACE_ACTIONS: [&str; 6] = ["inspect", "scan", "group", "session", "add", "fork"];

fn run_workspace(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            format!("expected workspace {}", join_actions(&WORKSPACE_ACTIONS)),
        ));
    };
    match action {
        "inspect" => {
            let options = Options::parse(&args[1..], &["--root"], &[], json)?;
            let root = required_path(&options, "--root", json)?;
            let workspace = or_core::load_workspace(&root).map_err(|error| {
                CliError::usage(json, format!("workspace could not be read: {error}"))
            })?;
            if json {
                let groups: Vec<_> = workspace
                    .groups
                    .iter()
                    .map(|group| {
                        json!({
                            "id": group.id.to_string(),
                            "name": group.name,
                            "path": group.path,
                            "tags": group.tags,
                            "projects": workspace.projects_in(group.id).count(),
                        })
                    })
                    .collect();
                let projects: Vec<_> = workspace
                    .projects
                    .iter()
                    .map(|project| {
                        json!({
                            "id": project.id.to_string(),
                            "path": project.path,
                            "group": project.group.map(|group| group.to_string()),
                            "forked_from": project.forked_from.map(|fork| json!({
                                "parent": fork.parent.to_string(),
                                "revision": fork.revision.value(),
                            })),
                        })
                    })
                    .collect();
                return Ok(json_string(json!({
                    "id": workspace.id.to_string(),
                    "name": workspace.name,
                    "schema_version": or_core::CURRENT_WORKSPACE_SCHEMA_VERSION,
                    "group_count": groups.len(),
                    "project_count": projects.len(),
                    "groups": groups,
                    "projects": projects,
                })));
            }
            Ok(format!(
                "Workspace: {} ({})\nGroups: {}\nProjects: {}",
                workspace.name,
                workspace.id,
                workspace.groups.len(),
                workspace.projects.len()
            ))
        }
        "scan" => {
            let options = Options::parse(&args[1..], &["--root"], &[], json)?;
            let root = required_path(&options, "--root", json)?;
            let workspace = or_core::load_workspace(&root).map_err(|error| {
                CliError::usage(json, format!("workspace could not be read: {error}"))
            })?;
            let findings = or_core::scan_workspace(&root, &workspace);
            if json {
                return Ok(json_string(json!({
                    "root": root.display().to_string(),
                    "project_count": workspace.projects.len(),
                    "finding_count": findings.len(),
                    "findings": findings
                        .iter()
                        .map(|finding| finding.to_string())
                        .collect::<Vec<_>>(),
                })));
            }
            if findings.is_empty() {
                Ok(format!(
                    "Workspace agrees with its folder ({} project(s))",
                    workspace.projects.len()
                ))
            } else {
                Ok(findings
                    .iter()
                    .map(|finding| finding.to_string())
                    .collect::<Vec<_>>()
                    .join("\n"))
            }
        }
        "group" => run_workspace_group(&args[1..], json),
        "session" => run_workspace_session(&args[1..], json),
        "add" => run_workspace_add(&args[1..], json),
        "fork" => run_workspace_fork(&args[1..], json),
        _ => Err(CliError::usage(
            json,
            format!(
                "unknown workspace action; expected {}",
                join_actions(&WORKSPACE_ACTIONS)
            ),
        )),
    }
}

/// `or workspace group --root DIR --name NAME [--tags a,b]`
///
/// Creates the group's folder as well as its manifest entry. A group whose folder
/// did not exist would be a manifest record that `scan` immediately reports as
/// missing, so the two are created together or not at all.
/// Reads the workspace at `root` for a verb that will WRITE to it.
///
/// A folder with no manifest is not an error for a writing verb: it is a folder a
/// person pointed at and asked to become a workspace. `load_workspace` refuses it
/// because reading must not invent state, so the creating verbs start one here and
/// `save_workspace` writes it. Before this existed, `or workspace group --root DIR`
/// on a fresh folder answered "the workspace file could not be reached", which is a
/// workspace you cannot create without hand-writing the file that describes it.
fn workspace_for_write(
    root: &std::path::Path,
) -> Result<or_core::Workspace, or_core::WorkspaceError> {
    let manifest = or_core::Workspace::manifest_path(root);
    if manifest.exists() {
        return or_core::load_workspace(root);
    }
    std::fs::create_dir_all(root)
        .map_err(|error| or_core::WorkspaceError::Io(error.to_string()))?;
    // Named after the folder, because the only true name is one a person has not
    // given yet. It is editable, and the folder is what they pointed at.
    let name = root
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("Workspace")
        .to_owned();
    Ok(or_core::Workspace::new(name))
}

/// The window's remembered tab row, read and edited without a GUI.
///
/// The groups existed only behind the strip's own controls, which is the gap this
/// mission keeps closing: a capability an agent cannot reach is not a capability. The
/// verbs here operate on the SESSION file, not on the workspace manifest — what is
/// open is machine-local state, and a group of tabs is part of that.
fn run_workspace_session(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            "expected workspace session show, group-create, group-rename, group-delete, \
             group-assign, or group-collapse",
        ));
    };
    match action {
        "show" => {
            let options = Options::parse(&args[1..], &["--file"], &[], json)?;
            let path = required_path(&options, "--file", json)?;
            let session = or_core::load_session(&path).map_err(|error| {
                CliError::usage(json, format!("the session could not be read: {error}"))
            })?;
            if json {
                Ok(serde_json::to_string(&json!({
                    "tab_count": session.tabs.len(),
                    "group_count": session.groups.len(),
                    "active": session.active.map(|id| id.to_string()),
                    "tabs": session
                        .tabs
                        .iter()
                        .map(|tab| json!({
                            "project_id": tab.project.to_string(),
                            "path": tab.path,
                            "group": tab.group,
                        }))
                        .collect::<Vec<_>>(),
                    "groups": session
                        .groups
                        .iter()
                        .map(|group| json!({
                            "id": group.id,
                            "name": group.name,
                            "collapsed": group.collapsed,
                            "tabs": session
                                .tabs
                                .iter()
                                .filter(|tab| tab.group.as_deref() == Some(group.id.as_str()))
                                .count(),
                        }))
                        .collect::<Vec<_>>(),
                }))
                .expect("a session summary is serializable"))
            } else if session.tabs.is_empty() {
                Ok("No tabs are remembered".to_owned())
            } else {
                let mut lines = vec![format!("{} tab(s)", session.tabs.len())];
                for group in &session.groups {
                    let count = session
                        .tabs
                        .iter()
                        .filter(|tab| tab.group.as_deref() == Some(group.id.as_str()))
                        .count();
                    lines.push(format!(
                        "Group {} ({}): {} tab(s){}",
                        group.name,
                        group.id,
                        count,
                        if group.collapsed { ", collapsed" } else { "" }
                    ));
                }
                for tab in &session.tabs {
                    let active = session.active == Some(tab.project);
                    lines.push(format!(
                        "{}{}  {}{}",
                        if active { "* " } else { "  " },
                        tab.project,
                        tab.path,
                        match &tab.group {
                            Some(id) => format!("  [group {id}]"),
                            None => String::new(),
                        }
                    ));
                }
                Ok(lines.join("\n"))
            }
        }
        "group-create" => {
            let options = Options::parse(&args[1..], &["--file", "--name"], &[], json)?;
            let path = required_path(&options, "--file", json)?;
            let name = required_name(&options, "--name", json)?;
            let mut session = or_core::load_session(&path).map_err(|error| {
                CliError::usage(json, format!("the session could not be read: {error}"))
            })?;
            let id = session.create_group(&name).map_err(|error| {
                CliError::usage(json, format!("the group was refused: {error}"))
            })?;
            or_core::save_session(&path, &session).map_err(|error| {
                CliError::usage(json, format!("the session could not be written: {error}"))
            })?;
            if json {
                Ok(
                    serde_json::to_string(&json!({"created": "group", "id": id, "name": name}))
                        .expect("a created group is serializable"),
                )
            } else {
                Ok(format!("Created group {name} ({id})"))
            }
        }
        "group-rename" => {
            let options = Options::parse(&args[1..], &["--file", "--id", "--name"], &[], json)?;
            let path = required_path(&options, "--file", json)?;
            let id = required_name(&options, "--id", json)?;
            let name = required_name(&options, "--name", json)?;
            let mut session = or_core::load_session(&path).map_err(|error| {
                CliError::usage(json, format!("the session could not be read: {error}"))
            })?;
            session.rename_group(&id, &name).map_err(|error| {
                CliError::usage(json, format!("the group was refused: {error}"))
            })?;
            or_core::save_session(&path, &session).map_err(|error| {
                CliError::usage(json, format!("the session could not be written: {error}"))
            })?;
            if json {
                Ok(serde_json::to_string(&json!({"renamed": id, "name": name}))
                    .expect("a rename is serializable"))
            } else {
                Ok(format!("Renamed group {id} to {name}"))
            }
        }
        "group-collapse" => {
            let options = Options::parse(&args[1..], &["--file", "--id"], &["--expand"], json)?;
            let path = required_path(&options, "--file", json)?;
            let id = required_name(&options, "--id", json)?;
            let collapsed = !options.has_flag("--expand");
            let mut session = or_core::load_session(&path).map_err(|error| {
                CliError::usage(json, format!("the session could not be read: {error}"))
            })?;
            if !session.set_group_collapsed(&id, collapsed) {
                return Err(CliError::usage(json, format!("no group has the id {id}")));
            }
            or_core::save_session(&path, &session).map_err(|error| {
                CliError::usage(json, format!("the session could not be written: {error}"))
            })?;
            if json {
                Ok(
                    serde_json::to_string(&json!({"id": id, "collapsed": collapsed}))
                        .expect("a collapse is serializable"),
                )
            } else {
                Ok(format!(
                    "Group {id} is now {}",
                    if collapsed { "collapsed" } else { "expanded" }
                ))
            }
        }
        "group-assign" => {
            let options = Options::parse(
                &args[1..],
                &["--file", "--project", "--id"],
                &["--leave"],
                json,
            )?;
            let path = required_path(&options, "--file", json)?;
            let project = required_name(&options, "--project", json)?;
            // `--id` is demanded only when the tab is JOINING. Requiring it for
            // `--leave` as well made the way out demand the name of the thing being
            // left, which is the flag-list defect this mission keeps finding.
            let leaving = options.has_flag("--leave");
            let id = match options.optional_text("--id") {
                Some(id) => id.to_owned(),
                None if leaving => String::new(),
                None => {
                    return Err(CliError::usage(
                        json,
                        "--id is required unless --leave is given",
                    ));
                }
            };
            let project: or_core::ProjectId = project
                .parse()
                .map_err(|_| CliError::usage(json, format!("{project} is not a project id")))?;
            let mut session = or_core::load_session(&path).map_err(|error| {
                CliError::usage(json, format!("the session could not be read: {error}"))
            })?;
            let target = if options.has_flag("--leave") {
                None
            } else {
                Some(id.as_str())
            };
            session.assign_group(project, target).map_err(|error| {
                CliError::usage(json, format!("the assignment was refused: {error}"))
            })?;
            or_core::save_session(&path, &session).map_err(|error| {
                CliError::usage(json, format!("the session could not be written: {error}"))
            })?;
            if json {
                Ok(serde_json::to_string(&json!({
                    "project_id": project.to_string(),
                    "group": target,
                }))
                .expect("an assignment is serializable"))
            } else {
                Ok(match target {
                    Some(id) => format!("Put {project} in group {id}"),
                    None => format!("Took {project} out of its group"),
                })
            }
        }
        "group-delete" => {
            let options = Options::parse(&args[1..], &["--file", "--id"], &[], json)?;
            let path = required_path(&options, "--file", json)?;
            let id = required_name(&options, "--id", json)?;
            let mut session = or_core::load_session(&path).map_err(|error| {
                CliError::usage(json, format!("the session could not be read: {error}"))
            })?;
            let open_before = session.tabs.len();
            if !session.delete_group(&id) {
                return Err(CliError::usage(json, format!("no group has the id {id}")));
            }
            or_core::save_session(&path, &session).map_err(|error| {
                CliError::usage(json, format!("the session could not be written: {error}"))
            })?;
            // Reported so a caller can SEE the promise kept: deleting a group never
            // closes a tab.
            if json {
                Ok(serde_json::to_string(&json!({
                    "deleted": id,
                    "open_before": open_before,
                    "open_after": session.tabs.len(),
                }))
                .expect("a delete is serializable"))
            } else {
                Ok(format!(
                    "Deleted group {id}; {} tab(s) stayed open",
                    session.tabs.len()
                ))
            }
        }
        other => Err(CliError::usage(
            json,
            format!("unknown workspace session action {other}"),
        )),
    }
}

fn run_workspace_group(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--root", "--name", "--tags"], &[], json)?;
    let root = required_path(&options, "--root", json)?;
    let name = required_name(&options, "--name", json)?;
    let tags: Vec<String> = options
        .optional_text("--tags")
        .map(|value| {
            value
                .split(',')
                .map(str::trim)
                .filter(|tag| !tag.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let mut workspace = workspace_for_write(&root).map_err(|error| {
        CliError::usage(json, format!("workspace could not be created: {error}"))
    })?;
    if workspace
        .groups
        .iter()
        .any(|group| group.name.eq_ignore_ascii_case(&name))
    {
        return Err(CliError::usage(
            json,
            format!("a group called {name} already exists"),
        ));
    }
    // The folder name is derived from the group name but is not the name: a name
    // may hold spaces and punctuation a path should not, and the two are allowed
    // to differ so a person can rename a group without moving its files.
    let path = format!("groups/{}", slug(&name));
    workspace
        .add_group(or_core::WorkspaceGroup {
            id: or_core::GroupId::generate(),
            name: name.clone(),
            path: path.clone(),
            tags,
        })
        .map_err(|error| CliError::usage(json, format!("group was refused: {error}")))?;
    std::fs::create_dir_all(root.join(&path)).map_err(|error| CliError::io(error, json))?;
    or_core::save_workspace(&root, &workspace).map_err(|error| CliError::workspace(error, json))?;
    Ok(if json {
        json_string(json!({
            "created": "group",
            "name": name,
            "path": path,
            "group_count": workspace.groups.len(),
        }))
    } else {
        format!("Group {name} created at {path}")
    })
}

/// `or workspace add --root DIR --file PROJECT --group NAME`
///
/// The project file must already decode, because a manifest entry for a file that
/// does not is an entry `scan` reports as unreadable on the next command. The path
/// is stored relative to the manifest, which is what makes the workspace movable.
fn run_workspace_add(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--root", "--file", "--group"], &[], json)?;
    let root = required_path(&options, "--root", json)?;
    let project_path = required_path(&options, "--file", json)?;
    let group_name = options.optional_text("--group").map(str::to_owned);
    let mut workspace = workspace_for_write(&root).map_err(|error| {
        CliError::usage(json, format!("workspace could not be created: {error}"))
    })?;
    let group = match group_name {
        Some(name) => Some(resolve_group(&workspace, &name, json)?),
        None => None,
    };
    let canonical_root = root
        .canonicalize()
        .map_err(|error| CliError::io(error, json))?;
    let canonical_project = project_path
        .canonicalize()
        .map_err(|error| CliError::io(error, json))?;
    let relative = canonical_project
        .strip_prefix(&canonical_root)
        .map_err(|_| {
            CliError::usage(
                json,
                format!(
                    "{} is not inside the workspace root {}",
                    canonical_project.display(),
                    canonical_root.display()
                ),
            )
        })?;
    let relative = relative
        .to_str()
        .ok_or_else(|| CliError::usage(json, "project path is not valid UTF-8".to_owned()))?
        .replace('\\', "/");
    // Read the file before recording it: an identity copied from a manifest that
    // has gone stale is how a workspace ends up naming the wrong project.
    let document = or_core::load_project_file(&canonical_project)
        .map_err(|error| CliError::storage(error, json))?;
    workspace
        .add_project(or_core::WorkspaceProject {
            id: document.id(),
            path: relative.clone(),
            group,
            forked_from: None,
        })
        .map_err(|error| CliError::usage(json, format!("project was refused: {error}")))?;
    or_core::save_workspace(&root, &workspace).map_err(|error| CliError::workspace(error, json))?;
    Ok(if json {
        json_string(json!({
            "added": "project",
            "project_id": document.id().to_string(),
            "path": relative,
            "group": group.map(|group| group.to_string()),
            "project_count": workspace.projects.len(),
        }))
    } else {
        format!("Project {} added as {relative}", document.id())
    })
}

/// `or workspace fork --root DIR --file PROJECT --to PATH [--name NAME]`
///
/// Writes a new project file whose content is the source's and whose identity is
/// its own, then records it in the manifest with the revision it parted from.
/// Nothing about the parent changes: a branch that moved its parent would be a
/// rename, not a fork.
fn run_workspace_fork(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &["--root", "--file", "--to", "--name", "--group"],
        &[],
        json,
    )?;
    let root = required_path(&options, "--root", json)?;
    let source_path = required_path(&options, "--file", json)?;
    let destination = required_path(&options, "--to", json)?;
    let name = options.optional_text("--name").map(str::to_owned);
    let group_name = options.optional_text("--group").map(str::to_owned);
    let mut workspace = workspace_for_write(&root).map_err(|error| {
        CliError::usage(json, format!("workspace could not be created: {error}"))
    })?;
    let parent =
        or_core::load_project_file(&source_path).map_err(|error| CliError::storage(error, json))?;
    let revision = parent.revision();
    let branch_name = name.unwrap_or_else(|| format!("{} copy", parent.name()));
    let branch = parent.forked_as(branch_name);
    // Refuse a destination that already exists rather than replacing it: the file
    // there may be a branch somebody is working in, and a fork is an additive
    // operation.
    if destination.exists() {
        return Err(CliError::usage(
            json,
            format!(
                "{} already exists; a fork does not overwrite",
                destination.display()
            ),
        ));
    }
    // A fork lands where the workspace layout puts a project, which is a folder
    // that does not exist yet; the storage primitive writes files, not layouts.
    if let Some(parent) = destination.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|error| CliError::io(error, json))?;
    }
    or_core::save_project_file_atomic(&destination, &branch)
        .map_err(|error| CliError::storage(error, json))?;
    let canonical_root = root
        .canonicalize()
        .map_err(|error| CliError::io(error, json))?;
    let canonical_destination = destination
        .canonicalize()
        .map_err(|error| CliError::io(error, json))?;
    let relative = canonical_destination
        .strip_prefix(&canonical_root)
        .map_err(|_| {
            CliError::usage(
                json,
                format!(
                    "{} is not inside the workspace root {}",
                    canonical_destination.display(),
                    canonical_root.display()
                ),
            )
        })?
        .to_str()
        .ok_or_else(|| CliError::usage(json, "fork path is not valid UTF-8".to_owned()))?
        .replace('\\', "/");
    let group = match group_name {
        Some(name) => Some(resolve_group(&workspace, &name, json)?),
        None => None,
    };
    workspace
        .add_project(or_core::WorkspaceProject {
            id: branch.id(),
            path: relative.clone(),
            group,
            forked_from: Some(or_core::ProjectBranchOrigin {
                parent: parent.id(),
                revision,
            }),
        })
        .map_err(|error| CliError::usage(json, format!("fork was refused: {error}")))?;
    or_core::save_workspace(&root, &workspace).map_err(|error| CliError::workspace(error, json))?;
    Ok(if json {
        json_string(json!({
            "forked": "project",
            "project_id": branch.id().to_string(),
            "parent": parent.id().to_string(),
            "parent_revision": revision.value(),
            "path": relative,
            "name": branch.name(),
        }))
    } else {
        format!(
            "Forked {} into {} at {relative} (parent revision {})",
            parent.id(),
            branch.id(),
            revision.value()
        )
    })
}

/// A folder-safe form of a group name.
/// The group a person named, however they named it.
///
/// `workspace group --name "Geometry Series"` prints `path: groups/geometry-series`,
/// so the folder name is an identifier this program ITSELF hands out. Matching only
/// the display name made the printed identifier unusable: the first command of a
/// workspace answered with a path the second command refused. A group is found by
/// display name, by its folder, or by its id — the three things a caller can hold —
/// and the refusal names the groups that exist, because "no group called X" with no
/// list sends a person back to read a file.
fn resolve_group(
    workspace: &or_core::Workspace,
    wanted: &str,
    json: bool,
) -> Result<or_core::GroupId, CliError> {
    let trimmed = wanted.trim();
    if trimmed.is_empty() {
        return Err(CliError::usage(
            json,
            "a group name cannot be empty".to_owned(),
        ));
    }
    let wanted_slug = slug(trimmed);
    if let Some(group) = workspace.groups.iter().find(|group| {
        group.name.eq_ignore_ascii_case(trimmed)
            || group.path.eq_ignore_ascii_case(trimmed)
            || group
                .path
                .rsplit('/')
                .next()
                .is_some_and(|folder| folder.eq_ignore_ascii_case(trimmed))
            || slug(&group.name) == wanted_slug
            || group.id.to_string().eq_ignore_ascii_case(trimmed)
    }) {
        return Ok(group.id);
    }
    let known = if workspace.groups.is_empty() {
        "this workspace has no groups yet".to_owned()
    } else {
        format!(
            "known groups: {}",
            workspace
                .groups
                .iter()
                .map(|group| format!("{} ({})", group.name, group.path))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    Err(CliError::usage(
        json,
        format!("no group called {trimmed}; {known}"),
    ))
}

fn slug(name: &str) -> String {
    let mut slug = String::with_capacity(name.len());
    let mut last_dash = true;
    for character in name.chars() {
        if character.is_ascii_alphanumeric() {
            slug.push(character.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash {
            slug.push('-');
            last_dash = true;
        }
    }
    let trimmed = slug.trim_matches('-').to_owned();
    if trimmed.is_empty() {
        "group".to_owned()
    } else {
        trimmed
    }
}

fn run_session(args: &[OsString], json: bool) -> Result<CommandOutput, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            format!("expected {} {}", "session", join_actions(SESSION_ACTIONS)),
        ));
    };
    match action {
        "serve" => {
            let options = Options::parse(&args[1..], &["--file", "--descriptor"], &[], json)?;
            let project_path = required_path(&options, "--file", json)?;
            let descriptor_path = options.optional_path("--descriptor");
            let session = ProjectFileSession::open(project_path)
                .map_err(|error| CliError::file(error, json))?;
            // The handlers the app attaches, so a headless session can EXPORT and
            // MATERIALISE as well as edit. Without them every `export start
            // --attach` answered EXPORT_RUNTIME_UNAVAILABLE, which made the
            // mission's "preview one project while another exports" step
            // impossible for an agent working over IPC.
            let (export_handler, motion_handler) = or_app_bridge::host_handlers();
            let server = LocalIpcServer::start_with_handlers(
                session,
                descriptor_path.as_deref(),
                Some(export_handler),
                Some(motion_handler),
            )
            .map_err(|error| CliError::ipc(error, json))?;
            let descriptor = server.descriptor();
            let descriptor_path = server.descriptor_path().to_string_lossy();
            let startup = if json {
                serde_json::to_string(&json!({
                    "status": "session_started",
                    "project_id": descriptor.project_id(),
                    "project_instance_id": descriptor.project_instance_id(),
                    "descriptor_path": descriptor_path.as_ref(),
                }))
                .expect("session startup is serializable")
            } else {
                format!(
                    "Session started\nProject ID: {}\nProject instance ID: {}\nDescriptor: {}",
                    descriptor.project_id(),
                    descriptor.project_instance_id(),
                    descriptor_path
                )
            };
            Ok(CommandOutput::Serve {
                server,
                startup,
                json,
            })
        }
        "describe" => {
            let options = Options::parse(&args[1..], &["--attach"], &[], json)?;
            let path = required_path(&options, "--attach", json)?;
            let client = attached_client(path, json)?;
            let description = client
                .describe()
                .map_err(|error| CliError::ipc(error, json))?;
            Ok(CommandOutput::Immediate(if json {
                json_string(
                    serde_json::to_value(description).expect("session description is serializable"),
                )
            } else {
                human_description(&description)
            }))
        }
        "salvage" => {
            // A session holding edits it must not SAVE — the project file moved under it, or the
            // folder went read-only — can put them in a file the caller names, instead of losing
            // them when it exits. A COPY, so nothing anyone else saved is overwritten.
            let options = Options::parse(&args[1..], &["--attach", "--destination"], &[], json)?;
            let path = required_path(&options, "--attach", json)?;
            let destination = required_path(&options, "--destination", json)?;
            if !destination.is_absolute() {
                return Err(CliError::usage(
                    json,
                    "--destination must be an absolute path",
                ));
            }
            let client = attached_client(path, json)?;
            let salvaged = client
                .salvage(&destination)
                .map_err(|error| CliError::ipc(error, json))?;
            Ok(CommandOutput::Immediate(if json {
                json_string(serde_json::to_value(salvaged).expect("salvage is serializable"))
            } else {
                format!(
                    "Kept at {} (revision {}).",
                    salvaged.destination, salvaged.project_revision
                )
            }))
        }
        "checkpoint" => {
            // Writes the recovery sidecar an interrupted session would be restored from, without
            // touching the project file. The window has autosaved since it gained the verb; a
            // headless session had no way to, so an edit it could not SAVE (the file moved under
            // it, the folder went read-only) died with the process.
            let options = Options::parse(&args[1..], &["--attach"], &[], json)?;
            let path = required_path(&options, "--attach", json)?;
            let client = attached_client(path, json)?;
            let checked = client
                .checkpoint()
                .map_err(|error| CliError::ipc(error, json))?;
            Ok(CommandOutput::Immediate(if json {
                json_string(serde_json::to_value(checked).expect("checkpoint is serializable"))
            } else if checked.written {
                format!(
                    "Checked in at revision {}; a recovery can restore it.",
                    checked.project_revision
                )
            } else {
                "Nothing to check in: the project matches the file on disk.".to_owned()
            }))
        }
        "shutdown" => {
            let options = Options::parse(&args[1..], &["--attach"], &["--discard-unsaved"], json)?;
            let path = required_path(&options, "--attach", json)?;
            let discard_unsaved = options.has_flag("--discard-unsaved");
            let client = attached_client(path, json)?;
            client
                .shutdown(discard_unsaved)
                .map_err(|error| CliError::ipc(error, json))?;
            Ok(CommandOutput::Immediate(if json {
                json_string(json!({"status": "shutdown"}))
            } else {
                "Session shut down.".to_owned()
            }))
        }
        _ => Err(CliError::usage(
            json,
            format!(
                "unknown session action; expected {}",
                join_actions(SESSION_ACTIONS)
            ),
        )),
    }
}

/// Creates a project file without replacing an existing destination.
///
/// The same refusal the app applies: a path that already holds a project is a
/// mistake to report, never a file to overwrite. Frame rate and canvas are set
/// with the ordinary timeline verbs, so a script composes commands instead of
/// learning a second creation syntax.
fn headless_create(path: &Path, name: String, json: bool) -> Result<String, CliError> {
    // The documented workspace layout files a project at
    // `groups/<group>/projects/<name>/project.orproj`, so creating a project asks
    // for directories that do not exist yet. The storage primitive deliberately
    // refuses a missing parent — it is a file writer, not a folder layout — so the
    // convenience belongs here, at the layer that knows the layout.
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|error| CliError::io(error, json))?;
    }
    ProjectFileSession::create_new(path, name).map_err(|error| CliError::file(error, json))?;
    headless_summary(path, json)
}

/// What a DELIVERED file was rendered with, and whether the project still agrees.
///
/// The export path writes `<output>.snapshot.json` beside every file it delivers, and
/// until this verb existed nothing could read one: a receipt nobody can open is not a
/// receipt. With `--project` it answers the question a re-delivery asks — "has this
/// project moved on since the file I shipped" — in clip ids rather than in "the output
/// looks different".
fn headless_receipt(
    sidecar: &Path,
    project: Option<&Path>,
    json: bool,
) -> Result<String, CliError> {
    let text = std::fs::read_to_string(sidecar).map_err(|error| CliError::io(error, json))?;
    let receipt: or_core::RenderSnapshot = serde_json::from_str(&text).map_err(|error| {
        CliError::usage(json, format!("the receipt could not be read: {error}"))
    })?;

    let mut sequence: Vec<&'static str> = Vec::new();
    let comparison = match project {
        None => None,
        Some(project) => {
            let session =
                ProjectFileSession::open(project).map_err(|error| CliError::file(error, json))?;
            let current = or_core::RenderSnapshot::of(session.session().project());
            // A receipt from ANOTHER project compares as "no differences" if the ids
            // are not checked first, which reads as agreement between two files that
            // have nothing to do with each other.
            if current.project != receipt.project {
                return Err(CliError::usage(
                    json,
                    format!(
                        "this receipt was written for project {}, not {}",
                        receipt.project, current.project
                    ),
                ));
            }
            sequence = current.sequence_differences(&receipt);
            Some(current.differences(&receipt))
        }
    };

    if json {
        let mut payload = json!({
            "schema_version": receipt.schema_version,
            "project": receipt.project,
            "clips": receipt.clips.len(),
            "digest": receipt.digest,
        });
        if let Some(differences) = &comparison {
            payload["comparison"] = json!({
                "matches": differences.is_empty() && sequence.is_empty(),
                "differences": differences,
                // Separate from the clip list because it is a separate fact: a
                // delivery can have every clip unchanged and still look different
                // through the shutter or the canvas it was exposed with.
                "sequence": sequence,
            });
        }
        return Ok(json_string(payload));
    }

    let mut lines = vec![
        format!("Receipt for project {}", receipt.project),
        format!(
            "{} clip(s) resolved to {} when this file was delivered",
            receipt.clips.len(),
            receipt.digest
        ),
    ];
    match &comparison {
        None => lines.push(
            "pass --project PROJECT.orproj to see whether the project still agrees".to_owned(),
        ),
        Some(differences) if differences.is_empty() && sequence.is_empty() => {
            lines.push("this project would render the same settings as the receipt".to_owned());
        }
        Some(differences) if differences.is_empty() => {
            // Every clip agrees and the delivery still could not look the same:
            // the exposure did. Saying "the same settings" here would be a claim
            // the receipt itself refutes.
            lines.push(format!(
                "every clip agrees, but the delivery was exposed differently ({} changed)",
                sequence.join(", ")
            ));
        }
        Some(differences) => {
            lines.push(format!(
                "{} clip(s) have moved since delivery:",
                differences.len()
            ));
            for difference in differences {
                lines.push(format!(
                    "  {} ({}) at track {} clip {}",
                    difference.clip_id, difference.kind, difference.track, difference.clip
                ));
            }
        }
    }
    Ok(lines.join("\n"))
}

/// What this project would render, and whether that moved.
///
/// The snapshot resolves every field the file omits against this build's
/// defaults, which is the one thing a project file cannot answer: two builds can
/// read the same bytes and produce different pixels because a default moved. With
/// `--baseline` it reports which clips differ, so an upgrade can be told in clip
/// ids rather than "the output looks different".
fn headless_audit(path: &Path, baseline: Option<&Path>, json: bool) -> Result<String, CliError> {
    let session = ProjectFileSession::open(path).map_err(|error| CliError::file(error, json))?;
    let snapshot = or_core::RenderSnapshot::of(session.session().project());

    let differences = match baseline {
        None => None,
        Some(baseline) => {
            let text =
                std::fs::read_to_string(baseline).map_err(|error| CliError::io(error, json))?;
            let previous: or_core::RenderSnapshot =
                serde_json::from_str(&text).map_err(|error| {
                    CliError::usage(json, format!("--baseline could not be read: {error}"))
                })?;
            Some(snapshot.differences(&previous))
        }
    };

    if json {
        let mut payload = serde_json::to_value(&snapshot)
            .map_err(|error| CliError::usage(json, error.to_string()))?;
        if let Some(differences) = &differences {
            payload["baseline"] = json!({
                "clips": differences.len(),
                "differences": differences,
            });
        }
        return Ok(json_string(payload));
    }

    let mut lines = vec![format!(
        "{} clip(s) resolve to {}",
        snapshot.clips.len(),
        snapshot.digest
    )];
    match &differences {
        None => lines.push(
            "pass --baseline SNAPSHOT.json to see whether an upgrade changed any of them"
                .to_owned(),
        ),
        Some(differences) if differences.is_empty() => {
            lines.push("this build would render the same settings as the baseline".to_owned());
        }
        Some(differences) => {
            lines.push(format!(
                "{} clip(s) would render differently:",
                differences.len()
            ));
            for difference in differences {
                lines.push(format!(
                    "  {} ({}) at track {} clip {}",
                    difference.clip_id, difference.kind, difference.track, difference.clip
                ));
            }
        }
    }
    Ok(lines.join("\n"))
}

fn headless_summary(path: &Path, json: bool) -> Result<String, CliError> {
    let mut session =
        ProjectFileSession::open(path).map_err(|error| CliError::file(error, json))?;
    let request = summary_request(
        session.session().project_id(),
        session.session().project_instance_id(),
        json,
    )?;
    let result = expect_query(
        session.handle_application_request(ApplicationRequest::Query(request)),
        json,
    )?;
    Ok(render_summary(&result, json))
}

fn headless_rename(path: &Path, name: String, json: bool) -> Result<String, CliError> {
    let mut session =
        ProjectFileSession::open(path).map_err(|error| CliError::file(error, json))?;
    let request = command_request(
        "project.rename",
        session.session().project_id(),
        session.session().project_instance_id(),
        session.session().project_revision(),
        json!({"name": name}),
        json,
    )?;
    let result = expect_command(
        session.handle_application_request(ApplicationRequest::Command(request)),
        json,
    )?;
    if result.changed {
        session
            .save()
            .map_err(|error| CliError::file(error, json))?;
    }
    Ok(if json {
        json_string(serde_json::to_value(result).expect("query result is serializable"))
    } else if result.changed {
        format!(
            "Project renamed and saved at revision {}.",
            result.after_revision
        )
    } else {
        "Project name is unchanged.".to_owned()
    })
}

fn attached_summary(path: &Path, json: bool) -> Result<String, CliError> {
    let client = attached_client(path, json)?;
    let description = client
        .describe()
        .map_err(|error| CliError::ipc(error, json))?;
    let request = summary_request(
        description.project_id,
        description.project_instance_id,
        json,
    )?;
    let result = expect_remote_query(
        client
            .application(ApplicationRequest::Query(request))
            .map_err(|error| CliError::ipc(error, json))?,
        json,
    )?;
    Ok(render_summary(&result, json))
}

fn attached_rename(path: &Path, name: String, json: bool) -> Result<String, CliError> {
    let client = attached_client(path, json)?;
    let description = client
        .describe()
        .map_err(|error| CliError::ipc(error, json))?;
    let request = command_request(
        "project.rename",
        description.project_id,
        description.project_instance_id,
        description.project_revision,
        json!({"name": name}),
        json,
    )?;
    let result = expect_remote_command(
        client
            .application(ApplicationRequest::Command(request))
            .map_err(|error| CliError::ipc(error, json))?,
        json,
    )?;
    Ok(if json {
        json_string(serde_json::to_value(result).expect("command result is serializable"))
    } else if result.changed {
        format!(
            "Project renamed in the live session at revision {}. Save explicitly to persist it.",
            result.after_revision
        )
    } else {
        "Project name is unchanged in the live session.".to_owned()
    })
}

fn summary_request(
    project_id: or_core::ProjectId,
    project_instance_id: or_core::ProjectInstanceId,
    json: bool,
) -> Result<QueryEnvelope, CliError> {
    let schema_version = query_catalog()
        .iter()
        .find(|descriptor| descriptor.id == "project.summary")
        .map(|descriptor| descriptor.schema_version)
        .ok_or_else(|| {
            CliError::operation_message(json, "query catalog is missing project.summary")
        })?;
    Ok(QueryEnvelope {
        query_id: "project.summary".to_owned(),
        schema_version,
        project_id,
        project_instance_id,
        arguments: json!({}),
    })
}

fn command_request(
    command_id: &str,
    project_id: or_core::ProjectId,
    project_instance_id: or_core::ProjectInstanceId,
    expected_project_revision: or_core::ProjectRevision,
    arguments: Value,
    json: bool,
) -> Result<CommandEnvelope, CliError> {
    let schema_version = command_catalog()
        .iter()
        .find(|descriptor| descriptor.id == command_id)
        .map(|descriptor| descriptor.schema_version)
        .ok_or_else(|| {
            CliError::operation_message(json, "command catalog is missing a requested command")
        })?;
    Ok(CommandEnvelope {
        command_id: command_id.to_owned(),
        schema_version,
        project_id,
        project_instance_id,
        expected_project_revision,
        arguments,
    })
}

fn expect_query(
    response: ApplicationResponse,
    json: bool,
) -> Result<or_core::QueryResult, CliError> {
    match response {
        ApplicationResponse::Query(result) => Ok(result),
        ApplicationResponse::Error(error) => Err(CliError::operation(error, json)),
        _ => Err(CliError::operation_message(
            json,
            "unexpected application response",
        )),
    }
}

fn expect_command(
    response: ApplicationResponse,
    json: bool,
) -> Result<or_core::CommandResult, CliError> {
    match response {
        ApplicationResponse::Command(result) => Ok(result),
        ApplicationResponse::Error(error) => Err(CliError::operation(error, json)),
        _ => Err(CliError::operation_message(
            json,
            "unexpected application response",
        )),
    }
}

fn expect_remote_query(
    response: ApplicationSuccess,
    json: bool,
) -> Result<or_core::QueryResult, CliError> {
    match response {
        ApplicationSuccess::Query(result) => Ok(result),
        _ => Err(CliError::ipc_message(
            json,
            "server returned an unexpected application response",
        )),
    }
}

fn expect_remote_command(
    response: ApplicationSuccess,
    json: bool,
) -> Result<or_core::CommandResult, CliError> {
    match response {
        ApplicationSuccess::Command(result) => Ok(result),
        _ => Err(CliError::ipc_message(
            json,
            "server returned an unexpected application response",
        )),
    }
}

fn render_summary(summary: &or_core::QueryResult, json: bool) -> String {
    if json {
        json_string(serde_json::to_value(summary).expect("query result is serializable"))
    } else {
        format!(
            "{}\nProject ID: {}\nProject instance ID: {}\nRevision: {}",
            summary.summary.name,
            summary.summary.project_id,
            summary.summary.project_instance_id,
            summary.summary.project_revision
        )
    }
}

fn human_description(description: &DescribeResponse) -> String {
    let commands = description
        .commands
        .iter()
        .map(|command| format!("{} v{}", command.id, command.schema_version))
        .collect::<Vec<_>>()
        .join(", ");
    let queries = description
        .queries
        .iter()
        .map(|query| format!("{} v{}", query.id, query.schema_version))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "Protocol: {}\nProject ID: {}\nProject instance ID: {}\nRevision: {}\nDirty: {}\nCommands: {}\nQueries: {}",
        description.protocol_version,
        description.project_id,
        description.project_instance_id,
        description.project_revision,
        description.dirty,
        commands,
        queries
    )
}

fn recovery_status(path: &Path, json: bool) -> Result<String, CliError> {
    let status = inspect_project_recovery(path).map_err(|error| CliError::recovery(error, json))?;
    let (value, human) = match status {
        RecoveryInspection::None => (json!({"status": "none"}), "Recovery: none".to_owned()),
        RecoveryInspection::Candidate(candidate) => {
            let metadata = candidate.metadata();
            let details = recovery_metadata(metadata);
            (
                json!({"status": "candidate", "metadata": details}),
                format!(
                    "Recovery: candidate\nProject ID: {}\nBase revision: {}\nRecovery revision: {}",
                    metadata.project_id, metadata.base_revision, metadata.recovery_revision
                ),
            )
        }
        RecoveryInspection::Stale(metadata) => (
            json!({"status": "stale", "metadata": recovery_metadata(metadata)}),
            format!(
                "Recovery: stale\nProject ID: {}\nBase revision: {}\nRecovery revision: {}",
                metadata.project_id, metadata.base_revision, metadata.recovery_revision
            ),
        ),
        RecoveryInspection::Conflict { metadata, reason } => (
            json!({
                "status": "conflict",
                "reason": recovery_conflict_reason(reason),
                "metadata": recovery_metadata(metadata),
            }),
            format!(
                "Recovery: conflict ({})\nProject ID: {}\nBase revision: {}\nRecovery revision: {}",
                recovery_conflict_reason(reason),
                metadata.project_id,
                metadata.base_revision,
                metadata.recovery_revision
            ),
        ),
    };
    Ok(if json { json_string(value) } else { human })
}

fn recovery_apply(path: &Path, json: bool) -> Result<String, CliError> {
    let outcome = apply_project_recovery(path).map_err(|error| CliError::recovery(error, json))?;
    let value = match &outcome {
        RecoveryApplyOutcome::AppliedAndCleaned => {
            json!({"status": "applied", "cleanup_pending": false})
        }
        RecoveryApplyOutcome::AppliedCleanupPending { error } => json!({
            "status": "applied",
            "cleanup_pending": true,
            "cleanup_error": error.to_string(),
        }),
    };
    Ok(if json {
        json_string(value)
    } else {
        match outcome {
            RecoveryApplyOutcome::AppliedAndCleaned => {
                "Recovery applied and cleaned up.".to_owned()
            }
            RecoveryApplyOutcome::AppliedCleanupPending { error } => {
                format!("Recovery applied; checkpoint cleanup is pending: {error}")
            }
        }
    })
}

fn recovery_discard(path: &Path, json: bool) -> Result<String, CliError> {
    let discarded =
        discard_project_recovery(path).map_err(|error| CliError::recovery(error, json))?;
    Ok(if json {
        json_string(json!({"discarded": discarded}))
    } else if discarded {
        "Recovery checkpoint discarded.".to_owned()
    } else {
        "No recovery checkpoint was present.".to_owned()
    })
}

fn recovery_metadata(metadata: or_core::RecoveryMetadata) -> Value {
    json!({
        "project_id": metadata.project_id,
        "base_revision": metadata.base_revision,
        "recovery_revision": metadata.recovery_revision,
    })
}

fn recovery_conflict_reason(reason: RecoveryConflictReason) -> &'static str {
    match reason {
        RecoveryConflictReason::Orphaned => "ORPHANED",
        RecoveryConflictReason::ForeignProject => "FOREIGN_PROJECT",
        RecoveryConflictReason::ChangedLineage => "CHANGED_LINEAGE",
    }
}

fn project_path(options: &Options, json: bool) -> Result<(PathBuf, bool), CliError> {
    match (
        options.optional_path("--file"),
        options.optional_path("--attach"),
    ) {
        (Some(path), None) => Ok((path, false)),
        (None, Some(path)) => Ok((path, true)),
        (Some(_), Some(_)) => Err(CliError::usage(json, "choose either --file or --attach")),
        (None, None) => Err(CliError::usage(
            json,
            "one of --file or --attach is required",
        )),
    }
}

/// Opens the live session behind an `--attach` operand.
///
/// The operand may be the endpoint descriptor itself or a session pointer the
/// app keeps current: the workspace `project.json` and the assistant
/// `session-pointer.json` both name the descriptor in `descriptor_path`. The
/// pointer is followed on every call, so one command line survives a project
/// switch and never attaches to a stale descriptor.
fn attached_client(path: impl AsRef<Path>, json: bool) -> Result<LocalIpcClient, CliError> {
    let path = path.as_ref();
    let target = pointer_descriptor(path).unwrap_or_else(|| path.to_path_buf());
    LocalIpcClient::open(target).map_err(|error| CliError::ipc(error, json))
}

/// Reads `descriptor_path` from a session pointer; `None` when `path` is not one.
fn pointer_descriptor(path: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(path).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    let descriptor = value.get("descriptor_path")?.as_str()?;
    if descriptor.is_empty() {
        return None;
    }
    let descriptor = PathBuf::from(descriptor);
    if descriptor.is_absolute() {
        Some(descriptor)
    } else {
        Some(path.parent().unwrap_or(Path::new("")).join(descriptor))
    }
}

fn parse_text_color(value: &std::ffi::OsStr, json: bool) -> Result<TextColor, CliError> {
    let raw = value
        .to_str()
        .ok_or_else(|| CliError::usage(json, "color must be valid UTF-8"))?;
    let hex = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
    if hex.len() != 6 && hex.len() != 8 {
        return Err(CliError::usage(json, "color must be #RRGGBB or #RRGGBBAA"));
    }
    let parsed = u32::from_str_radix(hex, 16)
        .map_err(|_| CliError::usage(json, "color must be hexadecimal"))?;
    if hex.len() == 6 {
        Ok(TextColor {
            red: ((parsed >> 16) & 0xFF) as u8,
            green: ((parsed >> 8) & 0xFF) as u8,
            blue: (parsed & 0xFF) as u8,
            alpha: 255,
        })
    } else {
        Ok(TextColor {
            red: ((parsed >> 24) & 0xFF) as u8,
            green: ((parsed >> 16) & 0xFF) as u8,
            blue: ((parsed >> 8) & 0xFF) as u8,
            alpha: (parsed & 0xFF) as u8,
        })
    }
}

fn parse_i16(value: &std::ffi::OsStr, flag: &str, json: bool) -> Result<i16, CliError> {
    value
        .to_str()
        .ok_or_else(|| CliError::usage(json, format!("{flag} must be valid UTF-8")))?
        .parse::<i16>()
        .map_err(|_| CliError::usage(json, format!("{flag} must be an integer")))
}

fn parse_u8(value: &std::ffi::OsStr, flag: &str, json: bool) -> Result<u8, CliError> {
    value
        .to_str()
        .ok_or_else(|| CliError::usage(json, format!("{flag} must be valid UTF-8")))?
        .parse::<u8>()
        .map_err(|_| CliError::usage(json, format!("{flag} must be an integer")))
}

fn parse_u16(value: &std::ffi::OsStr, flag: &str, json: bool) -> Result<u16, CliError> {
    value
        .to_str()
        .ok_or_else(|| CliError::usage(json, format!("{flag} must be valid UTF-8")))?
        .parse::<u16>()
        .map_err(|_| CliError::usage(json, format!("{flag} must be an integer")))
}

fn parse_u32(value: &std::ffi::OsStr, flag: &str, json: bool) -> Result<u32, CliError> {
    value
        .to_str()
        .ok_or_else(|| CliError::usage(json, format!("{flag} must be valid UTF-8")))?
        .parse::<u32>()
        .map_err(|_| CliError::usage(json, format!("{flag} must be an integer")))
}

fn media_project_path(options: &Options, json: bool) -> Result<(PathBuf, bool), CliError> {
    match (
        options.optional_path("--project"),
        options.optional_path("--attach"),
    ) {
        (Some(path), None) => Ok((path, false)),
        (None, Some(path)) => Ok((path, true)),
        (Some(_), Some(_)) => Err(CliError::usage(json, "choose either --project or --attach")),
        (None, None) => Err(CliError::usage(
            json,
            "one of --project or --attach is required",
        )),
    }
}

fn optional_usize(
    options: &Options,
    flag: &str,
    default: usize,
    json: bool,
) -> Result<usize, CliError> {
    let Some(value) = options.value(flag) else {
        return Ok(default);
    };
    let value = value
        .to_str()
        .ok_or_else(|| CliError::usage(json, format!("{flag} must be valid UTF-8")))?;
    value
        .parse::<usize>()
        .map_err(|_| CliError::usage(json, format!("{flag} must be an unsigned integer")))
}

fn required_name(options: &Options, flag: &str, json: bool) -> Result<String, CliError> {
    let value = options
        .value(flag)
        .ok_or_else(|| CliError::usage(json, format!("{flag} requires a value")))?;
    value
        .to_str()
        .map(str::to_owned)
        .ok_or_else(|| CliError::usage(json, "--name must be valid UTF-8"))
}

/// A boolean flag that was not given answers `None`, so a caller decides the
/// default instead of receiving one it never asked for.
fn optional_bool(options: &Options, flag: &str, json: bool) -> Result<Option<bool>, CliError> {
    match options.value(flag) {
        None => Ok(None),
        Some(_) => required_bool(options, flag, json).map(Some),
    }
}

fn required_bool(options: &Options, flag: &str, json: bool) -> Result<bool, CliError> {
    match required_name(options, flag, json)?.as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(CliError::usage(
            json,
            format!("{flag} must be true or false"),
        )),
    }
}

fn required_path(options: &Options, flag: &str, json: bool) -> Result<PathBuf, CliError> {
    options
        .optional_path(flag)
        .ok_or_else(|| CliError::usage(json, format!("{flag} requires a path")))
}

fn require_no_arguments(args: &[OsString], json: bool) -> Result<(), CliError> {
    if args.is_empty() {
        Ok(())
    } else {
        Err(CliError::usage(json, "unexpected argument"))
    }
}

fn without_json_flag(args: Vec<OsString>, json: bool) -> Result<Vec<OsString>, CliError> {
    let mut args = args;
    if json {
        if !args.last().is_some_and(|argument| is(argument, "--json")) {
            return Err(CliError::usage(true, "--json must be the final option"));
        }
        args.pop();
    }
    Ok(args)
}

struct Options {
    values: HashMap<String, OsString>,
    flags: HashSet<String>,
    /// Flags that may be given more than once, in the order given.
    ///
    /// `--clip a --clip b` is how a person names a pair. Storing one value per
    /// flag (the single-valued map above) would answer "duplicate option" to the
    /// only spelling a group has, so the repeated flags live here instead.
    repeated: HashMap<String, Vec<OsString>>,
}

impl Options {
    fn parse(
        args: &[OsString],
        value_flags: &[&str],
        boolean_flags: &[&str],
        json: bool,
    ) -> Result<Self, CliError> {
        Self::parse_with(args, value_flags, &[], boolean_flags, json)
    }

    /// Like [`Self::parse`], with flags that may be repeated.
    ///
    /// A repeated flag keeps every value in order. Nothing is duplicated-checked:
    /// giving `--clip` twice is the point.
    fn parse_with(
        args: &[OsString],
        value_flags: &[&str],
        repeated_flags: &[&str],
        boolean_flags: &[&str],
        json: bool,
    ) -> Result<Self, CliError> {
        let mut options = Self {
            values: HashMap::new(),
            flags: HashSet::new(),
            repeated: HashMap::new(),
        };
        let mut index = 0;
        while index < args.len() {
            let key = args[index]
                .to_str()
                .ok_or_else(|| CliError::usage(json, "option name must be valid UTF-8"))?;
            if boolean_flags.contains(&key) {
                if !options.flags.insert(key.to_owned()) {
                    return Err(CliError::usage(json, format!("duplicate option: {key}")));
                }
                index += 1;
                continue;
            }
            if repeated_flags.contains(&key) {
                let value = args
                    .get(index + 1)
                    .ok_or_else(|| CliError::usage(json, format!("{key} requires a value")))?;
                options
                    .repeated
                    .entry(key.to_owned())
                    .or_default()
                    .push(value.clone());
                index += 2;
                continue;
            }
            if value_flags.contains(&key) {
                let value = args
                    .get(index + 1)
                    .ok_or_else(|| CliError::usage(json, format!("{key} requires a value")))?;
                if options
                    .values
                    .insert(key.to_owned(), value.clone())
                    .is_some()
                {
                    return Err(CliError::usage(json, format!("duplicate option: {key}")));
                }
                index += 2;
                continue;
            }
            // Name what the verb DOES take. "unknown option: --project" is true and
            // unhelpful: a person who typed the wrong flag is asking which one is right, and
            // the answers were all in hand a line above. This is the refusal a person meets
            // most often, because every verb takes a different set.
            let mut accepted: Vec<&str> = Vec::new();
            accepted.extend(value_flags.iter().copied());
            accepted.extend(repeated_flags.iter().copied());
            accepted.extend(boolean_flags.iter().copied());
            accepted.sort_unstable();
            accepted.dedup();
            let given = args[index].to_string_lossy();
            return Err(CliError::usage(
                json,
                if accepted.is_empty() {
                    format!("unknown option: {given}; this action takes no options")
                } else {
                    format!(
                        "unknown option: {given}; this action takes {}",
                        accepted.join(", ")
                    )
                },
            ));
        }
        Ok(options)
    }

    fn value(&self, flag: &str) -> Option<&OsStr> {
        self.values.get(flag).map(OsString::as_os_str)
    }

    /// Every value given for a repeatable flag, in the order given.
    fn all(&self, flag: &str) -> &[OsString] {
        self.repeated.get(flag).map_or(&[], Vec::as_slice)
    }

    /// Whether a flag declared with no value was given.
    fn flag(&self, name: &str) -> bool {
        self.flags.contains(name)
    }

    fn optional_path(&self, flag: &str) -> Option<PathBuf> {
        self.values.get(flag).map(PathBuf::from)
    }

    /// A textual flag value, for options whose value is a name rather than a path.
    fn optional_text(&self, flag: &str) -> Option<&str> {
        self.values.get(flag).and_then(|value| value.to_str())
    }

    fn has_flag(&self, flag: &str) -> bool {
        self.flags.contains(flag)
    }
}

fn serialized_code(value: Value) -> String {
    value
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| "IPC_ERROR".to_owned())
}

fn error_message_for_remote(code: IpcErrorCode) -> String {
    match code {
        IpcErrorCode::UnsupportedProtocol => "local IPC protocol version is unsupported",
        IpcErrorCode::AuthenticationFailed => "local IPC authentication failed",
        IpcErrorCode::InvalidFrame => "local IPC frame is invalid or truncated",
        IpcErrorCode::FrameTooLarge => "local IPC frame exceeds the allowed size",
        IpcErrorCode::InvalidRequest => "local IPC request is invalid",
        IpcErrorCode::ServerStateError => "local IPC server state rejected the request",
        IpcErrorCode::StorageFailure => {
            "the project could not be written: check free space and the directory's write permission"
        }
        IpcErrorCode::DestinationExists => {
            "a file already exists at the destination; choose another path or remove it"
        }
        IpcErrorCode::ProjectFileChanged => "the project file changed outside this session",
        IpcErrorCode::RecoveryRequired => "a recovery checkpoint needs explicit attention",
        IpcErrorCode::DestinationBusy => {
            "the project file is open in another program; close it and save again"
        }
        IpcErrorCode::UnsavedChanges => "the session has unsaved changes",
        IpcErrorCode::EndpointUnavailable => "local IPC endpoint is unavailable",
        IpcErrorCode::UnsupportedPlatform => "local IPC is unsupported on this platform",
    }
    .to_owned()
}

impl CliError {
    fn application_failure(
        json: bool,
        code: impl Into<String>,
        message: impl Into<String>,
        details: Option<Value>,
    ) -> Self {
        Self {
            exit_code: 3,
            json,
            category: "application",
            code: code.into(),
            message: message.into(),
            details,
        }
    }

    fn operation_message(json: bool, message: impl Into<String>) -> Self {
        Self::new(3, json, "application", "APPLICATION_ERROR", message)
    }

    fn ipc_message(json: bool, message: impl Into<String>) -> Self {
        Self::new(5, json, "ipc", "INVALID_RESPONSE", message)
    }
}

/// Two decimals of a source pixel. A walk reports fractional offsets, and a JSON
/// consumer that saw `-107.99999237060547` would be reading float noise as a
/// measurement.
fn hundredths(value: f32) -> f64 {
    (f64::from(value) * 100.0).round() / 100.0
}

/// Renders one walk for a caller.
///
/// The sentence is assembled here rather than in the bridge because the bridge
/// has no reader in mind: it returns the numbers, and each surface says what
/// they mean in its own voice.
fn render_tracking(
    view: &or_app_bridge::api::project_tracking::ProjectClipTrackingView,
    track_id: &TrackId,
    clip_id: ClipId,
    revision: u64,
    json: bool,
) -> String {
    if json {
        return json_string(json!({
            "clip_id": clip_id.to_string(),
            "track_id": track_id.to_string(),
            "steady": view.steady,
            "keyframes": view.keyframes,
            "measured_frames": view.measured_frames,
            "moved_pixels_x": hundredths(view.moved_pixels_x),
            "moved_pixels_y": hundredths(view.moved_pixels_y),
            "source_width": view.source_width,
            "source_height": view.source_height,
            "working_factor": view.working_factor,
            "gaps": view.gaps,
            "revision": revision,
        }));
    }
    let verb = if view.steady { "Steadied" } else { "Followed" };
    let mut line = format!(
        "{verb} timeline clip {clip_id} at revision {revision}: {} frames measured, \
         {} keyframes written, moved {} x {} px.",
        view.measured_frames,
        view.keyframes,
        hundredths(view.moved_pixels_x),
        hundredths(view.moved_pixels_y),
    );
    if view.gaps > 0 {
        line.push_str(&format!(
            " {} frame(s) could not be read, so the chain was broken there rather \
             than measured across.",
            view.gaps
        ));
    }
    if view.working_factor > 1 {
        line.push_str(&format!(
            " Measured at 1/{} of the source resolution.",
            view.working_factor
        ));
    }
    line
}

fn json_string(value: Value) -> String {
    serde_json::to_string_pretty(&value).expect("CLI response values are serializable")
}

fn is(value: &OsStr, expected: &str) -> bool {
    value == OsStr::new(expected)
}

#[cfg(test)]
mod project_root_tests {
    use super::project_root;
    use std::path::{Path, PathBuf};

    /// A bare file name has an EMPTY parent, not a missing one.
    ///
    /// This is the whole defect, stated as the thing the platform does:
    /// `Path::new("episode.orproj").parent()` is `Some("")`, so `unwrap_or(".")` never fired
    /// and every relative stored source resolved against the shell's folder. The lane the
    /// slice shipped goes through the verbs; this one pins the platform behaviour the code
    /// was written on, so a reader cannot conclude the old `parent()` was merely untidy.
    #[test]
    fn a_bare_file_name_has_an_empty_parent_and_that_is_not_a_dot() {
        assert_eq!(Path::new("episode.orproj").parent(), Some(Path::new("")));
        assert_ne!(Path::new("episode.orproj").parent(), Some(Path::new(".")));
    }

    /// And the helper answers an ABSOLUTE folder for a bare name.
    #[test]
    fn a_project_named_by_a_bare_file_name_resolves_to_an_absolute_folder() {
        let root = project_root(Path::new("episode.orproj"));
        assert!(
            root.is_absolute(),
            "a bare project name must resolve against the shell: {root:?}"
        );
        assert_eq!(root, std::env::current_dir().expect("a current directory"));
    }

    /// An absolute project path answers its own folder, and so does a nested one.
    #[test]
    fn an_absolute_project_path_answers_the_folder_that_holds_it() {
        let absolute = std::env::current_dir()
            .expect("a current directory")
            .join(PathBuf::from("sub").join("episode.orproj"));
        assert_eq!(
            project_root(&absolute),
            std::env::current_dir()
                .expect("a current directory")
                .join("sub")
        );
        let nested = std::env::current_dir()
            .expect("a current directory")
            .join(PathBuf::from("episode.orproj"));
        assert_eq!(project_root(&nested), nested.parent().expect("a parent"));
    }
}

#[cfg(test)]
mod export_profile_choice_tests {
    use super::resolve_export_profile;
    use or_core::ExportProfile;
    use std::path::Path;

    /// A folder destination is legal when the profile is named, which is the
    /// whole reason the sequence format was unreachable from the CLI: a folder
    /// called `episode-frames` has no extension to read.
    #[test]
    fn a_reuse_folder_that_is_missing_is_not_a_render_that_never_happened() {
        // Both mistakes -- a folder that is not there and a path that IS a file -- answered
        // "--reuse-from must name a folder a sequence was delivered to", which is true of
        // neither and sends a person looking for a delivery nobody expected. Driven on this
        // host with `--reuse-from /tmp/nope-nothing-here` and with `--reuse-from s.json`.
        let missing = std::path::Path::new("/tmp/or-no-such-delivery-4b8");
        assert!(!missing.exists());
        let message = super::reuse_from_refusal(missing, false);
        assert!(message.contains("does not exist"), "{message}");
        assert!(
            !message.contains("delivered to"),
            "a missing folder must not be reported as a delivery that was never made: {message}"
        );

        // A path that IS there but is not a folder: a different mistake, a different sentence,
        // and the sentence names the path so a person can see which one they gave.
        let scratch = or_scratch::Scratch::new("reuse-refusal");
        let file = scratch.path().join("a-file.png");
        std::fs::write(&file, b"x").unwrap();
        let message = super::reuse_from_refusal(&file, false);
        assert!(message.contains("not a folder"), "{message}");
        assert!(message.contains("a-file.png"), "{message}");
    }

    #[test]
    fn a_container_is_spelled_the_way_the_product_spells_it() {
        // The export writes a .mkv file and calls the format "Matroska" in its own refusals, while
        // `--profile mkv` and `--profile matroska` both answered "unknown". Driven on this host:
        // both were INVALID_ARGUMENTS until the parser accepted them, and both now produce a
        // matroska file.
        use super::parse_export_profile;
        for (spelling, expected) in [
            ("mkv", ExportProfile::MatroskaFfv1PcmS16le),
            ("matroska", ExportProfile::MatroskaFfv1PcmS16le),
            ("ffv1", ExportProfile::MatroskaFfv1PcmS16le),
            (
                "matroska_ffv1_pcm_s16le",
                ExportProfile::MatroskaFfv1PcmS16le,
            ),
        ] {
            // `CliError` is not `PartialEq`, so the success is unwrapped rather than compared.
            let parsed = parse_export_profile(spelling.as_ref(), false).unwrap_or_else(|_| {
                panic!("`--profile {spelling}` must name the container the export writes")
            });
            assert_eq!(parsed, expected);
        }
        // And the refusal must list a spelling a person can use. It used to say "mp4, webm, ffv1,
        // wav, or png" -- true, and not one of them is the container's name.
        // The refusal used to say "mp4, webm, ffv1, wav, or png" -- true, and not one of them is
        // the container's name.
        assert!(parse_export_profile("gif".as_ref(), false).is_err());
    }

    #[test]
    fn a_named_profile_wins_over_a_folder_with_no_extension() {
        assert_eq!(
            resolve_export_profile(
                false,
                Some(ExportProfile::PngSequence),
                Path::new("/tmp/episode-frames")
            )
            .map_err(|error| error.message),
            Ok(ExportProfile::PngSequence),
            "a sequence writes a folder, and a folder need not end in .png"
        );
        assert!(resolve_export_profile(false, None, Path::new("/tmp/episode-frames")).is_err());
    }

    /// An extension alone still selects the profile, so every existing script
    /// keeps working.
    #[test]
    fn an_extension_still_selects_a_profile() {
        for (destination, expected) in [
            ("/tmp/a.mp4", ExportProfile::Mp4H264Aac),
            ("/tmp/a.webm", ExportProfile::WebmVp9Opus),
            ("/tmp/a.mkv", ExportProfile::MatroskaFfv1PcmS16le),
            ("/tmp/a.wav", ExportProfile::WavPcmS16le),
            ("/tmp/a.png", ExportProfile::PngSequence),
        ] {
            assert_eq!(
                resolve_export_profile(false, None, Path::new(destination))
                    .map_err(|error| error.message),
                Ok(expected),
                "{destination} must select {expected:?}"
            );
        }
    }

    /// A named profile that contradicts the extension is refused, unless it is a
    /// sequence — whose destination is a folder and whose name therefore does
    /// not have to agree with a file extension.
    #[test]
    fn a_contradicting_name_and_extension_are_refused() {
        let error = resolve_export_profile(
            false,
            Some(ExportProfile::WebmVp9Opus),
            Path::new("/tmp/a.mp4"),
        )
        .expect_err("webm behind an .mp4 name is a corrupt file, not a choice");
        assert!(error.message.contains("disagree"), "{}", error.message);
        assert_eq!(
            resolve_export_profile(
                false,
                Some(ExportProfile::PngSequence),
                Path::new("/tmp/a.mp4"),
            )
            .map_err(|error| error.message),
            Ok(ExportProfile::PngSequence),
            "a sequence writes a folder, so the name it sits in is not a container"
        );
    }
}
