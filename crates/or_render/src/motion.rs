//! Rasterises an evaluated MotionScene frame into one RGBA layer.
//!
//! This is the vector-to-pixel step ADR 0007's canonical path needs between
//! `evaluate` and the shared compositor. It is a *layer producer*, not a second
//! compositor: it returns an RGBA buffer that the existing `or_render` spine
//! composites like any decoded frame, so blending, effects and encoding stay in one
//! place.
//!
//! It reads no file itself. The caller decodes image assets and passes them by
//! identity; an image node whose asset is absent draws a visible placeholder, where
//! silently drawing nothing would look like a working scene with a missing picture.
//!
//! The coordinate space is canvas pixels with the origin at the top left, x to the
//! right and y down, matching the RGBA buffer's own layout.

use crate::motion_image::{MotionImage, draw_motion_image};
use or_core::{
    FontIdentity, TextAlignment, TextColor, TextFormatting, TextVerticalAnchor, TextWeight,
};
use or_motion::{
    MotionCanvas, MotionColor, MotionFontFamily, MotionFrame, MotionInstruction, MotionNodeKind,
    MotionScene, MotionTextAlignment, MotionTextWeight, evaluate_scene_on_canvas,
};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;

/// The largest canvas this rasterises, in pixels. The text layer bound is the same
/// order of magnitude; a scene is authored content, not media.
pub const MAX_MOTION_CANVAS_PIXELS: u32 = 16_384 * 16_384;

/// The most worker threads one sequence uses, however many cores the host reports.
/// Leaving headroom keeps the visiting thread — the encoder — and the UI responsive,
/// while a wide host is allowed to fill more than a narrow eight-core budget; the
/// in-flight byte budget still bounds how much work may run ahead of the encoder.
const MAX_RASTER_WORKERS: usize = 16;

/// The most finished-canvas bytes that may wait ahead of the visitor. Bounded so a
/// large canvas cannot stack gigabytes of frames between the workers and the encode.
const MAX_IN_FLIGHT_BYTES: usize = 192 * 1024 * 1024;

/// The default stroke width for an arrow that names none.
const DEFAULT_ARROW_WIDTH: f64 = 2.0;

/// Why a frame could not be rasterised.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MotionRasterError {
    /// The canvas is empty or larger than [`MAX_MOTION_CANVAS_PIXELS`].
    InvalidCanvas,
    /// A text node's font size is outside what the bundled rasteriser accepts.
    InvalidTextSize,
}

impl MotionRasterError {
    pub fn code(self) -> &'static str {
        match self {
            Self::InvalidCanvas => "MOTION_INVALID_CANVAS",
            Self::InvalidTextSize => "MOTION_INVALID_TEXT_SIZE",
        }
    }
}

/// One RGBA canvas: `width * height * 4` bytes, straight (non-premultiplied) alpha.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RasterizedMotionFrame {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl RasterizedMotionFrame {
    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// The RGBA value at a pixel, or `None` outside the canvas.
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let offset = ((y as usize * self.width as usize) + x as usize) * 4;
        self.pixels
            .get(offset..offset + 4)
            .map(|pixel| [pixel[0], pixel[1], pixel[2], pixel[3]])
    }
}

/// Rasterises every instruction in a frame, in document order, onto a transparent
/// canvas. A later instruction paints over an earlier one, which is what document
/// order means for a scene.
pub fn rasterize_motion_frame(
    frame: &MotionFrame,
) -> Result<RasterizedMotionFrame, MotionRasterError> {
    rasterize_motion_frame_with_images(frame, &BTreeMap::new())
}

/// Rasterises with decoded image assets keyed by asset id.
///
/// An image node whose asset is absent still draws the visible placeholder, so a
/// missing file is a diagnostic rather than a silent hole.
pub fn rasterize_motion_frame_with_images(
    frame: &MotionFrame,
    images: &BTreeMap<String, MotionImage>,
) -> Result<RasterizedMotionFrame, MotionRasterError> {
    let mut text = TextRasterizer::new();
    rasterize_with(frame, images, &mut text)
}

/// Rasterises with a caller-owned text engine.
///
/// [`rasterize_motion_frame_with_images`] builds a `TextRasterizer` per call, which
/// parses the eight bundled faces. That is the right trade for a one-off still and
/// the wrong one for a sequence of frames or for a measurement lane that wants to
/// time the rasteriser rather than the font database. A caller that already holds
/// an engine passes it here; the pixels are identical either way, because the
/// engine carries no cross-frame state beyond its glyph cache.
pub fn rasterize_motion_frame_with_text(
    frame: &MotionFrame,
    images: &BTreeMap<String, MotionImage>,
    text: &mut TextRasterizer,
) -> Result<RasterizedMotionFrame, MotionRasterError> {
    rasterize_with(frame, images, text)
}

/// Rasterises a frame and reports where each node's ink landed.
///
/// The pixels are identical to [`rasterize_motion_frame`]; the extra answer is the
/// box each node actually covered, which is what a scene audit needs. An authoring
/// tool can then say "this label leaves the frame" or "this block sits in the
/// subtitle band" without decoding a PNG and guessing thresholds.
pub fn rasterize_motion_frame_with_ink(
    frame: &MotionFrame,
    images: &BTreeMap<String, MotionImage>,
) -> Result<(RasterizedMotionFrame, BTreeMap<String, InkExtent>), MotionRasterError> {
    let mut text = TextRasterizer::new();
    rasterize_with_ink(frame, images, &mut text)
}

/// Rasterises one frame with a caller-owned text engine.
///
/// A sequence keeps one engine per worker, so the bundled font database is loaded
/// once per worker instead of once per frame. The pixels do not depend on which
/// engine drew them: shaping and glyph coverage come from the bundled faces and the
/// scene, and the engine carries no cross-frame state beyond its glyph cache.
fn rasterize_with(
    frame: &MotionFrame,
    images: &BTreeMap<String, MotionImage>,
    text: &mut TextRasterizer,
) -> Result<RasterizedMotionFrame, MotionRasterError> {
    // The ordinary path asks for no ink, so it does not pay for the question: the
    // canvas keeps no map and `blend` skips the attribution branch entirely.
    let (frame, _ink) = rasterize_impl(frame, images, text, false)?;
    Ok(frame)
}

fn rasterize_with_ink(
    frame: &MotionFrame,
    images: &BTreeMap<String, MotionImage>,
    text: &mut TextRasterizer,
) -> Result<(RasterizedMotionFrame, BTreeMap<String, InkExtent>), MotionRasterError> {
    rasterize_impl(frame, images, text, true)
}

fn rasterize_impl(
    frame: &MotionFrame,
    images: &BTreeMap<String, MotionImage>,
    text: &mut TextRasterizer,
    wants_ink: bool,
) -> Result<(RasterizedMotionFrame, BTreeMap<String, InkExtent>), MotionRasterError> {
    let width = frame.canvas.width;
    let height = frame.canvas.height;
    if width == 0 || height == 0 || width.saturating_mul(height) > MAX_MOTION_CANVAS_PIXELS {
        return Err(MotionRasterError::InvalidCanvas);
    }
    let byte_len = width as usize * height as usize * 4;
    crate::trace::count("motion_canvas_alloc", 1);
    crate::trace::sample("motion_canvas_bytes", byte_len as f64);
    let mut canvas = Canvas {
        width,
        height,
        pixels: vec![0; byte_len],
        ink: wants_ink.then(BTreeMap::new),
        drawing: None,
    };
    for instruction in &frame.instructions {
        // Only a node that draws its own pixels is attributed; a group is a
        // container, and charging its children's ink to it would report a box the
        // author cannot act on. The box is accumulated in the canvas and written
        // into the map once, when the instruction is finished.
        canvas.drawing = wants_ink.then(InkExtent::default);
        draw_instruction(&mut canvas, text, instruction, images)?;
        if let (Some(extent), Some(ink)) = (canvas.drawing.take(), canvas.ink.as_mut()) {
            // A node that drew nothing anywhere keeps no entry, which is what the
            // per-pixel path produced: it only ever created an entry on a draw.
            if extent.bounds().is_some() {
                ink.insert(instruction.node_id.clone(), extent);
            }
        }
    }
    let ink = canvas.ink.take().unwrap_or_default();
    Ok((
        RasterizedMotionFrame {
            width,
            height,
            pixels: canvas.pixels,
        },
        ink,
    ))
}

use crate::text::{RenderScale, TextRasterizer};

pub(crate) struct Canvas {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    /// Set when the caller wants to know where each node's ink landed. `None`
    /// for a plain render, so the ordinary path pays nothing for the question.
    ink: Option<BTreeMap<String, InkExtent>>,
    /// The box the node currently being drawn has covered so far.
    ///
    /// Kept as one plain value for the duration of an instruction rather than
    /// looked up per pixel. It used to be `ink.entry(node.clone())` inside
    /// `blend`, which cloned a `String` and walked a `BTreeMap` **once per
    /// blended pixel** — on a 1080p frame of full-bleed cards that is millions of
    /// allocations per frame and it was the single largest cost in rasterising a
    /// real explainer. The box is written back to `ink` when the instruction
    /// finishes, so the reported extents are identical.
    drawing: Option<InkExtent>,
}

impl Canvas {
    pub(crate) fn height_pixels(&self) -> u32 {
        self.height
    }

