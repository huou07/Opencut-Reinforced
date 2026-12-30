use std::path::PathBuf;

use super::media_artifact_config::{MediaArtifactPool, create_shared_media_artifact_service};
#[cfg(target_os = "android")]
use crate::android_media_io::capability_for;
use crate::api::timeline::{
    ProjectCompositionDependencyView, ProjectCompositionRefreshView, ProjectCompositionView,
};
use crate::frb_generated::StreamSink;
use crate::preview::PreviewRuntime;
use crate::transcription::TranscriptionService;
use flutter_rust_bridge::frb;
use or_core::{
    ApplicationRequest, ApplicationResponse, AudioSettings, CacheArtifactKind, CaptionFileFormat,
    ClipContent, ClipId, ClipSettings, CommandEnvelope, CompositionSourceKind, CompositionState,
    CompressorSettings, EchoSettings, EffectReference, EqSettings, ExportRequest, ExportResponse,
    FontIdentity, ImportedCaption, JobId, JobSnapshot, KeyframeTrack, MediaArtifactEvent,
    MediaArtifactEventState, MediaArtifactRequest, MediaArtifactRequestState, MediaId, MediaItem,
    MediaStreamMetadata, OperationError, OperationErrorCode, ProjectFileSession, ProjectId,
    ProjectInstanceId, ProjectRecoveryError, ProjectRevision, ProjectSession, QueryEnvelope,
    QueryResult, RationalRate, RationalTime, RecoveryApplyOutcome, RecoveryConflictReason,
    RecoveryInspection, TextAlignment, TextColor, TextFormatting, TextWeight, TimelineClipPageV2,
    TimelineClipState, TimelineMarkerPage, TimelineMarkerState, TimelineSnapMovingAnchor,
    TimelineSnapOperation, TimelineSnapResult, TimelineSnapTargetKind, TimelineTrackSummaryV2,
    TrackId, TrackKind, TranscriptionFailure, TranscriptionJobView, TranscriptionProposalView,
    TranscriptionRequest, TranscriptionResponse, TranscriptionSegmentView, TransitionEasing,
    TransitionKind, TransitionReference, VisualSettings, apply_project_recovery,
    discard_project_recovery, encode_caption_file, inspect_project_recovery, parse_caption_file,
    prepare_media_import, prepare_media_import_with_probe,
};
#[cfg(target_os = "android")]
use or_core::{MediaSourceRef, prepare_media_import_from_probe};
use or_ipc::{
    ExportRequestHandler, LiveProjectHost, LiveProjectHostError, MotionMaterializeHandler,
    ProjectHostEvent, ProjectHostEventKind, TranscriptionRequestHandler,
};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
    str::FromStr,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
};

pub use super::views::*;

/// Rust-owned opaque handle; it is the only bridge path to the live project host.
#[frb(opaque)]
pub struct ProjectHostHandle {
    pub(crate) host: LiveProjectHost,
    /// The file this handle was opened from, so a surface can read the artefacts
    /// that live BESIDE it — the composition ledger and the export sidecars. A
    /// bridge method cannot ask a `LiveProjectHost` for a path: the host speaks
    /// queries, and a query answers about content rather than about the filesystem.
    pub(crate) project_path: std::path::PathBuf,
    pub(crate) media_artifact_service: Option<std::sync::Arc<MediaArtifactPool>>,
    pub(crate) transcription_service: Option<Arc<TranscriptionService>>,
    pub(crate) preview_runtime: Arc<PreviewRuntime>,
    /// The embedded web surface, when this build has one and the person has used
    /// it. A handle that never started the surface carries a stopped slot, so the
    /// Settings row has something to read.
    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
    pub(crate) web_surface: std::sync::Mutex<super::web_surface::WebSurfaceSlot>,
}

/// Sigil for the one live host of a project path inside this process.
static OPEN_PROJECTS: std::sync::OnceLock<std::sync::Mutex<HashMap<PathBuf, ProjectHostHandle>>> =
    std::sync::OnceLock::new();

fn project_key(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| {
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join(path)
        }
    })
}

/// Registers the one live host for a project so both surfaces reach the same
/// session. The browser and the desktop tab are two views of one document, not
/// two holders of one file: two sessions would each validate against their own
/// stale base and the second save would silently overwrite the first.
///
/// Returns false and leaves the existing owner in place when another live host
/// already owns the path — a second owner is never registered over the first.
fn register_open_project(handle: &ProjectHostHandle) -> bool {
    let key = project_key(&handle.project_path);
    let Ok(mut open) = OPEN_PROJECTS
        .get_or_init(|| std::sync::Mutex::new(HashMap::new()))
        .lock()
    else {
        return false;
    };
    if let Some(existing) = open.get(&key)
        && existing.host.describe().is_ok()
    {
        return false;
    }
    open.insert(key, handle.clone());
    true
}

/// Refuses a second owner for a canonical project path inside this process.
///
/// The 2026-12-21 incident: two hosts (desktop + web surface) held the same
/// path, each with its own saved base; once one saved, the other's save and
/// autosave were refused with `PROJECT_FILE_CHANGED` for the rest of the run.
fn owner_already_open_error(path: &Path) -> ProjectBridgeError {
    ProjectBridgeError {
        code: "PROJECT_ALREADY_OPEN".to_owned(),
        message: format!(
            "Another OR window already owns this project ({}). Close it there first, \
             or use that window.",
            path.display()
        ),
    }
}

/// The live host for this path, when this process already has one.
///
/// A closed or poisoned host is dropped from the registry here, so a path that
/// was closed on one surface reopens from disk on the other instead of handing
/// back a session that answers `SessionClosing` forever.
pub(crate) fn shared_project_handle(path: &Path) -> Option<ProjectHostHandle> {
    let candidate = OPEN_PROJECTS
        .get()
        .and_then(|registry| registry.lock().ok())
        .and_then(|open| open.get(&project_key(path)).cloned());
    let handle = candidate?;
    if handle.host.describe().is_err() {
        unregister_open_project(path);
        return None;
    }
    Some(handle)
}

pub(crate) fn unregister_shared_project(path: &Path) {
    unregister_open_project(path);
}

fn unregister_open_project(path: &Path) {
    if let Some(registry) = OPEN_PROJECTS.get()
        && let Ok(mut open) = registry.lock()
    {
        open.remove(&project_key(path));
    }
}

/// The composition links beside one project, judged by their sources alone.
///
/// A free function rather than a method body so the states are assertable without a
/// live host: a host owns a project lock, and a lane that needs one to ask "does a
/// missing source read as missing" tests the host instead of the answer.
///
/// `#[cfg(test)]` because the PRODUCT never asks this question: it always knows the
/// project's media, and a build that called this one would be a build that never
/// reported a detached render. It stays as the fixture's baseline — the "cannot look"
/// answer — which is what one of the lanes below asserts against.
#[cfg(test)]
fn compositions_for(
    project_path: &std::path::Path,
) -> Result<Vec<ProjectCompositionView>, ProjectBridgeError> {
    compositions_against(project_path, None)
}

/// The same answer, checked against the media the project actually holds.
///
/// `media` is `None` when the caller cannot read the project. The two are separate
/// functions rather than one with a default so that every call site STATES which
/// question it is asking: a bridge method that quietly passed `None` would be a build
/// that never reports a detached render, and one that passed an empty set on a read
/// failure would report every render as detached at once.
fn compositions_against(
    project_path: &std::path::Path,
    media: Option<&std::collections::HashSet<String>>,
) -> Result<Vec<ProjectCompositionView>, ProjectBridgeError> {
    let root = project_path
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."));
    let ledger =
        or_core::load_ledger(&root.join(or_core::COMPOSITION_LEDGER_FILE)).map_err(|error| {
            ProjectBridgeError {
                code: "COMPOSITION_LEDGER_UNREADABLE".to_owned(),
                message: error.message().to_owned(),
            }
        })?;
    Ok(ledger
        .statuses_in_project(root, media)
        .into_iter()
        .filter_map(|status| {
            ledger.link(&status.id).map(|link| ProjectCompositionView {
                id: status.id,
                media_id: link.media_id().to_owned(),
                source_kind: link.source_kind().wire_name().to_owned(),
                source: link.source().to_owned(),
                output: link.output().to_owned(),
                state: status.state.wire_name().to_owned(),
                detail: status.detail,
                dependencies: link.dependencies().len() as u32,
                auto_refresh: link.auto_refresh(),
            })
        })
        .collect())
}

/// The ledger's stat-based fingerprint, read beside the project.
///
/// A free function for the same reason the other three are: the answer is about a
/// folder, and a lane that needed a live host to ask "does an edited image change the
/// number" would be testing the host.
fn compositions_fingerprint(project_path: &std::path::Path) -> Result<u64, ProjectBridgeError> {
    let root = project_path
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."));
    let ledger =
        or_core::load_ledger(&root.join(or_core::COMPOSITION_LEDGER_FILE)).map_err(|error| {
            ProjectBridgeError {
                code: "COMPOSITION_LEDGER_UNREADABLE".to_owned(),
                message: error.message().to_owned(),
            }
        })?;
    Ok(ledger.fingerprint(root))
}

/// The files one link reads beside its source, and which of them moved.
///
/// An unknown id is an EMPTY list rather than an error: a link removed between the
/// panel's read and the click is a row that has gone, and a caller that had to tell
/// "no id" from "no dependencies" would need a second call to find out.
fn compositions_dependencies(
    project_path: &std::path::Path,
    id: &str,
) -> Result<Vec<ProjectCompositionDependencyView>, ProjectBridgeError> {
    let root = project_path
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."));
    let ledger =
        or_core::load_ledger(&root.join(or_core::COMPOSITION_LEDGER_FILE)).map_err(|error| {
            ProjectBridgeError {
                code: "COMPOSITION_LEDGER_UNREADABLE".to_owned(),
                message: error.message().to_owned(),
            }
        })?;
    let Some(link) = ledger.link(id) else {
        return Ok(Vec::new());
    };
    let (changed, missing) = link.dependency_states(root);
    Ok(link
        .dependencies()
        .iter()
        .map(|dependency| ProjectCompositionDependencyView {
            path: dependency.path().to_owned(),
            digest: dependency.digest().to_owned(),
            changed: changed.iter().any(|path| path == dependency.path()),
            missing: missing.iter().any(|path| path == dependency.path()),
        })
        .collect())
}

/// Re-renders one link, through the same materialiser a first render uses.
///
/// The work is the CLI verb's work, in the module the window already reaches rather than
/// in a second implementation: a button that rendered by a different path would be a
/// second way to produce a file the ledger describes, and the two would drift. The order
/// below is the whole correctness of it — render, then re-read the source, then recompute
/// the digest and the dependencies, then record. A step skipped leaves the row answering
/// about inputs the file was not rendered from.
fn compositions_refresh(
    project_path: &std::path::Path,
    id: &str,
    media: Option<&std::collections::HashSet<String>>,
) -> Result<ProjectCompositionRefreshView, ProjectBridgeError> {
    compositions_refresh_told(project_path, id, media, None, None)
}

/// The same refresh, told about each frame and given a way to be stopped.
///
/// `sink` is `None` for every existing caller, so a refresh nobody is watching behaves exactly as
/// before. A caller that IS watching — the job a row's own render button starts — passes the
/// progress reporter and cancellation flag of its `JobContext`, so the row can draw a bar and the
/// person can stop it. One implementation, because a second one would be a second set of rules
/// about digests, dependency reads and ledger writes.
pub(crate) fn compositions_refresh_told(
    project_path: &std::path::Path,
    id: &str,
    media: Option<&std::collections::HashSet<String>>,
    sink: Option<crate::api::motion::MaterializationSink<'_>>,
    generation: Option<or_core::AiVideoGenerationSettings>,
) -> Result<ProjectCompositionRefreshView, ProjectBridgeError> {
    let root = project_path
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."));
    let mut ledger =
        or_core::load_ledger(&root.join(or_core::COMPOSITION_LEDGER_FILE)).map_err(|error| {
            ProjectBridgeError {
                code: "COMPOSITION_LEDGER_UNREADABLE".to_owned(),
                message: error.message().to_owned(),
            }
        })?;
    let status = ledger
        .status_of_in_project(id, root, media)
        .ok_or_else(|| ProjectBridgeError {
            code: "COMPOSITION_NOT_FOUND".to_owned(),
            message: format!("no composition link has the id {id}"),
        })?;
    let state = status.state.wire_name().to_owned();
    let link = ledger
        .link(id)
        .ok_or_else(|| ProjectBridgeError {
            code: "COMPOSITION_NOT_FOUND".to_owned(),
            message: format!("no composition link has the id {id}"),
        })?
        .clone();
    let recorded_render = link.render();
    let render = match generation {
        Some(settings) => or_core::CompositionRender {
            frame_rate_numerator: settings.frame_rate.numerator(),
            frame_rate_denominator: settings.frame_rate.denominator(),
            width: settings.width,
            height: settings.height,
        },
        None => recorded_render,
    };
    let render_moved = render != recorded_render;
    if status.state != CompositionState::Stale && !render_moved {
        return Ok(ProjectCompositionRefreshView {
            id: id.to_owned(),
            rendered: false,
            refusal: status.state.refresh_refusal(&status.detail),
            state,
            output: String::new(),
            frame_count: 0,
            bytes_written: 0,
        });
    }
    let source = link.resolved_source(root);
    let output = link.resolved_output(root);
    let title = source
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let view = match (link.source_kind(), sink) {
        (CompositionSourceKind::Code, Some(told)) => {
            crate::api::motion::materialize_motion_scene_from_code_told(
                &source.display().to_string(),
                &output,
                render.frame_rate_numerator,
                render.frame_rate_denominator,
                render.width,
                render.height,
                &title,
                told.progress,
                told.cancelled,
            )
        }
        (CompositionSourceKind::Code, None) => {
            crate::api::motion::materialize_motion_scene_from_code(
                source.display().to_string(),
                output.display().to_string(),
                render.frame_rate_numerator,
                render.frame_rate_denominator,
                render.width,
                render.height,
                title,
            )
        }
        (CompositionSourceKind::Scene, _) => crate::api::motion::materialize_motion_scene(
            source.display().to_string(),
            output.display().to_string(),
            render.frame_rate_numerator,
            render.frame_rate_denominator,
            render.width,
            render.height,
        ),
    };
    if !view.succeeded {
        // The ledger is NOT touched, so the row still says stale and the next attempt
        // starts from the same place: a digest recorded after a write that did not happen
        // would claim a file matched a render that never finished.
        return Err(ProjectBridgeError {
            code: if view.code.is_empty() {
                "COMPOSITION_RENDER_FAILED".to_owned()
            } else {
                view.code.clone()
            },
            message: view.message,
        });
    }
    // Read AFTER the render, so an edit that landed while the encoder was running is
    // folded into the digest the row then carries.
    let bytes = std::fs::read(&source).map_err(|error| ProjectBridgeError {
        code: "COMPOSITION_SOURCE_UNREADABLE".to_owned(),
        message: format!("the source cannot be read back after the render: {error}"),
    })?;
    let dependencies = source_dependencies(&source, link.source_kind(), &bytes);
    let digest = or_core::CompositionLink::digest_of_inputs(&bytes, render, &dependencies);
    ledger
        .record(
            link.with_render(render)
                .with_digest(digest)
                .with_dependencies(dependencies),
        )
        .map_err(|error| ProjectBridgeError {
            code: "COMPOSITION_LEDGER_UNREADABLE".to_owned(),
            message: error.message().to_owned(),
        })?;
    or_core::save_ledger(&root.join(or_core::COMPOSITION_LEDGER_FILE), &ledger).map_err(
        |error| ProjectBridgeError {
            code: "COMPOSITION_LEDGER_UNWRITABLE".to_owned(),
            message: error.to_string(),
        },
    )?;
    Ok(ProjectCompositionRefreshView {
        id: id.to_owned(),
        rendered: true,
        refusal: String::new(),
        // Recomputed rather than assumed: a source edited between the render and this
        // line has genuinely moved on again, and saying `current` would be a claim this
        // function has not checked.
        state: ledger
            .status_of_in_project(id, root, media)
            .map(|status| status.state.wire_name().to_owned())
            .unwrap_or(state),
        output: view.output_path,
        frame_count: view.frame_count,
        bytes_written: view.bytes_written,
    })
}

/// The files a source reads besides itself, read beside it.
///
/// Which files those are is `or_motion::source_dependency_roots`' answer — the same
/// function the CLI's `composition record` uses, so a link recorded from a button
/// and a link recorded from a verb watch the same set.
fn source_dependencies(
    source: &std::path::Path,
    kind: CompositionSourceKind,
    bytes: &[u8],
) -> Vec<or_core::CompositionDependency> {
    let roots = or_motion::source_dependency_roots(source, kind, bytes);
    or_core::CompositionDependency::read_transitively(source, &roots)
}

pub fn create_project(path: String, name: String) -> Result<ProjectHostHandle, ProjectBridgeError> {
    if shared_project_handle(Path::new(&path)).is_some() {
        return Err(owner_already_open_error(Path::new(&path)));
    }
    let session =
        ProjectFileSession::create_new(Path::new(&path), name).map_err(project_session_error)?;
    start_project_host(session)
}

pub fn open_project(path: String) -> Result<ProjectHostHandle, ProjectBridgeError> {
    if let Some(handle) = shared_project_handle(Path::new(&path)) {
        return Ok(handle);
    }
    let session = ProjectFileSession::open(Path::new(&path)).map_err(project_session_error)?;
    start_project_host(session)
}

/// Opens a project inside THIS process, with no local IPC endpoint.
///
/// The difference from [`open_project`] is only the endpoint. `or session serve`
/// publishes a project so other processes can attach, and the host that answers
/// them has to bind a socket and write a descriptor beside it. A headless verb
/// that wants one edit has nobody to publish to: starting a server would bind a
/// socket and leave a descriptor claiming a project no long-running host is still
/// serving, which is a worse lie than no endpoint at all.
pub fn open_project_in_process(path: String) -> Result<ProjectHostHandle, ProjectBridgeError> {
    let session = ProjectFileSession::open(Path::new(&path)).map_err(project_session_error)?;
    start_host(session, false)
}

fn start_project_host(
    session: ProjectFileSession,
) -> Result<ProjectHostHandle, ProjectBridgeError> {
    start_host(session, true)
}

pub(crate) fn start_host(
    session: ProjectFileSession,
    start_ipc: bool,
) -> Result<ProjectHostHandle, ProjectBridgeError> {
    crate::platform::install_active_platform();
    let preview_runtime = Arc::new(PreviewRuntime::new());
    // Read before the session is consumed by the host: after that the path is gone,
    // and every artefact beside the project needs it.
    let project_path = session.project_path().to_path_buf();
    // One authoritative owner per canonical project path: never build a second
    // live host for a path this process already owns (two saved bases race and
    // the loser is refused its save forever).
    if shared_project_handle(&project_path).is_some() {
        return Err(owner_already_open_error(&project_path));
    }
    let export_handler: Arc<dyn ExportRequestHandler> = preview_runtime.clone();
    let transcription_service = TranscriptionService::new().map(Arc::new);
    let transcription_handler: Option<Arc<dyn TranscriptionRequestHandler>> =
        transcription_service.as_ref().map(|service| {
            Arc::new(BridgeTranscriptionHandler {
                service: Arc::clone(service),
            }) as Arc<dyn TranscriptionRequestHandler>
        });
    // Android has no local IPC endpoint at all, so in-process is the only mode
    // there and the flag has nothing to choose between.
    #[cfg(target_os = "android")]
    let host = {
        let _ = start_ipc;
        LiveProjectHost::in_process_with_runtimes(
            session,
            Some(export_handler),
            None,
            transcription_handler,
        )
    };
    #[cfg(not(target_os = "android"))]
    let host = {
        let motion_handler: Arc<dyn MotionMaterializeHandler> = preview_runtime.clone();
        if start_ipc {
            LiveProjectHost::start_with_runtimes(
                session,
                None,
                Some(export_handler),
                Some(motion_handler),
                transcription_handler,
            )
            .map_err(host_error)?
        } else {
            LiveProjectHost::in_process_with_runtimes(
                session,
                Some(export_handler),
                Some(motion_handler),
                transcription_handler,
            )
        }
    };
    let handle = ProjectHostHandle {
        host,
        project_path,
        media_artifact_service: create_shared_media_artifact_service(),
        transcription_service,
        preview_runtime,
        #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
        web_surface: std::sync::Mutex::new(super::web_surface::WebSurfaceSlot::stopped()),
    };
    if !register_open_project(&handle) {
        return Err(owner_already_open_error(&handle.project_path));
    }
    Ok(handle)
}

/// Bridges the runtime transcription service onto the IPC application contract.
///
/// The host holds the project lock while this runs, so every branch returns
/// immediately: the model runs in the service's own background job.
struct BridgeTranscriptionHandler {
    service: Arc<TranscriptionService>,
}

impl TranscriptionRequestHandler for BridgeTranscriptionHandler {
    fn handle_transcription_request(
        &self,
        session: &ProjectSession,
        request: TranscriptionRequest,
    ) -> TranscriptionResponse {
        let (project_id, project_instance_id) = match request_identity(&request) {
            Some(identity) => identity,
            None => {
                return transcription_failure(
                    "TRANSCRIPTION_REQUEST_INVALID",
                    "The transcription request is incomplete.",
                );
            }
        };
        if session.project_id() != project_id
            || session.project_instance_id() != project_instance_id
        {
            return transcription_failure(
                "PROJECT_SESSION_MISMATCH",
                "The transcription request belongs to another project session.",
            );
        }
        match request {
            TranscriptionRequest::Start {
                expected_project_revision,
                media_id,
                ..
            } => {
                if session.project_revision() != expected_project_revision {
                    return transcription_failure(
                        "PROJECT_REVISION_CONFLICT",
                        "The project changed before transcription started.",
                    );
                }
                let Some(media) = session
                    .project()
                    .media_items()
                    .iter()
                    .find(|item| item.id() == media_id)
                    .cloned()
                else {
                    return transcription_failure(
                        "MEDIA_NOT_FOUND",
                        "The media item is not part of this project.",
                    );
                };
                let project_uuid = match uuid::Uuid::parse_str(&project_id.to_string()) {
                    Ok(uuid) => uuid,
                    Err(_) => {
                        return transcription_failure(
                            "TRANSCRIPTION_REQUEST_INVALID",
                            "The project identity is invalid.",
                        );
                    }
                };
                match self
                    .service
                    .start(project_uuid, expected_project_revision.value(), media)
                {
                    Ok(job) => transcription_job(job),
                    Err(error) => transcription_service_failure(error),
                }
            }
            TranscriptionRequest::Status { job_id, .. } => match self.service.snapshot(job_id) {
                Some(job) => transcription_job(job),
                None => transcription_failure(
                    "JOB_NOT_FOUND",
                    "The transcription job is no longer available.",
                ),
            },
            TranscriptionRequest::Proposal { job_id, .. } => {
                let Some(proposal) = self.service.proposal(job_id) else {
                    return transcription_failure(
                        "PROPOSAL_UNAVAILABLE",
                        "The transcript proposal is no longer available.",
                    );
                };
                if proposal.project_id.to_string() != project_id.to_string() {
                    return transcription_failure(
                        "PROJECT_SESSION_MISMATCH",
                        "The transcript proposal belongs to another project.",
                    );
                }
                let media_id = match MediaId::from_str(&proposal.media_id.to_string()) {
                    Ok(media_id) => media_id,
                    Err(_) => {
                        return transcription_failure(
                            "PROPOSAL_UNAVAILABLE",
                            "The transcript proposal media identity is invalid.",
                        );
                    }
                };
                TranscriptionResponse::Proposal(TranscriptionProposalView {
                    project_id,
                    project_revision: ProjectRevision::new(proposal.project_revision),
                    media_id,
                    provider_id: proposal.provider_id,
                    model_id: proposal.model_id,
                    model_version: proposal.model_version,
                    model_license: proposal.model_license,
                    language: proposal.language,
                    segments: proposal
                        .segments
                        .into_iter()
                        .map(|segment| TranscriptionSegmentView {
                            start_ms: segment.start_ms,
                            end_ms: segment.end_ms,
                            text: segment.text,
                        })
                        .collect(),
                })
            }
            TranscriptionRequest::Cancel { job_id, .. } => match self.service.cancel(job_id) {
                Ok(_) => match self.service.snapshot(job_id) {
                    Some(job) => transcription_job(job),
                    None => transcription_failure(
                        "JOB_NOT_FOUND",
                        "The transcription job is no longer available.",
                    ),
                },
                Err(_) => transcription_failure(
                    "JOB_NOT_FOUND",
                    "The transcription job is no longer available.",
                ),
            },
        }
    }
}

fn request_identity(request: &TranscriptionRequest) -> Option<(ProjectId, ProjectInstanceId)> {
    match request {
        TranscriptionRequest::Start {
            project_id,
            project_instance_id,
            ..
        }
        | TranscriptionRequest::Status {
            project_id,
            project_instance_id,
            ..
        }
        | TranscriptionRequest::Proposal {
            project_id,
            project_instance_id,
            ..
        }
        | TranscriptionRequest::Cancel {
            project_id,
            project_instance_id,
            ..
        } => Some((*project_id, *project_instance_id)),
    }
}

pub(crate) fn transcription_job(job: JobSnapshot) -> TranscriptionResponse {
    TranscriptionResponse::Job(TranscriptionJobView {
        job_id: job.id,
        state: job.state,
        failure_message: job.failure_message,
    })
}

pub(crate) fn transcription_failure(code: &str, message: &str) -> TranscriptionResponse {
    TranscriptionResponse::Failure(TranscriptionFailure::new(code, message))
}

pub(crate) fn transcription_service_failure(
    error: crate::transcription::TranscriptionServiceError,
) -> TranscriptionResponse {
    let code = match error {
        crate::transcription::TranscriptionServiceError::AudioRequired => {
            "TRANSCRIPTION_AUDIO_REQUIRED"
        }
        crate::transcription::TranscriptionServiceError::DownloadBusy => "MODEL_DOWNLOAD_BUSY",
        crate::transcription::TranscriptionServiceError::DownloadNotFound => {
            "MODEL_DOWNLOAD_NOT_FOUND"
        }
        crate::transcription::TranscriptionServiceError::InvalidId => {
            "TRANSCRIPTION_REQUEST_INVALID"
        }
        crate::transcription::TranscriptionServiceError::JobBusy => "TRANSCRIPTION_BUSY",
        crate::transcription::TranscriptionServiceError::JobUnavailable => "JOB_NOT_FOUND",
        crate::transcription::TranscriptionServiceError::LocalFileRequired => {
            "TRANSCRIPTION_LOCAL_FILE_REQUIRED"
        }
        crate::transcription::TranscriptionServiceError::ModelAlreadyInstalled => {
            "MODEL_ALREADY_INSTALLED"
        }
        crate::transcription::TranscriptionServiceError::ModelUnavailable => {
            "TRANSCRIPTION_MODEL_UNAVAILABLE"
        }
        crate::transcription::TranscriptionServiceError::ModelNotFound => {
            "TRANSCRIPTION_MODEL_UNKNOWN"
        }
        crate::transcription::TranscriptionServiceError::ModelNotInstalled => {
            "TRANSCRIPTION_MODEL_NOT_INSTALLED"
        }
        crate::transcription::TranscriptionServiceError::PreferenceUnavailable => {
            "TRANSCRIPTION_PREFERENCE_UNAVAILABLE"
        }
        crate::transcription::TranscriptionServiceError::ProviderUnavailable => {
            "TRANSCRIPTION_RUNTIME_UNAVAILABLE"
        }
        crate::transcription::TranscriptionServiceError::StorageUnavailable => {
            "TRANSCRIPTION_STORAGE_UNAVAILABLE"
        }
        crate::transcription::TranscriptionServiceError::JobSubmit => {
            "TRANSCRIPTION_QUEUE_UNAVAILABLE"
        }
    };
    TranscriptionResponse::Failure(TranscriptionFailure::new(code, error.to_string()))
}
impl Clone for ProjectHostHandle {
    fn clone(&self) -> Self {
        // A surface owns its own media cache reader only in the sense that it
        // holds a clone of the project's one reader; sharing the pool keeps one
        // cache store and one four-worker job queue per project rather than one
        // set per surface.
        Self {
            host: self.host.clone(),
            project_path: self.project_path.clone(),
            media_artifact_service: self.media_artifact_service.clone(),
            transcription_service: self.transcription_service.clone(),
            preview_runtime: std::sync::Arc::clone(&self.preview_runtime),
            #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
            web_surface: std::sync::Mutex::new(super::web_surface::WebSurfaceSlot::stopped()),
        }
    }
}

impl Drop for ProjectHostHandle {
    fn drop(&mut self) {
        // The surface is a reader of this project, so it stops before the project
        // does: a listener that outlived its session would answer every request
        // with "the session is closing" and never say why.
        #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
        if let Ok(mut slot) = self.web_surface.lock()
            && let Some(mut server) = slot.server.take()
        {
            server.stop();
        }
        // The media artifact pool shuts down when its last clone drops; stopping
        // it here would close the cache under the other surfaces of this project.
    }
}

pub fn inspect_recovery(path: String) -> RecoveryInspectionView {
    match inspect_project_recovery(Path::new(&path)) {
        Ok(RecoveryInspection::None) => RecoveryInspectionView {
            status: "none".to_owned(),
            project_id: String::new(),
            base_revision: 0,
            recovery_revision: 0,
            recovery_name: String::new(),
            conflict_reason: String::new(),
            message: String::new(),
        },
        Ok(RecoveryInspection::Candidate(candidate)) => {
            let metadata = candidate.metadata();
            RecoveryInspectionView {
                status: "candidate".to_owned(),
                project_id: metadata.project_id.to_string(),
                base_revision: metadata.base_revision.value(),
                recovery_revision: metadata.recovery_revision.value(),
                recovery_name: candidate.recovery_project().name().to_owned(),
                conflict_reason: String::new(),
                message: String::new(),
            }
        }
        Ok(RecoveryInspection::Stale(metadata)) => RecoveryInspectionView {
            status: "stale".to_owned(),
            project_id: metadata.project_id.to_string(),
            base_revision: metadata.base_revision.value(),
            recovery_revision: metadata.recovery_revision.value(),
            recovery_name: String::new(),
            conflict_reason: String::new(),
            message: "A stale recovery checkpoint is present.".to_owned(),
        },
        Ok(RecoveryInspection::Conflict { metadata, reason }) => RecoveryInspectionView {
            status: "conflict".to_owned(),
            project_id: metadata.project_id.to_string(),
            base_revision: metadata.base_revision.value(),
            recovery_revision: metadata.recovery_revision.value(),
            recovery_name: String::new(),
            conflict_reason: recovery_conflict_name(reason).to_owned(),
            message: "The recovery checkpoint does not match this project lineage.".to_owned(),
        },
        Err(error) => RecoveryInspectionView {
            status: "invalid".to_owned(),
            project_id: String::new(),
            base_revision: 0,
            recovery_revision: 0,
            recovery_name: String::new(),
            conflict_reason: String::new(),
            message: error.to_string(),
        },
    }
}

pub fn apply_recovery(path: String) -> RecoveryActionResult {
    match apply_project_recovery(Path::new(&path)) {
        Ok(RecoveryApplyOutcome::AppliedAndCleaned) => RecoveryActionResult {
            succeeded: true,
            changed: true,
            message: "Recovery applied.".to_owned(),
        },
        Ok(RecoveryApplyOutcome::AppliedCleanupPending { error }) => RecoveryActionResult {
            succeeded: true,
            changed: true,
            message: format!("Recovery applied; checkpoint cleanup is pending: {error}"),
        },
        Err(error) => recovery_action_error(error),
    }
}

pub fn discard_recovery(path: String) -> RecoveryActionResult {
    match discard_project_recovery(Path::new(&path)) {
        Ok(changed) => RecoveryActionResult {
            succeeded: true,
            changed,
            message: if changed {
                "Recovery checkpoint discarded.".to_owned()
            } else {
                "No recovery checkpoint was present.".to_owned()
            },
        },
        Err(error) => recovery_action_error(error),
    }
}

impl ProjectHostHandle {
    pub fn export_timeline_captions(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        path: String,
        format: CaptionFileFormatView,
    ) -> ProjectActionResult {
        let (project_id, project_instance_id, revision) =
            match parse_session_identity(&project_id, &project_instance_id, expected_revision) {
                Ok(identity) => identity,
                Err(error) => return action_error(error),
            };
        match self.export_captions_at_revision(
            project_id,
            project_instance_id,
            revision.value(),
            Path::new(&path),
            match format {
                CaptionFileFormatView::Srt => CaptionFileFormat::Srt,
                CaptionFileFormatView::WebVtt => CaptionFileFormat::WebVtt,
            },
        ) {
            Ok(count) => ProjectActionResult {
                succeeded: true,
                error_code: String::new(),
                message: format!("Exported {count} captions."),
                view: self.project_view().ok(),
            },
            Err(error) => action_error(error),
        }
    }

    fn export_captions_at_revision(
        &self,
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_revision: u64,
        path: &Path,
        format: CaptionFileFormat,
    ) -> Result<usize, ProjectBridgeError> {
        let tracks_result = self.query(QueryEnvelope::timeline_tracks_v2(
            project_id,
            project_instance_id,
        ))?;
        if tracks_result.summary.project_revision.value() != expected_revision {
            return Err(revision_conflict_error());
        }
        let tracks = tracks_result
            .timeline_tracks_v2
            .ok_or_else(unexpected_response_error)?;
        let mut captions = Vec::new();
        for track in tracks
            .into_iter()
            .filter(|track| track.kind == TrackKind::Caption)
        {
            let mut offset = 0usize;
            loop {
                let page_result = self.query(QueryEnvelope::timeline_clips_v2(
                    tracks_result.summary.project_id,
                    tracks_result.summary.project_instance_id,
                    track.track_id,
                    offset,
                    100,
                ))?;
                if page_result.summary.project_revision.value() != expected_revision {
                    return Err(revision_conflict_error());
                }
                let page = page_result
                    .timeline_clip_page_v2
                    .ok_or_else(unexpected_response_error)?;
                for clip in page.items {
                    if let ClipContent::Caption { text, .. } = clip.content {
                        captions.push(ImportedCaption {
                            start: clip.timeline_start,
                            duration: clip.timeline_duration,
                            text,
                        });
                    }
                }
                match page.next_offset {
                    Some(next) => offset = next,
                    None => break,
                }
            }
        }
        captions.sort_by_key(|caption| caption.start);
        if captions.is_empty() {
            return Err(ProjectBridgeError {
                code: "CAPTION_TRACK_EMPTY".to_owned(),
                message: "The project has no captions to export.".to_owned(),
            });
        }
        let bytes = encode_caption_file(format, &captions).map_err(|error| ProjectBridgeError {
            code: error.code().to_owned(),
            message: error.to_string(),
        })?;
        write_caption_file_atomically(path, &bytes)?;
        Ok(captions.len())
    }

    pub fn preview_timeline_captions(
        &self,
        path: String,
    ) -> Result<ProjectCaptionImportPreviewView, ProjectBridgeError> {
        let bytes = read_bounded_caption_file(Path::new(&path))?;
        let plan = parse_caption_file(&bytes).map_err(|error| ProjectBridgeError {
            code: error.code().to_owned(),
            message: error.to_string(),
        })?;
        let format_name = match plan.format {
            or_core::CaptionFileFormat::Srt => "SubRip",
            or_core::CaptionFileFormat::WebVtt => "WebVTT",
        }
        .to_owned();
        let mut cues = Vec::with_capacity(plan.captions.len());
        for caption in plan.captions {
            let end = caption
                .start
                .checked_add(caption.duration)
                .map_err(|_| caption_time_error())?;
            cues.push(ProjectCaptionCueView {
                start_ms: rational_time_millis(caption.start)?,
                end_ms: rational_time_millis(end)?,
                text: caption.text,
            });
        }
        Ok(ProjectCaptionImportPreviewView {
            cue_count: cues.len() as u64,
            formatting_loss_count: plan.cues_with_formatting_loss as u64,
            empty_cues_skipped: plan.empty_cues_skipped as u64,
            max_caption_text_bytes: or_core::MAX_TIMELINE_CAPTION_BYTES as u64,
            format_name,
            cues,
        })
    }

