//! The `or motion …` verbs.
//!
//! Split out of `crates/or_cli/src/commands.rs` by the same measurement that moved
//! `or timeline` to `crates/or_cli/src/commands/timeline.rs`: `run_motion` and the
//! helpers reached from it and from nothing else, resolved from the call graph of
//! every top-level item in the file. Nothing here is new code and nothing changed
//! behaviour; the split is a move.
//!
//! The parent keeps the noun tables, `run`, the shared parsers every noun uses
//! (`parse_cli_rational`, `parse_track_id`, `timeline_mutation`, …) and the
//! dispatch, so "where does `or motion` go" still has one answer in one place and
//! there is no second copy of a parser.

use super::*;

pub(super) fn run_motion(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            format!("expected motion {}", join_actions(&MOTION_ACTIONS)),
        ));
    };
    match action {
        "validate" => run_motion_validate(&args[1..], json),
        "inspect" => run_motion_inspect(&args[1..], json),
        "evaluate" => run_motion_evaluate(&args[1..], json),
        "layout" => run_motion_layout(&args[1..], json),
        "audit" => run_motion_audit(&args[1..], json),
        "render" => run_motion_render(&args[1..], json),
        "from-code" => run_motion_from_code(&args[1..], json),
        "from-svg" => run_motion_from_svg(&args[1..], json),
        "from-lottie" => run_motion_from_lottie(&args[1..], json),
        "materialize" => run_motion_materialize(&args[1..], json),
        "publish" => run_motion_publish(&args[1..], json),
        "asset" => run_motion_asset(&args[1..], json),
        _ => Err(CliError::usage(
            json,
            format!(
                "unknown motion action; expected {}",
                join_actions(&MOTION_ACTIONS)
            ),
        )),
    }
}

