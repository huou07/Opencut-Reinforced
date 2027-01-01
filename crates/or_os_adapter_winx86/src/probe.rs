//! Windows x86_64 probe helpers: encoder candidate lists, loaded-library
//! lookup through the process module list, VPN interface discovery through
//! `GetAdaptersAddresses`, font directories and the optional-tool search
//! folders.
//!
//! Candidate lists are static metadata; whether an encoder or GPU actually
//! opens is always probed at runtime by `or_media`/`or_render`. Nothing here
//! reads the registry, WMI or a machine-specific path.

use std::path::{Path, PathBuf};

/// H.264 candidates on Windows: hardware first (NVIDIA NVENC, Intel QSV, AMD
/// AMF, then Media Foundation as the OS-wide safety net). The bundle is LGPL
/// (no `libx264`), and its universal software fallback is VP9/AV1 — the H.264
/// lane reports "no H.264 software encoder in this build" when none of the
/// four opens.
///
/// `h264_mf` is listed as a candidate but is **not** assumed hardware: on a
/// machine where only the software MFT exists the probe must say so (the
/// encoder probe's hardware flag follows the real MFT), so planning treats it
/// as the last-resort lane, not as a hardware win.
pub(crate) const H264_ENCODER_CANDIDATES: &[&str] =
    &["h264_nvenc", "h264_qsv", "h264_amf", "h264_mf"];
/// HEVC candidates: hardware per vendor, then software libx265.
pub(crate) const HEVC_ENCODER_CANDIDATES: &[&str] =
    &["hevc_nvenc", "hevc_qsv", "hevc_amf", "hevc_mf", "libx265"];
/// AV1 candidates: hardware per vendor (Intel QSV AV1, NVIDIA NVENC AV1, AMD
/// AMF AV1), then software libsvtav1/libaom-av1.
pub(crate) const AV1_ENCODER_CANDIDATES: &[&str] =
    &["av1_nvenc", "av1_qsv", "av1_amf", "libsvtav1", "libaom-av1"];

/// Vendor hint for one candidate encoder name (static metadata for the probe
/// table and the render/encode planner).
pub fn encoder_vendor(encoder: &str) -> Option<&'static str> {
    if encoder.contains("nvenc") {
        Some("nvidia")
    } else if encoder.contains("qsv") {
        Some("intel")
    } else if encoder.contains("amf") {
        Some("amd")
    } else {
        None
    }
}

/// The FFmpeg hardware device type a Windows encoder needs, as the FFmpeg enum
/// discriminant name the shared `or_media` matches (`CUDA`, `QSV`, `D3D11VA`),
/// or `None` when the encoder opens on its own (Media Foundation, software).
pub fn encoder_device_kind(encoder: &str) -> Option<&'static str> {
    if encoder.contains("nvenc") {
        Some("cuda")
    } else if encoder.contains("qsv") {
        Some("qsv")
    } else if encoder.contains("amf") {
        Some("d3d11va")
    } else {
        None
    }
}

/// Where the packaged FFmpeg libraries sit relative to a binary: beside the
/// app (`or_app_bridge.dll`/`avcodec-*.dll` are app-local in the Inno Setup
/// install and the portable zip). No builder or tool directory is ever a link
/// dependency.
pub(crate) fn packaged_library_dir(executable: &Path) -> Option<PathBuf> {
    executable.parent().map(Path::to_path_buf)
}

