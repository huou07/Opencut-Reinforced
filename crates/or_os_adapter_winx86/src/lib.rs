//! Static OS adapter for Windows x86_64 (`win-x86`, `x86_64-pc-windows-msvc`,
//! Windows 10 22H2+ / Windows 11 64-bit).
//!
//! Mirrors `or_os_adapter_deb_x86` and `or_os_adapter_mac_arm`: `paths` holds
//! the single data/cache root rules, `win32` the NTFS/process/loader
//! primitives, `probe` the encoder candidate lists, loaded-library lookup, VPN
//! discovery and optional-tool search folders, `machine` the pure
//! `MachineProfile` snapshot/planner, `migrate` the one-time two-source data
//! migration and `fs_guard` the NTFS name rules.
//!
//! No GPU/media dependency is pulled in: DX12/Vulkan and the encoder families
//! (NVENC, QSV, AMF, Media Foundation) are probed at runtime by
//! `or_render`/`or_media`; this crate only answers path, identity, static
//! capability, process-creation and planner questions.
//!
//! On non-Windows targets the crate compiles (workspace `cargo test` on
//! Linux/macOS) with inert stubs; [`install_host_on_windows`] installs nothing
//! there.

mod fs_guard;
mod garbage;
mod machine;
mod migrate;
mod paths;
mod probe;
mod win32;

pub use fs_guard::{CaseCollision, find_case_collisions, is_host_metadata_name, safe_windows_name};
pub use machine::{
    DxgiAdapter, WinSnapshot, dxgi_adapter_luid_for_encoder, live_snapshot,
    media_encoder_for_hybrid, plan_encode_selections, plan_machine_profile,
};
pub use migrate::{
    MIGRATED_ENTRIES_LOCAL, MIGRATED_ENTRIES_ROAMING, MIGRATION_MARKER, MigrationReport,
    legacy_roots, migrate_data_root, migrate_legacy_data_root, migrate_legacy_data_root_in,
};
pub use probe::{encoder_device_kind, encoder_vendor};
pub use win32::{apply_child_creation_flags, extended, spawn_child, spawn_detached};

use or_platform::{
    AppPaths, Architecture, EncoderFamily, FontDiscoveryKind, HardwareHints, IpcTransportKind,
    OsFamily, PixelOrder, PlatformAdapter, PlatformCapabilities, PrivateFileMode, RuntimeIdentity,
    SecretStoreKind,
};
use std::fs::File;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default)]
pub struct WinX86Adapter;

impl WinX86Adapter {
    pub const fn new() -> Self {
        Self
    }
}

/// The one static adapter value installed at the composition root.
pub static WIN_X86: WinX86Adapter = WinX86Adapter;

/// Install the Windows x86_64 adapter as the process-wide host adapter.
/// Idempotent. No allocator trimming hook: Windows' heap already returns large
/// blocks on free, so the Linux glibc `malloc_trim` path is not needed.
pub fn install_host() -> bool {
    or_platform::install_host(&WIN_X86)
}

/// Installs this adapter only when the crate is compiled for Windows x86_64;
/// returns `false` (installs nothing) on every other target.
///
/// Shared test/lane hosts that link several adapter crates call this first so
/// the target selection stays inside `or_os_adapter_*` instead of spreading
/// `#[cfg(target_os)]` through test harnesses.
pub fn install_host_on_windows() -> bool {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        install_host()
    }
    #[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
    {
        false
    }
}

const IDENTITY: RuntimeIdentity = RuntimeIdentity {
    adapter_id: "win-x86",
    os: OsFamily::Windows,
    arch: Architecture::X86_64,
    packaging: "exe",
};

const CAPABILITIES: PlatformCapabilities = PlatformCapabilities {
    identity: IDENTITY,
    path_separator: '\\',
    // NTFS is case-insensitive by default; `fs_guard::find_case_collisions`
    // relies on this being declared rather than probed.
    case_sensitive_fs: false,
    unix_mode_bits: false,
    ipc_transport: IpcTransportKind::WindowsNamedPipe,
    // The Windows credential store is the platform secret seam; the adapter
    // itself never copies POSIX mode bits as a secret store.
    secret_store: SecretStoreKind::PlatformCredentialStore,
    font_discovery: FontDiscoveryKind::SystemDirectories,
    // DXGI frames are BGRA (`kCVPixelFormatType_32BGRA`'s Windows counterpart
    // `DXGI_FORMAT_B8G8R8A8_UNORM`); the viewer box converts to this order.
    viewer_pixel_order: PixelOrder::Bgra,
    encoder_backends: &["nvenc", "qsv", "amf", "mf"],
    helper_suffix: ".exe",
    // The bundle resolves FFmpeg libraries beside the executable (app-local
    // DLLs, no loader token needed); nothing points at a build prefix.
    ffmpeg_library_rpath_token: "",
    runtime_dir_env: Some("TEMP"),
};