/// Materialises a code file or an authored scene into a video through the live
/// application runtime.
///
/// Only the application links the FFmpeg encoder, so this verb attaches to the
/// running app over local IPC instead of linking a second encoder into the CLI.
/// Materialisation writes a persistent file and never mutates the project; the
/// caller registers the result with the ordinary media and timeline commands.
/// Turns an SVG document into an editable scene.
///
/// The point is that the result is GEOMETRY, not a picture: every shape becomes a
/// path node a person can move, recolour or re-shape. What the document asked for
/// that a scene cannot draw — a filter, a gradient, embedded text — is reported
/// rather than silently approximated, because a drawing that quietly loses its
/// shading is worse than one that says what it left behind.
fn run_motion_from_svg(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &["--source", "--output", "--title", "--duration-ms"],
        &[],
        json,
    )?;
    let source_path = required_path(&options, "--source", json)?;
    let output = required_path(&options, "--output", json)?;
    let bytes = std::fs::read(&source_path)
        .map_err(|error| CliError::usage(json, format!("the source could not be read: {error}")))?;
    let title = match options.value("--title") {
        Some(value) => value.to_string_lossy().into_owned(),
        None => source_path
            .file_stem()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Drawing".to_owned()),
    };
    let duration_milliseconds = match options.value("--duration-ms") {
        Some(value) => value
            .to_str()
            .and_then(|text| text.parse::<u64>().ok())
            .filter(|milliseconds| *milliseconds > 0)
            .ok_or_else(|| {
                CliError::usage(json, "--duration-ms must be a positive whole number")
            })?,
        None => 3_000,
    };
    let imported =
        or_motion::svg::scene_from_svg(&bytes, &title, duration_milliseconds).map_err(|error| {
            CliError::new(
                4,
                json,
                "motion_scene",
                error.code(),
                error.message().to_owned(),
            )
        })?;
    let validation = or_motion::validate_scene(&imported.scene);
    if !validation.ok {
        // A scene this verb builds failing its own validator is a defect here, not a
        // caller error, so it is reported with the codes rather than blamed on the
        // document the caller handed over.
        return Err(CliError::new(
            5,
            json,
            "motion_scene",
            "SVG_SCENE_INVALID",
            format!(
                "the imported scene does not validate: {}",
                validation
                    .errors
                    .iter()
                    .map(|error| error.code.clone())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    }
    let encoded = serde_json::to_vec_pretty(&imported.scene).map_err(|error| {
        CliError::usage(json, format!("the scene could not be encoded: {error}"))
    })?;
    std::fs::write(&output, &encoded).map_err(|error| {
        CliError::usage(json, format!("the scene could not be written: {error}"))
    })?;
    let inspection = or_motion::inspect_motion_scene(&imported.scene);
    if json {
        return Ok(json_string(serde_json::json!({
            "scene_id": imported.scene.scene_id,
            "output": output.display().to_string(),
            "bytes_written": encoded.len(),
            "node_count": inspection.node_count,
            "width": imported.scene.canvas.width,
            "height": imported.scene.canvas.height,
            "duration_milliseconds": inspection.duration_milliseconds,
            "dropped": imported.dropped,
            "validation_ok": inspection.validation.ok,
        })));
    }
    let mut answer = format!(
        "Wrote {} ({} shapes, {}x{}, {} ms) from {}",
        output.display(),
        inspection.node_count,
        imported.scene.canvas.width,
        imported.scene.canvas.height,
        inspection.duration_milliseconds,
        source_path.display()
    );
    if !imported.dropped.is_empty() {
        answer.push_str(&format!(
            "\n{} thing(s) in the document could not be kept: {}",
            imported.dropped.len(),
            imported.dropped.join("; ")
        ));
    }
    Ok(answer)
}

/// Turns a Lottie document into an editable scene.
///
/// The difference from rendering the file through the sidecar is the whole point of
/// this verb: a shape layer's rectangles, ellipses and paths become nodes a person can
/// move, recolour or re-time, and its keyframes become tracks on the timeline. What a
/// scene cannot express — a gradient, a trim path, a precomposed layer — is reported
/// rather than silently approximated.
fn run_motion_from_lottie(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &["--source", "--output", "--title", "--duration-ms"],
        &[],
        json,
    )?;
    let source_path = required_path(&options, "--source", json)?;
    let output = required_path(&options, "--output", json)?;
    let bytes = std::fs::read(&source_path)
        .map_err(|error| CliError::usage(json, format!("the source could not be read: {error}")))?;
    let title = match options.value("--title") {
        Some(value) => value.to_string_lossy().into_owned(),
        None => source_path
            .file_stem()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Animation".to_owned()),
    };
    // A scene has to have a duration, and most exports state theirs only as an end
    // frame, so the requested length is optional rather than required.
    let duration_milliseconds = match options.value("--duration-ms") {
        Some(value) => Some(
            value
                .to_str()
                .and_then(|text| text.parse::<u64>().ok())
                .filter(|milliseconds| *milliseconds > 0)
                .ok_or_else(|| {
                    CliError::usage(json, "--duration-ms must be a positive whole number")
                })?,
        ),
        None => None,
    };
    let imported = or_motion::lottie::scene_from_lottie(&bytes, &title, duration_milliseconds)
        .map_err(|error| {
            CliError::new(
                4,
                json,
                "motion_scene",
                error.code(),
                error.message().to_owned(),
            )
        })?;
    let validation = or_motion::validate_scene(&imported.scene);
    if !validation.ok {
        return Err(CliError::new(
            5,
            json,
            "motion_scene",
            "LOTTIE_SCENE_INVALID",
            format!(
                "the imported scene does not validate: {}",
                validation
                    .errors
                    .iter()
                    .map(|error| error.code.clone())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    }
    let encoded = serde_json::to_vec_pretty(&imported.scene).map_err(|error| {
        CliError::usage(json, format!("the scene could not be encoded: {error}"))
    })?;
    std::fs::write(&output, &encoded).map_err(|error| {
        CliError::usage(json, format!("the scene could not be written: {error}"))
    })?;
    let inspection = or_motion::inspect_motion_scene(&imported.scene);
    if json {
        return Ok(json_string(serde_json::json!({
            "scene_id": imported.scene.scene_id,
            "output": output.display().to_string(),
            "bytes_written": encoded.len(),
            "node_count": inspection.node_count,
            "animation_count": imported.scene.animations.len(),
            "width": imported.scene.canvas.width,
            "height": imported.scene.canvas.height,
            "duration_milliseconds": inspection.duration_milliseconds,
            "dropped": imported.dropped,
            "validation_ok": inspection.validation.ok,
        })));
    }
    let mut answer = format!(
        "Wrote {} ({} shapes, {} tracks, {}x{}, {} ms) from {}",
        output.display(),
        inspection.node_count,
        imported.scene.animations.len(),
        imported.scene.canvas.width,
        imported.scene.canvas.height,
        inspection.duration_milliseconds,
        source_path.display()
    );
    if !imported.dropped.is_empty() {
        answer.push_str(&format!(
            "\n{} thing(s) in the document could not be kept: {}",
            imported.dropped.len(),
            imported.dropped.join("; ")
        ));
    }
    Ok(answer)
}

fn run_motion_materialize(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &[
            "--attach",
            "--source",
            "--scene",
            "--output",
            "--frame-rate",
            "--width",
            "--height",
            "--title",
        ],
        &[],
        json,
    )?;
    let descriptor_path = required_path(&options, "--attach", json)?;
    let output = required_path(&options, "--output", json)?;
    if !output.is_absolute() {
        return Err(CliError::usage(
            json,
            "--output must be an absolute destination path",
        ));
    }
    let source = options.optional_path("--source");
    let scene = options.optional_path("--scene");
    if source.is_some() == scene.is_some() {
        return Err(CliError::usage(
            json,
            "pass exactly one of --source or --scene",
        ));
    }
    let explicit_rate = match options.value("--frame-rate") {
        Some(value) => Some(parse_cli_rate(
            value
                .to_str()
                .ok_or_else(|| CliError::usage(json, "--frame-rate must be valid UTF-8"))?,
            "--frame-rate",
            json,
        )?),
        None => None,
    };
    let explicit_width = parse_positive_u32(&options, "--width", json)?;
    let explicit_height = parse_positive_u32(&options, "--height", json)?;
    let title = options
        .value("--title")
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_default();
    let client = attached_client(&descriptor_path, json)?;
    let description = client
        .describe()
        .map_err(|error| CliError::ipc(error, json))?;
    let defaults = attached_ai_generation_settings_from(&client, &description, json)?;
    let rate = explicit_rate.unwrap_or(defaults.frame_rate);
    let width = explicit_width.unwrap_or(defaults.width);
    let height = explicit_height.unwrap_or(defaults.height);
    let request = match (source, scene) {
        (Some(source), None) => MotionMaterializeRequest::FromCode {
            project_id: description.project_id,
            project_instance_id: description.project_instance_id,
            source_path: source.display().to_string(),
            destination: output.display().to_string(),
            frame_rate_numerator: rate.numerator(),
            frame_rate_denominator: rate.denominator(),
            width,
            height,
            title,
        },
        (None, Some(scene)) => MotionMaterializeRequest::FromScene {
            project_id: description.project_id,
            project_instance_id: description.project_instance_id,
            scene_path: scene.display().to_string(),
            destination: output.display().to_string(),
            frame_rate_numerator: rate.numerator(),
            frame_rate_denominator: rate.denominator(),
            width,
            height,
        },
        _ => unreachable!("exactly one input was required above"),
    };
    let response = client
        .application(ApplicationRequest::MotionMaterialize(request))
        .map_err(|error| CliError::ipc(error, json))?;
    let response = match response {
        ApplicationSuccess::MotionMaterialize(response) => response,
        _ => {
            return Err(CliError::ipc_message(
                json,
                "the project host returned an unexpected response",
            ));
        }
    };
    if !response.succeeded {
        return Err(CliError::application_failure(
            json,
            response.error_code.clone(),
            response.message.clone(),
            serde_json::to_value(&response).ok(),
        ));
    }
    if json {
        return Ok(json_string(json!({"motion_materialization": response})));
    }
    Ok(format!(
        "Materialised {} frames ({}/{} s) to {} ({} bytes).",
        response.frame_count,
        response.duration.numerator(),
        response.duration.denominator(),
        response.output_path,
        response.bytes_written
    ))
}

/// Reads the project's AI video generation settings from an attached host.
fn attached_ai_generation_settings(
    attach: &Path,
    json: bool,
) -> Result<or_core::AiVideoGenerationSettings, CliError> {
    let client = attached_client(attach, json)?;
    let description = client
        .describe()
        .map_err(|error| CliError::ipc(error, json))?;
    attached_ai_generation_settings_from(&client, &description, json)
}

fn attached_ai_generation_settings_from(
    client: &LocalIpcClient,
    description: &DescribeResponse,
    json: bool,
) -> Result<or_core::AiVideoGenerationSettings, CliError> {
    let query = or_core::QueryEnvelope::project_ai_generation(
        description.project_id,
        description.project_instance_id,
    );
    let result = expect_remote_query(
        client
            .application(ApplicationRequest::Query(query))
            .map_err(|error| CliError::ipc(error, json))?,
        json,
    )?;
    result
        .project_ai_generation
        .map(|state| state.effective)
        .ok_or_else(|| {
            CliError::operation_message(json, "project.ai_generation returned no settings")
        })
}

/// Reads a session pointer's JSON. A descriptor path read as JSON simply fails,
/// so `--attach` keeps accepting both forms.
fn pointer_json(path: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// The app-level motion library the session pointer records.
fn motion_library_from_pointer(attach: &Path) -> Option<PathBuf> {
    pointer_json(attach)?
        .get("motion_library_path")
        .and_then(Value::as_str)
        .filter(|path| !path.trim().is_empty())
        .map(PathBuf::from)
}

/// A persistent destination beside the open project, like the app's own
/// materialisation default.
fn default_motion_publish_output(attach: &Path, name: &str) -> PathBuf {
    let base = pointer_json(attach)
        .and_then(|value| {
            value
                .get("project_path")
                .and_then(Value::as_str)
                .map(PathBuf::from)
        })
        .and_then(|path| path.parent().map(Path::to_path_buf))
        .unwrap_or_else(std::env::temp_dir);
    let directory = base.join("generated");
    let _ = std::fs::create_dir_all(&directory);
    let slug = name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>();
    let slug = slug.trim_matches('-');
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    directory.join(format!(
        "{}-{stamp}.mkv",
        if slug.is_empty() {
            "motion-scene"
        } else {
            slug
        }
    ))
}

fn first_editable_video_track(
    attach: &Path,
    client: &LocalIpcClient,
    description: &DescribeResponse,
    json: bool,
) -> Result<TrackId, CliError> {
    let query =
        QueryEnvelope::timeline_tracks_v2(description.project_id, description.project_instance_id);
    let result = expect_remote_query(
        client
            .application(ApplicationRequest::Query(query))
            .map_err(|error| CliError::ipc(error, json))?,
        json,
    )?;
    let tracks = result.timeline_tracks_v2.ok_or_else(|| {
        CliError::operation_message(json, "the timeline tracks response was empty")
    })?;
    if let Some(track) = tracks
        .iter()
        .find(|track| track.kind == TrackKind::Video && !track.state.locked())
    {
        return Ok(track.track_id);
    }
    // An empty project has no video track yet. Adding one is the same validated
    // command the app's own insert flow issues, so the result is ordinary state.
    let track_id = TrackId::generate();
    timeline_mutation(
        attach,
        true,
        "timeline.track.add",
        json!({"track_id": track_id, "kind": TrackKind::Video}),
        json,
    )?;
    Ok(track_id)
}

fn timeline_track_end(
    client: &LocalIpcClient,
    description: &DescribeResponse,
    track_id: TrackId,
    json: bool,
) -> Result<RationalTime, CliError> {
    let query = QueryEnvelope::timeline_clips_v2(
        description.project_id,
        description.project_instance_id,
        track_id,
        0,
        MAX_TIMELINE_CLIP_PAGE_SIZE,
    );
    let result = expect_remote_query(
        client
            .application(ApplicationRequest::Query(query))
            .map_err(|error| CliError::ipc(error, json))?,
        json,
    )?;
    let page = result
        .timeline_clip_page_v2
        .ok_or_else(|| CliError::operation_message(json, "the timeline clip page was empty"))?;
    let mut end = RationalTime::ZERO;
    for clip in page.items {
        let clip_end = clip
            .timeline_start
            .checked_add(clip.timeline_duration)
            .map_err(|_| CliError::usage(json, "a clip end is outside the supported range"))?;
        if clip_end > end {
            end = clip_end;
        }
    }
    Ok(end)
}

/// Materialises one scene through the running app, imports the result and
/// inserts it as an ordinary clip. This is the one path both `motion publish`
/// and `motion asset insert` use, so the CLI does exactly what the app does.
#[allow(clippy::too_many_arguments)]
fn materialize_and_insert_motion(
    attach: &Path,
    scene_path: &Path,
    width: u32,
    height: u32,
    rate: RationalRate,
    output: &Path,
    at: Option<&str>,
    track: Option<TrackId>,
    provenance: Value,
    generation_kind: or_core::MediaGenerationKind,
    generation_source: Option<String>,
    generation_settings: or_core::AiVideoGenerationSettings,
    json: bool,
) -> Result<Value, CliError> {
    let client = attached_client(attach, json)?;
    let description = client
        .describe()
        .map_err(|error| CliError::ipc(error, json))?;
    let request = MotionMaterializeRequest::FromScene {
        project_id: description.project_id,
        project_instance_id: description.project_instance_id,
        scene_path: scene_path.display().to_string(),
        destination: output.display().to_string(),
        frame_rate_numerator: rate.numerator(),
        frame_rate_denominator: rate.denominator(),
        width,
        height,
    };
    let response = client
        .application(ApplicationRequest::MotionMaterialize(request))
        .map_err(|error| CliError::ipc(error, json))?;
    let response = match response {
        ApplicationSuccess::MotionMaterialize(response) => response,
        _ => {
            return Err(CliError::ipc_message(
                json,
                "the project host returned an unexpected response",
            ));
        }
    };
    if !response.succeeded {
        return Err(CliError::application_failure(
            json,
            response.error_code.clone(),
            response.message.clone(),
            serde_json::to_value(&response).ok(),
        ));
    }

    let (item, _) = attached_media_add(attach, output, None, None, json)
        .map_err(|error| error.with_context("media add"))?;
    let media_id = item.id().to_string();
    let generation = or_core::MediaGenerationMetadata::new(
        generation_kind,
        generation_source,
        width,
        height,
        rate,
        generation_settings,
    )
    .ok_or_else(|| {
        CliError::usage(
            json,
            "generated video resolution and frame rate are outside the supported bounds",
        )
    })?;
    timeline_mutation(
        attach,
        true,
        "media.set_generation",
        json!({
            "media_id": media_id,
            "generation": generation,
        }),
        json,
    )
    .map_err(|error| error.with_context("media.set_generation"))?;
    let track_id = match track {
        Some(track_id) => track_id,
        None => first_editable_video_track(attach, &client, &description, json)
            .map_err(|error| error.with_context("choose a video track"))?,
    };
    let timeline_start = match at {
        Some(value) => parse_cli_rational(value, "--at", json)?,
        None => timeline_track_end(&client, &description, track_id, json)
            .map_err(|error| error.with_context("read the track end"))?,
    };
    let duration = response.duration;
    let clip_id = ClipId::generate();
    let insert_arguments = json!({
        "clip_id": clip_id,
        "track_id": track_id,
        "media_id": media_id,
        "timeline_start": rational_value(timeline_start),
        "source_range": {
            "start": rational_value(RationalTime::ZERO),
            "duration": rational_value(duration),
        },
        "mode": "insert",
    });
    let inserted = timeline_mutation(attach, true, "timeline.clip.insert", insert_arguments, json)
        .map_err(|error| error.with_context("timeline.clip.insert"))?;

    let sidecar = format!("{}.provenance.json", output.display());
    let mut document = provenance;
    if let Some(object) = document.as_object_mut() {
        object.insert("version".to_owned(), json!(1));
        object.insert("scene_id".to_owned(), json!(response.scene_id));
        object.insert("scene_name".to_owned(), json!(response.scene_name));
        object.insert("frame_count".to_owned(), json!(response.frame_count));
        object.insert("media_id".to_owned(), json!(media_id));
        object.insert(
            "output_path".to_owned(),
            json!(output.display().to_string()),
        );
    }
    if let Ok(encoded) = serde_json::to_vec_pretty(&document) {
        let _ = std::fs::write(&sidecar, encoded);
    }
    Ok(json!({
        "output_path": output.display().to_string(),
        "media_id": media_id,
        "track_id": track_id.to_string(),
        "at": rational_value(timeline_start),
        "duration": rational_value(duration),
        "clip_id": clip_id.to_string(),
        "scene_name": response.scene_name,
        "frame_count": response.frame_count,
        "provenance": sidecar,
        "insert": inserted,
        "next": "The clip is on the timeline but the project is not saved yet. Run project save when the edit is complete.",
    }))
}

/// `or motion publish` — validate, save to the library, render, import and
/// insert in one call. It is the CLI equivalent of the assistant's MCP path and
/// the reason that path no longer has to carry assets by hand.
fn run_motion_publish(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &[
            "--attach",
            "--scene",
            "--source",
            "--library",
            "--name",
            "--category",
            "--title",
            "--width",
            "--height",
            "--frame-rate",
            "--output",
            "--at",
            "--track",
        ],
        &["--no-library"],
        json,
    )?;
    let attach = required_path(&options, "--attach", json)?;
    let scene_path = options.optional_path("--scene");
    let source_path = options.optional_path("--source");
    if scene_path.is_some() == source_path.is_some() {
        return Err(CliError::usage(
            json,
            "pass exactly one of --scene or --source",
        ));
    }
    let explicit_width = parse_positive_u32(&options, "--width", json)?;
    let explicit_height = parse_positive_u32(&options, "--height", json)?;
    let explicit_rate = match options.value("--frame-rate") {
        Some(value) => Some(parse_cli_rate(
            value
                .to_str()
                .ok_or_else(|| CliError::usage(json, "--frame-rate must be valid UTF-8"))?,
            "--frame-rate",
            json,
        )?),
        None => None,
    };
    // Reading the attach endpoint is a runtime question. An authored scene that
    // cannot be drawn is refused at the authoring gate BEFORE any endpoint is
    // contacted; only a scene that passes (or a code scene that needs the
    // project's generation defaults) resolves these settings.
    let resolve_generation = || -> Result<or_core::AiVideoGenerationSettings, CliError> {
        let defaults = attached_ai_generation_settings(&attach, json)?;
        let width = explicit_width.unwrap_or(defaults.width);
        let height = explicit_height.unwrap_or(defaults.height);
        let rate = explicit_rate.unwrap_or(defaults.frame_rate);
        or_core::AiVideoGenerationSettings::new(width, height, rate).ok_or_else(|| {
            CliError::usage(
                json,
                "generated video width/height must be 16..=4096 and the rate a bounded rational",
            )
        })
    };
    let title = options
        .value("--title")
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_default();
    let generation_settings: Option<or_core::AiVideoGenerationSettings>;
    let (scene, original_path, source_language) = match (&scene_path, &source_path) {
        (Some(path), None) => {
            let bytes = std::fs::read(path).map_err(|error| {
                CliError::usage(json, format!("the scene could not be read: {error}"))
            })?;
            let scene = or_motion::parse_motion_scene(&bytes)
                .map_err(|error| CliError::motion(error, json))?;
            let mut validation = or_motion::validate_scene(&scene);
            crate::renderable::with_unrenderable_text(&scene, &mut validation);
            if !validation.ok {
                return Err(CliError::new(
                    5,
                    json,
                    "motion_scene",
                    "MOTION_SCENE_INVALID",
                    format!(
                        "the scene does not validate: {}",
                        validation
                            .errors
                            .iter()
                            .map(|error| error.code.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                ));
            }
            generation_settings = Some(resolve_generation()?);
            (scene, Some(path.clone()), None)
        }
        (None, Some(path)) => {
            let settings = resolve_generation()?;
            let width = settings.width;
            let height = settings.height;
            let bytes = std::fs::read(path).map_err(|error| {
                CliError::usage(json, format!("the source could not be read: {error}"))
            })?;
            let language = or_motion::CodeLanguage::from_path(&path.display().to_string());
            let scene_options = or_motion::CodeSceneOptions {
                title: if title.is_empty() {
                    path.file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "Code".to_owned())
                } else {
                    title.clone()
                },
                canvas: or_motion::MotionCanvas { width, height },
                ..or_motion::CodeSceneOptions::default()
            };
            let scene = or_motion::scene_from_source(&bytes, language, &scene_options)
                .map_err(|error| CliError::code_scene(error, json))?;
            generation_settings = Some(settings);
            (scene, None, Some(language))
        }
        _ => unreachable!("exactly one input was required above"),
    };
    let generation_settings = generation_settings.expect("generation settings resolved above");
    let mut validation = or_motion::validate_scene(&scene);
    crate::renderable::with_unrenderable_text(&scene, &mut validation);
    if !validation.ok {
        return Err(CliError::new(
            5,
            json,
            "motion_scene",
            "MOTION_SCENE_INVALID",
            format!(
                "the scene does not validate: {}",
                validation
                    .errors
                    .iter()
                    .map(|error| error.code.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    }
    if !scene.assets.is_empty() {
        return Err(CliError::usage(
            json,
            "a scene with image assets is published from the app; this verb accepts vector scenes",
        ));
    }

    let library_root = match (
        options.optional_path("--library"),
        options.has_flag("--no-library"),
    ) {
        (Some(_), true) => {
            return Err(CliError::usage(
                json,
                "choose either --library or --no-library",
            ));
        }
        (Some(root), false) => Some(root),
        (None, true) => None,
        (None, false) => motion_library_from_pointer(&attach),
    };

    let name = options
        .value("--name")
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| scene.name.clone());
    if name.trim().is_empty() {
        return Err(CliError::usage(json, "--name must not be empty"));
    }
    let category = match options.value("--category") {
        Some(value) => Some(parse_motion_category(value, json)?),
        None => None,
    };

    let mut saved_asset = None;
    if let Some(root) = &library_root {
        let library = or_motion::MotionLibrary::open(root)
            .map_err(|error| CliError::motion_library(error, json))?;
        let document = scene_asset_document(&scene, name.clone(), category, &library);
        saved_asset = Some(
            library
                .save(&document, category)
                .map_err(|error| CliError::motion_library(error, json))?,
        );
    }

    // The materialiser reads the scene from a file. A generated code scene has no
    // original file, so it is written into a bounded scratch directory first.
    // A GUARD, held at FUNCTION scope so the folder outlives the command that reads the
    // scene: a generated scene has no file of its own, so it is written into a scratch
    // folder first, and that folder must go when this function returns. Held inside the
    // match arm it was dropped immediately — the scene was deleted before the materialiser
    // opened it, and `publish --source` answered "The scene could not be read". There was
    // also no removal at all on either path, so every call left a folder behind for good.
    let publish_scratch = original_path
        .is_none()
        .then(|| or_scratch::Scratch::new("motion-publish"));
    let scene_file = match original_path {
        Some(path) => path,
        None => {
            let directory = publish_scratch
                .as_ref()
                .map(or_scratch::Scratch::path)
                .expect("the scratch exists when the scene has no file")
                .to_path_buf();
            let file = directory.join("scene.ormotion.json");
            let encoded = serde_json::to_vec_pretty(&scene).map_err(|error| {
                CliError::usage(json, format!("the scene could not be encoded: {error}"))
            })?;
            std::fs::write(&file, encoded).map_err(|error| {
                CliError::usage(json, format!("the scene could not be written: {error}"))
            })?;
            file
        }
    };

    let output = match options.optional_path("--output") {
        Some(path) => path,
        None => default_motion_publish_output(&attach, &name),
    };
    if !output.is_absolute() {
        return Err(CliError::usage(
            json,
            "--output must be an absolute destination path",
        ));
    }
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).map_err(|error| {
            CliError::usage(
                json,
                format!("could not create {}: {error}", parent.display()),
            )
        })?;
    }
    let track = match options.value("--track") {
        Some(value) => Some(parse_track_id(
            value
                .to_str()
                .ok_or_else(|| CliError::usage(json, "--track must be valid UTF-8"))?,
            json,
        )?),
        None => None,
    };
    let at = options.value("--at").and_then(|value| value.to_str());

    let mut provenance = json!({
        "kind": "motion-scene",
        "name": name,
    });
    if let Some(entry) = &saved_asset {
        provenance["kind"] = json!("motion-asset");
        provenance["asset_id"] = json!(entry.asset_id);
        provenance["library"] = json!(library_root.as_ref().map(|root| root.display().to_string()));
    }
    if let Some(language) = source_language {
        provenance["language"] = json!(language.name());
    }

    let result = materialize_and_insert_motion(
        &attach,
        &scene_file,
        generation_settings.width,
        generation_settings.height,
        generation_settings.frame_rate,
        &output,
        at,
        track,
        provenance,
        if source_path.is_some() {
            or_core::MediaGenerationKind::Code
        } else {
            or_core::MediaGenerationKind::Scene
        },
        source_path
            .as_ref()
            .or(scene_path.as_ref())
            .map(|path| path.display().to_string()),
        generation_settings,
        json,
    )?;
    let mut result = result;
    if let Some(entry) = saved_asset
        && let Some(object) = result.as_object_mut()
    {
        object.insert(
            "motion_asset".to_owned(),
            serde_json::to_value(entry).unwrap_or(Value::Null),
        );
    }
    if json {
        return Ok(json_string(result));
    }
    Ok(format!(
        "Published {} and inserted media {} at {} on track {} ({}).",
        result
            .get("output_path")
            .and_then(Value::as_str)
            .unwrap_or("the scene"),
        result
            .get("media_id")
            .and_then(Value::as_str)
            .unwrap_or("?"),
        result.get("at").and_then(Value::as_str).unwrap_or("?"),
        result
            .get("track_id")
            .and_then(Value::as_str)
            .unwrap_or("?"),
        result.get("next").and_then(Value::as_str).unwrap_or(""),
    ))
}

/// `or motion asset insert` — instantiate a stored library asset, render it,
/// import it and place it, without starting from a scene file.
fn run_motion_asset_insert(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &[
            "--attach",
            "--asset-id",
            "--values",
            "--library",
            "--output",
            "--at",
            "--track",
            "--frame-rate",
            "--width",
            "--height",
        ],
        &[],
        json,
    )?;
    let attach = required_path(&options, "--attach", json)?;
    let library_root = match options.optional_path("--library") {
        Some(root) => root,
        None => motion_library_from_pointer(&attach).ok_or_else(|| {
            CliError::usage(
                json,
                "no motion library is recorded by this session; pass --library",
            )
        })?,
    };
    let library = or_motion::MotionLibrary::open(&library_root)
        .map_err(|error| CliError::motion_library(error, json))?;
    let asset_id = required_name(&options, "--asset-id", json)?;
    let asset = library
        .load(&asset_id)
        .map_err(|error| CliError::motion_library(error, json))?;
    let values = match options.value("--values") {
        Some(value) => parse_motion_values(value, json)?,
        None => BTreeMap::new(),
    };
    let scene_id = or_motion::new_motion_asset_id();
    let scene = or_motion::instantiate_motion_asset(&asset, &values, &scene_id, &asset.name)
        .map_err(|error| CliError::motion_asset(error, json))?;
    // A GUARD, not a path. This folder must live until the command that reads the scene
    // returns, and the explicit `remove_dir_all` at the end of the happy path did that —
    // but there are NINE early returns between here and there (a relative `--output`, a bad
    // `--track`, a missing frame, a refused materialisation), and each one left
    // `or-motion-asset-insert-<uuid>` in the temp directory with a FRESH UUID every time, so
    // the pile only grows. `Scratch` removes itself in `Drop`, which runs on every path.
    let scratch = or_scratch::Scratch::new("motion-asset-insert");
    let scratch_path = scratch.path().to_path_buf();
    let prepared = library
        .prepare_scene_assets(&scene, &scratch_path)
        .map_err(|error| CliError::motion_library(error, json))?;
    let scene_file = scratch_path.join("scene.ormotion.json");
    let encoded = serde_json::to_vec_pretty(&prepared).map_err(|error| {
        CliError::usage(
            json,
            format!("the composed scene could not be encoded: {error}"),
        )
    })?;
    std::fs::write(&scene_file, encoded).map_err(|error| {
        CliError::usage(
            json,
            format!("the composed scene could not be written: {error}"),
        )
    })?;

    let explicit_width = parse_positive_u32(&options, "--width", json)?;
    let explicit_height = parse_positive_u32(&options, "--height", json)?;
    let explicit_rate = match options.value("--frame-rate") {
        Some(value) => Some(parse_cli_rate(
            value
                .to_str()
                .ok_or_else(|| CliError::usage(json, "--frame-rate must be valid UTF-8"))?,
            "--frame-rate",
            json,
        )?),
        None => None,
    };
    let defaults = attached_ai_generation_settings(&attach, json)?;
    let width = explicit_width.unwrap_or(defaults.width);
    let height = explicit_height.unwrap_or(defaults.height);
    let rate = explicit_rate.unwrap_or(defaults.frame_rate);
    let generation_settings = or_core::AiVideoGenerationSettings::new(width, height, rate)
        .ok_or_else(|| {
            CliError::usage(
                json,
                "generated video width/height must be 16..=4096 and the rate a bounded rational",
            )
        })?;
    let output = match options.optional_path("--output") {
        Some(path) => path,
        None => default_motion_publish_output(&attach, &asset.name),
    };
    if !output.is_absolute() {
        return Err(CliError::usage(
            json,
            "--output must be an absolute destination path",
        ));
    }
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).map_err(|error| {
            CliError::usage(
                json,
                format!("could not create {}: {error}", parent.display()),
            )
        })?;
    }
    let track = match options.value("--track") {
        Some(value) => Some(parse_track_id(
            value
                .to_str()
                .ok_or_else(|| CliError::usage(json, "--track must be valid UTF-8"))?,
            json,
        )?),
        None => None,
    };
    let at = options.value("--at").and_then(|value| value.to_str());
    let provenance = json!({
        "kind": "motion-asset",
        "asset_id": asset.asset_id,
        "asset_name": asset.name,
        "values": values,
        "library": library_root.display().to_string(),
    });
    let result = materialize_and_insert_motion(
        &attach,
        &scene_file,
        width,
        height,
        rate,
        &output,
        at,
        track,
        provenance,
        or_core::MediaGenerationKind::Asset,
        Some(asset.asset_id.clone()),
        generation_settings,
        json,
    )?;
    drop(scratch);
    if json {
        return Ok(json_string(result));
    }
    Ok(format!(
        "Inserted {} from the motion library as media {} on track {}.",
        asset.name,
        result
            .get("media_id")
            .and_then(Value::as_str)
            .unwrap_or("?"),
        result
            .get("track_id")
            .and_then(Value::as_str)
            .unwrap_or("?"),
    ))
}

fn motion_node_kind_label(kind: or_motion::MotionNodeKind) -> &'static str {
    match kind {
        or_motion::MotionNodeKind::Group => "group",
        or_motion::MotionNodeKind::Text => "text",
        or_motion::MotionNodeKind::Rectangle => "rectangle",
        or_motion::MotionNodeKind::Ellipse => "ellipse",
        or_motion::MotionNodeKind::Arrow => "arrow",
        or_motion::MotionNodeKind::Image => "image",
        or_motion::MotionNodeKind::Path => "path",
    }
}

/// Prints the evaluated node boxes, which is how an agent reads a scene's
/// composition instead of looking at a screenshot.
/// One laid-out text block: where its ink landed and what it says.
/// What a scene audit asks about a laid-out frame, answered from ink and boxes.
///
/// Deliberately narrow: only what a viewer would notice and an author can act on.
/// A background rectangle or a decorative glow reaches past every edge on purpose,
/// so shape bleed is not a finding — reading text that leaves the frame, a visible
/// text node that drew nothing, and two text blocks overlapping in the subtitle
/// band are.
fn scene_findings(
    nodes: &[serde_json::Value],
    canvas_width: u32,
    canvas_height: u32,
) -> Vec<serde_json::Value> {
    let mut findings = Vec::new();
    // The bottom tenth of the frame is where a caption track draws. A scene that
    // puts readable text there fights the subtitle for the same pixels.
    let band_top = f64::from(canvas_height) * 0.9;
    let mut text_boxes: Vec<TextInk> = Vec::new();
    for node in nodes {
        let Some(id) = node.get("node_id").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let is_text = node.get("kind").and_then(serde_json::Value::as_str) == Some("text");
        if node
            .get("draws_nothing")
            .and_then(serde_json::Value::as_bool)
            == Some(true)
        {
            findings.push(json!({ "node_id": id, "kind": "draws_nothing" }));
        }
        let Some(ink) = node.get("ink").filter(|ink| !ink.is_null()) else {
            continue;
        };
        let bounds = (
            ink.get("left").and_then(serde_json::Value::as_i64),
            ink.get("top").and_then(serde_json::Value::as_i64),
            ink.get("right").and_then(serde_json::Value::as_i64),
            ink.get("bottom").and_then(serde_json::Value::as_i64),
        );
        let (Some(left), Some(top), Some(right), Some(bottom)) = bounds else {
            continue;
        };
        if !is_text {
            continue;
        }
        let (left, top, right, bottom) = (
            i32::try_from(left).unwrap_or(0),
            i32::try_from(top).unwrap_or(0),
            i32::try_from(right).unwrap_or(0),
            i32::try_from(bottom).unwrap_or(0),
        );
        if ink
            .get("inside_canvas")
            .and_then(serde_json::Value::as_bool)
            == Some(false)
        {
            findings.push(json!({
                "node_id": id,
                "kind": "text_clipped_by_frame",
                "clipped_pixels": ink.get("clipped_pixels"),
                "ink": { "left": left, "top": top, "right": right, "bottom": bottom },
            }));
        }
        if f64::from(bottom) > band_top && top < canvas_height as i32 {
            findings.push(json!({
                "node_id": id,
                "kind": "text_in_subtitle_band",
                "band_top": band_top.round(),
                "ink": { "left": left, "top": top, "right": right, "bottom": bottom },
            }));
        }
        let text = node
            .get("text")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned();
        for other_ink in &text_boxes {
            let TextInk {
                node_id: other_id,
                bounds: other,
                text: other_text,
            } = other_ink;
            let overlap_x = left.max(other.0) < right.min(other.2);
            let overlap_y = top.max(other.1) < bottom.min(other.3);
            if overlap_x && overlap_y {
                findings.push(json!({
                    "node_id": id,
                    "kind": "text_overlaps_text",
                    "other_node_id": other_id,
                    "texts": [text, other_text],
                }));
            }
        }
        text_boxes.push(TextInk {
            node_id: id.to_owned(),
            bounds: (left, top, right, bottom),
            text,
        });
    }
    let _ = canvas_width;
    findings
}

/// Where each node's ink lands at [time], in canvas pixels.
///
/// Rasterises one transparent frame through the same renderer that draws the
/// scene, which is the only way to know where a glyph, an arc or a rotated card
/// actually put pixels. `Err` means the frame could not be drawn at all, and the
/// caller reports boxes without ink rather than failing the query.
fn scene_ink_at(
    scene: &or_motion::MotionScene,
    time: RationalTime,
) -> Result<std::collections::BTreeMap<String, or_render::InkExtent>, ()> {
    let frame = or_motion::evaluate_scene(scene, time).map_err(|_| ())?;
    let images = or_render::load_motion_scene_images(scene, Path::new(".")).map_err(|_| ())?;
    let (_canvas, ink) =
        or_render::rasterize_motion_frame_with_ink(&frame, &images).map_err(|_| ())?;
    Ok(ink)
}

/// Where every node's ink lands at one time, and what that says.
///
/// Extracted from `run_motion_layout` so the whole-animation sweep and the single-time
/// query answer from the SAME code. Two copies would drift, and the sweep is the one
/// anybody acts on — a per-time finding that the sweep cannot reproduce is worse than no
/// finding at all.
fn layout_nodes_at(
    scene: &or_motion::MotionScene,
    time: RationalTime,
) -> (Vec<serde_json::Value>, RationalTime, Vec<serde_json::Value>) {
    let boxes = or_motion::scene_node_boxes_at(scene, time);
    // Where the ink actually lands, measured from the same rasterizer that draws
    // the frame. The declared box above is a character-count estimate, so it
    // cannot answer "does this title leave the frame" or "does it sit in the
    // subtitle band" — questions a scene audit has to ask.
    let ink = scene_ink_at(scene, time).unwrap_or_default();
    let canvas_width = scene.canvas.width;
    let canvas_height = scene.canvas.height;
    let nodes: Vec<serde_json::Value> = boxes
        .into_iter()
        .map(|node| {
            let extent = ink.get(&node.node_id).copied();
            let bounds = extent.and_then(|extent| extent.bounds());
            // A node entirely outside the canvas can have ink the blend was
            // never even asked to paint, so `pixels == 0` on its own is both
            // "invisible" and "off screen". `clipped_pixels` separates them.
            let clipped = extent.map(|extent| extent.clipped_pixels).unwrap_or(0);
            let box_outside = node.position.x < 0.0
                || node.position.y < 0.0
                || node.position.x + node.size.width > f64::from(canvas_width)
                || node.position.y + node.size.height > f64::from(canvas_height);
            let mut value = serde_json::to_value(&node).expect("a node box is serializable");
            if let Some(object) = value.as_object_mut() {
                object.insert(
                    "ink".to_owned(),
                    match bounds {
                        Some((left, top, right, bottom)) => json!({
                            "left": left,
                            "top": top,
                            "right": right,
                            "bottom": bottom,
                            "pixels": extent.map(|extent| extent.pixels).unwrap_or(0),
                            "clipped_pixels": clipped,
                            "inside_canvas": left >= 0
                                && top >= 0
                                && right <= canvas_width as i32
                                && bottom <= canvas_height as i32,
                        }),
                        None => serde_json::Value::Null,
                    },
                );
                object.insert("box_outside_canvas".to_owned(), json!(box_outside));
                // A text node that should be visible and drew nothing is a
                // defect. An intentionally transparent node is not: opacity
                // is how a scene hides something, so it is excluded.
                object.insert(
                    "draws_nothing".to_owned(),
                    json!(
                        bounds.is_none()
                            && clipped == 0
                            && node.kind == or_motion::MotionNodeKind::Text
                            && node.opacity > 0.0
                            && !node.text.trim().is_empty()
                    ),
                );
            }
            value
        })
        .collect();
    let findings = scene_findings(&nodes, canvas_width, canvas_height);
    (nodes, time, findings)
}

/// A sweep of a scene's WHOLE animation, not one sampled instant.
///
/// The single-time `layout` query answers "what is wrong at 2.5 s", and a scene can be
/// clean at every timestamp somebody happened to type while a title walks off the frame
/// between two of them. This samples the duration at a stated rate and reports EVERY
/// finding with the time it first appears, because "the title leaves the frame" is not
/// actionable until it says when.
fn run_motion_audit(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--file", "--samples"], &[], json)?;
    let scene = read_motion_scene(&options, json)?;
    let samples = optional_u32(&options, "--samples", json)?.unwrap_or(24);
    if samples == 0 || samples > 2_000 {
        return Err(CliError::usage(
            json,
            "--samples must be between 1 and 2000",
        ));
    }
    let times = audit_sample_times(&scene, samples);
    let mut findings: Vec<serde_json::Value> = Vec::new();
    let mut seen: std::collections::BTreeSet<(String, String)> = std::collections::BTreeSet::new();
    // A character the bundled faces cannot draw leaves a GAP and nothing reports it:
    // shaping substitutes `.notdef`, which draws no ink. `motion validate` and the
    // materialiser both refuse such a scene already; the audit asks the SAME helper so
    // the three cannot disagree about which characters are unrenderable.
    for report in crate::renderable::unrenderable_text(&scene) {
        seen.insert((report.node_id.clone(), "unrenderable_text".to_owned()));
        findings.push(json!({
            "node_id": report.node_id,
            "kind": "unrenderable_text",
            "code_points": report
                .characters
                .iter()
                .map(|entry| entry.code_point.clone())
                .collect::<Vec<_>>(),
            // Same field as a swept finding: a reader that groups by
            // `first_seen_at` must not fall over on a finding that is true of
            // every instant.
            "first_seen_at": times.first().map(|time| rational_value(*time)),
        }));
    }
    for time in &times {
        let (nodes, _, at_findings) = layout_nodes_at(&scene, *time);
        let _ = nodes;
        for finding in at_findings {
            let key = (
                finding
                    .get("node_id")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                finding
                    .get("kind")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            );
            // One row per (node, kind): a title that leaves the frame for a second
            // would otherwise be reported once per sample, and a list of forty
            // identical rows is a list nobody reads to the end.
            if !seen.insert(key) {
                continue;
            }
            let mut finding = finding;
            if let Some(object) = finding.as_object_mut() {
                object.insert("first_seen_at".to_owned(), rational_value(*time));
            }
            findings.push(finding);
        }
    }
    if json {
        return Ok(json_string(json!({
            "scene_id": scene.scene_id,
            "name": scene.name,
            "duration": scene.duration,
            "canvas": scene.canvas,
            "samples": times.len(),
            "first_seen_at_note": "each finding names the first SAMPLE it appeared at, not the exact instant",
            "first_sample_at": times.first().map(|time| rational_value(*time)),
            "last_sample_at": times.last().map(|time| rational_value(*time)),
            "findings": findings,
        })));
    }
    let mut lines = vec![format!(
        "{}: {} sample(s) inside 0..{}/{}s",
        scene.name,
        times.len(),
        scene.duration.numerator(),
        scene.duration.denominator()
    )];
    if findings.is_empty() {
        lines.push("no findings".to_owned());
    }
    for finding in &findings {
        lines.push(format!(
            "  {} {} first at {}/{}s",
            finding
                .get("node_id")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("?"),
            finding
                .get("kind")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("?"),
            finding
                .get("first_seen_at")
                .and_then(|value| value.get("numerator"))
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0),
            finding
                .get("first_seen_at")
                .and_then(|value| value.get("denominator"))
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(1)
        ));
    }
    Ok(lines.join("\n"))
}

