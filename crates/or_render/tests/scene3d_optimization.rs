mod support;

use or_render::{Scene3dOptions, scene3d_last_frame_stats};
use serde_json::{Value, json};

fn scene(camera: [f32; 3], target: [f32; 3], objects: Vec<Value>) -> String {
    json!({
        "format": "or.scene3d/1",
        "name": "optimization",
        "width": 64,
        "height": 64,
        "fps": 30,
        "duration_ms": 1000,
        "environment": {
            "sky_top": [0.02, 0.02, 0.05],
            "sky_horizon": [0.03, 0.03, 0.06],
            "ground_color": [0.03, 0.03, 0.04],
            "sun_direction": [0.4, 0.7, 0.6],
            "sun_color": [1.0, 1.0, 1.0],
            "sun_intensity": 4.0,
            "ambient_intensity": 0.6,
            "fog_color": [0.0, 0.0, 0.0],
            "fog_density": 0.0,
            "exposure": 1.0
        },
        "camera": {
            "fov_degrees": 40.0,
            "near": 0.1,
            "far": 500.0,
            "keyframes": [{"at_ms": 0, "position": camera, "target": target, "fov_degrees": 40.0}]
        },
        "objects": objects
    })
    .to_string()
}

fn box_at(id: &str, x: f32, z: f32) -> Value {
    json!({
        "id": id,
        "kind": "box",
        "geometry": {"type": "box", "size": [0.6, 0.6, 0.6]},
        "transform": {"position": [x, 0.0, z]},
        "material": {"base_color": [0.8, 0.25, 0.15], "metallic": 0.2, "roughness": 0.5}
    })
}

fn max_channel_difference(a: &[u8], b: &[u8]) -> u8 {
    a.iter()
        .zip(b.iter())
        .map(|(x, y)| x.abs_diff(*y))
        .max()
        .unwrap_or(0)
}

fn mean_difference(a: &[u8], b: &[u8]) -> f64 {
    if a.is_empty() {
        return 0.0;
    }
    a.iter()
        .zip(b.iter())
        .map(|(x, y)| f64::from(x.abs_diff(*y)))
        .sum::<f64>()
        / a.len() as f64
}

#[test]
fn gpu_instancing_and_frustum_culling_preserve_the_image() {
    let (device, _paint) = support::device().expect("render device");
    let mut objects = Vec::new();
    for i in 0..36 {
        let x = (i % 6) as f32 * 1.2 - 3.0;
        let z = (i / 6) as f32 * 1.2 - 3.0;
        objects.push(box_at(&format!("box-{i}"), x, z));
    }
    // One box behind the camera: distinct geometry so it stays its own draw,
    // and it must be culled without changing the picture.
    objects.push(json!({
        "id": "behind",
        "kind": "box",
        "geometry": {"type": "box", "size": [0.55, 0.55, 0.55]},
        "transform": {"position": [0.0, 0.0, 40.0]},
        "material": {"base_color": [0.8, 0.25, 0.15], "metallic": 0.2, "roughness": 0.5}
    }));
    let text = scene([0.0, 2.0, 8.0], [0.0, 0.0, 0.0], objects);

    let default = Scene3dOptions::default();
    let no_instancing = Scene3dOptions {
        instancing: false,
        ..default
    };
    let no_culling = Scene3dOptions {
        frustum_culling: false,
        ..default
    };

    let on = device
        .render_scene3d_with_options(&text, 0.0, 64, 64, None, default)
        .unwrap();
    let on_stats = scene3d_last_frame_stats().unwrap();
    let off_instancing = device
        .render_scene3d_with_options(&text, 0.0, 64, 64, None, no_instancing)
        .unwrap();
    let off_instancing_stats = scene3d_last_frame_stats().unwrap();
    let off_culling = device
        .render_scene3d_with_options(&text, 0.0, 64, 64, None, no_culling)
        .unwrap();
    let off_culling_stats = scene3d_last_frame_stats().unwrap();

    assert!(
        on_stats.main_draw_calls < off_instancing_stats.main_draw_calls,
        "instancing should collapse identical objects into fewer draws: on {} off {}",
        on_stats.main_draw_calls,
        off_instancing_stats.main_draw_calls
    );
    assert!(
        on_stats.instances_drawn >= 36,
        "instanced draws should cover every visible box: {}",
        on_stats.instances_drawn
    );
    assert!(
        on_stats.meshes_culled > off_culling_stats.meshes_culled,
        "the box behind the camera should be culled: with {} without {}",
        on_stats.meshes_culled,
        off_culling_stats.meshes_culled
    );
    assert!(
        max_channel_difference(&on, &off_instancing) <= 4,
        "instancing changed the image by more than rounding: max {} mean {}",
        max_channel_difference(&on, &off_instancing),
        mean_difference(&on, &off_instancing)
    );
    assert!(
        mean_difference(&on, &off_instancing) < 0.5,
        "instancing mean difference too high: {}",
        mean_difference(&on, &off_instancing)
    );
    assert_eq!(
        on, off_culling,
        "culling an off-screen box changed visible pixels"
    );
}

#[test]
fn distance_lod_reduces_drawn_triangles_without_breaking_the_frame() {
    let (device, _paint) = support::device().expect("render device");
    let objects = vec![json!({
        "id": "sphere",
        "kind": "box",
        "geometry": {
            "type": "sphere",
            "radius": 1.0,
            "rings": 48,
            "sectors": 64
        },
        "transform": {"position": [0.0, 0.0, 0.0]},
        "material": {"base_color": [0.2, 0.5, 0.9], "metallic": 0.3, "roughness": 0.4}
    })];

    let near_scene = scene([0.0, 0.0, 4.0], [0.0, 0.0, 0.0], objects.clone());
    let near_on = device
        .render_scene3d_with_options(&near_scene, 0.0, 64, 64, None, Scene3dOptions::default())
        .unwrap();
    let near_on_stats = scene3d_last_frame_stats().unwrap();
    let near_off = device
        .render_scene3d_with_options(
            &near_scene,
            0.0,
            64,
            64,
            None,
            Scene3dOptions {
                lod: false,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(
        near_on, near_off,
        "a near object should render identically with LOD enabled"
    );

    let far_scene = scene([0.0, 0.0, 70.0], [0.0, 0.0, 0.0], objects);
    let far_on = device
        .render_scene3d_with_options(&far_scene, 0.0, 64, 64, None, Scene3dOptions::default())
        .unwrap();
    let far_on_stats = scene3d_last_frame_stats().unwrap();
    let far_off = device
        .render_scene3d_with_options(
            &far_scene,
            0.0,
            64,
            64,
            None,
            Scene3dOptions {
                lod: false,
                ..Default::default()
            },
        )
        .unwrap();
    let far_off_stats = scene3d_last_frame_stats().unwrap();

    assert!(
        far_on_stats.triangles_drawn < far_off_stats.triangles_drawn,
        "far LOD should draw fewer triangles: on {} off {}",
        far_on_stats.triangles_drawn,
        far_off_stats.triangles_drawn
    );
    assert!(
        near_on_stats.triangles_drawn > 0,
        "near frame must draw geometry"
    );
    let lit_pixels = far_on.iter().filter(|value| **value > 30).count();
    assert!(lit_pixels > 50, "far frame should still contain the sphere");
    let difference = mean_difference(&far_on, &far_off);
    assert!(
        difference < 8.0,
        "far LOD changed the image too much: mean {difference}"
    );
}
