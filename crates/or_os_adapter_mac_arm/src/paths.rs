//! macOS Apple Silicon base-directory resolution.
//!
//! One data root for every surface: `~/Library/Application Support/<bundle id>`
//! (`io.github.huou07.orApp`), which is the same folder `path_provider`'s
//! `getApplicationSupportDirectory()` answers to the Flutter shell. The legacy
//! `~/Library/Application Support/Opencut Reinforced` folder is the source of a
//! one-time, copy-only migration in `migrate.rs` and is never deleted.
//!
//! The cache root is `~/Library/Caches/Opencut-Reinforced`, kept apart from the
//! build cache `~/Library/Caches/OpencutReinforced` (FFmpeg source prefix) so a
//! user can clear app caches without touching a checkout's build inputs.
//!
//! `OR_DATA_ROOT` / `OR_CACHE_ROOT` override both roots so a test (or a bundle
//! with a `.local` id) is isolated from the user's real data. No `XDG_*`
//! variable is read on macOS: a desktop launcher never sets them, and honouring
//! them would recreate the second-root split this adapter exists to remove.

use or_platform::AppPaths;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The bundle identifier the app ships with and that owns every macOS folder.
pub const BUNDLE_ID: &str = "io.github.huou07.orApp";
/// The cache folder name (hyphenated; never the FFmpeg build cache name).
pub const CACHE_FOLDER_NAME: &str = "Opencut-Reinforced";
/// The legacy data-folder name older builds wrote to.
pub const LEGACY_DATA_FOLDER_NAME: &str = "Opencut Reinforced";

fn non_empty_abs(env: &impl Fn(&str) -> Option<OsString>, key: &str) -> Option<PathBuf> {
    env(key)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

/// Resolve the macOS base paths.
///
/// `home` is read from `HOME`; a test passes a fake env. Overrides must be
/// absolute so a relative value cannot depend on the process working directory.
pub(crate) fn resolve(env: impl Fn(&str) -> Option<OsString>) -> AppPaths {
    let home = non_empty_abs(&env, "HOME");
    let data_home = non_empty_abs(&env, "OR_DATA_ROOT").or_else(|| {
        home.as_ref()
            .map(|home| home.join("Library/Application Support"))
    });
    let cache_home = non_empty_abs(&env, "OR_CACHE_ROOT")
        .or_else(|| home.as_ref().map(|home| home.join("Library/Caches")));
    // macOS's per-user temp directory is `/var/folders/.../T` and short enough
    // for a Unix socket address; `/tmp` is the portable fallback.
    let runtime_dir = non_empty_abs(&env, "TMPDIR")
        .filter(|path| is_directory(path))
        .or_else(|| Some(PathBuf::from("/tmp")));
    AppPaths {
        home,
        config_home: data_home.clone(),
        data_home,
        cache_home,
        runtime_dir: runtime_dir.clone(),
        runtime_temp_dir: runtime_dir,
    }
}

fn is_directory(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|metadata| metadata.is_dir())
}

/// The app-owned data folder name for this process.
///
/// With `OR_DATA_ROOT` set the folder is used as-is (the operator named the
/// root, not the parent); otherwise `data_home/<bundle id>`.
pub(crate) fn app_data_root_from(paths: &AppPaths, custom_data_root: bool) -> Option<PathBuf> {
    if custom_data_root {
        return paths.data_home.clone();
    }
    paths.data_home.as_ref().map(|root| root.join(BUNDLE_ID))
}

/// The app-owned cache folder name.
pub(crate) fn app_cache_root_from(paths: &AppPaths, custom_cache_root: bool) -> Option<PathBuf> {
    if custom_cache_root {
        return paths.cache_home.clone();
    }
    paths
        .cache_home
        .as_ref()
        .map(|root| root.join(CACHE_FOLDER_NAME))
}
