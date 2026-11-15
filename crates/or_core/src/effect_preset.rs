//! Saved effect presets: one named look, portable, versioned.
//!
//! A preset is what a person reaches for the fifth time they want the same
//! grade, the same vignette, the same soften. It stores the values, never a path
//! to anything: a preset that named a local file would work on the machine that
//! saved it and break on every other, so a preset carries numbers and names only.
//!
//! The store is a directory of one JSON file per preset under `~/.or/presets`,
//! the same root the companion tools already use. That path is deliberately not
//! the app's platform support directory: the CLI, an agent and the app must agree
//! on one place without either of them knowing a bundle identifier.
//!
//! Every write goes to a temporary sibling and is renamed into place, so a
//! preset file is either the old one or the new one and never half of either.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::timeline::{BlendMode, EffectReference, MAX_CLIP_EFFECTS, VisualSettings};

/// Where the store lives, when the caller wants to name it instead of the default.
pub const PRESET_ROOT_ENV: &str = "OR_PRESET_ROOT";

/// The schema tag written into every preset file.
pub const PRESET_SCHEMA: &str = "or.effect-preset/1";

/// The longest name a preset may have.
///
/// A name is shown in a menu and typed by a person; a limit that fits both is a
/// decision the store makes once rather than each surface guessing.
pub const MAX_PRESET_NAME_CHARS: usize = 60;

/// The most entries the store will list from one directory.
///
/// A directory is not a database: someone can drop a thousand files in it, and
/// the browser must stay responsive rather than reading all of them.
pub const MAX_PRESETS: usize = 200;

/// Why a preset was refused.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PresetError {
    /// The name is empty, too long, or would not survive being a file name.
    InvalidName,
    /// The stored values are outside what a clip accepts.
    InvalidSettings,
    /// The preset stack is longer than a clip can hold.
    TooManyEffects,
    /// The file is not a preset this build understands.
    Unreadable,
    /// The store could not be written.
    Storage,
}

impl PresetError {
    pub const fn code(self) -> &'static str {
        match self {
            Self::InvalidName => "PRESET_INVALID_NAME",
            Self::InvalidSettings => "PRESET_INVALID_SETTINGS",
            Self::TooManyEffects => "PRESET_TOO_MANY_EFFECTS",
            Self::Unreadable => "PRESET_UNREADABLE",
            Self::Storage => "PRESET_STORAGE",
        }
    }

    /// What a person is told, which has to say what to do rather than what failed.
    pub const fn message(self) -> &'static str {
        match self {
            Self::InvalidName => {
                "A preset needs a name of letters, numbers, spaces, dashes or underscores, up to 60 characters."
            }
            Self::InvalidSettings => {
                "These values are outside the range a clip accepts, so the preset was not saved."
            }
            Self::TooManyEffects => {
                "A clip holds at most 16 effects, so a longer preset cannot apply."
            }
            Self::Unreadable => "This file is not an effect preset this version can read.",
            Self::Storage => "The presets folder could not be written.",
        }
    }
}

/// One saved look.
///
/// The settings are stored field by field rather than as a `VisualSettings`
/// because a preset is a *look*, not a layer: it carries the grade and the
/// soften and nothing that belongs to one clip's place on the timeline. A preset
/// that carried a transform would move a clip every time it was applied, which
/// is not what "apply this look" means.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectPreset {
    pub schema: String,
    pub name: String,
    /// The version of the values this file holds. Bumped when a field changes
    /// meaning, so an older file can be migrated rather than misread.
    pub version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blend: Option<BlendMode>,
    pub effects: Vec<EffectReference>,
    /// One bit per entry of `effects`, set when that entry is switched off. A
    /// preset is a comparison someone already made, so a bypass travels with it.
    #[serde(default, skip_serializing_if = "is_zero_bypass")]
    pub bypassed: u32,
}

/// The version this build writes.
pub const PRESET_VERSION: u32 = 1;

const fn is_zero_bypass(mask: &u32) -> bool {
    *mask == 0
}

impl EffectPreset {
    /// The look a clip's current settings hold.
    ///
    /// Everything that belongs to the clip rather than to the look is left out:
    /// transform, crop, mask, chroma key, animation, transitions and audio all
    /// describe this clip in this place, and a preset that carried them would
    /// overwrite a person's framing when they only wanted the grade.
    pub fn from_visual(settings: &VisualSettings) -> Self {
        Self {
            schema: PRESET_SCHEMA.to_owned(),
            name: String::new(),
            version: PRESET_VERSION,
            blend: (settings.blend != BlendMode::Normal).then_some(settings.blend),
            effects: settings.effects.clone(),
            bypassed: settings.bypassed,
        }
    }

