//! Turning a Lottie document into scene nodes.
//!
//! A Lottie file is an untrusted JSON document describing an animation authored in
//! After Effects: layers, shape items, transforms and keyframes with their own
//! easing. This reads it into the same typed values a hand-authored scene uses —
//! rectangles, ellipses, paths, keyframes with a curve on each segment — so an
//! imported animation is something a person can move, recolour and re-time, not a
//! video of one.
//!
//! What a scene cannot draw is DROPPED and reported, never approximated: a gradient,
//! a mask, a track matte, a precomposed layer, a trim path, an expression and an
//! animated path shape each become one sentence in the answer. A Lottie that drives
//! a renderer this product does not own is not silently reinterpreted as something
//! simpler.
//!
//! The limits are stated rather than hidden, because they are where an import stops
//! being exact:
//!
//! - an animated transform must be the only animated transform on a shape's chain,
//!   and everything between it and the shape must be static;
//! - a rotation or scale animation is exact only when the shape's centre sits on the
//!   anchor it turns about, because a scene turns a node about its own centre;
//! - a non-uniform scale is absorbed by a rectangle's or an ellipse's size, and is
//!   reported for a path, whose `scale` is one number.

use crate::{
    MAX_MOTION_ANIMATIONS, MAX_MOTION_KEYFRAMES, MAX_MOTION_NODES, MAX_MOTION_PATH_SEGMENTS,
    MOTION_SCENE_FORMAT, MOTION_SCENE_SCHEMA_VERSION, MotionAnimation, MotionCanvas, MotionColor,
    MotionEasing, MotionFillRule, MotionKeyframe, MotionNode, MotionNodeKind, MotionPath,
    MotionPathSegment, MotionPoint, MotionProperty, MotionScene, MotionSize,
};
use or_core::RationalTime;
use serde_json::Value;

/// The most bytes one Lottie document may hold. Lottie is JSON with keyframe arrays,
/// so it is far more verbose than the artwork it describes; a detailed icon
/// animation is a few hundred kilobytes.
pub const MAX_LOTTIE_BYTES: usize = 16 * 1024 * 1024;

/// The largest edge an imported document is drawn at, so a document that declares a
/// 10 000 px canvas lands on a scene a person can see.
pub const MAX_LOTTIE_CANVAS_EDGE: u32 = 8_192;

/// The most keyframes one imported property may hold before it is clipped. The scene
/// bound is the same number, so this exists to report the clip rather than to lower it.
pub const MAX_LOTTIE_PROPERTY_KEYFRAMES: usize = MAX_MOTION_KEYFRAMES;

/// What an import produced, and what it had to leave behind.
#[derive(Clone, Debug, PartialEq)]
pub struct LottieScene {
    pub scene: MotionScene,
    /// What the document asked for that a scene cannot draw, each named once.
    pub dropped: Vec<String>,
}

/// Why a document could not become a scene.
#[derive(Clone, Debug, PartialEq)]
pub struct LottieSceneError {
    message: String,
}

impl LottieSceneError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub const fn code(&self) -> &'static str {
        "MOTION_LOTTIE_UNREADABLE"
    }
}

/// Reads a Lottie document into a scene.
///
/// `duration_milliseconds` replaces the document's own in/out span when given; a
/// keyframe past it is dropped and reported, because a scene refuses a keyframe past
/// its duration and silently clamping one would move the animation.
pub fn scene_from_lottie(
    bytes: &[u8],
    name: &str,
    duration_milliseconds: Option<u64>,
) -> Result<LottieScene, LottieSceneError> {
    if bytes.len() > MAX_LOTTIE_BYTES {
        return Err(LottieSceneError::new(format!(
            "the document is larger than {MAX_LOTTIE_BYTES} bytes"
        )));
    }
    // A dotLottie is a container, and one open path should not make a caller know
    // which of the two they are holding.
    let unpacked;
    let bytes = if bytes.starts_with(b"PK\x03\x04") {
        unpacked = animation_from_container(bytes)?.animation;
        unpacked.as_slice()
    } else {
        bytes
    };
    let root: Value = serde_json::from_slice(bytes).map_err(|error| {
        LottieSceneError::new(format!("this file is not readable Lottie JSON: {error}"))
    })?;
    if !root.is_object() {
        return Err(LottieSceneError::new(
            "this file is not a Lottie document: the top level is not an object",
        ));
    }
    // The two keys every Lottie carries. Their absence is the difference between
    // "an animation this cannot draw" and "a JSON file that is not an animation",
    // and the two deserve different sentences.
    if root.get("layers").is_none() {
        return Err(LottieSceneError::new(
            "this file is not a Lottie document: it has no layers",
        ));
    }
    Importer::new(&root, name, duration_milliseconds).run()
}

/// The largest animation a `.lottie` container may hold once unpacked. The container
/// itself is bounded by `MAX_LOTTIE_BYTES`; this is the second bound, because a small
/// zip can decompress to something enormous and the parser would then be handed a
/// document nobody agreed to read.
pub const MAX_LOTTIE_ANIMATION_BYTES: usize = 64 * 1024 * 1024;

/// The most members a `.lottie` container may hold. A dotLottie is a handful of files
/// — a manifest, one animation, maybe images — so a container with hundreds of
/// entries is not one, and walking it would be work nobody asked for.
const MAX_CONTAINER_ENTRIES: usize = 512;

/// The animation inside a `.lottie` container, and the name of the member it came from.
///
/// A dotLottie is a zip whose animation is a JSON member; this reads the container
/// rather than requiring a caller to unpack it first, so the same verb and the same
/// panel open both formats.
#[derive(Clone, Debug, PartialEq)]
pub struct LottieContainer {
    pub animation: Vec<u8>,
    /// The member the animation was read from, for an answer that says which one.
    pub member: String,
}

/// Reads the animation out of a dotLottie container.
///
/// The manifest names the animation to play; when it is missing or unreadable the
/// first `animations/*.json` member is used, because a container with exactly one
/// animation does not need a manifest to be usable. The decompressed size is refused
/// past `MAX_LOTTIE_ANIMATION_BYTES` BEFORE the body is read, so a zip bomb costs one
/// header read rather than its own expansion.
pub fn animation_from_container(bytes: &[u8]) -> Result<LottieContainer, LottieSceneError> {
    if !bytes.starts_with(b"PK\x03\x04") {
        return Err(LottieSceneError::new(
            "this file is not a .lottie container: it does not start with a zip header",
        ));
    }
    let entries = zip_entries(bytes)?;
    // The manifest is optional, so a container that does not carry one still opens.
    let wanted = entries
        .iter()
        .find(|entry| entry.name == "manifest.json")
        .and_then(|entry| read_member(bytes, entry).ok())
        .and_then(|manifest| serde_json::from_slice::<Value>(&manifest).ok())
        .and_then(|manifest| {
            manifest
                .get("animations")
                .and_then(Value::as_array)
                .and_then(|animations| animations.first())
                .and_then(|first| first.get("id"))
                .and_then(Value::as_str)
                .map(|id| format!("animations/{id}.json"))
        });
    let chosen = wanted
        .and_then(|name| entries.iter().find(|entry| entry.name == name))
        .or_else(|| {
            entries.iter().find(|entry| {
                entry.name.starts_with("animations/") && entry.name.ends_with(".json")
            })
        })
        .ok_or_else(|| {
            LottieSceneError::new(
                "this .lottie container holds no animation: it has no animations/*.json member",
            )
        })?;
    if chosen.uncompressed > MAX_LOTTIE_ANIMATION_BYTES {
        return Err(LottieSceneError::new(format!(
            "the animation inside this container is larger than {MAX_LOTTIE_ANIMATION_BYTES} bytes once unpacked"
        )));
    }
    let animation = read_member(bytes, chosen)?;
    if animation.len() > MAX_LOTTIE_ANIMATION_BYTES {
        return Err(LottieSceneError::new(format!(
            "the animation inside this container is larger than {MAX_LOTTIE_ANIMATION_BYTES} bytes once unpacked"
        )));
    }
    Ok(LottieContainer {
        animation,
        member: chosen.name.clone(),
    })
}

/// One member of a zip, as the container's own directory describes it.
struct ZipEntry {
    name: String,
    method: u16,
    compressed: usize,
    uncompressed: usize,
    header_offset: usize,
}

/// Reads the central directory of a zip.
///
/// A `.lottie` is produced by tools that write an ordinary zip, so this reads the
/// ordinary structures — the end-of-directory record, then one central header per
/// member — rather than guessing at offsets. Anything malformed is refused with a
/// sentence instead of being walked off the end of the buffer.
fn zip_entries(bytes: &[u8]) -> Result<Vec<ZipEntry>, LottieSceneError> {
    const EOCD: u32 = 0x0605_4b50;
    const CENTRAL: u32 = 0x0201_4b50;
    let malformed =
        |what: &str| LottieSceneError::new(format!("this container is malformed: {what}"));
    // The end record sits at the very end but may be followed by a comment, so the
    // search walks back over the longest comment a zip may carry.
    let search_from = bytes.len().saturating_sub(65_557);
    let eocd = (search_from..bytes.len().saturating_sub(3))
        .rev()
        .find(|offset| read_u32(bytes, *offset) == Some(EOCD))
        .ok_or_else(|| malformed("it has no end-of-directory record"))?;
    let count =
        read_u16(bytes, eocd + 10).ok_or_else(|| malformed("its entry count is missing"))?;
    let mut cursor = read_u32(bytes, eocd + 16)
        .ok_or_else(|| malformed("its directory offset is missing"))? as usize;
    let count = usize::from(count);
    if count > MAX_CONTAINER_ENTRIES {
        return Err(LottieSceneError::new(format!(
            "this container holds {count} members, more than the {MAX_CONTAINER_ENTRIES} a .lottie may hold"
        )));
    }
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        if read_u32(bytes, cursor) != Some(CENTRAL) {
            return Err(malformed("an entry header is not where the directory says"));
        }
        let method =
            read_u16(bytes, cursor + 10).ok_or_else(|| malformed("an entry has no method"))?;
        let compressed =
            read_u32(bytes, cursor + 20).ok_or_else(|| malformed("an entry has no size"))?;
        let uncompressed =
            read_u32(bytes, cursor + 24).ok_or_else(|| malformed("an entry has no size"))?;
        let name_length =
            read_u16(bytes, cursor + 28).ok_or_else(|| malformed("an entry has no name"))?;
        let extra_length =
            read_u16(bytes, cursor + 30).ok_or_else(|| malformed("an entry has no extra field"))?;
        let comment_length = read_u16(bytes, cursor + 32)
            .ok_or_else(|| malformed("an entry has no comment field"))?;
        let header_offset = read_u32(bytes, cursor + 42)
            .ok_or_else(|| malformed("an entry has no offset"))?
            as usize;
        let name_start = cursor + 46;
        let name_end = name_start + usize::from(name_length);
        let name = std::str::from_utf8(
            bytes
                .get(name_start..name_end)
                .ok_or_else(|| malformed("an entry name runs past the end of the file"))?,
        )
        .map_err(|_| malformed("an entry name is not UTF-8"))?
        .to_owned();
        entries.push(ZipEntry {
            name,
            method,
            compressed: compressed as usize,
            uncompressed: uncompressed as usize,
            header_offset,
        });
        cursor = name_end + usize::from(extra_length) + usize::from(comment_length);
    }
    Ok(entries)
}

