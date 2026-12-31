//! One-time, copy-only, two-source migration from the legacy Windows data
//! folders to the single `%LOCALAPPDATA%\io.github.huou07.orApp` root.
//!
//! Older Windows builds (0.1.29) wrote two roots:
//!
//! 1. `%LOCALAPPDATA%\Opencut Reinforced` — `Models`, `tts`, `speech-runtime`
//!    (the Rust core's data; the 574 MB Whisper model and the speech runtime
//!    live here). `Cache/` is left behind: it is regenerated.
//! 2. `%APPDATA%\io.github.huou07\Opencut Reinforced` — `agent-workspace`,
//!    `assistant`, `motion-library`, `editor-settings.json`,
//!    `recent-projects.v1.json`, `tabs.json`, `welcome.json` (UI state).
//!
//! Both are merged recursively into the one root. The canonical file always
//! wins (a file already in the canonical tree is never overwritten), a
//! directory that already exists in the canonical tree is descended into so
//! missing files below it are still copied, host metadata (`Thumbs.db`,
//! `desktop.ini`, `.DS_Store`, `._*`) and symlinks/junctions are never followed
//! out of a legacy tree, and the legacy trees are **never deleted or moved**.
//! Each file is copied to a temporary sibling first and published with the
//! adapter's atomic `MoveFileExW` replace, so a model copied halfway (lock or
//! disk full) never leaves a truncated `.model` at the destination; the temp
//! file is removed and the marker is not written, and the next launch retries.
//! Free disk space is checked before a copy (a rough estimate from the source
//! tree size).
//! A marker `.or-windows-data-migration.v1` makes the migration a no-op after
//! it succeeded once. `OR_DATA_ROOT` (an isolated run) skips it entirely.

use crate::paths::{CACHE_FOLDER_NAME, legacy_local_root, legacy_roaming_root};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The marker file written beside the migrated entries.
pub const MIGRATION_MARKER: &str = ".or-windows-data-migration.v1";
/// Entries copied from `%LOCALAPPDATA%\Opencut Reinforced` (`Cache/` excluded).
pub const MIGRATED_ENTRIES_LOCAL: &[&str] = &["Models", "tts", "speech-runtime"];
/// Entries copied from `%APPDATA%\io.github.huou07\Opencut Reinforced`.
pub const MIGRATED_ENTRIES_ROAMING: &[&str] = &[
    "agent-workspace",
    "assistant",
    "motion-library",
    "editor-settings.json",
    "recent-projects.v1.json",
    "tabs.json",
    "tabs.name.json",
    "tabs.names.json",
    "welcome.json",
];

/// What the migration did.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MigrationReport {
    /// `true` when the marker already existed and the migration was skipped.
    pub already_migrated: bool,
    /// Files copied from the legacy folders into the canonical one.
    pub copied_files: usize,
    /// Entries skipped because the canonical destination already existed.
    pub skipped_existing: usize,
    /// Non-fatal problems collected per entry (the marker is not written then).
    pub errors: Vec<String>,
}

