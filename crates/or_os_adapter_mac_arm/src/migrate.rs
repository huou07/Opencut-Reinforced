//! One-time, copy-only migration from the legacy macOS data folder
//! (`~/Library/Application Support/Opencut Reinforced`) to the single bundle-id
//! root (`~/Library/Application Support/io.github.huou07.orApp`).
//!
//! The legacy folder is **never deleted or moved**: a copy lands only where the
//! canonical file does not already exist, and a marker file records that the
//! migration ran. If the copy fails partway, the marker is not written and the
//! next launch retries; the already-copied files are skipped by the
//! "exists in canonical" rule. A folder the user later edits under the legacy
//! name is not re-read once the marker is set, which is the "once" contract.

use crate::paths::{BUNDLE_ID, LEGACY_DATA_FOLDER_NAME};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The marker file written beside the migrated entries.
pub const MIGRATION_MARKER: &str = ".or-macos-data-migration.v1";
/// The entries the migration copies, relative to the legacy folder.
pub const MIGRATED_ENTRIES: &[&str] = &["Models", "tts", "macos-file-bookmarks.v1.json"];

/// What the migration did.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MigrationReport {
    /// `true` when the marker already existed and the migration was skipped.
    pub already_migrated: bool,
    /// Files copied from the legacy folder into the canonical one.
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

/// The legacy data folder for a given `Application Support` parent.
pub fn legacy_data_root(support_parent: &Path) -> PathBuf {
    support_parent.join(LEGACY_DATA_FOLDER_NAME)
}

/// The canonical data folder for a given `Application Support` parent.
pub fn canonical_data_root(support_parent: &Path) -> PathBuf {
    support_parent.join(BUNDLE_ID)
}

/// Migrates `legacy` into `canonical` once, copying only what is missing.
///
/// Both arguments are explicit so a test can point them at a scratch folder;
/// `run_default_migration` wires them to the live `HOME`.
pub fn migrate_data_root(legacy: &Path, canonical: &Path) -> io::Result<MigrationReport> {
    let mut report = MigrationReport::default();
    if !legacy.is_dir() {
        return Ok(report);
    }
    let marker = canonical.join(MIGRATION_MARKER);
    if marker.is_file() {
        report.already_migrated = true;
        return Ok(report);
    }
    fs::create_dir_all(canonical)?;
    for entry in MIGRATED_ENTRIES {
        let source = legacy.join(entry);
        if !source.exists() {
            continue;
        }
        let destination = canonical.join(entry);
        // A canonical folder that already exists (created by an earlier app
        // version or by path_provider) must be MERGED, not skipped: the files
        // that are already there win, and only the missing ones are copied in
        // from the legacy tree. Only a file destination that already exists is
        // counted as skipped at the top level.
        match copy_entry(&source, &destination) {
            Ok(counts) => {
                report.copied_files += counts.copied;
                report.skipped_existing += counts.skipped;
            }
            Err(error) => report.errors.push(format!("{}: {error}", source.display())),
        }
    }
    if report.errors.is_empty() {
        // The marker is written only after every entry copied cleanly.
        let marker_text = format!(
            "{{\"version\":1,\"source\":\"{LEGACY_DATA_FOLDER_NAME}\",\"entries\":{:?}}}\n",
            MIGRATED_ENTRIES
        );
        fs::write(&marker, marker_text)?;
    }
    Ok(report)
}

#[derive(Clone, Copy, Debug, Default)]
struct CopyCounts {
    copied: usize,
    skipped: usize,
}

