//! In-process media probing through the linked FFmpeg runtime.
//!
//! The packaged `ffprobe` helper is the normal import backend because it is
//! bounded by a separate process. When that helper cannot start or exits
//! without reading a file, the application already links the same libavformat
//! for playback and export, so it can inspect the file directly and produce the
//! same bounded JSON the helper would have produced.

use ffmpeg_the_third::{Error, format};
use std::path::Path;

const MAX_STREAMS: usize = 64;
const EINVAL: i32 = 22;

/// Builds the probe JSON for an already opened format context.
pub(crate) fn from_input(input: &mut format::context::Input) -> Result<Vec<u8>, Error> {
    if input.nb_streams() as usize > MAX_STREAMS {
        return Err(Error::Other { errno: EINVAL });
    }
    let streams = input
        .streams()
        .map(|stream| {
            let parameters = stream.parameters();
            let codec_name = parameters.id().name();
            let duration = decimal_time(stream.duration(), stream.time_base());
            let mut value = serde_json::json!({
                "index": stream.index(),
                "codec_name": (codec_name != "none").then_some(codec_name),
                "duration": duration,
                "disposition": {
                    "attached_pic": stream.disposition().contains(
                        format::stream::Disposition::ATTACHED_PIC
                    ),
                },
            });
            let fields = value.as_object_mut().expect("JSON object");
            match parameters.medium() {
                ffmpeg_the_third::media::Type::Video => {
                    fields.insert("codec_type".to_owned(), "video".into());
                    fields.insert("width".to_owned(), parameters.width().into());
                    fields.insert("height".to_owned(), parameters.height().into());
                    // The pixel format is what says whether the picture carries
                    // alpha, so a transparent PNG imported without it would
                    // composite as opaque black.
                    if let Some(pixel_format) = pixel_format_name(parameters) {
                        fields.insert("pix_fmt".to_owned(), pixel_format.into());
                    }
                    let rate = stream.avg_frame_rate();
                    fields.insert(
                        "avg_frame_rate".to_owned(),
                        if rate.numerator() > 0 && rate.denominator() > 0 {
                            format!("{}/{}", rate.numerator(), rate.denominator()).into()
                        } else {
                            "0/0".into()
                        },
                    );
                }
                ffmpeg_the_third::media::Type::Audio => {
                    fields.insert("codec_type".to_owned(), "audio".into());
                    fields.insert("sample_rate".to_owned(), parameters.sample_rate().into());
                    let layout = parameters.ch_layout();
                    fields.insert("channels".to_owned(), layout.channels().into());
                    // `description` answers `<n> channels` for an UNSPECIFIED
                    // layout, which is not a name: `ffprobe` omits the field in
                    // that case, and a caller that keys on `mono`/`stereo` must
                    // not start seeing `1 channels`. Only a named layout travels.
                    let description = layout.description();
                    if !description.is_empty() && !description.ends_with(" channels") {
                        fields.insert("channel_layout".to_owned(), description.into());
                    }
                }
                // The remaining media types keep their own names so a subtitle
                // stream is reported as one rather than as an anonymous "other".
                other => {
                    fields.insert("codec_type".to_owned(), media_type_name(other).into());
                }
            }
            value
        })
        .collect::<Vec<_>>();
    let format_names = input.format().name();
    let duration = input.duration();
    let duration =
        (duration >= 0).then(|| format!("{}.{:06}", duration / 1_000_000, duration % 1_000_000));
    serde_json::to_vec(&serde_json::json!({
        "format": { "format_name": format_names, "duration": duration },
        "streams": streams,
    }))
    .map_err(|_| Error::Other { errno: EINVAL })
}

/// The `codec_type` spelling FFmpeg itself uses for a media type.
fn media_type_name(medium: ffmpeg_the_third::media::Type) -> &'static str {
    use ffmpeg_the_third::media::Type;
    match medium {
        Type::Video => "video",
        Type::Audio => "audio",
        Type::Subtitle => "subtitle",
        Type::Data => "data",
        Type::Attachment => "attachment",
        Type::Unknown => "unknown",
    }
}

/// The demuxer's pixel format for one video stream, if it set one.
///
/// `ffmpeg-the-third` does not expose `AVCodecParameters::format` (its accessor
/// list marks it TODO), and the alternatives are both worse: opening a decoder
/// to ask the same question costs a codec initialisation per stream, and
/// omitting the field would tell a reader the picture is not packed RGB when it
/// is, which is what decides the alpha-capable handoff for a still image.
fn pixel_format_name(parameters: ffmpeg_the_third::codec::ParametersRef<'_>) -> Option<String> {
    // SAFETY: `parameters` is an owned clone of a `Stream`'s parameters whose
    // input context is alive for this call, so `as_ptr` is non-null and points
    // at a valid `AVCodecParameters`; the read is a plain integer copy out of it
    // and the returned name is a `'static` string table entry, not the pointer.
    let raw = unsafe { (*parameters.as_ptr()).format };
    if raw < 0 {
        return None;
    }
    // SAFETY: the value is the codec-parameters field read above; the function
    // only looks it up in FFmpeg's static pixel-format table and copies nothing.
    let name = unsafe {
        ffmpeg_the_third::ffi::av_get_pix_fmt_name(ffmpeg_the_third::ffi::AVPixelFormat(raw))
    };
    if name.is_null() {
        return None;
    }
    // SAFETY: `av_get_pix_fmt_name` returns either null (refused above) or a
    // pointer to a NUL-terminated string in FFmpeg's static table, which stays
    // valid for the life of the process.
    let name = unsafe { std::ffi::CStr::from_ptr(name) };
    Some(name.to_str().ok()?.to_owned())
}

fn decimal_time(value: i64, time_base: ffmpeg_the_third::Rational) -> Option<String> {
    if value < 0 || time_base.numerator() <= 0 || time_base.denominator() <= 0 {
        return None;
    }
    let denominator = i128::from(time_base.denominator());
    let micros = i128::from(value)
        .checked_mul(i128::from(time_base.numerator()))?
        .checked_mul(1_000_000)?
        .checked_add(denominator / 2)?
        .checked_div(denominator)?;
    let micros = u64::try_from(micros).ok()?;
    Some(format!("{}.{:06}", micros / 1_000_000, micros % 1_000_000))
}

/// Probes one local path in-process.
///
/// This is the fallback for a missing or unusable packaged helper, not the
/// primary path: it is bounded by the stream limit and the normal
/// `MAX_MEDIA_STREAMS` validation that runs when the caller parses the output.
pub fn probe_media_path(path: &Path) -> Result<Vec<u8>, Error> {
    ffmpeg_the_third::init()?;
    let mut input = format::input(path)?;
    from_input(&mut input)
}

#[cfg(test)]
mod tests {
    use super::probe_media_path;

    #[test]
    fn in_process_probe_reads_iso_bmff_video_and_audio() {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/tiny_h264_aac.mp4");
        let bytes = probe_media_path(&path).expect("probe the MP4 fixture in-process");
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let format = value["format"]["format_name"].as_str().unwrap();
        assert!(format.contains("mov") || format.contains("mp4"), "{format}");
        let streams = value["streams"].as_array().unwrap();
        assert!(
            streams.iter().any(|stream| {
                stream["codec_type"] == "video" && stream["codec_name"] == "h264"
            })
        );
        assert!(
            streams
                .iter()
                .any(|stream| { stream["codec_type"] == "audio" && stream["codec_name"] == "aac" })
        );
    }
}
