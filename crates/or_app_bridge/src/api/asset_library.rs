//! The asset catalogue, as the library screen can draw it.
//!
//! `or_core::asset_catalog` landed with a decomposed licence, eight kinds, a
//! licence-answering search and three CLI verbs, and nothing in the app read it:
//! a person could only find out what ships by leaving the window. The bundled
//! content was already listed by `content_credits.dart` — as a hand-written
//! `const` list — so the app held a SECOND answer to a question the core already
//! answers, and the two could disagree without anything noticing.
//!
//! This exposes the catalogue itself: one entry point, the same search the CLI
//! runs, and views with owned strings because a bridge value cannot borrow.

use or_core::{AssetKind, AssetSearch, AssetView};

/// One asset entry as the library draws it.
///
/// Owned strings rather than the core's `&'static str` fields: a bridge value has
/// to outlive the call that produced it, and `AssetView` is borrowed by design.
#[derive(Clone, Debug, PartialEq)]
pub struct AssetEntryView {
    pub id: String,
    pub label: String,
    /// The kind's wire name, so the panel filters on the same spelling the CLI
    /// accepts rather than on a second vocabulary.
    pub kind: String,
    pub summary: String,
    pub tags: Vec<String>,
    pub licence: String,
    /// Whether a released video must print `attribution`.
    pub needs_credit: bool,
    /// Whether a paid video may use it.
    pub commercial_use: bool,
    /// Whether a modified version may be redistributed.
    pub derivatives: bool,
    /// Whether a derivative must carry the same licence.
    pub share_alike: bool,
    /// The credit line, or empty when none is required.
    pub attribution: String,
    pub origin: String,
    pub author: String,
    /// The content hash, or empty when the asset is generated rather than stored.
    pub sha256: String,
    pub bytes: u64,
    /// Whether this asset is produced by OR rather than fetched.
    pub generated: bool,
}

/// Which section of the library the person is looking at.
///
/// One section per kind the catalogue can hold, so a kind with no entries asks
/// for a section that draws its own empty sentence rather than vanishing.
pub struct AssetQuery {
    pub text: String,
    /// A kind's wire name, or empty for every kind.
    pub kind: String,
    /// Whether only assets a paid video may use are wanted.
    pub commercial_only: bool,
}

/// Every entry matching [query], in catalogue order.
///
/// A plain function rather than a host method: the catalogue is a `const` table,
/// so a query cannot fail and needs no project, no session and no file read. The
/// library screen can therefore draw before any project is open.
pub fn search_asset_library(query: AssetQuery) -> Vec<AssetEntryView> {
    let search = AssetSearch {
        query: Some(query.text).filter(|text| !text.trim().is_empty()),
        kind: parse_kind(&query.kind),
        commercial_only: query.commercial_only,
    };
    or_core::search_assets(&search)
        .into_iter()
        .map(|entry| entry.view())
        .map(entry_view)
        .collect()
}

/// One entry by id, for a detail card.
pub fn asset_library_entry(id: String) -> Option<AssetEntryView> {
    or_core::asset_entry(&id)
        .map(|entry| entry.view())
        .map(entry_view)
}

/// The credit line for the assets a release actually used.
///
/// Deduplicated, in the order asked for: a person reads credits in the order the
/// assets appear in their video, not alphabetically. An id the catalogue does not
/// hold is skipped rather than reported — the caller is naming assets it got from
/// this same catalogue, and a stale id should not empty the whole list.
pub fn asset_library_credits(ids: Vec<String>) -> Vec<String> {
    // The rule lives in `or_core` because the web surface answers the same question for
    // the page, and a licence read differently in a window and in the page it serves is
    // one legal fact stated twice.
    or_core::credit_lines(ids.iter().map(String::as_str))
}

