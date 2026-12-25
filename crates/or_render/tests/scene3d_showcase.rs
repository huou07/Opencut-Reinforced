mod support;

use serde_json::{Value, json};

fn base_scene(
    name: &str,
    camera: [f32; 3],
    target: [f32; 3],
    fov: f32,
    environment: Value,
    objects: Vec<Value>,
) -> Value {
    json!({
        "format": "or.scene3d/1",
        "name": name,
        "width": 640,
        "height": 360,
        "fps": 30,
        "duration_ms": 4000,
        "environment": environment,
        "camera": {
            "fov_degrees": fov,
            "near": 0.05,
            "far": 500.0,
            "keyframes": [{
                "at_ms": 0,
                "position": camera,
                "target": target,
                "fov_degrees": fov
            }]
        },
        "objects": objects
    })
}

fn studio() -> Value {
    json!({
        "sky_top": [0.02, 0.025, 0.04],
        "sky_horizon": [0.06, 0.07, 0.09],
        "ground_color": [0.05, 0.05, 0.06],
        "sun_direction": [0.45, 0.7, 0.55],
        "sun_color": [1.0, 0.95, 0.88],
        "sun_intensity": 4.5,
        "ambient_intensity": 0.55,
        "fog_color": [0.02, 0.02, 0.03],
        "fog_density": 0.0,
        "exposure": 1.0
    })
}

fn daylight() -> Value {
    json!({
        "sky_top": [0.15, 0.35, 0.75],
        "sky_horizon": [0.7, 0.8, 0.95],
        "ground_color": [0.25, 0.28, 0.2],
        "sun_direction": [0.4, 0.8, 0.3],
        "sun_color": [1.0, 0.96, 0.88],
        "sun_intensity": 5.0,
        "ambient_intensity": 0.6,
        "fog_color": [0.6, 0.68, 0.8],
        "fog_density": 0.0012,
        "exposure": 1.0
    })
}

fn scene_technical() -> Value {
    base_scene(
        "Technical — articulated arm",
        [-4.5, 3.3, 7.0],
        [0.4, 2.0, 0.0],
        42.0,
        studio(),
        vec![
            json!({"id": "base", "kind": "cylinder",
                "geometry": {"type": "cylinder", "radius": 1.4, "height": 0.4, "segments": 48},
                "transform": {"position": [0.0, 0.2, 0.0]},
                "material": {"base_color": [0.12, 0.13, 0.15], "metallic": 0.85, "roughness": 0.35}}),
            json!({"id": "turret", "kind": "cylinder",
                "geometry": {"type": "cylinder", "radius": 0.85, "height": 0.55, "segments": 48},
                "transform": {"position": [0.0, 0.68, 0.0]},
                "material": {"base_color": [0.16, 0.35, 0.62], "metallic": 0.75, "roughness": 0.3}}),
            json!({"id": "shoulder", "kind": "sphere",
                "geometry": {"type": "sphere", "radius": 0.45},
                "transform": {"position": [0.0, 1.15, 0.0]},
                "material": {"base_color": [0.55, 0.57, 0.6], "metallic": 0.9, "roughness": 0.22}}),
            json!({"id": "upper-arm", "kind": "box",
                "geometry": {"type": "box", "size": [0.32, 1.6, 0.32], "bevel": 0.05},
                "transform": {"position": [0.3, 1.9, 0.0], "rotation": [0.0, 0.0, -22.0]},
                "material": {"base_color": [0.72, 0.38, 0.12], "metallic": 0.65, "roughness": 0.32}}),
            json!({"id": "elbow", "kind": "sphere",
                "geometry": {"type": "sphere", "radius": 0.22},
                "transform": {"position": [0.6, 2.64, 0.0]},
                "material": {"base_color": [0.55, 0.57, 0.6], "metallic": 0.9, "roughness": 0.22}}),
            json!({"id": "forearm", "kind": "box",
                "geometry": {"type": "box", "size": [0.26, 1.25, 0.26], "bevel": 0.04},
                "transform": {"position": [0.985, 3.13, 0.0], "rotation": [0.0, 0.0, -38.0]},
                "material": {"base_color": [0.72, 0.38, 0.12], "metallic": 0.65, "roughness": 0.32}}),
            json!({"id": "wrist", "kind": "sphere",
                "geometry": {"type": "sphere", "radius": 0.17},
                "transform": {"position": [1.37, 3.62, 0.0]},
                "material": {"base_color": [0.55, 0.57, 0.6], "metallic": 0.9, "roughness": 0.22}}),
            json!({"id": "gear", "kind": "box",
                "geometry": {"type": "torus", "major_radius": 0.42, "minor_radius": 0.13, "major_segments": 40, "minor_segments": 16},
                "transform": {"position": [0.0, 1.0, 0.7], "rotation": [90.0, 0.0, 0.0]},
                "material": {"base_color": [0.62, 0.64, 0.68], "metallic": 0.95, "roughness": 0.18}}),
            json!({"id": "gripper", "kind": "box",
                "geometry": {"type": "box", "size": [0.09, 0.42, 0.14]},
                "repeat": {"count": 2, "step": [0.22, 0.0, 0.0]},
                "transform": {"position": [1.37, 3.82, 0.0], "rotation": [0.0, 0.0, -38.0]},
                "material": {"base_color": [0.08, 0.08, 0.09], "metallic": 0.5, "roughness": 0.4}}),
            json!({"id": "bolts", "kind": "cylinder",
                "geometry": {"type": "cylinder", "radius": 0.07, "height": 0.12, "segments": 12},
                "repeat": {"count": 10, "step": [0.25, 0.0, 0.0]},
                "transform": {"position": [-1.15, 0.46, 0.9]},
                "material": {"base_color": [0.35, 0.36, 0.38], "metallic": 0.9, "roughness": 0.3}}),
        ],
    )
}

