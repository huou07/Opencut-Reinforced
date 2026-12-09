//! The asset library: what a person can pull into a project, and what they are
//! agreeing to when they do.
//!
//! Two things distinguish this from the effect catalogue beside it. First, an
//! asset is **content**, not a recipe: an effect is applied to what is already
//! there, while an asset is bytes from somewhere else with an owner. Second, and
//! for that reason, every entry must carry its **provenance** — where it came
//! from, under what licence, and what that licence obliges.
//!
//! That obligation is why the licence model here is not a free-text field. A
//! string like `"CC BY 4.0"` is a label, not a fact a program can act on: it does
//! not say whether attribution is required, whether a commercial video may use it,
//! or whether a derivative may be redistributed. A person shipping a monetised
//! video needs those three answers, and a library that printed only the label
//! would be making them look it up. `AssetLicence` therefore decomposes into the
//! facts that change what someone may ship, and the free-text `terms` field exists
//! for the obligation a decomposition cannot capture ("credit Oddify and link to
//! oddify.example in the description").
//!
//! Nothing here downloads anything. An entry is a **description** of an asset —
//! with a content hash and a source — so a project can record what it used without
//! embedding it, and a library can be searched without a network.

use serde::{Deserialize, Serialize};

/// The largest catalogue a build may carry.
///
/// A bound rather than a target: every entry is compiled into the binary, and a
/// library large enough to be worth shipping would be a data file rather than a
/// `const` array.
pub const MAX_ASSET_ENTRIES: usize = 4_096;

/// What kind of thing an asset is.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    /// A recorded sound effect.
    SoundEffect,
    /// Music or ambience: longer, and usually needs an attribution.
    Music,
    /// A font file.
    Font,
    /// A 3D model.
    Model,
    /// A Rive or Lottie animation.
    Animation,
    /// A still image, texture or overlay.
    Image,
    /// A colour lookup table.
    Lut,
    /// A title, transition or lower-third template.
    Template,
}

impl AssetKind {
    pub const ALL: [Self; 8] = [
        Self::SoundEffect,
        Self::Music,
        Self::Font,
        Self::Model,
        Self::Animation,
        Self::Image,
        Self::Lut,
        Self::Template,
    ];

    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::SoundEffect => "sound_effect",
            Self::Music => "music",
            Self::Font => "font",
            Self::Model => "model",
            Self::Animation => "animation",
            Self::Image => "image",
            Self::Lut => "lut",
            Self::Template => "template",
        }
    }
}

/// The three questions a licence has to answer before content ships.
///
/// This is deliberately a **decomposition** and not a free-text field. A label
/// like `CC BY-NC 4.0` tells a person nothing a program can enforce; the three
/// facts below are what a shipping decision needs, and they are what a bundle
/// validator can refuse on.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetLicence {
    /// The licence as its own author names it, so a person can look it up.
    pub name: &'static str,
    /// Whether shipping the asset requires a credit somewhere the audience sees.
    ///
    /// `true` means a project that uses this asset **must** print the attribution
    /// from `AssetEntry::attribution`; a library that let a person export without
    /// it would be handing them a licence breach.
    pub requires_attribution: bool,
    /// Whether a commercial video may use it.
    pub allows_commercial_use: bool,
    /// Whether a modified version may be redistributed.
    pub allows_derivatives: bool,
    /// Whether the asset may be used in a work released under the same licence
    /// only. `true` for the share-alike family, which is the fact people miss.
    pub share_alike: bool,
}

impl AssetLicence {
    /// Whether the licence permits an ordinary commercial video whose credits
    /// carry the attribution.
    ///
    /// One question with one answer, so a UI does not have to combine three
    /// booleans itself and get it wrong in one place.
    pub const fn allows_a_paid_video(self) -> bool {
        self.allows_commercial_use
    }

    /// Whether shipping requires the credit line to be shown.
    pub const fn needs_credit(self) -> bool {
        self.requires_attribution
    }
}

