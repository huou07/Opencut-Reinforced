use super::*;

const SCENE3D_ACTIONS: [&str; 24] = [
    "scaffold",
    "validate",
    "inspect",
    "preview",
    "shot-add",
    "shot-update",
    "shot-list",
    "preview-sheet",
    "review",
    "add",
    "update",
    "object-add",
    "object-update",
    "object-remove",
    "object-list",
    "material-set",
    "animation-set",
    "environment-set",
    "camera-set",
    "import",
    "inspect-model",
    "render-views",
    "manifest-validate",
    "diff",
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

fn read_json_arg(raw: &std::ffi::OsStr, flag: &str, json: bool) -> Result<Value, CliError> {
    let text = raw
        .to_str()
        .ok_or_else(|| CliError::usage(json, format!("{flag} must be valid UTF-8")))?;
    let trimmed = text.trim_start();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        serde_json::from_str(trimmed)
            .map_err(|error| CliError::usage(json, format!("{flag} is not valid JSON: {error}")))
    } else {
        let path = Path::new(text);
        let body =
            std::fs::read_to_string(path).map_err(|error| CliError::io_at(error, path, json))?;
        serde_json::from_str(&body).map_err(|error| {
            CliError::usage(json, format!("{flag} file is not valid JSON: {error}"))
        })
    }
}

fn parse_f32(raw: &str, flag: &str, json: bool) -> Result<f32, CliError> {
    raw.trim()
        .parse::<f32>()
        .map_err(|_| CliError::usage(json, format!("{flag} must be a number")))
}

fn parse_vec_n(raw: &str, count: usize, flag: &str, json: bool) -> Result<Vec<f32>, CliError> {
    let parts: Vec<&str> = raw
        .split([',', ' ', 'x'])
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() != count {
        return Err(CliError::usage(
            json,
            format!("{flag} needs {count} comma-separated numbers"),
        ));
    }
    parts
        .into_iter()
        .map(|part| parse_f32(part, flag, json))
        .collect()
}

fn parse_vec3(raw: &str, flag: &str, json: bool) -> Result<[f32; 3], CliError> {
    let values = parse_vec_n(raw, 3, flag, json)?;
    Ok([values[0], values[1], values[2]])
}

fn parse_vec2(raw: &str, flag: &str, json: bool) -> Result<[f32; 2], CliError> {
    let values = parse_vec_n(raw, 2, flag, json)?;
    Ok([values[0], values[1]])
}

fn parse_scale(raw: &str, flag: &str, json: bool) -> Result<[f32; 3], CliError> {
    let parts: Vec<&str> = raw
        .split([',', ' ', 'x'])
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() == 1 {
        let value = parse_f32(parts[0], flag, json)?;
        return Ok([value, value, value]);
    }
    parse_vec3(raw, flag, json)
}

fn merge_json(base: &mut Value, patch: Value) {
    match (base, patch) {
        (Value::Object(base_map), Value::Object(patch_map)) => {
            for (key, value) in patch_map {
                if value.is_null() {
                    base_map.remove(&key);
                } else if let Some(existing) = base_map.get_mut(&key) {
                    merge_json(existing, value);
                } else {
                    base_map.insert(key, value);
                }
            }
        }
        (base, patch) => *base = patch,
    }
}

fn ensure_object(value: &mut Value) -> &mut serde_json::Map<String, Value> {
    if !value.is_object() {
        *value = json!({});
    }
    value
        .as_object_mut()
        .expect("value was just made an object")
}

fn ensure_child_object<'a>(object: &'a mut Value, key: &str) -> &'a mut Value {
    let map = ensure_object(object);
    let entry = map.entry(key.to_owned()).or_insert_with(|| json!({}));
    if !entry.is_object() {
        *entry = json!({});
    }
    entry
}

fn root_objects(root: &mut Value) -> &mut Vec<Value> {
    let map = ensure_object(root);
    let entry = map.entry("objects".to_owned()).or_insert_with(|| json!([]));
    if !entry.is_array() {
        *entry = json!([]);
    }
    entry.as_array_mut().expect("objects is an array")
}

fn find_object_mut<'a>(objects: &'a mut [Value], id: &str) -> Option<&'a mut Value> {
    for object in objects.iter_mut() {
        if object.get("id").and_then(Value::as_str) == Some(id) {
            return Some(object);
        }
        if let Some(children) = object.get_mut("children").and_then(Value::as_array_mut)
            && let Some(found) = find_object_mut(children, id)
        {
            return Some(found);
        }
    }
    None
}

fn remove_object_value(objects: &mut Vec<Value>, id: &str) -> bool {
    if let Some(position) = objects
        .iter()
        .position(|object| object.get("id").and_then(Value::as_str) == Some(id))
    {
        objects.remove(position);
        return true;
    }
    for object in objects.iter_mut() {
        if let Some(children) = object.get_mut("children").and_then(Value::as_array_mut)
            && remove_object_value(children, id)
        {
            return true;
        }
    }
    false
}

fn add_object_value(
    root: &mut Value,
    object: Value,
    parent: Option<&str>,
    json: bool,
) -> Result<(), CliError> {
    if let Some(parent_id) = parent {
        let objects = root_objects(root);
        let Some(target) = find_object_mut(objects, parent_id) else {
            return Err(CliError::usage(
                json,
                format!("parent object '{parent_id}' does not exist"),
            ));
        };
        let map = ensure_object(target);
        let children = map
            .entry("children".to_owned())
            .or_insert_with(|| json!([]));
        if !children.is_array() {
            *children = json!([]);
        }
        children
            .as_array_mut()
            .expect("children is an array")
            .push(object);
    } else {
        root_objects(root).push(object);
    }
    Ok(())
}

fn scene_has_id(root: &Value, id: &str) -> bool {
    fn walk(objects: &[Value], id: &str) -> bool {
        objects.iter().any(|object| {
            object.get("id").and_then(Value::as_str) == Some(id)
                || object
                    .get("children")
                    .and_then(Value::as_array)
                    .is_some_and(|children| walk(children, id))
        })
    }
    root.get("objects")
        .and_then(Value::as_array)
        .is_some_and(|objects| walk(objects, id))
}

fn derive_object_id(root: &Value, model: &str) -> String {
    let stem = Path::new(model)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("model");
    let base: String = stem
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '_' || character == '-' {
                character
            } else {
                '-'
            }
        })
        .collect();
    let base = if base.trim_matches('-').is_empty() {
        "model".to_owned()
    } else {
        base
    };
    if !scene_has_id(root, &base) {
        return base;
    }
    let mut index = 2;
    loop {
        let candidate = format!("{base}-{index}");
        if !scene_has_id(root, &candidate) {
            return candidate;
        }
        index += 1;
    }
}

fn load_scene_value(path: &Path, json: bool) -> Result<Value, CliError> {
    let text = read_scene(path, json)?;
    serde_json::from_str(&text).map_err(|_| scene3d_error(or_core::Scene3dError::InvalidJson, json))
}

fn save_scene_value(
    path: &Path,
    value: Value,
    json: bool,
) -> Result<or_core::Scene3dDocument, CliError> {
    let document: or_core::Scene3dDocument = serde_json::from_value(value)
        .map_err(|_| scene3d_error(or_core::Scene3dError::InvalidJson, json))?;
    document
        .validate()
        .map_err(|error| scene3d_error(error, json))?;
    let text = document.to_json();
    std::fs::write(path, text).map_err(|error| CliError::io_at(error, path, json))?;
    Ok(document)
}

/// Apply the shared object flags onto a spec object.
fn apply_object_flags(
    object: &mut Value,
    options: &Options,
    json: bool,
    allow_identity: bool,
) -> Result<(), CliError> {
    if allow_identity {
        if let Some(id) = options.optional_text("--id") {
            ensure_object(object).insert("id".to_owned(), json!(id));
        }
        if let Some(kind) = options.optional_text("--kind") {
            ensure_object(object).insert("kind".to_owned(), json!(kind.to_ascii_lowercase()));
        }
    }
    if let Some(model) = options.optional_text("--model") {
        ensure_object(object).insert("model".to_owned(), json!(model));
    }
    if let Some(role) = options.optional_text("--role") {
        ensure_object(object).insert("role".to_owned(), json!(role));
    }
    if let Some(position) = options.optional_text("--position") {
        let value = parse_vec3(position, "--position", json)?;
        ensure_child_object(object, "transform")
            .as_object_mut()
            .unwrap()
            .insert("position".to_owned(), json!(value));
    }
    if let Some(rotation) = options.optional_text("--rotation") {
        let value = parse_vec3(rotation, "--rotation", json)?;
        ensure_child_object(object, "transform")
            .as_object_mut()
            .unwrap()
            .insert("rotation".to_owned(), json!(value));
    }
    if let Some(scale) = options.optional_text("--scale") {
        let value = parse_scale(scale, "--scale", json)?;
        ensure_child_object(object, "transform")
            .as_object_mut()
            .unwrap()
            .insert("scale".to_owned(), json!(value));
    }
    if let Some(color) = options.optional_text("--color") {
        ensure_object(object).insert(
            "color".to_owned(),
            json!(parse_vec3(color, "--color", json)?),
        );
    }
    if let Some(metallic) = options.optional_text("--metallic") {
        ensure_object(object).insert(
            "metallic".to_owned(),
            json!(parse_f32(metallic, "--metallic", json)?),
        );
    }
    if let Some(roughness) = options.optional_text("--roughness") {
        ensure_object(object).insert(
            "roughness".to_owned(),
            json!(parse_f32(roughness, "--roughness", json)?),
        );
    }
    if let Some(geometry) = options.value("--geometry") {
        let value = read_json_arg(geometry, "--geometry", json)?;
        ensure_object(object).insert("geometry".to_owned(), value);
    }
    if let Some(material) = options.value("--material") {
        let value = read_json_arg(material, "--material", json)?;
        ensure_object(object).insert("material".to_owned(), value);
    }
    if let Some(count) = options.optional_text("--repeat-count") {
        let count: u32 = count
            .parse()
            .map_err(|_| CliError::usage(json, "--repeat-count must be a positive integer"))?;
        let step = options
            .optional_text("--repeat-step")
            .map(|raw| parse_vec3(raw, "--repeat-step", json))
            .transpose()?
            .unwrap_or([1.0, 0.0, 0.0]);
        ensure_object(object).insert("repeat".to_owned(), json!({"count": count, "step": step}));
    }
    Ok(())
}

fn object_summaries(objects: &[Value], parent: Option<&str>, out: &mut Vec<Value>) {
    for object in objects {
        let id = object.get("id").and_then(Value::as_str).unwrap_or("");
        let children = object
            .get("children")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        out.push(json!({
            "id": id,
            "kind": object.get("kind"),
            "parent": parent,
            "visible": object.get("visible").cloned().unwrap_or(json!(true)),
            "model": object.get("model"),
            "position": object.pointer("/transform/position").cloned().unwrap_or(json!([0.0, 0.0, 0.0])),
            "rotation": object.pointer("/transform/rotation").cloned().unwrap_or(json!([0.0, 0.0, 0.0])),
            "scale": object.pointer("/transform/scale").cloned().unwrap_or(json!([1.0, 1.0, 1.0])),
            "color": object.get("color"),
            "metallic": object.get("metallic"),
            "roughness": object.get("roughness"),
            "geometry_type": object.pointer("/geometry/type"),
            "role": object.get("role"),
            "source": object.get("source"),
            "has_material": object.get("material").is_some(),
            "material": object.get("material"),
            "motion": object.get("motion"),
            "repeat": object.get("repeat"),
            "params": object.get("params"),
            "children": children.len(),
        }));
        if !children.is_empty() {
            object_summaries(&children, Some(id), out);
        }
    }
}

fn model_diagnostics(document: &or_core::Scene3dDocument, base: &Path) -> Vec<Value> {
    let mut out = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (object, _) in document.walk() {
        let Some(model) = object.model.as_deref() else {
            continue;
        };
        if !seen.insert(model.to_owned()) {
            continue;
        }
        let path = base.join(model);
        if !path.is_file() {
            continue;
        }
        match or_render::inspect_scene3d_model(&path) {
            Ok(info) => {
                out.push(json!({
                    "object_id": object.id,
                    "model": model,
                    "format": info.get("format"),
                    "meshes": info.get("meshes"),
                    "vertices": info.get("vertices"),
                    "triangles": info.get("triangles"),
                    "animated": info.get("animated"),
                    "warnings": info.get("warnings"),
                    "details": info.get("details"),
                }));
            }
            Err(error) => out.push(json!({
                "object_id": object.id,
                "model": model,
                "error": error,
            })),
        }
    }
    out
}