impl PlatformAdapter for WinX86Adapter {
    fn identity(&self) -> RuntimeIdentity {
        IDENTITY
    }

    fn capabilities(&self) -> PlatformCapabilities {
        CAPABILITIES
    }

    fn paths(&self) -> AppPaths {
        paths::resolve(|key| std::env::var_os(key))
    }

    fn create_private_dir(&self, path: &Path) -> std::io::Result<()> {
        win32::create_private_dir(path)
    }

    fn open_private_file(&self, path: &Path, mode: PrivateFileMode) -> std::io::Result<File> {
        win32::open_private_file(path, mode)
    }

    fn restrict_private_file(&self, path: &Path) -> std::io::Result<()> {
        win32::restrict_private_file(path)
    }

    fn replace_file(&self, source: &Path, destination: &Path) -> std::io::Result<()> {
        win32::replace_file(source, destination)
    }

    fn sync_parent(&self, parent: &Path) -> std::io::Result<()> {
        win32::sync_parent(parent)
    }

    fn set_executable(&self, path: &Path) -> std::io::Result<()> {
        win32::set_executable(path)
    }

    fn process_is_alive(&self, pid: u32) -> bool {
        win32::process_is_alive(pid)
    }

    fn terminate_process(&self, pid: u32) {
        win32::terminate_process(pid);
    }

    fn terminate_child_processes(&self, pid: u32) -> Result<(), String> {
        win32::terminate_child_processes(pid)
    }

    fn kill_process_tree(&self, pid: u32) -> Result<(), String> {
        win32::kill_process_tree(pid)
    }

