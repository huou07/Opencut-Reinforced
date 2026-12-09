//! What a person reaches for, remembered: effect favourites and recents.
//!
//! The library can already find an effect by what it does and apply it. What it
//! cannot do is learn. Somebody who grades with the same three effects every day
//! opens the same category and reads the same list every time, and the effect
//! they used ten seconds ago sits wherever the alphabet put it.
//!
//! Two lists, both small and both the person's own:
//!
//! - **Favourites** are named explicitly and are never reordered. A list that
//!   reorders itself is a list you cannot learn.
//! - **Recents** are recorded automatically, newest first, capped, and unique:
//!   using the same effect twice moves it to the front rather than filling the
//!   list with duplicates.
//!
//! Ids are catalogue ids (an effect's wire name, or `{transition}_transition`).
//! An id the catalogue no longer holds is dropped on read rather than kept
//! forever — a favourite for a removed effect is a menu entry that can only fail.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Where the usage file lives, when the caller wants to name it.
pub const USAGE_ROOT_ENV: &str = "OR_USAGE_ROOT";

/// The schema tag written into the file.
pub const USAGE_SCHEMA: &str = "or.effect-usage/1";

/// How many recent effects the store keeps.
///
/// Enough that a morning's work is all there, few enough that the group above
/// the categories stays a shortcut rather than a second library.
pub const MAX_RECENTS: usize = 8;

/// The most favourites the store keeps.
///
/// A limit that fits a menu: 64 starred effects is a curated set, not a second
/// catalogue.
pub const MAX_FAVOURITES: usize = 64;

/// One person's favourites and recents.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectUsage {
    #[serde(default)]
    pub schema: String,
    /// Starred effects, in the order they were starred.
    #[serde(default)]
    pub favourites: Vec<String>,
    /// Recently used effects, newest first.
    #[serde(default)]
    pub recent: Vec<String>,
}

impl EffectUsage {
    /// An empty history, carrying the schema tag this build writes.
    pub fn new() -> Self {
        Self {
            schema: USAGE_SCHEMA.to_owned(),
            favourites: Vec::new(),
            recent: Vec::new(),
        }
    }

    /// Whether an effect is starred.
    pub fn is_favourite(&self, id: &str) -> bool {
        self.favourites.iter().any(|entry| entry == id)
    }

    /// Stars or unstars an effect, returning whether it is now starred.
    ///
    /// Starring appends, so the order is the person's own. Unstarring removes
    /// every occurrence, because a duplicate would make the star impossible to
    /// clear.
    pub fn toggle_favourite(&mut self, id: &str) -> bool {
        if !is_plausible_id(id) {
            return false;
        }
        if self.is_favourite(id) {
            self.favourites.retain(|entry| entry != id);
            false
        } else {
            self.favourites.push(id.to_owned());
            self.favourites.truncate(MAX_FAVOURITES);
            true
        }
    }

    /// Records a use, moving the id to the front of the recents.
    pub fn record_use(&mut self, id: &str) {
        if !is_plausible_id(id) {
            return;
        }
        self.recent.retain(|entry| entry != id);
        self.recent.insert(0, id.to_owned());
        self.recent.truncate(MAX_RECENTS);
    }

    /// Drops every id the catalogue no longer holds, and every duplicate.
    ///
    /// A file can outlive the build that wrote it: an effect can be renamed or
    /// withdrawn, and a stale id is a button that can only fail. Deduplicating
    /// here rather than at every read means a hand-edited file cannot make the
    /// UI show an effect twice.
    pub fn retain_known(&mut self, known: impl Fn(&str) -> bool) {
        let mut seen = BTreeSet::new();
        self.favourites
            .retain(|id| known(id) && seen.insert(id.clone()));
        let mut seen = BTreeSet::new();
        self.recent
            .retain(|id| known(id) && seen.insert(id.clone()));
        self.favourites.truncate(MAX_FAVOURITES);
        self.recent.truncate(MAX_RECENTS);
    }

    /// Normalises a freshly parsed file: fills the schema, clamps the lengths.
    fn normalise(mut self) -> Self {
        if self.schema.is_empty() {
            self.schema = USAGE_SCHEMA.to_owned();
        }
        self.favourites.truncate(MAX_FAVOURITES);
        self.recent.truncate(MAX_RECENTS);
        self
    }
}

