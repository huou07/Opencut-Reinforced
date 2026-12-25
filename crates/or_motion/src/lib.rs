//! The declarative, non-executable MotionScene source format (ADR 0007).
//!
//! A `.ormotion.json` scene is **data, not a program**. It is versioned, seekable
//! and inspectable; it has no expression language, no script, no environment or
//! filesystem reference, and no provider call. Everything here is a pure parse,
//! validation or summary: nothing in this crate renders, evaluates pixels, spawns a
//! process, or touches a project.
//!
//! ADR 0007 deferred the exact serialized field names and bounds to the phase that
//! implements them. This crate is that implementation, and the decisions it makes
//! are recorded in the ADR: one flat node shape per kind with `deny_unknown_fields`
//! everywhere, exact rational times from `or_core`'s time model, and diagnostics
//! with stable codes and JSON paths.
//!
//! The module set also carries the reusable motion asset format and its local
//! library (ADR 0010). The library module owns a bounded directory store; it never
//! touches a project, renders, or contacts a provider.

mod asset;
mod code;
mod edit;
mod library;
pub mod lottie;
pub mod svg;

pub use asset::*;
pub use edit::*;
pub use library::*;

pub use code::{
    CodeLanguage, CodeSceneError, CodeSceneOptions, CodeTheme, CodeToken, CodeTokenKind,
    MAX_CODE_COLUMNS, MAX_CODE_LINE_BYTES, MAX_CODE_LINES, MAX_CODE_SOURCE_BYTES,
    scene_from_source, tokenize_line,
};

use or_core::RationalTime;
use serde::{Deserialize, Serialize};
use std::fmt;

/// The `format` value every scene carries.
pub const MOTION_SCENE_FORMAT: &str = "opencut-reinforced-motion-scene";
/// The schema version this crate writes.
///
/// Version 2 added the optional text-style keys (family, weight, alignment, line
/// height, tracking) and the optional text box. They are additive: a version 1
/// document parses unchanged and renders exactly as it did, which is why the
/// upgrade needs no migration step.
///
/// Version 6 added PER-KEYFRAME easing: a keyframe may carry its own `easing` or
/// `easing_curve`, which governs the segment that STARTS at it, falling back to
/// the animation's own easing when absent. A Lottie keyframe stores its curve on
/// the segment rather than on the track, so without this an imported animation
/// would have to flatten every segment to one curve. The keys are additive: a
/// version 1-5 document parses unchanged and renders exactly as before.
pub const MOTION_SCENE_SCHEMA_VERSION: u32 = 7;
/// The oldest schema this crate still reads.
pub const MIN_MOTION_SCENE_SCHEMA_VERSION: u32 = 1;
/// The largest scene this accepts. A scene is authored text, not media, so this is
/// generous for a hand-written file and still bounded.
pub const MAX_MOTION_SCENE_BYTES: usize = 4 * 1024 * 1024;
/// The most nodes a scene may hold, counted through nested groups.
pub const MAX_MOTION_NODES: usize = 4096;
/// How deep groups may nest. A bounded depth keeps validation and later evaluation
/// from recursing without limit.
pub const MAX_MOTION_NODE_DEPTH: usize = 16;
/// The most animations a scene may hold.
pub const MAX_MOTION_ANIMATIONS: usize = 4096;
/// The most keyframes one animation may hold.
pub const MAX_MOTION_KEYFRAMES: usize = 4096;
/// The most bytes one text node's string may hold.
pub const MAX_MOTION_TEXT_BYTES: usize = 64 * 1024;
/// The tightest baseline distance a text node may ask for, as a multiple of the
/// type size. Below this, lines collide; above it, a two-line block fills a frame.
pub const MIN_MOTION_LINE_HEIGHT: f64 = 0.5;
pub const MAX_MOTION_LINE_HEIGHT: f64 = 3.0;
/// The tracking range in canvas pixels. Negative tightens a display line, positive
/// opens a label; both are bounded so a scene stays legible.
pub const MIN_MOTION_LETTER_SPACING: f64 = -50.0;
pub const MAX_MOTION_LETTER_SPACING: f64 = 200.0;

/// A rounded corner radius is measured in canvas pixels and may not exceed the
/// shape's own shorter side; a larger value is clamped when it is drawn so a
/// resize cannot turn a rounded card into an invalid scene.
pub const MAX_MOTION_CORNER_RADIUS: f64 = 4_096.0;

/// The most segments one vector path may hold. This is a drawing, not a map: a
/// thousand segments is already a very detailed logo, and the bound is what keeps
/// rasterising it a predictable amount of work.
pub const MAX_MOTION_PATH_SEGMENTS: usize = 4_096;

/// How far from the canvas origin a path coordinate may sit. Generous for a large
/// canvas, tight enough that flattening a curve cannot produce arithmetic that
/// overflows.
pub const MAX_MOTION_PATH_COORDINATE: f64 = 100_000.0;

/// The whole scene document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionScene {
    pub format: String,
    pub schema_version: u32,
    pub scene_id: String,
    pub name: String,
    pub duration: RationalTime,
    pub canvas: MotionCanvas,
    #[serde(default)]
    pub assets: Vec<MotionAsset>,
    #[serde(default)]
    pub nodes: Vec<MotionNode>,
    #[serde(default)]
    pub animations: Vec<MotionAnimation>,
    /// Optional continuous camera move. Absent means the identity camera, so
    /// every project written before camera keys renders exactly as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<MotionCamera>,
}

/// A whole-scene camera move: pan, zoom and rotation applied to every resolved
/// instruction. Keys are interpolated with the same locked easing set as node
/// animations, so preview and materialisation see the same frame.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionCamera {
    #[serde(default)]
    pub keyframes: Vec<MotionCameraKeyframe>,
    #[serde(default)]
    pub easing: MotionEasing,
    /// A custom cubic Bézier easing curve, used instead of `easing` when
    /// present. Same shape and rules as an animation's curve.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub easing_curve: Option<[f64; 4]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionCameraKeyframe {
    pub at: RationalTime,
    #[serde(default)]
    pub pan_x: f64,
    #[serde(default)]
    pub pan_y: f64,
    #[serde(default = "default_camera_zoom")]
    pub zoom: f64,
    #[serde(default)]
    pub rotation_degrees: f64,
}

const fn default_camera_zoom() -> f64 {
    1.0
}

/// The fixed drawing surface. Pixels, so a scene renders identically everywhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionCanvas {
    pub width: u32,
    pub height: u32,
}

/// The most frames a sequence asset may name.
///
/// Thirty seconds at 20 fps, sixty at 10, two minutes at 5 — the bound is on the COUNT,
/// and the rate decides how long that is. A longer sequence is not refused because wanting
/// one is unreasonable; it is refused because a scene file naming thousands of pictures is
/// a scene nothing opens quickly on a machine where they are stills.
///
/// The count and the DECODED bound are two ends of one budget and neither alone is enough:
/// 600 frames of 1280x720 passes this and fails [`MAX_MOTION_SEQUENCE_PIXELS`], and 90
/// frames of 4096x4096 passes the pixel bound and would have been refused here at 600. A
/// sequence must satisfy both, and the pair is why a 720p animation has ~190 frames of
/// room while a thumbnail strip could name far more.
pub const MAX_MOTION_SEQUENCE_FRAMES: u32 = 600;

/// A FOLDER of numbered pictures, sampled by scene time.
///
/// This is how an animation reaches a scene. A scene is a document of typed nodes that
/// rasterises on the CPU, and the product refuses a second renderer (ADR 0020, 0025), so
/// what a scene can hold from such a tool is the frames it produced — not a player.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionAssetFrames {
    /// How many frames the folder holds. The first frame is `0`.
    pub count: u32,
    pub frame_rate_numerator: u32,
    pub frame_rate_denominator: u32,
    /// One `printf`-style conversion of the width a person's own exporter used, for
    /// example `frame-%04d.png`. Exactly one `%0Nd` is permitted: anything richer is a
    /// pattern language nobody needs to learn to render a folder, and a second
    /// conversion would make "the frame at time t" ambiguous.
    pub pattern: String,
}

impl MotionAssetFrames {
    /// Whether `pattern` names exactly one zero-padded integer.
    pub fn pattern_is_one_conversion(pattern: &str) -> bool {
        let mut seen = 0_usize;
        let mut rest = pattern;
        while let Some(at) = rest.find('%') {
            let after = &rest[at + 1..];
            // A `%%` is a literal percent sign, not a conversion.
            if let Some(stripped) = after.strip_prefix('%') {
                rest = stripped;
                continue;
            }
            let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
            if digits.is_empty() || !after[digits.len()..].starts_with('d') {
                return false;
            }
            seen += 1;
            if seen > 1 {
                return false;
            }
            rest = &after[digits.len() + 1..];
        }
        seen == 1
    }

    /// The file name for `index`, clamped into the sequence.
    pub fn file_name(&self, index: u32) -> String {
        // Clamped on purpose: a scene time past the end draws the LAST frame, and this is
        // the function the reader uses to name the file for that time. A caller naming a
        // file that must EXIST — the import, staging `first_index + index` — needs
        // `exact_file_name`, because clamping there reads the last frame repeatedly and
        // reports a file the person can see as missing.
        let index = index.min(self.count.saturating_sub(1));
        self.exact_file_name(index)
    }

    /// The name of the frame at exactly this index, with no clamping.
    ///
    /// For a caller naming a file it expects to exist. `count` is not consulted: a folder
    /// numbered from five with three frames asks for 5, 6 and 7, and none of those is
    /// `count - 1`.
    pub fn exact_file_name(&self, index: u32) -> String {
        let Some(at) = self.pattern.find('%') else {
            return self.pattern.clone();
        };
        let after = &self.pattern[at + 1..];
        let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() {
            return self.pattern.clone();
        }
        let width: usize = digits.parse().unwrap_or(0);
        let mut name = String::with_capacity(self.pattern.len() + width);
        name.push_str(&self.pattern[..at]);
        name.push_str(&format!("{index:0width$}"));
        name.push_str(&after[digits.len() + 1..]);
        name
    }

    /// Which frame a scene time selects, clamped to the last frame.
    pub fn index_at(&self, time: RationalTime) -> u32 {
        if self.count == 0 || self.frame_rate_numerator == 0 || self.frame_rate_denominator == 0 {
            return 0;
        }
        // Seconds as a rational, then frames: this keeps the arithmetic in integers so
        // two runs of the same scene pick the same frame.
        //
        // (num/den) seconds × (rate_num/rate_den) frames per second = num·rate_num /
        // (den·rate_den) frames. The two products are kept apart because a rate whose
        // numerator and denominator are swapped is the same kind of mistake as a time
        // base read upside down, and it reads as one when the terms are named.
        let frames_numerator = i128::from(time.numerator()) * i128::from(self.frame_rate_numerator);
        let frames_denominator =
            i128::from(time.denominator()) * i128::from(self.frame_rate_denominator);
        if frames_denominator == 0 {
            return 0;
        }
        let index = frames_numerator / frames_denominator;
        if index <= 0 {
            0
        } else if index >= i128::from(self.count) {
            self.count - 1
        } else {
            index as u32
        }
    }
}

/// A scene-local asset reference. It is an identity, never a URL: rendering must
/// not require the network, and a missing asset is a diagnostic rather than a
/// fetch.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionAsset {
    pub asset_id: String,
    /// The content digest the scene was authored against, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// A scene-local or project-relative path. Absolute URLs are refused by
    /// validation, because they would make rendering depend on a network. When
    /// `frames` is present this names the FOLDER the frames live in.
    pub path: String,
    /// Present when this asset is a numbered SEQUENCE rather than one still. A scene
    /// holds what a tool produced, not the tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frames: Option<MotionAssetFrames>,
}

/// A point in canvas pixels.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionPoint {
    pub x: f64,
    pub y: f64,
}

/// A size in canvas pixels.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionSize {
    pub width: f64,
    pub height: f64,
}

/// A typed colour. Not a CSS string: there is no expression language here, and a
/// typed value is what a renderer can rely on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionColor {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    #[serde(default = "opaque_alpha")]
    pub alpha: u8,
}

fn opaque_alpha() -> u8 {
    255
}

/// The node kinds V1 supports. `Polyline` from ADR 0007 is renderer-gated and is
/// deliberately absent rather than accepted and ignored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotionNodeKind {
    Group,
    Text,
    Rectangle,
    Ellipse,
    Arrow,
    Image,
    /// A free-form vector path: straight lines and quadratic or cubic curves, drawn
    /// from typed numbers rather than a path string. It exists so an imported SVG
    /// stays a drawing a person can edit instead of a bitmap.
    Path,
}

/// The bundled families a text node may name. A locked set: the renderer ships
/// these two faces, and a scene cannot ask for a font the product does not carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotionFontFamily {
    Inter,
    BeVietnamPro,
}

/// The weights the bundled families carry. Absent means regular.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotionTextWeight {
    #[default]
    Regular,
    Medium,
    Semibold,
    Bold,
}

/// Horizontal alignment of a text node inside its box. Absent means start, the
/// historical behaviour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotionTextAlignment {
    #[default]
    Start,
    Center,
    End,
}

/// One highlighted run of a text node's string, by byte offset. Spans are typed
/// values, never markup: there is no inline syntax to parse and nothing to execute.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionTextSpan {
    /// Inclusive byte offset into the node's text.
    pub start: usize,
    /// Exclusive byte offset into the node's text.
    pub end: usize,
    pub color: MotionColor,
}

/// One node. The shape is flat and strict: `deny_unknown_fields` refuses anything
/// this version does not know, and validation states which fields each kind
/// requires, so a scene cannot smuggle behaviour in through an unused field.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionNode {
    pub node_id: String,
    pub kind: MotionNodeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub children: Option<Vec<MotionNode>>,
    /// Text content. It is literal: it is never parsed as a template, an
    /// expression or a format string.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<MotionPoint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<MotionSize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<MotionPoint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<MotionColor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<MotionColor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<f64>,
    /// A text node's type size in canvas pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f64>,
    /// An image node's asset identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_id: Option<String>,
    /// 0..=1. Absent means fully opaque.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f64>,
    /// Degrees, counter-clockwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation_degrees: Option<f64>,
    /// Highlighted runs of `text`, ordered and non-overlapping. Absent means the
    /// node's `fill` colours the whole string.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spans: Option<Vec<MotionTextSpan>>,
    /// The bundled family a text node draws with. Absent keeps the automatic rule:
    /// Vietnamese text takes the display face, plain Latin the neutral one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<MotionFontFamily>,
    /// The weight a text node draws with. Absent means regular.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_weight: Option<MotionTextWeight>,
    /// Where a text node sits inside its box. Absent means start-aligned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_align: Option<MotionTextAlignment>,
    /// Baseline distance as a multiple of the type size. Absent means 1.32, the
    /// line height every version 1 scene rendered with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_height: Option<f64>,
    /// Tracking in canvas pixels, added to every glyph advance. Absent means zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letter_spacing: Option<f64>,
    /// Corner radius of a rectangle in canvas pixels. Absent means a square corner;
    /// a value above half the shorter side is clamped when drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner_radius: Option<f64>,
    /// A two-stop fill that replaces `fill` on a shape. Absent means a flat fill.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient: Option<MotionGradient>,
    /// The geometry of a path node. Absent on every other kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<MotionPath>,
}

/// One typed drawing segment of a vector path, in canvas pixels.
///
/// Typed rather than an SVG `d` string on purpose: a string would need a parser at
/// render time, and a value an editor can change is what makes an imported drawing
/// editable rather than a picture of one.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum MotionPathSegment {
    /// Starts a new contour.
    MoveTo {
        x: f64,
        y: f64,
    },
    LineTo {
        x: f64,
        y: f64,
    },
    /// A quadratic curve: one control point, then the end point.
    QuadTo {
        cx: f64,
        cy: f64,
        x: f64,
        y: f64,
    },
    /// A cubic curve: two control points, then the end point.
    CubicTo {
        c1x: f64,
        c1y: f64,
        c2x: f64,
        c2y: f64,
        x: f64,
        y: f64,
    },
    /// Closes the current contour back to its first point.
    Close,
}

