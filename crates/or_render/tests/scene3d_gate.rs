mod support;

use or_core::sunset_drive_preset;

fn write_png(path: &str, width: u32, height: u32, pixels: &[u8]) {
    let mut file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(&mut file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(pixels).unwrap();
}

#[test]
fn scene3d_hero_quality_gate_frames() {
    let Ok(out_dir) = std::env::var("OR_SCENE3D_OUT") else {
        return;
    };
    std::fs::create_dir_all(&out_dir).expect("out dir");
    let (device, _paint) = support::device().expect("render device");
    let scene = sunset_drive_preset().to_json();
    for (label, seconds) in [("start", 0.0_f64), ("mid", 4.0), ("end", 7.9)] {
        let started = std::time::Instant::now();
        let pixels = device
            .render_scene3d(&scene, seconds, 1280, 720, None)
            .expect("scene renders");
        eprintln!("procedural {label} in {:?}", started.elapsed());
        write_png(
            &format!("{out_dir}/scene3d-{label}.png"),
            1280,
            720,
            &pixels,
        );
    }
    if let Ok(model_dir) = std::env::var("OR_SCENE3D_MODEL_DIR") {
        let mut value: serde_json::Value = serde_json::from_str(&scene).unwrap();
        let car = &mut value["objects"][1];
        car["kind"] = serde_json::Value::String("model".to_owned());
        car["model"] = serde_json::Value::String("sports-car-cc0.glb".to_owned());
        car["color"] = serde_json::json!([0.78, 0.03, 0.035]);
        car["metallic"] = serde_json::json!(0.7);
        car["roughness"] = serde_json::json!(0.28);
        car["transform"]["position"] = serde_json::json!([1.6, 0.78, 0.0]);
        car["transform"]["scale"] = serde_json::json!([1.85, 1.85, 1.85]);
        car["transform"]["rotation"] = serde_json::json!([0.0, 180.0, 0.0]);
        let model_scene = serde_json::to_string(&value).unwrap();
        for (label, seconds) in [("start", 0.0_f64), ("mid", 4.0), ("end", 7.9)] {
            let started = std::time::Instant::now();
            let pixels = device
                .render_scene3d(
                    &model_scene,
                    seconds,
                    1280,
                    720,
                    Some(std::path::Path::new(&model_dir)),
                )
                .expect("model scene renders");
            eprintln!("model {label} in {:?}", started.elapsed());
            write_png(
                &format!("{out_dir}/scene3d-model-{label}.png"),
                1280,
                720,
                &pixels,
            );
        }
    }
}
