use ffmpeg::{
    codec::{
        self,
        encoder::{audio::Encoder as AudioEncoder, video::Encoder as VideoEncoder},
    },
    format::{self, Sample},
    frame,
    software::resampling,
    util::dictionary::Dictionary,
    util::format::sample::Type,
};
use ffmpeg_the_third as ffmpeg;
use or_core::ExportQuality;
#[cfg(not(windows))]
use std::io::ErrorKind;
use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    sync::{atomic::Ordering, mpsc},
    thread,
};

pub use crate::export_destination::check_export_destination;
pub(crate) use crate::export_destination::{StagingDirectoryGuard, create_staging_directory};

/// H.264 encoders to try, best first.
///
/// The desktop packages enable a different subset on each platform — Apple
/// VideoToolbox on macOS, Media Foundation on Windows — so an export profile
/// must never name one encoder and hope every build carries it. The list is a
/// preference order over what is actually compiled in, which keeps the MP4
/// profile working on every platform the product ships.
/// The most slices an FFV1 export encodes at once.
///
/// Slice threading is bit-exact: every slice is independent, so the file is the
/// one a single thread produces. The cap keeps the per-thread picture buffers
/// bounded on a 1080p timeline. Measured on the Debian host at 1920×1080, 300
/// frames: 16 threads encoded at 104.6–108.4 fps against 98.6–98.7 at 8, with
/// identical bytes (16 276 849); peak process RSS measured 793 MB on the 16-thread
/// arm. Past 16 no host in the measured set gained. This used to be capped at 8.
const FFV1_MAX_THREADS: usize = 16;

/// Hardware first, then the operating system's own encoder, then software.
///
/// A package can carry an encoder the machine cannot drive — NVENC in a Linux
/// build on an AMD box — so presence alone is not evidence that an export will
/// start. Every candidate is opened on a tiny frame before the picker commits,
/// which is the same call the export makes, so the choice is a working encoder
/// rather than a name in a list.
///
/// VAAPI is the one candidate that reads GPU surfaces instead of a plain NV12
/// frame, so it is probed by building its frame pool and running one frame
/// through the encoder. QSV and AMF stay out: QSV needs the oneVPL dispatcher
/// on top of a VAAPI device, AMF needs AMD's headers, and on Windows Media
/// Foundation already drives the same hardware for both vendors.
/// The H.264 encoders this build may plan for, restricted to the technology the
/// operating system actually has.
///
/// One list for every platform used to be simpler and dishonest: a macOS build
/// answered a failed export with "looked for h264_videotoolbox, h264_nvenc,
/// h264_mf, h264_vaapi, h264_open, libx264", naming Media Foundation and VAAPI
/// it can never contain. The set now matches the package: VideoToolbox on
/// macOS, Media Foundation and NVENC on Windows, VAAPI and NVENC on Linux.
/// `libx264` stays on every list because it is a bundled software encoder, not
/// a vendor path, and the probe reports it missing where the build omits it.
fn h264_encoder_candidates() -> &'static [&'static str] {
    or_platform::host().encoder_candidates(or_platform::EncoderFamily::H264)
}

/// Surfaces the VAAPI pool holds before it has to grow. One frame is in
/// flight per rendered frame and the encoder may hold a few, so a short runway
/// keeps the upload from stalling on allocation.
const HARDWARE_POOL_SURFACES: i32 = 20;

/// The MP4 encoder the picker settled on, and whether it reads GPU surfaces.
#[derive(Clone, Copy)]
struct H264Pick {
    encoder: codec::Codec,
    vaapi: bool,
}

/// A VAAPI device and the NV12 surface pool built on it.
///
/// The encoder reads from this pool, so the writer uploads every rendered frame
/// into it. The handles are owned by this value and released on drop; the
/// encoder keeps its own reference to the pool.
struct HardwareFrames {
    device: *mut ffmpeg::sys::AVBufferRef,
    frames: *mut ffmpeg::sys::AVBufferRef,
}

impl HardwareFrames {
    /// Opens the driver and allocates the surface pool.
    fn vaapi(width: u32, height: u32) -> Result<Self, ExportEncodeError> {
        Self::vaapi_with_format(width, height, format::Pixel::NV12)
    }

    fn vaapi_with_format(
        width: u32,
        height: u32,
        sw_format: format::Pixel,
    ) -> Result<Self, ExportEncodeError> {
        if !or_platform::host()
            .capabilities()
            .encoder_backends
            .contains(&"vaapi")
        {
            return Err(ExportEncodeError(
                "VAAPI is not available in this package".to_owned(),
            ));
        }
        let width = i32::try_from(width)
            .map_err(|_| ExportEncodeError("export width is out of range".to_owned()))?;
        let height = i32::try_from(height)
            .map_err(|_| ExportEncodeError("export height is out of range".to_owned()))?;
        // SAFETY: the two references are created here and released together in
        // `Drop`; FFmpeg owns the underlying contexts.
        unsafe {
            let mut device: *mut ffmpeg::sys::AVBufferRef = std::ptr::null_mut();
            let status = ffmpeg::sys::av_hwdevice_ctx_create(
                &mut device,
                ffmpeg::sys::AVHWDeviceType::VAAPI,
                std::ptr::null(),
                std::ptr::null_mut(),
                0,
            );
            if status < 0 || device.is_null() {
                return Err(ExportEncodeError(
                    "this machine has no VAAPI device to encode with".to_owned(),
                ));
            }
            let frames = ffmpeg::sys::av_hwframe_ctx_alloc(device);
            if frames.is_null() {
                ffmpeg::sys::av_buffer_unref(&mut device);
                return Err(ExportEncodeError(
                    "VAAPI surface pool allocation failed".to_owned(),
                ));
            }
            let context = (*frames).data.cast::<ffmpeg::sys::AVHWFramesContext>();
            (*context).format = format::Pixel::VAAPI.into();
            (*context).sw_format = sw_format.into();
            (*context).width = width;
            (*context).height = height;
            (*context).initial_pool_size = HARDWARE_POOL_SURFACES;
            let status = ffmpeg::sys::av_hwframe_ctx_init(frames);
            if status < 0 {
                let mut frames = frames;
                let mut device = device;
                ffmpeg::sys::av_buffer_unref(&mut frames);
                ffmpeg::sys::av_buffer_unref(&mut device);
                return Err(ExportEncodeError(
                    "the VAAPI driver refused the surface pool".to_owned(),
                ));
            }
            Ok(Self { device, frames })
        }
    }

    /// Points the encoder at this pool. Called before the encoder opens.
    ///
    /// SAFETY: `context` must be an encoder context that has not been opened
    /// yet, and the pool must outlive it.
    unsafe fn attach(&self, context: *mut ffmpeg::sys::AVCodecContext) {
        // SAFETY: the caller guarantees `context` is the opened VAAPI encoder this
        // pool belongs to, which is the invariant `attach`'s own doc states.
        unsafe {
            (*context).pix_fmt = format::Pixel::VAAPI.into();
            (*context).hw_frames_ctx = ffmpeg::sys::av_buffer_ref(self.frames);
        }
    }

    /// Uploads one software frame into the pool and sends it to the encoder.
    ///
    /// SAFETY: `context` must be the opened encoder that owns this pool, and
    /// `software` must be a live NV12 frame.
    unsafe fn send(
        &self,
        context: *mut ffmpeg::sys::AVCodecContext,
        software: *const ffmpeg::sys::AVFrame,
    ) -> Result<(), ExportEncodeError> {
        // SAFETY: the caller guarantees both pointers are live, `context` owns this
        // pool, and `hardware` is allocated here and freed on every path below.
        unsafe {
            let hardware = ffmpeg::sys::av_frame_alloc();
            if hardware.is_null() {
                return Err(ExportEncodeError(
                    "VAAPI frame allocation failed".to_owned(),
                ));
            }
            (*hardware).format = ffmpeg::sys::AVPixelFormat::VAAPI.0;
            (*hardware).width = (*software).width;
            (*hardware).height = (*software).height;
            let mut status = ffmpeg::sys::av_hwframe_get_buffer(self.frames, hardware, 0);
            if status < 0 {
                let mut hardware = hardware;
                ffmpeg::sys::av_frame_free(&mut hardware);
                return Err(ExportEncodeError::from(ffmpeg::Error::from(status)));
            }
            (*hardware).pts = (*software).pts;
            status = ffmpeg::sys::av_hwframe_transfer_data(hardware, software as *mut _, 0);
            if status < 0 {
                let mut hardware = hardware;
                ffmpeg::sys::av_frame_free(&mut hardware);
                return Err(ExportEncodeError::from(ffmpeg::Error::from(status)));
            }
            status = ffmpeg::sys::avcodec_send_frame(context, hardware);
            let mut hardware = hardware;
            ffmpeg::sys::av_frame_free(&mut hardware);
            if status < 0 {
                return Err(ExportEncodeError::from(ffmpeg::Error::from(status)));
            }
            Ok(())
        }
    }
}

impl Drop for HardwareFrames {
    fn drop(&mut self) {
        // SAFETY: both handles were created by FFmpeg for this value and are
        // released exactly once.
        unsafe {
            ffmpeg::sys::av_buffer_unref(&mut self.frames);
            ffmpeg::sys::av_buffer_unref(&mut self.device);
        }
    }
}

// SAFETY: the handles are plain pointers to FFmpeg reference-counted buffers;
// moving the owning value between threads does not share mutable access.
unsafe impl Send for HardwareFrames {}

/// The encoders that need a device driver the build cannot see. NVENC loads the
/// driver's library at run time, so a build always carries it and only the
/// machine decides whether it works.
fn hardware_device_type(name: &str) -> Option<ffmpeg::sys::AVHWDeviceType> {
    use ffmpeg::sys::AVHWDeviceType;
    match name {
        "h264_nvenc" | "hevc_nvenc" | "av1_nvenc" => Some(AVHWDeviceType::CUDA),
        // Intel Quick Sync: FFmpeg selects the D3D11VA/QSV device it needs;
        // `av_hwdevice_ctx_create(QSV)` reports whether this machine has the
        // Intel driver/runtime without opening the encoder.
        "h264_qsv" | "hevc_qsv" | "av1_qsv" => Some(AVHWDeviceType::QSV),
        // AMD AMF runs on D3D11; a D3D11VA device is the same D3D11 device
        // context the AMF runtime consumes.
        "h264_amf" | "hevc_amf" | "av1_amf" => Some(AVHWDeviceType::D3D11VA),
        _ => None,
    }
}

/// Whether this machine can drive a hardware encoder. Creating the device
/// context is the same step the encoder does at open, so a refusal here is the
/// refusal the export would hit, and the picker moves on instead of failing.
fn hardware_device_available(name: &str) -> bool {
    let Some(device_type) = hardware_device_type(name) else {
        return true;
    };
    // The CUDA device is probed once per process: NVENC H.264/HEVC/AV1 share
    // the same driver and re-opening it on every encoder made startup logs
    // repeat the same CUDA failure three times.
    if device_type == ffmpeg::sys::AVHWDeviceType::CUDA {
        static CUDA: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        return *CUDA.get_or_init(|| hardware_device_available_uncached(device_type));
    }
    if device_type == ffmpeg::sys::AVHWDeviceType::QSV {
        static QSV: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        return *QSV.get_or_init(|| hardware_device_available_uncached(device_type));
    }
    if device_type == ffmpeg::sys::AVHWDeviceType::D3D11VA {
        static D3D11: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        return *D3D11.get_or_init(|| hardware_device_available_uncached(device_type));
    }
    hardware_device_available_uncached(device_type)
}

fn hardware_device_available_uncached(device_type: ffmpeg::sys::AVHWDeviceType) -> bool {
    // SAFETY: the device name is a NUL-terminated C string built beside this
    // block and kept alive for the call; every out-parameter starts as a null
    // pointer that FFmpeg either fills or leaves null, and each ref is released
    // on the same path it was created, including the failure path below.
    unsafe {
        let mut device: *mut ffmpeg::sys::AVBufferRef = std::ptr::null_mut();
        let status = ffmpeg::sys::av_hwdevice_ctx_create(
            &mut device,
            device_type,
            std::ptr::null(),
            std::ptr::null_mut(),
            0,
        );
        let available = status >= 0 && !device.is_null();
        if !device.is_null() {
            ffmpeg::sys::av_buffer_unref(&mut device);
        }
        available
    }
}

/// Opens a specific VAAPI encoder on a tiny frame, with the requested software
/// pixel format uploaded into a VAAPI pool. This is the honest runtime probe for
/// HEVC/AV1 as well as H.264: linking an encoder is not a driver entrypoint.
fn vaapi_encoder_answers(
    name: &str,
    sw_format: format::Pixel,
    width: u32,
    height: u32,
) -> Result<(), ExportEncodeError> {
    if !or_platform::host()
        .capabilities()
        .encoder_backends
        .contains(&"vaapi")
    {
        return Err(ExportEncodeError(
            "VAAPI is not available in this package".to_owned(),
        ));
    }
    let encoder = codec::encoder::find_by_name(name)
        .ok_or_else(|| ExportEncodeError(format!("linked FFmpeg has no {name} encoder")))?;
    let pool = HardwareFrames::vaapi_with_format(width, height, sw_format)?;
    let mut context = codec::context::Context::new_with_codec(encoder)
        .encoder()
        .video()
        .map_err(ExportEncodeError::from)?;
    context.set_width(width);
    context.set_height(height);
    context.set_time_base(ffmpeg::Rational::new(1, 30));
    context.set_frame_rate(Some(ffmpeg::Rational::new(30, 1)));
    // SAFETY: the context is not open yet and the pool outlives it here.
    unsafe { pool.attach(context.as_mut_ptr()) };
    let mut encoder = context.open_as(encoder).map_err(ExportEncodeError::from)?;
    let mut software = frame::Video::new(sw_format, width, height);
    software.set_pts(Some(0));
    // SAFETY: the encoder is open on this pool and the frame is a live frame of
    // the pool's software format and the same size.
    unsafe { pool.send(encoder.as_mut_ptr(), software.as_ptr()) }
}

/// Whether this machine can encode H.264 through VAAPI.
///
/// A driver can advertise the profile and still refuse the encode, so the probe
/// builds the real pool and pushes one frame through the real encoder. Nothing
/// is written: the frame never reaches a muxer.
fn vaapi_answers() -> bool {
    vaapi_answers_with(false)
}

/// Whether the VAAPI driver can run its low-power (VDENC) encoder.
///
/// The low-power path is the fixed-function encoder on Gen 12 and newer. It is
/// roughly 9% faster than the default path on the UHD 770 host at 1080p, but a
/// driver without it refuses the option at open, so the picker asks instead of
/// assuming. The probe is cached: it creates a device, and describing the
/// export capability happens on every settings read.
fn vaapi_low_power_available() -> bool {
    static CACHE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CACHE.get_or_init(|| vaapi_answers_with(true))
}

fn vaapi_answers_with(low_power: bool) -> bool {
    if !or_platform::host()
        .capabilities()
        .encoder_backends
        .contains(&"vaapi")
    {
        return false;
    }
    let Some(encoder) = codec::encoder::find_by_name("h264_vaapi") else {
        return false;
    };
    let Ok(pool) = HardwareFrames::vaapi(64, 64) else {
        return false;
    };
    let Ok(mut context) = codec::context::Context::new_with_codec(encoder)
        .encoder()
        .video()
    else {
        return false;
    };
    context.set_width(64);
    context.set_height(64);
    context.set_time_base(ffmpeg::Rational::new(1, 30));
    context.set_frame_rate(Some(ffmpeg::Rational::new(30, 1)));
    // SAFETY: the context is not open yet and the pool outlives it here.
    unsafe { pool.attach(context.as_mut_ptr()) };
    let mut options = Dictionary::new();
    if low_power {
        options.set("low_power", "1");
    }
    let Ok(mut encoder) = context.open_as_with(encoder, options) else {
        return false;
    };
    let mut software = frame::Video::new(format::Pixel::NV12, 64, 64);
    software.set_pts(Some(0));
    // SAFETY: the encoder is open on this pool and the frame is a live NV12
    // frame of the same size.
    unsafe { pool.send(encoder.as_mut_ptr(), software.as_ptr()).is_ok() }
}

/// Opens the encoder a plan selected, or fails with the gap the plan found.
fn pick_h264_encoder(plan: &or_core::ExportEncodingPlan) -> Result<H264Pick, ExportEncodeError> {
    let Some(name) = plan.h264_encoder.as_deref() else {
        let mut message = format!(
            "no usable H.264 encoder for this export (looked for {}), so MP4 \
             cannot be encoded here. Export WebM or Matroska instead, use a \
             larger canvas if a probe below names a size limit, or install a \
             package that links a hardware H.264 encoder for this platform.",
            h264_encoder_candidates().join(", ")
        );
        if !plan.notes.is_empty() {
            message.push_str(" Probes: ");
            message.push_str(&plan.notes.join("; "));
        }
        return Err(ExportEncodeError(message));
    };
    let encoder = codec::encoder::find_by_name(name).ok_or_else(|| {
        ExportEncodeError(format!(
            "internal: the plan chose {name}, which this build does not carry"
        ))
    })?;
    Ok(H264Pick {
        encoder,
        vaapi: name == "h264_vaapi",
    })
}

/// Turns an encoder open failure into a sentence the choosing writer can act on.
///
/// A build that carries no usable encoder for a profile answers "Invalid argument"
/// from the codec context. That string names neither the format nor the way out, and
/// the format choice is exactly what the person in front of the dialog owns.
///
/// THE FORMAT IS A PARAMETER because this sentence used to be hard-coded to MP4 and
/// was reached by EVERY non-FFV1 export: a WebM request that failed on an oversized
/// frame answered "MP4 could not be encoded here … Export WebM or Matroska instead",
/// telling a person to switch to the format they had already chosen. Driven on this
/// host with `--profile webm --short-side 20000`.
fn encoder_open_error(container: &str, encoder: &str, error: ffmpeg::Error) -> ExportEncodeError {
    let fallback_hint = if encoder == "h264_videotoolbox" {
        " This LGPL macOS build carries no libx264, so H.264 has no software fallback: \
         export WebM (VP9, software) or HEVC (hevc_videotoolbox) instead."
    } else {
        ""
    };
    ExportEncodeError(format!(
        "{container} could not be encoded here: the {encoder} encoder did not open \
         ({error}). The plan picked it, so this is the encoder failing at the \
         export's own size or settings, not a missing one; Settings -> \
         Performance lists what this machine opened.{fallback_hint} Choose a smaller delivery \
         size, or another format, if the file matters more than the shape."
    ))
}

const AUDIO_RATE: u32 = 48_000;

/// The one sentence an export states when the destination is a folder.
///
/// Three surfaces can reach this: the WAV writer in
/// `crates/or_media/src/audio_export.rs`, the container writer below it, and
/// `check_export_destination`, which asks before a job is queued so the answer
/// arrives while the dialog the owner just used is still on screen. The answer
/// was written out three times; a person comparing two exports would be reading
/// one sentence either way, so it lives here.
pub const EXPORT_DESTINATION_IS_A_FOLDER: &str =
    "Export destination is a folder. Choose a file name and try again.";

/// Failure while preparing or writing a software export profile.
#[derive(Debug)]
pub struct ExportEncodeError(String);

impl ExportEncodeError {
    /// Builds one from a message, for modules beside this one.
    ///
    /// The field is private so a message cannot be swapped after the fact; a
    /// sibling module that writes a different container still needs to report a
    /// failure, and this is the narrowest door that lets it.
    pub(crate) fn from_message(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl std::fmt::Display for ExportEncodeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for ExportEncodeError {}

impl From<ffmpeg::Error> for ExportEncodeError {
    fn from(error: ffmpeg::Error) -> Self {
        Self(error.to_string())
    }
}

/// Export profiles implemented by OR's linked FFmpeg runtime.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FfmpegExportProfile {
    /// Matroska with lossless FFV1 video and stereo PCM S16LE audio.
    MatroskaFfv1PcmS16le,
    /// WebM with VP9 video and stereo Opus audio.
    WebmVp9Opus,
    /// MP4 with H.264 video and AAC audio, encoded by the best encoder this
    /// build carries on this host (VideoToolbox on macOS, Media Foundation on
    /// Windows, a vendor encoder when one is linked).
    Mp4H264Aac,
    /// QuickTime with ProRes 422 video and uncompressed PCM audio.
    ///
    /// Intra-only frames, a codec every NLE opens, and the profile an editor
    /// hands to a grade. The picture stays 10-bit 4:2:2 (`yuv422p10le`) rather
    /// than being converted to a 4:2:0 delivery format.
    ProresMovPcmS16le,
    /// MP4 with HEVC/H.265 video and profile-default AAC audio.
    Mp4H265Aac,
    /// WebM with AV1 video and profile-default Opus audio.
    WebmAv1Opus,
    /// MP4 with AV1 video and profile-default AAC audio.
    Mp4Av1Aac,
}

impl FfmpegExportProfile {
    /// The container this profile writes, as a person reads it.
    ///
    /// Used where a refusal has to name the thing that failed. A sentence that
    /// hard-codes one container is wrong for the other two, and this product has
    /// three profiles.
    pub const fn container_name(self) -> &'static str {
        match self {
            Self::MatroskaFfv1PcmS16le => "Matroska",
            Self::WebmVp9Opus => "WebM",
            Self::Mp4H264Aac => "MP4",
            Self::ProresMovPcmS16le => "QuickTime",
            Self::Mp4H265Aac | Self::Mp4Av1Aac => "MP4",
            Self::WebmAv1Opus => "WebM",
        }
    }

