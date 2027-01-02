//! Which encoder an export may use, and why one was picked.
//!
//! This module is pure policy: it never probes FFmpeg, wgpu or the operating
//! system. A caller measures what the machine can actually do (`or_media`
//! opens the codecs, `or_render` enumerates the adapters) and hands the facts
//! here, so the same decision runs in a test, the app, the CLI and an export
//! job — and the choice is made once per job, never inside the frame loop.

use serde::{Deserialize, Serialize};

use crate::ExportQuality;

/// How an export should use this machine.
///
/// There is one answer: the plan is resolved from what this machine actually
/// opened on this boot. The setting keeps a wire name because an export request
/// records it and older settings files carry one, but the tiers that name once
/// had (`recommended`, `maximum_performance`, `balanced`, `compatibility`) are
/// gone — each of them asked a person to answer a question the machine can
/// answer itself, and every one of them still ended in the same probe.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PerformanceProfile {
    /// The fastest path that opened here, with the reason recorded.
    #[default]
    Automatic,
}

impl PerformanceProfile {
    pub const ALL: [Self; 1] = [Self::Automatic];

    pub const fn wire_name(self) -> &'static str {
        "automatic"
    }

    /// Parses the wire name the settings file and the export request carry.
    ///
    /// The names of the retired tiers still parse, because a settings file, a
    /// script or an agent may carry one; they all mean the same thing now.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "" => None,
            "automatic" | "recommended" | "maximum_performance" | "balanced" | "compatibility" => {
                Some(Self::Automatic)
            }
            _ => None,
        }
    }

    /// The quality an export dialog should start on.
    ///
    /// Quality is an output choice, so it stays in the export dialog and is
    /// never inferred from a machine preference.
    pub const fn default_quality(self) -> ExportQuality {
        ExportQuality::Quality
    }
}

/// One decoder the linked FFmpeg carries.
///
/// OR decodes in software today, so this answers "can this machine read the
/// format at all", not "is a hardware decoder available".
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecoderCandidate {
    pub name: String,
    pub present: bool,
}

/// One encoder the build carries, and whether this machine opened it.
///
/// `present` is compile-time (the linked FFmpeg has the encoder); `opens` is
/// the runtime probe the export itself performs, so a profile never selects an
/// encoder that would fail on its first frame.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct EncoderCandidate {
    pub name: String,
    pub present: bool,
    pub opens: bool,
    /// True when the encoder reads GPU surfaces rather than host memory.
    pub hardware: bool,
    /// Why a present encoder did not open, phrased for a person.
    pub note: Option<String>,
    /// Whether the probe opened this encoder for a 10-bit frame (`P010LE`
    /// or `YUV420P10LE`), when it is a hardware or software encoder that
    /// could carry 10-bit H.264.
    pub opens_10bit: bool,
    /// Largest canvas dimension the encoder accepts (0 = no stated ceiling).
    pub max_dimension: u32,
}

/// The encoder an export job will open, and the reasons around it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ExportEncodingPlan {
    pub profile: PerformanceProfile,
    /// The encoder name to open, when the build carries any usable H.264 one.
    pub h264_encoder: Option<String>,
    pub hardware: bool,
    pub software: bool,
    /// Set when an explicit request could not be honoured.
    pub fallback: Option<String>,
    /// What the person should know about this machine, in reading order.
    pub notes: Vec<String>,
}

impl ExportEncodingPlan {
    /// A one-line explanation for a status surface or an export receipt.
    pub fn summary(&self) -> String {
        match &self.h264_encoder {
            Some(encoder) if self.hardware => format!("{encoder} (hardware)"),
            Some(encoder) if self.software => format!("{encoder} (software)"),
            Some(encoder) => encoder.clone(),
            None => "no usable H.264 encoder".to_owned(),
        }
    }
}

/// Whether the operating system itself ships this encoder.
///
/// VideoToolbox, Media Foundation and VAAPI are the platform's own path;
/// NVENC, AMF and OpenH264 come from a vendor or a bundled library and can
/// change behaviour with a driver update, so they are a second choice when the
/// platform path also opened.
fn is_platform_encoder(name: &str) -> bool {
    matches!(name, "h264_videotoolbox" | "h264_mf" | "h264_vaapi")
}

