//! Portable OS adapter contract and path helpers.
//!
//! This crate carries no OS-specific code, no GPU/media dependencies and no
//! dynamic dispatch on render/export frame paths. A concrete adapter
//! (`or_os_adapter_deb_x86` first) implements [`PlatformAdapter`] and is chosen
//! statically at the composition root.

use std::fs::File;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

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

    fn loader_hints(&self, library_needle: Option<&str>) -> LoaderHints {
        LoaderHints {
            search_paths: self.dynamic_library_search_paths(),
            rpath_token: self.capabilities().ffmpeg_library_rpath_token,
            loaded_library_path: library_needle.and_then(|needle| self.loaded_library_path(needle)),
        }
    }

    fn hardware_hints(&self) -> HardwareHints;
    fn system_font_directories(&self) -> Vec<PathBuf>;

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
        directories
            .into_iter()
            .map(|directory| directory.join(name))
            .find(|candidate| candidate.is_file())
    }

    /// Whether a failed atomic replace reports a destination held open by
    /// another process (Windows sharing violation). POSIX has no such code.
    fn replace_failure_is_destination_busy(&self, _error: &io::Error) -> bool {
        false
    }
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
        std::fs::rename(source, destination)
    }

    fn sync_parent(&self, parent: &Path) -> io::Result<()> {
        File::open(parent)?.sync_all()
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
        base.to_owned()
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
        File::open(parent)?.sync_all()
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
        base.to_owned()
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
        assert_eq!(adapter.helper_binary_name("ffmpeg"), "ffmpeg");
        assert_eq!(adapter.encoder_candidates(EncoderFamily::H264), &["mock"]);
    }
}
