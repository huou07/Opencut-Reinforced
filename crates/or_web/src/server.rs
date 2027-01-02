//! The listening socket, the route table and the connection loop.

use std::collections::HashMap;
use std::fmt;
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, UNIX_EPOCH};

use or_core::{
    ApplicationRequest, ApplicationResponse, MediaSourceRef, QueryEnvelope, QueryResult,
    RecoveryApplyOutcome, RecoveryConflictReason, RecoveryInspection, apply_project_recovery,
    discard_project_recovery, inspect_project_recovery,
};
use or_ipc::{ProjectHostEventKind, SharedProjectHost};
use std::str::FromStr;

use crate::assistant::AssistantService;
use crate::http::{
    READ_TIMEOUT, RangeError, Request, RequestError, Response, content_type_for, copy_body_to,
    parse_range, read_body, read_head, write_response,
};

/// A process-wide change stamp for the shared desktop/Web workspace.
///
/// Both UIs live in the same process: the desktop window writes the workspace
/// through the Rust bridge and the server mutates the same canonical tabs and
/// recent-project files. Incrementing this stamp lets open SSE streams announce
/// `workspace_changed` without any browser polling.
static WORKSPACE_GENERATION: AtomicU64 = AtomicU64::new(1);

/// Announces that tabs, the active project or recent projects changed.
pub fn notify_workspace_changed() {
    WORKSPACE_GENERATION.fetch_add(1, Ordering::SeqCst);
}

/// The latest workspace change stamp.
pub fn workspace_generation() -> u64 {
    WORKSPACE_GENERATION.load(Ordering::SeqCst)
}

/// How the server is reached.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WebServerConfig {
    /// The interface to bind: `127.0.0.1`, `auto` (loopback plus named VPN
    /// interfaces of this host), or an explicit address list from `OR_WEB_BIND`.
    /// A wildcard (`0.0.0.0`, `::`) is always refused — the surface, assistant
    /// and shell API must never be reachable straight from the LAN.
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
        // Loopback only unless the caller asks for the safe `auto` set or names
        // interfaces explicitly. Wildcard binds need an explicit opt-in.
        Self {
            host: "127.0.0.1".to_owned(),
            port: 8737,
            bundle: None,
        }
    }
}

/// The IPv4 addresses of active VPN interfaces on this Linux host.
///
/// Only point-to-point/VPN interface names are selected; LAN, Wi-Fi, docker
/// bridges and loopback are deliberately excluded.
pub fn vpn_ipv4_addresses() -> Vec<IpAddr> {
    or_platform::host().vpn_ipv4_addresses()
}

/// The safe default bind list: loopback plus every active VPN IPv4 address.
pub fn default_web_bind_addresses() -> Vec<IpAddr> {
    let mut addresses = vec![IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)];
    for address in vpn_ipv4_addresses() {
        if !addresses.contains(&address) {
            addresses.push(address);
        }
    }
    addresses
}

/// Whether `address` is a permitted bind target on this host.
///
/// Permitted: loopback (`127.0.0.0/8`, `::1`), an unspecified-for-binding
/// loopback alias, or an IPv4 address currently assigned to a named VPN/tunnel
/// interface of this host (the adapter's `vpn_ipv4_addresses()` — `wg*`,
/// `tun*`, `tailscale*`, `zt*`, `ipsec*` on Linux; explicitly named ones on
/// macOS, never system `utun*`). Anything else — a LAN address, a public
/// address, a Docker bridge or a link-local address — is refused, because the
/// embedded surface, the Assistant host API and the shell API must never be
/// reachable straight from the LAN or the internet. The rule is about the
/// address the OS actually assigned to a VPN interface, not a hardcoded IP
/// range or interface name.
fn bind_address_is_permitted(address: IpAddr, vpn_interfaces: &[IpAddr]) -> bool {
    address.is_loopback() || vpn_interfaces.contains(&address)
}

/// Resolves `WebServerConfig::host` into concrete bind addresses.
///
/// `auto` selects loopback plus active VPN interfaces (or `OR_WEB_BIND` when
/// set; a literal `auto` in that variable means the same as unset). Every
/// listed address must be a [permitted](bind_address_is_permitted) target: a
/// wildcard (`0.0.0.0`, `::`) and any address that is not loopback or an
/// address of a named VPN interface on this host is refused, including one
/// typed into `OR_WEB_BIND`. Remote access is loopback plus the host's named
/// VPN interfaces (the Linux `wg*`/`tun*` relay) or an explicit VPN address.
pub fn resolve_web_bind_addresses(host: &str) -> Result<Vec<IpAddr>, WebServerError> {
    let raw = host.trim();
    let env_bind = std::env::var("OR_WEB_BIND")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("auto"));
    let entries: Vec<String> = if raw.is_empty() || raw.eq_ignore_ascii_case("auto") {
        if let Some(env_bind) = env_bind {
            env_bind
                .split([',', ' ', ';'])
                .map(str::trim)
                .filter(|entry| !entry.is_empty())
                .map(str::to_owned)
                .collect()
        } else {
            return Ok(default_web_bind_addresses());
        }
    } else {
        raw.split([',', ' ', ';'])
            .map(str::trim)
            .filter(|entry| !entry.is_empty())
            .map(str::to_owned)
            .collect()
    };
    if entries.is_empty() {
        return Err(WebServerError::InvalidAddress(host.to_owned()));
    }
    let vpn_interfaces = vpn_ipv4_addresses();
    let mut addresses = Vec::new();
    for entry in entries {
        let address: IpAddr = entry
            .parse()
            .map_err(|_| WebServerError::InvalidAddress(entry.clone()))?;
        if address.is_unspecified() {
            return Err(WebServerError::InvalidAddress(format!(
                "{address} (a wildcard bind is refused: the web surface, assistant and shell API must never be exposed on the LAN; use 127.0.0.1, 'auto' for loopback plus named VPN interfaces, or an explicit VPN address)"
            )));
        }
        if !bind_address_is_permitted(address, &vpn_interfaces) {
            return Err(WebServerError::InvalidAddress(format!(
                "{address} (refused: only loopback and this host's named VPN interface addresses may be bound; the web surface, assistant and shell API are never opened to the LAN or the internet)"
            )));
        }
        if !addresses.contains(&address) {
            addresses.push(address);
        }
    }
    Ok(addresses)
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
    /// Downloads and installs a model on the host itself.
    ///
    /// A browser cannot write the host's model destination, so the page asks
    /// the host to run the same begin/verify/finish lifecycle the desktop
    /// performs in Dart.
    fn host_download(&self, model_id: &str) -> Result<serde_json::Value, FrameError> {
        let _ = model_id;
        Err(FrameError {
            code: "TRANSCRIPTION_UNAVAILABLE".to_owned(),
            message: "this surface cannot download a speech model on the host".to_owned(),
        })
    }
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
    /// The optional local AI models (matting, beats) and their installed state.
    fn ai_model_catalog(&self) -> Result<serde_json::Value, FrameError> {
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot manage local AI models".to_owned(),
        })
    }

    /// Installs one local AI model from a file on the host.
    fn install_ai_model(
        &self,
        model_id: &str,
        source_path: &str,
    ) -> Result<serde_json::Value, FrameError> {
        let _ = (model_id, source_path);
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot install local AI models".to_owned(),
        })
    }

    /// Removes one installed local AI model.
    fn remove_ai_model(&self, model_id: &str) -> Result<serde_json::Value, FrameError> {
        let _ = model_id;
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot remove local AI models".to_owned(),
        })
    }

    /// Downloads one model whose catalog `source` is a direct file URL, verifies
    /// it and installs it into the managed store (the one-click path for the
    /// matting models; the beat model stays install-from-file).
    fn download_ai_model(&self, model_id: &str) -> Result<serde_json::Value, FrameError> {
        let _ = model_id;
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot download local AI models".to_owned(),
        })
    }

    /// Project lookup tables stored beside the open project.
    fn list_luts(&self) -> Result<serde_json::Value, FrameError> {
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot list lookup tables".to_owned(),
        })
    }

    fn import_lut(&self, path: &str, name: &str) -> Result<serde_json::Value, FrameError> {
        let _ = (path, name);
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot import lookup tables".to_owned(),
        })
    }

    fn remove_lut(&self, name: &str) -> Result<serde_json::Value, FrameError> {
        let _ = name;
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot remove lookup tables".to_owned(),
        })
    }

    /// Saved transition presets, shared with the desktop window's store.
    fn list_transition_presets(&self) -> Result<serde_json::Value, FrameError> {
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot list transition presets".to_owned(),
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn save_transition_preset(
        &self,
        track_id: &str,
        clip_id: &str,
        name: &str,
        outgoing: bool,
        licence: &str,
        author: &str,
        origin: &str,
        source: &str,
    ) -> Result<serde_json::Value, FrameError> {
        let _ = (
            track_id, clip_id, name, outgoing, licence, author, origin, source,
        );
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot save transition presets".to_owned(),
        })
    }

    fn delete_transition_preset(&self, name: &str) -> Result<serde_json::Value, FrameError> {
        let _ = name;
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot delete transition presets".to_owned(),
        })
    }

    /// Reads the timing, loop and transparency facts of a GIF on the host.
    fn inspect_gif(&self, source: &str) -> Result<serde_json::Value, FrameError> {
        let _ = source;
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot inspect GIF files".to_owned(),
        })
    }

    /// Converts a GIF on the host into an ordinary project-owned video.
    #[allow(clippy::too_many_arguments)]
    fn convert_gif(
        &self,
        source: &str,
        width: Option<u32>,
        height: Option<u32>,
        fps: Option<u32>,
        loops: u32,
        format: &str,
        background_rgb: &[u8],
        quality: Option<&str>,
    ) -> Result<serde_json::Value, FrameError> {
        let _ = (
            source,
            width,
            height,
            fps,
            loops,
            format,
            background_rgb,
            quality,
        );
        Err(FrameError {
            code: "WEB_PROJECT_ACTION_UNSUPPORTED".to_owned(),
            message: "this surface cannot convert GIF files".to_owned(),
        })
    }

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

    /// The export capability measured by the host process, as the JSON body of
    /// `GET /api/export/capabilities`.
    ///
    /// The default refuses honestly: `or_web` owns the HTTP shape, while the
    /// application crate owns the encoder probe and the same
    /// `describe_export_capability` call the desktop bridge exposes.
    fn export_capabilities(&self) -> Result<serde_json::Value, FrameError> {
        Err(FrameError {
            code: "WEB_EXPORT_CAPABILITIES_UNSUPPORTED".to_owned(),
            message: "this surface cannot describe the host's export encoders".to_owned(),
        })
    }

    /// The host process's frozen machine profile, as the JSON body of
    /// `GET /api/machine/profile`. The page reads the same facts the desktop
    /// window gets over FFI: CPU, GPUs, chosen render/encode lanes, session
    /// and environment. Read-only and cached once per browser session.
    fn machine_profile(&self) -> Result<serde_json::Value, FrameError> {
        Err(FrameError {
            code: "WEB_MACHINE_PROFILE_UNSUPPORTED".to_owned(),
            message: "this surface cannot describe this machine".to_owned(),
        })
    }

    /// The host's bundled and user-installed runtime facts, for the Web
    /// Resources and External tools panels (`GET /api/runtime`).
    fn runtime_snapshot(&self) -> Result<serde_json::Value, FrameError> {
        Err(FrameError {
            code: "WEB_RUNTIME_UNSUPPORTED".to_owned(),
            message: "this surface cannot inspect the host's runtime".to_owned(),
        })
    }

    /// Downloads and installs the pinned speech runtime on the host.
    fn install_speech_runtime(&self) -> Result<serde_json::Value, FrameError> {
        Err(FrameError {
            code: "WEB_RUNTIME_UNSUPPORTED".to_owned(),
            message: "this surface cannot install the speech runtime".to_owned(),
        })
    }

    /// Copies a host folder into the user speech-runtime folder.
    fn add_speech_runtime_files(&self, source: &str) -> Result<serde_json::Value, FrameError> {
        let _ = source;
        Err(FrameError {
            code: "WEB_RUNTIME_UNSUPPORTED".to_owned(),
            message: "this surface cannot add speech runtime files".to_owned(),
        })
    }

    /// Removes the files recorded by a host speech-runtime install.
    fn remove_speech_runtime(&self) -> Result<serde_json::Value, FrameError> {
        Err(FrameError {
            code: "WEB_RUNTIME_UNSUPPORTED".to_owned(),
            message: "this surface cannot remove the speech runtime".to_owned(),
        })
    }

    /// The host's measured performance report (CPU/GPU/encoders/decoders/plans).
    fn performance_report(&self) -> Result<serde_json::Value, FrameError> {
        Err(FrameError {
            code: "WEB_PERFORMANCE_UNSUPPORTED".to_owned(),
            message: "this surface cannot describe host performance".to_owned(),
        })
    }

    /// The encoding plan for one performance profile on the host.
    fn encoding_plan(
        &self,
        profile: &str,
        preferred_h264_encoder: Option<&str>,
    ) -> Result<serde_json::Value, FrameError> {
        let _ = (profile, preferred_h264_encoder);
        Err(FrameError {
            code: "WEB_PERFORMANCE_UNSUPPORTED".to_owned(),
            message: "this surface cannot resolve host encoding plans".to_owned(),
        })
    }

    /// Stores the host graphics backend preference for the next start.
    fn set_graphics_preference(&self, backend: &str) -> Result<serde_json::Value, FrameError> {
        let _ = backend;
        Err(FrameError {
            code: "WEB_PERFORMANCE_UNSUPPORTED".to_owned(),
            message: "this surface cannot change host graphics preferences".to_owned(),
        })
    }

    /// Global host AI model catalog (independent of the open project).
    fn ai_models_catalog(&self) -> Result<serde_json::Value, FrameError> {
        Err(FrameError {
            code: "WEB_AI_MODELS_UNSUPPORTED".to_owned(),
            message: "this surface cannot manage host local AI models".to_owned(),
        })
    }

    fn install_ai_model(
        &self,
        model_id: &str,
        source_path: &str,
    ) -> Result<serde_json::Value, FrameError> {
        let _ = (model_id, source_path);
        Err(FrameError {
            code: "WEB_AI_MODELS_UNSUPPORTED".to_owned(),
            message: "this surface cannot install host local AI models".to_owned(),
        })
    }

    fn remove_ai_model(&self, model_id: &str) -> Result<serde_json::Value, FrameError> {
        let _ = model_id;
        Err(FrameError {
            code: "WEB_AI_MODELS_UNSUPPORTED".to_owned(),
            message: "this surface cannot remove host local AI models".to_owned(),
        })
    }

    fn download_ai_model(&self, model_id: &str) -> Result<serde_json::Value, FrameError> {
        let _ = model_id;
        Err(FrameError {
            code: "WEB_AI_MODELS_UNSUPPORTED".to_owned(),
            message: "this surface cannot download host local AI models".to_owned(),
        })
    }

    /// Global companion-tool catalog, run state and jobs on the host.
    fn companion_tools(&self) -> Result<serde_json::Value, FrameError> {
        Err(FrameError {
            code: "WEB_COMPANION_UNSUPPORTED".to_owned(),
            message: "this surface cannot list companion tools".to_owned(),
        })
    }

    fn check_companion_tool(&self, id: &str) -> Result<serde_json::Value, FrameError> {
        let _ = id;
        Err(FrameError {
            code: "WEB_COMPANION_UNSUPPORTED".to_owned(),
            message: "this surface cannot check companion tools".to_owned(),
        })
    }

    fn launch_companion_tool(&self, id: &str) -> Result<serde_json::Value, FrameError> {
        let _ = id;
        Err(FrameError {
            code: "WEB_COMPANION_UNSUPPORTED".to_owned(),
            message: "this surface cannot launch companion tools".to_owned(),
        })
    }

    fn companion_runs(&self) -> Result<serde_json::Value, FrameError> {
        Err(FrameError {
            code: "WEB_COMPANION_UNSUPPORTED".to_owned(),
            message: "this surface cannot read companion runs".to_owned(),
        })
    }

    fn start_companion_job(
        &self,
        request: &serde_json::Value,
    ) -> Result<serde_json::Value, FrameError> {
        let _ = request;
        Err(FrameError {
            code: "WEB_COMPANION_UNSUPPORTED".to_owned(),
            message: "this surface cannot start companion jobs".to_owned(),
        })
    }

    fn stop_companion_job(&self, id: &str) -> Result<serde_json::Value, FrameError> {
        let _ = id;
        Err(FrameError {
            code: "WEB_COMPANION_UNSUPPORTED".to_owned(),
            message: "this surface cannot stop companion jobs".to_owned(),
        })
    }

    fn describe_companion_input(
        &self,
        id: &str,
        input_path: &str,
    ) -> Result<serde_json::Value, FrameError> {
        let _ = (id, input_path);
        Err(FrameError {
            code: "WEB_COMPANION_UNSUPPORTED".to_owned(),
            message: "this surface cannot describe companion input".to_owned(),
        })
    }

    fn run_companion_setup(&self, id: &str, remove: bool) -> Result<serde_json::Value, FrameError> {
        let _ = (id, remove);
        Err(FrameError {
            code: "WEB_COMPANION_UNSUPPORTED".to_owned(),
            message: "this surface cannot run companion setup".to_owned(),
        })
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

/// Remote preview data-saver presets.
///
/// The number is the frame's short side (height for landscape, width for
/// portrait), so the aspect ratio is preserved on both orientations and
/// 16:9 maps to 256x144, 640x360, 1280x720 and 1920x1080. A preset never
/// upscales a smaller source.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum PreviewPreset {
    P144,
    P360,
    P720,
    P1080,
}