/// The smallest canvas each platform encoder will open, measured rather than
/// assumed.
///
/// Media Foundation's H.264 MFT refuses a small surface: a 48x48 frame opens,
/// a 32x32 frame fails at open with "Generic error in an external library".
/// The probe runs at 64x64, so without this floor a tiny canvas would pick
/// `h264_mf` from the probe and then fail the export with a message claiming
/// the machine has no H.264 encoder at all.
pub fn h264_canvas_floor(name: &str) -> Option<(u32, u32)> {
    match name {
        "h264_mf" => Some((48, 48)),
        _ => None,
    }
}

/// Marks every encoder whose measured floor is above this canvas as not
/// opening, with the reason, so the plan chooses a candidate that can really
/// encode this frame instead of one that only opens at probe size.
pub fn apply_canvas_floor(candidates: &mut [EncoderCandidate], width: u32, height: u32) {
    for candidate in candidates.iter_mut() {
        let Some((floor_width, floor_height)) = h264_canvas_floor(&candidate.name) else {
            continue;
        };
        if candidate.present && (width < floor_width || height < floor_height) {
            candidate.opens = false;
            candidate.note = Some(format!(
                "{} needs a canvas of at least {floor_width}x{floor_height}; this export is {width}x{height}",
                candidate.name
            ));
        }
    }
}

/// Resolves the H.264 encoder an export job should open.
///
/// An explicit `requested` name wins whenever it is present and opened: a
/// person who chose an encoder should get that encoder. When the request
/// cannot be honoured the plan says why and falls back to the automatic
/// choice, so an export still produces a file instead of failing on a
/// preference.
/// The video bitrate an export of `width` x `height` targets, at a quality.
///
/// In `or_core` rather than beside the encoder because TWO callers need the same
/// answer: the encoder, which spends the bits, and the export dialog, which has
/// to tell a person roughly how large the file will be before they choose it. A
/// second rate table in the UI would be a different answer to one question, and
/// the estimate would drift the first time the encoder changed.
///
/// The base rate stays inside the bounds the profiles always had; `Quality`
/// spends half again as much on the picture without leaving those bounds.
/// How large an export of this shape can be, for a dialog to put in front of a
/// person before they choose it.
///
/// The word is BOUND, not size, and the distinction was measured rather than
/// assumed. On `17.orproj` (1920x1080, 30 fps, mostly static frames, a text
/// track and four audio tracks) the delivered files were:
///
/// | profile | bytes for 120 frames | bytes per frame | what the model said |
/// |---|---|---|---|
/// | MP4 Quality | 912 334 | 7 603 | 40 000 (a 9.33 Mbps target) |
/// | MP4 Speed | 833 119 | 6 943 | 27 000 (a 6.22 Mbps target) |
/// | WebM Quality | 364 024 | 3 034 | — |
/// | FFV1/PCM | 8 058 353 | 67 153 | 8 294 400 (raw RGBA) |
/// | PNG sequence | 23 860 620 | 198 838 | 6 220 800 (raw RGB) |
///
/// Two things follow. A rate-controlled encoder is given a TARGET and lands far
/// below it when the picture is simple, so its bitrate is a ceiling and never a
/// prediction — a dialog promising "about 680 MB" for a file that comes out at
/// 194 MB has taught the person to distrust the number. A lossless encoder and
/// a sequence have no target at all: their size follows how much detail the
/// picture holds, and the raw frame size is only the upper end of a range whose
/// lower end this content sat 30x below.
///
/// So the bound uses the bitrate for a rate-controlled profile (true ceiling)
/// and a measured bytes-per-pixel figure for the two that write frames, marked
/// as the rough middle of what this tree's own exports produced rather than as
/// a limit. Nothing here claims to know a size.
pub fn export_size_bound(
    profile: crate::ExportProfile,
    width: u32,
    height: u32,
    quality: ExportQuality,
    frames: u64,
    frame_rate_numerator: u64,
    frame_rate_denominator: u64,
) -> Option<u64> {
    if frames == 0 || frame_rate_numerator == 0 || frame_rate_denominator == 0 {
        return None;
    }
    let seconds = frames.saturating_mul(frame_rate_denominator) / frame_rate_numerator.max(1);
    let seconds = seconds.max(1);
    let pixels = u64::from(width) * u64::from(height);
    match profile {
        crate::ExportProfile::WavPcmS16le => {
            // A stem's size is its duration at the PCM rate, exactly: no
            // encoder choice and no picture changes it.
            Some(audio_bitrate(profile).saturating_mul(seconds) / 8)
        }
        crate::ExportProfile::PngSequence => {
            // Measured 198 838 bytes per 1080p frame on this tree's own export
            // (0.096 bytes per pixel). Ten bytes per hundred pixels is that
            // figure rounded up, so the bound is above the measurement rather
            // than below it.
            let per_frame = pixels.saturating_mul(1) / 10;
            Some(per_frame.saturating_mul(frames))
        }
        crate::ExportProfile::MatroskaFfv1PcmS16le => {
            // Measured 67 153 bytes per 1080p frame (0.032 bytes per pixel).
            // Four hundredths of a byte per pixel sits about a quarter above
            // that, which leaves room for a busier picture than this test
            // project without turning the figure into a shrug.
            let per_frame = pixels.saturating_mul(4) / 100;
            Some(
                per_frame
                    .saturating_mul(frames)
                    .saturating_add(audio_bitrate(profile).saturating_mul(seconds) / 8),
            )
        }
        crate::ExportProfile::Mp4H264Aac
        | crate::ExportProfile::WebmVp9Opus
        | crate::ExportProfile::Mp4H265Aac
        | crate::ExportProfile::WebmAv1Opus
        | crate::ExportProfile::Mp4Av1Aac => {
            let video = video_bitrate(width, height, quality).saturating_mul(seconds) / 8;
            let audio = audio_bitrate(profile).saturating_mul(seconds) / 8;
            Some(video.saturating_add(audio))
        }
        crate::ExportProfile::ProresMovPcmS16le => {
            // ProRes 422 HQ is intra-only and its rate is dominated by the
            // picture, not by motion: Apple's own figures put 1080p30 near
            // 220 Mbps. Half a byte per pixel is above that (a 1080p30 frame at
            // 220 Mbps is ~0.29 bytes per pixel) and stays a bound rather than
            // a prediction, matching how the lossless arm works.
            let per_frame = pixels / 2;
            Some(
                per_frame
                    .saturating_mul(frames)
                    .saturating_add(audio_bitrate(profile).saturating_mul(seconds) / 8),
            )
        }
    }
}