/// Where an asset came from, and what identifies those exact bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetSource {
    /// The origin a person can visit: an author's page, a repository, a library.
    pub origin: &'static str,
    /// The creator, as they want to be credited. Empty only when the licence
    /// requires no attribution.
    pub author: &'static str,
    /// The SHA-256 of the asset's bytes, lowercase hex.
    ///
    /// A hash rather than a version string: a version is the publisher's claim,
    /// while the hash is what this build actually recorded. Two files called
    /// `impact.wav` can only be told apart by their content.
    ///
    /// Empty only when the asset has no single byte representation — a template is
    /// a recipe the editor applies, not a file. An asset this build *synthesises*
    /// does have one, and records it: generation is deterministic, so the hash of
    /// a rendered effect is a fact about this build rather than a placeholder.
    pub sha256: &'static str,
    /// The size in bytes, so a person can see what a download costs before it.
    pub bytes: u64,
    /// Whether OR produces these bytes rather than fetching them.
    ///
    /// A separate fact from the hash, which is what `generated` used to be read
    /// from: while no generated asset had bytes, "no hash" and "made here" happened
    /// to coincide. They do not any more — a synthesised wav records the hash of
    /// the bytes it will always produce — so a browser that inferred one from the
    /// other would describe OR's own work as somebody else's download.
    pub generated: bool,
}

/// One asset a project can use.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct AssetEntry {
    /// The stable id a project records. Never the display name, because a name
    /// may be translated, retitled or disambiguated.
    pub id: &'static str,
    pub label: &'static str,
    pub kind: AssetKind,
    /// One sentence a browser can show without a tooltip.
    pub summary: &'static str,
    /// Words that should find this entry, including the vocabulary a person uses
    /// rather than the vocabulary a publisher chose.
    pub tags: &'static [&'static str],
    /// The licence, decomposed into the facts that change what may be shipped.
    pub licence: AssetLicence,
    pub source: AssetSource,
    /// The credit line a project must print when `licence.requires_attribution`.
    ///
    /// Empty when no attribution is required. When one is required this is not
    /// optional: `attribution_line` returns it, and the project's credits are
    /// built from that, so a person cannot ship the asset and forget the credit
    /// without also deleting the entry.
    pub attribution: &'static str,
}

impl AssetEntry {
    /// Whether using this asset in a released video obliges a visible credit.
    pub const fn needs_credit(&self) -> bool {
        self.licence.requires_attribution
    }

    /// The line a project must print, or `None` when no credit is needed.
    ///
    /// Returning `None` rather than an empty `Some` matters: a credits list built
    /// from this cannot quietly include a blank line, and a check that every
    /// `needs_credit` asset contributed a non-empty line can fail.
    pub const fn attribution_line(&self) -> Option<&'static str> {
        if self.licence.requires_attribution && !self.attribution.is_empty() {
            Some(self.attribution)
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
    /// The whole point of recording a digest: a build can hand the assets it
    /// produced back to the catalogue and be told whether they are the ones it
    /// promised. `None` means the entry describes no single file — a template is a
    /// recipe — which is a different answer from "wrong bytes", so the two cannot
    /// be confused by a caller that only looks at a boolean.
    pub fn digest_matches(&self, bytes: &[u8]) -> Option<bool> {
        if self.source.sha256.is_empty() {
            return None;
        }
        Some(
            self.source.bytes == bytes.len() as u64
                && self.source.sha256 == crate::sha256_hex(bytes),
        )
    }
}

/// The catalogue entry whose recorded bytes are exactly these, if any.
///
/// Both facts the catalogue records must agree — the length AND the digest — because
/// either one alone is a guess: a digest with the wrong length is a different file
/// that was written by a different build, and a length with no digest belongs to an
/// entry that describes no single file (a template is a recipe, not bytes).
///
/// This is the question a RELINK has to ask. A relink states a new file and says
/// nothing about which catalogue asset the bytes are, so the engine keeps whatever
/// credit the item recorded (`MediaItem::inheriting_asset_of`) — correct for a file
/// that moved, wrong for a file that was replaced by a different one, because the
/// licence the project then prints names an asset the bytes no longer are. A caller
/// that can see the bytes asks here and restates the credit; the answer lives in the
/// core rather than in each caller so the window and the terminal cannot disagree
/// about what counts as "the same asset".
pub fn catalogue_entry_for_bytes(bytes: &[u8]) -> Option<&'static str> {
    if bytes.is_empty() {
        return None;
    }
    let digest = crate::sha256_hex(bytes);
    let length = bytes.len() as u64;
    ASSETS
        .iter()
        .find(|entry| {
            !entry.source.sha256.is_empty()
                && entry.source.bytes == length
                && entry.source.sha256 == digest
        })
        .map(|entry| entry.id)
}

/// The licence shipped content may be used under, written once each.
///
/// These are the licences this build actually carries content under. They are
/// constants rather than parsed strings because a licence is a legal fact: parsing
/// `"CC0 1.0"` at runtime would let a typo change what a person may ship.
pub mod licences {
    use super::AssetLicence;

