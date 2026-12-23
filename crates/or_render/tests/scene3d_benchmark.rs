mod support;

use serde_json::{Value, json};

fn rss_kilobytes() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status.lines().find_map(|line| {
        line.strip_prefix("VmRSS:")
            .and_then(|rest| rest.split_whitespace().next())
            .and_then(|value| value.parse().ok())
    })
}

fn build_scene(dir: &std::path::Path) -> (String, usize) {
    let mut document: Value =
        serde_json::from_str(&or_core::sunset_drive_preset().to_json()).unwrap();
    // Make the procedural part static so the benchmark measures the cached
    // warm path; motion samples are the separate animation lane.
    if let Some(objects) = document.get_mut("objects").and_then(Value::as_array_mut) {
        for object in objects {
            object["motion"] = Value::Null;
        }
    }

    // A 10k-vertex terrain mesh.
    let side = 100usize;
    let mut vertices = Vec::with_capacity(side * side);
    let mut indices = Vec::with_capacity((side - 1) * (side - 1) * 6);
    for z in 0..side {
        for x in 0..side {
            let fx = (x as f32 - side as f32 * 0.5) * 0.6;
            let fz = (z as f32 - side as f32 * 0.5) * 0.6;
            let y = (fx * 0.18).sin() * (fz * 0.18).cos() * 0.8;
            vertices.push([fx, y, fz]);
        }
    }
    for z in 0..side - 1 {
        for x in 0..side - 1 {
            let i = (z * side + x) as u32;
            let a = i;
            let b = i + 1;
            let c = i + side as u32;
            let d = c + 1;
            indices.extend([a, b, d, a, d, c]);
        }
    }

    if let Some(objects) = document.get_mut("objects").and_then(Value::as_array_mut) {
        objects.push(json!({
            "id": "terrain",
            "kind": "box",
            "geometry": {"type": "mesh", "vertices": vertices, "indices": indices},
            "transform": {"position": [0.0, -1.0, 8.0], "rotation": [0.0, 0.0, 0.0], "scale": [1.0, 1.0, 1.0]},
            "material": {"base_color": [0.15, 0.32, 0.18], "metallic": 0.0, "roughness": 0.85}
        }));
    }
    let mut showcase = vec![
        json!({
            "id": "lathe-vase",
            "kind": "box",
            "geometry": {"type": "lathe", "profile": [[0.4,0.0],[0.7,0.3],[0.55,1.2],[0.75,1.8],[0.5,2.4]], "segments": 48},
            "transform": {"position": [-3.0, 0.0, 2.0], "rotation": [0.0, 0.0, 0.0], "scale": [1.0, 1.0, 1.0]},
            "material": {"base_color": [0.75, 0.35, 0.12], "metallic": 0.2, "roughness": 0.35}
        }),
        json!({
            "id": "extruded-plate",
            "kind": "box",
            "geometry": {"type": "extrude", "profile": [[0.0,0.0],[2.0,0.0],[2.0,0.6],[1.3,1.2],[0.7,1.2],[0.0,0.6]], "depth": 0.4, "bevel": 0.05},
            "transform": {"position": [3.0, 0.2, 1.0], "rotation": [0.0, 35.0, 0.0], "scale": [1.0, 1.0, 1.0]},
            "material": {"base_color": [0.15, 0.45, 0.75], "metallic": 0.85, "roughness": 0.25}
        }),
        json!({
            "id": "instanced-columns",
            "kind": "box",
            "geometry": {"type": "box", "size": [0.4, 2.0, 0.4]},
            "repeat": {"count": 200, "step": [0.7, 0.0, 0.0]},
            "transform": {"position": [-40.0, 0.0, -6.0], "rotation": [0.0, 0.0, 0.0], "scale": [1.0, 1.0, 1.0]},
            "material": {"base_color": [0.55, 0.55, 0.58], "metallic": 0.1, "roughness": 0.6}
        }),
        json!({
            "id": "swept-railing",
            "kind": "box",
            "geometry": {"type": "sweep", "path": [[0.0,0.2,0.0],[2.0,0.6,0.4],[4.0,0.3,0.0],[6.0,0.8,-0.4]], "radius": 0.08, "sides": 12},
            "transform": {"position": [-6.0, 1.0, 3.0], "rotation": [0.0, 0.0, 0.0], "scale": [1.0, 1.0, 1.0]},
            "material": {"base_color": [0.7, 0.7, 0.72], "metallic": 0.9, "roughness": 0.2}
        }),
        json!({
            "id": "glass-pane",
            "kind": "box",
            "geometry": {"type": "box", "size": [2.0, 2.0, 0.05]},
            "transform": {"position": [1.0, 2.5, 4.0], "rotation": [0.0, 0.0, 0.0], "scale": [1.0, 1.0, 1.0]},
            "material": {"base_color": [0.3, 0.6, 0.8], "alpha": 0.45, "alpha_mode": "blend", "roughness": 0.05, "metallic": 0.1}
        }),
    ];
    if let Some(objects) = document.get_mut("objects").and_then(Value::as_array_mut) {
        objects.append(&mut showcase);
    }

    // A textured material for the model object.
    let texture_path = dir.join("terrain.png");
    let mut pixels = Vec::with_capacity(16 * 16 * 4);
    for y in 0..16u8 {
        for x in 0..16u8 {
            pixels.extend([x * 16, y * 16, 80, 255]);
        }
    }
    image::save_buffer(&texture_path, &pixels, 16, 16, image::ColorType::Rgba8).unwrap();
    let model_path = dir.join("cube.gltf");
    std::fs::copy(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scripts/gltf-render/or-cube.gltf"),
        &model_path,
    )
    .unwrap();
    if let Some(objects) = document.get_mut("objects").and_then(Value::as_array_mut) {
        objects.push(json!({
            "id": "imported-cube",
            "kind": "model",
            "model": "cube.gltf",
            "transform": {"position": [5.0, 1.0, 3.0], "rotation": [0.0, 25.0, 0.0], "scale": [1.5, 1.5, 1.5]},
            "material": {
                "base_color": [0.9, 0.9, 0.9],
                "base_color_texture": "terrain.png",
                "emissive_texture": "terrain.png",
                "emissive": [0.05, 0.05, 0.05],
                "metallic": 0.4,
                "roughness": 0.4
            }
        }));
    }
    let triangle_count = indices_len(&document);
    (serde_json::to_string(&document).unwrap(), triangle_count)
}

