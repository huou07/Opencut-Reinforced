use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use or_core::{
    AssistantSessionsView, AuthoringBundleSummary, BundleSourceKind, BundleVerification, MediaItem,
    PortableQueryResult, ProjectAssistantEntry, ProjectAssistantRole, ProjectAssistantSession,
};
use std::time::{SystemTime, UNIX_EPOCH};

const SOURCE_ACTIONS: [&str; 5] = ["list", "read", "write", "extract", "sync"];
const SESSION_ACTIONS: [&str; 4] = ["list", "read", "import", "remove"];
const BUNDLE_ACTIONS: [&str; 1] = ["verify"];

fn portable_of<'a>(
    result: &'a or_core::QueryResult,
    json: bool,
) -> Result<&'a PortableQueryResult, CliError> {
    result.portable.as_deref().ok_or_else(|| {
        CliError::operation_message(json, "the project query returned no portable data")
    })
}

fn resolve_project_file(target: &Path, attached: bool, json: bool) -> Result<PathBuf, CliError> {
    if !attached {
        return Ok(target.to_path_buf());
    }
    let text =
        std::fs::read_to_string(target).map_err(|error| CliError::io_at(error, target, json))?;
    let value: Value = serde_json::from_str(&text).map_err(|_| {
        CliError::usage(json, "--attach must be a session pointer with project_path")
    })?;
    let project = value
        .get("project_path")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            CliError::usage(
                json,
                "this operation needs a session pointer carrying project_path so it can read the project file",
            )
        })?;
    Ok(PathBuf::from(project))
}

fn context_markdown(result: &or_core::QueryResult, json: bool) -> Result<String, CliError> {
    let portable = portable_of(result, json)?;
    let context = portable.agent_context.as_ref().ok_or_else(|| {
        CliError::operation_message(json, "project.agent_context returned no context")
    })?;
    if json {
        Ok(json_string(
            serde_json::to_value(result).expect("query result is serializable"),
        ))
    } else {
        Ok(context.markdown.clone())
    }
}

pub(super) fn run_project_context(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--file", "--attach"], &[], json)?;
    let (path, attached) = project_path(&options, json)?;
    let result = timeline_query(&path, attached, "project.agent_context", json!({}), json)?;
    context_markdown(&result, json)
}

pub(super) fn run_project_context_note(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(
        args,
        &["--file", "--attach", "--set", "--append", "--from"],
        &["--clear"],
        json,
    )?;
    let (path, attached) = project_path(&options, json)?;
    let clear = options.flag("--clear");
    if clear {
        if options.value("--set").is_some()
            || options.value("--append").is_some()
            || options.value("--from").is_some()
        {
            return Err(CliError::usage(
                json,
                "choose exactly one of --set, --append, --from or --clear",
            ));
        }
        let result = timeline_mutation(
            &path,
            attached,
            "project.agent_context.notes",
            json!({"mode": "clear"}),
            json,
        )?;
        return Ok(if json {
            json_string(json!({"command": result}))
        } else {
            format!(
                "Agent Context notes cleared at revision {}.",
                result.after_revision
            )
        });
    }
    let (mode, text) = if let Some(value) = options.value("--set") {
        (
            "replace",
            value
                .to_str()
                .ok_or_else(|| CliError::usage(json, "--set must be valid UTF-8"))?
                .to_owned(),
        )
    } else if let Some(value) = options.value("--append") {
        (
            "append",
            value
                .to_str()
                .ok_or_else(|| CliError::usage(json, "--append must be valid UTF-8"))?
                .to_owned(),
        )
    } else if let Some(path) = options.optional_path("--from") {
        let text =
            std::fs::read_to_string(&path).map_err(|error| CliError::io_at(error, &path, json))?;
        ("replace", text)
    } else {
        return Err(CliError::usage(
            json,
            "pass --set, --append, --from or --clear",
        ));
    };
    let result = timeline_mutation(
        &path,
        attached,
        "project.agent_context.notes",
        json!({"mode": mode, "text": text}),
        json,
    )?;
    Ok(if json {
        json_string(json!({"command": result}))
    } else {
        format!(
            "Agent Context notes {} at revision {}.",
            if result.changed {
                "updated"
            } else {
                "unchanged"
            },
            result.after_revision
        )
    })
}

fn context_summary(context: &or_core::ProjectAgentContext, in_sync: Option<bool>) -> String {
    format!(
        "Agent Context at revision {} ({}) — {}{}",
        context.generated_revision.value(),
        if in_sync == Some(true) {
            "in sync"
        } else {
            "STALE"
        },
        context.data.summary,
        if context.data.sources.is_empty() {
            String::new()
        } else {
            format!("; {} bundled source(s)", context.data.sources.len())
        }
    )
}

fn sync_portable_result(
    path: &Path,
    attached: bool,
    bundle_query: bool,
    json: bool,
) -> Result<or_core::QueryResult, CliError> {
    if attached {
        let client = attached_client(path, json)?;
        let description = client
            .describe()
            .map_err(|error| CliError::ipc(error, json))?;
        let request = command_request(
            "project.agent_context.refresh",
            description.project_id,
            description.project_instance_id,
            description.project_revision,
            json!({}),
            json,
        )?;
        // Refresh the in-memory generated context, then save: the host's save
        // also re-scans the local authoring sources and writes the bundle once.
        let _ = expect_remote_command(
            client
                .application(ApplicationRequest::Command(request))
                .map_err(|error| CliError::ipc(error, json))?,
            json,
        )?;
        client.save().map_err(|error| CliError::ipc(error, json))?;
        let query_id = if bundle_query {
            "project.authoring_bundle"
        } else {
            "project.agent_context"
        };
        let request = timeline_query_request(
            query_id,
            description.project_id,
            description.project_instance_id,
            json!({}),
            json,
        )?;
        let result = expect_remote_query(
            client
                .application(ApplicationRequest::Query(request))
                .map_err(|error| CliError::ipc(error, json))?,
            json,
        )?;
        Ok(result)
    } else {
        let mut session =
            ProjectFileSession::open(path).map_err(|error| CliError::file(error, json))?;
        session
            .save()
            .map_err(|error| CliError::file(error, json))?;
        let query_id = if bundle_query {
            "project.authoring_bundle"
        } else {
            "project.agent_context"
        };
        let request = timeline_query_request(
            query_id,
            session.session().project_id(),
            session.session().project_instance_id(),
            json!({}),
            json,
        )?;
        expect_query(
            session.handle_application_request(ApplicationRequest::Query(request)),
            json,
        )
    }
}

