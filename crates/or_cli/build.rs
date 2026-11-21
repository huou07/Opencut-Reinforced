//! Teaches the `or` binary where its FFmpeg lives, so it can start on its own.
//!
//! The CLI used to link no media library at all. Since the headless host attaches the
//! app's own export runtime, `or` links FFmpeg the way the app does, and a macOS binary
//! with an `@rpath/libavutil.60.dylib` dependency and NO `LC_RPATH` cannot start:
//!
//! ```text
//! dyld[7040]: Library not loaded: @rpath/libavutil.60.dylib
//!   Reason: no LC_RPATH's found
//! ```
//!
//! Requiring `DYLD_LIBRARY_PATH` for every invocation is not a fix — the environment
//! becomes part of the program, and a person who runs `or` from a shell that never
//! exported it gets a binary that appears broken. The rpath is baked into this binary
//! only, from the same `FFMPEG_DIR` the build already uses, and the packaging scripts
//! relocate it with `install_name_tool` exactly as they do for the app.
fn main() {
    println!("cargo:rerun-if-env-changed=FFMPEG_DIR");
    let Ok(prefix) = std::env::var("FFMPEG_DIR") else {
        // No FFmpeg configured: nothing to point at. The build still works, and a
        // machine that needs the libraries sets the variable the same way it always
        // did.
        return;
    };
    if prefix.trim().is_empty() {
        return;
    }
    let lib = std::path::Path::new(&prefix).join("lib");
    if !lib.is_dir() {
        return;
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        // `@loader_path` would be wrong (the libraries do not travel beside the debug
        // binary); the absolute prefix is what the local build tree actually is, and
        // the packager rewrites it.
        println!("cargo:rustc-link-arg=-Wl,-rpath,{}", lib.display());
    }
}
