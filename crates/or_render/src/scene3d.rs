//! Native wgpu 3D scene renderer for OR.
//!
//! Renders an `or_core::Scene3dDocument` to tightly-packed RGBA at an exact time.
//! The same function serves preview frames and export compositing.
//!
//! Derived in spirit from Three.js's PBR / shadow / glTF scene semantics (MIT);
//! the implementation here is native WGSL/Rust.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use or_core::scene3d::{CameraPose, Scene3dDocument, SceneObject, SceneObjectKind};
use wgpu::util::DeviceExt;

use crate::{RenderDevice, RenderError};

const SHADOW_SIZE: u32 = 2048;

type Mat4 = [[f32; 4]; 4];

#[derive(Clone, Copy, Debug, Default)]
struct Vec3([f32; 3]);

impl Vec3 {
    fn new(x: f32, y: f32, z: f32) -> Self {
        Self([x, y, z])
    }
    fn add(self, o: Self) -> Self {
        Self([self.0[0] + o.0[0], self.0[1] + o.0[1], self.0[2] + o.0[2]])
    }
    fn sub(self, o: Self) -> Self {
        Self([self.0[0] - o.0[0], self.0[1] - o.0[1], self.0[2] - o.0[2]])
    }
    fn mul(self, s: f32) -> Self {
        Self([self.0[0] * s, self.0[1] * s, self.0[2] * s])
    }
    fn dot(self, o: Self) -> f32 {
        self.0[0] * o.0[0] + self.0[1] * o.0[1] + self.0[2] * o.0[2]
    }
    fn cross(self, o: Self) -> Self {
        Self([
            self.0[1] * o.0[2] - self.0[2] * o.0[1],
            self.0[2] * o.0[0] - self.0[0] * o.0[2],
            self.0[0] * o.0[1] - self.0[1] * o.0[0],
        ])
    }
    fn len(self) -> f32 {
        self.dot(self).sqrt()
    }
    fn normalized(self) -> Self {
        let l = self.len();
        if l <= 1e-8 {
            Vec3::new(0.0, 0.0, 1.0)
        } else {
            self.mul(1.0 / l)
        }
    }
}

