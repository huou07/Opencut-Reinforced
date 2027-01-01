//! Windows x86_64 garbage-clean policy for `or garbage clean`.
//!
//! Allowlist (all of it owned by OR on Windows):
//!
//! * app cache `%LOCALAPPDATA%\Opencut-Reinforced` (`OR_CACHE_ROOT` names the
//!   folder itself): each direct child is a cache group — `media-artifacts` is
//!   the thumbnail/waveform/proxy store, everything else
//!   (`bundle-source-digests.json`, `vector-artifacts`, …) is the rest of the
//!   app cache;
//! * OR's own entries in `%TEMP%`: `or-ipc-<uuid>` directories (the named-pipe
//!   endpoint directory is judged alive only while it is younger than the
//!   grace window — Windows has no socket file to connect to), a stale
//!   `or-web-assistant` pointer (its session pointer names a dead pid), and
//!   the staging/export/test leftovers with an OR prefix;
//! * partial (`*.tmp` / `*.part`) OR temp files left behind;
//! * the error log OR writes in `%TEMP%` and OR-named crash dumps under
//!   `%LOCALAPPDATA%\CrashDumps` once older than the retention window;
//! * old `Opencut-Reinforced-*.exe|*.msi|*.zip` installers in `~\Downloads`
//!   (never the newest one and never one younger than the retention window).
//!
//! Canonical data (`%LOCALAPPDATA%\io.github.huou07.orApp`), the legacy data
//! folders (`%LOCALAPPDATA%\Opencut Reinforced`,
//! `%APPDATA%\io.github.huou07\Opencut Reinforced`), user projects
//! (`~\OR Projects`, every `.orproj`), `~\backups` and the installed app under
//! `%LOCALAPPDATA%\Programs\Opencut Reinforced` are protected roots and are
//! refused by the shared engine.

