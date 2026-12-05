//! The effect and transition catalogue, and preview swatches, for the browser.
//!
//! The catalogue itself is `or_core::effect_catalog` — data plus pure policy — so
//! this module is only the boundary: it hands the app the same entries the CLI
//! prints, and a swatch drawn by the renderer's own effect path. Nothing here
//! decides what an effect is; that would be a second source of truth.

use std::str::FromStr;

use or_core::{ClipId, EffectCatalogEntry, EffectCategory, EffectTarget, TrackId};

use crate::api::project::ProjectHostHandle;

/// One table as the inspector names it.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectLutView {
    pub name: String,
    pub size: u32,
    pub is_3d: bool,
}

/// What adding a `.cube` to the project's folder did.
///
/// The table's own size and kind travel back with it, because the picker that
/// asks for the file cannot read a `.cube` and the list it reloads afterwards
/// would otherwise say nothing about what arrived.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectLutImportView {
    pub ok: bool,
    pub code: String,
    pub message: String,
    /// The name the table is stored under, which is what a clip references.
    pub name: String,
    pub size: u32,
    pub is_3d: bool,
}

impl ProjectLutImportView {
    fn failed(code: &str, message: &str) -> Self {
        Self {
            ok: false,
            code: code.to_owned(),
            message: message.to_owned(),
            name: String::new(),
            size: 0,
            is_3d: false,
        }
    }
}

/// One catalogue entry as the browser needs it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EffectCatalogEntryView {
    pub id: String,
    pub label: String,
    pub category: String,
    pub category_label: String,
    pub target: String,
    pub summary: String,
    pub tags: Vec<String>,
    /// The value the entry applies at, so "apply this" writes a real amount
    /// rather than depending on the app duplicating the catalogue's defaults.
    pub amount_milli: Option<i32>,
    /// A blur or sharpen radius, in milli-pixels.
    pub radius_milli: Option<u32>,
    /// A posterize step count.
    pub levels: Option<u8>,
    /// The same values, each under the NAME its schema publishes.
    ///
    /// The three slots above are a wire shape, not the effect's own: `Glitch`
    /// carries its band through the amount slot and its distance through the
    /// radius one, which is the opposite of the order a panel draws them in. A
    /// caller that read the slots and labelled them from the schema would show
    /// two right-looking numbers under the wrong names. This list is the schema's
    /// order with the schema's names, so a surface that builds a control from it
    /// cannot transpose anything.
    pub parameters: Vec<EffectParameterValueView>,
}

/// One published control and the value this entry applies at.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EffectParameterValueView {
    /// The name in the effect's own wire shape, which is also the CLI's key.
    pub name: String,
    /// The word a panel puts beside the slider.
    pub label: String,
    pub min: i64,
    pub max: i64,
    pub unit: String,
    /// What this catalogue entry would write, already inside `[min, max]`.
    pub value: i64,
}

/// A rendered swatch: the entry, the picture, and its size.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EffectPreviewView {
    pub ok: bool,
    pub code: String,
    pub message: String,
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

impl EffectPreviewView {
    /// A picture, given the size of the frame that was actually drawn.
    ///
    /// The size is a parameter rather than the view's own because one caller draws
    /// bigger than it was asked to: a transition over a clip is rendered at the
    /// CLIP's aspect inside the requested box, and reporting the box would name a
    /// size no pixel came from.
    pub(crate) fn drawn(width: u32, height: u32, png: Vec<u8>) -> Self {
        Self {
            ok: true,
            code: String::new(),
            message: String::new(),
            png,
            width,
            height,
        }
    }

    /// A picture that could not be made, with the reason a caller can act on.
    pub(crate) fn refused(
        width: u32,
        height: u32,
        code: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            ok: false,
            code: code.into(),
            message: message.into(),
            png: Vec::new(),
            width,
            height,
        }
    }

    /// The same two answers, from the pixels a renderer handed back.
    ///
    /// Every preview in this module and in `project_preview` ends this way: a
    /// renderer either produced pixels or an error, and pixels still have to
    /// encode. It is one function because the previous shape was sixteen struct
    /// literals across two files, and they had already drifted: the effect swatch
    /// wrote `format!("{error}")` and the transition wrote `format!("{error:?}")`
    /// for the SAME renderer failure, so one surface said
    /// `no usable wgpu adapter: …` and the other said
    /// `AdapterUnavailable { message: "…" }`. Nothing read either string, which is
    /// why nobody noticed — a diagnostic nothing displays is still a diagnostic
    /// that should not depend on which button asked. Display wins for the RENDER
    /// error because `RenderError` implements it for a person; the ENCODE error
    /// keeps Debug because `MotionRasterError` has no Display to prefer.
    ///
    /// `failure_code` is the code a RENDERER failure travels under, kept per
    /// surface (`EFFECT_PREVIEW_FAILED`, `TRANSITION_PREVIEW_FAILED`) because it
    /// says which picture a caller asked for. Encoding carries the renderer's own
    /// code, as it always did: consolidation changes the shape, never the wire.
    pub(crate) fn from_pixels(
        width: u32,
        height: u32,
        failure_code: &str,
        pixels: Result<Vec<u8>, or_render::RenderError>,
    ) -> Self {
        let pixels = match pixels {
            Ok(pixels) => pixels,
            Err(error) => {
                return Self::refused(width, height, failure_code, format!("{error}"));
            }
        };
        match or_render::encode_png(width, height, &pixels) {
            Ok(png) => Self::drawn(width, height, png),
            // Debug, not Display: `encode_png` fails with `MotionRasterError`, which has a
            // code and two variants and no Display. It is also the shape every caller had,
            // so this line is the one part of the consolidation that changes nothing.
            Err(error) => Self::refused(width, height, error.code(), format!("{error:?}")),
        }
    }
}

/// The catalogue, filtered by a query, a category and a target.
///
/// Every filter is optional: an empty query and `None` filters mean "everything",
/// which is what the browser shows before anyone types.
pub fn list_effects(
    query: String,
    category: Option<String>,
    target: Option<String>,
) -> Vec<EffectCatalogEntryView> {
    let category = category.as_deref().and_then(EffectCategory::parse);
    let target = target.as_deref().and_then(|name| match name {
        "clip" => Some(EffectTarget::Clip),
        "transition" => Some(EffectTarget::Transition),
        _ => None,
    });
    or_core::search_effects(&query, category, target)
        .into_iter()
        .map(entry_view)
        .collect()
}

/// The categories in the order a browser should offer them.
pub fn effect_categories() -> Vec<(String, String)> {
    EffectCategory::ALL
        .into_iter()
        .map(|category| (category.wire_name().to_owned(), category.label().to_owned()))
        .collect()
}

/// One frame of a transition, for a picker that must show the join.
///
/// The kind travels as its wire name so a scenario can ask for `whip_pan`
/// without a second integer table in the app, and an unknown name is REFUSED
/// rather than defaulted: a picker that silently showed a dissolve when asked
/// for a burn would be the one surface in this tree that lies about what will be
/// rendered.
///
/// The size is clamped like [`preview_effect`]'s, and for the same reason.
#[allow(clippy::needless_pass_by_value)]
pub fn preview_transition(
    kind: String,
    progress_basis_points: u16,
    width: u32,
    height: u32,
) -> EffectPreviewView {
    let width = width.clamp(16, 512);
    let height = height.clamp(16, 512);
    let Some(kind) = or_core::TransitionKind::parse(&kind) else {
        return EffectPreviewView::refused(
            width,
            height,
            "TRANSITION_NOT_FOUND",
            format!("no transition is named {kind}"),
        );
    };
    EffectPreviewView::from_pixels(
        width,
        height,
        "TRANSITION_PREVIEW_FAILED",
        or_render::transition_preview(kind, progress_basis_points, width, height),
    )
}

/// A swatch for one entry, drawn by the renderer.
///
/// The size is clamped rather than refused: a swatch is a preview, and a caller
/// that asks for something absurd should get a small picture rather than an error
/// that hides the catalogue.
pub fn preview_effect(id: String, width: u32, height: u32) -> EffectPreviewView {
    let width = width.clamp(16, 512);
    let height = height.clamp(16, 512);
    let Some(entry) = or_core::catalog_entry(&id) else {
        return EffectPreviewView::refused(
            width,
            height,
            "EFFECT_NOT_FOUND",
            format!("no catalogue entry is named {id}"),
        );
    };
    EffectPreviewView::from_pixels(
        width,
        height,
        "EFFECT_PREVIEW_FAILED",
        or_render::effect_preview(&entry, width, height),
    )
}

