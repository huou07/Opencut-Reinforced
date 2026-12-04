//! Assets a person added to their own library.
//!
//! The bundled catalogue (`crate::asset_catalog`) is a `const` table: it is what
//! this BUILD carries, so it cannot hold a sound somebody recorded, a logo they
//! drew, or a font their client licensed. Matrix row 113 said so plainly — "still
//! no download and no user-supplied library" — and the second half of that
//! sentence is what this module answers.
//!
//! ## Why the bytes are copied instead of referenced
//!
//! A library entry that stored a path into somebody's Downloads folder would go
//! quiet the first time they tidied up, and a library that loses entries without
//! saying so is worse than no library: the person would look at an empty list and
//! conclude they never added anything. So `add` COPIES the bytes beside the
//! manifest and records the digest of what it copied. The entry then owns its
//! file, and the digest makes the copy checkable later — which is the same
//! promise the bundled catalogue makes about the files it synthesises.
//!
//! ## What is recorded, and why each field is there
//!
//! A licence is stored decomposed (`requires_attribution`, `allows_commercial_use`,
//! `allows_derivatives`, `share_alike`) rather than as one label, for the reason
//! the bundled catalogue gives: `"CC BY-NC 4.0"` cannot be acted on by a program,
//! while "this may not be used in a paid video" can. The author and origin travel
//! with it because a credit line without them is a name with nowhere to look.
//!
//! The digest is what turns "I added this once" into "this is still the file I
//! added": `verify` re-reads the stored bytes and answers `Missing`, `Changed` or
//! `Intact`, so a person who edited the copy in place is told rather than
//! silently shipping something the licence line no longer describes.
//!
//! ## What this is not
//!
//! It is not a download: nothing in this module opens a socket, and a build that
//! fetched content on its own would be making a licensing decision for the person
//! using it. It is not a scan of the person's disk either — an entry exists
//! because somebody added it, and a library that quietly indexed a home folder
//! would be a different product.

use crate::{AssetKind, sha256_hex};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Schema of one stored entry, so a later build can read what an earlier one wrote.
pub const USER_ASSET_SCHEMA: &str = "or.user-asset/1";

/// The version of the values this file holds.
pub const USER_ASSET_VERSION: u32 = 1;

/// The environment variable that moves the library, so a test and a portable
/// install both point it somewhere else without touching a home directory.
pub const USER_ASSET_ROOT_ENV: &str = "OR_ASSET_ROOT";

/// Where the library lives under the person's home directory.
pub const USER_ASSET_DIRECTORY: &str = "assets";

/// The most entries one library may hold.
///
/// A cap rather than none: the listing reads every manifest on every call, so an
/// unbounded folder would make the library slower the more it was used, and a
/// stuck loop that added a file a second would eventually make the app unusable.
pub const MAX_USER_ASSETS: usize = 512;

/// The largest single file the library will take, in bytes.
///
/// 512 MiB: a sound effect, a logo, a font and a LUT all fit with room; a feature
/// film does not, and it belongs in the project's media, not in a library that is
/// listed by reading every entry.
pub const MAX_USER_ASSET_BYTES: u64 = 512 * 1024 * 1024;

/// The longest name a person may give an entry.
pub const MAX_USER_ASSET_NAME_CHARS: usize = 60;

/// Why an entry could not be added, read or removed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UserAssetError {
    /// The name is empty, too long, or would not survive being a file name.
    InvalidName,
    /// The file could not be read, or there were no bytes at all.
    Unreadable,
    /// The file is larger than [`MAX_USER_ASSET_BYTES`].
    TooLarge,
    /// The library already holds the maximum number of entries.
    Full,
    /// The file's extension cannot be a library file name.
    InvalidFile,
    /// The kind named is not one this build holds, so nothing could filter for
    /// the entry afterwards.
    UnknownKind,
    /// The entry is not a library file this build understands.
    UnreadableEntry,
    /// The library folder could not be written.
    Storage,
}

impl UserAssetError {
    pub const fn code(self) -> &'static str {
        match self {
            Self::InvalidName => "ASSET_INVALID_NAME",
            Self::Unreadable => "ASSET_UNREADABLE",
            Self::TooLarge => "ASSET_TOO_LARGE",
            Self::Full => "ASSET_LIBRARY_FULL",
            Self::InvalidFile => "ASSET_INVALID_FILE",
            Self::UnknownKind => "ASSET_UNKNOWN_KIND",
            Self::UnreadableEntry => "ASSET_UNREADABLE_ENTRY",
            Self::Storage => "ASSET_STORAGE",
        }
    }

    /// What a person is told, which has to say what to do rather than what failed.
    pub const fn message(self) -> &'static str {
        match self {
            Self::InvalidName => {
                "An asset needs a name of letters, numbers, spaces, dashes or underscores, up to 60 characters."
            }
            Self::Unreadable => "That file could not be read, so nothing was added.",
            Self::TooLarge => "That file is larger than the library takes (512 MB).",
            Self::Full => "The library holds as many entries as it can; remove one first.",
            Self::InvalidFile => {
                "That file's name has no usable extension, so it cannot be stored."
            }
            // The kind is checked before the file is touched, so saying which
            // kinds exist is the answer a person can act on: an entry stored
            // under a kind no filter offers would be an entry nobody finds.
            Self::UnknownKind => {
                "That is not a kind the library holds; use sound_effect, music, font, model, animation, image, lut or template."
            }
            Self::UnreadableEntry => "This file is not a library entry this version can read.",
            Self::Storage => "The asset library folder could not be written.",
        }
    }
}