/// The times a sweep visits, EVERY one of them strictly inside `[0, duration)`.
///
/// The scene's interval excludes its end — `or motion evaluate --at DURATION` is refused
/// with `MOTION_TIME_OUT_OF_RANGE` — and a sample AT the end is not a frame any renderer
/// draws. The first version included it, and because the evaluator refused that instant
/// the ink lookup came back empty, so every text node was reported with a
/// `draws_nothing` finding that was an artefact of the sampler rather than a fact about
/// the scene. Dividing by `count` rather than `count - 1` keeps the last sample in.
fn audit_sample_times(scene: &or_motion::MotionScene, samples: u32) -> Vec<RationalTime> {
    // A thousand ticks per duration unit: a 6 s scene gets millisecond samples, and the
    // last one lands at 5.750 s rather than being truncated to a whole second by the
    // scene's own denominator of 1. Truncating there would make the sweep skip most of
    // the animation it exists to check.
    const TICKS: i64 = 1_000;
    // `RationalTime::new` takes `(i64, u32)`: the numerator is the clock, the
    // denominator is how finely it is divided.
    let denominator = scene.duration.denominator().max(1).saturating_mul(1_000);
    let total = scene.duration.numerator().max(0).saturating_mul(TICKS);
    let count = i64::from(samples).max(1);
    (0..count)
        .map(|index| {
            let numerator = total.saturating_mul(index) / count;
            RationalTime::new(numerator, denominator).unwrap_or(RationalTime::ZERO)
        })
        .collect()
}

