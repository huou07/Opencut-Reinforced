//! Shared garbage-clean contract for `or garbage clean`.
//!
//! The OS-specific knowledge — which folders OR writes on this host, where
//! its cache, temp, log and installer folders live, and how the filesystem
//! reports a file another process holds open — lives in the three OS adapters
//! (`or_os_adapter_deb_x86`, `or_os_adapter_mac_arm`, `or_os_adapter_winx86`).
//! Each adapter answers [`PlatformAdapter::garbage_policy`]; this module holds
//! the OS-neutral types and the one engine that plans, sizes and removes.
//!
//! The engine is deliberately strict:
//!
//! * only paths the adapter named in a [`GarbageTarget`] are ever removed;
//! * nothing inside a [`GarbagePolicy::protected`] root is ever removed, no
//!   matter what a target says;
//! * a symbolic link inside a target is never followed and never removed (a
//!   link that is not ours could point at a project);
//! * a file that cannot be removed because another process holds it is
//!   recorded as `skipped_in_use` and the rest of the target continues, instead
//!   of failing the whole command;
//! * `--dry-run` touches nothing and only walks sizes.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// File names OR creates inside the per-user temp directory (`$TMPDIR` on
/// macOS, `%TEMP%` on Windows, `/tmp` on Linux) plus the ones the test lanes
/// leave behind. A temp entry whose name does not start with one of these
/// prefixes is never touched — it belongs to the user or another program.
///
/// Mirrors `scripts/or-garbage-clean.py::OR_TMP_PREFIXES`, plus the newer
/// prefixes the product writes (`or-e2e-`, `or-acp-test-`, `or-harness-`,
/// `or-queue-staging-`, `or-ext-`, `or-sfx-`).
pub const OR_TEMP_PREFIXES: &[&str] = &[
    "or-ipc-",
    "or-ipc-container-",
    "or-muxer-probe",
    "or-web-assistant",
    "or-web-surface-sync-",
    "or-assist-sessions-",
    "or-portable-cli-",
    "or-ext-",
    "or-media-artifacts-",
    "or-media-probe-",
    "or-core-cache-",
    "or-core-storage-",
    "or-core-locked-",
    "or-core-session-",
    "or-workspace-",
    "or-workspace-scan-",
    "or-skills-",
    "or-web-pointer-test-",
    "or-web-patch-test-",
    "or-web-outside-export-",
    "or-test-tmp",
    "or-e2e-",
    "or-acp-test-",
    "or-harness-",
    "or-queue-staging-",
    "or-export-",
    "or-preview-",
    "or-probe-",
    "or-scene",
    "or-lut-",
    "or-ai-model-",
    "or-motion-",
    "or-preset-",
    "or-engine-stage-",
    "or-speech-host-",
    "or-whisper-",
    "or-gif-alpha-",
    "or-gif-convert-",
    "or-composition-",
    "or-bridge-",
    "or-companion-",
    "or-recovery-",
    "or-snapshot-sidecar-",
    "or-source-",
    "or-bench",
];

/// File suffixes a partial (in-progress) download may carry. Only files
/// whose name also starts with an OR prefix are considered.
pub const PARTIAL_SUFFIXES: &[&str] = &[".tmp", ".part"];

/// Whether `name` is an OR-owned temporary entry (prefix allowlist).
pub fn is_or_temp_name(name: &str) -> bool {
    OR_TEMP_PREFIXES
        .iter()
        .any(|prefix| name.starts_with(prefix))
}

/// Whether `name` is a partial download file OR left behind (`or-*.tmp|part`).
pub fn is_or_partial_name(name: &str) -> bool {
    is_or_temp_name(name) && PARTIAL_SUFFIXES.iter().any(|suffix| name.ends_with(suffix))
}

/// Whether `path`'s modification time is older than `max_age`.
///
/// An unreadable or absent timestamp answers `false`: an entry whose age
/// cannot be established is kept, not deleted.
pub fn is_older_than(path: &Path, max_age: std::time::Duration) -> bool {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return false;
    };
    let Ok(modified) = metadata.modified() else {
        return false;
    };
    modified
        .elapsed()
        .map(|age| age >= max_age)
        .unwrap_or(false)
}

/// How one garbage target is removed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GarbageRule {
    /// Remove the directory tree and the directory itself.
    Tree,
    /// Remove everything inside the directory, keeping the directory.
    Contents,
    /// Remove this single file.
    File,
}

/// One allowlisted garbage location the adapter resolved on this host.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GarbageTarget {
    /// Group the command reports the target under (`app-cache`, `temp`, …).
    pub category: &'static str,
    /// The concrete path to remove (or whose contents to remove).
    pub path: PathBuf,
    pub rule: GarbageRule,
}