    /// Applies user-reviewed caption cues through the same validated project
    /// command used by caption-file import. The bridge never mutates project
    /// state while the review dialog is open.
    pub fn import_reviewed_timeline_captions(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        cues: Vec<ProjectCaptionCueView>,
    ) -> ProjectActionResult {
        let (project_id, project_instance_id, revision) =
            match parse_session_identity(&project_id, &project_instance_id, expected_revision) {
                Ok(identity) => identity,
                Err(error) => return action_error(error),
            };
        if cues.is_empty() || cues.len() > or_core::MAX_IMPORTED_CAPTIONS {
            return action_error(ProjectBridgeError {
                code: "CAPTION_LIMIT_EXCEEDED".to_owned(),
                message: "Choose between 1 and 10,000 non-empty caption cues.".to_owned(),
            });
        }
        let mut clips = Vec::with_capacity(cues.len());
        for cue in cues {
            if cue.text.trim().is_empty() {
                continue;
            }
            if cue.text.len() > or_core::MAX_TIMELINE_CAPTION_BYTES {
                return action_error(ProjectBridgeError {
                    code: "CAPTION_TEXT_TOO_LARGE".to_owned(),
                    message: "A caption exceeds the project text limit.".to_owned(),
                });
            }
            let (Ok(start_ms), Ok(end_ms)) =
                (i64::try_from(cue.start_ms), i64::try_from(cue.end_ms))
            else {
                return action_error(caption_time_error());
            };
            if end_ms <= start_ms {
                return action_error(ProjectBridgeError {
                    code: "CAPTION_TIMING_INVALID".to_owned(),
                    message: "A caption must end after it starts.".to_owned(),
                });
            }
            let (Ok(timeline_start), Ok(end)) = (
                RationalTime::new(start_ms, 1_000),
                RationalTime::new(end_ms, 1_000),
            ) else {
                return action_error(caption_time_error());
            };
            let Ok(timeline_duration) = end.checked_sub(timeline_start) else {
                return action_error(ProjectBridgeError {
                    code: "CAPTION_TIMING_INVALID".to_owned(),
                    message: "A caption has an invalid time range.".to_owned(),
                });
            };
            clips.push(TimelineClipState {
                link: None,
                clip_id: ClipId::generate(),
                timeline_start,
                timeline_duration,
                content: ClipContent::Caption {
                    text: cue.text,
                    formatting: TextFormatting::CAPTION_DEFAULT,
                },
                settings: ClipSettings::Visual(VisualSettings::default()),
            });
        }
        if clips.is_empty() {
            return action_error(ProjectBridgeError {
                code: "CAPTION_FILE_EMPTY".to_owned(),
                message: "At least one caption must contain text.".to_owned(),
            });
        }
        let imported_count = clips.len();
        let result = self.dispatch_command(CommandEnvelope::import_timeline_captions(
            project_id,
            project_instance_id,
            revision,
            TrackId::generate(),
            clips,
        ));
        if result.succeeded {
            ProjectActionResult {
                message: format!("Imported {imported_count} reviewed captions."),
                ..result
            }
        } else {
            result
        }
    }

    pub fn summary(&self) -> Result<ProjectView, ProjectBridgeError> {
        self.project_view().map_err(host_error)
    }

    /// A page of the library, narrowed to names containing `query` when given.
    ///
    /// The filter runs in the core, over the WHOLE library. It cannot run here: the
    /// window holds fifty loaded rows and the question "is there anything else that
    /// matches" is unanswerable from them, which is why the panel used to report an
    /// empty search as a fact about a library it had never read.
    pub fn list_media_page(
        &self,
        offset: u64,
        limit: u64,
        query: Option<String>,
    ) -> Result<ProjectMediaPageView, ProjectBridgeError> {
        let summary = self.host.describe().map_err(host_error)?;
        let offset = usize::try_from(offset).map_err(|_| invalid_arguments())?;
        let limit = usize::try_from(limit).map_err(|_| invalid_arguments())?;
        let request = QueryEnvelope::media_list(
            summary.summary.project_id,
            summary.summary.project_instance_id,
            offset,
            limit,
            query.as_deref(),
        );
        let result = match self
            .host
            .handle_application_request(ApplicationRequest::Query(request))
        {
            Ok(ApplicationResponse::Query(result)) => result,
            Ok(ApplicationResponse::Error(error)) => {
                return Err(operation_bridge_error(error));
            }
            Ok(_) => return Err(unexpected_response_error()),
            Err(error) => return Err(host_error(error)),
        };
        let page = result
            .media_page
            .as_ref()
            .ok_or_else(unexpected_response_error)?;
        Ok(ProjectMediaPageView {
            project_id: result.summary.project_id.to_string(),
            project_instance_id: result.summary.project_instance_id.to_string(),
            project_revision: result.summary.project_revision.value(),
            items: page.items.iter().map(media_item_view).collect(),
            total_count: u64::try_from(page.total_count).expect("usize fits in u64"),
            offset: u64::try_from(page.offset).expect("usize fits in u64"),
            limit: u64::try_from(page.limit).expect("usize fits in u64"),
            next_offset: page
                .next_offset
                .map(|offset| u64::try_from(offset).expect("usize fits in u64")),
        })
    }

    /// The composition links beside this project, with each source's current state.
    ///
    /// A missing ledger is an empty list rather than an error: most projects never
    /// rendered a composition, and a bridge that failed for them would make every
    /// caller explain a state it does not have.
    pub fn list_compositions(&self) -> Result<Vec<ProjectCompositionView>, ProjectBridgeError> {
        // Every media id the project holds, so a render whose clip was deleted reads as
        // `detached` rather than as an up-to-date render nobody can see. Read as a SET
        // over every page: a project with more media than one page would otherwise
        // report the clips beyond the first page as gone.
        let media = self.media_ids();
        compositions_against(&self.project_path, Some(&media))
    }

    /// Asks one render to keep itself current, or stops asking.
    ///
    /// The flag is a person's decision stored in the ledger, so this writes the ledger
    /// and nothing else: no render is started, and a link that is stale right now stays
    /// stale until something looks — the panel's own poll or `composition refresh
    /// --auto`. Saying "watch" is not the same as saying "render", and a verb that
    /// rendered on the way would rewrite a file the moment somebody clicked a bell.
    pub fn set_composition_auto_refresh(
        &self,
        id: String,
        watching: bool,
    ) -> Result<bool, ProjectBridgeError> {
        let root = self
            .project_path
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."));
        let ledger_path = root.join(or_core::COMPOSITION_LEDGER_FILE);
        let mut ledger =
            or_core::load_ledger(&ledger_path).map_err(|error| ProjectBridgeError {
                code: "COMPOSITION_LEDGER_UNREADABLE".to_owned(),
                message: error.message().to_owned(),
            })?;
        let link = ledger
            .link(&id)
            .cloned()
            .ok_or_else(|| ProjectBridgeError {
                code: "COMPOSITION_NOT_FOUND".to_owned(),
                message: format!("no composition link has the id {id}"),
            })?;
        ledger
            .record(link.with_auto_refresh(watching))
            .map_err(|error| ProjectBridgeError {
                code: "COMPOSITION_LEDGER_UNREADABLE".to_owned(),
                message: error.message().to_owned(),
            })?;
        or_core::save_ledger(&ledger_path, &ledger).map_err(|error| ProjectBridgeError {
            code: "COMPOSITION_LEDGER_UNWRITABLE".to_owned(),
            message: error.to_string(),
        })?;
        Ok(watching)
    }

    /// A cheap fingerprint of the composition ledger and every file it names.
    ///
    /// The window polls this to decide whether the panel is worth reading again. It
    /// opens no file: a source and each of its images contribute their length and
    /// modification time, so an unchanged folder costs a few `stat` calls rather than
    /// a read of every byte a render consumed.
    ///
    /// It answers "has anything moved", NOT "is the render current" — two pictures of
    /// the same length written inside one clock tick share a fingerprint, and that is
    /// why the state itself still reads the bytes. A ledger that cannot be read has no
    /// fingerprint to give, so the caller keeps whatever it last saw instead of being
    /// told the folder changed.
    pub fn composition_fingerprint(&self) -> Result<u64, ProjectBridgeError> {
        compositions_fingerprint(&self.project_path)
    }

    /// The files one render reads beside its own source, and which of them moved.
    ///
    /// Answering per link rather than with the list because the answer is only wanted
    /// when a person asks what changed: a panel that read every dependency of every
    /// link to draw a row would stat the whole folder on each refresh for a number the
    /// row already carries.
    pub fn composition_dependencies(
        &self,
        id: String,
    ) -> Result<Vec<ProjectCompositionDependencyView>, ProjectBridgeError> {
        compositions_dependencies(&self.project_path, &id)
    }

    /// Re-renders one link, on request.
    ///
    /// The media set is read first for the same reason `list_compositions` reads it: a
    /// render whose clip is gone is DETACHED, and re-rendering it would write a file with
    /// nowhere to land. Answering instead of rendering is the correct behaviour, not an
    /// error, so it comes back as `rendered: false` with the reason.
    pub fn refresh_composition(
        &self,
        id: String,
    ) -> Result<ProjectCompositionRefreshView, ProjectBridgeError> {
        let media = self.media_ids();
        compositions_refresh(&self.project_path, &id, Some(&media))
    }

    /// Starts rendering one link, as a job.
    ///
    /// Its own verb rather than an argument on `refresh_composition`, because the two answer
    /// differently: a refresh finishes before it returns and can only say what happened, while a
    /// render hands back a job a surface can draw a bar for and stop. A row that offered only the
    /// first had to choose between a window that freezes for the length of a render and no way to
    /// start one at all.
    pub fn render_composition(
        &self,
        project_id: String,
        project_instance_id: String,
        link_id: String,
    ) -> ProjectExportJobView {
        self.dispatch_composition_render(
            project_id,
            project_instance_id,
            |project_id, project_instance_id| ExportRequest::RenderComposition {
                project_id,
                project_instance_id,
                link_id,
            },
        )
    }

    /// What a render started by [`Self::render_composition`] is doing.
    pub fn composition_render_status(
        &self,
        project_id: String,
        project_instance_id: String,
        job_id: String,
    ) -> ProjectExportJobView {
        self.handle_composition_job_request(
            project_id,
            project_instance_id,
            job_id,
            |project_id, project_instance_id, job_id| ExportRequest::CompositionStatus {
                project_id,
                project_instance_id,
                job_id,
            },
        )
    }

    /// Stops a render between frames.
    pub fn cancel_composition_render(
        &self,
        project_id: String,
        project_instance_id: String,
        job_id: String,
    ) -> ProjectExportJobView {
        self.handle_composition_job_request(
            project_id,
            project_instance_id,
            job_id,
            |project_id, project_instance_id, job_id| ExportRequest::CancelComposition {
                project_id,
                project_instance_id,
                job_id,
            },
        )
    }

    fn dispatch_composition_render(
        &self,
        project_id: String,
        project_instance_id: String,
        build: impl FnOnce(or_core::ProjectId, or_core::ProjectInstanceId) -> ExportRequest,
    ) -> ProjectExportJobView {
        let (project_id, project_instance_id) =
            match parse_export_identity(&project_id, &project_instance_id) {
                Ok(identity) => identity,
                Err(error) => {
                    return export_job_view(ExportResponse::failure(error.code, error.message));
                }
            };
        self.handle_export_application_request(build(project_id, project_instance_id))
    }

    fn handle_composition_job_request(
        &self,
        project_id: String,
        project_instance_id: String,
        job_id: String,
        build: impl FnOnce(
            or_core::ProjectId,
            or_core::ProjectInstanceId,
            or_core::JobId,
        ) -> ExportRequest,
    ) -> ProjectExportJobView {
        let (project_id, project_instance_id) =
            match parse_export_identity(&project_id, &project_instance_id) {
                Ok(identity) => identity,
                Err(error) => {
                    return export_job_view(ExportResponse::failure(error.code, error.message));
                }
            };
        let job_id = match or_core::JobId::from_str(&job_id) {
            Ok(job_id) => job_id,
            Err(error) => {
                return export_job_view(ExportResponse::failure(
                    "INVALID_COMPOSITION_JOB_ID",
                    error.to_string(),
                ));
            }
        };
        self.handle_export_application_request(build(project_id, project_instance_id, job_id))
    }

    /// Every media id the project holds.
    ///
    /// An empty set when the project cannot be read, because a caller must not be told
    /// that every clip is gone merely because a query failed; `list_compositions`
    /// passes the set it got and a failure to page returns what was read so far.
    fn media_ids(&self) -> std::collections::HashSet<String> {
        let mut ids = std::collections::HashSet::new();
        let Ok(described) = self.host.describe() else {
            return ids;
        };
        let mut offset = 0usize;
        loop {
            let request = QueryEnvelope::media_list(
                described.summary.project_id,
                described.summary.project_instance_id,
                offset,
                or_core::MAX_MEDIA_PAGE_SIZE,
                None,
            );
            let Ok(result) = self.query(request) else {
                break;
            };
            let Some(page) = result.media_page else {
                break;
            };
            for item in &page.items {
                ids.insert(item.id().to_string());
            }
            match page.next_offset {
                Some(next) if next > offset => offset = next,
                _ => break,
            }
        }
        ids
    }