    pub const fn extension(self) -> &'static str {
        match self {
            Self::MatroskaFfv1PcmS16le => "mkv",
            Self::WebmVp9Opus | Self::WebmAv1Opus => "webm",
            Self::Mp4H264Aac | Self::Mp4H265Aac | Self::Mp4Av1Aac => "mp4",
            Self::ProresMovPcmS16le => "mov",
        }
    }
}

/// What this build can actually offer from the Export dialog.
///
/// Presence is measured the same way the writer measures it — `avcodec` lookup
/// by the very names the profile code uses — so the dialog and the writer can
/// never disagree about which profiles exist. Presence is still not a promise
/// that a hardware encoder will open on this machine; the writer opens every
/// candidate on a frame before it commits, and a failure there is reported by
/// the export itself.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExportCapability {
    /// The H.264 encoder this build would pick first, by name.
    pub h264_encoder: Option<String>,
    /// True when that encoder reads GPU surfaces rather than host memory.
    pub h264_hardware: bool,
    /// Whether the MP4 profile's H.264 *and* AAC encoders are both present.
    pub mp4_available: bool,
    /// Whether the WebM profile's VP9 and Opus encoders are both present.
    pub webm_available: bool,
    /// Whether the lossless profile's FFV1 and PCM S16LE encoders are present.
    pub lossless_available: bool,
    /// Whether the ProRes profile's `prores` encoder and the QuickTime muxer
    /// are both present.
    pub prores_available: bool,
    /// Best HEVC/H.265 encoder that opened on this host, if any.
    pub h265_encoder: Option<String>,
    pub h265_available: bool,
    /// Best AV1 encoder that opened on this host, if any.
    pub av1_encoder: Option<String>,
    pub av1_available: bool,
    pub webm_av1_available: bool,
    pub mp4_av1_available: bool,
    /// Hardware H.264/H.265 dimension ceilings measured on this host.
    pub h264_max_dimension: u32,
    pub h265_max_dimension: u32,
    /// Whether the host encoders accept 10-bit pixel formats.
    pub h264_10bit: bool,
    pub h265_10bit: bool,
    pub vp9_10bit: bool,
    pub av1_10bit: bool,
    /// Whether the *hardware* encoder (VAAPI/NVENC/VideoToolbox/MF) itself
    /// takes 10-bit, not just a software fallback.
    ///
    /// On a host whose VAAPI driver has no 10-bit H.264 profile, `h264_10bit`
    /// is still true because `libx264` can encode it — on the CPU, at ~1.5x
    /// the wall time of the hardware 8-bit path. This flag separates "10-bit
    /// exists" from "10-bit runs on the GPU", so a surface can warn instead of
    /// promising hardware speed.
    pub h264_10bit_hardware: bool,
    pub h265_10bit_hardware: bool,
    /// Audio codec/format capabilities measured from the linked FFmpeg.
    pub aac_available: bool,
    pub opus_available: bool,
    pub flac_available: bool,
    pub alac_available: bool,
    pub pcm24_available: bool,
    pub pcm_f32_available: bool,
    pub aac_max_bitrate_bps: u32,
    pub opus_max_bitrate_bps: u32,
    pub aac_max_sample_rate: u32,
    pub opus_max_sample_rate: u32,
}

impl ExportCapability {
    /// The profile a new project should default to on this build.
    pub fn preferred_profile(&self) -> FfmpegExportProfile {
        if self.mp4_available {
            FfmpegExportProfile::Mp4H264Aac
        } else if self.webm_available {
            FfmpegExportProfile::WebmVp9Opus
        } else {
            FfmpegExportProfile::MatroskaFfv1PcmS16le
        }
    }

    /// Whether this build can write a profile whose audio may be removed or
    /// changed by settings. Kept as a method so new callers do not duplicate
    /// the profile decision.
    #[allow(dead_code)]
    pub(crate) fn supports_profile(&self, profile: FfmpegExportProfile) -> bool {
        match profile {
            FfmpegExportProfile::MatroskaFfv1PcmS16le => self.lossless_available,
            FfmpegExportProfile::WebmVp9Opus => self.webm_available,
            FfmpegExportProfile::Mp4H264Aac => self.mp4_available,
            FfmpegExportProfile::ProresMovPcmS16le => self.prores_available,
            FfmpegExportProfile::Mp4H265Aac => self.h265_available && self.aac_available,
            FfmpegExportProfile::WebmAv1Opus => self.webm_av1_available && self.opus_available,
            FfmpegExportProfile::Mp4Av1Aac => self.mp4_av1_available && self.aac_available,
        }
    }
}

/// Measures which export profiles this build can actually open.
///
/// A name in the package is not a capability: NVENC can be linked on a machine
/// with no NVIDIA driver. The picker therefore reports the first candidate that
/// both exists and opened here, and `mp4_available` says no when none did, so
/// the dialog hides a format whose export could only fail.
fn hevc_encoder_candidates() -> &'static [&'static str] {
    or_platform::host().encoder_candidates(or_platform::EncoderFamily::Hevc)
}

fn av1_encoder_candidates() -> &'static [&'static str] {
    or_platform::host().encoder_candidates(or_platform::EncoderFamily::Av1)
}

fn candidate_encoder_names(profile: FfmpegExportProfile) -> Vec<&'static str> {
    match profile {
        FfmpegExportProfile::Mp4H264Aac => h264_encoder_candidates().to_vec(),
        FfmpegExportProfile::Mp4H265Aac => hevc_encoder_candidates().to_vec(),
        FfmpegExportProfile::WebmAv1Opus | FfmpegExportProfile::Mp4Av1Aac => {
            av1_encoder_candidates().to_vec()
        }
        FfmpegExportProfile::WebmVp9Opus => vec!["libvpx-vp9"],
        FfmpegExportProfile::MatroskaFfv1PcmS16le => vec!["ffv1"],
        FfmpegExportProfile::ProresMovPcmS16le => vec!["prores"],
    }
}

fn is_vaapi_encoder(name: &str) -> bool {
    matches!(name, "h264_vaapi" | "hevc_vaapi" | "av1_vaapi")
}

/// Whether an encoder name is a hardware encoder lane.
///
/// Media Foundation (`h264_mf`/`hevc_mf`) is deliberately NOT in this list:
/// every Windows install carries a software MFT and `h264_mf` opens there too.
/// An MF entry is hardware only when the runtime probe proved a hardware MFT
/// (`EncoderProbeEntry::hardware`); see `entry_is_hardware`.
fn is_hardware_encoder(name: &str) -> bool {
    is_vaapi_encoder(name)
        || matches!(
            name,
            "h264_nvenc"
                | "hevc_nvenc"
                | "av1_nvenc"
                | "h264_qsv"
                | "hevc_qsv"
                | "av1_qsv"
                | "h264_amf"
                | "hevc_amf"
                | "av1_amf"
                | "h264_videotoolbox"
                | "hevc_videotoolbox"
                | "prores_videotoolbox"
        )
}

/// Whether a probe entry is a hardware lane for this host: vendor hardware
/// paths plus an MF entry that the probe proved opened on a hardware MFT.
fn entry_is_hardware(entry: &or_platform::EncoderProbeEntry) -> bool {
    is_hardware_encoder(&entry.encoder) || entry.hardware
}

/// The pixel format the encoder reads for one codec/bit-depth lane.
///
/// VideoToolbox takes the same NV12 (8-bit) / P010LE (10-bit) frames VAAPI and
/// NVENC do; feeding it planar YUV420P was a silent quality/decode mismatch.
fn hardware_source_format(name: &str, bit_depth: u8) -> format::Pixel {
    match name {
        "hevc_vaapi" | "hevc_nvenc" | "hevc_videotoolbox" | "av1_vaapi" | "av1_nvenc"
        | "hevc_qsv" | "av1_qsv" | "hevc_amf" | "av1_amf" | "hevc_mf" => {
            if bit_depth >= 10 {
                format::Pixel::P010LE
            } else {
                format::Pixel::NV12
            }
        }
        // H.264 hardware lanes on Windows take NV12 (8-bit) / P010 (10-bit).
        // VideoToolbox h264 keeps its historical YUV420P input; VAAPI uploads
        // through its own pool.
        "h264_qsv" | "h264_amf" | "h264_mf" => {
            if bit_depth >= 10 {
                format::Pixel::P010LE
            } else {
                format::Pixel::NV12
            }
        }
        "libx265" | "libsvtav1" | "libaom-av1" => {
            if bit_depth >= 10 {
                format::Pixel::YUV420P10LE
            } else {
                format::Pixel::YUV420P
            }
        }
        _ => format::Pixel::YUV420P,
    }
}

fn hardware_encoder_max_dimension(name: &str) -> u32 {
    match name {
        "h264_vaapi" | "h264_nvenc" | "h264_videotoolbox" | "h264_mf" | "h264_qsv" | "h264_amf" => {
            4096
        }
        "hevc_vaapi" | "hevc_nvenc" | "hevc_videotoolbox" | "hevc_qsv" | "hevc_amf" | "hevc_mf" => {
            8192
        }
        "av1_vaapi" | "av1_nvenc" | "av1_qsv" | "av1_amf" => 8192,
        _ => 0,
    }
}

/// The numeric profile id the ProRes encoders (`prores` and
/// `prores_videotoolbox`) take for a settings string.
fn prores_profile_number(prores_profile: &str) -> &'static str {
    match prores_profile {
        "proxy" | "422_proxy" => "0",
        "lt" | "422_lt" => "1",
        "422" | "standard" => "2",
        "4444" => "4",
        "4444xq" => "5",
        "hq" | "422_hq" => "3",
        _ => "3",
    }
}

/// Whether VideoToolbox ProRes opens for this profile on a 64x64 `p210le`
/// frame. The hardware encoder refuses some profiles at encode time, so the
/// choice is made by opening it, not by its presence; a failure here falls back
/// to the software `prores` encoder.
fn prores_videotoolbox_opens(prores_profile: &str) -> bool {
    let Some(encoder) = codec::encoder::find_by_name("prores_videotoolbox") else {
        return false;
    };
    let Ok(mut context) = codec::context::Context::new_with_codec(encoder)
        .encoder()
        .video()
    else {
        return false;
    };
    context.set_width(64);
    context.set_height(64);
    context.set_format(format::Pixel::P210LE);
    context.set_time_base(ffmpeg::Rational::new(1, 30));
    context.set_frame_rate(Some(ffmpeg::Rational::new(30, 1)));
    let mut options = Dictionary::new();
    options.set("profile", prores_profile_number(prores_profile));
    context.open_as_with(encoder, options).is_ok()
}

fn encoder_accepts_pixel_format(name: &str, pixel_format: format::Pixel) -> bool {
    let Some(encoder) = codec::encoder::find_by_name(name) else {
        return false;
    };
    if is_vaapi_encoder(name) {
        return vaapi_encoder_answers(name, pixel_format, 64, 64).is_ok();
    }
    if hardware_device_type(name) == Some(ffmpeg::sys::AVHWDeviceType::CUDA)
        && !hardware_device_available(name)
    {
        return false;
    }
    let Ok(mut context) = codec::context::Context::new_with_codec(encoder)
        .encoder()
        .video()
    else {
        return false;
    };
    context.set_width(64);
    context.set_height(64);
    context.set_format(pixel_format);
    context.set_time_base(ffmpeg::Rational::new(1, 30));
    context.set_frame_rate(Some(ffmpeg::Rational::new(30, 1)));
    context.open().is_ok()
}

/// Whether this build can WRITE `container`.
///
/// Not the same question as an encoder check, and the gap between them cost two failures in
/// two days: the Linux link build enables `matroska,mov,mp4` for its libraries and `webm`
/// only for its packaged desktop helpers, so `webm_available` said yes (libvpx-vp9 and
/// libopus are there) while the muxer was absent and a copy wrote a zero-byte file.
///
/// The probe OPENS a real output and lets it drop. That is the same call the writer makes,
/// so the dialog and the writer cannot disagree about whether a profile works.
/// Whether this build can open `path` as `container`, for a caller that wants to know.
///
/// The lane that pins the availability flags asks the same question the probe asks; a lane
/// holding its own copy of the call could pass while the product's copy was wrong.
#[must_use]
pub fn container_is_writable(path: &std::path::Path, container: &str) -> bool {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    format::output_as(path, container).is_ok()
}

fn can_write_container(container: &str) -> bool {
    let path = std::env::temp_dir()
        .join("or-muxer-probe")
        .join(format!("probe-{}.{container}", std::process::id()));
    let opened = container_is_writable(&path, container);
    let _ = std::fs::remove_file(&path);
    opened
}

/// `describe_export_capability`, with the same body.
///
/// The answer is the machine's frozen capability: it is computed once on the
/// first call (which runs the real encoder open probes) and reused afterwards,
/// so every Settings read and every Export click does not re-probe VAAPI/CUDA.
pub fn describe_export_capability() -> ExportCapability {
    static CAPABILITY: std::sync::OnceLock<ExportCapability> = std::sync::OnceLock::new();
    CAPABILITY.get_or_init(compute_export_capability).clone()
}

fn compute_export_capability() -> ExportCapability {
    let probes = probe_h264_encoders();
    let h264 = probes
        .iter()
        .find(|candidate| candidate.present && candidate.opens)
        .map(|candidate| candidate.name.as_str());
    let aac = codec::encoder::find(codec::Id::AAC).is_some();
    let opus = codec::encoder::find_by_name("libopus").is_some();
    let vp9 = codec::encoder::find_by_name("libvpx-vp9").is_some() && opus;
    let lossless = codec::encoder::find(codec::Id::FFV1).is_some()
        && codec::encoder::find(codec::Id::PCM_S16LE).is_some();
    let prores = codec::encoder::find_by_name("prores").is_some()
        && codec::encoder::find(codec::Id::PCM_S16LE).is_some();
    let mp4_muxer = can_write_container("mp4");
    let webm_muxer = can_write_container("webm");
    let matroska_muxer = can_write_container("matroska");
    let quicktime_muxer = can_write_container("mov");
    let table = encoder_probe_table();
    let first_working = |codec: &str| {
        table
            .entries
            .iter()
            .find(|entry| entry.codec == codec && entry.present && entry.opens_8bit)
            .map(|entry| entry.encoder.clone())
    };
    let h265 = first_working("hevc");
    let av1 = first_working("av1");
    let h264_10bit = h264.is_some_and(|name| {
        table_supports_pixel(name, 10)
            || (name == "h264_vaapi" && table_supports_pixel("libx264", 10))
    });
    let h265_10bit = h265
        .as_deref()
        .is_some_and(|name| table_supports_pixel(name, 10));
    let h264_10bit_hardware =
        h264.is_some_and(|name| table_entry_is_hardware(name) && table_supports_pixel(name, 10));
    let h265_10bit_hardware = h265
        .as_deref()
        .is_some_and(|name| table_entry_is_hardware(name) && table_supports_pixel(name, 10));
    let vp9_10bit = table_supports_pixel("libvpx-vp9", 10);
    let av1_10bit = av1
        .as_deref()
        .is_some_and(|name| table_supports_pixel(name, 10));
    let flac = codec::encoder::find(codec::Id::FLAC).is_some();
    let alac = codec::encoder::find(codec::Id::ALAC).is_some();
    let pcm24 = codec::encoder::find(codec::Id::PCM_S24LE).is_some();
    let pcm_f32 = codec::encoder::find(codec::Id::PCM_F32LE).is_some();
    let h264_max_dimension = h264.map_or(0, |name| {
        if matches!(
            name,
            "h264_vaapi" | "h264_nvenc" | "h264_videotoolbox" | "h264_mf"
        ) {
            4096
        } else {
            0
        }
    });
    let h265_max_dimension = h265.as_deref().map_or(0, |name| match name {
        "hevc_vaapi" | "hevc_nvenc" | "hevc_videotoolbox" => 8192,
        _ => 0,
    });
    ExportCapability {
        h264_encoder: h264.map(str::to_owned),
        h264_hardware: h264.as_deref().is_some_and(table_entry_is_hardware),
        mp4_available: h264.is_some() && aac && mp4_muxer,
        webm_available: vp9 && webm_muxer,
        lossless_available: lossless && matroska_muxer,
        prores_available: prores && quicktime_muxer,
        h265_encoder: h265.clone(),
        h265_available: h265.is_some() && aac && mp4_muxer,
        av1_encoder: av1.clone(),
        av1_available: av1.is_some(),
        webm_av1_available: av1.is_some() && opus && webm_muxer,
        mp4_av1_available: av1.is_some() && aac && mp4_muxer,
        h264_max_dimension,
        h265_max_dimension,
        h264_10bit,
        h265_10bit,
        h264_10bit_hardware,
        h265_10bit_hardware,
        vp9_10bit,
        av1_10bit,
        aac_available: aac,
        opus_available: opus,
        flac_available: flac,
        alac_available: alac,
        pcm24_available: pcm24,
        pcm_f32_available: pcm_f32,
        aac_max_bitrate_bps: 512_000,
        opus_max_bitrate_bps: 256_000,
        aac_max_sample_rate: 96_000,
        opus_max_sample_rate: 48_000,
    }
}

/// The H.264 encoders this build carries, with the result of the exact open
/// probe an MP4 export performs.
///
/// Presence alone is not capability: a Linux package can carry NVENC on a
/// machine with no NVIDIA driver, and Media Foundation can exist without a
/// hardware MFT. Reporting `present` and `opens` separately lets the settings
/// surface say "carried, but this machine cannot open it" instead of offering
/// an encoder that would fail on its first frame.
/// The H.264 candidate names that opened (8-bit) on this machine, in the
/// host adapter's preference order. Used by lanes that need to know whether a
/// canvas below the Media Foundation floor has any H.264 lane at all.
#[cfg(test)]
pub(crate) fn probed_h264_encoders() -> Vec<&'static str> {
    h264_encoder_candidates()
        .iter()
        .copied()
        .filter(|name| table_supports_pixel(name, 8))
        .collect()
}

pub fn probe_h264_encoders() -> Vec<or_core::EncoderCandidate> {
    encoder_probe_table()
        .entries
        .iter()
        .filter(|entry| entry.codec == "h264")
        .map(|entry| {
            let opens = entry.present && entry.opens_8bit;
            let note = if !entry.present || opens {
                None
            } else if entry.encoder == "h264_vaapi" {
                Some("the VAAPI device or its frame pool did not open".to_owned())
            } else if entry.encoder == "h264_videotoolbox" {
                // The LGPL macOS bundle links no libx264, so a VideoToolbox
                // H.264 open failure cannot fall back to a CPU H.264 encoder.
                // Name the formats that do work on this Mac.
                Some(
                    "VideoToolbox H.264 did not open; this LGPL build carries no libx264,                      so export WebM (VP9) or HEVC instead"
                        .to_owned(),
                )
            } else if entry.encoder.contains("_nvenc")
                || entry.encoder.contains("_qsv")
                || entry.encoder.contains("_amf")
                || entry.encoder.contains("_mf")
            {
                Some("the device this encoder needs did not open".to_owned())
            } else {
                Some("the encoder did not open on this machine".to_owned())
            };
            or_core::EncoderCandidate {
                name: entry.encoder.clone(),
                present: entry.present,
                opens,
                hardware: entry_is_hardware(entry),
                note,
                opens_10bit: entry.opens_10bit,
                max_dimension: entry.max_dimension,
            }
        })
        .collect()
}

/// Builds and freezes the encoder open-probe table once per process.
///
/// Every append probes FFmpeg exactly once; exports, Settings reports and the
/// capability endpoint read this table instead of opening hardware devices
/// again for each job.
pub fn encoder_probe_table() -> &'static or_platform::EncoderProbeTable {
    static TABLE: std::sync::OnceLock<or_platform::EncoderProbeTable> = std::sync::OnceLock::new();
    TABLE.get_or_init(compute_encoder_probe_table)
}

fn probe_supports_pixel(name: &str, ten_bit: bool) -> bool {
    if ten_bit {
        encoder_accepts_pixel_format(name, format::Pixel::P010LE)
            || encoder_accepts_pixel_format(name, format::Pixel::YUV420P10LE)
    } else {
        encoder_accepts_pixel_format(name, format::Pixel::NV12)
            || encoder_accepts_pixel_format(name, format::Pixel::YUV420P)
    }
}

