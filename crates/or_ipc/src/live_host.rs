use crate::{IpcProtocolError, LocalIpcServer};
use or_core::{
    ApplicationRequest, ApplicationResponse, ExportRequest, ExportResponse,
    MotionMaterializeRequest, MotionMaterializeResponse, ProjectFileSession,
    ProjectFileSessionError, ProjectId, ProjectInstanceId, ProjectRevision, ProjectSession,
    QueryEnvelope, QueryResult, TranscriptionRequest, TranscriptionResponse,
};

/// The stable identity of one live project session, cheap to copy so a long
/// operation can run without holding the host lock.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProjectSessionIdentity {
    pub project_id: ProjectId,
    pub project_instance_id: ProjectInstanceId,
}

impl ProjectSessionIdentity {
    pub fn from_session(session: &ProjectSession) -> Self {
        Self {
            project_id: session.project_id(),
            project_instance_id: session.project_instance_id(),
        }
    }
}

/// Runtime extension for application operations that need desktop media services.
pub trait ExportRequestHandler: Send + Sync {
    /// Renders one export request.
    ///
    /// The project's path travels with the request because an export resolves
    /// things stored beside the project — its lookup tables, for one — and a
    /// `ProjectSession` is state, not a location.
    fn handle_export_request(
        &self,
        session: &ProjectSession,
        project_path: Option<&Path>,
        request: ExportRequest,
    ) -> ExportResponse;
}

/// Runtime extension for turning a MotionScene into a video file.
///
/// Only the application runtime links the FFmpeg encoder, so the CLI and agents
/// ask the host to materialise instead of linking a second encoder.
pub trait MotionMaterializeHandler: Send + Sync {
    fn handle_motion_materialize_request(
        &self,
        identity: ProjectSessionIdentity,
        request: MotionMaterializeRequest,
    ) -> MotionMaterializeResponse;
}

/// Runtime extension for local transcription jobs.
///
/// The handler starts, polls and cancels a background job owned by the
/// application runtime. It returns immediately; the caller polls `Status` until
/// the job is terminal and then asks for the proposal. The host holds the
/// project lock only for the duration of one request, never for the model run.
pub trait TranscriptionRequestHandler: Send + Sync {
    fn handle_transcription_request(
        &self,
        session: &ProjectSession,
        request: TranscriptionRequest,
    ) -> TranscriptionResponse;
}
use std::{
    error::Error,
    fmt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, mpsc},
};

/// An ordered invalidation emitted by the single live Rust project session.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectHostEvent {
    pub sequence: u64,
    pub kind: ProjectHostEventKind,
    pub project_id: String,
    pub project_instance_id: String,
    pub project_revision: u64,
    pub dirty: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectHostEventKind {
    ProjectChanged,
    ProjectSaved,
    SessionClosing,
}

/// Failures from direct access to a live project host.
#[derive(Debug)]
pub enum LiveProjectHostError {
    Ipc(IpcProtocolError),
    Session(ProjectFileSessionError),
    Operation(or_core::OperationError),
    UnexpectedResponse,
    LockPoisoned,
    SessionClosing,
    UnsavedChanges,
}

impl fmt::Display for LiveProjectHostError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ipc(error) => fmt::Display::fmt(error, formatter),
            Self::Session(error) => fmt::Display::fmt(error, formatter),
            Self::Operation(error) => fmt::Display::fmt(error, formatter),
            Self::UnexpectedResponse => {
                formatter.write_str("project host returned an unexpected response")
            }
            Self::LockPoisoned => formatter.write_str("project host state is unavailable"),
            Self::SessionClosing => formatter.write_str("project host is closing"),
            Self::UnsavedChanges => formatter.write_str("project has unsaved changes"),
        }
    }
}

impl Error for LiveProjectHostError {}

impl From<IpcProtocolError> for LiveProjectHostError {
    fn from(error: IpcProtocolError) -> Self {
        Self::Ipc(error)
    }
}

impl From<ProjectFileSessionError> for LiveProjectHostError {
    fn from(error: ProjectFileSessionError) -> Self {
        Self::Session(error)
    }
}

