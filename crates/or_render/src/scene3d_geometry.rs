//! Authoring-side geometry: turn a declarative `SceneGeometry` into triangles.

use or_core::SceneGeometry;

use crate::scene3d_types::*;

/// Expand a declarative geometry into `mesh` under transform `m`.
pub(crate) fn build_scene_geometry(
    geometry: &SceneGeometry,
    m: Mat4,
    mesh: &mut CpuMesh,
) -> Result<(), String> {
    match geometry {
        SceneGeometry::Box { size, bevel } => {
            mesh.add_transformed_box(m, [0.0; 3], *size, *bevel);
        }
        SceneGeometry::Sphere {
            radius,
            rings,
            sectors,
        } => {
            mesh.add_sphere(m, Vec3::new(0.0, 0.0, 0.0), [*radius; 3], *rings, *sectors);
        }
        SceneGeometry::Cylinder {
            radius,
            height,
            segments,
        } => {
            mesh.add_cylinder_y(m, Vec3::new(0.0, 0.0, 0.0), *radius, *height, *segments);
        }
        SceneGeometry::Cone {
            radius,
            height,
            segments,
        } => {
            mesh.add_cone_centered(m, Vec3::new(0.0, 0.0, 0.0), *radius, *height, *segments);
        }
        SceneGeometry::Torus {
            major_radius,
            minor_radius,
            major_segments,
            minor_segments,
        } => {
            mesh.add_torus(
                m,
                Vec3::new(0.0, 0.0, 0.0),
                *major_radius,
                *minor_radius,
                *major_segments,
                *minor_segments,
            );
        }
        SceneGeometry::Capsule {
            radius,
            height,
            segments,
            rings,
        } => {
            mesh.add_capsule(
                m,
                Vec3::new(0.0, 0.0, 0.0),
                *radius,
                *height,
                *segments,
                *rings,
            );
        }
        SceneGeometry::Lathe { profile, segments } => {
            mesh.add_lathe(m, profile, *segments);
        }
        SceneGeometry::Extrude {
            profile,
            depth,
            bevel,
        } => {
            mesh.add_extrude(m, profile, *depth, *bevel);
        }
        SceneGeometry::Loft { sections, closed } => {
            mesh.add_loft(m, sections, *closed);
        }
        SceneGeometry::Sweep {
            path,
            radius,
            sides,
            closed,
        } => {
            mesh.add_sweep(m, path, *radius, *sides, *closed);
        }
        SceneGeometry::Mesh {
            vertices,
            normals,
            uvs,
            indices,
        } => {
            mesh.add_mesh(m, vertices, normals, uvs, indices);
        }
        SceneGeometry::Transform {
            translation,
            rotation,
            scale,
            geometry,
        } => {
            let local = mat4_from_transform(*translation, *rotation, *scale);
            build_scene_geometry(geometry, mat4_mul(m, local), mesh)?;
        }
        SceneGeometry::Boolean { operation, a, b } => {
            let mut left = CpuMesh::new([1.0; 3], 0.0, 0.5, 0.0);
            build_scene_geometry(a, mat4_identity(), &mut left)?;
            let mut right = CpuMesh::new([1.0; 3], 0.0, 0.5, 0.0);
            build_scene_geometry(b, mat4_identity(), &mut right)?;
            let result = crate::scene3d_csg::boolean_mesh(&left, &right, operation)?;
            append_mesh_transformed(mesh, &result, m);
        }
        SceneGeometry::Subdivide { levels, geometry } => {
            let mut base = CpuMesh::new([1.0; 3], 0.0, 0.5, 0.0);
            build_scene_geometry(geometry, m, &mut base)?;
            base.subdivide(*levels);
            append_mesh_transformed(mesh, &base, mat4_identity());
        }
        SceneGeometry::Repeat {
            count,
            step,
            geometry,
        } => {
            let count = (*count).min(or_core::MAX_SCENE3D_REPEAT);
            for index in 0..count {
                let offset = mat4_translate(
                    step[0] * index as f32,
                    step[1] * index as f32,
                    step[2] * index as f32,
                );
                build_scene_geometry(geometry, mat4_mul(m, offset), mesh)?;
            }
        }
    }
    Ok(())
}