/// The video bitrate an export of `width` x `height` targets, at a quality.
///
/// In `or_core` rather than beside the encoder because TWO callers need the same
/// answer: the encoder, which spends the bits, and the export dialog, which has
/// to tell a person roughly how large the file will be before they choose it. A
/// second rate table in the UI would be a different answer to one question, and
/// the estimate would drift the first time the encoder changed.
///
/// The base rate stays inside the bounds the profiles always had; `Quality`
/// spends half again as much on the picture without leaving those bounds.
///
/// Measured on `17.orproj`, this target is a CEILING and not a prediction: the
/// encoder was told 9.33 Mbps for a 1080p Quality export and delivered 1.82, so
/// the export dialog's figure is a "at most" rather than an "about". See
/// `export_size_bound` for the whole table.
pub fn video_bitrate(width: u32, height: u32, quality: ExportQuality) -> u64 {
    let base = (u64::from(width) * u64::from(height) * 3).clamp(500_000, 12_000_000);
    match quality {
        ExportQuality::Quality => (base + base / 2).clamp(500_000, 12_000_000),
        ExportQuality::Speed => base,
        ExportQuality::Balanced => (base + base / 4).clamp(500_000, 12_000_000),
        ExportQuality::High => (base * 2).clamp(500_000, 24_000_000),
        ExportQuality::Master => (base * 3).clamp(500_000, 40_000_000),
    }
}

