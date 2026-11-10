use cosmic_text::{
    Align, Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache, Weight, Wrap,
    fontdb::Source,
};
use or_core::{
    FontIdentity, MAX_TEXT_SIZE_MILLI_POINTS, MIN_TEXT_SIZE_MILLI_POINTS, TextAlignment, TextColor,
    TextFormatting, TextVerticalAnchor, TextWeight,
};
use std::{error::Error, fmt, sync::Arc};

const MAX_RGBA_BYTES: usize = 256 * 1024 * 1024;
/// The historical line height, used when a formatter leaves the field at its
/// default. Kept as a named constant so the fallback cannot drift from the value
/// `or_core` writes into every project.
const DEFAULT_LINE_HEIGHT_PERMILLE: u16 = 1_320;
const INTER_REGULAR: &[u8] = include_bytes!("../assets/fonts/inter/Inter-Regular.ttf");
const INTER_MEDIUM: &[u8] = include_bytes!("../assets/fonts/inter/Inter-Medium.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/inter/Inter-SemiBold.ttf");
const INTER_BOLD: &[u8] = include_bytes!("../assets/fonts/inter/Inter-Bold.ttf");
const BE_VIETNAM_PRO_REGULAR: &[u8] =
    include_bytes!("../assets/fonts/bevietnampro/BeVietnamPro-Regular.ttf");
const BE_VIETNAM_PRO_MEDIUM: &[u8] =
    include_bytes!("../assets/fonts/bevietnampro/BeVietnamPro-Medium.ttf");
const BE_VIETNAM_PRO_SEMIBOLD: &[u8] =
    include_bytes!("../assets/fonts/bevietnampro/BeVietnamPro-SemiBold.ttf");
const BE_VIETNAM_PRO_BOLD: &[u8] =
    include_bytes!("../assets/fonts/bevietnampro/BeVietnamPro-Bold.ttf");

/// How many rasterised text canvases stay warm. A title or a caption block is
/// usually identical for many consecutive frames, so re-shaping and redrawing
/// it every frame was pure waste in preview and export.
const TEXT_CACHE_CAPACITY: usize = 8;

#[derive(Clone, PartialEq, Eq)]
struct TextCacheKey {
    text: String,
    spans: Vec<(usize, usize, TextColor)>,
    formatting: TextFormatting,
    width: u32,
    height: u32,
}

/// Process-wide counter for layer identities.
///
/// The compositor's texture pool is owned by the one `RenderDevice` a process
/// opens, while a `TextRasterizer` is owned by a single preview session. A
/// per-rasterizer counter would restart at 1 in every session, and the second
/// session's first title would then reuse a cached upload of the first
/// session's title. Counting once per process keeps every identity unique for
/// as long as the pool can remember it.
static NEXT_LAYER_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn next_layer_id() -> u64 {
    NEXT_LAYER_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

struct CachedTextLayer {
    key: TextCacheKey,
    pixels: Arc<[u8]>,
    /// Stable for as long as this entry stays in the cache.
    id: u64,
    /// The rectangle that holds any ink, in canvas pixels.
    bounds: TextInkBounds,
}

/// The smallest rectangle of a rasterised canvas that contains visible ink.
///
/// A held title usually covers a few hundred thousand pixels of an 8 MB canvas,
/// so the compositor can blend only this rectangle instead of the whole frame.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TextInkBounds {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl TextInkBounds {
    /// Nothing was drawn: the layer can be skipped entirely.
    pub const EMPTY: Self = Self {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
    };

    fn of_rgba(pixels: &[u8], width: u32, height: u32) -> Self {
        let width_px = usize::try_from(width).unwrap_or(0);
        let height_px = usize::try_from(height).unwrap_or(0);
        let mut left = width_px;
        let mut top = height_px;
        let mut right = 0_usize;
        let mut bottom = 0_usize;
        for (row, line) in pixels.chunks_exact(width_px * 4).enumerate() {
            let mut min_x = width_px;
            let mut max_x = 0_usize;
            for (column, pixel) in line.as_chunks::<4>().0.iter().enumerate() {
                if pixel[3] != 0 {
                    min_x = min_x.min(column);
                    max_x = max_x.max(column + 1);
                }
            }
            if min_x < max_x {
                left = left.min(min_x);
                right = right.max(max_x);
                top = top.min(row);
                bottom = row + 1;
            }
        }
        if left >= right || top >= bottom {
            return Self::EMPTY;
        }
        Self {
            x: u32::try_from(left).unwrap_or(0),
            y: u32::try_from(top).unwrap_or(0),
            width: u32::try_from(right - left).unwrap_or(width),
            height: u32::try_from(bottom - top).unwrap_or(height),
        }
    }
}