impl PreviewPreset {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "144p" => Some(Self::P144),
            "360p" => Some(Self::P360),
            "720p" => Some(Self::P720),
            "1080p" => Some(Self::P1080),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::P144 => "144p",
            Self::P360 => "360p",
            Self::P720 => "720p",
            Self::P1080 => "1080p",
        }
    }

    pub const fn short_side(self) -> u32 {
        match self {
            Self::P144 => 144,
            Self::P360 => 360,
            Self::P720 => 720,
            Self::P1080 => 1080,
        }
    }

    /// The JPEG quality used for this preset.
    pub const fn jpeg_quality(self) -> u8 {
        match self {
            Self::P144 => 38,
            Self::P360 => 45,
            Self::P720 => 52,
            Self::P1080 => 60,
        }
    }

    /// The most frames per second this preset delivers while playing.
    pub const fn max_fps(self) -> u32 {
        match self {
            Self::P144 => 12,
            Self::P360 => 24,
            Self::P720 => 24,
            Self::P1080 => 24,
        }
    }
}

/// The browser's requested compressed preview audio tier.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum PreviewAudioQuality {
    Low,
    Saver,
    Standard,
}

impl PreviewAudioQuality {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "low" => Some(Self::Low),
            "saver" => Some(Self::Saver),
            "standard" => Some(Self::Standard),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Saver => "saver",
            Self::Standard => "standard",
        }
    }

    pub const fn encoding(self) -> PreviewAudioEncoding {
        match self {
            Self::Low => PreviewAudioEncoding {
                quality: self,
                bitrate_kbps: 24,
                channels: 1,
                sample_rate: 48_000,
            },
            Self::Saver => PreviewAudioEncoding {
                quality: self,
                bitrate_kbps: 48,
                channels: 2,
                sample_rate: 48_000,
            },
            Self::Standard => PreviewAudioEncoding {
                quality: self,
                bitrate_kbps: 112,
                channels: 2,
                sample_rate: 48_000,
            },
        }
    }
}

/// One concrete WebM/Opus preview audio encoding.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct PreviewAudioEncoding {
    pub quality: PreviewAudioQuality,
    pub bitrate_kbps: u32,
    pub channels: u16,
    pub sample_rate: u32,
}

impl Default for PreviewAudioEncoding {
    fn default() -> Self {
        PreviewAudioQuality::Standard.encoding()
    }
}

impl PreviewAudioEncoding {
    pub const fn bitrate_bps(self) -> u32 {
        self.bitrate_kbps * 1_000
    }

    /// Cache-key component naming the quality and every parameter that changes
    /// the encoded bytes, so a 24 kbps mono window can never answer a 112 kbps
    /// stereo request (or the reverse).
    pub fn cache_key(self) -> String {
        format!(
            "{}:{}:{}:{}",
            self.quality.as_str(),
            self.bitrate_kbps,
            self.channels,
            self.sample_rate
        )
    }
}

/// One preview frame, as the browser asks for it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FrameRequest {
    /// The timeline time as an exact rational.
    pub numerator: i64,
    pub denominator: i64,
    /// The widest the frame may be, so a phone does not receive a 4K PNG.
    pub max_width: u32,
    /// The remote data-saver preset, when the page asked for one.
    pub preset: Option<PreviewPreset>,
}

/// One encoded preview frame and the facts the client display reports.
#[derive(Clone, Debug)]
pub struct FrameReply {
    pub bytes: Vec<u8>,
    pub content_type: &'static str,
    pub width: u32,
    pub height: u32,
    pub frame_sequence: u64,
    pub cached: bool,
}

/// One encoded preview frame whose bytes are shared with the relay's cache.
pub struct SharedFrameReply {
    pub bytes: Arc<Vec<u8>>,
    pub content_type: &'static str,
    pub width: u32,
    pub height: u32,
    pub frame_sequence: u64,
    pub cached: bool,
}

/// One transport tick plus the encoded picture for it, from one request.
///
/// Browser playback used to read `/api/preview/state`, post `/api/preview/tick`
/// and fetch `/api/preview/frame` as separate requests. The state is small, but
/// the round trips serialised the picture behind the clock and doubled the HTTP
/// work per frame. The combined reply carries the same facts the page needs and
/// the preset image in one response.
#[derive(Clone, Debug)]
pub struct TickFrameReply {
    pub state: PreviewStateSnapshot,
    pub frame: FrameReply,
}

/// A combined tick/frame reply whose picture is shared with the frame cache.
pub struct SharedTickFrameReply {
    pub state: PreviewStateSnapshot,
    pub frame: SharedFrameReply,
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
    /// Renders one legacy PNG frame. Rendering is runtime activity: it must not
    /// change the project revision or write a history entry.
    fn frame_png(&self, request: FrameRequest) -> Result<Vec<u8>, FrameError>;

    /// Renders one frame with its encoding metadata.
    ///
    /// The default keeps every test harness that only implements [`Self::frame_png`]
    /// working: a preset request is reported as JPEG, a legacy one as PNG.
    fn frame(&self, request: FrameRequest) -> Result<FrameReply, FrameError> {
        let bytes = self.frame_png(request)?;
        Ok(FrameReply {
            bytes,
            content_type: if request.preset.is_some() {
                "image/jpeg"
            } else {
                "image/png"
            },
            width: 0,
            height: 0,
            frame_sequence: 0,
            cached: false,
        })
    }

    /// Renders one frame, keeping cached bytes shared instead of copying them.
    ///
    /// The default wraps [`Self::frame`] for harnesses that only implement it; the
    /// production relay shares its cache entry directly so a cache hit writes the
    /// same buffer to the socket with no full-frame allocation.
    fn frame_shared(&self, request: FrameRequest) -> Result<SharedFrameReply, FrameError> {
        let frame = self.frame(request)?;
        Ok(SharedFrameReply {
            bytes: Arc::new(frame.bytes),
            content_type: frame.content_type,
            width: frame.width,
            height: frame.height,
            frame_sequence: frame.frame_sequence,
            cached: frame.cached,
        })
    }

    /// Announces which preset the Web viewer is asking for before a transport
    /// or render call, so the runtime can choose a Web-sized frame when Desktop
    /// is not actively viewing.
    fn note_web_preview(&self, _preset: Option<PreviewPreset>) {}

    /// Flushes opt-in render stage timings after one Web frame when
    /// `OR_RENDER_TRACE=1` is set. A no-op otherwise.
    fn trace_web_frame(&self, _label: &str) {}

    /// Advances the runtime and returns the encoded picture for the new snapshot.
    ///
    /// The default keeps frame-only harnesses working: it asks each existing
    /// door in order. The production relay overrides this with one call into the
    /// shared runtime so no second state read or extra round trip sits between
    /// the tick and the picture.
    fn tick_frame(
        &self,
        preset: Option<PreviewPreset>,
        max_width: u32,
    ) -> Result<TickFrameReply, FrameError> {
        let state = self.tick()?;
        let frame = self.frame(FrameRequest {
            numerator: state.position_numerator,
            denominator: i64::from(state.position_denominator),
            max_width,
            preset,
        })?;
        Ok(TickFrameReply { state, frame })
    }

    /// Shared-buffer form of [`Self::tick_frame`].
    fn tick_frame_shared(
        &self,
        preset: Option<PreviewPreset>,
        max_width: u32,
    ) -> Result<SharedTickFrameReply, FrameError> {
        let reply = self.tick_frame(preset, max_width)?;
        Ok(SharedTickFrameReply {
            state: reply.state,
            frame: SharedFrameReply {
                bytes: Arc::new(reply.frame.bytes),
                content_type: reply.frame.content_type,
                width: reply.frame.width,
                height: reply.frame.height,
                frame_sequence: reply.frame.frame_sequence,
                cached: reply.frame.cached,
            },
        })
    }

    /// Runs one transport action and captures its picture as one transaction.
    ///
    /// Production serialises the pair so two concurrent seek requests cannot
    /// publish between one request's seek and its capture. Default keeps
    /// frame-only harnesses working with the two existing calls.
    fn seek_frame_shared(
        &self,
        action: TransportAction,
        preset: Option<PreviewPreset>,
        max_width: u32,
    ) -> Result<SharedTickFrameReply, FrameError> {
        let state = self.transport(action)?;
        let frame = self.frame_shared(FrameRequest {
            numerator: state.position_numerator,
            denominator: i64::from(state.position_denominator),
            max_width,
            preset,
        })?;
        Ok(SharedTickFrameReply { state, frame })
    }

    /// What the runtime is showing right now, or `None` when it has published nothing.
    ///
    /// Defaulted rather than required: a test harness that only answers frames does not
    /// have a transport, and \`/api/preview/state\` says "not ready" for it instead of
    /// demanding a second implementation from every caller.
    fn state(&self) -> Option<PreviewStateSnapshot> {
        None
    }