/// An id is a catalogue id or a transition id: non-empty, bounded, no path
/// separators, ASCII-ish.
///
/// The bound is not cosmetic: the id becomes part of a key a widget looks up and
/// part of a file, and an unbounded string from a hand-edited file is a way to
/// make the panel allocate on every frame.
fn is_plausible_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
}

/// The directory the usage file lives in.
pub fn usage_root() -> PathBuf {
    if let Some(root) = std::env::var_os(USAGE_ROOT_ENV)
        && !root.is_empty()
    {
        return PathBuf::from(root);
    }
    home_directory().join(".or").join("usage")
}

fn home_directory() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

/// The history, on disk.
#[derive(Clone, Debug)]
pub struct UsageStore {
    root: PathBuf,
}

impl Default for UsageStore {
    fn default() -> Self {
        Self::at(usage_root())
    }
}

impl UsageStore {
    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn path(&self) -> PathBuf {
        self.root.join("effects.json")
    }

    /// The stored history.
    ///
    /// A missing file is an empty history and a broken one is an empty history:
    /// neither is an error a person should see, because the alternative is a
    /// panel that cannot open until a file nobody knows about is deleted.
    pub fn load(&self) -> EffectUsage {
        let Ok(text) = std::fs::read_to_string(self.path()) else {
            return EffectUsage::new();
        };
        serde_json::from_str::<EffectUsage>(&text)
            .map(EffectUsage::normalise)
            .unwrap_or_else(|_| EffectUsage::new())
    }

    /// Writes the history, atomically.
    pub fn save(&self, usage: &EffectUsage) -> Result<(), UsageError> {
        std::fs::create_dir_all(&self.root).map_err(|_| UsageError::Storage)?;
        let text = serde_json::to_string_pretty(usage).map_err(|_| UsageError::Storage)?;
        write_atomically(&self.path(), &text).map_err(|_| UsageError::Storage)
    }

    /// Stars or unstars `id`, persists, and returns the resulting history.
    pub fn toggle_favourite(&self, id: &str, known: impl Fn(&str) -> bool) -> EffectUsage {
        let mut usage = self.load();
        usage.retain_known(&known);
        if is_plausible_id(id) && !known(id) {
            // Starring something the catalogue does not hold would be lost on
            // the next read; refuse quietly and hand back the history as it is.
            return usage;
        }
        usage.toggle_favourite(id);
        let _ = self.save(&usage);
        usage
    }

    /// Records a use and persists, returning the resulting history.
    pub fn record_use(&self, id: &str) -> EffectUsage {
        let mut usage = self.load();
        usage.record_use(id);
        let _ = self.save(&usage);
        usage
    }
}

/// Why the history could not be written.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageError {
    Storage,
}

impl UsageError {
    pub const fn code(self) -> &'static str {
        match self {
            Self::Storage => "USAGE_STORAGE",
        }
    }

    pub const fn message(self) -> &'static str {
        match self {
            Self::Storage => {
                "The effect history could not be written, so favourites were not saved."
            }
        }
    }
}

/// Writes a file beside its destination and renames it into place.
fn write_atomically(destination: &Path, contents: &str) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = destination.with_extension("json.tmp");
    {
        let mut file = std::fs::File::create(&temporary)?;
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
    }
    replace_file(&temporary, destination)
}

#[cfg(unix)]
fn replace_file(temporary: &Path, destination: &Path) -> std::io::Result<()> {
    std::fs::rename(temporary, destination)
}