/// One Rust-owned project session shared by in-process access and local IPC.
///
/// Clones are two surfaces of the SAME host: they share the project state, the
/// event stream and the one IPC listener. The listener is boxed so that closing
/// the project from either surface stops IPC for both, while dropping an
/// ordinary handle clone does not silently take the endpoint away from the
/// surface that is still editing.
#[derive(Clone)]
pub struct LiveProjectHost {
    shared: Arc<Mutex<LiveProjectHostState>>,
    server: Arc<Mutex<Option<LocalIpcServer>>>,
}

impl LiveProjectHost {
    /// Starts authenticated local IPC around the exact session passed to the host.
    pub fn start(
        session: ProjectFileSession,
        descriptor_path: Option<&Path>,
    ) -> Result<Self, LiveProjectHostError> {
        Self::start_with_runtimes(session, descriptor_path, None, None, None)
    }

    /// Starts IPC with one shared export handler for direct and remote requests.
    pub fn start_with_export_handler(
        session: ProjectFileSession,
        descriptor_path: Option<&Path>,
        handler: Arc<dyn ExportRequestHandler>,
    ) -> Result<Self, LiveProjectHostError> {
        Self::start_with_runtimes(session, descriptor_path, Some(handler), None, None)
    }

    /// Starts IPC with the export and motion-materialisation runtimes attached.
    pub fn start_with_handlers(
        session: ProjectFileSession,
        descriptor_path: Option<&Path>,
        export_handler: Option<Arc<dyn ExportRequestHandler>>,
        motion_handler: Option<Arc<dyn MotionMaterializeHandler>>,
    ) -> Result<Self, LiveProjectHostError> {
        Self::start_with_runtimes(
            session,
            descriptor_path,
            export_handler,
            motion_handler,
            None,
        )
    }

    /// Starts IPC with every runtime the application process owns attached.
    pub fn start_with_runtimes(
        session: ProjectFileSession,
        descriptor_path: Option<&Path>,
        export_handler: Option<Arc<dyn ExportRequestHandler>>,
        motion_handler: Option<Arc<dyn MotionMaterializeHandler>>,
        transcription_handler: Option<Arc<dyn TranscriptionRequestHandler>>,
    ) -> Result<Self, LiveProjectHostError> {
        let host = Self::in_process_with_runtimes(
            session,
            export_handler,
            motion_handler,
            transcription_handler,
        );
        *host
            .server
            .lock()
            .map_err(|_| LiveProjectHostError::LockPoisoned)? = Some(LocalIpcServer::start_shared(
            Arc::clone(&host.shared),
            descriptor_path,
        )?);
        Ok(host)
    }

    /// Creates the same Rust-owned host without starting a local IPC server.
    pub fn in_process_with_export_handler(
        session: ProjectFileSession,
        handler: Arc<dyn ExportRequestHandler>,
    ) -> Self {
        Self::in_process_with_runtimes(session, Some(handler), None, None)
    }

    /// Creates the same host without IPC, with every runtime attached.
    pub fn in_process_with_runtimes(
        session: ProjectFileSession,
        export_handler: Option<Arc<dyn ExportRequestHandler>>,
        motion_handler: Option<Arc<dyn MotionMaterializeHandler>>,
        transcription_handler: Option<Arc<dyn TranscriptionRequestHandler>>,
    ) -> Self {
        Self {
            shared: shared_host_state(
                session,
                export_handler,
                motion_handler,
                transcription_handler,
            ),
            server: Arc::new(Mutex::new(None)),
        }
    }

    pub fn describe(&self) -> Result<QueryResult, LiveProjectHostError> {
        let mut state = self.lock_open()?;
        let session = &mut state.session;
        let request = ApplicationRequest::Query(QueryEnvelope {
            query_id: "project.summary".to_owned(),
            schema_version: 1,
            project_id: session.session().project_id(),
            project_instance_id: session.session().project_instance_id(),
            arguments: serde_json::json!({}),
        });
        match session.handle_application_request(request) {
            ApplicationResponse::Query(result) => Ok(result),
            ApplicationResponse::Error(error) => Err(LiveProjectHostError::Operation(error)),
            _ => Err(LiveProjectHostError::UnexpectedResponse),
        }
    }

