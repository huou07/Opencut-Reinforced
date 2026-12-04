use crate::{MAX_TIMELINE_CAPTION_BYTES, RationalTime};
use std::{error::Error, fmt};
use subtitler::{Format, SubtitleFormat};

pub const MAX_CAPTION_FILE_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_IMPORTED_CAPTIONS: usize = 10_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaptionFileFormat {
    Srt,
    WebVtt,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImportedCaption {
    pub start: RationalTime,
    pub duration: RationalTime,
    pub text: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CaptionImportPlan {
    pub format: CaptionFileFormat,
    pub captions: Vec<ImportedCaption>,
    pub cues_with_formatting_loss: usize,
    pub empty_cues_skipped: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaptionImportError {
    FileTooLarge,
    UnsupportedFormat,
    InvalidFile,
    TooManyCues,
    NoUsableCues,
    CueTooLarge,
    InvalidCueTiming,
    TimeOverflow,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaptionExportError {
    TooManyCaptions,
    InvalidCueTiming,
    CueTooLarge,
    TimeNotMillisecondExact,
    TimeOverflow,
    OutputTooLarge,
}

impl CaptionExportError {
    pub const fn code(self) -> &'static str {
        match self {
            Self::TooManyCaptions => "CAPTION_LIMIT_EXCEEDED",
            Self::InvalidCueTiming => "CAPTION_TIMING_INVALID",
            Self::CueTooLarge => "CAPTION_TEXT_TOO_LARGE",
            Self::TimeNotMillisecondExact => "CAPTION_TIME_NOT_MILLISECOND_EXACT",
            Self::TimeOverflow => "CAPTION_TIME_OVERFLOW",
            Self::OutputTooLarge => "CAPTION_EXPORT_TOO_LARGE",
        }
    }
}

impl fmt::Display for CaptionExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooManyCaptions => "The project exceeds the 10,000 caption export limit.",
            Self::InvalidCueTiming => "A project caption has an invalid time range.",
            Self::CueTooLarge => "A project caption exceeds the subtitle text limit.",
            Self::TimeNotMillisecondExact => {
                "A caption time cannot be represented exactly in subtitle milliseconds."
            }
            Self::TimeOverflow => "A project caption is outside the subtitle time range.",
            Self::OutputTooLarge => "The subtitle export exceeds the 16 MiB output limit.",
        })
    }
}

impl Error for CaptionExportError {}

pub const MAX_CAPTION_EXPORT_BYTES: usize = 16 * 1024 * 1024;

impl CaptionImportError {
    pub const fn code(self) -> &'static str {
        match self {
            Self::FileTooLarge => "CAPTION_FILE_TOO_LARGE",
            Self::UnsupportedFormat => "CAPTION_FORMAT_UNSUPPORTED",
            Self::InvalidFile => "CAPTION_FILE_INVALID",
            Self::TooManyCues => "CAPTION_LIMIT_EXCEEDED",
            Self::NoUsableCues => "CAPTION_FILE_EMPTY",
            Self::CueTooLarge => "CAPTION_TEXT_TOO_LARGE",
            Self::InvalidCueTiming => "CAPTION_TIMING_INVALID",
            Self::TimeOverflow => "CAPTION_TIME_OVERFLOW",
        }
    }
}

impl fmt::Display for CaptionImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::FileTooLarge => "The subtitle file exceeds the 8 MiB import limit.",
            Self::UnsupportedFormat => "Only SubRip (.srt) and WebVTT (.vtt) are supported.",
            Self::InvalidFile => "The subtitle file could not be parsed.",
            Self::TooManyCues => "The subtitle file exceeds the 10,000 cue import limit.",
            Self::NoUsableCues => "The subtitle file contains no usable caption cues.",
            Self::CueTooLarge => "A caption exceeds the project text limit.",
            Self::InvalidCueTiming => "A caption has an invalid or zero-length time range.",
            Self::TimeOverflow => "A caption time is outside the supported project range.",
        })
    }
}

impl Error for CaptionImportError {}

/// How much of a file the format sniff reads before giving up.
///
/// Every signature this looks for appears in the file header, so a bounded
/// prefix is enough and keeps the rejection path from scanning megabytes.
const FOREIGN_FORMAT_SNIFF_BYTES: usize = 256 * 1024;

/// How many leading lines the line-oriented signatures are matched against.
const FOREIGN_FORMAT_SNIFF_LINES: usize = 400;