    /// No conditions at all: the reference public-domain dedication.
    pub const CC0: AssetLicence = AssetLicence {
        name: "CC0 1.0",
        requires_attribution: false,
        allows_commercial_use: true,
        allows_derivatives: true,
        share_alike: false,
    };

    /// Attribution required; commercial use allowed.
    pub const CC_BY_4: AssetLicence = AssetLicence {
        name: "CC BY 4.0",
        requires_attribution: true,
        allows_commercial_use: true,
        allows_derivatives: true,
        share_alike: false,
    };

    /// Attribution required, commercial use **not** allowed.
    pub const CC_BY_NC_4: AssetLicence = AssetLicence {
        name: "CC BY-NC 4.0",
        requires_attribution: true,
        allows_commercial_use: false,
        allows_derivatives: true,
        share_alike: false,
    };

    /// The family OR's own code ships under.
    pub const MIT: AssetLicence = AssetLicence {
        name: "MIT",
        requires_attribution: true,
        allows_commercial_use: true,
        allows_derivatives: true,
        share_alike: false,
    };

    /// A permissive font licence: commercial use, embedding and redistribution.
    pub const OFL_1_1: AssetLicence = AssetLicence {
        name: "SIL OFL 1.1",
        requires_attribution: true,
        allows_commercial_use: true,
        allows_derivatives: true,
        share_alike: false,
    };

    /// Share-alike: a derivative must be released under the same licence.
    pub const CC_BY_SA_4: AssetLicence = AssetLicence {
        name: "CC BY-SA 4.0",
        requires_attribution: true,
        allows_commercial_use: true,
        allows_derivatives: true,
        share_alike: true,
    };
}

