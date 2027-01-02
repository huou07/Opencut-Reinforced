use crate::{SnapshotQueue, SnapshotQueueSendError};
use ffmpeg::ffi;
use ffmpeg::{
    ChannelLayout, ChannelLayoutMask, Error as FfmpegError, codec, format, frame,
    software::{resampling, scaling},
    util::{
        format::{
            Pixel,
            sample::{Sample, Type},
        },
        frame::Video as VideoFrameBuffer,
    },
};
use ffmpeg_the_third as ffmpeg;
use or_core::{
    MediaSourceRef, MediaSourceUriError, RationalRate, RationalTime, TimeError, TimeRange,
};
use or_runtime::{
    BudgetAcquireError, BudgetLease, FrameDescriptor, FrameDescriptorError, FrameLease,
    FrameLeaseError, FramePixelFormat, RenderSnapshot, RuntimeBudgets,
};
#[cfg(not(windows))]
use std::io::ErrorKind;
use std::{
    error::Error,
    fmt,
    io::{self, Seek, SeekFrom, Write},
    path::PathBuf,
};
#[cfg(unix)]
use std::{fs::File, sync::Arc};

const OUTPUT_AUDIO_RATE: u32 = 48_000;
const OUTPUT_AUDIO_CHANNELS: usize = 2;
const TRANSCRIPTION_AUDIO_RATE: u32 = 16_000;
const MAX_TRANSCRIPTION_AUDIO_DURATION_MS: u64 = 4 * 60 * 60 * 1_000;
const MAX_TRANSCRIPTION_WAV_BYTES: u64 = 512 * 1024 * 1024;
const MAX_TRANSCRIPTION_FRAME_BYTES: u128 = 64 * 1024 * 1024;
const MAX_SOFTWARE_FRAME_BYTES: usize = 256 * 1024 * 1024;

/// Cached swscale context and its reusable output picture, keyed by the exact
/// input and output descriptors it was built for, including the INPUT colour
/// matrix. Keying on the output as well lets one session alternate between RGBA
/// (rotation fallback) and NV12 output safely; keying on the matrix lets a
/// session whose frames change declaration rebuild rather than keep converting
/// with the first one it saw.
///
/// The output frame is reused across calls, so the scaler writes into the same
/// buffer instead of allocating a full frame for every picture.
struct ScalerState {
    input_format: Pixel,
    matrix: ColourMatrix,
    width: u32,
    height: u32,
    output_format: Pixel,
    output_width: u32,
    output_height: u32,
    context: scaling::Context,
    output: VideoFrameBuffer,
}

type ScalerCache = Option<ScalerState>;

/// The YUV matrix a decoded frame declares, in the terms libswscale accepts.
///
/// A file may say nothing about its colour at all, which is the common case:
/// `Unspecified` then asks for the matrix this build has always used
/// (`BITSTREAM_DEFAULT_MATRIX`, BT.601 limited range), because changing the
/// meaning of every untagged file to gain the tagged ones would be a different
/// bug. `Other` is every declaration whose matrix this build cannot name; it
/// keeps the default too, and is a distinct value so a lane can count it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ColourMatrix {
    /// libswscale's own default: BT.601, the matrix `SWS_CS_DEFAULT` names.
    Default601,
    Bt709,
    /// A declaration this build recognises but does not convert with.
    Other,
}

impl ColourMatrix {
    /// Reads what a decoded frame declares about its colour.
    fn of(frame: &VideoFrameBuffer) -> Self {
        Self::from_space(frame.color_space())
    }

    fn from_space(space: ffmpeg::color::Space) -> Self {
        match space {
            ffmpeg::color::Space::BT709 => Self::Bt709,
            // BT.601 exists under three names in the containers this build
            // reads, and they share the coefficients swscale's default uses.
            ffmpeg::color::Space::BT470BG
            | ffmpeg::color::Space::SMPTE170M
            | ffmpeg::color::Space::Unspecified => Self::Default601,
            _ => Self::Other,
        }
    }

    /// The `SWS_CS_*` constant whose coefficients this matrix converts with.
    const fn code(self) -> i32 {
        match self {
            Self::Bt709 => ffi::SWS_CS_ITU709,
            Self::Default601 | Self::Other => ffi::SWS_CS_DEFAULT,
        }
    }

    /// Whether the scaler needs telling at all.
    ///
    /// A `SwsContext` built by `Context::get` already converts with its default
    /// matrix, so the untagged case costs no call. This is an OPTIMISATION, not
    /// a correctness property, and no lane can prove it: forcing the call for
    /// every matrix (including the default) leaves every fixture byte-identical,
    /// because naming the default table twice is what the context already holds.
    /// What it buys is that a file declaring nothing takes exactly the code path
    /// it took before this increment existed.
    const fn needs_override(self) -> bool {
        matches!(self, Self::Bt709)
    }
}

/// Applies a source matrix and a destination matrix to a freshly built scaler.
///
/// The whole point of building the context through `Context::get` and then
/// correcting it is that the wrapper exposes no colour settings; the call is
/// the generation this build links, `sws_setColorspaceDetails`, and it fails
/// loudly rather than silently converting with the wrong one.
///
/// WHICH table matters depends on the direction, and getting it wrong is a
/// no-op rather than an error: a YUV→RGB conversion reads only the INPUT
/// table, so an RGBA frame wants the source matrix on the input side; a
/// YUV→YUV conversion reads BOTH, so an NV12 frame wants the source matrix in
/// and the matrix this build's shaders decode with out. Passing the same table
/// twice converts nothing, which is exactly the bug this signature prevents
/// (a table on both sides was measured byte-identical to passing no colour at
/// all).
///
/// `destination_range` is FULL for RGBA and LIMITED for NV12, and only the NV12
/// one is load-bearing. A YUV→YUV conversion reads it and rewrites the planes
/// accordingly; a YUV→RGB conversion ignores it, which was measured rather than
/// assumed: passing LIMITED to the RGBA path changes no pixel on either
/// fixture, so the value there states what the data means and cannot be proven
/// by a lane. The NV12 value IS proven — passing FULL there produces
/// `[208, 85, 29]` where the picture is `[197, 87, 40]`.
fn apply_colour_matrix(
    scaler: &scaling::Context,
    source: ColourMatrix,
    destination: ColourMatrix,
    destination_range: i32,
) -> Result<(), DecodeError> {
    if !source.needs_override() && source == destination {
        return Ok(());
    }
    // SAFETY: `scaler` owns a live `SwsContext` for the duration of the call,
    // the coefficient tables are libswscale's own static tables, and every
    // argument is a plain integer. The cast to `*mut` is what the C signature
    // takes; the wrapper only ever hands out `*const`.
    let configured = unsafe {
        ffi::sws_setColorspaceDetails(
            scaler.as_ptr().cast_mut(),
            ffi::sws_getCoefficients(source.code()),
            limited_range_code(),
            ffi::sws_getCoefficients(destination.code()),
            destination_range,
            0,
            1 << 16,
            1 << 16,
        )
    };
    if configured < 0 {
        return Err(DecodeError::Ffmpeg(FfmpegError::Other {
            errno: configured,
        }));
    }
    Ok(())
}

/// `sws_setColorspaceDetails`'s srcRange flag: 0 is limited range (16..235).
const fn limited_range_code() -> i32 {
    0
}

/// `sws_setColorspaceDetails`'s dstRange flag: 1 is full range (0..255).
const fn full_range_code() -> i32 {
    1
}

/// Opens a video decoder with frame threading enabled.
///
/// The linked FFmpeg leaves `thread_count` at one unless told otherwise, so a
/// 1080p export decoded a single frame at a time while the host's other cores
/// idled. Frame threading lets the decoder stay ahead of the writer; the
/// session still owns the context exclusively, so nothing here is shared.
fn open_video_decoder(
    mut context: codec::context::Context,
    threads: Option<usize>,
) -> Result<codec::decoder::Video, DecodeError> {
    context.set_threading(codec::threading::Config {
        kind: codec::threading::Type::Frame,
        count: threads.unwrap_or_else(decode_thread_count),
    });
    context.decoder().video().map_err(DecodeError::Ffmpeg)
}

/// Pictures an FFmpeg frame-threaded video decoder allocates for itself, in
/// bytes, charged to the decode budget for the life of the session.
///
/// A frame-threaded decoder keeps a picture per worker thread (the frame
/// threads pool) plus the codec's reference/delay pictures, each an unsampled
/// YUV frame of the source size (1.5 B/px for 4:2:0, 3 B/px for 4:4:4, more for
/// 10-bit). Those buffers live in FFmpeg's own allocator: no `VideoFrame` this
/// crate returns and no `FrameLease` accounts for them, which is how eight
/// preview sessions of eight threads each sat at 32 ffv1 + 8 h264 threads
/// (~1.4 GB anonymous) while the 256 MiB decode budget still reported mostly
/// free. Charging the estimate at open makes the budget the real ceiling.
///
/// Returned as `u64` and `0` for stills (no threading) or a decoder that did
/// not open frame threading; the exactness matters less than that every
/// session pays for the memory it actually keeps.
/// The per-picture byte size FFmpeg allocates for one decoded picture of this
/// size and pixel format (plane-aligned, 4:2:0 chroma is half-width/half-height,
/// 10-bit is two bytes per sample).
fn decoded_picture_bytes(width: u64, height: u64, format: format::Pixel) -> u64 {
    match format {
        format::Pixel::YUV420P | format::Pixel::YUVJ420P | format::Pixel::NV12 => {
            width * height + 2 * width.div_ceil(2) * height.div_ceil(2)
        }
        format::Pixel::YUV420P10LE | format::Pixel::YUV420P10BE | format::Pixel::P010LE => {
            2 * (width * height + 2 * width.div_ceil(2) * height.div_ceil(2))
        }
        _ => width.saturating_mul(height).saturating_mul(4),
    }
}

/// Total picture bytes an FFmpeg frame-threaded decoder keeps allocated:
/// one picture per worker thread plus the active frame, plus the codec's own
/// delay and reference pictures. FFmpeg pools frames, so this is bounded by the
/// counts rather than by playback position.
fn frame_thread_picture_bytes(
    width: u64,
    height: u64,
    format: format::Pixel,
    threads: u64,
    delay: u64,
    references: u64,
) -> u64 {
    let per_frame = decoded_picture_bytes(width, height, format);
    let threads = threads.max(1);
    let pictures = threads + 1 + delay.max(1) + references.max(1);
    per_frame.saturating_mul(pictures)
}

fn decoder_thread_buffer_bytes(decoder: &codec::decoder::Video, still_image: bool) -> u64 {
    if still_image {
        return 0;
    }
    let width = decoder.width() as u64;
    let height = decoder.height() as u64;
    if width == 0 || height == 0 {
        return 0;
    }
    frame_thread_picture_bytes(
        width,
        height,
        decoder.format(),
        decoder.threading().count as u64,
        decoder.delay() as u64,
        decoder.references() as u64,
    )
}

/// Experiment knob over FFmpeg's automatic frame-threading count.
///
/// The automatic count is one thread per core, which is the right default for
/// a decode-only reader. Inside an export the encoder wants cores too, so the
/// count is worth measuring there instead of assuming the default is best.
fn decode_thread_count() -> usize {
    if let Ok(raw) = std::env::var("OR_DECODE_THREADS")
        && let Ok(value) = raw.trim().parse::<usize>()
    {
        // `0` keeps FFmpeg's automatic count for measurement; a positive value
        // wins over the frozen profile budget.
        return value;
    }
    // Use the frozen profile when the process has one; a bare CLI decoder
    // command (follow-motion/steady-shot) does not trigger the full hardware
    // encoder probe just to pick a frame-thread count.
    if let Some(profile) = or_platform::installed_machine_profile() {
        return profile.threads.decode.max(1) as usize;
    }
    std::thread::available_parallelism()
        .map(|count| count.get().clamp(1, 8))
        .unwrap_or(2)
}

const MAX_AUDIO_INPUT_SAMPLES: usize = 1_048_576;
const MAX_AUDIO_CHUNK_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum DisplayRotation {
    #[default]
    None,
    Clockwise90,
    HalfTurn,
    CounterClockwise90,
}

/// Pixel layout a decode session produces.
///
/// [`DecodeOutput::Nv12`] lets video-only pipelines read decoded planes at the
/// final output size without the intermediate RGBA staging buffer or a GPU
/// readback. Sessions that request it must never also request RGBA frames.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum DecodeOutput {
    /// Packed RGBA, the layout every compositing path consumes.
    Rgba,
    /// Planar 4:2:0 with interleaved chroma, scaled to the requested size.
    Nv12 { width: u32, height: u32 },
}

impl DecodeOutput {
    /// Bytes a frame of this output occupies.
    pub fn frame_bytes(self) -> usize {
        match self {
            Self::Rgba => 0,
            Self::Nv12 { width, height } => {
                (width as usize * height as usize) + (width as usize * height as usize / 2)
            }
        }
    }
}

#[derive(Clone, Copy)]
struct VideoStreamPresentation {
    time_base: TimestampBase,
    display_rotation: DisplayRotation,
}

impl DisplayRotation {
    fn from_degrees(degrees: f64) -> Result<Self, DecodeError> {
        if !degrees.is_finite() {
            return Err(DecodeError::InvalidDisplayMatrix);
        }
        let degrees = (degrees.round() as i32).rem_euclid(360);
        match degrees {
            0 => Ok(Self::None),
            90 => Ok(Self::CounterClockwise90),
            180 => Ok(Self::HalfTurn),
            270 => Ok(Self::Clockwise90),
            _ => Err(DecodeError::UnsupportedDisplayRotation(degrees)),
        }
    }

    const fn output_size(self, width: u32, height: u32) -> (u32, u32) {
        match self {
            Self::Clockwise90 | Self::CounterClockwise90 => (height, width),
            Self::None | Self::HalfTurn => (width, height),
        }
    }

    const fn output_coordinate(
        self,
        width: usize,
        height: usize,
        column: usize,
        row: usize,
    ) -> (usize, usize) {
        match self {
            Self::None => (column, row),
            Self::Clockwise90 => (height - row - 1, column),
            Self::HalfTurn => (width - column - 1, height - row - 1),
            Self::CounterClockwise90 => (row, width - column - 1),
        }
    }
}

/// A packed RGBA software frame. The runtime budget stays held until the frame
/// is dropped, including while it waits in a bounded queue.
#[derive(Debug)]
pub struct VideoFrame {
    lease: FrameLease,
    _budget: BudgetLease,
}

impl VideoFrame {
    pub const fn descriptor(&self) -> &FrameDescriptor {
        self.lease.descriptor()
    }

    pub fn pixels(&self) -> &[u8] {
        self.bytes()
    }

    /// Raw software bytes in the descriptor's pixel layout.
    pub fn bytes(&self) -> &[u8] {
        self.lease
            .software_bytes()
            .expect("software decoder frames own software bytes")
    }

    /// Shares the frame's software buffer, so a consumer that outlives the frame
    /// can hand the pixels on without copying them.
    pub fn shared_bytes(&self) -> Option<std::sync::Arc<Vec<u8>>> {
        self.lease.software_bytes_shared()
    }

    fn duplicate(&self, budgets: &RuntimeBudgets) -> Result<Self, DecodeError> {
        let descriptor = *self.descriptor();
        let pixels = self.pixels();
        let budget = budgets
            .decode()
            .try_acquire(pixels.len() as u64)
            .map_err(DecodeError::Budget)?;
        let descriptor = FrameDescriptor::software(
            descriptor.width(),
            descriptor.height(),
            descriptor.pixel_format(),
            descriptor.timing().timestamp(),
        )?;
        if let Some(lease) = self.lease.shared_software() {
            // The picture already lives behind an `Arc`, so sharing it costs a
            // refcount. Neither the pixels nor the budget are charged twice:
            // this copy allocates no bytes, and the lease it came from keeps
            // the buffer accounted until the last share drops.
            return Ok(Self {
                lease,
                _budget: budgets
                    .decode()
                    .try_acquire(0)
                    .map_err(DecodeError::Budget)?,
            });
        }
        let lease = FrameLease::from_software(descriptor, pixels.to_vec())?;
        Ok(Self {
            lease,
            _budget: budget,
        })
    }
}

/// Interleaved stereo F32 audio at 48 kHz.
#[derive(Debug)]
pub struct AudioChunk {
    timestamp: RationalTime,
    samples: Vec<f32>,
    _budget: BudgetLease,
}

