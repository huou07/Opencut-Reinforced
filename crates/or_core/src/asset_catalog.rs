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
    pub sha256: &'static str,
    /// The size in bytes, so a person can see what a download costs before it.
    pub bytes: u64,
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
/// The library ships **no bytes**. Every entry below is generated by the product
/// itself or is a description of something a person already has, and the
/// generated ones say so in their licence and source — a sound OR synthesises is
/// OR's own work under OR's own licence, and recording that honestly is what makes
/// the provenance field worth having rather than decorative.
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
            // Generated on demand, so there are no fixed bytes to hash. The
            // empty hash is the honest answer and `is_generated` reads it, which
            // is better than a fake digest nobody can verify.
            sha256: "",
            bytes: 0,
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
            sha256: "",
            bytes: 0,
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
            sha256: "",
            bytes: 0,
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
            sha256: "",
            bytes: 0,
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
            sha256: "",
            bytes: 0,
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
            generated: self.source.sha256.is_empty(),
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
pub fn attribution_for(id: &str) -> Option<&'static str> {
    asset_entry(id).and_then(AssetEntry::attribution_line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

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

    /// A stored asset must carry a real content hash; a generated one must not
    /// pretend to.
    ///
    /// The distinction matters because a hash is what makes two files with the
    /// same name tellable apart. An entry that invented one would be worse than
    /// an entry that admits it has none.
    #[test]
    fn a_stored_asset_hashes_and_a_generated_one_does_not_claim_to() {
        for entry in ASSETS {
            if entry.source.sha256.is_empty() {
                assert!(
                    entry.source.bytes == 0,
                    "{} claims a size but no hash",
                    entry.id
                );
                assert!(
                    entry.source.origin.contains("generated"),
                    "{} has no hash, so it must say it is generated rather than fetched",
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
            }
        }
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
        assert_eq!(sounds.len(), 3);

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
