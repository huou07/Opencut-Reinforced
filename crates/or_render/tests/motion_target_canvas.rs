//! A materialisation renders directly at its target canvas and at the exact
//! requested frame rate: 30 fps is drawn as 30 distinct instants, never produced
//! at 60 and thinned afterwards.

use std::collections::BTreeMap;

use or_core::{RationalRate, RationalTime};
use or_motion::{
    MOTION_SCENE_FORMAT, MOTION_SCENE_SCHEMA_VERSION, MotionAnimation, MotionCanvas, MotionColor,
    MotionEasing, MotionKeyframe, MotionNode, MotionNodeKind, MotionPoint, MotionProperty,
    MotionScene, MotionSize,
};
use or_render::{for_each_motion_frame_on_canvas_cancellable, motion_frame_count};

fn white() -> MotionColor {
    MotionColor {
        red: 255,
        green: 255,
        blue: 255,
        alpha: 255,
    }
}

fn rectangle(node_id: &str, x: f64, y: f64, width: f64, height: f64) -> MotionNode {
    MotionNode {
        node_id: node_id.to_owned(),
        kind: MotionNodeKind::Rectangle,
        children: None,
        text: None,
        position: Some(MotionPoint { x, y }),
        size: Some(MotionSize { width, height }),
        end: None,
        fill: Some(white()),
        stroke: None,
        stroke_width: None,
        font_size: None,
        asset_id: None,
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
    }
}

fn scene(canvas: MotionCanvas, animations: Vec<MotionAnimation>) -> MotionScene {
    MotionScene {
        format: MOTION_SCENE_FORMAT.to_owned(),
        schema_version: MOTION_SCENE_SCHEMA_VERSION,
        scene_id: "5f0c8a10-7c5e-4e18-9f51-1c0e4d3a2b10".to_owned(),
        name: "Target canvas".to_owned(),
        duration: RationalTime::new(1, 1).expect("one second"),
        canvas,
        assets: Vec::new(),
        nodes: vec![rectangle("box", 0.0, 0.0, 160.0, 180.0)],
        animations,
        camera: None,
    }
}

fn collect_at(
    scene: &MotionScene,
    numerator: u32,
    denominator: u32,
    canvas: MotionCanvas,
) -> Vec<(u32, u32, Vec<u8>)> {
    let mut frames = Vec::new();
    for_each_motion_frame_on_canvas_cancellable(
        scene,
        numerator,
        denominator,
        canvas,
        &BTreeMap::new(),
        None,
        |_, frame| {
            frames.push((frame.width(), frame.height(), frame.pixels().to_vec()));
            Ok(())
        },
    )
    .expect("the scene renders");
    frames
}

#[test]
fn a_scene_draws_directly_at_its_target_canvas_instead_of_downscaling() {
    let source = MotionCanvas {
        width: 320,
        height: 180,
    };
    let target = MotionCanvas {
        width: 160,
        height: 90,
    };
    let text = scene(source, Vec::new());
    let frames = collect_at(&text, 30, 1, target);
    assert_eq!(frames.len(), 30);
    let (width, height, pixels) = &frames[0];
    assert_eq!((*width, *height), (160, 90));
    let alpha_at = |x: u32, y: u32| pixels[((y * width + x) * 4 + 3) as usize];
    // The half-width rectangle at source 320 is drawn at half-width 80 directly:
    // left covered, right transparent.
    assert_eq!(
        alpha_at(10, 45),
        255,
        "the scaled rectangle covers the left half"
    );
    assert_eq!(alpha_at(150, 45), 0, "the right half stays untouched");
}

#[test]
fn thirty_fps_renders_thirty_exact_instants_and_matches_sixty_fps_at_even_frames() {
    let canvas = MotionCanvas {
        width: 64,
        height: 64,
    };
    let animation = MotionAnimation {
        node_id: "box".to_owned(),
        property: MotionProperty::TranslationX,
        keyframes: vec![
            MotionKeyframe {
                at: RationalTime::ZERO,
                value: 0.0,
                easing: None,
                easing_curve: None,
            },
            MotionKeyframe {
                at: RationalTime::new(1, 1).unwrap(),
                value: 100.0,
                easing: None,
                easing_curve: None,
            },
        ],
        easing: MotionEasing::Linear,
        easing_curve: None,
    };
    let animated = scene(canvas, vec![animation]);
    assert_eq!(motion_frame_count(&animated, 30, 1).unwrap(), 30);
    assert_eq!(motion_frame_count(&animated, 60, 1).unwrap(), 60);
    let at_30 = collect_at(&animated, 30, 1, canvas);
    let at_60 = collect_at(&animated, 60, 1, canvas);
    assert_eq!(at_30.len(), 30);
    assert_eq!(at_60.len(), 60);
    for index in 0..30 {
        assert_eq!(
            at_60[index * 2].2,
            at_30[index].2,
            "60 fps frame {} is the same instant as 30 fps frame {index}",
            index * 2
        );
    }
    assert_ne!(
        at_60[1].2, at_30[1].2,
        "60 fps frame 1 is the half-instant between 30 fps frames, not a duplicate"
    );
    assert_ne!(
        at_30[0].2, at_30[1].2,
        "motion actually changes between frames"
    );
}

#[test]
fn a_rational_rate_is_evaluated_at_exact_frame_times() {
    let canvas = MotionCanvas {
        width: 64,
        height: 64,
    };
    let animated = scene(
        canvas,
        vec![MotionAnimation {
            node_id: "box".to_owned(),
            property: MotionProperty::TranslationX,
            keyframes: vec![
                MotionKeyframe {
                    at: RationalTime::ZERO,
                    value: 0.0,
                    easing: None,
                    easing_curve: None,
                },
                MotionKeyframe {
                    at: RationalTime::new(1, 1).unwrap(),
                    value: 32.0,
                    easing: None,
                    easing_curve: None,
                },
            ],
            easing: MotionEasing::Linear,
            easing_curve: None,
        }],
    );
    // 24000/1001 is a valid rational generation rate and produces the exact
    // ceil(duration * rate) frames, not a rounded integer rate.
    let rate = RationalRate::new(24_000, 1_001).unwrap();
    let count = motion_frame_count(&animated, rate.numerator(), rate.denominator()).unwrap();
    assert_eq!(count, 24);
    let frames = collect_at(&animated, rate.numerator(), rate.denominator(), canvas);
    assert_eq!(frames.len(), 24);
}
