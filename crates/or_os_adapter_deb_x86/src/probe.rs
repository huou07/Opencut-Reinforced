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

/// Directories searched for a bare **optional tool** name (`uv`, `espeak-ng`,
/// a shell, a companion, an ACP harness). These are user-facing tools a person
/// may have installed in a per-user installer folder (`~/.local/bin` for `uv`
/// and `pip --user`, `~/.cargo/bin`); they are never runtime link
/// dependencies, which the bundle resolves through `$ORIGIN` alone.
pub(crate) fn program_search_directories(home: Option<&Path>) -> Vec<PathBuf> {
    let mut directories = vec![
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/usr/bin"),
        PathBuf::from("/bin"),
    ];
    if let Some(home) = home {
        directories.push(home.join(".local/bin"));
        directories.push(home.join(".cargo/bin"));
    }
    directories
}

/// Reads the raw Linux snapshots the pure machine planner parses.
/// Called once per process through `or_platform::machine_profile_or_init`.
pub(crate) fn machine_snapshots() -> (or_platform::SysfsSnapshot, or_platform::EnvSnapshot) {
    use or_platform::{CpuInfoSnapshot, EnvSnapshot, SysfsSnapshot};
    use std::collections::BTreeMap;
    use std::path::Path;

    let cpuinfo = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let meminfo = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let topology = read_cpu_topology(Path::new("/sys/devices/system/cpu"));
    let dri_root = Path::new("/dev/dri");
    let dri_directory_present = dri_root.is_dir();
    let dri_nodes = drm_render_nodes_in(dri_root)
        .into_iter()
        .map(|path| read_dri_node(&path))
        .collect();
    let os_release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|text| format!("Linux {}", text.trim()))
        .unwrap_or_else(|_| format!("Linux {}", std::env::consts::OS));
    let flatpak_info = std::fs::read_to_string("/.flatpak-info").ok();
    let app_tree_read_only = flatpak_info.is_some();
    let sysfs = SysfsSnapshot {
        cpu: CpuInfoSnapshot { cpuinfo, meminfo },
        topology,
        dri_nodes,
        dri_directory_present,
        os_release,
        kernel,
        flatpak_info,
        app_tree_read_only,
    };

    let mut vars = BTreeMap::new();
    for key in [
        "WAYLAND_DISPLAY",
        "DISPLAY",
        "GDK_BACKEND",
        "XDG_SESSION_TYPE",
        "XDG_CURRENT_DESKTOP",
        "XDG_SESSION_DESKTOP",
        "QT_QPA_PLATFORMTHEME",
        "DBUS_SESSION_BUS_ADDRESS",
        "FLATPAK_ID",
        "XDG_DATA_HOME",
        "XDG_CACHE_HOME",
        "HOME",
        "OR_RENDER_GPU",
        "OR_ENCODE_DEVICE",
        "OR_DISABLE_HW_ENCODE",
        "OR_PROFILE_DEBUG",
    ] {
        if let Some(value) = std::env::var(key).ok().filter(|value| !value.is_empty()) {
            vars.insert(key.to_owned(), value);
        }
    }
    let home_dir = vars.get("HOME").map(PathBuf::from);
    let xdg_open_present = program_search_directories(home_dir.as_deref())
        .into_iter()
        .any(|directory| directory.join("xdg-open").is_file());
    let portal_available = vars
        .get("DBUS_SESSION_BUS_ADDRESS")
        .is_some_and(|value| !value.is_empty())
        && (Path::new("/usr/share/xdg-desktop-portal/portals").is_dir() || xdg_open_present);
    let data_home = vars.get("XDG_DATA_HOME").map(PathBuf::from).or_else(|| {
        vars.get("HOME")
            .map(|home| PathBuf::from(home).join(".local/share"))
    });
    let cache_home = vars.get("XDG_CACHE_HOME").map(PathBuf::from).or_else(|| {
        vars.get("HOME")
            .map(|home| PathBuf::from(home).join(".cache"))
    });
    let env = EnvSnapshot {
        vars,
        portal_available,
        xdg_open_present,
        data_home_writable: directory_writable(data_home.as_deref()),
        cache_home_writable: directory_writable(cache_home.as_deref()),
    };
    (sysfs, env)
}