/// Opaque, runtime-only seekable media access backed by an already-open file
/// descriptor. FFmpeg reads it directly through custom AVIO; no inode is
/// reopened and the source URI is never mapped to a filesystem path.
#[cfg(unix)]
#[derive(Clone)]
pub struct SeekableMediaIoCapability {
    pub(super) file: Arc<File>,
    pub(super) length: i64,
}

#[cfg(unix)]
impl SeekableMediaIoCapability {
    /// Takes ownership of an open descriptor after confirming it supports seek.
    /// Android SAF adapters should pass a duplicated descriptor so this value
    /// owns its lifetime independently of the provider callback.
    pub fn from_file(mut file: File) -> Result<Self, io::Error> {
        use io::{Seek, SeekFrom};

        let position = file.stream_position()?;
        let length = i64::try_from(file.seek(SeekFrom::End(0))?).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "seekable source length exceeds i64",
            )
        })?;
        file.seek(SeekFrom::Start(position))?;
        Ok(Self {
            file: Arc::new(file),
            length,
        })
    }

    pub const fn len(&self) -> u64 {
        self.length as u64
    }

    pub const fn is_empty(&self) -> bool {
        self.length == 0
    }
}

impl AudioChunk {
    pub const fn timestamp(&self) -> RationalTime {
        self.timestamp
    }

    pub const fn sample_rate(&self) -> u32 {
        OUTPUT_AUDIO_RATE
    }

    pub const fn channels(&self) -> usize {
        OUTPUT_AUDIO_CHANNELS
    }

    pub fn samples(&self) -> &[f32] {
        &self.samples
    }

    /// Borrows the decoded samples so a clip-owned stage such as its noise gate
    /// can adjust them in place instead of copying the block.
    pub fn samples_mut(&mut self) -> &mut [f32] {
        &mut self.samples
    }

    pub fn sample_frames(&self) -> usize {
        self.samples.len() / OUTPUT_AUDIO_CHANNELS
    }
}

/// A persistent audio decode session kept open across sequential preview blocks.
pub struct AudioDecodeSession {
    input: MediaInput,
    stream_index: usize,
    time_base: TimestampBase,
    decoder: codec::decoder::Audio,
    source_format: Sample,
    source_layout: ChannelLayout<'static>,
    source_rate: u32,
    preroll: RationalTime,
}

// SAFETY: `AudioDecodeSession` exclusively owns its FFmpeg format/decoder
// contexts. Those C contexts are safe to move to another thread; they are never
// accessed concurrently because the preview pool wraps the session in a Mutex.
unsafe impl Send for AudioDecodeSession {}

impl AudioDecodeSession {
    /// Decodes one requested range using the already-open demuxer and decoder.
    pub fn decode_audio(
        &mut self,
        snapshot: RenderSnapshot,
        queue: &SnapshotQueue<AudioChunk>,
        cancellation: &or_runtime::CancellationToken,
        budgets: &RuntimeBudgets,
    ) -> Result<usize, DecodeError> {
        check_request(snapshot, queue, cancellation)?;
        let range = snapshot.requested_range();
        validate_range(range)?;
        let seek_start = range
            .start()
            .checked_sub(self.preroll)
            .map_err(DecodeError::Time)?;
        self.decoder.flush();
        seek_to_time(
            &mut self.input,
            self.stream_index,
            seek_start,
            self.time_base,
        )?;
        let mut resampler = resampling::Context::get2(
            self.source_format,
            self.source_layout.clone(),
            self.source_rate,
            Sample::F32(Type::Packed),
            ChannelLayout::STEREO,
            OUTPUT_AUDIO_RATE,
        )
        .map_err(DecodeError::Ffmpeg)?;
        let job = DecodeJob {
            snapshot,
            range,
            queue,
            cancellation,
            budgets,
        };
        let mut emitted = 0;
        let mut audio_cursor = None;
        let stream_index = self.stream_index;
        let time_base = self.time_base;
        let decoder = &mut self.decoder;
        let input = &mut self.input;
        for packet in input.packets() {
            check_request(snapshot, job.queue, job.cancellation)?;
            let (_, packet) = packet.map_err(DecodeError::Ffmpeg)?;
            if packet.stream() != stream_index {
                continue;
            }
            decoder.send_packet(&packet).map_err(DecodeError::Ffmpeg)?;
            if drain_audio(
                decoder,
                &mut resampler,
                time_base,
                &job,
                &mut audio_cursor,
                &mut emitted,
            )? {
                break;
            }
        }
        if range.duration().is_zero() {
            return Ok(emitted);
        }
        decoder.send_eof().map_err(DecodeError::Ffmpeg)?;
        let _ = drain_audio(
            decoder,
            &mut resampler,
            time_base,
            &job,
            &mut audio_cursor,
            &mut emitted,
        )?;
        loop {
            check_request(snapshot, queue, cancellation)?;
            if pending_output_samples(&resampler)? == 0 {
                break;
            }
            let mut output = resample_output(&resampler, 0)?;
            resampler.flush(&mut output).map_err(DecodeError::Ffmpeg)?;
            if output.samples() == 0 {
                break;
            }
            let timestamp = audio_cursor.unwrap_or(range.start());
            if emit_audio_frame(&output, timestamp, &job, &mut audio_cursor, &mut emitted)? {
                break;
            }
        }
        Ok(emitted)
    }
}

/// FFmpeg-backed software demux and decode for local files or owned seekable I/O.
#[derive(Clone)]
pub struct SoftwareMediaDecoder {
    path: PathBuf,
    #[cfg(unix)]
    _media_io: Option<SeekableMediaIoCapability>,
    budgets: RuntimeBudgets,
    /// Explicit frame-threading count for video decoders this value opens, or
    /// `None` for FFmpeg's automatic count (the export default).
    video_threads: Option<usize>,
}

// Field order closes the format context before its custom AVIO owner.
struct MediaInput {
    input: format::context::Input,
    #[cfg(unix)]
    _io: Option<crate::seekable_io::CapabilityIo>,
}
impl std::ops::Deref for MediaInput {
    type Target = format::context::Input;
    fn deref(&self) -> &Self::Target {
        &self.input
    }
}
impl std::ops::DerefMut for MediaInput {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.input
    }
}

fn is_still_image_format(name: &str) -> bool {
    name.split(',').map(str::trim).any(|format| {
        matches!(
            format,
            "image2"
                | "image2pipe"
                | "jpeg_pipe"
                | "png_pipe"
                | "webp_pipe"
                | "tiff_pipe"
                | "exr_pipe"
        )
    })
}

impl SoftwareMediaDecoder {
    pub fn new(source: &MediaSourceRef, budgets: RuntimeBudgets) -> Result<Self, DecodeError> {
        ffmpeg::init().map_err(DecodeError::Ffmpeg)?;
        Ok(Self {
            path: source.to_file_path().map_err(DecodeError::SourceUri)?,
            #[cfg(unix)]
            _media_io: None,
            budgets,
            video_threads: None,
        })
    }

    /// Selects an explicit frame-threading count for video decoders opened from
    /// this value. Playback sessions use fewer threads than a full export: a
    /// frame-threaded decoder keeps one picture per thread, so sixteen threads
    /// per cached session cost hundreds of megabytes for no preview gain.
    pub fn with_video_threading(mut self, threads: Option<usize>) -> Self {
        self.video_threads = threads;
        self
    }

    /// Creates a decoder from transient seekable provider I/O without
    /// materializing the media into an app-private file.
    #[cfg(unix)]
    pub fn new_with_seekable_io(
        capability: SeekableMediaIoCapability,
        budgets: RuntimeBudgets,
    ) -> Result<Self, DecodeError> {
        ffmpeg::init().map_err(DecodeError::Ffmpeg)?;
        Ok(Self {
            path: PathBuf::new(),
            _media_io: Some(capability),
            budgets,
            video_threads: None,
        })
    }

    fn open_input(
        &self,
        cancellation: &or_runtime::CancellationToken,
    ) -> Result<MediaInput, DecodeError> {
        #[cfg(not(unix))]
        let _ = cancellation;
        #[cfg(unix)]
        if let Some(capability) = &self._media_io {
            let (input, io) = crate::seekable_io::CapabilityIo::open(
                Arc::clone(&capability.file),
                capability.length,
                cancellation,
            )
            .map_err(|error| {
                if cancellation.is_cancelled() {
                    DecodeError::Cancelled
                } else {
                    DecodeError::Ffmpeg(error)
                }
            })?;
            return Ok(MediaInput {
                input,
                _io: Some(io),
            });
        }
        // A file this host does not have is a different answer from a file the
        // demuxer refused, and the surfaces act on the difference. Asked before
        // opening, because FFmpeg reports both as an operation failure.
        if !self.path.exists() {
            return Err(DecodeError::SourceMissing);
        }
        Ok(MediaInput {
            input: format::input(&self.path).map_err(DecodeError::Ffmpeg)?,
            #[cfg(unix)]
            _io: None,
        })
    }

    /// Opens one bounded demux/decode session for sequential preview requests.
    pub fn open_video_session(
        &self,
        cancellation: &or_runtime::CancellationToken,
    ) -> Result<VideoDecodeSession, DecodeError> {
        self.open_video_session_with_output(DecodeOutput::Rgba, cancellation)
    }

    /// Opens one bounded demux/decode session that produces `output` frames.
    pub fn open_video_session_with_output(
        &self,
        output: DecodeOutput,
        cancellation: &or_runtime::CancellationToken,
    ) -> Result<VideoDecodeSession, DecodeError> {
        if cancellation.is_cancelled() {
            return Err(DecodeError::Cancelled);
        }
        let input = self.open_input(cancellation)?;
        let still_image = is_still_image_format(input.format().name());
        let (stream_index, time_base, frame_rate, context, display_rotation) = {
            let stream = input
                .streams()
                .best(ffmpeg::media::Type::Video)
                .ok_or(DecodeError::MissingVideoStream)?;
            let parameters = stream.parameters();
            let display_rotation = stream_display_rotation(&parameters)?;
            let context = codec::context::Context::from_parameters(parameters)
                .map_err(DecodeError::Ffmpeg)?;
            (
                stream.index(),
                TimestampBase::new(stream.time_base(), stream.start_time())?,
                stream_frame_rate(&stream),
                context,
                display_rotation,
            )
        };
        let threads = if still_image {
            None
        } else {
            self.video_threads
        };
        let decoder = open_video_decoder(context, threads)?;
        let thread_bytes = decoder_thread_buffer_bytes(&decoder, still_image);
        let thread_buffer_budget = if thread_bytes == 0 {
            None
        } else {
            // A decoder that cannot fit is still opened: refusing playback over
            // an accounting estimate would turn a memory limit into a broken
            // preview. The caller evicts idle sessions until the new one fits;
            // the lease (when granted) releases the bytes on drop.
            self.budgets.decode().try_acquire_bytes(thread_bytes).ok()
        };
        Ok(VideoDecodeSession {
            input,
            decoder,
            thread_buffer_bytes: thread_bytes,
            _thread_buffer_budget: thread_buffer_budget,
            output,
            stream_index,
            time_base,
            frame_rate,
            seek_walk_frames: None,
            display_rotation,
            still_image,
            budgets: self.budgets.clone(),
            scaler: None,
            previous_frame: None,
            next_frame: None,
            last_request: None,
            sent_eof: false,
            ended: false,
            metrics: VideoDecodeSessionMetrics::default(),
        })
    }

    /// Seeks and decodes the first video stream into packed RGBA software frames.
    /// A zero-duration snapshot returns the first frame at or after its time.
    pub fn decode_video(
        &self,
        snapshot: RenderSnapshot,
        queue: &SnapshotQueue<VideoFrame>,
        cancellation: &or_runtime::CancellationToken,
    ) -> Result<usize, DecodeError> {
        check_request(snapshot, queue, cancellation)?;
        let requested_range = snapshot.requested_range();
        validate_range(requested_range)?;
        let mut input = self.open_input(cancellation)?;
        let still_image = is_still_image_format(input.format().name());
        let range = if still_image {
            TimeRange::new(RationalTime::ZERO, requested_range.duration())
                .map_err(DecodeError::Time)?
        } else {
            requested_range
        };
        let (stream_index, time_base, context, display_rotation) = {
            let stream = input
                .streams()
                .best(ffmpeg::media::Type::Video)
                .ok_or(DecodeError::MissingVideoStream)?;
            let parameters = stream.parameters();
            let display_rotation = stream_display_rotation(&parameters)?;
            let context = codec::context::Context::from_parameters(parameters)
                .map_err(DecodeError::Ffmpeg)?;
            (
                stream.index(),
                TimestampBase::new(stream.time_base(), stream.start_time())?,
                context,
                display_rotation,
            )
        };
        let mut decoder = open_video_decoder(
            context,
            if still_image {
                None
            } else {
                self.video_threads
            },
        )?;
        if !still_image {
            seek_to_range(&mut input, stream_index, range, time_base)?;
        }

        let job = DecodeJob {
            snapshot,
            range,
            queue,
            cancellation,
            budgets: &self.budgets,
        };
        let mut scaler: ScalerCache = None;
        let mut emitted = 0;
        for packet in input.packets() {
            check_request(snapshot, job.queue, job.cancellation)?;
            let (_, packet) = packet.map_err(DecodeError::Ffmpeg)?;
            if packet.stream() != stream_index {
                continue;
            }
            decoder.send_packet(&packet).map_err(DecodeError::Ffmpeg)?;
            if drain_video(
                &mut decoder,
                &mut scaler,
                display_rotation,
                time_base,
                &job,
                &mut emitted,
            )? {
                return Ok(emitted);
            }
        }

        decoder.send_eof().map_err(DecodeError::Ffmpeg)?;
        drain_video(
            &mut decoder,
            &mut scaler,
            display_rotation,
            time_base,
            &job,
            &mut emitted,
        )?;
        Ok(emitted)
    }

    /// Decodes the source frame with the greatest presentation timestamp at or
    /// before `source_time`, falling forward to the first frame when seeking
    /// before a stream's first timestamp.
    pub fn decode_video_frame_at(
        &self,
        source_time: RationalTime,
        cancellation: &or_runtime::CancellationToken,
    ) -> Result<Option<VideoFrame>, DecodeError> {
        if cancellation.is_cancelled() {
            return Err(DecodeError::Cancelled);
        }
        let range = TimeRange::new(source_time, RationalTime::ZERO).map_err(DecodeError::Time)?;
        validate_range(range)?;
        let mut input = self.open_input(cancellation)?;
        let still_image = is_still_image_format(input.format().name());
        let (stream_index, time_base, context, display_rotation) = {
            let stream = input
                .streams()
                .best(ffmpeg::media::Type::Video)
                .ok_or(DecodeError::MissingVideoStream)?;
            let parameters = stream.parameters();
            let display_rotation = stream_display_rotation(&parameters)?;
            let context = codec::context::Context::from_parameters(parameters)
                .map_err(DecodeError::Ffmpeg)?;
            (
                stream.index(),
                TimestampBase::new(stream.time_base(), stream.start_time())?,
                context,
                display_rotation,
            )
        };
        let mut decoder = open_video_decoder(
            context,
            if still_image {
                None
            } else {
                self.video_threads
            },
        )?;
        let presentation = VideoStreamPresentation {
            time_base,
            display_rotation,
        };
        let target = if still_image {
            RationalTime::ZERO
        } else {
            source_time
        };
        if !still_image {
            seek_to_range(&mut input, stream_index, range, time_base)?;
        }
        let mut scaler = None;
        let mut candidate = None;
        for packet in input.packets() {
            if cancellation.is_cancelled() {
                return Err(DecodeError::Cancelled);
            }
            let (_, packet) = packet.map_err(DecodeError::Ffmpeg)?;
            if packet.stream() != stream_index {
                continue;
            }
            decoder.send_packet(&packet).map_err(DecodeError::Ffmpeg)?;
            if drain_video_frame_at(
                &mut decoder,
                &mut scaler,
                presentation,
                target,
                &self.budgets,
                cancellation,
                &mut candidate,
            )? {
                return Ok(candidate);
            }
        }

        decoder.send_eof().map_err(DecodeError::Ffmpeg)?;
        drain_video_frame_at(
            &mut decoder,
            &mut scaler,
            presentation,
            target,
            &self.budgets,
            cancellation,
            &mut candidate,
        )?;
        Ok(candidate)
    }

