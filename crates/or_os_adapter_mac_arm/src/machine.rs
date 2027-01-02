//! Pure machine-profile snapshot and planner for macOS Apple Silicon hosts.
//!
//! The Debian planner parses `/proc/cpuinfo` and `/dev/dri`, neither of which
//! exists on macOS. This mirror takes a [`MacSnapshot`] built from `sysctl`
//! (`machdep.cpu.brand_string`, `hw.memsize`, `hw.ncpu`,
//! `hw.perflevel0.physicalcpu`, `hw.perflevel1.physicalcpu`) plus environment
//! and the runtime encoder/wgpu probe tables, and returns the same
//! `or_platform::MachineProfile` without changing that contract.

use std::collections::BTreeMap;

use or_platform::{
    CpuProfile, EncodeSelection, EncoderProbeEntry, EncoderProbeTable, GpuProfile, GpuVendor,
    MachineEnvironment, MachineOverrides, MachineProfile, RenderSelection, ThreadBudgets,
    WgpuAdapterInfo, WgpuAdapterSnapshot,
};

/// Raw facts read from the host (pure input; tests feed synthetic values).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MacSnapshot {
    pub model_name: String,
    pub logical_cores: Option<u32>,
    pub physical_cores: Option<u32>,
    pub performance_cores: Option<u32>,
    pub efficiency_cores: Option<u32>,
    pub memory_bytes: u64,
    pub os_version: String,
    pub kernel: String,
    pub session_type: String,
    pub gui_session: bool,
    pub env: BTreeMap<String, String>,
    pub data_home_writable: bool,
    pub cache_home_writable: bool,
}

pub(crate) fn parse_cpu(snapshot: &MacSnapshot) -> CpuProfile {
    let logical = snapshot
        .logical_cores
        .filter(|count| *count > 0)
        .unwrap_or(1);
    let physical = snapshot
        .physical_cores
        .filter(|count| *count > 0)
        .unwrap_or(logical);
    CpuProfile {
        vendor_id: "Apple".to_owned(),
        model_name: snapshot.model_name.clone(),
        physical_cores: physical,
        logical_cores: logical,
        performance_cores: snapshot.performance_cores.filter(|count| *count > 0),
        efficiency_cores: snapshot.efficiency_cores.filter(|count| *count > 0),
        simd: vec!["neon".to_owned()],
        memory_bytes: snapshot.memory_bytes,
    }
}

/// Apple Silicon exposes one integrated GPU through Metal; the wgpu adapter
/// snapshot (not this function) names it, so this only builds the profile row
/// when the snapshot carries a GPU adapter.
pub(crate) fn parse_gpus(wgpu: &WgpuAdapterSnapshot) -> Vec<GpuProfile> {
    wgpu.adapters
        .iter()
        .filter(|adapter| !adapter_is_software(adapter))
        .map(|adapter| {
            let vendor = vendor_from_u32(adapter.vendor_id);
            GpuProfile {
                node: format!("metal{}", adapter.index),
                vendor,
                vendor_id: adapter
                    .vendor_id
                    .map(|id| format!("0x{id:04x}"))
                    .unwrap_or_default(),
                device_id: adapter
                    .device_id
                    .map(|id| format!("0x{id:04x}"))
                    .unwrap_or_default(),
                name: adapter.name.clone(),
                driver: if adapter.driver.is_empty() {
                    "Metal".to_owned()
                } else {
                    adapter.driver.clone()
                },
                pci_bdf: None,
                accessible_rw: true,
                discrete: false,
            }
        })
        .collect()
}

fn vendor_from_u32(value: Option<u32>) -> GpuVendor {
    match value
        .map(|id| format!("{id:04x}").to_ascii_lowercase())
        .as_deref()
    {
        Some("8086") => GpuVendor::Intel,
        Some("1002") => GpuVendor::Amd,
        Some("10de") => GpuVendor::Nvidia,
        _ => GpuVendor::Other,
    }
}

