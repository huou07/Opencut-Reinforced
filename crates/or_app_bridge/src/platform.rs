//! Single static composition root for the OS adapter.
//!
//! The concrete adapter is selected at compile time by target (no dynamic
//! plugin, no `Box<dyn>` on frame paths). Debian x86_64 uses
//! `or_os_adapter_deb_x86::DebX86Adapter`; other targets keep the legacy
//! conventions until their adapter lands (recorded as unverified-on-host in
//! docs/reference/platform-capabilities.md).

use std::path::{Path, PathBuf};

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub type ActivePlatform = or_os_adapter_deb_x86::DebX86Adapter;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub const PLATFORM: ActivePlatform = or_os_adapter_deb_x86::DebX86Adapter::new();

/// Installs the statically selected adapter for shared-crate seams. Called once
/// from the composition root; idempotent.
pub fn install_active_platform() {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        or_os_adapter_deb_x86::install_host();
    }
    let _ = ensure_machine_profile();
}

/// Builds and freezes the process `MachineProfile` once, including the real
/// encoder open table and the wgpu adapter snapshot. Media, render and export
/// code then read the frozen profile instead of probing per job.
pub fn ensure_machine_profile() -> &'static or_platform::MachineProfile {
    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
    {
        or_platform::machine_profile_or_init(|| {
            let probes = or_media::encoder_probe_table();
            let wgpu = or_render::RenderDevice::probe_adapter_snapshot();
            or_platform::host().machine_profile(probes, &wgpu)
        })
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        or_platform::machine_profile_or_init(|| {
            or_platform::host().machine_profile(
                or_platform::EncoderProbeTable::default(),
                &or_platform::WgpuAdapterSnapshot::default(),
            )
        })
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn media_artifact_cache_root() -> Option<PathBuf> {
    use or_platform::PlatformAdapter as _;
    PLATFORM
        .paths()
        .cache_home
        .map(|root| root.join("opencut-reinforced").join("media-artifacts"))
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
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

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn transcription_data_root() -> Option<PathBuf> {
    use or_platform::PlatformAdapter as _;
    PLATFORM
        .paths()
        .data_home
        .map(|root| root.join("opencut-reinforced"))
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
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

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn create_private_dir(path: &Path) -> std::io::Result<()> {
    use or_platform::PlatformAdapter as _;
    PLATFORM.create_private_dir(path)
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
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

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn helper_binary_name(base: &str) -> String {
    use or_platform::PlatformAdapter as _;
    PLATFORM.helper_binary_name(base)
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub fn helper_binary_name(base: &str) -> String {
    if cfg!(windows) {
        format!("{base}.exe")
    } else {
        base.to_owned()
    }
}

pub(crate) fn viewer_pixel_order() -> or_runtime::ViewerPixelOrder {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        use or_platform::{PixelOrder, PlatformAdapter as _};
        match PLATFORM.capabilities().viewer_pixel_order {
            PixelOrder::Rgba => or_runtime::ViewerPixelOrder::Rgba,
            PixelOrder::Bgra => or_runtime::ViewerPixelOrder::Bgra,
        }
    }
    #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
    {
        if cfg!(target_os = "linux") {
            or_runtime::ViewerPixelOrder::Rgba
        } else {
            or_runtime::ViewerPixelOrder::Bgra
        }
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
}