/// A licence, as the person adding the file states it.
///
/// Owned strings rather than the bundled catalogue's `&'static str`, because a
/// licence a person typed is not in the binary. The four booleans are the same
/// four facts for the same reason: one label cannot be enforced, and these can.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserAssetLicence {
    /// The licence as its own author names it.
    pub name: String,
    pub requires_attribution: bool,
    pub allows_commercial_use: bool,
    pub allows_derivatives: bool,
    pub share_alike: bool,
}

impl Default for UserAssetLicence {
    fn default() -> Self {
        Self {
            name: "All rights reserved".to_owned(),
            requires_attribution: false,
            allows_commercial_use: false,
            allows_derivatives: false,
            share_alike: false,
        }
    }
}

impl UserAssetLicence {
    /// The licence a person typed, as the four facts a shipping decision reads.
    ///
    /// A blank name is "nobody stated one" — an empty licence, not `Default`,
    /// because the default says "All rights reserved" and that is a claim the
    /// person did not make. This lives here rather than in a caller because three
    /// surfaces ask the same question (the preset store, the asset library and the
    /// CLI) and a vocabulary with two copies is a vocabulary that drifts.
    ///
    /// The recognised names are the ones this project's catalogue ships under,
    /// matched case-insensitively on a normalised form so "CC-BY-4.0" and
    /// "cc by 4.0" are one licence. An unrecognised name is kept as written with
    /// every permission CLOSED: a licence this build cannot interpret must not be
    /// assumed permissive, and a person who typed something unusual still gets
    /// their own words back.
    pub fn from_name(name: &str) -> Self {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Self {
                name: String::new(),
                requires_attribution: false,
                allows_commercial_use: false,
                allows_derivatives: false,
                share_alike: false,
            };
        }
        let key: String = trimmed
            .to_lowercase()
            .chars()
            .filter(|character| character.is_alphanumeric())
            .collect();
        let (requires_attribution, allows_commercial_use, allows_derivatives, share_alike) =
            match key.as_str() {
                // Public domain and the spellings people use for it: no obligations.
                "cc0" | "cczero" | "publicdomain" => (false, true, true, false),
                // Attribution only.
                "ccby" | "ccby10" | "ccby20" | "ccby25" | "ccby30" | "ccby40" => {
                    (true, true, true, false)
                }
                // Attribution, share alike.
                "ccbysa" | "ccbysa10" | "ccbysa20" | "ccbysa25" | "ccbysa30" | "ccbysa40" => {
                    (true, true, true, true)
                }
                // Attribution, no derivatives.
                "ccbynd" | "ccbynd10" | "ccbynd20" | "ccbynd25" | "ccbynd30" | "ccbynd40" => {
                    (true, true, false, false)
                }
                // Attribution, non-commercial.
                "ccbync" | "ccbync10" | "ccbync20" | "ccbync25" | "ccbync30" | "ccbync40" => {
                    (true, false, true, false)
                }
                "ccbyncsa" | "ccbyncsa10" | "ccbyncsa20" | "ccbyncsa25" | "ccbyncsa30"
                | "ccbyncsa40" => (true, false, true, true),
                "ccbyncnd" | "ccbyncnd10" | "ccbyncnd20" | "ccbyncnd25" | "ccbyncnd30"
                | "ccbyncnd40" => (true, false, false, false),
                // The permissive software licences the catalogue ships under.
                "mit" | "apache20" | "bsd3clause" => (true, true, true, false),
                "gpl3" | "gplv3" | "agpl3" => (true, true, true, true),
                // A name this build does not know: everything closed, name kept.
                _ => (false, false, false, false),
            };
        Self {
            name: trimmed.to_owned(),
            requires_attribution,
            allows_commercial_use,
            allows_derivatives,
            share_alike,
        }
    }

    /// Whether a paid video may use the asset.
    pub const fn allows_a_paid_video(&self) -> bool {
        self.allows_commercial_use
    }

    /// Whether shipping requires the credit line to be shown.
    pub const fn needs_credit(&self) -> bool {
        self.requires_attribution
    }
}

/// The facts an entry records, as the person stating them supplies them.
///
/// A struct rather than eight parameters, for the reason the licence is a struct:
/// every one of these travels together, and a caller that passed them positionally
/// would be one transposition away from recording somebody else's author. It also
/// gives the store one value to pass down to `write_entry` instead of three
/// functions repeating the same seven names.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UserAssetFacts {
    /// The name the person gave it, which is what the store keys on.
    pub name: String,
    pub kind: AssetKind,
    /// One sentence a browser can show without a tooltip.
    pub summary: String,
    pub licence: UserAssetLicence,
    /// The credit line a release must print when the licence asks for one.
    pub attribution: String,
    /// Where the file came from, as the person described it.
    pub origin: String,
    pub author: String,
}

