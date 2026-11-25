//! Saved transition presets: one named transition, portable, versioned.
//!
//! An effect preset is one named LOOK; this is the other half of the same idea.
//! A person who has settled on "a whip pan, a third of a second" wants it again
//! on the next cut, and a transition is not an effect: it has a kind, a duration
//! and a direction of arrival, and none of those is a visual-settings field.
//!
//! The store is a directory of one JSON file per preset, at the same root the
//! effect presets use and for the same reason: the CLI, an agent and the app
//! must agree on one place without either of them knowing a bundle identifier.
//! It lives in a SUBDIRECTORY rather than in the effects folder because the two
//! files carry different schemas, and a store that lists both would have to
//! guess which one a file is from its contents.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::effect_preset::{
    MAX_PRESET_NAME_CHARS, MAX_PRESETS, PresetError, PresetProvenance, slugify,
};
use crate::time::RationalTime;
use crate::timeline::{TransitionEasing, TransitionKind, TransitionReference};

/// The schema tag written into every transition preset file.
pub const TRANSITION_PRESET_SCHEMA: &str = "or.transition-preset/1";

/// The version this build writes.
pub const TRANSITION_PRESET_VERSION: u32 = 1;

/// The subdirectory of the preset root this store owns.
///
/// Nested under the effect presets' root so one environment variable
/// (`OR_PRESET_ROOT`) moves both stores, which is what a test and a portable
/// install both want.
pub const TRANSITION_PRESET_DIRECTORY: &str = "transitions";

/// The shortest and longest a saved transition may be, in seconds.
///
/// The same bounds a clip accepts, stated once. A quarter of a frame is not a
/// transition and a minute is not a cut, and a store that accepted either would
/// save a preset nobody can apply.
pub const MIN_TRANSITION_SECONDS: f64 = 1.0 / 30.0;
pub const MAX_TRANSITION_SECONDS: f64 = 10.0;

/// Which of a clip's two cuts a preset was captured from, and therefore which
/// one applying it writes.
///
/// A clip has a transition on its way IN and one on its way OUT, and they are
/// different joins on different edges. The store used to accept a side when
/// saving and then forget it, which meant a preset captured from the outgoing
/// cut came back applying to the incoming one: the person saved "a whip pan out"
/// and got a whip pan in. Recording the side is the whole fix — a preset that
/// does not say which cut it belongs to is a preset that has to guess.
///
/// The wire names are `in` and `out` rather than the variant spelling, so the
/// file, the CLI's `--which in|out` and the settings fields `transition_in` /
/// `transition_out` all use one word for one side. A `snake_case` rename would
/// have written `entering` / `leaving` into the file while the CLI answered
/// `out`, which is two vocabularies for one fact.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum TransitionSide {
    /// The cut at the clip's start.
    #[default]
    #[serde(rename = "in")]
    Entering,
    /// The cut at the clip's end.
    #[serde(rename = "out")]
    Leaving,
}

impl TransitionSide {
    pub const ALL: [Self; 2] = [Self::Entering, Self::Leaving];

    /// The wire name. It matches `--which in|out` and the field names
    /// `transition_in` / `transition_out`, so one word means one side everywhere.
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::Entering => "in",
            Self::Leaving => "out",
        }
    }

    /// The word a picker puts on the control.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Entering => "Incoming",
            Self::Leaving => "Outgoing",
        }
    }

    /// Parses a wire name, accepting the words a person types.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "in" | "entering" | "incoming" | "start" => Some(Self::Entering),
            "out" | "leaving" | "outgoing" | "end" => Some(Self::Leaving),
            _ => None,
        }
    }

    /// The side an `outgoing` flag names, so a caller holding a boolean from the
    /// panel does not carry its own copy of the rule.
    pub const fn from_outgoing(outgoing: bool) -> Self {
        if outgoing {
            Self::Leaving
        } else {
            Self::Entering
        }
    }
}