fn run_motion_layout(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--file", "--at"], &[], json)?;
    let scene = read_motion_scene(&options, json)?;
    let time = match options.value("--at") {
        Some(value) => parse_cli_rational(
            value
                .to_str()
                .ok_or_else(|| CliError::usage(json, "--at must be valid UTF-8"))?,
            "--at",
            json,
        )?,
        None => RationalTime::ZERO,
    };
    if time.is_negative() || time >= scene.duration {
        return Err(CliError::usage(
            json,
            format!(
                "--at must be inside [0, {}/{}] s",
                scene.duration.numerator(),
                scene.duration.denominator()
            ),
        ));
    }
    if json {
        let (nodes, at, findings) = layout_nodes_at(&scene, time);
        return Ok(json_string(json!({
            "scene_id": scene.scene_id,
            "name": scene.name,
            "at": rational_value(at),
            "canvas": scene.canvas,
            "node_count": nodes.len(),
            "nodes": nodes,
            "findings": findings,
        })));
    }
    let boxes = or_motion::scene_node_boxes_at(&scene, time);
    let mut lines = vec![format!(
        "{} at {}/{}s on {}x{}: {} nodes",
        scene.name,
        time.numerator(),
        time.denominator(),
        scene.canvas.width,
        scene.canvas.height,
        boxes.len()
    )];
    for node in boxes {
        lines.push(format!(
            "{:indent$}{} {} at ({:.1}, {:.1}) {:.1}x{:.1} rotation {:.1} deg opacity {:.2}{}{}",
            "",
            node.node_id,
            motion_node_kind_label(node.kind),
            node.position.x,
            node.position.y,
            node.size.width,
            node.size.height,
            node.rotation_degrees,
            node.opacity,
            if node.text.is_empty() {
                String::new()
            } else {
                format!(" \"{}\"", node.text)
            },
            if node.animated { " [animated]" } else { "" },
            indent = node.depth * 2
        ));
    }
    Ok(lines.join("\n"))
}