pub(super) fn run_project_context_sync(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--file", "--attach"], &[], json)?;
    let (path, attached) = project_path(&options, json)?;
    let result = sync_portable_result(&path, attached, false, json)?;
    if json {
        return Ok(json_string(
            serde_json::to_value(&result).expect("result is serializable"),
        ));
    }
    let portable = portable_of(&result, json)?;
    let context = portable.agent_context.as_ref().ok_or_else(|| {
        CliError::operation_message(json, "project.agent_context returned no context")
    })?;
    Ok(context_summary(context, portable.context_in_sync))
}

pub(super) fn run_project_outline(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &["--file", "--attach"], &[], json)?;
    let (path, attached) = project_path(&options, json)?;
    let result = timeline_query(&path, attached, "project.agent_context", json!({}), json)?;
    if json {
        return Ok(json_string(
            serde_json::to_value(&result).expect("result is serializable"),
        ));
    }
    let portable = portable_of(&result, json)?;
    let context = portable.agent_context.as_ref().ok_or_else(|| {
        CliError::operation_message(json, "project.agent_context returned no context")
    })?;
    let data = &context.data;
    let mut lines = vec![
        format!(
            "Project: {} (revision {})",
            data.name,
            data.revision.value()
        ),
        format!("Summary: {}", data.summary),
    ];
    if !data.markers.is_empty() {
        lines.push(format!("Markers: {}", data.markers.join("; ")));
    }
    if !data.visible_text.is_empty() {
        lines.push(format!("Visible text: {}", data.visible_text.join(" | ")));
    }
    for scene in &data.scenes {
        lines.push(format!(
            "Scene {} — {} ({}..{}, {}, {} clip(s))",
            scene.index,
            scene.title,
            format_time_brief_cli(scene.start),
            format_time_brief_cli(
                scene
                    .start
                    .checked_add(scene.duration)
                    .unwrap_or(scene.start)
            ),
            format_time_exact_cli(scene.duration),
            scene.clips.len()
        ));
        for clip in &scene.clips {
            let mut part = format!(
                "  - {} clip {} on {:?} track {} at {} ({})",
                clip.kind,
                clip.clip_id,
                clip.track_kind,
                clip.track_id,
                format_time_brief_cli(clip.start),
                format_time_exact_cli(clip.duration)
            );
            if let Some(media) = &clip.media_name {
                part.push_str(&format!("; media {media}"));
            }
            if let Some(source) = &clip.source_id {
                part.push_str(&format!("; source {source}"));
            }
            if let Some(text) = &clip.text {
                part.push_str(&format!("; text \"{text}\""));
            }
            lines.push(part);
        }
    }
    for source in &data.sources {
        lines.push(format!(
            "Source {} [{}] {} ({}, {} bytes, media: {}, clips: {})",
            source.source_id,
            source.kind.wire_name(),
            source.path,
            source.role.wire_name(),
            source.size_bytes,
            source
                .media_ids
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(","),
            source
                .clip_ids
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(",")
        ));
    }
    if !data.session_summaries.is_empty() {
        lines.push(format!(
            "Assistant sessions: {}",
            data.session_summaries
                .iter()
                .map(|session| format!("{} ({})", session.title, session.session_id))
                .collect::<Vec<_>>()
                .join("; ")
        ));
    }
    if !data.open_items.is_empty() {
        lines.push(format!("Open items: {}", data.open_items.join("; ")));
    }
    Ok(lines.join("\n"))
}

fn format_time_exact_cli(time: or_core::RationalTime) -> String {
    format!("{}/{} s", time.numerator(), time.denominator())
}

fn format_time_brief_cli(time: or_core::RationalTime) -> String {
    let seconds = time.numerator() as f64 / f64::from(time.denominator().max(1));
    let minutes = (seconds / 60.0).floor() as u64;
    let remainder = seconds - minutes as f64 * 60.0;
    format!("{minutes:02}:{remainder:06.3}")
}

fn bundle_summary_lines(summary: &AuthoringBundleSummary) -> Vec<String> {
    let mut lines = vec![format!(
        "Bundle {} v{}: {} source(s), {} blob(s), {} missing dependency(ies), {} external media item(s)",
        summary.format,
        summary.schema_version,
        summary.manifest.sources.len(),
        summary.blob_count,
        summary.manifest.missing_dependencies.len(),
        summary.manifest.external_media.len()
    )];
    for source in &summary.manifest.sources {
        let media: Vec<String> = summary
            .manifest
            .relationships
            .iter()
            .filter(|relation| relation.source_id == source.id)
            .filter_map(|relation| relation.media_id.map(|id| id.to_string()))
            .collect();
        let clips: Vec<String> = summary
            .manifest
            .relationships
            .iter()
            .filter(|relation| relation.source_id == source.id)
            .flat_map(|relation| relation.clip_ids.iter().map(ToString::to_string))
            .collect();
        lines.push(format!(
            "  {} [{}] {} ({} bytes, sha256 {}){}{}",
            source.id,
            source.kind.wire_name(),
            source.path,
            source.size_bytes,
            source.digest,
            if media.is_empty() {
                String::new()
            } else {
                format!("; media {}", media.join(","))
            },
            if clips.is_empty() {
                String::new()
            } else {
                format!("; clips {}", clips.join(","))
            }
        ));
    }
    for missing in &summary.manifest.missing_dependencies {
        lines.push(format!(
            "  MISSING {} {} ({}): {}",
            missing.kind,
            missing.path,
            missing.reason,
            missing
                .media_id
                .map(|id| format!("media {id}"))
                .unwrap_or_default()
        ));
    }
    for media in &summary.manifest.external_media {
        lines.push(format!(
            "  UNBUNDLED {} {} [{}]{}",
            media.media_id,
            media.name,
            media.role,
            media
                .source_id
                .as_deref()
                .map(|id| format!(" ← {id}"))
                .unwrap_or_default()
        ));
    }
    lines
}

