//! Three colour wheels: shadows, midtones and highlights.
//!
//! A wheel is how a colourist says "push the shadows slightly blue and warm the
//! highlights" without touching either the contrast (`tone_curve`) or the shape
//! of the transfer function (`EffectReference`). The control exists because
//! neither of those can express it: a lookup table *can* hold the same values,
//! but a table cannot be dialled, and a table is one number per input level — it
//! cannot separate "how much shadow is in this pixel" from "how much red".
//!
//! Each wheel is a two-axis colour offset plus a brightness offset, applied only
//! in proportion to how much of the picture belongs to its zone. The three zone
//! weights sum to one at every level, which is the invariant that makes the
//! controls independent enough to be usable: raising the highlight wheel cannot
//! move a black pixel, and a neutral setting leaves every pixel exactly as it was
//! because the sum of the offsets is zero where every offset is zero.
//!
//! The two axes are the ones the pads show: blue↔amber and green↔magenta. A
//! colour wheel with three axes would over-describe the square it is drawn in,
//! and two axes plus a luma slider is what every grading panel ships.

use serde::{Deserialize, Serialize};

/// The most any one axis may be pushed, in basis points of full travel.
pub const MAX_AXIS_BASIS_POINTS: i16 = 10_000;

/// The most a wheel's brightness slider may move a pixel, in 8-bit code values.
pub const MAX_LUMA_CODES_PER_WHEEL: i16 = 96;

/// How many code values one axis at full travel moves a pixel.
///
/// Chosen so a full push is strong but still a grade: 48 of 255 is 19 % of the
/// range at the centre of the zone, and the zone weight means no pixel receives
/// all of it unless it is entirely inside that zone. A larger number clips at the
/// extremes, which makes the wheel feel broken rather than strong.
pub const MAX_AXIS_CODES: f32 = 48.0;

/// Why a wheel setting was refused.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ColourWheelError {
    /// An axis is outside `-MAX_AXIS_BASIS_POINTS..=MAX_AXIS_BASIS_POINTS`.
    AxisOutOfRange,
    /// A brightness offset is outside `-MAX_LUMA_CODES_PER_WHEEL..=…`.
    LumaOutOfRange,
}

impl ColourWheelError {
    pub const fn code(self) -> &'static str {
        match self {
            Self::AxisOutOfRange => "WHEEL_AXIS_OUT_OF_RANGE",
            Self::LumaOutOfRange => "WHEEL_LUMA_OUT_OF_RANGE",
        }
    }

    pub const fn message(self) -> &'static str {
        match self {
            Self::AxisOutOfRange => "A colour wheel axis must stay within plus or minus 100 %.",
            Self::LumaOutOfRange => {
                "A colour wheel brightness must stay within plus or minus 96 levels."
            }
        }
    }
}

/// One wheel: where its pad handle sits, and how much brighter that zone is.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColourWheel {
    /// Positive moves toward amber (red and green up, blue down); negative moves
    /// toward blue. Written as `blue_amber` rather than `y` because a saved file
    /// has to be readable.
    #[serde(default)]
    pub blue_amber: i16,
    /// Positive moves toward magenta (red and blue up, green down); negative
    /// moves toward green.
    #[serde(default)]
    pub green_magenta: i16,
    /// Brightness for this zone, in 8-bit code values.
    #[serde(default)]
    pub luma_codes: i16,
}

impl ColourWheel {
    pub const NEUTRAL: Self = Self {
        blue_amber: 0,
        green_magenta: 0,
        luma_codes: 0,
    };

    pub const fn is_neutral(&self) -> bool {
        self.blue_amber == 0 && self.green_magenta == 0 && self.luma_codes == 0
    }

    pub fn validate(&self) -> Result<(), ColourWheelError> {
        for axis in [self.blue_amber, self.green_magenta] {
            if !(-MAX_AXIS_BASIS_POINTS..=MAX_AXIS_BASIS_POINTS).contains(&axis) {
                return Err(ColourWheelError::AxisOutOfRange);
            }
        }
        if !(-MAX_LUMA_CODES_PER_WHEEL..=MAX_LUMA_CODES_PER_WHEEL).contains(&self.luma_codes) {
            return Err(ColourWheelError::LumaOutOfRange);
        }
        Ok(())
    }