/// One saved transition.
///
/// The duration is stored as an exact rational rather than a float, because a
/// preset that applied "0.3333333 s" to a 30 fps timeline would land between two
/// frames and be rounded differently by the preview and the encoder.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransitionPreset {
    pub schema: String,
    pub name: String,
    pub version: u32,
    /// The kind's wire name, so a rename of the enum does not strand a file.
    pub kind: String,
    pub duration: DurationFields,
    /// How the join spends its time, by wire name.
    ///
    /// Saved WITH the transition, because a preset that applied somebody's whip
    /// pan at somebody else's speed would be a preset that does not reproduce
    /// what they saved. Omitted for `linear`, so a preset written before easing
    /// existed still reads.
    #[serde(default, skip_serializing_if = "easing_is_linear")]
    pub easing: TransitionEasing,
    /// Which cut this was captured from.
    ///
    /// `#[serde(default)]` because a file written before the side existed is a
    /// file whose only possible meaning is the incoming cut — that is the one
    /// applying it always wrote. Reading it as `Entering` is therefore not a
    /// guess but the same behaviour the old build had, and a file naming the
    /// OUTGOING cut is dropped by `deny_unknown_fields` on an older build rather
    /// than silently applied to the wrong edge.
    #[serde(default, skip_serializing_if = "side_is_entering")]
    pub side: TransitionSide,
    /// The terms this transition came under.
    ///
    /// A saved cut is not always the person's own work — a whip pan pulled from
    /// a template pack is the ordinary case — and the obligation attaches to the
    /// CUT, so it travels in the same file rather than in a conversation. The
    /// shape is the effect presets' own, deliberately: two preset stores with two
    /// provenance shapes would be two places a licence has to be taught.
    ///
    /// `#[serde(default)]` and omitted when blank, for the same reason as there:
    /// a file written by this build still parses in a build that predates the
    /// field, and a cut nobody licensed claims nothing rather than claiming a
    /// reservation.
    #[serde(default, skip_serializing_if = "PresetProvenance::is_blank")]
    pub provenance: PresetProvenance,
}

const fn side_is_entering(side: &TransitionSide) -> bool {
    matches!(side, TransitionSide::Entering)
}

const fn easing_is_linear(easing: &TransitionEasing) -> bool {
    matches!(easing, TransitionEasing::Linear)
}

/// The duration as a numerator and denominator, which is how the rest of the
/// project states a time.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DurationFields {
    pub numerator: i64,
    pub denominator: u32,
}

impl TransitionPreset {
    /// The preset a clip's transition holds, under a name, on a named side.
    ///
    /// The side is an argument rather than a default because only the caller
    /// knows which cut it read: a function that assumed the incoming one is how
    /// the outgoing cut came to be saved and then applied to the wrong edge.
    pub fn from_reference(
        name: &str,
        side: TransitionSide,
        reference: TransitionReference,
    ) -> Self {
        Self {
            schema: TRANSITION_PRESET_SCHEMA.to_owned(),
            name: name.to_owned(),
            version: TRANSITION_PRESET_VERSION,
            kind: reference.kind.wire_name().to_owned(),
            duration: DurationFields {
                numerator: reference.duration.numerator(),
                denominator: reference.duration.denominator(),
            },
            easing: reference.easing,
            side,
            // A clip does not know where its transition came from. Inventing a
            // licence here would be worse than the silence, exactly as it is for
            // an effect preset captured from a clip; the caller that DOES know
            // says so through `with_provenance`.
            provenance: PresetProvenance::default(),
        }
    }

    /// The same preset, recording the terms it came under.
    ///
    /// Taken by chain rather than as another argument because almost every caller
    /// is capturing from a clip and knows nothing about licences; a fourth
    /// positional argument would put a `PresetProvenance::default()` at twenty
    /// call sites, which reads as "nobody licensed this" rather than as "not
    /// asked yet".
    #[must_use]
    pub fn with_provenance(mut self, provenance: PresetProvenance) -> Self {
        self.provenance = provenance;
        self
    }