fn compute_encoder_probe_table() -> or_platform::EncoderProbeTable {
    use or_platform::{EncoderProbeEntry, EncoderProbeTable, GpuVendor};
    let _ = ffmpeg::init();
    // Probing hardware encoders intentionally opens devices that log driver
    // diagnostics; keep the one-time startup probe quiet so CLI commands and
    // the app log stay clean.
    let previous_log_level = ffmpeg::util::log::get_level().ok();
    ffmpeg::util::log::set_level(ffmpeg::util::log::Level::Quiet);
    let vaapi_device = or_platform::host()
        .hardware_hints()
        .drm_render_nodes
        .first()
        .and_then(|path| path.file_name())
        .and_then(|name| name.to_str())
        .map(str::to_owned);
    let vendor_for = |name: &str| -> Option<GpuVendor> {
        if name.contains("nvenc") {
            Some(GpuVendor::Nvidia)
        } else if name.contains("qsv") {
            Some(GpuVendor::Intel)
        } else if name.contains("amf") {
            Some(GpuVendor::Amd)
        } else {
            None
        }
    };
    let device_for = |name: &str| -> Option<String> {
        if name.contains("nvenc") {
            Some("cuda".to_owned())
        } else if name.contains("qsv") {
            Some("qsv".to_owned())
        } else if name.contains("amf") {
            Some("d3d11va".to_owned())
        } else if name.contains("vaapi") {
            vaapi_device.clone()
        } else {
            None
        }
    };
    let mut entries = Vec::new();
    let mut push = |codec_name: &str, names: &[&'static str]| {
        for name in names {
            let present = codec::encoder::find_by_name(name).is_some();
            let mut opens_8bit = false;
            let mut opens_10bit = false;
            if present {
                if matches!(*name, "h264_vaapi" | "hevc_vaapi" | "av1_vaapi") {
                    opens_8bit = if *name == "h264_vaapi" {
                        vaapi_answers()
                    } else {
                        vaapi_encoder_answers(name, format::Pixel::NV12, 64, 64).is_ok()
                    };
                    opens_10bit = encoder_accepts_pixel_format(name, format::Pixel::P010LE)
                        || encoder_accepts_pixel_format(name, format::Pixel::YUV420P10LE);
                } else if hardware_device_type(name).is_some() && !hardware_device_available(name) {
                    opens_8bit = false;
                    opens_10bit = false;
                } else {
                    opens_8bit = probe_supports_pixel(name, false);
                    opens_10bit = probe_supports_pixel(name, true);
                }
            }
            // Media Foundation (`*_mf`) always has a software MFT on Windows;
            // the probe does not label it hardware until a hardware-MFT signal
            // is proven (measured 2026-11 on the Windows host: forcing
            // hw_encoding=1 produced a broken stream and the software MFT
            // answered, so an open is not a hardware verdict).
            let hardware = present && !name.contains("_mf") && is_hardware_encoder(name);
            entries.push(EncoderProbeEntry {
                encoder: (*name).to_owned(),
                codec: codec_name.to_owned(),
                vendor: vendor_for(name),
                device: device_for(name),
                present,
                opens_8bit,
                opens_10bit,
                max_dimension: hardware_encoder_max_dimension(name),
                hardware,
            });
        }
    };
    push("h264", h264_encoder_candidates());
    push("hevc", hevc_encoder_candidates());
    push("av1", av1_encoder_candidates());
    push("vp9", &["libvpx-vp9"]);
    // The closure borrows are done; the table owns its strings.
    let _ = vendor_for;
    let _ = device_for;
    if let Some(level) = previous_log_level {
        ffmpeg::util::log::set_level(level);
    } else {
        ffmpeg::util::log::set_level(ffmpeg::util::log::Level::Info);
    }
    EncoderProbeTable { entries }
}

fn table_entry(name: &str) -> Option<&'static or_platform::EncoderProbeEntry> {
    encoder_probe_table()
        .entries
        .iter()
        .find(|entry| entry.encoder == name)
}

/// Whether the probe table says `name` runs on hardware on this host.
fn table_entry_is_hardware(name: &str) -> bool {
    table_entry(name).is_some_and(entry_is_hardware)
}

fn table_supports_pixel(name: &str, bit_depth: u8) -> bool {
    table_entry(name).is_some_and(|entry| {
        entry.present
            && if bit_depth >= 10 {
                entry.opens_10bit
            } else {
                entry.opens_8bit
            }
    })
}

/// What an export writer needs, in one value.
pub struct ExportWriterOptions<'a> {
    pub profile: FfmpegExportProfile,
    pub quality: ExportQuality,
    /// The machine's chosen performance profile; decides which encoder opens
    /// when no explicit one is requested.
    pub performance: or_core::PerformanceProfile,
    /// An encoder the person picked explicitly. It wins whenever it opens.
    pub preferred_h264_encoder: Option<&'a str>,
    pub width: u32,
    pub height: u32,
    pub frame_rate_numerator: u32,
    pub frame_rate_denominator: u32,
    /// Extended per-job encoding choices (bit depth, audio, custom FPS/size).
    pub settings: or_core::ExportSettings,
}

/// Compatibility name for the previous software-only profile type.
pub type SoftwareExportProfile = FfmpegExportProfile;

/// Which 10-bit pixel layout the writer's encoder takes from the GPU.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Yuv10EncoderLayout {
    /// Semi-planar 10-bit (VAAPI HEVC/H.264 main10).
    P010Le,
    /// Planar 10-bit (libx264/libx265/ProRes-like software 4:2:0).
    Planar420P10Le,
}

/// Bounded-memory FFmpeg writer for the supported export profiles.
///
/// Output is encoded in a private sibling staging directory and atomically moved
/// into place only after both streams and the container trailer are complete.
pub struct FfmpegExportWriter {
    destination: PathBuf,
    staging_directory: PathBuf,
    staging_file: PathBuf,
    output: Option<format::context::Output>,
    video_encoder: VideoEncoder,
    audio_encoder: Option<AudioEncoder>,
    pixel_format: format::Pixel,
    /// The encoder this writer settled on, so a caller or a test can tell which
    /// host path an export took.
    video_encoder_name: String,
    /// Why that encoder was picked, when the profile asked for a decision.
    encoding_plan: Option<or_core::ExportEncodingPlan>,
    /// Set when the video encoder reads GPU surfaces; the writer uploads every
    /// rendered frame into this pool before sending it.
    hardware_frames: Option<HardwareFrames>,
    video_scaler: Option<SwsScaler>,
    video_stream: usize,
    audio_stream: Option<usize>,
    video_time_base: ffmpeg::Rational,
    audio_time_base: ffmpeg::Rational,
    audio_kind: ExportAudioKind,
    audio_sample_rate: u32,
    audio_channels: usize,
    audio_frame_size: usize,
    audio_is_16_bit: bool,
    /// Canonical interleaved F32 samples at the output rate/channel count.
    pending_audio_f32: VecDeque<f32>,
    audio_resampler: Option<resampling::Context>,
    audio_frames_submitted: u64,
    audio_frames_encoded: u64,
    /// Set the first time a caller hands over an owned frame buffer; from then
    /// on the repack and colour conversion run one frame ahead of the encoder
    /// on this worker instead of inline.
    packed_prep: Option<PackedVideoPrep>,
    /// Reused NV12 picture for direct GPU-plane submissions.
    nv12_frame: Option<frame::Video>,
    /// Reused 10-bit picture for direct GPU-plane submissions.
    yuv10_frame: Option<frame::Video>,
    /// The frame the worker converted for the previous submission, waiting for
    /// its turn at the encoder.
    committed: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ExportAudioKind {
    None,
    Aac,
    Opus,
    Alac,
    Pcm16,
    Pcm24,
    Pcm32F,
}

struct ResolvedAudio {
    kind: ExportAudioKind,
    codec: Option<codec::Codec>,
    format: Sample,
    layout: ffmpeg::ChannelLayout<'static>,
    sample_rate: u32,
    channels: usize,
    bitrate_bps: Option<u32>,
}

fn resolve_audio(
    profile: FfmpegExportProfile,
    settings: &or_core::ExportSettings,
) -> Result<ResolvedAudio, ExportEncodeError> {
    let requested = settings
        .audio_codec
        .as_deref()
        .map(|value| value.trim().to_ascii_lowercase());
    if requested.as_deref() == Some("none") {
        return Ok(ResolvedAudio {
            kind: ExportAudioKind::None,
            codec: None,
            format: Sample::I16(Type::Packed),
            layout: ffmpeg::ChannelLayout::STEREO,
            sample_rate: settings.audio_sample_rate.max(8_000),
            channels: 2,
            bitrate_bps: None,
        });
    }
    let default_codec = match profile {
        FfmpegExportProfile::Mp4H264Aac
        | FfmpegExportProfile::Mp4H265Aac
        | FfmpegExportProfile::Mp4Av1Aac => "aac",
        FfmpegExportProfile::WebmVp9Opus | FfmpegExportProfile::WebmAv1Opus => "opus",
        FfmpegExportProfile::MatroskaFfv1PcmS16le | FfmpegExportProfile::ProresMovPcmS16le => "pcm",
    };
    let codec_name = requested.as_deref().unwrap_or(default_codec);
    let allowed = match profile {
        FfmpegExportProfile::Mp4H264Aac
        | FfmpegExportProfile::Mp4H265Aac
        | FfmpegExportProfile::Mp4Av1Aac => matches!(codec_name, "aac" | "alac"),
        FfmpegExportProfile::WebmVp9Opus | FfmpegExportProfile::WebmAv1Opus => codec_name == "opus",
        FfmpegExportProfile::MatroskaFfv1PcmS16le => {
            matches!(codec_name, "flac" | "pcm" | "opus")
        }
        FfmpegExportProfile::ProresMovPcmS16le => codec_name == "pcm",
    };
    if !allowed {
        return Err(ExportEncodeError(format!(
            "{} does not carry {codec_name} audio in this build; choose a codec the container supports",
            profile.container_name()
        )));
    }
    let channels = usize::try_from(settings.audio_channels_checked()).unwrap_or(2);
    let layout: ffmpeg::ChannelLayout<'static> = if channels == 1 {
        ffmpeg::ChannelLayout::MONO
    } else {
        ffmpeg::ChannelLayout::STEREO
    };
    let (kind, codec, format, sample_rate, bitrate_bps) = match codec_name {
        "aac" => {
            let codec = codec::encoder::find(codec::Id::AAC)
                .ok_or_else(|| ExportEncodeError("linked FFmpeg has no AAC encoder".to_owned()))?;
            let rate = match settings.audio_sample_rate {
                44_100 | 48_000 | 96_000 => settings.audio_sample_rate,
                0 => 48_000,
                other if other > 96_000 => 96_000,
                other => other,
            };
            let bitrate = settings.audio_bitrate_bps.unwrap_or(192_000).min(512_000);
            (
                ExportAudioKind::Aac,
                Some(codec),
                Sample::F32(Type::Planar),
                rate,
                Some(bitrate),
            )
        }
        "opus" => {
            let codec = codec::encoder::find_by_name("libopus").ok_or_else(|| {
                ExportEncodeError("linked FFmpeg has no libopus encoder".to_owned())
            })?;
            // Opus encodes internally at 48 kHz; every other rate is refused by
            // the encoder. The dialog locks this too, and the engine clamps so an
            // old or scripted caller cannot fail mid-export for a setting Opus
            // itself does not have.
            let bitrate = settings.audio_bitrate_bps.unwrap_or(128_000).min(256_000);
            (
                ExportAudioKind::Opus,
                Some(codec),
                Sample::I16(Type::Packed),
                48_000,
                Some(bitrate),
            )
        }
        "flac" => {
            let codec = codec::encoder::find(codec::Id::FLAC)
                .ok_or_else(|| ExportEncodeError("linked FFmpeg has no FLAC encoder".to_owned()))?;
            let rate = settings.audio_sample_rate.clamp(8_000, 192_000);
            let depth = settings.audio_bit_depth.as_str();
            let (kind, format) = if depth == "16" {
                (ExportAudioKind::Pcm16, Sample::I16(Type::Packed))
            } else {
                // FLAC stores up to 24-bit samples; 32f is clamped to the 24-bit
                // integer format FFmpeg's FLAC encoder carries.
                (ExportAudioKind::Pcm24, Sample::I32(Type::Packed))
            };
            (kind, Some(codec), format, rate, None)
        }
        "alac" => {
            let codec = codec::encoder::find(codec::Id::ALAC)
                .ok_or_else(|| ExportEncodeError("linked FFmpeg has no ALAC encoder".to_owned()))?;
            let rate = settings.audio_sample_rate.clamp(8_000, 192_000);
            let format = if settings.audio_bit_depth == "16" {
                Sample::I16(Type::Planar)
            } else {
                Sample::I32(Type::Planar)
            };
            (ExportAudioKind::Alac, Some(codec), format, rate, None)
        }
        "pcm" => {
            let rate = settings.audio_sample_rate.clamp(8_000, 192_000);
            let depth = settings.audio_bit_depth.as_str();
            let (kind, codec, format) = match depth {
                "24" => (
                    ExportAudioKind::Pcm24,
                    codec::encoder::find(codec::Id::PCM_S24LE).ok_or_else(|| {
                        ExportEncodeError("linked FFmpeg has no PCM S24LE encoder".to_owned())
                    })?,
                    Sample::I32(Type::Packed),
                ),
                "32f" => (
                    ExportAudioKind::Pcm32F,
                    codec::encoder::find(codec::Id::PCM_F32LE).ok_or_else(|| {
                        ExportEncodeError("linked FFmpeg has no PCM F32LE encoder".to_owned())
                    })?,
                    Sample::F32(Type::Packed),
                ),
                _ => (
                    ExportAudioKind::Pcm16,
                    codec::encoder::find(codec::Id::PCM_S16LE).ok_or_else(|| {
                        ExportEncodeError("linked FFmpeg has no PCM S16LE encoder".to_owned())
                    })?,
                    Sample::I16(Type::Packed),
                ),
            };
            (kind, Some(codec), format, rate, None)
        }
        _ => unreachable!("container compatibility checked above"),
    };
    Ok(ResolvedAudio {
        kind,
        codec,
        format,
        layout,
        sample_rate,
        channels,
        bitrate_bps,
    })
}

fn video_quality_crf(quality: or_core::ExportQuality) -> u32 {
    match quality {
        or_core::ExportQuality::Speed => 28,
        or_core::ExportQuality::Balanced => 24,
        or_core::ExportQuality::Quality => 20,
        or_core::ExportQuality::High => 16,
        or_core::ExportQuality::Master => 10,
    }
}

fn resolved_video_bitrate(
    width: u32,
    height: u32,
    quality: or_core::ExportQuality,
    settings: &or_core::ExportSettings,
) -> u64 {
    settings
        .video_bitrate_bps
        .unwrap_or_else(|| video_bitrate(width, height, quality))
}

fn x264_preset(quality: or_core::ExportQuality) -> &'static str {
    match quality {
        or_core::ExportQuality::Speed => "veryfast",
        or_core::ExportQuality::Balanced => "faster",
        or_core::ExportQuality::Quality => "medium",
        or_core::ExportQuality::High => "slow",
        or_core::ExportQuality::Master => "veryslow",
    }
}

fn x265_preset(quality: or_core::ExportQuality) -> &'static str {
    match quality {
        or_core::ExportQuality::Speed => "fast",
        or_core::ExportQuality::Balanced => "medium",
        or_core::ExportQuality::Quality => "medium",
        or_core::ExportQuality::High => "slow",
        or_core::ExportQuality::Master => "veryslow",
    }
}

fn svtav1_preset(quality: or_core::ExportQuality) -> &'static str {
    match quality {
        or_core::ExportQuality::Speed => "12",
        or_core::ExportQuality::Balanced => "10",
        or_core::ExportQuality::Quality => "8",
        or_core::ExportQuality::High => "6",
        or_core::ExportQuality::Master => "4",
    }
}

/// Compatibility names retained for existing callers.
pub type FfmpegSoftwareExportWriter = FfmpegExportWriter;
pub type MatroskaFfv1PcmS16leWriter = FfmpegExportWriter;

/// Whether the conversion of the next frame may run beside the encoder.
///
/// `OR_EXPORT_PREP=inline` turns the pipeline off and leaves the serial writer
/// in place; it exists for paired measurements on a single binary.
fn prep_pipeline_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| {
        !std::env::var("OR_EXPORT_PREP").is_ok_and(|value| value.trim() == "inline")
    })
}

/// How many prepared frames the writer may hold before it encodes the oldest.
///
/// One is enough: the oldest prepared frame is exactly the frame the encoder
/// wants next, and keeping only it bounds the memory the pipeline adds to the
/// size of a single picture.
const PACKED_PREP_DEPTH: usize = 1;

/// One job for the prep worker: a packed frame and the timestamp it must carry.
enum PrepJob {
    Frame { pixels: Vec<u8>, pts: i64 },
    Stop,
}

/// Repacks and colour-converts packed 32-bit frames one frame ahead of the
/// encoder.
///
/// `SwsScaler` owns a raw `SwsContext` and is not `Send`, so a scaler
/// cannot be shared with this thread; the worker builds its own. The writer
/// keeps its inline scaler untouched for the paths that cannot pipeline.
struct PackedVideoPrep {
    jobs: mpsc::SyncSender<PrepJob>,
    prepared: mpsc::Receiver<Result<frame::Video, ExportEncodeError>>,
    worker: Option<thread::JoinHandle<()>>,
    submitted: u64,
    taken: u64,
}

impl PackedVideoPrep {
    fn start(
        pixel_format: format::Pixel,
        width: u32,
        height: u32,
    ) -> Result<Self, ExportEncodeError> {
        let (job_sender, job_receiver) = mpsc::sync_channel::<PrepJob>(2);
        let (prepared_sender, prepared_receiver) =
            mpsc::sync_channel::<Result<frame::Video, ExportEncodeError>>(2);
        let worker = thread::Builder::new()
            .name("or-export-prep".to_owned())
            .spawn(move || {
                // The scaler is built here because it is not `Send`: it owns a
                // raw `SwsContext`, and it must live and die on this thread.
                let mut scaler = match yuv_scaler(width, height, pixel_format) {
                    Ok(scaler) => scaler,
                    Err(error) => {
                        let _ = prepared_sender.send(Err(error));
                        return;
                    }
                };
                while let Ok(job) = job_receiver.recv() {
                    let PrepJob::Frame { pixels, pts } = job else {
                        break;
                    };
                    let mut prepared = repack_packed_frame(
                        Some(&mut scaler),
                        pixel_format,
                        &pixels,
                        width,
                        height,
                    );
                    if let Ok(frame) = prepared.as_mut() {
                        frame.set_pts(Some(pts));
                    }
                    if prepared_sender.send(prepared).is_err() {
                        break;
                    }
                }
            })
            .map_err(|error| {
                ExportEncodeError(format!(
                    "could not start the export preparation worker: {error}"
                ))
            })?;
        Ok(Self {
            jobs: job_sender,
            prepared: prepared_receiver,
            worker: Some(worker),
            submitted: 0,
            taken: 0,
        })
    }

    fn in_flight(&self) -> usize {
        (self.submitted - self.taken) as usize
    }

    fn has_work(&self) -> bool {
        self.submitted > self.taken
    }

    fn submit(&mut self, pixels: Vec<u8>, pts: i64) -> Result<(), ExportEncodeError> {
        self.jobs
            .send(PrepJob::Frame { pixels, pts })
            .map_err(|_| ExportEncodeError("the export preparation worker stopped".to_owned()))?;
        self.submitted += 1;
        Ok(())
    }

    fn take(&mut self) -> Result<frame::Video, ExportEncodeError> {
        let prepared = self
            .prepared
            .recv()
            .map_err(|_| ExportEncodeError("the export preparation worker stopped".to_owned()))?;
        self.taken += 1;
        prepared
    }
}

