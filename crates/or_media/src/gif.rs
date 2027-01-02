//! GIF decoding and conversion to ordinary video.
//!
//! The pinned FFmpeg build deliberately has no GIF demuxer or decoder, so a
//! GIF cannot be imported as a native clip. Rather than asking the owner to
//! install a second FFmpeg or an external converter, this module decodes GIF89a
//! in-process (palette, transparency, disposal, frame delays and the NETSCAPE
//! loop extension) and hands ordinary RGBA frames to the existing export
//! writer. The result is an ordinary MP4/WebM/Matroska video the media bin,
//! timeline, preview and export already understand.

use ffmpeg::{
    codec::{self, encoder::video::Encoder as VideoEncoder},
    format, frame,
    software::scaling,
    util::dictionary::Dictionary,
};
use ffmpeg_the_third as ffmpeg;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::encoder::{FfmpegExportProfile, FfmpegExportWriter};
use or_core::ExportQuality;

/// The largest GIF canvas this decoder accepts on either axis.
pub const MAX_GIF_DIMENSION: u32 = 8192;
/// The most frames one GIF may contain.
pub const MAX_GIF_FRAMES: usize = 5000;
/// The most decoded pixels one conversion may hold at once.
pub const MAX_GIF_PIXELS: u64 = 120_000_000;
/// Largest output frame rate for a conversion.
pub const MAX_GIF_FPS: u32 = 120;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GifError(String);

