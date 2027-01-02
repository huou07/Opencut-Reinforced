//! The embedded web surface as the app sees it: a toggle and three verbs.
//!
//! The routes, the socket and the page live in `or_web`. This module is the
//! wiring, and it exists for two reasons the crate boundary makes concrete:
//!
//! - The frame relay needs the preview runtime and the PNG encoder, both of which
//!   belong to this crate; `or_web` must not link the renderer or the GPU.
//! - The toggle needs the live project's host, which only this crate's
//!   `ProjectHostHandle` owns.
//!
//! Nothing here decides what an edit means. A request that arrives over HTTP is
//! dispatched by `or_web` into the host's own validated path, exactly as the
//! desktop window dispatches it.

use std::str::FromStr;

pub mod runtime_setup;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether the shared workspace reads/writes the canonical desktop tab file.
///
/// Production is always true: both surfaces share one workspace. The integration
/// tests construct isolated hosts in the same process while the developer's real
/// `tabs.json` exists, so the test reset turns this off to stop a test project
/// being replaced by the person's open tabs.
static CANONICAL_WORKSPACE_SYNC: AtomicBool = AtomicBool::new(true);

use flutter_rust_bridge::frb;
use or_core::{ApplicationRequest, ApplicationResponse, CommandEnvelope};
use or_core::{RationalRate, RationalTime};
pub use or_web::FrameError;
use or_web::{
    AssistantTarget, FrameReply, FrameRequest, MediaArtifact, MediaArtifactHandler,
    MediaArtifactOutcome, MediaImportHandler, MediaImportOutcome, PreviewFrameHandler,
    PreviewPreset, PreviewTrackingHandler, PreviewTransitionHandler, TickFrameReply,
    TransportAction, WebProjectActions, WebProjectHosting, WebProjectSurface, WebServer,
    WebServerConfig, WebServerError, WebTranscriptionControl,
};

use super::project::{
    ProjectActionResult, ProjectBridgeError, ProjectHostHandle, prepare_import_source, start_host,
};
use crate::api::asset_library::{catalogue_match_for_file, render_asset_bytes};
use crate::api::views::{CaptionFileFormatView, ProjectExportJobView, transcription_proposal_view};
use crate::transcription::{TranscriptionModelInfo, TranscriptionService};

/// The transcription model catalog as the page sees it.
///
/// The service is the same one the window's speech panel holds on this project
/// host. The page gets its catalog and its download/select lifecycle; actual
/// transcription still travels through the application contract, so both
/// surfaces run one job queue and one model store.
struct SurfaceTranscription {
    service: Option<Arc<TranscriptionService>>,
}

impl SurfaceTranscription {
    fn service(&self) -> Result<&TranscriptionService, FrameError> {
        self.service.as_deref().ok_or_else(|| FrameError {
            code: "TRANSCRIPTION_UNAVAILABLE".to_owned(),
            message: "local transcription is not available on this host".to_owned(),
        })
    }
}

fn transcription_model_json(info: TranscriptionModelInfo) -> serde_json::Value {
    serde_json::json!({
        "model_id": info.model_id,
        "label": info.label,
        "version": info.version,
        "license": info.license,
        "language": info.language,
        "size_bytes": info.size_bytes,
        "source": info.source,
        "installed": info.installed,
        "provider_available": info.provider_available,
        "active": info.active,
    })
}

fn transcription_error(error: crate::transcription::TranscriptionServiceError) -> FrameError {
    FrameError {
        code: "TRANSCRIPTION_UNAVAILABLE".to_owned(),
        message: error.to_string(),
    }
}

impl WebTranscriptionControl for SurfaceTranscription {
    fn model(&self) -> serde_json::Value {
        let info = self
            .service
            .as_deref()
            .map(TranscriptionService::model_info)
            .unwrap_or_else(TranscriptionModelInfo::unavailable);
        transcription_model_json(info)
    }

    fn models(&self) -> Vec<serde_json::Value> {
        self.service
            .as_deref()
            .map(TranscriptionService::models)
            .unwrap_or_default()
            .into_iter()
            .map(transcription_model_json)
            .collect()
    }

    fn select(&self, model_id: &str) -> Result<serde_json::Value, FrameError> {
        let info = self
            .service()?
            .select_model(model_id)
            .map_err(transcription_error)?;
        Ok(transcription_model_json(info))
    }

    fn remove(&self, model_id: &str) -> Result<serde_json::Value, FrameError> {
        let info = self
            .service()?
            .remove_model(model_id)
            .map_err(transcription_error)?;
        Ok(transcription_model_json(info))
    }

    fn begin_download(&self, model_id: &str) -> Result<serde_json::Value, FrameError> {
        let download = self
            .service()?
            .begin_model_download(model_id)
            .map_err(transcription_error)?;
        Ok(serde_json::json!({
            "download_id": download.download_id,
            "model_id": download.model_id,
            "destination": download.destination,
            "source": download.source,
            "size_bytes": download.size_bytes,
            "license": download.license,
        }))
    }

    fn finish_download(&self, download_id: &str) -> Result<serde_json::Value, FrameError> {
        let info = self
            .service()?
            .finish_model_download(download_id)
            .map_err(transcription_error)?;
        Ok(transcription_model_json(info))
    }

    fn cancel_download(&self, download_id: &str) -> Result<(), FrameError> {
        self.service()?
            .cancel_model_download(download_id)
            .map_err(transcription_error)
    }

    fn host_download(&self, model_id: &str) -> Result<serde_json::Value, FrameError> {
        let service = self.service()?;
        let download = service
            .begin_model_download(model_id)
            .map_err(transcription_error)?;
        let destination = std::path::PathBuf::from(&download.destination);
        let transfer = runtime_setup::curl_to_file(
            &download.source,
            &destination,
            "TRANSCRIPTION_DOWNLOAD_FAILED",
        );
        if let Err(error) = transfer {
            let _ = service.cancel_model_download(&download.download_id);
            return Err(error);
        }
        match service.finish_model_download(&download.download_id) {
            Ok(info) => Ok(transcription_model_json(info)),
            Err(error) => {
                let _ = service.cancel_model_download(&download.download_id);
                Err(transcription_error(error))
            }
        }
    }

    fn proposal(&self, job_id: &str) -> Result<Option<serde_json::Value>, FrameError> {
        let id = or_core::JobId::from_str(job_id).map_err(|error| FrameError {
            code: "TRANSCRIPTION_REQUEST_INVALID".to_owned(),
            message: error.to_string(),
        })?;
        let Some(proposal) = self.service()?.proposal(id) else {
            return Ok(None);
        };
        let view = transcription_proposal_view(proposal);
        let segments: Vec<serde_json::Value> = view
            .segments
            .into_iter()
            .map(|segment| {
                serde_json::json!({
                    "start_ms": segment.start_ms,
                    "end_ms": segment.end_ms,
                    "text": segment.text,
                    "confidence": segment.confidence,
                })
            })
            .collect();
        Ok(Some(serde_json::json!({
            "project_id": view.project_id,
            "project_revision": view.project_revision,
            "media_id": view.media_id,
            "media_sha256": view.media_sha256,
            "provider_id": view.provider_id,
            "model_id": view.model_id,
            "model_version": view.model_version,
            "model_license": view.model_license,
            "language": view.language,
            "max_caption_text_bytes": view.max_caption_text_bytes,
            "segments": segments,
        })))
    }

    fn clear_proposal(&self, job_id: &str) -> Result<(), FrameError> {
        let id = or_core::JobId::from_str(job_id).map_err(|error| FrameError {
            code: "TRANSCRIPTION_REQUEST_INVALID".to_owned(),
            message: error.to_string(),
        })?;
        self.service()?.clear_proposal(id);
        Ok(())
    }
}

/// The window's media cache, as the page sees it.
///
/// A page cannot make a thumbnail and must not be told where the cache keeps its
/// files, so both halves stay here: the request runs through the host's own
/// cache (the same one the library draws from) and only the finished bytes leave.
/// The request waits for the work, because the page's preview model reads the
/// bytes immediately when it is told `ready` — an answer of `queued` with no
/// event stream behind it would leave a grey square forever.
struct SurfaceMediaArtifacts {
    session: or_ipc::SharedProjectHost,
    service: Option<Arc<super::media_artifact_config::MediaArtifactPool>>,
}

impl MediaArtifactHandler for SurfaceMediaArtifacts {
    fn request(&self, media_id: &str, kind: &str) -> MediaArtifactOutcome {
        let Some(service) = self.service.as_ref() else {
            return MediaArtifactOutcome::failed(
                "CACHE_UNAVAILABLE",
                "media preview cache is unavailable",
            );
        };
        let id = match or_core::MediaId::from_str(media_id) {
            Ok(id) => id,
            Err(error) => {
                return MediaArtifactOutcome::failed("INVALID_MEDIA_ID", error.to_string());
            }
        };
        let item = match self.media_item(id) {
            Ok(item) => item,
            Err((code, message)) => return MediaArtifactOutcome::failed(code, message),
        };
        let artifact = match kind {
            "waveform" => service.request_waveform(&item),
            _ => service.request_thumbnail(&item),
        };
        let request = match artifact {
            Ok(request) => request,
            Err(error) => {
                return MediaArtifactOutcome::failed(error.code(), error.to_string());
            }
        };
        let Some(cache_key) = request.cache_key else {
            return match request.state {
                or_core::MediaArtifactRequestState::NotApplicable => {
                    MediaArtifactOutcome::not_applicable()
                }
                _ => MediaArtifactOutcome::failed(
                    "ARTIFACT_KEY_MISSING",
                    "the cache accepted the work but named no key",
                ),
            };
        };
        if request.state == or_core::MediaArtifactRequestState::NotApplicable {
            return MediaArtifactOutcome::not_applicable();
        }
        if request.state == or_core::MediaArtifactRequestState::Ready {
            return MediaArtifactOutcome::ready(cache_key.to_hex());
        }
        // Queued or running: wait for the job rather than answering a state the
        // page has no event stream to leave.
        let started = std::time::Instant::now();
        loop {
            match service.read_artifact(request.kind, cache_key) {
                Ok(Some(_)) => return MediaArtifactOutcome::ready(cache_key.to_hex()),
                Ok(None) => {}
                Err(error) => {
                    return MediaArtifactOutcome::failed(error.code(), error.to_string());
                }
            }
            // The job can fail before it ever writes a cache entry. Waiting for
            // the full timeout on that is both a lie about the preview (the page
            // hears "still being made" for a job that ended immediately) and a
            // connection held open for thirty seconds. A page opens dozens of
            // media previews at once, so those stalled requests used to take the
            // browser's whole connection pool and leave the timeline queries
            // queued behind them. Answer the failure the job actually recorded.
            if let Some(job_id) = request.job_id
                && let Some(snapshot) = service.job_snapshot(job_id)
                && matches!(
                    snapshot.state,
                    or_core::JobState::Failed | or_core::JobState::Cancelled
                )
            {
                return MediaArtifactOutcome::failed(
                    snapshot
                        .failure_code
                        .unwrap_or_else(|| "GENERATION_FAILED".to_owned()),
                    snapshot
                        .failure_message
                        .unwrap_or_else(|| "the preview could not be made".to_owned()),
                );
            }
            if started.elapsed() >= std::time::Duration::from_secs(30) {
                return MediaArtifactOutcome::failed(
                    "GENERATION_TIMEOUT",
                    "the preview was still being made after 30 seconds",
                );
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    fn read(&self, kind: &str, cache_key: &str) -> Result<Option<MediaArtifact>, FrameError> {
        let Some(service) = self.service.as_ref() else {
            return Err(FrameError {
                code: "CACHE_UNAVAILABLE".to_owned(),
                message: "media preview cache is unavailable".to_owned(),
            });
        };
        let key = or_core::CacheKey::from_hex(cache_key).map_err(|error| FrameError {
            code: "INVALID_CACHE_KEY".to_owned(),
            message: error.to_string(),
        })?;
        let kind = match kind {
            "waveform" => or_core::CacheArtifactKind::Waveform,
            _ => or_core::CacheArtifactKind::Thumbnail,
        };
        let bytes = service
            .read_artifact(kind, key)
            .map_err(|error| FrameError {
                code: error.code().to_owned(),
                message: error.to_string(),
            })?;
        Ok(bytes.map(|bytes| MediaArtifact {
            bytes,
            mime_type: "image/png".to_owned(),
        }))
    }
}

impl SurfaceMediaArtifacts {
    fn media_item(&self, id: or_core::MediaId) -> Result<or_core::MediaItem, (String, String)> {
        let summary = self
            .session
            .describe()
            .map_err(|error| ("WEB_STATE_UNAVAILABLE".to_owned(), error.to_string()))?
            .summary;
        let request =
            or_core::QueryEnvelope::media_get(summary.project_id, summary.project_instance_id, id);
        match self.session.application(ApplicationRequest::Query(request)) {
            Ok(ApplicationResponse::Query(result)) => result.media_item.map(|item| *item).ok_or((
                "WEB_MEDIA_NOT_FOUND".to_owned(),
                "this project has no media with that id".to_owned(),
            )),
            Ok(ApplicationResponse::Error(error)) => {
                Err(("WEB_MEDIA_NOT_FOUND".to_owned(), error.to_string()))
            }
            Ok(_) => Err((
                "WEB_ARTIFACT_UNEXPECTED".to_owned(),
                "the host answered a media query with something else".to_owned(),
            )),
            Err(error) => Err(("WEB_STATE_UNAVAILABLE".to_owned(), error.to_string())),
        }
    }
}

/// The listening surface plus the settings the row remembers between toggles.
///
/// One lock for the whole thing: a state read that took two would be able to see a
/// server with a stale address.
#[derive(Default)]
#[frb(ignore)]
pub(crate) struct WebSurfaceSlot {
    pub(crate) server: Option<WebServer>,
}

impl WebSurfaceSlot {
    /// The surface as it stands before anything has been started.
    pub(crate) fn stopped() -> Self {
        Self { server: None }
    }
}

/// What the Settings row shows and the generated Dart binding carries.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WebSurfaceState {
    /// Whether the listener is up.
    pub running: bool,
    /// The address a person can open, which differs from the bind address when the
    /// host is every interface and the port was chosen by the operating system.
    pub address: Option<String>,
    /// The host the surface binds. Kept even while stopped, so the row remembers
    /// what it will do next.
    pub host: String,
    /// The port the surface is on, or will ask for.
    pub port: u16,
    /// Connections served since this surface started.
    pub connections: u64,
}

/// The address a browser on another machine would use.
///
/// A `0.0.0.0` bind is correct and unusable as a link: the same value pasted into
/// a browser means "this machine". The address the kernel would leave by is what a
/// VPN peer can actually reach, and reporting it is the difference between a toggle
/// that helps and a toggle that makes a person go read `ip addr`.
fn reachable_address(host: &str, port: u16) -> String {
    let host = host.trim();
    if !host.is_empty()
        && !host.eq_ignore_ascii_case("auto")
        && host != "0.0.0.0"
        && host != "::"
        && !host.contains(',')
    {
        return format!("{host}:{port}");
    }
    if host.contains(',')
        && let Some(first) = host
            .split(',')
            .map(str::trim)
            .find(|entry| !entry.is_empty() && *entry != "0.0.0.0" && *entry != "::")
    {
        return format!("{first}:{port}");
    }
    // Prefer a VPN address for the copyable URL; fall back to loopback.
    let chosen = or_web::default_web_bind_addresses()
        .into_iter()
        .find(|address| !address.is_loopback())
        .map(|address| address.to_string())
        .unwrap_or_else(|| "127.0.0.1".to_owned());
    format!("{chosen}:{port}")
}

/// The frame relay: ask the live preview runtime for the picture at a time.
///
/// It holds the runtime, the session it previews and the PNG path. It does not hold
/// a `ProjectHostHandle`: a handle owns the project's shutdown, and a server that
/// outlived it would be a surface drawing a project nobody is editing any more.
struct HostFrameRelay {
    runtime: Arc<crate::preview::PreviewRuntime>,
    session: or_ipc::SharedProjectHost,
    frame_cache: std::sync::Mutex<FrameEncodeCache>,
    /// Serialises one seek/tick + capture + encode transaction across concurrent
    /// HTTP connections. Without it, a second thread's seek can publish a new
    /// frame between the first thread's tick/seek and its `acquire_latest`,
    /// returning a picture belonging to another timestamp (tearing/jumping on
    /// busy 3D scenes).
    relay_lock: std::sync::Mutex<()>,
}

/// How one remote preview frame is encoded. The same frame and encoding asked
/// for twice — or by two clients with the same setting — is encoded once.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum FrameEncoding {
    Preset(PreviewPreset),
    Legacy { max_width: u32 },
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum FrameEncodeKey {
    Paused {
        revision: u64,
        numerator: i64,
        denominator: i64,
        encoding: FrameEncoding,
        render_width: u32,
        render_height: u32,
    },
    Playing {
        revision: u64,
        generation: u64,
        frame_sequence: u64,
        encoding: FrameEncoding,
        render_width: u32,
        render_height: u32,
    },
}

pub(crate) struct EncodedFrame {
    pub(crate) key: FrameEncodeKey,
    pub(crate) bytes: Arc<Vec<u8>>,
    pub(crate) content_type: &'static str,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) last_used: u64,
}

pub(crate) struct EncodedContent {
    pub(crate) encoding: FrameEncoding,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) hash: u64,
    pub(crate) bytes: Arc<Vec<u8>>,
    pub(crate) content_type: &'static str,
    pub(crate) last_used: u64,
}

#[derive(Default)]
pub(crate) struct FrameEncodeCache {
    pub(crate) entries: Vec<EncodedFrame>,
    pub(crate) content_entries: Vec<EncodedContent>,
    pub(crate) clock: u64,
}

impl FrameEncodeCache {
    const CAPACITY: usize = 8;
    const CONTENT_CAPACITY: usize = 4;

    fn tick(&mut self) -> u64 {
        self.clock = self.clock.wrapping_add(1);
        self.clock
    }

    fn get(&mut self, key: &FrameEncodeKey) -> Option<(Arc<Vec<u8>>, &'static str, u32, u32)> {
        let clock = self.tick();
        let entry = self.entries.iter_mut().find(|entry| entry.key == *key)?;
        entry.last_used = clock;
        Some((
            Arc::clone(&entry.bytes),
            entry.content_type,
            entry.width,
            entry.height,
        ))
    }

    fn put(
        &mut self,
        key: FrameEncodeKey,
        bytes: Arc<Vec<u8>>,
        content_type: &'static str,
        width: u32,
        height: u32,
    ) {
        let clock = self.tick();
        self.entries.retain(|entry| entry.key != key);
        self.entries.push(EncodedFrame {
            key,
            bytes,
            content_type,
            width,
            height,
            last_used: clock,
        });
        while self.entries.len() > Self::CAPACITY {
            let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|entry| entry.last_used)
                .map(|entry| entry.key)
            else {
                break;
            };
            self.entries.retain(|entry| entry.key != oldest);
        }
    }

    fn get_content(
        &mut self,
        encoding: FrameEncoding,
        width: u32,
        height: u32,
        hash: u64,
    ) -> Option<(Arc<Vec<u8>>, &'static str)> {
        let clock = self.tick();
        let entry = self.content_entries.iter_mut().find(|entry| {
            entry.encoding == encoding
                && entry.width == width
                && entry.height == height
                && entry.hash == hash
        })?;
        entry.last_used = clock;
        Some((Arc::clone(&entry.bytes), entry.content_type))
    }

