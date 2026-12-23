//! A declarative 3D scene an OR project can hold and render natively.
//!
//! This is the data model for OR's first-class 3D layer: a versioned document
//! describing a camera, lighting/environment, and typed objects. Objects are
//! either built-in assemblies, referenced model files (glTF/GLB, OBJ, STL, PLY)
//! or parametric geometry described by [`SceneGeometry`], optionally arranged in
//! a parent/child hierarchy and carrying a full [`SceneMaterial`].
//!
//! It is pure data and validation; the wgpu renderer lives in
//! `or_render::scene3d`.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Exact format marker written by every authored 3D scene document.
pub const SCENE3D_FORMAT: &str = "or.scene3d/1";

/// Upper bounds keep untrusted scene files from exhausting the renderer.
///
/// These are sabotage guards, not creative limits: a model with thousands of
/// parts or a dense procedural mesh still fits comfortably.
pub const MAX_SCENE3D_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_SCENE3D_OBJECTS: usize = 4096;
pub const MAX_SCENE3D_KEYFRAMES: usize = 1024;
pub const MAX_SCENE3D_WIDTH: u32 = 7680;
pub const MAX_SCENE3D_HEIGHT: u32 = 4320;
pub const MAX_SCENE3D_DURATION_MS: u64 = 3_600_000;
/// Deepest parent/child nesting an authored scene may use.
pub const MAX_SCENE3D_DEPTH: usize = 32;
/// Direct vertex/index budget for one `mesh` geometry and the total object tree.
pub const MAX_SCENE3D_MESH_VERTICES: usize = 1_000_000;
pub const MAX_SCENE3D_MESH_INDICES: usize = 3_000_000;
/// Repeats one object may expand into.
pub const MAX_SCENE3D_REPEAT: u32 = 10_000;

/// Model extensions this build can import.
pub const SUPPORTED_MODEL_EXTENSIONS: [&str; 5] = ["glb", "gltf", "obj", "stl", "ply"];

