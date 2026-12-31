//! Single static composition root for the OS adapter.
//!
//! The concrete adapter is selected at compile time by target (no dynamic
//! plugin, no `Box<dyn>` on frame paths). Debian x86_64 uses
//! `or_os_adapter_deb_x86::DebX86Adapter`; macOS Apple Silicon uses
//! `or_os_adapter_mac_arm::MacArmAdapter`; other targets keep the legacy
//! conventions until their adapter lands (recorded as unverified-on-host in
//! docs/reference/platform-capabilities.md).

use std::path::{Path, PathBuf};

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub type ActivePlatform = or_os_adapter_deb_x86::DebX86Adapter;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub const PLATFORM: ActivePlatform = or_os_adapter_deb_x86::DebX86Adapter::new();

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub type ActivePlatform = or_os_adapter_mac_arm::MacArmAdapter;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub const PLATFORM: ActivePlatform = or_os_adapter_mac_arm::MacArmAdapter::new();

/// Installs the statically selected adapter for shared-crate seams. Called once
/// from the composition root; idempotent.
pub fn install_active_platform() {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        or_os_adapter_deb_x86::install_host();
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        or_os_adapter_mac_arm::install_host();
    }
}

/// Runs the one-time macOS data-root migration (legacy `Opencut Reinforced`
/// copied into `io.github.huou07.orApp`) once per process.
///
/// Called by the APPLICATION startup (the desktop `main()` and the
/// `--headless-web` entry), never by a shared API helper: the `or` CLI and its
/// read-only verbs (`or version`, `or --help`, `or health`, …) must not copy a
/// user's model folder or write a migration marker.
/// `migrate_legacy_data_root` is a no-op when `OR_DATA_ROOT` names an isolated
/// test root or when the legacy folder does not exist, and the marker it
/// writes makes every later launch a no-op.
pub fn run_startup_migration() {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        static MIGRATED: std::sync::Once = std::sync::Once::new();
        MIGRATED.call_once(|| {
            let report = or_os_adapter_mac_arm::migrate_legacy_data_root();
            if !report.errors.is_empty() {
                eprintln!(
                    "OR_MIGRATION partial: {} copied, {} skipped, errors: {}",
                    report.copied_files,
                    report.skipped_existing,
                    report.errors.join("; ")
                );
            }
        });
    }
    #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
    {
        // Only the macOS data-root migration exists; other hosts have no
        // legacy folder to move.
    }
}

/// Builds and freezes the process `MachineProfile` once from the hardware
/// snapshots (CPU, GPUs, render adapter, thread budgets) WITHOUT probing
/// encoders.
///
/// The encoder open table (which loads libva/iHD and opens FFmpeg encoders) is
/// not needed to draw Home: the profile's thread budgets and render adapter
/// are what preview reads. Probe the encoders when a surface asks for them
/// (`ensure_machine_profile_with_encoders`, used by the Performance report,
/// the Export dialog plan, and the hardware-encode runtime fallback).
pub fn ensure_machine_profile() -> &'static or_platform::MachineProfile {
    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
    {
        or_platform::machine_profile_or_init(|| {
            let wgpu = or_render::RenderDevice::probe_adapter_snapshot();
            let profile = or_platform::host()
                .machine_profile(&or_platform::EncoderProbeTable::default(), &wgpu);
            // The encoder lanes start empty; `with_encoders` fills them later.
            let mut profile = profile;
            profile.encoders.clear();
            profile
        })
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        or_platform::machine_profile_or_init(|| {
            or_platform::host().machine_profile(
                &or_platform::EncoderProbeTable::default(),
                &or_platform::WgpuAdapterSnapshot::default(),
            )
        })
    }
}

/// The machine profile with its encoder lanes planned from the real encoder
/// probe table. Triggers the FFmpeg/VAAPI probe on first call, once per
/// process (the probe table is itself a `OnceLock`).
pub fn ensure_machine_profile_with_encoders() -> &'static or_platform::MachineProfile {
    ensure_machine_profile();
    static WITH_ENCODERS: std::sync::OnceLock<or_platform::MachineProfile> =
        std::sync::OnceLock::new();
    WITH_ENCODERS.get_or_init(|| {
        let base = ensure_machine_profile();
        let probes = or_media::encoder_probe_table();
        let mut profile = base.clone();
        profile.encoders = or_platform::host().machine_encoder_selections(base, probes);
        profile
    })
}

/// Targets with a compiled adapter installed at the composition root. Every
/// helper below asks the installed adapter (`or_platform::host()`) instead of
/// hard-coding one OS; a target without an adapter keeps the legacy branch.
#[cfg(any(
    all(target_os = "linux", target_arch = "x86_64"),
    all(target_os = "macos", target_arch = "aarch64")
))]
pub fn media_artifact_cache_root() -> Option<PathBuf> {
    or_platform::host()
        .app_cache_root()
        .map(|root| root.join("media-artifacts"))
}

