//! Pure machine-profile parser and planner for Linux x86_64 hosts.
//!
//! Every function here takes snapshots (CPU/sysfs/env/encoder table/wgpu
//! adapters) and returns an immutable `MachineProfile`. The live collector in
//! `collect.rs` reads the snapshots once at startup; tests feed synthetic
//! snapshots without touching the real machine.

use or_platform::{
    CpuInfoSnapshot, CpuProfile, CpuTopologySnapshot, DriNodeSnapshot, EncodeSelection,
    EncoderProbeEntry, EncoderProbeTable, EnvSnapshot, GpuProfile, GpuVendor, MachineEnvironment,
    MachineOverrides, MachineProfile, RenderSelection, SysfsSnapshot, ThreadBudgets,
    WgpuAdapterInfo, WgpuAdapterSnapshot,
};
use std::collections::BTreeMap;

/// Parses `/proc/cpuinfo` and `/proc/meminfo` into the structured CPU facts.
pub fn parse_cpu(cpuinfo: &CpuInfoSnapshot, topology: &CpuTopologySnapshot) -> CpuProfile {
    let mut vendor_id = String::new();
    let mut model_name = String::new();
    let mut flags: Vec<String> = Vec::new();
    let mut processors = 0usize;
    for line in cpuinfo.cpuinfo.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        match key {
            "vendor_id" if vendor_id.is_empty() => vendor_id = value.to_owned(),
            "model name" if model_name.is_empty() => model_name = value.to_owned(),
            "flags" if flags.is_empty() => {
                flags = value.split_whitespace().map(str::to_owned).collect();
            }
            "processor" => processors += 1,
            _ => {}
        }
    }
    let logical_cores = topology
        .logical_cores
        .filter(|count| *count > 0)
        .unwrap_or(processors)
        .max(1) as u32;
    let physical_cores = topology
        .physical_cores
        .filter(|count| *count > 0)
        .unwrap_or(logical_cores as usize) as u32;
    let performance_cores = topology
        .performance_cores
        .map(|count| count as u32)
        .filter(|count| *count > 0);
    let efficiency_cores = topology
        .efficiency_cores
        .map(|count| count as u32)
        .filter(|count| *count > 0);
    let mut simd = Vec::new();
    for feature in ["avx512f", "avx2", "avx", "fma"] {
        if flags.iter().any(|flag| flag == feature) {
            simd.push(feature.to_owned());
        }
    }
    let memory_bytes = parse_mem_total_bytes(&cpuinfo.meminfo);
    CpuProfile {
        vendor_id,
        model_name,
        physical_cores,
        logical_cores,
        performance_cores,
        efficiency_cores,
        simd,
        memory_bytes,
    }
}

fn parse_mem_total_bytes(meminfo: &str) -> u64 {
    for line in meminfo.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            let kb = rest
                .split_whitespace()
                .next()
                .and_then(|value| value.parse::<u64>().ok());
            if let Some(kb) = kb {
                return kb.saturating_mul(1024);
            }
        }
    }
    0
}

pub fn parse_os_release(text: &str) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim().trim_matches('"').trim_matches('\'').to_owned();
        values.insert(key.trim().to_owned(), value);
    }
    values
}

pub fn vendor_from_id(id: &str) -> GpuVendor {
    match id
        .trim()
        .trim_start_matches("0x")
        .to_ascii_lowercase()
        .as_str()
    {
        "8086" => GpuVendor::Intel,
        "1002" => GpuVendor::Amd,
        "10de" => GpuVendor::Nvidia,
        _ => GpuVendor::Other,
    }
}

fn gpu_vendor_label(vendor_id: &str) -> &'static str {
    match vendor_from_id(vendor_id) {
        GpuVendor::Intel => "Intel",
        GpuVendor::Amd => "AMD",
        GpuVendor::Nvidia => "NVIDIA",
        GpuVendor::Other => "GPU",
    }
}

pub fn parse_gpus(nodes: &[DriNodeSnapshot]) -> Vec<GpuProfile> {
    let amd_nodes = nodes
        .iter()
        .filter(|node| vendor_from_id(node.vendor_id.as_deref().unwrap_or("")) == GpuVendor::Amd)
        .count();
    let mut amd_seen = 0usize;
    nodes
        .iter()
        .map(|node| {
            let vendor_id = node.vendor_id.clone().unwrap_or_default();
            let device_id = node.device_id.clone().unwrap_or_default();
            let vendor = vendor_from_id(&vendor_id);
            let driver = node.driver.clone().unwrap_or_else(|| "unknown".to_owned());
            let discrete = match node.discrete_hint {
                Some(hint) => hint,
                None => match vendor {
                    GpuVendor::Nvidia => true,
                    GpuVendor::Amd => {
                        amd_seen += 1;
                        amd_nodes > 1 && amd_seen >= 2
                    }
                    _ => false,
                },
            };
            let kind = if discrete { "discrete" } else { "integrated" };
            let name = format!(
                "{} {} ({}:{}, {})",
                gpu_vendor_label(&vendor_id),
                kind,
                fmt_id(&vendor_id),
                fmt_id(&device_id),
                driver
            );
            GpuProfile {
                node: node.node.clone(),
                vendor,
                vendor_id: vendor_id.clone(),
                device_id: device_id.clone(),
                name,
                driver,
                pci_bdf: node.pci_bdf.clone(),
                accessible_rw: node.accessible_rw,
                discrete,
            }
        })
        .collect()
}

fn fmt_id(id: &str) -> String {
    let trimmed = id.trim().trim_start_matches("0x");
    format!("0x{:0>4}", trimmed.to_ascii_lowercase())
}

fn backend_rank(backend: &str) -> i32 {
    match backend.to_ascii_lowercase().as_str() {
        "vulkan" => 5,
        "metal" | "dx12" => 4,
        "gles" | "gl" => 2,
        _ => 0,
    }
}

