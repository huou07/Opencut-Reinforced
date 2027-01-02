//! Static OS adapter for macOS Apple Silicon (`mac-arm`, `aarch64-apple-darwin`).
//!
//! Mirrors `or_os_adapter_deb_x86`: `posix` holds the filesystem/process
//! primitives, `paths` the single data/cache root rules, `probe` the encoder
//! candidates, dyld image lookup, VPN discovery and optional-tool search
//! folders, and `machine` the pure `MachineProfile` snapshot/planner that reads
//! `sysctl` instead of `/proc` and `/dev/dri`.
//!
//! No GPU/media/ObjC dependency is pulled in: VideoToolbox and Metal are probed
//! at runtime by `or_media`/`or_render`; this crate only answers path, identity
//! and static-capability questions, and one dyld call for loaded-library lookup.

mod fs_guard;
mod garbage;
mod machine;
mod migrate;
mod paths;
mod posix;
mod probe;

pub use fs_guard::{CaseCollision, find_case_collisions, is_host_metadata_name, safe_apfs_name};
pub use machine::{MacSnapshot, plan_machine_profile};
pub use migrate::{MigrationReport, migrate_data_root, migrate_legacy_data_root};

use or_platform::{
    AppPaths, Architecture, EncoderFamily, FontDiscoveryKind, HardwareHints, IpcTransportKind,
    OsFamily, PixelOrder, PlatformAdapter, PlatformCapabilities, PrivateFileMode, RuntimeIdentity,
    SecretStoreKind,
};
use std::fs::File;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default)]
pub struct MacArmAdapter;

impl MacArmAdapter {
    pub const fn new() -> Self {
        Self
    }
}

/// The one static adapter value installed at the composition root.
pub static MAC_ARM: MacArmAdapter = MacArmAdapter;

/// Install the macOS Apple Silicon adapter as the process-wide host adapter.
/// Idempotent. No allocator tuning: macOS's default malloc returns large
/// blocks to the kernel on free, so the glibc `malloc_trim` path is not needed.
pub fn install_host() -> bool {
    or_platform::install_host(&MAC_ARM)
}

/// Installs this adapter only when the crate is compiled for macOS Apple
/// Silicon; returns `false` (installs nothing) on every other target.
///
/// Shared test/lane hosts that link both adapter crates call this first so the
/// target selection stays inside `or_os_adapter_*` instead of spreading
/// `#[cfg(target_os)]` through test harnesses.
pub fn install_host_on_macos() -> bool {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        install_host()
    }
    #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
    {
        false
    }
}

const IDENTITY: RuntimeIdentity = RuntimeIdentity {
    adapter_id: "mac-arm",
    os: OsFamily::MacOs,
    arch: Architecture::Aarch64,
    packaging: "dmg",
};

const CAPABILITIES: PlatformCapabilities = PlatformCapabilities {
    identity: IDENTITY,
    path_separator: '/',
    // APFS is case-insensitive by default on macOS; the folder-import guard
    // in `fs_guard` relies on this being declared rather than probed.
    case_sensitive_fs: false,
    unix_mode_bits: true,
    ipc_transport: IpcTransportKind::UnixSocket,
    // Keychain is used through the Swift `NarrationBridge`; the adapter itself
    // never copies POSIX mode bits as a secret store.
    secret_store: SecretStoreKind::PlatformKeychain,
    font_discovery: FontDiscoveryKind::SystemDirectories,
    // The Swift viewer texture plugin hands `kCVPixelFormatType_32BGRA`
    // CVPixelBuffers to Flutter.
    viewer_pixel_order: PixelOrder::Bgra,
    encoder_backends: &["videotoolbox"],
    helper_suffix: "",
    // The bundle resolves siblings through `@loader_path` rpaths written by
    // `scripts/package_local_macos_app.sh`; nothing points at a build prefix.
    ffmpeg_library_rpath_token: "@loader_path",
    runtime_dir_env: Some("TMPDIR"),
};

