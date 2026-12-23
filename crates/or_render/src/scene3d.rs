//! Native wgpu 3D scene renderer for OR.
//!
//! Renders an `or_core::Scene3dDocument` to tightly-packed RGBA at an exact
//! time. The same function serves preview frames and export compositing, so
//! viewport, desktop, web and export share one answer.
//!
//! Derived in spirit from Three.js's PBR / shadow / glTF scene semantics (MIT);
//! the implementation here is native WGSL/Rust.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use or_core::scene3d::{CameraPose, Scene3dDocument, SceneObject, SceneObjectKind};
use wgpu::util::DeviceExt;

use crate::scene3d_geometry::build_scene_geometry;
use crate::scene3d_import::{load_model_cached, load_texture_from_path, model_is_animated};
use crate::scene3d_types::*;
use crate::{RenderDevice, RenderError};

const SHADOW_SIZE: u32 = 2048;

fn mat4_rot_axis_deg(axis: [f32; 3], degrees: f32) -> Mat4 {
    let axis = Vec3(axis).normalized();
    let angle = degrees.to_radians();
    let (s, c) = angle.sin_cos();
    let t = 1.0 - c;
    let (x, y, z) = (axis.0[0], axis.0[1], axis.0[2]);
    [
        [t * x * x + c, t * x * y + s * z, t * x * z - s * y, 0.0],
        [t * x * y - s * z, t * y * y + c, t * y * z + s * x, 0.0],
        [t * x * z + s * y, t * y * z - s * x, t * z * z + c, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn base_rotation(rotation: [f32; 3]) -> Mat4 {
    mat4_mul(
        mat4_rot_z(rotation[2]),
        mat4_mul(mat4_rot_y(rotation[1]), mat4_rot_x(rotation[0])),
    )
}

/// Local matrix for an object at `time_s`, including its motion kind.
fn object_local_matrix(object: &SceneObject, time_s: f32) -> Mat4 {
    let mut position = object.transform.position;
    let mut rotation = object.transform.rotation;
    let mut scale = object.transform.scale;
    let mut extra_rotation: Option<Mat4> = None;
    if let Some(motion) = &object.motion {
        match motion.kind.as_str() {
            "spin" => {
                if motion.axis.iter().any(|v| *v != 0.0) {
                    let angle = motion.speed * time_s;
                    extra_rotation = Some(mat4_rot_axis_deg(motion.axis, angle.to_degrees()));
                }
            }
            "drive" => {
                let axis = Vec3(motion.axis).normalized();
                let offset = axis.mul(motion.speed * time_s);
                position[0] += offset.0[0];
                position[1] += offset.0[1];
                position[2] += offset.0[2];
            }
            "pulse" => {
                let factor = 1.0 + motion.distance * (motion.speed * time_s).sin();
                let factor = factor.max(0.01);
                scale = [scale[0] * factor, scale[1] * factor, scale[2] * factor];
            }
            "wave" => {
                let axis = if motion.axis.iter().any(|v| *v != 0.0) {
                    Vec3(motion.axis).normalized()
                } else {
                    Vec3::new(0.0, 1.0, 0.0)
                };
                let offset = axis.mul(motion.distance * (motion.speed * time_s).sin());
                position[0] += offset.0[0];
                position[1] += offset.0[1];
                position[2] += offset.0[2];
            }
            _ => {}
        }
    }
    let _ = &mut rotation;
    let t = mat4_translate(position[0], position[1], position[2]);
    let r = base_rotation(rotation);
    let s = mat4_scale(scale[0], scale[1], scale[2]);
    let inner = match extra_rotation {
        Some(extra) => mat4_mul(r, mat4_mul(extra, s)),
        None => mat4_mul(r, s),
    };
    mat4_mul(t, inner)
}

fn transform_mesh(mesh: &mut CpuMesh, world: Mat4) {
    for vertex in &mut mesh.vertices {
        let p = transform_point(
            world,
            Vec3::new(vertex.position[0], vertex.position[1], vertex.position[2]),
        );
        let n = transform_normal(
            world,
            Vec3::new(vertex.normal[0], vertex.normal[1], vertex.normal[2]),
        );
        vertex.position = p.0;
        vertex.normal = n.0;
    }
}

fn attach_textures(mesh: &mut CpuMesh, material: &or_core::SceneMaterial, base_dir: Option<&Path>) {
    let Some(dir) = base_dir else {
        return;
    };
    let load = |path: &Option<String>| -> Option<Arc<CpuTexture>> {
        let relative = path.as_deref()?;
        load_texture_from_path(&dir.join(relative)).ok()
    };
    if let Some(texture) = load(&material.base_color_texture) {
        mesh.base_texture = Some(texture);
    }
    if let Some(texture) = load(&material.metallic_roughness_texture) {
        mesh.orm_texture = Some(texture);
    }
    if let Some(texture) = load(&material.normal_texture) {
        mesh.normal_texture = Some(texture);
    }
    if let Some(texture) = load(&material.emissive_texture) {
        mesh.emissive_texture = Some(texture);
    }
}

fn override_model_material(mesh: &mut CpuMesh, object: &SceneObject, base_dir: Option<&Path>) {
    let Some(material) = &object.material else {
        return;
    };
    mesh.color = material.base_color;
    mesh.alpha = material.alpha;
    mesh.metallic = material.metallic;
    mesh.roughness = material.roughness;
    mesh.emissive = material.emissive;
    mesh.emissive_strength = material.emissive_strength;
    mesh.alpha_mode = BlendMode3d::from_scene(material.alpha_mode);
    mesh.alpha_cutoff = material.alpha_cutoff;
    mesh.double_sided = material.double_sided;
    mesh.unlit = material.unlit;
    mesh.normal_scale = material.normal_scale;
    mesh.uv_scale = material.uv_scale;
    attach_textures(mesh, material, base_dir);
}

fn push_scene_meshes(
    scene: &Scene3dDocument,
    time_ms: f64,
    base_dir: Option<&Path>,
) -> Result<Vec<CpuMesh>, String> {
    let mut all = Vec::new();
    let time_s = (time_ms / 1000.0) as f32;
    for object in &scene.objects {
        push_object(
            object,
            mat4_identity(),
            scene,
            time_s,
            base_dir,
            0,
            &mut all,
        )?;
    }
    Ok(all)
}

fn push_object(
    object: &SceneObject,
    parent: Mat4,
    scene: &Scene3dDocument,
    time_s: f32,
    base_dir: Option<&Path>,
    depth: usize,
    out: &mut Vec<CpuMesh>,
) -> Result<(), String> {
    if !object.visible || depth > or_core::MAX_SCENE3D_DEPTH + 1 {
        return Ok(());
    }
    let local = object_local_matrix(object, time_s);
    let instances: Vec<Mat4> = if let Some(repeat) = &object.repeat {
        (0..repeat.count)
            .map(|index| {
                let i = index as f32;
                let extra = mat4_mul(
                    mat4_translate(repeat.step[0] * i, repeat.step[1] * i, repeat.step[2] * i),
                    mat4_from_transform(
                        [0.0; 3],
                        [
                            repeat.rotate[0] * i,
                            repeat.rotate[1] * i,
                            repeat.rotate[2] * i,
                        ],
                        [1.0; 3],
                    ),
                );
                mat4_mul(parent, mat4_mul(local, extra))
            })
            .collect()
    } else {
        vec![mat4_mul(parent, local)]
    };
    for world in instances {
        build_instances(
            object,
            world,
            scene,
            time_s,
            time_ms_of(time_s),
            base_dir,
            depth,
            out,
        )?;
    }
    Ok(())
}

fn time_ms_of(time_s: f32) -> f64 {
    f64::from(time_s) * 1000.0
}

#[allow(clippy::too_many_arguments)]
fn build_instances(
    object: &SceneObject,
    world: Mat4,
    scene: &Scene3dDocument,
    time_s: f32,
    time_ms: f64,
    base_dir: Option<&Path>,
    depth: usize,
    out: &mut Vec<CpuMesh>,
) -> Result<(), String> {
    if let Some(geometry) = &object.geometry {
        let material = object.material_or_default();
        let mut mesh = CpuMesh::from_material(object.color, &material);
        build_scene_geometry(geometry, world, &mut mesh);
        attach_textures(&mut mesh, &material, base_dir);
        if !mesh.vertices.is_empty() {
            out.push(mesh);
        }
    } else {
        match object.kind {
            SceneObjectKind::Car => {
                let motion = object.motion.as_ref();
                let spin = motion
                    .filter(|m| m.kind == "drive" || m.kind == "spin")
                    .map_or(0.0, |m| m.speed * time_s / 0.37 * 57.295_78);
                let bob = motion
                    .filter(|m| m.kind == "drive")
                    .map_or(0.0, |_m| (time_s * 7.2).sin() * 0.008);
                let m = mat4_mul(world, mat4_translate(0.0, bob, 0.0));
                let before = out.len();
                build_car(
                    m,
                    object.color,
                    object.metallic,
                    object.roughness,
                    spin,
                    out,
                );
                if object.material.is_some() {
                    for mesh in &mut out[before..] {
                        apply_object_material(mesh, object, base_dir);
                    }
                }
            }
            SceneObjectKind::Road => {
                let width_road = object.params.get("width").copied().unwrap_or(14.0);
                let length = object.params.get("length").copied().unwrap_or(320.0);
                let speed = scene
                    .objects
                    .iter()
                    .find(|o| o.kind == SceneObjectKind::Car)
                    .and_then(|o| o.motion.as_ref())
                    .map_or(0.0, |m| m.speed);
                let before = out.len();
                build_road(object, world, width_road, length, speed * time_s, out);
                if object.material.is_some() {
                    for mesh in &mut out[before..] {
                        apply_object_material(mesh, object, base_dir);
                    }
                }
            }
            SceneObjectKind::Scenery => {
                let seed = object.params.get("seed").copied().unwrap_or(1.0) as u64;
                let trees = object.params.get("trees").copied().unwrap_or(24.0) as usize;
                let buildings = object.params.get("buildings").copied().unwrap_or(8.0) as usize;
                build_scenery(world, seed, trees.min(256), buildings.min(96), out);
            }
            SceneObjectKind::Tree => build_tree(world, object, out),
            SceneObjectKind::Mountain => {
                let mut mesh = CpuMesh::new(object.color, object.metallic, object.roughness, 0.0);
                let radius = object.params.get("radius").copied().unwrap_or(60.0);
                let height = object.params.get("height").copied().unwrap_or(90.0);
                mesh.add_cone(world, Vec3::new(0.0, 0.0, 0.0), radius, height, 9);
                push_builtin_mesh(object, mesh, base_dir, out);
            }
            SceneObjectKind::Building => {
                let mut mesh = CpuMesh::new(object.color, object.metallic, object.roughness, 0.0);
                let w = object.params.get("width").copied().unwrap_or(8.0);
                let h = object.params.get("height").copied().unwrap_or(20.0);
                let d = object.params.get("depth").copied().unwrap_or(8.0);
                mesh.add_transformed_box(world, [0.0, h * 0.5, 0.0], [w, h, d], 0.0);
                push_builtin_mesh(object, mesh, base_dir, out);
            }
            SceneObjectKind::Model => {
                let path = object
                    .model
                    .as_deref()
                    .ok_or_else(|| "model object needs model path".to_owned())?;
                let base =
                    base_dir.ok_or_else(|| "model objects need a scene folder".to_owned())?;
                let full = base.join(path);
                let scene_index = object.params.get("scene").copied().unwrap_or(0.0) as usize;
                let loaded = load_model_cached(&full, time_ms, Some(scene_index))?;
                for source in loaded.meshes.iter() {
                    let mut mesh = source.clone();
                    if object.material.is_some() {
                        override_model_material(&mut mesh, object, base_dir);
                    }
                    transform_mesh(&mut mesh, world);
                    if !mesh.vertices.is_empty() {
                        out.push(mesh);
                    }
                }
            }
            SceneObjectKind::Box
            | SceneObjectKind::Sphere
            | SceneObjectKind::Cylinder
            | SceneObjectKind::Cone => {
                let mut mesh = CpuMesh::new(object.color, object.metallic, object.roughness, 0.0);
                let sx = object.params.get("width").copied().unwrap_or(1.0);
                let sy = object.params.get("height").copied().unwrap_or(1.0);
                let sz = object.params.get("depth").copied().unwrap_or(1.0);
                match object.kind {
                    SceneObjectKind::Box => {
                        mesh.add_transformed_box(world, [0.0, sy * 0.5, 0.0], [sx, sy, sz], 0.0)
                    }
                    SceneObjectKind::Sphere => mesh.add_sphere(
                        world,
                        Vec3::new(0.0, sy * 0.5, 0.0),
                        [sx * 0.5, sy * 0.5, sz * 0.5],
                        16,
                        24,
                    ),
                    SceneObjectKind::Cylinder => {
                        mesh.add_cylinder_y(world, Vec3::new(0.0, sy * 0.5, 0.0), sx * 0.5, sy, 24)
                    }
                    SceneObjectKind::Cone => {
                        mesh.add_cone(world, Vec3::new(0.0, 0.0, 0.0), sx * 0.5, sy, 24)
                    }
                    _ => {}
                }
                push_builtin_mesh(object, mesh, base_dir, out);
            }
        }
    }
    for child in &object.children {
        push_object(child, world, scene, time_s, base_dir, depth + 1, out)?;
    }
    Ok(())
}

fn apply_object_material(mesh: &mut CpuMesh, object: &SceneObject, base_dir: Option<&Path>) {
    let Some(material) = &object.material else {
        return;
    };
    mesh.color = material.base_color;
    mesh.alpha = material.alpha;
    mesh.metallic = material.metallic;
    mesh.roughness = material.roughness;
    mesh.emissive = material.emissive;
    mesh.emissive_strength = material.emissive_strength;
    mesh.alpha_mode = BlendMode3d::from_scene(material.alpha_mode);
    mesh.alpha_cutoff = material.alpha_cutoff;
    mesh.double_sided = material.double_sided;
    mesh.unlit = material.unlit;
    mesh.normal_scale = material.normal_scale;
    mesh.uv_scale = material.uv_scale;
    attach_textures(mesh, material, base_dir);
}

fn push_builtin_mesh(
    object: &SceneObject,
    mut mesh: CpuMesh,
    base_dir: Option<&Path>,
    out: &mut Vec<CpuMesh>,
) {
    apply_object_material(&mut mesh, object, base_dir);
    if !mesh.vertices.is_empty() {
        out.push(mesh);
    }
}

fn build_car(
    m: Mat4,
    color: [f32; 3],
    metallic: f32,
    roughness: f32,
    spin_deg: f32,
    out: &mut Vec<CpuMesh>,
) {
    let mut body = CpuMesh::new(color, metallic, roughness, 0.0);
    // Sleek side profile extruded across the body width (car faces -Z).
    let profile = [
        (-2.28, 0.24),
        (-2.34, 0.44),
        (-2.24, 0.64),
        (-1.92, 0.74),
        (-0.96, 0.88),
        (-0.30, 1.34),
        (0.58, 1.38),
        (1.46, 1.00),
        (2.08, 0.84),
        (2.28, 0.52),
        (2.20, 0.26),
        (1.76, 0.16),
        (-1.76, 0.16),
    ];
    body.add_extruded_profile(m, &profile, 0.92);
    body.add_transformed_box(m, [0.0, 0.30, -2.12], [1.94, 0.07, 0.34], 0.0);
    body.add_transformed_box(m, [0.0, 0.42, 2.14], [1.86, 0.10, 0.28], 0.0);
    let black = [0.025, 0.026, 0.032];
    let mut trim = CpuMesh::new(black, 0.1, 0.55, 0.0);
    trim.add_transformed_box(m, [0.95, 0.25, 0.0], [0.05, 0.14, 3.1], 0.0);
    trim.add_transformed_box(m, [-0.95, 0.25, 0.0], [0.05, 0.14, 3.1], 0.0);
    trim.add_transformed_box(m, [0.96, 0.62, 0.35], [0.04, 0.20, 0.72], 0.0);
    trim.add_transformed_box(m, [-0.96, 0.62, 0.35], [0.04, 0.20, 0.72], 0.0);
    trim.add_transformed_box(m, [0.0, 0.23, -2.26], [1.96, 0.06, 0.20], 0.0);
    trim.add_transformed_box(m, [0.0, 0.24, 2.24], [1.86, 0.08, 0.20], 0.0);
    trim.add_transformed_box(m, [0.0, 0.26, -1.38], [1.96, 0.20, 0.82], 0.0);
    trim.add_transformed_box(m, [0.0, 0.26, 1.38], [1.96, 0.20, 0.82], 0.0);
    body.add_transformed_box(m, [0.0, 1.16, 1.92], [1.78, 0.055, 0.30], 0.0);
    trim.add_transformed_box(m, [-0.65, 1.04, 1.88], [0.07, 0.20, 0.12], 0.0);
    trim.add_transformed_box(m, [0.65, 1.04, 1.88], [0.07, 0.20, 0.12], 0.0);
    body.add_transformed_box(m, [1.03, 1.02, -0.52], [0.16, 0.07, 0.12], 0.0);
    body.add_transformed_box(m, [-1.03, 1.02, -0.52], [0.16, 0.07, 0.12], 0.0);
    let glass = [0.025, 0.045, 0.075];
    let mut glass_mesh = CpuMesh::new(glass, 0.3, 0.08, 0.0);
    let gp = |z: f32, y: f32, x: f32| transform_point(m, Vec3::new(x, y, z));
    glass_mesh.push_quad_oriented(
        [
            gp(-0.93, 0.895, 0.72),
            gp(-0.93, 0.895, -0.72),
            gp(-0.31, 1.345, -0.66),
            gp(-0.31, 1.345, 0.66),
        ],
        transform_normal(m, Vec3::new(0.0, 0.75, -0.66)),
    );
    glass_mesh.push_quad_oriented(
        [
            gp(0.60, 1.385, 0.64),
            gp(0.60, 1.385, -0.64),
            gp(1.44, 1.005, -0.68),
            gp(1.44, 1.005, 0.68),
        ],
        transform_normal(m, Vec3::new(0.0, 0.6, 0.8)),
    );
    for side in [-1.0f32, 1.0] {
        let x = 0.925 * side;
        glass_mesh.push_quad_oriented(
            [
                gp(-0.34, 0.94, x),
                gp(0.78, 0.99, x),
                gp(0.54, 1.33, x),
                gp(-0.10, 1.29, x),
            ],
            transform_normal(m, Vec3::new(side, 0.0, 0.0)),
        );
    }
    let mut headlights = CpuMesh::new([1.0, 0.93, 0.72], 0.0, 0.2, 2.5);
    headlights.add_transformed_box(m, [0.62, 0.62, -2.31], [0.36, 0.075, 0.06], 0.0);
    headlights.add_transformed_box(m, [-0.62, 0.62, -2.31], [0.36, 0.075, 0.06], 0.0);
    let mut taillights = CpuMesh::new([1.0, 0.05, 0.03], 0.0, 0.2, 2.8);
    taillights.add_transformed_box(m, [0.0, 0.74, 2.315], [1.48, 0.055, 0.035], 0.0);
    out.push(body);
    out.push(trim);
    out.push(glass_mesh);
    out.push(headlights);
    out.push(taillights);
    for (x, z) in [
        (-0.92f32, -1.40f32),
        (0.92, -1.40),
        (-0.92, 1.42),
        (0.92, 1.42),
    ] {
        let wheel_center = Vec3::new(x, 0.37, z);
        let spin = mat4_mul(
            mat4_translate(wheel_center.0[0], wheel_center.0[1], wheel_center.0[2]),
            mat4_rot_x(spin_deg),
        );
        let wheel_m = mat4_mul(m, spin);
        let mut tire = CpuMesh::new([0.018, 0.018, 0.020], 0.0, 0.92, 0.0);
        tire.add_cylinder_x(wheel_m, Vec3::new(0.0, 0.0, 0.0), 0.37, 0.28, 24);
        let mut rim = CpuMesh::new([0.55, 0.58, 0.62], 0.85, 0.28, 0.0);
        rim.add_cylinder_x(wheel_m, Vec3::new(0.0, 0.0, 0.0), 0.235, 0.295, 20);
        let mut hub = CpuMesh::new([0.04, 0.04, 0.05], 0.4, 0.5, 0.0);
        hub.add_cylinder_x(wheel_m, Vec3::new(0.0, 0.0, 0.0), 0.075, 0.305, 20);
        out.push(tire);
        out.push(rim);
        out.push(hub);
    }
}

fn build_road(
    object: &SceneObject,
    m: Mat4,
    width: f32,
    length: f32,
    scroll: f32,
    out: &mut Vec<CpuMesh>,
) {
    let mut asphalt = CpuMesh::new(object.color, object.metallic, object.roughness, 0.0);
    asphalt.add_transformed_box(
        m,
        [0.0, -0.05, -length * 0.5 + 40.0],
        [width, 0.10, length],
        0.0,
    );
    out.push(asphalt);
    let mut markings = CpuMesh::new([0.82, 0.72, 0.45], 0.0, 0.7, 0.0);
    let period = 12.0;
    let phase = scroll.rem_euclid(period);
    let mut z = 44.0 - phase;
    while z > -length + 30.0 {
        markings.add_transformed_box(m, [-1.8, 0.012, z], [0.16, 0.02, 4.6], 0.0);
        markings.add_transformed_box(m, [1.8, 0.012, z], [0.16, 0.02, 4.6], 0.0);
        z -= period;
    }
    markings.add_transformed_box(
        m,
        [width * 0.5 - 0.45, 0.010, -length * 0.5 + 40.0],
        [0.12, 0.02, length - 8.0],
        0.0,
    );
    markings.add_transformed_box(
        m,
        [-width * 0.5 + 0.45, 0.010, -length * 0.5 + 40.0],
        [0.12, 0.02, length - 8.0],
        0.0,
    );
    out.push(markings);
    let ground = [0.075, 0.055, 0.065];
    let mut land = CpuMesh::new(ground, 0.0, 0.95, 0.0);
    land.add_transformed_box(
        m,
        [0.0, -0.16, -length * 0.5 + 40.0],
        [width + 180.0, 0.10, length + 160.0],
        0.0,
    );
    out.push(land);
}

fn build_tree(m: Mat4, object: &SceneObject, out: &mut Vec<CpuMesh>) {
    let mut trunk = CpuMesh::new([0.13, 0.075, 0.05], 0.0, 0.92, 0.0);
    trunk.add_transformed_box(m, [0.0, 1.1, 0.0], [0.22, 2.2, 0.22], 0.0);
    let mut foliage = CpuMesh::new(object.color, 0.0, 0.88, 0.0);
    foliage.add_sphere(m, Vec3::new(0.0, 2.9, 0.0), [1.65; 3], 10, 14);
    foliage.add_sphere(m, Vec3::new(-0.75, 2.45, 0.25), [1.15; 3], 9, 12);
    foliage.add_sphere(m, Vec3::new(0.72, 2.5, -0.2), [1.22; 3], 9, 12);
    foliage.add_sphere(m, Vec3::new(0.05, 3.9, 0.1), [1.05; 3], 9, 12);
    out.push(trunk);
    out.push(foliage);
}

fn build_scenery(m: Mat4, seed: u64, trees: usize, buildings: usize, out: &mut Vec<CpuMesh>) {
    let mut state = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
    let mut rnd = || {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((state >> 33) as f32) / 2147483648.0
    };
    for i in 0..trees {
        let side = if i % 2 == 0 { -1.0 } else { 1.0 };
        let z = 16.0 - (i as f32 / 2.0) * 15.0 - rnd() * 5.0;
        let x = side * (11.5 + rnd() * 13.0);
        let scale = 0.75 + rnd() * 0.85;
        let object_m = mat4_mul(
            m,
            mat4_mul(mat4_translate(x, 0.0, z), mat4_scale(scale, scale, scale)),
        );
        let color = [
            0.065 + rnd() * 0.035,
            0.110 + rnd() * 0.05,
            0.065 + rnd() * 0.03,
        ];
        let object = SceneObject {
            id: format!("tree-{i}"),
            kind: SceneObjectKind::Tree,
            model: None,
            transform: Default::default(),
            color,
            metallic: 0.0,
            roughness: 0.85,
            motion: None,
            params: Default::default(),
            geometry: None,
            material: None,
            children: Vec::new(),
            visible: true,
            repeat: None,
            source: None,
        };
        build_tree(object_m, &object, out);
    }
    for i in 0..buildings {
        let side = if i % 2 == 0 { -1.0 } else { 1.0 };
        let z = -120.0 - (i as f32 / 2.0) * 52.0 - rnd() * 22.0;
        let x = side * (74.0 + rnd() * 55.0);
        let w = 9.0 + rnd() * 8.0;
        let h = 20.0 + rnd() * 30.0;
        let d = 10.0 + rnd() * 8.0;
        let shade = 0.032 + rnd() * 0.018;
        let mut mesh = CpuMesh::new([shade, shade * 0.90, shade * 1.25], 0.0, 0.93, 0.0);
        let building_m = mat4_mul(m, mat4_translate(x, 0.0, z));
        mesh.add_transformed_box(building_m, [0.0, h * 0.5, 0.0], [w, h, d], 0.0);
        out.push(mesh);
        let mut windows = CpuMesh::new([1.0, 0.68, 0.30], 0.0, 0.4, 1.6);
        let rows = 5;
        let cols = 3;
        for row in 0..rows {
            let wy = h * (0.30 + row as f32 * 0.13);
            for col in 0..cols {
                if rnd() < 0.42 {
                    continue;
                }
                let wz = -d * 0.5 + d * (0.25 + col as f32 * 0.25);
                windows.add_transformed_box(building_m, [0.0, wy, wz], [w * 0.42, 1.1, 0.12], 0.0);
            }
        }
        out.push(windows);
    }
    for (x, z, r, h) in [
        (-130.0f32, -430.0f32, 105.0f32, 82.0f32),
        (115.0, -450.0, 120.0, 96.0),
        (-22.0, -560.0, 175.0, 118.0),
        (230.0, -500.0, 130.0, 78.0),
        (-260.0, -490.0, 125.0, 74.0),
    ] {
        let mut mesh = CpuMesh::new([0.032, 0.026, 0.060], 0.0, 0.98, 0.0);
        let mountain_m = mat4_mul(m, mat4_translate(x, 0.0, z));
        mesh.add_cone(mountain_m, Vec3::new(0.0, 0.0, 0.0), r, h, 9);
        out.push(mesh);
    }
}

// ---------------------------------------------------------------------------
// WGSL shaders
// ---------------------------------------------------------------------------

const SHADOW_SHADER: &str = r#"
struct ShadowUniforms {
    light_view_proj: mat4x4<f32>,
};
@group(0) @binding(0) var<uniform> light: ShadowUniforms;
struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
};
@vertex
fn vs_main(input: VertexIn) -> @builtin(position) vec4<f32> {
    return light.light_view_proj * vec4<f32>(input.position, 1.0);
}
"#;

const SKY_SHADER: &str = r#"
struct SceneUniforms {
    view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    sun_dir: vec4<f32>,
    sun_color: vec4<f32>,
    ambient: vec4<f32>,
    fog: vec4<f32>,
    sky_top: vec4<f32>,
    sky_horizon: vec4<f32>,
    ground_color: vec4<f32>,
    cam_right: vec4<f32>,
    cam_up: vec4<f32>,
    cam_forward: vec4<f32>,
    camera_extra: vec4<f32>,
    cascades: vec4<f32>,
};
@group(0) @binding(0) var<uniform> scene: SceneUniforms;

struct SkyOut {
    @builtin(position) position: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> SkyOut {
    let positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let p = positions[index];
    var out: SkyOut;
    out.position = vec4<f32>(p, 1.0, 1.0);
    out.ndc = p;
    return out;
}

fn tonemap(c: vec3<f32>) -> vec3<f32> {
    let x = c * scene.camera_extra.z;
    let mapped = (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14);
    return pow(clamp(mapped, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 2.2));
}

@fragment
fn fs_main(input: SkyOut) -> @location(0) vec4<f32> {
    let aspect = scene.camera_extra.x;
    let tan_half = scene.camera_extra.y;
    let dir = normalize(
        scene.cam_forward.xyz
        + scene.cam_right.xyz * (input.ndc.x * aspect * tan_half)
        + scene.cam_up.xyz * (input.ndc.y * tan_half)
    );
    let up = pow(clamp(dir.y / 0.34, 0.0, 1.0), 0.62);
    var color = mix(scene.sky_horizon.rgb, scene.sky_top.rgb, up);
    let ground = 1.0 - smoothstep(-0.24, 0.005, dir.y);
    color = mix(color, scene.ground_color.rgb * 0.40, ground);
    let sun = normalize(scene.sun_dir.xyz);
    let sd = max(dot(dir, sun), 0.0);
    let glow = pow(sd, 10.0) * 0.20 + pow(sd, 220.0) * 1.25 + smoothstep(0.99935, 0.99985, sd) * 9.0;
    color += scene.sun_color.rgb * scene.sun_dir.w * glow * 0.52;
    let haze = 1.0 - smoothstep(0.0, 0.09, abs(dir.y));
    color = mix(color, scene.fog.rgb, haze * 0.12);
    return vec4<f32>(tonemap(color), 1.0);
}
"#;

const MESH_SHADER: &str = r#"
struct SceneUniforms {
    view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    sun_dir: vec4<f32>,
    sun_color: vec4<f32>,
    ambient: vec4<f32>,
    fog: vec4<f32>,
    sky_top: vec4<f32>,
    sky_horizon: vec4<f32>,
    ground_color: vec4<f32>,
    cam_right: vec4<f32>,
    cam_up: vec4<f32>,
    cam_forward: vec4<f32>,
    camera_extra: vec4<f32>,
    cascades: vec4<f32>,
};
@group(0) @binding(0) var<uniform> scene: SceneUniforms;

struct MeshUniforms {
    base_color: vec4<f32>,
    material: vec4<f32>,
    emissive: vec4<f32>,
    params: vec4<f32>,
};
@group(1) @binding(0) var<uniform> mesh: MeshUniforms;
@group(2) @binding(0) var shadow_tex: texture_depth_2d;
@group(2) @binding(1) var shadow_sampler: sampler_comparison;
@group(3) @binding(0) var base_tex: texture_2d<f32>;
@group(3) @binding(1) var tex_sampler: sampler;
@group(3) @binding(2) var orm_tex: texture_2d<f32>;
@group(3) @binding(3) var normal_tex: texture_2d<f32>;
@group(3) @binding(4) var emissive_tex: texture_2d<f32>;
@group(3) @binding(5) var occlusion_tex: texture_2d<f32>;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
};
struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
};

@vertex
fn vs_main(input: VertexIn) -> VertexOut {
    var out: VertexOut;
    let world = vec4<f32>(input.position, 1.0);
    out.position = scene.view_proj * world;
    out.world_pos = input.position;
    out.normal = input.normal;
    out.uv = input.uv;
    out.color = input.color;
    return out;
}

fn shadow_value(world_pos: vec3<f32>, normal: vec3<f32>) -> f32 {
    let offset_pos = world_pos + normal * 0.055;
    let light_clip = scene.light_view_proj * vec4<f32>(offset_pos, 1.0);
    let ndc = light_clip.xyz / light_clip.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let depth = ndc.z - 0.0025;
    let texel = 1.0 / vec2<f32>(textureDimensions(shadow_tex));
    var sum = 0.0;
    for (var y = -1; y <= 1; y = y + 1) {
        for (var x = -1; x <= 1; x = x + 1) {
            sum += textureSampleCompare(shadow_tex, shadow_sampler, uv + vec2<f32>(f32(x), f32(y)) * texel * 1.4, depth);
        }
    }
    let inside = ndc.x >= -1.0 && ndc.x <= 1.0 && ndc.y >= -1.0 && ndc.y <= 1.0 && ndc.z >= 0.0 && ndc.z <= 1.0;
    return select(1.0, sum / 9.0, inside);
}

fn tonemap(c: vec3<f32>) -> vec3<f32> {
    let x = c * scene.camera_extra.z;
    let mapped = (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14);
    return pow(clamp(mapped, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 2.2));
}

@fragment
fn fs_main(input: VertexOut) -> @location(0) vec4<f32> {
    let uv = input.uv * mesh.params.yz;
    let base_sample = textureSample(base_tex, tex_sampler, uv);
    let alpha = base_sample.a * mesh.base_color.a * input.color.a;
    if (mesh.emissive.w > 0.5 && alpha < mesh.material.w) {
        discard;
    }
    let base = base_sample.rgb * mesh.base_color.rgb * input.color.rgb;
    let orm = textureSample(orm_tex, tex_sampler, uv).rgb;
    let metallic = clamp(mesh.material.x * orm.b, 0.0, 1.0);
    let roughness = clamp(mesh.material.y * orm.g, 0.05, 1.0);
    let occlusion = textureSample(occlusion_tex, tex_sampler, uv).r;
    if (mesh.params.w > 0.5) {
        return vec4<f32>(tonemap(base), select(1.0, alpha, alpha < 0.999));
    }
    var N = normalize(input.normal);
    let L = normalize(scene.sun_dir.xyz);
    let V = normalize(scene.camera_pos.xyz - input.world_pos);
    let H = normalize(L + V);
    let normal_sample = textureSample(normal_tex, tex_sampler, uv).xyz * 2.0 - vec3<f32>(1.0);
    if (abs(normal_sample.x) + abs(normal_sample.y) + abs(normal_sample.z - 1.0) > 0.02) {
        let dp1 = dpdx(input.world_pos);
        let dp2 = dpdy(input.world_pos);
        let duv1 = dpdx(uv);
        let duv2 = dpdy(uv);
        let dp2perp = cross(dp2, N);
        let dp1perp = cross(N, dp1);
        let T = dp2perp * duv1.x + dp1perp * duv2.x;
        let B = dp2perp * duv1.y + dp1perp * duv2.y;
        let invmax = 1.0 / sqrt(max(max(dot(T, T), dot(B, B)), 1e-12));
        let tbn = mat3x3<f32>(T * invmax, B * invmax, N);
        N = normalize(tbn * vec3<f32>(normal_sample.xy * mesh.params.x, normal_sample.z));
    }
    let shadow = shadow_value(input.world_pos, N);
    let ndl = max(dot(N, L), 0.0);
    let ndh = max(dot(N, H), 0.0);
    let vdh = max(dot(V, H), 0.0);
    let nv = max(dot(N, V), 0.001);
    let a = roughness * roughness;
    let a2 = a * a;
    let denom_d = ndh * ndh * (a2 - 1.0) + 1.0;
    let d = a2 / (3.14159 * denom_d * denom_d);
    let k = (roughness + 1.0) * (roughness + 1.0) / 8.0;
    let g = (ndl / (ndl * (1.0 - k) + k)) * (nv / (nv * (1.0 - k) + k));
    let f0 = mix(vec3<f32>(0.04), base, metallic);
    let f = f0 + (vec3<f32>(1.0) - f0) * pow(1.0 - vdh, 5.0);
    let spec = d * g * f / max(4.0 * ndl * nv, 0.001);
    let direct = (base * (1.0 - metallic) / 3.14159 + spec)
        * scene.sun_color.rgb * scene.sun_dir.w * ndl * shadow;
    let hemi = mix(scene.ground_color.rgb * 0.20, scene.sky_top.rgb, N.y * 0.5 + 0.5);
    let ambient = base * hemi * scene.ambient.w * (0.55 + 0.45 * max(N.y, 0.0)) * occlusion;
    let reflect_dir = reflect(-V, N);
    let env = mix(scene.sky_horizon.rgb, scene.sky_top.rgb, clamp(reflect_dir.y * 0.5 + 0.5, 0.0, 1.0));
    let fresnel = f0 + (vec3<f32>(1.0) - f0) * pow(1.0 - nv, 5.0);
    let ambient_spec = env * fresnel * (1.35 - roughness) * 0.48 * scene.ambient.w * occlusion;
    var color = direct + ambient + ambient_spec;
    let emissive_sample = textureSample(emissive_tex, tex_sampler, uv).rgb;
    color += mesh.emissive.rgb * emissive_sample * mesh.material.z;
    let dist = length(scene.camera_pos.xyz - input.world_pos);
    let fog_amount = clamp(1.0 - exp(-(scene.fog.w * dist) * (scene.fog.w * dist)), 0.0, 0.9);
    color = mix(color, scene.fog.rgb, fog_amount);
    return vec4<f32>(tonemap(color), select(1.0, alpha, alpha < 0.999));
}
"#;

// ---------------------------------------------------------------------------
// wgpu resources
// ---------------------------------------------------------------------------

struct Scene3dResources {
    _shadow_shader: wgpu::ShaderModule,
    _sky_shader: wgpu::ShaderModule,
    _mesh_shader: wgpu::ShaderModule,
    scene_layout: wgpu::BindGroupLayout,
    shadow_layout: wgpu::BindGroupLayout,
    mesh_layout: wgpu::BindGroupLayout,
    shadow_tex_layout: wgpu::BindGroupLayout,
    texture_layout: wgpu::BindGroupLayout,
    shadow_pipeline: wgpu::RenderPipeline,
    sky_pipeline: wgpu::RenderPipeline,
    mesh_pipeline: wgpu::RenderPipeline,
    mesh_two_sided_pipeline: wgpu::RenderPipeline,
    mesh_blend_pipeline: wgpu::RenderPipeline,
    mesh_blend_two_sided_pipeline: wgpu::RenderPipeline,
    shadow_sampler: wgpu::Sampler,
    texture_sampler: wgpu::Sampler,
    _white_texture: wgpu::Texture,
    white_view: wgpu::TextureView,
    _flat_normal_texture: wgpu::Texture,
    flat_normal_view: wgpu::TextureView,
}

fn create_mesh_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    cull_mode: Option<wgpu::Face>,
    blend: Option<wgpu::BlendState>,
    depth_write: bool,
    sample_count: u32,
    label: &str,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            buffers: &[vertex_layout()],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8Unorm,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            cull_mode,
            front_face: wgpu::FrontFace::Ccw,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: depth_write,
            depth_compare: wgpu::CompareFunction::Less,
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: sample_count,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview: None,
        cache: None,
    })
}

