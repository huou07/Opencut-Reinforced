//! Pure machine-profile snapshot and planner for Windows x86_64 hosts.
//!
//! The Linux planner parses `/proc/cpuinfo` and `/dev/dri`; macOS reads
//! `sysctl`. This mirror takes a [`WinSnapshot`] built from Win32 calls
//! (`GetLogicalProcessorInformationEx`, `GlobalMemoryStatusEx`, `RtlGetVersion`)
//! plus environment and the runtime encoder/wgpu probe tables, and returns the
//! same `or_platform::MachineProfile` without changing that contract.
//!
//! **Hybrid GPU:** the render adapter and the media encoder are planned
//! independently. A laptop with an NVIDIA/AMD dGPU next to an Intel iGPU renders
//! on the dGPU (discrete beats integrated) while the encoder lane may still
//! choose Intel Quick Sync (`h264_qsv`, 10-bit/4:2:2) when the probe says it
//! opens — the planner ranks encoders by what the probe proved on *this*
//! machine's hardware, never by the render adapter's vendor. The DXGI adapter
//! LUID the QSV/D3D11VA build needs is exposed per encoder as a hook.

use std::collections::BTreeMap;

use or_platform::{
    CpuProfile, EncodeSelection, EncoderProbeEntry, EncoderProbeTable, GpuProfile, GpuVendor,
    MachineEnvironment, MachineOverrides, MachineProfile, RenderSelection, ThreadBudgets,
    WgpuAdapterInfo, WgpuAdapterSnapshot,
};

/// Raw facts read from the host (pure input; tests feed synthetic values).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct WinSnapshot {
    pub cpu_model: String,
    pub cpu_vendor: String,
    pub logical_cores: Option<u32>,
    pub physical_cores: Option<u32>,
    pub performance_cores: Option<u32>,
    pub efficiency_cores: Option<u32>,
    pub memory_bytes: u64,
    pub os_version: String,
    pub os_build: u32,
    pub os_pretty: String,
    pub env: BTreeMap<String, String>,
    pub data_home_writable: bool,
    pub cache_home_writable: bool,
}

/// A DXGI adapter row for the render/media planner.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DxgiAdapter {
    pub luid: u64,
    pub description: String,
    pub vendor_id: u32,
    pub device_id: u32,
    pub dedicated_video_memory: u64,
    pub software: bool,
}

pub(crate) fn parse_cpu(snapshot: &WinSnapshot) -> CpuProfile {
    let logical = snapshot
        .logical_cores
        .filter(|count| *count > 0)
        .unwrap_or(1);
    let physical = snapshot
        .physical_cores
        .filter(|count| *count > 0)
        .unwrap_or(logical);
    CpuProfile {
        vendor_id: if snapshot.cpu_vendor.is_empty() {
            "GenuineIntel".to_owned()
        } else {
            snapshot.cpu_vendor.clone()
        },
        model_name: snapshot.cpu_model.clone(),
        physical_cores: physical,
        logical_cores: logical,
        performance_cores: snapshot.performance_cores.filter(|count| *count > 0),
        efficiency_cores: snapshot.efficiency_cores.filter(|count| *count > 0),
        simd: vec!["avx2".to_owned()],
        memory_bytes: snapshot.memory_bytes,
    }
}