/// Reads and, when the member is deflated, inflates one zip member.
fn read_member(bytes: &[u8], entry: &ZipEntry) -> Result<Vec<u8>, LottieSceneError> {
    const LOCAL: u32 = 0x0403_4b50;
    let malformed =
        |what: &str| LottieSceneError::new(format!("this container is malformed: {what}"));
    if read_u32(bytes, entry.header_offset) != Some(LOCAL) {
        return Err(malformed("a member header is not where the directory says"));
    }
    let name_length = read_u16(bytes, entry.header_offset + 26)
        .ok_or_else(|| malformed("a member has no name"))?;
    let extra_length = read_u16(bytes, entry.header_offset + 28)
        .ok_or_else(|| malformed("a member has no extra field"))?;
    let start = entry.header_offset + 30 + usize::from(name_length) + usize::from(extra_length);
    let compressed = bytes
        .get(start..start + entry.compressed)
        .ok_or_else(|| malformed("a member body runs past the end of the file"))?;
    let data = match entry.method {
        0 => compressed.to_vec(),
        8 => {
            // The bound is enforced by reading at most one byte past the limit, so a
            // member that expands past it is refused rather than allocated whole.
            let mut out = Vec::with_capacity(entry.uncompressed.min(MAX_LOTTIE_ANIMATION_BYTES));
            let mut decoder = flate2::read::DeflateDecoder::new(compressed);
            let mut chunk = [0u8; 16 * 1024];
            loop {
                let read = std::io::Read::read(&mut decoder, &mut chunk).map_err(|error| {
                    malformed(&format!("a member could not be unpacked: {error}"))
                })?;
                if read == 0 {
                    break;
                }
                out.extend_from_slice(&chunk[..read]);
                if out.len() > MAX_LOTTIE_ANIMATION_BYTES {
                    return Err(LottieSceneError::new(format!(
                        "the animation inside this container is larger than {MAX_LOTTIE_ANIMATION_BYTES} bytes once unpacked"
                    )));
                }
            }
            out
        }
        method => {
            return Err(LottieSceneError::new(format!(
                "this container uses compression method {method}, which is neither stored nor deflated"
            )));
        }
    };
    Ok(data)
}

fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset + 2)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// An affine map: `x' = a*x + b*y + tx`, `y' = c*x + d*y + ty`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Affine {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    tx: f64,
    ty: f64,
}

impl Affine {
    const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        tx: 0.0,
        ty: 0.0,
    };

    fn translate(x: f64, y: f64) -> Self {
        Self {
            tx: x,
            ty: y,
            ..Self::IDENTITY
        }
    }

    /// `self` then `other` is `other * self` in matrix terms; this composes so that
    /// `parent.then(child)` maps a child point the way the document intends.
    fn then(self, child: Self) -> Self {
        Self {
            a: child.a * self.a + child.b * self.c,
            b: child.a * self.b + child.b * self.d,
            c: child.c * self.a + child.d * self.c,
            d: child.c * self.b + child.d * self.d,
            tx: child.a * self.tx + child.b * self.ty + child.tx,
            ty: child.c * self.tx + child.d * self.ty + child.ty,
        }
    }

    fn apply(self, point: (f64, f64)) -> (f64, f64) {
        (
            self.a * point.0 + self.b * point.1 + self.tx,
            self.c * point.0 + self.d * point.1 + self.ty,
        )
    }

    /// The linear part only, which is what moves a DELTA: a translation track is a
    /// difference, so the map's own translation must not be added to it.
    fn apply_linear(self, vector: (f64, f64)) -> (f64, f64) {
        (
            self.a * vector.0 + self.b * vector.1,
            self.c * vector.0 + self.d * vector.1,
        )
    }

    /// The translation+rotation+uniform-scale view of this map, when it has one.
    ///
    /// `None` means the map shears or scales the two axes differently, which a
    /// scene node — one `scale`, one `rotation_degrees` — cannot express.
    fn as_similarity(self) -> Option<Similarity> {
        let scale = (self.a * self.a + self.c * self.c).sqrt();
        if !scale.is_finite() || scale <= 0.0 {
            return None;
        }
        let tolerance = 1e-6 * scale.max(1.0);
        if (self.a - self.d).abs() > tolerance || (self.c + self.b).abs() > tolerance {
            return None;
        }
        Some(Similarity {
            scale,
            // The scene's forward rotation is `[cos -sin; sin cos]` in a y-down
            // space, which is what `atan2(c, a)` inverts.
            rotation_degrees: self.c.atan2(self.a).to_degrees(),
            translation: (self.tx, self.ty),
        })
    }

    /// The two axis scales and the rotation, when the axes stay perpendicular.
    ///
    /// A rectangle can absorb a non-uniform scale into its own size, so this is
    /// accepted where `as_similarity` is not.
    fn as_axes(self) -> Option<(f64, f64, f64)> {
        let scale_x = (self.a * self.a + self.c * self.c).sqrt();
        let scale_y = (self.b * self.b + self.d * self.d).sqrt();
        if !scale_x.is_finite() || !scale_y.is_finite() || scale_x <= 0.0 || scale_y <= 0.0 {
            return None;
        }
        // Perpendicular axes: the dot product of the two columns is zero.
        let dot = self.a * self.b + self.c * self.d;
        if dot.abs() > 1e-6 * scale_x * scale_y {
            return None;
        }
        Some((scale_x, scale_y, self.c.atan2(self.a).to_degrees()))
    }
}

/// A translation, a rotation and one scale — the shape a scene node can hold.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Similarity {
    scale: f64,
    rotation_degrees: f64,
    translation: (f64, f64),
}

/// One keyframe of an animated property, in the document's own milliseconds.
#[derive(Clone, Debug, PartialEq)]
struct PropKey {
    at_ms: f64,
    start: Vec<f64>,
    /// Lottie's older shape stores the segment's end value; the newer one leaves it
    /// out and the next keyframe's `s` is the end.
    end: Option<Vec<f64>>,
    curve: Option<[f64; 4]>,
    hold: bool,
}

/// One property: either a value, or the keyframes that move it.
#[derive(Clone, Debug, PartialEq)]
enum Prop {
    Static(Vec<f64>),
    Animated(Vec<PropKey>),
}

impl Prop {
    fn static_value(values: &[f64]) -> Self {
        Self::Static(values.to_vec())
    }

    fn is_animated(&self) -> bool {
        matches!(self, Self::Animated(_))
    }

    fn times(&self) -> Vec<f64> {
        match self {
            Self::Static(_) => Vec::new(),
            Self::Animated(keys) => keys.iter().map(|key| key.at_ms).collect(),
        }
    }

    /// The value at `at_ms`, interpolated exactly as the document describes it.
    ///
    /// Lottie's rule: before the first keyframe the first value holds; after the last
    /// the last value holds; inside a segment the value moves from that keyframe's
    /// `s` to its `e` — or to the next keyframe's `s` when the document writes only
    /// the newer shape — under that keyframe's own curve.
    fn value_at(&self, at_ms: f64, dimension: usize) -> f64 {
        let scalar = |values: &[f64]| -> f64 {
            if dimension < values.len() {
                values[dimension]
            } else {
                values.last().copied().unwrap_or(0.0)
            }
        };
        let keys = match self {
            Self::Static(values) => return scalar(values),
            Self::Animated(keys) => keys,
        };
        let Some(first) = keys.first() else {
            return 0.0;
        };
        if at_ms <= first.at_ms {
            return scalar(&first.start);
        }
        let Some(last) = keys.last() else {
            return 0.0;
        };
        if at_ms >= last.at_ms {
            return scalar(&last.start);
        }
        for (index, key) in keys.iter().enumerate() {
            let Some(next) = keys.get(index + 1) else {
                break;
            };
            if at_ms < key.at_ms || at_ms > next.at_ms {
                continue;
            }
            let end = key.end.clone().unwrap_or_else(|| next.start.clone());
            let span = next.at_ms - key.at_ms;
            if span <= 0.0 {
                return scalar(&end);
            }
            let progress = ((at_ms - key.at_ms) / span).clamp(0.0, 1.0);
            // A hold keyframe keeps its start value until the exact end. `hold` is a
            // value rather than a very fast curve: a fast curve would still draw
            // motion the author did not ask for.
            let eased = if key.hold {
                if progress >= 1.0 { 1.0 } else { 0.0 }
            } else {
                match key.curve {
                    Some(curve) => crate::ease_curve(curve, progress),
                    None => progress,
                }
            };
            let from = scalar(&key.start);
            let to = scalar(&end);
            return from + (to - from) * eased;
        }
        scalar(&last.start)
    }
}