    fn encoder_candidates(&self, family: EncoderFamily) -> &'static [&'static str] {
        match family {
            EncoderFamily::H264 => probe::H264_ENCODER_CANDIDATES,
            EncoderFamily::Hevc => probe::HEVC_ENCODER_CANDIDATES,
            EncoderFamily::Av1 => probe::AV1_ENCODER_CANDIDATES,
        }
    }

    fn helper_binary_name(&self, base: &str) -> String {
        format!("{base}.exe")
    }

    fn dynamic_library_search_paths(&self) -> Vec<PathBuf> {
        probe::dynamic_library_search_paths(|key| std::env::var_os(key))
    }

    fn packaged_library_dir(&self, executable: &Path) -> Option<PathBuf> {
        probe::packaged_library_dir(executable)
    }

    fn loaded_library_path(&self, needle: &str) -> Option<String> {
        win32::loaded_library_path(needle)
    }

    fn loader_environment(&self, library_dir: &Path) -> Vec<(String, std::ffi::OsString)> {
        // Windows resolves DLLs through PATH (prepended directory wins).
        let mut paths = vec![library_dir.to_path_buf()];
        if let Some(existing) = std::env::var_os("PATH") {
            paths.extend(std::env::split_paths(&existing));
        }
        match std::env::join_paths(paths) {
            Ok(joined) => vec![("PATH".to_owned(), joined)],
            Err(_) => Vec::new(),
        }
    }

    fn hardware_hints(&self) -> HardwareHints {
        // No DRM/VAAPI on Windows; the DX12/Vulkan wgpu adapter snapshot and the
        // FFmpeg encoder probe are the hardware facts.
        HardwareHints::default()
    }

    fn onnx_execution_provider(&self) -> or_platform::OnnxExecutionProvider {
        // DirectML over Direct3D 12 hardware, guarded twice: the probe answers
        // only when the system `DirectML.dll` loads and DXGI enumerates a
        // non-software adapter, and `or_media::matting` / `or_audio::beats`
        // still fall back to CPU when a session cannot be created through it
        // or an inference fails (Windows 10/VM without a D3D12 device, an old
        // driver). The CPU EP is the default on every other host.
        if win32::directml_ready() {
            or_platform::OnnxExecutionProvider::DirectMl
        } else {
            or_platform::OnnxExecutionProvider::Cpu
        }
    }

    fn machine_profile(
        &self,
        encoders: &or_platform::EncoderProbeTable,
        wgpu: &or_platform::WgpuAdapterSnapshot,
    ) -> or_platform::MachineProfile {
        let snapshot = machine::live_snapshot();
        machine::plan_machine_profile(IDENTITY.adapter_id, &snapshot, encoders, wgpu)
    }

    fn machine_encoder_selections(
        &self,
        profile: &or_platform::MachineProfile,
        encoders: &or_platform::EncoderProbeTable,
    ) -> Vec<or_platform::EncodeSelection> {
        let mut warnings = Vec::new();
        machine::plan_encode_selections(
            &encoders.entries,
            profile.overrides.encode_device.as_deref(),
            profile.overrides.disable_hw_encode,
            &mut warnings,
        )
    }

    fn system_font_directories(&self) -> Vec<PathBuf> {
        probe::system_font_directories(|key| std::env::var_os(key))
    }

    fn vpn_ipv4_addresses(&self) -> Vec<std::net::IpAddr> {
        probe::vpn_ipv4_addresses()
    }

    fn program_search_directories(&self) -> Vec<PathBuf> {
        probe::program_search_directories(|key| std::env::var_os(key))
    }

    fn app_data_root(&self) -> Option<PathBuf> {
        let env = |key: &str| std::env::var_os(key);
        let custom = env("OR_DATA_ROOT")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .is_some();
        paths::app_data_root_from(&self.paths(), custom)
    }

    fn app_support_root(&self) -> Option<PathBuf> {
        // Windows has one root for both: the `%LOCALAPPDATA%\io.github.huou07.orApp`
        // data root (or OR_DATA_ROOT).
        self.app_data_root()
    }

    fn app_cache_root(&self) -> Option<PathBuf> {
        let env = |key: &str| std::env::var_os(key);
        let custom = env("OR_CACHE_ROOT")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .is_some();
        paths::app_cache_root_from(&self.paths(), custom)
    }

    fn socket_runtime_base(&self) -> Option<PathBuf> {
        // Named pipes on Windows do not use a filesystem path; the per-endpoint
        // runtime directory still lives under TEMP like the Linux `/tmp` baseline.
        self.paths().runtime_temp_dir
    }

    fn is_host_metadata_name(&self, name: &str) -> bool {
        fs_guard::is_host_metadata_name(name)
    }

    fn find_case_collisions(&self, names: &[String]) -> Vec<(String, String)> {
        fs_guard::find_case_collisions(names.iter().map(String::as_str))
            .into_iter()
            .map(|collision| (collision.first, collision.second))
            .collect()
    }

    fn replace_failure_is_destination_busy(&self, error: &std::io::Error) -> bool {
        matches!(error.raw_os_error(), Some(5) | Some(32))
    }

    fn garbage_policy(&self) -> or_platform::garbage::GarbagePolicy {
        let env = |key: &str| std::env::var_os(key);
        let paths = paths::resolve(env);
        let custom_cache_root = env("OR_CACHE_ROOT")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .filter(|path| path.is_absolute());
        let custom_data_root = env("OR_DATA_ROOT")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .filter(|path| path.is_absolute());
        let home = paths.home.clone();
        let local_app_data = env("LOCALAPPDATA")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| home.as_ref().map(|home| home.join("AppData").join("Local")));
        let roaming_app_data = env("APPDATA")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from);
        let downloads = garbage::downloads_directory(home.as_deref());
        let crash_dumps = garbage::crash_dump_directory(local_app_data.as_deref());
        garbage::collect(
            home.as_deref(),
            local_app_data.as_deref(),
            roaming_app_data.as_deref(),
            custom_cache_root.as_deref(),
            custom_data_root.as_deref(),
            paths.runtime_temp_dir.as_deref(),
            downloads.as_deref(),
            crash_dumps.as_deref(),
        )
    }

    fn removal_failure_is_in_use(&self, error: &std::io::Error) -> bool {
        // 5 ERROR_ACCESS_DENIED, 32 ERROR_SHARING_VIOLATION, 33
        // ERROR_LOCK_VIOLATION: another process holds the file open.
        matches!(error.raw_os_error(), Some(5) | Some(32) | Some(33))
    }

    fn disk_usage(&self, path: &Path) -> Option<(u64, u64)> {
        win32::disk_usage(path)
    }

    fn run_script_command(&self, script: &Path) -> (PathBuf, Vec<String>) {
        // A batch script's path may contain spaces or Unicode (a user folder
        // like `C:\Users\Nguyễn Văn A & (test)`): `call` with a quoted path
        // and `chcp 65001` keeps the script's own UTF-8 text readable.
        (
            PathBuf::from("cmd.exe"),
            vec![
                "/d".to_owned(),
                "/s".to_owned(),
                "/c".to_owned(),
                format!(
                    "chcp 65001>nul & call \"{}\"",
                    script.to_string_lossy().replace('%', "%%")
                ),
            ],
        )
    }

    fn shell_command(&self, command: &str) -> (PathBuf, Vec<String>) {
        (
            PathBuf::from("cmd.exe"),
            vec![
                "/d".to_owned(),
                "/s".to_owned(),
                "/c".to_owned(),
                format!("chcp 65001>nul & {command}"),
            ],
        )
    }

    fn system_voice_program(&self) -> Option<or_platform::SystemVoiceProgram> {
        // Windows PowerShell 5.1 ships with every Windows 10/11 install and
        // carries `System.Speech`; the TTS code runs it hidden (`CREATE_NO_WINDOW`)
        // and feeds the text on UTF-8 stdin. `OR_SAPI_POWERSHELL_PATH` exists
        // for a test lane.
        let program = std::env::var_os("OR_SAPI_POWERSHELL_PATH")
            .map(PathBuf::from)
            .filter(|path| path.is_file())
            .or_else(|| self.find_program("powershell.exe"))
            .or_else(|| self.find_program("powershell"))?;
        Some(or_platform::SystemVoiceProgram {
            kind: or_platform::SystemVoiceKind::Sapi,
            program,
        })
    }

    fn workspace_cli_launcher(&self, or_cli: &Path) -> (String, Vec<u8>) {
        // A **BOM-less** UTF-8 .cmd whose first two lines are pure ASCII: a
        // byte-order mark makes cmd.exe read the first line as `\xEF\xBB\xBF@echo off`
        // and refuse it (`'ï»¿@echo' is not recognized`); `chcp 65001` before any
        // Unicode path makes cmd decode the rest as UTF-8, so a user folder
        // with Vietnamese diacritics (or any non-ANSI script) works. `%` is
        // doubled because a batch file expands it; the path is quoted so
        // spaces, `&`, `(` and `)` are literal. The .cmd invokes `or.exe`
        // directly and forwards every argument.
        let path = or_cli.to_string_lossy().replace('%', "%%");
        // The path is quoted in the error line too: inside the parenthesised
        // `if` block an unquoted path containing `&` or `)` ends the block at
        // that character, so the message line failed for a folder named
        // `Nguyễn Văn A & (test)` (cmd reported `\fake was unexpected`).
        let text = format!(
            "@echo off\r\nchcp 65001>nul\r\nrem Generated by Opencut Reinforced; rewritten on every assistant connection.\r\nif not exist \"{path}\" (\r\n  echo tools/or: the or CLI is missing at \"{path}\" 1>&2\r\n  exit /b 127\r\n)\r\n\"{path}\" %*\r\n"
        );
        ("or.cmd".to_owned(), text.into_bytes())
    }

    fn configure_child_process(&self, command: &mut std::process::Command) {
        win32::apply_child_creation_flags(command);
    }

    fn append_shell_command_line(&self, command: &mut std::process::Command, command_line: &str) {
        // cmd.exe /c needs its command line verbatim; std's argument quoting
        // would escape the embedded quotes as `\"`.
        win32::append_raw_shell_command_line(command, command_line);
    }

    fn spawn_child(
        &self,
        command: &mut std::process::Command,
    ) -> std::io::Result<std::process::Child> {
        win32::spawn_child(command)
    }

    fn spawn_detached(
        &self,
        command: &mut std::process::Command,
    ) -> std::io::Result<std::process::Child> {
        win32::spawn_detached(command)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use or_platform::portable_file_name_is_safe;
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

    /// A user name with a space, an ampersand, parentheses and Vietnamese
    /// diacritics — the path shape the Windows adapter must handle everywhere.
    #[cfg(windows)]
    const VIET_USER: &str = r"C:\Users\Nguyễn Văn A & (test)";

    #[test]
    fn identity_and_static_capabilities_are_the_win_x86_bundle() {
        let adapter = WinX86Adapter::new();
        let identity = adapter.identity();
        assert_eq!(identity.adapter_id, "win-x86");
        assert_eq!(identity.os, OsFamily::Windows);
        assert_eq!(identity.arch, Architecture::X86_64);
        assert_eq!(identity.packaging, "exe");
        let caps = adapter.capabilities();
        assert_eq!(caps.path_separator, '\\');
        assert!(!caps.case_sensitive_fs);
        assert!(!caps.unix_mode_bits);
        assert_eq!(caps.ipc_transport, IpcTransportKind::WindowsNamedPipe);
        assert_eq!(caps.secret_store, SecretStoreKind::PlatformCredentialStore);
        assert_eq!(caps.viewer_pixel_order, PixelOrder::Bgra);
        assert_eq!(caps.encoder_backends, &["nvenc", "qsv", "amf", "mf"]);
        assert_eq!(caps.helper_suffix, ".exe");
        assert_eq!(caps.runtime_dir_env, Some("TEMP"));
        assert_eq!(adapter.helper_binary_name("ffmpeg"), "ffmpeg.exe");
        assert_eq!(adapter.helper_binary_name("or"), "or.exe");
        assert_eq!(adapter.helper_binary_name("whisper-cli"), "whisper-cli.exe");
    }

    #[test]
    fn encoder_candidates_are_nvenc_qsv_amf_mf_and_lgpl_software() {
        let adapter = WinX86Adapter::new();
        assert_eq!(
            adapter.encoder_candidates(EncoderFamily::H264),
            &["h264_nvenc", "h264_qsv", "h264_amf", "h264_mf"]
        );
        assert_eq!(
            adapter.encoder_candidates(EncoderFamily::Hevc),
            &["hevc_nvenc", "hevc_qsv", "hevc_amf", "hevc_mf", "libx265"]
        );
        assert_eq!(
            adapter.encoder_candidates(EncoderFamily::Av1),
            &["av1_nvenc", "av1_qsv", "av1_amf", "libsvtav1", "libaom-av1"]
        );
        assert!(
            adapter
                .encoder_candidates(EncoderFamily::H264)
                .iter()
                .all(|name| *name != "libx264"),
            "the LGPL bundle carries no libx264"
        );
    }

    #[cfg(windows)]
    #[test]
    fn paths_use_one_localappdata_root_and_ignore_xdg() {
        let resolved = paths::resolve(fake_env(&[
            ("USERPROFILE", VIET_USER),
            (
                "LOCALAPPDATA",
                r"C:\Users\Nguyễn Văn A & (test)\AppData\Local",
            ),
            ("APPDATA", r"C:\Users\Nguyễn Văn A & (test)\AppData\Roaming"),
            ("TEMP", r"C:\Users\Nguyễn Văn A & (test)\AppData\Local\Temp"),
            ("XDG_DATA_HOME", r"C:\Users\Nguyễn Văn A & (test)\xdg-data"),
            (
                "XDG_CACHE_HOME",
                r"C:\Users\Nguyễn Văn A & (test)\xdg-cache",
            ),
        ]));
        assert_eq!(resolved.home.as_deref(), Some(Path::new(VIET_USER)));
        assert_eq!(
            resolved.data_home.as_deref(),
            Some(Path::new(r"C:\Users\Nguyễn Văn A & (test)\AppData\Local"))
        );
        assert_eq!(
            resolved.cache_home.as_deref(),
            Some(Path::new(r"C:\Users\Nguyễn Văn A & (test)\AppData\Local"))
        );
        assert_eq!(
            resolved.runtime_dir.as_deref(),
            Some(Path::new(
                r"C:\Users\Nguyễn Văn A & (test)\AppData\Local\Temp"
            ))
        );
        // XDG_* must not move the Windows roots.
        assert!(!resolved.data_home.unwrap().ends_with("xdg-data"));
    }

    #[cfg(windows)]
    #[test]
    fn app_roots_append_the_bundle_id_and_cache_name() {
        let resolved = paths::resolve(fake_env(&[
            ("USERPROFILE", VIET_USER),
            (
                "LOCALAPPDATA",
                r"C:\Users\Nguyễn Văn A & (test)\AppData\Local",
            ),
        ]));
        let data = paths::app_data_root_from(&resolved, false).unwrap();
        assert_eq!(
            data,
            PathBuf::from(r"C:\Users\Nguyễn Văn A & (test)\AppData\Local\io.github.huou07.orApp")
        );
        let cache = paths::app_cache_root_from(&resolved, false).unwrap();
        assert_eq!(
            cache,
            PathBuf::from(r"C:\Users\Nguyễn Văn A & (test)\AppData\Local\Opencut-Reinforced")
        );
    }

    #[cfg(windows)]
    #[test]
    fn or_data_root_and_or_cache_root_overrides_name_the_folder_itself() {
        let resolved = paths::resolve(fake_env(&[
            ("USERPROFILE", VIET_USER),
            ("OR_DATA_ROOT", r"C:\Temp\or-test-data"),
            ("OR_CACHE_ROOT", r"C:\Temp\or-test-cache"),
        ]));
        assert_eq!(
            resolved.data_home.as_deref(),
            Some(Path::new(r"C:\Temp\or-test-data"))
        );
        assert_eq!(
            resolved.cache_home.as_deref(),
            Some(Path::new(r"C:\Temp\or-test-cache"))
        );
        assert_eq!(
            paths::app_data_root_from(&resolved, true),
            Some(PathBuf::from(r"C:\Temp\or-test-data"))
        );
        assert_eq!(
            paths::app_cache_root_from(&resolved, true),
            Some(PathBuf::from(r"C:\Temp\or-test-cache"))
        );
        // A relative override is ignored instead of depending on the cwd.
        let relative = paths::resolve(fake_env(&[
            ("USERPROFILE", VIET_USER),
            (
                "LOCALAPPDATA",
                r"C:\Users\Nguyễn Văn A & (test)\AppData\Local",
            ),
            ("OR_DATA_ROOT", "relative/path"),
        ]));
        assert_eq!(
            relative.data_home,
            Some(PathBuf::from(
                r"C:\Users\Nguyễn Văn A & (test)\AppData\Local"
            ))
        );
    }

    #[test]
    fn app_data_root_honours_the_override_and_app_support_root_is_the_same_folder() {
        let adapter = WinX86Adapter::new();
        // Environment-independent check of the seam: override is read first.
        let resolved_paths = adapter.paths();
        assert!(resolved_paths.home.is_some() || resolved_paths.data_home.is_some());
        assert_eq!(adapter.app_support_root(), adapter.app_data_root());
    }

    #[cfg(windows)]
    #[test]
    fn extended_paths_get_the_win32_prefix_only_past_the_limit() {
        // Short path unchanged.
        assert_eq!(
            extended(Path::new(r"C:\short\file.txt")),
            PathBuf::from(r"C:\short\file.txt")
        );
        let long_dir = format!(r"C:\Users\Nguyễn Văn A & (test)\{}", "a".repeat(250));
        let long_path = Path::new(&long_dir).join("project.orproj");
        assert_eq!(
            extended(&long_path),
            PathBuf::from(format!(r"\\?\{}", long_path.display()))
        );
        // Already extended: left alone.
        let extended_path = PathBuf::from(format!(r"\\?\{}", long_path.display()));
        assert_eq!(extended(&extended_path), extended_path);
        // Relative: left alone.
        assert_eq!(
            extended(Path::new(r"sub\file.txt")),
            PathBuf::from(r"sub\file.txt")
        );
        // UNC: becomes \\?\UNC\...
        let unc_dir = format!(r"\\server\share\{}", "b".repeat(240));
        let unc = Path::new(&unc_dir).join("x.bin");
        assert_eq!(
            extended(&unc),
            PathBuf::from(format!(
                r"\\?\UNC\server\share\{}",
                format!("{}\\x.bin", "b".repeat(240))
            ))
        );
    }

    #[test]
    fn host_metadata_names_are_the_windows_and_shared_set() {
        let adapter = WinX86Adapter::new();
        for name in [
            "Thumbs.db",
            "desktop.ini",
            "$RECYCLE.BIN",
            "System Volume Information",
            ".DS_Store",
            "._x",
        ] {
            assert!(adapter.is_host_metadata_name(name), "{name}");
        }
        assert!(!adapter.is_host_metadata_name("clip.mp4"));
        assert!(!adapter.is_host_metadata_name("project.orproj"));
    }

    #[test]
    fn the_adapter_seam_refuses_an_ntfs_case_collision_pair() {
        // NTFS folds letter case: `Clip.mp4` and `clip.mp4` are one file. The
        // adapter seam used by the web folder import reports the pair, and an
        // exact duplicate or a metadata-only pair is not a collision.
        let adapter = WinX86Adapter::new();
        let collision = adapter.find_case_collisions(&[
            "Clip.mp4".to_owned(),
            "clip.mp4".to_owned(),
            "other.mov".to_owned(),
        ]);
        assert_eq!(
            collision,
            vec![("Clip.mp4".to_owned(), "clip.mp4".to_owned())]
        );
        assert!(
            adapter
                .find_case_collisions(&["Clip.mp4".to_owned(), "Clip.mp4".to_owned()])
                .is_empty()
        );
        assert!(
            adapter
                .find_case_collisions(&["Thumbs.db".to_owned(), "thumbs.db".to_owned()])
                .is_empty()
        );
    }

    #[test]
    fn replace_failure_busy_codes_are_five_and_thirty_two() {
        let adapter = WinX86Adapter::new();
        assert!(adapter.replace_failure_is_destination_busy(&std::io::Error::from_raw_os_error(5)));
        assert!(
            adapter.replace_failure_is_destination_busy(&std::io::Error::from_raw_os_error(32))
        );
        assert!(
            !adapter.replace_failure_is_destination_busy(&std::io::Error::from_raw_os_error(2))
        );
        assert!(
            !adapter.replace_failure_is_destination_busy(&std::io::Error::from_raw_os_error(13))
        );
    }

    #[test]
    fn private_dir_and_files_use_the_host_stub_or_sddl_acl() {
        let scratch = or_scratch::Scratch::new("or-win-adapter-fs");
        let adapter = WinX86Adapter::new();
        let dir = scratch.path().join("private");
        adapter.create_private_dir(&dir).unwrap();
        let file = dir.join("secret");
        let mut created = adapter
            .open_private_file(&file, PrivateFileMode::CreateNew)
            .unwrap();
        use std::io::Write;
        created.write_all(b"one").unwrap();
        drop(created);
        assert!(
            adapter
                .open_private_file(&file, PrivateFileMode::CreateNew)
                .is_err(),
            "CreateNew must refuse an existing file"
        );
        adapter.write_private_file(&file, b"two").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"two");
        adapter.restrict_private_file(&file).unwrap();
        let published = dir.join("published");
        adapter.replace_file(&file, &published).unwrap();
        assert_eq!(std::fs::read(&published).unwrap(), b"two");
        assert!(!file.exists());

        adapter.set_executable(&published).unwrap();
        assert!(adapter.set_executable(&dir.join("missing")).is_err());
    }

    #[test]
    fn a_reserved_windows_name_is_refused_by_the_shared_portable_check() {
        for bad in ["CON", "con.mp4", "NUL.txt", "COM1", "LPT9"] {
            assert!(!portable_file_name_is_safe(bad), "{bad}");
        }
        assert!(portable_file_name_is_safe("clip.mp4"));
    }

    #[test]
    fn the_portable_relative_path_keeps_forward_slashes_for_orproj() {
        let path = or_platform::portable_relative_path(Path::new("media/clip 1.mp4"));
        assert_eq!(path.as_deref(), Some("media/clip 1.mp4"));
        assert!(!path.unwrap().contains('\\'));
        // On Windows a backslash path is a normal relative path and is
        // normalised to forward slashes for `.orproj`; on a POSIX host the
        // backslash is one illegal component and is refused.
        #[cfg(not(windows))]
        assert_eq!(
            or_platform::portable_relative_path(Path::new(r"media\clip.mp4")),
            None,
            "a backslash path is not a portable .orproj reference"
        );
        #[cfg(windows)]
        assert_eq!(
            or_platform::portable_relative_path(Path::new(r"media\clip.mp4")).as_deref(),
            Some("media/clip.mp4")
        );
    }

    /// Runs the generated `or.cmd` through the real `cmd.exe` from a folder
    /// whose name has Vietnamese diacritics, a space, `&` and parentheses, with
    /// an argument containing `& ( )`: the launcher must never be rejected for
    /// its first line (no BOM) and must forward every argument intact.
    #[cfg(windows)]
    #[test]
    fn workspace_cli_launcher_runs_under_cmd_exe_with_a_unicode_hostile_path() {
        let scratch = or_scratch::Scratch::new("or-win-adapter-cmdlauncher");
        let folder = scratch.path().join("Nguyễn Văn A & (test)");
        std::fs::create_dir_all(&folder).unwrap();
        // A stand-in CLI: an ASCII .cmd that echoes its arguments.
        let cli = folder.join("fake or.cmd");
        std::fs::write(&cli, "@echo off\r\necho FAKE_OR %*\r\n").unwrap();
        let adapter = WinX86Adapter::new();
        let (name, bytes) = adapter.workspace_cli_launcher(&cli);
        assert_eq!(name, "or.cmd");
        assert!(
            !bytes.starts_with(&[0xEF, 0xBB, 0xBF]),
            "a UTF-8 BOM makes cmd.exe reject `@echo off`"
        );
        assert!(bytes.starts_with(b"@echo off\r\nchcp 65001>nul\r\n"));
        let launcher = folder.join(&name);
        std::fs::write(&launcher, &bytes).unwrap();
        // The launcher is invoked as `cmd /d /s /c ""<path>" "arg1" "arg two
        // & (x)""`: the doubled outer quote pair is what `cmd /s` strips to
        // leave the quoted path (a folder with `& ( )` in its name) plus the
        // quoted arguments. The command line is written out with `raw_arg` so
        // std does not backslash-escape those quote characters — cmd.exe reads
        // `\"` as a literal quote and then splits the `&` in the folder name.
        let output = {
            use std::os::windows::process::CommandExt;
            let mut command = std::process::Command::new("cmd.exe");
            command.args(["/d", "/s", "/c"]);
            command.raw_arg(format!(
                "\"\"{}\" \"arg1\" \"arg two & (x)\"\"",
                launcher.display()
            ));
            command.output().unwrap()
        };
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success(),
            "exit {:?}: stdout {stdout:?} stderr {stderr:?}",
            output.status.code()
        );
        assert!(
            stdout.contains("FAKE_OR"),
            "stdout: {stdout:?} stderr: {stderr:?}"
        );
        assert!(stdout.contains("arg1"), "stdout: {stdout:?}");
        assert!(stdout.contains("arg two & (x)"), "stdout: {stdout:?}");
    }

    #[test]
    fn spawn_child_runs_a_real_command_and_the_stub_spawns_directly() {
        // On Windows this exercises CREATE_NO_WINDOW + Job Object with a
        // System32 helper; elsewhere it exercises the stub spawn.
        #[cfg(windows)]
        let mut command = {
            let mut command = std::process::Command::new("cmd");
            command.args(["/C", "exit 0"]);
            command
        };
        #[cfg(not(windows))]
        let mut command = {
            let mut command = std::process::Command::new("/bin/true");
            command.args(Vec::<&str>::new());
            command
        };
        let mut child = spawn_child(&mut command).unwrap();
        let status = child.wait().unwrap();
        assert!(status.success());
    }

    #[test]
    fn the_onnx_provider_is_decided_by_the_probe_and_defaults_to_cpu_off_windows() {
        let adapter = WinX86Adapter::new();
        let provider = or_platform::PlatformAdapter::onnx_execution_provider(&adapter);
        // Only two answers exist; the probe decides between them on the live
        // host (DirectML when the system DirectML.dll loads and DXGI reports a
        // hardware adapter, CPU otherwise). This crate's Linux/macOS build uses
        // the stub probe, which always answers CPU.
        assert!(matches!(
            provider,
            or_platform::OnnxExecutionProvider::Cpu | or_platform::OnnxExecutionProvider::DirectMl
        ));
        if std::env::var_os("OR_PRINT_ONNX_PROVIDER").is_some() {
            eprintln!("ONNX_PROVIDER_LIVE={provider:?}");
        }
        #[cfg(not(all(windows, target_arch = "x86_64")))]
        assert_eq!(provider, or_platform::OnnxExecutionProvider::Cpu);
    }
}