    /// Advances playback and renders the next due preview frame.
    ///
    /// The page reads [`Self::state`] to follow the host clock and posts here while
    /// playing, so a slow render does not block the state read. Defaulted to the
    /// current state for harnesses that only answer frames.
    fn tick(&self) -> Result<PreviewStateSnapshot, FrameError> {
        self.state().ok_or_else(|| FrameError {
            code: "WEB_PREVIEW_NOT_READY".to_owned(),
            message: "the runtime has not published a frame yet".to_owned(),
        })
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

    /// Compressed preview audio (WebM/Opus). The default refuses so callers fall
    /// back to the compatible WAV window.
    fn audio_opus(
        &self,
        _start_numerator: i64,
        _start_denominator: i64,
        _duration_numerator: i64,
        _duration_denominator: i64,
    ) -> Result<Vec<u8>, FrameError> {
        Err(FrameError {
            code: "WEB_AUDIO_OPUS_UNSUPPORTED".to_owned(),
            message: "this surface cannot encode Opus preview audio".to_owned(),
        })
    }

    /// Compressed preview audio at an explicit WebM/Opus tier.
    ///
    /// Defaults to the legacy [`Self::audio_opus`] entry point so harnesses
    /// written before quality tiers keep answering without a second method.
    fn audio_opus_with_encoding(
        &self,
        start_numerator: i64,
        start_denominator: i64,
        duration_numerator: i64,
        duration_denominator: i64,
        _encoding: PreviewAudioEncoding,
    ) -> Result<Vec<u8>, FrameError> {
        self.audio_opus(
            start_numerator,
            start_denominator,
            duration_numerator,
            duration_denominator,
        )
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
    addresses: Vec<SocketAddr>,
    stopping: Arc<AtomicBool>,
    workers: Vec<JoinHandle<()>>,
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
        let bind_ips = resolve_web_bind_addresses(&config.host)?;
        let mut listeners = Vec::new();
        let mut actual_port = config.port;
        for (index, ip) in bind_ips.iter().enumerate() {
            let port = if index == 0 { config.port } else { actual_port };
            let listener =
                TcpListener::bind(SocketAddr::new(*ip, port)).map_err(WebServerError::Bind)?;
            if index == 0 {
                actual_port = listener.local_addr().map_err(WebServerError::Bind)?.port();
            }
            listeners.push(listener);
        }
        let addresses: Vec<SocketAddr> = listeners
            .iter()
            .map(|listener| listener.local_addr().map_err(WebServerError::Bind))
            .collect::<Result<_, _>>()?;
        let address = *addresses
            .first()
            .ok_or_else(|| WebServerError::InvalidAddress(config.host.clone()))?;
        let stopping = Arc::new(AtomicBool::new(false));
        let connections = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let context = Arc::new(Context {
            projects,
            stopping: Arc::clone(&stopping),
            bundle: config.bundle.clone(),
            exports: std::sync::Mutex::new(std::collections::VecDeque::new()),
            uploads: std::sync::Mutex::new(HashMap::new()),
            assistant: crate::assistant::shared_assistant_service(),
            audio_cache: std::sync::Mutex::new(AudioWindowCache::default()),
        });
        let mut workers = Vec::new();
        for listener in listeners {
            let worker_stopping = Arc::clone(&stopping);
            let worker_connections = Arc::clone(&connections);
            let worker_context = Arc::clone(&context);
            let worker = thread::Builder::new()
                .name("or-web-accept".to_owned())
                .spawn(move || {
                    for stream in listener.incoming() {
                        if worker_stopping.load(Ordering::SeqCst) {
                            break;
                        }
                        let Ok(stream) = stream else { continue };
                        worker_connections.fetch_add(1, Ordering::SeqCst);
                        let context = Arc::clone(&worker_context);
                        // One thread per connection: a request holds the project
                        // lock while it runs, so a second connection waits on the
                        // lock rather than on the accept loop.
                        let _ = thread::Builder::new()
                            .name("or-web-connection".to_owned())
                            .spawn(move || serve_connection(stream, &context));
                    }
                })
                .map_err(WebServerError::Bind)?;
            workers.push(worker);
        }
        Ok(Self {
            address,
            addresses,
            stopping,
            workers,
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
        // A blocking `accept` is released by connecting to ourselves once per
        // listener; each loop then sees the flag on its next iteration and exits.
        for address in &self.addresses {
            if let Ok(probe) = std::net::TcpStream::connect(*address) {
                drop(probe);
            }
        }
        for worker in self.workers.drain(..) {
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
    /// Resumable upload sessions. Chunks land in a hidden partial file and only
    /// `finish` verifies size and SHA-256 before the normal media/project import
    /// path sees a final file.
    uploads: std::sync::Mutex<HashMap<String, UploadSession>>,
    /// The host-owned ACP session the browser assistant panel talks to.
    assistant: Arc<AssistantService>,
    /// Encoded WebM/Opus preview windows keyed by project revision and window
    /// time, so repeated Range requests do not re-mix/re-encode the same window.
    audio_cache: std::sync::Mutex<AudioWindowCache>,
}

#[derive(Default)]
struct AudioWindowCache {
    entries: std::collections::VecDeque<(String, Arc<Vec<u8>>, u64)>,
    clock: u64,
    bytes: usize,
}

const AUDIO_WINDOW_CACHE_BUDGET_BYTES: usize = 16 * 1024 * 1024;
const AUDIO_WINDOW_CACHE_ENTRIES: usize = 64;

#[derive(Clone)]
struct UploadSession {
    id: String,
    name: String,
    kind: String,
    project_instance_id: String,
    temp_path: PathBuf,
    final_dir: PathBuf,
    declared_size: Option<u64>,
    expected_sha256: Option<String>,
    received: u64,
    chunk_size: u64,
    state: String,
    final_path: Option<PathBuf>,
    error_code: Option<String>,
    error_message: Option<String>,
    verified_sha256: Option<String>,
}

/// What a route answers with.
enum Route {
    /// A finite response.
    Respond(Response),
    /// The event stream, written by the connection thread for as long as it lives.
    Events,
}

fn serve_connection(stream: TcpStream, context: &Arc<Context>) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
    let _ = stream.set_write_timeout(Some(READ_TIMEOUT));
    let Ok(write_half) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(stream);
    let mut writer = write_half;
    loop {
        let head = match read_head(&mut reader) {
            Ok(head) => head,
            // A client that opens a socket to say hello and closes it is how `stop`
            // releases the accept loop, and how a probe asks "is this up".
            Err(RequestError::Closed) => return,
            Err(RequestError::Io(error))
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) =>
            {
                return;
            }
            Err(error) => {
                let response = Response::error(400, "WEB_MALFORMED_REQUEST", &error.to_string());
                let _ = write_response(&mut writer, response, true);
                return;
            }
        };
        // A page that polls /api/preview/state at 16-30 ms must not pay a new
        // TCP connect and a new OS thread per read. HTTP/1.1 is persistent
        // unless the client (or a streaming route) asks to close.
        let client_closed = !head.keep_alive;
        // Resumable upload chunks are raw file bodies, streamed to the session's
        // partial file rather than held in memory as JSON.
        if head.method == "PUT" && upload_chunk_request(&head) {
            let response = upload_chunk(&head, &mut reader, context);
            let _ = write_response(&mut writer, response, true);
            return;
        }
        // Other uploads are also bodies whose size is a file rather than a message.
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
        let route_started = std::time::Instant::now();
        match route(&request, context) {
            Route::Respond(response) => {
                let streaming = matches!(response, Response::Stream { .. });
                let route_elapsed = route_started.elapsed();
                let response = finalize_api_response(&request, response, route_elapsed);
                let close = client_closed || streaming;
                if write_response(&mut writer, response, close).is_err() || close {
                    return;
                }
            }
            Route::Events => {
                let _ = write_events(&request, context, &mut writer);
                return;
            }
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
    let mut recent_rows: Vec<serde_json::Value> = Vec::new();
    if let Some(root) = crate::app_support_root() {
        let file = root.join("recent-projects.v1.json");
        if let Ok(text) = std::fs::read_to_string(file)
            && let Ok(value) = serde_json::from_str::<serde_json::Value>(&text)
            && let Some(projects) = value.get("projects").and_then(serde_json::Value::as_array)
        {
            recent_rows = projects.clone();
        }
    }
    let opened_at = |path: &str| -> Option<String> {
        recent_rows.iter().find_map(|row| {
            (row.get("path").and_then(serde_json::Value::as_str) == Some(path))
                .then(|| row.get("lastOpened").and_then(serde_json::Value::as_str))
                .flatten()
                .map(str::to_owned)
        })
    };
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
        let mut row = serde_json::json!({
            "path": path,
            "name": project.get("name").and_then(serde_json::Value::as_str).unwrap_or("Project"),
            "open": true,
        });
        if let Some(opened) = opened_at(path)
            && let Some(object) = row.as_object_mut()
        {
            object.insert("lastOpened".to_owned(), serde_json::Value::String(opened));
        }
        rows.push(row);
    }
    for project in &recent_rows {
        let Some(path) = project.get("path").and_then(serde_json::Value::as_str) else {
            continue;
        };
        if path.trim().is_empty() || !seen.insert(path.to_owned()) {
            continue;
        }
        rows.push(serde_json::json!({
            "path": path,
            "name": project.get("name").and_then(serde_json::Value::as_str).unwrap_or("Project"),
            "lastOpened": project.get("lastOpened").and_then(serde_json::Value::as_str),
            "open": false,
        }));
        if rows.len() >= 16 {
            break;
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

/// Adds private revalidation and ETags to live JSON workspace reads.
///
/// Mutable workspace and project APIs are never stored publicly: a phone and a
/// desktop share one truth. An `ETag` lets a reload ask `If-None-Match` and get a
/// 304 carrying no workspace payload when nothing changed.
fn finalize_api_response(
    request: &Request,
    response: Response,
    elapsed: std::time::Duration,
) -> Response {
    if !request.path.starts_with("/api/") {
        return response;
    }
    let (status, content_type, headers, body) = match response {
        Response::Body {
            status,
            content_type,
            body,
        } => return finalize_api_parts(request, status, content_type, Vec::new(), body, elapsed),
        Response::WithHeaders {
            status,
            content_type,
            headers,
            body,
        } => (status, content_type, headers, body),
        Response::Shared {
            status,
            content_type,
            headers,
            body,
        } => {
            let mut headers = headers;
            let elapsed_ms = elapsed.as_secs_f64() * 1_000.0;
            headers.push(("X-OR-Server-Ms", format!("{elapsed_ms:.3}")));
            if matches!(
                request.path.as_str(),
                "/api/preview/frame" | "/api/preview/tick-frame" | "/api/preview/seek-frame"
            ) {
                headers.push((
                    "Server-Timing",
                    format!("preview_frame;dur={elapsed_ms:.3}"),
                ));
            }
            return Response::Shared {
                status,
                content_type,
                headers,
                body,
            };
        }
        Response::SharedRange {
            status,
            content_type,
            headers,
            body,
            offset,
            length,
        } => {
            let mut headers = headers;
            let elapsed_ms = elapsed.as_secs_f64() * 1_000.0;
            headers.push(("X-OR-Server-Ms", format!("{elapsed_ms:.3}")));
            return Response::SharedRange {
                status,
                content_type,
                headers,
                body,
                offset,
                length,
            };
        }
        other => return other,
    };
    finalize_api_parts(request, status, content_type, headers, body, elapsed)
}

fn finalize_api_parts(
    request: &Request,
    status: u16,
    content_type: &'static str,
    mut headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
    elapsed: std::time::Duration,
) -> Response {
    // Lightweight timing header on every API answer, including mutations and
    // errors: a VPN client can read the host-side cost without a second call.
    let elapsed_ms = elapsed.as_secs_f64() * 1_000.0;
    headers.push(("X-OR-Server-Ms", format!("{elapsed_ms:.3}")));
    let route_stage = match request.path.as_str() {
        "/api/preview/transport" => Some("preview_transport"),
        "/api/preview/seek-frame" | "/api/preview/frame" | "/api/preview/tick-frame" => {
            Some("preview_frame")
        }
        "/api/query" => Some("query"),
        "/api/command" => Some("command"),
        "/api/project/snapshot" => Some("snapshot"),
        _ => None,
    };
    if let Some(stage) = route_stage {
        headers.push(("Server-Timing", format!("{stage};dur={elapsed_ms:.3}")));
    }
    let cacheable = request.method == "GET";
    let compressible_post = request.method == "POST" && request.path == "/api/project/snapshot";
    if (!cacheable && !compressible_post)
        || request.path == "/api/health"
        || request.path == "/api/events"
        || request.path == "/api/workspace/events"
    {
        if status == 200 && compressible_post && content_type.starts_with("application/json") {
            let accept = request.header("accept-encoding");
            let encoding = if accepts_encoding(accept, "br") {
                Some("br")
            } else if accepts_encoding(accept, "gzip") {
                Some("gzip")
            } else {
                None
            };
            if body.len() >= 1024
                && let Some(encoding) = encoding
                && let Some(compressed) = compress_bytes(&body, encoding)
                && compressed.len() < body.len()
            {
                headers.push(("Content-Encoding", encoding.to_owned()));
                headers.push(("Vary", "Accept-Encoding".to_owned()));
                return Response::WithHeaders {
                    status,
                    content_type,
                    headers,
                    body: compressed,
                };
            }
        }
        return Response::WithHeaders {
            status,
            content_type,
            headers,
            body,
        };
    }
    if status != 200 || !content_type.starts_with("application/json") {
        return Response::WithHeaders {
            status,
            content_type,
            headers,
            body,
        };
    }
    let etag = format!("\"{:016x}\"", fnv1a(&body));
    let has_etag = headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("ETag"));
    if !has_etag {
        headers.push(("ETag", etag.clone()));
    }
    if !headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("Cache-Control"))
    {
        headers.push((
            "Cache-Control",
            "private, max-age=0, must-revalidate".to_owned(),
        ));
    }
    if etag_matches(request, &etag) {
        return Response::WithHeaders {
            status: 304,
            content_type,
            headers,
            body: Vec::new(),
        };
    }
    // Large JSON answers are compressed when the client asks. SSE and binary
    // frame routes never reach here, and the ETag above is always the
    // uncompressed entity so revalidation stays stable across encodings.
    if body.len() >= 1024 {
        let accept = request.header("accept-encoding");
        let encoding = if accepts_encoding(accept, "br") {
            Some("br")
        } else if accepts_encoding(accept, "gzip") {
            Some("gzip")
        } else {
            None
        };
        if let Some(encoding) = encoding
            && let Some(compressed) = compress_bytes(&body, encoding)
            && compressed.len() < body.len()
        {
            headers.push(("Content-Encoding", encoding.to_owned()));
            headers.push(("Vary", "Accept-Encoding".to_owned()));
            return Response::WithHeaders {
                status,
                content_type,
                headers,
                body: compressed,
            };
        }
    }
    Response::WithHeaders {
        status,
        content_type,
        headers,
        body,
    }
}

fn route(request: &Request, context: &Context) -> Route {
    let path = request.path.as_str();
    if request.method == "GET" {
        match path {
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
            "/api/export/capabilities" => {
                return match context.projects.export_capabilities() {
                    Ok(capability) => {
                        Route::Respond(Response::json(200, capability.to_string().into_bytes()))
                    }
                    Err(error) => Route::Respond(Response::error(503, &error.code, &error.message)),
                };
            }
            "/api/machine/profile" => {
                return match context.projects.machine_profile() {
                    Ok(profile) => {
                        Route::Respond(Response::json(200, profile.to_string().into_bytes()))
                    }
                    Err(error) => Route::Respond(Response::error(503, &error.code, &error.message)),
                };
            }
            "/api/runtime" => {
                return match context.projects.runtime_snapshot() {
                    Ok(snapshot) => {
                        Route::Respond(Response::json(200, snapshot.to_string().into_bytes()))
                    }
                    Err(error) => Route::Respond(Response::error(503, &error.code, &error.message)),
                };
            }
            "/api/performance/report" => {
                return Route::Respond(host_value_response(context.projects.performance_report()));
            }
            "/api/companion/tools" => {
                return Route::Respond(host_value_response(context.projects.companion_tools()));
            }
            "/api/companion/runs" => {
                return Route::Respond(host_value_response(context.projects.companion_runs()));
            }
            "/api/export/queue" => return Route::Respond(export_queue_snapshot_route()),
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
            "/api/ai-models" => {
                return Route::Respond(host_value_response(context.projects.ai_models_catalog()));
            }
            "/api/luts" => return Route::Respond(lut_catalog(context)),
            "/api/effects/transitions" => {
                return Route::Respond(transition_preset_catalog(context));
            }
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
                let history = request
                    .param("history")
                    .is_some_and(|value| value == "1" || value == "true");
                return Route::Respond(json_response(
                    context.assistant.events_with(after, session_id, history),
                ));
            }
            "/api/assistant/sessions" => {
                return Route::Respond(json_response(context.assistant.sessions()));
            }
            "/api/media" => return Route::Respond(media_page(request, context)),
            "/api/media/artifact" => return Route::Respond(read_media_artifact(request, context)),
            "/api/host/browse" => return Route::Respond(host_browse(request, context)),
            "/api/workspace/events" => return Route::Events,
            _ => {}
        }
        if let Some(upload_id) = path
            .strip_prefix("/api/uploads/")
            .filter(|rest| !rest.is_empty() && !rest.contains('/'))
        {
            return Route::Respond(upload_status(upload_id, context));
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
        if !path.starts_with("/api/")
            && let Some(root) = &context.bundle
            && let Some(response) = static_file(root, request)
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
            "/api/assistant/install-adapter" => {
                Route::Respond(assistant_install_adapter(request, context))
            }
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
            "/api/project/snapshot" => Route::Respond(project_snapshot(request, context)),
            "/api/preview/transport" => Route::Respond(preview_transport(request, context)),
            "/api/preview/seek-frame" => Route::Respond(preview_seek_frame(request, context)),
            "/api/preview/tick" => Route::Respond(preview_tick(context)),
            "/api/preview/tick-frame" => Route::Respond(preview_tick_frame(request, context)),
            "/api/preview/meters" => Route::Respond(preview_meters(context)),
            "/api/projects/create" => Route::Respond(create_project(request, context)),
            "/api/projects/save-as" => Route::Respond(save_project_as(request, context)),
            "/api/projects/open" => Route::Respond(open_project(request, context)),
            "/api/projects/activate" => Route::Respond(activate_project(request, context)),
            "/api/uploads/start" => Route::Respond(upload_start(request, context)),
            "/api/recovery/apply" => Route::Respond(recovery_action(request, context, true)),
            "/api/recovery/discard" => Route::Respond(recovery_action(request, context, false)),
            "/api/save" => Route::Respond(save(context)),
            "/api/close" => Route::Respond(close_session(request, context)),
            "/api/checkpoint" => Route::Respond(checkpoint(context)),
            "/api/tts/synthesize" => Route::Respond(crate::tts::synthesize(request)),
            "/api/tts/engine/install" => Route::Respond(crate::tts::local_engine_install(request)),
            "/api/tts/engine/start" => Route::Respond(crate::tts::local_engine_start(request)),
            "/api/tts/engine/stop" => Route::Respond(crate::tts::local_engine_stop(request)),
            "/api/performance/plan" => {
                let body = request.json().unwrap_or_else(|| serde_json::json!({}));
                let profile = body
                    .get("profile")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                let preferred = body
                    .get("preferred_h264_encoder")
                    .and_then(serde_json::Value::as_str)
                    .filter(|value| !value.trim().is_empty());
                Route::Respond(host_value_response(
                    context.projects.encoding_plan(profile, preferred),
                ))
            }
            "/api/performance/graphics" => {
                let body = request.json().unwrap_or_else(|| serde_json::json!({}));
                let backend = body
                    .get("backend")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                Route::Respond(host_value_response(
                    context.projects.set_graphics_preference(backend),
                ))
            }
            "/api/companion/tools/check" => {
                let body = request.json().unwrap_or_else(|| serde_json::json!({}));
                let id = body
                    .get("id")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                Route::Respond(host_value_response(
                    context.projects.check_companion_tool(id),
                ))
            }
            "/api/companion/tools/launch" => {
                let body = request.json().unwrap_or_else(|| serde_json::json!({}));
                let id = body
                    .get("id")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                Route::Respond(host_value_response(
                    context.projects.launch_companion_tool(id),
                ))
            }
            "/api/companion/jobs/start" => {
                let body = request.json().unwrap_or_else(|| serde_json::json!({}));
                Route::Respond(host_value_response(
                    context.projects.start_companion_job(&body),
                ))
            }
            "/api/companion/jobs/stop" => {
                let body = request.json().unwrap_or_else(|| serde_json::json!({}));
                let id = body
                    .get("id")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                Route::Respond(host_value_response(context.projects.stop_companion_job(id)))
            }
            "/api/companion/describe" => {
                let body = request.json().unwrap_or_else(|| serde_json::json!({}));
                let id = body
                    .get("id")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                let input = body
                    .get("input_path")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                Route::Respond(host_value_response(
                    context.projects.describe_companion_input(id, input),
                ))
            }
            "/api/companion/tools/setup" => {
                let body = request.json().unwrap_or_else(|| serde_json::json!({}));
                let id = body
                    .get("id")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                let remove = body
                    .get("remove")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
                Route::Respond(host_value_response(
                    context.projects.run_companion_setup(id, remove),
                ))
            }
            "/api/ai-models/install" => {
                let body = request.json().unwrap_or_else(|| serde_json::json!({}));
                let model_id = body
                    .get("model_id")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                let source_path = body
                    .get("source_path")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                Route::Respond(host_value_response(
                    context.projects.install_ai_model(model_id, source_path),
                ))
            }
            "/api/ai-models/remove" => {
                let body = request.json().unwrap_or_else(|| serde_json::json!({}));
                let model_id = body
                    .get("model_id")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                Route::Respond(host_value_response(
                    context.projects.remove_ai_model(model_id),
                ))
            }
            "/api/ai-models/download" => {
                let body = request.json().unwrap_or_else(|| serde_json::json!({}));
                let model_id = body
                    .get("model_id")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                Route::Respond(host_value_response(
                    context.projects.download_ai_model(model_id),
                ))
            }
            "/api/runtime/speech/install" => {
                Route::Respond(runtime_action(context.projects.install_speech_runtime()))
            }
            "/api/runtime/speech/add" => {
                let body = request.json().unwrap_or_else(|| serde_json::json!({}));
                let source = body
                    .get("source")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                Route::Respond(runtime_action(
                    context.projects.add_speech_runtime_files(source),
                ))
            }
            "/api/runtime/speech/remove" => {
                Route::Respond(runtime_action(context.projects.remove_speech_runtime()))
            }
            "/api/luts/import" => Route::Respond(lut_import_action(request, context)),
            "/api/luts/remove" => Route::Respond(lut_remove_action(request, context)),
            "/api/effects/transitions/save" => {
                Route::Respond(transition_preset_save_action(request, context))
            }
            "/api/effects/transitions/delete" => {
                Route::Respond(transition_preset_delete_action(request, context))
            }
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
            "/api/transcription/model/download/host" => {
                Route::Respond(transcription_host_download(request, context))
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
            "/api/media/gif/inspect" => Route::Respond(gif_inspect_action(request, context)),
            "/api/media/gif/convert" => Route::Respond(gif_convert_action(request, context)),
            "/api/media/relink" => Route::Respond(relink_media_action(request, context)),
            "/api/catalogue/lookup" => Route::Respond(catalogue_lookup_action(request, context)),
            "/api/captions/preview" => {
                Route::Respond(preview_timeline_captions_action(request, context))
            }
            "/api/captions/export" => {
                Route::Respond(export_timeline_captions_action(request, context))
            }
            "/api/export/receipt" => Route::Respond(delivery_receipt_action(request, context)),
            "/api/export/queue/reorder" => Route::Respond(export_queue_reorder_route(request)),
            "/api/export/queue/cancel" => Route::Respond(export_queue_cancel_route(request)),
            "/api/export/queue/clear-finished" => {
                Route::Respond(export_queue_clear_finished_route())
            }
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
            other if other.starts_with("/api/uploads/") => upload_control(other, request, context),
            _ => Route::Respond(Response::error(
                404,
                "WEB_NOT_FOUND",
                "no route answers that path",
            )),
        };
    }
    if request.method == "DELETE" {
        if request.path.starts_with("/api/uploads/") {
            return upload_control(request.path.as_str(), request, context);
        }
        return Route::Respond(Response::error(
            405,
            "WEB_METHOD_NOT_ALLOWED",
            "that route does not accept DELETE",
        ));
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
fn export_queue_snapshot_route() -> Response {
    match serde_json::to_vec(&or_core::export_queue().snapshot()) {
        Ok(body) => Response::json(200, body),
        Err(error) => Response::error(500, "WEB_ENCODE_FAILED", &error.to_string()),
    }
}

fn export_queue_result_body(
    outcome: Result<or_core::ExportQueueSnapshot, or_core::ExportQueueError>,
    success_message: &str,
) -> Response {
    let (succeeded, error_code, message, snapshot) = match outcome {
        Ok(snapshot) => (true, String::new(), success_message.to_owned(), snapshot),
        Err(error) => (
            false,
            error.code().to_owned(),
            error.message(),
            error.snapshot(),
        ),
    };
    let snapshot = match serde_json::to_value(&snapshot) {
        Ok(value) => value,
        Err(error) => return Response::error(500, "WEB_ENCODE_FAILED", &error.to_string()),
    };
    let body = serde_json::json!({
        "succeeded": succeeded,
        "error_code": error_code,
        "message": message,
        "snapshot": snapshot,
    });
    Response::json(200, body.to_string().into_bytes())
}

fn parse_queue_job_id(body: &serde_json::Value) -> Result<or_core::JobId, Response> {
    let raw = body
        .get("job_id")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            Response::error(400, "INVALID_EXPORT_JOB_ID", "the body must name a job_id")
        })?;
    raw.parse::<or_core::JobId>()
        .map_err(|error| Response::error(400, "INVALID_EXPORT_JOB_ID", &error.to_string()))
}

fn export_queue_reorder_route(request: &Request) -> Response {
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must be JSON");
    };
    let job_id = match parse_queue_job_id(&body) {
        Ok(job_id) => job_id,
        Err(response) => return response,
    };
    let Some(index) = body
        .get("new_waiting_index")
        .and_then(serde_json::Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
    else {
        return Response::error(
            400,
            "EXPORT_QUEUE_INDEX_INVALID",
            "new_waiting_index must be a non-negative integer",
        );
    };
    export_queue_result_body(
        or_core::export_queue().reorder_waiting(job_id, index),
        "Export queue reordered.",
    )
}

fn export_queue_cancel_route(request: &Request) -> Response {
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must be JSON");
    };
    let job_id = match parse_queue_job_id(&body) {
        Ok(job_id) => job_id,
        Err(response) => return response,
    };
    export_queue_result_body(
        or_core::export_queue().cancel(job_id),
        "Export cancellation handled.",
    )
}

fn export_queue_clear_finished_route() -> Response {
    match serde_json::to_vec(&or_core::export_queue().clear_finished()) {
        Ok(body) => Response::json(200, body),
        Err(error) => Response::error(500, "WEB_ENCODE_FAILED", &error.to_string()),
    }
}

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

fn gif_inspect_action(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(actions) = &surface.actions else {
        return Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot inspect GIF files",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must JSON");
    };
    let Some(source) = body
        .get("source_path")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|text| !text.is_empty())
    else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "GIF inspection needs a source path",
        );
    };
    match actions.inspect_gif(source) {
        Ok(value) => Response::json(200, value.to_string().into_bytes()),
        Err(error) => action_error_response(error),
    }
}