fn render_png_frame(
    text: &str,
    out: &Path,
    time_ms: f64,
    width: u32,
    height: u32,
    base_dir: &Path,
    json: bool,
) -> Result<u64, CliError> {
    let started = Instant::now();
    let renderer = or_render::RenderDevice::shared()
        .map_err(|message| CliError::new(4, json, "scene3d", "RENDER_UNAVAILABLE", message))?;
    let pixels = renderer
        .render_scene3d(text, time_ms / 1000.0, width, height, Some(base_dir))
        .map_err(|error| CliError::new(4, json, "scene3d", "RENDER_FAILED", error.to_string()))?;
    let png = or_render::encode_png(width, height, &pixels).map_err(|error| {
        CliError::new(4, json, "scene3d", "PNG_FAILED", error.code().to_owned())
    })?;
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(|error| CliError::io_at(error, parent, json))?;
    }
    std::fs::write(out, png).map_err(|error| CliError::io_at(error, out, json))?;
    Ok(started.elapsed().as_millis() as u64)
}

fn renderer_available_message(json: bool) -> Option<CliError> {
    match or_render::RenderDevice::shared() {
        Ok(_) => None,
        Err(message) => Some(CliError::new(
            4,
            json,
            "scene3d",
            "RENDER_UNAVAILABLE",
            message,
        )),
    }
}

fn fetch_model_source(
    options: &Options,
    json: bool,
) -> Result<(PathBuf, Option<PathBuf>), CliError> {
    if let Some(model) = options.optional_text("--model") {
        return Ok((PathBuf::from(model), None));
    }
    let Some(url) = options.optional_text("--url") else {
        return Err(CliError::usage(json, "expected --model PATH or --url URL"));
    };
    if let Some(rest) = url.strip_prefix("file://") {
        return Ok((PathBuf::from(rest), None));
    }
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(CliError::usage(
            json,
            "--url must be an http(s) or file URL",
        ));
    }
    let raw_name = url
        .split(['?', '#'])
        .next()
        .unwrap_or(url)
        .rsplit('/')
        .next()
        .unwrap_or("model.glb");
    let safe: String = raw_name
        .chars()
        .filter(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-')
        })
        .collect();
    let filename = if safe.is_empty() {
        "model.glb".to_owned()
    } else {
        safe
    };
    let directory = std::env::temp_dir().join(format!("or-3d-import-{}", std::process::id()));
    std::fs::create_dir_all(&directory)
        .map_err(|error| CliError::io_at(error, &directory, json))?;
    let target = directory.join(filename);
    let status = std::process::Command::new("curl")
        .args([
            "-fsSL",
            "--max-time",
            "120",
            "--max-filesize",
            "536870912",
            "-o",
        ])
        .arg(&target)
        .arg(url)
        .status();
    match status {
        Ok(status) if status.success() => Ok((target, Some(directory))),
        Ok(_) => Err(CliError::new(
            4,
            json,
            "scene3d",
            "MODEL_FETCH_FAILED",
            format!("downloading {url} failed"),
        )),
        Err(error) => Err(CliError::new(
            4,
            json,
            "scene3d",
            "MODEL_FETCH_UNAVAILABLE",
            format!("could not run curl to download {url}: {error}"),
        )),
    }
}

fn flatten_objects_for_diff(
    document: &or_core::Scene3dDocument,
) -> std::collections::BTreeMap<String, (Option<String>, Value)> {
    fn walk(
        objects: &[or_core::SceneObject],
        parent: Option<&str>,
        out: &mut std::collections::BTreeMap<String, (Option<String>, Value)>,
    ) {
        for object in objects {
            let mut value = serde_json::to_value(object).unwrap_or(Value::Null);
            if let Some(map) = value.as_object_mut() {
                map.remove("children");
            }
            out.insert(object.id.clone(), (parent.map(str::to_owned), value));
            walk(&object.children, Some(&object.id), out);
        }
    }
    let mut out = std::collections::BTreeMap::new();
    walk(&document.objects, None, &mut out);
    out
}

