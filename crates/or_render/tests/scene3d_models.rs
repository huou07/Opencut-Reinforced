mod support;

use serde_json::json;

fn write_png(path: &std::path::Path, rgba: [u8; 4]) {
    image::save_buffer(path, &rgba, 1, 1, image::ColorType::Rgba8).unwrap();
}

fn quad_gltf(
    dir: &std::path::Path,
    material: serde_json::Value,
    animated: bool,
    reverse_winding: bool,
) -> std::path::PathBuf {
    let positions = [
        [-0.5f32, -0.5, 0.0],
        [0.5, -0.5, 0.0],
        [0.5, 0.5, 0.0],
        [-0.5, 0.5, 0.0],
    ];
    let normals = [[0.0f32, 0.0, 1.0]; 4];
    let uvs = [[0.0f32, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let indices: [u16; 6] = if reverse_winding {
        [0, 2, 1, 0, 3, 2]
    } else {
        [0, 1, 2, 0, 2, 3]
    };
    let times = [0.0f32, 1.0];
    let translations = [[-1.2f32, 0.0, 0.0], [1.2, 0.0, 0.0]];
    let mut bin = Vec::new();
    let mut offset = |bytes: &[u8]| -> (usize, usize) {
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        let start = bin.len();
        bin.extend_from_slice(bytes);
        (start, bytes.len())
    };
    let flat_f32 = |values: &[[f32; 3]]| -> Vec<u8> {
        let mut out = Vec::new();
        for value in values {
            for component in value {
                out.extend_from_slice(&component.to_le_bytes());
            }
        }
        out
    };
    let pos_bytes = flat_f32(&positions);
    let (pos_off, pos_len) = offset(&pos_bytes);
    let (nrm_off, nrm_len) = offset(&flat_f32(&normals));
    let mut uv_bytes = Vec::new();
    for uv in uvs {
        for c in uv {
            uv_bytes.extend_from_slice(&c.to_le_bytes());
        }
    }
    let (uv_off, uv_len) = offset(&uv_bytes);
    let mut idx_bytes = Vec::new();
    for index in indices {
        idx_bytes.extend_from_slice(&index.to_le_bytes());
    }
    let (idx_off, idx_len) = offset(&idx_bytes);
    let anim = if animated {
        let mut t_bytes = Vec::new();
        for t in times {
            t_bytes.extend_from_slice(&t.to_le_bytes());
        }
        let (t_off, t_len) = offset(&t_bytes);
        let (tr_off, tr_len) = offset(&flat_f32(&translations));
        json!({
            "accessors": [
                {"bufferView": 4, "componentType": 5126, "count": 2, "type": "SCALAR"},
                {"bufferView": 5, "componentType": 5126, "count": 2, "type": "VEC3"}
            ],
            "bufferViews": [
                {"buffer": 0, "byteOffset": t_off, "byteLength": t_len},
                {"buffer": 0, "byteOffset": tr_off, "byteLength": tr_len}
            ],
            "animations": [{
                "samplers": [{"input": 0, "output": 1, "interpolation": "LINEAR"}],
                "channels": [{"sampler": 0, "target": {"node": 0, "path": "translation"}}]
            }]
        })
    } else {
        json!({})
    };
    std::fs::write(dir.join("mesh.bin"), &bin).unwrap();
    let mut document = json!({
        "asset": {"version": "2.0"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0}],
        "meshes": [{"primitives": [{
            "attributes": {"POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2},
            "indices": 3,
            "material": 0
        }]}],
        "materials": [material],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 4, "type": "VEC3", "min": [-0.5,-0.5,0], "max": [0.5,0.5,0]},
            {"bufferView": 1, "componentType": 5126, "count": 4, "type": "VEC3"},
            {"bufferView": 2, "componentType": 5126, "count": 4, "type": "VEC2"},
            {"bufferView": 3, "componentType": 5123, "count": 6, "type": "SCALAR"}
        ],
        "bufferViews": [
            {"buffer": 0, "byteOffset": pos_off, "byteLength": pos_len},
            {"buffer": 0, "byteOffset": nrm_off, "byteLength": nrm_len},
            {"buffer": 0, "byteOffset": uv_off, "byteLength": uv_len},
            {"buffer": 0, "byteOffset": idx_off, "byteLength": idx_len}
        ],
        "buffers": [{"uri": "mesh.bin", "byteLength": bin.len()}]
    });
    if animated {
        document["accessors"]
            .as_array_mut()
            .unwrap()
            .extend(anim["accessors"].as_array().unwrap().iter().cloned());
        for view in anim["bufferViews"].as_array().unwrap() {
            document["bufferViews"]
                .as_array_mut()
                .unwrap()
                .push(view.clone());
        }
        let mut animations = anim["animations"].clone();
        animations[0]["samplers"][0]["input"] = json!(4);
        animations[0]["samplers"][0]["output"] = json!(5);
        document["animations"] = animations;
    }
    let path = dir.join("quad.gltf");
    std::fs::write(&path, serde_json::to_string_pretty(&document).unwrap()).unwrap();
    path
}