#[cfg(not(unix))]
fn replace_file(temporary: &Path, destination: &Path) -> std::io::Result<()> {
    // Windows refuses a rename onto an existing file; the destination is
    // replaced rather than the write failing on the second save.
    match std::fs::remove_file(destination) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    std::fs::rename(temporary, destination)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (UsageStore, PathBuf) {
        let root = std::env::temp_dir().join(format!(
            "or-usage-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or_default()
        ));
        (UsageStore::at(&root), root)
    }

    #[test]
    fn starring_is_order_preserving_and_reversible() {
        let mut usage = EffectUsage::new();
        assert!(usage.toggle_favourite("vignette"));
        assert!(usage.toggle_favourite("gaussian_blur"));
        assert_eq!(usage.favourites, ["vignette", "gaussian_blur"]);
        assert!(!usage.toggle_favourite("vignette"));
        assert_eq!(usage.favourites, ["gaussian_blur"]);
        assert!(usage.is_favourite("gaussian_blur"));
        assert!(!usage.is_favourite("vignette"));
    }

    #[test]
    fn a_recent_effect_moves_to_the_front_and_never_appears_twice() {
        let mut usage = EffectUsage::new();
        usage.record_use("exposure");
        usage.record_use("contrast");
        usage.record_use("exposure");
        assert_eq!(usage.recent, ["exposure", "contrast"]);
        assert_eq!(usage.recent.len(), 2);
    }

    #[test]
    fn the_recent_list_is_capped_and_drops_the_oldest() {
        let mut usage = EffectUsage::new();
        for index in 0..(MAX_RECENTS + 3) {
            usage.record_use(&format!("effect_{index}"));
        }
        assert_eq!(usage.recent.len(), MAX_RECENTS);
        assert_eq!(usage.recent[0], format!("effect_{}", MAX_RECENTS + 2));
        assert!(!usage.recent.iter().any(|id| id == "effect_0"));
    }

    #[test]
    fn an_id_the_catalogue_no_longer_holds_is_dropped_rather_than_offered() {
        let mut usage = EffectUsage::new();
        usage.toggle_favourite("vignette");
        usage.toggle_favourite("retired_effect");
        usage.record_use("retired_effect");
        usage.record_use("contrast");
        usage.retain_known(|id| matches!(id, "vignette" | "contrast"));
        assert_eq!(usage.favourites, ["vignette"]);
        assert_eq!(usage.recent, ["contrast"]);
    }

    #[test]
    fn a_duplicate_in_a_hand_edited_file_is_folded_away() {
        let mut usage = EffectUsage {
            schema: USAGE_SCHEMA.to_owned(),
            favourites: vec!["vignette".to_owned(), "vignette".to_owned()],
            recent: vec!["contrast".to_owned(), "contrast".to_owned()],
        };
        usage.retain_known(|_| true);
        assert_eq!(usage.favourites, ["vignette"]);
        assert_eq!(usage.recent, ["contrast"]);
    }

    #[test]
    fn a_favourite_survives_a_write_and_a_read() {
        let (store, root) = store();
        // Written through the fallible path on purpose. The convenience verb
        // (`toggle_favourite`) drops a write error by design, because a panel that
        // could not remember a star must not refuse to show one; a test that used it
        // would turn "the write failed" into "the favourite vanished", which is what
        // this lane reported on macOS under the full suite (2026-12-09,
        // `effect_usage::tests::a_favourite_survives_a_write_and_a_read`,
        // `crates/or_core/src/effect_usage.rs:363`) with no file to point at.
        let mut usage = EffectUsage::new();
        assert!(usage.toggle_favourite("vignette"));
        usage.record_use("vignette");
        store.save(&usage).expect("the history reaches the disk");
        let loaded = store.load();
        assert!(loaded.is_favourite("vignette"));
        assert_eq!(loaded.recent, ["vignette"]);
        assert_eq!(loaded.schema, USAGE_SCHEMA);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_broken_file_is_an_empty_history_not_a_failed_panel() {
        let (store, root) = store();
        std::fs::create_dir_all(&root).expect("a directory");
        std::fs::write(store.path(), b"{ not json").expect("a file");
        let loaded = store.load();
        assert!(loaded.favourites.is_empty());
        assert!(loaded.recent.is_empty());
        // And it can still be written over, so the panel recovers.
        store.toggle_favourite("contrast", |_| true);
        assert!(store.load().is_favourite("contrast"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn starring_something_the_catalogue_does_not_hold_changes_nothing() {
        let (store, root) = store();
        let usage = store.toggle_favourite("github_stars", |id| id == "vignette");
        assert!(usage.favourites.is_empty());
        assert!(store.load().favourites.is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn an_implausible_id_is_refused_and_never_reaches_the_file() {
        let mut usage = EffectUsage::new();
        usage.toggle_favourite("../../etc/passwd");
        usage.record_use("");
        usage.record_use(&"x".repeat(65));
        assert!(usage.favourites.is_empty());
        assert!(usage.recent.is_empty());
    }

    #[test]
    fn the_default_file_lives_under_the_usage_root() {
        // The root is overridable so a journey cannot write the real history;
        // that override is what this pins, without touching the environment of
        // other tests.
        let store = UsageStore::at("/tmp/or-usage-probe");
        assert_eq!(store.path(), Path::new("/tmp/or-usage-probe/effects.json"));
    }
}