impl GifError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
    pub fn message(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for GifError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for GifError {}

#[derive(Debug, Clone)]
pub struct GifAnimation {
    pub width: u32,
    pub height: u32,
    /// Full-canvas RGBA frames in display order.
    pub frames: Vec<Vec<u8>>,
    /// Per-frame delay in milliseconds, same length as `frames`.
    pub delays_ms: Vec<u32>,
    /// NETSCAPE loop count, when present. Zero means infinite.
    pub loop_count: Option<u32>,
    pub has_transparency: bool,
}

impl GifAnimation {
    pub fn total_duration_ms(&self) -> u64 {
        self.delays_ms.iter().map(|delay| u64::from(*delay)).sum()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GifOutputFormat {
    /// MP4 for opaque video; alpha-capable WebM (or Matroska) for transparency.
    Auto,
    Mp4,
    WebM,
    Matroska,
}

#[derive(Debug, Clone)]
pub struct GifConvertOptions {
    /// Output width. `None` keeps the source width, or derives it from height.
    pub width: Option<u32>,
    /// Output height. `None` keeps the source height, or derives it from width.
    pub height: Option<u32>,
    /// Constant output frame rate. `None` derives it from the GIF delays.
    pub fps: Option<u32>,
    /// Number of plays. `0` honours the GIF loop metadata, treating an infinite
    /// loop as one play because a video file has finite duration.
    pub loops: u32,
    pub format: GifOutputFormat,
    /// Background used to flatten transparency when the destination cannot carry it.
    pub background_rgb: [u8; 3],
    /// Quality preference for lossy H.264/VP9 output.
    pub quality: ExportQuality,
}

impl Default for GifConvertOptions {
    fn default() -> Self {
        Self {
            width: None,
            height: None,
            fps: None,
            loops: 1,
            format: GifOutputFormat::Auto,
            background_rgb: [0, 0, 0],
            quality: ExportQuality::Quality,
        }
    }
}

#[derive(Debug, Clone)]
pub struct GifConversion {
    pub destination: PathBuf,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub frames: u64,
    pub duration_ms: u64,
    pub plays: u32,
    pub has_transparency: bool,
    pub transparency_preserved: bool,
    pub transparent_background: bool,
    pub format: &'static str,
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }
    fn byte(&mut self) -> Result<u8, GifError> {
        let value = *self
            .bytes
            .get(self.at)
            .ok_or_else(|| GifError::new("the GIF ended before its trailer"))?;
        self.at += 1;
        Ok(value)
    }
    fn u16(&mut self) -> Result<u16, GifError> {
        let low = u16::from(self.byte()?);
        let high = u16::from(self.byte()?);
        Ok(low | (high << 8))
    }
    fn take(&mut self, count: usize) -> Result<&'a [u8], GifError> {
        let end = self
            .at
            .checked_add(count)
            .ok_or_else(|| GifError::new("the GIF block size overflowed"))?;
        if end > self.bytes.len() {
            return Err(GifError::new("the GIF ended inside a block"));
        }
        let slice = &self.bytes[self.at..end];
        self.at = end;
        Ok(slice)
    }
    fn sub_blocks(&mut self) -> Result<Vec<u8>, GifError> {
        let mut out = Vec::new();
        loop {
            let size = usize::from(self.byte()?);
            if size == 0 {
                return Ok(out);
            }
            out.extend_from_slice(self.take(size)?);
            if out.len() > 64 * 1024 * 1024 {
                return Err(GifError::new("the GIF data block is too large"));
            }
        }
    }
    fn skip_sub_blocks(&mut self) -> Result<(), GifError> {
        loop {
            let size = usize::from(self.byte()?);
            if size == 0 {
                return Ok(());
            }
            self.take(size)?;
        }
    }
}

#[derive(Clone)]
struct ColorTable {
    colors: Vec<[u8; 4]>,
}

impl ColorTable {
    fn read(reader: &mut Reader<'_>, count: usize) -> Result<Self, GifError> {
        let mut colors = Vec::with_capacity(count);
        for _ in 0..count {
            let rgb = reader.take(3)?;
            colors.push([rgb[0], rgb[1], rgb[2], 255]);
        }
        Ok(Self { colors })
    }
    fn color(&self, index: u8) -> Option<[u8; 4]> {
        self.colors.get(usize::from(index)).copied()
    }
}

#[derive(Clone)]
struct RawFrame {
    left: u32,
    top: u32,
    width: u32,
    height: u32,
    interlaced: bool,
    delay_ms: u32,
    disposal: u8,
    transparent_index: Option<u8>,
    palette: ColorTable,
    pixels: Vec<u8>,
}

fn table_size(packed: u8) -> usize {
    1usize << (usize::from(packed & 0x07) + 1)
}

/// Decodes GIF bytes into full-canvas RGBA frames and their timing metadata.
pub fn decode(bytes: &[u8]) -> Result<GifAnimation, GifError> {
    let mut reader = Reader::new(bytes);
    let header = reader.take(6)?;
    if header != b"GIF87a" && header != b"GIF89a" {
        return Err(GifError::new("this file is not a GIF87a or GIF89a image"));
    }
    let width = u32::from(reader.u16()?);
    let height = u32::from(reader.u16()?);
    if width == 0 || height == 0 || width > MAX_GIF_DIMENSION || height > MAX_GIF_DIMENSION {
        return Err(GifError::new(format!(
            "a GIF canvas of {width}x{height} is outside the supported 1..={MAX_GIF_DIMENSION} range"
        )));
    }
    let packed = reader.byte()?;
    let background_index = reader.byte()?;
    let _aspect = reader.byte()?;
    let global_table = if packed & 0x80 != 0 {
        Some(ColorTable::read(&mut reader, table_size(packed))?)
    } else {
        None
    };

    let mut frames: Vec<RawFrame> = Vec::new();
    let mut loop_count: Option<u32> = None;
    let mut pending_disposal = 0u8;
    let mut pending_delay_ms = 0u32;
    let mut pending_transparent: Option<u8> = None;

    loop {
        let marker = reader.byte()?;
        match marker {
            0x3B => break,
            0x21 => {
                let label = reader.byte()?;
                match label {
                    0xF9 => {
                        let size = reader.byte()?;
                        if size != 4 {
                            return Err(GifError::new(
                                "the GIF graphic control block is malformed",
                            ));
                        }
                        let block = reader.take(4)?;
                        let flags = block[0];
                        pending_disposal = (flags >> 2) & 0x07;
                        pending_delay_ms =
                            u32::from(u16::from(block[1]) | (u16::from(block[2]) << 8)) * 10;
                        pending_transparent = if flags & 0x01 != 0 {
                            Some(block[3])
                        } else {
                            None
                        };
                        // Consume the block terminator.
                        if reader.byte()? != 0 {
                            return Err(GifError::new(
                                "the GIF graphic control block has no terminator",
                            ));
                        }
                    }
                    0xFF => {
                        let size = usize::from(reader.byte()?);
                        let app = reader.take(size)?;
                        if app == b"NETSCAPE2.0" || app == b"ANIMEXTS1.0" {
                            let data = reader.sub_blocks()?;
                            if data.len() >= 3 && data[0] == 1 {
                                loop_count = Some(u32::from(data[1]) | (u32::from(data[2]) << 8));
                            }
                        } else {
                            reader.skip_sub_blocks()?;
                        }
                    }
                    _ => {
                        reader.skip_sub_blocks()?;
                    }
                }
            }
            0x2C => {
                if frames.len() >= MAX_GIF_FRAMES {
                    return Err(GifError::new(
                        "the GIF has more frames than this build accepts",
                    ));
                }
                let left = u32::from(reader.u16()?);
                let top = u32::from(reader.u16()?);
                let frame_width = u32::from(reader.u16()?);
                let frame_height = u32::from(reader.u16()?);
                let image_packed = reader.byte()?;
                if frame_width == 0
                    || frame_height == 0
                    || frame_width > MAX_GIF_DIMENSION
                    || frame_height > MAX_GIF_DIMENSION
                {
                    return Err(GifError::new("a GIF frame has an unsupported size"));
                }
                let local_table = if image_packed & 0x80 != 0 {
                    Some(ColorTable::read(&mut reader, table_size(image_packed))?)
                } else {
                    None
                };
                let palette = local_table
                    .or_else(|| global_table.clone())
                    .ok_or_else(|| GifError::new("the GIF frame has no colour table"))?;
                let min_code_size = reader.byte()?;
                if !(2..=11).contains(&min_code_size) {
                    return Err(GifError::new("the GIF frame has an invalid LZW code size"));
                }
                let compressed = reader.sub_blocks()?;
                let pixel_count = (frame_width as usize)
                    .checked_mul(frame_height as usize)
                    .ok_or_else(|| GifError::new("the GIF frame size overflowed"))?;
                let pixels = lzw_decode(&compressed, min_code_size, pixel_count)?;
                frames.push(RawFrame {
                    left,
                    top,
                    width: frame_width,
                    height: frame_height,
                    interlaced: image_packed & 0x40 != 0,
                    delay_ms: if pending_delay_ms == 0 {
                        100
                    } else {
                        pending_delay_ms
                    },
                    disposal: pending_disposal,
                    transparent_index: pending_transparent,
                    palette,
                    pixels,
                });
                pending_disposal = 0;
                pending_delay_ms = 0;
                pending_transparent = None;
            }
            _ => {
                return Err(GifError::new(format!(
                    "the GIF contains an unknown block 0x{marker:02x}"
                )));
            }
        }
    }
    if frames.is_empty() {
        return Err(GifError::new("the GIF contains no image frames"));
    }
    let total_pixels = u64::from(width)
        .saturating_mul(u64::from(height))
        .saturating_mul(frames.len() as u64);
    if total_pixels > MAX_GIF_PIXELS {
        return Err(GifError::new(
            "the GIF's decoded frames would exceed the supported memory budget",
        ));
    }

    let declared_transparency = frames.iter().any(|frame| frame.transparent_index.is_some());
    let background = if declared_transparency {
        [0, 0, 0, 0]
    } else {
        global_table
            .as_ref()
            .and_then(|table| table.color(background_index))
            .unwrap_or([0, 0, 0, 255])
    };
    let mut canvas = vec![0u8; (width as usize) * (height as usize) * 4];
    for pixel in canvas.as_chunks_mut::<4>().0 {
        *pixel = background;
    }
    let mut output_frames = Vec::with_capacity(frames.len());
    let mut delays_ms = Vec::with_capacity(frames.len());
    let mut has_transparency = false;
    for frame in &frames {
        let saved = if frame.disposal == 3 {
            Some(canvas.clone())
        } else {
            None
        };
        // Map source rows to interlaced row order when the frame says so.
        let mut source_row = 0usize;
        let row_order: Vec<usize> = if frame.interlaced {
            let mut order = Vec::with_capacity(frame.height as usize);
            for (start, step) in [(0usize, 8usize), (4, 8), (2, 4), (1, 2)] {
                let mut row = start;
                while row < frame.height as usize {
                    order.push(row);
                    row += step;
                }
            }
            order
        } else {
            (0..frame.height as usize).collect()
        };
        for dest_row in row_order {
            let src = &frame.pixels
                [source_row * frame.width as usize..(source_row + 1) * frame.width as usize];
            source_row += 1;
            let y = frame.top as usize + dest_row;
            if y >= height as usize {
                continue;
            }
            for (x_in_frame, index) in src.iter().enumerate() {
                let x = frame.left as usize + x_in_frame;
                if x >= width as usize {
                    continue;
                }
                if Some(*index) == frame.transparent_index {
                    continue;
                }
                let Some(color) = frame.palette.color(*index) else {
                    continue;
                };
                let offset = (y * width as usize + x) * 4;
                canvas[offset..offset + 4].copy_from_slice(&color);
            }
        }
        if canvas.as_chunks::<4>().0.iter().any(|pixel| pixel[3] < 255) {
            has_transparency = true;
        }
        output_frames.push(canvas.clone());
        delays_ms.push(frame.delay_ms);
        match frame.disposal {
            2 => {
                for y in frame.top as usize..(frame.top + frame.height).min(height) as usize {
                    for x in frame.left as usize..(frame.left + frame.width).min(width) as usize {
                        let offset = (y * width as usize + x) * 4;
                        canvas[offset..offset + 4].copy_from_slice(&background);
                    }
                }
            }
            3 => {
                if let Some(saved) = saved {
                    canvas = saved;
                }
            }
            _ => {}
        }
    }
    Ok(GifAnimation {
        width,
        height,
        frames: output_frames,
        delays_ms,
        loop_count,
        has_transparency,
    })
}

fn lzw_decode(data: &[u8], min_code_size: u8, expected_pixels: usize) -> Result<Vec<u8>, GifError> {
    let clear = 1usize << min_code_size;
    let end = clear + 1;
    let mut dict: Vec<Vec<u8>> = vec![Vec::new(); clear + 2];
    for (index, entry) in dict.iter_mut().enumerate().take(clear) {
        entry.push(index as u8);
    }
    let mut out = Vec::with_capacity(expected_pixels);
    let mut code_size = min_code_size + 1;
    let mut next_code = end + 1;
    let mut previous: Option<Vec<u8>> = None;
    let mut bit_buffer: u32 = 0;
    let mut bit_count = 0u8;
    let mut at = 0usize;
    loop {
        while bit_count < code_size {
            let Some(byte) = data.get(at).copied() else {
                return Err(GifError::new("the GIF LZW stream ended early"));
            };
            at += 1;
            bit_buffer |= u32::from(byte) << bit_count;
            bit_count += 8;
        }
        let code = (bit_buffer & ((1u32 << code_size) - 1)) as usize;
        bit_buffer >>= code_size;
        bit_count -= code_size;
        if code == clear {
            code_size = min_code_size + 1;
            next_code = end + 1;
            dict.truncate(clear + 2);
            previous = None;
            continue;
        }
        if code == end {
            break;
        }
        let entry = if code < next_code && code < dict.len() {
            dict[code].clone()
        } else if code == next_code {
            let Some(prev) = previous.as_ref() else {
                return Err(GifError::new(
                    "the GIF LZW stream has an invalid first code",
                ));
            };
            let mut entry = prev.clone();
            if let Some(first) = prev.first().copied() {
                entry.push(first);
            }
            entry
        } else {
            return Err(GifError::new(
                "the GIF LZW stream has a code outside its table",
            ));
        };
        out.extend_from_slice(&entry);
        if out.len() > expected_pixels {
            // Some encoders pad; stop only once the expected pixels are present
            // and avoid runaway expansion from a corrupt file.
            if out.len() > expected_pixels + 1_000_000 {
                return Err(GifError::new("the GIF LZW stream expands past its frame"));
            }
        }
        if let Some(prev) = previous.as_ref()
            && next_code < 4096
        {
            let mut added = prev.clone();
            if let Some(first) = entry.first().copied() {
                added.push(first);
            }
            if dict.len() == next_code {
                dict.push(added);
            } else if next_code < dict.len() {
                dict[next_code] = added;
            } else {
                dict.push(added);
            }
            next_code += 1;
            if next_code == (1usize << code_size) && code_size < 12 {
                code_size += 1;
            }
        }
        previous = Some(entry);
        if out.len() >= expected_pixels {
            break;
        }
    }
    out.truncate(expected_pixels);
    if out.len() < expected_pixels {
        return Err(GifError::new(
            "the GIF frame has fewer pixels than its descriptor",
        ));
    }
    Ok(out)
}

fn even(value: u32) -> u32 {
    if value < 2 {
        2
    } else if value.is_multiple_of(2) {
        value
    } else {
        value + 1
    }
}

fn output_dimensions(
    source_width: u32,
    source_height: u32,
    options: &GifConvertOptions,
) -> Result<(u32, u32), GifError> {
    let (width, height) = match (options.width, options.height) {
        (Some(width), Some(height)) => (width, height),
        (Some(width), None) => {
            let height =
                ((width as u64) * u64::from(source_height) / u64::from(source_width)).max(1) as u32;
            (width, height)
        }
        (None, Some(height)) => {
            let width = ((height as u64) * u64::from(source_width) / u64::from(source_height))
                .max(1) as u32;
            (width, height)
        }
        (None, None) => (source_width, source_height),
    };
    if width == 0 || height == 0 || width > MAX_GIF_DIMENSION || height > MAX_GIF_DIMENSION {
        return Err(GifError::new(
            "the requested GIF output size is outside the supported range",
        ));
    }
    Ok((even(width), even(height)))
}

fn derived_fps(delays_ms: &[u32]) -> u32 {
    let mut shortest = u32::MAX;
    for delay in delays_ms {
        shortest = shortest.min((*delay).max(10));
    }
    if shortest == u32::MAX {
        return 25;
    }
    let fps = (1000.0 / f64::from(shortest)).round() as u32;
    fps.clamp(1, 60)
}

fn resample_bilinear(source: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    if sw == dw && sh == dh {
        return source.to_vec();
    }
    let mut out = vec![0u8; (dw as usize) * (dh as usize) * 4];
    let sw_usize = sw as usize;
    for y in 0..dh as usize {
        let sy = ((y as f64 + 0.5) * f64::from(sh) / f64::from(dh) - 0.5)
            .clamp(0.0, f64::from(sh.saturating_sub(1)));
        let y0 = sy.floor() as usize;
        let y1 = (y0 + 1).min(sh as usize - 1);
        let fy = sy - y0 as f64;
        for x in 0..dw as usize {
            let sx = ((x as f64 + 0.5) * f64::from(sw) / f64::from(dw) - 0.5)
                .clamp(0.0, f64::from(sw.saturating_sub(1)));
            let x0 = sx.floor() as usize;
            let x1 = (x0 + 1).min(sw_usize - 1);
            let fx = sx - x0 as f64;
            let mut pixel = [0u8; 4];
            for channel in 0..4 {
                // Alpha-weighted sampling avoids dark fringes around transparent edges.
                let p00 = f64::from(source[(y0 * sw_usize + x0) * 4 + channel]);
                let p10 = f64::from(source[(y0 * sw_usize + x1) * 4 + channel]);
                let p01 = f64::from(source[(y1 * sw_usize + x0) * 4 + channel]);
                let p11 = f64::from(source[(y1 * sw_usize + x1) * 4 + channel]);
                let top = p00 + (p10 - p00) * fx;
                let bottom = p01 + (p11 - p01) * fx;
                pixel[channel] = (top + (bottom - top) * fy).round().clamp(0.0, 255.0) as u8;
            }
            let offset = (y * dw as usize + x) * 4;
            out[offset..offset + 4].copy_from_slice(&pixel);
        }
    }
    out
}

fn flatten_rgba(source: &[u8], background: [u8; 3]) -> Vec<u8> {
    let mut out = source.to_vec();
    for pixel in out.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        if alpha < 255 {
            for (channel, bg) in background.iter().enumerate() {
                let value =
                    (u32::from(pixel[channel]) * alpha + u32::from(*bg) * (255 - alpha) + 127)
                        / 255;
                pixel[channel] = value as u8;
            }
            pixel[3] = 255;
        }
    }
    out
}

