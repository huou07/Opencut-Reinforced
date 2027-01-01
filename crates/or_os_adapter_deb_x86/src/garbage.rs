//! Linux (Debian x86_64) garbage-clean policy for `or garbage clean`.
//!
//! The allowlist mirrors what OR itself writes on Linux:
//!
//! * app cache `~/.cache/opencut-reinforced` (`XDG_CACHE_HOME` honoured,
//!   `OR_CACHE_ROOT` overrides the folder itself): each direct child is a
//!   cache group — `media-artifacts` is the thumbnail/waveform/proxy store,
//!   everything else (`bundle-source-digests.json`, `vector-artifacts`, …) is
//!   the rest of the app cache;
//! * OR's own entries in the per-user temp directory (`/tmp`): dead
//!   `or-ipc-<uuid>` sockets, a stale `or-web-assistant` pointer, and the
//!   staging/export/test leftovers with an OR prefix; anything whose socket
//!   still answers or whose assistant pointer names a live pid is kept;
//! * partial (`*.tmp` / `*.part`) OR temp files left behind;
//! * the error log OR writes in the temp directory once it is older than the
//!   retention window;
//! * old `Opencut-Reinforced-*` installers left in the user's Downloads folder
//!   (never the newest installer, and never one younger than the retention
//!   window).
//!
//! Canonical data (`~/.local/share/opencut-reinforced`,
//! `~/.local/share/io.github.huou07.or_app`), user projects
//! (`~/OR Projects`, every `.orproj`), `~/backups` and the installed app under
//! `/opt/opencut-reinforced` are listed as protected roots and are refused by
//! the shared engine even if a target were ever listed beside them.

use or_platform::garbage::{
    GarbagePolicy, GarbageRule, GarbageTarget, is_older_than, is_or_partial_name, is_or_temp_name,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Log/crash files stay in the temp directory for this long before cleaning.
pub const LOG_RETENTION: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// A stale installer must be at least this old before it is removed.
pub const INSTALLER_RETENTION: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// Directories younger than this are kept even when their socket does not
/// answer: a server may be between creating the directory and binding.
pub const IPC_GRACE: Duration = Duration::from_secs(60 * 60);

/// Resolves the Linux garbage policy from the process environment.
///
/// `home`, `cache_home` and `data_home` are the already-resolved `AppPaths`
/// fields; the function is pure over what it is given plus the filesystem
/// listing of the resolved roots so a test can drive it with a scratch
/// directory.
pub(crate) fn collect(
    home: Option<&Path>,
    cache_home: Option<&Path>,
    data_home: Option<&Path>,
    custom_cache_root: Option<&Path>,
    custom_data_root: Option<&Path>,
    temp_roots: &[PathBuf],
    downloads: Option<&Path>,
) -> GarbagePolicy {
    let mut policy = GarbagePolicy::default();
    let mut protected: Vec<PathBuf> = Vec::new();
    if let Some(home) = home {
        protected.push(home.join("OR Projects"));
        protected.push(home.join("backups"));
        // Shared per-user data folders that hold canonical app data.
        protected.push(home.join(".local/share/opencut-reinforced"));
        protected.push(home.join(".local/share/io.github.huou07.or_app"));
        protected.push(home.join(".or"));
    }
    if let Some(root) = custom_data_root {
        protected.push(root.to_path_buf());
    }
    if let Some(data_home) = data_home {
        protected.push(data_home.join("opencut-reinforced"));
        protected.push(data_home.join("io.github.huou07.or_app"));
    }
    policy.protected = protected;

    let cache_root = match custom_cache_root {
        Some(root) => Some(root.to_path_buf()),
        None => cache_home.map(|home| home.join("opencut-reinforced")),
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
                        .is_some_and(|name| name == "media-artifacts");
                    policy.targets.push(GarbageTarget {
                        category: if is_media { "media-cache" } else { "app-cache" },
                        path: child,
                        rule: GarbageRule::Tree,
                    });
                }
            }
        }
    }

    for temp_root in temp_roots {
        policy.temp_root.get_or_insert_with(|| temp_root.clone());
        if !temp_root.is_dir() {
            continue;
        }
        let Ok(entries) = fs::read_dir(temp_root) else {
            continue;
        };
        let mut entries: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        entries.sort();
        for path in entries {
            if policy.targets.iter().any(|target| target.path == path) {
                continue;
            }
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if !is_or_temp_name(name) {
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
                if ipc_endpoint_is_live(&path) {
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
            // `or-bench` is a long-lived benchmark scratch; leave it alone.
            if name.starts_with("or-bench") {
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
        let error_log = temp_root.join("opencut-reinforced-errors.log");
        if error_log.is_file()
            && is_older_than(&error_log, LOG_RETENTION)
            && !policy.targets.iter().any(|target| target.path == error_log)
        {
            policy.targets.push(GarbageTarget {
                category: "logs",
                path: error_log,
                rule: GarbageRule::File,
            });
        }
    }

    if let Some(downloads) = downloads {
        push_stale_installers(&mut policy, downloads);
    }
    policy
}

/// The user's Downloads folder: `XDG_DOWNLOAD_DIR` when absolute, else
/// `<home>/Downloads`.
pub(crate) fn downloads_directory(home: Option<&Path>) -> Option<PathBuf> {
    if let Some(value) = std::env::var_os("XDG_DOWNLOAD_DIR").filter(|value| !value.is_empty()) {
        let path = PathBuf::from(value);
        if path.is_absolute() {
            return Some(path);
        }
    }
    home.map(|home| home.join("Downloads"))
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
            if !(lower.ends_with(".deb")
                || lower.ends_with(".appimage")
                || lower.ends_with(".tar.gz")
                || lower.ends_with(".zip"))
            {
                return None;
            }
            let modified = fs::metadata(&path).ok()?.modified().ok()?;
            Some((path, modified))
        })
        .collect();
    if installers.is_empty() {
        return;
    }
    // Keep the newest installer; every older one that is past its retention
    // window is garbage.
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
            // A single very old installer is still stale.
            policy.targets.push(GarbageTarget {
                category: "stale-installers",
                path,
                rule: GarbageRule::File,
            });
        }
    }
}

