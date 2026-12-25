//! Polygon BSP constructive solid geometry for `SceneGeometry::Boolean`.
//!
//! Triangles are converted to planar polygons, split against BSP planes and
//! reassembled. Vertex attributes (position, normal, UV, UV2, colour, tangent)
//! are interpolated across splits. Inputs are not mutated; a failure returns an
//! error and leaves the caller's scene untouched.

use crate::scene3d_types::*;

const EPS: f32 = 1e-5;

#[derive(Clone, Copy, Debug)]
struct Plane {
    normal: Vec3,
    w: f32,
}

impl Plane {
    fn from_points(a: Vec3, b: Vec3, c: Vec3) -> Option<Self> {
        let n = b.sub(a).cross(c.sub(a));
        if n.len() <= 1e-10 {
            return None;
        }
        let normal = n.normalized();
        Some(Self {
            normal,
            w: normal.dot(a),
        })
    }

    fn flip(&mut self) {
        self.normal = self.normal.mul(-1.0);
        self.w = -self.w;
    }

    #[allow(clippy::too_many_arguments)]
    fn split_polygon(
        &self,
        polygon: &Polygon,
        coplanar_front: &mut Vec<Polygon>,
        coplanar_back: &mut Vec<Polygon>,
        front: &mut Vec<Polygon>,
        back: &mut Vec<Polygon>,
    ) {
        const COPLANAR: u8 = 0;
        const FRONT: u8 = 1;
        const BACK: u8 = 2;
        const SPANNING: u8 = 3;
        let mut types = Vec::with_capacity(polygon.vertices.len());
        let mut polygon_type = COPLANAR;
        for vertex in &polygon.vertices {
            let distance = self.normal.dot(Vec3(vertex.position)) - self.w;
            let kind = if distance < -EPS {
                BACK
            } else if distance > EPS {
                FRONT
            } else {
                COPLANAR
            };
            polygon_type |= kind;
            types.push(kind);
        }
        match polygon_type {
            COPLANAR => {
                if self.normal.dot(polygon.plane.normal) > 0.0 {
                    coplanar_front.push(polygon.clone());
                } else {
                    coplanar_back.push(polygon.clone());
                }
            }
            FRONT => front.push(polygon.clone()),
            BACK => back.push(polygon.clone()),
            SPANNING => {
                let mut f = Vec::new();
                let mut b = Vec::new();
                let count = polygon.vertices.len();
                for index in 0..count {
                    let next = (index + 1) % count;
                    let type_i = types[index];
                    let type_j = types[next];
                    let vertex_i = polygon.vertices[index];
                    let vertex_j = polygon.vertices[next];
                    if type_i != BACK {
                        f.push(vertex_i);
                    }
                    if type_i != FRONT {
                        b.push(vertex_i);
                    }
                    if (type_i | type_j) == SPANNING {
                        let position_i = Vec3(vertex_i.position);
                        let position_j = Vec3(vertex_j.position);
                        let delta = position_j.sub(position_i);
                        let denominator = self.normal.dot(delta);
                        let t = if denominator.abs() > 1e-12 {
                            ((self.w - self.normal.dot(position_i)) / denominator).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        let split = lerp_vertex(&vertex_i, &vertex_j, t);
                        f.push(split);
                        b.push(split);
                    }
                }
                if f.len() >= 3 {
                    front.push(Polygon {
                        vertices: f,
                        plane: polygon.plane,
                    });
                }
                if b.len() >= 3 {
                    back.push(Polygon {
                        vertices: b,
                        plane: polygon.plane,
                    });
                }
            }
            _ => {}
        }
    }
}

#[derive(Clone, Debug)]
struct Polygon {
    vertices: Vec<Vertex>,
    plane: Plane,
}

impl Polygon {
    fn from_vertices(vertices: Vec<Vertex>) -> Option<Self> {
        if vertices.len() < 3 {
            return None;
        }
        let first = Vec3(vertices[0].position);
        let mut plane = None;
        for index in 1..vertices.len() - 1 {
            if let Some(found) = Plane::from_points(
                first,
                Vec3(vertices[index].position),
                Vec3(vertices[index + 1].position),
            ) {
                plane = Some(found);
                break;
            }
        }
        plane.map(|plane| Self { vertices, plane })
    }