fn mirror_source_write_to_origin(
    project_file: &Path,
    source: &or_core::BundleSourceEntry,
    media_ids: &[MediaId],
    source_text: &str,
    bytes: &[u8],
    _json: bool,
) -> Result<(), CliError> {
    let project_dir = project_file.parent().unwrap_or_else(|| Path::new("."));
    match source.kind {
        BundleSourceKind::Model => {
            if let Some(relative) = source.path.strip_prefix("sources/models/")
                && or_core::is_safe_bundle_path(relative)
            {
                let destination = project_dir.join(relative);
                if destination.exists()
                    && let Some(parent) = destination.parent()
                    && parent.exists()
                {
                    std::fs::write(&destination, bytes)
                        .map_err(|error| CliError::io_at(error, &destination, true))?;
                }
            }
            Ok(())
        }
        BundleSourceKind::MotionScene | BundleSourceKind::Script => {
            let document = or_core::load_project_file(project_file).ok();
            let mut candidates = Vec::new();
            if let Some(document) = &document {
                for item in document.media_items() {
                    if !media_ids.contains(&item.id()) {
                        continue;
                    }
                    if item.generation().is_some()
                        && let Some(origin) = item
                            .generation()
                            .and_then(|generation| generation.source.as_deref())
                    {
                        let path = Path::new(origin);
                        let path = if path.is_absolute() {
                            path.to_path_buf()
                        } else {
                            project_dir.join(path)
                        };
                        candidates.push(path);
                    }
                }
            }
            if let Ok(ledger) =
                or_core::load_ledger(&project_dir.join(or_core::COMPOSITION_LEDGER_FILE))
            {
                for link in &ledger.links {
                    if link
                        .media_id()
                        .parse::<MediaId>()
                        .ok()
                        .is_some_and(|media_id| media_ids.contains(&media_id))
                    {
                        candidates.push(link.resolved_source(project_dir));
                    }
                }
            }
            for candidate in candidates {
                if candidate.extension().and_then(|value| value.to_str())
                    == source.path.rsplit('.').next()
                    && candidate.file_name().and_then(|value| value.to_str())
                        == source.path.rsplit('/').next()
                    && candidate.exists()
                    && let Some(parent) = candidate.parent()
                    && parent.exists()
                {
                    std::fs::write(&candidate, bytes)
                        .map_err(|error| CliError::io_at(error, &candidate, _json))?;
                }
            }
            let _ = source_text;
            Ok(())
        }
        _ => Ok(()),
    }
}

fn source_read_query(
    path: &Path,
    attached: bool,
    source_id: Option<&str>,
    source_path: Option<&str>,
    json: bool,
) -> Result<QueryResult, CliError> {
    timeline_query(
        path,
        attached,
        "project.authoring_source",
        json!({"source_id": source_id, "path": source_path}),
        json,
    )
}