fn resources(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    sample_count: u32,
) -> Arc<Scene3dResources> {
    type ResourceCache = Mutex<HashMap<(usize, u32), Arc<Scene3dResources>>>;
    static CACHE: OnceLock<ResourceCache> = OnceLock::new();
    let key = (device as *const wgpu::Device as usize, sample_count);
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(found) = cache.lock().ok().and_then(|map| map.get(&key).cloned()) {
        return found;
    }
    let shadow_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("or_render.scene3d.shadow"),
        source: wgpu::ShaderSource::Wgsl(SHADOW_SHADER.into()),
    });
    let sky_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("or_render.scene3d.sky"),
        source: wgpu::ShaderSource::Wgsl(SKY_SHADER.into()),
    });
    let mesh_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("or_render.scene3d.mesh"),
        source: wgpu::ShaderSource::Wgsl(MESH_SHADER.into()),
    });
    let uniform_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    let scene_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("or_render.scene3d.scene_layout"),
        entries: &[uniform_entry(0)],
    });
    let shadow_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("or_render.scene3d.shadow_layout"),
        entries: &[uniform_entry(0)],
    });
    let mesh_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("or_render.scene3d.mesh_layout"),
        entries: &[uniform_entry(0)],
    });
    let shadow_tex_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("or_render.scene3d.shadow_tex_layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Depth,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                count: None,
            },
        ],
    });
    let texture_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("or_render.scene3d.texture_layout"),
        entries: &[
            texture_entry(0),
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            texture_entry(2),
            texture_entry(3),
            texture_entry(4),
            texture_entry(5),
        ],
    });
    let shadow_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("or_render.scene3d.shadow_pipeline_layout"),
        bind_group_layouts: &[&shadow_layout, &mesh_layout],
        push_constant_ranges: &[],
    });
    let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("or_render.scene3d.shadow_pipeline"),
        layout: Some(&shadow_pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shadow_shader,
            entry_point: Some("vs_main"),
            buffers: &[vertex_layout()],
            compilation_options: Default::default(),
        },
        fragment: None,
        primitive: wgpu::PrimitiveState {
            cull_mode: Some(wgpu::Face::Back),
            front_face: wgpu::FrontFace::Ccw,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: true,
            depth_compare: wgpu::CompareFunction::Less,
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    });
    let sky_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("or_render.scene3d.sky_pipeline_layout"),
        bind_group_layouts: &[&scene_layout],
        push_constant_ranges: &[],
    });
    let sky_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("or_render.scene3d.sky_pipeline"),
        layout: Some(&sky_pipeline_layout),
        vertex: wgpu::VertexState {
            module: &sky_shader,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &sky_shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8Unorm,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: false,
            depth_compare: wgpu::CompareFunction::Always,
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: sample_count,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview: None,
        cache: None,
    });
    let mesh_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("or_render.scene3d.mesh_pipeline_layout"),
        bind_group_layouts: &[
            &scene_layout,
            &mesh_layout,
            &shadow_tex_layout,
            &texture_layout,
        ],
        push_constant_ranges: &[],
    });
    let mesh_pipeline = create_mesh_pipeline(
        device,
        &mesh_pipeline_layout,
        &mesh_shader,
        Some(wgpu::Face::Back),
        None,
        true,
        sample_count,
        "or_render.scene3d.mesh_pipeline",
    );
    let mesh_two_sided_pipeline = create_mesh_pipeline(
        device,
        &mesh_pipeline_layout,
        &mesh_shader,
        None,
        None,
        true,
        sample_count,
        "or_render.scene3d.mesh_two_sided_pipeline",
    );
    let mesh_blend_pipeline = create_mesh_pipeline(
        device,
        &mesh_pipeline_layout,
        &mesh_shader,
        Some(wgpu::Face::Back),
        Some(wgpu::BlendState::ALPHA_BLENDING),
        false,
        sample_count,
        "or_render.scene3d.mesh_blend_pipeline",
    );
    let mesh_blend_two_sided_pipeline = create_mesh_pipeline(
        device,
        &mesh_pipeline_layout,
        &mesh_shader,
        None,
        Some(wgpu::BlendState::ALPHA_BLENDING),
        false,
        sample_count,
        "or_render.scene3d.mesh_blend_two_sided_pipeline",
    );
    let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("or_render.scene3d.shadow_sampler"),
        compare: Some(wgpu::CompareFunction::LessEqual),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    let texture_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("or_render.scene3d.texture_sampler"),
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    let white_texture = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some("or_render.scene3d.white"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &[255, 255, 255, 255],
    );
    let white_view = white_texture.create_view(&wgpu::TextureViewDescriptor::default());
    let flat_normal_texture = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some("or_render.scene3d.flat_normal"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &[128, 128, 255, 255],
    );
    let flat_normal_view = flat_normal_texture.create_view(&wgpu::TextureViewDescriptor::default());
    let resources = Arc::new(Scene3dResources {
        _shadow_shader: shadow_shader,
        _sky_shader: sky_shader,
        _mesh_shader: mesh_shader,
        scene_layout,
        shadow_layout,
        mesh_layout,
        shadow_tex_layout,
        texture_layout,
        shadow_pipeline,
        sky_pipeline,
        mesh_pipeline,
        mesh_two_sided_pipeline,
        mesh_blend_pipeline,
        mesh_blend_two_sided_pipeline,
        shadow_sampler,
        texture_sampler,
        _white_texture: white_texture,
        white_view,
        _flat_normal_texture: flat_normal_texture,
        flat_normal_view,
    });
    if let Ok(mut map) = cache.lock() {
        map.insert(key, Arc::clone(&resources));
    }
    resources
}

