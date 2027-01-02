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

use crate::scene3d_geometry::{build_scene_geometry, simplify_geometry};
use crate::scene3d_import::{load_model_cached, load_texture_from_path, model_is_animated};
use crate::scene3d_types::*;
use crate::{RenderDevice, RenderError};

const SHADOW_SIZE: u32 = 2048;

/// Per-render switches. All optimisations are on by default; the benchmark lane
/// turns them off to measure each one and the image-parity tests compare them.
#[derive(Clone, Copy, Debug)]
pub struct Scene3dOptions {
    pub instancing: bool,
    pub frustum_culling: bool,
    pub lod: bool,
    pub shadows: bool,
}

impl Default for Scene3dOptions {
    fn default() -> Self {
        Self {
            instancing: true,
            frustum_culling: true,
            lod: true,
            shadows: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Scene3dFrameStats {
    pub main_draw_calls: u64,
    pub shadow_draw_calls: u64,
    pub meshes_total: u64,
    pub meshes_culled: u64,
    pub instances_drawn: u64,
    pub triangles_drawn: u64,
    pub triangles_total: u64,
}

fn last_frame_stats_slot() -> &'static Mutex<Option<Scene3dFrameStats>> {
    static LAST: OnceLock<Mutex<Option<Scene3dFrameStats>>> = OnceLock::new();
    LAST.get_or_init(|| Mutex::new(None))
}

fn store_last_frame_stats(stats: Scene3dFrameStats) {
    if let Ok(mut guard) = last_frame_stats_slot().lock() {
        *guard = Some(stats);
    }
}

/// Statistics from the most recent 3D frame rendered in this process.
pub fn scene3d_last_frame_stats() -> Option<Scene3dFrameStats> {
    last_frame_stats_slot().lock().ok().and_then(|guard| *guard)
}

/// How the most recent 3D frame divided its time: `(render_ms, readback_ms)`.
///
/// `render_ms` is parse through command submission (the GPU work is queued,
/// not yet waited for); `readback_ms` is the GPU wait plus the mapped copy
/// into the CPU frame the caller receives. Read by the export stage trace so a
/// "3D" cost can be split into the render and the GPU→CPU round-trip.
fn last_frame_timing_slot() -> &'static Mutex<Option<(f64, f64)>> {
    static LAST: OnceLock<Mutex<Option<(f64, f64)>>> = OnceLock::new();
    LAST.get_or_init(|| Mutex::new(None))
}

fn store_last_frame_timing(timing: (f64, f64)) {
    if let Ok(mut guard) = last_frame_timing_slot().lock() {
        *guard = Some(timing);
    }
}

/// `(render_ms, readback_ms)` of the most recent 3D frame in this process.
pub fn scene3d_last_frame_timing_ms() -> Option<(f64, f64)> {
    last_frame_timing_slot()
        .lock()
        .ok()
        .and_then(|guard| *guard)
}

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
    let transform = object.transform_at(f64::from(time_s) * 1000.0);
    let mut position = transform.position;
    let mut rotation = transform.rotation;
    let mut scale = transform.scale;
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

fn build_parametric_mesh(
    geometry: &or_core::SceneGeometry,
    transform: Mat4,
    object: &SceneObject,
    material: &or_core::SceneMaterial,
    base_dir: Option<&Path>,
) -> Result<CpuMesh, String> {
    let mut mesh = CpuMesh::from_material(object.color, material);
    build_scene_geometry(geometry, transform, &mut mesh)?;
    attach_textures(&mut mesh, material, base_dir);
    Ok(mesh)
}

fn attach_lod(
    mesh: &mut CpuMesh,
    geometry: &or_core::SceneGeometry,
    transform: Mat4,
    object: &SceneObject,
    material: &or_core::SceneMaterial,
    options: &Scene3dOptions,
) -> Result<(), String> {
    let (min, max) = mesh.bounds();
    let size = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
    let radius = (size[0] * size[0] + size[1] * size[1] + size[2] * size[2]).sqrt() * 0.5;
    mesh.lod_distance = radius * 14.0 + 2.0;
    if !options.lod {
        return Ok(());
    }
    let Some(low_geometry) = simplify_geometry(geometry) else {
        return Ok(());
    };
    let mut low = CpuMesh::from_material(object.color, material);
    build_scene_geometry(&low_geometry, transform, &mut low)?;
    if low.indices.len() + 6 < mesh.indices.len() {
        mesh.lod_low = Some(Box::new(low));
    }
    Ok(())
}

struct InstanceGroup {
    geometry: or_core::SceneGeometry,
    material: or_core::SceneMaterial,
    template: SceneObject,
    instances: Vec<Mat4>,
    object_indices: Vec<usize>,
}

fn object_has_dynamic_animation(object: &SceneObject, base_dir: Option<&Path>) -> bool {
    if object.animation.is_some() {
        return true;
    }
    if object
        .motion
        .as_ref()
        .is_some_and(|motion| motion.kind != "static")
    {
        return true;
    }
    if let (Some(model), Some(dir)) = (object.model.as_deref(), base_dir)
        && model_is_animated(&dir.join(model))
    {
        return true;
    }
    object
        .children
        .iter()
        .any(|child| object_has_dynamic_animation(child, base_dir))
}

fn push_scene_meshes(
    scene: &Scene3dDocument,
    time_ms: f64,
    base_dir: Option<&Path>,
    options: &Scene3dOptions,
) -> Result<Vec<CpuMesh>, String> {
    let objects: Vec<&SceneObject> = scene.objects.iter().collect();
    push_scene_objects(scene, &objects, time_ms, base_dir, options)
}

fn push_scene_objects(
    scene: &Scene3dDocument,
    objects: &[&SceneObject],
    time_ms: f64,
    base_dir: Option<&Path>,
    options: &Scene3dOptions,
) -> Result<Vec<CpuMesh>, String> {
    let mut all = Vec::new();
    let time_s = (time_ms / 1000.0) as f32;
    let mut handled = vec![false; objects.len()];
    if options.instancing {
        let mut groups: Vec<InstanceGroup> = Vec::new();
        let mut group_index: HashMap<String, usize> = HashMap::new();
        for (object_index, object) in objects.iter().enumerate() {
            let object = *object;
            let groupable = object.visible
                && object.geometry.is_some()
                && object.children.is_empty()
                && object.animation.is_none()
                && object
                    .motion
                    .as_ref()
                    .is_none_or(|motion| motion.kind == "static");
            if !groupable {
                continue;
            }
            let local = object_local_matrix(object, time_s);
            let mut worlds = Vec::new();
            let mut valid = true;
            match &object.repeat {
                Some(repeat) if repeat.count > 1 => {
                    if repeat.count > or_core::MAX_SCENE3D_REPEAT {
                        valid = false;
                    }
                    if valid {
                        for index in 0..repeat.count {
                            let i = index as f32;
                            let extra = mat4_mul(
                                mat4_translate(
                                    repeat.step[0] * i,
                                    repeat.step[1] * i,
                                    repeat.step[2] * i,
                                ),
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
                            let world = mat4_mul(local, extra);
                            if mat4_det3(world) <= 0.0 {
                                valid = false;
                                break;
                            }
                            worlds.push(world);
                        }
                    }
                }
                _ => {
                    if mat4_det3(local) > 0.0 {
                        worlds.push(local);
                    } else {
                        valid = false;
                    }
                }
            }
            if !valid || worlds.is_empty() {
                continue;
            }
            let geometry = object.geometry.as_ref().expect("geometry checked");
            let material = object.material_or_default();
            let key = format!(
                "{}|{}",
                serde_json::to_string(geometry).unwrap_or_default(),
                serde_json::to_string(&material).unwrap_or_default()
            );
            let index = *group_index.entry(key).or_insert_with(|| {
                groups.push(InstanceGroup {
                    geometry: geometry.clone(),
                    material: material.clone(),
                    template: object.clone(),
                    instances: Vec::new(),
                    object_indices: Vec::new(),
                });
                groups.len() - 1
            });
            let group = &mut groups[index];
            if group.instances.len() + worlds.len() > or_core::MAX_SCENE3D_REPEAT as usize {
                continue;
            }
            group.instances.extend(worlds);
            group.object_indices.push(object_index);
        }
        for group in groups {
            if group.instances.len() <= 1 {
                continue;
            }
            for object_index in group.object_indices {
                handled[object_index] = true;
            }
            let mut mesh = build_parametric_mesh(
                &group.geometry,
                mat4_identity(),
                &group.template,
                &group.material,
                base_dir,
            )?;
            mesh.instances = Some(
                group
                    .instances
                    .iter()
                    .map(|world| InstanceTransform {
                        model: *world,
                        normal: mat4_normal_matrix(*world),
                    })
                    .collect(),
            );
            if !mesh.vertices.is_empty() {
                all.push(mesh);
            }
        }
    }
    for (object_index, object) in objects.iter().enumerate() {
        if handled[object_index] {
            continue;
        }
        push_object(
            object,
            mat4_identity(),
            scene,
            time_s,
            base_dir,
            0,
            &mut all,
            options,
        )?;
    }
    for mesh in &mut all {
        mesh.repair();
        let wants_tangents = mesh.normal_texture.is_some();
        if wants_tangents {
            mesh.generate_tangents();
        }
        if let Some(low) = mesh.lod_low.as_mut() {
            low.repair();
            if wants_tangents {
                low.generate_tangents();
            }
        }
    }
    Ok(all)
}

#[allow(clippy::too_many_arguments)]
fn push_object(
    object: &SceneObject,
    parent: Mat4,
    scene: &Scene3dDocument,
    time_s: f32,
    base_dir: Option<&Path>,
    depth: usize,
    out: &mut Vec<CpuMesh>,
    options: &Scene3dOptions,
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
            options,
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
    options: &Scene3dOptions,
) -> Result<(), String> {
    if let Some(geometry) = &object.geometry {
        let material = object.material_or_default();
        let mut mesh = build_parametric_mesh(geometry, world, object, &material, base_dir)?;
        attach_lod(&mut mesh, geometry, world, object, &material, options)?;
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
            SceneObjectKind::Group => {}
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
        push_object(
            child,
            world,
            scene,
            time_s,
            base_dir,
            depth + 1,
            out,
            options,
        )?;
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
            role: None,
            animation: None,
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
    @location(4) tangent: vec4<f32>,
    @location(5) uv2: vec2<f32>,
    @location(6) inst_model_0: vec4<f32>,
    @location(7) inst_model_1: vec4<f32>,
    @location(8) inst_model_2: vec4<f32>,
    @location(9) inst_model_3: vec4<f32>,
    @location(10) inst_normal_0: vec4<f32>,
    @location(11) inst_normal_1: vec4<f32>,
    @location(12) inst_normal_2: vec4<f32>,
    @location(13) inst_normal_3: vec4<f32>,
};
@vertex
fn vs_main(input: VertexIn) -> @builtin(position) vec4<f32> {
    let model = mat4x4<f32>(input.inst_model_0, input.inst_model_1, input.inst_model_2, input.inst_model_3);
    return light.light_view_proj * (model * vec4<f32>(input.position, 1.0));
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
    uv_select: vec4<f32>,
    uv_select2: vec4<f32>,
    tex_xform: array<vec4<f32>, 10>,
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
    @location(4) tangent: vec4<f32>,
    @location(5) uv2: vec2<f32>,
    @location(6) inst_model_0: vec4<f32>,
    @location(7) inst_model_1: vec4<f32>,
    @location(8) inst_model_2: vec4<f32>,
    @location(9) inst_model_3: vec4<f32>,
    @location(10) inst_normal_0: vec4<f32>,
    @location(11) inst_normal_1: vec4<f32>,
    @location(12) inst_normal_2: vec4<f32>,
    @location(13) inst_normal_3: vec4<f32>,
};
struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(4) tangent: vec4<f32>,
    @location(5) uv2: vec2<f32>,
};

@vertex
fn vs_main(input: VertexIn) -> VertexOut {
    var out: VertexOut;
    let model = mat4x4<f32>(input.inst_model_0, input.inst_model_1, input.inst_model_2, input.inst_model_3);
    let normal_mat = mat4x4<f32>(input.inst_normal_0, input.inst_normal_1, input.inst_normal_2, input.inst_normal_3);
    let world = model * vec4<f32>(input.position, 1.0);
    out.position = scene.view_proj * world;
    out.world_pos = world.xyz;
    out.normal = (normal_mat * vec4<f32>(input.normal, 0.0)).xyz;
    out.uv = input.uv;
    out.color = input.color;
    let nt = (normal_mat * vec4<f32>(input.tangent.xyz, 0.0)).xyz;
    out.tangent = vec4<f32>(nt, input.tangent.w);
    out.uv2 = input.uv2;
    return out;
}

fn slot_uv(uv0: vec2<f32>, uv1: vec2<f32>, use_second: f32, xform: vec4<f32>, rotation: f32) -> vec2<f32> {
    let uv = select(uv0, uv1, use_second > 0.5);
    let scaled = uv * xform.zw;
    let c = cos(rotation);
    let s = sin(rotation);
    let rotated = vec2<f32>(scaled.x * c - scaled.y * s, scaled.x * s + scaled.y * c);
    return rotated + xform.xy;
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
    let uv0 = input.uv * mesh.params.yz;
    let uv1 = input.uv2 * mesh.params.yz;
    let uv_base = slot_uv(uv0, uv1, mesh.uv_select.x, mesh.tex_xform[0], mesh.tex_xform[1].x);
    let uv_orm = slot_uv(uv0, uv1, mesh.uv_select.y, mesh.tex_xform[2], mesh.tex_xform[3].x);
    let uv_normal = slot_uv(uv0, uv1, mesh.uv_select.z, mesh.tex_xform[4], mesh.tex_xform[5].x);
    let uv_emissive = slot_uv(uv0, uv1, mesh.uv_select.w, mesh.tex_xform[6], mesh.tex_xform[7].x);
    let uv_occlusion = slot_uv(uv0, uv1, mesh.uv_select2.x, mesh.tex_xform[8], mesh.tex_xform[9].x);
    let base_sample = textureSample(base_tex, tex_sampler, uv_base);
    let alpha = base_sample.a * mesh.base_color.a * input.color.a;
    if (mesh.emissive.w > 0.5 && alpha < mesh.material.w) {
        discard;
    }
    let base = base_sample.rgb * mesh.base_color.rgb * input.color.rgb;
    let orm = textureSample(orm_tex, tex_sampler, uv_orm).rgb;
    let metallic = clamp(mesh.material.x * orm.b, 0.0, 1.0);
    let roughness = clamp(mesh.material.y * orm.g, 0.05, 1.0);
    let occlusion = textureSample(occlusion_tex, tex_sampler, uv_occlusion).r;
    if (mesh.params.w > 0.5) {
        return vec4<f32>(tonemap(base), select(1.0, alpha, alpha < 0.999));
    }
    var N = normalize(input.normal);
    let L = normalize(scene.sun_dir.xyz);
    let V = normalize(scene.camera_pos.xyz - input.world_pos);
    let H = normalize(L + V);
    let normal_sample = textureSample(normal_tex, tex_sampler, uv_normal).xyz * 2.0 - vec3<f32>(1.0);
    if (abs(normal_sample.x) + abs(normal_sample.y) + abs(normal_sample.z - 1.0) > 0.02) {
        let tangent = normalize(input.tangent.xyz + vec3<f32>(1e-6, 0.0, 0.0));
        let bitangent = normalize(cross(N, tangent)) * input.tangent.w;
        let tbn = mat3x3<f32>(tangent, bitangent, N);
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
    let emissive_sample = textureSample(emissive_tex, tex_sampler, uv_emissive).rgb;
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
    mesh_lines_pipeline: wgpu::RenderPipeline,
    mesh_points_pipeline: wgpu::RenderPipeline,
    shadow_sampler: wgpu::Sampler,
    texture_sampler: wgpu::Sampler,
    _white_texture: wgpu::Texture,
    white_view: wgpu::TextureView,
    _flat_normal_texture: wgpu::Texture,
    flat_normal_view: wgpu::TextureView,
    identity_instance_buffer: wgpu::Buffer,
}

#[allow(clippy::too_many_arguments)]
fn create_mesh_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    cull_mode: Option<wgpu::Face>,
    blend: Option<wgpu::BlendState>,
    depth_write: bool,
    sample_count: u32,
    topology: wgpu::PrimitiveTopology,
    label: &str,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            buffers: &[vertex_layout(), instance_layout()],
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
            topology,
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
            buffers: &[vertex_layout(), instance_layout()],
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
        wgpu::PrimitiveTopology::TriangleList,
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
        wgpu::PrimitiveTopology::TriangleList,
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
        wgpu::PrimitiveTopology::TriangleList,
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
        wgpu::PrimitiveTopology::TriangleList,
        "or_render.scene3d.mesh_blend_two_sided_pipeline",
    );
    let mesh_lines_pipeline = create_mesh_pipeline(
        device,
        &mesh_pipeline_layout,
        &mesh_shader,
        None,
        None,
        true,
        sample_count,
        wgpu::PrimitiveTopology::LineList,
        "or_render.scene3d.mesh_lines_pipeline",
    );
    let mesh_points_pipeline = create_mesh_pipeline(
        device,
        &mesh_pipeline_layout,
        &mesh_shader,
        None,
        None,
        true,
        sample_count,
        wgpu::PrimitiveTopology::PointList,
        "or_render.scene3d.mesh_points_pipeline",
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
    let identity_instance = InstanceTransform {
        model: mat4_identity(),
        normal: mat4_identity(),
    };
    let identity_instance_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("or_render.scene3d.identity_instance"),
        contents: &instance_transform_bytes(&[identity_instance]),
        usage: wgpu::BufferUsages::VERTEX,
    });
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
        mesh_lines_pipeline,
        mesh_points_pipeline,
        shadow_sampler,
        texture_sampler,
        _white_texture: white_texture,
        white_view,
        _flat_normal_texture: flat_normal_texture,
        flat_normal_view,
        identity_instance_buffer,
    });
    if let Ok(mut map) = cache.lock() {
        map.insert(key, Arc::clone(&resources));
    }
    resources
}

