//! Noise reduction over a media file, through the packaged FFmpeg helper.
//!
//! This is the audio half of Phase 4: the deliberately enabled `afftdn` filter,
//! driven by a bounded helper process. It is not a project mutation — it reads one
//! media file and writes another, exactly like an export — so it produces an
//! ordinary audio file the user can import, compare against the original, and
//! discard. That keeps noise reduction out of the project format, which does not
//! need a field for it.
//!
//! The noise floor is a *parameter*, not a constant: FFmpeg's FFT denoiser does
//! nothing when it is told the floor is below the recording's real one, and eats the
//! audio when it is told the floor is above it. Callers therefore pass the figure
//! they measured for the material, and [`audio_cleanup_arguments`] is a pure
//! function so the exact chain can be asserted without running a process.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use crate::media_helpers::ffmpeg_executable;

/// How long a clean-up may run before it is killed. Reducing noise on a long
/// recording is slower than real time, so this is generous; it exists so a wedged
/// helper cannot hang a caller forever.
const CLEANUP_TIMEOUT: Duration = Duration::from_secs(900);

/// How often the bounded wait checks the child.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// The floor range THIS product accepts, and the range the filter does.
///
/// These were two different questions answered by one pair of numbers: the request validator
/// admitted -120..=-1 while `afftdn` accepts -80..=-20, so a MEASURED floor outside the filter's
/// range was valid input and a failed run. Driven on this host: a 440 Hz tone at -72 dB measured a
/// floor below -80, the filter answered `Value … for parameter 'nf' out of range [-80 - -20]`, and
/// the cleanup reported `CLEANUP_GENERATION_FAILED` on material that is merely quiet — not silent,
/// which has its own refusal.
///
/// The request range is now the INTERSECTION: what this build can actually run. A caller asking for
/// something the filter cannot do is a bad argument, not a failed render.
const MIN_NOISE_FLOOR_DB: i32 = FILTER_MIN_NOISE_FLOOR_DB;
const MAX_NOISE_FLOOR_DB: i32 = FILTER_MAX_NOISE_FLOOR_DB;

/// The floor range FFmpeg's `afftdn` accepts, checked against the SHIPPED binary by running it.
const FILTER_MIN_NOISE_FLOOR_DB: i32 = -80;
const FILTER_MAX_NOISE_FLOOR_DB: i32 = -20;

/// FFmpeg's own reduction range for `afftdn`.
const MAX_REDUCTION_DB: u32 = 97;

/// The statistics window the floor estimate averages over. Short enough that a
/// pause in speech is several windows, long enough that one sample is not noise.
/// Mono sample rate of the temporary decode, and the window it is cut into.
const SAMPLE_RATE: u32 = 48_000;
/// 100 ms at [`SAMPLE_RATE`], the same window the removed filter chain used.
const WINDOW_SAMPLES: usize = (SAMPLE_RATE as usize) / 10;

/// The key `ametadata` prints for each window's RMS level, without the separator its
/// How far above the quietest measured windows the filter's floor is set.
const NOISE_FLOOR_MARGIN_DB: i32 = 2;

/// The percentile of window levels used as the floor estimate: the quietest tenth.
const NOISE_FLOOR_PERCENTILE: f64 = 0.1;

/// Noise reduction and floor measurement done inside the process.
///
/// The same inversion the probe uses: this crate must not link FFmpeg, so the
/// algorithm lives where the media runtime does and is registered here. Once a
/// reader is installed it is the only backend — there is no fallback to a helper,
/// because the two share the same libraries and a fallback would turn one clear
/// refusal into two attempts and a worse diagnostic.
pub trait InProcessAudioCleanup: Send + Sync {
    /// Reduces noise in `source`, writing a 16-bit PCM WAV to `destination`.
    fn clean(
        &self,
        source: &Path,
        destination: &Path,
        noise_floor_db: i32,
        reduction_db: u32,
    ) -> Result<(), String>;

    /// The RMS level in dBFS of every [`WINDOW_SAMPLES`]-long window of the
    /// source, decoded to one channel at [`SAMPLE_RATE`].
    ///
    /// Only the windows are shared, not the floor: the percentile, the margin and
    /// the clamp are the product's rule about what a floor means, and both
    /// backends must answer that question identically.
    fn window_levels(&self, source: &Path) -> Result<Vec<f64>, String>;
}

static IN_PROCESS_AUDIO_CLEANUP: OnceLock<Arc<dyn InProcessAudioCleanup>> = OnceLock::new();

/// Registers the in-process clean-up. Later calls are ignored, so the first
/// installation wins and a second cannot change the meaning of the product.
pub fn install_in_process_audio_cleanup(reader: Arc<dyn InProcessAudioCleanup>) {
    let _ = IN_PROCESS_AUDIO_CLEANUP.set(reader);
}

/// Whether a clean-up runs in this process rather than through a helper.
pub fn in_process_audio_cleanup_installed() -> bool {
    IN_PROCESS_AUDIO_CLEANUP.get().is_some()
}

fn in_process_audio_cleanup() -> Option<Arc<dyn InProcessAudioCleanup>> {
    IN_PROCESS_AUDIO_CLEANUP.get().cloned()
}

/// A request to reduce noise in one media file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AudioCleanupRequest {
    /// The file to read. It is never modified.
    pub source: PathBuf,
    /// Where the cleaned audio is written.
    pub destination: PathBuf,
    /// The measured noise floor of the source, in dBFS. This is the parameter a
    /// hard-coded value gets wrong in both directions.
    pub noise_floor_db: i32,
    /// How much the filter may reduce, in dB.
    pub reduction_db: u32,
}

/// What a completed clean-up produced.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AudioCleanupResult {
    pub destination: PathBuf,
    pub noise_floor_db: i32,
    pub reduction_db: u32,
    pub bytes_written: u64,
    /// What the samples actually went through, named honestly.
    ///
    /// A caller reports this to a person or an agent, so it must not name a filter
    /// chain that was not run: the in-process reducer and the helper's `afftdn`
    /// are different programs, and the report used to say `afftdn=nf=…:nr=…` for
    /// both.
    pub pipeline: String,
}

