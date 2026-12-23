//! Shot planning, camera direction and geometric inspection for `or.scene3d/1`.
//!
//! The renderer still reads only the scene's camera keyframes. This module gives
//! an Assistant (or person) a small directing surface over the same data:
//! world-space subjects, cinematic camera moves that expand into ordinary
//! keyframes, shot plans stored in the scene, and projection helpers used by
//! preview/continuity checks.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::{
    CameraKeyframe, CameraPose, MAX_SCENE3D_KEYFRAMES, Scene3dDocument, Scene3dError, SceneEasing,
    SceneObject, SceneShot, SceneTransform,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldPose {
    pub position: [f32; 3],
    pub yaw_degrees: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectedPoint {
    pub ndc_x: f32,
    pub ndc_y: f32,
    pub depth: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShotMove {
    Static,
    Tracking,
    Dolly,
    Orbit,
    Crane,
    Pan,
    Tilt,
    CloseUp,
    Wide,
}

impl ShotMove {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "static" => Some(Self::Static),
            "tracking" | "track" | "follow" => Some(Self::Tracking),
            "dolly" => Some(Self::Dolly),
            "orbit" => Some(Self::Orbit),
            "crane" => Some(Self::Crane),
            "pan" => Some(Self::Pan),
            "tilt" => Some(Self::Tilt),
            "close_up" | "close-up" | "closeup" => Some(Self::CloseUp),
            "wide" => Some(Self::Wide),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::Tracking => "tracking",
            Self::Dolly => "dolly",
            Self::Orbit => "orbit",
            Self::Crane => "crane",
            Self::Pan => "pan",
            Self::Tilt => "tilt",
            Self::CloseUp => "close_up",
            Self::Wide => "wide",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OffsetSpace {
    World,
    Subject,
}

impl OffsetSpace {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "world" => Some(Self::World),
            "subject" | "local" => Some(Self::Subject),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::World => "world",
            Self::Subject => "subject",
        }
    }
}

/// All inputs for one directed shot. `shot` carries the authored timing and
/// intent; the remaining fields describe the camera rig that expands into
/// ordinary `CameraKeyframe`s.
#[derive(Clone, Debug, PartialEq)]
pub struct ShotDirection {
    pub shot: SceneShot,
    pub move_kind: ShotMove,
    pub subject: String,
    pub space: OffsetSpace,
    /// Camera offset from the subject. In `Subject` space this is
    /// `[left, up, forward]`; in `World` space it is `[x, y, z]`.
    pub offset: [f32; 3],
    /// End offset for dolly/crane moves; interpolated from `offset`.
    pub offset_end: Option<[f32; 3]>,
    /// Aim point relative to the subject origin.
    pub target_offset: [f32; 3],
    pub orbit_radius: f32,
    pub orbit_height: f32,
    pub orbit_start_degrees: f32,
    pub orbit_end_degrees: f32,
    /// Fixed world camera position for pan/tilt/static overrides.
    pub position: Option<[f32; 3]>,
    /// Tilt-only vertical aim offsets relative to the subject origin.
    pub target_height_start: Option<f32>,
    pub target_height_end: Option<f32>,
    pub fov_degrees: Option<f32>,
    pub sample_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DirectionError {
    MissingSubject(String),
    InvalidRange,
    Overlap,
    OutOfOrder,
    InvalidDirection(String),
    Scene(Scene3dError),
}

impl std::fmt::Display for DirectionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingSubject(id) => write!(f, "subject object `{id}` does not exist"),
            Self::InvalidRange => f.write_str("shot timing is outside the scene duration"),
            Self::Overlap => f.write_str("the shot overlaps an existing shot"),
            Self::OutOfOrder => {
                f.write_str("new shots must start at or after the last planned shot")
            }
            Self::InvalidDirection(message) => f.write_str(message),
            Self::Scene(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for DirectionError {}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShotAddReport {
    pub shot_id: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub subject: String,
    pub move_kind: String,
    pub space: String,
    pub focus: Vec<String>,
    pub keyframes: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShotCameraMetrics {
    pub start: CameraPose,
    pub middle: CameraPose,
    pub end: CameraPose,
    pub position_path: f32,
    pub target_path: f32,
    pub fov_min: f32,
    pub fov_max: f32,
}

// ---------------------------------------------------------------------------
// Small affine transform helpers
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct Mat4([[f32; 4]; 4]);

impl Mat4 {
    fn identity() -> Self {
        Self([
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ])
    }

    fn translate(v: [f32; 3]) -> Self {
        let mut m = Self::identity();
        m.0[0][3] = v[0];
        m.0[1][3] = v[1];
        m.0[2][3] = v[2];
        m
    }

    fn scale(v: [f32; 3]) -> Self {
        let mut m = Self::identity();
        m.0[0][0] = v[0];
        m.0[1][1] = v[1];
        m.0[2][2] = v[2];
        m
    }

    fn rot_x(degrees: f32) -> Self {
        let (s, c) = degrees.to_radians().sin_cos();
        Self([
            [1.0, 0.0, 0.0, 0.0],
            [0.0, c, -s, 0.0],
            [0.0, s, c, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ])
    }

    fn rot_y(degrees: f32) -> Self {
        let (s, c) = degrees.to_radians().sin_cos();
        Self([
            [c, 0.0, s, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [-s, 0.0, c, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ])
    }

    fn rot_z(degrees: f32) -> Self {
        let (s, c) = degrees.to_radians().sin_cos();
        Self([
            [c, -s, 0.0, 0.0],
            [s, c, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ])
    }

    fn rot_axis_degrees(axis: [f32; 3], degrees: f32) -> Self {
        let length = dot(axis, axis).sqrt();
        if length < 1e-6 {
            return Self::identity();
        }
        let a = [axis[0] / length, axis[1] / length, axis[2] / length];
        let (s, c) = degrees.to_radians().sin_cos();
        let t = 1.0 - c;
        Self([
            [
                t * a[0] * a[0] + c,
                t * a[0] * a[1] - s * a[2],
                t * a[0] * a[2] + s * a[1],
                0.0,
            ],
            [
                t * a[0] * a[1] + s * a[2],
                t * a[1] * a[1] + c,
                t * a[1] * a[2] - s * a[0],
                0.0,
            ],
            [
                t * a[0] * a[2] - s * a[1],
                t * a[1] * a[2] + s * a[0],
                t * a[2] * a[2] + c,
                0.0,
            ],
            [0.0, 0.0, 0.0, 1.0],
        ])
    }

    fn mul(self, other: Self) -> Self {
        let mut out = [[0.0f32; 4]; 4];
        for (row, out_row) in out.iter_mut().enumerate() {
            for (col, value) in out_row.iter_mut().enumerate() {
                *value = (0..4).map(|k| self.0[row][k] * other.0[k][col]).sum();
            }
        }
        Self(out)
    }

    fn transform_point(self, point: [f32; 3]) -> [f32; 3] {
        [
            self.0[0][0] * point[0]
                + self.0[0][1] * point[1]
                + self.0[0][2] * point[2]
                + self.0[0][3],
            self.0[1][0] * point[0]
                + self.0[1][1] * point[1]
                + self.0[1][2] * point[2]
                + self.0[1][3],
            self.0[2][0] * point[0]
                + self.0[2][1] * point[1]
                + self.0[2][2] * point[2]
                + self.0[2][3],
        ]
    }

    fn transform_direction(self, direction: [f32; 3]) -> [f32; 3] {
        [
            self.0[0][0] * direction[0] + self.0[0][1] * direction[1] + self.0[0][2] * direction[2],
            self.0[1][0] * direction[0] + self.0[1][1] * direction[1] + self.0[1][2] * direction[2],
            self.0[2][0] * direction[0] + self.0[2][1] * direction[1] + self.0[2][2] * direction[2],
        ]
    }
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(v: [f32; 3]) -> Option<[f32; 3]> {
    let length = dot(v, v).sqrt();
    (length > 1e-6).then_some([v[0] / length, v[1] / length, v[2] / length])
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(v: [f32; 3], factor: f32) -> [f32; 3] {
    [v[0] * factor, v[1] * factor, v[2] * factor]
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn rotate_y(v: [f32; 3], yaw_radians: f32) -> [f32; 3] {
    let (s, c) = yaw_radians.sin_cos();
    [v[0] * c + v[2] * s, v[1], -v[0] * s + v[2] * c]
}

fn local_matrix(object: &SceneObject, time_ms: f64) -> Mat4 {
    let time_s = (time_ms.max(0.0) / 1000.0) as f32;
    let transform: SceneTransform = object.transform_at(time_ms);
    let mut position = transform.position;
    let mut rotation = transform.rotation;
    let mut object_scale = transform.scale;
    let mut extra_rotation = None;
    if let Some(motion) = &object.motion {
        match motion.kind.as_str() {
            "spin" => {
                if motion.axis.iter().any(|value| *value != 0.0) {
                    let angle = motion.speed * time_s;
                    extra_rotation = Some(Mat4::rot_axis_degrees(motion.axis, angle.to_degrees()));
                }
            }
            "drive" => {
                if let Some(axis) = normalize(motion.axis) {
                    let offset = scale(axis, motion.speed * time_s);
                    position = add(position, offset);
                }
            }
            "pulse" => {
                let factor = (1.0 + motion.distance * (motion.speed * time_s).sin()).max(0.01);
                object_scale = scale(object_scale, factor);
            }
            "wave" => {
                let axis = normalize(motion.axis).unwrap_or([0.0, 1.0, 0.0]);
                let offset = scale(axis, motion.distance * (motion.speed * time_s).sin());
                position = add(position, offset);
            }
            _ => {}
        }
    }
    let rotation_matrix = Mat4::rot_z(rotation[2])
        .mul(Mat4::rot_y(rotation[1]))
        .mul(Mat4::rot_x(rotation[0]));
    let rotation_matrix = match extra_rotation {
        Some(extra) => rotation_matrix.mul(extra),
        None => rotation_matrix,
    };
    // Keep the local mutable values referenced so an unanimated transform can
    // never be optimized into a different path from an animated one.
    let _ = &mut rotation;
    Mat4::translate(position)
        .mul(rotation_matrix)
        .mul(Mat4::scale(object_scale))
}

fn find_world_matrix(
    objects: &[SceneObject],
    id: &str,
    parent: Mat4,
    time_ms: f64,
) -> Option<Mat4> {
    for object in objects {
        let world = parent.mul(local_matrix(object, time_ms));
        if object.id == id {
            return Some(world);
        }
        if let Some(found) = find_world_matrix(&object.children, id, world, time_ms) {
            return Some(found);
        }
    }
    None
}

pub fn object_world_pose(scene: &Scene3dDocument, id: &str, time_ms: f64) -> Option<WorldPose> {
    let matrix = find_world_matrix(&scene.objects, id, Mat4::identity(), time_ms)?;
    let position = matrix.transform_point([0.0, 0.0, 0.0]);
    let forward = normalize(matrix.transform_direction([0.0, 0.0, 1.0]))?;
    let yaw_degrees = forward[0].atan2(forward[2]).to_degrees();
    Some(WorldPose {
        position,
        yaw_degrees,
    })
}

pub fn project_point(camera: &CameraPose, aspect: f32, point: [f32; 3]) -> Option<ProjectedPoint> {
    let forward = normalize(sub(camera.target, camera.position))?;
    let world_up = [0.0, 1.0, 0.0];
    let right = normalize(cross(forward, world_up)).unwrap_or([1.0, 0.0, 0.0]);
    let up = normalize(cross(right, forward))?;
    let relative = sub(point, camera.position);
    let depth = dot(relative, forward);
    if depth <= 1e-4 {
        return None;
    }
    let half = (camera.fov_degrees.to_radians() * 0.5).tan();
    if half <= 1e-6 || aspect <= 0.0 {
        return None;
    }
    Some(ProjectedPoint {
        ndc_x: dot(relative, right) / (depth * half * aspect),
        ndc_y: dot(relative, up) / (depth * half),
        depth,
    })
}

/// Times at which two consecutive camera keyframes share a timestamp (a hard
/// cut in the camera track).
pub fn camera_cut_times(scene: &Scene3dDocument) -> Vec<u64> {
    let mut cuts = BTreeSet::new();
    for pair in scene.camera.keyframes.windows(2) {
        if pair[0].at_ms == pair[1].at_ms {
            cuts.insert(pair[0].at_ms);
        }
    }
    cuts.into_iter().collect()
}

/// Shots declared in the scene, or shots derived from camera cuts when the
/// document has no explicit shot plan.
pub fn effective_shots(scene: &Scene3dDocument) -> Vec<SceneShot> {
    if !scene.shots.is_empty() {
        return scene.shots.clone();
    }
    let mut boundaries = BTreeSet::new();
    boundaries.insert(0);
    boundaries.insert(scene.duration_ms);
    for cut in camera_cut_times(scene) {
        if cut < scene.duration_ms {
            boundaries.insert(cut);
        }
    }
    let values: Vec<u64> = boundaries.into_iter().collect();
    values
        .windows(2)
        .enumerate()
        .map(|(index, pair)| SceneShot {
            id: format!("shot-{:02}", index + 1),
            title: format!("Shot {:02}", index + 1),
            start_ms: pair[0],
            end_ms: pair[1],
            purpose: "Derived from camera cuts".to_owned(),
            description: None,
            camera_motion: None,
            focus: Vec::new(),
        })
        .collect()
}

pub fn shot_camera_metrics(scene: &Scene3dDocument, shot: &SceneShot) -> ShotCameraMetrics {
    let start = scene.camera_at(shot.start_ms as f64);
    let end = scene.camera_at(shot.end_ms as f64);
    let middle = scene.camera_at(((shot.start_ms + shot.end_ms) as f64) * 0.5);
    let samples = 24usize;
    let mut position_path = 0.0f32;
    let mut target_path = 0.0f32;
    let mut fov_min = f32::MAX;
    let mut fov_max = f32::MIN;
    let mut previous: Option<CameraPose> = None;
    for index in 0..=samples {
        let t = shot.start_ms as f64
            + (shot.end_ms - shot.start_ms) as f64 * index as f64 / samples as f64;
        let pose = scene.camera_at(t);
        fov_min = fov_min.min(pose.fov_degrees);
        fov_max = fov_max.max(pose.fov_degrees);
        if let Some(previous) = previous {
            position_path += dot(
                sub(pose.position, previous.position),
                sub(pose.position, previous.position),
            )
            .sqrt();
            target_path += dot(
                sub(pose.target, previous.target),
                sub(pose.target, previous.target),
            )
            .sqrt();
        }
        previous = Some(pose);
    }
    ShotCameraMetrics {
        start,
        middle,
        end,
        position_path,
        target_path,
        fov_min,
        fov_max,
    }
}

fn sample_times(start_ms: u64, end_ms: u64, sample_ms: u64) -> Vec<u64> {
    let step = sample_ms.max(20);
    let mut times = Vec::new();
    let mut t = start_ms;
    while t < end_ms {
        times.push(t);
        t = t.saturating_add(step);
    }
    times.push(end_ms);
    times
}

fn prepare_shot(direction: &ShotDirection) -> SceneShot {
    let mut new_shot = direction.shot.clone();
    if new_shot.focus.is_empty() {
        new_shot.focus.push(direction.subject.clone());
    }
    if new_shot.camera_motion.is_none() {
        new_shot.camera_motion = Some(direction.move_kind.as_str().to_owned());
    }
    new_shot
}

fn generate_shot_keyframes(
    scene: &Scene3dDocument,
    direction: &ShotDirection,
    new_shot: &SceneShot,
) -> Result<Vec<CameraKeyframe>, DirectionError> {
    let times = sample_times(new_shot.start_ms, new_shot.end_ms, direction.sample_ms);
    let start_ms = new_shot.start_ms;
    let end_ms = new_shot.end_ms;
    let subject_mid = object_world_pose(
        scene,
        &direction.subject,
        ((start_ms + end_ms) as f64) * 0.5,
    )
    .ok_or_else(|| DirectionError::MissingSubject(direction.subject.clone()))?;
    let subject_start = object_world_pose(scene, &direction.subject, start_ms as f64)
        .ok_or_else(|| DirectionError::MissingSubject(direction.subject.clone()))?;
    let fixed_position = direction.position.or_else(|| {
        let space_yaw = if direction.space == OffsetSpace::Subject {
            subject_start.yaw_degrees.to_radians()
        } else {
            0.0
        };
        match direction.move_kind {
            ShotMove::Pan | ShotMove::Tilt => Some(add(
                subject_start.position,
                rotate_y(direction.offset, space_yaw),
            )),
            ShotMove::Static | ShotMove::Wide => Some(add(
                subject_mid.position,
                rotate_y(direction.offset, subject_mid.yaw_degrees.to_radians()),
            )),
            _ => None,
        }
    });
    let fov = direction.fov_degrees.unwrap_or(scene.camera.fov_degrees);
    if !fov.is_finite() || !(5.0..=150.0).contains(&fov) {
        return Err(DirectionError::InvalidDirection(
            "camera fov must be between 5 and 150 degrees".to_owned(),
        ));
    }
    let mut generated = Vec::with_capacity(times.len());
    let span = (end_ms - start_ms).max(1) as f32;
    for t in times {
        let pose = object_world_pose(scene, &direction.subject, t as f64)
            .ok_or_else(|| DirectionError::MissingSubject(direction.subject.clone()))?;
        let u = ((t - start_ms) as f32 / span).clamp(0.0, 1.0);
        let yaw = pose.yaw_degrees.to_radians();
        let use_yaw = if direction.space == OffsetSpace::Subject {
            yaw
        } else {
            0.0
        };
        let target_offset = rotate_y(direction.target_offset, use_yaw);
        let (position, target) = match direction.move_kind {
            ShotMove::Static | ShotMove::Wide => {
                let camera_position = fixed_position.unwrap_or_else(|| {
                    add(
                        subject_mid.position,
                        rotate_y(direction.offset, subject_mid.yaw_degrees.to_radians()),
                    )
                });
                let target = add(
                    subject_mid.position,
                    rotate_y(
                        direction.target_offset,
                        if direction.space == OffsetSpace::Subject {
                            subject_mid.yaw_degrees.to_radians()
                        } else {
                            0.0
                        },
                    ),
                );
                (camera_position, target)
            }
            ShotMove::Tracking | ShotMove::CloseUp => (
                add(pose.position, rotate_y(direction.offset, use_yaw)),
                add(pose.position, target_offset),
            ),
            ShotMove::Dolly | ShotMove::Crane => {
                let end_offset = direction.offset_end.ok_or_else(|| {
                    DirectionError::InvalidDirection(format!(
                        "{} needs an end offset",
                        direction.move_kind.as_str()
                    ))
                })?;
                let offset = lerp3(direction.offset, end_offset, u);
                (
                    add(pose.position, rotate_y(offset, use_yaw)),
                    add(pose.position, target_offset),
                )
            }
            ShotMove::Orbit => {
                if !direction.orbit_radius.is_finite() || direction.orbit_radius <= 0.0 {
                    return Err(DirectionError::InvalidDirection(
                        "orbit radius must be positive".to_owned(),
                    ));
                }
                let angle = (direction.orbit_start_degrees
                    + (direction.orbit_end_degrees - direction.orbit_start_degrees) * u)
                    .to_radians();
                let local = [
                    angle.cos() * direction.orbit_radius,
                    direction.orbit_height,
                    angle.sin() * direction.orbit_radius,
                ];
                (
                    add(pose.position, rotate_y(local, use_yaw)),
                    add(pose.position, target_offset),
                )
            }
            ShotMove::Pan => {
                let camera_position = fixed_position.unwrap_or_else(|| {
                    add(subject_start.position, rotate_y(direction.offset, 0.0))
                });
                (camera_position, add(pose.position, target_offset))
            }
            ShotMove::Tilt => {
                let camera_position = fixed_position.unwrap_or_else(|| {
                    add(subject_start.position, rotate_y(direction.offset, 0.0))
                });
                let base = add(pose.position, target_offset);
                let height_start = direction
                    .target_height_start
                    .unwrap_or(direction.target_offset[1]);
                let height_end = direction
                    .target_height_end
                    .unwrap_or(direction.target_offset[1]);
                let target_y = pose.position[1] + height_start + (height_end - height_start) * u;
                (camera_position, [base[0], target_y, base[2]])
            }
        };
        if position
            .iter()
            .chain(target.iter())
            .any(|value| !value.is_finite())
        {
            return Err(DirectionError::InvalidDirection(
                "camera direction produced a non-finite pose".to_owned(),
            ));
        }
        generated.push(CameraKeyframe {
            at_ms: t,
            position,
            target,
            fov_degrees: Some(fov),
            easing: SceneEasing::Linear,
        });
    }
    Ok(generated)
}

fn shot_report(direction: &ShotDirection, new_shot: &SceneShot, keyframes: usize) -> ShotAddReport {
    ShotAddReport {
        shot_id: new_shot.id.clone(),
        start_ms: new_shot.start_ms,
        end_ms: new_shot.end_ms,
        subject: direction.subject.clone(),
        move_kind: direction.move_kind.as_str().to_owned(),
        space: direction.space.as_str().to_owned(),
        focus: new_shot.focus.clone(),
        keyframes,
    }
}

/// Add one planned shot and expand its camera move into ordinary camera
/// keyframes. New shots append after the last planned shot so cut boundaries
/// remain unambiguous; existing camera samples inside the shot range are
/// replaced while the preceding shot's end key is preserved.
pub fn add_shot_direction(
    scene: &mut Scene3dDocument,
    direction: &ShotDirection,
) -> Result<ShotAddReport, DirectionError> {
    let shot = &direction.shot;
    if shot.start_ms >= shot.end_ms || shot.end_ms > scene.duration_ms {
        return Err(DirectionError::InvalidRange);
    }
    if scene.find_object(&direction.subject).is_none() {
        return Err(DirectionError::MissingSubject(direction.subject.clone()));
    }
    if let Some(last) = scene.shots.last() {
        if shot.start_ms < last.end_ms {
            return Err(if shot.start_ms < last.start_ms {
                DirectionError::OutOfOrder
            } else {
                DirectionError::Overlap
            });
        }
    }
    let new_shot = prepare_shot(direction);
    let times = sample_times(new_shot.start_ms, new_shot.end_ms, direction.sample_ms);
    if scene.camera.keyframes.len() + times.len() > MAX_SCENE3D_KEYFRAMES {
        return Err(DirectionError::InvalidDirection(format!(
            "the shot would exceed the {MAX_SCENE3D_KEYFRAMES}-key camera limit"
        )));
    }
    let generated = generate_shot_keyframes(scene, direction, &new_shot)?;
    let generated_count = generated.len();
    let start_ms = new_shot.start_ms;
    let end_ms = new_shot.end_ms;
    let mut kept: Vec<CameraKeyframe> = scene
        .camera
        .keyframes
        .iter()
        .filter(|key| key.at_ms <= start_ms || key.at_ms > end_ms)
        .cloned()
        .collect();
    let mut merged: Vec<(CameraKeyframe, bool)> = kept
        .drain(..)
        .map(|key| (key, false))
        .chain(generated.into_iter().map(|key| (key, true)))
        .collect();
    merged.sort_by_key(|(key, is_new)| (key.at_ms, *is_new));
    scene.camera.keyframes = merged.into_iter().map(|(key, _)| key).collect();
    scene.shots.push(new_shot.clone());
    scene.shots.sort_by_key(|entry| entry.start_ms);
    scene.validate().map_err(DirectionError::Scene)?;
    Ok(shot_report(direction, &new_shot, generated_count))
}

/// Replaces an existing planned shot's metadata, timing and camera movement
/// without disturbing the cuts at its boundaries.
///
/// The replacement must stay inside the gap between its neighbours. Its old
/// camera samples are removed while the preceding shot's end key and the next
/// shot's start key are preserved, so `shot-update` is the iteration verb for a
/// framing/movement fix instead of rebuilding the whole scene.
pub fn update_shot_direction(
    scene: &mut Scene3dDocument,
    direction: &ShotDirection,
) -> Result<ShotAddReport, DirectionError> {
    let index = scene
        .shots
        .iter()
        .position(|shot| shot.id == direction.shot.id)
        .ok_or_else(|| {
            DirectionError::InvalidDirection(format!(
                "shot `{}` does not exist; use shot-add to create it",
                direction.shot.id
            ))
        })?;
    let new_shot = prepare_shot(direction);
    if new_shot.start_ms >= new_shot.end_ms || new_shot.end_ms > scene.duration_ms {
        return Err(DirectionError::InvalidRange);
    }
    if scene.find_object(&direction.subject).is_none() {
        return Err(DirectionError::MissingSubject(direction.subject.clone()));
    }
    if index > 0 && new_shot.start_ms < scene.shots[index - 1].end_ms {
        return Err(DirectionError::Overlap);
    }
    if index + 1 < scene.shots.len() && new_shot.end_ms > scene.shots[index + 1].start_ms {
        return Err(DirectionError::Overlap);
    }
    let old_start = scene.shots[index].start_ms;
    let old_end = scene.shots[index].end_ms;
    let prev_adjacent = index > 0 && scene.shots[index - 1].end_ms == old_start;
    let next_adjacent = index + 1 < scene.shots.len() && scene.shots[index + 1].start_ms == old_end;

    let mut kept: Vec<(CameraKeyframe, u8)> = Vec::new();
    let keys = &scene.camera.keyframes;
    let mut cursor = 0usize;
    while cursor < keys.len() {
        let at_ms = keys[cursor].at_ms;
        let mut end = cursor + 1;
        while end < keys.len() && keys[end].at_ms == at_ms {
            end += 1;
        }
        let group = &keys[cursor..end];
        if at_ms < old_start || at_ms > old_end {
            kept.extend(group.iter().cloned().map(|key| (key, 1)));
        } else if at_ms == old_start && prev_adjacent && old_start != old_end {
            kept.push((group[0].clone(), 0));
        } else if at_ms == old_end && next_adjacent {
            kept.push((group[group.len() - 1].clone(), 2));
        }
        cursor = end;
    }

    let generated = generate_shot_keyframes(scene, direction, &new_shot)?;
    let generated_count = generated.len();
    if kept.len() + generated_count > MAX_SCENE3D_KEYFRAMES {
        return Err(DirectionError::InvalidDirection(format!(
            "the shot would exceed the {MAX_SCENE3D_KEYFRAMES}-key camera limit"
        )));
    }
    let mut merged: Vec<(CameraKeyframe, u8)> = kept;
    merged.extend(generated.into_iter().map(|key| (key, 1)));
    merged.sort_by_key(|(key, order)| (key.at_ms, *order));

    let mut working = scene.clone();
    working.camera.keyframes = merged.into_iter().map(|(key, _)| key).collect();
    working.shots[index] = new_shot.clone();
    working.validate().map_err(DirectionError::Scene)?;
    *scene = working;
    Ok(shot_report(direction, &new_shot, generated_count))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directed_scene() -> Scene3dDocument {
        let mut scene = crate::sunset_drive_preset();
        scene.duration_ms = 4_000;
        scene.camera.keyframes.clear();
        scene.camera.keyframes.push(CameraKeyframe {
            at_ms: 0,
            position: [0.0, 2.0, 8.0],
            target: [0.0, 1.0, 0.0],
            fov_degrees: Some(45.0),
            easing: SceneEasing::Linear,
        });
        let subject = scene
            .objects
            .iter_mut()
            .find(|object| object.id == "car")
            .expect("preset car");
        subject.motion = None;
        subject.animation = Some(crate::ObjectAnimation {
            keyframes: vec![
                crate::ObjectKeyframe {
                    at_ms: 0,
                    position: Some([0.0, 0.0, 0.0]),
                    rotation: Some([0.0, 0.0, 0.0]),
                    scale: None,
                    easing: SceneEasing::Linear,
                },
                crate::ObjectKeyframe {
                    at_ms: 4_000,
                    position: Some([0.0, 0.0, 8.0]),
                    rotation: Some([0.0, 0.0, 0.0]),
                    scale: None,
                    easing: SceneEasing::Linear,
                },
            ],
        });
        scene
    }

    #[test]
    fn world_pose_follows_animated_hierarchy() {
        let scene = directed_scene();
        let start = object_world_pose(&scene, "car", 0.0).unwrap();
        let end = object_world_pose(&scene, "car", 4_000.0).unwrap();
        assert!((start.position[2]).abs() < 1e-4);
        assert!((end.position[2] - 8.0).abs() < 1e-4);
        assert!(start.yaw_degrees.abs() < 1e-3);
    }

    #[test]
    fn tracking_shot_expands_to_camera_keys_and_preserves_cut() {
        let mut scene = directed_scene();
        let shot = SceneShot {
            id: "chase".to_owned(),
            title: "Chase".to_owned(),
            start_ms: 0,
            end_ms: 2_000,
            purpose: "follow the car".to_owned(),
            description: None,
            camera_motion: None,
            focus: Vec::new(),
        };
        let report = add_shot_direction(
            &mut scene,
            &ShotDirection {
                shot,
                move_kind: ShotMove::Tracking,
                subject: "car".to_owned(),
                space: OffsetSpace::Subject,
                offset: [2.0, 1.5, -6.0],
                offset_end: None,
                target_offset: [0.0, 0.8, 0.0],
                orbit_radius: 8.0,
                orbit_height: 3.0,
                orbit_start_degrees: 0.0,
                orbit_end_degrees: 90.0,
                position: None,
                target_height_start: None,
                target_height_end: None,
                fov_degrees: Some(40.0),
                sample_ms: 500,
            },
        )
        .unwrap();
        assert_eq!(report.keyframes, 5);
        assert_eq!(scene.shots[0].focus, vec!["car".to_owned()]);
        let pose = scene.camera_at(1_000.0);
        assert!((pose.position[2] + 4.0).abs() < 0.2, "{}", pose.position[2]);
        // A second shot begins at the first shot's end without overlap.
        let shot2 = SceneShot {
            id: "orbit".to_owned(),
            title: "Orbit".to_owned(),
            start_ms: 2_000,
            end_ms: 4_000,
            purpose: "orbit the car".to_owned(),
            description: None,
            camera_motion: None,
            focus: vec!["car".to_owned()],
        };
        add_shot_direction(
            &mut scene,
            &ShotDirection {
                shot: shot2,
                move_kind: ShotMove::Orbit,
                subject: "car".to_owned(),
                space: OffsetSpace::World,
                offset: [0.0, 0.0, 0.0],
                offset_end: None,
                target_offset: [0.0, 0.8, 0.0],
                orbit_radius: 7.0,
                orbit_height: 3.0,
                orbit_start_degrees: 0.0,
                orbit_end_degrees: 180.0,
                position: None,
                target_height_start: None,
                target_height_end: None,
                fov_degrees: None,
                sample_ms: 500,
            },
        )
        .unwrap();
        assert_eq!(scene.shots.len(), 2);
        assert!(camera_cut_times(&scene).contains(&2_000));
        assert!(scene.validate().is_ok());
    }

    #[test]
    fn pan_and_tilt_keep_a_fixed_camera_and_sweep_their_aim() {
        let mut scene = directed_scene();
        scene.shots.clear();
        scene.camera.keyframes.clear();
        let pan_shot = SceneShot {
            id: "pan".to_owned(),
            title: "Pan".to_owned(),
            start_ms: 0,
            end_ms: 2_000,
            purpose: "pan with the car".to_owned(),
            description: None,
            camera_motion: None,
            focus: vec!["car".to_owned()],
        };
        add_shot_direction(
            &mut scene,
            &ShotDirection {
                shot: pan_shot,
                move_kind: ShotMove::Pan,
                subject: "car".to_owned(),
                space: OffsetSpace::World,
                offset: [0.0, 0.0, 0.0],
                offset_end: None,
                target_offset: [0.0, 0.8, 0.0],
                orbit_radius: 8.0,
                orbit_height: 3.0,
                orbit_start_degrees: 0.0,
                orbit_end_degrees: 90.0,
                position: Some([0.0, 2.0, 10.0]),
                target_height_start: None,
                target_height_end: None,
                fov_degrees: Some(45.0),
                sample_ms: 500,
            },
        )
        .unwrap();
        let start = scene.camera_at(0.0);
        let end = scene.camera_at(2_000.0);
        assert_eq!(start.position, [0.0, 2.0, 10.0]);
        assert_eq!(end.position, [0.0, 2.0, 10.0]);
        assert!(end.target[2] > start.target[2], "the aim follows the car");

        let tilt_shot = SceneShot {
            id: "tilt".to_owned(),
            title: "Tilt".to_owned(),
            start_ms: 2_000,
            end_ms: 4_000,
            purpose: "tilt up".to_owned(),
            description: None,
            camera_motion: None,
            focus: vec!["car".to_owned()],
        };
        add_shot_direction(
            &mut scene,
            &ShotDirection {
                shot: tilt_shot,
                move_kind: ShotMove::Tilt,
                subject: "car".to_owned(),
                space: OffsetSpace::World,
                offset: [0.0, 0.0, 0.0],
                offset_end: None,
                target_offset: [0.0, 0.0, 0.0],
                orbit_radius: 8.0,
                orbit_height: 3.0,
                orbit_start_degrees: 0.0,
                orbit_end_degrees: 90.0,
                position: Some([0.0, 2.0, 10.0]),
                target_height_start: Some(0.0),
                target_height_end: Some(3.0),
                fov_degrees: Some(45.0),
                sample_ms: 500,
            },
        )
        .unwrap();
        let first = scene.camera_at(2_000.0);
        let last = scene.camera_at(4_000.0);
        assert_eq!(first.position, [0.0, 2.0, 10.0]);
        assert_eq!(last.position, [0.0, 2.0, 10.0]);
        assert!((last.target[1] - 3.0).abs() < 1e-3);
    }

    #[test]
    fn updating_a_shot_changes_its_move_and_keeps_the_next_cut_key() {
        let mut scene = directed_scene();
        let direction = |id: &str, start_ms, end_ms, move_kind, fov| ShotDirection {
            shot: SceneShot {
                id: id.to_owned(),
                title: id.to_owned(),
                start_ms,
                end_ms,
                purpose: "test".to_owned(),
                description: None,
                camera_motion: None,
                focus: vec!["car".to_owned()],
            },
            move_kind,
            subject: "car".to_owned(),
            space: OffsetSpace::World,
            offset: [0.0, 1.5, 6.0],
            offset_end: None,
            target_offset: [0.0, 0.8, 0.0],
            orbit_radius: 8.0,
            orbit_height: 3.0,
            orbit_start_degrees: 0.0,
            orbit_end_degrees: 90.0,
            position: None,
            target_height_start: None,
            target_height_end: None,
            fov_degrees: Some(fov),
            sample_ms: 500,
        };
        add_shot_direction(
            &mut scene,
            &direction("one", 0, 2_000, ShotMove::Tracking, 42.0),
        )
        .unwrap();
        add_shot_direction(
            &mut scene,
            &direction("two", 2_000, 4_000, ShotMove::Wide, 50.0),
        )
        .unwrap();
        let report = update_shot_direction(
            &mut scene,
            &direction("one", 0, 2_000, ShotMove::Tracking, 34.0),
        )
        .unwrap();
        assert_eq!(report.shot_id, "one");
        assert_eq!(report.keyframes, 5);
        assert_eq!(scene.shots.len(), 2);
        assert_eq!(scene.shots[0].id, "one");
        assert_eq!(scene.shots[1].id, "two");
        assert!((scene.camera_at(1_000.0).fov_degrees - 34.0).abs() < 1e-3);
        // The second shot's start key at the cut is still the one a hard cut lands on.
        assert!((scene.camera_at(2_000.0).fov_degrees - 50.0).abs() < 1e-3);
        assert!(
            scene
                .camera
                .keyframes
                .iter()
                .filter(|key| key.at_ms == 2_000)
                .count()
                >= 2,
            "the first shot's end key and the next shot's start key both survive"
        );
    }

    #[test]
    fn projection_puts_target_at_center_and_effective_shots_derive_cuts() {
        let scene = directed_scene();
        let camera = scene.camera_at(0.0);
        let projected = project_point(&camera, 16.0 / 9.0, camera.target).unwrap();
        assert!(projected.ndc_x.abs() < 1e-4 && projected.ndc_y.abs() < 1e-4);
        let derived = effective_shots(&scene);
        assert!(!derived.is_empty());
    }
}
