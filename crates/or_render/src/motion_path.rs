//! Drawing a vector path on the CPU canvas.
//!
//! A path is drawn from typed segments, so everything here works on numbers the
//! scene already validated: no parser, no string, no file. Curves are FLATTENED
//! into line segments with a fixed subdivision count rather than an adaptive one,
//! because an adaptive tolerance makes the output depend on how large a shape
//! happens to be drawn — and the preview and the export must agree pixel for pixel
//! on the same scene. A fixed count is coarse for a tiny curve and fine for a large
//! one, which is the trade this project already made for easing curves.
//!
//! Filling is a scanline over the flattened contours with the path's own fill rule.
//! `nonzero` counts direction, so two overlapping contours drawn the same way stay
//! solid; `even_odd` counts crossings, so the same two cancel. That difference is
//! why the rule is stored on the path instead of assumed.

use crate::motion::{Canvas, rgba};
use or_motion::{MotionFillRule, MotionInstruction, MotionPath, MotionPathSegment};

/// How many straight pieces one curve becomes. Sixteen is enough that a 1000 px
/// arc shows no facet, and small enough that a path of a thousand segments is
/// still cheap to flatten every frame.
const CURVE_SUBDIVISIONS: usize = 16;

/// One flattened contour: a run of points, plus whether it was closed.
struct Contour {
    points: Vec<(f64, f64)>,
    closed: bool,
}

/// Draws one path instruction.
pub(crate) fn draw_motion_path(
    canvas: &mut Canvas,
    instruction: &MotionInstruction,
    path: &MotionPath,
) {
    let contours = flatten(instruction, path);
    if contours.iter().all(|contour| contour.points.len() < 2) {
        return;
    }

    if let Some(fill) = instruction.fill {
        let color = rgba(fill, instruction.opacity);
        // A gradient on a path would need the path's own box to normalise against;
        // the flat fill is used instead rather than drawing a gradient nobody
        // asked for in the wrong coordinates.
        fill_contours(canvas, &contours, path.fill_rule, color);
    }

    if let Some(stroke) = instruction.stroke {
        let width = instruction.stroke_width.max(0.0);
        if width > 0.0 {
            let color = rgba(stroke, instruction.opacity);
            stroke_contours(canvas, &contours, width, color);
        }
    }
}

/// Turns the segments into polylines in canvas pixels.
///
/// `position` translates the drawing, and rotation and scale act about the
/// geometry's own centre, which is what makes a path behave like the other shapes
/// when it is animated.
fn flatten(instruction: &MotionInstruction, path: &MotionPath) -> Vec<Contour> {
    let (center_x, center_y) = match path.bounds() {
        Some((min_x, min_y, max_x, max_y)) => ((min_x + max_x) / 2.0, (min_y + max_y) / 2.0),
        None => return Vec::new(),
    };
    let radians = instruction.rotation_degrees.to_radians();
    let (sin, cos) = radians.sin_cos();
    let transform = |point: (f64, f64)| -> (f64, f64) {
        // Scale about the geometry's own centre, THEN turn about it. The inverse
        // order would not cancel only because the two are separate steps; writing
        // this as an unrotate followed by a rotate would be the identity, which is a
        // mistake worth naming because it looks like a transform.
        let local_x = (point.0 - center_x) * instruction.scale;
        let local_y = (point.1 - center_y) * instruction.scale;
        (
            center_x + local_x * cos - local_y * sin + instruction.position.x,
            center_y + local_x * sin + local_y * cos + instruction.position.y,
        )
    };

    let mut contours: Vec<Contour> = Vec::new();
    let mut current: Vec<(f64, f64)> = Vec::new();
    let mut cursor: (f64, f64) = (0.0, 0.0);
    let mut start: (f64, f64) = (0.0, 0.0);
    for segment in &path.segments {
        match *segment {
            MotionPathSegment::MoveTo { x, y } => {
                if current.len() > 1 {
                    contours.push(Contour {
                        points: std::mem::take(&mut current),
                        closed: false,
                    });
                } else {
                    current.clear();
                }
                cursor = transform((x, y));
                start = cursor;
                current.push(cursor);
            }
            MotionPathSegment::LineTo { x, y } => {
                cursor = transform((x, y));
                current.push(cursor);
            }
            MotionPathSegment::QuadTo { cx, cy, x, y } => {
                let control = (cx, cy);
                let end = (x, y);
                for step in 1..=CURVE_SUBDIVISIONS {
                    let t = step as f64 / CURVE_SUBDIVISIONS as f64;
                    let point = quadratic_point(cursor, control, end, t);
                    current.push(transform(point));
                }
                cursor = transform(end);
            }
            MotionPathSegment::CubicTo {
                c1x,
                c1y,
                c2x,
                c2y,
                x,
                y,
            } => {
                let first = (c1x, c1y);
                let second = (c2x, c2y);
                let end = (x, y);
                for step in 1..=CURVE_SUBDIVISIONS {
                    let t = step as f64 / CURVE_SUBDIVISIONS as f64;
                    let point = cubic_point(cursor, first, second, end, t);
                    current.push(transform(point));
                }
                cursor = transform(end);
            }
            MotionPathSegment::Close => {
                if current.len() > 1 {
                    contours.push(Contour {
                        points: std::mem::take(&mut current),
                        closed: true,
                    });
                } else {
                    current.clear();
                }
                cursor = start;
                // A contour after `close` continues from where the closed one
                // started, which is what SVG's own `Z` does.
                current.push(cursor);
            }
        }
    }
    if current.len() > 1 {
        contours.push(Contour {
            points: current,
            closed: false,
        });
    }
    contours
}