    /// The reference this preset names, or why it cannot be built.
    ///
    /// A kind this build does not know is `Unreadable`, not a silent fall back to
    /// a cross dissolve: applying the wrong transition because a file came from a
    /// newer version is worse than refusing it, and a cross dissolve is the one
    /// choice that would look deliberate.
    pub fn to_reference(&self) -> Result<TransitionReference, PresetError> {
        let kind = TransitionKind::parse(&self.kind).ok_or(PresetError::Unreadable)?;
        let duration = RationalTime::new(self.duration.numerator, self.duration.denominator)
            .map_err(|_| PresetError::InvalidSettings)?;
        Ok(TransitionReference {
            kind,
            duration,
            easing: self.easing,
        })
    }

    /// Checks the name, the schema, the kind and the duration.
    pub fn validate(&self) -> Result<(), PresetError> {
        validate_name(&self.name)?;
        if self.schema != TRANSITION_PRESET_SCHEMA {
            return Err(PresetError::Unreadable);
        }
        if self.version == 0 || self.version > TRANSITION_PRESET_VERSION {
            return Err(PresetError::Unreadable);
        }
        // The kind and the duration are checked by `to_reference`, which is the
        // function a caller uses to APPLY the preset. Checking them here as well
        // was the first version, and it made the fallback inside `to_reference`
        // unreachable: a mutant that replaced an unknown kind with a cross
        // dissolve survived every lane, because every lane validated first. One
        // rule, in the place a caller actually calls.
        let reference = self.to_reference()?;
        if !duration_is_sane(reference.duration) {
            return Err(PresetError::InvalidSettings);
        }
        // The same rule the effect presets hold: nothing recorded is valid, and
        // something recorded must name its licence.
        self.provenance.validate()?;
        Ok(())
    }

    /// The file name this preset is stored under.
    pub fn slug(&self) -> String {
        slugify(&self.name)
    }
}

/// Whether a duration is one a clip could carry.
///
/// Compared as exact rationals against the two bounds, so a duration just over
/// the maximum is refused rather than rounded into it.
fn duration_is_sane(duration: RationalTime) -> bool {
    if duration.is_negative() || duration.is_zero() {
        return false;
    }
    let numerator = i128::from(duration.numerator());
    let denominator = i128::from(duration.denominator());
    // seconds >= 1/30  <=>  numerator * 30 >= denominator
    let at_least_minimum = numerator * 30 >= denominator;
    // seconds <= 10  <=>  numerator <= denominator * 10
    let at_most_maximum = numerator <= denominator * 10;
    at_least_minimum && at_most_maximum
}

/// Whether a name can be a preset's name.
///
/// The same rule the effect store uses, because a person types the two into the
/// same kind of dialog and a name accepted by one and refused by the other is a
/// second rule nobody can learn.
fn validate_name(name: &str) -> Result<(), PresetError> {
    let trimmed = name.trim();
    let valid = !trimmed.is_empty()
        && trimmed.chars().count() <= MAX_PRESET_NAME_CHARS
        && trimmed.chars().all(|character| {
            character.is_alphanumeric() || matches!(character, ' ' | '-' | '_' | '.')
        });
    if !valid {
        return Err(PresetError::InvalidName);
    }
    Ok(())
}

/// The directory transition presets are stored in.
pub fn transition_preset_root() -> PathBuf {
    crate::effect_preset::preset_root().join(TRANSITION_PRESET_DIRECTORY)
}

/// The store: one directory of transition preset files.
#[derive(Clone, Debug)]
pub struct TransitionPresetStore {
    root: PathBuf,
}

impl Default for TransitionPresetStore {
    fn default() -> Self {
        Self::at(transition_preset_root())
    }
}