fn entry_view(entry: EffectCatalogEntry) -> EffectCatalogEntryView {
    let (amount_milli, radius_milli, levels) = match entry.effect {
        Some(or_core::EffectReference::Brightness { amount_milli }) => {
            (Some(i32::from(amount_milli)), None, None)
        }
        Some(or_core::EffectReference::Contrast { amount_milli })
        | Some(or_core::EffectReference::Saturation { amount_milli })
        | Some(or_core::EffectReference::Vignette { amount_milli }) => {
            (Some(i32::from(amount_milli)), None, None)
        }
        Some(or_core::EffectReference::Exposure { stops_milli }) => {
            (Some(i32::from(stops_milli)), None, None)
        }
        Some(or_core::EffectReference::Temperature { amount_milli })
        | Some(or_core::EffectReference::Tint { amount_milli })
        | Some(or_core::EffectReference::Vibrance { amount_milli }) => {
            (Some(i32::from(amount_milli)), None, None)
        }
        Some(or_core::EffectReference::HueRotate { degrees_milli }) => {
            (Some(degrees_milli), None, None)
        }
        // The streak carries both slots: the distance is the amount and the
        // direction the radius, which is the pair `from_wire_values` reads back.
        Some(or_core::EffectReference::MotionBlur {
            distance_milli,
            angle_milli_degrees,
        }) => (
            Some(i32::try_from(distance_milli).unwrap_or(i32::MAX)),
            Some(u32::try_from(angle_milli_degrees).unwrap_or(0)),
            None,
        ),
        // The spin's sweep and the zoom's reach are both one number, and each
        // lands in the amount slot because that is the slot
        // `from_wire_values` reads it back from.
        Some(or_core::EffectReference::SpinBlur {
            sweep_milli_degrees,
        }) => (Some(sweep_milli_degrees), None, None),
        Some(or_core::EffectReference::ZoomBlur {
            amount_basis_points,
        }) => (Some(i32::from(amount_basis_points)), None, None),
        // The pair reads back through `from_wire_values` as (amount, radius), the
        // same two slots every other two-value effect uses.
        Some(or_core::EffectReference::ShadowHighlight {
            lift_basis_points,
            recover_basis_points,
        }) => (
            Some(i32::from(lift_basis_points)),
            Some(u32::from(recover_basis_points)),
            None,
        ),
        Some(or_core::EffectReference::Clarity {
            amount_basis_points,
            radius_milli,
        }) => (
            Some(i32::from(amount_basis_points)),
            Some(radius_milli),
            None,
        ),
        // One number, in the radius slot, because that is where
        // `from_wire_values` reads a size from.
        Some(or_core::EffectReference::Pixelate { size_milli }) => (None, Some(size_milli), None),
        // The two stylize pairs take both slots in the order
        // `from_wire_values` reads them back: the amount slot first, the radius
        // slot second, whatever the two fields happen to be called.
        Some(or_core::EffectReference::Glitch {
            distance_milli,
            band_milli,
        }) => (
            Some(i32::try_from(band_milli).unwrap_or(i32::MAX)),
            Some(distance_milli),
            None,
        ),
        Some(or_core::EffectReference::EdgeDetect {
            amount_basis_points,
        })
        | Some(or_core::EffectReference::Sketch {
            amount_basis_points,
        }) => (Some(i32::from(amount_basis_points)), None, None),
        Some(or_core::EffectReference::Vhs {
            chroma_shift_milli,
            scanline_basis_points,
        }) => (
            Some(i32::from(scanline_basis_points)),
            Some(chroma_shift_milli),
            None,
        ),
        Some(or_core::EffectReference::Glow {
            radius_milli,
            amount_basis_points,
        }) => (
            Some(i32::from(amount_basis_points)),
            Some(radius_milli),
            None,
        ),
        Some(or_core::EffectReference::Grain {
            amount_basis_points,
            size_hundredths,
        }) => (
            Some(i32::from(amount_basis_points)),
            Some(u32::from(size_hundredths)),
            None,
        ),
        Some(or_core::EffectReference::GaussianBlur { radius_milli }) => {
            (None, Some(radius_milli), None)
        }
        Some(or_core::EffectReference::Sharpen {
            amount_milli,
            radius_milli,
        }) => (Some(i32::from(amount_milli)), Some(radius_milli), None),
        Some(or_core::EffectReference::Posterize { levels }) => (None, None, Some(levels)),
        None => (None, None, None),
    };
    // The schema's order with the schema's names, read straight off the effect, so
    // a control built from this cannot label the band slot "distance".
    let parameters = entry
        .effect
        .map(|effect| {
            effect
                .parameters()
                .iter()
                .map(|spec| EffectParameterValueView {
                    name: spec.name.to_owned(),
                    label: spec.label.to_owned(),
                    min: spec.min,
                    max: spec.max,
                    unit: spec.unit.to_owned(),
                    value: effect.parameter_named(spec.name).unwrap_or(spec.min),
                })
                .collect()
        })
        .unwrap_or_default();
    EffectCatalogEntryView {
        id: entry.id,
        label: entry.label,
        category: entry.category.wire_name().to_owned(),
        category_label: entry.category.label().to_owned(),
        target: entry.target.wire_name().to_owned(),
        summary: entry.summary,
        tags: entry.tags,
        amount_milli,
        radius_milli,
        levels,
        parameters,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every entry publishes its values under its schema's names, in its order.
    ///
    /// The three slots above are a wire shape and a panel that labelled them from
    /// the schema would show two right-looking numbers under the wrong names:
    /// `Glitch` carries its band through the amount slot and its distance through
    /// the radius one, the exact opposite of the order its schema publishes.
    #[test]
    fn every_entry_publishes_its_values_under_their_own_names() {
        for view in list_effects(String::new(), None, None) {
            let Some(effect) = or_core::catalog_entry(&view.id).and_then(|entry| entry.effect)
            else {
                continue;
            };
            let specs = effect.parameters();
            assert_eq!(
                view.parameters.len(),
                specs.len(),
                "{} publishes one value per control it names",
                view.id
            );
            for (spec, published) in specs.iter().zip(&view.parameters) {
                assert_eq!(
                    published.name, spec.name,
                    "{} names its controls in order",
                    view.id
                );
                assert_eq!(published.label, spec.label);
                assert_eq!(published.min, spec.min);
                assert_eq!(published.max, spec.max);
                assert_eq!(published.unit, spec.unit);
                assert_eq!(
                    Some(published.value),
                    effect.parameter_named(spec.name),
                    "{} publishes the value it would actually write",
                    view.id
                );
                assert!(
                    (published.min..=published.max).contains(&published.value),
                    "{} applies a value inside its own bound",
                    view.id
                );
            }
        }
    }

    /// A value the entry applies is the one the effect carries, not a schema default.
    #[test]
    fn a_two_value_entry_publishes_both_of_its_numbers_apart() {
        let glitch = list_effects("glitch".to_owned(), None, None)
            .into_iter()
            .find(|view| view.id == "glitch")
            .expect("the catalogue lists a glitch");
        let distance = glitch
            .parameters
            .iter()
            .find(|parameter| parameter.name == "distance_milli")
            .expect("a displacement");
        let band = glitch
            .parameters
            .iter()
            .find(|parameter| parameter.name == "band_milli")
            .expect("a band height");
        // A zero displacement would be a button that does nothing, and the band is
        // a fraction of the picture rather than a distance: the two are not
        // interchangeable, and the one bound proves it.
        assert!(distance.value > 0, "the glitch applies a real displacement");
        assert!(
            band.max <= 1_000,
            "the band is a fraction of the picture height, not a distance"
        );
    }

    /// The browser sees exactly what the renderer can draw: a filter that hides an
    /// entry the CLI lists would be a browser with a hole in it.
    #[test]
    fn the_browser_lists_every_catalogue_entry() {
        let all = list_effects(String::new(), None, None);
        assert_eq!(all.len(), or_core::catalog().len());
        assert!(all.iter().any(|entry| entry.id == "iris_circle_transition"));
    }

    /// A query narrows, a category narrows, and an unknown category is not a crash
    /// — it is an unnamed filter, which an untyped box produces.
    #[test]
    fn filters_narrow_and_unknown_filters_do_not_fail() {
        let warm = list_effects("warm".to_owned(), None, None);
        // `warm` is a word more than one entry can honestly carry — a temperature
        // control and a warm light leak both answer to it — so this lane asserts
        // that the search finds the temperature entry rather than that it finds
        // *only* it. Pinning the count made adding a tag to a different entry look
        // like a search regression.
        let temperature = warm
            .iter()
            .find(|entry| entry.id == "temperature")
            .unwrap_or_else(|| panic!("warm must find temperature, got {warm:?}"));
        // The value travels with the entry, so applying it writes a real amount
        // instead of depending on the app duplicating the default.
        assert_eq!(temperature.amount_milli, Some(300));
        assert!(
            warm.len() < list_effects(String::new(), None, None).len(),
            "a query must narrow the list"
        );

        let colour = list_effects(String::new(), Some("colour".to_owned()), None);
        assert!(colour.iter().all(|entry| entry.category == "colour"));

        assert_eq!(
            list_effects(String::new(), Some("nonsense".to_owned()), None).len(),
            or_core::catalog().len()
        );
    }

    /// A swatch comes back as a PNG a `Image.memory` can draw, and an unknown id
    /// comes back as a report rather than an exception the UI has to catch.
    #[test]
    fn a_swatch_encodes_and_an_unknown_id_reports_itself() {
        let warm = preview_effect("temperature".to_owned(), 96, 54);
        assert!(warm.ok, "{}", warm.message);
        assert_eq!(&warm.png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!((warm.width, warm.height), (96, 54));

        let missing = preview_effect("not_an_effect".to_owned(), 96, 54);
        assert!(!missing.ok);
        assert_eq!(missing.code, "EFFECT_NOT_FOUND");
        assert!(missing.png.is_empty());
    }

    /// A transition preview travels by its wire name and comes back as a PNG.
    #[test]
    fn a_transition_preview_encodes_and_an_unknown_kind_reports_itself() {
        let wipe = preview_transition("wipe".to_owned(), 5_000, 96, 54);
        assert!(wipe.ok, "{}", wipe.message);
        assert_eq!(&wipe.png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!((wipe.width, wipe.height), (96, 54));

        let missing = preview_transition("not_a_transition".to_owned(), 5_000, 96, 54);
        assert!(
            !missing.ok,
            "an unknown kind must not be drawn as something else"
        );
        assert_eq!(missing.code, "TRANSITION_NOT_FOUND");
        assert!(missing.png.is_empty());
    }

    /// A renderer failure reads the same from every preview surface.
    ///
    /// The three previews used to format this string themselves, and they had
    /// already disagreed: the effect swatch used Display and the transition used
    /// Debug, so one surface said `no usable wgpu adapter: …` and the other
    /// `AdapterUnavailable { message: "…" }` for the same failure. Pinned here
    /// because it is the half of the consolidation no screenshot can show — a
    /// broken swatch is silently skipped by the panel, so nobody would ever read
    /// the string that had drifted.
    #[test]
    fn a_renderer_failure_is_written_for_a_person_on_every_surface() {
        let failed = EffectPreviewView::from_pixels(
            96,
            54,
            "EFFECT_PREVIEW_FAILED",
            Err(or_render::RenderError::NoCompiledBackend),
        );
        assert!(!failed.ok);
        assert_eq!(failed.code, "EFFECT_PREVIEW_FAILED");
        assert_eq!(
            failed.message, "no wgpu backend is compiled for this target",
            "the Display sentence, not the Debug struct"
        );
        assert!(failed.png.is_empty());
        assert_eq!((failed.width, failed.height), (96, 54));

        // The ENCODE half keeps the code the encoder reported rather than the
        // surface's failure code: a caller that cannot encode has a different
        // problem from one whose renderer is missing.
        let unencodable =
            EffectPreviewView::from_pixels(96, 54, "EFFECT_PREVIEW_FAILED", Ok(vec![0u8; 8]));
        assert!(!unencodable.ok);
        assert_eq!(unencodable.code, "MOTION_INVALID_CANVAS");
        assert!(!unencodable.message.is_empty());
        assert!(unencodable.png.is_empty());
    }

    /// The progress a caller asked for is the progress that was drawn.
    ///
    /// Without this, a bridge that dropped its argument would still return a
    /// plausible picture at every position, and the picker would animate one
    /// frame forever.
    #[test]
    fn the_preview_draws_the_progress_it_was_given() {
        let almost_nothing = preview_transition("wipe".to_owned(), 100, 96, 54);
        let almost_everything = preview_transition("wipe".to_owned(), 9_900, 96, 54);
        assert!(almost_nothing.ok && almost_everything.ok);
        assert_ne!(
            almost_nothing.png, almost_everything.png,
            "a wipe at 1 % and at 99 % are not the same picture"
        );
    }

    /// An absurd size is clamped, not refused: a preview is a preview.
    #[test]
    fn a_swatch_size_is_clamped() {
        let tiny = preview_effect("contrast".to_owned(), 0, 0);
        assert!(tiny.ok);
        assert_eq!((tiny.width, tiny.height), (16, 16));
        let huge = preview_effect("contrast".to_owned(), 10_000, 10_000);
        assert!(huge.ok);
        assert_eq!((huge.width, huge.height), (512, 512));
    }
}

/// One saved look, as the browser needs it.
#[derive(Clone, Debug)]
pub struct EffectPresetView {
    pub name: String,
    pub slug: String,
    pub effect_count: u32,
    pub bypassed_count: u32,
    /// The compositing mode's wire name, or empty when the look does not set one.
    pub blend: String,
    /// One short line naming what the look does, so a menu entry is readable
    /// without opening it.
    pub summary: String,
    /// The effects and the values they carry, so applying a look can fill the
    /// same fields a catalogue pick fills.
    pub effects: Vec<EffectPresetEntryView>,
    /// The licence a person stated for the look, or empty when they stated none.
    ///
    /// A separate string rather than folded into the summary: a browser row is
    /// read at a glance and a shipping check is read by a program, and one string
    /// cannot serve both. Empty means "nobody said", which is different from
    /// "All rights reserved" and must not be rendered as it.
    pub licence: String,
    /// Whether using this look in a shipped video requires a credit line.
    pub needs_credit: bool,
    /// Whether the licence permits a paid video.
    pub commercial_use: bool,
    /// Who made the thing the look came from.
    pub author: String,
    /// Where it came from.
    pub origin: String,
    /// What the look was built from, in the person's own words.
    pub source: String,
    /// The credit line to print, or empty when none is owed or it cannot be named.
    pub attribution: String,
}

/// One effect inside a saved look or a track stack, with the value it carries.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectPresetEntryView {
    pub id: String,
    pub amount_milli: Option<i32>,
    pub radius_milli: Option<u32>,
    pub levels: Option<u8>,
    pub bypassed: bool,
}

/// What a person reaches for, as the browser shows it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EffectUsageView {
    /// Starred ids, in the order they were starred.
    pub favourites: Vec<String>,
    /// Recently used ids, newest first.
    pub recent: Vec<String>,
}

impl EffectUsageView {
    fn from_usage(usage: &or_core::EffectUsage) -> Self {
        Self {
            favourites: usage.favourites.clone(),
            recent: usage.recent.clone(),
        }
    }
}

/// The stored history with every id the catalogue no longer holds dropped.
///
/// The pruning happens on the way out rather than in the panel: an id that no
/// longer matches an entry is a button that can only fail, and the read path is
/// the one place that can know.
fn known_usage() -> or_core::EffectUsage {
    let mut usage = or_core::UsageStore::default().load();
    usage.retain_known(|id| or_core::catalog_entry(id).is_some());
    usage
}

/// The favourites and recents, pruned to what this build can apply.
pub fn effect_usage() -> EffectUsageView {
    EffectUsageView::from_usage(&known_usage())
}

/// Stars or unstars one catalogue id, and returns the whole history.
pub fn toggle_effect_favourite(id: String) -> EffectUsageView {
    let store = or_core::UsageStore::default();
    let usage =
        store.toggle_favourite(&id, |candidate| or_core::catalog_entry(candidate).is_some());
    let mut usage = usage;
    usage.retain_known(|candidate| or_core::catalog_entry(candidate).is_some());
    EffectUsageView::from_usage(&usage)
}

/// Records that an effect was applied, moving it to the front of the recents.
pub fn record_effect_use(id: String) -> EffectUsageView {
    let mut usage = or_core::UsageStore::default().record_use(&id);
    usage.retain_known(|candidate| or_core::catalog_entry(candidate).is_some());
    EffectUsageView::from_usage(&usage)
}

/// Every saved look, sorted by name.
pub fn list_effect_presets() -> Vec<EffectPresetView> {
    or_core::PresetStore::default()
        .list()
        .into_iter()
        .map(preset_view)
        .collect()
}

/// One saved look, in the shape a listing and a credits page both read.
///
/// Split out from the listing so a lane can ask what one preset says about itself
/// without writing to the person's own preset store: `list_effect_presets` reads
/// the default root, and a test that did the same would pass or fail depending on
/// what the person running it has saved.
fn preset_view(preset: or_core::EffectPreset) -> EffectPresetView {
    let slug = preset.slug();
    let bypassed = (0..preset.effects.len())
        .filter(|index| preset.bypassed & (1 << index) != 0)
        .count() as u32;
    let labels: Vec<&str> = preset
        .effects
        .iter()
        .map(|effect| effect.wire_name())
        .collect();
    let entries = preset
        .effects
        .iter()
        .enumerate()
        .map(|(index, effect)| {
            let (amount_milli, radius_milli, levels) = effect_values(effect);
            EffectPresetEntryView {
                id: effect.wire_name().to_owned(),
                amount_milli,
                radius_milli,
                levels,
                bypassed: preset.bypassed & (1 << index) != 0,
            }
        })
        .collect();
    EffectPresetView {
        effects: entries,
        summary: if labels.is_empty() {
            format!("{} — no effects", preset.name)
        } else {
            format!("{} — {}", preset.name, labels.join(", "))
        },
        name: preset.name,
        slug,
        effect_count: preset.effects.len() as u32,
        bypassed_count: bypassed,
        blend: preset
            .blend
            .map(|blend| blend.wire_name().to_owned())
            .unwrap_or_default(),
        licence: preset.provenance.licence.name.clone(),
        needs_credit: preset.provenance.needs_credit(),
        commercial_use: preset.provenance.licence.allows_a_paid_video(),
        author: preset.provenance.author.clone(),
        origin: preset.provenance.origin.clone(),
        source: preset.provenance.source.clone(),
        attribution: preset.provenance.attribution_line().unwrap_or_default(),
    }
}

/// The value one effect carries, in the shape a field expects.
pub(crate) fn effect_values(
    effect: &or_core::EffectReference,
) -> (Option<i32>, Option<u32>, Option<u8>) {
    match *effect {
        or_core::EffectReference::Brightness { amount_milli }
        | or_core::EffectReference::Exposure {
            stops_milli: amount_milli,
        }
        | or_core::EffectReference::Temperature { amount_milli }
        | or_core::EffectReference::Tint { amount_milli }
        | or_core::EffectReference::Vibrance { amount_milli } => {
            (Some(i32::from(amount_milli)), None, None)
        }
        or_core::EffectReference::HueRotate { degrees_milli } => (Some(degrees_milli), None, None),
        or_core::EffectReference::SpinBlur {
            sweep_milli_degrees,
        } => (Some(sweep_milli_degrees), None, None),
        or_core::EffectReference::ZoomBlur {
            amount_basis_points,
        } => (Some(i32::from(amount_basis_points)), None, None),
        or_core::EffectReference::ShadowHighlight {
            lift_basis_points,
            recover_basis_points,
        } => (
            Some(i32::from(lift_basis_points)),
            Some(u32::from(recover_basis_points)),
            None,
        ),
        or_core::EffectReference::Clarity {
            amount_basis_points,
            radius_milli,
        } => (
            Some(i32::from(amount_basis_points)),
            Some(radius_milli),
            None,
        ),
        or_core::EffectReference::Pixelate { size_milli } => (None, Some(size_milli), None),
        or_core::EffectReference::Glitch {
            distance_milli,
            band_milli,
        } => (
            Some(i32::try_from(band_milli).unwrap_or(i32::MAX)),
            Some(distance_milli),
            None,
        ),
        or_core::EffectReference::EdgeDetect {
            amount_basis_points,
        }
        | or_core::EffectReference::Sketch {
            amount_basis_points,
        } => (Some(i32::from(amount_basis_points)), None, None),
        or_core::EffectReference::Vhs {
            chroma_shift_milli,
            scanline_basis_points,
        } => (
            Some(i32::from(scanline_basis_points)),
            Some(chroma_shift_milli),
            None,
        ),
        or_core::EffectReference::Glow {
            radius_milli,
            amount_basis_points,
        } => (
            Some(i32::from(amount_basis_points)),
            Some(radius_milli),
            None,
        ),
        or_core::EffectReference::Grain {
            amount_basis_points,
            size_hundredths,
        } => (
            Some(i32::from(amount_basis_points)),
            Some(u32::from(size_hundredths)),
            None,
        ),
        or_core::EffectReference::MotionBlur {
            distance_milli,
            angle_milli_degrees,
        } => (
            Some(i32::try_from(distance_milli).unwrap_or(i32::MAX)),
            Some(u32::try_from(angle_milli_degrees).unwrap_or(0)),
            None,
        ),
        or_core::EffectReference::Contrast { amount_milli }
        | or_core::EffectReference::Saturation { amount_milli }
        | or_core::EffectReference::Vignette { amount_milli } => {
            (Some(i32::from(amount_milli)), None, None)
        }
        or_core::EffectReference::GaussianBlur { radius_milli } => (None, Some(radius_milli), None),
        or_core::EffectReference::Sharpen {
            amount_milli,
            radius_milli,
        } => (Some(i32::from(amount_milli)), Some(radius_milli), None),
        or_core::EffectReference::Posterize { levels } => (None, None, Some(levels)),
    }
}

/// A library refusal's own code and sentence.
///
/// A `.cube` that does not parse is the case this exists for: the library wraps
/// the parser's error, and reporting the wrapper would answer `LUT_INVALID` for a
/// file missing its header, one whose values are not numbers and one declaring
/// both a 1D and a 3D size — three different mistakes with three different
/// sentences. The parser's code is the one a person can act on.
fn lut_refusal(error: &or_core::LutLibraryError) -> (&'static str, String) {
    match error {
        or_core::LutLibraryError::Invalid(inner) => (inner.code(), inner.message().to_owned()),
        other => (other.code(), other.message()),
    }
}

/// Where the presets live, so the panel can say it rather than looking empty.
pub fn effect_preset_root() -> String {
    or_core::PresetStore::default().root().display().to_string()
}

/// Saves the selected clip's current look under a name.
///
/// The clip is read rather than the panel's unsaved fields, because a preset that
/// captured what was typed but never applied would store a look the project does
/// not have.
pub fn save_effect_preset(
    handle: &ProjectHostHandle,
    track_id: String,
    clip_id: String,
    name: String,
    terms: PresetTermsInput,
) -> EffectPresetSaveView {
    let track = TrackId::from_str(&track_id);
    let clip = ClipId::from_str(&clip_id);
    let (Ok(track), Ok(clip)) = (track, clip) else {
        return EffectPresetSaveView::failed("PRESET_INVALID_ID", "That clip could not be read.");
    };
    let Some(state) = handle.clip_in_track(track, clip) else {
        return EffectPresetSaveView::failed("PRESET_NO_CLIP", "Select a clip first.");
    };
    let or_core::ClipSettings::Visual(visual) = state.settings else {
        return EffectPresetSaveView::failed(
            "PRESET_NOT_VISUAL",
            "Only a video, text or caption clip has a look to save.",
        );
    };
    let mut preset = or_core::EffectPreset::from_visual(&visual);
    preset.name = name;
    // The four booleans are not parameters: the licence NAME decides them, through
    // the same vocabulary the catalogue and the asset library use, so a person who
    // types "CC BY 4.0" does not also have to tick three boxes and get one wrong.
    preset.provenance = or_core::PresetProvenance {
        licence: or_core::UserAssetLicence::from_name(&terms.licence),
        author: terms.author,
        origin: terms.origin,
        source: terms.source,
    };
    match or_core::PresetStore::default().save(&preset) {
        Ok(file) => EffectPresetSaveView {
            ok: true,
            code: String::new(),
            message: format!("Saved {}", preset.name),
            file: file.display().to_string(),
        },
        Err(error) => EffectPresetSaveView::failed(error.code(), error.message()),
    }
}

/// The terms a saved look came under, as one value.
///
/// A struct rather than four more parameters, for the reason the store's own
/// facts are a struct: the licence, the author, the origin and the source travel
/// together, and a caller passing them positionally is one transposition away
/// from crediting the wrong person. It is also what keeps the save signature
/// readable at the call site, where `name` and `licence` sit next to each other
/// and both are free text.
#[derive(Clone, Debug, Default)]
pub struct PresetTermsInput {
    /// The licence as its own author names it; empty means nobody stated one.
    pub licence: String,
    pub author: String,
    pub origin: String,
    pub source: String,
}

/// The result of saving a preset.
#[derive(Clone, Debug)]
pub struct EffectPresetSaveView {
    pub ok: bool,
    pub code: String,
    pub message: String,
    pub file: String,
}

impl EffectPresetSaveView {
    fn failed(code: &str, message: &str) -> Self {
        Self {
            ok: false,
            code: code.to_owned(),
            message: message.to_owned(),
            file: String::new(),
        }
    }
}

/// Removes a saved look.
pub fn delete_effect_preset(name: String) -> bool {
    or_core::PresetStore::default()
        .delete(&name)
        .unwrap_or(false)
}

/// One saved transition, in the shape a picker draws.
///
/// The duration travels as a numerator and a denominator rather than as a float,
/// because the number that matters is which FRAME the cut lands on: a transition
/// stored as 0.333 s is rounded differently by the preview and the encoder, and a
/// preset that applies a different length than it was saved with is worse than no
/// preset at all.
#[derive(Clone, Debug, PartialEq)]
pub struct TransitionPresetView {
    pub name: String,
    pub slug: String,
    pub kind: String,
    /// What the kind is called in a menu, so a picker does not print `whip_pan`.
    pub kind_label: String,
    pub duration_numerator: i64,
    pub duration_denominator: u32,
    /// How the join spends its time, as the same code the visual view uses, so
    /// applying a preset reproduces the curve it was saved with instead of the
    /// one the engine happens to default to.
    pub easing: u8,
    /// The curve's word, for a list that has no chip to draw.
    pub easing_label: String,
    /// One line naming the transition, its length and its curve.
    pub summary: String,
    /// Which cut this preset belongs to, as the engine's wire name.
    ///
    /// A preset is a transition ON AN EDGE: the same kind and length read
    /// differently arriving and leaving, and applying an outgoing preset to the
    /// incoming cut is a different join from the one that was saved.
    pub side: String,
    /// The side's word, for a list that has no chip to draw.
    pub side_label: String,
    /// The licence this cut came under, as its own author names it; empty when
    /// nobody stated one.
    pub licence: String,
    pub needs_credit: bool,
    pub commercial_use: bool,
    pub author: String,
    pub origin: String,
    pub source: String,
    /// The line a credits page prints, empty when no credit is owed.
    pub attribution: String,
}

/// Every saved transition, sorted by name.
pub fn list_transition_presets() -> Vec<TransitionPresetView> {
    or_core::TransitionPresetStore::default()
        .list()
        .into_iter()
        .filter_map(|preset| transition_preset_view(&preset))
        .collect()
}

/// One row of the listing, or nothing when the file names a kind or a duration
/// this build cannot apply.
///
/// A stored file that cannot become a reference is DROPPED rather than drawn,
/// because a menu entry that fails when chosen is worse than one that is absent:
/// the store already refuses it, and this is the same rule on the read path.
fn transition_preset_view(preset: &or_core::TransitionPreset) -> Option<TransitionPresetView> {
    preset.validate().ok()?;
    let reference = preset.to_reference().ok()?;
    Some(TransitionPresetView {
        name: preset.name.clone(),
        slug: preset.slug(),
        kind: reference.kind.wire_name().to_owned(),
        kind_label: reference.kind.label().to_owned(),
        duration_numerator: reference.duration.numerator(),
        duration_denominator: reference.duration.denominator(),
        easing: crate::api::project::transition_easing_code(reference.easing),
        easing_label: reference.easing.label().to_owned(),
        summary: format!(
            "{} for {}/{} ({}), {}",
            reference.kind.label(),
            reference.duration.numerator(),
            reference.duration.denominator(),
            reference.easing.label().to_lowercase(),
            preset.side.label().to_lowercase()
        ),
        side: preset.side.wire_name().to_owned(),
        side_label: preset.side.label().to_owned(),
        licence: preset.provenance.licence.name.clone(),
        needs_credit: preset.provenance.needs_credit(),
        commercial_use: preset.provenance.licence.allows_commercial_use,
        author: preset.provenance.author.clone(),
        origin: preset.provenance.origin.clone(),
        source: preset.provenance.source.clone(),
        attribution: preset.provenance.attribution_line().unwrap_or_default(),
    })
}

/// Where the transition presets live, so a panel can say it rather than looking
/// empty.
pub fn transition_preset_root() -> String {
    or_core::TransitionPresetStore::default()
        .root()
        .display()
        .to_string()
}

/// Saves one of a clip's transitions under a name.
///
/// `outgoing` selects the cut at the end of the clip instead of the one at its
/// start. The clip is read from the project rather than from the panel's unsaved
/// fields, because a preset that captured a transition nobody applied would store
/// something the project does not have.
pub fn save_transition_preset(
    handle: &ProjectHostHandle,
    track_id: String,
    clip_id: String,
    name: String,
    outgoing: bool,
    terms: PresetTermsInput,
) -> TransitionPresetSaveView {
    let track = TrackId::from_str(&track_id);
    let clip = ClipId::from_str(&clip_id);
    let (Ok(track), Ok(clip)) = (track, clip) else {
        return TransitionPresetSaveView::failed(
            "PRESET_INVALID_ID",
            "That clip could not be read.",
        );
    };
    let Some(state) = handle.clip_in_track(track, clip) else {
        return TransitionPresetSaveView::failed("PRESET_NO_CLIP", "Select a clip first.");
    };
    let or_core::ClipSettings::Visual(visual) = state.settings else {
        return TransitionPresetSaveView::failed(
            "PRESET_NOT_VISUAL",
            "Only a video, text or caption clip has a transition to save.",
        );
    };
    let reference = if outgoing {
        visual.transition_out
    } else {
        visual.transition_in
    };
    let Some(reference) = reference else {
        return TransitionPresetSaveView::failed(
            "PRESET_NO_TRANSITION",
            if outgoing {
                "That clip has no transition on its way out."
            } else {
                "That clip has no transition on its way in."
            },
        );
    };
    // The side the caller named is STORED, not merely used to pick the
    // reference: a preset that forgot it came back applying to the incoming cut
    // whatever edge it was captured from.
    let preset = or_core::TransitionPreset::from_reference(
        &name,
        or_core::TransitionSide::from_outgoing(outgoing),
        reference,
    )
    .with_provenance(or_core::PresetProvenance {
        licence: or_core::UserAssetLicence::from_name(&terms.licence),
        author: terms.author,
        origin: terms.origin,
        source: terms.source,
    });
    match or_core::TransitionPresetStore::default().save(&preset) {
        Ok(file) => TransitionPresetSaveView {
            ok: true,
            code: String::new(),
            message: format!("Saved {}", preset.name),
            file: file.display().to_string(),
        },
        Err(error) => TransitionPresetSaveView::failed(error.code(), error.message()),
    }
}

/// The result of saving a transition preset.
#[derive(Clone, Debug)]
pub struct TransitionPresetSaveView {
    pub ok: bool,
    pub code: String,
    pub message: String,
    pub file: String,
}

impl TransitionPresetSaveView {
    fn failed(code: &str, message: &str) -> Self {
        Self {
            ok: false,
            code: code.to_owned(),
            message: message.to_owned(),
            file: String::new(),
        }
    }
}

/// Removes a saved transition.
pub fn delete_transition_preset(name: String) -> bool {
    or_core::TransitionPresetStore::default()
        .delete(&name)
        .unwrap_or(false)
}

/// The reference a saved transition names, for a caller that means to apply it.
///
/// Answers `None` for a name the store does not hold, which a caller must treat
/// as "nothing to apply" rather than as a cross dissolve: a menu that silently
/// applied the wrong transition would be worse than one that did nothing.
pub fn transition_reference_for(name: String) -> Option<TransitionReferenceView> {
    let preset = or_core::TransitionPresetStore::default().get(&name)?;
    let reference = preset.to_reference().ok()?;
    Some(TransitionReferenceView {
        kind: reference.kind.wire_name().to_owned(),
        duration_numerator: reference.duration.numerator(),
        duration_denominator: reference.duration.denominator(),
    })
}

/// A transition a caller can ask the host to write onto a clip.
#[derive(Clone, Debug, PartialEq)]
pub struct TransitionReferenceView {
    pub kind: String,
    pub duration_numerator: i64,
    pub duration_denominator: u32,
}

#[cfg(test)]
mod preset_tests {
    use super::*;

    /// What a saved look says about itself comes back through the listing.
    ///
    /// The listing is what a picker and a credits page read, so the facts have to
    /// survive the store and the view: a licence recorded in memory and lost on the
    /// way out is a licence no export check can consult.
    #[test]
    fn a_saved_look_lists_the_licence_it_was_saved_with() {
        let directory =
            std::env::temp_dir().join(format!("or-preset-prov-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&directory).unwrap();
        let store = or_core::PresetStore::at(&directory);

        let mut credited = or_core::EffectPreset::from_visual(&or_core::VisualSettings::default());
        credited.name = "Teal Orange".to_owned();
        credited.provenance = or_core::PresetProvenance {
            licence: or_core::UserAssetLicence::from_name("CC BY 4.0"),
            author: "Sam Rivera".to_owned(),
            origin: "https://example.invalid/shop".to_owned(),
            source: "Teal Orange LUT".to_owned(),
        };
        store.save(&credited).expect("saved");

        let mut own = or_core::EffectPreset::from_visual(&or_core::VisualSettings::default());
        own.name = "House Look".to_owned();
        store.save(&own).expect("saved");

        let listed = store.list();
        let _ = std::fs::remove_dir_all(&directory);

        let listed: Vec<EffectPresetView> = listed.into_iter().map(preset_view).collect();
        let credited = listed
            .iter()
            .find(|view| view.name == "Teal Orange")
            .expect("the credited look");
        assert_eq!(credited.licence, "CC BY 4.0");
        assert!(credited.needs_credit);
        assert!(credited.commercial_use);
        assert_eq!(credited.author, "Sam Rivera");
        assert_eq!(credited.origin, "https://example.invalid/shop");
        assert_eq!(
            credited.attribution, "Teal Orange LUT by Sam Rivera (CC BY 4.0)",
            "a credits page prints this line as it stands"
        );

        let own = listed
            .iter()
            .find(|view| view.name == "House Look")
            .expect("the look the person made");
        assert_eq!(own.licence, "", "nothing was stated, so nothing is claimed");
        assert!(!own.needs_credit);
        assert_eq!(own.attribution, "");
    }

    #[test]
    fn the_browser_lists_a_saved_look_with_a_line_that_says_what_it_does() {
        // A menu entry that only says "Warm Film" tells a person nothing about
        // whether it is the grade they remember, so the summary names the effects.
        let directory =
            std::env::temp_dir().join(format!("or-preset-view-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&directory).unwrap();
        let store = or_core::PresetStore::at(&directory);
        let mut preset = or_core::EffectPreset::from_visual(&or_core::VisualSettings {
            effects: vec![
                or_core::EffectReference::Exposure { stops_milli: 1_000 },
                or_core::EffectReference::Vignette { amount_milli: 800 },
            ],
            ..or_core::VisualSettings::default()
        });
        preset.name = "Warm Film".to_owned();
        preset.bypassed = 0b10;
        store.save(&preset).expect("saved");

        let views: Vec<EffectPresetView> = store
            .list()
            .into_iter()
            .map(|preset| {
                let slug = preset.slug();
                let bypassed = (0..preset.effects.len())
                    .filter(|index| preset.bypassed & (1 << index) != 0)
                    .count() as u32;
                let labels: Vec<&str> = preset
                    .effects
                    .iter()
                    .map(|effect| effect.wire_name())
                    .collect();
                EffectPresetView {
                    effects: Vec::new(),
                    summary: format!("{} — {}", preset.name, labels.join(", ")),
                    name: preset.name,
                    slug,
                    effect_count: preset.effects.len() as u32,
                    bypassed_count: bypassed,
                    blend: String::new(),
                    licence: String::new(),
                    needs_credit: false,
                    commercial_use: false,
                    author: String::new(),
                    origin: String::new(),
                    source: String::new(),
                    attribution: String::new(),
                }
            })
            .collect();
        let _ = std::fs::remove_dir_all(&directory);

        assert_eq!(views.len(), 1);
        assert_eq!(views[0].name, "Warm Film");
        assert_eq!(views[0].effect_count, 2);
        assert_eq!(views[0].bypassed_count, 1);
        assert!(
            views[0].summary.contains("exposure"),
            "{}",
            views[0].summary
        );
        assert!(
            views[0].summary.contains("vignette"),
            "{}",
            views[0].summary
        );
    }
    #[test]
    fn a_saved_transition_is_listed_with_a_line_a_menu_can_show() {
        // A menu entry reading "Whip third" does not say what it will do, so the
        // summary names the kind and the length in the same breath.
        let directory =
            std::env::temp_dir().join(format!("or-transition-view-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&directory).unwrap();
        let store = or_core::TransitionPresetStore::at(&directory);
        let saved = or_core::TransitionPreset::from_reference(
            "Whip third",
            or_core::TransitionSide::Leaving,
            or_core::TransitionReference {
                kind: or_core::TransitionKind::WhipPan,
                duration: or_core::RationalTime::new(1, 3).unwrap(),
                easing: or_core::TransitionEasing::EaseOut,
            },
        );
        store.save(&saved).expect("saved");

        let view = transition_preset_view(&saved).expect("a view");
        assert_eq!(view.kind, "whip_pan");
        assert_eq!(view.kind_label, "Whip pan");
        assert_eq!((view.duration_numerator, view.duration_denominator), (1, 3));
        // The curve travels with the preset: applying one must reproduce the join
        // it was captured from, not the engine's default.
        assert_eq!(view.easing, 2, "settling");
        assert_eq!(view.easing_label, "Settling");
        assert_eq!(
            view.summary, "Whip pan for 1/3 (settling), outgoing",
            "the line must name the transition, its length, its curve AND the cut \
             it belongs to: a menu entry that said only the kind and the length \
             would let somebody apply an outgoing join to an incoming edge"
        );
        // The side is a field as well as a word in the line, because applying a
        // preset reads the field and the line is only what a menu prints.
        assert_eq!(view.side, "out");
        assert_eq!(view.side_label, "Outgoing");
        std::fs::remove_dir_all(directory).ok();
    }

    /// A saved cut lists the terms it came under, on the same rule as a look.
    #[test]
    fn a_saved_cut_lists_the_licence_it_was_saved_with() {
        let terms = or_core::PresetProvenance {
            licence: or_core::UserAssetLicence::from_name("CC BY 4.0"),
            author: "Sam Rivera".to_owned(),
            origin: "https://example.invalid/pack".to_owned(),
            source: "Template Pack vol. 2".to_owned(),
        };
        let saved = or_core::TransitionPreset::from_reference(
            "Licensed whip",
            or_core::TransitionSide::Entering,
            or_core::TransitionReference {
                kind: or_core::TransitionKind::WhipPan,
                duration: or_core::RationalTime::new(1, 3).unwrap(),
                easing: or_core::TransitionEasing::Linear,
            },
        )
        .with_provenance(terms);
        let view = transition_preset_view(&saved).expect("a view");
        assert_eq!(view.licence, "CC BY 4.0");
        assert!(view.needs_credit);
        assert!(view.commercial_use);
        assert_eq!(view.author, "Sam Rivera");
        assert_eq!(view.source, "Template Pack vol. 2");
        assert_eq!(
            view.attribution, "Template Pack vol. 2 by Sam Rivera (CC BY 4.0)",
            "the line a credits page prints names the pack, its author and the licence"
        );

        // And a cut nobody licensed answers nothing rather than a reservation.
        let plain = or_core::TransitionPreset::from_reference(
            "Plain cut",
            or_core::TransitionSide::Entering,
            or_core::TransitionReference {
                kind: or_core::TransitionKind::CrossDissolve,
                duration: or_core::RationalTime::new(1, 2).unwrap(),
                easing: or_core::TransitionEasing::Linear,
            },
        );
        let plain = transition_preset_view(&plain).expect("a view");
        assert!(plain.licence.is_empty());
        assert!(!plain.needs_credit);
        assert!(
            plain.attribution.is_empty(),
            "no credit is owed, so no line is offered: {}",
            plain.attribution
        );
    }

    /// A preset captured from the outgoing cut is listed as outgoing.
    ///
    /// This is the whole defect the side fixes: the store took `outgoing` when
    /// saving, used it to pick which reference to read, and then threw it away,
    /// so every preset came back belonging to the incoming edge. The lane reads
    /// the VIEW, because that is what a picker applies from.
    #[test]
    fn the_cut_a_preset_was_captured_from_survives_into_the_view() {
        let leaving = or_core::TransitionPreset::from_reference(
            "Whip out",
            or_core::TransitionSide::Leaving,
            or_core::TransitionReference {
                kind: or_core::TransitionKind::WhipPan,
                duration: or_core::RationalTime::new(1, 3).unwrap(),
                easing: or_core::TransitionEasing::Linear,
            },
        );
        let entering = or_core::TransitionPreset::from_reference(
            "Whip in",
            or_core::TransitionSide::Entering,
            or_core::TransitionReference {
                kind: or_core::TransitionKind::WhipPan,
                duration: or_core::RationalTime::new(1, 3).unwrap(),
                easing: or_core::TransitionEasing::Linear,
            },
        );
        let out = transition_preset_view(&leaving).expect("a view");
        let incoming = transition_preset_view(&entering).expect("a view");
        assert_eq!(out.side, "out");
        assert_eq!(incoming.side, "in");
        assert!(
            out.summary.ends_with("outgoing"),
            "the menu line says which edge: {}",
            out.summary
        );
        assert!(
            incoming.summary.ends_with("incoming"),
            "the menu line says which edge: {}",
            incoming.summary
        );
    }

    /// A file naming a kind this build cannot draw is DROPPED from the listing.
    ///
    /// The store already refuses it on the write path; this is the same rule on
    /// the read path, because a menu entry that fails when chosen is worse than
    /// one that is not there.
    #[test]
    fn a_transition_this_build_cannot_apply_is_not_offered() {
        let unknown = or_core::TransitionPreset {
            schema: or_core::TRANSITION_PRESET_SCHEMA.to_owned(),
            name: "From the future".to_owned(),
            version: or_core::TRANSITION_PRESET_VERSION,
            kind: "warp_drive".to_owned(),
            duration: or_core::DurationFields {
                numerator: 1,
                denominator: 2,
            },
            easing: or_core::TransitionEasing::Linear,
            side: or_core::TransitionSide::Entering,
            provenance: or_core::PresetProvenance::default(),
        };
        assert!(
            transition_preset_view(&unknown).is_none(),
            "an unappliable preset must not reach a menu"
        );
    }
}

impl ProjectHostHandle {
    /// Every lookup table stored beside this project.
    ///
    /// The folder is part of the project, so the list travels from the host that
    /// knows the path rather than from a UI guess at the file location.
    pub fn list_luts(&self) -> Vec<ProjectLutView> {
        let Some(path) = self.host.project_path() else {
            return Vec::new();
        };
        or_core::LutLibrary::beside_project(&path)
            .list()
            .into_iter()
            .map(|stored| ProjectLutView {
                name: stored.name,
                size: stored.size as u32,
                is_3d: stored.is_3d,
            })
            .collect()
    }

    /// Stores a `.cube` file in the project's own table folder.
    ///
    /// The path is read HERE rather than handed to the engine as bytes: an
    /// eight-megabyte cap is about the FILE, so the size is asked of the
    /// filesystem before the text is loaded, and the text is what the library
    /// parses — so the folder can never hold a file this build would refuse to
    /// apply.
    ///
    /// An empty `name` takes the file's own stem, which is the name the table
    /// already has everywhere else and the rule `or lut import` applies. A name
    /// is what a clip stores, so a caller that typed one keeps it.
    pub fn import_lut(&self, path: String, name: String) -> ProjectLutImportView {
        let Some(project_path) = self.host.project_path() else {
            return ProjectLutImportView::failed(
                or_core::LutLibraryError::Storage.code(),
                "This project has no file on disk yet, so it has no lookup-table folder to write.",
            );
        };
        let file = std::path::Path::new(&path);
        let name = if name.trim().is_empty() {
            match file
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
            {
                Some(stem) => stem,
                None => {
                    return ProjectLutImportView::failed(
                        or_core::LutLibraryError::InvalidName.code(),
                        "That file has no name to store a table under.",
                    );
                }
            }
        } else {
            name
        };
        let metadata = match std::fs::metadata(file) {
            Ok(metadata) => metadata,
            Err(_) => {
                return ProjectLutImportView::failed(
                    or_core::LutLibraryError::Storage.code(),
                    "That .cube file could not be read.",
                );
            }
        };
        if metadata.len() > or_core::MAX_LUT_FILE_BYTES {
            let library = or_core::LutLibrary::beside_project(&project_path);
            return ProjectLutImportView::failed(
                or_core::LutLibraryError::TooLarge.code(),
                &format!(
                    "A .cube larger than 8 MB is not a table this build reads, so nothing was \
                     added to {}.",
                    library.root().display()
                ),
            );
        }
        let text = match std::fs::read_to_string(file) {
            Ok(text) => text,
            Err(_) => {
                return ProjectLutImportView::failed(
                    or_core::LutLibraryError::Invalid(or_core::LutError::NoHeader).code(),
                    "That file is not text, so it cannot be a .cube table.",
                );
            }
        };
        let library = or_core::LutLibrary::beside_project(&project_path);
        if let Err(error) = library.import(&name, &text) {
            let (code, message) = lut_refusal(&error);
            return ProjectLutImportView::failed(code, &message);
        }
        match library.load(&name) {
            Ok(lut) => ProjectLutImportView {
                ok: true,
                code: String::new(),
                message: format!("Added {name}"),
                name,
                size: lut.size() as u32,
                is_3d: lut.is_3d(),
            },
            Err(error) => {
                let (code, message) = lut_refusal(&error);
                ProjectLutImportView::failed(code, &message)
            }
        }
    }

    /// Removes a table from the project's folder. Answers whether one was there.
    ///
    /// A clip that names the table keeps its reference: the renderer already
    /// reports a name it cannot resolve, and rewriting a person's grade because
    /// they tidied a folder would be the app editing their project behind them.
    pub fn remove_lut(&self, name: String) -> bool {
        let Some(project_path) = self.host.project_path() else {
            return false;
        };
        or_core::LutLibrary::beside_project(&project_path)
            .remove(&name)
            .unwrap_or(false)
    }
}

#[cfg(test)]
mod track_stack_tests {
    use super::EffectPresetEntryView;
    use crate::api::project::effect_entries_view;
    use or_core::EffectReference;

    fn entry(id: &str, amount: Option<i32>, bypassed: bool) -> EffectPresetEntryView {
        EffectPresetEntryView {
            id: id.to_owned(),
            amount_milli: amount,
            radius_milli: None,
            levels: None,
            bypassed,
        }
    }

    /// The app reads a stack in the entry shape and writes it back in that shape,
    /// so a stack must survive a trip through the view unchanged.
    ///
    /// This is the round trip a person actually performs: open the panel, change
    /// one value, apply. If the shape loses a member or a bypass, the picture
    /// changes under them with no message.
    #[test]
    fn a_stack_survives_the_trip_through_the_entry_shape() {
        let stack = vec![
            EffectReference::Brightness { amount_milli: 250 },
            EffectReference::Contrast {
                amount_milli: 1_500,
            },
            EffectReference::GaussianBlur {
                radius_milli: 8_000,
            },
            EffectReference::Posterize { levels: 8 },
        ];
        // The middle entry is bypassed, so the bit pattern has a gap in it.
        let entries = effect_entries_view(&stack, 0b0100);
        assert_eq!(entries.len(), stack.len());
        assert!(entries[2].bypassed, "the third entry is the bypassed one");
        assert!(!entries[0].bypassed && !entries[1].bypassed && !entries[3].bypassed);

        let rebuilt: Vec<EffectReference> = entries
            .iter()
            .map(|entry| {
                EffectReference::from_wire_values(
                    &entry.id,
                    entry.amount_milli,
                    entry.radius_milli,
                    entry.levels,
                )
                .expect("every entry this bridge produced must build")
            })
            .collect();
        assert_eq!(rebuilt, stack, "the stack must come back identical");
    }

    /// A bypass bit is index-aligned with the stack, and a view that reorders the
    /// entries would silently bypass the wrong one.
    #[test]
    fn a_bypass_bit_names_the_entry_at_its_own_index() {
        let stack = vec![
            EffectReference::Brightness { amount_milli: 100 },
            EffectReference::Saturation {
                amount_milli: 2_000,
            },
        ];
        let entries = effect_entries_view(&stack, 0b01);
        assert!(entries[0].bypassed);
        assert!(!entries[1].bypassed);
        let entries = effect_entries_view(&stack, 0b10);
        assert!(!entries[0].bypassed);
        assert!(entries[1].bypassed);
    }

    /// An entry naming something this build cannot build must be refused by the
    /// write path rather than dropped: a stack that loses a member is a wrong
    /// picture with no message.
    #[test]
    fn an_unknown_entry_builds_nothing() {
        assert!(EffectReference::from_wire_values("not_an_effect", Some(1), None, None).is_none());
        // A known name with a missing required value is also nothing.
        assert!(EffectReference::from_wire_values("gaussian_blur", None, None, None).is_none());
        let _ = entry("brightness", Some(1), false);
    }
}

#[cfg(test)]
mod lut_import_tests {
    use super::{ProjectHostHandle, ProjectLutImportView};
    use crate::preview::PreviewRuntime;
    use or_core::ProjectFileSession;
    use or_ipc::LiveProjectHost;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    const WARM_FILM: &str = "LUT_1D_SIZE 3\n0.0 0.0 0.05\n0.5 0.45 0.4\n1.0 1.0 0.9\n";

    struct Scratch {
        directory: PathBuf,
        project: PathBuf,
    }

    impl Scratch {
        fn new(name: &str) -> Self {
            let directory = std::env::temp_dir().join(format!(
                "or-lut-import-{name}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .expect("a clock")
                    .as_nanos()
            ));
            std::fs::create_dir_all(&directory).expect("a temporary directory");
            let project = directory.join("tables.orproj");
            ProjectFileSession::create_new(project.clone(), "Tables").expect("a new project");
            Self { directory, project }
        }

        fn write(&self, name: &str, text: &str) -> String {
            let path = self.directory.join(name);
            std::fs::write(&path, text).expect("a written file");
            path.display().to_string()
        }

        fn host(&self) -> ProjectHostHandle {
            ProjectHostHandle {
                host: LiveProjectHost::in_process_with_runtimes(
                    ProjectFileSession::open(self.project.clone()).expect("the project opens"),
                    None,
                    None,
                    None,
                ),
                project_path: self.project.clone(),
                media_artifact_service: None,
                transcription_service: None,
                preview_runtime: Arc::new(PreviewRuntime::new()),
            }
        }

        fn folder(&self) -> PathBuf {
            or_core::LutLibrary::beside_project(&self.project)
                .root()
                .to_path_buf()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.directory);
        }
    }

    /// Adding a picked `.cube` stores it under the file's own name, and the list
    /// the inspector reloads afterwards is the authority on what arrived.
    ///
    /// This is the round trip the panel performs: pick a file, import, reload the
    /// dropdown. A table written but not listed would leave a person unable to
    /// pick the file they just chose.
    #[test]
    fn a_picked_cube_is_stored_under_its_own_name_and_listed() {
        let scratch = Scratch::new("named");
        let host = scratch.host();
        let source = scratch.write("warm-film.cube", WARM_FILM);

        let imported: ProjectLutImportView = host.import_lut(source, String::new());
        assert!(imported.ok, "the table was refused: {}", imported.message);
        assert_eq!(
            imported.name, "warm-film",
            "the stem is the name a clip stores"
        );
        assert_eq!(imported.size, 3);
        assert!(!imported.is_3d);
        assert!(
            scratch.folder().join("warm-film.cube").is_file(),
            "the table was not written into {}",
            scratch.folder().display()
        );
        let listed: Vec<String> = host.list_luts().into_iter().map(|lut| lut.name).collect();
        assert_eq!(listed, vec!["warm-film".to_owned()]);
    }

    /// A name a person typed is the name the clip will carry.
    #[test]
    fn a_stated_name_is_the_name_it_is_stored_under() {
        let scratch = Scratch::new("stated");
        let host = scratch.host();
        let source = scratch.write("anything.cube", WARM_FILM);

        let imported = host.import_lut(source, "House Warm".to_owned());
        assert!(imported.ok, "the table was refused: {}", imported.message);
        assert_eq!(imported.name, "House Warm");
        assert!(scratch.folder().join("House Warm.cube").is_file());
    }

    /// A file that is not a table this build reads is refused BY NAME, and the
    /// folder is left as it was: `import` parses before it writes, so a refusal
    /// here is what keeps an unreadable `.cube` out of a project.
    #[test]
    fn a_cube_that_does_not_parse_is_refused_and_writes_nothing() {
        let scratch = Scratch::new("invalid");
        let host = scratch.host();
        let source = scratch.write("broken.cube", "0.0 0.0 0.0\n");

        let imported = host.import_lut(source, String::new());
        assert!(!imported.ok);
        assert_eq!(imported.code, "LUT_NO_HEADER");
        assert_eq!(
            imported.message,
            "A .cube file needs a LUT_1D_SIZE or LUT_3D_SIZE line before its values."
        );
        assert!(
            host.list_luts().is_empty(),
            "a refused table must not appear in the folder"
        );
    }

    /// An eight-megabyte cap is about the file, so it is answered from the
    /// filesystem rather than after loading the text.
    #[test]
    fn a_file_past_the_cap_is_refused_before_it_is_read() {
        let scratch = Scratch::new("too-large");
        let host = scratch.host();
        let path = scratch.directory.join("huge.cube");
        std::fs::write(&path, WARM_FILM).expect("a table");
        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .expect("the file opens");
        file.set_len(or_core::MAX_LUT_FILE_BYTES + 1)
            .expect("the file is grown");

        let imported = host.import_lut(path.display().to_string(), String::new());
        assert!(!imported.ok);
        assert_eq!(imported.code, "LUT_TOO_LARGE");
        assert!(
            imported.message.contains("not a table this build reads"),
            "the refusal has to say why: {}",
            imported.message
        );
        assert!(host.list_luts().is_empty());
    }

    /// Removing a table answers whether one was there, and asking twice is not
    /// an error: the second answer is simply `false`.
    #[test]
    fn removing_a_table_says_whether_one_was_there() {
        let scratch = Scratch::new("remove");
        let host = scratch.host();
        let source = scratch.write("warm-film.cube", WARM_FILM);
        assert!(host.import_lut(source, String::new()).ok);

        assert!(host.remove_lut("warm-film".to_owned()));
        assert!(host.list_luts().is_empty());
        assert!(!host.remove_lut("warm-film".to_owned()));
    }

    /// The root the refusal names is the folder beside the project, so a person
    /// can open it.
    #[test]
    fn the_folder_is_the_one_beside_the_project() {
        let scratch = Scratch::new("folder");
        let folder = scratch.folder();
        let root: &Path = Path::new(&folder);
        assert_eq!(
            root.file_name().and_then(|name| name.to_str()),
            Some(".tables.or-luts")
        );
    }
}
