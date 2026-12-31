//! Linux filesystem guards: metadata files a folder scan must skip.
//!
//! The Linux filesystem is case-sensitive, so a `Clip.mp4` / `clip.mp4` pair
//! can coexist and the collision guard is a no-op here. The metadata names,
//! though, are the same union macOS and Windows skip: a folder copied from a
//! Mac or a Windows machine onto a Linux host still carries `.DS_Store`,
//! AppleDouble `._*`, `Thumbs.db`, `desktop.ini`, `$RECYCLE.BIN`, … and a
//! folder import must not offer them as media.

/// Whether `name` is a host metadata item a media folder scan should ignore.
///
/// The shared set is the union of the macOS Finder/AppleDouble names and the
/// Windows Explorer/Recycle-Bin names, so a cross-OS project folder stays
/// clean whichever host walks it first.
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
            | ".spotlight-v100"
            | ".trashes"
            | ".fseventsd"
            | ".temporaryitems"
    ) || name.starts_with("._")
        || name.starts_with(".~")
        || lower.starts_with("thumbs.db:")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_metadata_names_are_the_shared_set() {
        for name in [
            ".DS_Store",
            "._clip.mp4",
            ".~lock",
            "Thumbs.db",
            "desktop.ini",
            "ehthumbs.db",
            "$RECYCLE.BIN",
            "System Volume Information",
            ".Spotlight-V100",
            ".Trashes",
            ".fseventsd",
            ".TemporaryItems",
        ] {
            assert!(is_host_metadata_name(name), "{name} must be skipped");
        }
        for name in ["clip.mp4", "project.orproj", ".agents", ".visible"] {
            assert!(!is_host_metadata_name(name), "{name} must be kept");
        }
    }
}