fn adapter_is_software(adapter: &WgpuAdapterInfo) -> bool {
    let name = adapter.name.to_ascii_lowercase();
    adapter.device_type.eq_ignore_ascii_case("cpu")
        || name.contains("software")
        || name.contains("swiftshader")
}

fn backend_rank(backend: &str) -> i32 {
    match backend.to_ascii_lowercase().as_str() {
        "metal" => 5,
        "vulkan" | "dx12" => 4,
        "gles" | "gl" => 2,
        _ => 0,
    }
}

pub(crate) fn plan_render(
    wgpu: &WgpuAdapterSnapshot,
    render_override: Option<&str>,
    warnings: &mut Vec<String>,
) -> RenderSelection {
    let refined = match render_override {
        Some(requested) => wgpu.adapters.iter().find(|adapter| {
            adapter.index.to_string() == requested
                || adapter
                    .name
                    .to_ascii_lowercase()
                    .contains(&requested.to_ascii_lowercase())
        }),
        None => None,
    };
    if render_override.is_some() && refined.is_none() {
        warnings.push(format!(
            "OR_RENDER_GPU={} did not match any wgpu adapter; using the measured render adapter",
            render_override.unwrap_or_default()
        ));
    }
    let chosen = refined.or_else(|| {
        wgpu.adapters.iter().max_by_key(|adapter| {
            let device_score = match adapter.device_type.to_ascii_lowercase().as_str() {
                "discretegpu" | "discrete" => 40,
                "integratedgpu" | "integrated" => 20,
                "virtualgpu" | "virtual" => 10,
                _ => 0,
            };
            if adapter_is_software(adapter) {
                device_score - 100 + backend_rank(&adapter.backend)
            } else {
                device_score + backend_rank(&adapter.backend)
            }
        })
    });
    let Some(adapter) = chosen else {
        warnings.push(
            "no wgpu adapter was found; preview/export render uses the CPU software path"
                .to_owned(),
        );
        return RenderSelection {
            adapter_index: None,
            adapter_name: "llvmpipe".to_owned(),
            backend: "software".to_owned(),
            device_type: "cpu".to_owned(),
            driver: String::new(),
            pci_bdf: None,
            software_fallback: true,
            reason: "no wgpu adapter available".to_owned(),
        };
    };
    let software = adapter_is_software(adapter);
    RenderSelection {
        adapter_index: Some(u32::try_from(adapter.index).unwrap_or(u32::MAX)),
        adapter_name: adapter.name.clone(),
        backend: adapter.backend.clone(),
        device_type: adapter.device_type.clone(),
        driver: adapter.driver.clone(),
        pci_bdf: None,
        software_fallback: software,
        reason: if software {
            "only a software adapter was available".to_owned()
        } else if refined.is_some() {
            "pinned by OR_RENDER_GPU".to_owned()
        } else {
            "Metal adapter on integrated Apple Silicon GPU".to_owned()
        },
    }
}

fn hardware_encoder(name: &str) -> bool {
    name.contains("_videotoolbox")
        || name.contains("_vaapi")
        || name.contains("_nvenc")
        || name.contains("_qsv")
        || name.contains("_amf")
        || name.contains("_mf")
}

fn software_fallback_for(codec: &str) -> &'static str {
    match codec {
        "h264" => "libx264",
        "hevc" => "libx265",
        "vp9" => "libvpx-vp9",
        "av1" => "libsvtav1",
        _ => "libx264",
    }
}

fn resolve_software_encoder(
    codec: &str,
    bit_depth: u8,
    fallback: &str,
    entries: &[EncoderProbeEntry],
) -> Option<String> {
    let mut candidates = vec![fallback];
    if codec == "av1" {
        candidates.push("libaom-av1");
    }
    for name in candidates {
        let Some(entry) = entries.iter().find(|entry| entry.encoder == name) else {
            continue;
        };
        if entry.codec != codec || !entry.present || hardware_encoder(&entry.encoder) {
            continue;
        }
        let opens = if bit_depth >= 10 {
            entry.opens_10bit
        } else {
            entry.opens_8bit
        };
        if opens {
            return Some(entry.encoder.clone());
        }
    }
    None
}