/// The catalogue entry whose bytes a file is, given its digest and its length.
///
/// The licence question a relink asks is which entry the replacement bytes are,
/// and this is the only thing that can answer it: a file's name is whatever a
/// person typed and its folder is wherever they kept a copy. Both recorded facts
/// must agree — a digest alone would match a file whose length the catalogue
/// recorded wrong, and a length alone matches every file of that size.
///
/// `None` when no entry describes the bytes. A template records no digest because
/// it is a recipe rather than a file, so it matches nothing here — which is a
/// different answer from "the wrong bytes", and the reason this is not a bool.
pub fn catalogue_entry_for_digest(sha256: String, bytes: u64) -> Option<String> {
    let digest = sha256.trim().to_ascii_lowercase();
    if digest.is_empty() || bytes == 0 {
        return None;
    }
    or_core::ASSETS
        .iter()
        .find(|entry| {
            !entry.source.sha256.is_empty()
                && entry.source.bytes == bytes
                && entry.source.sha256 == digest
        })
        .map(|entry| entry.id.to_owned())
}

/// A catalogue entry whose recorded bytes a file on this machine actually is.
///
/// This mirrors the desktop's `catalogueEntryForFile`: only a file whose length
/// matches an entry with a recorded digest is read, and the digest then names
/// the entry. A Web relink can therefore state the same credit the desktop
/// would, without the browser needing a core or filesystem of its own.
#[derive(Clone, Debug, PartialEq)]
pub struct CatalogueMatchView {
    pub id: String,
    pub label: String,
}

/// Answers which catalogue entry a file's bytes are, using the host's own file
/// access and the catalogue's recorded length and digest. `None` when the file
/// cannot be read, no entry records its length, or its bytes are no catalogue
/// asset.
pub fn catalogue_match_for_file(path: String) -> Option<CatalogueMatchView> {
    let length = std::fs::metadata(&path).ok()?.len();
    if length == 0 {
        return None;
    }
    let candidates: Vec<AssetEntryView> = search_asset_library(AssetQuery {
        text: String::new(),
        kind: String::new(),
        commercial_only: false,
    })
    .into_iter()
    .filter(|entry| !entry.sha256.is_empty() && entry.bytes == length)
    .collect();
    if candidates.is_empty() {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    let digest = or_core::sha256_hex(&bytes);
    let id = catalogue_entry_for_digest(digest, length)?;
    let label = candidates
        .iter()
        .find(|entry| entry.id == id)
        .map(|entry| entry.label.clone())
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| id.clone());
    Some(CatalogueMatchView { id, label })
}

/// The licence question a shipping decision asks, in one sentence.
///
/// Answered from the decomposed fields rather than the label, which is what makes
/// it usable: "CC BY-NC 4.0" cannot be acted on, "may not be used in a paid video"
/// can.
pub fn asset_library_licence_summary(id: String) -> String {
    let Some(entry) = or_core::asset_entry(&id) else {
        return String::new();
    };
    let licence = entry.licence;
    let mut parts: Vec<String> = Vec::new();
    if licence.requires_attribution {
        parts.push("credit it".to_owned());
    } else {
        parts.push("no credit needed".to_owned());
    }
    parts.push(if licence.allows_commercial_use {
        "paid videos allowed".to_owned()
    } else {
        "paid videos not allowed".to_owned()
    });
    parts.push(if licence.allows_derivatives {
        "may be changed".to_owned()
    } else {
        "must not be changed".to_owned()
    });
    if licence.share_alike {
        parts.push("a changed copy keeps this licence".to_owned());
    }
    format!("{}: {}", licence.name, parts.join(" · "))
}

/// One asset's bytes, and whether they are the bytes the catalogue promised.
///
/// The catalogue records a digest for every asset this build synthesises, so the
/// renderer that produces the bytes can be asked to prove itself: `matches` is the
/// catalogue's verdict on its own renderer, and a `false` here is a build defect
/// rather than a user's problem. That check is the whole reason a generated asset
/// records a hash at all.
pub struct AssetBytesView {
    pub id: String,
    /// The complete file, ready to write: a 16-bit mono WAV for a sound.
    pub bytes: Vec<u8>,
    /// The digest of `bytes`, lowercase hex.
    pub sha256: String,
    /// The digest the catalogue records, or empty when the entry describes no file.
    pub recorded_sha256: String,
    /// `Some(true)` when the bytes are the ones the catalogue describes,
    /// `Some(false)` when they are not, `None` when the entry describes no file.
    pub matches: Option<bool>,
    /// The file name a caller should use, so two writers agree on one spelling.
    pub file_name: String,
}

