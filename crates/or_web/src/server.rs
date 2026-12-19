//! The listening socket, the route table and the connection loop.

use std::fmt;
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use or_core::{
    ApplicationRequest, ApplicationResponse, MediaSourceRef, QueryEnvelope, QueryResult,
    RecoveryApplyOutcome, RecoveryConflictReason, RecoveryInspection, apply_project_recovery,
    discard_project_recovery, inspect_project_recovery,
};
use or_ipc::{ProjectHostEventKind, SharedProjectHost};
use std::str::FromStr;

use crate::assistant::AssistantService;
use crate::http::{
    ByteRange, READ_TIMEOUT, RangeError, Request, RequestError, Response, WRITE_CHUNK,
    content_type_for, copy_body_to, parse_range, read_body, read_head, write_response,
};

/// How the server is reached.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WebServerConfig {
    /// The interface to bind. `0.0.0.0` reaches the host's LAN and VPN addresses;
    /// `127.0.0.1` is host-only.
    pub host: String,
    /// The port to bind. `0` asks the operating system for a free one.
    pub port: u16,
    /// The directory a Flutter web build was staged into, when there is one.
    ///
    /// Set, the page at `/` is that build — the same editor the desktop window runs,
    /// talking to this process over `/api`. Unset, the server answers the small
    /// page it has always embedded, so an install that predates a staged bundle
    /// still has a working surface rather than a 404.
    pub bundle: Option<std::path::PathBuf>,
}

impl Default for WebServerConfig {
    fn default() -> Self {
        // The product default: a person turns the surface on and opens it from
        // the machine next to them. Binding loopback by default would make the
        // feature look broken on the one network it exists for.
        Self {
            host: "0.0.0.0".to_owned(),
            port: 8737,
            bundle: None,
        }
    }
}

/// Failures from starting, stopping or addressing the server.
#[derive(Debug)]
pub enum WebServerError {
    /// The address could not be parsed.
    InvalidAddress(String),
    /// The port is already in use, or the host refuses the bind.
    Bind(std::io::Error),
}

impl WebServerError {
    /// The stable code a caller switches on.
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidAddress(_) => "WEB_INVALID_ADDRESS",
            Self::Bind(_) => "WEB_BIND_FAILED",
        }
    }
}

impl fmt::Display for WebServerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidAddress(address) => {
                write!(formatter, "{address} is not an address this host can bind")
            }
            Self::Bind(error) => write!(formatter, "could not bind the web server: {error}"),
        }
    }
}

impl std::error::Error for WebServerError {}

/// Every door a live project opens to the browser, captured together.
///
/// A server can outlive one project: the page is allowed to create, open,
/// save and close projects on this host, so a request cannot assume the host it
/// was started with is still the one in front. Each request takes this snapshot
/// and uses it for the whole request, so an edit can never read a project from
/// one session and write it into another.
#[derive(Clone)]
pub struct WebProjectSurface {
    pub host: SharedProjectHost,
    pub frames: Option<Arc<dyn PreviewFrameHandler>>,
    pub imports: Option<Arc<dyn MediaImportHandler>>,
    pub artifacts: Option<Arc<dyn MediaArtifactHandler>>,
    pub transitions: Option<Arc<dyn PreviewTransitionHandler>>,
    pub tracking: Option<Arc<dyn PreviewTrackingHandler>>,
    pub transcription: Option<Arc<dyn WebTranscriptionControl>>,
    /// Project-wide file and composition actions that are not application queries.
    pub actions: Option<Arc<dyn WebProjectActions>>,
    /// The local IPC endpoint of the SAME host, when it serves one.
    ///
    /// The assistant's MCP server attaches through this endpoint. It is not a
    /// second project: the endpoint fronts the session this surface already
    /// owns, so an agent edit observes the same revision as a browser edit.
    pub descriptor_path: Option<PathBuf>,
}

/// The live project an assistant session should edit, named for the host that
/// owns it. `None` from [`WebProjectHosting::assistant_target`] means the
/// socket is at Home: the assistant can still chat, but it has no project
/// tools until a project opens.
#[derive(Clone, Debug, Default)]
pub struct AssistantTarget {
    pub descriptor_path: Option<PathBuf>,
    pub project_path: Option<PathBuf>,
    pub project_name: String,
}

/// The speech-model catalog and its download lifecycle, owned by the app crate.
///
/// Start/status/proposal/cancel already travel through the application
/// contract. The catalog is not an application request: selecting a model and
/// finishing a download write the user's model folder, not the project. A page
/// therefore needs this narrow door to the same service the window's picker
/// uses, and nothing here may make its own copy of the catalog.
pub trait WebTranscriptionControl: Send + Sync {
    fn model(&self) -> serde_json::Value;
    fn models(&self) -> Vec<serde_json::Value>;
    fn select(&self, model_id: &str) -> Result<serde_json::Value, FrameError>;
    fn remove(&self, model_id: &str) -> Result<serde_json::Value, FrameError>;
    fn begin_download(&self, model_id: &str) -> Result<serde_json::Value, FrameError>;
    fn finish_download(&self, download_id: &str) -> Result<serde_json::Value, FrameError>;
    fn cancel_download(&self, download_id: &str) -> Result<(), FrameError>;
    fn proposal(&self, job_id: &str) -> Result<Option<serde_json::Value>, FrameError>;
    fn clear_proposal(&self, job_id: &str) -> Result<(), FrameError>;
}

/// The project-wide actions that are file operations or host services rather
/// than application queries: cleaning a source file, relinking a moved one.
///
/// `or_web` owns the HTTP shape; the application crate owns the real operations.
/// The default methods make a surface that has no such work fail honestly rather
/// than pretending the action succeeded.
pub trait WebProjectActions: Send + Sync {
    fn clean_audio(
        &self,
        source: &str,
        destination: Option<&str>,
        noise_floor_db: Option<i32>,
        reduction_db: u32,
    ) -> Result<serde_json::Value, FrameError> {
        let _ = (source, destination, noise_floor_db, reduction_db);
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot clean audio files".to_owned(),
        })
    }

    fn relink_media(
        &self,
        project_id: &str,
        project_instance_id: &str,
        expected_revision: u64,
        media_id: &str,
        source: &str,
        asset_id: Option<&str>,
    ) -> Result<serde_json::Value, FrameError> {
        let _ = (
            project_id,
            project_instance_id,
            expected_revision,
            media_id,
            source,
            asset_id,
        );
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot relink media".to_owned(),
        })
    }

    /// Which bundled catalogue entry the bytes at [path] are, if any. The answer
    /// is the same catalogue rule the desktop applies; no browser file access is
    /// needed because this side holds the filesystem.
    fn catalogue_lookup(&self, path: &str) -> Result<serde_json::Value, FrameError> {
        let _ = path;
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot look up catalogue assets".to_owned(),
        })
    }

    /// Reads a caption file from the host's disk and returns the same import
    /// preview the desktop dialog shows before anything is added to the project.
    fn preview_timeline_captions(&self, path: &str) -> Result<serde_json::Value, FrameError> {
        let _ = path;
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot read caption files".to_owned(),
        })
    }

    /// Writes the project's captions into an SRT or WebVTT file on the host.
    fn export_timeline_captions(
        &self,
        project_id: &str,
        project_instance_id: &str,
        expected_revision: u64,
        path: &str,
        format: &str,
    ) -> Result<serde_json::Value, FrameError> {
        let _ = (
            project_id,
            project_instance_id,
            expected_revision,
            path,
            format,
        );
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot export caption files".to_owned(),
        })
    }

    /// Reads the snapshot sidecar beside a delivered file and compares it to the
    /// currently open project. `null` means there was no readable receipt.
    fn delivery_receipt(&self, destination: &str) -> Result<serde_json::Value, FrameError> {
        let _ = destination;
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot read delivery receipts".to_owned(),
        })
    }

    /// Relinks every missing media source to one of the files the user picked.
    fn relink_missing_media(
        &self,
        project_id: &str,
        project_instance_id: &str,
        expected_revision: u64,
        candidates: &[String],
    ) -> Result<serde_json::Value, FrameError> {
        let _ = (
            project_id,
            project_instance_id,
            expected_revision,
            candidates,
        );
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot relink missing media".to_owned(),
        })
    }

    /// Lists the files under a directory the user named, for matching against
    /// missing media sources. The page cannot walk the host filesystem itself.
    fn list_folder_paths(&self, folder: &str) -> Result<serde_json::Value, FrameError> {
        let _ = folder;
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot list host folders".to_owned(),
        })
    }

    /// Renders one bundled sound into the host's library folder and imports it
    /// into the open project. The page cannot write that file itself.
    fn import_catalogue_asset(
        &self,
        project_id: &str,
        project_instance_id: &str,
        expected_revision: u64,
        asset_id: &str,
    ) -> Result<serde_json::Value, FrameError> {
        let _ = (project_id, project_instance_id, expected_revision, asset_id);
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot import catalogue assets".to_owned(),
        })
    }

    /// Turns a code source into an illustration video on the host.
    #[allow(clippy::too_many_arguments)]
    fn materialize_illustration(
        &self,
        source_path: &str,
        destination_path: &str,
        frame_rate_numerator: u32,
        frame_rate_denominator: u32,
        width: u32,
        height: u32,
        title: &str,
    ) -> Result<serde_json::Value, FrameError> {
        let _ = (
            source_path,
            destination_path,
            frame_rate_numerator,
            frame_rate_denominator,
            width,
            height,
            title,
        );
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot build illustration videos".to_owned(),
        })
    }

    /// The composition links in the open project, with their staleness computed.
    fn list_compositions(&self) -> Result<serde_json::Value, FrameError> {
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot list compositions".to_owned(),
        })
    }

    /// A cheap fingerprint of the composition ledger and its dependencies.
    fn composition_fingerprint(&self) -> Result<serde_json::Value, FrameError> {
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot fingerprint compositions".to_owned(),
        })
    }

    /// The files one composition render reads, and which of them moved.
    fn composition_dependencies(&self, id: &str) -> Result<serde_json::Value, FrameError> {
        let _ = id;
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot inspect composition dependencies".to_owned(),
        })
    }

    /// Stores the user's auto-refresh choice for one composition link.
    fn set_composition_auto_refresh(
        &self,
        id: &str,
        watching: bool,
    ) -> Result<serde_json::Value, FrameError> {
        let _ = (id, watching);
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot change composition auto-refresh".to_owned(),
        })
    }

    /// Starts a composition render on the host.
    fn render_composition(
        &self,
        project_id: &str,
        project_instance_id: &str,
        id: &str,
    ) -> Result<serde_json::Value, FrameError> {
        let _ = (project_id, project_instance_id, id);
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot render compositions".to_owned(),
        })
    }

    /// Reports one composition render job.
    fn composition_render_status(
        &self,
        project_id: &str,
        project_instance_id: &str,
        job_id: &str,
    ) -> Result<serde_json::Value, FrameError> {
        let _ = (project_id, project_instance_id, job_id);
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot report composition renders".to_owned(),
        })
    }

    /// Stops one composition render between frames.
    fn cancel_composition_render(
        &self,
        project_id: &str,
        project_instance_id: &str,
        job_id: &str,
    ) -> Result<serde_json::Value, FrameError> {
        let _ = (project_id, project_instance_id, job_id);
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot cancel composition renders".to_owned(),
        })
    }

    /// Imports an OpenTimelineIO file from the host's disk.
    fn import_otio(&self, path: &str) -> Result<serde_json::Value, FrameError> {
        let _ = path;
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot import timelines".to_owned(),
        })
    }

    /// Writes a generated glTF scene beside the project and starts the Three.js
    /// companion on it, or runs an existing model file.
    fn render_three_d(
        &self,
        gltf: Option<&str>,
        model_path: Option<&str>,
    ) -> Result<serde_json::Value, FrameError> {
        let _ = (gltf, model_path);
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot render 3D scenes".to_owned(),
        })
    }

    /// The latest state of the host's 3D renderer run for one tool.
    fn three_d_status(&self, tool: &str) -> Result<serde_json::Value, FrameError> {
        let _ = tool;
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot report 3D renders".to_owned(),
        })
    }

    /// Runs one MotionScene library operation on the host: the page cannot
    /// read the bundled library folder, rasterise a preview or write a
    /// materialised video through the browser's own filesystem.
    fn scene3d_preview(
        &self,
        scene_json: &str,
        time_ms: u64,
        width: u32,
        height: u32,
    ) -> Result<serde_json::Value, FrameError> {
        let _ = (scene_json, time_ms, width, height);
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot render native 3D scenes".to_owned(),
        })
    }

    fn scene3d_add(
        &self,
        project_id: &str,
        project_instance_id: &str,
        expected_revision: u64,
        scene_json: &str,
    ) -> Result<serde_json::Value, FrameError> {
        let _ = (
            project_id,
            project_instance_id,
            expected_revision,
            scene_json,
        );
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot add 3D scenes".to_owned(),
        })
    }

    fn scene3d_update(
        &self,
        project_id: &str,
        project_instance_id: &str,
        expected_revision: u64,
        media_id: &str,
        scene_json: &str,
    ) -> Result<serde_json::Value, FrameError> {
        let _ = (
            project_id,
            project_instance_id,
            expected_revision,
            media_id,
            scene_json,
        );
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot update 3D scenes".to_owned(),
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn detect_beats(
        &self,
        project_id: &str,
        project_instance_id: &str,
        expected_revision: u64,
        media_id: &str,
        detector: &str,
        sensitivity: f64,
        min_confidence: f64,
        add_markers: bool,
        offset_numerator: i64,
        offset_denominator: u32,
    ) -> Result<serde_json::Value, FrameError> {
        let _ = (
            project_id,
            project_instance_id,
            expected_revision,
            media_id,
            detector,
            sensitivity,
            min_confidence,
            add_markers,
            offset_numerator,
            offset_denominator,
        );
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot detect beats".to_owned(),
        })
    }

    fn motion_call(
        &self,
        operation: &str,
        request: &serde_json::Value,
    ) -> Result<serde_json::Value, FrameError> {
        let _ = (operation, request);
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot run motion operations".to_owned(),
        })
    }
}

/// The project lifecycle behind the page.
///
/// `or_web` owns the socket and the HTTP shapes; the application crate owns the
/// real project handles, their runtimes and their files. This trait is the one
/// seam between them: the server asks for the current surface and for the
/// lifecycle verbs, and never constructs a second project model.
pub trait WebProjectHosting: Send + Sync {
    /// The project every project-scoped request should use, or `None` when the
    /// surface is at Home and no project is open.
    fn surface(&self) -> Option<WebProjectSurface>;

    /// The surface of one project the browser has open.
    ///
    /// A command envelope names its project; a workspace can hold several, so
    /// the request has to reach the host that project belongs to. The default
    /// keeps a single-project host working.
    fn surface_for(&self, project_id: &str) -> Option<WebProjectSurface> {
        let _ = project_id;
        self.surface()
    }

    /// Brings one open project to the front.
    fn activate(&self, project_id: &str) -> Result<(), FrameError> {
        let _ = project_id;
        Err(FrameError {
            code: "WEB_PROJECT_ACTIVATE_UNSUPPORTED".to_owned(),
            message: "this surface does not keep more than one project open".to_owned(),
        })
    }

    /// Closes one project by id, or the active one when the id is empty.
    fn close_project_id(
        &self,
        project_id: Option<&str>,
        discard_unsaved: bool,
        discard_recovery_checkpoint: bool,
    ) -> Result<(), FrameError> {
        let _ = project_id;
        self.close_project(discard_unsaved, discard_recovery_checkpoint)
    }

    /// The projects the browser has open, in tab order.
    fn tabs(&self) -> Vec<serde_json::Value> {
        self.list_projects()
    }

    /// Creates a project file and makes it the active project.
    fn create_project(&self, path: &str, name: &str) -> Result<(), FrameError> {
        let _ = (path, name);
        Err(FrameError {
            code: "WEB_PROJECT_CREATE_UNSUPPORTED".to_owned(),
            message: "this surface cannot create projects".to_owned(),
        })
    }

    /// Opens an existing project file and makes it the active project.
    fn open_project(&self, path: &str) -> Result<(), FrameError> {
        let _ = path;
        Err(FrameError {
            code: "WEB_PROJECT_OPEN_UNSUPPORTED".to_owned(),
            message: "this surface cannot open projects".to_owned(),
        })
    }

    /// Saves the active project under another path while keeping it active.
    ///
    /// The caller then opens the copy as its next project. Keeping this step
    /// separate means a failed open does not erase the fact that a complete
    /// copy was written.
    fn save_as(&self, path: &str) -> Result<(), FrameError> {
        let _ = path;
        Err(FrameError {
            code: "WEB_PROJECT_SAVE_AS_UNSUPPORTED".to_owned(),
            message: "this surface cannot save a project copy".to_owned(),
        })
    }