/// Evaluates a scene at one exact time and prints the resolved instructions.
///
/// Nothing is rendered and no project is touched: this is the step a renderer
/// consumes, exposed so an agent can see exactly what would be drawn at a time.
fn run_motion_evaluate(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--file", "--at"], &[], json)?;
    let scene = read_motion_scene(&options, json)?;
    let at = required_name(&options, "--at", json)?;
    let time = parse_cli_rational(&at, "--at", json)?;
    let frame = or_motion::evaluate_scene(&scene, time)
        .map_err(|error| CliError::motion_evaluation(error, json))?;
    if json {
        return Ok(json_string(
            serde_json::to_value(&frame).expect("a frame is serializable"),
        ));
    }
    let mut lines = vec![format!(
        "{} at {}/{}s: {} instructions on {}x{}",
        scene.name,
        time.numerator(),
        time.denominator(),
        frame.instructions.len(),
        frame.canvas.width,
        frame.canvas.height
    )];
    for instruction in &frame.instructions {
        lines.push(format!(
            "{:indent$}{} {} at ({:.1}, {:.1}) opacity {:.2}{}",
            "",
            instruction.node_id,
            match instruction.kind {
                or_motion::MotionNodeKind::Group => "group",
                or_motion::MotionNodeKind::Text => "text",
                or_motion::MotionNodeKind::Rectangle => "rectangle",
                or_motion::MotionNodeKind::Ellipse => "ellipse",
                or_motion::MotionNodeKind::Arrow => "arrow",
                or_motion::MotionNodeKind::Image => "image",
                or_motion::MotionNodeKind::Path => "path",
            },
            instruction.position.x,
            instruction.position.y,
            instruction.opacity,
            instruction
                .text
                .as_ref()
                .map(|text| format!(" \"{text}\""))
                .unwrap_or_default(),
            indent = instruction.depth * 2
        ));
    }
    Ok(lines.join("\n"))
}