/// The same estimate with explicit per-job bitrate/audio choices.
///
/// `export_size_bound` above keeps its historical signature for old callers; the
/// dialog and bridge use this form so the estimate follows the resolution, FPS,
/// custom bitrate, bit depth and audio bitrate actually selected.
#[allow(clippy::too_many_arguments)]
pub fn export_size_bound_with_settings(
    profile: crate::ExportProfile,
    width: u32,
    height: u32,
    quality: ExportQuality,
    settings: &crate::ExportSettings,
    frames: u64,
    frame_rate_numerator: u64,
    frame_rate_denominator: u64,
) -> Option<u64> {
    if frames == 0 || frame_rate_numerator == 0 || frame_rate_denominator == 0 {
        return None;
    }
    let seconds =
        (frames.saturating_mul(frame_rate_denominator) / frame_rate_numerator.max(1)).max(1);
    let pixels = u64::from(width) * u64::from(height);
    let bit_depth_factor = if settings.video_bit_depth >= 10 {
        13
    } else {
        10
    };
    let audio = audio_bitrate_with_settings(profile, settings);
    let video_for = || {
        if let Some(bitrate) = settings.video_bitrate_bps {
            return bitrate;
        }
        if let Some(crf) = settings.video_crf {
            // A lower CRF spends more bits; 0 is near-lossless, 51 is tiny.
            let factor = (60u64.saturating_sub(u64::from(crf))).clamp(4, 60);
            return (pixels.saturating_mul(factor) / 8).clamp(250_000, 250_000_000);
        }
        video_bitrate(width, height, quality).saturating_mul(bit_depth_factor) / 10
    };
    match profile {
        crate::ExportProfile::WavPcmS16le => Some(audio.saturating_mul(seconds) / 8),
        crate::ExportProfile::PngSequence => {
            let per_frame = pixels.saturating_mul(1) / 10;
            Some(per_frame.saturating_mul(frames))
        }
        crate::ExportProfile::MatroskaFfv1PcmS16le => {
            let per_frame = pixels.saturating_mul(4) / 100;
            Some(
                per_frame
                    .saturating_mul(frames)
                    .saturating_add(audio.saturating_mul(seconds) / 8),
            )
        }
        crate::ExportProfile::Mp4H264Aac
        | crate::ExportProfile::WebmVp9Opus
        | crate::ExportProfile::Mp4H265Aac
        | crate::ExportProfile::WebmAv1Opus
        | crate::ExportProfile::Mp4Av1Aac => {
            let video = video_for().saturating_mul(seconds) / 8;
            Some(video.saturating_add(audio.saturating_mul(seconds) / 8))
        }
        crate::ExportProfile::ProresMovPcmS16le => {
            let per_frame = pixels / 2;
            Some(
                per_frame
                    .saturating_mul(frames)
                    .saturating_add(audio.saturating_mul(seconds) / 8),
            )
        }
    }
}

/// The audio bitrate an export of `profile` targets.
///
/// No quality parameter, deliberately: the export quality control chooses how
/// the PICTURE is spent and says nothing about the sound, so a parameter here
/// would be one a caller passes and nothing reads — the shape that makes a
/// reader believe the setting does something.
///
/// A lossless or uncompressed profile reports its PCM rate, which is a fact
/// rather than a target: 48 kHz stereo S16LE is 1 536 000 bits per second.
pub fn audio_bitrate(profile: crate::ExportProfile) -> u64 {
    match profile {
        crate::ExportProfile::MatroskaFfv1PcmS16le
        | crate::ExportProfile::WavPcmS16le
        | crate::ExportProfile::ProresMovPcmS16le => 48_000 * 2 * 16,
        crate::ExportProfile::WebmVp9Opus | crate::ExportProfile::WebmAv1Opus => 128_000,
        crate::ExportProfile::Mp4H264Aac
        | crate::ExportProfile::Mp4H265Aac
        | crate::ExportProfile::Mp4Av1Aac => 192_000,
        // A sequence writes no audio stream at all.
        crate::ExportProfile::PngSequence => 0,
    }
}

/// Estimated audio bitrate for an explicit audio choice.
pub fn audio_bitrate_with_settings(
    profile: crate::ExportProfile,
    settings: &crate::ExportSettings,
) -> u64 {
    if settings
        .audio_codec
        .as_deref()
        .is_some_and(|codec| codec.eq_ignore_ascii_case("none"))
    {
        return 0;
    }
    let channels = u64::from(settings.audio_channels_checked());
    let rate = u64::from(settings.audio_sample_rate.max(8_000));
    let bit_depth = match settings.audio_bit_depth.as_str() {
        "24" => 24,
        "32f" => 32,
        _ => 16,
    };
    let pcm = rate * channels * bit_depth;
    match settings
        .audio_codec
        .as_deref()
        .map(|c| c.to_ascii_lowercase())
    {
        Some(codec) if codec == "aac" => u64::from(settings.audio_bitrate_bps.unwrap_or(192_000)),
        Some(codec) if codec == "opus" => u64::from(settings.audio_bitrate_bps.unwrap_or(128_000)),
        Some(codec) if codec == "flac" => pcm * 3 / 5,
        Some(codec) if codec == "alac" => pcm * 7 / 10,
        Some(codec) if codec == "pcm" => pcm,
        Some(_) => 0,
        None => match profile {
            crate::ExportProfile::MatroskaFfv1PcmS16le
            | crate::ExportProfile::WavPcmS16le
            | crate::ExportProfile::ProresMovPcmS16le => pcm,
            crate::ExportProfile::WebmVp9Opus | crate::ExportProfile::WebmAv1Opus => {
                u64::from(settings.audio_bitrate_bps.unwrap_or(128_000))
            }
            crate::ExportProfile::Mp4H264Aac
            | crate::ExportProfile::Mp4H265Aac
            | crate::ExportProfile::Mp4Av1Aac => {
                u64::from(settings.audio_bitrate_bps.unwrap_or(192_000))
            }
            crate::ExportProfile::PngSequence => 0,
        },
    }
}

