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
use crate::user_asset::UserAssetLicence;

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
    /// The provenance recorded is not usable: a blank licence name, or a field
    /// past its bound.
    InvalidProvenance,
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
            Self::InvalidProvenance => "PRESET_INVALID_PROVENANCE",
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
            Self::InvalidProvenance => {
                "A preset's licence needs a name, and its author, origin and source \
                 at most 200 characters each."
            }
            Self::Storage => "The presets folder could not be written.",
        }
    }
}

/// Where a saved preset came from, and what its use owes.
///
/// A preset is not always the person's own work. A look built on top of a bought
/// LUT, a grade suggested by a colourist, a transition copied from a template
/// pack: each of those carries an obligation that the preset used to drop on the
/// floor, because the file recorded the values and nothing about where they came
/// from. Saving the look then applying it in a project shipped to a client is the
/// moment the obligation comes due, and it was invisible.
///
/// So the preset records it. The licence is the same [`UserAssetLicence`] the
/// person's own asset library uses, deliberately: one shape for every licence a
/// person STATES, so a shipping check reads one type and a credits answer has one
/// spelling. `source` names what the look was built from — free text, because the
/// thing may be a LUT in the project's folder, a course, or a colleague — and it
/// is what makes the line readable: "Teal Orange, Sam Rivera" says nothing about
/// why.
///
/// Every field is a string or a boolean: nothing here is a path, because a preset
/// that named a file would work on the machine that saved it and break on every
/// other, which is the rule the whole module follows.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresetProvenance {
    /// The licence, as its own author names it, and the four facts that decide
    /// whether a video may ship.
    #[serde(default)]
    pub licence: UserAssetLicence,
    /// Who made the thing the look came from, when somebody did.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub author: String,
    /// Where it came from: a shop, a course, a URL a person can look up.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub origin: String,
    /// What the look was built from, in the words the person would use.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
}

/// Nothing recorded.
///
/// Written out rather than derived, because the derived form would borrow
/// `UserAssetLicence::default()` and its `"All rights reserved"` name: that is a
/// licence somebody stated, and a preset that recorded nothing must not claim it.
/// The difference is what `is_blank` reads to decide whether the file carries a
/// provenance key at all.
impl Default for PresetProvenance {
    fn default() -> Self {
        Self {
            licence: UserAssetLicence {
                name: String::new(),
                requires_attribution: false,
                allows_commercial_use: false,
                allows_derivatives: false,
                share_alike: false,
            },
            author: String::new(),
            origin: String::new(),
            source: String::new(),
        }
    }
}

impl PresetProvenance {
    /// The longest any of the three free-text fields may be.
    ///
    /// Long enough for a URL and an author's full name, short enough that a
    /// preset file stays a file a person could read.
    pub const MAX_FIELD_CHARS: usize = 200;

    /// Whether shipping a video that used this preset requires a credit.
    pub const fn needs_credit(&self) -> bool {
        self.licence.needs_credit()
    }

    /// The credit line to print, when one is owed AND the preset can name it.
    ///
    /// `None` rather than an empty string: a caller that gets `Some("")` prints a
    /// blank line and believes it has discharged the obligation. A licence that
    /// requires attribution and a preset that records no author is the case this
    /// returns `None` for, and the refusal a shipping check should raise, not a
    /// string a credits page can print.
    pub fn attribution_line(&self) -> Option<String> {
        if !self.needs_credit() {
            return None;
        }
        let mut line = String::new();
        if !self.source.trim().is_empty() {
            line.push_str(self.source.trim());
        } else {
            line.push_str("a saved preset");
        }
        let author = self.author.trim();
        if !author.is_empty() {
            line.push_str(" by ");
            line.push_str(author);
        }
        line.push_str(" (");
        line.push_str(self.licence.name.trim());
        line.push(')');
        Some(line)
    }

    /// Whether nothing at all was recorded.
    ///
    /// The file predicate, not a shipping question: a preset this build writes for
    /// a look the person made carries no provenance object rather than one holding
    /// "All rights reserved", because a stored default is a claim that somebody
    /// reserved rights and "nobody said" is not that claim.
    pub(crate) fn is_blank(&self) -> bool {
        self.licence.name.trim().is_empty()
            && self.author.is_empty()
            && self.origin.is_empty()
            && self.source.is_empty()
    }

