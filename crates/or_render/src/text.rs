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
const TEXT_CACHE_CAPACITY: usize = 16;
/// Byte bound for cached text canvases, so increasing the entry count cannot
/// keep an unbounded number of 1080p layers alive.
const TEXT_CACHE_BUDGET_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, PartialEq, Eq)]
struct TextCacheKey {
    text: String,
    spans: Vec<(usize, usize, TextColor)>,
    formatting: TextFormatting,
    width: u32,
    height: u32,
    /// How much larger this canvas is than the composition it belongs to, in
    /// milli units. Part of the key because the same title drawn into a preview
    /// canvas and into a full-size export canvas is a different picture.
    scale_milli: u32,
}

impl TextCacheKey {
    /// Whether this cached key describes the requested layer, without building
    /// a key of its own. A frame that reuses a cached title asks this question
    /// once per text layer per frame; allocating a fresh `String` and `Vec` to
    /// ask it was measurable waste on the 16.7 ms preview budget, so the
    /// ownership lives on the entry and only an insert pays for it.
    fn matches(
        &self,
        text: &str,
        spans: &[(usize, usize, TextColor)],
        formatting: TextFormatting,
        width: u32,
        height: u32,
        scale_milli: u32,
    ) -> bool {
        self.text == text
            && self.spans == spans
            && self.formatting == formatting
            && self.width == width
            && self.height == height
            && self.scale_milli == scale_milli
    }
}

/// How much bigger the canvas being rendered is than the composition it belongs
/// to, in milli units.
///
/// Every authored size in a project — a type size in points, a blur radius in
/// pixels — is written against the composition, because that is the only frame of
/// reference the document has. A canvas smaller than the composition therefore has
/// to draw them smaller, or the same project looks different at every render size.
///
/// Both quantities were wrong in exactly this way and both were measured on this
/// tree. Type: a 4K project previewed at 1920 drew every title at twice its
/// exported size, and a 1080p canvas delivered at a 720 short side inflated it by
/// 1.5x. Blur: `radius_milli` was taken as raw pixels, so a 4 px edge became a
/// ramp 8 px long at 320 wide (2.5 % of the frame) and 8 px long at 160 wide
/// (5.0 %), doubling how soft the picture looked as the canvas halved. The UI
/// overlay already scaled type by `display.width / canvasWidth`, so the renderer
/// was the side that disagreed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RenderScale(u32);

impl RenderScale {
    /// Draw at the composition's own resolution: one point is `4/3` pixels.
    pub const UNITY: Self = Self(1_000);

    /// The scale implied by rendering a `composition_width`-wide composition into
    /// a `render_width`-wide canvas.
    ///
    /// A zero composition width cannot describe a scale and falls back to unity so
    /// a malformed project renders rather than failing; the caller validates the
    /// canvas it passes.
    pub fn for_widths(render_width: u32, composition_width: u32) -> Self {
        if composition_width == 0 {
            return Self::UNITY;
        }
        let milli = u64::from(render_width) * 1_000 / u64::from(composition_width);
        Self(u32::try_from(milli.max(1)).unwrap_or(u32::MAX))
    }

    const fn factor(self) -> f32 {
        self.0 as f32 / 1_000.0
    }

    /// The scale in thousandths, so a caller can assert on it without the float.
    pub const fn factor_permille(self) -> u32 {
        self.0
    }

    /// Convert an authored milli-valued quantity — a blur radius, a stroke width —
    /// from composition pixels into the canvas being rendered.
    ///
    /// Integer maths on purpose: the result feeds a pixel count, and a float here
    /// would make a blur one pixel wider on one host than another for no reason.
    /// At [`RenderScale::UNITY`] this returns its argument unchanged, which is why
    /// switching the callers to this method cannot move an export.
    pub const fn scale_milli(self, value_milli: u32) -> u32 {
        let scaled = value_milli as u64 * self.0 as u64 / 1_000;
        if scaled > u32::MAX as u64 {
            u32::MAX
        } else {
            scaled as u32
        }
    }
}

impl Default for RenderScale {
    fn default() -> Self {
        Self::UNITY
    }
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

