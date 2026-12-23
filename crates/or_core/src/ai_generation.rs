//! Project-level settings for AI-generated video (MotionScene and the other
//! generated-video paths).
//!
//! These settings belong to the project, not to an export or a preview: they
//! decide what resolution and frame rate the generator produces at the source,
//! so a generated asset is rendered once at its target shape instead of being
//! rendered larger or faster and thrown away afterwards. They are deliberately
//! separate from the sequence canvas/frame-rate (which govern the edit) and from
//! any export profile.

use serde::{Deserialize, Serialize};

use crate::time::RationalRate;

/// Default target for a project that has never set one.
pub const AI_VIDEO_DEFAULT_WIDTH: u32 = 1_920;
pub const AI_VIDEO_DEFAULT_HEIGHT: u32 = 1_080;
pub const AI_VIDEO_DEFAULT_RATE_NUMERATOR: u32 = 30;
pub const AI_VIDEO_DEFAULT_RATE_DENOMINATOR: u32 = 1;

/// Named short-side resolutions offered in the settings surface.
pub const AI_VIDEO_RESOLUTION_PRESETS: [u32; 5] = [144, 360, 720, 1080, 1440];
/// Named frame rates offered in the settings surface.
pub const AI_VIDEO_FRAME_RATE_PRESETS: [(u32, u32); 6] =
    [(24, 1), (25, 1), (30, 1), (48, 1), (50, 1), (60, 1)];

/// The most a generated video may be in either dimension.
///
/// The MotionScene rasteriser and the materialiser's own dialog both bound a
/// canvas at 4096 by 4096; carrying the same bound here makes the setting a
/// value the generator can honour rather than one it would refuse later.
pub const MAX_AI_VIDEO_DIMENSION: u32 = 4_096;
pub const MIN_AI_VIDEO_DIMENSION: u32 = 16;
/// Bounds on a rational frame rate accepted for generation. Wide enough for the
/// broadcast rational rates (24000/1001, 30000/1001) while still bounding a rate
/// whose arithmetic would overflow or produce an unbounded sequence.
pub const MAX_AI_VIDEO_RATE_NUMERATOR: u32 = 1_000_000;
pub const MAX_AI_VIDEO_RATE_DENOMINATOR: u32 = 1_000_000;

/// The resolution and frame rate a project's generated video is produced at.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AiVideoGenerationSettings {
    pub width: u32,
    pub height: u32,
    pub frame_rate: RationalRate,
}

impl AiVideoGenerationSettings {
    /// The defaults every surface used before this setting existed and which a
    /// project that has never set one still gets.
    pub fn default_landscape() -> Self {
        Self {
            width: AI_VIDEO_DEFAULT_WIDTH,
            height: AI_VIDEO_DEFAULT_HEIGHT,
            frame_rate: RationalRate::new(
                AI_VIDEO_DEFAULT_RATE_NUMERATOR,
                AI_VIDEO_DEFAULT_RATE_DENOMINATOR,
            )
            .expect("the default generation frame rate is valid"),
        }
    }

    pub fn new(width: u32, height: u32, frame_rate: RationalRate) -> Option<Self> {
        let settings = Self {
            width,
            height,
            frame_rate,
        };
        settings.is_valid().then_some(settings)
    }

    pub fn is_valid(&self) -> bool {
        (MIN_AI_VIDEO_DIMENSION..=MAX_AI_VIDEO_DIMENSION).contains(&self.width)
            && (MIN_AI_VIDEO_DIMENSION..=MAX_AI_VIDEO_DIMENSION).contains(&self.height)
            && self.frame_rate.numerator() > 0
            && self.frame_rate.denominator() > 0
            && self.frame_rate.numerator() <= MAX_AI_VIDEO_RATE_NUMERATOR
            && self.frame_rate.denominator() <= MAX_AI_VIDEO_RATE_DENOMINATOR
    }

    pub fn frame_rate_parts(self) -> (u32, u32) {
        (self.frame_rate.numerator(), self.frame_rate.denominator())
    }
}