fn indices_len(_document: &Value) -> usize {
    0
}

fn measure(
    device: &or_render::RenderDevice,
    scene: &str,
    dir: &std::path::Path,
    width: u32,
    height: u32,
) -> Value {
    let stats = or_render::scene3d_stats(scene, Some(dir)).unwrap_or(Value::Null);
    let cold_started = std::time::Instant::now();
    device
        .render_scene3d(scene, 0.0, width, height, Some(dir))
        .expect("cold render");
    let cold_ms = cold_started.elapsed().as_secs_f64() * 1000.0;

    let mut samples = Vec::new();
    for index in 0..24 {
        let time = 0.5 + index as f64 * 0.1;
        let started = std::time::Instant::now();
        device
            .render_scene3d(scene, time, width, height, Some(dir))
            .expect("warm render");
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median_ms = samples[samples.len() / 2];
    let average_ms = samples.iter().sum::<f64>() / samples.len() as f64;
    json!({
        "width": width,
        "height": height,
        "stats": stats,
        "cold_render_ms": cold_ms,
        "warm_median_ms": median_ms,
        "warm_average_ms": average_ms,
        "warm_fps": 1000.0 / median_ms.max(0.001),
        "draw_calls_main_pass": stats.get("meshes").and_then(Value::as_u64).unwrap_or(0),
    })
}

#[test]
fn scene3d_benchmark_reports_real_numbers() {
    if std::env::var("OR_SCENE3D_BENCH").is_err() {
        return;
    }
    let (device, _paint) = support::device().expect("render device");
    let scratch = or_scratch::Scratch::new("scene3d-bench");
    let dir = scratch.path();
    let (scene, _) = build_scene(dir);
    let scene_bytes = scene.len();
    let adapter = device.adapter_info();

    let rss_before = rss_kilobytes();
    let inspect_started = std::time::Instant::now();
    let model = or_render::inspect_scene3d_model(&dir.join("cube.gltf")).unwrap();
    let model_inspect_ms = inspect_started.elapsed().as_secs_f64() * 1000.0;

    let hd = measure(device, &scene, dir, 1280, 720);
    let fhd = measure(device, &scene, dir, 1920, 1080);
    let rss_after = rss_kilobytes();

    let report = json!({
        "adapter": {
            "name": adapter.name(),
            "backend": adapter.backend_name(),
            "device_type": adapter.device_type_name(),
            "driver": adapter.driver(),
        },
        "scene_bytes": scene_bytes,
        "model_inspect_ms": model_inspect_ms,
        "model_meshes": model["meshes"],
        "rss_before_kb": rss_before,
        "rss_after_kb": rss_after,
        "720p": hd,
        "1080p": fhd,
    });
    println!("SCENE3D_BENCH {}", serde_json::to_string(&report).unwrap());
}
