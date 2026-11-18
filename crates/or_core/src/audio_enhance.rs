//! One control that makes a voice recording sound like a recording.
//!
//! The DSP already exists, spread across four fields of `AudioSettings`: a noise
//! gate, a hum/de-ess/de-reverb stage, an EQ and a compressor. Reaching a usable
//! result means setting eight numbers that interact — a person who is not an audio
//! engineer has no way to know that 6 dB of noise reduction with 40 % de-reverb and a
//! +2 dB presence lift is "an interview recorded in a kitchen", and no reason to
//! believe it.
//!
//! This module is that knowledge written down once: a PRESET that maps one strength
//! and one intent onto settings the engine already understands. It adds no DSP. What
//! it adds is a control a person can use, and a recipe a lane can hold down.
//!
//! Two rules shape the numbers below:
//!
//! 1. **Conservative by default.** Over-denoising is the failure mode that ruins
//!    speech: a gate that closes between words eats the consonants, and a de-esser
//!    that is too eager turns "s" into "th". Every stage is held well inside its own
//!    bound, and [`VoicePreset::Natural`] exists for a recording that is already good.
//! 2. **Non-destructive.** A preset writes the same `AudioSettings` fields the
//!    inspector writes, so applying one is an ordinary edit: one undo step, visible
//!    numbers afterwards, and the source file untouched. Nobody has to trust a
//!    black box, because the box empties itself into the panel.

use crate::timeline::{
    CompressorSettings, EqSettings, MAX_NOISE_REDUCTION_DECIBELS, VoiceEnhanceSettings,
};

/// What kind of recording this is meant to be.
///
/// The distinction is not "more" versus "less" of the same processing — a focused
/// preset reaches for a tighter gate and more presence because the person asked for
/// intelligibility over naturalness, while Natural leaves the low end and takes less
/// of everything.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VoicePreset {
    /// Speech first: a closer gate, more presence, more room removed.
    Focused,
    /// Keeps the recording sounding like itself: lighter on every stage.
    Natural,
}

impl VoicePreset {
    /// Every preset, in the order a picker shows them.
    pub const ALL: [Self; 2] = [Self::Focused, Self::Natural];

    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::Focused => "voice",
            Self::Natural => "natural",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Focused => "Voice",
            Self::Natural => "Natural",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "voice" | "focused" => Some(Self::Focused),
            "natural" => Some(Self::Natural),
            _ => None,
        }
    }
}

/// The whole of what one enhancement asks for, with the reason it asked.
///
/// Returned as data rather than written straight onto a clip so a caller can show
/// what a preset WOULD do, preview it, and refuse it — and so a lane can assert the
/// recipe without a project.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EnhanceRecipe {
    pub preset: VoicePreset,
    /// How hard to work, 0..=100. Zero is the identity.
    pub strength_hundredths: u8,
    pub noise_reduction_decibels: u32,
    pub voice_enhance: VoiceEnhanceSettings,
    pub eq: EqSettings,
    pub compressor: CompressorSettings,
}

impl EnhanceRecipe {
    /// Whether this recipe would ADD anything.
    ///
    /// Answered from the STAGES, not from the strength. The first version asked
    /// `strength_hundredths > 0` as well, so a zero-strength recipe reported that it
    /// would add something while writing nothing — a button that says it will do work
    /// and then does none. The question is "does this recipe add a stage", and only
    /// the stages can answer it.
    ///
    /// Note what this does NOT mean: a zero-strength recipe CLEARS the four stages
    /// (see [`apply_recipe`]), which is the reset a person needs in order to undo an
    /// enhancement without undoing an edit they do not remember making. So
    /// `false` here means "adds nothing", never "writes nothing".
    pub fn changes_anything(&self) -> bool {
        let (noise, voice, eq, compressor) = self.into_stages();
        noise > 0 || voice.is_some() || eq.is_some() || compressor.is_some()
    }

    /// The stages as the settings type the engine takes.
    ///
    /// Returns each field separately rather than an `AudioSettings`, because a
    /// preset must not touch a clip's gain, its pan, its fades or its automation —
    /// a preset that reset a fader would be an edit nobody asked for hiding inside
    /// one they did.
    pub fn into_stages(
        self,
    ) -> (
        u32,
        Option<VoiceEnhanceSettings>,
        Option<EqSettings>,
        Option<CompressorSettings>,
    ) {
        if self.strength_hundredths == 0 {
            return (0, None, None, None);
        }
        (
            self.noise_reduction_decibels,
            (!self.voice_enhance.is_none()).then_some(self.voice_enhance),
            (!self.eq.is_flat()).then_some(self.eq),
            Some(self.compressor),
        )
    }
}