    /// Closes the active project. A dirty project is refused unless the caller
    /// permits losing the edits, exactly like the desktop's own close.
    fn close_project(
        &self,
        discard_unsaved: bool,
        discard_recovery_checkpoint: bool,
    ) -> Result<(), FrameError> {
        let Some(surface) = self.surface() else {
            return Ok(());
        };
        surface
            .host
            .close_shared(discard_unsaved, discard_recovery_checkpoint)
            .map_err(|error| FrameError {
                code: match error {
                    or_ipc::LiveProjectHostError::UnsavedChanges => {
                        "WEB_UNSAVED_CHANGES".to_owned()
                    }
                    or_ipc::LiveProjectHostError::SessionClosing => {
                        "WEB_SESSION_CLOSING".to_owned()
                    }
                    or_ipc::LiveProjectHostError::LockPoisoned => {
                        "WEB_STATE_UNAVAILABLE".to_owned()
                    }
                    _ => "WEB_PROJECT_CLOSE_FAILED".to_owned(),
                },
                message: error.to_string(),
            })
    }

    /// Projects the host can offer to a browser, when it keeps a list.
    fn list_projects(&self) -> Vec<serde_json::Value> {
        Vec::new()
    }

    /// The live project an assistant session should attach to through MCP.
    fn assistant_target(&self) -> Option<AssistantTarget> {
        None
    }
}

/// One fixed project, for the older start entry points and for tests.
struct FixedProjectHosting {
    surface: WebProjectSurface,
}

impl WebProjectHosting for FixedProjectHosting {
    fn surface(&self) -> Option<WebProjectSurface> {
        Some(self.surface.clone())
    }
}

/// What the surface is doing, for the app's own status row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WebServerStatus {
    pub running: bool,
    /// The address actually bound, which differs from the config when the port
    /// asked for was `0`.
    pub address: Option<String>,
    /// Connections served since it started.
    pub connections: u64,
}

/// One preview frame, as the browser asks for it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FrameRequest {
    /// The timeline time as an exact rational.
    pub numerator: i64,
    pub denominator: i64,
    /// The widest the frame may be, so a phone does not receive a 4K PNG.
    pub max_width: u32,
}

/// Why a frame could not be produced.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrameError {
    pub code: String,
    pub message: String,
}

/// What a host can do with a media source the page names.
///
/// The page cannot open a host folder, and the port speaks HTTP rather than the
/// application contract, so an import needs one door back into the window's own
/// importer — the probe, the catalogue asset and the revision-checked `media.add`
/// stay in the application crate. This trait is that door, and deliberately
/// nothing more: it has no queue, no progress and no second import pipeline.
pub trait MediaImportHandler: Send + Sync {
    /// Imports a file that already lives on this host.
    fn import(&self, source: &str) -> Result<MediaImportOutcome, FrameError>;
    /// Chooses where an uploaded file is written, creating what it needs.
    ///
    /// The route streams the body into this path before asking [`Self::import`],
    /// so a large clip is never held in memory. The path must be inside the
    /// project's own storage: an upload that landed in `/tmp` would leave the
    /// project pointing at a file nobody can find.
    fn upload_destination(&self, name: &str) -> Result<PathBuf, FrameError>;
}

/// What an import said. The host's own error code and sentence are kept: the
/// window shows `MEDIA_PROBE_FAILED` and a `moov atom not found` hint, and the
/// page must show the same two strings rather than a generic failure.
#[derive(Clone, Debug, PartialEq)]
pub struct MediaImportOutcome {
    pub succeeded: bool,
    pub error_code: String,
    pub message: String,
}

/// Asks the window's own cache for the pictures a timeline draws from.
///
/// A page has no decoder worth the name and no business knowing where the
/// window's cache lives, so thumbnails and waveforms stay on the host: this
/// trait is the door to the cache the window already owns, and nothing more.
/// The request blocks until the artefact is finished (or the host gives up), so
/// an answer of `ready` is one whose bytes can be read immediately.
pub trait MediaArtifactHandler: Send + Sync {
    /// Asks for one artefact and reports where it ended up.
    fn request(&self, media_id: &str, kind: &str) -> MediaArtifactOutcome;
    /// The bytes of a finished artefact, or `None` when the cache has no such key.
    fn read(&self, kind: &str, cache_key: &str) -> Result<Option<MediaArtifact>, FrameError>;
}

/// One finished thumbnail or waveform, with the type it is drawn as.
pub struct MediaArtifact {
    pub bytes: Vec<u8>,
    pub mime_type: String,
}

/// What a request said, in the words the window's own preview model reads.
///
/// The state strings are the wire spellings the page's model already parses
/// (`ready`, `queued`, `running`, `not_applicable`); a failure is a code and a
/// sentence rather than a state nobody can act on.
#[derive(Clone, Debug, PartialEq)]
pub struct MediaArtifactOutcome {
    pub state: String,
    pub cache_key: Option<String>,
    pub error_code: Option<String>,
    pub message: Option<String>,
}

impl MediaArtifactOutcome {
    /// The artefact is on disk and can be read with this key.
    pub fn ready(cache_key: impl Into<String>) -> Self {
        Self {
            state: "ready".to_owned(),
            cache_key: Some(cache_key.into()),
            error_code: None,
            message: None,
        }
    }

    /// The host could not make the artefact, and says why.
    pub fn failed(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            state: "failed".to_owned(),
            cache_key: None,
            error_code: Some(code.into()),
            message: Some(message.into()),
        }
    }

    /// The medium has nothing to draw (an audio file has no picture).
    pub fn not_applicable() -> Self {
        Self {
            state: "not_applicable".to_owned(),
            cache_key: None,
            error_code: None,
            message: None,
        }
    }
}

/// Turns a timeline time into a PNG of the picture at that time.
///
/// Implemented by the application crate, which owns the preview runtime and the
/// PNG encoder. This crate stays free of both, and of the GPU.
/// One delivery target's distance, in the numbers a page needs and nothing more.
///
/// The summary sentence is the ENGINE's (`or_core::correction_summary`), not a second
/// wording produced here: the window and the page must read one sentence about one mix.
#[derive(Clone, Debug, PartialEq)]
pub struct LoudnessCorrectionSnapshot {
    pub target: or_core::LoudnessTarget,
    pub measured_lufs: f32,
    pub distance_lu: f32,
    pub gain_millidecibels: i32,
    pub clamped: bool,
    pub limiter_engaged: bool,
    pub actionable: bool,
    pub summary: String,
}

/// One frame of a transition, drawn over the clip's own picture.
///
/// The window's transition picker draws each join over the footage it will
/// actually cover, and the page must draw the same picture: the renderer and the
/// decoder live in the application crate, so this door is the only way a page
/// can show "how does MY cut arrive" rather than a reference swatch.
///
/// The answer is a PNG because that is what the picker's image buffer reads; a
/// refusal is a `FrameError` with the code the picker already knows.
pub trait PreviewTransitionHandler: Send + Sync {
    fn frame_png(
        &self,
        track_id: &str,
        clip_id: &str,
        kind: &str,
        progress_basis_points: u16,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, FrameError>;
}

/// Measures a clip's motion, and leaves the measurement behind as an edit.
///
/// Stabilising a clip is a decode walk and a timeline command, which only the
/// host can run; the page asks through this door and gets the same report the
/// window gets, so the two surfaces cannot disagree about what was measured.
pub trait PreviewTrackingHandler: Send + Sync {
    fn track(
        &self,
        track_id: &str,
        clip_id: &str,
        stabilise: bool,
        stride_frames: u32,
    ) -> Result<serde_json::Value, FrameError>;
}

pub trait PreviewFrameHandler: Send + Sync {
    /// Renders one frame. Rendering is runtime activity: it must not change the
    /// project revision or write a history entry.
    fn frame_png(&self, request: FrameRequest) -> Result<Vec<u8>, FrameError>;

    /// What the runtime is showing right now, or `None` when it has published nothing.
    ///
    /// Defaulted rather than required: a test harness that only answers frames does not
    /// have a transport, and \`/api/preview/state\` says "not ready" for it instead of
    /// demanding a second implementation from every caller.
    fn state(&self) -> Option<PreviewStateSnapshot> {
        None
    }

    /// Drives the transport, and answers where it now stands.
    ///
    /// Defaulted like [`Self::state`]: a harness that only answers frames has nothing to
    /// play, and its answer is a refusal with a name rather than a second implementation
    /// demanded of every caller.
    fn transport(&self, action: TransportAction) -> Result<PreviewStateSnapshot, FrameError> {
        let _ = action;
        Err(FrameError {
            code: "WEB_TRANSPORT_UNSUPPORTED".to_owned(),
            message: "this host has no transport to drive".to_owned(),
        })
    }

    /// Renders a window of the programme mix as a 16-bit PCM WAV.
    ///
    /// A browser has no decoder for the project's sources and no host audio
    /// device; this is how the page hears the same mix the host and the export
    /// use. The window is exact timeline time, in rational numbers like every
    /// other preview time.
    fn audio_wav(
        &self,
        start_numerator: i64,
        start_denominator: i64,
        duration_numerator: i64,
        duration_denominator: i64,
    ) -> Result<Vec<u8>, FrameError> {
        let _ = (
            start_numerator,
            start_denominator,
            duration_numerator,
            duration_denominator,
        );
        Err(FrameError {
            code: "WEB_AUDIO_UNSUPPORTED".to_owned(),
            message: "this host has no audio mix to send".to_owned(),
        })
    }

    /// Starts playback with the host audio device left silent.
    ///
    /// A browser page plays the mix through [`Self::audio_wav`]; letting the
    /// host also open its speakers would sound the same programme twice.
    fn play_muted(&self) -> Result<PreviewStateSnapshot, FrameError> {
        self.transport(TransportAction::Play)
    }

    /// Clears the peak and loudness meters, and answers where the transport stands.
    ///
    /// Runtime activity like [`Self::transport`]: a reset must not change the project
    /// revision or write a history entry, and the window's own reset (`preview_reset_meters`
    /// on the bridge) is the same call. Defaulted, with a named refusal, for the same reason
    /// the two above are: a harness that only draws frames has no meters.
    fn reset_meters(&self) -> Result<PreviewStateSnapshot, FrameError> {
        Err(FrameError {
            code: "WEB_METERS_UNSUPPORTED".to_owned(),
            message: "this host has no meters to reset".to_owned(),
        })
    }

    /// How far the mix is from a delivery target, and what would land it there.
    ///
    /// A read, like [`Self::state`]: the measurement comes from the runtime that draws
    /// this project and the master's own range comes from the project, so the page is
    /// told the same distance the window would show. `None` when nothing has passed the
    /// loudness gate — a programme with no audible content has no distance to a target,
    /// and "already on target" would be a lie about a mix nobody has heard.
    fn loudness_correction(
        &self,
        target: or_core::LoudnessTarget,
    ) -> Result<Option<LoudnessCorrectionSnapshot>, FrameError> {
        let _ = target;
        Err(FrameError {
            code: "WEB_LOUDNESS_UNSUPPORTED".to_owned(),
            message: "this host has no loudness meter to read".to_owned(),
        })
    }
}

/// One thing the page asked the transport to do.
///
/// The set is the window's own: the six speeds it offers, one step each way, and
/// play/pause/seek. A verb the window does not have is refused rather than approximated,
/// because a page that could do more than the window would be a second product.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TransportAction {
    Play,
    Pause,
    Seek { numerator: i64, denominator: u32 },
    Step { forward: bool },
    SetSpeed { speed: f64 },
}

/// What the transport draws: where the playhead is, whether it is running, and the
/// size of the last picture the runtime published.
///
/// Deliberately smaller than the window's \`ProjectPreviewState\`: the meters, the
/// scopes and the encode-plan numbers are not here, and the page leaves them absent
/// rather than inventing zeroes for them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PreviewStateSnapshot {
    pub position_numerator: i64,
    pub position_denominator: u32,
    pub playing: bool,
    pub width: u32,
    pub height: u32,
    pub generation: u64,
    pub frame_sequence: u64,
    pub carries_sound: bool,
    /// Where the programme's content stops, if it has any.
    ///
    /// The page needs this to tell "there is a picture at the playhead" from "there is
    /// nothing to draw": without it a browser draws its empty-viewer placeholder over a
    /// project that has clips, which is what it did before this field existed.
    pub content_end_numerator: Option<i64>,
    pub content_end_denominator: Option<u32>,
    /// The sequence's frame rate, when the programme has one.
    pub frame_rate_numerator: Option<i64>,
    pub frame_rate_denominator: Option<u32>,
}

/// The running server: a listener thread and the state its routes read.
pub struct WebServer {
    address: SocketAddr,
    stopping: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    connections: Arc<std::sync::atomic::AtomicU64>,
}

impl WebServer {
    /// Binds the address and starts accepting.
    pub fn start(
        host: SharedProjectHost,
        config: &WebServerConfig,
        frames: Option<Arc<dyn PreviewFrameHandler>>,
    ) -> Result<Self, WebServerError> {
        Self::start_with_importer(host, config, frames, None)
    }

    /// Binds the address and starts accepting, with a door back into the
    /// window's importer.
    pub fn start_with_importer(
        host: SharedProjectHost,
        config: &WebServerConfig,
        frames: Option<Arc<dyn PreviewFrameHandler>>,
        imports: Option<Arc<dyn MediaImportHandler>>,
    ) -> Result<Self, WebServerError> {
        Self::start_with_handlers(host, config, frames, imports, None)
    }

    /// Binds the address and starts accepting, with every door the window opens.
    pub fn start_with_handlers(
        host: SharedProjectHost,
        config: &WebServerConfig,
        frames: Option<Arc<dyn PreviewFrameHandler>>,
        imports: Option<Arc<dyn MediaImportHandler>>,
        artifacts: Option<Arc<dyn MediaArtifactHandler>>,
    ) -> Result<Self, WebServerError> {
        Self::start_with_handlers_and_transition(host, config, frames, imports, artifacts, None)
    }

    /// The same start, with the door a transition picker needs.
    pub fn start_with_handlers_and_transition(
        host: SharedProjectHost,
        config: &WebServerConfig,
        frames: Option<Arc<dyn PreviewFrameHandler>>,
        imports: Option<Arc<dyn MediaImportHandler>>,
        artifacts: Option<Arc<dyn MediaArtifactHandler>>,
        transitions: Option<Arc<dyn PreviewTransitionHandler>>,
    ) -> Result<Self, WebServerError> {
        Self::start_with_every_surface(host, config, frames, imports, artifacts, transitions, None)
    }

    /// The same start, with every door this application can open.
    pub fn start_with_every_surface(
        host: SharedProjectHost,
        config: &WebServerConfig,
        frames: Option<Arc<dyn PreviewFrameHandler>>,
        imports: Option<Arc<dyn MediaImportHandler>>,
        artifacts: Option<Arc<dyn MediaArtifactHandler>>,
        transitions: Option<Arc<dyn PreviewTransitionHandler>>,
        tracking: Option<Arc<dyn PreviewTrackingHandler>>,
    ) -> Result<Self, WebServerError> {
        let projects = Arc::new(FixedProjectHosting {
            surface: WebProjectSurface {
                host,
                frames,
                imports,
                artifacts,
                transitions,
                tracking,
                transcription: None,
                actions: None,
                descriptor_path: None,
            },
        });
        Self::start_with_projects(projects, config)
    }

    /// Starts the socket over a host that can change project under it.
    ///
    /// The page's Home is a real state: the socket can outlive the project that
    /// was open when it started, so project-scoped routes answer "no project"
    /// rather than serving the previous one after it closed.
    pub fn start_with_projects(
        projects: Arc<dyn WebProjectHosting>,
        config: &WebServerConfig,
    ) -> Result<Self, WebServerError> {
        let ip: IpAddr = config
            .host
            .parse()
            .map_err(|_| WebServerError::InvalidAddress(config.host.clone()))?;
        let listener =
            TcpListener::bind(SocketAddr::new(ip, config.port)).map_err(WebServerError::Bind)?;
        let address = listener.local_addr().map_err(WebServerError::Bind)?;
        let stopping = Arc::new(AtomicBool::new(false));
        let connections = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let context = Arc::new(Context {
            projects,
            stopping: Arc::clone(&stopping),
            bundle: config.bundle.clone(),
            exports: std::sync::Mutex::new(std::collections::VecDeque::new()),
            assistant: Arc::new(AssistantService::new()),
        });
        let worker_stopping = Arc::clone(&stopping);
        let worker_connections = Arc::clone(&connections);
        let worker = thread::Builder::new()
            .name("or-web-accept".to_owned())
            .spawn(move || {
                for stream in listener.incoming() {
                    if worker_stopping.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(stream) = stream else { continue };
                    worker_connections.fetch_add(1, Ordering::SeqCst);
                    let context = Arc::clone(&context);
                    // One thread per connection: a request holds the project
                    // lock while it runs, so a second connection waits on the
                    // lock rather than on the accept loop.
                    let _ = thread::Builder::new()
                        .name("or-web-connection".to_owned())
                        .spawn(move || serve_connection(stream, &context));
                }
            })
            .map_err(WebServerError::Bind)?;
        Ok(Self {
            address,
            stopping,
            worker: Some(worker),
            connections,
        })
    }