/// Whether a shape's side is a length a picture can be drawn at.
///
/// Positive and finite: zero is a shape with no area, and a NaN compares false against
/// everything, so a caller that only asked `> 0.0` would be told a NaN side is fine and
/// then draw nothing.
fn is_drawable_side(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

/// Reads a Lottie property (`{"a":0,"k":…}` or `{"a":1,"k":[…]}`), or a bare value.
///
/// A property that is absent answers `None`, so a caller can tell "the document says
/// 1" from "the document says nothing" — the second gets the format's default, the
/// first is honoured.
fn property(value: &Value, key: &str, timing: &Timing) -> Option<Prop> {
    let value = value.get(key)?;
    if let Some(object) = value.as_object() {
        let animated = object.get("a").and_then(Value::as_u64).unwrap_or(0) == 1;
        let inner = object.get("k")?;
        if animated && inner.is_array() {
            let keys: Vec<PropKey> = inner
                .as_array()?
                .iter()
                .filter_map(|key| prop_key(key, timing))
                .collect();
            if !keys.is_empty() {
                return Some(Prop::Animated(keys));
            }
            return None;
        }
        return numbers(inner).map(Prop::Static);
    }
    numbers(value).map(Prop::Static)
}

fn numbers(value: &Value) -> Option<Vec<f64>> {
    match value {
        Value::Number(number) => number.as_f64().map(|number| vec![number]),
        Value::Array(items) => {
            let values: Vec<f64> = items.iter().filter_map(Value::as_f64).collect();
            (!values.is_empty()).then_some(values)
        }
        _ => None,
    }
}

fn prop_key(value: &Value, timing: &Timing) -> Option<PropKey> {
    let object = value.as_object()?;
    // The newer shape omits `t` on the first keyframe of a spatial track, in which
    // case the keyframe is at time 0.
    // A keyframe time is a FRAME NUMBER, and a scene time is milliseconds: converting
    // once, here, is what keeps every later comparison in one unit. Leaving it in
    // frames would place a 90-frame animation's last keyframe at 90 ms.
    let at_frame = object
        .get("t")
        .and_then(Value::as_f64)
        .unwrap_or(timing.first_frame);
    if !at_frame.is_finite() {
        return None;
    }
    let at_ms = timing.milliseconds(at_frame);
    let start = object.get("s").and_then(numbers).unwrap_or_default();
    let end = object.get("e").and_then(numbers);
    let hold = object.get("h").and_then(Value::as_u64).unwrap_or(0) == 1;
    let curve = temporal_curve(object);
    Some(PropKey {
        at_ms,
        start,
        end,
        curve,
        hold,
    })
}

/// Lottie's temporal ease: `o` is the outgoing handle and `i` the incoming one, each
/// `{"x": …, "y": …}` in normalized time. The four numbers are the Bézier control
/// points a scene already stores as `easing_curve`.
///
/// A document that writes only a named easing (`{"a": 1}` on the handle) is READ but
/// not honoured: mapping Lottie's own `easeInOutQuad`-style names onto this product's
/// six-curve set would collide with the curves the product already ships. Such a
/// document keeps its timing and is reported.
fn temporal_curve(object: &serde_json::Map<String, Value>) -> Option<[f64; 4]> {
    // A handle's components are ARRAYS in every document After Effects writes — one
    // entry per affected dimension — and a bare number in hand-written files, so both
    // are read rather than only the one a sample happened to use.
    let scalar = |value: &Value| -> Option<f64> {
        match value {
            Value::Number(number) => number.as_f64(),
            Value::Array(items) => items.first().and_then(Value::as_f64),
            _ => None,
        }
    };
    let handle = |key: &str| -> Option<(f64, f64)> {
        let handle = object.get(key)?;
        if handle.get("a").is_some() {
            return None;
        }
        Some((scalar(handle.get("x")?)?, scalar(handle.get("y")?)?))
    };
    let (ox, oy) = handle("o")?;
    let (ix, iy) = handle("i")?;
    let curve = [ox, oy, ix, iy];
    let finite = curve.iter().all(|value| value.is_finite());
    let in_range = (0.0..=1.0).contains(&curve[0]) && (0.0..=1.0).contains(&curve[2]);
    (finite && in_range).then_some(curve)
}

/// One scene track point, before the scene's own bounds are applied.
struct TrackPoint {
    at_ms: f64,
    value: f64,
    easing: Option<MotionEasing>,
    curve: Option<[f64; 4]>,
}

/// What reading one Lottie transform produced.
struct Level {
    position: Option<Prop>,
    scale: Option<Prop>,
    rotation: Option<Prop>,
    opacity: Option<Prop>,
    /// The static position, which a translation track is a delta from.
    position_at_zero: (f64, f64),
    /// The level's static rotation, which a rotation track is a delta from.
    rotation_at_zero: f64,
    /// The anchor the level turns and scales about, in its parent's space.
    anchor: (f64, f64),
}

impl Level {
    fn any(&self) -> bool {
        self.position.is_some()
            || self.scale.is_some()
            || self.rotation.is_some()
            || self.opacity.is_some()
    }
}

/// Reads one Lottie transform (`ks` on a layer, or a `tr` shape item).
///
/// Lottie applies a transform as `translate(p) · rotate(r) · scale(s) · translate(-a)`,
/// so the anchor sits at the END of the chain: it is the point the shape turns and
/// scales about, and the map places the shape's own origin at `p - a` scaled and
/// turned.
fn read_transform(value: &Value, timing: &Timing) -> (Affine, Level) {
    let position = property(value, "p", timing);
    let anchor = property(value, "a", timing);
    let scale = property(value, "s", timing);
    let rotation = property(value, "r", timing);
    let opacity = property(value, "o", timing);

    let pair_at_zero = |prop: &Option<Prop>| -> (f64, f64) {
        match prop {
            Some(prop) => (prop.value_at(0.0, 0), prop.value_at(0.0, 1)),
            None => (0.0, 0.0),
        }
    };
    let position_at_zero = pair_at_zero(&position);
    let anchor_values = pair_at_zero(&anchor);
    let scale_at_zero = scale
        .as_ref()
        .map(|prop| (prop.value_at(0.0, 0) / 100.0, prop.value_at(0.0, 1) / 100.0))
        .unwrap_or((1.0, 1.0));
    let rotation_at_zero = rotation
        .as_ref()
        .map(|prop| prop.value_at(0.0, 0))
        .unwrap_or(0.0);

    let position_prop = position.filter(Prop::is_animated);
    let scale_prop = scale.filter(Prop::is_animated);
    let rotation_prop = rotation.filter(Prop::is_animated);
    let opacity_prop = opacity.filter(Prop::is_animated);

    // A property that is ANIMATED is left at its neutral value in the placement map,
    // and its whole motion becomes a scene track. Baking its first keyframe into the
    // geometry as well would apply that value twice: the node would arrive at 70 % and
    // then the track would scale it to 70 % again, which is a 49 % shape.
    let placement_scale = if scale_prop.is_some() {
        (1.0, 1.0)
    } else {
        scale_at_zero
    };
    let placement_rotation = if rotation_prop.is_some() {
        0.0
    } else {
        rotation_at_zero
    };
    let radians = placement_rotation.to_radians();
    let (sin, cos) = radians.sin_cos();
    let affine = Affine {
        a: placement_scale.0 * cos,
        b: -placement_scale.1 * sin,
        c: placement_scale.0 * sin,
        d: placement_scale.1 * cos,
        tx: position_at_zero.0,
        ty: position_at_zero.1,
    }
    // The anchor composes on the RIGHT: everything inside the level is turned about it.
    .then(Affine::translate(-anchor_values.0, -anchor_values.1));

    let level = Level {
        position: position_prop,
        scale: scale_prop,
        rotation: rotation_prop,
        opacity: opacity_prop,
        position_at_zero,
        rotation_at_zero: placement_rotation,
        anchor: anchor_values,
    };
    (affine, level)
}

/// The scene id, derived from the document's OWN content rather than its bytes: two
/// files that differ only in whitespace describe the same animation and must not
/// become two scenes a diff cannot compare.
fn scene_id_for(root: &Value) -> String {
    let canonical = serde_json::to_string(root).unwrap_or_default();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in canonical.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let mut second: u64 = hash;
    for byte in canonical.as_bytes().iter().rev() {
        second ^= u64::from(*byte);
        second = second.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!(
        "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
        (hash >> 32) as u32,
        (hash >> 16) as u16,
        (hash & 0x0fff) as u16,
        ((second >> 48) as u16 & 0x3fff) | 0x8000,
        second & 0xffff_ffff_ffff
    )
}

/// The document's own frame rate and span, which is what turns a Lottie frame number
/// into a scene time.
#[derive(Clone, Copy, Debug)]
struct Timing {
    frame_rate: f64,
    first_frame: f64,
}

impl Timing {
    fn milliseconds(self, frame: f64) -> f64 {
        (frame - self.first_frame) / self.frame_rate * 1000.0
    }
}

/// A shape's paint, resolved from the `fl`/`st` items beside it.
#[derive(Clone, Copy, Debug, Default)]
struct Paint {
    fill: Option<MotionColor>,
    stroke: Option<MotionColor>,
    stroke_width: f64,
}

impl Paint {
    /// A group that declares one half inherits the other from its parent, which is how
    /// Lottie's shape groups compose paint.
    fn merged(self, own: Paint) -> Paint {
        Paint {
            fill: own.fill.or(self.fill),
            stroke: own.stroke.or(self.stroke),
            stroke_width: if own.stroke.is_some() {
                own.stroke_width
            } else {
                self.stroke_width
            },
        }
    }
}

/// A shape placed in the canvas space.
struct Placed {
    kind: PlacedKind,
    /// Where the shape's centre sits, which is the point a scene node turns and scales
    /// about.
    centre: (f64, f64),
    rotation_degrees: f64,
    paint: Paint,
}

enum PlacedKind {
    Rectangle {
        size: (f64, f64),
        corner_radius: f64,
    },
    Ellipse {
        size: (f64, f64),
    },
    Path {
        segments: Vec<MotionPathSegment>,
        fill_rule: MotionFillRule,
    },
}

/// The animated properties of one transform level, with what a scene track needs to
/// turn the document's own values into delta values.
struct AnimatedProps {
    position: Option<Prop>,
    scale: Option<Prop>,
    rotation: Option<Prop>,
    opacity: Option<Prop>,
    /// The level's static position, which a translation track is a delta from.
    position_at_zero: (f64, f64),
    /// The layer's anchor, which is the point it turns and scales about.
    anchor: (f64, f64),
    /// The level's static rotation, which a rotation track is a delta from.
    rotation_at_zero: f64,
    /// The map from the level's own space to the canvas.
    to_canvas: Affine,
}

impl AnimatedProps {
    fn any(&self) -> bool {
        self.position.is_some()
            || self.scale.is_some()
            || self.rotation.is_some()
            || self.opacity.is_some()
    }

    /// The easing of the segment starting at `at` in THIS property, or nothing when the
    /// property has no keyframe exactly there.
    fn segment_easing(prop: &Prop, at: f64) -> (Option<MotionEasing>, Option<[f64; 4]>) {
        if let Prop::Animated(keys) = prop
            && let Some(key) = keys.iter().find(|key| (key.at_ms - at).abs() < 1e-6)
        {
            let easing = key.hold.then_some(MotionEasing::Hold);
            return (easing, key.curve);
        }
        (None, None)
    }
}

struct Importer<'a> {
    root: &'a Value,
    name: &'a str,
    requested_duration_ms: Option<u64>,
    timing: Timing,
    dropped: Vec<String>,
    nodes: Vec<MotionNode>,
    animations: Vec<MotionAnimation>,
    /// The scale applied to every coordinate, when the canvas was clamped.
    scale: f64,
}

impl<'a> Importer<'a> {
    fn new(root: &'a Value, name: &'a str, requested_duration_ms: Option<u64>) -> Self {
        Self {
            root,
            name,
            requested_duration_ms,
            timing: Timing {
                frame_rate: 30.0,
                first_frame: 0.0,
            },
            dropped: Vec::new(),
            nodes: Vec::new(),
            animations: Vec::new(),
            scale: 1.0,
        }
    }

    fn note(&mut self, note: &str) {
        if !self.dropped.iter().any(|existing| existing == note) {
            self.dropped.push(note.to_owned());
        }
    }
}

impl Importer<'_> {
    fn run(mut self) -> Result<LottieScene, LottieSceneError> {
        let frame_rate = self
            .root
            .get("fr")
            .and_then(Value::as_f64)
            .filter(|rate| rate.is_finite() && *rate > 0.0)
            .ok_or_else(|| {
                LottieSceneError::new(
                    "this document declares no usable frame rate, so its times cannot be placed",
                )
            })?;
        let width = self
            .root
            .get("w")
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite() && *value >= 1.0)
            .ok_or_else(|| LottieSceneError::new("this document declares no usable width"))?;
        let height = self
            .root
            .get("h")
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite() && *value >= 1.0)
            .ok_or_else(|| LottieSceneError::new("this document declares no usable height"))?;
        self.timing = Timing {
            frame_rate,
            first_frame: self.root.get("ip").and_then(Value::as_f64).unwrap_or(0.0),
        };

        let scale = (f64::from(MAX_LOTTIE_CANVAS_EDGE) / width.max(height)).min(1.0);
        self.scale = scale;
        let canvas = MotionCanvas {
            width: (width * scale).round().max(1.0) as u32,
            height: (height * scale).round().max(1.0) as u32,
        };

        let duration_ms = match self.requested_duration_ms {
            Some(milliseconds) => milliseconds,
            None => self
                .root
                .get("op")
                .and_then(Value::as_f64)
                .map(|out| self.timing.milliseconds(out))
                .filter(|milliseconds| *milliseconds > 0.0)
                .unwrap_or(3_000.0)
                .round() as u64,
        };
        if duration_ms == 0 {
            return Err(LottieSceneError::new(
                "this document has no length: its out point is not after its in point",
            ));
        }
        let duration = RationalTime::new(duration_ms as i64, 1000)
            .map_err(|_| LottieSceneError::new("the document's length is not a valid time"))?;

        if self
            .root
            .get("assets")
            .and_then(Value::as_array)
            .is_some_and(|assets| assets.iter().any(|asset| asset.get("p").is_some()))
        {
            self.note("an embedded image was left out");
        }

        let layers = self
            .root
            .get("layers")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        // Lottie draws the FIRST layer on top, so the scene emits them reversed: a
        // scene paints in document order, and the picture must not come out mirrored.
        for layer in layers.iter().rev() {
            self.layer(layer, duration, duration_ms)?;
            if self.nodes.len() >= MAX_MOTION_NODES {
                return Err(LottieSceneError::new(format!(
                    "this document draws more than {MAX_MOTION_NODES} shapes"
                )));
            }
        }

        if self.nodes.is_empty() {
            // The reason is worth keeping: a document whose every shape needed a
            // gradient or a matte IS readable, and saying so is the difference between
            // "your file is broken" and "everything in it needed something a scene
            // cannot draw".
            let mut message = "this document draws nothing a scene can hold".to_owned();
            if !self.dropped.is_empty() {
                message.push_str(&format!(": {}", self.dropped.join("; ")));
            }
            return Err(LottieSceneError::new(message));
        }

        Ok(LottieScene {
            scene: MotionScene {
                format: MOTION_SCENE_FORMAT.to_owned(),
                schema_version: MOTION_SCENE_SCHEMA_VERSION,
                scene_id: scene_id_for(self.root),
                name: self.name.to_owned(),
                duration,
                canvas,
                assets: Vec::new(),
                nodes: self.nodes,
                animations: self.animations,
                camera: None,
            },
            dropped: self.dropped,
        })
    }

    /// Reads one layer: its transform, its shape tree, and the one animated transform
    /// that may sit on the way down to a leaf shape.
    fn layer(
        &mut self,
        layer: &Value,
        duration: RationalTime,
        duration_ms: u64,
    ) -> Result<(), LottieSceneError> {
        let Some(object) = layer.as_object() else {
            return Ok(());
        };
        let kind = object.get("ty").and_then(Value::as_u64).unwrap_or(0);
        match kind {
            // A precomposition is a second timeline, an image is a decoded file, a
            // solid is a rectangle the document does not describe, and a text layer is
            // type this product would have to lay out with a font it may not own.
            0 => {
                self.note("a precomposed layer was left out");
                return Ok(());
            }
            1 => {
                self.note("a solid layer was left out");
                return Ok(());
            }
            2 => {
                self.note("an image layer was left out");
                return Ok(());
            }
            5 => {
                self.note("a text layer was left out");
                return Ok(());
            }
            // 3 is a null layer: it draws nothing and only carries a transform a
            // child can inherit, so it is walked for its transform but emits no shape.
            3 => return Ok(()),
            // 4 is a shape layer, which is the one kind a scene can hold.
            4 => {}
            _ => {
                self.note("a layer kind this importer cannot draw was left out");
                return Ok(());
            }
        }
        if object.get("tt").and_then(Value::as_u64).unwrap_or(0) != 0
            || object
                .get("hasMask")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        {
            self.note("a mask or track matte was left out");
        }
        if (object.get("sr").and_then(Value::as_f64).unwrap_or(1.0) - 1.0).abs() > 1e-9 {
            self.note("a time-stretched layer was left out");
        }
        if object
            .get("ef")
            .and_then(Value::as_array)
            .is_some_and(|list| !list.is_empty())
        {
            self.note("a layer effect was left out");
        }
        if object
            .get("td")
            .and_then(Value::as_u64)
            .is_some_and(|flag| flag != 0)
        {
            self.note("a layer used as a matte was left out");
            return Ok(());
        }

        let empty = Value::Object(serde_json::Map::new());
        let transform = object.get("ks").unwrap_or(&empty);
        let (mut affine, level) = read_transform(transform, &self.timing);
        let layer_opacity = property(transform, "o", &self.timing)
            .map(|prop| (prop.value_at(0.0, 0) / 100.0).clamp(0.0, 1.0))
            .unwrap_or(1.0);

        // A parent shifts and turns this layer's whole shape tree, so its map is
        // composed on the LEFT. A parenting cycle is refused rather than walked.
        if let Some(parent_id) = object.get("parent").and_then(Value::as_f64) {
            let mut seen: Vec<f64> = vec![parent_id];
            let mut cursor = parent_id;
            // `while let` rather than `loop` + `break`: the only way out of the first
            // half is "this document names a parent it does not contain", and saying so
            // in the loop's own header keeps that exit visible next to the condition
            // that causes it.
            while let Some(parent_layer) = self.parent_layer(cursor).cloned() {
                let empty = Value::Object(serde_json::Map::new());
                let (parent_affine, parent_level) =
                    read_transform(parent_layer.get("ks").unwrap_or(&empty), &self.timing);
                if parent_level.any() {
                    self.note("a parented layer with an animated transform was left out");
                }
                affine = parent_affine.then(affine);
                match parent_layer.get("parent").and_then(Value::as_f64) {
                    Some(next) => {
                        if seen.contains(&next) {
                            return Err(LottieSceneError::new(
                                "this document's layer parenting is a cycle",
                            ));
                        }
                        seen.push(next);
                        cursor = next;
                    }
                    None => break,
                }
            }
        }

        // A layer that does not span the animation is drawn for all of it, and that is
        // said rather than shown as a clip that appears early.
        let in_point = object
            .get("ip")
            .and_then(Value::as_f64)
            .map(|frame| self.timing.milliseconds(frame))
            .unwrap_or(0.0);
        let out_point = object
            .get("op")
            .and_then(Value::as_f64)
            .map(|frame| self.timing.milliseconds(frame))
            .unwrap_or(duration_ms as f64);
        if in_point > 0.5 || out_point + 0.5 < duration_ms as f64 {
            self.note("a layer shorter than the animation was drawn for all of it");
        }

        let Some(shapes) = object.get("shapes").and_then(Value::as_array) else {
            return Ok(());
        };
        let mut placed = Vec::new();
        self.walk(
            shapes,
            Affine::IDENTITY,
            Paint::default(),
            &mut placed,
            0,
            affine,
            &self.timing.clone(),
        );

        let animated = AnimatedProps {
            position: level.position,
            scale: level.scale,
            rotation: level.rotation,
            opacity: level.opacity,
            position_at_zero: level.position_at_zero,
            anchor: level.anchor,
            rotation_at_zero: level.rotation_at_zero,
            to_canvas: affine,
        };
        let animated = animated.any().then_some(animated);
        self.emit(&placed, layer_opacity, animated.as_ref(), duration);
        Ok(())
    }

    fn parent_layer(&self, index: f64) -> Option<&Value> {
        self.root
            .get("layers")?
            .as_array()?
            .iter()
            .find(|layer| layer.get("ind").and_then(Value::as_f64) == Some(index))
    }
}