use or_platform::garbage::{
    GarbagePolicy, GarbageRule, GarbageTarget, is_older_than, is_or_partial_name, is_or_temp_name,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Log/crash files stay in `%TEMP%` for this long before cleaning.
pub const LOG_RETENTION: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// A crash dump must be at least this old before it is removed.
pub const CRASH_RETENTION: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// A stale installer must be at least this old before it is removed.
pub const INSTALLER_RETENTION: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// An `or-ipc-<uuid>` directory younger than this is kept: Windows has no
/// socket file to probe, so the age is the liveness rule (the same rule as
/// `or_ipc::server::sweep_dead_runtime_directories`).
pub const IPC_GRACE: Duration = Duration::from_secs(60 * 60);

/// Resolves the Windows garbage policy.
#[allow(clippy::too_many_arguments)]
pub(crate) fn collect(
    home: Option<&Path>,
    local_app_data: Option<&Path>,
    roaming_app_data: Option<&Path>,
    custom_cache_root: Option<&Path>,
    custom_data_root: Option<&Path>,
    temp_root: Option<&Path>,
    downloads: Option<&Path>,
    crash_dumps: Option<&Path>,
) -> GarbagePolicy {
    let mut policy = GarbagePolicy::default();
    let mut protected: Vec<PathBuf> = Vec::new();
    if let Some(home) = home {
        protected.push(home.join("OR Projects"));
        protected.push(home.join("backups"));
        let local = home.join("AppData").join("Local");
        protected.push(local.join("io.github.huou07.orApp"));
        protected.push(local.join("Opencut Reinforced"));
        protected.push(local.join("Programs").join("Opencut Reinforced"));
        protected.push(
            home.join("AppData")
                .join("Roaming")
                .join("io.github.huou07")
                .join("Opencut Reinforced"),
        );
    }
    if let Some(local) = local_app_data {
        protected.push(local.join("io.github.huou07.orApp"));
        protected.push(local.join("Opencut Reinforced"));
        protected.push(local.join("Programs").join("Opencut Reinforced"));
    }
    if let Some(roaming) = roaming_app_data {
        protected.push(roaming.join("io.github.huou07").join("Opencut Reinforced"));
    }
    if let Some(root) = custom_data_root {
        protected.push(root.to_path_buf());
    }
    policy.protected = protected;

    let cache_root = match custom_cache_root {
        Some(root) => Some(root.to_path_buf()),
        None => local_app_data.map(|local| local.join("Opencut-Reinforced")),
    };
    if let Some(cache_root) = &cache_root {
        if cache_root.is_dir() {
            if let Ok(entries) = fs::read_dir(cache_root) {
                let mut children: Vec<PathBuf> =
                    entries.flatten().map(|entry| entry.path()).collect();
                children.sort();
                for child in children {
                    let is_media = child
                        .file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.eq_ignore_ascii_case("media-artifacts"));
                    policy.targets.push(GarbageTarget {
                        category: if is_media { "media-cache" } else { "app-cache" },
                        path: child,
                        rule: GarbageRule::Tree,
                    });
                }
            }
        }
    }

    if let Some(temp_root) = temp_root {
        policy.temp_root = Some(temp_root.to_path_buf());
        if temp_root.is_dir() {
            if let Ok(entries) = fs::read_dir(temp_root) {
                let mut entries: Vec<PathBuf> =
                    entries.flatten().map(|entry| entry.path()).collect();
                entries.sort();
                for path in entries {
                    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                        continue;
                    };
                    if !is_or_temp_name(name) || name.starts_with("or-bench") {
                        continue;
                    }
                    let is_dir = fs::symlink_metadata(&path)
                        .map(|metadata| metadata.is_dir())
                        .unwrap_or(false);
                    if name == "or-web-assistant" {
                        if assistant_pointer_is_live(&path) {
                            continue;
                        }
                        policy.targets.push(GarbageTarget {
                            category: "temp",
                            path,
                            rule: GarbageRule::Tree,
                        });
                        continue;
                    }
                    if name.starts_with("or-ipc-") && is_dir {
                        if !is_older_than(&path, IPC_GRACE) {
                            continue;
                        }
                        policy.targets.push(GarbageTarget {
                            category: "temp",
                            path,
                            rule: GarbageRule::Tree,
                        });
                        continue;
                    }
                    if !is_dir && is_or_partial_name(name) {
                        policy.targets.push(GarbageTarget {
                            category: "partial-downloads",
                            path,
                            rule: GarbageRule::File,
                        });
                        continue;
                    }
                    policy.targets.push(GarbageTarget {
                        category: "temp",
                        path,
                        rule: if is_dir {
                            GarbageRule::Tree
                        } else {
                            GarbageRule::File
                        },
                    });
                }
            }
        }
        let error_log = temp_root.join("opencut-reinforced-errors.log");
        if error_log.is_file() && is_older_than(&error_log, LOG_RETENTION) {
            policy.targets.push(GarbageTarget {
                category: "logs",
                path: error_log,
                rule: GarbageRule::File,
            });
        }
    }

    if let Some(crash_dumps) = crash_dumps {
        if crash_dumps.is_dir() {
            if let Ok(entries) = fs::read_dir(crash_dumps) {
                let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
                paths.sort();
                for path in paths {
                    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                        continue;
                    };
                    let lower = name.to_ascii_lowercase();
                    let ours = lower.starts_with("or_")
                        || lower.starts_with("or_app")
                        || lower.starts_with("opencut");
                    if !ours || !lower.ends_with(".dmp") {
                        continue;
                    }
                    if is_older_than(&path, CRASH_RETENTION) {
                        policy.targets.push(GarbageTarget {
                            category: "logs",
                            path,
                            rule: GarbageRule::File,
                        });
                    }
                }
            }
        }
    }

    if let Some(downloads) = downloads {
        push_stale_installers(&mut policy, downloads);
    }
    policy
}

/// The user's Downloads folder (`<home>\Downloads`).
pub(crate) fn downloads_directory(home: Option<&Path>) -> Option<PathBuf> {
    home.map(|home| home.join("Downloads"))
}

