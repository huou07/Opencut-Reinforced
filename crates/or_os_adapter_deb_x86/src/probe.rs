//! Linux/FFmpeg/DRM/font probe helpers. These are hints or static candidate
//! lists; whether an encoder/GPU actually opens is always probed at runtime.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub(crate) const H264_ENCODER_CANDIDATES: &[&str] =
    &["h264_vaapi", "h264_nvenc", "h264_open", "libx264"];
pub(crate) const HEVC_ENCODER_CANDIDATES: &[&str] = &["hevc_vaapi", "hevc_nvenc", "libx265"];
pub(crate) const AV1_ENCODER_CANDIDATES: &[&str] =
    &["av1_vaapi", "av1_nvenc", "libsvtav1", "libaom-av1"];

pub(crate) fn dynamic_library_search_paths(env: impl Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let Some(raw) = env("LD_LIBRARY_PATH").filter(|value| !value.is_empty()) else {
        return Vec::new();
    };
    std::env::split_paths(&raw)
        .filter(|path| !path.as_os_str().is_empty())
        .collect()
}

pub(crate) fn packaged_library_dir(executable: &Path) -> Option<PathBuf> {
    executable.parent().map(|parent| parent.join("lib"))
}

pub(crate) fn loaded_library_path(needle: &str) -> Option<String> {
    let maps = std::fs::read_to_string("/proc/self/maps").ok()?;
    maps.lines()
        .find(|line| line.contains(needle))
        .and_then(|line| line.split_whitespace().last())
        .map(str::to_owned)
}

pub(crate) fn drm_render_nodes_in(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut nodes: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("renderD"))
        })
        .collect();
    nodes.sort();
    nodes
}

pub(crate) fn hardware_hints() -> or_platform::HardwareHints {
    let drm_render_nodes = drm_render_nodes_in(Path::new("/dev/dri"));
    or_platform::HardwareHints {
        vaapi_device_present: !drm_render_nodes.is_empty(),
        drm_render_nodes,
    }
}

pub(crate) fn system_font_directories(home: Option<&Path>) -> Vec<PathBuf> {
    let mut directories = vec![
        PathBuf::from("/usr/share/fonts"),
        PathBuf::from("/usr/local/share/fonts"),
    ];
    if let Some(home) = home {
        directories.push(home.join(".local/share/fonts"));
    }
    directories
}

pub(crate) fn vpn_ipv4_addresses() -> Vec<std::net::IpAddr> {
    use std::net::IpAddr;

    let Ok(output) = std::process::Command::new("ip")
        .args(["-4", "-o", "addr", "show"])
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut addresses = Vec::new();
    for line in text.lines() {
        let mut tokens = line.split_whitespace();
        let Some(_index) = tokens.next() else {
            continue;
        };
        let Some(name) = tokens.next() else {
            continue;
        };
        let name = name.trim_end_matches(':');
        let is_vpn = name.starts_with("tailscale")
            || name.starts_with("tun")
            || name.starts_with("wg")
            || name.starts_with("utun")
            || name.starts_with("zt");
        if !is_vpn {
            continue;
        }
        let Some(kind) = tokens.next() else { continue };
        if kind != "inet" {
            continue;
        }
        let Some(cidr) = tokens.next() else {
            continue;
        };
        let Some(ip) = cidr.split('/').next() else {
            continue;
        };
        if let Ok(address) = ip.parse::<IpAddr>()
            && !address.is_loopback()
            && !address.is_unspecified()
            && !addresses.contains(&address)
        {
            addresses.push(address);
        }
    }
    addresses.sort_by_key(|address| address.to_string());
    addresses
}

pub(crate) fn program_search_directories() -> Vec<PathBuf> {
    vec![
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/usr/bin"),
        PathBuf::from("/bin"),
    ]
}