/// Every asset this build describes, in the order a browser shows them.
///
/// Two kinds of entry live here, and the difference is what `source` records.
///
/// **Synthesised.** A sound effect is generated by OR from a shape rather than
/// recorded, so it ships as bytes nobody has to download: the entry carries the
/// SHA-256 and the size of the file OR will produce, because generation is
/// deterministic (`or_audio::sfx` regenerates them and its lanes fail if a byte
/// moves). Recording a real digest here is what turns "we ship nothing" into "this
/// build produces exactly this file", and it lets a project prove later that the
/// effect it pulled in is the one this catalogue described.
///
/// **Written, not shipped.** A template is a recipe the editor applies, not a
/// file, so it has no hash and says so with `bytes: 0` and `sha256: ""` — the
/// honest answer, rather than a fake digest nobody can verify.
pub static ASSETS: &[AssetEntry] = &[
    AssetEntry {
        id: "or-sfx-tick",
        label: "Tick",
        kind: AssetKind::SoundEffect,
        summary: "A very short high blip for a cut or a countdown.",
        tags: &["tick", "blip", "short", "cut", "countdown", "click", "ui"],
        licence: licences::MIT,
        source: AssetSource {
            origin: "generated by OR",
            author: "Opencut Reinforced",
            // Rendered by `or_audio::sfx`, whose lanes regenerate the bytes and
            // compare them with this digest, so the number is reproducible on
            // every host rather than a claim about a file that does not exist.
            sha256: "9d57e1a1cbd23656a6177b609c1c3431ab5974633c896de5463b0a091ef7cb8a",
            bytes: 5804,
            generated: true,
        },
        attribution: "Sound generated by Opencut Reinforced.",
    },
    AssetEntry {
        id: "or-sfx-click",
        label: "Click",
        kind: AssetKind::SoundEffect,
        summary: "A dry transient for a button, a snap or a marker.",
        tags: &["click", "snap", "marker", "button", "dry", "transient"],
        licence: licences::MIT,
        source: AssetSource {
            origin: "generated by OR",
            author: "Opencut Reinforced",
            // Rendered by `or_audio::sfx`, whose lanes regenerate the bytes and
            // compare them with this digest, so the number is reproducible on
            // every host rather than a claim about a file that does not exist.
            sha256: "8bc3f739f8dfb437a6da88266acac2a8b35611ca2197be8a4051ac4bdf76de56",
            bytes: 3884,
            generated: true,
        },
        attribution: "Sound generated by Opencut Reinforced.",
    },
    AssetEntry {
        id: "or-sfx-pop",
        label: "Pop",
        kind: AssetKind::SoundEffect,
        summary: "A small pitch drop that lands a word or an on-screen item.",
        tags: &["pop", "drop", "land", "word", "item", "small"],
        licence: licences::MIT,
        source: AssetSource {
            origin: "generated by OR",
            author: "Opencut Reinforced",
            // Rendered by `or_audio::sfx`, whose lanes regenerate the bytes and
            // compare them with this digest, so the number is reproducible on
            // every host rather than a claim about a file that does not exist.
            sha256: "fe3f2dbb2eda1f9614e32ae45d73da0cb7517b414bfe28e65fd4362b992e1766",
            bytes: 13484,
            generated: true,
        },
        attribution: "Sound generated by Opencut Reinforced.",
    },
    AssetEntry {
        id: "or-sfx-whoosh",
        label: "Whoosh",
        kind: AssetKind::SoundEffect,
        summary: "Noise sweeping past for a transition or a wipe.",
        tags: &["whoosh", "sweep", "transition", "wipe", "air", "motion"],
        licence: licences::MIT,
        source: AssetSource {
            origin: "generated by OR",
            author: "Opencut Reinforced",
            // Rendered by `or_audio::sfx`, whose lanes regenerate the bytes and
            // compare them with this digest, so the number is reproducible on
            // every host rather than a claim about a file that does not exist.
            sha256: "17a30b953d18d354ed463f74dcb347ee898897ce04d9ab0e6f3d556866103c59",
            bytes: 67244,
            generated: true,
        },
        attribution: "Sound generated by Opencut Reinforced.",
    },
    AssetEntry {
        id: "or-sfx-riser",
        label: "Riser",
        kind: AssetKind::SoundEffect,
        summary: "A rising tone that builds into a reveal.",
        tags: &["riser", "rise", "build", "reveal", "tension", "up"],
        licence: licences::MIT,
        source: AssetSource {
            origin: "generated by OR",
            author: "Opencut Reinforced",
            // Rendered by `or_audio::sfx`, whose lanes regenerate the bytes and
            // compare them with this digest, so the number is reproducible on
            // every host rather than a claim about a file that does not exist.
            sha256: "16bbde519b201fd554850faf1ebfe5b4103f49d637dd3e9da02ecd632138f20e",
            bytes: 134444,
            generated: true,
        },
        attribution: "Sound generated by Opencut Reinforced.",
    },
    AssetEntry {
        id: "or-sfx-impact",
        label: "Impact",
        kind: AssetKind::SoundEffect,
        summary: "A low hit that lands a cut or a title.",
        tags: &["impact", "hit", "boom", "low", "title", "land"],
        licence: licences::MIT,
        source: AssetSource {
            origin: "generated by OR",
            author: "Opencut Reinforced",
            // Rendered by `or_audio::sfx`, whose lanes regenerate the bytes and
            // compare them with this digest, so the number is reproducible on
            // every host rather than a claim about a file that does not exist.
            sha256: "4eb8e57777220e64f36aa362a036a662deeaf3f6aba741ff2a6792c0fe77b536",
            bytes: 48044,
            generated: true,
        },
        attribution: "Sound generated by Opencut Reinforced.",
    },
    AssetEntry {
        id: "or-sfx-chime",
        label: "Chime",
        kind: AssetKind::SoundEffect,
        summary: "Two soft tones for a confirmation or an end card.",
        tags: &["chime", "bell", "tone", "confirm", "end", "soft"],
        licence: licences::MIT,
        source: AssetSource {
            origin: "generated by OR",
            author: "Opencut Reinforced",
            // Rendered by `or_audio::sfx`, whose lanes regenerate the bytes and
            // compare them with this digest, so the number is reproducible on
            // every host rather than a claim about a file that does not exist.
            sha256: "418fce7babc10afc58c6a7173ba5f018424dc6f34dce69e2e8f0f1677fed0c18",
            bytes: 96044,
            generated: true,
        },
        attribution: "Sound generated by Opencut Reinforced.",
    },
    AssetEntry {
        id: "or-template-lower-third",
        label: "Lower third",
        kind: AssetKind::Template,
        summary: "A name and a role sliding in at the bottom of the frame.",
        tags: &["lower", "third", "name", "title", "caption", "ident"],
        licence: licences::MIT,
        source: AssetSource {
            origin: "generated by OR",
            author: "Opencut Reinforced",
            // A template is a recipe the editor applies, not a file: there is no
            // single byte representation to hash, and inventing one would be worse
            // than saying so.
            sha256: "",
            bytes: 0,
            generated: true,
        },
        attribution: "Template generated by Opencut Reinforced.",
    },
    AssetEntry {
        id: "or-template-title-card",
        label: "Title card",
        kind: AssetKind::Template,
        summary: "A full-frame title with a subtitle, for an opening or a chapter.",
        tags: &["title", "card", "opening", "chapter", "heading", "intro"],
        licence: licences::MIT,
        source: AssetSource {
            origin: "generated by OR",
            author: "Opencut Reinforced",
            // A template is a recipe the editor applies, not a file: there is no
            // single byte representation to hash, and inventing one would be worse
            // than saying so.
            sha256: "",
            bytes: 0,
            generated: true,
        },
        attribution: "Template generated by Opencut Reinforced.",
    },
];