fn adapter_is_software(adapter: &WgpuAdapterInfo) -> bool {
    let name = adapter.name.to_ascii_lowercase();
    adapter.device_type.eq_ignore_ascii_case("cpu")
        || name.contains("llvmpipe")
        || name.contains("swiftshader")
        || name.contains("software")
}

pub fn plan_render(
    gpus: &[GpuProfile],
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
    let matched_gpu = gpus
        .iter()
        .find(|gpu| {
            (adapter.vendor_id.is_some()
                && vendor_from_id(&gpu.vendor_id) == vendor_from_u32(adapter.vendor_id))
                || (adapter.vendor_id.is_none()
                    && adapter
                        .name
                        .to_ascii_lowercase()
                        .contains(gpu.vendor.as_str()))
        })
        .or_else(|| gpus.iter().find(|gpu| gpu.discrete == !software));
    RenderSelection {
        adapter_index: Some(u32::try_from(adapter.index).unwrap_or(u32::MAX)),
        adapter_name: adapter.name.clone(),
        backend: adapter.backend.clone(),
        device_type: adapter.device_type.clone(),
        driver: adapter.driver.clone(),
        pci_bdf: matched_gpu.and_then(|gpu| gpu.pci_bdf.clone()),
        software_fallback: software,
        reason: if software {
            "only a software adapter was available".to_owned()
        } else if refined.is_some() {
            "pinned by OR_RENDER_GPU".to_owned()
        } else {
            "highest-ranked discrete/integrated adapter (Vulkan over GLES)".to_owned()
        },
    }
}

fn vendor_from_u32(value: Option<u32>) -> GpuVendor {
    let id = value.map(|id| format!("{id:04x}")).unwrap_or_default();
    vendor_from_id(&id)
}

fn gpu_for_entry<'a>(entry: &EncoderProbeEntry, gpus: &'a [GpuProfile]) -> Option<&'a GpuProfile> {
    if let Some(device) = entry.device.as_deref()
        && let Some(gpu) = gpus.iter().find(|gpu| gpu.node == device)
    {
        return Some(gpu);
    }
    entry.vendor.and_then(|vendor| {
        gpus.iter()
            .max_by_key(|gpu| (gpu.vendor == vendor, gpu.discrete, gpu.accessible_rw))
    })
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

/// Resolves a software encoder lane from the frozen probe table. A software
/// encoder that is not linked in this FFmpeg build (for example `libsvtav1` in
/// the Debian package) is NOT reported as a ready lane: it is unavailable, the
/// same answer `Export formats` gives.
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
        "av1" => format!(
            "{fallback} / libaom-av1 are not linked in this FFmpeg build (unavailable); Export formats also reports AV1 unavailable"
        ),
        "vp9" => format!(
            "{fallback} does not support {bit_depth}-bit in this FFmpeg build (unavailable)"
        ),
        _ => format!(
            "{fallback} is not available for {codec} {bit_depth}-bit in this FFmpeg build (unavailable)"
        ),
    }
}

fn hardware_encoder(name: &str) -> bool {
    name.contains("_vaapi")
        || name.contains("_nvenc")
        || name.contains("_qsv")
        || name.contains("_amf")
}