    pub fn list_timeline_tracks(&self) -> Result<ProjectTimelineTracksView, ProjectBridgeError> {
        let described = self.host.describe().map_err(host_error)?;
        let result = self.query(QueryEnvelope::timeline_tracks_v2(
            described.summary.project_id,
            described.summary.project_instance_id,
        ))?;
        let tracks = result
            .timeline_tracks_v2
            .ok_or_else(unexpected_response_error)?;
        // A SECOND query, because a `QueryResult` carries one payload: the tracks
        // query returns no `timeline_sequence_settings`, so reading the buses out of
        // it would hand back an empty list every time — a bus picker with nothing in
        // it, which is the shape of the vacuous surface this project keeps paying
        // for. Two reads in one bridge call are still one answer for the caller.
        let settings = self.query(QueryEnvelope::timeline_sequence_settings(
            result.summary.project_id,
            result.summary.project_instance_id,
        ))?;
        let buses = settings
            .timeline_sequence_settings
            .as_ref()
            .map(|settings| {
                settings
                    .buses
                    .iter()
                    .map(|bus| ProjectAudioBusView {
                        id: bus.id().to_string(),
                        name: bus.name().to_owned(),
                        summary: bus.summary(),
                        room_decay_milliseconds: bus
                            .stages()
                            .reverb
                            .map_or(0, |room| room.decay_milliseconds),
                        room_mix_hundredths: bus
                            .stages()
                            .reverb
                            .map_or(0, |room| room.mix_hundredths),
                        muted: bus.muted(),
                        solo: bus.solo(),
                        gain_millidecibels: bus.gain_millidecibels(),
                        pan_basis_points: bus.pan_basis_points(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(ProjectTimelineTracksView {
            project_id: result.summary.project_id.to_string(),
            project_instance_id: result.summary.project_instance_id.to_string(),
            project_revision: result.summary.project_revision.value(),
            items: tracks.iter().map(timeline_track_view).collect(),
            buses,
        })
    }

    /// One held sequence's whole timeline, for a drill-in editor.
    ///
    /// The clips come with their media names, which needs the same media read the root
    /// timeline uses: a timeline drawn with `Media <id>` where the root draws `mo1.wav`
    /// is the defect that produced `media_name` in the first place.
    pub fn sequence_timeline(
        &self,
        sequence_id: String,
    ) -> Result<ProjectSequenceTimelineView, ProjectBridgeError> {
        let sequence_id =
            or_core::SequenceId::from_str(&sequence_id).map_err(|error| ProjectBridgeError {
                code: "INVALID_SEQUENCE_ID".to_owned(),
                message: error.to_string(),
            })?;
        let described = self.host.describe().map_err(host_error)?;
        let result = self.query(QueryEnvelope::project_sequence_timeline(
            described.summary.project_id,
            described.summary.project_instance_id,
            sequence_id,
        ))?;
        let view = result
            .sequence_timeline
            .as_ref()
            .ok_or_else(unexpected_response_error)?;
        let media_names = self.media_names();
        let media_with_audio = self.media_with_audio();
        let sequence_names = self.sequence_names();
        Ok(ProjectSequenceTimelineView {
            project_id: result.summary.project_id.to_string(),
            project_instance_id: result.summary.project_instance_id.to_string(),
            project_revision: result.summary.project_revision.value(),
            sequence_id: view.sequence_id.to_string(),
            name: view.name.clone(),
            sequence_frame_rate: view.sequence_frame_rate.map(rational_rate_view),
            sequence_canvas: view.sequence_canvas.map(|canvas| SequenceCanvasView {
                width: canvas.width(),
                height: canvas.height(),
            }),
            shutter_basis_points: view.shutter.fraction_basis_points(),
            tracks: view
                .tracks
                .iter()
                .map(|track| ProjectSequenceTrackView {
                    track_id: track.track_id.to_string(),
                    kind: match track.kind {
                        TrackKind::Video => TimelineTrackKindView::Video,
                        TrackKind::Audio => TimelineTrackKindView::Audio,
                        TrackKind::Text => TimelineTrackKindView::Text,
                        TrackKind::Caption => TimelineTrackKindView::Caption,
                    },
                    state: ProjectTimelineTrackStateView {
                        locked: track.state.locked(),
                        visible: track.state.visible(),
                        muted: track.state.muted(),
                        solo: track.state.solo(),
                        gain_millidecibels: track.state.gain_millidecibels(),
                        pan_basis_points: track.state.pan_basis_points(),
                        effects: effect_entries_view(track.state.effects(), track.state.bypassed()),
                        update_effects: false,
                        bus: track.state.bus().map(|bus| bus.to_string()),
                        update_bus: false,
                        send_basis_points: track.state.send_basis_points(),
                        send_is_pre_fader: track.state.send_is_pre_fader(),
                        update_send_pre_fader: false,
                        update_send: false,
                    },
                    clips: track
                        .clips
                        .iter()
                        .map(|clip| {
                            timeline_clip_view(
                                clip,
                                &media_names,
                                &media_with_audio,
                                &sequence_names,
                            )
                        })
                        .collect(),
                })
                .collect(),
            markers: view
                .markers
                .iter()
                .map(|marker| ProjectTimelineMarkerView {
                    marker_id: marker.marker_id.to_string(),
                    timeline_time: rational_time_view(marker.timeline_time),
                    label: marker.label.clone(),
                })
                .collect(),
        })
    }

    pub fn list_timeline_clips(
        &self,
        track_id: String,
        offset: u64,
        limit: u64,
    ) -> Result<ProjectTimelineClipPageView, ProjectBridgeError> {
        let track_id = TrackId::from_str(&track_id).map_err(|error| ProjectBridgeError {
            code: "INVALID_TRACK_ID".to_owned(),
            message: error.to_string(),
        })?;
        let offset = usize::try_from(offset).map_err(|_| timeline_query_arguments_error())?;
        let limit = usize::try_from(limit).map_err(|_| timeline_query_arguments_error())?;
        let described = self.host.describe().map_err(host_error)?;
        let result = self.query(QueryEnvelope::timeline_clips_v2(
            described.summary.project_id,
            described.summary.project_instance_id,
            track_id,
            offset,
            limit,
        ))?;
        let page = result
            .timeline_clip_page_v2
            .as_ref()
            .ok_or_else(unexpected_response_error)?;
        Ok(timeline_clip_page_view(
            &result,
            page,
            &self.media_names(),
            &self.media_with_audio(),
            &self.sequence_names(),
        ))
    }

    /// One clip's state, read through the same query the panel uses.
    ///
    /// A preset is captured from what the project holds, not from what a screen
    /// was showing, so this pages the track rather than trusting a view model.
    pub(crate) fn clip_in_track(
        &self,
        track_id: TrackId,
        clip_id: ClipId,
    ) -> Option<TimelineClipState> {
        let described = self.host.describe().ok()?;
        let mut offset = 0usize;
        loop {
            let result = self
                .query(QueryEnvelope::timeline_clips_v2(
                    described.summary.project_id,
                    described.summary.project_instance_id,
                    track_id,
                    offset,
                    or_core::MAX_TIMELINE_CLIP_PAGE_SIZE,
                ))
                .ok()?;
            let page = result.timeline_clip_page_v2.as_ref()?;
            if let Some(state) = page
                .items
                .iter()
                .find(|state| state.clip_id == clip_id)
                .cloned()
            {
                return Some(state);
            }
            match page.next_offset {
                Some(next) if next > offset => offset = next,
                _ => return None,
            }
        }
    }

    /// Every library item's file name, keyed by media id.
    ///
    /// One paged read over the library is cheaper than resolving each clip's
    /// title from the UI, which only holds the page it has loaded and therefore
    /// showed `Media <id>` for everything else.
    /// The ids of library items that carry an audio stream.
    ///
    /// Read once per page so a clip can say whether reversing it would silence
    /// anything, without the UI paging the whole library itself.
    fn media_with_audio(&self) -> HashSet<MediaId> {
        let Ok(described) = self.host.describe() else {
            return HashSet::new();
        };
        let mut with_audio = HashSet::new();
        let mut offset = 0usize;
        loop {
            let request = QueryEnvelope::media_list(
                described.summary.project_id,
                described.summary.project_instance_id,
                offset,
                or_core::MAX_MEDIA_PAGE_SIZE,
                None,
            );
            let Ok(result) = self.query(request) else {
                break;
            };
            let Some(page) = result.media_page else {
                break;
            };
            for item in &page.items {
                if item
                    .metadata()
                    .streams()
                    .iter()
                    .any(|stream| matches!(stream, MediaStreamMetadata::Audio(_)))
                {
                    with_audio.insert(item.id());
                }
            }
            match page.next_offset {
                Some(next) if next > offset => offset = next,
                _ => break,
            }
        }
        with_audio
    }

    fn sequence_names(&self) -> HashMap<or_core::SequenceId, String> {
        let Ok(described) = self.host.describe() else {
            return HashMap::new();
        };
        let request = QueryEnvelope::project_sequences(
            described.summary.project_id,
            described.summary.project_instance_id,
        );
        let Ok(result) = self.query(request) else {
            return HashMap::new();
        };
        result
            .project_sequences
            .unwrap_or_default()
            .into_iter()
            .map(|summary| (summary.id, summary.name))
            .collect()
    }

    fn media_names(&self) -> HashMap<MediaId, String> {
        let Ok(described) = self.host.describe() else {
            return HashMap::new();
        };
        let mut names = HashMap::new();
        let mut offset = 0usize;
        loop {
            let request = QueryEnvelope::media_list(
                described.summary.project_id,
                described.summary.project_instance_id,
                offset,
                or_core::MAX_MEDIA_PAGE_SIZE,
                None,
            );
            let Ok(result) = self.query(request) else {
                break;
            };
            let Some(page) = result.media_page else {
                break;
            };
            for item in &page.items {
                names.insert(item.id(), media_display_name(item.source().uri()));
            }
            match page.next_offset {
                Some(next) if next > offset => offset = next,
                _ => break,
            }
        }
        names
    }

    pub fn list_timeline_markers(
        &self,
        offset: u64,
        limit: u64,
    ) -> Result<ProjectTimelineMarkerPageView, ProjectBridgeError> {
        let offset =
            usize::try_from(offset).map_err(|_| timeline_marker_query_arguments_error())?;
        let limit = usize::try_from(limit).map_err(|_| timeline_marker_query_arguments_error())?;
        let described = self.host.describe().map_err(host_error)?;
        let result = self.query(QueryEnvelope::timeline_markers(
            described.summary.project_id,
            described.summary.project_instance_id,
            offset,
            limit,
        ))?;
        let page = result
            .timeline_marker_page
            .as_ref()
            .ok_or_else(unexpected_response_error)?;
        Ok(timeline_marker_page_view(&result, page))
    }

    /// Read-only project and timeline diagnostics as the JSON query result.
    ///
    /// Returns the same validated `project.validate` answer the CLI and Assistant
    /// read, so a GUI check cannot disagree with them about a missing medium or an
    /// overlapping clip. The shape is carried as JSON to keep this small bridge
    /// door from becoming a second copy of every diagnostic field.
    pub fn project_diagnostics_json(&self) -> Result<String, ProjectBridgeError> {
        let described = self.host.describe().map_err(host_error)?;
        let request = QueryEnvelope {
            query_id: "project.validate".to_owned(),
            schema_version: 1,
            project_id: described.summary.project_id,
            project_instance_id: described.summary.project_instance_id,
            arguments: serde_json::json!({}),
        };
        let result = self.query(request)?;
        serde_json::to_string(&result).map_err(|error| ProjectBridgeError {
            code: "DIAGNOSTICS_ENCODE_FAILED".to_owned(),
            message: error.to_string(),
        })
    }

    /// Every shader the project holds, for the editor's picker and its source field.
    pub fn project_shaders(&self) -> Result<ProjectShaderListView, ProjectBridgeError> {
        let described = self.host.describe().map_err(host_error)?;
        let result = self.query(QueryEnvelope::project_shaders(
            described.summary.project_id,
            described.summary.project_instance_id,
        ))?;
        let items = result
            .project_shaders
            .as_ref()
            .ok_or_else(unexpected_response_error)?;
        Ok(ProjectShaderListView {
            project_id: result.summary.project_id.to_string(),
            project_instance_id: result.summary.project_instance_id.to_string(),
            project_revision: result.summary.project_revision.value(),
            items: items
                .iter()
                .map(|shader| ProjectShaderView {
                    id: shader.id.to_string(),
                    name: shader.name.clone(),
                    source: shader.source.clone(),
                })
                .collect(),
        })
    }

    /// Every sequence the project holds, for a picker to choose from.
    ///
    /// The list the sequencer UI needs and the one query that answers it: a person
    /// cannot place a compound clip they cannot name.
    pub fn project_sequences(&self) -> Result<ProjectSequenceListView, ProjectBridgeError> {
        let described = self.host.describe().map_err(host_error)?;
        let result = self.query(QueryEnvelope::project_sequences(
            described.summary.project_id,
            described.summary.project_instance_id,
        ))?;
        let items = result
            .project_sequences
            .as_ref()
            .ok_or_else(unexpected_response_error)?;
        Ok(ProjectSequenceListView {
            project_id: result.summary.project_id.to_string(),
            project_instance_id: result.summary.project_instance_id.to_string(),
            project_revision: result.summary.project_revision.value(),
            items: items
                .iter()
                .map(|sequence| ProjectSequenceView {
                    id: sequence.id.to_string(),
                    name: sequence.name.clone(),
                    tracks: sequence.tracks as u64,
                    clips: sequence.clips as u64,
                    sequence_frame_rate: sequence.sequence_frame_rate.map(rational_rate_view),
                    sequence_canvas: sequence.sequence_canvas.map(|canvas| SequenceCanvasView {
                        width: canvas.width(),
                        height: canvas.height(),
                    }),
                })
                .collect(),
        })
    }

    pub fn timeline_sequence_settings(
        &self,
    ) -> Result<ProjectTimelineSequenceSettingsView, ProjectBridgeError> {
        let described = self.host.describe().map_err(host_error)?;
        let result = self.query(QueryEnvelope::timeline_sequence_settings(
            described.summary.project_id,
            described.summary.project_instance_id,
        ))?;
        let settings = result
            .timeline_sequence_settings
            .ok_or_else(unexpected_response_error)?;
        Ok(ProjectTimelineSequenceSettingsView {
            project_id: result.summary.project_id.to_string(),
            project_instance_id: result.summary.project_instance_id.to_string(),
            project_revision: result.summary.project_revision.value(),
            sequence_frame_rate: settings.sequence_frame_rate.map(rational_rate_view),
            sequence_canvas: settings.sequence_canvas.map(|canvas| SequenceCanvasView {
                width: canvas.width(),
                height: canvas.height(),
            }),
            shutter_basis_points: settings.shutter.fraction_basis_points(),
            master_gain_millidecibels: settings.master.gain_millidecibels(),
            master_ceiling_millidecibels: settings.master.ceiling_millidecibels(),
        })
    }

    /// Reads the project-level AI video generation settings and every generated
    /// asset's compatibility with them.
    pub fn project_ai_generation_settings(
        &self,
    ) -> Result<ProjectAiGenerationView, ProjectBridgeError> {
        let described = self.host.describe().map_err(host_error)?;
        let result = self.query(QueryEnvelope::project_ai_generation(
            described.summary.project_id,
            described.summary.project_instance_id,
        ))?;
        let state = result
            .project_ai_generation
            .ok_or_else(unexpected_response_error)?;
        Ok(ProjectAiGenerationView {
            project_id: result.summary.project_id.to_string(),
            project_instance_id: result.summary.project_instance_id.to_string(),
            project_revision: result.summary.project_revision.value(),
            stored: state.settings.is_some(),
            width: state.effective.width,
            height: state.effective.height,
            frame_rate_numerator: state.effective.frame_rate.numerator(),
            frame_rate_denominator: state.effective.frame_rate.denominator(),
            generated_assets: state
                .generated_assets
                .into_iter()
                .map(|asset| ProjectGeneratedAssetView {
                    media_id: asset.media_id.to_string(),
                    kind: asset.kind.wire_name().to_owned(),
                    source: asset.source,
                    width: asset.width,
                    height: asset.height,
                    frame_rate_numerator: asset.frame_rate.numerator(),
                    frame_rate_denominator: asset.frame_rate.denominator(),
                    compatible: asset.compatible,
                    differences: asset.differences,
                    export_needs_regeneration: asset.export_needs_regeneration,
                })
                .collect(),
            export_warning: state.export_warning,
        })
    }

    /// Writes the project-level resolution and frame rate generated videos are
    /// produced at.
    #[allow(clippy::too_many_arguments)]
    pub fn set_project_ai_generation(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        width: u32,
        height: u32,
        frame_rate_numerator: u32,
        frame_rate_denominator: u32,
    ) -> ProjectActionResult {
        let rate = match RationalRate::new(frame_rate_numerator, frame_rate_denominator) {
            Ok(rate) => rate,
            Err(error) => {
                return action_error(ProjectBridgeError {
                    code: "INVALID_AI_GENERATION_SETTINGS".to_owned(),
                    message: error.to_string(),
                });
            }
        };
        let Some(settings) = or_core::AiVideoGenerationSettings::new(width, height, rate) else {
            return action_error(ProjectBridgeError {
                code: "INVALID_AI_GENERATION_SETTINGS".to_owned(),
                message: format!(
                    "generated video needs a canvas between {} and {} pixels and a rate \
                     between 1/{} and {}/1; got {width}x{height} at {frame_rate_numerator}/{frame_rate_denominator}",
                    or_core::MIN_AI_VIDEO_DIMENSION,
                    or_core::MAX_AI_VIDEO_DIMENSION,
                    or_core::MAX_AI_VIDEO_RATE_DENOMINATOR,
                    or_core::MAX_AI_VIDEO_RATE_NUMERATOR
                ),
            });
        };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::set_project_ai_generation(
                    project_id,
                    project_instance_id,
                    revision,
                    settings,
                )
            },
        )
    }

    /// Records the resolution, frame rate and generation configuration a
    /// generated video was produced with.
    #[allow(clippy::too_many_arguments)]
    pub fn set_media_generation(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        media_id: String,
        kind: String,
        source: Option<String>,
        width: u32,
        height: u32,
        frame_rate_numerator: u32,
        frame_rate_denominator: u32,
        settings_width: u32,
        settings_height: u32,
        settings_frame_rate_numerator: u32,
        settings_frame_rate_denominator: u32,
    ) -> ProjectActionResult {
        let media_id = match MediaId::from_str(&media_id) {
            Ok(id) => id,
            Err(_) => {
                return action_error(ProjectBridgeError {
                    code: "INVALID_MEDIA_ID".to_owned(),
                    message: format!("the media id {media_id:?} is not a valid media id"),
                });
            }
        };
        let Some(kind) = or_core::MediaGenerationKind::parse(&kind) else {
            return action_error(ProjectBridgeError {
                code: "INVALID_GENERATION_KIND".to_owned(),
                message: format!("unknown generation kind {kind:?}"),
            });
        };
        let rate = match RationalRate::new(frame_rate_numerator, frame_rate_denominator) {
            Ok(rate) => rate,
            Err(error) => {
                return action_error(ProjectBridgeError {
                    code: "INVALID_AI_GENERATION_SETTINGS".to_owned(),
                    message: error.to_string(),
                });
            }
        };
        let settings_rate = match RationalRate::new(
            settings_frame_rate_numerator,
            settings_frame_rate_denominator,
        ) {
            Ok(rate) => rate,
            Err(error) => {
                return action_error(ProjectBridgeError {
                    code: "INVALID_AI_GENERATION_SETTINGS".to_owned(),
                    message: error.to_string(),
                });
            }
        };
        let Some(settings) =
            or_core::AiVideoGenerationSettings::new(settings_width, settings_height, settings_rate)
        else {
            return action_error(ProjectBridgeError {
                code: "INVALID_AI_GENERATION_SETTINGS".to_owned(),
                message: "the recorded generation settings are outside the supported bounds"
                    .to_owned(),
            });
        };
        let Some(generation) =
            or_core::MediaGenerationMetadata::new(kind, source, width, height, rate, settings)
        else {
            return action_error(ProjectBridgeError {
                code: "INVALID_AI_GENERATION_SETTINGS".to_owned(),
                message: "the recorded generation metadata is outside the supported bounds"
                    .to_owned(),
            });
        };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::set_media_generation(
                    project_id,
                    project_instance_id,
                    revision,
                    media_id,
                    Some(generation),
                )
            },
        )
    }

    /// Writes the programme's output stage.
    ///
    /// One command for the two controls, because they are one stage: a caller
    /// that could set the gain without being able to say what the ceiling is
    /// would have to read the current ceiling first, and a read between an edit
    /// and its write is how two surfaces come to disagree.
    pub fn set_timeline_master(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        gain_millidecibels: i32,
        ceiling_millidecibels: Option<i32>,
    ) -> ProjectActionResult {
        let master = or_core::MasterBus::from_parts(gain_millidecibels, ceiling_millidecibels);
        if !master.is_valid() {
            return action_error(ProjectBridgeError {
                code: "INVALID_MASTER".to_owned(),
                message: format!(
                    "a master gain of {gain_millidecibels} mdB with a ceiling of \
                     {ceiling_millidecibels:?} mdB is outside the range this build accepts"
                ),
            });
        }
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::set_timeline_master(
                    project_id,
                    project_instance_id,
                    revision,
                    master,
                )
            },
        )
    }

    pub fn set_timeline_sequence_frame_rate(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        sequence_frame_rate: Option<RationalRateView>,
    ) -> ProjectActionResult {
        let rate = match sequence_frame_rate {
            Some(rate) => match RationalRate::new(rate.numerator, rate.denominator) {
                Ok(rate) => Some(rate),
                Err(error) => {
                    return action_error(ProjectBridgeError {
                        code: "INVALID_SEQUENCE_FRAME_RATE".to_owned(),
                        message: error.to_string(),
                    });
                }
            },
            None => None,
        };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::set_timeline_sequence_frame_rate(
                    project_id,
                    project_instance_id,
                    revision,
                    rate,
                )
            },
        )
    }

    pub fn set_timeline_sequence_canvas(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        width: Option<u32>,
        height: Option<u32>,
    ) -> ProjectActionResult {
        let canvas = match (width, height) {
            (None, None) => None,
            (Some(width), Some(height)) => match or_core::SequenceCanvas::new(width, height) {
                Some(canvas) => Some(canvas),
                None => {
                    return action_error(ProjectBridgeError {
                        code: "INVALID_SEQUENCE_CANVAS".to_owned(),
                        message:
                            "choose an even canvas size between 16 and 7680 within a 4:1 ratio"
                                .to_owned(),
                    });
                }
            },
            _ => {
                return action_error(ProjectBridgeError {
                    code: "INVALID_SEQUENCE_CANVAS".to_owned(),
                    message: "a canvas needs both a width and a height".to_owned(),
                });
            }
        };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::set_timeline_sequence_canvas(
                    project_id,
                    project_instance_id,
                    revision,
                    canvas,
                )
            },
        )
    }

    /// Sets how long each output frame's shutter stays open.
    ///
    /// Refused past the bound rather than clamped for the same reason the command
    /// refuses it: a narrowed shutter would make the picture disagree with the
    /// value the caller asked for.
    pub fn set_timeline_sequence_shutter(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        fraction_basis_points: u16,
    ) -> ProjectActionResult {
        let Some(shutter) = or_core::ShutterInterval::new(fraction_basis_points) else {
            return action_error(ProjectBridgeError {
                code: "INVALID_SEQUENCE_SHUTTER".to_owned(),
                message: format!(
                    "a shutter of {fraction_basis_points} basis points is past the \
                     {} basis points (three frames) this build accepts",
                    or_core::ShutterInterval::MAX_BASIS_POINTS
                ),
            });
        };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::set_timeline_shutter(
                    project_id,
                    project_instance_id,
                    revision,
                    shutter.fraction_basis_points(),
                )
            },
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn resolve_timeline_snap(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        operation: TimelineSnapOperationView,
        clip_id: String,
        target_track_id: Option<String>,
        target_time_numerator: i64,
        target_time_denominator: u32,
    ) -> Result<ProjectTimelineSnapView, ProjectBridgeError> {
        let (project_id, project_instance_id, _) =
            parse_session_identity(&project_id, &project_instance_id, expected_revision)?;
        let clip_id = ClipId::from_str(&clip_id).map_err(|error| ProjectBridgeError {
            code: "INVALID_CLIP_ID".to_owned(),
            message: error.to_string(),
        })?;
        let target_track_id = target_track_id
            .map(|track_id| {
                TrackId::from_str(&track_id).map_err(|error| ProjectBridgeError {
                    code: "INVALID_TRACK_ID".to_owned(),
                    message: error.to_string(),
                })
            })
            .transpose()?;
        let target_time = RationalTime::new(target_time_numerator, target_time_denominator)
            .map_err(|_| timeline_arguments_error())?;
        let operation = match operation {
            TimelineSnapOperationView::Move => TimelineSnapOperation::Move,
            TimelineSnapOperationView::TrimStart => TimelineSnapOperation::TrimStart,
            TimelineSnapOperationView::TrimEnd => TimelineSnapOperation::TrimEnd,
        };
        let result = self.query(QueryEnvelope::timeline_snap_v2(
            project_id,
            project_instance_id,
            operation,
            clip_id,
            target_track_id,
            target_time,
        ))?;
        let snap = result
            .timeline_snap
            .as_deref()
            .ok_or_else(unexpected_response_error)?;
        Ok(timeline_snap_view(&result, snap))
    }

    pub fn import_timeline_captions(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        path: String,
    ) -> ProjectActionResult {
        let (project_id, project_instance_id, revision) =
            match parse_session_identity(&project_id, &project_instance_id, expected_revision) {
                Ok(identity) => identity,
                Err(error) => return action_error(error),
            };
        let bytes = match read_bounded_caption_file(Path::new(&path)) {
            Ok(bytes) => bytes,
            Err(error) => return action_error(error),
        };
        let plan = match parse_caption_file(&bytes) {
            Ok(plan) => plan,
            Err(error) => {
                return action_error(ProjectBridgeError {
                    code: error.code().to_owned(),
                    message: error.to_string(),
                });
            }
        };
        let format_name = match plan.format {
            or_core::CaptionFileFormat::Srt => "SubRip",
            or_core::CaptionFileFormat::WebVtt => "WebVTT",
        };
        let imported_count = plan.captions.len();
        let formatting_loss_count = plan.cues_with_formatting_loss;
        let empty_count = plan.empty_cues_skipped;
        let clips = plan
            .captions
            .into_iter()
            .map(|caption| TimelineClipState {
                link: None,
                clip_id: ClipId::generate(),
                timeline_start: caption.start,
                timeline_duration: caption.duration,
                content: ClipContent::Caption {
                    text: caption.text,
                    formatting: TextFormatting::CAPTION_DEFAULT,
                },
                settings: ClipSettings::Visual(VisualSettings::default()),
            })
            .collect();
        let mut result = self.dispatch_command(CommandEnvelope::import_timeline_captions(
            project_id,
            project_instance_id,
            revision,
            TrackId::generate(),
            clips,
        ));
        if result.succeeded {
            result.message = format!("Imported {imported_count} {format_name} captions.");
            if formatting_loss_count > 0 {
                result.message.push_str(&format!(
                    " Styling or placement was simplified for {formatting_loss_count} cues."
                ));
            }
            if empty_count > 0 {
                result
                    .message
                    .push_str(&format!(" Skipped {empty_count} empty cues."));
            }
        }
        result
    }

    /// Prepares media without holding the live-host lock, then dispatches with the
    /// identity and revision captured by the caller before probing started. The
    /// probe and the command therefore see the same project revision even when
    /// another client edits the project in between.
    pub fn rename(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        name: String,
    ) -> ProjectActionResult {
        self.command(
            project_id,
            project_instance_id,
            expected_revision,
            "project.rename",
            Some(name),
        )
    }

    pub fn undo(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
    ) -> ProjectActionResult {
        self.command(
            project_id,
            project_instance_id,
            expected_revision,
            "history.undo",
            None,
        )
    }

    pub fn redo(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
    ) -> ProjectActionResult {
        self.command(
            project_id,
            project_instance_id,
            expected_revision,
            "history.redo",
            None,
        )
    }

    pub fn save(&self) -> ProjectActionResult {
        match self.host.save() {
            Ok(_) => ProjectActionResult {
                succeeded: true,
                error_code: String::new(),
                message: "Project saved.".to_owned(),
                view: self.project_view().ok(),
            },
            Err(error) => action_error(host_error(error)),
        }
    }

    /// Saves the live project, then writes an independent copy at another path.
    ///
    /// The live host keeps its current file; the window then opens the copy as
    /// its own project. That is what makes Save As a normal edit target instead
    /// of a one-way export: the original remains on disk and the copy stays
    /// editable as a project.
    pub fn save_as(&self, destination: String) -> ProjectActionResult {
        let destination_path = PathBuf::from(&destination);
        if destination_path.as_os_str().is_empty() {
            return action_error(ProjectBridgeError {
                code: "PROJECT_SAVE_AS_FAILED".to_owned(),
                message: "A Save As path is required.".to_owned(),
            });
        }
        if destination_path == self.project_path {
            return self.save();
        }
        if let Err(error) = self.host.save() {
            return action_error(host_error(error));
        }
        match copy_project_file(&self.project_path, &destination_path) {
            Ok(()) => ProjectActionResult {
                succeeded: true,
                error_code: String::new(),
                message: format!("Project saved as {}.", destination_path.display()),
                view: self.project_view().ok(),
            },
            Err(error) => action_error(error),
        }
    }

    pub fn autosave_checkpoint(&self) -> ProjectActionResult {
        let outcome = self.host.autosave_checkpoint();
        // A checkpoint serialises the whole document (two JSON passes and the
        // staging strings behind them) on the FRB worker thread; glibc keeps
        // those freed arenas mapped. Ask the allocator to return them so a
        // burst of edits does not leave RSS climbing (measured 2026-12-29).
        if outcome.is_ok() {
            or_platform::host().release_freed_heap();
        }
        match outcome {
            Ok(written) => ProjectActionResult {
                succeeded: true,
                error_code: String::new(),
                message: if written {
                    "Recovery checkpoint updated.".to_owned()
                } else {
                    "No unsaved recovery update was needed.".to_owned()
                },
                view: None,
            },
            Err(error) => action_error(host_error(error)),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start_export(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        destination: String,
        quality: Option<String>,
        short_side: Option<u32>,
        performance_profile: Option<String>,
        preferred_h264_encoder: Option<String>,
        profile: Option<String>,
        transparent_background: Option<bool>,
        reuse_from: Option<String>,
    ) -> ProjectExportJobView {
        self.start_export_with_settings(
            project_id,
            project_instance_id,
            expected_revision,
            destination,
            quality,
            short_side,
            performance_profile,
            preferred_h264_encoder,
            profile,
            transparent_background,
            reuse_from,
            super::views::ExportSettingsView::default(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start_export_with_settings(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        destination: String,
        quality: Option<String>,
        short_side: Option<u32>,
        performance_profile: Option<String>,
        preferred_h264_encoder: Option<String>,
        profile: Option<String>,
        // `None` means "this profile's own answer". The argument is optional so
        // an existing caller keeps the behaviour it had and a caller that asks
        // for a matte gets one where the container can carry it.
        transparent_background: Option<bool>,
        // A previous delivery of this project whose unchanged frames may be copied
        // instead of re-rendered. Optional so every existing caller keeps the
        // behaviour it had.
        reuse_from: Option<String>,
        settings: super::views::ExportSettingsView,
    ) -> ProjectExportJobView {
        let quality = or_core::ExportQuality::parse(quality.as_deref().unwrap_or("quality"));
        // The destination's extension decides the profile UNLESS the caller
        // named one, because a PNG sequence writes a FOLDER: a folder called
        // `episode-frames` carries no extension to read, so an extension rule
        // alone can never reach that profile.
        let named = profile
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let profile = match named {
            Some(name) => match export_profile_for_wire(name) {
                Some(profile) => profile,
                None => {
                    return export_job_view(ExportResponse::failure(
                        "INVALID_EXPORT_PROFILE",
                        "unknown export profile; use mp4, webm, ffv1, wav, or png",
                    ));
                }
            },
            None => {
                let Some(profile) = std::path::Path::new(&destination)
                    .extension()
                    .and_then(std::ffi::OsStr::to_str)
                    .map(str::to_ascii_lowercase)
                    .as_deref()
                    .and_then(export_profile_for_extension)
                else {
                    return export_job_view(ExportResponse::failure(
                        "INVALID_EXPORT_PROFILE",
                        "choose a destination ending in .mp4, .mkv, .webm, or .wav, or name a profile",
                    ));
                };
                profile
            }
        };
        // A named profile and a contradicting extension is a caller mistake that
        // would otherwise produce a correct container behind the wrong file
        // name, which every program that opens files by extension then reports
        // as corrupt.
        if named.is_some()
            && let Some(from_name) = std::path::Path::new(&destination)
                .extension()
                .and_then(std::ffi::OsStr::to_str)
                .map(str::to_ascii_lowercase)
                .as_deref()
                .and_then(export_profile_for_extension)
            && from_name.extension() != profile.extension()
            && !profile.writes_directory()
        {
            return export_job_view(ExportResponse::failure(
                "INVALID_EXPORT_PROFILE",
                format!(
                    "the destination ends in .{} but the .{} profile was chosen",
                    from_name.extension(),
                    profile.extension()
                ),
            ));
        }
        // The writer stages beside the destination, so a folder that refuses a
        // new directory refuses the whole export. Answering here keeps the
        // failure immediate and names the folder while the owner still has the
        // export dialog in front of them. A SEQUENCE is the exception: its
        // destination is a folder the export CREATES, so the question is whether
        // the folder holding it accepts a new entry, and whether the sequence
        // folder itself is empty enough to write into.
        let destination_check = if profile.writes_directory() {
            let destination_path = std::path::Path::new(&destination);
            let reuse_path = reuse_from.as_deref().map(std::path::Path::new);
            // Re-exporting a sequence over the delivery it is copying unchanged
            // frames from is the one case where a non-empty folder is the point.
            // Every other sequence still needs a folder of its own, because there
            // is nothing to reuse and a mixture is just a mixture.
            if or_media::sequence_refreshes_in_place(destination_path, reuse_path) {
                or_media::check_sequence_refresh_destination(destination_path)
            } else {
                or_media::check_sequence_destination(destination_path)
            }
        } else {
            or_media::check_export_destination(std::path::Path::new(&destination))
        };
        if let Err(error) = destination_check {
            return export_job_view(ExportResponse::failure(
                "EXPORT_DESTINATION_NOT_WRITABLE",
                error.to_string(),
            ));
        }
        // The profile is a preference from Settings, resolved here so the export
        // job carries a typed decision instead of re-reading the setting later.
        let performance = match performance_profile
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            None => or_core::ExportPerformance::default(),
            Some(value) => match or_core::PerformanceProfile::parse(value) {
                Some(profile) => or_core::ExportPerformance {
                    profile,
                    preferred_h264_encoder: preferred_h264_encoder
                        .map(|name| name.trim().to_owned())
                        .filter(|name| !name.is_empty()),
                },
                None => {
                    return export_job_view(ExportResponse::failure(
                        "INVALID_EXPORT_PERFORMANCE",
                        "unknown performance profile; use automatic",
                    ));
                }
            },
        };
        let (project_id, project_instance_id, expected_project_revision) =
            match parse_session_identity(&project_id, &project_instance_id, expected_revision) {
                Ok(identity) => identity,
                Err(error) => {
                    return export_job_view(ExportResponse::failure(error.code, error.message));
                }
            };
        self.handle_export_application_request(ExportRequest::Start {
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
            settings: settings.into(),
        })
    }

    pub fn export_status(
        &self,
        project_id: String,
        project_instance_id: String,
        job_id: String,
    ) -> ProjectExportJobView {
        let (project_id, project_instance_id) =
            match parse_export_identity(&project_id, &project_instance_id) {
                Ok(identity) => identity,
                Err(error) => {
                    return export_job_view(ExportResponse::failure(error.code, error.message));
                }
            };
        let job_id = match JobId::from_str(&job_id) {
            Ok(job_id) => job_id,
            Err(error) => {
                return export_job_view(ExportResponse::failure(
                    "INVALID_EXPORT_JOB_ID",
                    error.to_string(),
                ));
            }
        };
        self.handle_export_application_request(ExportRequest::Status {
            project_id,
            project_instance_id,
            job_id,
        })
    }

    pub fn cancel_export(
        &self,
        project_id: String,
        project_instance_id: String,
        job_id: String,
    ) -> ProjectExportJobView {
        let (project_id, project_instance_id) =
            match parse_export_identity(&project_id, &project_instance_id) {
                Ok(identity) => identity,
                Err(error) => {
                    return export_job_view(ExportResponse::failure(error.code, error.message));
                }
            };
        let job_id = match JobId::from_str(&job_id) {
            Ok(job_id) => job_id,
            Err(error) => {
                return export_job_view(ExportResponse::failure(
                    "INVALID_EXPORT_JOB_ID",
                    error.to_string(),
                ));
            }
        };
        self.handle_export_application_request(ExportRequest::Cancel {
            project_id,
            project_instance_id,
            job_id,
        })
    }

    /// The one global export queue every project window and web surface shares.
    pub fn export_queue_snapshot(&self) -> ProjectExportQueueSnapshotView {
        export_queue_snapshot_view(&or_core::export_queue().snapshot())
    }

    /// Reorders one WAITING export by its zero-based waiting index.
    ///
    /// A running or already finished item is refused cleanly with the latest
    /// snapshot so a UI that raced the worker can redraw the truth.
    pub fn reorder_export_queue(
        &self,
        job_id: String,
        new_waiting_index: u32,
    ) -> ProjectExportQueueResultView {
        let parsed = match JobId::from_str(&job_id) {
            Ok(job_id) => job_id,
            Err(error) => {
                let snapshot = or_core::export_queue().snapshot();
                return ProjectExportQueueResultView {
                    succeeded: false,
                    error_code: "INVALID_EXPORT_JOB_ID".to_owned(),
                    message: error.to_string(),
                    snapshot: export_queue_snapshot_view(&snapshot),
                };
            }
        };
        match or_core::export_queue().reorder_waiting(parsed, new_waiting_index as usize) {
            Ok(snapshot) => ProjectExportQueueResultView {
                succeeded: true,
                error_code: String::new(),
                message: "Export queue reordered.".to_owned(),
                snapshot: export_queue_snapshot_view(&snapshot),
            },
            Err(error) => ProjectExportQueueResultView {
                succeeded: false,
                error_code: error.code().to_owned(),
                message: error.message(),
                snapshot: export_queue_snapshot_view(&error.snapshot()),
            },
        }
    }

    /// Cancels a running or waiting export in the global queue.
    pub fn cancel_export_queue(&self, job_id: String) -> ProjectExportQueueResultView {
        let parsed = match JobId::from_str(&job_id) {
            Ok(job_id) => job_id,
            Err(error) => {
                let snapshot = or_core::export_queue().snapshot();
                return ProjectExportQueueResultView {
                    succeeded: false,
                    error_code: "INVALID_EXPORT_JOB_ID".to_owned(),
                    message: error.to_string(),
                    snapshot: export_queue_snapshot_view(&snapshot),
                };
            }
        };
        match or_core::export_queue().cancel(parsed) {
            Ok(snapshot) => ProjectExportQueueResultView {
                succeeded: true,
                error_code: String::new(),
                message: "Export cancellation handled.".to_owned(),
                snapshot: export_queue_snapshot_view(&snapshot),
            },
            Err(error) => ProjectExportQueueResultView {
                succeeded: false,
                error_code: error.code().to_owned(),
                message: error.message(),
                snapshot: export_queue_snapshot_view(&error.snapshot()),
            },
        }
    }

    /// Clears the finished section of the global export queue.
    pub fn clear_finished_export_queue(&self) -> ProjectExportQueueSnapshotView {
        export_queue_snapshot_view(&or_core::export_queue().clear_finished())
    }

    fn handle_export_application_request(&self, request: ExportRequest) -> ProjectExportJobView {
        match self
            .host
            .handle_application_request(ApplicationRequest::Export(request))
        {
            Ok(ApplicationResponse::Export(response)) => export_job_view(response),
            Ok(ApplicationResponse::Error(error)) => export_job_view(ExportResponse::failure(
                "EXPORT_REQUEST_FAILED",
                error.to_string(),
            )),
            Ok(_) => export_job_view(ExportResponse::failure(
                "UNEXPECTED_EXPORT_RESPONSE",
                "project host returned an unexpected export response",
            )),
            Err(error) => export_job_view(ExportResponse::failure(
                "EXPORT_HOST_UNAVAILABLE",
                error.to_string(),
            )),
        }
    }

    /// Runs the shared teardown a closing session owes its runtimes and drops
    /// the caches that were charged to the project that just ended.
    ///
    /// Called by `close` and by the browser surface's own close (a project the
    /// browser opened owns its host; the desktop window owns no tab for it and
    /// never calls `close`). It does NOT decide the dirty policy: the caller has
    /// already done that through the live host. `unregister_open_project` is
    /// here because every close path drops the registry entry.
    fn release_session_resources(&mut self) -> Result<(), crate::preview::PreviewError> {
        let preview_shutdown = self.preview_runtime.shutdown();
        if let Some(service) = self.media_artifact_service.take() {
            service.shutdown();
        }
        unregister_open_project(&self.project_path);
        crate::preview::release_project_caches();
        preview_shutdown
    }

    /// Completes a close the browser surface started on a project it owns.
    ///
    /// `SharedProjectHost::close_shared` marks the shared session closing and
    /// publishes the event, but it stops no IPC server and drains no preview
    /// runtime. A browser-opened project's handle owns both (the desktop tab
    /// handle also owns them, which is why a borrowed entry must never take
    /// this path). Without this teardown the local IPC worker thread kept the
    /// live host — and through its export/motion handlers the preview runtime
    /// and every cached decoder session — alive after `/api/close`, so each
    /// open/play/close cycle leaked its `av:*` decoders and file descriptors.
    pub(crate) fn close_owned(
        &mut self,
        discard_unsaved: bool,
        discard_recovery_checkpoint: bool,
    ) -> Result<(), or_ipc::LiveProjectHostError> {
        self.host
            .shutdown_with_recovery_policy(discard_unsaved, discard_recovery_checkpoint)?;
        let _ = self.release_session_resources();
        Ok(())
    }

    pub fn close(
        &mut self,
        discard_unsaved: bool,
        discard_recovery_checkpoint: bool,
    ) -> ProjectActionResult {
        match self
            .host
            .shutdown_with_recovery_policy(discard_unsaved, discard_recovery_checkpoint)
        {
            Ok(()) => {
                if let Err(error) = self.release_session_resources() {
                    return ProjectActionResult {
                        succeeded: false,
                        error_code: error.code.to_owned(),
                        message: error.message,
                        view: None,
                    };
                }
                ProjectActionResult {
                    succeeded: true,
                    error_code: String::new(),
                    message: String::new(),
                    view: None,
                }
            }
            Err(error) => action_error(host_error(error)),
        }
    }

    pub fn subscribe_events(
        &self,
        sink: StreamSink<ProjectHostEventView>,
    ) -> Result<(), ProjectBridgeError> {
        let receiver = self.host.subscribe_events().map_err(host_error)?;
        thread::Builder::new()
            .name("or-flutter-project-events".to_owned())
            .spawn(move || forward_events(receiver, sink))
            .map_err(|error| ProjectBridgeError {
                code: "EVENT_SUBSCRIPTION_FAILED".to_owned(),
                message: error.to_string(),
            })?;
        Ok(())
    }

    pub(crate) fn find_timeline_clip_state(
        &self,
        project_id: &str,
        project_instance_id: &str,
        expected_revision: u64,
        track_id: &str,
        clip_id: &str,
    ) -> Result<
        (
            ProjectId,
            ProjectInstanceId,
            ProjectRevision,
            TrackKind,
            TimelineClipState,
        ),
        ProjectBridgeError,
    > {
        find_timeline_clip_state_host(
            &self.host.shared_handle(),
            project_id,
            project_instance_id,
            expected_revision,
            track_id,
            clip_id,
        )
    }

    fn command(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        command_id: &str,
        name: Option<String>,
    ) -> ProjectActionResult {
        let (project_id, project_instance_id, revision) =
            match parse_session_identity(&project_id, &project_instance_id, expected_revision) {
                Ok(identity) => identity,
                Err(error) => return action_error(error),
            };
        let envelope = match (command_id, name) {
            ("project.rename", Some(name)) => {
                CommandEnvelope::rename_project(project_id, project_instance_id, revision, name)
            }
            ("history.undo", None) => {
                CommandEnvelope::undo(project_id, project_instance_id, revision)
            }
            ("history.redo", None) => {
                CommandEnvelope::redo(project_id, project_instance_id, revision)
            }
            _ => {
                return ProjectActionResult {
                    succeeded: false,
                    error_code: "INVALID_COMMAND".to_owned(),
                    message: "The requested project action is not supported.".to_owned(),
                    view: None,
                };
            }
        };
        self.dispatch_command(envelope)
    }

    pub(crate) fn timeline_command(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        build: impl FnOnce(ProjectId, ProjectInstanceId, ProjectRevision) -> CommandEnvelope,
    ) -> ProjectActionResult {
        let (project_id, project_instance_id, revision) =
            match parse_session_identity(&project_id, &project_instance_id, expected_revision) {
                Ok(identity) => identity,
                Err(error) => return action_error(error),
            };
        self.dispatch_command(build(project_id, project_instance_id, revision))
    }

    pub(crate) fn query(&self, request: QueryEnvelope) -> Result<QueryResult, ProjectBridgeError> {
        query_host(&self.host.shared_handle(), request)
    }

    /// Writes the live cut as OpenTimelineIO text, reporting what it could not carry.
    ///
    /// The document is the project's own; the caller decides where the text goes,
    /// because a window saves a file and a browser downloads one.
    pub fn export_otio(&self) -> Result<ProjectOtioExportView, ProjectBridgeError> {
        let export = self
            .host
            .shared_handle()
            .export_otio()
            .map_err(host_error)?;
        let complete = export.is_complete();
        Ok(ProjectOtioExportView {
            json: export.json,
            clips: export.clips as u32,
            gaps: export.gaps as u32,
            complete,
            skipped: export
                .skipped
                .into_iter()
                .map(|skipped| ProjectOtioSkippedView {
                    track: skipped.track,
                    content: skipped.content.to_owned(),
                })
                .collect(),
        })
    }

    /// Adds the tracks and clips an OpenTimelineIO file names to the open project.
    ///
    /// The same rules the CLI verb applies: every reference is resolved before a
    /// single command runs, so a missing media file leaves no half-built timeline;
    /// a reference this host cannot resolve is reported and its clip skipped
    /// rather than placed against a guess. Each command goes through the host's
    /// validated path and publishes its event, so the window and the page redraw
    /// as the import lands.
    pub fn import_otio(&self, path: String) -> Result<ProjectOtioImportView, ProjectBridgeError> {
        let text = std::fs::read_to_string(&path).map_err(|error| ProjectBridgeError {
            code: "OTIO_FILE_UNREADABLE".to_owned(),
            message: format!("The timeline could not be read: {error}"),
        })?;
        let imported = or_core::import_otio(&text).map_err(|error| ProjectBridgeError {
            code: error.code().to_owned(),
            message: error.to_string(),
        })?;

        let existing = self.all_media_items()?;
        let mut resolved: std::collections::HashMap<String, or_core::MediaId> =
            std::collections::HashMap::new();
        let mut resolved_items: std::collections::HashMap<or_core::MediaId, or_core::MediaItem> =
            std::collections::HashMap::new();
        let mut unresolved: Vec<String> = Vec::new();
        for track in &imported.tracks {
            for clip in &track.clips {
                let Some(target) = clip.target.as_deref() else {
                    continue;
                };
                if resolved.contains_key(target) {
                    continue;
                }
                if let Some(item) = existing.iter().find(|item| item.source().uri() == target) {
                    resolved.insert(target.to_owned(), item.id());
                    continue;
                }
                let Some(file) = or_core::MediaSourceRef::local_file(target)
                    .ok()
                    .and_then(|reference| reference.to_file_path().ok())
                    .filter(|file| file.is_file())
                else {
                    unresolved.push(target.to_owned());
                    continue;
                };
                let item = prepare_import_source(&file.to_string_lossy()).map_err(|error| {
                    ProjectBridgeError {
                        code: error.code_str().to_owned(),
                        message: error.to_string(),
                    }
                })?;
                let id = self.add_media_item(item.clone())?;
                resolved.insert(target.to_owned(), id);
                resolved_items.insert(id, item);
            }
        }

        let mut tracks = 0u32;
        let mut clips = 0u32;
        let mut skipped = 0u32;
        let mut mismatched: Vec<String> = Vec::new();
        for track in &imported.tracks {
            let kind = match track.kind {
                or_core::TrackKind::Audio => "audio",
                _ => "video",
            };
            // Which of its clips can this track actually hold? A timeline can
            // name a sound file on a Video track (or a picture on an Audio one);
            // inserting it would fail after the media and the track had already
            // landed, so the clips that cannot play are counted before anything
            // is added. A track with nothing placeable is not created at all.
            let mut placeable = 0usize;
            for clip in &track.clips {
                let Some(media_id) = clip
                    .target
                    .as_deref()
                    .and_then(|target| resolved.get(target))
                    .copied()
                else {
                    continue;
                };
                let fits = resolved_items
                    .get(&media_id)
                    .is_some_and(|item| Self::media_fits(item, track.kind));
                if fits && !clip.duration.is_zero() {
                    placeable += 1;
                }
            }
            if placeable == 0 {
                for clip in &track.clips {
                    if clip.target.as_deref().is_some_and(|target| {
                        resolved.get(target).is_some_and(|media_id| {
                            resolved_items
                                .get(media_id)
                                .is_some_and(|item| !Self::media_fits(item, track.kind))
                        })
                    }) {
                        let target = clip.target.clone().unwrap_or_default();
                        if !mismatched.contains(&target) {
                            mismatched.push(target);
                        }
                    }
                    skipped += 1;
                }
                continue;
            }
            let track_id = or_core::TrackId::generate();
            self.dispatch_named_command(
                "timeline.track.add",
                serde_json::json!({ "track_id": track_id, "kind": kind }),
            )?;
            tracks += 1;
            for clip in &track.clips {
                let Some(media_id) = clip
                    .target
                    .as_deref()
                    .and_then(|target| resolved.get(target))
                    .copied()
                else {
                    skipped += 1;
                    continue;
                };
                let fits = resolved_items
                    .get(&media_id)
                    .is_some_and(|item| Self::media_fits(item, track.kind));
                if !fits {
                    let target = clip.target.clone().unwrap_or_default();
                    if !mismatched.contains(&target) {
                        mismatched.push(target);
                    }
                    skipped += 1;
                    continue;
                }
                if clip.duration.is_zero() {
                    skipped += 1;
                    continue;
                }
                let settings = match track.kind {
                    or_core::TrackKind::Audio => {
                        or_core::ClipSettings::Audio(or_core::AudioSettings::default())
                    }
                    _ => or_core::ClipSettings::Visual(or_core::VisualSettings::default()),
                };
                let mut content = serde_json::json!({
                    "type": "media",
                    "media_id": media_id,
                    "source_range": {
                        "start": clip.source_start,
                        "duration": clip.source_duration,
                    },
                });
                if clip.source_duration != clip.duration {
                    // A clip that does not play its source one-for-one states the
                    // rate, exactly as the editing surface does.
                    let numerator = u32::try_from(
                        i128::from(clip.source_duration.numerator())
                            * i128::from(clip.duration.denominator())
                            / i128::from(clip.duration.numerator()).max(1),
                    )
                    .ok()
                    .filter(|value| *value > 0);
                    let denominator = clip.source_duration.denominator();
                    if let (Some(numerator), true) = (numerator, denominator > 0) {
                        content["playback_rate"] = serde_json::json!({ "numerator": numerator, "denominator": denominator });
                    }
                }
                self.dispatch_named_command(
                    "timeline.clip.insert_content",
                    serde_json::json!({
                        "clip_id": or_core::ClipId::generate(),
                        "track_id": track_id,
                        "timeline_start": clip.start,
                        "timeline_duration": clip.duration,
                        "content": content,
                        "settings": serde_json::to_value(settings).expect("settings encode"),
                    }),
                )?;
                clips += 1;
            }
        }
        Ok(ProjectOtioImportView {
            tracks,
            clips,
            skipped,
            unresolved,
            mismatched,
        })
    }

    /// Whether a media file carries a stream the track can play.
    ///
    /// The timeline's own validation refuses an incompatible insert; asking the
    /// question before the command runs is what keeps a refused clip from leaving
    /// a track (or a library row) behind.
    fn media_fits(item: &or_core::MediaItem, kind: or_core::TrackKind) -> bool {
        match kind {
            or_core::TrackKind::Audio => item
                .metadata()
                .streams()
                .iter()
                .any(|stream| matches!(stream, or_core::MediaStreamMetadata::Audio(_))),
            or_core::TrackKind::Text | or_core::TrackKind::Caption => false,
            or_core::TrackKind::Video => item
                .metadata()
                .streams()
                .iter()
                .any(|stream| matches!(stream, or_core::MediaStreamMetadata::Video(_))),
        }
    }

    /// Every media item the project has, read in pages.
    ///
    /// An import asks "is this reference already in the library" for each clip, and
    /// the answer must be about the whole library rather than about one page.
    pub(crate) fn all_media_items(&self) -> Result<Vec<or_core::MediaItem>, ProjectBridgeError> {
        let mut items = Vec::new();
        let mut offset = 0usize;
        loop {
            let summary = self.host.describe().map_err(host_error)?;
            let request = QueryEnvelope::media_list(
                summary.summary.project_id,
                summary.summary.project_instance_id,
                offset,
                100,
                None,
            );
            let result = match self
                .host
                .handle_application_request(ApplicationRequest::Query(request))
            {
                Ok(ApplicationResponse::Query(result)) => result,
                Ok(ApplicationResponse::Error(error)) => {
                    return Err(operation_bridge_error(error));
                }
                Ok(_) => return Err(unexpected_response_error()),
                Err(error) => return Err(host_error(error)),
            };
            let Some(page) = result.media_page else {
                return Err(unexpected_response_error());
            };
            items.extend(page.items.iter().cloned());
            match page.next_offset {
                Some(next) => offset = next,
                None => break,
            }
        }
        Ok(items)
    }

    /// Adds one media item at the revision the host reports now.
    fn add_media_item(
        &self,
        item: or_core::MediaItem,
    ) -> Result<or_core::MediaId, ProjectBridgeError> {
        let id = item.id();
        let summary = self.host.describe().map_err(host_error)?.summary;
        let envelope = CommandEnvelope::add_media(
            summary.project_id,
            summary.project_instance_id,
            summary.project_revision,
            item,
        );
        match self
            .host
            .handle_application_request(ApplicationRequest::Command(envelope))
        {
            Ok(ApplicationResponse::Command(_) | ApplicationResponse::Transaction(_)) => Ok(id),
            Ok(ApplicationResponse::Error(error)) => Err(operation_bridge_error(error)),
            Ok(_) => Err(unexpected_response_error()),
            Err(error) => Err(host_error(error)),
        }
    }

    /// Runs one catalogued command at the revision the host reports now.
    pub(crate) fn dispatch_named_command(
        &self,
        command_id: &str,
        arguments: serde_json::Value,
    ) -> Result<(), ProjectBridgeError> {
        let descriptor = or_core::command_catalog()
            .iter()
            .find(|descriptor| descriptor.id == command_id)
            .ok_or_else(|| ProjectBridgeError {
                code: "UNKNOWN_COMMAND".to_owned(),
                message: format!("{command_id} is not in the command catalog"),
            })?;
        let summary = self.host.describe().map_err(host_error)?.summary;
        let envelope = CommandEnvelope {
            command_id: command_id.to_owned(),
            schema_version: descriptor.schema_version,
            project_id: summary.project_id,
            project_instance_id: summary.project_instance_id,
            expected_project_revision: summary.project_revision,
            arguments,
        };
        match self
            .host
            .handle_application_request(ApplicationRequest::Command(envelope))
        {
            Ok(ApplicationResponse::Command(_) | ApplicationResponse::Transaction(_)) => Ok(()),
            Ok(ApplicationResponse::Error(error)) => Err(operation_bridge_error(error)),
            Ok(_) => Err(unexpected_response_error()),
            Err(error) => Err(host_error(error)),
        }
    }

    pub(crate) fn dispatch_command(&self, envelope: CommandEnvelope) -> ProjectActionResult {
        match self
            .host
            .handle_application_request(ApplicationRequest::Command(envelope))
        {
            Ok(ApplicationResponse::Command(_) | ApplicationResponse::Transaction(_)) => {
                ProjectActionResult {
                    succeeded: true,
                    error_code: String::new(),
                    message: String::new(),
                    view: self.project_view().ok(),
                }
            }
            Ok(ApplicationResponse::Error(error)) => action_operation_error(error),
            Ok(_) => ProjectActionResult {
                succeeded: false,
                error_code: "UNEXPECTED_RESPONSE".to_owned(),
                message: "The project host returned an unexpected response.".to_owned(),
                view: None,
            },
            Err(error) => action_error(host_error(error)),
        }
    }

    pub(crate) fn project_view(&self) -> Result<ProjectView, LiveProjectHostError> {
        let result = self.host.describe()?;
        Ok(view_from_query(
            &result,
            self.host.is_dirty()?,
            self.host.descriptor_path(),
        ))
    }
}

fn rational_time_millis(value: RationalTime) -> Result<u64, ProjectBridgeError> {
    let scaled = i128::from(value.numerator()) * 1_000;
    let denominator = i128::from(value.denominator());
    if scaled < 0 || scaled % denominator != 0 {
        return Err(caption_time_error());
    }
    u64::try_from(scaled / denominator).map_err(|_| caption_time_error())
}

fn caption_time_error() -> ProjectBridgeError {
    ProjectBridgeError {
        code: "CAPTION_TIME_OVERFLOW".to_owned(),
        message: "A caption time is outside the supported project range.".to_owned(),
    }
}

pub(crate) fn prepare_import_source(source: &str) -> Result<MediaItem, or_core::MediaImportError> {
    let source = rasterize_if_vector(source)?;
    let item = probe_import_source(&source)?;
    ensure_decoders_available(&item)?;
    Ok(item)
}

/// Turns an imported vector file into a PNG the media pipeline can open.
///
/// The shipped FFmpeg profile has no SVG decoder, so without this an SVG would
/// be refused at probe time and the owner would be told their logo is
/// unsupported. The rasterised copy lives in the app cache under the vector's
/// own stem, so the library shows `logo.png` rather than a hash, and importing
/// the same file twice reuses the bytes instead of rasterising them again.
fn rasterize_if_vector(source: &str) -> Result<String, or_core::MediaImportError> {
    let path = Path::new(source);
    if !or_media::svg::is_svg_path(path) {
        return Ok(source.to_owned());
    }
    let bytes = std::fs::read(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            or_core::MediaImportError::SourceNotFound
        } else {
            or_core::MediaImportError::SourceUnavailable
        }
    })?;
    let raster =
        or_media::svg::rasterize(&bytes, or_media::svg::MAX_SVG_EDGE).map_err(|error| {
            or_core::MediaImportError::Vector {
                reason: error.message().to_owned(),
            }
        })?;
    let folder = vector_cache_root().ok_or(or_core::MediaImportError::SourceUnavailable)?;
    std::fs::create_dir_all(&folder).map_err(|_| or_core::MediaImportError::SourceUnavailable)?;
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or("vector");
    let target = folder.join(format!("{stem}.png"));
    if std::fs::read(&target).ok().as_deref() != Some(raster.png.as_slice()) {
        std::fs::write(&target, &raster.png)
            .map_err(|_| or_core::MediaImportError::SourceUnavailable)?;
    }
    Ok(target.to_string_lossy().into_owned())
}

/// The cache folder rasterised vectors live in, beside the preview artifacts.
fn vector_cache_root() -> Option<PathBuf> {
    crate::api::media_artifact_config::media_artifact_cache_root()
        .and_then(|root| root.parent().map(|parent| parent.join("vector-artifacts")))
}

/// Rejects a file whose codecs this build cannot decode.
///
/// The static import matrix names what the product supports; the linked FFmpeg
/// build decides what it can actually play. Checking here turns a late
/// "unsupported codec" at the first preview frame into an import-time message
/// the person can act on.
fn ensure_decoders_available(item: &MediaItem) -> Result<(), or_core::MediaImportError> {
    let mut first_video_codec = None;
    for stream in item.metadata().streams() {
        let codec = match stream {
            or_core::MediaStreamMetadata::Video(stream) => stream.codec_name(),
            or_core::MediaStreamMetadata::Audio(stream) => stream.codec_name(),
            or_core::MediaStreamMetadata::Other(_) => None,
        };
        if let Some(codec) = codec.filter(|codec| !or_media::decoder_available(codec)) {
            return Err(or_core::MediaImportError::DecoderUnavailable {
                codec: codec.to_owned(),
            });
        }
    }
    for stream in item.metadata().streams() {
        if let or_core::MediaStreamMetadata::Video(stream) = stream {
            first_video_codec = stream.codec_name().map(str::to_owned);
            break;
        }
    }
    let Some(codec) = first_video_codec else {
        return Ok(());
    };
    if codec == "scene3d" {
        return Ok(());
    }
    // Carrying a decoder is not the same as being able to decode: the pinned
    // AV1 decoder routes through VideoToolbox and fails on a Mac without AV1
    // hardware support. Prove it once here instead of admitting a clip that
    // cannot play.
    match or_media::video_frame_decodes(item.source()) {
        Ok(()) => Ok(()),
        Err(reason) => Err(or_core::MediaImportError::DecodeUnavailable { codec, reason }),
    }
}

fn probe_import_source(source: &str) -> Result<MediaItem, or_core::MediaImportError> {
    // The app reads metadata and draws library pictures through the FFmpeg
    // runtime it links, so an import cannot be admitted by one FFmpeg release
    // and then decoded by another. The call is idempotent and sits here because
    // this is the one place every GUI import and relink passes through.
    or_media::install_linked_runtime();
    #[cfg(target_os = "android")]
    if source.starts_with("content://") {
        let source = MediaSourceRef::android_saf_document_uri(source)
            .map_err(|error| or_core::MediaImportError::InvalidSourceUri(error))?;
        let capability =
            capability_for(&source).ok_or(or_core::MediaImportError::SourceUnavailable)?;
        let probe_output = or_media::probe_seekable_media(&capability)
            .map_err(|_| or_core::MediaImportError::SourceUnavailable)?;
        return prepare_media_import_from_probe(source, &probe_output, capability.len());
    }
    let path = Path::new(source);
    match prepare_media_import(path) {
        Ok(item) => Ok(item),
        // The packaged helper is a separate executable. If it cannot start or
        // exits without reading the file, fall back to the libavformat this
        // process already links for playback and export. A file the helper
        // rejects on its import matrix is not retried: the fallback would refuse
        // it for the same reason and the helper's diagnostic is the better one.
        Err(error) => {
            let helper_failed = matches!(
                &error,
                or_core::MediaImportError::Probe(probe)
                    if matches!(
                        probe.code(),
                        or_core::MediaProbeErrorCode::ProbeFailed
                            | or_core::MediaProbeErrorCode::ProbeBackendUnavailable
                            | or_core::MediaProbeErrorCode::InvalidProbeOutput
                    )
            );
            if !helper_failed {
                return Err(error);
            }
            match or_media::probe_media_path(path) {
                Ok(probe_output) => {
                    prepare_media_import_with_probe(path, &probe_output).map_err(|_| error)
                }
                Err(_) => Err(error),
            }
        }
    }
}

impl MediaArtifactRequestView {
    pub(crate) fn failed(
        media_id: String,
        kind: MediaArtifactKindView,
        error_code: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            media_id,
            kind,
            cache_key: None,
            job_id: None,
            state: MediaArtifactRequestStateView::Failed,
            error_code: Some(error_code.into()),
            message: Some(message.into()),
        }
    }

    pub(crate) fn from_request(
        media_id: String,
        kind: MediaArtifactKindView,
        request: MediaArtifactRequest,
    ) -> Self {
        Self {
            media_id,
            kind,
            cache_key: request.cache_key.map(|cache_key| cache_key.to_hex()),
            job_id: request.job_id.map(|job_id| job_id.to_string()),
            state: match request.state {
                MediaArtifactRequestState::Ready => MediaArtifactRequestStateView::Ready,
                MediaArtifactRequestState::Queued => MediaArtifactRequestStateView::Queued,
                MediaArtifactRequestState::Running => MediaArtifactRequestStateView::Running,
                MediaArtifactRequestState::NotApplicable => {
                    MediaArtifactRequestStateView::NotApplicable
                }
            },
            error_code: None,
            message: None,
        }
    }
}