fn gif_convert_action(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(actions) = &surface.actions else {
        return Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot convert GIF files",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must JSON");
    };
    let Some(source) = body
        .get("source_path")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|text| !text.is_empty())
    else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "GIF conversion needs a source path",
        );
    };
    let number = |key: &str| -> Option<u32> {
        body.get(key)
            .and_then(|value| value.as_u64())
            .and_then(|value| u32::try_from(value).ok())
            .filter(|value| *value > 0)
    };
    let width = number("width");
    let height = number("height");
    let fps = number("fps");
    let loops = number("loops").unwrap_or(1);
    let format = body
        .get("format")
        .and_then(|value| value.as_str())
        .unwrap_or("auto");
    let background = body
        .get("background_rgb")
        .and_then(|value| value.as_array())
        .map(|channels| {
            channels
                .iter()
                .filter_map(|value| value.as_u64().and_then(|number| u8::try_from(number).ok()))
                .collect::<Vec<u8>>()
        })
        .unwrap_or_else(|| vec![0, 0, 0]);
    let quality = body.get("quality").and_then(|value| value.as_str());
    match actions.convert_gif(
        source,
        width,
        height,
        fps,
        loops,
        format,
        &background,
        quality,
    ) {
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

fn lut_catalog(context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(actions) = &surface.actions else {
        return Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot list lookup tables",
        );
    };
    match actions.list_luts() {
        Ok(value) => json_response(value),
        Err(error) => Response::error(409, &error.code, &error.message),
    }
}

fn lut_import_action(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(actions) = &surface.actions else {
        return Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot import lookup tables",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must name a table file");
    };
    let Some(path) = body
        .get("path")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Response::error(400, "WEB_INVALID_BODY", "path is required");
    };
    let name = body
        .get("name")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    match actions.import_lut(path, name) {
        Ok(value) => json_response(value),
        Err(error) => Response::error(409, &error.code, &error.message),
    }
}

fn lut_remove_action(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(actions) = &surface.actions else {
        return Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot remove lookup tables",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must name a table");
    };
    let Some(name) = body
        .get("name")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Response::error(400, "WEB_INVALID_BODY", "name is required");
    };
    match actions.remove_lut(name) {
        Ok(value) => json_response(value),
        Err(error) => Response::error(409, &error.code, &error.message),
    }
}

fn transition_preset_catalog(context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(actions) = &surface.actions else {
        return Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot list transition presets",
        );
    };
    match actions.list_transition_presets() {
        Ok(value) => json_response(value),
        Err(error) => Response::error(409, &error.code, &error.message),
    }
}

fn transition_preset_save_action(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(actions) = &surface.actions else {
        return Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot save transition presets",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must name a transition");
    };
    let text = |key: &str| {
        body.get(key)
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .unwrap_or("")
    };
    let (track_id, clip_id, name) = (text("track_id"), text("clip_id"), text("name"));
    if track_id.is_empty() || clip_id.is_empty() || name.is_empty() {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "track_id, clip_id and name are required",
        );
    }
    let outgoing = body
        .get("outgoing")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    match actions.save_transition_preset(
        track_id,
        clip_id,
        name,
        outgoing,
        text("licence"),
        text("author"),
        text("origin"),
        text("source"),
    ) {
        Ok(value) => json_response(value),
        Err(error) => Response::error(409, &error.code, &error.message),
    }
}

fn transition_preset_delete_action(request: &Request, context: &Context) -> Response {
    let surface = match project_surface(context) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let Some(actions) = &surface.actions else {
        return Response::error(
            503,
            "WEB_PROJECT_ACTION_UNSUPPORTED",
            "this surface cannot delete transition presets",
        );
    };
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must name a preset");
    };
    let Some(name) = body
        .get("name")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Response::error(400, "WEB_INVALID_BODY", "name is required");
    };
    match actions.delete_transition_preset(name) {
        Ok(value) => json_response(value),
        Err(error) => Response::error(409, &error.code, &error.message),
    }
}