    #[cfg(test)]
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
        self.rasterize_cached_scaled(text, formatting, width, height, RenderScale::UNITY)
    }

    /// [`Self::rasterize_cached`] at a stated layer scale.
    ///
    /// The composition renderer passes the ratio between the canvas it is
    /// drawing into and the project canvas, so a point of type covers the same
    /// share of the picture in a downscaled preview and in a full-size export.
    pub fn rasterize_cached_scaled(
        &mut self,
        text: &str,
        formatting: TextFormatting,
        width: u32,
        height: u32,
        scale: RenderScale,
    ) -> Result<RasterizedText, TextRasterError> {
        self.rasterize_spans_cached(text, &[], formatting, width, height, scale)
    }

    /// The multi-colour form of [`Self::rasterize_cached`].
    pub fn rasterize_spans_cached(
        &mut self,
        text: &str,
        spans: &[(usize, usize, TextColor)],
        formatting: TextFormatting,
        width: u32,
        height: u32,
        scale: RenderScale,
    ) -> Result<RasterizedText, TextRasterError> {
        self.stats.lookups = self.stats.lookups.saturating_add(1);
        let cached = self.cache.iter().position(|entry| {
            entry
                .key
                .matches(text, spans, formatting, width, height, scale.0)
        });
        if let Some(index) = cached {
            let entry = self.cache.remove(index);
            let pixels = Arc::clone(&entry.pixels);
            let id = entry.id;
            let bounds = entry.bounds;
            self.cache.push(entry);
            return Ok(RasterizedText { pixels, id, bounds });
        }
        let key = TextCacheKey {
            text: text.to_owned(),
            spans: spans.to_vec(),
            formatting,
            width,
            height,
            scale_milli: scale.0,
        };
        self.stats.rasterized = self.stats.rasterized.saturating_add(1);
        let (drawn, bounds) =
            self.rasterize_spans_inner(text, spans, formatting, width, height, scale)?;
        let pixels: Arc<[u8]> = drawn.into();
        let id = next_layer_id();
        self.cache.push(CachedTextLayer {
            key,
            pixels: Arc::clone(&pixels),
            id,
            bounds,
        });
        let mut bytes: usize = self.cache.iter().map(|entry| entry.pixels.len()).sum();
        let mut removed = 0usize;
        while removed < self.cache.len()
            && (self.cache.len() - removed > TEXT_CACHE_CAPACITY
                || (bytes > TEXT_CACHE_BUDGET_BYTES && self.cache.len() - removed > 1))
        {
            bytes = bytes.saturating_sub(self.cache[removed].pixels.len());
            removed += 1;
        }
        if removed > 0 {
            self.cache.drain(0..removed);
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
    /// letting long Vietnamese sentences run off the frame. MotionScene measures
    /// and draws at the scene's own resolution, so it measures at unity; a caller
    /// that draws at a layer scale must measure at the same scale, which is what
    /// [`Self::measure_scaled`] is for.
    pub fn measure(
        &mut self,
        text: &str,
        formatting: TextFormatting,
        max_width: f32,
    ) -> TextMeasure {
        self.measure_scaled(text, formatting, max_width, RenderScale::UNITY)
    }

    /// [`Self::measure`] at a stated layer scale.
    pub fn measure_scaled(
        &mut self,
        text: &str,
        formatting: TextFormatting,
        max_width: f32,
        scale: RenderScale,
    ) -> TextMeasure {
        let points_to_pixels = (4.0 / 3.0) * scale.factor();
        let font_size = formatting.size_milli_points as f32 / 1_000.0 * points_to_pixels;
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
        let attrs = styled_attrs(family, formatting, points_to_pixels);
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
        self.rasterize_spans_scaled(text, spans, formatting, width, height, RenderScale::UNITY)
    }

    /// [`Self::rasterize_spans`] at a stated layer scale.
    pub fn rasterize_spans_scaled(
        &mut self,
        text: &str,
        spans: &[(usize, usize, TextColor)],
        formatting: TextFormatting,
        width: u32,
        height: u32,
        scale: RenderScale,
    ) -> Result<Vec<u8>, TextRasterError> {
        self.rasterize_spans_uncached(text, spans, formatting, width, height, scale)
    }

    fn rasterize_spans_uncached(
        &mut self,
        text: &str,
        spans: &[(usize, usize, TextColor)],
        formatting: TextFormatting,
        width: u32,
        height: u32,
        scale: RenderScale,
    ) -> Result<Vec<u8>, TextRasterError> {
        self.rasterize_spans_inner(text, spans, formatting, width, height, scale)
            .map(|(pixels, _)| pixels)
    }

    fn rasterize_spans_inner(
        &mut self,
        text: &str,
        spans: &[(usize, usize, TextColor)],
        formatting: TextFormatting,
        width: u32,
        height: u32,
        scale: RenderScale,
    ) -> Result<(Vec<u8>, TextInkBounds), TextRasterError> {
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
        // A point is `4/3` pixels only at the composition's own resolution. The
        // scale carries how much larger this canvas is than the composition, so a
        // point covers the same fraction of the picture in a downscaled preview and
        // in a full-size export.
        let points_to_pixels = (4.0 / 3.0) * scale.factor();
        let font_size = formatting.size_milli_points as f32 / 1000.0 * points_to_pixels;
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
        let attrs = styled_attrs(family, formatting, points_to_pixels);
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

        // Track ink bounds as pixels are written instead of rescanning the full
        // canvas afterwards; the answer matches TextInkBounds::of_rgba exactly.
        let width_px = width;
        let height_px = height;
        let mut ink_left = width_px;
        let mut ink_top = height_px;
        let mut ink_right = 0usize;
        let mut ink_bottom = 0usize;
        let mut mark_ink = |x: usize, y: usize| {
            ink_left = ink_left.min(x);
            ink_top = ink_top.min(y);
            ink_right = ink_right.max(x + 1);
            ink_bottom = ink_bottom.max(y + 1);
        };
        // The background is one box behind the whole block, sized from the real
        // shaped glyph bounds rather than from a character-count estimate.
        if let Some(background) = formatting.background {
            let mut bounds: Option<(f32, f32, f32, f32)> = None;
            for run in buffer.layout_runs() {
                // The glyph origin is its baseline, not the top of its ink, so a
                // box built from origin.y starts under the letters. Use the shaped
                // line box for the vertical extent and the glyph origins for x.
                let top = run.line_top + vertical_offset;
                let bottom = top + run.line_height;
                for glyph in run.glyphs {
                    let physical =
                        glyph.physical((margin_x + shift_x, run.line_y + vertical_offset), 1.0);
                    let left = physical.x as f32;
                    let right = left + glyph.w;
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
                let padding = background.padding_milli_points as f32 / 1_000.0 * points_to_pixels;
                let left = (min_x - padding).floor().clamp(0.0, width_f) as usize;
                let top = (min_y - padding).floor().clamp(0.0, height_f) as usize;
                let right = (max_x + padding).ceil().clamp(0.0, width_f) as usize;
                let bottom = (max_y + padding).ceil().clamp(0.0, height_f) as usize;
                let background_alpha = (u32::from(background.color.alpha)
                    * u32::from(formatting.opacity_basis_points)
                    / 10_000) as u8;
                if background_alpha > 0 && top < bottom && left < right {
                    for y in top..bottom {
                        for x in left..right {
                            let index = (y * width + x) * 4;
                            pixels[index] = background.color.red;
                            pixels[index + 1] = background.color.green;
                            pixels[index + 2] = background.color.blue;
                            pixels[index + 3] = background_alpha;
                        }
                    }
                    mark_ink(left, top);
                    mark_ink(right - 1, bottom - 1);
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
                        mark_ink(x as usize, y as usize);
                    },
                );
            }
        }
        let bounds = if ink_left >= ink_right || ink_top >= ink_bottom {
            TextInkBounds::EMPTY
        } else {
            TextInkBounds {
                x: ink_left as u32,
                y: ink_top as u32,
                width: (ink_right - ink_left) as u32,
                height: (ink_bottom - ink_top) as u32,
            }
        };
        Ok((pixels, bounds))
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
///
/// `points_to_pixels` is the conversion for the canvas being drawn into, which is
/// `4/3` at the composition's own resolution and larger or smaller for a scaled
/// render. Passing it in keeps tracking consistent with the type size the same
/// buffer was shaped at.
fn styled_attrs<'a>(
    family: &'a str,
    formatting: TextFormatting,
    points_to_pixels: f32,
) -> Attrs<'a> {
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
    let spacing_px = formatting.letter_spacing_milli_points as f32 / 1_000.0 * points_to_pixels;
    if spacing_px == 0.0 {
        attrs
    } else {
        attrs.letter_spacing(spacing_px)
    }
}

#[cfg(test)]
mod tests {
    use super::{RenderScale, TextRasterError, TextRasterizer};
    use or_core::{TextAlignment, TextColor, TextFormatting, TextVerticalAnchor, TextWeight};

    #[test]
    fn incremental_ink_bounds_match_the_full_canvas_scan() {
        use super::TextInkBounds;
        let mut rasterizer = TextRasterizer::new();
        let formatting = or_core::TextFormatting {
            size_milli_points: 26_000,
            color: or_core::TextColor {
                red: 10,
                green: 20,
                blue: 30,
                alpha: 200,
            },
            ..or_core::TextFormatting::DEFAULT
        };
        let spans = [(0usize, 5usize, or_core::TextColor::WHITE)];
        let layer = rasterizer
            .rasterize_spans_cached(
                "Title",
                &spans,
                formatting,
                320,
                180,
                super::RenderScale::UNITY,
            )
            .unwrap();
        assert_eq!(
            layer.bounds,
            TextInkBounds::of_rgba(&layer.pixels, 320, 180),
            "bounds tracked while drawing must match a full-canvas scan"
        );
    }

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
    fn a_cached_title_is_never_drawn_twice_and_a_miss_still_draws() {
        // A title is usually identical for many consecutive frames, so a hit
        // must reach the cached pixels without shaping or drawing anything.
        // Measured 2026-11-14: the hit path used to build a whole `TextCacheKey`
        // (a `String` and a `Vec` per layer per frame) just to compare against
        // the entries; it now compares against the stored key in place, which
        // is why the key is only built on a miss.
        let mut rasterizer = TextRasterizer::new();
        let formatting = TextFormatting::DEFAULT;
        let spans = [(0usize, 5usize, TextColor::WHITE)];
        let first = rasterizer
            .rasterize_spans_cached("Title", &spans, formatting, 320, 180, RenderScale::UNITY)
            .unwrap();
        let rasterized_before = rasterizer.stats().rasterized;
        let lookups_before = rasterizer.stats().lookups;
        for _ in 0..8 {
            let again = rasterizer
                .rasterize_spans_cached("Title", &spans, formatting, 320, 180, RenderScale::UNITY)
                .unwrap();
            assert_eq!(again.id, first.id, "a hit reuses the drawn title");
        }
        assert_eq!(
            rasterizer.stats().rasterized,
            rasterized_before,
            "eight hits must not draw the title again"
        );
        assert_eq!(
            rasterizer.stats().lookups,
            lookups_before + 8,
            "every call is still one lookup"
        );
        let miss = rasterizer
            .rasterize_spans_cached(
                "Different title",
                &spans,
                formatting,
                320,
                180,
                RenderScale::UNITY,
            )
            .unwrap();
        assert_ne!(miss.id, first.id, "a different title is its own picture");
        assert_eq!(
            rasterizer.stats().rasterized,
            rasterized_before + 1,
            "a miss draws exactly once"
        );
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
            size_milli_points: 24_000,
            weight: TextWeight::Semibold,
            alignment: TextAlignment::Center,
            color: TextColor {
                red: 255,
                green: 255,
                blue: 255,
                alpha: 255,
            },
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
    fn a_background_box_encloses_the_glyphs_vertically() {
        let mut rasterizer = TextRasterizer::new();
        let formatting = TextFormatting {
            size_milli_points: 24_000,
            weight: TextWeight::Semibold,
            alignment: TextAlignment::Center,
            color: TextColor {
                red: 255,
                green: 255,
                blue: 255,
                alpha: 255,
            },
            anchor: TextVerticalAnchor::Center,
            background: Some(or_core::TextBackground {
                color: TextColor {
                    red: 0,
                    green: 0,
                    blue: 0,
                    alpha: 255,
                },
                padding_milli_points: 0,
            }),
            ..TextFormatting::default()
        };
        let pixels = rasterizer.rasterize("H", formatting, 160, 120).unwrap();
        let all = pixels.as_chunks::<4>().0;
        let bounds = |predicate: &dyn Fn(&[u8]) -> bool| {
            let mut range: Option<(usize, usize)> = None;
            for (index, pixel) in all.iter().enumerate() {
                if !predicate(pixel) {
                    continue;
                }
                let y = index / 160;
                range = Some(match range {
                    Some((low, high)) => (low.min(y), high.max(y)),
                    None => (y, y),
                });
            }
            range.expect("the predicate matches")
        };
        let background = bounds(&|p| p[3] > 0 && p[0] == 0 && p[1] == 0 && p[2] == 0);
        let glyph = bounds(&|p| p[3] > 0 && p[0] > 200 && p[1] > 200 && p[2] > 200);
        assert!(
            background.0 <= glyph.0 && background.1 >= glyph.1,
            "background {background:?} must enclose glyph {glyph:?}"
        );
        assert!(background.0 < glyph.0 && background.1 > glyph.1);
    }

    /// A title must occupy the same share of the frame at every render size.
    ///
    /// Type size is stored in points, and a point has to mean the same fraction of
    /// the picture however many pixels that picture is drawn at. The rasteriser
    /// used to treat the render canvas AS the composition, so a 4K project
    /// previewed at 1920 drew every title twice its exported size (measured
    /// 0.04352 against 0.02176 of frame height, ratio 2.000) and any export at a
    /// reduced short side did the same. This pins the invariant the fix provides:
    /// the same title scaled into two canvases covers the same fraction of each.
    #[test]
    fn a_title_covers_the_same_share_of_the_frame_at_two_render_sizes() {
        let formatting = TextFormatting {
            size_milli_points: 36_000,
            alignment: TextAlignment::Center,
            color: TextColor {
                red: 255,
                green: 255,
                blue: 255,
                alpha: 255,
            },
            ..TextFormatting::default()
        };
        // The full-size composition, drawn at unity.
        let full_width = 1920_u32;
        let full = TextRasterizer::new()
            .rasterize_cached_scaled(
                "Preview = export",
                formatting,
                full_width,
                1080,
                RenderScale::UNITY,
            )
            .unwrap();
        // The same composition drawn into a canvas at half the width, which is
        // what a downscaled preview of a 4K project does.
        let small_width = 960_u32;
        let small = TextRasterizer::new()
            .rasterize_cached_scaled(
                "Preview = export",
                formatting,
                small_width,
                540,
                RenderScale::for_widths(small_width, full_width),
            )
            .unwrap();

        let full_share = f64::from(full.bounds.height) / 1080.0;
        let small_share = f64::from(small.bounds.height) / 540.0;
        assert!(
            (full_share - small_share).abs() < 0.005,
            "a title changed size with the canvas: {:.4} of the frame at {full_width} against \
             {:.4} at {small_width}",
            full_share,
            small_share
        );
        // The scaled render really did shrink in absolute pixels, so the equality
        // above is not two identical rasters compared by accident.
        assert!(
            small.bounds.height < full.bounds.height,
            "the scaled render did not shrink: {} against {}",
            small.bounds.height,
            full.bounds.height
        );
    }

    /// Unity is still the default, so an unscaled caller keeps its old pixels.
    ///
    /// MotionScene measures and draws at its own canvas resolution, and every
    /// pre-existing caller of this rasteriser relied on one point being `4/3`
    /// pixels. Making the scale opt-in is what keeps that behaviour intact.
    #[test]
    fn the_default_scale_draws_one_point_as_four_thirds_of_a_pixel() {
        assert_eq!(RenderScale::default(), RenderScale::UNITY);
        assert_eq!(RenderScale::for_widths(1920, 1920), RenderScale::UNITY);
        assert_eq!(
            RenderScale::for_widths(960, 1920),
            RenderScale::for_widths(1920, 3840)
        );
        let formatting = TextFormatting {
            size_milli_points: 36_000,
            ..TextFormatting::default()
        };
        let mut rasterizer = TextRasterizer::new();
        let implicit = rasterizer
            .rasterize("Title", formatting, 640, 360)
            .expect("default render");
        let explicit = rasterizer
            .rasterize_spans_scaled("Title", &[], formatting, 640, 360, RenderScale::UNITY)
            .expect("unity render");
        assert_eq!(implicit, explicit);
    }

    /// A zero-width composition cannot describe a scale and must not panic.
    #[test]
    fn a_malformed_composition_width_falls_back_to_unity_instead_of_dividing_by_zero() {
        assert_eq!(RenderScale::for_widths(1920, 0), RenderScale::UNITY);
        assert!(RenderScale::for_widths(0, 1920).factor() > 0.0);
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

/// One character a scene asked to draw that the bundled faces cannot render.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingGlyph {
    /// The character, as the scene wrote it.
    pub character: char,
    /// `U+XXXX` for the character, so a log line names the code point even when
    /// the terminal cannot display it.
    pub code_point: String,
}

impl MissingGlyph {
    fn new(character: char) -> Self {
        Self {
            character,
            code_point: format!("U+{:04X}", character as u32),
        }
    }
}

impl fmt::Display for MissingGlyph {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "'{}' ({}) has no glyph in the bundled faces, so it draws nothing",
            self.character, self.code_point
        )
    }
}

impl TextRasterizer {
    /// Reports every character of [text] the bundled faces cannot draw, in order
    /// and without duplicates.
    ///
    /// A missing glyph is silent by construction: shaping substitutes the font's
    /// `.notdef` (glyph 0), which draws no ink, so a `\u{22EE}` inside a title
    /// leaves a gap and nothing reports it. The check shapes the same text the
    /// rasterizer would shape and reads the glyph ids the shaper chose, so it
    /// cannot disagree with what rendering draws.
    pub fn uncovered_characters(
        &mut self,
        text: &str,
        formatting: TextFormatting,
    ) -> Vec<MissingGlyph> {
        let mut missing = Vec::new();
        if text.is_empty() {
            return missing;
        }
        let metrics = Metrics::new(
            formatting.size_milli_points as f32 / 1_000.0,
            formatting.size_milli_points as f32 / 1_000.0
                * f32::from(formatting.line_height_permille.max(1))
                / 1_000.0,
        );
        let mut buffer = Buffer::new(&mut self.font_system, metrics);
        let attrs = Attrs::new().weight(match formatting.weight {
            TextWeight::Regular => Weight(400),
            TextWeight::Medium => Weight(500),
            TextWeight::Semibold => Weight(600),
            TextWeight::Bold => Weight(700),
        });
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.font_system, false);
        for run in buffer.layout_runs() {
            for glyph in run.glyphs {
                if glyph.glyph_id != 0 {
                    continue;
                }
                let Some(character) = run.text[glyph.start..glyph.end].chars().next() else {
                    continue;
                };
                if character.is_whitespace() || character.is_control() {
                    continue;
                }
                if missing
                    .iter()
                    .any(|entry: &MissingGlyph| entry.character == character)
                {
                    continue;
                }
                missing.push(MissingGlyph::new(character));
            }
        }
        missing
    }
}

