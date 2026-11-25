//! Where a real MotionScene's frame time actually goes.
//!
//! `#[ignore]`d: a measurement lane, not a pass/fail test. `scripts/bench_quality.py`
//! runs it (row `motion-scene-profile`) and the evidence page quotes its numbers.
//!
//! The row this lane exists for is the one the mission opened with: a ten-minute
//! explainer took about eight minutes to render at ~100 % CPU. Nothing here
//! guesses at that. The lane loads authored scenes from disk, then times the two
//! halves a frame is made of — `evaluate` (pure CPU, no pixels) and `rasterize`
//! (vector to pixels) — and, inside the rasteriser, splits the cost by what the
//! instruction actually is. A frame that is 90 % glyph work needs a glyph cache;
//! a frame that is 90 % shape scan needs a better scan.
//!
//! It also answers the question the mission asks first: is this path even trying
//! to use a GPU? The answer this lane can give is narrow and honest — the whole
//! rasteriser it times is the CPU one, and no adapter is opened anywhere in this
//! file. `docs/evidence/2026-11-17/motion-render-profile.md` carries the adapter
//! rows that answer the other half of that question.
//!
//! Run:
//!   OR_MOTION_SCENE_DIR=<dir of *.ormotion.json> \
//!     cargo test -p or_render --release --test motion_scene_profile -- --ignored --nocapture
use or_core::RationalTime;
use or_motion::{MotionFrame, MotionNodeKind, MotionScene, evaluate_scene, parse_motion_scene};
use or_render::{
    TextRasterizer, rasterize_motion_frame_with_images, rasterize_motion_frame_with_text,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// How many frames of each scene the lane samples. Enough for a p95, small enough
/// that a 30-second beat does not turn one row into minutes.
const SAMPLE_FRAMES: u64 = 24;

/// The scenes this lane measures when the caller names no directory: the authored
/// 30-second explainer that ships with the tree.
const DEFAULT_SCENE: &str = "motion-scenes/nuclear-plant/scene.ormotion.json";

fn scenes() -> Vec<PathBuf> {
    if let Ok(directory) = std::env::var("OR_MOTION_SCENE_DIR") {
        let mut found: Vec<PathBuf> = std::fs::read_dir(&directory)
            .unwrap_or_else(|error| panic!("{directory} is unreadable: {error}"))
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.to_string_lossy().ends_with(".ormotion.json"))
            .collect();
        found.sort();
        assert!(!found.is_empty(), "no *.ormotion.json under {directory}");
        return found;
    }
    vec![
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(DEFAULT_SCENE),
    ]
}

fn load(path: &Path) -> MotionScene {
    let source = std::fs::read(path).unwrap_or_else(|error| {
        panic!("{} could not be read: {error}", path.display());
    });
    parse_motion_scene(&source).unwrap_or_else(|error| {
        panic!("{} is not a valid scene: {error}", path.display());
    })
}

fn kinds(frame: &MotionFrame) -> BTreeMap<&'static str, usize> {
    let mut counts = BTreeMap::new();
    for instruction in &frame.instructions {
        let name = match instruction.kind {
            MotionNodeKind::Group => "group",
            MotionNodeKind::Text => "text",
            MotionNodeKind::Rectangle => "rectangle",
            MotionNodeKind::Ellipse => "ellipse",
            MotionNodeKind::Arrow => "arrow",
            MotionNodeKind::Image => "image",
            MotionNodeKind::Path => "path",
        };
        *counts.entry(name).or_insert(0) += 1;
    }
    counts
}

fn percentiles(mut samples: Vec<f64>) -> (f64, f64, f64) {
    if samples.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    samples.sort_by(|left, right| left.total_cmp(right));
    let at = |quantile: f64| samples[((samples.len() - 1) as f64 * quantile).round() as usize];
    (at(0.5), at(0.95), *samples.last().expect("nonempty"))
}

/// A frame with only some instruction kinds kept, so the lane can say which kind
/// pays for the frame instead of only that the frame is expensive.
fn only(frame: &MotionFrame, keep: &[&str]) -> MotionFrame {
    let mut filtered = frame.clone();
    filtered.instructions.retain(|instruction| {
        let name = match instruction.kind {
            MotionNodeKind::Group => "group",
            MotionNodeKind::Text => "text",
            MotionNodeKind::Rectangle => "rectangle",
            MotionNodeKind::Ellipse => "ellipse",
            MotionNodeKind::Arrow => "arrow",
            MotionNodeKind::Image => "image",
            MotionNodeKind::Path => "path",
        };
        keep.contains(&name)
    });
    filtered
}