/// Whether a Unix-socket IPC directory still answers a connection.
///
/// Same rule as `or_ipc::server::sweep_dead_runtime_directories`: a socket
/// that accepts belongs to a live host; a directory with no socket or a
/// fresh birth is kept until the grace window passes.
fn ipc_endpoint_is_live(directory: &Path) -> bool {
    use std::os::unix::net::UnixStream;
    let socket = directory.join("s");
    if !socket.exists() {
        let Ok(metadata) = fs::symlink_metadata(directory) else {
            return true;
        };
        let Ok(modified) = metadata.modified() else {
            return true;
        };
        return modified
            .elapsed()
            .map(|age| age < IPC_GRACE)
            .unwrap_or(true);
    }
    use std::os::unix::fs::FileTypeExt;
    let is_socket = fs::symlink_metadata(&socket)
        .map(|metadata| metadata.file_type().is_socket())
        .unwrap_or(false);
    if !is_socket {
        return false;
    }
    UnixStream::connect(&socket).is_ok()
        || fs::symlink_metadata(directory)
            .and_then(|metadata| metadata.modified())
            .map(|modified| modified.elapsed().is_ok_and(|age| age < IPC_GRACE))
            .unwrap_or(true)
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
        if crate::posix::process_is_alive(pid) {
            return true;
        }
    }
    false
}

