//! A sequence asset draws the frame its scene time selects.
//!
//! The claim this file holds is the one that makes a rendered animation usable INSIDE a
//! scene without a second renderer: the frames arrive as files, the scene time picks one,
//! and the picture changes as the time does.

use std::path::Path;

use or_motion::{
    MOTION_SCENE_FORMAT, MOTION_SCENE_SCHEMA_VERSION, MotionAsset, MotionAssetFrames, MotionCanvas,
    MotionNode, MotionNodeKind, MotionScene, MotionSize,
};
use or_render::{encode_png, load_motion_scene_images, rasterize_motion_frame_with_images};
use or_scratch::Scratch;

const WIDTH: u32 = 32;
const HEIGHT: u32 = 24;

/// Writes `count` frames that differ by one channel value each, so "the wrong frame" is a
/// byte difference rather than an invisible one.
fn write_frames(directory: &Path, count: u32) {
    std::fs::create_dir_all(directory).expect("the frames folder is made");
    for index in 0..count {
        let fill = (index * 8) as u8;
        let mut pixels = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
        for _ in 0..(WIDTH * HEIGHT) {
            pixels.extend_from_slice(&[fill, 0, 0, 255]);
        }
        let png = encode_png(WIDTH, HEIGHT, &pixels).expect("the frame encodes");
        std::fs::write(directory.join(format!("frame-{index:04}.png")), png)
            .expect("the frame is written");
    }
}

fn scene(directory: &str, count: u32) -> MotionScene {
    MotionScene {
        format: MOTION_SCENE_FORMAT.to_owned(),
        schema_version: MOTION_SCENE_SCHEMA_VERSION,
        scene_id: "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f".to_owned(),
        name: "Sequence".to_owned(),
        duration: or_core::RationalTime::new(4, 1).expect("a duration"),
        canvas: MotionCanvas {
            width: WIDTH,
            height: HEIGHT,
        },
        assets: vec![MotionAsset {
            asset_id: "anim".to_owned(),
            sha256: None,
            path: directory.to_owned(),
            frames: Some(MotionAssetFrames {
                count,
                frame_rate_numerator: 30,
                frame_rate_denominator: 1,
                pattern: "frame-%04d.png".to_owned(),
            }),
        }],
        nodes: vec![MotionNode {
            node_id: "pic".to_owned(),
            kind: MotionNodeKind::Image,
            children: None,
            text: None,
            position: None,
            size: Some(MotionSize {
                width: f64::from(WIDTH),
                height: f64::from(HEIGHT),
            }),
            end: None,
            fill: None,
            stroke: None,
            stroke_width: None,
            font_size: None,
            asset_id: Some("anim".to_owned()),
            opacity: None,
            rotation_degrees: None,
            spans: None,
            font: None,
            font_weight: None,
            text_align: None,
            line_height: None,
            letter_spacing: None,
            corner_radius: None,
            gradient: None,
            path: None,
        }],
        animations: Vec::new(),
        camera: None,
    }
}

fn red_at(scene: &MotionScene, base: &Path, frame_number: i64) -> u8 {
    let images = load_motion_scene_images(scene, base).expect("the sequence loads");
    let time = or_core::RationalTime::new(frame_number, 30).expect("a time");
    let frame = or_motion::evaluate_scene(scene, time).expect("the scene evaluates");
    let canvas = rasterize_motion_frame_with_images(&frame, &images).expect("the frame draws");
    // The middle pixel, so the node's edge does not decide the answer.
    let at = ((HEIGHT / 2) * WIDTH + WIDTH / 2) as usize * 4;
    canvas.pixels()[at]
}

#[test]
fn a_sequence_draws_a_different_picture_at_each_frame_time() {
    let scratch = Scratch::new("motion-sequence");
    write_frames(&scratch.path().join("anim"), 6);
    let scene = scene("anim", 6);

    let first = red_at(&scene, scratch.path(), 0);
    let middle = red_at(&scene, scratch.path(), 2);
    let last = red_at(&scene, scratch.path(), 5);
    assert_ne!(first, middle, "frame 0 and frame 2 differ in the files");
    assert_ne!(middle, last, "frame 2 and frame 5 differ in the files");
    // The values are the frames' own red channel, so this also proves the RIGHT frame
    // was chosen rather than merely a different one.
    assert_eq!(first, 0, "frame 0 is the first file");
    assert_eq!(middle, 16, "frame 2 is the third file");
    assert_eq!(last, 40, "frame 5 is the sixth file");
}

#[test]
fn a_time_past_the_end_holds_the_last_frame() {
    let scratch = Scratch::new("motion-sequence-tail");
    write_frames(&scratch.path().join("anim"), 4);
    let scene = scene("anim", 4);
    let last = red_at(&scene, scratch.path(), 3);
    assert_eq!(last, 24, "frame 3 is the fourth file");
    // Compared against a KNOWN value as well as against frame 3: a lookup that always
    // answered frame 0 would satisfy an equality between two times both past the end,
    // which is the shape of lane that passes for the wrong reason.
    assert_eq!(
        red_at(&scene, scratch.path(), 9),
        last,
        "a scene longer than its animation holds the last frame"
    );
}

