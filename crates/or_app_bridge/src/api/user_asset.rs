//! The person's own asset library, as the library screen can draw it.
//!
//! `or_core::user_asset` stores entries under a folder and copies their bytes
//! beside their manifests. This exposes the same store to the app: add a file,
//! list what is there, read an entry back, verify the copy, remove one.
//!
//! Every function takes a `root` rather than reading `OR_ASSET_ROOT` itself, for
//! the reason the motion library does the same: a test and a portable install
//! both need to point one call somewhere else, and a store resolved from the
//! environment inside the call cannot be pointed anywhere.
//!
//! ## What this deliberately does not do
//!
//! It does not download. A build that fetched content on its own would be making
//! a licensing decision for the person using it, and row 113's "no download" is
//! a decision rather than a gap. It does not scan a disk either: an entry exists
//! because somebody added it.

use or_core::{
    AssetKind, UserAsset, UserAssetError, UserAssetFacts, UserAssetLicence, UserAssetStore,
};

/// One entry in the person's library, as the panel draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct UserAssetView {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub summary: String,
    pub licence: String,
    pub needs_credit: bool,
    pub commercial_use: bool,
    pub derivatives: bool,
    pub share_alike: bool,
    pub attribution: String,
    pub origin: String,
    pub author: String,
    pub sha256: String,
    pub bytes: u64,
    /// The stored file's name, so a surface can say which file it is looking at.
    pub file: String,
    /// Whether the stored bytes are still the ones that were added.
    pub state: String,
    /// What is wrong with the entry, or empty when nothing is.
    pub state_message: String,
}

/// The answer to an add, so a surface can tell a refusal from a success.
#[derive(Clone, Debug, PartialEq)]
pub struct UserAssetResult {
    pub succeeded: bool,
    pub error_code: String,
    pub message: String,
    /// The entry, or an empty view when nothing was added.
    pub asset: Option<UserAssetView>,
}

impl UserAssetResult {
    fn ok(asset: UserAssetView) -> Self {
        Self {
            succeeded: true,
            error_code: String::new(),
            message: String::new(),
            asset: Some(asset),
        }
    }

    fn refused(error: UserAssetError) -> Self {
        Self {
            succeeded: false,
            error_code: error.code().to_owned(),
            message: error.message().to_owned(),
            asset: None,
        }
    }
}

/// The licence a person states when adding a file.
///
/// The same four facts the bundled catalogue decomposes a label into, because the
/// question a shipping decision asks is the same one whether the file shipped with
/// the app or was added by hand.
#[derive(Clone, Debug, PartialEq)]
pub struct UserAssetLicenceInput {
    pub name: String,
    pub requires_attribution: bool,
    pub allows_commercial_use: bool,
    pub allows_derivatives: bool,
    pub share_alike: bool,
}

/// Every entry in the library at [root], sorted by name.
///
/// A `state` per entry rather than a separate verify pass: the panel draws a row
/// and must say whether its file is still there, and a caller that had to verify
/// each entry itself would either forget or read every file twice.
pub fn user_asset_library(root: String) -> Vec<UserAssetView> {
    let store = UserAssetStore::at(root);
    store
        .list()
        .into_iter()
        .map(|asset| view_of(&store, &asset))
        .collect()
}

/// One entry by name or slug, for a detail card.
pub fn user_asset_entry(root: String, id: String) -> Option<UserAssetView> {
    let store = UserAssetStore::at(root);
    store.get(&id).map(|asset| view_of(&store, &asset))
}

/// Adds a file from disk to the library.
///
/// The bytes are COPIED, and the digest recorded is of the copy, so the entry owns
/// what it describes: a path into somebody's Downloads folder would go quiet the
/// first time they tidied up.
#[allow(clippy::too_many_arguments)]
pub fn add_user_asset(
    root: String,
    path: String,
    name: String,
    kind: String,
    summary: String,
    licence: UserAssetLicenceInput,
    attribution: String,
    origin: String,
    author: String,
) -> UserAssetResult {
    let Some(kind) = parse_asset_kind(&kind) else {
        return UserAssetResult::refused(UserAssetError::UnknownKind);
    };
    let store = UserAssetStore::at(root);
    let facts = UserAssetFacts {
        name,
        kind,
        summary,
        licence: licence_of(licence),
        attribution,
        origin,
        author,
    };
    match store.add(&facts, std::path::Path::new(&path)) {
        Ok(asset) => UserAssetResult::ok(view_of(&store, &asset)),
        Err(error) => UserAssetResult::refused(error),
    }
}