pub fn plan_h264_encoding(
    profile: PerformanceProfile,
    requested: Option<&str>,
    candidates: &[EncoderCandidate],
) -> ExportEncodingPlan {
    plan_h264_encoding_for(profile, requested, candidates, 8, 0, 0)
}

/// Plans the H.264 encoder for one export profile: its width/height and
/// bit depth (10-bit uses the probe's `opens_10bit`), so a machine whose
/// hardware lanes only open 8-bit (or refuse the canvas) falls through to an
/// encoder that can really carry **this** profile instead of the first 8-bit
/// entry.
pub fn plan_h264_encoding_for(
    profile: PerformanceProfile,
    requested: Option<&str>,
    candidates: &[EncoderCandidate],
    bit_depth: u8,
    width: u32,
    height: u32,
) -> ExportEncodingPlan {
    let fits = |candidate: &EncoderCandidate| -> bool {
        if !candidate.present || !candidate.opens {
            return false;
        }
        if bit_depth >= 10 && !candidate.opens_10bit {
            return false;
        }
        if candidate.max_dimension > 0
            && (width > candidate.max_dimension || height > candidate.max_dimension)
        {
            return false;
        }
        true
    };
    plan_h264_encoding_inner(profile, requested, candidates, &fits)
}

fn plan_h264_encoding_inner(
    profile: PerformanceProfile,
    requested: Option<&str>,
    candidates: &[EncoderCandidate],
    fits: &dyn Fn(&EncoderCandidate) -> bool,
) -> ExportEncodingPlan {
    let mut notes = Vec::new();
    let mut fallback = None;

    if let Some(name) = requested.map(str::trim).filter(|name| !name.is_empty()) {
        match candidates.iter().find(|candidate| candidate.name == name) {
            None => {
                fallback = Some(format!(
                    "this build does not carry the {name} encoder; choosing automatically"
                ));
            }
            Some(candidate) if fits(candidate) => {
                return ExportEncodingPlan {
                    profile,
                    h264_encoder: Some(candidate.name.clone()),
                    hardware: candidate.hardware,
                    software: !candidate.hardware,
                    fallback,
                    notes,
                };
            }
            Some(candidate) => {
                fallback = Some(candidate.note.clone().unwrap_or_else(|| {
                    format!("{name} did not open on this machine; choosing automatically")
                }));
            }
        }
    }

    let usable: Vec<&EncoderCandidate> = candidates
        .iter()
        .filter(|candidate| fits(candidate))
        .collect();
    let chosen = usable
        .iter()
        .copied()
        .find(|candidate| candidate.hardware && is_platform_encoder(&candidate.name))
        .or_else(|| usable.iter().copied().find(|candidate| candidate.hardware))
        .or_else(|| usable.first().copied());

    // Every present-but-closed candidate explains itself, whether or not one of
    // them was usable: a person reading "no encoder" needs the floor that
    // excluded the platform encoder, not just the conclusion.
    for candidate in candidates {
        if candidate.present
            && !candidate.opens
            && let Some(note) = &candidate.note
        {
            notes.push(format!("{}: {note}", candidate.name));
        }
    }

    let Some(chosen) = chosen else {
        notes.push("no H.264 encoder opened on this machine".to_owned());
        return ExportEncodingPlan {
            profile,
            h264_encoder: None,
            hardware: false,
            software: false,
            fallback,
            notes,
        };
    };

    ExportEncodingPlan {
        profile,
        h264_encoder: Some(chosen.name.clone()),
        hardware: chosen.hardware,
        software: !chosen.hardware,
        fallback,
        notes,
    }
}

#[cfg(test)]
mod estimate_tests {
    use super::*;
    use crate::ExportProfile;

    /// MEASURED on `17.orproj` (1920x1080, 30 fps) at 120 frames, in the same
    /// run that produced this table: the two profiles that write whole frames
    /// must be bounded ABOVE what this tree actually produced, or the dialog
    /// would undersell a lossless export by an order of magnitude.
    const MEASURED_FFV1_120: u64 = 8_058_353;
    const MEASURED_PNG_120: u64 = 23_860_620;
    /// The rate-controlled measurement, which is a number the encoder was NOT
    /// asked for: it was told 9.33 Mbps and delivered 1.82.
    const MEASURED_MP4_120: u64 = 912_334;

