//! GIF-to-video conversion exposed to the desktop bridge and Web actions.

use std::path::{Path, PathBuf};

use or_media::gif::{
    GifConvertOptions, GifOutputFormat, convert_animation, decode, matroska_alpha_supported,
    resolve_output_format, webm_alpha_supported,
};

use super::project::ProjectHostHandle;
use super::views::{GifConversionView, GifInfoView};

fn gif_info_failure(code: &str, message: impl Into<String>) -> GifInfoView {
    GifInfoView {
        succeeded: false,
        error_code: code.to_owned(),
        message: message.into(),
        width: 0,
        height: 0,
        frames: 0,
        duration_ms: 0,
        loop_count: 0,
        loop_infinite: false,
        has_transparency: false,
        webm_alpha_supported: webm_alpha_supported(),
        matroska_alpha_supported: matroska_alpha_supported(),
    }
}

fn gif_conversion_failure(
    code: &str,
    message: impl Into<String>,
    source: &str,
) -> GifConversionView {
    GifConversionView {
        succeeded: false,
        error_code: code.to_owned(),
        message: message.into(),
        source: source.to_owned(),
        destination: String::new(),
        width: 0,
        height: 0,
        fps: 0,
        frames: 0,
        duration_ms: 0,
        plays: 0,
        has_transparency: false,
        transparency_preserved: false,
        transparent_background: false,
        format: String::new(),
    }
}

fn parse_format(raw: &str) -> Result<GifOutputFormat, &'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "auto" => Ok(GifOutputFormat::Auto),
        "mp4" => Ok(GifOutputFormat::Mp4),
        "webm" => Ok(GifOutputFormat::WebM),
        "mkv" | "matroska" => Ok(GifOutputFormat::Matroska),
        _ => Err("gif format must be auto, mp4, webm or matroska"),
    }
}

fn sanitize_stem(source: &Path) -> String {
    let raw = source
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("animation");
    let stem: String = raw
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    if stem.trim_matches('_').is_empty() {
        "animation".to_owned()
    } else {
        stem
    }
}

fn unique_media_destination(media_dir: &Path, stem: &str, extension: &str) -> PathBuf {
    for attempt in 0..10_000u32 {
        let name = if attempt == 0 {
            format!("{stem}-gif.{extension}")
        } else {
            format!("{stem}-gif-{}.{extension}", attempt + 1)
        };
        let candidate = media_dir.join(name);
        if !candidate.exists() {
            return candidate;
        }
    }
    media_dir.join(format!("{stem}-gif-{}.{extension}", std::process::id()))
}

impl ProjectHostHandle {
    /// Reads the timing, size, loop and transparency facts of a GIF.
    pub fn inspect_gif(&self, source: String) -> GifInfoView {
        let bytes = match std::fs::read(&source) {
            Ok(bytes) => bytes,
            Err(error) => {
                return gif_info_failure(
                    "GIF_UNREADABLE",
                    format!("the GIF could not be read: {error}"),
                );
            }
        };
        match decode(&bytes) {
            Ok(animation) => GifInfoView {
                succeeded: true,
                error_code: String::new(),
                message: String::new(),
                width: animation.width,
                height: animation.height,
                frames: animation.frames.len().min(u32::MAX as usize) as u32,
                duration_ms: animation.total_duration_ms(),
                loop_count: animation.loop_count.unwrap_or(0),
                loop_infinite: animation.loop_count == Some(0),
                has_transparency: animation.has_transparency,
                webm_alpha_supported: webm_alpha_supported(),
                matroska_alpha_supported: matroska_alpha_supported(),
            },
            Err(error) => gif_info_failure("GIF_INVALID", error.to_string()),
        }
    }