pub(super) fn run_project_source(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            format!("expected project source {}", join_actions(&SOURCE_ACTIONS)),
        ));
    };
    let rest = &args[1..];
    match action {
        "list" => {
            let options = Options::parse(rest, &["--file", "--attach"], &[], json)?;
            let (path, attached) = project_path(&options, json)?;
            let result =
                timeline_query(&path, attached, "project.authoring_bundle", json!({}), json)?;
            if json {
                return Ok(json_string(
                    serde_json::to_value(&result).expect("result is serializable"),
                ));
            }
            let portable = portable_of(&result, json)?;
            let summary = portable.bundle.as_ref().ok_or_else(|| {
                CliError::operation_message(json, "project.authoring_bundle returned no bundle")
            })?;
            let mut lines = bundle_summary_lines(summary);
            if let Some(verification) = &portable.bundle_verification {
                for media in &verification.render_only_media {
                    lines.push(format!(
                        "  RENDER_ONLY {} {}: {}",
                        media.media_id, media.name, media.reason
                    ));
                }
            }
            Ok(lines.join("\n"))
        }
        "read" => {
            let options = Options::parse(
                rest,
                &["--file", "--attach", "--id", "--path", "--output"],
                &[],
                json,
            )?;
            let (path, attached) = project_path(&options, json)?;
            let id = options
                .optional_path("--id")
                .map(|path| path.to_string_lossy().into_owned());
            let source_path = options
                .optional_path("--path")
                .map(|path| path.to_string_lossy().into_owned());
            if id.is_none() == source_path.is_none() {
                return Err(CliError::usage(json, "pass exactly one of --id or --path"));
            }
            let result =
                source_read_query(&path, attached, id.as_deref(), source_path.as_deref(), json)?;
            if json {
                return Ok(json_string(
                    serde_json::to_value(&result).expect("result is serializable"),
                ));
            }
            let source = portable_of(&result, json)?
                .authoring_source
                .as_ref()
                .ok_or_else(|| {
                    CliError::operation_message(json, "project.authoring_source returned no source")
                })?;
            let bytes = BASE64
                .decode(source.content_base64.as_bytes())
                .map_err(|_| {
                    CliError::operation_message(json, "the source bytes are not valid base64")
                })?;
            if let Some(output) = options.optional_path("--output") {
                if let Some(parent) = output.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|error| CliError::io_at(error, parent, json))?;
                }
                std::fs::write(&output, &bytes)
                    .map_err(|error| CliError::io_at(error, &output, json))?;
                return Ok(format!(
                    "Wrote {} ({} bytes, sha256 {}) to {}",
                    source.source.path,
                    source.source.size_bytes,
                    source.source.digest,
                    output.display()
                ));
            }
            source.utf8_text.clone().ok_or_else(|| {
                CliError::usage(
                    json,
                    "the source is binary; pass --output PATH to write its bytes",
                )
            })
        }
        "write" => {
            let options = Options::parse(
                rest,
                &["--file", "--attach", "--id", "--path", "--from"],
                &[],
                json,
            )?;
            let (path, attached) = project_path(&options, json)?;
            let id = options
                .optional_path("--id")
                .map(|path| path.to_string_lossy().into_owned());
            let source_path = options
                .optional_path("--path")
                .map(|path| path.to_string_lossy().into_owned());
            if id.is_none() == source_path.is_none() {
                return Err(CliError::usage(json, "pass exactly one of --id or --path"));
            }
            let from = required_path(&options, "--from", json)?;
            let bytes =
                std::fs::read(&from).map_err(|error| CliError::io_at(error, &from, json))?;
            let before =
                source_read_query(&path, attached, id.as_deref(), source_path.as_deref(), json)?;
            let before_source = portable_of(&before, json)?
                .authoring_source
                .clone()
                .ok_or_else(|| {
                    CliError::operation_message(json, "project.authoring_source returned no source")
                })?;
            let content_base64 = BASE64.encode(&bytes);
            let result = timeline_mutation(
                &path,
                attached,
                "project.authoring_source.write",
                json!({
                    "source_id": id,
                    "path": source_path,
                    "content_base64": content_base64,
                }),
                json,
            )?;
            let mut media_results = Vec::new();
            if before_source.source.kind == BundleSourceKind::Scene3d
                && !before_source.media_ids.is_empty()
            {
                let text = std::str::from_utf8(&bytes)
                    .map_err(|_| CliError::usage(json, "a Scene3D source must be UTF-8 JSON"))?;
                for media_id in &before_source.media_ids {
                    let item = MediaItem::scene3d(*media_id, text.to_owned()).map_err(|error| {
                        CliError::usage(json, format!("the updated 3D scene is invalid: {error}"))
                    })?;
                    let updated = timeline_mutation(
                        &path,
                        attached,
                        "media.relink",
                        json!({"item": item, "force": true}),
                        json,
                    )?;
                    media_results.push(updated);
                }
            } else if before_source.source.kind == BundleSourceKind::Shader {
                if let Some(shader_id_text) = before_source.source.id.strip_prefix("shader:")
                    && let Ok(shader_id) = shader_id_text.parse::<ShaderId>()
                {
                    let shaders =
                        timeline_query(&path, attached, "project.shaders", json!({}), json)?;
                    let name = shaders
                        .project_shaders
                        .as_ref()
                        .and_then(|rows| rows.iter().find(|row| row.id == shader_id))
                        .map(|row| row.name.clone());
                    if let Some(name) = name {
                        let text = std::str::from_utf8(&bytes).map_err(|_| {
                            CliError::usage(json, "a shader source must be UTF-8 text")
                        })?;
                        let updated = timeline_mutation(
                            &path,
                            attached,
                            "shader.update",
                            json!({"shader_id": shader_id, "name": name, "source": text}),
                            json,
                        )?;
                        media_results.push(updated);
                    }
                }
            }
            if let (Some(project_file), Ok(source_text)) = (
                resolve_project_file(&path, attached, json).ok(),
                std::str::from_utf8(&bytes),
            ) {
                mirror_source_write_to_origin(
                    &project_file,
                    &before_source.source,
                    &before_source.media_ids,
                    source_text,
                    &bytes,
                    json,
                )?;
            } else if let Some(project_file) = resolve_project_file(&path, attached, json).ok() {
                mirror_source_write_to_origin(
                    &project_file,
                    &before_source.source,
                    &before_source.media_ids,
                    "",
                    &bytes,
                    json,
                )?;
            }
            if !attached {
                // The headless command above saved while the external origin file
                // still held the old bytes; now that the origin is mirrored (and
                // any embedded record is updated), re-sync and persist the final
                // bundle so the saved project file carries the edit.
                let _ = sync_portable_result(&path, false, false, json)?;
            }
            if json {
                return Ok(json_string(json!({
                    "command": result,
                    "source": before_source.source,
                    "media_updates": media_results,
                })));
            }
            let mut answer = format!(
                "Updated authoring source {} ({}) at revision {} ({} bytes).",
                before_source.source.path,
                before_source.source.id,
                result.after_revision,
                bytes.len()
            );
            if !media_results.is_empty() {
                answer.push_str(&format!(
                    " Updated {} linked project generation/3D record(s); regenerate dependent renders deliberately.",
                    media_results.len()
                ));
            }
            Ok(answer)
        }
        "extract" => {
            let options =
                Options::parse(rest, &["--file", "--attach", "--to"], &["--force"], json)?;
            let (target, attached) = project_path(&options, json)?;
            let project_file = resolve_project_file(&target, attached, json)?;
            let destination = required_path(&options, "--to", json)?;
            let force = options.flag("--force");
            let document = or_core::load_project_file(&project_file).map_err(|error| {
                CliError::operation_message(
                    json,
                    format!("the project file could not be read: {error}"),
                )
            })?;
            let bundle = document.authoring_bundle().ok_or_else(|| {
                CliError::operation_message(
                    json,
                    "the project has no authoring bundle yet; run `or project source sync` or save it first",
                )
            })?;
            let mut files = Vec::new();
            let mut total = 0u64;
            let model_paths: Vec<String> = bundle
                .manifest
                .sources
                .iter()
                .filter(|source| source.kind == or_core::BundleSourceKind::Model)
                .filter_map(|source| {
                    source
                        .path
                        .strip_prefix("sources/models/")
                        .map(str::to_owned)
                })
                .collect();
            for source in &bundle.manifest.sources {
                if !or_core::is_safe_bundle_path(&source.path) {
                    return Err(CliError::operation_message(
                        json,
                        format!("the bundle source path is unsafe: {}", source.path),
                    ));
                }
                // Model dependencies are packaged beneath the model's bundle
                // name (`sources/models/model.gltf/textures/...`) to keep a
                // stable key in the manifest. On disk the model is a FILE, so
                // extracting them beside it is what preserves the glTF's own
                // relative references and avoids colliding with that file.
                let output = if source.kind == or_core::BundleSourceKind::Dependency
                    && let Some(rest) = source.path.strip_prefix("sources/models/")
                {
                    model_paths
                        .iter()
                        .filter_map(|model| {
                            rest.strip_prefix(&format!("{model}/"))
                                .map(|dependency| (model, dependency))
                        })
                        .max_by_key(|(model, _)| model.len())
                        .map(|(model, dependency)| {
                            let parent = Path::new(model).parent().unwrap_or_else(|| Path::new(""));
                            destination
                                .join("sources/models")
                                .join(parent)
                                .join(dependency)
                        })
                        .unwrap_or_else(|| destination.join(&source.path))
                } else {
                    destination.join(&source.path)
                };
                if output.exists() && !force {
                    return Err(CliError::usage(
                        json,
                        format!(
                            "{} already exists; pass --force to replace it",
                            output.display()
                        ),
                    ));
                }
                let bytes = bundle.source_bytes(source).map_err(|error| {
                    CliError::operation_message(json, format!("source extraction failed: {error}"))
                })?;
                if let Some(parent) = output.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|error| CliError::io_at(error, parent, json))?;
                }
                std::fs::write(&output, &bytes)
                    .map_err(|error| CliError::io_at(error, &output, json))?;
                total += bytes.len() as u64;
                files.push(json!({
                    "id": source.id,
                    "kind": source.kind.wire_name(),
                    "path": source.path,
                    "output": output.display().to_string(),
                    "bytes": bytes.len(),
                    "digest": source.digest,
                }));
            }
            if json {
                Ok(json_string(json!({
                    "destination": destination.display().to_string(),
                    "count": files.len(),
                    "bytes": total,
                    "files": files,
                    "executed": false,
                })))
            } else {
                let mut answer = format!(
                    "Extracted {} authoring source file(s) ({} bytes) to {} (no scripts were executed).",
                    files.len(),
                    total,
                    destination.display()
                );
                for file in &files {
                    if let Some(path) = file.get("output").and_then(Value::as_str) {
                        answer.push_str(&format!("\n  {path}"));
                    }
                }
                Ok(answer)
            }
        }
        "sync" => {
            let options = Options::parse(rest, &["--file", "--attach"], &[], json)?;
            let (path, attached) = project_path(&options, json)?;
            let result = sync_portable_result(&path, attached, true, json)?;
            if json {
                return Ok(json_string(
                    serde_json::to_value(&result).expect("result is serializable"),
                ));
            }
            let summary = portable_of(&result, json)?.bundle.as_ref().ok_or_else(|| {
                CliError::operation_message(json, "project.authoring_bundle returned no bundle")
            })?;
            Ok(bundle_summary_lines(summary).join("\n"))
        }
        _ => Err(CliError::usage(
            json,
            format!(
                "unknown project source action; expected {}",
                join_actions(&SOURCE_ACTIONS)
            ),
        )),
    }
}