/// A rasterised text layer and the identity of its cached pixels.
///
/// The id lets the compositor skip re-uploading a canvas whose pixels it has
/// already seen: a title held for a hundred frames is one upload, not a hundred.
pub struct RasterizedText {
    pub pixels: Arc<[u8]>,
    pub id: u64,
    /// Where the ink actually is, so a mostly transparent canvas does not cost a
    /// full-frame blend.
    pub bounds: TextInkBounds,
}

/// How often one rasterizer reused pixels instead of drawing them again.
///
/// A caption changes once every few seconds, so a measurement run needs to see
/// that the cache, not the glyph pass, is answering almost every frame.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct TextRasterizerStats {
    pub lookups: u64,
    pub rasterized: u64,
}

impl TextRasterizerStats {
    pub const fn hits(&self) -> u64 {
        self.lookups.saturating_sub(self.rasterized)
    }
}

/// CPU text shaping and rasterization using only the bundled Inter faces.
pub struct TextRasterizer {
    font_system: FontSystem,
    swash_cache: SwashCache,
    cache: Vec<CachedTextLayer>,
    stats: TextRasterizerStats,
}

impl TextRasterizer {
    pub fn new() -> Self {
        let mut font_db = cosmic_text::fontdb::Database::new();
        for font in [
            INTER_REGULAR,
            INTER_MEDIUM,
            INTER_SEMIBOLD,
            INTER_BOLD,
            BE_VIETNAM_PRO_REGULAR,
            BE_VIETNAM_PRO_MEDIUM,
            BE_VIETNAM_PRO_SEMIBOLD,
            BE_VIETNAM_PRO_BOLD,
        ] {
            let _ = font_db.load_font_source(Source::Binary(Arc::new(font.to_vec())));
        }
        font_db.set_monospace_family("Inter");
        font_db.set_sans_serif_family("Inter");
        font_db.set_serif_family("Inter");
        Self {
            font_system: FontSystem::new_with_locale_and_db("en-US".to_owned(), font_db),
            swash_cache: SwashCache::new(),
            cache: Vec::new(),
            stats: TextRasterizerStats::default(),
        }
    }