    fn bound(profile: ExportProfile, frames: u64) -> u64 {
        export_size_bound(profile, 1920, 1080, ExportQuality::Quality, frames, 30, 1)
            .expect("a duration is known")
    }

    /// A lossless export and a sequence must be bounded above what the tree
    /// itself writes — the first draft of this slice used the RAW frame size,
    /// which overshot the measurement by thirty times, and the second used a
    /// per-pixel constant that undershot PNG.
    #[test]
    fn the_frame_writing_profiles_are_bounded_above_their_own_measurement() {
        let ffv1 = bound(ExportProfile::MatroskaFfv1PcmS16le, 120);
        let png = bound(ExportProfile::PngSequence, 120);
        assert!(
            ffv1 > MEASURED_FFV1_120,
            "an FFV1 bound must not undersell the tree's own export: {ffv1} against {MEASURED_FFV1_120}"
        );
        assert!(
            png > MEASURED_PNG_120,
            "a PNG bound must not undersell the tree's own export: {png} against {MEASURED_PNG_120}"
        );
        // And they must not be absurd either: a bound twenty times the
        // measurement is not a bound, it is a shrug.
        assert!(
            ffv1 < MEASURED_FFV1_120 * 20,
            "an FFV1 bound of {ffv1} against a measured {MEASURED_FFV1_120} is not a bound"
        );
        assert!(
            png < MEASURED_PNG_120 * 20,
            "a PNG bound of {png} against a measured {MEASURED_PNG_120} is not a bound"
        );
    }

    /// A rate-controlled profile is bounded by the TARGET the encoder is given,
    /// which is deliberately above what it delivers: the encoder converges down
    /// on a simple picture and cannot be predicted from the target alone.
    #[test]
    fn a_rate_controlled_bound_is_the_target_the_encoder_is_given() {
        let mp4 = bound(ExportProfile::Mp4H264Aac, 120);
        assert!(
            mp4 > MEASURED_MP4_120,
            "the bound must sit above a delivered file, not below it: {mp4} against {MEASURED_MP4_120}"
        );
        // 120 frames at 30 fps is 4 s; the target is 9.33 Mbps plus 192 kbps.
        let expected = (9_331_200 + 192_000) * 4 / 8;
        assert_eq!(mp4, expected, "the bound is the bitrate over the duration");
    }

    /// A stem is its duration at the PCM rate, and nothing about the picture
    /// changes it.
    #[test]
    fn a_stem_estimates_from_the_pcm_rate_alone() {
        // MEASURED: 115 200 078 bytes for the 600 s project.
        let ten_minutes = bound(ExportProfile::WavPcmS16le, 18_000);
        assert_eq!(
            ten_minutes, 115_200_000,
            "ten minutes of 48 kHz stereo 16-bit PCM"
        );
        let at_4k = export_size_bound(
            ExportProfile::WavPcmS16le,
            3840,
            2160,
            ExportQuality::Speed,
            18_000,
            30,
            1,
        )
        .unwrap();
        assert_eq!(ten_minutes, at_4k, "a stem renders no picture to enlarge");
    }

    /// A sequence is one file per frame, so its bound moves with the frame
    /// count and not with the frame rate.
    #[test]
    fn a_sequence_estimates_per_frame_not_per_second() {
        let at_30 = export_size_bound(
            ExportProfile::PngSequence,
            640,
            360,
            ExportQuality::Quality,
            300,
            30,
            1,
        )
        .unwrap();
        let at_60 = export_size_bound(
            ExportProfile::PngSequence,
            640,
            360,
            ExportQuality::Quality,
            300,
            60,
            1,
        )
        .unwrap();
        assert_eq!(at_30, at_60, "the same frames are the same files");
    }