    fn put_content(
        &mut self,
        encoding: FrameEncoding,
        width: u32,
        height: u32,
        hash: u64,
        bytes: Arc<Vec<u8>>,
        content_type: &'static str,
    ) {
        let clock = self.tick();
        self.content_entries.retain(|entry| {
            !(entry.encoding == encoding
                && entry.width == width
                && entry.height == height
                && entry.hash == hash)
        });
        self.content_entries.push(EncodedContent {
            encoding,
            width,
            height,
            hash,
            bytes,
            content_type,
            last_used: clock,
        });
        while self.content_entries.len() > Self::CONTENT_CAPACITY {
            let Some(oldest) = self
                .content_entries
                .iter()
                .min_by_key(|entry| entry.last_used)
                .map(|entry| (entry.encoding, entry.width, entry.height, entry.hash))
            else {
                break;
            };
            self.content_entries
                .retain(|entry| (entry.encoding, entry.width, entry.height, entry.hash) != oldest);
        }
    }
}

fn scaled_content_hash(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let (chunks, remainder) = bytes.as_chunks::<8>();
    for chunk in chunks {
        let word = u64::from_le_bytes(*chunk);
        hash ^= word;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        hash ^= hash >> 29;
    }
    for &byte in remainder {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash = hash.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    hash ^ (hash >> 32)
}

/// The window's importer, reached from an HTTP route.
///
/// The page cannot open a host folder and does not speak the application
/// contract, but an import must still be the window's import: the same probe, the
/// same catalogue asset handling, the same revision-checked `media.add`. This
/// handler is the whole of the web-side adapter — it holds no media state and
/// adds no pipeline, and every failure it reports is the host's own code and
/// sentence.
/// File and host-service actions the page can reach without being an
/// application query. Each delegates to the same `ProjectHostHandle` method as
/// the desktop; no second copy of the cleanup, relink or composition logic is
/// introduced.
struct SurfaceProjectActions {
    host: ProjectHostHandle,
}

/// A 48 kHz interleaved stereo mix as a 16-bit PCM WAV.
///
/// The browser's `HTMLAudioElement` decodes this without a build-time codec,
/// and 16-bit stereo is what every preview path already feeds the device.
fn encode_pcm_wav(samples: &[f32], sample_rate: u32, channels: u16) -> Vec<u8> {
    let data_bytes = samples.len().saturating_mul(2);
    let channels = channels.max(1);
    let mut out = Vec::with_capacity(44 + data_bytes);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36u32.saturating_add(data_bytes as u32)).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    let byte_rate = sample_rate
        .saturating_mul(u32::from(channels))
        .saturating_mul(2);
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&(channels * 2).to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_bytes as u32).to_le_bytes());
    for sample in samples {
        let value = (sample.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&value.to_le_bytes());
    }
    out
}

fn export_job_value(view: ProjectExportJobView) -> serde_json::Value {
    serde_json::json!({
        "succeeded": view.succeeded,
        "error_code": view.error_code,
        "message": view.message,
        "job": {
            "id": view.job_id,
            "state": view.state,
            "progress": {
                "completed": view.progress_completed,
                "total": view.progress_total,
                "fps": view.progress_fps,
            },
            "detail": view.detail,
            "failure_message": view.failure_message,
        },
    })
}

fn composition_value(view: &crate::api::timeline::ProjectCompositionView) -> serde_json::Value {
    serde_json::json!({
        "id": view.id,
        "media_id": view.media_id,
        "source_kind": view.source_kind,
        "source": view.source,
        "output": view.output,
        "state": view.state,
        "detail": view.detail,
        "dependencies": view.dependencies,
        "auto_refresh": view.auto_refresh,
    })
}

fn action_value(result: ProjectActionResult) -> serde_json::Value {
    serde_json::json!({
        "succeeded": result.succeeded,
        "error_code": result.error_code,
        "message": result.message,
        "view": result.view.map(|view| serde_json::json!({
            "project_id": view.project_id,
            "project_instance_id": view.project_instance_id,
            "revision": view.revision,
            "name": view.name,
            "dirty": view.dirty,
            "descriptor_path": view.descriptor_path,
        })),
    })
}

impl WebProjectActions for SurfaceProjectActions {
    fn list_luts(&self) -> Result<serde_json::Value, FrameError> {
        let luts = self.host.list_luts();
        Ok(serde_json::json!({
            "luts": luts
                .into_iter()
                .map(|lut| serde_json::json!({
                    "name": lut.name,
                    "size": lut.size,
                    "is_3d": lut.is_3d,
                }))
                .collect::<Vec<_>>(),
        }))
    }

    fn import_lut(&self, path: &str, name: &str) -> Result<serde_json::Value, FrameError> {
        let result = self.host.import_lut(path.to_owned(), name.to_owned());
        Ok(serde_json::json!({
            "ok": result.ok,
            "code": result.code,
            "message": result.message,
            "name": result.name,
            "size": result.size,
            "is_3d": result.is_3d,
        }))
    }

    fn remove_lut(&self, name: &str) -> Result<serde_json::Value, FrameError> {
        Ok(serde_json::json!({
            "removed": self.host.remove_lut(name.to_owned()),
        }))
    }

    fn list_transition_presets(&self) -> Result<serde_json::Value, FrameError> {
        let presets = crate::api::effect_library::list_transition_presets();
        Ok(serde_json::json!({
            "presets": presets
                .into_iter()
                .map(|preset| serde_json::json!({
                    "name": preset.name,
                    "slug": preset.slug,
                    "kind": preset.kind,
                    "kind_label": preset.kind_label,
                    "duration_numerator": preset.duration_numerator,
                    "duration_denominator": preset.duration_denominator,
                    "easing": preset.easing,
                    "easing_label": preset.easing_label,
                    "summary": preset.summary,
                    "side": preset.side,
                    "side_label": preset.side_label,
                    "licence": preset.licence,
                    "needs_credit": preset.needs_credit,
                    "commercial_use": preset.commercial_use,
                    "author": preset.author,
                    "origin": preset.origin,
                    "source": preset.source,
                    "attribution": preset.attribution,
                }))
                .collect::<Vec<_>>(),
        }))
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
        let result = crate::api::effect_library::save_transition_preset(
            &self.host,
            track_id.to_owned(),
            clip_id.to_owned(),
            name.to_owned(),
            outgoing,
            crate::api::effect_library::PresetTermsInput {
                licence: licence.to_owned(),
                author: author.to_owned(),
                origin: origin.to_owned(),
                source: source.to_owned(),
            },
        );
        Ok(serde_json::json!({
            "ok": result.ok,
            "code": result.code,
            "message": result.message,
            "file": result.file,
        }))
    }

    fn delete_transition_preset(&self, name: &str) -> Result<serde_json::Value, FrameError> {
        Ok(serde_json::json!({
            "deleted": crate::api::effect_library::delete_transition_preset(
                name.to_owned(),
            ),
        }))
    }

    fn ai_model_catalog(&self) -> Result<serde_json::Value, FrameError> {
        Ok(crate::api::ai_models::ai_models_json())
    }

    fn install_ai_model(
        &self,
        model_id: &str,
        source_path: &str,
    ) -> Result<serde_json::Value, FrameError> {
        let result =
            crate::api::ai_models::install_ai_model(model_id.to_owned(), source_path.to_owned());
        if result.ok {
            Ok(crate::api::ai_models::model_action_json(result))
        } else {
            Err(FrameError {
                code: result.code,
                message: result.message,
            })
        }
    }

    fn remove_ai_model(&self, model_id: &str) -> Result<serde_json::Value, FrameError> {
        let result = crate::api::ai_models::remove_ai_model(model_id.to_owned());
        if result.ok {
            Ok(crate::api::ai_models::model_action_json(result))
        } else {
            Err(FrameError {
                code: result.code,
                message: result.message,
            })
        }
    }

    fn download_ai_model(&self, model_id: &str) -> Result<serde_json::Value, FrameError> {
        let result = crate::api::ai_models::download_ai_model(model_id.to_owned());
        if result.ok {
            Ok(crate::api::ai_models::model_action_json(result))
        } else {
            Err(FrameError {
                code: result.code,
                message: result.message,
            })
        }
    }

    fn scene3d_preview(
        &self,
        scene_json: &str,
        time_ms: u64,
        width: u32,
        height: u32,
    ) -> Result<serde_json::Value, FrameError> {
        use base64::Engine as _;
        let png = self
            .host
            .preview_scene3d(scene_json.to_owned(), time_ms, width, height)
            .map_err(bridge_frame_error)?;
        Ok(serde_json::json!({
            "png_base64": base64::engine::general_purpose::STANDARD.encode(&png),
        }))
    }

    fn scene3d_add(
        &self,
        project_id: &str,
        project_instance_id: &str,
        expected_revision: u64,
        scene_json: &str,
    ) -> Result<serde_json::Value, FrameError> {
        let result = self.host.add_scene3d_media(
            project_id.to_owned(),
            project_instance_id.to_owned(),
            expected_revision,
            scene_json.to_owned(),
        );
        let mut value = action_value(result.result);
        if let Some(object) = value.as_object_mut() {
            object.insert("media_id".to_owned(), serde_json::json!(result.media_id));
        }
        Ok(value)
    }

