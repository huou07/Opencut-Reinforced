#[derive(Clone, Debug)]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub core_api_version: u32,
    pub license: String,
}

#[derive(Clone, Debug)]
pub struct HealthStatus {
    pub status: String,
}

#[derive(Clone, Debug)]
pub struct Capability {
    pub id: String,
    pub version: u32,
}

/// Marks a workspace launcher executable through the host OS adapter.
///
/// The Dart workspace code used to spawn `chmod`; Windows has no such program
/// and an adapter no-ops there. Also used by tests to prove private helpers.
pub fn set_file_executable(path: String) -> Result<(), String> {
    crate::platform::install_active_platform();
    or_platform::host()
        .set_executable(std::path::Path::new(&path))
        .map_err(|error| error.to_string())
}

/// Runs the application's one-time startup migration (macOS: the legacy
/// `Opencut Reinforced` data folder is copied into the bundle-id root once).
///
/// Called by the application's Dart entrypoints (`main.dart`) after the bridge
/// loads, never by the `or` CLI, so a read-only CLI verb cannot move data.
pub fn run_startup_migration() {
    crate::platform::run_startup_migration();
}

pub fn app_info() -> AppInfo {
    crate::platform::install_active_platform();
    let info = or_core::app_info();
    AppInfo {
        name: info.name,
        version: info.version,
        core_api_version: info.core_api_version,
        license: info.license,
    }
}

pub fn health() -> HealthStatus {
    HealthStatus {
        status: or_core::health().status,
    }
}

pub fn capabilities() -> Vec<Capability> {
    or_core::capabilities()
        .into_iter()
        .map(|capability| Capability {
            id: capability.id,
            version: capability.version,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{app_info, capabilities, health};

    #[test]
    fn bridge_values_come_from_the_core() {
        let core_app_info = or_core::app_info();
        let app_info = app_info();
        assert_eq!(app_info.name, core_app_info.name);
        assert_eq!(app_info.version, core_app_info.version);
        assert_eq!(app_info.core_api_version, core_app_info.core_api_version);

        assert_eq!(health().status, or_core::health().status);

        let core_capabilities = or_core::capabilities();
        let capabilities = capabilities();
        assert_eq!(capabilities.len(), core_capabilities.len());
        for (bridged, core) in capabilities.iter().zip(core_capabilities) {
            assert_eq!(bridged.id, core.id);
            assert_eq!(bridged.version, core.version);
        }
    }
}

pub mod ai_models;
pub mod asset_library;
#[cfg(any(unix, windows))]
pub mod assistant_host;
pub mod beats;
pub mod effect_library;
pub mod external_tools;
mod gif;
pub(crate) mod media_artifact_config;
pub mod motion;
pub mod motion_library;
pub mod performance;
pub mod project;
pub mod project_animation;
mod project_artifacts;
pub mod project_clip_settings;
mod project_media;
pub mod project_preview;
pub mod project_tracking;
mod project_transcription;
pub mod scene3d;
pub mod timeline;
pub mod user_asset;
pub mod views;
#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
pub mod web_surface;
pub mod workspace;
pub mod workspace_session;
pub use asset_library::*;
pub use effect_library::*;
pub use motion::*;
pub use motion_library::*;
pub use project::*;
pub use scene3d::*;
pub use workspace::*;
pub use workspace_session::*;