// ---------------------------------------------------------------------------
// GPU mesh cache
// ---------------------------------------------------------------------------

struct GpuMesh {
    vertex: wgpu::Buffer,
    index: wgpu::Buffer,
    index_count: u32,
    bind_group: wgpu::BindGroup,
    texture_bind_group: wgpu::BindGroup,
    _textures: Vec<wgpu::Texture>,
    center: [f32; 3],
    blend: bool,
    double_sided: bool,
}

struct SceneMeshCacheEntry {
    meshes: Arc<Vec<GpuMesh>>,
    bounds: ([f32; 3], [f32; 3]),
    bytes: usize,
    last_used: u64,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct SceneMeshKey {
    device: usize,
    scene_hash: u64,
    scene_len: usize,
    base_dir: Option<PathBuf>,
}

#[derive(Default)]
struct SceneMeshCache {
    entries: HashMap<SceneMeshKey, SceneMeshCacheEntry>,
    clock: u64,
    total_bytes: usize,
}

const SCENE_MESH_CACHE_BUDGET_BYTES: usize = 128 * 1024 * 1024;
const SCENE_MESH_CACHE_MAX_ENTRIES: usize = 8;

fn scene_mesh_cache() -> &'static Mutex<SceneMeshCache> {
    static CACHE: OnceLock<Mutex<SceneMeshCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(SceneMeshCache::default()))
}

