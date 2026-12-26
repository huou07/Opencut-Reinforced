//! Linux XDG base-directory resolution (baseline-compatible fallbacks).

use or_platform::AppPaths;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

fn non_empty(env: &impl Fn(&str) -> Option<OsString>, key: &str) -> Option<PathBuf> {
    env(key)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Resolve base XDG directories. `runtime_dir` keeps the existing portable
/// fallback (`/tmp`) when `XDG_RUNTIME_DIR` is absent or not absolute.
pub(crate) fn resolve(env: impl Fn(&str) -> Option<OsString>) -> AppPaths {
    let home = non_empty(&env, "HOME");
    let cache_home =
        non_empty(&env, "XDG_CACHE_HOME").or_else(|| home.as_ref().map(|home| home.join(".cache")));
    let config_home = non_empty(&env, "XDG_CONFIG_HOME")
        .or_else(|| home.as_ref().map(|home| home.join(".config")));
    let data_home = non_empty(&env, "XDG_DATA_HOME")
        .or_else(|| home.as_ref().map(|home| home.join(".local/share")));
    let runtime_dir = non_empty(&env, "XDG_RUNTIME_DIR")
        .filter(|path| path.is_absolute())
        .or_else(|| Some(PathBuf::from("/tmp")));
    AppPaths {
        home,
        cache_home,
        config_home,
        data_home,
        runtime_dir,
        runtime_temp_dir: Some(PathBuf::from("/tmp")),
    }
}

/// Existing IPC baseline uses `/tmp/or-ipc-*` on Linux; this helper documents
/// the base directory without changing that allowlisted path yet.
#[allow(dead_code)]
pub(crate) fn baseline_runtime_dir() -> &'static Path {
    Path::new("/tmp")
}