/// Maps a `subtitler` parse error onto the code the user sees.
///
/// The dependency is compiled with only the SubRip and WebVTT features, so every
/// other family it can name — ASS/SSA, TTML/iTT/DFXP, SBV, LRC, SAMI, MPL2,
/// MicroDVD, SubViewer, SCC, EBU STL — reaches this path as
/// `ParseError::UnknownFormat`, indistinguishable from a file that is not a
/// subtitle at all. R7 of `docs/specs/features/text-captions/spec.md` requires
/// `CAPTION_FORMAT_UNSUPPORTED` for a recognised-but-unsupported format, so an
/// unknown-format failure is sniffed once for those signatures while every other
/// parse failure (a real SubRip file with broken timings, for example) keeps the
/// generic `CAPTION_FILE_INVALID`.
fn import_error_for(bytes: &[u8], error: &subtitler::error::ParseError) -> CaptionImportError {
    match error {
        subtitler::error::ParseError::UnknownFormat
            if looks_like_foreign_subtitle_format(bytes) =>
        {
            CaptionImportError::UnsupportedFormat
        }
        _ => CaptionImportError::InvalidFile,
    }
}

/// Reports whether a file carries the signature of a subtitle family this build
/// does not import.
///
/// The signatures are the ones the pinned `subtitler` crate itself uses, so a
/// file this recognises would have parsed had its feature been enabled.
fn looks_like_foreign_subtitle_format(bytes: &[u8]) -> bool {
    // EBU STL is binary: a 1024-byte GSI block followed by 128-byte TTIs.
    if bytes.len() >= 1024 && (bytes.len() - 1024).is_multiple_of(128) {
        let tti_count = usize::from(u16::from_be_bytes([bytes[1], bytes[2]]));
        if bytes[0] < 32 && tti_count > 0 && tti_count == (bytes.len() - 1024) / 128 {
            return true;
        }
    }
    let Some(text) = subtitler::encoding::try_decode_for_detection(
        &bytes[..bytes.len().min(FOREIGN_FORMAT_SNIFF_BYTES)],
    ) else {
        return false;
    };
    let head = text.trim_start_matches('\u{feff}');
    if head.starts_with("Scenarist_SCC") {
        return true;
    }
    // ASS and SSA share the `[Script Info]` header and differ only in the styles
    // section name, which both spellings of the marker cover.
    if head.contains("[Script Info]")
        && (head.contains("[Events]") || head.contains("V4+ Styles") || head.contains("V4 Styles"))
    {
        return true;
    }
    // TTML, iTT and DFXP are all XML with a TTML namespace.
    if head.contains("<tt")
        && (head.contains("http://www.w3.org/ns/ttml")
            || head.contains("ttml/profile/imsc1")
            || head.contains("http://www.w3.org/2006/04/ttaf1")
            || head.contains("http://www.w3.org/2006/10/ttaf1"))
    {
        return true;
    }
    if head.contains("<SAMI>") || head.contains("<Sync") {
        return true;
    }
    text.lines()
        .take(FOREIGN_FORMAT_SNIFF_LINES)
        .map(str::trim)
        .any(|line| {
            looks_like_sbv_line(line)
                || looks_like_mpl2_line(line)
                || looks_like_lrc_line(line)
                || looks_like_microdvd_line(line)
                || looks_like_subviewer_line(line)
        })
}

