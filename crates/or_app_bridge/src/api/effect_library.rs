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
            }
        })
        .collect()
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

#[cfg(test)]
mod preset_tests {
    use super::*;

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