impl Importer<'_> {
    /// Walks a shape tree, mapping every leaf into the canvas space.
    ///
    /// Eight parameters because every one of them is a fact about this level that the
    /// level below must inherit unchanged: the transform so far, the paint so far, the
    /// layer's own affine map, the timing, the placement map and the depth. A struct
    /// bundling them would be one shape to keep in sync with the recursion and would
    /// hide which of the eight a caller actually varies.
    #[allow(clippy::too_many_arguments)]
    fn walk(
        &mut self,
        items: &[Value],
        transform: Affine,
        paint: Paint,
        placed: &mut Vec<Placed>,
        depth: usize,
        layer_affine: Affine,
        timing: &Timing,
    ) {
        if depth > crate::MAX_MOTION_NODE_DEPTH {
            self.note("a group nested deeper than a scene allows was left out");
            return;
        }
        // A group's transform is a sibling `tr` item and its paint is a sibling
        // `fl`/`st`, so both are resolved before its children are visited.
        let mut group_transform = Affine::IDENTITY;
        let mut group_paint = Paint::default();
        for item in items {
            match item.get("ty").and_then(Value::as_str) {
                Some("tr") => {
                    let (affine, animated) = read_transform(item, timing);
                    if animated.any() {
                        self.note("a group with an animated transform was left out");
                    }
                    group_transform = affine;
                }
                Some("fl") => group_paint.fill = fill_paint(item, timing),
                Some("st") => {
                    group_paint.stroke = fill_paint(item, timing);
                    group_paint.stroke_width = property(item, "w", timing)
                        .map(|prop| prop.value_at(0.0, 0))
                        .unwrap_or(0.0);
                }
                _ => {}
            }
        }
        let composed = transform.then(group_transform);
        let inherited = paint.merged(group_paint);
        // The layer's own map is applied once, at the leaf, so a group's transform is
        // composed in its own space and the anchor of the layer is not applied twice.
        let _ = layer_affine;

        for item in items {
            let Some(kind) = item.get("ty").and_then(Value::as_str) else {
                continue;
            };
            match kind {
                "gr" => {
                    if let Some(children) = item.get("it").and_then(Value::as_array) {
                        self.walk(
                            children,
                            composed,
                            inherited,
                            placed,
                            depth + 1,
                            layer_affine,
                            timing,
                        );
                    }
                }
                "rc" | "el" | "sh" => {
                    if placed.len() >= MAX_MOTION_NODES {
                        return;
                    }
                    if let Some(shape) =
                        self.primitive(kind, item, composed, inherited, layer_affine, timing)
                    {
                        placed.push(shape);
                    }
                }
                "gf" | "gs" => self.note("a gradient fill was left out"),
                "tm" => self.note("a trim path was left out"),
                "rp" => self.note("a repeater was left out"),
                "mm" | "op" | "rd" => self.note("a shape modifier was left out"),
                // A paint a scene cannot draw, reported once each.
                _ => {}
            }
        }
    }

    /// One shape, mapped into the canvas space.
    fn primitive(
        &mut self,
        kind: &str,
        item: &Value,
        transform: Affine,
        paint: Paint,
        layer_affine: Affine,
        timing: &Timing,
    ) -> Option<Placed> {
        if paint.fill.is_none() && paint.stroke.is_none() {
            // Nothing to draw: a shape whose only paint was a gradient is reported by
            // the walk and not emitted invisible.
            return None;
        }
        if item.get("d").and_then(Value::as_u64).unwrap_or(1) == 3 {
            self.note("a shape drawn in three dimensions was left out");
            return None;
        }
        let total = layer_affine.then(transform);
        // A rectangle or an ellipse can absorb two axis scales into its own size; a
        // path cannot, because a scene path has one scale.
        let (scale_x, scale_y, rotation_degrees) = match total.as_similarity() {
            Some(similarity) => (
                similarity.scale,
                similarity.scale,
                similarity.rotation_degrees,
            ),
            None => {
                let Some((scale_x, scale_y, rotation)) = total.as_axes() else {
                    self.note("a shape under a shearing transform was left out");
                    return None;
                };
                (scale_x, scale_y, rotation)
            }
        };
        if kind == "sh" && (scale_x - scale_y).abs() > 1e-6 * scale_x.max(1.0) {
            self.note("a path under a non-uniform scale was left out");
            return None;
        }

        match kind {
            "rc" => {
                let size = property(item, "s", timing)?;
                let position =
                    property(item, "p", timing).unwrap_or(Prop::static_value(&[0.0, 0.0]));
                if size.is_animated() || position.is_animated() {
                    self.note("an animated shape size or position was left out");
                    return None;
                }
                let width = size.value_at(0.0, 0) * scale_x;
                let height = size.value_at(0.0, 1) * scale_y;
                // A rectangle or an ellipse needs both sides POSITIVE and finite: a NaN
                // fails every comparison, so one predicate that also refuses a NaN is
                // what keeps a shape the arithmetic could not measure off the timeline.
                if !is_drawable_side(width) || !is_drawable_side(height) {
                    return None;
                }
                let centre = total.apply((position.value_at(0.0, 0), position.value_at(0.0, 1)));
                let corner_radius = property(item, "r", timing)
                    .map(|prop| prop.value_at(0.0, 0) * scale_x.min(scale_y))
                    .unwrap_or(0.0)
                    .max(0.0);
                Some(Placed {
                    kind: PlacedKind::Rectangle {
                        size: (width, height),
                        corner_radius,
                    },
                    centre,
                    rotation_degrees,
                    paint,
                })
            }
            "el" => {
                let size = property(item, "s", timing)?;
                let position =
                    property(item, "p", timing).unwrap_or(Prop::static_value(&[0.0, 0.0]));
                if size.is_animated() || position.is_animated() {
                    self.note("an animated shape size or position was left out");
                    return None;
                }
                let width = size.value_at(0.0, 0) * scale_x;
                let height = size.value_at(0.0, 1) * scale_y;
                // A rectangle or an ellipse needs both sides POSITIVE and finite: a NaN
                // fails every comparison, so one predicate that also refuses a NaN is
                // what keeps a shape the arithmetic could not measure off the timeline.
                if !is_drawable_side(width) || !is_drawable_side(height) {
                    return None;
                }
                let centre = total.apply((position.value_at(0.0, 0), position.value_at(0.0, 1)));
                Some(Placed {
                    kind: PlacedKind::Ellipse {
                        size: (width, height),
                    },
                    centre,
                    rotation_degrees,
                    paint,
                })
            }
            "sh" => {
                let shape = item.get("ks")?;
                let animated = shape.get("a").and_then(Value::as_u64).unwrap_or(0) == 1
                    || shape
                        .get("k")
                        .and_then(|value| value.get("a"))
                        .and_then(Value::as_u64)
                        .unwrap_or(0)
                        == 1;
                if animated {
                    self.note("an animated path shape was left out");
                    return None;
                }
                let points = path_points(shape)?;
                if points.is_empty() {
                    return None;
                }
                let closed = shape.get("c").and_then(Value::as_bool).unwrap_or(false);
                if points.iter().any(|(point, input, output)| {
                    !point.0.is_finite()
                        || !point.1.is_finite()
                        || !input.0.is_finite()
                        || !input.1.is_finite()
                        || !output.0.is_finite()
                        || !output.1.is_finite()
                }) {
                    self.note("a path with a coordinate that is not a number was left out");
                    return None;
                }
                let segments = path_segments(&points, closed, total);
                if segments.len() > MAX_MOTION_PATH_SEGMENTS {
                    self.note("a path with more segments than a scene allows was clipped");
                }
                let segments: Vec<MotionPathSegment> = segments
                    .into_iter()
                    .take(MAX_MOTION_PATH_SEGMENTS)
                    .collect();
                for segment in &segments {
                    for (x, y) in segment.coordinates() {
                        if !x.is_finite()
                            || !y.is_finite()
                            || x.abs() > crate::MAX_MOTION_PATH_COORDINATE
                            || y.abs() > crate::MAX_MOTION_PATH_COORDINATE
                        {
                            self.note("a path drawn outside the canvas was left out");
                            return None;
                        }
                    }
                }
                let mut min_x = f64::INFINITY;
                let mut min_y = f64::INFINITY;
                let mut max_x = f64::NEG_INFINITY;
                let mut max_y = f64::NEG_INFINITY;
                for segment in &segments {
                    for (x, y) in segment.coordinates() {
                        min_x = min_x.min(x);
                        min_y = min_y.min(y);
                        max_x = max_x.max(x);
                        max_y = max_y.max(y);
                    }
                }
                Some(Placed {
                    kind: PlacedKind::Path {
                        segments,
                        fill_rule: MotionFillRule::NonZero,
                    },
                    centre: ((min_x + max_x) / 2.0, (min_y + max_y) / 2.0),
                    rotation_degrees,
                    paint,
                })
            }
            _ => None,
        }
    }
}