impl MotionPathSegment {
    /// Every coordinate this segment carries, in x/y pairs.
    pub fn coordinates(&self) -> Vec<(f64, f64)> {
        match *self {
            Self::MoveTo { x, y } | Self::LineTo { x, y } => vec![(x, y)],
            Self::QuadTo { cx, cy, x, y } => vec![(cx, cy), (x, y)],
            Self::CubicTo {
                c1x,
                c1y,
                c2x,
                c2y,
                x,
                y,
            } => vec![(c1x, c1y), (c2x, c2y), (x, y)],
            Self::Close => Vec::new(),
        }
    }
}

/// Whether a filled path's overlaps count once or cancel out.
///
/// `nonzero` is SVG's default and what most artwork means; `even_odd` is what a
/// ring or a letter with a hole draws with. Kept explicit because the difference is
/// visible: a ring drawn either way is a disc drawn the other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotionFillRule {
    #[default]
    NonZero,
    EvenOdd,
}

/// A vector path a node draws.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionPath {
    /// Segments in document order. The first one that draws must be a `move_to`.
    pub segments: Vec<MotionPathSegment>,
    #[serde(default)]
    pub fill_rule: MotionFillRule,
}

impl MotionPath {
    /// The box the geometry occupies, or `None` when the path draws nothing.
    ///
    /// Control points are included. A control point is not on the curve, so this box
    /// can be larger than the ink; it is never smaller, which is the property a
    /// selection outline and a culling test both need.
    pub fn bounds(&self) -> Option<(f64, f64, f64, f64)> {
        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        let mut any = false;
        for segment in &self.segments {
            for (x, y) in segment.coordinates() {
                any = true;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
        any.then_some((min_x, min_y, max_x, max_y))
    }
}

/// A two-stop linear gradient across a shape's own box.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionGradient {
    /// The colour at the gradient's start edge.
    pub from: MotionColor,
    /// The colour at the gradient's end edge.
    pub to: MotionColor,
    /// Direction in degrees, counter-clockwise from the +x axis, like rotation.
    pub angle_degrees: f64,
}

/// The animatable properties V1 supports. A locked set: there is no expression
/// language and no arbitrary property path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotionProperty {
    TranslationX,
    TranslationY,
    Scale,
    Rotation,
    Opacity,
    Width,
    Height,
}

/// The easing set.
///
/// The four symmetric curves are the original locked set from ADR 0007. The two
/// overshoot curves were added afterwards because a clip keyframe could already
/// ask for them (`ProjectKeyframeEasing.easeOutBack`/`easeOutBounce`) while a
/// composition could not, so the same motion expressed in a MotionScene and on
/// a clip animated differently. Both are closed-form, so the evaluator stays
/// stateless and deterministic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotionEasing {
    #[default]
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
    EaseOutBack,
    EaseOutBounce,
    /// A step: the segment holds its start value until the exact end, then jumps.
    /// This is what a Lottie `h: 1` keyframe means, and it is a value rather than
    /// an approximation because a fast curve would still draw motion nobody asked
    /// for.
    Hold,
}

/// One keyframe: an exact time and a value.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionKeyframe {
    pub at: RationalTime,
    pub value: f64,
    /// The easing of the segment that starts at THIS keyframe. Absent means the
    /// animation's own `easing`/`easing_curve` governs, which is why a version 5
    /// document keeps its exact behaviour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub easing: Option<MotionEasing>,
    /// A per-segment cubic Bézier curve, with the same rules as the animation's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub easing_curve: Option<[f64; 4]>,
}

/// One animated property of one node.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionAnimation {
    pub node_id: String,
    pub property: MotionProperty,
    pub keyframes: Vec<MotionKeyframe>,
    #[serde(default)]
    pub easing: MotionEasing,
    /// A custom cubic Bézier easing curve `[p1x, p1y, p2x, p2y]`, used instead
    /// of `easing` when present. The x components must stay in `0..=1` so the
    /// curve remains a function of time; the y components are free, which is
    /// what makes an overshoot possible.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub easing_curve: Option<[f64; 4]>,
}

/// Why a scene could not be read at all.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MotionSceneError {
    /// The file is larger than [`MAX_MOTION_SCENE_BYTES`].
    TooLarge,
    /// The bytes are not a JSON object this version understands.
    InvalidJson,
    /// The `format` value is not [`MOTION_SCENE_FORMAT`].
    UnsupportedFormat,
    /// The `schema_version` is not [`MOTION_SCENE_SCHEMA_VERSION`]. A future
    /// version is refused rather than guessed at, exactly as the project format
    /// refuses one.
    UnsupportedSchemaVersion,
}

impl MotionSceneError {
    /// The stable wire spelling.
    pub fn code(self) -> &'static str {
        match self {
            Self::TooLarge => "MOTION_SCENE_TOO_LARGE",
            Self::InvalidJson => "MOTION_INVALID_JSON",
            Self::UnsupportedFormat => "MOTION_UNSUPPORTED_FORMAT",
            Self::UnsupportedSchemaVersion => "MOTION_UNSUPPORTED_SCHEMA_VERSION",
        }
    }
}

impl fmt::Display for MotionSceneError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::TooLarge => "the scene is larger than this version accepts",
            Self::InvalidJson => "the scene is not a JSON object this version understands",
            Self::UnsupportedFormat => "the scene's format field is not a MotionScene format",
            Self::UnsupportedSchemaVersion => {
                "the scene's schema_version is not one this version reads"
            }
        };
        formatter.write_str(message)
    }
}

/// One machine-actionable problem, with a stable code and the JSON path it is at.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MotionDiagnostic {
    pub code: String,
    pub path: String,
    pub message: String,
}

impl MotionDiagnostic {
    pub(crate) fn new(code: &str, path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.to_owned(),
            path: path.into(),
            message: message.into(),
        }
    }
}

/// The validator's answer, in the shape ADR 0007 documents.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MotionValidation {
    pub ok: bool,
    pub errors: Vec<MotionDiagnostic>,
}

/// What a scene contains, for a client that wants a summary without rendering.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MotionSceneInspection {
    pub scene_id: String,
    pub name: String,
    pub schema_version: u32,
    pub duration_milliseconds: i64,
    pub canvas_width: u32,
    pub canvas_height: u32,
    pub node_count: usize,
    pub asset_count: usize,
    pub animation_count: usize,
    pub keyframe_count: usize,
    /// The node kinds present, in first-appearance order.
    pub node_kinds: Vec<String>,
    pub validation: MotionValidation,
}

/// The files a linked composition's source reads besides itself.
///
/// A scene names image assets, and the renderer reads each one from the scene's own
/// folder, so editing an image changes the picture without changing one byte of the
/// scene. A code artefact is executed as text and reads nothing, so its own file is
/// the only thing to watch — reporting its absent list as "nothing to watch" would
/// be true by accident rather than by design.
///
/// A scene that does not parse names nothing rather than failing: the caller's job
/// is to write the link, and a scene the renderer would refuse is a failure the
/// render path already reports with the format's own code. Refusing here would make
/// `record` the place a broken scene is discovered, which is not where the person
/// was looking.
///
/// It lives here, beside the parser, because both writers of a link need it — the
/// CLI's `composition record` and the app's render path — and the two copies that
/// grew instead had to be kept in step by hand (evidence §116).
pub fn source_dependency_roots(
    source: &std::path::Path,
    kind: or_core::CompositionSourceKind,
    bytes: &[u8],
) -> Vec<String> {
    match kind {
        or_core::CompositionSourceKind::Scene => match parse_motion_scene(bytes) {
            Ok(scene) => scene
                .assets
                .iter()
                .map(|asset| asset.path.clone())
                .collect(),
            Err(_) => Vec::new(),
        },
        or_core::CompositionSourceKind::Code => source
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .into_iter()
            .collect(),
    }
}

/// Parses a scene, refusing an unreadable size, malformed JSON, an unknown format
/// and a future schema version before anything looks at the contents.
pub fn parse_motion_scene(bytes: &[u8]) -> Result<MotionScene, MotionSceneError> {
    if bytes.len() > MAX_MOTION_SCENE_BYTES {
        return Err(MotionSceneError::TooLarge);
    }
    let scene: MotionScene =
        serde_json::from_slice(bytes).map_err(|_| MotionSceneError::InvalidJson)?;
    if scene.format != MOTION_SCENE_FORMAT {
        return Err(MotionSceneError::UnsupportedFormat);
    }
    // Version 2 only adds optional node fields, so a version 1 scene means the same
    // thing here as it did there; a future version would not.
    if !(MIN_MOTION_SCENE_SCHEMA_VERSION..=MOTION_SCENE_SCHEMA_VERSION)
        .contains(&scene.schema_version)
    {
        return Err(MotionSceneError::UnsupportedSchemaVersion);
    }
    Ok(scene)
}

/// Validates a parsed scene, returning every problem it finds rather than the
/// first: a client fixing a scene wants the whole list.
pub fn validate_scene(scene: &MotionScene) -> MotionValidation {
    let mut errors = Vec::new();

    if scene.format != MOTION_SCENE_FORMAT {
        errors.push(MotionDiagnostic::new(
            "MOTION_UNSUPPORTED_FORMAT",
            "/format",
            format!("format must be {MOTION_SCENE_FORMAT}"),
        ));
    }
    if !(MIN_MOTION_SCENE_SCHEMA_VERSION..=MOTION_SCENE_SCHEMA_VERSION)
        .contains(&scene.schema_version)
    {
        errors.push(MotionDiagnostic::new(
            "MOTION_UNSUPPORTED_SCHEMA_VERSION",
            "/schema_version",
            format!(
                "schema_version must be between {MIN_MOTION_SCENE_SCHEMA_VERSION} and {MOTION_SCENE_SCHEMA_VERSION}"
            ),
        ));
    }
    if !is_uuid_v4(&scene.scene_id) {
        errors.push(MotionDiagnostic::new(
            "MOTION_INVALID_SCENE_ID",
            "/scene_id",
            "scene_id must be a UUIDv4",
        ));
    }
    if scene.name.trim().is_empty() {
        errors.push(MotionDiagnostic::new(
            "MOTION_INVALID_NAME",
            "/name",
            "name must not be empty",
        ));
    }
    if scene.duration.is_negative() || scene.duration.is_zero() {
        errors.push(MotionDiagnostic::new(
            "MOTION_INVALID_DURATION",
            "/duration",
            "duration must be greater than zero",
        ));
    }
    if scene.canvas.width == 0 || scene.canvas.height == 0 {
        errors.push(MotionDiagnostic::new(
            "MOTION_INVALID_CANVAS",
            "/canvas",
            "canvas width and height must be greater than zero",
        ));
    }

    validate_camera(scene, &mut errors);

    let mut asset_ids = Vec::with_capacity(scene.assets.len());
    for (index, asset) in scene.assets.iter().enumerate() {
        let path = format!("/assets/{index}");
        if asset.asset_id.trim().is_empty() {
            errors.push(MotionDiagnostic::new(
                "MOTION_INVALID_ASSET_ID",
                format!("{path}/asset_id"),
                "asset_id must not be empty",
            ));
        } else if asset_ids.contains(&asset.asset_id) {
            errors.push(MotionDiagnostic::new(
                "MOTION_DUPLICATE_ASSET_ID",
                format!("{path}/asset_id"),
                "asset_id must be unique",
            ));
        } else {
            asset_ids.push(asset.asset_id.clone());
        }
        if asset.path.trim().is_empty() {
            errors.push(MotionDiagnostic::new(
                "MOTION_INVALID_ASSET_PATH",
                format!("{path}/path"),
                "path must not be empty",
            ));
        } else if is_remote_reference(&asset.path) {
            // Rendering must never require the network; a remote reference is
            // refused rather than fetched.
            errors.push(MotionDiagnostic::new(
                "MOTION_REMOTE_ASSET_REFUSED",
                format!("{path}/path"),
                "assets must be scene-local or project-relative, never a remote URL",
            ));
        }
        if let Some(frames) = &asset.frames {
            let frames_path = format!("{path}/frames");
            if frames.count == 0 {
                errors.push(MotionDiagnostic::new(
                    "MOTION_INVALID_SEQUENCE_COUNT",
                    format!("{frames_path}/count"),
                    "a sequence needs at least one frame",
                ));
            } else if frames.count > MAX_MOTION_SEQUENCE_FRAMES {
                errors.push(MotionDiagnostic::new(
                    "MOTION_SEQUENCE_TOO_LONG",
                    format!("{frames_path}/count"),
                    format!("a sequence may hold at most {MAX_MOTION_SEQUENCE_FRAMES} frames"),
                ));
            }
            if frames.frame_rate_numerator == 0 || frames.frame_rate_denominator == 0 {
                errors.push(MotionDiagnostic::new(
                    "MOTION_INVALID_SEQUENCE_RATE",
                    format!("{frames_path}/frame_rate_numerator"),
                    "a sequence needs a frame rate greater than zero",
                ));
            }
            if !MotionAssetFrames::pattern_is_one_conversion(&frames.pattern) {
                errors.push(MotionDiagnostic::new(
                    "MOTION_INVALID_SEQUENCE_PATTERN",
                    format!("{frames_path}/pattern"),
                    "a sequence pattern needs exactly one %0Nd conversion, such as frame-%04d.png",
                ));
            }
        }
    }

    let mut node_ids: Vec<String> = Vec::new();
    let mut node_count = 0;
    walk_nodes(
        &scene.nodes,
        "/nodes",
        0,
        &asset_ids,
        &mut node_ids,
        &mut node_count,
        &mut errors,
    );
    if node_count > MAX_MOTION_NODES {
        errors.push(MotionDiagnostic::new(
            "MOTION_TOO_MANY_NODES",
            "/nodes",
            format!("a scene may hold at most {MAX_MOTION_NODES} nodes"),
        ));
    }
    if scene.animations.len() > MAX_MOTION_ANIMATIONS {
        errors.push(MotionDiagnostic::new(
            "MOTION_TOO_MANY_ANIMATIONS",
            "/animations",
            format!("a scene may hold at most {MAX_MOTION_ANIMATIONS} animations"),
        ));
    }

    let mut animated: Vec<(String, MotionProperty)> = Vec::new();
    for (index, animation) in scene.animations.iter().enumerate() {
        let path = format!("/animations/{index}");
        if !node_ids.contains(&animation.node_id) {
            errors.push(MotionDiagnostic::new(
                "MOTION_ANIMATION_UNKNOWN_NODE",
                format!("{path}/node_id"),
                "node_id must name a node in this scene",
            ));
        }
        if animated.iter().any(|(node_id, property)| {
            node_id == &animation.node_id && *property == animation.property
        }) {
            errors.push(MotionDiagnostic::new(
                "MOTION_ANIMATION_DUPLICATE_PROPERTY",
                format!("{path}/property"),
                "one node may animate a property once",
            ));
        } else {
            animated.push((animation.node_id.clone(), animation.property));
        }
        if animation
            .easing_curve
            .is_some_and(|curve| !easing_curve_is_valid(curve))
        {
            errors.push(MotionDiagnostic::new(
                "MOTION_INVALID_EASING_CURVE",
                format!("{path}/easing_curve"),
                EASING_CURVE_RULE,
            ));
        }
        if animation.keyframes.is_empty() {
            errors.push(MotionDiagnostic::new(
                "MOTION_ANIMATION_EMPTY",
                format!("{path}/keyframes"),
                "an animation needs at least one keyframe",
            ));
        }
        if animation.keyframes.len() > MAX_MOTION_KEYFRAMES {
            errors.push(MotionDiagnostic::new(
                "MOTION_TOO_MANY_KEYFRAMES",
                format!("{path}/keyframes"),
                format!("an animation may hold at most {MAX_MOTION_KEYFRAMES} keyframes"),
            ));
        }
        let mut previous: Option<RationalTime> = None;
        for (keyframe_index, keyframe) in animation.keyframes.iter().enumerate() {
            let keyframe_path = format!("{path}/keyframes/{keyframe_index}");
            if keyframe.at.is_negative() {
                errors.push(MotionDiagnostic::new(
                    "MOTION_KEYFRAME_OUT_OF_RANGE",
                    format!("{keyframe_path}/at"),
                    "a keyframe time must not be negative",
                ));
            } else if keyframe.at > scene.duration {
                errors.push(MotionDiagnostic::new(
                    "MOTION_KEYFRAME_OUT_OF_RANGE",
                    format!("{keyframe_path}/at"),
                    "a keyframe time must not be past the scene's duration",
                ));
            }
            if let Some(previous) = previous
                && keyframe.at < previous
            {
                errors.push(MotionDiagnostic::new(
                    "MOTION_KEYFRAMES_UNSORTED",
                    format!("{keyframe_path}/at"),
                    "keyframes must be in ascending time order",
                ));
            }
            previous = Some(keyframe.at);
            // A keyframe's own curve governs the segment starting at it, so it is
            // held to the same rule as the animation's: it must stay a function of
            // time, or two hosts stepping the same frame would disagree.
            if keyframe
                .easing_curve
                .is_some_and(|curve| !easing_curve_is_valid(curve))
            {
                errors.push(MotionDiagnostic::new(
                    "MOTION_INVALID_EASING_CURVE",
                    format!("{keyframe_path}/easing_curve"),
                    EASING_CURVE_RULE,
                ));
            }
            if animation.property == MotionProperty::Opacity
                && !(0.0..=1.0).contains(&keyframe.value)
            {
                errors.push(MotionDiagnostic::new(
                    "MOTION_INVALID_OPACITY",
                    format!("{keyframe_path}/value"),
                    "an opacity keyframe must be between 0 and 1",
                ));
            }
        }
    }

    MotionValidation {
        ok: errors.is_empty(),
        errors,
    }
}

