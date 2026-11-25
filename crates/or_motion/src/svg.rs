//! Turning an SVG document into scene nodes.
//!
//! An SVG arrives as untrusted text: it can name a filter, a pattern, an external
//! font or a nested document. This reads it through `usvg` — the parser the tree
//! already carries for rasterising a vector at import — and keeps only what a scene
//! can DRAW as geometry: outlines, their flat paint, and their transforms. A filter,
//! a mask, a clip or a gradient is dropped rather than approximated, and the import
//! says so, because a drawing that silently loses its shading is worse than one that
//! reports what it left behind.
//!
//! Everything becomes a `path` node. A rectangle stays a path, an ellipse stays a
//! path: one node kind means one drawing rule, and an editor that can move a point
//! can already change what an imported logo looks like.

use crate::{
    MAX_MOTION_NODES, MAX_MOTION_PATH_COORDINATE, MAX_MOTION_PATH_SEGMENTS, MOTION_SCENE_FORMAT,
    MOTION_SCENE_SCHEMA_VERSION, MotionCanvas, MotionColor, MotionFillRule, MotionNode,
    MotionNodeKind, MotionPath, MotionPathSegment, MotionPoint, MotionScene,
};
use or_core::RationalTime;

/// The most bytes one SVG may hold. A drawing is authored text; four megabytes is
/// already an unusually detailed one.
pub const MAX_SVG_BYTES: usize = 4 * 1024 * 1024;

/// The largest edge an imported document is drawn at, so a document that declares a
/// 100 000 px canvas lands on a scene a person can see.
pub const MAX_SVG_CANVAS_EDGE: u32 = 8_192;

/// What an import produced, and what it had to leave behind.
#[derive(Clone, Debug, PartialEq)]
pub struct SvgScene {
    pub scene: MotionScene,
    /// What the document asked for that a scene cannot draw: a filter, a clip path,
    /// a gradient, an embedded raster image or text.
    pub dropped: Vec<String>,
}

/// Why a document could not become a scene.
#[derive(Clone, Debug, PartialEq)]
pub struct SvgSceneError {
    message: String,
}

impl SvgSceneError {
    fn new(message: String) -> Self {
        Self { message }
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub const fn code(&self) -> &'static str {
        "MOTION_SVG_UNREADABLE"
    }
}

/// Reads SVG bytes into a scene of path nodes.
///
/// `duration_milliseconds` is the scene length the caller wants; the import draws no
/// animation, because an SVG that animates with SMIL or a script is exactly the
/// procedural content ADR 0007 keeps out of a scene.
pub fn scene_from_svg(
    bytes: &[u8],
    name: &str,
    duration_milliseconds: u64,
) -> Result<SvgScene, SvgSceneError> {
    if bytes.len() > MAX_SVG_BYTES {
        return Err(SvgSceneError::new(format!(
            "the document is larger than {MAX_SVG_BYTES} bytes"
        )));
    }
    let options = usvg::Options::default();
    let tree = usvg::Tree::from_data(bytes, &options)
        .map_err(|error| SvgSceneError::new(format!("this file is not readable SVG: {error}")))?;
    let size = tree.size();
    let width = f64::from(size.width()).max(1.0);
    let height = f64::from(size.height()).max(1.0);
    let scale = (f64::from(MAX_SVG_CANVAS_EDGE) / width.max(height)).min(1.0);
    let canvas = MotionCanvas {
        width: (width * scale).round().max(1.0) as u32,
        height: (height * scale).round().max(1.0) as u32,
    };

    let mut nodes = Vec::new();
    let mut dropped: Vec<String> = Vec::new();
    walk(tree.root(), scale, &mut nodes, &mut dropped)?;
    if nodes.is_empty() {
        // The reason is worth keeping: a document whose only shapes were filtered or
        // gradient-filled IS readable, and saying so is the difference between "your
        // file is broken" and "everything in it needed something a scene cannot draw".
        let mut message = "the document draws no geometry a scene can hold".to_owned();
        if !dropped.is_empty() {
            message.push_str(&format!(": {}", dropped.join("; ")));
        }
        return Err(SvgSceneError::new(message));
    }

    let duration = RationalTime::new(duration_milliseconds as i64, 1000)
        .map_err(|_| SvgSceneError::new("the requested duration is not a valid time".to_owned()))?;
    Ok(SvgScene {
        scene: MotionScene {
            format: MOTION_SCENE_FORMAT.to_owned(),
            schema_version: MOTION_SCENE_SCHEMA_VERSION,
            scene_id: scene_id_for(bytes),
            name: name.to_owned(),
            duration,
            canvas,
            assets: Vec::new(),
            nodes,
            animations: Vec::new(),
            camera: None,
        },
        dropped,
    })
}

