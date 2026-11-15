//! The effect and transition catalogue, and preview swatches, for the browser.
//!
//! The catalogue itself is `or_core::effect_catalog` — data plus pure policy — so
//! this module is only the boundary: it hands the app the same entries the CLI
//! prints, and a swatch drawn by the renderer's own effect path. Nothing here
//! decides what an effect is; that would be a second source of truth.

use or_core::{EffectCatalogEntry, EffectCategory, EffectTarget};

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

/// A swatch for one entry, drawn by the renderer.
///
/// The size is clamped rather than refused: a swatch is a preview, and a caller
/// that asks for something absurd should get a small picture rather than an error
/// that hides the catalogue.
pub fn preview_effect(id: String, width: u32, height: u32) -> EffectPreviewView {
    let width = width.clamp(16, 512);
    let height = height.clamp(16, 512);
    let Some(entry) = or_core::catalog_entry(&id) else {
        return EffectPreviewView {
            ok: false,
            code: "EFFECT_NOT_FOUND".to_owned(),
            message: format!("no catalogue entry is named {id}"),
            png: Vec::new(),
            width,
            height,
        };
    };
    match or_render::effect_preview(&entry, width, height) {
        Ok(pixels) => match or_render::encode_png(width, height, &pixels) {
            Ok(png) => EffectPreviewView {
                ok: true,
                code: String::new(),
                message: String::new(),
                png,
                width,
                height,
            },
            Err(error) => EffectPreviewView {
                ok: false,
                code: error.code().to_owned(),
                message: format!("{error:?}"),
                png: Vec::new(),
                width,
                height,
            },
        },
        Err(error) => EffectPreviewView {
            ok: false,
            code: "EFFECT_PREVIEW_FAILED".to_owned(),
            message: format!("{error}"),
            png: Vec::new(),
            width,
            height,
        },
    }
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(warm.len(), 1);
        assert_eq!(warm[0].id, "temperature");
        // The value travels with the entry, so applying it writes a real amount
        // instead of depending on the app duplicating the default.
        assert_eq!(warm[0].amount_milli, Some(300));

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
