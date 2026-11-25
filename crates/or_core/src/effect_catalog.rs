//! What each effect and transition is, so a person can find one by what it does.
//!
//! The renderer knows how to draw seventeen effects and ten transitions; without a
//! catalogue a user meets them as a list of fields in the order the enum happens
//! to declare. This module is that catalogue as data plus pure policy — no
//! widget, no renderer, no process — so the app, the CLI and an agent answer the
//! same question the same way: *what does this do, where does it belong, and what
//! does it cost?*
//!
//! Two rules are encoded here rather than in a screen:
//!
//! * A catalogue entry names a **category** and the **scope** it may be applied
//!   at. A colour change belongs on a picture; a transition belongs between two
//!   clips on one track and nowhere else.
//! * Search is matching over the words a person would use, including the ones
//!   that are not in the name (`warm`, `cold`, `grain`, `bloom`), because a
//!   search that only matches the label is a filter, not a way to find things.

use serde::{Deserialize, Serialize};

use crate::timeline::{EffectReference, TransitionKind};

/// How a catalogue entry is grouped in a browser.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectCategory {
    /// Position, scale, crop and geometry-adjacent colour work.
    Transform,
    /// Exposure, white balance, contrast, saturation, hue.
    Colour,
    /// Blur, sharpen and anything that changes local detail.
    Detail,
    /// Looks that change the picture's character rather than its measurements.
    Stylize,
}

impl EffectCategory {
    pub const ALL: [Self; 4] = [Self::Transform, Self::Colour, Self::Detail, Self::Stylize];

    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::Transform => "transform",
            Self::Colour => "colour",
            Self::Detail => "detail",
            Self::Stylize => "stylize",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Transform => "Transform",
            Self::Colour => "Colour",
            Self::Detail => "Detail",
            Self::Stylize => "Stylize",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|category| category.wire_name() == name.trim())
    }
}

/// Where an entry may be applied.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectTarget {
    /// A video, image or text clip: the only scope the renderer evaluates today.
    Clip,
    /// Between two clips on one track. Not a stack entry: it has a duration and
    /// a neighbour, so it is listed here for discovery and applied elsewhere.
    Transition,
}

impl EffectTarget {
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::Clip => "clip",
            Self::Transition => "transition",
        }
    }
}

/// One thing a person can apply, described the way a browser needs it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct EffectCatalogEntry {
    /// The stable id a caller applies: an effect's wire name, or a transition's
    /// wire name suffixed with `_transition` so the two namespaces cannot
    /// collide.
    pub id: String,
    pub label: String,
    pub category: EffectCategory,
    pub target: EffectTarget,
    /// One sentence a browser can show without a tooltip.
    pub summary: String,
    /// Words that should find this entry. Always includes the label's own words;
    /// adds the vocabulary a person uses (`warm`, `bloom`, `cold`).
    pub tags: Vec<String>,
    /// The effect this entry applies, when it is a stack entry.
    pub effect: Option<EffectReference>,
    /// The transition this entry applies, when it is a transition.
    pub transition: Option<TransitionKind>,
    /// Whether applying it at its catalogue default changes the picture.
    ///
    /// A catalogue entry exists to be applied; an entry whose default is the
    /// identity would apply and do nothing, which reads as a broken button.
    pub changes_the_picture: bool,
}

impl EffectCatalogEntry {
    /// Whether a search for `query` should show this entry.
    ///
    /// Matching is case-insensitive and covers the label, the summary and every
    /// tag, so "warm" finds temperature even though the label never says warm. An
    /// empty query matches everything, which is what an untyped search box means.
    pub fn matches(&self, query: &str) -> bool {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return true;
        }
        if self.label.to_lowercase().contains(&needle)
            || self.summary.to_lowercase().contains(&needle)
            || self.category.wire_name().contains(&needle)
        {
            return true;
        }
        self.tags.iter().any(|tag| tag.contains(&needle))
    }
}

/// Everything a browser can show, in the order the renderer evaluates effects
/// and then the transitions.
pub fn catalog() -> Vec<EffectCatalogEntry> {
    let mut entries = Vec::with_capacity(32);
    entries.extend(effect_entries());
    entries.extend(transition_entries());
    entries
}