/// Whether the linked FFmpeg can encode alpha VP9 WebM.
pub fn webm_alpha_supported() -> bool {
    static SUPPORTED: OnceLock<bool> = OnceLock::new();
    *SUPPORTED.get_or_init(|| {
        if ffmpeg::init().is_err() {
            return false;
        }
        if !crate::inventory::muxer_names()
            .iter()
            .any(|name| name == "webm")
        {
            return false;
        }
        let Some(codec) = codec::encoder::find_by_name("libvpx-vp9") else {
            return false;
        };
        let Ok(mut context) = codec::context::Context::new_with_codec(codec)
            .encoder()
            .video()
        else {
            return false;
        };
        context.set_width(64);
        context.set_height(64);
        context.set_format(format::Pixel::YUVA420P);
        context.set_time_base(ffmpeg::Rational::new(1, 30));
        context.set_frame_rate(Some(ffmpeg::Rational::new(30, 1)));
        let mut options = Dictionary::new();
        options.set("deadline", "realtime");
        options.set("cpu-used", "8");
        context.open_as_with(codec, options).is_ok()
    })
}

/// Whether the linked FFmpeg can encode lossless FFV1 Matroska with alpha.
pub fn matroska_alpha_supported() -> bool {
    codec::encoder::find(codec::Id::FFV1).is_some()
        && codec::encoder::find(codec::Id::PCM_S16LE).is_some()
        && crate::inventory::muxer_names()
            .iter()
            .any(|name| name == "matroska")
}