fn scene_product() -> Value {
    base_scene(
        "Product — headphones",
        [-2.6, 1.6, 4.4],
        [0.0, 1.0, 0.0],
        34.0,
        studio(),
        vec![
            json!({"id": "plinth", "kind": "cylinder",
                "geometry": {"type": "cylinder", "radius": 1.5, "height": 0.18, "segments": 64},
                "transform": {"position": [0.0, 0.09, 0.0]},
                "material": {"base_color": [0.16, 0.16, 0.17], "metallic": 0.2, "roughness": 0.5}}),
            json!({"id": "band", "kind": "box",
                "geometry": {"type": "torus", "major_radius": 1.15, "minor_radius": 0.1, "major_segments": 64, "minor_segments": 16},
                "transform": {"position": [0.0, 1.15, 0.0], "rotation": [90.0, 0.0, 0.0]},
                "material": {"base_color": [0.85, 0.85, 0.87], "metallic": 0.55, "roughness": 0.22}}),
            json!({"id": "cup-left", "kind": "cylinder",
                "geometry": {"type": "cylinder", "radius": 0.52, "height": 0.32, "segments": 48},
                "transform": {"position": [-1.12, 0.5, 0.0], "rotation": [0.0, 0.0, 90.0]},
                "material": {"base_color": [0.06, 0.07, 0.09], "metallic": 0.15, "roughness": 0.65}}),
            json!({"id": "cup-right", "kind": "cylinder",
                "geometry": {"type": "cylinder", "radius": 0.52, "height": 0.32, "segments": 48},
                "transform": {"position": [1.12, 0.5, 0.0], "rotation": [0.0, 0.0, 90.0]},
                "material": {"base_color": [0.06, 0.07, 0.09], "metallic": 0.15, "roughness": 0.65}}),
            json!({"id": "accent-left", "kind": "box",
                "geometry": {"type": "torus", "major_radius": 0.4, "minor_radius": 0.05, "major_segments": 40, "minor_segments": 12},
                "transform": {"position": [-1.3, 0.5, 0.0], "rotation": [0.0, 0.0, 90.0]},
                "material": {"base_color": [0.8, 0.28, 0.1], "metallic": 0.85, "roughness": 0.2}}),
            json!({"id": "accent-right", "kind": "box",
                "geometry": {"type": "torus", "major_radius": 0.4, "minor_radius": 0.05, "major_segments": 40, "minor_segments": 12},
                "transform": {"position": [1.3, 0.5, 0.0], "rotation": [0.0, 0.0, 90.0]},
                "material": {"base_color": [0.8, 0.28, 0.1], "metallic": 0.85, "roughness": 0.2}}),
        ],
    )
}