/// The transcription model catalog and its install state.
fn transcription_models(context: &Context) -> Response {
    let service = match transcription_service(context) {
        Ok(service) => service,
        Err(response) => return response,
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
    let service = match transcription_service(context) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let model = service.model();
    Response::json(
        200,
        serde_json::json!({ "model": model })
            .to_string()
            .into_bytes(),
    )
}

/// The transcription control for the active project, or the refusal a page can
/// act on.
///
/// A surface with no project answers `409 WEB_NO_PROJECT` ("open a project"),
/// not `TRANSCRIPTION_UNAVAILABLE`: with no project open nothing is wrong with
/// the speech runtime, and the old answer made an empty Home screen read like
/// a broken installation (2026-12-30 audit). Only a project surface that really
/// has no transcription control is reported unavailable.
fn transcription_service(context: &Context) -> Result<Arc<dyn WebTranscriptionControl>, Response> {
    let surface = context.projects.surface().ok_or_else(no_project)?;
    surface.transcription.clone().ok_or_else(|| {
        Response::error(
            503,
            "TRANSCRIPTION_UNAVAILABLE",
            "local transcription is not available on this host",
        )
    })
}

fn transcription_proposal_route(request: &Request, context: &Context) -> Response {
    let service = match transcription_service(context) {
        Ok(service) => service,
        Err(response) => return response,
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
    let service = match transcription_service(context) {
        Ok(service) => service,
        Err(response) => return response,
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

fn runtime_action(result: Result<serde_json::Value, FrameError>) -> Response {
    match result {
        Ok(value) => json_response(value),
        Err(error) => Response::error(503, &error.code, &error.message),
    }
}

fn transcription_host_download(request: &Request, context: &Context) -> Response {
    let service = match transcription_service(context) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must be JSON");
    };
    let Some(model_id) = body
        .get("model_id")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Response::error(400, "WEB_INVALID_BODY", "model_id is required");
    };
    match service.host_download(model_id) {
        Ok(model) => Response::json(
            200,
            serde_json::json!({ "model": model })
                .to_string()
                .into_bytes(),
        ),
        Err(error) => Response::error(409, &error.code, &error.message),
    }
}

fn transcription_model_action(request: &Request, context: &Context, action: u8) -> Response {
    let service = match transcription_service(context) {
        Ok(service) => service,
        Err(response) => return response,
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

fn host_value_response(result: Result<serde_json::Value, FrameError>) -> Response {
    match result {
        Ok(body) => json_response(body),
        Err(error) => Response::error(503, &error.code, &error.message),
    }
}

fn assistant_error_response(error: FrameError) -> Response {
    let status = match error.code.as_str() {
        "ASSISTANT_HARNESS_NOT_FOUND"
        | "ASSISTANT_OR_CLI_MISSING"
        | "ASSISTANT_SANDBOX_HOST_REQUIRED"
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

fn assistant_harness_field(body: &serde_json::Value) -> Option<&str> {
    body.get("harness_kind")
        .and_then(serde_json::Value::as_str)
        .or_else(|| body.get("harness").and_then(serde_json::Value::as_str))
}

fn assistant_connect(request: &Request, context: &Context) -> Response {
    let body = assistant_body(request).unwrap_or_else(|| serde_json::json!({}));
    let wanted = assistant_harness_field(&body);
    let harness_path = body.get("harness_path").and_then(serde_json::Value::as_str);
    let target = context.projects.assistant_target();
    assistant_result(context.assistant.connect(target, wanted, harness_path))
}

/// Installs the ACP adapter of one harness into OR's managed folder
/// (`<app_data_root>/assistant/adapters/<kind>`), and connects in one step
/// when the body carries `connect: true`.
///
/// The answer names the harness kind, whether this call installed it or found
/// an existing install, and — with `connect: true` — the same session payload
/// `POST /api/assistant/connect` answers. A failure carries the real npm stderr
/// tail so the UI can show why.
fn assistant_install_adapter(request: &Request, context: &Context) -> Response {
    let body = assistant_body(request).unwrap_or_else(|| serde_json::json!({}));
    let Some(kind) = assistant_harness_field(&body) else {
        return Response::error(
            400,
            "ASSISTANT_ADAPTER_KIND_MISSING",
            "the harness kind to install is missing",
        );
    };
    let connect = body
        .get("connect")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let target = context.projects.assistant_target();
    let answer = context.assistant.install_adapter(target, kind, connect);
    if answer.get("ok").and_then(serde_json::Value::as_bool) == Some(true) {
        return json_response(answer);
    }
    let code = answer
        .get("code")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("ASSISTANT_ADAPTER_INSTALL_FAILED");
    let message = answer
        .get("message")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("the ACP adapter could not be installed");
    let status = match code {
        "ASSISTANT_ADAPTER_NODE_MISSING" | "ASSISTANT_ADAPTER_NPM_MISSING" => 503,
        "ASSISTANT_ADAPTER_UNKNOWN" => 400,
        "ASSISTANT_ADAPTER_LAUNCHER_MISSING" => 502,
        _ => 500,
    };
    Response::error(status, code, message)
}

fn assistant_workspace(request: &Request, context: &Context) -> Response {
    let body = assistant_body(request).unwrap_or_else(|| serde_json::json!({}));
    let wanted = assistant_harness_field(&body);
    let harness_path = body.get("harness_path").and_then(serde_json::Value::as_str);
    let mode = body
        .get("mode")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("agent");
    let path = body
        .get("path")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let target = context.projects.assistant_target();
    assistant_result(
        context
            .assistant
            .set_workspace(target, wanted, harness_path, mode, path),
    )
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
/// A destination this surface started an export for is answerable, as is a file
/// under an open project's own folder (the permitted export root the Host browser
/// lists). Paths elsewhere are refused; the route never serves the disk.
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
    if !known && !is_permitted_export_path(context, &path) {
        return Response::error(
            403,
            "WEB_EXPORT_NOT_STARTED",
            "this surface did not export to that path, and it is not inside a permitted project export folder",
        );
    }
    if path.is_dir() {
        return export_directory_download(&path);
    }
    let response = serve_file(&path, request);
    with_attachment(response, &path)
}

fn permitted_export_roots(context: &Context) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for project in context.projects.list_projects() {
        let Some(path) = project.get("path").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let Some(parent) = std::path::Path::new(path).parent() else {
            continue;
        };
        if let Ok(canonical) = std::fs::canonicalize(parent)
            && !roots.contains(&canonical)
        {
            roots.push(canonical);
        }
    }
    if let Some(surface) = context.projects.surface()
        && let Some(project_path) = surface.host.project_path()
        && let Some(parent) = project_path.parent()
        && let Ok(canonical) = std::fs::canonicalize(parent)
        && !roots.contains(&canonical)
    {
        roots.push(canonical);
    }
    roots
}

fn is_permitted_export_path(context: &Context, path: &std::path::Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    if name.starts_with('.') || name.to_ascii_lowercase().ends_with(".orproj") {
        return false;
    }
    let Ok(canonical) = std::fs::canonicalize(path) else {
        return false;
    };
    let metadata = std::fs::metadata(&canonical).ok();
    let is_dir = metadata.as_ref().is_some_and(|meta| meta.is_dir());
    let extension = canonical
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let is_export_dir = is_dir && (name.ends_with("-frames") || name.ends_with("_frames"));
    let is_export_file = !is_dir
        && matches!(
            extension.as_str(),
            "mp4" | "mkv" | "mov" | "webm" | "wav" | "m4a" | "zip"
        );
    if !is_export_dir && !is_export_file {
        return false;
    }
    permitted_export_roots(context)
        .iter()
        .any(|root| canonical.starts_with(root))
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
        Response::Reader {
            status,
            content_type,
            mut headers,
            length,
            body,
        } => {
            headers.push(("Content-Disposition", disposition));
            Response::Reader {
                status,
                content_type,
                headers,
                length,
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
        Ok(()) => {
            crate::server::notify_workspace_changed();
            Response::json(200, br#"{"ok":true}"#.to_vec())
        }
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
        ApplicationResponse::Query(result) => {
            // The window's media rows carry `source_available` from the bridge's
            // view; the page reads the core's query result, which is the
            // project's own document type and must not grow a host-only field.
            // Annotating the answer here gives both surfaces the same answer to
            // "is this file still on disk?" so a missing source reads as missing
            // on the page too.
            let mut value = match serde_json::to_value(ApplicationResponse::Query(result)) {
                Ok(value) => value,
                Err(error) => {
                    return Response::error(500, "WEB_ENCODE_FAILED", &error.to_string());
                }
            };
            if let Some(result) = value.get_mut("result") {
                annotate_media_source_availability(result);
            }
            match serde_json::to_vec(&value) {
                Ok(body) => Response::json(200, body),
                Err(error) => Response::error(500, "WEB_ENCODE_FAILED", &error.to_string()),
            }
        }
        response => match serde_json::to_vec(&response) {
            Ok(body) => Response::json(200, body),
            Err(error) => Response::error(500, "WEB_ENCODE_FAILED", &error.to_string()),
        },
    }
}

/// Adds the host's `source_available` flag to every media item a query result
/// carries (`media.list` page rows and a single `media.get` item), the same
/// question `MediaSourceRef::is_available` answers for the window's rows.
fn annotate_media_source_availability(result: &mut serde_json::Value) {
    if let Some(items) = result
        .get_mut("media_page")
        .and_then(|page| page.get_mut("items"))
        .and_then(serde_json::Value::as_array_mut)
    {
        for item in items {
            annotate_media_item_source_availability(item);
        }
    }
    if let Some(item) = result.get_mut("media_item") {
        annotate_media_item_source_availability(item);
    }
}

fn annotate_media_item_source_availability(item: &mut serde_json::Value) {
    let available = item
        .get("source")
        .cloned()
        .and_then(|source| serde_json::from_value::<or_core::MediaSourceRef>(source).ok())
        .map(|source| source.is_available())
        .unwrap_or(true);
    if let Some(object) = item.as_object_mut() {
        object.insert(
            "source_available".to_owned(),
            serde_json::Value::Bool(available),
        );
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
        Ok(ApplicationResponse::Query(result)) => {
            let mut value = match serde_json::to_value(&result) {
                Ok(value) => value,
                Err(error) => {
                    return Response::error(500, "WEB_ENCODE_FAILED", &error.to_string());
                }
            };
            annotate_media_source_availability(&mut value);
            match serde_json::to_vec(&value) {
                Ok(body) => Response::json(200, body),
                Err(error) => Response::error(500, "WEB_ENCODE_FAILED", &error.to_string()),
            }
        }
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
    let format = request.param("format").unwrap_or("auto");
    let accept = request.header("accept").unwrap_or("");
    let low_data =
        request.param("low_data") == Some("1") || request.header("x-or-low-data") == Some("1");
    match artifacts.read(kind, cache_key) {
        Ok(Some(artifact)) => {
            if kind == "thumbnail" {
                let wanted = if format == "png" {
                    None
                } else if format == "avif" || format == "webp" {
                    Some(format)
                } else if accept.contains("image/avif") {
                    Some("avif")
                } else if accept.contains("image/webp") {
                    Some("webp")
                } else {
                    None
                };
                if let Some(wanted) = wanted
                    && let Ok(Some((bytes, mime))) =
                        thumbnail_variant(&artifact.bytes, cache_key, wanted, low_data)
                    && let Some(response) = binary_cache_response(request, bytes, mime)
                {
                    return response;
                }
            }
            match binary_cache_response(request, artifact.bytes, artifact.mime_type) {
                Some(response) => response,
                None => Response::WithHeaders {
                    status: 200,
                    content_type: "application/octet-stream",
                    headers: vec![("Cache-Control", "private, max-age=86400".to_owned())],
                    body: Vec::new(),
                },
            }
        }
        Ok(None) => Response::error(
            404,
            "WEB_ARTIFACT_NOT_FOUND",
            "the cache has no artefact under that key",
        ),
        Err(error) => Response::error(503, "WEB_ARTIFACT_FAILED", &error.message),
    }
}

fn binary_cache_response(request: &Request, bytes: Vec<u8>, mime: String) -> Option<Response> {
    let content_type: &'static str = match mime.as_str() {
        "image/png" => "image/png",
        "image/webp" => "image/webp",
        "image/avif" => "image/avif",
        "image/jpeg" => "image/jpeg",
        "application/octet-stream" => "application/octet-stream",
        _ => return None,
    };
    let etag = format!("\"{:016x}\"", fnv1a(&bytes));
    let mut headers = vec![
        ("ETag", etag.clone()),
        (
            "Cache-Control",
            "private, max-age=86400, immutable".to_owned(),
        ),
        ("Vary", "Accept, X-OR-Low-Data".to_owned()),
    ];
    if etag_matches(request, &etag) {
        return Some(Response::WithHeaders {
            status: 304,
            content_type,
            headers,
            body: Vec::new(),
        });
    }
    if content_type == "image/avif" || content_type == "image/webp" {
        // Thumbnails are already compressed; no second compression is added.
        headers.push(("X-OR-Thumbnail-Format", mime));
    }
    Some(Response::WithHeaders {
        status: 200,
        content_type,
        headers,
        body: bytes,
    })
}

/// Converts a PNG thumbnail to WebP or AVIF with the host's FFmpeg, bounded and
/// cached by cache key + variant. Failure returns `None` so the caller serves the
/// original PNG: an optimized thumbnail is never allowed to make a preview vanish.
fn thumbnail_variant(
    png: &[u8],
    cache_key: &str,
    format: &str,
    low_data: bool,
) -> Result<Option<(Vec<u8>, String)>, std::io::Error> {
    let safe_key: String = cache_key
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(96)
        .collect();
    if safe_key.is_empty() || (format != "webp" && format != "avif") {
        return Ok(None);
    }
    let Some(root) = crate::app_support_root() else {
        return Ok(None);
    };
    let directory = root.join("web-thumbs");
    std::fs::create_dir_all(&directory)?;
    let variant = if low_data { "low" } else { "std" };
    let output = directory.join(format!("{safe_key}-{variant}.{format}"));
    if let Ok(bytes) = std::fs::read(&output)
        && !bytes.is_empty()
    {
        return Ok(Some((
            bytes,
            if format == "avif" {
                "image/avif".to_owned()
            } else {
                "image/webp".to_owned()
            },
        )));
    }
    let input = directory.join(format!("{safe_key}-{variant}.input.png"));
    let temporary = directory.join(format!(
        "{safe_key}-{variant}.{}-{}.tmp.{format}",
        std::process::id(),
        fnv1a(png)
    ));
    std::fs::write(&input, png)?;
    let max_width = if low_data { 160 } else { 320 };
    let scale = format!("scale='min({max_width},iw)':-2");
    let mut last_error = None;
    for binary in ffmpeg_candidates() {
        let mut command = std::process::Command::new(&binary);
        command.args(["-hide_banner", "-loglevel", "error", "-y", "-i"]);
        command.arg(&input);
        command.args(["-vf", &scale, "-frames:v", "1"]);
        if format == "webp" {
            command.args([
                "-c:v",
                "libwebp",
                "-quality",
                if low_data { "46" } else { "72" },
                "-f",
                "webp",
            ]);
        } else {
            command.args([
                "-c:v",
                "libaom-av1",
                "-still-picture",
                "1",
                "-pix_fmt",
                "yuv420p",
                "-crf",
                if low_data { "40" } else { "32" },
                "-b:v",
                "0",
                "-f",
                "avif",
            ]);
        }
        command.arg(&temporary);
        match command.output() {
            Ok(result) if result.status.success() && temporary.is_file() => {
                if let Ok(bytes) = std::fs::read(&temporary)
                    && !bytes.is_empty()
                    && std::fs::rename(&temporary, &output).is_ok()
                {
                    let _ = std::fs::remove_file(&input);
                    // The thumbnail cache had no cap: every optimised variant
                    // ever made stayed forever. Keep the newest 512 (~2 MB).
                    crate::support_cache::prune_directory_to_newest(&directory, 512);
                    return Ok(Some((
                        bytes,
                        if format == "avif" {
                            "image/avif".to_owned()
                        } else {
                            "image/webp".to_owned()
                        },
                    )));
                }
            }
            Ok(result) => {
                last_error = Some(format!(
                    "{} failed: {}",
                    binary.display(),
                    String::from_utf8_lossy(&result.stderr)
                ));
            }
            Err(error) => last_error = Some(format!("{}: {error}", binary.display())),
        }
        let _ = std::fs::remove_file(&temporary);
    }
    let _ = std::fs::remove_file(&input);
    if let Some(error) = last_error {
        eprintln!("or-web thumbnail conversion fell back to PNG: {error}");
    }
    Ok(None)
}

fn ffmpeg_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    for key in ["OR_FFMPEG_BIN", "FFMPEG_BIN"] {
        if let Some(value) = std::env::var_os(key)
            && !value.is_empty()
        {
            candidates.push(PathBuf::from(value));
        }
    }
    if let Some(discovered) = or_platform::host().find_program("ffmpeg") {
        candidates.push(discovered);
    }
    candidates.push(PathBuf::from("ffmpeg"));
    candidates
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
    let modified_ms = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    let etag = format!("\"{length:x}-{modified_ms:x}\"");
    let range_header = request.header("range");
    let base_headers = |headers: &mut Vec<(&'static str, String)>| {
        headers.push(("Accept-Ranges", "bytes".to_owned()));
        headers.push(("ETag", etag.clone()));
        headers.push((
            "Cache-Control",
            "private, max-age=0, must-revalidate".to_owned(),
        ));
        headers.push(("Vary", "Range".to_owned()));
    };
    if range_header.is_none() && etag_matches(request, &etag) {
        let mut headers = Vec::new();
        base_headers(&mut headers);
        return Response::WithHeaders {
            status: 304,
            content_type,
            headers,
            body: Vec::new(),
        };
    }
    let range = range_header.map(|header| parse_range(header, length));
    match range {
        None => {
            let mut headers = Vec::new();
            base_headers(&mut headers);
            Response::Reader {
                status: 200,
                content_type,
                headers,
                length,
                body: Box::new(file),
            }
        }
        Some(Ok(range)) => {
            if file.seek(SeekFrom::Start(range.start)).is_err() {
                return Response::error(
                    500,
                    "WEB_MEDIA_UNREADABLE",
                    "the file could not be seeked",
                );
            }
            let mut headers = Vec::new();
            base_headers(&mut headers);
            headers.push((
                "Content-Range",
                format!("bytes {}-{}/{}", range.start, range.end, length),
            ));
            Response::Reader {
                status: 206,
                content_type,
                headers,
                length: range.len(),
                body: Box::new(file.take(range.len())),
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

/// Advances the shared preview runtime and answers where it now stands.
///
/// The page posts here while playing so the render runs on its own connection instead
/// of blocking `/api/preview/state` or the frame fetch. The state route stays a read.
fn preview_tick(context: &Context) -> Response {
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
    match frames.tick() {
        Ok(state) => Response::json(200, state_json(state).to_string().into_bytes()),
        Err(error) => Response::error(409, &error.code, &error.message),
    }
}

/// Header builder shared by the combined state+frame preview routes.
fn preview_frame_headers(
    preset: PreviewPreset,
    state: &PreviewStateSnapshot,
    frame: &SharedFrameReply,
) -> Vec<(&'static str, String)> {
    let mut headers = vec![
        ("X-OR-Preview-Preset", preset.as_str().to_owned()),
        ("X-OR-Preview-Width", frame.width.to_string()),
        ("X-OR-Preview-Height", frame.height.to_string()),
        ("X-OR-Preview-Sequence", frame.frame_sequence.to_string()),
        (
            "X-OR-Preview-Cached",
            if frame.cached { "1" } else { "0" }.to_owned(),
        ),
        ("X-OR-Preview-Max-Fps", preset.max_fps().to_string()),
        (
            "X-OR-Preview-State-Playing",
            if state.playing { "1" } else { "0" }.to_owned(),
        ),
        (
            "X-OR-Preview-Position-Numerator",
            state.position_numerator.to_string(),
        ),
        (
            "X-OR-Preview-Position-Denominator",
            state.position_denominator.to_string(),
        ),
        ("X-OR-Preview-Generation", state.generation.to_string()),
        (
            "X-OR-Preview-Carries-Sound",
            if state.carries_sound { "1" } else { "0" }.to_owned(),
        ),
    ];
    if let Some(numerator) = state.content_end_numerator {
        headers.push(("X-OR-Preview-Content-End-Numerator", numerator.to_string()));
    }
    if let Some(denominator) = state.content_end_denominator {
        headers.push((
            "X-OR-Preview-Content-End-Denominator",
            denominator.to_string(),
        ));
    }
    if let Some(numerator) = state.frame_rate_numerator {
        headers.push(("X-OR-Preview-Frame-Rate-Numerator", numerator.to_string()));
    }
    if let Some(denominator) = state.frame_rate_denominator {
        headers.push((
            "X-OR-Preview-Frame-Rate-Denominator",
            denominator.to_string(),
        ));
    }
    headers
}

fn preview_frame_response(
    preset: PreviewPreset,
    state: PreviewStateSnapshot,
    frame: SharedFrameReply,
) -> Response {
    let headers = preview_frame_headers(preset, &state, &frame);
    Response::Shared {
        status: 200,
        content_type: frame.content_type,
        headers,
        body: frame.bytes,
    }
}

fn parse_preview_preset(request: &Request) -> Result<PreviewPreset, Response> {
    let Some(raw) = request.param("preset") else {
        return Err(Response::error(
            400,
            "WEB_INVALID_PRESET",
            "the frame route needs a preset",
        ));
    };
    PreviewPreset::parse(raw).ok_or_else(|| {
        Response::error(
            400,
            "WEB_INVALID_PRESET",
            "preview preset must be 144p, 360p, 720p or 1080p",
        )
    })
}

fn parse_position(body: &serde_json::Value) -> Result<(i64, u32), Response> {
    let Some(position) = body.get("position") else {
        return Err(Response::error(
            400,
            "WEB_INVALID_TIME",
            "a seek needs a position",
        ));
    };
    let numerator = position
        .get("numerator")
        .and_then(serde_json::Value::as_i64);
    let denominator = position
        .get("denominator")
        .and_then(serde_json::Value::as_u64);
    let (Some(numerator), Some(denominator)) = (numerator, denominator) else {
        return Err(Response::error(
            400,
            "WEB_INVALID_TIME",
            "a seek needs an integer numerator and denominator",
        ));
    };
    let denominator = u32::try_from(denominator).map_err(|_| {
        Response::error(
            400,
            "WEB_INVALID_TIME",
            "the denominator must be a positive 32-bit value",
        )
    })?;
    Ok((numerator, denominator))
}

/// Seeks and returns the preset picture in the same response.
///
/// Scrubbing on a distant Web client used to chain `POST /api/preview/transport`
/// and `GET /api/preview/frame`, paying two VPN round trips per pause position.
/// This route performs the same seek and frame render in one HTTP round trip.
fn preview_seek_frame(request: &Request, context: &Context) -> Response {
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
    let preset = match parse_preview_preset(request) {
        Ok(preset) => preset,
        Err(response) => return response,
    };
    let Some(body) = request.json() else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "the body must be a JSON object with a position",
        );
    };
    let (numerator, denominator) = match parse_position(&body) {
        Ok(position) => position,
        Err(response) => return response,
    };
    frames.note_web_preview(Some(preset));
    match frames.seek_frame_shared(
        TransportAction::Seek {
            numerator,
            denominator,
        },
        Some(preset),
        3840,
    ) {
        Ok(reply) => {
            frames.trace_web_frame(&format!("web-seek-frame-{}", preset.as_str()));
            preview_frame_response(preset, reply.state, reply.frame)
        }
        Err(error) => Response::error(409, &error.code, &error.message),
    }
}

/// Advances the transport and returns the preset picture in the same response.
///
/// This is the browser playback loop's hot path: one request per displayed frame,
/// with the state facts in headers and the picture as the body. A paused or
/// unsupported tick still answers an image; the page falls back to the paused
/// frame route whenever the state says playback stopped.
fn preview_tick_frame(request: &Request, context: &Context) -> Response {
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
    let preset = match parse_preview_preset(request) {
        Ok(preset) => preset,
        Err(response) => return response,
    };
    frames.note_web_preview(Some(preset));
    match frames.tick_frame_shared(Some(preset), 3840) {
        Ok(reply) => {
            frames.trace_web_frame(&format!("web-tick-frame-{}", preset.as_str()));
            preview_frame_response(preset, reply.state, reply.frame)
        }
        Err(error) => Response::error(409, &error.code, &error.message),
    }
}

/// One combined refresh snapshot: media page, track list, first clip pages and
/// markers in one compressed HTTP response.
fn project_snapshot(request: &Request, context: &Context) -> Response {
    let Some(body) = request.json() else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "the body must be a JSON snapshot request",
        );
    };
    let project_id = body
        .get("project_id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let project_instance_id = body
        .get("project_instance_id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let surface_id = if project_instance_id.is_empty() {
        &project_id
    } else {
        &project_instance_id
    };
    let surface = match project_surface_for(context, surface_id) {
        Ok(surface) => surface,
        Err(response) => return response,
    };
    let media_offset = body
        .get("media_offset")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0) as usize;
    let media_limit = body
        .get("media_limit")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(100)
        .clamp(1, or_core::MAX_MEDIA_PAGE_SIZE as u64) as usize;
    let media_query = body
        .get("media_query")
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.trim().is_empty());
    let clip_limit = body
        .get("clip_limit")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(100)
        .clamp(1, or_core::MAX_TIMELINE_CLIP_PAGE_SIZE as u64) as usize;
    let marker_limit = body
        .get("marker_limit")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(100)
        .clamp(1, or_core::MAX_TIMELINE_MARKER_PAGE_SIZE as u64) as usize;

    let summary = match surface.host.describe() {
        Ok(described) => described.summary,
        Err(error) => return host_error(error),
    };
    let query_json = |envelope: QueryEnvelope| -> Result<serde_json::Value, Response> {
        let response = surface
            .host
            .application(ApplicationRequest::Query(envelope))
            .map_err(host_error)?;
        match response {
            ApplicationResponse::Query(result) => serde_json::to_value(result)
                .map_err(|error| Response::error(500, "WEB_ENCODE_FAILED", &error.to_string())),
            other => serde_json::to_value(other)
                .map_err(|error| Response::error(500, "WEB_ENCODE_FAILED", &error.to_string())),
        }
    };

    let tracks = match query_json(QueryEnvelope::timeline_tracks_v2(
        summary.project_id,
        summary.project_instance_id,
    )) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut clips = serde_json::Map::new();
    if let Some(items) = tracks
        .get("timeline_tracks_v2")
        .and_then(serde_json::Value::as_array)
    {
        for track in items {
            let Some(track_id_value) = track.get("track_id").cloned() else {
                continue;
            };
            let Ok(track_id) = serde_json::from_value::<or_core::TrackId>(track_id_value) else {
                continue;
            };
            let clip_count = track
                .get("clip_count")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            let result = if clip_count == 0 {
                serde_json::json!({
                    "query_id": "timeline.clips",
                    "schema_version": 2,
                    "project_id": summary.project_id,
                    "project_instance_id": summary.project_instance_id,
                    "project_revision": summary.project_revision.value(),
                    "timeline_clip_page_v2": {
                        "project_id": summary.project_id,
                        "project_instance_id": summary.project_instance_id,
                        "project_revision": summary.project_revision.value(),
                        "track_id": track_id,
                        "items": [],
                        "total_count": 0,
                        "offset": 0,
                        "limit": clip_limit,
                        "next_offset": null
                    }
                })
            } else {
                match query_json(QueryEnvelope::timeline_clips_v2(
                    summary.project_id,
                    summary.project_instance_id,
                    track_id,
                    0,
                    clip_limit,
                )) {
                    Ok(value) => value,
                    Err(response) => return response,
                }
            };
            clips.insert(track_id.to_string(), result);
        }
    }
    let markers = match query_json(QueryEnvelope::timeline_markers(
        summary.project_id,
        summary.project_instance_id,
        0,
        marker_limit,
    )) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let media = match query_json(QueryEnvelope::media_list(
        summary.project_id,
        summary.project_instance_id,
        media_offset,
        media_limit,
        media_query,
    )) {
        Ok(value) => value,
        Err(response) => return response,
    };
    // The media rows carry the host's availability flag here too: the client
    // reads the same rows from the snapshot as from media.list.
    let mut media = media;
    annotate_media_source_availability(&mut media);
    // All media items are included once so clip parsing does not fan out into one
    // media.list per track on a remote page.
    let mut media_items: Vec<serde_json::Value> = Vec::new();
    let mut next_media = media
        .pointer("/media_page/next_offset")
        .and_then(serde_json::Value::as_u64);
    if let Some(items) = media
        .pointer("/media_page/items")
        .and_then(serde_json::Value::as_array)
    {
        media_items.extend(items.iter().cloned());
    }
    let mut guard_pages = 0;
    while let Some(offset) = next_media {
        guard_pages += 1;
        if guard_pages > 200 {
            break;
        }
        let page = match query_json(QueryEnvelope::media_list(
            summary.project_id,
            summary.project_instance_id,
            offset as usize,
            200,
            None,
        )) {
            Ok(value) => value,
            Err(_) => break,
        };
        if let Some(items) = page
            .pointer("/media_page/items")
            .and_then(serde_json::Value::as_array)
        {
            media_items.extend(items.iter().cloned());
        }
        next_media = page
            .pointer("/media_page/next_offset")
            .and_then(serde_json::Value::as_u64);
    }
    let sequences = query_json(QueryEnvelope::project_sequences(
        summary.project_id,
        summary.project_instance_id,
    ))
    .unwrap_or_else(|_| serde_json::json!({ "project_sequences": [] }));
    let payload = serde_json::json!({
        "timeline_tracks": tracks,
        "clips": clips,
        "timeline_markers": markers,
        "media_page": media,
        "media_items": media_items,
        "project_sequences": sequences.get("project_sequences").cloned().unwrap_or(serde_json::Value::Array(Vec::new())),
    });
    Response::json(
        200,
        serde_json::to_vec(&payload).unwrap_or_else(|_| b"{}".to_vec()),
    )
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
    let mut settings = or_core::ExportSettings::default();
    if let Some(value) = number("bit_depth") {
        settings.video_bit_depth = value as u8;
    }
    settings.video_bitrate_bps = number("video_bitrate_bps");
    settings.video_crf = number("video_crf").map(|value| value as u32);
    settings.audio_codec = request.param("audio_codec").map(str::to_owned);
    settings.audio_bitrate_bps = number("audio_bitrate_bps").map(|value| value as u32);
    if let Some(value) = number("audio_sample_rate") {
        settings.audio_sample_rate = value as u32;
    }
    if let Some(value) = request.param("audio_bit_depth") {
        settings.audio_bit_depth = value.to_owned();
    }
    if let Some(value) = number("audio_channels") {
        settings.audio_channels = value as u32;
    }
    let bound = or_core::export_size_bound_with_settings(
        profile,
        width as u32,
        height as u32,
        or_core::ExportQuality::parse(request.param("quality").unwrap_or("quality")),
        &settings,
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

fn parse_preview_audio_encoding(request: &Request) -> Result<PreviewAudioEncoding, Response> {
    if let Some(raw) = request.param("audio_quality") {
        return PreviewAudioQuality::parse(raw)
            .map(PreviewAudioQuality::encoding)
            .ok_or_else(|| {
                Response::error(
                    400,
                    "WEB_INVALID_AUDIO_QUALITY",
                    "audio_quality must be low, saver or standard",
                )
            });
    }
    let bitrate = request
        .param("bitrate")
        .map(|value| {
            value.parse::<u32>().map_err(|_| {
                Response::error(
                    400,
                    "WEB_INVALID_AUDIO_QUALITY",
                    "bitrate must be an integer in kbps",
                )
            })
        })
        .transpose()?;
    let channels = request
        .param("channels")
        .map(|value| {
            value.parse::<u16>().map_err(|_| {
                Response::error(400, "WEB_INVALID_AUDIO_QUALITY", "channels must be 1 or 2")
            })
        })
        .transpose()?;
    let sample_rate = request
        .param("sample_rate")
        .map(|value| {
            value.parse::<u32>().map_err(|_| {
                Response::error(
                    400,
                    "WEB_INVALID_AUDIO_QUALITY",
                    "sample_rate must be an integer in Hz",
                )
            })
        })
        .transpose()?;
    if bitrate.is_none() && channels.is_none() && sample_rate.is_none() {
        return Ok(PreviewAudioEncoding::default());
    }
    let default = PreviewAudioEncoding::default();
    let bitrate_kbps = bitrate.unwrap_or(default.bitrate_kbps);
    let channels = channels.unwrap_or(default.channels);
    let sample_rate = sample_rate.unwrap_or(default.sample_rate);
    if !(8..=256).contains(&bitrate_kbps) {
        return Err(Response::error(
            400,
            "WEB_INVALID_AUDIO_QUALITY",
            "bitrate must stay between 8 and 256 kbps",
        ));
    }
    if !matches!(channels, 1 | 2) {
        return Err(Response::error(
            400,
            "WEB_INVALID_AUDIO_QUALITY",
            "channels must be 1 or 2",
        ));
    }
    if !matches!(sample_rate, 8_000 | 12_000 | 16_000 | 24_000 | 48_000) {
        return Err(Response::error(
            400,
            "WEB_INVALID_AUDIO_QUALITY",
            "sample_rate must be 8000, 12000, 16000, 24000 or 48000",
        ));
    }
    let quality = if bitrate_kbps <= 32 {
        PreviewAudioQuality::Low
    } else if bitrate_kbps <= 64 {
        PreviewAudioQuality::Saver
    } else {
        PreviewAudioQuality::Standard
    };
    Ok(PreviewAudioEncoding {
        quality,
        bitrate_kbps,
        channels,
        sample_rate,
    })
}

fn lock_audio_cache(context: &Context) -> std::sync::MutexGuard<'_, AudioWindowCache> {
    context
        .audio_cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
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
    let opus_requested = request
        .param("format")
        .is_some_and(|value| value.eq_ignore_ascii_case("opus"));
    let audio_encoding = if opus_requested {
        match parse_preview_audio_encoding(request) {
            Ok(encoding) => encoding,
            Err(response) => return response,
        }
    } else {
        PreviewAudioEncoding::default()
    };
    let audio_encoding_key = audio_encoding.cache_key();
    let describe = surface.host.describe().ok().map(|d| d.summary);
    let audio_key = describe.map(|summary| {
        format!(
            "{}:{}:{}:{}:{}:{}:{}:{}",
            summary.project_instance_id,
            summary.project_revision.value(),
            start_numerator,
            start_denominator,
            duration_numerator,
            duration_denominator,
            "opus",
            audio_encoding_key
        )
    });
    let cached_opus = if opus_requested {
        let mut cache = lock_audio_cache(context);
        cache.clock = cache.clock.wrapping_add(1);
        let clock = cache.clock;
        audio_key.as_ref().and_then(|key| {
            let index = cache
                .entries
                .iter()
                .position(|(entry_key, _, _)| entry_key == key)?;
            let mut entry = cache.entries.remove(index)?;
            entry.2 = clock;
            let bytes = Arc::clone(&entry.1);
            cache.entries.push_back(entry);
            Some(bytes)
        })
    } else {
        None
    };
    let audio = if let Some(bytes) = cached_opus {
        Some((
            "audio/webm",
            bytes,
            Some(("X-OR-Audio-Format", "opus".to_owned(), audio_encoding)),
        ))
    } else if opus_requested {
        match frames.audio_opus_with_encoding(
            start_numerator,
            start_denominator,
            duration_numerator,
            duration_denominator,
            audio_encoding,
        ) {
            Ok(bytes) => {
                let shared = Arc::new(bytes);
                if let Some(key) = audio_key {
                    let mut cache = lock_audio_cache(context);
                    cache.clock = cache.clock.wrapping_add(1);
                    let clock = cache.clock;
                    let size = shared.len();
                    cache.bytes = cache.bytes.saturating_add(size);
                    cache.entries.push_back((key, Arc::clone(&shared), clock));
                    while cache.entries.len() > AUDIO_WINDOW_CACHE_ENTRIES
                        || (cache.bytes > AUDIO_WINDOW_CACHE_BUDGET_BYTES
                            && cache.entries.len() > 1)
                    {
                        let Some((_, removed_bytes, _)) = cache.entries.pop_front() else {
                            break;
                        };
                        cache.bytes = cache.bytes.saturating_sub(removed_bytes.len());
                    }
                }
                Some((
                    "audio/webm",
                    shared,
                    Some(("X-OR-Audio-Format", "opus".to_owned(), audio_encoding)),
                ))
            }
            Err(_) => None,
        }
    } else {
        None
    };
    let audio = match audio {
        Some(audio) => Some(audio),
        None => match frames.audio_wav(
            start_numerator,
            start_denominator,
            duration_numerator,
            duration_denominator,
        ) {
            Ok(bytes) => Some(("audio/wav", Arc::new(bytes), None)),
            Err(error) => return Response::error(503, &error.code, &error.message),
        },
    };
    let Some((content_type, bytes, extra_headers)) = audio else {
        return Response::error(503, "WEB_AUDIO_UNSUPPORTED", "audio window unavailable");
    };
    let length = bytes.len() as u64;
    let mut header_list = vec![("Accept-Ranges", "bytes".to_owned())];
    if let Some((format_name, value, encoding)) = extra_headers {
        header_list.push((format_name, value));
        header_list.push(("X-OR-Audio-Quality", encoding.quality.as_str().to_owned()));
        header_list.push(("X-OR-Audio-Bitrate", encoding.bitrate_kbps.to_string()));
        header_list.push(("X-OR-Audio-Channels", encoding.channels.to_string()));
        header_list.push(("X-OR-Audio-Sample-Rate", encoding.sample_rate.to_string()));
    }
    match request
        .header("range")
        .map(|header| parse_range(header, length))
    {
        None => Response::Shared {
            status: 200,
            content_type,
            headers: header_list,
            body: bytes,
        },
        Some(Ok(range)) => {
            let start = range.start as usize;
            let end = (range.end as usize + 1).min(bytes.len());
            header_list.push((
                "Content-Range",
                format!("bytes {}-{}/{}", range.start, range.end, length),
            ));
            Response::SharedRange {
                status: 206,
                content_type,
                headers: header_list,
                body: bytes,
                offset: start,
                length: end.saturating_sub(start),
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
    let preset = match request.param("preset") {
        None => None,
        Some(raw) => match PreviewPreset::parse(raw) {
            Some(preset) => Some(preset),
            None => {
                return Response::error(
                    400,
                    "WEB_INVALID_PRESET",
                    "preview preset must be 144p, 360p, 720p or 1080p",
                );
            }
        },
    };
    let max_width = if preset.is_some() {
        3840
    } else {
        request
            .param("max_width")
            .and_then(|value| value.parse::<u32>().ok())
            .unwrap_or(1280)
            .clamp(64, 3840)
    };
    frames.note_web_preview(preset);
    match frames.frame_shared(FrameRequest {
        numerator,
        denominator,
        max_width,
        preset,
    }) {
        Ok(reply) => {
            let mut headers = vec![
                (
                    "X-OR-Preview-Preset",
                    preset
                        .map(PreviewPreset::as_str)
                        .unwrap_or("standard")
                        .to_owned(),
                ),
                ("X-OR-Preview-Width", reply.width.to_string()),
                ("X-OR-Preview-Height", reply.height.to_string()),
                ("X-OR-Preview-Sequence", reply.frame_sequence.to_string()),
                (
                    "X-OR-Preview-Cached",
                    if reply.cached { "1" } else { "0" }.to_owned(),
                ),
            ];
            if let Some(preset) = preset {
                headers.push(("X-OR-Preview-Max-Fps", preset.max_fps().to_string()));
            }
            Response::Shared {
                status: 200,
                content_type: reply.content_type,
                headers,
                body: reply.bytes,
            }
        }
        Err(error) => Response::error(409, &error.code, &error.message),
    }
}

/// Writes the event stream until the client goes away.
///
/// The stream works at Home too: the shared workspace announces tab, active-project
/// and recent-project changes even when no project is open, and project edits
/// arrive from the active host's own subscription when one exists.
fn write_events(
    _request: &Request,
    context: &Context,
    writer: &mut TcpStream,
) -> std::io::Result<()> {
    let mut receiver = context
        .projects
        .surface()
        .and_then(|surface| surface.host.subscribe_events().ok());
    writer.write_all(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store, private\r\nConnection: close\r\n\r\n",
    )?;
    writer.flush()?;
    // A comment frame tells the browser the stream is open before the first
    // edit, so a reconnect is not mistaken for a silent failure.
    writer.write_all(b": connected\r\n\r\n")?;
    writer.flush()?;
    let mut last_generation = workspace_generation();
    let mut last_export_queue: Option<String> = None;
    while !context.stopping.load(Ordering::SeqCst) {
        match receiver.as_ref() {
            Some(active) => match active.recv_timeout(Duration::from_millis(250)) {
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
                        receiver = None;
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => receiver = None,
            },
            None => {
                thread::sleep(Duration::from_millis(200));
            }
        }
        let generation = workspace_generation();
        if generation != last_generation {
            last_generation = generation;
            let payload = serde_json::json!({
                "sequence": generation,
                "kind": "workspace_changed",
            });
            if write!(
                writer,
                "event: workspace_changed\r\ndata: {payload}\r\n\r\n"
            )
            .is_err()
            {
                return Ok(());
            }
            if writer.flush().is_err() {
                return Ok(());
            }
        }
        if let Ok(queue_json) = serde_json::to_string(&or_core::export_queue().snapshot())
            && last_export_queue.as_deref() != Some(queue_json.as_str())
        {
            last_export_queue = Some(queue_json.clone());
            if write!(writer, "event: export_queue\r\ndata: {queue_json}\r\n\r\n").is_err() {
                return Ok(());
            }
            if writer.flush().is_err() {
                return Ok(());
            }
        }
    }
    Ok(())
}

/// Serves one file from a staged Flutter web build, or `None` when it is not a
/// servable path. The path is decoded and refused rather than normalised: `..`
/// means the browser asked for a file outside the build.
fn static_file(root: &std::path::Path, request: &Request) -> Option<Response> {
    let relative = if request.path == "/" {
        "index.html".to_owned()
    } else {
        request.path.trim_start_matches('/').to_owned()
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
    let name = file
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("index.html");
    let versioned = request.param("v").is_some();
    let cache = if versioned {
        "public, max-age=31536000, immutable"
    } else if cache_never_asset(name) {
        "no-cache, must-revalidate"
    } else {
        "public, max-age=3600"
    };
    Some(serve_static_bytes(
        request,
        name,
        bytes,
        content_type_for(name),
        cache,
    ))
}

fn cache_never_asset(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".html")
        || lower.ends_with(".js")
        || lower.ends_with(".mjs")
        || lower.ends_with(".css")
        || lower.ends_with(".json")
        || lower.ends_with(".webmanifest")
        || lower == "sw.js"
        || lower == "flutter_service_worker.js"
}

fn compressible_asset(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".html")
        || lower.ends_with(".css")
        || lower.ends_with(".js")
        || lower.ends_with(".mjs")
        || lower.ends_with(".json")
        || lower.ends_with(".webmanifest")
        || lower.ends_with(".svg")
        || lower.ends_with(".txt")
        || lower.ends_with(".wasm")
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn accepts_encoding(header: Option<&str>, wanted: &str) -> bool {
    let Some(header) = header else { return false };
    header.split(',').any(|part| {
        let mut pieces = part.trim().split(';');
        let name = pieces
            .next()
            .unwrap_or("")
            .trim()
            .eq_ignore_ascii_case(wanted);
        if !name {
            return false;
        }
        let q = pieces
            .find_map(|piece| {
                piece
                    .trim()
                    .strip_prefix("q=")
                    .and_then(|q| q.parse::<f32>().ok())
            })
            .unwrap_or(1.0);
        q > 0.0
    })
}

fn compress_bytes(bytes: &[u8], encoding: &str) -> Option<Vec<u8>> {
    match encoding {
        "br" => {
            let mut out = Vec::new();
            {
                let mut writer = brotli::CompressorWriter::new(&mut out, 4096, 5, 22);
                writer.write_all(bytes).ok()?;
            }
            Some(out)
        }
        "gzip" => {
            let mut encoder =
                flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            encoder.write_all(bytes).ok()?;
            encoder.finish().ok()
        }
        _ => None,
    }
}

fn etag_matches(request: &Request, etag: &str) -> bool {
    request.header("if-none-match").is_some_and(|header| {
        header
            .split(',')
            .any(|candidate| candidate.trim() == "*" || candidate.trim() == etag)
    })
}

fn serve_static_bytes(
    request: &Request,
    name: &str,
    bytes: Vec<u8>,
    content_type: &'static str,
    cache_control: &'static str,
) -> Response {
    let etag = format!("\"{:016x}\"", fnv1a(&bytes));
    let mut headers: Vec<(&'static str, String)> = vec![
        ("ETag", etag.clone()),
        ("Cache-Control", cache_control.to_owned()),
        ("Vary", "Accept-Encoding".to_owned()),
    ];
    if etag_matches(request, &etag) {
        return Response::WithHeaders {
            status: 304,
            content_type,
            headers,
            body: Vec::new(),
        };
    }
    let mut body = bytes;
    if compressible_asset(name) && body.len() >= 256 {
        let accept = request.header("accept-encoding");
        let encoding = if accepts_encoding(accept, "br") {
            Some("br")
        } else if accepts_encoding(accept, "gzip") {
            Some("gzip")
        } else {
            None
        };
        if let Some(encoding) = encoding
            && let Some(compressed) = compress_bytes(&body, encoding)
        {
            body = compressed;
            headers.push(("Content-Encoding", encoding.to_owned()));
        }
    }
    Response::WithHeaders {
        status: 200,
        content_type,
        headers,
        body,
    }
}

fn project_file_id(path: &std::path::Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    value.get("project")?.get("id")?.as_str().map(str::to_owned)
}

fn sanitize_upload_name(raw: &str) -> String {
    let base = raw
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("upload")
        .trim()
        .trim_start_matches('.')
        .replace(['\0', ':', '*', '?', '"', '<', '>', '|'], "_");
    if base.is_empty() || base == "." || base == ".." {
        "upload".to_owned()
    } else {
        base
    }
}

fn unique_child_path(directory: &std::path::Path, name: &str) -> PathBuf {
    let candidate = directory.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, extension),
        _ => (name, ""),
    };
    let mut counter = 1u32;
    loop {
        let numbered = if extension.is_empty() {
            format!("{stem}-{counter}")
        } else {
            format!("{stem}-{counter}.{extension}")
        };
        let path = directory.join(numbered);
        if !path.exists() {
            return path;
        }
        counter += 1;
    }
}

fn move_no_overwrite(temporary: &std::path::Path, preferred: PathBuf) -> Result<PathBuf, String> {
    let mut candidate = preferred;
    if candidate.exists() {
        let parent = candidate
            .parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let name = candidate
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "upload".to_owned());
        candidate = unique_child_path(&parent, &name);
    }
    match std::fs::hard_link(temporary, &candidate) {
        Ok(()) => {
            let _ = std::fs::remove_file(temporary);
            Ok(candidate)
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            let parent = candidate
                .parent()
                .map(std::path::Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."));
            let name = candidate
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "upload".to_owned());
            let alternate = unique_child_path(&parent, &name);
            std::fs::hard_link(temporary, &alternate)
                .map_err(|error| format!("the upload could not be finalized: {error}"))?;
            let _ = std::fs::remove_file(temporary);
            Ok(alternate)
        }
        Err(error) => Err(format!("the upload could not be finalized: {error}")),
    }
}

fn upload_chunk_request(head: &crate::http::Head) -> bool {
    head.path.starts_with("/api/uploads/") && head.path.ends_with("/chunk")
}

fn upload_session_json(session: &UploadSession) -> serde_json::Value {
    serde_json::json!({
        "upload_id": session.id,
        "name": session.name,
        "kind": session.kind,
        "received": session.received,
        "size": session.declared_size,
        "chunk_size": session.chunk_size,
        "state": session.state,
        "error_code": session.error_code,
        "message": session.error_message,
        "sha256": session.verified_sha256,
        "final_path": session.final_path.as_ref().map(|path| path.to_string_lossy().into_owned()),
    })
}

fn upload_start(request: &Request, context: &Context) -> Response {
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must be JSON");
    };
    let Some(name_raw) = body
        .get("name")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
    else {
        return Response::error(400, "WEB_UPLOAD_NAME_REQUIRED", "an upload needs a name");
    };
    let declared_size = match body.get("size") {
        Some(value) if value.is_null() => None,
        Some(value) => match value.as_u64() {
            Some(size) => Some(size),
            None => {
                return Response::error(
                    400,
                    "WEB_UPLOAD_SIZE_INVALID",
                    "the declared upload size must be a whole number of bytes",
                );
            }
        },
        None => None,
    };
    if declared_size.is_some_and(|size| size > crate::http::MAX_UPLOAD_BYTES) {
        return Response::error(
            400,
            "WEB_UPLOAD_TOO_LARGE",
            "the declared upload is larger than this surface accepts",
        );
    }
    let expected_sha256 = body
        .get("sha256")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.to_ascii_lowercase());
    if expected_sha256
        .as_deref()
        .is_some_and(|value| value.len() != 64 || !value.chars().all(|c| c.is_ascii_hexdigit()))
    {
        return Response::error(
            400,
            "WEB_UPLOAD_SHA_INVALID",
            "sha256 must be 64 hexadecimal characters",
        );
    }
    let requested_kind = body
        .get("kind")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let is_project = requested_kind.eq_ignore_ascii_case("project")
        || name_raw.to_ascii_lowercase().ends_with(".orproj");
    let upload_id = or_core::ProjectId::generate().to_string();
    let active = context.projects.surface().and_then(|surface| {
        let summary = surface.host.describe().ok()?.summary;
        Some((
            summary.project_instance_id.to_string(),
            surface.host.project_path(),
        ))
    });
    let (kind, project_instance_id, final_dir, final_name, final_path) = if is_project {
        if !name_raw.to_ascii_lowercase().ends_with(".orproj") {
            return Response::error(
                400,
                "WEB_PROJECT_UPLOAD_NOT_PROJECT",
                "a project upload must be a .orproj file",
            );
        }
        let directory = active
            .as_ref()
            .and_then(|(_, path)| path.as_ref())
            .and_then(|path| path.parent())
            .map(std::path::Path::to_path_buf)
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .map(|home| home.join("OR Projects"))
            })
            .unwrap_or_else(|| PathBuf::from("."));
        if let Err(error) = std::fs::create_dir_all(&directory) {
            return Response::error(500, "WEB_PROJECT_FOLDER_UNWRITABLE", &error.to_string());
        }
        let name = sanitize_upload_name(name_raw);
        let final_path = unique_child_path(&directory, &name);
        (
            "project".to_owned(),
            active
                .as_ref()
                .map(|(id, _)| id.clone())
                .unwrap_or_default(),
            directory,
            name,
            Some(final_path),
        )
    } else {
        let Some(surface) = context.projects.surface() else {
            return Response::error(
                409,
                "WEB_IMPORT_NO_PROJECT",
                "Open a project before uploading media to the host.",
            );
        };
        let Some(importer) = surface.imports.as_deref() else {
            return Response::error(
                503,
                "WEB_IMPORT_UNSUPPORTED",
                "this surface has no media importer",
            );
        };
        let destination = match importer.upload_destination(name_raw) {
            Ok(path) => path,
            Err(error) => return Response::error(503, &error.code, &error.message),
        };
        let directory = destination
            .parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let name = destination
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| sanitize_upload_name(name_raw));
        (
            "media".to_owned(),
            active
                .as_ref()
                .map(|(id, _)| id.clone())
                .unwrap_or_default(),
            directory,
            name,
            Some(destination),
        )
    };
    let temp_path = final_dir.join(format!(".or-upload-{upload_id}.part"));
    if let Err(error) = std::fs::File::create(&temp_path) {
        return Response::error(500, "WEB_UPLOAD_UNWRITABLE", &error.to_string());
    }
    let session = UploadSession {
        id: upload_id.clone(),
        name: final_name,
        kind,
        project_instance_id,
        temp_path,
        final_dir,
        declared_size,
        expected_sha256: expected_sha256.clone(),
        received: 0,
        chunk_size: 1024 * 1024,
        state: "uploading".to_owned(),
        final_path,
        error_code: None,
        error_message: None,
        verified_sha256: None,
    };
    let answer = upload_session_json(&session);
    if let Ok(mut uploads) = context.uploads.lock() {
        uploads.insert(upload_id, session);
    } else {
        return Response::error(
            500,
            "WEB_STATE_UNAVAILABLE",
            "the upload table is unavailable",
        );
    }
    Response::json(200, answer.to_string().into_bytes())
}

fn upload_status(upload_id: &str, context: &Context) -> Response {
    let Ok(uploads) = context.uploads.lock() else {
        return Response::error(
            500,
            "WEB_STATE_UNAVAILABLE",
            "the upload table is unavailable",
        );
    };
    let Some(session) = uploads.get(upload_id) else {
        return Response::error(404, "WEB_UPLOAD_NOT_FOUND", "no upload has that id");
    };
    Response::json(200, upload_session_json(session).to_string().into_bytes())
}

fn upload_chunk(
    head: &crate::http::Head,
    reader: &mut BufReader<TcpStream>,
    context: &Context,
) -> Response {
    let Some(upload_id) = head
        .path
        .strip_prefix("/api/uploads/")
        .and_then(|rest| rest.strip_suffix("/chunk"))
        .filter(|id| !id.is_empty())
    else {
        return Response::error(
            400,
            "WEB_UPLOAD_PATH_INVALID",
            "that is not an upload chunk path",
        );
    };
    let session = {
        let Ok(uploads) = context.uploads.lock() else {
            return Response::error(
                500,
                "WEB_STATE_UNAVAILABLE",
                "the upload table is unavailable",
            );
        };
        let Some(session) = uploads.get(upload_id).cloned() else {
            return Response::error(404, "WEB_UPLOAD_NOT_FOUND", "no upload has that id");
        };
        session
    };
    if session.state != "uploading" && session.state != "uploaded" {
        return Response::error(
            409,
            "WEB_UPLOAD_NOT_ACTIVE",
            "this upload is not accepting chunks; retry or start it again",
        );
    }
    let offset = head
        .param("offset")
        .and_then(|value| value.parse::<u64>().ok())
        .or_else(|| {
            head.headers
                .get("x-upload-offset")
                .and_then(|value| value.parse::<u64>().ok())
        });
    let Some(offset) = offset else {
        return Response::error(
            400,
            "WEB_UPLOAD_OFFSET_REQUIRED",
            "a chunk needs its byte offset",
        );
    };
    if offset != session.received {
        return Response::json(
            409,
            serde_json::json!({
                "code": "WEB_UPLOAD_OFFSET_MISMATCH",
                "message": "the chunk does not start where the host stopped",
                "received": session.received,
                "expected_offset": session.received,
            })
            .to_string()
            .into_bytes(),
        );
    }
    let end = offset.saturating_add(head.content_length);
    if let Some(size) = session.declared_size
        && end > size
    {
        return Response::error(
            400,
            "WEB_UPLOAD_SIZE_MISMATCH",
            "this chunk extends past the declared upload size",
        );
    }
    if head.content_length > crate::http::MAX_UPLOAD_BYTES {
        return Response::error(400, "WEB_UPLOAD_TOO_LARGE", "the chunk is too large");
    }
    let Ok(mut file) = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&session.temp_path)
    else {
        return Response::error(
            500,
            "WEB_UPLOAD_UNWRITABLE",
            "the upload file cannot be opened",
        );
    };
    if file.set_len(offset).is_err() || file.seek(SeekFrom::Start(offset)).is_err() {
        return Response::error(
            500,
            "WEB_UPLOAD_UNWRITABLE",
            "the upload file cannot be positioned",
        );
    }
    let copied = copy_body_to(reader, head, &mut file);
    let new_len = match copied {
        Ok(copied) => offset + copied,
        Err(error) => {
            let _ = file.set_len(offset);
            return Response::error(
                400,
                "WEB_UPLOAD_INTERRUPTED",
                &format!("the chunk was interrupted at offset {offset}: {error}"),
            );
        }
    };
    drop(file);
    let complete = session.declared_size == Some(new_len);
    let answer = {
        let Ok(mut uploads) = context.uploads.lock() else {
            return Response::error(
                500,
                "WEB_STATE_UNAVAILABLE",
                "the upload table is unavailable",
            );
        };
        let Some(active) = uploads.get_mut(upload_id) else {
            return Response::error(404, "WEB_UPLOAD_NOT_FOUND", "no upload has that id");
        };
        active.received = new_len;
        if complete {
            active.state = "uploaded".to_owned();
        }
        serde_json::json!({
            "upload_id": upload_id,
            "received": new_len,
            "next_offset": new_len,
            "complete": complete,
            "state": active.state,
        })
    };
    Response::json(200, answer.to_string().into_bytes())
}