    /// The address a browser should open.
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Depends on nothing that has to be polled: the listener closes on stop.
    pub fn status(&self) -> WebServerStatus {
        WebServerStatus {
            running: !self.stopping.load(Ordering::SeqCst),
            address: Some(self.address.to_string()),
            connections: self.connections.load(Ordering::SeqCst),
        }
    }

    /// Stops accepting and waits for the listener thread.
    pub fn stop(&mut self) {
        self.stopping.store(true, Ordering::SeqCst);
        // A blocking `accept` is released by connecting to ourselves once; the
        // loop then sees the flag on its next iteration and exits.
        if let Ok(probe) = std::net::TcpStream::connect(self.address) {
            drop(probe);
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for WebServer {
    fn drop(&mut self) {
        self.stop();
    }
}

struct Context {
    /// The projects this socket can serve, and the one it serves now.
    projects: Arc<dyn WebProjectHosting>,
    stopping: Arc<AtomicBool>,
    /// The staged web build, when there is one. See [`WebServerConfig::bundle`].
    bundle: Option<PathBuf>,
    /// The files this surface started exporting, newest first.
    ///
    /// The download route answers only a path in this list. An export destination
    /// is a host path, and a route that served any path a page named would hand the
    /// whole disk to whoever reaches the port — the port has no auth by design. A
    /// browser names a destination once, in the request that starts the write, and
    /// can read back only what it asked to be written.
    exports: std::sync::Mutex<std::collections::VecDeque<PathBuf>>,
    /// The host-owned ACP session the browser assistant panel talks to.
    assistant: Arc<AssistantService>,
}

/// What a route answers with.
enum Route {
    /// A finite response.
    Respond(Response),
    /// The event stream, written by the connection thread for as long as it lives.
    Events,
}

fn serve_connection(stream: TcpStream, context: &Arc<Context>) {
    let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
    let _ = stream.set_write_timeout(Some(READ_TIMEOUT));
    let Ok(write_half) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(stream);
    let mut writer = write_half;
    let head = match read_head(&mut reader) {
        Ok(head) => head,
        // A client that opens a socket to say hello and closes it is how `stop`
        // releases the accept loop, and how a probe asks "is this up".
        Err(RequestError::Closed) => return,
        Err(error) => {
            let response = Response::error(400, "WEB_MALFORMED_REQUEST", &error.to_string());
            let _ = write_response(&mut writer, response, true);
            return;
        }
    };
    // Uploads are the bodies whose size is a file rather than a message. They
    // are received here rather than through the 8 MiB JSON body path.
    if head.method == "POST"
        && (head.path == "/api/media/upload" || head.path == "/api/tts/voices/enroll")
    {
        let response = if head.path == "/api/media/upload" {
            upload_media(&head, &mut reader, context)
        } else {
            upload_voice_enrollment(&head, &mut reader)
        };
        let _ = write_response(&mut writer, response, true);
        return;
    }
    let request = match read_body(&mut reader, &head) {
        Ok(body) => head.into_request(body),
        Err(error) => {
            let response = Response::error(400, "WEB_MALFORMED_REQUEST", &error.to_string());
            let _ = write_response(&mut writer, response, true);
            return;
        }
    };
    match route(&request, context) {
        Route::Respond(response) => {
            let _ = write_response(&mut writer, response, true);
        }
        Route::Events => {
            let _ = write_events(&request, context, &mut writer);
        }
    }
}

/// A sensible location for a new project, inside the host's home directory.
fn suggested_project_path(request: &Request) -> Response {
    let name = request.param("name").unwrap_or("Project").trim();
    let safe: String = name
        .chars()
        .map(|character| match character {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            other => other,
        })
        .collect();
    let safe = if safe.trim().is_empty() {
        "Project"
    } else {
        safe.trim()
    };
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let path = home.join("OR Projects").join(safe);
    let path = if path
        .extension()
        .is_some_and(|extension| extension == "orproj")
    {
        path
    } else {
        path.with_extension("orproj")
    };
    Response::json(
        200,
        serde_json::json!({ "path": path.to_string_lossy() })
            .to_string()
            .into_bytes(),
    )
}

fn project_list(context: &Context) -> Response {
    let projects = context.projects.list_projects();
    Response::json(
        200,
        serde_json::json!({ "projects": projects })
            .to_string()
            .into_bytes(),
    )
}

/// Projects a page can open without typing a host path: the ones already open
/// and the host's recent-project list, in that order and without duplicates.
fn project_recent(context: &Context) -> Response {
    let open = context.projects.list_projects();
    let mut rows: Vec<serde_json::Value> = Vec::new();
    let mut seen = std::collections::HashSet::<String>::new();
    for project in &open {
        let Some(path) = project.get("path").and_then(serde_json::Value::as_str) else {
            continue;
        };
        if path.trim().is_empty() || !seen.insert(path.to_owned()) {
            continue;
        }
        rows.push(serde_json::json!({
            "path": path,
            "name": project.get("name").and_then(serde_json::Value::as_str).unwrap_or("Project"),
            "open": true,
        }));
    }
    if let Some(root) = crate::app_support_root() {
        let file = root.join("recent-projects.v1.json");
        if let Ok(text) = std::fs::read_to_string(file) {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
                if let Some(projects) = value.get("projects").and_then(serde_json::Value::as_array)
                {
                    for project in projects {
                        let Some(path) = project.get("path").and_then(serde_json::Value::as_str)
                        else {
                            continue;
                        };
                        if path.trim().is_empty() || !seen.insert(path.to_owned()) {
                            continue;
                        }
                        rows.push(serde_json::json!({
                            "path": path,
                            "name": project.get("name").and_then(serde_json::Value::as_str).unwrap_or("Project"),
                            "open": false,
                        }));
                        if rows.len() >= 16 {
                            break;
                        }
                    }
                }
            }
        }
    }
    Response::json(
        200,
        serde_json::json!({ "projects": rows })
            .to_string()
            .into_bytes(),
    )
}

/// Brings one project the browser has open to the front.
///
/// The project stays live; this only moves the pointer the preview, save and
/// assistant routes follow. A command's own envelope carries its project id, so
/// an edit in a background tab never depends on which tab is in front.
fn activate_project(request: &Request, context: &Context) -> Response {
    let Some(body) = request.json() else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "the body must be {\"project_id\": ...}",
        );
    };
    let project_id = body
        .get("project_instance_id")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .or_else(|| {
            body.get("project_id")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|id| !id.is_empty())
        });
    let Some(project_id) = project_id else {
        return Response::error(400, "WEB_INVALID_BODY", "activating a project needs its id");
    };
    lifecycle_response(context.projects.activate(project_id))
}

fn save_project_as(request: &Request, context: &Context) -> Response {
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must be {\"path\": ...}");
    };
    let path = body
        .get("path")
        .and_then(serde_json::Value::as_str)
        .map(str::trim);
    let Some(path) = path.filter(|value| !value.is_empty()) else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "saving a project copy needs a path",
        );
    };
    lifecycle_response(context.projects.save_as(path))
}

fn create_project(request: &Request, context: &Context) -> Response {
    let Some(body) = request.json() else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "the body must be {\"path\": ..., \"name\": ...}",
        );
    };
    let path = body
        .get("path")
        .and_then(serde_json::Value::as_str)
        .map(str::trim);
    let name = body
        .get("name")
        .and_then(serde_json::Value::as_str)
        .map(str::trim);
    let (Some(path), Some(name)) = (
        path.filter(|value| !value.is_empty()),
        name.filter(|value| !value.is_empty()),
    ) else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "creating a project needs a path and a name",
        );
    };
    lifecycle_response(context.projects.create_project(path, name))
}

fn open_project(request: &Request, context: &Context) -> Response {
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must be {\"path\": ...}");
    };
    let path = body
        .get("path")
        .and_then(serde_json::Value::as_str)
        .map(str::trim);
    let Some(path) = path.filter(|value| !value.is_empty()) else {
        return Response::error(400, "WEB_INVALID_BODY", "opening a project needs a path");
    };
    lifecycle_response(context.projects.open_project(path))
}

/// Recovers the checkpoint that sits beside a project file.
///
/// The live host does not own this question: recovery is read from the file's
/// sidecar, and the same core call serves the window and the CLI. A browser asks
/// through the host it is already served by, so it can make the same decision the
/// window would make before opening a project.
fn inspect_recovery_route(request: &Request, _context: &Context) -> Response {
    let Some(path) = request.param("path").filter(|value| !value.is_empty()) else {
        return Response::error(
            400,
            "WEB_RECOVERY_PATH_REQUIRED",
            "the request names no project path",
        );
    };
    let value = match inspect_project_recovery(std::path::Path::new(path)) {
        Ok(RecoveryInspection::None) => serde_json::json!({
            "status": "none", "project_id": "", "base_revision": 0,
            "recovery_revision": 0, "recovery_name": "",
            "conflict_reason": "", "message": "",
        }),
        Ok(RecoveryInspection::Candidate(candidate)) => {
            let metadata = candidate.metadata();
            serde_json::json!({
                "status": "candidate",
                "project_id": metadata.project_id.to_string(),
                "base_revision": metadata.base_revision.value(),
                "recovery_revision": metadata.recovery_revision.value(),
                "recovery_name": candidate.recovery_project().name(),
                "conflict_reason": "",
                "message": "",
            })
        }
        Ok(RecoveryInspection::Stale(metadata)) => serde_json::json!({
            "status": "stale",
            "project_id": metadata.project_id.to_string(),
            "base_revision": metadata.base_revision.value(),
            "recovery_revision": metadata.recovery_revision.value(),
            "recovery_name": "",
            "conflict_reason": "",
            "message": "A stale recovery checkpoint is present.",
        }),
        Ok(RecoveryInspection::Conflict { metadata, reason }) => serde_json::json!({
            "status": "conflict",
            "project_id": metadata.project_id.to_string(),
            "base_revision": metadata.base_revision.value(),
            "recovery_revision": metadata.recovery_revision.value(),
            "recovery_name": "",
            "conflict_reason": match reason {
                RecoveryConflictReason::Orphaned => "orphaned",
                RecoveryConflictReason::ForeignProject => "foreign_project",
                RecoveryConflictReason::ChangedLineage => "changed_lineage",
            },
            "message": "The recovery checkpoint does not match this project lineage.",
        }),
        Err(error) => serde_json::json!({
            "status": "invalid", "project_id": "", "base_revision": 0,
            "recovery_revision": 0, "recovery_name": "",
            "conflict_reason": "", "message": error.to_string(),
        }),
    };
    Response::json(200, value.to_string().into_bytes())
}

fn recovery_action(request: &Request, _context: &Context, apply: bool) -> Response {
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must be {\"path\": ...}");
    };
    let Some(path) = body
        .get("path")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Response::error(
            400,
            "WEB_RECOVERY_PATH_REQUIRED",
            "the request names no project path",
        );
    };
    let value = if apply {
        match apply_project_recovery(std::path::Path::new(path)) {
            Ok(RecoveryApplyOutcome::AppliedAndCleaned) => serde_json::json!({
                "succeeded": true, "changed": true, "message": "Recovery applied.",
            }),
            Ok(RecoveryApplyOutcome::AppliedCleanupPending { error }) => serde_json::json!({
                "succeeded": true, "changed": true,
                "message": format!("Recovery applied; checkpoint cleanup is pending: {error}"),
            }),
            Err(error) => serde_json::json!({
                "succeeded": false, "changed": false, "message": error.to_string(),
            }),
        }
    } else {
        match discard_project_recovery(std::path::Path::new(path)) {
            Ok(changed) => serde_json::json!({
                "succeeded": true, "changed": changed,
                "message": if changed { "Recovery checkpoint discarded." } else { "No recovery checkpoint was present." },
            }),
            Err(error) => serde_json::json!({
                "succeeded": false, "changed": false, "message": error.to_string(),
            }),
        }
    };
    Response::json(200, value.to_string().into_bytes())
}

