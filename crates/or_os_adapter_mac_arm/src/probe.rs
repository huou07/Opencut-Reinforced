//! macOS Apple Silicon probe helpers: encoder candidate lists, loaded-library
//! lookup through the dyld image table, VPN interface discovery through
//! `ifconfig`, system font directories and the optional-tool search folders.
//!
//! Candidate lists are static metadata; whether an encoder or GPU actually
//! opens is always probed at runtime by `or_media`/`or_render`. Nothing here
//! reads `/proc`, `/dev/dri` or `LD_LIBRARY_PATH`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// H.264 candidates on Apple Silicon: VideoToolbox first, then the software
/// encoder if a build happens to carry it (the LGPL macOS bundle does not).
pub(crate) const H264_ENCODER_CANDIDATES: &[&str] = &["h264_videotoolbox", "libx264"];
/// HEVC candidates: VideoToolbox (8-bit NV12, 10-bit P010) then libx265.
pub(crate) const HEVC_ENCODER_CANDIDATES: &[&str] = &["hevc_videotoolbox", "libx265"];
/// AV1 candidates: the Apple silicon VideoToolbox has no AV1 encoder and the
/// LGPL macOS bundle carries no libsvtav1; the probe reports it unavailable.
pub(crate) const AV1_ENCODER_CANDIDATES: &[&str] = &["libsvtav1", "libaom-av1"];

/// Developer-only loader overrides. `DYLD_LIBRARY_PATH` is what a direct
/// `cargo test` sees; SIP strips it from protected executables, which is why
/// the packaged bundle relies on `@loader_path` rpaths instead. Neither list
/// contains `/opt/homebrew` or `/usr/local`: those are optional tools, never
/// runtime link dependencies.
pub(crate) fn dynamic_library_search_paths(env: impl Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for key in ["DYLD_LIBRARY_PATH", "DYLD_FALLBACK_LIBRARY_PATH"] {
        let Some(raw) = env(key).filter(|value| !value.is_empty()) else {
            continue;
        };
        for path in std::env::split_paths(&raw) {
            if !path.as_os_str().is_empty() && !paths.contains(&path) {
                paths.push(path);
            }
        }
    }
    paths
}

/// Where the packaged FFmpeg libraries sit relative to a binary.
///
/// A helper in `Contents/MacOS` finds the libraries in `Contents/Frameworks`;
/// the bridge inside `Contents/Frameworks/or_app_bridge.framework/Versions/A`
/// sits beside them (`@loader_path`).
pub(crate) fn packaged_library_dir(executable: &Path) -> Option<PathBuf> {
    let parent = executable.parent()?;
    if parent.file_name().and_then(|name| name.to_str()) == Some("MacOS") {
        return parent.parent().map(|contents| contents.join("Frameworks"));
    }
    Some(parent.to_path_buf())
}

/// The dyld image table: `_dyld_image_count` / `_dyld_get_image_name` are
/// always exported by libdyld on Darwin and return every loaded image's path in
/// load order. Off Darwin this crate is still compiled by a workspace-wide
/// `cargo test` on Linux, where those symbols do not exist; the function is
/// empty there because the adapter is never installed on another OS.
#[cfg(not(target_os = "macos"))]
fn dyld_image_paths() -> Vec<String> {
    Vec::new()
}

#[cfg(target_os = "macos")]
fn dyld_image_paths() -> Vec<String> {
    // SAFETY: `_dyld_image_count` takes no arguments and returns the current
    // image count; `_dyld_get_image_name(i)` for `i < count` returns a pointer
    // to a NUL-terminated path owned by dyld for the process lifetime. The
    // strings are copied out before returning, so no pointer outlives the call.
    unsafe extern "C" {
        fn _dyld_image_count() -> u32;
        fn _dyld_get_image_name(index: u32) -> *const std::ffi::c_char;
    }
    let mut paths = Vec::new();
    // SAFETY: as above; the index is bounded by the count dyld itself reported.
    unsafe {
        let count = _dyld_image_count();
        for index in 0..count {
            let name = _dyld_get_image_name(index);
            if name.is_null() {
                continue;
            }
            if let Ok(text) = std::ffi::CStr::from_ptr(name).to_str() {
                paths.push(text.to_owned());
            }
        }
    }
    paths
}

/// Finds a currently mapped library whose path contains `needle`.
///
/// The Linux adapter reads `/proc/self/maps`; macOS has no `/proc`, so this
/// walks the dyld image table instead. `needle` should be the name without the
/// version suffix (`libavutil`), because the dyld path is `libavutil.60.dylib`.
pub(crate) fn loaded_library_path(needle: &str) -> Option<String> {
    dyld_image_paths()
        .into_iter()
        .find(|path| path.contains(needle))
}