    pub fn handle_application_request(
        &self,
        request: ApplicationRequest,
    ) -> Result<ApplicationResponse, LiveProjectHostError> {
        // Motion materialisation renders a complete scene. It needs only the
        // session identity, so release the host lock before the render starts;
        // otherwise preview, queries and clicks wait for the whole scene.
        let request = match request {
            ApplicationRequest::MotionMaterialize(request) => {
                let (handler, identity) = {
                    let state = self.lock_open()?;
                    (state.motion_handler(), state.project_identity())
                };
                let response = match handler {
                    Some(handler) => handler.handle_motion_materialize_request(identity, request),
                    None => MotionMaterializeResponse::failure(
                        "MOTION_RUNTIME_UNAVAILABLE",
                        "the project host has no motion materialisation runtime",
                    ),
                };
                return Ok(ApplicationResponse::MotionMaterialize(response));
            }
            request => request,
        };
        let mut state = self.lock_open()?;
        let before = state.session.session().project_revision();
        let response = state.handle_application_request(request);
        let after = state.session.session().project_revision();
        if after != before {
            state.publish(ProjectHostEventKind::ProjectChanged);
        }
        Ok(response)
    }

    pub fn save(&self) -> Result<ProjectRevision, LiveProjectHostError> {
        let mut state = self.lock_open()?;
        state.session.save()?;
        let revision = state.session.session().project_revision();
        state.publish(ProjectHostEventKind::ProjectSaved);
        Ok(revision)
    }

    /// Explicitly resolves a `PROJECT_FILE_CHANGED` conflict (never automatic).
    pub fn resolve_save(
        &self,
        take_live: bool,
    ) -> Result<or_core::ResolvedSave, LiveProjectHostError> {
        let mut state = self.lock_open()?;
        let resolved = if take_live {
            state.session.resolve_save_take_live()?
        } else {
            state.session.resolve_save_take_disk()?
        };
        state.publish(ProjectHostEventKind::ProjectSaved);
        Ok(resolved)
    }

    /// Periodically checkpoints dirty state to the recovery sidecar.
    pub fn autosave_checkpoint(&self) -> Result<bool, LiveProjectHostError> {
        self.lock_open()?
            .session
            .autosave_checkpoint()
            .map_err(Into::into)
    }

    /// The render snapshot of the project as it stands in this session.
    ///
    /// A delivered file carries `<output>.snapshot.json`, and the question a
    /// re-delivery asks is "has this project moved on since" — which needs the same
    /// digest the delivery wrote. Read from the SESSION rather than the file, because
    /// the file is the last save: an edit made a minute ago would compare as
    /// unchanged, and "unchanged" is the answer that ships the old picture again.
    pub fn render_snapshot(&self) -> Result<or_core::RenderSnapshot, LiveProjectHostError> {
        Ok(or_core::RenderSnapshot::of(
            self.lock_open()?.session.session().project(),
        ))
    }

    pub fn is_dirty(&self) -> Result<bool, LiveProjectHostError> {
        Ok(self.lock_open()?.session.is_dirty())
    }

    /// The file this host's session was opened from.
    ///
    /// A caller that stores something beside the project — the LUT folder, for
    /// one — needs the same path the session reads, not a guess from the
    /// descriptor.
    pub fn project_path(&self) -> Option<PathBuf> {
        self.lock_open()
            .ok()
            .map(|state| state.session.project_path().to_path_buf())
    }

    pub fn descriptor_path(&self) -> Option<PathBuf> {
        self.server.lock().ok().and_then(|server| {
            server
                .as_ref()
                .map(|server| server.descriptor_path().to_path_buf())
        })
    }

    pub fn subscribe_events(
        &self,
    ) -> Result<mpsc::Receiver<ProjectHostEvent>, LiveProjectHostError> {
        let mut state = self.lock_open()?;
        let (sender, receiver) = mpsc::channel();
        state.subscribers.push(sender);
        Ok(receiver)
    }

    /// Stops IPC and releases this host only after the caller permits any dirty discard.
    pub fn shutdown(&self, discard_unsaved: bool) -> Result<(), LiveProjectHostError> {
        self.shutdown_with_recovery_policy(discard_unsaved, false)
    }