fn upload_control(path: &str, request: &Request, context: &Context) -> Route {
    let Some(rest) = path.strip_prefix("/api/uploads/") else {
        return Route::Respond(Response::error(
            404,
            "WEB_NOT_FOUND",
            "no route answers that path",
        ));
    };
    let Some((upload_id, action)) = rest.split_once('/') else {
        return Route::Respond(Response::error(
            400,
            "WEB_UPLOAD_ACTION_REQUIRED",
            "an upload action is needed",
        ));
    };
    let response = match action {
        "finish" if request.method == "POST" => upload_finish(upload_id, request, context),
        "cancel" if request.method == "POST" || request.method == "DELETE" => {
            let removed = context
                .uploads
                .lock()
                .ok()
                .and_then(|mut uploads| uploads.remove(upload_id));
            if let Some(session) = removed {
                let _ = std::fs::remove_file(&session.temp_path);
                Response::json(
                    200,
                    serde_json::json!({"ok": true, "cancelled": true, "upload_id": upload_id})
                        .to_string()
                        .into_bytes(),
                )
            } else {
                Response::error(404, "WEB_UPLOAD_NOT_FOUND", "no upload has that id")
            }
        }
        "retry" if request.method == "POST" => upload_retry(upload_id, context),
        _ => Response::error(
            405,
            "WEB_UPLOAD_METHOD",
            "that upload action is not available",
        ),
    };
    Route::Respond(response)
}

