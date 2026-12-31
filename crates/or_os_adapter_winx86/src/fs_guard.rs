//! NTFS filesystem guards: metadata files a folder scan must skip, case-only
//! name collisions (NTFS is case-insensitive by default) and a safe-name
//! helper for imports on a folder that already carries a colliding name.
//!
//! Pure over names so a test (and a scan before any copy) can run it.

use std::collections::BTreeMap;

/// Whether `name` is a Windows/NTFS metadata item that a media folder scan
/// should ignore and a migration must not copy: Explorer thumbnails and folder
/// settings, the Recycle Bin and the System Volume Information store, plus the
/// shared macOS metadata names so a cross-OS project folder stays clean.
pub fn is_host_metadata_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(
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

/// Finds names that collide when compared case-insensitively (NTFS folds them
/// onto one file: a copy from a case-sensitive host would silently overwrite).
///
/// Exact duplicates (the same name repeated) are not collisions: the caller
/// already walked a single directory's entries. Results are sorted for
/// deterministic output; metadata names are skipped.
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

/// A name safe to create in a folder that already holds `reserved` names
/// (compared case-insensitively, like NTFS).
///
/// The extension is preserved and a counter is inserted before it:
/// `clip.mp4` → `clip (2).mp4`. Host metadata names and Windows-reserved device
/// names are refused by the shared `portable_file_name_is_safe` check.
pub fn safe_windows_name(name: &str, reserved: &[String]) -> String {
    let lower_reserved: std::collections::BTreeSet<String> =
        reserved.iter().map(|entry| entry.to_lowercase()).collect();
    if or_platform::portable_file_name_is_safe(name)
        && !is_host_metadata_name(name)
        && !lower_reserved.contains(&name.to_lowercase())
    {
        return name.to_owned();
    }
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (name, String::new()),
    };
    let mut counter = 2_u32;
    loop {
        let candidate = format!("{stem} ({counter}){extension}");
        if or_platform::portable_file_name_is_safe(&candidate)
            && !is_host_metadata_name(&candidate)
            && !lower_reserved.contains(&candidate.to_lowercase())
        {
            return candidate;
        }
        counter = counter.saturating_add(1);
        if counter == u32::MAX {
            return format!("{stem} ({}){extension}", std::process::id());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_metadata_predicate_covers_windows_and_shared_metadata() {
        for name in [
            "Thumbs.db",
            "thumbs.db",
            "desktop.ini",
            "Desktop.ini",
            "ehthumbs.db",
            "$RECYCLE.BIN",
            "System Volume Information",
            ".DS_Store",
            "._clip.mp4",
            ".~lock",
        ] {
            assert!(is_host_metadata_name(name), "{name} must be skipped");
        }
        for name in ["clip.mp4", "project.orproj", "image 1.png"] {
            assert!(!is_host_metadata_name(name), "{name} must be kept");
        }
    }

    #[test]
    fn case_only_pairs_are_reported() {
        let collisions = find_case_collisions(["Clip.mp4", "clip.mp4", "other.mov"]);
        assert_eq!(
            collisions,
            vec![CaseCollision {
                first: "Clip.mp4".to_owned(),
                second: "clip.mp4".to_owned()
            }]
        );
        assert!(find_case_collisions(["Clip.mp4", "Clip.mp4"]).is_empty());
        assert!(find_case_collisions(["Thumbs.db", "thumbs.db"]).is_empty());
    }

    #[test]
    fn safe_windows_name_appends_a_counter_before_the_extension() {
        let reserved: Vec<String> = vec!["Clip.mp4".to_owned(), "Clip (2).mp4".to_owned()];
        assert_eq!(safe_windows_name("clip.mp4", &reserved), "clip (3).mp4");
        assert_eq!(safe_windows_name("fresh.mp4", &reserved), "fresh.mp4");
        assert_eq!(
            safe_windows_name("CON.mp4", &reserved),
            "CON (2).mp4",
            "a reserved device name must be made safe, not kept"
        );
    }
}