/// Renders one generated asset, or `None` for an asset this build does not produce.
///
/// Sounds are the assets with bytes today. A template is a recipe the editor
/// applies, so asking it for a file returns `None` rather than an empty one: "this
/// entry has no file" and "the file is empty" are different answers.
pub fn render_asset_bytes(id: String) -> Option<AssetBytesView> {
    let entry = or_core::asset_entry(&id)?;
    let bytes = or_audio::sfx::render_wav_by_id(&id)?;
    let sha256 = or_core::sha256_hex(&bytes);
    let matches = entry.digest_matches(&bytes);
    Some(AssetBytesView {
        id: id.clone(),
        file_name: format!("{id}.wav"),
        bytes,
        sha256,
        recorded_sha256: entry.source.sha256.to_owned(),
        matches,
    })
}

fn entry_view(view: AssetView) -> AssetEntryView {
    AssetEntryView {
        id: view.id.to_owned(),
        label: view.label.to_owned(),
        kind: view.kind.wire_name().to_owned(),
        summary: view.summary.to_owned(),
        tags: view.tags.iter().map(|tag| (*tag).to_owned()).collect(),
        licence: view.licence.to_owned(),
        needs_credit: view.needs_credit,
        commercial_use: view.commercial_use,
        derivatives: view.derivatives,
        share_alike: view.share_alike,
        attribution: view.attribution.to_owned(),
        origin: view.origin.to_owned(),
        author: view.author.to_owned(),
        sha256: view.sha256.to_owned(),
        bytes: view.bytes,
        generated: view.generated,
    }
}