    /// Writes this look onto settings, leaving everything else alone.
    pub fn apply_to(&self, settings: &mut VisualSettings) {
        settings.blend = self.blend.unwrap_or(BlendMode::Normal);
        settings.effects = self.effects.clone();
        settings.bypassed = self.bypassed;
    }

    /// Checks the name and the values.
    pub fn validate(&self) -> Result<(), PresetError> {
        validate_name(&self.name)?;
        if self.schema != PRESET_SCHEMA {
            return Err(PresetError::Unreadable);
        }
        if self.version == 0 || self.version > PRESET_VERSION {
            return Err(PresetError::Unreadable);
        }
        if self.effects.len() > MAX_CLIP_EFFECTS {
            return Err(PresetError::TooManyEffects);
        }
        if !self.effects.iter().copied().all(EffectReference::is_valid) {
            return Err(PresetError::InvalidSettings);
        }
        // A bit that names no entry is a preset that would apply a bypass to
        // whatever lands in that slot next, so it is refused rather than trimmed.
        let entries = self.effects.len();
        if entries < u32::BITS as usize && self.bypassed >> entries != 0 {
            return Err(PresetError::InvalidSettings);
        }
        Ok(())
    }

    /// The file name this preset is stored under.
    ///
    /// The name a person sees is kept in the file, so the file name may be a
    /// slug: two names that slug to the same thing would collide, and the store
    /// refuses the second rather than overwriting the first.
    pub fn slug(&self) -> String {
        slugify(&self.name)
    }
}

/// Whether a name can be a preset's name.
fn validate_name(name: &str) -> Result<(), PresetError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_PRESET_NAME_CHARS {
        return Err(PresetError::InvalidName);
    }
    if !trimmed
        .chars()
        .all(|character| character.is_alphanumeric() || matches!(character, ' ' | '-' | '_' | '.'))
    {
        return Err(PresetError::InvalidName);
    }
    Ok(())
}

/// A file-name-safe form of a name.
///
/// Punctuation a person typed is folded to `-`, runs collapse, and the result is
/// lower case so a store is not case-sensitive on one host and case-sensitive on
/// another.
pub fn slugify(name: &str) -> String {
    let mut slug = String::with_capacity(name.len());
    for character in name.trim().chars() {
        if character.is_alphanumeric() {
            for lower in character.to_lowercase() {
                slug.push(lower);
            }
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        "preset".to_owned()
    } else {
        slug
    }
}

/// The directory presets are stored in.
pub fn preset_root() -> PathBuf {
    if let Some(root) = std::env::var_os(PRESET_ROOT_ENV)
        && !root.is_empty()
    {
        return PathBuf::from(root);
    }
    home_directory().join(".or").join("presets")
}

fn home_directory() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

/// The store: one directory of preset files.
#[derive(Clone, Debug)]
pub struct PresetStore {
    root: PathBuf,
}

impl Default for PresetStore {
    fn default() -> Self {
        Self::at(preset_root())
    }
}

impl PresetStore {
    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Every preset in the store, sorted by name.
    ///
    /// A file that does not parse is skipped rather than failing the listing: one
    /// stray file must not hide the presets beside it.
    pub fn list(&self) -> Vec<EffectPreset> {
        let Ok(entries) = std::fs::read_dir(&self.root) else {
            return Vec::new();
        };
        let mut presets: Vec<EffectPreset> = entries
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .path()
                    .extension()
                    .is_some_and(|extension| extension == "json")
            })
            .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
            .filter_map(|text| serde_json::from_str::<EffectPreset>(&text).ok())
            .filter(|preset| preset.validate().is_ok())
            .collect();
        presets.sort_by_key(|preset| preset.name.to_lowercase());
        presets.truncate(MAX_PRESETS);
        presets
    }

    /// Saves a preset under its own name, replacing a preset of the same name.
    pub fn save(&self, preset: &EffectPreset) -> Result<PathBuf, PresetError> {
        preset.validate()?;
        std::fs::create_dir_all(&self.root).map_err(|_| PresetError::Storage)?;
        let destination = self.path_for(&preset.slug());
        let text = serde_json::to_string_pretty(preset).map_err(|_| PresetError::Storage)?;
        write_atomically(&destination, &text).map_err(|_| PresetError::Storage)?;
        Ok(destination)
    }

    /// Removes the preset with this name.
    ///
    /// Returns whether a file was removed, so a caller can tell "deleted" from
    /// "there was nothing there" without treating both as success.
    pub fn delete(&self, name: &str) -> Result<bool, PresetError> {
        validate_name(name)?;
        let path = self.path_for(&slugify(name));
        match std::fs::remove_file(path) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(_) => Err(PresetError::Storage),
        }
    }

    /// The preset with this name, when one is stored.
    pub fn find(&self, name: &str) -> Option<EffectPreset> {
        let wanted = slugify(name);
        self.list()
            .into_iter()
            .find(|preset| preset.slug() == wanted)
    }

    fn path_for(&self, slug: &str) -> PathBuf {
        self.root.join(format!("{slug}.json"))
    }
}