/// Summarises a scene and validates it in the same pass, so an inspection can
/// never report a scene as usable when validation refuses it.
pub fn inspect_motion_scene(scene: &MotionScene) -> MotionSceneInspection {
    let mut node_count = 0;
    let mut node_kinds: Vec<String> = Vec::new();
    // Depth-first, document order: a group's children are seen where the document
    // puts them, before the next sibling of the group. An explicit stack rather than
    // recursion, because a parsed scene can nest deeper than validation allows and
    // inspection must not overflow the stack while reporting that.
    let mut pending: Vec<&MotionNode> = scene.nodes.iter().rev().collect();
    while let Some(node) = pending.pop() {
        node_count += 1;
        let name = node_kind_name(node.kind).to_owned();
        if !node_kinds.contains(&name) {
            node_kinds.push(name);
        }
        if let Some(children) = &node.children {
            pending.extend(children.iter().rev());
        }
    }
    let keyframe_count = scene
        .animations
        .iter()
        .map(|animation| animation.keyframes.len())
        .sum();
    MotionSceneInspection {
        scene_id: scene.scene_id.clone(),
        name: scene.name.clone(),
        schema_version: scene.schema_version,
        duration_milliseconds: duration_milliseconds(scene.duration),
        canvas_width: scene.canvas.width,
        canvas_height: scene.canvas.height,
        node_count,
        asset_count: scene.assets.len(),
        animation_count: scene.animations.len(),
        keyframe_count,
        node_kinds,
        validation: validate_scene(scene),
    }
}

/// A scene's duration in whole milliseconds, truncated toward zero.
pub fn duration_milliseconds(duration: RationalTime) -> i64 {
    let numerator = duration.numerator() as i128 * 1000;
    let denominator = duration.denominator() as i128;
    (numerator / denominator) as i64
}

/// The name a motion node's kind is written as, everywhere it is written.
///
/// A scene file stores it, the CLI prints it and the app draws it (through
/// `crates/or_app_bridge/src/api/motion_library.rs`), so this string is a
/// contract rather than a description. It was defined twice — here and in the
/// bridge — with the same seven arms; a kind added to one copy would have been a
/// node the bridge named `unknown` while the scene file named it properly.
pub fn node_kind_name(kind: MotionNodeKind) -> &'static str {
    match kind {
        MotionNodeKind::Group => "group",
        MotionNodeKind::Text => "text",
        MotionNodeKind::Rectangle => "rectangle",
        MotionNodeKind::Ellipse => "ellipse",
        MotionNodeKind::Arrow => "arrow",
        MotionNodeKind::Image => "image",
        MotionNodeKind::Path => "path",
    }
}

#[allow(clippy::too_many_arguments)]
fn walk_nodes(
    nodes: &[MotionNode],
    path: &str,
    depth: usize,
    asset_ids: &[String],
    node_ids: &mut Vec<String>,
    node_count: &mut usize,
    errors: &mut Vec<MotionDiagnostic>,
) {
    if depth >= MAX_MOTION_NODE_DEPTH {
        errors.push(MotionDiagnostic::new(
            "MOTION_DEPTH_EXCEEDED",
            path,
            format!("groups may nest at most {MAX_MOTION_NODE_DEPTH} deep"),
        ));
        return;
    }
    for (index, node) in nodes.iter().enumerate() {
        let node_path = format!("{path}/{index}");
        *node_count += 1;
        if node.node_id.trim().is_empty() {
            errors.push(MotionDiagnostic::new(
                "MOTION_INVALID_NODE_ID",
                format!("{node_path}/node_id"),
                "node_id must not be empty",
            ));
        } else if node_ids.contains(&node.node_id) {
            errors.push(MotionDiagnostic::new(
                "MOTION_DUPLICATE_NODE_ID",
                format!("{node_path}/node_id"),
                "node_id must be unique across the whole scene, including nested groups",
            ));
        } else {
            node_ids.push(node.node_id.clone());
        }

        match node.kind {
            MotionNodeKind::Group => {
                if node.children.is_none() {
                    errors.push(MotionDiagnostic::new(
                        "MOTION_MISSING_CHILDREN",
                        format!("{node_path}/children"),
                        "a group node needs children",
                    ));
                }
            }
            MotionNodeKind::Text => {
                match &node.text {
                    None => errors.push(MotionDiagnostic::new(
                        "MOTION_MISSING_TEXT",
                        format!("{node_path}/text"),
                        "a text node needs text",
                    )),
                    Some(text) if text.len() > MAX_MOTION_TEXT_BYTES => {
                        errors.push(MotionDiagnostic::new(
                            "MOTION_TEXT_TOO_LARGE",
                            format!("{node_path}/text"),
                            format!("text may hold at most {MAX_MOTION_TEXT_BYTES} bytes"),
                        ));
                    }
                    Some(_) => {}
                }
                if let Some(spans) = &node.spans {
                    if node.text.is_none() {
                        errors.push(MotionDiagnostic::new(
                            "MOTION_SPANS_ON_NON_TEXT",
                            format!("{node_path}/spans"),
                            "only a text node can carry highlighted spans",
                        ));
                    }
                    let text_len = node.text.as_ref().map(String::len).unwrap_or(0);
                    let mut previous_end = 0;
                    for (span_index, span) in spans.iter().enumerate() {
                        let span_path = format!("{node_path}/spans/{span_index}");
                        if span.start >= span.end || span.end > text_len {
                            errors.push(MotionDiagnostic::new(
                                "MOTION_INVALID_SPAN_RANGE",
                                format!("{span_path}/end"),
                                "a span must cover at least one byte and stay inside the text",
                            ));
                        }
                        if span.start < previous_end {
                            errors.push(MotionDiagnostic::new(
                                "MOTION_SPANS_UNSORTED",
                                format!("{span_path}/start"),
                                "spans must be ordered and must not overlap",
                            ));
                        }
                        previous_end = previous_end.max(span.end);
                    }
                } else if node.text.is_none() && node.kind == MotionNodeKind::Text {
                    // No spans is fine; a text node without text is already refused
                    // above.
                }
                if node.font_size.is_some_and(|size| size <= 0.0) {
                    errors.push(MotionDiagnostic::new(
                        "MOTION_INVALID_FONT_SIZE",
                        format!("{node_path}/font_size"),
                        "font_size must be greater than zero",
                    ));
                }
                if let Some(line_height) = node.line_height
                    && !(MIN_MOTION_LINE_HEIGHT..=MAX_MOTION_LINE_HEIGHT).contains(&line_height)
                {
                    errors.push(MotionDiagnostic::new(
                        "MOTION_INVALID_LINE_HEIGHT",
                        format!("{node_path}/line_height"),
                        format!(
                            "line_height must be between {MIN_MOTION_LINE_HEIGHT} and                              {MAX_MOTION_LINE_HEIGHT}"
                        ),
                    ));
                }
                if let Some(spacing) = node.letter_spacing
                    && !(MIN_MOTION_LETTER_SPACING..=MAX_MOTION_LETTER_SPACING).contains(&spacing)
                {
                    errors.push(MotionDiagnostic::new(
                        "MOTION_INVALID_LETTER_SPACING",
                        format!("{node_path}/letter_spacing"),
                        format!(
                            "letter_spacing must be between {MIN_MOTION_LETTER_SPACING} and                              {MAX_MOTION_LETTER_SPACING} canvas pixels"
                        ),
                    ));
                }
            }
            MotionNodeKind::Rectangle | MotionNodeKind::Ellipse => {
                if let Some(radius) = node.corner_radius
                    && (!radius.is_finite() || !(0.0..=MAX_MOTION_CORNER_RADIUS).contains(&radius))
                {
                    errors.push(MotionDiagnostic::new(
                        "MOTION_INVALID_CORNER_RADIUS",
                        format!("{node_path}/corner_radius"),
                        format!(
                            "corner_radius must be between 0 and {MAX_MOTION_CORNER_RADIUS} canvas pixels"
                        ),
                    ));
                }
                if let Some(gradient) = node.gradient
                    && !gradient.angle_degrees.is_finite()
                {
                    errors.push(MotionDiagnostic::new(
                        "MOTION_INVALID_GRADIENT",
                        format!("{node_path}/gradient/angle_degrees"),
                        "gradient angle must be a finite number of degrees",
                    ));
                }
                if let Some(size) = node.size
                    && (size.width <= 0.0 || size.height <= 0.0)
                {
                    errors.push(MotionDiagnostic::new(
                        "MOTION_INVALID_GEOMETRY",
                        format!("{node_path}/size"),
                        "width and height must be greater than zero",
                    ));
                }
                if node.size.is_none() {
                    errors.push(MotionDiagnostic::new(
                        "MOTION_MISSING_SIZE",
                        format!("{node_path}/size"),
                        "a rectangle or ellipse node needs a size",
                    ));
                }
            }
            MotionNodeKind::Arrow => {
                if node.position.is_none() || node.end.is_none() {
                    errors.push(MotionDiagnostic::new(
                        "MOTION_MISSING_ENDPOINTS",
                        format!("{node_path}/end"),
                        "an arrow node needs a position and an end",
                    ));
                }
            }
            MotionNodeKind::Path => {
                let Some(path) = &node.path else {
                    errors.push(MotionDiagnostic::new(
                        "MOTION_MISSING_PATH",
                        format!("{node_path}/path"),
                        "a path node needs segments",
                    ));
                    continue;
                };
                if path.segments.is_empty() {
                    errors.push(MotionDiagnostic::new(
                        "MOTION_MISSING_PATH",
                        format!("{node_path}/path/segments"),
                        "a path node needs at least one segment",
                    ));
                }
                if path.segments.len() > MAX_MOTION_PATH_SEGMENTS {
                    errors.push(MotionDiagnostic::new(
                        "MOTION_PATH_TOO_LARGE",
                        format!("{node_path}/path/segments"),
                        format!("a path may hold at most {MAX_MOTION_PATH_SEGMENTS} segments"),
                    ));
                }
                // A path draws relative to a contour, so the first segment that
                // draws must start one. Without this a scene would have to be drawn
                // from an implicit (0,0), which is a coordinate nobody wrote.
                if path
                    .segments
                    .iter()
                    .find(|segment| !matches!(segment, MotionPathSegment::Close))
                    .is_some_and(|segment| !matches!(segment, MotionPathSegment::MoveTo { .. }))
                {
                    errors.push(MotionDiagnostic::new(
                        "MOTION_PATH_WITHOUT_START",
                        format!("{node_path}/path/segments/0"),
                        "a path must start with a move_to segment",
                    ));
                }
                for (segment_index, segment) in path.segments.iter().enumerate() {
                    for (x, y) in segment.coordinates() {
                        if !x.is_finite()
                            || !y.is_finite()
                            || x.abs() > MAX_MOTION_PATH_COORDINATE
                            || y.abs() > MAX_MOTION_PATH_COORDINATE
                        {
                            errors.push(MotionDiagnostic::new(
                                "MOTION_PATH_COORDINATE_INVALID",
                                format!("{node_path}/path/segments/{segment_index}"),
                                format!(
                                    "path coordinates must be finite and within ±{MAX_MOTION_PATH_COORDINATE}"
                                ),
                            ));
                            break;
                        }
                    }
                }
            }
            MotionNodeKind::Image => match &node.asset_id {
                None => errors.push(MotionDiagnostic::new(
                    "MOTION_MISSING_ASSET",
                    format!("{node_path}/asset_id"),
                    "an image node needs an asset_id",
                )),
                Some(asset_id) if !asset_ids.contains(asset_id) => {
                    errors.push(MotionDiagnostic::new(
                        "MOTION_UNKNOWN_ASSET",
                        format!("{node_path}/asset_id"),
                        "asset_id must name an asset in this scene",
                    ));
                }
                Some(_) => {}
            },
        }

        if node
            .opacity
            .is_some_and(|opacity| !(0.0..=1.0).contains(&opacity))
        {
            errors.push(MotionDiagnostic::new(
                "MOTION_INVALID_OPACITY",
                format!("{node_path}/opacity"),
                "opacity must be between 0 and 1",
            ));
        }
        if node.kind == MotionNodeKind::Path && node.size.is_some() {
            errors.push(MotionDiagnostic::new(
                "MOTION_PATH_WITH_SIZE",
                format!("{node_path}/size"),
                "a path is drawn from its segments, so a size would be ignored; scale it instead",
            ));
        }
        if node.kind != MotionNodeKind::Path && node.path.is_some() {
            errors.push(MotionDiagnostic::new(
                "MOTION_PATH_ON_NON_PATH",
                format!("{node_path}/path"),
                "only a path node carries path geometry",
            ));
        }
        if node.stroke_width.is_some_and(|width| width < 0.0) {
            errors.push(MotionDiagnostic::new(
                "MOTION_INVALID_STROKE",
                format!("{node_path}/stroke_width"),
                "stroke_width must not be negative",
            ));
        }

        if let Some(children) = &node.children {
            walk_nodes(
                children,
                &format!("{node_path}/children"),
                depth + 1,
                asset_ids,
                node_ids,
                node_count,
                errors,
            );
        }
    }
}

pub(crate) fn is_uuid_v4(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (index, byte) in bytes.iter().enumerate() {
        match index {
            8 | 13 | 18 | 23 => {
                if *byte != b'-' {
                    return false;
                }
            }
            _ => {
                if !byte.is_ascii_hexdigit() {
                    return false;
                }
            }
        }
    }
    // Version 4 and the RFC 4122 variant.
    bytes[14] == b'4' && matches!(bytes[19], b'8' | b'9' | b'a' | b'b' | b'A' | b'B')
}

fn is_remote_reference(path: &str) -> bool {
    let lowered = path.trim().to_ascii_lowercase();
    lowered.starts_with("http://")
        || lowered.starts_with("https://")
        || lowered.starts_with("//")
        || lowered.starts_with("ftp://")
}

#[cfg(test)]
mod schema_version_tests {
    //! Version 1 scenes must keep parsing and version 2 styling must reach the
    //! resolved instruction; anything else is a schema break, not an edit.

    fn styled_document(style: serde_json::Value) -> Vec<u8> {
        let mut node = serde_json::json!({
            "node_id": "title",
            "kind": "text",
            "text": "Title",
            "position": {"x": 10, "y": 10},
            "size": {"width": 400, "height": 120},
            "font_size": 48
        });
        for (key, value) in style.as_object().expect("style object") {
            node[key] = value.clone();
        }
        let scene = serde_json::json!({
            "format": "opencut-reinforced-motion-scene",
            "schema_version": 2,
            "scene_id": "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f",
            "name": "Styled",
            "duration": {"numerator": 2, "denominator": 1},
            "canvas": {"width": 1920, "height": 1080},
            "assets": [],
            "nodes": [node],
            "animations": []
        });
        serde_json::to_vec(&scene).unwrap()
    }