impl Default for AiVideoGenerationSettings {
    fn default() -> Self {
        Self::default_landscape()
    }
}

/// Resolution dimensions for a named short side while preserving the project's
/// aspect ratio and orientation.
///
/// `144p` is a short side, not a width: on a landscape 16:9 project it is
/// 256×144 and on a portrait one it is 144×256. Both sides are rounded to even
/// pixels within the supported range, so an odd aspect ratio cannot produce a
/// canvas the video writer would refuse.
pub fn resolution_for_short_side(
    short_side: u32,
    aspect_width: u32,
    aspect_height: u32,
) -> Option<(u32, u32)> {
    if !AI_VIDEO_RESOLUTION_PRESETS.contains(&short_side) || aspect_width == 0 || aspect_height == 0
    {
        return None;
    }
    let long = |short: u32, num: u32, den: u32| -> u32 {
        let scaled = u128::from(short) * u128::from(num) / u128::from(den);
        let rounded = (scaled + 1) / 2 * 2;
        u32::try_from(rounded)
            .unwrap_or(MAX_AI_VIDEO_DIMENSION)
            .clamp(MIN_AI_VIDEO_DIMENSION, MAX_AI_VIDEO_DIMENSION)
    };
    if aspect_width >= aspect_height {
        Some((
            long(short_side, aspect_width, aspect_height),
            short_side.max(MIN_AI_VIDEO_DIMENSION),
        ))
    } else {
        Some((
            short_side.max(MIN_AI_VIDEO_DIMENSION),
            long(short_side, aspect_height, aspect_width),
        ))
    }
}

/// What produced a generated video file.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaGenerationKind {
    /// A code artefact turned into a MotionScene.
    Code,
    /// A MotionScene document.
    Scene,
    /// The Motion panel's composed draft.
    Draft,
    /// A reusable motion asset rendered with parameters.
    Asset,
}

impl MediaGenerationKind {
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::Code => "code",
            Self::Scene => "scene",
            Self::Draft => "draft",
            Self::Asset => "asset",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "code" => Some(Self::Code),
            "scene" => Some(Self::Scene),
            "draft" => Some(Self::Draft),
            "asset" => Some(Self::Asset),
            _ => None,
        }
    }
}

/// Metadata recorded on a generated video media item: the resolution, frame rate
/// and generation configuration it was actually produced with.
///
/// Stored in the project file beside the media item so a later settings change
/// can name the exact assets that no longer match, and so opening an old
/// project without this record changes nothing.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MediaGenerationMetadata {
    pub kind: MediaGenerationKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    pub width: u32,
    pub height: u32,
    pub frame_rate: RationalRate,
    pub settings: AiVideoGenerationSettings,
}

impl MediaGenerationMetadata {
    pub fn new(
        kind: MediaGenerationKind,
        source: Option<String>,
        width: u32,
        height: u32,
        frame_rate: RationalRate,
        settings: AiVideoGenerationSettings,
    ) -> Option<Self> {
        let metadata = Self {
            kind,
            source,
            width,
            height,
            frame_rate,
            settings,
        };
        metadata.is_valid().then_some(metadata)
    }

    pub fn is_valid(&self) -> bool {
        self.width > 0
            && self.height > 0
            && self.width <= 7_680
            && self.height <= 7_680
            && self.frame_rate.numerator() > 0
            && self.frame_rate.denominator() > 0
            && self.settings.is_valid()
            && self
                .source
                .as_deref()
                .is_none_or(|source| !source.trim().is_empty() && source.len() <= 1_024)
    }