/// A parsed, validated 3D scene document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene3dDocument {
    pub format: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub duration_ms: u64,
    pub environment: SceneEnvironment,
    pub camera: SceneCamera,
    #[serde(default)]
    pub objects: Vec<SceneObject>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneEnvironment {
    pub sky_top: [f32; 3],
    pub sky_horizon: [f32; 3],
    pub ground_color: [f32; 3],
    /// Direction from the scene towards the sun; normalized by the renderer.
    pub sun_direction: [f32; 3],
    pub sun_color: [f32; 3],
    pub sun_intensity: f32,
    pub ambient_intensity: f32,
    pub fog_color: [f32; 3],
    pub fog_density: f32,
    #[serde(default = "default_exposure")]
    pub exposure: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneCamera {
    pub fov_degrees: f32,
    pub near: f32,
    pub far: f32,
    /// `perspective` (default) or `orthographic`.
    #[serde(default)]
    pub projection: SceneProjection,
    #[serde(default = "default_ortho_height")]
    pub ortho_height: f32,
    pub keyframes: Vec<CameraKeyframe>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SceneProjection {
    #[default]
    Perspective,
    Orthographic,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CameraKeyframe {
    pub at_ms: u64,
    pub position: [f32; 3],
    pub target: [f32; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fov_degrees: Option<f32>,
    #[serde(default)]
    pub easing: SceneEasing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SceneEasing {
    #[default]
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
    EaseOutBack,
    EaseOutBounce,
}

impl SceneEasing {
    /// Evaluate the curve at `t` in `0..=1`.
    pub fn eval(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Linear => t,
            Self::EaseIn => t * t * t,
            Self::EaseOut => 1.0 - (1.0 - t).powi(3),
            Self::EaseInOut => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
            Self::EaseOutBack => {
                const C1: f32 = 1.70158;
                const C3: f32 = C1 + 1.0;
                1.0 + C3 * (t - 1.0).powi(3) + C1 * (t - 1.0).powi(2)
            }
            Self::EaseOutBounce => {
                const N1: f32 = 7.5625;
                const D1: f32 = 2.75;
                if t < 1.0 / D1 {
                    N1 * t * t
                } else if t < 2.0 / D1 {
                    let t = t - 1.5 / D1;
                    N1 * t * t + 0.75
                } else if t < 2.5 / D1 {
                    let t = t - 2.25 / D1;
                    N1 * t * t + 0.9375
                } else {
                    let t = t - 2.625 / D1;
                    N1 * t * t + 0.984375
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneTransform {
    #[serde(default)]
    pub position: [f32; 3],
    /// Euler angles in degrees, applied X then Y then Z.
    #[serde(default)]
    pub rotation: [f32; 3],
    #[serde(default = "default_scale")]
    pub scale: [f32; 3],
}

impl Default for SceneTransform {
    fn default() -> Self {
        Self {
            position: [0.0; 3],
            rotation: [0.0; 3],
            scale: [1.0; 3],
        }
    }
}

/// Fully-specified PBR material. Optional; when present it overrides the
/// object's flat `color`/`metallic`/`roughness` and adds textured and optical
/// channels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneMaterial {
    #[serde(default = "default_object_color")]
    pub base_color: [f32; 3],
    #[serde(default = "default_alpha")]
    pub alpha: f32,
    #[serde(default = "default_metallic")]
    pub metallic: f32,
    #[serde(default = "default_roughness")]
    pub roughness: f32,
    #[serde(default)]
    pub emissive: [f32; 3],
    #[serde(default = "default_emissive_strength")]
    pub emissive_strength: f32,
    #[serde(default)]
    pub alpha_mode: SceneAlphaMode,
    #[serde(default = "default_half")]
    pub alpha_cutoff: f32,
    #[serde(default)]
    pub double_sided: bool,
    /// Render without lighting: base colour goes straight to the output.
    #[serde(default)]
    pub unlit: bool,
    /// Texture paths are relative to the scene file (or project) folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_color_texture: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metallic_roughness_texture: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal_texture: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emissive_texture: Option<String>,
    #[serde(default = "default_normal_scale")]
    pub normal_scale: f32,
    #[serde(default = "default_uv_scale")]
    pub uv_scale: [f32; 2],
}

impl Default for SceneMaterial {
    fn default() -> Self {
        Self {
            base_color: default_object_color(),
            alpha: 1.0,
            metallic: 0.0,
            roughness: 0.5,
            emissive: [0.0; 3],
            emissive_strength: 1.0,
            alpha_mode: SceneAlphaMode::Opaque,
            alpha_cutoff: 0.5,
            double_sided: false,
            unlit: false,
            base_color_texture: None,
            metallic_roughness_texture: None,
            normal_texture: None,
            emissive_texture: None,
            normal_scale: 1.0,
            uv_scale: [1.0, 1.0],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SceneAlphaMode {
    #[default]
    Opaque,
    Mask,
    Blend,
}

/// One cross-section of a lofted surface.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoftSection {
    #[serde(default)]
    pub position: [f32; 3],
    #[serde(default = "default_half_pair")]
    pub radii: [f32; 2],
    #[serde(default)]
    pub rotation_degrees: f32,
    #[serde(default = "default_loft_sides")]
    pub sides: u32,
}

/// Parametric / procedural geometry an object can carry instead of a fixed
/// primitive kind. A repeat wrapper expands instanced copies.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum SceneGeometry {
    Box {
        #[serde(default = "default_unit3")]
        size: [f32; 3],
        #[serde(default)]
        bevel: f32,
    },
    Sphere {
        #[serde(default = "default_half")]
        radius: f32,
        #[serde(default = "default_sphere_rings")]
        rings: u32,
        #[serde(default = "default_sphere_sectors")]
        sectors: u32,
    },
    Cylinder {
        #[serde(default = "default_half")]
        radius: f32,
        #[serde(default = "default_one")]
        height: f32,
        #[serde(default = "default_radial_segments")]
        segments: u32,
    },
    Cone {
        #[serde(default = "default_half")]
        radius: f32,
        #[serde(default = "default_one")]
        height: f32,
        #[serde(default = "default_radial_segments")]
        segments: u32,
    },
    Torus {
        #[serde(default = "default_one")]
        major_radius: f32,
        #[serde(default = "default_quarter")]
        minor_radius: f32,
        #[serde(default = "default_sphere_sectors")]
        major_segments: u32,
        #[serde(default = "default_radial_segments")]
        minor_segments: u32,
    },
    Capsule {
        #[serde(default = "default_half")]
        radius: f32,
        #[serde(default = "default_one")]
        height: f32,
        #[serde(default = "default_radial_segments")]
        segments: u32,
        #[serde(default = "default_cap_rings")]
        rings: u32,
    },
    /// Revolve a 2D `[radius, height]` profile around the Y axis.
    Lathe {
        profile: Vec<[f32; 2]>,
        #[serde(default = "default_radial_segments")]
        segments: u32,
    },
    /// Extrude a 2D `[x, y]` polygon along Z, optionally bevelled.
    Extrude {
        profile: Vec<[f32; 2]>,
        #[serde(default = "default_one")]
        depth: f32,
        #[serde(default)]
        bevel: f32,
    },
    /// Skin a surface through a list of elliptical cross-sections.
    Loft {
        sections: Vec<LoftSection>,
        #[serde(default)]
        closed: bool,
    },
    /// Sweep a circular cross-section along a 3D polyline path.
    Sweep {
        path: Vec<[f32; 3]>,
        #[serde(default = "default_quarter")]
        radius: f32,
        #[serde(default = "default_sweep_sides")]
        sides: u32,
        #[serde(default)]
        closed: bool,
    },
    /// Direct indexed triangle mesh.
    Mesh {
        vertices: Vec<[f32; 3]>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        normals: Vec<[f32; 3]>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        uvs: Vec<[f32; 2]>,
        indices: Vec<u32>,
    },
    /// Repeat an inner geometry `count` times separated by `step`.
    Repeat {
        count: u32,
        #[serde(default)]
        step: [f32; 3],
        geometry: Box<SceneGeometry>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneRepeat {
    pub count: u32,
    #[serde(default)]
    pub step: [f32; 3],
    #[serde(default)]
    pub rotate: [f32; 3],
}

/// Provenance recorded for an imported object or model: where it came from,
/// who made it and what licence/attribution travels with it. Pure metadata; it
/// is never executed or interpreted as code.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneAssetSource {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_library_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneObject {
    pub id: String,
    pub kind: SceneObjectKind,
    /// Relative path of a model file (`.glb`/`.gltf`/`.obj`/`.stl`/`.ply`).
    /// Absolute paths and `..` are refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default)]
    pub transform: SceneTransform,
    #[serde(default = "default_object_color")]
    pub color: [f32; 3],
    #[serde(default = "default_metallic")]
    pub metallic: f32,
    #[serde(default = "default_roughness")]
    pub roughness: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion: Option<SceneMotion>,
    /// Kind-specific numeric dimensions (road width/length, tree count, etc.).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, f32>,
    /// Parametric geometry that overrides the built-in shape for this object.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry: Option<SceneGeometry>,
    /// Full PBR material overriding the flat colour/scalar fields.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<SceneMaterial>,
    /// Child parts, transformed relative to this object.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<SceneObject>,
    #[serde(default = "default_visible", skip_serializing_if = "is_true")]
    pub visible: bool,
    /// Expand this object into a linear array of instances.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<SceneRepeat>,
    /// Source, author, licence and attribution for an imported asset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<SceneAssetSource>,
}

impl SceneObject {
    /// Material values with the flat object fields as the fallback.
    pub fn material_or_default(&self) -> SceneMaterial {
        match &self.material {
            Some(material) => material.clone(),
            None => SceneMaterial {
                base_color: self.color,
                metallic: self.metallic,
                roughness: self.roughness,
                ..SceneMaterial::default()
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SceneObjectKind {
    Car,
    Road,
    Scenery,
    Tree,
    Mountain,
    Building,
    Model,
    Box,
    Sphere,
    Cylinder,
    Cone,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneMotion {
    /// `drive`, `spin`, `pulse`, `wave`, or `static`.
    pub kind: String,
    #[serde(default)]
    pub speed: f32,
    #[serde(default)]
    pub distance: f32,
    #[serde(default)]
    pub axis: [f32; 3],
    #[serde(default)]
    pub loop_motion: bool,
}

fn default_scale() -> [f32; 3] {
    [1.0; 3]
}
fn default_unit3() -> [f32; 3] {
    [1.0; 3]
}
fn default_half_pair() -> [f32; 2] {
    [0.5, 0.5]
}
fn default_object_color() -> [f32; 3] {
    [0.8, 0.8, 0.8]
}
fn default_metallic() -> f32 {
    0.0
}
fn default_roughness() -> f32 {
    0.5
}
fn default_exposure() -> f32 {
    1.0
}
fn default_alpha() -> f32 {
    1.0
}
fn default_half() -> f32 {
    0.5
}
fn default_quarter() -> f32 {
    0.25
}
fn default_one() -> f32 {
    1.0
}
fn default_emissive_strength() -> f32 {
    1.0
}
fn default_normal_scale() -> f32 {
    1.0
}
fn default_uv_scale() -> [f32; 2] {
    [1.0, 1.0]
}
fn default_sphere_rings() -> u32 {
    24
}
fn default_sphere_sectors() -> u32 {
    32
}
fn default_radial_segments() -> u32 {
    32
}
fn default_cap_rings() -> u32 {
    8
}
fn default_loft_sides() -> u32 {
    16
}
fn default_sweep_sides() -> u32 {
    12
}
fn default_ortho_height() -> f32 {
    6.0
}
fn default_visible() -> bool {
    true
}
fn is_true(value: &bool) -> bool {
    *value
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scene3dError {
    TooLarge,
    InvalidJson,
    UnsupportedFormat,
    InvalidField,
    InvalidModelPath,
    ModelUnreadable,
    /// The file extension is not one this build imports. The message names the
    /// supported formats so a caller can act rather than guess.
    UnsupportedModelFormat,
    /// Copying a referenced model into the project folder was refused by the OS
    /// (permission/folder not writable). Distinct from `ModelUnreadable` so the
    /// caller can tell an unwritable project folder from a missing model file.
    ModelCopyDenied,
    /// A model refers to an external dependency that does not exist.
    MissingDependency,
}

impl std::fmt::Display for Scene3dError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge => f.write_str("the 3D scene document exceeds the size limit"),
            Self::InvalidJson => f.write_str("the 3D scene document is not valid JSON"),
            Self::UnsupportedFormat => f.write_str("the 3D scene format is not or.scene3d/1"),
            Self::InvalidField => {
                f.write_str("the 3D scene has an invalid or out-of-range field")
            }
            Self::InvalidModelPath => {
                f.write_str("a referenced 3D model path must be relative and stay beside the scene")
            }
            Self::ModelUnreadable => f.write_str("a referenced 3D model could not be read or copied"),
            Self::UnsupportedModelFormat => f.write_str(
                "the 3D model extension is not supported; this build imports glb, gltf, obj, stl and ply",
            ),
            Self::ModelCopyDenied => {
                f.write_str(
                    "the project folder refused the model copy (permission denied); \
                     the folder must be writable by the OR process",
                )
            }
            Self::MissingDependency => {
                f.write_str("a 3D model references an external file that is missing")
            }
        }
    }
}

impl std::error::Error for Scene3dError {}

impl Scene3dDocument {
    pub fn parse(text: &str) -> Result<Self, Scene3dError> {
        if text.len() > MAX_SCENE3D_BYTES {
            return Err(Scene3dError::TooLarge);
        }
        let document: Self = serde_json::from_str(text).map_err(|_| Scene3dError::InvalidJson)?;
        document.validate()?;
        Ok(document)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_owned())
    }

    pub fn validate(&self) -> Result<(), Scene3dError> {
        if self.format != SCENE3D_FORMAT {
            return Err(Scene3dError::UnsupportedFormat);
        }
        if self.name.trim().is_empty()
            || self.width == 0
            || self.height == 0
            || self.width > MAX_SCENE3D_WIDTH
            || self.height > MAX_SCENE3D_HEIGHT
            || self.fps == 0
            || self.fps > 120
            || self.duration_ms == 0
            || self.duration_ms > MAX_SCENE3D_DURATION_MS
            || self.camera.keyframes.is_empty()
            || self.camera.keyframes.len() > MAX_SCENE3D_KEYFRAMES
        {
            return Err(Scene3dError::InvalidField);
        }
        if !(5.0..=150.0).contains(&self.camera.fov_degrees)
            || !(0.01..=10.0).contains(&self.camera.near)
            || !(10.0..=50_000.0).contains(&self.camera.far)
            || !self.camera.ortho_height.is_finite()
            || !(0.01..=100_000.0).contains(&self.camera.ortho_height)
        {
            return Err(Scene3dError::InvalidField);
        }
        let env = &self.environment;
        let finite_color = |c: [f32; 3]| c.iter().all(|v| v.is_finite() && (0.0..=4.0).contains(v));
        if !finite_color(env.sky_top)
            || !finite_color(env.sky_horizon)
            || !finite_color(env.ground_color)
            || !finite_vec3(env.sun_direction)
            || !finite_color(env.sun_color)
            || !finite_color(env.fog_color)
            || !(0.0..=20.0).contains(&env.sun_intensity)
            || !(0.0..=4.0).contains(&env.ambient_intensity)
            || !(0.0..=1.0).contains(&env.fog_density)
            || !(0.05..=8.0).contains(&env.exposure)
            || vec_len(env.sun_direction) < 1e-4
        {
            return Err(Scene3dError::InvalidField);
        }
        let mut previous = 0u64;
        for (index, key) in self.camera.keyframes.iter().enumerate() {
            if index > 0 && key.at_ms < previous {
                return Err(Scene3dError::InvalidField);
            }
            previous = key.at_ms;
            if key.at_ms > self.duration_ms + 60_000
                || !finite_vec3(key.position)
                || !finite_vec3(key.target)
                || key
                    .fov_degrees
                    .is_some_and(|fov| !(5.0..=150.0).contains(&fov))
            {
                return Err(Scene3dError::InvalidField);
            }
        }
        let mut ids = HashSet::new();
        let mut count = 0usize;
        validate_objects(&self.objects, 0, &mut ids, &mut count)?;
        Ok(())
    }

    /// Find an object by id anywhere in the hierarchy.
    pub fn find_object(&self, id: &str) -> Option<&SceneObject> {
        fn walk<'a>(objects: &'a [SceneObject], id: &str) -> Option<&'a SceneObject> {
            for object in objects {
                if object.id == id {
                    return Some(object);
                }
                if let Some(found) = walk(&object.children, id) {
                    return Some(found);
                }
            }
            None
        }
        walk(&self.objects, id)
    }

    /// Find an object by id anywhere in the hierarchy for editing.
    pub fn find_object_mut(&mut self, id: &str) -> Option<&mut SceneObject> {
        fn walk<'a>(objects: &'a mut [SceneObject], id: &str) -> Option<&'a mut SceneObject> {
            for object in objects {
                if object.id == id {
                    return Some(object);
                }
                if let Some(found) = walk(&mut object.children, id) {
                    return Some(found);
                }
            }
            None
        }
        walk(&mut self.objects, id)
    }

    /// Remove an object by id from the top level or any child list.
    pub fn remove_object(&mut self, id: &str) -> bool {
        fn walk(objects: &mut Vec<SceneObject>, id: &str) -> bool {
            if let Some(index) = objects.iter().position(|object| object.id == id) {
                objects.remove(index);
                return true;
            }
            for object in objects.iter_mut() {
                if walk(&mut object.children, id) {
                    return true;
                }
            }
            false
        }
        walk(&mut self.objects, id)
    }

    /// Every object in depth-first order with its depth.
    pub fn walk(&self) -> Vec<(&SceneObject, usize)> {
        fn walk<'a>(
            objects: &'a [SceneObject],
            depth: usize,
            out: &mut Vec<(&'a SceneObject, usize)>,
        ) {
            for object in objects {
                out.push((object, depth));
                walk(&object.children, depth + 1, out);
            }
        }
        let mut out = Vec::new();
        walk(&self.objects, 0, &mut out);
        out
    }

    /// The camera state at `time_ms`, interpolating between keyframes.
    pub fn camera_at(&self, time_ms: f64) -> CameraPose {
        let keys = &self.camera.keyframes;
        let first = &keys[0];
        let pose_of = |key: &CameraKeyframe, fov: f32| CameraPose {
            position: key.position,
            target: key.target,
            fov_degrees: fov,
        };
        if time_ms <= first.at_ms as f64 {
            return pose_of(first, first.fov_degrees.unwrap_or(self.camera.fov_degrees));
        }
        for pair in keys.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            if time_ms < b.at_ms as f64 {
                let span = (b.at_ms - a.at_ms).max(1) as f32;
                let raw = ((time_ms - a.at_ms as f64) / f64::from(span)).clamp(0.0, 1.0);
                let t = b.easing.eval(raw as f32);
                let lerp3 = |a: [f32; 3], b: [f32; 3]| {
                    [
                        a[0] + (b[0] - a[0]) * t,
                        a[1] + (b[1] - a[1]) * t,
                        a[2] + (b[2] - a[2]) * t,
                    ]
                };
                let fa = a.fov_degrees.unwrap_or(self.camera.fov_degrees);
                let fb = b.fov_degrees.unwrap_or(self.camera.fov_degrees);
                return CameraPose {
                    position: lerp3(a.position, b.position),
                    target: lerp3(a.target, b.target),
                    fov_degrees: fa + (fb - fa) * t,
                };
            }
        }
        let last = &keys[keys.len() - 1];
        pose_of(last, last.fov_degrees.unwrap_or(self.camera.fov_degrees))
    }
}

fn validate_objects(
    objects: &[SceneObject],
    depth: usize,
    ids: &mut HashSet<String>,
    count: &mut usize,
) -> Result<(), Scene3dError> {
    if depth > MAX_SCENE3D_DEPTH {
        return Err(Scene3dError::InvalidField);
    }
    for object in objects {
        *count += 1;
        if *count > MAX_SCENE3D_OBJECTS {
            return Err(Scene3dError::InvalidField);
        }
        if object.id.trim().is_empty()
            || object.id.len() > 128
            || !ids.insert(object.id.clone())
            || !finite_vec3(object.transform.position)
            || !finite_vec3(object.transform.rotation)
            || !finite_vec3(object.transform.scale)
            || object
                .transform
                .scale
                .iter()
                .any(|v| !v.is_finite() || *v == 0.0 || v.abs() > 1000.0)
            || !finite_color(object.color)
            || !(0.0..=1.0).contains(&object.metallic)
            || !(0.0..=1.0).contains(&object.roughness)
            || object
                .params
                .values()
                .any(|value| !value.is_finite() || value.abs() > 100_000.0)
        {
            return Err(Scene3dError::InvalidField);
        }
        if let Some(model) = object.model.as_deref() {
            validate_model_path(model)?;
        }
        if object.kind == SceneObjectKind::Model && object.model.is_none() {
            return Err(Scene3dError::InvalidField);
        }
        if let Some(motion) = &object.motion {
            let known = matches!(
                motion.kind.as_str(),
                "drive" | "spin" | "pulse" | "wave" | "static"
            );
            if !known
                || !motion.speed.is_finite()
                || !motion.distance.is_finite()
                || !finite_vec3(motion.axis)
            {
                return Err(Scene3dError::InvalidField);
            }
        }
        if let Some(material) = &object.material {
            validate_material(material)?;
        }
        if let Some(geometry) = &object.geometry {
            validate_geometry(geometry, 0)?;
        }
        if let Some(repeat) = &object.repeat {
            if repeat.count == 0
                || repeat.count > MAX_SCENE3D_REPEAT
                || !finite_vec3(repeat.step)
                || !finite_vec3(repeat.rotate)
            {
                return Err(Scene3dError::InvalidField);
            }
        }
        if let Some(source) = &object.source {
            let fields = [
                source.url.as_deref(),
                source.author.as_deref(),
                source.license.as_deref(),
                source.attribution.as_deref(),
                source.asset_library_id.as_deref(),
            ];
            if fields
                .into_iter()
                .flatten()
                .any(|value| value.len() > 2048 || value.chars().any(char::is_control))
            {
                return Err(Scene3dError::InvalidField);
            }
        }
        validate_objects(&object.children, depth + 1, ids, count)?;
    }
    Ok(())
}

fn validate_material(material: &SceneMaterial) -> Result<(), Scene3dError> {
    if !finite_color(material.base_color)
        || !(0.0..=1.0).contains(&material.alpha)
        || !(0.0..=1.0).contains(&material.metallic)
        || !(0.0..=1.0).contains(&material.roughness)
        || !finite_color(material.emissive)
        || !(0.0..=100.0).contains(&material.emissive_strength)
        || !(0.0..=1.0).contains(&material.alpha_cutoff)
        || !(0.0..=10.0).contains(&material.normal_scale)
        || material
            .uv_scale
            .iter()
            .any(|v| !v.is_finite() || v.abs() > 1000.0)
    {
        return Err(Scene3dError::InvalidField);
    }
    for texture in [
        material.base_color_texture.as_deref(),
        material.metallic_roughness_texture.as_deref(),
        material.normal_texture.as_deref(),
        material.emissive_texture.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        validate_texture_path(texture)?;
    }
    Ok(())
}

fn validate_geometry(geometry: &SceneGeometry, depth: usize) -> Result<(), Scene3dError> {
    if depth > 8 {
        return Err(Scene3dError::InvalidField);
    }
    let positive = |v: f32| v.is_finite() && v > 0.0 && v <= 100_000.0;
    match geometry {
        SceneGeometry::Box { size, bevel } => {
            if !finite_vec3(*size)
                || size.iter().any(|v| *v <= 0.0 || *v > 100_000.0)
                || !bevel.is_finite()
                || *bevel < 0.0
                || *bevel > size.iter().copied().fold(f32::MAX, f32::min) * 0.5
            {
                return Err(Scene3dError::InvalidField);
            }
        }
        SceneGeometry::Sphere {
            radius,
            rings,
            sectors,
        } => {
            if !positive(*radius) || !(2..=256).contains(rings) || !(3..=512).contains(sectors) {
                return Err(Scene3dError::InvalidField);
            }
        }
        SceneGeometry::Cylinder {
            radius,
            height,
            segments,
        }
        | SceneGeometry::Cone {
            radius,
            height,
            segments,
        } => {
            if !positive(*radius) || !positive(*height) || !(3..=512).contains(segments) {
                return Err(Scene3dError::InvalidField);
            }
        }
        SceneGeometry::Torus {
            major_radius,
            minor_radius,
            major_segments,
            minor_segments,
        } => {
            if !positive(*major_radius)
                || !positive(*minor_radius)
                || *minor_radius > *major_radius
                || !(3..=512).contains(major_segments)
                || !(3..=256).contains(minor_segments)
            {
                return Err(Scene3dError::InvalidField);
            }
        }
        SceneGeometry::Capsule {
            radius,
            height,
            segments,
            rings,
        } => {
            if !positive(*radius)
                || !height.is_finite()
                || *height < 0.0
                || *height > 100_000.0
                || !(3..=512).contains(segments)
                || !(2..=64).contains(rings)
            {
                return Err(Scene3dError::InvalidField);
            }
        }
        SceneGeometry::Lathe { profile, segments } => {
            if !(2..=512).contains(&profile.len())
                || !(3..=512).contains(segments)
                || profile
                    .iter()
                    .any(|p| p.iter().any(|v| !v.is_finite() || v.abs() > 100_000.0))
            {
                return Err(Scene3dError::InvalidField);
            }
        }
        SceneGeometry::Extrude {
            profile,
            depth,
            bevel,
        } => {
            if !(3..=4096).contains(&profile.len())
                || !positive(*depth)
                || !bevel.is_finite()
                || *bevel < 0.0
                || *bevel > *depth * 0.5
                || profile
                    .iter()
                    .any(|p| p.iter().any(|v| !v.is_finite() || v.abs() > 100_000.0))
            {
                return Err(Scene3dError::InvalidField);
            }
        }
        SceneGeometry::Loft { sections, .. } => {
            if !(2..=512).contains(&sections.len()) {
                return Err(Scene3dError::InvalidField);
            }
            for section in sections {
                if !finite_vec3(section.position)
                    || !section.radii.iter().all(|v| positive(*v))
                    || !section.rotation_degrees.is_finite()
                    || !(3..=256).contains(&section.sides)
                {
                    return Err(Scene3dError::InvalidField);
                }
            }
        }
        SceneGeometry::Sweep {
            path,
            radius,
            sides,
            ..
        } => {
            if !(2..=4096).contains(&path.len())
                || !positive(*radius)
                || !(3..=128).contains(sides)
                || path.iter().any(|p| !finite_vec3(*p))
            {
                return Err(Scene3dError::InvalidField);
            }
        }
        SceneGeometry::Mesh {
            vertices,
            normals,
            uvs,
            indices,
        } => {
            if vertices.is_empty()
                || vertices.len() > MAX_SCENE3D_MESH_VERTICES
                || indices.is_empty()
                || indices.len() % 3 != 0
                || indices.len() > MAX_SCENE3D_MESH_INDICES
                || vertices.iter().any(|v| !finite_vec3(*v))
                || (!normals.is_empty()
                    && (normals.len() != vertices.len()
                        || normals.iter().any(|n| !finite_vec3(*n))))
                || (!uvs.is_empty()
                    && (uvs.len() != vertices.len()
                        || uvs
                            .iter()
                            .any(|uv| uv.iter().any(|v| !v.is_finite() || v.abs() > 100_000.0))))
                || indices.iter().any(|i| *i as usize >= vertices.len())
            {
                return Err(Scene3dError::InvalidField);
            }
        }
        SceneGeometry::Repeat {
            count,
            step,
            geometry,
        } => {
            if *count == 0
                || *count > MAX_SCENE3D_REPEAT
                || !finite_vec3(*step)
                || step.iter().any(|v| v.abs() > 100_000.0)
            {
                return Err(Scene3dError::InvalidField);
            }
            validate_geometry(geometry, depth + 1)?;
        }
    }
    Ok(())
}

/// Copy referenced model files beside the project and rewrite their paths to the
/// project-relative file names, so a saved scene remains portable and reopenable.
///
/// Models that reference external dependencies (a `.gltf` with `.bin`/textures,
/// an `.obj` with `.mtl` and maps) have those dependencies copied into the
/// project folder too, with their URIs rewritten to the portable relative paths.
pub fn prepare_scene_for_project(
    scene_json: &str,
    scene_dir: &Path,
    project_dir: &Path,
) -> Result<String, Scene3dError> {
    let mut document = Scene3dDocument::parse(scene_json)?;
    std::fs::create_dir_all(project_dir).map_err(map_project_write_error)?;
    prepare_objects_for_project(&mut document.objects, scene_dir, project_dir)?;
    document.validate()?;
    Ok(document.to_json())
}

fn prepare_objects_for_project(
    objects: &mut [SceneObject],
    scene_dir: &Path,
    project_dir: &Path,
) -> Result<(), Scene3dError> {
    for object in objects {
        if let Some(model) = object.model.clone() {
            let copied = copy_model_with_dependencies(&model, scene_dir, project_dir)?;
            object.model = Some(copied);
        }
        if let Some(material) = &mut object.material {
            copy_material_textures(material, scene_dir, project_dir)?;
        }
        prepare_objects_for_project(&mut object.children, scene_dir, project_dir)?;
    }
    Ok(())
}

fn copy_material_textures(
    material: &mut SceneMaterial,
    scene_dir: &Path,
    project_dir: &Path,
) -> Result<(), Scene3dError> {
    for slot in [
        &mut material.base_color_texture,
        &mut material.metallic_roughness_texture,
        &mut material.normal_texture,
        &mut material.emissive_texture,
    ] {
        let Some(path) = slot.clone() else {
            continue;
        };
        let dest = sanitize_dependency_uri(&path).ok_or(Scene3dError::InvalidModelPath)?;
        let source = scene_dir.join(&path);
        if !source.is_file() {
            return Err(Scene3dError::MissingDependency);
        }
        if source != project_dir.join(&dest) {
            let bytes = std::fs::read(&source).map_err(|_| Scene3dError::MissingDependency)?;
            let target = project_dir.join(&dest);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(map_project_write_error)?;
            }
            std::fs::write(&target, bytes).map_err(map_project_write_error)?;
        }
        *slot = Some(dest);
    }
    Ok(())
}

/// Copy a model from anywhere on disk into `scene_dir` together with its
/// external dependencies, returning the relative model name to store on the
/// scene object. Used by `or 3d import`.
pub fn import_model_into_scene(
    model_path: &Path,
    scene_dir: &Path,
) -> Result<String, Scene3dError> {
    let Some(name) = model_path.file_name().and_then(|name| name.to_str()) else {
        return Err(Scene3dError::InvalidModelPath);
    };
    validate_model_path(name)?;
    std::fs::create_dir_all(scene_dir).map_err(map_project_write_error)?;
    copy_model_file(model_path, scene_dir)
}

/// Copy one model and every dependency it names, returning the portable model
/// file name to store on the scene object.
fn copy_model_with_dependencies(
    model: &str,
    scene_dir: &Path,
    project_dir: &Path,
) -> Result<String, Scene3dError> {
    copy_model_file(&scene_dir.join(model), project_dir)
}

fn copy_model_file(model_path: &Path, project_dir: &Path) -> Result<String, Scene3dError> {
    let Some(file_name) = model_path.file_name() else {
        return Err(Scene3dError::InvalidModelPath);
    };
    let file_name = file_name.to_string_lossy().replace('\\', "/");
    let extension = model_path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let bytes = std::fs::read(model_path).map_err(|_| Scene3dError::ModelUnreadable)?;
    match extension.as_str() {
        "gltf" => {
            let mut value: serde_json::Value =
                serde_json::from_slice(&bytes).map_err(|_| Scene3dError::ModelUnreadable)?;
            let source_dir = model_path.parent().unwrap_or_else(|| Path::new("."));
            let references = gltf_external_uris(&value);
            let mut rewrites = Vec::new();
            for uri in references {
                let dest = sanitize_dependency_uri(&uri).ok_or(Scene3dError::InvalidModelPath)?;
                let source = source_dir.join(&uri);
                let target = project_dir.join(&dest);
                if !source.is_file() {
                    return Err(Scene3dError::MissingDependency);
                }
                if source != target {
                    let data =
                        std::fs::read(&source).map_err(|_| Scene3dError::MissingDependency)?;
                    if let Some(parent) = target.parent() {
                        std::fs::create_dir_all(parent).map_err(map_project_write_error)?;
                    }
                    std::fs::write(&target, data).map_err(map_project_write_error)?;
                }
                rewrites.push((uri, dest));
            }
            rewrite_gltf_uris(&mut value, &rewrites);
            let text =
                serde_json::to_vec_pretty(&value).map_err(|_| Scene3dError::ModelUnreadable)?;
            let target = project_dir.join(&file_name);
            if model_path != target || !rewrites.is_empty() {
                std::fs::write(&target, text).map_err(map_project_write_error)?;
            }
        }
        "obj" => {
            let source_dir = model_path.parent().unwrap_or_else(|| Path::new("."));
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let mut rewritten = String::with_capacity(text.len());
            for line in text.lines() {
                let trimmed = line.trim_start();
                if let Some(rest) = trimmed.strip_prefix("mtllib ") {
                    let mtl = rest.trim();
                    if let Some(dest) = copy_obj_material(mtl, source_dir, project_dir)? {
                        rewritten.push_str(&format!("mtllib {dest}\n"));
                        continue;
                    }
                }
                rewritten.push_str(line);
                rewritten.push('\n');
            }
            let target = project_dir.join(&file_name);
            if model_path != target || rewritten != text {
                std::fs::write(&target, rewritten).map_err(map_project_write_error)?;
            }
        }
        _ => {
            let target = project_dir.join(&file_name);
            if model_path != target {
                std::fs::write(&target, bytes).map_err(map_project_write_error)?;
            }
        }
    }
    Ok(file_name)
}

fn copy_obj_material(
    mtl_name: &str,
    source_dir: &Path,
    project_dir: &Path,
) -> Result<Option<String>, Scene3dError> {
    if mtl_name.is_empty() || mtl_name.contains("://") || mtl_name.starts_with('/') {
        return Err(Scene3dError::InvalidModelPath);
    }
    let dest = sanitize_dependency_uri(mtl_name).ok_or(Scene3dError::InvalidModelPath)?;
    let source = source_dir.join(mtl_name);
    let data = match std::fs::read(&source) {
        Ok(data) => data,
        Err(_) if mtl_name.starts_with("http") => return Ok(None),
        Err(_) => return Err(Scene3dError::MissingDependency),
    };
    let text = String::from_utf8_lossy(&data).into_owned();
    let mtl_dir = source.parent().unwrap_or(source_dir);
    let mut rewritten = String::with_capacity(text.len());
    for line in text.lines() {
        let trimmed = line.trim_start();
        if let Some((keyword, path)) = split_mtl_map_line(trimmed) {
            let map_dest = sanitize_dependency_uri(path).ok_or(Scene3dError::InvalidModelPath)?;
            let map_source = mtl_dir.join(path);
            let target = project_dir.join(&map_dest);
            if map_source != target {
                let data =
                    std::fs::read(&map_source).map_err(|_| Scene3dError::MissingDependency)?;
                if let Some(parent) = target.parent() {
                    std::fs::create_dir_all(parent).map_err(map_project_write_error)?;
                }
                std::fs::write(&target, data).map_err(map_project_write_error)?;
            }
            rewritten.push_str(&format!("{keyword} {map_dest}\n"));
            continue;
        }
        rewritten.push_str(line);
        rewritten.push('\n');
    }
    let target = project_dir.join(&dest);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(map_project_write_error)?;
    }
    std::fs::write(&target, rewritten).map_err(map_project_write_error)?;
    Ok(Some(dest))
}

fn split_mtl_map_line(line: &str) -> Option<(&str, &str)> {
    const KEYWORDS: [&str; 10] = [
        "map_Kd", "map_Ka", "map_Ks", "map_Ns", "map_d", "map_Bump", "map_Pr", "map_Pm", "bump",
        "norm",
    ];
    for keyword in KEYWORDS {
        if let Some(rest) = line.strip_prefix(keyword)
            && rest.starts_with(char::is_whitespace)
        {
            let value = rest.trim();
            // Options such as `-s 1 1 1` precede the file name; the last token
            // is the referenced file in every exporter this handles.
            let file = value.split_whitespace().last().unwrap_or("");
            if !file.is_empty() {
                return Some((keyword, file));
            }
        }
    }
    None
}

fn gltf_external_uris(value: &serde_json::Value) -> Vec<String> {
    let mut out = Vec::new();
    for key in ["buffers", "images"] {
        if let Some(entries) = value.get(key).and_then(|v| v.as_array()) {
            for entry in entries {
                if let Some(uri) = entry.get("uri").and_then(|v| v.as_str())
                    && !uri.starts_with("data:")
                    && !out.iter().any(|existing| existing == uri)
                {
                    out.push(uri.to_owned());
                }
            }
        }
    }
    out
}

fn rewrite_gltf_uris(value: &mut serde_json::Value, rewrites: &[(String, String)]) {
    for key in ["buffers", "images"] {
        if let Some(entries) = value.get_mut(key).and_then(|v| v.as_array_mut()) {
            for entry in entries {
                let Some(uri) = entry.get("uri").and_then(|v| v.as_str()) else {
                    continue;
                };
                if let Some((_, dest)) = rewrites.iter().find(|(source, _)| source == uri) {
                    entry["uri"] = serde_json::Value::String(dest.clone());
                }
            }
        }
    }
}

/// Turn a dependency URI into a safe project-relative path: separators are
/// normalised, `..` is resolved by dropping the parent step (never escaping the
/// project folder), and absolute/remote URIs are refused.
pub fn sanitize_dependency_uri(uri: &str) -> Option<String> {
    if uri.is_empty()
        || uri.len() > 512
        || uri.contains("://")
        || uri.starts_with('/')
        || uri.starts_with('\\')
        || uri.starts_with("data:")
    {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in uri.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            parts.pop();
            continue;
        }
        parts.push(part);
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

/// A missing (or unreadable) external reference found on a scene model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SceneDependencyIssue {
    pub object_id: String,
    pub model: String,
    pub dependency: String,
    pub reason: String,
}

/// Check every model and every external file it references as seen from
/// `scene_dir`. Used by `or 3d validate` and `or 3d inspect` so a partial import
/// is reported rather than passing silently.
pub fn check_scene_dependencies(
    document: &Scene3dDocument,
    scene_dir: &Path,
) -> Vec<SceneDependencyIssue> {
    let mut issues = Vec::new();
    for (object, _) in document.walk() {
        let Some(model) = object.model.as_deref() else {
            continue;
        };
        let full = scene_dir.join(model);
        if !full.is_file() {
            issues.push(SceneDependencyIssue {
                object_id: object.id.clone(),
                model: model.to_owned(),
                dependency: model.to_owned(),
                reason: "model file is missing".to_owned(),
            });
            continue;
        }
        let extension = model_extension(model).unwrap_or_default();
        let base = full.parent().unwrap_or(scene_dir);
        let references = match extension.as_str() {
            "gltf" => std::fs::read(&full)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
                .map(|value| gltf_external_uris(&value))
                .unwrap_or_default(),
            "obj" => obj_external_uris(&full),
            _ => Vec::new(),
        };
        for reference in references {
            let path = base.join(&reference);
            if !path.is_file() {
                issues.push(SceneDependencyIssue {
                    object_id: object.id.clone(),
                    model: model.to_owned(),
                    dependency: reference,
                    reason: "referenced file is missing".to_owned(),
                });
            }
        }
        for texture in material_textures(object) {
            if !scene_dir.join(texture).is_file() {
                issues.push(SceneDependencyIssue {
                    object_id: object.id.clone(),
                    model: model.to_owned(),
                    dependency: texture.to_owned(),
                    reason: "material texture is missing".to_owned(),
                });
            }
        }
    }
    issues
}

fn material_textures(object: &SceneObject) -> Vec<&str> {
    let Some(material) = &object.material else {
        return Vec::new();
    };
    [
        material.base_color_texture.as_deref(),
        material.metallic_roughness_texture.as_deref(),
        material.normal_texture.as_deref(),
        material.emissive_texture.as_deref(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn obj_external_uris(obj_path: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(text) = std::fs::read_to_string(obj_path) else {
        return out;
    };
    let obj_dir = obj_path.parent().unwrap_or_else(|| Path::new("."));
    for line in text.lines() {
        if let Some(rest) = line.trim_start().strip_prefix("mtllib ") {
            let mtl = rest.trim().to_owned();
            let full = obj_dir.join(&mtl);
            out.push(mtl.clone());
            if let Ok(mtl_text) = std::fs::read_to_string(&full) {
                let mtl_dir = full.parent().unwrap_or(obj_dir);
                for mtl_line in mtl_text.lines() {
                    if let Some((_, path)) = split_mtl_map_line(mtl_line.trim_start()) {
                        let relative = mtl_dir
                            .strip_prefix(obj_dir)
                            .map(|prefix| prefix.join(path))
                            .unwrap_or_else(|_| PathBuf::from(path));
                        out.push(relative.to_string_lossy().replace('\\', "/"));
                    }
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// A write into the project folder that the OS refused is a permission problem,
/// not a missing model file: report it as such so the caller can act.
fn map_project_write_error(error: std::io::Error) -> Scene3dError {
    if error.kind() == std::io::ErrorKind::PermissionDenied {
        Scene3dError::ModelCopyDenied
    } else {
        Scene3dError::ModelUnreadable
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraPose {
    pub position: [f32; 3],
    pub target: [f32; 3],
    pub fov_degrees: f32,
}

fn finite_vec3(value: [f32; 3]) -> bool {
    value.iter().all(|v| v.is_finite() && v.abs() <= 100_000.0)
}

fn finite_color(c: [f32; 3]) -> bool {
    c.iter().all(|v| v.is_finite() && (0.0..=4.0).contains(v))
}

fn vec_len(value: [f32; 3]) -> f32 {
    (value[0] * value[0] + value[1] * value[1] + value[2] * value[2]).sqrt()
}

fn model_extension(path: &str) -> Option<String> {
    path.rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
}

fn validate_model_path(path: &str) -> Result<(), Scene3dError> {
    if path.trim().is_empty()
        || path.len() > 512
        || path.starts_with('/')
        || path.starts_with('\\')
        || path.contains("://")
        || path.contains('\\')
        || path.split('/').any(|part| part == ".." || part.is_empty())
        || model_extension(path).is_none()
    {
        return Err(Scene3dError::InvalidModelPath);
    }
    let extension = model_extension(path).unwrap_or_default();
    if !SUPPORTED_MODEL_EXTENSIONS.contains(&extension.as_str()) {
        return Err(Scene3dError::UnsupportedModelFormat);
    }
    Ok(())
}

fn validate_texture_path(path: &str) -> Result<(), Scene3dError> {
    if path.trim().is_empty()
        || path.len() > 512
        || path.starts_with('/')
        || path.starts_with('\\')
        || path.contains("://")
        || path.contains('\\')
        || path.split('/').any(|part| part == ".." || part.is_empty())
    {
        return Err(Scene3dError::InvalidModelPath);
    }
    let extension = model_extension(path).ok_or(Scene3dError::InvalidModelPath)?;
    if !matches!(extension.as_str(), "png" | "jpg" | "jpeg") {
        return Err(Scene3dError::UnsupportedModelFormat);
    }
    Ok(())
}

/// The authored sunset sports-car scene used as the capability's starter.
pub fn sunset_drive_preset() -> Scene3dDocument {
    use SceneObjectKind::*;
    let params = |pairs: &[(&str, f32)]| {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), *value))
            .collect::<BTreeMap<_, _>>()
    };
    let object =
        |id: &str, kind: SceneObjectKind, position, color, metallic, roughness, motion, params| {
            SceneObject {
                id: id.to_owned(),
                kind,
                model: None,
                transform: SceneTransform {
                    position,
                    rotation: [0.0; 3],
                    scale: [1.0; 3],
                },
                color,
                metallic,
                roughness,
                motion,
                params,
                geometry: None,
                material: None,
                children: Vec::new(),
                visible: true,
                repeat: None,
                source: None,
            }
        };
    Scene3dDocument {
        format: SCENE3D_FORMAT.to_owned(),
        name: "Sunset drive".to_owned(),
        width: 1920,
        height: 1080,
        fps: 30,
        duration_ms: 8000,
        environment: SceneEnvironment {
            sky_top: [0.030, 0.025, 0.120],
            sky_horizon: [1.05, 0.30, 0.08],
            ground_color: [0.060, 0.040, 0.050],
            sun_direction: [-0.24, 0.155, -1.0],
            sun_color: [1.0, 0.52, 0.20],
            sun_intensity: 5.2,
            ambient_intensity: 0.36,
            fog_color: [0.56, 0.20, 0.16],
            fog_density: 0.0015,
            exposure: 1.08,
        },
        camera: SceneCamera {
            fov_degrees: 38.0,
            near: 0.1,
            far: 2000.0,
            projection: SceneProjection::Perspective,
            ortho_height: 6.0,
            keyframes: vec![
                CameraKeyframe {
                    at_ms: 0,
                    position: [-8.0, 1.28, 1.15],
                    target: [0.0, 0.72, 0.0],
                    fov_degrees: Some(30.0),
                    easing: SceneEasing::EaseInOut,
                },
                CameraKeyframe {
                    at_ms: 3200,
                    position: [-4.6, 1.95, 5.4],
                    target: [0.0, 0.82, -0.4],
                    fov_degrees: Some(36.0),
                    easing: SceneEasing::EaseInOut,
                },
                CameraKeyframe {
                    at_ms: 8000,
                    position: [-2.1, 2.25, 7.6],
                    target: [0.15, 0.78, -1.6],
                    fov_degrees: Some(41.0),
                    easing: SceneEasing::Linear,
                },
            ],
        },
        objects: vec![
            object(
                "road",
                Road,
                [0.0; 3],
                [0.085, 0.085, 0.10],
                0.0,
                0.86,
                None,
                params(&[("width", 15.0), ("length", 360.0), ("lanes", 2.0)]),
            ),
            object(
                "car",
                Car,
                [1.6, 0.0, 0.0],
                [0.72, 0.025, 0.035],
                0.72,
                0.24,
                Some(SceneMotion {
                    kind: "drive".to_owned(),
                    speed: 7.5,
                    distance: 0.0,
                    axis: [0.0, 0.0, -1.0],
                    loop_motion: false,
                }),
                params(&[]),
            ),
            object(
                "scenery",
                Scenery,
                [0.0; 3],
                [0.16, 0.10, 0.12],
                0.0,
                0.9,
                None,
                params(&[("trees", 36.0), ("buildings", 10.0), ("seed", 7.0)]),
            ),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_object() -> SceneObject {
        SceneObject {
            id: "model".to_owned(),
            kind: SceneObjectKind::Model,
            model: Some("car.glb".to_owned()),
            transform: SceneTransform::default(),
            color: [1.0; 3],
            metallic: 0.0,
            roughness: 0.5,
            motion: None,
            params: BTreeMap::new(),
            geometry: None,
            material: None,
            children: Vec::new(),
            visible: true,
            repeat: None,
            source: None,
        }
    }

    #[test]
    fn preset_round_trips_and_validates() {
        let scene = sunset_drive_preset();
        scene.validate().expect("preset is valid");
        let parsed = Scene3dDocument::parse(&scene.to_json()).expect("parses");
        assert_eq!(parsed, scene);
    }

    #[test]
    fn rejects_unsafe_model_paths_and_bounds() {
        let mut scene = sunset_drive_preset();
        let mut object = sample_object();
        object.model = Some("../escape.glb".to_owned());
        scene.objects.push(object);
        assert_eq!(scene.validate(), Err(Scene3dError::InvalidModelPath));
        let mut scene = sunset_drive_preset();
        scene.width = 0;
        assert_eq!(scene.validate(), Err(Scene3dError::InvalidField));
    }

    #[test]
    fn rejects_unsupported_model_extension_with_a_distinct_error() {
        let mut scene = sunset_drive_preset();
        let mut object = sample_object();
        object.model = Some("mesh.fbx".to_owned());
        scene.objects.push(object);
        assert_eq!(scene.validate(), Err(Scene3dError::UnsupportedModelFormat));
    }

    #[test]
    fn supports_parametric_geometry_and_hierarchy_round_trip() {
        let mut scene = sunset_drive_preset();
        scene.objects.push(SceneObject {
            id: "assembly".to_owned(),
            kind: SceneObjectKind::Box,
            model: None,
            transform: SceneTransform::default(),
            color: [0.5, 0.5, 0.5],
            metallic: 0.2,
            roughness: 0.4,
            motion: None,
            params: BTreeMap::new(),
            geometry: Some(SceneGeometry::Repeat {
                count: 3,
                step: [2.0, 0.0, 0.0],
                geometry: Box::new(SceneGeometry::Extrude {
                    profile: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                    depth: 0.5,
                    bevel: 0.05,
                }),
            }),
            material: Some(SceneMaterial {
                base_color: [0.9, 0.2, 0.1],
                alpha_mode: SceneAlphaMode::Blend,
                alpha: 0.5,
                ..SceneMaterial::default()
            }),
            children: vec![SceneObject {
                id: "child".to_owned(),
                kind: SceneObjectKind::Sphere,
                ..sample_object()
            }],
            visible: true,
            repeat: None,
            source: None,
        });
        scene.validate().expect("valid");
        let parsed = Scene3dDocument::parse(&scene.to_json()).expect("parses");
        assert_eq!(parsed, scene);
        assert!(parsed.find_object("child").is_some());
    }

    #[test]
    fn rejects_invalid_mesh_geometry() {
        let mut scene = sunset_drive_preset();
        let mut object = sample_object();
        object.kind = SceneObjectKind::Box;
        object.model = None;
        object.geometry = Some(SceneGeometry::Mesh {
            vertices: vec![[0.0; 3]],
            normals: Vec::new(),
            uvs: Vec::new(),
            indices: vec![0, 1, 2],
        });
        scene.objects.push(object);
        assert_eq!(scene.validate(), Err(Scene3dError::InvalidField));
    }

    #[test]
    fn camera_keyframes_interpolate_with_easing() {
        let scene = sunset_drive_preset();
        let start = scene.camera_at(0.0);
        assert_eq!(start.position, [-8.0, 1.28, 1.15]);
        let end = scene.camera_at(8000.0);
        assert_eq!(end.position, [-2.1, 2.25, 7.6]);
        let mid = scene.camera_at(1600.0);
        assert!(mid.position[0] > start.position[0] && mid.position[0] < 0.0);
    }

    #[test]
    fn easing_endpoints_are_exact() {
        for easing in [
            SceneEasing::Linear,
            SceneEasing::EaseIn,
            SceneEasing::EaseOut,
            SceneEasing::EaseInOut,
            SceneEasing::EaseOutBack,
            SceneEasing::EaseOutBounce,
        ] {
            assert!((easing.eval(0.0) - 0.0).abs() < 1e-6, "{easing:?}");
            assert!((easing.eval(1.0) - 1.0).abs() < 1e-6, "{easing:?}");
        }
    }

    #[test]
    fn prepare_scene_copies_model_dependencies_and_rewrites_paths() {
        let scratch = or_scratch::Scratch::new("scene3d-deps");
        let source = scratch.path().join("src");
        let project = scratch.path().join("project");
        std::fs::create_dir_all(source.join("textures")).unwrap();
        std::fs::write(source.join("textures/red.png"), b"PNGDATA").unwrap();
        std::fs::write(source.join("mesh.bin"), b"BINDATA").unwrap();
        let gltf = serde_json::json!({
            "asset": {"version": "2.0"},
            "buffers": [{"uri": "mesh.bin", "byteLength": 7}],
            "images": [{"uri": "textures/red.png"}]
        });
        std::fs::write(source.join("car.gltf"), gltf.to_string()).unwrap();
        let mut scene = sunset_drive_preset();
        let mut object = sample_object();
        object.kind = SceneObjectKind::Model;
        object.model = Some("car.gltf".to_owned());
        object.children.push(SceneObject {
            id: "child".to_owned(),
            model: Some("car.gltf".to_owned()),
            ..sample_object()
        });
        scene.objects.push(object);
        let prepared = prepare_scene_for_project(&scene.to_json(), &source, &project).unwrap();
        let parsed = Scene3dDocument::parse(&prepared).unwrap();
        assert_eq!(
            parsed.objects.last().unwrap().model.as_deref(),
            Some("car.gltf")
        );
        assert!(project.join("car.gltf").is_file());
        assert!(project.join("mesh.bin").is_file());
        assert!(project.join("textures/red.png").is_file());
        let rewritten: serde_json::Value =
            serde_json::from_slice(&std::fs::read(project.join("car.gltf")).unwrap()).unwrap();
        assert_eq!(rewritten["buffers"][0]["uri"], "mesh.bin");
        assert_eq!(rewritten["images"][0]["uri"], "textures/red.png");
        assert!(check_scene_dependencies(&parsed, &project).is_empty());
    }

    #[test]
    fn prepare_scene_refuses_a_missing_dependency() {
        let scratch = or_scratch::Scratch::new("scene3d-missing-dep");
        let source = scratch.path().join("src");
        let project = scratch.path().join("project");
        std::fs::create_dir_all(&source).unwrap();
        let gltf = serde_json::json!({
            "asset": {"version": "2.0"},
            "buffers": [{"uri": "missing.bin", "byteLength": 7}]
        });
        std::fs::write(source.join("car.gltf"), gltf.to_string()).unwrap();
        let mut scene = sunset_drive_preset();
        let mut object = sample_object();
        object.kind = SceneObjectKind::Model;
        object.model = Some("car.gltf".to_owned());
        scene.objects.push(object);
        assert_eq!(
            prepare_scene_for_project(&scene.to_json(), &source, &project),
            Err(Scene3dError::MissingDependency)
        );
    }

    #[test]
    fn import_model_copies_dependencies_beside_the_scene() {
        let scratch = or_scratch::Scratch::new("scene3d-import");
        let source = scratch.path().join("downloads");
        let scene_dir = scratch.path().join("scene");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(source.join("mesh.bin"), b"BINDATA").unwrap();
        std::fs::write(source.join("tex.png"), b"PNGDATA").unwrap();
        let gltf = serde_json::json!({
            "asset": {"version": "2.0"},
            "buffers": [{"uri": "mesh.bin", "byteLength": 7}],
            "images": [{"uri": "tex.png"}]
        });
        let model_path = source.join("thing.gltf");
        std::fs::write(&model_path, gltf.to_string()).unwrap();
        let relative = import_model_into_scene(&model_path, &scene_dir).unwrap();
        assert_eq!(relative, "thing.gltf");
        assert!(scene_dir.join("thing.gltf").is_file());
        assert!(scene_dir.join("mesh.bin").is_file());
        assert!(scene_dir.join("tex.png").is_file());
        assert_eq!(
            import_model_into_scene(&source.join("thing.fbx"), &scene_dir),
            Err(Scene3dError::UnsupportedModelFormat)
        );
    }

    #[test]
    fn dependency_uri_sanitizer_stays_inside_the_project() {
        assert_eq!(
            sanitize_dependency_uri("textures/a.png").as_deref(),
            Some("textures/a.png")
        );
        assert_eq!(
            sanitize_dependency_uri("../textures/a.png").as_deref(),
            Some("textures/a.png")
        );
        assert_eq!(sanitize_dependency_uri("/etc/passwd"), None);
        assert_eq!(sanitize_dependency_uri("https://example.com/a.png"), None);
    }
}