    fn flip(&mut self) {
        self.vertices.reverse();
        self.plane.flip();
        for vertex in &mut self.vertices {
            let normal = Vec3(vertex.normal).mul(-1.0);
            vertex.normal = normal.0;
            let tangent = Vec3([vertex.tangent[0], vertex.tangent[1], vertex.tangent[2]]).mul(-1.0);
            vertex.tangent[0] = tangent.0[0];
            vertex.tangent[1] = tangent.0[1];
            vertex.tangent[2] = tangent.0[2];
        }
    }
}

fn lerp_vertex(a: &Vertex, b: &Vertex, t: f32) -> Vertex {
    let lerp = |x: f32, y: f32| x + (y - x) * t;
    let mut normal = Vec3([
        lerp(a.normal[0], b.normal[0]),
        lerp(a.normal[1], b.normal[1]),
        lerp(a.normal[2], b.normal[2]),
    ]);
    if normal.len() > 1e-8 {
        normal = normal.normalized();
    } else {
        normal = Vec3(a.normal);
    }
    let mut tangent = Vec3([
        lerp(a.tangent[0], b.tangent[0]),
        lerp(a.tangent[1], b.tangent[1]),
        lerp(a.tangent[2], b.tangent[2]),
    ]);
    if tangent.len() > 1e-8 {
        tangent = tangent.normalized();
    } else {
        tangent = Vec3([a.tangent[0], a.tangent[1], a.tangent[2]]);
    }
    Vertex {
        position: [
            lerp(a.position[0], b.position[0]),
            lerp(a.position[1], b.position[1]),
            lerp(a.position[2], b.position[2]),
        ],
        normal: normal.0,
        uv: [lerp(a.uv[0], b.uv[0]), lerp(a.uv[1], b.uv[1])],
        color: [
            lerp(a.color[0], b.color[0]),
            lerp(a.color[1], b.color[1]),
            lerp(a.color[2], b.color[2]),
            lerp(a.color[3], b.color[3]),
        ],
        uv2: [lerp(a.uv2[0], b.uv2[0]), lerp(a.uv2[1], b.uv2[1])],
        tangent: [tangent.0[0], tangent.0[1], tangent.0[2], a.tangent[3]],
    }
}

#[derive(Clone, Default)]
struct Node {
    plane: Option<Plane>,
    front: Option<Box<Node>>,
    back: Option<Box<Node>>,
    polygons: Vec<Polygon>,
}

impl Node {
    fn from_polygons(polygons: Vec<Polygon>) -> Self {
        let mut node = Self::default();
        node.build(polygons);
        node
    }

    fn invert(&mut self) {
        for polygon in &mut self.polygons {
            polygon.flip();
        }
        if let Some(plane) = &mut self.plane {
            plane.flip();
        }
        if let Some(front) = &mut self.front {
            front.invert();
        }
        if let Some(back) = &mut self.back {
            back.invert();
        }
        std::mem::swap(&mut self.front, &mut self.back);
    }

    fn clip_polygons(&self, polygons: Vec<Polygon>) -> Vec<Polygon> {
        let Some(plane) = self.plane else {
            return polygons;
        };
        let mut front = Vec::new();
        let mut back = Vec::new();
        for polygon in polygons {
            let mut coplanar_front = Vec::new();
            let mut coplanar_back = Vec::new();
            plane.split_polygon(
                &polygon,
                &mut coplanar_front,
                &mut coplanar_back,
                &mut front,
                &mut back,
            );
            front.extend(coplanar_front);
            back.extend(coplanar_back);
        }
        let mut front = match &self.front {
            Some(node) => node.clip_polygons(front),
            None => front,
        };
        let mut back = match &self.back {
            Some(node) => node.clip_polygons(back),
            None => Vec::new(),
        };
        front.append(&mut back);
        front
    }

    fn clip_to(&mut self, bsp: &Node) {
        let polygons = std::mem::take(&mut self.polygons);
        self.polygons = bsp.clip_polygons(polygons);
        if let Some(front) = &mut self.front {
            front.clip_to(bsp);
        }
        if let Some(back) = &mut self.back {
            back.clip_to(bsp);
        }
    }

    fn all_polygons(&self) -> Vec<Polygon> {
        let mut out = self.polygons.clone();
        if let Some(front) = &self.front {
            out.extend(front.all_polygons());
        }
        if let Some(back) = &self.back {
            out.extend(back.all_polygons());
        }
        out
    }