    /// Source-over blend of one straight-alpha colour onto the canvas.
    pub(crate) fn blend(&mut self, x: i64, y: i64, color: [f64; 4]) {
        let source_alpha = color[3].clamp(0.0, 1.0);
        if source_alpha <= 0.0 {
            return;
        }
        let inside = x >= 0 && y >= 0 && x < self.width as i64 && y < self.height as i64;
        // Recorded before the bounds check, so ink that falls outside the canvas
        // is described instead of silently dropped.
        if let Some(ink) = self.drawing.as_mut() {
            ink.grow(x, y, inside);
        }
        if !inside {
            return;
        }
        let offset = ((y as usize * self.width as usize) + x as usize) * 4;
        let destination = &mut self.pixels[offset..offset + 4];
        let destination_alpha = destination[3] as f64 / 255.0;
        let out_alpha = source_alpha + destination_alpha * (1.0 - source_alpha);
        if out_alpha <= 0.0 {
            destination.copy_from_slice(&[0, 0, 0, 0]);
            return;
        }
        for channel in 0..3 {
            let source = color[channel].clamp(0.0, 1.0);
            let existing = destination[channel] as f64 / 255.0;
            let blended = (source * source_alpha
                + existing * destination_alpha * (1.0 - source_alpha))
                / out_alpha;
            destination[channel] = (blended * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        destination[3] = (out_alpha * 255.0).round().clamp(0.0, 255.0) as u8;
    }

    /// A blend of a colour onto a destination pixel that is known to be inside
    /// the canvas, with the ink bookkeeping left to the caller.
    ///
    /// The scan loops test the bounds themselves — they have to, to skip a shape
    /// that reaches past an edge — so going through [`Self::blend`] repeated that
    /// comparison for every pixel and re-derived the offset from the coordinates.
    #[inline]
    fn blend_inside(&mut self, offset: usize, color: [f64; 4]) {
        let source_alpha = color[3].clamp(0.0, 1.0);
        let destination = &mut self.pixels[offset..offset + 4];
        // An opaque source is the overwhelmingly common case — a card, a
        // full-bleed background — and it is exactly a store: the source-over
        // formula with `source_alpha = 1` reduces to `out = source` for every
        // channel and for alpha, with no division and no rounding. It cannot move
        // a stored pixel, because `round(x/255*255) == x` for every `u8`.
        if source_alpha >= 1.0 {
            destination[0] = (color[0].clamp(0.0, 1.0) * 255.0).round() as u8;
            destination[1] = (color[1].clamp(0.0, 1.0) * 255.0).round() as u8;
            destination[2] = (color[2].clamp(0.0, 1.0) * 255.0).round() as u8;
            destination[3] = 255;
            return;
        }
        let destination_alpha = destination[3] as f64 / 255.0;
        let out_alpha = source_alpha + destination_alpha * (1.0 - source_alpha);
        if out_alpha <= 0.0 {
            destination.copy_from_slice(&[0, 0, 0, 0]);
            return;
        }
        for channel in 0..3 {
            let source = color[channel].clamp(0.0, 1.0);
            let existing = destination[channel] as f64 / 255.0;
            let blended = (source * source_alpha
                + existing * destination_alpha * (1.0 - source_alpha))
                / out_alpha;
            destination[channel] = (blended * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        destination[3] = (out_alpha * 255.0).round().clamp(0.0, 255.0) as u8;
    }
}

/// The axis-aligned box a node's ink actually covered, in canvas pixels.
///
/// This is the answer a scene author needs and an evaluated node box cannot give:
/// the box a text node declares is a character-count estimate, so "does this
/// title collide with that label" or "is anything in the subtitle band" cannot be
/// answered from it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InkExtent {
    /// Canvas pixels, signed: a node can reach past an edge, and where it lands
    /// outside is the answer a scene audit needs. Clamping here would turn
    /// "40 px past the right edge" into "ends exactly at the edge".
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    /// Pixels inside the canvas the node touched. Zero means it drew nothing
    /// visible at all — invisible, or entirely out of frame.
    pub pixels: u32,
    /// Pixels the node would have covered outside the canvas.
    pub clipped_pixels: u32,
}

impl Default for InkExtent {
    fn default() -> Self {
        Self {
            left: i32::MAX,
            top: i32::MAX,
            right: i32::MIN,
            bottom: i32::MIN,
            pixels: 0,
            clipped_pixels: 0,
        }
    }
}

impl InkExtent {
    fn grow(&mut self, x: i64, y: i64, inside: bool) {
        let x = i32::try_from(x).unwrap_or(if x < 0 { i32::MIN } else { i32::MAX });
        let y = i32::try_from(y).unwrap_or(if y < 0 { i32::MIN } else { i32::MAX });
        self.left = self.left.min(x);
        self.top = self.top.min(y);
        self.right = self.right.max(x + 1);
        self.bottom = self.bottom.max(y + 1);
        if inside {
            self.pixels = self.pixels.saturating_add(1);
        } else {
            self.clipped_pixels = self.clipped_pixels.saturating_add(1);
        }
    }

    /// The box in canvas pixels, or `None` when the node drew nothing anywhere.
    pub fn bounds(&self) -> Option<(i32, i32, i32, i32)> {
        if self.left > self.right || self.top > self.bottom {
            return None;
        }
        Some((self.left, self.top, self.right, self.bottom))
    }
}

/// Whether a point lies inside a rectangle with rounded corners, in the shape's
/// own unrotated frame. The signed distance is the usual exact test: a card's
/// corner arc is a quarter circle, not a bevelled edge.
fn rounded_rectangle_contains(
    local_x: f64,
    local_y: f64,
    half_width: f64,
    half_height: f64,
    radius: f64,
) -> bool {
    let qx = local_x.abs() - (half_width - radius);
    let qy = local_y.abs() - (half_height - radius);
    let outside = qx.max(0.0).hypot(qy.max(0.0));
    outside + qx.max(qy).min(0.0) - radius <= 0.0
}

/// The colour of a two-stop linear gradient at one point of the shape's box. The
/// projected distance is normalised by the box's own extent along the gradient
/// direction, so the first stop always touches one edge and the second the other,
/// whatever the angle.
fn gradient_color(
    from: [f64; 4],
    to: [f64; 4],
    angle: f64,
    local_x: f64,
    local_y: f64,
    half_width: f64,
    half_height: f64,
) -> [f64; 4] {
    let (sin, cos) = angle.sin_cos();
    let extent = (cos.abs() * half_width + sin.abs() * half_height) * 2.0;
    if extent <= f64::EPSILON {
        return from;
    }
    let projected = local_x * cos + local_y * sin;
    let t = (projected / extent + 0.5).clamp(0.0, 1.0);
    [
        from[0] + (to[0] - from[0]) * t,
        from[1] + (to[1] - from[1]) * t,
        from[2] + (to[2] - from[2]) * t,
        from[3] + (to[3] - from[3]) * t,
    ]
}

pub(crate) fn rgba(color: MotionColor, opacity: f64) -> [f64; 4] {
    [
        color.red as f64 / 255.0,
        color.green as f64 / 255.0,
        color.blue as f64 / 255.0,
        (color.alpha as f64 / 255.0) * opacity,
    ]
}

/// The inverse-rotated offset of a point about a centre, in canvas units. Rotation
/// is clockwise for a positive angle in a y-down space, which is what a reader
/// expects from "rotate 90 degrees".
pub(crate) fn unrotate(x: f64, y: f64, center_x: f64, center_y: f64, degrees: f64) -> (f64, f64) {
    if degrees == 0.0 {
        return (x - center_x, y - center_y);
    }
    let radians = degrees.to_radians();
    let (sin, cos) = radians.sin_cos();
    let dx = x - center_x;
    let dy = y - center_y;
    (dx * cos + dy * sin, -dx * sin + dy * cos)
}

fn draw_instruction(
    canvas: &mut Canvas,
    text: &mut TextRasterizer,
    instruction: &MotionInstruction,
    images: &BTreeMap<String, MotionImage>,
) -> Result<(), MotionRasterError> {
    match instruction.kind {
        MotionNodeKind::Group => {}
        MotionNodeKind::Rectangle | MotionNodeKind::Ellipse => {
            let Some(size) = instruction.size else {
                return Ok(());
            };
            let center_x = instruction.position.x + size.width / 2.0;
            let center_y = instruction.position.y + size.height / 2.0;
            let half_width = size.width / 2.0;
            let half_height = size.height / 2.0;
            let fill = instruction
                .fill
                .map(|color| rgba(color, instruction.opacity));
            let stroke = instruction
                .stroke
                .map(|color| rgba(color, instruction.opacity));
            let stroke_width = instruction.stroke_width.max(0.0);
            let radius_x = half_width - stroke_width / 2.0;
            let radius_y = half_height - stroke_width / 2.0;
            // A radius larger than half the shorter side would invert the corner
            // arcs, so it is clamped rather than rejected: resizing a card keeps the
            // scene valid and the picture predictable.
            let corner_radius = instruction
                .corner_radius
                .map(|radius| radius.max(0.0).min(half_width.min(half_height)))
                .unwrap_or(0.0);
            let gradient = instruction.gradient.map(|gradient| {
                (
                    rgba(gradient.from, instruction.opacity),
                    rgba(gradient.to, instruction.opacity),
                    gradient.angle_degrees.to_radians(),
                )
            });

            // The scan covers the shape's circumscribed circle, not its unrotated
            // box: a rotation moves ink outside that box, and scanning only the box
            // silently clipped rotated shapes.
            let reach = (half_width * half_width + half_height * half_height).sqrt() + 1.0;
            let min_x = (center_x - reach).floor() as i64;
            let max_x = (center_x + reach).ceil() as i64;
            let min_y = (center_y - reach).floor() as i64;
            let max_y = (center_y + reach).ceil() as i64;
            // Narrower scan bounds, so a rotated shape only walks the rows and
            // columns that can hold it instead of the whole circumscribed square.
            // The rotated footprint's half-extent along an axis is
            // `|w/2·cos| + |h/2·sin|`, which for an unrotated rectangle is exactly
            // `w/2`: the common case shrinks from a square of side 2·reach to the
            // box itself, and the rotated case shrinks to its real footprint.
            let (sin, cos) = if instruction.rotation_degrees == 0.0 {
                (0.0, 1.0)
            } else {
                instruction.rotation_degrees.to_radians().sin_cos()
            };
            let extent_x = (half_width * cos).abs() + (half_height * sin).abs();
            let extent_y = (half_width * sin).abs() + (half_height * cos).abs();
            // Clamped to the circumscribed square, so a degenerate extent can never
            // make the scan wider than the one that used to run.
            let min_x = min_x.max((center_x - extent_x - 1.0).floor() as i64);
            let max_x = max_x.min((center_x + extent_x + 1.0).ceil() as i64);
            let min_y = min_y.max((center_y - extent_y - 1.0).floor() as i64);
            let max_y = max_y.min((center_y + extent_y + 1.0).ceil() as i64);
            for y in min_y..=max_y {
                // The cosine and the sine of the inverse rotation are computed once
                // for the whole shape above; a pixel only needs the four products and
                // two sums that apply them. The same arithmetic in the same order as
                // before, so a pixel on a boundary lands on the same side of it.
                let dy = y as f64 + 0.5 - center_y;
                // A scan starts outside the canvas whenever the shape reaches past
                // an edge, so the row's byte offset is only formed for a row that
                // exists: `y as usize` on a negative row is an enormous index, and
                // forming it unconditionally did overflow the multiply in a debug
                // build even though the value was never used.
                let row_offset = (y >= 0
                    && y < canvas.height as i64
                    && min_x >= 0
                    && max_x < canvas.width as i64)
                    .then(|| y as usize * canvas.width as usize * 4);
                for x in min_x..=max_x {
                    let dx = x as f64 + 0.5 - center_x;
                    let local_x = dx * cos + dy * sin;
                    let local_y = -dx * sin + dy * cos;
                    let inside = match instruction.kind {
                        MotionNodeKind::Rectangle if corner_radius > 0.0 => {
                            rounded_rectangle_contains(
                                local_x,
                                local_y,
                                half_width,
                                half_height,
                                corner_radius,
                            )
                        }
                        MotionNodeKind::Rectangle => {
                            local_x.abs() <= half_width && local_y.abs() <= half_height
                        }
                        _ => {
                            if radius_x <= 0.0 || radius_y <= 0.0 {
                                false
                            } else {
                                let nx = local_x / radius_x;
                                let ny = local_y / radius_y;
                                nx * nx + ny * ny <= 1.0
                            }
                        }
                    };
                    if !inside {
                        continue;
                    }
                    let on_stroke = stroke_width > 0.0
                        && (local_x.abs() >= half_width - stroke_width
                            || local_y.abs() >= half_height - stroke_width);
                    let color = match (on_stroke, stroke, fill) {
                        (true, Some(stroke), _) => Some(stroke),
                        (false, _, Some(fill)) => Some(match gradient {
                            Some((from, to, direction)) => gradient_color(
                                from,
                                to,
                                direction,
                                local_x,
                                local_y,
                                half_width,
                                half_height,
                            ),
                            None => fill,
                        }),
                        (true, None, Some(fill)) => Some(fill),
                        _ => None,
                    };
                    let Some(color) = color else {
                        continue;
                    };
                    // Outside the canvas the blend only has to record ink; inside it,
                    // the byte offset is known, so neither the bounds test nor the
                    // coordinate-to-offset arithmetic is repeated.
                    if let (Some(row_offset), true) =
                        (row_offset, x >= 0 && x < canvas.width as i64)
                    {
                        let offset = row_offset + x as usize * 4;
                        if let Some(ink) = canvas.drawing.as_mut() {
                            ink.grow(x, y, true);
                        }
                        canvas.blend_inside(offset, color);
                    } else {
                        canvas.blend(x, y, color);
                    }
                }
            }
        }
        MotionNodeKind::Arrow => {
            let Some(end) = instruction.end else {
                return Ok(());
            };
            let width = if instruction.stroke_width > 0.0 {
                instruction.stroke_width
            } else {
                DEFAULT_ARROW_WIDTH
            };
            let color = instruction
                .stroke
                .or(instruction.fill)
                .map(|color| rgba(color, instruction.opacity));
            let Some(color) = color else {
                return Ok(());
            };
            let start = instruction.position;
            let length = ((end.x - start.x).powi(2) + (end.y - start.y).powi(2)).sqrt();
            if length <= f64::EPSILON {
                return Ok(());
            }
            let head = (width * 4.0).min(length / 2.0);
            let direction_x = (end.x - start.x) / length;
            let direction_y = (end.y - start.y) / length;
            let normal_x = -direction_y;
            let normal_y = direction_x;
            let half = width / 2.0;
            // A coarse but deterministic coverage test: a point is on the shaft when
            // its projection falls inside the segment and its distance is within half
            // the width. The head is a triangle at the far end.
            let min_x = (start.x.min(end.x) - head - 2.0).floor() as i64;
            let max_x = (start.x.max(end.x) + head + 2.0).ceil() as i64;
            let min_y = (start.y.min(end.y) - head - 2.0).floor() as i64;
            let max_y = (start.y.max(end.y) + head + 2.0).ceil() as i64;
            for y in min_y..=max_y {
                for x in min_x..=max_x {
                    let point_x = x as f64 + 0.5;
                    let point_y = y as f64 + 0.5;
                    let along =
                        (point_x - start.x) * direction_x + (point_y - start.y) * direction_y;
                    let across = (point_x - start.x) * normal_x + (point_y - start.y) * normal_y;
                    let on_shaft = (0.0..=length - head).contains(&along) && across.abs() <= half;
                    let on_head = along > length - head
                        && along <= length
                        && across.abs() <= half * 3.0 * (length - along) / head.max(f64::EPSILON);
                    if on_shaft || on_head {
                        canvas.blend(x, y, color);
                    }
                }
            }
        }
        MotionNodeKind::Image => {
            // A sequence frame is keyed `<asset_id>#<index>`, and the index was resolved
            // when the instruction was built. A still is keyed by its bare asset id, so
            // the two searches are one lookup with a different key rather than two
            // branches that could disagree about what a missing frame means.
            let key = instruction.asset_id.as_ref().map(|asset_id| {
                instruction
                    .frame_index
                    .map(|index| crate::motion_image::sequence_frame_key(asset_id, index))
                    .unwrap_or_else(|| asset_id.clone())
            });
            if let Some(image) = key.as_ref().and_then(|key| images.get(key)) {
                return draw_motion_image(canvas, instruction, image);
            }
            // No decoded asset for this identity: a bordered box with a cross, so a
            // missing picture is visible instead of silent.
            let Some(size) = instruction.size else {
                return Ok(());
            };
            let border = instruction
                .stroke
                .or(instruction.fill)
                .map(|color| rgba(color, instruction.opacity))
                .unwrap_or([0.6, 0.6, 0.6, instruction.opacity]);
            let center_x = instruction.position.x + size.width / 2.0;
            let center_y = instruction.position.y + size.height / 2.0;
            let reach = ((size.width / 2.0).powi(2) + (size.height / 2.0).powi(2)).sqrt() + 1.0;
            let min_x = (center_x - reach).floor() as i64;
            let max_x = (center_x + reach).ceil() as i64;
            let min_y = (center_y - reach).floor() as i64;
            let max_y = (center_y + reach).ceil() as i64;
            let thickness = 2.0_f64;
            for y in min_y..=max_y {
                for x in min_x..=max_x {
                    let (local_x, local_y) = unrotate(
                        x as f64 + 0.5,
                        y as f64 + 0.5,
                        center_x,
                        center_y,
                        instruction.rotation_degrees,
                    );
                    let edge = local_x.abs() >= size.width / 2.0 - thickness
                        || local_y.abs() >= size.height / 2.0 - thickness;
                    // The two diagonals of the box.
                    let diagonal = (local_y - local_x * size.height / size.width).abs() < thickness
                        || (local_y + local_x * size.height / size.width).abs() < thickness;
                    if edge || diagonal {
                        canvas.blend(x, y, border);
                    }
                }
            }
        }
        MotionNodeKind::Path => {
            let Some(path) = instruction.path.as_ref() else {
                return Ok(());
            };
            crate::motion_path::draw_motion_path(canvas, instruction, path);
        }
        MotionNodeKind::Text => {
            let Some(content) = &instruction.text else {
                return Ok(());
            };
            if content.is_empty() {
                return Ok(());
            }
            let requested_size = instruction.font_size.unwrap_or(32.0).max(1.0);
            let mut size = requested_size;
            // A node may name its own box. That is what makes alignment mean
            // something and what keeps a two-line title from reflowing per frame;
            // without a box the node keeps the historical behaviour of one line
            // measured to the canvas edge.
            let explicit_box = instruction.size.filter(|size| {
                size.width > 0.0
                    && size.height > 0.0
                    && size.width.is_finite()
                    && size.height.is_finite()
            });
            let max_width = match explicit_box {
                Some(box_size) => (canvas.width as f64 - instruction.position.x)
                    .min(box_size.width)
                    .clamp(16.0, canvas.width as f64) as f32,
                None => (canvas.width as f64 - instruction.position.x - 16.0)
                    .clamp(32.0, canvas.width as f64) as f32,
            };
            let max_height = explicit_box
                .map(|box_size| box_size.height.clamp(8.0, canvas.height as f64) as f32);
            let mut milli_points = (size * 750.0).round();
            if !(1.0..=1_000_000.0).contains(&milli_points) {
                return Err(MotionRasterError::InvalidTextSize);
            }
            let mut formatting = TextFormatting {
                // An explicit family wins. Without one, Vietnamese text gets the
                // display face designed for its stacked marks and plain Latin stays
                // on the neutral UI face.
                font: match instruction.font {
                    Some(MotionFontFamily::Inter) => FontIdentity::BundledInter,
                    Some(MotionFontFamily::BeVietnamPro) => FontIdentity::BeVietnamPro,
                    None if content.is_ascii() => FontIdentity::BundledInter,
                    None => FontIdentity::BeVietnamPro,
                },
                size_milli_points: milli_points as u32,
                weight: match instruction.font_weight.unwrap_or_default() {
                    MotionTextWeight::Regular => TextWeight::Regular,
                    MotionTextWeight::Medium => TextWeight::Medium,
                    MotionTextWeight::Semibold => TextWeight::Semibold,
                    MotionTextWeight::Bold => TextWeight::Bold,
                },
                alignment: match instruction.text_align.unwrap_or_default() {
                    MotionTextAlignment::Start => TextAlignment::Start,
                    MotionTextAlignment::Center => TextAlignment::Center,
                    MotionTextAlignment::End => TextAlignment::End,
                },
                line_height_permille: (instruction.line_height.unwrap_or(1.32) * 1_000.0)
                    .round()
                    .clamp(500.0, 3_000.0) as u16,
                letter_spacing_milli_points: (instruction.letter_spacing.unwrap_or(0.0) * 750.0)
                    .round()
                    .clamp(-50_000.0, 200_000.0)
                    as i32,
                ..TextFormatting::DEFAULT
            };
            // Fit the text to its box instead of letting a long sentence run off
            // the frame. A node that names a box is allowed to wrap and is only
            // shrunk when the block would overflow the box height; without a box the
            // historical rule holds: shrink to fit one line, then wrap.
            if explicit_box.is_some() {
                formatting.anchor = TextVerticalAnchor::Top;
            }
            crate::trace::count("text_measure_raster_count", 1);
            let mut measured = text.measure(content, formatting, max_width);
            let minimum_size = (requested_size * 0.6).max(10.0);
            loop {
                let overflow = match max_height {
                    Some(box_height) => measured.height > box_height,
                    None => measured.width > max_width || measured.lines > 1,
                };
                if !overflow || size <= minimum_size {
                    break;
                }
                size = (size - 1.0).max(minimum_size);
                milli_points = (size * 750.0).round();
                formatting.size_milli_points = milli_points as u32;
                crate::trace::count("text_measure_raster_count", 1);
                measured = text.measure(content, formatting, max_width);
            }
            let box_width = max_width.ceil() as u32;
            let box_height = match max_height {
                Some(box_height) => box_height.ceil() as u32,
                None => measured
                    .height
                    .max((size * 1.35) as f32)
                    .ceil()
                    .clamp(8.0, canvas.height as f32) as u32,
            };
            // Highlighted runs go through the same layout with more than one
            // colour; a node without spans takes the single-colour path.
            let spans = instruction
                .spans
                .iter()
                .map(|span| {
                    (
                        span.start,
                        span.end,
                        TextColor {
                            red: span.color.red,
                            green: span.color.green,
                            blue: span.color.blue,
                            alpha: span.color.alpha,
                        },
                    )
                })
                .collect::<Vec<_>>();
            let layer = text
                .rasterize_spans_cached(
                    content,
                    &spans,
                    formatting,
                    box_width,
                    box_height,
                    RenderScale::UNITY,
                )
                .map_err(|_| MotionRasterError::InvalidTextSize)?;
            let layer = &layer.pixels;
            let center_x = instruction.position.x + box_width as f64 / 2.0;
            let center_y = instruction.position.y + box_height as f64 / 2.0;
            let min_x = instruction.position.x.floor() as i64;
            let max_x = (instruction.position.x + box_width as f64).ceil() as i64;
            let min_y = instruction.position.y.floor() as i64;
            let max_y = (instruction.position.y + box_height as f64).ceil() as i64;
            for y in min_y..=max_y {
                for x in min_x..=max_x {
                    let (local_x, local_y) = unrotate(
                        x as f64 + 0.5,
                        y as f64 + 0.5,
                        center_x,
                        center_y,
                        instruction.rotation_degrees,
                    );
                    let source_x = (local_x + box_width as f64 / 2.0).floor();
                    let source_y = (local_y + box_height as f64 / 2.0).floor();
                    if source_x < 0.0 || source_y < 0.0 {
                        continue;
                    }
                    let source_x = source_x as usize;
                    let source_y = source_y as usize;
                    if source_x >= box_width as usize || source_y >= box_height as usize {
                        continue;
                    }
                    let offset = (source_y * box_width as usize + source_x) * 4;
                    let Some(pixel) = layer.get(offset..offset + 4) else {
                        continue;
                    };
                    let alpha = pixel[3] as f64 / 255.0 * instruction.opacity;
                    if alpha <= 0.0 {
                        continue;
                    }
                    canvas.blend(
                        x,
                        y,
                        [
                            pixel[0] as f64 / 255.0,
                            pixel[1] as f64 / 255.0,
                            pixel[2] as f64 / 255.0,
                            alpha,
                        ],
                    );
                }
            }
        }
    }
    Ok(())
}

/// The most frames one materialisation may produce. A scene is authored content, and
/// a bound keeps a mistyped duration or frame rate from asking for hours of work.
pub const MAX_MOTION_FRAMES: u64 = 200_000;

/// Why a frame sequence could not be produced.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MotionSequenceError {
    /// The frame rate is zero, or the scene would need more than
    /// [`MAX_MOTION_FRAMES`] frames.
    InvalidFrameRate,
    /// A frame failed to evaluate or rasterise.
    Frame(MotionRasterError),
    /// Somebody asked the sweep to stop before it reached the end.
    ///
    /// Its own variant rather than a raster error, because "I was told to stop" and "the canvas
    /// could not be drawn" lead a surface to different sentences — and a cancellation reported as
    /// a defect sends a person looking for a bug that is not there.
    Cancelled,
}

impl MotionSequenceError {
    pub fn code(self) -> &'static str {
        match self {
            Self::InvalidFrameRate => "MOTION_INVALID_FRAME_RATE",
            Self::Frame(error) => error.code(),
            Self::Cancelled => "MOTION_CANCELLED",
        }
    }
}

/// Produces every frame of a scene at a frame rate, in order, and hands each to
/// `visitor` with its index.
///
/// The frames are the half-open interval `[0, duration)` at exact rational times, so
/// the sequence is deterministic and seekable: frame `n` is at `n * denominator /
/// numerator` seconds, computed through the rationals rather than by accumulating a
/// floating-point step. A visitor is used rather than a collected vector so a long
/// scene does not have to fit in memory: materialisation writes each frame as it is
/// produced.
pub fn for_each_motion_frame<F>(
    scene: &MotionScene,
    frame_rate_numerator: u32,
    frame_rate_denominator: u32,
    visitor: F,
) -> Result<u64, MotionSequenceError>
where
    F: FnMut(u64, &RasterizedMotionFrame) -> Result<(), MotionRasterError>,
{
    for_each_motion_frame_with_images(
        scene,
        frame_rate_numerator,
        frame_rate_denominator,
        &BTreeMap::new(),
        visitor,
    )
}

/// Produces every frame with decoded image assets available to the rasteriser.
///
/// Frames are independent — each is evaluated at its own exact time and rasterised
/// into its own canvas — so the sweep runs on a bounded pool of workers and this
/// thread still hands every canvas to `visitor` in index order. The pixels are the
/// sequential sweep's pixels: same times, same evaluator, same rasteriser, same
/// fonts. What changes is the wall time, and that the visiting thread (the encoder)
/// runs concurrently with production instead of being interleaved with it.
///
/// Work is bounded three ways: [`MAX_RASTER_WORKERS`] threads, a
/// [`MAX_IN_FLIGHT_BYTES`] budget of finished canvases waiting ahead of the visitor,
/// and the same frame-count limit the sequential sweep had.
pub fn for_each_motion_frame_with_images<F>(
    scene: &MotionScene,
    frame_rate_numerator: u32,
    frame_rate_denominator: u32,
    images: &BTreeMap<String, MotionImage>,
    visitor: F,
) -> Result<u64, MotionSequenceError>
where
    F: FnMut(u64, &RasterizedMotionFrame) -> Result<(), MotionRasterError>,
{
    for_each_motion_frame_cancellable(
        scene,
        frame_rate_numerator,
        frame_rate_denominator,
        images,
        None,
        visitor,
    )
}

/// The same sweep, with a flag an outside caller can raise to stop it.
///
/// The sequence already had a cancel flag: `visit_in_order` raises it when the visitor fails or a
/// worker stops delivering, so the rasterisers never outlive the encode. What it did NOT have was
/// a way for a PERSON to raise it — a job that wanted to stop could only stop by failing. This
/// takes the flag the job manager already hands out (`JobContext::shared_cancellation_flag`) and
/// checks it before each frame, so a cancelled render stops between frames rather than mid-frame:
/// the frame being drawn is finished into the visitor, which then refuses the next one.
///
/// A cancelled sweep answers [`MotionSequenceError::Cancelled`] rather than a raster error, because
/// "somebody asked me to stop" and "the canvas could not be drawn" are different answers and a
/// surface that could not tell them apart would report a cancellation as a defect.
pub fn for_each_motion_frame_cancellable<F>(
    scene: &MotionScene,
    frame_rate_numerator: u32,
    frame_rate_denominator: u32,
    images: &BTreeMap<String, MotionImage>,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    visitor: F,
) -> Result<u64, MotionSequenceError>
where
    F: FnMut(u64, &RasterizedMotionFrame) -> Result<(), MotionRasterError>,
{
    for_each_motion_frame_on_canvas_cancellable(
        scene,
        frame_rate_numerator,
        frame_rate_denominator,
        scene.canvas,
        images,
        cancel,
        visitor,
    )
}

/// The same sweep rendered directly into a target canvas.
///
/// The scene is evaluated at its own exact rational times and scaled into the
/// target before rasterisation, so a 1080p materialisation asked for 720p draws
/// 720p frames instead of rendering 1080p and downscaling them. Frame timing,
/// duration and keyframe evaluation are unchanged: only the pixels per canvas
/// unit differ.
pub fn for_each_motion_frame_on_canvas_cancellable<F>(
    scene: &MotionScene,
    frame_rate_numerator: u32,
    frame_rate_denominator: u32,
    canvas: MotionCanvas,
    images: &BTreeMap<String, MotionImage>,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    mut visitor: F,
) -> Result<u64, MotionSequenceError>
where
    F: FnMut(u64, &RasterizedMotionFrame) -> Result<(), MotionRasterError>,
{
    let frames = sequence_frame_count(scene, frame_rate_numerator, frame_rate_denominator)?;
    if frames == 0 {
        return Ok(0);
    }
    let workers = raster_worker_count(frames, canvas.width, canvas.height);
    // The frame counter is the one place both sweeps pass through, so the check lives in the
    // wrapped visitor rather than in each of them: a cancel between frames, never mid-frame.
    let mut visitor = |index: u64, frame: &RasterizedMotionFrame| {
        if cancel.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed)) {
            return Err(MotionRasterError::InvalidCanvas);
        }
        visitor(index, frame)
    };
    let result = run_motion_sweep(
        scene,
        frame_rate_numerator,
        frame_rate_denominator,
        canvas,
        images,
        frames,
        workers,
        &mut visitor,
    );
    match result {
        Err(MotionSequenceError::Frame(MotionRasterError::InvalidCanvas))
            if cancel.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed)) =>
        {
            Err(MotionSequenceError::Cancelled)
        }
        other => other,
    }
}