/// Decodes and converts a GIF file to an ordinary video at `destination`.
pub fn convert_file(
    source: &Path,
    destination: &Path,
    options: &GifConvertOptions,
) -> Result<GifConversion, GifError> {
    let bytes = fs::read(source).map_err(|error| {
        GifError::new(format!(
            "the GIF {} could not be read: {error}",
            source.display()
        ))
    })?;
    convert_bytes(&bytes, destination, options)
}

/// Resolves the concrete container for an animation and the requested format.
pub fn resolve_output_format(
    animation: &GifAnimation,
    requested: GifOutputFormat,
) -> GifOutputFormat {
    match (requested, animation.has_transparency) {
        (GifOutputFormat::Auto, false) => GifOutputFormat::Mp4,
        // Prefer lossless Matroska for transparency: the pinned FFmpeg's native
        // VP9 decoder does not read WebM's hidden alpha plane, while its FFV1
        // decoder (and the preview/export pipeline around it) keeps alpha.
        (GifOutputFormat::Auto, true) if matroska_alpha_supported() => GifOutputFormat::Matroska,
        (GifOutputFormat::Auto, true) if webm_alpha_supported() => GifOutputFormat::WebM,
        (GifOutputFormat::Auto, true) => GifOutputFormat::Mp4,
        (explicit, _) => explicit,
    }
}