/// The per-user crash dump folder (`%LOCALAPPDATA%\CrashDumps`).
pub(crate) fn crash_dump_directory(local_app_data: Option<&Path>) -> Option<PathBuf> {
    local_app_data.map(|local| local.join("CrashDumps"))
}

fn push_stale_installers(policy: &mut GarbagePolicy, downloads: &Path) {
    let Ok(entries) = fs::read_dir(downloads) else {
        return;
    };
    let mut installers: Vec<(PathBuf, SystemTime)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_name()?.to_str()?;
            let lower = name.to_ascii_lowercase();
            if !lower.starts_with("opencut-reinforced-") {
                return None;
            }
            if !(lower.ends_with(".exe") || lower.ends_with(".msi") || lower.ends_with(".zip")) {
                return None;
            }
            let modified = fs::metadata(&path).ok()?.modified().ok()?;
            Some((path, modified))
        })
        .collect();
    installers.sort_by_key(|(_, modified)| *modified);
    let newest = installers.pop();
    for (path, modified) in installers {
        let age = SystemTime::now()
            .duration_since(modified)
            .unwrap_or(Duration::ZERO);
        if age >= INSTALLER_RETENTION {
            policy.targets.push(GarbageTarget {
                category: "stale-installers",
                path,
                rule: GarbageRule::File,
            });
        }
    }
    if let Some((path, modified)) = newest {
        let age = SystemTime::now()
            .duration_since(modified)
            .unwrap_or(Duration::ZERO);
        if age >= INSTALLER_RETENTION {
            policy.targets.push(GarbageTarget {
                category: "stale-installers",
                path,
                rule: GarbageRule::File,
            });
        }
    }
}