fn upload_retry(upload_id: &str, context: &Context) -> Response {
    let Ok(mut uploads) = context.uploads.lock() else {
        return Response::error(
            500,
            "WEB_STATE_UNAVAILABLE",
            "the upload table is unavailable",
        );
    };
    let Some(session) = uploads.get_mut(upload_id) else {
        return Response::error(404, "WEB_UPLOAD_NOT_FOUND", "no upload has that id");
    };
    if let Ok(file) = std::fs::OpenOptions::new()
        .write(true)
        .open(&session.temp_path)
    {
        let _ = file.set_len(0);
    }
    session.received = 0;
    session.state = "uploading".to_owned();
    session.error_code = None;
    session.error_message = None;
    session.verified_sha256 = None;
    Response::json(200, upload_session_json(session).to_string().into_bytes())
}

fn sha256_file(path: &std::path::Path) -> Result<String, std::io::Error> {
    let mut file = std::fs::File::open(path)?;
    let mut state = Sha256State::new();
    let mut buffer = vec![0u8; crate::http::WRITE_CHUNK];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        state.update(&buffer[..read]);
    }
    Ok(state.hex())
}

/// SHA-256 (FIPS 180-4) for upload integrity verification, in-process so a host
/// without network or extra crates can still verify every resumed upload.
struct Sha256State {
    h: [u32; 8],
    buffer: [u8; 64],
    buffered: usize,
    length_bits: u64,
}