/// The description of the in-process reducer, which is what runs when this build
/// carries one.
pub const IN_PROCESS_PIPELINE: &str = "or_media::denoise";

/// Why a clean-up did not complete.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AudioCleanupErrorCode {
    /// The request cannot be run as given.
    InvalidArguments,
    /// The packaged helper could not be started.
    BackendUnavailable,
    /// The helper ran and failed, or wrote nothing usable.
    GenerationFailed,
    /// The helper exceeded its bound and was killed.
    TimedOut,
    /// The source has no measurable audio, so no floor can be derived from it.
    ///
    /// Distinct from [`Self::GenerationFailed`] because it is a fact about the
    /// material rather than a failure of the run: a silent file has no noise to
    /// remove, and the caller can act on that (say so, or pass an explicit floor)
    /// instead of retrying.
    SilentSource,
}

impl AudioCleanupErrorCode {
    /// The stable wire spelling a client sees.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidArguments => "INVALID_ARGUMENTS",
            Self::BackendUnavailable => "CLEANUP_BACKEND_UNAVAILABLE",
            Self::GenerationFailed => "CLEANUP_GENERATION_FAILED",
            Self::TimedOut => "CLEANUP_TIMED_OUT",
            Self::SilentSource => "CLEANUP_SILENT_SOURCE",
        }
    }
}

/// A clean-up failure with its stable code.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AudioCleanupError {
    code: AudioCleanupErrorCode,
}

impl AudioCleanupError {
    pub fn new(code: AudioCleanupErrorCode) -> Self {
        Self { code }
    }

    pub fn code(self) -> AudioCleanupErrorCode {
        self.code
    }
}

/// The exact helper arguments a request produces.
///
/// Pure, so a test can assert the chain without a helper process: the floor and the
/// reduction come from the request, the video is dropped (`-vn`), and the output is
/// written in the PCM container the rest of the product reads.
pub fn audio_cleanup_arguments(request: &AudioCleanupRequest) -> Vec<OsString> {
    [
        "-hide_banner".to_owned(),
        "-nostdin".to_owned(),
        "-loglevel".to_owned(),
        "error".to_owned(),
        "-y".to_owned(),
        "-i".to_owned(),
        request.source.display().to_string(),
        "-vn".to_owned(),
        "-af".to_owned(),
        format!(
            "afftdn=nf={}:nr={}",
            request.noise_floor_db, request.reduction_db
        ),
        "-c:a".to_owned(),
        "pcm_s16le".to_owned(),
        request.destination.display().to_string(),
    ]
    .into_iter()
    .map(OsString::from)
    .collect()
}

/// Whether two paths name one file on disk.
///
/// A plain `==` was here, and it is not the same question: `…/sub/../audio.wav` and `…/audio.wav`
/// are two `Path`s and one file. Measured on this host — `--out sub/../audio.wav` with
/// `--source audio.wav` passed the equality check, the filter opened its destination, truncated the
/// source, and the source was GONE. Comparing resolved paths is the only spelling-independent
/// answer; `canonicalize` needs both to exist, which they do here, and falls back to the literal
/// comparison when they do not.
fn names_the_same_file(left: &Path, right: &Path) -> bool {
    match (std::fs::canonicalize(left), std::fs::canonicalize(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => left == right,
    }
}

/// Reduces noise in `request.source`, writing `request.destination`.
///
/// The process is bounded: a helper that does not finish inside [`CLEANUP_TIMEOUT`]
/// is killed and reported as [`AudioCleanupErrorCode::TimedOut`] rather than left
/// running. An existing destination is only replaced by a successful run, because
/// the filter writes it directly.
pub fn clean_audio(request: &AudioCleanupRequest) -> Result<AudioCleanupResult, AudioCleanupError> {
    if !request.source.is_file() {
        return Err(AudioCleanupError::new(
            AudioCleanupErrorCode::InvalidArguments,
        ));
    }
    if request.destination.as_os_str().is_empty()
        || names_the_same_file(&request.destination, &request.source)
        || request.destination.is_dir()
    {
        return Err(AudioCleanupError::new(
            AudioCleanupErrorCode::InvalidArguments,
        ));
    }
    if !(MIN_NOISE_FLOOR_DB..=MAX_NOISE_FLOOR_DB).contains(&request.noise_floor_db)
        || request.reduction_db == 0
        || request.reduction_db > MAX_REDUCTION_DB
    {
        return Err(AudioCleanupError::new(
            AudioCleanupErrorCode::InvalidArguments,
        ));
    }
    if let Some(parent) = request.destination.parent()
        && !parent.as_os_str().is_empty()
        && !parent.is_dir()
    {
        return Err(AudioCleanupError::new(
            AudioCleanupErrorCode::InvalidArguments,
        ));
    }

    // THE FILTER WRITES TO A STAGING FILE, not to the destination.
    //
    // The failure paths below delete the destination, which is right for a file this run half-wrote
    // and wrong for one that was already there: a cleanup that fails used to destroy the previous
    // result. Measured before this change — a destination holding a good 88 kB WAV became
    // `CLEANUP_GENERATION_FAILED` AND the good result was gone.
    //
    // Staged beside the destination (same directory, so a rename is atomic on one filesystem) and
    // published only on success. `.or-cleanup-` keeps it out of the way of a person's own files, and
    // it carries the pid so two cleanups into one folder cannot collide.
    let staging = request.destination.with_file_name(format!(
        // NO trailing `.part`: ffmpeg infers the output container from the extension, so a staging
        // name ending in `.part` made every run fail with `GenerationFailed` — the first version of
        // this fix did exactly that. The leading dot and the pid keep it out of the way instead.
        ".or-cleanup-{}-{}",
        std::process::id(),
        request
            .destination
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    ));
    let staged_request = AudioCleanupRequest {
        destination: staging.clone(),
        ..request.clone()
    };

    if let Some(reader) = in_process_audio_cleanup() {
        // The reader writes the staging file, never the destination, so a failure
        // here leaves a previous good result exactly as it was — the same promise
        // the helper path makes.
        if reader
            .clean(
                &request.source,
                &staging,
                request.noise_floor_db,
                request.reduction_db,
            )
            .is_err()
        {
            let _ = std::fs::remove_file(&staging);
            return Err(AudioCleanupError::new(
                AudioCleanupErrorCode::GenerationFailed,
            ));
        }
        return publish(request, &staging, IN_PROCESS_PIPELINE);
    }

    let executable = ffmpeg_executable();
    let mut child = Command::new(&executable)
        .args(audio_cleanup_arguments(&staged_request))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| AudioCleanupError::new(AudioCleanupErrorCode::BackendUnavailable))?;

    let deadline = Instant::now() + CLEANUP_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    // The STAGING file, never the destination: whatever was there before this run
                    // is not this run's to delete.
                    let _ = std::fs::remove_file(&staging);
                    return Err(AudioCleanupError::new(
                        AudioCleanupErrorCode::GenerationFailed,
                    ));
                }
                break;
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = std::fs::remove_file(&staging);
                    return Err(AudioCleanupError::new(AudioCleanupErrorCode::TimedOut));
                }
                std::thread::sleep(POLL_INTERVAL);
            }
            Err(_) => {
                let _ = child.kill();
                let _ = std::fs::remove_file(&staging);
                return Err(AudioCleanupError::new(
                    AudioCleanupErrorCode::GenerationFailed,
                ));
            }
        }
    }

    publish(
        request,
        &staging,
        &format!(
            "afftdn=nf={}:nr={}",
            request.noise_floor_db, request.reduction_db
        ),
    )
}