/// A kind from its wire name, or `None` for "every kind".
///
/// An unknown name filters NOTHING rather than everything: a stale spelling in a
/// saved query should show the library, not an empty one the person cannot
/// explain.
fn parse_kind(name: &str) -> Option<AssetKind> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return None;
    }
    AssetKind::ALL
        .into_iter()
        .find(|kind| kind.wire_name() == trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(text: &str, kind: &str, commercial_only: bool) -> AssetQuery {
        AssetQuery {
            text: text.to_owned(),
            kind: kind.to_owned(),
            commercial_only,
        }
    }

    #[test]
    fn an_empty_query_lists_the_whole_catalogue() {
        assert_eq!(search_asset_library(query("", "", false)).len(), 9);
    }

    #[test]
    fn a_query_narrows_the_list_without_hiding_what_it_finds() {
        let found = search_asset_library(query("whoosh", "", false));
        assert!(
            found.iter().any(|entry| entry.id == "or-sfx-whoosh"),
            "the query must find the asset it names: {found:?}"
        );
        assert!(
            found.len() < search_asset_library(query("", "", false)).len(),
            "the query must narrow the catalogue, not return all of it"
        );
    }

    #[test]
    fn a_kind_filter_keeps_only_that_kind_and_an_unknown_one_filters_nothing() {
        let templates = search_asset_library(query("", "template", false));
        assert_eq!(templates.len(), 2);
        assert!(templates.iter().all(|entry| entry.kind == "template"));
        // A kind nobody spells that way must not empty the library.
        assert_eq!(
            search_asset_library(query("", "templatez", false)).len(),
            9,
            "an unknown kind narrows nothing rather than everything"
        );
    }

    #[test]
    fn every_kind_a_section_can_ask_for_has_a_wire_name_the_query_accepts() {
        for kind in AssetKind::ALL {
            let name = kind.wire_name();
            assert_eq!(parse_kind(name), Some(kind));
        }
        assert_eq!(parse_kind(""), None);
    }

    #[test]
    fn a_licence_summary_says_what_a_shipping_decision_needs() {
        let summary = asset_library_licence_summary("or-sfx-tick".to_owned());
        assert!(summary.contains("paid videos allowed"), "{summary}");
        assert!(summary.contains("may be changed"), "{summary}");
    }

    #[test]
    fn credits_name_each_asset_once_and_skip_an_id_that_is_gone() {
        // Asking for the same asset twice is what happens when two clips use it,
        // and a credit block that printed it twice would look like two assets.
        let once = asset_library_credits(vec!["or-sfx-tick".to_owned()]);
        assert_eq!(once.len(), 1, "the bundled tick carries one credit line");
        let twice = asset_library_credits(vec!["or-sfx-tick".to_owned(), "or-sfx-tick".to_owned()]);
        assert_eq!(twice, once, "the same line must not be printed twice");
        // A stale id is skipped rather than emptying the list: the credit for the
        // asset that IS there still has to be printed.
        let mixed =
            asset_library_credits(vec!["no-such-asset".to_owned(), "or-sfx-tick".to_owned()]);
        assert_eq!(mixed, once);
        assert!(asset_library_credits(Vec::new()).is_empty());
    }

    #[test]
    fn a_generated_sound_renders_bytes_that_match_its_recorded_digest() {
        let rendered = render_asset_bytes("or-sfx-tick".to_owned()).expect("the tick is generated");
        assert_eq!(&rendered.bytes[0..4], b"RIFF");
        assert_eq!(rendered.file_name, "or-sfx-tick.wav");
        assert_eq!(rendered.sha256, rendered.recorded_sha256);
        assert_eq!(
            rendered.matches,
            Some(true),
            "a renderer must reproduce the bytes its own catalogue describes"
        );
    }

    #[test]
    fn every_sound_entry_renders_and_every_template_refuses() {
        for entry in or_core::ASSETS {
            let rendered = render_asset_bytes(entry.id.to_owned());
            match entry.kind {
                or_core::AssetKind::SoundEffect => {
                    let rendered = rendered
                        .unwrap_or_else(|| panic!("{} is a sound, so it must render", entry.id));
                    assert_eq!(
                        rendered.matches,
                        Some(true),
                        "{} renders bytes the catalogue does not describe",
                        entry.id
                    );
                }
                _ => assert!(
                    rendered.is_none(),
                    "{} describes no file, so it must not render one",
                    entry.id
                ),
            }
        }
        assert!(render_asset_bytes("no-such-asset".to_owned()).is_none());
    }

    #[test]
    fn a_digest_names_the_entry_it_is_and_nothing_else() {
        let tick = or_core::asset_entry("or-sfx-tick").expect("the tick is bundled");
        let named = catalogue_entry_for_digest(tick.source.sha256.to_owned(), tick.source.bytes);
        assert_eq!(named.as_deref(), Some("or-sfx-tick"));
        // The same digest with the wrong length is not that entry: the catalogue
        // records both facts, so a caller that checks both is asking its question.
        assert_eq!(
            catalogue_entry_for_digest(tick.source.sha256.to_owned(), tick.source.bytes + 1),
            None
        );
        // An uppercase spelling is the same bytes, and a person pasting a digest
        // out of `sha256sum` should not have to know which case the catalogue uses.
        assert_eq!(
            catalogue_entry_for_digest(tick.source.sha256.to_uppercase(), tick.source.bytes)
                .as_deref(),
            Some("or-sfx-tick")
        );
        // A template records no digest, so no file is its bytes.
        let template = or_core::asset_entry("or-template-lower-third").expect("bundled");
        assert_eq!(template.source.sha256, "");
        assert_eq!(catalogue_entry_for_digest(String::new(), 0), None);
        assert_eq!(catalogue_entry_for_digest("00".repeat(32), 5804), None);
    }

    #[test]
    fn an_entry_carries_the_fields_the_panel_draws() {
        let entry = asset_library_entry("or-template-lower-third".to_owned())
            .expect("the bundled lower third is in the catalogue");
        assert_eq!(entry.kind, "template");
        assert!(!entry.label.is_empty());
        assert!(!entry.tags.is_empty());
        assert!(entry.commercial_use);
        assert!(asset_library_entry("no-such-asset".to_owned()).is_none());
    }
}
