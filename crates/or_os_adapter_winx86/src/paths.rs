//! Windows base-directory resolution.
//!
//! One data root for every surface: `%LOCALAPPDATA%\io.github.huou07.orApp`.
//! It is the app's single data + application-support folder: the assistant
//! workspace, editor settings, TTS engines, Models and the speech runtime live
//! here, matching Dart `HostPlatform.appSupportDirectory` on Windows.
//!
//! `%LOCALAPPDATA%` (not `%APPDATA%`) is deliberate: `%APPDATA%` is Roaming and
//! on a managed machine is copied/synced by OneDrive, while the data folder can
//! hold a 574 MB Whisper model and the speech runtime. `path_provider`'s
//! `getApplicationSupportDirectory()` answers `%APPDATA%\<company>\<app>`, so
//! the Dart seam no longer asks it on Windows.
//!
//! The cache root is `%LOCALAPPDATA%\Opencut-Reinforced` (hyphenated, kept apart
//! from the data root so clearing caches never touches user data).
//!
//! `OR_DATA_ROOT` / `OR_CACHE_ROOT` (non-empty, absolute) name the folder itself
//! and override both roots, so a test or a portable run stays isolated. `XDG_*`
//! is never read on Windows: a Windows launcher never sets it.

use or_platform::AppPaths;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The app folder name under `%LOCALAPPDATA%` (the bundle id, like macOS).
pub const APP_FOLDER_NAME: &str = "io.github.huou07.orApp";
/// The cache folder name (hyphenated; never the data folder).
pub const CACHE_FOLDER_NAME: &str = "Opencut-Reinforced";
/// The legacy local data folder name older Windows builds wrote to
/// (`%LOCALAPPDATA%\Opencut Reinforced` → Cache/Models/speech-runtime/tts).
pub const LEGACY_LOCAL_FOLDER_NAME: &str = "Opencut Reinforced";
/// The legacy Roaming app-support subtree older Windows builds wrote to
/// (`%APPDATA%\io.github.huou07\Opencut Reinforced`).
pub const LEGACY_ROAMING_VENDOR: &str = "io.github.huou07";
pub const LEGACY_ROAMING_APP: &str = "Opencut Reinforced";

fn non_empty_abs(env: &impl Fn(&str) -> Option<OsString>, key: &str) -> Option<PathBuf> {
    env(key)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

fn non_empty(env: &impl Fn(&str) -> Option<OsString>, key: &str) -> Option<PathBuf> {
    env(key)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Resolve the Windows base paths.
///
/// `home` is `%USERPROFILE%`; data/cache are `%LOCALAPPDATA%`; runtime/temp is
/// `%TEMP%` (falling back to `%TMP%`, then `<LOCALAPPDATA>`). `OR_DATA_ROOT` and
/// `OR_CACHE_ROOT` are accepted only as absolute paths so a relative value
/// cannot depend on the process working directory.
pub(crate) fn resolve(env: impl Fn(&str) -> Option<OsString>) -> AppPaths {
    let home = non_empty(&env, "USERPROFILE").or_else(|| non_empty(&env, "HOME"));
    let local = non_empty(&env, "LOCALAPPDATA")
        .or_else(|| home.as_ref().map(|home| home.join("AppData").join("Local")));
    let dirs = |root: Option<PathBuf>, override_key: &str| -> Option<PathBuf> {
        non_empty_abs(&env, override_key).or_else(|| root.clone())
    };
    let data_home = dirs(local.clone(), "OR_DATA_ROOT");
    let cache_home = dirs(local.clone(), "OR_CACHE_ROOT");
    let runtime = non_empty_abs(&env, "TEMP")
        .or_else(|| non_empty_abs(&env, "TMP"))
        .or_else(|| local.clone())
        .or_else(|| Some(PathBuf::from(r"C:\Windows\Temp")));
    AppPaths {
        home,
        config_home: non_empty(&env, "APPDATA").or_else(|| local.clone()),
        data_home,
        cache_home,
        runtime_dir: runtime.clone(),
        runtime_temp_dir: runtime,
    }
}

/// The app-owned data folder for this process.
///
/// With `OR_DATA_ROOT` set the folder is used as-is (the operator named the
/// root, not the parent); otherwise `<data_home>\io.github.huou07.orApp`.
pub(crate) fn app_data_root_from(paths: &AppPaths, custom_data_root: bool) -> Option<PathBuf> {
    if custom_data_root {
        return paths.data_home.clone();
    }
    paths
        .data_home
        .as_ref()
        .map(|root| root.join(APP_FOLDER_NAME))
}

/// The app-owned cache folder name (`OR_CACHE_ROOT` names the folder itself).
pub(crate) fn app_cache_root_from(paths: &AppPaths, custom_cache_root: bool) -> Option<PathBuf> {
    if custom_cache_root {
        return paths.cache_home.clone();
    }
    paths
        .cache_home
        .as_ref()
        .map(|root| root.join(CACHE_FOLDER_NAME))
}

/// The legacy local data folder under `%LOCALAPPDATA%`.
pub(crate) fn legacy_local_root(local_app_data: &Path) -> PathBuf {
    local_app_data.join(LEGACY_LOCAL_FOLDER_NAME)
}

/// The legacy Roaming support folder under `%APPDATA%`.
pub(crate) fn legacy_roaming_root(app_data: &Path) -> PathBuf {
    app_data
        .join(LEGACY_ROAMING_VENDOR)
        .join(LEGACY_ROAMING_APP)
}