    /// Stops IPC, optionally removing only this session's matching recovery snapshot.
    pub fn shutdown_with_recovery_policy(
        &self,
        discard_unsaved: bool,
        discard_recovery_checkpoint: bool,
    ) -> Result<(), LiveProjectHostError> {
        {
            let mut state = self
                .shared
                .lock()
                .map_err(|_| LiveProjectHostError::LockPoisoned)?;
            if state.session.is_dirty() && !discard_unsaved {
                return Err(LiveProjectHostError::UnsavedChanges);
            }
            if state.session.is_dirty() && discard_recovery_checkpoint {
                state.session.discard_unsaved_recovery_checkpoint()?;
            }
            if !state.closing {
                state.closing = true;
                state.publish(ProjectHostEventKind::SessionClosing);
            }
        }
        if let Ok(mut server) = self.server.lock() {
            server.take();
        }
        Ok(())
    }

    fn lock_open(&self) -> Result<MutexGuard<'_, LiveProjectHostState>, LiveProjectHostError> {
        let state = self
            .shared
            .lock()
            .map_err(|_| LiveProjectHostError::LockPoisoned)?;
        if state.closing {
            return Err(LiveProjectHostError::SessionClosing);
        }
        Ok(state)
    }
}

pub(crate) struct LiveProjectHostState {
    pub(crate) session: ProjectFileSession,
    export_handler: Option<Arc<dyn ExportRequestHandler>>,
    motion_handler: Option<Arc<dyn MotionMaterializeHandler>>,
    transcription_handler: Option<Arc<dyn TranscriptionRequestHandler>>,
    pub(crate) closing: bool,
    sequence: u64,
    subscribers: Vec<mpsc::Sender<ProjectHostEvent>>,
}

impl LiveProjectHostState {
    pub(crate) fn motion_handler(&self) -> Option<Arc<dyn MotionMaterializeHandler>> {
        self.motion_handler.clone()
    }

    pub(crate) fn project_identity(&self) -> ProjectSessionIdentity {
        ProjectSessionIdentity::from_session(self.session.session())
    }

    pub(crate) fn handle_application_request(
        &mut self,
        request: ApplicationRequest,
    ) -> ApplicationResponse {
        match request {
            ApplicationRequest::Export(export_request) => {
                if let Some(handler) = &self.export_handler {
                    ApplicationResponse::Export(handler.handle_export_request(
                        self.session.session(),
                        Some(self.session.project_path()),
                        export_request,
                    ))
                } else {
                    ApplicationResponse::Export(ExportResponse::failure(
                        "EXPORT_RUNTIME_UNAVAILABLE",
                        "the project host has no export runtime",
                    ))
                }
            }
            ApplicationRequest::Transcription(transcription_request) => {
                if let Some(handler) = &self.transcription_handler {
                    ApplicationResponse::Transcription(handler.handle_transcription_request(
                        self.session.session(),
                        transcription_request,
                    ))
                } else {
                    ApplicationResponse::Transcription(TranscriptionResponse::Failure(
                        or_core::TranscriptionFailure::new(
                            "TRANSCRIPTION_RUNTIME_UNAVAILABLE",
                            "the project host has no transcription runtime",
                        ),
                    ))
                }
            }
            ApplicationRequest::MotionMaterialize(motion_request) => {
                if let Some(handler) = &self.motion_handler {
                    ApplicationResponse::MotionMaterialize(
                        handler.handle_motion_materialize_request(
                            self.project_identity(),
                            motion_request,
                        ),
                    )
                } else {
                    ApplicationResponse::MotionMaterialize(MotionMaterializeResponse::failure(
                        "MOTION_RUNTIME_UNAVAILABLE",
                        "the project host has no motion materialisation runtime",
                    ))
                }
            }
            request => self.session.handle_application_request(request),
        }
    }

    pub(crate) fn publish(&mut self, kind: ProjectHostEventKind) {
        let Some(sequence) = self.sequence.checked_add(1) else {
            return;
        };
        self.sequence = sequence;
        let session = &self.session;
        let summary = session.session();
        let event = ProjectHostEvent {
            sequence,
            kind,
            project_id: summary.project_id().to_string(),
            project_instance_id: summary.project_instance_id().to_string(),
            project_revision: summary.project_revision().value(),
            dirty: session.is_dirty(),
        };
        self.subscribers
            .retain(|subscriber| subscriber.send(event.clone()).is_ok());
    }
}