fn route(request: &Request, context: &Context) -> Route {
    let path = request.path.as_str();
    if request.method == "GET" {
        match path {
            "/" | "/index.html" if context.bundle.is_none() => {
                return Route::Respond(assets::html());
            }
            "/app.css" if context.bundle.is_none() => return Route::Respond(assets::css()),
            "/app.js" if context.bundle.is_none() => return Route::Respond(assets::js()),
            "/api/health" => {
                let body = serde_json::json!({ "status": "ok" });
                return Route::Respond(Response::json(200, body.to_string().into_bytes()));
            }
            // The facts a window reads about itself. A page is served by that window,
            // so it must read the same ones rather than a copy compiled into the
            // bundle: a browser showing "0.1.30" beside a host running "0.1.32" would
            // be a second answer to one question.
            "/api/app-info" => {
                let info = or_core::app_info();
                let body = serde_json::json!({
                    "name": info.name,
                    "version": info.version,
                    "core_api_version": info.core_api_version,
                    "license": info.license,
                });
                return Route::Respond(Response::json(200, body.to_string().into_bytes()));
            }
            "/api/capabilities" => {
                let capabilities: Vec<serde_json::Value> = or_core::capabilities()
                    .into_iter()
                    .map(|capability| {
                        serde_json::json!({
                            "id": capability.id,
                            "version": capability.version,
                        })
                    })
                    .collect();
                let body = serde_json::json!({ "capabilities": capabilities });
                return Route::Respond(Response::json(200, body.to_string().into_bytes()));
            }
            // The bundled catalogue, which is a fact about this BUILD rather than about
            // the project: the window reads it through the bridge (`search_asset_library`),
            // and a page that could not read it would show an empty library beside a window
            // that shows a full one.
            "/api/assets" => {
                let kind = request.param("kind").unwrap_or_default();
                let search = or_core::AssetSearch {
                    query: request
                        .param("query")
                        .filter(|text| !text.trim().is_empty())
                        .map(str::to_owned),
                    // An unknown kind filters NOTHING rather than everything, the same
                    // answer the bridge gives: a stale spelling in a saved query should
                    // show the library, not an empty one the person cannot explain.
                    kind: or_core::AssetKind::ALL
                        .into_iter()
                        .find(|candidate| candidate.wire_name() == kind.trim()),
                    commercial_only: request
                        .param("commercial_only")
                        .is_some_and(|flag| flag == "1" || flag.eq_ignore_ascii_case("true")),
                };
                let assets: Vec<serde_json::Value> = or_core::search_assets(&search)
                    .into_iter()
                    .map(|entry| {
                        let view = entry.view();
                        serde_json::json!({
                            "id": view.id,
                            "label": view.label,
                            "kind": view.kind.wire_name(),
                            "summary": view.summary,
                            "tags": view.tags,
                            "licence": view.licence,
                            "needs_credit": view.needs_credit,
                            "commercial_use": view.commercial_use,
                            "derivatives": view.derivatives,
                            "share_alike": view.share_alike,
                            "attribution": view.attribution,
                            "origin": view.origin,
                            "author": view.author,
                            "sha256": view.sha256,
                            "bytes": view.bytes,
                            "generated": view.generated,
                        })
                    })
                    .collect();
                let body = serde_json::json!({ "assets": assets });
                return Route::Respond(Response::json(200, body.to_string().into_bytes()));
            }
            // The largest an export of one shape is expected to be.
            //
            // The arithmetic is `or_core::export_size_bound`, which the encoder's own bitrate
            // table feeds: a copy of that table in the page would be wrong the first time one
            // side changed, and this is a read about a BUILD, not about the project.
            "/api/export/size-bound" => {
                return Route::Respond(export_size_bound(request));
            }
            // Which catalogue assets this project uses, as the lines the catalogue owes
            // for them. The rule lives in `or_core::credit_lines` and the bridge answers
            // the same question for the window, so a licence cannot be read one way in a
            // window and another way in the page that window serves.
            "/api/credits" => return Route::Respond(credits(context)),
            "/api/projects" => return Route::Respond(project_list(context)),
            "/api/projects/recent" => return Route::Respond(project_recent(context)),
            "/api/projects/suggested-path" => {
                return Route::Respond(suggested_project_path(request));
            }
            "/api/recovery" => return Route::Respond(inspect_recovery_route(request, context)),
            "/api/session" => return Route::Respond(describe(context)),
            "/api/tts/voices" => return Route::Respond(crate::tts::voices()),
            "/api/tts/engines" => return Route::Respond(crate::tts::local_engines()),
            "/api/transcription/model" => return Route::Respond(transcription_model(context)),
            "/api/transcription/models" => return Route::Respond(transcription_models(context)),
            "/api/events" => return Route::Events,
            "/api/assistant/status" => {
                let target = context.projects.assistant_target();
                return Route::Respond(json_response(context.assistant.status(target.as_ref())));
            }
            "/api/assistant/events" => {
                let after = request
                    .param("after")
                    .and_then(|value| value.parse::<u64>().ok())
                    .unwrap_or(0);
                let session_id = request
                    .param("session_id")
                    .filter(|value| !value.trim().is_empty());
                return Route::Respond(json_response(context.assistant.events(after, session_id)));
            }
            "/api/assistant/sessions" => {
                return Route::Respond(json_response(context.assistant.sessions()));
            }
            "/api/media" => return Route::Respond(media_page(request, context)),
            "/api/media/artifact" => return Route::Respond(read_media_artifact(request, context)),
            _ => {}
        }
        if let Some(media_id) = path
            .strip_prefix("/api/media/")
            .and_then(|rest| rest.strip_suffix("/stream"))
        {
            return Route::Respond(stream_media(media_id, request, context));
        }
        if path == "/api/export/download" {
            return Route::Respond(export_download(request, context));
        }
        if path == "/api/preview/frame" {
            return Route::Respond(preview_frame(request, context));
        }
        if path == "/api/preview/audio" {
            return Route::Respond(preview_audio(request, context));
        }
        if path == "/api/3d/status" {
            return Route::Respond(three_d_status_action(request, context));
        }
        if path == "/api/preview/transition" {
            return Route::Respond(preview_transition(request, context));
        }
        if path == "/api/preview/track" {
            return Route::Respond(preview_track(request, context));
        }
        if path == "/api/preview/state" {
            return Route::Respond(preview_state(context));
        }
        if path == "/api/preview/loudness" {
            return Route::Respond(preview_loudness(request, context));
        }
        if let Some(root) = &context.bundle
            && let Some(response) = static_file(root, path)
        {
            return Route::Respond(response);
        }
        return Route::Respond(Response::error(
            404,
            "WEB_NOT_FOUND",
            "no route answers that path",
        ));
    }
    if request.method == "POST" {
        return match path {
            "/api/assistant/connect" => Route::Respond(assistant_connect(request, context)),
            "/api/assistant/workspace" => Route::Respond(assistant_workspace(request, context)),
            "/api/assistant/prompt" => Route::Respond(assistant_prompt(request, context)),
            "/api/assistant/new-session" => Route::Respond(assistant_new_session(context)),
            "/api/assistant/sessions/select" => {
                Route::Respond(assistant_select_session(request, context))
            }
            "/api/assistant/sessions/rename" => {
                Route::Respond(assistant_rename_session(request, context))
            }
            "/api/assistant/sessions/delete" => {
                Route::Respond(assistant_delete_session(request, context))
            }
            "/api/assistant/cancel" => Route::Respond(assistant_cancel(request, context)),
            "/api/assistant/permission" => Route::Respond(assistant_permission(request, context)),
            "/api/assistant/config" => Route::Respond(assistant_config(request, context)),
            "/api/assistant/disconnect" => {
                Route::Respond(json_response(context.assistant.disconnect()))
            }
            "/api/assistant/close-session" => {
                Route::Respond(assistant_close_session(request, context))
            }
            "/api/query" => Route::Respond(application(request, context)),
            "/api/command" => Route::Respond(application(request, context)),
            "/api/preview/transport" => Route::Respond(preview_transport(request, context)),
            "/api/preview/meters" => Route::Respond(preview_meters(context)),
            "/api/projects/create" => Route::Respond(create_project(request, context)),
            "/api/projects/save-as" => Route::Respond(save_project_as(request, context)),
            "/api/projects/open" => Route::Respond(open_project(request, context)),
            "/api/projects/activate" => Route::Respond(activate_project(request, context)),
            "/api/recovery/apply" => Route::Respond(recovery_action(request, context, true)),
            "/api/recovery/discard" => Route::Respond(recovery_action(request, context, false)),
            "/api/save" => Route::Respond(save(context)),
            "/api/close" => Route::Respond(close_session(request, context)),
            "/api/checkpoint" => Route::Respond(checkpoint(context)),
            "/api/tts/synthesize" => Route::Respond(crate::tts::synthesize(request)),
            "/api/tts/engine/install" => Route::Respond(crate::tts::local_engine_install(request)),
            "/api/tts/engine/start" => Route::Respond(crate::tts::local_engine_start(request)),
            "/api/tts/engine/stop" => Route::Respond(crate::tts::local_engine_stop(request)),
            "/api/transcription/model/select" => {
                Route::Respond(transcription_model_action(request, context, 0))
            }
            "/api/transcription/model/remove" => {
                Route::Respond(transcription_model_action(request, context, 1))
            }
            "/api/transcription/model/download/begin" => {
                Route::Respond(transcription_model_action(request, context, 2))
            }
            "/api/transcription/model/download/finish" => {
                Route::Respond(transcription_model_action(request, context, 3))
            }
            "/api/transcription/model/download/cancel" => {
                Route::Respond(transcription_model_action(request, context, 4))
            }
            "/api/transcription/proposal" => {
                Route::Respond(transcription_proposal_route(request, context))
            }
            "/api/transcription/proposal/clear" => {
                Route::Respond(transcription_clear_proposal_route(request, context))
            }
            "/api/tts/preview" => Route::Respond(crate::tts::preview(request)),
            "/api/media/import" => Route::Respond(import_media(request, context)),
            "/api/media/cleanup" => Route::Respond(clean_audio_action(request, context)),
            "/api/media/relink" => Route::Respond(relink_media_action(request, context)),
            "/api/catalogue/lookup" => Route::Respond(catalogue_lookup_action(request, context)),
            "/api/captions/preview" => {
                Route::Respond(preview_timeline_captions_action(request, context))
            }
            "/api/captions/export" => {
                Route::Respond(export_timeline_captions_action(request, context))
            }
            "/api/export/receipt" => Route::Respond(delivery_receipt_action(request, context)),
            "/api/media/relink-missing" => {
                Route::Respond(relink_missing_media_action(request, context))
            }
            "/api/media/folder" => Route::Respond(list_folder_paths_action(request, context)),
            "/api/library/import-asset" => {
                Route::Respond(import_catalogue_asset_action(request, context))
            }
            "/api/motion/illustration" => {
                Route::Respond(materialize_illustration_action(request, context))
            }
            "/api/motion/call" => Route::Respond(motion_call_action(request, context)),
            "/api/3d/render" => Route::Respond(render_three_d_action(request, context)),
            "/api/3d/scene/preview" => Route::Respond(scene3d_preview_action(request, context)),
            "/api/3d/scene/add" => Route::Respond(scene3d_add_action(request, context)),
            "/api/3d/scene/update" => Route::Respond(scene3d_update_action(request, context)),
            "/api/beats/detect" => Route::Respond(beats_detect_action(request, context)),
            "/api/composition/list" => Route::Respond(composition_list_action(request, context)),
            "/api/composition/fingerprint" => {
                Route::Respond(composition_fingerprint_action(request, context))
            }
            "/api/composition/dependencies" => {
                Route::Respond(composition_dependencies_action(request, context))
            }
            "/api/composition/auto-refresh" => {
                Route::Respond(composition_auto_refresh_action(request, context))
            }
            "/api/composition/render" => {
                Route::Respond(composition_render_action(request, context))
            }
            "/api/composition/status" => {
                Route::Respond(composition_status_action(request, context))
            }
            "/api/composition/cancel" => {
                Route::Respond(composition_cancel_action(request, context))
            }
            "/api/media/artifact" => Route::Respond(request_media_artifact(request, context)),
            "/api/otio/export" => Route::Respond(otio_export(context)),
            "/api/otio/import" => Route::Respond(import_otio_action(request, context)),
            "/api/export/start"
            | "/api/export/status"
            | "/api/export/cancel"
            | "/api/motion/materialize"
            | "/api/transcription/start"
            | "/api/transcription/status"
            | "/api/transcription/cancel" => Route::Respond(application(request, context)),
            _ => Route::Respond(Response::error(
                404,
                "WEB_NOT_FOUND",
                "no route answers that path",
            )),
        };
    }
    Route::Respond(Response::error(
        405,
        "WEB_METHOD_NOT_ALLOWED",
        "that route answers GET and POST only",
    ))
}

/// The live cut as OpenTimelineIO, for a page that downloads it.
///
/// The host owns the conversion; this route only carries the text out. A browser
/// has no folder to write into, so the page saves the answer as a file.
fn otio_export(context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    match surface.host.export_otio() {
        Ok(export) => {
            let body = serde_json::json!({
                "json": export.json,
                "clips": export.clips,
                "gaps": export.gaps,
                "complete": export.is_complete(),
                "skipped": export
                    .skipped
                    .iter()
                    .map(|skipped| serde_json::json!({
                        "track": skipped.track,
                        "content": skipped.content,
                    }))
                    .collect::<Vec<_>>(),
            });
            Response::json(200, body.to_string().into_bytes())
        }
        Err(error) => Response::error(503, "WEB_OTIO_UNAVAILABLE", &error.to_string()),
    }
}

/// Imports one file the page names by its host path.
///
/// The window's importer is the only one there is: this route asks the handler
/// for the outcome and answers the host's own code and sentence, so a page and a
/// window refuse the same file for the same reason.
fn clean_audio_action(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(actions) = &surface.actions else {
        return Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot clean audio files",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "the body must name a source audio path",
        );
    };
    let source = body
        .get("source_path")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|text| !text.is_empty());
    let Some(source) = source else {
        return Response::error(400, "WEB_INVALID_BODY", "audio cleanup needs a source path");
    };
    let destination = body
        .get("destination_path")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|text| !text.is_empty());
    let noise_floor_db = match body.get("noise_floor_db") {
        None | Some(serde_json::Value::Null) => None,
        Some(value) => match value.as_i64().and_then(|number| i32::try_from(number).ok()) {
            Some(number) => Some(number),
            None => {
                return Response::error(
                    400,
                    "WEB_INVALID_BODY",
                    "the noise floor must be an integer",
                );
            }
        },
    };
    let reduction_db = match body.get("reduction_db") {
        None | Some(serde_json::Value::Null) => 12_u32,
        Some(value) => match value.as_u64().and_then(|number| u32::try_from(number).ok()) {
            Some(number) => number,
            None => {
                return Response::error(
                    400,
                    "WEB_INVALID_BODY",
                    "the reduction must be a positive integer",
                );
            }
        },
    };
    match actions.clean_audio(source, destination, noise_floor_db, reduction_db) {
        Ok(value) => Response::json(200, value.to_string().into_bytes()),
        Err(error) => action_error_response(error),
    }
}

fn catalogue_lookup_action(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(actions) = &surface.actions else {
        return Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot look up catalogue assets",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must name a file path");
    };
    let Some(path) = body
        .get("path")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Response::error(400, "WEB_INVALID_BODY", "catalogue lookup needs a path");
    };
    match actions.catalogue_lookup(path) {
        Ok(value) => Response::json(
            200,
            serde_json::json!({ "match": value })
                .to_string()
                .into_bytes(),
        ),
        Err(error) => action_error_response(error),
    }
}

fn preview_timeline_captions_action(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(actions) = &surface.actions else {
        return Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot read caption files",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must name a caption file");
    };
    let Some(path) = body
        .get("path")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Response::error(400, "WEB_INVALID_BODY", "caption preview needs a path");
    };
    match actions.preview_timeline_captions(path) {
        Ok(value) => Response::json(200, value.to_string().into_bytes()),
        Err(error) => action_error_response(error),
    }
}

fn export_timeline_captions_action(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(actions) = &surface.actions else {
        return Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot export caption files",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "the body must name a caption export",
        );
    };
    let text = |key: &str| {
        body.get(key)
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };
    let (Some(project_id), Some(project_instance_id), Some(path), Some(format)) = (
        text("project_id"),
        text("project_instance_id"),
        text("path"),
        text("format"),
    ) else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "a caption export needs a project, path and format",
        );
    };
    let Some(expected_revision) = body
        .get("expected_project_revision")
        .and_then(|value| value.as_u64())
    else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "a caption export needs the expected revision",
        );
    };
    match actions.export_timeline_captions(
        project_id,
        project_instance_id,
        expected_revision,
        path,
        format,
    ) {
        Ok(value) => Response::json(200, value.to_string().into_bytes()),
        Err(error) => action_error_response(error),
    }
}

fn delivery_receipt_action(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(actions) = &surface.actions else {
        return Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot read delivery receipts",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "the body must name a delivered file",
        );
    };
    let Some(destination) = body
        .get("destination")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "a receipt read needs a destination",
        );
    };
    match actions.delivery_receipt(destination) {
        Ok(value) => Response::json(
            200,
            serde_json::json!({ "receipt": value })
                .to_string()
                .into_bytes(),
        ),
        Err(error) => action_error_response(error),
    }
}

fn relink_missing_media_action(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(actions) = &surface.actions else {
        return Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot relink missing media",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "the body must name missing-media candidates",
        );
    };
    let text = |key: &str| {
        body.get(key)
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };
    let (Some(project_id), Some(project_instance_id), Some(raw_candidates)) = (
        text("project_id"),
        text("project_instance_id"),
        body.get("candidates").and_then(|value| value.as_array()),
    ) else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "relinking needs a project and candidate files",
        );
    };
    let mut candidates = Vec::with_capacity(raw_candidates.len());
    for candidate in raw_candidates {
        let Some(candidate) = candidate
            .as_str()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        else {
            return Response::error(
                400,
                "WEB_INVALID_BODY",
                "candidate files must be non-empty paths",
            );
        };
        candidates.push(candidate.to_owned());
    }
    let Some(expected_revision) = body
        .get("expected_project_revision")
        .and_then(|value| value.as_u64())
    else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "relinking needs the expected revision",
        );
    };
    match actions.relink_missing_media(
        project_id,
        project_instance_id,
        expected_revision,
        &candidates,
    ) {
        Ok(value) => Response::json(200, value.to_string().into_bytes()),
        Err(error) => action_error_response(error),
    }
}

fn list_folder_paths_action(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(actions) = &surface.actions else {
        return Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot list host folders",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must name a folder");
    };
    let Some(folder) = body
        .get("path")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Response::error(400, "WEB_INVALID_BODY", "listing a folder needs its path");
    };
    match actions.list_folder_paths(folder) {
        Ok(value) => Response::json(200, value.to_string().into_bytes()),
        Err(error) => action_error_response(error),
    }
}

fn import_catalogue_asset_action(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(actions) = &surface.actions else {
        return Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot import catalogue assets",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "the body must name a catalogue asset",
        );
    };
    let text = |key: &str| {
        body.get(key)
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };
    let (Some(project_id), Some(project_instance_id), Some(asset_id)) = (
        text("project_id"),
        text("project_instance_id"),
        text("asset_id"),
    ) else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "importing a catalogue asset needs a project and asset id",
        );
    };
    let Some(expected_revision) = body
        .get("expected_project_revision")
        .and_then(|value| value.as_u64())
    else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "importing a catalogue asset needs the expected revision",
        );
    };
    match actions.import_catalogue_asset(
        project_id,
        project_instance_id,
        expected_revision,
        asset_id,
    ) {
        Ok(value) => Response::json(200, value.to_string().into_bytes()),
        Err(error) => action_error_response(error),
    }
}

fn render_three_d_action(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(actions) = &surface.actions else {
        return Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot render 3D scenes",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "the body must name a scene file or a model path",
        );
    };
    let gltf = body
        .get("gltf")
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.trim().is_empty());
    let model_path = body
        .get("model_path")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if gltf.is_none() && model_path.is_none() {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "a 3D render needs a generated scene or a model path",
        );
    }
    match actions.render_three_d(gltf, model_path) {
        Ok(value) => Response::json(200, value.to_string().into_bytes()),
        Err(error) => action_error_response(error),
    }
}

fn scene3d_preview_action(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(actions) = &surface.actions else {
        return Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot render native 3D scenes",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "the body must name a scene document",
        );
    };
    let scene = body
        .get("scene")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let time_ms = body
        .get("time_ms")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    let width = body
        .get("width")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(1920) as u32;
    let height = body
        .get("height")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(1080) as u32;
    match actions.scene3d_preview(scene, time_ms, width, height) {
        Ok(value) => Response::json(200, value.to_string().into_bytes()),
        Err(error) => action_error_response(error),
    }
}