pub fn convert_bytes(
    bytes: &[u8],
    destination: &Path,
    options: &GifConvertOptions,
) -> Result<GifConversion, GifError> {
    let animation = decode(bytes)?;
    convert_animation(&animation, destination, options)
}

/// Encodes an already-decoded GIF animation to an ordinary video.
pub fn convert_animation(
    animation: &GifAnimation,
    destination: &Path,
    options: &GifConvertOptions,
) -> Result<GifConversion, GifError> {
    ffmpeg::init().map_err(|error| GifError::new(format!("FFmpeg could not start: {error}")))?;
    let (width, height) = output_dimensions(animation.width, animation.height, options)?;
    let fps = options
        .fps
        .unwrap_or_else(|| derived_fps(&animation.delays_ms))
        .clamp(1, MAX_GIF_FPS);
    let plays = if options.loops == 0 {
        match animation.loop_count {
            Some(0) | None => 1,
            Some(count) => count.max(1),
        }
    } else {
        options.loops
    }
    .clamp(1, 1000);
    let format = resolve_output_format(animation, options.format);
    if format == GifOutputFormat::WebM && !webm_alpha_supported() {
        return Err(GifError::new(
            "this build has no alpha-capable VP9 WebM encoder; choose MP4 or Matroska",
        ));
    }
    if format == GifOutputFormat::Matroska && !matroska_alpha_supported() {
        return Err(GifError::new(
            "this build has no lossless alpha Matroska encoder; choose MP4",
        ));
    }
    let preserves_alpha = animation.has_transparency
        && matches!(format, GifOutputFormat::WebM | GifOutputFormat::Matroska);
    let flattened;
    let frames_for_encoding: &[Vec<u8>] = if !preserves_alpha && animation.has_transparency {
        flattened = animation
            .frames
            .iter()
            .map(|frame| flatten_rgba(frame, options.background_rgb))
            .collect::<Vec<_>>();
        &flattened
    } else {
        &animation.frames
    };
    let resized: Vec<Vec<u8>> = frames_for_encoding
        .iter()
        .map(|frame| resample_bilinear(frame, animation.width, animation.height, width, height))
        .collect();

    let total_ms = animation.total_duration_ms().max(1);
    let total_ms = total_ms.saturating_mul(u64::from(plays));
    let frame_count = ((total_ms.saturating_mul(u64::from(fps)) + 500) / 1000).max(1);
    let mut frame_delays = Vec::with_capacity(animation.delays_ms.len() * plays as usize);
    for _ in 0..plays {
        frame_delays.extend_from_slice(&animation.delays_ms);
    }
    let mut frame_starts = Vec::with_capacity(frame_delays.len());
    let mut cursor = 0u64;
    for delay in &frame_delays {
        frame_starts.push(cursor);
        cursor = cursor.saturating_add(u64::from(*delay));
    }

    match format {
        GifOutputFormat::Mp4 | GifOutputFormat::Matroska => {
            let temp = temp_destination(destination);
            let profile = if format == GifOutputFormat::Mp4 {
                FfmpegExportProfile::Mp4H264Aac
            } else {
                FfmpegExportProfile::MatroskaFfv1PcmS16le
            };
            let result = (|| -> Result<(), GifError> {
                let mut writer = FfmpegExportWriter::create_with_profile_and_quality(
                    &temp,
                    profile,
                    options.quality,
                    width,
                    height,
                    fps,
                    1,
                )
                .map_err(|error| GifError::new(error.to_string()))?;
                for frame_index in 0..frame_count {
                    let time_ms = (frame_index * 1000) / u64::from(fps);
                    let source_index =
                        frame_index_for_time(&frame_starts, &frame_delays, time_ms) % resized.len();
                    writer
                        .write_video_frame(&resized[source_index], width, height, frame_index)
                        .map_err(|error| GifError::new(error.to_string()))?;
                }
                writer
                    .finish()
                    .map_err(|error| GifError::new(error.to_string()))
            })();
            if let Err(error) = result {
                let _ = fs::remove_file(&temp);
                return Err(error);
            }
            replace_destination(&temp, destination)?;
        }
        GifOutputFormat::WebM => {
            let temp = temp_destination(destination);
            let result = encode_alpha_webm(
                &temp,
                &resized,
                &frame_starts,
                &frame_delays,
                width,
                height,
                fps,
                frame_count,
                options.quality,
            );
            if let Err(error) = result {
                let _ = fs::remove_file(&temp);
                return Err(error);
            }
            replace_destination(&temp, destination)?;
        }
        GifOutputFormat::Auto => unreachable!("auto resolves above"),
    }
    let format_name = match format {
        GifOutputFormat::Mp4 => "mp4",
        GifOutputFormat::WebM => "webm",
        GifOutputFormat::Matroska => "mkv",
        GifOutputFormat::Auto => "video",
    };
    Ok(GifConversion {
        destination: destination.to_path_buf(),
        width,
        height,
        fps,
        frames: frame_count,
        duration_ms: (frame_count * 1000) / u64::from(fps),
        plays,
        has_transparency: animation.has_transparency,
        transparency_preserved: preserves_alpha,
        transparent_background: preserves_alpha,
        format: format_name,
    })
}