fn render_session_list(view: &AssistantSessionsView, json: bool) -> Result<String, CliError> {
    if json {
        return Ok(json_string(
            serde_json::to_value(view).expect("session list is serializable"),
        ));
    }
    if view.summaries.is_empty() {
        return Ok(match &view.query {
            Some(query) => format!("No project Assistant sessions matched \"{query}\"."),
            None => "No project Assistant sessions are stored.".to_owned(),
        });
    }
    let mut lines = vec![format!("Project Assistant sessions: {}", view.total)];
    for summary in &view.summaries {
        lines.push(format!(
            "  {} — {} ({} entries, open items: {})",
            summary.id,
            summary.title,
            summary.entry_count,
            summary.open_items.len()
        ));
        for item in &summary.open_items {
            lines.push(format!("    open: {item}"));
        }
    }
    Ok(lines.join("\n"))
}

fn render_session(session: &ProjectAssistantSession) -> String {
    let mut lines = vec![
        format!("Session: {} ({})", session.title, session.id),
        format!("Entries: {}", session.entries.len()),
    ];
    if let Some(updated) = session.updated_at {
        lines.push(format!("Updated: {updated}"));
    }
    for entry in &session.entries {
        let mut line = format!("[{}] {}", entry.sequence, entry.role.wire_name());
        if let Some(tool) = &entry.tool_name {
            line.push_str(&format!(" {tool}"));
        }
        if let Some(state) = &entry.state {
            line.push_str(&format!(" ({state})"));
        }
        if !entry.text.trim().is_empty() {
            line.push_str(": ");
            line.push_str(entry.text.trim());
        }
        if let Some(detail) = &entry.detail
            && !detail.trim().is_empty()
        {
            line.push_str(&format!(" — {}", detail.trim()));
        }
        lines.push(line);
    }
    for item in &session.open_items {
        lines.push(format!("OPEN: {item}"));
    }
    lines.join("\n")
}