/// Adds bytes a caller already holds, such as a sound rendered by the editor.
#[allow(clippy::too_many_arguments)]
pub fn add_user_asset_bytes(
    root: String,
    file_name: String,
    bytes: Vec<u8>,
    name: String,
    kind: String,
    summary: String,
    licence: UserAssetLicenceInput,
    attribution: String,
    origin: String,
    author: String,
) -> UserAssetResult {
    let Some(kind) = parse_asset_kind(&kind) else {
        return UserAssetResult::refused(UserAssetError::UnknownKind);
    };
    let store = UserAssetStore::at(root);
    let facts = UserAssetFacts {
        name,
        kind,
        summary,
        licence: licence_of(licence),
        attribution,
        origin,
        author,
    };
    match store.add_bytes(&facts, &file_name, &bytes) {
        Ok(asset) => UserAssetResult::ok(view_of(&store, &asset)),
        Err(error) => UserAssetResult::refused(error),
    }
}

/// The bytes an entry owns, ready to write into a project or a media item.
///
/// `None` when the entry is gone or its file cannot be read, which is a different
/// answer from "the file is empty" — and both are different from "no such entry".
pub fn user_asset_bytes(root: String, id: String) -> Option<Vec<u8>> {
    let store = UserAssetStore::at(root);
    let asset = store.get(&id)?;
    store.bytes_of(&asset)
}

/// Removes an entry and the file it owns.
///
/// `succeeded` with `removed: false` means there was nothing by that name, which
/// is an answer rather than a failure: a caller deleting twice must not be told
/// the second call broke.
pub fn delete_user_asset(root: String, id: String) -> UserAssetResult {
    let store = UserAssetStore::at(root);
    match store.delete(&id) {
        Ok(removed) => UserAssetResult {
            succeeded: true,
            error_code: String::new(),
            message: if removed {
                String::new()
            } else {
                format!("No asset named {id} is in the library.")
            },
            asset: None,
        },
        Err(error) => UserAssetResult::refused(error),
    }
}

/// Where the library lives, so a surface can show a person the folder.
pub fn user_asset_library_root() -> String {
    or_core::user_asset_root().to_string_lossy().into_owned()
}

/// Every credit line the library's entries require, deduplicated.
///
/// Ordered by name like the listing, so two runs of the same library produce the
/// same credits block: a credits list that reordered itself between exports would
/// be a diff nobody asked for.
pub fn user_asset_credits(root: String) -> Vec<String> {
    let store = UserAssetStore::at(root);
    let mut lines: Vec<String> = Vec::new();
    for asset in store.list() {
        let Some(line) = asset.attribution_line() else {
            continue;
        };
        if !lines.iter().any(|existing| existing == line) {
            lines.push(line.to_owned());
        }
    }
    lines
}

fn view_of(store: &UserAssetStore, asset: &UserAsset) -> UserAssetView {
    let state = store.verify(asset);
    UserAssetView {
        id: asset.slug(),
        label: asset.name.clone(),
        kind: asset.kind.wire_name().to_owned(),
        summary: asset.summary.clone(),
        licence: asset.licence.name.clone(),
        needs_credit: asset.licence.requires_attribution,
        commercial_use: asset.licence.allows_commercial_use,
        derivatives: asset.licence.allows_derivatives,
        share_alike: asset.licence.share_alike,
        attribution: asset.attribution.clone(),
        origin: asset.origin.clone(),
        author: asset.author.clone(),
        sha256: asset.sha256.clone(),
        bytes: asset.bytes,
        file: asset.file.clone(),
        state: state.wire_name().to_owned(),
        state_message: state.message().to_owned(),
    }
}

fn licence_of(input: UserAssetLicenceInput) -> UserAssetLicence {
    UserAssetLicence {
        name: if input.name.trim().is_empty() {
            // An entry with a blank licence name would read as "no licence",
            // which is not a licence anybody granted. The store's default is the
            // honest one: everything reserved until the person says otherwise.
            UserAssetLicence::default().name
        } else {
            input.name
        },
        requires_attribution: input.requires_attribution,
        allows_commercial_use: input.allows_commercial_use,
        allows_derivatives: input.allows_derivatives,
        share_alike: input.share_alike,
    }
}