/// Copies `source` into `destination`, merging directories recursively.
///
/// Invariants:
/// - a canonical file that already exists is never overwritten (its content
///   wins and it is counted in `skipped`);
/// - a directory that already exists in canonical is descended into, so the
///   missing files below it are still copied;
/// - host metadata files (`.DS_Store`, `._*`) and symlinks are never followed
///   out of the legacy tree (a symlink is recreated as a link);
/// - the legacy tree itself is never modified or removed.
fn copy_entry(source: &Path, destination: &Path) -> io::Result<CopyCounts> {
    let metadata = fs::symlink_metadata(source)?;
    if metadata.file_type().is_symlink() {
        if destination.symlink_metadata().is_ok() {
            return Ok(CopyCounts {
                copied: 0,
                skipped: 1,
            });
        }
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        // Never follow a link out of the legacy tree: copy the link itself.
        let target = fs::read_link(source)?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, destination)?;
        return Ok(CopyCounts {
            copied: 1,
            skipped: 0,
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
            let Some(name) = name.to_str() else {
                continue;
            };
            if crate::fs_guard::is_host_metadata_name(name) {
                continue;
            }
            let child = copy_entry(&entry.path(), &destination.join(name))?;
            counts.copied += child.copied;
            counts.skipped += child.skipped;
        }
        return Ok(counts);
    }
    if metadata.is_file() {
        if destination.symlink_metadata().is_ok() {
            return Ok(CopyCounts {
                copied: 0,
                skipped: 1,
            });
        }
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(source, destination)?;
        return Ok(CopyCounts {
            copied: 1,
            skipped: 0,
        });
    }
    Ok(CopyCounts::default())
}

/// Runs the default migration for the live `HOME`, returning the report.
///
/// A missing `HOME` or a missing legacy folder is a silent no-op so a fresh
/// Mac never writes a marker into a folder that does not exist yet.
pub fn migrate_legacy_data_root() -> MigrationReport {
    let home = std::env::var_os("HOME").filter(|value| !value.is_empty());
    let data_root = std::env::var_os("OR_DATA_ROOT").filter(|value| !value.is_empty());
    migrate_legacy_data_root_in(home.map(PathBuf::from).as_deref(), data_root.as_deref())
}

/// The pure form of [`migrate_legacy_data_root`]: `home` is the user's home
/// and `data_root_override` is `OR_DATA_ROOT` when set.
///
/// With an override the isolated root is NOT seeded from the real legacy folder;
/// that is the isolation rule a test run (or a `.local` bundle id) relies on.
pub fn migrate_legacy_data_root_in(
    home: Option<&Path>,
    data_root_override: Option<&std::ffi::OsStr>,
) -> MigrationReport {
    if data_root_override.is_some_and(|value| !value.is_empty()) {
        return MigrationReport::default();
    }
    let Some(home) = home else {
        return MigrationReport::default();
    };
    let support_parent = home.join("Library/Application Support");
    let legacy = legacy_data_root(&support_parent);
    let canonical = canonical_data_root(&support_parent);
    migrate_data_root(&legacy, &canonical).unwrap_or_else(|error| MigrationReport {
        errors: vec![format!("migration could not start: {error}")],
        ..MigrationReport::default()
    })
}

