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
use std::sync::Arc;

use flutter_rust_bridge::frb;
use or_core::{ApplicationRequest, ApplicationResponse, CommandEnvelope};
use or_core::{RationalRate, RationalTime};
use or_web::{
    FrameError, FrameRequest, MediaArtifact, MediaArtifactHandler, MediaArtifactOutcome,
    MediaImportHandler, MediaImportOutcome, PreviewFrameHandler, PreviewTrackingHandler,
    PreviewTransitionHandler, TransportAction, WebServer, WebServerConfig, WebServerError,
};

use super::project::{ProjectBridgeError, ProjectHostHandle, prepare_import_source};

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
    service: Option<Arc<or_core::MediaArtifactService>>,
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
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) address: Option<String>,
}

impl WebSurfaceSlot {
    /// The surface as it stands before anything has been started.
    pub(crate) fn stopped() -> Self {
        Self {
            server: None,
            // The product default: the feature exists to be opened from the machine
            // next to this one, and loopback would make it look broken on exactly
            // the network it is for.
            host: "0.0.0.0".to_owned(),
            port: 8737,
            address: None,
        }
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
    if host != "0.0.0.0" && host != "::" {
        return format!("{host}:{port}");
    }
    // A UDP "connect" to a documentation-range address sends nothing; it only makes
    // the kernel choose the interface it would route by.
    let chosen = std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|socket| {
            socket.connect("192.0.2.1:9")?;
            socket.local_addr()
        })
        .map(|address| address.ip().to_string())
        .unwrap_or_else(|_| "127.0.0.1".to_owned());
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
}