fn scene_diff_report(before: &or_core::Scene3dDocument, after: &or_core::Scene3dDocument) -> Value {
    let before_objects = flatten_objects_for_diff(before);
    let after_objects = flatten_objects_for_diff(after);
    let added: Vec<String> = after_objects
        .keys()
        .filter(|id| !before_objects.contains_key(*id))
        .cloned()
        .collect();
    let removed: Vec<String> = before_objects
        .keys()
        .filter(|id| !after_objects.contains_key(*id))
        .cloned()
        .collect();
    let mut changed = Vec::new();
    let mut reparented = Vec::new();
    for (id, (after_parent, after_value)) in &after_objects {
        let Some((before_parent, before_value)) = before_objects.get(id) else {
            continue;
        };
        if before_parent != after_parent {
            reparented.push(json!({
                "id": id,
                "before": before_parent,
                "after": after_parent,
            }));
        }
        if before_value == after_value {
            continue;
        }
        let empty = serde_json::Map::new();
        let before_map = before_value.as_object().unwrap_or(&empty);
        let after_map = after_value.as_object().unwrap_or(&empty);
        let mut keys: Vec<&String> = before_map.keys().chain(after_map.keys()).collect();
        keys.sort();
        keys.dedup();
        let mut fields = Vec::new();
        let mut changes = serde_json::Map::new();
        for key in keys {
            let before_field = before_map.get(key).cloned().unwrap_or(Value::Null);
            let after_field = after_map.get(key).cloned().unwrap_or(Value::Null);
            if before_field != after_field {
                fields.push(key.clone());
                changes.insert(
                    key.clone(),
                    json!({"before": before_field, "after": after_field}),
                );
            }
        }
        if !fields.is_empty() {
            changed.push(json!({"id": id, "fields": fields, "changes": changes}));
        }
    }
    let mut scene_changes = serde_json::Map::new();
    let pairs = [
        (
            "name",
            serde_json::to_value(&before.name).unwrap_or(Value::Null),
            serde_json::to_value(&after.name).unwrap_or(Value::Null),
        ),
        ("width", json!(before.width), json!(after.width)),
        ("height", json!(before.height), json!(after.height)),
        ("fps", json!(before.fps), json!(after.fps)),
        (
            "duration_ms",
            json!(before.duration_ms),
            json!(after.duration_ms),
        ),
        (
            "camera",
            serde_json::to_value(&before.camera).unwrap_or(Value::Null),
            serde_json::to_value(&after.camera).unwrap_or(Value::Null),
        ),
        (
            "environment",
            serde_json::to_value(&before.environment).unwrap_or(Value::Null),
            serde_json::to_value(&after.environment).unwrap_or(Value::Null),
        ),
        (
            "brief",
            serde_json::to_value(&before.brief).unwrap_or(Value::Null),
            serde_json::to_value(&after.brief).unwrap_or(Value::Null),
        ),
        (
            "shots",
            serde_json::to_value(&before.shots).unwrap_or(Value::Null),
            serde_json::to_value(&after.shots).unwrap_or(Value::Null),
        ),
    ];
    for (field, before_value, after_value) in pairs {
        if before_value != after_value {
            scene_changes.insert(
                field.to_owned(),
                json!({"before": before_value, "after": after_value}),
            );
        }
    }
    let ok = added.is_empty()
        && removed.is_empty()
        && changed.is_empty()
        && reparented.is_empty()
        && scene_changes.is_empty();
    json!({
        "ok": ok,
        "added": added,
        "removed": removed,
        "changed": changed,
        "reparented": reparented,
        "scene": scene_changes,
        "counts": {"before": before_objects.len(), "after": after_objects.len()},
    })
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
                &[
                    "--preset",
                    "--output",
                    "--car-model",
                    "--name",
                    "--width",
                    "--height",
                    "--fps",
                    "--duration-ms",
                    "--brief",
                ],
                &[],
                json,
            )?;
            let preset = options
                .value("--preset")
                .and_then(|v| v.to_str())
                .unwrap_or("sunset-drive");
            if preset != "sunset-drive" && preset != "empty" {
                return Err(CliError::usage(
                    json,
                    "unknown 3D scene preset; expected sunset-drive or empty",
                ));
            }
            let output = required_path(&options, "--output", json)?;
            let mut document = if preset == "empty" {
                let name = options
                    .optional_text("--name")
                    .unwrap_or("Untitled scene")
                    .to_owned();
                let width = match options.value("--width") {
                    Some(value) => parse_u32(value, "--width", json)?,
                    None => 1920,
                };
                let height = match options.value("--height") {
                    Some(value) => parse_u32(value, "--height", json)?,
                    None => 1080,
                };
                let fps = match options.value("--fps") {
                    Some(value) => parse_u32(value, "--fps", json)?,
                    None => 30,
                };
                let duration_ms = match options.value("--duration-ms") {
                    Some(value) => parse_u64_value(
                        value.to_str().ok_or_else(|| {
                            CliError::usage(json, "--duration-ms must be an integer")
                        })?,
                        "--duration-ms",
                        json,
                    )?,
                    None => 30_000,
                };
                let mut scene = or_core::empty_scene(name, width, height, fps, duration_ms);
                if let Some(brief) = options.optional_text("--brief") {
                    scene.brief = Some(brief.to_owned());
                }
                scene
                    .validate()
                    .map_err(|error| scene3d_error(error, json))?;
                scene
            } else {
                or_core::sunset_drive_preset()
            };
            if let Some(model_path) = options.optional_path("--car-model") {
                let scene_dir = output.parent().unwrap_or_else(|| Path::new("."));
                let file_name = or_core::import_model_into_scene(&model_path, scene_dir)
                    .map_err(|error| scene3d_error(error, json))?;
                if let Some(car) = document
                    .objects
                    .iter_mut()
                    .find(|object| object.kind == or_core::SceneObjectKind::Car)
                {
                    car.kind = or_core::SceneObjectKind::Model;
                    car.model = Some(file_name);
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
            let dependencies = or_core::check_scene_dependencies(&document, base);
            let missing_models: Vec<String> = document
                .objects
                .iter()
                .filter_map(|object| object.model.as_deref())
                .filter(|model| !base.join(model).is_file())
                .map(str::to_owned)
                .collect();
            let diagnostics = model_diagnostics(&document, base);
            let geometry = or_render::scene3d_stats(&text, Some(base)).ok();
            let complete = dependencies.is_empty();
            if json {
                Ok(json_string(json!({
                    "valid": true,
                    "complete": complete,
                    "name": document.name,
                    "width": document.width,
                    "height": document.height,
                    "fps": document.fps,
                    "duration_ms": document.duration_ms,
                    "objects": document.walk().len(),
                    "top_level_objects": document.objects.len(),
                    "missing_models": missing_models,
                    "dependency_issues": dependencies,
                    "models": diagnostics,
                    "geometry": geometry,
                })))
            } else {
                let mut text = format!(
                    "valid 3D scene: {} — {}×{} @ {} fps, {} ms, {} object(s)",
                    document.name,
                    document.width,
                    document.height,
                    document.fps,
                    document.duration_ms,
                    document.walk().len()
                );
                if !dependencies.is_empty() {
                    text.push_str(&format!("; {} dependency issue(s)", dependencies.len()));
                    for issue in &dependencies {
                        text.push_str(&format!(
                            "\n  {}: {} — {}",
                            issue.object_id, issue.dependency, issue.reason
                        ));
                    }
                }
                for diagnosis in &diagnostics {
                    if let Some(warnings) = diagnosis.get("warnings").and_then(Value::as_array)
                        && !warnings.is_empty()
                    {
                        text.push_str(&format!(
                            "\n  model {:?}: {} warning(s)",
                            diagnosis.get("model"),
                            warnings.len()
                        ));
                    }
                }
                Ok(text)
            }
        }
        "inspect" => {
            let options = Options::parse(action_args, &["--file"], &[], json)?;
            let file = required_path(&options, "--file", json)?;
            let text = read_scene(&file, json)?;
            let document =
                or_core::Scene3dDocument::parse(&text).map_err(|e| scene3d_error(e, json))?;
            let base = file.parent().unwrap_or_else(|| Path::new("."));
            let value: Value = serde_json::from_str(&text).unwrap_or_else(|_| json!({}));
            let objects_values = value
                .get("objects")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let mut objects = Vec::new();
            object_summaries(&objects_values, None, &mut objects);
            let dependencies = or_core::check_scene_dependencies(&document, base);
            let bounds = or_render::scene3d_bounds(&text, Some(base))
                .ok()
                .map(|(min, max)| json!({"min": min, "max": max}));
            let geometry = or_render::scene3d_stats(&text, Some(base)).ok();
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
                        "easing": keyframe.easing,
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
                    "objects_total": document.walk().len(),
                    "camera": {
                        "fov_degrees": document.camera.fov_degrees,
                        "near": document.camera.near,
                        "far": document.camera.far,
                        "projection": document.camera.projection,
                        "ortho_height": document.camera.ortho_height,
                        "keyframes": cameras,
                    },
                    "environment": {
                        "sky_top": document.environment.sky_top,
                        "sun_intensity": document.environment.sun_intensity,
                        "ambient_intensity": document.environment.ambient_intensity,
                    },
                    "bounds": bounds,
                    "geometry": geometry,
                    "objects": objects,
                    "dependency_issues": dependencies,
                })))
            } else {
                let mut out = format!(
                    "3D scene {} — {}×{} @ {} fps, {} ms, {} object(s), camera fov {}°, {} keyframe(s)",
                    document.name,
                    document.width,
                    document.height,
                    document.fps,
                    document.duration_ms,
                    document.walk().len(),
                    document.camera.fov_degrees,
                    document.camera.keyframes.len()
                );
                for object in &objects {
                    out.push_str(&format!(
                        "\n  {} {} at {} scale {}",
                        object.get("id").and_then(Value::as_str).unwrap_or("?"),
                        object.get("kind").and_then(Value::as_str).unwrap_or("?"),
                        object.get("position").cloned().unwrap_or(Value::Null),
                        object.get("scale").cloned().unwrap_or(Value::Null)
                    ));
                }
                if !dependencies.is_empty() {
                    out.push_str(&format!("\ndependency issues: {}", dependencies.len()));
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
                    "--camera",
                    "--target",
                    "--fov",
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
            let camera_override = options
                .optional_text("--camera")
                .map(|raw| parse_vec3(raw, "--camera", json))
                .transpose()?;
            let target_override = options
                .optional_text("--target")
                .map(|raw| parse_vec3(raw, "--target", json))
                .transpose()?;
            let fov_override = options
                .optional_text("--fov")
                .map(|raw| parse_f32(raw, "--fov", json))
                .transpose()?;
            let render_text = if camera_override.is_some()
                || target_override.is_some()
                || fov_override.is_some()
            {
                let mut value: Value = serde_json::from_str(&text).unwrap_or_else(|_| json!({}));
                let fallback = document.camera_at(time_ms);
                let mut keyframe = json!({
                    "at_ms": 0,
                    "position": camera_override.unwrap_or(fallback.position),
                    "target": target_override.unwrap_or(fallback.target),
                    "easing": "linear",
                });
                if let Some(fov) = fov_override {
                    keyframe["fov_degrees"] = json!(fov);
                } else {
                    keyframe["fov_degrees"] = json!(fallback.fov_degrees);
                }
                let camera = ensure_child_object(&mut value, "camera");
                camera
                    .as_object_mut()
                    .unwrap()
                    .insert("keyframes".to_owned(), json!([keyframe]));
                let patched: or_core::Scene3dDocument = serde_json::from_value(value)
                    .map_err(|_| scene3d_error(or_core::Scene3dError::InvalidJson, json))?;
                patched.validate().map_err(|e| scene3d_error(e, json))?;
                serde_json::to_string(&patched)
                    .map_err(|_| scene3d_error(or_core::Scene3dError::InvalidJson, json))?
            } else {
                text
            };
            let elapsed_ms =
                render_png_frame(&render_text, &out, time_ms, width, height, &model_dir, json)?;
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
        "object-add" => {
            let options = Options::parse(
                action_args,
                &[
                    "--file",
                    "--spec",
                    "--parent",
                    "--id",
                    "--kind",
                    "--model",
                    "--role",
                    "--position",
                    "--rotation",
                    "--scale",
                    "--color",
                    "--metallic",
                    "--roughness",
                    "--geometry",
                    "--material",
                    "--repeat-count",
                    "--repeat-step",
                ],
                &[],
                json,
            )?;
            let file = required_path(&options, "--file", json)?;
            let mut object = match options.value("--spec") {
                Some(raw) => read_json_arg(raw, "--spec", json)?,
                None => json!({}),
            };
            apply_object_flags(&mut object, &options, json, true)?;
            if object.get("id").and_then(Value::as_str).is_none() {
                return Err(CliError::usage(
                    json,
                    "object-add needs --id (or an id in --spec)",
                ));
            }
            if object.get("kind").and_then(Value::as_str).is_none() {
                return Err(CliError::usage(
                    json,
                    "object-add needs --kind (or a kind in --spec)",
                ));
            }
            let mut root = load_scene_value(&file, json)?;
            if scene_has_id(
                &root,
                object.get("id").and_then(Value::as_str).unwrap_or(""),
            ) {
                return Err(CliError::usage(
                    json,
                    "an object with that id already exists",
                ));
            }
            add_object_value(
                &mut root,
                object.clone(),
                options.optional_text("--parent"),
                json,
            )?;
            save_scene_value(&file, root, json)?;
            if json {
                Ok(json_string(json!({
                    "file": file.display().to_string(),
                    "added": object,
                })))
            } else {
                Ok(format!(
                    "Added object {} to {}",
                    object.get("id").and_then(Value::as_str).unwrap_or("?"),
                    file.display()
                ))
            }
        }
        "object-update" => {
            let options = Options::parse(
                action_args,
                &[
                    "--file",
                    "--id",
                    "--spec",
                    "--kind",
                    "--model",
                    "--role",
                    "--position",
                    "--rotation",
                    "--scale",
                    "--color",
                    "--metallic",
                    "--roughness",
                    "--geometry",
                    "--material",
                    "--repeat-count",
                    "--repeat-step",
                ],
                &[],
                json,
            )?;
            let file = required_path(&options, "--file", json)?;
            let id = required_name(&options, "--id", json)?;
            let mut root = load_scene_value(&file, json)?;
            let patch = match options.value("--spec") {
                Some(raw) => read_json_arg(raw, "--spec", json)?,
                None => json!({}),
            };
            {
                let objects = root_objects(&mut root);
                let Some(object) = find_object_mut(objects, &id) else {
                    return Err(CliError::usage(
                        json,
                        format!("object '{id}' does not exist"),
                    ));
                };
                merge_json(object, patch);
                apply_object_flags(object, &options, json, false)?;
                if let Some(map) = object.as_object_mut() {
                    map.insert("id".to_owned(), json!(id));
                }
            }
            save_scene_value(&file, root, json)?;
            if json {
                Ok(json_string(json!({
                    "file": file.display().to_string(),
                    "updated": id,
                })))
            } else {
                Ok(format!("Updated object {id} in {}", file.display()))
            }
        }
        "object-remove" => {
            let options = Options::parse(action_args, &["--file", "--id"], &[], json)?;
            let file = required_path(&options, "--file", json)?;
            let id = required_name(&options, "--id", json)?;
            let mut root = load_scene_value(&file, json)?;
            let removed = {
                let objects = root_objects(&mut root);
                remove_object_value(objects, &id)
            };
            if !removed {
                return Err(CliError::usage(
                    json,
                    format!("object '{id}' does not exist"),
                ));
            }
            save_scene_value(&file, root, json)?;
            if json {
                Ok(json_string(json!({
                    "file": file.display().to_string(),
                    "removed": id,
                })))
            } else {
                Ok(format!("Removed object {id} from {}", file.display()))
            }
        }
        "object-list" => {
            let options = Options::parse(action_args, &["--file"], &[], json)?;
            let file = required_path(&options, "--file", json)?;
            let text = read_scene(&file, json)?;
            let document =
                or_core::Scene3dDocument::parse(&text).map_err(|e| scene3d_error(e, json))?;
            let value: Value = serde_json::from_str(&text).unwrap_or_else(|_| json!({}));
            let objects = value
                .get("objects")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let mut summaries = Vec::new();
            object_summaries(&objects, None, &mut summaries);
            if json {
                Ok(json_string(json!({
                    "file": file.display().to_string(),
                    "count": summaries.len(),
                    "objects": summaries,
                })))
            } else {
                let mut out = format!("{} object(s) in {}", document.walk().len(), file.display());
                for object in &summaries {
                    out.push_str(&format!(
                        "\n  {} {} (parent {})",
                        object.get("id").and_then(Value::as_str).unwrap_or("?"),
                        object.get("kind").and_then(Value::as_str).unwrap_or("?"),
                        object.get("parent").and_then(Value::as_str).unwrap_or("-")
                    ));
                }
                Ok(out)
            }
        }
        "material-set" => {
            let options = Options::parse(
                action_args,
                &[
                    "--file",
                    "--id",
                    "--spec",
                    "--color",
                    "--emissive",
                    "--metallic",
                    "--roughness",
                    "--alpha",
                    "--alpha-mode",
                    "--base-color-texture",
                    "--metallic-roughness-texture",
                    "--normal-texture",
                    "--emissive-texture",
                    "--normal-scale",
                    "--uv-scale",
                ],
                &["--double-sided", "--unlit"],
                json,
            )?;
            let file = required_path(&options, "--file", json)?;
            let id = required_name(&options, "--id", json)?;
            let mut root = load_scene_value(&file, json)?;
            {
                let objects = root_objects(&mut root);
                let Some(object) = find_object_mut(objects, &id) else {
                    return Err(CliError::usage(
                        json,
                        format!("object '{id}' does not exist"),
                    ));
                };
                if let Some(raw) = options.value("--spec") {
                    let patch = read_json_arg(raw, "--spec", json)?;
                    merge_json(ensure_child_object(object, "material"), patch);
                }
                let material = ensure_child_object(object, "material");
                let map = material.as_object_mut().unwrap();
                if let Some(color) = options.optional_text("--color") {
                    map.insert(
                        "base_color".to_owned(),
                        json!(parse_vec3(color, "--color", json)?),
                    );
                }
                if let Some(emissive) = options.optional_text("--emissive") {
                    map.insert(
                        "emissive".to_owned(),
                        json!(parse_vec3(emissive, "--emissive", json)?),
                    );
                }
                for (flag, key) in [
                    ("--metallic", "metallic"),
                    ("--roughness", "roughness"),
                    ("--alpha", "alpha"),
                    ("--normal-scale", "normal_scale"),
                ] {
                    if let Some(raw) = options.optional_text(flag) {
                        map.insert(key.to_owned(), json!(parse_f32(raw, flag, json)?));
                    }
                }
                if let Some(mode) = options.optional_text("--alpha-mode") {
                    map.insert("alpha_mode".to_owned(), json!(mode.to_ascii_lowercase()));
                }
                if let Some(raw) = options.optional_text("--uv-scale") {
                    map.insert(
                        "uv_scale".to_owned(),
                        json!(parse_vec2(raw, "--uv-scale", json)?),
                    );
                }
                for (flag, key) in [
                    ("--base-color-texture", "base_color_texture"),
                    ("--metallic-roughness-texture", "metallic_roughness_texture"),
                    ("--normal-texture", "normal_texture"),
                    ("--emissive-texture", "emissive_texture"),
                ] {
                    if let Some(raw) = options.optional_text(flag) {
                        map.insert(key.to_owned(), json!(raw));
                    }
                }
                if options.flag("--double-sided") {
                    map.insert("double_sided".to_owned(), json!(true));
                }
                if options.flag("--unlit") {
                    map.insert("unlit".to_owned(), json!(true));
                }
            }
            save_scene_value(&file, root, json)?;
            if json {
                Ok(json_string(json!({
                    "file": file.display().to_string(),
                    "updated": id,
                })))
            } else {
                Ok(format!("Updated material of {id} in {}", file.display()))
            }
        }
        "animation-set" => {
            let options = Options::parse(
                action_args,
                &["--file", "--id", "--keyframes"],
                &["--clear"],
                json,
            )?;
            let file = required_path(&options, "--file", json)?;
            let id = required_name(&options, "--id", json)?;
            let mut root = load_scene_value(&file, json)?;
            let keyframes = if options.flag("--clear") {
                None
            } else {
                let raw = options.value("--keyframes").ok_or_else(|| {
                    CliError::usage(json, "animation-set needs --keyframes or --clear")
                })?;
                let value = read_json_arg(raw, "--keyframes", json)?;
                let animation = match value {
                    Value::Array(keys) => json!({"keyframes": keys}),
                    Value::Object(map) if map.get("keyframes").is_some_and(Value::is_array) => {
                        Value::Object(map)
                    }
                    _ => {
                        return Err(CliError::usage(
                            json,
                            "--keyframes must be a keyframe array or {\"keyframes\": [...]}",
                        ));
                    }
                };
                Some(animation)
            };
            let count = keyframes
                .as_ref()
                .and_then(|animation| animation.get("keyframes"))
                .and_then(Value::as_array)
                .map(Vec::len)
                .unwrap_or(0);
            {
                let objects = root_objects(&mut root);
                let Some(object) = find_object_mut(objects, &id) else {
                    return Err(CliError::usage(
                        json,
                        format!("object '{id}' does not exist"),
                    ));
                };
                match keyframes {
                    Some(animation) => {
                        ensure_object(object).insert("animation".to_owned(), animation);
                    }
                    None => {
                        if let Some(map) = object.as_object_mut() {
                            map.remove("animation");
                        }
                    }
                }
            }
            save_scene_value(&file, root, json)?;
            if json {
                Ok(json_string(json!({
                    "file": file.display().to_string(),
                    "updated": id,
                    "keyframes": count,
                })))
            } else {
                Ok(format!(
                    "Set {count} animation keyframe(s) on {id} in {}",
                    file.display()
                ))
            }
        }
        "environment-set" => {
            let options = Options::parse(
                action_args,
                &["--file", "--spec", "--keyframes"],
                &["--clear-keyframes"],
                json,
            )?;
            let file = required_path(&options, "--file", json)?;
            let mut root = load_scene_value(&file, json)?;
            {
                let environment = ensure_child_object(&mut root, "environment");
                if let Some(raw) = options.value("--spec") {
                    let patch = read_json_arg(raw, "--spec", json)?;
                    merge_json(environment, patch);
                }
                if options.flag("--clear-keyframes") {
                    if let Some(map) = environment.as_object_mut() {
                        map.remove("keyframes");
                    }
                } else if let Some(raw) = options.value("--keyframes") {
                    let value = read_json_arg(raw, "--keyframes", json)?;
                    let keys = match value {
                        Value::Array(keys) => Value::Array(keys),
                        Value::Object(mut map)
                            if map.get("keyframes").is_some_and(Value::is_array) =>
                        {
                            map.remove("keyframes").unwrap_or(Value::Array(Vec::new()))
                        }
                        _ => {
                            return Err(CliError::usage(
                                json,
                                "--keyframes must be a keyframe array or {\"keyframes\": [...]}",
                            ));
                        }
                    };
                    ensure_object(environment).insert("keyframes".to_owned(), keys);
                }
            }
            let document = save_scene_value(&file, root, json)?;
            if json {
                Ok(json_string(json!({
                    "file": file.display().to_string(),
                    "updated": "environment",
                    "keyframes": document.environment.keyframes.len(),
                })))
            } else {
                Ok(format!(
                    "Updated environment ({} keyframe(s)) in {}",
                    document.environment.keyframes.len(),
                    file.display()
                ))
            }
        }
        "camera-set" => {
            let options = Options::parse(
                action_args,
                &[
                    "--file",
                    "--spec",
                    "--fov",
                    "--near",
                    "--far",
                    "--projection",
                    "--ortho-height",
                    "--position",
                    "--target",
                    "--at-ms",
                    "--easing",
                ],
                &[],
                json,
            )?;
            let file = required_path(&options, "--file", json)?;
            let mut root = load_scene_value(&file, json)?;
            {
                let camera = ensure_child_object(&mut root, "camera");
                if let Some(raw) = options.value("--spec") {
                    let patch = read_json_arg(raw, "--spec", json)?;
                    merge_json(camera, patch);
                }
                let map = camera.as_object_mut().unwrap();
                if let Some(raw) = options.optional_text("--fov") {
                    map.insert(
                        "fov_degrees".to_owned(),
                        json!(parse_f32(raw, "--fov", json)?),
                    );
                }
                if let Some(raw) = options.optional_text("--near") {
                    map.insert("near".to_owned(), json!(parse_f32(raw, "--near", json)?));
                }
                if let Some(raw) = options.optional_text("--far") {
                    map.insert("far".to_owned(), json!(parse_f32(raw, "--far", json)?));
                }
                if let Some(raw) = options.optional_text("--ortho-height") {
                    map.insert(
                        "ortho_height".to_owned(),
                        json!(parse_f32(raw, "--ortho-height", json)?),
                    );
                }
                if let Some(raw) = options.optional_text("--projection") {
                    map.insert("projection".to_owned(), json!(raw.to_ascii_lowercase()));
                }
                if options.value("--position").is_some()
                    || options.value("--target").is_some()
                    || options.value("--at-ms").is_some()
                {
                    let existing = map
                        .get("keyframes")
                        .and_then(Value::as_array)
                        .and_then(|keys| keys.first())
                        .cloned()
                        .unwrap_or_else(|| {
                            json!({
                                "at_ms": 0,
                                "position": [0.0, 2.0, 6.0],
                                "target": [0.0, 0.0, 0.0],
                            })
                        });
                    let position = options
                        .optional_text("--position")
                        .map(|raw| parse_vec3(raw, "--position", json))
                        .transpose()?
                        .unwrap_or_else(|| {
                            existing
                                .get("position")
                                .and_then(|v| serde_json::from_value(v.clone()).ok())
                                .unwrap_or([0.0, 2.0, 6.0])
                        });
                    let target = options
                        .optional_text("--target")
                        .map(|raw| parse_vec3(raw, "--target", json))
                        .transpose()?
                        .unwrap_or_else(|| {
                            existing
                                .get("target")
                                .and_then(|v| serde_json::from_value(v.clone()).ok())
                                .unwrap_or([0.0, 0.0, 0.0])
                        });
                    let at_ms = options
                        .optional_text("--at-ms")
                        .map(|raw| {
                            raw.parse::<u64>()
                                .map_err(|_| CliError::usage(json, "--at-ms must be an integer"))
                        })
                        .transpose()?
                        .unwrap_or(0);
                    let easing = options
                        .optional_text("--easing")
                        .map(|raw| raw.to_ascii_lowercase())
                        .unwrap_or_else(|| "linear".to_owned());
                    let fov = map.get("fov_degrees").cloned();
                    let mut keyframe = json!({
                        "at_ms": at_ms,
                        "position": position,
                        "target": target,
                        "easing": easing,
                    });
                    if let Some(fov) = fov {
                        keyframe["fov_degrees"] = fov;
                    }
                    map.insert("keyframes".to_owned(), json!([keyframe]));
                }
            }
            save_scene_value(&file, root, json)?;
            if json {
                Ok(json_string(json!({
                    "file": file.display().to_string(),
                    "updated": "camera",
                })))
            } else {
                Ok(format!("Updated camera in {}", file.display()))
            }
        }
        "import" => {
            let options = Options::parse(
                action_args,
                &[
                    "--file",
                    "--model",
                    "--url",
                    "--asset",
                    "--id",
                    "--parent",
                    "--position",
                    "--rotation",
                    "--scale",
                    "--material",
                    "--scene-index",
                    "--author",
                    "--license",
                    "--source-url",
                    "--attribution",
                ],
                &[],
                json,
            )?;
            let file = required_path(&options, "--file", json)?;
            let position = options
                .optional_text("--position")
                .map(|raw| parse_vec3(raw, "--position", json))
                .transpose()?
                .unwrap_or([0.0, 0.0, 0.0]);
            let rotation = options
                .optional_text("--rotation")
                .map(|raw| parse_vec3(raw, "--rotation", json))
                .transpose()?
                .unwrap_or([0.0, 0.0, 0.0]);
            let scale = options
                .optional_text("--scale")
                .map(|raw| parse_scale(raw, "--scale", json))
                .transpose()?
                .unwrap_or([1.0, 1.0, 1.0]);
            let mut source_metadata = serde_json::Map::new();
            let (source, cleanup) = if let Some(asset_name) = options.optional_text("--asset") {
                let store = or_core::UserAssetStore::at(or_core::user_asset_root());
                let Some(asset) = store.get(asset_name) else {
                    return Err(CliError::usage(
                        json,
                        format!("model asset '{asset_name}' is not in the asset library"),
                    ));
                };
                if !matches!(asset.kind, or_core::AssetKind::Model) {
                    return Err(CliError::usage(
                        json,
                        format!("asset '{asset_name}' is not a model"),
                    ));
                }
                let Some(bytes) = store.bytes_of(&asset) else {
                    return Err(CliError::new(
                        4,
                        json,
                        "scene3d",
                        "MODEL_INVALID",
                        format!("asset '{asset_name}' bytes are unreadable"),
                    ));
                };
                let directory =
                    std::env::temp_dir().join(format!("or-3d-asset-{}", std::process::id()));
                std::fs::create_dir_all(&directory)
                    .map_err(|error| CliError::io_at(error, &directory, json))?;
                let target = directory.join(&asset.file);
                std::fs::write(&target, bytes)
                    .map_err(|error| CliError::io_at(error, &target, json))?;
                source_metadata.insert("asset_library_id".to_owned(), json!(asset.name));
                if !asset.author.is_empty() {
                    source_metadata.insert("author".to_owned(), json!(asset.author));
                }
                if !asset.origin.is_empty() {
                    source_metadata.insert("url".to_owned(), json!(asset.origin));
                }
                if !asset.attribution.is_empty() {
                    source_metadata.insert("attribution".to_owned(), json!(asset.attribution));
                }
                if let Ok(licence) = serde_json::to_string(&asset.licence) {
                    source_metadata.insert("license".to_owned(), json!(licence));
                }
                (target, Some(directory))
            } else {
                fetch_model_source(&options, json)?
            };
            for (flag, key) in [
                ("--author", "author"),
                ("--license", "license"),
                ("--source-url", "url"),
                ("--attribution", "attribution"),
            ] {
                if let Some(value) = options.optional_text(flag) {
                    source_metadata.insert(key.to_owned(), json!(value));
                }
            }
            let inspection = or_render::inspect_scene3d_model(&source)
                .map_err(|error| CliError::new(4, json, "scene3d", "MODEL_INVALID", error))?;
            let scene_dir = file
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| Path::new(".").to_path_buf());
            let relative = or_core::import_model_into_scene(&source, &scene_dir)
                .map_err(|error| scene3d_error(error, json));
            let relative = match relative {
                Ok(relative) => relative,
                Err(error) => {
                    if let Some(directory) = &cleanup {
                        let _ = std::fs::remove_dir_all(directory);
                    }
                    return Err(error);
                }
            };
            if let Some(directory) = &cleanup {
                let _ = std::fs::remove_dir_all(directory);
            }
            let mut root = load_scene_value(&file, json)?;
            let id = options
                .optional_text("--id")
                .map(str::to_owned)
                .unwrap_or_else(|| derive_object_id(&root, &relative));
            if scene_has_id(&root, &id) {
                return Err(CliError::usage(
                    json,
                    format!("an object with id '{id}' already exists; pass --id"),
                ));
            }
            let mut object = json!({
                "id": id,
                "kind": "model",
                "model": relative,
                "transform": {
                    "position": position,
                    "rotation": rotation,
                    "scale": scale,
                },
            });
            if let Some(raw) = options.optional_text("--scene-index") {
                let index: f32 = raw
                    .parse()
                    .map_err(|_| CliError::usage(json, "--scene-index must be a number"))?;
                object["params"] = json!({"scene": index});
            }
            if let Some(raw) = options.value("--material") {
                object["material"] = read_json_arg(raw, "--material", json)?;
            }
            if !source_metadata.is_empty() {
                object["source"] = Value::Object(source_metadata);
            }
            add_object_value(
                &mut root,
                object.clone(),
                options.optional_text("--parent"),
                json,
            )?;
            save_scene_value(&file, root, json)?;
            if json {
                Ok(json_string(json!({
                    "file": file.display().to_string(),
                    "added": object,
                    "model": inspection,
                })))
            } else {
                Ok(format!(
                    "Imported {} as object {} in {}",
                    relative,
                    id,
                    file.display()
                ))
            }
        }
        "inspect-model" => {
            let options = Options::parse(action_args, &["--model"], &[], json)?;
            let model = required_path(&options, "--model", json)?;
            let info = or_render::inspect_scene3d_model(&model)
                .map_err(|error| CliError::new(4, json, "scene3d", "MODEL_INVALID", error))?;
            if json {
                Ok(json_string(info))
            } else {
                let mut out = format!(
                    "{}: {} mesh(es), {} vertices, {} triangles, animated={}",
                    model.display(),
                    info.get("meshes").and_then(Value::as_u64).unwrap_or(0),
                    info.get("vertices").and_then(Value::as_u64).unwrap_or(0),
                    info.get("triangles").and_then(Value::as_u64).unwrap_or(0),
                    info.get("animated")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                );
                if let Some(warnings) = info.get("warnings").and_then(Value::as_array) {
                    for warning in warnings {
                        if let Some(text) = warning.as_str() {
                            out.push_str(&format!("\n  warning: {text}"));
                        }
                    }
                }
                Ok(out)
            }
        }
        "render-views" => {
            let options = Options::parse(
                action_args,
                &[
                    "--file",
                    "--out-dir",
                    "--views",
                    "--time-ms",
                    "--width",
                    "--height",
                ],
                &[],
                json,
            )?;
            let file = required_path(&options, "--file", json)?;
            let out_dir = required_path(&options, "--out-dir", json)?;
            let text = read_scene(&file, json)?;
            let document =
                or_core::Scene3dDocument::parse(&text).map_err(|e| scene3d_error(e, json))?;
            let base_dir = file
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| Path::new(".").to_path_buf());
            if let Some(error) = renderer_available_message(json) {
                return Err(error);
            }
            let (min, max) = or_render::scene3d_bounds(&text, Some(&base_dir))
                .map_err(|error| CliError::new(4, json, "scene3d", "RENDER_FAILED", error))?;
            let center = [
                (min[0] + max[0]) * 0.5,
                (min[1] + max[1]) * 0.5,
                (min[2] + max[2]) * 0.5,
            ];
            let size = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
            let radius =
                ((size[0] * size[0] + size[1] * size[1] + size[2] * size[2]).sqrt() * 0.5).max(0.5);
            let fov = document.camera.fov_degrees;
            let distance = (radius / (fov.to_radians() * 0.5).tan()).max(radius * 1.6) * 1.15;
            let views: Vec<String> = options
                .optional_text("--views")
                .unwrap_or("front,side,top,iso")
                .split(',')
                .map(|view| view.trim().to_ascii_lowercase())
                .filter(|view| !view.is_empty())
                .collect();
            let time_ms = options
                .optional_text("--time-ms")
                .map(|raw| {
                    raw.parse::<f64>()
                        .map_err(|_| CliError::usage(json, "--time-ms must be a number"))
                })
                .transpose()?
                .unwrap_or(0.0);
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
            std::fs::create_dir_all(&out_dir)
                .map_err(|error| CliError::io_at(error, &out_dir, json))?;
            let mut outputs = Vec::new();
            for view in views {
                let offset = match view.as_str() {
                    "front" => [0.0, 0.0, distance],
                    "back" => [0.0, 0.0, -distance],
                    "right" => [distance, 0.0, 0.0],
                    "left" => [-distance, 0.0, 0.0],
                    "top" => [0.0, distance, distance * 0.001],
                    "bottom" => [0.0, -distance, distance * 0.001],
                    "iso" => [distance * 0.75, distance * 0.65, distance * 0.75],
                    other => {
                        return Err(CliError::usage(
                            json,
                            format!(
                                "unknown view '{other}'; expected front, back, left, right, top, bottom or iso"
                            ),
                        ));
                    }
                };
                let mut value: Value = serde_json::from_str(&text).unwrap_or_else(|_| json!({}));
                let keyframe = json!({
                    "at_ms": 0,
                    "position": [center[0] + offset[0], center[1] + offset[1], center[2] + offset[2]],
                    "target": center,
                    "fov_degrees": fov,
                    "easing": "linear",
                });
                let camera = ensure_child_object(&mut value, "camera");
                camera
                    .as_object_mut()
                    .unwrap()
                    .insert("keyframes".to_owned(), json!([keyframe]));
                let patched: or_core::Scene3dDocument = serde_json::from_value(value)
                    .map_err(|_| scene3d_error(or_core::Scene3dError::InvalidJson, json))?;
                patched.validate().map_err(|e| scene3d_error(e, json))?;
                let out = out_dir.join(format!("view-{view}.png"));
                let patched_text = serde_json::to_string(&patched)
                    .map_err(|_| scene3d_error(or_core::Scene3dError::InvalidJson, json))?;
                let render_ms =
                    render_png_frame(&patched_text, &out, time_ms, width, height, &base_dir, json)?;
                outputs.push(json!({
                    "view": view,
                    "output": out.display().to_string(),
                    "render_ms": render_ms,
                }));
            }
            if json {
                Ok(json_string(json!({
                    "file": file.display().to_string(),
                    "width": width,
                    "height": height,
                    "bounds": {"min": min, "max": max},
                    "views": outputs,
                })))
            } else {
                let lines: Vec<String> = outputs
                    .iter()
                    .map(|entry| {
                        format!(
                            "{} -> {}",
                            entry.get("view").and_then(Value::as_str).unwrap_or("?"),
                            entry.get("output").and_then(Value::as_str).unwrap_or("?")
                        )
                    })
                    .collect();
                Ok(format!(
                    "Rendered {} view(s):\n{}",
                    outputs.len(),
                    lines.join("\n")
                ))
            }
        }
        "manifest-validate" => {
            let options = Options::parse(action_args, &["--file", "--manifest"], &[], json)?;
            let file = required_path(&options, "--file", json)?;
            let manifest_file = required_path(&options, "--manifest", json)?;
            let scene_text = read_scene(&file, json)?;
            let manifest_text = read_scene(&manifest_file, json)?;
            let base = file.parent().unwrap_or_else(|| Path::new("."));
            let report =
                or_render::validate_scene3d_manifest(&scene_text, &manifest_text, Some(base))
                    .map_err(|error| {
                        CliError::new(4, json, "scene3d", "MANIFEST_INVALID", error)
                    })?;
            if json {
                Ok(json_string(
                    serde_json::to_value(&report).unwrap_or(Value::Null),
                ))
            } else {
                let mut out = format!(
                    "component manifest {}: {} ({})",
                    if report.ok { "PASS" } else { "FAIL" },
                    report.subject,
                    report.format
                );
                for requirement in &report.requirements {
                    out.push_str(&format!(
                        "\n  {} — {} match(es){}",
                        requirement.id,
                        requirement.count,
                        if requirement.satisfied {
                            ""
                        } else {
                            " [unsatisfied]"
                        }
                    ));
                    for issue in &requirement.issues {
                        out.push_str(&format!(
                            "\n    {} {}: {}",
                            issue.severity, issue.code, issue.message
                        ));
                    }
                }
                if !report.unmatched_objects.is_empty() {
                    out.push_str(&format!(
                        "\nunmatched objects: {}",
                        report.unmatched_objects.join(", ")
                    ));
                }
                Ok(out)
            }
        }
        "diff" => {
            let options = Options::parse(action_args, &["--before", "--after"], &[], json)?;
            let before_path = required_path(&options, "--before", json)?;
            let after_path = required_path(&options, "--after", json)?;
            let before_text = read_scene(&before_path, json)?;
            let after_text = read_scene(&after_path, json)?;
            let before_doc = or_core::Scene3dDocument::parse(&before_text)
                .map_err(|error| scene3d_error(error, json))?;
            let after_doc = or_core::Scene3dDocument::parse(&after_text)
                .map_err(|error| scene3d_error(error, json))?;
            let mut report = scene_diff_report(&before_doc, &after_doc);
            report["before_file"] = json!(before_path.display().to_string());
            report["after_file"] = json!(after_path.display().to_string());
            if json {
                Ok(json_string(report))
            } else {
                let ok = report.get("ok").and_then(Value::as_bool).unwrap_or(false);
                let mut out = format!("scene diff: {}", if ok { "unchanged" } else { "changed" });
                for key in ["added", "removed"] {
                    if let Some(values) = report.get(key).and_then(Value::as_array)
                        && !values.is_empty()
                    {
                        let ids: Vec<&str> = values.iter().filter_map(Value::as_str).collect();
                        out.push_str(&format!("\n  {key}: {}", ids.join(", ")));
                    }
                }
                if let Some(changed) = report.get("changed").and_then(Value::as_array) {
                    for entry in changed {
                        out.push_str(&format!(
                            "\n  changed {}: {}",
                            entry.get("id").and_then(Value::as_str).unwrap_or("?"),
                            entry
                                .get("fields")
                                .and_then(Value::as_array)
                                .map(|fields| fields
                                    .iter()
                                    .filter_map(Value::as_str)
                                    .collect::<Vec<_>>()
                                    .join(", "))
                                .unwrap_or_default()
                        ));
                    }
                }
                if let Some(reparented) = report.get("reparented").and_then(Value::as_array) {
                    for entry in reparented {
                        out.push_str(&format!(
                            "\n  reparented {}",
                            entry.get("id").and_then(Value::as_str).unwrap_or("?")
                        ));
                    }
                }
                if let Some(scene) = report.get("scene").and_then(Value::as_object)
                    && !scene.is_empty()
                {
                    out.push_str(&format!(
                        "\n  scene fields changed: {}",
                        scene.keys().cloned().collect::<Vec<_>>().join(", ")
                    ));
                }
                Ok(out)
            }
        }
        "shot-add" => run_shot_add(action_args, false, json),
        "shot-update" => run_shot_add(action_args, true, json),
        "shot-list" => run_shot_list(action_args, json),
        "preview-sheet" => run_preview_sheet(action_args, json),
        "review" => run_scene_review(action_args, json),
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