impl Sha256State {
    fn new() -> Self {
        Self {
            h: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            buffer: [0; 64],
            buffered: 0,
            length_bits: 0,
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.length_bits = self.length_bits.wrapping_add((data.len() as u64) * 8);
        if self.buffered > 0 {
            let take = (64 - self.buffered).min(data.len());
            self.buffer[self.buffered..self.buffered + take].copy_from_slice(&data[..take]);
            self.buffered += take;
            data = &data[take..];
            if self.buffered == 64 {
                let block = self.buffer;
                self.compress(&block);
                self.buffered = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buffer[..data.len()].copy_from_slice(data);
            self.buffered = data.len();
        }
    }

    fn finish(mut self) -> [u8; 32] {
        let bit_len = self.length_bits;
        self.buffer[self.buffered] = 0x80;
        self.buffered += 1;
        if self.buffered > 56 {
            for byte in &mut self.buffer[self.buffered..] {
                *byte = 0;
            }
            let block = self.buffer;
            self.compress(&block);
            self.buffered = 0;
        }
        for byte in &mut self.buffer[self.buffered..56] {
            *byte = 0;
        }
        self.buffer[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let block = self.buffer;
        self.compress(&block);
        let mut out = [0u8; 32];
        for (index, word) in self.h.iter().enumerate() {
            out[index * 4..index * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    fn hex(self) -> String {
        let bytes = self.finish();
        let mut text = String::with_capacity(64);
        for byte in bytes {
            text.push_str(&format!("{byte:02x}"));
        }
        text
    }

    fn compress(&mut self, block: &[u8; 64]) {
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
            0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
            0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
            0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
            0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
            0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
            0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
            0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
            0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
            0xc67178f2,
        ];
        let mut w = [0u32; 64];
        for index in 0..16 {
            w[index] = u32::from_be_bytes([
                block[index * 4],
                block[index * 4 + 1],
                block[index * 4 + 2],
                block[index * 4 + 3],
            ]);
        }
        for index in 16..64 {
            let s0 = w[index - 15].rotate_right(7)
                ^ w[index - 15].rotate_right(18)
                ^ (w[index - 15] >> 3);
            let s1 = w[index - 2].rotate_right(17)
                ^ w[index - 2].rotate_right(19)
                ^ (w[index - 2] >> 10);
            w[index] = w[index - 16]
                .wrapping_add(s0)
                .wrapping_add(w[index - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.h;
        for index in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[index])
                .wrapping_add(w[index]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        self.h[0] = self.h[0].wrapping_add(a);
        self.h[1] = self.h[1].wrapping_add(b);
        self.h[2] = self.h[2].wrapping_add(c);
        self.h[3] = self.h[3].wrapping_add(d);
        self.h[4] = self.h[4].wrapping_add(e);
        self.h[5] = self.h[5].wrapping_add(f);
        self.h[6] = self.h[6].wrapping_add(g);
        self.h[7] = self.h[7].wrapping_add(h);
    }
}

fn upload_finish(upload_id: &str, request: &Request, context: &Context) -> Response {
    let body = request.json().unwrap_or_else(|| serde_json::json!({}));
    let body_size = body.get("size").and_then(serde_json::Value::as_u64);
    let body_sha = body
        .get("sha256")
        .and_then(serde_json::Value::as_str)
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty());
    if body_sha
        .as_deref()
        .is_some_and(|value| value.len() != 64 || !value.chars().all(|c| c.is_ascii_hexdigit()))
    {
        return Response::error(
            400,
            "WEB_UPLOAD_SHA_INVALID",
            "sha256 must be 64 hexadecimal characters",
        );
    }
    let session = {
        let Ok(mut uploads) = context.uploads.lock() else {
            return Response::error(
                500,
                "WEB_STATE_UNAVAILABLE",
                "the upload table is unavailable",
            );
        };
        let Some(session) = uploads.get_mut(upload_id) else {
            return Response::error(404, "WEB_UPLOAD_NOT_FOUND", "no upload has that id");
        };
        if session.state == "finishing" {
            return Response::error(
                409,
                "WEB_UPLOAD_BUSY",
                "this upload is already being finalized",
            );
        }
        session.state = "finishing".to_owned();
        session.clone()
    };
    let mark_failed = |code: &str, message: &str| -> Response {
        if let Ok(mut uploads) = context.uploads.lock()
            && let Some(active) = uploads.get_mut(upload_id)
        {
            active.state = "failed".to_owned();
            active.error_code = Some(code.to_owned());
            active.error_message = Some(message.to_owned());
            return Response::json(400, upload_session_json(active).to_string().into_bytes());
        }
        Response::error(400, code, message)
    };
    let declared_size = session.declared_size.or(body_size);
    let expected_sha = session.expected_sha256.clone().or(body_sha);
    let metadata = match std::fs::metadata(&session.temp_path) {
        Ok(metadata) => metadata,
        Err(error) => return mark_failed("WEB_UPLOAD_MISSING", &error.to_string()),
    };
    let actual_size = metadata.len();
    if let Some(size) = declared_size
        && size != actual_size
    {
        return mark_failed(
            "WEB_UPLOAD_SIZE_MISMATCH",
            &format!("the upload is {actual_size} bytes but {size} bytes were declared"),
        );
    }
    let verified_sha = match sha256_file(&session.temp_path) {
        Ok(sha) => sha,
        Err(error) => return mark_failed("WEB_UPLOAD_UNREADABLE", &error.to_string()),
    };
    if let Some(expected) = expected_sha.as_deref()
        && expected != verified_sha.as_str()
    {
        return mark_failed(
            "WEB_UPLOAD_INTEGRITY_MISMATCH",
            &format!("sha256 was {verified_sha}, not the declared {expected}"),
        );
    }
    let preferred = session.final_path.clone().unwrap_or_else(|| {
        unique_child_path(
            &session.final_dir,
            &format!("{}-{}", session.id, session.name),
        )
    });
    let final_path = match move_no_overwrite(&session.temp_path, preferred) {
        Ok(path) => path,
        Err(message) => return mark_failed("WEB_UPLOAD_FINALIZE_FAILED", &message),
    };
    let final_str = final_path.to_string_lossy().into_owned();
    if session.kind == "project" {
        // A copy of an already-open project carries the same project id. The
        // canonical workspace keys tabs by project id, so opening it would
        // silently replace the tab's path or vanish on the next sync. Refuse
        // it clearly and roll the upload back rather than losing the tab.
        let duplicate = project_file_id(&final_path).and_then(|id| {
            context
                .projects
                .list_projects()
                .into_iter()
                .find(|project| {
                    project
                        .get("project_id")
                        .and_then(serde_json::Value::as_str)
                        == Some(id.as_str())
                        && project.get("path").and_then(serde_json::Value::as_str)
                            != Some(final_str.as_str())
                })
        });
        if let Some(existing) = duplicate {
            let _ = std::fs::remove_file(&final_path);
            if let Ok(mut uploads) = context.uploads.lock() {
                uploads.remove(upload_id);
            }
            let body = serde_json::json!({
                "succeeded": false,
                "kind": "project",
                "error_code": "WEB_PROJECT_ALREADY_OPEN",
                "message": format!(
                    "This project is already open from {}. Close it before importing this copy.",
                    existing
                        .get("path")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("another tab")
                ),
            });
            return Response::json(409, body.to_string().into_bytes());
        }
        match context.projects.open_project(&final_str) {
            Ok(()) => {
                if let Ok(mut uploads) = context.uploads.lock() {
                    uploads.remove(upload_id);
                }
                notify_workspace_changed();
                Response::json(
                    200,
                    serde_json::json!({
                        "succeeded": true,
                        "kind": "project",
                        "path": final_str,
                        "sha256": verified_sha,
                        "size": actual_size,
                    })
                    .to_string()
                    .into_bytes(),
                )
            }
            Err(error) => {
                let _ = std::fs::remove_file(&final_path);
                if let Ok(mut uploads) = context.uploads.lock() {
                    uploads.remove(upload_id);
                }
                Response::json(
                    400,
                    serde_json::json!({
                        "succeeded": false,
                        "kind": "project",
                        "error_code": error.code,
                        "message": error.message,
                    })
                    .to_string()
                    .into_bytes(),
                )
            }
        }
    } else {
        let surface = context.projects.surface_for(&session.project_instance_id);
        let Some(importer) = surface.and_then(|surface| surface.imports.clone()) else {
            let _ = std::fs::remove_file(&final_path);
            return mark_failed(
                "WEB_IMPORT_NO_PROJECT",
                "the project this upload belongs to is no longer open",
            );
        };
        let outcome = match importer.import(&final_str) {
            Ok(outcome) => outcome,
            Err(error) => {
                let _ = std::fs::remove_file(&final_path);
                return mark_failed(&error.code, &error.message);
            }
        };
        if !outcome.succeeded {
            let _ = std::fs::remove_file(&final_path);
        }
        if let Ok(mut uploads) = context.uploads.lock() {
            uploads.remove(upload_id);
        }
        Response::json(
            200,
            serde_json::json!({
                "succeeded": outcome.succeeded,
                "kind": "media",
                "source": final_str,
                "path": final_str,
                "error_code": outcome.error_code,
                "message": outcome.message,
                "sha256": verified_sha,
                "size": actual_size,
            })
            .to_string()
            .into_bytes(),
        )
    }
}

fn host_browse(request: &Request, context: &Context) -> Response {
    let scope = request.param("scope").unwrap_or("projects");
    let limit = request
        .param("limit")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(100)
        .clamp(1, 200);
    let offset = request
        .param("offset")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0)
        .min(100_000);
    match scope {
        "projects" => {
            let mut items: Vec<serde_json::Value> = Vec::new();
            if let Response::Body { body, .. } = project_recent(context)
                && let Ok(value) = serde_json::from_slice::<serde_json::Value>(&body)
            {
                for row in value
                    .get("projects")
                    .and_then(serde_json::Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    let Some(path) = row.get("path").and_then(serde_json::Value::as_str) else {
                        continue;
                    };
                    let metadata = std::fs::metadata(path).ok();
                    items.push(serde_json::json!({
                        "kind": "project",
                        "name": row.get("name").and_then(serde_json::Value::as_str).unwrap_or("Project"),
                        "path": path,
                        "open": row.get("open").and_then(serde_json::Value::as_bool).unwrap_or(false),
                        "size": metadata.as_ref().map(|meta| meta.len()),
                        "modified_ms": metadata.as_ref().and_then(|meta| meta.modified().ok()).and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map(|duration| duration.as_millis() as u64),
                    }));
                }
            }
            let total = items.len();
            let items: Vec<_> = items.into_iter().skip(offset).take(limit).collect();
            let roots: Vec<String> = permitted_export_roots(context)
                .into_iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect();
            Response::json(
                200,
                serde_json::json!({
                    "scope": scope,
                    "items": items,
                    "total": total,
                    "next_offset": if offset + limit < total { Some(offset + limit) } else { None },
                    "roots": roots,
                })
                .to_string()
                .into_bytes(),
            )
        }
        "media" => {
            let Some(surface) = context.projects.surface() else {
                return Response::json(
                    200,
                    serde_json::json!({"scope": scope, "items": [], "total": 0, "next_offset": null, "roots": []}).to_string().into_bytes(),
                );
            };
            let Ok((project_id, instance_id)) = describe_envelope(context) else {
                return Response::error(
                    503,
                    "WEB_STATE_UNAVAILABLE",
                    "the project is not readable",
                );
            };
            let query = request.param("query");
            let envelope = ApplicationRequest::Query(QueryEnvelope::media_list(
                project_id,
                instance_id,
                offset,
                limit.min(100),
                query,
            ));
            let mut items = Vec::new();
            let mut total = offset;
            let mut next = None;
            match surface.host.application(envelope) {
                Ok(ApplicationResponse::Query(result)) => {
                    let value = serde_json::to_value(&result).ok();
                    let page = value.as_ref().and_then(|value| value.get("media_page"));
                    if let Some(rows) = page
                        .and_then(|page| page.get("items"))
                        .and_then(serde_json::Value::as_array)
                    {
                        for row in rows {
                            total += 1;
                            let name = media_json_name(row);
                            let path = media_json_path(row);
                            let metadata =
                                path.as_ref().and_then(|path| std::fs::metadata(path).ok());
                            items.push(serde_json::json!({
                                "kind": "media",
                                "media_id": row.get("id").and_then(serde_json::Value::as_str),
                                "name": name,
                                "path": path.as_ref().map(|path| path.to_string_lossy().into_owned()),
                                "size": metadata.as_ref().map(|meta| meta.len()),
                                "modified_ms": metadata.as_ref().and_then(|meta| meta.modified().ok()).and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map(|duration| duration.as_millis() as u64),
                            }));
                        }
                    }
                    next = page
                        .and_then(|page| page.get("next_offset"))
                        .and_then(serde_json::Value::as_u64);
                }
                Ok(ApplicationResponse::Error(error)) => {
                    return Response::json(
                        409,
                        serde_json::json!({"code": error.code, "message": error.to_string()})
                            .to_string()
                            .into_bytes(),
                    );
                }
                Ok(_) => {}
                Err(error) => return host_error(error),
            }
            let roots: Vec<String> = permitted_export_roots(context)
                .into_iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect();
            Response::json(
                200,
                serde_json::json!({
                    "scope": scope,
                    "items": items,
                    "total": total,
                    "next_offset": next,
                    "roots": roots,
                })
                .to_string()
                .into_bytes(),
            )
        }
        "exports" => {
            let mut items = Vec::new();
            let roots = permitted_export_roots(context);
            let mut seen = std::collections::HashSet::new();
            let mut collect = |path: PathBuf| {
                let Ok(canonical) = std::fs::canonicalize(&path) else {
                    return;
                };
                if !seen.insert(canonical.clone()) {
                    return;
                }
                let Some(name) = canonical.file_name().and_then(|name| name.to_str()) else {
                    return;
                };
                if name.starts_with('.') || name.to_ascii_lowercase().ends_with(".orproj") {
                    return;
                }
                let metadata = std::fs::metadata(&canonical).ok();
                let is_dir = metadata.as_ref().is_some_and(|meta| meta.is_dir());
                let extension = canonical
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let is_export_dir =
                    is_dir && (name.ends_with("-frames") || name.ends_with("_frames"));
                let is_export_file = matches!(
                    extension.as_str(),
                    "mp4" | "mkv" | "mov" | "webm" | "wav" | "m4a" | "zip"
                );
                if !is_export_dir && !is_export_file {
                    return;
                }
                let download = format!(
                    "/api/export/download?path={}",
                    crate::http::percent_encode(&canonical.to_string_lossy())
                );
                items.push(serde_json::json!({
                    "kind": "export",
                    "name": name,
                    "path": canonical.to_string_lossy(),
                    "size": metadata.as_ref().filter(|meta| !meta.is_dir()).map(|meta| meta.len()),
                    "modified_ms": metadata.as_ref().and_then(|meta| meta.modified().ok()).and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map(|duration| duration.as_millis() as u64),
                    "is_directory": is_dir,
                    "download_url": download,
                }));
            };
            for root in &roots {
                if let Ok(entries) = std::fs::read_dir(root) {
                    for entry in entries.flatten() {
                        collect(entry.path());
                    }
                }
            }
            if let Ok(exports) = context.exports.lock() {
                for path in exports.iter() {
                    collect(path.clone());
                }
            }
            items.sort_by(|left, right| {
                right
                    .get("modified_ms")
                    .and_then(serde_json::Value::as_u64)
                    .cmp(&left.get("modified_ms").and_then(serde_json::Value::as_u64))
            });
            let total = items.len();
            let items: Vec<_> = items.into_iter().skip(offset).take(limit).collect();
            let roots: Vec<String> = roots
                .into_iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect();
            Response::json(
                200,
                serde_json::json!({
                    "scope": scope,
                    "items": items,
                    "total": total,
                    "next_offset": if offset + limit < total { Some(offset + limit) } else { None },
                    "roots": roots,
                })
                .to_string()
                .into_bytes(),
            )
        }
        _ => Response::error(
            400,
            "WEB_HOST_SCOPE_INVALID",
            "scope must be projects, media or exports",
        ),
    }
}

fn media_json_name(item: &serde_json::Value) -> String {
    let source = item.get("source").cloned().unwrap_or_default();
    let raw = source
        .get("uri")
        .and_then(|uri| {
            uri.as_str().map(str::to_owned).or_else(|| {
                uri.get("path")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned)
            })
        })
        .or_else(|| {
            item.get("id")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "media".to_owned());
    let decoded = crate::http::percent_decode(&raw);
    decoded
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or("media")
        .to_owned()
}

fn media_json_path(item: &serde_json::Value) -> Option<PathBuf> {
    let source = item.get("source")?;
    let uri = source.get("uri").and_then(|uri| {
        uri.as_str()
            .or_else(|| uri.get("path").and_then(serde_json::Value::as_str))
    })?;
    let decoded = crate::http::percent_decode(uri);
    let path = decoded.strip_prefix("file://").unwrap_or(&decoded);
    Some(PathBuf::from(path))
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