#[allow(clippy::too_many_arguments)]
pub fn plan_encode_selection(
    codec: &str,
    bit_depth: u8,
    entries: &[EncoderProbeEntry],
    gpus: &[GpuProfile],
    encode_override: Option<&str>,
    disable_hardware: bool,
    warnings: &mut Vec<String>,
) -> EncodeSelection {
    let fallback = software_fallback_for(codec);
    if let Some(wanted) = encode_override {
        let wanted_lower = wanted.to_ascii_lowercase();
        let matches = entries.iter().any(|entry| {
            entry.codec == codec
                && entry.present
                && hardware_encoder(&entry.encoder)
                && (entry.encoder.to_ascii_lowercase().contains(&wanted_lower)
                    || entry
                        .device
                        .as_deref()
                        .is_some_and(|device| device.to_ascii_lowercase().contains(&wanted_lower))
                    || entry
                        .vendor
                        .map(|vendor| vendor.as_str().contains(&wanted_lower))
                        .unwrap_or(false))
        });
        if !matches {
            warnings.push(format!(
                "OR_ENCODE_DEVICE={wanted} did not match a usable {codec} {bit_depth}-bit hardware encoder; using software {fallback}"
            ));
        }
    }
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
        .filter(|entry| {
            // A render node the process cannot open cannot encode through VAAPI.
            !matches!(
                entry.device.as_deref().and_then(|device| {
                    gpus.iter().find(|gpu| gpu.node == device)
                }),
                Some(gpu) if !gpu.accessible_rw
            )
        })
        .collect();
    if let Some(wanted) = encode_override {
        let wanted_lower = wanted.to_ascii_lowercase();
        let before = hardware_entries.len();
        hardware_entries.retain(|entry| {
            entry.encoder.to_ascii_lowercase().contains(&wanted_lower)
                || entry
                    .device
                    .as_deref()
                    .is_some_and(|device| device.to_ascii_lowercase().contains(&wanted_lower))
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
    hardware_entries.sort_by_key(|entry| {
        let gpu = gpu_for_entry(entry, gpus);
        let discrete = gpu.is_some_and(|gpu| gpu.discrete);
        let nvidia = entry.vendor == Some(GpuVendor::Nvidia) || entry.encoder.contains("nvenc");
        std::cmp::Reverse((discrete, nvidia, entry.max_dimension, entry.encoder.clone()))
    });
    if let Some(entry) = hardware_entries.first() {
        let gpu = gpu_for_entry(entry, gpus);
        return EncodeSelection {
            codec: codec.to_owned(),
            bit_depth,
            encoder: Some(entry.encoder.clone()),
            hardware: true,
            software: false,
            device: entry
                .device
                .clone()
                .or_else(|| gpu.map(|gpu| gpu.node.clone())),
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
            "; use H.265/HEVC 10-bit for GPU encoding (hevc_vaapi)"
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

pub fn plan_threads(cpu: &CpuProfile) -> ThreadBudgets {
    let logical = cpu.logical_cores.max(1) as usize;
    let physical = cpu.physical_cores.max(1) as usize;
    // Performance cores are the latency-sensitive pool on hybrid CPUs when the
    // kernel publishes them; otherwise the logical core count is the ceiling.
    let perf = cpu
        .performance_cores
        .map(|count| count as usize)
        .filter(|count| *count > 0)
        .unwrap_or(physical);
    let decode = logical.clamp(1, 8);
    ThreadBudgets {
        decode: decode as u32,
        preview_decode: decode as u32,
        swscale: logical.clamp(1, 8) as u32,
        png_workers: logical.clamp(1, 8) as u32,
        audio_predecode: logical.clamp(1, 16) as u32,
        libx264: logical.max(1).min(perf * 2).max(1) as u32,
        libvpx: logical.clamp(1, 16) as u32,
    }
}

pub fn plan_environment(
    sysfs: &SysfsSnapshot,
    env: &EnvSnapshot,
    gpus: &[GpuProfile],
) -> MachineEnvironment {
    let release = parse_os_release(&sysfs.os_release);
    let var = |key: &str| env.vars.get(key).map(String::as_str).unwrap_or("");
    let wayland_display = var("WAYLAND_DISPLAY");
    let display = var("DISPLAY");
    let gdk_backend = var("GDK_BACKEND").to_ascii_lowercase();
    let session_raw = var("XDG_SESSION_TYPE").to_ascii_lowercase();
    let display_server =
        if session_raw == "wayland" || (!wayland_display.is_empty() && session_raw != "x11") {
            if gdk_backend == "x11" || display.is_empty() {
                if gdk_backend == "x11" {
                    "xwayland"
                } else {
                    "wayland"
                }
            } else {
                "wayland"
            }
        } else if session_raw == "x11" || !display.is_empty() {
            "x11"
        } else {
            "headless"
        };
    let session_type = if session_raw.is_empty() {
        if display_server == "headless" {
            "headless".to_owned()
        } else {
            display_server.to_owned()
        }
    } else {
        session_raw
    };
    let desktop_env = {
        let current = var("XDG_CURRENT_DESKTOP");
        if current.is_empty() {
            var("XDG_SESSION_DESKTOP").to_owned()
        } else {
            current.to_owned()
        }
    };
    let flatpak_id = env
        .vars
        .get("FLATPAK_ID")
        .filter(|value| !value.is_empty())
        .cloned();
    let flatpak = flatpak_id.is_some() || sysfs.flatpak_info.is_some();
    let sandbox = flatpak;
    let mut toolkit = String::from("Flutter GTK3 shell; XDG desktop portal");
    if let Some(theme) = env.vars.get("QT_QPA_PLATFORMTHEME")
        && !theme.is_empty()
    {
        toolkit.push_str(&format!("; Qt theme {theme}"));
    }
    if !env.portal_available {
        toolkit.push_str("; portal unavailable");
    }
    let platform_ok = env.vars.get("XDG_SESSION_TYPE").map(String::as_str) != Some("tty");
    let _ = platform_ok;
    let dri_accessible = gpus.iter().any(|gpu| gpu.accessible_rw);
    MachineEnvironment {
        os_id: release.get("ID").cloned().unwrap_or_default(),
        os_pretty_name: release
            .get("PRETTY_NAME")
            .cloned()
            .unwrap_or_else(|| "Linux".to_owned()),
        os_version_id: release.get("VERSION_ID").cloned().unwrap_or_default(),
        kernel: sysfs.kernel.clone(),
        session_type,
        display_server: display_server.to_owned(),
        desktop_env,
        toolkit_hint: toolkit,
        portal_available: env.portal_available,
        xdg_open_present: env.xdg_open_present,
        flatpak,
        sandbox,
        flatpak_id,
        dri_accessible,
        data_home_writable: env.data_home_writable,
        cache_home_writable: env.cache_home_writable,
        app_tree_read_only: sysfs.app_tree_read_only,
    }
}

fn parse_override_flag(value: Option<&String>) -> bool {
    value
        .map(|raw| {
            let trimmed = raw.trim();
            trimmed == "1"
                || trimmed.eq_ignore_ascii_case("true")
                || trimmed.eq_ignore_ascii_case("yes")
        })
        .unwrap_or(false)
}

pub fn plan_machine_profile(
    adapter_id: &str,
    sysfs: &SysfsSnapshot,
    env: &EnvSnapshot,
    encoders: &EncoderProbeTable,
    wgpu: &WgpuAdapterSnapshot,
) -> MachineProfile {
    let cpu = parse_cpu(&sysfs.cpu, &sysfs.topology);
    let gpus = parse_gpus(&sysfs.dri_nodes);
    let render_gpu = env
        .vars
        .get("OR_RENDER_GPU")
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let encode_device = env
        .vars
        .get("OR_ENCODE_DEVICE")
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let disable_hw = parse_override_flag(env.vars.get("OR_DISABLE_HW_ENCODE"));
    let profile_debug = parse_override_flag(env.vars.get("OR_PROFILE_DEBUG"));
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
    if !sysfs.dri_directory_present || sysfs.dri_nodes.is_empty() {
        warnings.push(
            "no /dev/dri render nodes were found; using llvmpipe and software encoders".to_owned(),
        );
    } else if !gpus.iter().any(|gpu| gpu.accessible_rw) {
        warnings.push(
            "no /dev/dri render node is readable/writable by this process (check the render/video group); using software encoders"
                .to_owned(),
        );
    }
    if sysfs.flatpak_info.is_some()
        || overrides
            .active
            .iter()
            .any(|item| item.starts_with("FLATPAK"))
    {
        // The Flatpak line is recorded as environment facts below; this branch
        // only exists so flatpak-specific warnings stay explicit.
    }
    let environment = plan_environment(sysfs, env, &gpus);
    if environment.flatpak && !environment.dri_accessible {
        warnings.push(
            "Flatpak sandbox cannot access /dev/dri; grant --device=dri for GPU encode/render"
                .to_owned(),
        );
    }
    // A read-only application tree is the normal Flatpak state (the sandbox
    // mounts `/app` read-only and the app already keeps caches/settings under
    // XDG_DATA_HOME/XDG_CACHE_HOME); the Settings "Sandbox" row already says so,
    // so a warning line there on every Flatpak launch is noise (2026-12-30
    // audit). Only a non-sandbox host whose app folder is unexpectedly read-only
    // gets the warning.
    if environment.app_tree_read_only && !environment.flatpak {
        warnings.push(
            "the application folder is read-only; caches and settings are kept in XDG_DATA_HOME/XDG_CACHE_HOME"
                .to_owned(),
        );
    }
    if !environment.data_home_writable || !environment.cache_home_writable {
        warnings
            .push("XDG_DATA_HOME or XDG_CACHE_HOME is not writable; caches may fail".to_owned());
    }
    let render = plan_render(&gpus, wgpu, render_gpu.as_deref(), &mut warnings);
    let selections = plan_encode_selections(
        &gpus,
        &encoders.entries,
        encode_device.as_deref(),
        disable_hw,
        &mut warnings,
    );
    let threads = plan_threads(&cpu);
    let fingerprint = format!(
        "{:08x}",
        fnv1a(&format!(
            "{}|{}|{}|{}|{}|{}",
            cpu.vendor_id,
            cpu.model_name,
            gpus.iter()
                .map(|gpu| gpu.node.clone() + &gpu.driver)
                .collect::<Vec<_>>()
                .join(","),
            render.adapter_name,
            render.backend,
            environment.os_pretty_name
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

/// Plans the eight encoder lanes for the whole codec/bit-depth matrix.
///
/// Split from `plan_machine_profile` so the composition root can build the
/// hardware profile without probing encoders at startup and fill the encoder
/// lanes later, when a surface actually asks for them. Probing opens FFmpeg
/// encoders and (on Linux) libva/iHD, which Home does not need.
pub fn plan_encode_selections(
    gpus: &[GpuProfile],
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
            gpus,
            encode_device,
            disable_hw,
            warnings,
        ));
    }
    selections
}

fn fnv1a(text: &str) -> u32 {
    let mut hash = 0x811c_9dc5u32;
    for byte in text.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use or_platform::{EncoderProbeEntry, GpuVendor};

    fn base_sysfs() -> SysfsSnapshot {
        SysfsSnapshot {
            cpu: CpuInfoSnapshot {
                cpuinfo: "processor\t: 0\nvendor_id\t: GenuineIntel\nmodel name\t: 13th Gen Intel(R) Core(TM) i5-13500T\nflags\t\t: fpu avx avx2 fma avx512f\nprocessor\t: 1\n".to_owned(),
                meminfo: "MemTotal:       16384000 kB\n".to_owned(),
            },
            topology: CpuTopologySnapshot {
                physical_cores: Some(14),
                logical_cores: Some(20),
                performance_cores: Some(6),
                efficiency_cores: Some(8),
            },
            dri_nodes: vec![DriNodeSnapshot {
                node: "renderD128".to_owned(),
                vendor_id: Some("0x8086".to_owned()),
                device_id: Some("0x4680".to_owned()),
                driver: Some("i915".to_owned()),
                pci_bdf: Some("0000:00:02.0".to_owned()),
                accessible_rw: true,
                ..DriNodeSnapshot::default()
            }],
            dri_directory_present: true,
            os_release: "ID=debian\nPRETTY_NAME=\"Debian GNU/Linux 13 (trixie)\"\nVERSION_ID=\"13\"\n".to_owned(),
            kernel: "Linux 7.3.4+deb13-amd64".to_owned(),
            flatpak_info: None,
            app_tree_read_only: false,
        }
    }

    fn env(vars: &[(&str, &str)]) -> EnvSnapshot {
        EnvSnapshot {
            vars: vars
                .iter()
                .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                .collect(),
            portal_available: true,
            xdg_open_present: true,
            data_home_writable: true,
            cache_home_writable: true,
        }
    }

    fn encoded(
        codec: &str,
        encoder: &str,
        vendor: GpuVendor,
        device: &str,
        eight: bool,
        ten: bool,
        max: u32,
    ) -> EncoderProbeEntry {
        EncoderProbeEntry {
            encoder: encoder.to_owned(),
            codec: codec.to_owned(),
            vendor: Some(vendor),
            device: Some(device.to_owned()),
            present: true,
            opens_8bit: eight,
            opens_10bit: ten,
            max_dimension: max,
            hardware: true,
        }
    }

    fn wgpu(
        name: &str,
        backend: &str,
        device_type: &str,
        vendor: Option<u32>,
    ) -> WgpuAdapterSnapshot {
        WgpuAdapterSnapshot {
            adapters: vec![WgpuAdapterInfo {
                index: 0,
                name: name.to_owned(),
                backend: backend.to_owned(),
                device_type: device_type.to_owned(),
                driver: "driver".to_owned(),
                driver_info: String::new(),
                vendor_id: vendor,
                device_id: None,
            }],
        }
    }

    fn software(codec: &str, encoder: &str, eight: bool, ten: bool) -> EncoderProbeEntry {
        EncoderProbeEntry {
            encoder: encoder.to_owned(),
            codec: codec.to_owned(),
            vendor: None,
            device: None,
            present: true,
            opens_8bit: eight,
            opens_10bit: ten,
            max_dimension: 0,
            hardware: false,
        }
    }

    #[test]
    fn intel_cpu_with_uhd770_plans_vaapi_8bit_hevc10_and_libx264_for_h26410() {
        let encoders = EncoderProbeTable {
            entries: vec![
                encoded(
                    "h264",
                    "h264_vaapi",
                    GpuVendor::Intel,
                    "renderD128",
                    true,
                    false,
                    4096,
                ),
                encoded(
                    "hevc",
                    "hevc_vaapi",
                    GpuVendor::Intel,
                    "renderD128",
                    true,
                    true,
                    8192,
                ),
                encoded(
                    "av1",
                    "av1_vaapi",
                    GpuVendor::Intel,
                    "renderD128",
                    false,
                    false,
                    0,
                ),
                software("h264", "libx264", true, true),
                software("vp9", "libvpx-vp9", true, false),
            ],
        };
        let profile = plan_machine_profile(
            "deb-x86",
            &base_sysfs(),
            &env(&[("XDG_SESSION_TYPE", "x11"), ("DISPLAY", ":99")]),
            &encoders,
            &wgpu(
                "Intel UHD Graphics 770",
                "vulkan",
                "integrated",
                Some(0x8086),
            ),
        );
        assert_eq!(profile.cpu.vendor_id, "GenuineIntel");
        assert_eq!(
            profile.cpu.model_name,
            "13th Gen Intel(R) Core(TM) i5-13500T"
        );
        assert_eq!(profile.cpu.physical_cores, 14);
        assert_eq!(profile.cpu.logical_cores, 20);
        assert_eq!(profile.cpu.performance_cores, Some(6));
        assert_eq!(profile.cpu.simd, vec!["avx512f", "avx2", "avx", "fma"]);
        assert_eq!(profile.cpu.memory_bytes, 16_384_000 * 1024);
        assert_eq!(profile.gpus.len(), 1);
        assert_eq!(profile.render.backend, "vulkan");
        assert!(!profile.render.software_fallback);
        assert_eq!(
            profile
                .encode_selection("h264", 8)
                .unwrap()
                .encoder
                .as_deref(),
            Some("h264_vaapi")
        );
        assert_eq!(
            profile
                .encode_selection("hevc", 10)
                .unwrap()
                .encoder
                .as_deref(),
            Some("hevc_vaapi")
        );
        let h264_10 = profile.encode_selection("h264", 10).unwrap();
        assert_eq!(h264_10.encoder.as_deref(), Some("libx264"));
        assert!(!h264_10.hardware);
        assert!(h264_10.note.as_deref().unwrap().contains("HEVC 10-bit"));
        let av1_8 = profile.encode_selection("av1", 8).unwrap();
        assert_eq!(
            av1_8.encoder, None,
            "libsvtav1 is not linked in this FFmpeg build"
        );
        assert!(!av1_8.software);
        assert!(av1_8.note.as_deref().unwrap().contains("unavailable"));
        let vp9_10 = profile.encode_selection("vp9", 10).unwrap();
        assert_eq!(vp9_10.encoder, None);
        assert!(vp9_10.note.as_deref().unwrap().contains("unavailable"));
        assert_eq!(profile.threads.decode, 8);
        assert_eq!(profile.threads.libvpx, 16);
        assert_eq!(profile.environment.display_server, "x11");
        assert_eq!(profile.environment.os_id, "debian");
        assert!(profile.warnings.is_empty(), "{:?}", profile.warnings);
    }

    #[test]
    fn amd_ryzen_and_radeon_plan_amdgpu_vaapi_without_nvidia() {
        let mut sysfs = base_sysfs();
        sysfs.cpu.cpuinfo = "processor\t: 0\nvendor_id\t: AuthenticAMD\nmodel name\t: AMD Ryzen 7 7840U\nflags\t: avx avx2 fma\n".to_owned();
        sysfs.dri_nodes = vec![DriNodeSnapshot {
            node: "renderD128".to_owned(),
            vendor_id: Some("0x1002".to_owned()),
            device_id: Some("0x15bf".to_owned()),
            driver: Some("amdgpu".to_owned()),
            pci_bdf: Some("0000:c1:00.0".to_owned()),
            accessible_rw: true,
            ..DriNodeSnapshot::default()
        }];
        let encoders = EncoderProbeTable {
            entries: vec![
                encoded(
                    "h264",
                    "h264_vaapi",
                    GpuVendor::Amd,
                    "renderD128",
                    true,
                    false,
                    4096,
                ),
                encoded(
                    "hevc",
                    "hevc_vaapi",
                    GpuVendor::Amd,
                    "renderD128",
                    true,
                    true,
                    8192,
                ),
            ],
        };
        let profile = plan_machine_profile(
            "deb-x86",
            &sysfs,
            &env(&[("XDG_SESSION_TYPE", "x11"), ("DISPLAY", ":0")]),
            &encoders,
            &wgpu("AMD Radeon 780M", "vulkan", "integrated", Some(0x1002)),
        );
        assert_eq!(profile.cpu.vendor_id, "AuthenticAMD");
        assert_eq!(profile.gpus[0].driver, "amdgpu");
        assert_eq!(profile.gpus[0].vendor, GpuVendor::Amd);
        assert_eq!(
            profile
                .encode_selection("h264", 8)
                .unwrap()
                .encoder
                .as_deref(),
            Some("h264_vaapi")
        );
        assert_eq!(
            profile
                .encode_selection("hevc", 10)
                .unwrap()
                .encoder
                .as_deref(),
            Some("hevc_vaapi")
        );
        assert!(!profile.encode_selection("av1", 8).unwrap().hardware);
    }

    #[test]
    fn nvidia_dgpu_plans_nvenc_and_av1() {
        let mut sysfs = base_sysfs();
        sysfs.dri_nodes = vec![DriNodeSnapshot {
            node: "renderD129".to_owned(),
            vendor_id: Some("0x10de".to_owned()),
            device_id: Some("0x2882".to_owned()),
            driver: Some("nvidia".to_owned()),
            pci_bdf: Some("0000:01:00.0".to_owned()),
            accessible_rw: true,
            discrete_hint: Some(true),
            ..DriNodeSnapshot::default()
        }];
        let encoders = EncoderProbeTable {
            entries: vec![
                encoded(
                    "h264",
                    "h264_nvenc",
                    GpuVendor::Nvidia,
                    "cuda",
                    true,
                    true,
                    4096,
                ),
                encoded(
                    "hevc",
                    "hevc_nvenc",
                    GpuVendor::Nvidia,
                    "cuda",
                    true,
                    true,
                    8192,
                ),
                encoded(
                    "av1",
                    "av1_nvenc",
                    GpuVendor::Nvidia,
                    "cuda",
                    true,
                    true,
                    8192,
                ),
            ],
        };
        let profile = plan_machine_profile(
            "deb-x86",
            &sysfs,
            &env(&[("XDG_SESSION_TYPE", "x11"), ("DISPLAY", ":0")]),
            &encoders,
            &wgpu(
                "NVIDIA GeForce RTX 4060",
                "vulkan",
                "discrete",
                Some(0x10de),
            ),
        );
        assert!(profile.gpus[0].discrete);
        assert_eq!(profile.render.device_type, "discrete");
        assert_eq!(
            profile
                .encode_selection("h264", 8)
                .unwrap()
                .encoder
                .as_deref(),
            Some("h264_nvenc")
        );
        assert_eq!(
            profile
                .encode_selection("hevc", 10)
                .unwrap()
                .encoder
                .as_deref(),
            Some("hevc_nvenc")
        );
        assert_eq!(
            profile
                .encode_selection("av1", 8)
                .unwrap()
                .encoder
                .as_deref(),
            Some("av1_nvenc")
        );
    }

    #[test]
    fn multi_gpu_intel_igpu_plus_nvidia_prefers_dgpu_for_render_and_per_codec_best() {
        let mut sysfs = base_sysfs();
        sysfs.dri_nodes = vec![
            DriNodeSnapshot {
                node: "renderD128".to_owned(),
                vendor_id: Some("0x8086".to_owned()),
                device_id: Some("0x4680".to_owned()),
                driver: Some("i915".to_owned()),
                pci_bdf: Some("0000:00:02.0".to_owned()),
                accessible_rw: true,
                discrete_hint: Some(false),
                ..DriNodeSnapshot::default()
            },
            DriNodeSnapshot {
                node: "renderD129".to_owned(),
                vendor_id: Some("0x10de".to_owned()),
                device_id: Some("0x2882".to_owned()),
                driver: Some("nvidia".to_owned()),
                pci_bdf: Some("0000:01:00.0".to_owned()),
                accessible_rw: true,
                discrete_hint: Some(true),
                ..DriNodeSnapshot::default()
            },
        ];
        let encoders = EncoderProbeTable {
            entries: vec![
                encoded(
                    "h264",
                    "h264_vaapi",
                    GpuVendor::Intel,
                    "renderD128",
                    true,
                    false,
                    4096,
                ),
                encoded(
                    "h264",
                    "h264_nvenc",
                    GpuVendor::Nvidia,
                    "cuda",
                    true,
                    true,
                    4096,
                ),
                encoded(
                    "hevc",
                    "hevc_vaapi",
                    GpuVendor::Intel,
                    "renderD128",
                    true,
                    true,
                    8192,
                ),
                // The dGPU does not open 10-bit HEVC while the iGPU does.
                encoded(
                    "hevc",
                    "hevc_nvenc",
                    GpuVendor::Nvidia,
                    "cuda",
                    true,
                    false,
                    8192,
                ),
                // Only the iGPU has AV1 here.
                encoded(
                    "av1",
                    "av1_vaapi",
                    GpuVendor::Intel,
                    "renderD128",
                    true,
                    true,
                    8192,
                ),
            ],
        };
        let mut w = wgpu(
            "NVIDIA GeForce RTX 4060",
            "vulkan",
            "discrete",
            Some(0x10de),
        );
        w.adapters.push(WgpuAdapterInfo {
            index: 1,
            name: "Intel UHD Graphics 770".to_owned(),
            backend: "vulkan".to_owned(),
            device_type: "integrated".to_owned(),
            driver: "i915".to_owned(),
            driver_info: String::new(),
            vendor_id: Some(0x8086),
            device_id: None,
        });
        let profile = plan_machine_profile(
            "deb-x86",
            &sysfs,
            &env(&[("XDG_SESSION_TYPE", "x11"), ("DISPLAY", ":0")]),
            &encoders,
            &w,
        );
        assert_eq!(profile.render.adapter_name, "NVIDIA GeForce RTX 4060");
        assert_eq!(profile.render.pci_bdf.as_deref(), Some("0000:01:00.0"));
        assert_eq!(
            profile
                .encode_selection("h264", 8)
                .unwrap()
                .encoder
                .as_deref(),
            Some("h264_nvenc")
        );
        assert_eq!(
            profile
                .encode_selection("h264", 10)
                .unwrap()
                .encoder
                .as_deref(),
            Some("h264_nvenc")
        );
        // dGPU lacks 10-bit HEVC -> Intel iGPU handles that codec.
        assert_eq!(
            profile
                .encode_selection("hevc", 10)
                .unwrap()
                .encoder
                .as_deref(),
            Some("hevc_vaapi")
        );
        assert_eq!(
            profile
                .encode_selection("hevc", 10)
                .unwrap()
                .device
                .as_deref(),
            Some("renderD128")
        );
        assert_eq!(
            profile
                .encode_selection("av1", 8)
                .unwrap()
                .encoder
                .as_deref(),
            Some("av1_vaapi")
        );
    }

    #[test]
    fn multi_gpu_amd_igpu_and_amd_dgpu_selects_discrete_render_node() {
        let mut sysfs = base_sysfs();
        sysfs.dri_nodes = vec![
            DriNodeSnapshot {
                node: "renderD128".to_owned(),
                vendor_id: Some("0x1002".to_owned()),
                device_id: Some("0x164e".to_owned()),
                driver: Some("amdgpu".to_owned()),
                accessible_rw: true,
                discrete_hint: Some(false),
                ..DriNodeSnapshot::default()
            },
            DriNodeSnapshot {
                node: "renderD129".to_owned(),
                vendor_id: Some("0x1002".to_owned()),
                device_id: Some("0x744c".to_owned()),
                driver: Some("amdgpu".to_owned()),
                accessible_rw: true,
                discrete_hint: Some(true),
                ..DriNodeSnapshot::default()
            },
        ];
        let encoders = EncoderProbeTable {
            entries: vec![
                encoded(
                    "h264",
                    "h264_vaapi",
                    GpuVendor::Amd,
                    "renderD128",
                    true,
                    false,
                    4096,
                ),
                encoded(
                    "h264",
                    "h264_vaapi",
                    GpuVendor::Amd,
                    "renderD129",
                    true,
                    true,
                    4096,
                ),
            ],
        };
        let mut w = wgpu("AMD Radeon RX 7900 XT", "vulkan", "discrete", Some(0x1002));
        w.adapters[0].index = 0;
        w.adapters.push(WgpuAdapterInfo {
            index: 1,
            name: "AMD Radeon 610M".to_owned(),
            backend: "vulkan".to_owned(),
            device_type: "integrated".to_owned(),
            driver: "amdgpu".to_owned(),
            driver_info: String::new(),
            vendor_id: Some(0x1002),
            device_id: None,
        });
        let profile = plan_machine_profile(
            "deb-x86",
            &sysfs,
            &env(&[("XDG_SESSION_TYPE", "x11"), ("DISPLAY", ":0")]),
            &encoders,
            &w,
        );
        assert_eq!(profile.render.adapter_name, "AMD Radeon RX 7900 XT");
        assert_eq!(
            profile
                .encode_selection("h264", 8)
                .unwrap()
                .device
                .as_deref(),
            Some("renderD129")
        );
        assert_eq!(
            profile
                .encode_selection("h264", 10)
                .unwrap()
                .device
                .as_deref(),
            Some("renderD129")
        );
    }

    #[test]
    fn no_gpu_headless_or_no_dri_permission_falls_back_to_llvmpipe_and_software() {
        let mut sysfs = base_sysfs();
        sysfs.dri_nodes = vec![DriNodeSnapshot {
            node: "renderD128".to_owned(),
            vendor_id: Some("0x8086".to_owned()),
            driver: Some("i915".to_owned()),
            accessible_rw: false,
            ..DriNodeSnapshot::default()
        }];
        let encoders = EncoderProbeTable {
            entries: vec![
                encoded(
                    "h264",
                    "h264_vaapi",
                    GpuVendor::Intel,
                    "renderD128",
                    true,
                    false,
                    4096,
                ),
                software("h264", "libx264", true, true),
            ],
        };
        let profile = plan_machine_profile(
            "deb-x86",
            &sysfs,
            &env(&[]),
            &encoders,
            &WgpuAdapterSnapshot::default(),
        );
        assert!(profile.render.software_fallback);
        assert_eq!(profile.render.adapter_name, "llvmpipe");
        assert_eq!(profile.environment.display_server, "headless");
        assert_eq!(
            profile
                .encode_selection("h264", 8)
                .unwrap()
                .encoder
                .as_deref(),
            Some("libx264")
        );
        assert!(
            profile
                .warnings
                .iter()
                .any(|warning| warning.contains("render node"))
        );
    }

    #[test]
    fn wayland_kde_qt_and_x11_gnome_gtk_are_reported_honestly() {
        let sysfs = base_sysfs();
        let encoders = EncoderProbeTable::default();
        let w = wgpu(
            "Intel UHD Graphics 770",
            "vulkan",
            "integrated",
            Some(0x8086),
        );
        let kde = plan_machine_profile(
            "deb-x86",
            &sysfs,
            &env(&[
                ("XDG_SESSION_TYPE", "wayland"),
                ("WAYLAND_DISPLAY", "wayland-0"),
                ("XDG_CURRENT_DESKTOP", "KDE"),
                ("QT_QPA_PLATFORMTHEME", "kde"),
            ]),
            &encoders,
            &w,
        );
        assert_eq!(kde.environment.display_server, "wayland");
        assert_eq!(kde.environment.desktop_env, "KDE");
        assert!(kde.environment.toolkit_hint.contains("Qt theme kde"));
        assert!(kde.environment.toolkit_hint.contains("Flutter GTK3 shell"));
        let gnome = plan_machine_profile(
            "deb-x86",
            &sysfs,
            &env(&[
                ("XDG_SESSION_TYPE", "x11"),
                ("DISPLAY", ":0"),
                ("XDG_CURRENT_DESKTOP", "GNOME"),
                ("GDK_BACKEND", "x11"),
            ]),
            &encoders,
            &w,
        );
        assert_eq!(gnome.environment.display_server, "x11");
        assert_eq!(gnome.environment.desktop_env, "GNOME");
        assert!(
            gnome
                .environment
                .toolkit_hint
                .contains("XDG desktop portal")
        );
    }

    #[test]
    fn flatpak_sandbox_without_dri_or_writable_app_reports_warnings() {
        let mut sysfs = base_sysfs();
        sysfs.dri_nodes.clear();
        sysfs.flatpak_info = Some("[Application]\nname=io.github.huou07.or_app\n".to_owned());
        sysfs.app_tree_read_only = true;
        let mut env = env(&[
            ("FLATPAK_ID", "io.github.huou07.or_app"),
            ("XDG_SESSION_TYPE", "wayland"),
            ("WAYLAND_DISPLAY", "wayland-0"),
            ("XDG_CURRENT_DESKTOP", "GNOME"),
        ]);
        env.data_home_writable = false;
        let profile = plan_machine_profile(
            "deb-x86",
            &sysfs,
            &env,
            &EncoderProbeTable::default(),
            &WgpuAdapterSnapshot::default(),
        );
        assert!(profile.environment.flatpak);
        assert!(profile.environment.sandbox);
        assert_eq!(
            profile.environment.flatpak_id.as_deref(),
            Some("io.github.huou07.or_app")
        );
        assert!(profile.environment.app_tree_read_only);
        assert!(!profile.environment.dri_accessible);
        assert!(
            profile
                .warnings
                .iter()
                .any(|warning| warning.contains("Flatpak sandbox"))
        );
        // A Flatpak's read-only app tree is its normal state: no "read-only"
        // warning noise on every launch (the Sandbox row already describes it).
        assert!(
            !profile
                .warnings
                .iter()
                .any(|warning| warning.contains("read-only"))
        );
        assert!(
            profile
                .warnings
                .iter()
                .any(|warning| warning.contains("not writable"))
        );
    }

    #[test]
    fn a_non_sandbox_read_only_app_tree_still_warns() {
        let mut sysfs = base_sysfs();
        sysfs.app_tree_read_only = true;
        let env = env(&[("XDG_SESSION_TYPE", "x11"), ("DISPLAY", ":0")]);
        let profile = plan_machine_profile(
            "deb-x86",
            &sysfs,
            &env,
            &EncoderProbeTable::default(),
            &WgpuAdapterSnapshot::default(),
        );
        assert!(!profile.environment.flatpak);
        assert!(profile.environment.app_tree_read_only);
        assert!(
            profile
                .warnings
                .iter()
                .any(|warning| warning.contains("read-only"))
        );
    }

    #[test]
    fn env_overrides_pin_gpu_disable_hw_and_warn_cleanly_on_unknown_node() {
        let mut sysfs = base_sysfs();
        sysfs.dri_nodes.push(DriNodeSnapshot {
            node: "renderD129".to_owned(),
            vendor_id: Some("0x10de".to_owned()),
            device_id: Some("0x2882".to_owned()),
            driver: Some("nvidia".to_owned()),
            accessible_rw: true,
            discrete_hint: Some(true),
            ..DriNodeSnapshot::default()
        });
        let encoders = EncoderProbeTable {
            entries: vec![
                encoded(
                    "h264",
                    "h264_vaapi",
                    GpuVendor::Intel,
                    "renderD128",
                    true,
                    false,
                    4096,
                ),
                encoded(
                    "h264",
                    "h264_nvenc",
                    GpuVendor::Nvidia,
                    "cuda",
                    true,
                    true,
                    4096,
                ),
                software("h264", "libx264", true, true),
            ],
        };
        let mut w = wgpu(
            "Intel UHD Graphics 770",
            "vulkan",
            "integrated",
            Some(0x8086),
        );
        w.adapters.push(WgpuAdapterInfo {
            index: 1,
            name: "NVIDIA GeForce RTX 4060".to_owned(),
            backend: "vulkan".to_owned(),
            device_type: "discrete".to_owned(),
            driver: "nvidia".to_owned(),
            driver_info: String::new(),
            vendor_id: Some(0x10de),
            device_id: None,
        });
        let pinned = plan_machine_profile(
            "deb-x86",
            &sysfs,
            &env(&[
                ("OR_RENDER_GPU", "Intel"),
                ("OR_ENCODE_DEVICE", "vaapi"),
                ("OR_PROFILE_DEBUG", "1"),
            ]),
            &encoders,
            &w,
        );
        assert_eq!(pinned.render.adapter_name, "Intel UHD Graphics 770");
        assert_eq!(
            pinned
                .encode_selection("h264", 8)
                .unwrap()
                .encoder
                .as_deref(),
            Some("h264_vaapi")
        );
        assert!(
            pinned
                .overrides
                .active
                .iter()
                .any(|item| item.contains("OR_PROFILE_DEBUG"))
        );
        assert!(pinned.overrides.profile_debug);

        let unknown = plan_machine_profile(
            "deb-x86",
            &sysfs,
            &env(&[
                ("OR_RENDER_GPU", "no-such-gpu"),
                ("OR_ENCODE_DEVICE", "renderD999"),
                ("OR_DISABLE_HW_ENCODE", "1"),
            ]),
            &encoders,
            &w,
        );
        assert_eq!(
            unknown
                .encode_selection("h264", 8)
                .unwrap()
                .encoder
                .as_deref(),
            Some("libx264")
        );
        assert!(
            unknown
                .warnings
                .iter()
                .any(|warning| warning.contains("OR_RENDER_GPU=no-such-gpu"))
        );
        assert!(
            unknown
                .warnings
                .iter()
                .any(|warning| warning.contains("OR_ENCODE_DEVICE=renderD999"))
        );
        assert!(unknown.overrides.disable_hw_encode);
    }

    #[test]
    fn detect_once_initializer_runs_exactly_once_across_simulated_exports() {
        use std::sync::OnceLock;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let counter = AtomicUsize::new(0);
        let slot: OnceLock<MachineProfile> = OnceLock::new();
        let init = || {
            counter.fetch_add(1, Ordering::SeqCst);
            plan_machine_profile(
                "deb-x86",
                &base_sysfs(),
                &env(&[]),
                &EncoderProbeTable::default(),
                &WgpuAdapterSnapshot::default(),
            )
        };
        let first = slot.get_or_init(init);
        for _ in 0..25 {
            let again = slot.get_or_init(|| {
                counter.fetch_add(1, Ordering::SeqCst);
                panic!("profile must not be probed twice")
            });
            assert_eq!(again.fingerprint, first.fingerprint);
        }
        assert_eq!(counter.load(Ordering::SeqCst), 1);
    }
}
