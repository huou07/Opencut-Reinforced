//! Materialising a declarative MotionScene into a video file.
//!
//! The CLI renders a still frame only, because the release CLI archives ship `or`
//! without the FFmpeg shared libraries; the application layer links and ships them, so
//! materialisation belongs here. The frame sequence comes from
//! `or_render::for_each_motion_frame`, which yields frames in order over the half-open
//! `[0, duration)` at exact rational times, and the encoder is the editor's own
//! software export writer — Matroska with FFV1 video and PCM S16LE audio — rather than a
//! second encoding path.

use std::path::{Path, PathBuf};

use std::collections::BTreeMap;

use or_motion::{parse_motion_scene, validate_scene};
use or_render::MotionImage;

/// A bounded request to materialise one scene.
const MAX_MOTION_OUTPUT_FRAMES: u64 = 200_000;

/// What a materialisation produced, or why it produced nothing.
#[derive(Debug, Clone, serde::Serialize)]
pub struct MotionMaterializationView {
    pub succeeded: bool,
    pub code: String,
    pub message: String,
    pub output_path: String,
    pub scene_id: String,
    pub scene_name: String,
    pub width: u32,
    pub height: u32,
    pub frame_rate_numerator: u32,
    pub frame_rate_denominator: u32,
    pub frame_count: u64,
    pub duration_numerator: i64,
    pub duration_denominator: i64,
    pub bytes_written: u64,
}

fn failure(code: &str, message: impl Into<String>, output: &Path) -> MotionMaterializationView {
    MotionMaterializationView {
        succeeded: false,
        code: code.to_owned(),
        message: message.into(),
        output_path: output.display().to_string(),
        scene_id: String::new(),
        scene_name: String::new(),
        width: 0,
        height: 0,
        frame_rate_numerator: 0,
        frame_rate_denominator: 0,
        frame_count: 0,
        duration_numerator: 0,
        duration_denominator: 0,
        bytes_written: 0,
    }
}

/// Materialises the scene at `scene_path` into `output_path` as a video.
///
/// `frame_rate` and the canvas size are explicit so a caller cannot inherit an
/// accidental default, and the frame count follows from the scene's duration and the
/// rate rather than from the caller. A scene whose duration is zero, whose rate is
/// invalid, or whose canvas exceeds the rasteriser's bound is refused before any frame
/// is encoded.
#[allow(clippy::too_many_arguments)]
pub fn materialize_motion_scene(
    scene_path: String,
    output_path: String,
    frame_rate_numerator: u32,
    frame_rate_denominator: u32,
    width: u32,
    height: u32,
) -> MotionMaterializationView {
    let output = PathBuf::from(&output_path);
    let source = match std::fs::read_to_string(&scene_path) {
        Ok(source) => source,
        Err(error) => {
            return failure(
                "MOTION_SCENE_UNREADABLE",
                format!("The scene could not be read: {error}"),
                &output,
            );
        }
    };
    let scene = match parse_motion_scene(source.as_bytes()) {
        Ok(scene) => scene,
        Err(error) => return failure(error.code(), error.code().to_owned(), &output),
    };
    let base = output_directory_of(&scene_path);
    let images = match or_render::load_motion_scene_images(&scene, &base) {
        Ok(images) => images,
        Err(error) => return failure(error.code(), error.to_string(), &output),
    };
    materialize_parsed_scene(
        &scene,
        &output,
        frame_rate_numerator,
        frame_rate_denominator,
        width,
        height,
        &images,
    )
}