fn software_unavailable_note(codec: &str, bit_depth: u8, fallback: &str) -> String {
    match codec {
        "h264" => format!(
            "{fallback} is not linked in this LGPL FFmpeg build (unavailable); \
             export WebM (VP9) or HEVC instead"
        ),
        "av1" => format!(
            "{fallback} / libaom-av1 are not linked in this FFmpeg build (unavailable); \
             export formats reports AV1 unavailable"
        ),
        "vp9" => format!(
            "{fallback} does not support {bit_depth}-bit in this FFmpeg build (unavailable)"
        ),
        _ => format!(
            "{fallback} is not available for {codec} {bit_depth}-bit in this FFmpeg build (unavailable)"
        ),
    }
}

/// Plans one codec/bit-depth lane: the first usable VideoToolbox entry, or the
/// software fallback if the build carries one.
#[allow(clippy::too_many_arguments)]
pub(crate) fn plan_encode_selection(
    codec: &str,
    bit_depth: u8,
    entries: &[EncoderProbeEntry],
    encode_override: Option<&str>,
    disable_hardware: bool,
    warnings: &mut Vec<String>,
) -> EncodeSelection {
    let fallback = software_fallback_for(codec);
    if disable_hardware {
        let resolved = resolve_software_encoder(codec, bit_depth, fallback, entries);
        let unavailable = resolved.is_none();
        let note = if unavailable {
            format!(
                "hardware encode disabled by OR_DISABLE_HW_ENCODE=1; {}",
                software_unavailable_note(codec, bit_depth, fallback)
            )
        } else {
            "hardware encode disabled by OR_DISABLE_HW_ENCODE=1".to_owned()
        };
        return EncodeSelection {
            codec: codec.to_owned(),
            bit_depth,
            encoder: resolved,
            hardware: false,
            software: !unavailable,
            device: None,
            software_fallback: fallback.to_owned(),
            note: Some(note),
        };
    }
    let mut hardware_entries: Vec<&EncoderProbeEntry> = entries
        .iter()
        .filter(|entry| entry.codec == codec && entry.present && hardware_encoder(&entry.encoder))
        .filter(|entry| {
            if bit_depth >= 10 {
                entry.opens_10bit
            } else {
                entry.opens_8bit
            }
        })
        .collect();
    if let Some(wanted) = encode_override {
        let wanted_lower = wanted.to_ascii_lowercase();
        let before = hardware_entries.len();
        hardware_entries.retain(|entry| {
            entry.encoder.to_ascii_lowercase().contains(&wanted_lower)
                || entry
                    .vendor
                    .map(|vendor| vendor.as_str().contains(&wanted_lower))
                    .unwrap_or(false)
        });
        if before == 0 || hardware_entries.is_empty() {
            warnings.push(format!(
                "OR_ENCODE_DEVICE={wanted} did not match a usable {codec} {bit_depth}-bit hardware encoder; using software {fallback}"
            ));
        }
    }
    hardware_entries
        .sort_by_key(|entry| std::cmp::Reverse((entry.max_dimension, entry.encoder.clone())));
    if let Some(entry) = hardware_entries.first() {
        return EncodeSelection {
            codec: codec.to_owned(),
            bit_depth,
            encoder: Some(entry.encoder.clone()),
            hardware: true,
            software: false,
            device: entry.device.clone(),
            software_fallback: fallback.to_owned(),
            note: None,
        };
    }
    let resolved = resolve_software_encoder(codec, bit_depth, fallback, entries);
    let unavailable = resolved.is_none();
    let note = if unavailable {
        Some(software_unavailable_note(codec, bit_depth, fallback))
    } else if codec == "h264" && bit_depth >= 10 {
        let hevc_10 = entries.iter().any(|entry| {
            entry.codec == "hevc"
                && entry.present
                && hardware_encoder(&entry.encoder)
                && entry.opens_10bit
        });
        let suggestion = if hevc_10 {
            "; use H.265/HEVC 10-bit for GPU encoding (hevc_videotoolbox)"
        } else {
            ""
        };
        Some(format!(
            "no 10-bit H.264 profile on this host — {fallback} encodes 10-bit on the CPU (about 1.5x slower){suggestion}"
        ))
    } else if entries
        .iter()
        .any(|entry| entry.codec == codec && entry.present)
    {
        Some(format!(
            "no usable {codec} {bit_depth}-bit hardware encoder on this host; using software {fallback}"
        ))
    } else {
        Some(format!(
            "no {codec} hardware encoder found; using software {fallback}"
        ))
    };
    EncodeSelection {
        codec: codec.to_owned(),
        bit_depth,
        encoder: resolved,
        hardware: false,
        software: !unavailable,
        device: None,
        software_fallback: fallback.to_owned(),
        note,
    }
}