fn walk(
    group: &usvg::Group,
    scale: f64,
    nodes: &mut Vec<MotionNode>,
    dropped: &mut Vec<String>,
) -> Result<(), SvgSceneError> {
    if !group.filters().is_empty() {
        note_once(dropped, "a filter was left out");
    }
    if group.clip_path().is_some() {
        note_once(dropped, "a clip path was left out");
    }
    if group.mask().is_some() {
        note_once(dropped, "a mask was left out");
    }
    for child in group.children() {
        if nodes.len() >= MAX_MOTION_NODES {
            return Err(SvgSceneError::new(format!(
                "the document draws more than {MAX_MOTION_NODES} shapes"
            )));
        }
        match child {
            usvg::Node::Group(inner) => walk(inner, scale, nodes, dropped)?,
            usvg::Node::Path(path) => {
                if let Some(node) = path_node(path, scale, nodes.len(), dropped) {
                    nodes.push(node);
                }
            }
            usvg::Node::Image(_) => note_once(dropped, "an embedded image was left out"),
            usvg::Node::Text(_) => note_once(dropped, "text was left out"),
        }
    }
    Ok(())
}

fn note_once(dropped: &mut Vec<String>, note: &str) {
    if !dropped.iter().any(|existing| existing == note) {
        dropped.push(note.to_owned());
    }
}

/// One visible path becomes one node.
///
/// The two ways an SVG hides a shape are not the same thing, and only one of them
/// is filtered by the parser: `display="none"` is dropped while `usvg` parses, while
/// `visibility="hidden"` leaves the element in place with a flag set. That flag is
/// what this tests, which is why the lane that imports a hidden shape uses
/// `visibility` rather than `display` — with `display` it would pass for a function
/// that never checked anything.
fn path_node(
    path: &usvg::Path,
    scale: f64,
    index: usize,
    dropped: &mut Vec<String>,
) -> Option<MotionNode> {
    if !path.is_visible() {
        return None;
    }
    let transform = path.abs_transform();
    let mut segments = Vec::new();
    for segment in path.data().segments() {
        if segments.len() > MAX_MOTION_PATH_SEGMENTS {
            note_once(dropped, "a shape with too many segments was clipped");
            break;
        }
        let segment = match segment {
            tiny_skia_path::PathSegment::MoveTo(point) => {
                let (x, y) = place(transform, point.x, point.y, scale);
                MotionPathSegment::MoveTo { x, y }
            }
            tiny_skia_path::PathSegment::LineTo(point) => {
                let (x, y) = place(transform, point.x, point.y, scale);
                MotionPathSegment::LineTo { x, y }
            }
            tiny_skia_path::PathSegment::QuadTo(control, point) => {
                let (cx, cy) = place(transform, control.x, control.y, scale);
                let (x, y) = place(transform, point.x, point.y, scale);
                MotionPathSegment::QuadTo { cx, cy, x, y }
            }
            tiny_skia_path::PathSegment::CubicTo(first, second, point) => {
                let (c1x, c1y) = place(transform, first.x, first.y, scale);
                let (c2x, c2y) = place(transform, second.x, second.y, scale);
                let (x, y) = place(transform, point.x, point.y, scale);
                MotionPathSegment::CubicTo {
                    c1x,
                    c1y,
                    c2x,
                    c2y,
                    x,
                    y,
                }
            }
            tiny_skia_path::PathSegment::Close => MotionPathSegment::Close,
        };
        if segment.coordinates().iter().any(|(x, y)| {
            !x.is_finite()
                || !y.is_finite()
                || x.abs() > MAX_MOTION_PATH_COORDINATE
                || y.abs() > MAX_MOTION_PATH_COORDINATE
        }) {
            note_once(dropped, "a shape drawn outside the canvas was left out");
            return None;
        }
        segments.push(segment);
    }
    if segments.is_empty() {
        return None;
    }

    let fill = path.fill().and_then(|fill| match fill.paint() {
        usvg::Paint::Color(color) => Some(MotionColor {
            red: color.red,
            green: color.green,
            blue: color.blue,
            alpha: (f64::from(fill.opacity().get()) * 255.0)
                .round()
                .clamp(0.0, 255.0) as u8,
        }),
        _ => {
            note_once(dropped, "a gradient fill became a flat colour");
            None
        }
    });
    let stroke = path.stroke().and_then(|stroke| match stroke.paint() {
        usvg::Paint::Color(color) => Some(MotionColor {
            red: color.red,
            green: color.green,
            blue: color.blue,
            alpha: (f64::from(stroke.opacity().get()) * 255.0)
                .round()
                .clamp(0.0, 255.0) as u8,
        }),
        _ => {
            note_once(dropped, "a gradient stroke became a flat colour");
            None
        }
    });
    if fill.is_none() && stroke.is_none() {
        return None;
    }
    let fill_rule = match path.fill().map(|fill| fill.rule()) {
        Some(usvg::FillRule::EvenOdd) => MotionFillRule::EvenOdd,
        _ => MotionFillRule::NonZero,
    };
    Some(MotionNode {
        node_id: format!("shape-{index}"),
        kind: MotionNodeKind::Path,
        children: None,
        text: None,
        position: Some(MotionPoint { x: 0.0, y: 0.0 }),
        size: None,
        end: None,
        fill,
        stroke,
        stroke_width: path
            .stroke()
            .map(|stroke| f64::from(stroke.width().get()) * scale)
            .filter(|width| *width > 0.0),
        font_size: None,
        asset_id: None,
        opacity: Some(match path.fill() {
            Some(fill) => f64::from(fill.opacity().get()),
            None => 1.0,
        }),
        rotation_degrees: None,
        spans: None,
        font: None,
        font_weight: None,
        text_align: None,
        line_height: None,
        letter_spacing: None,
        corner_radius: None,
        gradient: None,
        path: Some(MotionPath {
            segments,
            fill_rule,
        }),
    })
}