    #[test]
    fn a_version_one_scene_still_parses_and_validates() {
        let scene = serde_json::json!({
            "format": "opencut-reinforced-motion-scene",
            "schema_version": 1,
            "scene_id": "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f",
            "name": "Historical",
            "duration": {"numerator": 2, "denominator": 1},
            "canvas": {"width": 1920, "height": 1080},
            "assets": [],
            "nodes": [{
                "node_id": "title",
                "kind": "text",
                "text": "Title",
                "position": {"x": 10, "y": 10},
                "font_size": 48
            }],
            "animations": []
        });
        let bytes = serde_json::to_vec(&scene).unwrap();
        let scene = crate::parse_motion_scene(&bytes).unwrap();
        assert_eq!(scene.schema_version, 1);
        assert!(crate::validate_scene(&scene).errors.is_empty());
        // Unstyled, so the resolver leaves every style to the renderer's fallback.
        let frame = crate::evaluate_scene(&scene, or_core::RationalTime::new(0, 1).unwrap())
            .expect("evaluate");
        let text = frame
            .instructions
            .iter()
            .find(|instruction| instruction.node_id == "title")
            .expect("text instruction");
        assert!(text.font.is_none());
        assert!(text.font_weight.is_none());
        assert!(text.text_align.is_none());
        assert!(text.line_height.is_none());
        assert!(text.letter_spacing.is_none());
    }

    #[test]
    fn version_two_styles_reach_the_resolved_instruction() {
        let bytes = styled_document(serde_json::json!({
            "font": "be_vietnam_pro",
            "font_weight": "semibold",
            "text_align": "end",
            "line_height": 1.5,
            "letter_spacing": -0.5
        }));
        let scene = crate::parse_motion_scene(&bytes).unwrap();
        assert!(crate::validate_scene(&scene).errors.is_empty());
        let frame = crate::evaluate_scene(&scene, or_core::RationalTime::new(0, 1).unwrap())
            .expect("evaluate");
        let text = frame
            .instructions
            .iter()
            .find(|instruction| instruction.node_id == "title")
            .expect("text instruction");
        assert_eq!(text.font, Some(crate::MotionFontFamily::BeVietnamPro));
        assert_eq!(text.font_weight, Some(crate::MotionTextWeight::Semibold));
        assert_eq!(text.text_align, Some(crate::MotionTextAlignment::End));
        assert_eq!(text.line_height, Some(1.5));
        assert_eq!(text.letter_spacing, Some(-0.5));
    }

    #[test]
    fn a_future_schema_version_is_refused_rather_than_guessed() {
        let mut value: serde_json::Value =
            serde_json::from_slice(&styled_document(serde_json::json!({}))).unwrap();
        value["schema_version"] = serde_json::json!(crate::MOTION_SCENE_SCHEMA_VERSION + 1);
        let bytes = serde_json::to_vec(&value).unwrap();
        assert_eq!(
            crate::parse_motion_scene(&bytes).unwrap_err(),
            crate::MotionSceneError::UnsupportedSchemaVersion
        );
    }

    fn shape_document(shape: serde_json::Value) -> Vec<u8> {
        let mut node = serde_json::json!({
            "node_id": "card",
            "kind": "rectangle",
            "position": {"x": 10, "y": 10},
            "size": {"width": 320, "height": 180},
            "fill": {"red": 32, "green": 32, "blue": 36}
        });
        for (key, value) in shape.as_object().expect("shape object") {
            node[key] = value.clone();
        }
        let scene = serde_json::json!({
            "format": "opencut-reinforced-motion-scene",
            "schema_version": 3,
            "scene_id": "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f",
            "name": "Shaped",
            "duration": {"numerator": 2, "denominator": 1},
            "canvas": {"width": 1920, "height": 1080},
            "assets": [],
            "nodes": [node],
            "animations": []
        });
        serde_json::to_vec(&scene).unwrap()
    }

    #[test]
    fn version_three_shape_style_reaches_the_resolved_instruction() {
        let bytes = shape_document(serde_json::json!({
            "corner_radius": 24,
            "gradient": {
                "from": {"red": 62, "green": 199, "blue": 255},
                "to": {"red": 155, "green": 124, "blue": 255},
                "angle_degrees": 90
            }
        }));
        let scene = crate::parse_motion_scene(&bytes).unwrap();
        assert!(crate::validate_scene(&scene).errors.is_empty());
        let frame = crate::evaluate_scene(&scene, or_core::RationalTime::new(0, 1).unwrap())
            .expect("evaluate");
        let card = frame
            .instructions
            .iter()
            .find(|instruction| instruction.node_id == "card")
            .expect("card instruction");
        assert_eq!(card.corner_radius, Some(24.0));
        let gradient = card.gradient.expect("gradient");
        assert_eq!(gradient.from.blue, 255);
        assert_eq!(gradient.to.green, 124);
        assert_eq!(gradient.angle_degrees, 90.0);
    }

    #[test]
    fn an_out_of_range_corner_radius_is_reported_with_a_location() {
        let scene = crate::parse_motion_scene(&shape_document(serde_json::json!({
            "corner_radius": -4
        })))
        .unwrap();
        let validation = crate::validate_scene(&scene);
        assert_eq!(validation.errors.len(), 1, "{:?}", validation.errors);
        assert_eq!(validation.errors[0].code, "MOTION_INVALID_CORNER_RADIUS");
        assert_eq!(validation.errors[0].path, "/nodes/0/corner_radius");
    }

    #[test]
    fn an_unknown_gradient_key_is_refused() {
        let bytes = shape_document(serde_json::json!({
            "gradient": {
                "from": {"red": 0, "green": 0, "blue": 0},
                "to": {"red": 255, "green": 255, "blue": 255},
                "angle_degrees": 45,
                "stops": 3
            }
        }));
        assert_eq!(
            crate::parse_motion_scene(&bytes).unwrap_err(),
            crate::MotionSceneError::InvalidJson
        );
    }

    #[test]
    fn an_unknown_style_key_is_refused() {
        let bytes = styled_document(serde_json::json!({ "font_stretch": 120 }));
        assert_eq!(
            crate::parse_motion_scene(&bytes).unwrap_err(),
            crate::MotionSceneError::InvalidJson
        );
    }