/// One vertex of a Lottie path: the point, its incoming handle and its outgoing
/// handle, all in the document's own space.
type Vertex = ((f64, f64), (f64, f64), (f64, f64));

/// Reads `{"i": [[x,y]…], "o": [[x,y]…], "v": [[x,y]…], "c": bool}` into vertices.
fn path_points(shape: &Value) -> Option<Vec<Vertex>> {
    let points = shape.get("v")?.as_array()?;
    let incoming = shape.get("i").and_then(Value::as_array);
    let outgoing = shape.get("o").and_then(Value::as_array);
    let mut vertices = Vec::with_capacity(points.len());
    for (index, point) in points.iter().enumerate() {
        let point = pair(point)?;
        let input = incoming
            .and_then(|list| list.get(index))
            .and_then(pair)
            .unwrap_or((0.0, 0.0));
        let output = outgoing
            .and_then(|list| list.get(index))
            .and_then(pair)
            .unwrap_or((0.0, 0.0));
        // Lottie's handles are RELATIVE to their vertex, which is why they are added
        // here rather than carried around as separate values.
        vertices.push((
            point,
            (point.0 + input.0, point.1 + input.1),
            (point.0 + output.0, point.1 + output.1),
        ));
    }
    Some(vertices)
}

fn pair(value: &Value) -> Option<(f64, f64)> {
    let items = value.as_array()?;
    Some((items.first()?.as_f64()?, items.get(1)?.as_f64()?))
}