fn scene3d_add_action(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(actions) = &surface.actions else {
        return Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot add 3D scenes",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "the body must name a scene document",
        );
    };
    let project_id = body
        .get("project_id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let instance = body
        .get("project_instance_id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let revision = body
        .get("expected_revision")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    let scene = body
        .get("scene")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    match actions.scene3d_add(project_id, instance, revision, scene) {
        Ok(value) => Response::json(200, value.to_string().into_bytes()),
        Err(error) => action_error_response(error),
    }
}

fn scene3d_update_action(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(actions) = &surface.actions else {
        return Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot update 3D scenes",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "the body must name a scene document",
        );
    };
    let project_id = body
        .get("project_id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let instance = body
        .get("project_instance_id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let revision = body
        .get("expected_revision")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    let media_id = body
        .get("media_id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let scene = body
        .get("scene")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    match actions.scene3d_update(project_id, instance, revision, media_id, scene) {
        Ok(value) => Response::json(200, value.to_string().into_bytes()),
        Err(error) => action_error_response(error),
    }
}

fn beats_detect_action(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(actions) = &surface.actions else {
        return Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot detect beats",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "the body must name the media item and detector",
        );
    };
    let project_id = body
        .get("project_id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let instance = body
        .get("project_instance_id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let revision = body
        .get("expected_revision")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    let media_id = body
        .get("media_id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let detector = body
        .get("detector")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("beat-this");
    let sensitivity = body
        .get("sensitivity")
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(50.0);
    let min_confidence = body
        .get("min_confidence")
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(0.5);
    let add_markers = body
        .get("add_markers")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true);
    let offset_numerator = body
        .get("offset_numerator")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0);
    let offset_denominator = body
        .get("offset_denominator")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(1) as u32;
    match actions.detect_beats(
        project_id,
        instance,
        revision,
        media_id,
        detector,
        sensitivity,
        min_confidence,
        add_markers,
        offset_numerator,
        offset_denominator,
    ) {
        Ok(value) => Response::json(200, value.to_string().into_bytes()),
        Err(error) => action_error_response(error),
    }
}

fn three_d_status_action(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(actions) = &surface.actions else {
        return Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot report 3D renders",
        );
    };
    let tool = request.param("tool").unwrap_or("gltf");
    match actions.three_d_status(tool) {
        Ok(value) => Response::json(200, value.to_string().into_bytes()),
        Err(error) => action_error_response(error),
    }
}

fn motion_call_action(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(actions) = &surface.actions else {
        return Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot run motion operations",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "the body must name a motion operation",
        );
    };
    let operation = body
        .get("operation")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let payload = body
        .get("request")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    match actions.motion_call(operation, &payload) {
        Ok(value) => Response::json(200, value.to_string().into_bytes()),
        Err(error) => action_error_response(error),
    }
}

fn materialize_illustration_action(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(actions) = &surface.actions else {
        return Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot build illustration videos",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "the body must name a code source and output",
        );
    };
    let text = |key: &str| {
        body.get(key)
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };
    let (Some(source_path), Some(destination_path)) =
        (text("source_path"), text("destination_path"))
    else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "an illustration needs a source and output path",
        );
    };
    let title = text("title").unwrap_or("Illustration");
    let number = |key: &str| body.get(key).and_then(|value| value.as_u64());
    let (Some(frame_rate_numerator), Some(frame_rate_denominator), Some(width), Some(height)) = (
        number("frame_rate_numerator"),
        number("frame_rate_denominator"),
        number("width"),
        number("height"),
    ) else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "an illustration needs a frame rate and a canvas",
        );
    };
    let (Ok(frame_rate_numerator), Ok(frame_rate_denominator), Ok(width), Ok(height)) = (
        u32::try_from(frame_rate_numerator),
        u32::try_from(frame_rate_denominator),
        u32::try_from(width),
        u32::try_from(height),
    ) else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "the frame rate and canvas are out of range",
        );
    };
    if frame_rate_denominator == 0 || width == 0 || height == 0 {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "the frame rate and canvas must be positive",
        );
    }
    match actions.materialize_illustration(
        source_path,
        destination_path,
        frame_rate_numerator,
        frame_rate_denominator,
        width,
        height,
        title,
    ) {
        Ok(value) => Response::json(200, value.to_string().into_bytes()),
        Err(error) => action_error_response(error),
    }
}

fn composition_actions(
    context: &Context,
) -> Result<std::sync::Arc<dyn WebProjectActions>, Response> {
    let surface = project_surface(context)?;
    surface.actions.clone().ok_or_else(|| {
        Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot inspect compositions",
        )
    })
}

fn composition_list_action(_request: &Request, context: &Context) -> Response {
    let actions = match composition_actions(context) {
        Ok(actions) => actions,
        Err(response) => return response,
    };
    match actions.list_compositions() {
        Ok(value) => Response::json(200, value.to_string().into_bytes()),
        Err(error) => action_error_response(error),
    }
}

fn composition_fingerprint_action(_request: &Request, context: &Context) -> Response {
    let actions = match composition_actions(context) {
        Ok(actions) => actions,
        Err(response) => return response,
    };
    match actions.composition_fingerprint() {
        Ok(value) => Response::json(200, value.to_string().into_bytes()),
        Err(error) => action_error_response(error),
    }
}

fn composition_dependencies_action(request: &Request, context: &Context) -> Response {
    let actions = match composition_actions(context) {
        Ok(actions) => actions,
        Err(response) => return response,
    };
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must name a composition");
    };
    let Some(id) = body
        .get("id")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "composition dependencies need an id",
        );
    };
    match actions.composition_dependencies(id) {
        Ok(value) => Response::json(200, value.to_string().into_bytes()),
        Err(error) => action_error_response(error),
    }
}

fn composition_auto_refresh_action(request: &Request, context: &Context) -> Response {
    let actions = match composition_actions(context) {
        Ok(actions) => actions,
        Err(response) => return response,
    };
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must name a composition");
    };
    let text = |key: &str| {
        body.get(key)
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };
    let Some(id) = text("id") else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "auto-refresh needs a composition id",
        );
    };
    let Some(watching) = body.get("watching").and_then(|value| value.as_bool()) else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "auto-refresh needs a watching boolean",
        );
    };
    match actions.set_composition_auto_refresh(id, watching) {
        Ok(value) => Response::json(200, value.to_string().into_bytes()),
        Err(error) => action_error_response(error),
    }
}

fn composition_render_action(request: &Request, context: &Context) -> Response {
    let actions = match composition_actions(context) {
        Ok(actions) => actions,
        Err(response) => return response,
    };
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must name a composition");
    };
    let text = |key: &str| {
        body.get(key)
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };
    let (Some(project_id), Some(project_instance_id), Some(id)) =
        (text("project_id"), text("project_instance_id"), text("id"))
    else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "a composition render needs a project and id",
        );
    };
    match actions.render_composition(project_id, project_instance_id, id) {
        Ok(value) => Response::json(200, value.to_string().into_bytes()),
        Err(error) => action_error_response(error),
    }
}

fn composition_status_action(request: &Request, context: &Context) -> Response {
    let actions = match composition_actions(context) {
        Ok(actions) => actions,
        Err(response) => return response,
    };
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must name a render job");
    };
    let text = |key: &str| {
        body.get(key)
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };
    let (Some(project_id), Some(project_instance_id), Some(job_id)) = (
        text("project_id"),
        text("project_instance_id"),
        text("job_id"),
    ) else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "a render status needs a project and job",
        );
    };
    match actions.composition_render_status(project_id, project_instance_id, job_id) {
        Ok(value) => Response::json(200, value.to_string().into_bytes()),
        Err(error) => action_error_response(error),
    }
}

fn composition_cancel_action(request: &Request, context: &Context) -> Response {
    let actions = match composition_actions(context) {
        Ok(actions) => actions,
        Err(response) => return response,
    };
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must name a render job");
    };
    let text = |key: &str| {
        body.get(key)
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };
    let (Some(project_id), Some(project_instance_id), Some(job_id)) = (
        text("project_id"),
        text("project_instance_id"),
        text("job_id"),
    ) else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "cancelling a render needs a project and job",
        );
    };
    match actions.cancel_composition_render(project_id, project_instance_id, job_id) {
        Ok(value) => Response::json(200, value.to_string().into_bytes()),
        Err(error) => action_error_response(error),
    }
}

fn import_otio_action(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(actions) = &surface.actions else {
        return Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot import timelines",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must name an OTIO file");
    };
    let Some(path) = body
        .get("path")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Response::error(400, "WEB_INVALID_BODY", "timeline import needs a path");
    };
    match actions.import_otio(path) {
        Ok(value) => Response::json(200, value.to_string().into_bytes()),
        Err(error) => action_error_response(error),
    }
}

fn relink_media_action(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(actions) = &surface.actions else {
        return Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot relink media",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "the body must name a project, media and replacement source",
        );
    };
    let text = |key: &str| {
        body.get(key)
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };
    let (Some(project_id), Some(project_instance_id), Some(media_id), Some(source)) = (
        text("project_id"),
        text("project_instance_id"),
        text("media_id"),
        text("path"),
    ) else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "relinking needs a project, media and path",
        );
    };
    let Some(expected_revision) = body
        .get("expected_project_revision")
        .and_then(|value| value.as_u64())
    else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "relinking needs the expected revision",
        );
    };
    let asset_id = text("asset_id");
    match actions.relink_media(
        project_id,
        project_instance_id,
        expected_revision,
        media_id,
        source,
        asset_id,
    ) {
        Ok(value) => Response::json(200, value.to_string().into_bytes()),
        Err(error) => action_error_response(error),
    }
}

fn action_error_response(error: FrameError) -> Response {
    let status = if error.code.contains("UNSUPPORTED") || error.code.contains("UNAVAILABLE") {
        503
    } else {
        409
    };
    Response::error(status, &error.code, &error.message)
}

fn import_media(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(importer) = &surface.imports else {
        return Response::error(
            503,
            "WEB_IMPORT_UNSUPPORTED",
            "this surface has no media importer",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must be {\"path\": ...}");
    };
    let Some(source) = body
        .get("path")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|text| !text.is_empty())
    else {
        return Response::error(400, "WEB_INVALID_BODY", "an import needs a path");
    };
    match importer.import(source) {
        Ok(outcome) => import_outcome_response(outcome),
        Err(error) => Response::error(503, &error.code, &error.message),
    }
}

/// Receives a reference clip for the host's running local speech engine.
///
/// The body is the clip itself; the query carries the engine, voice name,
/// filename and denoise flag. The host forwards the clip to the loopback engine
/// as a multipart `POST /v1/voices` and returns only the voice id.
fn upload_voice_enrollment(
    head: &crate::http::Head,
    reader: &mut BufReader<TcpStream>,
) -> Response {
    let Some(name) = head
        .param("name")
        .map(str::trim)
        .filter(|text| !text.is_empty())
    else {
        return Response::error(400, "LOCAL_VOICE_NAME", "enrolling a voice needs a name");
    };
    let engine = head
        .param("engine")
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or("vieneu");
    let filename = head
        .param("filename")
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or("reference.wav");
    let denoise = head
        .param("denoise")
        .map(|value| !matches!(value, "false" | "0"))
        .unwrap_or(true);
    let mut clip = Vec::new();
    if let Err(error) = copy_body_to(reader, head, &mut clip) {
        return Response::error(400, "WEB_MALFORMED_REQUEST", &error.to_string());
    }
    crate::tts::local_voice_enroll(engine, name, filename, denoise, &clip)
}

/// Receives an uploaded file and imports it as the host's media.
///
/// The body is the file itself, streamed to a destination the importer chose;
/// the query names it. The file is removed again when the import refuses it: an
/// upload the project does not reference is litter beside the project.
fn upload_media(
    head: &crate::http::Head,
    reader: &mut BufReader<TcpStream>,
    context: &Context,
) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(importer) = &surface.imports else {
        return Response::error(
            503,
            "WEB_IMPORT_UNSUPPORTED",
            "this surface has no media importer",
        );
    };
    let Some(name) = head
        .param("name")
        .map(str::trim)
        .filter(|text| !text.is_empty())
    else {
        return Response::error(400, "WEB_INVALID_BODY", "an upload needs a name");
    };
    let destination = match importer.upload_destination(name) {
        Ok(path) => path,
        Err(error) => return Response::error(503, &error.code, &error.message),
    };
    // A take the page just recorded has no host path yet and is not imported
    // until the page asks, so `stage=1` stops after writing the bytes and
    // answers with the path the host chose. Ordinary uploads still go through
    // the importer in the same request.
    let stage_only = head.param("stage") == Some("1");
    let mut file = match std::fs::File::create(&destination) {
        Ok(file) => file,
        Err(error) => {
            return Response::error(500, "WEB_UPLOAD_UNWRITABLE", &error.to_string());
        }
    };
    if let Err(error) = copy_body_to(reader, head, &mut file) {
        drop(file);
        let _ = std::fs::remove_file(&destination);
        return Response::error(400, "WEB_MALFORMED_REQUEST", &error.to_string());
    }
    drop(file);
    let source = destination.to_string_lossy().into_owned();
    if stage_only {
        return Response::json(
            200,
            serde_json::json!({ "succeeded": true, "source": source })
                .to_string()
                .into_bytes(),
        );
    }
    match importer.import(&source) {
        Ok(outcome) => {
            if !outcome.succeeded {
                let _ = std::fs::remove_file(&destination);
            }
            import_outcome_response(outcome)
        }
        Err(error) => {
            let _ = std::fs::remove_file(&destination);
            Response::error(503, &error.code, &error.message)
        }
    }
}

/// The one shape an import answer takes on the wire.
fn transcription_models(context: &Context) -> Response {
    let Some(service) = transcription_service(context) else {
        return Response::error(
            503,
            "TRANSCRIPTION_UNAVAILABLE",
            "local transcription is not available on this host",
        );
    };
    let models = service.models();
    Response::json(
        200,
        serde_json::json!({ "models": models })
            .to_string()
            .into_bytes(),
    )
}

fn transcription_model(context: &Context) -> Response {
    let Some(service) = transcription_service(context) else {
        return Response::error(
            503,
            "TRANSCRIPTION_UNAVAILABLE",
            "local transcription is not available on this host",
        );
    };
    let model = service.model();
    Response::json(
        200,
        serde_json::json!({ "model": model })
            .to_string()
            .into_bytes(),
    )
}

fn transcription_service(context: &Context) -> Option<Arc<dyn WebTranscriptionControl>> {
    let surface = context.projects.surface()?;
    surface.transcription.clone()
}

fn transcription_proposal_route(request: &Request, context: &Context) -> Response {
    let Some(service) = transcription_service(context) else {
        return Response::error(
            503,
            "TRANSCRIPTION_UNAVAILABLE",
            "local transcription is not available on this host",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must be JSON");
    };
    let Some(job_id) = body
        .get("job_id")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Response::error(400, "WEB_INVALID_BODY", "job_id is required");
    };
    match service.proposal(job_id) {
        Ok(Some(proposal)) => Response::json(
            200,
            serde_json::json!({ "proposal": proposal })
                .to_string()
                .into_bytes(),
        ),
        Ok(None) => Response::error(
            404,
            "PROPOSAL_UNAVAILABLE",
            "The transcript proposal is no longer available.",
        ),
        Err(error) => Response::error(409, &error.code, &error.message),
    }
}

fn transcription_clear_proposal_route(request: &Request, context: &Context) -> Response {
    let Some(service) = transcription_service(context) else {
        return Response::error(
            503,
            "TRANSCRIPTION_UNAVAILABLE",
            "local transcription is not available on this host",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must be JSON");
    };
    let Some(job_id) = body
        .get("job_id")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Response::error(400, "WEB_INVALID_BODY", "job_id is required");
    };
    match service.clear_proposal(job_id) {
        Ok(()) => Response::json(
            200,
            serde_json::json!({ "cleared": true })
                .to_string()
                .into_bytes(),
        ),
        Err(error) => Response::error(409, &error.code, &error.message),
    }
}

fn transcription_model_action(request: &Request, context: &Context, action: u8) -> Response {
    let Some(service) = transcription_service(context) else {
        return Response::error(
            503,
            "TRANSCRIPTION_UNAVAILABLE",
            "local transcription is not available on this host",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must be JSON");
    };
    let key = if action == 3 {
        "download_id"
    } else {
        "model_id"
    };
    let Some(id) = body
        .get(key)
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Response::error(400, "WEB_INVALID_BODY", &format!("{key} is required"));
    };
    let result = match action {
        0 => service
            .select(id)
            .map(|model| serde_json::json!({ "model": model })),
        1 => service
            .remove(id)
            .map(|model| serde_json::json!({ "model": model })),
        2 => service.begin_download(id),
        3 => service
            .finish_download(id)
            .map(|model| serde_json::json!({ "model": model })),
        _ => service
            .cancel_download(id)
            .map(|_| serde_json::json!({ "cancelled": true })),
    };
    match result {
        Ok(body) => Response::json(200, body.to_string().into_bytes()),
        Err(error) => Response::error(409, &error.code, &error.message),
    }
}

fn import_outcome_response(outcome: MediaImportOutcome) -> Response {
    let body = serde_json::json!({
        "succeeded": outcome.succeeded,
        "error_code": outcome.error_code,
        "message": outcome.message,
    });
    Response::json(200, body.to_string().into_bytes())
}

/// Dispatches an application request through the shared, validated host path.
fn json_response(body: serde_json::Value) -> Response {
    Response::json(200, body.to_string().into_bytes())
}