    #[test]
    fn out_of_range_typography_is_reported_with_a_location() {
        for style in [
            serde_json::json!({ "line_height": 9.0 }),
            serde_json::json!({ "letter_spacing": 400.0 }),
        ] {
            let scene = crate::parse_motion_scene(&styled_document(style)).unwrap();
            let validation = crate::validate_scene(&scene);
            assert_eq!(validation.errors.len(), 1, "{:?}", validation.errors);
            assert!(
                validation.errors[0].path.starts_with("/nodes/0"),
                "{:?}",
                validation.errors
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One answer to "which files does this source read", for both writers of a link.
    ///
    /// A link recorded by `or composition record` and one recorded by the app's
    /// render path have to watch the SAME files: a refresh that watched a different
    /// set would report `current` about a picture that has moved, which is a wrong
    /// answer rather than a missing one. The two callers each grew their own copy of
    /// this rule until 2026-12-08 (evidence §116).
    #[test]
    fn a_source_names_the_files_both_writers_watch() {
        use or_core::CompositionSourceKind;
        // A code file names itself, whatever its bytes say: it is executed as text.
        let roots = source_dependency_roots(
            std::path::Path::new("/tmp/or-link/render.py"),
            CompositionSourceKind::Code,
            b"import palette\n",
        );
        assert_eq!(roots, vec!["render.py".to_owned()]);
        // A scene names its assets, in document order.
        let document = br#"{
            "format": "opencut-reinforced-motion-scene",
            "schema_version": 2,
            "scene_id": "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f",
            "name": "Linked",
            "duration": {"numerator": 2, "denominator": 1},
            "canvas": {"width": 640, "height": 360},
            "assets": [
                {"asset_id": "badge", "path": "art/badge.svg"},
                {"asset_id": "logo", "path": "art/logo.png"}
            ],
            "nodes": [],
            "animations": [],
            "camera": null
        }"#;
        let roots = source_dependency_roots(
            std::path::Path::new("/tmp/or-link/scene.ormotion.json"),
            CompositionSourceKind::Scene,
            document,
        );
        assert_eq!(
            roots,
            vec!["art/badge.svg".to_owned(), "art/logo.png".to_owned()]
        );
        // A scene that does not parse names nothing rather than failing, because the
        // render path is where a broken scene is reported.
        let roots = source_dependency_roots(
            std::path::Path::new("/tmp/or-link/broken.ormotion.json"),
            CompositionSourceKind::Scene,
            b"{ not a scene",
        );
        assert!(
            roots.is_empty(),
            "a broken scene names no dependency: {roots:?}"
        );
    }

    /// The name a node's kind is written as, tied to the wire format it describes.
    ///
    /// `node_kind_name` is hand-written and the scene file's spelling comes from
    /// `#[serde(rename_all = "snake_case")]`, so the two could disagree — a node
    /// stored as `rectangle` and reported as `rect` is one scene described two
    /// ways, and the bridge that draws the tree had its own copy of the seven arms
    /// until 2026-12-08. This asserts the hand-written name IS the stored name for
    /// every kind, which is the only thing that makes one spelling safe.
    #[test]
    fn every_node_kind_is_reported_the_way_it_is_stored() {
        const KINDS: [MotionNodeKind; 7] = [
            MotionNodeKind::Group,
            MotionNodeKind::Text,
            MotionNodeKind::Rectangle,
            MotionNodeKind::Ellipse,
            MotionNodeKind::Arrow,
            MotionNodeKind::Image,
            MotionNodeKind::Path,
        ];
        for kind in KINDS {
            let stored = serde_json::to_string(&kind).expect("a kind serialises");
            let stored = stored.trim_matches('"');
            assert_eq!(
                node_kind_name(kind),
                stored,
                "{kind:?} is stored as {stored} and reported as {}",
                node_kind_name(kind)
            );
        }
        let reported: Vec<&str> = KINDS.iter().map(|kind| node_kind_name(*kind)).collect();
        let unique: std::collections::HashSet<&str> = reported.iter().copied().collect();
        assert_eq!(
            unique.len(),
            KINDS.len(),
            "two kinds share a name, so a tree cannot tell them apart: {reported:?}"
        );
    }

    const SCENE_ID: &str = "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f";

    fn scene() -> MotionScene {
        MotionScene {
            format: MOTION_SCENE_FORMAT.to_owned(),
            schema_version: MOTION_SCENE_SCHEMA_VERSION,
            scene_id: SCENE_ID.to_owned(),
            name: "Explainer".to_owned(),
            duration: RationalTime::new(4, 1).unwrap(),
            canvas: MotionCanvas {
                width: 1920,
                height: 1080,
            },
            assets: vec![MotionAsset {
                asset_id: "diagram".to_owned(),
                sha256: Some("a".repeat(64)),
                path: "assets/diagram.png".to_owned(),
                frames: None,
            }],
            nodes: vec![
                MotionNode {
                    node_id: "code".to_owned(),
                    kind: MotionNodeKind::Text,
                    children: None,
                    text: Some("fn main() {}".to_owned()),
                    position: Some(MotionPoint { x: 40.0, y: 60.0 }),
                    size: None,
                    end: None,
                    fill: Some(MotionColor {
                        red: 255,
                        green: 255,
                        blue: 255,
                        alpha: 255,
                    }),
                    stroke: None,
                    stroke_width: None,
                    font_size: Some(28.0),
                    asset_id: None,
                    opacity: None,
                    rotation_degrees: None,
                    spans: None,
                    font: None,
                    font_weight: None,
                    text_align: None,
                    line_height: None,
                    letter_spacing: None,
                    corner_radius: None,
                    gradient: None,
                    path: None,
                },
                MotionNode {
                    node_id: "callout".to_owned(),
                    kind: MotionNodeKind::Group,
                    children: Some(vec![MotionNode {
                        node_id: "arrow".to_owned(),
                        kind: MotionNodeKind::Arrow,
                        children: None,
                        text: None,
                        position: Some(MotionPoint { x: 200.0, y: 80.0 }),
                        size: None,
                        end: Some(MotionPoint { x: 320.0, y: 140.0 }),
                        fill: None,
                        stroke: Some(MotionColor {
                            red: 255,
                            green: 200,
                            blue: 0,
                            alpha: 255,
                        }),
                        stroke_width: Some(3.0),
                        font_size: None,
                        asset_id: None,
                        opacity: Some(1.0),
                        rotation_degrees: None,
                        spans: None,
                        font: None,
                        font_weight: None,
                        text_align: None,
                        line_height: None,
                        letter_spacing: None,
                        corner_radius: None,
                        gradient: None,
                        path: None,
                    }]),
                    text: None,
                    position: None,
                    size: None,
                    end: None,
                    fill: None,
                    stroke: None,
                    stroke_width: None,
                    font_size: None,
                    asset_id: None,
                    opacity: None,
                    rotation_degrees: None,
                    spans: None,
                    font: None,
                    font_weight: None,
                    text_align: None,
                    line_height: None,
                    letter_spacing: None,
                    corner_radius: None,
                    gradient: None,
                    path: None,
                },
                MotionNode {
                    node_id: "diagram".to_owned(),
                    kind: MotionNodeKind::Image,
                    children: None,
                    text: None,
                    position: Some(MotionPoint { x: 900.0, y: 400.0 }),
                    size: Some(MotionSize {
                        width: 640.0,
                        height: 360.0,
                    }),
                    end: None,
                    fill: None,
                    stroke: None,
                    stroke_width: None,
                    font_size: None,
                    asset_id: Some("diagram".to_owned()),
                    opacity: Some(0.9),
                    rotation_degrees: None,
                    spans: None,
                    font: None,
                    font_weight: None,
                    text_align: None,
                    line_height: None,
                    letter_spacing: None,
                    corner_radius: None,
                    gradient: None,
                    path: None,
                },
            ],
            animations: vec![MotionAnimation {
                node_id: "code".to_owned(),
                property: MotionProperty::Opacity,
                keyframes: vec![
                    MotionKeyframe {
                        at: RationalTime::new(0, 1).unwrap(),
                        value: 0.0,
                        easing: None,
                        easing_curve: None,
                    },
                    MotionKeyframe {
                        at: RationalTime::new(1, 1).unwrap(),
                        value: 1.0,
                        easing: None,
                        easing_curve: None,
                    },
                ],
                easing: MotionEasing::EaseOut,
                easing_curve: None,
            }],
            camera: None,
        }
    }

    #[test]
    fn a_camera_scales_and_pans_every_resolved_instruction() {
        let mut scene = scene();
        scene.camera = Some(MotionCamera {
            keyframes: vec![
                MotionCameraKeyframe {
                    at: RationalTime::new(0, 1).unwrap(),
                    pan_x: 0.0,
                    pan_y: 0.0,
                    zoom: 1.0,
                    rotation_degrees: 0.0,
                },
                MotionCameraKeyframe {
                    at: RationalTime::new(4, 1).unwrap(),
                    pan_x: 0.0,
                    pan_y: 0.0,
                    zoom: 2.0,
                    rotation_degrees: 0.0,
                },
            ],
            easing: MotionEasing::Linear,
            easing_curve: None,
        });
        let frame = evaluate_scene(&scene, RationalTime::new(2, 1).unwrap()).unwrap();
        let instruction = frame
            .instructions
            .iter()
            .find(|instruction| instruction.kind == MotionNodeKind::Text)
            .expect("the scene has text");
        // At t=2 the camera is halfway between zoom 1 and 2, around the canvas
        // centre: every point moves away from (960, 540) by 1.5×.
        let raw = scene
            .nodes
            .iter()
            .find(|node| node.node_id == instruction.node_id)
            .and_then(|node| node.position)
            .unwrap();
        let expected_x = 960.0 + (raw.x - 960.0) * 1.5;
        let expected_y = 540.0 + (raw.y - 540.0) * 1.5;
        assert!((instruction.position.x - expected_x).abs() < 0.001);
        assert!((instruction.position.y - expected_y).abs() < 0.001);
        if let Some(size) = instruction.size {
            assert!((size.width - 0.0).abs() < 0.001 || size.width > 0.0);
        }
    }

    #[test]
    fn camera_keys_are_bounded_and_sorted() {
        let mut scene = scene();
        scene.camera = Some(MotionCamera {
            keyframes: vec![
                MotionCameraKeyframe {
                    at: RationalTime::new(3, 1).unwrap(),
                    pan_x: 0.0,
                    pan_y: 0.0,
                    zoom: 5.0,
                    rotation_degrees: 0.0,
                },
                MotionCameraKeyframe {
                    at: RationalTime::new(1, 1).unwrap(),
                    pan_x: 0.0,
                    pan_y: 0.0,
                    zoom: 1.0,
                    rotation_degrees: 0.0,
                },
            ],
            easing: MotionEasing::Linear,
            easing_curve: None,
        });
        let validation = validate_scene(&scene);
        assert!(!validation.ok);
        let codes: Vec<&str> = validation
            .errors
            .iter()
            .map(|error| error.code.as_str())
            .collect();
        assert!(codes.contains(&"MOTION_CAMERA_KEYS_UNSORTED"), "{codes:?}");
        assert!(codes.contains(&"MOTION_CAMERA_ZOOM_INVALID"), "{codes:?}");
    }

    #[test]
    fn a_valid_scene_round_trips_through_json_unchanged() {
        let original = scene();
        let bytes = serde_json::to_vec(&original).unwrap();
        let parsed = parse_motion_scene(&bytes).unwrap();
        assert_eq!(parsed, original);
        assert!(validate_scene(&parsed).ok);
    }

    #[test]
    fn an_unknown_field_is_refused_rather_than_ignored() {
        // Every struct denies unknown fields, so a scene cannot carry behaviour
        // this version does not implement.
        let mut value = serde_json::to_value(scene()).unwrap();
        value["nodes"][0]["script"] = serde_json::json!("while(true){}");
        let error = parse_motion_scene(&serde_json::to_vec(&value).unwrap()).unwrap_err();
        assert_eq!(error, MotionSceneError::InvalidJson);
        assert_eq!(error.code(), "MOTION_INVALID_JSON");
    }

    #[test]
    fn text_is_literal_and_never_a_template_or_expression() {
        // The format has no expression language: a string that looks like one is
        // text, preserved byte for byte, and nothing evaluates it.
        let mut value = serde_json::to_value(scene()).unwrap();
        let payload = "$(rm -rf /) {{ 1 + 1 }} ${HOME}";
        value["nodes"][0]["text"] = serde_json::json!(payload);
        let parsed = parse_motion_scene(&serde_json::to_vec(&value).unwrap()).unwrap();
        assert_eq!(parsed.nodes[0].text.as_deref(), Some(payload));
        assert!(validate_scene(&parsed).ok);
    }

    #[test]
    fn a_future_schema_version_is_refused_rather_than_guessed_at() {
        let mut value = serde_json::to_value(scene()).unwrap();
        // One past whatever this build writes: the number itself is not the point,
        // refusing an unknown shape is.
        value["schema_version"] = serde_json::json!(MOTION_SCENE_SCHEMA_VERSION + 1);
        assert_eq!(
            parse_motion_scene(&serde_json::to_vec(&value).unwrap()).unwrap_err(),
            MotionSceneError::UnsupportedSchemaVersion
        );
    }

    #[test]
    fn an_easing_curve_replaces_the_named_easing() {
        let mut value = serde_json::to_value(scene()).unwrap();
        // A strong ease-out: fast at the start, settling at the end.
        value["animations"][0]["easing_curve"] = serde_json::json!([0.0, 0.9, 0.2, 1.0]);
        let parsed = parse_motion_scene(&serde_json::to_vec(&value).unwrap()).unwrap();
        assert!(validate_scene(&parsed).ok, "the curve must validate");
        let frame = evaluate_scene(&parsed, RationalTime::new(1, 2).unwrap()).unwrap();
        let opacity = frame
            .instructions
            .iter()
            .find(|instruction| instruction.kind == MotionNodeKind::Text)
            .map(|instruction| instruction.opacity)
            .expect("the scene has a text instruction");
        // The named easing would give 0.75; the curve is well past it.
        let named = 1.0 - (1.0 - 0.5) * (1.0 - 0.5);
        assert!(opacity > named, "opacity {opacity} should exceed {named}");
        assert!((opacity - ease_curve([0.0, 0.9, 0.2, 1.0], 0.5)).abs() < 0.000_1);
    }

    #[test]
    fn a_curve_with_an_x_component_outside_the_unit_range_is_refused() {
        let mut value = serde_json::to_value(scene()).unwrap();
        value["animations"][0]["easing_curve"] = serde_json::json!([1.4, 0.0, 0.58, 1.0]);
        let parsed = parse_motion_scene(&serde_json::to_vec(&value).unwrap()).unwrap();
        let validation = validate_scene(&parsed);
        assert!(!validation.ok);
        assert_eq!(validation.errors[0].code, "MOTION_INVALID_EASING_CURVE");
        assert_eq!(validation.errors[0].path, "/animations/0/easing_curve");
    }

    #[test]
    fn a_camera_carries_its_own_easing_curve() {
        let mut scene = scene();
        scene.camera = Some(MotionCamera {
            keyframes: vec![
                MotionCameraKeyframe {
                    at: RationalTime::new(0, 1).unwrap(),
                    pan_x: 0.0,
                    pan_y: 0.0,
                    zoom: 1.0,
                    rotation_degrees: 0.0,
                },
                MotionCameraKeyframe {
                    at: RationalTime::new(2, 1).unwrap(),
                    pan_x: 0.0,
                    pan_y: 0.0,
                    zoom: 2.0,
                    rotation_degrees: 0.0,
                },
            ],
            easing: MotionEasing::Linear,
            easing_curve: Some([0.0, 0.9, 0.2, 1.0]),
        });
        let frame = evaluate_scene(&scene, RationalTime::new(1, 2).unwrap()).unwrap();
        let instruction = frame
            .instructions
            .iter()
            .find(|instruction| instruction.kind == MotionNodeKind::Text)
            .expect("the scene has text");
        // The linear camera would sit at 1.25×; the curve is further in.
        let zoom = ease_curve([0.0, 0.9, 0.2, 1.0], 0.25);
        assert!(zoom > 0.25, "expected the curve to lead, got {zoom}");
        let raw = scene
            .nodes
            .iter()
            .find(|node| node.node_id == instruction.node_id)
            .and_then(|node| node.position)
            .unwrap();
        assert!((instruction.position.x - (960.0 + (raw.x - 960.0) * (1.0 + zoom))).abs() < 0.001);
    }

    #[test]
    fn a_curve_solves_its_ends_exactly_and_never_runs_backwards() {
        let curve = [0.42, 0.0, 0.58, 1.0];
        assert_eq!(ease_curve(curve, 0.0), 0.0);
        assert_eq!(ease_curve(curve, 1.0), 1.0);
        let mut previous = 0.0;
        for step in 0..=100 {
            let value = ease_curve(curve, f64::from(step) / 100.0);
            assert!(value >= previous - 1e-9, "step {step} went backwards");
            previous = value;
        }
        // An overshoot above one is allowed on purpose: the y components are
        // free, which is what makes a spring-like settle possible.
        let overshoot = ease_curve([0.5, 1.8, 0.5, 1.0], 0.35);
        assert!(overshoot > 1.0, "expected an overshoot, got {overshoot}");
    }

    #[test]
    fn an_oversized_or_foreign_document_is_refused_before_its_contents_matter() {
        let oversized = vec![b' '; MAX_MOTION_SCENE_BYTES + 1];
        assert_eq!(
            parse_motion_scene(&oversized).unwrap_err(),
            MotionSceneError::TooLarge
        );
        let mut value = serde_json::to_value(scene()).unwrap();
        value["format"] = serde_json::json!("some-other-format");
        assert_eq!(
            parse_motion_scene(&serde_json::to_vec(&value).unwrap()).unwrap_err(),
            MotionSceneError::UnsupportedFormat
        );
    }

    #[test]
    fn a_remote_asset_is_refused_because_rendering_never_fetches() {
        let mut value = serde_json::to_value(scene()).unwrap();
        value["assets"][0]["path"] = serde_json::json!("https://example.invalid/diagram.png");
        let parsed = parse_motion_scene(&serde_json::to_vec(&value).unwrap()).unwrap();
        let validation = validate_scene(&parsed);
        assert!(!validation.ok);
        assert_eq!(validation.errors[0].code, "MOTION_REMOTE_ASSET_REFUSED");
        assert_eq!(validation.errors[0].path, "/assets/0/path");
    }

    #[test]
    fn diagnostics_name_the_exact_path_of_every_problem() {
        let mut value = serde_json::to_value(scene()).unwrap();
        value["duration"] = serde_json::json!({"numerator": 0, "denominator": 1});
        value["nodes"][0]["opacity"] = serde_json::json!(1.5);
        value["nodes"][1]["children"][0]["asset_id"] = serde_json::json!("missing");
        value["animations"][0]["keyframes"] = serde_json::json!([
            {"at": {"numerator": 3, "denominator": 1}, "value": 1.0},
            {"at": {"numerator": 1, "denominator": 1}, "value": 0.0},
        ]);
        let parsed = parse_motion_scene(&serde_json::to_vec(&value).unwrap()).unwrap();
        let validation = validate_scene(&parsed);
        let codes = validation
            .errors
            .iter()
            .map(|error| (error.code.as_str(), error.path.as_str()))
            .collect::<Vec<_>>();
        assert!(
            codes.contains(&("MOTION_INVALID_DURATION", "/duration")),
            "{codes:?}"
        );
        assert!(
            codes.contains(&("MOTION_INVALID_OPACITY", "/nodes/0/opacity")),
            "{codes:?}"
        );
        assert!(
            codes.contains(&("MOTION_KEYFRAMES_UNSORTED", "/animations/0/keyframes/1/at")),
            "{codes:?}"
        );
        // The arrow's asset_id is meaningless for its kind and is not an error, but
        // an image naming an asset that does not exist is.
        assert!(!validation.ok);
    }

    /// A scene with one node of the given kind and shape, at schema version 5.
    fn scene_with_node(node: serde_json::Value) -> MotionScene {
        let scene = serde_json::json!({
            "format": "opencut-reinforced-motion-scene",
            "schema_version": 5,
            "scene_id": "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f",
            "name": "Path",
            "duration": {"numerator": 2, "denominator": 1},
            "canvas": {"width": 1920, "height": 1080},
            "assets": [],
            "nodes": [node],
            "animations": []
        });
        parse_motion_scene(&serde_json::to_vec(&scene).unwrap()).expect("the scene parses")
    }

    fn path_node(segments: serde_json::Value) -> serde_json::Value {
        serde_json::json!({
            "node_id": "shape",
            "kind": "path",
            "fill": {"red": 255, "green": 255, "blue": 255},
            "path": {"segments": segments}
        })
    }

    fn codes(scene: &MotionScene) -> Vec<String> {
        validate_scene(scene)
            .errors
            .iter()
            .map(|error| error.code.clone())
            .collect()
    }

    #[test]
    fn a_path_with_drawn_geometry_is_valid() {
        let scene = scene_with_node(path_node(serde_json::json!([
            {"op": "move_to", "x": 10, "y": 10},
            {"op": "line_to", "x": 90, "y": 10},
            {"op": "close"}
        ])));
        assert!(validate_scene(&scene).ok, "{:?}", codes(&scene));
        // And it reaches the renderer as geometry, not as an empty instruction.
        let frame = evaluate_scene(&scene, RationalTime::new(0, 1).unwrap()).unwrap();
        let instruction = frame
            .instructions
            .iter()
            .find(|instruction| instruction.node_id == "shape")
            .expect("the node is drawn");
        assert_eq!(instruction.kind, MotionNodeKind::Path);
        assert_eq!(instruction.path.as_ref().unwrap().segments.len(), 3);
    }

    #[test]
    fn a_path_node_without_geometry_is_refused() {
        let scene = scene_with_node(serde_json::json!({
            "node_id": "shape",
            "kind": "path",
            "fill": {"red": 255, "green": 255, "blue": 255}
        }));
        assert!(
            codes(&scene).contains(&"MOTION_MISSING_PATH".to_owned()),
            "{:?}",
            codes(&scene)
        );
    }

    #[test]
    fn a_path_that_starts_without_a_move_is_refused() {
        // A path has to name the point it starts at; drawing from an implicit (0,0)
        // is a coordinate nobody wrote.
        let scene = scene_with_node(path_node(serde_json::json!([
            {"op": "line_to", "x": 90, "y": 10},
            {"op": "line_to", "x": 90, "y": 90}
        ])));
        assert!(
            codes(&scene).contains(&"MOTION_PATH_WITHOUT_START".to_owned()),
            "{:?}",
            codes(&scene)
        );
    }

    #[test]
    fn a_path_coordinate_outside_the_bound_is_refused() {
        let scene = scene_with_node(path_node(serde_json::json!([
            {"op": "move_to", "x": 10, "y": 10},
            {"op": "line_to", "x": 1.0e9, "y": 10}
        ])));
        assert!(
            codes(&scene).contains(&"MOTION_PATH_COORDINATE_INVALID".to_owned()),
            "{:?}",
            codes(&scene)
        );
    }

    #[test]
    fn a_path_holding_too_many_segments_is_refused() {
        let mut segments = vec![serde_json::json!({"op": "move_to", "x": 0, "y": 0})];
        for index in 0..=MAX_MOTION_PATH_SEGMENTS {
            segments.push(serde_json::json!({
                "op": "line_to",
                "x": (index % 100) as f64,
                "y": (index % 100) as f64
            }));
        }
        let scene = scene_with_node(path_node(serde_json::json!(segments)));
        assert!(
            codes(&scene).contains(&"MOTION_PATH_TOO_LARGE".to_owned()),
            "{:?}",
            codes(&scene).into_iter().take(3).collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_size_on_a_path_is_refused_because_it_would_be_ignored() {
        // Silently ignoring a value is the defect this code is here to prevent: the
        // author would set a size, see nothing change, and have no way to tell why.
        let scene = scene_with_node(serde_json::json!({
            "node_id": "shape",
            "kind": "path",
            "size": {"width": 100, "height": 100},
            "fill": {"red": 255, "green": 255, "blue": 255},
            "path": {"segments": [
                {"op": "move_to", "x": 10, "y": 10},
                {"op": "line_to", "x": 90, "y": 10}
            ]}
        }));
        assert!(
            codes(&scene).contains(&"MOTION_PATH_WITH_SIZE".to_owned()),
            "{:?}",
            codes(&scene)
        );
    }

    #[test]
    fn geometry_on_a_non_path_node_is_refused() {
        let scene = scene_with_node(serde_json::json!({
            "node_id": "card",
            "kind": "rectangle",
            "size": {"width": 100, "height": 100},
            "fill": {"red": 255, "green": 255, "blue": 255},
            "path": {"segments": [{"op": "move_to", "x": 0, "y": 0}]}
        }));
        assert!(
            codes(&scene).contains(&"MOTION_PATH_ON_NON_PATH".to_owned()),
            "{:?}",
            codes(&scene)
        );
    }

    #[test]
    fn a_paths_bounds_include_its_control_points() {
        // The box is allowed to be larger than the ink and must never be smaller:
        // a selection outline that cuts through a curve is a lie about the shape.
        let segments = vec![
            MotionPathSegment::MoveTo { x: 10.0, y: 10.0 },
            MotionPathSegment::CubicTo {
                c1x: 50.0,
                c1y: 0.0,
                c2x: 90.0,
                c2y: 30.0,
                x: 100.0,
                y: 10.0,
            },
        ];
        let path = MotionPath {
            segments,
            fill_rule: MotionFillRule::default(),
        };
        let (min_x, min_y, max_x, max_y) = path.bounds().expect("it has geometry");
        assert_eq!((min_x, min_y), (10.0, 0.0));
        assert_eq!((max_x, max_y), (100.0, 30.0));
    }

    #[test]
    fn an_empty_path_has_no_bounds() {
        let path = MotionPath::default();
        assert!(path.bounds().is_none());
    }

    #[test]
    fn a_version_four_scene_still_parses_and_validates() {
        // Version 5 is additive: a document written before paths existed must read
        // exactly as it did, which is the promise every schema bump here makes.
        let scene = serde_json::json!({
            "format": "opencut-reinforced-motion-scene",
            "schema_version": 4,
            "scene_id": "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f",
            "name": "Historical",
            "duration": {"numerator": 2, "denominator": 1},
            "canvas": {"width": 1920, "height": 1080},
            "assets": [],
            "nodes": [{
                "node_id": "card",
                "kind": "rectangle",
                "position": {"x": 10, "y": 10},
                "size": {"width": 200, "height": 100},
                "fill": {"red": 32, "green": 64, "blue": 128}
            }],
            "animations": []
        });
        let parsed = parse_motion_scene(&serde_json::to_vec(&scene).unwrap()).expect("it parses");
        assert_eq!(parsed.schema_version, 4);
        assert!(validate_scene(&parsed).ok);
        // And serialising it back does not invent a `path` key on a rectangle.
        let encoded = serde_json::to_string(&parsed).unwrap();
        assert!(!encoded.contains("\"path\""), "{encoded}");
    }

    #[test]
    fn a_keyframe_easing_governs_only_the_segment_that_starts_at_it() {
        // A Lottie keyframe stores its curve on the SEGMENT, not on the track, so a
        // per-keyframe value is what an imported animation needs to keep its own
        // timing. This asserts the two halves of that: the first segment follows its
        // own curve, and the second falls back to the animation's named easing.
        let scene = MotionScene {
            animations: vec![MotionAnimation {
                node_id: "code".to_owned(),
                property: MotionProperty::Opacity,
                keyframes: vec![
                    MotionKeyframe {
                        at: RationalTime::new(0, 1).unwrap(),
                        value: 0.0,
                        easing: None,
                        // A strong ease-out: way past half its span by mid-segment.
                        easing_curve: Some([0.0, 0.9, 0.2, 1.0]),
                    },
                    MotionKeyframe {
                        at: RationalTime::new(2, 1).unwrap(),
                        value: 1.0,
                        easing: None,
                        easing_curve: None,
                    },
                    MotionKeyframe {
                        at: RationalTime::new(4, 1).unwrap(),
                        value: 0.0,
                        easing: None,
                        easing_curve: None,
                    },
                ],
                easing: MotionEasing::Linear,
                easing_curve: None,
            }],
            ..scene()
        };
        assert!(validate_scene(&scene).ok);
        let at = |seconds: i64| {
            evaluate_scene(&scene, RationalTime::new(seconds, 1).unwrap())
                .unwrap()
                .instructions
                .iter()
                .find(|instruction| instruction.kind == MotionNodeKind::Text)
                .map(|instruction| instruction.opacity)
                .unwrap()
        };
        // The first segment is half over at 1 s and follows the curve, not `linear`.
        let expected = ease_curve([0.0, 0.9, 0.2, 1.0], 0.5);
        assert!((at(1) - expected).abs() < 0.000_1, "{}", at(1));
        assert!(
            at(1) > 0.5,
            "a curve keyframe must beat the linear midpoint"
        );
        // The second segment carries no curve of its own, so the track's LINEAR
        // easing runs it: exactly half way from 1.0 down to 0.0 at 3 s.
        assert!((at(3) - 0.5).abs() < 0.000_1, "{}", at(3));
    }

    #[test]
    fn a_keyframe_curve_that_is_not_a_function_of_time_is_refused_by_its_own_path() {
        let mut value = serde_json::to_value(scene()).unwrap();
        value["animations"][0]["keyframes"][0]["easing_curve"] =
            serde_json::json!([0.0, 0.9, 1.4, 1.0]);
        let parsed = parse_motion_scene(&serde_json::to_vec(&value).unwrap()).unwrap();
        let validation = validate_scene(&parsed);
        assert!(!validation.ok);
        assert_eq!(validation.errors[0].code, "MOTION_INVALID_EASING_CURVE");
        assert_eq!(
            validation.errors[0].path, "/animations/0/keyframes/0/easing_curve",
            "the diagnostic must name the KEYFRAME, not the track"
        );
    }

    #[test]
    fn a_version_five_scene_still_parses_and_does_not_grow_a_keyframe_easing_key() {
        // Version 6 is additive: a version 5 keyframe has no `easing` and no
        // `easing_curve`, and writing it back must not invent either.
        let mut value = serde_json::to_value(scene()).unwrap();
        value["schema_version"] = serde_json::json!(5);
        let parsed = parse_motion_scene(&serde_json::to_vec(&value).unwrap()).expect("it parses");
        assert_eq!(parsed.schema_version, 5);
        assert!(validate_scene(&parsed).ok);
        let encoded = serde_json::to_string(&parsed).unwrap();
        assert!(!encoded.contains("\"easing_curve\""), "{encoded}");
    }

    #[test]
    fn a_duplicate_node_id_anywhere_in_the_tree_is_refused() {
        let mut value = serde_json::to_value(scene()).unwrap();
        value["nodes"][2]["node_id"] = serde_json::json!("code");
        let parsed = parse_motion_scene(&serde_json::to_vec(&value).unwrap()).unwrap();
        let validation = validate_scene(&parsed);
        assert!(
            validation
                .errors
                .iter()
                .any(|error| error.code == "MOTION_DUPLICATE_NODE_ID"
                    && error.path == "/nodes/2/node_id"),
            "{:?}",
            validation.errors
        );
    }

    #[test]
    fn nesting_past_the_depth_limit_is_reported_rather_than_recursed_through() {
        let mut value = serde_json::to_value(scene()).unwrap();
        let mut node = serde_json::json!({
            "node_id": "leaf",
            "kind": "rectangle",
            "size": {"width": 1.0, "height": 1.0},
        });
        for index in 0..(MAX_MOTION_NODE_DEPTH + 2) {
            node = serde_json::json!({
                "node_id": format!("group-{index}"),
                "kind": "group",
                "children": [node],
            });
        }
        value["nodes"] = serde_json::json!([node]);
        let parsed = parse_motion_scene(&serde_json::to_vec(&value).unwrap()).unwrap();
        let validation = validate_scene(&parsed);
        assert!(
            validation
                .errors
                .iter()
                .any(|error| error.code == "MOTION_DEPTH_EXCEEDED"),
            "{:?}",
            validation.errors
        );
    }

    #[test]
    fn an_animation_naming_a_missing_node_or_repeating_a_property_is_refused() {
        let mut value = serde_json::to_value(scene()).unwrap();
        value["animations"] = serde_json::json!([
            {
                "node_id": "nobody",
                "property": "opacity",
                "keyframes": [{"at": {"numerator": 0, "denominator": 1}, "value": 1.0}],
            },
            {
                "node_id": "code",
                "property": "opacity",
                "keyframes": [{"at": {"numerator": 0, "denominator": 1}, "value": 1.0}],
            },
            {
                "node_id": "code",
                "property": "opacity",
                "keyframes": [{"at": {"numerator": 0, "denominator": 1}, "value": 1.0}],
            },
        ]);
        let parsed = parse_motion_scene(&serde_json::to_vec(&value).unwrap()).unwrap();
        let codes = validate_scene(&parsed)
            .errors
            .iter()
            .map(|error| error.code.clone())
            .collect::<Vec<_>>();
        assert!(
            codes.contains(&"MOTION_ANIMATION_UNKNOWN_NODE".to_owned()),
            "{codes:?}"
        );
        assert!(
            codes.contains(&"MOTION_ANIMATION_DUPLICATE_PROPERTY".to_owned()),
            "{codes:?}"
        );
    }

    #[test]
    fn inspection_summarises_the_scene_and_carries_the_validation() {
        let inspection = inspect_motion_scene(&scene());
        assert_eq!(inspection.node_count, 4);
        assert_eq!(inspection.asset_count, 1);
        assert_eq!(inspection.animation_count, 1);
        assert_eq!(inspection.keyframe_count, 2);
        assert_eq!(inspection.duration_milliseconds, 4_000);
        assert_eq!(inspection.canvas_width, 1920);
        assert_eq!(
            inspection.node_kinds,
            vec!["text", "group", "arrow", "image"]
        );
        assert!(inspection.validation.ok);

        let mut broken = scene();
        broken.canvas.width = 0;
        let inspection = inspect_motion_scene(&broken);
        assert!(!inspection.validation.ok);
        assert_eq!(
            inspection.validation.errors[0].code,
            "MOTION_INVALID_CANVAS"
        );
    }

    #[test]
    fn evaluation_is_deterministic_and_in_document_order() {
        let scene = scene();
        let time = RationalTime::new(1, 2).unwrap();
        let first = evaluate_scene(&scene, time).unwrap();
        let second = evaluate_scene(&scene, time).unwrap();
        assert_eq!(first, second);
        assert_eq!(
            first
                .instructions
                .iter()
                .map(|instruction| instruction.node_id.as_str())
                .collect::<Vec<_>>(),
            vec!["code", "callout", "arrow", "diagram"]
        );
        assert_eq!(
            first
                .instructions
                .iter()
                .map(|instruction| instruction.depth)
                .collect::<Vec<_>>(),
            vec![0, 0, 1, 0]
        );
    }

    #[test]
    fn a_time_outside_the_half_open_interval_is_refused_rather_than_clamped() {
        let scene = scene();
        let duration = scene.duration;
        assert_eq!(
            evaluate_scene(&scene, duration).unwrap_err(),
            MotionEvaluationError::TimeOutOfRange
        );
        assert_eq!(
            evaluate_scene(&scene, RationalTime::new(-1, 1).unwrap()).unwrap_err(),
            MotionEvaluationError::TimeOutOfRange
        );
        assert_eq!(
            MotionEvaluationError::TimeOutOfRange.code(),
            "MOTION_TIME_OUT_OF_RANGE"
        );
        // The last instant inside the interval evaluates.
        assert!(evaluate_scene(&scene, RationalTime::new(3999, 1000).unwrap()).is_ok());
    }

    #[test]
    fn an_invalid_scene_is_refused_instead_of_partially_drawn() {
        let mut broken = scene();
        broken.duration = RationalTime::new(0, 1).unwrap();
        let error = evaluate_scene(&broken, RationalTime::new(0, 1).unwrap()).unwrap_err();
        match error {
            MotionEvaluationError::InvalidScene(validation) => {
                assert!(!validation.ok);
                assert_eq!(validation.errors[0].code, "MOTION_INVALID_DURATION");
            }
            other => panic!("expected an invalid-scene refusal, got {other:?}"),
        }
    }

    #[test]
    fn animation_resolves_by_property_and_holds_outside_its_keyframes() {
        let scene = scene();
        // The opacity track runs 0 -> 1 over one second with ease_out.
        let start = evaluate_scene(&scene, RationalTime::new(0, 1).unwrap()).unwrap();
        let code = |frame: &MotionFrame| {
            frame
                .instructions
                .iter()
                .find(|instruction| instruction.node_id == "code")
                .unwrap()
                .opacity
        };
        assert_eq!(code(&start), 0.0);
        let middle = evaluate_scene(&scene, RationalTime::new(1, 2).unwrap()).unwrap();
        // ease_out(0.5) = 0.75, and the value interpolates 0 -> 1.
        assert!((code(&middle) - 0.75).abs() < 1e-9, "{}", code(&middle));
        let after = evaluate_scene(&scene, RationalTime::new(3, 1).unwrap()).unwrap();
        assert_eq!(code(&after), 1.0);
    }

    #[test]
    fn translation_scale_and_geometry_animate_onto_the_instruction() {
        let mut scene = scene();
        scene.animations = vec![
            MotionAnimation {
                node_id: "diagram".to_owned(),
                property: MotionProperty::TranslationX,
                keyframes: vec![
                    MotionKeyframe {
                        at: RationalTime::new(0, 1).unwrap(),
                        value: 0.0,
                        easing: None,
                        easing_curve: None,
                    },
                    MotionKeyframe {
                        at: RationalTime::new(2, 1).unwrap(),
                        value: 100.0,
                        easing: None,
                        easing_curve: None,
                    },
                ],
                easing: MotionEasing::Linear,
                easing_curve: None,
            },
            MotionAnimation {
                node_id: "code".to_owned(),
                property: MotionProperty::Scale,
                keyframes: vec![
                    MotionKeyframe {
                        at: RationalTime::new(0, 1).unwrap(),
                        value: 1.0,
                        easing: None,
                        easing_curve: None,
                    },
                    MotionKeyframe {
                        at: RationalTime::new(2, 1).unwrap(),
                        value: 2.0,
                        easing: None,
                        easing_curve: None,
                    },
                ],
                easing: MotionEasing::Linear,
                easing_curve: None,
            },
            MotionAnimation {
                node_id: "diagram".to_owned(),
                property: MotionProperty::Scale,
                keyframes: vec![
                    MotionKeyframe {
                        at: RationalTime::new(0, 1).unwrap(),
                        value: 1.0,
                        easing: None,
                        easing_curve: None,
                    },
                    MotionKeyframe {
                        at: RationalTime::new(2, 1).unwrap(),
                        value: 2.0,
                        easing: None,
                        easing_curve: None,
                    },
                ],
                easing: MotionEasing::Linear,
                easing_curve: None,
            },
        ];
        let frame = evaluate_scene(&scene, RationalTime::new(1, 1).unwrap()).unwrap();
        let diagram = frame
            .instructions
            .iter()
            .find(|instruction| instruction.node_id == "diagram")
            .unwrap();
        assert_eq!(diagram.position.x, 950.0);
        assert_eq!(diagram.scale, 1.5);
        let size = diagram.size.unwrap();
        assert_eq!(size.width, 960.0);
        assert_eq!(size.height, 540.0);
        // Scale reaches a text node's type size too, so it is not a property that
        // does nothing on text.
        let text = frame
            .instructions
            .iter()
            .find(|instruction| instruction.node_id == "code")
            .unwrap();
        assert_eq!(text.font_size, Some(42.0));
        // The image's own opacity is untouched by the geometry tracks.
        assert!((diagram.opacity - 0.9).abs() < 1e-9);
    }

    #[test]
    fn evaluation_reads_no_asset_and_no_font() {
        // An asset path that exists nowhere still evaluates: evaluation resolves
        // identities and never opens a file, which is what lets a render path run
        // with no filesystem, network or provider access at all.
        let mut value = serde_json::to_value(scene()).unwrap();
        value["assets"][0]["path"] = serde_json::json!("assets/does-not-exist.png");
        value["nodes"][0]["font_size"] = serde_json::json!(28.0);
        let parsed = parse_motion_scene(&serde_json::to_vec(&value).unwrap()).unwrap();
        let frame = evaluate_scene(&parsed, RationalTime::new(1, 1).unwrap()).unwrap();
        assert_eq!(frame.instructions.len(), 4);
        assert_eq!(frame.instructions[3].asset_id.as_deref(), Some("diagram"));
    }

    #[test]
    fn the_easing_set_is_closed_form_and_bounded() {
        assert_eq!(ease(MotionEasing::Linear, 0.25), 0.25);
        assert_eq!(ease(MotionEasing::EaseIn, 0.5), 0.25);
        assert_eq!(ease(MotionEasing::EaseOut, 0.5), 0.75);
        assert_eq!(ease(MotionEasing::EaseInOut, 0.5), 0.5);
        // Out-of-range progress is clamped rather than extrapolated.
        assert_eq!(ease(MotionEasing::Linear, -1.0), 0.0);
        assert_eq!(ease(MotionEasing::Linear, 2.0), 1.0);
        for easing in [
            MotionEasing::Linear,
            MotionEasing::EaseIn,
            MotionEasing::EaseOut,
            MotionEasing::EaseInOut,
            MotionEasing::EaseOutBack,
            MotionEasing::EaseOutBounce,
        ] {
            assert!(ease(easing, 0.0).abs() < 1e-9, "{easing:?} starts at 0");
            assert!(
                (ease(easing, 1.0) - 1.0).abs() < 1e-9,
                "{easing:?} ends at 1"
            );
        }
    }

    #[test]
    fn the_overshoot_curves_overshoot_and_settle() {
        // Back passes the target before it returns, which is the whole point of
        // offering it: a clip keyframe could already ask for this shape.
        let peak = (0..=100)
            .map(|step| ease(MotionEasing::EaseOutBack, f64::from(step) / 100.0))
            .fold(f64::MIN, f64::max);
        assert!(peak > 1.02, "back overshoots the target, peaked at {peak}");
        // Bounce stays inside the frame and touches the target at the end.
        let top = (0..=100)
            .map(|step| ease(MotionEasing::EaseOutBounce, f64::from(step) / 100.0))
            .fold(f64::MIN, f64::max);
        assert!(top <= 1.0 + 1e-9, "bounce never crosses the target: {top}");
        assert!(ease(MotionEasing::EaseOutBounce, 0.5) > 0.7);
    }

    #[test]
    fn both_new_easings_round_trip_through_scene_json() {
        for (wire, easing) in [
            ("ease_out_back", MotionEasing::EaseOutBack),
            ("ease_out_bounce", MotionEasing::EaseOutBounce),
        ] {
            let encoded = serde_json::to_string(&easing).unwrap();
            assert_eq!(encoded, format!("\"{wire}\""));
            let decoded: MotionEasing = serde_json::from_str(&encoded).unwrap();
            assert_eq!(decoded, easing);
        }
        // A scene written before the overshoot curves existed still parses and
        // keeps its easing: the enum gained variants, it did not rename any.
        let mut value = serde_json::to_value(scene()).unwrap();
        value["animations"][0]["easing"] = serde_json::json!("ease_in_out");
        let parsed = parse_motion_scene(&serde_json::to_vec(&value).unwrap())
            .expect("an old scene still parses");
        assert_eq!(parsed.animations[0].easing, MotionEasing::EaseInOut);

        // And a scene may now ask for either overshoot curve by name.
        for (wire, easing) in [
            ("ease_out_back", MotionEasing::EaseOutBack),
            ("ease_out_bounce", MotionEasing::EaseOutBounce),
        ] {
            let mut value = serde_json::to_value(scene()).unwrap();
            value["animations"][0]["easing"] = serde_json::json!(wire);
            let parsed = parse_motion_scene(&serde_json::to_vec(&value).unwrap())
                .unwrap_or_else(|error| panic!("{wire} is a scene easing: {error:?}"));
            assert_eq!(parsed.animations[0].easing, easing);
        }
    }

    #[test]
    fn a_keyframe_past_the_duration_is_out_of_range() {
        let mut value = serde_json::to_value(scene()).unwrap();
        value["animations"][0]["keyframes"][1]["at"] =
            serde_json::json!({"numerator": 9, "denominator": 1});
        let parsed = parse_motion_scene(&serde_json::to_vec(&value).unwrap()).unwrap();
        let validation = validate_scene(&parsed);
        assert!(
            validation
                .errors
                .iter()
                .any(|error| error.code == "MOTION_KEYFRAME_OUT_OF_RANGE"
                    && error.path == "/animations/0/keyframes/1/at"),
            "{:?}",
            validation.errors
        );
    }
}

/// One resolved draw instruction: what a renderer needs for one node at one exact
/// time, with every animated property already applied.
///
/// The shape is deliberately flat and typed. A renderer never sees a keyframe, an
/// easing curve or a property name — evaluation has already resolved them — so the
/// render path cannot accidentally depend on scene structure.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MotionInstruction {
    pub node_id: String,
    pub kind: MotionNodeKind,
    /// Nesting depth, 0 for a top-level node. A renderer may use it for ordering.
    pub depth: usize,
    pub position: MotionPoint,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<MotionSize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<MotionPoint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<MotionColor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<MotionColor>,
    pub stroke_width: f64,
    pub opacity: f64,
    pub rotation_degrees: f64,
    pub scale: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_id: Option<String>,
    /// Highlighted runs of `text`, resolved from the node. Empty means the node's
    /// `fill` colours the whole string.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spans: Vec<MotionTextSpan>,
    /// The family a text node draws with, already resolved from the node's choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<MotionFontFamily>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_weight: Option<MotionTextWeight>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_align: Option<MotionTextAlignment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letter_spacing: Option<f64>,
    /// Corner radius of a shape instruction, in canvas pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner_radius: Option<f64>,
    /// A two-stop fill that replaces `fill` when the shape is drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient: Option<MotionGradient>,
    /// The geometry of a path instruction, already resolved from the node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<MotionPath>,
    /// Which frame of a SEQUENCE asset this instruction draws.
    ///
    /// Resolved here rather than in the rasteriser so the rasteriser stays a function of
    /// the instruction: a renderer that had to consult the scene clock and the asset's
    /// rate would be a second place the same frame number is decided.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame_index: Option<u32>,
}

/// Everything a renderer draws for one exact time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MotionFrame {
    pub time: RationalTime,
    pub canvas: MotionCanvas,
    /// Instructions in document order, depth first, so the same scene and time
    /// always produce the same list in the same order.
    pub instructions: Vec<MotionInstruction>,
}

/// Why a scene could not be evaluated.
#[derive(Clone, Debug, PartialEq)]
pub enum MotionEvaluationError {
    /// The scene does not validate; evaluation never runs on a scene a validator
    /// refused.
    InvalidScene(MotionValidation),
    /// The time is outside the half-open interval `[0, duration)`.
    TimeOutOfRange,
}

impl MotionEvaluationError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidScene(_) => "MOTION_INVALID_SCENE",
            Self::TimeOutOfRange => "MOTION_TIME_OUT_OF_RANGE",
        }
    }
}