    fn scene3d_update(
        &self,
        project_id: &str,
        project_instance_id: &str,
        expected_revision: u64,
        media_id: &str,
        scene_json: &str,
    ) -> Result<serde_json::Value, FrameError> {
        let result = self.host.update_scene3d_media(
            project_id.to_owned(),
            project_instance_id.to_owned(),
            expected_revision,
            media_id.to_owned(),
            scene_json.to_owned(),
        );
        Ok(action_value(result))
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
        let detected = self.host.detect_beats_for_media(
            project_id.to_owned(),
            project_instance_id.to_owned(),
            expected_revision,
            media_id.to_owned(),
            detector.to_owned(),
            sensitivity,
            min_confidence,
            add_markers,
            offset_numerator,
            offset_denominator,
        );
        let mut value = action_value(detected.result);
        if let Some(object) = value.as_object_mut() {
            object.insert("detector".to_owned(), serde_json::json!(detected.detector));
            object.insert(
                "beat_count".to_owned(),
                serde_json::json!(detected.beat_count),
            );
            object.insert(
                "downbeat_count".to_owned(),
                serde_json::json!(detected.downbeat_count),
            );
            object.insert(
                "markers_added".to_owned(),
                serde_json::json!(detected.markers_added),
            );
            object.insert("tempo".to_owned(), serde_json::json!(detected.tempo));
            object.insert("seconds".to_owned(), serde_json::json!(detected.seconds));
        }
        Ok(value)
    }
    fn inspect_gif(&self, source: &str) -> Result<serde_json::Value, FrameError> {
        // The browser may only name a file the host already placed inside this
        // project's own folder; it cannot read arbitrary host paths.
        let source_path = std::path::Path::new(source);
        let project_dir = self
            .host
            .project_path
            .parent()
            .and_then(|parent| std::fs::canonicalize(parent).ok());
        let canonical = std::fs::canonicalize(source_path).map_err(|error| FrameError {
            code: "GIF_UNREADABLE".to_owned(),
            message: format!("the GIF could not be read: {error}"),
        })?;
        if project_dir
            .as_ref()
            .is_none_or(|root| !canonical.starts_with(root))
        {
            return Err(FrameError {
                code: "GIF_SOURCE_OUTSIDE_PROJECT".to_owned(),
                message: "A browser can convert only files uploaded to the open project."
                    .to_owned(),
            });
        }
        let view = self
            .host
            .inspect_gif(canonical.to_string_lossy().into_owned());
        Ok(serde_json::json!({
            "succeeded": view.succeeded,
            "error_code": view.error_code,
            "message": view.message,
            "width": view.width,
            "height": view.height,
            "frames": view.frames,
            "duration_ms": view.duration_ms,
            "loop_count": view.loop_count,
            "loop_infinite": view.loop_infinite,
            "has_transparency": view.has_transparency,
            "webm_alpha_supported": view.webm_alpha_supported,
            "matroska_alpha_supported": view.matroska_alpha_supported,
        }))
    }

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
        let source_path = std::path::Path::new(source);
        let project_dir = self
            .host
            .project_path
            .parent()
            .and_then(|parent| std::fs::canonicalize(parent).ok());
        let canonical = std::fs::canonicalize(source_path).map_err(|error| FrameError {
            code: "GIF_UNREADABLE".to_owned(),
            message: format!("the GIF could not be read: {error}"),
        })?;
        if project_dir
            .as_ref()
            .is_none_or(|root| !canonical.starts_with(root))
        {
            return Err(FrameError {
                code: "GIF_SOURCE_OUTSIDE_PROJECT".to_owned(),
                message: "A browser can convert only files uploaded to the open project."
                    .to_owned(),
            });
        }
        let view = self.host.convert_gif(
            canonical.to_string_lossy().into_owned(),
            width,
            height,
            fps,
            loops,
            format.to_owned(),
            background_rgb.to_vec(),
            quality.map(str::to_owned),
        );
        Ok(serde_json::json!({
            "succeeded": view.succeeded,
            "error_code": view.error_code,
            "message": view.message,
            "source": view.source,
            "destination": view.destination,
            "width": view.width,
            "height": view.height,
            "fps": view.fps,
            "frames": view.frames,
            "duration_ms": view.duration_ms,
            "plays": view.plays,
            "has_transparency": view.has_transparency,
            "transparency_preserved": view.transparency_preserved,
            "transparent_background": view.transparent_background,
            "format": view.format,
        }))
    }

    fn clean_audio(
        &self,
        source: &str,
        destination: Option<&str>,
        noise_floor_db: Option<i32>,
        reduction_db: u32,
    ) -> Result<serde_json::Value, FrameError> {
        let destination = match destination.filter(|path| !path.trim().is_empty()) {
            Some(path) => path.to_owned(),
            None => {
                let root = or_web::app_support_root().ok_or_else(|| FrameError {
                    code: "MEDIA_CLEANUP_DIRECTORY_UNAVAILABLE".to_owned(),
                    message: "the host has no application support folder to hold cleaned audio"
                        .to_owned(),
                })?;
                let directory = root.join("audio-cleanup");
                std::fs::create_dir_all(&directory).map_err(|error| FrameError {
                    code: "MEDIA_CLEANUP_DIRECTORY_UNWRITABLE".to_owned(),
                    message: format!(
                        "the folder {} cannot hold cleaned audio: {error}",
                        directory.display()
                    ),
                })?;
                let name = std::path::Path::new(source)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| "audio.wav".to_owned());
                let timestamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|duration| duration.as_millis())
                    .unwrap_or(0);
                directory
                    .join(format!("{timestamp}-{name}.cleaned.wav"))
                    .to_string_lossy()
                    .into_owned()
            }
        };
        let outcome =
            self.host
                .clean_up_audio(source.to_owned(), destination, noise_floor_db, reduction_db);
        Ok(serde_json::json!({
            "succeeded": outcome.succeeded,
            "error_code": outcome.error_code,
            "message": outcome.message,
            "destination": outcome.destination,
            "noise_floor_db": outcome.noise_floor_db,
            "reduction_db": outcome.reduction_db,
            "bytes_written": outcome.bytes_written,
        }))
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
        let result = self.host.relink_media_recording(
            project_id.to_owned(),
            project_instance_id.to_owned(),
            expected_revision,
            media_id.to_owned(),
            source.to_owned(),
            asset_id.map(str::to_owned),
        );
        Ok(action_value(result))
    }

    fn catalogue_lookup(&self, path: &str) -> Result<serde_json::Value, FrameError> {
        Ok(match catalogue_match_for_file(path.to_owned()) {
            Some(match_view) => serde_json::json!({
                "id": match_view.id,
                "label": match_view.label,
            }),
            None => serde_json::Value::Null,
        })
    }

    fn preview_timeline_captions(&self, path: &str) -> Result<serde_json::Value, FrameError> {
        let preview = self
            .host
            .preview_timeline_captions(path.to_owned())
            .map_err(bridge_frame_error)?;
        Ok(serde_json::json!({
            "format_name": preview.format_name,
            "cue_count": preview.cue_count,
            "formatting_loss_count": preview.formatting_loss_count,
            "empty_cues_skipped": preview.empty_cues_skipped,
            "max_caption_text_bytes": preview.max_caption_text_bytes,
            "cues": preview.cues.into_iter().map(|cue| serde_json::json!({
                "start_ms": cue.start_ms,
                "end_ms": cue.end_ms,
                "text": cue.text,
            })).collect::<Vec<_>>(),
        }))
    }

    fn export_timeline_captions(
        &self,
        project_id: &str,
        project_instance_id: &str,
        expected_revision: u64,
        path: &str,
        format: &str,
    ) -> Result<serde_json::Value, FrameError> {
        let format = match format.to_ascii_lowercase().as_str() {
            "srt" => CaptionFileFormatView::Srt,
            "webvtt" => CaptionFileFormatView::WebVtt,
            _ => {
                return Err(FrameError {
                    code: "CAPTION_FORMAT_UNSUPPORTED".to_owned(),
                    message: "caption export format must be srt or webvtt".to_owned(),
                });
            }
        };
        let result = self.host.export_timeline_captions(
            project_id.to_owned(),
            project_instance_id.to_owned(),
            expected_revision,
            path.to_owned(),
            format,
        );
        Ok(action_value(result))
    }

    fn delivery_receipt(&self, destination: &str) -> Result<serde_json::Value, FrameError> {
        Ok(match self.host.delivery_receipt(destination.to_owned()) {
            Some(receipt) => serde_json::json!({
                "path": receipt.path,
                "sidecar": receipt.sidecar,
                "clips": receipt.clips,
                "digest": receipt.digest,
                "current_digest": receipt.current_digest,
                "belongs_to_this_project": receipt.belongs_to_this_project,
                "compared": receipt.compared,
                "differences": receipt.differences.into_iter().map(|difference| serde_json::json!({
                    "clip_id": difference.clip_id,
                    "kind": difference.kind,
                    "track": difference.track,
                    "clip": difference.clip,
                })).collect::<Vec<_>>(),
                "sequence_differences": receipt.sequence_differences,
                "codec": receipt.codec,
                "width": receipt.width,
                "height": receipt.height,
                "frame_rate_numerator": receipt.frame_rate_numerator,
                "frame_rate_denominator": receipt.frame_rate_denominator,
                "encoder": receipt.encoder,
                "video_quality": receipt.video_quality,
                "bit_depth": receipt.bit_depth,
                "audio_codec": receipt.audio_codec,
                "audio_bitrate_bps": receipt.audio_bitrate_bps,
                "audio_sample_rate": receipt.audio_sample_rate,
                "audio_bit_depth": receipt.audio_bit_depth,
                "audio_channels": receipt.audio_channels,
                "prores_profile": receipt.prores_profile,
                "video_bitrate_bps": receipt.video_bitrate_bps,
                "video_crf": receipt.video_crf,
                "encode_preset": receipt.encode_preset,
            }),
            None => serde_json::Value::Null,
        })
    }

    fn relink_missing_media(
        &self,
        project_id: &str,
        project_instance_id: &str,
        expected_revision: u64,
        candidates: &[String],
    ) -> Result<serde_json::Value, FrameError> {
        let result = self.host.relink_missing_media(
            project_id.to_owned(),
            project_instance_id.to_owned(),
            expected_revision,
            candidates.to_vec(),
        );
        Ok(serde_json::json!({
            "succeeded": result.succeeded,
            "error_code": result.error_code,
            "error_message": result.error_message,
            "relinked": result.relinked,
            "skipped": result.skipped.into_iter().map(|skip| serde_json::json!({
                "media_id": skip.media_id,
                "reason": skip.reason,
                "candidates": skip.candidates,
            })).collect::<Vec<_>>(),
        }))
    }

    fn list_folder_paths(&self, folder: &str) -> Result<serde_json::Value, FrameError> {
        let root = std::path::PathBuf::from(folder);
        let metadata = std::fs::metadata(&root).map_err(|error| FrameError {
            code: "MEDIA_FOLDER_UNREADABLE".to_owned(),
            message: format!("the folder {} cannot be read: {error}", root.display()),
        })?;
        if !metadata.is_dir() {
            return Err(FrameError {
                code: "MEDIA_FOLDER_UNREADABLE".to_owned(),
                message: format!("{} is not a folder", root.display()),
            });
        }
        const LIMIT: usize = 4000;
        let mut paths = Vec::new();
        let mut stack = vec![root];
        while let Some(directory) = stack.pop() {
            let entries = std::fs::read_dir(&directory).map_err(|error| FrameError {
                code: "MEDIA_FOLDER_UNREADABLE".to_owned(),
                message: format!("the folder {} cannot be read: {error}", directory.display()),
            })?;
            // The names in one directory, for the case-collision guard below.
            // A folder a case-sensitive host copied onto NTFS/APFS can hold
            // `Clip.mp4` and `clip.mp4`; both would land on one file, so the
            // import refuses the ambiguous pair the way the desktop folder
            // picker does (`enumerateMediaFolderSources`).
            let mut directory_names: Vec<String> = Vec::new();
            for entry in entries {
                let entry = entry.map_err(|error| FrameError {
                    code: "MEDIA_FOLDER_UNREADABLE".to_owned(),
                    message: format!("the folder {} cannot be read: {error}", directory.display()),
                })?;
                let file_type = entry.file_type().map_err(|error| FrameError {
                    code: "MEDIA_FOLDER_UNREADABLE".to_owned(),
                    message: format!(
                        "an entry in {} cannot be read: {error}",
                        directory.display()
                    ),
                })?;
                if file_type.is_symlink() {
                    continue;
                }
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                // Skip host metadata (`Thumbs.db`, `desktop.ini`, `.DS_Store`,
                // `._*`, `$RECYCLE.BIN`, …) through the installed adapter: a
                // folder import on Windows or macOS must not offer them.
                if or_platform::host().is_host_metadata_name(&name) {
                    continue;
                }
                if file_type.is_dir() {
                    directory_names.push(name);
                    stack.push(path);
                } else if file_type.is_file() {
                    directory_names.push(name);
                    paths.push(path.to_string_lossy().into_owned());
                    if paths.len() >= LIMIT {
                        break;
                    }
                }
            }
            let collisions = or_platform::host().find_case_collisions(&directory_names);
            if !collisions.is_empty() {
                let pairs: Vec<String> = collisions
                    .iter()
                    .take(3)
                    .map(|(first, second)| format!("{first} / {second}"))
                    .collect();
                return Err(FrameError {
                    code: "MEDIA_FOLDER_CASE_COLLISION".to_owned(),
                    message: format!(
                        "This folder has media names that differ only by upper/lower case ({}), which this filesystem treats as one file. Rename them so each name is unique, then import again.",
                        pairs.join(", ")
                    ),
                });
            }
            if paths.len() >= LIMIT {
                break;
            }
        }
        paths.sort();
        Ok(serde_json::json!({ "paths": paths }))
    }

    fn import_catalogue_asset(
        &self,
        project_id: &str,
        project_instance_id: &str,
        expected_revision: u64,
        asset_id: &str,
    ) -> Result<serde_json::Value, FrameError> {
        let failure = |code: &str, message: &str| {
            serde_json::json!({
                "succeeded": false,
                "error_code": code,
                "message": message,
                "view": null,
            })
        };
        let Some(rendered) = render_asset_bytes(asset_id.to_owned()) else {
            return Ok(failure(
                "CATALOGUE_ASSET_UNSUPPORTED",
                "This build cannot produce that catalogue asset.",
            ));
        };
        if rendered.id != asset_id {
            return Ok(failure(
                "CATALOGUE_ASSET_MISMATCH",
                "The renderer answered for a different catalogue asset, so nothing was written.",
            ));
        }
        if rendered.bytes.is_empty() {
            return Ok(failure(
                "CATALOGUE_ASSET_EMPTY",
                "The renderer produced an empty file, so nothing was written.",
            ));
        }
        if rendered.matches == Some(false) {
            return Ok(failure(
                "CATALOGUE_ASSET_MISMATCH",
                "The file this build renders is not the one the library describes, so it was not written. Reinstall the app to repair it.",
            ));
        }
        let Some(root) = or_web::app_support_root() else {
            return Ok(failure(
                "CATALOGUE_ASSET_UNWRITABLE",
                "The host has no application support folder for the library.",
            ));
        };
        let directory = root.join("library-sounds");
        if let Err(error) = std::fs::create_dir_all(&directory) {
            return Ok(failure(
                "CATALOGUE_ASSET_UNWRITABLE",
                &format!("The library folder cannot be created: {error}"),
            ));
        }
        let file_name = std::path::Path::new(&rendered.file_name)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("asset.wav")
            .to_owned();
        let path = directory.join(&file_name);
        let write_needed = match std::fs::metadata(&path) {
            Ok(metadata) => metadata.len() == 0,
            Err(error) => error.kind() == std::io::ErrorKind::NotFound,
        };
        if write_needed && let Err(error) = std::fs::write(&path, &rendered.bytes) {
            return Ok(failure(
                "CATALOGUE_ASSET_UNWRITABLE",
                &format!("The library file cannot be written: {error}"),
            ));
        }
        let result = self.host.import_media_recording(
            project_id.to_owned(),
            project_instance_id.to_owned(),
            expected_revision,
            path.to_string_lossy().into_owned(),
            Some(asset_id.to_owned()),
        );
        Ok(action_value(result))
    }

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
        let view = crate::api::motion::materialize_motion_scene_from_code(
            source_path.to_owned(),
            destination_path.to_owned(),
            frame_rate_numerator,
            frame_rate_denominator,
            width,
            height,
            title.to_owned(),
        );
        Ok(serde_json::json!({
            "succeeded": view.succeeded,
            "destination_path": view.output_path,
            "frame_count": view.frame_count,
            "width": view.width,
            "height": view.height,
            "frame_rate_numerator": view.frame_rate_numerator,
            "frame_rate_denominator": view.frame_rate_denominator,
            "bytes_written": view.bytes_written,
            "error_code": view.code,
            "message": view.message,
        }))
    }

    fn list_compositions(&self) -> Result<serde_json::Value, FrameError> {
        let rows = self.host.list_compositions().map_err(bridge_frame_error)?;
        Ok(serde_json::json!({
            "compositions": rows.iter().map(composition_value).collect::<Vec<_>>(),
        }))
    }

    fn composition_fingerprint(&self) -> Result<serde_json::Value, FrameError> {
        let fingerprint = self
            .host
            .composition_fingerprint()
            .map_err(bridge_frame_error)?;
        Ok(serde_json::json!({ "fingerprint": fingerprint }))
    }

    fn composition_dependencies(&self, id: &str) -> Result<serde_json::Value, FrameError> {
        let rows = self
            .host
            .composition_dependencies(id.to_owned())
            .map_err(bridge_frame_error)?;
        Ok(serde_json::json!({
            "dependencies": rows.iter().map(|row| serde_json::json!({
                "path": row.path,
                "digest": row.digest,
                "changed": row.changed,
                "missing": row.missing,
            })).collect::<Vec<_>>(),
        }))
    }

    fn set_composition_auto_refresh(
        &self,
        id: &str,
        watching: bool,
    ) -> Result<serde_json::Value, FrameError> {
        let watching = self
            .host
            .set_composition_auto_refresh(id.to_owned(), watching)
            .map_err(bridge_frame_error)?;
        Ok(serde_json::json!({ "watching": watching }))
    }

    fn render_composition(
        &self,
        project_id: &str,
        project_instance_id: &str,
        id: &str,
    ) -> Result<serde_json::Value, FrameError> {
        let view = self.host.render_composition(
            project_id.to_owned(),
            project_instance_id.to_owned(),
            id.to_owned(),
        );
        Ok(export_job_value(view))
    }

    fn composition_render_status(
        &self,
        project_id: &str,
        project_instance_id: &str,
        job_id: &str,
    ) -> Result<serde_json::Value, FrameError> {
        let view = self.host.composition_render_status(
            project_id.to_owned(),
            project_instance_id.to_owned(),
            job_id.to_owned(),
        );
        Ok(export_job_value(view))
    }

    fn cancel_composition_render(
        &self,
        project_id: &str,
        project_instance_id: &str,
        job_id: &str,
    ) -> Result<serde_json::Value, FrameError> {
        let view = self.host.cancel_composition_render(
            project_id.to_owned(),
            project_instance_id.to_owned(),
            job_id.to_owned(),
        );
        Ok(export_job_value(view))
    }

    fn import_otio(&self, path: &str) -> Result<serde_json::Value, FrameError> {
        let view = self
            .host
            .import_otio(path.to_owned())
            .map_err(bridge_frame_error)?;
        Ok(serde_json::json!({
            "tracks": view.tracks,
            "clips": view.clips,
            "skipped": view.skipped,
            "unresolved": view.unresolved,
            "mismatched": view.mismatched,
        }))
    }

    fn render_three_d(
        &self,
        gltf: Option<&str>,
        model_path: Option<&str>,
    ) -> Result<serde_json::Value, FrameError> {
        let input = if let Some(path) = model_path.filter(|value| !value.trim().is_empty()) {
            let path = std::path::PathBuf::from(path);
            if !path.is_file() {
                return Err(FrameError {
                    code: "THREE_D_MODEL_MISSING".to_owned(),
                    message: format!("the model file is not there: {}", path.display()),
                });
            }
            path
        } else if let Some(text) = gltf.filter(|value| !value.trim().is_empty()) {
            let project_dir = self
                .host
                .project_path
                .parent()
                .map(std::path::Path::to_path_buf)
                .unwrap_or_else(|| std::path::PathBuf::from("."));
            let scenes = project_dir.join("threejs-scenes");
            std::fs::create_dir_all(&scenes).map_err(|error| FrameError {
                code: "THREE_D_SCENE_WRITE_FAILED".to_owned(),
                message: format!("the scene folder could not be created: {error}"),
            })?;
            let millis = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_millis())
                .unwrap_or(0);
            let file = scenes.join(format!("scene-{millis}.gltf"));
            std::fs::write(&file, text).map_err(|error| FrameError {
                code: "THREE_D_SCENE_WRITE_FAILED".to_owned(),
                message: format!("the scene file could not be written: {error}"),
            })?;
            file
        } else {
            return Err(FrameError {
                code: "WEB_INVALID_BODY".to_owned(),
                message: "a 3D render needs a generated scene or a model path".to_owned(),
            });
        };
        let tool = "gltf";
        let run = super::external_tools::start_companion_job_with_input(
            tool.to_owned(),
            input.to_string_lossy().into_owned(),
        )
        .map_err(|message| FrameError {
            code: "THREE_D_RENDER_FAILED".to_owned(),
            message,
        })?;
        Ok(serde_json::json!({
            "tool": tool,
            "input": input.to_string_lossy(),
            "run": companion_run_json(run),
        }))
    }

    fn three_d_status(&self, tool: &str) -> Result<serde_json::Value, FrameError> {
        for run in super::external_tools::companion_runs() {
            if run.id == tool {
                return Ok(serde_json::json!({
                    "tool": tool,
                    "run": companion_run_json(run),
                }));
            }
        }
        Err(FrameError {
            code: "THREE_D_NO_JOB".to_owned(),
            message: format!("the renderer has no recorded run for {tool}"),
        })
    }

    fn motion_call(
        &self,
        operation: &str,
        request: &serde_json::Value,
    ) -> Result<serde_json::Value, FrameError> {
        use crate::api::motion_library as library;
        use base64::Engine as _;

        let root = request
            .get("root")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_owned();
        let ensure_root = |root: &str| -> Result<(), FrameError> {
            if root.trim().is_empty() {
                return Err(FrameError {
                    code: "MOTION_ROOT_REQUIRED".to_owned(),
                    message: "the motion library root is missing".to_owned(),
                });
            }
            std::fs::create_dir_all(root).map_err(|error| FrameError {
                code: "MOTION_LIBRARY_UNWRITABLE".to_owned(),
                message: format!("the motion library folder cannot be written: {error}"),
            })
        };
        let value = |view: library::MotionSceneView| -> serde_json::Value {
            serde_json::json!({
                "ok": view.ok,
                "code": view.code,
                "message": view.message,
                "scene_json": view.scene_json,
                "scene_id": view.scene_id,
                "name": view.name,
                "width": view.width,
                "height": view.height,
                "duration_milliseconds": view.duration_milliseconds,
                "preview_png": base64::engine::general_purpose::STANDARD.encode(&view.preview_png),
                "nodes": serde_json::to_value(&view.nodes).unwrap_or(serde_json::Value::Null),
            })
        };
        match operation {
            "root" => {
                let support = or_web::app_support_root().ok_or_else(|| FrameError {
                    code: "MOTION_LIBRARY_ROOT_UNAVAILABLE".to_owned(),
                    message: "the host has no application support folder for motion assets"
                        .to_owned(),
                })?;
                let path = support.join("motion-library");
                std::fs::create_dir_all(&path).map_err(|error| FrameError {
                    code: "MOTION_LIBRARY_UNWRITABLE".to_owned(),
                    message: format!(
                        "the motion library folder {} cannot be created: {error}",
                        path.display()
                    ),
                })?;
                Ok(serde_json::json!({
                    "root": path.to_string_lossy(),
                }))
            }
            "library" => {
                ensure_root(&root)?;
                Ok(serde_json::to_value(library::motion_library(root))
                    .map_err(motion_json_error)?)
            }
            "load" => {
                ensure_root(&root)?;
                Ok(serde_json::to_value(library::motion_asset_load(
                    root,
                    motion_string(request, "asset_id"),
                ))
                .map_err(motion_json_error)?)
            }
            "save" => {
                ensure_root(&root)?;
                Ok(serde_json::to_value(library::motion_asset_save(
                    root,
                    motion_string(request, "document_json"),
                    motion_optional(request, "category"),
                ))
                .map_err(motion_json_error)?)
            }
            "remove" => {
                ensure_root(&root)?;
                Ok(serde_json::to_value(library::motion_asset_remove(
                    root,
                    motion_string(request, "asset_id"),
                ))
                .map_err(motion_json_error)?)
            }
            "import_image" => {
                ensure_root(&root)?;
                Ok(serde_json::to_value(library::motion_asset_import_image(
                    root,
                    motion_string(request, "source_path"),
                    motion_string(request, "name"),
                    motion_optional(request, "category"),
                    motion_tags(request),
                    motion_u32(request, "width"),
                    motion_u32(request, "height"),
                    motion_u32(request, "seconds"),
                ))
                .map_err(motion_json_error)?)
            }
            "import_sequence" => {
                ensure_root(&root)?;
                Ok(serde_json::to_value(library::motion_asset_import_sequence(
                    root,
                    motion_string(request, "source_path"),
                    motion_string(request, "name"),
                    motion_tags(request),
                    motion_u32(request, "width"),
                    motion_u32(request, "height"),
                    motion_u32(request, "seconds"),
                    motion_u32(request, "count"),
                    motion_u32(request, "first_index"),
                    motion_u32(request, "frame_rate_numerator"),
                    motion_u32(request, "frame_rate_denominator"),
                    motion_string(request, "pattern"),
                    motion_optional(request, "category"),
                ))
                .map_err(motion_json_error)?)
            }
            "asset_scene" => {
                ensure_root(&root)?;
                Ok(value(library::motion_asset_scene(
                    root,
                    motion_string(request, "asset_id"),
                    motion_string(request, "values_json"),
                    motion_optional(request, "scene_id"),
                    motion_optional(request, "name"),
                )))
            }
            "scene_from_asset" => {
                ensure_root(&root)?;
                Ok(value(library::motion_scene_from_asset(
                    root,
                    motion_string(request, "asset_id"),
                )))
            }
            "new_scene" => Ok(value(library::motion_scene_new(
                motion_string(request, "name"),
                motion_u32(request, "width"),
                motion_u32(request, "height"),
                motion_u32(request, "seconds"),
            ))),
            "append" => {
                ensure_root(&root)?;
                Ok(value(library::motion_scene_append(
                    root,
                    motion_string(request, "scene_json"),
                    motion_string(request, "asset_id"),
                    motion_string(request, "values_json"),
                    motion_string(request, "prefix"),
                    motion_f64(request, "offset_x"),
                    motion_f64(request, "offset_y"),
                )))
            }
            "preview" => {
                ensure_root(&root)?;
                let view = library::motion_scene_preview(
                    root,
                    motion_string(request, "scene_json"),
                    motion_i64(request, "at_milliseconds"),
                );
                Ok(serde_json::json!({
                    "ok": view.ok,
                    "code": view.code,
                    "message": view.message,
                    "png": base64::engine::general_purpose::STANDARD.encode(&view.png),
                    "width": view.width,
                    "height": view.height,
                }))
            }
            "edit_scene" => {
                ensure_root(&root)?;
                Ok(value(library::motion_scene_edit(
                    root,
                    motion_string(request, "scene_json"),
                    motion_string(request, "edit_json"),
                )))
            }
            "read_scene" => {
                ensure_root(&root)?;
                Ok(value(library::motion_scene_read(
                    root,
                    motion_string(request, "path"),
                )))
            }
            "open_scene_json" => {
                ensure_root(&root)?;
                let directory = std::path::Path::new(&root).join("starters");
                std::fs::create_dir_all(&directory).map_err(|error| FrameError {
                    code: "MOTION_LIBRARY_UNWRITABLE".to_owned(),
                    message: format!("the starter folder cannot be created: {error}"),
                })?;
                let timestamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|duration| duration.as_nanos())
                    .unwrap_or(0);
                let path = directory.join(format!("starter-{timestamp}.ormotion.json"));
                std::fs::write(&path, motion_string(request, "scene_json")).map_err(|error| {
                    FrameError {
                        code: "MOTION_SCENE_UNWRITABLE".to_owned(),
                        message: format!("the scene could not be written: {error}"),
                    }
                })?;
                let view = library::motion_scene_read(root, path.to_string_lossy().into_owned());
                let _ = std::fs::remove_file(&path);
                Ok(value(view))
            }
            "save_scene" => {
                ensure_root(&root)?;
                Ok(serde_json::to_value(library::motion_scene_save(
                    root,
                    motion_string(request, "scene_json"),
                    motion_string(request, "name"),
                    motion_optional(request, "category"),
                ))
                .map_err(motion_json_error)?)
            }
            "materialize_scene" => {
                ensure_root(&root)?;
                let output = motion_string(request, "output_path");
                ensure_motion_output_parent(&output)?;
                let view = library::motion_scene_materialize(
                    root,
                    motion_string(request, "scene_json"),
                    output,
                    motion_u32(request, "frame_rate_numerator"),
                    motion_u32(request, "frame_rate_denominator"),
                    motion_u32(request, "width"),
                    motion_u32(request, "height"),
                );
                Ok(motion_materialization_json(view))
            }
            "materialize_asset" => {
                ensure_root(&root)?;
                let output = motion_string(request, "output_path");
                ensure_motion_output_parent(&output)?;
                let view = library::motion_asset_materialize(
                    root,
                    motion_string(request, "asset_id"),
                    motion_string(request, "values_json"),
                    output,
                    motion_u32(request, "frame_rate_numerator"),
                    motion_u32(request, "frame_rate_denominator"),
                    motion_u32(request, "width"),
                    motion_u32(request, "height"),
                );
                Ok(motion_materialization_json(view))
            }
            _ => Err(FrameError {
                code: "MOTION_OPERATION_UNKNOWN".to_owned(),
                message: format!("the host has no motion operation named {operation}"),
            }),
        }
    }
}

fn motion_json_error(error: serde_json::Error) -> FrameError {
    FrameError {
        code: "MOTION_RESPONSE_INVALID".to_owned(),
        message: error.to_string(),
    }
}