/// Windows exposes every GPU through the wgpu adapter snapshot (DX12/Vulkan
/// enumeration). The DXGI LUID is unavailable from wgpu's `AdapterInfo`, so
/// the planner records the adapter index/name/vendor and the shared
/// `WgpuAdapterSnapshot` is the single source for render selection.
pub(crate) fn parse_gpus(wgpu: &WgpuAdapterSnapshot) -> Vec<GpuProfile> {
    wgpu.adapters
        .iter()
        .filter(|adapter| !adapter_is_software(adapter))
        .map(|adapter| {
            let vendor = vendor_from_u32(adapter.vendor_id);
            GpuProfile {
                node: format!("dxgi{}", adapter.index),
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
                    adapter.backend.clone()
                } else {
                    adapter.driver.clone()
                },
                pci_bdf: None,
                accessible_rw: true,
                discrete: adapter.device_type.eq_ignore_ascii_case("discrete")
                    || adapter.device_type.eq_ignore_ascii_case("discretegpu"),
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

pub(crate) fn adapter_is_software(adapter: &WgpuAdapterInfo) -> bool {
    let name = adapter.name.to_ascii_lowercase();
    adapter.device_type.eq_ignore_ascii_case("cpu")
        || name.contains("software")
        || name.contains("swiftshader")
        || name.contains("microsoft basic render")
        || name.contains("warp")
}

fn backend_rank(backend: &str) -> i32 {
    match backend.to_ascii_lowercase().as_str() {
        "dx12" => 5,
        "vulkan" => 4,
        "metal" => 5,
        "gles" | "gl" => 2,
        _ => 0,
    }
}

fn device_rank(device_type: &str) -> i32 {
    match device_type.to_ascii_lowercase().as_str() {
        "discretegpu" | "discrete" => 40,
        "integratedgpu" | "integrated" => 20,
        "virtualgpu" | "virtual" => 10,
        _ => 0,
    }
}

/// Why a `warp`/software adapter should not be picked while a hardware GPU is
/// present: the software rasterizer is the fallback, never a preference.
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
            if adapter_is_software(adapter) {
                device_rank(&adapter.device_type) - 100 + backend_rank(&adapter.backend)
            } else {
                device_rank(&adapter.device_type) + backend_rank(&adapter.backend)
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
            adapter_name: "warp".to_owned(),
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
            "only a software adapter (WARP/CPU) was available".to_owned()
        } else if refined.is_some() {
            "pinned by OR_RENDER_GPU".to_owned()
        } else if adapter.device_type.eq_ignore_ascii_case("discrete")
            || adapter.device_type.eq_ignore_ascii_case("discretegpu")
        {
            "discrete GPU (high performance) selected by the Windows planner".to_owned()
        } else if adapter.device_type.eq_ignore_ascii_case("integrated")
            || adapter.device_type.eq_ignore_ascii_case("integratedgpu")
        {
            "integrated GPU selected (the only hardware adapter)".to_owned()
        } else {
            "hardware adapter selected by the Windows planner".to_owned()
        },
    }
}

pub(crate) fn hardware_encoder(name: &str) -> bool {
    name.contains("_nvenc")
        || name.contains("_qsv")
        || name.contains("_amf")
        || name.contains("_videotoolbox")
        || name.contains("_vaapi")
}

/// `h264_mf`/`hevc_mf` are Media Foundation encoders whose hardware status is
/// decided by the probe (the software MFT exists on every Windows install), so
/// they are never counted as hardware from the name alone.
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
             export WebM (VP9) or HEVC/AV1 instead"
        ),
        "av1" => format!(
            "{fallback} / libaom-av1 are not linked in this FFmpeg build (unavailable); \
             export formats reports AV1 unavailable"
        ),
        _ => {
            format!("{fallback} is not available for {codec} {bit_depth}-bit in this FFmpeg build")
        }
    }
}

