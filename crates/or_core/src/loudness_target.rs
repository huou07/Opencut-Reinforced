// Turning "the mix is 4.2 LU too loud" into the one number a fader takes.

use serde::{Deserialize, Serialize};

/// The delivery level a programme is finished against.
///
/// A closed set rather than a free number, for the same reason the effect set is
/// closed: a target is a published specification, and a project that stored
/// "-14.0" with no name would be a project whose delivery level nobody can look
/// up. `Broadcast` and `Streaming` are the two the meter already reports a
/// distance from, so the control and the readout cannot disagree about what
/// "broadcast" means.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoudnessTarget {
    /// EBU R128 / ATSC A/85: what a broadcaster's spec asks for.
    #[default]
    Broadcast,
    /// The level a platform normalises to.
    Streaming,
}

impl LoudnessTarget {
    pub const ALL: [Self; 2] = [Self::Broadcast, Self::Streaming];

    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::Broadcast => "broadcast",
            Self::Streaming => "streaming",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Broadcast => "Broadcast",
            Self::Streaming => "Streaming",
        }
    }

    /// The integrated loudness the target asks for, in LUFS.
    ///
    /// One place, so a control, a CLI verb and a delivery report cannot each
    /// carry their own copy of a published number.
    pub const fn lufs(self) -> f32 {
        match self {
            Self::Broadcast => -23.0,
            Self::Streaming => -14.0,
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "broadcast" | "r128" | "ebu" | "tv" => Some(Self::Broadcast),
            "streaming" | "web" | "online" | "platform" => Some(Self::Streaming),
            _ => None,
        }
    }
}

/// A distance under which nothing is worth moving.
///
/// Half a tenth of a LU: below this the measurement is inside its own noise, and
/// a control that moved the master for it would make a mix that is already on
/// target look like work.
pub const LOUDNESS_DEADBAND_LU: f32 = 0.05;

/// What a caller should do about the distance from a target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoudnessCorrection {
    /// The master gain that would put the mix on target, in millidecibels.
    pub gain_millidecibels: i32,
    /// How far the mix has to move, in LU. Positive means it is too quiet.
    pub distance_lu: f32,
    /// Whether the master's own range stopped the answer short.
    ///
    /// A mix 40 LU too quiet cannot be fixed by a fader that stops at +24 dB, and
    /// saying so is the difference between a control and a lie.
    pub clamped: bool,
    /// Whether a limiter ceiling is set.
    ///
    /// The master is measured AFTER the gain and the limiter, so with no ceiling
    /// the distance is exactly the gain to apply. With a ceiling the limiter
    /// absorbs part of any increase, so applying the full distance lands short —
    /// this flag is how a surface says "apply, then look again" instead of
    /// promising one press.
    pub limiter_engaged: bool,
}

impl LoudnessCorrection {
    /// Whether pressing the control would change anything.
    ///
    /// False inside the deadband: a button that writes the gain the mix already
    /// has is a button that reports work nobody did.
    pub fn is_actionable(&self) -> bool {
        self.distance_lu.abs() > LOUDNESS_DEADBAND_LU
    }
}

/// The master gain that would take a measured programme to a delivery target.
///
/// `None` when nothing was measured: a programme with no audible content has no
/// distance from a target, and answering 0.0 mdB would claim it is already
/// finished.
///
/// The gain is absolute rather than a delta, because a surface that sent a delta
/// would have to read the current gain first, and a read between an edit and its
/// write is how two surfaces come to disagree about what the mix is.
pub fn correction_for(
    measured_lufs: f32,
    target: LoudnessTarget,
    current_gain_millidecibels: i32,
    ceiling_millidecibels: Option<i32>,
) -> Option<LoudnessCorrection> {
    if !measured_lufs.is_finite() {
        return None;
    }
    let distance_lu = target.lufs() - measured_lufs;
    if !distance_lu.is_finite() {
        return None;
    }
    let wanted =
        i64::from(current_gain_millidecibels) + (f64::from(distance_lu) * 1_000.0).round() as i64;
    let clamped_low = wanted < i64::from(crate::MIN_MASTER_GAIN_MILLIDECIBELS);
    let clamped_high = wanted > i64::from(crate::MAX_MASTER_GAIN_MILLIDECIBELS);
    let gain = wanted.clamp(
        i64::from(crate::MIN_MASTER_GAIN_MILLIDECIBELS),
        i64::from(crate::MAX_MASTER_GAIN_MILLIDECIBELS),
    ) as i32;
    Some(LoudnessCorrection {
        gain_millidecibels: gain,
        distance_lu,
        clamped: clamped_low || clamped_high,
        limiter_engaged: ceiling_millidecibels.is_some(),
    })
}

/// The sentence a surface shows before a person presses the control.
///
/// Written here rather than in a widget so the panel, the CLI and an agent's
/// report cannot describe the same arithmetic three ways.
pub fn correction_summary(correction: LoudnessCorrection, target: LoudnessTarget) -> String {
    let distance = correction.distance_lu;
    if distance.abs() <= LOUDNESS_DEADBAND_LU {
        return format!("Already at {} ({:.1} LUFS).", target.label(), target.lufs());
    }
    let mut text = format!(
        "{} {:.1} LU to reach {} ({:.1} LUFS): master {}{:.1} dB.",
        if distance > 0.0 { "Raise" } else { "Lower" },
        distance.abs(),
        target.label(),
        target.lufs(),
        if correction.gain_millidecibels >= 0 {
            "+"
        } else {
            "-"
        },
        (correction.gain_millidecibels.abs() as f32) / 1_000.0,
    );
    if correction.clamped {
        text.push_str(" The master cannot go further, so the mix needs its levels changed, not only its output.");
    }
    if correction.limiter_engaged {
        text.push_str(" A limiter ceiling is set, so the loudness will move by less than the fader; measure again after.");
    }
    text
}