fn motion_materialization_json(
    view: crate::api::motion::MotionMaterializationView,
) -> serde_json::Value {
    serde_json::json!({
        "succeeded": view.succeeded,
        "code": view.code,
        "message": view.message,
        "output_path": view.output_path,
        "scene_id": view.scene_id,
        "scene_name": view.scene_name,
        "width": view.width,
        "height": view.height,
        "frame_rate_numerator": view.frame_rate_numerator,
        "frame_rate_denominator": view.frame_rate_denominator,
        "frame_count": view.frame_count,
        "duration_numerator": view.duration_numerator,
        "duration_denominator": view.duration_denominator,
        "bytes_written": view.bytes_written,
    })
}

fn ensure_motion_output_parent(path: &str) -> Result<(), FrameError> {
    if let Some(parent) = std::path::Path::new(path).parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|error| FrameError {
            code: "MOTION_OUTPUT_UNWRITABLE".to_owned(),
            message: format!("the output folder cannot be created: {error}"),
        })?;
    }
    Ok(())
}

fn motion_string(request: &serde_json::Value, key: &str) -> String {
    request
        .get(key)
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_owned()
}

fn motion_optional(request: &serde_json::Value, key: &str) -> Option<String> {
    request
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .filter(|value| !value.is_empty())
}