fn parse_session_entry(
    value: &Value,
    index: u64,
    json: bool,
) -> Result<Option<ProjectAssistantEntry>, CliError> {
    let Some(object) = value.as_object() else {
        return Err(CliError::usage(
            json,
            "each Assistant session entry must be an object",
        ));
    };
    let role_name = object
        .get("role")
        .and_then(Value::as_str)
        .or_else(|| object.get("kind").and_then(Value::as_str))
        .ok_or_else(|| CliError::usage(json, "each session entry needs a role"))?;
    let lower = role_name.trim().to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "thought" | "reasoning" | "thinking" | "agent_thought"
    ) {
        // Hidden/streaming model reasoning is deliberately never stored.
        return Ok(None);
    }
    let role = ProjectAssistantRole::parse(&lower).ok_or_else(|| {
        CliError::usage(
            json,
            format!("unknown Assistant session role \"{role_name}\""),
        )
    })?;
    let text = match object.get("text") {
        Some(Value::String(text)) => text.clone(),
        None | Some(Value::Null) => String::new(),
        Some(_) => return Err(CliError::usage(json, "session entry text must be a string")),
    };
    let optional_string = |field: &str| -> Result<Option<String>, CliError> {
        match object.get(field) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(value)) => Ok(Some(value.clone())),
            Some(_) => Err(CliError::usage(
                json,
                format!("session entry {field} must be a string"),
            )),
        }
    };
    let list = |field: &str| -> Result<Vec<Value>, CliError> {
        match object.get(field) {
            None | Some(Value::Null) => Ok(Vec::new()),
            Some(Value::Array(values)) => Ok(values.clone()),
            Some(_) => Err(CliError::usage(
                json,
                format!("session entry {field} must be a list"),
            )),
        }
    };
    let media_ids: Vec<MediaId> = list("media_ids")?
        .into_iter()
        .map(|value| {
            serde_json::from_value(value)
                .map_err(|_| CliError::usage(json, "invalid media id in session"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let clip_ids: Vec<ClipId> = list("clip_ids")?
        .into_iter()
        .map(|value| {
            serde_json::from_value(value)
                .map_err(|_| CliError::usage(json, "invalid clip id in session"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut source_ids = Vec::new();
    for value in list("source_ids")? {
        source_ids.push(
            value
                .as_str()
                .ok_or_else(|| CliError::usage(json, "session source ids must be strings"))?
                .to_owned(),
        );
    }
    let sequence = object
        .get("sequence")
        .and_then(Value::as_u64)
        .unwrap_or(index + 1);
    Ok(Some(ProjectAssistantEntry {
        sequence,
        role,
        text,
        tool_name: optional_string("tool_name")?,
        tool_kind: optional_string("tool_kind")?,
        state: optional_string("state")?,
        detail: optional_string("detail")?,
        at_ms: object.get("at_ms").and_then(Value::as_u64),
        media_ids,
        source_ids,
        clip_ids,
    }))
}

fn string_list(
    object: &serde_json::Map<String, Value>,
    field: &str,
    json: bool,
) -> Result<Vec<String>, CliError> {
    match object.get(field) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(values)) => values
            .iter()
            .map(|value| {
                value.as_str().map(str::to_owned).ok_or_else(|| {
                    CliError::usage(json, format!("session {field} must be a list of strings"))
                })
            })
            .collect(),
        Some(_) => Err(CliError::usage(
            json,
            format!("session {field} must be a list"),
        )),
    }
}

fn parse_import_session(
    bytes: &[u8],
    id_override: Option<String>,
    title_override: Option<String>,
    json: bool,
) -> Result<ProjectAssistantSession, CliError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| CliError::usage(json, "the session file must be UTF-8 JSON or JSONL"))?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(CliError::usage(json, "the session file is empty"));
    }
    let mut entries_raw: Vec<Value> = Vec::new();
    let mut root_object: Option<serde_json::Map<String, Value>> = None;
    if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
        match value {
            Value::Array(values) => entries_raw = values,
            Value::Object(mut object) => {
                if let Some(format) = object.get("format").and_then(Value::as_str)
                    && format != "or-project-assistant-session"
                {
                    return Err(CliError::usage(
                        json,
                        format!("unsupported project session format \"{format}\""),
                    ));
                }
                if let Some(version) = object.get("schema_version").and_then(Value::as_u64)
                    && version != 1
                {
                    return Err(CliError::usage(
                        json,
                        format!("unsupported project session schema version {version}"),
                    ));
                }
                if let Some(entries) = object.remove("entries") {
                    entries_raw = entries
                        .as_array()
                        .cloned()
                        .ok_or_else(|| CliError::usage(json, "session entries must be a list"))?;
                } else {
                    return Err(CliError::usage(
                        json,
                        "the session file needs an entries list",
                    ));
                }
                root_object = Some(object);
            }
            _ => {
                return Err(CliError::usage(
                    json,
                    "the session file must be a session object or entries list",
                ));
            }
        }
    } else {
        for (line_number, line) in trimmed.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let value: Value = serde_json::from_str(line).map_err(|error| {
                CliError::usage(
                    json,
                    format!(
                        "session JSONL line {} is not JSON: {error}",
                        line_number + 1
                    ),
                )
            })?;
            if let Some(format) = value.get("format").and_then(Value::as_str) {
                if format != "or-project-assistant-session" {
                    return Err(CliError::usage(
                        json,
                        format!("unsupported project session format \"{format}\""),
                    ));
                }
                continue;
            }
            entries_raw.push(value);
        }
    }
    let mut entries = Vec::new();
    for (index, value) in entries_raw.iter().enumerate() {
        if let Some(entry) = parse_session_entry(value, index as u64, json)? {
            entries.push(entry);
        }
    }
    entries.sort_by_key(|entry| entry.sequence);
    let root = root_object.unwrap_or_default();
    let id = id_override
        .or_else(|| root.get("id").and_then(Value::as_str).map(str::to_owned))
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| {
            let millis = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_millis())
                .unwrap_or(0);
            format!("session-{millis}-{}", std::process::id())
        });
    let title = title_override
        .or_else(|| root.get("title").and_then(Value::as_str).map(str::to_owned))
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "Session".to_owned());
    let related_media_ids = root
        .get("related_media_ids")
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .map(|value| {
                    serde_json::from_value(value.clone())
                        .map_err(|_| CliError::usage(json, "invalid related media id in session"))
                })
                .collect::<Result<Vec<MediaId>, _>>()
        })
        .transpose()?
        .unwrap_or_default();
    let related_clip_ids = root
        .get("related_clip_ids")
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .map(|value| {
                    serde_json::from_value(value.clone())
                        .map_err(|_| CliError::usage(json, "invalid related clip id in session"))
                })
                .collect::<Result<Vec<ClipId>, _>>()
        })
        .transpose()?
        .unwrap_or_default();
    let mut session = ProjectAssistantSession {
        id,
        title,
        created_at: root.get("created_at").and_then(Value::as_u64),
        updated_at: root.get("updated_at").and_then(Value::as_u64),
        entries,
        open_items: string_list(&root, "open_items", json)?,
        related_media_ids,
        related_source_ids: string_list(&root, "related_source_ids", json)?,
        related_clip_ids,
    };
    session = or_core::sanitize_assistant_session(&session)
        .map_err(|error| CliError::operation_message(json, error.to_string()))?;
    Ok(session)
}