    /// Opens one persistent audio decoder session for sequential preview requests.
    ///
    /// The container, demuxer and FFmpeg audio decoder stay open across calls, so
    /// a long timeline that outgrows the PCM RAM cache no longer reopens the file
    /// for every 250 ms block. Each requested range still flushes/seeks with the
    /// same preroll history so the produced PCM is bit-identical to the one-shot
    /// decode path.
    pub fn open_audio_session(
        &self,
        cancellation: &or_runtime::CancellationToken,
    ) -> Result<AudioDecodeSession, DecodeError> {
        let input = self.open_input(cancellation)?;
        let (stream_index, time_base, context, preroll_samples) = {
            let stream = input
                .streams()
                .best(ffmpeg::media::Type::Audio)
                .ok_or(DecodeError::MissingAudioStream)?;
            let parameters = stream.parameters();
            let preroll = parameters.initial_padding().max(parameters.seek_preroll());
            let context = codec::context::Context::from_parameters(parameters)
                .map_err(DecodeError::Ffmpeg)?;
            (
                stream.index(),
                TimestampBase::new(stream.time_base(), stream.start_time())?,
                context,
                preroll,
            )
        };
        let decoder = context.decoder().audio().map_err(DecodeError::Ffmpeg)?;
        if decoder.rate() == 0 {
            return Err(DecodeError::InvalidAudioRate);
        }
        let history_samples = decoder.frame_size().max(1).saturating_mul(2);
        let preroll_samples = preroll_samples.max(history_samples);
        let mut source_layout = decoder.ch_layout().clone();
        if source_layout.mask().is_none() {
            source_layout = ChannelLayout::default_for_channels(source_layout.channels().max(1));
        }
        if source_layout.mask().is_none() {
            return Err(DecodeError::InvalidAudioFrame);
        }
        let source_format = decoder.format();
        let source_rate = decoder.rate();
        let source_layout = ChannelLayout::from(source_layout.into_owned());
        let preroll = RationalTime::new(i64::from(preroll_samples), source_rate)
            .map_err(DecodeError::Time)?;
        Ok(AudioDecodeSession {
            input,
            stream_index,
            time_base,
            decoder,
            source_format,
            source_layout,
            source_rate,
            preroll,
        })
    }

    /// Seeks and decodes the first audio stream, converting it to bounded,
    /// interleaved stereo F32 audio at 48 kHz.
    pub fn decode_audio(
        &self,
        snapshot: RenderSnapshot,
        queue: &SnapshotQueue<AudioChunk>,
        cancellation: &or_runtime::CancellationToken,
    ) -> Result<usize, DecodeError> {
        check_request(snapshot, queue, cancellation)?;
        let range = snapshot.requested_range();
        validate_range(range)?;
        let mut input = self.open_input(cancellation)?;
        let (stream_index, time_base, context, preroll_samples) = {
            let stream = input
                .streams()
                .best(ffmpeg::media::Type::Audio)
                .ok_or(DecodeError::MissingAudioStream)?;
            let parameters = stream.parameters();
            let preroll = parameters.initial_padding().max(parameters.seek_preroll());
            let context = codec::context::Context::from_parameters(parameters)
                .map_err(DecodeError::Ffmpeg)?;
            (
                stream.index(),
                TimestampBase::new(stream.time_base(), stream.start_time())?,
                context,
                preroll,
            )
        };
        let mut decoder = context.decoder().audio().map_err(DecodeError::Ffmpeg)?;
        if decoder.rate() == 0 {
            return Err(DecodeError::InvalidAudioRate);
        }
        // A decoder that starts mid-stream cannot produce a correct first frame
        // from the container's declared priming alone: a codec frame's output
        // depends on the frame before it (AAC's windowed overlap-add, an MP3 bit
        // reservoir, the resampler's own filter history), and a track often
        // declares no priming at all — the AAC track of an MP4 reports
        // `initial_padding` 0. Without that history every decoded window starts
        // with the wrong waveform: a click at each block boundary, and a seeked
        // decode that disagrees with a continuous one by up to a tenth of full
        // scale. One codec frame of lead-in is enough for the codec, and two a
        // safety margin for a filter that needs the frame before that.
        let history_samples = decoder.frame_size().max(1).saturating_mul(2);
        let preroll_samples = preroll_samples.max(history_samples);
        let mut source_layout = decoder.ch_layout().clone();
        if source_layout.mask().is_none() {
            source_layout = ChannelLayout::default_for_channels(source_layout.channels().max(1));
        }
        if source_layout.mask().is_none() {
            return Err(DecodeError::InvalidAudioFrame);
        }
        let mut resampler = resampling::Context::get2(
            decoder.format(),
            source_layout,
            decoder.rate(),
            Sample::F32(Type::Packed),
            ChannelLayout::STEREO,
            OUTPUT_AUDIO_RATE,
        )
        .map_err(DecodeError::Ffmpeg)?;
        let preroll = RationalTime::new(i64::from(preroll_samples), decoder.rate())
            .map_err(DecodeError::Time)?;
        let seek_start = range
            .start()
            .checked_sub(preroll)
            .map_err(DecodeError::Time)?;
        seek_to_time(&mut input, stream_index, seek_start, time_base)?;

        let job = DecodeJob {
            snapshot,
            range,
            queue,
            cancellation,
            budgets: &self.budgets,
        };
        let mut emitted = 0;
        let mut audio_cursor = None;
        for packet in input.packets() {
            check_request(snapshot, job.queue, job.cancellation)?;
            let (_, packet) = packet.map_err(DecodeError::Ffmpeg)?;
            if packet.stream() != stream_index {
                continue;
            }
            decoder.send_packet(&packet).map_err(DecodeError::Ffmpeg)?;
            if drain_audio(
                &mut decoder,
                &mut resampler,
                time_base,
                &job,
                &mut audio_cursor,
                &mut emitted,
            )? {
                break;
            }
        }

        if range.duration().is_zero() {
            return Ok(emitted);
        }
        decoder.send_eof().map_err(DecodeError::Ffmpeg)?;
        let _ = drain_audio(
            &mut decoder,
            &mut resampler,
            time_base,
            &job,
            &mut audio_cursor,
            &mut emitted,
        )?;
        loop {
            check_request(snapshot, queue, cancellation)?;
            if pending_output_samples(&resampler)? == 0 {
                break;
            }
            let mut output = resample_output(&resampler, 0)?;
            resampler.flush(&mut output).map_err(DecodeError::Ffmpeg)?;
            if output.samples() == 0 {
                break;
            }
            let timestamp = audio_cursor.unwrap_or(range.start());
            if emit_audio_frame(&output, timestamp, &job, &mut audio_cursor, &mut emitted)? {
                break;
            }
        }
        Ok(emitted)
    }

    /// Streams timeline-aligned source audio to mono 16 kHz PCM WAV for an
    /// isolated local transcription provider. Positive stream starts and
    /// forward timestamp gaps become silence; material timestamp overlaps fail.
    /// `writer` must be an empty stream at offset zero.
    /// Write to a private temporary file and discard it on error; output is
    /// bounded by `max_duration_ms` and four hours.
    pub fn write_transcription_wav<W: Write + Seek>(
        &self,
        writer: &mut W,
        max_duration_ms: u64,
        cancellation: &or_runtime::CancellationToken,
    ) -> Result<u64, DecodeError> {
        if cancellation.is_cancelled() {
            return Err(DecodeError::Cancelled);
        }
        if max_duration_ms == 0 || max_duration_ms > MAX_TRANSCRIPTION_AUDIO_DURATION_MS {
            return Err(DecodeError::InvalidTranscriptionDuration);
        }
        let max_sample_frames = max_duration_ms
            .checked_mul(u64::from(TRANSCRIPTION_AUDIO_RATE) / 1_000)
            .ok_or(DecodeError::TranscriptionAudioTooLarge)?;
        if max_sample_frames
            .checked_mul(2)
            .and_then(|bytes| bytes.checked_add(44))
            .is_none_or(|bytes| bytes > MAX_TRANSCRIPTION_WAV_BYTES)
        {
            return Err(DecodeError::TranscriptionAudioTooLarge);
        }
        let position = writer.stream_position().map_err(DecodeError::Io)?;
        let length = writer.seek(SeekFrom::End(0)).map_err(DecodeError::Io)?;
        if position != 0 || length != 0 {
            return Err(DecodeError::InvalidTranscriptionWavDestination);
        }
        writer.seek(SeekFrom::Start(0)).map_err(DecodeError::Io)?;

        write_pcm_wav_header(writer)?;
        let mut input = self.open_input(cancellation)?;
        let (stream_index, time_base, media_start, context) = {
            // SAFETY: `input` is an open `AVFormatContext` owned by this scope
            // and no other reference to it is taken here, so reading the
            // `start_time` field of the live context cannot observe freed
            // memory. The field is a plain `i64`; the borrow ends with the copy.
            let media_start = unsafe { (*input.as_ptr()).start_time };
            let media_start = if media_start == ffmpeg::ffi::AV_NOPTS_VALUE {
                RationalTime::ZERO
            } else {
                RationalTime::new(media_start, ffmpeg::ffi::AV_TIME_BASE as u32)
                    .map_err(DecodeError::Time)?
            };
            let stream = input
                .streams()
                .best(ffmpeg::media::Type::Audio)
                .ok_or(DecodeError::MissingAudioStream)?;
            (
                stream.index(),
                // Keep stream PTS relative to the media timeline. Normalizing
                // to stream.start_time would move late-starting audio to zero.
                TimestampBase::new(stream.time_base(), 0)?,
                media_start,
                codec::context::Context::from_parameters(stream.parameters())
                    .map_err(DecodeError::Ffmpeg)?,
            )
        };
        let mut decoder = context.decoder().audio().map_err(DecodeError::Ffmpeg)?;
        if decoder.rate() == 0 {
            return Err(DecodeError::InvalidAudioRate);
        }
        let source_rate = decoder.rate();
        let mut source_layout = decoder.ch_layout().clone();
        if source_layout.mask().is_none() {
            source_layout = ChannelLayout::default_for_channels(source_layout.channels().max(1));
        }
        if source_layout.mask().is_none() {
            return Err(DecodeError::InvalidAudioFrame);
        }
        let mut resampler = resampling::Context::get2(
            decoder.format(),
            source_layout,
            decoder.rate(),
            Sample::I16(Type::Packed),
            ChannelLayout::MONO,
            TRANSCRIPTION_AUDIO_RATE,
        )
        .map_err(DecodeError::Ffmpeg)?;
        let mut progress = TranscriptionAudioProgress {
            sample_frames: 0,
            max_sample_frames,
            source_end: None,
        };
        let timeline = TranscriptionAudioTimeline {
            time_base,
            media_start,
            source_rate,
        };
        for packet in input.packets() {
            if cancellation.is_cancelled() {
                return Err(DecodeError::Cancelled);
            }
            let (_, packet) = packet.map_err(DecodeError::Ffmpeg)?;
            if packet.stream() != stream_index {
                continue;
            }
            decoder.send_packet(&packet).map_err(DecodeError::Ffmpeg)?;
            drain_transcription_audio(
                &mut decoder,
                &mut resampler,
                writer,
                timeline,
                &mut progress,
                cancellation,
            )?;
        }
        decoder.send_eof().map_err(DecodeError::Ffmpeg)?;
        drain_transcription_audio(
            &mut decoder,
            &mut resampler,
            writer,
            timeline,
            &mut progress,
            cancellation,
        )?;
        flush_transcription_resampler(
            &mut resampler,
            writer,
            &mut progress.sample_frames,
            progress.max_sample_frames,
            cancellation,
        )?;
        finish_pcm_wav(writer, progress.sample_frames)?;
        Ok(progress.sample_frames)
    }
}

#[derive(Clone, Copy)]
struct TranscriptionAudioTimeline {
    time_base: TimestampBase,
    media_start: RationalTime,
    source_rate: u32,
}

struct TranscriptionAudioProgress {
    sample_frames: u64,
    max_sample_frames: u64,
    source_end: Option<RationalTime>,
}

fn drain_transcription_audio<W: Write + Seek>(
    decoder: &mut codec::decoder::Audio,
    resampler: &mut resampling::Context,
    writer: &mut W,
    timeline: TranscriptionAudioTimeline,
    progress: &mut TranscriptionAudioProgress,
    cancellation: &or_runtime::CancellationToken,
) -> Result<(), DecodeError> {
    loop {
        if cancellation.is_cancelled() {
            return Err(DecodeError::Cancelled);
        }
        let mut decoded = frame::Audio::empty();
        match decoder.receive_frame(&mut decoded) {
            Ok(()) => {
                if decoded.samples() > MAX_AUDIO_INPUT_SAMPLES {
                    return Err(DecodeError::AudioFrameTooLarge);
                }
                let timestamp = decoded
                    .timestamp()
                    .ok_or(DecodeError::MissingTimestamp)
                    .and_then(|pts| timeline.time_base.to_time(pts))?
                    .checked_sub(timeline.media_start)
                    .map_err(DecodeError::Time)?;
                if let Some(end) = progress.source_end {
                    // Container time bases may quantize adjacent packet times
                    // apart by one tick. Treat that as rounding, not a real gap.
                    let tolerance = RationalTime::from_units(1, timeline.time_base.rate)
                        .map_err(DecodeError::Time)?;
                    if transcription_timestamp_is_gap(timestamp, end, tolerance)? {
                        flush_transcription_resampler(
                            resampler,
                            writer,
                            &mut progress.sample_frames,
                            progress.max_sample_frames,
                            cancellation,
                        )?;
                        write_transcription_silence_until(
                            writer,
                            &mut progress.sample_frames,
                            timestamp,
                            progress.max_sample_frames,
                            cancellation,
                        )?;
                    }
                } else {
                    write_transcription_silence_until(
                        writer,
                        &mut progress.sample_frames,
                        timestamp,
                        progress.max_sample_frames,
                        cancellation,
                    )?;
                }
                let duration = RationalTime::new(
                    i64::try_from(decoded.samples()).map_err(|_| DecodeError::TimestampOverflow)?,
                    timeline.source_rate,
                )
                .map_err(DecodeError::Time)?;
                let frame_end = timestamp.checked_add(duration).map_err(DecodeError::Time)?;
                progress.source_end = Some(
                    progress
                        .source_end
                        .map_or(frame_end, |end| end.max(frame_end)),
                );
                if decoded.ch_layout().mask().is_none() {
                    let channels = decoded.ch_layout().channels().max(1);
                    decoded.set_ch_layout(ChannelLayout::default_for_channels(channels));
                }
                let mut output = transcription_resample_output(resampler, decoded.samples())?;
                resampler
                    .run(&decoded, &mut output)
                    .map_err(DecodeError::Ffmpeg)?;
                write_transcription_samples(
                    &output,
                    writer,
                    &mut progress.sample_frames,
                    progress.max_sample_frames,
                    cancellation,
                )?;
            }
            Err(FfmpegError::Eof) => return Ok(()),
            Err(error) if is_again(error) => return Ok(()),
            Err(error) => return Err(DecodeError::Ffmpeg(error)),
        }
    }
}

fn transcription_resample_output(
    resampler: &resampling::Context,
    input_samples: usize,
) -> Result<frame::Audio, DecodeError> {
    let input_rate = u128::from(resampler.input().rate);
    let output_rate = u128::from(TRANSCRIPTION_AUDIO_RATE);
    let converted = (input_samples as u128)
        .checked_mul(output_rate)
        .and_then(|samples| samples.checked_add(input_rate.saturating_sub(1)))
        .ok_or(DecodeError::AudioFrameTooLarge)?
        / input_rate;
    let delay = pending_output_samples_at(resampler, TRANSCRIPTION_AUDIO_RATE)? as u128;
    let capacity = converted
        .checked_add(delay)
        .and_then(|samples| samples.checked_add(32))
        .filter(|samples| samples * 2 <= MAX_TRANSCRIPTION_FRAME_BYTES)
        .and_then(|samples| usize::try_from(samples).ok())
        .ok_or(DecodeError::AudioFrameTooLarge)?;
    let mut output =
        frame::Audio::new(Sample::I16(Type::Packed), capacity, ChannelLayoutMask::MONO);
    output.set_rate(TRANSCRIPTION_AUDIO_RATE);
    Ok(output)
}