/// Publishes a completed staging file as the destination, or removes it.
///
/// Written once and used by both backends: the check that the run produced
/// something, and the rename that only a successful run may perform, are the
/// product's promises rather than one backend's habits.
fn publish(
    request: &AudioCleanupRequest,
    staging: &Path,
    pipeline: &str,
) -> Result<AudioCleanupResult, AudioCleanupError> {
    let bytes_written = std::fs::metadata(staging)
        .map(|metadata| metadata.len())
        .unwrap_or(0);
    if bytes_written == 0 {
        let _ = std::fs::remove_file(staging);
        return Err(AudioCleanupError::new(
            AudioCleanupErrorCode::GenerationFailed,
        ));
    }
    // Published only now, so a failure leaves the previous result exactly as it was.
    std::fs::rename(staging, &request.destination)
        .map_err(|_| AudioCleanupError::new(AudioCleanupErrorCode::GenerationFailed))?;

    Ok(AudioCleanupResult {
        destination: request.destination.clone(),
        noise_floor_db: request.noise_floor_db,
        reduction_db: request.reduction_db,
        bytes_written,
        pipeline: pipeline.to_owned(),
    })
}

/// Every measured window's RMS level in dBFS, in the order the helper printed them.
///
/// Pure, so the shape of the helper's output is tested without running one. Lines
/// that are not an RMS figure — the `frame:`/`pts:` headers `ametadata` also prints —
/// are ignored, and a run with no figures at all is an empty vector rather than an
/// error. This keeps a helper failure distinguishable from a silent recording.
///
/// The value at `percentile` (0.0..=1.0) of a sample, using nearest-rank.
///
/// The floor estimate is a low percentile rather than the mean: a recording's mean
/// level is dominated by whatever is being said, while its quietest windows are the
/// noise. A low percentile of the window levels is therefore the closest thing to the
/// floor that needs no model.
pub fn percentile(samples: &[f64], percentile: f64) -> Option<f64> {
    if samples.is_empty() || !(0.0..=1.0).contains(&percentile) {
        return None;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(|left, right| left.total_cmp(right));
    let rank = ((percentile * sorted.len() as f64).ceil() as usize).clamp(1, sorted.len());
    sorted.get(rank - 1).copied()
}

/// The helper arguments that decode the source to one mono WAV.
///
/// The measurement cannot be delegated to an FFmpeg filter chain: the FFmpeg the
/// app ships is built for media interchange only, without the `null` muxer, the
/// raw PCM muxers or the `astats`/`ametadata` filters. A WAV is the one container
/// every build writes, and the windows are then computed here.
fn statistics_arguments(source: &Path, decoded: &Path) -> Vec<OsString> {
    [
        "-hide_banner".to_owned(),
        "-nostdin".to_owned(),
        "-loglevel".to_owned(),
        "error".to_owned(),
        "-y".to_owned(),
        "-i".to_owned(),
        source.display().to_string(),
        "-vn".to_owned(),
        "-ac".to_owned(),
        "1".to_owned(),
        "-ar".to_owned(),
        SAMPLE_RATE.to_string(),
        "-f".to_owned(),
        "wav".to_owned(),
        decoded.display().to_string(),
    ]
    .into_iter()
    .map(OsString::from)
    .collect()
}

/// Reads the little-endian samples of a 16-bit mono WAV file.
///
/// The chunks are walked rather than assumed: `LIST` and `fact` chunks legitimately
/// precede `data`, and reading from a fixed offset would decode header bytes as
/// audio.
fn read_wav_pcm16(path: &Path) -> Option<Vec<i16>> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let mut offset = 12;
    while offset + 8 <= bytes.len() {
        let id = &bytes[offset..offset + 4];
        let size = u32::from_le_bytes([
            bytes[offset + 4],
            bytes[offset + 5],
            bytes[offset + 6],
            bytes[offset + 7],
        ]) as usize;
        let body = offset + 8;
        if id == b"data" {
            let end = body.saturating_add(size).min(bytes.len());
            return Some(
                bytes[body..end]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| i16::from_le_bytes(*pair))
                    .collect(),
            );
        }
        // Chunks are word aligned, so an odd size is followed by one pad byte.
        offset = body.saturating_add(size).saturating_add(size % 2);
    }
    None
}