    /// What no longer matches the project's current generation settings.
    ///
    /// Only the settings that change the generated bytes are named: resolution
    /// and frame rate. A matching asset is `current` even if other unrelated
    /// project settings moved on.
    pub fn differences_from(&self, current: AiVideoGenerationSettings) -> Vec<&'static str> {
        let mut differences = Vec::new();
        if self.width != current.width || self.height != current.height {
            differences.push("resolution");
        }
        if self.frame_rate != current.frame_rate {
            differences.push("frame_rate");
        }
        differences
    }

    pub fn is_outdated(&self, current: AiVideoGenerationSettings) -> bool {
        !self.differences_from(current).is_empty()
    }
}

/// One generated asset and whether it still matches the project's settings.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeneratedAssetState {
    pub media_id: crate::MediaId,
    pub kind: MediaGenerationKind,
    pub source: Option<String>,
    pub width: u32,
    pub height: u32,
    pub frame_rate: RationalRate,
    pub settings: AiVideoGenerationSettings,
    /// True when the asset's own shape and rate match the project's current
    /// generation settings.
    pub compatible: bool,
    /// The settings that differ, when `compatible` is false.
    pub differences: Vec<String>,
    /// True when the sequence frame rate is higher than this asset's own rate,
    /// so exporting at the sequence rate would repeat frames instead of giving
    /// the motion a fresh render at that rate.
    pub export_needs_regeneration: bool,
}

/// The project's AI generation settings plus what each generated asset says
/// about them.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AiGenerationState {
    /// Stored value; absent on a project that never set one.
    pub settings: Option<AiVideoGenerationSettings>,
    /// The value a generator uses when `settings` is absent.
    pub effective: AiVideoGenerationSettings,
    pub generated_assets: Vec<GeneratedAssetState>,
    /// A sentence for the export surface when any generated source would need a
    /// fresh render to deliver real motion at the export frame rate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub export_warning: Option<String>,
}

/// Compares two rational rates for ordering using exact cross multiplication.
pub fn rate_greater_than(left: RationalRate, right: RationalRate) -> bool {
    u128::from(left.numerator()) * u128::from(right.denominator())
        > u128::from(right.numerator()) * u128::from(left.denominator())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rate(numerator: u32, denominator: u32) -> RationalRate {
        RationalRate::new(numerator, denominator).unwrap()
    }

    #[test]
    fn presets_keep_landscape_and_portrait_shapes() {
        assert_eq!(resolution_for_short_side(144, 16, 9), Some((256, 144)));
        assert_eq!(resolution_for_short_side(1080, 16, 9), Some((1920, 1080)));
        assert_eq!(resolution_for_short_side(720, 9, 16), Some((720, 1280)));
        assert_eq!(resolution_for_short_side(360, 1, 1), Some((360, 360)));
        assert_eq!(resolution_for_short_side(999, 16, 9), None);
    }

    #[test]
    fn settings_bound_dimensions_and_rational_rates() {
        assert!(AiVideoGenerationSettings::new(1920, 1080, rate(30, 1)).is_some());
        assert!(AiVideoGenerationSettings::new(1920, 1080, rate(24_000, 1_001)).is_some());
        assert!(AiVideoGenerationSettings::new(15, 1080, rate(30, 1)).is_none());
        assert!(AiVideoGenerationSettings::new(8192, 1080, rate(30, 1)).is_none());
        assert!(AiVideoGenerationSettings::new(1920, 1080, rate(2_000_000, 1)).is_none());
    }

    #[test]
    fn an_asset_names_the_settings_that_moved() {
        let current = AiVideoGenerationSettings::new(1920, 1080, rate(60, 1)).unwrap();
        let metadata = MediaGenerationMetadata::new(
            MediaGenerationKind::Code,
            Some("/tmp/demo.rs".to_owned()),
            1920,
            1080,
            rate(30, 1),
            AiVideoGenerationSettings::new(1920, 1080, rate(30, 1)).unwrap(),
        )
        .unwrap();
        assert!(metadata.is_outdated(current));
        assert_eq!(metadata.differences_from(current), vec!["frame_rate"]);
        assert!(rate_greater_than(rate(60, 1), rate(30, 1)));
        assert!(!rate_greater_than(rate(30, 1), rate(60, 1)));
    }
}