/// The entries of one category, in catalogue order.
pub fn catalog_in(category: EffectCategory) -> Vec<EffectCatalogEntry> {
    catalog()
        .into_iter()
        .filter(|entry| entry.category == category)
        .collect()
}

/// The entry named by `id`, if the catalogue has it.
pub fn entry(id: &str) -> Option<EffectCatalogEntry> {
    catalog().into_iter().find(|entry| entry.id == id)
}

/// The catalogue filtered by a query, a category and a target.
///
/// Every argument is optional and `None` means "do not filter on this", so a
/// caller never has to invent a sentinel value for "any".
pub fn search(
    query: &str,
    category: Option<EffectCategory>,
    target: Option<EffectTarget>,
) -> Vec<EffectCatalogEntry> {
    catalog()
        .into_iter()
        .filter(|entry| entry.matches(query))
        .filter(|entry| category.is_none_or(|wanted| entry.category == wanted))
        .filter(|entry| target.is_none_or(|wanted| entry.target == wanted))
        .collect()
}

fn entry_for_effect(
    effect: EffectReference,
    label: &str,
    category: EffectCategory,
    summary: &str,
    tags: &[&str],
) -> EffectCatalogEntry {
    EffectCatalogEntry {
        id: effect.wire_name().to_owned(),
        label: label.to_owned(),
        category,
        target: EffectTarget::Clip,
        summary: summary.to_owned(),
        tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
        effect: Some(effect),
        transition: None,
        changes_the_picture: effect.changes_the_picture(),
    }
}

fn entry_for_transition(
    kind: TransitionKind,
    label: &str,
    summary: &str,
    tags: &[&str],
) -> EffectCatalogEntry {
    EffectCatalogEntry {
        id: format!("{}_transition", kind.wire_name()),
        label: label.to_owned(),
        category: EffectCategory::Transform,
        target: EffectTarget::Transition,
        summary: summary.to_owned(),
        tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
        effect: None,
        transition: Some(kind),
        // A transition always changes the join it is applied to: it replaces a
        // cut with a ramp, whatever the kind.
        changes_the_picture: true,
    }
}