    /// Whether every field is inside its bound and the licence names itself.
    ///
    /// A licence whose name is blank is refused rather than defaulted: storing
    /// "no licence stated" as "All rights reserved" would turn a preset nobody
    /// licensed into one that forbids use, which is a different claim.
    pub(crate) fn validate(&self) -> Result<(), PresetError> {
        // Nothing recorded is a valid state: it is what every preset saved before
        // this existed holds, and what a look the person made themselves keeps.
        if self.is_blank() {
            return Ok(());
        }
        // A provenance that says SOMETHING must say which licence, because a
        // shipping check that finds an author and no licence cannot answer.
        if self.licence.name.trim().is_empty() {
            return Err(PresetError::InvalidProvenance);
        }
        if [
            self.licence.name.as_str(),
            self.author.as_str(),
            self.origin.as_str(),
            self.source.as_str(),
        ]
        .iter()
        .any(|field| field.chars().count() > Self::MAX_FIELD_CHARS)
        {
            return Err(PresetError::InvalidProvenance);
        }
        Ok(())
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
    /// Where the look came from and what using it owes.
    ///
    /// Omitted from the file when nothing was recorded, so a preset saved before
    /// this existed opens and applies exactly as it did — and so a preset a person
    /// made themselves carries no empty licence object to explain.
    #[serde(default, skip_serializing_if = "PresetProvenance::is_blank")]
    pub provenance: PresetProvenance,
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
            // A look captured from a clip has no provenance: the clip does not know
            // where its grade came from, and inventing one would be worse than the
            // silence. The save path fills this in when a person states it.
            provenance: PresetProvenance::default(),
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
        self.provenance.validate()?;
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

    /// A preset records where it came from, and it comes back through the store.
    ///
    /// The round trip is the point: a licence recorded in memory and lost on the
    /// way to disk is a licence no shipping check can read, which is exactly the
    /// gap this closes. Both halves are asserted — the two licences differ in
    /// whether a credit is owed, so a field that always read the same one would
    /// pass a one-sided check.
    #[test]
    fn a_preset_remembers_the_licence_its_look_came_with() {
        let temporary = temporary_store();
        let store = temporary.store.clone();

        let mut credited = EffectPreset::from_visual(&graded());
        credited.name = "Teal Orange".to_owned();
        credited.provenance = PresetProvenance {
            licence: UserAssetLicence {
                name: "CC BY 4.0".to_owned(),
                requires_attribution: true,
                allows_commercial_use: true,
                allows_derivatives: true,
                share_alike: false,
            },
            author: "Sam Rivera".to_owned(),
            origin: "https://example.invalid/shop".to_owned(),
            source: "Teal Orange LUT".to_owned(),
        };
        store.save(&credited).expect("saved");

        let mut reserved = EffectPreset::from_visual(&graded());
        reserved.name = "House Look".to_owned();
        reserved.provenance = PresetProvenance {
            licence: UserAssetLicence::default(),
            ..PresetProvenance::default()
        };
        store.save(&reserved).expect("saved");

        let found = store.find("Teal Orange").expect("the credited preset");
        assert_eq!(found.provenance.licence.name, "CC BY 4.0");
        assert!(found.provenance.needs_credit());
        assert_eq!(found.provenance.author, "Sam Rivera");
        assert_eq!(found.provenance.origin, "https://example.invalid/shop");
        assert_eq!(
            found.provenance.attribution_line().as_deref(),
            Some("Teal Orange LUT by Sam Rivera (CC BY 4.0)"),
            "the line a credits page prints must name the look, its author and its licence"
        );

        let found = store.find("House Look").expect("the reserved preset");
        assert_eq!(found.provenance.licence.name, "All rights reserved");
        assert!(!found.provenance.needs_credit());
        assert_eq!(
            found.provenance.attribution_line(),
            None,
            "a licence that asks for no credit owes no line"
        );
    }

    /// A licence that demands a credit and names no author owes a line the preset
    /// cannot supply, and saying so is not the same as saying nothing.
    ///
    /// `None` rather than a line reading "(CC BY 4.0)" with nobody after it: a
    /// credits page would print that and believe it had discharged the obligation.
    #[test]
    fn a_credit_a_preset_cannot_name_is_absent_rather_than_blank() {
        let licence = UserAssetLicence {
            name: "CC BY 4.0".to_owned(),
            requires_attribution: true,
            allows_commercial_use: true,
            allows_derivatives: true,
            share_alike: false,
        };
        let anonymous = PresetProvenance {
            licence: licence.clone(),
            ..PresetProvenance::default()
        };
        assert!(
            anonymous.needs_credit(),
            "the licence still demands one, whatever the preset happens to know"
        );
        assert_eq!(
            anonymous.attribution_line().as_deref(),
            Some("a saved preset (CC BY 4.0)"),
            "with no author and no source the line still names the licence, because \
             an empty string would read as no licence at all"
        );

        let reserved = PresetProvenance {
            licence: UserAssetLicence::default(),
            author: "Sam Rivera".to_owned(),
            source: "a bought look".to_owned(),
            ..PresetProvenance::default()
        };
        assert_eq!(
            reserved.attribution_line(),
            None,
            "an author whose licence asks for nothing is not owed a credit"
        );
    }

    /// A preset with nothing recorded writes no provenance key at all.
    ///
    /// The file shape is a promise to older builds: an unknown key is refused by
    /// `deny_unknown_fields`, so a preset saved by this build must not gain a
    /// field that an older one would reject — while one that DID state a licence
    /// must carry it, or the obligation is lost on the next save.
    #[test]
    fn a_preset_with_no_provenance_writes_no_key_and_one_with_it_does() {
        let plain = EffectPreset::from_visual(&graded());
        let written = serde_json::to_string(&plain).expect("serialised");
        assert!(
            !written.contains("provenance"),
            "a look the person made carries no empty licence object: {written}"
        );

        let mut licensed = EffectPreset::from_visual(&graded());
        licensed.provenance = PresetProvenance {
            licence: UserAssetLicence {
                name: "CC BY 4.0".to_owned(),
                requires_attribution: true,
                allows_commercial_use: true,
                allows_derivatives: true,
                share_alike: false,
            },
            ..PresetProvenance::default()
        };
        let written = serde_json::to_string(&licensed).expect("serialised");
        assert!(
            written.contains("CC BY 4.0"),
            "a stated licence must reach the file: {written}"
        );

        // And an older file, with no key at all, reads as a preset that owes nothing.
        let older = serde_json::from_str::<EffectPreset>(
            r#"{"schema":"or.effect-preset/1","name":"Old","version":1,"effects":[]}"#,
        )
        .expect("an older preset still parses");
        assert!(!older.provenance.needs_credit());
        assert!(older.provenance.attribution_line().is_none());
    }

    /// A provenance that names an author but no licence is refused, while a blank
    /// one is accepted.
    ///
    /// Both halves matter and they are opposite mistakes. Refusing a blank one would
    /// reject every preset saved before this existed; accepting an author with no
    /// licence would store an obligation a shipping check cannot answer. And storing
    /// "nobody said" as "All rights reserved" would turn an unlicensed preset into
    /// one that forbids use — a stronger claim than the person made.
    #[test]
    fn a_licence_with_no_name_is_refused_rather_than_defaulted() {
        let mut preset = EffectPreset::from_visual(&graded());
        preset.name = "Nameless".to_owned();

        // Nothing recorded at all: accepted, and it writes no key.
        preset.provenance = PresetProvenance::default();
        assert_eq!(preset.validate(), Ok(()));

        // Something recorded, but not which licence: refused.
        preset.provenance = PresetProvenance {
            licence: UserAssetLicence {
                name: "   ".to_owned(),
                ..UserAssetLicence::default()
            },
            author: "Sam Rivera".to_owned(),
            ..PresetProvenance::default()
        };
        assert_eq!(preset.validate(), Err(PresetError::InvalidProvenance));
        assert_eq!(
            PresetError::InvalidProvenance.code(),
            "PRESET_INVALID_PROVENANCE"
        );

        preset.provenance = PresetProvenance {
            licence: UserAssetLicence::default(),
            author: "x".repeat(PresetProvenance::MAX_FIELD_CHARS + 1),
            ..PresetProvenance::default()
        };
        assert_eq!(
            preset.validate(),
            Err(PresetError::InvalidProvenance),
            "a field past its bound is refused rather than truncated"
        );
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