/// Builds a MotionScene from a code artifact.
///
/// The sample is untrusted input: the tokeniser is a bounded lexical scan, nothing
/// executes it, and the scene it produces is ordinary canonical data that validates,
/// evaluates and renders through the same paths as a hand-authored one.
fn run_motion_from_code(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &[
            "--source",
            "--output",
            "--title",
            "--font-size",
            "--width",
            "--height",
        ],
        &[],
        json,
    )?;
    let source_path = required_path(&options, "--source", json)?;
    let output = required_path(&options, "--output", json)?;
    let bytes = std::fs::read(&source_path)
        .map_err(|error| CliError::usage(json, format!("the source could not be read: {error}")))?;
    let language = or_motion::CodeLanguage::from_path(&source_path.display().to_string());
    let title = match options.value("--title") {
        Some(value) => value.to_string_lossy().into_owned(),
        None => source_path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Code".to_owned()),
    };
    let mut scene_options = or_motion::CodeSceneOptions {
        title,
        ..or_motion::CodeSceneOptions::default()
    };
    if let Some(value) = options.value("--font-size") {
        scene_options.font_size = value
            .to_str()
            .and_then(|text| text.parse::<f64>().ok())
            .filter(|size| *size > 0.0)
            .ok_or_else(|| CliError::usage(json, "--font-size must be a positive number"))?;
    }
    let width = parse_positive_u32(&options, "--width", json)?;
    let height = parse_positive_u32(&options, "--height", json)?;
    if let Some(width) = width {
        scene_options.canvas.width = width;
    }
    if let Some(height) = height {
        scene_options.canvas.height = height;
    }

    let scene = or_motion::scene_from_source(&bytes, language, &scene_options)
        .map_err(|error| CliError::code_scene(error, json))?;
    let validation = or_motion::validate_scene(&scene);
    if !validation.ok {
        // A scene this command builds failing its own validator is a defect, not a
        // caller error, so it is reported as a generation failure with the codes.
        return Err(CliError::new(
            5,
            json,
            "motion_scene",
            "CODE_SCENE_INVALID",
            format!(
                "the generated scene does not validate: {}",
                validation
                    .errors
                    .iter()
                    .map(|error| error.code.clone())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    }
    let encoded = serde_json::to_vec_pretty(&scene).map_err(|error| {
        CliError::usage(json, format!("the scene could not be encoded: {error}"))
    })?;
    std::fs::write(&output, &encoded).map_err(|error| {
        CliError::usage(json, format!("the scene could not be written: {error}"))
    })?;
    let inspection = or_motion::inspect_motion_scene(&scene);
    if json {
        return Ok(json_string(serde_json::json!({
            "scene_id": scene.scene_id,
            "language": language.name(),
            "output": output.display().to_string(),
            "bytes_written": encoded.len(),
            "node_count": inspection.node_count,
            "duration_milliseconds": inspection.duration_milliseconds,
            "validation_ok": inspection.validation.ok,
        })));
    }
    Ok(format!(
        "Wrote {} ({} nodes, {} ms) from {} as {}",
        output.display(),
        inspection.node_count,
        inspection.duration_milliseconds,
        source_path.display(),
        language.name()
    ))
}

/// Renders one still frame of a scene to a PNG.
///
/// A still is what this verb can honestly produce on its own: encoding a sequence
/// needs the export pipeline, and that pipeline lives in the application layer
/// (`or_render`'s frame sequence and the export writer, meeting in the bridge), so
/// `or motion materialize` asks a running host for it rather than growing a second
/// copy here.
///
/// This comment used to say the CLI linked no FFmpeg at all, on the grounds that
/// the release CLI archives ship `or` without the shared libraries. That stopped
/// being true when `or session serve` began attaching the real export and motion
/// handlers — `or_cli` links `or_app_bridge`, which links the media stack, and the
/// bundled `or` is staged alongside the libraries it needs. The claim that survived
/// is the narrower one above.
fn run_motion_render(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--file", "--at", "--output"], &[], json)?;
    let scene = read_motion_scene(&options, json)?;
    let scene_path = required_path(&options, "--file", json)?;
    let output = required_path(&options, "--output", json)?;
    let at = required_name(&options, "--at", json)?;
    let time = parse_cli_rational(&at, "--at", json)?;
    let base = scene_path.parent().unwrap_or_else(|| Path::new("."));
    let images = or_render::load_motion_scene_images(&scene, base)
        .map_err(|error| CliError::new(4, json, "motion_image", error.code(), error.to_string()))?;
    let frame = or_motion::evaluate_scene(&scene, time)
        .map_err(|error| CliError::motion_evaluation(error, json))?;
    let canvas = or_render::rasterize_motion_frame_with_images(&frame, &images)
        .map_err(|error| CliError::motion_raster(error, json))?;
    let png = or_render::encode_png(canvas.width(), canvas.height(), canvas.pixels())
        .map_err(|error| CliError::motion_raster(error, json))?;
    std::fs::write(&output, &png).map_err(|error| {
        CliError::usage(json, format!("the frame could not be written: {error}"))
    })?;
    if json {
        return Ok(json_string(serde_json::json!({
            "scene_id": scene.scene_id,
            "kind": "still",
            "at": {"numerator": time.numerator(), "denominator": time.denominator()},
            "output": output.display().to_string(),
            "width": canvas.width(),
            "height": canvas.height(),
            "bytes_written": png.len(),
            "instructions": frame.instructions.len(),
        })));
    }
    Ok(format!(
        "Wrote {} ({}x{}, {} bytes) for {} at {}/{}s",
        output.display(),
        canvas.width(),
        canvas.height(),
        png.len(),
        scene.name,
        time.numerator(),
        time.denominator()
    ))
}

/// `or effects` — the effect and transition catalogue, and a preview picture for
/// any entry.
///
/// The catalogue is data, so the CLI, the app and an agent answer "what can I
/// apply, and what does it look like" from one place. A swatch is drawn by the
/// renderer's own effect path, which is the only way a preview cannot promise
/// something the export will not do.
/// The lookup tables a project can apply.
/// `or motion asset` — the app-level motion library (ADR 0010).
///
/// The library is a plain directory; these verbs are pure reads and writes of it.
/// They never open a project, render frames, or contact a provider.
fn run_motion_asset(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            "expected motion asset list, validate, save, instantiate, remove or import",
        ));
    };
    match action {
        "list" => run_motion_asset_list(&args[1..], json),
        "validate" => run_motion_asset_validate(&args[1..], json),
        "save" => run_motion_asset_save(&args[1..], json),
        "instantiate" => run_motion_asset_instantiate(&args[1..], json),
        "remove" => run_motion_asset_remove(&args[1..], json),
        "import" => run_motion_asset_import(&args[1..], json),
        "insert" => run_motion_asset_insert(&args[1..], json),
        _ => Err(CliError::usage(
            json,
            format!(
                "unknown motion asset action; expected {}",
                join_actions(MOTION_ASSET_ACTIONS)
            ),
        )),
    }
}