pub(crate) fn cache_artifact_kind(kind: MediaArtifactKindView) -> CacheArtifactKind {
    match kind {
        MediaArtifactKindView::Thumbnail => CacheArtifactKind::Thumbnail,
        MediaArtifactKindView::Waveform => CacheArtifactKind::Waveform,
    }
}

pub(crate) fn cache_unavailable_error() -> ProjectBridgeError {
    ProjectBridgeError {
        code: "CACHE_UNAVAILABLE".to_owned(),
        message: "media preview cache is unavailable".to_owned(),
    }
}

pub(crate) fn parse_session_identity(
    project_id: &str,
    project_instance_id: &str,
    expected_revision: u64,
) -> Result<(ProjectId, ProjectInstanceId, ProjectRevision), ProjectBridgeError> {
    let project_id = ProjectId::from_str(project_id).map_err(|error| ProjectBridgeError {
        code: "INVALID_PROJECT_ID".to_owned(),
        message: error.to_string(),
    })?;
    let project_instance_id =
        ProjectInstanceId::from_str(project_instance_id).map_err(|error| ProjectBridgeError {
            code: "INVALID_PROJECT_INSTANCE_ID".to_owned(),
            message: error.to_string(),
        })?;
    Ok((
        project_id,
        project_instance_id,
        ProjectRevision::new(expected_revision),
    ))
}

fn read_bounded_caption_file(path: &Path) -> Result<Vec<u8>, ProjectBridgeError> {
    let read_error = || ProjectBridgeError {
        code: "CAPTION_FILE_READ_FAILED".to_owned(),
        message: "The selected subtitle file could not be read.".to_owned(),
    };
    let file = File::open(path).map_err(|_| read_error())?;
    let max_bytes = or_core::MAX_CAPTION_FILE_BYTES;
    if file.metadata().map_err(|_| read_error())?.len() > max_bytes as u64 {
        return Err(ProjectBridgeError {
            code: "CAPTION_FILE_TOO_LARGE".to_owned(),
            message: "The subtitle file exceeds the 8 MiB import limit.".to_owned(),
        });
    }
    let mut bytes = Vec::new();
    bytes
        .try_reserve(max_bytes.min(file.metadata().map_err(|_| read_error())?.len() as usize))
        .map_err(|_| ProjectBridgeError {
            code: "CAPTION_FILE_READ_FAILED".to_owned(),
            message: "There is not enough memory to read the selected subtitle file.".to_owned(),
        })?;
    file.take(max_bytes as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| read_error())?;
    if bytes.len() > max_bytes {
        return Err(ProjectBridgeError {
            code: "CAPTION_FILE_TOO_LARGE".to_owned(),
            message: "The subtitle file exceeds the 8 MiB import limit.".to_owned(),
        });
    }
    Ok(bytes)
}

pub(crate) fn revision_conflict_error() -> ProjectBridgeError {
    ProjectBridgeError {
        code: "REVISION_CONFLICT".to_owned(),
        message: "The project changed while captions were being exported.".to_owned(),
    }
}

fn write_caption_file_atomically(path: &Path, bytes: &[u8]) -> Result<(), ProjectBridgeError> {
    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(|| ProjectBridgeError {
            code: "CAPTION_EXPORT_PATH_INVALID".to_owned(),
            message: "Choose a valid caption export location.".to_owned(),
        })?;
    let name = path.file_name().ok_or_else(|| ProjectBridgeError {
        code: "CAPTION_EXPORT_PATH_INVALID".to_owned(),
        message: "Choose a valid caption export location.".to_owned(),
    })?;
    let temporary = parent.join(format!(
        ".{}.or-caption-{}-{}.tmp",
        name.to_string_lossy(),
        std::process::id(),
        NEXT_TEMP.fetch_add(1, Ordering::Relaxed),
    ));
    let operation = || -> std::io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temporary, path)
    };
    if let Err(error) = operation() {
        let _ = fs::remove_file(&temporary);
        return Err(ProjectBridgeError {
            code: "CAPTION_EXPORT_FAILED".to_owned(),
            message: format!("The caption file could not be saved: {error}"),
        });
    }
    Ok(())
}

/// Reads the provenance sidecar a companion tool wrote beside the media.
fn media_provenance(item: &MediaItem) -> Option<or_core::ToolProvenance> {
    let path = item.source().to_file_path().ok()?;
    let sidecar = or_core::ToolProvenance::sidecar_path(&path);
    let text = std::fs::read_to_string(sidecar).ok()?;
    or_core::ToolProvenance::from_json(&text).ok()
}

/// A duration in seconds, as a person reads it.
///
/// The duration is stored as an exact fraction, and the tile used to print it
/// that way: a 5.885 875 s narration from an 8 kHz source read
/// `47087/8000 s`. Nobody divides fractions in their head to find out how long
/// a clip is, so the tile states seconds to millisecond precision and drops the
/// trailing zeroes: `5.886 s`, `12 s`, `0.512 s`.
fn duration_label(duration: RationalTime) -> String {
    let denominator = duration.denominator();
    if denominator == 0 {
        return "0 s".to_owned();
    }
    let seconds = duration.numerator() as f64 / f64::from(denominator);
    // A positive duration shorter than a millisecond would print as `0 s`,
    // which reads as "empty"; spend the extra digits instead.
    let decimals = if seconds != 0.0 && seconds.abs() < 0.001 {
        6
    } else {
        3
    };
    let mut text = format!("{seconds:.decimals$}");
    if text.contains('.') {
        text = text.trim_end_matches('0').trim_end_matches('.').to_owned();
    }
    format!("{text} s")
}

/// The file's own name, from a source URI.
///
/// `file:///Users/me/Movies/mo1.wav` names `mo1.wav`; a source with no path
/// falls back to the whole string rather than to an identifier. This is the one
/// place the bridge decides what a clip is called, so the timeline, the
/// inspector and the library cannot disagree about it.
///
/// The name is read out of the URI text, not through `to_file_path`: that maps
/// a `file:` URI onto the *host's* path rules, so a POSIX-shaped URI on Windows
/// fails to convert and the escaped name would come back undecoded. Decoding the
/// last segment is host-independent and is what the name means either way.
fn media_display_name(source_uri: &str) -> String {
    let normalized = source_uri.replace('\\', "/");
    let last = normalized.rsplit('/').find(|segment| !segment.is_empty());
    match last {
        Some(segment) => percent_decode(segment),
        None => source_uri.to_owned(),
    }
}

/// Decodes the percent-escapes a URI carries into the bytes the file system
/// actually holds, so `my%20clip%20%232.mov` is named `my clip #2.mov`.
///
/// A malformed or non-UTF-8 escape is left as written: a name that is merely
/// ugly is better than a name that is lost.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut walk = 0;
    while walk < bytes.len() {
        if bytes[walk] == b'%'
            && walk + 2 < bytes.len()
            && let (Some(high), Some(low)) =
                (hex_digit(bytes[walk + 1]), hex_digit(bytes[walk + 2]))
        {
            decoded.push(high * 16 + low);
            walk += 3;
            continue;
        }
        decoded.push(bytes[walk]);
        walk += 1;
    }
    String::from_utf8(decoded).unwrap_or_else(|_| text.to_owned())
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Whether a media source points at a file this host can see.
///
/// The distinction that matters: `None` means "not a local file this host can
/// inspect", which must not be reported as missing; `Some(false)` means a local
/// file that is not there, which the user has to be told about.
// One answer, in the core: the app draws a missing source as a warning on the
// library row and `or media list` prints the same item, so two copies of this
// rule are two chances to disagree about whether a file is there.
fn source_is_available(source: &or_core::MediaSourceRef) -> bool {
    source.is_available()
}

fn media_item_view(item: &MediaItem) -> ProjectMediaItemView {
    let metadata = item.metadata();
    let video_details = metadata.streams().iter().find_map(|stream| match stream {
        MediaStreamMetadata::Video(video) => {
            let codec = video
                .codec_name()
                .map(|codec| format!(" {codec}"))
                .unwrap_or_default();
            Some(format!("{}×{}{}", video.width(), video.height(), codec))
        }
        _ => None,
    });
    let audio_details = metadata.streams().iter().find_map(|stream| match stream {
        MediaStreamMetadata::Audio(audio) => {
            let mut details = Vec::new();
            if let Some(rate) = audio.sample_rate() {
                details.push(format!("{rate} Hz"));
            }
            if let Some(channels) = audio.channels() {
                details.push(format!("{channels} ch"));
            }
            if let Some(layout) = audio.channel_layout() {
                details.push(layout.to_owned());
            }
            if let Some(codec) = audio.codec_name() {
                details.push(codec.to_owned());
            }
            Some(if details.is_empty() {
                "Audio".to_owned()
            } else {
                details.join(" ")
            })
        }
        _ => None,
    });
    let provenance = media_provenance(item);
    let asset_id = item.asset_id().map(str::to_owned);
    let asset_credit = item
        .asset_id()
        .and_then(or_core::attribution_for)
        .map(str::to_owned);
    ProjectMediaItemView {
        media_id: item.id().to_string(),
        source_uri: item.source().uri().to_owned(),
        asset_id,
        asset_credit,
        format_names: metadata.format_names().to_vec(),
        duration: metadata.duration().map(duration_label),
        video_details,
        audio_details,
        provenance_tool: provenance.as_ref().map(|record| record.tool_name.clone()),
        provenance_version: provenance
            .as_ref()
            .and_then(|record| record.tool_version.clone()),
        provenance_source_project: provenance
            .as_ref()
            .and_then(|record| record.source_project.clone()),
        provenance_manifest: provenance
            .as_ref()
            .and_then(|record| record.source_manifest.clone()),
        provenance_command: provenance.as_ref().map(|record| record.command.join(" ")),
        provenance_output: provenance.as_ref().map(|record| record.output.clone()),
        // Only a media file that actually carries a record names its sidecar;
        // a plain import must not look as though it has one.
        provenance_record: provenance.as_ref().and_then(|_| {
            item.source().to_file_path().ok().map(|path| {
                or_core::ToolProvenance::sidecar_path(&path)
                    .to_string_lossy()
                    .to_string()
            })
        }),
        // A source this host cannot turn into a path is reported available
        // rather than falsely missing — an Android content URI is a real case.
        // A `file:` URI that resolves on *another* platform is not: Windows
        // rejects a URI whose path does not start with a drive letter, so a
        // project made on macOS for `file:///private/tmp/clip.mp4` used to report
        // the deleted file as available and the library showed no warning at all.
        // A `file:` URI is therefore always checkable; only the non-file kinds
        // are excused.
        source_available: source_is_available(item.source()),
        container_duration: metadata.duration().map(rational_time_view),
        first_video_duration: metadata
            .streams()
            .iter()
            .find_map(|stream| match stream {
                MediaStreamMetadata::Video(video) => Some(video.duration()),
                _ => None,
            })
            .flatten()
            .map(rational_time_view),
        first_audio_duration: metadata
            .streams()
            .iter()
            .find_map(|stream| match stream {
                MediaStreamMetadata::Audio(audio) => Some(audio.duration()),
                _ => None,
            })
            .flatten()
            .map(rational_time_view),
    }
}

pub(crate) fn rational_time_view(time: RationalTime) -> RationalTimeView {
    RationalTimeView {
        numerator: time.numerator(),
        denominator: time.denominator(),
    }
}

pub(crate) fn rational_rate_view(rate: RationalRate) -> RationalRateView {
    RationalRateView {
        numerator: rate.numerator(),
        denominator: rate.denominator(),
    }
}

fn parse_export_identity(
    project_id: &str,
    project_instance_id: &str,
) -> Result<(ProjectId, ProjectInstanceId), ProjectBridgeError> {
    let project_id = ProjectId::from_str(project_id).map_err(|error| ProjectBridgeError {
        code: "INVALID_PROJECT_ID".to_owned(),
        message: error.to_string(),
    })?;
    let project_instance_id =
        ProjectInstanceId::from_str(project_instance_id).map_err(|error| ProjectBridgeError {
            code: "INVALID_PROJECT_INSTANCE_ID".to_owned(),
            message: error.to_string(),
        })?;
    Ok((project_id, project_instance_id))
}

fn export_queue_item_view(item: &or_core::ExportQueueItem) -> ProjectExportQueueItemView {
    ProjectExportQueueItemView {
        job_id: item.job_id.to_string(),
        project_id: item.project_id.clone(),
        project_instance_id: item.project_instance_id.clone(),
        project_name: item.project_name.clone(),
        sequence_name: item.sequence_name.clone(),
        project_revision: item.project_revision,
        profile: item.profile.clone(),
        quality: item.quality.clone(),
        resolution: item.resolution.clone(),
        fps: item.fps.clone(),
        output_path: item.output_path.clone(),
        status: item.status.name().to_owned(),
        current_frame: item.current_frame,
        total_frames: item.total_frames,
        position_in_queue: item.position_in_queue as u32,
        error_code: item.error_code.clone(),
        error_message: item.error_message.clone(),
        detail: item.detail.clone(),
        codec: item.codec.clone(),
        video_quality: item.video_quality.clone(),
        width: item.width,
        height: item.height,
        fps_numerator: item.fps_numerator,
        fps_denominator: item.fps_denominator,
        bit_depth: item.bit_depth,
        audio_codec: item.audio_codec.clone(),
        audio_bitrate_bps: item.audio_bitrate_bps,
        audio_sample_rate: item.audio_sample_rate,
        audio_bit_depth: item.audio_bit_depth.clone(),
        audio_channels: item.audio_channels,
        prores_profile: item.prores_profile.clone(),
        fps_now: item.fps_now,
    }
}

pub(crate) fn export_queue_snapshot_view(
    snapshot: &or_core::ExportQueueSnapshot,
) -> ProjectExportQueueSnapshotView {
    ProjectExportQueueSnapshotView {
        running: snapshot.running.as_ref().map(export_queue_item_view),
        waiting: snapshot
            .waiting
            .iter()
            .map(export_queue_item_view)
            .collect(),
        history: snapshot
            .history
            .iter()
            .map(export_queue_item_view)
            .collect(),
    }
}

fn export_job_view(response: ExportResponse) -> ProjectExportJobView {
    let job = response.job;
    ProjectExportJobView {
        succeeded: response.succeeded,
        // The refusal code arrives in `error_code`, put there by
        // `ExportResponse::status` from the job's own record. Reading the record a
        // second time here was a second copy of one rule: a mutant that made this
        // view ignore it changed nothing observable, which is how the duplicate
        // was found rather than argued about.
        error_code: response.error_code,
        message: response.message,
        job_id: job
            .as_ref()
            .map_or_else(String::new, |job| job.id.to_string()),
        state: job
            .as_ref()
            .map_or_else(String::new, |job| job.state.name().to_owned()),
        progress_completed: job
            .as_ref()
            .and_then(|job: &JobSnapshot| job.progress.map(|progress| progress.completed)),
        progress_total: job
            .as_ref()
            .and_then(|job: &JobSnapshot| job.progress.map(|progress| progress.total)),
        progress_fps: job
            .as_ref()
            .and_then(|job: &JobSnapshot| job.progress.and_then(|progress| progress.fps)),
        detail: job.as_ref().and_then(|job| job.detail.clone()),
        failure_message: job.and_then(|job| job.failure_message),
    }
}

fn timeline_track_view(track: &TimelineTrackSummaryV2) -> ProjectTimelineTrackView {
    ProjectTimelineTrackView {
        track_id: track.track_id.to_string(),
        kind: match track.kind {
            TrackKind::Video => TimelineTrackKindView::Video,
            TrackKind::Audio => TimelineTrackKindView::Audio,
            TrackKind::Text => TimelineTrackKindView::Text,
            TrackKind::Caption => TimelineTrackKindView::Caption,
        },
        state: ProjectTimelineTrackStateView {
            locked: track.state.locked(),
            visible: track.state.visible(),
            muted: track.state.muted(),
            solo: track.state.solo(),
            gain_millidecibels: track.state.gain_millidecibels(),
            pan_basis_points: track.state.pan_basis_points(),
            effects: effect_entries_view(track.state.effects(), track.state.bypassed()),
            update_effects: false,
            bus: track.state.bus().map(|bus| bus.to_string()),
            update_bus: false,
            send_basis_points: track.state.send_basis_points(),
            send_is_pre_fader: track.state.send_is_pre_fader(),
            update_send_pre_fader: false,
            update_send: false,
        },
        clip_count: u64::try_from(track.clip_count).expect("bounded count fits in u64"),
    }
}

fn timeline_clip_page_view(
    result: &QueryResult,
    page: &TimelineClipPageV2,
    media_names: &HashMap<MediaId, String>,
    media_with_audio: &HashSet<MediaId>,
    sequence_names: &HashMap<or_core::SequenceId, String>,
) -> ProjectTimelineClipPageView {
    ProjectTimelineClipPageView {
        project_id: result.summary.project_id.to_string(),
        project_instance_id: result.summary.project_instance_id.to_string(),
        project_revision: result.summary.project_revision.value(),
        track_id: page.track_id.to_string(),
        items: page
            .items
            .iter()
            .map(|clip| timeline_clip_view(clip, media_names, media_with_audio, sequence_names))
            .collect(),
        total_count: u64::try_from(page.total_count).expect("bounded count fits in u64"),
        offset: u64::try_from(page.offset).expect("bounded offset fits in u64"),
        limit: u64::try_from(page.limit).expect("bounded limit fits in u64"),
        next_offset: page
            .next_offset
            .map(|value| u64::try_from(value).expect("bounded offset fits in u64")),
    }
}

fn timeline_clip_view(
    clip: &TimelineClipState,
    media_names: &HashMap<MediaId, String>,
    media_with_audio: &HashSet<MediaId>,
    sequence_names: &HashMap<or_core::SequenceId, String>,
) -> ProjectTimelineClipView {
    let (content_kind, media_id, text, formatting, source_start) = match &clip.content {
        ClipContent::Media {
            media_id,
            source_range,
            playback_rate: _,
            reversed: _,
            frozen: _,
        } => (
            TimelineClipContentKindView::Media,
            Some(media_id.to_string()),
            None,
            None,
            Some(rational_time_view(source_range.start())),
        ),
        ClipContent::Text { text, formatting } => (
            TimelineClipContentKindView::Text,
            None,
            Some(text.clone()),
            Some(text_formatting_view(*formatting)),
            None,
        ),
        ClipContent::Caption { text, formatting } => (
            TimelineClipContentKindView::Caption,
            None,
            Some(text.clone()),
            Some(text_formatting_view(*formatting)),
            None,
        ),
        // A compound clip's picture is a sequence, so it has no media of its own
        // and no source point: the inner sequence is what carries those.
        ClipContent::Compound { .. } => (
            TimelineClipContentKindView::Compound,
            None,
            None,
            None,
            None,
        ),
    };
    ProjectTimelineClipView {
        clip_id: clip.clip_id.to_string(),
        link: clip.link.map(|link| link.to_string()),
        content_kind,
        media_name: media_id
            .as_deref()
            .and_then(|id| MediaId::from_str(id).ok())
            .and_then(|id| media_names.get(&id).cloned()),
        playback_rate: rational_rate_view(clip.content.playback_rate()),
        reversed: clip.content.reversed(),
        has_audio: media_id
            .as_deref()
            .and_then(|id| MediaId::from_str(id).ok())
            .is_some_and(|id| media_with_audio.contains(&id)),
        frozen: clip.content.frozen(),
        media_id,
        text,
        formatting,
        animated: matches!(
            &clip.settings,
            ClipSettings::Visual(visual) if !visual.animation.is_empty()
        ),
        timeline_start: rational_time_view(clip.timeline_start),
        timeline_duration: rational_time_view(clip.timeline_duration),
        source_start,
        sequence_name: clip
            .content
            .sequence_id()
            .and_then(|id| sequence_names.get(&id).cloned()),
        sequence_id: clip.content.sequence_id().map(|id| id.to_string()),
    }
}

/// Describes the export profiles this build actually carries.
/// The profile a wire name asks for, or `None` when this build has no such name.
///
/// The aliases are the same set the CLI accepts, because two spellings of one
/// profile is how a caller comes to believe a format it asked for was refused.
fn export_profile_for_wire(name: &str) -> Option<or_core::ExportProfile> {
    match name.trim().to_ascii_lowercase().as_str() {
        "mp4" | "mp4_h264_aac" => Some(or_core::ExportProfile::Mp4H264Aac),
        "webm" | "webm_vp9_opus" => Some(or_core::ExportProfile::WebmVp9Opus),
        "ffv1" | "mkv" | "matroska_ffv1_pcm_s16le" => {
            Some(or_core::ExportProfile::MatroskaFfv1PcmS16le)
        }
        "wav" | "wav_pcm_s16le" | "audio" => Some(or_core::ExportProfile::WavPcmS16le),
        "png" | "png_sequence" | "sequence" => Some(or_core::ExportProfile::PngSequence),
        "mp4_h265_aac" | "mp4_hevc" | "mp4_hevc_aac" | "hevc" | "h265" => {
            Some(or_core::ExportProfile::Mp4H265Aac)
        }
        "webm_av1_opus" | "av1_webm" | "webm_av1" => Some(or_core::ExportProfile::WebmAv1Opus),
        "mp4_av1_aac" | "av1_mp4" | "mp4_av1" => Some(or_core::ExportProfile::Mp4Av1Aac),
        _ => None,
    }
}

/// The profile a file extension names, for a caller that did not name one.
fn export_profile_for_extension(extension: &str) -> Option<or_core::ExportProfile> {
    match extension {
        "mp4" => Some(or_core::ExportProfile::Mp4H264Aac),
        "webm" => Some(or_core::ExportProfile::WebmVp9Opus),
        "mkv" => Some(or_core::ExportProfile::MatroskaFfv1PcmS16le),
        "mov" => Some(or_core::ExportProfile::ProresMovPcmS16le),
        "wav" => Some(or_core::ExportProfile::WavPcmS16le),
        "png" => Some(or_core::ExportProfile::PngSequence),
        _ => None,
    }
}

pub fn export_capabilities() -> ExportCapabilityView {
    crate::platform::install_active_platform();
    let capability = or_media::describe_export_capability();
    let preferred_profile = match capability.preferred_profile() {
        or_media::FfmpegExportProfile::Mp4H264Aac => "mp4_h264_aac",
        or_media::FfmpegExportProfile::WebmVp9Opus => "webm_vp9_opus",
        or_media::FfmpegExportProfile::MatroskaFfv1PcmS16le => "matroska_ffv1_pcm_s16le",
        or_media::FfmpegExportProfile::ProresMovPcmS16le => "prores_mov_pcm_s16le",
        or_media::FfmpegExportProfile::Mp4H265Aac => "mp4_h265_aac",
        or_media::FfmpegExportProfile::WebmAv1Opus => "webm_av1_opus",
        or_media::FfmpegExportProfile::Mp4Av1Aac => "mp4_av1_aac",
    };
    ExportCapabilityView {
        h264_encoder: capability.h264_encoder,
        h264_hardware: capability.h264_hardware,
        mp4_available: capability.mp4_available,
        webm_available: capability.webm_available,
        lossless_available: capability.lossless_available,
        prores_available: capability.prores_available,
        preferred_profile: preferred_profile.to_owned(),
        h265_encoder: capability.h265_encoder,
        h265_available: capability.h265_available,
        av1_encoder: capability.av1_encoder,
        av1_available: capability.av1_available,
        webm_av1_available: capability.webm_av1_available,
        mp4_av1_available: capability.mp4_av1_available,
        h264_max_dimension: capability.h264_max_dimension,
        h265_max_dimension: capability.h265_max_dimension,
        h264_10bit: capability.h264_10bit,
        h265_10bit: capability.h265_10bit,
        h264_10bit_hardware: capability.h264_10bit_hardware,
        h265_10bit_hardware: capability.h265_10bit_hardware,
        vp9_10bit: capability.vp9_10bit,
        av1_10bit: capability.av1_10bit,
        aac_available: capability.aac_available,
        opus_available: capability.opus_available,
        flac_available: capability.flac_available,
        alac_available: capability.alac_available,
        pcm24_available: capability.pcm24_available,
        pcm_f32_available: capability.pcm_f32_available,
        aac_max_bitrate_bps: capability.aac_max_bitrate_bps,
        opus_max_bitrate_bps: capability.opus_max_bitrate_bps,
        aac_max_sample_rate: capability.aac_max_sample_rate,
        opus_max_sample_rate: capability.opus_max_sample_rate,
    }
}

pub(crate) fn text_formatting_view(formatting: TextFormatting) -> ProjectTextFormattingView {
    ProjectTextFormattingView {
        font: match formatting.font {
            FontIdentity::BundledInter => FontIdentityView::BundledInter,
            FontIdentity::BeVietnamPro => FontIdentityView::BeVietnamPro,
        },
        size_milli_points: formatting.size_milli_points,
        weight: match formatting.weight {
            TextWeight::Regular => TextWeightView::Regular,
            TextWeight::Medium => TextWeightView::Medium,
            TextWeight::Semibold => TextWeightView::Semibold,
            TextWeight::Bold => TextWeightView::Bold,
        },
        alignment: match formatting.alignment {
            TextAlignment::Start => TextAlignmentView::Start,
            TextAlignment::Center => TextAlignmentView::Center,
            TextAlignment::End => TextAlignmentView::End,
        },
        color: ProjectTextColorView {
            red: formatting.color.red,
            green: formatting.color.green,
            blue: formatting.color.blue,
            alpha: formatting.color.alpha,
        },
        anchor: match formatting.anchor {
            or_core::TextVerticalAnchor::Top => TextVerticalAnchorView::Top,
            or_core::TextVerticalAnchor::Center => TextVerticalAnchorView::Center,
            or_core::TextVerticalAnchor::Bottom => TextVerticalAnchorView::Bottom,
        },
        offset_x_basis_points: formatting.offset_x_basis_points,
        offset_y_basis_points: formatting.offset_y_basis_points,
        background: formatting
            .background
            .map(|background| ProjectTextBackgroundView {
                color: ProjectTextColorView {
                    red: background.color.red,
                    green: background.color.green,
                    blue: background.color.blue,
                    alpha: background.color.alpha,
                },
                padding_milli_points: background.padding_milli_points,
            }),
        opacity_basis_points: formatting.opacity_basis_points,
        line_height_permille: formatting.line_height_permille,
        letter_spacing_milli_points: formatting.letter_spacing_milli_points,
    }
}

fn text_formatting_from_view(view: ProjectTextFormattingView) -> TextFormatting {
    TextFormatting {
        font: match view.font {
            FontIdentityView::BundledInter => FontIdentity::BundledInter,
            FontIdentityView::BeVietnamPro => FontIdentity::BeVietnamPro,
        },
        size_milli_points: view.size_milli_points,
        weight: match view.weight {
            TextWeightView::Regular => TextWeight::Regular,
            TextWeightView::Medium => TextWeight::Medium,
            TextWeightView::Semibold => TextWeight::Semibold,
            TextWeightView::Bold => TextWeight::Bold,
        },
        alignment: match view.alignment {
            TextAlignmentView::Start => TextAlignment::Start,
            TextAlignmentView::Center => TextAlignment::Center,
            TextAlignmentView::End => TextAlignment::End,
        },
        color: TextColor {
            red: view.color.red,
            green: view.color.green,
            blue: view.color.blue,
            alpha: view.color.alpha,
        },
        // The dialog now edits these two metrics; the renderer already honours
        // them through the shared `TextFormatting`, so this is a mirror, not a
        // second typography model.
        line_height_permille: view.line_height_permille,
        letter_spacing_milli_points: view.letter_spacing_milli_points,
        anchor: match view.anchor {
            TextVerticalAnchorView::Top => or_core::TextVerticalAnchor::Top,
            TextVerticalAnchorView::Center => or_core::TextVerticalAnchor::Center,
            TextVerticalAnchorView::Bottom => or_core::TextVerticalAnchor::Bottom,
        },
        offset_x_basis_points: view.offset_x_basis_points,
        offset_y_basis_points: view.offset_y_basis_points,
        background: view.background.map(|background| or_core::TextBackground {
            color: TextColor {
                red: background.color.red,
                green: background.color.green,
                blue: background.color.blue,
                alpha: background.color.alpha,
            },
            padding_milli_points: background.padding_milli_points,
        }),
        opacity_basis_points: view.opacity_basis_points,
    }
}

pub(crate) fn text_clip_content(
    kind: TimelineClipContentKindView,
    text: String,
    formatting: ProjectTextFormattingView,
) -> Result<ClipContent, ProjectBridgeError> {
    let formatting = text_formatting_from_view(formatting);
    match kind {
        TimelineClipContentKindView::Text => Ok(ClipContent::Text { text, formatting }),
        TimelineClipContentKindView::Caption => Ok(ClipContent::Caption { text, formatting }),
        TimelineClipContentKindView::Media => Err(ProjectBridgeError {
            code: "INVALID_TIMELINE_TEXT_CONTENT".to_owned(),
            message: "Only text and caption content can use the text editor.".to_owned(),
        }),
        // The same refusal, answering the same question: a compound clip has no
        // text of its own. It is a separate arm rather than folded into the media
        // arm so a later change to either sentence cannot silently join them.
        TimelineClipContentKindView::Compound => Err(ProjectBridgeError {
            code: "INVALID_TIMELINE_TEXT_CONTENT".to_owned(),
            message: "Only text and caption content can use the text editor.".to_owned(),
        }),
    }
}