/// Root-mean-square level of each non-overlapping window, in dBFS.
///
/// The windows are the measurement: a percentile over them answers "how quiet is
/// this recording when nobody is speaking", which a single average cannot. A window
/// of pure digital silence has no finite level and is skipped rather than reported
/// as negative infinity.
pub fn window_rms_dbfs(samples: &[i16], window_len: usize) -> Vec<f64> {
    if window_len == 0 {
        return Vec::new();
    }
    samples
        .chunks(window_len)
        .filter_map(|window| {
            if window.is_empty() {
                return None;
            }
            let sum = window
                .iter()
                .map(|sample| {
                    let value = f64::from(*sample) / 32_768.0;
                    value * value
                })
                .sum::<f64>();
            let mean = sum / window.len() as f64;
            if mean <= 0.0 {
                return None;
            }
            Some(10.0 * mean.log10())
        })
        .collect()
}

/// Measures the window levels by decoding the source through the helper.
///
/// Used only when no in-process reader is installed; the numbers it returns are
/// the same shape the reader returns, so the floor rule above cannot tell them
/// apart.
fn measure_windows_with_helper(source: &Path) -> Result<Vec<f64>, AudioCleanupError> {
    let executable = ffmpeg_executable();
    let decoded = std::env::temp_dir().join(format!(
        "or-noise-floor-{}-{}.wav",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or_default()
    ));
    let arguments = statistics_arguments(source, &decoded);

    let mut child = Command::new(&executable)
        .args(&arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| AudioCleanupError::new(AudioCleanupErrorCode::BackendUnavailable))?;
    let deadline = Instant::now() + CLEANUP_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = std::fs::remove_file(&decoded);
                    return Err(AudioCleanupError::new(AudioCleanupErrorCode::TimedOut));
                }
                std::thread::sleep(POLL_INTERVAL);
            }
            Err(_) => {
                let _ = child.kill();
                let _ = std::fs::remove_file(&decoded);
                return Err(AudioCleanupError::new(
                    AudioCleanupErrorCode::GenerationFailed,
                ));
            }
        }
    };
    if !status.success() {
        let _ = std::fs::remove_file(&decoded);
        return Err(AudioCleanupError::new(
            AudioCleanupErrorCode::GenerationFailed,
        ));
    }

    let samples = read_wav_pcm16(&decoded);
    let _ = std::fs::remove_file(&decoded);
    let samples =
        samples.ok_or_else(|| AudioCleanupError::new(AudioCleanupErrorCode::GenerationFailed))?;
    Ok(window_rms_dbfs(&samples, WINDOW_SAMPLES))
}

pub fn measure_noise_floor_db(
    source: &Path,
    percentile_rank: f64,
) -> Result<i32, AudioCleanupError> {
    if !source.is_file() {
        return Err(AudioCleanupError::new(
            AudioCleanupErrorCode::InvalidArguments,
        ));
    }
    let windows = match in_process_audio_cleanup() {
        Some(reader) => reader
            .window_levels(source)
            .map_err(|_| AudioCleanupError::new(AudioCleanupErrorCode::GenerationFailed))?,
        None => measure_windows_with_helper(source)?,
    };
    // A recording with no measurable window is silent, which is a fact about the
    // material rather than a failed run; the caller can say so.
    if windows.is_empty() {
        return Err(AudioCleanupError::new(AudioCleanupErrorCode::SilentSource));
    }
    let floor = percentile(&windows, percentile_rank)
        .ok_or_else(|| AudioCleanupError::new(AudioCleanupErrorCode::GenerationFailed))?;
    // The floor is passed to the filter two dB above the quietest windows: the
    // estimate is a lower bound on the noise, and a filter set exactly at it leaves
    // the noise's own peak.
    let floor = (floor.round() as i32 + NOISE_FLOOR_MARGIN_DB)
        .clamp(MIN_NOISE_FLOOR_DB, MAX_NOISE_FLOOR_DB);
    Ok(floor)
}

/// One line of a build report: what the packaged FFmpeg says it can write.
///
/// The mission asks for an audit of the runtime OR **ships**, not of whatever
/// `ffmpeg` a developer has on `PATH`. The packaged build is configured
/// `--disable-everything` with an explicit whitelist, so a table copied from a
/// distribution build describes a different program. The `or` binary deliberately
/// links no FFmpeg at all (it spawns the helper), so the only honest way to ask
/// is to spawn the same helper every other media path spawns and read what it
/// prints.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FfmpegBuildCapabilities {
    /// Path of the helper that was asked.
    pub executable: PathBuf,
    /// Whether that path is the program this package carries, an override, or
    /// whatever `PATH` answered. A capability report from a `PATH` helper
    /// describes a DIFFERENT program than the one the export writer links.
    pub provenance: crate::media_helpers::HelperProvenance,
    /// Muxer names this build reports as `E` (writable), sorted.
    pub muxers: Vec<String>,
    /// Encoder names this build reports, sorted. Includes both audio and video;
    /// [`Self::video_encoders`] and [`Self::audio_encoders`] split them.
    pub encoders: Vec<String>,
}

impl FfmpegBuildCapabilities {
    /// Video encoder names, recognised by the `V` in FFmpeg's own listing.
    pub fn video_encoders(&self) -> Vec<&str> {
        self.encoders
            .iter()
            .map(String::as_str)
            .filter(|name| VIDEO_ENCODER_NAMES.contains(name))
            .collect()
    }

    /// Audio encoder names, recognised the same way.
    pub fn audio_encoders(&self) -> Vec<&str> {
        self.encoders
            .iter()
            .map(String::as_str)
            .filter(|name| AUDIO_ENCODER_NAMES.contains(name))
            .collect()
    }