/// Plans one codec/bit-depth lane: the first hardware entry whose probe opened
/// at this bit depth (vendor preference order in the candidate list), or the
/// software fallback if the build carries one.
#[allow(clippy::too_many_arguments)]
pub(crate) fn plan_encode_selection(
    codec: &str,
    bit_depth: u8,
    entries: &[EncoderProbeEntry],
    encode_device: Option<&str>,
    disable_hw_encode: bool,
    warnings: &mut Vec<String>,
) -> EncodeSelection {
    let wants_device = encode_device.map(|device| device.trim().to_ascii_lowercase());
    let device_matches = |entry: &EncoderProbeEntry| -> bool {
        let Some(wanted) = wants_device.as_deref() else {
            return true;
        };
        if wanted.is_empty() {
            return true;
        }
        let matches_vendor = match wanted {
            "nvidia" | "cuda" => entry.encoder.contains("nvenc"),
            "intel" | "qsv" => entry.encoder.contains("qsv"),
            "amd" | "amf" => entry.encoder.contains("amf"),
            "mf" | "mediafoundation" => entry.encoder.contains("_mf"),
            _ => entry
                .device
                .as_deref()
                .is_some_and(|device| device.eq_ignore_ascii_case(wanted)),
        };
        matches_vendor
    };

    if !disable_hw_encode {
        for entry in entries {
            if entry.codec != codec || !entry.present || !hardware_encoder(&entry.encoder) {
                continue;
            }
            if !device_matches(entry) {
                continue;
            }
            let opens = if bit_depth >= 10 {
                entry.opens_10bit
            } else {
                entry.opens_8bit
            };
            if opens {
                return EncodeSelection {
                    codec: codec.to_owned(),
                    bit_depth,
                    encoder: Some(entry.encoder.clone()),
                    hardware: true,
                    software: false,
                    device: entry.device.clone(),
                    software_fallback: software_fallback_for(codec).to_owned(),
                    note: None,
                };
            }
        }
        // A hardware candidate that exists but did not open at this bit depth
        // is worth saying explicitly (e.g. `hevc_qsv` present, 10-bit refused).
        for entry in entries {
            if entry.codec == codec
                && entry.present
                && hardware_encoder(&entry.encoder)
                && device_matches(entry)
            {
                let opens = if bit_depth >= 10 {
                    entry.opens_10bit
                } else {
                    entry.opens_8bit
                };
                if !opens {
                    warnings.push(format!(
                        "{}: present but did not open for {bit_depth}-bit {}",
                        entry.encoder, codec
                    ));
                }
            }
        }
    }
    // Media Foundation is the Windows OS-wide safety net: when no vendor
    // hardware lane opened, an `*_mf` entry that opened (the software MFT on a
    // stock machine, hardware MFT only when the probe proved it) is the next
    // candidate — labelled hardware only if the probe said so.
    for entry in entries {
        if entry.codec == codec
            && entry.present
            && entry.encoder.ends_with("_mf")
            && device_matches(entry)
        {
            let opens = if bit_depth >= 10 {
                entry.opens_10bit
            } else {
                entry.opens_8bit
            };
            if opens {
                return EncodeSelection {
                    codec: codec.to_owned(),
                    bit_depth,
                    encoder: Some(entry.encoder.clone()),
                    hardware: entry.hardware,
                    software: !entry.hardware,
                    device: entry.device.clone(),
                    software_fallback: software_fallback_for(codec).to_owned(),
                    note: None,
                };
            }
        }
    }
    let fallback = software_fallback_for(codec);
    match resolve_software_encoder(codec, bit_depth, fallback, entries) {
        Some(name) => EncodeSelection {
            codec: codec.to_owned(),
            bit_depth,
            encoder: Some(name.clone()),
            hardware: false,
            software: true,
            device: None,
            software_fallback: name,
            note: None,
        },
        None => {
            let note = software_unavailable_note(codec, bit_depth, fallback);
            EncodeSelection {
                codec: codec.to_owned(),
                bit_depth,
                encoder: None,
                hardware: false,
                software: false,
                device: None,
                software_fallback: fallback.to_owned(),
                note: Some(note.clone()),
            }
        }
    }
}

fn parse_override_flag(value: Option<&String>) -> bool {
    matches!(
        value
            .map(|value| value.trim().to_ascii_lowercase())
            .as_deref(),
        Some("1" | "true" | "yes" | "on")
    )
}

/// Plans the encoder lanes for every codec/bit-depth pair the export surface
/// offers.
pub fn plan_encode_selections(
    entries: &[EncoderProbeEntry],
    encode_device: Option<&str>,
    disable_hw_encode: bool,
    warnings: &mut Vec<String>,
) -> Vec<EncodeSelection> {
    let mut lanes = Vec::new();
    for (codec, bit_depth) in [
        ("h264", 8),
        ("h264", 10),
        ("hevc", 8),
        ("hevc", 10),
        ("av1", 8),
        ("av1", 10),
        ("vp9", 8),
        ("vp9", 10),
    ] {
        if codec == "vp9" {
            // VP9 has no Windows hardware encoder in this LGPL bundle; the
            // software lane only.
            if let Some(entry) = entries
                .iter()
                .find(|entry| entry.encoder == "libvpx-vp9" && entry.present)
            {
                let opens = if bit_depth >= 10 {
                    entry.opens_10bit
                } else {
                    entry.opens_8bit
                };
                lanes.push(EncodeSelection {
                    codec: "vp9".to_owned(),
                    bit_depth,
                    encoder: opens.then(|| entry.encoder.clone()),
                    hardware: false,
                    software: opens,
                    device: None,
                    software_fallback: "libvpx-vp9".to_owned(),
                    note: (!opens)
                        .then(|| "libvpx-vp9 is not linked in this FFmpeg build".to_owned()),
                });
            }
            continue;
        }
        lanes.push(plan_encode_selection(
            codec,
            bit_depth,
            entries,
            encode_device,
            disable_hw_encode,
            warnings,
        ));
    }
    lanes
}

