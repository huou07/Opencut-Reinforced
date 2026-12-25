//! The library's pictures: a poster frame and a waveform, drawn in-process.
//!
//! Both used to be a filter graph handed to an `ffmpeg` executable. They are
//! produced here instead, by the same runtime this process links for decode and
//! export, because the executable is an installation the editor must not depend
//! on: a host whose `PATH` carries a different FFmpeg release answered with that
//! release's scaler and its own idea of the picture, and a host with none drew
//! nothing at all.
//!
//! Neither function is on the playback path. Each is one bounded job whose
//! output is a cache entry, so they decode straight from a local file rather
//! than going through the playback decoder's lease and budget machinery.

use ffmpeg::{
    ChannelLayout, codec,
    format::{self, Pixel, Sample, sample::Type as SampleType},
    frame, media,
    software::{resampling, scaling},
};
use ffmpeg_the_third as ffmpeg;
use std::{io::Cursor, path::Path};

/// The longest edge a library thumbnail is drawn at.
pub const THUMBNAIL_MAX_EDGE: u32 = 320;

/// The waveform picture's size. The media strip is drawn at exactly this shape.
pub const WAVEFORM_WIDTH: u32 = 512;
pub const WAVEFORM_HEIGHT: u32 = 96;

/// The rate a waveform is measured at. Resampling first means a column covers
/// the same span of time whatever the file's own rate and channel count are.
const WAVEFORM_SAMPLE_RATE: u32 = 48_000;

/// How much of the recording one envelope bucket covers: 10 ms at the waveform
/// rate. The picture has 512 columns, so a long file folds a great many buckets
/// into one column and a half-second file still has several per column. Bucketing
/// at a fixed span is what keeps memory flat: the alternative, keeping every
/// sample until the column mapping is known, is 1.3 GB for a two-hour recording.
const BUCKET_SAMPLES: usize = (WAVEFORM_SAMPLE_RATE as usize) / 100;

/// Why a picture could not be drawn.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ArtifactError {
    /// The runtime refused to initialise.
    Runtime,
    /// The file could not be opened.
    Unreadable,
    /// The file carries no stream the picture needs.
    MissingStream,
    /// A decode step failed.
    Decode,
    /// The encoder that writes the PNG failed.
    Encode,
    /// The caller asked to stop.
    Cancelled,
}

impl std::fmt::Display for ArtifactError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            Self::Runtime => "the media runtime could not start",
            Self::Unreadable => "the media file could not be opened",
            Self::MissingStream => "the media file carries no stream this picture needs",
            Self::Decode => "a frame could not be decoded",
            Self::Encode => "the picture could not be encoded",
            Self::Cancelled => "the job was cancelled",
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for ArtifactError {}