fn scene_hash(scene_json: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in scene_json.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn cached_scene_meshes(key: &SceneMeshKey) -> Option<(Arc<Vec<GpuMesh>>, ([f32; 3], [f32; 3]))> {
    let mut cache = scene_mesh_cache().lock().ok()?;
    cache.clock = cache.clock.wrapping_add(1);
    let clock = cache.clock;
    let entry = cache.entries.get_mut(key)?;
    entry.last_used = clock;
    Some((Arc::clone(&entry.meshes), entry.bounds))
}

fn store_scene_meshes(
    key: SceneMeshKey,
    meshes: Arc<Vec<GpuMesh>>,
    bounds: ([f32; 3], [f32; 3]),
    bytes: usize,
) {
    let Ok(mut cache) = scene_mesh_cache().lock() else {
        return;
    };
    cache.clock = cache.clock.wrapping_add(1);
    let clock = cache.clock;
    if let Some(previous) = cache.entries.insert(
        key,
        SceneMeshCacheEntry {
            meshes,
            bounds,
            bytes,
            last_used: clock,
        },
    ) {
        cache.total_bytes = cache.total_bytes.saturating_sub(previous.bytes);
    }
    cache.total_bytes = cache.total_bytes.saturating_add(bytes);
    while cache.entries.len() > SCENE_MESH_CACHE_MAX_ENTRIES
        || (cache.total_bytes > SCENE_MESH_CACHE_BUDGET_BYTES && cache.entries.len() > 1)
    {
        let Some(oldest) = cache
            .entries
            .iter()
            .min_by_key(|(_, entry)| entry.last_used)
            .map(|(key, _)| key.clone())
        else {
            break;
        };
        if let Some(removed) = cache.entries.remove(&oldest) {
            cache.total_bytes = cache.total_bytes.saturating_sub(removed.bytes);
        }
    }
}

fn upload_scene_meshes(
    device: &RenderDevice,
    res: &Scene3dResources,
    meshes: &[CpuMesh],
) -> (Vec<GpuMesh>, ([f32; 3], [f32; 3]), usize) {
    let upload_texture =
        |texture: &CpuTexture, label: &str, srgb: bool| -> (wgpu::Texture, wgpu::TextureView) {
            let format = if srgb {
                wgpu::TextureFormat::Rgba8UnormSrgb
            } else {
                wgpu::TextureFormat::Rgba8Unorm
            };
            let tex = device.device.create_texture_with_data(
                &device.queue,
                &wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: texture.width.max(1),
                        height: texture.height.max(1),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                &texture.pixels,
            );
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            (tex, view)
        };
    let mut gpu_meshes = Vec::with_capacity(meshes.len());
    let mut bytes = 0usize;
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for mesh in meshes {
        if mesh.vertices.is_empty() || mesh.indices.is_empty() {
            continue;
        }
        let vertex_bytes = bytemuck_like_vertices(&mesh.vertices);
        let index_bytes = bytemuck_like_indices(&mesh.indices);
        bytes = bytes
            .saturating_add(vertex_bytes.len())
            .saturating_add(index_bytes.len());
        let (mesh_min, mesh_max) = mesh.bounds();
        for i in 0..3 {
            min[i] = min[i].min(mesh_min[i]);
            max[i] = max[i].max(mesh_max[i]);
        }
        let vertex = device
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("or_render.scene3d.vertex"),
                contents: &vertex_bytes,
                usage: wgpu::BufferUsages::VERTEX,
            });
        let index = device
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("or_render.scene3d.index"),
                contents: &index_bytes,
                usage: wgpu::BufferUsages::INDEX,
            });
        let uniform = device
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("or_render.scene3d.mesh_uniforms"),
                contents: &mesh_uniform_bytes(mesh),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let bind_group = device.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("or_render.scene3d.mesh_bind"),
            layout: &res.mesh_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        let mut owned_textures = Vec::new();
        let base_view = if let Some(texture) = mesh.base_texture.as_ref() {
            bytes = bytes.saturating_add(texture.pixels.len());
            let (tex, view) =
                upload_texture(texture.as_ref(), "or_render.scene3d.base_texture", true);
            owned_textures.push(tex);
            view
        } else {
            res.white_view.clone()
        };
        let orm_view = if let Some(texture) = mesh.orm_texture.as_ref() {
            bytes = bytes.saturating_add(texture.pixels.len());
            let (tex, view) =
                upload_texture(texture.as_ref(), "or_render.scene3d.orm_texture", false);
            owned_textures.push(tex);
            view
        } else {
            res.white_view.clone()
        };
        let normal_view = if let Some(texture) = mesh.normal_texture.as_ref() {
            bytes = bytes.saturating_add(texture.pixels.len());
            let (tex, view) =
                upload_texture(texture.as_ref(), "or_render.scene3d.normal_texture", false);
            owned_textures.push(tex);
            view
        } else {
            res.flat_normal_view.clone()
        };
        let emissive_view = if let Some(texture) = mesh.emissive_texture.as_ref() {
            bytes = bytes.saturating_add(texture.pixels.len());
            let (tex, view) =
                upload_texture(texture.as_ref(), "or_render.scene3d.emissive_texture", true);
            owned_textures.push(tex);
            view
        } else {
            res.white_view.clone()
        };
        let occlusion_view = if let Some(texture) = mesh.occlusion_texture.as_ref() {
            bytes = bytes.saturating_add(texture.pixels.len());
            let (tex, view) = upload_texture(
                texture.as_ref(),
                "or_render.scene3d.occlusion_texture",
                false,
            );
            owned_textures.push(tex);
            view
        } else {
            res.white_view.clone()
        };
        let texture_bind_group = device.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("or_render.scene3d.texture_bind"),
            layout: &res.texture_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&base_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&res.texture_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&orm_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&normal_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&emissive_view),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&occlusion_view),
                },
            ],
        });
        gpu_meshes.push(GpuMesh {
            vertex,
            index,
            index_count: mesh.indices.len() as u32,
            bind_group,
            texture_bind_group,
            _textures: owned_textures,
            center: mesh.center(),
            blend: mesh.alpha_mode == BlendMode3d::Blend,
            double_sided: mesh.double_sided,
        });
    }
    if min[0] > max[0] {
        min = [-10.0, -10.0, -10.0];
        max = [10.0, 10.0, 10.0];
    }
    (gpu_meshes, (min, max), bytes)
}