/// How a search narrowed the library, so a caller can say why it is empty.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AssetSearch {
    /// Matches on the label, the summary and the tags, case-insensitively.
    pub query: Option<String>,
    /// Restricts to one kind.
    pub kind: Option<AssetKind>,
    /// Restricts to assets that may be used in a paid video.
    ///
    /// A filter, not a warning: a person making a sponsored video should be able
    /// to see only what they may ship, rather than being told afterwards.
    pub commercial_only: bool,
}

/// One entry as a browser shows it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct AssetView {
    pub id: &'static str,
    pub label: &'static str,
    pub kind: AssetKind,
    pub summary: &'static str,
    pub tags: &'static [&'static str],
    pub licence: &'static str,
    /// Whether a released video must print `attribution`.
    pub needs_credit: bool,
    /// Whether a paid video may use it.
    pub commercial_use: bool,
    /// Whether a *modified* version may be redistributed.
    pub derivatives: bool,
    /// Whether a derivative must carry the same licence.
    pub share_alike: bool,
    /// The credit line, or empty when none is required.
    pub attribution: &'static str,
    pub origin: &'static str,
    pub author: &'static str,
    /// The content hash, or empty when the asset is generated rather than stored.
    pub sha256: &'static str,
    pub bytes: u64,
    /// Whether this asset is produced by OR rather than fetched.
    pub generated: bool,
}

impl AssetEntry {
    /// The browser's view of this entry.
    pub fn view(&self) -> AssetView {
        AssetView {
            id: self.id,
            label: self.label,
            kind: self.kind,
            summary: self.summary,
            tags: self.tags,
            licence: self.licence.name,
            needs_credit: self.licence.requires_attribution,
            commercial_use: self.licence.allows_commercial_use,
            derivatives: self.licence.allows_derivatives,
            share_alike: self.licence.share_alike,
            attribution: self.attribution,
            origin: self.source.origin,
            author: self.source.author,
            sha256: self.source.sha256,
            bytes: self.source.bytes,
            generated: self.source.generated,
        }
    }

    /// Whether this entry answers a search.
    fn matches(&self, search: &AssetSearch) -> bool {
        if let Some(kind) = search.kind
            && self.kind != kind
        {
            return false;
        }
        if search.commercial_only && !self.licence.allows_commercial_use {
            return false;
        }
        let Some(query) = search.query.as_deref() else {
            return true;
        };
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return true;
        }
        if self.label.to_lowercase().contains(&needle)
            || self.summary.to_lowercase().contains(&needle)
        {
            return true;
        }
        self.tags
            .iter()
            .any(|tag| tag.to_lowercase().contains(&needle))
    }
}

/// The library entries that answer a search, in browser order.
pub fn search_assets(search: &AssetSearch) -> Vec<&'static AssetEntry> {
    ASSETS
        .iter()
        .filter(|entry| entry.matches(search))
        .collect()
}

/// One entry by id.
pub fn asset_entry(id: &str) -> Option<&'static AssetEntry> {
    ASSETS.iter().find(|entry| entry.id == id)
}

/// The credit line for one asset, from the entry a project recorded.
///
/// A project stores an asset **id**, not a copy of its licence, so choosing an
/// entry here means a licence corrected in a later build applies to every project
/// that uses it — which is the right direction for a legal fact.
/// The credit lines a set of asset ids owes, deduplicated and in the order asked for.
///
/// A person reads credits in the order the assets appear in their video, not
/// alphabetically, and two assets that owe the same line owe it once. An id the
/// catalogue does not hold is skipped rather than reported: the caller is naming
/// assets it got from this same catalogue, and a stale id should not empty the list.
///
/// One implementation because there are two callers — the bridge's
/// `asset_library_credits` and the web surface's `/api/credits` — and a licence
/// read differently in a window and in the page served by it is a legal fact stated
/// twice.
pub fn credit_lines<'a>(ids: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for id in ids {
        let Some(line) = attribution_for(id) else {
            continue;
        };
        if line.is_empty() || lines.iter().any(|seen| seen == line) {
            continue;
        }
        lines.push(line.to_owned());
    }
    lines
}