fn neutral_scene() -> String {
    json!({
        "format": "or.scene3d/1",
        "name": "neutral",
        "width": 64,
        "height": 64,
        "fps": 30,
        "duration_ms": 3000,
        "environment": {
            "sky_top": [0.02, 0.02, 0.08],
            "sky_horizon": [0.02, 0.02, 0.08],
            "ground_color": [0.02, 0.02, 0.08],
            "sun_direction": [0.0, 0.0, 1.0],
            "sun_color": [1.0, 1.0, 1.0],
            "sun_intensity": 2.0,
            "ambient_intensity": 1.0,
            "fog_color": [0.0, 0.0, 0.0],
            "fog_density": 0.0,
            "exposure": 1.0
        },
        "camera": {
            "fov_degrees": 40.0,
            "near": 0.1,
            "far": 100.0,
            "keyframes": [{
                "at_ms": 0,
                "position": [0.0, 0.0, 4.0],
                "target": [0.0, 0.0, 0.0],
                "fov_degrees": 40.0
            }]
        },
        "objects": [{
            "id": "quad",
            "kind": "model",
            "model": "quad.gltf",
            "transform": {"position": [0.0, 0.0, 0.0], "rotation": [0.0, 0.0, 0.0], "scale": [1.0, 1.0, 1.0]}
        }]
    })
    .to_string()
}

fn pixel(pixels: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let index = ((y * width + x) * 4) as usize;
    [
        pixels[index],
        pixels[index + 1],
        pixels[index + 2],
        pixels[index + 3],
    ]
}

#[test]
fn textured_gltf_renders_its_actual_texture_color() {
    let (device, _paint) = support::device().expect("render device");
    let scratch = or_scratch::Scratch::new("scene3d-texture");
    let dir = scratch.path();
    write_png(&dir.join("red.png"), [255, 0, 0, 255]);
    quad_gltf(
        dir,
        json!({
            "pbrMetallicRoughness": {
                "baseColorFactor": [1.0, 1.0, 1.0, 1.0],
                "baseColorTexture": {"index": 0},
                "metallicFactor": 0.0,
                "roughnessFactor": 1.0
            },
            "extensions": {"KHR_materials_unlit": {}}
        }),
        false,
        false,
    );
    // Link the texture into the glTF material JSON.
    let path = dir.join("quad.gltf");
    let mut document: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    document["textures"] = json!([{"source": 0}]);
    document["images"] = json!([{"uri": "red.png"}]);
    std::fs::write(&path, serde_json::to_string_pretty(&document).unwrap()).unwrap();
    let pixels = device
        .render_scene3d(&neutral_scene(), 0.0, 64, 64, Some(dir))
        .expect("renders");
    let center = pixel(&pixels, 64, 32, 32);
    assert!(
        center[0] > 150 && center[1] < 60 && center[2] < 60,
        "textured quad should be red, got {center:?}"
    );
}

#[test]
fn double_sided_material_is_visible_from_both_sides() {
    let (device, _paint) = support::device().expect("render device");
    let rendered = |double_sided: bool| {
        let scratch = or_scratch::Scratch::new("scene3d-sided");
        let dir = scratch.path();
        quad_gltf(
            dir,
            json!({
                "pbrMetallicRoughness": {
                    "baseColorFactor": [0.0, 1.0, 0.0, 1.0],
                    "metallicFactor": 0.0,
                    "roughnessFactor": 1.0
                },
                "doubleSided": double_sided,
                "extensions": {"KHR_materials_unlit": {}}
            }),
            false,
            true,
        );
        device
            .render_scene3d(&neutral_scene(), 0.0, 64, 64, Some(dir))
            .expect("renders")
    };
    let culled = pixel(&rendered(false), 64, 32, 32);
    let kept = pixel(&rendered(true), 64, 32, 32);
    assert!(
        kept[1] > 150 && kept[0] < 80,
        "double sided should show green: {kept:?}"
    );
    assert!(
        culled[1] < 80 && culled[0] < 80,
        "back face should be culled when not double sided: {culled:?}"
    );
}

#[test]
fn animated_gltf_renders_different_frames_at_different_times() {
    let (device, _paint) = support::device().expect("render device");
    let scratch = or_scratch::Scratch::new("scene3d-anim");
    let dir = scratch.path();
    quad_gltf(
        dir,
        json!({
            "pbrMetallicRoughness": {
                "baseColorFactor": [1.0, 0.0, 0.0, 1.0],
                "metallicFactor": 0.0,
                "roughnessFactor": 1.0
            },
            "extensions": {"KHR_materials_unlit": {}}
        }),
        true,
        false,
    );
    let scene = neutral_scene();
    let start = device
        .render_scene3d(&scene, 0.0, 64, 64, Some(dir))
        .unwrap();
    let end = device
        .render_scene3d(&scene, 1.0, 64, 64, Some(dir))
        .unwrap();
    let left_start = pixel(&start, 64, 6, 32);
    let right_start = pixel(&start, 64, 58, 32);
    let left_end = pixel(&end, 64, 6, 32);
    let right_end = pixel(&end, 64, 58, 32);
    assert!(
        left_start[0] > 150 && right_start[0] < 100,
        "at t=0 the quad should be on the left: left {left_start:?} right {right_start:?}"
    );
    assert!(
        right_end[0] > 150 && left_end[0] < 100,
        "at t=1 the quad should be on the right: left {left_end:?} right {right_end:?}"
    );
}