pub(crate) fn plan_threads(cpu: &CpuProfile) -> ThreadBudgets {
    let logical = cpu.logical_cores.max(1) as usize;
    let physical = cpu.physical_cores.max(1) as usize;
    let perf = cpu
        .performance_cores
        .map(|count| count as usize)
        .filter(|count| *count > 0)
        .unwrap_or(physical);
    // Apple Silicon: P-cores are the latency-sensitive pool; the 8-thread cap
    // matches the Linux planner so preview/export budgets stay comparable.
    let decode = logical.clamp(1, 8);
    ThreadBudgets {
        decode: decode as u32,
        preview_decode: decode as u32,
        swscale: logical.clamp(1, 8) as u32,
        png_workers: logical.clamp(1, 8) as u32,
        audio_predecode: logical.clamp(1, 16) as u32,
        libx264: (perf * 2).clamp(1, logical) as u32,
        libvpx: logical.clamp(1, 16) as u32,
    }
}

fn parse_override_flag(value: Option<&String>) -> bool {
    value.is_some_and(|raw| {
        let trimmed = raw.trim();
        trimmed == "1"
            || trimmed.eq_ignore_ascii_case("true")
            || trimmed.eq_ignore_ascii_case("yes")
    })
}

pub(crate) fn plan_environment(snapshot: &MacSnapshot, gpus: &[GpuProfile]) -> MachineEnvironment {
    let display_server = if snapshot.gui_session {
        "quartz".to_owned()
    } else {
        "headless".to_owned()
    };
    MachineEnvironment {
        os_id: "macos".to_owned(),
        os_pretty_name: format!("macOS {}", snapshot.os_version.trim())
            .trim()
            .to_owned(),
        os_version_id: snapshot.os_version.trim().to_owned(),
        kernel: snapshot.kernel.clone(),
        session_type: snapshot.session_type.clone(),
        display_server,
        desktop_env: "aqua".to_owned(),
        toolkit_hint: "appkit".to_owned(),
        portal_available: false,
        xdg_open_present: true,
        flatpak: false,
        sandbox: false,
        flatpak_id: None,
        dri_accessible: gpus.iter().any(|gpu| gpu.accessible_rw),
        data_home_writable: snapshot.data_home_writable,
        cache_home_writable: snapshot.cache_home_writable,
        app_tree_read_only: false,
    }
}