/// System font folders (discovery hints only; the shared renderer stays
/// bundled-fonts-only so layout metrics are identical on all hosts).
pub(crate) fn system_font_directories(home: Option<&Path>) -> Vec<PathBuf> {
    let mut directories = vec![
        PathBuf::from("/System/Library/Fonts"),
        PathBuf::from("/Library/Fonts"),
    ];
    if let Some(home) = home {
        directories.push(home.join("Library/Fonts"));
    }
    directories
}

/// Directories searched for a bare **optional tool** name (`say`, `afplay`,
/// `uv`, `git`, `curl`, `node`, an ACP harness). These are user-facing tools a
/// person may have installed anywhere; they are never runtime link
/// dependencies, which the bundle resolves through `@rpath` alone.
pub(crate) fn program_search_directories(home: Option<&Path>) -> Vec<PathBuf> {
    let mut directories = vec![
        PathBuf::from("/usr/bin"),
        PathBuf::from("/bin"),
        PathBuf::from("/usr/sbin"),
        PathBuf::from("/sbin"),
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/opt/homebrew/bin"),
    ];
    if let Some(home) = home {
        directories.push(home.join(".local/bin"));
    }
    directories
}

/// VPN interface IPv4 addresses from `ifconfig -a`.
///
/// macOS has no `ip(8)`; `ifconfig` is `/sbin/ifconfig`. Only explicitly named
/// VPN/tunnel interfaces count (`wg*`, `tun*`, `tailscale*`, `zt*`, `ipsec*`).
///
/// `utun*` is deliberately NOT accepted: every Mac has system `utun*`
/// interfaces (iCloud Private Relay, Handoff, AirDrop and the like) next to any
/// user VPN, and macOS gives them no name that says which is which. Treating
/// `utun*` as a VPN made the web host bind to an interface the user never chose
/// — on this Mac `utun4` carried a WireGuard address while `utun0-3` were system
/// tunnels. Remote access belongs behind a relay the user turns on (an explicit
/// `OR_WEB_BIND` address or a Linux `wg*`/`tun*` relay), so the default stays
/// loopback on macOS.
pub(crate) fn vpn_ipv4_addresses_in(text: &str) -> Vec<std::net::IpAddr> {
    use std::net::IpAddr;
    let mut addresses: Vec<IpAddr> = Vec::new();
    let mut current_interface: Option<String> = None;
    for line in text.lines() {
        if !line.starts_with(' ') && !line.starts_with('\t') {
            let name = line.split(':').next().unwrap_or_default().trim();
            current_interface = Some(name.to_owned());
            continue;
        }
        let Some(name) = current_interface.as_deref() else {
            continue;
        };
        let is_vpn = name.starts_with("tailscale")
            || name.starts_with("tun")
            || name.starts_with("wg")
            || name.starts_with("zt")
            || name.starts_with("ipsec");
        if !is_vpn {
            continue;
        }
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if tokens.first() != Some(&"inet") {
            continue;
        }
        let Some(ip) = tokens.get(1).and_then(|value| value.parse::<IpAddr>().ok()) else {
            continue;
        };
        let not_routable = match ip {
            IpAddr::V4(v4) => {
                v4.is_loopback()
                    || v4.is_unspecified()
                    || v4.is_multicast()
                    || v4.is_link_local()
                    || v4.is_broadcast()
            }
            IpAddr::V6(v6) => v6.is_loopback() || v6.is_unspecified() || v6.is_multicast(),
        };
        if not_routable {
            continue;
        }
        if !addresses.contains(&ip) {
            addresses.push(ip);
        }
    }
    addresses.sort_by_key(|address| address.to_string());
    addresses
}