fn mat4_identity() -> Mat4 {
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn mat4_mul(a: Mat4, b: Mat4) -> Mat4 {
    let mut out = [[0.0; 4]; 4];
    for col in 0..4 {
        for row in 0..4 {
            let mut sum = 0.0;
            for k in 0..4 {
                sum += a[k][row] * b[col][k];
            }
            out[col][row] = sum;
        }
    }
    out
}

fn mat4_translate(x: f32, y: f32, z: f32) -> Mat4 {
    let mut m = mat4_identity();
    m[3] = [x, y, z, 1.0];
    m
}

fn mat4_scale(x: f32, y: f32, z: f32) -> Mat4 {
    let mut m = mat4_identity();
    m[0][0] = x;
    m[1][1] = y;
    m[2][2] = z;
    m
}

fn mat4_rot_x(deg: f32) -> Mat4 {
    let (s, c) = deg.to_radians().sin_cos();
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, c, s, 0.0],
        [0.0, -s, c, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn mat4_rot_y(deg: f32) -> Mat4 {
    let (s, c) = deg.to_radians().sin_cos();
    [
        [c, 0.0, -s, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [s, 0.0, c, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn mat4_rot_z(deg: f32) -> Mat4 {
    let (s, c) = deg.to_radians().sin_cos();
    [
        [c, s, 0.0, 0.0],
        [-s, c, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn mat4_from_transform(position: [f32; 3], rotation: [f32; 3], scale: [f32; 3]) -> Mat4 {
    let t = mat4_translate(position[0], position[1], position[2]);
    let r = mat4_mul(
        mat4_rot_z(rotation[2]),
        mat4_mul(mat4_rot_y(rotation[1]), mat4_rot_x(rotation[0])),
    );
    let s = mat4_scale(scale[0], scale[1], scale[2]);
    mat4_mul(t, mat4_mul(r, s))
}

fn mat4_look_at(eye: Vec3, target: Vec3, up: Vec3) -> Mat4 {
    let f = target.sub(eye).normalized();
    let s = f.cross(up).normalized();
    let u = s.cross(f);
    [
        [s.0[0], u.0[0], -f.0[0], 0.0],
        [s.0[1], u.0[1], -f.0[1], 0.0],
        [s.0[2], u.0[2], -f.0[2], 0.0],
        [-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0],
    ]
}

fn mat4_perspective(fov_deg: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / ((fov_deg.to_radians() * 0.5).tan());
    [
        [f / aspect.max(1e-4), 0.0, 0.0, 0.0],
        [0.0, f, 0.0, 0.0],
        [0.0, 0.0, far / (near - far), -1.0],
        [0.0, 0.0, near * far / (near - far), 0.0],
    ]
}

fn mat4_ortho(left: f32, right: f32, bottom: f32, top: f32, near: f32, far: f32) -> Mat4 {
    [
        [2.0 / (right - left), 0.0, 0.0, 0.0],
        [0.0, 2.0 / (top - bottom), 0.0, 0.0],
        [0.0, 0.0, 1.0 / (near - far), 0.0],
        [
            -(right + left) / (right - left),
            -(top + bottom) / (top - bottom),
            near / (near - far),
            1.0,
        ],
    ]
}

fn transform_point(m: Mat4, p: Vec3) -> Vec3 {
    let x = m[0][0] * p.0[0] + m[1][0] * p.0[1] + m[2][0] * p.0[2] + m[3][0];
    let y = m[0][1] * p.0[0] + m[1][1] * p.0[1] + m[2][1] * p.0[2] + m[3][1];
    let z = m[0][2] * p.0[0] + m[1][2] * p.0[1] + m[2][2] * p.0[2] + m[3][2];
    Vec3::new(x, y, z)
}

fn transform_normal(m: Mat4, n: Vec3) -> Vec3 {
    // Rotation/scale part; normalized after transform (adequate for rigid + uniform scale).
    let x = m[0][0] * n.0[0] + m[1][0] * n.0[1] + m[2][0] * n.0[2];
    let y = m[0][1] * n.0[0] + m[1][1] * n.0[1] + m[2][1] * n.0[2];
    let z = m[0][2] * n.0[0] + m[1][2] * n.0[1] + m[2][2] * n.0[2];
    Vec3::new(x, y, z).normalized()
}

#[derive(Clone, Copy, Debug)]
struct Vertex {
    position: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
}

#[derive(Clone, Debug)]
struct CpuTexture {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

#[derive(Clone, Debug)]
struct CpuMesh {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
    color: [f32; 3],
    metallic: f32,
    roughness: f32,
    emissive: f32,
    base_texture: Option<std::sync::Arc<CpuTexture>>,
    orm_texture: Option<std::sync::Arc<CpuTexture>>,
}

impl CpuMesh {
    fn new(color: [f32; 3], metallic: f32, roughness: f32, emissive: f32) -> Self {
        Self {
            vertices: Vec::new(),
            indices: Vec::new(),
            color,
            metallic,
            roughness,
            emissive,
            base_texture: None,
            orm_texture: None,
        }
    }

    fn push_triangle(&mut self, a: Vec3, b: Vec3, c: Vec3) {
        let n = b.sub(a).cross(c.sub(a)).normalized();
        let base = self.vertices.len() as u32;
        for (p, uv) in [(a, [0.0, 0.0]), (b, [1.0, 0.0]), (c, [0.5, 1.0])] {
            self.vertices.push(Vertex {
                position: p.0,
                normal: n.0,
                uv,
            });
        }
        self.indices.extend([base, base + 1, base + 2]);
    }

    fn push_quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3) {
        let n = b.sub(a).cross(c.sub(a)).normalized();
        let base = self.vertices.len() as u32;
        for (p, uv) in [
            (a, [0.0, 0.0]),
            (b, [1.0, 0.0]),
            (c, [1.0, 1.0]),
            (d, [0.0, 1.0]),
        ] {
            self.vertices.push(Vertex {
                position: p.0,
                normal: n.0,
                uv,
            });
        }
        self.indices
            .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    fn push_quad_flat(&mut self, points: [Vec3; 4], normal: Vec3) {
        let base = self.vertices.len() as u32;
        for (p, uv) in points
            .into_iter()
            .zip([[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]])
        {
            self.vertices.push(Vertex {
                position: p.0,
                normal: normal.normalized().0,
                uv,
            });
        }
        self.indices
            .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    fn add_transformed_box(&mut self, m: Mat4, center: [f32; 3], size: [f32; 3], bevel: bool) {
        let hx = size[0] * 0.5;
        let hy = size[1] * 0.5;
        let hz = size[2] * 0.5;
        let c = |x: f32, y: f32, z: f32| {
            transform_point(m, Vec3::new(center[0] + x, center[1] + y, center[2] + z))
        };
        let faces = [
            (
                [
                    c(-hx, -hy, hz),
                    c(hx, -hy, hz),
                    c(hx, hy, hz),
                    c(-hx, hy, hz),
                ],
                Vec3::new(0.0, 0.0, 1.0),
            ),
            (
                [
                    c(hx, -hy, -hz),
                    c(-hx, -hy, -hz),
                    c(-hx, hy, -hz),
                    c(hx, hy, -hz),
                ],
                Vec3::new(0.0, 0.0, -1.0),
            ),
            (
                [
                    c(hx, -hy, hz),
                    c(hx, -hy, -hz),
                    c(hx, hy, -hz),
                    c(hx, hy, hz),
                ],
                Vec3::new(1.0, 0.0, 0.0),
            ),
            (
                [
                    c(-hx, -hy, -hz),
                    c(-hx, -hy, hz),
                    c(-hx, hy, hz),
                    c(-hx, hy, -hz),
                ],
                Vec3::new(-1.0, 0.0, 0.0),
            ),
            (
                [
                    c(-hx, hy, hz),
                    c(hx, hy, hz),
                    c(hx, hy, -hz),
                    c(-hx, hy, -hz),
                ],
                Vec3::new(0.0, 1.0, 0.0),
            ),
            (
                [
                    c(-hx, -hy, -hz),
                    c(hx, -hy, -hz),
                    c(hx, -hy, hz),
                    c(-hx, -hy, hz),
                ],
                Vec3::new(0.0, -1.0, 0.0),
            ),
        ];
        for (points, normal) in faces {
            let normal = transform_normal(m, normal);
            self.push_quad_flat(points, normal);
        }
        let _ = bevel;
    }

    /// Extrude a side profile `(z, y)` across `x in [-half_width, half_width]`.
    fn add_extruded_profile(&mut self, m: Mat4, profile: &[(f32, f32)], half_width: f32) {
        let centroid = profile
            .iter()
            .fold((0.0, 0.0), |acc, p| (acc.0 + p.0, acc.1 + p.1));
        let n = profile.len() as f32;
        let cz = centroid.0 / n;
        let cy = centroid.1 / n;
        let pt = |z: f32, y: f32, x: f32| transform_point(m, Vec3::new(x, y, z));
        for i in 0..profile.len() {
            let (z0, y0) = profile[i];
            let (z1, y1) = profile[(i + 1) % profile.len()];
            let p = |x: f32, z: f32, y: f32| pt(z, y, x);
            // Side faces (+x and -x), triangulated from the profile centroid.
            let c_pos = p(half_width, cz, cy);
            let a_pos = p(half_width, z0, y0);
            let b_pos = p(half_width, z1, y1);
            let c_neg = p(-half_width, cz, cy);
            let a_neg = p(-half_width, z0, y0);
            let b_neg = p(-half_width, z1, y1);
            self.push_triangle(c_pos, b_pos, a_pos);
            self.push_triangle(c_neg, a_neg, b_neg);
            // Top/bottom edge strip.
            self.push_quad(a_pos, b_pos, b_neg, a_neg);
        }
    }

    fn add_cylinder_x(&mut self, m: Mat4, center: Vec3, radius: f32, width: f32, segments: u32) {
        let half = width * 0.5;
        let mut ring = Vec::with_capacity(segments as usize + 1);
        for i in 0..=segments {
            let a = std::f32::consts::TAU * i as f32 / segments as f32;
            ring.push((a.cos() * radius, a.sin() * radius, a));
        }
        for i in 0..segments {
            let (y0, z0, a0) = ring[i as usize];
            let (y1, z1, a1) = ring[i as usize + 1];
            let a = transform_point(
                m,
                Vec3::new(center.0[0] - half, center.0[1] + y0, center.0[2] + z0),
            );
            let b = transform_point(
                m,
                Vec3::new(center.0[0] + half, center.0[1] + y0, center.0[2] + z0),
            );
            let c = transform_point(
                m,
                Vec3::new(center.0[0] + half, center.0[1] + y1, center.0[2] + z1),
            );
            let d = transform_point(
                m,
                Vec3::new(center.0[0] - half, center.0[1] + y1, center.0[2] + z1),
            );
            let mid = (a0 + a1) * 0.5;
            let n_local = Vec3::new(0.0, mid.cos(), mid.sin());
            let n_world = transform_normal(m, n_local);
            self.push_quad_flat([a, b, c, d], n_world);
            // End caps.
            let p0 = transform_point(m, Vec3::new(center.0[0] - half, center.0[1], center.0[2]));
            let p1 = transform_point(m, Vec3::new(center.0[0] + half, center.0[1], center.0[2]));
            self.push_triangle(p0, a, d);
            self.push_triangle(p1, c, b);
        }
    }

    fn add_cone(&mut self, m: Mat4, base: Vec3, radius: f32, height: f32, segments: u32) {
        let apex = transform_point(m, Vec3::new(base.0[0], base.0[1] + height, base.0[2]));
        let base_c = transform_point(m, base);
        for i in 0..segments {
            let a0 = std::f32::consts::TAU * i as f32 / segments as f32;
            let a1 = std::f32::consts::TAU * (i + 1) as f32 / segments as f32;
            let p0 = transform_point(
                m,
                Vec3::new(
                    base.0[0] + a0.cos() * radius,
                    base.0[1],
                    base.0[2] + a0.sin() * radius,
                ),
            );
            let p1 = transform_point(
                m,
                Vec3::new(
                    base.0[0] + a1.cos() * radius,
                    base.0[1],
                    base.0[2] + a1.sin() * radius,
                ),
            );
            self.push_triangle(apex, p0, p1);
            self.push_triangle(base_c, p1, p0);
        }
    }

    fn add_sphere(&mut self, m: Mat4, center: Vec3, radius: f32, rings: u32, sectors: u32) {
        for r in 0..rings {
            let phi0 = std::f32::consts::PI * r as f32 / rings as f32;
            let phi1 = std::f32::consts::PI * (r + 1) as f32 / rings as f32;
            for s in 0..sectors {
                let th0 = std::f32::consts::TAU * s as f32 / sectors as f32;
                let th1 = std::f32::consts::TAU * (s + 1) as f32 / sectors as f32;
                let p = |phi: f32, th: f32| {
                    transform_point(
                        m,
                        Vec3::new(
                            center.0[0] + phi.sin() * th.cos() * radius,
                            center.0[1] + phi.cos() * radius,
                            center.0[2] + phi.sin() * th.sin() * radius,
                        ),
                    )
                };
                let a = p(phi0, th0);
                let b = p(phi0, th1);
                let c = p(phi1, th1);
                let d = p(phi1, th0);
                if r > 0 {
                    self.push_triangle(a, d, b);
                }
                if r + 1 < rings {
                    self.push_triangle(b, d, c);
                }
            }
        }
    }
}

fn push_scene_meshes(
    scene: &Scene3dDocument,
    time_ms: f64,
    width: u32,
    height: u32,
    base_dir: Option<&std::path::Path>,
) -> Result<Vec<CpuMesh>, String> {
    let mut all = Vec::new();
    let time_s = (time_ms / 1000.0) as f32;
    for object in &scene.objects {
        match object.kind {
            SceneObjectKind::Car => {
                let spin = object
                    .motion
                    .as_ref()
                    .filter(|m| m.kind == "drive" || m.kind == "spin")
                    .map_or(0.0, |m| m.speed * time_s / 0.37 * 57.295_78);
                let bob = object
                    .motion
                    .as_ref()
                    .filter(|m| m.kind == "drive")
                    .map_or(0.0, |_m| (time_s * 7.2).sin() * 0.008);
                let m = mat4_from_transform(
                    [
                        object.transform.position[0],
                        object.transform.position[1] + bob,
                        object.transform.position[2],
                    ],
                    object.transform.rotation,
                    object.transform.scale,
                );
                build_car(
                    m,
                    object.color,
                    object.metallic,
                    object.roughness,
                    spin,
                    &mut all,
                );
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
                build_road(object, width_road, length, speed * time_s, &mut all);
            }
            SceneObjectKind::Scenery => {
                let seed = object.params.get("seed").copied().unwrap_or(1.0) as u64;
                let trees = object.params.get("trees").copied().unwrap_or(24.0) as usize;
                let buildings = object.params.get("buildings").copied().unwrap_or(8.0) as usize;
                build_scenery(scene, seed, trees.min(96), buildings.min(32), &mut all);
            }
            SceneObjectKind::Tree => {
                let m = mat4_from_transform(
                    object.transform.position,
                    object.transform.rotation,
                    object.transform.scale,
                );
                build_tree(m, object, &mut all);
            }
            SceneObjectKind::Mountain => {
                let mut mesh = CpuMesh::new(object.color, object.metallic, object.roughness, 0.0);
                let m = mat4_from_transform(
                    object.transform.position,
                    object.transform.rotation,
                    object.transform.scale,
                );
                let radius = object.params.get("radius").copied().unwrap_or(60.0);
                let height = object.params.get("height").copied().unwrap_or(90.0);
                mesh.add_cone(m, Vec3::new(0.0, 0.0, 0.0), radius, height, 9);
                all.push(mesh);
            }
            SceneObjectKind::Building => {
                let mut mesh = CpuMesh::new(object.color, object.metallic, object.roughness, 0.0);
                let m = mat4_from_transform(
                    object.transform.position,
                    object.transform.rotation,
                    object.transform.scale,
                );
                let w = object.params.get("width").copied().unwrap_or(8.0);
                let h = object.params.get("height").copied().unwrap_or(20.0);
                let d = object.params.get("depth").copied().unwrap_or(8.0);
                mesh.add_transformed_box(m, [0.0, h * 0.5, 0.0], [w, h, d], false);
                all.push(mesh);
            }
            SceneObjectKind::Model => {
                let path = object
                    .model
                    .as_deref()
                    .ok_or_else(|| "model object needs model path".to_owned())?;
                let base =
                    base_dir.ok_or_else(|| "model objects need a scene folder".to_owned())?;
                let full = base.join(path);
                let recolor = (object.color[0] > object.color[1] * 1.6).then_some(object.color);
                let mut loaded = load_gltf_meshes_cached(&full, time_ms, recolor)?;
                let world = mat4_from_transform(
                    object.transform.position,
                    object.transform.rotation,
                    object.transform.scale,
                );
                for mesh in &mut loaded {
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
                all.extend(loaded);
            }
            SceneObjectKind::Box
            | SceneObjectKind::Sphere
            | SceneObjectKind::Cylinder
            | SceneObjectKind::Cone => {
                let mut mesh = CpuMesh::new(object.color, object.metallic, object.roughness, 0.0);
                let m = mat4_from_transform(
                    object.transform.position,
                    object.transform.rotation,
                    object.transform.scale,
                );
                let sx = object.params.get("width").copied().unwrap_or(1.0);
                let sy = object.params.get("height").copied().unwrap_or(1.0);
                let sz = object.params.get("depth").copied().unwrap_or(1.0);
                match object.kind {
                    SceneObjectKind::Box => {
                        mesh.add_transformed_box(m, [0.0, sy * 0.5, 0.0], [sx, sy, sz], false)
                    }
                    SceneObjectKind::Sphere => mesh.add_sphere(
                        m,
                        Vec3::new(0.0, sy * 0.5, 0.0),
                        sx.max(sy).max(sz) * 0.5,
                        12,
                        18,
                    ),
                    SceneObjectKind::Cylinder => {
                        // Axis Y cylinder via extruded circle (use x-axis cylinder with rotation).
                        let rot = mat4_rot_z(-90.0);
                        mesh.add_cylinder_x(
                            mat4_mul(m, rot),
                            Vec3::new(0.0, sy * 0.5, 0.0),
                            sx * 0.5,
                            sy,
                            18,
                        );
                    }
                    SceneObjectKind::Cone => {
                        mesh.add_cone(m, Vec3::new(0.0, 0.0, 0.0), sx * 0.5, sy, 18);
                    }
                    _ => {}
                }
                all.push(mesh);
            }
        }
    }
    let _ = (width, height);
    Ok(all)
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
    // Front hood/roof sculpting accents and side skirts.
    body.add_transformed_box(m, [0.0, 0.30, -2.12], [1.94, 0.07, 0.34], false);
    body.add_transformed_box(m, [0.0, 0.42, 2.14], [1.86, 0.10, 0.28], false);
    // Side skirts and wheel arches in dark trim.
    let black = [0.025, 0.026, 0.032];
    let mut trim = CpuMesh::new(black, 0.1, 0.55, 0.0);
    trim.add_transformed_box(m, [0.95, 0.25, 0.0], [0.05, 0.14, 3.1], false);
    trim.add_transformed_box(m, [-0.95, 0.25, 0.0], [0.05, 0.14, 3.1], false);
    trim.add_transformed_box(m, [0.96, 0.62, 0.35], [0.04, 0.20, 0.72], false);
    trim.add_transformed_box(m, [-0.96, 0.62, 0.35], [0.04, 0.20, 0.72], false);
    trim.add_transformed_box(m, [0.0, 0.23, -2.26], [1.96, 0.06, 0.20], false);
    trim.add_transformed_box(m, [0.0, 0.24, 2.24], [1.86, 0.08, 0.20], false);
    trim.add_transformed_box(m, [0.0, 0.26, -1.38], [1.96, 0.20, 0.82], false);
    trim.add_transformed_box(m, [0.0, 0.26, 1.38], [1.96, 0.20, 0.82], false);
    // Rear spoiler.
    body.add_transformed_box(m, [0.0, 1.16, 1.92], [1.78, 0.055, 0.30], false);
    trim.add_transformed_box(m, [-0.65, 1.04, 1.88], [0.07, 0.20, 0.12], false);
    trim.add_transformed_box(m, [0.65, 1.04, 1.88], [0.07, 0.20, 0.12], false);
    // Mirrors.
    body.add_transformed_box(m, [1.03, 1.02, -0.52], [0.16, 0.07, 0.12], false);
    body.add_transformed_box(m, [-1.03, 1.02, -0.52], [0.16, 0.07, 0.12], false);
    // Glass canopy: windshield, rear window, side windows.
    let glass = [0.025, 0.045, 0.075];
    let mut glass_mesh = CpuMesh::new(glass, 0.3, 0.08, 0.0);
    let gp = |z: f32, y: f32, x: f32| transform_point(m, Vec3::new(x, y, z));
    // Windshield panel slightly above the body slope.
    glass_mesh.push_quad_flat(
        [
            gp(-0.93, 0.895, 0.72),
            gp(-0.93, 0.895, -0.72),
            gp(-0.31, 1.345, -0.66),
            gp(-0.31, 1.345, 0.66),
        ],
        transform_normal(m, Vec3::new(0.0, 0.75, -0.66)),
    );
    // Rear window.
    glass_mesh.push_quad_flat(
        [
            gp(0.60, 1.385, 0.64),
            gp(0.60, 1.385, -0.64),
            gp(1.44, 1.005, -0.68),
            gp(1.44, 1.005, 0.68),
        ],
        transform_normal(m, Vec3::new(0.0, 0.6, 0.8)),
    );
    // Side windows.
    for side in [-1.0f32, 1.0] {
        let x = 0.925 * side;
        glass_mesh.push_quad_flat(
            [
                gp(-0.34, 0.94, x),
                gp(0.78, 0.99, x),
                gp(0.54, 1.33, x),
                gp(-0.10, 1.29, x),
            ],
            transform_normal(m, Vec3::new(side, 0.0, 0.0)),
        );
    }
    // Lights.
    let mut headlights = CpuMesh::new([1.0, 0.93, 0.72], 0.0, 0.2, 2.5);
    headlights.add_transformed_box(m, [0.62, 0.62, -2.31], [0.36, 0.075, 0.06], false);
    headlights.add_transformed_box(m, [-0.62, 0.62, -2.31], [0.36, 0.075, 0.06], false);
    let mut taillights = CpuMesh::new([1.0, 0.05, 0.03], 0.0, 0.2, 2.8);
    taillights.add_transformed_box(m, [0.0, 0.74, 2.315], [1.48, 0.055, 0.035], false);
    out.push(body);
    out.push(trim);
    out.push(glass_mesh);
    out.push(headlights);
    out.push(taillights);
    // Wheels: tire + rim on each corner, spinning around X.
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

fn build_road(object: &SceneObject, width: f32, length: f32, scroll: f32, out: &mut Vec<CpuMesh>) {
    let m = mat4_from_transform(
        object.transform.position,
        object.transform.rotation,
        object.transform.scale,
    );
    let mut asphalt = CpuMesh::new(object.color, object.metallic, object.roughness, 0.0);
    asphalt.add_transformed_box(
        m,
        [0.0, -0.05, -length * 0.5 + 40.0],
        [width, 0.10, length],
        false,
    );
    out.push(asphalt);
    let mut markings = CpuMesh::new([0.82, 0.72, 0.45], 0.0, 0.7, 0.0);
    let period = 12.0;
    let phase = scroll.rem_euclid(period);
    let mut z = 44.0 - phase;
    while z > -length + 30.0 {
        markings.add_transformed_box(m, [-1.8, 0.012, z], [0.16, 0.02, 4.6], false);
        markings.add_transformed_box(m, [1.8, 0.012, z], [0.16, 0.02, 4.6], false);
        z -= period;
    }
    // Edge lines.
    markings.add_transformed_box(
        m,
        [width * 0.5 - 0.45, 0.010, -length * 0.5 + 40.0],
        [0.12, 0.02, length - 8.0],
        false,
    );
    markings.add_transformed_box(
        m,
        [-width * 0.5 + 0.45, 0.010, -length * 0.5 + 40.0],
        [0.12, 0.02, length - 8.0],
        false,
    );
    out.push(markings);
    // Verge / ground shoulders.
    let ground = [0.075, 0.055, 0.065];
    let mut land = CpuMesh::new(ground, 0.0, 0.95, 0.0);
    land.add_transformed_box(
        m,
        [0.0, -0.16, -length * 0.5 + 40.0],
        [width + 180.0, 0.10, length + 160.0],
        false,
    );
    out.push(land);
}

fn build_tree(m: Mat4, object: &SceneObject, out: &mut Vec<CpuMesh>) {
    let mut trunk = CpuMesh::new([0.13, 0.075, 0.05], 0.0, 0.92, 0.0);
    trunk.add_transformed_box(m, [0.0, 1.1, 0.0], [0.22, 2.2, 0.22], false);
    let mut foliage = CpuMesh::new(object.color, 0.0, 0.88, 0.0);
    foliage.add_sphere(m, Vec3::new(0.0, 2.9, 0.0), 1.65, 9, 13);
    foliage.add_sphere(m, Vec3::new(-0.75, 2.45, 0.25), 1.15, 8, 11);
    foliage.add_sphere(m, Vec3::new(0.72, 2.5, -0.2), 1.22, 8, 11);
    foliage.add_sphere(m, Vec3::new(0.05, 3.9, 0.1), 1.05, 8, 11);
    out.push(trunk);
    out.push(foliage);
}

fn build_scenery(
    scene: &Scene3dDocument,
    seed: u64,
    trees: usize,
    buildings: usize,
    out: &mut Vec<CpuMesh>,
) {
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
        let m = mat4_mul(mat4_translate(x, 0.0, z), mat4_scale(scale, scale, scale));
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
        };
        build_tree(m, &object, out);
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
        let m = mat4_translate(x, 0.0, z);
        mesh.add_transformed_box(m, [0.0, h * 0.5, 0.0], [w, h, d], false);
        out.push(mesh);
        // Scattered warm windows give the skyline depth without a texture.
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
                windows.add_transformed_box(m, [0.0, wy, wz], [w * 0.42, 1.1, 0.12], false);
            }
        }
        out.push(windows);
    }
    // Distant mountain silhouettes.
    for (i, (x, z, r, h)) in [
        (-130.0f32, -430.0f32, 105.0f32, 82.0f32),
        (115.0, -450.0, 120.0, 96.0),
        (-22.0, -560.0, 175.0, 118.0),
        (230.0, -500.0, 130.0, 78.0),
        (-260.0, -490.0, 125.0, 74.0),
    ]
    .into_iter()
    .enumerate()
    {
        let mut mesh = CpuMesh::new([0.032, 0.026, 0.060], 0.0, 0.98, 0.0);
        let _ = i;
        let m = mat4_translate(x, 0.0, z);
        mesh.add_cone(m, Vec3::new(0.0, 0.0, 0.0), r, h, 9);
        out.push(mesh);
    }
    let _ = (&scene.environment, &mut rnd);
}

// ---------------------------------------------------------------------------
// glTF/GLB loader (static meshes, materials, node transforms and node TRS animation)
// ---------------------------------------------------------------------------

fn load_gltf_meshes_cached(
    path: &std::path::Path,
    time_ms: f64,
    recolor: Option<[f32; 3]>,
) -> Result<Vec<CpuMesh>, String> {
    type MeshCache = Mutex<HashMap<(std::path::PathBuf, [u32; 3]), Vec<CpuMesh>>>;
    static CACHE: OnceLock<MeshCache> = OnceLock::new();
    let color_key = recolor.map_or([0, 0, 0], |c| {
        [c[0].to_bits(), c[1].to_bits(), c[2].to_bits()]
    });
    let key = (path.to_path_buf(), color_key);
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(found) = cache.lock().ok().and_then(|map| map.get(&key).cloned()) {
        return Ok(found);
    }
    let mut out = load_gltf_meshes_uncached(path, time_ms)?;
    if let Some(target) = recolor {
        for mesh in &mut out {
            if let Some(texture) = mesh.base_texture.as_ref() {
                let mut owned = (**texture).clone();
                recolor_texture_to_color(&mut owned, target);
                mesh.base_texture = Some(std::sync::Arc::new(owned));
            }
        }
    }
    if let Ok(mut map) = cache.lock() {
        map.insert(key, out.clone());
    }
    Ok(out)
}

fn load_gltf_meshes_uncached(path: &std::path::Path, time_ms: f64) -> Result<Vec<CpuMesh>, String> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("cannot read model {}: {e}", path.display()))?;
    let (json_bytes, bin_chunk): (&[u8], Option<&[u8]>) = if bytes.starts_with(b"glTF") {
        if bytes.len() < 20 {
            return Err("truncated GLB".to_owned());
        }
        let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let json_end = 20usize
            .checked_add(json_len)
            .filter(|end| *end <= bytes.len())
            .ok_or("bad GLB JSON length")?;
        let json = &bytes[20..json_end];
        let bin = if json_end + 8 <= bytes.len() {
            let bin_len =
                u32::from_le_bytes(bytes[json_end..json_end + 4].try_into().unwrap()) as usize;
            let start = json_end + 8;
            let end = start
                .checked_add(bin_len)
                .filter(|end| *end <= bytes.len())
                .ok_or("bad GLB BIN length")?;
            Some(&bytes[start..end])
        } else {
            None
        };
        (json, bin)
    } else {
        (&bytes[..], None)
    };
    let root: serde_json::Value =
        serde_json::from_slice(json_bytes).map_err(|e| format!("bad glTF JSON: {e}"))?;
    let base_dir = path.parent().unwrap_or_else(|| std::path::Path::new("."));
    let buffers = root
        .get("buffers")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut loaded_buffers: Vec<Vec<u8>> = Vec::new();
    for (i, buffer) in buffers.iter().enumerate() {
        let uri = buffer.get("uri").and_then(|v| v.as_str()).unwrap_or("");
        if uri.is_empty() {
            loaded_buffers.push(bin_chunk.ok_or("GLB has no BIN chunk")?.to_vec());
        } else if let Some(rest) = uri.strip_prefix("data:") {
            let payload = rest.split_once(',').map(|(_, p)| p).unwrap_or("");
            let decoded = decode_base64(payload)?;
            loaded_buffers.push(decoded);
        } else {
            let file = base_dir.join(uri);
            let data = std::fs::read(&file)
                .map_err(|e| format!("cannot read glTF buffer {}: {e}", file.display()))?;
            loaded_buffers.push(data);
        }
        let _ = i;
    }
    let accessors = root
        .get("accessors")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let views = root
        .get("bufferViews")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let meshes = root
        .get("meshes")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let textures = root
        .get("textures")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let images = root
        .get("images")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let materials = root
        .get("materials")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let nodes = root
        .get("nodes")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    let scene_roots: Vec<usize> = root
        .get("scenes")
        .and_then(|s| s.get(0))
        .and_then(|s| s.get("nodes"))
        .and_then(|n| n.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_u64().map(|n| n as usize))
                .collect()
        })
        .unwrap_or_else(|| (0..nodes.len()).collect());
    for node_index in scene_roots {
        visit_gltf_node(
            node_index,
            mat4_identity(),
            &nodes,
            &meshes,
            &materials,
            &textures,
            &images,
            &accessors,
            &views,
            &loaded_buffers,
            time_ms,
            &mut out,
        )?;
    }
    Ok(out)
}

fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for byte in input.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => return Err("bad base64 URI".to_owned()),
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn visit_gltf_node(
    node_index: usize,
    parent: Mat4,
    nodes: &[serde_json::Value],
    meshes: &[serde_json::Value],
    materials: &[serde_json::Value],
    textures: &[serde_json::Value],
    images: &[serde_json::Value],
    accessors: &[serde_json::Value],
    views: &[serde_json::Value],
    buffers: &[Vec<u8>],
    time_ms: f64,
    out: &mut Vec<CpuMesh>,
) -> Result<(), String> {
    let Some(node) = nodes.get(node_index) else {
        return Ok(());
    };
    let translation = node
        .get("translation")
        .and_then(|v| v.as_array())
        .map(|a| {
            [
                a[0].as_f64().unwrap_or(0.0) as f32,
                a[1].as_f64().unwrap_or(0.0) as f32,
                a[2].as_f64().unwrap_or(0.0) as f32,
            ]
        })
        .unwrap_or([0.0; 3]);
    let rotation = node
        .get("rotation")
        .and_then(|v| v.as_array())
        .map(|a| {
            [
                a[0].as_f64().unwrap_or(0.0) as f32,
                a[1].as_f64().unwrap_or(0.0) as f32,
                a[2].as_f64().unwrap_or(0.0) as f32,
                a[3].as_f64().unwrap_or(1.0) as f32,
            ]
        })
        .unwrap_or([0.0, 0.0, 0.0, 1.0]);
    let scale = node
        .get("scale")
        .and_then(|v| v.as_array())
        .map(|a| {
            [
                a[0].as_f64().unwrap_or(1.0) as f32,
                a[1].as_f64().unwrap_or(1.0) as f32,
                a[2].as_f64().unwrap_or(1.0) as f32,
            ]
        })
        .unwrap_or([1.0; 3]);
    let local = mat4_from_trs(translation, rotation, scale);
    let world = mat4_mul(parent, local);
    if let Some(mesh_index) = node.get("mesh").and_then(|v| v.as_u64())
        && let Some(mesh) = meshes.get(mesh_index as usize)
    {
        let prims = mesh
            .get("primitives")
            .and_then(|v| v.as_array())
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        for primitive in prims {
            let mat_index = primitive
                .get("material")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize);
            let material = mat_index.and_then(|i| materials.get(i));
            let pbr = material.and_then(|m| m.get("pbrMetallicRoughness"));
            let color = pbr
                .and_then(|p| p.get("baseColorFactor"))
                .and_then(|v| v.as_array())
                .map(|a| {
                    [
                        a.first().and_then(|v| v.as_f64()).unwrap_or(1.0) as f32,
                        a.get(1).and_then(|v| v.as_f64()).unwrap_or(1.0) as f32,
                        a.get(2).and_then(|v| v.as_f64()).unwrap_or(1.0) as f32,
                    ]
                })
                .unwrap_or([0.8, 0.8, 0.8]);
            let metallic = pbr
                .and_then(|p| p.get("metallicFactor"))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0) as f32;
            let roughness = pbr
                .and_then(|p| p.get("roughnessFactor"))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.6) as f32;
            let emissive = material
                .and_then(|m| m.get("emissiveFactor"))
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_f64())
                        .map(|v| v as f32)
                        .fold(0.0, f32::max)
                })
                .unwrap_or(0.0);
            let base_texture = pbr
                .and_then(|p| p.get("baseColorTexture"))
                .and_then(|t| t.get("index"))
                .and_then(|v| v.as_u64())
                .and_then(|idx| {
                    load_gltf_texture(idx as usize, textures, images, views, buffers).ok()
                });
            let orm_texture = pbr
                .and_then(|p| p.get("metallicRoughnessTexture"))
                .and_then(|t| t.get("index"))
                .and_then(|v| v.as_u64())
                .and_then(|idx| {
                    load_gltf_texture(idx as usize, textures, images, views, buffers).ok()
                });
            let attrs = primitive.get("attributes");
            let Some(pos_accessor) = attrs
                .and_then(|a| a.get("POSITION"))
                .and_then(|v| v.as_u64())
                .map(|v| v as usize)
            else {
                continue;
            };
            let positions = read_accessor_vec3(pos_accessor, accessors, views, buffers)?;
            let normals = attrs
                .and_then(|a| a.get("NORMAL"))
                .and_then(|v| v.as_u64())
                .and_then(|v| read_accessor_vec3(v as usize, accessors, views, buffers).ok())
                .unwrap_or_else(|| {
                    // Flat per-face normals are computed below.
                    vec![[0.0, 1.0, 0.0]; positions.len()]
                });
            let indices = primitive
                .get("indices")
                .and_then(|v| v.as_u64())
                .and_then(|v| read_accessor_indices(v as usize, accessors, views, buffers).ok())
                .unwrap_or_else(|| (0..positions.len() as u32).collect());
            let has_normals = attrs.and_then(|a| a.get("NORMAL")).is_some();
            let uv0 = attrs
                .and_then(|a| a.get("TEXCOORD_0"))
                .and_then(|v| v.as_u64())
                .and_then(|v| read_accessor_vec2(v as usize, accessors, views, buffers).ok());
            let mut mesh_out = CpuMesh::new(color, metallic, roughness, emissive);
            mesh_out.base_texture = base_texture.map(std::sync::Arc::new);
            mesh_out.orm_texture = orm_texture.map(std::sync::Arc::new);
            for idx in indices.as_chunks::<3>().0 {
                let (i0, i1, i2) = (idx[0] as usize, idx[1] as usize, idx[2] as usize);
                if i0 >= positions.len() || i1 >= positions.len() || i2 >= positions.len() {
                    continue;
                }
                let p0 = transform_point(
                    world,
                    Vec3::new(positions[i0][0], positions[i0][1], positions[i0][2]),
                );
                let p1 = transform_point(
                    world,
                    Vec3::new(positions[i1][0], positions[i1][1], positions[i1][2]),
                );
                let p2 = transform_point(
                    world,
                    Vec3::new(positions[i2][0], positions[i2][1], positions[i2][2]),
                );
                let base = mesh_out.vertices.len() as u32;
                let face_n = p1.sub(p0).cross(p2.sub(p0)).normalized();
                for (p, i) in [(p0, i0), (p1, i1), (p2, i2)] {
                    let n = if has_normals {
                        transform_normal(
                            world,
                            Vec3::new(normals[i][0], normals[i][1], normals[i][2]),
                        )
                    } else {
                        face_n
                    };
                    let uv = uv0
                        .as_ref()
                        .and_then(|u| u.get(i))
                        .copied()
                        .unwrap_or([0.0, 0.0]);
                    mesh_out.vertices.push(Vertex {
                        position: p.0,
                        normal: n.0,
                        uv,
                    });
                }
                mesh_out.indices.extend([base, base + 1, base + 2]);
            }
            if !mesh_out.vertices.is_empty() {
                out.push(mesh_out);
            }
        }
    }
    if let Some(children) = node.get("children").and_then(|v| v.as_array()) {
        for child in children {
            if let Some(child_index) = child.as_u64() {
                visit_gltf_node(
                    child_index as usize,
                    world,
                    nodes,
                    meshes,
                    materials,
                    textures,
                    images,
                    accessors,
                    views,
                    buffers,
                    time_ms,
                    out,
                )?;
            }
        }
    }
    let _ = time_ms;
    Ok(())
}