/// Builds a scene from a code artifact and materialises it in one call.
///
/// This is the path the application surface uses: a user chooses a source file, not a
/// scene, and the CLI offers the same construction as `or motion from-code`. The scene
/// construction is `or_motion::scene_from_source`, so the app and the CLI cannot drift.
#[allow(clippy::too_many_arguments)]
pub fn materialize_motion_scene_from_code(
    source_path: String,
    output_path: String,
    frame_rate_numerator: u32,
    frame_rate_denominator: u32,
    width: u32,
    height: u32,
    title: String,
) -> MotionMaterializationView {
    let output = PathBuf::from(&output_path);
    let source = match std::fs::read(&source_path) {
        Ok(source) => source,
        Err(error) => {
            return failure(
                "MOTION_SOURCE_UNREADABLE",
                format!("The code source could not be read: {error}"),
                &output,
            );
        }
    };
    let options = or_motion::CodeSceneOptions {
        title: if title.trim().is_empty() {
            "Illustration".to_owned()
        } else {
            title
        },
        canvas: or_motion::MotionCanvas { width, height },
        ..or_motion::CodeSceneOptions::default()
    };
    // The language follows the file, as it does in the CLI, so a Python artifact is
    // tokenised as Python rather than as plain text.
    let language = or_motion::CodeLanguage::from_path(&source_path);
    let scene = match or_motion::scene_from_source(&source, language, &options) {
        Ok(scene) => scene,
        // `CodeSceneError` carries its code rather than a Display message.
        Err(error) => return failure(error.code(), error.code().to_owned(), &output),
    };
    materialize_parsed_scene(
        &scene,
        &output,
        frame_rate_numerator,
        frame_rate_denominator,
        width,
        height,
        &BTreeMap::new(),
    )
}

/// The code path, told about each frame and given a way to be stopped.
///
/// The job a composition row starts goes through this one, so a render from a row is the SAME
/// render a person gets by hand — same tokeniser, same canvas, same encoder — with two facts
/// leaving it as it runs. Splitting it would be a second implementation of a materialisation, and
/// the two would disagree the first time either grew a rule.
#[allow(clippy::too_many_arguments)]
pub(crate) fn materialize_motion_scene_from_code_told(
    source_path: &str,
    output_path: &Path,
    frame_rate_numerator: u32,
    frame_rate_denominator: u32,
    width: u32,
    height: u32,
    title: &str,
    progress: &mut dyn FnMut(u64, u64),
    cancelled: Option<&std::sync::atomic::AtomicBool>,
) -> MotionMaterializationView {
    let source = match std::fs::read(source_path) {
        Ok(source) => source,
        Err(error) => {
            return failure(
                "MOTION_SOURCE_UNREADABLE",
                format!("The code source could not be read: {error}"),
                output_path,
            );
        }
    };
    let options = or_motion::CodeSceneOptions {
        title: if title.trim().is_empty() {
            "Illustration".to_owned()
        } else {
            title.to_owned()
        },
        canvas: or_motion::MotionCanvas { width, height },
        ..or_motion::CodeSceneOptions::default()
    };
    let language = or_motion::CodeLanguage::from_path(source_path);
    let scene = match or_motion::scene_from_source(&source, language, &options) {
        Ok(scene) => scene,
        Err(error) => return failure(error.code(), error.code().to_owned(), output_path),
    };
    materialize_parsed_scene_told(
        &scene,
        output_path,
        frame_rate_numerator,
        frame_rate_denominator,
        width,
        height,
        &BTreeMap::new(),
        Some(MaterializationSink {
            progress,
            cancelled,
        }),
    )
}

fn output_directory_of(scene_path: &str) -> PathBuf {
    Path::new(scene_path)
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The shared materialiser: a validated scene, an output path and an explicit shape.
fn materialize_parsed_scene(
    scene: &or_motion::MotionScene,
    output: &Path,
    frame_rate_numerator: u32,
    frame_rate_denominator: u32,
    width: u32,
    height: u32,
    images: &BTreeMap<String, MotionImage>,
) -> MotionMaterializationView {
    materialize_parsed_scene_told(
        scene,
        output,
        frame_rate_numerator,
        frame_rate_denominator,
        width,
        height,
        images,
        None,
    )
}

/// One frame of a materialisation, as somebody outside the encoder needs to hear it.
///
/// Two facts and no more. A progress report needs `index` and the total, which the caller knows
/// before the first frame (`or_render::motion_frame_count`). Asking "should I stop" BETWEEN frames
/// rather than inside one is what makes a cancelled render leave a whole frame's worth of work
/// finished instead of half a buffer.
pub(crate) struct MaterializationSink<'a> {
    pub(crate) progress: &'a mut dyn FnMut(u64, u64),
    pub(crate) cancelled: Option<&'a std::sync::atomic::AtomicBool>,
}

