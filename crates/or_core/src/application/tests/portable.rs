//! Portable project context, authoring bundles and neutral Assistant sessions.

use super::super::*;
use super::support::*;
use super::*;
use crate::portable::{current_context_source_hash, read_authoring_source, write_authoring_source};
use crate::{
    CurvePoint, MediaGenerationKind, MediaGenerationMetadata, ProjectAssistantEntry,
    ProjectAssistantRole, ProjectAssistantSession, ProjectFileSession, RationalRate, RationalTime,
    ToneCurve, ToneCurves, decode_project, encode_project, load_project_file,
    save_project_file_atomic,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use uuid::Uuid;

struct TempDirectory(PathBuf);

impl TempDirectory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("or-portable-{}", Uuid::new_v4()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn settings() -> crate::AiVideoGenerationSettings {
    crate::AiVideoGenerationSettings::new(1920, 1080, RationalRate::new(30, 1).unwrap()).unwrap()
}

fn generated_item(id: &str, uri: &str, duration: (i64, u32), source: &Path) -> MediaItem {
    let duration = RationalTime::new(duration.0, duration.1).unwrap();
    let base = video_media_item_with_duration(id, uri, Some(duration), Some(duration));
    let generation = MediaGenerationMetadata::new(
        MediaGenerationKind::Scene,
        Some(source.display().to_string()),
        1920,
        1080,
        RationalRate::new(30, 1).unwrap(),
        settings(),
    )
    .unwrap();
    base.with_generation(Some(generation)).unwrap()
}

#[test]
fn context_refreshes_with_project_edits_and_preserves_manual_notes() {
    let mut session = fixed_session();
    let first = session
        .execute_command(CommandEnvelope::set_agent_context_notes(
            session.project_id(),
            session.project_instance_id(),
            session.project_revision(),
            "replace",
            Some("Purpose: prove context follows the project. Style: noir."),
        ))
        .unwrap();
    assert!(first.changed);
    let context = session
        .execute_query(QueryEnvelope::project_agent_context(
            session.project_id(),
            session.project_instance_id(),
        ))
        .unwrap()
        .portable
        .unwrap()
        .agent_context
        .unwrap();
    assert!(
        context
            .markdown
            .contains("Purpose: prove context follows the project.")
    );
    assert!(context.markdown.contains("noir"));
    let previous_hash = context.source_hash.clone();

    execute(
        &mut session,
        "project.rename",
        json!({ "name": "Renamed Portable Project" }),
    )
    .unwrap();
    let after = session
        .execute_query(QueryEnvelope::project_agent_context(
            session.project_id(),
            session.project_instance_id(),
        ))
        .unwrap()
        .portable
        .unwrap();
    let context = after.agent_context.unwrap();
    assert_eq!(after.context_in_sync, Some(true));
    assert_ne!(context.source_hash, previous_hash);
    assert!(context.markdown.contains("Renamed Portable Project"));
    assert!(
        context
            .markdown
            .contains("Purpose: prove context follows the project."),
        "manual notes survive automatic regeneration"
    );
    assert_eq!(context.generated_revision, session.project_revision());

    // Undo/redo restores the generated context with the project state.
    let undo = session
        .execute_command(CommandEnvelope::undo(
            session.project_id(),
            session.project_instance_id(),
            session.project_revision(),
        ))
        .unwrap();
    assert_eq!(undo.after_revision, session.project_revision());
    assert_eq!(session.project().name(), "A");
}

#[test]
fn bundle_packages_sources_relationships_models_shaders_and_dedups_blobs() {
    let directory = TempDirectory::new();
    let project_path = directory.path().join("portable.orproj");
    let project_dir = directory.path();
    std::fs::write(project_dir.join("tiny.glb"), vec![7u8; 2048]).unwrap();

    let mut scene = crate::sunset_drive_preset();
    scene.objects[0].kind = crate::SceneObjectKind::Model;
    scene.objects[0].model = Some("tiny.glb".to_owned());
    let scene_json = scene.to_json();
    let scene3d_id = MediaId::generate();
    let scene_media = MediaItem::scene3d(scene3d_id, scene_json).unwrap();

    let scene_source = project_dir.join("intro.ormotion.json");
    std::fs::write(
        &scene_source,
        br#"{"format":"or.motion.scene","schema_version":1,"scene_id":"00000000-0000-4000-8000-000000000000","name":"Intro","duration":{"numerator":5,"denominator":1},"canvas":{"width":320,"height":180},"assets":[{"id":"still","path":"tex.png"}],"nodes":[],"animations":[]}"#,
    )
    .unwrap();
    std::fs::write(project_dir.join("tex.png"), vec![3u8; 4096]).unwrap();
    let generated = generated_item(
        "44444444-4444-4444-8444-444444444444",
        "file:///renders/intro.mkv",
        (5, 1),
        &scene_source,
    );

    let mut session = fixed_session();
    session.execute_command(media_add(scene_media, 0)).unwrap();
    session.execute_command(media_add(generated, 1)).unwrap();
    add_track(&mut session, TRACK_A, "video").unwrap();
    insert_clip(
        &mut session,
        CLIP_A,
        TRACK_A,
        "44444444-4444-4444-8444-444444444444",
        (0, 1),
        (0, 1),
        (2, 1),
    )
    .unwrap();
    let shader_source = "fn fs_main() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }";
    for id in [
        "11111111-1111-4111-8111-111111111111",
        "22222222-2222-4222-8222-222222222222",
    ] {
        execute(
            &mut session,
            "shader.add",
            json!({"shader_id": id, "name": "Shared", "source": shader_source}),
        )
        .unwrap();
    }

    let report = session.sync_portable_for_storage(&project_path).unwrap();
    assert!(report.bundle_changed);
    assert!(report.context_changed);
    let bundle = session.project().authoring_bundle().unwrap().clone();
    let kinds: Vec<_> = bundle
        .manifest
        .sources
        .iter()
        .map(|source| source.kind)
        .collect();
    assert!(kinds.contains(&crate::BundleSourceKind::Scene3d));
    assert!(kinds.contains(&crate::BundleSourceKind::Model));
    assert!(kinds.contains(&crate::BundleSourceKind::MotionScene));
    assert!(kinds.contains(&crate::BundleSourceKind::Dependency));
    assert!(
        kinds
            .iter()
            .filter(|kind| **kind == crate::BundleSourceKind::Shader)
            .count()
            == 2
    );
    assert_eq!(
        bundle.blobs.len(),
        bundle.manifest.sources.len() - 1,
        "two identical shader sources share one blob"
    );
    let scene_source_entry = bundle
        .manifest
        .sources
        .iter()
        .find(|source| source.kind == crate::BundleSourceKind::Scene3d)
        .unwrap();
    let related = bundle
        .manifest
        .relationships
        .iter()
        .find(|relation| relation.source_id == scene_source_entry.id)
        .unwrap();
    assert_eq!(related.media_id, Some(scene3d_id));

    let generated_source = bundle
        .manifest
        .sources
        .iter()
        .find(|source| source.kind == crate::BundleSourceKind::MotionScene)
        .unwrap();
    let generated_relation = bundle
        .manifest
        .relationships
        .iter()
        .find(|relation| relation.source_id == generated_source.id)
        .unwrap();
    assert_eq!(
        generated_relation.media_id,
        Some(MediaId::from_str("44444444-4444-4444-8444-444444444444").unwrap())
    );
    assert_eq!(
        generated_relation.clip_ids,
        vec![ClipId::from_str(CLIP_A).unwrap()],
        "source → generated media → clip relationship is recorded"
    );
    assert!(bundle.manifest.missing_dependencies.is_empty());
    assert!(
        bundle
            .manifest
            .external_media
            .iter()
            .any(|media| media.media_id.to_string() == "44444444-4444-4444-8444-444444444444")
    );

    let context = session.project().agent_context().unwrap();
    assert!(context.markdown.contains("tiny.glb"));
    assert!(context.markdown.contains("intro.ormotion.json"));
    assert!(context.markdown.contains("Shaders") || context.markdown.contains("shader"));
    assert_eq!(
        context.source_hash,
        current_context_source_hash(session.project()).unwrap()
    );
    let verification = crate::verify_bundle(session.project(), Some(project_dir), None);
    assert!(verification.integrity_ok);
    assert!(verification.context_in_sync);
    assert!(
        !verification.portable_complete,
        "external media is not bundled"
    );
    assert_eq!(verification.render_only_media.len(), 0);

    // Source read/write goes through the content-addressed blob store.
    let shader_source_id = bundle
        .manifest
        .sources
        .iter()
        .find(|source| source.kind == crate::BundleSourceKind::Shader)
        .unwrap()
        .id
        .clone();
    let read = read_authoring_source(session.project(), Some(&shader_source_id), None).unwrap();
    assert_eq!(read.utf8_text.as_deref(), Some(shader_source));
    let (entry, _) = write_authoring_source(
        &mut session.project,
        Some(&shader_source_id),
        None,
        b"fn fs_main() -> @location(0) vec4<f32> { return vec4<f32>(0.5); }".to_vec(),
    )
    .unwrap();
    assert_eq!(entry.size_bytes, 65);
    assert_ne!(entry.digest, generated_source.digest);
}

#[test]
fn assistant_sessions_are_redacted_searchable_merged_and_round_trip_compressed() {
    let mut session = fixed_session();
    let session_record = ProjectAssistantSession {
        id: "run-1".to_owned(),
        title: "Portable session".to_owned(),
        created_at: Some(10),
        updated_at: Some(20),
        entries: vec![
            ProjectAssistantEntry {
                sequence: 1,
                role: ProjectAssistantRole::User,
                text: "Use password=hunter2 and Bearer abcdef".to_owned(),
                tool_name: None,
                tool_kind: None,
                state: None,
                detail: None,
                at_ms: Some(100),
                media_ids: Vec::new(),
                source_ids: Vec::new(),
                clip_ids: Vec::new(),
            },
            ProjectAssistantEntry {
                sequence: 2,
                role: ProjectAssistantRole::Assistant,
                text: "Added the scene and linked the source.".to_owned(),
                tool_name: None,
                tool_kind: None,
                state: None,
                detail: None,
                at_ms: Some(110),
                media_ids: Vec::new(),
                source_ids: Vec::new(),
                clip_ids: Vec::new(),
            },
            ProjectAssistantEntry {
                sequence: 3,
                role: ProjectAssistantRole::WorkItem,
                text: "Regenerate the intro after the palette pass".to_owned(),
                tool_name: None,
                tool_kind: None,
                state: None,
                detail: None,
                at_ms: None,
                media_ids: Vec::new(),
                source_ids: Vec::new(),
                clip_ids: Vec::new(),
            },
        ],
        open_items: vec!["Verify the regenerated intro".to_owned()],
        related_media_ids: vec![MediaId::from_str(MEDIA_A).unwrap()],
        related_source_ids: vec!["scene3d:media".to_owned()],
        related_clip_ids: vec![ClipId::from_str(CLIP_A).unwrap()],
    };
    let result = session
        .execute_command(CommandEnvelope::upsert_assistant_session(
            session.project_id(),
            session.project_instance_id(),
            session.project_revision(),
            session_record.clone(),
        ))
        .unwrap();
    assert!(result.changed);
    let stored = session.project().assistant_sessions()[0].clone();
    let all_text = format!("{} {}", stored.entries[0].text, stored.entries[1].text);
    assert!(!all_text.contains("hunter2"));
    assert!(!all_text.contains("abcdef"));
    assert!(all_text.contains("[redacted]"));

    let listed = session
        .execute_query(QueryEnvelope::project_assistant_sessions(
            session.project_id(),
            session.project_instance_id(),
            None,
            Some("regenerated"),
        ))
        .unwrap()
        .portable
        .unwrap()
        .assistant_sessions
        .unwrap();
    assert_eq!(listed.total, 1);
    assert_eq!(listed.summaries[0].id, "run-1");

    let read = session
        .execute_query(QueryEnvelope::project_assistant_sessions(
            session.project_id(),
            session.project_instance_id(),
            Some("run-1"),
            None,
        ))
        .unwrap()
        .portable
        .unwrap()
        .assistant_sessions
        .unwrap()
        .session
        .unwrap();
    assert_eq!(read.entries.len(), 3);
    assert_eq!(read.open_items, vec!["Verify the regenerated intro"]);

    let encoded = encode_project(session.project()).unwrap();
    assert!(encoded.contains("\"assistant_sessions\""));
    let decoded = decode_project(&encoded).unwrap();
    assert_eq!(
        decoded.assistant_sessions(),
        session.project().assistant_sessions()
    );
    assert_eq!(
        decoded.agent_context().unwrap().source_hash,
        current_context_source_hash(&decoded).unwrap()
    );

    // Undo restores the previous session list.
    let undo = session
        .execute_command(CommandEnvelope::undo(
            session.project_id(),
            session.project_instance_id(),
            session.project_revision(),
        ))
        .unwrap();
    assert_eq!(undo.after_revision, session.project_revision());
    assert!(session.project().assistant_sessions().is_empty());
}

#[test]
fn old_file_open_creates_context_and_moved_copy_keeps_bundle_and_sessions() {
    let directory = TempDirectory::new();
    let project_path = directory.path().join("old.orproj");
    let original = ProjectDocument::new("Legacy");
    save_project_file_atomic(&project_path, &original).unwrap();
    let raw_before = load_project_file(&project_path).unwrap();
    assert!(raw_before.agent_context().is_none());

    let mut file_session = ProjectFileSession::open(&project_path).unwrap();
    assert!(
        file_session.session().project().agent_context().is_some(),
        "opening an old project creates context in memory"
    );
    let project_id = file_session.session().project_id();
    let instance_id = file_session.session().project_instance_id();
    let revision = file_session.session().project_revision();
    let noted =
        file_session.handle_application_request(ApplicationRequest::Command(CommandEnvelope {
            command_id: "project.agent_context.notes".to_owned(),
            schema_version: 1,
            project_id,
            project_instance_id: instance_id,
            expected_project_revision: revision,
            arguments: json!({"mode": "replace", "text": "Purpose: keep me across save."}),
        }));
    match noted {
        ApplicationResponse::Command(result) => assert!(result.changed),
        other => panic!("notes command failed: {other:?}"),
    }
    file_session.save().unwrap();
    drop(file_session);

    let saved = load_project_file(&project_path).unwrap();
    assert!(saved.agent_context().is_some());
    assert!(saved.authoring_bundle().is_some());
    let encoded = encode_project(&saved).unwrap();
    assert!(encoded.contains(&format!(
        "\"schema_version\": {}",
        crate::CURRENT_PROJECT_SCHEMA_VERSION
    )));
    assert!(encoded.contains("\"agent_context\""));

    let moved_directory = TempDirectory::new();
    let moved_path = moved_directory.path().join("copied.orproj");
    std::fs::copy(&project_path, &moved_path).unwrap();
    let moved = ProjectFileSession::open(&moved_path).unwrap();
    let context = moved.session().project().agent_context().unwrap();
    assert_eq!(context.manual_notes, "Purpose: keep me across save.");
    assert!(moved.session().project().authoring_bundle().is_some());
    assert_eq!(
        context.source_hash,
        current_context_source_hash(moved.session().project()).unwrap()
    );
}

#[test]
fn old_writer_versions_are_unchanged_by_context_generation() {
    // A plain schema-20 payload with no portable fields still decodes through
    // version 20 and opens with no context key until the file boundary syncs it.
    let encoded = encode_project(&ProjectDocument::new("Legacy Twenty")).unwrap();
    let mut value: Value = serde_json::from_str(&encoded).unwrap();
    value["schema_version"] = json!(20);
    let decoded = decode_project(&value.to_string()).unwrap();
    assert!(decoded.agent_context().is_none());
    assert!(decoded.authoring_bundle().is_none());
    assert!(decoded.assistant_sessions().is_empty());
}

#[test]
fn missing_model_is_manifested_and_animation_curves_and_keyframes_are_packaged() {
    let directory = TempDirectory::new();
    let project_path = directory.path().join("missing.orproj");

    // A Scene3D referencing a model that is not beside the project is reported,
    // not silently treated as bundled.
    let mut scene = crate::sunset_drive_preset();
    scene.objects[0].kind = crate::SceneObjectKind::Model;
    scene.objects[0].model = Some("missing.glb".to_owned());
    let scene_media = MediaItem::scene3d(MediaId::generate(), scene.to_json()).unwrap();
    let mut session = fixed_session();
    session.execute_command(media_add(scene_media, 0)).unwrap();
    let report = session.sync_portable_for_storage(&project_path).unwrap();
    assert_eq!(report.missing_dependency_count, 1);
    let bundle = session.project().authoring_bundle().unwrap();
    assert!(
        bundle
            .manifest
            .missing_dependencies
            .iter()
            .any(|missing| missing.path == "missing.glb" && missing.reason.contains("could not"))
    );
    let verification = crate::verify_bundle(session.project(), Some(directory.path()), None);
    assert!(verification.integrity_ok);
    assert!(!verification.portable_complete);
    assert!(
        verification
            .issues
            .iter()
            .any(|issue| issue.code == "BUNDLE_DEPENDENCY_MISSING")
    );
    assert!(
        session
            .project()
            .agent_context()
            .unwrap()
            .markdown
            .contains("Missing")
    );

    // Keyframes and tone curves are extracted into the bundle animation source
    // and named as material an editor should preserve.
    let mut animated = fixed_session();
    let media = video_media_item_with_duration(
        MEDIA_A,
        "file:///renders/animated.mkv",
        Some(RationalTime::new(2, 1).unwrap()),
        Some(RationalTime::new(2, 1).unwrap()),
    );
    animated.execute_command(media_add(media, 0)).unwrap();
    add_track(&mut animated, TRACK_A, "video").unwrap();
    insert_clip(
        &mut animated,
        CLIP_A,
        TRACK_A,
        MEDIA_A,
        (0, 1),
        (0, 1),
        (2, 1),
    )
    .unwrap();
    let media_id = MediaId::from_str(MEDIA_A).unwrap();
    let duration = RationalTime::new(2, 1).unwrap();
    let content = ClipContent::Media {
        media_id,
        source_range: TimeRange::new(RationalTime::ZERO, duration).unwrap(),
        playback_rate: RationalRate::ONE,
        reversed: false,
        frozen: false,
    };
    let mut visual = VisualSettings::default();
    visual.animation.opacity_basis_points = KeyframeTrack {
        keyframes: vec![
            Keyframe {
                at: RationalTime::ZERO,
                value: 10_000,
                easing: KeyframeEasing::Linear,
            },
            Keyframe {
                at: RationalTime::new(1, 1).unwrap(),
                value: 0,
                easing: KeyframeEasing::EaseInOut,
            },
        ],
    };
    visual.curves = Some(ToneCurves {
        master: ToneCurve::new(vec![
            CurvePoint {
                input: 0,
                output: 0,
            },
            CurvePoint {
                input: 128,
                output: 200,
            },
            CurvePoint {
                input: 255,
                output: 255,
            },
        ])
        .unwrap(),
        ..ToneCurves::default()
    });
    execute(
        &mut animated,
        "timeline.clip.update",
        json!({
            "clip_id": CLIP_A,
            "timeline_duration": {"numerator": 2, "denominator": 1},
            "content": content,
            "settings": ClipSettings::Visual(visual),
        }),
    )
    .unwrap();
    let report = animated.sync_portable_for_storage(&project_path).unwrap();
    assert_eq!(report.source_count, 1);
    let bundle = animated.project().authoring_bundle().unwrap();
    let animation = bundle
        .manifest
        .sources
        .iter()
        .find(|source| source.kind == crate::BundleSourceKind::Animation)
        .unwrap();
    let bytes = bundle.source_bytes(animation).unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    let clip = &value["clips"][0];
    assert_eq!(
        clip["animation"]["opacity_basis_points"]["keyframes"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert!(clip["curves"].is_object());
    let context = animated.project().agent_context().unwrap();
    assert!(context.markdown.contains("keyframes"));
    assert!(context.markdown.contains("tone curves"));
}

#[test]
fn copied_project_restores_bundled_model_on_open() {
    let directory = TempDirectory::new();
    let source_dir = directory.path().join("source");
    std::fs::create_dir_all(&source_dir).unwrap();
    let scene_model = source_dir.join("tiny.glb");
    std::fs::write(&scene_model, vec![7u8; 512]).unwrap();
    let project_path = source_dir.join("scene.orproj");

    let mut scene = crate::sunset_drive_preset();
    scene.objects[0].kind = crate::SceneObjectKind::Model;
    scene.objects[0].model = Some("tiny.glb".to_owned());
    let scene_media = MediaItem::scene3d(MediaId::generate(), scene.to_json_compact()).unwrap();
    let mut session = fixed_session();
    session.execute_command(media_add(scene_media, 0)).unwrap();
    session.sync_portable_for_storage(&project_path).unwrap();
    save_project_file_atomic(&project_path, session.project()).unwrap();

    let moved_dir = directory.path().join("moved");
    std::fs::create_dir_all(&moved_dir).unwrap();
    let moved_path = moved_dir.join("scene.orproj");
    std::fs::copy(&project_path, &moved_path).unwrap();
    assert!(!moved_dir.join("tiny.glb").exists());
    let _opened = ProjectFileSession::open(&moved_path).unwrap();
    assert_eq!(
        std::fs::read(moved_dir.join("tiny.glb")).unwrap(),
        vec![7u8; 512]
    );
}

/// An unchanged source reuses its bundle blob (no recompression); a source whose
/// bytes changed is re-read and re-bundled, even when its size stayed the same.
#[test]
fn an_unchanged_source_reuses_its_blob_and_a_changed_source_rebuilds_it() {
    let directory = TempDirectory::new();
    let project_path = directory.path().join("reuse.orproj");
    std::fs::create_dir_all(directory.path().join("media")).unwrap();
    let source = directory.path().join("media/narration.wav");
    // Above the source-digest cache threshold, so the cached-digest path is used.
    let mut contents = vec![1u8; 128 * 1024];
    std::fs::write(&source, &contents).unwrap();
    let item = MediaItem::new(
        MediaId::generate(),
        MediaSourceRef::project_file("media/narration.wav").unwrap(),
        MediaMetadata::from_probe(vec!["wav".to_owned()], None, contents.len() as u64, vec![]),
    )
    .unwrap();
    let mut session = fixed_session();
    session.execute_command(media_add(item, 0)).unwrap();

    let first = session.sync_portable_for_storage(&project_path).unwrap();
    assert!(first.bundle_changed);
    let bundle = session.project().authoring_bundle().unwrap().clone();
    assert_eq!(bundle.blobs.len(), 1);

    let second = session.sync_portable_for_storage(&project_path).unwrap();
    assert!(
        !second.bundle_changed,
        "an unchanged source must not re-bundle"
    );
    assert_eq!(session.project().authoring_bundle().unwrap(), &bundle);

    // Same size, different byte: the bundle must notice and hold the new bytes.
    contents[0] = 2;
    let unchanged_stamp = std::fs::metadata(&source).unwrap().modified().unwrap();
    std::fs::write(&source, &contents).unwrap();
    // With coarse timestamp granularity a same-size rewrite could land on the
    // same tick; nudge the mtime forward so the fixture does not depend on the
    // filesystem's resolution.
    let touched = unchanged_stamp + std::time::Duration::from_secs(1);
    let _ = std::fs::File::options()
        .write(true)
        .open(&source)
        .and_then(|file| file.set_modified(touched));
    let third = session.sync_portable_for_storage(&project_path).unwrap();
    assert!(
        third.bundle_changed,
        "a changed source must rebuild its blob"
    );
    let rebuilt = session.project().authoring_bundle().unwrap();
    assert_ne!(rebuilt, &bundle);
    let blob = rebuilt.blobs.values().next().unwrap();
    let bytes = crate::portable::decompress_blob(blob).unwrap();
    assert_eq!(bytes[0], 2);
    assert_eq!(bytes.len(), 128 * 1024);
}