fn run_motion_asset_list(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--library", "--attach"], &[], json)?;
    let library = open_motion_library(&options, json)?;
    let entries = library
        .list()
        .map_err(|error| CliError::motion_library(error, json))?;
    if json {
        return Ok(json_string(json!({
            "library": library.root().display().to_string(),
            "count": entries.len(),
            "entries": entries,
        })));
    }
    if entries.is_empty() {
        return Ok(format!("No motion assets in {}", library.root().display()));
    }
    Ok(entries
        .into_iter()
        .map(|entry| {
            format!(
                "{}  {:<10}  {:<8}  {}",
                entry.asset_id,
                entry.category.as_str(),
                entry.kind.as_str(),
                entry.name
            )
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

fn run_motion_asset_validate(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--file"], &[], json)?;
    let asset = read_motion_asset(&options, json)?;
    let validation = or_motion::validate_motion_asset(&asset);
    if json {
        return Ok(json_string(
            serde_json::to_value(&validation).expect("validation is serializable"),
        ));
    }
    if validation.ok {
        Ok(format!("{} is a valid MotionAsset", asset.name))
    } else {
        Ok(validation
            .errors
            .iter()
            .map(|error| format!("{} {} {}", error.code, error.path, error.message))
            .collect::<Vec<_>>()
            .join("\n"))
    }
}

/// Wraps an authored scene as a library asset document.
///
/// One builder rather than two: `motion publish` and `motion asset save` both
/// turn a scene into a library entry, and a second copy of these fourteen fields
/// is how the two paths drift into storing different metadata for the same scene.
/// The preview is optional because a library may be read-only or full; an entry
/// without one is still insertable.
fn scene_asset_document(
    scene: &or_motion::MotionScene,
    name: String,
    category: Option<or_motion::MotionAssetCategory>,
    library: &or_motion::MotionLibrary,
) -> or_motion::MotionAssetDocument {
    let asset_id = or_motion::new_motion_asset_id();
    let preview = (|| {
        let frame = or_motion::evaluate_scene(scene, RationalTime::ZERO).ok()?;
        let canvas = or_render::rasterize_motion_frame(&frame).ok()?;
        let png = or_render::encode_png(canvas.width(), canvas.height(), canvas.pixels()).ok()?;
        library.write_preview(&asset_id, &png).ok()
    })();
    let classification =
        or_motion::classify_motion_asset(&name, &[], or_motion::MotionAssetKind::Scene, category);
    or_motion::MotionAssetDocument {
        format: or_motion::MOTION_ASSET_FORMAT.to_owned(),
        schema_version: or_motion::MOTION_ASSET_SCHEMA_VERSION,
        asset_id,
        name,
        category: classification.category,
        category_source: classification.source,
        tags: Vec::new(),
        kind: or_motion::MotionAssetKind::Scene,
        canvas: scene.canvas,
        duration: scene.duration,
        parameters: Vec::new(),
        scene: Some(or_motion::MotionAssetPayload {
            assets: Vec::new(),
            nodes: scene.nodes.clone(),
            animations: scene.animations.clone(),
            camera: scene.camera.clone(),
        }),
        preset: None,
        image: None,
        preview,
    }
}

/// Saves a motion asset into the library.
///
/// `--file` takes either an asset document or an authored scene. Both belong in
/// the library and both are what a caller actually has: a scene is the thing a
/// person writes, and requiring them to hand-build the asset envelope around it
/// was a corner of this verb that only the MCP server could reach — so an agent
/// with a scene had to use a tool that no longer exists.
fn run_motion_asset_save(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &["--library", "--attach", "--file", "--category", "--name"],
        &[],
        json,
    )?;
    let path = required_path(&options, "--file", json)?;
    let bytes = std::fs::read(&path)
        .map_err(|error| CliError::usage(json, format!("the file could not be read: {error}")))?;
    // The library is opened first: a scene is turned into an asset document by
    // writing its preview through it, so the handle is needed either way.
    let library = open_motion_library(&options, json)?;
    let asset = match or_motion::parse_motion_asset(&bytes) {
        Ok(asset) => asset,
        Err(asset_error) => {
            // Not an asset document. It may be a scene, which is the other thing
            // a person hands this verb. A scene that does not parse either is
            // reported as the asset error, because that is what `--file` was
            // documented to take.
            let scene = or_motion::parse_motion_scene(&bytes)
                .map_err(|_| CliError::motion_asset(asset_error, json))?;
            let mut validation = or_motion::validate_scene(&scene);
            crate::renderable::with_unrenderable_text(&scene, &mut validation);
            if !validation.ok {
                return Err(CliError::usage(
                    json,
                    format!(
                        "the scene does not validate: {}",
                        validation
                            .errors
                            .iter()
                            .map(|error| error.code.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                ));
            }
            if !scene.assets.is_empty() {
                return Err(CliError::usage(
                    json,
                    "a scene with image assets is saved from the app; this verb accepts vector scenes",
                ));
            }
            let name = options
                .value("--name")
                .map(|value| value.to_string_lossy().into_owned())
                .unwrap_or_else(|| scene.name.clone());
            let category = match options.value("--category") {
                Some(value) => Some(parse_motion_category(value, json)?),
                None => None,
            };
            scene_asset_document(&scene, name, category, &library)
        }
    };
    let category = match options.value("--category") {
        Some(value) => Some(parse_motion_category(value, json)?),
        None => None,
    };
    let entry = library
        .save(&asset, category)
        .map_err(|error| CliError::motion_library(error, json))?;
    if json {
        return Ok(json_string(json!({
            "library": library.root().display().to_string(),
            "motion_asset": entry,
        })));
    }
    Ok(format!(
        "Saved {} ({}, {}, classified by {}) to {}",
        entry.name,
        entry.category.as_str(),
        entry.kind.as_str(),
        entry.category_source.as_str(),
        library.root().display()
    ))
}

fn run_motion_asset_instantiate(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &[
            "--library",
            "--attach",
            "--id",
            "--values",
            "--output",
            "--scene-id",
            "--name",
        ],
        &[],
        json,
    )?;
    let library = open_motion_library(&options, json)?;
    let asset_id = required_name(&options, "--id", json)?;
    let asset = library
        .load(&asset_id)
        .map_err(|error| CliError::motion_library(error, json))?;
    let overrides = match options.value("--values") {
        Some(value) => parse_motion_values(value, json)?,
        None => BTreeMap::new(),
    };
    let scene_id = match options.value("--scene-id") {
        Some(value) => value
            .to_str()
            .map(str::to_owned)
            .ok_or_else(|| CliError::usage(json, "--scene-id must be valid UTF-8"))?,
        None => or_motion::new_motion_asset_id(),
    };
    let name = options
        .value("--name")
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_default();
    let output = required_path(&options, "--output", json)?;
    let scene = or_motion::instantiate_motion_asset(&asset, &overrides, &scene_id, &name)
        .map_err(|error| CliError::motion_asset(error, json))?;
    // The instantiated scene names its pictures RELATIVE TO ITSELF, and the library's
    // copies live under the library root. Writing the scene alone produced a document
    // that could not render anywhere but inside the library: every `motion render` on it
    // answered `MOTION_IMAGE_MISSING_ASSET` for a picture the person could see in the
    // library. `prepare_scene_assets` is the door that stages them — including a
    // sequence's whole folder — so the scene is portable the moment it is written.
    let directory = output
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let scene = library
        .prepare_scene_assets(&scene, &directory)
        .map_err(|error| CliError::motion_library(error, json))?;
    let mut encoded = serde_json::to_vec_pretty(&scene).map_err(|error| {
        CliError::usage(json, format!("the scene could not be encoded: {error}"))
    })?;
    encoded.push(b'\n');
    std::fs::write(&output, &encoded).map_err(|error| {
        CliError::usage(json, format!("the scene could not be written: {error}"))
    })?;
    let inspection = or_motion::inspect_motion_scene(&scene);
    if json {
        return Ok(json_string(json!({
            "asset_id": asset.asset_id,
            "scene_id": scene.scene_id,
            "output": output.display().to_string(),
            "bytes_written": encoded.len(),
            "node_count": inspection.node_count,
            "duration_milliseconds": inspection.duration_milliseconds,
            "validation_ok": inspection.validation.ok,
        })));
    }
    Ok(format!(
        "Instantiated {} as {} ({} nodes, {} ms)",
        asset.name, scene.scene_id, inspection.node_count, inspection.duration_milliseconds
    ))
}

fn run_motion_asset_remove(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--library", "--attach", "--id"], &[], json)?;
    let library = open_motion_library(&options, json)?;
    let asset_id = required_name(&options, "--id", json)?;
    let removed = library
        .remove(&asset_id)
        .map_err(|error| CliError::motion_library(error, json))?;
    if json {
        return Ok(json_string(
            json!({"asset_id": asset_id, "removed": removed}),
        ));
    }
    Ok(if removed {
        format!("Removed {asset_id} from {}", library.root().display())
    } else {
        format!("No asset in {} has id {asset_id}", library.root().display())
    })
}

fn run_motion_asset_import(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &[
            "--library",
            "--attach",
            "--source",
            "--name",
            "--category",
            "--tags",
            "--width",
            "--height",
            "--seconds",
            "--frames",
            "--pattern",
            "--frame-rate",
            "--first-frame",
        ],
        &[],
        json,
    )?;
    let library = open_motion_library(&options, json)?;
    let source = required_path(&options, "--source", json)?;
    let width = parse_positive_u32(&options, "--width", json)?.unwrap_or(1920);
    let height = parse_positive_u32(&options, "--height", json)?.unwrap_or(1080);
    let seconds = parse_positive_u32(&options, "--seconds", json)?.unwrap_or(5);
    let duration = RationalTime::new(i64::from(seconds), 1)
        .map_err(|_| CliError::usage(json, "--seconds is not a valid duration"))?;
    let name = options
        .value("--name")
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_default();
    let category = match options.value("--category") {
        Some(value) => Some(parse_motion_category(value, json)?),
        None => None,
    };
    let tags = options
        .value("--tags")
        .map(|value| {
            value
                .to_string_lossy()
                .split(',')
                .map(str::trim)
                .filter(|tag| !tag.is_empty())
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    // `--frames N` turns the verb from "one picture" into "a sequence", because the two
    // differ only in what the source IS: a file becomes an image, a folder of numbered
    // files becomes an animation, and the person already knows which they have. Requiring a
    // separate verb would make them choose between two words for one decision.
    if let Some(frames) = parse_positive_u32(&options, "--frames", json)? {
        let pattern = options
            .value("--pattern")
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_else(|| "frame-%04d.png".to_owned());
        let rate = options
            .value("--frame-rate")
            .map(|value| {
                let text = value
                    .to_str()
                    .ok_or_else(|| CliError::usage(json, "--frame-rate must be valid UTF-8"))?;
                parse_cli_rate(text, "--frame-rate", json)
            })
            .transpose()?
            .unwrap_or_else(|| RationalRate::new(30, 1).expect("30/1 is a rate"));
        let first_index = parse_positive_u32(&options, "--first-frame", json)?.unwrap_or(0);
        let document = library
            .import_sequence(or_motion::MotionSequenceImport {
                source: &source,
                name: &name,
                category: None,
                tags,
                canvas: or_motion::MotionCanvas { width, height },
                duration,
                frames: &or_motion::MotionAssetFrames {
                    count: frames,
                    frame_rate_numerator: rate.numerator(),
                    frame_rate_denominator: rate.denominator(),
                    pattern,
                },
                first_index,
            })
            .map_err(|error| CliError::motion_library(error, json))?;
        let entry = or_motion::MotionLibraryEntry::from(&document);
        if json {
            return Ok(json_string(json!({
                "library": library.root().display().to_string(),
                "motion_asset": entry,
                "frames": frames,
            })));
        }
        return Ok(format!(
            "Imported {} frames from {} as {} ({} {}) into {}",
            frames,
            source.display(),
            entry.name,
            entry.category.as_str(),
            entry.kind.as_str(),
            library.root().display()
        ));
    }
    let asset = library
        .import_image(or_motion::MotionImageImport {
            source: &source,
            name: &name,
            category,
            tags,
            canvas: or_motion::MotionCanvas { width, height },
            duration,
        })
        .map_err(|error| CliError::motion_library(error, json))?;
    let entry = or_motion::MotionLibraryEntry::from(&asset);
    if json {
        return Ok(json_string(json!({
            "library": library.root().display().to_string(),
            "motion_asset": entry,
        })));
    }
    Ok(format!(
        "Imported {} as {} ({} {}, classified by {}) into {}",
        source.display(),
        entry.name,
        entry.category.as_str(),
        entry.kind.as_str(),
        entry.category_source.as_str(),
        library.root().display()
    ))
}

/// Opens the app-level motion library.
///
/// `--library` names it directly; otherwise the pointer given with `--attach`
/// supplies the recorded path, which is how the workspace `project.json` makes
/// the asset verbs work without repeating the folder on every call.
fn open_motion_library(
    options: &Options,
    json: bool,
) -> Result<or_motion::MotionLibrary, CliError> {
    let path = match (
        options.optional_path("--library"),
        options.optional_path("--attach"),
    ) {
        (Some(path), _) => path,
        (None, Some(attach)) => motion_library_from_pointer(&attach).ok_or_else(|| {
            CliError::usage(
                json,
                format!(
                    "{} records no motion library; pass --library PATH",
                    attach.display()
                ),
            )
        })?,
        (None, None) => {
            return Err(CliError::usage(
                json,
                "pass --library PATH, or --attach a session pointer that records the library",
            ));
        }
    };
    or_motion::MotionLibrary::open(&path).map_err(|error| CliError::motion_library(error, json))
}

fn read_motion_asset(
    options: &Options,
    json: bool,
) -> Result<or_motion::MotionAssetDocument, CliError> {
    let path = required_path(options, "--file", json)?;
    let bytes = std::fs::read(&path)
        .map_err(|error| CliError::usage(json, format!("the asset could not be read: {error}")))?;
    or_motion::parse_motion_asset(&bytes).map_err(|error| CliError::motion_asset(error, json))
}

fn parse_motion_category(
    value: &OsStr,
    json: bool,
) -> Result<or_motion::MotionAssetCategory, CliError> {
    value
        .to_str()
        .and_then(or_motion::MotionAssetCategory::parse)
        .ok_or_else(|| {
            CliError::usage(
                json,
                "--category must be one of background, people, nature, animal, vehicle, object, text, shape, icon, chart, effect or motion",
            )
        })
}

fn parse_motion_values(
    value: &OsStr,
    json: bool,
) -> Result<BTreeMap<String, or_motion::MotionParameterValue>, CliError> {
    let text = value
        .to_str()
        .ok_or_else(|| CliError::usage(json, "--values must be valid UTF-8"))?;
    serde_json::from_str(text).map_err(|error| {
        CliError::usage(
            json,
            format!("--values must be a JSON object of parameter values: {error}"),
        )
    })
}

fn read_motion_scene(options: &Options, json: bool) -> Result<or_motion::MotionScene, CliError> {
    let path = required_path(options, "--file", json)?;
    let bytes = std::fs::read(&path)
        .map_err(|error| CliError::usage(json, format!("the scene could not be read: {error}")))?;
    or_motion::parse_motion_scene(&bytes).map_err(|error| CliError::motion(error, json))
}

fn run_motion_validate(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--file"], &[], json)?;
    let scene = read_motion_scene(&options, json)?;
    let mut validation = or_motion::validate_scene(&scene);
    crate::renderable::with_unrenderable_text(&scene, &mut validation);
    if json {
        return Ok(json_string(
            serde_json::to_value(&validation).expect("validation is serializable"),
        ));
    }
    if validation.ok {
        Ok(format!("{} is a valid MotionScene", scene.name))
    } else {
        Ok(validation
            .errors
            .iter()
            .map(|error| format!("{} {} {}", error.code, error.path, error.message))
            .collect::<Vec<_>>()
            .join("\n"))
    }
}

fn run_motion_inspect(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--file"], &[], json)?;
    let scene = read_motion_scene(&options, json)?;
    let inspection = or_motion::inspect_motion_scene(&scene);
    if json {
        return Ok(json_string(
            serde_json::to_value(&inspection).expect("inspection is serializable"),
        ));
    }
    Ok(format!(
        "{} ({}): {} nodes, {} assets, {} animations, {} keyframes, {} ms at {}x{}, {}",
        inspection.name,
        inspection.scene_id,
        inspection.node_count,
        inspection.asset_count,
        inspection.animation_count,
        inspection.keyframe_count,
        inspection.duration_milliseconds,
        inspection.canvas_width,
        inspection.canvas_height,
        if inspection.validation.ok {
            "valid".to_owned()
        } else {
            format!("{} problems", inspection.validation.errors.len())
        }
    ))
}