fn frame_index_for_time(starts: &[u64], delays: &[u32], time_ms: u64) -> usize {
    let mut index = 0usize;
    for (candidate, start) in starts.iter().enumerate() {
        if *start <= time_ms {
            index = candidate;
        } else {
            break;
        }
    }
    index.min(delays.len().saturating_sub(1))
}

fn temp_destination(destination: &Path) -> PathBuf {
    let parent = destination.parent().unwrap_or_else(|| Path::new("."));
    let name = destination
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "gif-video".to_owned());
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    parent.join(format!(".{name}.tmp-{}-{stamp}", std::process::id()))
}

fn replace_destination(temp: &Path, destination: &Path) -> Result<(), GifError> {
    if destination.exists() {
        fs::remove_file(destination).map_err(|error| {
            GifError::new(format!(
                "the old conversion output could not be replaced: {error}"
            ))
        })?;
    }
    fs::rename(temp, destination).map_err(|error| {
        let _ = fs::remove_file(temp);
        GifError::new(format!(
            "the converted video could not be published: {error}"
        ))
    })
}

fn vp9_settings(quality: ExportQuality) -> (&'static str, &'static str, &'static str) {
    match quality {
        ExportQuality::Speed => ("realtime", "8", "36"),
        ExportQuality::Quality => ("good", "4", "32"),
        ExportQuality::Balanced => ("good", "6", "34"),
        ExportQuality::High => ("good", "2", "27"),
        ExportQuality::Master => ("best", "1", "18"),
    }
}