/// The scene segments for a Lottie path, mapped into the canvas space.
fn path_segments(points: &[Vertex], closed: bool, transform: Affine) -> Vec<MotionPathSegment> {
    let mut segments = Vec::with_capacity(points.len() + 1);
    segments.push(MotionPathSegment::MoveTo {
        x: transform.apply(points[0].0).0,
        y: transform.apply(points[0].0).1,
    });
    let count = if closed {
        points.len()
    } else {
        points.len() - 1
    };
    for index in 0..count {
        let start = &points[index];
        let end = &points[(index + 1) % points.len()];
        let (c1x, c1y) = transform.apply(start.2);
        let (c2x, c2y) = transform.apply(end.1);
        let (x, y) = transform.apply(end.0);
        let (start_x, start_y) = transform.apply(start.0);
        // A segment whose handles sit on its own endpoints is a straight line, and
        // writing it as a straight line keeps the geometry readable after import.
        let straight = (c1x - start_x).abs() < 1e-9
            && (c1y - start_y).abs() < 1e-9
            && (c2x - x).abs() < 1e-9
            && (c2y - y).abs() < 1e-9;
        if straight {
            segments.push(MotionPathSegment::LineTo { x, y });
        } else {
            segments.push(MotionPathSegment::CubicTo {
                c1x,
                c1y,
                c2x,
                c2y,
                x,
                y,
            });
        }
    }
    if closed {
        segments.push(MotionPathSegment::Close);
    }
    segments
}

/// A Lottie colour is `[r, g, b, a]` in `0..=1`. Opacity multiplies it, because a
/// scene has one alpha per colour and the document may animate the two apart.
fn fill_paint(item: &Value, timing: &Timing) -> Option<MotionColor> {
    let color = property(item, "c", timing)?;
    let alpha = property(item, "o", timing)
        .map(|prop| prop.value_at(0.0, 0) / 100.0)
        .unwrap_or(1.0);
    let has_channel_alpha = matches!(&color, Prop::Static(values) if values.len() >= 4);
    let channel_alpha = if has_channel_alpha {
        color.value_at(0.0, 3)
    } else {
        1.0
    };
    let to_byte = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    Some(MotionColor {
        red: to_byte(color.value_at(0.0, 0)),
        green: to_byte(color.value_at(0.0, 1)),
        blue: to_byte(color.value_at(0.0, 2)),
        alpha: to_byte(alpha * channel_alpha),
    })
}

impl Importer<'_> {
    /// Turns placed shapes into scene nodes, and the animated level into tracks.
    fn emit(
        &mut self,
        placed: &[Placed],
        opacity: f64,
        animated: Option<&AnimatedProps>,
        duration: RationalTime,
    ) {
        let first_index = self.nodes.len();
        for shape in placed {
            let node_id = format!("shape-{}", self.nodes.len());
            let Some(node) = node_for(&node_id, shape, opacity) else {
                continue;
            };
            self.nodes.push(node);
        }
        let (Some(animated), Some(first)) = (animated, placed.first()) else {
            return;
        };
        // The track targets the first node the level emitted, which is the shape the
        // document draws first under that transform.
        self.animate(animated, first, &format!("shape-{first_index}"), duration);
    }

    /// Writes the tracks of one animated level.
    ///
    /// Each property becomes its own scene track, with ITS OWN keyframe times: the
    /// document may key the position at 0 and 90 while the scale is keyed at 0, 45 and
    /// 90, and a track that sampled the union would insert a midpoint the author never
    /// wrote — the value would be right at that instant and the timing wrong either
    /// side of it, which is the kind of near-miss a viewer cannot name but can see.
    ///
    /// The scene turns and scales a node about its own centre, so a rotation or a scale
    /// is EXACT only when the document turns it about that same point. When the anchor
    /// is elsewhere the track is still written and the import says what it could not
    /// reproduce, because the motion is right and only the pivot is approximated — and
    /// a silent wrong pivot is the defect that report exists to prevent.
    fn animate(
        &mut self,
        animated: &AnimatedProps,
        first: &Placed,
        node_id: &str,
        duration: RationalTime,
    ) {
        let duration_ms = duration.numerator() as f64 * 1000.0 / f64::from(duration.denominator());
        let pivot_matches_centre = (animated.anchor.0 - first.centre.0).abs() < 0.5
            && (animated.anchor.1 - first.centre.1).abs() < 0.5;

        if let Some(position) = &animated.position {
            // A translation track is a DELTA from the layer's static position, in the
            // canvas space: the node already sits where the static transform put it.
            let mut x_track = Vec::new();
            let mut y_track = Vec::new();
            for at in position.times() {
                let (easing, curve) = AnimatedProps::segment_easing(position, at);
                let value = (
                    position.value_at(at, 0) - animated.position_at_zero.0,
                    position.value_at(at, 1) - animated.position_at_zero.1,
                );
                let moved = animated.to_canvas.apply_linear(value);
                x_track.push(TrackPoint {
                    at_ms: at,
                    value: moved.0,
                    easing,
                    curve,
                });
                y_track.push(TrackPoint {
                    at_ms: at,
                    value: moved.1,
                    easing,
                    curve,
                });
            }
            self.push_track(node_id, MotionProperty::TranslationX, &x_track, duration_ms);
            self.push_track(node_id, MotionProperty::TranslationY, &y_track, duration_ms);
        }
        if let Some(rotation) = &animated.rotation {
            let mut track = Vec::new();
            for at in rotation.times() {
                let (easing, curve) = AnimatedProps::segment_easing(rotation, at);
                track.push(TrackPoint {
                    at_ms: at,
                    // The scene ADDS the track to the node's own rotation, so the track
                    // is the delta from the static value.
                    value: rotation.value_at(at, 0) - animated.rotation_at_zero,
                    easing,
                    curve,
                });
            }
            if !pivot_matches_centre && track.iter().any(|point| point.value.abs() > 1e-9) {
                self.note(
                    "a rotation about a point that is not the shape's centre was approximated",
                );
            }
            self.push_track(node_id, MotionProperty::Rotation, &track, duration_ms);
        }
        if let Some(scale) = &animated.scale {
            let mut track = Vec::new();
            for at in scale.times() {
                let (easing, curve) = AnimatedProps::segment_easing(scale, at);
                track.push(TrackPoint {
                    at_ms: at,
                    // Lottie's scale is a percentage and a scene multiplies, so this is
                    // the multiplier the node's own size is already expressed in.
                    value: (scale.value_at(at, 0) / 100.0).max(0.0),
                    easing,
                    curve,
                });
            }
            let moves = track.iter().any(|point| (point.value - 1.0).abs() > 1e-9);
            if !pivot_matches_centre && moves {
                self.note("a scale about a point that is not the shape's centre was approximated");
            }
            self.push_track(node_id, MotionProperty::Scale, &track, duration_ms);
        }
        if let Some(animation_opacity) = &animated.opacity {
            let mut track = Vec::new();
            for at in animation_opacity.times() {
                let (easing, curve) = AnimatedProps::segment_easing(animation_opacity, at);
                track.push(TrackPoint {
                    at_ms: at,
                    value: (animation_opacity.value_at(at, 0) / 100.0).clamp(0.0, 1.0),
                    easing,
                    curve,
                });
            }
            self.push_track(node_id, MotionProperty::Opacity, &track, duration_ms);
        }
    }

    /// Adds one track, collapsing a track that never moves into nothing.
    fn push_track(
        &mut self,
        node_id: &str,
        property: MotionProperty,
        points: &[TrackPoint],
        duration_ms: f64,
    ) {
        if points.len() < 2 {
            return;
        }
        let still = points
            .iter()
            .all(|point| (point.value - points[0].value).abs() < 1e-9);
        if still {
            return;
        }
        if self.animations.len() >= MAX_MOTION_ANIMATIONS {
            self.note("an animation with more tracks than a scene allows was clipped");
            return;
        }
        let mut keyframes = Vec::with_capacity(points.len());
        for (index, point) in points.iter().enumerate() {
            let at = point.at_ms.round().max(0.0).min(duration_ms) as i64;
            let at = RationalTime::new(at, 1000).unwrap_or(RationalTime::ZERO);
            // A scene refuses keyframes out of order, and a document can repeat one
            // instant; the later value wins because that is what a viewer sees.
            if let Some(previous) = keyframes.last() {
                let previous: &MotionKeyframe = previous;
                if at == previous.at {
                    let _ = index;
                    keyframes.pop();
                } else if at < previous.at {
                    continue;
                }
            }
            keyframes.push(MotionKeyframe {
                at,
                value: point.value,
                easing: point.easing,
                easing_curve: point.curve,
            });
        }
        if keyframes.len() < 2 || keyframes.len() > MAX_MOTION_KEYFRAMES {
            if keyframes.len() > MAX_MOTION_KEYFRAMES {
                self.note("a property with more keyframes than a scene allows was clipped");
            }
            return;
        }
        self.animations.push(MotionAnimation {
            node_id: node_id.to_owned(),
            property,
            keyframes,
            easing: MotionEasing::Linear,
            easing_curve: None,
        });
    }
}