fn write_transcription_samples<W: Write + Seek>(
    output: &frame::Audio,
    writer: &mut W,
    sample_frames: &mut u64,
    max_sample_frames: u64,
    cancellation: &or_runtime::CancellationToken,
) -> Result<(), DecodeError> {
    if output.samples() == 0 {
        return Ok(());
    }
    if cancellation.is_cancelled() {
        return Err(DecodeError::Cancelled);
    }
    if output.format() != Sample::I16(Type::Packed)
        || output.ch_layout().channels() != 1
        || output.rate() != TRANSCRIPTION_AUDIO_RATE
    {
        return Err(DecodeError::InvalidAudioFrame);
    }
    let byte_len = output
        .samples()
        .checked_mul(2)
        .filter(|bytes| *bytes as u128 <= MAX_TRANSCRIPTION_FRAME_BYTES)
        .ok_or(DecodeError::AudioFrameTooLarge)?;
    let data = output.data(0);
    if data.len() < byte_len {
        return Err(DecodeError::InvalidAudioFrame);
    }
    let next_sample_frames = sample_frames
        .checked_add(output.samples() as u64)
        .filter(|frames| *frames <= max_sample_frames)
        .ok_or(DecodeError::TranscriptionAudioTooLarge)?;
    if cfg!(target_endian = "little") {
        writer
            .write_all(&data[..byte_len])
            .map_err(DecodeError::Io)?;
    } else {
        for sample in data[..byte_len].as_chunks::<2>().0 {
            writer
                .write_all(&i16::from_ne_bytes([sample[0], sample[1]]).to_le_bytes())
                .map_err(DecodeError::Io)?;
        }
    }
    *sample_frames = next_sample_frames;
    Ok(())
}

fn write_transcription_silence_until<W: Write + Seek>(
    writer: &mut W,
    sample_frames: &mut u64,
    timestamp: RationalTime,
    max_sample_frames: u64,
    cancellation: &or_runtime::CancellationToken,
) -> Result<(), DecodeError> {
    let target = transcription_sample_index_ceil(timestamp)?;
    let target = u64::try_from(target.max(0)).map_err(|_| DecodeError::TimestampOverflow)?;
    if target > *sample_frames {
        write_transcription_silence(
            writer,
            sample_frames,
            target - *sample_frames,
            max_sample_frames,
            cancellation,
        )?;
    }
    Ok(())
}

fn flush_transcription_resampler<W: Write + Seek>(
    resampler: &mut resampling::Context,
    writer: &mut W,
    sample_frames: &mut u64,
    max_sample_frames: u64,
    cancellation: &or_runtime::CancellationToken,
) -> Result<(), DecodeError> {
    while pending_output_samples_at(resampler, TRANSCRIPTION_AUDIO_RATE)? > 0 {
        if cancellation.is_cancelled() {
            return Err(DecodeError::Cancelled);
        }
        let mut output = transcription_resample_output(resampler, 0)?;
        resampler.flush(&mut output).map_err(DecodeError::Ffmpeg)?;
        if output.samples() == 0 {
            break;
        }
        write_transcription_samples(
            &output,
            writer,
            sample_frames,
            max_sample_frames,
            cancellation,
        )?;
    }
    Ok(())
}

fn transcription_sample_index_ceil(timestamp: RationalTime) -> Result<i64, DecodeError> {
    let numerator = i128::from(timestamp.numerator())
        .checked_mul(i128::from(TRANSCRIPTION_AUDIO_RATE))
        .ok_or(DecodeError::TimestampOverflow)?;
    let denominator = i128::from(timestamp.denominator());
    let mut samples = numerator.div_euclid(denominator);
    if numerator.rem_euclid(denominator) != 0 {
        samples = samples
            .checked_add(1)
            .ok_or(DecodeError::TimestampOverflow)?;
    }
    i64::try_from(samples).map_err(|_| DecodeError::TimestampOverflow)
}

fn transcription_timestamp_is_gap(
    timestamp: RationalTime,
    source_end: RationalTime,
    tolerance: RationalTime,
) -> Result<bool, DecodeError> {
    let contiguous_end = source_end
        .checked_add(tolerance)
        .map_err(DecodeError::Time)?;
    if timestamp > contiguous_end {
        return Ok(true);
    }
    let contiguous_start = source_end
        .checked_sub(tolerance)
        .map_err(DecodeError::Time)?;
    if timestamp < contiguous_start {
        return Err(DecodeError::TranscriptionTimestampOverlap);
    }
    Ok(false)
}

fn write_transcription_silence<W: Write + Seek>(
    writer: &mut W,
    sample_frames: &mut u64,
    silence_frames: u64,
    max_sample_frames: u64,
    cancellation: &or_runtime::CancellationToken,
) -> Result<(), DecodeError> {
    let next_sample_frames = sample_frames
        .checked_add(silence_frames)
        .filter(|frames| *frames <= max_sample_frames)
        .ok_or(DecodeError::TranscriptionAudioTooLarge)?;
    const SILENCE: [u8; 8192] = [0; 8192];
    let mut remaining_bytes = silence_frames
        .checked_mul(2)
        .ok_or(DecodeError::TranscriptionAudioTooLarge)?;
    while remaining_bytes > 0 {
        if cancellation.is_cancelled() {
            return Err(DecodeError::Cancelled);
        }
        let count = usize::try_from(remaining_bytes.min(SILENCE.len() as u64))
            .map_err(|_| DecodeError::TranscriptionAudioTooLarge)?;
        writer
            .write_all(&SILENCE[..count])
            .map_err(DecodeError::Io)?;
        remaining_bytes -= count as u64;
    }
    *sample_frames = next_sample_frames;
    Ok(())
}

fn pending_output_samples_at(
    resampler: &resampling::Context,
    output_rate: u32,
) -> Result<usize, DecodeError> {
    // The wrapper's delay helper loses sub-second delay; query in output samples.
    //
    // SAFETY: `swr_get_delay` only reads the resampler's state; it does not
    // mutate or free it, and the `*mut` the FFI signature asks for is the same
    // pointer the context hands out. `resampler` is borrowed for this call, so
    // the context cannot be dropped while it runs, and `output_rate` is a
    // checked `u32` widened to `i64`.
    let delay =
        unsafe { ffmpeg::ffi::swr_get_delay(resampler.as_ptr() as *mut _, i64::from(output_rate)) };
    usize::try_from(delay).map_err(|_| DecodeError::AudioFrameTooLarge)
}

fn write_pcm_wav_header<W: Write>(writer: &mut W) -> Result<(), DecodeError> {
    writer
        .write_all(b"RIFF\0\0\0\0WAVEfmt ")
        .map_err(DecodeError::Io)?;
    writer
        .write_all(&16u32.to_le_bytes())
        .map_err(DecodeError::Io)?;
    writer
        .write_all(&1u16.to_le_bytes())
        .map_err(DecodeError::Io)?;
    writer
        .write_all(&1u16.to_le_bytes())
        .map_err(DecodeError::Io)?;
    writer
        .write_all(&TRANSCRIPTION_AUDIO_RATE.to_le_bytes())
        .map_err(DecodeError::Io)?;
    writer
        .write_all(&(TRANSCRIPTION_AUDIO_RATE * 2).to_le_bytes())
        .map_err(DecodeError::Io)?;
    writer
        .write_all(&2u16.to_le_bytes())
        .map_err(DecodeError::Io)?;
    writer
        .write_all(&16u16.to_le_bytes())
        .map_err(DecodeError::Io)?;
    writer.write_all(b"data\0\0\0\0").map_err(DecodeError::Io)
}

fn finish_pcm_wav<W: Write + Seek>(writer: &mut W, sample_frames: u64) -> Result<(), DecodeError> {
    let data_bytes = sample_frames
        .checked_mul(2)
        .filter(|bytes| *bytes <= u64::from(u32::MAX) - 36)
        .ok_or(DecodeError::TranscriptionAudioTooLarge)? as u32;
    writer.seek(SeekFrom::Start(4)).map_err(DecodeError::Io)?;
    writer
        .write_all(&(data_bytes + 36).to_le_bytes())
        .map_err(DecodeError::Io)?;
    writer.seek(SeekFrom::Start(40)).map_err(DecodeError::Io)?;
    writer
        .write_all(&data_bytes.to_le_bytes())
        .map_err(DecodeError::Io)?;
    writer.seek(SeekFrom::End(0)).map_err(DecodeError::Io)?;
    writer.flush().map_err(DecodeError::Io)
}

fn stream_display_rotation(
    parameters: &codec::ParametersRef<'_>,
) -> Result<DisplayRotation, DecodeError> {
    let parameters = parameters.as_ptr();
    // FFmpeg 8 stores stream-wide display transforms on AVCodecParameters.
    // Copy the small matrix while the stream-owned parameter object is borrowed.
    //
    // SAFETY: `parameters` comes from a live `ParametersRef`, which borrows the
    // stream that owns it, so the pointer is valid for the whole call. The
    // negative `nb_coded_side_data` check runs before the length is handed to
    // `av_packet_side_data_get`, that function only reads the array it is given,
    // and the returned pointer is checked for null before any dereference. The
    // six integers are copied out inside this block; nothing borrowed escapes.
    unsafe {
        let parameters = &*parameters;
        if parameters.nb_coded_side_data < 0 {
            return Err(DecodeError::InvalidDisplayMatrix);
        }
        let side_data = ffmpeg::ffi::av_packet_side_data_get(
            parameters.coded_side_data,
            parameters.nb_coded_side_data,
            ffmpeg::ffi::AVPacketSideDataType::DISPLAYMATRIX,
        );
        if side_data.is_null() {
            return Ok(DisplayRotation::None);
        }
        let side_data = &*side_data;
        let matrix_bytes = 9 * std::mem::size_of::<i32>();
        if side_data.data.is_null() || side_data.size < matrix_bytes {
            return Err(DecodeError::InvalidDisplayMatrix);
        }
        let matrix: [i32; 9] = std::array::from_fn(|index| {
            std::ptr::read_unaligned(
                side_data
                    .data
                    .add(index * std::mem::size_of::<i32>())
                    .cast(),
            )
        });
        DisplayRotation::from_degrees(ffmpeg::ffi::av_display_rotation_get(matrix.as_ptr()))
    }
}

/// Counters used to verify that playback reuses its demuxer and seeks only on
/// discontinuities.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct VideoDecodeSessionMetrics {
    pub seeks: u64,
    pub decoded_frames: u64,
}

/// How many frames a forward jump may decode before it seeks instead.
///
/// Measured on this host: a backward seek costs 42.8 ms on a sparse-GOP file and
/// 10.3 ms on a dense one, while a walked frame costs ~1.0 ms. A seek therefore
/// repays itself after 10–52 frames depending on how often the source puts down
/// a keyframe, and the video decoder cannot see that count.
///
/// So the decision is made twice, both times against this one number. When the
/// stream declares a frame rate, a jump spanning more than the limit in frames
/// seeks without decoding first, and wastes nothing. With no rate to reason
/// about, the session can only notice after the fact, and falls back to counting
/// the frames it has decoded — which wastes at most the limit's worth of work.
///
/// The number is a starting guess, not a constant verdict. A seek lands on the
/// keyframe at or before its target, so on a source that puts down one keyframe
/// per six seconds a seek still has to decode most of the span it was asked to
/// skip — measured on `long720_h264_aac.mp4` (one keyframe, 144 frames) at 122
/// frames for a five-second jump, against 119 for simply walking. The session
/// remembers what its last seek still had to walk and raises this limit by that
/// much, so a sparse source stops paying for seeks that save nothing while a
/// dense one keeps taking them.
const FORWARD_WALK_LIMIT: u64 = 12;

/// Stateful video decode for playback. It retains one preceding and one
/// lookahead frame; both count against the shared decode budget, along with
/// the picture buffers the FFmpeg frame-threaded decoder allocates itself.
pub struct VideoDecodeSession {
    input: MediaInput,
    decoder: codec::decoder::Video,
    /// Decode-budget lease charged for the FFmpeg decoder's own frame-thread
    /// picture buffers. A frame-threaded decoder keeps one picture per thread
    /// (plus its delay/ref pictures) outside every `VideoFrame` this crate
    /// allocates, so without this lease the budget only saw the output frames
    /// and 8+ sessions each holding 8 threads stayed far under a 256 MiB cap
    /// while the process used 1.4 GB of anonymous memory (measured
    /// 2026-12-28: 32 ffv1 + 8 h264 threads, anon 1.45 GB).
    thread_buffer_bytes: u64,
    _thread_buffer_budget: Option<BudgetLease>,
    output: DecodeOutput,
    stream_index: usize,
    time_base: TimestampBase,
    /// The stream's declared average frame rate, when it declares a usable one.
    ///
    /// Only used to decide whether a jump is long enough to be worth a seek: the
    /// break-even is a count of frames, and seconds become frames only through
    /// this. `None` falls back to the decoded-frame limit, which needs no rate.
    frame_rate: Option<RationalRate>,
    /// Frames the last corrective seek still had to decode to reach its target.
    ///
    /// `None` until a corrective seek has been measured. Added to the limit when
    /// deciding the next one, because a seek onto a distant keyframe can cost
    /// more than the walk it replaced.
    seek_walk_frames: Option<u64>,
    display_rotation: DisplayRotation,
    still_image: bool,
    budgets: RuntimeBudgets,
    scaler: ScalerCache,
    previous_frame: Option<VideoFrame>,
    next_frame: Option<VideoFrame>,
    last_request: Option<RationalTime>,
    sent_eof: bool,
    ended: bool,
    metrics: VideoDecodeSessionMetrics,
}

// SAFETY: FFmpeg's demux, decode, and scaling contexts are exclusively owned
// by this value and every operation requires `&mut self`. Moving those native
// contexts between threads does not expose concurrent access; the custom AVIO
// cursor is heap-owned and only called while this input context is mutably used.
unsafe impl Send for VideoDecodeSession {}

impl VideoDecodeSession {
    pub fn metrics(&self) -> VideoDecodeSessionMetrics {
        self.metrics
    }

    /// Bytes this session charged to the decode budget for FFmpeg's pooled
    /// frame-thread pictures.
    pub const fn thread_buffer_bytes(&self) -> u64 {
        self.thread_buffer_bytes
    }

    pub fn frame_at(
        &mut self,
        target: RationalTime,
        cancellation: &or_runtime::CancellationToken,
    ) -> Result<Option<VideoFrame>, DecodeError> {
        if cancellation.is_cancelled() {
            return Err(DecodeError::Cancelled);
        }
        let previous_request = self.last_request;
        let discontinuity = self.last_request.is_some_and(|previous| target < previous);
        if !self.still_image && (self.last_request.is_none() || discontinuity) {
            self.seek(target)?;
        }
        self.last_request = Some(target);

        while self
            .next_frame
            .as_ref()
            .is_some_and(|frame| frame.descriptor().timing().timestamp() <= target)
        {
            self.previous_frame = self.next_frame.take();
        }

        let mut decoded_before = self.metrics.decoded_frames;
        // At most one corrective seek per call: without the flag a target the
        // seek cannot reach would decode the limit, seek to the same keyframe,
        // and loop forever.
        let mut corrected = false;
        loop {
            if self
                .next_frame
                .as_ref()
                .is_some_and(|frame| frame.descriptor().timing().timestamp() > target)
                || self.ended
            {
                break;
            }
            if cancellation.is_cancelled() {
                return Err(DecodeError::Cancelled);
            }
            // A forward jump long enough that walking it costs more than a seek
            // is a scrub, not playback. The stream's own frame rate turns the
            // jump into a count of frames, which is the unit the limit and the
            // measurement are both in; with no rate to reason about, the count of
            // frames actually decoded stands in for it.
            // The limit grows by what the last seek still had to walk, so a
            // source whose keyframes are far apart stops paying for seeks that
            // save nothing.
            let limit = FORWARD_WALK_LIMIT.saturating_add(self.seek_walk_frames.unwrap_or(0));
            // With a declared rate the jump is judged ONCE, before any frame is
            // decoded, and that verdict is final: falling back to the decoded
            // count afterwards would override a decision the rate already made
            // correctly, which is how a five-second jump kept seeking on a
            // sparse source whose last seek had taught the limit to say "walk".
            let judged_by_rate = self.frame_rate.is_some() && previous_request.is_some();
            let long_jump = self
                .frame_rate
                .zip(previous_request)
                .is_some_and(|(rate, from)| {
                    let span = target.checked_sub(from).ok();
                    let frames = span.and_then(|span| rate.frame_index_ceil(span).ok());
                    frames.is_some_and(|frames| frames > limit)
                });
            if !self.still_image
                && !corrected
                && (long_jump
                    || (!judged_by_rate
                        && self.metrics.decoded_frames - decoded_before >= FORWARD_WALK_LIMIT))
            {
                corrected = true;
                self.seek(target)?;
                decoded_before = self.metrics.decoded_frames;
                continue;
            }
            let mut decoded = VideoFrameBuffer::empty();
            match self.decoder.receive_frame(&mut decoded) {
                Ok(()) => {
                    let timestamp = decoded
                        .timestamp()
                        .ok_or(DecodeError::MissingTimestamp)
                        .and_then(|pts| self.time_base.to_time(pts))?;
                    let frame = make_video_frame(
                        &decoded,
                        timestamp,
                        self.display_rotation,
                        self.output,
                        &mut self.scaler,
                        &self.budgets,
                    )?;
                    self.metrics.decoded_frames = self.metrics.decoded_frames.saturating_add(1);
                    if timestamp <= target {
                        self.previous_frame = Some(frame);
                    } else {
                        self.next_frame = Some(frame);
                    }
                }
                Err(FfmpegError::Eof) => self.ended = true,
                Err(error) if is_again(error) => self.read_packet(cancellation)?,
                Err(error) => return Err(DecodeError::Ffmpeg(error)),
            }
        }

        if corrected {
            // What the seek still had to decode, which is what it saved nothing
            // on. Overwritten rather than averaged: the next jump is a new
            // question, and the most recent seek is the best answer to it.
            self.seek_walk_frames = Some(self.metrics.decoded_frames - decoded_before);
        }
        self.previous_frame
            .as_ref()
            .or(self.next_frame.as_ref())
            .map(|frame| frame.duplicate(&self.budgets))
            .transpose()
    }