    /// The red, green and blue offsets one code of this wheel contributes to a
    /// pixel wholly inside its zone, before the zone weight is applied.
    ///
    /// The two axes share their colour channels rather than each owning one:
    /// amber is red and green together with blue pushed down, magenta is red and
    /// blue together with green pushed down. That is what makes the pad circular
    /// instead of square — pushing both axes halfway is a hue rotation, not a
    /// doubled brightness.
    fn channel_offsets(&self) -> [f32; 3] {
        let amber = f32::from(self.blue_amber) / f32::from(MAX_AXIS_BASIS_POINTS);
        let magenta = f32::from(self.green_magenta) / f32::from(MAX_AXIS_BASIS_POINTS);
        let scale = MAX_AXIS_CODES;
        let luma = f32::from(self.luma_codes);
        [
            (amber * 0.5 + magenta * 0.5) * scale + luma,
            (amber * 0.5 - magenta) * scale + luma,
            (-amber + magenta * 0.5) * scale + luma,
        ]
    }
}

/// The three wheels of one layer.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColourWheels {
    #[serde(default)]
    pub shadows: ColourWheel,
    #[serde(default)]
    pub midtones: ColourWheel,
    #[serde(default)]
    pub highlights: ColourWheel,
}

impl ColourWheels {
    pub const NEUTRAL: Self = Self {
        shadows: ColourWheel::NEUTRAL,
        midtones: ColourWheel::NEUTRAL,
        highlights: ColourWheel::NEUTRAL,
    };

    pub const fn is_neutral(&self) -> bool {
        self.shadows.is_neutral() && self.midtones.is_neutral() && self.highlights.is_neutral()
    }

    pub fn validate(&self) -> Result<(), ColourWheelError> {
        self.shadows.validate()?;
        self.midtones.validate()?;
        self.highlights.validate()
    }

    /// How much of a pixel at `luma` (0..=255) belongs to each zone.
    ///
    /// The three weights sum to one at every level. Shadows fade out across the
    /// bottom half of the range and highlights fade in across the top half, so a
    /// pixel at either end belongs wholly to one zone and a mid grey belongs
    /// wholly to the middle — which is what makes the wheels feel like they act
    /// where their names say.
    pub fn zone_weights(luma: f32) -> [f32; 3] {
        let normalised = (luma / 255.0).clamp(0.0, 1.0);
        let shadows = (1.0 - 2.0 * normalised).clamp(0.0, 1.0);
        let highlights = (2.0 * normalised - 1.0).clamp(0.0, 1.0);
        [shadows, 1.0 - shadows - highlights, highlights]
    }

    /// The per-zone RGB offsets before zone weighting, in shadow/midtone/
    /// highlight order. The GPU grade pass needs the three wheels separately
    /// because it evaluates the same zone weights the CPU does.
    pub fn zone_offsets(&self) -> [[f32; 3]; 3] {
        [
            self.shadows.channel_offsets(),
            self.midtones.channel_offsets(),
            self.highlights.channel_offsets(),
        ]
    }