// ---------------------------------------------------------------------------
// GPU mesh cache
// ---------------------------------------------------------------------------

struct GpuLod {
    vertex: wgpu::Buffer,
    index: wgpu::Buffer,
    index_count: u32,
}

struct GpuMesh {
    lods: Vec<GpuLod>,
    instance_buffer: Option<wgpu::Buffer>,
    instance_count: u32,
    bind_group: wgpu::BindGroup,
    texture_bind_group: wgpu::BindGroup,
    _textures: Vec<wgpu::Texture>,
    center: [f32; 3],
    radius: f32,
    lod_distance: f32,
    topology: PrimitiveTopology3d,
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
    instancing: bool,
    lod: bool,
    static_only: bool,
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

#[derive(Default)]
struct SceneParseCache {
    entries: std::collections::HashMap<u64, (usize, Arc<Scene3dDocument>, u64)>,
    clock: u64,
}

const SCENE_PARSE_CACHE_MAX_ENTRIES: usize = 8;

fn scene_parse_cache() -> &'static Mutex<SceneParseCache> {
    static CACHE: OnceLock<Mutex<SceneParseCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(SceneParseCache::default()))
}

/// Parses a scene document once per content hash; repeated preview frames reuse
/// the validated scene instead of re-running serde and validation.
fn parse_scene_cached(scene_json: &str) -> Result<Arc<Scene3dDocument>, String> {
    let hash = scene_hash(scene_json);
    if let Ok(mut cache) = scene_parse_cache().lock() {
        cache.clock = cache.clock.wrapping_add(1);
        let clock = cache.clock;
        if let Some((len, scene, last_used)) = cache.entries.get_mut(&hash)
            && *len == scene_json.len()
        {
            *last_used = clock;
            crate::trace::count("scene3d_parse_cache_hit", 1);
            return Ok(Arc::clone(scene));
        }
    }
    crate::trace::count("scene3d_parse_cache_miss", 1);
    let parsed = Arc::new(Scene3dDocument::parse(scene_json).map_err(|e| format!("scene3d: {e}"))?);
    if let Ok(mut cache) = scene_parse_cache().lock() {
        cache.clock = cache.clock.wrapping_add(1);
        let clock = cache.clock;
        cache
            .entries
            .insert(hash, (scene_json.len(), Arc::clone(&parsed), clock));
        while cache.entries.len() > SCENE_PARSE_CACHE_MAX_ENTRIES {
            let Some(oldest) = cache
                .entries
                .iter()
                .min_by_key(|(_, (_, _, last_used))| *last_used)
                .map(|(key, _)| *key)
            else {
                break;
            };
            cache.entries.remove(&oldest);
        }
    }
    Ok(parsed)
}