/// Draws the first decoded frame of `source` as a PNG no larger than
/// [`THUMBNAIL_MAX_EDGE`] on its longest edge.
///
/// The picture keeps its aspect ratio and is never enlarged: a 32 × 24 clip
/// yields a 32 × 24 thumbnail rather than a blurred 320 × 320 one.
pub fn thumbnail_png(
    source: &Path,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<u8>, ArtifactError> {
    ffmpeg::init().map_err(|_| ArtifactError::Runtime)?;
    let mut input = format::input(source).map_err(|_| ArtifactError::Unreadable)?;
    let (stream_index, context) = {
        let stream = input
            .streams()
            .best(media::Type::Video)
            .ok_or(ArtifactError::MissingStream)?;
        let context = codec::context::Context::from_parameters(stream.parameters())
            .map_err(|_| ArtifactError::Decode)?;
        (stream.index(), context)
    };
    let mut decoder = context
        .decoder()
        .video()
        .map_err(|_| ArtifactError::Decode)?;
    let decoded = first_frame(&mut input, &mut decoder, stream_index, cancelled)?;
    let (width, height) = scaled_dimensions(decoded.width(), decoded.height());
    let rgba = to_rgba(&decoded, width, height)?;
    encode_png(width, height, &rgba, decoded.format())
}

/// Draws the whole recording's envelope as a [`WAVEFORM_WIDTH`] ×
/// [`WAVEFORM_HEIGHT`] transparent PNG with an opaque white envelope.
pub fn waveform_png(source: &Path, cancelled: &dyn Fn() -> bool) -> Result<Vec<u8>, ArtifactError> {
    ffmpeg::init().map_err(|_| ArtifactError::Runtime)?;
    let mut input = format::input(source).map_err(|_| ArtifactError::Unreadable)?;
    let (stream_index, context) = {
        let stream = input
            .streams()
            .best(media::Type::Audio)
            .ok_or(ArtifactError::MissingStream)?;
        let context = codec::context::Context::from_parameters(stream.parameters())
            .map_err(|_| ArtifactError::Decode)?;
        (stream.index(), context)
    };
    let mut decoder = context
        .decoder()
        .audio()
        .map_err(|_| ArtifactError::Decode)?;
    // The decoder borrows its layout from the codec context. Take an owned copy
    // before decoding so the resampler and the decoded frames can both use it:
    // WAV demuxers frequently leave the *frame's* layout unset even though the
    // stream carries a usable channel count.
    let source_channels = decoder.ch_layout().channels().max(1);
    let source_layout = match decoder.ch_layout().mask() {
        Some(mask) => ChannelLayout::from_mask(mask)
            .unwrap_or_else(|| ChannelLayout::default_for_channels(source_channels)),
        None => ChannelLayout::default_for_channels(source_channels),
    };
    if source_layout.mask().is_none() {
        return Err(ArtifactError::Decode);
    }
    let mut resampler = resampling::Context::get2(
        decoder.format(),
        source_layout.clone(),
        decoder.rate(),
        Sample::F32(SampleType::Packed),
        ChannelLayout::MONO,
        WAVEFORM_SAMPLE_RATE,
    )
    .map_err(|_| ArtifactError::Decode)?;
    let mut envelope = Envelope::new();
    let mut decoded = frame::Audio::empty();
    for packet in input.packets() {
        if cancelled() {
            return Err(ArtifactError::Cancelled);
        }
        let (stream, packet) = packet.map_err(|_| ArtifactError::Decode)?;
        if stream.index() != stream_index {
            continue;
        }
        if decoder.send_packet(&packet).is_err() {
            continue;
        }
        while decoder.receive_frame(&mut decoded).is_ok() {
            // A WAV demuxer frequently leaves the decoded frame's channel layout
            // unset even though the stream carries a usable channel count. The
            // resampler was built for the layout resolved above, so give the frame
            // that same layout instead of failing every frame and reporting the
            // recording as having no audio at all.
            if decoded.ch_layout().mask().is_none() {
                decoded.set_ch_layout(source_layout.clone());
            }
            if decoded.rate() == 0 {
                decoded.set_rate(decoder.rate());
            }
            let mut converted = frame::Audio::empty();
            if resampler.run(&decoded, &mut converted).is_err() {
                continue;
            }
            envelope.push(converted.plane::<f32>(0));
        }
    }
    let _ = decoder.send_eof();
    while decoder.receive_frame(&mut decoded).is_ok() {
        if decoded.ch_layout().mask().is_none() {
            decoded.set_ch_layout(source_layout.clone());
        }
        if decoded.rate() == 0 {
            decoded.set_rate(decoder.rate());
        }
        let mut converted = frame::Audio::empty();
        if resampler.run(&decoded, &mut converted).is_err() {
            continue;
        }
        envelope.push(converted.plane::<f32>(0));
    }
    if envelope.samples == 0 {
        return Err(ArtifactError::MissingStream);
    }
    Ok(envelope.into_png())
}

/// Decodes until the first frame comes out, which is the poster frame.
fn first_frame(
    input: &mut format::context::Input,
    decoder: &mut ffmpeg::decoder::Video,
    stream_index: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<frame::Video, ArtifactError> {
    let mut decoded = frame::Video::empty();
    for packet in input.packets() {
        if cancelled() {
            return Err(ArtifactError::Cancelled);
        }
        let Ok((stream, packet)) = packet else {
            return Err(ArtifactError::Decode);
        };
        if stream.index() != stream_index {
            continue;
        }
        // A decoder may need several packets before it produces a frame
        // (B-frames and a codec's own delay), and it may reject a packet it can
        // recover from, so a refused send is not the end of the search.
        if decoder.send_packet(&packet).is_err() {
            continue;
        }
        if decoder.receive_frame(&mut decoded).is_ok() {
            return Ok(decoded);
        }
    }
    let _ = decoder.send_eof();
    if decoder.receive_frame(&mut decoded).is_ok() {
        return Ok(decoded);
    }
    Err(ArtifactError::Decode)
}

/// The size a frame is drawn at: the same rule the old filter graph used,
/// `min(320, iw)` by `min(320, ih)` with the aspect ratio preserved and no
/// enlargement.
fn scaled_dimensions(width: u32, height: u32) -> (u32, u32) {
    let longest = width.max(height);
    let longest = longest.max(1);
    if longest <= THUMBNAIL_MAX_EDGE {
        return (width.max(1), height.max(1));
    }
    let numerator = u64::from(THUMBNAIL_MAX_EDGE);
    let longest = u64::from(longest);
    let scale = |edge: u32| {
        let scaled = (u64::from(edge) * numerator + longest / 2) / longest;
        u32::try_from(scaled.max(1)).unwrap_or(1)
    };
    (scale(width), scale(height))
}

/// Converts one decoded frame to tightly packed RGBA at the target size.
fn to_rgba(decoded: &frame::Video, width: u32, height: u32) -> Result<Vec<u8>, ArtifactError> {
    let mut scaler = scaling::Context::get(
        decoded.format(),
        decoded.width(),
        decoded.height(),
        Pixel::RGBA,
        width,
        height,
        scaling::flag::Flags::BILINEAR,
    )
    .map_err(|_| ArtifactError::Decode)?;
    let mut target = frame::Video::empty();
    scaler
        .run(decoded, &mut target)
        .map_err(|_| ArtifactError::Decode)?;
    let stride = target.stride(0);
    let row_bytes = width as usize * 4;
    let plane = target.data(0);
    let mut rgba = Vec::with_capacity(row_bytes * height as usize);
    for row in 0..height as usize {
        let start = row * stride;
        let end = start + row_bytes;
        rgba.extend_from_slice(plane.get(start..end).ok_or(ArtifactError::Decode)?);
    }
    Ok(rgba)
}

/// Writes a PNG, dropping the alpha channel when the picture has none.
///
/// `rgb24` and `rgba` are not interchangeable here: an opaque poster stored as
/// RGBA is a third bigger for no reader's benefit, and a transparent still
/// stored as RGB composites as a black box in the library.
fn encode_png(
    width: u32,
    height: u32,
    rgba: &[u8],
    source_format: Pixel,
) -> Result<Vec<u8>, ArtifactError> {
    let carries_alpha = matches!(
        source_format,
        Pixel::RGBA
            | Pixel::BGRA
            | Pixel::ARGB
            | Pixel::ABGR
            | Pixel::YA8
            | Pixel::YUVA420P
            | Pixel::YUVA444P
            | Pixel::RGBA64LE
            | Pixel::RGBA64BE
    ) || rgba
        .as_chunks::<4>()
        .0
        .iter()
        .any(|pixel| pixel[3] != u8::MAX);
    let mut output = Vec::new();
    {
        let mut encoder = png::Encoder::new(Cursor::new(&mut output), width, height);
        encoder.set_compression(png::Compression::Fast);
        encoder.set_depth(png::BitDepth::Eight);
        if carries_alpha {
            encoder.set_color(png::ColorType::Rgba);
            let mut writer = encoder.write_header().map_err(|_| ArtifactError::Encode)?;
            writer
                .write_image_data(rgba)
                .map_err(|_| ArtifactError::Encode)?;
        } else {
            encoder.set_color(png::ColorType::Rgb);
            let mut rgb = Vec::with_capacity(rgba.len() / 4 * 3);
            for pixel in rgba.as_chunks::<4>().0 {
                rgb.extend_from_slice(&pixel[..3]);
            }
            let mut writer = encoder.write_header().map_err(|_| ArtifactError::Encode)?;
            writer
                .write_image_data(&rgb)
                .map_err(|_| ArtifactError::Encode)?;
        }
    }
    Ok(output)
}

/// Per-bucket extremes of the mixed-down recording, folded into columns.
struct Envelope {
    /// Lowest and highest sample in each [`BUCKET_SAMPLES`] bucket.
    buckets: Vec<(f32, f32)>,
    /// Samples seen in the bucket that is still open.
    open_samples: usize,
    open_low: f32,
    open_high: f32,
    /// Total samples seen, so the bucket-to-column mapping is exact.
    samples: usize,
}

impl Envelope {
    fn new() -> Self {
        Self {
            buckets: Vec::new(),
            open_samples: 0,
            open_low: f32::MAX,
            open_high: f32::MIN,
            samples: 0,
        }
    }

    fn push(&mut self, samples: &[f32]) {
        self.samples = self.samples.saturating_add(samples.len());
        for &sample in samples {
            // A decoder can hand out a NaN on a damaged frame, and one NaN would
            // make every bucket it touches claim full scale.
            let sample = if sample.is_finite() { sample } else { 0.0 };
            self.open_low = self.open_low.min(sample);
            self.open_high = self.open_high.max(sample);
            self.open_samples += 1;
            if self.open_samples == BUCKET_SAMPLES {
                self.close_bucket();
            }
        }
    }

    fn close_bucket(&mut self) {
        if self.open_samples == 0 {
            return;
        }
        self.buckets.push((self.open_low, self.open_high));
        self.open_samples = 0;
        self.open_low = f32::MAX;
        self.open_high = f32::MIN;
    }

    /// Consumes the image, which is why this is `into_png` and not `to_png`.
    fn into_png(mut self) -> Vec<u8> {
        self.close_bucket();
        let width = WAVEFORM_WIDTH as usize;
        let height = WAVEFORM_HEIGHT as usize;
        let mut columns = vec![(f32::MAX, f32::MIN); width];
        let bucket_samples = self.buckets.len().max(1);
        for (index, (low, high)) in self.buckets.iter().enumerate() {
            // Which columns this bucket covers. Integer arithmetic keeps the
            // boundary consistent between neighbours, so no column is skipped
            // and none is counted twice.
            let start = index * width / bucket_samples;
            let end = ((index + 1) * width / bucket_samples)
                .max(start + 1)
                .min(width);
            for column in &mut columns[start..end] {
                column.0 = column.0.min(*low);
                column.1 = column.1.max(*high);
            }
        }
        let mut pixels = vec![0_u8; width * height * 4];
        let midpoint = height as f32 / 2.0;
        for (index, (low, high)) in columns.iter().enumerate() {
            if *low > *high {
                continue;
            }
            let top = y_of(*high, midpoint, height);
            let bottom = y_of(*low, midpoint, height).max(top);
            for row in top..=bottom {
                let offset = (row * width + index) * 4;
                pixels[offset..offset + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        let mut output = Vec::new();
        write_rgba_png(&mut output, width as u32, height as u32, &pixels);
        output
    }
}

/// Full scale maps to the top row, silence to the middle, and negative full
/// scale to the last row.
fn y_of(sample: f32, midpoint: f32, height: usize) -> usize {
    let clamped = sample.clamp(-1.0, 1.0);
    let row = midpoint - clamped * midpoint;
    let row = row.round();
    let last = height.saturating_sub(1) as f32;
    row.clamp(0.0, last) as usize
}

/// Writes one RGBA picture into `output`. A refused encode leaves `output` with
/// whatever the encoder managed to write, which the caller's header check then
/// rejects; there is no half-valid PNG to publish.
fn write_rgba_png(output: &mut Vec<u8>, width: u32, height: u32, pixels: &[u8]) {
    let mut encoder = png::Encoder::new(Cursor::new(&mut *output), width, height);
    encoder.set_compression(png::Compression::Fast);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_color(png::ColorType::Rgba);
    if let Ok(mut writer) = encoder.write_header() {
        let _ = writer.write_image_data(pixels);
    }
}