fn quadratic_point(from: (f64, f64), control: (f64, f64), to: (f64, f64), t: f64) -> (f64, f64) {
    let inverse = 1.0 - t;
    (
        inverse * inverse * from.0 + 2.0 * inverse * t * control.0 + t * t * to.0,
        inverse * inverse * from.1 + 2.0 * inverse * t * control.1 + t * t * to.1,
    )
}

fn cubic_point(
    from: (f64, f64),
    first: (f64, f64),
    second: (f64, f64),
    to: (f64, f64),
    t: f64,
) -> (f64, f64) {
    let inverse = 1.0 - t;
    let a = inverse * inverse * inverse;
    let b = 3.0 * inverse * inverse * t;
    let c = 3.0 * inverse * t * t;
    let d = t * t * t;
    (
        a * from.0 + b * first.0 + c * second.0 + d * to.0,
        a * from.1 + b * first.1 + c * second.1 + d * to.1,
    )
}

/// Every edge of every contour, as `(from, to)`, with a closing edge for a closed
/// contour so a ring has an inside.
fn edges(contours: &[Contour]) -> Vec<((f64, f64), (f64, f64))> {
    let mut edges = Vec::new();
    for contour in contours {
        for pair in contour.points.windows(2) {
            let [from, to] = pair else { continue };
            edges.push((*from, *to));
        }
        if contour.closed
            && let (Some(first), Some(last)) = (contour.points.first(), contour.points.last())
            && first != last
        {
            edges.push((*last, *first));
        }
    }
    edges
}

/// Scanline fill over the flattened contours.
fn fill_contours(canvas: &mut Canvas, contours: &[Contour], rule: MotionFillRule, color: [f64; 4]) {
    if color[3] <= 0.0 {
        return;
    }
    let edges = edges(contours);
    if edges.is_empty() {
        return;
    }
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for (from, to) in &edges {
        min_y = min_y.min(from.1).min(to.1);
        max_y = max_y.max(from.1).max(to.1);
    }
    let first_row = min_y.floor().max(0.0);
    let last_row = max_y.ceil().min(canvas.height_pixels() as f64 - 1.0);
    if first_row > last_row {
        return;
    }
    let mut crossings: Vec<(f64, i32)> = Vec::new();
    for row in first_row as i64..=last_row as i64 {
        let scan_y = row as f64 + 0.5;
        crossings.clear();
        for (from, to) in &edges {
            let (x0, y0) = *from;
            let (x1, y1) = *to;
            if (y0 <= scan_y) == (y1 <= scan_y) {
                continue;
            }
            let t = (scan_y - y0) / (y1 - y0);
            crossings.push((x0 + (x1 - x0) * t, if y1 > y0 { 1 } else { -1 }));
        }
        if crossings.len() < 2 {
            continue;
        }
        crossings.sort_by(|left, right| left.0.total_cmp(&right.0));
        let mut winding = 0;
        for pair in crossings.windows(2) {
            winding += pair[0].1;
            let inside = match rule {
                MotionFillRule::NonZero => winding != 0,
                MotionFillRule::EvenOdd => winding % 2 != 0,
            };
            if !inside {
                continue;
            }
            let start = pair[0].0.ceil() as i64;
            let end = pair[1].0.floor() as i64;
            for column in start..=end {
                canvas.blend(column, row, color);
            }
        }
    }
}