fn scene_hash(scene_json: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in scene_json.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[allow(clippy::type_complexity)]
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

fn mesh_world_bounds(mesh: &CpuMesh) -> ([f32; 3], [f32; 3]) {
    let (local_min, local_max) = mesh.bounds();
    let Some(instances) = mesh.instances.as_ref().filter(|list| !list.is_empty()) else {
        return (local_min, local_max);
    };
    let corners = [
        [local_min[0], local_min[1], local_min[2]],
        [local_max[0], local_min[1], local_min[2]],
        [local_min[0], local_max[1], local_min[2]],
        [local_max[0], local_max[1], local_min[2]],
        [local_min[0], local_min[1], local_max[2]],
        [local_max[0], local_min[1], local_max[2]],
        [local_min[0], local_max[1], local_max[2]],
        [local_max[0], local_max[1], local_max[2]],
    ];
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for instance in instances {
        for corner in corners {
            let p = transform_point(instance.model, Vec3(corner)).0;
            for i in 0..3 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
        }
    }
    (min, max)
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
        let mut lod_buffers = Vec::new();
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
        lod_buffers.push(GpuLod {
            vertex,
            index,
            index_count: mesh.indices.len() as u32,
        });
        if let Some(low) = mesh.lod_low.as_deref() {
            let low_vertices = bytemuck_like_vertices(&low.vertices);
            let low_indices = bytemuck_like_indices(&low.indices);
            bytes = bytes
                .saturating_add(low_vertices.len())
                .saturating_add(low_indices.len());
            let low_vertex = device
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("or_render.scene3d.lod_vertex"),
                    contents: &low_vertices,
                    usage: wgpu::BufferUsages::VERTEX,
                });
            let low_index = device
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("or_render.scene3d.lod_index"),
                    contents: &low_indices,
                    usage: wgpu::BufferUsages::INDEX,
                });
            lod_buffers.push(GpuLod {
                vertex: low_vertex,
                index: low_index,
                index_count: low.indices.len() as u32,
            });
        }
        let (mesh_min, mesh_max) = mesh_world_bounds(mesh);
        for i in 0..3 {
            min[i] = min[i].min(mesh_min[i]);
            max[i] = max[i].max(mesh_max[i]);
        }
        let (instance_buffer, instance_count) =
            match mesh.instances.as_ref().filter(|list| !list.is_empty()) {
                Some(instances) => {
                    let data = instance_transform_bytes(instances);
                    bytes = bytes.saturating_add(data.len());
                    let buffer =
                        device
                            .device
                            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                                label: Some("or_render.scene3d.instance"),
                                contents: &data,
                                usage: wgpu::BufferUsages::VERTEX,
                            });
                    (Some(buffer), instances.len() as u32)
                }
                None => (None, 1),
            };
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
        let center = [
            (mesh_min[0] + mesh_max[0]) * 0.5,
            (mesh_min[1] + mesh_max[1]) * 0.5,
            (mesh_min[2] + mesh_max[2]) * 0.5,
        ];
        let radius = [
            mesh_max[0] - mesh_min[0],
            mesh_max[1] - mesh_min[1],
            mesh_max[2] - mesh_min[2],
        ]
        .iter()
        .map(|value| value * value)
        .sum::<f32>()
        .sqrt()
            * 0.5;
        gpu_meshes.push(GpuMesh {
            lods: lod_buffers,
            instance_buffer,
            instance_count,
            bind_group,
            texture_bind_group,
            _textures: owned_textures,
            center,
            radius,
            lod_distance: mesh.lod_distance,
            topology: mesh.topology,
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
        if object.animation.is_some() {
            return false;
        }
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

/// GPU textures one 3D frame renders through, acquired from a keyed pool.
///
/// The shadow map and the CPU readback buffer are only needed when the render
/// reads pixels back (export and the CPU paths); an interactive texture render
/// keeps the resolved picture on the GPU and skips both, so preview does not
/// hold a 16 MB depth map and an 8 MB mapped buffer per cached target set.
struct Scene3dTargets {
    _shadow_texture: Option<wgpu::Texture>,
    shadow_view: Option<wgpu::TextureView>,
    shadow_bind: Option<wgpu::BindGroup>,
    resolve_texture: wgpu::Texture,
    resolve_view: wgpu::TextureView,
    _color_texture: wgpu::Texture,
    color_view: wgpu::TextureView,
    _depth_texture: wgpu::Texture,
    depth_view: wgpu::TextureView,
    readback_buffer: Option<wgpu::Buffer>,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct Scene3dTargetKey {
    device: usize,
    width: u32,
    height: u32,
    sample_count: u32,
}

/// One set is enough: the target set is keyed by size and sample count, and a
/// render uses one at a time. Two sets meant two full MSAA/depth/shadow bundles
/// resident (measured 2026-12-28: ~98 MB each at 1080p with 4x MSAA).
const SCENE3D_TARGET_CACHE_MAX_SETS: usize = 1;

fn create_scene3d_targets(
    device: &RenderDevice,
    res: &Scene3dResources,
    width: u32,
    height: u32,
    sample_count: u32,
    want_shadow: bool,
    want_readback: bool,
) -> Scene3dTargets {
    let (shadow_texture, shadow_view, shadow_bind) = if want_shadow {
        let texture = device.device.create_texture(&wgpu::TextureDescriptor {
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
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind = device.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("or_render.scene3d.shadow_tex_bind"),
            layout: &res.shadow_tex_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&res.shadow_sampler),
                },
            ],
        });
        (Some(texture), Some(view), Some(bind))
    } else {
        (None, None, None)
    };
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
    let readback_buffer = want_readback.then(|| {
        let padded_bytes_per_row = align_row(width * 4);
        device.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("or_render.scene3d.readback"),
            size: padded_bytes_per_row as u64 * height as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        })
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

impl Scene3dTargetsGuard {
    fn shadow_bind(&self) -> &wgpu::BindGroup {
        self.targets
            .as_ref()
            .and_then(|targets| targets.shadow_bind.as_ref())
            .expect("a pixel render always acquires the shadow bind group")
    }

    fn readback_buffer(&self) -> &wgpu::Buffer {
        self.targets
            .as_ref()
            .and_then(|targets| targets.readback_buffer.as_ref())
            .expect("a pixel render always acquires the readback buffer")
    }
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

/// Drops the process-wide scene caches a closed project left behind.
///
/// The mesh cache holds up to 128 MB of uploaded meshes, the parse cache up to
/// eight validated scene documents and the target pool up to two sets of
/// MSAA/render-target textures per size. All of them are keyed by content, not
/// by project, so they survive a project closing and are charged to whatever is
/// open next. Measured 2026-12-28: closing a project returned to Home still
/// held ~900 MB of resident memory, much of it GPU and CPU buffers that outlived
/// the session. The next project rebuilds what it needs.
pub(crate) fn clear_scene_caches() {
    if let Ok(mut cache) = scene_mesh_cache().lock() {
        cache.entries.clear();
        cache.total_bytes = 0;
    }
    if let Ok(mut cache) = scene_parse_cache().lock() {
        cache.entries.clear();
    }
    if let Ok(mut pool) = scene3d_target_pool().lock() {
        pool.clear();
    }
}

/// Drops only the scene render-target sets (MSAA colour/depth, shadow map and
/// readback buffer), keeping meshes and parsed scenes. Called when playback
/// stops: the targets belong to the frames just shown, and the next play
/// rebuilds them — idle GEM after a stop fell from ~300 MB to the compositor
/// baseline once the targets were released (measured 2026-12-28).
pub(crate) fn clear_scene_target_pool() {
    if let Ok(mut pool) = scene3d_target_pool().lock() {
        pool.clear();
    }
}

/// Returns the reused targets for `key` only when they carry every resource the
/// caller needs: a texture render's set has no shadow map or readback buffer, so
/// a pixel render must build its own instead of borrowing an incomplete set.
fn acquire_scene3d_targets(
    device: &RenderDevice,
    res: &Scene3dResources,
    width: u32,
    height: u32,
    sample_count: u32,
    want_shadow: bool,
    want_readback: bool,
) -> Scene3dTargetsGuard {
    let key = Scene3dTargetKey {
        device: &device.device as *const wgpu::Device as usize,
        width,
        height,
        sample_count,
    };
    let existing = scene3d_target_pool().lock().ok().and_then(|mut pool| {
        let index = pool.iter().position(|(candidate, targets)| {
            *candidate == key
                && targets.shadow_view.is_some() == want_shadow
                && targets.readback_buffer.is_some() == want_readback
        })?;
        Some(pool.remove(index).1)
    });
    let targets = existing.unwrap_or_else(|| {
        create_scene3d_targets(
            device,
            res,
            width,
            height,
            sample_count,
            want_shadow,
            want_readback,
        )
    });
    Scene3dTargetsGuard {
        key,
        targets: Some(targets),
        recycle: true,
    }
}

fn vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: [wgpu::VertexAttribute; 6] = [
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
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 48,
            shader_location: 4,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x2,
            offset: 64,
            shader_location: 5,
        },
    ];
    wgpu::VertexBufferLayout {
        array_stride: VERTEX_STRIDE as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRS,
    }
}