/// One scene node for one placed shape.
fn node_for(node_id: &str, shape: &Placed, opacity: f64) -> Option<MotionNode> {
    let (kind, size, corner_radius, path) = match &shape.kind {
        PlacedKind::Rectangle {
            size,
            corner_radius,
        } => (
            MotionNodeKind::Rectangle,
            Some(*size),
            Some(*corner_radius).filter(|radius| *radius > 0.0),
            None,
        ),
        PlacedKind::Ellipse { size } => (MotionNodeKind::Ellipse, Some(*size), None, None),
        PlacedKind::Path {
            segments,
            fill_rule,
        } => (
            MotionNodeKind::Path,
            None,
            None,
            Some(MotionPath {
                segments: segments.clone(),
                fill_rule: *fill_rule,
            }),
        ),
    };
    // A shape's node position is its top-left for a box, and the origin for a path
    // whose segments are already absolute: a path carries its own geometry, and adding
    // a position to it would move the drawing twice.
    let position = match kind {
        MotionNodeKind::Path => MotionPoint { x: 0.0, y: 0.0 },
        _ => {
            let size = size?;
            MotionPoint {
                x: shape.centre.0 - size.0 / 2.0,
                y: shape.centre.1 - size.1 / 2.0,
            }
        }
    };
    let stroke_width = shape
        .paint
        .stroke
        .map(|_| shape.paint.stroke_width.max(0.0))
        .filter(|width| *width > 0.0);
    Some(MotionNode {
        node_id: node_id.to_owned(),
        kind,
        children: None,
        text: None,
        position: Some(position),
        size: size.map(|(width, height)| MotionSize { width, height }),
        end: None,
        fill: shape.paint.fill,
        stroke: shape.paint.stroke,
        stroke_width,
        font_size: None,
        asset_id: None,
        opacity: Some(opacity.clamp(0.0, 1.0)).filter(|value| *value < 1.0),
        rotation_degrees: Some(shape.rotation_degrees).filter(|value| value.abs() > 1e-9),
        spans: None,
        font: None,
        font_weight: None,
        text_align: None,
        line_height: None,
        letter_spacing: None,
        corner_radius,
        gradient: None,
        path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{evaluate_scene, validate_scene};

    /// The badge the companion renderer is tested with: one rounded square whose
    /// scale and rotation animate.
    const BADGE: &str = include_str!("../../../scripts/lottie-render/or-badge.json");

    fn scene(document: &str) -> LottieScene {
        scene_from_lottie(document.as_bytes(), "Imported", None).expect("the document imports")
    }

    /// Builds a zip of stored members. A `.lottie` is an ordinary zip, so a lane can
    /// write one without a compressor: the reader has to handle "stored" anyway.
    fn zip_of(members: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut directory = Vec::new();
        for (name, body) in members {
            let offset = out.len() as u32;
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes()); // version needed
            out.extend_from_slice(&0u16.to_le_bytes()); // flags
            out.extend_from_slice(&0u16.to_le_bytes()); // method: stored
            out.extend_from_slice(&0u16.to_le_bytes()); // time
            out.extend_from_slice(&0u16.to_le_bytes()); // date
            out.extend_from_slice(&crc32(body).to_le_bytes());
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // extra
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(body);

            directory.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            directory.extend_from_slice(&20u16.to_le_bytes()); // made by
            directory.extend_from_slice(&20u16.to_le_bytes()); // version needed
            directory.extend_from_slice(&0u16.to_le_bytes()); // flags
            directory.extend_from_slice(&0u16.to_le_bytes()); // method: stored
            directory.extend_from_slice(&0u16.to_le_bytes()); // time
            directory.extend_from_slice(&0u16.to_le_bytes()); // date
            directory.extend_from_slice(&crc32(body).to_le_bytes());
            directory.extend_from_slice(&(body.len() as u32).to_le_bytes());
            directory.extend_from_slice(&(body.len() as u32).to_le_bytes());
            directory.extend_from_slice(&(name.len() as u16).to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes()); // extra
            directory.extend_from_slice(&0u16.to_le_bytes()); // comment
            directory.extend_from_slice(&0u16.to_le_bytes()); // disk
            directory.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
            directory.extend_from_slice(&0u32.to_le_bytes()); // external attrs
            directory.extend_from_slice(&offset.to_le_bytes());
            directory.extend_from_slice(name.as_bytes());
        }
        let directory_offset = out.len() as u32;
        let directory_size = directory.len() as u32;
        out.extend_from_slice(&directory);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // disk
        out.extend_from_slice(&0u16.to_le_bytes()); // directory disk
        out.extend_from_slice(&(members.len() as u16).to_le_bytes());
        out.extend_from_slice(&(members.len() as u16).to_le_bytes());
        out.extend_from_slice(&directory_size.to_le_bytes());
        out.extend_from_slice(&directory_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // comment
        out
    }

    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for byte in bytes {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xedb8_8320 & mask);
            }
        }
        !crc
    }

    /// The badge, deflated the way a `.lottie` tool would write it, plus a manifest
    /// naming it — the shape a real dotLottie file has.
    fn deflated_container(manifest: &str, member: &str, animation: &[u8]) -> Vec<u8> {
        use flate2::write::DeflateEncoder;
        use std::io::Write;
        let mut encoder = DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(animation).unwrap();
        let compressed = encoder.finish().unwrap();
        let mut out = Vec::new();
        let mut directory = Vec::new();
        for (name, body, deflated) in [
            ("manifest.json", manifest.as_bytes().to_vec(), false),
            (member, compressed, true),
        ] {
            let offset = out.len() as u32;
            let method: u16 = if deflated { 8 } else { 0 };
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(
                &crc32(animation_for_crc(name, manifest, animation)).to_le_bytes(),
            );
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
            out.extend_from_slice(
                &(animation_for_crc(name, manifest, animation).len() as u32).to_le_bytes(),
            );
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&body);

            directory.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            directory.extend_from_slice(&20u16.to_le_bytes());
            directory.extend_from_slice(&20u16.to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&method.to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(
                &crc32(animation_for_crc(name, manifest, animation)).to_le_bytes(),
            );
            directory.extend_from_slice(&(body.len() as u32).to_le_bytes());
            directory.extend_from_slice(
                &(animation_for_crc(name, manifest, animation).len() as u32).to_le_bytes(),
            );
            directory.extend_from_slice(&(name.len() as u16).to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&0u32.to_le_bytes());
            directory.extend_from_slice(&offset.to_le_bytes());
            directory.extend_from_slice(name.as_bytes());
        }
        let directory_offset = out.len() as u32;
        let directory_size = directory.len() as u32;
        out.extend_from_slice(&directory);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&directory_size.to_le_bytes());
        out.extend_from_slice(&directory_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    fn animation_for_crc<'a>(name: &str, manifest: &'a str, animation: &'a [u8]) -> &'a [u8] {
        if name == "manifest.json" {
            manifest.as_bytes()
        } else {
            animation
        }
    }

    #[test]
    fn a_dotlottie_container_opens_through_the_same_door_as_a_plain_document() {
        let animation = BADGE.as_bytes();
        let container = zip_of(&[
            (
                "manifest.json",
                br#"{"version":"1","generator":"or","animations":[{"id":"badge"}]}"#,
            ),
            ("animations/badge.json", animation),
        ]);
        let imported = scene_from_lottie(&container, "Badge", None).unwrap();
        let plain = scene_from_lottie(animation, "Badge", None).unwrap();
        // The container is a wrapper, not a second format: the same animation has to
        // arrive as the same scene, node for node and track for track.
        assert_eq!(imported.scene, plain.scene);
        assert_eq!(imported.dropped, plain.dropped);
    }

    #[test]
    fn a_deflated_container_is_unpacked() {
        let animation = BADGE.as_bytes();
        let container = deflated_container(
            r#"{"version":"1","animations":[{"id":"badge"}]}"#,
            "animations/badge.json",
            animation,
        );
        let unpacked = animation_from_container(&container).unwrap();
        assert_eq!(unpacked.animation, animation);
        assert_eq!(unpacked.member, "animations/badge.json");
        // And the whole scene imports from the compressed bytes, which is what a real
        // `.lottie` download is.
        let imported = scene_from_lottie(&container, "Badge", None).unwrap();
        assert_eq!(imported.scene.nodes.len(), 1);
    }

    #[test]
    fn a_container_without_an_animation_says_so() {
        let container = zip_of(&[("manifest.json", br#"{"version":"1"}"#)]);
        let error = animation_from_container(&container).unwrap_err();
        assert_eq!(error.code(), "MOTION_LOTTIE_UNREADABLE");
        assert!(error.message().contains("no animations"), "{error:?}");
    }

    #[test]
    fn a_file_that_is_neither_a_document_nor_a_container_is_refused_by_its_own_door() {
        let error = animation_from_container(b"not a zip").unwrap_err();
        assert!(error.message().contains("zip header"), "{error:?}");
    }

    #[test]
    fn a_truncated_container_is_refused_rather_than_walked_off_the_end() {
        let mut container = zip_of(&[("animations/badge.json", BADGE.as_bytes())]);
        container.truncate(container.len() / 2);
        assert!(animation_from_container(&container).is_err());
    }

    #[test]
    fn a_shape_becomes_a_node_a_person_can_edit() {
        let imported = scene(BADGE);
        assert_eq!(imported.scene.nodes.len(), 1);
        let node = &imported.scene.nodes[0];
        assert_eq!(node.kind, MotionNodeKind::Rectangle);
        // 220x220 in the document, which is the number a person editing it reads.
        let size = node.size.expect("a rectangle carries its box");
        assert!((size.width - 220.0).abs() < 0.001, "{size:?}");
        assert!((size.height - 220.0).abs() < 0.001, "{size:?}");
        // Centred at 320,180 inside a 640x360 canvas.
        let position = node.position.expect("a rectangle carries its position");
        assert!((position.x - 210.0).abs() < 0.001, "{position:?}");
        assert!((position.y - 70.0).abs() < 0.001, "{position:?}");
        let radius = node.corner_radius.expect("the document rounds the corners");
        assert!((radius - 28.0).abs() < 0.001);
        assert_eq!(
            node.fill.map(|fill| (fill.red, fill.green, fill.blue)),
            Some((23, 23, 28))
        );
        // And the whole thing validates, which is what makes it a scene rather than a
        // pile of values.
        assert!(validate_scene(&imported.scene).ok);
    }

    #[test]
    fn an_animated_transform_becomes_tracks_with_its_own_curves() {
        let imported = scene(BADGE);
        assert!(!imported.scene.animations.is_empty(), "the badge animates");
        // The document turns 0 -> 90 degrees, so the rotation track is that delta.
        let rotation = imported
            .scene
            .animations
            .iter()
            .find(|animation| animation.property == MotionProperty::Rotation)
            .expect("the badge rotates");
        assert_eq!(rotation.keyframes.first().unwrap().value, 0.0);
        assert!(
            (rotation.keyframes.last().unwrap().value - 90.0).abs() < 0.001,
            "{:?}",
            rotation.keyframes
        );
        // And the curve is the document's own, on the segment that starts at the first
        // keyframe: its `o` handle (x 0.6, y 0) is the FIRST control point and its `i`
        // handle (x 0.4, y 1) the second, which is the order Lottie's own player uses.
        let curve = rotation.keyframes[0]
            .easing_curve
            .expect("the segment carries the document's curve");
        assert!((curve[0] - 0.6).abs() < 1e-9, "{curve:?}");
        assert!((curve[1] - 0.0).abs() < 1e-9, "{curve:?}");
        assert!((curve[2] - 0.4).abs() < 1e-9, "{curve:?}");
        assert!((curve[3] - 1.0).abs() < 1e-9, "{curve:?}");
        // The curve must be a FUNCTION of time: both x components inside 0..=1, which
        // is the rule a scene already holds every easing curve to.
        assert!(curve[0] <= 1.0 && curve[2] <= 1.0 && curve[0] >= 0.0 && curve[2] >= 0.0);
    }

    #[test]
    fn a_scale_keyframe_animation_is_read_as_a_multiplier() {
        let imported = scene(BADGE);
        let scale = imported
            .scene
            .animations
            .iter()
            .find(|animation| animation.property == MotionProperty::Scale)
            .expect("the badge scales");
        // The document's 70% -> 100% -> 70% is a multiplier of 0.7 -> 1.0 -> 0.7.
        let values: Vec<f64> = scale.keyframes.iter().map(|key| key.value).collect();
        assert_eq!(values.len(), 3, "{values:?}");
        assert!((values[0] - 0.7).abs() < 1e-9, "{values:?}");
        assert!((values[1] - 1.0).abs() < 1e-9, "{values:?}");
        assert!((values[2] - 0.7).abs() < 1e-9, "{values:?}");
    }

    #[test]
    fn the_animation_draws_differently_at_its_two_ends() {
        let imported = scene(BADGE);
        let scene = &imported.scene;
        let node_id = scene.nodes[0].node_id.clone();
        let corner_at = |milliseconds: i64| {
            let frame = evaluate_scene(
                scene,
                RationalTime::new(milliseconds, 1000).expect("a valid time"),
            )
            .expect("the scene evaluates");
            frame
                .instructions
                .iter()
                .find(|instruction| instruction.node_id == node_id)
                .map(|instruction| (instruction.rotation_degrees, instruction.scale))
                .expect("the node is drawn")
        };
        let (start_rotation, start_scale) = corner_at(0);
        let (end_rotation, end_scale) = corner_at(2_990);
        assert!((start_rotation).abs() < 0.01, "{start_rotation}");
        assert!((end_rotation - 90.0).abs() < 1.0, "{end_rotation}");
        // 70% at the start and the end, 100% in the middle: a scene applies the scale,
        // which is the whole point of importing it as a value.
        assert!((start_scale - 0.7).abs() < 0.01, "{start_scale}");
        assert!((end_scale - 0.7).abs() < 0.01, "{end_scale}");
    }

    #[test]
    fn a_gradient_and_a_trim_path_are_reported_rather_than_invented() {
        let document = r##"{
          "v": "5.7.1", "fr": 30, "ip": 0, "op": 30, "w": 100, "h": 100,
          "layers": [{
            "ty": 4, "ind": 1, "nm": "shape",
            "ks": {"o": {"a": 0, "k": 100}, "r": {"a": 0, "k": 0},
                   "p": {"a": 0, "k": [50, 50]}, "a": {"a": 0, "k": [0, 0]},
                   "s": {"a": 0, "k": [100, 100]}},
            "shapes": [{"ty": "gr", "it": [
              {"ty": "rc", "s": {"a": 0, "k": [40, 40]}, "p": {"a": 0, "k": [0, 0]}, "r": {"a": 0, "k": 0}},
              {"ty": "gf", "c": {"a": 0, "k": [1, 0, 0]}, "o": {"a": 0, "k": 100}},
              {"ty": "tm", "s": {"a": 0, "k": 0}, "e": {"a": 0, "k": 100}, "o": {"a": 0, "k": 0}},
              {"ty": "tr", "p": {"a": 0, "k": [0, 0]}, "a": {"a": 0, "k": [0, 0]},
               "s": {"a": 0, "k": [100, 100]}, "r": {"a": 0, "k": 0}, "o": {"a": 0, "k": 100}}
            ]}]
          }]
        }"##;
        let error = scene_from_lottie(document.as_bytes(), "Shaded", None)
            .expect_err("nothing a scene can draw");
        // The reasons are IN the refusal, so a person learns what to change instead of
        // reading "your file is broken".
        assert!(error.message().contains("gradient fill"), "{error:?}");
        assert!(error.message().contains("trim path"), "{error:?}");
    }

    #[test]
    fn a_hold_keyframe_steps_instead_of_gliding() {
        let document = r##"{
          "v": "5.7.1", "fr": 10, "ip": 0, "op": 20, "w": 100, "h": 100,
          "layers": [{
            "ty": 4, "ind": 1, "nm": "box",
            "ks": {"o": {"a": 0, "k": 100},
                   "r": {"a": 0, "k": 0},
                   "p": {"a": 1, "k": [
                     {"t": 0, "s": [0, 0], "e": [100, 0], "h": 1},
                     {"t": 10, "s": [100, 0]}
                   ]},
                   "a": {"a": 0, "k": [0, 0]},
                   "s": {"a": 0, "k": [100, 100]}},
            "shapes": [{"ty": "gr", "it": [
              {"ty": "rc", "s": {"a": 0, "k": [20, 20]}, "p": {"a": 0, "k": [0, 0]}, "r": {"a": 0, "k": 0}},
              {"ty": "fl", "c": {"a": 0, "k": [1, 1, 1]}, "o": {"a": 0, "k": 100}, "r": 1},
              {"ty": "tr", "p": {"a": 0, "k": [0, 0]}, "a": {"a": 0, "k": [0, 0]},
               "s": {"a": 0, "k": [100, 100]}, "r": {"a": 0, "k": 0}, "o": {"a": 0, "k": 100}}
            ]}]
          }]
        }"##;
        let imported = scene(document);
        let track = imported
            .scene
            .animations
            .iter()
            .find(|animation| animation.property == MotionProperty::TranslationX)
            .expect("the box moves");
        assert_eq!(
            track.keyframes[0].easing,
            Some(MotionEasing::Hold),
            "a hold keyframe must stay a step, not become a fast curve"
        );
        // Halfway through, the value is still the start: a hold only lands at its end.
        let half = imported.scene.nodes[0].node_id.clone();
        let frame = evaluate_scene(
            &imported.scene,
            RationalTime::new(500, 1000).expect("a valid time"),
        )
        .expect("it evaluates");
        let instruction = frame
            .instructions
            .iter()
            .find(|instruction| instruction.node_id == half)
            .expect("the box is drawn");
        assert_eq!(
            instruction.position.x,
            imported.scene.nodes[0].position.unwrap().x
        );
    }

    #[test]
    fn a_lottie_that_is_not_one_is_refused_with_its_own_code() {
        let error = scene_from_lottie(b"{\"hello\":1}", "Nope", None).expect_err("not a Lottie");
        assert_eq!(error.code(), "MOTION_LOTTIE_UNREADABLE");
        assert!(error.message().contains("no layers"), "{error:?}");
        let error = scene_from_lottie(b"<svg", "Nope", None).expect_err("not JSON");
        assert!(
            error.message().contains("not readable Lottie JSON"),
            "{error:?}"
        );
    }

    #[test]
    fn an_oversized_document_is_refused_before_it_is_parsed() {
        let mut bytes = vec![b'{'];
        bytes.resize(MAX_LOTTIE_BYTES + 1, b' ');
        let error = scene_from_lottie(&bytes, "Huge", None).expect_err("too large");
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