fn parse_u64_value(raw: &str, flag: &str, json: bool) -> Result<u64, CliError> {
    raw.trim()
        .parse::<u64>()
        .map_err(|_| CliError::usage(json, format!("{flag} must be a non-negative integer")))
}

fn optional_scene_ms(
    options: &Options,
    ms_flag: &str,
    seconds_flag: &str,
    json: bool,
) -> Result<Option<u64>, CliError> {
    if let Some(raw) = options.optional_text(ms_flag) {
        return parse_u64_value(raw, ms_flag, json).map(Some);
    }
    if let Some(raw) = options.optional_text(seconds_flag) {
        let seconds = parse_f32(raw, seconds_flag, json)?;
        if !seconds.is_finite() || seconds < 0.0 {
            return Err(CliError::usage(
                json,
                format!("{seconds_flag} must be a non-negative number of seconds"),
            ));
        }
        return Ok(Some((seconds * 1000.0).round() as u64));
    }
    Ok(None)
}

fn optional_vec3_flag(
    options: &Options,
    flag: &str,
    json: bool,
) -> Result<Option<[f32; 3]>, CliError> {
    options
        .optional_text(flag)
        .map(|raw| parse_vec3(raw, flag, json))
        .transpose()
}

fn optional_f32_flag(options: &Options, flag: &str, json: bool) -> Result<Option<f32>, CliError> {
    options
        .optional_text(flag)
        .map(|raw| parse_f32(raw, flag, json))
        .transpose()
}