fn motion_u32(request: &serde_json::Value, key: &str) -> u32 {
    request
        .get(key)
        .and_then(serde_json::Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
        .unwrap_or(0)
}

fn motion_i64(request: &serde_json::Value, key: &str) -> i64 {
    request
        .get(key)
        .and_then(|value| {
            value
                .as_i64()
                .or_else(|| value.as_f64().map(|number| number as i64))
        })
        .unwrap_or(0)
}

fn motion_f64(request: &serde_json::Value, key: &str) -> f64 {
    request
        .get(key)
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(0.0)
}

fn motion_tags(request: &serde_json::Value) -> Vec<String> {
    request
        .get("tags")
        .and_then(serde_json::Value::as_array)
        .map(|tags| {
            tags.iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn companion_run_json(run: super::external_tools::CompanionRunView) -> serde_json::Value {
    serde_json::json!({
        "id": run.id,
        "running": run.running,
        "pid": run.pid,
        "command": run.command,
        "output": run.output,
        "log": run.log,
        "elapsed_seconds": run.elapsed_seconds,
        "exit_code": run.exit_code,
        "last_line": run.last_line,
        "detail": run.detail,
    })
}

struct SurfaceMediaImport {
    session: or_ipc::SharedProjectHost,
}

impl MediaImportHandler for SurfaceMediaImport {
    fn import(&self, source: &str) -> Result<MediaImportOutcome, FrameError> {
        let summary = match self.session.describe() {
            Ok(summary) => summary.summary,
            Err(error) => {
                return Ok(MediaImportOutcome {
                    succeeded: false,
                    error_code: "WEB_IMPORT_UNAVAILABLE".to_owned(),
                    message: error.to_string(),
                });
            }
        };
        let item = match prepare_import_source(source) {
            Ok(item) => item,
            Err(error) => {
                return Ok(MediaImportOutcome {
                    succeeded: false,
                    error_code: error.code_str().to_owned(),
                    message: error.to_string(),
                });
            }
        };
        let envelope = CommandEnvelope::add_media(
            summary.project_id,
            summary.project_instance_id,
            summary.project_revision,
            item,
        );
        match self
            .session
            .application(ApplicationRequest::Command(envelope))
        {
            Ok(ApplicationResponse::Command(_) | ApplicationResponse::Transaction(_)) => {
                Ok(MediaImportOutcome {
                    succeeded: true,
                    error_code: String::new(),
                    message: String::new(),
                })
            }
            Ok(ApplicationResponse::Error(error)) => Ok(MediaImportOutcome {
                succeeded: false,
                error_code: super::project::operation_error_code(error.code).to_owned(),
                message: error.to_string(),
            }),
            Ok(_) => Ok(MediaImportOutcome {
                succeeded: false,
                error_code: "UNEXPECTED_RESPONSE".to_owned(),
                message: "The project host returned an unexpected response.".to_owned(),
            }),
            Err(error) => Ok(MediaImportOutcome {
                succeeded: false,
                error_code: "WEB_IMPORT_FAILED".to_owned(),
                message: error.to_string(),
            }),
        }
    }

    fn upload_destination(&self, name: &str) -> Result<std::path::PathBuf, FrameError> {
        let Some(project_path) = self.session.project_path() else {
            return Err(FrameError {
                code: "WEB_IMPORT_NO_PROJECT".to_owned(),
                message: "The project has no file to keep an upload beside.".to_owned(),
            });
        };
        let directory = project_path
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."))
            .join("media");
        std::fs::create_dir_all(&directory).map_err(|error| FrameError {
            code: "WEB_IMPORT_UNWRITABLE".to_owned(),
            message: format!(
                "The folder {} cannot hold an upload: {error}.",
                directory.display()
            ),
        })?;
        // The browser's file name is untrusted text: keep its base name and its
        // extension, and nothing else. A name that escapes the directory would
        // write outside the project, and one that collides would overwrite the
        // file an earlier import already points at.
        let base = name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or("upload")
            .trim()
            .trim_start_matches('.')
            .replace(['\0', ':', '*', '?', '"', '<', '>', '|'], "_");
        let base = if base.is_empty() {
            "upload".to_owned()
        } else {
            base
        };
        let (stem, extension) = match base.rsplit_once('.') {
            Some((stem, extension)) if !stem.is_empty() => (stem, extension),
            _ => (base.as_str(), ""),
        };
        let mut candidate = directory.join(&base);
        let mut counter = 1;
        while candidate.exists() {
            let numbered = if extension.is_empty() {
                format!("{stem}-{counter}")
            } else {
                format!("{stem}-{counter}.{extension}")
            };
            candidate = directory.join(numbered);
            counter += 1;
        }
        Ok(candidate)
    }
}

/// The project could not be read well enough to answer about the mix.
///
/// The message is a sentence, because a person reads it in the loudness panel: a page that
/// cannot measure must say which half failed rather than show a fragment of a log.
fn unreadable(reason: impl std::fmt::Display) -> or_web::FrameError {
    or_web::FrameError {
        code: "WEB_MIX_UNREADABLE".to_owned(),
        message: format!("The host could not read this mix. {reason}"),
    }
}

impl PreviewFrameHandler for HostFrameRelay {
    /// Clears the meters on the one runtime that draws this project.
    ///
    /// The reset returns the runtime's own view; rather than convert it a second way, this
    /// asks [`Self::state`] afterwards — the same snapshot the state route answers, built by
    /// the same code, so a reset and a read can never describe different sessions.
    fn reset_meters(&self) -> Result<or_web::PreviewStateSnapshot, or_web::FrameError> {
        // The runtime's own code and sentence, through the same mapping the window's caller
        // uses: a page that could not clear the meters reads what the window would read, and
        // no new code is invented for a failure the preview family already names.
        self.runtime.reset_meters().map_err(|error| {
            let refusal = super::project_preview::preview_bridge_error(error);
            or_web::FrameError {
                code: refusal.code,
                message: refusal.message,
            }
        })?;
        self.state().ok_or_else(|| or_web::FrameError {
            code: "WEB_PREVIEW_NOT_READY".to_owned(),
            message: "the preview runtime has not published a frame yet".to_owned(),
        })
    }

    /// The transport's numbers, from the runtime that draws this project.
    ///
    /// `status` is a read: it takes the same borrowed host the frame path takes, so the
    /// page and the window describe the same session at the same revision.
    /// The distance to a delivery target, from the meter that draws this project.
    ///
    /// The measurement is the runtime's and the master's own range is the project's,
    /// read here rather than remembered: the bridge method (`preview_loudness_correction`)
    /// does exactly this, and the arithmetic and the sentence are `or_core`'s, so the page
    /// cannot disagree with the window about one mix.
    fn loudness_correction(
        &self,
        target: or_core::LoudnessTarget,
    ) -> Result<Option<or_web::LoudnessCorrectionSnapshot>, or_web::FrameError> {
        let borrowed = self.session.borrowed_host();
        let snapshot = self.runtime.status(&borrowed).map_err(|error| {
            let refusal = super::project_preview::preview_bridge_error(error);
            or_web::FrameError {
                code: refusal.code,
                message: refusal.message,
            }
        })?;
        let Some(measured) = snapshot
            .loudness
            .and_then(|loudness| loudness.integrated_lufs)
        else {
            return Ok(None);
        };
        let described = self.session.describe().map_err(unreadable)?;
        let settings = match self.session.application(or_core::ApplicationRequest::Query(
            or_core::QueryEnvelope::timeline_sequence_settings(
                described.summary.project_id,
                described.summary.project_instance_id,
            ),
        )) {
            Ok(or_core::ApplicationResponse::Query(result)) => result
                .timeline_sequence_settings
                .ok_or_else(|| unreadable("the sequence settings query answered nothing"))?,
            Ok(_) => {
                return Err(unreadable(
                    "the sequence settings query answered something else",
                ));
            }
            Err(error) => return Err(unreadable(error.to_string())),
        };
        Ok(or_core::correction_for(
            measured,
            target,
            settings.master.gain_millidecibels(),
            settings.master.ceiling_millidecibels(),
        )
        .map(|correction| or_web::LoudnessCorrectionSnapshot {
            target,
            measured_lufs: measured,
            distance_lu: correction.distance_lu,
            gain_millidecibels: correction.gain_millidecibels,
            clamped: correction.clamped,
            limiter_engaged: correction.limiter_engaged,
            actionable: correction.is_actionable(),
            summary: or_core::correction_summary(correction, target),
        }))
    }

    fn state(&self) -> Option<or_web::PreviewStateSnapshot> {
        let borrowed = self.session.borrowed_host();
        let snapshot = self.runtime.status(&borrowed).ok()?;
        Some(preview_state_snapshot(snapshot))
    }

    fn tick(&self) -> Result<or_web::PreviewStateSnapshot, or_web::FrameError> {
        let _relay = lock_relay(&self.relay_lock);
        let borrowed = self.session.borrowed_host();
        self.runtime
            .tick(&borrowed)
            .map(preview_state_snapshot)
            .map_err(|error| or_web::FrameError {
                code: error.code,
                message: error.message,
            })
    }

    /// A window of the programme mix as a 16-bit PCM WAV.
    fn audio_wav(
        &self,
        start_numerator: i64,
        start_denominator: i64,
        duration_numerator: i64,
        duration_denominator: i64,
    ) -> Result<Vec<u8>, or_web::FrameError> {
        let invalid = |message: String| or_web::FrameError {
            code: "WEB_INVALID_TIME".to_owned(),
            message,
        };
        let start_denominator = u32::try_from(start_denominator)
            .map_err(|_| invalid("the start denominator is out of range".to_owned()))?;
        let duration_denominator = u32::try_from(duration_denominator)
            .map_err(|_| invalid("the duration denominator is out of range".to_owned()))?;
        let start = or_core::RationalTime::new(start_numerator, start_denominator)
            .map_err(|error| invalid(error.to_string()))?;
        let duration = or_core::RationalTime::new(duration_numerator, duration_denominator)
            .map_err(|error| invalid(error.to_string()))?;
        let borrowed = self.session.borrowed_host();
        let trace_audio = or_render::trace::start();
        let samples = self
            .runtime
            .render_audio_window(&borrowed, start, duration)
            .map_err(|error| or_web::FrameError {
                code: error.code,
                message: error.message,
            })?;
        let wav = encode_pcm_wav(&samples, 48_000, 2);
        or_render::trace::record_at("audio_window", trace_audio);
        or_render::trace::sample("wav_bytes", wav.len() as f64);
        or_render::trace::sample("audio_samples", samples.len() as f64);
        Ok(wav)
    }

    fn audio_opus(
        &self,
        start_numerator: i64,
        start_denominator: i64,
        duration_numerator: i64,
        duration_denominator: i64,
    ) -> Result<Vec<u8>, or_web::FrameError> {
        self.audio_opus_with_encoding(
            start_numerator,
            start_denominator,
            duration_numerator,
            duration_denominator,
            or_web::PreviewAudioEncoding::default(),
        )
    }

    fn audio_opus_with_encoding(
        &self,
        start_numerator: i64,
        start_denominator: i64,
        duration_numerator: i64,
        duration_denominator: i64,
        encoding: or_web::PreviewAudioEncoding,
    ) -> Result<Vec<u8>, or_web::FrameError> {
        let invalid = |message: String| or_web::FrameError {
            code: "WEB_INVALID_TIME".to_owned(),
            message,
        };
        let start_denominator = u32::try_from(start_denominator)
            .map_err(|_| invalid("the start denominator is out of range".to_owned()))?;
        let duration_denominator = u32::try_from(duration_denominator)
            .map_err(|_| invalid("the duration denominator is out of range".to_owned()))?;
        let start = or_core::RationalTime::new(start_numerator, start_denominator)
            .map_err(|error| invalid(error.to_string()))?;
        let duration = or_core::RationalTime::new(duration_numerator, duration_denominator)
            .map_err(|error| invalid(error.to_string()))?;
        let borrowed = self.session.borrowed_host();
        let trace_audio = or_render::trace::start();
        let samples = self
            .runtime
            .render_audio_window(&borrowed, start, duration)
            .map_err(|error| or_web::FrameError {
                code: error.code,
                message: error.message,
            })?;
        let encoded = or_media::encode_ogg_opus_with_options(
            &samples,
            48_000,
            or_media::PreviewOpusOptions {
                bitrate_bps: encoding.bitrate_bps(),
                channels: encoding.channels,
                sample_rate: encoding.sample_rate,
            },
        )
        .map_err(|message| or_web::FrameError {
            code: "WEB_AUDIO_ENCODE_FAILED".to_owned(),
            message,
        })?;
        or_render::trace::record_at("audio_window", trace_audio);
        or_render::trace::sample("opus_bytes", encoded.len() as f64);
        or_render::trace::sample("audio_samples", samples.len() as f64);
        Ok(encoded)
    }

    fn play_muted(&self) -> Result<or_web::PreviewStateSnapshot, or_web::FrameError> {
        let _relay = lock_relay(&self.relay_lock);
        let borrowed = self.session.borrowed_host();
        self.runtime
            .play_without_audio(&borrowed)
            .map_err(|error| or_web::FrameError {
                code: error.code,
                message: error.message,
            })?;
        self.state().ok_or_else(|| or_web::FrameError {
            code: "WEB_PREVIEW_NOT_READY".to_owned(),
            message: "the preview runtime has not published a frame yet".to_owned(),
        })
    }

    /// Drives the runtime the window drives, and answers where it now stands.
    ///
    /// The six speeds are the window's own set, refused by name when they are not one of
    /// them: `set_speed` takes a rate, and a page that invented a seventh would be a
    /// second product with a different idea of what a speed is.
    fn transport(
        &self,
        action: TransportAction,
    ) -> Result<or_web::PreviewStateSnapshot, FrameError> {
        let _relay = lock_relay(&self.relay_lock);
        self.transport_unlocked(action)
    }

    fn frame_png(&self, request: FrameRequest) -> Result<Vec<u8>, FrameError> {
        self.frame(request).map(|reply| reply.bytes)
    }

    fn frame(&self, request: FrameRequest) -> Result<FrameReply, FrameError> {
        self.frame_shared_inner(request).map(|reply| FrameReply {
            bytes: (*reply.bytes).clone(),
            content_type: reply.content_type,
            width: reply.width,
            height: reply.height,
            frame_sequence: reply.frame_sequence,
            cached: reply.cached,
        })
    }

    fn frame_shared(&self, request: FrameRequest) -> Result<or_web::SharedFrameReply, FrameError> {
        self.frame_shared_inner(request)
    }

    fn tick_frame(
        &self,
        preset: Option<PreviewPreset>,
        max_width: u32,
    ) -> Result<TickFrameReply, FrameError> {
        self.tick_frame_shared(preset, max_width)
            .map(|reply| TickFrameReply {
                state: reply.state,
                frame: FrameReply {
                    bytes: (*reply.frame.bytes).clone(),
                    content_type: reply.frame.content_type,
                    width: reply.frame.width,
                    height: reply.frame.height,
                    frame_sequence: reply.frame.frame_sequence,
                    cached: reply.frame.cached,
                },
            })
    }

    fn note_web_preview(&self, preset: Option<PreviewPreset>) {
        self.runtime
            .note_web_viewer(preset.map(PreviewPreset::short_side));
    }

    fn trace_web_frame(&self, label: &str) {
        if or_render::trace::enabled() {
            or_render::trace::report(label);
            or_render::trace::reset();
        }
    }

    fn seek_frame_shared(
        &self,
        action: TransportAction,
        preset: Option<PreviewPreset>,
        max_width: u32,
    ) -> Result<or_web::SharedTickFrameReply, FrameError> {
        self.note_web_preview(preset);
        let _relay = lock_relay(&self.relay_lock);
        let state = self.transport_unlocked(action)?;
        let frame = self.frame_shared_unlocked(FrameRequest {
            numerator: state.position_numerator,
            denominator: i64::from(state.position_denominator),
            max_width,
            preset,
        })?;
        Ok(or_web::SharedTickFrameReply { state, frame })
    }

    fn tick_frame_shared(
        &self,
        preset: Option<PreviewPreset>,
        max_width: u32,
    ) -> Result<or_web::SharedTickFrameReply, FrameError> {
        self.note_web_preview(preset);
        let borrowed = self.session.borrowed_host();
        let _relay = lock_relay(&self.relay_lock);
        let snapshot = {
            let _quality =
                (!self.runtime.desktop_viewer_active()).then(crate::preview::web_preview_low_msaa);
            self.runtime.tick(&borrowed).map_err(|error| FrameError {
                code: error.code,
                message: error.message,
            })?
        };
        let state = preview_state_snapshot(snapshot);
        let frame = self.frame_shared_unlocked(FrameRequest {
            numerator: state.position_numerator,
            denominator: i64::from(state.position_denominator),
            max_width,
            preset,
        })?;
        Ok(or_web::SharedTickFrameReply { state, frame })
    }
}

fn lock_relay(lock: &std::sync::Mutex<()>) -> std::sync::MutexGuard<'_, ()> {
    lock.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl HostFrameRelay {
    fn transport_unlocked(
        &self,
        action: TransportAction,
    ) -> Result<or_web::PreviewStateSnapshot, FrameError> {
        let borrowed = self.session.borrowed_host();
        let _quality =
            (!self.runtime.desktop_viewer_active()).then(crate::preview::web_preview_low_msaa);
        let driven = match action {
            TransportAction::Play => self.runtime.play(&borrowed).map(|_| ()),
            TransportAction::Pause => self.runtime.pause(&borrowed).map(|_| ()),
            TransportAction::Seek {
                numerator,
                denominator,
            } => {
                // The route already refused a denominator that is not a 32-bit value, so
                // the only refusal left is `RationalTime`'s own (a zero denominator).
                let time =
                    RationalTime::new(numerator, denominator).map_err(|error| FrameError {
                        code: "WEB_INVALID_TIME".to_owned(),
                        message: error.to_string(),
                    })?;
                self.runtime.seek(&borrowed, time).map(|_| ())
            }
            TransportAction::Step { forward } => {
                let direction = if forward {
                    or_runtime::PreviewFrameStep::Next
                } else {
                    or_runtime::PreviewFrameStep::Previous
                };
                self.runtime.step(&borrowed, direction).map(|_| ())
            }
            TransportAction::SetSpeed { speed } => {
                let rate = match speed {
                    0.25 => RationalRate::new(1, 4),
                    0.5 => RationalRate::new(1, 2),
                    0.75 => RationalRate::new(3, 4),
                    1.0 => RationalRate::new(1, 1),
                    1.5 => RationalRate::new(3, 2),
                    2.0 => RationalRate::new(2, 1),
                    _ => {
                        return Err(FrameError {
                            code: "INVALID_PREVIEW_SPEED".to_owned(),
                            message: "preview speed must be 0.25, 0.5, 0.75, 1, 1.5 or 2"
                                .to_owned(),
                        });
                    }
                }
                .map_err(|error| FrameError {
                    code: "INVALID_PREVIEW_SPEED".to_owned(),
                    message: error.to_string(),
                })?;
                self.runtime.set_speed(&borrowed, rate).map(|_| ())
            }
        };
        driven.map_err(|error| FrameError {
            code: error.code,
            message: error.message,
        })?;
        // Answered by the same read `/api/preview/state` uses, so the page learns the
        // position the action actually produced rather than the one it asked for.
        self.state().ok_or_else(|| FrameError {
            code: "WEB_PREVIEW_NOT_READY".to_owned(),
            message: "the runtime has not published a frame yet".to_owned(),
        })
    }

    fn frame_shared_inner(
        &self,
        request: FrameRequest,
    ) -> Result<or_web::SharedFrameReply, FrameError> {
        let _relay = lock_relay(&self.relay_lock);
        self.frame_shared_unlocked(request)
    }

    fn frame_shared_unlocked(
        &self,
        request: FrameRequest,
    ) -> Result<or_web::SharedFrameReply, FrameError> {
        let numerator = request.numerator;
        let denominator = u32::try_from(request.denominator).map_err(|_| FrameError {
            code: "WEB_INVALID_TIME".to_owned(),
            message: "the denominator must be a positive 32-bit value".to_owned(),
        })?;
        let time = RationalTime::new(numerator, denominator).map_err(|error| FrameError {
            code: "WEB_INVALID_TIME".to_owned(),
            message: error.to_string(),
        })?;
        self.note_web_preview(request.preset);
        let borrowed = self.session.borrowed_host();
        let status = self
            .runtime
            .frame_status(&borrowed)
            .map_err(|error| FrameError {
                code: error.code,
                message: error.message,
            })?;
        let (render_width, render_height) = status.render_size.unwrap_or((0, 0));
        let revision = self.runtime.program_revision().unwrap_or(0);
        let encoding = request
            .preset
            .map(FrameEncoding::Preset)
            .unwrap_or(FrameEncoding::Legacy {
                max_width: request.max_width,
            });
        let playing = status.playback.playing;
        let mut sequence = status.playback.frame_sequence;
        let generation = status.playback.generation;
        let cache_key = |frame_sequence: u64| {
            if playing {
                FrameEncodeKey::Playing {
                    revision,
                    generation,
                    frame_sequence,
                    encoding,
                    render_width,
                    render_height,
                }
            } else {
                FrameEncodeKey::Paused {
                    revision,
                    numerator,
                    denominator: i64::from(denominator),
                    encoding,
                    render_width,
                    render_height,
                }
            }
        };
        let key = cache_key(sequence);
        if let Ok(mut cache) = self.frame_cache.lock()
            && let Some((bytes, content_type, width, height)) = cache.get(&key)
        {
            or_render::trace::count("preview_cache_hit", 1);
            return Ok(or_web::SharedFrameReply {
                bytes,
                content_type,
                width,
                height,
                frame_sequence: sequence,
                cached: true,
            });
        }
        // A paused frame that is already the latest published texture must not
        // be rendered a second time: the seek that produced it ran moments ago
        // and its pixels are still in the viewer mailbox. Only a paused request
        // for a time the runtime has not published seeks. Running playback is a
        // live picture and never seeks the transport.
        if !playing && status.playback.presented_time != Some(time) {
            let _quality =
                (!self.runtime.desktop_viewer_active()).then(crate::preview::web_preview_low_msaa);
            let rendered = self
                .runtime
                .seek(&borrowed, time)
                .map_err(|error| FrameError {
                    code: error.code,
                    message: error.message,
                })?;
            sequence = rendered.playback.frame_sequence;
        }
        let lease = crate::viewer_texture::acquire_latest().ok_or_else(|| FrameError {
            code: "WEB_PREVIEW_NOT_READY".to_owned(),
            message: "the runtime has not published a frame at that position".to_owned(),
        })?;
        let descriptor = lease.descriptor();
        let rgba = matches!(
            descriptor.pixel_format(),
            or_runtime::FramePixelFormat::Rgba8
        );
        let (source_width, source_height) = (descriptor.width(), descriptor.height());
        let cache = &self.frame_cache;
        let (width, height, content_type, content_hash, bytes, cached) =
            FRAME_SCRATCH.with(|cell| -> Result<_, FrameError> {
                let mut scratch = cell.borrow_mut();
                // When the Web-only renderer already produced the exact preset
                // size, encode RGBA straight to JPEG and skip the CPU scale copy.
                if let Some(preset) = request.preset {
                    let (target_width, target_height) =
                        preset_dimensions(source_width, source_height, preset);
                    if rgba && source_width == target_width && source_height == target_height {
                        let width = source_width;
                        let height = source_height;
                        let trace_hash = or_render::trace::start();
                        let content_hash = scaled_content_hash(lease.pixels());
                        or_render::trace::record_at("preview_hash", trace_hash);
                        if let Ok(mut guard) = cache.lock()
                            && let Some((bytes, cached_type)) =
                                guard.get_content(encoding, width, height, content_hash)
                        {
                            guard.put(key, Arc::clone(&bytes), cached_type, width, height);
                            return Ok((width, height, cached_type, content_hash, bytes, true));
                        }
                        let trace_encode = or_render::trace::start();
                        let encoded = or_render::encode_jpeg_rgba(
                            width,
                            height,
                            lease.pixels(),
                            preset.jpeg_quality(),
                        )
                        .map_err(|error| FrameError {
                            code: error.code().to_owned(),
                            message: "the frame could not be encoded as a JPEG".to_owned(),
                        })?;
                        or_render::trace::record_at("preview_jpeg", trace_encode);
                        or_render::trace::record_at("preview_scale", None);
                        or_render::trace::sample("preview_preset", preset.short_side() as f64);
                        or_render::trace::sample("preview_width", width as f64);
                        or_render::trace::sample("preview_height", height as f64);
                        or_render::trace::count("preview_cache_miss", 1);
                        or_render::trace::sample("preview_bytes", encoded.len() as f64);
                        let bytes = Arc::new(encoded);
                        if let Ok(mut guard) = cache.lock() {
                            guard.put_content(
                                encoding,
                                width,
                                height,
                                content_hash,
                                Arc::clone(&bytes),
                                "image/jpeg",
                            );
                            guard.put(key, Arc::clone(&bytes), "image/jpeg", width, height);
                        }
                        return Ok((width, height, "image/jpeg", content_hash, bytes, false));
                    }
                }
                let mut legacy_pixels: Vec<u8> = Vec::new();
                let (width, height, content_type, quality) = if let Some(preset) = request.preset {
                    let (width, height) = preset_dimensions(source_width, source_height, preset);
                    let trace_scale = or_render::trace::start();
                    scale_premultiplied_to_rgb_into(
                        lease.pixels(),
                        source_width,
                        source_height,
                        width,
                        height,
                        rgba,
                        &mut scratch,
                    );
                    or_render::trace::record_at("preview_scale", trace_scale);
                    or_render::trace::sample("preview_preset", preset.short_side() as f64);
                    (width, height, "image/jpeg", Some(preset.jpeg_quality()))
                } else {
                    let trace_scale = or_render::trace::start();
                    let scaled = scale_rgba(
                        lease.pixels(),
                        source_width,
                        source_height,
                        request.max_width,
                        rgba,
                    );
                    or_render::trace::record_at("preview_scale", trace_scale);
                    legacy_pixels = scaled.pixels;
                    (scaled.width, scaled.height, "image/png", None)
                };
                drop(lease);
                or_render::trace::sample("preview_width", width as f64);
                or_render::trace::sample("preview_height", height as f64);
                let source_pixels: &[u8] = if request.preset.is_some() {
                    &scratch.rgb
                } else {
                    &legacy_pixels
                };
                let trace_hash = or_render::trace::start();
                let content_hash = scaled_content_hash(source_pixels);
                or_render::trace::record_at("preview_hash", trace_hash);
                if let Ok(mut guard) = cache.lock()
                    && let Some((bytes, cached_type)) =
                        guard.get_content(encoding, width, height, content_hash)
                {
                    guard.put(key, Arc::clone(&bytes), cached_type, width, height);
                    return Ok((width, height, cached_type, content_hash, bytes, true));
                }
                let trace_encode = or_render::trace::start();
                let encoded = if let Some(quality) = quality {
                    or_render::encode_jpeg(width, height, source_pixels, quality).map_err(
                        |error| FrameError {
                            code: error.code().to_owned(),
                            message: "the frame could not be encoded as a JPEG".to_owned(),
                        },
                    )?
                } else {
                    or_render::motion::encode_png(width, height, source_pixels).map_err(
                        |error| FrameError {
                            code: error.code().to_owned(),
                            message: "the frame could not be encoded as a PNG".to_owned(),
                        },
                    )?
                };
                or_render::trace::record_at("preview_jpeg", trace_encode);
                or_render::trace::count("preview_cache_miss", 1);
                or_render::trace::sample("preview_bytes", encoded.len() as f64);
                let bytes = Arc::new(encoded);
                if let Ok(mut guard) = cache.lock() {
                    guard.put_content(
                        encoding,
                        width,
                        height,
                        content_hash,
                        Arc::clone(&bytes),
                        content_type,
                    );
                    guard.put(key, Arc::clone(&bytes), content_type, width, height);
                }
                Ok::<_, FrameError>((width, height, content_type, content_hash, bytes, false))
            })?;
        let _ = content_hash;
        Ok(or_web::SharedFrameReply {
            bytes,
            content_type,
            width,
            height,
            frame_sequence: sequence,
            cached,
        })
    }
}

fn preview_state_snapshot(
    snapshot: crate::preview::PreviewSnapshot,
) -> or_web::PreviewStateSnapshot {
    let playback = snapshot.playback;
    or_web::PreviewStateSnapshot {
        position_numerator: playback.position.numerator(),
        position_denominator: playback.position.denominator(),
        playing: playback.playing,
        width: snapshot.width,
        height: snapshot.height,
        generation: playback.generation,
        frame_sequence: playback.frame_sequence,
        carries_sound: snapshot.carries_sound,
        // The page needs the end of the programme and its rate to know whether
        // there is a picture at the playhead at all; the window reads the same two
        // numbers from the snapshot.
        content_end_numerator: playback.content_end.map(or_core::RationalTime::numerator),
        content_end_denominator: playback.content_end.map(|end| end.denominator()),
        frame_rate_numerator: playback.frame_rate.map(|rate| i64::from(rate.numerator())),
        frame_rate_denominator: playback.frame_rate.map(|rate| rate.denominator()),
    }
}

/// The short-side preset dimensions, preserving aspect and never upscaling.
fn preset_dimensions(source_width: u32, source_height: u32, preset: PreviewPreset) -> (u32, u32) {
    let short = source_width.min(source_height).max(1);
    let target_short = preset.short_side().min(short);
    if target_short >= short {
        return (source_width.max(1), source_height.max(1));
    }
    let (short_side, long_side) = if source_width <= source_height {
        (source_width, source_height)
    } else {
        (source_height, source_width)
    };
    let long = ((u64::from(long_side) * u64::from(target_short) * 2 + u64::from(short_side))
        / (u64::from(short_side) * 2))
        .max(1) as u32;
    if source_width <= source_height {
        (target_short, long)
    } else {
        (long, target_short)
    }
}

#[cfg(test)]
/// Box-resamples premultiplied BGRA to tightly packed RGB for JPEG.
///
/// Kept as the Windows/macOS spelling used by tests; the relay asks
/// [`scale_premultiplied_to_rgb`] with the mailbox's actual byte order because
/// Linux's FlPixelBufferTexture contract is RGBA.
fn scale_bgra_premultiplied_to_rgb(
    pixels: &[u8],
    width: u32,
    height: u32,
    target_width: u32,
    target_height: u32,
) -> Vec<u8> {
    scale_premultiplied_to_rgb(pixels, width, height, target_width, target_height, false)
}

#[derive(Default)]
pub(crate) struct FrameScratch {
    pub(crate) rgb: Vec<u8>,
    pub(crate) columns: Vec<(usize, usize)>,
    pub(crate) accum: Vec<u32>,
}

thread_local! {
    /// Per-connection scratch reused by the remote preview encoder. HTTP keep-alive
    /// keeps one connection thread serving a scrub loop, so the scale and JPEG
    /// resize buffers stay warm instead of allocating a full-frame scratch per hit.
    static FRAME_SCRATCH: std::cell::RefCell<FrameScratch> =
        std::cell::RefCell::new(FrameScratch::default());
}

/// Box-resamples premultiplied pixels in `rgba` or BGRA order to packed RGB.
///
/// Preview frames are rendered over an opaque black background, so premultiplied
/// channels are already the picture as seen; no alpha channel travels in JPEG.
#[cfg(test)]
fn scale_premultiplied_to_rgb(
    pixels: &[u8],
    width: u32,
    height: u32,
    target_width: u32,
    target_height: u32,
    rgba: bool,
) -> Vec<u8> {
    let mut scratch = FrameScratch::default();
    scale_premultiplied_to_rgb_into(
        pixels,
        width,
        height,
        target_width,
        target_height,
        rgba,
        &mut scratch,
    );
    scratch.rgb
}

fn scale_premultiplied_to_rgb_into(
    pixels: &[u8],
    width: u32,
    height: u32,
    target_width: u32,
    target_height: u32,
    rgba: bool,
    scratch: &mut FrameScratch,
) {
    let (red_index, blue_index) = if rgba {
        (0usize, 2usize)
    } else {
        (2usize, 0usize)
    };
    let target_width = target_width.clamp(1, width.max(1));
    let target_height = target_height.clamp(1, height.max(1));
    let row_bytes = target_width as usize * 3;
    let byte_len = row_bytes * target_height as usize;
    scratch.rgb.clear();
    scratch.rgb.resize(byte_len, 0);
    let out = &mut scratch.rgb;
    if target_width == width && target_height == height {
        for (source, dest) in pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(out.as_chunks_mut::<3>().0.iter_mut())
        {
            dest[0] = source[red_index];
            dest[1] = source[1];
            dest[2] = source[blue_index];
        }
        return;
    }
    scratch.columns.clear();
    scratch.columns.reserve(target_width as usize);
    for x in 0..target_width {
        let start = x * width / target_width;
        let end = (((x + 1) * width) / target_width).max(start + 1).min(width);
        scratch.columns.push((start as usize, end as usize));
    }
    scratch.accum.clear();
    scratch.accum.resize(target_width as usize * 3, 0);
    for y in 0..target_height {
        scratch.accum.fill(0);
        let y_start = y * height / target_height;
        let y_end = (((y + 1) * height) / target_height)
            .max(y_start + 1)
            .min(height);
        for row_index in y_start..y_end {
            let row = &pixels[row_index as usize * width as usize * 4..];
            let mut out_index = 0usize;
            for &(x_start, x_end) in &scratch.columns {
                let slice = &row[x_start * 4..x_end * 4];
                let (mut red, mut green, mut blue) = (0u32, 0u32, 0u32);
                for pixel in slice.as_chunks::<4>().0 {
                    red += u32::from(pixel[red_index]);
                    green += u32::from(pixel[1]);
                    blue += u32::from(pixel[blue_index]);
                }
                scratch.accum[out_index] += red;
                scratch.accum[out_index + 1] += green;
                scratch.accum[out_index + 2] += blue;
                out_index += 3;
            }
        }
        let dest = &mut out[y as usize * row_bytes..(y as usize + 1) * row_bytes];
        let mut accum_index = 0usize;
        let mut dest_index = 0usize;
        let rows = (y_end - y_start).max(1);
        for &(x_start, x_end) in &scratch.columns {
            let count = ((x_end - x_start) as u32 * rows).max(1);
            dest[dest_index] = (scratch.accum[accum_index] / count) as u8;
            dest[dest_index + 1] = (scratch.accum[accum_index + 1] / count) as u8;
            dest[dest_index + 2] = (scratch.accum[accum_index + 2] / count) as u8;
            accum_index += 3;
            dest_index += 3;
        }
    }
}

struct ScaledFrame {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

/// Box-samples a frame down to `max_width`, leaving a smaller one alone.
///
/// The adapter stores premultiplied BGRA; a PNG carries straight RGBA. Both
/// conversions happen here, once, at the boundary — not in the page, and not in an
/// encoder that only knows about straight colour.
fn scale_rgba(pixels: &[u8], width: u32, height: u32, max_width: u32, rgba: bool) -> ScaledFrame {
    let (red_index, blue_index) = if rgba {
        (0usize, 2usize)
    } else {
        (2usize, 0usize)
    };
    let target_width = width.min(max_width).max(1);
    if target_width == width && width > 0 && height > 0 {
        let mut out = Vec::with_capacity(pixels.len());
        for chunk in pixels.as_chunks::<4>().0 {
            let (red, green, blue) =
                unpremultiply(chunk[red_index], chunk[1], chunk[blue_index], chunk[3]);
            out.extend_from_slice(&[red, green, blue, chunk[3]]);
        }
        return ScaledFrame {
            width,
            height,
            pixels: out,
        };
    }
    let target_height = if target_width == width {
        height
    } else {
        ((u64::from(height) * u64::from(target_width)) / u64::from(width.max(1))).max(1) as u32
    };
    let source_xs: Vec<usize> = (0..target_width)
        .map(|x| {
            (((u64::from(x) * u64::from(width)) / u64::from(target_width.max(1))) as usize) * 4
        })
        .collect();
    let mut out = Vec::with_capacity(target_width as usize * target_height as usize * 4);
    for y in 0..target_height {
        let row = (((u64::from(y) * u64::from(height)) / u64::from(target_height.max(1))) as usize)
            * width as usize
            * 4;
        for &column in &source_xs {
            let index = row + column;
            let (red, green, blue, alpha) = (
                pixels[index + red_index],
                pixels[index + 1],
                pixels[index + blue_index],
                pixels[index + 3],
            );
            let (red, green, blue) = unpremultiply(red, green, blue, alpha);
            out.extend_from_slice(&[red, green, blue, alpha]);
        }
    }
    ScaledFrame {
        width: target_width,
        height: target_height,
        pixels: out,
    }
}

/// Undoes the adapter's premultiplied alpha for one pixel.
fn unpremultiply(red: u8, green: u8, blue: u8, alpha: u8) -> (u8, u8, u8) {
    if alpha == 0 {
        return (0, 0, 0);
    }
    if alpha == 255 {
        return (red, green, blue);
    }
    let scale = |channel: u8| {
        ((u32::from(channel) * 255 + u32::from(alpha) / 2) / u32::from(alpha)).min(255) as u8
    };
    (scale(red), scale(green), scale(blue))
}

/// Where a staged Flutter web build is, when this install carries one.
///
/// `OR_WEB_BUNDLE` is the development override and the lane hook; the three
/// candidates are the layouts the three packages use — a Linux and a Windows
/// bundle keep their resources in `data/` beside the executable, and a macOS app
/// keeps them in `../Resources`. A directory without an `index.html` is not a
/// build, so a half-staged folder is refused rather than served as a blank page.
fn web_bundle_root() -> Option<std::path::PathBuf> {
    if let Some(explicit) = std::env::var_os("OR_WEB_BUNDLE") {
        let path = std::path::PathBuf::from(explicit);
        if path.join("index.html").is_file() {
            return Some(path);
        }
    }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    [
        dir.join("data").join("web"),
        dir.join("web"),
        dir.join("..").join("Resources").join("web"),
    ]
    .into_iter()
    .find(|path| path.join("index.html").is_file())
}

/// The page's tracking walk, run through the window's own tracker.
///
/// Stabilising or following motion is a decode walk and a timeline command; the
/// report is eleven numbers and flags, which the page's inspector already knows
/// how to read because the window's does. Answering from the bridge means the
/// walk and the write are the ones the window would have done.
struct SurfaceTracking {
    session: or_ipc::SharedProjectHost,
}

impl PreviewTrackingHandler for SurfaceTracking {
    fn track(
        &self,
        track_id: &str,
        clip_id: &str,
        stabilise: bool,
        stride_frames: u32,
    ) -> Result<serde_json::Value, FrameError> {
        let described = self.session.describe().map_err(|error| FrameError {
            code: "WEB_STATE_UNAVAILABLE".to_owned(),
            message: error.to_string(),
        })?;
        let summary = described.summary;
        match super::project_tracking::track_clip_host(
            &self.session,
            &summary.project_id.to_string(),
            &summary.project_instance_id.to_string(),
            summary.project_revision.value(),
            track_id,
            clip_id,
            stabilise,
            stride_frames,
        ) {
            Ok(view) => Ok(serde_json::json!({
                "succeeded": view.succeeded,
                "error_code": view.error_code,
                "message": view.message,
                "keyframes": view.keyframes,
                "moved_pixels_x": view.moved_pixels_x,
                "moved_pixels_y": view.moved_pixels_y,
                "measured_frames": view.measured_frames,
                "source_width": view.source_width,
                "source_height": view.source_height,
                "working_factor": view.working_factor,
                "gaps": view.gaps,
                "steady": view.steady,
            })),
            Err(error) => Err(FrameError {
                code: error.code,
                message: error.message,
            }),
        }
    }
}

/// One frame of a join, drawn through the window's own renderer.
///
/// The page's transition picker and the window's draw the same picture because
/// both reach the one function: the decode, the resample, the transition and the
/// PNG encoder are the application crate's, and this type only carries the
/// session they run against.
struct SurfaceTransitionPreview {
    session: or_ipc::SharedProjectHost,
}

impl PreviewTransitionHandler for SurfaceTransitionPreview {
    fn frame_png(
        &self,
        track_id: &str,
        clip_id: &str,
        kind: &str,
        progress_basis_points: u16,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, FrameError> {
        let summary = self.session.describe().map_err(|error| FrameError {
            code: "WEB_STATE_UNAVAILABLE".to_owned(),
            message: error.to_string(),
        })?;
        let view = super::project_preview::transition_view_host(
            &self.session,
            &summary.summary.project_id.to_string(),
            &summary.summary.project_instance_id.to_string(),
            summary.summary.project_revision.value(),
            track_id,
            clip_id,
            kind,
            progress_basis_points,
            width,
            height,
        );
        if view.ok {
            return Ok(view.png);
        }
        Err(FrameError {
            code: view.code,
            message: view.message,
        })
    }
}

impl ProjectHostHandle {
    /// The doors this project opens to a browser, captured for one server request.
    fn web_project_surface(&self) -> WebProjectSurface {
        let relay = Arc::new(HostFrameRelay {
            runtime: Arc::clone(&self.preview_runtime),
            session: self.host.shared_handle(),
            frame_cache: std::sync::Mutex::new(FrameEncodeCache::default()),
            relay_lock: std::sync::Mutex::new(()),
        });
        let imports = Arc::new(SurfaceMediaImport {
            session: self.host.shared_handle(),
        });
        let artifacts = Arc::new(SurfaceMediaArtifacts {
            session: self.host.shared_handle(),
            service: self.media_artifact_service.clone(),
        });
        let transitions = Arc::new(SurfaceTransitionPreview {
            session: self.host.shared_handle(),
        });
        let tracking = Arc::new(SurfaceTracking {
            session: self.host.shared_handle(),
        });
        WebProjectSurface {
            host: self.host.shared_handle(),
            frames: Some(relay as Arc<dyn PreviewFrameHandler>),
            imports: Some(imports as Arc<dyn MediaImportHandler>),
            artifacts: Some(artifacts as Arc<dyn MediaArtifactHandler>),
            transitions: Some(transitions as Arc<dyn PreviewTransitionHandler>),
            tracking: Some(tracking as Arc<dyn PreviewTrackingHandler>),
            transcription: Some(Arc::new(SurfaceTranscription {
                service: self.transcription_service.clone(),
            }) as Arc<dyn WebTranscriptionControl>),
            actions: Some(Arc::new(SurfaceProjectActions { host: self.clone() })
                as Arc<dyn WebProjectActions>),
            descriptor_path: self.host.descriptor_path(),
        }
    }

    /// Starts the embedded surface for this project, or reports the running one.
    ///
    /// The server shares THIS handle's session rather than opening the project a
    /// second time: two sessions over one file are two revisions, and the second
    /// edit would be validated against a base that stopped being true.
    pub fn start_web_surface(
        &self,
        host: String,
        port: u16,
    ) -> Result<WebSurfaceState, ProjectBridgeError> {
        let mut runtime = lock_web_surface()?;
        let name = self
            .host
            .describe()
            .ok()
            .map(|described| described.summary.name)
            .unwrap_or_else(|| {
                self.project_path
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "Project".to_owned())
            });
        // A server started at Home (without a project) is already listening when
        // the window later opens one. The shared workspace is read from the
        // canonical tab list, so the desktop's active tab and its open tabs reach
        // the browser without creating a second workspace.
        runtime.workspace.sync_from_canonical();
        if runtime.workspace.workspace_is_empty() {
            runtime
                .workspace
                .seed(self.web_project_surface(), self.project_path.clone(), name);
        }
        or_web::notify_workspace_changed();
        if runtime.server.is_some() {
            return Ok(runtime.state());
        }
        runtime.start(host, port)
    }

    /// Stops the listener and forgets the advertised address.
    pub fn stop_web_surface(&self) -> Result<WebSurfaceState, ProjectBridgeError> {
        let mut runtime = lock_web_surface()?;
        runtime.stop();
        Ok(runtime.state())
    }

    /// What the Settings row should currently say.
    pub fn web_surface_state(&self) -> Result<WebSurfaceState, ProjectBridgeError> {
        let runtime = lock_web_surface()?;
        Ok(runtime.state())
    }
}

/// Starts the browser surface before the window has opened a project.
///
/// The Web interface has to be able to begin a project on its own — without the
/// desktop window holding one open first. The socket is therefore allowed to run
/// with an empty workspace, where `/api/session` answers "no project" and the page
/// shows Home. The first project a person creates or opens on the page fills the
/// workspace, and a project the window opens later seeds it when it is still empty.
pub fn start_web_surface_detached(
    host: String,
    port: u16,
) -> Result<WebSurfaceState, ProjectBridgeError> {
    crate::platform::install_active_platform();
    // Startup housekeeping: stale `*.bak-*` scratch copies in the support folder
    // (a test lane or a manual repair left them) are removed once they are a
    // week old; real files (tabs, settings, workspace, caches) are untouched.
    if let Some(root) = or_web::app_support_root() {
        or_web::prune_stale_bak_files(&root, std::time::Duration::from_secs(7 * 24 * 3600));
    }
    let mut runtime = lock_web_surface()?;
    if runtime.server.is_some() {
        return Ok(runtime.state());
    }
    runtime.start(host, port)
}

/// Stops the process-wide surface before the GUI has any project handle.
pub fn stop_web_surface_detached() -> Result<WebSurfaceState, ProjectBridgeError> {
    let mut runtime = lock_web_surface()?;
    runtime.stop();
    Ok(runtime.state())
}

/// Reports the process-wide surface state when the window is at Home.
pub fn web_surface_state_detached() -> Result<WebSurfaceState, ProjectBridgeError> {
    let runtime = lock_web_surface()?;
    Ok(runtime.state())
}

/// Clears the process-wide surface and workspace between integration tests.
///
/// The server and workspace are process-wide because a running app has one page.
/// Tests exercise several handles in one binary and therefore need the same reset
/// the app gets by stopping the surface and closing every Web project. This is a
/// test hook only; no production path calls it.
/// Turns the shared `tabs.json` sync back on (or off) for a test that drives
/// the canonical-workspace path itself. Test hook only.
#[doc(hidden)]
pub fn set_canonical_workspace_sync_for_tests(enabled: bool) {
    CANONICAL_WORKSPACE_SYNC.store(enabled, Ordering::SeqCst);
}

#[doc(hidden)]
pub fn reset_web_surface_for_tests() -> Result<(), ProjectBridgeError> {
    CANONICAL_WORKSPACE_SYNC.store(false, Ordering::SeqCst);
    let mut runtime = lock_web_surface()?;
    runtime.stop();
    let workspace = runtime.workspace.clone();
    let _ = WebProjectHosting::close_project(&*workspace, true, false);
    *runtime = WebSurfaceRuntime::stopped();
    Ok(())
}

/// One project the web workspace can serve.
struct WebProjectEntry {
    surface: WebProjectSurface,
    /// The owning handle keeps the host's local IPC server alive.
    ///
    /// A browser-created host is not held by the desktop tab strip, so without
    /// this the `ProjectHostHandle` built in `open_project` would drop at the
    /// end of that function and take the IPC endpoint with it. The page would
    /// still edit the shared project, while the assistant's MCP server followed
    /// a descriptor that had already been removed. A host seeded from the
    /// desktop tab keeps its server through that tab's handle instead.
    _keepalive: Option<ProjectHostHandle>,
    path: std::path::PathBuf,
    name: String,
    project_id: String,
    project_instance_id: String,
    /// True when the desktop window owns the host and the browser is only a
    /// second view. Closing this browser tab must detach, not close the desktop
    /// project or remove it from the shared registry.
    borrowed: bool,
}

impl WebProjectEntry {
    /// Closes the project this entry owns, or detaches a borrowed view.
    ///
    /// A borrowed entry is a view of a project the desktop window owns: the
    /// close only tells its host another surface is done with it (the desktop
    /// tab's handle keeps the host and its IPC server). An entry this browser
    /// opened owns the host, so closing it runs the full teardown
    /// (`ProjectHostHandle::close_owned`) — stopping local IPC and draining the
    /// preview runtime. Closing it with `close_shared` alone left the IPC worker
    /// holding the live host and its decoder sessions alive forever.
    fn close_if_owned(
        mut self,
        discard_unsaved: bool,
        discard_recovery_checkpoint: bool,
    ) -> Result<(), or_ipc::LiveProjectHostError> {
        if self.borrowed {
            return self
                .surface
                .host
                .close_shared(discard_unsaved, discard_recovery_checkpoint);
        }
        match self._keepalive.take() {
            Some(mut handle) => handle.close_owned(discard_unsaved, discard_recovery_checkpoint),
            None => self
                .surface
                .host
                .close_shared(discard_unsaved, discard_recovery_checkpoint),
        }
    }
}

/// The browser's own project lifecycle.
///
/// The desktop UI owns its tabs through opaque handles. The browser cannot hold
/// one of those handles, so the process keeps the same kind of Rust host behind
/// this workspace: the page asks the server to create, open or close, the server
/// asks the application crate to build the real host, and every later request
/// goes through that host. Nothing here edits a project itself.
///
/// The projects a browser has open, and which one it is looking at.
///
/// A browser is a workspace now: opening a second project adds a tab, exactly
/// as the desktop window does. The browser cannot hold a desktop
/// `ProjectSessionHandle`, so the host keeps the real handles here, keyed by
/// the project id the page already puts in every request envelope.
fn workspace_session_file() -> Option<std::path::PathBuf> {
    or_web::app_support_root().map(|root| root.join("tabs.json"))
}

/// Announces a desktop workspace write to every open browser event stream.
pub(crate) fn notify_desktop_workspace_changed() {
    or_web::notify_workspace_changed();
}

fn unix_seconds_iso(seconds: u64) -> String {
    // Civil date from Unix days (Howard Hinnant's algorithm), used only for the
    // recent-project index this surface shares with the desktop.
    let days = (seconds / 86_400) as i64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    let rem = seconds % 86_400;
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

fn record_recent_project(path: &std::path::Path, name: &str) {
    let Some(root) = or_web::app_support_root() else {
        return;
    };
    let file = root.join("recent-projects.v1.json");
    let existing = std::fs::read_to_string(&file)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
    let path_text = path.to_string_lossy().into_owned();
    let name_text = name.trim();
    let name_text = if name_text.is_empty() {
        "Project"
    } else {
        name_text
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let mut rows: Vec<serde_json::Value> = Vec::new();
    rows.push(serde_json::json!({
        "path": path_text,
        "name": name_text,
        "lastOpened": unix_seconds_iso(now),
    }));
    if let Some(projects) = existing
        .as_ref()
        .and_then(|value| value.get("projects"))
        .and_then(serde_json::Value::as_array)
    {
        for row in projects {
            let Some(existing_path) = row.get("path").and_then(serde_json::Value::as_str) else {
                continue;
            };
            if existing_path == path_text {
                continue;
            }
            rows.push(row.clone());
            if rows.len() >= 12 {
                break;
            }
        }
    }
    let text = serde_json::json!({ "version": 1, "projects": rows }).to_string();
    let _ = std::fs::create_dir_all(&root);
    let temporary = root.join(format!(
        "recent-projects.v1.json.tmp-{}",
        std::process::id()
    ));
    if std::fs::write(&temporary, text).is_ok() {
        let _ = std::fs::rename(&temporary, &file);
    }
}

struct WebProjects {
    entries: Vec<WebProjectEntry>,
    active: usize,
}

/// Whether a shared project surface is on a host that has started closing.
///
/// A borrowed entry on such a host is no longer a project the page can show:
/// every read asks the host and gets `SessionClosing`. Checked before keeping
/// or adding a canonical tab so the workspace drops it instead of serving a
/// stale closing session (the `WEB_SESSION_CLOSING` answer after the desktop
/// window closed its project).
fn host_is_closing(surface: &WebProjectSurface) -> bool {
    matches!(
        surface.host.describe(),
        Err(or_ipc::LiveProjectHostError::SessionClosing)
    )
}

struct WebProjectWorkspace {
    projects: std::sync::Mutex<WebProjects>,
}

impl WebProjectWorkspace {
    fn new() -> Self {
        Self {
            projects: std::sync::Mutex::new(WebProjects {
                entries: Vec::new(),
                active: 0,
            }),
        }
    }

    fn workspace_is_empty(&self) -> bool {
        self.projects
            .lock()
            .map(|projects| projects.entries.is_empty())
            .unwrap_or(true)
    }

    /// Aligns this browser workspace with the desktop's canonical tab file.
    ///
    /// Tabs the desktop has open resolve to the same live host through the shared
    /// registry, so both UIs observe one revision and one source of truth. A
    /// malformed or missing file leaves the in-memory workspace alone rather than
    /// throwing away open work.
    fn sync_from_canonical(&self) {
        if !CANONICAL_WORKSPACE_SYNC.load(Ordering::SeqCst) {
            return;
        }
        let Some(file) = workspace_session_file() else {
            return;
        };
        if !file.is_file() {
            return;
        }
        let Ok(session) = or_core::load_session(&file) else {
            return;
        };
        let Ok(mut projects) = self.projects.lock() else {
            return;
        };
        let previous_active = projects.active;
        let mut desired: Vec<WebProjectEntry> = Vec::new();
        let mut pending_drops: Vec<WebProjectEntry> = Vec::new();
        for tab in &session.tabs {
            let path_buf = std::path::PathBuf::from(&tab.path);
            if let Some(index) = projects
                .entries
                .iter()
                .position(|entry| entry.path == path_buf)
            {
                let entry = projects.entries.remove(index);
                // A borrowed entry whose desktop host has closed (the tab file
                // can still name it while the desktop rewrites it) must not be
                // served: describe() would answer `WEB_SESSION_CLOSING` for a
                // project that is really gone. Drop it so `/api/session`
                // reports no project; a later tab for the path starts fresh.
                if entry.borrowed && host_is_closing(&entry.surface) {
                    pending_drops.push(entry);
                    continue;
                }
                desired.push(entry);
                continue;
            }
            if let Some(handle) = super::project::shared_project_handle(&path_buf) {
                let name = path_buf
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "Project".to_owned());
                let surface = handle.web_project_surface();
                let entry = web_project_entry(surface, path_buf, name, Some(handle), true);
                if host_is_closing(&entry.surface) {
                    pending_drops.push(entry);
                    continue;
                }
                desired.push(entry);
            }
        }
        // Keep any browser-created project that has not yet been reflected in the
        // canonical file only when the canonical file does not exist; a valid
        // canonical file is authoritative.
        let dropped: Vec<WebProjectEntry> = std::mem::take(&mut projects.entries);
        let active_id = session.active.map(|id| id.to_string());
        projects.entries = desired;
        let len = projects.entries.len();
        projects.active = active_id
            .as_ref()
            .and_then(|active| {
                projects
                    .entries
                    .iter()
                    .position(|entry| &entry.project_id == active)
            })
            .unwrap_or_else(|| previous_active.min(len.saturating_sub(1)));
        drop(projects);
        for entry in dropped.into_iter().chain(pending_drops) {
            let _ = entry.close_if_owned(true, false);
        }
    }

    /// Writes the browser workspace back to the canonical tab file, preserving
    /// groups and per-tab view state that the desktop recorded.
    fn write_canonical(&self) {
        if !CANONICAL_WORKSPACE_SYNC.load(Ordering::SeqCst) {
            return;
        }
        let Some(file) = workspace_session_file() else {
            return;
        };
        let existing =
            or_core::load_session(&file).unwrap_or_else(|_| or_core::WorkspaceSession::new());
        let groups = existing.groups.clone();
        let existing_tabs = existing.tabs.clone();
        let Ok(projects) = self.projects.lock() else {
            return;
        };
        let mut session = or_core::WorkspaceSession::new();
        for group in &groups {
            let _ = session.restore_group(&group.id, &group.name, group.collapsed);
        }
        for entry in &projects.entries {
            let Ok(project_id) = entry.project_id.parse::<or_core::ProjectId>() else {
                continue;
            };
            if session.tabs.iter().any(|tab| tab.project == project_id) {
                continue;
            }
            if session
                .open(project_id, entry.path.to_string_lossy().into_owned())
                .is_err()
            {
                continue;
            }
            if let Some(old) = existing_tabs
                .iter()
                .find(|tab| tab.project == project_id || tab.path == entry.path.to_string_lossy())
            {
                if !old.view.is_empty() {
                    let _ = session.set_view(project_id, old.view.clone());
                }
                if let Some(group) = old.group.as_deref()
                    && session.groups.iter().any(|candidate| candidate.id == group)
                {
                    let _ = session.assign_group(project_id, Some(group));
                }
            }
        }
        if let Some(active) = projects
            .entries
            .get(projects.active)
            .and_then(|entry| entry.project_id.parse::<or_core::ProjectId>().ok())
        {
            session.activate(active);
        }
        drop(projects);
        let _ = or_core::save_session(&file, &session);
    }

    /// Retires borrowed entries whose desktop host has started closing.
    ///
    /// Called after every canonical sync: the desktop may have closed its
    /// project without the canonical `tabs.json` being rewritten yet (or at all,
    /// when the window never persisted a tab row). Keeping such an entry made
    /// `/api/session` answer `503 WEB_SESSION_CLOSING` for a project that is
    /// really gone; dropping it reports an empty session and lets the page open
    /// another project. A project the browser itself opened is not borrowed and
    /// is closed by its own route instead.
    fn drop_closing_borrowed_entries(&self) {
        let mut dropped: Vec<WebProjectEntry> = Vec::new();
        if let Ok(mut projects) = self.projects.lock() {
            let mut index = 0;
            while index < projects.entries.len() {
                if projects.entries[index].borrowed
                    && host_is_closing(&projects.entries[index].surface)
                {
                    let entry = projects.entries.remove(index);
                    dropped.push(entry);
                    if projects.entries.is_empty() {
                        projects.active = 0;
                    } else if index < projects.active {
                        projects.active -= 1;
                    } else if index == projects.active {
                        projects.active = index.min(projects.entries.len() - 1);
                    }
                } else {
                    index += 1;
                }
            }
        }
        for entry in dropped {
            let _ = entry.close_if_owned(true, false);
        }
    }

    fn seed(&self, surface: WebProjectSurface, path: std::path::PathBuf, name: String) {
        let Ok(mut projects) = self.projects.lock() else {
            return;
        };
        if !projects.entries.is_empty() {
            return;
        }
        projects
            .entries
            .push(web_project_entry(surface, path, name, None, true));
        projects.active = 0;
    }

    /// The surface of one project, or of the active project when `project_id`
    /// is empty. Every `ApplicationRequest` envelope already names its project,
    /// so a background tab's command reaches its own host instead of whichever
    /// tab is in front.
    fn surface_for(&self, project_id: &str) -> Option<WebProjectSurface> {
        let projects = self.projects.lock().ok()?;
        if project_id.trim().is_empty() {
            return projects
                .entries
                .get(projects.active)
                .map(|entry| entry.surface.clone());
        }
        projects
            .entries
            .iter()
            .find(|entry| entry.project_id == project_id || entry.project_instance_id == project_id)
            .map(|entry| entry.surface.clone())
    }

    fn activate(&self, project_id: &str) -> Result<(), FrameError> {
        let mut projects = self.projects.lock().map_err(|_| {
            frame_error(
                "WEB_STATE_UNAVAILABLE",
                "the project workspace is unavailable".to_owned(),
            )
        })?;
        let Some(index) = projects.entries.iter().position(|entry| {
            entry.project_id == project_id || entry.project_instance_id == project_id
        }) else {
            return Err(frame_error(
                "WEB_NO_PROJECT",
                "no open project has that id".to_owned(),
            ));
        };
        projects.active = index;
        Ok(())
    }

    /// Adds an entry, or brings forward the tab already holding that path.
    fn push_entry(&self, entry: WebProjectEntry) -> Result<(), FrameError> {
        let mut projects = self.projects.lock().map_err(|_| {
            frame_error(
                "WEB_STATE_UNAVAILABLE",
                "the project workspace is unavailable".to_owned(),
            )
        })?;
        if let Some(index) = projects
            .entries
            .iter()
            .position(|existing| existing.path == entry.path)
        {
            projects.active = index;
            return Ok(());
        }
        projects.entries.push(entry);
        projects.active = projects.entries.len() - 1;
        Ok(())
    }

    fn close_project_id(
        &self,
        project_id: Option<&str>,
        discard_unsaved: bool,
        discard_recovery_checkpoint: bool,
    ) -> Result<(), FrameError> {
        let mut projects = self.projects.lock().map_err(|_| {
            frame_error(
                "WEB_STATE_UNAVAILABLE",
                "the project workspace is unavailable".to_owned(),
            )
        })?;
        if projects.entries.is_empty() {
            return Ok(());
        }
        let index = match project_id.map(str::trim).filter(|id| !id.is_empty()) {
            Some(id) => projects
                .entries
                .iter()
                .position(|entry| entry.project_id == id || entry.project_instance_id == id),
            None => Some(projects.active),
        };
        let Some(index) = index else {
            return Err(frame_error(
                "WEB_NO_PROJECT",
                "no open project has that id".to_owned(),
            ));
        };
        if !projects.entries[index].borrowed {
            // A project this browser opened owns its host: the close must stop
            // its local IPC server and drain its preview runtime, not only mark
            // the shared session closing. See `close_owned`.
            let keepalive = projects.entries[index]._keepalive.take();
            let teardown = match keepalive {
                Some(mut handle) => {
                    handle.close_owned(discard_unsaved, discard_recovery_checkpoint)
                }
                None => projects.entries[index]
                    .surface
                    .host
                    .close_shared(discard_unsaved, discard_recovery_checkpoint),
            };
            teardown.map_err(web_close_error)?;
        }
        let entry = projects.entries.remove(index);
        if projects.entries.is_empty() {
            projects.active = 0;
        } else if index == projects.active {
            // Closing the tab in front brings its right-hand neighbour forward,
            // or the last tab when it was last — the rule the desktop strip uses.
            projects.active = index.min(projects.entries.len() - 1);
        } else if index < projects.active {
            projects.active -= 1;
        }
        drop(projects);
        if !entry.borrowed {
            unregister_web_project(&entry.path);
        }
        Ok(())
    }
}

/// Maps a shared-host close refusal to the code a browser page acts on.
fn web_close_error(error: or_ipc::LiveProjectHostError) -> FrameError {
    let code = match error {
        or_ipc::LiveProjectHostError::UnsavedChanges => "WEB_UNSAVED_CHANGES",
        or_ipc::LiveProjectHostError::SessionClosing => "WEB_SESSION_CLOSING",
        or_ipc::LiveProjectHostError::LockPoisoned => "WEB_STATE_UNAVAILABLE",
        _ => "WEB_PROJECT_CLOSE_FAILED",
    };
    frame_error(code, error.to_string())
}

fn web_project_entry(
    surface: WebProjectSurface,
    path: std::path::PathBuf,
    name: String,
    keepalive: Option<ProjectHostHandle>,
    borrowed: bool,
) -> WebProjectEntry {
    let summary = surface
        .host
        .describe()
        .ok()
        .map(|described| described.summary);
    WebProjectEntry {
        project_id: summary
            .as_ref()
            .map(|summary| summary.project_id.to_string())
            .unwrap_or_default(),
        project_instance_id: summary
            .as_ref()
            .map(|summary| summary.project_instance_id.to_string())
            .unwrap_or_default(),
        name: summary.map(|summary| summary.name).unwrap_or(name),
        surface,
        _keepalive: keepalive,
        path,
        borrowed,
    }
}

fn unregister_web_project(path: &std::path::Path) {
    // The registry is owned by the app bridge's project module. This module
    // reaches it through the public helper, not by owning a second registry.
    super::project::unregister_shared_project(path);
}

fn frame_error(code: &str, message: String) -> FrameError {
    FrameError {
        code: code.to_owned(),
        message,
    }
}

fn session_frame_error(error: or_core::ProjectFileSessionError) -> FrameError {
    frame_error(error.code().as_str(), error.to_string())
}

fn bridge_frame_error(error: ProjectBridgeError) -> FrameError {
    frame_error(&error.code, error.message)
}

impl WebProjectHosting for WebProjectWorkspace {
    fn runtime_snapshot(&self) -> Result<serde_json::Value, FrameError> {
        runtime_setup::runtime_snapshot()
    }

    fn install_speech_runtime(&self) -> Result<serde_json::Value, FrameError> {
        runtime_setup::install_speech_runtime()
    }

    fn add_speech_runtime_files(&self, source: &str) -> Result<serde_json::Value, FrameError> {
        runtime_setup::add_speech_runtime(source)
    }

    fn remove_speech_runtime(&self) -> Result<serde_json::Value, FrameError> {
        runtime_setup::remove_speech_runtime()
    }

    fn performance_report(&self) -> Result<serde_json::Value, FrameError> {
        serde_json::to_value(crate::api::performance::performance_report()).map_err(|error| {
            FrameError {
                code: "WEB_PERFORMANCE_UNREADABLE".to_owned(),
                message: error.to_string(),
            }
        })
    }

    fn encoding_plan(
        &self,
        profile: &str,
        preferred_h264_encoder: Option<&str>,
    ) -> Result<serde_json::Value, FrameError> {
        let plan = crate::api::performance::encoding_plan(
            profile.to_owned(),
            preferred_h264_encoder.map(str::to_owned),
        )
        .map_err(bridge_frame_error)?;
        serde_json::to_value(plan).map_err(|error| FrameError {
            code: "WEB_PERFORMANCE_UNREADABLE".to_owned(),
            message: error.to_string(),
        })
    }

    fn set_graphics_preference(&self, backend: &str) -> Result<serde_json::Value, FrameError> {
        crate::api::performance::set_graphics_preference(backend.to_owned()).map_err(
            |message| FrameError {
                code: "WEB_GRAPHICS_PREFERENCE_REFUSED".to_owned(),
                message,
            },
        )?;
        Ok(serde_json::json!({ "backend": backend }))
    }

    fn ai_models_catalog(&self) -> Result<serde_json::Value, FrameError> {
        Ok(crate::api::ai_models::ai_models_json())
    }

    fn install_ai_model(
        &self,
        model_id: &str,
        source_path: &str,
    ) -> Result<serde_json::Value, FrameError> {
        let result =
            crate::api::ai_models::install_ai_model(model_id.to_owned(), source_path.to_owned());
        if result.ok {
            Ok(crate::api::ai_models::model_action_json(result))
        } else {
            Err(FrameError {
                code: result.code,
                message: result.message,
            })
        }
    }

    fn remove_ai_model(&self, model_id: &str) -> Result<serde_json::Value, FrameError> {
        let result = crate::api::ai_models::remove_ai_model(model_id.to_owned());
        if result.ok {
            Ok(crate::api::ai_models::model_action_json(result))
        } else {
            Err(FrameError {
                code: result.code,
                message: result.message,
            })
        }
    }

    fn download_ai_model(&self, model_id: &str) -> Result<serde_json::Value, FrameError> {
        let result = crate::api::ai_models::download_ai_model(model_id.to_owned());
        if result.ok {
            Ok(crate::api::ai_models::model_action_json(result))
        } else {
            Err(FrameError {
                code: result.code,
                message: result.message,
            })
        }
    }

    fn companion_tools(&self) -> Result<serde_json::Value, FrameError> {
        let tools = crate::api::external_tools::list_external_tools();
        serde_json::to_value(tools)
            .map(|value| serde_json::json!({ "tools": value }))
            .map_err(|error| FrameError {
                code: "WEB_COMPANION_UNREADABLE".to_owned(),
                message: error.to_string(),
            })
    }

    fn check_companion_tool(&self, id: &str) -> Result<serde_json::Value, FrameError> {
        let tool =
            crate::api::external_tools::check_external_tool(id.to_owned()).map_err(|message| {
                FrameError {
                    code: "WEB_COMPANION_UNKNOWN".to_owned(),
                    message,
                }
            })?;
        serde_json::to_value(tool)
            .map(|value| serde_json::json!({ "tool": value }))
            .map_err(|error| FrameError {
                code: "WEB_COMPANION_UNREADABLE".to_owned(),
                message: error.to_string(),
            })
    }

    fn launch_companion_tool(&self, id: &str) -> Result<serde_json::Value, FrameError> {
        let launched =
            crate::api::external_tools::launch_external_tool(id.to_owned()).map_err(|message| {
                FrameError {
                    code: "WEB_COMPANION_LAUNCH_FAILED".to_owned(),
                    message,
                }
            })?;
        serde_json::to_value(launched)
            .map(|value| serde_json::json!({ "launch": value }))
            .map_err(|error| FrameError {
                code: "WEB_COMPANION_UNREADABLE".to_owned(),
                message: error.to_string(),
            })
    }

    fn companion_runs(&self) -> Result<serde_json::Value, FrameError> {
        let runs: Vec<serde_json::Value> = crate::api::external_tools::companion_runs()
            .into_iter()
            .map(companion_run_json)
            .collect();
        Ok(serde_json::json!({ "runs": runs }))
    }

    fn start_companion_job(
        &self,
        request: &serde_json::Value,
    ) -> Result<serde_json::Value, FrameError> {
        let text = |key: &str| {
            request
                .get(key)
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        };
        let Some(id) = text("id") else {
            return Err(FrameError {
                code: "WEB_INVALID_BODY".to_owned(),
                message: "a companion job needs a tool id".to_owned(),
            });
        };
        let run = match text("input_path") {
            Some(input_path) => {
                let artboard = text("artboard");
                let state_machine = text("state_machine");
                let animation = text("animation");
                if artboard.is_some() || state_machine.is_some() || animation.is_some() {
                    crate::api::external_tools::start_companion_job_with_choices(
                        id,
                        input_path,
                        artboard,
                        state_machine,
                        animation,
                    )
                } else {
                    crate::api::external_tools::start_companion_job_with_input(id, input_path)
                }
            }
            None => crate::api::external_tools::start_companion_job(id),
        }
        .map_err(|message| FrameError {
            code: "WEB_COMPANION_JOB_FAILED".to_owned(),
            message,
        })?;
        Ok(serde_json::json!({ "run": companion_run_json(run) }))
    }

    fn stop_companion_job(&self, id: &str) -> Result<serde_json::Value, FrameError> {
        let run =
            crate::api::external_tools::stop_companion_job(id.to_owned()).map_err(|message| {
                FrameError {
                    code: "WEB_COMPANION_JOB_FAILED".to_owned(),
                    message,
                }
            })?;
        Ok(serde_json::json!({ "run": companion_run_json(run) }))
    }

    fn describe_companion_input(
        &self,
        id: &str,
        input_path: &str,
    ) -> Result<serde_json::Value, FrameError> {
        let described = crate::api::external_tools::describe_companion_input(
            id.to_owned(),
            input_path.to_owned(),
        )
        .map_err(|message| FrameError {
            code: "WEB_COMPANION_DESCRIBE_FAILED".to_owned(),
            message,
        })?;
        Ok(serde_json::json!({ "described": described }))
    }

    fn run_companion_setup(&self, id: &str, remove: bool) -> Result<serde_json::Value, FrameError> {
        crate::api::external_tools::run_external_tool_setup(id.to_owned(), remove).map_err(
            |message| FrameError {
                code: "WEB_COMPANION_SETUP_FAILED".to_owned(),
                message,
            },
        )
    }

    fn export_capabilities(&self) -> Result<serde_json::Value, FrameError> {
        serde_json::to_value(crate::api::project::export_capabilities()).map_err(|error| {
            FrameError {
                code: "WEB_EXPORT_CAPABILITIES_UNREADABLE".to_owned(),
                message: error.to_string(),
            }
        })
    }

    fn machine_profile(&self) -> Result<serde_json::Value, FrameError> {
        serde_json::to_value(crate::api::performance::machine_profile()).map_err(|error| {
            FrameError {
                code: "WEB_MACHINE_PROFILE_UNREADABLE".to_owned(),
                message: error.to_string(),
            }
        })
    }

    fn surface(&self) -> Option<WebProjectSurface> {
        self.sync_from_canonical();
        self.drop_closing_borrowed_entries();
        WebProjectWorkspace::surface_for(self, "")
    }

    fn surface_for(&self, project_id: &str) -> Option<WebProjectSurface> {
        self.sync_from_canonical();
        self.drop_closing_borrowed_entries();
        WebProjectWorkspace::surface_for(self, project_id)
    }

    fn activate(&self, project_id: &str) -> Result<(), FrameError> {
        self.sync_from_canonical();
        let result = WebProjectWorkspace::activate(self, project_id);
        if result.is_ok() {
            self.write_canonical();
            or_web::notify_workspace_changed();
        }
        result
    }

    fn create_project(&self, path: &str, name: &str) -> Result<(), FrameError> {
        self.sync_from_canonical();
        let path_buf = std::path::PathBuf::from(path);
        if let Ok(projects) = self.projects.lock()
            && let Some(index) = projects
                .entries
                .iter()
                .position(|entry| entry.path == path_buf)
        {
            let id = projects.entries[index].project_id.clone();
            drop(projects);
            return <Self as WebProjectHosting>::activate(self, &id);
        }
        if let Some(parent) = path_buf.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|error| {
                frame_error(
                    "WEB_PROJECT_FOLDER_UNWRITABLE",
                    format!("the project folder cannot be created: {error}"),
                )
            })?;
        }
        // One authoritative owner per path: never create a second host over a
        // path this process already owns.
        if super::project::shared_project_handle(&path_buf).is_some() {
            return Err(frame_error(
                "PROJECT_ALREADY_OPEN",
                "Another OR window already owns this project. Close it there first, or use that window."
                    .to_owned(),
            ));
        }
        let session = or_core::ProjectFileSession::create_new(&path_buf, name)
            .map_err(session_frame_error)?;
        // A browser-created project also opens its local IPC endpoint. The
        // assistant's MCP server attaches there, so tools edit this live host
        // and not a second file-backed session that would race it.
        let handle = start_host(session, true).map_err(bridge_frame_error)?;
        let surface = handle.web_project_surface();
        let entry = web_project_entry(
            surface,
            path_buf.clone(),
            name.to_owned(),
            Some(handle),
            false,
        );
        self.push_entry(entry)?;
        self.write_canonical();
        record_recent_project(&path_buf, name);
        or_web::notify_workspace_changed();
        Ok(())
    }

    fn open_project(&self, path: &str) -> Result<(), FrameError> {
        self.sync_from_canonical();
        let path_buf = std::path::PathBuf::from(path);
        if let Ok(projects) = self.projects.lock()
            && let Some(index) = projects
                .entries
                .iter()
                .position(|entry| entry.path == path_buf)
        {
            let id = projects.entries[index].project_id.clone();
            drop(projects);
            return <Self as WebProjectHosting>::activate(self, &id);
        }
        let (handle, borrowed) = match super::project::shared_project_handle(&path_buf) {
            Some(handle) => (handle, true),
            None => {
                let session =
                    or_core::ProjectFileSession::open(&path_buf).map_err(session_frame_error)?;
                (
                    start_host(session, true).map_err(bridge_frame_error)?,
                    false,
                )
            }
        };
        let name = path_buf
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Project".to_owned());
        let surface = handle.web_project_surface();
        let entry = web_project_entry(
            surface,
            path_buf.clone(),
            name.clone(),
            Some(handle),
            borrowed,
        );
        let duplicate = self.projects.lock().ok().and_then(|projects| {
            projects
                .entries
                .iter()
                .find(|existing| {
                    existing.project_id == entry.project_id && existing.path != entry.path
                })
                .map(|existing| existing.path.clone())
        });
        if let Some(existing) = duplicate {
            let _ = entry.close_if_owned(true, false);
            return Err(frame_error(
                "WEB_PROJECT_ALREADY_OPEN",
                format!(
                    "This project is already open from {}. Close it before opening this copy.",
                    existing.display()
                ),
            ));
        }
        self.push_entry(entry)?;
        self.write_canonical();
        record_recent_project(&path_buf, &name);
        or_web::notify_workspace_changed();
        Ok(())
    }

    fn save_as(&self, destination: &str) -> Result<(), FrameError> {
        self.sync_from_canonical();
        let destination = std::path::PathBuf::from(destination);
        let projects = self.projects.lock().map_err(|_| {
            frame_error(
                "WEB_STATE_UNAVAILABLE",
                "the project workspace is unavailable".to_owned(),
            )
        })?;
        let Some(entry) = projects.entries.get(projects.active) else {
            return Err(frame_error(
                "WEB_NO_PROJECT",
                "no project is open on the host".to_owned(),
            ));
        };
        if entry.path == destination {
            entry
                .surface
                .host
                .save()
                .map_err(|error| frame_error("WEB_SAVE_FAILED", error.to_string()))?;
            return Ok(());
        }
        entry
            .surface
            .host
            .save()
            .map_err(|error| frame_error("WEB_SAVE_FAILED", error.to_string()))?;
        super::project::copy_project_file(&entry.path, &destination).map_err(bridge_frame_error)
    }

    fn close_project(
        &self,
        discard_unsaved: bool,
        discard_recovery_checkpoint: bool,
    ) -> Result<(), FrameError> {
        self.close_project_id(None, discard_unsaved, discard_recovery_checkpoint)
    }

    fn close_project_id(
        &self,
        project_id: Option<&str>,
        discard_unsaved: bool,
        discard_recovery_checkpoint: bool,
    ) -> Result<(), FrameError> {
        self.sync_from_canonical();
        let result = WebProjectWorkspace::close_project_id(
            self,
            project_id,
            discard_unsaved,
            discard_recovery_checkpoint,
        );
        if result.is_ok() {
            self.write_canonical();
            or_web::notify_workspace_changed();
        }
        result
    }

    fn list_projects(&self) -> Vec<serde_json::Value> {
        self.sync_from_canonical();
        let Ok(projects) = self.projects.lock() else {
            return Vec::new();
        };
        projects
            .entries
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                serde_json::json!({
                    "path": entry.path.to_string_lossy(),
                    "name": entry.name,
                    "project_id": entry.project_id,
                    "project_instance_id": entry.project_instance_id,
                    "active": index == projects.active,
                    "open": true,
                })
            })
            .collect()
    }

    fn assistant_target(&self) -> Option<AssistantTarget> {
        self.sync_from_canonical();
        let projects = self.projects.lock().ok()?;
        let entry = projects.entries.get(projects.active)?;
        Some(AssistantTarget {
            descriptor_path: entry.surface.descriptor_path.clone(),
            project_path: Some(entry.path.clone()),
            project_name: entry.name.clone(),
        })
    }
}

/// The process-wide socket and the workspace behind it.
struct WebSurfaceRuntime {
    server: Option<WebServer>,
    host: String,
    port: u16,
    address: Option<String>,
    workspace: Arc<WebProjectWorkspace>,
}

impl WebSurfaceRuntime {
    fn stopped() -> Self {
        Self {
            server: None,
            host: "127.0.0.1".to_owned(),
            port: 8737,
            address: None,
            workspace: Arc::new(WebProjectWorkspace::new()),
        }
    }

    fn state(&self) -> WebSurfaceState {
        let connections = self
            .server
            .as_ref()
            .map_or(0, |server| server.status().connections);
        match self.server.as_ref() {
            Some(server) => WebSurfaceState {
                running: server.status().running,
                address: self.address.clone(),
                host: self.host.clone(),
                port: self.port,
                connections,
            },
            None => WebSurfaceState {
                running: false,
                address: None,
                host: self.host.clone(),
                port: self.port,
                connections: 0,
            },
        }
    }

    fn start(&mut self, host: String, port: u16) -> Result<WebSurfaceState, ProjectBridgeError> {
        if self.server.is_some() {
            return Ok(self.state());
        }
        let projects: Arc<dyn WebProjectHosting> = self.workspace.clone();
        // The embedded surface sits behind the host's relay (Turtle Shell on
        // 10.8.0.1:8737). Unless the operator names an interface through
        // OR_WEB_BIND, bind loopback only so the two never fight over the VPN
        // address; an explicit host (for example from the Settings field) is
        // still honoured.
        let requested_host = host.trim();
        let effective_host =
            if requested_host.is_empty() || requested_host.eq_ignore_ascii_case("auto") {
                std::env::var("OR_WEB_BIND")
                    .ok()
                    .map(|value| value.trim().to_owned())
                    .filter(|value| !value.is_empty())
                    .unwrap_or_else(|| "127.0.0.1".to_owned())
            } else {
                requested_host.to_owned()
            };
        let server = WebServer::start_with_projects(
            projects,
            &WebServerConfig {
                host: effective_host.clone(),
                port,
                bundle: web_bundle_root(),
            },
        )
        .map_err(|error| match error {
            WebServerError::InvalidAddress(address) => {
                web_error("WEB_INVALID_ADDRESS", &format!("{address} cannot be bound"))
            }
            WebServerError::Bind(failure) => web_error("WEB_BIND_FAILED", &failure.to_string()),
        })?;
        let bound = server.address().port();
        let address = reachable_address(&host, bound);
        self.server = Some(server);
        self.host = effective_host;
        self.port = bound;
        self.address = Some(address);
        Ok(self.state())
    }

    fn stop(&mut self) {
        if let Some(mut server) = self.server.take() {
            server.stop();
        }
        self.address = None;
    }
}

fn lock_web_surface()
-> Result<std::sync::MutexGuard<'static, WebSurfaceRuntime>, ProjectBridgeError> {
    static RUNTIME: std::sync::OnceLock<std::sync::Mutex<WebSurfaceRuntime>> =
        std::sync::OnceLock::new();
    RUNTIME
        .get_or_init(|| std::sync::Mutex::new(WebSurfaceRuntime::stopped()))
        .lock()
        .map_err(|_| web_error("WEB_STATE_UNAVAILABLE", "the web surface is not reachable"))
}

fn web_error(code: &str, message: &str) -> ProjectBridgeError {
    ProjectBridgeError {
        code: code.to_owned(),
        message: message.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        FrameEncodeCache, FrameEncodeKey, FrameEncoding, encode_pcm_wav, export_job_value,
        preset_dimensions, reachable_address, scale_bgra_premultiplied_to_rgb,
        scale_premultiplied_to_rgb, scaled_content_hash, unpremultiply,
    };
    use or_core::{MediaSourceRef, ProjectDocument, RationalTime, TimeRange};
    use or_media::{SnapshotQueue, SoftwareMediaDecoder};
    use or_runtime::{BudgetLimits, CancellationToken, RenderSnapshot, RuntimeBudgets};
    use or_web::PreviewPreset;
    use or_web::WebProjectActions;
    use std::sync::Arc;

    /// The remote export progress carries the measured frames-per-second rate
    /// beside the frame counts, and omits it while no rate has been measured.
    #[test]
    fn the_remote_export_job_payload_carries_the_measured_rate() {
        let view = |fps: Option<f32>| crate::api::views::ProjectExportJobView {
            succeeded: true,
            error_code: String::new(),
            message: "Export status.".to_owned(),
            job_id: "job-1".to_owned(),
            state: "running".to_owned(),
            progress_completed: Some(42),
            progress_total: Some(300),
            progress_fps: fps,
            detail: None,
            failure_message: None,
        };
        let running = export_job_value(view(Some(42.5)));
        assert_eq!(running["job"]["progress"]["completed"], 42);
        assert_eq!(running["job"]["progress"]["total"], 300);
        assert_eq!(running["job"]["progress"]["fps"], 42.5);

        let preparing = export_job_value(view(None));
        assert!(preparing["job"]["progress"]["fps"].is_null());
    }

    #[test]
    fn preview_wav_and_webm_opus_tiers_decode_to_clean_audible_one_second_audio() {
        let frames = 48_000usize;
        let mut samples = Vec::with_capacity(frames * 2);
        for index in 0..frames {
            let value = (std::f32::consts::TAU * 440.0 * index as f32 / 48_000.0).sin() * 0.25;
            samples.push(value);
            samples.push(value);
        }
        let wav = encode_pcm_wav(&samples, 48_000, 2);
        let tiers = [
            ("tone-low.webm", or_web::PreviewAudioQuality::Low.encoding()),
            (
                "tone-saver.webm",
                or_web::PreviewAudioQuality::Saver.encoding(),
            ),
            (
                "tone-standard.webm",
                or_web::PreviewAudioQuality::Standard.encoding(),
            ),
        ];
        let scratch = or_scratch::Scratch::new("preview-audio-signal");
        let mut files = vec![("tone.wav", wav)];
        for (name, encoding) in tiers {
            let bytes = or_media::encode_ogg_opus_with_options(
                &samples,
                48_000,
                or_media::PreviewOpusOptions {
                    bitrate_bps: encoding.bitrate_bps(),
                    channels: encoding.channels,
                    sample_rate: encoding.sample_rate,
                },
            )
            .expect("Opus encodes");
            files.push((name, bytes));
        }
        for (name, bytes) in files {
            let path = scratch.join(name);
            std::fs::write(&path, &bytes).expect("fixture writes");
            let source = MediaSourceRef::from_file_path(&path).expect("local file uri");
            let budgets = RuntimeBudgets::new(
                BudgetLimits::new(64, 32 * 1024 * 1024).unwrap(),
                BudgetLimits::new(64, 32 * 1024 * 1024).unwrap(),
                BudgetLimits::new(64, 32 * 1024 * 1024).unwrap(),
            );
            let decoder = SoftwareMediaDecoder::new(&source, budgets).expect("decoder opens");
            let project = ProjectDocument::new("preview audio signal");
            let snapshot = RenderSnapshot::from_project(
                &project,
                TimeRange::new(
                    RationalTime::new(0, 1).unwrap(),
                    RationalTime::new(1, 1).unwrap(),
                )
                .unwrap(),
            );
            let queue = SnapshotQueue::new(snapshot, 64).unwrap();
            decoder
                .decode_audio(snapshot, &queue, &CancellationToken::new())
                .expect("audio decodes");
            let mut decoded = Vec::new();
            while let Some(item) = queue.try_pop_current().unwrap() {
                decoded.extend_from_slice(item.into_value().samples());
            }
            let sample_frames = decoded.len() / 2;
            assert!(
                (44_000..=52_000).contains(&sample_frames),
                "{name}: expected about one second of stereo frames, got {sample_frames}"
            );
            let rms = (decoded.iter().map(|s| s * s).sum::<f32>() / decoded.len() as f32).sqrt();
            assert!(
                rms > 0.08,
                "{name}: 440 Hz tone must stay audible, RMS was {rms:.4}"
            );
            let peak = decoded.iter().fold(0.0_f32, |max, s| max.max(s.abs()));
            assert!(peak > 0.15 && peak < 0.45, "{name}: clean peak {peak:.3}");
            let max_jump = decoded
                .windows(2)
                .map(|pair| (pair[1] - pair[0]).abs())
                .fold(0.0_f32, f32::max);
            assert!(
                max_jump < 0.2,
                "{name}: unexpected click/discontinuity jump {max_jump:.3}"
            );
            let zero_run = decoded
                .iter()
                .fold((0usize, 0usize), |(run, max), sample| {
                    if *sample == 0.0 {
                        (run + 1, max.max(run + 1))
                    } else {
                        (0, max)
                    }
                })
                .1;
            assert!(
                zero_run < 512,
                "{name}: {zero_run} consecutive zero samples means broken audio"
            );
        }
    }

    /// Times the backend-only web encode stages on a dense 1080p frame.
    #[test]
    #[ignore = "microbenchmark; run with --ignored --nocapture"]
    fn web_frame_scale_and_jpeg_cost() {
        let (width, height) = (1920u32, 1080u32);
        let mut bgra = vec![0u8; width as usize * height as usize * 4];
        for y in 0..height {
            for x in 0..width {
                let i = (y as usize * width as usize + x as usize) * 4;
                let ripple = ((x * 13 + y * 7) % 251) as u8;
                bgra[i] = (x as u8).wrapping_add(y as u8);
                bgra[i + 1] = ripple;
                bgra[i + 2] = 255 - (x as u8);
                bgra[i + 3] = 255;
            }
        }
        for preset in [
            PreviewPreset::P144,
            PreviewPreset::P360,
            PreviewPreset::P720,
            PreviewPreset::P1080,
        ] {
            let (tw, th) = preset_dimensions(width, height, preset);
            let mut samples = Vec::new();
            let mut sizes = Vec::new();
            for round in 0..12u32 {
                let scale_start = std::time::Instant::now();
                let rgb = scale_bgra_premultiplied_to_rgb(&bgra, width, height, tw, th);
                let scale_ms = scale_start.elapsed().as_secs_f64() * 1000.0;
                let t0 = std::time::Instant::now();
                let _hash = scaled_content_hash(&rgb);
                let hash_ms = t0.elapsed().as_secs_f64() * 1000.0;
                let t1 = std::time::Instant::now();
                let encoded = or_render::encode_jpeg(tw, th, &rgb, preset.jpeg_quality())
                    .expect("jpeg encodes");
                let encode_ms = t1.elapsed().as_secs_f64() * 1000.0;
                if round >= 2 {
                    samples.push((scale_ms, hash_ms, encode_ms));
                    sizes.push(encoded.len());
                }
            }
            let median = |index: usize| {
                let mut values: Vec<f64> = samples.iter().map(|s| [s.0, s.1, s.2][index]).collect();
                values.sort_by(|a, b| a.partial_cmp(b).unwrap());
                values[values.len() / 2]
            };
            println!(
                "WEB_ENCODE preset={} size={}x{} scale_p50_ms={:.2} hash_p50_ms={:.3} jpeg_p50_ms={:.2} bytes_mean={}",
                preset.as_str(),
                tw,
                th,
                median(0),
                median(1),
                median(2),
                sizes.iter().sum::<usize>() / sizes.len().max(1)
            );
        }
    }

    #[test]
    fn a_specific_host_is_reported_verbatim() {
        assert_eq!(reachable_address("127.0.0.1", 8737), "127.0.0.1:8737");
    }

    #[test]
    fn a_wildcard_bind_reports_an_address_a_peer_can_open() {
        let address = reachable_address("0.0.0.0", 8737);
        assert!(address.ends_with(":8737"), "{address}");
        assert!(!address.starts_with("0.0.0.0"), "{address}");
    }

    #[test]
    fn presets_preserve_aspect_and_never_upscale() {
        assert_eq!(
            preset_dimensions(1920, 1080, PreviewPreset::P144),
            (256, 144)
        );
        assert_eq!(
            preset_dimensions(1920, 1080, PreviewPreset::P360),
            (640, 360)
        );
        assert_eq!(
            preset_dimensions(1920, 1080, PreviewPreset::P720),
            (1280, 720)
        );
        assert_eq!(
            preset_dimensions(1920, 1080, PreviewPreset::P1080),
            (1920, 1080)
        );
        assert_eq!(
            preset_dimensions(1080, 1920, PreviewPreset::P720),
            (720, 1280)
        );
        assert_eq!(
            preset_dimensions(640, 360, PreviewPreset::P1080),
            (640, 360)
        );
    }

    #[test]
    fn rgb_scaling_boxes_premultiplied_bgra_to_rgb() {
        // Two pixels: (R=100,G=50,B=25) and (R=20,G=10,B=0), alpha 255.
        let bgra = [
            25, 50, 100, 255, 0, 10, 20, 255, 25, 50, 100, 255, 0, 10, 20, 255,
        ];
        let rgb = scale_bgra_premultiplied_to_rgb(&bgra, 2, 2, 1, 1);
        assert_eq!(rgb, vec![60, 30, 12]);
        let passthrough = scale_bgra_premultiplied_to_rgb(&bgra, 2, 2, 2, 2);
        assert_eq!(
            passthrough,
            vec![100, 50, 25, 20, 10, 0, 100, 50, 25, 20, 10, 0]
        );
    }

    #[test]
    fn rgba_mailbox_pixels_scale_without_swapping_red_and_blue() {
        // The same colours in RGBA order: (R,G,B,A) for two pixels.
        let rgba = [
            100, 50, 25, 255, 20, 10, 0, 255, 100, 50, 25, 255, 20, 10, 0, 255,
        ];
        assert_eq!(
            scale_premultiplied_to_rgb(&rgba, 2, 2, 1, 1, true),
            vec![60, 30, 12]
        );
        assert_eq!(
            scale_premultiplied_to_rgb(&rgba, 2, 2, 2, 2, true),
            vec![100, 50, 25, 20, 10, 0, 100, 50, 25, 20, 10, 0]
        );
    }

    #[test]
    fn the_encode_cache_reuses_a_frame_and_evicts_old_ones() {
        let mut cache = FrameEncodeCache::default();
        let key = FrameEncodeKey::Playing {
            revision: 1,
            generation: 2,
            frame_sequence: 3,
            encoding: FrameEncoding::Preset(PreviewPreset::P720),
            render_width: 1280,
            render_height: 720,
        };
        cache.put(key, Arc::new(vec![9, 9]), "image/jpeg", 1280, 720);
        let (bytes, content_type, width, height) = cache.get(&key).expect("cached");
        assert_eq!(&*bytes, &vec![9, 9]);
        assert_eq!(content_type, "image/jpeg");
        assert_eq!((width, height), (1280, 720));
        for sequence in 4..20u64 {
            cache.put(
                FrameEncodeKey::Playing {
                    revision: 1,
                    generation: 2,
                    frame_sequence: sequence,
                    encoding: FrameEncoding::Preset(PreviewPreset::P720),
                    render_width: 1280,
                    render_height: 720,
                },
                Arc::new(vec![1]),
                "image/jpeg",
                1280,
                720,
            );
        }
        assert!(cache.entries.len() <= FrameEncodeCache::CAPACITY);
        assert!(cache.get(&key).is_none(), "the oldest frame was evicted");
    }

    #[test]
    fn content_cache_reuses_equal_pixels_and_misses_a_change() {
        let mut cache = FrameEncodeCache::default();
        let encoding = FrameEncoding::Preset(PreviewPreset::P720);
        let bytes = Arc::new(vec![1, 2, 3]);
        let hash = scaled_content_hash(&[1, 2, 3, 4]);
        cache.put_content(encoding, 1280, 720, hash, Arc::clone(&bytes), "image/jpeg");
        let (got, content_type) = cache
            .get_content(encoding, 1280, 720, hash)
            .expect("same content hits");
        assert_eq!(&*got, &vec![1, 2, 3]);
        assert_eq!(content_type, "image/jpeg");
        assert!(cache.get_content(encoding, 1280, 720, hash ^ 1).is_none());
        assert!(
            cache
                .get_content(FrameEncoding::Preset(PreviewPreset::P360), 1280, 720, hash,)
                .is_none()
        );
        assert_ne!(
            scaled_content_hash(&[1, 2, 3, 4]),
            scaled_content_hash(&[1, 2, 3, 5])
        );
    }

    #[test]
    fn premultiplied_colour_comes_back_to_full_range() {
        assert_eq!(unpremultiply(128, 64, 32, 255), (128, 64, 32));
        assert_eq!(unpremultiply(0, 0, 0, 0), (0, 0, 0));
        // 128 premultiplied by half alpha is 64; doubling it is back to 128.
        assert_eq!(unpremultiply(64, 32, 16, 128), (128, 64, 32));
    }

    /// The folder import the browser reaches (`POST /api/media/folder`) must
    /// not offer host metadata files, and a case-insensitive host must refuse
    /// a pair that collides when letter case is folded.
    #[test]
    fn the_web_folder_listing_skips_host_metadata() {
        let scratch = or_scratch::Scratch::new("web-folder-listing");
        let folder = scratch.path().join("media-folder");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("Clip.mp4"), b"x").unwrap();
        std::fs::write(folder.join("Thumbs.db"), b"x").unwrap();
        std::fs::write(folder.join(".DS_Store"), b"x").unwrap();
        std::fs::write(folder.join("._Clip.mp4"), b"x").unwrap();

        // `create_project` installs the active platform (the same seam the
        // packaged app uses), so `is_host_metadata_name` answers from the
        // target adapter below.
        let project_path = scratch.path().join("list-folder.orproj");
        let handle = super::super::project::create_project(
            project_path.to_string_lossy().into_owned(),
            "Folder listing".to_owned(),
        )
        .expect("a new project");
        let actions = super::SurfaceProjectActions { host: handle };
        let listed = actions
            .list_folder_paths(&folder.to_string_lossy())
            .expect("the folder lists");
        let paths: Vec<&str> = listed["paths"]
            .as_array()
            .expect("a paths array")
            .iter()
            .filter_map(|value| value.as_str())
            .collect();
        assert!(
            paths.iter().any(|path| path.ends_with("Clip.mp4")),
            "the real media file is listed: {paths:?}"
        );
        for noise in ["Thumbs.db", ".DS_Store", "._Clip.mp4"] {
            assert!(
                !paths.iter().any(|path| path.ends_with(noise)),
                "host metadata {noise} must not be listed: {paths:?}"
            );
        }
    }
}