/// The adapter's garbage-clean answer for this host.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct GarbagePolicy {
    /// Every allowlisted location that currently exists.
    pub targets: Vec<GarbageTarget>,
    /// Roots that must never be touched (canonical app data, projects, backups).
    pub protected: Vec<PathBuf>,
    /// The per-host temp directory OR uses for staging (reported, never blindly
    /// removed — the adapter only lists loose OR-owned children as targets).
    pub temp_root: Option<PathBuf>,
}

/// One file (or directory entry) that could not be removed because another
/// process holds it open.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SkippedInUse {
    pub category: &'static str,
    pub path: PathBuf,
    pub bytes: u64,
}

/// One category's measured work.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CategoryReport {
    pub category: &'static str,
    pub files: u64,
    pub bytes: u64,
    pub paths: Vec<PathBuf>,
}

/// The full result of one plan/run.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct GarbageReport {
    pub dry_run: bool,
    /// Category groups in first-seen order.
    pub categories: Vec<CategoryReport>,
    /// Files left in place because another process held them.
    pub skipped_in_use: Vec<SkippedInUse>,
    /// Bytes a dry-run would free, or bytes actually freed.
    pub total_bytes: u64,
    /// Files counted in [`Self::total_bytes`] (planned or removed).
    pub total_files: u64,
    /// Errors that were not "in use" (a path guarded by protection, I/O refusal).
    pub errors: Vec<String>,
}

/// Whether a path names a user project (`.orproj`) and must never be removed.
pub fn is_project_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("orproj"))
}

/// Whether `path` is, or contains anywhere, a user project (`.orproj` file).
///
/// A staging/temp directory holding a project is not garbage: the `.orproj`
/// inside is never ours to remove, and deleting the rest around it would
/// leave a broken project behind. The target is left alone entirely.
pub fn contains_project_file(path: &Path) -> bool {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return false;
    };
    if metadata.file_type().is_symlink() {
        return false;
    }
    if metadata.is_file() {
        return is_project_file(path);
    }
    if !metadata.is_dir() {
        return false;
    }
    let mut stack = vec![path.to_path_buf()];
    while let Some(directory) = stack.pop() {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                stack.push(entry.path());
            } else if file_type.is_file() && is_project_file(&entry.path()) {
                return true;
            }
        }
    }
    false
}

/// Why a path refused the walk: it is a symlink.
fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|metadata| metadata.file_type().is_symlink())
        .unwrap_or(false)
}

/// Whether `path` equals or sits inside `root`, after resolving only the
/// existing prefix (the path itself need not exist).
pub fn path_within(path: &Path, root: &Path) -> bool {
    let path = normalize_for_compare(path);
    let root = normalize_for_compare(root);
    path == root || path.starts_with(&root)
}

/// A lexical normalisation: absolute when possible, `.` dropped, `..` folded
/// where the parent is known. Never touches the filesystem beyond symlink
/// resolution of the path itself.
fn normalize_for_compare(path: &Path) -> PathBuf {
    if let Ok(canonical) = fs::canonicalize(path) {
        return canonical;
    }
    // The path may not exist yet (a target that is already clean). Fall back
    // to resolving the deepest existing ancestor and re-attaching the tail.
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut cursor = path;
    loop {
        if let Some(name) = cursor.file_name() {
            tail.push(name.to_os_string());
        }
        match cursor.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => cursor = parent,
            _ => break,
        }
    }
    let mut resolved = fs::canonicalize(cursor).unwrap_or_else(|_| cursor.to_path_buf());
    for component in tail.into_iter().rev() {
        resolved.push(component);
    }
    resolved
}

/// Whether `path` is inside a protected root (or is one).
pub fn is_protected(path: &Path, protected: &[PathBuf]) -> bool {
    protected.iter().any(|root| path_within(path, root))
}

/// Bytes and file count of a path without following symlinks.
pub fn measure(path: &Path) -> (u64, u64) {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return (0, 0);
    };
    if metadata.file_type().is_symlink() {
        return (0, 0);
    }
    if metadata.is_file() {
        return (metadata.len(), 1);
    }
    if !metadata.is_dir() {
        return (0, 0);
    }
    let mut bytes = 0;
    let mut files = 0;
    let mut stack = vec![path.to_path_buf()];
    while let Some(directory) = stack.pop() {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                stack.push(entry.path());
            } else if file_type.is_file() {
                if is_project_file(&entry.path()) {
                    continue;
                }
                bytes += entry.metadata().map(|metadata| metadata.len()).unwrap_or(0);
                files += 1;
            }
        }
    }
    (bytes, files)
}

