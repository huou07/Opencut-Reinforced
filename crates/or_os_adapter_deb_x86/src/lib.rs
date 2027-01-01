//! Static OS adapter for Debian x86_64 (`deb-x86`).
//!
//! `posix` holds the shared Linux/POSIX primitives; `paths`, `probe` and the
//! identity/capability metadata in this file hold the Debian x86_64 bundle.
//! A future Fedora/ARM64 adapter reuses `posix`/`paths`/`probe` and differs only
//! in identity/packaging metadata.

mod fs_guard;
mod garbage;
mod machine;
mod paths;
mod posix;
mod probe;

pub use fs_guard::is_host_metadata_name;
pub use machine::{parse_cpu, plan_machine_profile};

use or_platform::{
    AppPaths, Architecture, EncoderFamily, FontDiscoveryKind, HardwareHints, IpcTransportKind,
    OsFamily, PixelOrder, PlatformAdapter, PlatformCapabilities, PrivateFileMode, RuntimeIdentity,
    SecretStoreKind,
};
use std::fs::File;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default)]
pub struct DebX86Adapter;

impl DebX86Adapter {
    pub const fn new() -> Self {
        Self
    }
}

/// The one static adapter value installed at the composition root.
pub static DEB_X86: DebX86Adapter = DebX86Adapter;

/// Install the Debian adapter as the process-wide host adapter. Idempotent.
pub fn install_host() -> bool {
    tune_glibc_allocator();
    or_platform::install_host(&DEB_X86)
}

/// Pins glibc's mmap and trim thresholds for the process.
///
/// Video decoding allocates and frees full-frame buffers (3–8 MB) on decoder
/// worker threads. glibc's dynamic mmap threshold raised itself to ~32 MB after
/// the first large block was freed, so later frame buffers could land in the
/// per-thread arenas — and a freed frame stayed in the arena instead of being
/// unmapped. Closing a project then showed ~900 MB resident at Home while only
/// ~400 MB was live. Pinning the threshold keeps large buffers mmap'd (unmapped
/// on free) and makes freed arena tops return to the OS. Setting
/// `M_MMAP_THRESHOLD` explicitly also disables glibc's dynamic adjustment.
fn tune_glibc_allocator() {
    // glibc-only: the crate is compiled by other-target test bins that link it
    // as a dev-dependency, where `mallopt` does not exist.
    #[cfg(target_os = "linux")]
    {
        use std::sync::OnceLock;
        static TUNED: OnceLock<()> = OnceLock::new();
        TUNED.get_or_init(|| {
            unsafe extern "C" {
                fn mallopt(param: i32, value: i32) -> i32;
            }
            const M_TRIM_THRESHOLD: i32 = -1;
            const M_MMAP_THRESHOLD: i32 = -3;
            // SAFETY: `mallopt` takes two integers; both values are the documented
            // glibc constants for the trim and mmap thresholds. No pointer or
            // lifetime contract is involved.
            unsafe {
                let _ = mallopt(M_MMAP_THRESHOLD, 128 * 1024);
                let _ = mallopt(M_TRIM_THRESHOLD, 128 * 1024);
            }
        });
    }
}

const IDENTITY: RuntimeIdentity = RuntimeIdentity {
    adapter_id: "deb-x86",
    os: OsFamily::Linux,
    arch: Architecture::X86_64,
    packaging: "deb",
};

const CAPABILITIES: PlatformCapabilities = PlatformCapabilities {
    identity: IDENTITY,
    path_separator: '/',
    case_sensitive_fs: true,
    unix_mode_bits: true,
    ipc_transport: IpcTransportKind::UnixSocket,
    secret_store: SecretStoreKind::PrivateFiles0600,
    font_discovery: FontDiscoveryKind::SystemDirectories,
    viewer_pixel_order: PixelOrder::Rgba,
    encoder_backends: &["vaapi", "nvenc"],
    helper_suffix: "",
    ffmpeg_library_rpath_token: "$ORIGIN",
    runtime_dir_env: Some("XDG_RUNTIME_DIR"),
};