/// Evaluates a scene at one exact time.
///
/// Pure and total over valid scenes: the same scene and time always produce the same
/// frame, in document order. Evaluation reads nothing — no asset, no font, no file,
/// no network, no provider — because the ADR requires that rendering never depends
/// on any of them. An invalid scene is refused rather than partially drawn, and a
/// time outside `[0, duration)` is refused rather than clamped, because a silent
/// clamp would hide a caller's arithmetic error behind a plausible picture.
pub fn evaluate_scene(
    scene: &MotionScene,
    time: RationalTime,
) -> Result<MotionFrame, MotionEvaluationError> {
    let validation = validate_scene(scene);
    if !validation.ok {
        return Err(MotionEvaluationError::InvalidScene(validation));
    }
    if time.is_negative() || time >= scene.duration {
        return Err(MotionEvaluationError::TimeOutOfRange);
    }

    let mut instructions = Vec::new();
    let mut pending: Vec<(&MotionNode, usize)> =
        scene.nodes.iter().rev().map(|node| (node, 0)).collect();
    while let Some((node, depth)) = pending.pop() {
        instructions.push(resolve_node(scene, node, depth, time));
        if let Some(children) = &node.children {
            pending.extend(children.iter().rev().map(|child| (child, depth + 1)));
        }
    }

    if let Some(camera) = &scene.camera {
        apply_camera(&mut instructions, camera, time, scene.canvas);
    }

    Ok(MotionFrame {
        time,
        canvas: scene.canvas,
        instructions,
    })
}