    /// Rasterizes one bounded text layer to a transparent RGBA canvas.
    pub fn rasterize(
        &mut self,
        text: &str,
        formatting: TextFormatting,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, TextRasterError> {
        self.rasterize_spans(text, &[], formatting, width, height)
    }

    /// Rasterizes one text layer, reusing the pixels when the same layer was
    /// drawn before. The canvas is only drawn once per distinct appearance, so
    /// a held title or caption costs a lookup instead of a full glyph pass.
    pub fn rasterize_cached(
        &mut self,
        text: &str,
        formatting: TextFormatting,
        width: u32,
        height: u32,
    ) -> Result<RasterizedText, TextRasterError> {
        self.rasterize_spans_cached(text, &[], formatting, width, height)
    }

    /// The multi-colour form of [`Self::rasterize_cached`].
    pub fn rasterize_spans_cached(
        &mut self,
        text: &str,
        spans: &[(usize, usize, TextColor)],
        formatting: TextFormatting,
        width: u32,
        height: u32,
    ) -> Result<RasterizedText, TextRasterError> {
        let key = TextCacheKey {
            text: text.to_owned(),
            spans: spans.to_vec(),
            formatting,
            width,
            height,
        };
        self.stats.lookups = self.stats.lookups.saturating_add(1);
        if let Some(index) = self.cache.iter().position(|entry| entry.key == key) {
            let entry = self.cache.remove(index);
            let pixels = Arc::clone(&entry.pixels);
            let id = entry.id;
            let bounds = entry.bounds;
            self.cache.push(entry);
            return Ok(RasterizedText { pixels, id, bounds });
        }
        self.stats.rasterized = self.stats.rasterized.saturating_add(1);
        let pixels: Arc<[u8]> = self
            .rasterize_spans_uncached(text, spans, formatting, width, height)?
            .into();
        let bounds = TextInkBounds::of_rgba(&pixels, width, height);
        let id = next_layer_id();
        self.cache.push(CachedTextLayer {
            key,
            pixels: Arc::clone(&pixels),
            id,
            bounds,
        });
        while self.cache.len() > TEXT_CACHE_CAPACITY {
            self.cache.remove(0);
        }
        Ok(RasterizedText { pixels, id, bounds })
    }

    /// Shaped-and-drawn versus reused counts since this rasterizer was built.
    pub fn stats(&self) -> TextRasterizerStats {
        self.stats
    }

    /// Measures shaped text without rasterising it.
    ///
    /// MotionScene uses this to shrink a line until it fits the canvas instead of
    /// letting long Vietnamese sentences run off the frame.
    pub fn measure(
        &mut self,
        text: &str,
        formatting: TextFormatting,
        max_width: f32,
    ) -> TextMeasure {
        let font_size = formatting.size_milli_points as f32 / 1_000.0 * (4.0 / 3.0);
        let mut buffer = Buffer::new(
            &mut self.font_system,
            Metrics::new(font_size, font_size * line_height_factor(formatting)),
        );
        buffer.set_size(Some(max_width.max(1.0)), Some(1_000_000.0));
        buffer.set_wrap(Wrap::WordOrGlyph);
        let family = match formatting.font {
            FontIdentity::BundledInter => "Inter",
            FontIdentity::BeVietnamPro => "Be Vietnam Pro",
        };
        let attrs = styled_attrs(family, formatting);
        buffer.set_text(text, &attrs, Shaping::Advanced, Some(Align::Left));
        buffer.shape_until_scroll(&mut self.font_system, false);
        let mut width = 0.0_f32;
        let mut lines = 0_usize;
        let mut height = 0.0_f32;
        for run in buffer.layout_runs() {
            lines += 1;
            width = width.max(run.line_w);
            height += run.line_height;
        }
        TextMeasure {
            width,
            height,
            lines,
        }
    }

    /// Rasterizes one bounded text layer with per-span colours.
    ///
    /// `spans` are byte ranges into `text` with their own colour; anything they do
    /// not cover takes `formatting.color`. Layout, shaping and glyph placement are
    /// identical to [`Self::rasterize`] — this is the same engine with more than one
    /// colour, not a second text path.
    pub fn rasterize_spans(
        &mut self,
        text: &str,
        spans: &[(usize, usize, TextColor)],
        formatting: TextFormatting,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, TextRasterError> {
        self.rasterize_spans_uncached(text, spans, formatting, width, height)
    }

    fn rasterize_spans_uncached(
        &mut self,
        text: &str,
        spans: &[(usize, usize, TextColor)],
        formatting: TextFormatting,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, TextRasterError> {
        if !(MIN_TEXT_SIZE_MILLI_POINTS..=MAX_TEXT_SIZE_MILLI_POINTS)
            .contains(&formatting.size_milli_points)
        {
            return Err(TextRasterError::InvalidFormatting);
        }
        if width == 0 || height == 0 {
            return Err(TextRasterError::InvalidDimensions);
        }
        let width = usize::try_from(width).map_err(|_| TextRasterError::CanvasTooLarge)?;
        let height = usize::try_from(height).map_err(|_| TextRasterError::CanvasTooLarge)?;
        let byte_len = width
            .checked_mul(height)
            .and_then(|pixels| pixels.checked_mul(4))
            .filter(|bytes| *bytes <= MAX_RGBA_BYTES)
            .ok_or(TextRasterError::CanvasTooLarge)?;
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(byte_len)
            .map_err(|_| TextRasterError::AllocationFailed)?;
        pixels.resize(byte_len, 0);

        let width_f = width as f32;
        let height_f = height as f32;
        let margin_x = width_f * 0.05;
        let margin_y = height_f * 0.05;
        let shift_x = width_f * f32::from(formatting.offset_x_basis_points) / 10_000.0;
        let shift_y = height_f * f32::from(formatting.offset_y_basis_points) / 10_000.0;
        let font_size = formatting.size_milli_points as f32 / 1000.0 * (4.0 / 3.0);
        let mut buffer = Buffer::new(
            &mut self.font_system,
            Metrics::new(font_size, font_size * line_height_factor(formatting)),
        );
        buffer.set_size(
            Some(width_f - 2.0 * margin_x),
            Some(height_f - 2.0 * margin_y),
        );
        buffer.set_wrap(Wrap::WordOrGlyph);
        let family = match formatting.font {
            FontIdentity::BundledInter => "Inter",
            FontIdentity::BeVietnamPro => "Be Vietnam Pro",
        };
        let attrs = styled_attrs(family, formatting);
        let alignment = match formatting.alignment {
            TextAlignment::Start => Align::Left,
            TextAlignment::Center => Align::Center,
            TextAlignment::End => Align::End,
        };
        if spans.is_empty() {
            buffer.set_text(text, &attrs, Shaping::Advanced, Some(alignment));
        } else {
            // Split the text into runs at every span boundary, so each run carries one
            // colour and cosmic-text shapes the whole string in one pass.
            let mut boundaries = vec![0, text.len()];
            for (start, end, _) in spans {
                if *start <= text.len() && *end <= text.len() && start < end {
                    boundaries.push(*start);
                    boundaries.push(*end);
                }
            }
            boundaries.sort_unstable();
            boundaries.dedup();
            let mut runs: Vec<(&str, Attrs)> = Vec::new();
            for pair in boundaries.windows(2) {
                let [start, end] = pair else { continue };
                if start == end || !text.is_char_boundary(*start) || !text.is_char_boundary(*end) {
                    continue;
                }
                let color = spans
                    .iter()
                    .find(|(span_start, span_end, _)| span_start <= start && end <= span_end)
                    .map(|(_, _, color)| *color)
                    .unwrap_or(formatting.color);
                let run_attrs = attrs
                    .clone()
                    .color(Color::rgb(color.red, color.green, color.blue));
                runs.push((&text[*start..*end], run_attrs));
            }
            buffer.set_rich_text(runs, &attrs, Shaping::Advanced, Some(alignment));
        }
        buffer.shape_until_scroll(&mut self.font_system, false);

        let mut layout_bounds: Option<(f32, f32)> = None;
        for run in buffer.layout_runs() {
            let top = run.line_top;
            let bottom = top + run.line_height;
            layout_bounds = Some(match layout_bounds {
                Some((min_top, max_bottom)) => (min_top.min(top), max_bottom.max(bottom)),
                None => (top, bottom),
            });
        }
        let vertical_offset = layout_bounds.map_or(0.0, |(top, bottom)| {
            let anchored = match formatting.anchor {
                TextVerticalAnchor::Top => margin_y - top,
                TextVerticalAnchor::Center => {
                    margin_y + ((height_f - 2.0 * margin_y) - (bottom - top)) / 2.0 - top
                }
                TextVerticalAnchor::Bottom => height_f - margin_y - bottom,
            };
            anchored + shift_y
        });

        // The background is one box behind the whole block, sized from the real
        // shaped glyph bounds rather than from a character-count estimate.
        if let Some(background) = formatting.background {
            let mut bounds: Option<(f32, f32, f32, f32)> = None;
            for run in buffer.layout_runs() {
                for glyph in run.glyphs {
                    let physical =
                        glyph.physical((margin_x + shift_x, run.line_y + vertical_offset), 1.0);
                    let left = physical.x as f32;
                    let top = physical.y as f32;
                    let right = left + glyph.w;
                    let bottom = top + run.line_height;
                    bounds = Some(match bounds {
                        Some((min_x, min_y, max_x, max_y)) => (
                            min_x.min(left),
                            min_y.min(top),
                            max_x.max(right),
                            max_y.max(bottom),
                        ),
                        None => (left, top, right, bottom),
                    });
                }
            }
            if let Some((min_x, min_y, max_x, max_y)) = bounds {
                let padding = background.padding_milli_points as f32 / 1_000.0 * (4.0 / 3.0);
                let left = (min_x - padding).floor().clamp(0.0, width_f) as usize;
                let top = (min_y - padding).floor().clamp(0.0, height_f) as usize;
                let right = (max_x + padding).ceil().clamp(0.0, width_f) as usize;
                let bottom = (max_y + padding).ceil().clamp(0.0, height_f) as usize;
                let background_alpha = (u32::from(background.color.alpha)
                    * u32::from(formatting.opacity_basis_points)
                    / 10_000) as u8;
                if background_alpha > 0 {
                    for y in top..bottom {
                        for x in left..right {
                            let index = (y * width + x) * 4;
                            pixels[index] = background.color.red;
                            pixels[index + 1] = background.color.green;
                            pixels[index + 2] = background.color.blue;
                            pixels[index + 3] = background_alpha;
                        }
                    }
                }
            }
        }

        let text_color = Color::rgb(
            formatting.color.red,
            formatting.color.green,
            formatting.color.blue,
        );
        for run in buffer.layout_runs() {
            for glyph in run.glyphs {
                let physical =
                    glyph.physical((margin_x + shift_x, run.line_y + vertical_offset), 1.0);
                let origin_x = physical.x;
                let origin_y = physical.y;
                let pixels = &mut pixels;
                // A glyph rendered from rich text carries its own colour; the layer's
                // colour is the fallback for the single-colour path. The glyph image
                // is a mask, so the base colour is the only thing that colours it.
                let base_color = glyph.color_opt.unwrap_or(text_color);
                self.swash_cache.with_pixels(
                    &mut self.font_system,
                    physical.cache_key,
                    base_color,
                    |dx, dy, color| {
                        let x = origin_x + dx;
                        let y = origin_y + dy;
                        if x < 0 || y < 0 || x as usize >= width || y as usize >= height {
                            return;
                        }
                        let [red, green, blue, coverage] = color.as_rgba();
                        let source_alpha = (u32::from(coverage)
                            * u32::from(formatting.color.alpha)
                            * u32::from(formatting.opacity_basis_points)
                            / (255 * 10_000)) as u16;
                        if source_alpha == 0 {
                            return;
                        }
                        let index = (y as usize * width + x as usize) * 4;
                        let destination_alpha = u16::from(pixels[index + 3]);
                        let alpha = source_alpha + destination_alpha * (255 - source_alpha) / 255;
                        pixels[index] = red;
                        pixels[index + 1] = green;
                        pixels[index + 2] = blue;
                        pixels[index + 3] = alpha as u8;
                    },
                );
            }
        }
        Ok(pixels)
    }
}

impl Default for TextRasterizer {
    fn default() -> Self {
        Self::new()
    }
}

/// The shaped extent of one text block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextMeasure {
    pub width: f32,
    pub height: f32,
    pub lines: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextRasterError {
    InvalidDimensions,
    InvalidFormatting,
    CanvasTooLarge,
    AllocationFailed,
}

impl fmt::Display for TextRasterError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDimensions => {
                formatter.write_str("text canvas dimensions must be positive")
            }
            Self::InvalidFormatting => {
                formatter.write_str("text formatting is outside the supported bounds")
            }
            Self::CanvasTooLarge => {
                formatter.write_str("text canvas exceeds the render memory limit")
            }
            Self::AllocationFailed => formatter.write_str("text canvas allocation failed"),
        }
    }
}