fn merge_sessions(
    old: &ProjectAssistantSession,
    new: &ProjectAssistantSession,
) -> ProjectAssistantSession {
    let mut merged = old.clone();
    let mut seen: HashSet<(ProjectAssistantRole, String, Option<String>, Option<String>)> = old
        .entries
        .iter()
        .map(|entry| {
            (
                entry.role,
                entry.text.clone(),
                entry.detail.clone(),
                entry.tool_name.clone(),
            )
        })
        .collect();
    let mut next_sequence = old
        .entries
        .iter()
        .map(|entry| entry.sequence)
        .max()
        .unwrap_or(0)
        .saturating_add(1);
    for entry in &new.entries {
        let key = (
            entry.role,
            entry.text.clone(),
            entry.detail.clone(),
            entry.tool_name.clone(),
        );
        if seen.insert(key) {
            let mut entry = entry.clone();
            entry.sequence = next_sequence;
            next_sequence = next_sequence.saturating_add(1);
            merged.entries.push(entry);
        }
    }
    for item in &new.open_items {
        if !merged.open_items.contains(item) {
            merged.open_items.push(item.clone());
        }
    }
    for id in &new.related_media_ids {
        if !merged.related_media_ids.contains(id) {
            merged.related_media_ids.push(*id);
        }
    }
    for id in &new.related_source_ids {
        if !merged.related_source_ids.contains(id) {
            merged.related_source_ids.push(id.clone());
        }
    }
    for id in &new.related_clip_ids {
        if !merged.related_clip_ids.contains(id) {
            merged.related_clip_ids.push(*id);
        }
    }
    merged.created_at = merged.created_at.or(new.created_at);
    merged.updated_at = match (merged.updated_at, new.updated_at) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    };
    if merged.title.trim().is_empty() {
        merged.title = new.title.clone();
    }
    merged
}