fn shot_key(camera: &or_core::CameraPose) -> Value {
    json!({
        "position": camera.position,
        "target": camera.target,
        "fov_degrees": camera.fov_degrees,
    })
}

fn shot_camera_json(metrics: &or_core::ShotCameraMetrics) -> Value {
    json!({
        "start": shot_key(&metrics.start),
        "middle": shot_key(&metrics.middle),
        "end": shot_key(&metrics.end),
        "position_path_m": metrics.position_path,
        "target_path_m": metrics.target_path,
        "fov_min": metrics.fov_min,
        "fov_max": metrics.fov_max,
    })
}

fn shot_entry_json(
    document: &or_core::Scene3dDocument,
    shot: &or_core::SceneShot,
    previous_end: Option<u64>,
) -> Value {
    let metrics = or_core::shot_camera_metrics(document, shot);
    let cut_from_previous = previous_end.is_some_and(|end| end == shot.start_ms);
    let camera_jump = if cut_from_previous {
        let before = document.camera_at((shot.start_ms as f64 - 1.0).max(0.0));
        let after = document.camera_at(shot.start_ms as f64);
        let delta = [
            after.position[0] - before.position[0],
            after.position[1] - before.position[1],
            after.position[2] - before.position[2],
        ];
        (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt()
    } else {
        0.0
    };
    json!({
        "id": shot.id,
        "title": shot.title,
        "start_ms": shot.start_ms,
        "end_ms": shot.end_ms,
        "duration_ms": shot.end_ms - shot.start_ms,
        "purpose": shot.purpose,
        "description": shot.description,
        "camera_motion": shot.camera_motion,
        "focus": shot.focus,
        "camera": shot_camera_json(&metrics),
        "cut_from_previous": cut_from_previous,
        "camera_jump_from_previous_m": camera_jump,
    })
}

fn run_shot_add(args: &[OsString], replace: bool, json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &[
            "--file",
            "--id",
            "--title",
            "--purpose",
            "--description",
            "--start-ms",
            "--start",
            "--end-ms",
            "--end",
            "--move",
            "--subject",
            "--space",
            "--offset",
            "--offset-end",
            "--target-offset",
            "--radius",
            "--height",
            "--angle-start",
            "--angle-end",
            "--position",
            "--target-height-start",
            "--target-height-end",
            "--fov",
            "--sample-ms",
            "--focus",
            "--brief",
        ],
        &[],
        json,
    )?;
    let file = required_path(&options, "--file", json)?;
    let text = read_scene(&file, json)?;
    let mut document =
        or_core::Scene3dDocument::parse(&text).map_err(|error| scene3d_error(error, json))?;
    let id = required_name(&options, "--id", json)?;
    let title = options
        .optional_text("--title")
        .map(str::to_owned)
        .unwrap_or_else(|| id.clone());
    let purpose = required_name(&options, "--purpose", json)?;
    let start_ms = optional_scene_ms(&options, "--start-ms", "--start", json)?
        .ok_or_else(|| CliError::usage(json, "--start-ms (or --start SECONDS) is required"))?;
    let end_ms = optional_scene_ms(&options, "--end-ms", "--end", json)?
        .ok_or_else(|| CliError::usage(json, "--end-ms (or --end SECONDS) is required"))?;
    let move_raw = required_name(&options, "--move", json)?;
    let move_kind = or_core::ShotMove::parse(&move_raw).ok_or_else(|| {
        CliError::usage(
            json,
            "--move must be static, tracking, dolly, orbit, crane, pan, tilt, close_up or wide",
        )
    })?;
    let subject = required_name(&options, "--subject", json)?;
    let space = match options.optional_text("--space") {
        Some(raw) => or_core::OffsetSpace::parse(raw)
            .ok_or_else(|| CliError::usage(json, "--space must be subject or world"))?,
        None => or_core::OffsetSpace::Subject,
    };
    let offset = optional_vec3_flag(&options, "--offset", json)?.unwrap_or(match move_kind {
        or_core::ShotMove::CloseUp => [1.0, 0.4, 2.4],
        or_core::ShotMove::Wide | or_core::ShotMove::Static => [6.0, 4.0, 9.0],
        or_core::ShotMove::Tracking => [0.0, 1.6, -7.0],
        or_core::ShotMove::Dolly
        | or_core::ShotMove::Crane
        | or_core::ShotMove::Pan
        | or_core::ShotMove::Tilt
        | or_core::ShotMove::Orbit => [0.0, 2.0, 8.0],
    });
    let offset_end = optional_vec3_flag(&options, "--offset-end", json)?;
    let target_offset =
        optional_vec3_flag(&options, "--target-offset", json)?.unwrap_or([0.0, 0.8, 0.0]);
    let orbit_radius = optional_f32_flag(&options, "--radius", json)?.unwrap_or(8.0);
    let orbit_height = optional_f32_flag(&options, "--height", json)?.unwrap_or(3.0);
    let orbit_start_degrees = optional_f32_flag(&options, "--angle-start", json)?.unwrap_or(0.0);
    let orbit_end_degrees = optional_f32_flag(&options, "--angle-end", json)?.unwrap_or(90.0);
    let position = optional_vec3_flag(&options, "--position", json)?;
    let target_height_start = optional_f32_flag(&options, "--target-height-start", json)?;
    let target_height_end = optional_f32_flag(&options, "--target-height-end", json)?;
    let fov_degrees = optional_f32_flag(&options, "--fov", json)?.or(match move_kind {
        or_core::ShotMove::CloseUp => Some(30.0),
        or_core::ShotMove::Wide => Some(55.0),
        _ => None,
    });
    let sample_ms = match options.optional_text("--sample-ms") {
        Some(raw) => parse_u64_value(raw, "--sample-ms", json)?,
        None => 200,
    };
    let focus: Vec<String> = options
        .optional_text("--focus")
        .map(|raw| {
            raw.split(',')
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let description = options.optional_text("--description").map(str::to_owned);
    if let Some(brief) = options.optional_text("--brief") {
        document.brief = Some(brief.to_owned());
    }
    let shot = or_core::SceneShot {
        id,
        title,
        start_ms,
        end_ms,
        purpose,
        description,
        camera_motion: None,
        focus,
    };
    let direction = or_core::ShotDirection {
        shot,
        move_kind,
        subject,
        space,
        offset,
        offset_end,
        target_offset,
        orbit_radius,
        orbit_height,
        orbit_start_degrees,
        orbit_end_degrees,
        position,
        target_height_start,
        target_height_end,
        fov_degrees,
        sample_ms,
    };
    let result = if replace {
        or_core::update_shot_direction(&mut document, &direction)
    } else {
        or_core::add_shot_direction(&mut document, &direction)
    };
    let report = result.map_err(|error| match error {
        or_core::DirectionError::Scene(error) => scene3d_error(error, json),
        other => CliError::new(4, json, "scene3d", "INVALID_DIRECTION", other.to_string()),
    })?;
    std::fs::write(&file, document.to_json_compact())
        .map_err(|error| CliError::io_at(error, &file, json))?;
    let metrics = document
        .shots
        .iter()
        .find(|shot| shot.id == report.shot_id)
        .map(|shot| or_core::shot_camera_metrics(&document, shot));
    if json {
        let key = if replace { "updated" } else { "added" };
        let mut value = json!({
            "file": file.display().to_string(),
            "camera": metrics.as_ref().map(shot_camera_json),
        });
        value[key] = json!(report);
        Ok(json_string(value))
    } else {
        Ok(format!(
            "{} shot `{}` ({}–{} ms, {}, {} keyframes); {} total shot(s)",
            if replace { "Updated" } else { "Directed" },
            report.shot_id,
            report.start_ms,
            report.end_ms,
            report.move_kind,
            report.keyframes,
            document.shots.len()
        ))
    }
}

fn run_shot_list(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--file"], &[], json)?;
    let file = required_path(&options, "--file", json)?;
    let text = read_scene(&file, json)?;
    let document =
        or_core::Scene3dDocument::parse(&text).map_err(|error| scene3d_error(error, json))?;
    let declared = !document.shots.is_empty();
    let shots = or_core::effective_shots(&document);
    let mut entries = Vec::new();
    let mut previous_end = None;
    let mut gaps = Vec::new();
    for shot in &shots {
        if let Some(end) = previous_end
            && shot.start_ms > end
        {
            gaps.push(json!({"from_ms": end, "to_ms": shot.start_ms}));
        }
        entries.push(shot_entry_json(&document, shot, previous_end));
        previous_end = Some(shot.end_ms);
    }
    if shots.first().is_some_and(|shot| shot.start_ms > 0) {
        gaps.insert(
            0,
            json!({"from_ms": 0, "to_ms": shots.first().map(|shot| shot.start_ms).unwrap_or(0)}),
        );
    }
    if shots
        .last()
        .is_some_and(|shot| shot.end_ms < document.duration_ms)
    {
        gaps.push(json!({
            "from_ms": shots.last().map(|shot| shot.end_ms).unwrap_or(0),
            "to_ms": document.duration_ms
        }));
    }
    let report = json!({
        "file": file.display().to_string(),
        "scene": document.name,
        "duration_ms": document.duration_ms,
        "shots_declared": declared,
        "shots": entries,
        "gaps": gaps,
        "cuts": or_core::camera_cut_times(&document),
    });
    if json {
        Ok(json_string(report))
    } else {
        let mut out = format!(
            "{} — {} shot(s){}",
            document.name,
            shots.len(),
            if declared {
                ""
            } else {
                " (derived from camera cuts)"
            }
        );
        for (index, entry) in report["shots"].as_array().into_iter().flatten().enumerate() {
            out.push_str(&format!(
                "\n  {:02} {} [{}–{} ms] {} · {}",
                index + 1,
                entry["id"].as_str().unwrap_or("?"),
                entry["start_ms"],
                entry["end_ms"],
                entry["title"].as_str().unwrap_or(""),
                entry["camera_motion"].as_str().unwrap_or("custom")
            ));
        }
        for gap in &gaps {
            out.push_str(&format!("\n  gap: {}–{} ms", gap["from_ms"], gap["to_ms"]));
        }
        Ok(out)
    }
}

fn safe_file_part(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "shot".to_owned()
    } else {
        cleaned
    }
}

fn run_preview_sheet(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &[
            "--file",
            "--out-dir",
            "--shot",
            "--width",
            "--height",
            "--samples",
            "--columns",
            "--model-dir",
        ],
        &[],
        json,
    )?;
    let file = required_path(&options, "--file", json)?;
    let out_dir = required_path(&options, "--out-dir", json)?;
    let text = read_scene(&file, json)?;
    let document =
        or_core::Scene3dDocument::parse(&text).map_err(|error| scene3d_error(error, json))?;
    let width = options
        .value("--width")
        .map(|value| parse_u32(value, "--width", json))
        .transpose()?
        .unwrap_or(480);
    let height = options
        .value("--height")
        .map(|value| parse_u32(value, "--height", json))
        .transpose()?
        .unwrap_or(270);
    if width == 0 || height == 0 || width > 3840 || height > 2160 {
        return Err(CliError::usage(
            json,
            "preview-sheet width/height must be between 1 and 3840×2160",
        ));
    }
    let samples = match options.optional_text("--samples") {
        Some(raw) => parse_u64_value(raw, "--samples", json)?,
        None => 1,
    };
    if !matches!(samples, 1 | 3) {
        return Err(CliError::usage(json, "--samples must be 1 or 3"));
    }
    let shots = or_core::effective_shots(&document);
    let selected: Vec<(usize, or_core::SceneShot)> =
        if let Some(id) = options.optional_text("--shot") {
            shots
                .iter()
                .enumerate()
                .filter(|(_, shot)| shot.id == id)
                .map(|(index, shot)| (index, shot.clone()))
                .collect()
        } else {
            shots
                .iter()
                .enumerate()
                .map(|(index, shot)| (index, shot.clone()))
                .collect()
        };
    if selected.is_empty() {
        return Err(CliError::usage(
            json,
            options
                .optional_text("--shot")
                .map(|id| format!("no shot with id `{id}`"))
                .unwrap_or_else(|| "the scene has no shots".to_owned()),
        ));
    }
    let model_dir = options
        .optional_path("--model-dir")
        .or_else(|| file.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    std::fs::create_dir_all(&out_dir).map_err(|error| CliError::io_at(error, &out_dir, json))?;
    let started = Instant::now();
    let renderer = or_render::RenderDevice::shared()
        .map_err(|message| CliError::new(4, json, "scene3d", "RENDER_UNAVAILABLE", message))?;
    let mut frames: Vec<Vec<u8>> = Vec::new();
    let mut labels: Vec<String> = Vec::new();
    let mut frame_entries: Vec<Value> = Vec::new();
    for (index, shot) in &selected {
        let span = shot.end_ms.saturating_sub(shot.start_ms);
        let inset = (span / 50).max(1);
        let times: Vec<(u64, &str)> = match samples {
            1 => vec![(shot.start_ms + span / 2, "mid")],
            _ => vec![
                (shot.start_ms + inset.min(span / 4), "start"),
                (shot.start_ms + span / 2, "mid"),
                (shot.end_ms.saturating_sub(inset.min(span / 4)), "end"),
            ],
        };
        for (time_ms, label) in times {
            let frame_started = Instant::now();
            let pixels = renderer
                .render_scene3d(
                    &text,
                    time_ms as f64 / 1000.0,
                    width,
                    height,
                    Some(&model_dir),
                )
                .map_err(|error| {
                    CliError::new(4, json, "scene3d", "RENDER_FAILED", error.to_string())
                })?;
            let png = or_render::encode_png(width, height, &pixels).map_err(|error| {
                CliError::new(4, json, "scene3d", "PNG_FAILED", format!("{error:?}"))
            })?;
            let filename = format!(
                "{:02}_{}_{}.png",
                index + 1,
                safe_file_part(&shot.id),
                label
            );
            let path = out_dir.join(filename);
            std::fs::write(&path, &png).map_err(|error| CliError::io_at(error, &path, json))?;
            let sheet_label = format!("{} {} {}MS", shot.id, label, time_ms);
            frames.push(png);
            labels.push(sheet_label);
            frame_entries.push(json!({
                "shot_id": shot.id,
                "sample": label,
                "time_ms": time_ms,
                "path": path.display().to_string(),
                "render_ms": frame_started.elapsed().as_millis() as u64,
            }));
        }
    }
    let columns = options
        .value("--columns")
        .map(|value| parse_u32(value, "--columns", json))
        .transpose()?
        .unwrap_or_else(|| (frames.len() as u32).clamp(1, 4));
    let sheet = or_render::compose_contact_sheet_png(&frames, columns, width, height, &labels)
        .map_err(|error| CliError::new(4, json, "scene3d", "CONTACT_SHEET_FAILED", error))?;
    let sheet_path = out_dir.join("contact-sheet.png");
    std::fs::write(&sheet_path, sheet)
        .map_err(|error| CliError::io_at(error, &sheet_path, json))?;
    if json {
        Ok(json_string(json!({
            "file": file.display().to_string(),
            "out_dir": out_dir.display().to_string(),
            "contact_sheet": sheet_path.display().to_string(),
            "width": width,
            "height": height,
            "samples": samples,
            "columns": columns,
            "frames": frame_entries,
            "render_ms": started.elapsed().as_millis() as u64,
        })))
    } else {
        Ok(format!(
            "Rendered {} storyboard frame(s) at {width}×{height} -> {} (contact sheet: {})",
            frame_entries.len(),
            out_dir.display(),
            sheet_path.display()
        ))
    }
}

fn push_review_issue(
    issues: &mut Vec<Value>,
    code: &str,
    severity: &str,
    shot_id: Option<&str>,
    object_id: Option<&str>,
    time_ms: Option<f64>,
    message: impl Into<String>,
) {
    let mut issue = serde_json::Map::new();
    issue.insert("code".to_owned(), json!(code));
    issue.insert("severity".to_owned(), json!(severity));
    issue.insert("message".to_owned(), json!(message.into()));
    if let Some(shot_id) = shot_id {
        issue.insert("shot_id".to_owned(), json!(shot_id));
    }
    if let Some(object_id) = object_id {
        issue.insert("object_id".to_owned(), json!(object_id));
    }
    if let Some(time_ms) = time_ms {
        issue.insert("time_ms".to_owned(), json!(time_ms));
    }
    issues.push(Value::Object(issue));
}

fn review_sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn review_dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn review_len(v: [f32; 3]) -> f32 {
    review_dot(v, v).sqrt()
}

fn review_normalize(v: [f32; 3]) -> [f32; 3] {
    let length = review_len(v);
    if length > 1e-6 {
        [v[0] / length, v[1] / length, v[2] / length]
    } else {
        [0.0, 1.0, 0.0]
    }
}

fn review_rotate_y(v: [f32; 3], radians: f32) -> [f32; 3] {
    let (s, c) = radians.sin_cos();
    [v[0] * c + v[2] * s, v[1], -v[0] * s + v[2] * c]
}

#[derive(Clone, Copy, Debug, Default)]
struct FocusFrame {
    in_frame: bool,
    coverage: f32,
    center: Option<[f32; 2]>,
    depth: Option<f32>,
    has_bounds: bool,
}

fn focus_frame_metrics(
    document: &or_core::Scene3dDocument,
    facts: &[or_core::SceneObjectFacts],
    focus_id: &str,
    time_ms: f64,
    aspect: f32,
) -> FocusFrame {
    let camera = document.camera_at(time_ms);
    let subtree: Vec<&or_core::SceneObjectFacts> = facts
        .iter()
        .filter(|fact| {
            fact.id == focus_id || fact.ancestors.iter().any(|ancestor| ancestor == focus_id)
        })
        .collect();
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut depth_sum = 0.0f32;
    let mut depth_count = 0usize;
    let mut centers = Vec::new();
    let mut any_bounds = false;
    for fact in &subtree {
        let (Some(bounds_min), Some(bounds_max)) = (fact.bounds_min, fact.bounds_max) else {
            continue;
        };
        let Some(pose0) = or_core::object_world_pose(document, &fact.id, 0.0) else {
            continue;
        };
        let Some(pose_t) = or_core::object_world_pose(document, &fact.id, time_ms) else {
            continue;
        };
        any_bounds = true;
        let delta_yaw = (pose_t.yaw_degrees - pose0.yaw_degrees).to_radians();
        let transform_point = |point: [f32; 3]| {
            let relative = review_sub(point, pose0.position);
            let rotated = review_rotate_y(relative, delta_yaw);
            [
                pose_t.position[0] + rotated[0],
                pose_t.position[1] + rotated[1],
                pose_t.position[2] + rotated[2],
            ]
        };
        for corner in 0..8u8 {
            let point = [
                if corner & 1 == 0 {
                    bounds_min[0]
                } else {
                    bounds_max[0]
                },
                if corner & 2 == 0 {
                    bounds_min[1]
                } else {
                    bounds_max[1]
                },
                if corner & 4 == 0 {
                    bounds_min[2]
                } else {
                    bounds_max[2]
                },
            ];
            if let Some(projected) = or_core::project_point(&camera, aspect, transform_point(point))
            {
                min_x = min_x.min(projected.ndc_x);
                max_x = max_x.max(projected.ndc_x);
                min_y = min_y.min(projected.ndc_y);
                max_y = max_y.max(projected.ndc_y);
                depth_sum += projected.depth;
                depth_count += 1;
            }
        }
        let center_world = transform_point([
            (bounds_min[0] + bounds_max[0]) * 0.5,
            (bounds_min[1] + bounds_max[1]) * 0.5,
            (bounds_min[2] + bounds_max[2]) * 0.5,
        ]);
        if let Some(projected) = or_core::project_point(&camera, aspect, center_world) {
            centers.push([projected.ndc_x, projected.ndc_y]);
        }
    }
    if depth_count == 0 {
        // No readable geometry bounds (or all behind the camera): fall back to
        // the object origin so a missing/behind subject is still reported.
        let center = or_core::object_world_pose(document, focus_id, time_ms)
            .and_then(|pose| or_core::project_point(&camera, aspect, pose.position));
        return FocusFrame {
            in_frame: center
                .as_ref()
                .is_some_and(|point| point.ndc_x.abs() <= 1.05 && point.ndc_y.abs() <= 1.05),
            coverage: 0.0,
            center: center.map(|point| [point.ndc_x, point.ndc_y]),
            depth: center.map(|point| point.depth),
            has_bounds: false,
        };
    }
    let clipped_w = (max_x.min(1.0) - min_x.max(-1.0)).max(0.0);
    let clipped_h = (max_y.min(1.0) - min_y.max(-1.0)).max(0.0);
    let coverage = clipped_w * clipped_h / 4.0;
    let center = if !centers.is_empty() {
        let sum_x: f32 = centers.iter().map(|point| point[0]).sum();
        let sum_y: f32 = centers.iter().map(|point| point[1]).sum();
        Some([sum_x / centers.len() as f32, sum_y / centers.len() as f32])
    } else if min_x.is_finite() {
        Some([(min_x + max_x) * 0.5, (min_y + max_y) * 0.5])
    } else {
        None
    };
    FocusFrame {
        in_frame: center.is_some_and(|point| point[0].abs() <= 1.05 && point[1].abs() <= 1.05),
        coverage,
        center,
        depth: (depth_count > 0).then_some(depth_sum / depth_count as f32),
        has_bounds: any_bounds,
    }
}

fn focus_json(metrics: &FocusFrame) -> Value {
    json!({
        "in_frame": metrics.in_frame,
        "has_bounds": metrics.has_bounds,
        "coverage": metrics.coverage,
        "center_ndc": metrics.center,
        "depth": metrics.depth,
    })
}

fn review_environment_json(environment: &or_core::SceneEnvironment) -> Value {
    let sun = review_normalize(environment.sun_direction);
    let elevation = sun[1].clamp(-1.0, 1.0).asin().to_degrees();
    let azimuth = sun[0].atan2(sun[2]).to_degrees();
    json!({
        "sun_direction": sun,
        "sun_elevation_deg": elevation,
        "sun_azimuth_deg": azimuth,
        "sun_intensity": environment.sun_intensity,
        "sun_color": environment.sun_color,
        "ambient_intensity": environment.ambient_intensity,
        "exposure": environment.exposure,
        "fog_density": environment.fog_density,
        "sky_top": environment.sky_top,
        "sky_horizon": environment.sky_horizon,
    })
}

fn run_scene_review(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &[
            "--file",
            "--manifest",
            "--width",
            "--height",
            "--model-dir",
            "--out",
        ],
        &[],
        json,
    )?;
    let file = required_path(&options, "--file", json)?;
    let text = read_scene(&file, json)?;
    let document =
        or_core::Scene3dDocument::parse(&text).map_err(|error| scene3d_error(error, json))?;
    let manifest_text = options
        .optional_path("--manifest")
        .map(|path| read_scene(&path, json))
        .transpose()?;
    let width = options
        .value("--width")
        .map(|value| parse_u32(value, "--width", json))
        .transpose()?
        .unwrap_or(480);
    let height = options
        .value("--height")
        .map(|value| parse_u32(value, "--height", json))
        .transpose()?
        .unwrap_or(270);
    if width == 0 || height == 0 || width > 3840 || height > 2160 {
        return Err(CliError::usage(
            json,
            "review width/height must be between 1 and 3840×2160",
        ));
    }
    let model_dir = options
        .optional_path("--model-dir")
        .or_else(|| file.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    let renderer = or_render::RenderDevice::shared()
        .map_err(|message| CliError::new(4, json, "scene3d", "RENDER_UNAVAILABLE", message))?;
    let mut issues: Vec<Value> = Vec::new();
    let facts = match or_render::scene3d_object_facts(&text, Some(&model_dir)) {
        Ok(facts) => facts,
        Err(error) => {
            push_review_issue(
                &mut issues,
                "SCENE_FACTS_FAILED",
                "error",
                None,
                None,
                None,
                format!("could not read object bounds/models: {error}"),
            );
            Vec::new()
        }
    };
    let manifest_report = if let Some(manifest_text) = manifest_text {
        match or_render::validate_scene3d_manifest(&text, &manifest_text, Some(&model_dir)) {
            Ok(report) => {
                if !report.ok {
                    push_review_issue(
                        &mut issues,
                        "MANIFEST_FAILED",
                        "error",
                        None,
                        None,
                        None,
                        format!(
                            "component manifest `{}` has {} error(s)",
                            report.subject,
                            report.errors.len()
                        ),
                    );
                }
                serde_json::to_value(&report).ok()
            }
            Err(error) => {
                push_review_issue(
                    &mut issues,
                    "MANIFEST_INVALID",
                    "error",
                    None,
                    None,
                    None,
                    error,
                );
                None
            }
        }
    } else {
        None
    };
    let shots_declared = !document.shots.is_empty();
    let shots = or_core::effective_shots(&document);
    if !shots_declared {
        push_review_issue(
            &mut issues,
            "SHOT_PLAN_MISSING",
            "warning",
            None,
            None,
            None,
            "the scene has no authored shot plan; shots were derived from camera cuts",
        );
    }
    if let Some(first) = shots.first()
        && first.start_ms != 0
    {
        push_review_issue(
            &mut issues,
            "SHOT_COVERAGE_GAP",
            "error",
            Some(&first.id),
            None,
            Some(0.0),
            format!(
                "the first shot starts at {} ms instead of 0",
                first.start_ms
            ),
        );
    }
    for pair in shots.windows(2) {
        if pair[1].start_ms > pair[0].end_ms {
            push_review_issue(
                &mut issues,
                "SHOT_COVERAGE_GAP",
                "error",
                Some(&pair[1].id),
                None,
                Some(pair[0].end_ms as f64),
                format!(
                    "gap between shots: {} ms to {} ms",
                    pair[0].end_ms, pair[1].start_ms
                ),
            );
        }
    }
    if let Some(last) = shots.last()
        && last.end_ms < document.duration_ms
    {
        push_review_issue(
            &mut issues,
            "SHOT_COVERAGE_GAP",
            "error",
            Some(&last.id),
            None,
            Some(last.end_ms as f64),
            format!(
                "the last shot ends at {} ms before the scene duration {} ms",
                last.end_ms, document.duration_ms
            ),
        );
    }
    if let Some(first) = document.camera.keyframes.first()
        && first.at_ms > 0
    {
        push_review_issue(
            &mut issues,
            "CAMERA_DOES_NOT_SPAN",
            "warning",
            None,
            None,
            Some(first.at_ms as f64),
            format!("camera track starts at {} ms", first.at_ms),
        );
    }
    if let Some(last) = document.camera.keyframes.last()
        && last.at_ms < document.duration_ms
    {
        push_review_issue(
            &mut issues,
            "CAMERA_DOES_NOT_SPAN",
            "warning",
            None,
            None,
            Some(last.at_ms as f64),
            format!(
                "camera track ends at {} ms before the scene duration {} ms",
                last.at_ms, document.duration_ms
            ),
        );
    }

    let aspect = document.width as f32 / document.height.max(1) as f32;
    let mut shot_reports = Vec::new();
    let mut previous_end = None;
    for shot in &shots {
        let metrics = or_core::shot_camera_metrics(&document, shot);
        let span = shot.end_ms.saturating_sub(shot.start_ms);
        let middle_ms = shot.start_ms + span / 2;
        let mut preview = Value::Null;
        match renderer.render_scene3d(
            &text,
            middle_ms as f64 / 1000.0,
            width,
            height,
            Some(&model_dir),
        ) {
            Ok(pixels) => match or_render::encode_png(width, height, &pixels) {
                Ok(png) => match or_render::frame_png_stats(&png) {
                    Ok(stats) => {
                        preview = json!({
                            "time_ms": middle_ms,
                            "width": stats.width,
                            "height": stats.height,
                            "mean_luma": stats.mean_luma,
                            "luma_std": stats.luma_std,
                            "dark_fraction": stats.dark_fraction,
                            "bright_fraction": stats.bright_fraction,
                            "mean_saturation": stats.mean_saturation,
                        });
                        if stats.mean_luma < 0.045 {
                            push_review_issue(
                                &mut issues,
                                "FRAME_TOO_DARK",
                                "error",
                                Some(&shot.id),
                                None,
                                Some(middle_ms as f64),
                                format!("preview mean luma {:.3} is below 0.045", stats.mean_luma),
                            );
                        }
                        if stats.mean_luma > 0.95 || stats.bright_fraction > 0.65 {
                            push_review_issue(
                                &mut issues,
                                "FRAME_OVEREXPOSED",
                                "error",
                                Some(&shot.id),
                                None,
                                Some(middle_ms as f64),
                                format!(
                                    "preview is blown out (mean {:.3}, bright {:.2})",
                                    stats.mean_luma, stats.bright_fraction
                                ),
                            );
                        }
                        if stats.luma_std < 0.012 {
                            push_review_issue(
                                &mut issues,
                                "FRAME_FLAT",
                                "error",
                                Some(&shot.id),
                                None,
                                Some(middle_ms as f64),
                                format!(
                                    "preview has almost no contrast (std {:.3})",
                                    stats.luma_std
                                ),
                            );
                        }
                    }
                    Err(error) => push_review_issue(
                        &mut issues,
                        "PREVIEW_STATS_FAILED",
                        "error",
                        Some(&shot.id),
                        None,
                        Some(middle_ms as f64),
                        error,
                    ),
                },
                Err(error) => push_review_issue(
                    &mut issues,
                    "PNG_FAILED",
                    "error",
                    Some(&shot.id),
                    None,
                    Some(middle_ms as f64),
                    format!("{error:?}"),
                ),
            },
            Err(error) => push_review_issue(
                &mut issues,
                "RENDER_FAILED",
                "error",
                Some(&shot.id),
                None,
                Some(middle_ms as f64),
                error.to_string(),
            ),
        }
        let environment = document.environment_at(middle_ms as f64);
        let inset = (span / 50).max(1).min(span / 4);
        let sample_times = [
            shot.start_ms + inset,
            middle_ms,
            shot.end_ms.saturating_sub(inset),
        ];
        let mut framing = Vec::new();
        for focus_id in &shot.focus {
            if document.find_object(focus_id).is_none() {
                push_review_issue(
                    &mut issues,
                    "FOCUS_MISSING",
                    "error",
                    Some(&shot.id),
                    Some(focus_id),
                    Some(middle_ms as f64),
                    format!("focus object `{focus_id}` is not in the scene"),
                );
                framing.push(json!({"object_id": focus_id, "missing": true}));
                continue;
            }
            let start =
                focus_frame_metrics(&document, &facts, focus_id, sample_times[0] as f64, aspect);
            let mid =
                focus_frame_metrics(&document, &facts, focus_id, sample_times[1] as f64, aspect);
            let end =
                focus_frame_metrics(&document, &facts, focus_id, sample_times[2] as f64, aspect);
            if !mid.in_frame {
                push_review_issue(
                    &mut issues,
                    "FOCUS_OUT_OF_FRAME",
                    "error",
                    Some(&shot.id),
                    Some(focus_id),
                    Some(middle_ms as f64),
                    format!(
                        "focus `{focus_id}` is not inside the camera frame at the shot midpoint (center {:?})",
                        mid.center
                    ),
                );
            } else {
                if mid.coverage > 0.0 && mid.coverage < 0.006 {
                    push_review_issue(
                        &mut issues,
                        "FOCUS_TOO_SMALL",
                        "warning",
                        Some(&shot.id),
                        Some(focus_id),
                        Some(middle_ms as f64),
                        format!(
                            "focus `{focus_id}` covers only {:.2}% of the frame",
                            mid.coverage * 100.0
                        ),
                    );
                }
                if let Some([x, y]) = mid.center
                    && (x.abs() > 0.92 || y.abs() > 0.92)
                {
                    push_review_issue(
                        &mut issues,
                        "FOCUS_NEAR_EDGE",
                        "warning",
                        Some(&shot.id),
                        Some(focus_id),
                        Some(middle_ms as f64),
                        format!("focus `{focus_id}` is near the frame edge ({x:.2},{y:.2})"),
                    );
                }
            }
            if mid.in_frame && (!start.in_frame || !end.in_frame) {
                push_review_issue(
                    &mut issues,
                    "FOCUS_LEAVES_FRAME",
                    "warning",
                    Some(&shot.id),
                    Some(focus_id),
                    Some(middle_ms as f64),
                    format!("focus `{focus_id}` leaves the frame near a shot boundary"),
                );
            }
            framing.push(json!({
                "object_id": focus_id,
                "start": focus_json(&start),
                "mid": focus_json(&mid),
                "end": focus_json(&end),
            }));
        }
        shot_reports.push(json!({
            "id": shot.id,
            "title": shot.title,
            "start_ms": shot.start_ms,
            "end_ms": shot.end_ms,
            "duration_ms": span,
            "purpose": shot.purpose,
            "description": shot.description,
            "camera_motion": shot.camera_motion,
            "focus": shot.focus,
            "camera": shot_camera_json(&metrics),
            "environment": review_environment_json(&environment),
            "preview": preview,
            "framing": framing,
            "cut_from_previous": previous_end.is_some_and(|end| end == shot.start_ms),
        }));
        previous_end = Some(shot.end_ms);
    }

    let mut checked_ids = std::collections::BTreeSet::new();
    for (object, _) in document.walk() {
        if object.animation.is_some()
            || object
                .motion
                .as_ref()
                .is_some_and(|motion| motion.kind != "static")
        {
            checked_ids.insert(object.id.clone());
        }
    }
    for shot in &shots {
        for focus in &shot.focus {
            if document.find_object(focus).is_some() {
                checked_ids.insert(focus.clone());
            }
        }
    }
    let frame_ms = ((1000 + document.fps.max(1) as u64 - 1) / document.fps.max(1) as u64).max(10);
    let mut step_ms = frame_ms;
    if document.duration_ms / step_ms > 1200 {
        step_ms = (document.duration_ms / 1200).max(10);
    }
    let mut object_motion = Vec::new();
    let mut motion_issue_counts: std::collections::HashMap<String, usize> =
        std::collections::HashMap::new();
    for id in &checked_ids {
        let mut max_speed = 0.0f32;
        let mut max_speed_at = 0u64;
        let mut t = 0u64;
        let mut last_max_step_speed = None;
        while t < document.duration_ms {
            let next = (t + step_ms).min(document.duration_ms);
            if next == t {
                break;
            }
            if let (Some(a), Some(b)) = (
                or_core::object_world_pose(&document, id, t as f64),
                or_core::object_world_pose(&document, id, next as f64),
            ) {
                let distance = review_len(review_sub(b.position, a.position));
                let speed = distance / ((next - t) as f32 / 1000.0);
                if speed > max_speed {
                    max_speed = speed;
                    max_speed_at = t;
                }
                if speed > 120.0 {
                    let count = motion_issue_counts.entry(id.clone()).or_insert(0);
                    if *count < 3 {
                        *count += 1;
                        push_review_issue(
                            &mut issues,
                            "OBJECT_TELEPORT",
                            "error",
                            None,
                            Some(id),
                            Some(t as f64),
                            format!(
                                "object `{id}` jumps at {speed:.1} m/s between {t} and {next} ms"
                            ),
                        );
                    }
                }
                last_max_step_speed = Some(speed);
            }
            t = next;
        }
        if max_speed > 0.001 || last_max_step_speed.is_some() {
            object_motion.push(json!({
                "object_id": id,
                "max_speed_mps": max_speed,
                "at_ms": max_speed_at,
            }));
        }
    }
    object_motion.sort_by(|a, b| {
        b["max_speed_mps"]
            .as_f64()
            .unwrap_or(0.0)
            .partial_cmp(&a["max_speed_mps"].as_f64().unwrap_or(0.0))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut cuts = Vec::new();
    for pair in shots.windows(2) {
        let cut_ms = pair[1].start_ms;
        if cut_ms == 0 || cut_ms > document.duration_ms {
            continue;
        }
        let before = (cut_ms as f64 - 1.0).max(0.0);
        let after = (cut_ms as f64 + 1.0).min(document.duration_ms as f64);
        let mut focus_ids = std::collections::BTreeSet::new();
        for focus in pair[0].focus.iter().chain(pair[1].focus.iter()) {
            focus_ids.insert(focus.clone());
        }
        let mut max_object_jump = 0.0f32;
        let mut worst_object = None;
        for id in &focus_ids {
            if let (Some(a), Some(b)) = (
                or_core::object_world_pose(&document, id, before),
                or_core::object_world_pose(&document, id, after),
            ) {
                let jump = review_len(review_sub(b.position, a.position));
                if jump > max_object_jump {
                    max_object_jump = jump;
                    worst_object = Some(id.clone());
                }
            }
        }
        let env_before = document.environment_at(before);
        let env_after = document.environment_at(after);
        let dir_before = review_normalize(env_before.sun_direction);
        let dir_after = review_normalize(env_after.sun_direction);
        let sun_angle = review_dot(dir_before, dir_after)
            .clamp(-1.0, 1.0)
            .acos()
            .to_degrees();
        let sun_intensity_delta = (env_after.sun_intensity - env_before.sun_intensity).abs();
        let ambient_delta = (env_after.ambient_intensity - env_before.ambient_intensity).abs();
        let exposure_delta = (env_after.exposure - env_before.exposure).abs();
        let camera_before = document.camera_at(before);
        let camera_after = document.camera_at(after);
        let camera_position_delta =
            review_len(review_sub(camera_after.position, camera_before.position));
        let camera_target_delta = review_len(review_sub(camera_after.target, camera_before.target));
        if max_object_jump > 0.25 {
            push_review_issue(
                &mut issues,
                "CUT_OBJECT_JUMP",
                "error",
                Some(&pair[1].id),
                worst_object.as_deref(),
                Some(cut_ms as f64),
                format!("focus object jumps {max_object_jump:.3} m across the cut at {cut_ms} ms"),
            );
        }
        if sun_angle > 8.0
            || sun_intensity_delta > 1.2
            || ambient_delta > 0.5
            || exposure_delta > 0.25
        {
            push_review_issue(
                &mut issues,
                "CUT_LIGHTING_JUMP",
                "error",
                Some(&pair[1].id),
                None,
                Some(cut_ms as f64),
                format!(
                    "lighting changes abruptly at the cut (sun {sun_angle:.1}°, intensity {sun_intensity_delta:.2}, ambient {ambient_delta:.2}, exposure {exposure_delta:.2})"
                ),
            );
        }
        cuts.push(json!({
            "at_ms": cut_ms,
            "from_shot": pair[0].id,
            "to_shot": pair[1].id,
            "max_focus_object_jump_m": max_object_jump,
            "worst_object": worst_object,
            "sun_angle_delta_deg": sun_angle,
            "sun_intensity_delta": sun_intensity_delta,
            "ambient_delta": ambient_delta,
            "exposure_delta": exposure_delta,
            "camera_position_jump_m": camera_position_delta,
            "camera_target_jump_m": camera_target_delta,
        }));
    }
    let errors: Vec<&Value> = issues
        .iter()
        .filter(|issue| issue.get("severity").and_then(Value::as_str) == Some("error"))
        .collect();
    let warnings: Vec<&Value> = issues
        .iter()
        .filter(|issue| issue.get("severity").and_then(Value::as_str) == Some("warning"))
        .collect();
    let report = json!({
        "format": "or.scene3d-review/1",
        "ok": errors.is_empty(),
        "file": file.display().to_string(),
        "scene": {
            "name": document.name,
            "duration_ms": document.duration_ms,
            "fps": document.fps,
            "width": document.width,
            "height": document.height,
            "declared_shots": shots_declared,
            "brief": document.brief,
        },
        "error_count": errors.len(),
        "warning_count": warnings.len(),
        "errors": errors,
        "warnings": warnings,
        "issues": issues,
        "shots": shot_reports,
        "continuity": {
            "checked_objects": object_motion,
            "cuts": cuts,
            "camera_cuts": or_core::camera_cut_times(&document),
        },
        "manifest": manifest_report,
        "summary": "Review checks rendered preview metrics, declared focus framing, shot coverage, object motion continuity and lighting continuity; aesthetic approval still requires looking at the previews.",
    });
    if let Some(out) = options.optional_path("--out") {
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| CliError::io_at(error, parent, json))?;
        }
        let pretty = serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".to_owned());
        std::fs::write(&out, pretty).map_err(|error| CliError::io_at(error, &out, json))?;
    }
    if json {
        Ok(json_string(report))
    } else {
        let ok = report["ok"].as_bool().unwrap_or(false);
        let mut out = format!(
            "3D scene review: {} — {} shot(s), {} error(s), {} warning(s)",
            if ok { "PASS" } else { "FAIL" },
            shot_reports.len(),
            errors.len(),
            warnings.len()
        );
        for issue in &issues {
            out.push_str(&format!(
                "\n  [{}] {} {}: {}",
                issue["severity"].as_str().unwrap_or("?"),
                issue["code"].as_str().unwrap_or("?"),
                issue["shot_id"].as_str().unwrap_or("-"),
                issue["message"].as_str().unwrap_or("")
            ));
        }
        Ok(out)
    }
}