/// Builds the frozen machine profile for a macOS Apple Silicon host.
#[allow(clippy::too_many_arguments)]
pub fn plan_machine_profile(
    adapter_id: &str,
    snapshot: &MacSnapshot,
    encoders: &EncoderProbeTable,
    wgpu: &WgpuAdapterSnapshot,
) -> MachineProfile {
    let cpu = parse_cpu(snapshot);
    let gpus = parse_gpus(wgpu);
    let render_gpu = snapshot
        .env
        .get("OR_RENDER_GPU")
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let encode_device = snapshot
        .env
        .get("OR_ENCODE_DEVICE")
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let disable_hw = parse_override_flag(snapshot.env.get("OR_DISABLE_HW_ENCODE"));
    let profile_debug = parse_override_flag(snapshot.env.get("OR_PROFILE_DEBUG"));
    let overrides = MachineOverrides {
        render_gpu: render_gpu.clone(),
        encode_device: encode_device.clone(),
        disable_hw_encode: disable_hw,
        profile_debug,
        active: {
            let mut active = Vec::new();
            if let Some(value) = &render_gpu {
                active.push(format!("OR_RENDER_GPU={value}"));
            }
            if let Some(value) = &encode_device {
                active.push(format!("OR_ENCODE_DEVICE={value}"));
            }
            if disable_hw {
                active.push("OR_DISABLE_HW_ENCODE=1".to_owned());
            }
            if profile_debug {
                active.push("OR_PROFILE_DEBUG=1".to_owned());
            }
            active
        },
    };
    let mut warnings = Vec::new();
    if wgpu.adapters.is_empty() {
        warnings.push(
            "no Metal adapter was reported by wgpu; preview/export render uses the CPU software path"
                .to_owned(),
        );
    }
    let environment = plan_environment(snapshot, &gpus);
    if !environment.data_home_writable || !environment.cache_home_writable {
        warnings.push(
            "the macOS data or cache folder is not writable; caches or settings may fail"
                .to_owned(),
        );
    }
    let render = plan_render(wgpu, render_gpu.as_deref(), &mut warnings);
    let selections = plan_encode_selections(
        &encoders.entries,
        encode_device.as_deref(),
        disable_hw,
        &mut warnings,
    );
    let threads = plan_threads(&cpu);
    let fingerprint = format!(
        "{:08x}",
        fnv1a(&format!(
            "{}|{}|{}|{}",
            cpu.model_name, render.adapter_name, render.backend, environment.os_pretty_name
        ))
    );
    MachineProfile {
        adapter_id: adapter_id.to_owned(),
        cpu,
        gpus,
        render,
        encoders: selections,
        threads,
        environment,
        overrides,
        warnings,
        fingerprint,
    }
}

pub(crate) fn plan_encode_selections(
    entries: &[EncoderProbeEntry],
    encode_device: Option<&str>,
    disable_hw: bool,
    warnings: &mut Vec<String>,
) -> Vec<EncodeSelection> {
    let mut selections = Vec::new();
    for (codec, bit_depth) in [
        ("h264", 8u8),
        ("h264", 10u8),
        ("hevc", 8u8),
        ("hevc", 10u8),
        ("vp9", 8u8),
        ("vp9", 10u8),
        ("av1", 8u8),
        ("av1", 10u8),
    ] {
        selections.push(plan_encode_selection(
            codec,
            bit_depth,
            entries,
            encode_device,
            disable_hw,
            warnings,
        ));
    }
    selections
}

fn fnv1a(text: &str) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for byte in text.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

/// Runs `sysctl -n <key>` and trims the answer. The live snapshot is taken
/// once at startup; a missing key is simply absent, never a panic.
fn sysctl(key: &str) -> Option<String> {
    let output = std::process::Command::new("/usr/sbin/sysctl")
        .args(["-n", key])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!text.is_empty()).then_some(text)
}

fn sysctl_u32(key: &str) -> Option<u32> {
    sysctl(key).and_then(|value| value.parse::<u32>().ok())
}