fn mat4_from_trs(position: [f32; 3], quat: [f32; 4], scale: [f32; 3]) -> Mat4 {
    let (x, y, z, w) = (quat[0], quat[1], quat[2], quat[3]);
    let norm = (x * x + y * y + z * z + w * w).sqrt().max(1e-8);
    let (x, y, z, w) = (x / norm, y / norm, z / norm, w / norm);
    let xx = x * x;
    let yy = y * y;
    let zz = z * z;
    let xy = x * y;
    let xz = x * z;
    let yz = y * z;
    let wx = w * x;
    let wy = w * y;
    let wz = w * z;
    let r = [
        [1.0 - 2.0 * (yy + zz), 2.0 * (xy + wz), 2.0 * (xz - wy), 0.0],
        [2.0 * (xy - wz), 1.0 - 2.0 * (xx + zz), 2.0 * (yz + wx), 0.0],
        [2.0 * (xz + wy), 2.0 * (yz - wx), 1.0 - 2.0 * (xx + yy), 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ];
    mat4_mul(
        mat4_translate(position[0], position[1], position[2]),
        mat4_mul(r, mat4_scale(scale[0], scale[1], scale[2])),
    )
}

fn read_accessor_vec3(
    accessor: usize,
    accessors: &[serde_json::Value],
    views: &[serde_json::Value],
    buffers: &[Vec<u8>],
) -> Result<Vec<[f32; 3]>, String> {
    let acc = accessors.get(accessor).ok_or("missing accessor")?;
    let count = acc.get("count").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let component = acc
        .get("componentType")
        .and_then(|v| v.as_u64())
        .unwrap_or(5126);
    let view_index = acc
        .get("bufferView")
        .and_then(|v| v.as_u64())
        .ok_or("accessor has no view")? as usize;
    let view = views.get(view_index).ok_or("missing bufferView")?;
    let buffer_index = view.get("buffer").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let buffer = buffers.get(buffer_index).ok_or("missing buffer")?;
    let base = view.get("byteOffset").and_then(|v| v.as_u64()).unwrap_or(0) as usize
        + acc.get("byteOffset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let stride = view
        .get("byteStride")
        .and_then(|v| v.as_u64())
        .unwrap_or(12) as usize;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let off = base + i * stride;
        if off + 12 > buffer.len() {
            break;
        }
        if component == 5126 {
            out.push([
                f32::from_le_bytes(buffer[off..off + 4].try_into().unwrap()),
                f32::from_le_bytes(buffer[off + 4..off + 8].try_into().unwrap()),
                f32::from_le_bytes(buffer[off + 8..off + 12].try_into().unwrap()),
            ]);
        } else if component == 5123 {
            out.push([
                u16::from_le_bytes(buffer[off..off + 2].try_into().unwrap()) as f32,
                u16::from_le_bytes(buffer[off + 2..off + 4].try_into().unwrap()) as f32,
                u16::from_le_bytes(buffer[off + 4..off + 6].try_into().unwrap()) as f32,
            ]);
        } else {
            return Err("unsupported accessor component".to_owned());
        }
    }
    Ok(out)
}

fn read_accessor_vec2(
    accessor: usize,
    accessors: &[serde_json::Value],
    views: &[serde_json::Value],
    buffers: &[Vec<u8>],
) -> Result<Vec<[f32; 2]>, String> {
    let acc = accessors.get(accessor).ok_or("missing accessor")?;
    let count = acc.get("count").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let component = acc
        .get("componentType")
        .and_then(|v| v.as_u64())
        .unwrap_or(5126);
    let view_index = acc
        .get("bufferView")
        .and_then(|v| v.as_u64())
        .ok_or("accessor has no view")? as usize;
    let view = views.get(view_index).ok_or("missing bufferView")?;
    let buffer_index = view.get("buffer").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let buffer = buffers.get(buffer_index).ok_or("missing buffer")?;
    let base = view.get("byteOffset").and_then(|v| v.as_u64()).unwrap_or(0) as usize
        + acc.get("byteOffset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let stride = view.get("byteStride").and_then(|v| v.as_u64()).unwrap_or(8) as usize;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let off = base + i * stride;
        if off + 8 > buffer.len() {
            break;
        }
        if component == 5126 {
            out.push([
                f32::from_le_bytes(buffer[off..off + 4].try_into().unwrap()),
                f32::from_le_bytes(buffer[off + 4..off + 8].try_into().unwrap()),
            ]);
        } else if component == 5123 {
            let scale = 1.0 / 65535.0;
            out.push([
                u16::from_le_bytes(buffer[off..off + 2].try_into().unwrap()) as f32 * scale,
                u16::from_le_bytes(buffer[off + 2..off + 4].try_into().unwrap()) as f32 * scale,
            ]);
        } else {
            let scale = 1.0 / 255.0;
            out.push([buffer[off] as f32 * scale, buffer[off + 1] as f32 * scale]);
        }
    }
    Ok(out)
}

fn load_gltf_texture(
    texture_index: usize,
    textures: &[serde_json::Value],
    images: &[serde_json::Value],
    views: &[serde_json::Value],
    buffers: &[Vec<u8>],
) -> Result<CpuTexture, String> {
    let source = textures
        .get(texture_index)
        .and_then(|t| t.get("source"))
        .and_then(|v| v.as_u64())
        .ok_or("texture has no source")? as usize;
    let image = images.get(source).ok_or("image missing")?;
    let view_index = image
        .get("bufferView")
        .and_then(|v| v.as_u64())
        .ok_or("image has no bufferView")? as usize;
    let view = views.get(view_index).ok_or("image view missing")?;
    let buffer_index = view.get("buffer").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let buffer = buffers.get(buffer_index).ok_or("image buffer missing")?;
    let offset = view.get("byteOffset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let length = view.get("byteLength").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let end = offset
        .checked_add(length)
        .filter(|end| *end <= buffer.len())
        .ok_or("image bytes out of range")?;
    let decoded = image::load_from_memory(&buffer[offset..end])
        .map_err(|e| format!("image decode failed: {e}"))?;
    let rgba = decoded.to_rgba8();
    let (width, height) = rgba.dimensions();
    Ok(CpuTexture {
        width,
        height,
        pixels: rgba.into_raw(),
    })
}

/// Retint yellow/orange car paint pixels to red while preserving shading, blue
/// glass, dark trim and bright highlights. Used when a model is applied with a
/// red target color.
fn recolor_texture_to_color(texture: &mut CpuTexture, target: [f32; 3]) {
    let target_max = target[0].max(target[1]).max(target[2]).max(0.001);
    let target_sat = if target_max > 0.0 {
        (target_max - target[0].min(target[1]).min(target[2])) / target_max
    } else {
        0.0
    };
    if target_sat < 0.25 {
        return;
    }
    for px in texture.pixels.as_chunks_mut::<4>().0 {
        let r = px[0] as f32 / 255.0;
        let g = px[1] as f32 / 255.0;
        let b = px[2] as f32 / 255.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let delta = max - min;
        if delta < 0.05 || max < 0.05 {
            continue;
        }
        let hue = if max == r {
            60.0 * (((g - b) / delta) % 6.0)
        } else if max == g {
            60.0 * ((b - r) / delta + 2.0)
        } else {
            60.0 * ((r - g) / delta + 4.0)
        };
        let hue = (hue + 360.0) % 360.0;
        let sat = delta / max;
        if (15.0..=75.0).contains(&hue) && sat > 0.18 {
            // Replace the paint hue with the target red, scaling brightness by the
            // target's strongest channel relative to the original's.
            let target_hue = 356.0_f32;
            let h = target_hue / 60.0;
            let x = sat * (1.0 - (h % 2.0 - 1.0).abs());
            let (r1, g1, b1) = (sat, x, 0.0);
            let gain = (target_max / max.max(0.2)).clamp(0.55, 1.25);
            let scale = max * gain;
            let _ = r1;
            px[0] = (r1 * scale).clamp(0.0, 1.0).mul_add(255.0, 0.5) as u8;
            px[1] = (g1 * scale).clamp(0.0, 1.0).mul_add(255.0, 0.5) as u8;
            px[2] = (b1 * scale).clamp(0.0, 1.0).mul_add(255.0, 0.5) as u8;
        }
    }
}

fn read_accessor_indices(
    accessor: usize,
    accessors: &[serde_json::Value],
    views: &[serde_json::Value],
    buffers: &[Vec<u8>],
) -> Result<Vec<u32>, String> {
    let acc = accessors.get(accessor).ok_or("missing accessor")?;
    let count = acc.get("count").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let component = acc
        .get("componentType")
        .and_then(|v| v.as_u64())
        .unwrap_or(5123);
    let view_index = acc
        .get("bufferView")
        .and_then(|v| v.as_u64())
        .ok_or("accessor has no view")? as usize;
    let view = views.get(view_index).ok_or("missing bufferView")?;
    let buffer_index = view.get("buffer").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let buffer = buffers.get(buffer_index).ok_or("missing buffer")?;
    let base = view.get("byteOffset").and_then(|v| v.as_u64()).unwrap_or(0) as usize
        + acc.get("byteOffset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        if component == 5125 {
            let off = base + i * 4;
            if off + 4 > buffer.len() {
                break;
            }
            out.push(u32::from_le_bytes(buffer[off..off + 4].try_into().unwrap()));
        } else {
            let off = base + i * 2;
            if off + 2 > buffer.len() {
                break;
            }
            out.push(u16::from_le_bytes(buffer[off..off + 2].try_into().unwrap()) as u32);
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// wgpu resources, shaders, passes and readback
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
};
@group(1) @binding(0) var<uniform> mesh: MeshUniforms;
@group(2) @binding(0) var shadow_tex: texture_depth_2d;
@group(2) @binding(1) var shadow_sampler: sampler_comparison;
@group(3) @binding(0) var base_tex: texture_2d<f32>;
@group(3) @binding(1) var tex_sampler: sampler;
@group(3) @binding(2) var orm_tex: texture_2d<f32>;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
};
struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

@vertex
fn vs_main(input: VertexIn) -> VertexOut {
    var out: VertexOut;
    let world = vec4<f32>(input.position, 1.0);
    out.position = scene.view_proj * world;
    out.world_pos = input.position;
    out.normal = input.normal;
    out.uv = input.uv;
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
    let N = normalize(input.normal);
    let L = normalize(scene.sun_dir.xyz);
    let V = normalize(scene.camera_pos.xyz - input.world_pos);
    let H = normalize(L + V);
    let texture_color = textureSample(base_tex, tex_sampler, input.uv).rgb;
    let base = pow(texture_color, vec3<f32>(2.2)) * mesh.base_color.rgb;
    let orm = textureSample(orm_tex, tex_sampler, input.uv).rgb;
    let metallic = clamp(mesh.material.x * orm.b, 0.0, 1.0);
    let roughness = clamp(mesh.material.y * orm.g, 0.05, 1.0);
    let emissive = mesh.material.z;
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
    let ambient = base * hemi * scene.ambient.w * (0.55 + 0.45 * max(N.y, 0.0));
    let reflect_dir = reflect(-V, N);
    let env = mix(scene.sky_horizon.rgb, scene.sky_top.rgb, clamp(reflect_dir.y * 0.5 + 0.5, 0.0, 1.0));
    let fresnel = f0 + (vec3<f32>(1.0) - f0) * pow(1.0 - nv, 5.0);
    let ambient_spec = env * fresnel * (1.35 - roughness) * 0.48 * scene.ambient.w;
    var color = direct + ambient + ambient_spec;
    color += base * emissive * 4.0;
    let dist = length(scene.camera_pos.xyz - input.world_pos);
    let fog_amount = clamp(1.0 - exp(-(scene.fog.w * dist) * (scene.fog.w * dist)), 0.0, 0.9);
    color = mix(color, scene.fog.rgb, fog_amount);
    return vec4<f32>(tonemap(color), 1.0);
}
"#;

struct Scene3dResources {
    shadow_shader: wgpu::ShaderModule,
    sky_shader: wgpu::ShaderModule,
    mesh_shader: wgpu::ShaderModule,
    scene_layout: wgpu::BindGroupLayout,
    shadow_layout: wgpu::BindGroupLayout,
    mesh_layout: wgpu::BindGroupLayout,
    shadow_tex_layout: wgpu::BindGroupLayout,
    texture_layout: wgpu::BindGroupLayout,
    shadow_pipeline: wgpu::RenderPipeline,
    sky_pipeline: wgpu::RenderPipeline,
    mesh_pipeline: wgpu::RenderPipeline,
    shadow_sampler: wgpu::Sampler,
    texture_sampler: wgpu::Sampler,
    _white_texture: wgpu::Texture,
    white_view: wgpu::TextureView,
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
    let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("or_render.scene3d.texture_layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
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
        primitive: wgpu::PrimitiveState::default(),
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
    let mesh_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("or_render.scene3d.mesh_pipeline"),
        layout: Some(&mesh_pipeline_layout),
        vertex: wgpu::VertexState {
            module: &mesh_shader,
            entry_point: Some("vs_main"),
            buffers: &[vertex_layout()],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &mesh_shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8Unorm,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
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
        multisample: wgpu::MultisampleState {
            count: sample_count,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview: None,
        cache: None,
    });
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
    let resources = Arc::new(Scene3dResources {
        shadow_shader,
        sky_shader,
        mesh_shader,
        scene_layout,
        shadow_layout,
        mesh_layout,
        shadow_tex_layout,
        texture_layout,
        shadow_pipeline,
        sky_pipeline,
        mesh_pipeline,
        shadow_sampler,
        texture_sampler,
        _white_texture: white_texture,
        white_view,
    });
    if let Ok(mut map) = cache.lock() {
        map.insert(key, Arc::clone(&resources));
    }
    let _ = (
        &resources.shadow_shader,
        &resources.sky_shader,
        &resources.mesh_shader,
    );
    resources
}

/// One mesh uploaded to the shared render device.
struct GpuMesh {
    vertex: wgpu::Buffer,
    index: wgpu::Buffer,
    index_count: u32,
    bind_group: wgpu::BindGroup,
    texture_bind_group: wgpu::BindGroup,
    _textures: Vec<wgpu::Texture>,
}

struct SceneMeshCacheEntry {
    meshes: Arc<Vec<GpuMesh>>,
    bytes: usize,
    last_used: u64,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct SceneMeshKey {
    device: usize,
    scene_hash: u64,
    scene_len: usize,
    base_dir: Option<std::path::PathBuf>,
}

#[derive(Default)]
struct SceneMeshCache {
    entries: HashMap<SceneMeshKey, SceneMeshCacheEntry>,
    clock: u64,
    total_bytes: usize,
}

/// How much uploaded scene geometry/texture memory the cache keeps.
///
/// A 1080p 3D clip repeats the same meshes for its whole duration; the scenes
/// used by the open projects hold 1.8k-186k vertices and up to 12.8 MB glTF
/// sources. The cap keeps several recently shown scenes warm without holding
/// every scene a long project has ever rendered.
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

fn cached_scene_meshes(key: &SceneMeshKey) -> Option<Arc<Vec<GpuMesh>>> {
    let mut cache = scene_mesh_cache().lock().ok()?;
    cache.clock = cache.clock.wrapping_add(1);
    let clock = cache.clock;
    let entry = cache.entries.get_mut(key)?;
    entry.last_used = clock;
    Some(Arc::clone(&entry.meshes))
}

fn store_scene_meshes(key: SceneMeshKey, meshes: Arc<Vec<GpuMesh>>, bytes: usize) {
    let Ok(mut cache) = scene_mesh_cache().lock() else {
        return;
    };
    cache.clock = cache.clock.wrapping_add(1);
    let clock = cache.clock;
    if let Some(previous) = cache.entries.insert(
        key,
        SceneMeshCacheEntry {
            meshes,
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

/// Uploads one scene's CPU meshes and textures once.
fn upload_scene_meshes(
    device: &RenderDevice,
    res: &Scene3dResources,
    meshes: &[CpuMesh],
) -> (Vec<GpuMesh>, usize) {
    let upload_texture =
        |texture: &CpuTexture, label: &str| -> (wgpu::Texture, wgpu::TextureView) {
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
                    format: wgpu::TextureFormat::Rgba8Unorm,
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
    for mesh in meshes {
        if mesh.vertices.is_empty() || mesh.indices.is_empty() {
            continue;
        }
        let vertex_bytes = bytemuck_like_vertices(&mesh.vertices);
        let index_bytes = bytemuck_like_indices(&mesh.indices);
        bytes = bytes
            .saturating_add(vertex_bytes.len())
            .saturating_add(index_bytes.len());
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
        let texture_bind_group = if mesh.base_texture.is_some() || mesh.orm_texture.is_some() {
            let base_view = if let Some(texture) = mesh.base_texture.as_ref() {
                bytes = bytes.saturating_add(texture.pixels.len());
                let (tex, view) =
                    upload_texture(texture.as_ref(), "or_render.scene3d.base_texture");
                owned_textures.push(tex);
                view
            } else {
                res.white_view.clone()
            };
            let orm_view = if let Some(texture) = mesh.orm_texture.as_ref() {
                bytes = bytes.saturating_add(texture.pixels.len());
                let (tex, view) = upload_texture(texture.as_ref(), "or_render.scene3d.orm_texture");
                owned_textures.push(tex);
                view
            } else {
                res.white_view.clone()
            };
            device.device.create_bind_group(&wgpu::BindGroupDescriptor {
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
                ],
            })
        } else {
            device.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("or_render.scene3d.white_texture_bind"),
                layout: &res.texture_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&res.white_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&res.texture_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&res.white_view),
                    },
                ],
            })
        };
        gpu_meshes.push(GpuMesh {
            vertex,
            index,
            index_count: mesh.indices.len() as u32,
            bind_group,
            texture_bind_group,
            _textures: owned_textures,
        });
    }
    (gpu_meshes, bytes)
}

fn scene_geometry_is_static(scene: &Scene3dDocument) -> bool {
    // Car spin/bob and road scroll are the only geometry terms that read time.
    // glTF node animation is cached by path today (independent of time), so a
    // scene with no motion object produces the same meshes on every frame.
    scene.objects.iter().all(|object| object.motion.is_none())
}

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

/// At most two target sets are kept: one is roughly 100 MB at 1080p with 4x
/// MSAA, so retaining every size ever rendered would be a memory regression.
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
    /// Drops a target set whose readback did not finish cleanly instead of
    /// returning a possibly mapped or pending buffer to the pool.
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
    const ATTRS: [wgpu::VertexAttribute; 3] = [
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
    ];
    wgpu::VertexBufferLayout {
        array_stride: 32,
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
    let mut out = Vec::with_capacity(32);
    push_vec4(&mut out, [mesh.color[0], mesh.color[1], mesh.color[2], 1.0]);
    push_vec4(
        &mut out,
        [mesh.metallic, mesh.roughness, mesh.emissive, 1.0],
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
    let cacheable = scene_geometry_is_static(&scene);
    let mesh_key = cacheable.then(|| SceneMeshKey {
        device: &device.device as *const wgpu::Device as usize,
        scene_hash: scene_hash(scene_json),
        scene_len: scene_json.len(),
        base_dir: base_dir.map(std::path::Path::to_path_buf),
    });
    let trace = crate::trace::start();
    let res = resources(&device.device, &device.queue, sample_count);
    crate::trace::record_at("scene3d_setup", trace);
    let gpu_meshes = if let Some(cached) = mesh_key.as_ref().and_then(cached_scene_meshes) {
        cached
    } else {
        let trace = crate::trace::start();
        let meshes = push_scene_meshes(&scene, time_ms, width, height, base_dir)
            .map_err(|message| RenderError::FrameDescriptor { message })?;
        crate::trace::sample("scene3d_mesh_count", meshes.len() as f64);
        crate::trace::sample(
            "scene3d_vertex_count",
            meshes.iter().map(|mesh| mesh.vertices.len()).sum::<usize>() as f64,
        );
        crate::trace::record_at("scene3d_meshes", trace);
        let trace = crate::trace::start();
        let (built, bytes) = upload_scene_meshes(device, &res, &meshes);
        let built = Arc::new(built);
        crate::trace::record_at("scene3d_mesh_upload", trace);
        if let Some(key) = mesh_key {
            store_scene_meshes(key, Arc::clone(&built), bytes);
        }
        built
    };

    let trace = crate::trace::start();
    let aspect = width as f32 / height as f32;
    let view = mat4_look_at(
        Vec3::new(camera.position[0], camera.position[1], camera.position[2]),
        Vec3::new(camera.target[0], camera.target[1], camera.target[2]),
        Vec3::new(0.0, 1.0, 0.0),
    );
    let proj = mat4_perspective(
        camera.fov_degrees,
        aspect,
        scene.camera.near,
        scene.camera.far,
    );
    let view_proj = mat4_mul(proj, view);

    let sun_dir = Vec3::new(
        scene.environment.sun_direction[0],
        scene.environment.sun_direction[1],
        scene.environment.sun_direction[2],
    )
    .normalized();
    let shadow_center = Vec3::new(0.0, 0.6, -1.5);
    let light_eye = shadow_center.add(sun_dir.mul(58.0));
    let light_up = if sun_dir.0[1].abs() > 0.92 {
        Vec3::new(0.0, 0.0, 1.0)
    } else {
        Vec3::new(0.0, 1.0, 0.0)
    };
    let light_view = mat4_look_at(light_eye, shadow_center, light_up);
    let light_proj = mat4_ortho(-24.0, 24.0, -24.0, 24.0, 1.0, 160.0);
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
        for mesh in gpu_meshes.iter() {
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
        pass.set_pipeline(&res.mesh_pipeline);
        pass.set_bind_group(2, &targets.shadow_bind, &[]);
        for mesh in gpu_meshes.iter() {
            pass.set_bind_group(1, &mesh.bind_group, &[]);
            pass.set_bind_group(3, &mesh.texture_bind_group, &[]);
            pass.set_vertex_buffer(0, mesh.vertex.slice(..));
            pass.set_index_buffer(mesh.index.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..mesh.index_count, 0, 0..1);
        }
    }

    crate::trace::record_at("scene3d_main_record", trace);

    let trace = crate::trace::start();
    // Read back resolve target.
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
    let mut out = Vec::with_capacity(vertices.len() * 32);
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

// Keep imports used only by future extensions visible without warnings.
#[allow(dead_code)]
fn _keep(_: &SceneObject) {}