impl UserAssetFacts {
    /// Every fact above with the defaults a person who stated nothing gets.
    ///
    /// The licence default is "all rights reserved" rather than a permissive one:
    /// a library that assumed rights nobody granted would be handing out licences.
    pub fn named(name: impl Into<String>, kind: AssetKind) -> Self {
        Self {
            name: name.into(),
            kind,
            summary: String::new(),
            licence: UserAssetLicence::default(),
            attribution: String::new(),
            origin: String::new(),
            author: String::new(),
        }
    }
}

/// One entry in the person's own library.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserAsset {
    pub schema: String,
    pub version: u32,
    /// The name the person gave it. Kept in the file rather than derived from the
    /// file name, so a slug collision cannot rename somebody's work.
    pub name: String,
    pub kind: AssetKind,
    /// One sentence a browser can show without a tooltip.
    pub summary: String,
    pub licence: UserAssetLicence,
    /// The credit line a release must print when the licence asks for one.
    pub attribution: String,
    /// Where the file came from, as the person described it. Empty when unknown,
    /// which is an honest answer and not a missing one.
    pub origin: String,
    pub author: String,
    /// The SHA-256 of the stored bytes, lowercase hex.
    pub sha256: String,
    /// The size of the stored bytes.
    pub bytes: u64,
    /// The stored file's name inside the library folder.
    pub file: String,
}

impl UserAsset {
    /// The file name this entry is stored under, without its extension.
    ///
    /// The name a person sees is kept in the file, so the file name may be a slug.
    /// Two names that slug to the same thing would collide, and the store refuses
    /// the second rather than overwriting the first.
    pub fn slug(&self) -> String {
        crate::slugify(&self.name)
    }

    /// Whether using this asset in a released video obliges a visible credit.
    pub const fn needs_credit(&self) -> bool {
        self.licence.requires_attribution
    }

    /// The line a project must print, or `None` when no credit is needed.
    ///
    /// `None` rather than an empty `Some` for the reason the bundled catalogue
    /// gives: a credits list built from this cannot quietly include a blank line.
    pub fn attribution_line(&self) -> Option<&str> {
        if self.licence.requires_attribution && !self.attribution.is_empty() {
            Some(&self.attribution)
        } else {
            None
        }
    }

    /// Whether a paid video may use this asset.
    pub const fn usable_commercially(&self) -> bool {
        self.licence.allows_commercial_use
    }

    /// Whether [bytes] are the bytes this entry describes.
    ///
    /// A plain `bool` rather than the bundled catalogue's `Option<bool>`, because
    /// a library entry ALWAYS describes one file: an entry with no bytes is not a
    /// recipe, it is a broken entry, and `verify` reports that as `Missing`.
    pub fn digest_matches(&self, bytes: &[u8]) -> bool {
        self.bytes == bytes.len() as u64 && self.sha256 == sha256_hex(bytes)
    }
}

/// What `verify` found when it re-read an entry's bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UserAssetState {
    /// The stored bytes are the bytes the entry records.
    Intact,
    /// The stored file is gone.
    Missing,
    /// The stored file is there and is not the file the entry records — somebody
    /// edited it, or replaced it with something else.
    Changed,
    /// The stored file could not be read at all.
    Unreadable,
}

impl UserAssetState {
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::Intact => "intact",
            Self::Missing => "missing",
            Self::Changed => "changed",
            Self::Unreadable => "unreadable",
        }
    }

    /// What a person is told. `Intact` says nothing, because a library that
    /// reported every good entry would bury the one that is not.
    pub const fn message(self) -> &'static str {
        match self {
            Self::Intact => "",
            Self::Missing => "The file this entry copied is gone from the library folder.",
            Self::Changed => {
                "The file in the library folder is not the one that was added, so the licence line may no longer describe it."
            }
            Self::Unreadable => "The file in the library folder could not be read.",
        }
    }
}

/// Where the library lives, honouring [`USER_ASSET_ROOT_ENV`].
pub fn user_asset_root() -> PathBuf {
    if let Some(root) = std::env::var_os(USER_ASSET_ROOT_ENV)
        && !root.is_empty()
    {
        return PathBuf::from(root);
    }
    home_directory().join(".or").join(USER_ASSET_DIRECTORY)
}

fn home_directory() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

/// The store: one folder of entries, each a manifest beside its own bytes.
#[derive(Clone, Debug)]
pub struct UserAssetStore {
    root: PathBuf,
}

impl Default for UserAssetStore {
    fn default() -> Self {
        Self::at(user_asset_root())
    }
}