#[cfg(not(any(
    all(target_os = "linux", target_arch = "x86_64"),
    all(target_os = "macos", target_arch = "aarch64")
)))]
pub fn media_artifact_cache_root() -> Option<PathBuf> {
    use crate::api::media_artifact_config::{CachePlatform, configured_media_artifact_cache_root};
    let env = |name: &str| {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    let platform = if cfg!(target_os = "macos") {
        CachePlatform::MacOs
    } else if cfg!(target_os = "windows") {
        CachePlatform::Windows
    } else if cfg!(target_os = "linux") {
        CachePlatform::Linux
    } else {
        CachePlatform::Unsupported
    };
    configured_media_artifact_cache_root(
        platform,
        env("HOME"),
        env("XDG_CACHE_HOME"),
        env("LOCALAPPDATA"),
    )
}

#[cfg(any(
    all(target_os = "linux", target_arch = "x86_64"),
    all(target_os = "macos", target_arch = "aarch64")
))]
pub fn transcription_data_root() -> Option<PathBuf> {
    or_platform::host().app_data_root()
}

#[cfg(not(any(
    all(target_os = "linux", target_arch = "x86_64"),
    all(target_os = "macos", target_arch = "aarch64")
)))]
pub fn transcription_data_root() -> Option<PathBuf> {
    use std::env;
    #[cfg(target_os = "macos")]
    {
        return env::var_os("HOME").map(PathBuf::from).map(|home| {
            home.join("Library")
                .join("Application Support")
                .join("Opencut Reinforced")
        });
    }
    #[cfg(target_os = "windows")]
    {
        return env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .map(|root| root.join("Opencut Reinforced"));
    }
    #[cfg(target_os = "linux")]
    {
        return env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                env::var_os("HOME")
                    .map(PathBuf::from)
                    .map(|home| home.join(".local/share"))
            })
            .map(|root| root.join("opencut-reinforced"));
    }
    #[allow(unreachable_code)]
    None
}

#[cfg(any(
    all(target_os = "linux", target_arch = "x86_64"),
    all(target_os = "macos", target_arch = "aarch64")
))]
pub fn create_private_dir(path: &Path) -> std::io::Result<()> {
    or_platform::host().create_private_dir(path)
}

#[cfg(not(any(
    all(target_os = "linux", target_arch = "x86_64"),
    all(target_os = "macos", target_arch = "aarch64")
)))]
pub fn create_private_dir(path: &Path) -> std::io::Result<()> {
    let builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    let mut builder = builder;
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

#[cfg(any(
    all(target_os = "linux", target_arch = "x86_64"),
    all(target_os = "macos", target_arch = "aarch64")
))]
pub fn helper_binary_name(base: &str) -> String {
    or_platform::host().helper_binary_name(base)
}

#[cfg(not(any(
    all(target_os = "linux", target_arch = "x86_64"),
    all(target_os = "macos", target_arch = "aarch64")
)))]
pub fn helper_binary_name(base: &str) -> String {
    if cfg!(windows) {
        format!("{base}.exe")
    } else {
        base.to_owned()
    }
}

pub(crate) fn viewer_pixel_order() -> or_runtime::ViewerPixelOrder {
    #[cfg(any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "aarch64")
    ))]
    {
        use or_platform::{PixelOrder, PlatformAdapter as _};
        match or_platform::host().capabilities().viewer_pixel_order {
            PixelOrder::Rgba => or_runtime::ViewerPixelOrder::Rgba,
            PixelOrder::Bgra => or_runtime::ViewerPixelOrder::Bgra,
        }
    }
    #[cfg(not(any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "aarch64")
    )))]
    {
        if cfg!(target_os = "linux") {
            or_runtime::ViewerPixelOrder::Rgba
        } else {
            or_runtime::ViewerPixelOrder::Bgra
        }
    }
}

#[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
mod mac_tests {
    use super::*;
    use or_platform::PlatformAdapter as _;

    #[test]
    fn this_target_selects_the_mac_arm_adapter_statically() {
        assert_eq!(PLATFORM.identity().adapter_id, "mac-arm");
        // The shared-crate seams read `host()`; install the host adapter directly
        // so the test does not trigger the startup data-root migration.
        let _ = or_platform::install_host(&PLATFORM);
        assert_eq!(viewer_pixel_order(), or_runtime::ViewerPixelOrder::Bgra);
        assert_eq!(or_platform::host().identity().adapter_id, "mac-arm");
    }

    #[test]
    fn the_startup_profile_defers_encoder_probing_until_a_surface_asks() {
        let hardware_only = ensure_machine_profile();
        assert!(
            hardware_only.encoders.is_empty(),
            "ensure_machine_profile must not carry probed encoder lanes"
        );
        assert!(hardware_only.threads.preview_decode >= 1);
        assert_eq!(hardware_only.render.backend, "metal");
        let with_encoders = ensure_machine_profile_with_encoders();
        assert!(
            with_encoders
                .encoders
                .iter()
                .any(|selection| selection.codec == "h264" && selection.bit_depth == 8),
            "the H.264 8-bit lane is always planned"
        );
    }