/// Draws the outline as thick segments: a point is on the outline when its distance
/// to some edge is within half the width. Coarse, deterministic, and the same rule
/// the arrow's shaft already uses.
fn stroke_contours(canvas: &mut Canvas, contours: &[Contour], width: f64, color: [f64; 4]) {
    if color[3] <= 0.0 {
        return;
    }
    let half = (width / 2.0).max(0.5);
    for (from, to) in edges(contours) {
        let min_x = (from.0.min(to.0) - half).floor() as i64;
        let max_x = (from.0.max(to.0) + half).ceil() as i64;
        let min_y = (from.1.min(to.1) - half).floor() as i64;
        let max_y = (from.1.max(to.1) + half).ceil() as i64;
        let delta_x = to.0 - from.0;
        let delta_y = to.1 - from.1;
        let length_squared = delta_x * delta_x + delta_y * delta_y;
        if length_squared <= f64::EPSILON {
            continue;
        }
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let point_x = x as f64 + 0.5;
                let point_y = y as f64 + 0.5;
                let t = (((point_x - from.0) * delta_x + (point_y - from.1) * delta_y)
                    / length_squared)
                    .clamp(0.0, 1.0);
                let nearest_x = from.0 + delta_x * t;
                let nearest_y = from.1 + delta_y * t;
                let distance = (point_x - nearest_x).hypot(point_y - nearest_y);
                if distance <= half {
                    canvas.blend(x, y, color);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::motion::{rasterize_motion_frame, rasterize_motion_frame_with_images};
    use or_motion::{MotionScene, parse_motion_scene};
    use std::collections::BTreeMap;

    /// A 64x64 scene with one path node, so a test can name exact pixels.
    fn scene_with(node: serde_json::Value) -> MotionScene {
        let scene = serde_json::json!({
            "format": "opencut-reinforced-motion-scene",
            "schema_version": 5,
            "scene_id": "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f",
            "name": "Path probe",
            "duration": {"numerator": 2, "denominator": 1},
            "canvas": {"width": 64, "height": 64},
            "assets": [],
            "nodes": [node],
            "animations": []
        });
        parse_motion_scene(&serde_json::to_vec(&scene).unwrap()).expect("the scene parses")
    }

    fn pixels(scene: &MotionScene) -> Vec<u8> {
        let frame = or_motion::evaluate_scene(scene, or_core::RationalTime::new(0, 1).unwrap())
            .expect("the scene evaluates");
        rasterize_motion_frame_with_images(&frame, &BTreeMap::new())
            .expect("the frame rasterises")
            .pixels()
            .to_vec()
    }

    fn at(buffer: &[u8], x: usize, y: usize) -> [u8; 4] {
        let offset = (y * 64 + x) * 4;
        [
            buffer[offset],
            buffer[offset + 1],
            buffer[offset + 2],
            buffer[offset + 3],
        ]
    }

    fn square(extra: serde_json::Value) -> serde_json::Value {
        let mut node = serde_json::json!({
            "node_id": "shape",
            "kind": "path",
            "position": {"x": 0, "y": 0},
            "fill": {"red": 255, "green": 0, "blue": 0},
            "path": {"segments": [
                {"op": "move_to", "x": 8, "y": 8},
                {"op": "line_to", "x": 40, "y": 8},
                {"op": "line_to", "x": 40, "y": 40},
                {"op": "line_to", "x": 8, "y": 40},
                {"op": "close"}
            ]}
        });
        for (key, value) in extra.as_object().expect("object") {
            node[key] = value.clone();
        }
        node
    }

    #[test]
    fn a_closed_path_is_filled_and_not_only_outlined() {
        let buffer = pixels(&scene_with(square(serde_json::json!({}))));
        // The interior is the whole point: an outline-only implementation would
        // leave this transparent while still drawing four edges.
        assert_eq!(at(&buffer, 24, 24), [255, 0, 0, 255]);
        assert_eq!(at(&buffer, 9, 9), [255, 0, 0, 255]);
        // Outside stays clear, so the fill is not the whole canvas.
        assert_eq!(at(&buffer, 2, 2), [0, 0, 0, 0]);
        assert_eq!(at(&buffer, 50, 50), [0, 0, 0, 0]);
    }

    #[test]
    fn an_open_path_is_not_filled() {
        // The same three lines without `close`: a polygon that was never closed
        // encloses nothing, so a scanline that fills it is inventing a shape.
        let open = serde_json::json!({
            "node_id": "shape",
            "kind": "path",
            "position": {"x": 0, "y": 0},
            "fill": {"red": 255, "green": 0, "blue": 0},
            "path": {"segments": [
                {"op": "move_to", "x": 8, "y": 8},
                {"op": "line_to", "x": 40, "y": 8},
                {"op": "line_to", "x": 40, "y": 40},
                {"op": "line_to", "x": 8, "y": 40}
            ]}
        });
        let buffer = pixels(&scene_with(open));
        assert_eq!(at(&buffer, 24, 24), [0, 0, 0, 0]);
    }

    #[test]
    fn even_odd_cancels_an_overlap_that_nonzero_keeps() {
        // Two squares drawn the same direction, overlapping in the middle.
        let inner = serde_json::json!([
            {"op": "move_to", "x": 20, "y": 20},
            {"op": "line_to", "x": 52, "y": 20},
            {"op": "line_to", "x": 52, "y": 52},
            {"op": "line_to", "x": 20, "y": 52},
            {"op": "close"}
        ]);
        let mut segments = square(serde_json::json!({}))["path"]["segments"].clone();
        let extra = inner.as_array().unwrap();
        segments
            .as_array_mut()
            .unwrap()
            .extend(extra.iter().cloned());
        let nonzero = serde_json::json!({
            "node_id": "shape",
            "kind": "path",
            "position": {"x": 0, "y": 0},
            "fill": {"red": 255, "green": 0, "blue": 0},
            "path": {"segments": segments.clone()}
        });
        let even_odd = serde_json::json!({
            "node_id": "shape",
            "kind": "path",
            "position": {"x": 0, "y": 0},
            "fill": {"red": 255, "green": 0, "blue": 0},
            "path": {"segments": segments, "fill_rule": "even_odd"}
        });
        // Inside only one square, both rules ink.
        assert_eq!(
            at(&pixels(&scene_with(nonzero.clone())), 12, 12),
            [255, 0, 0, 255]
        );
        assert_eq!(
            at(&pixels(&scene_with(even_odd.clone())), 12, 12),
            [255, 0, 0, 255]
        );
        // In the overlap, the two rules disagree — which is what the field is for.
        assert_eq!(at(&pixels(&scene_with(nonzero)), 30, 30), [255, 0, 0, 255]);
        assert_eq!(at(&pixels(&scene_with(even_odd)), 30, 30), [0, 0, 0, 0]);
    }

    #[test]
    fn a_stroke_draws_its_outline_where_nothing_is_filled() {
        let stroke = square(serde_json::json!({
            "fill": null,
            "stroke": {"red": 0, "green": 0, "blue": 255},
            "stroke_width": 3
        }));
        let buffer = pixels(&scene_with(stroke));
        // On the edge: inked. In the middle: untouched, because there is no fill.
        assert_eq!(at(&buffer, 8, 24), [0, 0, 255, 255]);
        assert_eq!(at(&buffer, 24, 24), [0, 0, 0, 0]);
    }

    #[test]
    fn a_shape_with_no_fill_and_no_stroke_draws_nothing() {
        let empty = square(serde_json::json!({ "fill": null }));
        let buffer = pixels(&scene_with(empty));
        assert!(buffer.iter().all(|byte| *byte == 0), "something was drawn");
    }

    #[test]
    fn a_curve_is_drawn_between_its_endpoints_rather_than_as_one_line() {
        // A cubic that bulges upward. A flattener that ignores the control points
        // draws a straight line between (8,40) and (56,40) and leaves the bulge
        // empty; a correct one inks a pixel near the top of the arc.
        let arc = serde_json::json!({
            "node_id": "shape",
            "kind": "path",
            "position": {"x": 0, "y": 0},
            "stroke": {"red": 0, "green": 255, "blue": 0},
            "stroke_width": 2,
            "path": {"segments": [
                {"op": "move_to", "x": 8, "y": 40},
                {"op": "cubic_to", "c1x": 8, "c1y": 8, "c2x": 56, "c2y": 8, "x": 56, "y": 40}
            ]}
        });
        let buffer = pixels(&scene_with(arc));
        // The apex of this curve is y = 16 at x = 32 (0.125*40 + 3*0.25*0.5*8
        // twice, plus the two end weights), so the middle of the arc is up there.
        assert_eq!(at(&buffer, 32, 16), [0, 255, 0, 255]);
        // The straight line the curve replaced would have inked the baseline.
        assert_eq!(at(&buffer, 32, 40), [0, 0, 0, 0]);
    }

    #[test]
    fn a_path_moves_with_the_node_position() {
        let moved = square(serde_json::json!({ "position": {"x": 8, "y": 8} }));
        let buffer = pixels(&scene_with(moved));
        // The square's own geometry is 8..40 around the origin, so a node placed at
        // (8,8) inks from 16; the old corner is empty.
        assert_eq!(at(&buffer, 8, 8), [0, 0, 0, 0]);
        assert_eq!(at(&buffer, 16, 16), [255, 0, 0, 255]);
    }

    #[test]
    fn a_path_rotation_turns_its_ink_about_its_own_centre() {
        // A bar 32 wide and 12 tall, NOT a square: turning a square by 90 degrees
        // about its own centre maps it onto itself, so it would prove nothing. The
        // bar's centre is (24,14) and its long axis is horizontal; after a quarter
        // turn the long axis is vertical.
        let bar = serde_json::json!({
            "node_id": "shape",
            "kind": "path",
            "position": {"x": 0, "y": 0},
            "fill": {"red": 255, "green": 0, "blue": 0},
            "path": {"segments": [
                {"op": "move_to", "x": 8, "y": 8},
                {"op": "line_to", "x": 40, "y": 8},
                {"op": "line_to", "x": 40, "y": 20},
                {"op": "line_to", "x": 8, "y": 20},
                {"op": "close"}
            ]}
        });
        let upright = pixels(&scene_with(bar.clone()));
        // Far along the bar's long axis, low: inked unturned.
        assert_eq!(at(&upright, 36, 14), [255, 0, 0, 255]);
        // Far along the axis that is short, high above the centre: clear unturned.
        assert_eq!(at(&upright, 24, 28), [0, 0, 0, 0]);

        let mut turned = bar;
        turned["rotation_degrees"] = serde_json::json!(90);
        let rotated = pixels(&scene_with(turned));
        // The same two pixels swap, which is what a turn about the geometry's own
        // centre means.
        assert_eq!(at(&rotated, 36, 14), [0, 0, 0, 0]);
        // The bar is 32 long, so a quarter turn about (24,14) reaches y = 30.
        assert_eq!(at(&rotated, 24, 28), [255, 0, 0, 255]);
        // The centre is inside the bar either way, so it stays inked.
        assert_eq!(at(&rotated, 24, 14), [255, 0, 0, 255]);
    }

    #[test]
    fn the_same_path_renders_identically_twice() {
        // The preview/export parity rule in one line: a fixed subdivision count and a
        // scanline have no tolerance to vary, so this cannot drift.
        let scene = scene_with(square(serde_json::json!({})));
        assert_eq!(pixels(&scene), pixels(&scene));
        // And the rasteriser's own entry point agrees with the frame helper.
        let frame =
            or_motion::evaluate_scene(&scene, or_core::RationalTime::new(0, 1).unwrap()).unwrap();
        assert_eq!(
            rasterize_motion_frame(&frame).unwrap().pixels(),
            pixels(&scene).as_slice()
        );
    }
}