impl UserAssetStore {
    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Every entry in the library, sorted by name.
    ///
    /// A manifest that does not parse is skipped rather than failing the listing:
    /// one stray file must not hide the entries beside it, and a person who broke
    /// one entry should still see the rest.
    pub fn list(&self) -> Vec<UserAsset> {
        let Ok(entries) = std::fs::read_dir(&self.root) else {
            return Vec::new();
        };
        let mut assets: Vec<UserAsset> = entries
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .path()
                    .extension()
                    .is_some_and(|extension| extension == "json")
            })
            .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
            .filter_map(|text| serde_json::from_str::<UserAsset>(&text).ok())
            .filter(|asset| asset.validate().is_ok())
            .collect();
        assets.sort_by_key(|asset| asset.name.to_lowercase());
        assets.truncate(MAX_USER_ASSETS);
        assets
    }

    /// One entry by the slug its name produces.
    pub fn get(&self, name_or_id: &str) -> Option<UserAsset> {
        let wanted = crate::slugify(name_or_id);
        self.list().into_iter().find(|asset| asset.slug() == wanted)
    }

    /// Adds a file to the library, replacing an entry of the same name.
    ///
    /// The bytes are copied rather than referenced, and their digest is recorded
    /// from the copy: an entry that hashed the source and stored a path would be
    /// describing a file it does not own.
    pub fn add(&self, facts: &UserAssetFacts, source: &Path) -> Result<UserAsset, UserAssetError> {
        validate_name(&facts.name)?;
        let existing = self.list();
        let slug = crate::slugify(&facts.name);
        if !existing.iter().any(|asset| asset.slug() == slug) && existing.len() >= MAX_USER_ASSETS {
            return Err(UserAssetError::Full);
        }
        let file_name = source
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or(UserAssetError::InvalidFile)?;
        let extension = extension_of(file_name)?;
        let metadata = std::fs::metadata(source).map_err(|_| UserAssetError::Unreadable)?;
        if metadata.len() > MAX_USER_ASSET_BYTES {
            return Err(UserAssetError::TooLarge);
        }
        let bytes = std::fs::read(source).map_err(|_| UserAssetError::Unreadable)?;
        if bytes.is_empty() {
            // An empty file is not an asset: it would appear in the library, take
            // a slot, and produce a clip that decodes to nothing.
            return Err(UserAssetError::Unreadable);
        }
        self.write_entry(facts, &slug, &extension, &bytes)
    }

    /// Adds bytes a caller already holds, with the file name a download would use.
    ///
    /// The same rule as [`Self::add`] once the bytes are in hand, split out so a
    /// caller that produced the file itself does not have to write it to a
    /// temporary location first only to have it copied again.
    pub fn add_bytes(
        &self,
        facts: &UserAssetFacts,
        file_name: &str,
        bytes: &[u8],
    ) -> Result<UserAsset, UserAssetError> {
        validate_name(&facts.name)?;
        let existing = self.list();
        let slug = crate::slugify(&facts.name);
        if !existing.iter().any(|asset| asset.slug() == slug) && existing.len() >= MAX_USER_ASSETS {
            return Err(UserAssetError::Full);
        }
        let extension = extension_of(file_name)?;
        if bytes.len() as u64 > MAX_USER_ASSET_BYTES {
            return Err(UserAssetError::TooLarge);
        }
        if bytes.is_empty() {
            return Err(UserAssetError::Unreadable);
        }
        self.write_entry(facts, &slug, &extension, bytes)
    }

    fn write_entry(
        &self,
        facts: &UserAssetFacts,
        slug: &str,
        extension: &str,
        bytes: &[u8],
    ) -> Result<UserAsset, UserAssetError> {
        std::fs::create_dir_all(&self.root).map_err(|_| UserAssetError::Storage)?;
        // A replaced entry may have been stored under a different extension, so
        // the old file is removed rather than left beside the new one: two files
        // for one entry is a folder that grows every time somebody re-adds a
        // sound.
        let previous = self.list().into_iter().find(|asset| asset.slug() == slug);
        let file = format!("{slug}.{}", extension.to_lowercase());
        let asset = UserAsset {
            schema: USER_ASSET_SCHEMA.to_owned(),
            version: USER_ASSET_VERSION,
            name: facts.name.clone(),
            kind: facts.kind,
            summary: facts.summary.trim().to_owned(),
            licence: facts.licence.clone(),
            attribution: facts.attribution.trim().to_owned(),
            origin: facts.origin.trim().to_owned(),
            author: facts.author.trim().to_owned(),
            sha256: sha256_hex(bytes),
            bytes: bytes.len() as u64,
            file: file.clone(),
        };
        asset.validate().map_err(|_| UserAssetError::InvalidName)?;
        crate::atomic_replace_bytes(&self.root.join(&file), bytes)
            .map_err(|_| UserAssetError::Storage)?;
        let manifest = serde_json::to_string_pretty(&asset).map_err(|_| UserAssetError::Storage)?;
        crate::atomic_replace_bytes(&self.manifest_path(slug), manifest.as_bytes())
            .map_err(|_| UserAssetError::Storage)?;
        if let Some(previous) = previous
            && previous.file != file
        {
            let _ = std::fs::remove_file(self.root.join(&previous.file));
        }
        Ok(asset)
    }

    /// The bytes an entry owns, read back from the library folder.
    pub fn bytes_of(&self, asset: &UserAsset) -> Option<Vec<u8>> {
        std::fs::read(self.root.join(&asset.file)).ok()
    }

    /// Whether the stored bytes are still the ones the entry records.
    pub fn verify(&self, asset: &UserAsset) -> UserAssetState {
        match std::fs::read(self.root.join(&asset.file)) {
            Ok(bytes) => {
                if asset.digest_matches(&bytes) {
                    UserAssetState::Intact
                } else {
                    UserAssetState::Changed
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => UserAssetState::Missing,
            Err(_) => UserAssetState::Unreadable,
        }
    }

    /// Removes an entry and the file it owns.
    ///
    /// Answers whether anything was removed, so a caller can tell "deleted" from
    /// "there was nothing there" without treating both as success.
    pub fn delete(&self, name_or_id: &str) -> Result<bool, UserAssetError> {
        let slug = crate::slugify(name_or_id);
        let manifest = self.manifest_path(&slug);
        let asset = self.get(name_or_id);
        match std::fs::remove_file(&manifest) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(_) => return Err(UserAssetError::Storage),
        }
        if let Some(asset) = asset {
            // The manifest is already gone, so the entry no longer appears; a
            // failure to remove the bytes leaves an orphan rather than a broken
            // entry, which is the harmless direction.
            let _ = std::fs::remove_file(self.root.join(&asset.file));
        }
        Ok(true)
    }

    fn manifest_path(&self, slug: &str) -> PathBuf {
        self.root.join(format!("{slug}.json"))
    }
}

