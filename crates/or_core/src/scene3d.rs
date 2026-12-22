//! A declarative 3D scene an OR project can hold and render natively.
//!
//! This is the data model for OR's first-class 3D layer: a bounded, versioned
//! document describing a camera, lighting/environment, and a small set of typed
//! objects (built-in assemblies plus referenced glTF/GLB models). It is pure
//! data and validation; the wgpu renderer lives in `or_render::scene3d`.

use serde::{Deserialize, Serialize};

/// Exact format marker written by every authored 3D scene document.
pub const SCENE3D_FORMAT: &str = "or.scene3d/1";

/// Upper bounds keep untrusted scene files from exhausting the renderer.
pub const MAX_SCENE3D_BYTES: usize = 1024 * 1024;
pub const MAX_SCENE3D_OBJECTS: usize = 128;
pub const MAX_SCENE3D_KEYFRAMES: usize = 128;
pub const MAX_SCENE3D_WIDTH: u32 = 7680;
pub const MAX_SCENE3D_HEIGHT: u32 = 4320;
pub const MAX_SCENE3D_DURATION_MS: u64 = 3_600_000;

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
    pub keyframes: Vec<CameraKeyframe>,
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneObject {
    pub id: String,
    pub kind: SceneObjectKind,
    /// Relative path of a `.glb`/`.gltf` file for `kind: model` (and optionally a
    /// model used inside another assembly). Absolute paths and `..` are refused.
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
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub params: std::collections::BTreeMap<String, f32>,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scene3dError {
    TooLarge,
    InvalidJson,
    UnsupportedFormat,
    InvalidField,
    InvalidModelPath,
    ModelUnreadable,
    /// Copying a referenced model into the project folder was refused by the OS
    /// (permission/folder not writable). Distinct from `ModelUnreadable` so the
    /// caller can tell an unwritable project folder from a missing model file.
    ModelCopyDenied,
}

impl std::fmt::Display for Scene3dError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::TooLarge => "the 3D scene document exceeds the size limit",
            Self::InvalidJson => "the 3D scene document is not valid JSON",
            Self::UnsupportedFormat => "the 3D scene format is not or.scene3d/1",
            Self::InvalidField => "the 3D scene has an invalid or out-of-range field",
            Self::InvalidModelPath => {
                "a referenced 3D model path must be relative and stay beside the scene"
            }
            Self::ModelUnreadable => "a referenced 3D model could not be read or copied",
            Self::ModelCopyDenied => {
                "the project folder refused the model copy (permission denied); \
                 the folder must be writable by the OR process"
            }
        })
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
            || self.objects.len() > MAX_SCENE3D_OBJECTS
            || self.camera.keyframes.is_empty()
            || self.camera.keyframes.len() > MAX_SCENE3D_KEYFRAMES
        {
            return Err(Scene3dError::InvalidField);
        }
        if !(5.0..=150.0).contains(&self.camera.fov_degrees)
            || !(0.01..=10.0).contains(&self.camera.near)
            || !(10.0..=50_000.0).contains(&self.camera.far)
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
        let mut ids = std::collections::HashSet::new();
        for object in &self.objects {
            if object.id.trim().is_empty()
                || object.id.len() > 128
                || !ids.insert(object.id.as_str())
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
        }
        Ok(())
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

/// Copy referenced model files beside the project and rewrite their paths to the
/// project-relative file names, so a saved scene remains portable and reopenable.
pub fn prepare_scene_for_project(
    scene_json: &str,
    scene_dir: &std::path::Path,
    project_dir: &std::path::Path,
) -> Result<String, Scene3dError> {
    let mut document = Scene3dDocument::parse(scene_json)?;
    std::fs::create_dir_all(project_dir).map_err(map_project_write_error)?;
    for object in &mut document.objects {
        let Some(model) = object.model.clone() else {
            continue;
        };
        let model_path = scene_dir.join(&model);
        let Some(file_name) = model_path.file_name() else {
            return Err(Scene3dError::InvalidModelPath);
        };
        let target = project_dir.join(file_name);
        if model_path != target {
            let bytes = std::fs::read(&model_path).map_err(|_| Scene3dError::ModelUnreadable)?;
            std::fs::write(&target, bytes).map_err(map_project_write_error)?;
        }
        let name = file_name.to_string_lossy().replace('\\', "/");
        object.model = Some(name);
    }
    document.validate()?;
    Ok(document.to_json())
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

fn vec_len(value: [f32; 3]) -> f32 {
    (value[0] * value[0] + value[1] * value[1] + value[2] * value[2]).sqrt()
}

fn validate_model_path(path: &str) -> Result<(), Scene3dError> {
    if path.trim().is_empty()
        || path.len() > 512
        || path.starts_with('/')
        || path.starts_with('\\')
        || path.contains("://")
        || path.contains('\\')
        || path.split('/').any(|part| part == ".." || part.is_empty())
        || !(path.ends_with(".glb") || path.ends_with(".gltf"))
    {
        return Err(Scene3dError::InvalidModelPath);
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
            .collect::<std::collections::BTreeMap<_, _>>()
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
            SceneObject {
                id: "road".to_owned(),
                kind: Road,
                model: None,
                transform: SceneTransform::default(),
                color: [0.085, 0.085, 0.10],
                metallic: 0.0,
                roughness: 0.86,
                motion: None,
                params: params(&[("width", 15.0), ("length", 360.0), ("lanes", 2.0)]),
            },
            SceneObject {
                id: "car".to_owned(),
                kind: Car,
                model: None,
                transform: SceneTransform {
                    position: [1.6, 0.0, 0.0],
                    rotation: [0.0, 0.0, 0.0],
                    scale: [1.0, 1.0, 1.0],
                },
                color: [0.72, 0.025, 0.035],
                metallic: 0.72,
                roughness: 0.24,
                motion: Some(SceneMotion {
                    kind: "drive".to_owned(),
                    speed: 7.5,
                    distance: 0.0,
                    axis: [0.0, 0.0, -1.0],
                    loop_motion: false,
                }),
                params: params(&[]),
            },
            SceneObject {
                id: "scenery".to_owned(),
                kind: Scenery,
                model: None,
                transform: SceneTransform::default(),
                color: [0.16, 0.10, 0.12],
                metallic: 0.0,
                roughness: 0.9,
                motion: None,
                params: params(&[("trees", 36.0), ("buildings", 10.0), ("seed", 7.0)]),
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        scene.objects.push(SceneObject {
            id: "model".to_owned(),
            kind: SceneObjectKind::Model,
            model: Some("../escape.glb".to_owned()),
            transform: SceneTransform::default(),
            color: [1.0; 3],
            metallic: 0.0,
            roughness: 0.5,
            motion: None,
            params: std::collections::BTreeMap::new(),
        });
        assert_eq!(scene.validate(), Err(Scene3dError::InvalidModelPath));
        let mut scene = sunset_drive_preset();
        scene.width = 0;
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
}