/// Developer-only loader overrides. Windows has no `LD_LIBRARY_PATH`/dyld
/// search-path analogue for the app (DLL search is beside the exe first, then
/// `System32`), so the list is empty unless a lane sets `OR_LIBRARY_PATH`
/// (test builds: the FFmpeg prefix's `bin` during `cargo test`).
pub(crate) fn dynamic_library_search_paths(
    env: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Vec<PathBuf> {
    let Some(raw) = env("OR_LIBRARY_PATH").filter(|value| !value.is_empty()) else {
        return Vec::new();
    };
    let mut paths = Vec::new();
    for path in std::env::split_paths(&raw) {
        if !path.as_os_str().is_empty() && !paths.contains(&path) {
            paths.push(path);
        }
    }
    paths
}

/// System font folders (discovery hints only; the shared renderer stays
/// bundled-fonts-only so layout metrics are identical on all hosts).
pub(crate) fn system_font_directories(
    env: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Vec<PathBuf> {
    let windir = env("WINDIR")
        .or_else(|| env("SystemRoot"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let mut directories = vec![windir.join("Fonts")];
    if let Some(local) = env("LOCALAPPDATA").map(PathBuf::from) {
        directories.push(local.join("Microsoft").join("Windows").join("Fonts"));
    }
    directories
}

/// Directories searched for a bare **optional tool** name (`ffmpeg`, `ffprobe`,
/// `whisper-cli`, `or`, `uv`, `curl`, `node`, a harness, `powershell`). These
/// are user-facing programs a person may have installed anywhere; they are
/// never runtime link dependencies, which the bundle resolves from the app
/// folder alone.
pub(crate) fn program_search_directories(
    env: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Vec<PathBuf> {
    let get = |key: &str| {
        env(key)
            .map(PathBuf::from)
            .filter(|path| !path.as_os_str().is_empty())
    };
    let home = get("USERPROFILE").or_else(|| get("HOME"));
    let local =
        get("LOCALAPPDATA").or_else(|| home.as_ref().map(|h| h.join("AppData").join("Local")));
    let roaming =
        get("APPDATA").or_else(|| home.as_ref().map(|h| h.join("AppData").join("Roaming")));
    let program_files = get("ProgramFiles");
    let windir = get("WINDIR")
        .or_else(|| get("SystemRoot"))
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));

    let mut directories = Vec::new();
    directories.push(windir.join("System32"));
    directories.push(
        windir
            .join("System32")
            .join("WindowsPowerShell")
            .join("v1.0"),
    );
    if let Some(files) = &program_files {
        directories.push(files.join("nodejs"));
        directories.push(files.join("Git").join("cmd"));
        directories.push(files.join("Inno Setup 6"));
    }
    if let Some(local) = &local {
        directories.push(local.join("Programs"));
        directories.push(local.join("Programs").join("Inno Setup 6"));
        directories.push(local.join("Programs").join("dsh"));
        directories.push(local.join("Programs").join("DeepSeek Harness"));
        directories.push(local.join("pnpm"));
        directories.push(local.join("Microsoft").join("WindowsApps"));
        directories.push(local.join("Microsoft").join("WinGet").join("Links"));
        // The Antigravity CLI installer's default Windows target (`agy.exe`).
        directories.push(local.join("agy").join("bin"));
        // A per-user Node install (`node.exe`, `npm.cmd`); npm `.cmd` shims in
        // `%APPDATA%\npm` call `node` through PATH.
        directories.push(local.join("node"));
    }
    if let Some(roaming) = &roaming {
        directories.push(roaming.join("npm"));
        directories.push(roaming.join("Volta").join("bin"));
        directories.push(roaming.join("dsh").join("bin"));
        directories.push(roaming.join("Python").join("Scripts"));
    }
    if let Some(home) = &home {
        directories.push(home.join(".local").join("bin"));
        directories.push(home.join(".cargo").join("bin"));
        directories.push(home.join(".bun").join("bin"));
        directories.push(home.join(".opencode").join("bin"));
        directories.push(home.join(".pi").join("agent").join("bin"));
    }
    directories
}

/// One adapter row read from `GetAdaptersAddresses` (pure input to the filter).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[cfg_attr(not(all(windows, target_arch = "x86_64")), allow(dead_code))]
pub struct AdapterAddress {
    pub friendly_name: String,
    pub description: String,
    pub up: bool,
    pub ipv4: Vec<std::net::Ipv4Addr>,
}

#[cfg_attr(not(all(windows, target_arch = "x86_64")), allow(dead_code))]
fn adapter_is_software_tunnel(adapter: &AdapterAddress) -> bool {
    let text = format!(
        "{} {}",
        adapter.friendly_name.to_ascii_lowercase(),
        adapter.description.to_ascii_lowercase()
    );
    [
        "wan miniport",
        "teredo",
        "6to4",
        "ip-https",
        "vethernet",
        "hyper-v",
        "vmware",
        "virtualbox",
        "vbox",
        "bluetooth",
        "loopback",
        "isatap",
        "ethernet",
        "wi-fi",
        "wifi",
        "wireless",
    ]
    .iter()
    .any(|needle| text.contains(needle))
}

#[cfg_attr(not(all(windows, target_arch = "x86_64")), allow(dead_code))]
fn adapter_is_named_vpn(adapter: &AdapterAddress) -> bool {
    let text = format!(
        "{} {}",
        adapter.friendly_name.to_ascii_lowercase(),
        adapter.description.to_ascii_lowercase()
    );
    let named = [
        "wireguard",
        "wintun",
        "tailscale",
        "zerotier",
        "openvpn",
        "ipsec",
        "mullvad",
        "proton",
        "nebula",
        "tunnel",
        "vpn",
    ]
    .iter()
    .any(|needle| text.contains(needle));
    if named {
        return true;
    }
    let name = adapter.friendly_name.to_ascii_lowercase();
    ["wg", "tun", "zt", "ipsec"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
}

/// The VPN filter: Up adapter, named VPN family, not a Windows pseudo-tunnel
/// (`Teredo`, `WAN Miniport`, `vEthernet`, …), and a routable IPv4 unicast
/// address (loopback, APIPA/link-local, multicast and broadcast excluded).
#[cfg_attr(not(all(windows, target_arch = "x86_64")), allow(dead_code))]
pub fn vpn_ipv4_addresses_in(adapters: &[AdapterAddress]) -> Vec<std::net::IpAddr> {
    use std::net::{IpAddr, Ipv4Addr};
    let mut addresses: Vec<IpAddr> = Vec::new();
    for adapter in adapters {
        if !adapter.up {
            continue;
        }
        if adapter_is_software_tunnel(adapter) || !adapter_is_named_vpn(adapter) {
            continue;
        }
        for ip in &adapter.ipv4 {
            let not_routable = *ip == Ipv4Addr::UNSPECIFIED
                || ip.is_loopback()
                || ip.is_multicast()
                || ip.is_link_local()
                || ip.is_broadcast();
            if not_routable {
                continue;
            }
            if !addresses.contains(&IpAddr::V4(*ip)) {
                addresses.push(IpAddr::V4(*ip));
            }
        }
    }
    addresses.sort_by_key(|address| address.to_string());
    addresses
}

/// VPN interface IPv4 addresses, from the Windows IP Helper API.
///
/// Only loopback is bound by default; a named VPN adapter (`WireGuard`,
/// `Tailscale`, `ZeroTier`, `OpenVPN`, `Wintun`, …) that is Up with a routable
/// IPv4 unicast address is an operator-chosen bind target. Pseudo-tunnels
/// (`WAN Miniport`, `Teredo`, `6to4`, `IP-HTTPS`, `vEthernet`/Hyper-V/WSL,
/// VMware/VirtualBox, `Bluetooth`) are excluded by name, not by `IfType` alone.
pub(crate) fn vpn_ipv4_addresses() -> Vec<std::net::IpAddr> {
    crate::win32::vpn_addresses()
        .into_iter()
        .map(std::net::IpAddr::V4)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    use std::collections::HashMap;
    #[cfg(windows)]
    use std::ffi::OsString;

    #[cfg(windows)]
    fn fake_env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let map: HashMap<String, OsString> = pairs
            .iter()
            .map(|(key, value)| (key.to_string(), OsString::from(value)))
            .collect();
        move |key| map.get(key).cloned()
    }

    #[test]
    fn encoder_candidates_cover_all_windows_vendors_and_never_vaapi() {
        assert_eq!(
            H264_ENCODER_CANDIDATES,
            &["h264_nvenc", "h264_qsv", "h264_amf", "h264_mf"]
        );
        assert_eq!(
            HEVC_ENCODER_CANDIDATES,
            &["hevc_nvenc", "hevc_qsv", "hevc_amf", "hevc_mf", "libx265"]
        );
        assert_eq!(
            AV1_ENCODER_CANDIDATES,
            &["av1_nvenc", "av1_qsv", "av1_amf", "libsvtav1", "libaom-av1"]
        );
        for candidate in H264_ENCODER_CANDIDATES
            .iter()
            .chain(HEVC_ENCODER_CANDIDATES)
            .chain(AV1_ENCODER_CANDIDATES)
        {
            assert!(!candidate.contains("vaapi"), "{candidate}");
            assert!(!candidate.contains("videotoolbox"), "{candidate}");
            assert_ne!(*candidate, "libx264", "the LGPL bundle carries no libx264");
        }
    }

    #[test]
    fn encoder_vendor_and_device_kind_map_per_family() {
        assert_eq!(encoder_vendor("h264_nvenc"), Some("nvidia"));
        assert_eq!(encoder_vendor("hevc_qsv"), Some("intel"));
        assert_eq!(encoder_vendor("av1_amf"), Some("amd"));
        assert_eq!(encoder_vendor("h264_mf"), None);
        assert_eq!(encoder_device_kind("h264_nvenc"), Some("cuda"));
        assert_eq!(encoder_device_kind("hevc_qsv"), Some("qsv"));
        assert_eq!(encoder_device_kind("av1_amf"), Some("d3d11va"));
        assert_eq!(encoder_device_kind("h264_mf"), None);
        assert_eq!(encoder_device_kind("libsvtav1"), None);
    }

    #[cfg(windows)]
    #[test]
    fn program_search_directories_cover_the_windows_user_tool_roots() {
        let directories = program_search_directories(fake_env(&[
            ("USERPROFILE", r"C:\Users\Nguyễn Văn A & (test)"),
            (
                "LOCALAPPDATA",
                r"C:\Users\Nguyễn Văn A & (test)\AppData\Local",
            ),
            ("APPDATA", r"C:\Users\Nguyễn Văn A & (test)\AppData\Roaming"),
            ("ProgramFiles", r"C:\Program Files"),
            ("WINDIR", r"C:\Windows"),
        ]));
        let expected = [
            r"C:\Windows\System32",
            r"C:\Windows\System32\WindowsPowerShell\v1.0",
            r"C:\Program Files\nodejs",
            r"C:\Users\Nguyễn Văn A & (test)\AppData\Local\Programs",
            r"C:\Users\Nguyễn Văn A & (test)\AppData\Local\pnpm",
            r"C:\Users\Nguyễn Văn A & (test)\AppData\Local\agy\bin",
            r"C:\Users\Nguyễn Văn A & (test)\AppData\Local\node",
            r"C:\Users\Nguyễn Văn A & (test)\AppData\Roaming\npm",
            r"C:\Users\Nguyễn Văn A & (test)\AppData\Roaming\Volta\bin",
            r"C:\Users\Nguyễn Văn A & (test)\AppData\Roaming\dsh\bin",
            r"C:\Users\Nguyễn Văn A & (test)\.local\bin",
            r"C:\Users\Nguyễn Văn A & (test)\.cargo\bin",
            r"C:\Users\Nguyễn Văn A & (test)\.bun\bin",
        ];
        for wanted in expected {
            assert!(
                directories.iter().any(|path| path == Path::new(wanted)),
                "missing {wanted} in {directories:?}"
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn packaged_library_dir_is_beside_the_executable() {
        let executable =
            Path::new(r"C:\Users\A\AppData\Local\Programs\Opencut Reinforced\or_app.exe");
        let dir = packaged_library_dir(executable).unwrap();
        assert_eq!(
            dir,
            Path::new(r"C:\Users\A\AppData\Local\Programs\Opencut Reinforced")
        );
    }

    #[cfg(windows)]
    #[test]
    fn loader_search_is_empty_without_the_lane_override() {
        assert!(dynamic_library_search_paths(|_| None).is_empty());
        let paths = dynamic_library_search_paths(|key| match key {
            "OR_LIBRARY_PATH" => Some(OsString::from(r"C:\orb\ffmpeg\bin;D:\other\bin")),
            _ => None,
        });
        assert_eq!(
            paths,
            vec![
                PathBuf::from(r"C:\orb\ffmpeg\bin"),
                PathBuf::from(r"D:\other\bin")
            ]
        );
    }

    #[test]
    fn vpn_filter_rejects_pseudo_tunnels_and_lan_cards_and_accepts_named_vpns() {
        let row = |name: &str, desc: &str, ip: [u8; 4], up: bool| AdapterAddress {
            friendly_name: name.to_owned(),
            description: desc.to_owned(),
            up,
            ipv4: vec![std::net::Ipv4Addr::from(ip)],
        };
        let adapters = vec![
            row(
                "Teredo Tunneling Pseudo-Interface",
                "Microsoft Teredo Tunneling Adapter",
                [200, 1, 0, 1],
                true,
            ),
            row(
                "6to4 Adapter",
                "Microsoft 6to4 Adapter",
                [200, 2, 0, 1],
                true,
            ),
            row(
                "IP-HTTPS",
                "Microsoft IP-HTTPS Platform Adapter",
                [200, 3, 0, 1],
                true,
            ),
            row(
                "Local Area Connection* 10",
                "WAN Miniport (Network Monitor)",
                [10, 0, 0, 1],
                true,
            ),
            row(
                "vEthernet (Default Switch)",
                "Hyper-V Virtual Ethernet Adapter",
                [172, 20, 0, 1],
                true,
            ),
            row(
                "VMware Network Adapter VMnet8",
                "VMware Virtual Ethernet Adapter",
                [192, 168, 10, 1],
                true,
            ),
            row(
                "VirtualBox Host-Only Network",
                "VirtualBox Host-Only Ethernet Adapter",
                [192, 168, 56, 1],
                true,
            ),
            row("Wi-Fi", "Intel(R) Wi-Fi 6E AX211", [192, 168, 1, 240], true),
            row(
                "Ethernet",
                "Realtek PCIe GbE Family Controller",
                [192, 168, 1, 5],
                true,
            ),
            row(
                "Bluetooth Network Connection",
                "Bluetooth Device (Personal Area Network)",
                [169, 254, 1, 2],
                true,
            ),
            row(
                "wintun-down",
                "Wintun Userspace Tunnel",
                [10, 8, 0, 2],
                false,
            ),
            row(
                "WireGuard APIPA",
                "WireGuard Tunnel",
                [169, 254, 4, 4],
                true,
            ),
            row("wg0", "WireGuard Tunnel", [10, 8, 0, 1], true),
            row("Tailscale", "Tailscale Tunnel", [100, 64, 0, 1], true),
            row(
                "ZeroTier One [abc]",
                "ZeroTier One Virtual Port",
                [10, 147, 0, 1],
                true,
            ),
            row(
                "OpenVPN Data Channel Offload",
                "OpenVPN Data Channel Offload",
                [10, 9, 0, 1],
                true,
            ),
        ];
        assert_eq!(
            vpn_ipv4_addresses_in(&adapters),
            vec![
                std::net::IpAddr::V4(std::net::Ipv4Addr::new(10, 147, 0, 1)),
                std::net::IpAddr::V4(std::net::Ipv4Addr::new(10, 8, 0, 1)),
                std::net::IpAddr::V4(std::net::Ipv4Addr::new(10, 9, 0, 1)),
                std::net::IpAddr::V4(std::net::Ipv4Addr::new(100, 64, 0, 1)),
            ]
        );
        assert!(vpn_ipv4_addresses_in(&adapters[..10]).is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn system_fonts_point_at_the_windows_fonts_folder() {
        let fonts = system_font_directories(fake_env(&[
            ("WINDIR", r"C:\Windows"),
            ("LOCALAPPDATA", r"C:\Users\A\AppData\Local"),
        ]));
        assert_eq!(fonts[0], PathBuf::from(r"C:\Windows\Fonts"));
        assert!(
            fonts
                .iter()
                .any(|path| path.ends_with("Microsoft/Windows/Fonts")
                    || path.to_string_lossy().contains(r"Microsoft\Windows\Fonts"))
        );
    }
}