pub(crate) fn visual_settings_view(settings: &VisualSettings) -> ProjectTimelineVisualSettingsView {
    let wheels = settings.wheels.as_ref();
    let pin = settings.corner_pin;
    let mut brightness_amount_milli = 0;
    let mut contrast_amount_milli = 1_000;
    let mut saturation_amount_milli = 1_000;
    let mut gaussian_blur_radius_milli = 0;
    let mut exposure_stops_milli = 0;
    let mut temperature_amount_milli = 0;
    let mut tint_amount_milli = 0;
    let mut vibrance_amount_milli = 0;
    let mut vignette_amount_milli = 0;
    let mut sharpen_amount_milli = 0;
    let mut sharpen_radius_milli = 0;
    let mut posterize_levels = 64;
    let mut hue_rotate_degrees_milli = 0;
    let mut motion_blur_distance_milli = 0;
    let mut motion_blur_angle_milli_degrees = 0;
    let mut spin_blur_sweep_milli_degrees = 0;
    let mut zoom_blur_amount_basis_points = 0;
    let mut glow_radius_milli = 0;
    let mut glow_amount_basis_points = 0;
    let mut grain_amount_basis_points = 0;
    let mut grain_size_hundredths = 8;
    let mut shadow_lift_basis_points = 0;
    let mut highlight_recover_basis_points = 0;
    let mut clarity_amount_basis_points = 0;
    let mut clarity_radius_milli = 8_000;
    let mut pixelate_size_milli = 8_000;
    let mut glitch_distance_milli = 0;
    let mut glitch_band_milli = 60;
    let mut edge_detect_amount_basis_points = 0;
    let mut sketch_amount_basis_points = 0;
    let mut vhs_chroma_shift_milli = 0;
    let mut vhs_scanline_basis_points = 0;
    for effect in &settings.effects {
        match *effect {
            EffectReference::Brightness { amount_milli } => {
                brightness_amount_milli = amount_milli;
            }
            EffectReference::Contrast { amount_milli } => {
                contrast_amount_milli = amount_milli;
            }
            EffectReference::Saturation { amount_milli } => {
                saturation_amount_milli = amount_milli;
            }
            EffectReference::GaussianBlur { radius_milli } => {
                gaussian_blur_radius_milli = radius_milli;
            }
            EffectReference::Exposure { stops_milli } => exposure_stops_milli = stops_milli,
            EffectReference::Temperature { amount_milli } => {
                temperature_amount_milli = amount_milli;
            }
            EffectReference::Tint { amount_milli } => tint_amount_milli = amount_milli,
            EffectReference::Vibrance { amount_milli } => vibrance_amount_milli = amount_milli,
            EffectReference::Vignette { amount_milli } => vignette_amount_milli = amount_milli,
            EffectReference::Sharpen {
                amount_milli,
                radius_milli,
            } => {
                sharpen_amount_milli = amount_milli;
                sharpen_radius_milli = radius_milli;
            }
            EffectReference::Posterize { levels } => posterize_levels = levels,
            EffectReference::HueRotate { degrees_milli } => {
                hue_rotate_degrees_milli = degrees_milli;
            }
            EffectReference::MotionBlur {
                distance_milli,
                angle_milli_degrees,
            } => {
                motion_blur_distance_milli = distance_milli;
                motion_blur_angle_milli_degrees = angle_milli_degrees;
            }
            EffectReference::SpinBlur {
                sweep_milli_degrees,
            } => spin_blur_sweep_milli_degrees = sweep_milli_degrees,
            EffectReference::ZoomBlur {
                amount_basis_points,
            } => zoom_blur_amount_basis_points = amount_basis_points,
            EffectReference::Glow {
                radius_milli,
                amount_basis_points,
            } => {
                glow_radius_milli = radius_milli;
                glow_amount_basis_points = amount_basis_points;
            }
            EffectReference::Grain {
                amount_basis_points,
                size_hundredths,
            } => {
                grain_amount_basis_points = amount_basis_points;
                grain_size_hundredths = size_hundredths;
            }
            EffectReference::ShadowHighlight {
                lift_basis_points,
                recover_basis_points,
            } => {
                shadow_lift_basis_points = lift_basis_points;
                highlight_recover_basis_points = recover_basis_points;
            }
            EffectReference::Clarity {
                amount_basis_points,
                radius_milli,
            } => {
                clarity_amount_basis_points = amount_basis_points;
                clarity_radius_milli = radius_milli;
            }
            EffectReference::Pixelate { size_milli } => pixelate_size_milli = size_milli,
            EffectReference::Glitch {
                distance_milli,
                band_milli,
            } => {
                glitch_distance_milli = distance_milli;
                glitch_band_milli = band_milli;
            }
            EffectReference::EdgeDetect {
                amount_basis_points,
            } => edge_detect_amount_basis_points = amount_basis_points,
            EffectReference::Sketch {
                amount_basis_points,
            } => sketch_amount_basis_points = amount_basis_points,
            EffectReference::Vhs {
                chroma_shift_milli,
                scanline_basis_points,
            } => {
                vhs_chroma_shift_milli = chroma_shift_milli;
                vhs_scanline_basis_points = scanline_basis_points;
            }
        }
    }
    ProjectTimelineVisualSettingsView {
        x_milli_canvas: settings.transform.x_milli_canvas,
        y_milli_canvas: settings.transform.y_milli_canvas,
        scale_x_milli: settings.transform.scale_x_milli,
        scale_y_milli: settings.transform.scale_y_milli,
        rotation_milli_degrees: settings.transform.rotation_milli_degrees,
        anchor_x_basis_points: settings.transform.anchor_x_basis_points,
        anchor_y_basis_points: settings.transform.anchor_y_basis_points,
        crop_left_basis_points: settings.crop.left_basis_points,
        crop_top_basis_points: settings.crop.top_basis_points,
        crop_right_basis_points: settings.crop.right_basis_points,
        crop_bottom_basis_points: settings.crop.bottom_basis_points,
        opacity_basis_points: settings.opacity.basis_points,
        blend_kind: settings.blend.shader_code() as u8,
        adjustment: settings.adjustment,
        update_adjustment: false,
        update_blend: false,
        mask_shape_kind: settings
            .mask
            .map_or(0, |mask| mask.shape.shader_code() as u8),
        mask_centre_x_basis_points: settings
            .mask
            .map_or(5_000, |mask| mask.centre_x_basis_points),
        mask_centre_y_basis_points: settings
            .mask
            .map_or(5_000, |mask| mask.centre_y_basis_points),
        mask_width_basis_points: settings.mask.map_or(10_000, |mask| mask.width_basis_points),
        mask_height_basis_points: settings
            .mask
            .map_or(10_000, |mask| mask.height_basis_points),
        mask_rotation_milli_degrees: settings.mask.map_or(0, |mask| mask.rotation_milli_degrees),
        mask_feather_basis_points: settings.mask.map_or(0, |mask| mask.feather_basis_points),
        mask_inverted: settings.mask.is_some_and(|mask| mask.inverted),
        update_mask: false,
        chroma_key_present: settings.chroma_key.is_some(),
        key_red: settings.chroma_key.map_or(0, |key| key.red),
        key_green: settings.chroma_key.map_or(255, |key| key.green),
        key_blue: settings.chroma_key.map_or(0, |key| key.blue),
        key_similarity_basis_points: settings
            .chroma_key
            .map_or(4_000, |key| key.similarity_basis_points),
        key_smoothness_basis_points: settings
            .chroma_key
            .map_or(1_000, |key| key.smoothness_basis_points),
        key_spill_basis_points: settings
            .chroma_key
            .map_or(5_000, |key| key.spill_basis_points),
        update_chroma_key: false,
        background_removal_present: settings.background_removal.is_some(),
        background_removal_model: settings
            .background_removal
            .as_ref()
            .map_or_else(String::new, |removal| removal.model_id.clone()),
        background_removal_edge_shift_basis_points: settings
            .background_removal
            .as_ref()
            .map_or(0, |removal| removal.edge_shift_basis_points),
        background_removal_feather_basis_points: settings
            .background_removal
            .as_ref()
            .map_or(0, |removal| removal.feather_basis_points),
        update_background_removal: false,
        corner_pin_present: settings.corner_pin.is_some(),
        corner_pin_top_left_x_basis_points: pin.map_or(0, |pin| pin.top_left.x_basis_points),
        corner_pin_top_left_y_basis_points: pin.map_or(0, |pin| pin.top_left.y_basis_points),
        corner_pin_top_right_x_basis_points: pin.map_or(10_000, |pin| pin.top_right.x_basis_points),
        corner_pin_top_right_y_basis_points: pin.map_or(0, |pin| pin.top_right.y_basis_points),
        corner_pin_bottom_right_x_basis_points: pin
            .map_or(10_000, |pin| pin.bottom_right.x_basis_points),
        corner_pin_bottom_right_y_basis_points: pin
            .map_or(10_000, |pin| pin.bottom_right.y_basis_points),
        corner_pin_bottom_left_x_basis_points: pin.map_or(0, |pin| pin.bottom_left.x_basis_points),
        corner_pin_bottom_left_y_basis_points: pin
            .map_or(10_000, |pin| pin.bottom_left.y_basis_points),
        update_corner_pin: false,
        wheel_shadows_blue_amber: wheels.map_or(0, |wheels| wheels.shadows.blue_amber),
        wheel_shadows_green_magenta: wheels.map_or(0, |wheels| wheels.shadows.green_magenta),
        wheel_shadows_luma_codes: wheels.map_or(0, |wheels| wheels.shadows.luma_codes),
        wheel_midtones_blue_amber: wheels.map_or(0, |wheels| wheels.midtones.blue_amber),
        wheel_midtones_green_magenta: wheels.map_or(0, |wheels| wheels.midtones.green_magenta),
        wheel_midtones_luma_codes: wheels.map_or(0, |wheels| wheels.midtones.luma_codes),
        wheel_highlights_blue_amber: wheels.map_or(0, |wheels| wheels.highlights.blue_amber),
        wheel_highlights_green_magenta: wheels.map_or(0, |wheels| wheels.highlights.green_magenta),
        wheel_highlights_luma_codes: wheels.map_or(0, |wheels| wheels.highlights.luma_codes),
        update_wheels: false,
        lut_name: settings
            .lut
            .as_ref()
            .map(|lut| lut.name.clone())
            .unwrap_or_default(),
        lut_amount_basis_points: settings
            .lut
            .as_ref()
            .map_or(or_core::LutReference::FULL, |lut| lut.amount_basis_points),
        update_lut: false,
        shader_name: settings
            .shader
            .as_ref()
            .map(|shader| shader.name.clone())
            .unwrap_or_default(),
        shader_amount_basis_points: settings
            .shader
            .as_ref()
            .map_or(or_core::ShaderReference::FULL, |shader| {
                shader.amount_basis_points
            }),
        shader_parameters_milli: settings
            .shader
            .as_ref()
            .map(|shader| shader.parameters.clone())
            .unwrap_or_default(),
        update_shader: false,
        curve_master: format_curve(settings.curves.as_ref().map(|curves| &curves.master)),
        curve_red: format_curve(settings.curves.as_ref().map(|curves| &curves.red)),
        curve_green: format_curve(settings.curves.as_ref().map(|curves| &curves.green)),
        curve_blue: format_curve(settings.curves.as_ref().map(|curves| &curves.blue)),
        update_curves: false,
        brightness_amount_milli,
        contrast_amount_milli,
        saturation_amount_milli,
        gaussian_blur_radius_milli,
        exposure_stops_milli,
        temperature_amount_milli,
        tint_amount_milli,
        vibrance_amount_milli,
        vignette_amount_milli,
        sharpen_amount_milli,
        sharpen_radius_milli,
        posterize_levels,
        hue_rotate_degrees_milli,
        motion_blur_distance_milli,
        spin_blur_sweep_milli_degrees,
        update_spin_blur: false,
        zoom_blur_amount_basis_points,
        update_zoom_blur: false,
        glow_radius_milli,
        glow_amount_basis_points,
        update_glow: false,
        grain_amount_basis_points,
        grain_size_hundredths,
        update_grain: false,
        shadow_lift_basis_points,
        highlight_recover_basis_points,
        update_shadow_highlight: false,
        clarity_amount_basis_points,
        clarity_radius_milli,
        pixelate_size_milli,
        update_pixelate: false,
        glitch_distance_milli,
        glitch_band_milli,
        update_glitch: false,
        edge_detect_amount_basis_points,
        update_edge_detect: false,
        sketch_amount_basis_points,
        update_sketch: false,
        vhs_chroma_shift_milli,
        vhs_scanline_basis_points,
        update_vhs: false,
        update_clarity: false,
        motion_blur_angle_milli_degrees,
        effect_stack: settings
            .effects
            .iter()
            .map(|effect| effect_kind_code(*effect))
            .collect(),
        effect_bypassed_mask: settings.bypassed,
        update_effect_bypass: false,
        update_effect_stack: false,
        update_brightness: false,
        update_contrast: false,
        update_saturation: false,
        update_gaussian_blur: false,
        update_exposure: false,
        update_temperature: false,
        update_tint: false,
        update_vibrance: false,
        update_vignette: false,
        update_sharpen: false,
        update_posterize: false,
        update_hue_rotate: false,
        update_motion_blur: false,
        transition_in_kind: transition_kind_code(settings.transition_in),
        transition_in_easing: settings
            .transition_in
            .map_or(0, |transition| transition_easing_code(transition.easing)),
        transition_in_duration: settings
            .transition_in
            .map(|transition| rational_time_view(transition.duration))
            .unwrap_or_else(|| rational_time_view(RationalTime::ZERO)),
        transition_out_kind: transition_kind_code(settings.transition_out),
        transition_out_easing: settings
            .transition_out
            .map_or(0, |transition| transition_easing_code(transition.easing)),
        transition_out_duration: settings
            .transition_out
            .map(|transition| rational_time_view(transition.duration))
            .unwrap_or_else(|| rational_time_view(RationalTime::ZERO)),
        update_transition_in: false,
        update_transition_out: false,
        audio: Some(audio_settings_view(settings.audio.clone())),
    }
}

/// The stack a caller wrote whole, or `None` when it only named values.
///
/// `effects_from_view` can change an entry's parameters and append a new one, but
/// it cannot express order or removal: "swap blur and sharpen" and "drop the
/// contrast" are both arrangements of the same set. `update_effect_stack` says
/// the caller is stating the arrangement, and the entries are rebuilt from the
/// per-kind values exactly as they would be for an update — a stack the caller
/// names is a stack whose parameters the same view carries.
/// Reads the `input:output` pairs a caller wrote, naming what is wrong when it
/// cannot.
pub(crate) fn parse_curve_text(text: &str) -> Result<Vec<or_core::CurvePoint>, String> {
    let mut points = Vec::new();
    for pair in text.split(',') {
        let pair = pair.trim();
        if pair.is_empty() {
            continue;
        }
        let Some((input, output)) = pair.split_once(':') else {
            return Err(format!(
                "a curve needs input:output pairs, like 0:0,128:150,255:255, not {pair}"
            ));
        };
        let input = input
            .trim()
            .parse::<u8>()
            .map_err(|_| format!("{} is not a level from 0 to 255", input.trim()))?;
        let output = output
            .trim()
            .parse::<u8>()
            .map_err(|_| format!("{} is not a level from 0 to 255", output.trim()))?;
        points.push(or_core::CurvePoint::new(input, output));
    }
    if points.is_empty() {
        return Err("a curve needs at least two points".to_owned());
    }
    Ok(points)
}

/// A curve as the `input:output` pairs a person and a script both write.
fn format_curve(curve: Option<&or_core::ToneCurve>) -> String {
    let Some(curve) = curve else {
        return String::new();
    };
    let mut text = String::new();
    for (index, point) in curve.points().iter().enumerate() {
        if index > 0 {
            text.push(',');
        }
        text.push_str(&format!("{}:{}", point.input, point.output));
    }
    text
}

pub(crate) fn stack_from_view(
    settings: &ProjectTimelineVisualSettingsView,
) -> Option<Vec<EffectReference>> {
    if !settings.update_effect_stack {
        return None;
    }
    Some(
        settings
            .effect_stack
            .iter()
            .filter_map(|kind| effect_from_view(settings, *kind))
            .take(or_core::MAX_CLIP_EFFECTS)
            .collect(),
    )
}

pub(crate) fn effects_from_view(
    existing: &[EffectReference],
    settings: &ProjectTimelineVisualSettingsView,
) -> Vec<EffectReference> {
    let mut effects = Vec::with_capacity(existing.len().saturating_add(4));
    for effect in existing {
        let kind = effect_kind_code(*effect);
        if !effect_kind_modified(settings, kind) {
            effects.push(*effect);
        } else if let Some(updated) = effect_from_view(settings, kind) {
            effects.push(updated);
        }
    }
    // The bound is the last kind code, and it is spelled as that rather than as a
    // number: a kind added to `effect_kind_code` without being added here would be
    // editable in the inspector and simply not exist in the project, which looks
    // like "Apply did nothing".
    for kind in 1..=LAST_EFFECT_KIND {
        if effect_kind_modified(settings, kind)
            && !existing
                .iter()
                .any(|effect| effect_kind_code(*effect) == kind)
            && let Some(effect) = effect_from_view(settings, kind)
        {
            effects.push(effect);
        }
    }
    effects
}

/// Renders a stack as the entry shape the app reads.
///
/// The same shape a saved look carries, so a track stack and a preset are one
/// representation in Dart rather than two that can drift.
pub(crate) fn effect_entries_view(
    effects: &[EffectReference],
    bypassed: u32,
) -> Vec<crate::api::effect_library::EffectPresetEntryView> {
    effects
        .iter()
        .enumerate()
        .map(|(index, effect)| {
            let (amount_milli, radius_milli, levels) =
                crate::api::effect_library::effect_values(effect);
            crate::api::effect_library::EffectPresetEntryView {
                id: effect.wire_name().to_owned(),
                amount_milli,
                radius_milli,
                levels,
                bypassed: bypassed & (1 << index) != 0,
            }
        })
        .collect()
}

/// The highest effect kind code this build knows.
///
/// `effect_kind_code` and `effect_from_view` must agree about it: this constant,
/// the match arms and the append loop above are one table in three places, and a
/// kind that appears in one but not the others is a control that writes nothing.
///
/// `pub(crate)` rather than private because the lane that drives a stated effect
/// through `apply_visual_settings` lives in the sibling module
/// (`crates/or_app_bridge/src/api/project_clip_settings.rs`) and iterated `1..=20`
/// while this constant was 24: kinds 21-24 (glitch, edge detect, sketch, vhs) had
/// arms there that no iteration could reach, so the arm a person meets — Apply
/// answers success and the clip is unchanged — was untested for four kinds. A
/// range spelled from the constant cannot drift from it again.
pub(crate) const LAST_EFFECT_KIND: u8 = 24;

/// The stable code for an effect kind, used by the bridge to decide which one a
/// caller is updating. Never renumber: a saved view carries these.
fn effect_kind_code(effect: EffectReference) -> u8 {
    match effect {
        EffectReference::Brightness { .. } => 1,
        EffectReference::Contrast { .. } => 2,
        EffectReference::Saturation { .. } => 3,
        EffectReference::GaussianBlur { .. } => 4,
        EffectReference::Exposure { .. } => 5,
        EffectReference::Temperature { .. } => 6,
        EffectReference::Tint { .. } => 7,
        EffectReference::Vibrance { .. } => 8,
        EffectReference::Vignette { .. } => 9,
        EffectReference::Sharpen { .. } => 10,
        EffectReference::Posterize { .. } => 11,
        EffectReference::HueRotate { .. } => 12,
        EffectReference::MotionBlur { .. } => 13,
        EffectReference::SpinBlur { .. } => 14,
        EffectReference::ZoomBlur { .. } => 15,
        EffectReference::Glow { .. } => 16,
        EffectReference::Grain { .. } => 17,
        EffectReference::ShadowHighlight { .. } => 18,
        EffectReference::Clarity { .. } => 19,
        EffectReference::Pixelate { .. } => 20,
        EffectReference::Glitch { .. } => 21,
        EffectReference::EdgeDetect { .. } => 22,
        EffectReference::Sketch { .. } => 23,
        EffectReference::Vhs { .. } => 24,
    }
}

fn effect_kind_modified(settings: &ProjectTimelineVisualSettingsView, kind: u8) -> bool {
    match kind {
        1 => settings.update_brightness,
        2 => settings.update_contrast,
        3 => settings.update_saturation,
        4 => settings.update_gaussian_blur,
        5 => settings.update_exposure,
        6 => settings.update_temperature,
        7 => settings.update_tint,
        8 => settings.update_vibrance,
        9 => settings.update_vignette,
        10 => settings.update_sharpen,
        11 => settings.update_posterize,
        12 => settings.update_hue_rotate,
        13 => settings.update_motion_blur,
        14 => settings.update_spin_blur,
        15 => settings.update_zoom_blur,
        16 => settings.update_glow,
        17 => settings.update_grain,
        18 => settings.update_shadow_highlight,
        19 => settings.update_clarity,
        20 => settings.update_pixelate,
        21 => settings.update_glitch,
        22 => settings.update_edge_detect,
        23 => settings.update_sketch,
        24 => settings.update_vhs,
        _ => false,
    }
}

fn effect_from_view(
    settings: &ProjectTimelineVisualSettingsView,
    kind: u8,
) -> Option<EffectReference> {
    match kind {
        1 if settings.brightness_amount_milli != 0 => Some(EffectReference::Brightness {
            amount_milli: settings.brightness_amount_milli,
        }),
        2 if settings.contrast_amount_milli != 1_000 => Some(EffectReference::Contrast {
            amount_milli: settings.contrast_amount_milli,
        }),
        3 if settings.saturation_amount_milli != 1_000 => Some(EffectReference::Saturation {
            amount_milli: settings.saturation_amount_milli,
        }),
        4 if settings.gaussian_blur_radius_milli != 0 => Some(EffectReference::GaussianBlur {
            radius_milli: settings.gaussian_blur_radius_milli,
        }),
        5 if settings.exposure_stops_milli != 0 => Some(EffectReference::Exposure {
            stops_milli: settings.exposure_stops_milli,
        }),
        6 if settings.temperature_amount_milli != 0 => Some(EffectReference::Temperature {
            amount_milli: settings.temperature_amount_milli,
        }),
        7 if settings.tint_amount_milli != 0 => Some(EffectReference::Tint {
            amount_milli: settings.tint_amount_milli,
        }),
        8 if settings.vibrance_amount_milli != 0 => Some(EffectReference::Vibrance {
            amount_milli: settings.vibrance_amount_milli,
        }),
        9 if settings.vignette_amount_milli != 0 => Some(EffectReference::Vignette {
            amount_milli: settings.vignette_amount_milli,
        }),
        10 if settings.sharpen_amount_milli != 0 && settings.sharpen_radius_milli != 0 => {
            Some(EffectReference::Sharpen {
                amount_milli: settings.sharpen_amount_milli,
                radius_milli: settings.sharpen_radius_milli,
            })
        }
        11 if settings.posterize_levels < 64 => Some(EffectReference::Posterize {
            levels: settings.posterize_levels,
        }),
        12 if settings.hue_rotate_degrees_milli != 0 => Some(EffectReference::HueRotate {
            degrees_milli: settings.hue_rotate_degrees_milli,
        }),
        13 if settings.motion_blur_distance_milli != 0 => Some(EffectReference::MotionBlur {
            distance_milli: settings.motion_blur_distance_milli,
            angle_milli_degrees: settings.motion_blur_angle_milli_degrees,
        }),
        14 if settings.spin_blur_sweep_milli_degrees != 0 => Some(EffectReference::SpinBlur {
            sweep_milli_degrees: settings.spin_blur_sweep_milli_degrees,
        }),
        15 if settings.zoom_blur_amount_basis_points != 0 => Some(EffectReference::ZoomBlur {
            amount_basis_points: settings.zoom_blur_amount_basis_points,
        }),
        16 if settings.glow_radius_milli != 0 && settings.glow_amount_basis_points != 0 => {
            Some(EffectReference::Glow {
                radius_milli: settings.glow_radius_milli,
                amount_basis_points: settings.glow_amount_basis_points,
            })
        }
        17 if settings.grain_amount_basis_points != 0 => Some(EffectReference::Grain {
            amount_basis_points: settings.grain_amount_basis_points,
            size_hundredths: settings.grain_size_hundredths,
        }),
        18 if settings.shadow_lift_basis_points != 0
            || settings.highlight_recover_basis_points != 0 =>
        {
            Some(EffectReference::ShadowHighlight {
                lift_basis_points: settings.shadow_lift_basis_points,
                recover_basis_points: settings.highlight_recover_basis_points,
            })
        }
        20 if settings.pixelate_size_milli > 1_000 => Some(EffectReference::Pixelate {
            size_milli: settings.pixelate_size_milli,
        }),
        19 if settings.clarity_amount_basis_points != 0 => Some(EffectReference::Clarity {
            amount_basis_points: settings.clarity_amount_basis_points,
            radius_milli: settings.clarity_radius_milli,
        }),
        21 if settings.glitch_distance_milli != 0 => Some(EffectReference::Glitch {
            distance_milli: settings.glitch_distance_milli,
            band_milli: settings.glitch_band_milli,
        }),
        22 if settings.edge_detect_amount_basis_points != 0 => Some(EffectReference::EdgeDetect {
            amount_basis_points: settings.edge_detect_amount_basis_points,
        }),
        23 if settings.sketch_amount_basis_points != 0 => Some(EffectReference::Sketch {
            amount_basis_points: settings.sketch_amount_basis_points,
        }),
        24 if settings.vhs_chroma_shift_milli != 0 || settings.vhs_scanline_basis_points != 0 => {
            Some(EffectReference::Vhs {
                chroma_shift_milli: settings.vhs_chroma_shift_milli,
                scanline_basis_points: settings.vhs_scanline_basis_points,
            })
        }
        _ => None,
    }
}

/// The stable code for an easing. `0` is steady and MUST keep its number: a
/// view saved before easing existed carries it.
pub(crate) fn transition_easing_code(easing: TransitionEasing) -> u8 {
    match easing {
        TransitionEasing::Linear => 0,
        TransitionEasing::EaseIn => 1,
        TransitionEasing::EaseOut => 2,
        TransitionEasing::EaseInOut => 3,
    }
}

/// The stable code for a transition kind. Codes 1-3 are the original three and
/// MUST keep their numbers: a saved view carries them.
fn transition_kind_code(transition: Option<TransitionReference>) -> u8 {
    match transition.map(|transition| transition.kind) {
        None => 0,
        Some(TransitionKind::CrossDissolve) => 1,
        Some(TransitionKind::FadeThroughBlack) => 2,
        Some(TransitionKind::Wipe) => 3,
        Some(TransitionKind::FadeThroughWhite) => 4,
        Some(TransitionKind::WipeDiagonal) => 5,
        Some(TransitionKind::IrisCircle) => 6,
        Some(TransitionKind::BarnDoor) => 7,
        Some(TransitionKind::WipeRadial) => 8,
        Some(TransitionKind::PushLeft) => 9,
        Some(TransitionKind::Glitch) => 10,
        Some(TransitionKind::WhipPan) => 11,
        Some(TransitionKind::LightLeak) => 12,
        Some(TransitionKind::FilmBurn) => 13,
        Some(TransitionKind::Morph) => 14,
    }
}

pub(crate) fn transition_from_view(
    kind: u8,
    duration: RationalTimeView,
    easing: u8,
) -> Result<Option<TransitionReference>, ProjectBridgeError> {
    if kind == 0 {
        return Ok(None);
    }
    let kind = match kind {
        1 => TransitionKind::CrossDissolve,
        2 => TransitionKind::FadeThroughBlack,
        3 => TransitionKind::Wipe,
        4 => TransitionKind::FadeThroughWhite,
        5 => TransitionKind::WipeDiagonal,
        6 => TransitionKind::IrisCircle,
        7 => TransitionKind::BarnDoor,
        8 => TransitionKind::WipeRadial,
        9 => TransitionKind::PushLeft,
        10 => TransitionKind::Glitch,
        11 => TransitionKind::WhipPan,
        12 => TransitionKind::LightLeak,
        13 => TransitionKind::FilmBurn,
        14 => TransitionKind::Morph,
        _ => {
            return Err(ProjectBridgeError {
                code: "INVALID_TRANSITION_KIND".to_owned(),
                message: "The selected transition is not supported.".to_owned(),
            });
        }
    };
    let duration = time_from_view(duration)?;
    let easing = match easing {
        0 => TransitionEasing::Linear,
        1 => TransitionEasing::EaseIn,
        2 => TransitionEasing::EaseOut,
        3 => TransitionEasing::EaseInOut,
        _ => {
            return Err(ProjectBridgeError {
                code: "INVALID_TRANSITION_EASING".to_owned(),
                message: "The selected transition easing is not supported.".to_owned(),
            });
        }
    };
    Ok(Some(TransitionReference {
        kind,
        duration,
        easing,
    }))
}

pub(crate) fn audio_settings_view(settings: AudioSettings) -> ProjectTimelineAudioSettingsView {
    let eq = settings.eq.unwrap_or(EqSettings::DEFAULT);
    let compressor = settings.compressor.unwrap_or(CompressorSettings::DEFAULT);
    ProjectTimelineAudioSettingsView {
        gain_millidecibels: settings.gain_millidecibels,
        pan_basis_points: settings.pan_basis_points,
        fade_in: rational_time_view(settings.fade_in),
        fade_out: rational_time_view(settings.fade_out),
        noise_reduction_decibels: settings.noise_reduction_decibels,
        eq_present: settings.eq.is_some(),
        eq_low_frequency_hz: eq.low_frequency_hz,
        eq_low_gain_millidecibels: eq.low_gain_millidecibels,
        eq_mid_frequency_hz: eq.mid_frequency_hz,
        eq_mid_gain_millidecibels: eq.mid_gain_millidecibels,
        eq_mid_q_hundredths: eq.mid_q_hundredths,
        eq_high_frequency_hz: eq.high_frequency_hz,
        eq_high_gain_millidecibels: eq.high_gain_millidecibels,
        update_eq: false,
        echo_present: settings.echo.is_some(),
        echo_delay_milliseconds: settings
            .echo
            .unwrap_or(EchoSettings::DEFAULT)
            .delay_milliseconds,
        echo_feedback_hundredths: settings
            .echo
            .unwrap_or(EchoSettings::DEFAULT)
            .feedback_hundredths,
        echo_mix_hundredths: settings
            .echo
            .unwrap_or(EchoSettings::DEFAULT)
            .mix_hundredths,
        echo_damping_hz: settings.echo.unwrap_or(EchoSettings::DEFAULT).damping_hz,
        update_echo: false,
        voice_enhance_present: settings.voice_enhance.is_some(),
        hum_hz: settings
            .voice_enhance
            .unwrap_or(or_core::VoiceEnhanceSettings::NONE)
            .hum_hz,
        de_ess_hundredths: settings
            .voice_enhance
            .unwrap_or(or_core::VoiceEnhanceSettings::NONE)
            .de_ess_hundredths,
        de_reverb_hundredths: settings
            .voice_enhance
            .unwrap_or(or_core::VoiceEnhanceSettings::NONE)
            .de_reverb_hundredths,
        update_voice_enhance: false,
        reverb_present: settings.reverb.is_some(),
        reverb_decay_milliseconds: settings
            .reverb
            .unwrap_or(or_core::ReverbSettings::DEFAULT)
            .decay_milliseconds,
        reverb_mix_hundredths: settings
            .reverb
            .unwrap_or(or_core::ReverbSettings::DEFAULT)
            .mix_hundredths,
        reverb_size_hundredths: settings
            .reverb
            .unwrap_or(or_core::ReverbSettings::DEFAULT)
            .size_hundredths,
        reverb_damping_hundredths: settings
            .reverb
            .unwrap_or(or_core::ReverbSettings::DEFAULT)
            .damping_hundredths,
        update_reverb: false,
        chorus_present: settings.chorus.is_some(),
        pitch_present: settings.pitch.is_some(),
        pitch_semitones_hundredths: settings.pitch.map_or(0, |pitch| pitch.semitones_hundredths),
        pitch_mix_hundredths: settings.pitch.map_or(0, |pitch| pitch.mix_hundredths),
        pitch_preserve_formants: settings.pitch.is_some_and(|pitch| pitch.preserve_formants),
        chorus_rate_millihertz: settings
            .chorus
            .unwrap_or(or_core::ChorusSettings::DEFAULT)
            .rate_millihertz,
        chorus_depth_hundredths_ms: settings
            .chorus
            .unwrap_or(or_core::ChorusSettings::DEFAULT)
            .depth_hundredths_ms,
        chorus_mix_hundredths: settings
            .chorus
            .unwrap_or(or_core::ChorusSettings::DEFAULT)
            .mix_hundredths,
        chorus_voices: settings
            .chorus
            .unwrap_or(or_core::ChorusSettings::DEFAULT)
            .voices,
        update_chorus: false,
        update_pitch: false,
        compressor_present: settings.compressor.is_some(),
        compressor_threshold_millidecibels: compressor.threshold_millidecibels,
        compressor_ratio_hundredths: compressor.ratio_hundredths,
        compressor_attack_milliseconds: compressor.attack_milliseconds,
        compressor_release_milliseconds: compressor.release_milliseconds,
        compressor_makeup_millidecibels: compressor.makeup_gain_millidecibels,
        update_compressor: false,
        gain_curve_present: settings.gain_automation.is_some(),
        gain_curve: settings
            .gain_automation
            .as_ref()
            .map(format_automation_curve)
            .unwrap_or_default(),
        update_gain_curve: false,
        pan_curve_present: settings.pan_automation.is_some(),
        pan_curve: settings
            .pan_automation
            .as_ref()
            .map(format_automation_curve)
            .unwrap_or_default(),
        update_pan_curve: false,
    }
}