fn instance_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: [wgpu::VertexAttribute; 8] = [
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 0,
            shader_location: 6,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 16,
            shader_location: 7,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 32,
            shader_location: 8,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 48,
            shader_location: 9,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 64,
            shader_location: 10,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 80,
            shader_location: 11,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 96,
            shader_location: 12,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 112,
            shader_location: 13,
        },
    ];
    wgpu::VertexBufferLayout {
        array_stride: 128,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &ATTRS,
    }
}

fn instance_transform_bytes(transforms: &[InstanceTransform]) -> Vec<u8> {
    let mut out = Vec::with_capacity(transforms.len() * 128);
    for transform in transforms {
        push_mat4(&mut out, transform.model);
        push_mat4(&mut out, transform.normal);
    }
    out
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
    env: &or_core::SceneEnvironment,
    aspect: f32,
) -> Vec<u8> {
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
    push_vec4(
        &mut out,
        [
            f32::from(mesh.texture_slots[0].uv_set),
            f32::from(mesh.texture_slots[1].uv_set),
            f32::from(mesh.texture_slots[2].uv_set),
            f32::from(mesh.texture_slots[3].uv_set),
        ],
    );
    push_vec4(
        &mut out,
        [f32::from(mesh.texture_slots[4].uv_set), 0.0, 0.0, 0.0],
    );
    for slot in &mesh.texture_slots {
        push_vec4(
            &mut out,
            [slot.offset[0], slot.offset[1], slot.scale[0], slot.scale[1]],
        );
        push_vec4(&mut out, [slot.rotation, 0.0, 0.0, 0.0]);
    }
    out
}