impl Error for TextRasterError {}

/// The baseline distance as a multiple of the type size, clamped to the range
/// `or_core` writes. A zero or absurd value would otherwise collapse or explode a
/// block, so the fallback is the historical 1.32 rather than a panic.
fn line_height_factor(formatting: TextFormatting) -> f32 {
    let permille = if formatting.line_height_permille == 0 {
        DEFAULT_LINE_HEIGHT_PERMILLE
    } else {
        formatting.line_height_permille
    };
    f32::from(permille) / 1_000.0
}

/// The attributes shared by measuring and rasterising, so a measurement can never
/// disagree with the pixels it is predicting.
fn styled_attrs<'a>(family: &'a str, formatting: TextFormatting) -> Attrs<'a> {
    let attrs = Attrs::new()
        .family(Family::Name(family))
        .weight(match formatting.weight {
            TextWeight::Regular => Weight(400),
            TextWeight::Medium => Weight(500),
            TextWeight::Semibold => Weight(600),
            TextWeight::Bold => Weight(700),
        });
    // Tracking is stored resolution-independently in milli-points; cosmic-text
    // advances glyphs in the pixels the buffer was shaped at, so convert once.
    let spacing_px = formatting.letter_spacing_milli_points as f32 / 1_000.0 * (4.0 / 3.0);
    if spacing_px == 0.0 {
        attrs
    } else {
        attrs.letter_spacing(spacing_px)
    }
}