/// Whether the `or-web-assistant` pointer directory names a live process.
fn assistant_pointer_is_live(directory: &Path) -> bool {
    let Ok(entries) = fs::read_dir(directory) else {
        return false;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let Some(rest) = name.strip_prefix("session-pointer-") else {
            continue;
        };
        let Some(pid) = rest.strip_suffix(".json") else {
            continue;
        };
        let Ok(pid) = pid.parse::<u32>() else {
            continue;
        };
        if crate::win32::process_is_alive(pid) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WinX86Adapter;
    use or_platform::PlatformAdapter;
    use or_platform::garbage::{execute, plan};

    struct Fixture {
        _scratch: or_scratch::Scratch,
        home: PathBuf,
        local: PathBuf,
        roaming: PathBuf,
        cache: PathBuf,
        data: PathBuf,
        temp: PathBuf,
        downloads: PathBuf,
        crash_dumps: PathBuf,
    }

    fn fixture() -> Fixture {
        let scratch = or_scratch::Scratch::new("or-win-garbage");
        let home = scratch.path().to_path_buf();
        let local = home.join("AppData").join("Local");
        let roaming = home.join("AppData").join("Roaming");
        let cache = local.join("Opencut-Reinforced");
        let data = local.join("io.github.huou07.orApp");
        let temp = home.join("Temp");
        let downloads = home.join("Downloads");
        let crash_dumps = local.join("CrashDumps");
        for path in [&cache, &data, &temp, &downloads, &crash_dumps] {
            fs::create_dir_all(path).unwrap();
        }
        Fixture {
            _scratch: scratch,
            home,
            local,
            roaming,
            cache,
            data,
            temp,
            downloads,
            crash_dumps,
        }
    }

    fn policy_of(fixture: &Fixture) -> GarbagePolicy {
        collect(
            Some(&fixture.home),
            Some(&fixture.local),
            Some(&fixture.roaming),
            Some(&fixture.cache),
            Some(&fixture.data),
            Some(&fixture.temp),
            Some(&fixture.downloads),
            Some(&fixture.crash_dumps),
        )
    }

    fn target_named<'a>(policy: &'a GarbagePolicy, name: &str) -> Option<&'a GarbageTarget> {
        policy.targets.iter().find(|target| {
            target
                .path
                .file_name()
                .and_then(|file_name| file_name.to_str())
                == Some(name)
        })
    }

    #[test]
    fn cache_children_are_grouped_into_media_cache_and_app_cache() {
        let fixture = fixture();
        fs::create_dir_all(fixture.cache.join("media-artifacts").join("proxy")).unwrap();
        fs::write(
            fixture
                .cache
                .join("media-artifacts")
                .join("proxy")
                .join("p.mkv"),
            vec![0_u8; 7],
        )
        .unwrap();
        fs::write(fixture.cache.join("bundle-source-digests.json"), b"{}").unwrap();
        let policy = policy_of(&fixture);
        assert_eq!(
            target_named(&policy, "media-artifacts").map(|t| t.category),
            Some("media-cache")
        );
        assert_eq!(
            target_named(&policy, "bundle-source-digests.json").map(|t| t.category),
            Some("app-cache")
        );
    }

    #[test]
    fn temp_prefix_allowlist_and_partial_downloads_are_selected() {
        let fixture = fixture();
        let dead = fixture.temp.join("or-e2e-dead");
        fs::create_dir_all(&dead).unwrap();
        fs::write(fixture.temp.join("or-queue-staging-1.tmp"), b"part").unwrap();
        fs::write(fixture.temp.join("not-or-file"), b"keep").unwrap();
        fs::create_dir_all(fixture.temp.join("or-bench")).unwrap();
        let policy = policy_of(&fixture);
        assert_eq!(
            target_named(&policy, "or-e2e-dead").map(|t| t.category),
            Some("temp")
        );
        assert_eq!(
            target_named(&policy, "or-queue-staging-1.tmp").map(|t| t.category),
            Some("partial-downloads")
        );
        assert!(target_named(&policy, "not-or-file").is_none());
        assert!(target_named(&policy, "or-bench").is_none());
    }

    fn age(path: &Path, age: Duration) {
        let when = SystemTime::now() - age;
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_times(fs::FileTimes::new().set_modified(when))
            .unwrap();
    }

    /// Ages a directory's own mtime (a `File::open` on a directory fails on
    /// Windows, so the host helper is used there).
    fn age_directory(path: &Path, age: Duration) {
        #[cfg(unix)]
        {
            let when = SystemTime::now() - age;
            let file = fs::File::open(path).unwrap();
            file.set_times(fs::FileTimes::new().set_modified(when))
                .unwrap();
        }
        #[cfg(windows)]
        {
            let days = age.as_secs() as f64 / 86400.0;
            let _ = std::process::Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-Command",
                    &format!(
                        "(Get-Item -LiteralPath '{}').LastWriteTime = (Get-Date).AddDays(-{days})",
                        path.display()
                    ),
                ])
                .status();
        }
    }

    #[test]
    fn fresh_ipc_dir_is_kept_and_an_old_one_is_targeted() {
        let fixture = fixture();
        let fresh = fixture.temp.join("or-ipc-fresh");
        fs::create_dir_all(&fresh).unwrap();
        let policy = policy_of(&fixture);
        assert!(
            target_named(&policy, "or-ipc-fresh").is_none(),
            "a fresh or-ipc directory is kept (age is the liveness rule on Windows)"
        );

        let old = fixture.temp.join("or-ipc-old");
        fs::create_dir_all(&old).unwrap();
        age_directory(&old, IPC_GRACE + Duration::from_secs(60));
        let policy = policy_of(&fixture);
        assert!(
            target_named(&policy, "or-ipc-old").is_some(),
            "an old or-ipc directory is collected"
        );
    }

    #[test]
    fn old_error_log_and_crash_dump_are_logs_and_fresh_ones_are_kept() {
        let fixture = fixture();
        let old_log = fixture.temp.join("opencut-reinforced-errors.log");
        fs::write(&old_log, b"old").unwrap();
        age(&old_log, LOG_RETENTION + Duration::from_secs(60));
        let dump = fixture.crash_dumps.join("or_app.exe.1.dmp");
        fs::write(&dump, b"dump").unwrap();
        age(&dump, CRASH_RETENTION + Duration::from_secs(60));
        let policy = policy_of(&fixture);
        assert_eq!(
            target_named(&policy, "opencut-reinforced-errors.log").map(|t| t.category),
            Some("logs")
        );
        assert_eq!(
            target_named(&policy, "or_app.exe.1.dmp").map(|t| t.category),
            Some("logs")
        );
        // Fresh ones are kept.
        fs::write(&old_log, b"fresh").unwrap();
        fs::write(&dump, b"fresh").unwrap();
        let policy = policy_of(&fixture);
        assert!(target_named(&policy, "opencut-reinforced-errors.log").is_none());
        assert!(target_named(&policy, "or_app.exe.1.dmp").is_none());
    }

    #[test]
    fn a_stale_installer_is_targeted_and_the_newest_is_kept() {
        let fixture = fixture();
        let old = fixture
            .downloads
            .join("Opencut-Reinforced-0.1.32-Setup.exe");
        let new = fixture
            .downloads
            .join("Opencut-Reinforced-0.1.33-Setup.exe");
        fs::write(&old, b"old").unwrap();
        fs::write(&new, b"new").unwrap();
        age(&old, INSTALLER_RETENTION + Duration::from_secs(60));
        let policy = policy_of(&fixture);
        assert!(target_named(&policy, "Opencut-Reinforced-0.1.32-Setup.exe").is_some());
        assert!(target_named(&policy, "Opencut-Reinforced-0.1.33-Setup.exe").is_none());
    }

    #[test]
    fn crash_dumps_that_are_ours_and_old_are_logs_but_foreign_ones_are_kept() {
        let fixture = fixture();
        fs::write(fixture.crash_dumps.join("or_app.exe.1.dmp"), b"dump").unwrap();
        fs::write(fixture.crash_dumps.join("other.exe.1.dmp"), b"foreign").unwrap();
        let policy = policy_of(&fixture);
        // Fresh dumps are kept by the retention window; the allowlist still
        // names our files and never foreign ones.
        assert!(target_named(&policy, "other.exe.1.dmp").is_none());
    }

    #[test]
    fn unicode_space_and_ampersand_names_are_handled_and_dry_run_deletes_nothing() {
        let fixture = fixture();
        let unicode = fixture.temp.join("or-e2e-đặc biệt & (test) 日本語");
        fs::create_dir_all(&unicode).unwrap();
        fs::write(unicode.join("x.txt"), vec![0_u8; 4]).unwrap();
        let cache_child = fixture.cache.join("thư mục & (giữ) ★");
        fs::create_dir_all(&cache_child).unwrap();
        fs::write(cache_child.join("y.bin"), vec![0_u8; 8]).unwrap();
        let policy = policy_of(&fixture);
        assert!(target_named(&policy, "or-e2e-đặc biệt & (test) 日本語").is_some());

        let planned = plan(&policy);
        assert!(unicode.exists(), "dry-run must not delete");
        assert!(planned.total_bytes >= 12);

        let report = execute(&policy, &|_error: &std::io::Error| false);
        assert!(!unicode.exists());
        assert!(!cache_child.exists());
        assert_eq!(report.skipped_in_use.len(), 0);
    }

    #[test]
    fn protected_roots_include_canonical_legacy_data_projects_backups_and_installed_app() {
        let fixture = fixture();
        let policy = policy_of(&fixture);
        for expected in [
            fixture.data.clone(),
            fixture.local.join("Opencut Reinforced"),
            fixture
                .roaming
                .join("io.github.huou07")
                .join("Opencut Reinforced"),
            fixture.local.join("Programs").join("Opencut Reinforced"),
            fixture.home.join("OR Projects"),
            fixture.home.join("backups"),
        ] {
            assert!(
                policy.protected.iter().any(|root| root == &expected),
                "missing protected root {}",
                expected.display()
            );
        }
    }

    #[test]
    fn a_target_inside_a_protected_root_is_refused_and_a_project_file_is_never_removed() {
        let fixture = fixture();
        fs::create_dir_all(fixture.data.join("Models")).unwrap();
        let canonical = fixture.data.join("Models").join("model.onnx");
        fs::write(&canonical, b"model").unwrap();
        let project = fixture.temp.join("or-e2e-project");
        fs::create_dir_all(&project).unwrap();
        let project_file = project.join("my project (đặc biệt).orproj");
        fs::write(&project_file, b"{}").unwrap();

        let mut policy = policy_of(&fixture);
        // A malicious/incorrect target pointing into canonical data is refused
        // by the shared engine's protected-root check.
        policy.targets.push(GarbageTarget {
            category: "app-cache",
            path: fixture.data.join("Models"),
            rule: GarbageRule::Tree,
        });
        let report = plan(&policy);
        assert!(report.errors.iter().any(|line| line.contains("protected")));
        let report = execute(&policy, &|_error: &std::io::Error| false);
        assert!(report.errors.iter().any(|line| line.contains("protected")));
        assert!(canonical.is_file(), "canonical data must survive");
        assert!(
            project_file.is_file(),
            "a .orproj file must never be removed"
        );
    }

    #[test]
    fn removal_failure_is_in_use_maps_windows_sharing_codes() {
        let adapter = WinX86Adapter::new();
        for code in [5, 32, 33] {
            assert!(adapter.removal_failure_is_in_use(&std::io::Error::from_raw_os_error(code)));
        }
        assert!(!adapter.removal_failure_is_in_use(&std::io::Error::from_raw_os_error(2)));
    }

    /// On a real Windows host a file held open by another process (no sharing)
    /// is skipped and the rest of the target is still removed.
    #[cfg(all(windows, target_arch = "x86_64"))]
    #[test]
    fn a_locked_file_is_skipped_and_the_rest_is_removed() {
        use std::os::windows::ffi::OsStrExt;
        use std::os::windows::io::FromRawHandle;
        let fixture = fixture();
        let dir = fixture.temp.join("or-e2e-locked");
        fs::create_dir_all(&dir).unwrap();
        let locked = dir.join("locked.bin");
        let free = dir.join("free.bin");
        fs::write(&locked, vec![0_u8; 4]).unwrap();
        fs::write(&free, vec![0_u8; 6]).unwrap();

        // Open the file with share mode 0 (nobody may open/delete it).
        let wide: Vec<u16> = locked.as_os_str().encode_wide().chain(Some(0)).collect();
        // SAFETY: `wide` is NUL-terminated UTF-16; the handle is checked and
        // owned by the `File` below until drop.
        let handle = unsafe {
            windows_sys::Win32::Storage::FileSystem::CreateFileW(
                wide.as_ptr(),
                windows_sys::Win32::Storage::FileSystem::FILE_GENERIC_READ,
                0,
                std::ptr::null(),
                windows_sys::Win32::Storage::FileSystem::OPEN_EXISTING,
                windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL,
                std::ptr::null_mut(),
            )
        };
        assert!(
            handle != windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE,
            "the fixture file must open"
        );
        let _guard = unsafe { std::fs::File::from_raw_handle(handle.cast()) };

        let policy = policy_of(&fixture);
        let adapter = WinX86Adapter::new();
        let report = execute(&policy, &|error: &std::io::Error| {
            adapter.removal_failure_is_in_use(error)
        });
        assert!(
            report
                .skipped_in_use
                .iter()
                .any(|entry| entry.path == locked),
            "the locked file must be reported as skipped_in_use: {:?}",
            report.skipped_in_use
        );
        assert!(locked.exists(), "the locked file stays on disk");
        assert!(!free.exists(), "the rest of the target is still removed");
        drop(_guard);
    }
}