/// The shared materialiser, told about each frame as it is written.
///
/// `sink` is `None` for every existing caller: a render nobody is watching has nothing to report
/// to, and threading an `Option` keeps the old behaviour byte for byte because the writer, the
/// rasteriser and the order are untouched.
#[allow(clippy::too_many_arguments)]
fn materialize_parsed_scene_told(
    scene: &or_motion::MotionScene,
    output: &Path,
    frame_rate_numerator: u32,
    frame_rate_denominator: u32,
    width: u32,
    height: u32,
    images: &BTreeMap<String, MotionImage>,
    mut sink: Option<MaterializationSink<'_>>,
) -> MotionMaterializationView {
    if frame_rate_numerator == 0 || frame_rate_denominator == 0 {
        return failure(
            "MOTION_INVALID_FRAME_RATE",
            "A materialised scene needs a positive frame rate.",
            output,
        );
    }
    let canvas_pixels = width.saturating_mul(height);
    if width == 0 || height == 0 || canvas_pixels > or_render::MAX_MOTION_CANVAS_PIXELS {
        return failure(
            "MOTION_INVALID_CANVAS",
            format!(
                "A materialised scene needs a positive canvas within {} pixels; got {width}x{height}.",
                or_render::MAX_MOTION_CANVAS_PIXELS
            ),
            output,
        );
    }
    let mut validation = validate_scene(scene);
    // A character the bundled faces lack draws nothing, so materialising it would
    // write a picture with a character missing and report success. Refused here,
    // where the author is still looking at the scene, with the code point named.
    for node in &scene.nodes {
        let Some(text) = node.text.as_deref() else {
            continue;
        };
        if text.trim().is_empty() {
            continue;
        }
        let missing = or_render::TextRasterizer::new()
            .uncovered_characters(text, or_core::TextFormatting::default());
        if missing.is_empty() {
            continue;
        }
        validation.ok = false;
        validation.errors.push(or_motion::MotionDiagnostic {
            code: "MOTION_UNRENDERABLE_TEXT".to_owned(),
            path: format!("nodes[{}]", node.node_id),
            message: format!(
                "{} would draw nothing: {} {} not in the bundled faces",
                text,
                missing
                    .iter()
                    .map(|entry| entry.code_point.clone())
                    .collect::<Vec<_>>()
                    .join(", "),
                if missing.len() == 1 { "is" } else { "are" },
            ),
        });
    }
    if !validation.ok {
        let first = validation
            .errors
            .first()
            .map(|diagnostic| diagnostic.code.as_str())
            .unwrap_or("MOTION_INVALID_SCENE");
        return failure(
            first,
            validation
                .errors
                .iter()
                .map(|diagnostic| diagnostic.message.as_str())
                .collect::<Vec<_>>()
                .join("; "),
            output,
        );
    }
    let duration = scene.duration;
    let seconds = duration.numerator() as f64 / duration.denominator() as f64;
    let frame_count = (seconds * f64::from(frame_rate_numerator)
        / f64::from(frame_rate_denominator))
    .ceil() as u64;
    if frame_count == 0 {
        return failure(
            "MOTION_EMPTY_SEQUENCE",
            "A scene with no frames at this rate has nothing to materialise.",
            output,
        );
    }
    if frame_count > MAX_MOTION_OUTPUT_FRAMES {
        return failure(
            "MOTION_SEQUENCE_TOO_LONG",
            format!("A materialisation is bounded at {MAX_MOTION_OUTPUT_FRAMES} frames."),
            output,
        );
    }
    let mut writer = match or_media::FfmpegSoftwareExportWriter::create_with_profile(
        output,
        or_media::SoftwareExportProfile::MatroskaFfv1PcmS16le,
        width,
        height,
        frame_rate_numerator,
        frame_rate_denominator,
    ) {
        Ok(writer) => writer,
        Err(error) => {
            return failure(
                "MOTION_ENCODER_UNAVAILABLE",
                format!("The software encoder is unavailable: {error}"),
                output,
            );
        }
    };
    // `for_each_motion_frame` yields frames in order over the half-open
    // `[0, duration)` at exact rational times, and the visitor writes each one straight
    // to the encoder, so a long scene never has to fit in memory. The visitor's error
    // type describes rasterisation only, so an encoder failure is carried out in a
    // local and reported as itself rather than being disguised as a canvas problem.
    let mut encoder_failure: Option<String> = None;
    let cancelled = sink.as_ref().and_then(|told| told.cancelled);
    let total = frame_count;
    let target_canvas = or_motion::MotionCanvas { width, height };
    let encoded = or_render::for_each_motion_frame_on_canvas_cancellable(
        scene,
        frame_rate_numerator,
        frame_rate_denominator,
        target_canvas,
        images,
        cancelled,
        |index, frame| {
            if encoder_failure.is_some() {
                return Err(or_render::MotionRasterError::InvalidCanvas);
            }
            match writer.write_video_frame(frame.pixels(), frame.width(), frame.height(), index) {
                Ok(()) => {
                    // AFTER the frame is in the encoder, not before: progress that runs ahead of
                    // the work is progress a person cannot trust, and the whole point of a bar is
                    // that it can be believed.
                    if let Some(told) = sink.as_mut() {
                        (told.progress)(index + 1, total);
                    }
                    Ok(())
                }
                Err(error) => {
                    encoder_failure = Some(error.to_string());
                    Err(or_render::MotionRasterError::InvalidCanvas)
                }
            }
        },
    );
    if let Some(message) = encoder_failure {
        return failure("MOTION_ENCODER_FAILED", message, output);
    }
    let encoded = match encoded {
        Ok(encoded) => encoded,
        Err(error) => return failure(error.code(), error.code().to_owned(), output),
    };
    if let Err(error) = writer.finish() {
        return failure(
            "MOTION_ENCODER_FAILED",
            format!("The encoder could not finish the file: {error}"),
            output,
        );
    }
    let bytes_written = std::fs::metadata(output)
        .map(|meta| meta.len())
        .unwrap_or(0);
    MotionMaterializationView {
        succeeded: true,
        code: "OK".to_owned(),
        message: format!("Materialised {encoded} frames."),
        output_path: output.display().to_string(),
        scene_id: scene.scene_id.clone(),
        scene_name: scene.name.clone(),
        width,
        height,
        frame_rate_numerator,
        frame_rate_denominator,
        frame_count: encoded,
        duration_numerator: duration.numerator(),
        duration_denominator: i64::from(duration.denominator()),
        bytes_written,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A valid scene, produced by the real code-to-scene path rather than hand-written
    /// JSON: the test then covers "source to scene to video" instead of a fixture that
    /// can drift from the schema.
    fn scene_source() -> String {
        let scene = or_motion::scene_from_source(
            b"fn main() {\n    let total = 1 + 1;\n}\n",
            or_motion::CodeLanguage::Rust,
            &or_motion::CodeSceneOptions {
                title: "Materialisation test".to_owned(),
                canvas: or_motion::MotionCanvas {
                    width: 64,
                    height: 64,
                },
                font_size: 12.0,
                theme: or_motion::CodeTheme::OR_DARK,
                line_milliseconds: 500,
                hold_milliseconds: 0,
            },
        )
        .expect("the fixture source builds a scene");
        serde_json::to_string(&scene).expect("a scene serialises")
    }

    /// A scene file inside a folder that removes itself, returned with its guard.
    fn scene_file(name: &str, source: &str) -> (or_scratch::Scratch, PathBuf) {
        let guard = or_scratch::Scratch::new(name);
        let path = guard.join(&format!("scene-{name}.json"));
        std::fs::write(&path, source).expect("the fixture writes");
        (guard, path)
    }

    #[test]
    fn refuses_code_it_cannot_read_or_build() {
        let home = or_scratch::Scratch::new("no-source");
        let missing = home.join("absent.rs");
        let output = home.join("absent.mkv");
        let view = materialize_motion_scene_from_code(
            missing.display().to_string(),
            output.display().to_string(),
            10,
            1,
            64,
            64,
            String::new(),
        );
        assert_eq!(view.code, "MOTION_SOURCE_UNREADABLE");
        assert!(!view.succeeded);
        assert!(!output.exists());
    }

    #[test]
    #[ignore = "encodes with the codec-enabled FFmpeg profile; run with the lane's helper"]
    fn materialises_a_scene_built_from_code() {
        let (_guard_sample, source) = scene_file(
            "motion_sample.rs",
            "fn main() {\n    let edit = \"make the timeline feel direct\";\n    println!(\"Hello, {edit}!\");\n}\n",
        );
        let output = _guard_sample.join("from-code.mkv");
        let _ = std::fs::remove_file(&output);
        let view = materialize_motion_scene_from_code(
            source.display().to_string(),
            output.display().to_string(),
            10,
            1,
            640,
            360,
            "From code".to_owned(),
        );
        assert!(view.succeeded, "{}: {}", view.code, view.message);
        assert!(view.frame_count > 0);
        assert_eq!(view.width, 640);
        assert_eq!(view.height, 360);
        assert!(!view.scene_id.is_empty());
        assert!(view.bytes_written > 0);
        let media_source = or_core::MediaSourceRef::from_file_path(&output).unwrap();
        let budget_limits = or_runtime::BudgetLimits::new(8, 8 * 1024 * 1024).unwrap();
        let budgets = or_runtime::RuntimeBudgets::new(budget_limits, budget_limits, budget_limits);
        let decoder = or_media::SoftwareMediaDecoder::new(&media_source, budgets).unwrap();
        let cancellation = or_runtime::CancellationToken::new();
        let first = decoder
            .decode_video_frame_at(or_core::RationalTime::ZERO, &cancellation)
            .unwrap()
            .unwrap();
        let later = decoder
            .decode_video_frame_at(or_core::RationalTime::new(1, 10).unwrap(), &cancellation)
            .unwrap()
            .unwrap();
        assert!(
            first.pixels() != later.pixels(),
            "code-to-video frames should animate"
        );
        let _ = std::fs::remove_file(&output);
    }

    #[test]
    fn refuses_a_frame_rate_it_cannot_materialise() {
        let (_guardrate, scene) = scene_file("rate", &scene_source());
        let output = _guardrate.join("rate.mkv");
        let view = materialize_motion_scene(
            scene.display().to_string(),
            output.display().to_string(),
            30,
            0,
            64,
            64,
        );
        assert!(!view.succeeded);
        assert_eq!(view.code, "MOTION_INVALID_FRAME_RATE");
        assert_eq!(view.frame_count, 0);
        assert!(!output.exists());
    }

    #[test]
    fn refuses_a_scene_it_cannot_read_or_validate() {
        let home = or_scratch::Scratch::new("missing");
        let missing = home.join("absent.json");
        let output = home.join("absent.mkv");
        let view = materialize_motion_scene(
            missing.display().to_string(),
            output.display().to_string(),
            30,
            1,
            64,
            64,
        );
        assert_eq!(view.code, "MOTION_SCENE_UNREADABLE");

        let (_guardinvalid, invalid) = scene_file("invalid", "{\"format\":\"not-a-scene\"}");
        let view = materialize_motion_scene(
            invalid.display().to_string(),
            output.display().to_string(),
            30,
            1,
            64,
            64,
        );
        assert!(!view.succeeded);
        assert_ne!(view.code, "OK");
        assert!(!output.exists());
    }

    /// The materialisation-throughput row docs/reference/quality.md owed: a named canvas, a named
    /// rate and a scene built from real source, measured through the client the product
    /// actually calls.
    #[test]
    #[ignore = "measures throughput; run with the lane's helper and --release"]
    fn measures_materialisation_throughput_at_a_named_canvas() {
        let source = (0..24)
            .map(|index| format!("    let value_{index} = {index} * 2; // line {index}\n"))
            .collect::<String>();
        let scene = or_motion::scene_from_source(
            format!("fn main() {{\n{source}}}\n").as_bytes(),
            or_motion::CodeLanguage::Rust,
            &or_motion::CodeSceneOptions {
                title: "Throughput".to_owned(),
                canvas: or_motion::MotionCanvas {
                    width: 640,
                    height: 360,
                },
                font_size: 18.0,
                theme: or_motion::CodeTheme::OR_DARK,
                line_milliseconds: 300,
                hold_milliseconds: 1000,
            },
        )
        .expect("the throughput source builds a scene");
        let (_guardthroughput, path) =
            scene_file("throughput", &serde_json::to_string(&scene).unwrap());
        let home = or_scratch::Scratch::new("throughput-output");
        let output = home.join("throughput.mkv");
        let _ = std::fs::remove_file(&output);
        let started = std::time::Instant::now();
        let view = materialize_motion_scene(
            path.display().to_string(),
            output.display().to_string(),
            10,
            1,
            640,
            360,
        );
        let elapsed = started.elapsed();
        assert!(view.succeeded, "{}: {}", view.code, view.message);
        println!(
            "OR_MOTION_MATERIALISATION frames={} seconds={:.3} frames_per_second={:.1} bytes={} canvas={}x{} rate={}/{}",
            view.frame_count,
            elapsed.as_secs_f64(),
            view.frame_count as f64 / elapsed.as_secs_f64().max(f64::EPSILON),
            view.bytes_written,
            view.width,
            view.height,
            view.frame_rate_numerator,
            view.frame_rate_denominator,
        );
        let _ = std::fs::remove_file(&output);
    }

    /// The row the mission's opening report is measured against: a real authored
    /// scene, materialised end to end through the client the product calls — the
    /// same worker pool, the same software encoder, the same file.
    ///
    /// It exists because "about eight minutes for a ten-minute video" is a report
    /// about *this* path and cannot be checked against a rasteriser microbenchmark
    /// alone: the pool, the encoder and the writer are part of the wall time. The
    /// row prints the per-frame cost and the projected wall time for a
    /// forty-minute-long explainer, both derived from the frames it actually
    /// wrote rather than from a model.
    #[test]
    #[ignore = "measures throughput; run with the lane's helper and --release"]
    fn measures_authored_scene_materialisation() {
        let path = match std::env::var("OR_MOTION_MATERIALISE_SCENE") {
            Ok(path) => PathBuf::from(path),
            Err(_) => {
                println!("OR_MOTION_MATERIALISE skipped: OR_MOTION_MATERIALISE_SCENE is unset");
                return;
            }
        };
        let rate_numerator: u32 = std::env::var("OR_MOTION_MATERIALISE_RATE")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(30);
        let width: u32 = std::env::var("OR_MOTION_MATERIALISE_WIDTH")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(1920);
        let height: u32 = std::env::var("OR_MOTION_MATERIALISE_HEIGHT")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(1080);
        let home = or_scratch::Scratch::new("authored-output");
        let output = home.join("authored.mkv");
        let _ = std::fs::remove_file(&output);
        let started = std::time::Instant::now();
        let view = materialize_motion_scene(
            path.display().to_string(),
            output.display().to_string(),
            rate_numerator,
            1,
            width,
            height,
        );
        let elapsed = started.elapsed().as_secs_f64();
        assert!(view.succeeded, "{}: {}", view.code, view.message);
        // A ten-minute video at thirty frames per second, as a wall time derived
        // from this run's own per-frame cost.
        let per_frame = elapsed / view.frame_count.max(1) as f64;
        println!(
            "OR_MOTION_MATERIALISE scene={} frames={} seconds={elapsed:.3} ms_per_frame={:.3} \
             fps={:.1} projected_10min_s={:.1} bytes={} canvas={}x{}",
            path.display(),
            view.frame_count,
            per_frame * 1_000.0,
            view.frame_count as f64 / elapsed.max(f64::EPSILON),
            per_frame * 18_000.0,
            view.bytes_written,
            view.width,
            view.height,
        );
        let _ = std::fs::remove_file(&output);
    }

    /// Materialises a real scene at an explicit target canvas and rate and keeps
    /// the file at `OR_MOTION_MATERIALISE_OUTPUT` for an independent probe.
    ///
    /// Used for the generation benchmark: 1080p30, 1080p60 and 720p30 of the
    /// same scene, so the frame count, duration and actual stream properties can
    /// be read from the produced file rather than from the report.
    #[test]
    #[ignore = "benchmark; set OR_MOTION_MATERIALISE_SCENE and OR_MOTION_MATERIALISE_OUTPUT"]
    fn materialises_at_project_generation_settings_for_benchmark() {
        let path = match std::env::var("OR_MOTION_MATERIALISE_SCENE") {
            Ok(path) => PathBuf::from(path),
            Err(_) => {
                println!("OR_MOTION_BENCH skipped: OR_MOTION_MATERIALISE_SCENE is unset");
                return;
            }
        };
        let output = match std::env::var("OR_MOTION_MATERIALISE_OUTPUT") {
            Ok(path) => PathBuf::from(path),
            Err(_) => {
                println!("OR_MOTION_BENCH skipped: OR_MOTION_MATERIALISE_OUTPUT is unset");
                return;
            }
        };
        let rate: u32 = std::env::var("OR_MOTION_MATERIALISE_RATE")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(30);
        let width: u32 = std::env::var("OR_MOTION_MATERIALISE_WIDTH")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(1920);
        let height: u32 = std::env::var("OR_MOTION_MATERIALISE_HEIGHT")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(1080);
        if let Some(parent) = output.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::remove_file(&output);
        let started = std::time::Instant::now();
        let view = materialize_motion_scene(
            path.display().to_string(),
            output.display().to_string(),
            rate,
            1,
            width,
            height,
        );
        let elapsed = started.elapsed().as_secs_f64();
        assert!(view.succeeded, "{}: {}", view.code, view.message);
        let expected = (view.duration_numerator as f64 / view.duration_denominator.max(1) as f64
            * f64::from(rate))
        .ceil() as u64;
        assert_eq!(
            view.frame_count, expected,
            "frame count follows duration × rate"
        );
        println!(
            "OR_MOTION_BENCH scene={} output={} canvas={}x{} rate={}/1 frames={} seconds={elapsed:.3} fps={:.1} bytes={}",
            path.display(),
            output.display(),
            view.width,
            view.height,
            rate,
            view.frame_count,
            view.frame_count as f64 / elapsed.max(f64::EPSILON),
            view.bytes_written,
        );
    }

    #[test]
    #[ignore = "encodes with the codec-enabled FFmpeg profile; run with the lane's helper"]
    fn materialises_a_scene_into_a_video_through_the_software_encoder() {
        let (_guardencode, scene) = scene_file("encode", &scene_source());
        let home = or_scratch::Scratch::new("encode-output");
        let output = home.join("encode.mkv");
        let _ = std::fs::remove_file(&output);
        let view = materialize_motion_scene(
            scene.display().to_string(),
            output.display().to_string(),
            10,
            1,
            64,
            64,
        );
        assert!(view.succeeded, "{}: {}", view.code, view.message);
        // Three source lines at half a second each: the frame count follows from the
        // scene's own duration and the requested rate, not from the caller.
        let expected = (view.duration_numerator as f64 / view.duration_denominator as f64 * 10.0)
            .ceil() as u64;
        assert_eq!(view.frame_count, expected);
        assert!(view.frame_count > 0);
        assert_eq!(view.width, 64);
        assert_eq!(view.height, 64);
        assert_eq!(view.frame_rate_numerator, 10);
        assert!(view.duration_numerator > 0);
        assert!(view.bytes_written > 0);
        assert_eq!(
            std::fs::metadata(&output).unwrap().len(),
            view.bytes_written
        );
        let _ = std::fs::remove_file(&output);
    }
}