/// The media-profile encoder for a codec when the render adapter is a different
/// vendor (hybrid GPU): the planner prefers a hardware encoder that belongs to
/// **any** opening GPU on the host — Intel QSV on the iGPU when the dGPU renders
/// — because the FFmpeg probe opens each device independently of wgpu's render
/// choice.
pub fn media_encoder_for_hybrid(
    codec: &str,
    bit_depth: u8,
    entries: &[EncoderProbeEntry],
) -> Option<String> {
    entries
        .iter()
        .find(|entry| {
            entry.codec == codec
                && entry.present
                && hardware_encoder(&entry.encoder)
                && if bit_depth >= 10 {
                    entry.opens_10bit
                } else {
                    entry.opens_8bit
                }
        })
        .map(|entry| entry.encoder.clone())
}

/// Hook for the Bước 2 QSV/D3D11VA integration: the DXGI adapter LUID a media
/// encoder must be bound to when the render adapter is another GPU.
///
/// Returns `None` when the encoder does not need a DXGI adapter (software,
/// Media Foundation) or when no matching adapter row was supplied.
pub fn dxgi_adapter_luid_for_encoder(encoder: &str, adapters: &[DxgiAdapter]) -> Option<u64> {
    let matches = |adapter: &DxgiAdapter| -> bool {
        if adapter.software {
            return false;
        }
        if encoder.contains("qsv") {
            adapter.vendor_id == 0x8086
        } else if encoder.contains("nvenc") {
            adapter.vendor_id == 0x10de
        } else if encoder.contains("amf") {
            adapter.vendor_id == 0x1002
        } else if encoder.contains("_mf") || encoder.contains("d3d11") {
            true
        } else {
            false
        }
    };
    adapters
        .iter()
        .filter(|adapter| matches(adapter))
        .max_by_key(|adapter| adapter.dedicated_video_memory)
        .map(|adapter| adapter.luid)
}

/// `OR_DISABLE_HW_DECODE` is read once by `or_media`'s decode probe through the
/// shared environment snapshot; this helper only parses the snapshot value.
pub(crate) fn hardware_decode_disabled(env: &BTreeMap<String, String>) -> bool {
    parse_override_flag(env.get("OR_DISABLE_HW_DECODE"))
}

