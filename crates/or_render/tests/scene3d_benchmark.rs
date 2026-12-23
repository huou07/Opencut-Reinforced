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

fn read_proc_cpu_ticks() -> Option<u64> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let closing = stat.rfind(')')?;
    let rest: Vec<&str> = stat[closing + 1..].split_whitespace().collect();
    let utime: u64 = rest.get(11)?.parse().ok()?;
    let stime: u64 = rest.get(12)?.parse().ok()?;
    Some(utime + stime)
}

fn gpu_busy_percent() -> Option<u32> {
    let entries = std::fs::read_dir("/sys/class/drm").ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("card") || name.contains('-') {
            continue;
        }
        let path = entry.path().join("device/gpu_busy_percent");
        if let Ok(text) = std::fs::read_to_string(path)
            && let Ok(value) = text.trim().parse::<u32>()
        {
            return Some(value);
        }
    }
    None
}

fn percentile(sorted: &[f64], fraction: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let index = ((sorted.len() - 1) as f64 * fraction).round() as usize;
    sorted[index.min(sorted.len() - 1)]
}

fn frame_json(stats: Option<or_render::Scene3dFrameStats>) -> Value {
    match stats {
        Some(stats) => json!({
            "main_draw_calls": stats.main_draw_calls,
            "shadow_draw_calls": stats.shadow_draw_calls,
            "total_draw_calls": stats.main_draw_calls + stats.shadow_draw_calls,
            "meshes_total": stats.meshes_total,
            "meshes_culled": stats.meshes_culled,
            "instances_drawn": stats.instances_drawn,
            "primitives_drawn": stats.triangles_drawn,
            "primitives_total": stats.triangles_total,
        }),
        None => Value::Null,
    }
}