/// Renders a keyframe track as `seconds:value` pairs, the text the CLI takes.
///
/// Seconds are printed with the precision the rational actually needs rather than
/// a fixed number of decimals, so a curve typed as `0:0,1.5:-6000` reads back as
/// the same text instead of a rounded version of it. A value that is not exactly
/// representable in decimal is printed at six places, which is a microsecond —
/// finer than any frame boundary a person can point at.
pub(crate) fn format_automation_curve(track: &KeyframeTrack) -> String {
    let mut parts = Vec::with_capacity(track.keyframes.len());
    for keyframe in &track.keyframes {
        let seconds = keyframe.at.numerator() as f64 / f64::from(keyframe.at.denominator());
        let mut text = format!("{seconds:.6}");
        while text.ends_with('0') && text.contains('.') && text.len() > 2 {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
        parts.push(format!("{text}:{}", keyframe.value));
    }
    parts.join(",")
}

pub(crate) fn time_from_view(time: RationalTimeView) -> Result<RationalTime, ProjectBridgeError> {
    RationalTime::new(time.numerator, time.denominator).map_err(|error| ProjectBridgeError {
        code: "INVALID_TIMELINE_TIME".to_owned(),
        message: error.to_string(),
    })
}

/// The clip a caller names, with its track's kind, from whichever host holds it.
pub(crate) fn find_timeline_clip_state_host(
    host: &or_ipc::SharedProjectHost,
    project_id: &str,
    project_instance_id: &str,
    expected_revision: u64,
    track_id: &str,
    clip_id: &str,
) -> Result<
    (
        ProjectId,
        ProjectInstanceId,
        ProjectRevision,
        TrackKind,
        TimelineClipState,
    ),
    ProjectBridgeError,
> {
    let (project_id, project_instance_id, revision) =
        parse_session_identity(project_id, project_instance_id, expected_revision)?;
    let track_id = TrackId::from_str(track_id).map_err(|error| ProjectBridgeError {
        code: "INVALID_TRACK_ID".to_owned(),
        message: error.to_string(),
    })?;
    let clip_id = ClipId::from_str(clip_id).map_err(|error| ProjectBridgeError {
        code: "INVALID_CLIP_ID".to_owned(),
        message: error.to_string(),
    })?;

    let tracks = query_host(
        host,
        QueryEnvelope::timeline_tracks_v2(project_id, project_instance_id),
    )?;
    ensure_visual_settings_snapshot(&tracks, project_id, project_instance_id, revision)?;
    let track = tracks
        .timeline_tracks_v2
        .as_ref()
        .and_then(|items| items.iter().find(|item| item.track_id == track_id))
        .ok_or_else(|| ProjectBridgeError {
            code: "TIMELINE_TRACK_NOT_FOUND".to_owned(),
            message: "The selected timeline track no longer exists.".to_owned(),
        })?;
    let track_kind = track.kind;

    let mut offset = 0;
    loop {
        let result = query_host(
            host,
            QueryEnvelope::timeline_clips_v2(
                project_id,
                project_instance_id,
                track_id,
                offset,
                or_core::MAX_TIMELINE_CLIP_PAGE_SIZE,
            ),
        )?;
        ensure_visual_settings_snapshot(&result, project_id, project_instance_id, revision)?;
        let page: &TimelineClipPageV2 = result
            .timeline_clip_page_v2
            .as_ref()
            .ok_or_else(unexpected_response_error)?;
        if let Some(clip) = page.items.iter().find(|item| item.clip_id == clip_id) {
            return Ok((
                project_id,
                project_instance_id,
                revision,
                track_kind,
                clip.clone(),
            ));
        }
        let Some(next_offset) = page.next_offset else {
            break;
        };
        if next_offset <= offset {
            return Err(timeline_query_arguments_error());
        }
        offset = next_offset;
    }
    Err(ProjectBridgeError {
        code: "TIMELINE_CLIP_NOT_FOUND".to_owned(),
        message: "The selected timeline clip no longer exists.".to_owned(),
    })
}

/// One media item by id, from whichever host holds it.
pub(crate) fn media_item_host(
    host: &or_ipc::SharedProjectHost,
    media_id: or_core::MediaId,
) -> Result<or_core::MediaItem, ProjectBridgeError> {
    let summary = host.describe().map_err(host_error)?.summary;
    let request =
        QueryEnvelope::media_get(summary.project_id, summary.project_instance_id, media_id);
    match query_host(host, request) {
        Ok(result) => result
            .media_item
            .map(|item| *item)
            .ok_or_else(unexpected_response_error),
        Err(error) => Err(error),
    }
}

/// The visual clip a caller names, from whichever host holds it.
pub(crate) fn find_visual_clip_host(
    host: &or_ipc::SharedProjectHost,
    project_id: &str,
    project_instance_id: &str,
    expected_revision: u64,
    track_id: &str,
    clip_id: &str,
) -> Result<
    (
        ProjectId,
        ProjectInstanceId,
        ProjectRevision,
        TimelineClipState,
    ),
    ProjectBridgeError,
> {
    let (project_id, project_instance_id, revision, track_kind, clip) =
        find_timeline_clip_state_host(
            host,
            project_id,
            project_instance_id,
            expected_revision,
            track_id,
            clip_id,
        )?;
    if !track_kind.is_visual() {
        return Err(unsupported_visual_settings());
    }
    Ok((project_id, project_instance_id, revision, clip))
}

pub(crate) fn ensure_visual_settings_snapshot(
    result: &QueryResult,
    project_id: ProjectId,
    project_instance_id: ProjectInstanceId,
    revision: ProjectRevision,
) -> Result<(), ProjectBridgeError> {
    if result.summary.project_id != project_id
        || result.summary.project_instance_id != project_instance_id
        || result.summary.project_revision != revision
    {
        return Err(ProjectBridgeError {
            code: "REVISION_CONFLICT".to_owned(),
            message: "The project changed while video settings were being read.".to_owned(),
        });
    }
    Ok(())
}

pub(crate) fn unsupported_visual_settings() -> ProjectBridgeError {
    ProjectBridgeError {
        code: "UNSUPPORTED_CLIP_SETTINGS".to_owned(),
        message: "Transform, effect, and transition settings are only available for visual clips."
            .to_owned(),
    }
}

pub(crate) fn unsupported_audio_settings() -> ProjectBridgeError {
    ProjectBridgeError {
        code: "UNSUPPORTED_CLIP_SETTINGS".to_owned(),
        message:
            "Audio gain, pan, fade and noise reduction are available for audio and video clips."
                .to_owned(),
    }
}

fn timeline_marker_page_view(
    result: &QueryResult,
    page: &TimelineMarkerPage,
) -> ProjectTimelineMarkerPageView {
    ProjectTimelineMarkerPageView {
        project_id: result.summary.project_id.to_string(),
        project_instance_id: result.summary.project_instance_id.to_string(),
        project_revision: result.summary.project_revision.value(),
        items: page.items.iter().map(timeline_marker_view).collect(),
        total_count: u64::try_from(page.total_count).expect("bounded count fits in u64"),
        offset: u64::try_from(page.offset).expect("bounded offset fits in u64"),
        limit: u64::try_from(page.limit).expect("bounded limit fits in u64"),
        next_offset: page
            .next_offset
            .map(|value| u64::try_from(value).expect("bounded offset fits in u64")),
    }
}

fn timeline_marker_view(marker: &TimelineMarkerState) -> ProjectTimelineMarkerView {
    ProjectTimelineMarkerView {
        marker_id: marker.marker_id.to_string(),
        timeline_time: rational_time_view(marker.timeline_time),
        label: marker.label.clone(),
    }
}

fn timeline_snap_view(result: &QueryResult, snap: &TimelineSnapResult) -> ProjectTimelineSnapView {
    ProjectTimelineSnapView {
        project_id: result.summary.project_id.to_string(),
        project_instance_id: result.summary.project_instance_id.to_string(),
        project_revision: result.summary.project_revision.value(),
        raw_target_time: rational_time_view(snap.raw_target_time),
        resolved_target_time: rational_time_view(snap.resolved_target_time),
        snapped: snap.snapped,
        moving_anchor: match snap.moving_anchor {
            TimelineSnapMovingAnchor::None => TimelineSnapMovingAnchorView::None,
            TimelineSnapMovingAnchor::Start => TimelineSnapMovingAnchorView::Start,
            TimelineSnapMovingAnchor::End => TimelineSnapMovingAnchorView::End,
        },
        target_kind: match snap.target_kind {
            TimelineSnapTargetKind::None => TimelineSnapTargetKindView::None,
            TimelineSnapTargetKind::TimelineZero => TimelineSnapTargetKindView::TimelineZero,
            TimelineSnapTargetKind::ClipStart => TimelineSnapTargetKindView::ClipStart,
            TimelineSnapTargetKind::ClipEnd => TimelineSnapTargetKindView::ClipEnd,
            TimelineSnapTargetKind::Marker => TimelineSnapTargetKindView::Marker,
        },
        target_time: rational_time_view(snap.target_time),
        target_track_id: snap.target_track_id.map(|id| id.to_string()),
        target_clip_id: snap.target_clip_id.map(|id| id.to_string()),
        target_marker_id: snap.target_marker_id.map(|id| id.to_string()),
    }
}

pub(crate) fn invalid_timeline_id(code: &str, message: String) -> ProjectActionResult {
    action_error(ProjectBridgeError {
        code: code.to_owned(),
        message,
    })
}

pub(crate) fn operation_bridge_error(error: OperationError) -> ProjectBridgeError {
    ProjectBridgeError {
        code: operation_error_code(error.code).to_owned(),
        message: error.to_string(),
    }
}

fn invalid_arguments() -> ProjectBridgeError {
    ProjectBridgeError {
        code: "INVALID_ARGUMENTS".to_owned(),
        message: "media page bounds are invalid".to_owned(),
    }
}

pub(crate) fn timeline_arguments_error() -> ProjectBridgeError {
    ProjectBridgeError {
        code: "INVALID_ARGUMENTS".to_owned(),
        message: "timeline time values are invalid".to_owned(),
    }
}

fn timeline_query_arguments_error() -> ProjectBridgeError {
    ProjectBridgeError {
        code: "INVALID_ARGUMENTS".to_owned(),
        message: "timeline clip page bounds are invalid".to_owned(),
    }
}

fn timeline_marker_query_arguments_error() -> ProjectBridgeError {
    ProjectBridgeError {
        code: "INVALID_ARGUMENTS".to_owned(),
        message: "timeline marker page bounds are invalid".to_owned(),
    }
}

pub(crate) fn unexpected_response_error() -> ProjectBridgeError {
    ProjectBridgeError {
        code: "UNEXPECTED_RESPONSE".to_owned(),
        message: "The project host returned an unexpected response.".to_owned(),
    }
}

fn view_from_query(
    result: &QueryResult,
    dirty: bool,
    descriptor_path: Option<std::path::PathBuf>,
) -> ProjectView {
    ProjectView {
        project_id: result.summary.project_id.to_string(),
        project_instance_id: result.summary.project_instance_id.to_string(),
        revision: result.summary.project_revision.value(),
        name: result.summary.name.clone(),
        dirty,
        descriptor_path: descriptor_path
            .map_or_else(String::new, |path| path.to_string_lossy().into_owned()),
    }
}

fn forward_events(
    receiver: mpsc::Receiver<ProjectHostEvent>,
    sink: StreamSink<ProjectHostEventView>,
) {
    for event in receiver {
        if sink.add(event_view(event)).is_err() {
            break;
        }
    }
}

pub(crate) fn forward_media_artifact_events(
    receiver: mpsc::Receiver<MediaArtifactEvent>,
    sink: StreamSink<MediaArtifactEventView>,
) {
    for event in receiver {
        let Some(event) = media_artifact_event_view(event) else {
            continue;
        };
        if sink.add(event).is_err() {
            break;
        }
    }
}

fn media_artifact_event_view(event: MediaArtifactEvent) -> Option<MediaArtifactEventView> {
    let kind = match event.kind {
        CacheArtifactKind::Thumbnail => MediaArtifactKindView::Thumbnail,
        CacheArtifactKind::Waveform => MediaArtifactKindView::Waveform,
        CacheArtifactKind::Proxy => return None,
    };
    Some(MediaArtifactEventView {
        sequence: event.sequence,
        media_id: event.media_id.to_string(),
        kind,
        cache_key: event.cache_key.to_hex(),
        job_id: event.job_id.to_string(),
        state: match event.state {
            MediaArtifactEventState::Succeeded => MediaArtifactEventStateView::Succeeded,
            MediaArtifactEventState::Failed => MediaArtifactEventStateView::Failed,
            MediaArtifactEventState::Cancelled => MediaArtifactEventStateView::Cancelled,
        },
        error_code: event.error_code.map(|code| code.as_str().to_owned()),
    })
}

fn event_view(event: ProjectHostEvent) -> ProjectHostEventView {
    ProjectHostEventView {
        sequence: event.sequence,
        kind: match event.kind {
            ProjectHostEventKind::ProjectChanged => "project_changed",
            ProjectHostEventKind::ProjectSaved => "project_saved",
            ProjectHostEventKind::SessionClosing => "session_closing",
        }
        .to_owned(),
        project_id: event.project_id,
        project_instance_id: event.project_instance_id,
        revision: event.project_revision,
        dirty: event.dirty,
    }
}

fn action_operation_error(error: OperationError) -> ProjectActionResult {
    ProjectActionResult {
        succeeded: false,
        error_code: operation_error_code(error.code).to_owned(),
        message: error.to_string(),
        view: None,
    }
}

/// Writes a project file copy atomically, without touching the live session.
///
/// A Save As that stops halfway must not leave a half-written project at the
/// destination: the destination is replaced only after the temp copy is
/// complete. The temp file lives beside the destination so the rename is local
/// to one filesystem.
pub(crate) fn copy_project_file(
    source: &Path,
    destination: &Path,
) -> Result<(), ProjectBridgeError> {
    if !destination.is_absolute() {
        return Err(ProjectBridgeError {
            code: "PROJECT_SAVE_AS_FAILED".to_owned(),
            message: format!(
                "the Save As location {} is not an absolute path",
                destination.display()
            ),
        });
    }
    let Some(parent) = destination.parent() else {
        return Err(ProjectBridgeError {
            code: "PROJECT_SAVE_AS_FAILED".to_owned(),
            message: format!(
                "the Save As location {} has no parent directory",
                destination.display()
            ),
        });
    };
    if !parent.is_dir() {
        return Err(ProjectBridgeError {
            code: "PROJECT_SAVE_AS_FAILED".to_owned(),
            message: format!("the Save As folder {} does not exist", parent.display()),
        });
    }
    if destination.is_dir() {
        return Err(ProjectBridgeError {
            code: "PROJECT_SAVE_AS_FAILED".to_owned(),
            message: format!(
                "the Save As location {} is a folder, not a project file",
                destination.display()
            ),
        });
    }
    let Some(file_name) = destination.file_name() else {
        return Err(ProjectBridgeError {
            code: "PROJECT_SAVE_AS_FAILED".to_owned(),
            message: format!(
                "the Save As location {} has no file name",
                destination.display()
            ),
        });
    };
    static NEXT_SAVE_AS_TEMP: AtomicU64 = AtomicU64::new(0);
    let temp = parent.join(format!(
        ".{}.save-as-{}-{}.tmp",
        file_name.to_string_lossy(),
        std::process::id(),
        NEXT_SAVE_AS_TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    let written = fs::copy(source, &temp).and_then(|_| fs::rename(&temp, destination));
    if let Err(error) = written {
        let _ = fs::remove_file(&temp);
        return Err(ProjectBridgeError {
            code: "PROJECT_SAVE_AS_FAILED".to_owned(),
            message: format!(
                "the project could not be saved as {}: {error}",
                destination.display()
            ),
        });
    }
    Ok(())
}

pub(crate) fn action_error(error: ProjectBridgeError) -> ProjectActionResult {
    ProjectActionResult {
        succeeded: false,
        error_code: error.code,
        message: error.message,
        view: None,
    }
}

fn project_session_error(error: or_core::ProjectFileSessionError) -> ProjectBridgeError {
    ProjectBridgeError {
        code: error.code().as_str().to_owned(),
        message: error.to_string(),
    }
}

pub(crate) fn host_error(error: LiveProjectHostError) -> ProjectBridgeError {
    match error {
        LiveProjectHostError::Session(error) => project_session_error(error),
        LiveProjectHostError::Operation(error) => ProjectBridgeError {
            code: operation_error_code(error.code).to_owned(),
            message: error.to_string(),
        },
        LiveProjectHostError::Ipc(error) => ProjectBridgeError {
            code: "LOCAL_IPC_ERROR".to_owned(),
            message: error.to_string(),
        },
        LiveProjectHostError::UnexpectedResponse => ProjectBridgeError {
            code: "UNEXPECTED_RESPONSE".to_owned(),
            message: "The project host returned an unexpected response.".to_owned(),
        },
        LiveProjectHostError::LockPoisoned => ProjectBridgeError {
            code: "PROJECT_HOST_UNAVAILABLE".to_owned(),
            message: "The project host state is unavailable.".to_owned(),
        },
        LiveProjectHostError::SessionClosing => ProjectBridgeError {
            code: "PROJECT_CLOSING".to_owned(),
            message: "The project is closing.".to_owned(),
        },
        LiveProjectHostError::UnsavedChanges => ProjectBridgeError {
            code: "UNSAVED_CHANGES".to_owned(),
            message: "The project has unsaved changes.".to_owned(),
        },
    }
}

pub(crate) fn operation_error_code(code: OperationErrorCode) -> &'static str {
    match code {
        OperationErrorCode::UnknownCommand => "UNKNOWN_COMMAND",
        OperationErrorCode::UnsupportedCommandSchema => "UNSUPPORTED_COMMAND_SCHEMA",
        OperationErrorCode::UnknownQuery => "UNKNOWN_QUERY",
        OperationErrorCode::UnsupportedQuerySchema => "UNSUPPORTED_QUERY_SCHEMA",
        OperationErrorCode::UnsupportedTransactionSchema => "UNSUPPORTED_TRANSACTION_SCHEMA",
        OperationErrorCode::EmptyTransaction => "EMPTY_TRANSACTION",
        OperationErrorCode::CommandNotAllowedInTransaction => "COMMAND_NOT_ALLOWED_IN_TRANSACTION",
        OperationErrorCode::ProjectIdMismatch => "PROJECT_ID_MISMATCH",
        OperationErrorCode::ProjectInstanceMismatch => "PROJECT_INSTANCE_MISMATCH",
        OperationErrorCode::RevisionConflict => "REVISION_CONFLICT",
        OperationErrorCode::InvalidArguments => "INVALID_ARGUMENTS",
        OperationErrorCode::RevisionOverflow => "REVISION_OVERFLOW",
        OperationErrorCode::NothingToUndo => "NOTHING_TO_UNDO",
        OperationErrorCode::NothingToRedo => "NOTHING_TO_REDO",
        OperationErrorCode::HistoryConflict => "HISTORY_CONFLICT",
        OperationErrorCode::HistoryStorageFailure => "HISTORY_STORAGE_FAILURE",
        OperationErrorCode::MediaIdAlreadyExists => "MEDIA_ID_ALREADY_EXISTS",
        OperationErrorCode::MediaSourceAlreadyExists => "MEDIA_SOURCE_ALREADY_EXISTS",
        OperationErrorCode::MediaNotFound => "MEDIA_NOT_FOUND",
        OperationErrorCode::MediaInUse => "MEDIA_IN_USE",
        OperationErrorCode::MediaStorageFailure => "MEDIA_STORAGE_FAILURE",
        OperationErrorCode::TimelineTrackIdAlreadyExists => "TIMELINE_TRACK_ID_ALREADY_EXISTS",
        OperationErrorCode::TimelineTrackNotFound => "TIMELINE_TRACK_NOT_FOUND",
        OperationErrorCode::TimelineBusNotFound => "TIMELINE_BUS_NOT_FOUND",
        OperationErrorCode::TimelineBusInUse => "TIMELINE_BUS_IN_USE",
        OperationErrorCode::TimelineLinkedRippleUnsupported => "TIMELINE_LINKED_RIPPLE_UNSUPPORTED",
        OperationErrorCode::TimelineTrackNotEmpty => "TIMELINE_TRACK_NOT_EMPTY",
        OperationErrorCode::TimelineTrackLocked => "TIMELINE_TRACK_LOCKED",
        OperationErrorCode::TimelineClipIdAlreadyExists => "TIMELINE_CLIP_ID_ALREADY_EXISTS",
        OperationErrorCode::TimelineClipNotFound => "TIMELINE_CLIP_NOT_FOUND",
        OperationErrorCode::TimelineMediaIncompatible => "TIMELINE_MEDIA_INCOMPATIBLE",
        OperationErrorCode::TimelineClipKindIncompatible => "TIMELINE_CLIP_KIND_INCOMPATIBLE",
        OperationErrorCode::TimelineLinkNeedsAnotherClip => "TIMELINE_LINK_NEEDS_ANOTHER_CLIP",
        OperationErrorCode::TimelineOverlap => "TIMELINE_OVERLAP",
        OperationErrorCode::TimelineNothingToDuck => "TIMELINE_NOTHING_TO_DUCK",
        OperationErrorCode::TimelineOverwriteSplitRequiresClipId => {
            "TIMELINE_OVERWRITE_SPLIT_REQUIRES_CLIP_ID"
        }
        OperationErrorCode::TimelineLimitExceeded => "TIMELINE_LIMIT_EXCEEDED",
        OperationErrorCode::TimelineMarkerIdAlreadyExists => "TIMELINE_MARKER_ID_ALREADY_EXISTS",
        OperationErrorCode::TimelineMarkerNotFound => "TIMELINE_MARKER_NOT_FOUND",
        OperationErrorCode::TimelineMarkerTimeInvalid => "TIMELINE_MARKER_TIME_INVALID",
        OperationErrorCode::TimelineClipStartInvalid => "TIMELINE_CLIP_START_INVALID",
        OperationErrorCode::TimelineClipDurationInvalid => "TIMELINE_CLIP_DURATION_INVALID",
        OperationErrorCode::TimelineSplitPointOutsideClip => "TIMELINE_SPLIT_POINT_OUTSIDE_CLIP",
        OperationErrorCode::TimelineSlideNeedsBothNeighbours => {
            "TIMELINE_SLIDE_NEEDS_BOTH_NEIGHBOURS"
        }
        OperationErrorCode::TimelineSlideNeighboursMustTouch => {
            "TIMELINE_SLIDE_NEIGHBOURS_MUST_TOUCH"
        }
        OperationErrorCode::TimelineSlideWouldEmptyNeighbour => {
            "TIMELINE_SLIDE_WOULD_EMPTY_NEIGHBOUR"
        }
        OperationErrorCode::TimelineSourceRangeOutsideMedia => {
            "TIMELINE_SOURCE_RANGE_OUTSIDE_MEDIA"
        }
        OperationErrorCode::TimelineMarkerLabelInvalid => "TIMELINE_MARKER_LABEL_INVALID",
        OperationErrorCode::TimelineSequenceNotFound => "TIMELINE_SEQUENCE_NOT_FOUND",
        OperationErrorCode::TimelineSequenceTooDeep => "TIMELINE_SEQUENCE_TOO_DEEP",
        OperationErrorCode::TimelineSequenceInUse => "TIMELINE_SEQUENCE_IN_USE",
        OperationErrorCode::TimelineSequenceNameInvalid => "TIMELINE_SEQUENCE_NAME_INVALID",
        OperationErrorCode::TimelineSequenceLimitExceeded => "TIMELINE_SEQUENCE_LIMIT_EXCEEDED",
        OperationErrorCode::TimelineSequenceIdAlreadyExists => {
            "TIMELINE_SEQUENCE_ID_ALREADY_EXISTS"
        }
        OperationErrorCode::TimelineSequenceCommandNotAllowed => {
            "TIMELINE_SEQUENCE_COMMAND_NOT_ALLOWED"
        }
        OperationErrorCode::ShaderNotFound => "SHADER_NOT_FOUND",
        OperationErrorCode::ShaderInUse => "SHADER_IN_USE",
        OperationErrorCode::PortableDataInvalid => "PORTABLE_DATA_INVALID",
        OperationErrorCode::AuthoringSourceNotFound => "AUTHORING_SOURCE_NOT_FOUND",
        OperationErrorCode::AssistantSessionNotFound => "ASSISTANT_SESSION_NOT_FOUND",
    }
}

fn recovery_action_error(error: ProjectRecoveryError) -> RecoveryActionResult {
    RecoveryActionResult {
        succeeded: false,
        changed: false,
        message: error.to_string(),
    }
}

fn recovery_conflict_name(reason: RecoveryConflictReason) -> &'static str {
    match reason {
        RecoveryConflictReason::Orphaned => "orphaned",
        RecoveryConflictReason::ForeignProject => "foreign_project",
        RecoveryConflictReason::ChangedLineage => "changed_lineage",
    }
}

#[cfg(test)]
pub(super) mod tests {
    /// A failed export reaches the job centre WITH the code its body chose, so
    /// the surface can name the refusal instead of printing the encoder's text.
    #[test]
    fn a_failed_job_names_its_refusal_in_the_view() {
        let failed = |state| or_core::JobSnapshot {
            id: or_core::JobId::generate(),
            kind: or_core::JobKind::Export,
            state,
            owner: or_core::JobOwnerId::shared(),
            priority: or_core::JobPriority::Interactive,
            sequence: 1,
            progress: None,
            detail: None,
            failure_code: Some("EXPORT_MEDIA_DECODE_FAILED".to_owned()),
            failure_message: Some("the encoder refused the frame".to_owned()),
        };
        let snapshot = failed(or_core::JobState::Failed);
        let view = super::export_job_view(or_core::ExportResponse::status(
            "Export status.",
            snapshot.clone(),
        ));
        assert_eq!(view.error_code, "EXPORT_MEDIA_DECODE_FAILED");
        assert_eq!(view.state, "failed");
        assert_eq!(
            view.failure_message.as_deref(),
            Some("the encoder refused the frame"),
            "the engine's words stay beside the code, not in place of it"
        );

        // A job that is still running has no refusal to report.
        let mut running = failed(or_core::JobState::Running);
        running.failure_code = None;
        running.failure_message = None;
        let view =
            super::export_job_view(or_core::ExportResponse::status("Export status.", running));
        assert!(view.error_code.is_empty(), "a running job has no code");
    }

    /// The measured export rate crosses the bridge: a running job's view
    /// carries the engine's frames-per-second estimate, and a job that has not
    /// measured one yet reports none rather than a misleading zero.
    #[test]
    fn a_job_view_carries_the_measured_export_rate() {
        let running = |fps: Option<f32>| or_core::JobSnapshot {
            id: or_core::JobId::generate(),
            kind: or_core::JobKind::Export,
            state: or_core::JobState::Running,
            owner: or_core::JobOwnerId::shared(),
            priority: or_core::JobPriority::Interactive,
            sequence: 1,
            progress: Some(or_core::JobProgress {
                completed: 42,
                total: 300,
                fps,
            }),
            detail: None,
            failure_code: None,
            failure_message: None,
        };
        let view = super::export_job_view(or_core::ExportResponse::status(
            "Export status.",
            running(Some(42.5)),
        ));
        assert_eq!(view.progress_fps, Some(42.5));
        assert_eq!(view.progress_completed, Some(42));
        assert_eq!(view.progress_total, Some(300));

        let preparing = super::export_job_view(or_core::ExportResponse::status(
            "Export status.",
            running(None),
        ));
        assert_eq!(preparing.progress_fps, None);
    }

    /// A `file:` URI naming a file that is not there is missing, whatever
    /// platform wrote the path.
    ///
    /// Measured 2026-11-16: a project built on macOS for
    /// `file:///private/tmp/clip.mp4` opened on Windows reported its deleted
    /// source as available, because `Url::to_file_path` refuses a path that does
    /// not begin with a drive letter and the old code read any error as
    /// "cannot check". The library then showed no warning and the person found
    /// out from a decoder error at export time.
    #[test]
    fn a_file_uri_for_a_missing_file_is_missing_on_every_platform() {
        let source =
            or_core::MediaSourceRef::local_file("file:///private/tmp/or-missing-probe/clip.mp4")
                .expect("a well-formed file uri");
        assert!(
            !super::source_is_available(&source),
            "a deleted file must not be reported as available"
        );
        let saved = or_core::MediaSourceRef::local_file("file:///definitely/not/a/real/path.wav")
            .expect("a well-formed file uri");
        assert!(!super::source_is_available(&saved));
        // The Windows half of this defect cannot be constructed here: `Uri::parse`
        // already refuses a `file:` uri whose path does not start with `/`, so on
        // this host every accepted uri resolves to a path and the old
        // `unwrap_or(true)` only ever saw a path that exists or does not. Windows
        // refuses the *conversion* of a path without a drive letter, which is the
        // same file seen from the other side — so the assertion that reproduces it
        // lives in the journey (`scripts/ui_scenarios/missing-media.json`), which
        // failed on that host before this change and passes after it.
    }

    /// A source that is not a local file this host can inspect is not called
    /// missing — an Android content URI is the case that must keep working.
    #[test]
    fn a_source_this_host_cannot_inspect_is_not_called_missing() {
        let saf = or_core::MediaSourceRef::AndroidSafDocumentUri {
            uri: or_core::AndroidSafDocumentUri::parse(
                "content://com.android.providers.media.documents/document/video%3A42",
            )
            .expect("a well-formed content uri"),
        };
        assert!(
            super::source_is_available(&saf),
            "a content uri cannot be checked here and must not be reported missing"
        );
    }

    use super::super::media_artifact_config::{
        CachePlatform, configured_media_artifact_cache_root, media_artifact_worker_count_for,
    };
    use super::BridgeTranscriptionHandler;
    use super::{
        MediaArtifactKindView, PreviewRuntime, ProjectCaptionCueView, ProjectHostHandle,
        audio_settings_view, effects_from_view, media_artifact_event_view, operation_error_code,
        rational_time_millis, rational_time_view, timeline_clip_page_view,
        timeline_marker_page_view, timeline_snap_view, timeline_track_view, visual_settings_view,
    };
    use crate::transcription::TranscriptionService;
    use or_core::{
        ExportRequest, ExportResponse, ProjectFileSession, TranscriptionRequest,
        TranscriptionResponse,
    };
    use or_ipc::{ExportRequestHandler, LiveProjectHost, TranscriptionRequestHandler};
    use std::path::Path;
    use std::sync::Arc;

    pub(crate) struct TestHostDirectory(or_scratch::Scratch);

    impl TestHostDirectory {
        pub(crate) fn root(&self) -> &Path {
            self.0.path()
        }

        /// A directory no other lane holds.
        ///
        /// This used to be `temp_dir()/or-bridge-test-<pid>-<nanos>` plus
        /// `create_dir_all`. Both halves were wrong in the same direction: macOS
        /// resolves `SystemTime::now()` coarsely enough that two lanes running in
        /// parallel threads read the SAME nanosecond, and `create_dir_all` then
        /// succeeds on a directory the other lane already owns — so the second
        /// `create_new` answered
        ///
        ///     ProjectFileSessionError { code: DestinationExists, detail: "a file
        ///     already exists at the new project location" }
        ///
        /// on a directory that looked freshly made. It was the only red lane in the
        /// macOS gate at `88204811` (`358 passed; 1 failed`), and it moved between
        /// runs because the collision is a race. `or_scratch::Scratch` names its
        /// directories from a process-wide counter as well as the clock, and removes
        /// them on the way out including when a lane panics, which is why this is a
        /// reuse rather than a second copy of the same idea.
        pub(crate) fn new() -> Self {
            Self(or_scratch::Scratch::new("bridge-host"))
        }

        fn project(&self) -> PathBuf {
            self.root().join("unused.orproj")
        }
    }

    /// The shutter reaches the app through the same settings read as the frame
    /// rate, and a width this build cannot render is refused before it reaches
    /// the project.
    #[test]
    fn the_sequence_shutter_round_trips_and_a_past_the_bound_width_is_refused() {
        let directory = TestHostDirectory::new();
        let handle = handle_without_artifact_service(&directory);
        let before = handle.summary().expect("the test host's summary");
        assert_eq!(
            handle
                .timeline_sequence_settings()
                .expect("the sequence settings")
                .shutter_basis_points,
            0,
            "a new project has not asked for a shutter"
        );

        let refused = handle.set_timeline_sequence_shutter(
            before.project_id.clone(),
            before.project_instance_id.clone(),
            before.revision,
            or_core::ShutterInterval::MAX_BASIS_POINTS + 1,
        );
        assert!(!refused.succeeded);
        assert_eq!(refused.error_code, "INVALID_SEQUENCE_SHUTTER");
        assert_eq!(
            handle.summary().unwrap().revision,
            before.revision,
            "a refused shutter must not move the project"
        );

        let set = handle.set_timeline_sequence_shutter(
            before.project_id.clone(),
            before.project_instance_id.clone(),
            before.revision,
            5_000,
        );
        assert!(
            set.succeeded,
            "a 180-degree shutter must stick: {}",
            set.message
        );
        let after = handle.summary().unwrap();
        assert_eq!(after.revision, before.revision + 1);
        assert_eq!(
            handle
                .timeline_sequence_settings()
                .unwrap()
                .shutter_basis_points,
            5_000
        );

        let again = handle.set_timeline_sequence_shutter(
            after.project_id.clone(),
            after.project_instance_id.clone(),
            after.revision,
            5_000,
        );
        assert!(again.succeeded);
        assert_eq!(
            handle.summary().unwrap().revision,
            after.revision,
            "setting the shutter it already has is not an edit"
        );
    }

    /// Two workers keep playback responsive on small machines; four halve the
    /// cold-import fill time once a machine has cores to spare.
    #[test]
    fn artifact_pool_width_follows_core_count() {
        assert_eq!(media_artifact_worker_count_for(1), 2);
        assert_eq!(media_artifact_worker_count_for(4), 2);
        assert_eq!(media_artifact_worker_count_for(5), 2);
        assert_eq!(media_artifact_worker_count_for(6), 4);
        assert_eq!(media_artifact_worker_count_for(10), 4);
    }

    pub(crate) fn handle_without_artifact_service(
        directory: &TestHostDirectory,
    ) -> ProjectHostHandle {
        ProjectHostHandle {
            host: LiveProjectHost::in_process_with_export_handler(
                ProjectFileSession::create_new(directory.project(), "A").unwrap(),
                Arc::new(TestExportHandler),
            ),
            project_path: directory.project(),
            media_artifact_service: None,
            transcription_service: None,
            preview_runtime: Arc::new(PreviewRuntime::new()),
            #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
            web_surface: std::sync::Mutex::new(crate::api::web_surface::WebSurfaceSlot::stopped()),
        }
    }

    struct TestExportHandler;

    impl ExportRequestHandler for TestExportHandler {
        fn handle_export_request(
            &self,
            _session: &or_core::ProjectSession,
            _project_path: Option<&std::path::Path>,
            _request: ExportRequest,
        ) -> ExportResponse {
            ExportResponse::failure("UNUSED_TEST_HANDLER", "export is unused in this test")
        }
    }
    use or_core::{
        AudioSettings, CacheArtifactKind, CacheKey, ClipContent, ClipId, ClipSettings,
        EffectReference, JobId, MarkerId, MediaArtifactEvent, MediaArtifactEventState, MediaId,
        OperationErrorCode, ParametersFingerprint, ProjectId, ProjectInstanceId, ProjectRevision,
        ProjectSummary, QueryResult, RationalTime, SourceFingerprint, TextFormatting, TimeRange,
        TimelineClipPageV2, TimelineClipState, TimelineMarkerPage, TimelineMarkerState,
        TimelineSnapMovingAnchor, TimelineSnapResult, TimelineSnapTargetKind,
        TimelineTrackSummaryV2, TrackId, TrackKind, TrackState, TransitionKind,
        TransitionReference, VisualSettings,
    };
    use std::path::PathBuf;

    #[test]
    fn typed_effect_and_audio_settings_survive_bridge_view_conversion() {
        let visual = VisualSettings {
            effects: vec![
                EffectReference::Brightness { amount_milli: 250 },
                EffectReference::Contrast {
                    amount_milli: 1_250,
                },
                EffectReference::Saturation { amount_milli: 750 },
                EffectReference::GaussianBlur {
                    radius_milli: 1_500,
                },
            ],
            transition_in: Some(TransitionReference {
                kind: TransitionKind::CrossDissolve,
                duration: RationalTime::new(1, 2).unwrap(),
                easing: or_core::TransitionEasing::Linear,
            }),
            transition_out: Some(TransitionReference {
                kind: TransitionKind::Wipe,
                duration: RationalTime::new(1, 3).unwrap(),
                easing: or_core::TransitionEasing::Linear,
            }),
            ..VisualSettings::default()
        };

        let mut view = visual_settings_view(&visual);
        view.update_brightness = true;
        view.update_contrast = true;
        view.update_saturation = true;
        view.update_gaussian_blur = true;
        assert_eq!(effects_from_view(&visual.effects, &view), visual.effects);
        assert_eq!(view.transition_in_kind, 1);
        assert_eq!(
            view.transition_in_duration,
            rational_time_view(RationalTime::new(1, 2).unwrap())
        );
        assert_eq!(view.transition_out_kind, 3);
        assert_eq!(
            view.transition_out_duration,
            rational_time_view(RationalTime::new(1, 3).unwrap())
        );

        view.update_brightness = true;
        view.update_contrast = false;
        view.update_saturation = false;
        view.update_gaussian_blur = false;
        view.brightness_amount_milli = -250;
        assert_eq!(
            effects_from_view(&visual.effects, &view),
            vec![
                EffectReference::Brightness { amount_milli: -250 },
                visual.effects[1],
                visual.effects[2],
                visual.effects[3],
            ]
        );

        let audio = AudioSettings {
            gain_millidecibels: -6_250,
            pan_basis_points: -3_750,
            fade_in: RationalTime::new(1, 2).unwrap(),
            fade_out: RationalTime::new(3, 4).unwrap(),
            noise_reduction_decibels: 12,
            ..AudioSettings::DEFAULT
        };
        assert_eq!(
            view.audio,
            Some(audio_settings_view(AudioSettings::DEFAULT)),
            "a visual view carries the clip's own sound",
        );
        let audio_view = audio_settings_view(audio.clone());
        assert_eq!(audio_view.gain_millidecibels, -6_250);
        assert_eq!(audio_view.pan_basis_points, -3_750);
        assert_eq!(audio_view.fade_in, rational_time_view(audio.fade_in));
        assert_eq!(audio_view.fade_out, rational_time_view(audio.fade_out));
        assert_eq!(audio_view.noise_reduction_decibels, 12);
    }

    /// An adjustment layer's mask must survive the round trip to the dialog.
    ///
    /// The renderer gained `AdjustmentLayer.mask` because the bridge was dropping
    /// `clip.mask`, so a masked grade covered the whole frame. This is the other end of
    /// that wire: the dialog has to be TOLD there is a mask, or the person editing the
    /// grade cannot see or change the shape that confines it.
    #[test]
    fn an_adjustment_layer_reports_the_mask_that_confines_its_grade() {
        let unmasked = visual_settings_view(&VisualSettings::default());
        assert_eq!(unmasked.mask_shape_kind, 0, "no mask is reported as none");

        let mask = or_core::Mask {
            shape: or_core::MaskShape::Ellipse,
            centre_x_basis_points: 4_000,
            centre_y_basis_points: 6_000,
            width_basis_points: 5_000,
            height_basis_points: 3_000,
            rotation_milli_degrees: 45_000,
            feather_basis_points: 800,
            inverted: true,
        };
        let view = visual_settings_view(&VisualSettings {
            adjustment: true,
            mask: Some(mask),
            ..VisualSettings::default()
        });
        assert!(view.adjustment, "the layer is still an adjustment layer");
        assert_eq!(view.mask_shape_kind, 2, "an ellipse is kind 2");
        assert_eq!(view.mask_centre_x_basis_points, 4_000);
        assert_eq!(view.mask_centre_y_basis_points, 6_000);
        assert_eq!(view.mask_width_basis_points, 5_000);
        assert_eq!(view.mask_height_basis_points, 3_000);
        assert_eq!(view.mask_rotation_milli_degrees, 45_000);
        assert_eq!(view.mask_feather_basis_points, 800);
        assert!(
            view.mask_inverted,
            "an inverted mask hides what its shape covers"
        );
    }

    /// A present voice enhancement must reach the dialog as three values, and its
    /// absence must reach it as absent.
    ///
    /// The presence flag is the load-bearing part: the three values carry defaults, so
    /// a dialog reading them without the flag could not tell "no enhancement" from "hum
    /// removal engaged at 0 Hz".
    #[test]
    fn a_voice_enhancement_reaches_the_dialog_as_engaged_or_absent() {
        let off = audio_settings_view(AudioSettings::DEFAULT);
        assert!(!off.voice_enhance_present);
        assert_eq!(off.hum_hz, 0);

        let engaged = audio_settings_view(AudioSettings {
            voice_enhance: Some(or_core::VoiceEnhanceSettings {
                hum_hz: 60,
                de_ess_hundredths: 75,
                de_reverb_hundredths: 30,
            }),
            ..AudioSettings::DEFAULT
        });
        assert!(engaged.voice_enhance_present);
        assert_eq!(engaged.hum_hz, 60);
        assert_eq!(engaged.de_ess_hundredths, 75);
        assert_eq!(engaged.de_reverb_hundredths, 30);
        // A read never claims a write: the dialog must say `update_voice_enhance`
        // itself or a save would rewrite a stage the person did not touch.
        assert!(!engaged.update_voice_enhance);
    }

    #[test]
    fn artifact_cache_roots_follow_desktop_platform_conventions() {
        assert_eq!(
            configured_media_artifact_cache_root(
                CachePlatform::MacOs,
                Some(PathBuf::from("/Users/test")),
                None,
                None,
            ),
            Some(PathBuf::from(
                "/Users/test/Library/Caches/Opencut-Reinforced/media-artifacts"
            )),
        );
        assert_eq!(
            configured_media_artifact_cache_root(
                CachePlatform::Linux,
                Some(PathBuf::from("/home/test")),
                Some(PathBuf::from("/tmp/cache")),
                None,
            ),
            Some(PathBuf::from(
                "/tmp/cache/opencut-reinforced/media-artifacts"
            )),
        );
        assert_eq!(
            configured_media_artifact_cache_root(
                CachePlatform::Linux,
                Some(PathBuf::from("/home/test")),
                None,
                None,
            ),
            Some(PathBuf::from(
                "/home/test/.cache/opencut-reinforced/media-artifacts"
            )),
        );
        assert_eq!(
            configured_media_artifact_cache_root(
                CachePlatform::Windows,
                None,
                None,
                Some(PathBuf::from("C:/Users/test/AppData/Local")),
            ),
            Some(PathBuf::from(
                "C:/Users/test/AppData/Local/Opencut Reinforced/Cache/media-artifacts"
            )),
        );
    }

    #[test]
    fn media_in_use_keeps_its_stable_bridge_error_code() {
        assert_eq!(
            operation_error_code(OperationErrorCode::MediaInUse),
            "MEDIA_IN_USE"
        );
    }

    #[test]
    fn timeline_bridge_views_keep_ids_identity_and_exact_rational_values() {
        let track_id = TrackId::generate();
        let track = timeline_track_view(&TimelineTrackSummaryV2 {
            track_id,
            kind: TrackKind::Audio,
            state: TrackState::new(true, true, true, true),
            clip_count: 3,
        });
        assert_eq!(track.track_id, track_id.to_string());
        assert_eq!(track.kind, super::TimelineTrackKindView::Audio);
        assert!(track.state.locked);
        assert!(track.state.visible);
        assert!(track.state.muted);
        assert!(track.state.solo);
        assert_eq!(track.clip_count, 3);

        let project_id = ProjectId::generate();
        let project_instance_id = ProjectInstanceId::generate();
        let result = QueryResult {
            query_id: "timeline.clips".to_owned(),
            schema_version: 1,
            summary: ProjectSummary {
                project_id,
                project_instance_id,
                project_revision: ProjectRevision::new(17),
                name: "Bridge fixture".to_owned(),
            },
            media_page: None,
            media_item: None,
            timeline_tracks: None,
            timeline_tracks_v2: None,
            timeline_clip_page: None,
            timeline_clip_page_v2: None,
            timeline_snap: None,
            timeline_marker_page: None,
            timeline_sequence_settings: None,
            project_ai_generation: None,
            portable: None,
            project_sequences: None,
            sequence_timeline: None,
            project_shaders: None,
            saved_revision: None,
            disk_revision: None,
            recovery_status: None,
            salvage_available: None,
            timeline_problems: None,
            timeline_clip: None,
            project_validate: None,
            timeline_overview: None,
        };
        let clip_id = ClipId::generate();
        let text_clip_id = ClipId::generate();
        let caption_clip_id = ClipId::generate();
        let media_id = MediaId::generate();
        let clip_page = TimelineClipPageV2 {
            track_id,
            items: vec![
                TimelineClipState {
                    clip_id,
                    link: None,
                    timeline_start: RationalTime::new(3003, 1001).unwrap(),
                    timeline_duration: RationalTime::new(5, 2).unwrap(),
                    content: ClipContent::Media {
                        playback_rate: or_core::RationalRate::ONE,
                        reversed: false,
                        frozen: false,
                        media_id,
                        source_range: TimeRange::new(
                            RationalTime::new(1, 2).unwrap(),
                            RationalTime::new(5, 2).unwrap(),
                        )
                        .unwrap(),
                    },
                    settings: ClipSettings::Visual(VisualSettings::default()),
                },
                TimelineClipState {
                    clip_id: text_clip_id,
                    link: None,
                    timeline_start: RationalTime::new(1, 3).unwrap(),
                    timeline_duration: RationalTime::new(7, 3).unwrap(),
                    content: ClipContent::Text {
                        text: "Title".to_owned(),
                        formatting: TextFormatting::default(),
                    },
                    settings: ClipSettings::Visual(VisualSettings::default()),
                },
                TimelineClipState {
                    clip_id: caption_clip_id,
                    link: None,
                    timeline_start: RationalTime::new(3, 2).unwrap(),
                    timeline_duration: RationalTime::new(1, 2).unwrap(),
                    content: ClipContent::Caption {
                        text: "Cue".to_owned(),
                        formatting: TextFormatting::default(),
                    },
                    settings: ClipSettings::Visual(VisualSettings::default()),
                },
            ],
            total_count: 9,
            offset: 4,
            limit: 5,
            next_offset: Some(9),
        };
        let media_names =
            std::collections::HashMap::from([(media_id, "narration/mo1.wav".to_owned())]);
        let view = timeline_clip_page_view(
            &result,
            &clip_page,
            &media_names,
            &std::collections::HashSet::new(),
            &std::collections::HashMap::new(),
        );
        assert_eq!(view.project_id, project_id.to_string());
        assert_eq!(view.project_instance_id, project_instance_id.to_string());
        assert_eq!(view.project_revision, 17);
        assert_eq!(view.track_id, track_id.to_string());
        assert_eq!(view.total_count, 9);
        assert_eq!(view.offset, 4);
        assert_eq!(view.limit, 5);
        assert_eq!(view.next_offset, Some(9));
        let clip = &view.items[0];
        assert_eq!(clip.clip_id, clip_id.to_string());
        assert_eq!(clip.content_kind, super::TimelineClipContentKindView::Media);
        assert_eq!(
            clip.media_id.as_deref(),
            Some(media_id.to_string().as_str())
        );
        // A clip is named by its file, not by the id the library happens to
        // have loaded a page of.
        assert_eq!(clip.media_name.as_deref(), Some("narration/mo1.wav"));
        assert_eq!(view.items[1].media_name, None);
        assert_eq!(
            clip.timeline_start,
            rational_time_view(RationalTime::new(3003, 1001).unwrap())
        );
        assert_eq!(
            clip.source_start,
            Some(rational_time_view(RationalTime::new(1, 2).unwrap()))
        );
        assert_eq!(
            clip.timeline_duration,
            rational_time_view(RationalTime::new(5, 2).unwrap())
        );
        let text = &view.items[1];
        assert_eq!(text.clip_id, text_clip_id.to_string());
        assert_eq!(text.content_kind, super::TimelineClipContentKindView::Text);
        assert_eq!(text.media_id, None);
        assert_eq!(text.source_start, None);
        assert_eq!(text.text.as_deref(), Some("Title"));
        assert_eq!(
            text.formatting,
            Some(super::text_formatting_view(TextFormatting::default()))
        );
        assert_eq!(
            text.timeline_duration,
            rational_time_view(RationalTime::new(7, 3).unwrap())
        );
        assert_eq!(
            view.items[2].content_kind,
            super::TimelineClipContentKindView::Caption
        );
    }

    #[test]
    fn timeline_marker_bridge_views_keep_labels_and_exact_rational_values() {
        let project_id = ProjectId::generate();
        let project_instance_id = ProjectInstanceId::generate();
        let result = QueryResult {
            query_id: "timeline.markers".to_owned(),
            schema_version: 1,
            summary: ProjectSummary {
                project_id,
                project_instance_id,
                project_revision: ProjectRevision::new(23),
                name: "Bridge marker fixture".to_owned(),
            },
            media_page: None,
            media_item: None,
            timeline_tracks: None,
            timeline_tracks_v2: None,
            timeline_clip_page: None,
            timeline_clip_page_v2: None,
            timeline_snap: None,
            timeline_marker_page: None,
            timeline_sequence_settings: None,
            project_ai_generation: None,
            portable: None,
            project_sequences: None,
            sequence_timeline: None,
            project_shaders: None,
            saved_revision: None,
            disk_revision: None,
            recovery_status: None,
            salvage_available: None,
            timeline_problems: None,
            timeline_clip: None,
            project_validate: None,
            timeline_overview: None,
        };
        let marker_id = MarkerId::generate();
        let marker_page = TimelineMarkerPage {
            items: vec![TimelineMarkerState {
                marker_id,
                timeline_time: RationalTime::new(3003, 1001).unwrap(),
                label: "Act two".to_owned(),
            }],
            total_count: 4,
            offset: 2,
            limit: 1,
            next_offset: Some(3),
        };

        let view = timeline_marker_page_view(&result, &marker_page);

        assert_eq!(view.project_id, project_id.to_string());
        assert_eq!(view.project_instance_id, project_instance_id.to_string());
        assert_eq!(view.project_revision, 23);
        assert_eq!(view.total_count, 4);
        assert_eq!(view.offset, 2);
        assert_eq!(view.limit, 1);
        assert_eq!(view.next_offset, Some(3));
        let marker = &view.items[0];
        assert_eq!(marker.marker_id, marker_id.to_string());
        assert_eq!(marker.label, "Act two");
        assert_eq!(
            marker.timeline_time,
            rational_time_view(RationalTime::new(3003, 1001).unwrap())
        );
    }

    #[test]
    fn timeline_snap_bridge_views_preserve_marker_targets() {
        let project_id = ProjectId::generate();
        let project_instance_id = ProjectInstanceId::generate();
        let marker_id = MarkerId::generate();
        let result = QueryResult {
            query_id: "timeline.snap".to_owned(),
            schema_version: 2,
            summary: ProjectSummary {
                project_id,
                project_instance_id,
                project_revision: ProjectRevision::new(31),
                name: "Bridge snap fixture".to_owned(),
            },
            media_page: None,
            media_item: None,
            timeline_tracks: None,
            timeline_tracks_v2: None,
            timeline_clip_page: None,
            timeline_clip_page_v2: None,
            timeline_snap: None,
            timeline_marker_page: None,
            timeline_sequence_settings: None,
            project_ai_generation: None,
            portable: None,
            project_sequences: None,
            sequence_timeline: None,
            project_shaders: None,
            saved_revision: None,
            disk_revision: None,
            recovery_status: None,
            salvage_available: None,
            timeline_problems: None,
            timeline_clip: None,
            project_validate: None,
            timeline_overview: None,
        };
        let snap = TimelineSnapResult {
            raw_target_time: RationalTime::new(5, 2).unwrap(),
            resolved_target_time: RationalTime::new(3, 1).unwrap(),
            snapped: true,
            moving_anchor: TimelineSnapMovingAnchor::Start,
            target_kind: TimelineSnapTargetKind::Marker,
            target_time: RationalTime::new(3, 1).unwrap(),
            target_track_id: None,
            target_clip_id: None,
            target_marker_id: Some(marker_id),
        };

        let view = timeline_snap_view(&result, &snap);

        assert_eq!(view.target_kind, super::TimelineSnapTargetKindView::Marker);
        assert_eq!(view.target_marker_id, Some(marker_id.to_string()));
        assert_eq!(view.project_revision, 31);
    }

    #[test]
    fn artifact_cache_root_is_unavailable_without_required_environment_paths() {
        assert_eq!(
            configured_media_artifact_cache_root(CachePlatform::MacOs, None, None, None),
            None,
        );
        assert_eq!(
            configured_media_artifact_cache_root(CachePlatform::Linux, None, None, None),
            None,
        );
        assert_eq!(
            configured_media_artifact_cache_root(CachePlatform::Windows, None, None, None),
            None,
        );
        assert_eq!(
            configured_media_artifact_cache_root(
                CachePlatform::Unsupported,
                Some(PathBuf::from("/home/test")),
                None,
                None,
            ),
            None,
        );
    }

    #[test]
    fn artifact_events_are_absent_rather_than_failed_without_a_service() {
        // Android has no cached-artifact service. The generated stream wrapper
        // discards the subscribe call's future, so returning an error here became
        // an unhandled ProjectBridgeError that escaped every Dart catch site.
        let directory = TestHostDirectory::new();
        let handle = handle_without_artifact_service(&directory);

        assert!(
            handle.media_artifact_event_receiver().is_none(),
            "a platform without cached artifacts must subscribe to nothing, not fail",
        );
        let error = handle
            .read_media_artifact(
                MediaArtifactKindView::Thumbnail,
                CacheKey::new(
                    CacheArtifactKind::Thumbnail,
                    SourceFingerprint::from_bytes(b"source"),
                    ParametersFingerprint::from_bytes(b"thumbnail"),
                )
                .to_hex(),
            )
            .expect_err("a missing cache must be reported, not ignored");
        assert_eq!(error.code, "CACHE_UNAVAILABLE");
    }

    #[test]
    fn audio_cleanup_reports_a_missing_source_with_the_core_code() {
        let directory = TestHostDirectory::new();
        let handle = handle_without_artifact_service(&directory);
        let missing = directory.0.join("no-such-source-9f2.wav");
        let destination = directory.0.join("cleaned.wav");

        let result = handle.clean_up_audio(
            missing.display().to_string(),
            destination.display().to_string(),
            None,
            12,
        );

        assert!(!result.succeeded);
        // The code is the core's, so a client switches on one vocabulary whichever
        // layer refuses the request.
        assert_eq!(result.error_code, "INVALID_ARGUMENTS");
        assert!(!destination.exists());
    }

    #[test]
    fn audio_cleanup_refuses_a_zero_reduction_before_measuring_anything() {
        let directory = TestHostDirectory::new();
        let handle = handle_without_artifact_service(&directory);

        let result = handle.clean_up_audio(
            directory.0.join("anything.wav").display().to_string(),
            directory.0.join("cleaned.wav").display().to_string(),
            Some(-30),
            0,
        );

        assert!(!result.succeeded);
        assert_eq!(result.error_code, "INVALID_ARGUMENTS");
        assert!(result.message.contains("reduction"));
    }

    #[test]
    fn caption_preview_returns_editable_exact_millisecond_cues_without_mutation() {
        let directory = TestHostDirectory::new();
        let handle = handle_without_artifact_service(&directory);
        let captions = directory.0.join("captions.srt");
        std::fs::write(
            &captions,
            "1\n00:00:01,250 --> 00:00:03,000\nA caption to review\n\n",
        )
        .unwrap();
        let before = handle.summary().unwrap();

        let preview = handle
            .preview_timeline_captions(captions.display().to_string())
            .unwrap();

        assert_eq!(preview.format_name, "SubRip");
        assert_eq!(preview.cue_count, 1);
        assert_eq!(preview.cues[0].start_ms, 1_250);
        assert_eq!(preview.cues[0].end_ms, 3_000);
        assert_eq!(preview.cues[0].text, "A caption to review");
        assert_eq!(handle.summary().unwrap().revision, before.revision);
    }

    #[test]
    fn reviewed_caption_import_is_revision_checked_and_uses_the_project_command() {
        let directory = TestHostDirectory::new();
        let handle = handle_without_artifact_service(&directory);
        let before = handle.summary().unwrap();
        let cue = ProjectCaptionCueView {
            start_ms: 1_250,
            end_ms: 3_000,
            text: "Corrected by the editor".to_owned(),
        };

        let stale = handle.import_reviewed_timeline_captions(
            before.project_id.clone(),
            before.project_instance_id.clone(),
            before.revision + 1,
            vec![cue.clone()],
        );
        assert!(!stale.succeeded);
        assert_eq!(stale.error_code, "REVISION_CONFLICT");
        assert_eq!(handle.summary().unwrap().revision, before.revision);

        let applied = handle.import_reviewed_timeline_captions(
            before.project_id,
            before.project_instance_id,
            before.revision,
            vec![cue],
        );
        assert!(applied.succeeded, "{}", applied.message);
        assert!(applied.message.contains("Imported 1 reviewed captions"));
        assert_eq!(handle.summary().unwrap().revision, before.revision + 1);
    }

    #[test]
    fn caption_time_view_rejects_negative_and_non_millisecond_values() {
        assert!(rational_time_millis(RationalTime::new(1, 2).unwrap()).is_ok());
        assert!(rational_time_millis(RationalTime::new(-1, 1).unwrap()).is_err());
        assert!(rational_time_millis(RationalTime::new(1, 3).unwrap()).is_err());
    }

    #[test]
    fn proxy_artifact_events_stay_internal_to_the_core_service() {
        let mut event = MediaArtifactEvent {
            sequence: 1,
            media_id: MediaId::generate(),
            kind: CacheArtifactKind::Thumbnail,
            cache_key: CacheKey::new(
                CacheArtifactKind::Thumbnail,
                SourceFingerprint::from_bytes(b"source"),
                ParametersFingerprint::from_bytes(b"thumbnail"),
            ),
            job_id: JobId::generate(),
            state: MediaArtifactEventState::Succeeded,
            error_code: None,
        };

        for (kind, expected) in [
            (
                CacheArtifactKind::Thumbnail,
                Some(MediaArtifactKindView::Thumbnail),
            ),
            (
                CacheArtifactKind::Waveform,
                Some(MediaArtifactKindView::Waveform),
            ),
            (CacheArtifactKind::Proxy, None),
        ] {
            event.kind = kind;
            assert_eq!(
                media_artifact_event_view(event.clone()).map(|view| view.kind),
                expected
            );
        }
    }
    #[test]
    fn bridge_transcription_rejects_another_session_a_stale_revision_and_an_unknown_job() {
        let directory = TestHostDirectory::new();
        let session =
            ProjectFileSession::create_new(directory.0.join("captions.orproj"), "B").unwrap();
        let Some(service) = TranscriptionService::new() else {
            return;
        };
        let handler = BridgeTranscriptionHandler {
            service: Arc::new(service),
        };
        let project_id = session.session().project_id();
        let project_instance_id = session.session().project_instance_id();

        let other_session = handler.handle_transcription_request(
            session.session(),
            TranscriptionRequest::Status {
                project_id: ProjectId::generate(),
                project_instance_id,
                job_id: JobId::generate(),
            },
        );
        assert!(matches!(
            other_session,
            TranscriptionResponse::Failure(failure) if failure.code == "PROJECT_SESSION_MISMATCH"
        ));

        let stale = handler.handle_transcription_request(
            session.session(),
            TranscriptionRequest::Start {
                project_id,
                project_instance_id,
                expected_project_revision: ProjectRevision::new(99),
                media_id: MediaId::generate(),
            },
        );
        assert!(matches!(
            stale,
            TranscriptionResponse::Failure(failure) if failure.code == "PROJECT_REVISION_CONFLICT"
        ));

        let unknown = handler.handle_transcription_request(
            session.session(),
            TranscriptionRequest::Proposal {
                project_id,
                project_instance_id,
                job_id: JobId::generate(),
            },
        );
        assert!(matches!(
            unknown,
            TranscriptionResponse::Failure(failure) if failure.code == "PROPOSAL_UNAVAILABLE"
        ));
    }
}

#[cfg(test)]
mod media_display_name_tests {
    use super::media_display_name;

    #[test]
    fn a_file_uri_is_named_by_its_file() {
        assert_eq!(
            media_display_name("file:///Users/me/Movies/narration/mo1.wav"),
            "mo1.wav"
        );
        assert_eq!(
            media_display_name("file:///home/huou/Videos/13.mp4"),
            "13.mp4"
        );
    }

    #[test]
    fn a_percent_escaped_name_is_decoded() {
        assert_eq!(
            media_display_name("file:///Users/me/Movies/my%20clip%20%232.mov"),
            "my clip #2.mov"
        );
        assert_eq!(
            media_display_name("file:///Users/me/Movies/%E5%AA%92%E4%BD%93.mkv"),
            "媒体.mkv"
        );
    }

    #[test]
    fn a_raw_path_is_named_on_either_separator() {
        assert_eq!(
            media_display_name("C:\\Users\\hp\\Videos\\13.mp4"),
            "13.mp4"
        );
        assert_eq!(media_display_name("/Users/me/13.mp4"), "13.mp4");
        assert_eq!(media_display_name("13.mp4"), "13.mp4");
    }

    #[test]
    fn a_name_that_only_looks_escaped_is_left_alone() {
        // `+` means a space in a query string, never in a path segment, and a
        // stray or truncated escape is not a character.
        assert_eq!(media_display_name("file:///tmp/a+b.mov"), "a+b.mov");
        assert_eq!(media_display_name("file:///tmp/100%.mov"), "100%.mov");
        assert_eq!(media_display_name("file:///tmp/bad%zz.mov"), "bad%zz.mov");
        assert_eq!(media_display_name("file:///tmp/trailing%2"), "trailing%2");
    }

    #[test]
    fn a_source_with_no_name_stays_whole_rather_than_becoming_an_identifier() {
        assert_eq!(media_display_name(""), "");
        // An Android document URI names the document in its last segment; the
        // library has always shown that rather than the whole URI.
        assert_eq!(
            media_display_name(
                "content://com.android.providers.media.documents/document/video%3A1234"
            ),
            "video:1234"
        );
    }
}

#[cfg(test)]
mod duration_label_tests {
    use super::duration_label;
    use or_core::RationalTime;

    fn at(numerator: i64, denominator: u32) -> RationalTime {
        RationalTime::new(numerator, denominator).unwrap()
    }

    #[test]
    fn a_duration_is_stated_in_seconds_not_as_a_fraction() {
        // The real project's narration: an 8 kHz WAV whose exact duration is
        // 47087/8000 s. The media tile printed the fraction verbatim.
        assert_eq!(duration_label(at(47_087, 8_000)), "5.886 s");
        assert_eq!(duration_label(at(47_087, 1)), "47087 s");
        assert_eq!(duration_label(at(1, 2)), "0.5 s");
        assert_eq!(duration_label(at(12, 1)), "12 s");
        assert_eq!(duration_label(at(257, 500)), "0.514 s");
    }

    #[test]
    fn a_sub_millisecond_duration_does_not_read_as_empty() {
        // A single 48 kHz sample would round to `0 s`, which reads as a bug in
        // the file rather than a very short one.
        assert_eq!(duration_label(at(1, 48_000)), "0.000021 s");
        assert_eq!(duration_label(at(0, 1)), "0 s");
    }
}

#[cfg(test)]
mod stack_tests {
    use super::{effects_from_view, stack_from_view, visual_settings_view};
    use crate::api::views::ProjectTimelineVisualSettingsView;
    use or_core::{EffectReference, VisualSettings};

    fn settings_with(effects: Vec<EffectReference>) -> VisualSettings {
        VisualSettings {
            effects,
            ..VisualSettings::default()
        }
    }

    /// A view that states the stack it wants, with the per-kind values the same
    /// view would carry for an update.
    fn view_stating(stack: &[u8], settings: &VisualSettings) -> ProjectTimelineVisualSettingsView {
        let mut view = visual_settings_view(settings);
        view.update_effect_stack = true;
        view.effect_stack = stack.to_vec();
        view
    }

    /// Reordering is the claim the per-kind flags cannot make: they can change a
    /// value and append, never swap two entries. A stack written whole has to be
    /// the order the caller named, with each entry rebuilt from the same view.
    #[test]
    fn a_stack_written_whole_is_the_order_the_caller_named() {
        let original = settings_with(vec![
            EffectReference::Contrast {
                amount_milli: 1_500,
            },
            EffectReference::GaussianBlur {
                radius_milli: 4_000,
            },
        ]);
        let mut view = view_stating(&[4, 2], &original);
        // The blur radius and the contrast amount travel in the same view, so the
        // moved effect keeps its value rather than arriving at its default.
        view.gaussian_blur_radius_milli = 4_000;
        view.update_gaussian_blur = true;
        view.contrast_amount_milli = 1_500;
        view.update_contrast = true;

        let stack = stack_from_view(&view).expect("the view states a stack");
        assert_eq!(
            stack,
            vec![
                EffectReference::GaussianBlur {
                    radius_milli: 4_000
                },
                EffectReference::Contrast {
                    amount_milli: 1_500
                },
            ],
            "a whole-stack write must keep the caller's order and each entry's value"
        );
    }

    /// Removal is the other half: a stack that omits an entry is a stack without
    /// it, and the entry that remains keeps its place.
    #[test]
    fn a_stack_written_whole_can_drop_an_entry() {
        let original = settings_with(vec![
            EffectReference::Brightness { amount_milli: 200 },
            EffectReference::Contrast {
                amount_milli: 1_500,
            },
            EffectReference::Saturation { amount_milli: 800 },
        ]);
        let mut view = view_stating(&[1, 3], &original);
        view.brightness_amount_milli = 200;
        view.update_brightness = true;
        view.saturation_amount_milli = 800;
        view.update_saturation = true;

        let stack = stack_from_view(&view).expect("the view states a stack");
        assert_eq!(
            stack,
            vec![
                EffectReference::Brightness { amount_milli: 200 },
                EffectReference::Saturation { amount_milli: 800 },
            ]
        );
    }

    /// A view that does not state a stack keeps the additive behaviour, which is
    /// what the ordinary Apply does and what older callers rely on.
    #[test]
    fn a_view_without_a_stack_still_updates_values_in_place() {
        let original = settings_with(vec![EffectReference::Brightness { amount_milli: 100 }]);
        let mut view = visual_settings_view(&original);
        view.brightness_amount_milli = 900;
        view.update_brightness = true;

        assert!(stack_from_view(&view).is_none());
        let effects = effects_from_view(&original.effects, &view);
        assert_eq!(
            effects,
            vec![EffectReference::Brightness { amount_milli: 900 }]
        );
    }
}

#[cfg(test)]
mod curve_text_tests {
    use super::*;

    #[test]
    fn a_curve_written_as_pairs_round_trips_through_its_text_form() {
        // The panel shows the curve back as text and the CLI writes it as text,
        // so the two must agree exactly or an edit would silently reshape the
        // grade every time it was shown.
        let curve = or_core::ToneCurve::new(vec![
            or_core::CurvePoint::new(0, 4),
            or_core::CurvePoint::new(128, 150),
            or_core::CurvePoint::new(255, 250),
        ])
        .expect("valid");
        let text = format_curve(Some(&curve));
        assert_eq!(text, "0:4,128:150,255:250");
        let parsed = parse_curve_text(&text).expect("parsed");
        assert_eq!(or_core::ToneCurve::new(parsed).expect("valid"), curve);
    }

    #[test]
    fn an_absent_curve_is_empty_text_and_parses_as_nothing_to_write() {
        assert_eq!(format_curve(None), "");
        assert!(
            parse_curve_text("").is_err(),
            "empty is a mistake, not a curve"
        );
        assert!(parse_curve_text("   ").is_err());
    }

    #[test]
    fn a_typo_names_what_is_wrong_rather_than_failing_generically() {
        let message = parse_curve_text("0:0,128").expect_err("needs a pair");
        assert!(message.contains("input:output"), "got {message}");
        let message = parse_curve_text("0:0,300:10").expect_err("300 is not a level");
        assert!(message.contains("0 to 255"), "got {message}");
    }
}

#[cfg(test)]
mod transition_kind_table_tests {
    use super::{transition_from_view, transition_kind_code};
    use crate::api::views::RationalTimeView;
    use or_core::{RationalTime, TransitionKind, TransitionReference};

    /// One transition of this kind, at one second.
    fn a_transition(kind: TransitionKind) -> Option<TransitionReference> {
        Some(TransitionReference {
            kind,
            duration: RationalTime::new(1, 1).expect("one second is a rational time"),
            easing: or_core::TransitionEasing::Linear,
        })
    }

    /// Every kind the engine declares must be reachable by BOTH bridge tables.
    ///
    /// Three things must agree and only one of them is derived: `TransitionKind::ALL`
    /// declares what the compositor can draw, `transition_kind_code` numbers the kinds
    /// the app receives, and `transition_from_view` turns a number back into a kind.
    /// Both bridge tables are hand-written 14-arm matches, so a kind added to the
    /// engine compiles fine and is silently unreachable — the app draws "None" for a
    /// join that exists, or refuses a kind the renderer can draw. This lane walks the
    /// engine's own list, so the next kind is covered without editing it.
    ///
    /// The codes are pinned rather than discovered: a saved clip stores the number, so
    /// renumbering would change what an existing project means. That is why this reads
    /// `TransitionKind::ALL` for MEMBERSHIP and a fixed expectation for ORDER.
    #[test]
    fn every_transition_the_engine_can_draw_survives_both_bridge_tables() {
        for kind in TransitionKind::ALL {
            let view = crate::api::views::RationalTimeView {
                numerator: 1,
                denominator: 1,
            };
            let code = transition_kind_code(a_transition(kind));
            assert!(
                (1..=TransitionKind::ALL.len() as u8).contains(&code),
                "{kind:?} is numbered {code}, which is outside 1..={}",
                TransitionKind::ALL.len()
            );
            let back = transition_from_view(code, view, 0).unwrap_or_else(|error| {
                panic!("{kind:?} was numbered {code} and refused: {error:?}")
            });
            assert_eq!(
                back.map(|transition| transition.kind),
                Some(kind),
                "{kind:?} was numbered {code} and read back as a different kind"
            );
        }
        assert!(
            transition_from_view(
                0,
                RationalTimeView {
                    numerator: 1,
                    denominator: 1
                },
                0
            )
            .expect("zero is a legal view")
            .is_none(),
            "0 means 'no transition' and must never become a kind"
        );
        assert!(
            transition_from_view(
                TransitionKind::ALL.len() as u8 + 1,
                RationalTimeView {
                    numerator: 1,
                    denominator: 1
                },
                0
            )
            .is_err(),
            "a number past the last kind is refused rather than wrapped"
        );
    }

    /// Two kinds must not share a number, or a saved project changes meaning.
    #[test]
    fn every_kind_is_numbered_once() {
        let mut seen: Vec<(u8, TransitionKind)> = Vec::new();
        for kind in TransitionKind::ALL {
            let code = transition_kind_code(a_transition(kind));
            if let Some((other_code, other)) = seen.iter().find(|(c, _)| *c == code) {
                panic!("{kind:?} and {other:?} are both numbered {code} (and {other_code})");
            }
            seen.push((code, kind));
        }
    }
}

#[cfg(test)]
mod effect_kind_table_tests {
    use super::{
        LAST_EFFECT_KIND, ProjectTimelineVisualSettingsView, effect_kind_code, effects_from_view,
        visual_settings_view,
    };
    use or_core::{EffectReference, VisualSettings};

    fn settings_with(effects: Vec<EffectReference>) -> VisualSettings {
        VisualSettings {
            effects,
            ..VisualSettings::default()
        }
    }

    /// Every kind the writer can build must be reachable by the loop that appends
    /// a new effect to a stack.
    ///
    /// The three places agree only by inspection: `effect_kind_code` numbers the
    /// kinds, `effect_from_view` builds them, and `effects_from_view` walks them.
    /// A kind missing from the walk is editable in the inspector and never lands
    /// in the project — which a person reads as "Apply did nothing".
    #[test]
    fn every_kind_the_writer_knows_is_appended_by_the_loop() {
        let codes: Vec<u8> = [
            EffectReference::Brightness { amount_milli: 1 },
            EffectReference::Contrast { amount_milli: 1 },
            EffectReference::Saturation { amount_milli: 1 },
            EffectReference::GaussianBlur { radius_milli: 1 },
            EffectReference::Exposure { stops_milli: 1 },
            EffectReference::Temperature { amount_milli: 1 },
            EffectReference::Tint { amount_milli: 1 },
            EffectReference::Vibrance { amount_milli: 1 },
            EffectReference::Vignette { amount_milli: 1 },
            EffectReference::Sharpen {
                amount_milli: 1,
                radius_milli: 1,
            },
            EffectReference::Posterize { levels: 8 },
            EffectReference::HueRotate { degrees_milli: 1 },
            EffectReference::MotionBlur {
                distance_milli: 1,
                angle_milli_degrees: 1,
            },
            EffectReference::SpinBlur {
                sweep_milli_degrees: 1,
            },
            EffectReference::ZoomBlur {
                amount_basis_points: 1,
            },
            EffectReference::Glow {
                radius_milli: 1,
                amount_basis_points: 1,
            },
            EffectReference::Grain {
                amount_basis_points: 1,
                size_hundredths: 1,
            },
            // Kinds 18 and 19 were added to the writer and NOT to this table, so the
            // lane that exists to catch exactly that gap was itself three codes short.
            // It asserted a count against LAST_EFFECT_KIND, which is why the omission
            // surfaced as soon as the constant moved — and why the table has to list
            // every kind rather than a representative few.
            EffectReference::ShadowHighlight {
                lift_basis_points: 1,
                recover_basis_points: 1,
            },
            EffectReference::Clarity {
                amount_basis_points: 1,
                radius_milli: 1,
            },
            EffectReference::Pixelate { size_milli: 1_000 },
            EffectReference::Glitch {
                distance_milli: 1,
                band_milli: 10,
            },
            EffectReference::EdgeDetect {
                amount_basis_points: 1,
            },
            EffectReference::Sketch {
                amount_basis_points: 1,
            },
            EffectReference::Vhs {
                chroma_shift_milli: 1,
                scanline_basis_points: 1,
            },
        ]
        .iter()
        .map(|effect| effect_kind_code(*effect))
        .collect();
        assert_eq!(
            codes.len(),
            usize::from(LAST_EFFECT_KIND),
            "the table has {codes:?} but LAST_EFFECT_KIND is {LAST_EFFECT_KIND}"
        );
        let mut sorted = codes.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(
            sorted.len(),
            codes.len(),
            "two kinds share a code: {codes:?}"
        );
        // The count above is only as good as this table, and the table was THREE
        // CODES SHORT for two releases: kinds 18 (shadow/highlight) and 19 (clarity)
        // were added to the writer and to `effect_kind_code` while the table still
        // ended at Grain. The count could not see it because `LAST_EFFECT_KIND` was
        // 17 at the time — both numbers were wrong together.
        //
        // These assertions do not depend on the constant at all: the codes are
        // contiguous from 1, and the highest one IS the constant. A table that stops
        // short now fails here instead of agreeing with a stale bound.
        assert_eq!(
            sorted.first().copied(),
            Some(1),
            "effect kind codes start at 1: {codes:?}"
        );
        assert_eq!(
            *sorted.last().expect("the table is not empty"),
            LAST_EFFECT_KIND,
            "the highest kind code in this table must BE LAST_EFFECT_KIND, or the loop \
             that appends a new effect stops short of a kind the writer knows"
        );
        for (index, code) in sorted.iter().enumerate() {
            assert_eq!(
                *code,
                u8::try_from(index + 1).expect("codes fit in u8"),
                "kind codes must be contiguous from 1, or one of them is unreachable: \
                 {codes:?}"
            );
        }
        assert!(
            codes
                .iter()
                .all(|code| (1..=LAST_EFFECT_KIND).contains(code)),
            "a kind is numbered outside the loop's range: {codes:?}"
        );
    }

    /// Naming one kind must append that kind, for every kind the writer knows.
    ///
    /// `effect_kind_modified` is the third table, and it was the one that could
    /// fall behind without a lane noticing: the count above proves
    /// `effect_kind_code` reaches `LAST_EFFECT_KIND`, but nothing proved the walk
    /// that APPENDS a new entry reached it too. It stopped at 19 while the
    /// constant was 20, so `--pixelate` on a clip whose stack had no pixelate
    /// already in it wrote nothing at all and answered success — the picture
    /// simply never changed, which a person reads as "Apply did nothing".
    ///
    /// Driving `effects_from_view` from an empty stack is what makes the append
    /// loop the only thing under test: the update arm is unreachable when there
    /// is nothing to update.
    #[test]
    fn every_kind_the_writer_knows_is_appended_when_a_caller_names_it() {
        for kind in 1..=LAST_EFFECT_KIND {
            let one = sample_effect_of(kind);
            let mut view = visual_settings_view(&settings_with(vec![one]));
            // Only this kind is stated. Every other flag stays false, so an
            // effect that appears came from this one code and no other.
            set_modified(&mut view, kind, true);
            let appended = effects_from_view(&[], &view);
            assert_eq!(
                appended
                    .iter()
                    .map(|effect| effect_kind_code(*effect))
                    .collect::<Vec<u8>>(),
                vec![kind],
                "kind {kind} was named and the append loop produced {appended:?}"
            );
            // And stating it again over an existing entry updates in place
            // rather than duplicating, which is the arm a real inspector Apply
            // takes.
            let updated = effects_from_view(&[one], &view);
            assert_eq!(
                updated,
                vec![one],
                "kind {kind} must update its own entry, not add a second"
            );
        }
    }

    /// One reachable value per kind, so a view built from it carries non-default
    /// numbers for the kind under test.
    fn sample_effect_of(kind: u8) -> EffectReference {
        match kind {
            1 => EffectReference::Brightness { amount_milli: 250 },
            2 => EffectReference::Contrast {
                amount_milli: 1_250,
            },
            3 => EffectReference::Saturation { amount_milli: 750 },
            4 => EffectReference::GaussianBlur {
                radius_milli: 4_000,
            },
            5 => EffectReference::Exposure { stops_milli: 500 },
            6 => EffectReference::Temperature { amount_milli: 300 },
            7 => EffectReference::Tint { amount_milli: 300 },
            8 => EffectReference::Vibrance { amount_milli: 400 },
            9 => EffectReference::Vignette {
                amount_milli: 1_200,
            },
            10 => EffectReference::Sharpen {
                amount_milli: 1_200,
                radius_milli: 2_000,
            },
            11 => EffectReference::Posterize { levels: 8 },
            12 => EffectReference::HueRotate {
                degrees_milli: 90_000,
            },
            13 => EffectReference::MotionBlur {
                distance_milli: 8_000,
                angle_milli_degrees: 45_000,
            },
            14 => EffectReference::SpinBlur {
                sweep_milli_degrees: 40_000,
            },
            15 => EffectReference::ZoomBlur {
                amount_basis_points: 3_000,
            },
            16 => EffectReference::Glow {
                radius_milli: 12_000,
                amount_basis_points: 5_000,
            },
            17 => EffectReference::Grain {
                amount_basis_points: 3_000,
                size_hundredths: 2,
            },
            18 => EffectReference::ShadowHighlight {
                lift_basis_points: 4_000,
                recover_basis_points: 3_000,
            },
            19 => EffectReference::Clarity {
                amount_basis_points: 3_500,
                radius_milli: 24_000,
            },
            20 => EffectReference::Pixelate { size_milli: 24_000 },
            21 => EffectReference::Glitch {
                distance_milli: 6_000,
                band_milli: 125,
            },
            22 => EffectReference::EdgeDetect {
                amount_basis_points: 8_000,
            },
            23 => EffectReference::Sketch {
                amount_basis_points: 7_000,
            },
            24 => EffectReference::Vhs {
                chroma_shift_milli: 2_500,
                scanline_basis_points: 3_000,
            },
            other => panic!("sample_effect_of has no entry for kind {other}"),
        }
    }

    fn set_modified(view: &mut ProjectTimelineVisualSettingsView, kind: u8, stated: bool) {
        match kind {
            1 => view.update_brightness = stated,
            2 => view.update_contrast = stated,
            3 => view.update_saturation = stated,
            4 => view.update_gaussian_blur = stated,
            5 => view.update_exposure = stated,
            6 => view.update_temperature = stated,
            7 => view.update_tint = stated,
            8 => view.update_vibrance = stated,
            9 => view.update_vignette = stated,
            10 => view.update_sharpen = stated,
            11 => view.update_posterize = stated,
            12 => view.update_hue_rotate = stated,
            13 => view.update_motion_blur = stated,
            14 => view.update_spin_blur = stated,
            15 => view.update_zoom_blur = stated,
            16 => view.update_glow = stated,
            17 => view.update_grain = stated,
            18 => view.update_shadow_highlight = stated,
            19 => view.update_clarity = stated,
            20 => view.update_pixelate = stated,
            21 => view.update_glitch = stated,
            22 => view.update_edge_detect = stated,
            23 => view.update_sketch = stated,
            24 => view.update_vhs = stated,
            other => panic!("set_modified has no entry for kind {other}"),
        }
    }
}

#[cfg(test)]
mod clip_link_view_tests {
    use super::tests::{TestHostDirectory, handle_without_artifact_service};
    use super::timeline_clip_view;
    use or_core::{
        ClipContent, ClipId, ClipSettings, LinkId, RationalTime, TimeRange, TimelineClipState,
        VisualSettings,
    };
    use std::collections::{HashMap, HashSet};

    fn media_clip(link: Option<LinkId>) -> TimelineClipState {
        TimelineClipState {
            clip_id: ClipId::generate(),
            timeline_start: RationalTime::new(0, 1).expect("zero"),
            timeline_duration: RationalTime::new(2, 1).expect("two seconds"),
            content: ClipContent::Media {
                media_id: or_core::MediaId::generate(),
                source_range: TimeRange::new(
                    RationalTime::new(0, 1).expect("zero"),
                    RationalTime::new(2, 1).expect("two seconds"),
                )
                .expect("a range"),
                playback_rate: or_core::RationalRate::new(1, 1).expect("unity"),
                reversed: false,
                frozen: false,
            },
            link,
            settings: ClipSettings::Visual(VisualSettings::default()),
        }
    }

    /// A compound clip in the contents panel carries the sequence's NAME.
    ///
    /// The panel labelled a compound clip `Sequence <uuid>`, which is the same defect
    /// `media_name` exists to prevent — an internal identifier shown to a person, here on the
    /// one surface that exists to say what a clip contains.
    #[test]
    fn a_compound_clip_carries_its_sequence_name_and_not_only_its_id() {
        let sequence_id = or_core::SequenceId::generate();
        let clip = TimelineClipState {
            clip_id: ClipId::generate(),
            timeline_start: RationalTime::new(0, 1).expect("zero"),
            timeline_duration: RationalTime::new(2, 1).expect("two seconds"),
            content: ClipContent::Compound { sequence_id },
            link: None,
            settings: ClipSettings::Visual(VisualSettings::default()),
        };
        let sequences = HashMap::from([(sequence_id, "Shot A".to_owned())]);
        let view = timeline_clip_view(&clip, &HashMap::new(), &HashSet::new(), &sequences);
        assert_eq!(
            view.sequence_name.as_deref(),
            Some("Shot A"),
            "the contents panel must have a name to show"
        );
        assert_eq!(
            view.sequence_id.as_deref(),
            Some(sequence_id.to_string().as_str()),
            "the id is still carried, for a caller that needs to open it"
        );

        // A sequence the project no longer holds answers no name, so a dangling reference
        // reads as "Sequence" rather than as an identifier.
        let dangling = timeline_clip_view(&clip, &HashMap::new(), &HashSet::new(), &HashMap::new());
        assert_eq!(dangling.sequence_name, None);
    }

    #[test]
    fn a_clip_in_a_group_says_which_group_it_is_in() {
        let link = LinkId::generate();
        let grouped = media_clip(Some(link));
        let alone = media_clip(None);
        let names = HashMap::new();
        let with_audio = HashSet::new();
        let sequences = HashMap::new();

        assert_eq!(
            timeline_clip_view(&grouped, &names, &with_audio, &sequences).link,
            Some(link.to_string()),
            "the timeline draws the joins from this, and a drag reads it to know \
             what it will carry"
        );
        assert_eq!(
            timeline_clip_view(&alone, &names, &with_audio, &sequences).link,
            None,
            "a clip nobody linked must not claim a group"
        );
    }

    #[test]
    fn linking_refuses_a_clip_id_the_engine_cannot_parse() {
        // The refusal happens before the host is asked anything, which is why an
        // id that never existed is still a usage answer rather than a not-found.
        let directory = TestHostDirectory::new();
        let handle = handle_without_artifact_service(&directory);
        let result = handle.link_timeline_clips(
            "01234567-89ab-4def-8123-456789abcdef".to_owned(),
            "fedcba98-7654-4cba-8fed-cba987654321".to_owned(),
            0,
            vec!["not-a-clip".to_owned()],
            false,
        );
        assert!(!result.succeeded);
        assert_eq!(result.error_code, "INVALID_CLIP_ID");
    }
}

#[cfg(test)]
mod composition_view_tests {
    use super::{
        compositions_against, compositions_dependencies, compositions_fingerprint,
        compositions_for, compositions_refresh,
    };

    /// A project folder with a ledger beside it, so the bridge reads the same
    /// arrangement the product produces: `compositions.json` next to `project.orproj`.
    fn project_with_ledger(
        label: &str,
        source_text: &str,
        ledger: &str,
    ) -> (or_scratch::Scratch, std::path::PathBuf) {
        // The guard comes back with the folder, so the calling lane keeps it alive for
        // as long as it reads the project and it removes itself afterwards. The old
        // helper built a path and never removed it: 13 lanes x every run of the suite
        // was one of the largest contributors to the 22 385 leftover `or-*`
        // directories that filled this host's 7.7 GB `/tmp` tmpfs.
        let guard = or_scratch::Scratch::new(label);
        let root = guard.path().to_path_buf();
        let source = root.join("scene.json");
        std::fs::write(&source, source_text).expect("the scene source");
        std::fs::write(root.join("compositions.json"), ledger).expect("the ledger");
        let project = root.join("project.orproj");
        std::fs::write(&project, b"{}").expect("a placeholder project file");
        (guard, project)
    }

    fn ledger_recording(digest: &str) -> String {
        format!(
            r#"{{"format":"opencut-reinforced-compositions","schema_version":1,"links":[{{
                "id":"link-1","source_kind":"scene","source":"scene.json",
                "media_id":"media-1","output":"clip-1",
                "render":{{"frame_rate_numerator":30,"frame_rate_denominator":1,"width":1920,"height":1080}},
                "digest":"{digest}"}}]}}"#
        )
    }

    /// The fingerprint moves when a file beside the project moves, and only then.
    ///
    /// This is the whole contract the window polls on: nothing moved must cost a few
    /// `stat` calls and answer the same number, and one edited image must answer a
    /// different one. Both halves are asserted, because a fingerprint that changed on
    /// every call would make the panel read the folder every two seconds forever, and
    /// one that never changed would freeze it.
    #[test]
    fn the_fingerprint_moves_only_when_a_file_beside_the_project_does() {
        let digest =
            or_core::CompositionLink::digest_of(b"original", or_core::CompositionRender::DEFAULT);
        let ledger = format!(
            r#"{{"format":"opencut-reinforced-compositions","schema_version":1,"links":[{{
                "id":"link-1","source_kind":"scene","source":"scene.json",
                "media_id":"media-1","output":"clip-1",
                "render":{{"frame_rate_numerator":30,"frame_rate_denominator":1,"width":1920,"height":1080}},
                "digest":"{digest}","dependencies":[
                  {{"path":"images/logo.png","digest":"0000000000000000"}}]}}]}}"#
        );
        let (_guard, project) = project_with_ledger("fingerprint", "original", &ledger);
        let root = project.parent().expect("a folder").to_path_buf();
        std::fs::create_dir_all(root.join("images")).expect("the images folder");
        std::fs::write(root.join("images/logo.png"), b"one").expect("the image");

        let first = compositions_fingerprint(&project).expect("a fingerprint");
        assert_eq!(
            first,
            compositions_fingerprint(&project).expect("a fingerprint"),
            "an unchanged folder is the same fingerprint"
        );

        // A DIFFERENT-LENGTH rewrite, which the design DOES guarantee: the fingerprint
        // folds each file's size as well as its stamp, so no clock is involved.
        //
        // This lane used to write three bytes over three bytes and rely on the
        // modification time moving. That passed on Linux and FAILED on Windows, whose
        // filesystem can report the same timestamp for two writes in quick succession --
        // and the fingerprint's own doc says a same-length rewrite inside one clock tick
        // is exactly what it does not claim to see. Asking for the guarantee the design
        // makes is the lane's job; asking for the one it disclaims was the lane's mistake.
        std::fs::write(root.join("images/logo.png"), b"a different length").expect("the edit");
        let edited = compositions_fingerprint(&project).expect("a fingerprint");
        assert_ne!(first, edited, "an edited image changes the fingerprint");

        // The scene itself, not only its dependencies.
        std::fs::write(root.join("scene.json"), b"edited").expect("the edit");
        let source_moved = compositions_fingerprint(&project).expect("a fingerprint");
        assert_ne!(
            edited, source_moved,
            "an edited source changes the fingerprint"
        );

        // A project that never rendered has no ledger, and that is not a failure: it
        // reads as the empty ledger, exactly as `list_compositions` answers an empty
        // list for the same project. A panel that showed an error on a fresh project
        // would make every person explain a state they do not have.
        std::fs::remove_file(root.join("compositions.json")).expect("the ledger goes");
        assert_eq!(
            compositions_fingerprint(&project).expect("an empty ledger has a fingerprint"),
            or_core::CompositionLedger::empty().fingerprint(&root),
            "a missing ledger is the empty ledger, not an error"
        );

        // A ledger that exists and cannot be parsed is the failure case, and it must
        // not answer a number: a number would be compared against the panel's last one
        // and silently agree.
        std::fs::write(root.join("compositions.json"), b"not a ledger").expect("the damage");
        let damaged = compositions_fingerprint(&project);
        assert!(
            matches!(
                damaged,
                Err(crate::api::project::ProjectBridgeError { ref code, .. })
                    if code == "COMPOSITION_LEDGER_UNREADABLE"
            ),
            "a damaged ledger must say so rather than answer a number, and it answered {:?}",
            damaged
        );
    }

    /// A link that needs no render is ANSWERED, not rendered and not failed.
    ///
    /// The distinction is the whole contract of the button: "nothing to do" is a normal
    /// answer to a normal question, and a caller that received an error for it would show
    /// a person a failure where nothing was wrong.
    #[test]
    fn a_render_that_needs_nothing_is_refused_in_the_rows_own_words() {
        let digest =
            or_core::CompositionLink::digest_of(b"original", or_core::CompositionRender::DEFAULT);
        let (_root, project) =
            project_with_ledger("refresh-current", "original", &ledger_recording(&digest));
        let refused = compositions_refresh(&project, "link-1", None).expect("an answer");
        assert!(!refused.rendered, "a current render must not be rendered");
        assert_eq!(refused.state, "current");
        assert!(
            refused.refusal.contains("has not moved"),
            "the refusal must say why there is nothing to render, and it reads {:?}",
            refused.refusal
        );
        assert!(refused.output.is_empty(), "and it must name no file");
    }

    /// A link whose clip left the project asks for the CLIP, not for a render.
    ///
    /// The media set is what decides it, and `None` means the caller could not look —
    /// which must not be read as "the clip is gone". The one case that renders nothing
    /// for a reason a person can act on is the one asserted here.
    #[test]
    fn a_render_whose_clip_left_asks_for_the_clip_rather_than_rendering() {
        let digest =
            or_core::CompositionLink::digest_of(b"original", or_core::CompositionRender::DEFAULT);
        let (_root, project) =
            project_with_ledger("refresh-detached", "edited", &ledger_recording(&digest));
        let empty = std::collections::HashSet::new();
        let refused = compositions_refresh(&project, "link-1", Some(&empty)).expect("an answer");
        assert!(!refused.rendered, "a detached render must not be rendered");
        assert_eq!(refused.state, "detached");
        assert!(
            refused.refusal.contains("bring the clip back"),
            "the refusal must point at the clip, and it reads {:?}",
            refused.refusal
        );
    }

    /// A caller that cannot read the project is not told the clip is gone.
    ///
    /// Asked of the LIST rather than of the refresh, because the refresh would then go on
    /// to render — the claim being asserted is about the state, and the state is what the
    /// list answers. "The clip is gone" and "I could not look" send a person to two
    /// different places, and a failed read must never produce the first.
    #[test]
    fn a_caller_that_cannot_look_is_not_told_the_clip_is_gone() {
        let digest =
            or_core::CompositionLink::digest_of(b"original", or_core::CompositionRender::DEFAULT);
        let (_root, project) = project_with_ledger(
            "refresh-unknown-media",
            "edited",
            &ledger_recording(&digest),
        );
        let rows = compositions_against(&project, None).expect("the row");
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].state, "stale",
            "a failed read must not claim a render is detached"
        );
    }

    /// An id no link has is an error rather than a silent success.
    #[test]
    fn an_unknown_link_cannot_be_refreshed() {
        let digest =
            or_core::CompositionLink::digest_of(b"original", or_core::CompositionRender::DEFAULT);
        let (_root, project) =
            project_with_ledger("refresh-unknown", "original", &ledger_recording(&digest));
        let error = compositions_refresh(&project, "link-404", None).expect_err("a refusal");
        assert_eq!(error.code, "COMPOSITION_NOT_FOUND");
    }

    #[test]
    fn a_project_with_no_ledger_reports_no_renders_rather_than_failing() {
        let guard = or_scratch::Scratch::new("absent");
        let root = guard.path();
        let project = root.join("project.orproj");
        std::fs::write(&project, b"{}").expect("a placeholder project file");
        // Most projects never rendered a composition. A bridge that failed for them
        // would make every caller write an error branch for a state that is normal.
        let rows = compositions_for(&project).expect("an empty list, not an error");
        assert!(rows.is_empty(), "expected no rows, got {rows:?}");
    }

    #[test]
    fn a_broken_ledger_is_reported_rather_than_read_as_empty() {
        let (_root, project) = project_with_ledger("broken", "original", "{\"format\":\"nope\"}");
        // Empty and unreadable are different: one means nothing was rendered, the
        // other means the file cannot be trusted, and pretending it is empty hides
        // every render the project has.
        let error = compositions_for(&project).expect_err("a broken ledger must not read as empty");
        assert_eq!(error.code, "COMPOSITION_LEDGER_UNREADABLE");
    }

    #[test]
    fn a_ledger_row_carries_the_state_the_source_is_in_right_now() {
        let digest = {
            // Record what the CURRENT bytes hash to, so the row starts current.
            or_core::CompositionLink::digest_of(b"original", or_core::CompositionRender::DEFAULT)
        };
        let (_root, project) =
            project_with_ledger("current", "original", &ledger_recording(&digest));
        let rows = compositions_for(&project).expect("the row");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "link-1");
        assert_eq!(rows[0].state, "current");
        assert_eq!(rows[0].source_kind, "scene");
        assert_eq!(rows[0].source, "scene.json");
    }

    /// A row carries the media item it belongs to, so a window can open the clip
    /// its render went into.
    ///
    /// The media id has to come from the LEDGER: the window holds clips, and a clip
    /// names a media item, so searching the visible clips by source path would be a
    /// guess at which of two clips holding the same file is meant.
    #[test]
    fn a_row_carries_the_media_item_its_render_went_into() {
        let digest =
            or_core::CompositionLink::digest_of(b"original", or_core::CompositionRender::DEFAULT);
        let (_root, project) =
            project_with_ledger("media-id", "original", &ledger_recording(&digest));
        let rows = compositions_for(&project).expect("the row");
        assert_eq!(rows.len(), 1);
        // Not the link id, and not the output path: the media item, which is what a
        // clip is a use of.
        assert_eq!(rows[0].media_id, "media-1");
        assert_eq!(rows[0].id, "link-1");
    }

    #[test]
    fn editing_the_source_turns_the_row_stale_without_the_ledger_changing() {
        let digest =
            or_core::CompositionLink::digest_of(b"original", or_core::CompositionRender::DEFAULT);
        let (root, project) = project_with_ledger("stale", "original", &ledger_recording(&digest));
        // Exactly what a person does: edit the scene, save, come back.
        std::fs::write(root.path().join("scene.json"), b"edited").expect("the edit");
        let rows = compositions_for(&project).expect("the row");
        // NOTHING rewrote the ledger: the state is computed on the way out, which is
        // the only way it can be true at the moment somebody asks.
        assert_eq!(rows[0].state, "stale");
    }

    /// A render whose clip was deleted is reported as DETACHED, and one whose clip is
    /// still there is not — the two halves matter equally, because a check that marked
    /// every row detached would pass the first half alone.
    ///
    /// Through `compositions_against`, the same function the bridge method calls, so the
    /// lane covers the path a panel reads rather than a parallel one written for it.
    #[test]
    fn a_render_whose_clip_left_the_project_says_so_and_the_others_do_not() {
        let digest =
            or_core::CompositionLink::digest_of(b"original", or_core::CompositionRender::DEFAULT);
        let (_root, project) =
            project_with_ledger("detached", "original", &ledger_recording(&digest));

        let present = std::collections::HashSet::from(["media-1".to_owned()]);
        let rows = compositions_against(&project, Some(&present)).expect("the row");
        assert_eq!(
            rows[0].state, "current",
            "a clip that is in the project leaves the render judged by its source"
        );

        let absent = std::collections::HashSet::new();
        let rows = compositions_against(&project, Some(&absent)).expect("the row");
        assert_eq!(
            rows[0].state, "detached",
            "a render whose clip was deleted is not an up-to-date render"
        );
        assert!(
            rows[0].detail.contains("media-1"),
            "the sentence must name the clip a person has to put back: {}",
            rows[0].detail
        );
    }

    /// A caller that cannot see the project must not be told every clip is gone.
    #[test]
    fn a_bridge_that_cannot_look_does_not_claim_a_clip_is_missing() {
        let digest =
            or_core::CompositionLink::digest_of(b"original", or_core::CompositionRender::DEFAULT);
        let (_root, project) =
            project_with_ledger("cannot-look", "original", &ledger_recording(&digest));
        let rows = compositions_for(&project).expect("the row");
        assert_eq!(
            rows[0].state, "current",
            "not being able to check the media is not the same answer as having checked"
        );
    }

    /// The bridge METHOD itself, on a real host: a ledger naming a media item the
    /// project does not hold must come back detached.
    ///
    /// The two lanes above call `compositions_against` directly, which is what a
    /// sabotage taught this round: making `list_compositions` pass `None` — so the whole
    /// feature was unreachable — left both of them GREEN, because neither touches the
    /// line that decides. This one does. The project here holds NO media, which is the
    /// same question as a deleted clip asked with a shorter fixture: if the method passes
    /// a real set, the link is detached; if it passes `None`, the link reads current.
    #[cfg(any(unix, windows))]
    #[test]
    fn the_bridge_method_asks_the_project_about_its_media() {
        use crate::api::project::ProjectHostHandle;
        use crate::preview::PreviewRuntime;
        use or_core::ProjectFileSession;
        use or_ipc::LiveProjectHost;
        use std::sync::Arc;

        let root = std::env::temp_dir().join(format!(
            "or-composition-bridge-media-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("a scratch folder");
        let project_path = root.join("project.orproj");
        std::fs::write(root.join("scene.json"), b"original").expect("the source");
        let digest =
            or_core::CompositionLink::digest_of(b"original", or_core::CompositionRender::DEFAULT);
        std::fs::write(
            root.join("compositions.json"),
            format!(
                r#"{{"format":"opencut-reinforced-compositions","schema_version":1,"links":[{{
                    "id":"link-1","source_kind":"scene","source":"scene.json",
                    "media_id":"11111111-1111-4111-8111-111111111111",
                    "output":"render.mkv",
                    "render":{{"frame_rate_numerator":30,"frame_rate_denominator":1,"width":1920,"height":1080}},
                    "digest":"{digest}"}}]}}"#
            ),
        )
        .expect("the ledger");
        let handle = ProjectHostHandle {
            host: LiveProjectHost::in_process_with_runtimes(
                ProjectFileSession::create_new(&project_path, "Media").expect("a new project"),
                None,
                None,
                None,
            ),
            project_path: project_path.clone(),
            media_artifact_service: None,
            transcription_service: None,
            preview_runtime: Arc::new(PreviewRuntime::new()),
            #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
            web_surface: std::sync::Mutex::new(crate::api::web_surface::WebSurfaceSlot::stopped()),
        };
        let rows = handle.list_compositions().expect("the row");
        assert_eq!(
            rows[0].state, "detached",
            "the method must ask the project about its media, not trust the ledger: \
             a build that passes `None` here reports a deleted clip as an up-to-date render"
        );
        assert!(
            rows[0]
                .detail
                .contains("11111111-1111-4111-8111-111111111111"),
            "and it must name the clip: {}",
            rows[0].detail
        );
        drop(handle);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn deleting_the_source_reports_missing_and_says_why() {
        let digest =
            or_core::CompositionLink::digest_of(b"original", or_core::CompositionRender::DEFAULT);
        let (root, project) =
            project_with_ledger("missing", "original", &ledger_recording(&digest));
        std::fs::remove_file(root.join("scene.json")).expect("the delete");
        let rows = compositions_for(&project).expect("the row");
        assert_eq!(rows[0].state, "missing");
        // The detail is the sentence a person acts on: a row reading only "missing"
        // sends them looking for a render that is not the problem.
        assert!(
            !rows[0].detail.is_empty(),
            "a missing source must say why it could not be read"
        );
    }
    /// A row says how many files beside the source its render reads, and the second
    /// answer says which of them moved.
    ///
    /// Two questions, two answers: the COUNT is on the row because a panel draws it
    /// without touching the filesystem, and the LIST is a separate call because reading
    /// every dependency of every link to draw a row would stat the whole folder on each
    /// refresh.
    #[test]
    fn a_scene_row_counts_its_images_and_names_the_one_that_moved() {
        let guard = or_scratch::Scratch::new("deps");
        let root = guard.path();
        // A dependency lives beside the SOURCE, which is where the renderer reads it.
        std::fs::create_dir_all(root.join("scenes/images")).expect("the scene folder");
        std::fs::write(root.join("scenes/title.json"), b"scene").expect("the scene");
        std::fs::write(root.join("scenes/images/logo.png"), b"one").expect("the image");

        let dependency = or_core::CompositionDependency::new(
            "images/logo.png".to_owned(),
            or_core::CompositionDependency::digest_of(b"one"),
        );
        let digest = or_core::CompositionLink::digest_of_inputs(
            b"scene",
            or_core::CompositionRender::DEFAULT,
            std::slice::from_ref(&dependency),
        );
        let link = or_core::CompositionLink::new(
            "link-1".to_owned(),
            or_core::CompositionSourceKind::Scene,
            "scenes/title.json".to_owned(),
            "media-1".to_owned(),
            "clip-1".to_owned(),
            or_core::CompositionRender::DEFAULT,
            digest,
        )
        .with_dependencies(vec![dependency]);
        let mut ledger = or_core::CompositionLedger::empty();
        ledger.record(link).expect("record");
        let ledger_path = root.join("compositions.json");
        or_core::save_ledger(&ledger_path, &ledger).expect("the ledger");
        let project = root.join("project.orproj");
        std::fs::write(&project, b"{}").expect("a placeholder project file");

        let rows = compositions_for(&project).expect("the row");
        assert_eq!(
            rows[0].dependencies, 1,
            "the row says the render reads one file beside its source"
        );
        assert_eq!(rows[0].state, "current", "an untouched image is current");

        let named = compositions_dependencies(&project, "link-1").expect("the files");
        assert_eq!(named.len(), 1);
        assert_eq!(named[0].path, "images/logo.png");
        assert!(!named[0].changed && !named[0].missing);

        std::fs::write(root.join("scenes/images/logo.png"), b"two").expect("the edit");
        let rows = compositions_for(&project).expect("the row");
        assert_eq!(
            rows[0].state, "stale",
            "an edited image makes the render stale"
        );
        assert_eq!(
            rows[0].detail, "images/logo.png changed since this was rendered",
            "and the row names the file, so a person does not have to ask twice"
        );
        let named = compositions_dependencies(&project, "link-1").expect("the files");
        assert!(named[0].changed, "the second answer says WHICH file moved");
        assert!(!named[0].missing);
    }

    /// An id that no longer exists answers an empty list, not an error.
    ///
    /// A link removed between the panel's read and the click is a row that has gone,
    /// which is a normal race rather than a failure; a caller that had to tell "no id"
    /// from "no dependencies" would need a second call to find out.
    #[test]
    fn an_unknown_link_has_no_dependencies_rather_than_an_error() {
        let digest =
            or_core::CompositionLink::digest_of(b"original", or_core::CompositionRender::DEFAULT);
        let (_root, project) =
            project_with_ledger("unknown-id", "original", &ledger_recording(&digest));
        let rows = compositions_dependencies(&project, "link-that-went").expect("an empty list");
        assert!(rows.is_empty(), "expected no rows, got {rows:?}");
    }
}

