//! Native 3D scene bridge: real preview frames and live scene media edits.

use std::str::FromStr;

use or_core::{CommandEnvelope, MediaId, MediaItem};
use or_render::RenderDevice;

use super::project::{
    ProjectActionResult, ProjectBridgeError, ProjectHostHandle, action_error,
    parse_session_identity,
};

#[derive(Clone, Debug)]
pub struct Scene3dMediaResult {
    pub media_id: String,
    pub result: ProjectActionResult,
}

fn render_scene3d_png_inner(
    project_path: &std::path::Path,
    scene_json: &str,
    time_ms: u64,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, ProjectBridgeError> {
    if width == 0 || height == 0 || width > 4096 || height > 4096 {
        return Err(ProjectBridgeError {
            code: "INVALID_SCENE3D_SIZE".to_owned(),
            message: "the preview size must be between 1 and 4096 pixels".to_owned(),
        });
    }
    let base_dir = project_path.parent();
    let renderer = RenderDevice::shared().map_err(|message| ProjectBridgeError {
        code: "SCENE3D_RENDERER_UNAVAILABLE".to_owned(),
        message,
    })?;
    let pixels = renderer
        .render_scene3d(scene_json, time_ms as f64 / 1000.0, width, height, base_dir)
        .map_err(|error| ProjectBridgeError {
            code: "SCENE3D_RENDER_FAILED".to_owned(),
            message: error.to_string(),
        })?;
    or_render::encode_png(width, height, &pixels).map_err(|error| ProjectBridgeError {
        code: "SCENE3D_PNG_FAILED".to_owned(),
        message: error.code().to_owned(),
    })
}

/// Render a real native 3D preview frame as PNG bytes for the app's 3D panel.
pub fn preview_scene3d_png(
    project_path: String,
    scene_json: String,
    time_ms: u64,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, ProjectBridgeError> {
    render_scene3d_png_inner(
        std::path::Path::new(&project_path),
        &scene_json,
        time_ms,
        width,
        height,
    )
}

fn prepare_scene_for_bridge(
    project_path: &std::path::Path,
    scene_json: String,
) -> Result<String, ProjectBridgeError> {
    let folder = project_path
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."));
    or_core::prepare_scene_for_project(&scene_json, folder, folder).map_err(|error| {
        ProjectBridgeError {
            code: "INVALID_SCENE3D".to_owned(),
            message: error.to_string(),
        }
    })
}

impl ProjectHostHandle {
    /// Add a live 3D scene media item to the open project.
    pub fn add_scene3d_media(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        scene_json: String,
    ) -> Scene3dMediaResult {
        let identity = parse_session_identity(&project_id, &project_instance_id, expected_revision);
        let media_id = MediaId::generate();
        let result = match identity {
            Err(error) => action_error(error),
            Ok((project_id, project_instance_id, revision)) => {
                match prepare_scene_for_bridge(&self.project_path, scene_json).and_then(
                    |prepared| {
                        MediaItem::scene3d(media_id, prepared).map_err(|error| ProjectBridgeError {
                            code: "INVALID_SCENE3D".to_owned(),
                            message: error.to_string(),
                        })
                    },
                ) {
                    Err(error) => action_error(error),
                    Ok(item) => self.dispatch_command(CommandEnvelope::add_media(
                        project_id,
                        project_instance_id,
                        revision,
                        item,
                    )),
                }
            }
        };
        Scene3dMediaResult {
            media_id: media_id.to_string(),
            result,
        }
    }

    /// Replace the live scene document behind an existing scene media item.
    pub fn update_scene3d_media(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        media_id: String,
        scene_json: String,
    ) -> ProjectActionResult {
        let (project_id, project_instance_id, revision) =
            match parse_session_identity(&project_id, &project_instance_id, expected_revision) {
                Ok(identity) => identity,
                Err(error) => return action_error(error),
            };
        let media_id = match MediaId::from_str(&media_id) {
            Ok(media_id) => media_id,
            Err(error) => {
                return action_error(ProjectBridgeError {
                    code: "INVALID_MEDIA_ID".to_owned(),
                    message: error.to_string(),
                });
            }
        };
        let item =
            match prepare_scene_for_bridge(&self.project_path, scene_json).and_then(|prepared| {
                MediaItem::scene3d(media_id, prepared).map_err(|error| ProjectBridgeError {
                    code: "INVALID_SCENE3D".to_owned(),
                    message: error.to_string(),
                })
            }) {
                Ok(item) => item,
                Err(error) => return action_error(error),
            };
        self.dispatch_command(CommandEnvelope::relink_media(
            project_id,
            project_instance_id,
            revision,
            item,
        ))
    }

    /// Render a real native preview frame for this project's scene folder.
    pub fn preview_scene3d(
        &self,
        scene_json: String,
        time_ms: u64,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, ProjectBridgeError> {
        render_scene3d_png_inner(&self.project_path, &scene_json, time_ms, width, height)
    }
}
