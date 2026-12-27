#[cfg(target_os = "android")]
mod android_audio_context;
#[cfg(any(target_os = "android", all(test, unix)))]
mod android_media_io;
pub mod api;
mod frb_generated;
pub mod platform;
mod preview;

/// The export and motion handlers a host attaches.
///
/// Public because a headless host (`or session serve`) must offer what the app
/// offers: an agent over IPC that can edit a project but cannot export it has half
/// a tool. The runtime's engine stays private — a caller receives the two traits.
pub use preview::host_handlers;

/// The host's managed model folder (shared with speech and matting models).
pub fn model_store_directory() -> Option<std::path::PathBuf> {
    transcription::model_store_root()
}

/// The asset catalogue's renderer, reachable without going through Dart.
///
/// `or assets render` and `or assets verify` have to produce the same bytes the
/// app's library inserts, so they call the same function rather than a second
/// synthesiser. Exported flat so a headless caller does not have to know how the
/// API module is organised.
pub use api::asset_library::{
    AssetBytesView, render_asset_bytes, search_asset_library as search_asset_catalogue,
};
/// The person's own asset library, exported flat for the same reason.
pub use api::user_asset::{
    UserAssetLicenceInput, UserAssetResult, UserAssetView, add_user_asset, add_user_asset_bytes,
    delete_user_asset, user_asset_bytes, user_asset_credits, user_asset_entry, user_asset_library,
    user_asset_library_root,
};

mod transcription;
mod viewer_texture;

/// Writes a panic trace where a packaged launch can be diagnosed after the
/// process is gone. Installed once from the first startup bridge call.
pub(crate) fn install_panic_logger() {
    use std::io::Write as _;
    use std::sync::Once;
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let thread = std::thread::current();
            let name = thread.name().unwrap_or("unnamed");
            let backtrace = std::backtrace::Backtrace::force_capture();
            let line = format!("Rust panic on thread {name}: {info}\n{backtrace}\n");
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(std::env::temp_dir().join("opencut-reinforced-errors.log"))
            {
                let _ = file.write_all(line.as_bytes());
                let _ = file.flush();
            }
            previous(info);
        }));
    });
}