fn directory_writable(path: Option<&Path>) -> bool {
    let Some(path) = path else {
        return false;
    };
    let mut candidate = Some(path);
    while let Some(current) = candidate {
        if let Ok(metadata) = std::fs::metadata(current) {
            if metadata.is_dir() {
                return !metadata.permissions().readonly();
            }
            return false;
        }
        candidate = current.parent();
    }
    false
}

fn read_cpu_topology(root: &Path) -> or_platform::CpuTopologySnapshot {
    let Ok(entries) = std::fs::read_dir(root) else {
        return or_platform::CpuTopologySnapshot::default();
    };
    let mut logical = 0usize;
    // core key -> (capacity, logical thread count)
    let mut cores: std::collections::BTreeMap<String, (u64, usize)> =
        std::collections::BTreeMap::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if !name.starts_with("cpu") || !name[3..].chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        logical += 1;
        let cpu = entry.path();
        let core_id = std::fs::read_to_string(cpu.join("topology/core_id"))
            .map(|value| value.trim().to_owned())
            .unwrap_or_else(|_| name.to_owned());
        let package = std::fs::read_to_string(cpu.join("topology/physical_package_id"))
            .map(|value| value.trim().to_owned())
            .unwrap_or_else(|_| "0".to_owned());
        let capacity = std::fs::read_to_string(cpu.join("cpu_capacity"))
            .ok()
            .and_then(|value| value.trim().parse::<u64>().ok())
            .unwrap_or(0);
        let slot = cores
            .entry(format!("{package}:{core_id}"))
            .or_insert((capacity, 0));
        slot.0 = capacity;
        slot.1 += 1;
    }
    let physical = cores.len();
    let mut capacity_buckets: std::collections::BTreeMap<u64, usize> =
        std::collections::BTreeMap::new();
    for (capacity, _threads) in cores.values() {
        *capacity_buckets.entry(*capacity).or_default() += 1;
    }
    let (performance_cores, efficiency_cores) =
        if capacity_buckets.len() > 1 && !capacity_buckets.contains_key(&0) {
            let mut counts: Vec<(u64, usize)> = capacity_buckets.into_iter().collect();
            counts.sort_by_key(|(capacity, _)| *capacity);
            let efficiency = counts.first().map(|(_, count)| *count);
            let performance = counts.last().map(|(_, count)| *count);
            (performance, efficiency)
        } else {
            // Kernels that expose equal `cpu_capacity` still describe a hybrid split
            // through SMT: P-cores are hyperthreaded, E-cores are single-threaded.
            let hyperthreaded = cores.values().filter(|(_, threads)| *threads > 1).count();
            let single = cores.values().filter(|(_, threads)| *threads == 1).count();
            if hyperthreaded > 0 && single > 0 {
                (Some(hyperthreaded), Some(single))
            } else {
                (None, None)
            }
        };
    or_platform::CpuTopologySnapshot {
        physical_cores: (physical > 0).then_some(physical),
        logical_cores: (logical > 0).then_some(logical),
        performance_cores,
        efficiency_cores,
    }
}

fn read_trimmed(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn read_dri_node(path: &Path) -> or_platform::DriNodeSnapshot {
    let node = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_owned();
    let sys = Path::new("/sys/class/drm").join(&node).join("device");
    let driver = std::fs::read_link(sys.join("driver"))
        .ok()
        .and_then(|target| {
            target
                .file_name()
                .and_then(|name| name.to_str())
                .map(str::to_owned)
        });
    let uevent = std::fs::read_to_string(sys.join("uevent")).unwrap_or_default();
    let pci_bdf = uevent.lines().find_map(|line| {
        line.strip_prefix("PCI_SLOT_NAME=")
            .map(|value| value.trim().to_owned())
    });
    let accessible_rw = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .is_ok();
    or_platform::DriNodeSnapshot {
        node,
        vendor_id: read_trimmed(&sys.join("vendor")),
        device_id: read_trimmed(&sys.join("device")),
        subsystem_vendor_id: read_trimmed(&sys.join("subsystem_vendor")),
        subsystem_device_id: read_trimmed(&sys.join("subsystem_device")),
        driver,
        pci_bdf,
        uevent,
        accessible_rw,
        discrete_hint: None,
    }
}