    /// Whether this build carries a writer for the named container.
    pub fn has_muxer(&self, name: &str) -> bool {
        self.muxers.iter().any(|muxer| muxer == name)
    }

    /// Whether this build carries the named encoder.
    pub fn has_encoder(&self, name: &str) -> bool {
        self.encoders.iter().any(|encoder| encoder == name)
    }
}

/// Encoder names the export dialog can offer, by media kind.
///
/// These are *candidate* names to classify an FFmpeg listing with, not a claim
/// that they exist. An FFmpeg listing prints a `V` or `A` column that says the
/// same thing, but parsing that column couples this code to the exact column
/// positions of a help table; matching known names is stable across builds and
/// lets the caller report "carried but not selected" separately from "absent".
const VIDEO_ENCODER_NAMES: &[&str] = &[
    "ffv1",
    "h264_videotoolbox",
    "h264_nvenc",
    "h264_mf",
    "h264_vaapi",
    "libx264",
    "libvpx-vp9",
    "libsvtav1",
    "libaom-av1",
    "prores_ks",
    "png",
    "tiff",
    "mpeg4",
    "h263",
];
const AUDIO_ENCODER_NAMES: &[&str] = &[
    "aac",
    "libopus",
    "pcm_s16le",
    "pcm_s24le",
    "flac",
    "libmp3lame",
    "mp3",
];

/// What encoders and containers the FFmpeg this process links carries.
///
/// The same inversion the probe, the artifacts and the clean-up use: `or_core`
/// must not link FFmpeg, so the inventory lives where the runtime does and is
/// registered here. Once a reader is installed it answers instead of a spawned
/// program, which is the only way this report can describe the build the export
/// writer actually uses.
pub trait InProcessExportInventory: Send + Sync {
    /// Container names this build can write, sorted.
    fn muxers(&self) -> Vec<String>;
    /// Encoder names this build carries, sorted.
    fn encoders(&self) -> Vec<String>;
}

static IN_PROCESS_EXPORT_INVENTORY: OnceLock<Arc<dyn InProcessExportInventory>> = OnceLock::new();

/// Registers the in-process inventory. Later calls are ignored.
pub fn install_in_process_export_inventory(inventory: Arc<dyn InProcessExportInventory>) {
    let _ = IN_PROCESS_EXPORT_INVENTORY.set(inventory);
}

/// Whether an export inventory comes from this process rather than a program.
pub fn in_process_export_inventory_installed() -> bool {
    IN_PROCESS_EXPORT_INVENTORY.get().is_some()
}

fn in_process_export_inventory() -> Option<Arc<dyn InProcessExportInventory>> {
    IN_PROCESS_EXPORT_INVENTORY.get().cloned()
}

/// Audits the packaged FFmpeg build by asking it.
///
/// **Two spawns, not one.** These are not flags FFmpeg accumulates: each listing
/// option prints its table and exits when it is reached, so `-muxers -encoders`
/// in one command prints the container table and stops — measured on the shipped
/// 8.1.3 build, which answered with `Formats:` and nothing else. Asking twice is
/// the only way to see both.
///
/// A build that cannot be resolved or that exits non-zero is an error rather than
/// an empty capability set, because "no muxers" and "no helper" have different
/// fixes.
pub fn describe_ffmpeg_build() -> Result<FfmpegBuildCapabilities, AudioCleanupError> {
    // An explicitly named program wins, exactly as it does for the probe: a
    // caller who set `OR_FFMPEG_PATH` is asking about THAT program. Otherwise the
    // report describes the libraries this process links, because those are what
    // an export runs through — asking a different program would describe a build
    // the product cannot use.
    if !crate::media_helpers::ffmpeg_program_named_by_environment()
        && let Some(inventory) = in_process_export_inventory()
    {
        let mut muxers = inventory.muxers();
        muxers.sort();
        muxers.dedup();
        let mut encoders = inventory.encoders();
        encoders.sort();
        encoders.dedup();
        return Ok(FfmpegBuildCapabilities {
            executable: std::env::current_exe().unwrap_or_default(),
            provenance: crate::media_helpers::HelperProvenance::Linked,
            muxers,
            encoders,
        });
    }
    let executable = crate::media_helpers::ffmpeg_executable();
    let muxers = parse_helper_listing(&ask_helper(&executable, "-muxers")?, "Formats:");
    let encoders = parse_helper_listing(&ask_helper(&executable, "-encoders")?, "Encoders:");
    Ok(FfmpegBuildCapabilities {
        executable,
        provenance: crate::media_helpers::ffmpeg_provenance(),
        muxers,
        encoders,
    })
}