fn frustum_planes(m: Mat4) -> [[f32; 4]; 6] {
    let row = |r: usize| [m[0][r], m[1][r], m[2][r], m[3][r]];
    let (r0, r1, r2, r3) = (row(0), row(1), row(2), row(3));
    let add = |a: [f32; 4], b: [f32; 4]| [a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3]];
    let sub = |a: [f32; 4], b: [f32; 4]| [a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3]];
    let mut planes = [
        add(r3, r0),
        sub(r3, r0),
        add(r3, r1),
        sub(r3, r1),
        r2,
        sub(r3, r2),
    ];
    for plane in &mut planes {
        let len = (plane[0] * plane[0] + plane[1] * plane[1] + plane[2] * plane[2]).sqrt();
        if len > 1e-8 {
            for value in plane.iter_mut() {
                *value /= len;
            }
        }
    }
    planes
}

fn sphere_in_frustum(planes: &[[f32; 4]; 6], center: [f32; 3], radius: f32) -> bool {
    planes.iter().all(|plane| {
        plane[0] * center[0] + plane[1] * center[1] + plane[2] * center[2] + plane[3] >= -radius
    })
}

fn choose_lod_index(mesh: &GpuMesh, camera_position: Vec3, options: &Scene3dOptions) -> usize {
    if !options.lod || mesh.lods.len() < 2 {
        return 0;
    }
    let distance = Vec3(mesh.center).sub(camera_position).len();
    if distance > mesh.lod_distance { 1 } else { 0 }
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
    render_scene_json_impl(
        device,
        scene_json,
        time_seconds,
        width,
        height,
        base_dir,
        Scene3dOptions::default(),
        4,
    )
}

/// Render with explicit optimisation switches (used by benchmarks and
/// image-parity checks).
pub fn render_scene_json_with_options(
    device: &RenderDevice,
    scene_json: &str,
    time_seconds: f64,
    width: u32,
    height: u32,
    base_dir: Option<&std::path::Path>,
    options: Scene3dOptions,
) -> Result<Vec<u8>, RenderError> {
    render_scene_json_impl(
        device,
        scene_json,
        time_seconds,
        width,
        height,
        base_dir,
        options,
        4,
    )
}

/// Render with an explicit MSAA sample count, used by the Web preview relay so
/// small preset frames do not pay 4x MSAA while export and Desktop keep 4x.
#[allow(clippy::too_many_arguments)]
pub fn render_scene_json_with_samples(
    device: &RenderDevice,
    scene_json: &str,
    time_seconds: f64,
    width: u32,
    height: u32,
    base_dir: Option<&std::path::Path>,
    options: Scene3dOptions,
    sample_count: u32,
) -> Result<Vec<u8>, RenderError> {
    render_scene_json_impl(
        device,
        scene_json,
        time_seconds,
        width,
        height,
        base_dir,
        options,
        sample_count.max(1),
    )
}

/// A 3D scene frame held on the render device, ready to bind as a
/// `CompositorLayer::Texture` without a readback or an upload.
pub struct Scene3dTexture {
    texture: wgpu::Texture,
    width: u32,
    height: u32,
}

impl Scene3dTexture {
    pub fn texture(&self) -> &wgpu::Texture {
        &self.texture
    }

    pub const fn width(&self) -> u32 {
        self.width
    }

    pub const fn height(&self) -> u32 {
        self.height
    }

    #[allow(dead_code)]
    pub(crate) fn into_texture(self) -> wgpu::Texture {
        self.texture
    }
}

/// Renders one 3D scene frame into a `wgpu::Texture` on the same device,
/// without the CPU round trip.
///
/// The resolved MSAA picture is copied (GPU → GPU) into an owned `Rgba8Unorm`
/// texture the caller can bind straight into the compositor as a
/// `TextureVideoLayer`. No `poll(Wait)`, no 8.3 MB map, no 8.3 MB re-upload.
/// The pixel layout is identical to `render_scene3d_with_samples`: same
/// Rgba8Unorm resolve target, same orientation, same MSAA samples.
pub fn render_scene_texture(
    device: &RenderDevice,
    scene_json: &str,
    time_seconds: f64,
    width: u32,
    height: u32,
    base_dir: Option<&std::path::Path>,
    sample_count: u32,
) -> Result<Scene3dTexture, RenderError> {
    match render_scene_json_impl_sink(
        device,
        scene_json,
        time_seconds,
        width,
        height,
        base_dir,
        Scene3dOptions::default(),
        sample_count.max(1),
        Scene3dSink::Texture,
    )? {
        Scene3dRendered::Texture(texture) => Ok(Scene3dTexture {
            texture,
            width,
            height,
        }),
        Scene3dRendered::Pixels(_) => unreachable!("a texture sink returns a texture"),
    }
}