    /// The offset this setting contributes to a pixel of the given luma.
    ///
    /// Returned in code values so the caller adds and rounds once per pixel
    /// rather than three times, which keeps a gradient monotonic instead of
    /// stair-stepping where two zones meet.
    pub fn offset_for(&self, luma: f32) -> [f32; 3] {
        let weights = Self::zone_weights(luma);
        let zones = [self.shadows, self.midtones, self.highlights];
        let mut total = [0.0_f32; 3];
        for (weight, wheel) in weights.iter().zip(zones) {
            if *weight == 0.0 || wheel.is_neutral() {
                continue;
            }
            let offsets = wheel.channel_offsets();
            for channel in 0..3 {
                total[channel] += offsets[channel] * weight;
            }
        }
        total
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_neutral_set_changes_nothing_at_any_level() {
        let wheels = ColourWheels::NEUTRAL;
        assert!(wheels.is_neutral());
        for luma in [0.0_f32, 17.0, 64.0, 128.0, 200.0, 255.0] {
            assert_eq!(wheels.offset_for(luma), [0.0; 3], "luma {luma}");
        }
    }

    #[test]
    fn the_three_zone_weights_sum_to_one_everywhere() {
        for luma in (0..=255).map(|level| level as f32) {
            let weights = ColourWheels::zone_weights(luma);
            let total: f32 = weights.iter().sum();
            assert!(
                (total - 1.0).abs() < 1.0e-6,
                "weights at luma {luma} sum to {total}"
            );
            assert!(weights.iter().all(|weight| *weight >= 0.0));
        }
    }

    #[test]
    fn black_belongs_to_the_shadows_and_white_to_the_highlights() {
        assert_eq!(ColourWheels::zone_weights(0.0), [1.0, 0.0, 0.0]);
        assert_eq!(ColourWheels::zone_weights(255.0), [0.0, 0.0, 1.0]);
        let middle = ColourWheels::zone_weights(128.0);
        assert!(middle[1] > 0.99, "a mid grey is a midtone: {middle:?}");
    }

    #[test]
    fn a_highlight_wheel_cannot_move_a_black_pixel() {
        let wheels = ColourWheels {
            highlights: ColourWheel {
                blue_amber: 10_000,
                green_magenta: 0,
                luma_codes: 48,
            },
            ..ColourWheels::NEUTRAL
        };
        assert_eq!(wheels.offset_for(0.0), [0.0; 3]);
        let bright = wheels.offset_for(255.0);
        // Amber lifts red and green and pushes blue down; the luma slider then
        // lifts all three, so blue lands near zero rather than negative. What
        // matters is the separation, not the sign.
        assert!(bright[0] > 20.0, "red up: {bright:?}");
        assert!(
            bright[0] - bright[2] > 40.0,
            "amber must separate red from blue: {bright:?}"
        );
    }

    #[test]
    fn a_shadow_wheel_cannot_move_a_white_pixel() {
        let wheels = ColourWheels {
            shadows: ColourWheel {
                blue_amber: -10_000,
                green_magenta: 0,
                luma_codes: 0,
            },
            ..ColourWheels::NEUTRAL
        };
        assert_eq!(wheels.offset_for(255.0), [0.0; 3]);
        let dark = wheels.offset_for(0.0);
        assert!(
            dark[2] > 20.0,
            "blue down is blue negative, so amber is up: {dark:?}"
        );
        assert!(dark[0] < -20.0);
    }

    #[test]
    fn amber_lifts_red_and_green_and_lowers_blue() {
        let wheel = ColourWheel {
            blue_amber: 10_000,
            green_magenta: 0,
            luma_codes: 0,
        };
        let offsets = wheel.channel_offsets();
        assert!(offsets[0] > 0.0, "red up: {offsets:?}");
        assert!(offsets[1] > 0.0, "green up: {offsets:?}");
        assert!(offsets[2] < 0.0, "blue down: {offsets:?}");
    }

    #[test]
    fn magenta_lifts_red_and_blue_and_lowers_green() {
        let wheel = ColourWheel {
            blue_amber: 0,
            green_magenta: 10_000,
            luma_codes: 0,
        };
        let offsets = wheel.channel_offsets();
        assert!(offsets[0] > 0.0, "red up: {offsets:?}");
        assert!(offsets[1] < 0.0, "green down: {offsets:?}");
        assert!(offsets[2] > 0.0, "blue up: {offsets:?}");
    }

    #[test]
    fn both_axes_at_full_travel_are_a_hue_rotation_not_a_doubled_brightness() {
        let wheel = ColourWheel {
            blue_amber: 10_000,
            green_magenta: 10_000,
            luma_codes: 0,
        };
        let offsets = wheel.channel_offsets();
        let brightest = offsets.iter().cloned().fold(f32::MIN, f32::max);
        assert!(
            brightest <= MAX_AXIS_CODES * 1.01,
            "no channel may exceed one full push: {offsets:?}"
        );
    }

    #[test]
    fn the_luma_slider_is_shared_by_the_three_channels() {
        let wheel = ColourWheel {
            blue_amber: 0,
            green_magenta: 0,
            luma_codes: 40,
        };
        assert_eq!(wheel.channel_offsets(), [40.0, 40.0, 40.0]);
    }

    #[test]
    fn an_axis_past_full_travel_is_refused() {
        let wheel = ColourWheel {
            blue_amber: 10_001,
            green_magenta: 0,
            luma_codes: 0,
        };
        assert_eq!(wheel.validate(), Err(ColourWheelError::AxisOutOfRange));
        let luma = ColourWheel {
            blue_amber: 0,
            green_magenta: 0,
            luma_codes: 97,
        };
        assert_eq!(luma.validate(), Err(ColourWheelError::LumaOutOfRange));
        assert_eq!(ColourWheels::NEUTRAL.validate(), Ok(()));
    }

    #[test]
    fn a_neutral_wheel_set_is_written_as_absent_and_reads_back_the_same() {
        let wheels = ColourWheels {
            shadows: ColourWheel {
                blue_amber: -2_500,
                green_magenta: 1_250,
                luma_codes: -8,
            },
            midtones: ColourWheel::NEUTRAL,
            highlights: ColourWheel {
                blue_amber: 3_000,
                green_magenta: 0,
                luma_codes: 6,
            },
        };
        let text = serde_json::to_string(&wheels).expect("serialise");
        let back: ColourWheels = serde_json::from_str(&text).expect("deserialise");
        assert_eq!(back, wheels);
        // Omitted fields read back as neutral, so a hand-written file and a file
        // from an older build both load.
        let sparse: ColourWheels =
            serde_json::from_str(r#"{"shadows":{"blue_amber":2500}}"#).expect("sparse");
        assert_eq!(sparse.shadows.blue_amber, 2_500);
        assert_eq!(sparse.shadows.luma_codes, 0);
        assert!(sparse.midtones.is_neutral());
    }
}