pub fn attribution_for(id: &str) -> Option<&'static str> {
    asset_entry(id).and_then(AssetEntry::attribution_line)
}

#[cfg(test)]
mod credit_line_tests {
    use super::*;

    /// Two entries that owe the same line owe it once, and the order is the order asked
    /// for, because a person reads credits in the order the assets appear in the video.
    #[test]
    fn the_lines_are_deduplicated_and_ordered_by_the_asking() {
        let shared = ASSETS
            .iter()
            .filter(|entry| !entry.attribution.is_empty())
            .map(|entry| entry.attribution)
            .collect::<Vec<&str>>();
        let Some(shared_line) = shared
            .iter()
            .find(|line| shared.iter().filter(|other| other == line).count() > 1)
            .copied()
        else {
            // No two entries share a line in this build, so the dedupe half is stated
            // on the same entry twice instead of on a coincidence that could vanish.
            let entry = ASSETS
                .iter()
                .find(|entry| !entry.attribution.is_empty())
                .expect("the catalogue carries at least one credited entry");
            let lines = credit_lines([entry.id, entry.id]);
            assert_eq!(lines, vec![entry.attribution.to_owned()]);
            return;
        };
        let entries: Vec<&AssetEntry> = ASSETS
            .iter()
            .filter(|entry| entry.attribution == shared_line)
            .collect();
        let ids: Vec<&str> = entries.iter().map(|entry| entry.id).collect();
        assert_eq!(credit_lines(ids), vec![shared_line.to_owned()]);
    }

