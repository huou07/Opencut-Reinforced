#[cfg(target_os = "android")]
mod android_audio_context;
#[cfg(any(target_os = "android", all(test, unix)))]
mod android_media_io;
pub mod api;
mod frb_generated;
mod preview;

/// The export and motion handlers a host attaches.
///
/// Public because a headless host (`or session serve`) must offer what the app
/// offers: an agent over IPC that can edit a project but cannot export it has half
/// a tool. The runtime's engine stays private — a caller receives the two traits.
pub use preview::host_handlers;

mod transcription;
mod viewer_texture;