pub(crate) fn vpn_ipv4_addresses() -> Vec<std::net::IpAddr> {
    let Ok(output) = std::process::Command::new("/sbin/ifconfig")
        .arg("-a")
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    vpn_ipv4_addresses_in(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoder_candidates_never_claim_vaapi_or_nvenc() {
        assert_eq!(H264_ENCODER_CANDIDATES, &["h264_videotoolbox", "libx264"]);
        assert_eq!(HEVC_ENCODER_CANDIDATES, &["hevc_videotoolbox", "libx265"]);
        for candidate in H264_ENCODER_CANDIDATES
            .iter()
            .chain(HEVC_ENCODER_CANDIDATES)
            .chain(AV1_ENCODER_CANDIDATES)
        {
            assert!(!candidate.contains("vaapi"), "{candidate}");
            assert!(!candidate.contains("nvenc"), "{candidate}");
            assert!(!candidate.contains("mf"), "{candidate}");
        }
    }

    #[test]
    fn loader_search_never_adds_homebrew_or_usr_local() {
        let paths = dynamic_library_search_paths(|key| match key {
            "DYLD_LIBRARY_PATH" => Some(OsString::from("/tmp/ffmpeg/lib:/opt/homebrew/lib")),
            "DYLD_FALLBACK_LIBRARY_PATH" => Some(OsString::from("/tmp/ffmpeg/lib")),
            _ => None,
        });
        assert_eq!(
            paths,
            vec![
                PathBuf::from("/tmp/ffmpeg/lib"),
                PathBuf::from("/opt/homebrew/lib")
            ]
        );
        assert!(dynamic_library_search_paths(|_| None).is_empty());
        // No default search path is invented from nothing.
        assert!(
            !dynamic_library_search_paths(|_| None)
                .iter()
                .any(|path| path.starts_with("/opt/homebrew") || path.starts_with("/usr/local"))
        );
    }

    #[test]
    fn packaged_library_dir_finds_the_frameworks_folder_beside_the_helpers() {
        assert_eq!(
            packaged_library_dir(Path::new(
                "/Applications/Opencut Reinforced.app/Contents/MacOS/or_app"
            )),
            Some(PathBuf::from(
                "/Applications/Opencut Reinforced.app/Contents/Frameworks"
            ))
        );
        assert_eq!(
            packaged_library_dir(Path::new(
                "/Applications/Opencut Reinforced.app/Contents/Frameworks/or_app_bridge.framework/Versions/A/or_app_bridge"
            )),
            Some(PathBuf::from(
                "/Applications/Opencut Reinforced.app/Contents/Frameworks/or_app_bridge.framework/Versions/A"
            ))
        );
    }

    #[test]
    fn program_search_directories_separate_optional_tools_from_link_deps() {
        let directories = program_search_directories(Some(Path::new("/Users/tester")));
        for expected in [
            PathBuf::from("/usr/bin"),
            PathBuf::from("/bin"),
            PathBuf::from("/usr/sbin"),
            PathBuf::from("/sbin"),
            PathBuf::from("/usr/local/bin"),
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/Users/tester/.local/bin"),
        ] {
            assert!(
                directories.contains(&expected),
                "missing {}",
                expected.display()
            );
        }
        // The same directories must not leak into the loader search paths.
        assert!(
            dynamic_library_search_paths(|_| None)
                .iter()
                .all(|path| !directories.contains(path))
        );
    }

    #[test]
    fn vpn_addresses_parse_macos_ifconfig_output() {
        let output = "\
lo0: flags=8049<UP,LOOPBACK,RUNNING,MULTICAST> mtu 16384
\tinet 127.0.0.1 netmask 0xff000000
en0: flags=8863<UP,BROADCAST,SMART,RUNNING,SIMPLEX,MULTICAST> mtu 1500
\tinet 192.168.1.20 netmask 0xffffff00 broadcast 192.168.1.255
utun3: flags=8051<UP,POINTOPOINT,RUNNING,MULTICAST> mtu 1380
\tinet 100.101.102.103 --> 100.101.102.103 netmask 0xffffffff
utun4: flags=8051<UP,POINTOPOINT,RUNNING,MULTICAST> mtu 1420
\tinet 10.8.0.3 --> 10.8.0.3 netmask 0xffffffff
tailscale0: flags=8051<UP,POINTOPOINT,RUNNING,MULTICAST> mtu 1280
\tinet 100.64.0.5 netmask 0xffffffff
wg0: flags=8051<UP,POINTOPOINT,RUNNING,MULTICAST> mtu 1420
\tinet 169.254.3.4 netmask 0xffffffff
tun9: flags=8051<UP,POINTOPOINT,RUNNING,MULTICAST> mtu 1500
\tinet 10.9.9.9 netmask 0xffffffff
";
        let addresses = vpn_ipv4_addresses_in(output);
        assert_eq!(
            addresses,
            vec![
                "10.9.9.9".parse::<std::net::IpAddr>().unwrap(),
                "100.64.0.5".parse::<std::net::IpAddr>().unwrap()
            ],
            "utun* (system tunnels), link-local wg addresses and the LAN must not be selected"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn loaded_library_path_reads_the_dyld_image_table() {
        // The test binary itself is always mapped; its path contains the
        // executable name the harness gives it. Asking for the path of this
        // process's own image proves the dyld walk works without needing FFmpeg.
        let executable = std::env::current_exe().expect("current executable");
        let name = executable
            .file_name()
            .and_then(|name| name.to_str())
            .expect("executable name");
        let loaded = loaded_library_path(name).expect("the current executable is mapped");
        assert!(
            Path::new(&loaded).ends_with(name) || loaded.contains(name),
            "{loaded} does not name {name}"
        );
        assert!(loaded_library_path("no-such-library-for-or").is_none());
    }
}