impl Drop for PackedVideoPrep {
    fn drop(&mut self) {
        let _ = self.jobs.send(PrepJob::Stop);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Repacks a packed 32-bit frame into the encoder's picture and, when the
/// profile converts colour, runs the scaler that produces its planar format.
///
/// The compositor hands over RGBA. A profile that takes RGB reads the words as
/// they are; a profile that wants BGRA repacks them here, one masked 32-bit
/// word per pixel instead of a byte-wise swap.
fn repack_packed_frame(
    scaler: Option<&mut SwsScaler>,
    pixel_format: format::Pixel,
    rgba: &[u8],
    width: u32,
    height: u32,
) -> Result<frame::Video, ExportEncodeError> {
    let packed_format = if pixel_format == format::Pixel::BGRA {
        format::Pixel::BGRA
    } else {
        format::Pixel::RGBA
    };
    let mut encoded = frame::Video::new(packed_format, width, height);
    let stride = encoded.stride(0);
    let row_bytes = width as usize * 4;
    let destination = encoded.data_mut(0);
    let swap_channels = packed_format == format::Pixel::BGRA;
    for (source_row, target_row) in rgba
        .chunks_exact(row_bytes)
        .zip(destination.chunks_mut(stride))
        .take(height as usize)
    {
        let target = &mut target_row[..row_bytes];
        if !swap_channels {
            target.copy_from_slice(source_row);
            continue;
        }
        for (source, target) in source_row
            .as_chunks::<4>()
            .0
            .iter()
            .zip(target.as_chunks_mut::<4>().0.iter_mut())
        {
            // RGBA -> BGRA: swap the outer two bytes and keep green and alpha
            // where they are.
            let word = u32::from_ne_bytes(*source);
            let swapped =
                (word & 0xFF00_FF00) | ((word & 0x0000_00FF) << 16) | ((word >> 16) & 0xFF);
            *target = swapped.to_ne_bytes();
        }
    }
    let Some(scaler) = scaler else {
        return Ok(encoded);
    };
    let mut converted = frame::Video::new(pixel_format, width, height);
    scaler.run(&encoded, &mut converted)?;
    converted.set_color_space(ffmpeg::color::Space::BT709);
    converted.set_color_range(ffmpeg::color::Range::MPEG);
    converted.set_color_primaries(ffmpeg::color::Primaries::BT709);
    converted.set_color_transfer_characteristic(ffmpeg::color::TransferCharacteristic::BT709);
    Ok(converted)
}

impl FfmpegExportWriter {
    /// Opens a Matroska destination using FFV1 video and stereo PCM S16LE audio.
    pub fn create(
        destination: impl AsRef<Path>,
        width: u32,
        height: u32,
        frame_rate_numerator: u32,
        frame_rate_denominator: u32,
    ) -> Result<Self, ExportEncodeError> {
        Self::create_with_profile(
            destination,
            FfmpegExportProfile::MatroskaFfv1PcmS16le,
            width,
            height,
            frame_rate_numerator,
            frame_rate_denominator,
        )
    }

    pub fn create_with_profile(
        destination: impl AsRef<Path>,
        profile: FfmpegExportProfile,
        width: u32,
        height: u32,
        frame_rate_numerator: u32,
        frame_rate_denominator: u32,
    ) -> Result<Self, ExportEncodeError> {
        Self::create_with_profile_and_quality(
            destination,
            profile,
            ExportQuality::Quality,
            width,
            height,
            frame_rate_numerator,
            frame_rate_denominator,
        )
    }

    /// Opens a destination with an explicit quality preference.
    ///
    /// `Quality` spends encoding time and bytes on a cleaner picture; `Speed`
    /// spends as little as possible. A lossless profile ignores the preference
    /// because it has no rate control to trade.
    pub fn create_with_profile_and_quality(
        destination: impl AsRef<Path>,
        profile: FfmpegExportProfile,
        quality: ExportQuality,
        width: u32,
        height: u32,
        frame_rate_numerator: u32,
        frame_rate_denominator: u32,
    ) -> Result<Self, ExportEncodeError> {
        Self::create_with_options(
            destination,
            ExportWriterOptions {
                profile,
                quality,
                performance: or_core::PerformanceProfile::Automatic,
                preferred_h264_encoder: None,
                width,
                height,
                frame_rate_numerator,
                frame_rate_denominator,
                settings: or_core::ExportSettings::default(),
            },
        )
    }

    /// Opens a destination with the machine's performance profile and an
    /// optional encoder the person chose.
    ///
    /// The encoder decision happens here, once per job. Nothing in the frame
    /// loop asks the hardware again, so a slow probe never turns into a
    /// per-frame tax.
    pub fn create_with_options(
        destination: impl AsRef<Path>,
        options: ExportWriterOptions<'_>,
    ) -> Result<Self, ExportEncodeError> {
        let ExportWriterOptions {
            profile,
            quality,
            performance,
            preferred_h264_encoder,
            width,
            height,
            frame_rate_numerator,
            frame_rate_denominator,
            settings,
        } = options;
        ffmpeg::init().map_err(ExportEncodeError::from)?;
        if width == 0 || height == 0 || frame_rate_numerator == 0 || frame_rate_denominator == 0 {
            return Err(ExportEncodeError(
                "export dimensions and frame rate must be nonzero".to_owned(),
            ));
        }
        if !matches!(profile, FfmpegExportProfile::MatroskaFfv1PcmS16le)
            && (!width.is_multiple_of(2) || !height.is_multiple_of(2))
        {
            return Err(ExportEncodeError(
                "WebM, MP4 and QuickTime export require even video dimensions".to_owned(),
            ));
        }
        let destination = destination.as_ref().to_path_buf();
        if destination.is_dir() {
            return Err(ExportEncodeError(EXPORT_DESTINATION_IS_A_FOLDER.to_owned()));
        }
        let audio = resolve_audio(profile, &settings)?;
        let staging_directory = create_staging_directory(&destination)?;
        let mut staging_guard = StagingDirectoryGuard::new(staging_directory.clone());
        let bit_depth = if profile == FfmpegExportProfile::ProresMovPcmS16le
            || settings.video_bit_depth >= 10
        {
            10
        } else {
            8
        };
        let (container, staging_name) = match profile {
            FfmpegExportProfile::MatroskaFfv1PcmS16le => ("matroska", "output.mkv"),
            FfmpegExportProfile::WebmVp9Opus | FfmpegExportProfile::WebmAv1Opus => {
                ("webm", "output.webm")
            }
            FfmpegExportProfile::Mp4H264Aac
            | FfmpegExportProfile::Mp4H265Aac
            | FfmpegExportProfile::Mp4Av1Aac => ("mp4", "output.mp4"),
            FfmpegExportProfile::ProresMovPcmS16le => ("mov", "output.mov"),
        };
        // Resolve the video encoder, its source pixel format and any VAAPI pool.
        let mut notes: Vec<String> = Vec::new();
        let mut encoding_plan: Option<or_core::ExportEncodingPlan> = None;
        let (video_codec, video_encoder_name, pixel_format, mut hardware_frames): (
            codec::Codec,
            String,
            format::Pixel,
            Option<HardwareFrames>,
        ) = match profile {
            FfmpegExportProfile::Mp4H264Aac => {
                let mut candidates = probe_h264_encoders();
                or_core::apply_canvas_floor(&mut candidates, width, height);
                for candidate in &mut candidates {
                    if !candidate.present || !candidate.opens {
                        continue;
                    }
                    let max = hardware_encoder_max_dimension(&candidate.name);
                    if max > 0 && (width > max || height > max) {
                        candidate.opens = false;
                        candidate.note = Some(if candidate.name == "h264_videotoolbox" {
                            format!(
                                "h264_videotoolbox accepts at most {max}x{max} here and this export is \
                                 {width}x{height}; this LGPL build carries no libx264, so export \
                                 WebM (VP9) or HEVC (hevc_videotoolbox) instead"
                            )
                        } else {
                            format!(
                                "{} accepts at most {max}x{max} here and this export is {width}x{height}; using a software fallback",
                                candidate.name
                            )
                        });
                    }
                    if bit_depth >= 10
                        && table_entry_is_hardware(&candidate.name)
                        && !table_supports_pixel(&candidate.name, 10)
                    {
                        candidate.opens = false;
                        // Name the consequence, not just the cause: a surface that
                        // prints this line is telling a person their 10-bit H.264
                        // export fell back to the CPU. When this host's HEVC encoder
                        // takes 10-bit on the GPU, point at it — HEVC 10-bit was
                        // measured ~16.5 fps against libx264 10-bit's 15.8 on the
                        // 60 s 1080p benchmark.
                        let hevc_name = if table_supports_pixel("hevc_vaapi", 10) {
                            Some("hevc_vaapi")
                        } else if table_supports_pixel("hevc_nvenc", 10) {
                            Some("hevc_nvenc")
                        } else if table_supports_pixel("hevc_videotoolbox", 10) {
                            Some("hevc_videotoolbox")
                        } else {
                            None
                        };
                        let suggestion = if let Some(name) = hevc_name {
                            format!("; use H.265/HEVC 10-bit for GPU encoding ({name})")
                        } else if candidate.name == "h264_videotoolbox" {
                            "; this LGPL build carries no libx264, so export WebM (VP9) instead"
                                .to_owned()
                        } else {
                            String::new()
                        };
                        candidate.note = Some(if candidate.name == "h264_videotoolbox" {
                            format!(
                                "no 10-bit H.264 encoder on this host — VideoToolbox H.264 is \
                                 8-bit only{suggestion}"
                            )
                        } else {
                            format!(
                                "no 10-bit H.264 profile on this host — libx264 encodes 10-bit on \
                                 the CPU (about 1.5x slower){suggestion}"
                            )
                        });
                    }
                }
                let mut plan = or_core::plan_h264_encoding_for(
                    performance,
                    preferred_h264_encoder,
                    &candidates,
                    bit_depth,
                    width,
                    height,
                );
                notes.extend(plan.notes.clone());
                let mut pick = pick_h264_encoder(&plan)?;
                let mut name = pick.encoder.name().to_owned();
                let mut source_format = if bit_depth >= 10 {
                    if name == "h264_nvenc" {
                        format::Pixel::P010LE
                    } else {
                        format::Pixel::YUV420P10LE
                    }
                } else {
                    format::Pixel::NV12
                };
                let pool = if pick.vaapi {
                    match HardwareFrames::vaapi_with_format(width, height, source_format) {
                        Ok(pool) => Some(pool),
                        Err(error) => {
                            // The one runtime safety net: the frozen hardware lane
                            // failed on this job (device lost/profile refused), so go
                            // straight to the software lane chosen in MachineProfile.
                            let fallback = crate::software_encoder_fallback("h264", bit_depth);
                            eprintln!(
                                "OR_ENCODE_FALLBACK h264 {name} failed at runtime ({error}); using {fallback}"
                            );
                            let fallback_encoder = codec::encoder::find_by_name(&fallback)
                                .ok_or_else(|| ExportEncodeError(format!(
                                    "hardware encoder failed ({error}) and software fallback {fallback} is missing"
                                )))?;
                            source_format = if bit_depth >= 10 {
                                format::Pixel::YUV420P10LE
                            } else {
                                format::Pixel::NV12
                            };
                            plan.h264_encoder = Some(fallback.clone());
                            plan.hardware = false;
                            plan.software = true;
                            plan.fallback = Some(error.to_string());
                            plan.notes.push(format!(
                                "{name} failed at runtime ({error}); using software {fallback}"
                            ));
                            name = fallback;
                            pick = H264Pick {
                                encoder: fallback_encoder,
                                vaapi: false,
                            };
                            None
                        }
                    }
                } else {
                    None
                };
                encoding_plan = Some(plan);
                (pick.encoder, name, source_format, pool)
            }
            FfmpegExportProfile::Mp4H265Aac
            | FfmpegExportProfile::WebmAv1Opus
            | FfmpegExportProfile::Mp4Av1Aac => {
                let candidates = candidate_encoder_names(profile);
                let mut chosen: Option<(String, codec::Codec, format::Pixel)> = None;
                for name in candidates {
                    let Some(encoder) = codec::encoder::find_by_name(name) else {
                        continue;
                    };
                    let max = hardware_encoder_max_dimension(name);
                    if max > 0 && (width > max || height > max) {
                        notes.push(format!(
                            "{name} accepts at most {max}x{max} here; skipped for {width}x{height}"
                        ));
                        continue;
                    }
                    let source_format = hardware_source_format(name, bit_depth);
                    if !table_supports_pixel(name, bit_depth) {
                        notes.push(format!(
                            "{name} did not open for {bit_depth}-bit {source_format:?}"
                        ));
                        continue;
                    }
                    chosen = Some((name.to_owned(), encoder, source_format));
                    break;
                }
                let Some((name, encoder, source_format)) = chosen else {
                    return Err(ExportEncodeError(format!(
                        "no usable {} encoder for this export on this host{}",
                        if profile == FfmpegExportProfile::Mp4H265Aac {
                            "HEVC/H.265"
                        } else {
                            "AV1"
                        },
                        if notes.is_empty() {
                            String::new()
                        } else {
                            format!(" ({})", notes.join("; "))
                        }
                    )));
                };
                let mut name = name;
                let mut encoder = encoder;
                let mut source_format = source_format;
                let vaapi = is_vaapi_encoder(&name);
                let mut fallback_reason: Option<String> = None;
                let pool = if vaapi {
                    match HardwareFrames::vaapi_with_format(width, height, source_format) {
                        Ok(pool) => Some(pool),
                        Err(error) => {
                            let codec_name = if profile == FfmpegExportProfile::Mp4H265Aac {
                                "hevc"
                            } else {
                                "av1"
                            };
                            let fallback = crate::software_encoder_fallback(codec_name, bit_depth);
                            eprintln!(
                                "OR_ENCODE_FALLBACK {codec_name} {name} failed at runtime ({error}); using {fallback}"
                            );
                            let fallback_encoder =
                                codec::encoder::find_by_name(&fallback).ok_or_else(|| {
                                    ExportEncodeError(format!(
                                        "hardware encoder failed ({error}) and software fallback {fallback} is missing"
                                    ))
                                })?;
                            source_format = if bit_depth >= 10 {
                                format::Pixel::YUV420P10LE
                            } else {
                                format::Pixel::YUV420P
                            };
                            notes.push(format!(
                                "{name} failed at runtime ({error}); using software {fallback}"
                            ));
                            fallback_reason = Some(error.to_string());
                            name = fallback;
                            encoder = fallback_encoder;
                            None
                        }
                    }
                } else {
                    None
                };
                encoding_plan = Some(or_core::ExportEncodingPlan {
                    profile: performance,
                    h264_encoder: Some(name.clone()),
                    hardware: table_entry_is_hardware(&name),
                    software: !table_entry_is_hardware(&name),
                    fallback: fallback_reason,
                    notes: notes.clone(),
                });
                (encoder, name, source_format, pool)
            }
            FfmpegExportProfile::WebmVp9Opus => {
                let encoder = codec::encoder::find_by_name("libvpx-vp9").ok_or_else(|| {
                    ExportEncodeError("linked FFmpeg has no libvpx VP9 encoder".to_owned())
                })?;
                let source_format = if bit_depth >= 10 {
                    format::Pixel::YUV420P10LE
                } else {
                    format::Pixel::YUV420P
                };
                if !table_supports_pixel("libvpx-vp9", bit_depth) {
                    return Err(ExportEncodeError(format!(
                        "this build's VP9 encoder does not support {bit_depth}-bit video; choose 8-bit or another codec"
                    )));
                }
                (encoder, "libvpx-vp9".to_owned(), source_format, None)
            }
            FfmpegExportProfile::MatroskaFfv1PcmS16le => {
                let encoder = codec::encoder::find(codec::Id::FFV1).ok_or_else(|| {
                    ExportEncodeError("linked FFmpeg has no FFV1 encoder".to_owned())
                })?;
                (encoder, "ffv1".to_owned(), format::Pixel::BGRA, None)
            }
            FfmpegExportProfile::ProresMovPcmS16le => {
                let prores_profile = settings
                    .prores_profile
                    .as_deref()
                    .unwrap_or("hq")
                    .to_ascii_lowercase();
                let software = codec::encoder::find_by_name("prores").ok_or_else(|| {
                    ExportEncodeError("linked FFmpeg has no ProRes encoder".to_owned())
                })?;
                // Apple Silicon's VideoToolbox ProRes is the hardware lane for
                // the 4:2:2 profiles; it takes p210le (the 4:2:2 10-bit packed
                // format) and uses the same numeric profile option. The 4:4:4
                // profiles keep the software encoder: VideoToolbox ProRes does
                // not carry the alpha channel `4444` is chosen for, so a 4444
                // export through it would silently lose transparency.
                let is_4444 = matches!(prores_profile.as_str(), "4444" | "4444xq");
                let hardware = if is_4444 || !prores_videotoolbox_opens(&prores_profile) {
                    None
                } else {
                    codec::encoder::find_by_name("prores_videotoolbox")
                };
                match hardware {
                    Some(encoder) => (
                        encoder,
                        "prores_videotoolbox".to_owned(),
                        format::Pixel::P210LE,
                        None,
                    ),
                    None => {
                        let source_format = if is_4444 {
                            format::Pixel::YUVA444P10LE
                        } else {
                            format::Pixel::YUV422P10LE
                        };
                        (software, "prores".to_owned(), source_format, None)
                    }
                }
            }
        };
        let video_scaler = if pixel_format == format::Pixel::BGRA {
            None
        } else {
            Some(yuv_scaler(width, height, pixel_format)?)
        };
        let staging_file = staging_directory.join(staging_name);
        let mut output =
            format::output_as(&staging_file, container).map_err(ExportEncodeError::from)?;
        let global_header = output
            .format()
            .flags()
            .contains(format::Flags::GLOBAL_HEADER);
        let rate_num = i32::try_from(frame_rate_numerator)
            .map_err(|_| ExportEncodeError("sequence frame rate is out of range".to_owned()))?;
        let rate_den = i32::try_from(frame_rate_denominator)
            .map_err(|_| ExportEncodeError("sequence frame rate is out of range".to_owned()))?;
        let video_time_base = ffmpeg::Rational::new(rate_den, rate_num);
        let audio_time_base = ffmpeg::Rational::new(
            1,
            i32::try_from(audio.sample_rate)
                .map_err(|_| ExportEncodeError("audio sample rate is out of range".to_owned()))?,
        );

        let mut video_context = codec::context::Context::new_with_codec(video_codec)
            .encoder()
            .video()
            .map_err(ExportEncodeError::from)?;
        video_context.set_width(width);
        video_context.set_height(height);
        video_context.set_format(pixel_format);
        video_context.set_time_base(video_time_base);
        video_context.set_frame_rate(Some(ffmpeg::Rational::new(rate_num, rate_den)));
        if global_header {
            video_context.set_flags(codec::Flags::GLOBAL_HEADER);
        }
        if matches!(
            profile,
            FfmpegExportProfile::WebmVp9Opus
                | FfmpegExportProfile::Mp4H264Aac
                | FfmpegExportProfile::Mp4H265Aac
                | FfmpegExportProfile::WebmAv1Opus
                | FfmpegExportProfile::Mp4Av1Aac
                | FfmpegExportProfile::ProresMovPcmS16le
        ) {
            video_context.set_colorspace(ffmpeg::color::Space::BT709);
            video_context.set_color_range(ffmpeg::color::Range::MPEG);
            // SAFETY: the encoder context is owned by `video_context` and is not
            // open yet, so no encoder thread is reading these fields.
            unsafe {
                let context = video_context.as_mut_ptr();
                (*context).color_primaries = ffmpeg::color::Primaries::BT709.into();
                (*context).color_trc = ffmpeg::color::TransferCharacteristic::BT709.into();
            }
        }
        let mut options_dict = Dictionary::new();
        let crf_setting = settings.video_crf;
        let video_bitrate = resolved_video_bitrate(width, height, quality, &settings);
        let speed_preset = settings.encode_preset.as_deref().map(str::trim);
        match video_encoder_name.as_str() {
            "libvpx-vp9" => {
                let (deadline, cpu_used, crf) = vp9_settings(quality);
                options_dict.set("deadline", deadline);
                options_dict.set("cpu-used", speed_preset.unwrap_or(cpu_used));
                if let Some(crf) = crf_setting {
                    options_dict.set("crf", crf.to_string());
                    options_dict.set("b", "0");
                } else if settings.video_bitrate_bps.is_some() {
                    options_dict.set("b", video_bitrate.to_string());
                } else {
                    options_dict.set("crf", crf);
                    options_dict.set("b", "0");
                }
                let threads = crate::machine_profile().threads.libvpx.max(1) as usize;
                options_dict.set("threads", threads.to_string());
                options_dict.set("row-mt", "1");
                let (tile_columns, tile_rows) = vp9_tiles(width, height, quality);
                options_dict.set("tile-columns", tile_columns.to_string());
                options_dict.set("tile-rows", tile_rows.to_string());
                options_dict.set(
                    "g",
                    keyframe_interval_frames(frame_rate_numerator, frame_rate_denominator)
                        .to_string(),
                );
            }
            "libx264" => {
                options_dict.set("preset", speed_preset.unwrap_or(x264_preset(quality)));
                if let Some(crf) = crf_setting {
                    options_dict.set("crf", crf.to_string());
                } else {
                    options_dict.set("b", video_bitrate.to_string());
                }
                options_dict.set(
                    "g",
                    keyframe_interval_frames(frame_rate_numerator, frame_rate_denominator)
                        .to_string(),
                );
                // Diagnostic knob for the 10-bit CPU fallback: libx264's default
                // thread count on this host allocated ~2.9 GB RSS at 1080p,
                // against ~2.1 GB with 8 threads (32.7 s vs 30.1 s wall). Kept as
                // an override rather than lowering the shipped default.
                let x264_threads = std::env::var("OR_X264_THREADS")
                    .ok()
                    .and_then(|raw| raw.trim().parse::<u32>().ok())
                    .filter(|threads| *threads > 0)
                    .unwrap_or_else(|| crate::machine_profile().threads.libx264.max(1));
                options_dict.set("threads", x264_threads.to_string());
                if width > 4096 || height > 4096 {
                    options_dict.set("level", "6.2");
                }
            }
            "libx265" => {
                options_dict.set("preset", speed_preset.unwrap_or(x265_preset(quality)));
                options_dict.set(
                    "crf",
                    crf_setting
                        .unwrap_or_else(|| video_quality_crf(quality).min(51))
                        .to_string(),
                );
                options_dict.set(
                    "g",
                    keyframe_interval_frames(frame_rate_numerator, frame_rate_denominator)
                        .to_string(),
                );
            }
            "libsvtav1" => {
                options_dict.set("preset", speed_preset.unwrap_or(svtav1_preset(quality)));
                options_dict.set(
                    "crf",
                    crf_setting
                        .unwrap_or_else(|| video_quality_crf(quality).min(63))
                        .to_string(),
                );
            }
            "libaom-av1" => {
                options_dict.set(
                    "cpu-used",
                    if quality == or_core::ExportQuality::Speed {
                        "8"
                    } else {
                        "4"
                    },
                );
                options_dict.set(
                    "crf",
                    crf_setting
                        .unwrap_or_else(|| video_quality_crf(quality).min(63))
                        .to_string(),
                );
                if settings.video_bitrate_bps.is_some() && crf_setting.is_none() {
                    options_dict.set("b", video_bitrate.to_string());
                }
            }
            "h264_nvenc" | "hevc_nvenc" | "av1_nvenc" => {
                options_dict.set("preset", speed_preset.unwrap_or(nvenc_preset(quality)));
                if let Some(crf) = crf_setting {
                    options_dict.set("rc", "constqp");
                    options_dict.set("qp", crf.to_string());
                } else {
                    options_dict.set("rc", "vbr");
                    options_dict.set("b", video_bitrate.to_string());
                }
                options_dict.set(
                    "g",
                    keyframe_interval_frames(frame_rate_numerator, frame_rate_denominator)
                        .to_string(),
                );
                if video_encoder_name == "hevc_nvenc" && bit_depth >= 10 {
                    options_dict.set("profile", "main10");
                }
            }
            "h264_vaapi" | "hevc_vaapi" | "av1_vaapi" => {
                options_dict.set("quality", vaapi_quality(quality).to_string());
                if video_encoder_name == "h264_vaapi" && vaapi_low_power_available() {
                    options_dict.set("low_power", "1");
                }
                let depth = std::env::var("OR_VAAPI_ASYNC_DEPTH")
                    .ok()
                    .and_then(|value| value.parse::<u32>().ok())
                    .filter(|depth| *depth > 0)
                    .unwrap_or(VAAPI_ASYNC_DEPTH);
                options_dict.set("async_depth", depth.to_string());
                if let Some(crf) = crf_setting {
                    options_dict.set("rc_mode", "CQP");
                    options_dict.set("qp", crf.to_string());
                } else {
                    options_dict.set("b", video_bitrate.to_string());
                }
                options_dict.set(
                    "g",
                    keyframe_interval_frames(frame_rate_numerator, frame_rate_denominator)
                        .to_string(),
                );
                if video_encoder_name == "hevc_vaapi" && bit_depth >= 10 {
                    options_dict.set("profile", "main10");
                }
                if let Ok(raw) = std::env::var("OR_VAAPI_OPTIONS") {
                    for pair in raw.split(',').filter(|pair| !pair.is_empty()) {
                        if let Some((key, value)) = pair.split_once('=') {
                            options_dict.set(key.trim(), value.trim());
                        }
                    }
                }
            }
            "ffv1" => {
                let threads = (crate::machine_profile().threads.libvpx.max(1) as usize)
                    .clamp(1, FFV1_MAX_THREADS);
                options_dict.set("threads", threads.to_string());
                options_dict.set("thread_type", "slice");
            }
            "prores" => {
                let prores_profile = settings
                    .prores_profile
                    .as_deref()
                    .unwrap_or("hq")
                    .to_ascii_lowercase();
                let profile_name = match prores_profile.as_str() {
                    "proxy" | "422_proxy" => "0",
                    "lt" | "422_lt" => "1",
                    "422" | "standard" => "2",
                    "4444" => "4",
                    "4444xq" => "5",
                    "hq" | "422_hq" => "3",
                    _ => "3",
                };
                options_dict.set("profile", profile_name);
                options_dict.set("vendor", "fmpg");
            }
            "prores_videotoolbox" => {
                // The VideoToolbox ProRes encoder takes the same numeric
                // profile option (0..5) as the software one.
                let prores_profile = settings
                    .prores_profile
                    .as_deref()
                    .unwrap_or("hq")
                    .to_ascii_lowercase();
                options_dict.set("profile", prores_profile_number(&prores_profile));
            }
            _ => {}
        }
        if let Some(pool) = hardware_frames.as_ref() {
            // SAFETY: the encoder has not opened, and the pool is moved into the
            // writer below so it outlives the encoder.
            unsafe { pool.attach(video_context.as_mut_ptr()) };
        }
        let open_result = video_context
            .open_as_with(video_codec, options_dict)
            .map_err(|error| {
                encoder_open_error(profile.container_name(), video_codec.name(), error)
            });
        let video_encoder = open_result?;
        let hardware_frames = hardware_frames.take();

        // Audio encoder + stream, unless this job asked for No audio.
        let mut audio_encoder: Option<AudioEncoder> = None;
        let mut audio_frame_size = 0_usize;
        if let Some(audio_codec) = audio.codec {
            let mut audio_context = codec::context::Context::new_with_codec(audio_codec)
                .encoder()
                .audio()
                .map_err(ExportEncodeError::from)?;
            audio_context.set_rate(
                i32::try_from(audio.sample_rate).map_err(|_| {
                    ExportEncodeError("audio sample rate is out of range".to_owned())
                })?,
            );
            audio_context.set_format(audio.format);
            audio_context.set_ch_layout(audio.layout.clone());
            audio_context.set_time_base(audio_time_base);
            if let Some(bitrate) = audio.bitrate_bps {
                audio_context.set_bit_rate(bitrate as usize);
            }
            if global_header {
                audio_context.set_flags(codec::Flags::GLOBAL_HEADER);
            }
            let opened = audio_context.open_as(audio_codec).map_err(|error| {
                ExportEncodeError(format!(
                    "{} audio could not be encoded here: {error}",
                    profile.container_name()
                ))
            })?;
            let declared = usize::try_from(opened.frame_size()).unwrap_or(0);
            audio_frame_size = if declared > 0 { declared } else { 1024 };
            audio_encoder = Some(opened);
        }

        let video_stream = {
            let mut stream = output
                .add_stream(video_codec)
                .map_err(ExportEncodeError::from)?;
            let index = stream.index();
            stream.set_time_base(video_time_base);
            stream.set_rate(ffmpeg::Rational::new(rate_num, rate_den));
            stream.set_avg_frame_rate(ffmpeg::Rational::new(rate_num, rate_den));
            stream.set_parameters(codec::Parameters::from(&video_encoder));
            index
        };

        let audio_stream =
            if let (Some(audio_codec), Some(encoder)) = (audio.codec, audio_encoder.as_ref()) {
                let mut stream = output
                    .add_stream(audio_codec)
                    .map_err(ExportEncodeError::from)?;
                let index = stream.index();
                stream.set_time_base(audio_time_base);
                stream.set_parameters(codec::Parameters::from(encoder));
                Some(index)
            } else {
                None
            };
        output.write_header().map_err(ExportEncodeError::from)?;
        staging_guard.keep();

        let use_passthrough_audio = audio.kind != ExportAudioKind::None
            && audio.sample_rate == AUDIO_RATE
            && audio.channels == 2;
        let audio_resampler = if audio.kind == ExportAudioKind::None || use_passthrough_audio {
            None
        } else {
            Some(
                resampling::Context::get2(
                    Sample::I16(Type::Packed),
                    ffmpeg::ChannelLayout::STEREO,
                    AUDIO_RATE,
                    Sample::F32(Type::Packed),
                    audio.layout,
                    audio.sample_rate,
                )
                .map_err(ExportEncodeError::from)?,
            )
        };

        let audio_be_is_16_bit = audio.format == Sample::I16(Type::Planar);
        Ok(Self {
            destination,
            staging_directory,
            staging_file,
            output: Some(output),
            video_encoder,
            audio_encoder,
            pixel_format,
            video_encoder_name,
            encoding_plan,
            hardware_frames,
            video_scaler,
            video_stream,
            audio_stream,
            video_time_base,
            audio_time_base,
            audio_kind: audio.kind,
            audio_sample_rate: audio.sample_rate,
            audio_channels: audio.channels,
            audio_frame_size,
            audio_is_16_bit: audio_be_is_16_bit,
            pending_audio_f32: VecDeque::new(),
            audio_resampler,
            audio_frames_submitted: 0,
            audio_frames_encoded: 0,
            packed_prep: None,
            nv12_frame: None,
            yuv10_frame: None,
            committed: false,
        })
    }

    /// The H.264/VP9/FFV1 encoder this writer opened.
    pub fn video_encoder_name(&self) -> &str {
        &self.video_encoder_name
    }

    /// The measured decision behind [`Self::video_encoder_name`], when this
    /// profile took one.
    pub fn encoding_plan(&self) -> Option<&or_core::ExportEncodingPlan> {
        self.encoding_plan.as_ref()
    }

    /// Encodes one packed RGBA frame at its exact sequence frame index.
    ///
    /// This path prepares and submits the frame on the calling thread. Callers
    /// that already own the pixel buffer should prefer
    /// [`Self::write_video_frame_owned`], which lets the repack and colour
    /// conversion of the next frame run while the encoder is still working on
    /// the previous one.
    pub fn write_video_frame(
        &mut self,
        rgba: &[u8],
        width: u32,
        height: u32,
        frame_index: u64,
    ) -> Result<(), ExportEncodeError> {
        let prepared = self.prepare_packed_frame(rgba, width, height, frame_index)?;
        self.submit_prepared_frame(prepared)
    }

    /// Encodes one packed RGBA frame whose buffer the caller hands over.
    ///
    /// A profile that converts colour keeps one frame of preparation in flight
    /// on a worker thread so the converter and the encoder run at the same
    /// time; the encoder is a serial state machine, so the work that can
    /// overlap with it has to be the work that is not the encoder. Frame order
    /// is preserved because the worker is one thread and its results are taken
    /// in submission order.
    pub fn write_video_frame_owned(
        &mut self,
        rgba: Vec<u8>,
        width: u32,
        height: u32,
        frame_index: u64,
    ) -> Result<(), ExportEncodeError> {
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| ExportEncodeError("video frame size overflowed".to_owned()))?;
        if rgba.len() != expected {
            return Err(ExportEncodeError(
                "rendered video frame has an invalid byte length".to_owned(),
            ));
        }
        let pts = i64::try_from(frame_index).map_err(|_| {
            ExportEncodeError("video frame index exceeds the FFmpeg time base".to_owned())
        })?;
        if self.video_scaler.is_none() || !prep_pipeline_enabled() {
            // Nothing to convert (FFV1 and other RGB profiles): the repack is
            // a few hundred microseconds and not worth a thread handoff. The
            // same inline path answers `OR_EXPORT_PREP=inline`, which exists so
            // the pipelined and serial writers can be compared on one binary.
            return self.write_video_frame(&rgba, width, height, frame_index);
        }
        if self.packed_prep.is_none() {
            self.packed_prep = Some(PackedVideoPrep::start(self.pixel_format, width, height)?);
        }
        let prep = self.packed_prep.as_mut().expect("prep worker is running");
        prep.submit(rgba, pts)?;
        // Submit first, then encode the oldest prepared frame: that is what
        // puts the conversion of this frame and the encoder's work on the
        // previous one on two threads at the same time.
        while self
            .packed_prep
            .as_ref()
            .is_some_and(|prep| prep.in_flight() > PACKED_PREP_DEPTH)
        {
            self.flush_prepared_frame()?;
        }
        Ok(())
    }

    /// Repacks and colour-converts one frame, returning the picture the
    /// encoder takes. Both the inline and the pipelined path end up here.
    fn prepare_packed_frame(
        &mut self,
        rgba: &[u8],
        width: u32,
        height: u32,
        frame_index: u64,
    ) -> Result<frame::Video, ExportEncodeError> {
        let scaler = self.video_scaler.as_mut();
        let mut encoded = repack_packed_frame(scaler, self.pixel_format, rgba, width, height)?;
        encoded.set_pts(Some(i64::try_from(frame_index).map_err(|_| {
            ExportEncodeError("video frame index exceeds the FFmpeg time base".to_owned())
        })?));
        Ok(encoded)
    }

    /// Hands one already-prepared picture to the encoder and writes whatever
    /// packets it produces.
    fn submit_prepared_frame(&mut self, encoded: frame::Video) -> Result<(), ExportEncodeError> {
        if let Some(pool) = &self.hardware_frames {
            // SAFETY: the pool belongs to this writer and the encoder is open on
            // it; `encoded` is a live software frame in the pool's format.
            unsafe {
                pool.send(self.video_encoder.as_mut_ptr(), encoded.as_ptr())?;
            }
        } else {
            self.video_encoder
                .send_frame(&encoded)
                .map_err(ExportEncodeError::from)?;
        }
        self.drain_video_packets()
    }

    /// Takes the oldest frame the prep worker finished and encodes it.
    fn flush_prepared_frame(&mut self) -> Result<(), ExportEncodeError> {
        let Some(prep) = self.packed_prep.as_mut() else {
            return Ok(());
        };
        let prepared = prep.take()?;
        self.submit_prepared_frame(prepared)
    }

    /// Encodes every frame the prep worker still holds, in order.
    fn flush_all_prepared_frames(&mut self) -> Result<(), ExportEncodeError> {
        loop {
            let pending = self
                .packed_prep
                .as_ref()
                .is_some_and(PackedVideoPrep::has_work);
            if !pending {
                return Ok(());
            }
            self.flush_prepared_frame()?;
        }
    }

    /// Encodes one NV12 picture from GPU-produced planes at its exact index.
    ///
    /// Only a profile whose encoder takes NV12 accepts this, and then no colour
    /// conversion runs on the CPU: the composited frame arrives as the luma and
    /// interleaved chroma planes the hardware encoder wants.
    /// Whether this profile's encoder takes the GPU-produced NV12 planes.
    ///
    /// The benchmark harness and the preview path both ask before choosing a
    /// frame shape, so the rule lives in one place instead of a profile list.
    /// VP9 is not on it: libvpx writes planar I420, and the swscale pass from
    /// RGBA measured faster than splitting the interleaved chroma by hand
    /// (75 fps of synthetic 1080p frames against 23 fps).
    pub fn accepts_nv12(&self) -> bool {
        self.pixel_format == format::Pixel::NV12
    }

    /// Whether this writer takes 10-bit GPU-converted planes directly.
    #[allow(dead_code)]
    pub(crate) fn accepts_yuv10(&self) -> bool {
        self.yuv10_layout().is_some()
    }

    /// Which 10-bit plane layout the selected encoder wants, if any.
    pub fn yuv10_layout(&self) -> Option<Yuv10EncoderLayout> {
        match self.pixel_format {
            format::Pixel::P010LE => Some(Yuv10EncoderLayout::P010Le),
            format::Pixel::YUV420P10LE => Some(Yuv10EncoderLayout::Planar420P10Le),
            _ => None,
        }
    }

    /// Submits one 10-bit frame already converted by the GPU, without a CPU
    /// colour conversion. `luma`/`chroma` are P010LE bytes (high-aligned
    /// u16 little-endian with interleaved chroma); `u`/`v` are planar
    /// YUV420P10LE planes (low-aligned u16 little-endian).
    fn submit_yuv10_frame(
        &mut self,
        width: u32,
        height: u32,
        frame_index: u64,
        fill: impl FnOnce(&mut frame::Video) -> Result<(), ExportEncodeError>,
    ) -> Result<(), ExportEncodeError> {
        let mut encoded = match self.yuv10_frame.take() {
            Some(frame)
                if frame.width() == width
                    && frame.height() == height
                    && frame.format() == self.pixel_format =>
            {
                frame
            }
            _ => frame::Video::new(self.pixel_format, width, height),
        };
        fill(&mut encoded)?;
        encoded.set_color_space(ffmpeg::color::Space::BT709);
        encoded.set_color_range(ffmpeg::color::Range::MPEG);
        encoded.set_color_primaries(ffmpeg::color::Primaries::BT709);
        encoded.set_color_transfer_characteristic(ffmpeg::color::TransferCharacteristic::BT709);
        encoded.set_pts(Some(i64::try_from(frame_index).map_err(|_| {
            ExportEncodeError("video frame index exceeds the FFmpeg time base".to_owned())
        })?));
        let submitted = match &self.hardware_frames {
            Some(pool) => unsafe {
                // SAFETY: the pool belongs to this writer and the encoder is
                // open on it; `encoded` is a live software frame in its format.
                pool.send(self.video_encoder.as_mut_ptr(), encoded.as_ptr())
            },
            None => self
                .video_encoder
                .send_frame(&encoded)
                .map_err(ExportEncodeError::from),
        };
        self.yuv10_frame = Some(encoded);
        submitted?;
        self.drain_video_packets()
    }

    /// Encodes one P010LE picture from GPU-converted planes.
    pub fn write_video_frame_p10(
        &mut self,
        luma: &[u8],
        chroma: &[u8],
        width: u32,
        height: u32,
        frame_index: u64,
    ) -> Result<(), ExportEncodeError> {
        if self.yuv10_layout() != Some(Yuv10EncoderLayout::P010Le) {
            return Err(ExportEncodeError(
                "this export profile does not take P010LE frames".to_owned(),
            ));
        }
        if !width.is_multiple_of(2) || !height.is_multiple_of(2) {
            return Err(ExportEncodeError(
                "10-bit frames need even dimensions".to_owned(),
            ));
        }
        let expected_luma = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(2))
            .ok_or_else(|| ExportEncodeError("video frame size overflowed".to_owned()))?;
        let expected_chroma = (width as usize / 2)
            .checked_mul(height as usize / 2)
            .and_then(|pairs| pairs.checked_mul(4))
            .ok_or_else(|| ExportEncodeError("video frame size overflowed".to_owned()))?;
        if luma.len() != expected_luma || chroma.len() != expected_chroma {
            return Err(ExportEncodeError(
                "rendered P010LE frame has an invalid byte length".to_owned(),
            ));
        }
        self.submit_yuv10_frame(width, height, frame_index, |frame| {
            copy_plane(frame, 0, luma, width as usize * 2, height);
            copy_plane(frame, 1, chroma, width as usize * 2, height / 2);
            Ok(())
        })
    }