    fn seek(&mut self, target: RationalTime) -> Result<(), DecodeError> {
        let range = TimeRange::new(target, RationalTime::ZERO).map_err(DecodeError::Time)?;
        seek_to_range(&mut self.input, self.stream_index, range, self.time_base)?;
        self.decoder.flush();
        self.scaler = None;
        self.previous_frame = None;
        self.next_frame = None;
        self.sent_eof = false;
        self.ended = false;
        self.metrics.seeks = self.metrics.seeks.saturating_add(1);
        Ok(())
    }

    fn read_packet(
        &mut self,
        cancellation: &or_runtime::CancellationToken,
    ) -> Result<(), DecodeError> {
        loop {
            if cancellation.is_cancelled() {
                return Err(DecodeError::Cancelled);
            }
            if self.sent_eof {
                self.ended = true;
                return Ok(());
            }
            let mut packet = ffmpeg::Packet::empty();
            match packet.read(&mut self.input) {
                Ok(()) if packet.stream() == self.stream_index => {
                    self.decoder
                        .send_packet(&packet)
                        .map_err(DecodeError::Ffmpeg)?;
                    return Ok(());
                }
                Ok(()) => continue,
                Err(FfmpegError::Eof) => {
                    self.decoder.send_eof().map_err(DecodeError::Ffmpeg)?;
                    self.sent_eof = true;
                    return Ok(());
                }
                Err(error) if is_again(error) => continue,
                Err(error) => return Err(DecodeError::Ffmpeg(error)),
            }
        }
    }
}

fn check_request<T>(
    snapshot: RenderSnapshot,
    queue: &SnapshotQueue<T>,
    cancellation: &or_runtime::CancellationToken,
) -> Result<(), DecodeError> {
    if cancellation.is_cancelled() {
        return Err(DecodeError::Cancelled);
    }
    if !queue.is_current(snapshot) {
        return Err(DecodeError::StaleSnapshot);
    }
    Ok(())
}

fn seek_to_range(
    input: &mut format::context::Input,
    stream_index: usize,
    range: TimeRange,
    time_base: TimestampBase,
) -> Result<(), DecodeError> {
    let relative_start = if range.start().is_negative() {
        RationalTime::ZERO
    } else {
        range.start()
    };
    seek_to_time(input, stream_index, relative_start, time_base)
}

fn seek_to_time(
    input: &mut format::context::Input,
    stream_index: usize,
    time: RationalTime,
    time_base: TimestampBase,
) -> Result<(), DecodeError> {
    let seek_pts = time_base
        .origin_pts
        .checked_add(time_to_rate_units_floor(time, time_base.rate)?)
        .ok_or(DecodeError::TimestampOverflow)?;
    let stream_index = i32::try_from(stream_index).map_err(|_| DecodeError::TimestampOverflow)?;
    // The wrapper's seek method only targets the global time base. Stream PTS
    // seeking is needed to select the preceding audio packet/keyframe exactly.
    if seek_to_pts(input, stream_index, seek_pts) {
        return Ok(());
    }
    // A stream seek asks the container for *that* stream's packet at the
    // timestamp, and some containers index only their video track: a Matroska
    // whose audio track declares a duration but carries no audio packets
    // answers a stream seek with a bare failure, which FFmpeg renders as
    // "Operation not permitted". Fall back to the container time base; a
    // container that cannot seek at all (a pipe, an unindexed file) is not an
    // error either, because the decode loops discard everything before the
    // range they were asked for.
    let micros = time_to_rate_units_floor(time, av_time_base_rate())?.max(0);
    let _ = seek_to_pts(input, -1, micros);
    Ok(())
}

/// The container-level seek timestamp unit: microseconds.
fn av_time_base_rate() -> RationalRate {
    RationalRate::new(1_000_000, 1).expect("the container time base is a valid rate")
}

/// The stream's declared average frame rate, when it declares a usable one.
///
/// Used only to turn "how far is this jump" into "is this jump long enough to be
/// worth a seek". A stream that declares nothing usable answers `None`, and the
/// caller falls back to counting decoded frames.
fn stream_frame_rate(stream: &format::stream::Stream<'_>) -> Option<RationalRate> {
    let rate = stream.avg_frame_rate();
    let numerator = u32::try_from(rate.numerator()).ok()?;
    let denominator = u32::try_from(rate.denominator()).ok()?;
    if numerator == 0 || denominator == 0 {
        return None;
    }
    RationalRate::new(numerator, denominator).ok()
}

fn seek_to_pts(input: &mut format::context::Input, stream_index: i32, pts: i64) -> bool {
    // SAFETY: the `&mut Input` guarantees exclusive access for this call, so no
    // other code can be reading or seeking the same context concurrently, and
    // FFmpeg's seek only touches this context and its own indexes. `pts` is an
    // arbitrary timestamp, which is what the call is for; the boolean return
    // value is the documented success signal.
    let result = unsafe {
        ffmpeg::ffi::av_seek_frame(
            input.as_mut_ptr(),
            stream_index,
            pts,
            ffmpeg::ffi::AVSEEK_FLAG_BACKWARD,
        )
    };
    result >= 0
}

#[derive(Clone, Copy)]
struct TimestampBase {
    rate: RationalRate,
    origin_pts: i64,
}

impl TimestampBase {
    fn new(time_base: ffmpeg::Rational, origin_pts: i64) -> Result<Self, DecodeError> {
        let numerator = time_base.numerator();
        let denominator = time_base.denominator();
        if numerator <= 0 || denominator <= 0 {
            return Err(DecodeError::InvalidTimeBase);
        }
        let rate = RationalRate::new(
            u32::try_from(denominator).map_err(|_| DecodeError::InvalidTimeBase)?,
            u32::try_from(numerator).map_err(|_| DecodeError::InvalidTimeBase)?,
        )
        .map_err(DecodeError::Time)?;
        Ok(Self {
            rate,
            origin_pts: if origin_pts == ffmpeg::ffi::AV_NOPTS_VALUE {
                0
            } else {
                origin_pts
            },
        })
    }

    fn to_time(self, pts: i64) -> Result<RationalTime, DecodeError> {
        let relative_pts = pts
            .checked_sub(self.origin_pts)
            .ok_or(DecodeError::TimestampOverflow)?;
        RationalTime::from_units(relative_pts, self.rate).map_err(|source| {
            DecodeError::TimestampConversion {
                pts,
                origin_pts: self.origin_pts,
                units_per_second: self.rate,
                source,
            }
        })
    }
}

fn time_to_rate_units_floor(time: RationalTime, rate: RationalRate) -> Result<i64, DecodeError> {
    let numerator = i128::from(time.numerator()) * i128::from(rate.numerator());
    let denominator = i128::from(time.denominator()) * i128::from(rate.denominator());
    let units = numerator.div_euclid(denominator);
    i64::try_from(units).map_err(|_| DecodeError::TimestampOverflow)
}

struct DecodeJob<'a, T> {
    snapshot: RenderSnapshot,
    range: TimeRange,
    queue: &'a SnapshotQueue<T>,
    cancellation: &'a or_runtime::CancellationToken,
    budgets: &'a RuntimeBudgets,
}

fn drain_video(
    decoder: &mut codec::decoder::Video,
    scaler: &mut ScalerCache,
    display_rotation: DisplayRotation,
    time_base: TimestampBase,
    job: &DecodeJob<'_, VideoFrame>,
    emitted: &mut usize,
) -> Result<bool, DecodeError> {
    loop {
        check_request(job.snapshot, job.queue, job.cancellation)?;
        let mut decoded = VideoFrameBuffer::empty();
        match decoder.receive_frame(&mut decoded) {
            Ok(()) => {
                let timestamp = decoded
                    .timestamp()
                    .ok_or(DecodeError::MissingTimestamp)
                    .and_then(|pts| time_base.to_time(pts))?;
                if past_range(timestamp, job.range) {
                    return Ok(true);
                }
                if timestamp < job.range.start() {
                    continue;
                }
                let done = emit_video_frame(&decoded, timestamp, display_rotation, scaler, job)?;
                *emitted += 1;
                if done {
                    return Ok(true);
                }
            }
            Err(FfmpegError::Eof) => return Ok(true),
            Err(error) if is_again(error) => return Ok(false),
            Err(error) => return Err(DecodeError::Ffmpeg(error)),
        }
    }
}

fn emit_video_frame(
    decoded: &VideoFrameBuffer,
    timestamp: RationalTime,
    display_rotation: DisplayRotation,
    scaler: &mut ScalerCache,
    job: &DecodeJob<'_, VideoFrame>,
) -> Result<bool, DecodeError> {
    let frame = make_video_frame(
        decoded,
        timestamp,
        display_rotation,
        DecodeOutput::Rgba,
        scaler,
        job.budgets,
    )?;
    queue_video(job.snapshot, frame, job.queue, job.cancellation)?;
    Ok(job.range.duration().is_zero())
}

fn make_video_frame(
    decoded: &VideoFrameBuffer,
    timestamp: RationalTime,
    display_rotation: DisplayRotation,
    output: DecodeOutput,
    scaler: &mut ScalerCache,
    budgets: &RuntimeBudgets,
) -> Result<VideoFrame, DecodeError> {
    let (width, height, input_format) = (decoded.width(), decoded.height(), decoded.format());
    let matrix = ColourMatrix::of(decoded);
    // Rotated media cannot be turned by swscale, so it always takes the RGBA
    // path where the rotation is applied while packing rows.
    if let DecodeOutput::Nv12 {
        width: target_width,
        height: target_height,
    } = output
        && display_rotation == DisplayRotation::None
    {
        return make_nv12_frame(
            decoded,
            timestamp,
            input_format,
            (width, height),
            (target_width, target_height),
            scaler,
            budgets,
        );
    }
    let packed_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .filter(|bytes| *bytes <= MAX_SOFTWARE_FRAME_BYTES)
        .ok_or(DecodeError::VideoFrameTooLarge)?;
    let budget = budgets
        .decode()
        .try_acquire(packed_len as u64)
        .map_err(DecodeError::Budget)?;
    let (display_width, display_height) = display_rotation.output_size(width, height);
    if display_rotation == DisplayRotation::None
        && let Some(pixels) =
            pack_packed_rgb_frame(decoded, input_format, width, height, packed_len)?
    {
        let descriptor = FrameDescriptor::software(
            display_width,
            display_height,
            FramePixelFormat::Rgba8,
            timestamp,
        )?;
        let lease = FrameLease::from_software(descriptor, pixels)?;
        return Ok(VideoFrame {
            lease,
            _budget: budget,
        });
    }
    let state = ensure_scaler(
        scaler,
        input_format,
        matrix,
        width,
        height,
        Pixel::RGBA,
        width,
        height,
        matrix,
        full_range_code(),
    )?;
    state
        .context
        .run(decoded, &mut state.output)
        .map_err(DecodeError::Ffmpeg)?;
    let rgba = &state.output;
    let row_bytes = (width as usize)
        .checked_mul(4)
        .ok_or(DecodeError::VideoFrameTooLarge)?;
    let stride = rgba.stride(0);
    let plane = rgba.data(0);
    if stride < row_bytes {
        return Err(DecodeError::InvalidFrameData);
    }
    // An unrotated frame copies row by row, which the memcpy path handles in well
    // under a millisecond for a 1080p picture. The branch below is the general
    // fallback: it asks `output_coordinate` where every pixel lands, which is slow
    // enough to dominate the decode of an unoptimised build (a release build folds
    // most of it away, so this split buys debug runs and jitter, not throughput).
    let mut pixels = Vec::with_capacity(packed_len);
    if display_rotation == DisplayRotation::None
        && display_width == width
        && display_height == height
    {
        for row in 0..height as usize {
            let start = row
                .checked_mul(stride)
                .ok_or(DecodeError::InvalidFrameData)?;
            let end = start
                .checked_add(row_bytes)
                .ok_or(DecodeError::InvalidFrameData)?;
            let source_row = plane.get(start..end).ok_or(DecodeError::InvalidFrameData)?;
            pixels.extend_from_slice(source_row);
        }
    } else {
        pixels.resize(packed_len, 0);
        for row in 0..height as usize {
            let start = row
                .checked_mul(stride)
                .ok_or(DecodeError::InvalidFrameData)?;
            let end = start
                .checked_add(row_bytes)
                .ok_or(DecodeError::InvalidFrameData)?;
            let source_row = plane.get(start..end).ok_or(DecodeError::InvalidFrameData)?;
            for column in 0..width as usize {
                let (display_x, display_y) = display_rotation.output_coordinate(
                    width as usize,
                    height as usize,
                    column,
                    row,
                );
                let source_offset = column * 4;
                let destination_offset = (display_y * display_width as usize + display_x) * 4;
                pixels[destination_offset..destination_offset + 4]
                    .copy_from_slice(&source_row[source_offset..source_offset + 4]);
            }
        }
    }

    let descriptor = FrameDescriptor::software(
        display_width,
        display_height,
        FramePixelFormat::Rgba8,
        timestamp,
    )?;
    let lease = FrameLease::from_software(descriptor, pixels)?;
    Ok(VideoFrame {
        lease,
        _budget: budget,
    })
}

/// Reuses the scaler for one conversion, building the context and output
/// picture only when the caller's shape changed.
#[allow(clippy::too_many_arguments)]
fn ensure_scaler(
    scaler: &mut ScalerCache,
    input_format: Pixel,
    matrix: ColourMatrix,
    width: u32,
    height: u32,
    output_format: Pixel,
    output_width: u32,
    output_height: u32,
    destination_matrix: ColourMatrix,
    destination_range: i32,
) -> Result<&mut ScalerState, DecodeError> {
    let matches = scaler.as_ref().is_some_and(|state| {
        state.input_format == input_format
            && state.matrix == matrix
            && state.width == width
            && state.height == height
            && state.output_format == output_format
            && state.output_width == output_width
            && state.output_height == output_height
    });
    if !matches {
        let context = scaling::Context::get(
            input_format,
            width,
            height,
            output_format,
            output_width,
            output_height,
            scaling::Flags::BILINEAR,
        )
        .map_err(DecodeError::Ffmpeg)?;
        apply_colour_matrix(&context, matrix, destination_matrix, destination_range)?;
        let output = VideoFrameBuffer::new(output_format, output_width, output_height);
        *scaler = Some(ScalerState {
            input_format,
            matrix,
            width,
            height,
            output_format,
            output_width,
            output_height,
            context,
            output,
        });
    }
    scaler.as_mut().ok_or(DecodeError::InvalidFrameData)
}