fn measure(
    device: &or_render::RenderDevice,
    scene: &str,
    dir: &std::path::Path,
    width: u32,
    height: u32,
    options: or_render::Scene3dOptions,
    samples_count: usize,
) -> Value {
    let stats = or_render::scene3d_stats(scene, Some(dir)).unwrap_or(Value::Null);
    let cold_started = std::time::Instant::now();
    device
        .render_scene3d_with_options(scene, 0.0, width, height, Some(dir), options)
        .expect("cold render");
    let cold_ms = cold_started.elapsed().as_secs_f64() * 1000.0;

    let cpu_before = read_proc_cpu_ticks();
    let wall_started = std::time::Instant::now();
    let mut samples = Vec::with_capacity(samples_count);
    for index in 0..samples_count {
        let time = 0.5 + index as f64 * 0.1;
        let started = std::time::Instant::now();
        device
            .render_scene3d_with_options(scene, time, width, height, Some(dir), options)
            .expect("warm render");
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    let wall_seconds = wall_started.elapsed().as_secs_f64();
    let cpu_after = read_proc_cpu_ticks();
    let cpu_percent = match (cpu_before, cpu_after) {
        (Some(before), Some(after)) => {
            let cpu_seconds = (after.saturating_sub(before) as f64) / 100.0;
            Some((cpu_seconds / wall_seconds.max(1e-6)) * 100.0)
        }
        _ => None,
    };
    let load_stats = or_render::scene3d_last_frame_stats();
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median_ms = percentile(&samples, 0.50);
    let p95_ms = percentile(&samples, 0.95);
    let p99_ms = percentile(&samples, 0.99);
    let average_ms = samples.iter().sum::<f64>() / samples.len().max(1) as f64;
    json!({
        "width": width,
        "height": height,
        "stats": stats,
        "cold_render_ms": cold_ms,
        "warm_median_ms": median_ms,
        "warm_p50_ms": median_ms,
        "warm_p95_ms": p95_ms,
        "warm_p99_ms": p99_ms,
        "warm_average_ms": average_ms,
        "warm_fps": 1000.0 / median_ms.max(0.001),
        "cpu_percent": cpu_percent,
        "rss_kb": rss_kilobytes(),
        "gpu_busy_percent": gpu_busy_percent(),
        "frame": frame_json(load_stats),
    })
}

fn build_stress_scene() -> String {
    let mut objects = Vec::new();
    for index in 0..96 {
        let x = (index % 12) as f32 * 1.1 - 6.0;
        let z = (index / 12) as f32 * 1.1 - 4.0;
        objects.push(json!({
            "id": format!("gallery-{index}"),
            "kind": "box",
            "geometry": {"type": "box", "size": [0.6, 0.6, 0.6]},
            "transform": {"position": [x, 0.0, z]},
            "material": {"base_color": [0.35, 0.55, 0.8], "metallic": 0.2, "roughness": 0.45}
        }));
    }
    objects.push(json!({
        "id": "far-sphere",
        "kind": "box",
        "geometry": {"type": "sphere", "radius": 1.0, "rings": 48, "sectors": 64},
        "transform": {"position": [0.0, 1.0, -55.0]},
        "material": {"base_color": [0.85, 0.5, 0.2], "metallic": 0.1, "roughness": 0.5}
    }));
    objects.push(json!({
        "id": "behind-camera",
        "kind": "box",
        "geometry": {"type": "box", "size": [0.5, 0.5, 0.5]},
        "transform": {"position": [0.0, 0.0, 20.0]},
        "material": {"base_color": [0.8, 0.2, 0.2], "metallic": 0.0, "roughness": 0.5}
    }));
    json!({
        "format": "or.scene3d/1",
        "name": "optimization stress",
        "width": 1280,
        "height": 720,
        "fps": 30,
        "duration_ms": 4000,
        "environment": {
            "sky_top": [0.03, 0.04, 0.08],
            "sky_horizon": [0.08, 0.09, 0.12],
            "ground_color": [0.04, 0.04, 0.05],
            "sun_direction": [0.4, 0.7, 0.6],
            "sun_color": [1.0, 0.95, 0.88],
            "sun_intensity": 4.0,
            "ambient_intensity": 0.6,
            "fog_color": [0.0, 0.0, 0.0],
            "fog_density": 0.0,
            "exposure": 1.0
        },
        "camera": {
            "fov_degrees": 45.0,
            "near": 0.1,
            "far": 500.0,
            "keyframes": [{
                "at_ms": 0,
                "position": [0.0, 6.0, 12.0],
                "target": [0.0, 0.0, -2.0]
            }]
        },
        "objects": objects
    })
    .to_string()
}

fn image_difference(a: &[u8], b: &[u8]) -> Value {
    let mut max = 0u32;
    let mut sum = 0f64;
    let mut different = 0u64;
    for (left, right) in a.iter().zip(b.iter()) {
        let difference = left.abs_diff(*right);
        if difference > 0 {
            different += 1;
        }
        max = max.max(u32::from(difference));
        sum += f64::from(difference);
    }
    json!({
        "max_channel_difference": max,
        "mean_channel_difference": sum / a.len().max(1) as f64,
        "different_channels": different,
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
    let rendering = if adapter
        .device_type_name()
        .to_ascii_lowercase()
        .contains("cpu")
        || adapter.name().to_ascii_lowercase().contains("llvmpipe")
    {
        "software"
    } else {
        "hardware"
    };

    let rss_before = rss_kilobytes();
    let inspect_started = std::time::Instant::now();
    let model = or_render::inspect_scene3d_model(&dir.join("cube.gltf")).unwrap();
    let model_inspect_ms = inspect_started.elapsed().as_secs_f64() * 1000.0;
    let load_started = std::time::Instant::now();
    let scene_stats = or_render::scene3d_stats(&scene, Some(dir)).unwrap_or(Value::Null);
    let scene_prepare_ms = load_started.elapsed().as_secs_f64() * 1000.0;

    let defaults = or_render::Scene3dOptions::default();
    let hd = measure(&device, &scene, dir, 1280, 720, defaults, 24);
    let fhd = measure(&device, &scene, dir, 1920, 1080, defaults, 24);

    let stress = build_stress_scene();
    let stress_default = measure(&device, &stress, dir, 1920, 1080, defaults, 16);
    let stress_no_instancing = measure(
        &device,
        &stress,
        dir,
        1920,
        1080,
        or_render::Scene3dOptions {
            instancing: false,
            ..defaults
        },
        16,
    );
    let stress_no_culling = measure(
        &device,
        &stress,
        dir,
        1920,
        1080,
        or_render::Scene3dOptions {
            frustum_culling: false,
            ..defaults
        },
        16,
    );
    let stress_no_lod = measure(
        &device,
        &stress,
        dir,
        1920,
        1080,
        or_render::Scene3dOptions {
            lod: false,
            ..defaults
        },
        16,
    );

    let parity_started = std::time::Instant::now();
    let reference = device
        .render_scene3d_with_options(&stress, 0.0, 320, 180, Some(dir), defaults)
        .expect("parity reference");
    let no_culling_image = device
        .render_scene3d_with_options(
            &stress,
            0.0,
            320,
            180,
            Some(dir),
            or_render::Scene3dOptions {
                frustum_culling: false,
                ..defaults
            },
        )
        .expect("culling parity");
    let no_instancing_image = device
        .render_scene3d_with_options(
            &stress,
            0.0,
            320,
            180,
            Some(dir),
            or_render::Scene3dOptions {
                instancing: false,
                ..defaults
            },
        )
        .expect("instancing parity");
    let no_lod_image = device
        .render_scene3d_with_options(
            &stress,
            0.0,
            320,
            180,
            Some(dir),
            or_render::Scene3dOptions {
                lod: false,
                ..defaults
            },
        )
        .expect("lod parity");
    let parity_ms = parity_started.elapsed().as_secs_f64() * 1000.0;
    let rss_after = rss_kilobytes();

    let report = json!({
        "adapter": {
            "name": adapter.name(),
            "backend": adapter.backend_name(),
            "device_type": adapter.device_type_name(),
            "driver": adapter.driver(),
            "rendering": rendering,
        },
        "scene_bytes": scene_bytes,
        "scene_prepare_ms": scene_prepare_ms,
        "scene_stats": scene_stats,
        "model_inspect_ms": model_inspect_ms,
        "model_meshes": model["meshes"],
        "rss_before_kb": rss_before,
        "rss_after_kb": rss_after,
        "720p": hd,
        "1080p": fhd,
        "optimization_stress": {
            "all_enabled": stress_default,
            "instancing_off": stress_no_instancing,
            "frustum_culling_off": stress_no_culling,
            "lod_off": stress_no_lod,
        },
        "parity_ms": parity_ms,
        "parity": {
            "culling_off": image_difference(&reference, &no_culling_image),
            "instancing_off": image_difference(&reference, &no_instancing_image),
            "lod_off": image_difference(&reference, &no_lod_image),
        }
    });
    println!("SCENE3D_BENCH {}", serde_json::to_string(&report).unwrap());
}
