//! Vector artwork, rasterised in-process.
//!
//! The media runtime is FFmpeg, and the shipped FFmpeg profile has no SVG
//! decoder: it can open a PNG and nothing else vector. Rather than hand this to
//! a companion tool the owner would have to install — which is the thing this
//! mission set out to remove — the app rasterises the file itself with `resvg`
//! and imports the result as an ordinary image.
//!
//! The rasterisation is bounded on purpose. An SVG is a document with its own
//! idea of size, and one that declares 40000x40000 would either fail to
//! allocate or produce a frame the compositor can never use, so the longest edge
//! is clamped and the aspect ratio kept.

use std::fmt;
use std::path::Path;

/// The longest edge an imported vector is rasterised to.
///
/// 4096 keeps a 4K export sharp when the artwork fills the frame, and keeps the
/// decoded frame at 64 MB in RGBA, which is the same order as a 4K video frame.
pub const MAX_SVG_EDGE: u32 = 4096;

/// Why a vector file could not become pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SvgError(String);

impl SvgError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }

    /// The message as it is shown to the owner.
    pub fn message(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SvgError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for SvgError {}

/// One rasterised vector file: a PNG the media pipeline can import as-is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SvgRaster {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// True when this path is named as a vector file the app can rasterise.
pub fn is_svg_path(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("svg"))
}

/// Rasterises SVG bytes at their own aspect ratio, clamped to `max_edge`.
pub fn rasterize(bytes: &[u8], max_edge: u32) -> Result<SvgRaster, SvgError> {
    let options = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(bytes, &options)
        .map_err(|error| SvgError::new(format!("this file is not readable SVG: {error}")))?;
    let size = tree.size();
    let intrinsic_width = size.width().max(1.0);
    let intrinsic_height = size.height().max(1.0);
    let edge = max_edge.max(1) as f32;
    // Only ever shrink. An SVG that fits is rasterised at the size its author
    // drew, so a 64 px icon stays a 64 px image instead of a 4096 px bitmap
    // holding 64 MB of transparent corners; the compositor scales it up when it
    // is placed larger, which is what a vector is for.
    let scale = (edge / intrinsic_width.max(intrinsic_height)).min(1.0);
    let width = (intrinsic_width * scale).round().max(1.0) as u32;
    let height = (intrinsic_height * scale).round().max(1.0) as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| SvgError::new(format!("{width}x{height} is too large to rasterise")))?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let png = pixmap.encode_png().map_err(|error| {
        SvgError::new(format!(
            "the rasterised image could not be written: {error}"
        ))
    })?;
    Ok(SvgRaster { png, width, height })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BADGE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="32">
  <rect width="64" height="32" fill="#101010"/>
  <circle cx="16" cy="16" r="8" fill="#ffffff"/>
</svg>"##;

    #[test]
    fn a_vector_file_becomes_a_png_with_its_own_aspect_ratio() {
        let raster = rasterize(BADGE, MAX_SVG_EDGE).expect("the badge rasterises");
        assert_eq!((raster.width, raster.height), (64, 32));
        assert_eq!(&raster.png[..8], b"\x89PNG\r\n\x1a\n");
    }

    #[test]
    fn a_huge_document_is_clamped_instead_of_allocated() {
        let huge = br##"<svg xmlns="http://www.w3.org/2000/svg" width="40000" height="20000"><rect width="40000" height="20000" fill="#000"/></svg>"##;
        let raster = rasterize(huge, 64).expect("the clamp keeps it small");
        assert_eq!((raster.width, raster.height), (64, 32));
    }

    #[test]
    fn a_broken_file_says_so_instead_of_panicking() {
        let error = rasterize(b"<svg", MAX_SVG_EDGE).expect_err("truncated SVG is refused");
        assert!(error.message().contains("not readable SVG"), "{error}");
    }

    #[test]
    fn only_svg_paths_are_claimed() {
        assert!(is_svg_path(Path::new("/tmp/logo.svg")));
        assert!(is_svg_path(Path::new("/tmp/LOGO.SVG")));
        assert!(!is_svg_path(Path::new("/tmp/logo.png")));
        assert!(!is_svg_path(Path::new("/tmp/logo")));
    }
}
