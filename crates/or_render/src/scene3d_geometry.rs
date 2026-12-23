//! Authoring-side geometry: turn a declarative `SceneGeometry` into triangles.

use or_core::SceneGeometry;

use crate::scene3d_types::*;

/// Expand a declarative geometry into `mesh` under transform `m`.
pub(crate) fn build_scene_geometry(geometry: &SceneGeometry, m: Mat4, mesh: &mut CpuMesh) {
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
                build_scene_geometry(geometry, mat4_mul(m, offset), mesh);
            }
        }
    }
}