/// Builds the frozen profile from a snapshot and the probe tables.
pub fn plan_machine_profile(
    adapter_id: &str,
    snapshot: &WinSnapshot,
    encoders: &EncoderProbeTable,
    wgpu: &WgpuAdapterSnapshot,
) -> MachineProfile {
    let mut warnings = Vec::new();
    let cpu = parse_cpu(snapshot);
    let gpus = parse_gpus(wgpu);
    let render_gpu = snapshot
        .env
        .get("OR_RENDER_GPU")
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let render = plan_render(
        &wgpu_adapters_for_plan(wgpu),
        render_gpu.as_deref(),
        &mut warnings,
    );
    let encode_device = snapshot
        .env
        .get("OR_ENCODE_DEVICE")
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let disable_hw_encode = parse_override_flag(snapshot.env.get("OR_DISABLE_HW_ENCODE"));
    let encoders_selected = plan_encode_selections(
        &encoders.entries,
        encode_device.as_deref(),
        disable_hw_encode,
        &mut warnings,
    );
    let logical = cpu.logical_cores.max(1);
    let threads = ThreadBudgets {
        decode: logical.min(8),
        preview_decode: logical.min(8),
        swscale: logical.min(8),
        png_workers: logical.min(8),
        audio_predecode: logical.min(16),
        libx264: logical,
        libvpx: logical.min(16),
    };
    let mut active = Vec::new();
    if let Some(value) = snapshot
        .env
        .get("OR_RENDER_GPU")
        .filter(|v| !v.trim().is_empty())
    {
        active.push(format!("OR_RENDER_GPU={value}"));
    }
    if let Some(value) = snapshot
        .env
        .get("OR_ENCODE_DEVICE")
        .filter(|v| !v.trim().is_empty())
    {
        active.push(format!("OR_ENCODE_DEVICE={value}"));
    }
    if disable_hw_encode {
        active.push("OR_DISABLE_HW_ENCODE=1".to_owned());
    }
    if hardware_decode_disabled(&snapshot.env) {
        active.push("OR_DISABLE_HW_DECODE=1".to_owned());
    }
    if parse_override_flag(snapshot.env.get("OR_PROFILE_DEBUG")) {
        active.push("OR_PROFILE_DEBUG=1".to_owned());
    }
    let environment = MachineEnvironment {
        os_id: "windows".to_owned(),
        os_pretty_name: snapshot.os_pretty.clone(),
        os_version_id: snapshot.os_version.clone(),
        kernel: snapshot.os_version.clone(),
        session_type: snapshot.env.get("SESSIONNAME").cloned().unwrap_or_default(),
        display_server: "dwm".to_owned(),
        desktop_env: String::new(),
        toolkit_hint: "win32".to_owned(),
        portal_available: false,
        xdg_open_present: false,
        flatpak: false,
        sandbox: false,
        flatpak_id: None,
        dri_accessible: gpus.iter().any(|gpu| gpu.accessible_rw),
        data_home_writable: snapshot.data_home_writable,
        cache_home_writable: snapshot.cache_home_writable,
        app_tree_read_only: false,
    };
    let overrides = MachineOverrides {
        render_gpu: render_gpu.clone(),
        encode_device,
        disable_hw_encode,
        profile_debug: parse_override_flag(snapshot.env.get("OR_PROFILE_DEBUG")),
        active,
    };
    MachineProfile {
        adapter_id: adapter_id.to_owned(),
        cpu,
        gpus,
        render,
        encoders: encoders_selected,
        threads,
        environment,
        overrides,
        warnings,
        fingerprint: fingerprint(snapshot, wgpu),
    }
}

/// The wgpu adapter snapshot unchanged: the Windows planner ranks adapters
/// using `device_type` and `backend`, which `WgpuAdapterInfo` already carries.
fn wgpu_adapters_for_plan(wgpu: &WgpuAdapterSnapshot) -> WgpuAdapterSnapshot {
    wgpu.clone()
}

fn fingerprint(snapshot: &WinSnapshot, wgpu: &WgpuAdapterSnapshot) -> String {
    let mut text = String::new();
    text.push_str(&snapshot.cpu_model);
    text.push_str(&snapshot.os_version);
    for adapter in &wgpu.adapters {
        text.push_str(&adapter.name);
        text.push_str(&adapter.backend);
    }
    format!("win:{:08x}", fnv1a(&text))
}