#[cfg(test)]
mod export_profile_choice_tests {
    use super::{export_profile_for_extension, export_profile_for_wire};
    use or_core::ExportProfile;

    /// A named profile wins over the extension, because a sequence writes a
    /// folder and a folder carries no extension to read.
    #[test]
    fn a_sequence_is_named_rather_than_inferred() {
        assert_eq!(
            export_profile_for_wire("png"),
            Some(ExportProfile::PngSequence)
        );
        assert_eq!(
            export_profile_for_wire("png_sequence"),
            Some(ExportProfile::PngSequence)
        );
        // A folder called `episode-frames` has no extension at all.
        assert_eq!(
            std::path::Path::new("episode-frames").extension(),
            None,
            "the fixture must be the case that needs a named profile"
        );
        assert_eq!(export_profile_for_extension("frames"), None);
    }

    /// The wire names are the ones the CLI accepts. Two spellings of one profile
    /// is how a caller comes to believe a format it asked for was refused.
    #[test]
    fn every_profile_has_a_name_and_every_name_resolves() {
        for profile in [
            ExportProfile::Mp4H264Aac,
            ExportProfile::WebmVp9Opus,
            ExportProfile::MatroskaFfv1PcmS16le,
            ExportProfile::WavPcmS16le,
            ExportProfile::PngSequence,
        ] {
            let resolved = export_profile_for_wire(profile.extension());
            assert_eq!(
                resolved,
                Some(profile),
                "the extension must resolve back to its own profile: .{}",
                profile.extension()
            );
            assert_eq!(
                export_profile_for_extension(profile.extension()),
                Some(profile)
            );
        }
        assert_eq!(export_profile_for_wire("prores"), None);
        assert_eq!(export_profile_for_wire("  "), None);
    }

