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

/// The asset catalogue's renderer, reachable without going through Dart.
///
/// `or assets render` and `or assets verify` have to produce the same bytes the
/// app's library inserts, so they call the same function rather than a second
/// synthesiser. Exported flat so a headless caller does not have to know how the
/// API module is organised.
pub use api::asset_library::{
    AssetBytesView, render_asset_bytes, search_asset_library as search_asset_catalogue,
};

mod transcription;
mod viewer_texture;