/// Runs the sweep with the visitor already wrapped by the caller.
#[allow(clippy::too_many_arguments)]
fn run_motion_sweep<F>(
    scene: &MotionScene,
    frame_rate_numerator: u32,
    frame_rate_denominator: u32,
    canvas: MotionCanvas,
    images: &BTreeMap<String, MotionImage>,
    frames: u64,
    workers: usize,
    visitor: &mut F,
) -> Result<u64, MotionSequenceError>
where
    F: FnMut(u64, &RasterizedMotionFrame) -> Result<(), MotionRasterError>,
{
    if workers <= 1 {
        return sweep_on_one_thread(
            scene,
            frame_rate_numerator,
            frame_rate_denominator,
            canvas,
            images,
            frames,
            visitor,
        );
    }

    let capacity = in_flight_capacity(workers, canvas.width, canvas.height, frames);
    let (sender, receiver) = mpsc::sync_channel(capacity);
    let next = AtomicU64::new(0);
    let cancelled = AtomicBool::new(false);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            let sender = sender.clone();
            let next = &next;
            let cancelled = &cancelled;
            scope.spawn(move || {
                // One engine per worker: the bundled font database is parsed once for
                // the whole sequence rather than once per frame.
                let mut text = TextRasterizer::new();
                loop {
                    if cancelled.load(Ordering::Relaxed) {
                        break;
                    }
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    if index >= frames {
                        break;
                    }
                    let produced = produce_frame(
                        scene,
                        frame_rate_numerator,
                        frame_rate_denominator,
                        canvas,
                        images,
                        &mut text,
                        index,
                    );
                    // A closed channel means the visitor stopped; there is no one left
                    // to consume this frame.
                    if sender.send((index, produced)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(sender);
        visit_in_order(receiver, frames, &cancelled, visitor)
    })
}

/// The number of frames `[0, duration)` produces at an exact rate.
/// How many frames a scene draws at one rate.
///
/// Public because a CALLER that reports progress needs the total before the first frame
/// exists: `for_each_motion_frame_with_images` knows it internally, and a surface that had to
/// derive it again would be a second copy of the rounding rule — the one that decides whether a
/// partial final frame is drawn.
pub fn motion_frame_count(
    scene: &MotionScene,
    frame_rate_numerator: u32,
    frame_rate_denominator: u32,
) -> Result<u64, MotionSequenceError> {
    sequence_frame_count(scene, frame_rate_numerator, frame_rate_denominator)
}

fn sequence_frame_count(
    scene: &MotionScene,
    frame_rate_numerator: u32,
    frame_rate_denominator: u32,
) -> Result<u64, MotionSequenceError> {
    if frame_rate_numerator == 0 || frame_rate_denominator == 0 {
        return Err(MotionSequenceError::InvalidFrameRate);
    }
    // The number of frames in [0, duration) is the floor of duration * rate, plus one
    // when the product is not exact, so a partial final frame is still drawn.
    let duration_numerator = scene.duration.numerator() as i128;
    let duration_denominator = scene.duration.denominator() as i128;
    let scaled = duration_numerator
        .checked_mul(frame_rate_numerator as i128)
        .ok_or(MotionSequenceError::InvalidFrameRate)?;
    let divisor = duration_denominator
        .checked_mul(frame_rate_denominator as i128)
        .ok_or(MotionSequenceError::InvalidFrameRate)?;
    if divisor == 0 || scaled < 0 {
        return Err(MotionSequenceError::InvalidFrameRate);
    }
    let frames = (scaled + divisor - 1) / divisor;
    let frames = u64::try_from(frames).map_err(|_| MotionSequenceError::InvalidFrameRate)?;
    if frames > MAX_MOTION_FRAMES {
        return Err(MotionSequenceError::InvalidFrameRate);
    }
    Ok(frames)
}

/// How many threads this sequence may use.
///
/// One core is left to the visiting thread, because for a materialisation that thread
/// is the encoder and it must keep up; the ceiling stops a 64-core host from turning
/// one scene into a memory-bandwidth stampede. A canvas too large to hold one
/// finished frame inside the in-flight budget is rasterised on one thread.
fn raster_worker_count(frames: u64, width: u32, height: u32) -> usize {
    let cores = std::thread::available_parallelism().map_or(1, |count| count.get());
    let by_cores = cores.saturating_sub(1).clamp(1, MAX_RASTER_WORKERS);
    let frame_bytes = canvas_bytes(width, height);
    let budget = MAX_IN_FLIGHT_BYTES / frame_bytes.max(1);
    by_cores
        .min(budget)
        .min(usize::try_from(frames).unwrap_or(usize::MAX))
        .max(1)
}

/// How many finished canvases may wait ahead of the visitor.
///
/// Twice the workers lets a slow visitor (an encoder, a disk) fall one frame behind
/// without stalling production, and the byte budget keeps that from becoming an
/// unbounded buffer on a large canvas.
fn in_flight_capacity(workers: usize, width: u32, height: u32, frames: u64) -> usize {
    let frame_bytes = canvas_bytes(width, height);
    let by_memory = (MAX_IN_FLIGHT_BYTES / frame_bytes.max(1)).max(1);
    by_memory
        .min(workers.saturating_mul(2).max(1))
        .min(usize::try_from(frames).unwrap_or(usize::MAX))
        .max(1)
}

fn canvas_bytes(width: u32, height: u32) -> usize {
    (width as usize)
        .saturating_mul(height as usize)
        .saturating_mul(4)
}

/// Evaluates and rasterises one frame index with a worker-owned text engine.
#[allow(clippy::too_many_arguments)]
fn produce_frame(
    scene: &MotionScene,
    frame_rate_numerator: u32,
    frame_rate_denominator: u32,
    canvas: MotionCanvas,
    images: &BTreeMap<String, MotionImage>,
    text: &mut TextRasterizer,
    index: u64,
) -> Result<RasterizedMotionFrame, MotionSequenceError> {
    let time = frame_time(
        index,
        frame_rate_numerator,
        frame_rate_denominator,
        scene.duration,
    )?;
    let trace_evaluate = crate::trace::start();
    let frame = evaluate_scene_on_canvas(scene, time, canvas)
        .map_err(|_| MotionSequenceError::Frame(MotionRasterError::InvalidCanvas))?;
    crate::trace::record_at("motion_evaluate", trace_evaluate);
    let trace_raster = crate::trace::start();
    let rasterized = rasterize_with(&frame, images, text).map_err(MotionSequenceError::Frame);
    crate::trace::record_at("motion_raster_shape", trace_raster);
    rasterized
}

/// The one-thread path, used for a single frame or a canvas too large to buffer.
#[allow(clippy::too_many_arguments)]
fn sweep_on_one_thread<F>(
    scene: &MotionScene,
    frame_rate_numerator: u32,
    frame_rate_denominator: u32,
    canvas: MotionCanvas,
    images: &BTreeMap<String, MotionImage>,
    frames: u64,
    mut visitor: F,
) -> Result<u64, MotionSequenceError>
where
    F: FnMut(u64, &RasterizedMotionFrame) -> Result<(), MotionRasterError>,
{
    let mut text = TextRasterizer::new();
    for index in 0..frames {
        let canvas = produce_frame(
            scene,
            frame_rate_numerator,
            frame_rate_denominator,
            canvas,
            images,
            &mut text,
            index,
        )?;
        visitor(index, &canvas).map_err(MotionSequenceError::Frame)?;
    }
    Ok(frames)
}

/// Hands out-of-order frames to the visitor in index order.
///
/// A frame that failed is reported when its index comes up, so the error the caller
/// sees is the earliest failing frame — the same one a sequential sweep would stop
/// at — however the workers happened to finish. A visitor error, or a worker that
/// stopped delivering, cancels the rest of the sequence.
fn visit_in_order<F>(
    receiver: mpsc::Receiver<(u64, Result<RasterizedMotionFrame, MotionSequenceError>)>,
    frames: u64,
    cancelled: &AtomicBool,
    visitor: &mut F,
) -> Result<u64, MotionSequenceError>
where
    F: FnMut(u64, &RasterizedMotionFrame) -> Result<(), MotionRasterError>,
{
    let mut pending: BTreeMap<u64, Result<RasterizedMotionFrame, MotionSequenceError>> =
        BTreeMap::new();
    let mut expected = 0_u64;
    while expected < frames {
        if let Some(produced) = pending.remove(&expected) {
            let canvas = match produced {
                Ok(canvas) => canvas,
                Err(error) => {
                    cancelled.store(true, Ordering::Relaxed);
                    return Err(error);
                }
            };
            if let Err(error) = visitor(expected, &canvas) {
                cancelled.store(true, Ordering::Relaxed);
                return Err(MotionSequenceError::Frame(error));
            }
            expected = expected.saturating_add(1);
            continue;
        }
        match receiver.recv() {
            Ok((index, produced)) => {
                pending.insert(index, produced);
            }
            // Every worker stopped without delivering this index. That cannot happen
            // while they are merely slow, so refuse to report a short sequence as a
            // finished one.
            Err(_) => break,
        }
    }
    if expected < frames {
        cancelled.store(true, Ordering::Relaxed);
        return Err(MotionSequenceError::Frame(MotionRasterError::InvalidCanvas));
    }
    Ok(expected)
}

/// The exact time of one frame index: `index * denominator / numerator` seconds.
fn frame_time(
    index: u64,
    frame_rate_numerator: u32,
    frame_rate_denominator: u32,
    duration: or_core::RationalTime,
) -> Result<or_core::RationalTime, MotionSequenceError> {
    let numerator = (index as i128)
        .checked_mul(frame_rate_denominator as i128)
        .ok_or(MotionSequenceError::InvalidFrameRate)?;
    let denominator = frame_rate_numerator as i128;
    // `index * denominator / numerator` as an exact rational, reduced by the time
    // model itself.
    let reduced = reduce(numerator, denominator).ok_or(MotionSequenceError::InvalidFrameRate)?;
    let time = or_core::RationalTime::new(reduced.0, reduced.1)
        .map_err(|_| MotionSequenceError::InvalidFrameRate)?;
    if time >= duration {
        // The final partial frame still gets a time inside the interval.
        return duration
            .checked_sub(
                or_core::RationalTime::new(1, 1_000_000)
                    .map_err(|_| MotionSequenceError::InvalidFrameRate)?,
            )
            .map_err(|_| MotionSequenceError::InvalidFrameRate);
    }
    Ok(time)
}

fn reduce(numerator: i128, denominator: i128) -> Option<(i64, u32)> {
    if denominator == 0 {
        return None;
    }
    let mut a = numerator.abs();
    let mut b = denominator.abs();
    while b != 0 {
        let remainder = a % b;
        a = b;
        b = remainder;
    }
    let divisor = a.max(1);
    let numerator = numerator / divisor;
    let denominator = denominator / divisor;
    let numerator = i64::try_from(numerator).ok()?;
    let denominator = u32::try_from(denominator).ok()?;
    Some((numerator, denominator))
}

/// Encodes a rasterised frame as a PNG.
///
/// A **still preview** encoder, not a media authority: materialised video goes
/// through the normal media and export boundary as ADR 0007 requires. This exists so
/// a scene can be looked at — by a person reviewing a template, or by a test that
/// needs a real image — without pulling an image library into the render crate. The
/// stream is deterministic: no timestamps, no metadata, and deflate's stored blocks,
/// so the same frame always produces byte-identical output.
pub fn encode_png(width: u32, height: u32, pixels: &[u8]) -> Result<Vec<u8>, MotionRasterError> {
    let expected = width as usize * height as usize * 4;
    if width == 0 || height == 0 || pixels.len() != expected {
        return Err(MotionRasterError::InvalidCanvas);
    }

    // Straight RGBA, eight bits, fast deflate. The preview is a still that travels
    // to the panel as bytes, so the compressed size matters more than the last few
    // percent of ratio: a stored block would ship the whole canvas.
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder
            .write_header()
            .map_err(|_| MotionRasterError::InvalidCanvas)?;
        writer
            .write_image_data(pixels)
            .map_err(|_| MotionRasterError::InvalidCanvas)?;
        writer
            .finish()
            .map_err(|_| MotionRasterError::InvalidCanvas)?;
    }
    Ok(bytes)
}

/// Encodes one tightly packed RGB frame as a baseline JPEG.
///
/// Used by the remote preview's data-saver presets: JPEG is decoded natively by
/// every browser and Flutter, needs no keyframe/stream state, and a single
/// intra frame is the lowest-latency picture a browser can draw. The encoder is
/// the `image` crate's pure-Rust one already compiled into this crate; no extra
/// dependency or FFmpeg subprocess is involved.
pub fn encode_jpeg(
    width: u32,
    height: u32,
    rgb: &[u8],
    quality: u8,
) -> Result<Vec<u8>, MotionRasterError> {
    let expected = width as usize * height as usize * 3;
    if width == 0 || height == 0 || rgb.len() != expected {
        return Err(MotionRasterError::InvalidCanvas);
    }
    crate::fast_jpeg::encode(width, height, rgb, quality).ok_or(MotionRasterError::InvalidCanvas)
}

/// Encodes packed RGBA straight to JPEG without first copying it into an RGB
/// scratch buffer. Alpha is ignored (preview frames are opaque).
pub fn encode_jpeg_rgba(
    width: u32,
    height: u32,
    rgba: &[u8],
    quality: u8,
) -> Result<Vec<u8>, MotionRasterError> {
    let expected = width as usize * height as usize * 4;
    if width == 0 || height == 0 || rgba.len() != expected {
        return Err(MotionRasterError::InvalidCanvas);
    }
    crate::fast_jpeg::encode_rgba(width, height, rgba, quality)
        .ok_or(MotionRasterError::InvalidCanvas)
}

/// A PNG picture, decoded to packed RGBA.
///
/// The sibling of [`encode_png`], for the verbs that take a picture IN: a shader has to
/// be drawable over somebody's frame, and the frame's first form is a file. Only eight-bit
/// RGBA and RGB are accepted — a sixteen-bit or palette picture would have to be
/// converted, and a silent conversion is a picture the person did not hand over.
pub fn decode_png(path: &std::path::Path) -> Result<DecodedPng, MotionRasterError> {
    let file = std::fs::File::open(path).map_err(|_| MotionRasterError::InvalidCanvas)?;
    let decoder = png::Decoder::new(std::io::BufReader::new(file));
    let mut reader = decoder
        .read_info()
        .map_err(|_| MotionRasterError::InvalidCanvas)?;
    let mut buffer = vec![0; reader.output_buffer_size()];
    let info = reader
        .next_frame(&mut buffer)
        .map_err(|_| MotionRasterError::InvalidCanvas)?;
    if info.bit_depth != png::BitDepth::Eight {
        return Err(MotionRasterError::InvalidCanvas);
    }
    let (width, height) = (info.width, info.height);
    let pixels = match info.color_type {
        png::ColorType::Rgba => buffer[..info.buffer_size()].to_vec(),
        // An RGB picture has no alpha, and an image with no alpha is opaque. Inventing
        // a different answer here would make a shader's `texel.a` a surprise.
        png::ColorType::Rgb => {
            let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
            for pixel in buffer[..info.buffer_size()].as_chunks::<3>().0 {
                rgba.extend_from_slice(pixel);
                rgba.push(u8::MAX);
            }
            rgba
        }
        _ => return Err(MotionRasterError::InvalidCanvas),
    };
    if pixels.len() != width as usize * height as usize * 4 {
        return Err(MotionRasterError::InvalidCanvas);
    }
    Ok(DecodedPng {
        width,
        height,
        pixels,
    })
}

/// A picture read back from a file, ready to be drawn over.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecodedPng {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl DecodedPng {
    pub const fn width(&self) -> u32 {
        self.width
    }

    pub const fn height(&self) -> u32 {
        self.height
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    pub fn into_pixels(self) -> Vec<u8> {
        self.pixels
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use or_motion::{MotionScene, parse_motion_scene};

    /// A small scene with one node per kind the rasteriser draws, all inside a
    /// 64x64 canvas so a test can name exact pixels.
    pub(super) fn scene() -> MotionScene {
        let scene = serde_json::json!({
            "format": "opencut-reinforced-motion-scene",
            "schema_version": 1,
            "scene_id": "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f",
            "name": "Raster probe",
            "duration": {"numerator": 4, "denominator": 1},
            "canvas": {"width": 64, "height": 64},
            "assets": [{"asset_id": "pic", "path": "assets/pic.png"}],
            "nodes": [
                {
                    "node_id": "under",
                    "kind": "rectangle",
                    "position": {"x": 8, "y": 8},
                    "size": {"width": 24, "height": 24},
                    "fill": {"red": 255, "green": 0, "blue": 0}
                },
                {
                    "node_id": "over",
                    "kind": "rectangle",
                    "position": {"x": 16, "y": 16},
                    "size": {"width": 24, "height": 24},
                    "fill": {"red": 0, "green": 0, "blue": 255},
                    "opacity": 0.5
                },
                {
                    "node_id": "circle",
                    "kind": "ellipse",
                    "position": {"x": 40, "y": 4},
                    "size": {"width": 20, "height": 20},
                    "fill": {"red": 0, "green": 255, "blue": 0}
                },
                {
                    "node_id": "pointer",
                    "kind": "arrow",
                    "position": {"x": 2, "y": 58},
                    "end": {"x": 30, "y": 58},
                    "stroke": {"red": 255, "green": 255, "blue": 0},
                    "stroke_width": 3
                },
                {
                    "node_id": "picture",
                    "kind": "image",
                    "position": {"x": 40, "y": 40},
                    "size": {"width": 20, "height": 20},
                    "asset_id": "pic",
                    "stroke": {"red": 200, "green": 200, "blue": 200}
                },
                {
                    "node_id": "label",
                    "kind": "text",
                    "text": "Hi",
                    "position": {"x": 2, "y": 30},
                    "font_size": 14,
                    "fill": {"red": 255, "green": 255, "blue": 255}
                }
            ],
            "animations": []
        });
        parse_motion_scene(&serde_json::to_vec(&scene).unwrap()).unwrap()
    }

    fn raster() -> RasterizedMotionFrame {
        let frame =
            or_motion::evaluate_scene(&scene(), or_core::RationalTime::new(1, 1).unwrap()).unwrap();
        rasterize_motion_frame(&frame).unwrap()
    }

    #[test]
    fn a_rectangle_paints_its_fill_where_it_is_and_nowhere_else() {
        let canvas = raster();
        assert_eq!(canvas.width(), 64);
        assert_eq!(canvas.height(), 64);
        // Inside the red rectangle and outside the blue one that covers its middle.
        assert_eq!(canvas.pixel(10, 10), Some([255, 0, 0, 255]));
        // Outside every node.
        assert_eq!(canvas.pixel(63, 0), Some([0, 0, 0, 0]));
        assert_eq!(canvas.pixel(0, 63), Some([0, 0, 0, 0]));
    }

    #[test]
    fn a_later_instruction_paints_over_an_earlier_one_with_its_opacity() {
        // Document order is paint order, and the second rectangle is half opaque, so
        // the result is a blend of blue over red rather than either colour alone.
        let canvas = raster();
        let blended = canvas.pixel(20, 20).unwrap();
        assert_eq!(blended[3], 255);
        // Half-opaque blue over opaque red: both channels contribute, and green does
        // not, so the pixel is neither colour alone.
        assert!((blended[0] as i32 - 128).abs() <= 1, "{blended:?}");
        assert_eq!(blended[1], 0);
        assert!((blended[2] as i32 - 128).abs() <= 1, "{blended:?}");
    }

    #[test]
    fn an_ellipse_is_round_rather_than_a_box() {
        let canvas = raster();
        // The centre of the green ellipse is filled.
        assert_eq!(canvas.pixel(50, 14), Some([0, 255, 0, 255]));
        // Its bounding box corner is not: that is what makes it an ellipse.
        assert_eq!(canvas.pixel(41, 5), Some([0, 0, 0, 0]));
    }

    #[test]
    fn an_arrow_draws_a_shaft_along_its_direction() {
        let canvas = raster();
        let shaft = canvas.pixel(10, 58).unwrap();
        assert_eq!(shaft[3], 255);
        assert!(shaft[0] > 200 && shaft[1] > 200, "{shaft:?}");
        // Above the shaft is empty.
        assert_eq!(canvas.pixel(10, 50), Some([0, 0, 0, 0]));
    }

    #[test]
    fn an_image_node_draws_a_visible_placeholder_rather_than_decoding_an_asset() {
        let canvas = raster();
        // The border of the placeholder is drawn...
        let border = canvas.pixel(50, 40).unwrap();
        assert!(border[3] > 0, "{border:?}");
        // ...and the space between its diagonals is empty, so it reads as a
        // placeholder rather than a picture.
        assert_eq!(canvas.pixel(44, 50), Some([0, 0, 0, 0]));
    }

    #[test]
    fn a_text_node_draws_ink_inside_its_box() {
        let canvas = raster();
        // Glyph coverage is exact, so the assertion is "some ink, and only inside the
        // box", not a particular glyph shape.
        let mut inked = 0;
        for y in 30..44 {
            for x in 2..40 {
                if canvas.pixel(x, y).is_some_and(|pixel| pixel[3] > 0) {
                    inked += 1;
                }
            }
        }
        assert!(inked > 10, "expected glyph ink, found {inked} pixels");
        // Away from every node there is no ink.
        assert_eq!(canvas.pixel(2, 2), Some([0, 0, 0, 0]));
    }

    fn text_frame(node: serde_json::Value, width: u32, height: u32) -> RasterizedMotionFrame {
        let scene = serde_json::json!({
            "format": "opencut-reinforced-motion-scene",
            "schema_version": 2,
            "scene_id": "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f",
            "name": "Text probe",
            "duration": {"numerator": 4, "denominator": 1},
            "canvas": {"width": width, "height": height},
            "assets": [],
            "nodes": [node],
            "animations": []
        });
        let scene = parse_motion_scene(&serde_json::to_vec(&scene).unwrap()).unwrap();
        let frame =
            or_motion::evaluate_scene(&scene, or_core::RationalTime::new(0, 1).unwrap()).unwrap();
        rasterize_motion_frame(&frame).unwrap()
    }

    fn shape_frame(node: serde_json::Value, width: u32, height: u32) -> RasterizedMotionFrame {
        let scene = serde_json::json!({
            "format": "opencut-reinforced-motion-scene",
            "schema_version": 3,
            "scene_id": "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f",
            "name": "Shape probe",
            "duration": {"numerator": 4, "denominator": 1},
            "canvas": {"width": width, "height": height},
            "assets": [],
            "nodes": [node],
            "animations": []
        });
        let scene = parse_motion_scene(&serde_json::to_vec(&scene).unwrap()).unwrap();
        let frame =
            or_motion::evaluate_scene(&scene, or_core::RationalTime::new(0, 1).unwrap()).unwrap();
        rasterize_motion_frame(&frame).unwrap()
    }

    #[test]
    fn a_rounded_rectangle_leaves_its_corner_empty() {
        let frame = shape_frame(
            serde_json::json!({
                "node_id": "card",
                "kind": "rectangle",
                "position": {"x": 10, "y": 10},
                "size": {"width": 40, "height": 40},
                "fill": {"red": 235, "green": 235, "blue": 235},
                "corner_radius": 12
            }),
            60,
            60,
        );
        // The box's top-left pixel is outside a 12-pixel corner arc and the centre is
        // inside it; a square corner would have painted all four corners.
        assert_eq!(
            frame.pixel(11, 11).map(|pixel| pixel[3]),
            Some(0),
            "the corner arc should stay empty"
        );
        assert_eq!(
            frame.pixel(30, 30).map(|pixel| pixel[3]),
            Some(255),
            "the card's centre should be filled"
        );
        let (min_x, min_y, max_x, max_y, _) = ink_bounds(&frame).expect("expected ink");
        assert!(
            min_x >= 10 && min_y >= 10 && max_x <= 49 && max_y <= 49,
            "ink escaped the box"
        );
    }

    #[test]
    fn a_gradient_changes_colour_across_the_box() {
        let frame = shape_frame(
            serde_json::json!({
                "node_id": "panel",
                "kind": "rectangle",
                "position": {"x": 0, "y": 0},
                "size": {"width": 40, "height": 20},
                "fill": {"red": 255, "green": 255, "blue": 255},
                "gradient": {
                    "from": {"red": 0, "green": 0, "blue": 0},
                    "to": {"red": 255, "green": 255, "blue": 255},
                    "angle_degrees": 0
                }
            }),
            40,
            20,
        );
        let left = frame.pixel(0, 10).expect("left edge");
        let right = frame.pixel(39, 10).expect("right edge");
        assert!(left[0] < 40, "left edge should be dark, found {:?}", left);
        assert!(
            right[0] > 215,
            "right edge should be light, found {:?}",
            right
        );
    }

    fn ink_bounds(frame: &RasterizedMotionFrame) -> Option<(u32, u32, u32, u32, u32)> {
        let mut bounds: Option<(u32, u32, u32, u32)> = None;
        let mut count = 0;
        for y in 0..frame.height() {
            for x in 0..frame.width() {
                if frame.pixel(x, y).is_some_and(|pixel| pixel[3] > 0) {
                    count += 1;
                    bounds = Some(match bounds {
                        None => (x, y, x, y),
                        Some((min_x, min_y, max_x, max_y)) => {
                            (min_x.min(x), min_y.min(y), max_x.max(x), max_y.max(y))
                        }
                    });
                }
            }
        }
        bounds.map(|(min_x, min_y, max_x, max_y)| (min_x, min_y, max_x, max_y, count))
    }

    #[test]
    fn a_boxed_text_node_wraps_inside_its_box_instead_of_overflowing_it() {
        let text = "Story that keeps going past the box edge";
        let boxed = text_frame(
            serde_json::json!({
                "node_id": "title",
                "kind": "text",
                "text": text,
                "position": {"x": 4, "y": 4},
                "size": {"width": 60, "height": 80},
                "font_size": 12,
                "fill": {"red": 255, "green": 255, "blue": 255}
            }),
            120,
            100,
        );
        let (min_x, _, max_x, max_y, ink) = ink_bounds(&boxed).expect("expected ink");
        assert!(min_x >= 4, "ink starts at {min_x}");
        // A 60-pixel box may not paint past x = 64, whatever the sentence length.
        assert!(max_x <= 64, "ink ends at {max_x}");
        // Wrapping is what lets a two-line block fit, so the block is taller than one
        // line of 12-pixel type and stays inside the box.
        assert!(max_y > 20, "ink ends at {max_y}");
        assert!(max_y < 4 + 80, "ink ends at {max_y}");
        assert!(ink > 40, "expected real glyph ink, found {ink}");
    }

    #[test]
    fn alignment_moves_the_ink_inside_the_box() {
        let node = |align: &str| {
            serde_json::json!({
                "node_id": "title",
                "kind": "text",
                "text": "Short",
                "position": {"x": 4, "y": 4},
                "size": {"width": 112, "height": 40},
                "font_size": 16,
                "text_align": align,
                "fill": {"red": 255, "green": 255, "blue": 255}
            })
        };
        let start = text_frame(node("start"), 120, 48);
        let centre = text_frame(node("center"), 120, 48);
        let end = text_frame(node("end"), 120, 48);
        let start_x = ink_bounds(&start).unwrap().0;
        let centre_x = ink_bounds(&centre).unwrap().0;
        let end_x = ink_bounds(&end).unwrap().0;
        assert!(
            start_x < centre_x && centre_x < end_x,
            "start {start_x} centre {centre_x} end {end_x}"
        );
    }

    #[test]
    fn tracking_widens_the_same_words() {
        let node = |spacing: f64| {
            serde_json::json!({
                "node_id": "title",
                "kind": "text",
                "text": "WIDE",
                "position": {"x": 2, "y": 4},
                "font_size": 16,
                "letter_spacing": spacing,
                "fill": {"red": 255, "green": 255, "blue": 255}
            })
        };
        let tight = text_frame(node(0.0), 200, 40);
        let loose = text_frame(node(3.0), 200, 40);
        assert!(
            ink_bounds(&loose).unwrap().2 > ink_bounds(&tight).unwrap().2,
            "loose {:#?} tight {:#?}",
            ink_bounds(&loose),
            ink_bounds(&tight)
        );
    }

    #[test]
    fn a_bolder_weight_lays_down_more_ink() {
        let node = |weight: &str| {
            serde_json::json!({
                "node_id": "title",
                "kind": "text",
                "text": "Weight",
                "position": {"x": 2, "y": 4},
                "font_size": 18,
                "font_weight": weight,
                "fill": {"red": 255, "green": 255, "blue": 255}
            })
        };
        let regular = text_frame(node("regular"), 160, 40);
        let bold = text_frame(node("bold"), 160, 40);
        assert!(
            ink_bounds(&bold).unwrap().4 > ink_bounds(&regular).unwrap().4,
            "bold {:?} regular {:?}",
            ink_bounds(&bold),
            ink_bounds(&regular)
        );
    }

    #[test]
    fn a_rotated_rectangle_paints_where_the_rotation_puts_it() {
        let mut value = serde_json::to_value(scene()).unwrap();
        value["nodes"] = serde_json::json!([{
            "node_id": "tilted",
            "kind": "rectangle",
            "position": {"x": 24, "y": 24},
            "size": {"width": 32, "height": 8},
            "fill": {"red": 255, "green": 0, "blue": 0},
            "rotation_degrees": 90.0
        }]);
        let scene = parse_motion_scene(&serde_json::to_vec(&value).unwrap()).unwrap();
        let frame =
            or_motion::evaluate_scene(&scene, or_core::RationalTime::new(0, 1).unwrap()).unwrap();
        let canvas = rasterize_motion_frame(&frame).unwrap();
        // A 90-degree rotation turns the wide bar into a tall one about its centre,
        // which is at (40, 28): the ink is x 36..44 and y 12..44.
        assert_eq!(canvas.pixel(40, 20).unwrap()[3], 255);
        assert_eq!(canvas.pixel(40, 40).unwrap()[3], 255);
        // The unrotated footprint, x 24..56 and y 24..32, is not what got painted.
        assert_eq!(canvas.pixel(20, 28), Some([0, 0, 0, 0]));
        assert_eq!(canvas.pixel(56, 28), Some([0, 0, 0, 0]));
        assert_eq!(canvas.pixel(56, 56), Some([0, 0, 0, 0]));
    }

    #[test]
    fn an_empty_or_absurd_canvas_is_refused() {
        // Evaluation refuses an invalid scene first, so mutate a valid frame instead
        // and exercise the rasteriser's own check.
        let mut frame =
            or_motion::evaluate_scene(&scene(), or_core::RationalTime::new(0, 1).unwrap()).unwrap();
        frame.canvas.width = 0;
        assert_eq!(
            rasterize_motion_frame(&frame).unwrap_err(),
            MotionRasterError::InvalidCanvas
        );
        frame.canvas.width = u32::MAX;
        assert_eq!(
            rasterize_motion_frame(&frame).unwrap_err(),
            MotionRasterError::InvalidCanvas
        );
        assert_eq!(
            MotionRasterError::InvalidCanvas.code(),
            "MOTION_INVALID_CANVAS"
        );
    }

    #[test]
    fn a_sequence_covers_the_half_open_interval_at_exact_frame_times() {
        // Four seconds at 2 fps is eight frames: 0, 0.5, ... 3.5, and never 4.0.
        let mut seen = Vec::new();
        let frames = for_each_motion_frame(&scene(), 2, 1, |index, canvas| {
            seen.push((index, canvas.width()));
            Ok(())
        })
        .unwrap();
        assert_eq!(frames, 8);
        assert_eq!(
            seen.iter().map(|(index, _)| *index).collect::<Vec<_>>(),
            (0..8).collect::<Vec<_>>()
        );

        // An exact rational rate, and a duration that does not divide evenly: a
        // partial final frame is still produced.
        let mut times = Vec::new();
        let scene = {
            let mut value = serde_json::to_value(scene()).unwrap();
            value["duration"] = serde_json::json!({"numerator": 1, "denominator": 1});
            parse_motion_scene(&serde_json::to_vec(&value).unwrap()).unwrap()
        };
        let frames = for_each_motion_frame(&scene, 3, 1, |index, _| {
            times.push(index);
            Ok(())
        })
        .unwrap();
        assert_eq!(frames, 3);
        assert_eq!(times, vec![0, 1, 2]);
    }

    #[test]
    fn an_absurd_frame_rate_or_length_is_refused_rather_than_attempted() {
        assert_eq!(
            for_each_motion_frame(&scene(), 0, 1, |_, _| Ok(())).unwrap_err(),
            MotionSequenceError::InvalidFrameRate
        );
        assert_eq!(
            for_each_motion_frame(&scene(), 1, 0, |_, _| Ok(())).unwrap_err(),
            MotionSequenceError::InvalidFrameRate
        );
        // Four hundred thousand frames is past the bound, and the bound is checked
        // before any frame is produced: a refused request must not do the work it is
        // refusing.
        let mut visited = 0;
        assert_eq!(
            for_each_motion_frame(&scene(), 100_000, 1, |_, _| {
                visited += 1;
                Ok(())
            })
            .unwrap_err(),
            MotionSequenceError::InvalidFrameRate
        );
        assert_eq!(visited, 0);
        assert_eq!(
            MotionSequenceError::InvalidFrameRate.code(),
            "MOTION_INVALID_FRAME_RATE"
        );
    }

    #[test]
    fn a_visitor_error_stops_the_sequence() {
        // A cancelled materialisation must not keep rendering frames it will discard.
        let mut visited = 0;
        let error = for_each_motion_frame(&scene(), 2, 1, |_, _| {
            visited += 1;
            if visited == 3 {
                return Err(MotionRasterError::InvalidCanvas);
            }
            Ok(())
        })
        .unwrap_err();
        assert_eq!(
            error,
            MotionSequenceError::Frame(MotionRasterError::InvalidCanvas)
        );
        assert_eq!(visited, 3);
    }

    #[test]
    fn a_parallel_sweep_produces_the_same_pixels_as_one_thread() {
        // An animated scene, so a frame delivered under the wrong index would show:
        // every frame here paints the same node at a different opacity.
        let mut value = serde_json::to_value(scene()).unwrap();
        value["animations"] = serde_json::json!([{
            "node_id": "under",
            "property": "opacity",
            "keyframes": [
                {"at": {"numerator": 0, "denominator": 1}, "value": 0.0},
                {"at": {"numerator": 4, "denominator": 1}, "value": 1.0},
            ],
            "easing": "ease_in_out",
        }]);
        let scene = parse_motion_scene(&serde_json::to_vec(&value).unwrap()).unwrap();

        let mut produced = Vec::new();
        let frames = for_each_motion_frame(&scene, 6, 1, |index, canvas| {
            produced.push((index, canvas.pixels().to_vec()));
            Ok(())
        })
        .unwrap();
        assert_eq!(frames, 24);
        assert_eq!(
            produced.iter().map(|(index, _)| *index).collect::<Vec<_>>(),
            (0..24).collect::<Vec<_>>()
        );

        for (index, pixels) in &produced {
            let time = frame_time(*index, 6, 1, scene.duration).unwrap();
            let frame = or_motion::evaluate_scene(&scene, time).unwrap();
            let expected = rasterize_motion_frame(&frame).unwrap();
            assert_eq!(pixels.as_slice(), expected.pixels(), "frame {index}");
        }
    }

    #[test]
    fn a_worker_count_is_bounded_and_leaves_the_visitor_a_core() {
        let cores = std::thread::available_parallelism().map_or(1, |count| count.get());
        let workers = raster_worker_count(10_000, 64, 64);
        assert!(workers >= 1);
        assert!(workers <= MAX_RASTER_WORKERS);
        assert!(workers <= cores.saturating_sub(1).max(1));
        // A single frame cannot be split, and a canvas that alone exceeds the in-flight
        // budget stays on one thread rather than stacking canvases.
        assert_eq!(raster_worker_count(1, 1920, 1080), 1);
        assert_eq!(raster_worker_count(1_000, 16_384, 16_384), 1);
        // The queue ahead of the visitor never holds more than twice the workers.
        assert!(in_flight_capacity(4, 64, 64, 1_000) <= 8);
        assert!(in_flight_capacity(4, 64, 64, 3) <= 3);
    }

    #[test]
    fn a_visitor_error_releases_workers_parked_ahead_of_it() {
        // 512x512 canvases with an in-flight budget of twice the workers: the workers
        // are certainly blocked in `send` when the visitor gives up, so this test hangs
        // if cancellation does not release them.
        let mut value = serde_json::to_value(scene()).unwrap();
        value["canvas"] = serde_json::json!({"width": 512, "height": 512});
        let scene = parse_motion_scene(&serde_json::to_vec(&value).unwrap()).unwrap();
        let mut visited = 0;
        let error = for_each_motion_frame(&scene, 30, 1, |_, _| {
            visited += 1;
            if visited == 2 {
                return Err(MotionRasterError::InvalidTextSize);
            }
            Ok(())
        })
        .unwrap_err();
        assert_eq!(
            error,
            MotionSequenceError::Frame(MotionRasterError::InvalidTextSize)
        );
        assert_eq!(visited, 2);
    }

    #[test]
    fn a_frame_encodes_to_a_png_a_decoder_can_read() {
        let canvas = raster();
        let png = encode_png(canvas.width(), canvas.height(), canvas.pixels()).unwrap();
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        // IHDR carries the size, bit depth 8 and colour type 6 (RGBA).
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(u32::from_be_bytes([png[16], png[17], png[18], png[19]]), 64);
        assert_eq!(u32::from_be_bytes([png[20], png[21], png[22], png[23]]), 64);
        assert_eq!(&png[24..29], &[8, 6, 0, 0, 0]);
        // The stream ends with IEND, and every chunk length fits the file.
        assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
        // The same frame always encodes to the same bytes: no timestamps, no
        // metadata, and stored deflate blocks.
        assert_eq!(
            png,
            encode_png(canvas.width(), canvas.height(), canvas.pixels()).unwrap()
        );
        // A canvas that does not match its buffer is refused rather than truncated.
        assert_eq!(
            encode_png(64, 64, &canvas.pixels()[..16]).unwrap_err(),
            MotionRasterError::InvalidCanvas
        );
    }

    #[test]
    fn a_highlighted_span_paints_a_different_colour_from_the_rest_of_the_line() {
        // The tokeniser's whole point is that a keyword is visibly not the rest of the
        // line, so the assertion is about two colours in one text node's ink.
        let source = b"let value = 41;";
        let scene = or_motion::scene_from_source(
            source,
            or_motion::CodeLanguage::Rust,
            &or_motion::CodeSceneOptions {
                canvas: or_motion::MotionCanvas {
                    width: 256,
                    height: 128,
                },
                font_size: 24.0,
                ..or_motion::CodeSceneOptions::default()
            },
        )
        .unwrap();
        let frame =
            or_motion::evaluate_scene(&scene, or_core::RationalTime::new(1, 1).unwrap()).unwrap();
        let canvas = rasterize_motion_frame(&frame).unwrap();
        let mut keyword_ink = 0;
        let mut number_ink = 0;
        let mut other_ink = 0;
        let keyword = or_motion::CodeTheme::OR_DARK.keyword;
        let number = or_motion::CodeTheme::OR_DARK.number;
        for y in 0..canvas.height() {
            for x in 0..canvas.width() {
                let Some(pixel) = canvas.pixel(x, y) else {
                    continue;
                };
                if pixel[3] == 0 {
                    continue;
                }
                if pixel[0] == keyword.red && pixel[1] == keyword.green && pixel[2] == keyword.blue
                {
                    keyword_ink += 1;
                } else if pixel[0] == number.red
                    && pixel[1] == number.green
                    && pixel[2] == number.blue
                {
                    number_ink += 1;
                } else {
                    other_ink += 1;
                }
            }
        }
        assert!(
            keyword_ink > 0,
            "expected keyword ink in the keyword colour"
        );
        assert!(number_ink > 0, "expected number ink in the number colour");
        assert!(
            other_ink > 0,
            "expected the rest of the line in the foreground colour"
        );
    }

    #[test]
    fn rasterising_the_same_frame_twice_produces_identical_pixels() {
        assert_eq!(raster().pixels(), raster().pixels());
    }
}

#[cfg(test)]
mod ink_extent_tests {
    use super::*;
    use or_motion::{MotionScene, parse_motion_scene};

    fn scene_with(nodes: serde_json::Value) -> MotionScene {
        let value = serde_json::json!({
            "format": "opencut-reinforced-motion-scene",
            "schema_version": 1,
            "scene_id": "11111111-1111-4111-8111-111111111111",
            "name": "ink",
            "duration": {"numerator": 1, "denominator": 1},
            "canvas": {"width": 200, "height": 100},
            "assets": [],
            "nodes": nodes,
            "animations": [],
        });
        parse_motion_scene(value.to_string().as_bytes()).expect("a valid probe scene")
    }

    fn text_node(id: &str, content: &str, x: f64, y: f64) -> serde_json::Value {
        serde_json::json!({
            "node_id": id,
            "kind": "text",
            "text": content,
            "position": {"x": x, "y": y},
            "font_size": 24,
            "fill": {"red": 255, "green": 255, "blue": 255, "alpha": 255}
        })
    }

    fn ink_of(scene: &MotionScene) -> BTreeMap<String, InkExtent> {
        let frame =
            or_motion::evaluate_scene(scene, or_core::RationalTime::new(0, 1).unwrap()).unwrap();
        let (_canvas, ink) = rasterize_motion_frame_with_ink(&frame, &BTreeMap::new()).unwrap();
        ink
    }

    #[test]
    fn ink_reports_where_the_pixels_are_not_where_the_box_is() {
        let scene = scene_with(serde_json::json!([text_node("t", "HELLO", 20.0, 20.0)]));
        let ink = ink_of(&scene);
        let extent = ink.get("t").expect("the text node drew something");
        let (left, top, right, bottom) = extent.bounds().unwrap();
        assert!(extent.pixels > 0, "the node painted pixels");
        assert_eq!(extent.clipped_pixels, 0, "nothing left the canvas");
        assert!(left >= 20 && top >= 20, "ink starts at the declared origin");
        assert!(right > left && bottom > top, "the box is not empty");
        // The declared box is a character-count estimate (5 x 24 x 0.56 = 67 px);
        // real shaped ink for "HELLO" is wider, which is exactly why an audit needs
        // the measurement instead of the estimate.
        assert_ne!(
            right - left,
            (5.0 * 24.0 * 0.56) as i32,
            "ink width is measured, not estimated"
        );
    }

    #[test]
    fn ink_outside_the_frame_is_reported_instead_of_clamped() {
        // Text placed near the right edge paints where no pixel exists. Clamping
        // would report "ends exactly at the edge", which reads as a clean fit.
        let scene = scene_with(serde_json::json!([text_node("t", "BOOM", 190.0, 20.0)]));
        let ink = ink_of(&scene);
        let extent = ink.get("t").expect("some of the text is on canvas");
        let (_, _, right, _) = extent.bounds().unwrap();
        assert!(
            right > 200,
            "the ink box records the overflow past the 200 px canvas: {right}"
        );
        assert!(
            extent.clipped_pixels > 0,
            "pixels that fell outside are counted"
        );
    }

    #[test]
    fn a_full_bleed_shape_inks_every_pixel_and_clips_none() {
        // The cheap path writes ink for a pixel the scan proved inside the canvas
        // without going through `blend`; this is the lane that says that shortcut
        // reports the same box. A 200x100 canvas covered by one rectangle must
        // report exactly the canvas, with nothing counted as clipped.
        let scene = scene_with(serde_json::json!([serde_json::json!({
            "node_id": "bg",
            "kind": "rectangle",
            "position": {"x": 0, "y": 0},
            "size": {"width": 200, "height": 100},
            "fill": {"red": 20, "green": 40, "blue": 60, "alpha": 255}
        })]));
        let ink = ink_of(&scene);
        let extent = ink.get("bg").expect("the background drew");
        assert_eq!(extent.bounds(), Some((0, 0, 200, 100)));
        assert_eq!(extent.pixels, 200 * 100);
        assert_eq!(extent.clipped_pixels, 0);
    }

    #[test]
    fn a_shape_that_overhangs_an_edge_counts_what_it_lost() {
        // The same shortcut, on the path where the scan starts outside the canvas:
        // a negative row and a negative column must be counted as clipped ink and
        // must never be turned into a pixel offset.
        let scene = scene_with(serde_json::json!([serde_json::json!({
            "node_id": "bg",
            "kind": "rectangle",
            "position": {"x": -20, "y": -10},
            "size": {"width": 100, "height": 60},
            "fill": {"red": 200, "green": 0, "blue": 0, "alpha": 255}
        })]));
        let ink = ink_of(&scene);
        let extent = ink.get("bg").expect("part of the shape is on canvas");
        assert_eq!(extent.bounds(), Some((-20, -10, 80, 50)));
        assert_eq!(extent.pixels, 80 * 50);
        assert_eq!(extent.clipped_pixels, 100 * 60 - 80 * 50);
    }

    #[test]
    fn a_rotated_shape_paints_past_its_unrotated_band() {
        // The scan bounds are the rotated footprint, `|w/2*cos| + |h/2*sin|` by
        // `|w/2*sin| + |h/2*cos|`. This lane is what proves the narrowing is not a
        // *clip*: a long thin bar rotated 45 degrees reaches higher and lower than
        // its own height, so a bound computed from the unrotated box would cut its
        // tips off. The bar is deliberately long (400x6) so the tip stands well
        // outside an unrotated band of +/- 3 rows.
        // A canvas that holds the rotated bar whole, so the ink box is a property of
        // the projection rather than of the canvas edge.
        let value = serde_json::json!({
            "format": "opencut-reinforced-motion-scene",
            "schema_version": 1,
            "scene_id": "22222222-2222-4222-8222-222222222222",
            "name": "rotated bar",
            "duration": {"numerator": 1, "denominator": 1},
            "canvas": {"width": 400, "height": 400},
            "assets": [],
            "nodes": [{
                "node_id": "bar",
                "kind": "rectangle",
                "position": {"x": 0, "y": 197},
                "size": {"width": 400, "height": 6},
                "rotation_degrees": 45,
                "fill": {"red": 255, "green": 255, "blue": 255, "alpha": 255}
            }],
            "animations": [],
        });
        let scene =
            or_motion::parse_motion_scene(value.to_string().as_bytes()).expect("a valid scene");
        let frame =
            or_motion::evaluate_scene(&scene, or_core::RationalTime::new(0, 1).unwrap()).unwrap();
        let canvas = rasterize_motion_frame(&frame).unwrap();
        let ink = ink_of(&scene);
        let extent = ink.get("bar").expect("the bar drew");
        let (_, top, _, bottom) = extent.bounds().unwrap();
        // A 400 px bar at 45 degrees spans about +/- 141 px vertically around its
        // centre, and the node's own box only occupies 6 rows; if the projection
        // were missing, `top` and `bottom` would sit within a few pixels of it.
        assert!(
            bottom - top > 250,
            "the rotated tips were cut: {top}..{bottom}"
        );
        // And the pixels exist out there, not merely the recorded box.
        let row = u32::try_from(top + 4).expect("a row inside the ink");
        let inked = (0..canvas.width())
            .filter(|x| canvas.pixel(*x, row).is_some_and(|pixel| pixel[3] > 0))
            .count();
        assert!(inked > 0, "no pixels on the topmost inked row");
    }

    #[test]
    fn the_ordinary_path_and_the_ink_path_produce_the_same_pixels() {
        // The optimisation moved ink bookkeeping out of `blend` for the ordinary
        // path entirely. That is only safe if asking for ink cannot change a pixel,
        // so this lane renders the same frame both ways and compares bytes rather
        // than a sample.
        let scene = scene_with(serde_json::json!([
            serde_json::json!({
                "node_id": "card",
                "kind": "rectangle",
                "position": {"x": 10, "y": 10},
                "size": {"width": 120, "height": 80},
                "rotation_degrees": 20,
                "corner_radius": 12,
                "fill": {"red": 30, "green": 90, "blue": 150, "alpha": 200},
                "stroke": {"red": 255, "green": 255, "blue": 255, "alpha": 255},
                "stroke_width": 3
            }),
            text_node("t", "INK", 20.0, 100.0)
        ]));
        let frame =
            or_motion::evaluate_scene(&scene, or_core::RationalTime::new(0, 1).unwrap()).unwrap();
        let plain = rasterize_motion_frame(&frame).unwrap();
        let (inked, ink) = rasterize_motion_frame_with_ink(&frame, &BTreeMap::new()).unwrap();
        assert_eq!(plain.pixels(), inked.pixels());
        assert!(ink.contains_key("card"), "the card is attributed");
        assert!(ink.contains_key("t"), "the text is attributed");
    }

    #[test]
    fn a_node_that_draws_nothing_has_no_bounds() {
        let scene = scene_with(serde_json::json!([serde_json::json!({
            "node_id": "hidden",
            "kind": "text",
            "text": "GONE",
            "position": {"x": 20, "y": 20},
            "font_size": 24,
            "opacity": 0.0,
            "fill": {"red": 255, "green": 255, "blue": 255, "alpha": 255}
        })]));
        let ink = ink_of(&scene);
        let extent = ink.get("hidden").copied().unwrap_or_default();
        assert_eq!(extent.pixels, 0);
        assert_eq!(extent.bounds(), None);
    }
}

/// A cancellation stops the sweep between frames and says so.
#[cfg(test)]
mod cancellation_tests {
    use super::{
        MotionScene, MotionSequenceError, for_each_motion_frame_cancellable, motion_frame_count,
    };
    use std::sync::atomic::AtomicBool;

    fn scene() -> MotionScene {
        super::tests::scene()
    }

    /// A cancelled sweep stops early and answers `Cancelled` rather than a raster error.
    ///
    /// The distinction is the whole point: a surface that could not tell "somebody asked me to
    /// stop" from "the canvas could not be drawn" would report a cancellation as a defect.
    #[test]
    fn a_cancelled_sweep_stops_early_and_says_it_was_cancelled() {
        let scene = scene();
        let flag = AtomicBool::new(true);
        let mut visited = 0_u64;
        let error = for_each_motion_frame_cancellable(
            &scene,
            30,
            1,
            &std::collections::BTreeMap::new(),
            Some(&flag),
            |_, _| {
                visited += 1;
                Ok(())
            },
        )
        .expect_err("a sweep asked to stop before its first frame must not report success");
        assert_eq!(error, MotionSequenceError::Cancelled);
        assert_eq!(visited, 0, "no frame should have been handed over");
    }

    /// With the flag down the same call draws every frame, so the branch above is not simply
    /// "the cancellable entry never draws".
    #[test]
    fn a_sweep_with_the_flag_down_draws_every_frame() {
        let scene = scene();
        let flag = AtomicBool::new(false);
        let mut visited = 0_u64;
        let drawn = for_each_motion_frame_cancellable(
            &scene,
            30,
            1,
            &std::collections::BTreeMap::new(),
            Some(&flag),
            |_, _| {
                visited += 1;
                Ok(())
            },
        )
        .expect("an uncancelled sweep draws");
        assert!(drawn > 1, "the fixture must produce more than one frame");
        assert_eq!(drawn, visited);
        let total = motion_frame_count(&scene, 30, 1).expect("the count");
        assert_eq!(
            total, drawn,
            "the published count must match what was drawn"
        );
    }
}