fn append_mesh_transformed(target: &mut CpuMesh, source: &CpuMesh, m: Mat4) {
    let base = target.vertices.len() as u32;
    for vertex in &source.vertices {
        let mut copy = *vertex;
        copy.position = transform_point(m, Vec3(vertex.position)).0;
        copy.normal = transform_normal(m, Vec3(vertex.normal)).0;
        let tangent = transform_normal(
            m,
            Vec3([vertex.tangent[0], vertex.tangent[1], vertex.tangent[2]]),
        );
        copy.tangent[0] = tangent.0[0];
        copy.tangent[1] = tangent.0[1];
        copy.tangent[2] = tangent.0[2];
        target.vertices.push(copy);
    }
    let flip = mat4_det3(m) < 0.0;
    for triangle in source.indices.as_chunks::<3>().0 {
        if flip {
            target
                .indices
                .extend([base + triangle[0], base + triangle[2], base + triangle[1]]);
        } else {
            target
                .indices
                .extend([base + triangle[0], base + triangle[1], base + triangle[2]]);
        }
    }
    target.has_tangents = target.has_tangents || source.has_tangents;
}

/// Reduced-segment variant of a parametric geometry for distant LOD. Returns
/// `None` when the shape has no meaningful lower-detail form (boxes, meshes).
pub(crate) fn simplify_geometry(geometry: &SceneGeometry) -> Option<SceneGeometry> {
    match geometry {
        SceneGeometry::Sphere {
            radius,
            rings,
            sectors,
        } => {
            let low_rings = (*rings / 2).max(6);
            let low_sectors = (*sectors / 2).max(8);
            if low_rings < *rings || low_sectors < *sectors {
                Some(SceneGeometry::Sphere {
                    radius: *radius,
                    rings: low_rings,
                    sectors: low_sectors,
                })
            } else {
                None
            }
        }
        SceneGeometry::Cylinder {
            radius,
            height,
            segments,
        } => {
            let low = (*segments / 2).max(8);
            (low < *segments).then_some(SceneGeometry::Cylinder {
                radius: *radius,
                height: *height,
                segments: low,
            })
        }
        SceneGeometry::Cone {
            radius,
            height,
            segments,
        } => {
            let low = (*segments / 2).max(8);
            (low < *segments).then_some(SceneGeometry::Cone {
                radius: *radius,
                height: *height,
                segments: low,
            })
        }
        SceneGeometry::Torus {
            major_radius,
            minor_radius,
            major_segments,
            minor_segments,
        } => {
            let low_major = (*major_segments / 2).max(12);
            let low_minor = (*minor_segments / 2).max(6);
            if low_major < *major_segments || low_minor < *minor_segments {
                Some(SceneGeometry::Torus {
                    major_radius: *major_radius,
                    minor_radius: *minor_radius,
                    major_segments: low_major,
                    minor_segments: low_minor,
                })
            } else {
                None
            }
        }
        SceneGeometry::Capsule {
            radius,
            height,
            segments,
            rings,
        } => {
            let low_segments = (*segments / 2).max(8);
            let low_rings = (*rings / 2).max(3);
            if low_segments < *segments || low_rings < *rings {
                Some(SceneGeometry::Capsule {
                    radius: *radius,
                    height: *height,
                    segments: low_segments,
                    rings: low_rings,
                })
            } else {
                None
            }
        }
        SceneGeometry::Lathe { profile, segments } => {
            let low = (*segments / 2).max(8);
            (low < *segments).then_some(SceneGeometry::Lathe {
                profile: profile.clone(),
                segments: low,
            })
        }
        SceneGeometry::Loft { sections, closed } => {
            let mut changed = false;
            let low_sections: Vec<or_core::LoftSection> = sections
                .iter()
                .map(|section| {
                    let low = (section.sides / 2).max(6);
                    let mut copy = section.clone();
                    if low < section.sides {
                        copy.sides = low;
                        changed = true;
                    }
                    copy
                })
                .collect();
            changed.then_some(SceneGeometry::Loft {
                sections: low_sections,
                closed: *closed,
            })
        }
        SceneGeometry::Sweep {
            path,
            radius,
            sides,
            closed,
        } => {
            let low = (*sides / 2).max(6);
            (low < *sides).then_some(SceneGeometry::Sweep {
                path: path.clone(),
                radius: *radius,
                sides: low,
                closed: *closed,
            })
        }
        SceneGeometry::Repeat {
            count,
            step,
            geometry,
        } => simplify_geometry(geometry).map(|inner| SceneGeometry::Repeat {
            count: *count,
            step: *step,
            geometry: Box::new(inner),
        }),
        SceneGeometry::Boolean { operation, a, b } => {
            let left = simplify_geometry(a);
            let right = simplify_geometry(b);
            if left.is_none() && right.is_none() {
                None
            } else {
                Some(SceneGeometry::Boolean {
                    operation: operation.clone(),
                    a: Box::new(left.unwrap_or_else(|| (**a).clone())),
                    b: Box::new(right.unwrap_or_else(|| (**b).clone())),
                })
            }
        }
        SceneGeometry::Transform {
            translation,
            rotation,
            scale,
            geometry,
        } => simplify_geometry(geometry).map(|inner| SceneGeometry::Transform {
            translation: *translation,
            rotation: *rotation,
            scale: *scale,
            geometry: Box::new(inner),
        }),
        SceneGeometry::Subdivide { geometry, .. } => Some((**geometry).clone()),
        SceneGeometry::Box { .. } | SceneGeometry::Extrude { .. } | SceneGeometry::Mesh { .. } => {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use or_core::SceneGeometry;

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

    #[test]
    fn boolean_geometry_builds_from_transformed_operands() {
        let geometry = SceneGeometry::Boolean {
            operation: "difference".to_owned(),
            a: Box::new(SceneGeometry::Box {
                size: [2.0, 2.0, 2.0],
                bevel: 0.0,
            }),
            b: Box::new(SceneGeometry::Transform {
                translation: [1.0, 0.0, 0.0],
                rotation: [0.0; 3],
                scale: [1.0; 3],
                geometry: Box::new(SceneGeometry::Box {
                    size: [2.0, 2.0, 2.0],
                    bevel: 0.0,
                }),
            }),
        };
        let mut mesh = CpuMesh::new([1.0; 3], 0.0, 0.5, 0.0);
        build_scene_geometry(&geometry, mat4_identity(), &mut mesh).unwrap();
        let volume = signed_volume(&mesh);
        assert!((volume - 4.0).abs() < 0.3, "boolean volume {volume}");
    }

    #[test]
    fn failed_boolean_leaves_destination_untouched() {
        let geometry = SceneGeometry::Boolean {
            operation: "union".to_owned(),
            a: Box::new(SceneGeometry::Box {
                size: [2.0, 2.0, 2.0],
                bevel: 0.0,
            }),
            b: Box::new(SceneGeometry::Mesh {
                vertices: Vec::new(),
                normals: Vec::new(),
                uvs: Vec::new(),
                indices: Vec::new(),
            }),
        };
        let mut mesh = CpuMesh::new([1.0; 3], 0.0, 0.5, 0.0);
        assert!(build_scene_geometry(&geometry, mat4_identity(), &mut mesh).is_err());
        assert!(mesh.vertices.is_empty());
    }

    #[test]
    fn subdivide_geometry_increases_triangle_count() {
        let geometry = SceneGeometry::Subdivide {
            levels: 1,
            geometry: Box::new(SceneGeometry::Sphere {
                radius: 1.0,
                rings: 8,
                sectors: 12,
            }),
        };
        let mut mesh = CpuMesh::new([1.0; 3], 0.0, 0.5, 0.0);
        build_scene_geometry(&geometry, mat4_identity(), &mut mesh).unwrap();
        assert!(mesh.indices.len() / 3 > 200);
        assert!(signed_volume(&mesh) > 3.0);
    }
}