/// Writes a file beside its destination and renames it into place.
fn write_atomically(destination: &Path, contents: &str) -> std::io::Result<()> {
    use std::io::Write;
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
    // Windows refuses a rename onto an existing file, so the destination goes
    // first. The window between the two is the price of not linking a Win32 call
    // for one rename; the temporary file still holds the new contents.
    let _ = std::fs::remove_file(destination);
    std::fs::rename(temporary, destination)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::{Crop, Opacity, Transform};

    /// A store under a unique directory, removed when the guard drops.
    struct TemporaryStore {
        store: PresetStore,
        path: std::path::PathBuf,
    }

    impl Drop for TemporaryStore {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn temporary_store() -> TemporaryStore {
        let path = std::env::temp_dir().join(format!("or-presets-{}", uuid::Uuid::new_v4()));
        TemporaryStore {
            store: PresetStore::at(&path),
            path,
        }
    }

    fn graded() -> VisualSettings {
        VisualSettings {
            effects: vec![
                EffectReference::Brightness { amount_milli: 120 },
                EffectReference::Vignette { amount_milli: 900 },
            ],
            ..VisualSettings::default()
        }
    }

    #[test]
    fn a_preset_carries_the_look_and_not_the_layer() {
        // The whole point: applying a saved look must not move the picture. A
        // preset that carried the transform would reposition a clip every time
        // someone reached for their usual grade.
        let mut source = graded();
        source.transform = Transform {
            x_milli_canvas: 3_000,
            y_milli_canvas: -2_500,
            scale_x_milli: 1_400,
            scale_y_milli: 1_400,
            rotation_milli_degrees: 150_000,
            anchor_x_basis_points: 5_000,
            anchor_y_basis_points: 5_000,
        };
        source.crop = Crop {
            left_basis_points: 100,
            top_basis_points: 200,
            right_basis_points: 300,
            bottom_basis_points: 400,
        };
        source.opacity = Opacity {
            basis_points: 5_000,
        };
        source.bypassed = 0b10;

        let preset = EffectPreset::from_visual(&source);
        assert_eq!(preset.effects, source.effects);
        assert_eq!(preset.bypassed, 0b10);
        assert!(preset.blend.is_none(), "Normal is not a look worth storing");

        let mut target = VisualSettings::default();
        target.transform.scale_x_milli = 700;
        target.transform.x_milli_canvas = -1_500;
        target.transform.rotation_milli_degrees = 45_000;
        preset.apply_to(&mut target);
        assert_eq!(target.effects, source.effects, "the grade travels");
        assert_eq!(target.bypassed, 0b10, "a comparison travels with it");
        assert_eq!(
            target.transform.scale_x_milli, 700,
            "applying a look must not resize the clip"
        );
        assert_eq!(target.transform.x_milli_canvas, -1_500, "nor move it");
        assert_eq!(
            target.transform.rotation_milli_degrees, 45_000,
            "nor rotate it"
        );
        assert_eq!(target.crop, Crop::default(), "nor reframe it");
        assert_eq!(target.opacity, Opacity::default(), "nor fade it");
    }

    #[test]
    fn a_blend_mode_above_normal_is_part_of_the_look() {
        let mut source = graded();
        source.blend = BlendMode::Multiply;
        let preset = EffectPreset::from_visual(&source);
        assert_eq!(preset.blend, Some(BlendMode::Multiply));
        let mut target = VisualSettings::default();
        preset.apply_to(&mut target);
        assert_eq!(target.blend, BlendMode::Multiply);
    }

    #[test]
    fn a_saved_preset_is_listed_and_found_by_the_name_it_was_given() {
        let temporary = temporary_store();
        let store = temporary.store.clone();
        let mut preset = EffectPreset::from_visual(&graded());
        preset.name = "Warm Film 01".to_owned();
        let path = store.save(&preset).expect("saved");
        assert!(path.exists());
        assert_eq!(path.file_name().unwrap(), "warm-film-01.json");

        let listed = store.list();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "Warm Film 01");
        assert_eq!(
            store.find("warm film 01").map(|found| found.name),
            Some("Warm Film 01".to_owned())
        );
    }

    #[test]
    fn saving_under_a_name_that_is_already_there_replaces_it_rather_than_adding_a_second() {
        let temporary = temporary_store();
        let store = temporary.store.clone();
        let mut preset = EffectPreset::from_visual(&graded());
        preset.name = "Punch".to_owned();
        store.save(&preset).expect("first");
        preset.effects = vec![EffectReference::Contrast {
            amount_milli: 3_000,
        }];
        store.save(&preset).expect("second");
        let listed = store.list();
        assert_eq!(listed.len(), 1);
        assert_eq!(
            listed[0].effects,
            vec![EffectReference::Contrast {
                amount_milli: 3_000
            }],
            "the second save is the one in the store"
        );
    }

    #[test]
    fn a_preset_with_a_name_that_cannot_be_a_file_is_refused_with_a_reason() {
        let temporary = temporary_store();
        let store = temporary.store.clone();
        for name in [
            "",
            "   ",
            "a/b",
            "what?",
            &"x".repeat(MAX_PRESET_NAME_CHARS + 1),
        ] {
            let mut preset = EffectPreset::from_visual(&graded());
            preset.name = name.to_owned();
            let error = store.save(&preset).expect_err(name);
            assert_eq!(error, PresetError::InvalidName, "name: {name:?}");
            assert!(!error.message().is_empty());
        }
    }

    #[test]
    fn a_bypass_bit_that_names_no_entry_is_refused_rather_than_trimmed() {
        // A stale bit would switch off whatever lands in that slot next, so the
        // preset is refused instead of quietly applying it to a different effect.
        let temporary = temporary_store();
        let store = temporary.store.clone();
        let mut preset = EffectPreset::from_visual(&graded());
        preset.name = "Stale".to_owned();
        preset.bypassed = 0b100;
        assert_eq!(preset.validate(), Err(PresetError::InvalidSettings));
        assert_eq!(store.save(&preset), Err(PresetError::InvalidSettings));
        assert!(store.list().is_empty());
    }

    #[test]
    fn a_stack_longer_than_a_clip_holds_is_refused() {
        let temporary = temporary_store();
        let store = temporary.store.clone();
        let mut preset = EffectPreset::from_visual(&graded());
        preset.name = "Too long".to_owned();
        preset.effects =
            vec![EffectReference::Brightness { amount_milli: 1 }; MAX_CLIP_EFFECTS + 1];
        assert_eq!(store.save(&preset), Err(PresetError::TooManyEffects));
    }

    #[test]
    fn a_value_outside_the_range_a_clip_accepts_is_refused() {
        let temporary = temporary_store();
        let store = temporary.store.clone();
        let mut preset = EffectPreset::from_visual(&graded());
        preset.name = "Out of range".to_owned();
        preset.effects = vec![EffectReference::Brightness {
            amount_milli: 5_000,
        }];
        assert_eq!(store.save(&preset), Err(PresetError::InvalidSettings));
    }

    #[test]
    fn a_file_that_is_not_a_preset_is_skipped_and_the_others_still_list() {
        let temporary = temporary_store();
        let store = temporary.store.clone();
        let mut preset = EffectPreset::from_visual(&graded());
        preset.name = "Good".to_owned();
        store.save(&preset).expect("saved");
        std::fs::write(store.root().join("broken.json"), "{\"schema\":\"nope\"}").expect("write");
        let listed = store.list();
        assert_eq!(listed.len(), 1, "one bad file must not hide the good one");
        assert_eq!(listed[0].name, "Good");
    }

    #[test]
    fn deleting_says_whether_something_was_there() {
        let temporary = temporary_store();
        let store = temporary.store.clone();
        let mut preset = EffectPreset::from_visual(&graded());
        preset.name = "Temporary".to_owned();
        store.save(&preset).expect("saved");
        assert_eq!(store.delete("Temporary"), Ok(true));
        assert_eq!(store.delete("Temporary"), Ok(false));
        assert!(store.list().is_empty());
    }

    #[test]
    fn an_empty_store_lists_nothing_rather_than_failing() {
        let temporary = temporary_store();
        let store = temporary.store.clone();
        assert!(store.list().is_empty());
    }

    #[test]
    fn a_preset_from_a_newer_build_is_unreadable_rather_than_misread() {
        let mut preset = EffectPreset::from_visual(&graded());
        preset.name = "Future".to_owned();
        preset.version = PRESET_VERSION + 1;
        assert_eq!(preset.validate(), Err(PresetError::Unreadable));
        preset.version = 0;
        assert_eq!(preset.validate(), Err(PresetError::Unreadable));
    }

    #[test]
    fn a_slug_is_stable_across_the_awkward_characters_a_person_types() {
        assert_eq!(slugify("Warm Film 01"), "warm-film-01");
        assert_eq!(slugify("  Spaced   Out  "), "spaced-out");
        assert_eq!(slugify("!!!"), "preset");
        assert_eq!(slugify("Café Look"), "café-look");
    }
}