/// The window's importer, reached from an HTTP route.
///
/// The page cannot open a host folder and does not speak the application
/// contract, but an import must still be the window's import: the same probe, the
/// same catalogue asset handling, the same revision-checked `media.add`. This
/// handler is the whole of the web-side adapter — it holds no media state and
/// adds no pipeline, and every failure it reports is the host's own code and
/// sentence.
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
            .join("imports");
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
        // A page polls this route instead of holding the window's render texture, so
        // the poll is also the clock that drives playback. Without it, `play` moved the
        // transport's flag and nothing rendered: measured 2026-12-13, the playhead sat
        // on the seek position while the page kept asking where it was. The tick is a
        // no-op when the transport is stopped.
        let _ = self.runtime.tick(&borrowed);
        let snapshot = self.runtime.status(&borrowed).ok()?;
        let playback = snapshot.playback;
        Some(or_web::PreviewStateSnapshot {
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
        let borrowed = self.session.borrowed_host();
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

    fn frame_png(&self, request: FrameRequest) -> Result<Vec<u8>, FrameError> {
        let numerator = request.numerator;
        let denominator = u32::try_from(request.denominator).map_err(|_| FrameError {
            code: "WEB_INVALID_TIME".to_owned(),
            message: "the denominator must be a positive 32-bit value".to_owned(),
        })?;
        let time = RationalTime::new(numerator, denominator).map_err(|error| FrameError {
            code: "WEB_INVALID_TIME".to_owned(),
            message: error.to_string(),
        })?;
        // A borrowed host is the same session, not a second one: the render sees the
        // project the desktop window is editing, at the revision it is editing.
        let borrowed = self.session.borrowed_host();
        // Running playback is a live picture: seeking it to the time this request named
        // would stop the transport and freeze the page at the first still. The latest
        // published frame is what the window's texture shows too.
        let playing = self
            .runtime
            .status(&borrowed)
            .map(|snapshot| snapshot.playback.playing)
            .unwrap_or(false);
        if !playing {
            self.runtime
                .seek(&borrowed, time)
                .map_err(|error| FrameError {
                    code: error.code,
                    message: error.message,
                })?;
        }
        let lease = crate::viewer_texture::acquire_latest().ok_or_else(|| FrameError {
            code: "WEB_PREVIEW_NOT_READY".to_owned(),
            message: "the runtime has not published a frame at that position".to_owned(),
        })?;
        let descriptor = lease.descriptor();
        let scaled = scale_rgba(
            lease.pixels(),
            descriptor.width(),
            descriptor.height(),
            request.max_width,
        );
        or_render::motion::encode_png(scaled.width, scaled.height, &scaled.pixels).map_err(
            |error| FrameError {
                code: error.code().to_owned(),
                message: "the frame could not be encoded as a PNG".to_owned(),
            },
        )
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
fn scale_rgba(pixels: &[u8], width: u32, height: u32, max_width: u32) -> ScaledFrame {
    let target_width = width.min(max_width).max(1);
    let target_height = if target_width == width {
        height
    } else {
        ((u64::from(height) * u64::from(target_width)) / u64::from(width.max(1))).max(1) as u32
    };
    let mut out = Vec::with_capacity(target_width as usize * target_height as usize * 4);
    for y in 0..target_height {
        let source_y = (u64::from(y) * u64::from(height)) / u64::from(target_height);
        for x in 0..target_width {
            let source_x = (u64::from(x) * u64::from(width)) / u64::from(target_width);
            let index = ((source_y * u64::from(width) + source_x) * 4) as usize;
            let (blue, green, red, alpha) = (
                pixels[index],
                pixels[index + 1],
                pixels[index + 2],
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
/// build, so a half-staged folder falls back to the embedded page rather than
/// serving a blank one.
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
        let mut slot = self
            .web_surface
            .lock()
            .map_err(|_| web_error("WEB_STATE_UNAVAILABLE", "the web surface is not reachable"))?;
        if slot.server.is_some() {
            // The slot is already held; reading the state needs the same lock the
            // caller is holding, so answer from the slot rather than re-entering.
            return Ok(WebSurfaceState {
                running: true,
                address: slot.address.clone(),
                host: slot.host.clone(),
                port: slot.port,
                connections: slot
                    .server
                    .as_ref()
                    .map_or(0, |server| server.status().connections),
            });
        }
        let relay = Arc::new(HostFrameRelay {
            runtime: Arc::clone(&self.preview_runtime),
            session: self.host.shared_handle(),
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
        let server = WebServer::start_with_every_surface(
            self.host.shared_handle(),
            &WebServerConfig {
                host: host.clone(),
                port,
                bundle: web_bundle_root(),
            },
            Some(relay as Arc<dyn PreviewFrameHandler>),
            Some(imports as Arc<dyn MediaImportHandler>),
            Some(artifacts as Arc<dyn MediaArtifactHandler>),
            Some(transitions as Arc<dyn PreviewTransitionHandler>),
            Some(tracking as Arc<dyn PreviewTrackingHandler>),
        )
        .map_err(|error| match error {
            WebServerError::InvalidAddress(address) => {
                web_error("WEB_INVALID_ADDRESS", &format!("{address} cannot be bound"))
            }
            WebServerError::Bind(failure) => web_error("WEB_BIND_FAILED", &failure.to_string()),
        })?;
        let bound = server.address().port();
        let address = reachable_address(&host, bound);
        slot.server = Some(server);
        slot.host = host.clone();
        slot.port = bound;
        slot.address = Some(address.clone());
        Ok(WebSurfaceState {
            running: true,
            address: Some(address),
            host,
            port: bound,
            connections: 0,
        })
    }

    /// Stops the listener and forgets the advertised address.
    pub fn stop_web_surface(&self) -> Result<WebSurfaceState, ProjectBridgeError> {
        let mut slot = self
            .web_surface
            .lock()
            .map_err(|_| web_error("WEB_STATE_UNAVAILABLE", "the web surface is not reachable"))?;
        if let Some(mut server) = slot.server.take() {
            server.stop();
        }
        slot.address = None;
        Ok(WebSurfaceState {
            running: false,
            address: None,
            host: slot.host.clone(),
            port: slot.port,
            connections: 0,
        })
    }

    /// What the Settings row should currently say.
    pub fn web_surface_state(&self) -> Result<WebSurfaceState, ProjectBridgeError> {
        let slot = self
            .web_surface
            .lock()
            .map_err(|_| web_error("WEB_STATE_UNAVAILABLE", "the web surface is not reachable"))?;
        Ok(match slot.server.as_ref() {
            Some(server) => {
                let status = server.status();
                WebSurfaceState {
                    running: status.running,
                    address: slot.address.clone(),
                    host: slot.host.clone(),
                    port: slot.port,
                    connections: status.connections,
                }
            }
            None => WebSurfaceState {
                running: false,
                address: None,
                host: slot.host.clone(),
                port: slot.port,
                connections: 0,
            },
        })
    }
}

fn web_error(code: &str, message: &str) -> ProjectBridgeError {
    ProjectBridgeError {
        code: code.to_owned(),
        message: message.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::{reachable_address, unpremultiply};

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
    fn premultiplied_colour_comes_back_to_full_range() {
        assert_eq!(unpremultiply(128, 64, 32, 255), (128, 64, 32));
        assert_eq!(unpremultiply(0, 0, 0, 0), (0, 0, 0));
        // 128 premultiplied by half alpha is 64; doubling it is back to 128.
        assert_eq!(unpremultiply(64, 32, 16, 128), (128, 64, 32));
    }
}