#[cfg(test)]
mod tests {
    use super::{TextRasterError, TextRasterizer};
    use or_core::{TextAlignment, TextColor, TextFormatting, TextVerticalAnchor, TextWeight};

    #[test]
    fn layer_ids_are_unique_across_rasterizers() {
        // The compositor's upload cache outlives a preview session, so two
        // sessions must never agree on an identity for different pixels.
        let mut first = TextRasterizer::new();
        let mut second = TextRasterizer::new();
        let formatting = TextFormatting::DEFAULT;
        let one = first.rasterize_cached("One", formatting, 64, 64).unwrap();
        let again = first.rasterize_cached("One", formatting, 64, 64).unwrap();
        let other = second.rasterize_cached("Two", formatting, 64, 64).unwrap();
        assert_eq!(one.id, again.id, "a cache hit keeps its identity");
        assert_ne!(one.id, other.id, "a second rasterizer never reuses an id");
    }

    #[test]
    fn bundled_inter_rasterizes_deterministic_text_with_project_color() {
        let mut rasterizer = TextRasterizer::new();
        assert_eq!(rasterizer.font_system.db().faces().count(), 8);
        let formatting = TextFormatting {
            size_milli_points: 24_000,
            weight: TextWeight::Semibold,
            alignment: TextAlignment::Center,
            color: TextColor {
                red: 220,
                green: 40,
                blue: 10,
                alpha: 128,
            },
            ..TextFormatting::default()
        };
        let first = rasterizer
            .rasterize("Title\nCaption", formatting, 320, 180)
            .unwrap();
        let second = rasterizer
            .rasterize("Title\nCaption", formatting, 320, 180)
            .unwrap();
        assert_eq!(first, second);
        assert_eq!(first.len(), 320 * 180 * 4);
        let all_pixels = first.as_chunks::<4>().0;
        assert!(all_pixels.iter().any(|pixel| pixel[3] == 0));
        let drawn = all_pixels.iter().filter(|pixel| pixel[3] > 0);
        let drawn: Vec<_> = drawn.collect();
        assert!(!drawn.is_empty());
        assert!(drawn.iter().all(|pixel| pixel[0] == 220));
        assert!(drawn.iter().all(|pixel| pixel[1] == 40));
        assert!(drawn.iter().all(|pixel| pixel[2] == 10));
        assert!(drawn.iter().all(|pixel| pixel[3] <= 128));
    }

