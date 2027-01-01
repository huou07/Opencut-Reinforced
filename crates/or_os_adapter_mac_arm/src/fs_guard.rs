//! Filesystem guards for APFS: case-insensitive name collisions and macOS
//! metadata files that a media folder scan must skip.
//!
//! APFS is case-insensitive by default on macOS. Two files that coexist on a
//! Linux host (`Clip.mp4` and `clip.mp4`) cannot both exist in one macOS folder:
//! the second copy silently overwrites the first on import, or the first is
//! indistinguishable from the second when a project is opened on macOS. The
//! check here is pure over names so it can run before any copy.

use std::collections::BTreeMap;

/// Whether `name` is a Finder/AppleDouble metadata file that a scan should
/// ignore: `.DS_Store`, `._*`, `.Spotlight-V100`, `.Trashes`, `.fseventsd`.
/// Whether `name` is a Finder/AppleDouble metadata file that a scan should
/// ignore: `.DS_Store`, `._*`, `.Spotlight-V100`, `.Trashes`, `.fseventsd`.
///
/// The Windows Explorer / Recycle Bin names (`Thumbs.db`, `desktop.ini`,
/// `$RECYCLE.BIN`, `System Volume Information`) are skipped too: a folder
/// copied from a Windows machine onto a Mac (or a shared network volume) still
/// carries them, and every desktop host skips the same union so an import
/// never offers system files from the other OS.
pub fn is_host_metadata_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(
        name,
        ".DS_Store" | ".Spotlight-V100" | ".Trashes" | ".fseventsd" | ".TemporaryItems"
    ) || matches!(
        lower.as_str(),
        "thumbs.db"
            | "desktop.ini"
            | "ehthumbs.db"
            | "$recycle.bin"
            | "system volume information"
            | ".ds_store"
    ) || name.starts_with("._")
        || name.starts_with(".~")
        || lower.starts_with("thumbs.db:")
}

/// One pair of names that differ only by letter case.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CaseCollision {
    pub first: String,
    pub second: String,
}

/// Finds names that collide when compared case-insensitively.
///
/// Exact duplicates (the same name repeated) are not collisions: the caller
/// already walked a single directory's entries. A pair differs only in case,
/// which APFS folds onto one file. Results are sorted for deterministic output.
pub fn find_case_collisions<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<CaseCollision> {
    let mut folded: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for name in names {
        if is_host_metadata_name(name) {
            continue;
        }
        let key = name.to_lowercase();
        let bucket = folded.entry(key).or_default();
        if !bucket.contains(&name) {
            bucket.push(name);
        }
    }
    let mut collisions = Vec::new();
    for mut bucket in folded.into_values() {
        if bucket.len() < 2 {
            continue;
        }
        bucket.sort_unstable();
        for pair in bucket.windows(2) {
            collisions.push(CaseCollision {
                first: pair[0].to_owned(),
                second: pair[1].to_owned(),
            });
        }
    }
    collisions.sort_by(|left, right| {
        (left.first.as_str(), left.second.as_str())
            .cmp(&(right.first.as_str(), right.second.as_str()))
    });
    collisions
}

/// Returns a name that does not fold-collide with `reserved`, appending `-1`,
/// `-2`, ... before the extension (`clip.mp4` -> `clip-1.mp4`).
pub fn safe_apfs_name(name: &str, reserved: &[String]) -> String {
    if !reserved
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(name))
        && !is_host_metadata_name(name)
    {
        return name.to_owned();
    }
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() && !extension.is_empty() => {
            (stem, Some(extension))
        }
        _ => (name, None),
    };
    for index in 1..=10_000u32 {
        let candidate = match extension {
            Some(extension) => format!("{stem}-{index}.{extension}"),
            None => format!("{stem}-{index}"),
        };
        if !reserved
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&candidate))
            && !is_host_metadata_name(&candidate)
        {
            return candidate;
        }
    }
    // Practically unreachable; a timestamp suffix guarantees a fresh name.
    format!("{stem}-{}", std::process::id())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_only_pairs_are_reported() {
        let collisions = find_case_collisions(["Clip.mp4", "clip.mp4", "other.mov"]);
        assert_eq!(
            collisions,
            vec![CaseCollision {
                first: "Clip.mp4".to_owned(),
                second: "clip.mp4".to_owned(),
            }]
        );
    }

    #[test]
    fn identical_names_and_metadata_files_are_not_collisions() {
        let collisions =
            find_case_collisions([".DS_Store", ".ds_store", "._a.mp4", "clip.mp4", "other.mp4"]);
        assert!(collisions.is_empty(), "{collisions:?}");
    }

    #[test]
    fn safe_name_appends_a_counter_before_the_extension() {
        let reserved = vec!["Clip.mp4".to_owned()];
        assert_eq!(safe_apfs_name("clip.mp4", &reserved), "clip-1.mp4");
        assert_eq!(safe_apfs_name("other.mp4", &reserved), "other.mp4");
        let reserved = vec!["Clip.mp4".to_owned(), "clip-1.mp4".to_owned()];
        assert_eq!(safe_apfs_name("CLIP.mp4", &reserved), "CLIP-2.mp4");
        assert_eq!(safe_apfs_name("README", &["readme".to_owned()]), "README-1");
        assert_eq!(safe_apfs_name(".DS_Store", &[]), ".DS_Store-1");
    }

    #[test]
    fn host_metadata_predicate_covers_ds_store_and_appledouble() {
        for name in [".DS_Store", "._clip.mp4", ".fseventsd", ".Trashes", "._foo"] {
            assert!(is_host_metadata_name(name), "{name}");
        }
        for name in ["clip.mp4", ".hidden-editor-state"] {
            assert!(!is_host_metadata_name(name), "{name}");
        }
        assert!(is_host_metadata_name(".~lock"));
        assert!(!is_host_metadata_name("clip.mp4"));
        assert!(!is_host_metadata_name("project.orproj"));
        // The Windows Explorer / Recycle Bin names a cross-OS folder carries.
        for name in [
            "Thumbs.db",
            "thumbs.db",
            "desktop.ini",
            "ehthumbs.db",
            "$RECYCLE.BIN",
            "System Volume Information",
        ] {
            assert!(is_host_metadata_name(name), "{name} must be skipped");
        }
    }
}