/// SBV: `h:mm:ss.mmm,h:mm:ss.mmm,text`.
fn looks_like_sbv_line(line: &str) -> bool {
    let mut parts = line.splitn(3, ',');
    let (Some(start), Some(end), Some(text)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !text.trim().is_empty()
        && start.starts_with(|c: char| c.is_ascii_digit())
        && start.contains(':')
        && start.contains('.')
        && end.contains(':')
        && end.contains('.')
}

/// MPL2: `[startFrame][endFrame]text`.
fn looks_like_mpl2_line(line: &str) -> bool {
    let Some(rest) = line.strip_prefix('[') else {
        return false;
    };
    let Some((start, rest)) = rest.split_once("][") else {
        return false;
    };
    let Some((end, text)) = rest.split_once(']') else {
        return false;
    };
    !text.trim().is_empty()
        && !start.is_empty()
        && !end.is_empty()
        && start.bytes().all(|b| b.is_ascii_digit())
        && end.bytes().all(|b| b.is_ascii_digit())
}

/// LRC: a `[mm:ss.xx]` timestamp line.
fn looks_like_lrc_line(line: &str) -> bool {
    let Some(rest) = line.strip_prefix('[') else {
        return false;
    };
    let Some((stamp, _)) = rest.split_once(']') else {
        return false;
    };
    let Some((minutes, rest)) = stamp.split_once(':') else {
        return false;
    };
    let Some((seconds, fraction)) = rest.split_once('.') else {
        return false;
    };
    !minutes.is_empty()
        && !seconds.is_empty()
        && !fraction.is_empty()
        && minutes.bytes().all(|b| b.is_ascii_digit())
        && seconds.bytes().all(|b| b.is_ascii_digit())
        && fraction.bytes().all(|b| b.is_ascii_digit())
}

/// MicroDVD: `{startFrame}{endFrame}text`.
fn looks_like_microdvd_line(line: &str) -> bool {
    let Some(rest) = line.strip_prefix('{') else {
        return false;
    };
    let Some((start, rest)) = rest.split_once("}{") else {
        return false;
    };
    let Some((end, text)) = rest.split_once('}') else {
        return false;
    };
    !text.trim().is_empty()
        && !start.is_empty()
        && !end.is_empty()
        && start.bytes().all(|b| b.is_ascii_digit())
        && end.bytes().all(|b| b.is_ascii_digit())
}

/// SubViewer: a bare `h:mm:ss.cc,h:mm:ss.cc` timing line.
fn looks_like_subviewer_line(line: &str) -> bool {
    let Some((start, end)) = line.split_once(',') else {
        return false;
    };
    if start.contains(',') || end.contains(',') || !end.starts_with(|c: char| c.is_ascii_digit()) {
        return false;
    }
    looks_like_subviewer_time(start) && looks_like_subviewer_time(end)
}

/// `h:mm:ss.cc` with one or two hour digits, exactly as SubViewer writes it.
fn looks_like_subviewer_time(stamp: &str) -> bool {
    let mut parts = stamp.split(':');
    let (Some(hours), Some(minutes), Some(seconds)) = (parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    if parts.next().is_some() {
        return false;
    }
    let Some((seconds, fraction)) = seconds.split_once('.') else {
        return false;
    };
    let digits = |value: &str, max: usize| {
        !value.is_empty() && value.len() <= max && value.bytes().all(|b| b.is_ascii_digit())
    };
    digits(hours, 2)
        && minutes.len() == 2
        && minutes.bytes().all(|b| b.is_ascii_digit())
        && seconds.len() == 2
        && seconds.bytes().all(|b| b.is_ascii_digit())
        && fraction.len() == 2
        && fraction.bytes().all(|b| b.is_ascii_digit())
}

/// Parses common subtitle files into bounded, exact-time caption values.
///
/// Formatting and cue placement are retained only as a warning count because
/// the canonical caption model currently stores plain text and basic styling.
pub fn parse_caption_file(bytes: &[u8]) -> Result<CaptionImportPlan, CaptionImportError> {
    if bytes.len() > MAX_CAPTION_FILE_BYTES {
        return Err(CaptionImportError::FileTooLarge);
    }
    let file = subtitler::parse_bytes(bytes).map_err(|error| import_error_for(bytes, &error))?;
    let format = match file.format() {
        Format::Srt => CaptionFileFormat::Srt,
        Format::Vtt => CaptionFileFormat::WebVtt,
    };
    let subtitles = file.subtitles();
    if subtitles.len() > MAX_IMPORTED_CAPTIONS {
        return Err(CaptionImportError::TooManyCues);
    }

    let mut captions = Vec::with_capacity(subtitles.len());
    let mut cues_with_formatting_loss = 0;
    let mut empty_cues_skipped = 0;
    for subtitle in subtitles {
        let text = subtitle.plaintext();
        if text.trim().is_empty() {
            empty_cues_skipped += 1;
            continue;
        }
        if text.len() > MAX_TIMELINE_CAPTION_BYTES {
            return Err(CaptionImportError::CueTooLarge);
        }
        if subtitle.start >= subtitle.end {
            return Err(CaptionImportError::InvalidCueTiming);
        }
        let start_ms =
            i64::try_from(subtitle.start).map_err(|_| CaptionImportError::TimeOverflow)?;
        let duration_ms = i64::try_from(subtitle.end - subtitle.start)
            .map_err(|_| CaptionImportError::TimeOverflow)?;
        let start =
            RationalTime::new(start_ms, 1000).map_err(|_| CaptionImportError::TimeOverflow)?;
        let duration =
            RationalTime::new(duration_ms, 1000).map_err(|_| CaptionImportError::TimeOverflow)?;
        if subtitle.text != text
            || !subtitle.text_parts.is_empty()
            || subtitle
                .settings
                .as_ref()
                .is_some_and(|settings| !settings.is_empty())
            || subtitle.style.is_some()
            || subtitle.style_props.is_some()
            || subtitle.position.is_some()
        {
            cues_with_formatting_loss += 1;
        }
        captions.push(ImportedCaption {
            start,
            duration,
            text,
        });
    }
    if captions.is_empty() {
        return Err(CaptionImportError::NoUsableCues);
    }

    Ok(CaptionImportPlan {
        format,
        captions,
        cues_with_formatting_loss,
        empty_cues_skipped,
    })
}

/// Encodes project captions without rounding exact project times.
pub fn encode_caption_file(
    format: CaptionFileFormat,
    captions: &[ImportedCaption],
) -> Result<Vec<u8>, CaptionExportError> {
    if captions.len() > MAX_IMPORTED_CAPTIONS {
        return Err(CaptionExportError::TooManyCaptions);
    }
    let mut subtitles = Vec::with_capacity(captions.len());
    for caption in captions {
        if caption.start.is_negative() || !caption.duration.is_positive() {
            return Err(CaptionExportError::InvalidCueTiming);
        }
        if caption.text.trim().is_empty() {
            return Err(CaptionExportError::InvalidCueTiming);
        }
        if caption.text.len() > MAX_TIMELINE_CAPTION_BYTES {
            return Err(CaptionExportError::CueTooLarge);
        }
        let end = caption
            .start
            .checked_add(caption.duration)
            .map_err(|_| CaptionExportError::TimeOverflow)?;
        let start_ms = exact_milliseconds(caption.start)?;
        let end_ms = exact_milliseconds(end)?;
        if end_ms <= start_ms {
            return Err(CaptionExportError::InvalidCueTiming);
        }
        subtitles.push(subtitler::Subtitle::new(start_ms, end_ms, &caption.text));
    }
    let text = match format {
        CaptionFileFormat::Srt => subtitler::srt::to_string(&subtitles),
        CaptionFileFormat::WebVtt => subtitler::vtt::to_string(&subtitles, None),
    };
    if text.len() > MAX_CAPTION_EXPORT_BYTES {
        return Err(CaptionExportError::OutputTooLarge);
    }
    Ok(text.into_bytes())
}

fn exact_milliseconds(time: RationalTime) -> Result<u64, CaptionExportError> {
    if time.is_negative() {
        return Err(CaptionExportError::InvalidCueTiming);
    }
    let scaled = i128::from(time.numerator()) * 1000;
    if scaled % i128::from(time.denominator()) != 0 {
        return Err(CaptionExportError::TimeNotMillisecondExact);
    }
    u64::try_from(scaled / i128::from(time.denominator()))
        .map_err(|_| CaptionExportError::TimeOverflow)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_srt_as_exact_rational_times_and_reports_inline_style_loss() {
        let input = b"1\n00:00:00,125 --> 00:00:02,375\n<i>Hello</i>\n";
        let plan = parse_caption_file(input).unwrap();
        assert_eq!(plan.format, CaptionFileFormat::Srt);
        assert_eq!(plan.cues_with_formatting_loss, 1);
        assert_eq!(plan.captions.len(), 1);
        assert_eq!(plan.captions[0].start, RationalTime::new(1, 8).unwrap());
        assert_eq!(plan.captions[0].duration, RationalTime::new(9, 4).unwrap());
        assert_eq!(plan.captions[0].text, "Hello");
    }

    #[test]
    fn imports_webvtt_and_reports_placement_settings_loss() {
        let input = b"WEBVTT\n\n00:00:01.250 --> 00:00:02.500 line:90%\nHello\n";
        let plan = parse_caption_file(input).unwrap();
        assert_eq!(plan.format, CaptionFileFormat::WebVtt);
        assert_eq!(plan.cues_with_formatting_loss, 1);
        assert_eq!(plan.captions[0].start, RationalTime::new(5, 4).unwrap());
        assert_eq!(plan.captions[0].duration, RationalTime::new(5, 4).unwrap());
    }

    #[test]
    fn rejects_invalid_timing_and_bounds_file_text_and_cue_count() {
        let zero = b"1\n00:00:01,000 --> 00:00:01,000\nHello\n";
        assert_eq!(
            parse_caption_file(zero),
            Err(CaptionImportError::InvalidCueTiming)
        );
        assert_eq!(
            parse_caption_file(&vec![0; MAX_CAPTION_FILE_BYTES + 1]),
            Err(CaptionImportError::FileTooLarge)
        );
        let too_many = (0..=MAX_IMPORTED_CAPTIONS)
            .map(|index| format!("{index}\n00:00:00,000 --> 00:00:01,000\nX\n\n"))
            .collect::<String>();
        assert_eq!(
            parse_caption_file(too_many.as_bytes()),
            Err(CaptionImportError::TooManyCues)
        );
    }

    #[test]
    fn reports_a_recognised_but_unsupported_subtitle_format() {
        // R7: a subtitle family this build does not import must say so instead of
        // collapsing into the generic "could not be parsed" failure.
        let ass = b"[Script Info]\nScriptType: v4.00+\n\n[V4+ Styles]\nFormat: Name\nStyle: Default\n\n[Events]\nFormat: Layer, Start, End, Style, Text\nDialogue: 0,0:00:01.00,0:00:02.00,Default,Hello there\n";
        assert_eq!(
            parse_caption_file(ass),
            Err(CaptionImportError::UnsupportedFormat)
        );
        let ttml = br#"<?xml version="1.0" encoding="utf-8"?><tt xmlns="http://www.w3.org/ns/ttml"><body><div><p begin="0:00:01.000" end="0:00:02.000">Hello</p></div></body></tt>"#;
        assert_eq!(
            parse_caption_file(ttml),
            Err(CaptionImportError::UnsupportedFormat)
        );
        let sbv = b"0:00:01.000,0:00:02.000,Hello there\n";
        assert_eq!(
            parse_caption_file(sbv),
            Err(CaptionImportError::UnsupportedFormat)
        );
        let microdvd = b"{25}{50}Hello there\n";
        assert_eq!(
            parse_caption_file(microdvd),
            Err(CaptionImportError::UnsupportedFormat)
        );
        let mpl2 = b"[100][200]Hello there\n";
        assert_eq!(
            parse_caption_file(mpl2),
            Err(CaptionImportError::UnsupportedFormat)
        );
        let lrc = b"[00:01.50]Hello there\n";
        assert_eq!(
            parse_caption_file(lrc),
            Err(CaptionImportError::UnsupportedFormat)
        );
        let sami = b"<SAMI><BODY><SYNC Start=1000><P>Hello\n";
        assert_eq!(
            parse_caption_file(sami),
            Err(CaptionImportError::UnsupportedFormat)
        );
        let scc = b"Scenarist_SCC V1.0\n\n00:00:01:00\t9420 9420\n";
        assert_eq!(
            parse_caption_file(scc),
            Err(CaptionImportError::UnsupportedFormat)
        );
    }

    #[test]
    fn keeps_the_generic_failure_for_text_that_is_not_a_subtitle() {
        assert_eq!(
            parse_caption_file(b"just some notes\nwith no timings at all\n"),
            Err(CaptionImportError::InvalidFile)
        );
        assert_eq!(
            parse_caption_file(b""),
            Err(CaptionImportError::InvalidFile)
        );
        // A SubRip file whose timings are broken is a SubRip failure, not an
        // unsupported-format report.
        assert_eq!(
            parse_caption_file(b"1\nnot a timecode\nHello\n"),
            Err(CaptionImportError::InvalidFile)
        );
    }

    #[test]
    fn foreign_format_signatures_do_not_capture_supported_files() {
        let srt = b"1\n00:00:01,000 --> 00:00:02,000\nHello\n";
        assert!(parse_caption_file(srt).is_ok());
        let vtt = b"WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nHello\n";
        assert!(parse_caption_file(vtt).is_ok());
    }

    #[test]
    fn exports_srt_and_webvtt_without_rounding() {
        let captions = [ImportedCaption {
            start: RationalTime::new(1, 8).unwrap(),
            duration: RationalTime::new(9, 4).unwrap(),
            text: "Hello".to_owned(),
        }];
        let srt = encode_caption_file(CaptionFileFormat::Srt, &captions).unwrap();
        assert_eq!(parse_caption_file(&srt).unwrap().captions, captions,);
        let vtt = encode_caption_file(CaptionFileFormat::WebVtt, &captions).unwrap();
        assert_eq!(parse_caption_file(&vtt).unwrap().captions, captions);
    }

    #[test]
    fn refuses_to_round_project_times_for_subtitle_export() {
        let captions = [ImportedCaption {
            start: RationalTime::new(1, 3).unwrap(),
            duration: RationalTime::new(2, 3).unwrap(),
            text: "Hello".to_owned(),
        }];
        assert_eq!(
            encode_caption_file(CaptionFileFormat::Srt, &captions),
            Err(CaptionExportError::TimeNotMillisecondExact)
        );
    }
}