/// Copies or swizzles a packed 32-bit RGB decode straight into an RGBA frame,
/// skipping libswscale when the source is already an interleaved RGB word.
///
/// FFV1 and many generated renders decode to `bgra`; converting that through
/// swscale only to copy the result again was two full-frame passes for what is
/// a channel swap. Formats whose channel semantics are unambiguous are handled;
/// anything else returns `None` so swscale keeps the decision and the colour.
fn pack_packed_rgb_frame(
    decoded: &VideoFrameBuffer,
    input_format: Pixel,
    width: u32,
    height: u32,
    packed_len: usize,
) -> Result<Option<Vec<u8>>, DecodeError> {
    let Some(swizzle) = packed_rgb_swizzle(input_format) else {
        return Ok(None);
    };
    let row_bytes = (width as usize)
        .checked_mul(4)
        .ok_or(DecodeError::VideoFrameTooLarge)?;
    let stride = decoded.stride(0);
    if height == 0 || stride < row_bytes {
        return Ok(None);
    }
    let last_start = (height as usize - 1)
        .checked_mul(stride)
        .ok_or(DecodeError::InvalidFrameData)?;
    let needed = last_start
        .checked_add(row_bytes)
        .ok_or(DecodeError::InvalidFrameData)?;
    let plane = decoded.data(0);
    if plane.len() < needed || packed_len != row_bytes * height as usize {
        return Ok(None);
    }
    let mut pixels = Vec::with_capacity(packed_len);
    if input_format == Pixel::RGBA {
        for row in 0..height as usize {
            let start = row * stride;
            pixels.extend_from_slice(&plane[start..start + row_bytes]);
        }
        return Ok(Some(pixels));
    }
    pixels.resize(packed_len, 0);
    for row in 0..height as usize {
        let start = row * stride;
        let source = &plane[start..start + row_bytes];
        let target = &mut pixels[row * row_bytes..(row + 1) * row_bytes];
        for (source_pixel, target_pixel) in source
            .as_chunks::<4>()
            .0
            .iter()
            .zip(target.as_chunks_mut::<4>().0.iter_mut())
        {
            let word = u32::from_ne_bytes(*source_pixel);
            let converted = match swizzle {
                PackedRgbSwizzle::SwapRedBlue => {
                    (word & 0xFF00_FF00) | ((word & 0x0000_00FF) << 16) | ((word >> 16) & 0xFF)
                }
                PackedRgbSwizzle::RotateLeft => word.rotate_right(8),
                PackedRgbSwizzle::Reverse => word.swap_bytes(),
            };
            *target_pixel = converted.to_ne_bytes();
        }
    }
    Ok(Some(pixels))
}

#[derive(Clone, Copy)]
enum PackedRgbSwizzle {
    SwapRedBlue,
    RotateLeft,
    Reverse,
}

fn packed_rgb_swizzle(format: Pixel) -> Option<PackedRgbSwizzle> {
    match format {
        Pixel::RGBA => Some(PackedRgbSwizzle::SwapRedBlue),
        Pixel::BGRA => Some(PackedRgbSwizzle::SwapRedBlue),
        Pixel::ARGB => Some(PackedRgbSwizzle::RotateLeft),
        Pixel::ABGR => Some(PackedRgbSwizzle::Reverse),
        _ => None,
    }
}

/// Converts a same-size packed RGB picture straight to NV12 with the standard
/// BT.601 limited-range table, in one pass.
///
/// The RGB→YUV420 pass was the single largest cost in an NV12 export on Linux
/// (measured 3.1–4.2 ms per 1080p frame through libswscale, against 0.8 ms for
/// this loop), because swscale spends its time on a generic scaler path while
/// the conversion here is a fixed matrix plus a 2×2 chroma box. Luma is
/// byte-identical to swscale on the measured fixture; chroma differs only at
/// sharp edges by at most six code values and reconstructs to a picture closer
/// to the source (51.09 dB against 51.01 dB). The output is the same limited
/// range BT.601 NV12 this build's NV12 shader inverts, so no colour contract
/// changes.
///
/// Returns `None` for any shape or layout the fast equilibrium does not cover
/// (scaled targets, odd dimensions, non-RGB sources, rotated frames), so
/// swscale keeps the general path.
#[allow(clippy::too_many_arguments)]
fn packed_rgb_nv12_frame(
    decoded: &VideoFrameBuffer,
    input_format: Pixel,
    width: u32,
    height: u32,
    target_width: u32,
    target_height: u32,
    frame_bytes: usize,
) -> Result<Option<Vec<u8>>, DecodeError> {
    if width != target_width || height != target_height {
        return Ok(None);
    }
    if !width.is_multiple_of(2) || !height.is_multiple_of(2) || width == 0 || height == 0 {
        return Ok(None);
    }
    let (r_index, g_index, b_index) = match input_format {
        Pixel::RGBA => (0, 1, 2),
        Pixel::BGRA => (2, 1, 0),
        Pixel::ARGB => (1, 2, 3),
        Pixel::ABGR => (3, 2, 1),
        _ => return Ok(None),
    };
    let row_bytes = width as usize * 4;
    let stride = decoded.stride(0);
    if stride < row_bytes {
        return Ok(None);
    }
    let plane = decoded.data(0);
    let needed = (height as usize - 1) * stride + row_bytes;
    let luma_bytes = width as usize * height as usize;
    if plane.len() < needed || frame_bytes != luma_bytes + luma_bytes / 2 {
        return Ok(None);
    }
    let mut bytes = vec![0u8; frame_bytes];
    let (luma, chroma) = bytes.split_at_mut(luma_bytes);
    match (r_index, g_index, b_index) {
        (0, 1, 2) => convert_rgb_nv12::<0, 1, 2>(plane, stride, width as usize, luma, chroma),
        (2, 1, 0) => convert_rgb_nv12::<2, 1, 0>(plane, stride, width as usize, luma, chroma),
        (1, 2, 3) => convert_rgb_nv12::<1, 2, 3>(plane, stride, width as usize, luma, chroma),
        _ => convert_rgb_nv12::<3, 2, 1>(plane, stride, width as usize, luma, chroma),
    }
    Ok(Some(bytes))
}

const NV12_RY: i32 = 16828;
const NV12_GY: i32 = 33038;
const NV12_BY: i32 = 6416;
const NV12_RU: i32 = -9730;
const NV12_GU: i32 = -19056;
const NV12_BU: i32 = 28784;
const NV12_RV: i32 = 28784;
const NV12_GV: i32 = -24122;
const NV12_BV: i32 = -4664;

#[inline]
const fn clamp_code(value: i32, low: i32, high: i32) -> u8 {
    let clamped = if value < low {
        low
    } else if value > high {
        high
    } else {
        value
    };
    clamped as u8
}

#[inline]
fn convert_rgb_nv12<const RI: usize, const GI: usize, const BI: usize>(
    plane: &[u8],
    stride: usize,
    width: usize,
    luma: &mut [u8],
    chroma: &mut [u8],
) {
    for (pair, luma_pair) in luma.chunks_exact_mut(width * 2).enumerate() {
        let (luma_row_0, luma_row_1) = luma_pair.split_at_mut(width);
        let source_base = pair * 2 * stride;
        let source_row_0 = &plane[source_base..source_base + width * 4];
        let source_row_1 = &plane[source_base + stride..source_base + stride + width * 4];
        let chroma_row = &mut chroma[pair * width..(pair + 1) * width];
        for (((top, bottom), (luma_0, luma_1)), uv) in source_row_0
            .as_chunks::<8>()
            .0
            .iter()
            .zip(source_row_1.as_chunks::<8>().0.iter())
            .zip(
                luma_row_0
                    .as_chunks_mut::<2>()
                    .0
                    .iter_mut()
                    .zip(luma_row_1.as_chunks_mut::<2>().0.iter_mut()),
            )
            .zip(chroma_row.as_chunks_mut::<2>().0.iter_mut())
        {
            let r00 = i32::from(top[RI]);
            let g00 = i32::from(top[GI]);
            let b00 = i32::from(top[BI]);
            let r01 = i32::from(top[4 + RI]);
            let g01 = i32::from(top[4 + GI]);
            let b01 = i32::from(top[4 + BI]);
            let r10 = i32::from(bottom[RI]);
            let g10 = i32::from(bottom[GI]);
            let b10 = i32::from(bottom[BI]);
            let r11 = i32::from(bottom[4 + RI]);
            let g11 = i32::from(bottom[4 + GI]);
            let b11 = i32::from(bottom[4 + BI]);
            luma_0[0] = clamp_code(
                ((NV12_RY * r00 + NV12_GY * g00 + NV12_BY * b00 + 32_768) >> 16) + 16,
                16,
                235,
            );
            luma_0[1] = clamp_code(
                ((NV12_RY * r01 + NV12_GY * g01 + NV12_BY * b01 + 32_768) >> 16) + 16,
                16,
                235,
            );
            luma_1[0] = clamp_code(
                ((NV12_RY * r10 + NV12_GY * g10 + NV12_BY * b10 + 32_768) >> 16) + 16,
                16,
                235,
            );
            luma_1[1] = clamp_code(
                ((NV12_RY * r11 + NV12_GY * g11 + NV12_BY * b11 + 32_768) >> 16) + 16,
                16,
                235,
            );
            let r_sum = r00 + r01 + r10 + r11;
            let g_sum = g00 + g01 + g10 + g11;
            let b_sum = b00 + b01 + b10 + b11;
            uv[0] = clamp_code(
                ((NV12_RU * r_sum + NV12_GU * g_sum + NV12_BU * b_sum + 131_072) >> 18) + 128,
                16,
                240,
            );
            uv[1] = clamp_code(
                ((NV12_RV * r_sum + NV12_GV * g_sum + NV12_BV * b_sum + 131_072) >> 18) + 128,
                16,
                240,
            );
        }
    }
}

/// Decodes straight to NV12 at the requested size: one swscale pass, no RGBA
/// staging buffer, and reused across frames.
fn make_nv12_frame(
    decoded: &VideoFrameBuffer,
    timestamp: RationalTime,
    input_format: Pixel,
    (width, height): (u32, u32),
    (target_width, target_height): (u32, u32),
    scaler: &mut ScalerCache,
    budgets: &RuntimeBudgets,
) -> Result<VideoFrame, DecodeError> {
    if target_width == 0
        || target_height == 0
        || !target_width.is_multiple_of(2)
        || !target_height.is_multiple_of(2)
    {
        return Err(DecodeError::InvalidFrameData);
    }
    let matrix = ColourMatrix::of(decoded);
    let frame_bytes = (target_width as usize)
        .checked_mul(target_height as usize)
        .and_then(|luma| luma.checked_add(luma / 2))
        .filter(|bytes| *bytes <= MAX_SOFTWARE_FRAME_BYTES)
        .ok_or(DecodeError::VideoFrameTooLarge)?;
    let budget = budgets
        .decode()
        .try_acquire(frame_bytes as u64)
        .map_err(DecodeError::Budget)?;
    if matrix == ColourMatrix::Default601
        && let Some(bytes) = packed_rgb_nv12_frame(
            decoded,
            input_format,
            width,
            height,
            target_width,
            target_height,
            frame_bytes,
        )?
    {
        let descriptor = FrameDescriptor::software(
            target_width,
            target_height,
            FramePixelFormat::Nv12,
            timestamp,
        )?;
        let lease = FrameLease::from_software(descriptor, bytes)?;
        return Ok(VideoFrame {
            lease,
            _budget: budget,
        });
    }
    let state = ensure_scaler(
        scaler,
        input_format,
        matrix,
        width,
        height,
        Pixel::NV12,
        target_width,
        target_height,
        ColourMatrix::Default601,
        limited_range_code(),
    )?;
    state
        .context
        .run(decoded, &mut state.output)
        .map_err(DecodeError::Ffmpeg)?;
    let buffer = &state.output;
    let luma_row = target_width as usize;
    let chroma_row = target_width as usize;
    let luma_bytes = luma_row
        .checked_mul(target_height as usize)
        .ok_or(DecodeError::VideoFrameTooLarge)?;
    let chroma_bytes = chroma_row
        .checked_mul(target_height as usize / 2)
        .ok_or(DecodeError::VideoFrameTooLarge)?;
    let luma_stride = buffer.stride(0);
    let chroma_stride = buffer.stride(1);
    let luma_plane = buffer.data(0);
    let chroma_plane = buffer.data(1);
    if luma_stride < luma_row || chroma_stride < chroma_row {
        return Err(DecodeError::InvalidFrameData);
    }
    let mut bytes = vec![0; luma_bytes + chroma_bytes];
    for row in 0..target_height as usize {
        let source = row * luma_stride;
        let destination = row * luma_row;
        bytes[destination..destination + luma_row]
            .copy_from_slice(&luma_plane[source..source + luma_row]);
    }
    for row in 0..target_height as usize / 2 {
        let source = row * chroma_stride;
        let destination = luma_bytes + row * chroma_row;
        bytes[destination..destination + chroma_row]
            .copy_from_slice(&chroma_plane[source..source + chroma_row]);
    }
    let descriptor = FrameDescriptor::software(
        target_width,
        target_height,
        FramePixelFormat::Nv12,
        timestamp,
    )?;
    let lease = FrameLease::from_software(descriptor, bytes)?;
    Ok(VideoFrame {
        lease,
        _budget: budget,
    })
}

fn drain_video_frame_at(
    decoder: &mut codec::decoder::Video,
    scaler: &mut ScalerCache,
    presentation: VideoStreamPresentation,
    target: RationalTime,
    budgets: &RuntimeBudgets,
    cancellation: &or_runtime::CancellationToken,
    candidate: &mut Option<VideoFrame>,
) -> Result<bool, DecodeError> {
    loop {
        if cancellation.is_cancelled() {
            return Err(DecodeError::Cancelled);
        }
        let mut decoded = VideoFrameBuffer::empty();
        match decoder.receive_frame(&mut decoded) {
            Ok(()) => {
                let timestamp = decoded
                    .timestamp()
                    .ok_or(DecodeError::MissingTimestamp)
                    .and_then(|pts| presentation.time_base.to_time(pts))?;
                if timestamp > target {
                    if candidate.is_none() {
                        *candidate = Some(make_video_frame(
                            &decoded,
                            timestamp,
                            presentation.display_rotation,
                            DecodeOutput::Rgba,
                            scaler,
                            budgets,
                        )?);
                    }
                    return Ok(true);
                }
                candidate.take();
                *candidate = Some(make_video_frame(
                    &decoded,
                    timestamp,
                    presentation.display_rotation,
                    DecodeOutput::Rgba,
                    scaler,
                    budgets,
                )?);
            }
            Err(FfmpegError::Eof) => return Ok(true),
            Err(error) if is_again(error) => return Ok(false),
            Err(error) => return Err(DecodeError::Ffmpeg(error)),
        }
    }
}

fn drain_audio(
    decoder: &mut codec::decoder::Audio,
    resampler: &mut resampling::Context,
    time_base: TimestampBase,
    job: &DecodeJob<'_, AudioChunk>,
    audio_cursor: &mut Option<RationalTime>,
    emitted: &mut usize,
) -> Result<bool, DecodeError> {
    loop {
        check_request(job.snapshot, job.queue, job.cancellation)?;
        let mut decoded = frame::Audio::empty();
        match decoder.receive_frame(&mut decoded) {
            Ok(()) => {
                if decoded.samples() > MAX_AUDIO_INPUT_SAMPLES {
                    return Err(DecodeError::AudioFrameTooLarge);
                }
                let timestamp = decoded
                    .timestamp()
                    .ok_or(DecodeError::MissingTimestamp)
                    .and_then(|pts| time_base.to_time(pts))?;
                if past_range(timestamp, job.range) {
                    return Ok(true);
                }
                if decoded.ch_layout().mask().is_none() {
                    let channels = decoded.ch_layout().channels().max(1);
                    decoded.set_ch_layout(ChannelLayout::default_for_channels(channels));
                }
                let mut output = resample_output(resampler, decoded.samples())?;
                resampler
                    .run(&decoded, &mut output)
                    .map_err(DecodeError::Ffmpeg)?;
                if emit_audio_frame(
                    &output,
                    audio_cursor.unwrap_or(timestamp),
                    job,
                    audio_cursor,
                    emitted,
                )? {
                    return Ok(true);
                }
            }
            Err(FfmpegError::Eof) => return Ok(true),
            Err(error) if is_again(error) => return Ok(false),
            Err(error) => return Err(DecodeError::Ffmpeg(error)),
        }
    }
}