    /// Encodes one planar YUV420P10LE picture from GPU-converted planes.
    pub fn write_video_frame_planar10(
        &mut self,
        luma: &[u8],
        u: &[u8],
        v: &[u8],
        width: u32,
        height: u32,
        frame_index: u64,
    ) -> Result<(), ExportEncodeError> {
        if self.yuv10_layout() != Some(Yuv10EncoderLayout::Planar420P10Le) {
            return Err(ExportEncodeError(
                "this export profile does not take planar YUV420P10LE frames".to_owned(),
            ));
        }
        if !width.is_multiple_of(2) || !height.is_multiple_of(2) {
            return Err(ExportEncodeError(
                "10-bit frames need even dimensions".to_owned(),
            ));
        }
        let expected_luma = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(2))
            .ok_or_else(|| ExportEncodeError("video frame size overflowed".to_owned()))?;
        let expected_chroma = (width as usize / 2)
            .checked_mul(height as usize / 2)
            .and_then(|pixels| pixels.checked_mul(2))
            .ok_or_else(|| ExportEncodeError("video frame size overflowed".to_owned()))?;
        if luma.len() != expected_luma || u.len() != expected_chroma || v.len() != expected_chroma {
            return Err(ExportEncodeError(
                "rendered YUV420P10LE frame has an invalid byte length".to_owned(),
            ));
        }
        self.submit_yuv10_frame(width, height, frame_index, |frame| {
            copy_plane(frame, 0, luma, width as usize * 2, height);
            copy_plane(frame, 1, u, width as usize, height / 2);
            copy_plane(frame, 2, v, width as usize, height / 2);
            Ok(())
        })
    }

    pub fn write_video_frame_nv12(
        &mut self,
        luma: &[u8],
        chroma: &[u8],
        width: u32,
        height: u32,
        frame_index: u64,
    ) -> Result<(), ExportEncodeError> {
        if !self.accepts_nv12() {
            return Err(ExportEncodeError(
                "this export profile does not take NV12 frames".to_owned(),
            ));
        }
        if !width.is_multiple_of(2) || !height.is_multiple_of(2) {
            return Err(ExportEncodeError(
                "NV12 frames need even dimensions".to_owned(),
            ));
        }
        let luma_len = (width as usize)
            .checked_mul(height as usize)
            .ok_or_else(|| ExportEncodeError("video frame size overflowed".to_owned()))?;
        let chroma_len = (width as usize / 2)
            .checked_mul(height as usize / 2)
            .and_then(|pairs| pairs.checked_mul(2))
            .ok_or_else(|| ExportEncodeError("video frame size overflowed".to_owned()))?;
        if luma.len() != luma_len || chroma.len() != chroma_len {
            return Err(ExportEncodeError(
                "rendered NV12 frame has an invalid byte length".to_owned(),
            ));
        }
        let mut encoded = match self.nv12_frame.take() {
            Some(frame) if frame.width() == width && frame.height() == height => frame,
            _ => frame::Video::new(format::Pixel::NV12, width, height),
        };
        copy_plane(&mut encoded, 0, luma, width as usize, height);
        copy_plane(&mut encoded, 1, chroma, width as usize, height / 2);
        encoded.set_color_space(ffmpeg::color::Space::BT709);
        encoded.set_color_range(ffmpeg::color::Range::MPEG);
        encoded.set_color_primaries(ffmpeg::color::Primaries::BT709);
        encoded.set_color_transfer_characteristic(ffmpeg::color::TransferCharacteristic::BT709);
        encoded.set_pts(Some(i64::try_from(frame_index).map_err(|_| {
            ExportEncodeError("video frame index exceeds the FFmpeg time base".to_owned())
        })?));
        let submitted = match &self.hardware_frames {
            // A VAAPI encoder only reads its own surfaces, so the rendered
            // NV12 frame is uploaded into the device pool first.
            Some(pool) => unsafe {
                // SAFETY: the pool belongs to this writer and the encoder is
                // open on it; `encoded` is a live NV12 frame.
                pool.send(self.video_encoder.as_mut_ptr(), encoded.as_ptr())
            },
            None => self
                .video_encoder
                .send_frame(&encoded)
                .map_err(ExportEncodeError::from),
        };
        self.nv12_frame = Some(encoded);
        submitted?;
        self.drain_video_packets()
    }

    /// Encodes interleaved stereo samples from the mixer.
    ///
    /// The mixer always runs at 48 kHz stereo; the writer converts to the chosen
    /// audio rate/channels (when they differ) and to the codec's sample format.
    /// The timeline clock stays tied to the video frame times, so changing Export
    /// FPS never changes audio speed: both streams still span the same duration.
    pub fn write_audio_frames(
        &mut self,
        samples: &[i16],
        sample_frame_offset: u64,
    ) -> Result<(), ExportEncodeError> {
        if !samples.len().is_multiple_of(2) {
            return Err(ExportEncodeError(
                "stereo audio requires pairs of samples".to_owned(),
            ));
        }
        if samples.is_empty() || self.audio_kind == ExportAudioKind::None {
            return Ok(());
        }
        if self.audio_resampler.is_none() {
            if sample_frame_offset != self.audio_frames_submitted {
                return Err(ExportEncodeError(
                    "compressed audio samples must use consecutive sample-frame offsets".to_owned(),
                ));
            }
            let frames = (samples.len() / 2) as u64;
            self.audio_frames_submitted = self
                .audio_frames_submitted
                .checked_add(frames)
                .ok_or_else(|| ExportEncodeError("audio sample count overflowed".to_owned()))?;
            for pair in samples.as_chunks::<2>().0 {
                self.pending_audio_f32
                    .push_back(f32::from(pair[0]) / 32768.0);
                self.pending_audio_f32
                    .push_back(f32::from(pair[1]) / 32768.0);
            }
            return self.drain_audio_blocks(false);
        }
        // Resampled path: feed the resampler in bounded chunks so even a long
        // export holds only a few thousand samples per call.
        for chunk in samples.chunks(8_192 * 2) {
            let frames = chunk.len() / 2;
            self.audio_frames_submitted = self.audio_frames_submitted.saturating_add(frames as u64);
            let mut input = frame::Audio::new(
                Sample::I16(Type::Packed),
                frames,
                ffmpeg::ChannelLayoutMask::STEREO,
            );
            input.set_rate(AUDIO_RATE);
            {
                let data = input.data_mut(0);
                let byte_count = frames * 2 * std::mem::size_of::<i16>();
                for (index, sample) in chunk.iter().enumerate() {
                    data[index * 2..index * 2 + 2].copy_from_slice(&sample.to_le_bytes());
                }
                let _ = byte_count;
            }
            let capacity = ((frames as u64 * self.audio_sample_rate as u64) / AUDIO_RATE as u64
                + 1024) as usize;
            let mut output = frame::Audio::new(
                Sample::F32(Type::Packed),
                capacity,
                if self.audio_channels == 1 {
                    ffmpeg::ChannelLayoutMask::MONO
                } else {
                    ffmpeg::ChannelLayoutMask::STEREO
                },
            );
            output.set_rate(self.audio_sample_rate);
            let resampler = self
                .audio_resampler
                .as_mut()
                .expect("resampler exists on this path");
            resampler
                .run(&input, &mut output)
                .map_err(ExportEncodeError::from)?;
            self.append_f32_output(&output);
        }
        self.drain_audio_blocks(false)
    }

    fn append_f32_output(&mut self, output: &frame::Audio) {
        let frames = output.samples();
        if frames == 0 {
            return;
        }
        let values = frames * self.audio_channels;
        let bytes = values * std::mem::size_of::<f32>();
        let data = output.data(0);
        if data.len() < bytes {
            return;
        }
        for chunk in data[..bytes].as_chunks::<4>().0 {
            self.pending_audio_f32.push_back(f32::from_ne_bytes(*chunk));
        }
    }

    fn drain_audio_blocks(&mut self, final_block: bool) -> Result<(), ExportEncodeError> {
        if self.audio_encoder.is_none() || self.audio_kind == ExportAudioKind::None {
            return Ok(());
        }
        let channels = self.audio_channels;
        let block_size = self.audio_frame_size.max(1);
        loop {
            let available = self.pending_audio_f32.len() / channels;
            if available == 0 || (available < block_size && !final_block) {
                break;
            }
            let count = available.min(block_size);
            let pad_to_block = final_block
                && count < block_size
                && matches!(
                    self.audio_kind,
                    ExportAudioKind::Aac
                        | ExportAudioKind::Alac
                        | ExportAudioKind::Pcm24
                        | ExportAudioKind::Pcm16
                );
            let frame_count = if pad_to_block { block_size } else { count };
            let mut samples: Vec<f32> = self.pending_audio_f32.drain(..count * channels).collect();
            if pad_to_block {
                samples.resize(frame_count * channels, 0.0);
            }
            let pts = i64::try_from(self.audio_frames_encoded).map_err(|_| {
                ExportEncodeError("audio sample offset exceeds the output time base".to_owned())
            })?;
            self.audio_frames_encoded = self
                .audio_frames_encoded
                .checked_add(frame_count as u64)
                .ok_or_else(|| {
                ExportEncodeError("encoded audio sample count overflowed".to_owned())
            })?;
            let mut encoded = match self.audio_kind {
                ExportAudioKind::Aac => {
                    let mut frame = frame::Audio::new(
                        Sample::F32(Type::Planar),
                        frame_count,
                        if channels == 1 {
                            ffmpeg::ChannelLayoutMask::MONO
                        } else {
                            ffmpeg::ChannelLayoutMask::STEREO
                        },
                    );
                    frame.set_rate(self.audio_sample_rate);
                    for channel in 0..channels {
                        let plane = frame.plane_mut::<f32>(channel);
                        for index in 0..frame_count {
                            plane[index] = samples[index * channels + channel].clamp(-1.0, 1.0);
                        }
                    }
                    frame
                }
                ExportAudioKind::Opus | ExportAudioKind::Pcm16 => {
                    let layout_mask = if channels == 1 {
                        ffmpeg::ChannelLayoutMask::MONO
                    } else {
                        ffmpeg::ChannelLayoutMask::STEREO
                    };
                    let mut frame =
                        frame::Audio::new(Sample::I16(Type::Packed), frame_count, layout_mask);
                    frame.set_rate(self.audio_sample_rate);
                    let data = frame.data_mut(0);
                    let byte_count = frame_count * channels * std::mem::size_of::<i16>();
                    if data.len() < byte_count {
                        return Err(ExportEncodeError(
                            "FFmpeg allocated a short audio frame".to_owned(),
                        ));
                    }
                    for (index, value) in samples.iter().enumerate() {
                        let sample = (value.clamp(-1.0, 1.0) * 32_767.0).round() as i16;
                        data[index * 2..index * 2 + 2].copy_from_slice(&sample.to_le_bytes());
                    }
                    frame
                }
                ExportAudioKind::Pcm24 => {
                    let layout_mask = if channels == 1 {
                        ffmpeg::ChannelLayoutMask::MONO
                    } else {
                        ffmpeg::ChannelLayoutMask::STEREO
                    };
                    let mut frame =
                        frame::Audio::new(Sample::I32(Type::Packed), frame_count, layout_mask);
                    frame.set_rate(self.audio_sample_rate);
                    let data = frame.data_mut(0);
                    let byte_count = frame_count * channels * std::mem::size_of::<i32>();
                    if data.len() < byte_count {
                        return Err(ExportEncodeError(
                            "FFmpeg allocated a short audio frame".to_owned(),
                        ));
                    }
                    for (index, value) in samples.iter().enumerate() {
                        let sample = (value.clamp(-1.0, 1.0) * 2_147_483_647.0).round() as i32;
                        data[index * 4..index * 4 + 4].copy_from_slice(&sample.to_le_bytes());
                    }
                    frame
                }
                ExportAudioKind::Alac => {
                    let is_16 = self.audio_format_is_16bit();
                    if is_16 {
                        let mut frame = frame::Audio::new(
                            Sample::I16(Type::Planar),
                            frame_count,
                            if channels == 1 {
                                ffmpeg::ChannelLayoutMask::MONO
                            } else {
                                ffmpeg::ChannelLayoutMask::STEREO
                            },
                        );
                        frame.set_rate(self.audio_sample_rate);
                        for channel in 0..channels {
                            let plane = frame.plane_mut::<i16>(channel);
                            for index in 0..frame_count {
                                plane[index] = (samples[index * channels + channel]
                                    .clamp(-1.0, 1.0)
                                    * 32_767.0)
                                    .round() as i16;
                            }
                        }
                        frame
                    } else {
                        let mut frame = frame::Audio::new(
                            Sample::I32(Type::Planar),
                            frame_count,
                            if channels == 1 {
                                ffmpeg::ChannelLayoutMask::MONO
                            } else {
                                ffmpeg::ChannelLayoutMask::STEREO
                            },
                        );
                        frame.set_rate(self.audio_sample_rate);
                        for channel in 0..channels {
                            let plane = frame.plane_mut::<i32>(channel);
                            for index in 0..frame_count {
                                plane[index] = (samples[index * channels + channel]
                                    .clamp(-1.0, 1.0)
                                    * 2_147_483_647.0)
                                    .round() as i32;
                            }
                        }
                        frame
                    }
                }
                ExportAudioKind::Pcm32F => {
                    let layout_mask = if channels == 1 {
                        ffmpeg::ChannelLayoutMask::MONO
                    } else {
                        ffmpeg::ChannelLayoutMask::STEREO
                    };
                    let mut frame =
                        frame::Audio::new(Sample::F32(Type::Packed), frame_count, layout_mask);
                    frame.set_rate(self.audio_sample_rate);
                    let data = frame.data_mut(0);
                    let byte_count = frame_count * channels * std::mem::size_of::<f32>();
                    if data.len() < byte_count {
                        return Err(ExportEncodeError(
                            "FFmpeg allocated a short audio frame".to_owned(),
                        ));
                    }
                    for (index, value) in samples.iter().enumerate() {
                        data[index * 4..index * 4 + 4]
                            .copy_from_slice(&value.clamp(-1.0, 1.0).to_ne_bytes());
                    }
                    frame
                }
                ExportAudioKind::None => unreachable!(),
            };
            encoded.set_pts(Some(pts));
            if let Some(encoder) = self.audio_encoder.as_mut() {
                encoder
                    .send_frame(&encoded)
                    .map_err(|e| ExportEncodeError(format!("audio send_frame: {e}")))?;
            }
            self.drain_audio_packets()
                .map_err(|e| ExportEncodeError(format!("audio drain: {e}")))?;
        }
        Ok(())
    }

    fn audio_format_is_16bit(&self) -> bool {
        self.audio_is_16_bit
    }

    /// Flushes both codecs and atomically replaces the chosen destination.
    /// Copies the packets of an earlier delivery into THIS file, up to a cut.
    ///
    /// The difference from [`copy_packets_until`] is the destination: that one opens a file
    /// of its own, while this one writes into the output this writer already has open, so
    /// the staging-and-publish step at the end cannot rename over the prefix. That is why
    /// appending needed this method rather than a constructor.
    ///
    /// Must be called BEFORE the first frame is written: packet order in a stream is the
    /// order the packets arrive, and a prefix appended after a frame would be a file whose
    /// frames are out of order.
    ///
    /// Answers how many frames the prefix covers, and `None` when the earlier delivery
    /// cannot be entered at or before the cut — a caller that gets `None` must encode from
    /// the first frame rather than leave a hole.
    pub fn copy_prefix_from(
        &mut self,
        source: &Path,
        cut_frames: u64,
    ) -> Result<Option<u64>, ExportEncodeError> {
        let (input_index, input_time_base, rate) = {
            let input = format::input(source).map_err(ExportEncodeError::from)?;
            let stream = input
                .streams()
                .best(ffmpeg::media::Type::Video)
                .ok_or_else(|| {
                    ExportEncodeError("the earlier delivery holds no video stream".to_owned())
                })?;
            (stream.index(), stream.time_base(), stream.rate())
        };
        if rate.0 <= 0 || rate.1 <= 0 {
            return Err(ExportEncodeError(
                "the earlier delivery states no frame rate".to_owned(),
            ));
        }

        // Where may the stream be entered? Read before writing, because a packet written
        // and then regretted cannot be taken back out of a muxer.
        let mut start: Option<u64> = None;
        {
            let mut scan = format::input(source).map_err(ExportEncodeError::from)?;
            let mut origin: Option<i64> = None;
            for entry in scan.packets() {
                let (stream, packet) = entry.map_err(ExportEncodeError::from)?;
                if stream.index() != input_index || !packet.is_key() {
                    continue;
                }
                let timestamp = packet.pts().or_else(|| packet.dts()).unwrap_or(0);
                let first = *origin.get_or_insert(timestamp);
                let at = frames_between(first, timestamp, input_time_base, rate);
                if at <= cut_frames {
                    start = Some(at);
                }
            }
        }
        let Some(start) = start else {
            return Ok(None);
        };
        if start == 0 {
            // A prefix ending at the first keyframe covers no frames, and a file with no
            // first frame is not a prefix.
            return Ok(None);
        }

        let output_time_base = stream_time_base(self.output.as_ref(), self.video_stream)?;
        let mut input = format::input(source).map_err(ExportEncodeError::from)?;
        let mut written = 0_u64;
        let mut origin: Option<i64> = None;
        for entry in input.packets() {
            let (stream, mut packet) = entry.map_err(ExportEncodeError::from)?;
            if stream.index() != input_index {
                continue;
            }
            let timestamp = packet.pts().or_else(|| packet.dts()).unwrap_or(0);
            let first = *origin.get_or_insert(timestamp);
            let at = frames_between(first, timestamp, input_time_base, rate);
            if at >= start {
                break;
            }
            packet.set_stream(self.video_stream);
            packet.rescale_ts(input_time_base, output_time_base);
            // The copied span starts at zero in the NEW file: a delivery that begins at a
            // keyframe is one a player can start at frame zero.
            packet.set_pts(packet.pts().map(|_| timestamp - first));
            packet.set_dts(packet.dts().map(|_| timestamp - first));
            packet
                .write_interleaved(self.output.as_mut().expect("export output is open"))
                .map_err(ExportEncodeError::from)?;
            written = written.max(at + 1);
        }
        Ok(Some(written.min(start)))
    }

    pub fn finish(mut self) -> Result<(), ExportEncodeError> {
        // Flush resampler delay before the last audio block is submitted.
        if let Some(mut resampler) = self.audio_resampler.take() {
            loop {
                let capacity = (self.audio_sample_rate as usize / 4).max(256);
                let mut output = frame::Audio::new(
                    Sample::F32(Type::Packed),
                    capacity,
                    if self.audio_channels == 1 {
                        ffmpeg::ChannelLayoutMask::MONO
                    } else {
                        ffmpeg::ChannelLayoutMask::STEREO
                    },
                );
                output.set_rate(self.audio_sample_rate);
                let produced = resampler
                    .flush(&mut output)
                    .map_err(ExportEncodeError::from)?;
                let samples = output.samples();
                if samples > 0 {
                    self.append_f32_output(&output);
                }
                if samples == 0 || produced.is_none() {
                    break;
                }
            }
        }
        self.drain_audio_blocks(true)?;
        if let Some(encoder) = self.audio_encoder.as_mut() {
            encoder
                .send_eof()
                .map_err(|e| ExportEncodeError(format!("audio send_eof: {e}")))?;
            self.drain_audio_packets()
                .map_err(|e| ExportEncodeError(format!("audio eof drain: {e}")))?;
        }
        // Any frame the preparation worker still holds has to reach the
        // encoder before its end-of-stream marker, in submission order.
        self.flush_all_prepared_frames()?;
        self.packed_prep = None;
        self.video_encoder
            .send_eof()
            .map_err(ExportEncodeError::from)?;
        self.drain_video_packets()?;
        let mut output = self.output.take().expect("export output is open");
        output.write_trailer().map_err(ExportEncodeError::from)?;
        drop(output);
        publish_completed_export(&self.staging_file, &self.destination)?;
        self.committed = true;
        let _ = fs::remove_dir(&self.staging_directory);
        Ok(())
    }

    fn drain_video_packets(&mut self) -> Result<(), ExportEncodeError> {
        loop {
            let mut packet = ffmpeg::Packet::empty();
            match self.video_encoder.receive_packet(&mut packet) {
                Ok(()) => {
                    packet.set_stream(self.video_stream);
                    packet.rescale_ts(
                        self.video_time_base,
                        stream_time_base(self.output.as_ref(), self.video_stream)?,
                    );
                    packet
                        .write_interleaved(self.output.as_mut().expect("export output is open"))
                        .map_err(ExportEncodeError::from)?;
                }
                Err(ffmpeg::Error::Eof) => break,
                Err(error) if is_again(error) => break,
                Err(error) => return Err(ExportEncodeError::from(error)),
            }
        }
        Ok(())
    }

    fn drain_audio_packets(&mut self) -> Result<(), ExportEncodeError> {
        let Some(stream_index) = self.audio_stream else {
            return Ok(());
        };
        loop {
            let mut packet = ffmpeg::Packet::empty();
            let received = match self.audio_encoder.as_mut() {
                Some(encoder) => encoder.receive_packet(&mut packet),
                None => return Ok(()),
            };
            match received {
                Ok(()) => {
                    if packet.size() == 0 {
                        continue;
                    }
                    packet.set_stream(stream_index);
                    packet.rescale_ts(
                        self.audio_time_base,
                        stream_time_base(self.output.as_ref(), stream_index)?,
                    );
                    packet
                        .write_interleaved(self.output.as_mut().expect("export output is open"))
                        .map_err(ExportEncodeError::from)?;
                }
                Err(ffmpeg::Error::Eof) => break,
                Err(error) if is_again(error) => break,
                Err(error) => {
                    return Err(ExportEncodeError(format!("audio receive_packet: {error}")));
                }
            }
        }
        Ok(())
    }
}