/// Runs one listing option and returns its table, or a stable failure code.
fn ask_helper(executable: &Path, listing: &str) -> Result<String, AudioCleanupError> {
    let output = Command::new(executable)
        .args(["-hide_banner", listing])
        .stdin(Stdio::null())
        .output()
        .map_err(|_| AudioCleanupError::new(AudioCleanupErrorCode::BackendUnavailable))?;
    if !output.status.success() {
        return Err(AudioCleanupError::new(
            AudioCleanupErrorCode::BackendUnavailable,
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Reads the names out of one FFmpeg `-muxers` or `-encoders` table.
///
/// FFmpeg prints a banner, a heading, and then indented rows of the form
/// ` E  name   description` or ` V....D name  description`. The name is the
/// token after the flags column. A heading with no rows is an empty capability
/// list, which is exactly what a `--disable-everything` build with an empty
/// whitelist would report.
fn parse_helper_listing(text: &str, heading: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        if line.trim() == heading {
            inside = true;
            continue;
        }
        if !inside {
            continue;
        }
        // A blank line or a new heading ends the table. FFmpeg's headings sit at
        // column zero and every row is indented, so a line with no leading space
        // is the next section — which is why `-muxers -encoders` in one spawn
        // does not report the encoder table as more containers.
        if line.trim().is_empty() || !line.starts_with(' ') {
            break;
        }
        let mut fields = line.split_whitespace();
        let Some(flags) = fields.next() else {
            continue;
        };
        // Entries that cannot be written carry a leading `D`, not a space; the
        // flags column is always the first field and is never the name.
        if !flags.starts_with('E') && !flags.starts_with('V') && !flags.starts_with('A') {
            continue;
        }
        let Some(name) = fields.next() else {
            continue;
        };
        // The table opens with a legend of its own flag letters (` V..... = Video`,
        // ` .E = Muxing supported`) and a `------` rule. Those lines satisfy the
        // flags test above, so they are skipped by their second field being `=`
        // or a run of dashes rather than by position — a build that adds a legend
        // row must not become a build with an encoder called `=`.
        if name == "=" || name.starts_with('-') || name.starts_with('=') {
            continue;
        }
        names.push(name.to_owned());
    }
    names.sort();
    names.dedup();
    names
}

/// Measures a file's own noise floor at the default percentile.
pub fn measure_noise_floor(source: &Path) -> Result<i32, AudioCleanupError> {
    measure_noise_floor_db(source, NOISE_FLOOR_PERCENTILE)
}

/// Convenience for a caller that only has paths.
pub fn clean_audio_file(
    source: &Path,
    destination: &Path,
    noise_floor_db: i32,
    reduction_db: u32,
) -> Result<AudioCleanupResult, AudioCleanupError> {
    clean_audio(&AudioCleanupRequest {
        source: source.to_path_buf(),
        destination: destination.to_path_buf(),
        noise_floor_db,
        reduction_db,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> AudioCleanupRequest {
        AudioCleanupRequest {
            source: PathBuf::from("/tmp/or-cleanup-source.wav"),
            destination: PathBuf::from("/tmp/or-cleanup-out.wav"),
            noise_floor_db: -27,
            reduction_db: 18,
        }
    }

    #[test]
    fn the_chain_carries_the_measured_floor_and_the_reduction() {
        let arguments = audio_cleanup_arguments(&request());
        let rendered = arguments
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert!(rendered.contains(&"afftdn=nf=-27:nr=18".to_owned()));
        // Video is dropped: this is an audio clean-up, not a re-encode.
        assert!(rendered.contains(&"-vn".to_owned()));
        assert!(rendered.iter().any(|argument| argument == "pcm_s16le"));
        assert_eq!(
            rendered.last().map(String::as_str),
            Some("/tmp/or-cleanup-out.wav")
        );
    }

    #[test]
    fn a_destination_that_is_the_source_under_another_spelling_is_refused() {
        // The guard compared `Path`s, and two spellings of one file are two `Path`s. Measured on
        // this host: `--out sub/../audio.wav` with `--source audio.wav` passed the equality check,
        // the filter opened its DESTINATION (which is the source), truncated it, and the source was
        // gone. The refusal has to be about the FILE, not the string.
        let scratch = or_scratch::Scratch::new("cleanup-alias");
        let source = scratch.path().join("audio.wav");
        std::fs::write(&source, b"not really a wav, but it exists").unwrap();
        std::fs::create_dir(scratch.path().join("sub")).unwrap();
        let alias = scratch.path().join("sub").join("..").join("audio.wav");
        assert_ne!(alias, source, "the two spellings must differ as paths");
        assert_eq!(
            std::fs::canonicalize(&alias).unwrap(),
            std::fs::canonicalize(&source).unwrap(),
            "but they name one file"
        );

        let error = clean_audio(&AudioCleanupRequest {
            destination: alias,
            ..AudioCleanupRequest {
                source: source.clone(),
                ..request()
            }
        })
        .unwrap_err();
        assert_eq!(error.code(), AudioCleanupErrorCode::InvalidArguments);
        assert_eq!(
            std::fs::read(&source).unwrap(),
            b"not really a wav, but it exists",
            "the source must be untouched"
        );
    }

    #[test]
    fn a_destination_that_is_a_different_file_is_still_allowed() {
        // The guard must not become "no clean-up may write where a file exists": an existing
        // destination that is NOT the source is ordinary.
        let scratch = or_scratch::Scratch::new("cleanup-elsewhere");
        let source = scratch.path().join("audio.wav");
        std::fs::write(&source, b"source").unwrap();
        let destination = scratch.path().join("out.wav");
        std::fs::write(&destination, b"an older result").unwrap();
        assert!(!names_the_same_file(&destination, &source));

        // Refused for the missing helper rather than for the destination, which is the claim: the
        // path check passed. This host may or may not have ffmpeg, so the code is not asserted.
        let _ = clean_audio(&AudioCleanupRequest {
            destination,
            ..AudioCleanupRequest {
                source,
                ..request()
            }
        });
    }

    #[test]
    fn a_missing_source_is_refused_before_the_helper_runs() {
        let error = clean_audio(&AudioCleanupRequest {
            source: PathBuf::from("/tmp/or-no-such-source-4e2.wav"),
            ..request()
        })
        .unwrap_err();
        assert_eq!(error.code(), AudioCleanupErrorCode::InvalidArguments);
    }

    #[test]
    fn the_accepted_floor_range_is_the_one_the_filter_accepts() {
        // The validator admitted -120..=-1 while `afftdn` accepts -80..=-20, so a MEASURED floor
        // outside the filter's range was valid input and a failed run. Driven on this host: a
        // 440 Hz tone at -72 dB measured below -80, the filter answered `Value … for parameter 'nf'
        // out of range [-80 - -20]`, and the cleanup reported GENERATION_FAILED on material that was
        // merely quiet.
        assert_eq!(MIN_NOISE_FLOOR_DB, FILTER_MIN_NOISE_FLOOR_DB);
        assert_eq!(MAX_NOISE_FLOOR_DB, FILTER_MAX_NOISE_FLOOR_DB);
        // Both ends, because a range that is right at one end and wrong at the other is the shape
        // this defect had.
        for out_of_range in [FILTER_MIN_NOISE_FLOOR_DB - 1, FILTER_MAX_NOISE_FLOOR_DB + 1] {
            let error = clean_audio(&AudioCleanupRequest {
                noise_floor_db: out_of_range,
                ..request()
            })
            .unwrap_err();
            assert_eq!(
                error.code(),
                AudioCleanupErrorCode::InvalidArguments,
                "a floor the filter cannot run must be a bad argument, not a failed render"
            );
        }
    }

    #[test]
    fn a_cleanup_never_removes_the_destination_it_was_given() {
        // The failure paths used `remove_file(&request.destination)`, which is right for a file this
        // run half-wrote and wrong for one that was already there. Measured: a destination holding a
        // good 88 kB WAV became GENERATION_FAILED and the good result was gone.
        //
        // The permanent rule is checked in the SOURCE, because a fixture cannot reach it
        // deterministically: ffmpeg opens its OUTPUT last, so a bad INPUT leaves the destination
        // untouched and a lane built on one stays green under the old code. This is the same move
        // the render-pool lane makes — the property belongs to the file, and the file is readable.
        let source =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/audio_cleanup.rs"))
                .expect("the crate's own source");
        let body_start = source
            .find("pub fn clean_audio(")
            .expect("clean_audio exists");
        let body = &source[body_start..];
        let body_end = body.find("\n}\n").expect("clean_audio ends");
        let body = &body[..body_end];
        assert!(
            !body.contains("remove_file(&request.destination)"),
            "clean_audio must never delete the destination it was given: a failed run has no claim \
             on a file that was already there"
        );
        assert!(
            body.contains("remove_file(&staging)"),
            "clean_audio must clean up its own staging file"
        );
        // And the staging name must keep the extension, or ffmpeg cannot infer its container — the
        // first version of this fix staged as `.part` and every run failed.
        assert!(
            body.contains(r#".or-cleanup-{}-{}"#),
            "the staging name must not add a suffix of its own"
        );
    }

    #[test]
    fn implausible_parameters_are_refused() {
        for noise_floor_db in [-200, 0, 12] {
            let error = clean_audio(&AudioCleanupRequest {
                source: std::env::current_exe().unwrap(),
                noise_floor_db,
                ..request()
            })
            .unwrap_err();
            assert_eq!(error.code(), AudioCleanupErrorCode::InvalidArguments);
        }
        let error = clean_audio(&AudioCleanupRequest {
            source: std::env::current_exe().unwrap(),
            reduction_db: 0,
            ..request()
        })
        .unwrap_err();
        assert_eq!(error.code(), AudioCleanupErrorCode::InvalidArguments);
    }

    #[test]
    fn the_statistics_arguments_decode_one_mono_wav() {
        // The bundle's FFmpeg has no null muxer and no astats filter, so the
        // measurement can only be a WAV the crate reads itself.
        let decoded = Path::new("/tmp/or-decoded.wav");
        let arguments = statistics_arguments(Path::new("/tmp/or-source.wav"), decoded)
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert!(
            arguments.windows(2).any(|pair| pair == ["-ac", "1"]),
            "{arguments:?}"
        );
        assert!(
            arguments.windows(2).any(|pair| pair == ["-f", "wav"]),
            "{arguments:?}"
        );
        assert_eq!(
            arguments.last().map(String::as_str),
            Some("/tmp/or-decoded.wav")
        );
        assert!(
            !arguments.iter().any(|argument| argument.contains("astats")),
            "{arguments:?}"
        );
    }

    #[test]
    fn window_rms_reports_levels_and_skips_digital_silence() {
        // Full-scale halving is -6.02 dBFS; a silent window has no finite level.
        let windows = window_rms_dbfs(&[16_384, -16_384, 16_384, -16_384, 0, 0], 2);
        assert_eq!(windows.len(), 2);
        assert!((windows[0] + 6.0206).abs() < 0.01, "{windows:?}");
        assert_eq!(window_rms_dbfs(&[0, 0, 0, 0], 2), Vec::<f64>::new());
    }

    #[test]
    fn a_wav_written_by_the_helper_is_read_back_as_samples() {
        let path = std::env::temp_dir().join(format!("or-wav-read-{}.wav", std::process::id()));
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36u32 + 8).to_le_bytes());
        bytes.extend_from_slice(b"WAVE");
        bytes.extend_from_slice(b"LIST");
        bytes.extend_from_slice(&4u32.to_le_bytes());
        bytes.extend_from_slice(b"INFO");
        bytes.extend_from_slice(b"fmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&[1, 0, 1, 0, 0x80, 0xbb, 0, 0]);
        bytes.extend_from_slice(&[0, 0xee, 2, 0, 2, 0, 16, 0]);
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&4u32.to_le_bytes());
        bytes.extend_from_slice(&1i16.to_le_bytes());
        bytes.extend_from_slice(&(-2i16).to_le_bytes());
        std::fs::write(&path, &bytes).unwrap();
        let samples = read_wav_pcm16(&path);
        let _ = std::fs::remove_file(&path);
        assert_eq!(samples, Some(vec![1, -2]));
    }

    #[test]
    fn a_silent_source_has_no_measurable_window() {
        // Digital silence has no finite level, so the window set is empty and the
        // caller learns the material has no audio instead of being told the run failed.
        assert!(window_rms_dbfs(&[0i16; 4_800], WINDOW_SAMPLES).is_empty());
        assert_eq!(
            AudioCleanupErrorCode::SilentSource.as_str(),
            "CLEANUP_SILENT_SOURCE"
        );
    }

    #[test]
    fn the_percentile_picks_the_quietest_windows() {
        let windows = vec![
            -30.0, -29.0, -28.0, -12.0, -11.0, -10.0, -9.0, -8.0, -7.0, -6.0,
        ];
        // The quietest tenth of ten windows is the first one.
        assert_eq!(percentile(&windows, 0.1), Some(-30.0));
        assert_eq!(percentile(&windows, 0.5), Some(-11.0));
        assert_eq!(percentile(&windows, 1.0), Some(-6.0));
        assert_eq!(percentile(&[], 0.1), None);
        assert_eq!(percentile(&windows, 1.5), None);
    }

    #[test]
    fn writing_over_the_source_is_refused() {
        let error = clean_audio(&AudioCleanupRequest {
            source: std::env::current_exe().unwrap(),
            destination: std::env::current_exe().unwrap(),
            ..request()
        })
        .unwrap_err();
        assert_eq!(error.code(), AudioCleanupErrorCode::InvalidArguments);
    }

    #[test]
    fn a_missing_helper_is_reported_as_a_backend_failure() {
        // The resolver takes the override first, so a path that cannot exist makes
        // the spawn fail without touching the real helper.
        let previous = std::env::var_os(crate::media_helpers::FFMPEG_PATH_ENVIRONMENT_VARIABLE);
        // SAFETY: `set_var`/`remove_var` are unsafe because an environment change
        // races any other thread reading the environment. This test owns the
        // variable for its whole body, runs no concurrent helper spawn of its
        // own, and restores the previous value below; the caveat is the one
        // `std` documents, not a data race this code introduces.
        unsafe {
            std::env::set_var(
                crate::media_helpers::FFMPEG_PATH_ENVIRONMENT_VARIABLE,
                "/tmp/or-no-such-helper-7c1/ffmpeg",
            );
        }
        let error = clean_audio_file(
            &std::env::current_exe().unwrap(),
            Path::new("/tmp/or-out.wav"),
            -30,
            12,
        )
        .unwrap_err();
        match previous {
            // SAFETY: see above; this is the restore half of the same
            // single-owner window.
            Some(value) => unsafe {
                std::env::set_var(
                    crate::media_helpers::FFMPEG_PATH_ENVIRONMENT_VARIABLE,
                    value,
                )
            },
            // SAFETY: the variable was unset before the test and no other thread
            // reads it during the window; this restores that state.
            None => unsafe {
                std::env::remove_var(crate::media_helpers::FFMPEG_PATH_ENVIRONMENT_VARIABLE)
            },
        }
        assert_eq!(error.code(), AudioCleanupErrorCode::BackendUnavailable);
    }
}

#[cfg(test)]
mod build_capability_tests {
    use super::parse_helper_listing;

    /// A listing with the shipped build's shape: a flags column, then the name,
    /// then a description that may contain anything.
    const SHIPPED: &str = "\
Formats:
 D.. = Demuxing supported
 .E. = Muxing supported
 ..d = Is a device
 ---
  E  image2          image2 sequence
  E  matroska        Matroska
  E  mp4             MP4 (MPEG-4 Part 14)
   D  avi             AVI (Audio Video Interleaved)
Encoders:
 V..... = Video
 A..... = Audio
 ------
 V.S..D ffv1              FFmpeg video codec #1
 V....D h264_videotoolbox VideoToolbox H.264 Encoder (codec h264)
 A....D aac               AAC (Advanced Audio Coding)
 A....D pcm_s16le         PCM signed 16-bit little-endian
";

    #[test]
    fn only_writable_containers_are_reported() {
        let muxers = parse_helper_listing(SHIPPED, "Formats:");
        assert_eq!(muxers, vec!["image2", "matroska", "mp4"]);
        // A demux-only container must not appear: the audit answers "what can
        // this build write", and an `.E` column is the difference.
        assert!(!muxers.contains(&"avi".to_owned()));
    }

    #[test]
    fn encoder_names_are_read_past_the_flags_column() {
        let encoders = parse_helper_listing(SHIPPED, "Encoders:");
        assert_eq!(
            encoders,
            vec!["aac", "ffv1", "h264_videotoolbox", "pcm_s16le"]
        );
    }

    /// A heading that never appears yields nothing rather than the whole file,
    /// which is what stops a renamed heading from silently reporting every word
    /// in the banner as an encoder.
    #[test]
    fn a_missing_heading_reports_nothing() {
        assert!(parse_helper_listing(SHIPPED, "Codecs:").is_empty());
    }

    /// The table ends at the first blank line, so a section after it is not
    /// swallowed into the previous list.
    #[test]
    fn a_blank_line_ends_the_table() {
        let text = "Encoders:\n A....D aac  AAC\n\nEncoders:\n A....D libopus  Opus\n";
        assert_eq!(parse_helper_listing(text, "Encoders:"), vec!["aac"]);
    }

    /// The classifier splits a real listing into video and audio by known names,
    /// and an unknown name is reported by neither even though it was listed.
    #[test]
    fn encoders_are_split_into_video_and_audio_by_name() {
        use super::FfmpegBuildCapabilities;
        use std::path::PathBuf;
        let capabilities = FfmpegBuildCapabilities {
            executable: PathBuf::from("ffmpeg"),
            provenance: crate::media_helpers::HelperProvenance::Path,
            muxers: vec!["matroska".to_owned()],
            encoders: vec![
                "aac".to_owned(),
                "ffv1".to_owned(),
                "libopus".to_owned(),
                "pcm_s16le".to_owned(),
                "some_new_encoder".to_owned(),
            ],
        };
        assert_eq!(capabilities.video_encoders(), vec!["ffv1"]);
        assert_eq!(
            capabilities.audio_encoders(),
            vec!["aac", "libopus", "pcm_s16le"]
        );
        assert!(capabilities.has_muxer("matroska"));
        assert!(!capabilities.has_muxer("webm"));
        assert!(capabilities.has_encoder("ffv1"));
        assert!(!capabilities.has_encoder("prores_ks"));
        // Listed but unclassified: neither kind claims it.
        assert!(!capabilities.video_encoders().contains(&"some_new_encoder"));
        assert!(!capabilities.audio_encoders().contains(&"some_new_encoder"));
    }
}