fn emit_audio_frame(
    output: &frame::Audio,
    timestamp: RationalTime,
    job: &DecodeJob<'_, AudioChunk>,
    audio_cursor: &mut Option<RationalTime>,
    emitted: &mut usize,
) -> Result<bool, DecodeError> {
    if output.samples() == 0 {
        return Ok(false);
    }
    let byte_len = output
        .samples()
        .checked_mul(OUTPUT_AUDIO_CHANNELS)
        .and_then(|samples| samples.checked_mul(std::mem::size_of::<f32>()))
        .filter(|bytes| *bytes <= MAX_AUDIO_CHUNK_BYTES)
        .ok_or(DecodeError::AudioFrameTooLarge)?;
    let budget = job
        .budgets
        .audio()
        .try_acquire(byte_len as u64)
        .map_err(DecodeError::Budget)?;
    if output.format() != Sample::F32(Type::Packed)
        || output.ch_layout().channels() as usize != OUTPUT_AUDIO_CHANNELS
    {
        return Err(DecodeError::InvalidAudioFrame);
    }
    let data = output.data(0);
    if data.len() < byte_len {
        return Err(DecodeError::InvalidAudioFrame);
    }
    let mut samples = Vec::with_capacity(byte_len / std::mem::size_of::<f32>());
    for bytes in data[..byte_len]
        .as_chunks::<{ std::mem::size_of::<f32>() }>()
        .0
    {
        samples.push(f32::from_ne_bytes(*bytes));
    }
    let Some((timestamp, samples)) = clip_audio(timestamp, job.range, samples)? else {
        return Ok(past_range(timestamp, job.range));
    };
    let sample_frames = samples.len() / OUTPUT_AUDIO_CHANNELS;
    let frame = AudioChunk {
        timestamp,
        samples,
        _budget: budget,
    };
    queue_audio(job.snapshot, frame, job.queue, job.cancellation)?;
    let sample_offset = sample_offset_time(sample_frames)?;
    *audio_cursor = Some(audio_time_arithmetic(
        "next audio chunk cursor",
        timestamp,
        sample_offset,
        timestamp.checked_add(sample_offset),
    )?);
    *emitted += 1;
    Ok(job.range.duration().is_zero())
}

fn resample_output(
    resampler: &resampling::Context,
    input_samples: usize,
) -> Result<frame::Audio, DecodeError> {
    let input_rate = u128::from(resampler.input().rate);
    let output_rate = u128::from(resampler.output().rate);
    let converted = (input_samples as u128)
        .checked_mul(output_rate)
        .and_then(|samples| samples.checked_add(input_rate.saturating_sub(1)))
        .ok_or(DecodeError::AudioFrameTooLarge)?
        / input_rate;
    let delay = pending_output_samples(resampler)? as u128;
    let capacity = converted
        .checked_add(delay)
        .and_then(|samples| samples.checked_add(32))
        .filter(|samples| {
            *samples * OUTPUT_AUDIO_CHANNELS as u128 * std::mem::size_of::<f32>() as u128
                <= MAX_AUDIO_CHUNK_BYTES as u128
        })
        .and_then(|samples| usize::try_from(samples).ok())
        .ok_or(DecodeError::AudioFrameTooLarge)?;
    let mut output = frame::Audio::new(
        Sample::F32(Type::Packed),
        capacity,
        ChannelLayoutMask::STEREO,
    );
    output.set_rate(OUTPUT_AUDIO_RATE);
    Ok(output)
}

fn pending_output_samples(resampler: &resampling::Context) -> Result<usize, DecodeError> {
    pending_output_samples_at(resampler, OUTPUT_AUDIO_RATE)
}

fn clip_audio(
    timestamp: RationalTime,
    range: TimeRange,
    mut samples: Vec<f32>,
) -> Result<Option<(RationalTime, Vec<f32>)>, DecodeError> {
    let source_frames = samples.len() / OUTPUT_AUDIO_CHANNELS;
    if source_frames == 0 {
        return Ok(None);
    }
    let start = range.start();
    let end = start
        .checked_add(range.duration())
        .map_err(DecodeError::Time)?;
    if !range.duration().is_zero() && timestamp >= end {
        return Ok(None);
    }

    // A window that begins before the requested range is trimmed to the first
    // sample the range covers, FLOORED: the sample that straddles the range
    // start belongs to whoever asked for the range, and the mixer needs it to
    // fill that frame. Rounding the trim up instead handed the mixer a chunk
    // whose first sample was a fraction of a sample late, and the mixer's own
    // rounding then dropped the block's first frame — a silent frame at every
    // block boundary a clip's start did not land on.
    let start_frame = if timestamp < start {
        audio_sample_offset(start, timestamp, false)?
    } else {
        0
    }
    .min(source_frames);
    // The end CEILINGS out for the same reason in the other direction: the
    // sample that straddles the range end is partly inside the range, and the
    // mixer places it by timestamp, so a floor here dropped the frame that
    // covers the end. On the streaming path that end is a block boundary, so
    // the dropped frame belonged to neither block. An internal chunk boundary
    // lands exactly on the sample grid, where the two roundings agree, so this
    // only ever adds the one straddling sample.
    let end_frame = if range.duration().is_zero() {
        start_frame.saturating_add(1).min(source_frames)
    } else if timestamp < end {
        audio_sample_offset(end, timestamp, true)?.min(source_frames)
    } else {
        0
    };
    if end_frame <= start_frame {
        return Ok(None);
    }
    let sample_offset = sample_offset_time(start_frame)?;
    let timestamp = match timestamp.checked_add(sample_offset) {
        Ok(timestamp) => timestamp,
        Err(TimeError::ArithmeticOverflow) => {
            let timestamp_frame = audio_sample_frame_ceil(timestamp)?
                .checked_add(
                    i64::try_from(start_frame).map_err(|_| DecodeError::TimestampOverflow)?,
                )
                .ok_or(DecodeError::TimestampOverflow)?;
            RationalTime::new(timestamp_frame, OUTPUT_AUDIO_RATE).map_err(DecodeError::Time)?
        }
        Err(error) => return Err(DecodeError::Time(error)),
    };
    samples.drain(..start_frame * OUTPUT_AUDIO_CHANNELS);
    samples.truncate((end_frame - start_frame) * OUTPUT_AUDIO_CHANNELS);
    Ok(Some((timestamp, samples)))
}

fn sample_offset_time(samples: usize) -> Result<RationalTime, DecodeError> {
    let samples = i64::try_from(samples).map_err(|_| DecodeError::TimestampOverflow)?;
    let rate = RationalRate::new(OUTPUT_AUDIO_RATE, 1).map_err(DecodeError::Time)?;
    RationalTime::from_units(samples, rate).map_err(DecodeError::Time)
}

fn audio_time_arithmetic(
    operation: &'static str,
    left: RationalTime,
    right: RationalTime,
    result: Result<RationalTime, TimeError>,
) -> Result<RationalTime, DecodeError> {
    result.map_err(|source| DecodeError::AudioTimeArithmetic {
        operation,
        left,
        right,
        source,
    })
}

fn audio_sample_offset(
    later: RationalTime,
    earlier: RationalTime,
    round_up: bool,
) -> Result<usize, DecodeError> {
    let numerator = (i128::from(later.numerator()) * i128::from(earlier.denominator())
        - i128::from(earlier.numerator()) * i128::from(later.denominator()))
        * i128::from(OUTPUT_AUDIO_RATE);
    if numerator <= 0 {
        return Ok(0);
    }
    let denominator = i128::from(later.denominator()) * i128::from(earlier.denominator());
    let mut samples = numerator.div_euclid(denominator);
    if round_up && numerator.rem_euclid(denominator) != 0 {
        samples += 1;
    }
    usize::try_from(samples).map_err(|_| DecodeError::TimestampOverflow)
}

fn audio_sample_frame_ceil(time: RationalTime) -> Result<i64, DecodeError> {
    let numerator = i128::from(time.numerator()) * i128::from(OUTPUT_AUDIO_RATE);
    let denominator = i128::from(time.denominator());
    let mut frames = numerator.div_euclid(denominator);
    if numerator.rem_euclid(denominator) != 0 {
        frames += 1;
    }
    i64::try_from(frames).map_err(|_| DecodeError::TimestampOverflow)
}

fn past_range(timestamp: RationalTime, range: TimeRange) -> bool {
    !range.duration().is_zero()
        && range
            .start()
            .checked_add(range.duration())
            .is_ok_and(|end| timestamp >= end)
}

fn validate_range(range: TimeRange) -> Result<(), DecodeError> {
    range
        .start()
        .checked_add(range.duration())
        .map_err(DecodeError::Time)?;
    Ok(())
}

fn queue_video(
    snapshot: RenderSnapshot,
    frame: VideoFrame,
    queue: &SnapshotQueue<VideoFrame>,
    cancellation: &or_runtime::CancellationToken,
) -> Result<(), DecodeError> {
    queue
        .push(snapshot, frame, cancellation)
        .map_err(map_snapshot_send_error)
}

fn queue_audio(
    snapshot: RenderSnapshot,
    frame: AudioChunk,
    queue: &SnapshotQueue<AudioChunk>,
    cancellation: &or_runtime::CancellationToken,
) -> Result<(), DecodeError> {
    queue
        .push(snapshot, frame, cancellation)
        .map_err(map_snapshot_send_error)
}

fn map_snapshot_send_error<T>(error: SnapshotQueueSendError<T>) -> DecodeError {
    match error {
        SnapshotQueueSendError::StaleSnapshot(_) => DecodeError::StaleSnapshot,
        SnapshotQueueSendError::Cancelled(_) => DecodeError::Cancelled,
        SnapshotQueueSendError::Closed(_) | SnapshotQueueSendError::Backpressure(_) => {
            DecodeError::QueueClosed
        }
    }
}

fn is_again(error: FfmpegError) -> bool {
    let FfmpegError::Other { errno } = error else {
        return false;
    };

    #[cfg(windows)]
    {
        // FFmpeg stores POSIX errno, while std::io expects a Win32 error code
        // (raw 11 would map to ERROR_BAD_FORMAT). Compare via `AVERROR(EAGAIN)`.
        ffmpeg::sys::AVERROR(libc::EAGAIN) == ffmpeg::sys::AVERROR(errno)
    }
    #[cfg(not(windows))]
    {
        io::Error::from_raw_os_error(errno).kind() == ErrorKind::WouldBlock
    }
}

#[derive(Debug)]
pub enum DecodeError {
    SourceUri(MediaSourceUriError),
    /// The source names a file this host does not have.
    ///
    /// Its own variant rather than an `Ffmpeg` error, because the two ask for
    /// different things: a file that is not there needs finding, while a file the
    /// demuxer refused needs replacing. Before this the open error read as
    /// `FFmpeg operation failed: No such file or directory` and every surface had
    /// to match on English to tell the two apart.
    SourceMissing,
    Ffmpeg(FfmpegError),
    Io(io::Error),
    Time(TimeError),
    Budget(BudgetAcquireError),
    FrameDescriptor(FrameDescriptorError),
    FrameLease(FrameLeaseError),
    MissingVideoStream,
    MissingAudioStream,
    MissingTimestamp,
    InvalidTimeBase,
    AudioTimeArithmetic {
        operation: &'static str,
        left: RationalTime,
        right: RationalTime,
        source: TimeError,
    },
    TimestampConversion {
        pts: i64,
        origin_pts: i64,
        units_per_second: RationalRate,
        source: TimeError,
    },
    InvalidAudioRate,
    InvalidAudioFrame,
    InvalidFrameData,
    InvalidDisplayMatrix,
    UnsupportedDisplayRotation(i32),
    VideoFrameTooLarge,
    AudioFrameTooLarge,
    InvalidTranscriptionDuration,
    InvalidTranscriptionWavDestination,
    TranscriptionAudioTooLarge,
    TranscriptionTimestampOverlap,
    TimestampOverflow,
    Cancelled,
    StaleSnapshot,
    QueueClosed,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SourceUri(error) => write!(formatter, "invalid media source: {error}"),
            Self::SourceMissing => formatter.write_str("the media source file does not exist"),
            Self::Ffmpeg(error) => write!(formatter, "FFmpeg operation failed: {error}"),
            Self::Io(error) => write!(formatter, "audio output failed: {error}"),
            Self::Time(error) => write!(formatter, "invalid media timestamp: {error}"),
            Self::Budget(error) => write!(formatter, "runtime media budget exceeded: {error}"),
            Self::FrameDescriptor(error) => write!(formatter, "invalid decoded frame: {error}"),
            Self::FrameLease(error) => write!(formatter, "invalid decoded frame storage: {error}"),
            Self::MissingVideoStream => formatter.write_str("media source has no video stream"),
            Self::MissingAudioStream => formatter.write_str("media source has no audio stream"),
            Self::MissingTimestamp => {
                formatter.write_str("decoded frame has no presentation timestamp")
            }
            Self::InvalidTimeBase => formatter.write_str("media stream has an invalid time base"),
            Self::AudioTimeArithmetic {
                operation,
                left,
                right,
                source,
            } => write!(
                formatter,
                "audio timestamp arithmetic failed during {operation} (left={left:?}, right={right:?}): {source}"
            ),
            Self::TimestampConversion {
                pts,
                origin_pts,
                units_per_second,
                source,
            } => write!(
                formatter,
                "media timestamp conversion failed (pts={pts}, origin_pts={origin_pts}, time_base_rate={}/{}): {source}",
                units_per_second.numerator(),
                units_per_second.denominator()
            ),
            Self::InvalidAudioRate => {
                formatter.write_str("audio stream has an invalid sample rate")
            }
            Self::InvalidAudioFrame => {
                formatter.write_str("decoded audio frame has an unsupported layout")
            }
            Self::InvalidFrameData => formatter.write_str("decoded video frame data is incomplete"),
            Self::InvalidDisplayMatrix => {
                formatter.write_str("video stream has an invalid display matrix")
            }
            Self::UnsupportedDisplayRotation(degrees) => {
                write!(
                    formatter,
                    "video stream has unsupported display rotation: {degrees} degrees"
                )
            }
            Self::VideoFrameTooLarge => {
                formatter.write_str("decoded video frame exceeds the configured bound")
            }
            Self::AudioFrameTooLarge => {
                formatter.write_str("decoded audio frame exceeds the configured bound")
            }
            Self::InvalidTranscriptionDuration => {
                formatter.write_str("transcription audio duration must be within four hours")
            }
            Self::InvalidTranscriptionWavDestination => {
                formatter.write_str("transcription WAV output must be an empty stream")
            }
            Self::TranscriptionAudioTooLarge => {
                formatter.write_str("transcription audio exceeds the configured bound")
            }
            Self::TranscriptionTimestampOverlap => {
                formatter.write_str("transcription audio contains overlapping frame timestamps")
            }
            Self::TimestampOverflow => formatter.write_str("media timestamp conversion overflowed"),
            Self::Cancelled => formatter.write_str("media decode was cancelled"),
            Self::StaleSnapshot => formatter.write_str("media decode request is stale"),
            Self::QueueClosed => formatter.write_str("media output queue is closed"),
        }
    }
}