/// The recipe for one strength and one intent.
///
/// `mains_hz` is 50, 60 or 0. It is an ARGUMENT rather than a constant because the
/// hum a recording picks up depends on the country it was made in, and a notch at the
/// wrong frequency removes a band of the voice instead of the hum.
pub fn enhance_recipe(
    preset: VoicePreset,
    strength_hundredths: u8,
    mains_hz: u16,
) -> EnhanceRecipe {
    let strength = strength_hundredths.min(100);
    let mains = if matches!(mains_hz, 50 | 60) {
        mains_hz
    } else {
        0
    };
    // Everything scales from the strength, so zero is genuinely the identity rather
    // than "one notch quieter". Integer arithmetic throughout: these numbers are
    // settings, not samples, and a float here would make the recipe unreproducible
    // across builds.
    let scale = |maximum: u32| -> u32 { maximum * u32::from(strength) / 100 };

    let (noise_ceiling, de_ess_ceiling, de_reverb_ceiling, presence, compressor_threshold) =
        match preset {
            // A focused preset is willing to trade a little naturalness for a clearer
            // word: a tighter gate, more room out, more presence.
            VoicePreset::Focused => (12_u32, 45_u32, 55_u32, 2_500_i16, -18_000_i32),
            // A natural preset takes about two thirds of that and leaves the low end
            // closer to where it was.
            VoicePreset::Natural => (7, 28, 35, 1_200, -15_000),
        };
    // The gate is the stage that ruins speech when it is overdone, so it is capped
    // below the engine's own limit rather than at it.
    let noise_reduction_decibels = scale(noise_ceiling).min(MAX_NOISE_REDUCTION_DECIBELS.min(16));
    EnhanceRecipe {
        preset,
        strength_hundredths: strength,
        noise_reduction_decibels,
        voice_enhance: VoiceEnhanceSettings {
            hum_hz: mains,
            de_ess_hundredths: u8::try_from(scale(de_ess_ceiling)).unwrap_or(0),
            de_reverb_hundredths: u8::try_from(scale(de_reverb_ceiling)).unwrap_or(0),
        },
        // Presence is the one boost a voice wants: a lift around 3 kHz is where
        // intelligibility lives. The low end is CUT rather than boosted, because a
        // close microphone's proximity effect is what makes a voice sound boomy, and
        // cutting it is what makes room for the presence band.
        eq: EqSettings {
            low_frequency_hz: 120,
            low_gain_millidecibels: -i16::try_from(scale(200)).unwrap_or(0),
            mid_frequency_hz: 3_000,
            mid_gain_millidecibels: i16::try_from(scale(u32::try_from(presence).unwrap_or(0)))
                .unwrap_or(0),
            mid_q_hundredths: 90,
            high_frequency_hz: 8_000,
            high_gain_millidecibels: 0,
        },
        // A gentle ratio, because a compressor on speech is there to hold the level
        // steady rather than to be heard.
        compressor: CompressorSettings {
            threshold_millidecibels: compressor_threshold,
            ratio_hundredths: 300,
            attack_milliseconds: 12,
            release_milliseconds: 180,
            makeup_gain_millidecibels: 0,
        },
    }
}

/// What applying a preset would do, in one line a person can read.
///
/// Written here rather than in a UI for the same reason `AudioBus::summary` is: a
/// button, a CLI listing and an evidence page should not each invent their own words
/// for the same recipe.
pub fn recipe_summary(recipe: EnhanceRecipe) -> String {
    if recipe.strength_hundredths == 0 {
        return "no change".to_owned();
    }
    let mut parts = vec![format!(
        "{}% {}",
        recipe.strength_hundredths,
        recipe.preset.label().to_lowercase()
    )];
    if recipe.noise_reduction_decibels > 0 {
        parts.push(format!("gate {} dB", recipe.noise_reduction_decibels));
    }
    if recipe.voice_enhance.hum_hz > 0 {
        parts.push(format!("hum {} Hz", recipe.voice_enhance.hum_hz));
    }
    if recipe.voice_enhance.de_ess_hundredths > 0 {
        parts.push(format!("de-ess {}", recipe.voice_enhance.de_ess_hundredths));
    }
    if recipe.voice_enhance.de_reverb_hundredths > 0 {
        parts.push(format!(
            "room out {}",
            recipe.voice_enhance.de_reverb_hundredths
        ));
    }
    if recipe.eq.mid_gain_millidecibels > 0 {
        parts.push(format!(
            "presence +{:.1} dB",
            f32::from(recipe.eq.mid_gain_millidecibels) / 1_000.0
        ));
    }
    parts.join(" · ")
}