pub(super) fn run_project_session(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            format!(
                "expected project session {}",
                join_actions(&SESSION_ACTIONS)
            ),
        ));
    };
    let rest = &args[1..];
    match action {
        "list" => {
            let options = Options::parse(rest, &["--file", "--attach", "--query"], &[], json)?;
            let (path, attached) = project_path(&options, json)?;
            let query = options.value("--query").and_then(|value| value.to_str());
            let result = timeline_query(
                &path,
                attached,
                "project.assistant_sessions",
                json!({"session_id": Value::Null, "query": query}),
                json,
            )?;
            let view = portable_of(&result, json)?
                .assistant_sessions
                .as_ref()
                .ok_or_else(|| {
                    CliError::operation_message(json, "project.assistant_sessions returned no list")
                })?;
            render_session_list(view, json)
        }
        "read" => {
            let options = Options::parse(rest, &["--file", "--attach", "--id"], &[], json)?;
            let (path, attached) = project_path(&options, json)?;
            let id = required_name(&options, "--id", json)?;
            let result = timeline_query(
                &path,
                attached,
                "project.assistant_sessions",
                json!({"session_id": id, "query": Value::Null}),
                json,
            )?;
            if json {
                return Ok(json_string(
                    serde_json::to_value(&result).expect("result is serializable"),
                ));
            }
            let session = portable_of(&result, json)?
                .assistant_sessions
                .as_ref()
                .and_then(|view| view.session.as_ref())
                .ok_or_else(|| {
                    CliError::operation_message(json, "project session read returned no session")
                })?;
            Ok(render_session(session))
        }
        "import" => {
            let options = Options::parse(
                rest,
                &["--file", "--attach", "--from", "--id", "--title"],
                &["--replace"],
                json,
            )?;
            let (path, attached) = project_path(&options, json)?;
            let from = required_path(&options, "--from", json)?;
            let bytes =
                std::fs::read(&from).map_err(|error| CliError::io_at(error, &from, json))?;
            let id_override = optional_name(&options, "--id", json)?;
            let title_override = optional_name(&options, "--title", json)?;
            let replace = options.flag("--replace");
            let imported = parse_import_session(&bytes, id_override, title_override, json)?;
            let final_session = if replace {
                imported
            } else {
                let list = timeline_query(
                    &path,
                    attached,
                    "project.assistant_sessions",
                    json!({"session_id": Value::Null, "query": Value::Null}),
                    json,
                )?;
                let exists = portable_of(&list, json)?
                    .assistant_sessions
                    .as_ref()
                    .is_some_and(|view| {
                        view.summaries
                            .iter()
                            .any(|summary| summary.id == imported.id)
                    });
                if exists {
                    let existing_result = timeline_query(
                        &path,
                        attached,
                        "project.assistant_sessions",
                        json!({"session_id": imported.id, "query": Value::Null}),
                        json,
                    )?;
                    let existing = portable_of(&existing_result, json)?
                        .assistant_sessions
                        .as_ref()
                        .and_then(|view| view.session.clone())
                        .ok_or_else(|| {
                            CliError::operation_message(
                                json,
                                "the existing session could not be read",
                            )
                        })?;
                    merge_sessions(&existing, &imported)
                } else {
                    imported
                }
            };
            let result = timeline_mutation(
                &path,
                attached,
                "project.assistant_session.upsert",
                json!({"session": final_session}),
                json,
            )?;
            if json {
                Ok(json_string(
                    json!({"command": result, "session": final_session}),
                ))
            } else {
                Ok(format!(
                    "Stored project Assistant session {} ({}) with {} entries at revision {}.",
                    final_session.id,
                    final_session.title,
                    final_session.entries.len(),
                    result.after_revision
                ))
            }
        }
        "remove" => {
            let options = Options::parse(rest, &["--file", "--attach", "--id"], &[], json)?;
            let (path, attached) = project_path(&options, json)?;
            let id = required_name(&options, "--id", json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "project.assistant_session.remove",
                json!({"session_id": id}),
                json,
            )?;
            Ok(if json {
                json_string(json!({"command": result}))
            } else {
                format!(
                    "Removed project Assistant session {id} at revision {}.",
                    result.after_revision
                )
            })
        }
        _ => Err(CliError::usage(
            json,
            format!(
                "unknown project session action; expected {}",
                join_actions(&SESSION_ACTIONS)
            ),
        )),
    }
}

fn render_bundle_verification(verification: &BundleVerification, json: bool) -> String {
    if json {
        return json_string(
            serde_json::to_value(verification).expect("verification is serializable"),
        );
    }
    let mut lines = vec![format!(
        "Bundle verification: integrity {}, portable {}, context {}",
        if verification.integrity_ok {
            "ok"
        } else {
            "FAILED"
        },
        if verification.portable_complete {
            "complete"
        } else {
            "INCOMPLETE"
        },
        if verification.context_in_sync {
            "in sync"
        } else {
            "STALE"
        }
    )];
    lines.push(format!(
        "sources={} blobs={} source_bytes={} missing_dependencies={} external_media={} render_only={}",
        verification.source_count,
        verification.blob_count,
        verification.total_source_bytes,
        verification.missing_dependency_count,
        verification.external_media_count,
        verification.render_only_media.len()
    ));
    for issue in &verification.issues {
        lines.push(format!("{}: {}", issue.code, issue.message));
    }
    lines.join("\n")
}

pub(super) fn run_project_bundle(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            format!("expected project bundle {}", join_actions(&BUNDLE_ACTIONS)),
        ));
    };
    let rest = &args[1..];
    match action {
        "verify" => {
            let options = Options::parse(rest, &["--file", "--attach"], &[], json)?;
            let (target, attached) = project_path(&options, json)?;
            let verification = if attached {
                if let Ok(project_file) = resolve_project_file(&target, attached, json) {
                    verify_saved_file(&project_file, json)?
                } else {
                    let result =
                        timeline_query(&target, true, "project.bundle_verify", json!({}), json)?;
                    portable_of(&result, json)?
                        .bundle_verification
                        .clone()
                        .ok_or_else(|| {
                            CliError::operation_message(
                                json,
                                "project.bundle_verify returned no result",
                            )
                        })?
                }
            } else {
                verify_saved_file(&target, json)?
            };
            Ok(render_bundle_verification(&verification, json))
        }
        _ => Err(CliError::usage(
            json,
            format!(
                "unknown project bundle action; expected {}",
                join_actions(&BUNDLE_ACTIONS)
            ),
        )),
    }
}

fn verify_saved_file(project_file: &Path, json: bool) -> Result<BundleVerification, CliError> {
    let document = or_core::load_project_file(project_file).map_err(|error| {
        CliError::operation_message(json, format!("the project file could not be read: {error}"))
    })?;
    let project_dir = project_file.parent().unwrap_or_else(|| Path::new("."));
    let mut availability = HashMap::new();
    let relative_by_media: HashMap<MediaId, String> = document
        .authoring_bundle()
        .map(|bundle| {
            bundle
                .manifest
                .external_media
                .iter()
                .filter_map(|media| {
                    media
                        .project_relative
                        .clone()
                        .map(|path| (media.media_id, path))
                })
                .collect()
        })
        .unwrap_or_default();
    for item in document.media_items() {
        let available = match item.source() {
            or_core::MediaSourceRef::FileUri { .. } => {
                let relative_exists = relative_by_media
                    .get(&item.id())
                    .is_some_and(|relative| project_dir.join(relative).exists());
                relative_exists || item.source().is_available()
            }
            _ => true,
        };
        availability.insert(item.id(), available);
    }
    Ok(or_core::verify_bundle(
        &document,
        Some(project_dir),
        Some(&availability),
    ))
}