fn scene_architecture() -> Value {
    base_scene(
        "Architecture — pavilion",
        [11.0, 7.5, 12.0],
        [1.5, 2.6, 0.0],
        32.0,
        daylight(),
        vec![
            json!({"id": "ground", "kind": "box",
                "geometry": {"type": "box", "size": [36.0, 0.1, 36.0]},
                "transform": {"position": [0.0, -0.05, 0.0]},
                "material": {"base_color": [0.32, 0.33, 0.3], "metallic": 0.0, "roughness": 0.95}}),
            json!({"id": "main", "kind": "box",
                "geometry": {"type": "box", "size": [8.0, 6.0, 6.0]},
                "transform": {"position": [0.0, 3.0, 0.0]},
                "material": {"base_color": [0.82, 0.8, 0.76], "metallic": 0.0, "roughness": 0.7}}),
            json!({"id": "roof", "kind": "box",
                "geometry": {"type": "box", "size": [9.0, 0.3, 7.0], "bevel": 0.05},
                "transform": {"position": [0.0, 6.15, 0.0]},
                "material": {"base_color": [0.2, 0.22, 0.25], "metallic": 0.3, "roughness": 0.45}}),
            json!({"id": "columns", "kind": "box",
                "geometry": {"type": "box", "size": [0.4, 6.0, 0.4]},
                "repeat": {"count": 5, "step": [1.8, 0.0, 0.0]},
                "transform": {"position": [-3.6, 3.0, 3.2]},
                "material": {"base_color": [0.88, 0.86, 0.82], "metallic": 0.0, "roughness": 0.55}}),
            json!({"id": "windows", "kind": "box",
                "geometry": {"type": "box", "size": [1.0, 1.5, 0.06]},
                "repeat": {"count": 4, "step": [1.85, 0.0, 0.0]},
                "transform": {"position": [-2.75, 3.6, 3.04]},
                "material": {"base_color": [0.9, 0.65, 0.32], "emissive": [1.0, 0.62, 0.25], "emissive_strength": 2.2, "roughness": 0.2}}),
            json!({"id": "wing", "kind": "box",
                "geometry": {"type": "box", "size": [5.0, 4.0, 5.0]},
                "transform": {"position": [6.6, 2.0, 0.0]},
                "material": {"base_color": [0.75, 0.74, 0.71], "metallic": 0.0, "roughness": 0.75}}),
            json!({"id": "steps", "kind": "box",
                "geometry": {"type": "box", "size": [6.0, 0.25, 0.6]},
                "repeat": {"count": 3, "step": [0.0, 0.25, 0.65]},
                "transform": {"position": [0.0, 0.125, 3.55]},
                "material": {"base_color": [0.62, 0.6, 0.57], "metallic": 0.0, "roughness": 0.8}}),
        ],
    )
}