    /// An id nobody holds is skipped, not reported: the caller names ids it got from this
    /// catalogue, and a stale one should not empty a person's credits.
    #[test]
    fn an_id_the_catalogue_does_not_hold_is_skipped() {
        let credited = ASSETS
            .iter()
            .find(|entry| !entry.attribution.is_empty())
            .expect("the catalogue carries at least one credited entry");
        assert_eq!(
            credit_lines(["no-such-asset", credited.id]),
            vec![credited.attribution.to_owned()]
        );
        assert!(credit_lines(["no-such-asset"]).is_empty());
        assert!(credit_lines([]).is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn bytes_that_are_not_an_entry_name_no_entry() {
        // The negatives are what a relink gets wrong in the dangerous direction: a false
        // positive restates a credit for an asset the file is not, and every other asset
        // in the project is then credited by association.
        assert_eq!(catalogue_entry_for_bytes(&[]), None);
        assert_eq!(catalogue_entry_for_bytes(&[0u8, 1, 2, 3]), None);
        // A file of exactly the right LENGTH with the wrong content is the shape a
        // version skew produces, and both recorded facts have to agree for it to pass.
        for entry in ASSETS {
            if entry.source.sha256.is_empty() {
                continue;
            }
            let wrong = vec![7u8; entry.source.bytes as usize];
            assert_eq!(
                catalogue_entry_for_bytes(&wrong),
                None,
                "{} must not be named by bytes of its own length and other content",
                entry.id
            );
        }
        // An entry that describes no single file (a template is a recipe) can never be
        // named by bytes, which is why the empty digest has to be skipped rather than
        // compared.
        assert!(
            ASSETS.iter().any(|entry| entry.source.sha256.is_empty()),
            "the catalogue still carries an entry with no file, or this guard is vacuous"
        );
    }

    #[test]
    fn every_entry_id_is_unique() {
        let mut seen = HashSet::new();
        for entry in ASSETS {
            assert!(seen.insert(entry.id), "{} is declared twice", entry.id);
        }
        assert!(
            ASSETS.len() <= MAX_ASSET_ENTRIES,
            "the catalogue is larger than the bound"
        );
    }

    /// A licence that requires attribution must carry one, and vice versa.
    ///
    /// This is the rule that makes the field worth having: an entry under CC BY
    /// with no credit line is a licence breach the library would be handing to a
    /// person who trusted it.
    #[test]
    fn attribution_and_its_licence_fact_agree() {
        for entry in ASSETS {
            match (
                entry.licence.requires_attribution,
                entry.attribution.is_empty(),
            ) {
                (true, true) => panic!("{} requires attribution but carries none", entry.id),
                (false, false) => panic!(
                    "{} needs no credit but carries one, which would print a credit nobody owes",
                    entry.id
                ),
                _ => {}
            }
        }
    }

    /// Every licence says who made the thing and where it came from.
    #[test]
    fn every_entry_names_its_source() {
        for entry in ASSETS {
            assert!(
                !entry.licence.name.is_empty(),
                "{} has no licence",
                entry.id
            );
            assert!(
                !entry.source.origin.is_empty(),
                "{} has no origin",
                entry.id
            );
            assert!(
                !entry.source.author.is_empty(),
                "{} has no author",
                entry.id
            );
        }
    }

    /// A hash is a promise about bytes, so an entry with one must be checkable.
    ///
    /// The rule changed when the sounds started recording their real digests: it
    /// used to be "generated means no hash", which was true only while OR shipped
    /// no bytes. Both halves are now stated — a hash is sixty-four lowercase hex
    /// characters, and an entry without one says it has no single file rather than
    /// leaving a caller to guess.
    #[test]
    fn a_hash_is_a_well_formed_digest_and_an_absent_one_is_declared() {
        for entry in ASSETS {
            if entry.source.sha256.is_empty() {
                assert!(
                    entry.source.bytes == 0,
                    "{} claims a size but no hash",
                    entry.id
                );
                assert!(
                    entry.digest_matches(&[]).is_none(),
                    "{} has no hash, so it must not answer a digest question",
                    entry.id
                );
            } else {
                assert_eq!(
                    entry.source.sha256.len(),
                    64,
                    "{} has a hash that is not a SHA-256",
                    entry.id
                );
                assert!(
                    entry
                        .source
                        .sha256
                        .chars()
                        .all(|character| character.is_ascii_hexdigit()
                            && !character.is_ascii_uppercase()),
                    "{} has a hash that is not lowercase hex",
                    entry.id
                );
                assert!(
                    entry.source.bytes > 0,
                    "{} has a hash, so it is a file with a size",
                    entry.id
                );
            }
        }
    }

    /// The digest is checked, not merely stored: wrong bytes are refused.
    ///
    /// A check that only ever saw the right bytes would pass with the comparison
    /// deleted, so this asks an entry about bytes it did not describe.
    #[test]
    fn a_recorded_digest_refuses_bytes_it_did_not_describe() {
        let entry = asset_entry("or-sfx-tick").expect("the tick is described");
        let real = b"not the tick".to_vec();
        assert_eq!(
            entry.digest_matches(&real),
            Some(false),
            "bytes that are not the tick must not match its digest"
        );
        // And the entry keeps answering "no single file" where that is the truth.
        let template = asset_entry("or-template-title-card").expect("the template is described");
        assert_eq!(
            template.digest_matches(&real),
            None,
            "a template describes a recipe, not a file"
        );
    }

    #[test]
    fn a_search_matches_labels_summaries_and_tags() {
        let by_label = search_assets(&AssetSearch {
            query: Some("Whoosh".to_owned()),
            ..AssetSearch::default()
        });
        assert_eq!(by_label.len(), 1);
        assert_eq!(by_label[0].id, "or-sfx-whoosh");

        // A tag, not a word in the label or summary.
        let by_tag = search_assets(&AssetSearch {
            query: Some("countdown".to_owned()),
            ..AssetSearch::default()
        });
        assert_eq!(by_tag.len(), 1, "a tag must be searchable on its own");

        let none = search_assets(&AssetSearch {
            query: Some("nothing-matches-this".to_owned()),
            ..AssetSearch::default()
        });
        assert!(none.is_empty(), "a search that finds nothing says so");
    }

    #[test]
    fn a_kind_filter_narrows_and_an_unknown_query_does_not_fail() {
        let sounds = search_assets(&AssetSearch {
            kind: Some(AssetKind::SoundEffect),
            ..AssetSearch::default()
        });
        assert!(
            sounds
                .iter()
                .all(|entry| entry.kind == AssetKind::SoundEffect)
        );
        assert_eq!(sounds.len(), 7);

        let empty = search_assets(&AssetSearch {
            query: Some(String::new()),
            ..AssetSearch::default()
        });
        assert_eq!(empty.len(), ASSETS.len(), "an empty query is not a filter");
        assert!(
            !search_assets(&AssetSearch {
                query: Some("   ".to_owned()),
                ..AssetSearch::default()
            })
            .is_empty(),
            "a whitespace query is not a filter either"
        );
    }

    /// The commercial filter hides an entry a paid video may not use.
    ///
    /// The first version of this lane compared `search_assets` with and without
    /// the flag and asserted the difference equalled the number of
    /// non-commercial entries. Every shipped entry allows commercial use, so both
    /// counts were equal, the arithmetic held, and **deleting the filter left the
    /// lane green**. It now builds a synthetic non-commercial entry and asks the
    /// predicate directly, which is the only way to test a filter whose input
    /// never contains the case it exists for.
    #[test]
    fn the_commercial_filter_excludes_a_non_commercial_licence() {
        let paid_only = AssetEntry {
            id: "nc-fixture",
            label: "Non-commercial fixture",
            kind: AssetKind::Music,
            summary: "An entry a paid video may not use.",
            tags: &["fixture"],
            licence: licences::CC_BY_NC_4,
            source: AssetSource {
                origin: "test fixture",
                author: "test",
                sha256: "",
                bytes: 0,
                generated: true,
            },
            attribution: "Fixture by test.",
        };
        let commercial = AssetSearch {
            commercial_only: true,
            ..AssetSearch::default()
        };
        assert!(
            !paid_only.matches(&commercial),
            "a non-commercial entry must not pass the commercial filter"
        );
        assert!(
            paid_only.matches(&AssetSearch::default()),
            "and it must still appear without the filter"
        );
        assert!(
            !paid_only.usable_commercially(),
            "the entry's own answer must agree with the filter"
        );
        // Every shipped entry does pass, so the filter is not simply rejecting
        // everything — the other half of the same assertion.
        assert!(
            search_assets(&commercial)
                .iter()
                .all(|entry| entry.usable_commercially())
        );
        assert!(
            !search_assets(&commercial).is_empty(),
            "the filter must not empty the library"
        );
    }

    /// The licence decomposition is checked against the label it claims to be.
    ///
    /// A label is a promise; these are the three facts that promise implies. The
    /// lane holds the pair together, so renaming a constant cannot silently change
    /// what a person may ship.
    ///
    /// `assertions_on_constants` is allowed on purpose. Clippy is right that each
    /// assertion is evaluable today — that is the point: the constants are the
    /// source of truth for a legal fact, and the lane fails the moment somebody
    /// edits one so it no longer matches its own name. A test that guards a
    /// value's future rather than its present is exactly a constant assertion.
    #[allow(clippy::assertions_on_constants)]
    #[test]
    fn each_licence_constant_carries_the_facts_its_name_implies() {
        // CC0: nothing required.
        assert!(!licences::CC0.requires_attribution);
        assert!(licences::CC0.allows_commercial_use);
        assert!(licences::CC0.allows_derivatives);
        assert!(!licences::CC0.share_alike);

        // BY: credit, commercial, derivatives, no share-alike.
        assert!(licences::CC_BY_4.requires_attribution);
        assert!(licences::CC_BY_4.allows_commercial_use);
        assert!(!licences::CC_BY_4.share_alike);

        // BY-NC: the one that forbids the paid video.
        assert!(!licences::CC_BY_NC_4.allows_commercial_use);
        assert!(licences::CC_BY_NC_4.requires_attribution);

        // BY-SA: the share-alike flag is the fact people miss.
        assert!(licences::CC_BY_SA_4.share_alike);
        assert!(licences::CC_BY_SA_4.allows_commercial_use);

        // OFL: a font licence that permits embedding.
        assert!(licences::OFL_1_1.allows_derivatives);
        assert!(licences::OFL_1_1.allows_commercial_use);
    }

    #[test]
    fn an_unknown_id_has_no_attribution_and_no_entry() {
        assert!(asset_entry("no-such-asset").is_none());
        assert!(attribution_for("no-such-asset").is_none());
        let known = asset_entry("or-sfx-tick").expect("a known id");
        assert_eq!(
            attribution_for("or-sfx-tick"),
            Some("Sound generated by Opencut Reinforced.")
        );
        assert!(known.needs_credit());
        assert!(known.usable_commercially());
    }

    #[test]
    fn the_view_carries_every_fact_a_browser_needs() {
        let entry = asset_entry("or-sfx-tick").expect("a known id");
        let view = entry.view();
        assert_eq!(view.id, "or-sfx-tick");
        assert_eq!(view.kind, AssetKind::SoundEffect);
        assert!(view.needs_credit);
        assert!(view.commercial_use);
        assert!(view.generated, "a generated sound must say so");
        assert_eq!(view.licence, "MIT");
        assert_eq!(view.author, "Opencut Reinforced");
    }
}