/// A kind from its wire name, or `None` for a name this build does not hold.
///
/// Unlike the catalogue's search filter — where an unknown name filters NOTHING
/// so a stale query still shows the library — an unknown kind on an ADD is a
/// refusal: storing an entry under a kind nobody can filter for would hide it.
fn parse_asset_kind(name: &str) -> Option<AssetKind> {
    let trimmed = name.trim();
    AssetKind::ALL
        .into_iter()
        .find(|kind| kind.wire_name() == trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A library root that removes itself.
    ///
    /// It used to be a path this module built and never removed, which is how 543
    /// `or-*` directories accumulated in this host's 7.7 GB `/tmp` tmpfs and
    /// eventually failed `cargo expand` with `No space left on device`. `Scratch`
    /// removes the root on the way out, including when a lane panics.
    fn scratch(name: &str) -> or_scratch::Scratch {
        or_scratch::Scratch::new(name)
    }

    fn mit() -> UserAssetLicenceInput {
        UserAssetLicenceInput {
            name: "MIT".to_owned(),
            requires_attribution: true,
            allows_commercial_use: true,
            allows_derivatives: true,
            share_alike: false,
        }
    }

    fn add_bytes(root: &str, name: &str) -> UserAssetView {
        let result = add_user_asset_bytes(
            root.to_owned(),
            "knock.wav".to_owned(),
            b"RIFF....WAVE".to_vec(),
            name.to_owned(),
            "sound_effect".to_owned(),
            "A knock.".to_owned(),
            mit(),
            "Knock by Sam.".to_owned(),
            "recorded".to_owned(),
            "Sam".to_owned(),
        );
        assert!(
            result.succeeded,
            "adding must succeed: {} {}",
            result.error_code, result.message
        );
        result
            .asset
            .expect("a successful add answers with the entry")
    }

    #[test]
    fn a_file_added_through_the_bridge_is_listed_with_its_state_and_its_credit() {
        let guard = scratch("adds");
        let root = guard.path().to_string_lossy().into_owned();
        let added = add_bytes(&root, "Front door knock");
        assert_eq!(added.id, "front-door-knock");
        assert_eq!(added.kind, "sound_effect");
        assert_eq!(added.state, "intact");
        assert!(added.state_message.is_empty(), "a good entry says nothing");
        assert!(added.needs_credit && added.commercial_use);
        let listed = user_asset_library(root.clone());
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].label, "Front door knock");
        assert_eq!(
            user_asset_credits(root.clone()),
            vec!["Knock by Sam.".to_owned()],
            "the credit a licence requires must reach the credits list"
        );
        // Read back by the id the bridge itself answers, so a caller never has to
        // guess how a name became a slug.
        let entry = user_asset_entry(root.clone(), added.id.clone()).expect("the entry is there");
        assert_eq!(entry.label, "Front door knock");
        assert_eq!(
            user_asset_bytes(root, added.id),
            Some(b"RIFF....WAVE".to_vec())
        );
    }

    /// Two entries can carry ONE credit line, and the credits block must say it
    /// once.
    ///
    /// The bundled catalogue dedups for the same reason: a video that used three
    /// sounds from one library would otherwise print the same sentence three
    /// times, and a person reading the credits would think they owed three
    /// credits.
    #[test]
    fn one_credit_line_shared_by_two_entries_is_printed_once() {
        let guard = scratch("dedup");
        let root = guard.path().to_string_lossy().into_owned();
        for name in ["First knock", "Second knock"] {
            let result = add_user_asset_bytes(
                root.clone(),
                "knock.wav".to_owned(),
                b"RIFF....WAVE".to_vec(),
                name.to_owned(),
                "sound_effect".to_owned(),
                String::new(),
                mit(),
                "Knock by Sam.".to_owned(),
                String::new(),
                "Sam".to_owned(),
            );
            assert!(result.succeeded, "{}", result.message);
        }
        assert_eq!(user_asset_library(root.clone()).len(), 2);
        assert_eq!(
            user_asset_credits(root),
            vec!["Knock by Sam.".to_owned()],
            "one sentence owed once, however many entries use it"
        );
    }

    #[test]
    fn a_refusal_says_which_rule_it_broke_rather_than_succeeding_quietly() {
        let guard = scratch("refusals");
        let root = guard.path().to_string_lossy().into_owned();
        let result = add_user_asset_bytes(
            root.clone(),
            "no-extension".to_owned(),
            b"bytes".to_vec(),
            "Mystery".to_owned(),
            "image".to_owned(),
            String::new(),
            mit(),
            String::new(),
            String::new(),
            String::new(),
        );
        assert!(!result.succeeded);
        assert_eq!(result.error_code, "ASSET_INVALID_FILE");
        assert!(!result.message.is_empty(), "a refusal must say something");
        assert!(
            user_asset_library(root.clone()).is_empty(),
            "a refused add must leave nothing behind"
        );
        // An unknown kind is a refusal, not a silent default: an entry stored
        // under a kind nobody can filter for is an entry nobody finds.
        let unknown = add_user_asset_bytes(
            root,
            "a.wav".to_owned(),
            b"bytes".to_vec(),
            "Odd".to_owned(),
            "hologram".to_owned(),
            String::new(),
            mit(),
            String::new(),
            String::new(),
            String::new(),
        );
        assert!(!unknown.succeeded);
        assert_eq!(
            unknown.error_code, "ASSET_UNKNOWN_KIND",
            "an unknown kind must be refused as a kind, not as a file name: the two mistakes need different answers"
        );
        assert!(
            unknown.message.contains("sound_effect"),
            "the refusal must name the kinds a person can use"
        );
    }

    #[test]
    fn a_blank_licence_name_reads_as_reserved_rather_than_as_no_licence() {
        let guard = scratch("blank-licence");
        let root = guard.path().to_string_lossy().into_owned();
        let result = add_user_asset_bytes(
            root,
            "bed.wav".to_owned(),
            b"abc".to_vec(),
            "Bed".to_owned(),
            "music".to_owned(),
            String::new(),
            UserAssetLicenceInput {
                name: String::new(),
                requires_attribution: false,
                allows_commercial_use: false,
                allows_derivatives: false,
                share_alike: false,
            },
            String::new(),
            String::new(),
            String::new(),
        );
        let asset = result.asset.expect("the add itself must succeed");
        assert_eq!(
            asset.licence, "All rights reserved",
            "a blank licence is not a grant of anything"
        );
        assert!(!asset.commercial_use);
    }

    #[test]
    fn a_deleted_entry_is_deleted_and_deleting_it_twice_is_an_answer() {
        let guard = scratch("delete");
        let root = guard.path().to_string_lossy().into_owned();
        let added = add_bytes(&root, "Gone");
        let first = delete_user_asset(root.clone(), added.id.clone());
        assert!(first.succeeded);
        assert!(first.message.is_empty(), "a real delete needs no excuse");
        assert!(user_asset_library(root.clone()).is_empty());
        let second = delete_user_asset(root, added.id);
        assert!(second.succeeded, "the second delete broke nothing");
        assert!(
            !second.message.is_empty(),
            "and it must say there was nothing to delete"
        );
    }

    #[test]
    fn a_file_edited_behind_the_entry_is_reported_in_the_listing() {
        let guard = scratch("changed");
        let root = guard.path().to_string_lossy().into_owned();
        let added = add_bytes(&root, "Edited");
        std::fs::write(
            std::path::Path::new(&root).join(&added.file),
            b"something else",
        )
        .unwrap();
        let listed = user_asset_library(root);
        assert_eq!(listed.len(), 1);
        assert_eq!(
            listed[0].state, "changed",
            "a listing that said intact would let a licence line describe a file it no longer does"
        );
        assert!(
            listed[0]
                .state_message
                .contains("not the one that was added")
        );
    }

    #[test]
    fn adding_a_file_from_disk_copies_it_so_the_source_can_go_away() {
        let guard = scratch("from-disk");
        let root = guard.path().to_string_lossy().into_owned();
        let source = std::env::temp_dir().join(format!(
            "or-user-asset-source-{}-{}.wav",
            std::process::id(),
            "disk"
        ));
        std::fs::write(&source, b"RIFFdisk").unwrap();
        let result = add_user_asset(
            root.clone(),
            source.to_string_lossy().into_owned(),
            "From disk".to_owned(),
            "sound_effect".to_owned(),
            String::new(),
            mit(),
            String::new(),
            String::new(),
            String::new(),
        );
        assert!(result.succeeded, "{}", result.message);
        std::fs::remove_file(&source).unwrap();
        let listed = user_asset_library(root.clone());
        assert_eq!(listed[0].state, "intact", "the library owns its own copy");
        assert_eq!(
            user_asset_bytes(root, listed[0].id.clone()),
            Some(b"RIFFdisk".to_vec())
        );
    }
}