#[test]
fn a_missing_frame_is_a_named_refusal_rather_than_a_hole() {
    let scratch = Scratch::new("motion-sequence-gap");
    write_frames(&scratch.path().join("anim"), 3);
    // The scene claims four frames; the folder holds three.
    let scene = scene("anim", 4);
    let error = load_motion_scene_images(&scene, scratch.path())
        .expect_err("a sequence with a missing frame is refused at load");
    assert_eq!(
        error.code(),
        "MOTION_IMAGE_MISSING_ASSET",
        "the refusal names the file it could not read"
    );
    assert!(
        error.to_string().contains("frame-0003.png"),
        "the sentence names which frame is missing: {error}"
    );
}

/// The companion's OWN default output must be an animation a scene can hold.
///
/// This is the bound's reason for existing, and the reason it had to be raised: the
/// helpers render 90 frames at 1280x720, which is 82.9 megapixels. A 64 megapixel bound
/// refused the product's own default, which no test noticed because the fixture was small.
#[test]
fn the_companions_own_default_output_fits_the_bound() {
    let frames = 90_u64;
    let width = 1_280_u64;
    let height = 720_u64;
    let pixels = frames * width * height;
    assert!(
        pixels <= or_render::MAX_MOTION_SEQUENCE_PIXELS,
        "{frames} frames at {width}x{height} is {} megapixels, over the {} megapixel bound",
        pixels / 1_000_000,
        or_render::MAX_MOTION_SEQUENCE_PIXELS / 1_000_000
    );
}

/// Both ends of the budget must be reachable, and neither may make the other unreachable.
///
/// A count bound that a legal pixel size cannot reach, or a pixel bound that a legal count
/// cannot reach, is a bound that exists only to be quoted. 90 frames of 1280x720 has to be
/// legal; 600 frames of 600x600 has to be refused BY THE PIXEL BOUND; and 90 frames of
/// 4096x4096 must be refused BY THE PIXEL BOUND rather than by the count.
#[test]
fn the_count_bound_and_the_pixel_bound_are_both_reachable() {
    let fits = |frames: u64, width: u64, height: u64| {
        frames <= u64::from(or_motion::MAX_MOTION_SEQUENCE_FRAMES)
            && frames * width * height <= or_render::MAX_MOTION_SEQUENCE_PIXELS
    };
    assert!(
        fits(90, 1_280, 720),
        "the companions' 90-frame 720p default fits"
    );
    assert!(
        !fits(600, 600, 600),
        "600 frames of 600x600 is over the pixel bound"
    );
    assert!(
        !fits(600, 1_280, 720),
        "600 frames of 720p is over the pixel bound, though it is within the count"
    );
    assert!(
        fits(600, 64, 64),
        "a thumbnail strip may name the full count of frames"
    );
}

#[test]
fn a_sequence_whose_frames_together_are_too_big_is_refused_by_its_own_code() {
    // 600 frames of 600x600 is 216 megapixels, past the 192 megapixel aggregate bound, and
    // the loader stops part way rather than decoding all of them first.
    let scratch = Scratch::new("motion-sequence-bound");
    let directory = scratch.path().join("anim");
    std::fs::create_dir_all(&directory).expect("the folder is made");
    let mut pixels = Vec::with_capacity(600 * 600 * 4);
    for _ in 0..(600 * 600) {
        pixels.extend_from_slice(&[1, 2, 3, 255]);
    }
    let png = encode_png(600, 600, &pixels).expect("the frame encodes");
    for index in 0..600 {
        std::fs::write(directory.join(format!("frame-{index:04}.png")), &png)
            .expect("the frame is written");
    }
    let scene = scene("anim", 600);
    let error = load_motion_scene_images(&scene, scratch.path())
        .expect_err("a sequence past the aggregate bound is refused");
    assert_eq!(
        error.code(),
        "MOTION_SEQUENCE_TOO_LARGE",
        "the refusal names the aggregate rather than a single frame"
    );
}

#[test]
fn a_scene_that_names_no_sequence_carries_no_frame_index() {
    let scratch = Scratch::new("motion-sequence-still");
    std::fs::create_dir_all(scratch.path()).expect("the folder is made");
    let mut pixels = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
    for _ in 0..(WIDTH * HEIGHT) {
        pixels.extend_from_slice(&[7, 7, 7, 255]);
    }
    let png = encode_png(WIDTH, HEIGHT, &pixels).expect("the still encodes");
    std::fs::write(scratch.path().join("logo.png"), png).expect("the still is written");
    let mut scene = scene("logo.png", 1);
    scene.assets[0].frames = None;
    let time = or_core::RationalTime::new(1, 30).expect("a time");
    let frame = or_motion::evaluate_scene(&scene, time).expect("the scene evaluates");
    let instruction = frame
        .instructions
        .iter()
        .find(|instruction| instruction.node_id == "pic")
        .expect("the image is drawn");
    assert_eq!(instruction.frame_index, None, "a still has no frame index");
}