/// Projects a preset onto an existing clip's four stages, leaving everything else.
///
/// Takes the settings it is modifying so a caller's other fields survive. That is the
/// whole contract: an enhancement is an EDIT of four fields, not a replacement of the
/// clip's sound.
pub fn apply_recipe(recipe: EnhanceRecipe, settings: &mut crate::timeline::AudioSettings) {
    let (noise, voice, eq, compressor) = recipe.into_stages();
    settings.noise_reduction_decibels = noise;
    settings.voice_enhance = voice;
    settings.eq = eq;
    settings.compressor = compressor;
}

#[cfg(test)]
mod tests {
    use super::{EnhanceRecipe, VoicePreset, apply_recipe, enhance_recipe, recipe_summary};
    use crate::timeline::{AudioSettings, MAX_NOISE_REDUCTION_DECIBELS};

    /// Zero strength CLEARS the four stages and leaves everything else alone.
    ///
    /// This is the reset a person needs: a clip that has been enhanced must be able to
    /// get its sound back without undoing an edit they do not remember making. The
    /// first draft of this lane asserted the settings were UNCHANGED and failed, with
    /// `noise_reduction_decibels: 0` against the fixture's `9` — the lane was asking
    /// for the wrong thing. A reset that left a previous gate in place would be a
    /// button that says "off" while the gate keeps running.
    #[test]
    fn a_zero_strength_preset_clears_what_a_previous_one_set() {
        let mut settings = AudioSettings {
            gain_millidecibels: -640,
            pan_basis_points: 2_500,
            noise_reduction_decibels: 9,
            ..AudioSettings::DEFAULT
        };
        settings.fade_in = crate::time::RationalTime::new(1, 2).expect("half a second");
        let before = settings.clone();
        let recipe = enhance_recipe(VoicePreset::Focused, 0, 60);
        assert!(
            !recipe.changes_anything(),
            "a zero-strength recipe adds no stage, so a button can say it will do no work"
        );
        assert_eq!(recipe_summary(recipe), "no change");
        apply_recipe(recipe, &mut settings);
        assert_eq!(
            settings.noise_reduction_decibels, 0,
            "a reset must clear a gate an earlier preset set"
        );
        assert!(settings.eq.is_none() && settings.compressor.is_none());
        assert!(settings.voice_enhance.is_none());
        assert_eq!(
            (
                settings.gain_millidecibels,
                settings.pan_basis_points,
                settings.fade_in,
            ),
            (
                before.gain_millidecibels,
                before.pan_basis_points,
                before.fade_in,
            ),
            "and it must not touch the clip's level, pan or fades"
        );
    }

    /// A preset touches the four stages it owns and NOTHING else.
    ///
    /// A preset that reset a fader, a fade or an automation curve would be an edit
    /// nobody asked for hiding inside one they did — and the person would hear a
    /// level change they never made.
    #[test]
    fn a_preset_never_touches_gain_pan_fades_or_automation() {
        let mut settings = AudioSettings {
            gain_millidecibels: -640,
            pan_basis_points: 2_500,
            ..AudioSettings::DEFAULT
        };
        settings.fade_in = crate::time::RationalTime::new(1, 2).expect("half a second");
        settings.fade_out = crate::time::RationalTime::new(3, 4).expect("three quarters");
        settings.gain_automation = Some(crate::timeline::KeyframeTrack::default());
        let untouched = (
            settings.gain_millidecibels,
            settings.pan_basis_points,
            settings.fade_in,
            settings.fade_out,
            settings.gain_automation.clone(),
        );
        apply_recipe(enhance_recipe(VoicePreset::Focused, 80, 60), &mut settings);
        assert!(
            settings.noise_reduction_decibels > 0,
            "the gate must engage"
        );
        assert_eq!(
            (
                settings.gain_millidecibels,
                settings.pan_basis_points,
                settings.fade_in,
                settings.fade_out,
                settings.gain_automation,
            ),
            untouched,
            "an enhancement edits four stages, not the clip's level or its shape over time"
        );
    }