#[cfg(test)]
mod missing_glyph_tests {
    use super::*;

    fn formatting() -> TextFormatting {
        TextFormatting {
            size_milli_points: 48_000,
            ..TextFormatting::default()
        }
    }

    #[test]
    fn a_character_the_bundled_faces_lack_is_reported() {
        let mut rasterizer = TextRasterizer::new();
        // U+22EE VERTICAL ELLIPSIS is not in Inter or Be Vietnam Pro. Rendering it
        // draws nothing at all, so the only way to notice is to ask.
        let missing = rasterizer.uncovered_characters("AB\u{22EE}CD", formatting());
        assert_eq!(missing.len(), 1, "one character has no glyph: {missing:?}");
        assert_eq!(missing[0].character, '\u{22EE}');
        assert_eq!(missing[0].code_point, "U+22EE");
    }

    #[test]
    fn covered_text_and_repeats_report_nothing_and_once() {
        let mut rasterizer = TextRasterizer::new();
        // Vietnamese is the reason Be Vietnam Pro ships at all.
        assert!(
            rasterizer
                .uncovered_characters("MỘT CÁI TÊN · 01", formatting())
                .is_empty(),
            "the bundled faces cover Vietnamese and the interpunct"
        );
        let repeated = rasterizer.uncovered_characters("\u{22EE}\u{22EE}x\u{22EE}", formatting());
        assert_eq!(
            repeated.len(),
            1,
            "the same character is reported once: {repeated:?}"
        );
        assert!(
            rasterizer.uncovered_characters("", formatting()).is_empty(),
            "empty text asks nothing"
        );
        assert!(
            rasterizer
                .uncovered_characters("  \n\t ", formatting())
                .is_empty(),
            "whitespace is not a glyph anyone expects to see"
        );
    }
}