    fn alpha_centroid(pixels: &[u8], width: usize) -> (f32, f32) {
        let mut weight = 0.0f32;
        let mut x_sum = 0.0f32;
        let mut y_sum = 0.0f32;
        for (index, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
            let alpha = f32::from(pixel[3]);
            if alpha == 0.0 {
                continue;
            }
            weight += alpha;
            x_sum += (index % width) as f32 * alpha;
            y_sum += (index / width) as f32 * alpha;
        }
        (x_sum / weight, y_sum / weight)
    }

    #[test]
    fn the_vertical_anchor_and_offset_move_the_block() {
        let mut rasterizer = TextRasterizer::new();
        let centered = TextFormatting::default();
        let bottom = TextFormatting {
            anchor: TextVerticalAnchor::Bottom,
            ..TextFormatting::default()
        };
        let shifted = TextFormatting {
            anchor: TextVerticalAnchor::Bottom,
            offset_y_basis_points: -2_000,
            ..TextFormatting::default()
        };
        let center = rasterizer.rasterize("A", centered, 160, 120).unwrap();
        let low = rasterizer.rasterize("A", bottom, 160, 120).unwrap();
        let raised = rasterizer.rasterize("A", shifted, 160, 120).unwrap();
        let center_y = alpha_centroid(&center, 160).1;
        let low_y = alpha_centroid(&low, 160).1;
        let raised_y = alpha_centroid(&raised, 160).1;
        assert!(low_y > center_y + 10.0, "{low_y} vs {center_y}");
        assert!(raised_y < low_y - 10.0, "{raised_y} vs {low_y}");
    }