pub(crate) fn shared_host_state(
    session: ProjectFileSession,
    export_handler: Option<Arc<dyn ExportRequestHandler>>,
    motion_handler: Option<Arc<dyn MotionMaterializeHandler>>,
    transcription_handler: Option<Arc<dyn TranscriptionRequestHandler>>,
) -> Arc<Mutex<LiveProjectHostState>> {
    Arc::new(Mutex::new(LiveProjectHostState {
        session,
        export_handler,
        motion_handler,
        transcription_handler,
        closing: false,
        sequence: 0,
        subscribers: Vec::new(),
    }))
}

/// A live project session that more than one surface can hold.
///
/// `LiveProjectHost` is owned: it takes a session, serves it to one caller and
/// shuts the session down on `Drop`. A second surface that needs the same
/// session — the desktop window and an embedded web server, for one — cannot
/// clone that type, and must not open a second `ProjectFileSession`: two sessions
/// over one file are two revisions, and the second edit would be judged against a
/// base that stopped being true. This type is the shared form of the same state:
/// one `Arc`, every caller a client of it.
///
/// The handle deliberately exposes the two shapes the owners already speak:
/// the application contract (`ApplicationRequest`/`ApplicationResponse`) for
/// edits and queries, and the session verbs (`save`, `checkpoint`, `is_dirty`)
/// that are not application operations.
#[derive(Clone)]
pub struct SharedProjectHost {
    shared: Arc<Mutex<LiveProjectHostState>>,
}

impl LiveProjectHost {
    /// Hands the same session to a second surface without starting local IPC.
    ///
    /// `self` keeps its own reference, so dropping either side leaves the other
    /// serving. Shutdown stays with the owner of the `LiveProjectHost`.
    pub fn shared_handle(&self) -> SharedProjectHost {
        SharedProjectHost {
            shared: Arc::clone(&self.shared),
        }
    }
}

impl SharedProjectHost {
    /// Serves one application request through the same validated path as IPC.
    pub fn application(
        &self,
        request: ApplicationRequest,
    ) -> Result<ApplicationResponse, LiveProjectHostError> {
        let mut state = self.lock_open()?;
        let before = state.session.session().project_revision();
        let response = state.handle_application_request(request);
        let after = state.session.session().project_revision();
        if after != before {
            state.publish(ProjectHostEventKind::ProjectChanged);
        }
        Ok(response)
    }

    /// The live document as OpenTimelineIO, from a surface that holds only the
    /// shared handle.
    ///
    /// Same walk and same answer as [`LiveProjectHost::export_otio`]; the two
    /// exist because a browser surface owns no IPC server.
    pub fn export_otio(&self) -> Result<or_core::OtioExport, LiveProjectHostError> {
        let state = self.lock_open()?;
        Ok(or_core::export_otio(state.session.session().project()))
    }

    /// A host-shaped borrow of the same session, for an API that takes an owning
    /// host.
    ///
    /// `PreviewRuntime` takes `&LiveProjectHost` because it borrows the session for
    /// the length of one render. A second surface — the embedded web server's frame
    /// relay — runs on its own thread and needs that same borrow without opening a
    /// second session. This is that borrow: same `Arc`, no IPC server, and dropping
    /// it closes nothing.
    pub fn borrowed_host(&self) -> LiveProjectHost {
        LiveProjectHost {
            shared: Arc::clone(&self.shared),
            server: Arc::new(Mutex::new(None)),
        }
    }

    /// Ends the session for every surface sharing it.
    ///
    /// The same two checks as `LiveProjectHost::shutdown_with_recovery_policy`
    /// (`crates/or_ipc/src/live_host.rs:338`) minus the IPC server, which a shared handle does
    /// not own: a dirty project is refused rather than silently dropped, a permitted discard also
    /// removes this session's recovery snapshot, and every surface is told once
    /// (`ProjectHostEventKind::SessionClosing`) so none of them reports the end back as something
    /// that happened TO the project.
    ///
    /// A second close answers `SessionClosing`, because `lock_open` refuses a state that is
    /// already closing — so a page and a window cannot both close the same session twice.
    pub fn close_shared(
        &self,
        discard_unsaved: bool,
        discard_recovery_checkpoint: bool,
    ) -> Result<(), LiveProjectHostError> {
        let mut state = self.lock_open()?;
        if state.session.is_dirty() && !discard_unsaved {
            return Err(LiveProjectHostError::UnsavedChanges);
        }
        if state.session.is_dirty() && discard_recovery_checkpoint {
            state.session.discard_unsaved_recovery_checkpoint()?;
        }
        state.closing = true;
        state.publish(ProjectHostEventKind::SessionClosing);
        Ok(())
    }