    /// A sequence writes a directory, which is the property the destination
    /// check branches on. Asserting it here means a profile added later without
    /// that property fails loudly instead of writing frames into a file.
    #[test]
    fn only_the_sequence_writes_a_directory() {
        for profile in [
            ExportProfile::Mp4H264Aac,
            ExportProfile::WebmVp9Opus,
            ExportProfile::MatroskaFfv1PcmS16le,
            ExportProfile::WavPcmS16le,
        ] {
            assert!(
                !profile.writes_directory(),
                "{} writes one file",
                profile.extension()
            );
        }
        assert!(ExportProfile::PngSequence.writes_directory());
    }
}

#[cfg(test)]
mod export_destination_reach_tests {
    use super::ProjectHostHandle;
    use super::tests::{TestHostDirectory, handle_without_artifact_service};

    /// A sequence export submitted through the real entry point reaches the
    /// writer instead of being refused for having no extension.
    ///
    /// The refusal this lane exists for is `INVALID_EXPORT_PROFILE`: the entry
    /// point used to derive the profile from the destination's extension, and a
    /// folder called `episode-frames` has none, so the profile a GUI cannot
    /// reach was exactly the one whose destination is a directory. The test
    /// handler answers `UNUSED_TEST_HANDLER`, which is only reachable once the
    /// profile and the destination checks have both passed.
    #[test]
    fn a_named_sequence_profile_reaches_the_writer_through_a_folder_destination() {
        let directory = TestHostDirectory::new();
        let handle = handle_without_artifact_service(&directory);
        let summary = handle.summary().expect("the test host's summary");
        let folder = directory.root().join("episode-frames");
        let response = handle.start_export(
            summary.project_id.to_string(),
            summary.project_instance_id.to_string(),
            summary.revision,
            folder.to_string_lossy().into_owned(),
            None,
            None,
            None,
            None,
            Some("png_sequence".to_owned()),
            None,
            None,
        );
        assert_eq!(
            response.error_code, "UNUSED_TEST_HANDLER",
            "a named sequence must get past the profile and destination checks: {}",
            response.message
        );
        let _: ProjectHostHandle = handle;
    }

    /// A file destination with the sequence profile is refused, and the refusal
    /// says which of the two is wrong.
    #[test]
    fn a_sequence_aimed_at_an_existing_file_is_refused_before_the_writer() {
        let directory = TestHostDirectory::new();
        let handle = handle_without_artifact_service(&directory);
        let summary = handle.summary().expect("the test host's summary");
        let file = directory.root().join("already-a-file");
        std::fs::write(&file, b"not a folder").expect("write");
        let response = handle.start_export(
            summary.project_id.to_string(),
            summary.project_instance_id.to_string(),
            summary.revision,
            file.to_string_lossy().into_owned(),
            None,
            None,
            None,
            None,
            Some("png".to_owned()),
            None,
            None,
        );
        assert_eq!(
            response.error_code, "EXPORT_DESTINATION_NOT_WRITABLE",
            "a sequence needs a folder, and a file must say so: {}",
            response.message
        );
        assert!(
            response.message.contains("writes a folder"),
            "the refusal must explain what the destination has to be: {}",
            response.message
        );
    }

    /// A profile this build does not know is refused rather than falling back to
    /// the extension, which would report success for a file nobody wanted.
    #[test]
    fn an_unknown_profile_name_is_refused_instead_of_guessed() {
        let directory = TestHostDirectory::new();
        let handle = handle_without_artifact_service(&directory);
        let summary = handle.summary().expect("the test host's summary");
        let destination = directory.root().join("clip.mp4");
        let response = handle.start_export(
            summary.project_id.to_string(),
            summary.project_instance_id.to_string(),
            summary.revision,
            destination.to_string_lossy().into_owned(),
            None,
            None,
            None,
            None,
            Some("prores".to_owned()),
            None,
            None,
        );
        assert_eq!(response.error_code, "INVALID_EXPORT_PROFILE");
        assert!(
            response.message.contains("png"),
            "the refusal must name the profiles this build has: {}",
            response.message
        );
    }
}
/// One query against a host handle, by whichever owner holds it.
///
/// `SharedProjectHost` is what the embedded surface holds and `LiveProjectHost`
/// is what the window holds; both speak the same application contract, so the
/// answer is one function rather than two that could disagree.
pub(crate) fn query_host(
    host: &or_ipc::SharedProjectHost,
    request: QueryEnvelope,
) -> Result<QueryResult, ProjectBridgeError> {
    match host.application(ApplicationRequest::Query(request)) {
        Ok(ApplicationResponse::Query(result)) => Ok(result),
        Ok(ApplicationResponse::Error(error)) => Err(operation_bridge_error(error)),
        Ok(_) => Err(unexpected_response_error()),
        Err(error) => Err(host_error(error)),
    }
}

/// One command against a host handle, answered as the window's action result.
///
/// A tracking walk writes through this door so a tracked clip is a normal edit:
/// it dirties the project, it bumps the revision, and the same undo reverses it.
pub(crate) fn dispatch_command_host(
    host: &or_ipc::SharedProjectHost,
    envelope: CommandEnvelope,
) -> ProjectActionResult {
    match host.application(ApplicationRequest::Command(envelope)) {
        Ok(ApplicationResponse::Command(_) | ApplicationResponse::Transaction(_)) => {
            ProjectActionResult {
                succeeded: true,
                error_code: String::new(),
                message: String::new(),
                view: None,
            }
        }
        Ok(ApplicationResponse::Error(error)) => action_operation_error(error),
        Ok(_) => ProjectActionResult {
            succeeded: false,
            error_code: "UNEXPECTED_RESPONSE".to_owned(),
            message: "The project host returned an unexpected response.".to_owned(),
            view: None,
        },
        Err(error) => action_error(host_error(error)),
    }
}