/// Lanes for the correction arithmetic.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quiet_mix_raises_and_a_loud_one_lowers() {
        let quiet = correction_for(-27.0, LoudnessTarget::Broadcast, 0, None).expect("measured");
        assert_eq!(quiet.gain_millidecibels, 4_000, "four LU up");
        assert!(quiet.distance_lu > 0.0);
        let loud = correction_for(-18.0, LoudnessTarget::Broadcast, 0, None).expect("measured");
        assert_eq!(loud.gain_millidecibels, -5_000, "five LU down");
        assert!(loud.distance_lu < 0.0);
    }

    #[test]
    fn the_answer_is_absolute_not_a_delta() {
        // A master already pulled down 6 dB must end at -6 + 4 = -2 dB, not at 4 dB
        // above unity, or pressing the control twice would keep stacking.
        let correction = correction_for(-27.0, LoudnessTarget::Broadcast, -6_000, None).expect("x");
        assert_eq!(correction.gain_millidecibels, -2_000);
    }

    #[test]
    fn the_two_targets_differ_by_their_published_gap() {
        let broadcast = correction_for(-20.0, LoudnessTarget::Broadcast, 0, None).expect("x");
        let streaming = correction_for(-20.0, LoudnessTarget::Streaming, 0, None).expect("x");
        assert_eq!(broadcast.gain_millidecibels, -3_000);
        assert_eq!(streaming.gain_millidecibels, 6_000);
        assert_eq!(
            streaming.gain_millidecibels - broadcast.gain_millidecibels,
            9_000,
            "the published -23 and -14 use the same scale"
        );
    }

    #[test]
    fn a_master_that_cannot_reach_says_so_rather_than_silently_stopping() {
        // 60 LU below the target is a broken mix, not a fader move.
        let correction = correction_for(-83.0, LoudnessTarget::Broadcast, 0, None).expect("x");
        assert!(correction.clamped, "the master's own range stopped it");
        assert_eq!(
            correction.gain_millidecibels,
            crate::MAX_MASTER_GAIN_MILLIDECIBELS
        );
        let summary = correction_summary(correction, LoudnessTarget::Broadcast);
        assert!(
            summary.contains("cannot go further"),
            "a clamped answer must say the mix needs more than a fader: {summary}"
        );
    }

    #[test]
    fn a_ceiling_means_the_next_measurement_is_the_truth() {
        let with_ceiling =
            correction_for(-20.0, LoudnessTarget::Broadcast, 0, Some(-1_000)).expect("x");
        assert!(with_ceiling.limiter_engaged);
        let without = correction_for(-20.0, LoudnessTarget::Broadcast, 0, None).expect("x");
        assert!(!without.limiter_engaged);
        let summary = correction_summary(with_ceiling, LoudnessTarget::Broadcast);
        assert!(
            summary.contains("measure again"),
            "a limited master must not promise one press: {summary}"
        );
    }

    #[test]
    fn a_mix_inside_the_deadband_is_not_worth_moving() {
        let barely = correction_for(-23.02, LoudnessTarget::Broadcast, 0, None).expect("x");
        assert!(
            !barely.is_actionable(),
            "2 hundredths of an LU is inside the measurement's own noise"
        );
        let clearly = correction_for(-24.0, LoudnessTarget::Broadcast, 0, None).expect("x");
        assert!(clearly.is_actionable(), "a whole LU is a real move");
    }

    #[test]
    fn nothing_measured_has_no_distance() {
        assert!(correction_for(f32::NEG_INFINITY, LoudnessTarget::Broadcast, 0, None).is_none());
        assert!(correction_for(f32::NAN, LoudnessTarget::Broadcast, 0, None).is_none());
    }

    #[test]
    fn a_mix_already_on_target_is_described_as_such() {
        let correction = correction_for(-23.0, LoudnessTarget::Broadcast, 0, None).expect("x");
        assert_eq!(correction.gain_millidecibels, 0);
        let summary = correction_summary(correction, LoudnessTarget::Broadcast);
        assert!(
            summary.contains("Already at"),
            "a mix on target needs a sentence, not a button that writes zero: {summary}"
        );
    }

    #[test]
    fn the_targets_have_one_published_number_each() {
        assert_eq!(LoudnessTarget::Broadcast.lufs(), -23.0);
        assert_eq!(LoudnessTarget::Streaming.lufs(), -14.0);
        for target in LoudnessTarget::ALL {
            assert_eq!(
                LoudnessTarget::parse(target.wire_name()),
                Some(target),
                "every target must parse back from its own wire name"
            );
        }
        assert_eq!(
            LoudnessTarget::parse("  R128 "),
            Some(LoudnessTarget::Broadcast)
        );
        assert_eq!(LoudnessTarget::parse("cinema"), None);
    }
}