    /// Where the open project lives on this host, when the session has a file.
    ///
    /// The embedded browser surface carries it in `/api/session`: the page is a view
    /// of a project the window opened, and a tab strip with no path would have to
    /// invent a label for a file it can name exactly.
    pub fn project_path(&self) -> Option<std::path::PathBuf> {
        let state = self.shared.lock().ok()?;
        Some(state.session.project_path().to_path_buf())
    }

    /// The project summary every surface opens with.
    pub fn describe(&self) -> Result<QueryResult, LiveProjectHostError> {
        let mut state = self.lock_open()?;
        let session = &mut state.session;
        let request = ApplicationRequest::Query(QueryEnvelope {
            query_id: "project.summary".to_owned(),
            schema_version: 1,
            project_id: session.session().project_id(),
            project_instance_id: session.session().project_instance_id(),
            arguments: serde_json::json!({}),
        });
        match session.handle_application_request(request) {
            ApplicationResponse::Query(result) => Ok(result),
            ApplicationResponse::Error(error) => Err(LiveProjectHostError::Operation(error)),
            _ => Err(LiveProjectHostError::UnexpectedResponse),
        }
    }

    /// Writes the live document to its project file.
    pub fn save(&self) -> Result<ProjectRevision, LiveProjectHostError> {
        let mut state = self.lock_open()?;
        state.session.save()?;
        let revision = state.session.session().project_revision();
        state.publish(ProjectHostEventKind::ProjectSaved);
        Ok(revision)
    }

    /// Explicitly resolves a `PROJECT_FILE_CHANGED` conflict (never automatic).
    pub fn resolve_save(
        &self,
        take_live: bool,
    ) -> Result<or_core::ResolvedSave, LiveProjectHostError> {
        let mut state = self.lock_open()?;
        let resolved = if take_live {
            state.session.resolve_save_take_live()?
        } else {
            state.session.resolve_save_take_disk()?
        };
        state.publish(ProjectHostEventKind::ProjectSaved);
        Ok(resolved)
    }

    /// Writes a recovery checkpoint when the document is dirty.
    pub fn autosave_checkpoint(&self) -> Result<bool, LiveProjectHostError> {
        self.lock_open()?
            .session
            .autosave_checkpoint()
            .map_err(Into::into)
    }

    /// Whether the live document differs from the file on disk.
    pub fn is_dirty(&self) -> Result<bool, LiveProjectHostError> {
        Ok(self.lock_open()?.session.is_dirty())
    }

    /// The evidence stream: one ordered event per revision or save.
    pub fn subscribe_events(
        &self,
    ) -> Result<mpsc::Receiver<ProjectHostEvent>, LiveProjectHostError> {
        let mut state = self.lock_open()?;
        let (sender, receiver) = mpsc::channel();
        state.subscribers.push(sender);
        Ok(receiver)
    }

    /// A host-shaped borrow of this session, for an API that takes an owning host.
    ///
    /// `PreviewRuntime` takes `&LiveProjectHost` because it borrows the session for
    /// the length of one render. A second surface — the embedded web server's frame
    /// relay — runs on its own thread and needs that same borrow without owning a
    /// second session. This is that borrow: same `Arc`, no IPC server, and dropping
    /// it closes nothing.
    /// The session identity a frame request is validated against.
    pub fn identity(&self) -> Result<ProjectSessionIdentity, LiveProjectHostError> {
        Ok(self.lock_open()?.project_identity())
    }

    fn lock_open(&self) -> Result<MutexGuard<'_, LiveProjectHostState>, LiveProjectHostError> {
        let state = self
            .shared
            .lock()
            .map_err(|_| LiveProjectHostError::LockPoisoned)?;
        if state.closing {
            return Err(LiveProjectHostError::SessionClosing);
        }
        Ok(state)
    }
}