fn effect_entries() -> Vec<EffectCatalogEntry> {
    vec![
        entry_for_effect(
            EffectReference::Brightness { amount_milli: 100 },
            "Brightness",
            EffectCategory::Colour,
            "Lifts or lowers every channel by a constant, which opens shadows and can crush highlights.",
            &["light", "dark", "expose", "lift"],
        ),
        entry_for_effect(
            EffectReference::Contrast { amount_milli: 200 },
            "Contrast",
            EffectCategory::Colour,
            "Pushes values away from mid grey, so the picture separates without changing its average.",
            &["punch", "flat", "mid grey", "range"],
        ),
        entry_for_effect(
            EffectReference::Saturation { amount_milli: 200 },
            "Saturation",
            EffectCategory::Colour,
            "Scales how far each colour sits from grey; below zero it drains toward black and white.",
            &["colour", "vivid", "grey", "muted", "desaturate"],
        ),
        entry_for_effect(
            EffectReference::GaussianBlur {
                radius_milli: 4_000,
            },
            "Gaussian blur",
            EffectCategory::Detail,
            "Softens the whole layer with a gaussian kernel whose radius is in composition pixels.",
            &["soft", "defocus", "smooth", "bokeh", "haze"],
        ),
        entry_for_effect(
            EffectReference::Exposure { stops_milli: 500 },
            "Exposure",
            EffectCategory::Colour,
            "Multiplies the picture by 2^stops, the way a camera's exposure moves, instead of adding a constant.",
            &["stops", "light", "bright", "dark", "camera"],
        ),
        entry_for_effect(
            EffectReference::Temperature { amount_milli: 300 },
            "Temperature",
            EffectCategory::Colour,
            "White balance along blue-to-amber: positive warms the picture, negative cools it.",
            &["warm", "cool", "white balance", "amber", "blue", "kelvin"],
        ),
        entry_for_effect(
            EffectReference::Tint { amount_milli: 300 },
            "Tint",
            EffectCategory::Colour,
            "White balance along green-to-magenta, which is what corrects a fluorescent cast.",
            &["green", "magenta", "white balance", "cast", "fluorescent"],
        ),
        entry_for_effect(
            EffectReference::Vibrance { amount_milli: 400 },
            "Vibrance",
            EffectCategory::Colour,
            "Saturates the colours that are already colourful and leaves muted ones nearly alone.",
            &["colour", "skin", "protect", "vivid", "saturate"],
        ),
        entry_for_effect(
            EffectReference::Vignette {
                amount_milli: 1_200,
            },
            "Vignette",
            EffectCategory::Stylize,
            "Darkens toward the corners by distance from the centre, leaving the middle untouched.",
            &["corners", "frame", "dark", "lens", "focus"],
        ),
        entry_for_effect(
            EffectReference::Sharpen {
                amount_milli: 1_200,
                radius_milli: 2_000,
            },
            "Sharpen",
            EffectCategory::Detail,
            "An unsharp mask: the picture plus a share of its own high-pass, so edges gain definition.",
            &["crisp", "edge", "detail", "unsharp", "acutance"],
        ),
        entry_for_effect(
            EffectReference::Posterize { levels: 8 },
            "Posterize",
            EffectCategory::Stylize,
            "Quantises each channel to a few steps, the printed-poster look.",
            &["poster", "steps", "flat", "graphic", "screen print"],
        ),
        entry_for_effect(
            EffectReference::HueRotate {
                degrees_milli: 90_000,
            },
            "Hue rotate",
            EffectCategory::Stylize,
            "Rotates every hue around the colour wheel by the stated degrees, leaving brightness alone.",
            &["hue", "colour wheel", "shift", "psychedelic", "rotate"],
        ),
        entry_for_effect(
            // A visible default: picking this entry must draw a streak, not the
            // identity, or the catalogue offers a button that does nothing.
            EffectReference::MotionBlur {
                distance_milli: 8_000,
                angle_milli_degrees: 0,
            },
            "Motion blur",
            EffectCategory::Transform,
            "Streaks the picture along one direction, the smear a fast subject leaves in a single frame.",
            &["motion", "blur", "streak", "smear", "speed", "fast"],
        ),
        entry_for_effect(
            EffectReference::SpinBlur {
                sweep_milli_degrees: 40_000,
            },
            "Spin blur",
            EffectCategory::Transform,
            "Smears the picture along an arc around the centre, the blur a rotating camera leaves.",
            &["spin", "blur", "rotate", "rotation", "arc", "whirl"],
        ),
        entry_for_effect(
            EffectReference::ZoomBlur {
                amount_basis_points: 3_000,
            },
            "Zoom blur",
            EffectCategory::Transform,
            "Smears the picture along its radii, the blur a dolly or a crash zoom leaves.",
            &["zoom", "blur", "dolly", "radial", "crash", "push"],
        ),
        entry_for_effect(
            EffectReference::Glow {
                radius_milli: 12_000,
                amount_basis_points: 5_000,
            },
            "Glow",
            EffectCategory::Stylize,
            "Lifts the frame's bright areas into a soft halo, the bloom a bright window leaves.",
            &["glow", "bloom", "halo", "light", "soft", "dreamy"],
        ),
        entry_for_effect(
            EffectReference::Grain {
                amount_basis_points: 3_000,
                size_hundredths: 2,
            },
            "Film grain",
            EffectCategory::Detail,
            "Adds a fine grain that is the same in preview and export, for a film texture.",
            &["grain", "noise", "film", "texture", "analogue", "dirt"],
        ),
        entry_for_effect(
            EffectReference::Clarity {
                amount_basis_points: 3_500,
                radius_milli: 24_000,
            },
            "Clarity",
            EffectCategory::Detail,
            "Raises local contrast at a wide radius, so texture and structure separate without the halos a sharpen leaves or the crushed ends global contrast gives.",
            &[
                "clarity",
                "local",
                "contrast",
                "microcontrast",
                "structure",
                "texture",
                "depth",
                "punch",
                "punchy",
                "enhance",
            ],
        ),
        entry_for_effect(
            EffectReference::Pixelate { size_milli: 12_000 },
            "Pixelate",
            EffectCategory::Stylize,
            "Turns the picture into blocks, each the average of what it covered, so the shape of a subject survives while its detail does not.",
            &[
                "pixelate", "pixel", "mosaic", "block", "blocks", "8bit", "retro", "censor",
                "stylize", "stylise", "abstract",
            ],
        ),
        entry_for_effect(
            // A visible default: the catalogue offers a fault, not the identity.
            EffectReference::Glitch {
                distance_milli: 6_000,
                band_milli: 60,
            },
            "Glitch",
            EffectCategory::Stylize,
            "Displaces horizontal bands of the picture sideways by different amounts, the tear a failing signal leaves.",
            &[
                "glitch", "tear", "corrupt", "signal", "broken", "datamosh", "digital", "fault",
                "stylize", "stylise", "retro",
            ],
        ),
        entry_for_effect(
            EffectReference::EdgeDetect {
                amount_basis_points: 8_000,
            },
            "Edge detect",
            EffectCategory::Stylize,
            "Keeps only where the picture changes, drawn as bright lines on black.",
            &[
                "edge", "outline", "contour", "sobel", "line", "trace", "sketch", "stylize",
                "stylise",
            ],
        ),
        entry_for_effect(
            EffectReference::Sketch {
                amount_basis_points: 7_000,
            },
            "Sketch",
            EffectCategory::Stylize,
            "Draws the picture as pencil lines over a pale wash of its own tone.",
            &[
                "sketch", "pencil", "draw", "drawing", "line", "art", "paper", "stylize", "stylise",
            ],
        ),
        entry_for_effect(
            EffectReference::Vhs {
                chroma_shift_milli: 2_500,
                scanline_basis_points: 3_000,
            },
            "VHS",
            EffectCategory::Stylize,
            "Separates colour from the brightness it sits on and darkens alternate rows, the way a tape recording fails.",
            &[
                "vhs", "tape", "video", "retro", "80s", "analog", "analogue", "scanline", "chroma",
                "stylize", "stylise",
            ],
        ),
        entry_for_effect(
            EffectReference::ShadowHighlight {
                lift_basis_points: 4_000,
                recover_basis_points: 3_000,
            },
            "Shadow and highlight",
            EffectCategory::Colour,
            "Lifts detail out of the shadows and rolls off clipped highlights, rather than raising the whole exposure.",
            &[
                "shadow",
                "shadows",
                "highlight",
                "highlights",
                "recover",
                "lift",
                "tone",
                "lowlight",
                "dark",
                "exposure",
            ],
        ),
    ]
}