impl Error for DecodeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::SourceUri(error) => Some(error),
            Self::Ffmpeg(error) => Some(error),
            Self::Io(error) => Some(error),
            Self::Time(error) => Some(error),
            Self::Budget(error) => Some(error),
            Self::FrameDescriptor(error) => Some(error),
            Self::FrameLease(error) => Some(error),
            Self::AudioTimeArithmetic { source, .. } => Some(source),
            Self::TimestampConversion { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl DecodeError {
    /// Whether this refusal is about MEMORY, not about the media.
    ///
    /// A surface that answers every decode failure with "relink or replace that clip"
    /// sends a person to repair a file that is fine when the real cause is the runtime
    /// budget: a 4 600-pixel short side asked for roughly 8 280 x 4 660 and the export
    /// refused it with `runtime byte budget exceeded (limit 268435456, request
    /// 56428200)`, which reached the person as `EXPORT_MEDIA_DECODE_FAILED` and the
    /// advice "Relink or replace that clip". The clip was never read.
    pub const fn is_budget(&self) -> bool {
        matches!(self, Self::Budget(_))
    }
}

impl From<FrameDescriptorError> for DecodeError {
    fn from(error: FrameDescriptorError) -> Self {
        Self::FrameDescriptor(error)
    }
}

impl From<FrameLeaseError> for DecodeError {
    fn from(error: FrameLeaseError) -> Self {
        Self::FrameLease(error)
    }
}

/// Software decoders the linked FFmpeg carries.
pub const DECODER_CANDIDATES: &[&str] = &[
    "h264",
    "hevc",
    "vp9",
    "av1",
    "aac",
    "opus",
    "vorbis",
    "mp3",
    "flac",
    "pcm_s16le",
];

/// Reports which decoders this build carries. OR decodes in software, so the
/// answer says whether a format can be read here at all.
pub fn probe_decoders() -> Vec<or_core::DecoderCandidate> {
    DECODER_CANDIDATES
        .iter()
        .map(|name| or_core::DecoderCandidate {
            name: (*name).to_owned(),
            present: codec::decoder::find_by_name(name).is_some(),
        })
        .collect()
}

#[cfg(test)]
mod budget_classification_tests {
    use super::*;

    #[test]
    fn a_budget_refusal_is_not_a_decode_failure() {
        // The export path answers every decode error with "A clip could not be decoded …
        // Relink or replace that clip". A memory refusal is not that: the clip was never
        // read. Driven on this host -- a 4 600-pixel short side asked for roughly
        // 8 280 x 4 660 and was refused with `runtime byte budget exceeded (limit
        // 268435456, request 56428200)`, reported as EXPORT_MEDIA_DECODE_FAILED.
        let limits = or_runtime::BudgetLimits::new(1, 16).expect("a usable limit");
        let budgets = or_runtime::RuntimeBudgets::new(limits, limits, limits);
        let held = budgets.decode().try_acquire(16).expect("the first fits");
        let refused = budgets
            .decode()
            .try_acquire(1)
            .expect_err("the budget is full");
        let error = DecodeError::Budget(refused);
        assert!(error.is_budget(), "a budget refusal must say so");
        // And the other kinds must NOT claim it, or the branch above is no branch: a
        // corrupt frame would then tell a person to shrink their delivery.
        assert!(!DecodeError::MissingVideoStream.is_budget());
        assert!(!DecodeError::SourceMissing.is_budget());
        assert!(!DecodeError::SourceUri(or_core::MediaSourceUriError::Invalid).is_budget());
        drop(held);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    struct CancelOnWrite {
        inner: Cursor<Vec<u8>>,
        cancellation: or_runtime::CancellationToken,
    }

    impl Write for CancelOnWrite {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let written = self.inner.write(bytes)?;
            self.cancellation.cancel();
            Ok(written)
        }

        fn flush(&mut self) -> io::Result<()> {
            self.inner.flush()
        }
    }

    impl Seek for CancelOnWrite {
        fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
            self.inner.seek(position)
        }
    }

    fn time(numerator: i64, denominator: u32) -> RationalTime {
        RationalTime::new(numerator, denominator).unwrap()
    }

    #[test]
    fn ffmpeg_timebase_and_output_sample_offsets_stay_rational() {
        let base = TimestampBase::new(ffmpeg::Rational::new(1, 24_000), 0).unwrap();
        assert_eq!(base.to_time(1001).unwrap(), time(1001, 24_000));
        assert_eq!(
            audio_sample_offset(time(1, 44_100), RationalTime::ZERO, true).unwrap(),
            2
        );
        assert_eq!(
            audio_sample_offset(time(1, 44_100), RationalTime::ZERO, false).unwrap(),
            1
        );
        assert_eq!(sample_offset_time(48_000).unwrap(), time(1, 1));
    }

    #[test]
    fn transcription_timing_distinguishes_quantization_gaps_and_overlaps() {
        let end = time(1, 2);
        let tick = time(1, 1_000);
        assert!(!transcription_timestamp_is_gap(time(501, 1_000), end, tick).unwrap());
        assert!(transcription_timestamp_is_gap(time(503, 1_000), end, tick).unwrap());
        assert!(matches!(
            transcription_timestamp_is_gap(time(497, 1_000), end, tick),
            Err(DecodeError::TranscriptionTimestampOverlap)
        ));
    }

    #[test]
    fn transcription_silence_padding_checks_cancellation_between_writes() {
        let cancellation = or_runtime::CancellationToken::new();
        let mut writer = CancelOnWrite {
            inner: Cursor::new(Vec::new()),
            cancellation: cancellation.clone(),
        };
        let mut sample_frames = 0;

        assert!(matches!(
            write_transcription_silence(
                &mut writer,
                &mut sample_frames,
                5_000,
                10_000,
                &cancellation,
            ),
            Err(DecodeError::Cancelled)
        ));
    }

    #[test]
    fn invalid_stream_timestamp_reports_the_pts_and_time_base() {
        let base = TimestampBase {
            rate: RationalRate::new(1, 2).unwrap(),
            origin_pts: 17,
        };
        let error = base.to_time(i64::MAX).unwrap_err();
        let message = error.to_string();

        assert!(message.contains("pts=9223372036854775807"));
        assert!(message.contains("origin_pts=17"));
        assert!(message.contains("time_base_rate=1/2"));
        assert!(message.contains("outside the supported range"));
    }

    #[test]
    fn invalid_audio_time_arithmetic_reports_the_operation_and_operands() {
        let left = time(i64::MAX, 1);
        let right = time(1, 1);
        let error =
            audio_time_arithmetic("test cursor", left, right, left.checked_add(right)).unwrap_err();
        let message = error.to_string();

        assert!(message.contains("test cursor"));
        assert!(message.contains("left=RationalTime"));
        assert!(message.contains("right=RationalTime"));
        assert!(message.contains("outside the supported range"));
    }

    #[test]
    fn audio_clipping_uses_sample_offsets_without_materializing_time_differences() {
        let clip_start = time(741, 500_000_000);
        let decoded_timestamp = time(-221, 8_820);
        let offset = audio_sample_offset(clip_start, decoded_timestamp, true).unwrap();
        let first_output_frame = audio_sample_frame_ceil(decoded_timestamp)
            .unwrap()
            .checked_add(i64::try_from(offset).unwrap())
            .unwrap();

        assert_eq!(offset, 1_203);
        assert_eq!(
            RationalTime::new(first_output_frame, OUTPUT_AUDIO_RATE).unwrap(),
            time(1, 48_000)
        );
    }

    /// A window trimmed to a range must keep the sample that straddles the
    /// range's start.
    ///
    /// The mixer fills a block from whatever the decoder hands it, and it can
    /// only fill a frame the chunk actually covers. Trimming the leading
    /// partial sample away with a ceiling left the mixer a chunk that began a
    /// fraction of a sample late, and the mixer's own frame rounding then
    /// dropped the block's first frame — one silent frame per block boundary.
    #[test]
    fn audio_clipping_keeps_the_sample_that_straddles_the_range_start() {
        // A range start a third of a sample into the decoded window.
        let decoded = time(0, 1);
        let start = time(1, OUTPUT_AUDIO_RATE * 3);
        let range = TimeRange::new(start, time(1, 8)).unwrap();
        let samples = vec![0.0; 480 * OUTPUT_AUDIO_CHANNELS];
        let (timestamp, _) = clip_audio(decoded, range, samples).unwrap().unwrap();

        assert_eq!(
            timestamp, decoded,
            "the trim dropped the sample that covers the range start"
        );
    }

    #[test]
    fn audio_clipping_handles_mp3_preroll_against_a_fine_grained_range() {
        let clip_start = time(741, 500_000_000);
        let decoded_timestamp = time(-221, 8_820);
        let range = TimeRange::new(clip_start, time(1, 8)).unwrap();
        let samples = vec![0.0; 16_000 * OUTPUT_AUDIO_CHANNELS];
        let (timestamp, samples) = clip_audio(decoded_timestamp, range, samples)
            .unwrap()
            .unwrap();

        // The first emitted sample is the one that straddles the range start,
        // so it may begin up to one sample BEFORE the range: that sample is the
        // one covering the range's first frame, and the mixer needs it.
        assert!(timestamp <= clip_start);
        assert!(timestamp >= clip_start.checked_sub(time(1, OUTPUT_AUDIO_RATE)).unwrap());
        assert!(timestamp < clip_start.checked_add(time(1, 48_000)).unwrap());
        // An eighth of a second is 6 000 samples; including the straddling
        // sample at each end adds at most two.
        assert!(samples.len() / OUTPUT_AUDIO_CHANNELS <= 6_002);
    }

    #[test]
    fn packed_rgb_formats_convert_with_the_same_channel_order_as_swscale() {
        for (format, source_pixels, expected) in [
            (
                Pixel::RGBA,
                [[10, 20, 30, 40], [50, 60, 70, 80]],
                [[10, 20, 30, 40], [50, 60, 70, 80]],
            ),
            (
                Pixel::BGRA,
                [[30, 20, 10, 40], [70, 60, 50, 80]],
                [[10, 20, 30, 40], [50, 60, 70, 80]],
            ),
            (
                Pixel::ARGB,
                [[40, 10, 20, 30], [80, 50, 60, 70]],
                [[10, 20, 30, 40], [50, 60, 70, 80]],
            ),
            (
                Pixel::ABGR,
                [[40, 30, 20, 10], [80, 70, 60, 50]],
                [[10, 20, 30, 40], [50, 60, 70, 80]],
            ),
        ] {
            let mut decoded = VideoFrameBuffer::new(format, 2, 1);
            {
                let data = decoded.data_mut(0);
                data[..4].copy_from_slice(&source_pixels[0]);
                data[4..8].copy_from_slice(&source_pixels[1]);
            }
            let converted = pack_packed_rgb_frame(&decoded, format, 2, 1, 8)
                .unwrap()
                .expect("a packed RGB format takes the fast path");
            assert_eq!(&converted[..4], &expected[0], "{format:?}");
            assert_eq!(&converted[4..8], &expected[1], "{format:?}");
        }
    }

    #[test]
    fn the_packed_rgb_fast_path_matches_one_swscale_pass_byte_for_byte() {
        for format in [Pixel::RGBA, Pixel::BGRA, Pixel::ARGB, Pixel::ABGR] {
            let (width, height) = (7u32, 3u32);
            let mut decoded = VideoFrameBuffer::new(format, width, height);
            let stride = decoded.stride(0);
            let row_bytes = width as usize * 4;
            {
                let data = decoded.data_mut(0);
                for row in 0..height as usize {
                    for column in 0..row_bytes {
                        data[row * stride + column] = (row * 31 + column * 7 + 3) as u8;
                    }
                }
            }
            let mut scaler = scaling::Context::get(
                format,
                width,
                height,
                Pixel::RGBA,
                width,
                height,
                scaling::Flags::BILINEAR,
            )
            .unwrap();
            let mut reference = VideoFrameBuffer::empty();
            scaler.run(&decoded, &mut reference).unwrap();
            let reference_stride = reference.stride(0);
            let reference_plane = reference.data(0);
            let mut expected = Vec::new();
            for row in 0..height as usize {
                expected.extend_from_slice(
                    &reference_plane[row * reference_stride..row * reference_stride + row_bytes],
                );
            }
            let converted = pack_packed_rgb_frame(&decoded, format, width, height, expected.len())
                .unwrap()
                .expect("a packed RGB format takes the fast path");
            assert_eq!(converted, expected, "{format:?} must match swscale");
        }
    }

    #[test]
    fn the_packed_rgb_nv12_fast_path_matches_swscale_quality() {
        let (width, height) = (64u32, 32u32);
        let mut decoded = VideoFrameBuffer::new(Pixel::BGRA, width, height);
        let stride = decoded.stride(0);
        {
            let data = decoded.data_mut(0);
            for row in 0..height as usize {
                for column in 0..width as usize {
                    let x = column as u8;
                    let y = row as u8;
                    let pixel = [
                        x.wrapping_mul(13).wrapping_add(y),
                        x.wrapping_mul(5),
                        x.wrapping_mul(11).wrapping_add(y.wrapping_mul(9)),
                        255,
                    ];
                    data[row * stride + column * 4..row * stride + column * 4 + 4]
                        .copy_from_slice(&pixel);
                }
            }
        }
        let mut scaler = scaling::Context::get(
            Pixel::BGRA,
            width,
            height,
            Pixel::NV12,
            width,
            height,
            scaling::Flags::BILINEAR,
        )
        .unwrap();
        let mut reference = VideoFrameBuffer::empty();
        scaler.run(&decoded, &mut reference).unwrap();
        let reference_stride = reference.stride(0);
        let reference_plane = reference.data(0);
        let mut expected = Vec::new();
        for row in 0..height as usize {
            expected.extend_from_slice(
                &reference_plane[row * reference_stride..row * reference_stride + width as usize],
            );
        }
        let chrome_stride = reference.stride(1);
        let chrome_plane = reference.data(1);
        for row in 0..height as usize / 2 {
            expected.extend_from_slice(
                &chrome_plane[row * chrome_stride..row * chrome_stride + width as usize],
            );
        }
        let converted = packed_rgb_nv12_frame(
            &decoded,
            Pixel::BGRA,
            width,
            height,
            width,
            height,
            expected.len(),
        )
        .unwrap()
        .expect("a same-size packed RGB source takes the fast NV12 path");
        let luma_bytes = width as usize * height as usize;
        let luma_max = converted[..luma_bytes]
            .iter()
            .zip(&expected[..luma_bytes])
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap_or(0);
        assert!(luma_max <= 1, "luma differs from swscale by {luma_max}");
        let squared: f64 = converted
            .iter()
            .zip(&expected)
            .map(|(a, b)| {
                let delta = f64::from(*a) - f64::from(*b);
                delta * delta
            })
            .sum();
        let mse = squared / converted.len() as f64;
        let psnr = 10.0 * (255.0 * 255.0 / mse.max(f64::MIN_POSITIVE)).log10();
        assert!(psnr >= 45.0, "the fast NV12 pass fell to {psnr:.2} dB");
    }

    #[test]
    fn ffmpeg_eagain_is_a_normal_decoder_drain_result() {
        // FFmpeg exposes POSIX errno: Darwin uses 35; Windows/Linux use 11.
        let eagain_errno = if or_platform::host().identity().os == or_platform::OsFamily::MacOs {
            35
        } else {
            11
        };
        assert!(is_again(FfmpegError::Other {
            errno: eagain_errno,
        }));
    }

    #[test]
    fn display_rotation_maps_pixels_in_the_expected_direction() {
        let source = *b"ABCDEF";
        let rotated = |rotation: DisplayRotation| {
            let (width, height) = rotation.output_size(2, 3);
            let mut output = vec![0; (width * height) as usize];
            for row in 0..3 {
                for column in 0..2 {
                    let (x, y) = rotation.output_coordinate(2, 3, column, row);
                    output[(y * width as usize) + x] = source[row * 2 + column];
                }
            }
            output
        };

        assert_eq!(rotated(DisplayRotation::Clockwise90), b"ECAFDB");
        assert_eq!(rotated(DisplayRotation::CounterClockwise90), b"BDFACE");
        assert_eq!(rotated(DisplayRotation::HalfTurn), b"FEDCBA");
    }

    #[test]
    fn display_matrix_angles_are_normalized_and_reject_arbitrary_rotation() {
        assert_eq!(
            DisplayRotation::from_degrees(-90.0).unwrap(),
            DisplayRotation::Clockwise90
        );
        assert_eq!(
            DisplayRotation::from_degrees(180.0).unwrap(),
            DisplayRotation::HalfTurn
        );
        assert!(matches!(
            DisplayRotation::from_degrees(45.0),
            Err(DecodeError::UnsupportedDisplayRotation(45))
        ));
    }

    #[test]
    fn a_frame_threaded_decoder_is_charged_for_its_pooled_pictures() {
        // 1080p 4:2:0 8-bit is 1.5 B/px = 3,110,400 B per picture. Eight frame
        // threads plus the active frame and two reference pictures is
        // (8 + 1 + 1 + 2) * 3,110,400 = 37,324,800 B (~35.6 MiB) — the memory an
        // 8-thread ffv1/h264 preview session actually keeps outside `VideoFrame`
        // and which the 256 MiB decode budget used to ignore. Without this charge
        // 32 ffv1 + 8 h264 threads reached 1.4 GB anonymous with the budget
        // mostly free (measured 2026-12-28).
        let bytes = frame_thread_picture_bytes(1920, 1080, format::Pixel::YUV420P, 8, 1, 2);
        assert_eq!(bytes, 12 * 3_110_400);
        // 10-bit doubles the sample size; an unknown/packed layout falls back to
        // the 4 B/px upper bound instead of under-counting.
        let ten_bit = frame_thread_picture_bytes(1920, 1080, format::Pixel::YUV420P10LE, 8, 0, 0);
        assert_eq!(ten_bit, 11 * 2 * 3_110_400);
        let packed = frame_thread_picture_bytes(1920, 1080, format::Pixel::RGBA, 0, 0, 0);
        assert_eq!(packed, 4 * 1920 * 1080 * 4);
        // Eight concurrent 8-thread 1080p sessions exceed the 256 MiB budget, so
        // the eviction path must be able to see the pressure.
        let session = frame_thread_picture_bytes(1920, 1080, format::Pixel::YUV420P, 8, 1, 2);
        assert!(8 * session > 256 * 1024 * 1024);
    }
}