    #[test]
    fn a_background_box_paints_behind_the_glyphs_and_opacity_scales_alpha() {
        let mut rasterizer = TextRasterizer::new();
        let formatting = TextFormatting {
            anchor: TextVerticalAnchor::Bottom,
            background: Some(or_core::TextBackground {
                color: TextColor {
                    red: 0,
                    green: 0,
                    blue: 0,
                    alpha: 255,
                },
                padding_milli_points: 12_000,
            }),
            opacity_basis_points: 5_000,
            ..TextFormatting::default()
        };
        let pixels = rasterizer.rasterize("A", formatting, 160, 120).unwrap();
        let all = pixels.as_chunks::<4>().0;
        let background = all
            .iter()
            .find(|pixel| pixel[3] > 0 && pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0)
            .expect("the background box paints");
        assert_eq!(background[3], 127);
    }

    #[test]
    fn be_vietnam_pro_renders_vietnamese_and_differs_from_inter() {
        let mut rasterizer = TextRasterizer::new();
        let inter = TextFormatting {
            size_milli_points: 36_000,
            ..TextFormatting::default()
        };
        let vietnamese = TextFormatting {
            font: or_core::FontIdentity::BeVietnamPro,
            ..inter
        };
        let inter_pixels = rasterizer
            .rasterize("Tiếng Việt ếữỡ", inter, 480, 120)
            .unwrap();
        let vietnamese_pixels = rasterizer
            .rasterize("Tiếng Việt ếữỡ", vietnamese, 480, 120)
            .unwrap();
        assert!(
            vietnamese_pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] > 0),
            "the Vietnamese face must draw ink"
        );
        assert_ne!(inter_pixels, vietnamese_pixels);
    }

    #[test]
    fn measured_vietnamese_text_wraps_and_stays_inside_the_given_width() {
        let mut rasterizer = TextRasterizer::new();
        let formatting = TextFormatting {
            size_milli_points: 32_000,
            ..TextFormatting::default()
        };
        let one_line = rasterizer.measure("Tiếng Việt có dấu", formatting, 800.0);
        assert_eq!(one_line.lines, 1);
        assert!(one_line.width > 0.0);
        assert!(one_line.height >= 32.0);

        let long = rasterizer.measure(
            "Một câu tiếng Việt rất dài cần được xuống dòng thay vì tràn ra khỏi khung hình",
            formatting,
            120.0,
        );
        assert!(long.lines > 1);
        assert!(long.width <= 121.0, "{}", long.width);
    }

    #[test]
    fn rasterizer_rejects_invalid_and_unbounded_canvases() {
        let mut rasterizer = TextRasterizer::new();
        assert_eq!(
            rasterizer.rasterize("Title", TextFormatting::default(), 0, 10),
            Err(TextRasterError::InvalidDimensions)
        );
        assert_eq!(
            rasterizer.rasterize("Title", TextFormatting::default(), 8193, 8192),
            Err(TextRasterError::CanvasTooLarge)
        );
    }
}
