use super::*;

const SCENE3D_ACTIONS: [&str; 6] = [
    "scaffold", "validate", "inspect", "preview", "add", "update",
];

fn scene3d_error(error: or_core::Scene3dError, json: bool) -> CliError {
    CliError::new(4, json, "scene3d", "INVALID_SCENE3D", error.to_string())
}

fn read_scene(path: &Path, json: bool) -> Result<String, CliError> {
    std::fs::read_to_string(path).map_err(|error| CliError::io_at(error, path, json))
}

fn project_directory_for(target: &Path, attached: bool, json: bool) -> Result<PathBuf, CliError> {
    if attached {
        if let Ok(text) = std::fs::read_to_string(target)
            && let Ok(value) = serde_json::from_str::<Value>(&text)
            && let Some(project_path) = value.get("project_path").and_then(Value::as_str)
        {
            let project_path = PathBuf::from(project_path);
            if let Some(parent) = project_path.parent() {
                return Ok(parent.to_path_buf());
            }
        }
        return Err(CliError::usage(
            json,
            "adding a 3D scene through --attach needs a session pointer with project_path",
        ));
    }
    target
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| CliError::usage(json, "the project path needs a parent folder"))
}

pub(super) fn run_scene3d(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            format!("expected 3d {}", join_actions(&SCENE3D_ACTIONS)),
        ));
    };
    let action_args = &args[1..];
    match action {
        "scaffold" => {
            let options = Options::parse(
                action_args,
                &["--preset", "--output", "--car-model"],
                &[],
                json,
            )?;
            let preset = options
                .value("--preset")
                .and_then(|v| v.to_str())
                .unwrap_or("sunset-drive");
            if preset != "sunset-drive" {
                return Err(CliError::usage(
                    json,
                    "unknown 3D scene preset; expected sunset-drive",
                ));
            }
            let output = required_path(&options, "--output", json)?;
            let mut document = or_core::sunset_drive_preset();
            if let Some(model_path) = options.optional_path("--car-model") {
                let bytes = std::fs::read(&model_path)
                    .map_err(|error| CliError::io_at(error, &model_path, json))?;
                if let Some(parent) = output.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|error| CliError::io_at(error, parent, json))?;
                }
                let file_name = model_path
                    .file_name()
                    .ok_or_else(|| CliError::usage(json, "--car-model needs a file name"))?;
                let target = output
                    .parent()
                    .unwrap_or_else(|| Path::new("."))
                    .join(file_name);
                if target != model_path {
                    std::fs::write(&target, bytes)
                        .map_err(|error| CliError::io_at(error, &target, json))?;
                }
                if let Some(car) = document
                    .objects
                    .iter_mut()
                    .find(|object| object.kind == or_core::SceneObjectKind::Car)
                {
                    car.kind = or_core::SceneObjectKind::Model;
                    car.model = Some(file_name.to_string_lossy().into_owned());
                    car.color = [0.78, 0.03, 0.035];
                    car.metallic = 0.70;
                    car.roughness = 0.28;
                    car.transform.position = [1.6, 0.78, 0.0];
                    car.transform.rotation = [0.0, 180.0, 0.0];
                    car.transform.scale = [1.85, 1.85, 1.85];
                }
            }
            let text = document.to_json();
            if let Some(parent) = output.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|error| CliError::io_at(error, parent, json))?;
            }
            std::fs::write(&output, text).map_err(|error| CliError::io_at(error, &output, json))?;
            if json {
                Ok(json_string(json!({
                    "output": output.display().to_string(),
                    "preset": preset,
                    "scene": document,
                })))
            } else {
                Ok(format!("Wrote 3D scene {}", output.display()))
            }
        }
        "validate" => {
            let options = Options::parse(action_args, &["--file"], &[], json)?;
            let file = required_path(&options, "--file", json)?;
            let text = read_scene(&file, json)?;
            let document =
                or_core::Scene3dDocument::parse(&text).map_err(|e| scene3d_error(e, json))?;
            let base = file.parent().unwrap_or_else(|| Path::new("."));
            let missing: Vec<String> = document
                .objects
                .iter()
                .filter_map(|object| object.model.as_deref())
                .filter(|model| !base.join(model).is_file())
                .map(str::to_owned)
                .collect();
            if json {
                Ok(json_string(json!({
                    "valid": true,
                    "name": document.name,
                    "width": document.width,
                    "height": document.height,
                    "fps": document.fps,
                    "duration_ms": document.duration_ms,
                    "objects": document.objects.len(),
                    "missing_models": missing,
                })))
            } else {
                let mut text = format!(
                    "valid 3D scene: {} — {}×{} @ {} fps, {} ms, {} object(s)",
                    document.name,
                    document.width,
                    document.height,
                    document.fps,
                    document.duration_ms,
                    document.objects.len()
                );
                if !missing.is_empty() {
                    text.push_str(&format!("; missing models: {}", missing.join(", ")));
                }
                Ok(text)
            }
        }
        "inspect" => {
            // Structured scene introspection without vision: hierarchy, transforms,
            // layer order (scene order), materials, cameras, missing model refs,
            // and an approximate bounds check against the camera frame.
            let options = Options::parse(action_args, &["--file"], &[], json)?;
            let file = required_path(&options, "--file", json)?;
            let text = read_scene(&file, json)?;
            let document =
                or_core::Scene3dDocument::parse(&text).map_err(|e| scene3d_error(e, json))?;
            let base = file.parent().unwrap_or_else(|| Path::new("."));
            let objects: Vec<Value> = document
                .objects
                .iter()
                .map(|object| {
                    let model_missing = object
                        .model
                        .as_deref()
                        .is_some_and(|model| !base.join(model).is_file());
                    json!({
                        "id": object.id,
                        "kind": format!("{:?}", object.kind).to_lowercase(),
                        "model": object.model,
                        "model_missing": model_missing,
                        "position": object.transform.position,
                        "rotation": object.transform.rotation,
                        "scale": object.transform.scale,
                        "color": object.color,
                        "metallic": object.metallic,
                        "roughness": object.roughness,
                        "motion": object.motion.as_ref().map(|motion| json!({
                            "kind": motion.kind,
                            "speed": motion.speed,
                            "distance": motion.distance,
                            "loop": motion.loop_motion,
                        })),
                        "params": object.params,
                    })
                })
                .collect();
            let missing_models: Vec<String> = document
                .objects
                .iter()
                .filter_map(|object| object.model.as_deref())
                .filter(|model| !base.join(model).is_file())
                .map(str::to_owned)
                .collect();
            let cameras: Vec<Value> = document
                .camera
                .keyframes
                .iter()
                .map(|keyframe| {
                    json!({
                        "at_ms": keyframe.at_ms,
                        "position": keyframe.position,
                        "target": keyframe.target,
                        "fov_degrees": keyframe.fov_degrees,
                    })
                })
                .collect();
            if json {
                Ok(json_string(json!({
                    "name": document.name,
                    "width": document.width,
                    "height": document.height,
                    "fps": document.fps,
                    "duration_ms": document.duration_ms,
                    "camera": {
                        "fov_degrees": document.camera.fov_degrees,
                        "near": document.camera.near,
                        "far": document.camera.far,
                        "keyframes": cameras,
                    },
                    "environment": {
                        "sky_top": document.environment.sky_top,
                        "sun_intensity": document.environment.sun_intensity,
                        "ambient_intensity": document.environment.ambient_intensity,
                    },
                    "objects": objects,
                    "missing_models": missing_models,
                })))
            } else {
                let mut out = format!(
                    "3D scene {} — {}×{} @ {} fps, {} ms, {} object(s), camera fov {}°, {} keyframe(s)",
                    document.name,
                    document.width,
                    document.height,
                    document.fps,
                    document.duration_ms,
                    document.objects.len(),
                    document.camera.fov_degrees,
                    document.camera.keyframes.len()
                );
                for object in &document.objects {
                    out.push_str(&format!(
                        "\n  {} {} at {:?} scale {:?}",
                        object.id,
                        format!("{:?}", object.kind).to_lowercase(),
                        object.transform.position,
                        object.transform.scale
                    ));
                }
                if !missing_models.is_empty() {
                    out.push_str(&format!("\nmissing models: {}", missing_models.join(", ")));
                }
                Ok(out)
            }
        }
        "preview" => {
            let options = Options::parse(
                action_args,
                &[
                    "--file",
                    "--out",
                    "--time-ms",
                    "--time",
                    "--width",
                    "--height",
                    "--model-dir",
                ],
                &[],
                json,
            )?;
            let file = required_path(&options, "--file", json)?;
            let out = required_path(&options, "--out", json)?;
            let text = read_scene(&file, json)?;
            let document =
                or_core::Scene3dDocument::parse(&text).map_err(|e| scene3d_error(e, json))?;
            let time_ms = if let Some(value) = options.value("--time-ms") {
                value
                    .to_str()
                    .and_then(|v| v.parse::<f64>().ok())
                    .ok_or_else(|| CliError::usage(json, "--time-ms must be a number"))?
            } else if let Some(value) = options.value("--time") {
                value
                    .to_str()
                    .and_then(|v| v.parse::<f64>().ok())
                    .map(|s| s * 1000.0)
                    .ok_or_else(|| CliError::usage(json, "--time must be seconds"))?
            } else {
                0.0
            };
            let width = options
                .value("--width")
                .map(|v| parse_u32(v, "--width", json))
                .transpose()?
                .unwrap_or(document.width);
            let height = options
                .value("--height")
                .map(|v| parse_u32(v, "--height", json))
                .transpose()?
                .unwrap_or(document.height);
            let model_dir = options
                .optional_path("--model-dir")
                .or_else(|| file.parent().map(Path::to_path_buf))
                .unwrap_or_default();
            let started = Instant::now();
            let renderer = or_render::RenderDevice::shared().map_err(|message| {
                CliError::new(4, json, "scene3d", "RENDER_UNAVAILABLE", message)
            })?;
            let pixels = renderer
                .render_scene3d(
                    &text,
                    time_ms / 1000.0,
                    width,
                    height,
                    Some(model_dir.as_path()),
                )
                .map_err(|error| {
                    CliError::new(4, json, "scene3d", "RENDER_FAILED", error.to_string())
                })?;
            let png = or_render::encode_png(width, height, &pixels).map_err(|error| {
                CliError::new(4, json, "scene3d", "PNG_FAILED", error.code().to_owned())
            })?;
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|error| CliError::io_at(error, parent, json))?;
            }
            std::fs::write(&out, png).map_err(|error| CliError::io_at(error, &out, json))?;
            let elapsed_ms = started.elapsed().as_millis() as u64;
            if json {
                Ok(json_string(json!({
                    "output": out.display().to_string(),
                    "width": width,
                    "height": height,
                    "time_ms": time_ms,
                    "render_ms": elapsed_ms,
                })))
            } else {
                Ok(format!(
                    "Rendered {} ({width}×{height}, {time_ms} ms) in {elapsed_ms} ms",
                    out.display()
                ))
            }
        }
        "add" | "update" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--file", "--id"],
                &[],
                json,
            )?;
            let (target, attached) = media_project_path(&options, json)?;
            let file = required_path(&options, "--file", json)?;
            let text = read_scene(&file, json)?;
            let project_dir = project_directory_for(&target, attached, json)?;
            let scene_dir = file.parent().unwrap_or_else(|| Path::new("."));
            let prepared = or_core::prepare_scene_for_project(&text, scene_dir, &project_dir)
                .map_err(|e| scene3d_error(e, json))?;
            let media_id = if action == "update" {
                required_name(&options, "--id", json)?
                    .parse::<MediaId>()
                    .map_err(|_| CliError::usage(json, "--id must be a UUIDv4 media ID"))?
            } else if let Some(id) = options.value("--id") {
                id.to_str()
                    .and_then(|v| v.parse::<MediaId>().ok())
                    .ok_or_else(|| CliError::usage(json, "--id must be a UUIDv4 media ID"))?
            } else {
                MediaId::generate()
            };
            let item =
                MediaItem::scene3d(media_id, prepared).map_err(|e| scene3d_error(e, json))?;
            let command = if action == "update" {
                "media.relink"
            } else {
                "media.add"
            };
            // `3d update` forces the relink so a changed model file (same scene
            // text) is applied instead of a silent no-op; when the scene and
            // model really are identical the command says so.
            let arguments = if action == "update" {
                json!({"item": item, "force": true})
            } else {
                json!({"item": item})
            };
            let result = timeline_mutation(&target, attached, command, arguments, json)?;
            let unchanged = action == "update" && !result.changed;
            if json {
                let mut value = json!({"media": item, "command": result});
                if unchanged {
                    value["unchanged"] = json!(true);
                }
                Ok(json_string(value))
            } else if unchanged {
                Ok(format!(
                    "Updated 3D scene media {media_id}: UNCHANGED (scene text and model are identical)"
                ))
            } else {
                Ok(format!(
                    "{} 3D scene media {} at revision {}",
                    if action == "update" {
                        "Updated"
                    } else {
                        "Added"
                    },
                    media_id,
                    result.after_revision
                ))
            }
        }
        _ => Err(CliError::usage(
            json,
            format!(
                "unknown 3D action; expected {}",
                join_actions(&SCENE3D_ACTIONS)
            ),
        )),
    }
}