    /// A shape that cannot support a bound answers nothing rather than zero.
    #[test]
    fn an_unknown_duration_estimates_nothing() {
        for (frames, num, den) in [(0_u64, 30_u64, 1_u64), (30, 0, 1), (30, 30, 0)] {
            assert_eq!(
                export_size_bound(
                    ExportProfile::Mp4H264Aac,
                    1920,
                    1080,
                    ExportQuality::Quality,
                    frames,
                    num,
                    den
                ),
                None,
                "a bound needs a duration, and 'about 0 bytes' is not one"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        EncoderCandidate, PerformanceProfile, apply_canvas_floor, plan_h264_encoding,
        plan_h264_encoding_for,
    };

    fn candidate(name: &str, opens: bool, hardware: bool) -> EncoderCandidate {
        EncoderCandidate {
            name: name.to_owned(),
            present: true,
            opens,
            hardware,
            note: (!opens).then(|| format!("{name} did not open")),
            opens_10bit: opens,
            max_dimension: 0,
        }
    }

    fn machine() -> Vec<EncoderCandidate> {
        vec![
            candidate("h264_nvenc", true, true),
            candidate("h264_mf", true, true),
            candidate("libx264", true, false),
        ]
    }

    #[test]
    fn the_one_profile_round_trips_and_old_names_still_parse() {
        for profile in PerformanceProfile::ALL {
            assert_eq!(
                PerformanceProfile::parse(profile.wire_name()),
                Some(profile)
            );
        }
        for retired in [
            "recommended",
            "maximum_performance",
            "balanced",
            "compatibility",
        ] {
            assert_eq!(
                PerformanceProfile::parse(retired),
                Some(PerformanceProfile::Automatic),
                "{retired} is a settings file from an older build"
            );
        }
        assert_eq!(PerformanceProfile::parse(" turbo "), None);
    }

    #[test]
    fn quality_is_never_inferred_from_the_machine() {
        use crate::ExportQuality;
        assert_eq!(
            PerformanceProfile::Automatic.default_quality(),
            ExportQuality::Quality
        );
    }

    #[test]
    fn automatic_prefers_the_platform_encoder_over_a_vendor_one() {
        let plan = plan_h264_encoding(PerformanceProfile::Automatic, None, &machine());
        assert_eq!(plan.h264_encoder.as_deref(), Some("h264_mf"));
        assert!(plan.hardware);
        assert_eq!(plan.fallback, None);
    }

    #[test]
    fn a_10bit_h264_export_skips_an_8bit_only_hardware_lane() {
        let mut nvenc = candidate("h264_qsv", true, true);
        nvenc.opens_10bit = false;
        let mut software = candidate("libx264", true, false);
        software.opens_10bit = true;
        let candidates = vec![nvenc, software];
        // 8-bit: the hardware lane opens.
        let plan = plan_h264_encoding_for(
            PerformanceProfile::Automatic,
            None,
            &candidates,
            8,
            1920,
            1080,
        );
        assert_eq!(plan.h264_encoder.as_deref(), Some("h264_qsv"));
        // 10-bit: qsv opened only 8-bit, so the 10-bit-capable lane is chosen.
        let plan = plan_h264_encoding_for(
            PerformanceProfile::Automatic,
            None,
            &candidates,
            10,
            1920,
            1080,
        );
        assert_eq!(plan.h264_encoder.as_deref(), Some("libx264"));
        assert!(plan.software);
    }

    #[test]
    fn a_lane_with_a_smaller_dimension_ceiling_is_skipped_for_a_large_canvas() {
        let mut mf = candidate("h264_mf", true, true);
        mf.max_dimension = 4096;
        let mut nvenc = candidate("h264_nvenc", true, true);
        nvenc.max_dimension = 8192;
        let candidates = vec![mf, nvenc];
        let plan = plan_h264_encoding_for(
            PerformanceProfile::Automatic,
            None,
            &candidates,
            8,
            7680,
            4320,
        );
        assert_eq!(plan.h264_encoder.as_deref(), Some("h264_nvenc"));
        let plan = plan_h264_encoding_for(
            PerformanceProfile::Automatic,
            None,
            &candidates,
            8,
            1920,
            1080,
        );
        assert_eq!(plan.h264_encoder.as_deref(), Some("h264_mf"));
    }

    #[test]
    fn automatic_takes_the_first_open_encoder_when_no_platform_one_opened() {
        let candidates = vec![
            candidate("h264_nvenc", true, true),
            candidate("libx264", true, false),
        ];
        let plan = plan_h264_encoding(PerformanceProfile::Automatic, None, &candidates);
        assert_eq!(plan.h264_encoder.as_deref(), Some("h264_nvenc"));
        assert!(plan.hardware);
    }

    #[test]
    fn automatic_falls_back_to_software_when_no_hardware_opened() {
        let candidates = vec![
            candidate("h264_nvenc", false, true),
            candidate("libx264", true, false),
        ];
        let plan = plan_h264_encoding(PerformanceProfile::Automatic, None, &candidates);
        assert_eq!(plan.h264_encoder.as_deref(), Some("libx264"));
        assert!(plan.software);
    }

    #[test]
    fn an_explicit_encoder_wins_over_the_automatic_choice() {
        let plan = plan_h264_encoding(
            PerformanceProfile::Automatic,
            Some("h264_nvenc"),
            &machine(),
        );
        assert_eq!(plan.h264_encoder.as_deref(), Some("h264_nvenc"));
        assert!(plan.hardware);
    }

    #[test]
    fn an_unavailable_request_falls_back_with_a_reason() {
        let plan = plan_h264_encoding(
            PerformanceProfile::Automatic,
            Some("h264_videotoolbox"),
            &machine(),
        );
        assert_eq!(plan.h264_encoder.as_deref(), Some("h264_mf"));
        assert!(
            plan.fallback
                .as_deref()
                .is_some_and(|reason| reason.contains("h264_videotoolbox"))
        );
    }

    #[test]
    fn an_encoder_that_does_not_open_is_skipped_and_explained() {
        let candidates = vec![
            EncoderCandidate {
                name: "h264_nvenc".to_owned(),
                present: true,
                opens: false,
                hardware: true,
                note: Some("no CUDA device".to_owned()),
                opens_10bit: false,
                max_dimension: 0,
            },
            candidate("libx264", true, false),
        ];
        let plan = plan_h264_encoding(PerformanceProfile::Automatic, None, &candidates);
        assert_eq!(plan.h264_encoder.as_deref(), Some("libx264"));
        assert!(
            plan.notes
                .iter()
                .any(|note| note.contains("h264_nvenc") && note.contains("no CUDA device"))
        );
    }

    #[test]
    fn no_usable_encoder_is_a_plan_not_a_panic() {
        let candidates = vec![candidate("h264_mf", false, true)];
        let plan = plan_h264_encoding(PerformanceProfile::Automatic, None, &candidates);
        assert_eq!(plan.h264_encoder, None);
        assert!(!plan.hardware && !plan.software);
        assert!(!plan.notes.is_empty());
    }

    #[test]
    fn the_summary_names_the_path() {
        let plan = plan_h264_encoding(PerformanceProfile::Automatic, None, &machine());
        assert_eq!(plan.summary(), "h264_mf (hardware)");
        let software = plan_h264_encoding(
            PerformanceProfile::Automatic,
            None,
            &[candidate("libx264", true, false)],
        );
        assert_eq!(software.summary(), "libx264 (software)");
    }

    #[test]
    fn a_canvas_below_the_media_foundation_floor_takes_it_out_of_the_plan() {
        // Measured on the Windows host: h264_mf opens a 48x48 surface and
        // refuses a 32x32 one at export size, although the 64x64 probe passes.
        let mut candidates = vec![
            candidate("h264_mf", true, true),
            candidate("libx264", true, false),
        ];
        apply_canvas_floor(&mut candidates, 32, 32);
        assert!(!candidates[0].opens, "h264_mf cannot encode 32x32");
        assert!(
            candidates[0]
                .note
                .as_deref()
                .is_some_and(|note| note.contains("at least 48x48")),
            "the reason names the floor: {:?}",
            candidates[0].note
        );
        assert!(candidates[1].opens, "libx264 has no floor");
        let plan = plan_h264_encoding(PerformanceProfile::Automatic, None, &candidates);
        assert_eq!(plan.h264_encoder.as_deref(), Some("libx264"));
    }

    #[test]
    fn a_canvas_at_the_floor_keeps_media_foundation() {
        let mut candidates = vec![candidate("h264_mf", true, true)];
        apply_canvas_floor(&mut candidates, 48, 48);
        assert!(candidates[0].opens);
        assert_eq!(candidates[0].note, None);
    }

    #[test]
    fn a_tiny_canvas_with_no_other_encoder_plans_nothing_and_says_why() {
        let mut candidates = vec![candidate("h264_mf", true, true)];
        apply_canvas_floor(&mut candidates, 32, 32);
        let plan = plan_h264_encoding(PerformanceProfile::Automatic, None, &candidates);
        assert_eq!(plan.h264_encoder, None);
        assert!(
            plan.notes
                .iter()
                .any(|note| note.contains("at least 48x48")),
            "the plan explains the floor instead of claiming no encoder exists: {:?}",
            plan.notes
        );
    }
}