impl PlatformAdapter for DebX86Adapter {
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
        // glibc reads LD_LIBRARY_PATH; prepend the requested directory to the
        // current list so a prefix helper resolves its own FFmpeg libraries.
        let mut paths = vec![library_dir.to_path_buf()];
        paths.extend(self.dynamic_library_search_paths());
        match std::env::join_paths(paths) {
            Ok(joined) => vec![("LD_LIBRARY_PATH".to_owned(), joined)],
            Err(_) => Vec::new(),
        }
    }

    fn hardware_hints(&self) -> HardwareHints {
        probe::hardware_hints()
    }

    fn machine_profile(
        &self,
        encoders: &or_platform::EncoderProbeTable,
        wgpu: &or_platform::WgpuAdapterSnapshot,
    ) -> or_platform::MachineProfile {
        let (sysfs, env) = probe::machine_snapshots();
        machine::plan_machine_profile(IDENTITY.adapter_id, &sysfs, &env, encoders, wgpu)
    }

    fn machine_encoder_selections(
        &self,
        profile: &or_platform::MachineProfile,
        encoders: &or_platform::EncoderProbeTable,
    ) -> Vec<or_platform::EncodeSelection> {
        let encode_device = profile.overrides.encode_device.as_deref();
        let mut warnings = Vec::new();
        machine::plan_encode_selections(
            &profile.gpus,
            &encoders.entries,
            encode_device,
            profile.overrides.disable_hw_encode,
            &mut warnings,
        )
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

    fn system_font_directories(&self) -> Vec<PathBuf> {
        probe::system_font_directories(self.paths().home.as_deref())
    }

    fn is_host_metadata_name(&self, name: &str) -> bool {
        fs_guard::is_host_metadata_name(name)
    }

    fn vpn_ipv4_addresses(&self) -> Vec<std::net::IpAddr> {
        probe::vpn_ipv4_addresses()
    }

    fn program_search_directories(&self) -> Vec<PathBuf> {
        probe::program_search_directories(self.paths().home.as_deref())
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
        let env_temp = std::env::temp_dir();
        if !temp_roots.iter().any(|root| root == &env_temp) {
            temp_roots.push(env_temp);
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
        // EBUSY (16) and ETXTBSY (26): another process holds the file open.
        matches!(error.raw_os_error(), Some(16) | Some(26))
    }

    fn disk_usage(&self, path: &Path) -> Option<(u64, u64)> {
        garbage::disk_usage(path)
    }

    fn release_freed_heap(&self) {
        #[cfg(target_os = "linux")]
        {
            unsafe extern "C" {
                fn malloc_trim(pad: usize) -> i32;
            }
            // SAFETY: `malloc_trim` takes a single `size_t` padding argument and
            // has no pointer or lifetime contract; 0 releases everything
            // releasable.
            unsafe {
                let _ = malloc_trim(0);
            }
        }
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
    fn identity_and_static_capabilities_are_the_debian_bundle() {
        let adapter = DebX86Adapter::new();
        let identity = adapter.identity();
        assert_eq!(identity.adapter_id, "deb-x86");
        assert_eq!(identity.os, OsFamily::Linux);
        assert_eq!(identity.arch, Architecture::X86_64);
        let caps = adapter.capabilities();
        assert_eq!(caps.viewer_pixel_order, PixelOrder::Rgba);
        assert_eq!(caps.secret_store, SecretStoreKind::PrivateFiles0600);
        assert_eq!(caps.ffmpeg_library_rpath_token, "$ORIGIN");
        assert_eq!(adapter.helper_binary_name("ffmpeg"), "ffmpeg");
        assert_eq!(adapter.helper_binary_name("ffprobe"), "ffprobe");
    }

    #[test]
    fn optional_tool_directories_include_the_per_user_installer_folders() {
        let directories = probe::program_search_directories(Some(Path::new("/home/tester")));
        for expected in [
            PathBuf::from("/usr/local/bin"),
            PathBuf::from("/usr/bin"),
            PathBuf::from("/bin"),
            PathBuf::from("/home/tester/.local/bin"),
            PathBuf::from("/home/tester/.cargo/bin"),
        ] {
            assert!(
                directories.contains(&expected),
                "missing {}",
                expected.display()
            );
        }
    }

    #[test]
    fn paths_follow_xdg_and_fallback_to_home_then_tmp() {
        let resolved = paths::resolve(fake_env(&[
            ("HOME", "/home/tester"),
            ("XDG_CACHE_HOME", "/tmp/cache"),
            ("XDG_RUNTIME_DIR", "/run/user/1000"),
        ]));
        assert_eq!(resolved.home, Some(PathBuf::from("/home/tester")));
        assert_eq!(resolved.cache_home, Some(PathBuf::from("/tmp/cache")));
        assert_eq!(
            resolved.config_home,
            Some(PathBuf::from("/home/tester/.config"))
        );
        assert_eq!(
            resolved.data_home,
            Some(PathBuf::from("/home/tester/.local/share"))
        );
        assert_eq!(resolved.runtime_dir, Some(PathBuf::from("/run/user/1000")));

        let fallback = paths::resolve(fake_env(&[
            ("HOME", "/home/tester"),
            ("XDG_CACHE_HOME", ""),
            ("XDG_RUNTIME_DIR", "relative/ignored"),
        ]));
        assert_eq!(
            fallback.cache_home,
            Some(PathBuf::from("/home/tester/.cache"))
        );
        assert_eq!(fallback.runtime_dir, Some(PathBuf::from("/tmp")));
        assert_eq!(paths::resolve(fake_env(&[])).home, None);
    }

    #[test]
    fn private_dir_is_0700_and_private_files_are_0600_with_new_and_truncate_modes() {
        let scratch = or_scratch::Scratch::new("or-deb-adapter-fs");
        let adapter = DebX86Adapter::new();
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
        let scratch = or_scratch::Scratch::new("or-deb-adapter-publish");
        let adapter = DebX86Adapter::new();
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
    fn encoder_candidates_match_the_packaged_linux_lists() {
        let adapter = DebX86Adapter::new();
        assert_eq!(
            adapter.encoder_candidates(EncoderFamily::H264),
            &["h264_vaapi", "h264_nvenc", "h264_open", "libx264"]
        );
        assert_eq!(
            adapter.encoder_candidates(EncoderFamily::Hevc),
            &["hevc_vaapi", "hevc_nvenc", "libx265"]
        );
        assert_eq!(
            adapter.encoder_candidates(EncoderFamily::Av1),
            &["av1_vaapi", "av1_nvenc", "libsvtav1", "libaom-av1"]
        );
    }

    #[test]
    fn loader_and_probe_helpers_follow_existing_linux_conventions() {
        let adapter = DebX86Adapter::new();
        let paths = probe::dynamic_library_search_paths(fake_env(&[(
            "LD_LIBRARY_PATH",
            "/opt/ffmpeg/lib:/tmp/other",
        )]));
        assert_eq!(
            paths,
            vec![
                PathBuf::from("/opt/ffmpeg/lib"),
                PathBuf::from("/tmp/other")
            ]
        );
        assert!(
            probe::dynamic_library_search_paths(fake_env(&[("LD_LIBRARY_PATH", "")])).is_empty()
        );
        assert_eq!(
            adapter.packaged_library_dir(Path::new("/opt/or/or_app")),
            Some(PathBuf::from("/opt/or/lib"))
        );
        // The loader seam names LD_LIBRARY_PATH for a child, prepending the
        // requested library directory (a prefix ffmpeg resolves its own libs).
        let overrides = adapter.loader_environment(Path::new("/opt/ffmpeg-prefix/lib"));
        assert_eq!(overrides.len(), 1);
        assert_eq!(overrides[0].0, "LD_LIBRARY_PATH");
        assert!(
            overrides[0]
                .1
                .to_string_lossy()
                .starts_with("/opt/ffmpeg-prefix/lib"),
            "{overrides:?}"
        );
        // `/proc/self/maps` exists on Linux only; the crate is compiled by other
        // targets' test bins as a dev-dependency, where this read has no source.
        #[cfg(target_os = "linux")]
        assert!(
            adapter
                .loaded_library_path("libc.so")
                .is_some_and(|path| path.starts_with('/')),
            "the process maps list libc on Linux"
        );
        assert!(
            adapter
                .loaded_library_path("no-such-library-for-or")
                .is_none()
        );

        let scratch = or_scratch::Scratch::new("or-deb-adapter-dri");
        std::fs::write(scratch.path().join("renderD128"), b"").unwrap();
        std::fs::write(scratch.path().join("renderD129"), b"").unwrap();
        std::fs::write(scratch.path().join("card0"), b"").unwrap();
        let nodes = probe::drm_render_nodes_in(scratch.path());
        assert_eq!(
            nodes,
            vec![
                scratch.path().join("renderD128"),
                scratch.path().join("renderD129")
            ]
        );
        let fonts = adapter.system_font_directories();
        assert!(fonts.contains(&PathBuf::from("/usr/share/fonts")));
        assert!(portable_file_name_is_safe("project.orproj"));
    }

    #[test]
    fn process_liveness_and_termination_use_the_posix_commands() {
        let adapter = DebX86Adapter::new();
        assert!(adapter.process_is_alive(std::process::id()));
        let mut child = std::process::Command::new("/bin/sh")
            .args(["-c", "exit 0"])
            .spawn()
            .expect("spawn short child");
        let pid = child.id();
        let _ = child.wait();
        assert!(
            !adapter.process_is_alive(pid),
            "a reaped child is not alive"
        );
        adapter.terminate_process(pid);
        assert!(adapter.kill_process_tree(pid).is_ok());
    }

    #[test]
    fn a_child_spawned_for_a_harness_is_in_its_own_process_group_and_killed_as_a_tree() {
        use or_platform::PlatformAdapter;
        let adapter = DebX86Adapter::new();
        let mut command = std::process::Command::new("/bin/sh");
        command.args(["-c", "sleep 300 & echo $!; wait"]);
        let mut child = adapter.spawn_child(&mut command).expect("spawn wrapper");
        let pid = child.id();
        // The child leads its own process group (pgid == pid) so its grandchild
        // (the background sleep) can be signalled with the group.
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
        // Give the shell a moment to start the background sleep.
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
        // The group is gone: no process remains in it.
        let survivors = std::process::Command::new("pgrep")
            .args(["-g", &pid.to_string()])
            .output()
            .ok()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
            .unwrap_or_default();
        if !survivors.is_empty() {
            let ps = std::process::Command::new("ps")
                .args(["-o", "pid,pgid,ppid,stat,cmd", "-p", survivors.trim()])
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                .unwrap_or_default();
            panic!("no process may survive in the harness group: {survivors:?}\n{ps}");
        }
        let _ = child.wait();
    }
}