fn assistant_error_response(error: FrameError) -> Response {
    let status = match error.code.as_str() {
        "ASSISTANT_HARNESS_NOT_FOUND"
        | "ASSISTANT_OR_CLI_MISSING"
        | "ASSISTANT_START_FAILED"
        | "ASSISTANT_INITIALIZE_FAILED"
        | "ASSISTANT_SESSION_FAILED"
        | "ASSISTANT_PROMPT_FAILED"
        | "ASSISTANT_WRITE_FAILED" => 503,
        "ASSISTANT_ALREADY_CONNECTED" | "ASSISTANT_BUSY" => 409,
        "ASSISTANT_SESSION_UNKNOWN" => 404,
        "ASSISTANT_NOT_CONNECTED" | "ASSISTANT_NO_SESSION" | "ASSISTANT_PERMISSION_UNKNOWN" => 409,
        _ => 400,
    };
    Response::error(status, &error.code, &error.message)
}

fn assistant_result(result: Result<serde_json::Value, FrameError>) -> Response {
    match result {
        Ok(value) => json_response(value),
        Err(error) => assistant_error_response(error),
    }
}

fn assistant_body(request: &Request) -> Option<serde_json::Value> {
    request.json().or_else(|| Some(serde_json::json!({})))
}

fn assistant_connect(request: &Request, context: &Context) -> Response {
    let body = assistant_body(request).unwrap_or_else(|| serde_json::json!({}));
    let wanted = body.get("harness").and_then(serde_json::Value::as_str);
    let target = context.projects.assistant_target();
    assistant_result(context.assistant.connect(target, wanted))
}

fn assistant_workspace(request: &Request, context: &Context) -> Response {
    let body = assistant_body(request).unwrap_or_else(|| serde_json::json!({}));
    let wanted = body.get("harness").and_then(serde_json::Value::as_str);
    let mode = body
        .get("mode")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("agent");
    let path = body
        .get("path")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let target = context.projects.assistant_target();
    assistant_result(context.assistant.set_workspace(target, wanted, mode, path))
}

fn assistant_session_id(body: &serde_json::Value) -> Option<&str> {
    body.get("session_id")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn assistant_prompt(request: &Request, context: &Context) -> Response {
    let body = assistant_body(request).unwrap_or_else(|| serde_json::json!({}));
    let Some(text) = body.get("text").and_then(serde_json::Value::as_str) else {
        return Response::error(
            400,
            "ASSISTANT_PROMPT_MISSING",
            "the prompt text is missing",
        );
    };
    if text.trim().is_empty() {
        return Response::error(400, "ASSISTANT_PROMPT_EMPTY", "the prompt text is empty");
    }
    let target = context.projects.assistant_target();
    assistant_result(
        context
            .assistant
            .prompt(target, text, assistant_session_id(&body)),
    )
}

fn assistant_new_session(context: &Context) -> Response {
    let target = context.projects.assistant_target();
    assistant_result(context.assistant.new_session(target))
}

fn assistant_select_session(request: &Request, context: &Context) -> Response {
    let body = assistant_body(request).unwrap_or_else(|| serde_json::json!({}));
    let Some(session_id) = assistant_session_id(&body) else {
        return Response::error(
            400,
            "ASSISTANT_SESSION_ID_MISSING",
            "selecting a session needs its session_id",
        );
    };
    assistant_result(context.assistant.select_session(session_id))
}

fn assistant_rename_session(request: &Request, context: &Context) -> Response {
    let body = assistant_body(request).unwrap_or_else(|| serde_json::json!({}));
    let Some(name) = body.get("name").and_then(serde_json::Value::as_str) else {
        return Response::error(
            400,
            "ASSISTANT_SESSION_NAME_INVALID",
            "renaming a session needs a name",
        );
    };
    assistant_result(
        context
            .assistant
            .rename_session(assistant_session_id(&body), name),
    )
}

fn assistant_delete_session(request: &Request, context: &Context) -> Response {
    let body = assistant_body(request).unwrap_or_else(|| serde_json::json!({}));
    assistant_result(
        context
            .assistant
            .delete_session(assistant_session_id(&body)),
    )
}

fn assistant_cancel(request: &Request, context: &Context) -> Response {
    let body = assistant_body(request).unwrap_or_else(|| serde_json::json!({}));
    assistant_result(context.assistant.cancel(assistant_session_id(&body)))
}

fn assistant_permission(request: &Request, context: &Context) -> Response {
    let body = assistant_body(request).unwrap_or_else(|| serde_json::json!({}));
    let Some(request_id) = body.get("request_id") else {
        return Response::error(
            400,
            "ASSISTANT_PERMISSION_REQUEST_MISSING",
            "the permission request id is missing",
        );
    };
    let option_id = body.get("option_id").and_then(serde_json::Value::as_str);
    let session_id = assistant_session_id(&body);
    assistant_result(
        context
            .assistant
            .answer_permission(request_id, option_id, session_id),
    )
}

fn assistant_close_session(request: &Request, context: &Context) -> Response {
    let body = assistant_body(request).unwrap_or_else(|| serde_json::json!({}));
    let session_id = assistant_session_id(&body);
    assistant_result(context.assistant.close_session(session_id))
}

fn assistant_config(request: &Request, context: &Context) -> Response {
    let body = assistant_body(request).unwrap_or_else(|| serde_json::json!({}));
    let Some(config_id) = body.get("config_id").and_then(serde_json::Value::as_str) else {
        return Response::error(
            400,
            "ASSISTANT_CONFIG_MISSING",
            "the configuration id is missing",
        );
    };
    let Some(value) = body.get("value").and_then(serde_json::Value::as_str) else {
        return Response::error(
            400,
            "ASSISTANT_CONFIG_VALUE_MISSING",
            "the configuration value is missing",
        );
    };
    assistant_result(
        context
            .assistant
            .set_config(config_id, value, assistant_session_id(&body)),
    )
}

fn application(request: &Request, context: &Context) -> Response {
    let Some(body) = request.json() else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "the body must be a JSON application request",
        );
    };
    // The destination of an export start, read before the request is consumed.
    // It is what the download route is allowed to hand back; see `Context::exports`.
    let export_destination = export_start_destination(&body);
    // A browser workspace can have several projects open. The envelope already
    // names the one this request belongs to, so route it before the type decode
    // consumes the body.
    let project_id = body
        .pointer("/request/project_id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    // Prefer the run identity when the envelope names one: two copies of a
    // project can share a project id, but each open is a distinct instance.
    let project_instance_id = body
        .pointer("/request/project_instance_id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let application_request: ApplicationRequest = match serde_json::from_value(body) {
        Ok(request) => request,
        Err(error) => {
            return Response::error(400, "WEB_INVALID_REQUEST", &error.to_string());
        }
    };
    let surface_id = if project_instance_id.is_empty() {
        &project_id
    } else {
        &project_instance_id
    };
    let surface = match project_surface_for(context, surface_id) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let response = match surface.host.application(application_request) {
        Ok(response) => response,
        Err(error) => return host_error(error),
    };
    if let (Some(destination), ApplicationResponse::Export(export)) =
        (export_destination, &response)
        && export.succeeded
        && export.job.is_some()
    {
        remember_export(context, destination);
    }
    application_response(response)
}

/// The destination inside an `ApplicationRequest::Export(Start)`, if this body is one.
///
/// The envelope nests twice (`{"kind":"export","request":{"operation":"start",
/// "request":{"destination":…}}}`, because `ApplicationRequest` and `ExportRequest`
/// each carry their own tag), and this reads that shape rather than re-decoding the
/// type: the body is decoded once, by the same serde that admits it, and a second
/// decoder here could disagree with it.
fn export_start_destination(body: &serde_json::Value) -> Option<PathBuf> {
    if body.get("kind")?.as_str()? != "export" {
        return None;
    }
    let inner = body.get("request")?;
    if inner.get("operation")?.as_str()? != "start" {
        return None;
    }
    let destination = inner.get("request")?.get("destination")?.as_str()?;
    if destination.trim().is_empty() {
        return None;
    }
    Some(PathBuf::from(destination))
}

/// Remembers one export destination, keeping the list bounded.
fn remember_export(context: &Context, destination: PathBuf) {
    let Ok(mut exports) = context.exports.lock() else {
        return;
    };
    exports.retain(|known| known != &destination);
    exports.push_front(destination);
    exports.truncate(16);
}

/// Serves a finished export back to the browser that asked for it.
///
/// Only a destination this surface started an export for is answerable, and the file
/// must still exist: a path that was never exported, or one whose file has been
/// moved since, is refused by name rather than by a generic 404.
fn export_download(request: &Request, context: &Context) -> Response {
    let Some(path) = request.param("path").filter(|path| !path.is_empty()) else {
        return Response::error(
            400,
            "WEB_EXPORT_PATH_REQUIRED",
            "the download route needs the destination path an export wrote",
        );
    };
    let path = PathBuf::from(path);
    let known = context
        .exports
        .lock()
        .map(|exports| exports.iter().any(|candidate| candidate == &path))
        .unwrap_or(false);
    if !known {
        return Response::error(
            403,
            "WEB_EXPORT_NOT_STARTED",
            "this surface did not export to that path; start an export and download it from its receipt",
        );
    }
    if path.is_dir() {
        return export_directory_download(&path);
    }
    let response = serve_file(&path, request);
    with_attachment(response, &path)
}

fn export_directory_download(directory: &std::path::Path) -> Response {
    match archive_export_directory(directory) {
        Ok(response) => response,
        Err(message) => Response::error(500, "WEB_EXPORT_ARCHIVE_FAILED", &message),
    }
}

fn archive_export_directory(directory: &std::path::Path) -> Result<Response, String> {
    let Some(folder) = directory.file_name().and_then(|name| name.to_str()) else {
        return Err("the export folder has no usable name".to_owned());
    };
    let mut entries = Vec::new();
    collect_archive_entries(folder, directory, &mut entries)?;
    let (file, temp_path) = create_temp_archive()?;
    let cleanup = TempCleanup(temp_path);
    let mut archive = zip::ZipWriter::new(file).set_auto_large_file();
    for (path, name) in entries {
        let mut source = std::fs::File::open(&path).map_err(|error| error.to_string())?;
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        archive
            .start_file(name, options)
            .map_err(|error| error.to_string())?;
        std::io::copy(&mut source, &mut archive).map_err(|error| error.to_string())?;
    }
    let mut file = archive.finish().map_err(|error| error.to_string())?;
    let length = file.metadata().map_err(|error| error.to_string())?.len();
    file.seek(std::io::SeekFrom::Start(0))
        .map_err(|error| error.to_string())?;
    let safe_name: String = format!("{folder}.zip")
        .chars()
        .map(|character| match character {
            '"' | '\\' | '\r' | '\n' => '_',
            other => other,
        })
        .collect();
    Ok(Response::Reader {
        status: 200,
        content_type: "application/zip",
        headers: vec![(
            "Content-Disposition",
            format!("attachment; filename=\"{safe_name}\""),
        )],
        length,
        body: Box::new(TemporaryReader {
            file,
            _cleanup: cleanup,
        }),
    })
}

fn collect_archive_entries(
    folder: &str,
    directory: &std::path::Path,
    entries: &mut Vec<(std::path::PathBuf, String)>,
) -> Result<(), String> {
    let mut children = std::fs::read_dir(directory)
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    children.sort_by_key(|entry| entry.file_name());
    for child in children {
        let file_type = child.file_type().map_err(|error| error.to_string())?;
        let Some(name) = child.file_name().to_str().map(str::to_owned) else {
            return Err("the export folder contains a non-UTF-8 file name".to_owned());
        };
        let inside = format!("{folder}/{name}");
        if file_type.is_dir() {
            collect_archive_entries(&inside, &child.path(), entries)?;
        } else if file_type.is_file() {
            entries.push((child.path(), inside));
        }
    }
    Ok(())
}

fn create_temp_archive() -> Result<(std::fs::File, std::path::PathBuf), String> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let directory = std::env::temp_dir();
    for _ in 0..16 {
        let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = directory.join(format!("or-export-{}-{}.zip", std::process::id(), number));
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(file) => return Ok((file, path)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.to_string()),
        }
    }
    Err("could not create a temporary export archive".to_owned())
}

struct TemporaryReader {
    file: std::fs::File,
    _cleanup: TempCleanup,
}

impl std::io::Read for TemporaryReader {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.file.read(buffer)
    }
}

/// Removes the temporary ZIP whether the archive finishes, an error path
/// returns, or the response body is dropped before streaming completes.
struct TempCleanup(std::path::PathBuf);

impl Drop for TempCleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Adds `Content-Disposition: attachment` so a browser saves rather than plays it.
fn with_attachment(response: Response, path: &std::path::Path) -> Response {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "export".to_owned());
    // A quote or a backslash in a filename would end the quoted string early and a
    // newline would end the header; neither can appear in a saved export name this
    // surface produced, and replacing them costs nothing.
    let safe: String = name
        .chars()
        .map(|character| match character {
            '"' | '\\' | '\r' | '\n' => '_',
            other => other,
        })
        .collect();
    let disposition = format!("attachment; filename=\"{safe}\"");
    match response {
        Response::WithHeaders {
            status,
            content_type,
            mut headers,
            body,
        } => {
            headers.push(("Content-Disposition", disposition));
            Response::WithHeaders {
                status,
                content_type,
                headers,
                body,
            }
        }
        other => other,
    }
}

/// The refusal a project-scoped route gives while the surface is at Home.
fn no_project() -> Response {
    Response::error(
        409,
        "WEB_NO_PROJECT",
        "No project is open on this host. Create or open one first.",
    )
}

/// The project this request runs against, or the refusal a page can act on.
fn project_surface(context: &Context) -> Result<WebProjectSurface, Response> {
    context.projects.surface().ok_or_else(no_project)
}

/// The surface one request's envelope names, falling back to the active project.
fn project_surface_for(context: &Context, project_id: &str) -> Result<WebProjectSurface, Response> {
    context
        .projects
        .surface_for(project_id)
        .ok_or_else(no_project)
}