/// What a 3D render handed back: CPU pixels (the classic path) or the resolved
/// picture left on the GPU (the zero-copy path).
enum Scene3dRendered {
    Pixels(Vec<u8>),
    Texture(wgpu::Texture),
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Scene3dSink {
    Pixels,
    Texture,
}

#[allow(clippy::too_many_arguments)]
fn render_scene_json_impl(
    device: &RenderDevice,
    scene_json: &str,
    time_seconds: f64,
    width: u32,
    height: u32,
    base_dir: Option<&std::path::Path>,
    options: Scene3dOptions,
    sample_count: u32,
) -> Result<Vec<u8>, RenderError> {
    match render_scene_json_impl_sink(
        device,
        scene_json,
        time_seconds,
        width,
        height,
        base_dir,
        options,
        sample_count,
        Scene3dSink::Pixels,
    )? {
        Scene3dRendered::Pixels(pixels) => Ok(pixels),
        Scene3dRendered::Texture(_) => unreachable!("a pixel sink returns pixels"),
    }
}

#[allow(clippy::too_many_arguments)]
fn render_scene_json_impl_sink(
    device: &RenderDevice,
    scene_json: &str,
    time_seconds: f64,
    width: u32,
    height: u32,
    base_dir: Option<&std::path::Path>,
    options: Scene3dOptions,
    sample_count: u32,
    sink: Scene3dSink,
) -> Result<Scene3dRendered, RenderError> {
    let timing_started = std::time::Instant::now();
    let trace = crate::trace::start();
    let scene = parse_scene_cached(scene_json)
        .map_err(|message| RenderError::FrameDescriptor { message })?;
    if width == 0 || height == 0 || width > 7680 || height > 4320 {
        return Err(RenderError::InvalidSourceFrame);
    }
    let time_ms = (time_seconds.max(0.0) * 1000.0).min(scene.duration_ms as f64);
    let camera = scene.camera_at(time_ms);
    let environment = scene.environment_at(time_ms);
    crate::trace::record_at("scene3d_parse", trace);

    let fully_static = scene_geometry_is_static(&scene, base_dir);
    let mesh_key = SceneMeshKey {
        device: &device.device as *const wgpu::Device as usize,
        scene_hash: scene_hash(scene_json),
        scene_len: scene_json.len(),
        base_dir: base_dir.map(std::path::Path::to_path_buf),
        instancing: options.instancing,
        lod: options.lod,
        static_only: !fully_static,
    };
    let trace = crate::trace::start();
    let res = resources(&device.device, &device.queue, sample_count);
    crate::trace::record_at("scene3d_setup", trace);
    let (static_holder, static_bounds) =
        if let Some((cached, bounds)) = cached_scene_meshes(&mesh_key) {
            crate::trace::count("scene3d_mesh_cache_hit", 1);
            (cached, bounds)
        } else {
            crate::trace::count("scene3d_mesh_cache_miss", 1);
            let trace = crate::trace::start();
            let meshes = if fully_static {
                push_scene_meshes(&scene, time_ms, base_dir, &options)
            } else {
                let static_objects: Vec<&SceneObject> = scene
                    .objects
                    .iter()
                    .filter(|object| !object_has_dynamic_animation(object, base_dir))
                    .collect();
                push_scene_objects(&scene, &static_objects, 0.0, base_dir, &options)
            }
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
            store_scene_meshes(mesh_key.clone(), Arc::clone(&built), bounds, bytes);
            (built, bounds)
        };
    let (dynamic_holder, bounds) = if fully_static {
        (Vec::new(), static_bounds)
    } else {
        let dynamic_objects: Vec<&SceneObject> = scene
            .objects
            .iter()
            .filter(|object| object_has_dynamic_animation(object, base_dir))
            .collect();
        if dynamic_objects.is_empty() {
            (Vec::new(), static_bounds)
        } else {
            let trace = crate::trace::start();
            let meshes = push_scene_objects(&scene, &dynamic_objects, time_ms, base_dir, &options)
                .map_err(|message| RenderError::FrameDescriptor { message })?;
            crate::trace::record_at("scene3d_dynamic_meshes", trace);
            let trace = crate::trace::start();
            let (built, dynamic_bounds, _bytes) = upload_scene_meshes(device, &res, &meshes);
            crate::trace::count("scene3d_dynamic_mesh_upload", 1);
            crate::trace::record_at("scene3d_dynamic_upload", trace);
            let union = (
                [
                    static_bounds.0[0].min(dynamic_bounds.0[0]),
                    static_bounds.0[1].min(dynamic_bounds.0[1]),
                    static_bounds.0[2].min(dynamic_bounds.0[2]),
                ],
                [
                    static_bounds.1[0].max(dynamic_bounds.1[0]),
                    static_bounds.1[1].max(dynamic_bounds.1[1]),
                    static_bounds.1[2].max(dynamic_bounds.1[2]),
                ],
            );
            (built, union)
        }
    };
    let gpu_meshes: Vec<&GpuMesh> = static_holder.iter().chain(dynamic_holder.iter()).collect();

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
        environment.sun_direction[0],
        environment.sun_direction[1],
        environment.sun_direction[2],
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
    let scene_radius = (diagonal * 0.5).max(1.0);
    let focus = Vec3::new(camera.target[0], camera.target[1], camera.target[2]);
    let camera_distance = Vec3::new(camera.position[0], camera.position[1], camera.position[2])
        .sub(focus)
        .len();
    let radius = (camera_distance * 1.15).clamp(2.0, scene_radius.max(2.0));
    let shadow_center = focus;
    let light_eye = shadow_center.add(sun_dir.mul(radius * 2.4));
    let light_up = if sun_dir.0[1].abs() > 0.92 {
        Vec3::new(0.0, 0.0, 1.0)
    } else {
        Vec3::new(0.0, 1.0, 0.0)
    };
    let light_view = mat4_look_at(light_eye, shadow_center, light_up);
    let extent = radius * 1.15;
    let light_proj = mat4_ortho(-extent, extent, -extent, extent, 0.1, radius * 4.5 + 10.0);
    let light_view_proj = mat4_mul(light_proj, light_view);
    let _ = center;

    let scene_bytes = scene_uniform_bytes(view_proj, light_view_proj, camera, &environment, aspect);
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
    let pixel_sink = sink == Scene3dSink::Pixels;
    // The main pass binds the shadow map at group 2 for every mesh, so the
    // texture sink keeps the shadow map (a 3D preview still has shadows); only
    // the CPU readback buffer is dropped, since the zero-copy sink never maps
    // pixels back.
    let mut targets =
        acquire_scene3d_targets(device, &res, width, height, sample_count, true, pixel_sink);
    crate::trace::record_at("scene3d_targets", trace);

    let camera_position = Vec3::new(camera.position[0], camera.position[1], camera.position[2]);
    let view_planes = frustum_planes(view_proj);
    let light_planes = frustum_planes(light_view_proj);
    let main_visible: Vec<usize> = gpu_meshes
        .iter()
        .enumerate()
        .filter(|(_, mesh)| {
            !options.frustum_culling || sphere_in_frustum(&view_planes, mesh.center, mesh.radius)
        })
        .map(|(index, _)| index)
        .collect();
    let shadow_visible: Vec<usize> = if options.shadows {
        gpu_meshes
            .iter()
            .enumerate()
            .filter(|(_, mesh)| {
                !mesh.blend
                    && mesh.topology == PrimitiveTopology3d::Triangles
                    && (!options.frustum_culling
                        || sphere_in_frustum(&light_planes, mesh.center, mesh.radius))
            })
            .map(|(index, _)| index)
            .collect()
    } else {
        Vec::new()
    };
    let mut blend_order: Vec<usize> = main_visible
        .iter()
        .copied()
        .filter(|index| {
            gpu_meshes[*index].blend
                && gpu_meshes[*index].topology == PrimitiveTopology3d::Triangles
        })
        .collect();
    blend_order.sort_by(|a, b| {
        let da = Vec3(gpu_meshes[*a].center).sub(camera_position).len();
        let db = Vec3(gpu_meshes[*b].center).sub(camera_position).len();
        db.partial_cmp(&da).unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut stats = Scene3dFrameStats {
        meshes_total: gpu_meshes.len() as u64,
        meshes_culled: (gpu_meshes.len() - main_visible.len()) as u64,
        shadow_draw_calls: shadow_visible.len() as u64,
        ..Default::default()
    };
    for index in &main_visible {
        let mesh = &gpu_meshes[*index];
        let lod = choose_lod_index(mesh, camera_position, &options);
        let primitives = match mesh.topology {
            PrimitiveTopology3d::Triangles => mesh.lods[lod].index_count as u64 / 3,
            PrimitiveTopology3d::Lines => mesh.lods[lod].index_count as u64 / 2,
            PrimitiveTopology3d::Points => mesh.lods[lod].index_count as u64,
        };
        stats.main_draw_calls += 1;
        stats.instances_drawn += mesh.instance_count as u64;
        stats.triangles_drawn += primitives * mesh.instance_count as u64;
    }
    stats.triangles_total = gpu_meshes
        .iter()
        .map(|mesh| {
            let primitives = match mesh.topology {
                PrimitiveTopology3d::Triangles => mesh.lods[0].index_count as u64 / 3,
                PrimitiveTopology3d::Lines => mesh.lods[0].index_count as u64 / 2,
                PrimitiveTopology3d::Points => mesh.lods[0].index_count as u64,
            };
            primitives * mesh.instance_count as u64
        })
        .sum();

    let trace = crate::trace::start();
    let mut encoder = device
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("or_render.scene3d.encoder"),
        });
    // Shadow pass. A texture render keeps the picture on the GPU and draws no
    // shadow map: the preview path has no depth attachment to hold one.
    if let Some(shadow_view) = targets.shadow_view.as_ref() {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("or_render.scene3d.shadow_pass"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: shadow_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        if options.shadows {
            pass.set_pipeline(&res.shadow_pipeline);
            pass.set_bind_group(0, &shadow_uniform_bind, &[]);
            for &index in &shadow_visible {
                let mesh = &gpu_meshes[index];
                let lod = &mesh.lods[0];
                pass.set_bind_group(1, &mesh.bind_group, &[]);
                pass.set_vertex_buffer(0, lod.vertex.slice(..));
                pass.set_vertex_buffer(
                    1,
                    mesh.instance_buffer
                        .as_ref()
                        .unwrap_or(&res.identity_instance_buffer)
                        .slice(..),
                );
                pass.set_index_buffer(lod.index.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..lod.index_count, 0, 0..mesh.instance_count);
            }
        }
    }
    crate::trace::record_at("scene3d_shadow_record", trace);
    let trace = crate::trace::start();
    // Main pass.
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("or_render.scene3d.main_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                // With MSAA the pass renders into the multisampled texture and
                // resolves into `resolve_texture`; with 1x there is no resolve,
                // so the pass must draw directly into the texture that is
                // copied back. Drawing into `color_view` and copying the
                // untouched resolve texture returned an all-black 3D frame for
                // every Web-only (1x MSAA) preview.
                view: if sample_count > 1 {
                    &targets.color_view
                } else {
                    &targets.resolve_view
                },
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
        pass.set_bind_group(2, targets.shadow_bind(), &[]);
        for &index in &main_visible {
            let mesh = &gpu_meshes[index];
            if mesh.blend && mesh.topology == PrimitiveTopology3d::Triangles {
                continue;
            }
            let lod_index = choose_lod_index(mesh, camera_position, &options);
            let lod = &mesh.lods[lod_index];
            let pipeline = match mesh.topology {
                PrimitiveTopology3d::Lines => &res.mesh_lines_pipeline,
                PrimitiveTopology3d::Points => &res.mesh_points_pipeline,
                PrimitiveTopology3d::Triangles => {
                    if mesh.double_sided {
                        &res.mesh_two_sided_pipeline
                    } else {
                        &res.mesh_pipeline
                    }
                }
            };
            pass.set_pipeline(pipeline);
            pass.set_bind_group(1, &mesh.bind_group, &[]);
            pass.set_bind_group(3, &mesh.texture_bind_group, &[]);
            pass.set_vertex_buffer(0, lod.vertex.slice(..));
            pass.set_vertex_buffer(
                1,
                mesh.instance_buffer
                    .as_ref()
                    .unwrap_or(&res.identity_instance_buffer)
                    .slice(..),
            );
            pass.set_index_buffer(lod.index.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..lod.index_count, 0, 0..mesh.instance_count);
        }
        for index in blend_order {
            let mesh = &gpu_meshes[index];
            let lod_index = choose_lod_index(mesh, camera_position, &options);
            let lod = &mesh.lods[lod_index];
            let pipeline = if mesh.double_sided {
                &res.mesh_blend_two_sided_pipeline
            } else {
                &res.mesh_blend_pipeline
            };
            pass.set_pipeline(pipeline);
            pass.set_bind_group(1, &mesh.bind_group, &[]);
            pass.set_bind_group(3, &mesh.texture_bind_group, &[]);
            pass.set_vertex_buffer(0, lod.vertex.slice(..));
            pass.set_vertex_buffer(
                1,
                mesh.instance_buffer
                    .as_ref()
                    .unwrap_or(&res.identity_instance_buffer)
                    .slice(..),
            );
            pass.set_index_buffer(lod.index.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..lod.index_count, 0, 0..mesh.instance_count);
        }
    }
    store_last_frame_stats(stats);

    crate::trace::record_at("scene3d_main_record", trace);

    let trace = crate::trace::start();
    let padded_bytes_per_row = align_row(width * 4);
    // The zero-copy sink copies the resolved picture into an owned texture on
    // the same device; the pixel sink copies it into the mapped readback buffer.
    let texture_output = if sink == Scene3dSink::Texture {
        Some(device.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("or_render.scene3d.output"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        }))
    } else {
        None
    };
    if let Some(output) = texture_output.as_ref() {
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &targets.resolve_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: output,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
    } else {
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &targets.resolve_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: targets.readback_buffer(),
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
    }
    let command_buffer = encoder.finish();
    crate::trace::record_at("scene3d_encode", trace);
    let trace = crate::trace::start();
    let submission = device.queue.submit(Some(command_buffer));
    crate::trace::record_at("scene3d_submit", trace);
    // Everything up to queue submission is the render half; what follows waits
    // for the GPU and copies the picture back to the CPU.
    let render_ms = timing_started.elapsed().as_secs_f64() * 1000.0;
    if let Some(output) = texture_output {
        // Handed back as it is: the compositor binds this texture on the same
        // queue, so the copy is ordered before any read of it. No poll(Wait),
        // no map, no upload.
        let readback_ms = 0.0;
        store_last_frame_timing((render_ms, readback_ms));
        return Ok(Scene3dRendered::Texture(output));
    }
    let readback_started = std::time::Instant::now();

    let trace = crate::trace::start();
    let slice = targets.readback_buffer().slice(..);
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
    targets.readback_buffer().unmap();
    drop(targets);
    crate::trace::record_at("scene3d_readback_copy", trace);
    store_last_frame_timing((render_ms, readback_started.elapsed().as_secs_f64() * 1000.0));
    Ok(Scene3dRendered::Pixels(pixels))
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
        for value in vertex.tangent {
            out.extend_from_slice(&value.to_le_bytes());
        }
        for value in vertex.uv2 {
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

    /// Render with explicit optimisation switches for benchmarks and parity checks.
    pub fn render_scene3d_with_options(
        &self,
        scene_json: &str,
        time_seconds: f64,
        width: u32,
        height: u32,
        base_dir: Option<&std::path::Path>,
        options: Scene3dOptions,
    ) -> Result<Vec<u8>, RenderError> {
        render_scene_json_with_options(
            self,
            scene_json,
            time_seconds,
            width,
            height,
            base_dir,
            options,
        )
    }

    /// Render one authored 3D scene frame into an owned `wgpu::Texture` on the
    /// same device, without a CPU readback (see [`render_scene_texture`]).
    pub fn render_scene3d_texture(
        &self,
        scene_json: &str,
        time_seconds: f64,
        width: u32,
        height: u32,
        base_dir: Option<&std::path::Path>,
        sample_count: u32,
    ) -> Result<Scene3dTexture, RenderError> {
        render_scene_texture(
            self,
            scene_json,
            time_seconds,
            width,
            height,
            base_dir,
            sample_count,
        )
    }

    /// Render with an explicit MSAA sample count (Web preview quality switch).
    pub fn render_scene3d_with_samples(
        &self,
        scene_json: &str,
        time_seconds: f64,
        width: u32,
        height: u32,
        base_dir: Option<&std::path::Path>,
        sample_count: u32,
    ) -> Result<Vec<u8>, RenderError> {
        render_scene_json_with_samples(
            self,
            scene_json,
            time_seconds,
            width,
            height,
            base_dir,
            Scene3dOptions::default(),
            sample_count,
        )
    }
}

/// Measured per-object facts used by component-manifest validation.
pub fn scene3d_object_facts(
    scene_json: &str,
    base_dir: Option<&Path>,
) -> Result<Vec<or_core::SceneObjectFacts>, String> {
    let scene = Scene3dDocument::parse(scene_json).map_err(|error| error.to_string())?;
    let options = Scene3dOptions::default();
    let mut facts = Vec::new();
    collect_object_facts(
        &scene,
        &scene.objects,
        None,
        &[],
        mat4_identity(),
        base_dir,
        &options,
        &mut facts,
    )?;
    Ok(facts)
}

#[allow(clippy::too_many_arguments)]
fn collect_object_facts(
    scene: &Scene3dDocument,
    objects: &[SceneObject],
    parent: Option<&str>,
    ancestors: &[String],
    parent_world: Mat4,
    base_dir: Option<&Path>,
    options: &Scene3dOptions,
    out: &mut Vec<or_core::SceneObjectFacts>,
) -> Result<(), String> {
    for object in objects {
        let mut own = object.clone();
        own.children.clear();
        let mut meshes = Vec::new();
        push_object(
            &own,
            parent_world,
            scene,
            0.0,
            base_dir,
            0,
            &mut meshes,
            options,
        )?;
        let world = mat4_mul(parent_world, object_local_matrix(object, 0.0));
        let mut min = [f32::MAX; 3];
        let mut max = [f32::MIN; 3];
        let mut has_bounds = false;
        for mesh in &meshes {
            let (mesh_min, mesh_max) = mesh_world_bounds(mesh);
            has_bounds = true;
            for i in 0..3 {
                min[i] = min[i].min(mesh_min[i]);
                max[i] = max[i].max(mesh_max[i]);
            }
        }
        let material = object.material_or_default();
        let material_facts = if let Some(mesh) = meshes.first() {
            or_core::ObjectMaterialFacts {
                has_material: object.material.is_some()
                    || matches!(object.kind, SceneObjectKind::Model),
                base_color: mesh.color,
                metallic: mesh.metallic,
                roughness: mesh.roughness,
                alpha: mesh.alpha,
                alpha_mode: match mesh.alpha_mode {
                    BlendMode3d::Opaque => "opaque",
                    BlendMode3d::Mask => "mask",
                    BlendMode3d::Blend => "blend",
                }
                .to_owned(),
                double_sided: mesh.double_sided,
                unlit: mesh.unlit,
                emissive_strength: mesh.emissive_strength,
                has_base_texture: mesh.base_texture.is_some(),
                has_normal_texture: mesh.normal_texture.is_some(),
                has_emissive_texture: mesh.emissive_texture.is_some(),
            }
        } else {
            or_core::ObjectMaterialFacts {
                has_material: object.material.is_some()
                    || matches!(object.kind, SceneObjectKind::Model),
                base_color: material.base_color,
                metallic: material.metallic,
                roughness: material.roughness,
                alpha: material.alpha,
                alpha_mode: match material.alpha_mode {
                    or_core::SceneAlphaMode::Opaque => "opaque",
                    or_core::SceneAlphaMode::Mask => "mask",
                    or_core::SceneAlphaMode::Blend => "blend",
                }
                .to_owned(),
                double_sided: material.double_sided,
                unlit: material.unlit,
                emissive_strength: material.emissive_strength,
                has_base_texture: material.base_color_texture.is_some(),
                has_normal_texture: material.normal_texture.is_some(),
                has_emissive_texture: material.emissive_texture.is_some(),
            }
        };
        let kind = serde_json::to_value(object.kind)
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_else(|| format!("{:?}", object.kind).to_lowercase());
        let geometry_type = object
            .geometry
            .as_ref()
            .and_then(|geometry| serde_json::to_value(geometry).ok())
            .and_then(|value| {
                value
                    .get("type")
                    .and_then(|kind| kind.as_str())
                    .map(str::to_owned)
            });
        out.push(or_core::SceneObjectFacts {
            id: object.id.clone(),
            parent: parent.map(str::to_owned),
            ancestors: ancestors.to_vec(),
            role: object.role.clone(),
            kind,
            geometry_type,
            bounds_min: has_bounds.then_some(min),
            bounds_max: has_bounds.then_some(max),
            material: material_facts,
        });
        let mut child_ancestors = ancestors.to_vec();
        child_ancestors.push(object.id.clone());
        collect_object_facts(
            scene,
            &object.children,
            Some(&object.id),
            &child_ancestors,
            world,
            base_dir,
            options,
            out,
        )?;
    }
    Ok(())
}

/// Validate a `or.component-manifest/1` document against the real scene.
pub fn validate_scene3d_manifest(
    scene_json: &str,
    manifest_json: &str,
    base_dir: Option<&Path>,
) -> Result<or_core::ManifestReport, String> {
    let manifest =
        or_core::ComponentManifest::parse(manifest_json).map_err(|error| error.to_string())?;
    let facts = scene3d_object_facts(scene_json, base_dir)?;
    or_core::validate_component_manifest(&manifest, &facts).map_err(|error| error.to_string())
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
    let meshes = push_scene_meshes(&scene, 0.0, base_dir, &Scene3dOptions::default())?;
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for mesh in &meshes {
        let (mesh_min, mesh_max) = mesh_world_bounds(mesh);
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
    let meshes = push_scene_meshes(&scene, 0.0, base_dir, &Scene3dOptions::default())?;
    let mut vertices = 0usize;
    let mut triangles = 0usize;
    let mut blend = 0usize;
    let mut double_sided = 0usize;
    let mut textured = 0usize;
    let mut instanced = 0usize;
    let mut instances = 0usize;
    let mut lod_meshes = 0usize;
    for mesh in &meshes {
        let count = mesh.instances.as_ref().map_or(1, Vec::len);
        vertices += mesh.vertices.len() * count;
        let primitives = match mesh.topology {
            PrimitiveTopology3d::Triangles => mesh.indices.len() / 3,
            PrimitiveTopology3d::Lines => mesh.indices.len() / 2,
            PrimitiveTopology3d::Points => mesh.indices.len(),
        };
        triangles += primitives * count;
        instances += count;
        if count > 1 {
            instanced += 1;
        }
        if mesh.lod_low.is_some() {
            lod_meshes += 1;
        }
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
        "draw_calls_estimate": meshes.len(),
        "instanced_meshes": instanced,
        "instances": instances,
        "lod_meshes": lod_meshes,
        "vertices": vertices,
        "triangles": triangles,
        "blend_meshes": blend,
        "double_sided_meshes": double_sided,
        "textured_meshes": textured,
    }))
}