impl PlatformAdapter for MacArmAdapter {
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
        posix::create_private_dir(path)
    }

    fn open_private_file(&self, path: &Path, mode: PrivateFileMode) -> std::io::Result<File> {
        posix::open_private_file(path, mode)
    }

    fn restrict_private_file(&self, path: &Path) -> std::io::Result<()> {
        posix::restrict_private_file(path)
    }

    fn replace_file(&self, source: &Path, destination: &Path) -> std::io::Result<()> {
        posix::replace_file(source, destination)
    }

    fn sync_parent(&self, parent: &Path) -> std::io::Result<()> {
        posix::sync_parent(parent)
    }

    fn set_executable(&self, path: &Path) -> std::io::Result<()> {
        posix::set_executable(path)
    }

    fn process_is_alive(&self, pid: u32) -> bool {
        posix::process_is_alive(pid)
    }

    fn terminate_process(&self, pid: u32) {
        posix::terminate_process(pid);
    }

    fn terminate_child_processes(&self, pid: u32) -> Result<(), String> {
        posix::terminate_child_processes(pid)
    }

    fn kill_process_tree(&self, pid: u32) -> Result<(), String> {
        posix::kill_process_tree(pid)
    }

    fn configure_child_process(&self, command: &mut std::process::Command) {
        posix::configure_child_process(command);
    }

    fn install_terminate_hook(&self, hook: Box<dyn Fn() + Send + 'static>) -> bool {
        posix::install_terminate_hook(hook)
    }

    fn encoder_candidates(&self, family: EncoderFamily) -> &'static [&'static str] {
        match family {
            EncoderFamily::H264 => probe::H264_ENCODER_CANDIDATES,
            EncoderFamily::Hevc => probe::HEVC_ENCODER_CANDIDATES,
            EncoderFamily::Av1 => probe::AV1_ENCODER_CANDIDATES,
        }
    }

    fn helper_binary_name(&self, base: &str) -> String {
        base.to_owned()
    }

    fn dynamic_library_search_paths(&self) -> Vec<PathBuf> {
        probe::dynamic_library_search_paths(|key| std::env::var_os(key))
    }

    fn packaged_library_dir(&self, executable: &Path) -> Option<PathBuf> {
        probe::packaged_library_dir(executable)
    }

    fn loaded_library_path(&self, needle: &str) -> Option<String> {
        probe::loaded_library_path(needle)
    }

    fn loader_environment(&self, library_dir: &Path) -> Vec<(String, std::ffi::OsString)> {
        // dyld honours both DYLD_LIBRARY_PATH (a direct run) and
        // DYLD_FALLBACK_LIBRARY_PATH (what the developer recipe exports);
        // prepend the directory to both lists so a prefix helper resolves its
        // own dylibs without a global export.
        let mut paths = vec![library_dir.to_path_buf()];
        paths.extend(self.dynamic_library_search_paths());
        let Ok(joined) = std::env::join_paths(paths) else {
            return Vec::new();
        };
        vec![
            ("DYLD_LIBRARY_PATH".to_owned(), joined.clone()),
            ("DYLD_FALLBACK_LIBRARY_PATH".to_owned(), joined),
        ]
    }

    fn hardware_hints(&self) -> HardwareHints {
        // No DRM/VAAPI on macOS; the Metal/VideoToolbox probe is the runtime
        // encoder table and the wgpu adapter snapshot.
        HardwareHints::default()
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
        probe::system_font_directories(self.paths().home.as_deref())
    }

    fn system_voice_program(&self) -> Option<or_platform::SystemVoiceProgram> {
        // macOS always ships `/usr/bin/say`; the adapter's search dirs include
        // `/usr/bin`, and `OR_SAY_PATH` exists for a test lane.
        let program = std::env::var_os("OR_SAY_PATH")
            .map(PathBuf::from)
            .filter(|path| path.is_file())
            .or_else(|| self.find_program("say"))?;
        Some(or_platform::SystemVoiceProgram {
            kind: or_platform::SystemVoiceKind::Say,
            program,
        })
    }

    fn file_change_identity(&self, metadata: &std::fs::Metadata) -> (u64, i128) {
        use std::os::unix::fs::MetadataExt;
        (
            metadata.ino(),
            i128::from(metadata.ctime()) * 1_000_000_000 + i128::from(metadata.ctime_nsec()),
        )
    }

    fn recreate_symlink(&self, target: &Path, link: &Path) -> std::io::Result<()> {
        std::os::unix::fs::symlink(target, link)
    }

    fn vpn_ipv4_addresses(&self) -> Vec<std::net::IpAddr> {
        probe::vpn_ipv4_addresses()
    }

    fn program_search_directories(&self) -> Vec<PathBuf> {
        probe::program_search_directories(self.paths().home.as_deref())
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
        // macOS has one root for both: the bundle-id data root (or OR_DATA_ROOT).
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
        // Prefer the short per-user TMPDIR; only when TMPDIR is absent or not a
        // directory does the runtime path fall back to `/tmp` (both handled by
        // `paths::resolve`). The `o<hex>` shortening happens in `or_ipc`.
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
        let mut temp_roots: Vec<PathBuf> = Vec::new();
        if let Some(runtime) = &paths.runtime_temp_dir {
            temp_roots.push(runtime.clone());
        }
        // The socket runtime directory can also land in `/tmp` (the historical
        // baseline), so look there too unless TMPDIR already is /tmp.
        let tmp = PathBuf::from("/tmp");
        if !temp_roots.iter().any(|root| root == &tmp) {
            temp_roots.push(tmp);
        }
        let downloads = garbage::downloads_directory(paths.home.as_deref());
        garbage::collect(
            paths.home.as_deref(),
            paths.cache_home.as_deref(),
            paths.data_home.as_deref(),
            custom_cache_root.as_deref(),
            custom_data_root.as_deref(),
            &temp_roots,
            downloads.as_deref(),
        )
    }

    fn removal_failure_is_in_use(&self, error: &std::io::Error) -> bool {
        // EBUSY (16), ETXTBSY (26) and EACCES (13): another process holds the
        // file open (or the directory refuses its removal while in use).
        matches!(error.raw_os_error(), Some(13) | Some(16) | Some(26))
    }

    fn disk_usage(&self, path: &Path) -> Option<(u64, u64)> {
        garbage::disk_usage(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use or_platform::portable_file_name_is_safe;
    use std::collections::HashMap;
    use std::ffi::OsString;
    use std::os::unix::fs::PermissionsExt;

    fn fake_env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let map: HashMap<String, OsString> = pairs
            .iter()
            .map(|(key, value)| (key.to_string(), OsString::from(value)))
            .collect();
        move |key| map.get(key).cloned()
    }

    #[test]
    fn identity_and_static_capabilities_are_the_mac_arm_bundle() {
        let adapter = MacArmAdapter::new();
        let identity = adapter.identity();
        assert_eq!(identity.adapter_id, "mac-arm");
        assert_eq!(identity.os, OsFamily::MacOs);
        assert_eq!(identity.arch, Architecture::Aarch64);
        assert_eq!(identity.packaging, "dmg");
        let caps = adapter.capabilities();
        assert!(!caps.case_sensitive_fs);
        assert_eq!(caps.viewer_pixel_order, PixelOrder::Bgra);
        assert_eq!(caps.encoder_backends, &["videotoolbox"]);
        assert_eq!(caps.runtime_dir_env, Some("TMPDIR"));
        assert_eq!(caps.secret_store, SecretStoreKind::PlatformKeychain);
        assert_eq!(adapter.helper_binary_name("ffmpeg"), "ffmpeg");
        assert_eq!(adapter.helper_binary_name("ffprobe"), "ffprobe");
    }

    #[test]
    fn encoder_candidates_are_videotoolbox_first_and_never_vaapi() {
        let adapter = MacArmAdapter::new();
        assert_eq!(
            adapter.encoder_candidates(EncoderFamily::H264),
            &["h264_videotoolbox", "libx264"]
        );
        assert_eq!(
            adapter.encoder_candidates(EncoderFamily::Hevc),
            &["hevc_videotoolbox", "libx265"]
        );
        assert!(
            adapter
                .encoder_candidates(EncoderFamily::Av1)
                .iter()
                .all(|name| !name.contains("vaapi") && !name.contains("nvenc"))
        );
    }

    #[test]
    fn paths_use_one_apple_support_root_and_caches_and_ignore_xdg() {
        let resolved = paths::resolve(fake_env(&[
            ("HOME", "/Users/tester"),
            ("XDG_DATA_HOME", "/Users/tester/xdg-data"),
            ("XDG_CACHE_HOME", "/Users/tester/xdg-cache"),
            ("TMPDIR", "/var/folders/0z/abc/T"),
        ]));
        assert_eq!(resolved.home, Some(PathBuf::from("/Users/tester")));
        assert_eq!(
            resolved.data_home,
            Some(PathBuf::from("/Users/tester/Library/Application Support"))
        );
        assert_eq!(
            resolved.cache_home,
            Some(PathBuf::from("/Users/tester/Library/Caches"))
        );
        assert_eq!(resolved.config_home, resolved.data_home);
        assert_eq!(resolved.runtime_dir, Some(PathBuf::from("/tmp")));
        // The XDG overrides must not move the macOS roots.
        assert!(!resolved.data_home.unwrap().ends_with("xdg-data"));
    }

    #[test]
    fn app_roots_append_the_bundle_id_and_cache_name() {
        let adapter = MacArmAdapter::new();
        let resolved = paths::resolve(fake_env(&[("HOME", "/Users/tester")]));
        let data = paths::app_data_root_from(&resolved, false).unwrap();
        assert_eq!(
            data,
            PathBuf::from("/Users/tester/Library/Application Support/io.github.huou07.orApp")
        );
        let cache = paths::app_cache_root_from(&resolved, false).unwrap();
        assert_eq!(
            cache,
            PathBuf::from("/Users/tester/Library/Caches/Opencut-Reinforced")
        );
        assert_eq!(adapter.identity().adapter_id, "mac-arm");
    }

    #[test]
    fn or_data_root_and_or_cache_root_overrides_name_the_folder_itself() {
        let resolved = paths::resolve(fake_env(&[
            ("HOME", "/Users/tester"),
            ("OR_DATA_ROOT", "/tmp/or-test-data"),
            ("OR_CACHE_ROOT", "/tmp/or-test-cache"),
        ]));
        assert_eq!(resolved.data_home, Some(PathBuf::from("/tmp/or-test-data")));
        assert_eq!(
            resolved.cache_home,
            Some(PathBuf::from("/tmp/or-test-cache"))
        );
        assert_eq!(
            paths::app_data_root_from(&resolved, true),
            Some(PathBuf::from("/tmp/or-test-data"))
        );
        assert_eq!(
            paths::app_cache_root_from(&resolved, true),
            Some(PathBuf::from("/tmp/or-test-cache"))
        );
        // A relative override is ignored instead of depending on the cwd.
        let relative = paths::resolve(fake_env(&[
            ("HOME", "/Users/tester"),
            ("OR_DATA_ROOT", "relative/path"),
        ]));
        assert_eq!(
            relative.data_home,
            Some(PathBuf::from("/Users/tester/Library/Application Support"))
        );
    }

    #[test]
    fn private_dir_is_0700_and_private_files_are_0600_with_new_and_truncate_modes() {
        let scratch = or_scratch::Scratch::new("or-mac-adapter-fs");
        let adapter = MacArmAdapter::new();
        let dir = scratch.path().join("private");
        adapter.create_private_dir(&dir).unwrap();
        assert_eq!(
            std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o700
        );

        let file = dir.join("secret");
        let mut created = adapter
            .open_private_file(&file, PrivateFileMode::CreateNew)
            .unwrap();
        use std::io::Write;
        created.write_all(b"one").unwrap();
        drop(created);
        assert_eq!(
            std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(
            adapter
                .open_private_file(&file, PrivateFileMode::CreateNew)
                .is_err(),
            "CreateNew must refuse an existing file"
        );
        adapter.write_private_file(&file, b"two").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"two");

        let executable = dir.join("launch.sh");
        std::fs::write(&executable, b"#!/bin/sh\n").unwrap();
        adapter.set_executable(&executable).unwrap();
        assert_eq!(
            std::fs::metadata(&executable).unwrap().permissions().mode() & 0o777,
            0o755
        );
    }

    #[test]
    fn replace_file_and_parent_sync_publish_atomically() {
        let scratch = or_scratch::Scratch::new("or-mac-adapter-publish");
        let adapter = MacArmAdapter::new();
        let staging = scratch.path().join("staging");
        adapter.create_private_dir(&staging).unwrap();
        let temp = staging.join(".out.tmp");
        let destination = staging.join("out.mp4");
        adapter.write_private_file(&temp, b"new").unwrap();
        adapter.replace_file(&temp, &destination).unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"new");
        assert!(!temp.exists());
        adapter.sync_parent(&staging).unwrap();
    }

    #[test]
    fn process_liveness_and_termination_use_the_posix_commands() {
        let adapter = MacArmAdapter::new();
        assert!(adapter.process_is_alive(std::process::id()));
        let mut child = std::process::Command::new("/bin/sh")
            .args(["-c", "exit 0"])
            .spawn()
            .expect("spawn short child");
        let pid = child.id();
        let _ = child.wait();
        assert!(!adapter.process_is_alive(pid));
        adapter.terminate_process(pid);
        assert!(adapter.kill_process_tree(pid).is_ok());
    }

    #[test]
    fn a_child_spawned_for_a_harness_is_in_its_own_process_group_and_killed_as_a_tree() {
        use or_platform::PlatformAdapter;
        let adapter = MacArmAdapter::new();
        let mut command = std::process::Command::new("/bin/sh");
        command.args(["-c", "sleep 300 & echo $!; wait"]);
        let mut child = adapter.spawn_child(&mut command).expect("spawn wrapper");
        let pid = child.id();
        let pgid = std::process::Command::new("ps")
            .args(["-o", "pgid=", "-p", &pid.to_string()])
            .output()
            .ok()
            .and_then(|out| {
                String::from_utf8_lossy(&out.stdout)
                    .trim()
                    .parse::<u32>()
                    .ok()
            });
        assert_eq!(pgid, Some(pid), "the harness child is its own group leader");
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(adapter.kill_process_tree(pid).is_ok());
        // Reap the direct child first: a zombie still belongs to the group.
        let _ = child.wait();
        // SIGTERM is delivered asynchronously; let the group finish exiting.
        for _ in 0..40 {
            let empty = std::process::Command::new("pgrep")
                .args(["-g", &pid.to_string()])
                .output()
                .ok()
                .map(|out| out.stdout.trim_ascii().is_empty())
                .unwrap_or(true);
            if empty {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let survivors = std::process::Command::new("pgrep")
            .args(["-g", &pid.to_string()])
            .output()
            .ok()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
            .unwrap_or_default();
        assert!(
            survivors.is_empty(),
            "no process may survive in the harness group: {survivors:?}"
        );
        let _ = child.wait();
    }

    #[test]
    fn loader_and_probe_helpers_follow_the_macos_conventions() {
        let adapter = MacArmAdapter::new();
        let paths = probe::dynamic_library_search_paths(fake_env(&[(
            "DYLD_LIBRARY_PATH",
            "/tmp/ffmpeg/lib:/tmp/other",
        )]));
        assert_eq!(
            paths,
            vec![
                PathBuf::from("/tmp/ffmpeg/lib"),
                PathBuf::from("/tmp/other")
            ]
        );
        assert!(
            probe::dynamic_library_search_paths(fake_env(&[("DYLD_LIBRARY_PATH", "")])).is_empty()
        );
        assert_eq!(
            adapter.packaged_library_dir(Path::new(
                "/Applications/Opencut Reinforced.app/Contents/MacOS/or_app"
            )),
            Some(PathBuf::from(
                "/Applications/Opencut Reinforced.app/Contents/Frameworks"
            ))
        );
        // The loader seam names both dyld variables, prepending the library dir.
        let overrides = adapter.loader_environment(Path::new("/opt/ffmpeg-prefix/lib"));
        let names: Vec<&str> = overrides.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            vec!["DYLD_LIBRARY_PATH", "DYLD_FALLBACK_LIBRARY_PATH"]
        );
        assert!(overrides.iter().all(|(_, value)| {
            value
                .to_string_lossy()
                .starts_with("/opt/ffmpeg-prefix/lib")
        }));
        #[cfg(target_os = "macos")]
        assert!(adapter.loaded_library_path("libSystem").is_some());
        assert!(
            adapter
                .loaded_library_path("no-such-library-for-or")
                .is_none()
        );
        let fonts = adapter.system_font_directories();
        assert!(fonts.contains(&PathBuf::from("/System/Library/Fonts")));
        assert!(portable_file_name_is_safe("project.orproj"));
        assert!(adapter.is_host_metadata_name(".DS_Store"));
        assert!(adapter.is_host_metadata_name("._clip.mp4"));
        assert!(!adapter.is_host_metadata_name("clip.mp4"));
    }

    #[test]
    fn the_adapter_seam_refuses_an_apfs_case_collision_pair() {
        // APFS folds letter case by default: `Clip.mp4` and `clip.mp4` are one
        // file. The adapter seam used by the web folder import reports the
        // pair, and an exact duplicate or a metadata-only pair is not a
        // collision.
        let adapter = MacArmAdapter::new();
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
                .find_case_collisions(&[".DS_Store".to_owned(), ".ds_store".to_owned()])
                .is_empty()
        );
    }

    #[test]
    fn machine_profile_uses_the_live_mac_snapshot_and_metal_when_available() {
        use or_platform::{EncoderProbeTable, WgpuAdapterInfo, WgpuAdapterSnapshot};
        let adapter = MacArmAdapter::new();
        let wgpu = WgpuAdapterSnapshot {
            adapters: vec![WgpuAdapterInfo {
                index: 0,
                name: "Apple M5".to_owned(),
                backend: "metal".to_owned(),
                device_type: "integrated".to_owned(),
                driver: String::new(),
                driver_info: String::new(),
                vendor_id: Some(0x106b),
                device_id: Some(0),
            }],
        };
        let profile = adapter.machine_profile(&EncoderProbeTable::default(), &wgpu);
        assert_eq!(profile.adapter_id, "mac-arm");
        assert_eq!(profile.render.backend, "metal");
        assert!(profile.cpu.logical_cores >= 1);
        assert!(profile.threads.decode >= 1);
        assert_eq!(profile.environment.os_id, "macos");
        let selections =
            adapter.machine_encoder_selections(&profile, &EncoderProbeTable::default());
        assert_eq!(selections.len(), 8);
    }
}