/// Collects the raw macOS host facts from `sysctl`, `sw_vers`, `uname` and the
/// environment. Called once per process through `machine_profile_or_init`.
pub(crate) fn live_snapshot() -> MacSnapshot {
    let mut env = BTreeMap::new();
    for key in [
        "OR_RENDER_GPU",
        "OR_ENCODE_DEVICE",
        "OR_DISABLE_HW_ENCODE",
        "OR_PROFILE_DEBUG",
        "OR_DATA_ROOT",
        "OR_CACHE_ROOT",
        "TMPDIR",
        "HOME",
    ] {
        if let Ok(value) = std::env::var(key)
            && !value.is_empty()
        {
            env.insert(key.to_owned(), value);
        }
    }
    let os_version = std::process::Command::new("/usr/bin/sw_vers")
        .arg("-productVersion")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "unknown".to_owned());
    let kernel = sysctl("kern.osrelease")
        .map(|release| format!("Darwin {release}"))
        .unwrap_or_else(|| "Darwin".to_owned());
    // A GUI login session owns /dev/console; a bare SSH session does not.
    let console_owner = std::process::Command::new("/usr/bin/stat")
        .args(["-f", "%Su", "/dev/console"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .unwrap_or_default();
    let current_user = std::env::var("USER").unwrap_or_default();
    let gui_session = !console_owner.is_empty()
        && console_owner != "root"
        && console_owner != "loginwindow"
        && (current_user.is_empty() || console_owner == current_user);
    let paths = crate::paths::resolve(|key| std::env::var_os(key));
    let custom_data_root = std::env::var_os("OR_DATA_ROOT")
        .filter(|value| !value.is_empty())
        .and_then(|value| std::path::PathBuf::from(value).is_absolute().then_some(()))
        .is_some();
    let custom_cache_root = std::env::var_os("OR_CACHE_ROOT")
        .filter(|value| !value.is_empty())
        .and_then(|value| std::path::PathBuf::from(value).is_absolute().then_some(()))
        .is_some();
    let app_data = crate::paths::app_data_root_from(&paths, custom_data_root);
    let app_cache = crate::paths::app_cache_root_from(&paths, custom_cache_root);
    MacSnapshot {
        model_name: sysctl("machdep.cpu.brand_string")
            .unwrap_or_else(|| "Apple Silicon".to_owned()),
        logical_cores: sysctl_u32("hw.ncpu"),
        physical_cores: sysctl_u32("hw.physicalcpu"),
        performance_cores: sysctl_u32("hw.perflevel0.physicalcpu"),
        efficiency_cores: sysctl_u32("hw.perflevel1.physicalcpu"),
        memory_bytes: sysctl("hw.memsize")
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(0),
        os_version,
        kernel,
        session_type: if gui_session {
            "gui".to_owned()
        } else {
            "ssh".to_owned()
        },
        gui_session,
        env,
        data_home_writable: directory_writable(app_data.as_deref()),
        cache_home_writable: directory_writable(app_cache.as_deref()),
    }
}

fn directory_writable(path: Option<&std::path::Path>) -> bool {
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

#[cfg(test)]
mod tests {
    use super::*;
    use or_platform::EncoderProbeEntry;

    fn entry(
        codec: &str,
        encoder: &str,
        opens_8bit: bool,
        opens_10bit: bool,
        max: u32,
    ) -> EncoderProbeEntry {
        EncoderProbeEntry {
            encoder: encoder.to_owned(),
            codec: codec.to_owned(),
            vendor: None,
            device: None,
            present: true,
            opens_8bit,
            opens_10bit,
            max_dimension: max,
            hardware: encoder.contains("_videotoolbox")
                || encoder.contains("_vaapi")
                || encoder.contains("_nvenc")
                || encoder.contains("_qsv")
                || encoder.contains("_amf"),
        }
    }

    fn m5_snapshot() -> MacSnapshot {
        MacSnapshot {
            model_name: "Apple M5".to_owned(),
            logical_cores: Some(10),
            physical_cores: Some(10),
            performance_cores: Some(4),
            efficiency_cores: Some(6),
            memory_bytes: 17_179_869_184,
            os_version: "27.2.1".to_owned(),
            kernel: "Darwin 27.2.0".to_owned(),
            session_type: "gui".to_owned(),
            gui_session: true,
            env: BTreeMap::new(),
            data_home_writable: true,
            cache_home_writable: true,
        }
    }

    fn metal_snapshot() -> WgpuAdapterSnapshot {
        WgpuAdapterSnapshot {
            adapters: vec![WgpuAdapterInfo {
                index: 0,
                name: "Apple M5".to_owned(),
                backend: "metal".to_owned(),
                device_type: "integrated".to_owned(),
                driver: String::new(),
                driver_info: String::new(),
                vendor_id: Some(0x106b),
                device_id: Some(0x0),
            }],
        }
    }

    #[test]
    fn m5_profile_parses_apple_silicon_topology_and_picks_metal() {
        let snapshot = m5_snapshot();
        let profile = plan_machine_profile(
            "mac-arm",
            &snapshot,
            &EncoderProbeTable::default(),
            &metal_snapshot(),
        );
        assert_eq!(profile.adapter_id, "mac-arm");
        assert_eq!(profile.cpu.model_name, "Apple M5");
        assert_eq!(profile.cpu.logical_cores, 10);
        assert_eq!(profile.cpu.performance_cores, Some(4));
        assert_eq!(profile.cpu.efficiency_cores, Some(6));
        assert_eq!(profile.cpu.memory_bytes, 17_179_869_184);
        assert_eq!(profile.render.backend, "metal");
        assert_eq!(profile.render.adapter_name, "Apple M5");
        assert!(!profile.render.software_fallback);
        assert_eq!(profile.environment.os_pretty_name, "macOS 27.2.1");
        assert_eq!(profile.environment.display_server, "quartz");
        assert_eq!(profile.gpus.len(), 1);
        assert_eq!(profile.gpus[0].vendor, GpuVendor::Other);
    }

    #[test]
    fn videotoolbox_wins_8bit_and_10bit_hevc_while_h264_10bit_falls_back() {
        let entries = vec![
            entry("h264", "h264_videotoolbox", true, false, 4096),
            entry("hevc", "hevc_videotoolbox", true, true, 8192),
            entry("vp9", "libvpx-vp9", true, true, 0),
        ];
        let mut warnings = Vec::new();
        let selections = plan_encode_selections(&entries, None, false, &mut warnings);
        let lane = |codec: &str, depth: u8| {
            selections
                .iter()
                .find(|selection| selection.codec == codec && selection.bit_depth == depth)
                .expect("lane")
                .clone()
        };
        let h264_8 = lane("h264", 8);
        assert_eq!(h264_8.encoder.as_deref(), Some("h264_videotoolbox"));
        assert!(h264_8.hardware);
        // No libx264 in the LGPL bundle: the 10-bit lane has no encoder and says so.
        let h264_10 = lane("h264", 10);
        assert_eq!(h264_10.encoder, None);
        assert!(h264_10.note.as_deref().unwrap_or_default().contains("WebM"));
        let hevc_10 = lane("hevc", 10);
        assert_eq!(hevc_10.encoder.as_deref(), Some("hevc_videotoolbox"));
        assert!(hevc_10.hardware);
        let vp9 = lane("vp9", 8);
        assert_eq!(vp9.encoder.as_deref(), Some("libvpx-vp9"));
        assert!(!vp9.hardware);
    }

    #[test]
    fn a_missing_h264_videotoolbox_falls_back_or_explains_the_lgpl_bundle() {
        let entries = vec![
            entry("h264", "h264_videotoolbox", false, false, 4096),
            entry("hevc", "hevc_videotoolbox", true, true, 8192),
        ];
        let mut warnings = Vec::new();
        let selections = plan_encode_selections(&entries, None, false, &mut warnings);
        let h264 = selections
            .iter()
            .find(|selection| selection.codec == "h264" && selection.bit_depth == 8)
            .unwrap();
        assert_eq!(h264.encoder, None);
        assert!(!h264.software);
        assert!(h264.note.as_deref().unwrap_or_default().contains("LGPL"));
    }

    #[test]
    fn disable_hw_encode_uses_the_software_lane_when_present() {
        let entries = vec![
            entry("h264", "h264_videotoolbox", true, false, 4096),
            entry("h264", "libx264", true, true, 0),
        ];
        let mut warnings = Vec::new();
        let selections = plan_encode_selections(&entries, None, true, &mut warnings);
        let h264 = selections
            .iter()
            .find(|selection| selection.codec == "h264" && selection.bit_depth == 8)
            .unwrap();
        assert_eq!(h264.encoder.as_deref(), Some("libx264"));
        assert!(h264.software);
    }

    #[test]
    fn thread_budget_bounds_the_m5_cores() {
        let cpu = parse_cpu(&m5_snapshot());
        let threads = plan_threads(&cpu);
        assert_eq!(threads.decode, 8);
        assert_eq!(threads.audio_predecode, 10);
        assert_eq!(threads.libvpx, 10);
        assert!(threads.libx264 >= 1);
    }
}