#[allow(clippy::too_many_arguments)]
fn encode_alpha_webm(
    destination: &Path,
    frames: &[Vec<u8>],
    frame_starts: &[u64],
    frame_delays: &[u32],
    width: u32,
    height: u32,
    fps: u32,
    frame_count: u64,
    quality: ExportQuality,
) -> Result<(), GifError> {
    let codec = codec::encoder::find_by_name("libvpx-vp9")
        .ok_or_else(|| GifError::new("linked FFmpeg has no libvpx VP9 encoder"))?;
    let mut output = format::output_as(destination, "webm")
        .map_err(|error| GifError::new(format!("the WebM output could not open: {error}")))?;
    let global_header = output
        .format()
        .flags()
        .contains(format::Flags::GLOBAL_HEADER);
    let rate_num = i32::try_from(fps).map_err(|_| GifError::new("output frame rate is invalid"))?;
    let video_time_base = ffmpeg::Rational::new(1, rate_num);
    let mut context = codec::context::Context::new_with_codec(codec)
        .encoder()
        .video()
        .map_err(|error| GifError::new(format!("the VP9 encoder could not open: {error}")))?;
    context.set_width(width);
    context.set_height(height);
    context.set_format(format::Pixel::YUVA420P);
    context.set_time_base(video_time_base);
    context.set_frame_rate(Some(ffmpeg::Rational::new(rate_num, 1)));
    context.set_colorspace(ffmpeg::color::Space::BT709);
    context.set_color_range(ffmpeg::color::Range::MPEG);
    if global_header {
        context.set_flags(codec::Flags::GLOBAL_HEADER);
    }
    let mut options = Dictionary::new();
    let (deadline, cpu_used, crf) = vp9_settings(quality);
    options.set("deadline", deadline);
    options.set("cpu-used", cpu_used);
    options.set("crf", crf);
    options.set("b", "0");
    options.set("g", "30");
    // VP9 stores alpha in a hidden alt-ref frame; disabling alt-ref drops it.
    options.set("auto-alt-ref", "1");
    options.set("lag-in-frames", "25");
    let threads = std::thread::available_parallelism()
        .map_or(1, |count| count.get())
        .clamp(1, 8);
    options.set("threads", threads.to_string());
    options.set("row-mt", "1");
    let encoder = context
        .open_as_with(codec, options)
        .map_err(|error| GifError::new(format!("the VP9 encoder refused to start: {error}")))?;
    let mut encoder: VideoEncoder = encoder;
    let stream_index = {
        let mut stream = output.add_stream(codec).map_err(|error| {
            GifError::new(format!("the WebM video stream could not open: {error}"))
        })?;
        let index = stream.index();
        stream.set_time_base(video_time_base);
        stream.set_rate(ffmpeg::Rational::new(rate_num, 1));
        stream.set_avg_frame_rate(ffmpeg::Rational::new(rate_num, 1));
        stream.set_parameters(codec::Parameters::from(&encoder));
        index
    };
    output
        .write_header()
        .map_err(|error| GifError::new(format!("the WebM header could not be written: {error}")))?;
    let mut scaler = scaling::Context::get(
        format::Pixel::RGBA,
        width,
        height,
        format::Pixel::YUVA420P,
        width,
        height,
        scaling::Flags::BILINEAR,
    )
    .map_err(|error| GifError::new(format!("the RGBA to VP9 alpha conversion failed: {error}")))?;
    for frame_index in 0..frame_count {
        let time_ms = (frame_index * 1000) / u64::from(fps);
        let source_index = frame_index_for_time(frame_starts, frame_delays, time_ms) % frames.len();
        let mut rgba = frame::Video::new(format::Pixel::RGBA, width, height);
        {
            let stride = rgba.stride(0);
            let data = rgba.data_mut(0);
            let row_bytes = width as usize * 4;
            for y in 0..height as usize {
                let start = y * stride;
                data[start..start + row_bytes]
                    .copy_from_slice(&frames[source_index][y * row_bytes..(y + 1) * row_bytes]);
            }
        }
        let mut yuv = frame::Video::new(format::Pixel::YUVA420P, width, height);
        scaler.run(&rgba, &mut yuv).map_err(|error| {
            GifError::new(format!("the GIF frame could not be converted: {error}"))
        })?;
        let pts = i64::try_from(frame_index)
            .map_err(|_| GifError::new("the output frame index overflowed"))?;
        yuv.set_pts(Some(pts));
        encoder
            .send_frame(&yuv)
            .map_err(|error| GifError::new(format!("VP9 refused a frame: {error}")))?;
        drain_video_packets(&mut encoder, &mut output, stream_index, video_time_base)?;
    }
    encoder
        .send_eof()
        .map_err(|error| GifError::new(format!("VP9 could not finish: {error}")))?;
    drain_video_packets(&mut encoder, &mut output, stream_index, video_time_base)?;
    output.write_trailer().map_err(|error| {
        GifError::new(format!("the WebM trailer could not be written: {error}"))
    })?;
    Ok(())
}

fn drain_video_packets(
    encoder: &mut VideoEncoder,
    output: &mut format::context::Output,
    stream_index: usize,
    time_base: ffmpeg::Rational,
) -> Result<(), GifError> {
    loop {
        let mut packet = ffmpeg::Packet::empty();
        match encoder.receive_packet(&mut packet) {
            Ok(()) => {
                packet.set_stream(stream_index);
                let stream_time_base = output
                    .stream(stream_index)
                    .map(|stream| stream.time_base())
                    .unwrap_or(time_base);
                packet.rescale_ts(time_base, stream_time_base);
                packet.write_interleaved(output).map_err(|error| {
                    GifError::new(format!("the WebM packet could not be written: {error}"))
                })?;
            }
            Err(ffmpeg::Error::Eof) => break,
            Err(error) if is_again(error) => break,
            Err(error) => return Err(GifError::new(format!("VP9 encoding failed: {error}"))),
        }
    }
    Ok(())
}