/// Evaluates a scene at one exact time into a target canvas.
///
/// The scene's own canvas is its authored coordinate space. When a project asks
/// for a different output resolution, the instructions are scaled into the target
/// canvas BEFORE rasterisation so the frame is drawn at its final size once —
/// never rendered larger and downscaled afterwards. Motion, keyframe timing and
/// the camera are evaluated first and scaled afterwards, so scaling changes only
/// the pixels per unit and not the animation.
pub fn evaluate_scene_on_canvas(
    scene: &MotionScene,
    time: RationalTime,
    canvas: MotionCanvas,
) -> Result<MotionFrame, MotionEvaluationError> {
    let mut frame = evaluate_scene(scene, time)?;
    scale_motion_frame_to_canvas(&mut frame, canvas);
    Ok(frame)
}

/// Scales an evaluated frame's geometry from its current canvas to `canvas`.
pub fn scale_motion_frame_to_canvas(frame: &mut MotionFrame, canvas: MotionCanvas) {
    if frame.canvas == canvas || frame.canvas.width == 0 || frame.canvas.height == 0 {
        return;
    }
    let scale_x = f64::from(canvas.width) / f64::from(frame.canvas.width);
    let scale_y = f64::from(canvas.height) / f64::from(frame.canvas.height);
    let uniform = (scale_x * scale_y).sqrt();
    let map = |point: MotionPoint| MotionPoint {
        x: point.x * scale_x,
        y: point.y * scale_y,
    };
    for instruction in &mut frame.instructions {
        instruction.position = map(instruction.position);
        instruction.end = instruction.end.map(map);
        if let Some(size) = &mut instruction.size {
            size.width *= scale_x;
            size.height *= scale_y;
        }
        if let Some(font_size) = &mut instruction.font_size {
            *font_size *= scale_y;
        }
        instruction.stroke_width *= uniform;
        if let Some(letter_spacing) = &mut instruction.letter_spacing {
            *letter_spacing *= scale_x;
        }
        if let Some(radius) = &mut instruction.corner_radius {
            *radius *= uniform;
        }
        if let Some(path) = &mut instruction.path {
            for segment in &mut path.segments {
                match segment {
                    MotionPathSegment::MoveTo { x, y } | MotionPathSegment::LineTo { x, y } => {
                        *x *= scale_x;
                        *y *= scale_y;
                    }
                    MotionPathSegment::QuadTo { cx, cy, x, y } => {
                        *cx *= scale_x;
                        *cy *= scale_y;
                        *x *= scale_x;
                        *y *= scale_y;
                    }
                    MotionPathSegment::CubicTo {
                        c1x,
                        c1y,
                        c2x,
                        c2y,
                        x,
                        y,
                    } => {
                        *c1x *= scale_x;
                        *c1y *= scale_y;
                        *c2x *= scale_x;
                        *c2y *= scale_y;
                        *x *= scale_x;
                        *y *= scale_y;
                    }
                    MotionPathSegment::Close => {}
                }
            }
        }
    }
    frame.canvas = canvas;
}

/// The sentence a malformed easing curve is refused with. One string, so the
/// animation, a keyframe's segment and the camera cannot drift apart in wording.
const EASING_CURVE_RULE: &str =
    "an easing curve needs four finite numbers with both x components between 0 and 1";

/// Whether a curve is a function of time: finite, with both x components inside
/// `0..=1`. The y components are free, which is what an overshoot needs.
fn easing_curve_is_valid(curve: [f64; 4]) -> bool {
    curve.iter().all(|value| value.is_finite())
        && (0.0..=1.0).contains(&curve[0])
        && (0.0..=1.0).contains(&curve[2])
}

fn validate_camera(scene: &MotionScene, errors: &mut Vec<MotionDiagnostic>) {
    let Some(camera) = &scene.camera else {
        return;
    };
    if camera
        .easing_curve
        .is_some_and(|curve| !easing_curve_is_valid(curve))
    {
        errors.push(MotionDiagnostic::new(
            "MOTION_INVALID_EASING_CURVE",
            "/camera/easing_curve",
            EASING_CURVE_RULE,
        ));
    }
    if camera.keyframes.len() > MAX_MOTION_KEYFRAMES {
        errors.push(MotionDiagnostic::new(
            "MOTION_TOO_MANY_CAMERA_KEYS",
            "/camera/keyframes",
            format!("a camera may hold at most {MAX_MOTION_KEYFRAMES} keys"),
        ));
    }
    let mut previous: Option<RationalTime> = None;
    for (index, key) in camera.keyframes.iter().enumerate() {
        let path = format!("/camera/keyframes/{index}");
        if key.at.is_negative() || key.at > scene.duration {
            errors.push(MotionDiagnostic::new(
                "MOTION_CAMERA_KEY_OUT_OF_RANGE",
                &path,
                "camera key times must be inside the scene duration",
            ));
        }
        if let Some(previous) = previous
            && key.at < previous
        {
            errors.push(MotionDiagnostic::new(
                "MOTION_CAMERA_KEYS_UNSORTED",
                &path,
                "camera keys must be in ascending time order",
            ));
        }
        previous = Some(key.at);
        if !key.pan_x.is_finite()
            || !key.pan_y.is_finite()
            || key.pan_x.abs() > 100_000.0
            || key.pan_y.abs() > 100_000.0
        {
            errors.push(MotionDiagnostic::new(
                "MOTION_CAMERA_PAN_INVALID",
                format!("{path}/pan_x"),
                "camera pan must be finite and within bounds",
            ));
        }
        if !key.zoom.is_finite() || !(0.25..=4.0).contains(&key.zoom) {
            errors.push(MotionDiagnostic::new(
                "MOTION_CAMERA_ZOOM_INVALID",
                format!("{path}/zoom"),
                "camera zoom must be between 0.25 and 4",
            ));
        }
        if !key.rotation_degrees.is_finite() || key.rotation_degrees.abs() > 360.0 {
            errors.push(MotionDiagnostic::new(
                "MOTION_CAMERA_ROTATION_INVALID",
                format!("{path}/rotation_degrees"),
                "camera rotation must be within ±360 degrees",
            ));
        }
    }
}

#[derive(Clone, Copy)]
struct CameraState {
    pan_x: f64,
    pan_y: f64,
    zoom: f64,
    rotation_degrees: f64,
}

fn sample_camera(camera: &MotionCamera, time: RationalTime) -> CameraState {
    let identity = CameraState {
        pan_x: 0.0,
        pan_y: 0.0,
        zoom: 1.0,
        rotation_degrees: 0.0,
    };
    let Some(first) = camera.keyframes.first() else {
        return identity;
    };
    let sample = |property: fn(&MotionCameraKeyframe) -> f64| -> f64 {
        if time <= first.at {
            return property(first);
        }
        let Some(last) = camera.keyframes.last() else {
            return property(first);
        };
        if time >= last.at {
            return property(last);
        }
        for pair in camera.keyframes.windows(2) {
            let [start, end] = pair else {
                continue;
            };
            if time >= start.at && time <= end.at {
                let span = end.at.checked_sub(start.at).unwrap_or(RationalTime::ZERO);
                let offset = time.checked_sub(start.at).unwrap_or(RationalTime::ZERO);
                let progress = ratio(offset, span);
                let eased = match camera.easing_curve {
                    Some(curve) => ease_curve(curve, progress),
                    None => ease(camera.easing, progress),
                };
                return property(start) + (property(end) - property(start)) * eased;
            }
        }
        property(last)
    };
    CameraState {
        pan_x: sample(|key| key.pan_x),
        pan_y: sample(|key| key.pan_y),
        zoom: sample(|key| key.zoom),
        rotation_degrees: sample(|key| key.rotation_degrees),
    }
}

fn apply_camera(
    instructions: &mut [MotionInstruction],
    camera: &MotionCamera,
    time: RationalTime,
    canvas: MotionCanvas,
) {
    let state = sample_camera(camera, time);
    if state.pan_x.abs() < f64::EPSILON
        && state.pan_y.abs() < f64::EPSILON
        && (state.zoom - 1.0).abs() < f64::EPSILON
        && state.rotation_degrees.abs() < f64::EPSILON
    {
        return;
    }
    let center_x = canvas.width as f64 / 2.0;
    let center_y = canvas.height as f64 / 2.0;
    let radians = state.rotation_degrees.to_radians();
    let (sin, cos) = radians.sin_cos();
    let map = |point: MotionPoint| -> MotionPoint {
        let dx = (point.x - center_x) * state.zoom + state.pan_x;
        let dy = (point.y - center_y) * state.zoom + state.pan_y;
        MotionPoint {
            x: center_x + dx * cos - dy * sin,
            y: center_y + dx * sin + dy * cos,
        }
    };
    for instruction in instructions {
        instruction.position = map(instruction.position);
        instruction.end = instruction.end.map(map);
        if let Some(size) = &mut instruction.size {
            size.width *= state.zoom;
            size.height *= state.zoom;
        }
        if let Some(font_size) = &mut instruction.font_size {
            *font_size *= state.zoom;
        }
        instruction.stroke_width *= state.zoom;
        instruction.rotation_degrees += state.rotation_degrees;
    }
}