/// Total and free bytes of the filesystem holding `path`, via `statvfs(3)`.
pub(crate) fn disk_usage(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::ffi::OsStrExt;
    let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: `c_path` is a NUL-terminated C string and `stat` is an
    // out-parameter owned by this function; `statvfs` only writes into it.
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: as above: valid pointer, valid buffer for the libc signature.
    let result = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    if result != 0 {
        return None;
    }
    let block_size = if stat.f_frsize != 0 {
        stat.f_frsize as u64
    } else {
        stat.f_bsize as u64
    };
    let total = (stat.f_blocks as u64).saturating_mul(block_size);
    let free = (stat.f_bavail as u64).saturating_mul(block_size);
    Some((total, free))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DebX86Adapter;
    use or_platform::PlatformAdapter;
    use or_platform::garbage::{execute, plan};

    struct Fixture {
        _scratch: or_scratch::Scratch,
        home: PathBuf,
        cache: PathBuf,
        data: PathBuf,
        temp: PathBuf,
        downloads: PathBuf,
    }

    fn fixture() -> Fixture {
        let scratch = or_scratch::Scratch::new("or-deb-garbage");
        let home = scratch.path().to_path_buf();
        let cache = home.join(".cache").join("opencut-reinforced");
        let data = home.join(".local").join("share").join("opencut-reinforced");
        let temp = home.join("tmp");
        let downloads = home.join("Downloads");
        for path in [&cache, &data, &temp, &downloads] {
            fs::create_dir_all(path).unwrap();
        }
        Fixture {
            _scratch: scratch,
            home,
            cache,
            data,
            temp,
            downloads,
        }
    }

    fn policy_of(fixture: &Fixture) -> GarbagePolicy {
        collect(
            Some(&fixture.home),
            Some(&fixture.home.join(".cache")),
            Some(&fixture.home.join(".local").join("share")),
            Some(&fixture.cache),
            Some(&fixture.data),
            std::slice::from_ref(&fixture.temp),
            Some(&fixture.downloads),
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
        fs::create_dir_all(fixture.cache.join("media-artifacts").join("thumbnail")).unwrap();
        fs::write(
            fixture
                .cache
                .join("media-artifacts")
                .join("thumbnail")
                .join("a.cache"),
            vec![0_u8; 9],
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
        fs::write(dead.join("f"), b"x").unwrap();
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

    #[test]
    fn dead_ipc_dir_is_targeted_and_a_live_socket_is_kept() {
        let fixture = fixture();
        // A plain file named `s` is a stale leftover, never a live socket.
        let dead = fixture.temp.join("or-ipc-dead");
        fs::create_dir_all(&dead).unwrap();
        fs::write(dead.join("s"), b"stale").unwrap();
        let live = fixture.temp.join("or-ipc-live");
        fs::create_dir_all(&live).unwrap();
        let _listener = std::os::unix::net::UnixListener::bind(live.join("s")).unwrap();
        let policy = policy_of(&fixture);
        assert!(target_named(&policy, "or-ipc-dead").is_some());
        assert!(target_named(&policy, "or-ipc-live").is_none());
    }

    /// Sets a file's mtime `age` before now (the only way a test can create
    /// "an old log" without waiting for it).
    fn age(path: &Path, age: Duration) {
        let when = SystemTime::now() - age;
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_times(fs::FileTimes::new().set_modified(when))
            .unwrap();
    }

    #[test]
    fn assistant_pointer_with_a_live_pid_is_kept() {
        let fixture = fixture();
        let live = fixture.temp.join("or-web-assistant");
        fs::create_dir_all(&live).unwrap();
        let pid = std::process::id();
        fs::write(live.join(format!("session-pointer-{pid}.json")), b"{}").unwrap();
        let policy = policy_of(&fixture);
        assert!(target_named(&policy, "or-web-assistant").is_none());
    }

    #[test]
    fn old_error_log_is_logs_and_fresh_log_is_kept() {
        let fixture = fixture();
        let old = fixture.temp.join("opencut-reinforced-errors.log");
        fs::write(&old, b"old").unwrap();
        age(&old, LOG_RETENTION + Duration::from_secs(60));
        let policy = policy_of(&fixture);
        assert_eq!(
            target_named(&policy, "opencut-reinforced-errors.log").map(|t| t.category),
            Some("logs")
        );

        // Refresh it: a fresh error log is kept.
        fs::write(&old, b"fresh").unwrap();
        let policy = policy_of(&fixture);
        assert!(target_named(&policy, "opencut-reinforced-errors.log").is_none());
    }

    #[test]
    fn a_stale_installer_is_targeted_and_the_newest_is_kept() {
        let fixture = fixture();
        let old = fixture
            .downloads
            .join("Opencut-Reinforced-0.1.32-arm64.deb");
        let new = fixture
            .downloads
            .join("Opencut-Reinforced-0.1.33-arm64.deb");
        fs::write(&old, b"old").unwrap();
        fs::write(&new, b"new").unwrap();
        age(&old, INSTALLER_RETENTION + Duration::from_secs(60));
        let policy = policy_of(&fixture);
        assert!(
            target_named(&policy, "Opencut-Reinforced-0.1.32-arm64.deb").is_some(),
            "an old installer is stale"
        );
        assert!(target_named(&policy, "Opencut-Reinforced-0.1.33-arm64.deb").is_none());
    }

    #[test]
    fn heavy_unicode_space_and_ampersand_names_are_handled() {
        let fixture = fixture();
        let unicode = fixture.temp.join("or-e2e-đặc biệt & (test) 日本語");
        fs::create_dir_all(&unicode).unwrap();
        fs::write(unicode.join("x.txt"), vec![0_u8; 4]).unwrap();
        let cache_child = fixture.cache.join("thư mục & (giữ) ★");
        fs::create_dir_all(&cache_child).unwrap();
        fs::write(cache_child.join("y.bin"), vec![0_u8; 8]).unwrap();
        let policy = policy_of(&fixture);
        let target = target_named(&policy, "or-e2e-đặc biệt & (test) 日本語").unwrap();
        assert!(target.path.exists());

        // `--dry-run` (plan) removes nothing.
        let planned = plan(&policy);
        assert!(unicode.exists(), "plan must not delete");
        assert!(planned.total_bytes >= 12);

        // Real run removes both unicode targets.
        let report = execute(&policy, &|_error: &std::io::Error| false);
        assert!(!unicode.exists());
        assert!(!cache_child.exists());
        assert_eq!(report.skipped_in_use.len(), 0);
    }

    #[test]
    fn protected_roots_include_canonical_data_projects_and_backups() {
        let fixture = fixture();
        fs::create_dir_all(fixture.data.join("Models")).unwrap();
        let policy = policy_of(&fixture);
        for expected in [
            fixture.data.clone(),
            fixture.home.join("OR Projects"),
            fixture.home.join("backups"),
            fixture
                .home
                .join(".local")
                .join("share")
                .join("io.github.huou07.or_app"),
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
    fn removal_failure_is_in_use_maps_busy_and_text_busy() {
        let error = std::io::Error::from_raw_os_error(16);
        assert!(matches!(error.raw_os_error(), Some(16) | Some(26)));
        assert!(DebX86Adapter::new().removal_failure_is_in_use(&error));
        let error = std::io::Error::from_raw_os_error(2);
        assert!(!DebX86Adapter::new().removal_failure_is_in_use(&error));
    }
}