    #[test]
    fn the_data_and_cache_roots_are_one_folder_each_on_macos() {
        let _ = or_platform::install_host(&PLATFORM);
        let data = transcription_data_root().expect("the macOS data root resolves from HOME");
        assert!(
            data.ends_with("io.github.huou07.orApp") || std::env::var_os("OR_DATA_ROOT").is_some(),
            "{}",
            data.display()
        );
        let cache = media_artifact_cache_root().expect("the macOS cache root resolves from HOME");
        assert!(
            cache.ends_with("media-artifacts") || std::env::var_os("OR_CACHE_ROOT").is_some(),
            "{}",
            cache.display()
        );
    }
}

#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
mod tests {
    use super::*;
    use or_platform::PlatformAdapter as _;

    #[test]
    fn this_target_selects_the_deb_x86_adapter_statically() {
        assert_eq!(PLATFORM.identity().adapter_id, "deb-x86");
        assert_eq!(viewer_pixel_order(), or_runtime::ViewerPixelOrder::Rgba);
    }

    /// The startup profile is frozen WITHOUT encoder probing: Home only needs
    /// the hardware facts (thread budgets, render adapter). The encoder lanes are
    /// planned on demand for the Performance report / Export dialog, and only
    /// then do the FFmpeg encoders and libva/iHD get opened (measured 2026-12-28:
    /// the eager probe loaded ~30 MB of libraries before the first frame).
    #[test]
    fn the_startup_profile_defers_encoder_probing_until_a_surface_asks() {
        let hardware_only = ensure_machine_profile();
        assert!(
            hardware_only.encoders.is_empty(),
            "ensure_machine_profile must not carry probed encoder lanes"
        );
        assert!(hardware_only.threads.preview_decode >= 1);
        let with_encoders = ensure_machine_profile_with_encoders();
        assert!(
            !with_encoders.encoders.is_empty(),
            "asking for the encoder lanes must plan them"
        );
        assert!(
            with_encoders
                .encoders
                .iter()
                .any(|selection| selection.codec == "h264" && selection.bit_depth == 8),
            "the H.264 8-bit lane is always planned"
        );
        // The hardware facts are the same profile, not a second measurement.
        assert_eq!(with_encoders.threads, hardware_only.threads);
        assert_eq!(with_encoders.render, hardware_only.render);
    }
}

/// The pinned whisper runtime download for the current host.
pub(crate) struct SpeechRuntimeDownload {
    pub url: &'static str,
    pub file_name: &'static str,
    pub size_bytes: u64,
    pub sha256: &'static str,
    pub zip: bool,
}

/// Mirrors the pinned table in `apps/or_app/lib/updates/resource_center.dart`.
pub(crate) fn speech_runtime_download() -> Option<SpeechRuntimeDownload> {
    let arm = cfg!(any(target_arch = "aarch64", target_arch = "arm"));
    if cfg!(target_os = "windows") {
        return Some(if arm {
            SpeechRuntimeDownload {
                url: "https://github.com/ggml-org/whisper.cpp/releases/download/b5454/whisper-bin-win-cpu-arm64.zip",
                file_name: "whisper-bin-win-cpu-arm64.zip",
                size_bytes: 4_371_193,
                sha256: "28c37e7b598c3d9bbfef94f3bd67f2ee6f12b7c86f3da5edcf5e4308d615ff6d",
                zip: true,
            }
        } else {
            SpeechRuntimeDownload {
                url: "https://github.com/ggml-org/whisper.cpp/releases/download/b5454/whisper-bin-x64.zip",
                file_name: "whisper-bin-x64.zip",
                size_bytes: 8_928_640,
                sha256: "6ba69e3482d7826214f90a6a9c84ca07782aec1e1d0c6a7c30c994fd5d816ccb",
                zip: true,
            }
        });
    }
    if cfg!(target_os = "linux") {
        return Some(if arm {
            SpeechRuntimeDownload {
                url: "https://github.com/ggml-org/whisper.cpp/releases/download/b5454/whisper-bin-ubuntu-arm64.tar.gz",
                file_name: "whisper-bin-ubuntu-arm64.tar.gz",
                size_bytes: 4_608_377,
                sha256: "6b95ebfc60447df48e70ef00a73bdc3f41679ed2d01ef465827206a2ff325149",
                zip: false,
            }
        } else {
            SpeechRuntimeDownload {
                url: "https://github.com/ggml-org/whisper.cpp/releases/download/b5454/whisper-bin-ubuntu-x64.tar.gz",
                file_name: "whisper-bin-ubuntu-x64.tar.gz",
                size_bytes: 10_364_195,
                sha256: "a72becf15d7917f990f6313867a52638b82b7f9ef237fb0c980dac56a135781c",
                zip: false,
            }
        });
    }
    None
}