#[test]
fn gltf_line_and_point_primitives_are_rendered() {
    let scratch = or_scratch::Scratch::new("gltf-line-render");
    let dir = scratch.path();
    let positions = [
        [0.0f32, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 0.0],
    ];
    let mut bin = Vec::new();
    for p in positions {
        for value in p {
            bin.extend_from_slice(&value.to_le_bytes());
        }
    }
    for index in [0u16, 1, 2, 3] {
        bin.extend_from_slice(&index.to_le_bytes());
    }
    std::fs::write(dir.join("lines.bin"), &bin).unwrap();
    let gltf = json!({
        "asset": {"version": "2.0"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0}],
        "meshes": [{"primitives": [
            {"attributes": {"POSITION": 0}, "indices": 1, "mode": 1},
            {"attributes": {"POSITION": 0}, "mode": 0}
        ]}],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 4, "type": "VEC3"},
            {"bufferView": 1, "componentType": 5123, "count": 4, "type": "SCALAR"}
        ],
        "bufferViews": [
            {"buffer": 0, "byteOffset": 0, "byteLength": 48},
            {"buffer": 0, "byteOffset": 48, "byteLength": 8}
        ],
        "buffers": [{"uri": "lines.bin", "byteLength": 56}]
    });
    std::fs::write(dir.join("lines.gltf"), gltf.to_string()).unwrap();
    let scene = json!({
        "format": "or.scene3d/1",
        "name": "lines",
        "width": 128,
        "height": 128,
        "fps": 30,
        "duration_ms": 1000,
        "environment": {
            "sky_top": [0.0, 0.0, 0.0],
            "sky_horizon": [0.0, 0.0, 0.0],
            "ground_color": [0.0, 0.0, 0.0],
            "sun_direction": [0.0, 0.0, 1.0],
            "sun_color": [1.0, 1.0, 1.0],
            "sun_intensity": 3.0,
            "ambient_intensity": 1.0,
            "fog_color": [0.0, 0.0, 0.0],
            "fog_density": 0.0,
            "exposure": 1.0
        },
        "camera": {
            "fov_degrees": 40.0,
            "near": 0.1,
            "far": 100.0,
            "keyframes": [{
                "at_ms": 0,
                "position": [0.5, 0.5, 3.0],
                "target": [0.5, 0.5, 0.0]
            }]
        },
        "objects": [{
            "id": "lines",
            "kind": "model",
            "model": "lines.gltf",
            "transform": {"position": [0.0, 0.0, 0.0]}
        }]
    });
    let (device, _paint) = support::device().expect("render device");
    let pixels = device
        .render_scene3d(&scene.to_string(), 0.0, 128, 128, Some(dir))
        .expect("line and point primitives should render");
    let lit = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0] > 20)
        .count();
    assert!(lit > 30, "expected visible line/point pixels, got {lit}");
}

#[test]
fn web_low_msaa_renders_the_3d_scene_instead_of_a_black_resolve_texture() {
    let (device, _paint) = support::device().expect("render device");
    let scratch = or_scratch::Scratch::new("scene3d-low-msaa");
    let dir = scratch.path();
    quad_gltf(
        dir,
        json!({
            "pbrMetallicRoughness": {
                "baseColorFactor": [0.0, 1.0, 0.0, 1.0],
                "metallicFactor": 0.0,
                "roughnessFactor": 1.0
            },
            "extensions": {"KHR_materials_unlit": {}}
        }),
        false,
        false,
    );
    let scene = neutral_scene();
    let low = device
        .render_scene3d_with_samples(&scene, 0.0, 64, 64, Some(dir), 1)
        .expect("1x render");
    let high = device
        .render_scene3d_with_samples(&scene, 0.0, 64, 64, Some(dir), 4)
        .expect("4x render");
    let low_center = pixel(&low, 64, 32, 32);
    let high_center = pixel(&high, 64, 32, 32);
    assert!(
        low_center[1] > 150 && low_center[0] < 80 && low_center[2] < 80,
        "Web 1x MSAA should still draw the green quad, got {low_center:?}"
    );
    assert!(
        high_center[1] > 150,
        "4x reference should draw the green quad, got {high_center:?}"
    );
    let low_luma: u32 = low
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]))
        .sum();
    let high_luma: u32 = high
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]))
        .sum();
    assert!(
        low_luma > 64 * 64 * 3,
        "1x frame was effectively black (total luma {low_luma}, 4x {high_luma})"
    );
}
