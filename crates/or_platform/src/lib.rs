//! Portable OS adapter contract and path helpers.
//!
//! This crate carries no OS-specific code, no GPU/media dependencies and no
//! dynamic dispatch on render/export frame paths. A concrete adapter
//! (`or_os_adapter_deb_x86` first) implements [`PlatformAdapter`] and is chosen
//! statically at the composition root.

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command};
use std::sync::OnceLock;

pub mod garbage;
#[cfg(windows)]
pub mod windows_acl;

/// Hardware/OS facts measured once at startup and frozen for the process.
///
/// The adapter builds the profile from raw snapshots and runtime probe tables
/// (encoder opens, wgpu adapters). Media/render/export code reads the frozen
/// profile instead of re-probing the host on every job or frame.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum GpuVendor {
    Intel,
    Amd,
    Nvidia,
    #[default]
    Other,
}

impl GpuVendor {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Intel => "intel",
            Self::Amd => "amd",
            Self::Nvidia => "nvidia",
            Self::Other => "other",
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CpuInfoSnapshot {
    pub cpuinfo: String,
    pub meminfo: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CpuTopologySnapshot {
    pub physical_cores: Option<usize>,
    pub logical_cores: Option<usize>,
    pub performance_cores: Option<usize>,
    pub efficiency_cores: Option<usize>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DriNodeSnapshot {
    pub node: String,
    pub vendor_id: Option<String>,
    pub device_id: Option<String>,
    pub subsystem_vendor_id: Option<String>,
    pub subsystem_device_id: Option<String>,
    pub driver: Option<String>,
    pub pci_bdf: Option<String>,
    pub uevent: String,
    pub accessible_rw: bool,
    /// Adapter hint for PCI cards that are clearly discrete (NVIDIA) or when
    /// the OS exposes a discrete flag; `None` lets the planner infer it.
    pub discrete_hint: Option<bool>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SysfsSnapshot {
    pub cpu: CpuInfoSnapshot,
    pub topology: CpuTopologySnapshot,
    pub dri_nodes: Vec<DriNodeSnapshot>,
    pub dri_directory_present: bool,
    pub os_release: String,
    pub kernel: String,
    pub flatpak_info: Option<String>,
    pub app_tree_read_only: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct EnvSnapshot {
    pub vars: std::collections::BTreeMap<String, String>,
    pub portal_available: bool,
    pub xdg_open_present: bool,
    pub data_home_writable: bool,
    pub cache_home_writable: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct WgpuAdapterInfo {
    pub index: usize,
    pub name: String,
    pub backend: String,
    pub device_type: String,
    pub driver: String,
    pub driver_info: String,
    pub vendor_id: Option<u32>,
    pub device_id: Option<u32>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct WgpuAdapterSnapshot {
    pub adapters: Vec<WgpuAdapterInfo>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct EncoderProbeEntry {
    pub encoder: String,
    pub codec: String,
    pub vendor: Option<GpuVendor>,
    pub device: Option<String>,
    pub present: bool,
    pub opens_8bit: bool,
    pub opens_10bit: bool,
    pub max_dimension: u32,
    /// Whether this entry really runs on a hardware encoder on this host.
    ///
    /// `present`/`opens_*` alone cannot answer it: Media Foundation carries a
    /// software MFT on every Windows install, so `h264_mf` can open while
    /// encoding on the CPU. The probe fills this from the encoder's own
    /// hardware flag / vendor path (never from the name alone), and the
    /// planner reports a hardware lane only when this is true.
    pub hardware: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct EncoderProbeTable {
    pub entries: Vec<EncoderProbeEntry>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CpuProfile {
    pub vendor_id: String,
    pub model_name: String,
    pub physical_cores: u32,
    pub logical_cores: u32,
    pub performance_cores: Option<u32>,
    pub efficiency_cores: Option<u32>,
    pub simd: Vec<String>,
    pub memory_bytes: u64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct GpuProfile {
    pub node: String,
    pub vendor: GpuVendor,
    pub vendor_id: String,
    pub device_id: String,
    pub name: String,
    pub driver: String,
    pub pci_bdf: Option<String>,
    pub accessible_rw: bool,
    pub discrete: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RenderSelection {
    pub adapter_index: Option<u32>,
    pub adapter_name: String,
    pub backend: String,
    pub device_type: String,
    pub driver: String,
    pub pci_bdf: Option<String>,
    pub software_fallback: bool,
    pub reason: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct EncodeSelection {
    pub codec: String,
    pub bit_depth: u8,
    pub encoder: Option<String>,
    pub hardware: bool,
    pub software: bool,
    pub device: Option<String>,
    pub software_fallback: String,
    pub note: Option<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ThreadBudgets {
    pub decode: u32,
    pub preview_decode: u32,
    pub swscale: u32,
    pub png_workers: u32,
    pub audio_predecode: u32,
    pub libx264: u32,
    pub libvpx: u32,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MachineEnvironment {
    pub os_id: String,
    pub os_pretty_name: String,
    pub os_version_id: String,
    pub kernel: String,
    pub session_type: String,
    pub display_server: String,
    pub desktop_env: String,
    pub toolkit_hint: String,
    pub portal_available: bool,
    pub xdg_open_present: bool,
    pub flatpak: bool,
    pub sandbox: bool,
    pub flatpak_id: Option<String>,
    pub dri_accessible: bool,
    pub data_home_writable: bool,
    pub cache_home_writable: bool,
    pub app_tree_read_only: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MachineOverrides {
    pub render_gpu: Option<String>,
    pub encode_device: Option<String>,
    pub disable_hw_encode: bool,
    pub profile_debug: bool,
    pub active: Vec<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MachineProfile {
    pub adapter_id: String,
    pub cpu: CpuProfile,
    pub gpus: Vec<GpuProfile>,
    pub render: RenderSelection,
    pub encoders: Vec<EncodeSelection>,
    pub threads: ThreadBudgets,
    pub environment: MachineEnvironment,
    pub overrides: MachineOverrides,
    pub warnings: Vec<String>,
    pub fingerprint: String,
}

impl MachineProfile {
    /// The pre-chosen encoder lane for one codec and bit depth.
    pub fn encode_selection(&self, codec: &str, bit_depth: u8) -> Option<&EncodeSelection> {
        self.encoders
            .iter()
            .find(|entry| entry.codec == codec && entry.bit_depth == bit_depth)
    }

    /// The software lane that is always available when the hardware lane fails
    /// at runtime, for example `libx264` for H.264.
    pub fn software_encoder_for(&self, codec: &str, bit_depth: u8) -> Option<String> {
        if let Some(selection) = self.encode_selection(codec, bit_depth) {
            return Some(selection.software_fallback.clone());
        }
        self.encode_selection(codec, 8)
            .map(|selection| selection.software_fallback.clone())
    }
}

static MACHINE_PROFILE: OnceLock<MachineProfile> = OnceLock::new();

/// Freezes the process machine profile once. Returns the cached value on every
/// later call; the initializer — including every hardware probe — runs once.
pub fn machine_profile_or_init(init: impl FnOnce() -> MachineProfile) -> &'static MachineProfile {
    MACHINE_PROFILE.get_or_init(init)
}

/// The already-installed profile, if startup has frozen it.
pub fn installed_machine_profile() -> Option<&'static MachineProfile> {
    MACHINE_PROFILE.get()
}

/// Fallback profile for isolated crate tests before an adapter installs or a
/// composition root probes. Keeps the contract usable without OS state.
pub fn fallback_machine_profile(
    encoders: &EncoderProbeTable,
    wgpu: &WgpuAdapterSnapshot,
) -> MachineProfile {
    let logical = std::thread::available_parallelism()
        .map_or(1, |count| u32::try_from(count.get()).unwrap_or(u32::MAX))
        .max(1);
    let threads = ThreadBudgets {
        decode: logical.min(8),
        preview_decode: logical.min(8),
        swscale: logical.min(8),
        png_workers: logical.min(8),
        audio_predecode: logical.min(16),
        libx264: logical,
        libvpx: logical.min(16),
    };
    let mut warnings = Vec::new();
    if encoders.entries.is_empty() {
        warnings.push("no encoder probe table was supplied to the fallback profile".to_owned());
    }
    MachineProfile {
        adapter_id: "portable-fallback".to_owned(),
        cpu: CpuProfile {
            logical_cores: logical,
            physical_cores: logical,
            ..CpuProfile::default()
        },
        render: RenderSelection {
            backend: wgpu
                .adapters
                .first()
                .map(|adapter| adapter.backend.clone())
                .unwrap_or_else(|| "software".to_owned()),
            adapter_name: wgpu
                .adapters
                .first()
                .map(|adapter| adapter.name.clone())
                .unwrap_or_else(|| "llvmpipe".to_owned()),
            device_type: "cpu".to_owned(),
            software_fallback: true,
            reason: "portable fallback profile".to_owned(),
            ..RenderSelection::default()
        },
        encoders: software_encode_lanes(),
        threads,
        warnings,
        fingerprint: "fallback".to_owned(),
        ..MachineProfile::default()
    }
}

fn software_encode_lanes() -> Vec<EncodeSelection> {
    let lanes = [
        ("h264", 8, "libx264"),
        ("h264", 10, "libx264"),
        ("hevc", 8, "libx265"),
        ("hevc", 10, "libx265"),
        ("vp9", 8, "libvpx-vp9"),
        ("vp9", 10, "libvpx-vp9"),
        ("av1", 8, "libsvtav1"),
        ("av1", 10, "libsvtav1"),
    ];
    lanes
        .into_iter()
        .map(|(codec, bit_depth, fallback)| EncodeSelection {
            codec: codec.to_owned(),
            bit_depth,
            encoder: Some(fallback.to_owned()),
            hardware: false,
            software: true,
            device: None,
            software_fallback: fallback.to_owned(),
            note: None,
        })
        .collect()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OsFamily {
    Linux,
    MacOs,
    Windows,
    Android,
    Other,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Architecture {
    X86_64,
    Aarch64,
    Other,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IpcTransportKind {
    UnixSocket,
    WindowsNamedPipe,
    Unsupported,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SecretStoreKind {
    PrivateFiles0600,
    PlatformKeychain,
    PlatformCredentialStore,
    Unsupported,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FontDiscoveryKind {
    BundledOnly,
    SystemDirectories,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PixelOrder {
    Rgba,
    Bgra,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EncoderFamily {
    H264,
    Hevc,
    Av1,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PrivateFileMode {
    CreateNew,
    Truncate,
}

/// The native speech synthesizer an OS ships for system-voice narration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SystemVoiceKind {
    /// macOS `say` (writes WAV via `-o … --data-format`).
    Say,
    /// freedesktop `espeak-ng`/`espeak` (writes WAV via `-w`).
    Espeak,
    /// Windows SAPI 5 / OneCore through Windows PowerShell `System.Speech`
    /// (`SpeechSynthesizer.SetOutputToWaveFile`), text fed on UTF-8 stdin so
    /// non-ASCII scripts never travel through a command line / OEM code page.
    Sapi,
}

/// A system-voice program the host adapter found (or knows the OS ships).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SystemVoiceProgram {
    pub kind: SystemVoiceKind,
    pub program: std::path::PathBuf,
}

/// Static identity of one compiled adapter. Never a runtime probe.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RuntimeIdentity {
    pub adapter_id: &'static str,
    pub os: OsFamily,
    pub arch: Architecture,
    pub packaging: &'static str,
}

/// Static capability metadata owned by the adapter (compile-time facts).
///
/// Dynamic facts (GPU adapter, codec opens, 10-bit support, max canvas) belong
/// to the runtime probes in `or_render`/`or_media`, never here.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlatformCapabilities {
    pub identity: RuntimeIdentity,
    pub path_separator: char,
    pub case_sensitive_fs: bool,
    pub unix_mode_bits: bool,
    pub ipc_transport: IpcTransportKind,
    pub secret_store: SecretStoreKind,
    pub font_discovery: FontDiscoveryKind,
    pub viewer_pixel_order: PixelOrder,
    pub encoder_backends: &'static [&'static str],
    pub helper_suffix: &'static str,
    pub ffmpeg_library_rpath_token: &'static str,
    pub runtime_dir_env: Option<&'static str>,
}

/// Base directories resolved at call time from the process environment.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AppPaths {
    pub home: Option<PathBuf>,
    pub cache_home: Option<PathBuf>,
    pub config_home: Option<PathBuf>,
    pub data_home: Option<PathBuf>,
    pub runtime_dir: Option<PathBuf>,
    /// Base for short-lived host IPC/scratch directories (Linux baseline `/tmp`).
    pub runtime_temp_dir: Option<PathBuf>,
}

/// Which ONNX Runtime execution provider a host adapter can offer.
///
/// This is a *preference*, not a capability verdict: enabling the provider is
/// a guarded attempt at session creation, and a host that cannot create the
/// session through it falls back to the CPU provider. The shared `ort`
/// session builder asks the installed adapter once and never guesses OS
/// facts itself (`or_media::matting`, `or_audio::beats`).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum OnnxExecutionProvider {
    /// The CPU provider only (the default on every host).
    #[default]
    Cpu,
    /// Windows DirectML over Direct3D 12 hardware (guarded, CPU fallback).
    DirectMl,
}

/// Filesystem hints for hardware probes (never a capability verdict).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HardwareHints {
    pub drm_render_nodes: Vec<PathBuf>,
    pub vaapi_device_present: bool,
}

/// Dynamic loader facts the host adapter exposes as values instead of letting
/// shared crates read process maps or loader search-path variables themselves.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LoaderHints {
    pub search_paths: Vec<PathBuf>,
    pub rpath_token: &'static str,
    /// Path of a currently mapped library matching the requested needle.
    pub loaded_library_path: Option<String>,
}

pub trait PlatformAdapter: Send + Sync + 'static {
    fn identity(&self) -> RuntimeIdentity;
    fn capabilities(&self) -> PlatformCapabilities;
    fn paths(&self) -> AppPaths;

    fn create_private_dir(&self, path: &Path) -> io::Result<()>;
    fn open_private_file(&self, path: &Path, mode: PrivateFileMode) -> io::Result<File>;
    fn restrict_private_file(&self, path: &Path) -> io::Result<()>;

    fn write_private_file(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        let mut file = self.open_private_file(path, PrivateFileMode::Truncate)?;
        file.write_all(bytes)?;
        file.flush()
    }

    fn replace_file(&self, source: &Path, destination: &Path) -> io::Result<()>;
    fn sync_parent(&self, parent: &Path) -> io::Result<()>;
    fn set_executable(&self, path: &Path) -> io::Result<()>;

    fn process_is_alive(&self, pid: u32) -> bool;
    fn terminate_process(&self, pid: u32);
    fn terminate_child_processes(&self, pid: u32) -> Result<(), String>;
    fn kill_process_tree(&self, pid: u32) -> Result<(), String>;

    fn encoder_candidates(&self, family: EncoderFamily) -> &'static [&'static str];
    fn helper_binary_name(&self, base: &str) -> String;
    fn dynamic_library_search_paths(&self) -> Vec<PathBuf>;
    fn packaged_library_dir(&self, executable: &Path) -> Option<PathBuf>;
    fn loaded_library_path(&self, needle: &str) -> Option<String>;

    /// Environment overrides that put `library_dir` on THIS host's dynamic
    /// loader search path, for a child process a verb spawns (a prefix
    /// `ffmpeg`/`ffprobe`, a helper). The adapter owns the variable name for
    /// its OS, so no shared crate spells a loader rule. The default is empty
    /// (no override).
    fn loader_environment(&self, _library_dir: &Path) -> Vec<(String, OsString)> {
        Vec::new()
    }

    fn loader_hints(&self, library_needle: Option<&str>) -> LoaderHints {
        LoaderHints {
            search_paths: self.dynamic_library_search_paths(),
            rpath_token: self.capabilities().ffmpeg_library_rpath_token,
            loaded_library_path: library_needle.and_then(|needle| self.loaded_library_path(needle)),
        }
    }

    fn hardware_hints(&self) -> HardwareHints;
    fn system_font_directories(&self) -> Vec<PathBuf>;

    /// The ONNX Runtime execution provider this host prefers for model
    /// inference (matting, beat detection). The default is CPU everywhere;
    /// the Windows adapter names DirectML only when the machine actually has
    /// a Direct3D 12 hardware adapter and the system `DirectML.dll`. Every
    /// session creation is guarded: an EP that cannot be created or fails a
    /// run falls back to CPU and the session is rebuilt on the CPU provider.
    fn onnx_execution_provider(&self) -> OnnxExecutionProvider {
        OnnxExecutionProvider::Cpu
    }

    /// Asks the platform allocator to hand freed heap pages back to the OS.
    ///
    /// Closing a project frees its decoders, textures and caches, but glibc keeps
    /// per-thread arenas mapped after a burst of large allocations — a process
    /// back at Home held ~900 MB of resident memory that was free but still
    /// mapped. Linux/glibc answers `malloc_trim(0)`; platforms whose allocator
    /// already returns large blocks on free keep the no-op default.
    fn release_freed_heap(&self) {}

    /// Builds the immutable process machine profile from raw OS snapshots and
    /// the runtime encoder/wgpu probe tables. Adapters override this with their
    /// pure parser/planner; the default keeps isolated tests working.
    fn machine_profile(
        &self,
        encoders: &EncoderProbeTable,
        wgpu: &WgpuAdapterSnapshot,
    ) -> MachineProfile {
        fallback_machine_profile(encoders, wgpu)
    }

    /// Re-plans only the encoder lanes of an already-built profile.
    ///
    /// Startup builds the machine profile without probing encoders (opening
    /// FFmpeg encoders and loading libva/iHD on Linux is not needed to show
    /// Home). Surfaces that need to know which encoder will open — the
    /// Performance report, the Export dialog's plan, a hardware-encode runtime
    /// fallback — call this with the probe table, which triggers that probe on
    /// demand. The default reuses the fallback planner's software-only lanes.
    fn machine_encoder_selections(
        &self,
        _profile: &MachineProfile,
        encoders: &EncoderProbeTable,
    ) -> Vec<EncodeSelection> {
        fallback_machine_profile(encoders, &WgpuAdapterSnapshot::default()).encoders
    }

    /// Active VPN interface IPv4 addresses the Web host may bind safely.
    fn vpn_ipv4_addresses(&self) -> Vec<std::net::IpAddr> {
        Vec::new()
    }

    /// Directories searched for a bare program name (before/in addition to PATH).
    fn program_search_directories(&self) -> Vec<PathBuf> {
        Vec::new()
    }

    /// Locate a bare executable in the adapter's standard directories or PATH.
    fn find_program(&self, name: &str) -> Option<PathBuf> {
        let mut directories = self.program_search_directories();
        if let Some(path) = std::env::var_os("PATH") {
            directories.extend(std::env::split_paths(&path));
        }
        find_in_directories(&directories, name)
    }

    /// Applies the host's process-creation rules to a child command before it
    /// is spawned (Windows: `CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP` and a
    /// Job Object with `KILL_ON_JOB_CLOSE`). The default leaves the command as
    /// it is; shared crates call [`spawn_child`](Self::spawn_child) instead of
    /// `Command::spawn` and never write a `#[cfg(windows)]` of their own.
    fn configure_child_process(&self, _command: &mut Command) {}

    /// Spawns a helper/harness child under the host's process-creation rules.
    fn spawn_child(&self, command: &mut Command) -> io::Result<Child> {
        self.configure_child_process(command);
        command.spawn()
    }

    /// Installs a run-once callback for a graceful process termination request
    /// (`SIGTERM` on POSIX). The hook runs on a background thread before the
    /// process exits so the app can release its children — the ACP harness
    /// process group — instead of leaving them orphaned when the parent is
    /// signalled. The default does nothing (Windows has no SIGTERM: its
    /// process-creation rules already put a child in a Job Object with
    /// `KILL_ON_JOB_CLOSE`). Returns true when the hook was installed.
    fn install_terminate_hook(&self, _hook: Box<dyn Fn() + Send + 'static>) -> bool {
        false
    }

    /// The invocation that runs a generated script file (the companion tool
    /// runner): POSIX `/bin/sh <script>`; Windows `cmd.exe /d /s /c call
    /// "<script>"` under the UTF-8 code page.
    fn run_script_command(&self, script: &Path) -> (PathBuf, Vec<String>) {
        (
            PathBuf::from("/bin/sh"),
            vec![script.to_string_lossy().into_owned()],
        )
    }

    /// A cheap file-identity pair `(inode, changed_ns)` a content digest uses
    /// to notice an in-place rewrite on a filesystem that keeps ctime/inode
    /// (Unix). Windows NTFS has no such cheap change counter through `std`;
    /// the default answers `(0, 0)` and the digest relies on size+mtime there.
    fn file_change_identity(&self, _metadata: &std::fs::Metadata) -> (u64, i128) {
        (0, 0)
    }

    /// The host's command-interpreter invocation for a user-typed shell
    /// command (the narration dialog's *custom* local engine command).
    ///
    /// Default: POSIX `/bin/sh -lc <command>`. Windows: `cmd.exe /d /s /c` with
    /// the UTF-8 code page so a command whose path has Vietnamese diacritics
    /// runs intact.
    fn shell_command(&self, command: &str) -> (PathBuf, Vec<String>) {
        (
            PathBuf::from("/bin/sh"),
            vec!["-lc".to_owned(), command.to_owned()],
        )
    }

    /// Appends one *shell command line* argument to a `Command` without
    /// re-quoting it. Windows `cmd.exe /c` needs its command line verbatim:
    /// std's normal argument quoting escapes embedded `"` as `\"`, which cmd
    /// does not understand (`'\"C:\path\x.cmd\"' is not recognized`). The
    /// default is a plain `arg`; the Windows adapter overrides it with
    /// `CommandExt::raw_arg`.
    fn append_shell_command_line(&self, command: &mut Command, command_line: &str) {
        command.arg(command_line);
    }

    /// The native system speech synthesizer on this host, when the OS ships one
    /// the adapter knows how to drive without a `#[cfg]` in `or_web`.
    fn system_voice_program(&self) -> Option<SystemVoiceProgram> {
        None
    }

    /// The agent-workspace `tools/or` launcher this host needs: the launcher
    /// file name and its bytes. POSIX writes an executable `#!/bin/sh` script;
    /// Windows writes a UTF-8 `.cmd` with `chcp 65001` and `%%` escaping so a
    /// user folder with spaces, `&`, `(`, `)` or Vietnamese diacritics works.
    fn workspace_cli_launcher(&self, or_cli: &Path) -> (String, Vec<u8>) {
        let quoted = shell_single_quote(&or_cli.to_string_lossy());
        (
            "or".to_owned(),
            format!(
                "#!/bin/sh\n# Generated by Opencut Reinforced; rewritten on every assistant connection.\ntarget={quoted}\nif [ ! -x \"$target\" ]; then\n  printf 'tools/or: the or CLI is missing at %s\\n' \"$target\" >&2\n  exit 127\nfi\nexec \"$target\" \"$@\"\n"
            )
            .into_bytes(),
        )
    }

    /// Recreates a symbolic link at `link` pointing at `target` (copying an
    /// engine tree). The default is an unprivileged symlink on Unix and
    /// unsupported elsewhere: Windows needs `SeCreateSymbolicLinkPrivilege`
    /// (or Developer Mode), so a caller copies the file instead.
    fn recreate_symlink(&self, _target: &Path, _link: &Path) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "symbolic links are not created by this host adapter",
        ))
    }

    /// Spawns a process that must outlive the app (the self-updater installer).
    /// On Windows the child is NOT placed in the host job object, so closing the
    /// app to let Setup replace its files cannot kill Setup itself; the default
    /// is the same as [`spawn_child`](Self::spawn_child).
    fn spawn_detached(&self, command: &mut Command) -> io::Result<Child> {
        command.spawn()
    }

    /// Whether a failed atomic replace reports a destination held open by
    /// another process (Windows sharing violation). POSIX has no such code.
    fn replace_failure_is_destination_busy(&self, _error: &io::Error) -> bool {
        false
    }

    /// The one app-owned **data** folder for this host.
    ///
    /// Linux keeps `data_home/opencut-reinforced`; macOS is
    /// `data_home/io.github.huou07.orApp` (the folder `path_provider`'s
    /// `getApplicationSupportDirectory()` answers to), and either honours the
    /// test override `OR_DATA_ROOT`, which names the folder itself rather than
    /// its parent. Shared crates ask this question instead of concatenating an
    /// app-name literal, so a second root cannot grow beside the first.
    fn app_data_root(&self) -> Option<PathBuf> {
        if let Some(root) = absolute_env_path("OR_DATA_ROOT") {
            return Some(root);
        }
        self.paths()
            .data_home
            .map(|root| root.join("opencut-reinforced"))
    }

    /// The one **cache** folder the app owns (`OR_CACHE_ROOT` names it itself).
    /// Distinct from a build cache: the app may clear this at will.
    fn app_cache_root(&self) -> Option<PathBuf> {
        if let Some(root) = absolute_env_path("OR_CACHE_ROOT") {
            return Some(root);
        }
        self.paths()
            .cache_home
            .map(|root| root.join("opencut-reinforced"))
    }

    /// The one **application-support** folder the UI's state lives in: the
    /// agent workspace, assistant sessions, editor settings, the local TTS
    /// engine folder.
    ///
    /// Linux keeps the CMake application id `io.github.huou07.or_app` (what
    /// `path_provider`'s `getApplicationSupportDirectory()` returns for a
    /// registered GApplication); macOS is the bundle-id data root. Either
    /// honours `OR_DATA_ROOT`, so an isolated run (or a `.local` bundle) never
    /// writes beside a real install. Dart's `HostPlatform.appSupportDirectory`
    /// follows the same rule.
    fn app_support_root(&self) -> Option<PathBuf> {
        if let Some(root) = absolute_env_path("OR_DATA_ROOT") {
            return Some(root);
        }
        self.paths()
            .data_home
            .map(|root| root.join("io.github.huou07.or_app"))
    }

    /// The directory a Unix-socket endpoint should be created under.
    ///
    /// Darwin's `sun_path` is 104 bytes and `TMPDIR` is a `/var/folders/.../T`
    /// path, so macOS shortens the per-endpoint directory name; the default
    /// keeps the Linux baseline (`runtime_temp_dir`).
    fn socket_runtime_base(&self) -> Option<PathBuf> {
        self.paths().runtime_temp_dir
    }

    /// Whether a file-system name is ignored by a folder scan on this host
    /// because the OS writes it as metadata (`.DS_Store`, AppleDouble `._*`).
    fn is_host_metadata_name(&self, _name: &str) -> bool {
        false
    }

    /// Pairs of file names in one folder that collide on this host's
    /// filesystem because it folds letter case (APFS, NTFS).
    ///
    /// A folder import refuses the ambiguous pair instead of silently
    /// overwriting one file with the other. The default answers empty for a
    /// case-sensitive filesystem (`deb-x86`); the macOS and Windows adapters
    /// reuse their `find_case_collisions` guard. The pair order is
    /// deterministic (`first < second`, then sorted).
    fn find_case_collisions(&self, _names: &[String]) -> Vec<(String, String)> {
        Vec::new()
    }

    /// The OS-specific garbage-clean policy for `or garbage clean`.
    ///
    /// The adapter owns the allowlist (which app cache, temp, log, partial
    /// download and old-installer locations OR writes on this host) and the
    /// protected roots (canonical app data, user projects and backups). The
    /// shared engine in [`garbage`] measures and removes only what the adapter
    /// names. The default answers an empty policy, so a host without an
    /// adapter cleans nothing instead of guessing.
    fn garbage_policy(&self) -> garbage::GarbagePolicy {
        garbage::GarbagePolicy::default()
    }

    /// Whether a removal failure reports that another process holds the file
    /// open (Windows sharing violation / access denied, POSIX `EBUSY`). A
    /// `true` answer records the file as `skipped_in_use` and lets the rest of
    /// the target continue; a `false` answer is a real error.
    fn removal_failure_is_in_use(&self, _error: &io::Error) -> bool {
        false
    }

    /// Total and free bytes of the filesystem holding `path`, when the host
    /// can measure it. Used by `or garbage clean` for its `df before/after`
    /// lines; `None` leaves them out instead of guessing.
    fn disk_usage(&self, _path: &Path) -> Option<(u64, u64)> {
        None
    }
}

/// Executable suffixes a bare program name may carry on this host.
///
/// ASCII only, in the order CreateProcess can run them: `.exe`, `.cmd`, `.bat`,
/// `.com`, then the bare POSIX-style name. `PATHEXT` lists them by default
/// (case-insensitive on NTFS). The **bare name comes last**: an npm global
/// folder on Windows holds both `npm` (a POSIX shell script) and `npm.cmd`, and
/// `CreateProcess` cannot run the extensionless script (`%1 is not a valid
/// Win32 application`, os error 193) — the runnable `.cmd`/`.exe` shim must win.
const WINDOWS_EXECUTABLE_SUFFIXES: &[&str] = &[".exe", ".cmd", ".bat", ".com", ""];

/// The candidate file names for `name` on Windows, in resolution order:
/// `.exe`/`.cmd`/`.bat`/`.com` first (then the rest of `PATHEXT`), and the bare
/// name last. Pure so the order is testable on every host.
fn windows_executable_candidates(name: &str, pathext: &[String]) -> Vec<String> {
    let mut candidates: Vec<String> = WINDOWS_EXECUTABLE_SUFFIXES
        .iter()
        .map(|suffix| format!("{name}{suffix}"))
        .collect();
    for suffix in pathext {
        let candidate = format!("{name}{suffix}");
        if !candidates.contains(&candidate) {
            // A PATHEXT suffix that is not in the default list runs before the
            // bare name: the bare name is the last resort.
            let bare = name.to_string();
            let insert_at = candidates
                .iter()
                .position(|existing| existing == &bare)
                .unwrap_or(candidates.len());
            candidates.insert(insert_at, candidate);
        }
    }
    candidates
}

/// Finds `name` in `directories`, trying the host's executable suffixes.
///
/// Unix: the bare name. Windows: the suffixes in [`WINDOWS_EXECUTABLE_SUFFIXES`]
/// (plus the `PATHEXT` entries when the variable is set), so `uv`, `uv.exe` and
/// an npm `.cmd` shim all resolve, with the runnable `.exe`/`.cmd` winning over
/// an extensionless POSIX script of the same name. Never consulted for a runtime
/// link dependency — only for optional tools and harnesses.
pub fn find_in_directories(directories: &[PathBuf], name: &str) -> Option<PathBuf> {
    if cfg!(windows) {
        let from_pathext: Vec<String> = std::env::var_os("PATHEXT")
            .map(|value| {
                value
                    .to_string_lossy()
                    .split(';')
                    .map(str::trim)
                    .filter(|entry| !entry.is_empty())
                    .map(str::to_ascii_lowercase)
                    .collect()
            })
            .unwrap_or_default();
        let has_explicit_suffix = Path::new(name).extension().is_some_and(|ext| {
            matches!(
                ext.to_string_lossy().to_ascii_lowercase().as_str(),
                "exe" | "cmd" | "bat" | "com"
            )
        });
        for directory in directories {
            let direct = directory.join(name);
            if has_explicit_suffix {
                if direct.is_file() {
                    return Some(direct);
                }
                continue;
            }
            for candidate in windows_executable_candidates(name, &from_pathext) {
                let path = directory.join(candidate);
                if path.is_file() {
                    return Some(path);
                }
            }
        }
        return None;
    }
    directories
        .iter()
        .map(|directory| directory.join(name))
        .find(|candidate| candidate.is_file())
}

/// Quotes one POSIX-shell word the way `sh` reads it: `'…'` with every embedded
/// `'` written as `'\''`.
fn shell_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// A non-empty, absolute path from an environment variable; relative values
/// are ignored so an override never depends on the process working directory.
fn absolute_env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

/// Whether a single filename is safe on the strictest desktop target (Windows),
/// so a project/export created anywhere does not create unopenable garbage.
pub fn portable_file_name_is_safe(name: &str) -> bool {
    if name.is_empty() || name == "." || name == ".." || name.ends_with(['.', ' ']) {
        return false;
    }
    if name.chars().any(|character| {
        character.is_control()
            || matches!(
                character,
                '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
            )
    }) {
        return false;
    }
    let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return false;
    }
    let reserved_port = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|suffix| suffix.len() == 1 && matches!(suffix.as_bytes()[0], b'1'..=b'9'));
    !reserved_port
}

/// Normalize a relative path to forward-slash form for `.orproj` storage.
///
/// Rejects absolute paths, parent traversal and any component that would be
/// illegal or ambiguous on another desktop target.
pub fn portable_relative_path(path: &Path) -> Option<String> {
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => {
                let text = part.to_str()?;
                if !portable_file_name_is_safe(text) {
                    return None;
                }
                parts.push(text);
            }
            _ => return None,
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

/// Whether a process with this sandbox evidence runs inside a Flatpak sandbox.
///
/// Flatpak sets `FLATPAK_ID` in the environment and mounts a `/.flatpak-info`
/// file at the sandbox root. Either fact is enough: some launchers clear the
/// variable while the mount remains, and `flatpak run --env` can add the
/// variable to a process that is already sandboxed. Pure so tests can feed both
/// facts without a sandbox.
pub fn flatpak_sandbox_evidence(flatpak_id: Option<&str>, flatpak_info_present: bool) -> bool {
    flatpak_id.is_some_and(|value| !value.trim().is_empty()) || flatpak_info_present
}

/// Whether the running process is inside a Flatpak sandbox.
///
/// Reads the two facts [`flatpak_sandbox_evidence`] takes: the `FLATPAK_ID`
/// variable and the `/.flatpak-info` mount. A `.deb`, macOS, Windows or Android
/// process answers `false`.
pub fn is_flatpak_sandbox() -> bool {
    let flatpak_id = std::env::var_os("FLATPAK_ID");
    flatpak_sandbox_evidence(
        flatpak_id.as_deref().and_then(|value| value.to_str()),
        std::path::Path::new("/.flatpak-info").is_file(),
    )
}

/// Install the process-wide adapter selected at the composition root.
///
/// Returns `false` when an adapter was already installed. The install happens
/// once from `or_app_bridge::platform` / the CLI startup; direct crate tests
/// that do not install one get [`host`]'s portable fallback.
pub fn install_host(adapter: &'static dyn PlatformAdapter) -> bool {
    HOST.set(adapter).is_ok()
}

/// The process-wide static adapter, or the portable fallback before install.
pub fn host() -> &'static dyn PlatformAdapter {
    match HOST.get() {
        Some(adapter) => *adapter,
        None => &FALLBACK,
    }
}

static HOST: OnceLock<&'static dyn PlatformAdapter> = OnceLock::new();
static FALLBACK: PortableFallback = PortableFallback;

/// Portable std-only fallback used by isolated crate tests before a concrete
/// adapter is installed. Production hosts install the adapter at their
/// composition root; this type is never the Debian host's identity.
struct PortableFallback;

impl PlatformAdapter for PortableFallback {
    fn identity(&self) -> RuntimeIdentity {
        let os = match std::env::consts::OS {
            "linux" => OsFamily::Linux,
            "macos" => OsFamily::MacOs,
            "windows" => OsFamily::Windows,
            "android" => OsFamily::Android,
            _ => OsFamily::Other,
        };
        let arch = match std::env::consts::ARCH {
            "x86_64" => Architecture::X86_64,
            "aarch64" => Architecture::Aarch64,
            _ => Architecture::Other,
        };
        RuntimeIdentity {
            adapter_id: "portable-fallback",
            os,
            arch,
            packaging: "fallback",
        }
    }

    fn capabilities(&self) -> PlatformCapabilities {
        PlatformCapabilities {
            identity: self.identity(),
            path_separator: '/',
            case_sensitive_fs: true,
            unix_mode_bits: false,
            ipc_transport: IpcTransportKind::Unsupported,
            secret_store: SecretStoreKind::Unsupported,
            font_discovery: FontDiscoveryKind::BundledOnly,
            viewer_pixel_order: PixelOrder::Rgba,
            encoder_backends: &[],
            helper_suffix: "",
            ffmpeg_library_rpath_token: "",
            runtime_dir_env: None,
        }
    }

    fn paths(&self) -> AppPaths {
        let env_path = |name: &str| {
            std::env::var_os(name)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };
        if cfg!(windows) {
            // Windows: USERPROFILE is the home, LOCALAPPDATA the data/cache
            // base, TEMP the runtime base. XDG_* is a freedesktop convention a
            // Windows launcher never sets and honoring it would split the one
            // data root into a second folder.
            let home = env_path("USERPROFILE").or_else(|| env_path("HOME"));
            let local = env_path("LOCALAPPDATA")
                .or_else(|| env_path("USERPROFILE").map(|home| home.join("AppData").join("Local")));
            let runtime = env_path("TEMP")
                .or_else(|| env_path("TMP"))
                .or_else(|| local.clone())
                .or_else(|| Some(std::env::temp_dir()));
            return AppPaths {
                config_home: env_path("APPDATA").or_else(|| local.clone()),
                data_home: local.clone(),
                cache_home: local,
                runtime_dir: runtime.clone(),
                runtime_temp_dir: runtime,
                home,
            };
        }
        let home = env_path("HOME").or_else(|| env_path("USERPROFILE"));
        AppPaths {
            cache_home: env_path("XDG_CACHE_HOME")
                .or_else(|| home.as_ref().map(|home| home.join(".cache"))),
            config_home: env_path("XDG_CONFIG_HOME")
                .or_else(|| home.as_ref().map(|home| home.join(".config"))),
            data_home: env_path("XDG_DATA_HOME")
                .or_else(|| home.as_ref().map(|home| home.join(".local/share"))),
            runtime_dir: env_path("XDG_RUNTIME_DIR").or_else(|| Some(std::env::temp_dir())),
            runtime_temp_dir: Some(std::env::temp_dir()),
            home,
        }
    }

    fn create_private_dir(&self, path: &Path) -> io::Result<()> {
        std::fs::create_dir(path)
    }

    fn open_private_file(&self, path: &Path, mode: PrivateFileMode) -> io::Result<File> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true);
        match mode {
            PrivateFileMode::CreateNew => {
                options.create_new(true);
            }
            PrivateFileMode::Truncate => {
                options.create(true).truncate(true);
            }
        }
        options.open(path)
    }

    fn restrict_private_file(&self, _path: &Path) -> io::Result<()> {
        Ok(())
    }

    fn replace_file(&self, source: &Path, destination: &Path) -> io::Result<()> {
        #[cfg(windows)]
        {
            return windows_acl::replace_file(source, destination);
        }
        #[cfg(not(windows))]
        {
            std::fs::rename(source, destination)
        }
    }

    fn sync_parent(&self, parent: &Path) -> io::Result<()> {
        // Windows: the atomic replace used MOVEFILE_WRITE_THROUGH; opening a
        // directory as a File to fsync it is not a Windows operation.
        #[cfg(windows)]
        {
            let _ = parent;
            Ok(())
        }
        #[cfg(not(windows))]
        {
            File::open(parent)?.sync_all()
        }
    }

    fn set_executable(&self, _path: &Path) -> io::Result<()> {
        Ok(())
    }

    fn process_is_alive(&self, _pid: u32) -> bool {
        false
    }

    fn terminate_process(&self, _pid: u32) {}

    fn terminate_child_processes(&self, _pid: u32) -> Result<(), String> {
        Ok(())
    }

    fn kill_process_tree(&self, _pid: u32) -> Result<(), String> {
        Ok(())
    }

    fn encoder_candidates(&self, family: EncoderFamily) -> &'static [&'static str] {
        match family {
            EncoderFamily::H264 => &["libx264"],
            EncoderFamily::Hevc => &["libx265"],
            EncoderFamily::Av1 => &["libsvtav1", "libaom-av1"],
        }
    }

    fn helper_binary_name(&self, base: &str) -> String {
        if cfg!(windows) {
            format!("{base}.exe")
        } else {
            base.to_owned()
        }
    }

    fn dynamic_library_search_paths(&self) -> Vec<PathBuf> {
        Vec::new()
    }

    fn packaged_library_dir(&self, _executable: &Path) -> Option<PathBuf> {
        None
    }

    fn loaded_library_path(&self, _needle: &str) -> Option<String> {
        None
    }

    fn hardware_hints(&self) -> HardwareHints {
        HardwareHints::default()
    }

    fn system_font_directories(&self) -> Vec<PathBuf> {
        Vec::new()
    }

    fn recreate_symlink(&self, target: &Path, link: &Path) -> io::Result<()> {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(target, link)
        }
        #[cfg(not(unix))]
        {
            let _ = (target, link);
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "symbolic links are not created by this host adapter",
            ))
        }
    }
}

/// Minimal test double: std filesystem operations with fixed identity/paths,
/// so core/contract tests need no OS adapter.
#[derive(Clone, Debug)]
pub struct MockPlatformAdapter {
    pub identity: RuntimeIdentity,
    pub paths: AppPaths,
    pub render_nodes: Vec<PathBuf>,
}

impl Default for MockPlatformAdapter {
    fn default() -> Self {
        Self {
            identity: RuntimeIdentity {
                adapter_id: "mock",
                os: OsFamily::Other,
                arch: Architecture::Other,
                packaging: "test",
            },
            paths: AppPaths::default(),
            render_nodes: Vec::new(),
        }
    }
}

impl PlatformAdapter for MockPlatformAdapter {
    fn identity(&self) -> RuntimeIdentity {
        self.identity
    }