fn fnv1a(text: &str) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for byte in text.as_bytes() {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

/// Reads the live Windows snapshot (Win32 calls; no WMI/COM).
pub fn live_snapshot() -> WinSnapshot {
    let mut env = BTreeMap::new();
    for (key, value) in std::env::vars() {
        if key.starts_with("OR_")
            || matches!(
                key.as_str(),
                "SESSIONNAME" | "USERPROFILE" | "LOCALAPPDATA" | "APPDATA" | "TEMP"
            )
        {
            env.insert(key, value);
        }
    }
    let data_home_writable = or_platform::host()
        .app_data_root()
        .is_some_and(|root| writable_or_creatable(&root));
    let cache_home_writable = or_platform::host()
        .app_cache_root()
        .is_some_and(|root| writable_or_creatable(&root));
    let (os_version, os_build) = crate::win32::os_version();
    let (physical, logical, p_cores, e_cores) = crate::win32::core_counts();
    WinSnapshot {
        cpu_model: std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_default(),
        cpu_vendor: std::env::var("PROCESSOR_MANUFACTURER").unwrap_or_default(),
        logical_cores: logical.or_else(|| {
            std::thread::available_parallelism()
                .ok()
                .and_then(|value| u32::try_from(value.get()).ok())
        }),
        physical_cores: physical,
        performance_cores: p_cores,
        efficiency_cores: e_cores,
        memory_bytes: crate::win32::memory_bytes(),
        os_pretty: format!("Windows {os_version}"),
        os_version,
        os_build,
        env,
        data_home_writable,
        cache_home_writable,
    }
}

fn writable_or_creatable(path: &std::path::Path) -> bool {
    if path.exists() {
        return std::fs::metadata(path).is_ok();
    }
    path.parent().is_some_and(|parent| parent.is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(encoder: &str, codec: &str, open8: bool, open10: bool) -> EncoderProbeEntry {
        EncoderProbeEntry {
            encoder: encoder.to_owned(),
            codec: codec.to_owned(),
            vendor: match encoder {
                name if name.contains("nvenc") => Some(GpuVendor::Nvidia),
                name if name.contains("qsv") => Some(GpuVendor::Intel),
                name if name.contains("amf") => Some(GpuVendor::Amd),
                _ => None,
            },
            device: match encoder {
                name if name.contains("nvenc") => Some("cuda".to_owned()),
                name if name.contains("qsv") => Some("qsv".to_owned()),
                name if name.contains("amf") => Some("d3d11va".to_owned()),
                _ => None,
            },
            present: true,
            opens_8bit: open8,
            opens_10bit: open10,
            max_dimension: if encoder == "h264_mf" { 4096 } else { 8192 },
            hardware: encoder.contains("_nvenc")
                || encoder.contains("_qsv")
                || encoder.contains("_amf"),
        }
    }

    fn adapter(name: &str, vendor_id: u32, device_type: &str, backend: &str) -> WgpuAdapterInfo {
        WgpuAdapterInfo {
            index: 0,
            name: name.to_owned(),
            backend: backend.to_owned(),
            device_type: device_type.to_owned(),
            driver: String::new(),
            driver_info: String::new(),
            vendor_id: Some(vendor_id),
            device_id: Some(0),
        }
    }

    #[test]
    fn hybrid_laptop_renders_on_the_dgpu_and_keeps_qsv_for_the_media_profile() {
        let wgpu = WgpuAdapterSnapshot {
            adapters: vec![
                WgpuAdapterInfo {
                    index: 0,
                    ..adapter("Intel(R) UHD Graphics", 0x8086, "integrated", "dx12")
                },
                WgpuAdapterInfo {
                    index: 1,
                    ..adapter(
                        "NVIDIA GeForce RTX 4060 Laptop",
                        0x10de,
                        "discrete",
                        "vulkan",
                    )
                },
            ],
        };
        let entries = vec![
            entry("h264_nvenc", "h264", true, true),
            entry("h264_qsv", "h264", true, true),
            entry("h264_amf", "h264", false, false),
            entry("h264_mf", "h264", true, false),
            entry("hevc_nvenc", "hevc", true, true),
            entry("hevc_qsv", "hevc", true, true),
            entry("libx265", "hevc", true, true),
        ];
        let mut warnings = Vec::new();
        let render = plan_render(&wgpu, None, &mut warnings);
        assert_eq!(render.adapter_index, Some(1));
        assert_eq!(render.adapter_name, "NVIDIA GeForce RTX 4060 Laptop");
        assert_eq!(render.backend, "vulkan");
        assert!(!render.software_fallback);

        // The encoder lane still picks whichever hardware opens; qsv is
        // available on the iGPU even though the dGPU renders, so a QSV-only
        // host (no NVENC open) plans QSV.
        let entries_qsv_only = vec![
            entry("h264_nvenc", "h264", false, false),
            entry("h264_qsv", "h264", true, true),
            entry("h264_mf", "h264", true, false),
            entry("libx265", "hevc", true, true),
        ];
        let lanes = plan_encode_selections(&entries_qsv_only, None, false, &mut warnings);
        let h264_8 = lanes
            .iter()
            .find(|lane| lane.codec == "h264" && lane.bit_depth == 8)
            .unwrap();
        assert_eq!(h264_8.encoder.as_deref(), Some("h264_qsv"));
        assert!(h264_8.hardware);
        assert_eq!(h264_8.device.as_deref(), Some("qsv"));
        let h264_10 = lanes
            .iter()
            .find(|lane| lane.codec == "h264" && lane.bit_depth == 10)
            .unwrap();
        assert_eq!(h264_10.encoder.as_deref(), Some("h264_qsv"));
        assert!(h264_10.hardware);

        // And the dGPU's own vendor is preferred when both open (candidate list
        // order: nvenc first).
        let lanes = plan_encode_selections(&entries, None, false, &mut warnings);
        let h264_8 = lanes
            .iter()
            .find(|lane| lane.codec == "h264" && lane.bit_depth == 8)
            .unwrap();
        assert_eq!(h264_8.encoder.as_deref(), Some("h264_nvenc"));
    }

    #[test]
    fn a_machine_with_hardware_gpu_never_chooses_warp_over_it() {
        let wgpu = WgpuAdapterSnapshot {
            adapters: vec![
                adapter("Microsoft Basic Render Driver", 0x1414, "cpu", "dx12"),
                WgpuAdapterInfo {
                    index: 1,
                    ..adapter("Intel(R) Graphics", 0x8086, "integrated", "dx12")
                },
            ],
        };
        let mut warnings = Vec::new();
        let render = plan_render(&wgpu, None, &mut warnings);
        assert_eq!(render.adapter_index, Some(1));
        assert_eq!(render.device_type, "integrated");
        assert!(!render.software_fallback);
    }

    #[test]
    fn only_warp_available_is_the_software_fallback() {
        let wgpu = WgpuAdapterSnapshot {
            adapters: vec![adapter(
                "Microsoft Basic Render Driver",
                0x1414,
                "cpu",
                "dx12",
            )],
        };
        let mut warnings = Vec::new();
        let render = plan_render(&wgpu, None, &mut warnings);
        assert!(render.software_fallback);
        assert_eq!(render.backend, "dx12");
    }

    #[test]
    fn mf_software_mft_is_not_hardware_when_hardware_lanes_are_unavailable() {
        // Only Media Foundation opens (the software MFT on a stock machine) and
        // the build's software fallback libx265 is linked.
        let entries = vec![
            entry("h264_nvenc", "h264", false, false),
            entry("h264_qsv", "h264", false, false),
            entry("h264_amf", "h264", false, false),
            entry("h264_mf", "h264", true, false),
            entry("hevc_nvenc", "hevc", false, false),
            entry("libx265", "hevc", true, true),
        ];
        let mut warnings = Vec::new();
        let lanes = plan_encode_selections(&entries, None, false, &mut warnings);
        let h264 = lanes
            .iter()
            .find(|lane| lane.codec == "h264" && lane.bit_depth == 8)
            .unwrap();
        // `h264_mf` is in the probe table as present/opens, but the hardware()
        // predicate in plan_encode_selection considers it hardware only by name
        // (`_mf` is excluded from hardware_encoder), so the software lane wins.
        assert!(
            !h264.hardware,
            "h264_mf must not be labelled hardware by name"
        );
        assert_eq!(h264.encoder.as_deref(), Some("h264_mf"));
        assert_eq!(h264.software_fallback, "libx264");
        let hevc = lanes
            .iter()
            .find(|lane| lane.codec == "hevc" && lane.bit_depth == 8)
            .unwrap();
        assert_eq!(hevc.encoder.as_deref(), Some("libx265"));
        assert!(hevc.software);
    }

    #[test]
    fn or_disable_hw_encode_falls_back_to_the_software_lane() {
        let entries = vec![
            entry("h264_qsv", "h264", true, true),
            entry("hevc_qsv", "hevc", true, true),
            entry("libx265", "hevc", true, true),
        ];
        let mut warnings = Vec::new();
        let lanes = plan_encode_selections(&entries, None, true, &mut warnings);
        let h264 = lanes
            .iter()
            .find(|lane| lane.codec == "h264" && lane.bit_depth == 8)
            .unwrap();
        assert!(!h264.hardware);
        assert_eq!(h264.encoder, None, "LGPL build carries no libx264");
        assert!(h264.note.is_some());
        let hevc = lanes
            .iter()
            .find(|lane| lane.codec == "hevc" && lane.bit_depth == 8)
            .unwrap();
        assert_eq!(hevc.encoder.as_deref(), Some("libx265"));
    }

    #[test]
    fn encode_device_pins_the_matching_vendor_encoder() {
        let entries = vec![
            entry("h264_nvenc", "h264", true, true),
            entry("h264_qsv", "h264", true, true),
            entry("h264_amf", "h264", true, true),
        ];
        let mut warnings = Vec::new();
        let lanes = plan_encode_selections(&entries, Some("intel"), false, &mut warnings);
        let h264 = lanes
            .iter()
            .find(|lane| lane.codec == "h264" && lane.bit_depth == 8)
            .unwrap();
        assert_eq!(h264.encoder.as_deref(), Some("h264_qsv"));
        let lanes = plan_encode_selections(&entries, Some("amd"), false, &mut warnings);
        let h264 = lanes
            .iter()
            .find(|lane| lane.codec == "h264" && lane.bit_depth == 8)
            .unwrap();
        assert_eq!(h264.encoder.as_deref(), Some("h264_amf"));
    }

    #[test]
    fn dxgi_luid_hook_picks_the_vendor_adapter_for_hybrid_qsv() {
        let adapters = vec![
            DxgiAdapter {
                luid: 0x100,
                description: "Intel UHD".to_owned(),
                vendor_id: 0x8086,
                device_id: 0,
                dedicated_video_memory: 0,
                software: false,
            },
            DxgiAdapter {
                luid: 0x200,
                description: "RTX 4060".to_owned(),
                vendor_id: 0x10de,
                device_id: 0,
                dedicated_video_memory: 8 << 30,
                software: false,
            },
            DxgiAdapter {
                luid: 0x300,
                description: "Microsoft Basic Render Driver".to_owned(),
                vendor_id: 0x1414,
                device_id: 0,
                dedicated_video_memory: 0,
                software: true,
            },
        ];
        assert_eq!(
            dxgi_adapter_luid_for_encoder("h264_qsv", &adapters),
            Some(0x100)
        );
        assert_eq!(
            dxgi_adapter_luid_for_encoder("h264_nvenc", &adapters),
            Some(0x200)
        );
        assert_eq!(
            dxgi_adapter_luid_for_encoder("h264_mf", &adapters),
            Some(0x200)
        );
        assert_eq!(dxgi_adapter_luid_for_encoder("libx265", &adapters), None);
    }

    #[test]
    fn hybrid_media_encoder_lookup_ignores_render_adapter_vendor() {
        let entries = vec![
            entry("h264_nvenc", "h264", false, false),
            entry("h264_qsv", "h264", true, true),
        ];
        assert_eq!(
            media_encoder_for_hybrid("h264", 10, &entries).as_deref(),
            Some("h264_qsv")
        );
    }

    #[test]
    fn snapshot_planner_records_overrides_and_hardware_decode_flag() {
        let mut env = BTreeMap::new();
        env.insert("OR_DISABLE_HW_DECODE".to_owned(), "1".to_owned());
        env.insert("OR_ENCODE_DEVICE".to_owned(), "intel".to_owned());
        let snapshot = WinSnapshot {
            cpu_model: "Intel(R) Core(TM) i7".to_owned(),
            logical_cores: Some(12),
            physical_cores: Some(10),
            performance_cores: Some(2),
            efficiency_cores: Some(8),
            memory_bytes: 16 << 30,
            os_version: "10.0.26300".to_owned(),
            os_build: 26300,
            os_pretty: "Windows 11".to_owned(),
            env,
            data_home_writable: true,
            cache_home_writable: true,
            ..WinSnapshot::default()
        };
        let profile = plan_machine_profile(
            "win-x86",
            &snapshot,
            &EncoderProbeTable::default(),
            &WgpuAdapterSnapshot::default(),
        );
        assert_eq!(profile.adapter_id, "win-x86");
        assert_eq!(profile.cpu.performance_cores, Some(2));
        assert_eq!(profile.cpu.efficiency_cores, Some(8));
        assert_eq!(profile.threads.libx264, 12);
        assert!(
            profile
                .overrides
                .active
                .iter()
                .any(|row| row == "OR_DISABLE_HW_DECODE=1")
        );
        assert!(profile.environment.os_id == "windows");
        assert!(hardware_decode_disabled(&profile_env(
            "OR_DISABLE_HW_DECODE=1"
        )));
        assert!(!hardware_decode_disabled(&profile_env("")));
    }

    fn profile_env(row: &str) -> BTreeMap<String, String> {
        let mut env = BTreeMap::new();
        if let Some((key, value)) = row.split_once('=') {
            env.insert(key.to_owned(), value.to_owned());
        }
        env
    }
}