    /// Converts a GIF into a project-owned video under `<project>/media/`.
    ///
    /// The result is ordinary video that the normal import path can add to the
    /// Media Bin; the original GIF is untouched unless it was a staged web
    /// upload inside this project's own media folder.
    #[allow(clippy::too_many_arguments)]
    pub fn convert_gif(
        &self,
        source: String,
        width: Option<u32>,
        height: Option<u32>,
        fps: Option<u32>,
        loops: u32,
        format: String,
        background_rgb: Vec<u8>,
        quality: Option<String>,
    ) -> GifConversionView {
        let requested_format = match parse_format(&format) {
            Ok(format) => format,
            Err(message) => return gif_conversion_failure("GIF_FORMAT_INVALID", message, &source),
        };
        let bytes = match std::fs::read(&source) {
            Ok(bytes) => bytes,
            Err(error) => {
                return gif_conversion_failure(
                    "GIF_UNREADABLE",
                    format!("the GIF could not be read: {error}"),
                    &source,
                );
            }
        };
        let animation = match decode(&bytes) {
            Ok(animation) => animation,
            Err(error) => {
                return gif_conversion_failure("GIF_INVALID", error.to_string(), &source);
            }
        };
        let concrete = resolve_output_format(&animation, requested_format);
        let extension = match concrete {
            GifOutputFormat::Mp4 => "mp4",
            GifOutputFormat::WebM => "webm",
            GifOutputFormat::Matroska => "mkv",
            GifOutputFormat::Auto => "mp4",
        };
        if concrete == GifOutputFormat::WebM && !webm_alpha_supported() {
            return gif_conversion_failure(
                "GIF_ALPHA_UNSUPPORTED",
                "this build cannot encode transparent WebM; choose MP4 or Matroska",
                &source,
            );
        }
        if concrete == GifOutputFormat::Matroska && !matroska_alpha_supported() {
            return gif_conversion_failure(
                "GIF_ALPHA_UNSUPPORTED",
                "this build cannot encode alpha Matroska; choose MP4",
                &source,
            );
        }
        let project_dir = self
            .project_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let media_dir = project_dir.join("media");
        if let Err(error) = std::fs::create_dir_all(&media_dir) {
            return gif_conversion_failure(
                "GIF_OUTPUT_UNWRITABLE",
                format!("the project media folder cannot be created: {error}"),
                &source,
            );
        }
        let stem = sanitize_stem(Path::new(&source));
        let destination = unique_media_destination(&media_dir, &stem, extension);
        let background = if background_rgb.len() >= 3 {
            [background_rgb[0], background_rgb[1], background_rgb[2]]
        } else {
            [0, 0, 0]
        };
        let quality = match quality
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "speed" | "faster" => or_core::ExportQuality::Speed,
            _ => or_core::ExportQuality::Quality,
        };
        let options = GifConvertOptions {
            width,
            height,
            fps,
            loops,
            format: concrete,
            background_rgb: background,
            quality,
        };
        match convert_animation(&animation, &destination, &options) {
            Ok(conversion) => {
                // A web upload staged inside this project's media folder is
                // temporary input for the conversion, not a second media item.
                let source_path = Path::new(&source);
                let canonical_project = std::fs::canonicalize(&project_dir).ok();
                let canonical_source = std::fs::canonicalize(source_path).ok();
                let source_in_project_media =
                    canonical_project
                        .zip(canonical_source)
                        .is_some_and(|(project, source)| {
                            source.starts_with(project.join("media"))
                                && source
                                    .extension()
                                    .and_then(|value| value.to_str())
                                    .is_some_and(|value| value.eq_ignore_ascii_case("gif"))
                                && source != destination
                        });
                if source_in_project_media {
                    let _ = std::fs::remove_file(source_path);
                }
                GifConversionView {
                    succeeded: true,
                    error_code: String::new(),
                    message: String::new(),
                    source,
                    destination: conversion.destination.to_string_lossy().into_owned(),
                    width: conversion.width,
                    height: conversion.height,
                    fps: conversion.fps,
                    frames: conversion.frames,
                    duration_ms: conversion.duration_ms,
                    plays: conversion.plays,
                    has_transparency: conversion.has_transparency,
                    transparency_preserved: conversion.transparency_preserved,
                    transparent_background: conversion.transparent_background,
                    format: conversion.format.to_owned(),
                }
            }
            Err(error) => gif_conversion_failure("GIF_CONVERT_FAILED", error.to_string(), &source),
        }
    }
}