impl MigrationReport {
    pub fn is_complete(&self) -> bool {
        self.errors.is_empty()
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct CopyCounts {
    copied: usize,
    skipped: usize,
}

/// Migrates the two legacy sources into `canonical` once, merging recursively
/// and letting canonical files win.
///
/// Both arguments are explicit so a test can point them at a scratch folder;
/// [`migrate_legacy_data_root_in`] wires them to the live environment.
pub fn migrate_data_root(
    legacy_local: &Path,
    legacy_roaming: &Path,
    canonical: &Path,
) -> io::Result<MigrationReport> {
    let mut report = MigrationReport::default();
    let marker = canonical.join(MIGRATION_MARKER);
    if marker.is_file() {
        report.already_migrated = true;
        return Ok(report);
    }
    if !legacy_local.is_dir() && !legacy_roaming.is_dir() {
        return Ok(report);
    }
    // Estimate the source size and refuse a copy when the destination volume
    // has no room for it + a safety margin (a truncated model would be worse
    // than a clean retry on the next launch).
    let source_bytes = directory_bytes(legacy_local, MIGRATED_ENTRIES_LOCAL)
        .saturating_add(directory_bytes(legacy_roaming, MIGRATED_ENTRIES_ROAMING));
    if let Some(free) = crate::win32::available_space(canonical_or_parent(canonical)) {
        let needed = source_bytes.saturating_add(64 * 1024 * 1024);
        if free < needed {
            report.errors.push(format!(
                "not enough free space for the legacy data copy: {free} bytes free, about {needed} needed"
            ));
            return Ok(report);
        }
    }
    fs::create_dir_all(canonical)?;
    copy_sources(legacy_local, MIGRATED_ENTRIES_LOCAL, canonical, &mut report);
    copy_sources(
        legacy_roaming,
        MIGRATED_ENTRIES_ROAMING,
        canonical,
        &mut report,
    );
    if report.errors.is_empty() {
        let marker_text = format!(
            "{{\"version\":1,\"sources\":[{:?},{:?}],\"entries_local\":{:?},\"entries_roaming\":{:?}}}\n",
            legacy_local.display().to_string(),
            legacy_roaming.display().to_string(),
            MIGRATED_ENTRIES_LOCAL,
            MIGRATED_ENTRIES_ROAMING,
        );
        fs::write(&marker, marker_text)?;
    }
    Ok(report)
}

fn canonical_or_parent(canonical: &Path) -> &Path {
    if canonical.exists() {
        canonical
    } else {
        canonical.parent().unwrap_or(canonical)
    }
}

fn copy_sources(
    source_root: &Path,
    entries: &[&str],
    canonical: &Path,
    report: &mut MigrationReport,
) {
    if !source_root.is_dir() {
        return;
    }
    for entry in entries {
        let source = source_root.join(entry);
        if !source.exists() {
            continue;
        }
        let destination = canonical.join(entry);
        match copy_entry(&source, &destination, canonical) {
            Ok(counts) => {
                report.copied_files += counts.copied;
                report.skipped_existing += counts.skipped;
            }
            Err(error) => report.errors.push(format!("{}: {error}", source.display())),
        }
    }
}

fn directory_bytes(root: &Path, entries: &[&str]) -> u64 {
    let mut total = 0u64;
    for entry in entries {
        let path = root.join(entry);
        total = total.saturating_add(tree_bytes(&path));
    }
    total
}

fn tree_bytes(path: &Path) -> u64 {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return 0;
    };
    if metadata.file_type().is_symlink() {
        return 0;
    }
    if metadata.is_file() {
        return metadata.len();
    }
    let mut total = 0u64;
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            total = total.saturating_add(tree_bytes(&entry.path()));
        }
    }
    total
}