fn scene_organic() -> Value {
    base_scene(
        "Organic — forest creature",
        [-3.0, 2.2, 5.6],
        [0.0, 1.7, 0.0],
        36.0,
        studio(),
        vec![
            json!({"id": "torso", "kind": "box",
                "geometry": {"type": "loft", "sections": [
                    {"position": [0.0, 0.0, 0.0], "radii": [0.45, 0.32], "sides": 24},
                    {"position": [0.0, 0.0, 0.75], "radii": [0.72, 0.46], "sides": 24},
                    {"position": [0.0, 0.0, 1.55], "radii": [0.55, 0.36], "sides": 24},
                    {"position": [0.0, 0.0, 2.05], "radii": [0.3, 0.22], "sides": 24}
                ]},
                "transform": {"position": [0.0, 0.55, 0.0], "rotation": [-90.0, 0.0, 0.0]},
                "material": {"base_color": [0.16, 0.5, 0.42], "metallic": 0.05, "roughness": 0.72}}),
            json!({"id": "head", "kind": "sphere",
                "geometry": {"type": "sphere", "radius": 0.46, "rings": 28, "sectors": 36},
                "transform": {"position": [0.0, 2.98, 0.08], "scale": [1.0, 0.92, 1.08]},
                "material": {"base_color": [0.2, 0.58, 0.48], "metallic": 0.05, "roughness": 0.66}}),
            json!({"id": "eyes", "kind": "sphere",
                "geometry": {"type": "sphere", "radius": 0.11, "rings": 14, "sectors": 20},
                "repeat": {"count": 2, "step": [0.22, 0.0, 0.0]},
                "transform": {"position": [-0.11, 3.06, 0.46]},
                "material": {"base_color": [0.03, 0.03, 0.04], "metallic": 0.2, "roughness": 0.12}}),
            json!({"id": "arms", "kind": "box",
                "geometry": {"type": "capsule", "radius": 0.14, "height": 0.85, "segments": 20, "rings": 8},
                "repeat": {"count": 2, "step": [1.15, 0.0, 0.0]},
                "transform": {"position": [-0.58, 1.75, 0.0], "rotation": [0.0, 0.0, 24.0]},
                "material": {"base_color": [0.16, 0.5, 0.42], "metallic": 0.05, "roughness": 0.72}}),
            json!({"id": "legs", "kind": "box",
                "geometry": {"type": "capsule", "radius": 0.17, "height": 0.95, "segments": 20, "rings": 8},
                "repeat": {"count": 2, "step": [0.52, 0.0, 0.0]},
                "transform": {"position": [-0.26, 0.55, 0.0]},
                "material": {"base_color": [0.14, 0.44, 0.37], "metallic": 0.05, "roughness": 0.75}}),
            json!({"id": "tail", "kind": "box",
                "geometry": {"type": "sweep", "path": [[0.0, 0.75, -0.25], [0.0, 0.35, -0.9], [0.4, 0.12, -1.45], [1.0, 0.22, -1.7]], "radius": 0.12, "sides": 16},
                "material": {"base_color": [0.2, 0.56, 0.46], "metallic": 0.05, "roughness": 0.7}}),
        ],
    )
}

