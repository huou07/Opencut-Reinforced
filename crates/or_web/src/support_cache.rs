//! Bounded cleanup for the caches and scratch files the app keeps in its
//! application-support folder.
//!
//! Three of them had no cap or GC (2026-12-28 survey): `web-thumbs` (every
//! optimised Web Remote thumbnail ever made), `audio-cleanup` (every cleaned
//! WAV ever written through the dialog) and the `*.bak-*` copies a test lane or
//! a manual repair left behind. None is user data: a thumbnail or a cleaned
//! copy is re-made on demand, and a `.bak-*` sibling is a stale experiment.
//! Pruning keeps the newest entries and never touches anything else.

use std::path::Path;
use std::time::{Duration, SystemTime};

/// Remove the oldest regular files in `directory` until at most `keep_files`
/// remain. Symlinks and directories are left alone.
pub fn prune_directory_to_newest(directory: &Path, keep_files: usize) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    let mut files: Vec<(SystemTime, std::path::PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        let modified = metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        files.push((modified, entry.path()));
    }
    if files.len() <= keep_files {
        return;
    }
    // Oldest first; remove the excess.
    files.sort_by_key(|(modified, _)| *modified);
    let excess = files.len() - keep_files;
    for (_, path) in files.into_iter().take(excess) {
        let _ = std::fs::remove_file(path);
    }
}

/// Removes stale `*.bak-*` copies older than `max_age` from the application
/// support folder (not subdirectories: `agent-workspace` and friends are data).
///
/// A backup newer than `max_age` is kept: it may be a deliberate copy the
/// person just made. Returns how many files were removed.
pub fn prune_stale_bak_files(root: &Path, max_age: Duration) -> usize {
    let Ok(entries) = std::fs::read_dir(root) else {
        return 0;
    };
    let now = SystemTime::now();
    let mut removed = 0;
    for entry in entries.flatten() {
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.contains(".bak-") {
            continue;
        }
        let age = metadata
            .modified()
            .ok()
            .and_then(|modified| now.duration_since(modified).ok())
            .unwrap_or_default();
        if age >= max_age && std::fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "or-support-cache-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_thumbnail_directory_is_capped_to_the_newest_entries() {
        let dir = scratch("thumbs");
        for index in 0..20 {
            std::fs::write(dir.join(format!("thumb-{index}.webp")), b"x").unwrap();
            std::thread::sleep(Duration::from_millis(2));
        }
        prune_directory_to_newest(&dir, 8);
        let remaining: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(remaining.len(), 8);
        // The newest survive (thumb-19 is kept), the oldest are gone.
        assert!(remaining.iter().any(|name| name == "thumb-19.webp"));
        assert!(!remaining.iter().any(|name| name == "thumb-0.webp"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_bak_files_are_pruned_and_recent_ones_kept() {
        let dir = scratch("bak");
        let old = dir.join("tabs.json.bak-flutter-test");
        let fresh = dir.join("tabs.json.bak-just-now");
        std::fs::write(&old, b"{}").unwrap();
        std::fs::write(&fresh, b"{}").unwrap();
        // Make `old` look a month old.
        let month_ago = SystemTime::now() - Duration::from_secs(30 * 24 * 3600);
        let _ = filetime_set(&old, month_ago);
        let removed = prune_stale_bak_files(&dir, Duration::from_secs(7 * 24 * 3600));
        assert_eq!(removed, 1);
        assert!(!old.exists());
        assert!(fresh.exists(), "a recent backup is kept");
        // Files that are not `.bak-` copies are never touched.
        let tabs = dir.join("tabs.json");
        std::fs::write(&tabs, b"{}").unwrap();
        let _ = filetime_set(&tabs, month_ago);
        prune_stale_bak_files(&dir, Duration::from_secs(7 * 24 * 3600));
        assert!(tabs.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn filetime_set(path: &Path, when: SystemTime) -> std::io::Result<()> {
        let file = std::fs::OpenOptions::new().write(true).open(path)?;
        file.set_times(
            std::fs::FileTimes::new()
                .set_modified(when)
                .set_accessed(when),
        )
    }
}
