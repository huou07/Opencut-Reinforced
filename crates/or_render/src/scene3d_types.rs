//! Shared math, vertex and CPU-mesh building blocks for the 3D renderer.
//!
//! Keeping the geometry construction separate from the wgpu pipeline makes the
//! winding, normal and UV rules testable without a GPU.

use std::sync::Arc;

pub(crate) type Mat4 = [[f32; 4]; 4];

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Vec3(pub [f32; 3]);

impl Vec3 {
    pub fn new(x: f32, y: f32, z: f32) -> Self {
        Self([x, y, z])
    }
    pub fn add(self, o: Self) -> Self {
        Self([self.0[0] + o.0[0], self.0[1] + o.0[1], self.0[2] + o.0[2]])
    }
    pub fn sub(self, o: Self) -> Self {
        Self([self.0[0] - o.0[0], self.0[1] - o.0[1], self.0[2] - o.0[2]])
    }
    pub fn mul(self, s: f32) -> Self {
        Self([self.0[0] * s, self.0[1] * s, self.0[2] * s])
    }
    pub fn dot(self, o: Self) -> f32 {
        self.0[0] * o.0[0] + self.0[1] * o.0[1] + self.0[2] * o.0[2]
    }
    pub fn cross(self, o: Self) -> Self {
        Self([
            self.0[1] * o.0[2] - self.0[2] * o.0[1],
            self.0[2] * o.0[0] - self.0[0] * o.0[2],
            self.0[0] * o.0[1] - self.0[1] * o.0[0],
        ])
    }
    pub fn len(self) -> f32 {
        self.dot(self).sqrt()
    }
    pub fn normalized(self) -> Self {
        let l = self.len();
        if l <= 1e-8 {
            Vec3::new(0.0, 0.0, 1.0)
        } else {
            self.mul(1.0 / l)
        }
    }
}