fn scene_environment() -> Value {
    let side = 44usize;
    let mut vertices = Vec::with_capacity(side * side);
    let mut indices = Vec::with_capacity((side - 1) * (side - 1) * 6);
    for z in 0..side {
        for x in 0..side {
            let fx = (x as f32 - side as f32 * 0.5) * 0.55;
            let fz = (z as f32 - side as f32 * 0.5) * 0.55;
            let y = (fx * 0.15).sin() * (fz * 0.15).cos() * 1.1 + (fx * 0.05).cos() * 0.4;
            vertices.push([fx, y, fz]);
        }
    }
    for z in 0..side - 1 {
        for x in 0..side - 1 {
            let i = (z * side + x) as u32;
            let b = i + 1;
            let c = i + side as u32;
            let d = c + 1;
            indices.extend([i, b, d, i, d, c]);
        }
    }
    base_scene(
        "Environment — hills and water",
        [0.0, 9.0, 27.0],
        [0.0, 0.5, -3.0],
        44.0,
        json!({
            "sky_top": [0.12, 0.3, 0.7],
            "sky_horizon": [0.9, 0.72, 0.5],
            "ground_color": [0.12, 0.16, 0.1],
            "sun_direction": [-0.3, 0.45, -0.85],
            "sun_color": [1.0, 0.8, 0.55],
            "sun_intensity": 5.0,
            "ambient_intensity": 0.45,
            "fog_color": [0.72, 0.62, 0.55],
            "fog_density": 0.008,
            "exposure": 1.05
        }),
        vec![
            json!({"id": "terrain", "kind": "box",
                "geometry": {"type": "mesh", "vertices": vertices, "indices": indices},
                "material": {"base_color": [0.16, 0.32, 0.14], "metallic": 0.0, "roughness": 0.92}}),
            json!({"id": "water", "kind": "box",
                "geometry": {"type": "box", "size": [90.0, 0.05, 90.0]},
                "transform": {"position": [0.0, -1.0, 0.0]},
                "material": {"base_color": [0.05, 0.22, 0.32], "alpha": 0.72, "alpha_mode": "blend", "metallic": 0.45, "roughness": 0.08}}),
            json!({"id": "trees", "kind": "tree",
                "repeat": {"count": 18, "step": [3.4, 0.0, 0.0]},
                "transform": {"position": [-28.0, 0.8, 2.0]},
                "color": [0.12, 0.3, 0.12]}),
            json!({"id": "rocks", "kind": "sphere",
                "geometry": {"type": "sphere", "radius": 0.6, "rings": 12, "sectors": 16},
                "repeat": {"count": 7, "step": [2.6, 0.0, 0.0]},
                "transform": {"position": [-8.0, 1.0, 4.5], "scale": [1.3, 0.8, 1.0]},
                "material": {"base_color": [0.36, 0.36, 0.34], "metallic": 0.0, "roughness": 0.9}}),
            json!({"id": "mountains", "kind": "mountain",
                "repeat": {"count": 4, "step": [46.0, 0.0, -18.0]},
                "transform": {"position": [-70.0, -0.5, -52.0]},
                "params": {"radius": 30.0, "height": 26.0},
                "color": [0.22, 0.26, 0.32]}),
        ],
    )
}

#[test]
fn scene3d_showcase_scenes_render_real_frames() {
    let Ok(out_dir) = std::env::var("OR_SCENE3D_SHOWCASE") else {
        return;
    };
    std::fs::create_dir_all(&out_dir).expect("showcase out dir");
    let (device, _paint) = support::device().expect("render device");
    let scenes = [
        ("technical", scene_technical()),
        ("product", scene_product()),
        ("architecture", scene_architecture()),
        ("organic", scene_organic()),
        ("environment", scene_environment()),
    ];
    for (name, scene) in scenes {
        let text = serde_json::to_string(&scene).unwrap();
        let stats = or_render::scene3d_stats(&text, None).expect("stats");
        let started = std::time::Instant::now();
        let pixels = device
            .render_scene3d(&text, 0.0, 640, 360, None)
            .unwrap_or_else(|error| panic!("{name} render failed: {error}"));
        let render_ms = started.elapsed().as_secs_f64() * 1000.0;
        let png = or_render::encode_png(640, 360, &pixels).expect("png");
        let path = std::path::Path::new(&out_dir).join(format!("{name}.png"));
        std::fs::write(&path, png).expect("write showcase");
        // A scene that renders one flat colour is not a scene.
        let mut min = 255u8;
        let mut max = 0u8;
        for chunk in pixels.as_chunks::<4>().0.iter().step_by(37) {
            let luma =
                ((u16::from(chunk[0]) + u16::from(chunk[1]) + u16::from(chunk[2])) / 3) as u8;
            min = min.min(luma);
            max = max.max(luma);
        }
        assert!(
            max.saturating_sub(min) > 20,
            "{name} rendered a flat frame (range {min}..{max})"
        );
        assert!(
            stats["triangles"].as_u64().unwrap_or(0) > 100,
            "{name} has no meaningful geometry: {stats}"
        );
        println!(
            "SHOWCASE {name} meshes={} triangles={} render_ms={render_ms:.1}",
            stats["meshes"], stats["triangles"]
        );
    }
}