fn resolve_node(
    scene: &MotionScene,
    node: &MotionNode,
    depth: usize,
    time: RationalTime,
) -> MotionInstruction {
    let mut position = node.position.unwrap_or(MotionPoint { x: 0.0, y: 0.0 });
    let mut size = node.size;
    let mut opacity = node.opacity.unwrap_or(1.0);
    let mut rotation_degrees = node.rotation_degrees.unwrap_or(0.0);
    let mut scale = 1.0;

    for animation in scene
        .animations
        .iter()
        .filter(|animation| animation.node_id == node.node_id)
    {
        let Some(value) = sample_animation(animation, time) else {
            continue;
        };
        match animation.property {
            MotionProperty::TranslationX => position.x += value,
            MotionProperty::TranslationY => position.y += value,
            MotionProperty::Scale => scale *= value,
            MotionProperty::Rotation => rotation_degrees += value,
            MotionProperty::Opacity => opacity = value,
            MotionProperty::Width => {
                let mut resolved = size.unwrap_or(MotionSize {
                    width: value,
                    height: 0.0,
                });
                resolved.width = value;
                size = Some(resolved);
            }
            MotionProperty::Height => {
                let mut resolved = size.unwrap_or(MotionSize {
                    width: 0.0,
                    height: value,
                });
                resolved.height = value;
                size = Some(resolved);
            }
        }
    }

    if let Some(resolved) = size {
        size = Some(MotionSize {
            width: resolved.width * scale,
            height: resolved.height * scale,
        });
    }
    // Scale applies to whatever the node draws: a text node's type size as well as a
    // shape's geometry, so the property does not silently do nothing on text.
    let font_size = node.font_size.map(|size| size * scale);

    // Which frame of a sequence this node draws. Resolved HERE, from the scene time and
    // the asset's own rate, so the rasteriser never has to know what time it is.
    let frame_index = node.asset_id.as_ref().and_then(|asset_id| {
        let asset = scene
            .assets
            .iter()
            .find(|asset| &asset.asset_id == asset_id)?;
        asset.frames.as_ref().map(|frames| frames.index_at(time))
    });

    MotionInstruction {
        node_id: node.node_id.clone(),
        kind: node.kind,
        depth,
        position,
        size,
        end: node.end,
        fill: node.fill,
        stroke: node.stroke,
        stroke_width: node.stroke_width.unwrap_or(0.0),
        opacity: opacity.clamp(0.0, 1.0),
        rotation_degrees,
        scale,
        text: node.text.clone(),
        font_size,
        asset_id: node.asset_id.clone(),
        spans: node.spans.clone().unwrap_or_default(),
        font: node.font,
        font_weight: node.font_weight,
        text_align: node.text_align,
        line_height: node.line_height,
        letter_spacing: node.letter_spacing,
        corner_radius: node.corner_radius,
        gradient: node.gradient,
        path: node.path.clone(),
        frame_index,
    }
}

/// The animated value of one property at `time`.
///
/// Before the first keyframe the first value holds, and after the last the last
/// value holds, so a track is total over the scene. Interpolation is exact rational
/// arithmetic for the time ratio and the easing curve is a locked set, which is what
/// makes the result reproducible rather than merely close.
pub fn sample_animation(animation: &MotionAnimation, time: RationalTime) -> Option<f64> {
    let first = animation.keyframes.first()?;
    if time <= first.at {
        return Some(first.value);
    }
    let last = animation.keyframes.last()?;
    if time >= last.at {
        return Some(last.value);
    }
    for pair in animation.keyframes.windows(2) {
        let [start, end] = pair else {
            continue;
        };
        if time >= start.at && time <= end.at {
            let span = end.at.checked_sub(start.at).ok()?;
            let offset = time.checked_sub(start.at).ok()?;
            let progress = ratio(offset, span);
            // A segment's own easing wins over the track's: a keyframe carries the
            // curve that governs the span STARTING at it, which is how a Lottie
            // keyframe stores its curve. Absent keys fall back to the animation's,
            // so a version 5 document keeps exactly the curve it always had.
            let curve = start.easing_curve.or(animation.easing_curve);
            let named = start.easing.unwrap_or(animation.easing);
            let eased = match curve {
                Some(curve) => ease_curve(curve, progress),
                None => ease(named, progress),
            };
            return Some(start.value + (end.value - start.value) * eased);
        }
    }
    Some(last.value)
}

/// `offset / span` as an `f64`, computed through the exact rationals rather than
/// through floating-point seconds, so two hosts agree on the same frame.
fn ratio(offset: RationalTime, span: RationalTime) -> f64 {
    if span.is_zero() {
        return 0.0;
    }
    let numerator = offset.numerator() as f64 * span.denominator() as f64;
    let denominator = offset.denominator() as f64 * span.numerator() as f64;
    if denominator == 0.0 {
        return 0.0;
    }
    (numerator / denominator).clamp(0.0, 1.0)
}

/// The locked easing set, applied to a `0..=1` progress.
/// Solves a cubic Bézier easing curve at `progress`.
///
/// The curve's x components are constrained by validation to `0..=1`, so x(t)
/// is monotonic and a bisection on `t` is exact enough and deterministic — two
/// hosts stepping the same frame get the same value, which a Newton iteration
/// with a data-dependent iteration count would not guarantee.
pub fn ease_curve(curve: [f64; 4], progress: f64) -> f64 {
    let progress = progress.clamp(0.0, 1.0);
    if progress <= 0.0 {
        return 0.0;
    }
    if progress >= 1.0 {
        return 1.0;
    }
    let [p1x, p1y, p2x, p2y] = curve;
    let bezier = |first: f64, second: f64, t: f64| {
        let inverse = 1.0 - t;
        3.0 * inverse * inverse * t * first + 3.0 * inverse * t * t * second + t * t * t
    };
    let (mut low, mut high) = (0.0_f64, 1.0_f64);
    for _ in 0..60 {
        let middle = 0.5 * (low + high);
        if bezier(p1x, p2x, middle) < progress {
            low = middle;
        } else {
            high = middle;
        }
    }
    bezier(p1y, p2y, 0.5 * (low + high))
}

pub fn ease(easing: MotionEasing, progress: f64) -> f64 {
    let progress = progress.clamp(0.0, 1.0);
    match easing {
        // The exact end of the segment is the first instant the new value holds,
        // which is what "hold until then" means; every instant before it, including
        // progress 0.999, is still the start value.
        MotionEasing::Hold => {
            if progress >= 1.0 {
                1.0
            } else {
                0.0
            }
        }
        MotionEasing::Linear => progress,
        MotionEasing::EaseIn => progress * progress,
        MotionEasing::EaseOut => 1.0 - (1.0 - progress) * (1.0 - progress),
        MotionEasing::EaseInOut => {
            if progress < 0.5 {
                2.0 * progress * progress
            } else {
                1.0 - 2.0 * (1.0 - progress) * (1.0 - progress)
            }
        }
        // Overshoot: the value passes the target and settles back.
        MotionEasing::EaseOutBack => {
            const C1: f64 = 1.701_58;
            const C3: f64 = C1 + 1.0;
            let shifted = progress - 1.0;
            1.0 + C3 * shifted * shifted * shifted + C1 * shifted * shifted
        }
        // Bounce: three decaying arcs instead of one curve.
        MotionEasing::EaseOutBounce => {
            const N1: f64 = 7.5625;
            const D1: f64 = 2.75;
            if progress < 1.0 / D1 {
                N1 * progress * progress
            } else if progress < 2.0 / D1 {
                let shifted = progress - 1.5 / D1;
                N1 * shifted * shifted + 0.75
            } else if progress < 2.5 / D1 {
                let shifted = progress - 2.25 / D1;
                N1 * shifted * shifted + 0.9375
            } else {
                let shifted = progress - 2.625 / D1;
                N1 * shifted * shifted + 0.984_375
            }
        }
    }
}

#[cfg(test)]
mod sequence_asset_tests {
    use super::*;

    /// A minimal image node: `MotionNode` has no `Default`, deliberately — every field
    /// has a meaning for some kind and a default would invite writing one that means
    /// nothing.
    fn image_node() -> MotionNode {
        MotionNode {
            node_id: "pic".to_owned(),
            kind: MotionNodeKind::Image,
            children: None,
            text: None,
            position: None,
            size: Some(MotionSize {
                width: 64.0,
                height: 64.0,
            }),
            end: None,
            fill: None,
            stroke: None,
            stroke_width: None,
            font_size: None,
            asset_id: None,
            opacity: None,
            rotation_degrees: None,
            spans: None,
            font: None,
            font_weight: None,
            text_align: None,
            line_height: None,
            letter_spacing: None,
            corner_radius: None,
            gradient: None,
            path: None,
        }
    }

    fn frames() -> MotionAssetFrames {
        MotionAssetFrames {
            count: 6,
            frame_rate_numerator: 30,
            frame_rate_denominator: 1,
            pattern: "frame-%04d.png".to_owned(),
        }
    }

    #[test]
    fn a_pattern_needs_exactly_one_conversion() {
        assert!(MotionAssetFrames::pattern_is_one_conversion(
            "frame-%04d.png"
        ));
        assert!(
            !MotionAssetFrames::pattern_is_one_conversion("%d.png"),
            "a conversion with no width would make frame 0 and frame 00 the same name, \
             so the pattern must state how wide the index is"
        );
        assert!(MotionAssetFrames::pattern_is_one_conversion("%01d.png"));
        assert!(!MotionAssetFrames::pattern_is_one_conversion("frame.png"));
        assert!(
            !MotionAssetFrames::pattern_is_one_conversion("%04d-%04d.png"),
            "two conversions make the frame at a time ambiguous"
        );
        assert!(
            !MotionAssetFrames::pattern_is_one_conversion("%04x.png"),
            "only a decimal conversion names a frame"
        );
        assert!(
            MotionAssetFrames::pattern_is_one_conversion("100%%-%02d.png"),
            "an escaped percent is a literal, not a conversion"
        );
    }

    #[test]
    fn a_frame_name_has_the_width_the_pattern_asked_for() {
        assert_eq!(frames().file_name(0), "frame-0000.png");
        assert_eq!(frames().file_name(5), "frame-0005.png");
    }

    #[test]
    fn an_index_past_the_end_holds_the_last_frame() {
        // Clamped rather than refused: a scene may be longer than the animation it
        // embeds, and a tail that draws nothing is worse than a tail that holds.
        assert_eq!(frames().file_name(99), "frame-0005.png");
    }

    #[test]
    fn a_time_selects_the_frame_its_rate_implies() {
        let frames = frames();
        assert_eq!(frames.index_at(RationalTime::new(0, 1).unwrap()), 0);
        // 1/30 s is frame 1 at 30 fps.
        assert_eq!(frames.index_at(RationalTime::new(1, 30).unwrap()), 1);
        assert_eq!(frames.index_at(RationalTime::new(5, 30).unwrap()), 5);
        // Past the end stays on the last frame.
        assert_eq!(frames.index_at(RationalTime::new(10, 1).unwrap()), 5);
        // A negative time is the first frame, never an underflow.
        assert_eq!(frames.index_at(RationalTime::new(-1, 30).unwrap()), 0);
    }

    #[test]
    fn a_sequence_with_no_frames_is_refused() {
        // A sequence of zero frames would make `file_name` clamp to a negative index and
        // `index_at` answer 0 for a folder that holds nothing, so the refusal has to
        // happen before either can be asked.
        let mut scene = MotionScene {
            format: MOTION_SCENE_FORMAT.to_owned(),
            schema_version: MOTION_SCENE_SCHEMA_VERSION,
            scene_id: "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f".to_owned(),
            name: "Sequence".to_owned(),
            duration: RationalTime::new(4, 1).unwrap(),
            canvas: MotionCanvas {
                width: 1920,
                height: 1080,
            },
            assets: Vec::new(),
            nodes: Vec::new(),
            animations: Vec::new(),
            camera: None,
        };
        scene.assets.push(MotionAsset {
            asset_id: "anim".to_owned(),
            sha256: None,
            path: "frames".to_owned(),
            frames: Some(MotionAssetFrames {
                count: 0,
                ..frames()
            }),
        });
        let validation = validate_scene(&scene);
        assert!(
            validation
                .errors
                .iter()
                .any(|error| error.code == "MOTION_INVALID_SEQUENCE_COUNT"),
            "an empty sequence is refused: {:?}",
            validation.errors
        );
    }

    #[test]
    fn a_scene_that_names_six_hundred_and_one_frames_is_refused() {
        let mut scene = MotionScene {
            format: MOTION_SCENE_FORMAT.to_owned(),
            schema_version: MOTION_SCENE_SCHEMA_VERSION,
            scene_id: "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f".to_owned(),
            name: "Sequence".to_owned(),
            duration: RationalTime::new(4, 1).unwrap(),
            canvas: MotionCanvas {
                width: 1920,
                height: 1080,
            },
            assets: Vec::new(),
            nodes: Vec::new(),
            animations: Vec::new(),
            camera: None,
        };
        scene.assets.push(MotionAsset {
            asset_id: "anim".to_owned(),
            sha256: None,
            path: "frames".to_owned(),
            frames: Some(MotionAssetFrames {
                count: MAX_MOTION_SEQUENCE_FRAMES + 1,
                ..frames()
            }),
        });
        let validation = validate_scene(&scene);
        assert!(
            validation
                .errors
                .iter()
                .any(|error| error.code == "MOTION_SEQUENCE_TOO_LONG"),
            "a sequence past the bound is refused: {:?}",
            validation.errors
        );
    }

    #[test]
    fn a_pattern_a_renderer_could_not_read_is_refused() {
        let mut scene = MotionScene {
            format: MOTION_SCENE_FORMAT.to_owned(),
            schema_version: MOTION_SCENE_SCHEMA_VERSION,
            scene_id: "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f".to_owned(),
            name: "Sequence".to_owned(),
            duration: RationalTime::new(4, 1).unwrap(),
            canvas: MotionCanvas {
                width: 1920,
                height: 1080,
            },
            assets: Vec::new(),
            nodes: Vec::new(),
            animations: Vec::new(),
            camera: None,
        };
        scene.assets.push(MotionAsset {
            asset_id: "anim".to_owned(),
            sha256: None,
            path: "frames".to_owned(),
            frames: Some(MotionAssetFrames {
                pattern: "frame.png".to_owned(),
                ..frames()
            }),
        });
        let validation = validate_scene(&scene);
        assert!(
            validation
                .errors
                .iter()
                .any(|error| error.code == "MOTION_INVALID_SEQUENCE_PATTERN"),
            "a pattern with no conversion is refused: {:?}",
            validation.errors
        );
    }

    #[test]
    fn a_frame_index_reaches_the_instruction_the_rasteriser_reads() {
        let mut scene = MotionScene {
            format: MOTION_SCENE_FORMAT.to_owned(),
            schema_version: MOTION_SCENE_SCHEMA_VERSION,
            scene_id: "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f".to_owned(),
            name: "Sequence".to_owned(),
            duration: RationalTime::new(4, 1).unwrap(),
            canvas: MotionCanvas {
                width: 1920,
                height: 1080,
            },
            assets: Vec::new(),
            nodes: Vec::new(),
            animations: Vec::new(),
            camera: None,
        };
        scene.assets.push(MotionAsset {
            asset_id: "anim".to_owned(),
            sha256: None,
            path: "frames".to_owned(),
            frames: Some(frames()),
        });
        scene.nodes.push(crate::MotionNode {
            node_id: "pic".to_owned(),
            kind: MotionNodeKind::Image,
            asset_id: Some("anim".to_owned()),
            ..image_node()
        });
        let frame =
            evaluate_scene(&scene, RationalTime::new(2, 30).unwrap()).expect("the scene evaluates");
        let instruction = frame
            .instructions
            .iter()
            .find(|instruction| instruction.node_id == "pic")
            .expect("the image node is drawn");
        assert_eq!(
            instruction.frame_index,
            Some(2),
            "2/30 s at 30 fps is frame 2, resolved here rather than by the rasteriser"
        );
    }

    #[test]
    fn a_still_asset_carries_no_frame_index() {
        let mut scene = MotionScene {
            format: MOTION_SCENE_FORMAT.to_owned(),
            schema_version: MOTION_SCENE_SCHEMA_VERSION,
            scene_id: "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f".to_owned(),
            name: "Still".to_owned(),
            duration: RationalTime::new(4, 1).unwrap(),
            canvas: MotionCanvas {
                width: 1920,
                height: 1080,
            },
            assets: Vec::new(),
            nodes: Vec::new(),
            animations: Vec::new(),
            camera: None,
        };
        scene.assets.push(MotionAsset {
            asset_id: "still".to_owned(),
            sha256: None,
            path: "logo.png".to_owned(),
            frames: None,
        });
        scene.nodes.push(crate::MotionNode {
            node_id: "pic".to_owned(),
            kind: MotionNodeKind::Image,
            asset_id: Some("still".to_owned()),
            ..image_node()
        });
        let frame =
            evaluate_scene(&scene, RationalTime::new(2, 30).unwrap()).expect("the scene evaluates");
        let instruction = frame
            .instructions
            .iter()
            .find(|instruction| instruction.node_id == "pic")
            .expect("the image node is drawn");
        assert_eq!(instruction.frame_index, None, "a still has no frame index");
    }
}