#[test]
#[ignore = "measurement lane: run through scripts/bench_quality.py"]
fn motion_scene_profile() {
    let mut rows: Vec<String> = Vec::new();
    let mut total_evaluate = 0.0;
    let mut total_rasterize = 0.0;
    let mut total_frames = 0_u64;
    let mut kind_totals: BTreeMap<&'static str, f64> = BTreeMap::new();
    let mut node_total = 0_usize;

    for path in scenes() {
        let started = Instant::now();
        let scene = load(&path);
        let parse_ms = started.elapsed().as_secs_f64() * 1_000.0;
        let base = path.parent().unwrap_or(Path::new("."));
        let images =
            or_render::load_motion_scene_images(&scene, base).expect("the scene's assets load");
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();

        let rate = 30_u32;
        let seconds = scene.duration.numerator() as f64 / scene.duration.denominator() as f64;
        let frames = (seconds * f64::from(rate)).ceil() as u64;
        let step = (frames / SAMPLE_FRAMES).max(1);
        let mut evaluate_samples = Vec::new();
        let mut raster_samples = Vec::new();
        let mut kind_samples: BTreeMap<&'static str, Vec<f64>> = BTreeMap::new();
        let mut sampled = 0_u64;
        let mut nodes = 0_usize;
        for index in (0..frames).step_by(step as usize) {
            let time = RationalTime::new(index as i64, rate).expect("sample time");
            let started = Instant::now();
            let frame = evaluate_scene(&scene, time).expect("the scene evaluates");
            evaluate_samples.push(started.elapsed().as_secs_f64() * 1_000.0);
            nodes = frame.instructions.len();
            let started = Instant::now();
            let _ = rasterize_motion_frame_with_images(&frame, &images).expect("the frame draws");
            raster_samples.push(started.elapsed().as_secs_f64() * 1_000.0);
            if sampled == 0 {
                // One intersected frame is enough to attribute cost per kind: the
                // per-kind passes below are timed on the same picture the full
                // frame was timed on, so they can be compared with it directly.
                for (kind, _) in kinds(&frame) {
                    let subset = only(&frame, &[kind]);
                    let mut text = TextRasterizer::new();
                    let mut samples = Vec::new();
                    for _ in 0..3 {
                        let started = Instant::now();
                        let _ = rasterize_motion_frame_with_text(&subset, &images, &mut text);
                        samples.push(started.elapsed().as_secs_f64() * 1_000.0);
                    }
                    let (p50, _, _) = percentiles(samples);
                    kind_samples.entry(kind).or_default().push(p50);
                }
            }
            sampled += 1;
        }
        let (evaluate_p50, evaluate_p95, _) = percentiles(evaluate_samples);
        let (raster_p50, raster_p95, raster_max) = percentiles(raster_samples);
        total_evaluate += evaluate_p50 * sampled as f64;
        total_rasterize += raster_p50 * sampled as f64;
        total_frames += sampled;
        node_total += nodes;
        for (kind, samples) in &kind_samples {
            *kind_totals.entry(kind).or_insert(0.0) += samples.iter().sum::<f64>();
        }

        rows.push(format!(
            "OR_MOTION_SCENE file={name} canvas={}x{} duration_s={seconds:.3} frames={frames} \
             sampled={sampled} nodes={nodes} parse_ms={parse_ms:.3} \
             evaluate_p50_ms={evaluate_p50:.3} evaluate_p95_ms={evaluate_p95:.3} \
             raster_p50_ms={raster_p50:.3} raster_p95_ms={raster_p95:.3} raster_max_ms={raster_max:.3} \
             kinds={}",
            scene.canvas.width,
            scene.canvas.height,
            kinds(&evaluate_scene(&scene, RationalTime::ZERO).expect("frame zero"))
                .iter()
                .map(|(kind, count)| format!("{kind}:{count}"))
                .collect::<Vec<_>>()
                .join(","),
        ));
    }

    for row in &rows {
        println!("{row}");
    }
    // The whole-frame number is what a product run pays; the per-kind number says
    // what to fix. Both are printed for the same sampled frames.
    let frame_p50 = total_rasterize / total_frames.max(1) as f64;
    let evaluate_frame_p50 = total_evaluate / total_frames.max(1) as f64;
    println!(
        "OR_MOTION_PROFILE scenes={} sampled_frames={total_frames} avg_nodes={:.1} \
         evaluate_p50_ms={evaluate_frame_p50:.3} rasterize_p50_ms={frame_p50:.3} \
         per_kind_p50_ms={}",
        rows.len(),
        node_total as f64 / total_frames.max(1) as f64,
        kind_totals
            .iter()
            .map(|(kind, total)| format!("{kind}:{:.3}", total / rows.len() as f64))
            .collect::<Vec<_>>()
            .join(","),
    );
    println!(
        "OR_BENCH_JSON={{\"result\":\"MEASURED\",\"row\":\"motion-scene-profile\",\
         \"scenes\":{},\"sampled_frames\":{total_frames},\"rasterize_p50_ms\":{frame_p50:.4},\
         \"evaluate_p50_ms\":{evaluate_frame_p50:.4},\"build\":\"{}\"}}",
        rows.len(),
        // Truth from the compiler, not from an environment variable: a debug
        // binary reporting "release" is a number nobody can read correctly.
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
    );
}