impl UserAsset {
    /// Whether the entry is a state this build can list and act on.
    fn validate(&self) -> Result<(), UserAssetError> {
        if self.schema != USER_ASSET_SCHEMA {
            return Err(UserAssetError::UnreadableEntry);
        }
        if self.version == 0 || self.version > USER_ASSET_VERSION {
            return Err(UserAssetError::UnreadableEntry);
        }
        validate_name(&self.name)?;
        if self.file.is_empty() || self.file.contains('/') || self.file.contains('\\') {
            return Err(UserAssetError::UnreadableEntry);
        }
        Ok(())
    }
}

/// A file's extension, lowercased, when it can also be a library file name.
fn extension_of(file_name: &str) -> Result<String, UserAssetError> {
    let extension = Path::new(file_name)
        .extension()
        .and_then(|extension| extension.to_str())
        .ok_or(UserAssetError::InvalidFile)?;
    let extension = extension.trim().to_lowercase();
    if extension.is_empty()
        || extension.chars().count() > 10
        || !extension
            .chars()
            .all(|character| character.is_ascii_alphanumeric())
    {
        return Err(UserAssetError::InvalidFile);
    }
    Ok(extension)
}

/// Whether a name can be a library entry's name.
fn validate_name(name: &str) -> Result<(), UserAssetError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_USER_ASSET_NAME_CHARS {
        return Err(UserAssetError::InvalidName);
    }
    if !trimmed
        .chars()
        .all(|character| character.is_alphanumeric() || matches!(character, ' ' | '-' | '_' | '.'))
    {
        return Err(UserAssetError::InvalidName);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A store in its own folder.
    ///
    /// Per-lane and per-process rather than a fixed path: a fixed temp path is a
    /// lane that fails under concurrency for reasons that have nothing to do with
    /// the change.
    fn scratch(name: &str) -> (or_scratch::Scratch, UserAssetStore, PathBuf) {
        // The guard is returned FIRST so a lane can keep it alive for its whole body
        // with `let (_guard, store, root) = scratch(...)`. It removes the folder on
        // the way out, including on a panic — which the previous version did not, and
        // a `user_asset` lane leaves eight folders per run.
        let guard = or_scratch::Scratch::new(name);
        let path = guard.path().to_path_buf();
        (guard, UserAssetStore::at(&path), path)
    }

    fn source(directory: &Path, file_name: &str, bytes: &[u8]) -> PathBuf {
        std::fs::create_dir_all(directory).unwrap();
        let path = directory.join(file_name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn mit() -> UserAssetLicence {
        UserAssetLicence {
            name: "MIT".to_owned(),
            requires_attribution: true,
            allows_commercial_use: true,
            allows_derivatives: true,
            share_alike: false,
        }
    }

    #[test]
    fn a_file_a_person_adds_comes_back_with_its_bytes_and_its_licence() {
        let (_guard, store, root) = scratch("adds");
        let source_path = source(&root, "knock.wav", b"RIFF....WAVE");
        let added = store
            .add(
                &UserAssetFacts {
                    name: "Front door knock".to_owned(),
                    kind: AssetKind::SoundEffect,
                    summary: "A single knock.".to_owned(),
                    licence: mit(),
                    attribution: "Knock recorded by Sam.".to_owned(),
                    origin: "recorded at home".to_owned(),
                    author: "Sam".to_owned(),
                },
                &source_path,
            )
            .expect("a readable file must be added");
        assert_eq!(added.kind, AssetKind::SoundEffect);
        assert_eq!(added.sha256, sha256_hex(b"RIFF....WAVE"));
        assert_eq!(added.bytes, 12);
        assert_eq!(added.file, "front-door-knock.wav");
        let listed = store.list();
        assert_eq!(listed.len(), 1, "the listing must show what was added");
        assert_eq!(listed[0].name, "Front door knock");
        assert!(
            listed[0].usable_commercially(),
            "the licence the person stated must survive the round trip"
        );
        assert_eq!(
            listed[0].attribution_line(),
            Some("Knock recorded by Sam."),
            "a licence that needs a credit must produce the line"
        );
        // The bytes are copied, not referenced: the source can go away.
        std::fs::remove_file(&source_path).unwrap();
        let stored = store
            .bytes_of(&listed[0])
            .expect("the library must own its copy");
        assert_eq!(stored, b"RIFF....WAVE");
        assert_eq!(store.verify(&listed[0]), UserAssetState::Intact);
    }

    #[test]
    fn a_copy_that_somebody_edited_is_reported_as_changed_not_kept_quietly() {
        let (_guard, store, root) = scratch("changed");
        let source_path = source(&root, "logo.svg", b"<svg/>");
        let added = store
            .add(
                &UserAssetFacts {
                    name: "Client logo".to_owned(),
                    kind: AssetKind::Image,
                    summary: "The logo.".to_owned(),
                    licence: UserAssetLicence::default(),
                    attribution: "".to_owned(),
                    origin: "".to_owned(),
                    author: "".to_owned(),
                },
                &source_path,
            )
            .unwrap();
        assert_eq!(store.verify(&added), UserAssetState::Intact);
        std::fs::write(root.join(&added.file), b"<svg><rect/></svg>").unwrap();
        assert_eq!(
            store.verify(&added),
            UserAssetState::Changed,
            "a file edited in place must not keep claiming to be the one that was added"
        );
        std::fs::remove_file(root.join(&added.file)).unwrap();
        assert_eq!(store.verify(&added), UserAssetState::Missing);
    }

    #[test]
    fn an_entry_with_no_credit_line_says_so_rather_than_returning_a_blank_one() {
        let (_guard, store, root) = scratch("nocr");
        let source_path = source(&root, "bed.wav", b"abc");
        let added = store
            .add(
                &UserAssetFacts {
                    name: "Room tone".to_owned(),
                    kind: AssetKind::SoundEffect,
                    summary: "Hiss.".to_owned(),
                    licence: UserAssetLicence {
                        name: "CC0 1.0".to_owned(),
                        requires_attribution: false,
                        allows_commercial_use: true,
                        allows_derivatives: true,
                        share_alike: false,
                    },
                    attribution: String::new(),
                    origin: String::new(),
                    author: String::new(),
                },
                &source_path,
            )
            .unwrap();
        assert!(!added.needs_credit());
        assert_eq!(
            added.attribution_line(),
            None,
            "a credits list built from this must not gain a blank line"
        );
    }

    #[test]
    fn a_file_with_no_extension_is_refused_by_name() {
        let (_guard, store, root) = scratch("noext");
        let source_path = source(&root, "mystery", b"bytes");
        let error = store
            .add(
                &UserAssetFacts {
                    name: "Mystery".to_owned(),
                    kind: AssetKind::Image,
                    summary: "".to_owned(),
                    licence: UserAssetLicence::default(),
                    attribution: "".to_owned(),
                    origin: "".to_owned(),
                    author: "".to_owned(),
                },
                &source_path,
            )
            .expect_err("a file with no extension cannot be stored");
        assert_eq!(error, UserAssetError::InvalidFile);
        assert_eq!(error.code(), "ASSET_INVALID_FILE");
    }

    #[test]
    fn an_empty_file_is_refused_rather_than_listed_as_an_asset() {
        let (_guard, store, root) = scratch("empty");
        let source_path = source(&root, "nothing.wav", b"");
        let error = store
            .add(
                &UserAssetFacts {
                    name: "Nothing".to_owned(),
                    kind: AssetKind::SoundEffect,
                    summary: "".to_owned(),
                    licence: UserAssetLicence::default(),
                    attribution: "".to_owned(),
                    origin: "".to_owned(),
                    author: "".to_owned(),
                },
                &source_path,
            )
            .expect_err("an empty file is not an asset");
        assert_eq!(error, UserAssetError::Unreadable);
        assert!(
            store.list().is_empty(),
            "and it must not appear in the list"
        );
    }

    #[test]
    fn a_name_is_refused_by_the_same_rule_the_preset_stores_use() {
        let (_guard, store, root) = scratch("names");
        let source_path = source(&root, "a.wav", b"a");
        for name in ["", "   ", "has/slash", "has:colon"] {
            let error = store
                .add(
                    &UserAssetFacts {
                        name: name.to_owned(),
                        kind: AssetKind::SoundEffect,
                        summary: "".to_owned(),
                        licence: UserAssetLicence::default(),
                        attribution: "".to_owned(),
                        origin: "".to_owned(),
                        author: "".to_owned(),
                    },
                    &source_path,
                )
                .expect_err("this name cannot be stored");
            assert_eq!(error, UserAssetError::InvalidName, "for {name:?}");
        }
        let too_long = "x".repeat(MAX_USER_ASSET_NAME_CHARS + 1);
        assert_eq!(
            store
                .add(
                    &UserAssetFacts {
                        name: too_long.clone(),
                        kind: AssetKind::SoundEffect,
                        summary: "".to_owned(),
                        licence: UserAssetLicence::default(),
                        attribution: "".to_owned(),
                        origin: "".to_owned(),
                        author: "".to_owned(),
                    },
                    &source_path,
                )
                .expect_err("too long is too long"),
            UserAssetError::InvalidName
        );
    }

    #[test]
    fn re_adding_a_name_replaces_it_and_removes_the_file_it_used_to_own() {
        let (_guard, store, root) = scratch("replace");
        let wav = source(&root, "a.wav", b"first");
        store
            .add(
                &UserAssetFacts {
                    name: "Door".to_owned(),
                    kind: AssetKind::SoundEffect,
                    summary: "".to_owned(),
                    licence: UserAssetLicence::default(),
                    attribution: "".to_owned(),
                    origin: "".to_owned(),
                    author: "".to_owned(),
                },
                &wav,
            )
            .unwrap();
        // Same name, different extension: the OLD file must not be left behind.
        let mp3 = source(&root, "a.mp3", b"second");
        store
            .add(
                &UserAssetFacts {
                    name: "Door".to_owned(),
                    kind: AssetKind::SoundEffect,
                    summary: "".to_owned(),
                    licence: UserAssetLicence::default(),
                    attribution: "".to_owned(),
                    origin: "".to_owned(),
                    author: "".to_owned(),
                },
                &mp3,
            )
            .unwrap();
        let listed = store.list();
        assert_eq!(listed.len(), 1, "one name is one entry");
        assert_eq!(listed[0].file, "door.mp3");
        assert!(
            !root.join("door.wav").exists(),
            "the file the entry used to own must be removed, or one entry leaves two files"
        );
        assert_eq!(store.bytes_of(&listed[0]).unwrap(), b"second");
    }

    #[test]
    fn delete_reports_whether_there_was_something_to_delete() {
        let (_guard, store, root) = scratch("delete");
        let source_path = source(&root, "a.wav", b"a");
        store
            .add(
                &UserAssetFacts {
                    name: "Gone".to_owned(),
                    kind: AssetKind::SoundEffect,
                    summary: "".to_owned(),
                    licence: UserAssetLicence::default(),
                    attribution: "".to_owned(),
                    origin: "".to_owned(),
                    author: "".to_owned(),
                },
                &source_path,
            )
            .unwrap();
        assert!(store.delete("Gone").unwrap());
        assert!(store.list().is_empty());
        assert!(
            !root.join("gone.wav").exists(),
            "the bytes must go with the entry"
        );
        assert!(
            !store.delete("Gone").unwrap(),
            "deleting what is not there must say so rather than claim success"
        );
    }

    #[test]
    fn a_library_is_full_at_its_cap_and_a_replacement_still_lands() {
        let (_guard, store, root) = scratch("full");
        let source_path = source(&root, "a.wav", b"a");
        for index in 0..MAX_USER_ASSETS {
            // The cap is large, so the fixtures are made cheap: a name per slot,
            // and the same bytes each time.
            let name = format!("Slot {index}");
            std::fs::create_dir_all(&root).unwrap();
            let bytes = format!("bytes {index}");
            store
                .add_bytes(
                    &UserAssetFacts {
                        name: name.clone(),
                        kind: AssetKind::SoundEffect,
                        summary: "".to_owned(),
                        licence: UserAssetLicence::default(),
                        attribution: "".to_owned(),
                        origin: "".to_owned(),
                        author: "".to_owned(),
                    },
                    "a.wav",
                    bytes.as_bytes(),
                )
                .unwrap();
        }
        assert_eq!(store.list().len(), MAX_USER_ASSETS);
        let error = store
            .add(
                &UserAssetFacts {
                    name: "One more".to_owned(),
                    kind: AssetKind::SoundEffect,
                    summary: "".to_owned(),
                    licence: UserAssetLicence::default(),
                    attribution: "".to_owned(),
                    origin: "".to_owned(),
                    author: "".to_owned(),
                },
                &source_path,
            )
            .expect_err("a full library must refuse a new entry");
        assert_eq!(error, UserAssetError::Full);
        // Replacing an entry that is already there is still allowed: the cap is
        // on how many entries exist, not on how often one is edited.
        store
            .add_bytes(
                &UserAssetFacts {
                    name: "Slot 0".to_owned(),
                    kind: AssetKind::SoundEffect,
                    summary: "".to_owned(),
                    licence: UserAssetLicence::default(),
                    attribution: "".to_owned(),
                    origin: "".to_owned(),
                    author: "".to_owned(),
                },
                "a.wav",
                b"replaced",
            )
            .expect("a replacement does not grow the library");
        assert_eq!(store.list().len(), MAX_USER_ASSETS);
    }

    #[test]
    fn a_file_larger_than_the_library_takes_is_refused_before_it_is_copied() {
        let (_guard, store, _root) = scratch("large");
        let error = store
            .add_bytes(
                &UserAssetFacts {
                    name: "Huge".to_owned(),
                    kind: AssetKind::Model,
                    summary: "".to_owned(),
                    licence: UserAssetLicence::default(),
                    attribution: "".to_owned(),
                    origin: "".to_owned(),
                    author: "".to_owned(),
                },
                "huge.glb",
                &vec![0u8; MAX_USER_ASSET_BYTES as usize + 1],
            )
            .expect_err("a file beyond the cap cannot be stored");
        assert_eq!(error, UserAssetError::TooLarge);
        assert!(store.list().is_empty());
    }

    #[test]
    fn an_old_entry_without_a_licence_field_does_not_hide_the_ones_beside_it() {
        let (_guard, store, root) = scratch("stray");
        let source_path = source(&root, "a.wav", b"a");
        store
            .add(
                &UserAssetFacts {
                    name: "Good".to_owned(),
                    kind: AssetKind::SoundEffect,
                    summary: "".to_owned(),
                    licence: UserAssetLicence::default(),
                    attribution: "".to_owned(),
                    origin: "".to_owned(),
                    author: "".to_owned(),
                },
                &source_path,
            )
            .unwrap();
        // A manifest this build cannot read, and one it can but that names a
        // foreign schema: neither may empty the listing.
        std::fs::write(root.join("broken.json"), b"{ not json").unwrap();
        std::fs::write(
            root.join("foreign.json"),
            serde_json::json!({
                "schema": "or.user-asset/99",
                "version": 1,
                "name": "Foreign",
                "kind": "sound_effect",
                "summary": "",
                "licence": {
                    "name": "MIT",
                    "requires_attribution": false,
                    "allows_commercial_use": true,
                    "allows_derivatives": true,
                    "share_alike": false
                },
                "attribution": "",
                "origin": "",
                "author": "",
                "sha256": "",
                "bytes": 1,
                "file": "foreign.wav"
            })
            .to_string()
            .as_bytes(),
        )
        .unwrap();
        let listed = store.list();
        assert_eq!(listed.len(), 1, "one good entry must survive two bad files");
        assert_eq!(listed[0].name, "Good");
    }

    #[test]
    fn the_library_is_a_different_folder_from_the_preset_stores() {
        // Stores that shared a folder would list each other's files as entries
        // they cannot read, and a delete in one would eat the other's.
        assert_ne!(
            USER_ASSET_DIRECTORY,
            crate::transition_preset::TRANSITION_PRESET_DIRECTORY,
            "the asset library must not live in the preset folder"
        );
        assert_eq!(USER_ASSET_DIRECTORY, "assets");
    }

    /// A licence a person typed decides the four facts a shipping check reads.
    ///
    /// Both directions matter. A permissive-looking licence that silently closed
    /// commercial use would refuse work somebody is allowed to do; an unknown name
    /// that silently opened it would permit work somebody is not. And the name is
    /// kept verbatim in both cases, because the person typed it and a listing that
    /// renamed their licence would be lying about the terms.
    #[test]
    fn a_licence_name_decides_the_permissions_and_never_assumes_the_generous_answer() {
        let permissive = UserAssetLicence::from_name("cc by 4.0");
        assert_eq!(permissive.name, "cc by 4.0", "the name is kept as typed");
        assert!(permissive.requires_attribution);
        assert!(permissive.allows_a_paid_video());

        // Case and punctuation are not part of the name.
        let shouted = UserAssetLicence::from_name("CC-BY-SA-4.0");
        assert!(shouted.requires_attribution);
        assert!(shouted.allows_a_paid_video());
        assert!(
            shouted.share_alike,
            "share-alike is the whole point of that one"
        );

        let public = UserAssetLicence::from_name("CC0");
        assert!(!public.requires_attribution, "CC0 asks for nothing");
        assert!(public.allows_a_paid_video());
        assert!(!public.share_alike);

        let non_commercial = UserAssetLicence::from_name("CC BY-NC 4.0");
        assert!(non_commercial.requires_attribution);
        assert!(
            !non_commercial.allows_a_paid_video(),
            "non-commercial must close paid work, or the licence means nothing"
        );

        // The important one: an unknown name is not a licence to do as you like.
        let unknown = UserAssetLicence::from_name("Studio Licence v3");
        assert_eq!(unknown.name, "Studio Licence v3");
        assert!(!unknown.allows_commercial_use);
        assert!(!unknown.allows_derivatives);
        assert!(!unknown.allows_a_paid_video());
    }

    /// A blank name means "nobody stated one", which is not "All rights reserved".
    ///
    /// The two are different claims and only one of them was made. Writing the
    /// default would make a person's own look look like somebody else's licensed
    /// one, and would make every plan-made preset look reserved.
    #[test]
    fn a_blank_licence_is_empty_rather_than_reserved() {
        let blank = UserAssetLicence::from_name("   ");
        assert_eq!(
            blank.name, "",
            "a licence nobody stated names none, rather than naming a restriction"
        );
        assert!(!blank.name.eq(&UserAssetLicence::default().name));
    }
}