/// VP9 rate control for a quality preference: `(deadline, cpu-used, crf)`.
///
/// `cpu-used` 8 with `deadline=realtime` is libvpx's cheapest mode and visibly
/// softer; `cpu-used` 4 with `deadline=good` costs several times the encoding
/// time and measurably better pictures at a similar size.
/// How often an encoded delivery may start a new keyframe, in seconds.
///
/// No encoder option set this before, so libvpx and libx264 picked their own interval — and that
/// is why every note about partial reuse said "a keyframe boundary this build did not choose". A
/// boundary nobody can name is a boundary nobody can reuse across, so the build names one.
///
/// One second, and not for picture quality: it bounds how much of an interrupted or partly
/// reusable export has to be re-encoded. A longer interval makes a cleaner file and a more
/// expensive interruption; the value is a product decision recorded here rather than a default
/// inherited from a library.
const KEYFRAME_INTERVAL_SECONDS: f64 = 1.0;

/// That interval in frames at a given rate, floored at one frame and capped at `MAX` so a
/// pathological rate cannot ask for an unbounded interval.
///
/// A keyframe interval of ZERO means "no interval" to both encoders — they choose freely — so the
/// floor is not defensive tidiness: it is the difference between a file this build can describe and
/// one it cannot.
pub fn keyframe_interval_frames(frame_rate_numerator: u32, frame_rate_denominator: u32) -> u32 {
    const MAX: u32 = 600;
    if frame_rate_numerator == 0 || frame_rate_denominator == 0 {
        return 1;
    }
    let frames = (f64::from(frame_rate_numerator) * KEYFRAME_INTERVAL_SECONDS
        / f64::from(frame_rate_denominator))
    .round() as u32;
    frames.clamp(1, MAX)
}

/// Preview Opus transport options.
///
/// The source mix always arrives as interleaved stereo F32 at 48 kHz. These
/// options choose what the browser receives: a bitrate tier, mono or stereo,
/// and an Opus-supported rate (48 kHz, or 24 kHz for the lightest mono tier).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PreviewOpusOptions {
    pub bitrate_bps: u32,
    pub channels: u16,
    pub sample_rate: u32,
}

impl Default for PreviewOpusOptions {
    fn default() -> Self {
        Self {
            bitrate_bps: 112_000,
            channels: 2,
            sample_rate: 48_000,
        }
    }
}

/// Encodes interleaved stereo F32 preview samples as WebM/Opus at the default
/// 112 kbps stereo 48 kHz tier.
pub fn encode_ogg_opus(samples: &[f32], sample_rate: u32) -> Result<Vec<u8>, String> {
    encode_ogg_opus_with_options(samples, sample_rate, PreviewOpusOptions::default())
}