impl TransitionPresetStore {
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
    pub fn list(&self) -> Vec<TransitionPreset> {
        let Ok(entries) = std::fs::read_dir(&self.root) else {
            return Vec::new();
        };
        let mut presets: Vec<TransitionPreset> = entries
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .path()
                    .extension()
                    .is_some_and(|extension| extension == "json")
            })
            .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
            .filter_map(|text| serde_json::from_str::<TransitionPreset>(&text).ok())
            .filter(|preset| preset.validate().is_ok())
            .collect();
        presets.sort_by_key(|preset| preset.name.to_lowercase());
        presets.truncate(MAX_PRESETS);
        presets
    }

    /// Finds a preset by the name a person typed, case-insensitively.
    pub fn get(&self, name: &str) -> Option<TransitionPreset> {
        let wanted = name.trim().to_lowercase();
        self.list()
            .into_iter()
            .find(|preset| preset.name.trim().to_lowercase() == wanted)
    }

    /// Saves a preset under its own name, replacing a preset of the same name.
    pub fn save(&self, preset: &TransitionPreset) -> Result<PathBuf, PresetError> {
        preset.validate()?;
        std::fs::create_dir_all(&self.root).map_err(|_| PresetError::Storage)?;
        let destination = self.path_for(&preset.slug());
        let text = serde_json::to_string_pretty(preset).map_err(|_| PresetError::Storage)?;
        crate::project_storage::atomic_replace_bytes(&destination, text.as_bytes())
            .map_err(|_| PresetError::Storage)?;
        Ok(destination)
    }

    /// Removes the preset with this name.
    pub fn delete(&self, name: &str) -> Result<bool, PresetError> {
        validate_name(name)?;
        let path = self.path_for(&slugify(name));
        match std::fs::remove_file(path) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(_) => Err(PresetError::Storage),
        }
    }

    fn path_for(&self, slug: &str) -> PathBuf {
        self.root.join(format!("{slug}.json"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch store, one per lane, so two lanes cannot delete each other's
    /// files. A fixed temp path is a lane that fails under concurrency for
    /// reasons that have nothing to do with the change.
    fn scratch(name: &str) -> (TransitionPresetStore, std::path::PathBuf) {
        static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "or-transition-preset-{name}-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&path);
        (TransitionPresetStore::at(&path), path)
    }

    fn preset(name: &str, kind: &str, numerator: i64, denominator: u32) -> TransitionPreset {
        TransitionPreset {
            schema: TRANSITION_PRESET_SCHEMA.to_owned(),
            name: name.to_owned(),
            version: TRANSITION_PRESET_VERSION,
            kind: kind.to_owned(),
            duration: DurationFields {
                numerator,
                denominator,
            },
            easing: TransitionEasing::Linear,
            side: TransitionSide::Entering,
            provenance: PresetProvenance::default(),
        }
    }

    fn reference(kind: TransitionKind, numerator: i64, denominator: u32) -> TransitionReference {
        TransitionReference {
            kind,
            duration: RationalTime::new(numerator, denominator).expect("a valid duration"),
            easing: TransitionEasing::Linear,
        }
    }

    /// A transition survives a round trip through the store with its kind and its
    /// exact duration, which is what makes the preset usable rather than a
    /// reminder of one.
    #[test]
    fn a_saved_transition_comes_back_with_its_kind_and_its_own_duration() {
        let (store, root) = scratch("round-trip");
        let saved = TransitionPreset::from_reference(
            "Whip third",
            TransitionSide::Entering,
            reference(TransitionKind::WhipPan, 1, 3),
        );
        store.save(&saved).expect("the preset is stored");
        let listed = store.list();
        assert_eq!(listed, vec![saved.clone()], "one preset, exactly as saved");

        let found = store.get("  whip THIRD ").expect("found by name");
        let applied = found.to_reference().expect("a reference");
        assert_eq!(applied.kind, TransitionKind::WhipPan);
        assert_eq!(
            applied.duration,
            RationalTime::new(1, 3).unwrap(),
            "a third of a second comes back as a third, not as 0.333"
        );
        std::fs::remove_dir_all(root).ok();
    }

    /// A preset keeps the easing it was saved with.
    ///
    /// Without this a person saves a settling whip pan and applies a steady one,
    /// which is the defect a preset exists to prevent: the preset reproduced the
    /// kind and the length but not the thing that makes the join read the way they
    /// tuned it.
    #[test]
    fn a_preset_remembers_the_easing_it_was_saved_with() {
        let (store, root) = scratch("easing");
        let mut saved = TransitionPreset::from_reference(
            "Settling whip",
            TransitionSide::Entering,
            reference(TransitionKind::WhipPan, 1, 3),
        );
        saved.easing = TransitionEasing::EaseOut;
        store.save(&saved).expect("stored");

        let found = store.get("settling whip").expect("found by name");
        assert_eq!(
            found.easing,
            TransitionEasing::EaseOut,
            "the curve survives the file"
        );
        let applied = found.to_reference().expect("a reference");
        assert_eq!(
            applied.easing,
            TransitionEasing::EaseOut,
            "and reaches the clip"
        );
        // A steady preset writes no key, so a store written before easing existed
        // reads as steady rather than as a missing field.
        let steady = TransitionPreset::from_reference(
            "Plain cut",
            TransitionSide::Entering,
            reference(TransitionKind::CrossDissolve, 1, 2),
        );
        let encoded = serde_json::to_value(&steady).expect("serialisable");
        assert!(
            encoded.get("easing").is_none(),
            "a steady preset writes no easing key: {encoded}"
        );
        std::fs::remove_dir_all(root).ok();
    }

    /// The side a preset was captured from survives the file, and is the side
    /// applying it must write.
    ///
    /// Without this a person saved "a whip pan out" and got a whip pan IN: the
    /// store took the side as an argument when saving and then had nowhere to
    /// put it, so every preset came back belonging to the incoming cut. The lane
    /// checks both directions, because a field that always read `Entering` would
    /// pass a one-sided check.
    #[test]
    fn a_preset_remembers_which_cut_it_was_captured_from() {
        let (store, root) = scratch("side");
        let leaving = TransitionPreset::from_reference(
            "Whip out",
            TransitionSide::Leaving,
            reference(TransitionKind::WhipPan, 1, 3),
        );
        let entering = TransitionPreset::from_reference(
            "Whip in",
            TransitionSide::Entering,
            reference(TransitionKind::WhipPan, 1, 3),
        );
        store.save(&leaving).expect("stored");
        store.save(&entering).expect("stored");

        assert_eq!(
            store.get("whip out").expect("found").side,
            TransitionSide::Leaving,
            "a preset captured from the outgoing cut must come back outgoing"
        );
        assert_eq!(
            store.get("whip in").expect("found").side,
            TransitionSide::Entering,
            "and one captured from the incoming cut must come back incoming"
        );
        std::fs::remove_dir_all(root).ok();
    }

    /// A file written before the side existed reads as the incoming cut.
    ///
    /// That is not a guess: the incoming cut is the one every build before this
    /// one wrote when applying a preset, so reading the old files this way keeps
    /// the behaviour they were saved under. A missing field that read as
    /// `Leaving` would move every old preset to the other edge.
    #[test]
    fn a_preset_file_without_a_side_reads_as_the_incoming_cut() {
        let text = r#"{
            "schema": "or.transition-preset/1",
            "name": "Old cut",
            "version": 1,
            "kind": "whip_pan",
            "duration": { "numerator": 1, "denominator": 3 }
        }"#;
        let decoded: TransitionPreset = serde_json::from_str(text).expect("an old file parses");
        assert_eq!(decoded.side, TransitionSide::Entering);
        // And an incoming preset still writes no side key, so a new build's files
        // stay readable by the build before it whenever the side is the default.
        let encoded = serde_json::to_value(&decoded).expect("serialisable");
        assert!(
            encoded.get("side").is_none(),
            "an incoming preset writes no side key: {encoded}"
        );
        let leaving = TransitionPreset::from_reference(
            "Whip out",
            TransitionSide::Leaving,
            reference(TransitionKind::WhipPan, 1, 3),
        );
        let encoded = serde_json::to_value(&leaving).expect("serialisable");
        assert_eq!(
            encoded.get("side").and_then(|value| value.as_str()),
            Some("out"),
            "an outgoing preset writes the side it belongs to"
        );
    }

    /// A saved cut remembers the terms it came under.
    ///
    /// A transition is the other place a licence most often comes due: a whip pan
    /// pulled from a template pack is the ordinary case, and the pack's terms
    /// belong to the file rather than to a conversation.
    #[test]
    fn a_saved_cut_remembers_the_licence_it_came_under() {
        let (store, root) = scratch("provenance");
        let terms = PresetProvenance {
            licence: crate::user_asset::UserAssetLicence::from_name("CC BY 4.0"),
            author: "Sam Rivera".to_owned(),
            origin: "https://example.invalid/pack".to_owned(),
            source: "Template Pack vol. 2".to_owned(),
        };
        let saved = TransitionPreset::from_reference(
            "Whip third",
            TransitionSide::Leaving,
            reference(TransitionKind::WhipPan, 1, 3),
        )
        .with_provenance(terms.clone());
        saved.validate().expect("a stated licence is valid");
        let file = store.save(&saved).expect("saved");
        let read = store.get("Whip third").expect("read back");
        assert_eq!(read.provenance.licence.name, "CC BY 4.0");
        assert_eq!(read.provenance.author, "Sam Rivera");
        assert_eq!(read.provenance.source, "Template Pack vol. 2");
        assert_eq!(
            read.provenance.attribution_line().as_deref(),
            Some("Template Pack vol. 2 by Sam Rivera (CC BY 4.0)")
        );
        // The side survived beside it, since both are facts about the same file.
        assert_eq!(read.side, TransitionSide::Leaving);
        // And it is a real file on disk, not a field the store dropped.
        let text = std::fs::read_to_string(&file).expect("the file exists");
        assert!(
            text.contains("CC BY 4.0"),
            "the licence must reach the file: {text}"
        );
        std::fs::remove_dir_all(root).ok();
    }

    /// A cut nobody licensed claims nothing rather than claiming a reservation.
    #[test]
    fn a_cut_with_no_terms_writes_no_provenance_key() {
        let entering = TransitionPreset::from_reference(
            "Plain cut",
            TransitionSide::Entering,
            reference(TransitionKind::CrossDissolve, 1, 2),
        );
        let encoded = serde_json::to_value(&entering).expect("serialisable");
        assert!(
            encoded.get("provenance").is_none(),
            "a cut nobody licensed writes no provenance key: {encoded}"
        );
        assert!(entering.provenance.attribution_line().is_none());

        // A file from a build that predates the field parses and owes nothing.
        let text = r#"{
            "schema": "or.transition-preset/1",
            "name": "Old cut",
            "version": 1,
            "kind": "whip_pan",
            "duration": { "numerator": 1, "denominator": 3 }
        }"#;
        let decoded: TransitionPreset = serde_json::from_str(text).expect("an old file parses");
        assert_eq!(decoded.provenance, PresetProvenance::default());
        assert!(decoded.provenance.attribution_line().is_none());
    }

    /// A provenance that names an author but no licence is refused.
    #[test]
    fn a_cut_beside_a_licence_it_cannot_name_is_refused() {
        let mut saved = TransitionPreset::from_reference(
            "Their cut",
            TransitionSide::Entering,
            reference(TransitionKind::WhipPan, 1, 3),
        );
        saved.provenance.author = "Sam Rivera".to_owned();
        assert_eq!(saved.validate(), Err(PresetError::InvalidProvenance));
        assert_eq!(
            PresetError::InvalidProvenance.code(),
            "PRESET_INVALID_PROVENANCE"
        );
    }

    /// A kind this build does not know is refused rather than replaced.
    ///
    /// A silent fall back to a cross dissolve is the one choice that would look
    /// deliberate: the file came from a newer build, and applying a different
    /// transition than the name says is worse than refusing it.
    #[test]
    fn a_preset_naming_an_unknown_kind_is_refused_not_reinterpreted() {
        let (store, root) = scratch("unknown-kind");
        let saved = preset("From the future", "warp_drive", 1, 2);
        assert_eq!(saved.validate(), Err(PresetError::Unreadable));
        // And the file itself is not listed, so a browser cannot offer it.
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("future.json"),
            serde_json::to_string(&saved).unwrap(),
        )
        .unwrap();
        assert!(
            store.list().is_empty(),
            "a preset this build cannot apply must not be listed"
        );
        std::fs::remove_dir_all(root).ok();
    }

    /// A duration outside what a clip accepts is refused at both ends.
    #[test]
    fn a_duration_a_clip_cannot_hold_is_refused_at_both_ends() {
        // No store and no folder: this lane asks the type about its own bounds,
        // so a filesystem here would only be a name nothing reads.
        for bad in [
            preset("Too short", "cross_dissolve", 1, 60),
            preset("Zero", "cross_dissolve", 0, 1),
            preset("Negative", "cross_dissolve", -1, 2),
            preset("Too long", "cross_dissolve", 11, 1),
        ] {
            assert_eq!(
                bad.validate(),
                Err(PresetError::InvalidSettings),
                "{} must be refused",
                bad.name
            );
        }
        // The two boundaries themselves are accepted: a bound that refuses its own
        // edge is an off-by-one nobody can see from the middle of the range.
        for good in [
            preset("Shortest", "cross_dissolve", 1, 30),
            preset("Longest", "cross_dissolve", 10, 1),
        ] {
            assert_eq!(good.validate(), Ok(()), "{} is legal", good.name);
        }
    }

    /// A name rule shared with the effect store, so one dialog cannot accept what
    /// the other refuses.
    #[test]
    fn a_name_is_refused_by_the_same_rule_the_effect_store_uses() {
        for bad in ["", "   ", &"x".repeat(MAX_PRESET_NAME_CHARS + 1), "sla/sh"] {
            let candidate = preset(bad, "cross_dissolve", 1, 2);
            assert_eq!(
                candidate.validate(),
                Err(PresetError::InvalidName),
                "{bad:?} must be refused"
            );
        }
        for good in ["Whip third", "whip_third", "Whip-3", "Whip 3.0"] {
            let candidate = preset(good, "cross_dissolve", 1, 2);
            assert_eq!(candidate.validate(), Ok(()), "{good:?} is legal");
        }
    }

    /// Saving a second preset under one name replaces the first, and deleting
    /// reports whether there was anything to delete.
    #[test]
    fn a_second_save_under_one_name_replaces_it_and_delete_reports_what_it_did() {
        let (store, root) = scratch("replace");
        store
            .save(&preset("Cut", "cross_dissolve", 1, 2))
            .expect("first save");
        store
            .save(&preset("Cut", "whip_pan", 1, 4))
            .expect("second save");
        assert_eq!(store.list().len(), 1, "one name is one preset");
        assert_eq!(store.list()[0].kind, "whip_pan", "the newer value sticks");

        assert_eq!(store.delete("Cut"), Ok(true));
        assert_eq!(store.delete("Cut"), Ok(false), "nothing left to delete");
        std::fs::remove_dir_all(root).ok();
    }

    /// The store lives in its own subdirectory, so a listing of one kind can
    /// never see a file of the other.
    #[test]
    fn the_transition_store_is_a_different_directory_from_the_effect_store() {
        let effects = crate::effect_preset::preset_root();
        let transitions = transition_preset_root();
        assert_eq!(transitions, effects.join(TRANSITION_PRESET_DIRECTORY));
        assert_ne!(transitions, effects);
    }
}