fn scene_geometry_is_static(scene: &Scene3dDocument, base_dir: Option<&Path>) -> bool {
    scene.walk().iter().all(|(object, _)| {
        let motion_static = object
            .motion
            .as_ref()
            .is_none_or(|motion| motion.kind == "static");
        let model_static = match (object.model.as_deref(), base_dir) {
            (Some(model), Some(dir)) => !model_is_animated(&dir.join(model)),
            _ => true,
        };
        motion_static && model_static
    })
}

// ---------------------------------------------------------------------------
// Render targets
// ---------------------------------------------------------------------------

struct Scene3dTargets {
    _shadow_texture: wgpu::Texture,
    shadow_view: wgpu::TextureView,
    shadow_bind: wgpu::BindGroup,
    resolve_texture: wgpu::Texture,
    resolve_view: wgpu::TextureView,
    _color_texture: wgpu::Texture,
    color_view: wgpu::TextureView,
    _depth_texture: wgpu::Texture,
    depth_view: wgpu::TextureView,
    readback_buffer: wgpu::Buffer,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct Scene3dTargetKey {
    device: usize,
    width: u32,
    height: u32,
    sample_count: u32,
}

const SCENE3D_TARGET_CACHE_MAX_SETS: usize = 2;

fn create_scene3d_targets(
    device: &RenderDevice,
    res: &Scene3dResources,
    width: u32,
    height: u32,
    sample_count: u32,
) -> Scene3dTargets {
    let shadow_texture = device.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("or_render.scene3d.shadow_map"),
        size: wgpu::Extent3d {
            width: SHADOW_SIZE,
            height: SHADOW_SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let shadow_view = shadow_texture.create_view(&wgpu::TextureViewDescriptor::default());
    let resolve_texture = device.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("or_render.scene3d.resolve"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let resolve_view = resolve_texture.create_view(&wgpu::TextureViewDescriptor::default());
    let color_texture = device.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("or_render.scene3d.color"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let color_view = color_texture.create_view(&wgpu::TextureViewDescriptor::default());
    let depth_texture = device.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("or_render.scene3d.depth"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let depth_view = depth_texture.create_view(&wgpu::TextureViewDescriptor::default());
    let shadow_bind = device.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("or_render.scene3d.shadow_tex_bind"),
        layout: &res.shadow_tex_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&shadow_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&res.shadow_sampler),
            },
        ],
    });
    let padded_bytes_per_row = align_row(width * 4);
    let readback_buffer = device.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("or_render.scene3d.readback"),
        size: padded_bytes_per_row as u64 * height as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    Scene3dTargets {
        _shadow_texture: shadow_texture,
        shadow_view,
        shadow_bind,
        resolve_texture,
        resolve_view,
        _color_texture: color_texture,
        color_view,
        _depth_texture: depth_texture,
        depth_view,
        readback_buffer,
    }
}