/// Encodes interleaved stereo F32 preview samples as WebM/Opus for the browser.
///
/// This is a preview transport encoding only: the mix, DSP, limiter and master
/// clock stay on the host and are unchanged. The linked FFmpeg writes a small
/// temporary WebM file and reads it back, keeping the API byte-oriented for the
/// HTTP surface. Input is always the host's 48 kHz stereo mix; output may be
/// downmixed to mono and/or resampled to 24 kHz for the low-data audio tier.
pub fn encode_ogg_opus_with_options(
    samples: &[f32],
    input_sample_rate: u32,
    options: PreviewOpusOptions,
) -> Result<Vec<u8>, String> {
    if input_sample_rate != 48_000 {
        return Err("preview Opus encoding requires 48 kHz input samples".to_owned());
    }
    if !samples.len().is_multiple_of(2) {
        return Err("preview Opus encoding requires interleaved stereo frames".to_owned());
    }
    if !matches!(options.channels, 1 | 2) {
        return Err("preview Opus channels must be 1 or 2".to_owned());
    }
    if !matches!(
        options.sample_rate,
        8_000 | 12_000 | 16_000 | 24_000 | 48_000
    ) {
        return Err("preview Opus sample rate must be an Opus-supported rate".to_owned());
    }
    if !(8_000..=256_000).contains(&options.bitrate_bps) {
        return Err("preview Opus bitrate is outside 8..256 kbps".to_owned());
    }
    let converted = convert_preview_pcm(samples, input_sample_rate, options)?;
    let output_channels = usize::from(options.channels);
    let total_frames = converted.len() / output_channels;
    let output_layout_mask = if options.channels == 1 {
        ffmpeg::ChannelLayoutMask::MONO
    } else {
        ffmpeg::ChannelLayoutMask::STEREO
    };
    let output_layout = if options.channels == 1 {
        ffmpeg::ChannelLayout::MONO
    } else {
        ffmpeg::ChannelLayout::STEREO
    };
    let codec = codec::encoder::find_by_name("libopus")
        .ok_or_else(|| "linked FFmpeg has no libopus encoder".to_owned())?;
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let path = std::env::temp_dir().join(format!(
        "or-preview-audio-{}-{}.webm",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| -> Result<Vec<u8>, String> {
        let mut output = format::output_as(&path, "webm").map_err(|error| error.to_string())?;
        let time_base = ffmpeg::Rational::new(1, options.sample_rate as i32);
        let mut audio_context = codec::context::Context::new_with_codec(codec)
            .encoder()
            .audio()
            .map_err(|error| error.to_string())?;
        audio_context.set_rate(options.sample_rate as i32);
        audio_context.set_format(Sample::I16(Type::Packed));
        audio_context.set_ch_layout(output_layout);
        audio_context.set_bit_rate(options.bitrate_bps as usize);
        audio_context.set_time_base(time_base);
        let mut audio_encoder = audio_context
            .open_as(codec)
            .map_err(|error| error.to_string())?;
        let frame_size = usize::try_from(audio_encoder.frame_size())
            .map_err(|_| "Opus frame size is invalid".to_owned())?;
        if frame_size == 0 || frame_size > options.sample_rate as usize {
            return Err("Opus frame size is outside the preview limit".to_owned());
        }
        let audio_stream = {
            let mut stream = output
                .add_stream(codec)
                .map_err(|error| error.to_string())?;
            let index = stream.index();
            stream.set_time_base(time_base);
            stream.set_parameters(codec::Parameters::from(&audio_encoder));
            index
        };
        output.write_header().map_err(|error| error.to_string())?;
        // Matroska/WebM forces its stream time base to milliseconds (1/1000)
        // inside write_header, ignoring the basis we asked for. The encoder
        // still emits packet timestamps in `time_base`, so every packet must be
        // rescaled to the muxer's real stream basis. Writing sample counts as
        // milliseconds made a 6 s window report a 288 s duration with one 20 ms
        // packet every ~0.96 s, which browsers play as isolated clicks.
        let output_time_base = output
            .stream(audio_stream)
            .map(|stream| stream.time_base())
            .unwrap_or(time_base);
        let mut submitted = 0usize;
        let mut offset = 0usize;
        loop {
            if offset < total_frames {
                let count = (total_frames - offset).min(frame_size);
                let mut encoded =
                    frame::Audio::new(Sample::I16(Type::Packed), count, output_layout_mask);
                encoded.set_rate(options.sample_rate);
                let byte_count = count * output_channels * std::mem::size_of::<i16>();
                let data = encoded.data_mut(0);
                if data.len() < byte_count {
                    return Err("FFmpeg allocated a short Opus frame".to_owned());
                }
                let source =
                    &converted[offset * output_channels..(offset + count) * output_channels];
                for (index, sample) in source.iter().enumerate() {
                    data[index * 2..index * 2 + 2].copy_from_slice(&sample.to_le_bytes());
                }
                encoded.set_pts(Some(
                    i64::try_from(submitted)
                        .map_err(|_| "Opus frame timestamp overflowed".to_owned())?,
                ));
                audio_encoder
                    .send_frame(&encoded)
                    .map_err(|error| error.to_string())?;
                submitted = submitted
                    .checked_add(count)
                    .ok_or_else(|| "Opus sample count overflowed".to_owned())?;
                offset += count;
            } else if offset == total_frames {
                audio_encoder
                    .send_eof()
                    .map_err(|error| error.to_string())?;
                offset += 1;
            } else {
                break;
            }
            loop {
                let mut packet = ffmpeg::Packet::empty();
                match audio_encoder.receive_packet(&mut packet) {
                    Ok(()) => {
                        packet.set_stream(audio_stream);
                        packet.rescale_ts(time_base, output_time_base);
                        packet
                            .write_interleaved(&mut output)
                            .map_err(|error| error.to_string())?;
                    }
                    Err(ffmpeg::Error::Eof) => break,
                    Err(error) if is_again(error) => break,
                    Err(error) => return Err(error.to_string()),
                }
            }
        }
        output.write_trailer().map_err(|error| error.to_string())?;
        drop(output);
        std::fs::read(&path).map_err(|error| error.to_string())
    })();
    let _ = std::fs::remove_file(&path);
    result
}

fn convert_preview_pcm(
    samples: &[f32],
    input_sample_rate: u32,
    options: PreviewOpusOptions,
) -> Result<Vec<i16>, String> {
    if options.channels == 2 && options.sample_rate == input_sample_rate {
        return Ok(samples
            .iter()
            .map(|sample| (sample.clamp(-1.0, 1.0) * 32_767.0).round() as i16)
            .collect());
    }
    let output_layout_mask = if options.channels == 1 {
        ffmpeg::ChannelLayoutMask::MONO
    } else {
        ffmpeg::ChannelLayoutMask::STEREO
    };
    let output_layout = if options.channels == 1 {
        ffmpeg::ChannelLayout::MONO
    } else {
        ffmpeg::ChannelLayout::STEREO
    };
    let mut resampler = resampling::Context::get2(
        Sample::F32(Type::Packed),
        ffmpeg::ChannelLayout::STEREO,
        input_sample_rate,
        Sample::I16(Type::Packed),
        output_layout,
        options.sample_rate,
    )
    .map_err(|error| error.to_string())?;
    let input_frames = samples.len() / 2;
    let output_channels = usize::from(options.channels);
    let mut converted = Vec::with_capacity(
        ((input_frames as u64 * options.sample_rate as u64) / input_sample_rate as u64 + 64)
            as usize
            * output_channels,
    );
    let mut offset = 0usize;
    while offset < input_frames {
        let count = (input_frames - offset).min(4_096);
        let mut input = frame::Audio::new(
            Sample::F32(Type::Packed),
            count,
            ffmpeg::ChannelLayoutMask::STEREO,
        );
        input.set_rate(input_sample_rate);
        {
            let data = input.data_mut(0);
            for index in 0..count * 2 {
                let value = samples[offset * 2 + index];
                data[index * 4..index * 4 + 4].copy_from_slice(&value.to_ne_bytes());
            }
        }
        let capacity =
            ((count as u64 * options.sample_rate as u64) / input_sample_rate as u64 + 64) as usize;
        let mut output = frame::Audio::new(Sample::I16(Type::Packed), capacity, output_layout_mask);
        output.set_rate(options.sample_rate);
        resampler
            .run(&input, &mut output)
            .map_err(|error| error.to_string())?;
        append_converted(&output, output_channels, &mut converted);
        offset += count;
    }
    loop {
        let mut output = frame::Audio::new(Sample::I16(Type::Packed), 512, output_layout_mask);
        output.set_rate(options.sample_rate);
        let delay = resampler
            .flush(&mut output)
            .map_err(|error| error.to_string())?;
        let produced = output.samples();
        if produced > 0 {
            append_converted(&output, output_channels, &mut converted);
        }
        if produced == 0 || delay.is_none() {
            break;
        }
    }
    Ok(converted)
}

fn append_converted(output: &frame::Audio, channels: usize, destination: &mut Vec<i16>) {
    let samples = output.samples();
    if samples == 0 {
        return;
    }
    let bytes = samples * channels * std::mem::size_of::<i16>();
    let data = output.data(0);
    if data.len() < bytes {
        return;
    }
    for chunk in data[..bytes].as_chunks::<2>().0 {
        destination.push(i16::from_ne_bytes(*chunk));
    }
}

#[cfg(test)]
mod capability_tests {
    use super::describe_export_capability;
    use super::{format, hardware_encoder_max_dimension, hardware_source_format};

    #[test]
    fn hevc_videotoolbox_reads_nv12_and_p010_and_accepts_8k() {
        assert_eq!(hardware_encoder_max_dimension("hevc_videotoolbox"), 8192);
        assert_eq!(hardware_encoder_max_dimension("h264_videotoolbox"), 4096);
        assert_eq!(
            hardware_source_format("hevc_videotoolbox", 8),
            format::Pixel::NV12
        );
        assert_eq!(
            hardware_source_format("hevc_videotoolbox", 10),
            format::Pixel::P010LE
        );
        assert_eq!(
            hardware_source_format("h264_videotoolbox", 8),
            format::Pixel::YUV420P
        );
        assert_eq!(
            hardware_source_format("libx265", 10),
            format::Pixel::YUV420P10LE
        );
        assert_eq!(hardware_source_format("libx265", 8), format::Pixel::YUV420P);
    }

    /// "10-bit hardware" is a strictly stronger claim than "10-bit exists".
    ///
    /// `h264_10bit` can be true through a software fallback (libx264 when the
    /// VAAPI driver has no 10-bit H.264 profile) while the hardware encoder
    /// cannot do it; the separate flag is what lets a surface warn. On this
    /// host the two differ exactly that way, and the invariant must hold on
    /// every host: hardware 10-bit implies 10-bit, and a hardware post whose
    /// chosen encoder is software never claims hardware 10-bit.
    #[test]
    fn hardware_10bit_is_never_claimed_without_10bit() {
        crate::install_test_host();
        let capability = describe_export_capability();
        if capability.h264_10bit_hardware {
            assert!(capability.h264_10bit);
            assert!(capability.h264_hardware);
        }
        if capability.h265_10bit_hardware {
            assert!(capability.h265_10bit);
        }
        if !capability.h264_hardware {
            assert!(!capability.h264_10bit_hardware);
        }
    }
}

#[cfg(test)]
mod preview_opus_tests {
    use super::{PreviewOpusOptions, encode_ogg_opus, encode_ogg_opus_with_options, ffmpeg};

    #[test]
    fn preview_opus_quality_tiers_keep_consistent_duration_and_size_order() {
        let frames = 96_000usize; // two seconds so VBR bitrate settles
        let mut samples = Vec::with_capacity(frames * 2);
        for index in 0..frames {
            let value = (std::f32::consts::TAU * 440.0 * index as f32 / 48_000.0).sin() * 0.25;
            samples.push(value);
            samples.push(value);
        }
        let tiers = [
            ("low", 24_000u32, 1u16, 48_000u32),
            ("saver", 48_000, 2, 48_000),
            ("standard", 112_000, 2, 48_000),
        ];
        let scratch = or_scratch::Scratch::new("preview-opus-tiers");
        let mut sizes = Vec::new();
        for (name, bitrate_bps, channels, sample_rate) in tiers {
            let encoded = encode_ogg_opus_with_options(
                &samples,
                48_000,
                PreviewOpusOptions {
                    bitrate_bps,
                    channels,
                    sample_rate,
                },
            )
            .unwrap_or_else(|error| panic!("{name}: {error}"));
            let path = scratch.join(&format!("{name}.webm"));
            std::fs::write(&path, &encoded).expect("fixture writes");
            let mut input = ffmpeg::format::input(&path).expect("WebM demuxes");
            let stream = input
                .streams()
                .best(ffmpeg::media::Type::Audio)
                .expect("audio stream exists");
            let stream_index = stream.index();
            let time_base = stream.time_base();
            let decoder = ffmpeg::codec::context::Context::from_parameters(stream.parameters())
                .expect("parameters context")
                .decoder()
                .audio()
                .expect("audio decoder");
            assert_eq!(decoder.rate(), sample_rate, "{name}: rate");
            assert_eq!(
                decoder.ch_layout().channels(),
                u32::from(channels),
                "{name}: channels"
            );
            let mut last_end = 0.0_f64;
            for packet in input.packets() {
                let (packet_stream, packet) = packet.expect("packet reads");
                if packet_stream.index() != stream_index {
                    continue;
                }
                let pts = packet.pts().or_else(|| packet.dts()).unwrap_or(0) as f64;
                let duration = packet.duration().max(0) as f64;
                let end = (pts + duration) * f64::from(time_base.numerator())
                    / f64::from(time_base.denominator());
                last_end = last_end.max(end);
            }
            assert!(
                last_end > 1.8 && last_end < 2.2,
                "{name}: two seconds must stay near 2.0 s, got {last_end:.3}s"
            );
            let measured_kbps = (encoded.len() as f64 * 8.0 / 2.0) / 1000.0;
            let target_kbps = f64::from(bitrate_bps) / 1000.0;
            assert!(
                measured_kbps > target_kbps * 0.55 && measured_kbps < target_kbps * 1.55 + 12.0,
                "{name}: measured {measured_kbps:.1} kbps is not near {target_kbps:.0} kbps"
            );
            sizes.push(encoded.len());
        }
        assert!(
            sizes[0] < sizes[1],
            "low must be smaller than saver: {sizes:?}"
        );
        assert!(
            sizes[1] < sizes[2],
            "saver must be smaller than standard: {sizes:?}"
        );
    }

    #[test]
    fn preview_opus_writes_unit_consistent_webm_timestamps() {
        let frames = 48_000usize; // exactly one second
        let mut samples = Vec::with_capacity(frames * 2);
        for index in 0..frames {
            let value = (std::f32::consts::TAU * 440.0 * index as f32 / 48_000.0).sin() * 0.25;
            samples.push(value);
            samples.push(value);
        }
        let encoded = encode_ogg_opus(&samples, 48_000).expect("Opus encodes");
        let scratch = or_scratch::Scratch::new("preview-opus-timestamps");
        let path = scratch.join("tone.webm");
        std::fs::write(&path, &encoded).expect("fixture writes");
        let mut input = ffmpeg::format::input(&path).expect("WebM demuxes");
        let stream = input
            .streams()
            .best(ffmpeg::media::Type::Audio)
            .expect("audio stream exists");
        let stream_index = stream.index();
        let time_base = stream.time_base();
        let mut last_end = 0.0_f64;
        let mut packet_count = 0usize;
        for packet in input.packets() {
            let (packet_stream, packet) = packet.expect("packet reads");
            if packet_stream.index() != stream_index {
                continue;
            }
            let pts = packet.pts().or_else(|| packet.dts()).unwrap_or(0) as f64;
            let seconds =
                pts * f64::from(time_base.numerator()) / f64::from(time_base.denominator());
            last_end = last_end.max(seconds);
            packet_count += 1;
        }
        assert!(packet_count > 10, "one second is many Opus packets");
        assert!(
            last_end > 0.8 && last_end < 1.2,
            "one second of audio must stay near 1.0 s, not 48x; last packet at {last_end:.3}s"
        );
    }

    #[test]
    fn preview_opus_encodes_a_small_webm_silence_and_tone() {
        for frequency in [0.0_f32, 440.0_f32] {
            let frames = 4_800usize;
            let mut samples = Vec::with_capacity(frames * 2);
            for index in 0..frames {
                let value = if frequency == 0.0 {
                    0.0
                } else {
                    (std::f32::consts::TAU * frequency * index as f32 / 48_000.0).sin() * 0.25
                };
                samples.push(value);
                samples.push(value);
            }
            let encoded = encode_ogg_opus(&samples, 48_000).expect("Opus encodes");
            assert_eq!(
                &encoded[..4],
                &[0x1A, 0x45, 0xDF, 0xA3],
                "the payload is WebM"
            );
            assert!(!encoded.starts_with(b"RIFF"));
            assert!(encoded.len() > 32);
        }
    }
}

#[cfg(test)]
mod container_name_tests {
    use super::FfmpegExportProfile;

    #[test]
    fn every_profile_names_its_own_container() {
        // The refusal this feeds used to hard-code "MP4" and was reached by every
        // non-FFV1 export: a WebM request failing on an oversized frame told a person
        // to switch to WebM. Driven on this host with `--profile webm --short-side 20000`.
        assert_eq!(FfmpegExportProfile::Mp4H264Aac.container_name(), "MP4");
        assert_eq!(FfmpegExportProfile::WebmVp9Opus.container_name(), "WebM");
        assert_eq!(
            FfmpegExportProfile::MatroskaFfv1PcmS16le.container_name(),
            "Matroska"
        );
        // Three profiles, three DISTINCT names: a copy-paste duplicate would pass a
        // per-profile assertion and still name the wrong container for one of them.
        let names = [
            FfmpegExportProfile::Mp4H264Aac.container_name(),
            FfmpegExportProfile::WebmVp9Opus.container_name(),
            FfmpegExportProfile::MatroskaFfv1PcmS16le.container_name(),
        ];
        let mut sorted = names.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(
            sorted.len(),
            names.len(),
            "two profiles share a name: {names:?}"
        );
    }
}

#[cfg(test)]
mod keyframe_interval_tests {
    use super::keyframe_interval_frames;

    /// One second of frames at the usual rates, which is what "a boundary this build chose"
    /// has to mean before any partial reuse can cite one.
    #[test]
    fn an_interval_is_one_second_of_frames() {
        assert_eq!(keyframe_interval_frames(24, 1), 24);
        assert_eq!(keyframe_interval_frames(30, 1), 30);
        assert_eq!(keyframe_interval_frames(60, 1), 60);
        // 29.97 is 30 000/1001: one second is 29.97 frames, which rounds to 30.
        assert_eq!(keyframe_interval_frames(30_000, 1_001), 30);
        // 23.976 is 24 000/1001: 23.98 rounds to 24.
        assert_eq!(keyframe_interval_frames(24_000, 1_001), 24);
    }

    /// A zero interval means "the encoder chooses", so the floor is the rule that keeps the
    /// claim honest rather than a defensive tidy-up.
    #[test]
    fn an_interval_is_never_zero_and_never_unbounded() {
        assert_eq!(keyframe_interval_frames(0, 1), 1);
        assert_eq!(keyframe_interval_frames(1, 0), 1);
        // A frame rate so small that one second is under half a frame still names one frame.
        assert_eq!(keyframe_interval_frames(1, 100), 1);
        // And a pathological rate cannot ask for a module-sized interval.
        assert_eq!(keyframe_interval_frames(100_000, 1), 600);
    }
}

const fn vp9_settings(quality: ExportQuality) -> (&'static str, &'static str, &'static str) {
    match quality {
        ExportQuality::Quality => ("good", "4", "32"),
        ExportQuality::Speed => ("realtime", "8", "36"),
        ExportQuality::Balanced => ("good", "6", "34"),
        ExportQuality::High => ("good", "2", "27"),
        ExportQuality::Master => ("best", "1", "18"),
    }
}

/// Tile layout for a VP9 export, as base-2 logarithms.
///
/// libvpx spreads row threads over the frame's tiles, so a 1080p export gets
/// two tile columns (four 480-pixel strips) and one tile row; smaller frames
/// keep a single tile, where the split would only cost bits. The Speed ladder
/// asks for one more row, because its frames are cheap enough that the extra
/// parallelism pays for the slightly coarser prediction.
fn vp9_tiles(width: u32, height: u32, quality: ExportQuality) -> (u32, u32) {
    if width >= 1280 && height >= 720 {
        match quality {
            ExportQuality::Speed => (2, 2),
            _ => (2, 1),
        }
    } else if width >= 640 {
        (1, 0)
    } else {
        (0, 0)
    }
}

/// NVENC's speed ladder: higher is slower and cleaner.
///
/// `p2` still uses the GPU for every stage, so a Speed export stays hardware
/// bound rather than falling back to software.
const fn nvenc_preset(quality: ExportQuality) -> &'static str {
    match quality {
        ExportQuality::Quality => "p5",
        ExportQuality::Speed => "p2",
        ExportQuality::Balanced => "p4",
        ExportQuality::High => "p6",
        ExportQuality::Master => "p7",
    }
}

/// VAAPI's speed ladder: higher is faster and softer.
///
/// The driver takes 1..=7 as target usage; 7 is its fastest mode and 2 its
/// slower, cleaner one, which is the same direction as the other ladders in
/// this file.
/// Submission depth for the VAAPI H.264 encoder; see the call site.
const VAAPI_ASYNC_DEPTH: u32 = 4;

const fn vaapi_quality(quality: ExportQuality) -> u8 {
    match quality {
        ExportQuality::Quality => 2,
        ExportQuality::Speed => 7,
        ExportQuality::Balanced => 4,
        ExportQuality::High => 1,
        ExportQuality::Master => 1,
    }
}

/// Video bitrate for a rate-controlled profile, at a quality.
///
/// The rule lives in `or_core` because the export dialog estimates a file size
/// from the same numbers the encoder spends; a second table here would be a
/// second answer to one question, and the estimate would drift the first time
/// one of them changed.
fn video_bitrate(width: u32, height: u32, quality: ExportQuality) -> u64 {
    or_core::video_bitrate(width, height, quality)
}

/// Copies one tightly-packed plane into an FFmpeg frame plane, honouring the
/// destination stride.
fn copy_plane(frame: &mut frame::Video, plane: usize, source: &[u8], row_bytes: usize, rows: u32) {
    let stride = frame.stride(plane);
    let data = frame.data_mut(plane);
    for (source_row, target_row) in source
        .chunks_exact(row_bytes)
        .zip(data.chunks_mut(stride))
        .take(rows as usize)
    {
        target_row[..row_bytes].copy_from_slice(source_row);
    }
}

/// How many threads the CPU swscale fallback asks for.
///
/// FFmpeg 8.1 splits an `SwsContext` into slice threads when `threads > 1`.
/// `OR_SWSCALE_THREADS` overrides the count (`0` asks FFmpeg for its automatic
/// selection); the default caps at 8 so a 1080p conversion does not fight the
/// software encoder for the whole host.
fn sws_scale_threads() -> usize {
    if let Ok(raw) = std::env::var("OR_SWSCALE_THREADS")
        && let Ok(value) = raw.trim().parse::<usize>()
        && (value > 0 || raw.trim() == "0")
    {
        return value;
    }
    crate::machine_profile().threads.swscale.max(1) as usize
}

/// A raw `SwsContext` created with slice threading enabled.
///
/// The safe wrapper in `ffmpeg-the-third` always calls `sws_getContext`, which
/// initialises the context with `threads = 1`; the public `threads` field must
/// be set BEFORE `sws_init_context`, so the fallback scaler allocates and
/// initialises the context through the FFI the wrapper already links.
struct SwsScaler {
    context: *mut ffmpeg::sys::SwsContext,
}