    fn capabilities(&self) -> PlatformCapabilities {
        PlatformCapabilities {
            identity: self.identity,
            path_separator: '/',
            case_sensitive_fs: true,
            unix_mode_bits: false,
            ipc_transport: IpcTransportKind::Unsupported,
            secret_store: SecretStoreKind::Unsupported,
            font_discovery: FontDiscoveryKind::BundledOnly,
            viewer_pixel_order: PixelOrder::Rgba,
            encoder_backends: &["mock"],
            helper_suffix: "",
            ffmpeg_library_rpath_token: "",
            runtime_dir_env: None,
        }
    }

    fn paths(&self) -> AppPaths {
        self.paths.clone()
    }

    fn create_private_dir(&self, path: &Path) -> io::Result<()> {
        std::fs::create_dir(path)
    }

    fn open_private_file(&self, path: &Path, mode: PrivateFileMode) -> io::Result<File> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true);
        match mode {
            PrivateFileMode::CreateNew => {
                options.create_new(true);
            }
            PrivateFileMode::Truncate => {
                options.create(true).truncate(true);
            }
        }
        options.open(path)
    }

    fn restrict_private_file(&self, _path: &Path) -> io::Result<()> {
        Ok(())
    }

    fn replace_file(&self, source: &Path, destination: &Path) -> io::Result<()> {
        std::fs::rename(source, destination)
    }

    fn sync_parent(&self, parent: &Path) -> io::Result<()> {
        // Windows: the atomic replace used MOVEFILE_WRITE_THROUGH; opening a
        // directory as a File to fsync it is not a Windows operation.
        #[cfg(windows)]
        {
            let _ = parent;
            Ok(())
        }
        #[cfg(not(windows))]
        {
            File::open(parent)?.sync_all()
        }
    }

    fn set_executable(&self, _path: &Path) -> io::Result<()> {
        Ok(())
    }

    fn process_is_alive(&self, _pid: u32) -> bool {
        false
    }

    fn terminate_process(&self, _pid: u32) {}

    fn terminate_child_processes(&self, _pid: u32) -> Result<(), String> {
        Ok(())
    }

    fn kill_process_tree(&self, _pid: u32) -> Result<(), String> {
        Ok(())
    }

    fn encoder_candidates(&self, _family: EncoderFamily) -> &'static [&'static str] {
        &["mock"]
    }

    fn helper_binary_name(&self, base: &str) -> String {
        if cfg!(windows) {
            format!("{base}.exe")
        } else {
            base.to_owned()
        }
    }

    fn dynamic_library_search_paths(&self) -> Vec<PathBuf> {
        Vec::new()
    }

    fn packaged_library_dir(&self, _executable: &Path) -> Option<PathBuf> {
        None
    }

    fn loaded_library_path(&self, _needle: &str) -> Option<String> {
        None
    }

    fn hardware_hints(&self) -> HardwareHints {
        HardwareHints {
            vaapi_device_present: !self.render_nodes.is_empty(),
            drm_render_nodes: self.render_nodes.clone(),
        }
    }

    fn system_font_directories(&self) -> Vec<PathBuf> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_file_names_reject_windows_illegal_and_reserved_names() {
        for good in ["clip.mp4", "project.orproj", "a-b_c 1.mkv", "CONtract.mov"] {
            assert!(
                portable_file_name_is_safe(good),
                "{good} should be portable"
            );
        }
        for bad in [
            "",
            ".",
            "..",
            "trail.",
            "trail ",
            "a/b",
            "a\\b",
            "a:b",
            "a*b",
            "a|b",
            "CON",
            "con.mp4",
            "PRN.txt",
            "AUX",
            "NUL.mov",
            "COM1",
            "com9.log",
            "LPT3",
            "bad\u{0007}name",
        ] {
            assert!(!portable_file_name_is_safe(bad), "{bad:?} must be refused");
        }
    }

    #[test]
    fn portable_relative_paths_use_forward_slashes_and_reject_escape() {
        assert_eq!(
            portable_relative_path(Path::new("media/clip 1.mp4")).as_deref(),
            Some("media/clip 1.mp4")
        );
        for bad in [
            Path::new("/abs/clip.mp4"),
            Path::new("media/../clip.mp4"),
            Path::new("./clip.mp4"),
            Path::new("media/CON.mp4"),
            Path::new(""),
        ] {
            assert_eq!(portable_relative_path(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn flatpak_sandbox_evidence_requires_a_flatpak_variable_or_mount() {
        assert!(flatpak_sandbox_evidence(
            Some("io.github.huou07.or_app"),
            false
        ));
        assert!(flatpak_sandbox_evidence(None, true));
        assert!(flatpak_sandbox_evidence(
            Some("io.github.huou07.or_app"),
            true
        ));
        assert!(!flatpak_sandbox_evidence(None, false));
        assert!(!flatpak_sandbox_evidence(Some(""), false));
        assert!(!flatpak_sandbox_evidence(Some("  "), false));
    }

    #[test]
    fn app_roots_default_to_the_documented_folders_from_data_and_cache_home() {
        // The contract honours OR_DATA_ROOT/OR_CACHE_ROOT on every host; a lane
        // that exports one (an isolated Windows test run) must see the override,
        // not the data_home-derived default.
        let data_override = std::env::var_os("OR_DATA_ROOT")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .filter(|path| path.is_absolute());
        let cache_override = std::env::var_os("OR_CACHE_ROOT")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .filter(|path| path.is_absolute());
        let adapter = MockPlatformAdapter {
            paths: AppPaths {
                data_home: Some(PathBuf::from("/mock/data")),
                cache_home: Some(PathBuf::from("/mock/cache")),
                ..AppPaths::default()
            },
            ..MockPlatformAdapter::default()
        };
        assert_eq!(
            adapter.app_data_root(),
            Some(
                data_override
                    .clone()
                    .unwrap_or_else(|| PathBuf::from("/mock/data").join("opencut-reinforced"))
            )
        );
        assert_eq!(
            adapter.app_cache_root(),
            Some(
                cache_override
                    .unwrap_or_else(|| PathBuf::from("/mock/cache").join("opencut-reinforced"))
            )
        );
        assert_eq!(
            adapter.app_support_root(),
            Some(
                data_override
                    .unwrap_or_else(|| PathBuf::from("/mock/data").join("io.github.huou07.or_app"))
            )
        );
    }

    #[test]
    fn mock_adapter_exercises_paths_and_private_files_without_os_state() {
        let scratch = or_scratch::Scratch::new("or-platform-mock");
        let adapter = MockPlatformAdapter {
            paths: AppPaths {
                home: Some(PathBuf::from("/mock/home")),
                cache_home: Some(PathBuf::from("/mock/cache")),
                ..AppPaths::default()
            },
            ..MockPlatformAdapter::default()
        };
        assert_eq!(adapter.identity().adapter_id, "mock");
        assert_eq!(
            adapter.paths().cache_home,
            Some(PathBuf::from("/mock/cache"))
        );
        assert_eq!(adapter.capabilities().viewer_pixel_order, PixelOrder::Rgba);
        let dir = scratch.path().join("private");
        adapter.create_private_dir(&dir).unwrap();
        let file = dir.join("secret");
        adapter.write_private_file(&file, b"one").unwrap();
        adapter.write_private_file(&file, b"two").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"two");
        let published = dir.join("published");
        adapter.replace_file(&file, &published).unwrap();
        assert_eq!(std::fs::read(&published).unwrap(), b"two");
        assert_eq!(
            adapter.helper_binary_name("ffmpeg"),
            format!("ffmpeg{}", std::env::consts::EXE_SUFFIX)
        );
        assert_eq!(adapter.encoder_candidates(EncoderFamily::H264), &["mock"]);
    }

    #[test]
    fn windows_executable_candidates_prefer_the_runnable_shims_over_the_bare_script() {
        // An npm global folder on Windows holds both `npm` (a POSIX shell
        // script CreateProcess cannot launch: os error 193) and `npm.cmd`; the
        // runnable shim must be tried before the bare name.
        let candidates = windows_executable_candidates("npm", &[]);
        assert_eq!(
            candidates,
            vec!["npm.exe", "npm.cmd", "npm.bat", "npm.com", "npm"]
        );
        // PATHEXT entries the default list does not name still come before the
        // bare names.
        let with_pathext =
            windows_executable_candidates("codex", &[".ps1".to_owned(), ".exe".to_owned()]);
        assert_eq!(
            with_pathext,
            vec![
                "codex.exe",
                "codex.cmd",
                "codex.bat",
                "codex.com",
                "codex.ps1",
                "codex"
            ]
        );
    }
}