fn is_again(error: ffmpeg::Error) -> bool {
    let ffmpeg::Error::Other { errno } = error else {
        return false;
    };
    #[cfg(windows)]
    {
        // FFmpeg reports the POSIX errno; `AVERROR(EAGAIN)` is the standard
        // form (Rust's `io::Error` maps raw 11 to ERROR_BAD_FORMAT here).
        ffmpeg::sys::AVERROR(libc::EAGAIN) == ffmpeg::sys::AVERROR(errno)
    }
    #[cfg(not(windows))]
    {
        std::io::Error::from_raw_os_error(errno).kind() == std::io::ErrorKind::WouldBlock
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2x1, two frames: red then blue, 100ms each, with the first pixel of the
    /// second frame transparent, plus a NETSCAPE infinite loop block.
    const TINY_GIF: &[u8] = &[
        b'G', b'I', b'F', b'8', b'9', b'a', 2, 0, 1, 0, 0x81, 0, 0,
        // global table: black, red, blue, green
        0, 0, 0, 255, 0, 0, 0, 0, 255, 0, 255, 0, // NETSCAPE loop 0 (infinite)
        0x21, 0xFF, 0x0B, b'N', b'E', b'T', b'S', b'C', b'A', b'P', b'E', b'2', b'.', b'0', 3, 1,
        0, 0, 0,
        // frame 1 GCE: delay 10cs, transparent index 0 (leaves the second pixel transparent)
        0x21, 0xF9, 4, 0x01, 10, 0, 0, 0, // image 2x1, indices 1,0
        0x2C, 0, 0, 0, 0, 2, 0, 1, 0, 0, 2, 2, 0x0C, 0x0A, 0,
        // frame 2 GCE: delay 10cs, transparent index 0
        0x21, 0xF9, 4, 0x01, 10, 0, 0, 0, // image 2x1, indices 0 (transparent), 2 (blue)
        0x2C, 0, 0, 0, 0, 2, 0, 1, 0, 0, 2, 2, 0x84, 0x0A, 0, 0x3B,
    ];

    #[test]
    fn decodes_frames_delays_transparency_and_loop_metadata() {
        let animation = decode(TINY_GIF).expect("the GIF decodes");
        assert_eq!((animation.width, animation.height), (2, 1));
        assert_eq!(animation.frames.len(), 2);
        assert_eq!(animation.delays_ms, vec![100, 100]);
        assert_eq!(animation.loop_count, Some(0));
        assert!(animation.has_transparency);
        assert_eq!(&animation.frames[0][..4], &[255, 0, 0, 255]);
        assert_eq!(&animation.frames[0][4..8], &[0, 0, 0, 0]);
        assert_eq!(&animation.frames[1][..4], &[255, 0, 0, 255]);
        assert_eq!(&animation.frames[1][4..8], &[0, 0, 255, 255]);
    }

    #[test]
    fn rejects_a_non_gif() {
        let error = decode(b"not a gif").expect_err("refused");
        assert!(error.message().contains("not a GIF"));
    }

    #[test]
    fn converts_to_mp4_and_preserves_timing_and_duration() {
        // The MP4 conversion picks the host's H.264 encoder (VideoToolbox on
        // macOS, libx264 on Linux); install the adapter this target's test
        // binaries link so a macOS build is not looking for a libx264 it does
        // not carry.
        crate::install_test_host();
        // A host whose only H.264 encoder is Media Foundation (the Windows
        // LGPL bundle) refuses a 64x32 canvas: its MFT floor is 48x48. That is
        // the encoder's real limit, not a GIF-conversion defect; skip with the
        // reason instead of reporting one.
        let h264_candidates = crate::encoder::probed_h264_encoders();
        if !h264_candidates.is_empty() && h264_candidates.iter().all(|name| *name == "h264_mf") {
            println!(
                "or-gif-convert skipped: this host's only H.264 lane is h264_mf (canvas floor 48x48 > 64x32)"
            );
            return;
        }
        let dir = std::env::temp_dir().join(format!("or-gif-convert-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let destination = dir.join("tiny.mp4");
        let conversion = convert_bytes(
            TINY_GIF,
            &destination,
            &GifConvertOptions {
                width: Some(64),
                height: Some(32),
                fps: Some(10),
                loops: 2,
                format: GifOutputFormat::Mp4,
                ..GifConvertOptions::default()
            },
        )
        .expect("the GIF converts");
        assert_eq!((conversion.width, conversion.height), (64, 32));
        assert_eq!(conversion.fps, 10);
        assert_eq!(
            conversion.frames, 4,
            "two 100ms frames played twice at 10 fps"
        );
        assert_eq!(conversion.duration_ms, 400);
        assert!(!conversion.transparency_preserved);
        assert!(destination.exists() && destination.metadata().unwrap().len() > 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn transparent_conversion_keeps_alpha_when_an_encoder_is_available() {
        if !webm_alpha_supported() && !matroska_alpha_supported() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("or-gif-alpha-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let destination = dir.join("tiny-alpha");
        let conversion = convert_bytes(
            TINY_GIF,
            &destination,
            &GifConvertOptions {
                width: Some(32),
                height: Some(32),
                fps: Some(10),
                loops: 1,
                format: GifOutputFormat::Auto,
                ..GifConvertOptions::default()
            },
        )
        .expect("alpha conversion works");
        assert!(conversion.transparency_preserved);
        assert!(destination.exists());
        // Decode a frame back and prove the transparent half really carries
        // alpha instead of only being labelled as an alpha format.
        let limits = or_runtime::BudgetLimits::new(4, 64 * 1024 * 1024).unwrap();
        let budgets = or_runtime::RuntimeBudgets::new(limits, limits, limits);
        let source = or_core::MediaSourceRef::from_file_path(&destination).unwrap();
        let decoder = crate::SoftwareMediaDecoder::new(&source, budgets).unwrap();
        let cancellation = or_runtime::CancellationToken::new();
        let mut session = decoder.open_video_session(&cancellation).unwrap();
        let frame = session
            .frame_at(or_core::RationalTime::ZERO, &cancellation)
            .unwrap()
            .expect("the converted alpha video decodes");
        let pixels = frame.pixels();
        assert!(
            pixels.len() >= 32 * 32 * 4
                && pixels.as_chunks::<4>().0.iter().any(|pixel| pixel[3] < 250),
            "the transparent half must survive as alpha in the converted video"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