    fn build(&mut self, polygons: Vec<Polygon>) {
        if polygons.is_empty() {
            return;
        }
        let plane = match self.plane {
            Some(plane) => plane,
            None => {
                let plane = polygons[0].plane;
                self.plane = Some(plane);
                plane
            }
        };
        let mut front = Vec::new();
        let mut back = Vec::new();
        let mut coplanar = Vec::new();
        for polygon in polygons {
            let mut coplanar_front = Vec::new();
            let mut coplanar_back = Vec::new();
            plane.split_polygon(
                &polygon,
                &mut coplanar_front,
                &mut coplanar_back,
                &mut front,
                &mut back,
            );
            coplanar.extend(coplanar_front);
            coplanar.extend(coplanar_back);
        }
        self.polygons.extend(coplanar);
        if !front.is_empty() {
            self.front
                .get_or_insert_with(|| Box::new(Node::default()))
                .build(front);
        }
        if !back.is_empty() {
            self.back
                .get_or_insert_with(|| Box::new(Node::default()))
                .build(back);
        }
    }
}

fn mesh_to_polygons(mesh: &CpuMesh) -> Vec<Polygon> {
    let mut polygons = Vec::with_capacity(mesh.indices.len() / 3);
    for triangle in mesh.indices.as_chunks::<3>().0 {
        let (i0, i1, i2) = (
            triangle[0] as usize,
            triangle[1] as usize,
            triangle[2] as usize,
        );
        let (Some(v0), Some(v1), Some(v2)) = (
            mesh.vertices.get(i0),
            mesh.vertices.get(i1),
            mesh.vertices.get(i2),
        ) else {
            continue;
        };
        if let Some(polygon) = Polygon::from_vertices(vec![*v0, *v1, *v2]) {
            polygons.push(polygon);
        }
    }
    polygons
}

fn polygons_to_mesh(polygons: Vec<Polygon>, template: &CpuMesh) -> CpuMesh {
    let mut out = template.clone();
    out.vertices.clear();
    out.indices.clear();
    out.has_tangents = false;
    out.instances = None;
    out.lod_low = None;
    out.lod_distance = 0.0;
    for polygon in polygons {
        if polygon.vertices.len() < 3 {
            continue;
        }
        let base = out.vertices.len() as u32;
        let count = polygon.vertices.len() as u32;
        out.vertices.extend(polygon.vertices);
        for index in 1..count - 1 {
            out.indices.extend([base, base + index, base + index + 1]);
        }
    }
    out
}

/// Apply union, difference or intersection to two closed triangle meshes.
pub(crate) fn boolean_mesh(a: &CpuMesh, b: &CpuMesh, operation: &str) -> Result<CpuMesh, String> {
    let a_polygons = mesh_to_polygons(a);
    let b_polygons = mesh_to_polygons(b);
    if a_polygons.is_empty() || b_polygons.is_empty() {
        return Err(format!(
            "boolean '{operation}' needs two non-empty closed meshes"
        ));
    }
    let mut node_a = Node::from_polygons(a_polygons);
    let mut node_b = Node::from_polygons(b_polygons);
    match operation {
        "union" => {
            node_a.clip_to(&node_b);
            node_b.clip_to(&node_a);
            node_b.invert();
            node_b.clip_to(&node_a);
            node_b.invert();
            node_a.build(node_b.all_polygons());
        }
        "difference" => {
            node_a.invert();
            node_a.clip_to(&node_b);
            node_b.clip_to(&node_a);
            node_b.invert();
            node_b.clip_to(&node_a);
            node_b.invert();
            node_a.build(node_b.all_polygons());
            node_a.invert();
        }
        "intersection" => {
            node_a.invert();
            node_b.clip_to(&node_a);
            node_b.invert();
            node_a.clip_to(&node_b);
            node_b.clip_to(&node_a);
            node_a.build(node_b.all_polygons());
            node_a.invert();
        }
        other => return Err(format!("unknown boolean operation '{other}'")),
    }
    let polygons = node_a.all_polygons();
    if polygons.is_empty() {
        return Err(format!("boolean '{operation}' produced an empty mesh"));
    }
    Ok(polygons_to_mesh(polygons, a))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signed_volume(mesh: &CpuMesh) -> f32 {
        let mut volume = 0.0f32;
        for tri in mesh.indices.as_chunks::<3>().0 {
            let a = Vec3(mesh.vertices[tri[0] as usize].position);
            let b = Vec3(mesh.vertices[tri[1] as usize].position);
            let c = Vec3(mesh.vertices[tri[2] as usize].position);
            volume += a.dot(b.cross(c)) / 6.0;
        }
        volume
    }

    fn box_mesh(center: [f32; 3], size: f32) -> CpuMesh {
        let mut mesh = CpuMesh::new([0.8; 3], 0.0, 0.5, 0.0);
        mesh.add_transformed_box(mat4_identity(), center, [size, size, size], 0.0);
        mesh
    }

    #[test]
    fn boolean_union_difference_intersection_preserve_volume() {
        // Two unit-ish cubes (side 2) overlapping in a 1x2x2 slab (volume 4).
        let a = box_mesh([0.0, 0.0, 0.0], 2.0);
        let b = box_mesh([1.0, 0.0, 0.0], 2.0);
        let union = boolean_mesh(&a, &b, "union").unwrap();
        let difference = boolean_mesh(&a, &b, "difference").unwrap();
        let intersection = boolean_mesh(&a, &b, "intersection").unwrap();
        assert!(
            (signed_volume(&union) - 12.0).abs() < 0.2,
            "union volume {}",
            signed_volume(&union)
        );
        assert!(
            (signed_volume(&difference) - 4.0).abs() < 0.2,
            "difference volume {}",
            signed_volume(&difference)
        );
        assert!(
            (signed_volume(&intersection) - 4.0).abs() < 0.2,
            "intersection volume {}",
            signed_volume(&intersection)
        );
        assert!(!union.indices.is_empty());
        assert!(!difference.indices.is_empty());
        assert!(!intersection.indices.is_empty());
    }

    #[test]
    fn boolean_reports_failure_without_touching_inputs() {
        let a = box_mesh([0.0, 0.0, 0.0], 2.0);
        let empty = CpuMesh::new([1.0; 3], 0.0, 0.5, 0.0);
        assert!(boolean_mesh(&a, &empty, "union").is_err());
        assert!(boolean_mesh(&a, &a, "bogus").is_err());
        assert_eq!(a.vertices.len(), 24, "input mesh must stay untouched");
    }
}