/// Turns a lifecycle refusal into the same HTTP shape the rest of the surface uses.
fn lifecycle_response(result: Result<(), FrameError>) -> Response {
    match result {
        Ok(()) => Response::json(200, br#"{"ok":true}"#.to_vec()),
        Err(error) => {
            let status = if error.code == "WEB_UNSAVED_CHANGES"
                || error.code == "WEB_SESSION_CLOSING"
                || error.code == "WEB_PROJECT_NOT_FOUND"
                || error.code == "WEB_PROJECT_EXISTS"
            {
                409
            } else {
                503
            };
            Response::error(status, &error.code, &error.message)
        }
    }
}

fn application_response(response: ApplicationResponse) -> Response {
    match response {
        ApplicationResponse::Error(error) => {
            let body = serde_json::json!({
                "code": &error.code,
                "message": error.to_string(),
            });
            Response::json(409, body.to_string().into_bytes())
        }
        response => match serde_json::to_vec(&response) {
            Ok(body) => Response::json(200, body),
            Err(error) => Response::error(500, "WEB_ENCODE_FAILED", &error.to_string()),
        },
    }
}

fn host_error(error: or_ipc::LiveProjectHostError) -> Response {
    let code = match error {
        or_ipc::LiveProjectHostError::SessionClosing => "WEB_SESSION_CLOSING",
        or_ipc::LiveProjectHostError::UnsavedChanges => "WEB_UNSAVED_CHANGES",
        or_ipc::LiveProjectHostError::LockPoisoned => "WEB_STATE_UNAVAILABLE",
        _ => "WEB_HOST_ERROR",
    };
    Response::error(503, code, &error.to_string())
}

/// The session as the page needs it: the project's summary plus whether it has
/// unsaved edits.
///
/// `dirty` is added here rather than asked for separately because the page draws one
/// row from it — the Save button — and a second round trip for one boolean would be a
/// second thing that can fail while the first succeeded. `QueryResult` itself carries
/// no dirty flag: dirtiness is a session fact, not a document fact, which is why the
/// event stream reports it beside the revision.
fn describe(context: &Context) -> Response {
    let Some(surface) = context.projects.surface() else {
        return Response::json(
            200,
            br#"{"project_id":null,"project_instance_id":null,"project_revision":null,"dirty":false}"#.to_vec(),
        );
    };
    let result = match surface.host.describe() {
        Ok(result) => result,
        Err(error) => return host_error(error),
    };
    let dirty = match surface.host.is_dirty() {
        Ok(dirty) => dirty,
        Err(error) => return host_error(error),
    };
    let mut body = match serde_json::to_value(&result) {
        Ok(value) => value,
        Err(error) => return Response::error(500, "WEB_ENCODE_FAILED", &error.to_string()),
    };
    if let Some(object) = body.as_object_mut() {
        object.insert("dirty".to_owned(), serde_json::Value::Bool(dirty));
        // The tab a browser opens is a project on this host, and its path is how the
        // page names it. A session without a file — one opened from bytes — says
        // nothing rather than guessing a name that would not reopen.
        if let Some(path) = surface.host.project_path() {
            object.insert(
                "path".to_owned(),
                serde_json::Value::String(path.to_string_lossy().into_owned()),
            );
        }
        // The projects this browser has open, so a reload can restore the strip
        // instead of collapsing to the one in front. A host that keeps only one
        // still describes that one, so the page always has a tab to draw.
        let mut tabs = context.projects.tabs();
        if tabs.is_empty() {
            tabs.push(serde_json::json!({
                "path": result.summary.name,
                "name": result.summary.name,
                "project_id": result.summary.project_id.to_string(),
                "project_instance_id": result.summary.project_instance_id.to_string(),
                "active": true,
                "open": true,
            }));
        }
        object.insert("tabs".to_owned(), serde_json::Value::Array(tabs));
    }
    match serde_json::to_vec(&body) {
        Ok(bytes) => Response::json(200, bytes),
        Err(error) => Response::error(500, "WEB_ENCODE_FAILED", &error.to_string()),
    }
}

fn save(context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    match surface.host.save() {
        Ok(revision) => {
            let body = serde_json::json!({
                "status": "saved",
                "project_revision": revision.value(),
            });
            Response::json(200, body.to_string().into_bytes())
        }
        Err(error) => host_error(error),
    }
}

/// Ends the session, for every surface sharing it.
///
/// The page asks for this when a person closes the project in the browser. It is the same
/// teardown the window performs (`SharedProjectHost::close_shared`,
/// `crates/or_ipc/src/live_host.rs:519`): a dirty project is REFUSED rather than dropped, and a
/// permitted discard also removes this session's recovery snapshot.
///
/// A body that says nothing asks for the safe thing — refuse while dirty — because an empty
/// body is what a caller sends when it has not thought about losing work.
fn close_session(request: &Request, context: &Context) -> Response {
    let body = request.json().unwrap_or_default();
    let discard_unsaved = body
        .get("discard_unsaved")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let discard_recovery_checkpoint = body
        .get("discard_recovery_checkpoint")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let project_id = body
        .get("project_instance_id")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .or_else(|| {
            body.get("project_id")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|id| !id.is_empty())
        });
    match context.projects.close_project_id(
        project_id,
        discard_unsaved,
        discard_recovery_checkpoint,
    ) {
        Ok(()) => Response::json(200, br#"{"closed":true}"#.to_vec()),
        // A refusal a caller acts on is a conflict, not a broken host: the same two codes the
        // rest of the surface uses, at 409 so a page can tell them from "try again later".
        Err(error) if error.code == "WEB_UNSAVED_CHANGES" => Response::error(
            409,
            "WEB_UNSAVED_CHANGES",
            "The project has unsaved changes; save first, or close it discarding them.",
        ),
        Err(error) if error.code == "WEB_SESSION_CLOSING" => Response::error(
            409,
            "WEB_SESSION_CLOSING",
            "The project is already closing.",
        ),
        Err(error) => Response::error(503, &error.code, &error.message),
    }
}

fn checkpoint(context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    match surface.host.autosave_checkpoint() {
        Ok(written) => {
            let dirty = surface.host.is_dirty().unwrap_or(false);
            let body = serde_json::json!({ "written": written, "dirty": dirty });
            Response::json(200, body.to_string().into_bytes())
        }
        Err(error) => host_error(error),
    }
}

/// Reads the project's library one page at a time.
fn media_page(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let offset = request.param("offset").and_then(|value| value.parse().ok());
    let limit = request.param("limit").and_then(|value| value.parse().ok());
    let (Some(offset), Some(limit)) = (offset, limit) else {
        return Response::error(
            400,
            "WEB_INVALID_ARGUMENTS",
            "offset and limit are required non-negative integers",
        );
    };
    let query = request.param("query");
    let envelope = match describe_envelope(context) {
        Ok(envelope) => envelope,
        Err(response) => return response,
    };
    let request = ApplicationRequest::Query(QueryEnvelope::media_list(
        envelope.0, envelope.1, offset, limit, query,
    ));
    match surface.host.application(request) {
        Ok(ApplicationResponse::Query(result)) => match serde_json::to_vec(&result) {
            Ok(body) => Response::json(200, body),
            Err(error) => Response::error(500, "WEB_ENCODE_FAILED", &error.to_string()),
        },
        Ok(ApplicationResponse::Error(error)) => Response::json(
            409,
            serde_json::json!({ "code": &error.code, "message": error.to_string() })
                .to_string()
                .into_bytes(),
        ),
        Ok(_) => Response::error(
            500,
            "WEB_UNEXPECTED_RESPONSE",
            "the host answered another kind",
        ),
        Err(error) => host_error(error),
    }
}

fn describe_envelope(
    context: &Context,
) -> Result<(or_core::ProjectId, or_core::ProjectInstanceId), Response> {
    let surface = project_surface(context)?;
    match surface.host.describe() {
        Ok(result) => Ok((
            result.summary.project_id,
            result.summary.project_instance_id,
        )),
        Err(error) => Err(host_error(error)),
    }
}

/// Serves the media file itself, honouring a single byte range.
///
/// The bytes come from the file the project already points at, so an export made
/// on the host still reads and writes that same file: this route is a reader, not
/// a copy, and nothing about it moves media off the machine.
/// Asks the host for one thumbnail or waveform.
///
/// The body names the medium and which picture is wanted; the answer carries the
/// cache key its bytes are read with, because a browser can neither generate the
/// picture nor be trusted with the host's cache path.
fn request_media_artifact(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(artifacts) = surface.artifacts.as_deref() else {
        return Response::error(
            503,
            "WEB_ARTIFACT_UNSUPPORTED",
            "this window has no media cache to draw from",
        );
    };
    let body = request.json().unwrap_or_default();
    let kind = body.get("kind").and_then(serde_json::Value::as_str);
    let media_id = body.get("media_id").and_then(serde_json::Value::as_str);
    let (Some(kind @ ("thumbnail" | "waveform")), Some(media_id)) = (kind, media_id) else {
        return Response::error(
            400,
            "WEB_ARTIFACT_ARGUMENTS",
            "name a media_id and a kind of thumbnail or waveform",
        );
    };
    let outcome = artifacts.request(media_id, kind);
    let answer = serde_json::json!({
        "state": outcome.state,
        "cache_key": outcome.cache_key,
        "error_code": outcome.error_code,
        "message": outcome.message,
    });
    Response::json(200, answer.to_string().into_bytes())
}

/// The bytes of a finished artefact.
///
/// The key is the only name a page has for it: the route never takes a path, so
/// a browser cannot ask this window for a file outside its cache.
fn read_media_artifact(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(artifacts) = surface.artifacts.as_deref() else {
        return Response::error(
            503,
            "WEB_ARTIFACT_UNSUPPORTED",
            "this window has no media cache to draw from",
        );
    };
    let kind = request.query.get("kind").map(String::as_str);
    let cache_key = request.query.get("key").map(String::as_str);
    let (Some(kind @ ("thumbnail" | "waveform")), Some(cache_key)) = (kind, cache_key) else {
        return Response::error(
            400,
            "WEB_ARTIFACT_ARGUMENTS",
            "name a kind of thumbnail or waveform and its key",
        );
    };
    match artifacts.read(kind, cache_key) {
        Ok(Some(artifact)) => Response::WithHeaders {
            status: 200,
            content_type: Box::leak(artifact.mime_type.into_boxed_str()),
            headers: vec![("Cache-Control", "public, max-age=3600".to_owned())],
            body: artifact.bytes,
        },
        Ok(None) => Response::error(
            404,
            "WEB_ARTIFACT_NOT_FOUND",
            "the cache has no artefact under that key",
        ),
        Err(error) => Response::error(503, "WEB_ARTIFACT_FAILED", &error.message),
    }
}

fn stream_media(media_id: &str, request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Ok((project_id, instance_id)) = describe_envelope(context) else {
        return Response::error(503, "WEB_STATE_UNAVAILABLE", "the project is not readable");
    };
    let media_id = match or_core::MediaId::from_str(media_id) {
        Ok(media_id) => media_id,
        Err(error) => return Response::error(400, "WEB_INVALID_MEDIA_ID", &error.to_string()),
    };
    let envelope =
        ApplicationRequest::Query(QueryEnvelope::media_get(project_id, instance_id, media_id));
    let item = match surface.host.application(envelope) {
        Ok(ApplicationResponse::Query(QueryResult {
            media_item: Some(item),
            ..
        })) => item,
        Ok(ApplicationResponse::Error(error)) => {
            return Response::error(
                404,
                "WEB_MEDIA_NOT_FOUND",
                &format!("this project has no media with that id: {error}"),
            );
        }
        Ok(_) => return Response::error(404, "WEB_MEDIA_NOT_FOUND", "no media with that id"),
        Err(error) => return host_error(error),
    };
    let path: PathBuf = match item.source() {
        MediaSourceRef::FileUri { uri } => match uri.to_file_path() {
            Ok(path) => path,
            Err(error) => {
                return Response::error(400, "WEB_MEDIA_NOT_LOCAL", &error.to_string());
            }
        },
        other => {
            return Response::error(
                400,
                "WEB_MEDIA_NOT_LOCAL",
                &format!("{other:?} is not a file this host can serve"),
            );
        }
    };
    serve_file(&path, request)
}

fn serve_file(path: &std::path::Path, request: &Request) -> Response {
    let Ok(mut file) = std::fs::File::open(path) else {
        return Response::error(
            404,
            "WEB_MEDIA_MISSING",
            "that file is no longer where the project says it is",
        );
    };
    let Ok(metadata) = file.metadata() else {
        return Response::error(
            500,
            "WEB_MEDIA_UNREADABLE",
            "the file could not be measured",
        );
    };
    let length = metadata.len();
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let content_type = content_type_for(&name);
    let range = request
        .header("range")
        .map(|header| parse_range(header, length));
    match range {
        None => match read_all(&mut file) {
            Ok(body) => Response::WithHeaders {
                status: 200,
                content_type,
                headers: vec![("Accept-Ranges", "bytes".to_owned())],
                body,
            },
            Err(response) => response,
        },
        Some(Ok(range)) => match read_range(&mut file, range) {
            Ok(body) => Response::WithHeaders {
                status: 206,
                content_type,
                headers: vec![
                    ("Accept-Ranges", "bytes".to_owned()),
                    (
                        "Content-Range",
                        format!("bytes {}-{}/{}", range.start, range.end, length),
                    ),
                ],
                body,
            },
            Err(response) => response,
        },
        Some(Err(RangeError::Unsupported)) => Response::error(
            416,
            "WEB_RANGE_UNSUPPORTED",
            "this surface serves one range at a time; retry without a multi-range header",
        ),
        Some(Err(RangeError::Malformed)) => Response::error(
            400,
            "WEB_RANGE_MALFORMED",
            "the Range header is not a byte range",
        ),
        Some(Err(RangeError::Unsatisfiable)) => {
            let body = serde_json::json!({
                "code": "WEB_RANGE_UNSATISFIABLE",
                "message": format!("the file is {length} bytes and the range is outside it"),
            });
            Response::WithHeaders {
                status: 416,
                content_type: "application/json; charset=utf-8",
                headers: vec![("Content-Range", format!("bytes */{length}"))],
                body: body.to_string().into_bytes(),
            }
        }
    }
}

fn read_all(file: &mut std::fs::File) -> Result<Vec<u8>, Response> {
    let mut body = Vec::new();
    file.read_to_end(&mut body)
        .map_err(|error| Response::error(500, "WEB_MEDIA_UNREADABLE", &error.to_string()))?;
    Ok(body)
}

fn read_range(file: &mut std::fs::File, range: ByteRange) -> Result<Vec<u8>, Response> {
    file.seek(SeekFrom::Start(range.start))
        .map_err(|error| Response::error(500, "WEB_MEDIA_UNREADABLE", &error.to_string()))?;
    let length = usize::try_from(range.len()).map_err(|_| {
        Response::error(
            413,
            "WEB_RANGE_TOO_LARGE",
            "the requested range does not fit in memory",
        )
    })?;
    let mut body = vec![0; length];
    // A chunked read keeps the allocation honest: a range that promised more
    // bytes than the file now holds would otherwise leave zeros on the wire.
    let mut filled = 0;
    let mut chunk = vec![0; WRITE_CHUNK];
    while filled < length {
        let wanted = (length - filled).min(WRITE_CHUNK);
        let read = file
            .read(&mut chunk[..wanted])
            .map_err(|error| Response::error(500, "WEB_MEDIA_UNREADABLE", &error.to_string()))?;
        if read == 0 {
            break;
        }
        body[filled..filled + read].copy_from_slice(&chunk[..read]);
        filled += read;
    }
    body.truncate(filled);
    Ok(body)
}

/// What the preview runtime is showing, for the page's transport bar.
fn preview_state(context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(frames) = surface.frames.as_ref() else {
        return Response::error(
            503,
            "WEB_PREVIEW_ABSENT",
            "this host has no preview runtime to describe",
        );
    };
    let Some(state) = frames.state() else {
        return Response::error(
            503,
            "WEB_PREVIEW_NOT_READY",
            "the runtime has not published a frame yet",
        );
    };
    Response::json(200, state_json(state).to_string().into_bytes())
}

/// The transport's numbers as the page reads them.
///
/// One builder for both routes: `/api/preview/state` and `/api/preview/transport` answer
/// the same shape, so a page that just played and a page that just asked cannot disagree
/// about where the playhead is.
/// Clears the meters and answers the same body the state route does.
///
/// One shape for both, because a page that reset the meters and a page that asked where
/// the transport stands are looking at the same numbers: a second shape would be a second
/// decoder for the same facts.
fn preview_meters(context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(frames) = surface.frames.as_ref() else {
        return Response::error(
            503,
            "WEB_PREVIEW_ABSENT",
            "this host has no preview runtime to reset",
        );
    };
    match frames.reset_meters() {
        Ok(state) => Response::json(200, state_json(state).to_string().into_bytes()),
        Err(error) => Response::error(409, &error.code, &error.message),
    }
}

/// How far this mix is from a target, or that nothing has been measured yet.
/// The credit lines this project's media owes, in the order the media appears.
///
/// Pages the media library the same way the bridge does, and stops at the first page
/// that cannot be read rather than failing the whole answer: a project whose library
/// half-decoded still owes the lines of what was read.
fn credits(context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let described = match surface.host.describe() {
        Ok(described) => described,
        Err(error) => {
            return Response::error(
                503,
                "WEB_CREDITS_UNREADABLE",
                &format!("the project could not be described: {error}"),
            );
        }
    };
    let mut ids: Vec<String> = Vec::new();
    let mut offset = 0usize;
    loop {
        let request = QueryEnvelope::media_list(
            described.summary.project_id,
            described.summary.project_instance_id,
            offset,
            or_core::MAX_MEDIA_PAGE_SIZE,
            None,
        );
        let Ok(ApplicationResponse::Query(result)) =
            surface.host.application(ApplicationRequest::Query(request))
        else {
            break;
        };
        let Some(page) = result.media_page else {
            break;
        };
        for item in &page.items {
            if let Some(asset_id) = item.asset_id()
                && !ids.iter().any(|seen| seen == asset_id)
            {
                ids.push(asset_id.to_owned());
            }
        }
        match page.next_offset {
            Some(next) if next > offset => offset = next,
            _ => break,
        }
    }
    let lines = or_core::credit_lines(ids.iter().map(String::as_str));
    Response::json(
        200,
        serde_json::json!({ "credits": lines })
            .to_string()
            .into_bytes(),
    )
}

fn preview_loudness(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(frames) = surface.frames.as_ref() else {
        return Response::error(
            503,
            "WEB_PREVIEW_ABSENT",
            "this host has no preview runtime to measure",
        );
    };
    // The default is the target the window defaults to, so a page that names nothing is
    // told about the same spec the window would offer.
    let target = match request.param("target") {
        Some(name) => match or_core::LoudnessTarget::parse(name) {
            Some(target) => target,
            None => {
                return Response::error(
                    400,
                    "WEB_INVALID_TARGET",
                    "target must be broadcast or streaming",
                );
            }
        },
        None => or_core::LoudnessTarget::default(),
    };
    match frames.loudness_correction(target) {
        Ok(correction) => Response::json(
            200,
            serde_json::json!({ "correction": correction.map(correction_json) })
                .to_string()
                .into_bytes(),
        ),
        Err(error) => Response::error(409, &error.code, &error.message),
    }
}

/// The bound for one export shape, or `null` when the shape cannot support one.
///
/// `null` is a real answer — an unknown duration cannot be bounded, and "looks like 0 bytes"
/// is worse than nothing — so it is answered as JSON `null` rather than as a refusal.
fn export_size_bound(request: &Request) -> Response {
    let number = |name: &str| {
        request
            .param(name)
            .and_then(|value| value.parse::<u64>().ok())
    };
    let (Some(width), Some(height), Some(frames), Some(numerator), Some(denominator)) = (
        number("width"),
        number("height"),
        number("frames"),
        number("frame_rate_numerator"),
        number("frame_rate_denominator"),
    ) else {
        return Response::error(
            400,
            "WEB_INVALID_SHAPE",
            "width, height, frames and both frame-rate numbers are required whole numbers",
        );
    };
    let Some(profile) = request.param("profile") else {
        return Response::error(400, "WEB_INVALID_SHAPE", "profile is required");
    };
    let Some(profile) = or_core::ExportProfile::parse(profile) else {
        return Response::error(
            400,
            "WEB_INVALID_PROFILE",
            "profile must be one of mp4, webm, ffv1, wav or png",
        );
    };
    let bound = or_core::export_size_bound(
        profile,
        width as u32,
        height as u32,
        or_core::ExportQuality::parse(request.param("quality").unwrap_or("quality")),
        frames,
        numerator,
        denominator,
    );
    Response::json(
        200,
        serde_json::json!({ "bound": bound })
            .to_string()
            .into_bytes(),
    )
}

fn correction_json(correction: LoudnessCorrectionSnapshot) -> serde_json::Value {
    serde_json::json!({
        "target": correction.target.wire_name(),
        "measured_lufs": correction.measured_lufs,
        "distance_lu": correction.distance_lu,
        "gain_millidecibels": correction.gain_millidecibels,
        "clamped": correction.clamped,
        "limiter_engaged": correction.limiter_engaged,
        "actionable": correction.actionable,
        "summary": correction.summary,
    })
}

fn state_json(state: PreviewStateSnapshot) -> serde_json::Value {
    serde_json::json!({
        "position": {
            "numerator": state.position_numerator,
            "denominator": state.position_denominator,
        },
        "playing": state.playing,
        "width": state.width,
        "height": state.height,
        "generation": state.generation,
        "frame_sequence": state.frame_sequence,
        "carries_sound": state.carries_sound,
        "content_end": rational_json(state.content_end_numerator, state.content_end_denominator),
        "frame_rate": rational_json(state.frame_rate_numerator, state.frame_rate_denominator),
    })
}

/// Drives the transport from the page, and answers the state it produced.
fn preview_transport(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(frames) = surface.frames.as_ref() else {
        return Response::error(
            503,
            "WEB_PREVIEW_ABSENT",
            "this host has no preview runtime to drive",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(
            400,
            "WEB_INVALID_TRANSPORT",
            "the body must be a JSON object naming an action",
        );
    };
    let host_audio = body
        .get("host_audio")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true);
    let action = match body.get("action").and_then(serde_json::Value::as_str) {
        Some("play") => TransportAction::Play,
        Some("pause") => TransportAction::Pause,
        Some("seek") => {
            let Some(position) = body.get("position") else {
                return Response::error(400, "WEB_INVALID_TIME", "a seek needs a position");
            };
            let numerator = position
                .get("numerator")
                .and_then(serde_json::Value::as_i64);
            let denominator = position
                .get("denominator")
                .and_then(serde_json::Value::as_u64);
            let (Some(numerator), Some(denominator)) = (numerator, denominator) else {
                return Response::error(
                    400,
                    "WEB_INVALID_TIME",
                    "a seek needs an integer numerator and denominator",
                );
            };
            let Ok(denominator) = u32::try_from(denominator) else {
                return Response::error(
                    400,
                    "WEB_INVALID_TIME",
                    "the denominator must be a positive 32-bit value",
                );
            };
            TransportAction::Seek {
                numerator,
                denominator,
            }
        }
        Some("step") => TransportAction::Step {
            forward: body
                .get("forward")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
        },
        Some("speed") => {
            let Some(speed) = body.get("speed").and_then(serde_json::Value::as_f64) else {
                return Response::error(400, "WEB_INVALID_SPEED", "a speed change needs a number");
            };
            TransportAction::SetSpeed { speed }
        }
        _ => {
            return Response::error(
                400,
                "WEB_INVALID_TRANSPORT",
                "the action must be play, pause, seek, step or speed",
            );
        }
    };
    let driven = if !host_audio && action == TransportAction::Play {
        frames.play_muted()
    } else {
        frames.transport(action)
    };
    match driven {
        Ok(state) => Response::json(200, state_json(state).to_string().into_bytes()),
        Err(error) => Response::error(409, &error.code, &error.message),
    }
}

/// A window of the programme mix, for the browser's own audio sink.
///
/// The host mixes through the same path as preview playback and export; the
/// page asks for a bounded window so a long project is never held in memory.
fn preview_audio(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(frames) = surface.frames.as_ref() else {
        return Response::error(
            503,
            "WEB_PREVIEW_ABSENT",
            "this host has no preview runtime to mix audio with",
        );
    };
    let number = |name: &str| -> Option<i64> {
        request
            .param(name)
            .and_then(|value| value.parse::<i64>().ok())
    };
    let (
        Some(start_numerator),
        Some(start_denominator),
        Some(duration_numerator),
        Some(duration_denominator),
    ) = (
        number("start_numerator"),
        number("start_denominator"),
        number("duration_numerator"),
        number("duration_denominator"),
    )
    else {
        return Response::error(
            400,
            "WEB_INVALID_TIME",
            "start and duration numerators and denominators are required integers",
        );
    };
    if start_denominator <= 0
        || duration_denominator <= 0
        || duration_numerator <= 0
        || duration_numerator > duration_denominator * 60
    {
        return Response::error(
            400,
            "WEB_INVALID_TIME",
            "the window needs a positive duration and denominators, up to 60 seconds",
        );
    }
    match frames.audio_wav(
        start_numerator,
        start_denominator,
        duration_numerator,
        duration_denominator,
    ) {
        Ok(bytes) => {
            // A media element anchors to the host playhead by seeking inside the
            // WAV it fetched; without byte ranges the browser cannot seek and the
            // sound falls behind the picture for the whole window.
            let length = bytes.len() as u64;
            match request
                .header("range")
                .map(|header| parse_range(header, length))
            {
                None => Response::WithHeaders {
                    status: 200,
                    content_type: "audio/wav",
                    headers: vec![("Accept-Ranges", "bytes".to_owned())],
                    body: bytes,
                },
                Some(Ok(range)) => {
                    let start = range.start as usize;
                    let end = (range.end as usize + 1).min(bytes.len());
                    Response::WithHeaders {
                        status: 206,
                        content_type: "audio/wav",
                        headers: vec![
                            ("Accept-Ranges", "bytes".to_owned()),
                            (
                                "Content-Range",
                                format!("bytes {}-{}/{}", range.start, range.end, length),
                            ),
                        ],
                        body: bytes[start..end].to_vec(),
                    }
                }
                Some(Err(RangeError::Unsupported)) => Response::error(
                    416,
                    "WEB_RANGE_UNSUPPORTED",
                    "this surface serves one range at a time; retry without a multi-range header",
                ),
                Some(Err(RangeError::Malformed)) => Response::error(
                    400,
                    "WEB_RANGE_MALFORMED",
                    "the Range header is not a byte range",
                ),
                Some(Err(RangeError::Unsatisfiable)) => {
                    let body = serde_json::json!({
                        "code": "WEB_RANGE_UNSATISFIABLE",
                        "message": format!("the audio window is {length} bytes and the range is outside it"),
                    });
                    Response::WithHeaders {
                        status: 416,
                        content_type: "application/json; charset=utf-8",
                        headers: vec![("Content-Range", format!("bytes */{length}"))],
                        body: body.to_string().into_bytes(),
                    }
                }
            }
        }
        Err(error) => Response::error(503, &error.code, &error.message),
    }
}

/// An exact time as the page reads it: `{ "numerator": N, "denominator": D }`, or null.
fn rational_json(numerator: Option<i64>, denominator: Option<u32>) -> serde_json::Value {
    match (numerator, denominator) {
        (Some(numerator), Some(denominator)) => serde_json::json!({
            "numerator": numerator,
            "denominator": denominator,
        }),
        _ => serde_json::Value::Null,
    }
}

/// One frame of a transition, drawn through the application's own renderer.
///
/// The parameters are the window's own facts plus the box: which clip, which
/// join, how far into it (basis points), and the size the picker has room for. A
/// missing parameter is a 400 rather than a silent default, because a picker that
/// asked for nothing would be told a picture of some other join.
/// Measures a clip's motion and leaves the measurement behind as an edit.
///
/// The answer is a small JSON report rather than a body with a type, because the
/// walk's facts are eleven numbers and flags; the page hands them to the same
/// inspector the window fills, so a tracked clip looks the same on both surfaces.
fn preview_track(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(tracking) = &surface.tracking else {
        return Response::error(
            503,
            "WEB_TRACKING_UNAVAILABLE",
            "this build started no tracking walk to measure with",
        );
    };
    let Some(track_id) = request.param("track_id").filter(|id| !id.is_empty()) else {
        return Response::error(
            400,
            "WEB_INVALID_TRACKING",
            "the request names no track to measure",
        );
    };
    let Some(clip_id) = request.param("clip_id").filter(|id| !id.is_empty()) else {
        return Response::error(
            400,
            "WEB_INVALID_TRACKING",
            "the request names no clip to measure",
        );
    };
    let stabilise = match request.param("stabilise") {
        None => false,
        Some("true" | "1") => true,
        Some("false" | "0") => false,
        Some(_) => {
            return Response::error(
                400,
                "WEB_INVALID_TRACKING",
                "stabilise must be true or false",
            );
        }
    };
    let stride_frames = request
        .param("stride_frames")
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(1)
        .clamp(1, 240);
    match tracking.track(track_id, clip_id, stabilise, stride_frames) {
        Ok(report) => Response::json(200, report.to_string().into_bytes()),
        Err(error) => Response::error(409, &error.code, &error.message),
    }
}

fn preview_transition(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(transitions) = surface.transitions.as_ref() else {
        return Response::error(
            503,
            "WEB_TRANSITION_UNAVAILABLE",
            "this host has no renderer to draw a transition frame",
        );
    };
    let Some(track_id) = request.param("track_id").filter(|value| !value.is_empty()) else {
        return Response::error(400, "WEB_INVALID_TRANSITION", "track_id is required");
    };
    let Some(clip_id) = request.param("clip_id").filter(|value| !value.is_empty()) else {
        return Response::error(400, "WEB_INVALID_TRANSITION", "clip_id is required");
    };
    let Some(kind) = request.param("kind").filter(|value| !value.is_empty()) else {
        return Response::error(400, "WEB_INVALID_TRANSITION", "kind is required");
    };
    let progress_basis_points = request
        .param("progress_basis_points")
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(5_000)
        .min(10_000);
    let width = request
        .param("width")
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(192)
        .clamp(16, 512);
    let height = request
        .param("height")
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(108)
        .clamp(16, 512);
    match transitions.frame_png(
        track_id,
        clip_id,
        kind,
        progress_basis_points,
        width,
        height,
    ) {
        Ok(png) => Response::Body {
            status: 200,
            content_type: "image/png",
            body: png,
        },
        Err(error) => Response::error(409, &error.code, &error.message),
    }
}

/// Renders one frame through the application's preview runtime.
fn preview_frame(request: &Request, context: &Context) -> Response {
    let Some(numerator) = request
        .param("numerator")
        .and_then(|v| v.parse::<i64>().ok())
    else {
        return Response::error(
            400,
            "WEB_INVALID_TIME",
            "numerator and denominator are required integers",
        );
    };
    let Some(denominator) = request
        .param("denominator")
        .and_then(|v| v.parse::<i64>().ok())
    else {
        return Response::error(400, "WEB_INVALID_TIME", "the time has no denominator");
    };
    if denominator <= 0 {
        return Response::error(400, "WEB_INVALID_TIME", "the denominator must be positive");
    }
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(frames) = surface.frames.as_ref() else {
        return Response::error(
            503,
            "WEB_PREVIEW_UNAVAILABLE",
            "this host has no preview runtime to render a frame",
        );
    };
    let max_width = request
        .param("max_width")
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(1280)
        .clamp(64, 3840);
    match frames.frame_png(FrameRequest {
        numerator,
        denominator,
        max_width,
    }) {
        Ok(png) => Response::Body {
            status: 200,
            content_type: "image/png",
            body: png,
        },
        Err(error) => Response::error(409, &error.code, &error.message),
    }
}

/// Writes the event stream until the client goes away.
fn write_events(
    _request: &Request,
    context: &Context,
    writer: &mut TcpStream,
) -> std::io::Result<()> {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(error) => return write_response(writer, error, true),
    };
    let receiver = match surface.host.subscribe_events() {
        Ok(receiver) => receiver,
        Err(error) => {
            let response = host_error(error);
            return write_response(writer, response, true);
        }
    };
    writer.write_all(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
    )?;
    writer.flush()?;
    // A comment frame tells the browser the stream is open before the first
    // edit, so a reconnect is not mistaken for a silent failure.
    writer.write_all(b": connected\r\n\r\n")?;
    writer.flush()?;
    while !context.stopping.load(Ordering::SeqCst) {
        match receiver.recv_timeout(Duration::from_millis(250)) {
            Ok(event) => {
                let kind = match event.kind {
                    ProjectHostEventKind::ProjectChanged => "project_changed",
                    ProjectHostEventKind::ProjectSaved => "project_saved",
                    ProjectHostEventKind::SessionClosing => "session_closing",
                };
                let payload = serde_json::json!({
                    "sequence": event.sequence,
                    "kind": kind,
                    "project_revision": event.project_revision,
                    "dirty": event.dirty,
                });
                if write!(writer, "event: {kind}\r\ndata: {payload}\r\n\r\n").is_err() {
                    return Ok(());
                }
                if writer.flush().is_err() {
                    return Ok(());
                }
                if event.kind == ProjectHostEventKind::SessionClosing {
                    return Ok(());
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
    Ok(())
}

/// Serves one file from a staged web build, or `None` when it is not a servable path.
///
/// A browser build is a directory of static files (`index.html`, `main.dart.js`,
/// `canvaskit/…`), so the whole route is one lookup. The path is decoded and
/// refused rather than normalised: `..` in a request means the browser asked for a
/// file outside the build, and answering it with the nearest thing it could find
/// would serve a person's home directory.
fn static_file(root: &std::path::Path, path: &str) -> Option<Response> {
    let relative = if path == "/" {
        "index.html".to_owned()
    } else {
        path.trim_start_matches('/').to_owned()
    };
    let decoded = crate::http::percent_decode(&relative);
    let mut file = root.to_path_buf();
    for segment in decoded.split('/') {
        if segment.is_empty()
            || segment == "."
            || segment == ".."
            || segment.contains('\\')
            || segment.contains('\0')
        {
            return None;
        }
        file.push(segment);
    }
    let bytes = std::fs::read(&file).ok()?;
    let cache = if file
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            name.ends_with(".html") || name.ends_with(".js") || name.ends_with(".json")
        }) {
        // A new build must reach a reloaded page on the next request; the service
        // worker and `main.dart.js` are the two that decide which build runs.
        "no-cache"
    } else {
        "public, max-age=3600"
    };
    Some(Response::WithHeaders {
        status: 200,
        content_type: content_type_for(&decoded),
        headers: vec![("Cache-Control", cache.to_owned())],
        body: bytes,
    })
}

/// The three files the browser is served. They are embedded in the binary: a
/// page that had to be found on disk would fail after packaging.
mod assets {
    use crate::http::Response;

    const INDEX: &str = include_str!("../assets/index.html");
    const CSS: &str = include_str!("../assets/app.css");
    const JS: &str = include_str!("../assets/app.js");

    pub fn html() -> Response {
        Response::Body {
            status: 200,
            content_type: "text/html; charset=utf-8",
            body: INDEX.as_bytes().to_vec(),
        }
    }

    pub fn css() -> Response {
        Response::Body {
            status: 200,
            content_type: "text/css; charset=utf-8",
            body: CSS.as_bytes().to_vec(),
        }
    }

    pub fn js() -> Response {
        Response::Body {
            status: 200,
            content_type: "text/javascript; charset=utf-8",
            body: JS.as_bytes().to_vec(),
        }
    }
}

#[cfg(test)]
mod directory_archive_tests {
    use super::{Response, archive_export_directory};
    use std::io::Read;

    #[test]
    fn an_export_folder_streams_as_one_zip() {
        let root = std::env::temp_dir().join(format!("or-zip-test-{}", std::process::id()));
        let folder = root.join("Sequence");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(folder.join("nested")).unwrap();
        std::fs::write(folder.join("a.png"), b"one").unwrap();
        std::fs::write(folder.join("nested").join("b.txt"), b"two").unwrap();

        let response = archive_export_directory(&folder).expect("archive");
        let Response::Reader {
            status,
            content_type,
            headers,
            length,
            mut body,
        } = response
        else {
            panic!("expected streaming response");
        };
        assert_eq!(status, 200);
        assert_eq!(content_type, "application/zip");
        assert_eq!(
            headers,
            vec![(
                "Content-Disposition",
                "attachment; filename=\"Sequence.zip\"".to_owned(),
            )]
        );

        let mut bytes = Vec::new();
        body.read_to_end(&mut bytes).unwrap();
        assert_eq!(length, bytes.len() as u64);
        let archive = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
        let mut names = Vec::new();
        for index in 0..archive.len() {
            let name = archive.name_for_index(index).unwrap().unwrap().into_owned();
            names.push(name);
        }
        names.sort();
        assert_eq!(
            names,
            vec![
                "Sequence/a.png".to_owned(),
                "Sequence/nested/b.txt".to_owned(),
            ]
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