/// Removes one target, recording held files as skipped instead of failing.
///
/// Returns `(bytes_freed, files_removed, skipped, errors)`. A symlink anywhere
/// under a target is left alone (it is not ours to delete). A file inside a
/// protected root is refused and named in `errors`.
fn remove_target(
    target: &GarbageTarget,
    protected: &[PathBuf],
    error_is_in_use: &dyn Fn(&io::Error) -> bool,
) -> (u64, u64, Vec<(PathBuf, u64)>, Vec<String>) {
    let mut bytes = 0_u64;
    let mut files = 0_u64;
    let mut skipped: Vec<(PathBuf, u64)> = Vec::new();
    let mut errors: Vec<String> = Vec::new();

    if is_protected(&target.path, protected) || is_project_file(&target.path) {
        errors.push(format!(
            "refused a protected path: {}",
            target.path.display()
        ));
        return (0, 0, skipped, errors);
    }
    if is_symlink(&target.path) || contains_project_file(&target.path) {
        return (0, 0, skipped, errors);
    }

    // The paths to consider for removal: the target itself (Tree/File) or each
    // direct child (Contents).
    let roots: Vec<PathBuf> = match target.rule {
        GarbageRule::Tree | GarbageRule::File => vec![target.path.clone()],
        GarbageRule::Contents => {
            let mut children = Vec::new();
            match fs::read_dir(&target.path) {
                Ok(entries) => {
                    for entry in entries.flatten() {
                        children.push(entry.path());
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => errors.push(format!("{}: {error}", target.path.display())),
            }
            children
        }
    };

    for root in roots {
        if is_protected(&root, protected) || is_project_file(&root) {
            errors.push(format!("refused a protected path: {}", root.display()));
            continue;
        }
        let Ok(metadata) = fs::symlink_metadata(&root) else {
            continue;
        };
        if metadata.file_type().is_symlink() {
            continue;
        }
        if metadata.is_file() {
            let size = metadata.len();
            match fs::remove_file(&root) {
                Ok(()) => {
                    bytes += size;
                    files += 1;
                }
                Err(error) if error_is_in_use(&error) => skipped.push((root.clone(), size)),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => errors.push(format!("{}: {error}", root.display())),
            }
            continue;
        }
        if !metadata.is_dir() {
            continue;
        }
        // Walk bottom-up so a directory is removed only after its entries.
        let mut directories: Vec<PathBuf> = Vec::new();
        let mut stack: Vec<PathBuf> = vec![root.clone()];
        while let Some(directory) = stack.pop() {
            directories.push(directory.clone());
            let Ok(entries) = fs::read_dir(&directory) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(file_type) = entry.file_type() else {
                    continue;
                };
                if file_type.is_symlink() {
                    continue;
                }
                if file_type.is_dir() {
                    stack.push(path);
                } else if file_type.is_file() {
                    if is_project_file(&path) {
                        continue;
                    }
                    let size = entry.metadata().map(|metadata| metadata.len()).unwrap_or(0);
                    match fs::remove_file(&path) {
                        Ok(()) => {
                            bytes += size;
                            files += 1;
                        }
                        Err(error) if error_is_in_use(&error) => skipped.push((path.clone(), size)),
                        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                        Err(error) => errors.push(format!("{}: {error}", path.display())),
                    }
                }
            }
        }
        // Remove the (now empty) directories bottom-up. A directory that still
        // holds a skipped file is left in place.
        directories.sort_by_key(|path| std::cmp::Reverse(path.components().count()));
        for directory in directories {
            if directory == target.path && target.rule != GarbageRule::Tree {
                // A `Contents` target keeps the directory itself.
                continue;
            }
            if is_protected(&directory, protected) {
                errors.push(format!("refused a protected path: {}", directory.display()));
                continue;
            }
            match fs::remove_dir(&directory) {
                Ok(()) => {}
                Err(error)
                    if error.kind() == io::ErrorKind::DirectoryNotEmpty
                        || error_is_in_use(&error) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => {
                    // Windows reports a directory that still contains a held
                    // file as a sharing violation (already covered above); any
                    // other refusal is recorded.
                    errors.push(format!("{}: {error}", directory.display()));
                }
            }
        }
    }
    (bytes, files, skipped, errors)
}

/// Builds the report without deleting anything.
pub fn plan(policy: &GarbagePolicy) -> GarbageReport {
    let mut report = GarbageReport {
        dry_run: true,
        ..GarbageReport::default()
    };
    for target in &policy.targets {
        if is_protected(&target.path, &policy.protected) || is_project_file(&target.path) {
            report.errors.push(format!(
                "refused a protected path: {}",
                target.path.display()
            ));
            continue;
        }
        if is_symlink(&target.path) || contains_project_file(&target.path) {
            continue;
        }
        let (bytes, files) = match target.rule {
            GarbageRule::Tree | GarbageRule::File => measure(&target.path),
            GarbageRule::Contents => {
                let mut bytes = 0;
                let mut files = 0;
                if let Ok(entries) = fs::read_dir(&target.path) {
                    for entry in entries.flatten() {
                        let (child_bytes, child_files) = measure(&entry.path());
                        bytes += child_bytes;
                        files += child_files;
                    }
                }
                (bytes, files)
            }
        };
        if !target.path.exists() {
            continue;
        }
        if files == 0 && bytes == 0 {
            // An empty directory (or a directory of empty directories) is
            // still garbage worth removing and reporting: it exists, so it
            // stays in the plan with zero bytes. A `Contents` target with no
            // children has nothing to remove and is left out.
            let has_entry = match target.rule {
                GarbageRule::Contents => fs::read_dir(&target.path)
                    .map(|mut entries| entries.next().is_some())
                    .unwrap_or(false),
                GarbageRule::Tree | GarbageRule::File => true,
            };
            if !has_entry {
                continue;
            }
        }
        add_category(&mut report, target.category, &target.path, files, bytes);
    }
    recompute_totals(&mut report);
    report
}

/// Runs the removal and reports what was freed and what was held.
pub fn execute(
    policy: &GarbagePolicy,
    error_is_in_use: &dyn Fn(&io::Error) -> bool,
) -> GarbageReport {
    let mut report = GarbageReport::default();
    for target in &policy.targets {
        let (bytes, files, skipped, errors) =
            remove_target(target, &policy.protected, error_is_in_use);
        report.errors.extend(errors);
        for (path, size) in skipped {
            report.skipped_in_use.push(SkippedInUse {
                category: target.category,
                path,
                bytes: size,
            });
        }
        if files > 0 || bytes > 0 {
            add_category(&mut report, target.category, &target.path, files, bytes);
        }
    }
    recompute_totals(&mut report);
    report
}

fn add_category(
    report: &mut GarbageReport,
    category: &'static str,
    path: &Path,
    files: u64,
    bytes: u64,
) {
    if let Some(existing) = report
        .categories
        .iter_mut()
        .find(|entry| entry.category == category)
    {
        existing.files += files;
        existing.bytes += bytes;
        existing.paths.push(path.to_path_buf());
        return;
    }
    report.categories.push(CategoryReport {
        category,
        files,
        bytes,
        paths: vec![path.to_path_buf()],
    });
}

fn recompute_totals(report: &mut GarbageReport) {
    report.total_bytes = report.categories.iter().map(|entry| entry.bytes).sum();
    report.total_files = report.categories.iter().map(|entry| entry.files).sum();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn scratch(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("or-platform-garbage-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn a_directory_holding_a_project_file_is_not_garbage_at_all() {
        let root = scratch("project");
        let dir = root.join("staging");
        fs::create_dir_all(dir.join("nested")).unwrap();
        fs::write(dir.join("nested").join("clip.bin"), b"clip").unwrap();
        fs::write(dir.join("my project (đặc biệt).orproj"), b"{}").unwrap();
        assert!(contains_project_file(&dir));
        assert!(contains_project_file(
            &dir.join("my project (đặc biệt).orproj")
        ));
        let policy = GarbagePolicy {
            targets: vec![GarbageTarget {
                category: "temp",
                path: dir.clone(),
                rule: GarbageRule::Tree,
            }],
            protected: Vec::new(),
            temp_root: None,
        };
        let planned = plan(&policy);
        assert!(planned.categories.is_empty(), "{:?}", planned.categories);
        let report = execute(&policy, &|_: &io::Error| false);
        assert!(report.errors.is_empty());
        assert!(dir.join("nested").join("clip.bin").is_file());
        assert!(dir.join("my project (đặc biệt).orproj").is_file());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn plan_measures_a_tree_and_never_removes() {
        let root = scratch("plan");
        let cache = root.join("cache");
        fs::create_dir_all(cache.join("sub")).unwrap();
        fs::write(cache.join("a.bin"), vec![0_u8; 10]).unwrap();
        fs::write(cache.join("sub").join("b.bin"), vec![0_u8; 20]).unwrap();
        let policy = GarbagePolicy {
            targets: vec![GarbageTarget {
                category: "app-cache",
                path: cache.clone(),
                rule: GarbageRule::Contents,
            }],
            protected: Vec::new(),
            temp_root: None,
        };
        let report = plan(&policy);
        assert_eq!(report.total_bytes, 30);
        assert_eq!(report.total_files, 2);
        assert!(cache.join("a.bin").is_file(), "plan must not delete");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_protected_root_refuses_targets_and_children() {
        let root = scratch("protected");
        let data = root.join("data");
        fs::create_dir_all(data.join("Models")).unwrap();
        fs::write(data.join("Models").join("m.onnx"), b"model").unwrap();
        let policy = GarbagePolicy {
            targets: vec![
                GarbageTarget {
                    category: "app-cache",
                    path: data.clone(),
                    rule: GarbageRule::Tree,
                },
                GarbageTarget {
                    category: "app-cache",
                    path: data.join("Models"),
                    rule: GarbageRule::Tree,
                },
            ],
            protected: vec![data.clone()],
            temp_root: None,
        };
        let report = execute(&policy, &|_: &io::Error| false);
        assert!(report.errors.iter().any(|line| line.contains("protected")));
        assert!(data.join("Models").join("m.onnx").is_file());
        assert_eq!(report.total_bytes, 0);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn execute_removes_a_tree_but_keeps_contents_target_directory() {
        let root = scratch("execute");
        let tree = root.join("tree");
        fs::create_dir_all(tree.join("nested")).unwrap();
        fs::write(tree.join("nested").join("x"), vec![1_u8; 5]).unwrap();
        let contents = root.join("contents");
        fs::create_dir_all(contents.join("inner")).unwrap();
        fs::write(contents.join("inner").join("y"), vec![2_u8; 7]).unwrap();
        let policy = GarbagePolicy {
            targets: vec![
                GarbageTarget {
                    category: "temp",
                    path: tree.clone(),
                    rule: GarbageRule::Tree,
                },
                GarbageTarget {
                    category: "app-cache",
                    path: contents.clone(),
                    rule: GarbageRule::Contents,
                },
            ],
            protected: Vec::new(),
            temp_root: None,
        };
        let report = execute(&policy, &|_: &io::Error| false);
        assert!(!tree.exists(), "Tree removes the directory itself");
        assert!(contents.is_dir() && !contents.join("inner").exists());
        assert_eq!(report.total_bytes, 12);
        assert_eq!(report.total_files, 2);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_held_file_is_skipped_and_the_rest_is_removed() {
        let root = scratch("in-use");
        let dir = root.join("cache");
        let held_dir = dir.join("held-dir");
        fs::create_dir_all(&held_dir).unwrap();
        let held = held_dir.join("held.bin");
        let free = dir.join("free.bin");
        fs::write(&held, vec![0_u8; 4]).unwrap();
        fs::write(&free, vec![0_u8; 6]).unwrap();
        // On POSIX a directory with no write bit refuses unlinking its child
        // with EACCES. A real OS adapter maps its own "held open" code
        // (Windows 5/32/33, POSIX EBUSY) to `true`; the test maps EACCES too so
        // the engine's skip path runs on every host.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // Root ignores permission bits; nothing we can do about that.
            unsafe extern "C" {
                fn geteuid() -> u32;
            }
            // SAFETY: `geteuid` takes no arguments and reads the calling
            // thread's effective uid; no pointer or lifetime contract.
            let is_root = unsafe { geteuid() == 0 };
            if is_root {
                let _ = fs::remove_dir_all(&root);
                return;
            }
            fs::set_permissions(&held_dir, fs::Permissions::from_mode(0o500)).unwrap();
            let policy = GarbagePolicy {
                targets: vec![GarbageTarget {
                    category: "app-cache",
                    path: dir.clone(),
                    rule: GarbageRule::Contents,
                }],
                protected: Vec::new(),
                temp_root: None,
            };
            let report = execute(&policy, &|error: &io::Error| {
                error.kind() == io::ErrorKind::PermissionDenied
            });
            fs::set_permissions(&held_dir, fs::Permissions::from_mode(0o700)).unwrap();
            assert!(
                report.skipped_in_use.iter().any(|entry| entry.path == held),
                "the refused file is recorded as skipped: {:?}",
                report.skipped_in_use
            );
            assert!(
                report
                    .categories
                    .iter()
                    .any(|entry| entry.category == "app-cache")
                    && report.total_bytes >= 6,
                "the other file was removed: {:?}",
                report.categories
            );
            assert!(!free.exists());
        }
        #[cfg(not(unix))]
        {
            let _ = (held, free, held_dir, dir);
        }
        let _ = fs::remove_dir_all(&root);
    }
}