struct Scene3dTargetsGuard {
    key: Scene3dTargetKey,
    targets: Option<Scene3dTargets>,
    recycle: bool,
}

impl std::ops::Deref for Scene3dTargetsGuard {
    type Target = Scene3dTargets;

    fn deref(&self) -> &Self::Target {
        self.targets.as_ref().expect("targets are held until drop")
    }
}

impl std::ops::DerefMut for Scene3dTargetsGuard {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.targets.as_mut().expect("targets are held until drop")
    }
}

impl Scene3dTargetsGuard {
    fn discard(&mut self) {
        self.recycle = false;
    }
}

impl Drop for Scene3dTargetsGuard {
    fn drop(&mut self) {
        let Some(targets) = self.targets.take() else {
            return;
        };
        if !self.recycle {
            return;
        }
        let Ok(mut pool) = scene3d_target_pool().lock() else {
            return;
        };
        pool.retain(|(key, _)| *key != self.key);
        pool.push((self.key, targets));
        while pool.len() > SCENE3D_TARGET_CACHE_MAX_SETS {
            pool.remove(0);
        }
    }
}

fn scene3d_target_pool() -> &'static Mutex<Vec<(Scene3dTargetKey, Scene3dTargets)>> {
    static POOL: OnceLock<Mutex<Vec<(Scene3dTargetKey, Scene3dTargets)>>> = OnceLock::new();
    POOL.get_or_init(|| Mutex::new(Vec::new()))
}