fn place(transform: usvg::Transform, x: f32, y: f32, scale: f64) -> (f64, f64) {
    let mut point = tiny_skia_path::Point::from_xy(x, y);
    transform.map_point(&mut point);
    (point.x as f64 * scale, point.y as f64 * scale)
}

fn scene_id_for(source: &[u8]) -> String {
    // FNV-1a expanded into a UUIDv4-shaped string, the same rule the code-scene
    // builder uses: the id depends only on the bytes, so importing one file twice
    // produces the same identity instead of two scenes a diff cannot compare.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in source {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let high = hash;
    let low = hash.rotate_left(32) ^ 0x9e37_79b9_7f4a_7c15;
    let bytes = [high.to_be_bytes(), low.to_be_bytes()].concat();
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-4{:01x}{:02x}-a{:01x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6] & 0x0f,
        bytes[7],
        bytes[8] & 0x0f,
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const BADGE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="32">
  <rect width="64" height="32" fill="#101010"/>
  <circle cx="16" cy="16" r="8" fill="#ffffff"/>
</svg>"##;

    fn scene(bytes: &[u8]) -> SvgScene {
        scene_from_svg(bytes, "Imported", 2_000).expect("the document imports")
    }

    #[test]
    fn a_drawing_becomes_geometry_a_person_can_edit() {
        let imported = scene(BADGE);
        assert_eq!(imported.dropped, Vec::<String>::new());
        assert_eq!(imported.scene.nodes.len(), 2);
        assert_eq!(
            (imported.scene.canvas.width, imported.scene.canvas.height),
            (64, 32)
        );
        // Every node is a path with real segments, which is the whole point: a
        // rasteriser would have produced one PNG and nothing to move.
        for node in &imported.scene.nodes {
            assert_eq!(node.kind, MotionNodeKind::Path, "{}", node.node_id);
            let path = node.path.as_ref().expect("a path node carries geometry");
            assert!(path.segments.len() >= 2, "{} has no shape", node.node_id);
        }
        // The rectangle's outline is straight lines at the canvas corners, so a
        // person editing it is editing numbers the file actually contained.
        let square = &imported.scene.nodes[0];
        assert_eq!(
            square.fill.map(|fill| (fill.red, fill.green, fill.blue)),
            Some((0x10, 0x10, 0x10))
        );
        let bounds = square.path.as_ref().unwrap().bounds().unwrap();
        assert_eq!(bounds, (0.0, 0.0, 64.0, 32.0));
        // The circle is curves, not a polygon a rasteriser guessed.
        let circle = &imported.scene.nodes[1];
        assert!(
            circle
                .path
                .as_ref()
                .unwrap()
                .segments
                .iter()
                .any(|segment| matches!(segment, MotionPathSegment::CubicTo { .. })),
            "a circle should keep its curves"
        );
        // And the whole thing validates, which is what makes it a scene rather
        // than a pile of shapes.
        assert!(crate::validate_scene(&imported.scene).ok);
    }

    #[test]
    fn a_document_that_asks_for_a_filter_says_what_it_left_behind() {
        let filtered = br##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40">
  <defs><filter id="blur"><feGaussianBlur stdDeviation="4"/></filter></defs>
  <rect width="40" height="40" fill="#204080" filter="url(#blur)"/>
</svg>"##;
        let imported = scene(filtered);
        assert_eq!(imported.scene.nodes.len(), 1);
        assert!(
            imported
                .dropped
                .iter()
                .any(|note| note.contains("filter was left out")),
            "{:?}",
            imported.dropped
        );
    }

    #[test]
    fn a_gradient_fill_is_reported_rather_than_invented() {
        let gradient = br##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40">
  <defs><linearGradient id="fade"><stop offset="0" stop-color="#f00"/><stop offset="1" stop-color="#00f"/></linearGradient></defs>
  <rect width="40" height="20" fill="url(#fade)"/>
  <rect y="20" width="40" height="20" fill="#204080"/>
</svg>"##;
        let imported = scene(gradient);
        assert!(
            imported
                .dropped
                .iter()
                .any(|note| note.contains("gradient fill")),
            "{:?}",
            imported.dropped
        );
        // A shape with neither a flat fill nor a stroke would draw nothing, so it is
        // not emitted at all rather than emitted invisible: one shape survives, and
        // it is the one whose colour the file stated.
        assert_eq!(imported.scene.nodes.len(), 1);
        assert_eq!(
            imported.scene.nodes[0]
                .fill
                .map(|fill| (fill.red, fill.green, fill.blue)),
            Some((0x20, 0x40, 0x80))
        );
    }

    #[test]
    fn a_document_whose_shapes_all_needed_shading_says_which_shading() {
        let gradient = br##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40">
  <defs><linearGradient id="fade"><stop offset="0" stop-color="#f00"/><stop offset="1" stop-color="#00f"/></linearGradient></defs>
  <rect width="40" height="40" fill="url(#fade)"/>
</svg>"##;
        let error = scene_from_svg(gradient, "Fade", 1_000).expect_err("nothing to draw");
        assert!(
            error
                .message()
                .contains("gradient fill became a flat colour"),
            "{error:?}"
        );
    }

    #[test]
    fn a_shape_the_document_hides_is_not_imported() {
        let hidden = br##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40">
  <rect width="40" height="40" fill="#ff0000"/>
  <rect width="20" height="20" fill="#00ff00" visibility="hidden"/>
</svg>"##;
        let imported = scene(hidden);
        assert_eq!(imported.scene.nodes.len(), 1);
        assert_eq!(
            imported.scene.nodes[0]
                .fill
                .map(|fill| (fill.red, fill.green)),
            Some((0xff, 0x00))
        );
    }

    #[test]
    fn a_broken_document_is_refused_with_a_reason() {
        let error = scene_from_svg(b"<svg", "Broken", 1_000).expect_err("truncated SVG");
        assert_eq!(error.code(), "MOTION_SVG_UNREADABLE");
        assert!(error.message().contains("not readable SVG"), "{error:?}");
    }

    #[test]
    fn a_document_with_nothing_to_draw_is_refused_rather_than_imported_empty() {
        let empty = br##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40"></svg>"##;
        let error = scene_from_svg(empty, "Empty", 1_000).expect_err("no geometry");
        assert!(error.message().contains("draws no geometry"), "{error:?}");
    }

    #[test]
    fn a_huge_canvas_is_clamped_and_its_geometry_scaled_with_it() {
        let huge = br##"<svg xmlns="http://www.w3.org/2000/svg" width="20000" height="10000">
  <rect width="20000" height="10000" fill="#000"/>
</svg>"##;
        let imported = scene(huge);
        assert_eq!(imported.scene.canvas.width, MAX_SVG_CANVAS_EDGE);
        assert_eq!(imported.scene.canvas.height, MAX_SVG_CANVAS_EDGE / 2);
        // The scale is applied to the geometry too: a clamped canvas holding
        // unclamped numbers would draw its artwork off the frame.
        let bounds = imported.scene.nodes[0]
            .path
            .as_ref()
            .unwrap()
            .bounds()
            .unwrap();
        assert!(
            (bounds.2 - f64::from(MAX_SVG_CANVAS_EDGE)).abs() < 0.5,
            "{bounds:?}"
        );
    }

    #[test]
    fn an_oversized_document_is_refused_before_it_is_parsed() {
        let mut bytes = b"<svg xmlns=\"http://www.w3.org/2000/svg\">".to_vec();
        bytes.resize(MAX_SVG_BYTES + 1, b' ');
        let error = scene_from_svg(&bytes, "Huge", 1_000).expect_err("too large");
        assert!(error.message().contains("larger than"), "{error:?}");
    }

    #[test]
    fn the_same_document_imports_to_the_same_scene_id() {
        let first = scene(BADGE);
        let second = scene(BADGE);
        assert_eq!(first.scene.scene_id, second.scene.scene_id);
        assert!(crate::is_uuid_v4(&first.scene.scene_id));
    }
}