/// Writes a marker file for tests that need to simulate a completed migration.
#[cfg(test)]
pub fn write_marker(canonical: &Path) -> io::Result<()> {
    fs::create_dir_all(canonical)?;
    fs::write(canonical.join(MIGRATION_MARKER), b"\n")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> or_scratch::Scratch {
        or_scratch::Scratch::new("or-mac-migrate")
    }

    #[test]
    fn copies_models_tts_and_bookmarks_once_and_keeps_the_legacy_tree() {
        let scratch = scratch();
        let support = scratch.path().join("Application Support");
        let legacy = legacy_data_root(&support);
        fs::create_dir_all(legacy.join("Models")).unwrap();
        fs::write(legacy.join("Models/ggml-small.bin"), b"model-bytes").unwrap();
        fs::create_dir_all(legacy.join("tts/vieneu")).unwrap();
        fs::write(legacy.join("tts/vieneu/voice.bin"), b"voice").unwrap();
        fs::write(
            legacy.join("macos-file-bookmarks.v1.json"),
            b"{\"version\":1}",
        )
        .unwrap();
        fs::write(legacy.join(".DS_Store"), b"junk").unwrap();
        fs::write(legacy.join("Models/._ggml-small.bin"), b"junk").unwrap();

        let canonical = canonical_data_root(&support);
        let report = migrate_data_root(&legacy, &canonical).unwrap();
        assert!(!report.already_migrated);
        assert_eq!(report.errors, Vec::<String>::new());
        assert!(report.copied_files >= 3);
        assert!(canonical.join("Models/ggml-small.bin").is_file());
        assert!(canonical.join("tts/vieneu/voice.bin").is_file());
        assert!(canonical.join("macos-file-bookmarks.v1.json").is_file());
        assert!(!canonical.join(".DS_Store").exists());
        assert!(!canonical.join("Models/._ggml-small.bin").exists());
        // The legacy tree is preserved untouched.
        assert!(legacy.join("Models/ggml-small.bin").is_file());
        assert!(legacy.join(".DS_Store").is_file());
        assert!(canonical.join(MIGRATION_MARKER).is_file());

        // Second run is a no-op.
        let second = migrate_data_root(&legacy, &canonical).unwrap();
        assert!(second.already_migrated);
        assert_eq!(second.copied_files, 0);
    }

    #[test]
    fn an_existing_canonical_file_wins_and_is_not_overwritten() {
        let scratch = scratch();
        let support = scratch.path().join("Application Support");
        let legacy = legacy_data_root(&support);
        let canonical = canonical_data_root(&support);
        fs::create_dir_all(legacy.join("Models")).unwrap();
        fs::write(legacy.join("Models/ggml-small.bin"), b"old").unwrap();
        fs::create_dir_all(canonical.join("Models")).unwrap();
        fs::write(canonical.join("Models/ggml-small.bin"), b"new").unwrap();

        let report = migrate_data_root(&legacy, &canonical).unwrap();
        assert_eq!(report.skipped_existing, 1);
        assert_eq!(
            fs::read(canonical.join("Models/ggml-small.bin")).unwrap(),
            b"new"
        );
        assert!(canonical.join(MIGRATION_MARKER).is_file());
    }

    #[test]
    fn an_existing_canonical_models_folder_is_merged_so_missing_legacy_files_are_copied() {
        let scratch = scratch();
        let support = scratch.path().join("Application Support");
        let legacy = legacy_data_root(&support);
        let canonical = canonical_data_root(&support);
        // Both trees have Models/; canonical has a.bin only, legacy has a.bin + b.bin.
        fs::create_dir_all(legacy.join("Models")).unwrap();
        fs::write(legacy.join("Models/a.bin"), b"legacy-a").unwrap();
        fs::write(legacy.join("Models/b.bin"), b"legacy-b").unwrap();
        fs::write(legacy.join("Models/.DS_Store"), b"junk").unwrap();
        fs::create_dir_all(canonical.join("Models")).unwrap();
        fs::write(canonical.join("Models/a.bin"), b"canonical-a").unwrap();
        // A legacy file that is a directory in canonical must not be clobbered,
        // and a canonical file where legacy has a directory must not be replaced either.
        fs::create_dir_all(legacy.join("tts/vieneu")).unwrap();
        fs::write(legacy.join("tts/vieneu/voice.bin"), b"voice").unwrap();

        let report = migrate_data_root(&legacy, &canonical).unwrap();
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert!(canonical.join("Models/a.bin").is_file());
        assert!(canonical.join("Models/b.bin").is_file());
        assert_eq!(
            fs::read(canonical.join("Models/a.bin")).unwrap(),
            b"canonical-a",
            "the canonical file must win"
        );
        assert_eq!(
            fs::read(canonical.join("Models/b.bin")).unwrap(),
            b"legacy-b"
        );
        assert!(canonical.join("tts/vieneu/voice.bin").is_file());
        assert!(!canonical.join("Models/.DS_Store").exists());
        assert_eq!(
            report.skipped_existing, 1,
            "only the existing a.bin was skipped"
        );
        assert!(report.copied_files >= 2);
        assert!(canonical.join(MIGRATION_MARKER).is_file());
        // Legacy stays untouched with all its files.
        assert!(legacy.join("Models/b.bin").is_file());
        assert!(legacy.join("Models/.DS_Store").is_file());
        // A second run is a no-op through the marker.
        let second = migrate_data_root(&legacy, &canonical).unwrap();
        assert!(second.already_migrated);
        assert_eq!(second.copied_files, 0);
    }

    #[test]
    fn an_existing_canonical_file_in_place_of_a_legacy_directory_is_not_clobbered() {
        let scratch = scratch();
        let support = scratch.path().join("Application Support");
        let legacy = legacy_data_root(&support);
        let canonical = canonical_data_root(&support);
        fs::create_dir_all(legacy.join("Models")).unwrap();
        fs::write(legacy.join("Models/ggml.bin"), b"model").unwrap();
        fs::create_dir_all(&canonical).unwrap();
        fs::write(canonical.join("Models"), b"canonical-file").unwrap();

        let report = migrate_data_root(&legacy, &canonical).unwrap();
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert_eq!(
            fs::read(canonical.join("Models")).unwrap(),
            b"canonical-file"
        );
        assert_eq!(report.copied_files, 0);
        assert!(report.skipped_existing >= 1);
    }

    #[test]
    fn a_missing_legacy_folder_writes_nothing() {
        let scratch = scratch();
        let support = scratch.path().join("Application Support");
        let legacy = legacy_data_root(&support);
        let canonical = canonical_data_root(&support);
        let report = migrate_data_root(&legacy, &canonical).unwrap();
        assert!(!report.already_migrated);
        assert!(!canonical.exists());
    }

    #[test]
    fn a_pre_marked_canonical_folder_is_left_alone() {
        let scratch = scratch();
        let support = scratch.path().join("Application Support");
        let legacy = legacy_data_root(&support);
        let canonical = canonical_data_root(&support);
        fs::create_dir_all(legacy.join("Models")).unwrap();
        fs::write(legacy.join("Models/ggml-small.bin"), b"model-bytes").unwrap();
        write_marker(&canonical).unwrap();
        let report = migrate_data_root(&legacy, &canonical).unwrap();
        assert!(report.already_migrated);
        assert!(!canonical.join("Models/ggml-small.bin").exists());
    }

    #[test]
    fn an_or_data_root_override_skips_the_migration_of_the_real_home() {
        let scratch = scratch();
        let home = scratch.path().join("home");
        let legacy = legacy_data_root(&home.join("Library/Application Support"));
        fs::create_dir_all(legacy.join("Models")).unwrap();
        fs::write(legacy.join("Models/ggml-small.bin"), b"model-bytes").unwrap();

        // With OR_DATA_ROOT set the legacy folder is never read.
        let report = migrate_legacy_data_root_in(
            Some(&home),
            Some(std::ffi::OsStr::new("/tmp/or-isolated-data-root")),
        );
        assert!(!report.already_migrated);
        assert_eq!(report.copied_files, 0);
        assert!(report.errors.is_empty());
        let canonical = canonical_data_root(&home.join("Library/Application Support"));
        assert!(
            !canonical.exists(),
            "the isolated run must not create the canonical root"
        );

        // Without the override the same home migrates into the canonical root.
        let report = migrate_legacy_data_root_in(Some(&home), None);
        assert_eq!(report.copied_files, 1);
        assert!(canonical.join("Models/ggml-small.bin").is_file());
        assert!(canonical.join(MIGRATION_MARKER).is_file());
    }

    #[test]
    fn a_symlink_inside_the_legacy_tree_is_copied_as_a_link_not_followed() {
        let scratch = scratch();
        let support = scratch.path().join("Application Support");
        let legacy = legacy_data_root(&support);
        let canonical = canonical_data_root(&support);
        fs::create_dir_all(legacy.join("tts")).unwrap();
        let outside = scratch.path().join("outside.txt");
        fs::write(&outside, b"secret").unwrap();
        std::os::unix::fs::symlink(&outside, legacy.join("tts/link")).unwrap();
        let report = migrate_data_root(&legacy, &canonical).unwrap();
        assert!(report.errors.is_empty());
        let copied = canonical.join("tts/link");
        assert!(
            fs::symlink_metadata(&copied)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(fs::read_link(&copied).unwrap(), outside);
    }
}