fn acquire_scene3d_targets(
    device: &RenderDevice,
    res: &Scene3dResources,
    width: u32,
    height: u32,
    sample_count: u32,
) -> Scene3dTargetsGuard {
    let key = Scene3dTargetKey {
        device: &device.device as *const wgpu::Device as usize,
        width,
        height,
        sample_count,
    };
    let existing = scene3d_target_pool().lock().ok().and_then(|mut pool| {
        pool.iter()
            .position(|(candidate, _)| *candidate == key)
            .map(|index| pool.remove(index).1)
    });
    let targets = existing
        .unwrap_or_else(|| create_scene3d_targets(device, res, width, height, sample_count));
    Scene3dTargetsGuard {
        key,
        targets: Some(targets),
        recycle: true,
    }
}

fn vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: [wgpu::VertexAttribute; 4] = [
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x3,
            offset: 0,
            shader_location: 0,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x3,
            offset: 12,
            shader_location: 1,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x2,
            offset: 24,
            shader_location: 2,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 32,
            shader_location: 3,
        },
    ];
    wgpu::VertexBufferLayout {
        array_stride: VERTEX_STRIDE as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRS,
    }
}

fn push_f32(out: &mut Vec<u8>, value: f32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_vec4(out: &mut Vec<u8>, v: [f32; 4]) {
    for value in v {
        push_f32(out, value);
    }
}

fn push_mat4(out: &mut Vec<u8>, m: Mat4) {
    for col in m {
        push_vec4(out, col);
    }
}

fn scene_uniform_bytes(
    view_proj: Mat4,
    light_view_proj: Mat4,
    camera: CameraPose,
    scene: &Scene3dDocument,
    aspect: f32,
) -> Vec<u8> {
    let env = &scene.environment;
    let forward = Vec3::new(
        camera.target[0] - camera.position[0],
        camera.target[1] - camera.position[1],
        camera.target[2] - camera.position[2],
    )
    .normalized();
    let right = forward.cross(Vec3::new(0.0, 1.0, 0.0)).normalized();
    let up = right.cross(forward).normalized();
    let tan_half = (camera.fov_degrees.to_radians() * 0.5).tan();
    let mut out = Vec::with_capacity(336);
    push_mat4(&mut out, view_proj);
    push_mat4(&mut out, light_view_proj);
    push_vec4(
        &mut out,
        [
            camera.position[0],
            camera.position[1],
            camera.position[2],
            env.exposure,
        ],
    );
    push_vec4(
        &mut out,
        [
            env.sun_direction[0],
            env.sun_direction[1],
            env.sun_direction[2],
            env.sun_intensity,
        ],
    );
    push_vec4(
        &mut out,
        [
            env.sun_color[0],
            env.sun_color[1],
            env.sun_color[2],
            env.ambient_intensity,
        ],
    );
    push_vec4(&mut out, [1.0, 1.0, 1.0, env.ambient_intensity]);
    push_vec4(
        &mut out,
        [
            env.fog_color[0],
            env.fog_color[1],
            env.fog_color[2],
            env.fog_density,
        ],
    );
    push_vec4(
        &mut out,
        [env.sky_top[0], env.sky_top[1], env.sky_top[2], 0.0],
    );
    push_vec4(
        &mut out,
        [
            env.sky_horizon[0],
            env.sky_horizon[1],
            env.sky_horizon[2],
            0.0,
        ],
    );
    push_vec4(
        &mut out,
        [
            env.ground_color[0],
            env.ground_color[1],
            env.ground_color[2],
            0.0,
        ],
    );
    push_vec4(&mut out, [right.0[0], right.0[1], right.0[2], 0.0]);
    push_vec4(&mut out, [up.0[0], up.0[1], up.0[2], 0.0]);
    push_vec4(&mut out, [forward.0[0], forward.0[1], forward.0[2], 0.0]);
    push_vec4(&mut out, [aspect, tan_half, env.exposure, 0.0]);
    push_vec4(&mut out, [0.0; 4]);
    out
}

fn mesh_uniform_bytes(mesh: &CpuMesh) -> Vec<u8> {
    let mut out = Vec::with_capacity(64);
    push_vec4(
        &mut out,
        [mesh.color[0], mesh.color[1], mesh.color[2], mesh.alpha],
    );
    push_vec4(
        &mut out,
        [
            mesh.metallic,
            mesh.roughness,
            mesh.emissive_strength,
            mesh.alpha_cutoff,
        ],
    );
    let mask = if mesh.alpha_mode == BlendMode3d::Mask {
        1.0
    } else {
        0.0
    };
    push_vec4(
        &mut out,
        [mesh.emissive[0], mesh.emissive[1], mesh.emissive[2], mask],
    );
    push_vec4(
        &mut out,
        [
            mesh.normal_scale,
            mesh.uv_scale[0],
            mesh.uv_scale[1],
            if mesh.unlit { 1.0 } else { 0.0 },
        ],
    );
    out
}

/// Render a scene JSON document to tightly packed RGBA at `time_seconds`.
pub fn render_scene_json(
    device: &RenderDevice,
    scene_json: &str,
    time_seconds: f64,
    width: u32,
    height: u32,
    base_dir: Option<&std::path::Path>,
) -> Result<Vec<u8>, RenderError> {
    let trace = crate::trace::start();
    let scene = Scene3dDocument::parse(scene_json).map_err(|e| RenderError::FrameDescriptor {
        message: format!("scene3d: {e}"),
    })?;
    if width == 0 || height == 0 || width > 7680 || height > 4320 {
        return Err(RenderError::InvalidSourceFrame);
    }
    let time_ms = (time_seconds.max(0.0) * 1000.0).min(scene.duration_ms as f64);
    let camera = scene.camera_at(time_ms);
    crate::trace::record_at("scene3d_parse", trace);

    let sample_count = 4;
    let cacheable = scene_geometry_is_static(&scene, base_dir);
    let mesh_key = cacheable.then(|| SceneMeshKey {
        device: &device.device as *const wgpu::Device as usize,
        scene_hash: scene_hash(scene_json),
        scene_len: scene_json.len(),
        base_dir: base_dir.map(std::path::Path::to_path_buf),
    });
    let trace = crate::trace::start();
    let res = resources(&device.device, &device.queue, sample_count);
    crate::trace::record_at("scene3d_setup", trace);
    let (gpu_meshes, bounds) =
        if let Some((cached, bounds)) = mesh_key.as_ref().and_then(cached_scene_meshes) {
            (cached, bounds)
        } else {
            let trace = crate::trace::start();
            let meshes = push_scene_meshes(&scene, time_ms, base_dir)
                .map_err(|message| RenderError::FrameDescriptor { message })?;
            crate::trace::sample("scene3d_mesh_count", meshes.len() as f64);
            crate::trace::sample(
                "scene3d_vertex_count",
                meshes.iter().map(|mesh| mesh.vertices.len()).sum::<usize>() as f64,
            );
            crate::trace::record_at("scene3d_meshes", trace);
            let trace = crate::trace::start();
            let (built, bounds, bytes) = upload_scene_meshes(device, &res, &meshes);
            let built = Arc::new(built);
            crate::trace::record_at("scene3d_mesh_upload", trace);
            if let Some(key) = mesh_key {
                store_scene_meshes(key, Arc::clone(&built), bounds, bytes);
            }
            (built, bounds)
        };

    let trace = crate::trace::start();
    let aspect = width as f32 / height as f32;
    let view = mat4_look_at(
        Vec3::new(camera.position[0], camera.position[1], camera.position[2]),
        Vec3::new(camera.target[0], camera.target[1], camera.target[2]),
        Vec3::new(0.0, 1.0, 0.0),
    );
    let proj = match scene.camera.projection {
        or_core::SceneProjection::Perspective => mat4_perspective(
            camera.fov_degrees,
            aspect,
            scene.camera.near,
            scene.camera.far,
        ),
        or_core::SceneProjection::Orthographic => {
            let half_h = scene.camera.ortho_height * 0.5;
            let half_w = half_h * aspect;
            mat4_ortho(
                -half_w,
                half_w,
                -half_h,
                half_h,
                scene.camera.near,
                scene.camera.far,
            )
        }
    };
    let view_proj = mat4_mul(proj, view);

    let sun_dir = Vec3::new(
        scene.environment.sun_direction[0],
        scene.environment.sun_direction[1],
        scene.environment.sun_direction[2],
    )
    .normalized();
    let center = Vec3::new(
        (bounds.0[0] + bounds.1[0]) * 0.5,
        (bounds.0[1] + bounds.1[1]) * 0.5,
        (bounds.0[2] + bounds.1[2]) * 0.5,
    );
    let diagonal = Vec3::new(
        bounds.1[0] - bounds.0[0],
        bounds.1[1] - bounds.0[1],
        bounds.1[2] - bounds.0[2],
    )
    .len();
    let radius = (diagonal * 0.5).max(1.0);
    let light_eye = center.add(sun_dir.mul(radius * 2.4));
    let light_up = if sun_dir.0[1].abs() > 0.92 {
        Vec3::new(0.0, 0.0, 1.0)
    } else {
        Vec3::new(0.0, 1.0, 0.0)
    };
    let light_view = mat4_look_at(light_eye, center, light_up);
    let extent = radius * 1.15;
    let light_proj = mat4_ortho(-extent, extent, -extent, extent, 0.1, radius * 4.5 + 10.0);
    let light_view_proj = mat4_mul(light_proj, light_view);

    let scene_bytes = scene_uniform_bytes(view_proj, light_view_proj, camera, &scene, aspect);
    let scene_buffer = device
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("or_render.scene3d.scene_uniforms"),
            contents: &scene_bytes,
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let scene_bind_group = device.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("or_render.scene3d.scene_bind"),
        layout: &res.scene_layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: scene_buffer.as_entire_binding(),
        }],
    });
    let mut shadow_uniform_bytes = Vec::with_capacity(64);
    push_mat4(&mut shadow_uniform_bytes, light_view_proj);
    let shadow_uniform_buffer =
        device
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("or_render.scene3d.shadow_uniforms"),
                contents: &shadow_uniform_bytes,
                usage: wgpu::BufferUsages::UNIFORM,
            });
    let shadow_uniform_bind = device.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("or_render.scene3d.shadow_uniform_bind"),
        layout: &res.shadow_layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: shadow_uniform_buffer.as_entire_binding(),
        }],
    });
    crate::trace::record_at("scene3d_uniforms", trace);

    let trace = crate::trace::start();
    let mut targets = acquire_scene3d_targets(device, &res, width, height, sample_count);
    crate::trace::record_at("scene3d_targets", trace);

    let camera_position = Vec3::new(camera.position[0], camera.position[1], camera.position[2]);
    let mut blend_order: Vec<usize> = gpu_meshes
        .iter()
        .enumerate()
        .filter(|(_, mesh)| mesh.blend)
        .map(|(index, _)| index)
        .collect();
    blend_order.sort_by(|a, b| {
        let da = Vec3(gpu_meshes[*a].center).sub(camera_position).len();
        let db = Vec3(gpu_meshes[*b].center).sub(camera_position).len();
        db.partial_cmp(&da).unwrap_or(std::cmp::Ordering::Equal)
    });

    let trace = crate::trace::start();
    let mut encoder = device
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("or_render.scene3d.encoder"),
        });
    // Shadow pass.
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("or_render.scene3d.shadow_pass"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &targets.shadow_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&res.shadow_pipeline);
        pass.set_bind_group(0, &shadow_uniform_bind, &[]);
        for mesh in gpu_meshes.iter().filter(|mesh| !mesh.blend) {
            pass.set_bind_group(1, &mesh.bind_group, &[]);
            pass.set_vertex_buffer(0, mesh.vertex.slice(..));
            pass.set_index_buffer(mesh.index.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..mesh.index_count, 0, 0..1);
        }
    }
    crate::trace::record_at("scene3d_shadow_record", trace);
    let trace = crate::trace::start();
    // Main pass.
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("or_render.scene3d.main_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &targets.color_view,
                resolve_target: (sample_count > 1).then_some(&targets.resolve_view),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &targets.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_bind_group(0, &scene_bind_group, &[]);
        pass.set_pipeline(&res.sky_pipeline);
        pass.draw(0..3, 0..1);
        pass.set_bind_group(2, &targets.shadow_bind, &[]);
        for mesh in gpu_meshes.iter().filter(|mesh| !mesh.blend) {
            let pipeline = if mesh.double_sided {
                &res.mesh_two_sided_pipeline
            } else {
                &res.mesh_pipeline
            };
            pass.set_pipeline(pipeline);
            pass.set_bind_group(1, &mesh.bind_group, &[]);
            pass.set_bind_group(3, &mesh.texture_bind_group, &[]);
            pass.set_vertex_buffer(0, mesh.vertex.slice(..));
            pass.set_index_buffer(mesh.index.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..mesh.index_count, 0, 0..1);
        }
        for index in blend_order {
            let mesh = &gpu_meshes[index];
            let pipeline = if mesh.double_sided {
                &res.mesh_blend_two_sided_pipeline
            } else {
                &res.mesh_blend_pipeline
            };
            pass.set_pipeline(pipeline);
            pass.set_bind_group(1, &mesh.bind_group, &[]);
            pass.set_bind_group(3, &mesh.texture_bind_group, &[]);
            pass.set_vertex_buffer(0, mesh.vertex.slice(..));
            pass.set_index_buffer(mesh.index.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..mesh.index_count, 0, 0..1);
        }
    }

    crate::trace::record_at("scene3d_main_record", trace);

    let trace = crate::trace::start();
    let padded_bytes_per_row = align_row(width * 4);
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &targets.resolve_texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &targets.readback_buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    let command_buffer = encoder.finish();
    crate::trace::record_at("scene3d_encode", trace);
    let trace = crate::trace::start();
    let submission = device.queue.submit(Some(command_buffer));
    crate::trace::record_at("scene3d_submit", trace);

    let trace = crate::trace::start();
    let slice = targets.readback_buffer.slice(..);
    let (sender, receiver) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    if let Err(error) = device
        .device
        .poll(wgpu::PollType::WaitForSubmissionIndex(submission))
    {
        targets.discard();
        return Err(RenderError::DevicePoll {
            message: error.to_string(),
        });
    }
    let mapped_result = receiver
        .recv()
        .map_err(|error| error.to_string())
        .and_then(|result| result.map_err(|error| error.to_string()));
    if let Err(message) = mapped_result {
        targets.discard();
        return Err(RenderError::ReadbackMap { message });
    }
    crate::trace::record_at("scene3d_gpu_wait", trace);

    let trace = crate::trace::start();
    let mapped = slice.get_mapped_range();
    let row_bytes = width as usize * 4;
    let pixels = if padded_bytes_per_row as usize == row_bytes {
        mapped[..row_bytes * height as usize].to_vec()
    } else {
        let mut pixels = Vec::with_capacity(row_bytes * height as usize);
        for row in 0..height as usize {
            let start = row * padded_bytes_per_row as usize;
            pixels.extend_from_slice(&mapped[start..start + row_bytes]);
        }
        pixels
    };
    drop(mapped);
    targets.readback_buffer.unmap();
    drop(targets);
    crate::trace::record_at("scene3d_readback_copy", trace);
    Ok(pixels)
}