fn copy_entry(source: &Path, destination: &Path, canonical: &Path) -> io::Result<CopyCounts> {
    let metadata = fs::symlink_metadata(source)?;
    if metadata.file_type().is_symlink() {
        // Never follow a link/junction out of the legacy tree (and never copy
        // it: a legacy link can point at the old install or a network share).
        return Ok(CopyCounts {
            copied: 0,
            skipped: 1,
        });
    }
    if metadata.is_dir() {
        // An existing canonical directory is merged, never skipped. A canonical
        // file occupying the directory's name is left alone (do not clobber).
        match fs::symlink_metadata(destination) {
            Ok(existing) if !existing.is_dir() => {
                return Ok(CopyCounts {
                    copied: 0,
                    skipped: 1,
                });
            }
            Ok(_) => {}
            Err(_) => fs::create_dir_all(destination)?,
        }
        let mut counts = CopyCounts::default();
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if crate::fs_guard::is_host_metadata_name(&name) {
                counts.skipped += 1;
                continue;
            }
            let child_source = entry.path();
            let child_destination = destination.join(&*name);
            let child = copy_entry(&child_source, &child_destination, canonical)?;
            counts.copied += child.copied;
            counts.skipped += child.skipped;
        }
        return Ok(counts);
    }
    if !metadata.is_file() {
        return Ok(CopyCounts {
            copied: 0,
            skipped: 1,
        });
    }
    if fs::symlink_metadata(destination).is_ok() {
        // The canonical file already exists and wins.
        return Ok(CopyCounts {
            copied: 0,
            skipped: 1,
        });
    }
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)?;
    }
    // Copy to a sibling temp file first, then publish atomically: a model
    // copied halfway (disk full, lock, power loss) never leaves a truncated
    // file at the destination.
    let parent = destination.parent().unwrap_or(canonical);
    let temp_name = format!(
        ".or-migrate-{}-{}.tmp",
        std::process::id(),
        destination
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "entry".to_owned())
    );
    let temp = parent.join(temp_name);
    if let Err(error) = fs::copy(source, &temp) {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    if let Err(error) = crate::win32::replace_file(&temp, destination) {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    Ok(CopyCounts {
        copied: 1,
        skipped: 0,
    })
}

/// The live legacy roots derived from the process environment.
///
/// `local_app_data` is `%LOCALAPPDATA%` (the parent of both the legacy local
/// folder and the canonical root); `app_data` is `%APPDATA%`.
pub fn legacy_roots(local_app_data: &Path, app_data: &Path) -> (PathBuf, PathBuf, PathBuf) {
    (
        legacy_local_root(local_app_data),
        legacy_roaming_root(app_data),
        local_app_data.join(crate::paths::APP_FOLDER_NAME),
    )
}

/// Runs the migration against the live environment.
///
/// Skipped when `OR_DATA_ROOT` (non-empty, absolute) is set: an isolated run
/// names its own root and must not copy the user's hundreds of megabytes into
/// it. Also skipped when the canonical cache folder (`Opencut-Reinforced`) is
/// the only thing present (no legacy sources exist).
pub fn migrate_legacy_data_root() -> MigrationReport {
    migrate_legacy_data_root_in(|key| std::env::var_os(key))
}

pub fn migrate_legacy_data_root_in(
    env: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> MigrationReport {
    let non_empty = |key: &str| env(key).filter(|value| !value.is_empty());
    if let Some(override_root) = non_empty("OR_DATA_ROOT") {
        let path = PathBuf::from(&override_root);
        if path.is_absolute() {
            let _ = override_root;
            return MigrationReport::default();
        }
    }
    let home = non_empty("USERPROFILE")
        .or_else(|| non_empty("HOME"))
        .map(PathBuf::from);
    let local = non_empty("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|home| home.join("AppData").join("Local")));
    let roaming = non_empty("APPDATA").map(PathBuf::from).or_else(|| {
        home.as_ref()
            .map(|home| home.join("AppData").join("Roaming"))
    });
    let (Some(local), Some(roaming)) = (local, roaming) else {
        return MigrationReport::default();
    };
    let (legacy_local, legacy_roaming, canonical) = legacy_roots(&local, &roaming);
    let _ = CACHE_FOLDER_NAME;
    match migrate_data_root(&legacy_local, &legacy_roaming, &canonical) {
        Ok(report) => report,
        Err(error) => MigrationReport {
            errors: vec![error.to_string()],
            ..MigrationReport::default()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> or_scratch::Scratch {
        or_scratch::Scratch::new("or-win-adapter-migrate")
    }

    fn write(path: &Path, text: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, text).unwrap();
    }

    #[test]
    fn copies_both_sources_once_and_keeps_the_legacy_trees() {
        let scratch = scratch();
        let local = scratch.path().join("local");
        let roaming = scratch.path().join("roaming");
        let canonical = scratch.path().join("canonical");
        write(&local.join("Models").join("model.bin"), "MODEL");
        write(&local.join("tts").join("vieneu").join("cfg.json"), "TTS");
        write(&local.join("speech-runtime").join("ggml.dll"), "DLL");
        write(&local.join("Cache").join("junk.bin"), "CACHE");
        write(&roaming.join("agent-workspace").join("AGENTS.md"), "AGENTS");
        write(&roaming.join("recent-projects.v1.json"), "[]");
        write(&roaming.join("editor-settings.json"), "{}");

        let report = migrate_data_root(&local, &roaming, &canonical).unwrap();
        assert!(report.is_complete(), "{report:?}");
        assert_eq!(report.copied_files, 6);
        assert_eq!(report.skipped_existing, 0);
        assert_eq!(
            fs::read_to_string(canonical.join("Models").join("model.bin")).unwrap(),
            "MODEL"
        );
        assert_eq!(
            fs::read_to_string(canonical.join("tts").join("vieneu").join("cfg.json")).unwrap(),
            "TTS"
        );
        assert_eq!(
            fs::read_to_string(canonical.join("speech-runtime").join("ggml.dll")).unwrap(),
            "DLL"
        );
        assert_eq!(
            fs::read_to_string(canonical.join("agent-workspace").join("AGENTS.md")).unwrap(),
            "AGENTS"
        );
        assert_eq!(
            fs::read_to_string(canonical.join("recent-projects.v1.json")).unwrap(),
            "[]"
        );
        assert!(canonical.join(MIGRATION_MARKER).is_file());
        assert!(
            !canonical.join("Cache").exists(),
            "cache is regenerated, never copied"
        );
        // Legacy trees untouched.
        assert!(local.join("Models").join("model.bin").is_file());
        assert!(roaming.join("agent-workspace").join("AGENTS.md").is_file());

        // Second run is a no-op.
        let second = migrate_data_root(&local, &roaming, &canonical).unwrap();
        assert!(second.already_migrated);
        assert_eq!(second.copied_files, 0);
    }

    #[test]
    fn canonical_wins_and_existing_directories_are_merged_recursively() {
        let scratch = scratch();
        let local = scratch.path().join("local");
        let roaming = scratch.path().join("roaming");
        let canonical = scratch.path().join("canonical");
        write(&canonical.join("Models").join("a.bin"), "canonical-A");
        write(&local.join("Models").join("a.bin"), "legacy-A");
        write(
            &local.join("Models").join("nested").join("b.bin"),
            "legacy-B",
        );
        write(
            &canonical.join("agent-workspace").join("project.json"),
            "CANON",
        );
        write(
            &roaming.join("agent-workspace").join("project.json"),
            "LEGACY",
        );
        write(
            &roaming.join("agent-workspace").join("tools").join("or.cmd"),
            "OR",
        );

        let report = migrate_data_root(&local, &roaming, &canonical).unwrap();
        assert!(report.is_complete(), "{report:?}");
        assert_eq!(
            fs::read_to_string(canonical.join("Models").join("a.bin")).unwrap(),
            "canonical-A"
        );
        assert_eq!(
            fs::read_to_string(canonical.join("Models").join("nested").join("b.bin")).unwrap(),
            "legacy-B"
        );
        assert_eq!(
            fs::read_to_string(canonical.join("agent-workspace").join("project.json")).unwrap(),
            "CANON"
        );
        assert_eq!(
            fs::read_to_string(
                canonical
                    .join("agent-workspace")
                    .join("tools")
                    .join("or.cmd")
            )
            .unwrap(),
            "OR"
        );
        assert_eq!(report.copied_files, 2);
        assert_eq!(report.skipped_existing, 2);
    }

    #[test]
    fn host_metadata_is_not_copied_and_a_canonical_file_in_place_of_a_legacy_dir_is_not_clobbered()
    {
        let scratch = scratch();
        let local = scratch.path().join("local");
        let roaming = scratch.path().join("roaming");
        let canonical = scratch.path().join("canonical");
        write(&local.join("Models").join("Thumbs.db"), "THUMB");
        write(&local.join("Models").join("desktop.ini"), "INI");
        write(&local.join("Models").join("real.bin"), "REAL");
        write(&canonical.join("Models").join("sub"), "CANON-FILE");
        write(&local.join("Models").join("sub").join("x.bin"), "LEGACY-X");

        let report = migrate_data_root(&local, &roaming, &canonical).unwrap();
        assert!(report.is_complete(), "{report:?}");
        assert!(!canonical.join("Models").join("Thumbs.db").exists());
        assert!(!canonical.join("Models").join("desktop.ini").exists());
        assert!(canonical.join("Models").join("real.bin").is_file());
        assert_eq!(
            fs::read_to_string(canonical.join("Models").join("sub")).unwrap(),
            "CANON-FILE"
        );
    }

    #[test]
    fn no_temp_files_left_after_a_successful_copy() {
        let scratch = scratch();
        let local = scratch.path().join("local");
        let roaming = scratch.path().join("roaming");
        let canonical = scratch.path().join("canonical");
        write(&local.join("Models").join("model.bin"), "MODEL");
        migrate_data_root(&local, &roaming, &canonical).unwrap();
        let leftovers: Vec<_> = fs::read_dir(canonical.join("Models"))
            .unwrap()
            .flatten()
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".or-migrate-")
            })
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[test]
    fn a_missing_legacy_tree_writes_nothing() {
        let scratch = scratch();
        let report = migrate_data_root(
            &scratch.path().join("no-local"),
            &scratch.path().join("no-roaming"),
            &scratch.path().join("canonical"),
        )
        .unwrap();
        assert!(!report.already_migrated);
        assert_eq!(report.copied_files, 0);
        assert!(!scratch.path().join("canonical").exists());
    }

    #[test]
    fn an_or_data_root_override_skips_the_migration_of_the_real_home() {
        let scratch = scratch();
        let home = scratch.path().join("home");
        write(
            &home
                .join("AppData")
                .join("Local")
                .join("Opencut Reinforced")
                .join("Models")
                .join("m.bin"),
            "M",
        );
        let report = migrate_legacy_data_root_in(|key| match key {
            "USERPROFILE" => Some(home.clone().into_os_string()),
            "OR_DATA_ROOT" => Some(scratch.path().join("iso").into_os_string()),
            _ => None,
        });
        assert!(!report.already_migrated);
        assert_eq!(report.copied_files, 0);
        assert!(
            !home
                .join("AppData")
                .join("Local")
                .join(crate::paths::APP_FOLDER_NAME)
                .exists()
        );
    }

    #[test]
    fn the_live_environment_migrates_local_and_roaming_into_the_single_root() {
        let scratch = scratch();
        let home = scratch.path().join("home");
        let local = home.join("AppData").join("Local");
        let roaming = home.join("AppData").join("Roaming");
        write(
            &local
                .join("Opencut Reinforced")
                .join("Models")
                .join("m.bin"),
            "MODEL",
        );
        write(
            &roaming
                .join("io.github.huou07")
                .join("Opencut Reinforced")
                .join("tabs.json"),
            "{}",
        );
        let report = migrate_legacy_data_root_in(|key| match key {
            "USERPROFILE" => Some(home.clone().into_os_string()),
            _ => None,
        });
        assert!(report.is_complete(), "{report:?}");
        assert_eq!(report.copied_files, 2);
        let canonical = local.join(crate::paths::APP_FOLDER_NAME);
        assert!(canonical.join("Models").join("m.bin").is_file());
        assert!(canonical.join("tabs.json").is_file());
        assert!(canonical.join(MIGRATION_MARKER).is_file());
    }

    #[test]
    fn a_symlink_inside_the_legacy_tree_is_not_followed_or_copied() {
        let scratch = scratch();
        let local = scratch.path().join("local");
        let roaming = scratch.path().join("roaming");
        let canonical = scratch.path().join("canonical");
        write(&local.join("Models").join("real.bin"), "REAL");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(
                scratch.path().join("outside.bin"),
                local.join("Models").join("link.bin"),
            )
            .unwrap();
        }
        let report = migrate_data_root(&local, &roaming, &canonical).unwrap();
        assert!(report.is_complete(), "{report:?}");
        assert!(canonical.join("Models").join("real.bin").is_file());
        assert!(!canonical.join("Models").join("link.bin").exists());
    }
}