    /// The two presets differ in a direction, not merely in magnitude.
    ///
    /// Focused is for intelligibility and Natural is for keeping the recording's own
    /// character, so Focused removes MORE room and adds MORE presence — if both moved
    /// together, the choice would be a strength slider with two names.
    #[test]
    fn the_two_presets_lean_different_ways() {
        let focused = enhance_recipe(VoicePreset::Focused, 100, 0);
        let natural = enhance_recipe(VoicePreset::Natural, 100, 0);
        assert!(
            focused.voice_enhance.de_reverb_hundredths > natural.voice_enhance.de_reverb_hundredths,
            "a focused preset takes more room out: {} against {}",
            focused.voice_enhance.de_reverb_hundredths,
            natural.voice_enhance.de_reverb_hundredths
        );
        assert!(
            focused.eq.mid_gain_millidecibels > natural.eq.mid_gain_millidecibels,
            "and lifts presence further"
        );
        assert!(
            focused.noise_reduction_decibels >= natural.noise_reduction_decibels,
            "and gates at least as hard"
        );
        assert!(
            natural.voice_enhance.de_ess_hundredths > 0,
            "but both still de-ess: sibilance is what an untreated voice recording has"
        );
    }

    /// Strength moves every stage in the same direction, monotonically.
    ///
    /// A recipe whose gate rose while its de-reverb fell would be two controls
    /// disagreeing about what "more" means, and no person could predict it.
    #[test]
    fn strength_moves_every_stage_the_same_way() {
        let levels = [0_u8, 25, 50, 75, 100];
        let mut previous: Option<EnhanceRecipe> = None;
        for strength in levels {
            let recipe = enhance_recipe(VoicePreset::Focused, strength, 60);
            if let Some(previous) = previous {
                assert!(
                    recipe.noise_reduction_decibels >= previous.noise_reduction_decibels,
                    "the gate must not close as strength rises"
                );
                assert!(
                    recipe.voice_enhance.de_reverb_hundredths
                        >= previous.voice_enhance.de_reverb_hundredths
                );
                assert!(
                    recipe.eq.mid_gain_millidecibels >= previous.eq.mid_gain_millidecibels,
                    "presence must not fall as strength rises"
                );
            }
            previous = Some(recipe);
        }
    }

    /// A gate is never pushed to the engine's limit, at any strength.
    ///
    /// Over-denoising is the failure mode that ruins speech: a gate that closes between
    /// words eats the consonants. The recipe caps itself below the engine's own bound,
    /// which is what makes "100 %" a strong setting rather than a destructive one.
    #[test]
    fn even_full_strength_leaves_the_gate_headroom() {
        for preset in VoicePreset::ALL {
            let recipe = enhance_recipe(preset, 100, 60);
            assert!(
                recipe.noise_reduction_decibels < MAX_NOISE_REDUCTION_DECIBELS,
                "{} at full strength reached the engine's own gate limit, which is a \
                 destructive setting: {} of {}",
                preset.label(),
                recipe.noise_reduction_decibels,
                MAX_NOISE_REDUCTION_DECIBELS
            );
            assert!(
                recipe.voice_enhance.de_ess_hundredths <= 60,
                "a de-esser past 60% starts turning 's' into 'th'"
            );
        }
    }

    /// A mains frequency the engine does not notch is dropped rather than stored.
    ///
    /// A notch at the wrong frequency removes a band of the VOICE instead of the hum,
    /// so a wrong argument must leave hum removal off rather than place a filter where
    /// it will be heard.
    #[test]
    fn a_mains_frequency_the_engine_cannot_notch_turns_hum_removal_off() {
        for mains in [0_u16, 50, 60, 55, 1_000] {
            let recipe = enhance_recipe(VoicePreset::Focused, 100, mains);
            match mains {
                50 | 60 => assert_eq!(
                    recipe.voice_enhance.hum_hz, mains,
                    "a real mains frequency must be notched at itself"
                ),
                _ => assert_eq!(
                    recipe.voice_enhance.hum_hz, 0,
                    "a frequency the engine does not notch must not be stored"
                ),
            }
        }
    }

    /// The summary names every stage that would run, and only those.
    ///
    /// It is the one sentence a button shows before a person applies anything, so a
    /// stage that is silently absent from it is a change they did not agree to.
    #[test]
    fn the_summary_names_the_stages_that_will_run() {
        let summary = recipe_summary(enhance_recipe(VoicePreset::Focused, 80, 60));
        for expected in ["80%", "gate", "hum 60 Hz", "de-ess", "room out", "presence"] {
            assert!(
                summary.contains(expected),
                "the summary must name {expected}: {summary}"
            );
        }
        // With hum removal off, the line must not claim a notch.
        let no_mains = recipe_summary(enhance_recipe(VoicePreset::Focused, 80, 0));
        assert!(
            !no_mains.contains("hum"),
            "the summary named a stage that will not run: {no_mains}"
        );
    }
}