fn align_row(bytes: u32) -> u32 {
    const ALIGN: u32 = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    bytes.div_ceil(ALIGN) * ALIGN
}

fn bytemuck_like_vertices(vertices: &[Vertex]) -> Vec<u8> {
    let mut out = Vec::with_capacity(vertices.len() * VERTEX_STRIDE);
    for vertex in vertices {
        for value in vertex.position {
            out.extend_from_slice(&value.to_le_bytes());
        }
        for value in vertex.normal {
            out.extend_from_slice(&value.to_le_bytes());
        }
        for value in vertex.uv {
            out.extend_from_slice(&value.to_le_bytes());
        }
        for value in vertex.color {
            out.extend_from_slice(&value.to_le_bytes());
        }
    }
    out
}

fn bytemuck_like_indices(indices: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(indices.len() * 4);
    for index in indices {
        out.extend_from_slice(&index.to_le_bytes());
    }
    out
}

impl RenderDevice {
    /// Render an authored 3D scene frame to tightly packed RGBA.
    pub fn render_scene3d(
        &self,
        scene_json: &str,
        time_seconds: f64,
        width: u32,
        height: u32,
        base_dir: Option<&std::path::Path>,
    ) -> Result<Vec<u8>, RenderError> {
        render_scene_json(self, scene_json, time_seconds, width, height, base_dir)
    }
}

/// Inspect an imported model file without rendering it.
pub fn inspect_scene3d_model(path: &Path) -> Result<serde_json::Value, String> {
    crate::scene3d_import::inspect_model(path)
}

/// World-space bounds of the procedural/imported geometry at time 0. Used by
/// `or 3d render-views` to frame cameras around the actual objects.
pub fn scene3d_bounds(
    scene_json: &str,
    base_dir: Option<&Path>,
) -> Result<([f32; 3], [f32; 3]), String> {
    let scene = Scene3dDocument::parse(scene_json).map_err(|error| error.to_string())?;
    let meshes = push_scene_meshes(&scene, 0.0, base_dir)?;
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for mesh in &meshes {
        let (mesh_min, mesh_max) = mesh.bounds();
        for i in 0..3 {
            min[i] = min[i].min(mesh_min[i]);
            max[i] = max[i].max(mesh_max[i]);
        }
    }
    if min[0] > max[0] {
        return Ok(([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]));
    }
    Ok((min, max))
}

/// Geometry totals for one scene at time 0. Used by CLI inspection and by the
/// benchmark lane so both read the same build path the renderer uses.
pub fn scene3d_stats(
    scene_json: &str,
    base_dir: Option<&Path>,
) -> Result<serde_json::Value, String> {
    let scene = Scene3dDocument::parse(scene_json).map_err(|error| error.to_string())?;
    let meshes = push_scene_meshes(&scene, 0.0, base_dir)?;
    let mut vertices = 0usize;
    let mut triangles = 0usize;
    let mut blend = 0usize;
    let mut double_sided = 0usize;
    let mut textured = 0usize;
    for mesh in &meshes {
        vertices += mesh.vertices.len();
        triangles += mesh.indices.len() / 3;
        if mesh.alpha_mode == BlendMode3d::Blend {
            blend += 1;
        }
        if mesh.double_sided {
            double_sided += 1;
        }
        if mesh.base_texture.is_some()
            || mesh.orm_texture.is_some()
            || mesh.normal_texture.is_some()
            || mesh.emissive_texture.is_some()
        {
            textured += 1;
        }
    }
    Ok(serde_json::json!({
        "meshes": meshes.len(),
        "vertices": vertices,
        "triangles": triangles,
        "blend_meshes": blend,
        "double_sided_meshes": double_sided,
        "textured_meshes": textured,
    }))
}