pub(crate) fn mat4_identity() -> Mat4 {
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

pub(crate) fn mat4_mul(a: Mat4, b: Mat4) -> Mat4 {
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

pub(crate) fn mat4_translate(x: f32, y: f32, z: f32) -> Mat4 {
    let mut m = mat4_identity();
    m[3] = [x, y, z, 1.0];
    m
}

pub(crate) fn mat4_scale(x: f32, y: f32, z: f32) -> Mat4 {
    let mut m = mat4_identity();
    m[0][0] = x;
    m[1][1] = y;
    m[2][2] = z;
    m
}

pub(crate) fn mat4_rot_x(deg: f32) -> Mat4 {
    let (s, c) = deg.to_radians().sin_cos();
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, c, s, 0.0],
        [0.0, -s, c, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

pub(crate) fn mat4_rot_y(deg: f32) -> Mat4 {
    let (s, c) = deg.to_radians().sin_cos();
    [
        [c, 0.0, -s, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [s, 0.0, c, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

pub(crate) fn mat4_rot_z(deg: f32) -> Mat4 {
    let (s, c) = deg.to_radians().sin_cos();
    [
        [c, s, 0.0, 0.0],
        [-s, c, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

pub(crate) fn mat4_from_transform(position: [f32; 3], rotation: [f32; 3], scale: [f32; 3]) -> Mat4 {
    let t = mat4_translate(position[0], position[1], position[2]);
    let r = mat4_mul(
        mat4_rot_z(rotation[2]),
        mat4_mul(mat4_rot_y(rotation[1]), mat4_rot_x(rotation[0])),
    );
    let s = mat4_scale(scale[0], scale[1], scale[2]);
    mat4_mul(t, mat4_mul(r, s))
}

pub(crate) fn mat4_from_trs(position: [f32; 3], quat: [f32; 4], scale: [f32; 3]) -> Mat4 {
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

pub(crate) fn mat4_look_at(eye: Vec3, target: Vec3, up: Vec3) -> Mat4 {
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

pub(crate) fn mat4_perspective(fov_deg: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / ((fov_deg.to_radians() * 0.5).tan());
    [
        [f / aspect.max(1e-4), 0.0, 0.0, 0.0],
        [0.0, f, 0.0, 0.0],
        [0.0, 0.0, far / (near - far), -1.0],
        [0.0, 0.0, near * far / (near - far), 0.0],
    ]
}

pub(crate) fn mat4_ortho(
    left: f32,
    right: f32,
    bottom: f32,
    top: f32,
    near: f32,
    far: f32,
) -> Mat4 {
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

pub(crate) fn transform_point(m: Mat4, p: Vec3) -> Vec3 {
    let x = m[0][0] * p.0[0] + m[1][0] * p.0[1] + m[2][0] * p.0[2] + m[3][0];
    let y = m[0][1] * p.0[0] + m[1][1] * p.0[1] + m[2][1] * p.0[2] + m[3][1];
    let z = m[0][2] * p.0[0] + m[1][2] * p.0[1] + m[2][2] * p.0[2] + m[3][2];
    Vec3::new(x, y, z)
}

/// Transform a normal by the inverse transpose of the upper-left 3x3, so
/// non-uniform and mirrored scales keep normals perpendicular to the surface.
pub(crate) fn transform_normal(m: Mat4, n: Vec3) -> Vec3 {
    let a = Vec3([m[0][0], m[0][1], m[0][2]]);
    let b = Vec3([m[1][0], m[1][1], m[1][2]]);
    let c = Vec3([m[2][0], m[2][1], m[2][2]]);
    let det = a.dot(b.cross(c));
    let fallback = n.normalized();
    if det.abs() <= 1e-12 {
        return fallback;
    }
    let bc = b.cross(c);
    let ca = c.cross(a);
    let ab = a.cross(b);
    let out = Vec3([
        bc.0[0] * n.0[0] + ca.0[0] * n.0[1] + ab.0[0] * n.0[2],
        bc.0[1] * n.0[0] + ca.0[1] * n.0[1] + ab.0[1] * n.0[2],
        bc.0[2] * n.0[0] + ca.0[2] * n.0[1] + ab.0[2] * n.0[2],
    ]);
    if out.len() <= 1e-12 {
        fallback
    } else {
        out.normalized()
    }
}

pub(crate) fn mat4_det3(m: Mat4) -> f32 {
    let a = Vec3([m[0][0], m[0][1], m[0][2]]);
    let b = Vec3([m[1][0], m[1][1], m[1][2]]);
    let c = Vec3([m[2][0], m[2][1], m[2][2]]);
    a.dot(b.cross(c))
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

pub(crate) const VERTEX_STRIDE: usize = 48;

#[derive(Clone, Debug)]
pub(crate) struct CpuTexture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BlendMode3d {
    Opaque,
    Mask,
    Blend,
}

impl BlendMode3d {
    pub fn from_scene(mode: or_core::SceneAlphaMode) -> Self {
        match mode {
            or_core::SceneAlphaMode::Opaque => Self::Opaque,
            or_core::SceneAlphaMode::Mask => Self::Mask,
            or_core::SceneAlphaMode::Blend => Self::Blend,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct CpuMesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub color: [f32; 3],
    pub alpha: f32,
    pub metallic: f32,
    pub roughness: f32,
    pub emissive: [f32; 3],
    pub emissive_strength: f32,
    pub alpha_mode: BlendMode3d,
    pub alpha_cutoff: f32,
    pub double_sided: bool,
    pub unlit: bool,
    pub base_texture: Option<Arc<CpuTexture>>,
    pub orm_texture: Option<Arc<CpuTexture>>,
    pub normal_texture: Option<Arc<CpuTexture>>,
    pub emissive_texture: Option<Arc<CpuTexture>>,
    pub occlusion_texture: Option<Arc<CpuTexture>>,
    pub normal_scale: f32,
    pub uv_scale: [f32; 2],
}

impl CpuMesh {
    pub fn new(color: [f32; 3], metallic: f32, roughness: f32, emissive: f32) -> Self {
        Self {
            vertices: Vec::new(),
            indices: Vec::new(),
            color,
            alpha: 1.0,
            metallic,
            roughness,
            emissive: if emissive > 0.0 { color } else { [0.0; 3] },
            emissive_strength: if emissive > 0.0 { emissive * 4.0 } else { 1.0 },
            alpha_mode: BlendMode3d::Opaque,
            alpha_cutoff: 0.5,
            double_sided: false,
            unlit: false,
            base_texture: None,
            orm_texture: None,
            normal_texture: None,
            emissive_texture: None,
            occlusion_texture: None,
            normal_scale: 1.0,
            uv_scale: [1.0, 1.0],
        }
    }

    pub fn from_material(color: [f32; 3], material: &or_core::SceneMaterial) -> Self {
        let mut mesh = Self::new(color, material.metallic, material.roughness, 0.0);
        mesh.color = material.base_color;
        mesh.alpha = material.alpha;
        mesh.emissive = material.emissive;
        mesh.emissive_strength = material.emissive_strength;
        mesh.alpha_mode = BlendMode3d::from_scene(material.alpha_mode);
        mesh.alpha_cutoff = material.alpha_cutoff;
        mesh.double_sided = material.double_sided;
        mesh.unlit = material.unlit;
        mesh.normal_scale = material.normal_scale;
        mesh.uv_scale = material.uv_scale;
        mesh
    }

    pub fn push_vertex(&mut self, position: Vec3, normal: Vec3, uv: [f32; 2]) -> u32 {
        let index = self.vertices.len() as u32;
        self.vertices.push(Vertex {
            position: position.0,
            normal: normal.0,
            uv,
            color: [1.0, 1.0, 1.0, 1.0],
        });
        index
    }

    pub fn push_quad_flat(&mut self, points: [Vec3; 4], normal: Vec3) {
        let normal = normal.normalized();
        let base = self.vertices.len() as u32;
        for (p, uv) in points
            .into_iter()
            .zip([[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]])
        {
            self.push_vertex(p, normal, uv);
        }
        self.indices
            .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// Push a flat quad, selecting the winding that agrees with `normal`.
    pub fn push_quad_oriented(&mut self, points: [Vec3; 4], normal: Vec3) {
        let cross = points[1].sub(points[0]).cross(points[2].sub(points[0]));
        if cross.dot(normal) < 0.0 {
            self.push_quad_flat([points[0], points[3], points[2], points[1]], normal);
        } else {
            self.push_quad_flat(points, normal);
        }
    }

    pub fn push_triangle_oriented(
        &mut self,
        points: [Vec3; 3],
        normals: [Vec3; 3],
        uvs: [[f32; 2]; 3],
        normal: Vec3,
    ) {
        let cross = points[1].sub(points[0]).cross(points[2].sub(points[0]));
        let order = if cross.dot(normal) < 0.0 {
            [0, 2, 1]
        } else {
            [0, 1, 2]
        };
        let base = self.vertices.len() as u32;
        for index in order {
            self.push_vertex(points[index], normals[index], uvs[index]);
        }
        self.indices.extend([base, base + 1, base + 2]);
    }

    pub fn push_quad_smooth(
        &mut self,
        points: [Vec3; 4],
        normals: [Vec3; 4],
        uvs: [[f32; 2]; 4],
        normal: Vec3,
    ) {
        let cross = points[1].sub(points[0]).cross(points[2].sub(points[0]));
        let order = if cross.dot(normal) < 0.0 {
            [0, 3, 2, 1]
        } else {
            [0, 1, 2, 3]
        };
        let base = self.vertices.len() as u32;
        for index in order {
            self.push_vertex(points[index], normals[index], uvs[index]);
        }
        self.indices
            .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// Flip triangle winding for a contiguous index range (used when the model
    /// transform mirrors the geometry).
    fn flip_range(&mut self, start: usize) {
        for tri in self.indices[start..].chunks_exact_mut(3) {
            tri.swap(1, 2);
        }
    }

    pub fn add_transformed_box(&mut self, m: Mat4, center: [f32; 3], size: [f32; 3], bevel: f32) {
        if bevel > 0.0 {
            self.add_beveled_box(m, center, size, bevel);
            return;
        }
        let start = self.indices.len();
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
            self.push_quad_oriented(points, transform_normal(m, normal));
        }
        if mat4_det3(m) < 0.0 {
            self.flip_range(start);
        }
    }

    fn add_beveled_box(&mut self, m: Mat4, center: [f32; 3], size: [f32; 3], bevel: f32) {
        let start = self.indices.len();
        let half = [size[0] * 0.5, size[1] * 0.5, size[2] * 0.5];
        let b = bevel
            .min(half[0] * 0.49)
            .min(half[1] * 0.49)
            .min(half[2] * 0.49);
        let local = |p: [f32; 3]| {
            transform_point(
                m,
                Vec3::new(center[0] + p[0], center[1] + p[1], center[2] + p[2]),
            )
        };
        let normal = |n: [f32; 3]| transform_normal(m, Vec3::new(n[0], n[1], n[2]));
        // Inset face quads.
        for axis in 0..3 {
            for sign in [-1.0f32, 1.0] {
                let (u, v) = match axis {
                    0 => (1, 2),
                    1 => (2, 0),
                    _ => (0, 1),
                };
                let into = [axis; 3];
                let hu = half[u] - b;
                let hv = half[v] - b;
                let mut p = [0.0f32; 3];
                p[axis] = sign * half[axis];
                let make = |su: f32, sv: f32| {
                    let mut q = p;
                    q[u] = su * hu;
                    q[v] = sv * hv;
                    local(q)
                };
                let mut nrm = [0.0f32; 3];
                nrm[axis] = sign;
                let points = if sign > 0.0 {
                    [
                        make(-1.0, -1.0),
                        make(1.0, -1.0),
                        make(1.0, 1.0),
                        make(-1.0, 1.0),
                    ]
                } else {
                    [
                        make(1.0, -1.0),
                        make(-1.0, -1.0),
                        make(-1.0, 1.0),
                        make(1.0, 1.0),
                    ]
                };
                let _ = into;
                self.push_quad_oriented(points, normal(nrm));
            }
        }
        // Edge chamfers.
        for axis in 0..3 {
            let (i, j) = match axis {
                0 => (1, 2),
                1 => (2, 0),
                _ => (0, 1),
            };
            let hk = half[axis] - b;
            for si in [-1.0f32, 1.0] {
                for sj in [-1.0f32, 1.0] {
                    let make = |on_i: bool, k: f32| {
                        let mut p = [0.0f32; 3];
                        if on_i {
                            p[i] = si * half[i];
                            p[j] = sj * (half[j] - b);
                        } else {
                            p[i] = si * (half[i] - b);
                            p[j] = sj * half[j];
                        }
                        p[axis] = k;
                        local(p)
                    };
                    let points = [
                        make(true, -hk),
                        make(false, -hk),
                        make(false, hk),
                        make(true, hk),
                    ];
                    let mut nrm = [0.0f32; 3];
                    nrm[i] = si;
                    nrm[j] = sj;
                    self.push_quad_oriented(points, normal(nrm));
                }
            }
        }
        // Corner triangles.
        for sx in [-1.0f32, 1.0] {
            for sy in [-1.0f32, 1.0] {
                for sz in [-1.0f32, 1.0] {
                    let a = local([sx * half[0], sy * (half[1] - b), sz * (half[2] - b)]);
                    let bb = local([sx * (half[0] - b), sy * half[1], sz * (half[2] - b)]);
                    let c = local([sx * (half[0] - b), sy * (half[1] - b), sz * half[2]]);
                    let n = normal([sx, sy, sz]);
                    let uvs = [[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]];
                    self.push_triangle_oriented([a, bb, c], [n; 3], uvs, n);
                }
            }
        }
        if mat4_det3(m) < 0.0 {
            self.flip_range(start);
        }
    }

    /// Extrude a side profile `(z, y)` across `x in [-half_width, half_width]`.
    pub fn add_extruded_profile(&mut self, m: Mat4, profile: &[(f32, f32)], half_width: f32) {
        let start = self.indices.len();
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
            let pos_n = transform_normal(m, Vec3::new(1.0, 0.0, 0.0));
            let neg_n = transform_normal(m, Vec3::new(-1.0, 0.0, 0.0));
            let uvs = [[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]];
            self.push_triangle_oriented([c_pos, a_pos, b_pos], [pos_n; 3], uvs, pos_n);
            self.push_triangle_oriented([c_neg, a_neg, b_neg], [neg_n; 3], uvs, neg_n);
            // Top/bottom edge strip.
            let edge = Vec3::new(z1 - z0, y1 - y0, 0.0);
            let edge_normal = if edge.len() > 1e-8 {
                Vec3::new(edge.0[1], -edge.0[0], 0.0).normalized()
            } else {
                Vec3::new(0.0, 1.0, 0.0)
            };
            let world_normal = transform_normal(m, edge_normal);
            self.push_quad_oriented([a_pos, b_pos, b_neg, a_neg], world_normal);
        }
        if mat4_det3(m) < 0.0 {
            self.flip_range(start);
        }
    }

    /// X-axis cylinder (used for wheels), smooth normals, capped.
    pub fn add_cylinder_x(
        &mut self,
        m: Mat4,
        center: Vec3,
        radius: f32,
        width: f32,
        segments: u32,
    ) {
        let start = self.indices.len();
        let half = width * 0.5;
        let segments = segments.max(3);
        let cap_pos = transform_normal(m, Vec3::new(1.0, 0.0, 0.0));
        let cap_neg = transform_normal(m, Vec3::new(-1.0, 0.0, 0.0));
        let c_pos = transform_point(m, Vec3::new(center.0[0] + half, center.0[1], center.0[2]));
        let c_neg = transform_point(m, Vec3::new(center.0[0] - half, center.0[1], center.0[2]));
        for i in 0..segments {
            let a0 = std::f32::consts::TAU * i as f32 / segments as f32;
            let a1 = std::f32::consts::TAU * (i + 1) as f32 / segments as f32;
            let am = (a0 + a1) * 0.5;
            let local = |angle: f32, x: f32| {
                transform_point(
                    m,
                    Vec3::new(
                        center.0[0] + x,
                        center.0[1] + angle.cos() * radius,
                        center.0[2] + angle.sin() * radius,
                    ),
                )
            };
            let n0 = transform_normal(m, Vec3::new(0.0, a0.cos(), a0.sin()).normalized());
            let n1 = transform_normal(m, Vec3::new(0.0, a1.cos(), a1.sin()).normalized());
            let desired = transform_normal(m, Vec3::new(0.0, am.cos(), am.sin()).normalized());
            let a = local(a0, -half);
            let b = local(a0, half);
            let c = local(a1, half);
            let d = local(a1, -half);
            self.push_quad_smooth(
                [a, b, c, d],
                [n0, n0, n1, n1],
                [
                    [i as f32 / segments as f32, 0.0],
                    [i as f32 / segments as f32, 1.0],
                    [(i + 1) as f32 / segments as f32, 1.0],
                    [(i + 1) as f32 / segments as f32, 0.0],
                ],
                desired,
            );
            self.push_triangle_oriented(
                [c_pos, b, a],
                [cap_pos; 3],
                [[0.5, 0.5], [1.0, 0.0], [0.0, 0.0]],
                cap_pos,
            );
            self.push_triangle_oriented(
                [c_neg, d, c],
                [cap_neg; 3],
                [[0.5, 0.5], [0.0, 0.0], [1.0, 0.0]],
                cap_neg,
            );
        }
        if mat4_det3(m) < 0.0 {
            self.flip_range(start);
        }
    }

    /// Y-axis cone, base at `base.y`, apex at `base.y + height` (legacy kind).
    pub fn add_cone(&mut self, m: Mat4, base: Vec3, radius: f32, height: f32, segments: u32) {
        let start = self.indices.len();
        let segments = segments.max(3);
        let apex = transform_point(m, Vec3::new(base.0[0], base.0[1] + height, base.0[2]));
        let base_c = transform_point(m, base);
        let slope = radius / height.max(1e-6);
        let base_n = transform_normal(m, Vec3::new(0.0, -1.0, 0.0));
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
            let n0 = transform_normal(m, Vec3::new(a0.cos(), slope, a0.sin()).normalized());
            let n1 = transform_normal(m, Vec3::new(a1.cos(), slope, a1.sin()).normalized());
            let mid = (a0 + a1) * 0.5;
            let naive = transform_normal(m, Vec3::new(mid.cos(), 0.0, mid.sin()));
            let uvs = [
                [i as f32 / segments as f32, 0.0],
                [(i + 1) as f32 / segments as f32, 0.0],
                [(i as f32 + 0.5) / segments as f32, 1.0],
            ];
            self.push_triangle_oriented([p0, p1, apex], [n0, n1, n0], uvs, naive);
            self.push_triangle_oriented(
                [base_c, p1, p0],
                [base_n; 3],
                [[0.5, 0.5], [1.0, 0.0], [0.0, 0.0]],
                base_n,
            );
        }
        if mat4_det3(m) < 0.0 {
            self.flip_range(start);
        }
    }

    /// Ellipsoid with explicit smooth normals and outward winding.
    pub fn add_sphere(&mut self, m: Mat4, center: Vec3, radii: [f32; 3], rings: u32, sectors: u32) {
        let start = self.indices.len();
        let rings = rings.max(2);
        let sectors = sectors.max(3);
        let build = |r: u32, s: u32| -> (Vec3, Vec3, [f32; 2]) {
            let phi = std::f32::consts::PI * r as f32 / rings as f32;
            let theta = std::f32::consts::TAU * s as f32 / sectors as f32;
            let (sin_phi, cos_phi) = phi.sin_cos();
            let (sin_theta, cos_theta) = theta.sin_cos();
            let local = Vec3::new(sin_phi * cos_theta, cos_phi, sin_phi * sin_theta);
            let position = transform_point(
                m,
                Vec3::new(
                    center.0[0] + local.0[0] * radii[0],
                    center.0[1] + local.0[1] * radii[1],
                    center.0[2] + local.0[2] * radii[2],
                ),
            );
            let normal = transform_normal(
                m,
                Vec3::new(
                    local.0[0] / radii[0].max(1e-6),
                    local.0[1] / radii[1].max(1e-6),
                    local.0[2] / radii[2].max(1e-6),
                )
                .normalized(),
            );
            let uv = [s as f32 / sectors as f32, r as f32 / rings as f32];
            (position, normal, uv)
        };
        for r in 0..rings {
            for s in 0..sectors {
                let (p00, n00, u00) = build(r, s);
                let (p01, n01, u01) = build(r, s + 1);
                let (p11, n11, u11) = build(r + 1, s + 1);
                let (p10, n10, u10) = build(r + 1, s);
                let desired = n00.add(n11).normalized();
                if r > 0 {
                    self.push_triangle_oriented(
                        [p00, p01, p11],
                        [n00, n01, n11],
                        [u00, u01, u11],
                        desired,
                    );
                }
                if r + 1 < rings {
                    self.push_triangle_oriented(
                        [p00, p11, p10],
                        [n00, n11, n10],
                        [u00, u11, u10],
                        desired,
                    );
                }
            }
        }
        if mat4_det3(m) < 0.0 {
            self.flip_range(start);
        }
    }

    /// Y-axis cylinder centred at `center`, smooth sides, capped.
    pub fn add_cylinder_y(
        &mut self,
        m: Mat4,
        center: Vec3,
        radius: f32,
        height: f32,
        segments: u32,
    ) {
        let start = self.indices.len();
        let segments = segments.max(3);
        let half = height * 0.5;
        let top_n = transform_normal(m, Vec3::new(0.0, 1.0, 0.0));
        let bottom_n = transform_normal(m, Vec3::new(0.0, -1.0, 0.0));
        let top_c = transform_point(m, Vec3::new(center.0[0], center.0[1] + half, center.0[2]));
        let bottom_c = transform_point(m, Vec3::new(center.0[0], center.0[1] - half, center.0[2]));
        for i in 0..segments {
            let a0 = std::f32::consts::TAU * i as f32 / segments as f32;
            let a1 = std::f32::consts::TAU * (i + 1) as f32 / segments as f32;
            let ring = |angle: f32, y: f32| {
                transform_point(
                    m,
                    Vec3::new(
                        center.0[0] + angle.cos() * radius,
                        center.0[1] + y,
                        center.0[2] + angle.sin() * radius,
                    ),
                )
            };
            let n0 = transform_normal(m, Vec3::new(a0.cos(), 0.0, a0.sin()));
            let n1 = transform_normal(m, Vec3::new(a1.cos(), 0.0, a1.sin()));
            let mid = (a0 + a1) * 0.5;
            let desired = transform_normal(m, Vec3::new(mid.cos(), 0.0, mid.sin()));
            let b0 = ring(a0, -half);
            let b1 = ring(a1, -half);
            let t1 = ring(a1, half);
            let t0 = ring(a0, half);
            self.push_quad_smooth(
                [b0, b1, t1, t0],
                [n0, n1, n1, n0],
                [
                    [i as f32 / segments as f32, 0.0],
                    [(i + 1) as f32 / segments as f32, 0.0],
                    [(i + 1) as f32 / segments as f32, 1.0],
                    [i as f32 / segments as f32, 1.0],
                ],
                desired,
            );
            self.push_triangle_oriented(
                [top_c, t0, t1],
                [top_n; 3],
                [[0.5, 0.5], [0.0, 0.0], [1.0, 0.0]],
                top_n,
            );
            self.push_triangle_oriented(
                [bottom_c, b1, b0],
                [bottom_n; 3],
                [[0.5, 0.5], [1.0, 0.0], [0.0, 0.0]],
                bottom_n,
            );
        }
        if mat4_det3(m) < 0.0 {
            self.flip_range(start);
        }
    }

    /// Y-axis cone centred at `center`.
    pub fn add_cone_centered(
        &mut self,
        m: Mat4,
        center: Vec3,
        radius: f32,
        height: f32,
        segments: u32,
    ) {
        self.add_cone(
            m,
            Vec3::new(center.0[0], center.0[1] - height * 0.5, center.0[2]),
            radius,
            height,
            segments,
        );
    }

    pub fn add_torus(
        &mut self,
        m: Mat4,
        center: Vec3,
        major_radius: f32,
        minor_radius: f32,
        major_segments: u32,
        minor_segments: u32,
    ) {
        let start = self.indices.len();
        let major = major_segments.max(3);
        let minor = minor_segments.max(3);
        let build = |i: u32, j: u32| -> (Vec3, Vec3, [f32; 2]) {
            let u = std::f32::consts::TAU * i as f32 / major as f32;
            let v = std::f32::consts::TAU * j as f32 / minor as f32;
            let (su, cu) = u.sin_cos();
            let (sv, cv) = v.sin_cos();
            let position = transform_point(
                m,
                Vec3::new(
                    center.0[0] + (major_radius + minor_radius * cv) * cu,
                    center.0[1] + minor_radius * sv,
                    center.0[2] + (major_radius + minor_radius * cv) * su,
                ),
            );
            let normal = transform_normal(m, Vec3::new(cv * cu, sv, cv * su).normalized());
            let uv = [i as f32 / major as f32, j as f32 / minor as f32];
            (position, normal, uv)
        };
        for i in 0..major {
            for j in 0..minor {
                let (p00, n00, u00) = build(i, j);
                let (p01, n01, u01) = build(i, j + 1);
                let (p11, n11, u11) = build(i + 1, j + 1);
                let (p10, n10, u10) = build(i + 1, j);
                let desired = n00.add(n11).normalized();
                self.push_quad_smooth(
                    [p00, p01, p11, p10],
                    [n00, n01, n11, n10],
                    [u00, u01, u11, u10],
                    desired,
                );
            }
        }
        if mat4_det3(m) < 0.0 {
            self.flip_range(start);
        }
    }

    pub fn add_capsule(
        &mut self,
        m: Mat4,
        center: Vec3,
        radius: f32,
        height: f32,
        segments: u32,
        rings: u32,
    ) {
        let half = height * 0.5;
        self.add_cylinder_y(m, center, radius, height, segments);
        let top = Vec3::new(center.0[0], center.0[1] + half, center.0[2]);
        let bottom = Vec3::new(center.0[0], center.0[1] - half, center.0[2]);
        let hemisphere_rings = (rings / 2).max(2);
        self.add_sphere_part(m, top, radius, hemisphere_rings, segments, true);
        self.add_sphere_part(m, bottom, radius, hemisphere_rings, segments, false);
    }

    fn add_sphere_part(
        &mut self,
        m: Mat4,
        center: Vec3,
        radius: f32,
        rings: u32,
        sectors: u32,
        top: bool,
    ) {
        let start = self.indices.len();
        let rings = rings.max(1);
        let sectors = sectors.max(3);
        let build = |r: u32, s: u32| -> (Vec3, Vec3, [f32; 2]) {
            let t = r as f32 / rings as f32;
            let phi = if top {
                t * std::f32::consts::FRAC_PI_2
            } else {
                std::f32::consts::PI - t * std::f32::consts::FRAC_PI_2
            };
            let theta = std::f32::consts::TAU * s as f32 / sectors as f32;
            let (sin_phi, cos_phi) = phi.sin_cos();
            let (sin_theta, cos_theta) = theta.sin_cos();
            let local = Vec3::new(sin_phi * cos_theta, cos_phi, sin_phi * sin_theta);
            let position = transform_point(
                m,
                Vec3::new(
                    center.0[0] + local.0[0] * radius,
                    center.0[1] + local.0[1] * radius,
                    center.0[2] + local.0[2] * radius,
                ),
            );
            let normal = transform_normal(m, local.normalized());
            (position, normal, [s as f32 / sectors as f32, t])
        };
        for r in 0..rings {
            for s in 0..sectors {
                let (p00, n00, u00) = build(r, s);
                let (p01, n01, u01) = build(r, s + 1);
                let (p11, n11, u11) = build(r + 1, s + 1);
                let (p10, n10, u10) = build(r + 1, s);
                let desired = n00.add(n11).normalized();
                self.push_quad_smooth(
                    [p00, p01, p11, p10],
                    [n00, n01, n11, n10],
                    [u00, u01, u11, u10],
                    desired,
                );
            }
        }
        if mat4_det3(m) < 0.0 {
            self.flip_range(start);
        }
    }

    /// Revolve a `[radius, height]` profile around Y.
    pub fn add_lathe(&mut self, m: Mat4, profile: &[[f32; 2]], segments: u32) {
        let start = self.indices.len();
        let segments = segments.max(3);
        if profile.len() < 2 {
            return;
        }
        let mut area = 0.0f32;
        for i in 0..profile.len() {
            let a = profile[i];
            let b = profile[(i + 1) % profile.len()];
            area += a[0] * b[1] - b[0] * a[1];
        }
        let orient = if area >= 0.0 { 1.0 } else { -1.0 };
        let mut normals: Vec<[f32; 2]> = Vec::with_capacity(profile.len());
        for i in 0..profile.len() {
            let prev = profile[(i + profile.len() - 1) % profile.len()];
            let next = profile[(i + 1) % profile.len()];
            let dr = next[0] - prev[0];
            let dy = next[1] - prev[1];
            let mut n = [dy * orient, -dr * orient];
            let len = (n[0] * n[0] + n[1] * n[1]).sqrt();
            if len > 1e-8 {
                n[0] /= len;
                n[1] /= len;
            } else {
                n = [1.0, 0.0];
            }
            normals.push(n);
        }
        for i in 0..profile.len() - 1 {
            let (r0, y0) = (profile[i][0].max(0.0), profile[i][1]);
            let (r1, y1) = (profile[i + 1][0].max(0.0), profile[i + 1][1]);
            let n0 = normals[i];
            let n1 = normals[i + 1];
            for s in 0..segments {
                let th0 = std::f32::consts::TAU * s as f32 / segments as f32;
                let th1 = std::f32::consts::TAU * (s + 1) as f32 / segments as f32;
                let point = |r: f32, y: f32, th: f32| {
                    transform_point(m, Vec3::new(r * th.cos(), y, r * th.sin()))
                };
                let normal = |n: [f32; 2], th: f32| {
                    transform_normal(
                        m,
                        Vec3::new(n[0] * th.cos(), n[1], n[0] * th.sin()).normalized(),
                    )
                };
                let p00 = point(r0, y0, th0);
                let p01 = point(r0, y0, th1);
                let p11 = point(r1, y1, th1);
                let p10 = point(r1, y1, th0);
                let n00 = normal(n0, th0);
                let n01 = normal(n0, th1);
                let n11 = normal(n1, th1);
                let n10 = normal(n1, th0);
                let desired = transform_normal(
                    m,
                    Vec3::new(
                        (n0[0] + n1[0]) * th0.cos(),
                        n0[1] + n1[1],
                        (n0[0] + n1[0]) * th0.sin(),
                    ),
                );
                let uvs = [
                    [s as f32 / segments as f32, i as f32 / profile.len() as f32],
                    [
                        (s + 1) as f32 / segments as f32,
                        i as f32 / profile.len() as f32,
                    ],
                    [
                        (s + 1) as f32 / segments as f32,
                        (i + 1) as f32 / profile.len() as f32,
                    ],
                    [
                        s as f32 / segments as f32,
                        (i + 1) as f32 / profile.len() as f32,
                    ],
                ];
                self.push_quad_smooth([p00, p01, p11, p10], [n00, n01, n11, n10], uvs, desired);
            }
        }
        if mat4_det3(m) < 0.0 {
            self.flip_range(start);
        }
    }

    /// Extrude a 2D polygon `[x, y]` along Z, optionally bevelled.
    pub fn add_extrude(&mut self, m: Mat4, profile: &[[f32; 2]], depth: f32, bevel: f32) {
        let start = self.indices.len();
        if profile.len() < 3 {
            return;
        }
        let (ccw, triangles) = triangulate_polygon(profile);
        let (u, v) = polygon_uv_bounds(profile);
        let half = depth * 0.5;
        let b = bevel.min(depth * 0.49);
        let cap_profile = if b > 0.0 {
            offset_polygon(profile, ccw, b)
        } else {
            profile.to_vec()
        };
        let (cap_ccw, cap_triangles) = triangulate_polygon(&cap_profile);
        let _ = cap_ccw;
        let center = polygon_centroid(profile);
        let local = |auto: [f32; 3]| transform_point(m, Vec3::new(auto[0], auto[1], auto[2]));
        let normal_of = |n: [f32; 3]| transform_normal(m, Vec3::new(n[0], n[1], n[2]));

        // Caps.
        for tri in &cap_triangles {
            let pts = tri.map(|i| {
                let p = cap_profile[i];
                local([p[0], p[1], half])
            });
            let n = normal_of([0.0, 0.0, 1.0]);
            let uvs = tri.map(|i| {
                let p = cap_profile[i];
                [
                    0.5 + (p[0] - center[0]) / u.max(1e-6),
                    0.5 + (p[1] - center[1]) / v.max(1e-6),
                ]
            });
            self.push_triangle_oriented(pts, [n; 3], uvs, n);

            let pts = tri.map(|i| {
                let p = cap_profile[i];
                local([p[0], p[1], -half])
            });
            let n = normal_of([0.0, 0.0, -1.0]);
            let uvs = tri.map(|i| {
                let p = cap_profile[i];
                [
                    0.5 + (p[0] - center[0]) / u.max(1e-6),
                    0.5 + (p[1] - center[1]) / v.max(1e-6),
                ]
            });
            self.push_triangle_oriented(pts, [n; 3], uvs, n);
        }

        // Side walls, with chamfer bands when bevelled.
        let count = profile.len();
        let mut edge_normals = Vec::with_capacity(count);
        for i in 0..count {
            let a = profile[i];
            let bpt = profile[(i + 1) % count];
            let dx = bpt[0] - a[0];
            let dy = bpt[1] - a[1];
            let mut n = if ccw { [dy, -dx] } else { [-dy, dx] };
            let len = (n[0] * n[0] + n[1] * n[1]).sqrt();
            if len > 1e-8 {
                n[0] /= len;
                n[1] /= len;
            } else {
                n = [1.0, 0.0];
            }
            edge_normals.push(n);
        }
        let side_lo = if b > 0.0 { -half + b } else { -half };
        let side_hi = if b > 0.0 { half - b } else { half };
        for i in 0..count {
            let a = profile[i];
            let bpt = profile[(i + 1) % count];
            let ca = cap_profile[i];
            let cb = cap_profile[(i + 1) % count];
            let n = edge_normals[i];
            let world_n = normal_of([n[0], n[1], 0.0]);
            let quad = [
                local([a[0], a[1], side_lo]),
                local([bpt[0], bpt[1], side_lo]),
                local([bpt[0], bpt[1], side_hi]),
                local([a[0], a[1], side_hi]),
            ];
            self.push_quad_oriented(quad, world_n);
            if b > 0.0 {
                let top = [
                    local([a[0], a[1], side_hi]),
                    local([bpt[0], bpt[1], side_hi]),
                    local([cb[0], cb[1], half]),
                    local([ca[0], ca[1], half]),
                ];
                let top_n = normal_of([n[0], n[1], 1.0]);
                self.push_quad_oriented(top, top_n);
                let bottom = [
                    local([ca[0], ca[1], -half]),
                    local([cb[0], cb[1], -half]),
                    local([bpt[0], bpt[1], side_lo]),
                    local([a[0], a[1], side_lo]),
                ];
                let bottom_n = normal_of([n[0], n[1], -1.0]);
                self.push_quad_oriented(bottom, bottom_n);
            }
        }
        let _ = triangles;
        if mat4_det3(m) < 0.0 {
            self.flip_range(start);
        }
    }

    pub fn add_loft(&mut self, m: Mat4, sections: &[or_core::LoftSection], closed: bool) {
        if sections.len() < 2 {
            return;
        }
        let start = self.indices.len();
        let sides = sections[0].sides.max(3);
        let stations: Vec<Vec<[f32; 3]>> = sections
            .iter()
            .map(|section| {
                let rot = mat4_rot_z(section.rotation_degrees);
                (0..sides)
                    .map(|s| {
                        let angle = std::f32::consts::TAU * s as f32 / sides as f32;
                        let local = Vec3::new(
                            section.radii[0] * angle.cos(),
                            section.radii[1] * angle.sin(),
                            0.0,
                        );
                        let rotated = transform_point(rot, local);
                        [
                            rotated.0[0] + section.position[0],
                            rotated.0[1] + section.position[1],
                            rotated.0[2] + section.position[2],
                        ]
                    })
                    .collect()
            })
            .collect();
        let ring_count = sections.len();
        let segment_count = if closed { ring_count } else { ring_count - 1 };
        let mut grid_pos = Vec::with_capacity((ring_count + 1) * sides as usize);
        let mut grid_uv = Vec::with_capacity((ring_count + 1) * sides as usize);
        for (r, ring) in stations.iter().enumerate() {
            for s in 0..sides as usize {
                grid_pos.push(ring[s]);
                grid_uv.push([s as f32 / sides as f32, r as f32 / ring_count.max(1) as f32]);
            }
        }
        let mut faces: Vec<[u32; 3]> = Vec::new();
        for r in 0..segment_count {
            let r1 = (r + 1) % ring_count;
            let center0 = ring_center(&stations[r]);
            let center1 = ring_center(&stations[r1]);
            for s in 0..sides as usize {
                let s1 = (s + 1) % sides as usize;
                let v00 = (r * sides as usize + s) as u32;
                let v01 = (r * sides as usize + s1) as u32;
                let v10 = (r1 * sides as usize + s) as u32;
                let v11 = (r1 * sides as usize + s1) as u32;
                let desired = face_outward_guess(
                    [
                        Vec3(grid_pos[v00 as usize]),
                        Vec3(grid_pos[v01 as usize]),
                        Vec3(grid_pos[v11 as usize]),
                        Vec3(grid_pos[v10 as usize]),
                    ],
                    center0.add(center1).mul(0.5),
                );
                push_grid_quad(
                    &mut faces,
                    &mut grid_pos,
                    [v00, v01, v11, v10],
                    desired,
                    [
                        r as f32 / ring_count as f32,
                        (r + 1) as f32 / ring_count as f32,
                    ],
                );
            }
        }
        // End caps when the loft is open.
        if !closed {
            let first_dir = Vec3(stations[0][0]).sub(Vec3(stations[1][0])).normalized();
            let last_dir = Vec3(stations[ring_count - 1][0])
                .sub(Vec3(stations[ring_count - 2][0]))
                .normalized();
            add_ring_cap(&mut faces, &mut grid_pos, &stations, 0, sides, first_dir);
            add_ring_cap(
                &mut faces,
                &mut grid_pos,
                &stations,
                ring_count - 1,
                sides,
                last_dir,
            );
        }
        self.append_mesh(m, &grid_pos, &grid_uv, &faces, None);
        if mat4_det3(m) < 0.0 {
            self.flip_range(start);
        }
    }

    pub fn add_sweep(&mut self, m: Mat4, path: &[[f32; 3]], radius: f32, sides: u32, closed: bool) {
        if path.len() < 2 {
            return;
        }
        let start = self.indices.len();
        let sides = sides.max(3);
        let count = path.len();
        let mut tangents = Vec::with_capacity(count);
        for i in 0..count {
            let prev = if i == 0 {
                if closed { count - 1 } else { 0 }
            } else {
                i - 1
            };
            let next = if i + 1 == count {
                if closed { 0 } else { count - 1 }
            } else {
                i + 1
            };
            let a = Vec3(path[prev]);
            let b = Vec3(path[next]);
            tangents.push(b.sub(a).normalized());
        }
        let mut rings: Vec<Vec<[f32; 3]>> = Vec::with_capacity(count);
        let mut up_hint = Vec3::new(0.0, 1.0, 0.0);
        for i in 0..count {
            let tangent = tangents[i];
            if tangent.dot(up_hint).abs() > 0.98 {
                up_hint = Vec3::new(1.0, 0.0, 0.0);
            }
            let side = tangent.cross(up_hint).normalized();
            let normal = side.cross(tangent).normalized();
            let center = Vec3(path[i]);
            let ring: Vec<[f32; 3]> = (0..sides)
                .map(|s| {
                    let angle = std::f32::consts::TAU * s as f32 / sides as f32;
                    let offset = side
                        .mul(angle.cos() * radius)
                        .add(normal.mul(angle.sin() * radius));
                    center.add(offset).0
                })
                .collect();
            rings.push(ring);
        }
        let segment_count = if closed { count } else { count - 1 };
        let mut positions = Vec::with_capacity(count * sides as usize);
        let mut uvs = Vec::with_capacity(count * sides as usize);
        for (r, ring) in rings.iter().enumerate() {
            for (s, point) in ring.iter().enumerate() {
                positions.push(*point);
                uvs.push([s as f32 / sides as f32, r as f32 / count as f32]);
            }
        }
        let mut faces: Vec<[u32; 3]> = Vec::new();
        for r in 0..segment_count {
            let r1 = (r + 1) % count;
            let center0 = Vec3(path[r]);
            let center1 = Vec3(path[r1]);
            for s in 0..sides as usize {
                let s1 = (s + 1) % sides as usize;
                let v00 = (r * sides as usize + s) as u32;
                let v01 = (r * sides as usize + s1) as u32;
                let v10 = (r1 * sides as usize + s) as u32;
                let v11 = (r1 * sides as usize + s1) as u32;
                let desired = face_outward_guess(
                    [
                        Vec3(positions[v00 as usize]),
                        Vec3(positions[v01 as usize]),
                        Vec3(positions[v11 as usize]),
                        Vec3(positions[v10 as usize]),
                    ],
                    center0.add(center1).mul(0.5),
                );
                push_grid_quad(
                    &mut faces,
                    &mut positions,
                    [v00, v01, v11, v10],
                    desired,
                    [r as f32 / count as f32, (r + 1) as f32 / count as f32],
                );
            }
        }
        if !closed {
            let first_dir = Vec3(path[0]).sub(Vec3(path[1])).normalized();
            let last_dir = Vec3(path[count - 1])
                .sub(Vec3(path[count - 2]))
                .normalized();
            add_ring_cap(&mut faces, &mut positions, &rings, 0, sides, first_dir);
            add_ring_cap(
                &mut faces,
                &mut positions,
                &rings,
                count - 1,
                sides,
                last_dir,
            );
        }
        self.append_mesh(m, &positions, &uvs, &faces, None);
        if mat4_det3(m) < 0.0 {
            self.flip_range(start);
        }
    }

    pub fn add_mesh(
        &mut self,
        m: Mat4,
        vertices: &[[f32; 3]],
        normals: &[[f32; 3]],
        uvs: &[[f32; 2]],
        indices: &[u32],
    ) {
        self.add_mesh_colored(m, vertices, normals, uvs, None, indices);
    }

    /// Indexed mesh with optional per-vertex RGBA colour.
    pub fn add_mesh_colored(
        &mut self,
        m: Mat4,
        vertices: &[[f32; 3]],
        normals: &[[f32; 3]],
        uvs: &[[f32; 2]],
        colors: Option<&[[f32; 4]]>,
        indices: &[u32],
    ) {
        let start = self.indices.len();
        let computed = if normals.len() == vertices.len() {
            normals
                .iter()
                .map(|n| transform_normal(m, Vec3(*n)).0)
                .collect::<Vec<_>>()
        } else {
            smooth_normals(vertices, indices)
                .into_iter()
                .map(|n| transform_normal(m, Vec3(n)).0)
                .collect::<Vec<_>>()
        };
        let positions: Vec<[f32; 3]> = vertices
            .iter()
            .map(|p| transform_point(m, Vec3(*p)).0)
            .collect();
        let uv_list: Vec<[f32; 2]> = (0..vertices.len())
            .map(|i| uvs.get(i).copied().unwrap_or([0.0, 0.0]))
            .collect();
        let base = self.vertices.len() as u32;
        for i in 0..vertices.len() {
            let index = self.push_vertex(Vec3(positions[i]), Vec3(computed[i]), uv_list[i]);
            if let Some(colors) = colors
                && let Some(color) = colors.get(i)
                && let Some(vertex) = self.vertices.get_mut(index as usize)
            {
                vertex.color = *color;
            }
        }
        for tri in indices.chunks_exact(3) {
            self.indices
                .extend([base + tri[0], base + tri[1], base + tri[2]]);
        }
        if mat4_det3(m) < 0.0 {
            self.flip_range(start);
        }
    }

    /// Append a grid-style mesh (already in local space) and compute smooth
    /// normals from its triangles, then transform with `m`.
    pub fn append_mesh(
        &mut self,
        m: Mat4,
        positions: &[[f32; 3]],
        uvs: &[[f32; 2]],
        faces: &[[u32; 3]],
        _normals_hint: Option<Vec<[f32; 3]>>,
    ) {
        if positions.is_empty() || faces.is_empty() {
            return;
        }
        let normals = smooth_normals(positions, &faces.concat());
        let base = self.vertices.len() as u32;
        for (i, position) in positions.iter().enumerate() {
            let p = transform_point(m, Vec3(*position));
            let n = transform_normal(m, Vec3(normals[i]));
            self.push_vertex(p, n, uvs.get(i).copied().unwrap_or([0.0, 0.0]));
        }
        for tri in faces {
            self.indices
                .extend([base + tri[0], base + tri[1], base + tri[2]]);
        }
    }

    pub fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        if self.vertices.is_empty() {
            return ([0.0; 3], [0.0; 3]);
        }
        let mut min = [f32::MAX; 3];
        let mut max = [f32::MIN; 3];
        for v in &self.vertices {
            for i in 0..3 {
                min[i] = min[i].min(v.position[i]);
                max[i] = max[i].max(v.position[i]);
            }
        }
        (min, max)
    }

    pub fn center(&self) -> [f32; 3] {
        let (min, max) = self.bounds();
        [
            (min[0] + max[0]) * 0.5,
            (min[1] + max[1]) * 0.5,
            (min[2] + max[2]) * 0.5,
        ]
    }
}

fn ring_center(ring: &[[f32; 3]]) -> Vec3 {
    if ring.is_empty() {
        return Vec3::new(0.0, 0.0, 0.0);
    }
    let sum = ring
        .iter()
        .fold(Vec3::new(0.0, 0.0, 0.0), |acc, p| acc.add(Vec3(*p)));
    sum.mul(1.0 / ring.len() as f32)
}

fn face_outward_guess(points: [Vec3; 4], center: Vec3) -> Vec3 {
    let face_center = points
        .iter()
        .fold(Vec3::new(0.0, 0.0, 0.0), |acc, p| acc.add(*p))
        .mul(0.25);
    face_center.sub(center).normalized()
}

/// Write one grid quad with the winding that agrees with `desired`.
fn push_grid_quad(
    faces: &mut Vec<[u32; 3]>,
    positions: &mut [[f32; 3]],
    [v00, v01, v11, v10]: [u32; 4],
    desired: Vec3,
    _rows: [f32; 2],
) {
    let p0 = Vec3(positions[v00 as usize]);
    let p1 = Vec3(positions[v01 as usize]);
    let p2 = Vec3(positions[v11 as usize]);
    let p3 = Vec3(positions[v10 as usize]);
    let cross = p1.sub(p0).cross(p2.sub(p0));
    if cross.dot(desired) < 0.0 {
        faces.push([v00, v11, v01]);
        faces.push([v00, v10, v11]);
    } else {
        faces.push([v00, v01, v11]);
        faces.push([v00, v11, v10]);
    }
    let _ = p3;
}

fn add_ring_cap(
    faces: &mut Vec<[u32; 3]>,
    positions: &mut Vec<[f32; 3]>,
    rings: &[Vec<[f32; 3]>],
    ring_index: usize,
    sides: u32,
    desired: Vec3,
) {
    let Some(ring) = rings.get(ring_index) else {
        return;
    };
    let center = ring_center(ring);
    let center_index = positions.len() as u32;
    positions.push(center.0);
    let base = ring_index as u32 * sides;
    for s in 0..sides {
        let s1 = (s + 1) % sides;
        let p0 = Vec3(positions[(base + s) as usize]);
        let p1 = Vec3(positions[(base + s1) as usize]);
        let cross = p0.sub(center).cross(p1.sub(center));
        if cross.dot(desired) < 0.0 {
            faces.push([center_index, base + s1, base + s]);
        } else {
            faces.push([center_index, base + s, base + s1]);
        }
    }
}

fn smooth_normals(positions: &[[f32; 3]], indices: &[u32]) -> Vec<[f32; 3]> {
    let mut normals = vec![[0.0f32; 3]; positions.len()];
    for tri in indices.chunks_exact(3) {
        let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if a >= positions.len() || b >= positions.len() || c >= positions.len() {
            continue;
        }
        let pa = Vec3(positions[a]);
        let pb = Vec3(positions[b]);
        let pc = Vec3(positions[c]);
        let n = pb.sub(pa).cross(pc.sub(pa));
        if n.len() <= 1e-12 {
            continue;
        }
        for index in [a, b, c] {
            normals[index][0] += n.0[0];
            normals[index][1] += n.0[1];
            normals[index][2] += n.0[2];
        }
    }
    normals
        .into_iter()
        .map(|n| Vec3(n).normalized().0)
        .collect()
}

fn polygon_centroid(profile: &[[f32; 2]]) -> [f32; 2] {
    let mut sum = [0.0f32; 2];
    for p in profile {
        sum[0] += p[0];
        sum[1] += p[1];
    }
    let n = profile.len().max(1) as f32;
    [sum[0] / n, sum[1] / n]
}

fn polygon_uv_bounds(profile: &[[f32; 2]]) -> (f32, f32) {
    let mut min = [f32::MAX; 2];
    let mut max = [f32::MIN; 2];
    for p in profile {
        for i in 0..2 {
            min[i] = min[i].min(p[i]);
            max[i] = max[i].max(p[i]);
        }
    }
    ((max[0] - min[0]).max(1e-6), (max[1] - min[1]).max(1e-6))
}

fn polygon_signed_area(profile: &[[f32; 2]]) -> f32 {
    let mut area = 0.0f32;
    for i in 0..profile.len() {
        let a = profile[i];
        let b = profile[(i + 1) % profile.len()];
        area += a[0] * b[1] - b[0] * a[1];
    }
    area * 0.5
}

fn point_in_triangle(p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> bool {
    let cross = |u: [f32; 2], v: [f32; 2], w: [f32; 2]| {
        (v[0] - u[0]) * (w[1] - u[1]) - (v[1] - u[1]) * (w[0] - u[0])
    };
    let d1 = cross(a, b, p);
    let d2 = cross(b, c, p);
    let d3 = cross(c, a, p);
    let has_neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let has_pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(has_neg && has_pos)
}

/// Ear-clipping triangulation of a simple polygon. Returns `(is_ccw, triangles)`.
fn triangulate_polygon(profile: &[[f32; 2]]) -> (bool, Vec<[usize; 3]>) {
    let count = profile.len();
    if count < 3 {
        return (true, Vec::new());
    }
    let area = polygon_signed_area(profile);
    let ccw = area >= 0.0;
    let mut remaining: Vec<usize> = (0..count).collect();
    if !ccw {
        remaining.reverse();
    }
    let mut triangles = Vec::with_capacity(count - 2);
    let cross = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let mut guard = count * count + 16;
    while remaining.len() > 3 && guard > 0 {
        guard -= 1;
        let mut clipped = false;
        let n = remaining.len();
        for i in 0..n {
            let prev = remaining[(i + n - 1) % n];
            let curr = remaining[i];
            let next = remaining[(i + 1) % n];
            let a = profile[prev];
            let b = profile[curr];
            let c = profile[next];
            if cross(a, b, c) <= 1e-9 {
                continue;
            }
            if remaining.iter().any(|&other| {
                other != prev
                    && other != curr
                    && other != next
                    && point_in_triangle(profile[other], a, b, c)
            }) {
                continue;
            }
            let tri = if ccw {
                [prev, curr, next]
            } else {
                [next, curr, prev]
            };
            triangles.push(tri);
            remaining.remove(i);
            clipped = true;
            break;
        }
        if !clipped {
            break;
        }
    }
    if remaining.len() == 3 {
        let [a, b, c] = [remaining[0], remaining[1], remaining[2]];
        let tri = if ccw { [a, b, c] } else { [c, b, a] };
        if cross(profile[tri[0]], profile[tri[1]], profile[tri[2]]).abs() > 1e-12 {
            triangles.push(tri);
        }
    }
    (ccw, triangles)
}

/// Offset a simple polygon inward by `inset` using per-edge normals.
fn offset_polygon(profile: &[[f32; 2]], ccw: bool, inset: f32) -> Vec<[f32; 2]> {
    let count = profile.len();
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let prev = profile[(i + count - 1) % count];
        let curr = profile[i];
        let next = profile[(i + 1) % count];
        let edge_normal = |a: [f32; 2], b: [f32; 2]| {
            let dx = b[0] - a[0];
            let dy = b[1] - a[1];
            let len = (dx * dx + dy * dy).sqrt().max(1e-9);
            if ccw {
                [dy / len, -dx / len]
            } else {
                [-dy / len, dx / len]
            }
        };
        let n0 = edge_normal(prev, curr);
        let n1 = edge_normal(curr, next);
        let mut n = [n0[0] + n1[0], n0[1] + n1[1]];
        let len = (n[0] * n[0] + n[1] * n[1]).sqrt();
        if len > 1e-9 {
            n[0] /= len;
            n[1] /= len;
        } else {
            n = [0.0, 0.0];
        }
        out.push([curr[0] - n[0] * inset, curr[1] - n[1] * inset]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signed_volume(mesh: &CpuMesh) -> f32 {
        let mut volume = 0.0f32;
        for tri in mesh.indices.chunks_exact(3) {
            let a = Vec3(mesh.vertices[tri[0] as usize].position);
            let b = Vec3(mesh.vertices[tri[1] as usize].position);
            let c = Vec3(mesh.vertices[tri[2] as usize].position);
            volume += a.dot(b.cross(c)) / 6.0;
        }
        volume
    }

    fn assert_unit_normals(mesh: &CpuMesh) {
        for vertex in &mesh.vertices {
            let len = Vec3(vertex.normal).len();
            assert!(
                (len - 1.0).abs() < 1e-3,
                "normal {:?} has length {len}",
                vertex.normal
            );
        }
    }

    #[test]
    fn primitives_have_outward_winding_and_smooth_normals() {
        let identity = mat4_identity();

        let mut sphere = CpuMesh::new([1.0; 3], 0.0, 0.5, 0.0);
        sphere.add_sphere(identity, Vec3::new(0.0, 0.0, 0.0), [1.0; 3], 16, 24);
        assert_unit_normals(&sphere);
        assert!(
            signed_volume(&sphere) > 4.0,
            "sphere volume {}",
            signed_volume(&sphere)
        );
        for vertex in &sphere.vertices {
            let p = Vec3(vertex.position);
            assert!(p.dot(Vec3(vertex.normal)) > 0.0, "outward normal expected");
        }

        let mut box_mesh = CpuMesh::new([1.0; 3], 0.0, 0.5, 0.0);
        box_mesh.add_transformed_box(identity, [0.0; 3], [1.0, 2.0, 3.0], 0.0);
        assert!((signed_volume(&box_mesh) - 6.0).abs() < 1e-4);

        let mut beveled = CpuMesh::new([1.0; 3], 0.0, 0.5, 0.0);
        beveled.add_transformed_box(identity, [0.0; 3], [1.0, 2.0, 3.0], 0.1);
        let volume = signed_volume(&beveled);
        assert!(volume > 5.0 && volume < 6.0, "bevel volume {volume}");

        let mut cylinder = CpuMesh::new([1.0; 3], 0.0, 0.5, 0.0);
        cylinder.add_cylinder_y(identity, Vec3::new(0.0, 0.0, 0.0), 1.0, 2.0, 32);
        assert_unit_normals(&cylinder);
        assert!(
            signed_volume(&cylinder) > 5.0,
            "cylinder volume {}",
            signed_volume(&cylinder)
        );

        let mut cone = CpuMesh::new([1.0; 3], 0.0, 0.5, 0.0);
        cone.add_cone(identity, Vec3::new(0.0, 0.0, 0.0), 1.0, 2.0, 32);
        assert_unit_normals(&cone);
        assert!(signed_volume(&cone) > 1.5);

        let mut torus = CpuMesh::new([1.0; 3], 0.0, 0.5, 0.0);
        torus.add_torus(identity, Vec3::new(0.0, 0.0, 0.0), 1.0, 0.25, 32, 16);
        assert_unit_normals(&torus);
        assert!(signed_volume(&torus) > 0.8);

        let mut capsule = CpuMesh::new([1.0; 3], 0.0, 0.5, 0.0);
        capsule.add_capsule(identity, Vec3::new(0.0, 0.0, 0.0), 0.5, 1.0, 24, 8);
        assert!(signed_volume(&capsule) > 0.5);
    }

    #[test]
    fn constructed_geometry_closes_with_positive_volume() {
        let identity = mat4_identity();
        let mut extrude = CpuMesh::new([1.0; 3], 0.0, 0.5, 0.0);
        extrude.add_extrude(
            identity,
            &[[0.0, 0.0], [2.0, 0.0], [2.0, 1.0], [0.0, 1.0]],
            1.0,
            0.0,
        );
        let volume = signed_volume(&extrude);
        assert!((volume - 2.0).abs() < 1e-3, "extrude volume {volume}");

        let mut beveled = CpuMesh::new([1.0; 3], 0.0, 0.5, 0.0);
        beveled.add_extrude(
            identity,
            &[[0.0, 0.0], [2.0, 0.0], [2.0, 1.0], [0.0, 1.0]],
            1.0,
            0.1,
        );
        let volume = signed_volume(&beveled);
        assert!(
            volume > 1.7 && volume < 2.0,
            "beveled extrude volume {volume}"
        );

        let mut lathe = CpuMesh::new([1.0; 3], 0.0, 0.5, 0.0);
        lathe.add_lathe(identity, &[[1.0, 0.0], [1.0, 2.0]], 32);
        for vertex in &lathe.vertices {
            let p = Vec3(vertex.position);
            let radial = Vec3::new(p.0[0], 0.0, p.0[2]).normalized();
            assert!(
                radial.dot(Vec3(vertex.normal)) > 0.95,
                "lathe normal should point radially outward"
            );
        }

        let sections = vec![
            or_core::LoftSection {
                position: [0.0, 0.0, 0.0],
                radii: [0.5, 0.5],
                rotation_degrees: 0.0,
                sides: 16,
            },
            or_core::LoftSection {
                position: [0.0, 0.0, 1.0],
                radii: [0.5, 0.5],
                rotation_degrees: 0.0,
                sides: 16,
            },
        ];
        let mut loft = CpuMesh::new([1.0; 3], 0.0, 0.5, 0.0);
        loft.add_loft(identity, &sections, false);
        assert!(
            signed_volume(&loft) > 0.6,
            "loft volume {}",
            signed_volume(&loft)
        );

        let mut sweep = CpuMesh::new([1.0; 3], 0.0, 0.5, 0.0);
        sweep.add_sweep(
            identity,
            &[[0.0, 0.0, 0.0], [0.0, 2.0, 0.0]],
            0.3,
            12,
            false,
        );
        assert!(
            signed_volume(&sweep) > 0.4,
            "sweep volume {}",
            signed_volume(&sweep)
        );
    }

    #[test]
    fn normals_follow_non_uniform_and_mirrored_scales() {
        let scale_matrix = mat4_scale(4.0, 1.0, 0.25);
        let mut mesh = CpuMesh::new([1.0; 3], 0.0, 0.5, 0.0);
        mesh.add_transformed_box(scale_matrix, [0.0; 3], [1.0, 1.0, 1.0], 0.0);
        for vertex in &mesh.vertices {
            let n = Vec3(vertex.normal);
            // Axis-aligned face normals stay unit length and axis aligned.
            let max = n.0[0].abs().max(n.0[1].abs()).max(n.0[2].abs());
            assert!((max - 1.0).abs() < 1e-4, "normal {n:?} was distorted");
        }
        let mut mirrored = CpuMesh::new([1.0; 3], 0.0, 0.5, 0.0);
        mirrored.add_transformed_box(mat4_scale(-1.0, 1.0, 1.0), [0.0; 3], [1.0, 1.0, 1.0], 0.0);
        assert!(
            signed_volume(&mirrored) > 0.9,
            "mirrored box winding should still face outward: {}",
            signed_volume(&mirrored)
        );
    }
}