impl SwsScaler {
    fn new(width: u32, height: u32, destination: format::Pixel) -> Result<Self, ExportEncodeError> {
        // SAFETY: every pointer below is allocated and checked before use;
        // the context is freed on every error path and in `Drop`.
        unsafe {
            let context = ffmpeg::sys::sws_alloc_context();
            if context.is_null() {
                return Err(ExportEncodeError(
                    "could not allocate an FFmpeg colour converter".to_owned(),
                ));
            }
            let source_pixel: ffmpeg::sys::AVPixelFormat = format::Pixel::RGBA.into();
            let destination_pixel: ffmpeg::sys::AVPixelFormat = destination.into();
            (*context).flags = ffmpeg::sys::SwsFlags::BILINEAR.0 as _;
            // `SwsContext.threads` is `i32` in some bindings and `u32` in
            // others; `as _` takes the field's own type.
            (*context).threads = sws_scale_threads() as _;
            (*context).src_w = width as i32;
            (*context).src_h = height as i32;
            (*context).dst_w = width as i32;
            (*context).dst_h = height as i32;
            (*context).src_format = source_pixel.0;
            (*context).dst_format = destination_pixel.0;
            let status =
                ffmpeg::sys::sws_init_context(context, std::ptr::null_mut(), std::ptr::null_mut());
            if status < 0 {
                ffmpeg::sys::sws_freeContext(context);
                return Err(ExportEncodeError(format!(
                    "FFmpeg could not initialise the colour converter ({status})"
                )));
            }
            let coefficients = ffmpeg::sys::sws_getCoefficients(ffmpeg::sys::SWS_CS_ITU709);
            if coefficients.is_null() {
                ffmpeg::sys::sws_freeContext(context);
                return Err(ExportEncodeError(
                    "FFmpeg has no BT.709 conversion coefficients".to_owned(),
                ));
            }
            let status = ffmpeg::sys::sws_setColorspaceDetails(
                context,
                coefficients,
                1,
                coefficients,
                0,
                0,
                1 << 16,
                1 << 16,
            );
            if status < 0 {
                ffmpeg::sys::sws_freeContext(context);
                return Err(ExportEncodeError(format!(
                    "FFmpeg could not configure BT.709 conversion ({status})"
                )));
            }
            Ok(Self { context })
        }
    }

    fn run(
        &mut self,
        input: &frame::Video,
        output: &mut frame::Video,
    ) -> Result<(), ExportEncodeError> {
        // SAFETY: both frames are live and match the context's dimensions and
        // formats; sws_scale borrows them for the duration of the call only.
        unsafe {
            let input_ptr = input.as_ptr();
            let output_ptr = output.as_mut_ptr();
            let status = ffmpeg::sys::sws_scale(
                self.context,
                (*input_ptr).data.as_ptr() as *const *const u8,
                (*input_ptr).linesize.as_ptr(),
                0,
                (*input_ptr).height,
                (*output_ptr).data.as_ptr() as *mut *mut u8,
                (*output_ptr).linesize.as_ptr() as *mut i32,
            );
            if status < 0 {
                return Err(ExportEncodeError::from(ffmpeg::Error::from(status)));
            }
        }
        Ok(())
    }
}

impl Drop for SwsScaler {
    fn drop(&mut self) {
        // SAFETY: `context` was allocated by `sws_alloc_context` and is freed
        // exactly once here.
        unsafe { ffmpeg::sys::sws_freeContext(self.context) };
    }
}

fn yuv_scaler(
    width: u32,
    height: u32,
    destination: format::Pixel,
) -> Result<SwsScaler, ExportEncodeError> {
    SwsScaler::new(width, height, destination)
}

impl Drop for FfmpegSoftwareExportWriter {
    fn drop(&mut self) {
        if !self.committed {
            self.output.take();
            let _ = fs::remove_file(&self.staging_file);
            let _ = fs::remove_dir(&self.staging_directory);
        }
    }
}

/// Publishes a finished export and keeps the outcome consistent with the disk.
///
/// `replace_published_file` reports two different failures. `Replace` means the
/// rename did not happen, so nothing was published and the caller may report a
/// failure. `DurabilityUncertain` means the rename *did* happen and only the
/// parent directory could not be synced afterwards: the file is complete and
/// already visible at its final name. Reporting that as an export failure makes
/// the receipt contradict the filesystem — the owner is told the export failed
/// while a playable file exists, and a caller that cleans up on failure may
/// delete it. The directory sync is a crash-survival property, so it is
/// reported separately and the publish stands.
///
/// The publish OUTLASTS a destination another program holds, because the file
/// behind it is the product of the whole render: failing to publish a finished
/// two-minute encode because a viewer had the old file open for half a second
/// throws away the work and leaves nothing to show for it. See
/// [`or_core::replace_published_file_outlasting`].
pub(crate) fn publish_completed_export(
    staging_file: &Path,
    destination: &Path,
) -> Result<(), ExportEncodeError> {
    publish_outcome(
        destination,
        or_core::replace_published_file(staging_file, destination),
    )
}

/// Decides what a publish attempt means for the export's verdict.
///
/// Split from the call above so the mapping can be tested without having to
/// produce a failing directory sync, which no portable call can arrange.
fn publish_outcome(
    destination: &Path,
    outcome: Result<(), or_core::ProjectStorageError>,
) -> Result<(), ExportEncodeError> {
    match outcome {
        Ok(()) => Ok(()),
        Err(or_core::ProjectStorageError::DurabilityUncertain(error)) => {
            // The bytes are at the destination; only durability is unproven.
            // A crash before the directory sync could lose the entry, which is
            // exactly what the wording says, and nothing here can fix it now.
            eprintln!(
                "or-export: published {} but could not sync its directory: {error}",
                destination.display()
            );
            Ok(())
        }
        Err(error) => Err(ExportEncodeError(format!(
            "could not publish the completed export: {error}"
        ))),
    }
}

/// Copies the compressed packets of a finished delivery into a new file, up to a cut.
///
/// This is the primitive frame-level reuse needs, and the reason it needs it: a
/// decoded frame re-encoded is a SECOND lossy generation (measured at 2026-11-30: worst
/// delta 9 code values, cumulative), while a copied packet is the same bytes. Pricing the
/// alternative put the copy two orders of magnitude ahead as well — a full 96-frame remux
/// through this FFmpeg takes 7 ms, against 6.995 ms to render and encode ONE frame.
///
/// The cut is expressed in FRAMES, and it is rounded DOWN to the nearest keyframe,
/// because a packet stream can only be entered at one. That is why the encoder states a
/// GOP at all (`keyframe_interval_frames`): without a chosen interval the boundary would
/// be wherever the encoder felt like putting it, and an edit could cost a whole file.
///
/// Answers the number of frames the prefix covers and the stream parameters a caller needs
/// to continue encoding after it, or `None` when the source cannot be entered at or before
/// `cut_frames` — a caller that gets `None` must encode from the start rather than guess.
/// Frames elapsed between two packet timestamps, in a stream's own units.
///
/// `frames = ((timestamp · time_base) seconds) · rate` — so the time base's NUMERATOR and
/// the rate's NUMERATOR multiply, and the two denominators divide. The first version of the
/// caller below had that inverted, which a probe printing `time_base=1/1000 pts=1000` for
/// frame 30 is what exposed. It is one function now so two copies cannot drift apart the way
/// that one did.
fn frames_between(from: i64, to: i64, time_base: ffmpeg::Rational, rate: ffmpeg::Rational) -> u64 {
    if time_base.0 == 0 || time_base.1 == 0 || rate.0 <= 0 || rate.1 <= 0 {
        return 0;
    }
    let scaled = i128::from(to - from) * i128::from(rate.0) * i128::from(time_base.0);
    let divisor = i128::from(rate.1) * i128::from(time_base.1);
    if divisor == 0 {
        return 0;
    }
    u64::try_from((scaled / divisor).max(0)).unwrap_or(0)
}

pub fn copy_packets_until(
    source: &Path,
    destination: &Path,
    container: &str,
    cut_frames: u64,
) -> Result<Option<CopiedPrefix>, ExportEncodeError> {
    // Read the stream's shape ONCE, into values, so the packet passes below can hold the
    // input mutably: a borrow of `input.streams()` lives as long as the input does.
    let (input_index, input_time_base, parameters, rate) = {
        let input = format::input(source).map_err(ExportEncodeError::from)?;
        let stream = input
            .streams()
            .best(ffmpeg::media::Type::Video)
            .ok_or_else(|| {
                ExportEncodeError("the earlier delivery holds no video stream".to_owned())
            })?;
        // The codec ID and the rate are values; the parameters themselves cannot be
        // lifted out of `ParametersRef` (it borrows the input), so the second pass
        // re-reads them through `output_stream.set_parameters` on a fresh handle.
        (
            stream.index(),
            stream.time_base(),
            stream.parameters().id(),
            stream.rate(),
        )
    };
    if rate.0 <= 0 || rate.1 <= 0 {
        return Err(ExportEncodeError(
            "the earlier delivery states no frame rate".to_owned(),
        ));
    }
    let frames_from =
        |timestamp: i64| -> u64 { frames_between(0, timestamp, input_time_base, rate) };

    // Pass one: where may the stream be entered? Collected before writing, because a
    // destination opened and then abandoned would leave a file the caller has to remove.
    let mut keyframes: Vec<u64> = Vec::new();
    let mut first_timestamp: Option<i64> = None;
    let mut scan = format::input(source).map_err(ExportEncodeError::from)?;
    for entry in scan.packets() {
        let (stream, packet) = entry.map_err(ExportEncodeError::from)?;
        if stream.index() != input_index {
            continue;
        }
        let timestamp = packet.pts().or_else(|| packet.dts()).unwrap_or(0);
        let origin = *first_timestamp.get_or_insert(timestamp);
        if packet.is_key() {
            keyframes.push(frames_from(timestamp - origin));
        }
    }
    let Some(start) = keyframes
        .iter()
        .copied()
        .filter(|at| *at <= cut_frames)
        .max()
    else {
        return Ok(None);
    };
    if start == 0 {
        // `start` is the keyframe the prefix ENDS at, so a prefix ending at keyframe zero
        // covers no frames at all. The earlier version only returned here when the cut was
        // also zero, so a 30-frame file — whose only keyframe is frame 0 — copied nothing
        // and answered `Some(CopiedPrefix { frames: 0 })`, which is a file with no first
        // frame. The lane that asserts `frames > 0` is what caught it.
        return Ok(None);
    }

    // The stream is created from the CODEC and then given the source's parameters, which
    // is the order the crate requires: `add_stream` takes something that can be an
    // encoder, and a stream being copied has no encoder to offer.
    let codec = ffmpeg::codec::decoder::find(parameters).ok_or_else(|| {
        ExportEncodeError("the earlier delivery names a codec this build cannot read".to_owned())
    })?;
    // `format::output` guesses the container from the file's EXTENSION, and the guess is a
    // muxer this build may not carry: the Linux link build enables `matroska,mov,mp4` for
    // its libraries and `webm` only for its desktop helpers, so a `.webm` destination made
    // an empty file while every encoder check passed. Naming the container explicitly ties
    // the copy to the same muxer the writer that PRODUCED the source used, which the
    // caller knows and the file name only hints at.
    let mut output = format::output_as(destination, container).map_err(ExportEncodeError::from)?;
    // The stream is configured while the handle is held, then the handle is DROPPED
    // before the header is written: `output` may only be borrowed once at a time, and a
    // `StreamMut` borrows it for as long as it lives.
    let output_index = {
        let mut output_stream = output.add_stream(codec).map_err(ExportEncodeError::from)?;
        {
            let source_input = format::input(source).map_err(ExportEncodeError::from)?;
            let source_stream = source_input
                .streams()
                .find(|candidate| candidate.index() == input_index)
                .ok_or_else(|| {
                    ExportEncodeError("the earlier delivery holds no video stream".to_owned())
                })?;
            output_stream.set_parameters(source_stream.parameters());
        }
        output_stream.set_time_base(input_time_base);
        output_stream.index()
    };
    output.write_header().map_err(ExportEncodeError::from)?;
    let output_time_base = stream_time_base(Some(&output), output_index)?;

    // Pass two: copy every packet before `start`, re-based onto the output stream.
    let mut input = format::input(source).map_err(ExportEncodeError::from)?;
    let mut written = 0_u64;
    let mut origin: Option<i64> = None;
    for entry in input.packets() {
        let (stream, mut packet) = entry.map_err(ExportEncodeError::from)?;
        if stream.index() != input_index {
            continue;
        }
        let timestamp = packet.pts().or_else(|| packet.dts()).unwrap_or(0);
        let first = *origin.get_or_insert(timestamp);
        if frames_from(timestamp - first) >= start {
            break;
        }
        packet.set_stream(output_index);
        // The copied span starts at zero in the NEW file: a delivery that begins at a
        // keyframe is a file a player can start at frame zero.
        //
        // The subtraction happens BEFORE `rescale_ts` and the rescale happens ONCE. The
        // earlier version rescaled first and then overwrote the timestamps with values in
        // the INPUT time base — correct only when the two bases coincide, which they do on
        // this host and did not on the CI runner, where the copy read back as a header with
        // no frames.
        packet.set_pts(packet.pts().map(|pts| pts - first));
        packet.set_dts(packet.dts().map(|dts| dts - first));
        packet.rescale_ts(input_time_base, output_time_base);
        // A packet keeps the DURATION it was decoded with, in the OLD time base. The
        // matroska and webm muxers use it to time the last frame of a cluster, and a
        // packet whose duration is expressed in a base the output does not share is
        // silently mistimed. `rescale_ts` above does not touch it.
        if let Some(scaled) = packet
            .duration()
            .checked_mul(i64::from(output_time_base.0))
            .and_then(|duration| duration.checked_div(i64::from(input_time_base.0)))
        {
            packet.set_duration(scaled);
        }
        packet
            .write_interleaved(&mut output)
            .map_err(ExportEncodeError::from)?;
        // A packet may cover more than one frame; counting frames through the same
        // arithmetic keeps the answer in the caller's units rather than in packets.
        written = written.max(frames_from(timestamp - first) + 1);
    }
    output.write_trailer().map_err(ExportEncodeError::from)?;
    Ok(Some(CopiedPrefix {
        frames: written.min(start),
        codec_id: parameters,
    }))
}

/// What a copied prefix leaves for its caller to continue from.
pub struct CopiedPrefix {
    /// How many frames the prefix covers, counted in frames rather than packets.
    pub frames: u64,
    /// The codec the copied packets were made by, so an encoder that continues can refuse
    /// to append packets of a different one.
    pub codec_id: ffmpeg::codec::Id,
}

fn stream_time_base(
    output: Option<&format::context::Output>,
    stream_index: usize,
) -> Result<ffmpeg::Rational, ExportEncodeError> {
    output
        .and_then(|output| output.stream(stream_index))
        .map(|stream| stream.time_base())
        .ok_or_else(|| ExportEncodeError("FFmpeg output stream disappeared".to_owned()))
}

fn is_again(error: ffmpeg::Error) -> bool {
    let ffmpeg::Error::Other { errno } = error else {
        return false;
    };
    #[cfg(windows)]
    {
        // `Error::Other { errno }` carries `AVUNERROR(AVERROR(e))` = the POSIX
        // errno `e` FFmpeg produced (EAGAIN here). Rust's `io::Error` maps raw
        // 11 to ERROR_BAD_FORMAT on Windows, so compare through FFmpeg's
        // `AVERROR(EAGAIN)` constant instead of a raw number.
        ffmpeg::sys::AVERROR(libc::EAGAIN) == ffmpeg::sys::AVERROR(errno)
    }
    #[cfg(not(windows))]
    {
        std::io::Error::from_raw_os_error(errno).kind() == ErrorKind::WouldBlock
    }
}

#[cfg(test)]
mod publish_tests {
    use super::publish_outcome;
    use std::io;

    /// A publish that renamed the file but could not sync its parent is a
    /// success with a caveat, not a failure.
    ///
    /// `replace_published_file` distinguishes the two: `Replace` means the rename
    /// did not happen, `DurabilityUncertain` means it did and only the follow-up
    /// directory sync failed. Reporting the second as an export failure tells the
    /// owner their export failed while a complete, playable file exists at the
    /// path they chose — and a caller that cleans up on failure may then delete a
    /// good export. The directory sync is a crash-survival property; losing it
    /// costs the durability of the name across a power cut, not the file.
    ///
    /// The mapping is tested directly because no portable call can be made to fail
    /// a directory sync on demand; arranging one needs a permission trick that
    /// only exists on one platform, and a test that skips the platform it is
    /// meant to protect proves nothing there.
    #[test]
    fn a_published_file_with_an_unsynced_directory_is_still_a_publish() {
        let destination = std::path::Path::new("/tmp/or-publish-test/out.mp4");
        let outcome = Err(or_core::ProjectStorageError::DurabilityUncertain(
            io::Error::other("directory sync failed"),
        ));
        assert!(
            publish_outcome(destination, outcome).is_ok(),
            "a rename that landed must not be reported as a failed publish"
        );
    }

    #[test]
    fn a_rename_that_did_not_happen_is_still_a_failure() {
        let destination = std::path::Path::new("/tmp/or-publish-test/out.mp4");
        let outcome = Err(or_core::ProjectStorageError::Replace(io::Error::other(
            "rename refused",
        )));
        let error = publish_outcome(destination, outcome)
            .expect_err("a replace that failed must stay a failure");
        let message = error.to_string();
        assert!(
            message.contains("could not publish"),
            "the failure must still name the publish: {message}"
        );
        assert!(
            !message.contains("denied") || message.contains("rename refused"),
            "the underlying reason must survive: {message}"
        );
    }

    #[test]
    fn a_clean_publish_is_ok() {
        let destination = std::path::Path::new("/tmp/or-publish-test/out.mp4");
        assert!(publish_outcome(destination, Ok(())).is_ok());
    }
}

#[cfg(test)]
mod quality_tests {
    use super::{
        ExportQuality, FfmpegExportProfile, describe_export_capability, nvenc_preset,
        vaapi_quality, video_bitrate, vp9_settings,
    };

    /// Software H.264 is the floor every build keeps; hardware candidates come
    /// from the installed OS adapter and are exercised by that adapter's tests.
    #[test]
    fn the_candidate_list_keeps_the_software_floor() {
        let candidates = super::h264_encoder_candidates();
        assert!(!candidates.is_empty());
        if candidates.contains(&"libx264") {
            return;
        }
        // The Windows LGPL bundle carries no libx264: its H.264 lanes are the
        // vendor hardware family plus Media Foundation (the OS safety net),
        // with VP9/AV1 as the universal software fallback.
        assert_eq!(
            candidates,
            &["h264_nvenc", "h264_qsv", "h264_amf", "h264_mf"]
        );
    }

    #[test]
    fn quality_spends_more_encoding_time_and_bytes_than_speed() {
        let (deadline, cpu_used, crf) = vp9_settings(ExportQuality::Speed);
        assert_eq!((deadline, cpu_used, crf), ("realtime", "8", "36"));
        let (deadline, cpu_used, crf) = vp9_settings(ExportQuality::Quality);
        assert_eq!((deadline, cpu_used, crf), ("good", "4", "32"));
        // Lower `cpu-used` is slower and better; lower `crf` is better and larger.
        assert!(cpu_used.parse::<u8>().unwrap() < "8".parse::<u8>().unwrap());
        assert!(crf.parse::<u32>().unwrap() < "36".parse::<u32>().unwrap());
    }

    #[test]
    fn vaapi_spends_more_time_on_a_quality_export_than_on_a_speed_export() {
        // VAAPI's `quality` is target usage: higher is faster and softer.
        assert_eq!(vaapi_quality(ExportQuality::Speed), 7);
        assert_eq!(vaapi_quality(ExportQuality::Quality), 2);
        assert!(vaapi_quality(ExportQuality::Speed) > vaapi_quality(ExportQuality::Quality));
    }

    #[test]
    fn nvenc_spends_more_time_on_a_quality_export_than_on_a_speed_export() {
        assert_eq!(nvenc_preset(ExportQuality::Speed), "p2");
        assert_eq!(nvenc_preset(ExportQuality::Quality), "p5");
        // NVENC orders its presets from p1 (fastest) to p7 (slowest).
        assert!(nvenc_preset(ExportQuality::Speed) < nvenc_preset(ExportQuality::Quality));
    }

    #[test]
    fn the_hardware_profile_spends_half_again_as_much_on_quality() {
        let speed = video_bitrate(1920, 1080, ExportQuality::Speed);
        let quality = video_bitrate(1920, 1080, ExportQuality::Quality);
        assert!(quality > speed);
        assert_eq!(quality, (speed + speed / 2).min(12_000_000));
        // The bounds the profile always had still hold at both extremes.
        assert!((500_000..=12_000_000).contains(&video_bitrate(16, 16, ExportQuality::Speed)));
        assert!((500_000..=12_000_000).contains(&video_bitrate(
            7680,
            4320,
            ExportQuality::Quality
        )));
    }

    #[test]
    fn the_described_profiles_match_the_encoders_this_build_links() {
        crate::install_test_host();
        let capability = describe_export_capability();
        // Every shipped build links the lossless pair, so an empty row is a
        // packaging regression rather than a host difference.
        assert!(
            capability.lossless_available,
            "the linked FFmpeg has no FFV1/PCM_S16LE pair"
        );
        // A named encoder is one the machine actually opened, not merely one
        // the package carries: NVENC can be linked with no NVIDIA driver.
        if let Some(name) = capability.h264_encoder.as_deref() {
            assert!(super::h264_encoder_candidates().contains(&name), "{name}");
            let probe = super::probe_h264_encoders()
                .into_iter()
                .find(|candidate| candidate.name == name)
                .expect("a described encoder is a candidate");
            assert!(probe.present && probe.opens, "{name} did not open");
        }
        // The preferred profile is one the description says is available.
        let preferred = capability.preferred_profile();
        let preferred_available = match preferred {
            FfmpegExportProfile::Mp4H264Aac => capability.mp4_available,
            FfmpegExportProfile::WebmVp9Opus => capability.webm_available,
            FfmpegExportProfile::MatroskaFfv1PcmS16le => capability.lossless_available,
            FfmpegExportProfile::ProresMovPcmS16le => capability.prores_available,
            FfmpegExportProfile::Mp4H265Aac => capability.h265_available,
            FfmpegExportProfile::WebmAv1Opus => capability.webm_av1_available,
            FfmpegExportProfile::Mp4Av1Aac => capability.mp4_av1_available,
        };
        assert!(preferred_available, "{preferred:?} is not available");
    }
}