fn transition_entries() -> Vec<EffectCatalogEntry> {
    vec![
        entry_for_transition(
            TransitionKind::CrossDissolve,
            "Cross dissolve",
            "The outgoing picture fades out as the incoming one fades in. The default transition, and usually the right one.",
            &["dissolve", "fade", "mix", "cut", "blend"],
        ),
        entry_for_transition(
            TransitionKind::FadeThroughBlack,
            "Fade through black",
            "Everything falls to black and the next scene rises out of it, which marks a change of place or time.",
            &["black", "fade", "scene change", "dip"],
        ),
        entry_for_transition(
            TransitionKind::FadeThroughWhite,
            "Fade through white",
            "Fades through white instead of black, so the join reads as a flash or a memory.",
            &["white", "flash", "bright", "memory", "dip"],
        ),
        entry_for_transition(
            TransitionKind::Wipe,
            "Wipe",
            "A horizontal edge sweeps across, revealing the next picture left to right.",
            &["wipe", "sweep", "edge", "linear"],
        ),
        entry_for_transition(
            TransitionKind::WipeDiagonal,
            "Diagonal wipe",
            "A diagonal edge sweeps across, so a corner of the new picture arrives first.",
            &["wipe", "diagonal", "corner", "sweep"],
        ),
        entry_for_transition(
            TransitionKind::IrisCircle,
            "Iris",
            "A circle grows from the centre until it fills the frame.",
            &["iris", "circle", "round", "reveal", "iris in"],
        ),
        entry_for_transition(
            TransitionKind::BarnDoor,
            "Barn door",
            "Two halves open from the centre outward, like stage curtains.",
            &["barn", "door", "curtain", "open", "halves"],
        ),
        entry_for_transition(
            TransitionKind::WipeRadial,
            "Radial wipe",
            "A sweep around the frame's centre, like a clock hand clearing the picture.",
            &["radial", "clock", "spin", "sweep", "angle"],
        ),
        entry_for_transition(
            TransitionKind::PushLeft,
            "Push left",
            "The next picture pushes the current one off the frame, so the motion carries the cut.",
            &["push", "slide", "move", "motion", "whip"],
        ),
        entry_for_transition(
            TransitionKind::Glitch,
            "Glitch",
            "Row displacement offset by the progress, deterministic so preview and export draw the same frame.",
            &["glitch", "digital", "rgb", "displace", "broken", "tech"],
        ),
        entry_for_transition(
            TransitionKind::WhipPan,
            "Whip pan",
            "The picture smears past along one direction, as if the camera snapped to the next subject.",
            &["whip", "pan", "fast", "smear", "snap", "swish"],
        ),
        entry_for_transition(
            TransitionKind::LightLeak,
            "Light leak",
            "Warm light spills across the frame from two off-centre sources, the way a loose film door does.",
            &["leak", "light", "warm", "flare", "film", "analogue"],
        ),
        entry_for_transition(
            TransitionKind::FilmBurn,
            "Film burn",
            "A hot edge eats the frame and leaves scorched film behind it, as an old projector would.",
            &["burn", "film", "scorch", "projector", "analogue", "old"],
        ),
        entry_for_transition(
            TransitionKind::Morph,
            "Morph",
            "The outgoing picture is displaced inward and dissolves, so edges travel rather than cross-fading in place.",
            &["morph", "displace", "warp", "transform", "flow"],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// The catalogue has to cover the renderer, or a browser shows a button that
    /// applies nothing.
    #[test]
    fn every_effect_the_renderer_draws_is_in_the_catalog() {
        let entries = catalog();
        let ids: HashSet<&str> = entries
            .iter()
            .filter(|entry| entry.effect.is_some())
            .map(|entry| entry.id.as_str())
            .collect();
        for effect in [
            EffectReference::Brightness { amount_milli: 1 },
            EffectReference::Contrast { amount_milli: 1 },
            EffectReference::Saturation { amount_milli: 1 },
            EffectReference::GaussianBlur { radius_milli: 1 },
            EffectReference::Exposure { stops_milli: 1 },
            EffectReference::Temperature { amount_milli: 1 },
            EffectReference::Tint { amount_milli: 1 },
            EffectReference::Vibrance { amount_milli: 1 },
            EffectReference::Vignette { amount_milli: 1 },
            EffectReference::Sharpen {
                amount_milli: 1,
                radius_milli: 1,
            },
            EffectReference::Posterize { levels: 8 },
            EffectReference::HueRotate { degrees_milli: 1 },
            EffectReference::SpinBlur {
                sweep_milli_degrees: 1,
            },
            EffectReference::ZoomBlur {
                amount_basis_points: 1,
            },
            EffectReference::Glow {
                radius_milli: 1,
                amount_basis_points: 1,
            },
            EffectReference::Grain {
                amount_basis_points: 1,
                size_hundredths: 1,
            },
            EffectReference::ShadowHighlight {
                lift_basis_points: 1,
                recover_basis_points: 1,
            },
            EffectReference::MotionBlur {
                distance_milli: 1,
                angle_milli_degrees: 1,
            },
            EffectReference::Glitch {
                distance_milli: 1,
                band_milli: 10,
            },
            EffectReference::EdgeDetect {
                amount_basis_points: 1,
            },
            EffectReference::Sketch {
                amount_basis_points: 1,
            },
            EffectReference::Vhs {
                chroma_shift_milli: 1,
                scanline_basis_points: 1,
            },
        ] {
            assert!(
                ids.contains(effect.wire_name()),
                "the catalogue has no entry for {}",
                effect.wire_name()
            );
        }
    }

    /// Every transition too: a picker that lists nine of the renderer's ten is a
    /// defect the user meets as "the transition I want is missing".
    #[test]
    fn every_transition_the_renderer_draws_is_in_the_catalog() {
        let entries = catalog();
        let ids: HashSet<&str> = entries
            .iter()
            .filter(|entry| entry.transition.is_some())
            .map(|entry| entry.id.as_str())
            .collect();
        for kind in TransitionKind::ALL {
            let id = format!("{}_transition", kind.wire_name());
            assert!(
                ids.contains(id.as_str()),
                "the catalogue has no entry for {id}"
            );
        }
    }

    /// Ids are what a caller stores and applies, so two entries sharing one would
    /// make "apply this id" ambiguous.
    #[test]
    fn catalog_ids_are_unique_and_never_empty() {
        let mut seen = HashSet::new();
        for entry in catalog() {
            assert!(!entry.id.is_empty());
            assert!(seen.insert(entry.id.clone()), "duplicate id {}", entry.id);
        }
    }

    /// Every entry must change the picture at the value it carries. This is the
    /// rule that stops the catalogue from listing a control whose default is the
    /// identity, which a person would press and see nothing happen.
    #[test]
    fn every_entry_changes_the_picture_at_its_own_default() {
        for entry in catalog() {
            assert!(
                entry.changes_the_picture,
                "{} would apply and do nothing",
                entry.id
            );
        }
    }

    /// A search has to find an effect by the word a person uses, not only by the
    /// label: "warm" is temperature, "bloom" is not in any name, and a search box
    /// that only matches labels is a filter.
    #[test]
    fn a_search_matches_tags_and_summaries_not_only_labels() {
        let warm: Vec<String> = search("warm", None, None)
            .into_iter()
            .map(|entry| entry.id)
            .collect();
        assert!(
            warm.iter().any(|id| id == "temperature"),
            "warm must find temperature: {warm:?}"
        );
        let defocus = search("bokeh", None, None);
        assert!(
            defocus.iter().any(|entry| entry.id == "gaussian_blur"),
            "bokeh must find the blur"
        );
        // Case and surrounding space do not matter, because a search box is not a
        // query language. The count is NOT asserted: "contrast" is a true tag for both
        // the Contrast effect and Clarity (which raises LOCAL contrast), so a count
        // would make an honest tag a failure. What matters is that the trimmed,
        // case-folded query finds the effect and narrows the catalogue.
        let contrast = search("  CONTRAST ", None, None);
        assert!(
            contrast.iter().any(|entry| entry.id == "contrast"),
            "a padded, shouting query must still find the effect: {contrast:?}"
        );
        assert!(
            contrast.len() < catalog().len(),
            "a query must narrow the catalogue, not return all of it"
        );
        // An empty query is everything, which is what an untyped box means.
        assert_eq!(search("", None, None).len(), catalog().len());
    }

    /// Filtering by category or by target narrows without hiding the entry from
    /// the unfiltered list.
    #[test]
    fn category_and_target_filters_narrow_the_same_catalogue() {
        let colour = search("", Some(EffectCategory::Colour), None);
        assert!(
            colour
                .iter()
                .all(|entry| entry.category == EffectCategory::Colour)
        );
        assert!(colour.len() >= 6);

        let transitions = search("", None, Some(EffectTarget::Transition));
        assert_eq!(transitions.len(), TransitionKind::ALL.len());
        assert!(transitions.iter().all(|entry| entry.transition.is_some()));

        let clips = search("", Some(EffectCategory::Colour), Some(EffectTarget::Clip));
        assert_eq!(clips.len(), colour.len());
    }

    /// A category round-trips through its wire name, because a filter arrives from
    /// a URL, a CLI flag or a stored browser state.
    #[test]
    fn a_category_round_trips_through_its_wire_name() {
        for category in EffectCategory::ALL {
            assert_eq!(EffectCategory::parse(category.wire_name()), Some(category));
        }
        assert_eq!(EffectCategory::parse("nonsense"), None);
    }
}
