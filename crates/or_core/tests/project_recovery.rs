use or_core::{
    ApplicationRequest, ApplicationResponse, CURRENT_PROJECT_SCHEMA_VERSION,
    CURRENT_RECOVERY_SCHEMA_VERSION, ClipContent, ClipId, ClipSettings, CommandEnvelope,
    MAX_RECOVERY_FILE_BYTES, MarkerId, MediaId, OperationErrorCode, ProjectDocument,
    ProjectFileSession, ProjectRecoveryError, ProjectRevision, ProjectSession, RationalRate,
    RationalTime, RecoveryApplyOutcome, RecoveryConflictReason, RecoveryInspection, TextFormatting,
    TimeRange, TrackId, TrackKind, VisualSettings, apply_project_recovery, decode_project,
    discard_project_recovery, encode_project, inspect_project_recovery, load_project_file,
    save_project_file_atomic, write_recovery_checkpoint,
};
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    fs::{self, File},
    path::{Path, PathBuf},
    str::FromStr,
};
use uuid::Uuid;

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("or-project-recovery-{}", Uuid::new_v4()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn project_path(&self) -> PathBuf {
        self.0.join("example.orproj")
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn rename(project: &ProjectDocument, names: &[&str]) -> (ProjectDocument, String) {
    let mut session = ProjectSession::open(project.clone());
    let instance_id = session.project_instance_id().to_string();
    for name in names {
        session
            .execute_command(CommandEnvelope {
                command_id: "project.rename".to_owned(),
                schema_version: 1,
                project_id: session.project_id(),
                project_instance_id: session.project_instance_id(),
                expected_project_revision: session.project_revision(),
                arguments: json!({ "name": name }),
            })
            .unwrap();
    }
    (session.project().clone(), instance_id)
}

fn project_at(project: &ProjectDocument, revision: ProjectRevision, name: &str) -> ProjectDocument {
    let mut value: Value = serde_json::from_str(&encode_project(project).unwrap()).unwrap();
    value["project"]["revision"] = json!(revision.value());
    value["project"]["name"] = json!(name);
    decode_project(&serde_json::to_string(&value).unwrap()).unwrap()
}

fn recovery_path(project_path: &Path) -> PathBuf {
    let mut name = OsString::from(".");
    name.push(project_path.file_name().unwrap());
    name.push(".or-recovery");
    let parent = project_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    parent.join(name)
}

fn recovery_wire(base: &ProjectDocument, recovery: &ProjectDocument) -> Value {
    json!({
        "format": "opencut-reinforced-recovery",
        "schema_version": 1,
        "base_project": serde_json::from_str::<Value>(&encode_project(base).unwrap()).unwrap(),
        "recovery_project": serde_json::from_str::<Value>(&encode_project(recovery).unwrap()).unwrap(),
    })
}

fn v1_project_value(project: &ProjectDocument) -> Value {
    let mut value: Value = serde_json::from_str(&encode_project(project).unwrap()).unwrap();
    value["schema_version"] = json!(1);
    value["project"].as_object_mut().unwrap().remove("media");
    value["project"].as_object_mut().unwrap().remove("timeline");
    value
}

fn v2_project_value(project: &ProjectDocument) -> Value {
    let mut value: Value = serde_json::from_str(&encode_project(project).unwrap()).unwrap();
    value["schema_version"] = json!(2);
    value["project"].as_object_mut().unwrap().remove("timeline");
    value
}

fn write_raw_recovery(project_path: &Path, value: &Value) {
    fs::write(
        recovery_path(project_path),
        serde_json::to_vec(value).unwrap(),
    )
    .unwrap();
}

fn assert_no_temp_orphans(directory: &Path) {
    for entry in fs::read_dir(directory).unwrap() {
        let name = entry.unwrap().file_name();
        assert!(
            !name.to_string_lossy().contains(".or-tmp-"),
            "temporary file was left behind: {name:?}"
        );
    }
}

fn recovery_project_with_timeline_media() -> ProjectDocument {
    let project = ProjectDocument::new("Timeline recovery");
    let mut wire: Value = serde_json::from_str(&encode_project(&project).unwrap()).unwrap();
    wire["project"]["media"] = json!([{
        "id": "44444444-4444-4444-8444-444444444444",
        "source": {"kind": "local_file", "uri": "file:///C:/missing/recovery-timeline.mov"},
        "metadata": {
            "format_names": ["matroska"],
            "duration": null,
            "file_size_bytes": 42,
            "streams": [{
                "kind": "video",
                "metadata": {
                    "index": 0,
                    "codec_name": null,
                    "width": 1920,
                    "height": 1080,
                    "pixel_format": null,
                    "average_frame_rate": {"numerator": 24, "denominator": 1},
                    "duration": null
                }
            }]
        }
    }]);
    decode_project(&wire.to_string()).unwrap()
}

fn recovery_timeline_command(session: &mut ProjectFileSession, command_id: &str, arguments: Value) {
    let project = session.session();
    let request = ApplicationRequest::Command(CommandEnvelope {
        command_id: command_id.to_owned(),
        schema_version: 1,
        project_id: project.project_id(),
        project_instance_id: project.project_instance_id(),
        expected_project_revision: project.project_revision(),
        arguments,
    });
    match session.handle_application_request(request) {
        ApplicationResponse::Command(result) => assert!(result.changed),
        ApplicationResponse::Error(error) => panic!("{command_id} failed: {error}"),
        response => panic!("{command_id} returned unexpected response: {response:?}"),
    }
}

#[test]
fn no_sidecar_inspects_none_and_apply_is_controlled() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("Saved");
    save_project_file_atomic(&path, &base).unwrap();

    assert_eq!(
        inspect_project_recovery(&path).unwrap(),
        RecoveryInspection::None
    );
    assert!(matches!(
        apply_project_recovery(&path),
        Err(ProjectRecoveryError::NoCheckpoint)
    ));
    assert_eq!(load_project_file(path).unwrap(), base);
}

#[test]
fn valid_checkpoint_inspects_candidate_with_metadata_and_recovered_document() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    let (recovery, _) = rename(&base, &["B"]);
    save_project_file_atomic(&path, &base).unwrap();

    write_recovery_checkpoint(&path, &base, &recovery).unwrap();
    let before = fs::read(recovery_path(&path)).unwrap();
    let wire: Value = serde_json::from_slice(&before).unwrap();
    let inspection = inspect_project_recovery(&path).unwrap();

    let RecoveryInspection::Candidate(candidate) = inspection else {
        panic!("expected a recovery candidate");
    };
    assert_eq!(candidate.metadata().project_id, base.id());
    assert_eq!(candidate.metadata().base_revision, ProjectRevision::INITIAL);
    assert_eq!(
        candidate.metadata().recovery_revision,
        ProjectRevision::new(1)
    );
    assert_eq!(candidate.recovery_project(), &recovery);
    assert_eq!(load_project_file(&path).unwrap(), base);
    assert_eq!(fs::read(recovery_path(&path)).unwrap(), before);
    assert_eq!(wire.as_object().unwrap().len(), 4);
    assert_eq!(wire["format"], "opencut-reinforced-recovery");
    assert_eq!(wire["schema_version"], CURRENT_RECOVERY_SCHEMA_VERSION);
    assert_eq!(wire["base"]["project_id"], base.id().to_string());
    assert_eq!(wire["base"]["revision"], base.revision().value());
    assert_eq!(
        wire["base"]["user_content_digest"],
        base.user_content_digest().unwrap()
    );
    assert_eq!(
        wire["recovery_project"]["format"],
        "opencut-reinforced-project"
    );
}

#[test]
fn dirty_timeline_commands_round_trip_through_recovery_snapshot_and_apply() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = recovery_project_with_timeline_media();
    save_project_file_atomic(&path, &base).unwrap();
    let mut session = ProjectFileSession::open(&path).unwrap();
    let project_id = session.session().project_id();
    let track_id = TrackId::from_str("22222222-2222-4222-8222-222222222222").unwrap();
    let clip_id = ClipId::from_str("33333333-3333-4333-8333-333333333333").unwrap();
    let media_id = MediaId::from_str("44444444-4444-4444-8444-444444444444").unwrap();

    recovery_timeline_command(
        &mut session,
        "timeline.track.add",
        json!({"track_id": track_id, "kind": "video"}),
    );
    recovery_timeline_command(
        &mut session,
        "timeline.clip.insert",
        json!({
            "clip_id": clip_id,
            "track_id": track_id,
            "media_id": media_id,
            "timeline_start": {"numerator": 3004, "denominator": 1001},
            "source_range": {
                "start": {"numerator": 1, "denominator": 2},
                "duration": {"numerator": 2, "denominator": 1},
            }
        }),
    );
    let marker_id = MarkerId::from_str("11111111-1111-4111-8111-111111111111").unwrap();
    recovery_timeline_command(
        &mut session,
        "timeline.marker.add",
        json!({
            "marker_id": marker_id,
            "timeline_time": {"numerator": 12, "denominator": 1},
            "label": "recovery marker"
        }),
    );
    recovery_timeline_command(
        &mut session,
        "timeline.sequence.set_frame_rate",
        json!({"sequence_frame_rate": {"numerator": 24_000, "denominator": 1_001}}),
    );
    let recovery = session.session().project().clone();
    assert_eq!(recovery.revision(), ProjectRevision::new(4));
    assert!(session.is_dirty());
    assert_eq!(load_project_file(&path).unwrap(), base);

    write_recovery_checkpoint(&path, &base, &recovery).unwrap();
    let sidecar: Value = serde_json::from_slice(&fs::read(recovery_path(&path)).unwrap()).unwrap();
    assert_eq!(sidecar["schema_version"], CURRENT_RECOVERY_SCHEMA_VERSION);
    assert_eq!(
        sidecar["recovery_project"]["schema_version"],
        CURRENT_PROJECT_SCHEMA_VERSION
    );
    let RecoveryInspection::Candidate(candidate) = inspect_project_recovery(&path).unwrap() else {
        panic!("expected a timeline recovery candidate");
    };
    assert_eq!(candidate.metadata().project_id, project_id);
    assert_eq!(candidate.metadata().base_revision, ProjectRevision::INITIAL);
    assert_eq!(
        candidate.metadata().recovery_revision,
        ProjectRevision::new(4)
    );
    assert_eq!(candidate.recovery_project(), &recovery);

    assert!(matches!(
        apply_project_recovery(&path).unwrap(),
        RecoveryApplyOutcome::AppliedAndCleaned
    ));
    let applied = load_project_file(&path).unwrap();
    assert_eq!(applied.id(), project_id);
    assert_eq!(applied.revision(), ProjectRevision::new(4));
    assert_eq!(
        applied.timeline().sequence_frame_rate(),
        Some(RationalRate::new(24_000, 1_001).unwrap())
    );
    assert_eq!(applied.timeline().markers()[0].id(), marker_id);
    assert_eq!(applied.timeline().markers()[0].label(), "recovery marker");
    assert_eq!(applied.timeline().tracks().len(), 1);
    assert_eq!(applied.timeline().tracks()[0].id(), track_id);
    assert_eq!(applied.timeline().tracks()[0].kind(), TrackKind::Video);
    assert_eq!(applied.timeline().tracks()[0].clips().len(), 1);
    let clip = &applied.timeline().tracks()[0].clips()[0];
    assert_eq!(clip.id(), clip_id);
    assert_eq!(clip.media_id(), Some(media_id));
    assert_eq!(
        clip.timeline_start(),
        RationalTime::new(3004, 1001).unwrap()
    );
    assert_eq!(
        clip.source_range(),
        Some(
            TimeRange::new(
                RationalTime::new(1, 2).unwrap(),
                RationalTime::new(2, 1).unwrap()
            )
            .unwrap()
        )
    );
    assert!(!recovery_path(&path).exists());

    let mut reopened = ProjectFileSession::open(&path).unwrap();
    let no_undo =
        reopened.handle_application_request(ApplicationRequest::Command(CommandEnvelope {
            command_id: "history.undo".to_owned(),
            schema_version: 1,
            project_id,
            project_instance_id: reopened.session().project_instance_id(),
            expected_project_revision: ProjectRevision::new(4),
            arguments: json!({}),
        }));
    assert!(
        matches!(no_undo, ApplicationResponse::Error(error) if error.code == OperationErrorCode::NothingToUndo)
    );
}

#[test]
fn recovery_v1_preserves_typed_text_clips_through_a_current_schema_snapshot_and_apply() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("Typed recovery");
    save_project_file_atomic(&path, &base).unwrap();
    let mut session = ProjectFileSession::open(&path).unwrap();
    let project_id = session.session().project_id();
    let instance_id = session.session().project_instance_id();
    let track_id = TrackId::from_str("22222222-2222-4222-8222-222222222222").unwrap();
    let clip_id = ClipId::from_str("33333333-3333-4333-8333-333333333333").unwrap();

    let track_add = CommandEnvelope::add_timeline_track(
        project_id,
        instance_id,
        session.session().project_revision(),
        track_id,
        TrackKind::Text,
    );
    assert!(matches!(
        session.handle_application_request(ApplicationRequest::Command(track_add)),
        ApplicationResponse::Command(result) if result.changed
    ));
    let insert = CommandEnvelope::insert_timeline_clip_content(
        project_id,
        instance_id,
        session.session().project_revision(),
        clip_id,
        track_id,
        RationalTime::new(3004, 1001).unwrap(),
        RationalTime::new(250, 1001).unwrap(),
        ClipContent::Text {
            text: "Autosaved title".to_owned(),
            formatting: TextFormatting::default(),
        },
        ClipSettings::Visual(VisualSettings::default()),
    );
    assert!(matches!(
        session.handle_application_request(ApplicationRequest::Command(insert)),
        ApplicationResponse::Command(result) if result.changed
    ));

    let recovered = session.session().project().clone();
    assert_eq!(recovered.revision(), ProjectRevision::new(2));
    write_recovery_checkpoint(&path, &base, &recovered).unwrap();
    let sidecar: Value = serde_json::from_slice(&fs::read(recovery_path(&path)).unwrap()).unwrap();
    assert_eq!(sidecar["schema_version"], CURRENT_RECOVERY_SCHEMA_VERSION);
    assert_eq!(
        sidecar["recovery_project"]["schema_version"],
        CURRENT_PROJECT_SCHEMA_VERSION
    );
    assert_eq!(
        sidecar["recovery_project"]["project"]["timeline"]["tracks"][0]["clips"][0]["timeline_start"]
            ["numerator"],
        3004
    );
    assert_eq!(
        sidecar["recovery_project"]["project"]["timeline"]["tracks"][0]["clips"][0]["content"]["type"],
        "text"
    );

    let RecoveryInspection::Candidate(candidate) = inspect_project_recovery(&path).unwrap() else {
        panic!("expected the typed recovery candidate");
    };
    assert_eq!(candidate.recovery_project(), &recovered);
    assert!(matches!(
        apply_project_recovery(&path).unwrap(),
        RecoveryApplyOutcome::AppliedAndCleaned
    ));
    assert_eq!(load_project_file(&path).unwrap(), recovered);
    let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["schema_version"], CURRENT_PROJECT_SCHEMA_VERSION);
}

#[test]
fn recovery_v1_sidecar_still_reads_nested_v1_projects_and_applies_at_the_current_schema() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("Legacy base");
    let mut recovery_value = v1_project_value(&base);
    recovery_value["project"]["revision"] = json!(base.revision().value() + 1);
    recovery_value["project"]["name"] = json!("Recovered legacy");
    let recovery = decode_project(&serde_json::to_string(&recovery_value).unwrap()).unwrap();
    fs::write(&path, serde_json::to_vec(&v1_project_value(&base)).unwrap()).unwrap();
    write_raw_recovery(
        &path,
        &json!({
            "format": "opencut-reinforced-recovery",
            "schema_version": 1,
            "base_project": v1_project_value(&base),
            "recovery_project": recovery_value,
        }),
    );

    let RecoveryInspection::Candidate(candidate) = inspect_project_recovery(&path).unwrap() else {
        panic!("expected the legacy recovery candidate to remain readable");
    };
    assert_eq!(candidate.recovery_project(), &recovery);
    assert!(matches!(
        apply_project_recovery(&path).unwrap(),
        RecoveryApplyOutcome::AppliedAndCleaned
    ));
    let applied = load_project_file(&path).unwrap();
    assert_eq!(applied.revision(), ProjectRevision::new(1));
    assert_eq!(applied.name(), "Recovered legacy");
    let encoded: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(encoded["schema_version"], CURRENT_PROJECT_SCHEMA_VERSION);
}

#[test]
fn recovery_v1_sidecar_still_reads_nested_v2_projects_and_saves_at_the_current_schema() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("Legacy v2 base");
    let base_value = v2_project_value(&base);
    let mut recovery_value = v2_project_value(&base);
    recovery_value["project"]["revision"] = json!(1);
    recovery_value["project"]["name"] = json!("Recovered v2");
    let recovery = decode_project(&recovery_value.to_string()).unwrap();
    fs::write(&path, serde_json::to_vec(&base_value).unwrap()).unwrap();
    write_raw_recovery(
        &path,
        &json!({
            "format": "opencut-reinforced-recovery",
            "schema_version": 1,
            "base_project": base_value,
            "recovery_project": recovery_value,
        }),
    );

    let RecoveryInspection::Candidate(candidate) = inspect_project_recovery(&path).unwrap() else {
        panic!("expected the nested v2 recovery candidate to remain readable");
    };
    assert_eq!(candidate.recovery_project(), &recovery);
    assert!(matches!(
        apply_project_recovery(&path).unwrap(),
        RecoveryApplyOutcome::AppliedAndCleaned
    ));
    assert_eq!(load_project_file(&path).unwrap(), recovery);
    let encoded: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(encoded["schema_version"], CURRENT_PROJECT_SCHEMA_VERSION);
}

#[test]
fn recovery_v3_snapshot_inspects_applies_and_reloads_timeline_at_the_current_schema_without_revision_change()
 {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("Saved base");
    save_project_file_atomic(&path, &base).unwrap();
    let mut recovery_value: Value = serde_json::from_str(&encode_project(&base).unwrap()).unwrap();
    recovery_value["project"]["revision"] = json!(1);
    recovery_value["project"]["name"] = json!("Recovered timeline");
    recovery_value["project"]["media"] = json!([{
        "id": "22222222-2222-4222-8222-222222222222",
        "source": {"kind": "local_file", "uri": "file:///C:/missing/offline.mov"},
        "metadata": {
            "format_names": ["mov"],
            "duration": {"numerator": 5, "denominator": 1},
            "file_size_bytes": 0,
            "streams": [{
                "kind": "video",
                "metadata": {
                    "index": 0,
                    "codec_name": "h264",
                    "width": 1920,
                    "height": 1080,
                    "pixel_format": "yuv420p",
                    "average_frame_rate": {"numerator": 24, "denominator": 1},
                    "duration": {"numerator": 5, "denominator": 1}
                }
            }]
        }
    }]);
    recovery_value["project"]["timeline"] = json!({"tracks": [{
        "id": "33333333-3333-4333-8333-333333333333",
        "kind": "video",
        "clips": [{
            "id": "44444444-4444-4444-8444-444444444444",
            "media_id": "22222222-2222-4222-8222-222222222222",
            "timeline_start": {"numerator": 0, "denominator": 1},
            "source_range": {
                "start": {"numerator": 1, "denominator": 1},
                "duration": {"numerator": 2, "denominator": 1}
            }
        }]
    }]});
    recovery_value["schema_version"] = json!(3);
    let recovery = decode_project(&recovery_value.to_string()).unwrap();
    write_raw_recovery(
        &path,
        &json!({
            "format": "opencut-reinforced-recovery",
            "schema_version": 1,
            "base_project": serde_json::from_str::<Value>(&encode_project(&base).unwrap()).unwrap(),
            "recovery_project": recovery_value,
        }),
    );

    let RecoveryInspection::Candidate(candidate) = inspect_project_recovery(&path).unwrap() else {
        panic!("expected the v3 recovery candidate");
    };
    assert_eq!(candidate.recovery_project(), &recovery);
    assert_eq!(
        candidate.metadata().recovery_revision,
        ProjectRevision::new(1)
    );
    assert!(matches!(
        apply_project_recovery(&path).unwrap(),
        RecoveryApplyOutcome::AppliedAndCleaned
    ));
    let applied = load_project_file(&path).unwrap();
    assert_eq!(applied, recovery);
    assert_eq!(applied.revision(), ProjectRevision::new(1));
    assert_eq!(applied.timeline(), recovery.timeline());
    let encoded: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(encoded["schema_version"], CURRENT_PROJECT_SCHEMA_VERSION);
}

#[test]
fn checkpoint_write_preserves_canonical_file_and_input_documents() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    let (recovery, _) = rename(&base, &["B"]);
    let original_base = base.clone();
    let original_recovery = recovery.clone();
    save_project_file_atomic(&path, &base).unwrap();

    write_recovery_checkpoint(&path, &base, &recovery).unwrap();

    assert_eq!(load_project_file(&path).unwrap(), base);
    assert_eq!(base, original_base);
    assert_eq!(recovery, original_recovery);
}

#[test]
fn repeated_checkpoint_replaces_old_snapshot_using_the_same_disk_base() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    let (first, _) = rename(&base, &["B"]);
    let (latest, _) = rename(&first, &["C"]);
    save_project_file_atomic(&path, &base).unwrap();

    write_recovery_checkpoint(&path, &base, &first).unwrap();
    write_recovery_checkpoint(&path, &base, &latest).unwrap();

    let RecoveryInspection::Candidate(candidate) = inspect_project_recovery(&path).unwrap() else {
        panic!("expected latest checkpoint to remain a candidate");
    };
    assert_eq!(candidate.metadata().base_revision, ProjectRevision::INITIAL);
    assert_eq!(
        candidate.metadata().recovery_revision,
        ProjectRevision::new(2)
    );
    assert_eq!(candidate.recovery_project(), &latest);
    assert_eq!(load_project_file(&path).unwrap(), base);
    assert_no_temp_orphans(&directory.0);
}

#[test]
fn wrong_write_base_does_not_create_or_replace_a_checkpoint() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    let (recovery, _) = rename(&base, &["B"]);
    save_project_file_atomic(&path, &base).unwrap();
    write_recovery_checkpoint(&path, &base, &recovery).unwrap();
    let original_checkpoint = fs::read(recovery_path(&path)).unwrap();
    let other_base = ProjectDocument::new("Other");
    let (other_recovery, _) = rename(&other_base, &["Other recovery"]);

    assert!(matches!(
        write_recovery_checkpoint(&path, &other_base, &other_recovery),
        Err(ProjectRecoveryError::DiskBaseMismatch)
    ));
    assert_eq!(load_project_file(&path).unwrap(), base);
    assert_eq!(fs::read(recovery_path(&path)).unwrap(), original_checkpoint);
}

#[test]
fn checkpoint_rejects_different_project_ids_before_filesystem_mutation() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    let foreign = ProjectDocument::new("Foreign");
    let (recovery, _) = rename(&foreign, &["Foreign changed"]);
    save_project_file_atomic(&path, &base).unwrap();

    assert!(matches!(
        write_recovery_checkpoint(&path, &base, &recovery),
        Err(ProjectRecoveryError::ProjectIdMismatch)
    ));
    assert!(!recovery_path(&path).exists());
    assert_eq!(load_project_file(&path).unwrap(), base);
}

#[test]
fn checkpoint_rejects_equal_revisions() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    let recovery = project_at(&base, base.revision(), "Different");
    save_project_file_atomic(&path, &base).unwrap();

    assert!(matches!(
        write_recovery_checkpoint(&path, &base, &recovery),
        Err(ProjectRecoveryError::InvalidRevisionOrdering)
    ));
    assert!(!recovery_path(&path).exists());
}

#[test]
fn checkpoint_rejects_lower_revisions() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let (base, _) = rename(&ProjectDocument::new("A"), &["B"]);
    let recovery = project_at(&base, ProjectRevision::INITIAL, "Older");
    save_project_file_atomic(&path, &base).unwrap();

    assert!(matches!(
        write_recovery_checkpoint(&path, &base, &recovery),
        Err(ProjectRecoveryError::InvalidRevisionOrdering)
    ));
    assert!(!recovery_path(&path).exists());
}

#[test]
fn apply_candidate_atomically_saves_snapshot_without_an_increment() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    let (recovery, _) = rename(&base, &["B"]);
    save_project_file_atomic(&path, &base).unwrap();
    write_recovery_checkpoint(&path, &base, &recovery).unwrap();

    assert!(matches!(
        apply_project_recovery(&path).unwrap(),
        RecoveryApplyOutcome::AppliedAndCleaned
    ));
    assert_eq!(load_project_file(&path).unwrap(), recovery);
    assert!(!recovery_path(&path).exists());
}

#[test]
fn apply_preserves_project_id() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    let (recovery, _) = rename(&base, &["B"]);
    save_project_file_atomic(&path, &base).unwrap();
    write_recovery_checkpoint(&path, &base, &recovery).unwrap();

    apply_project_recovery(&path).unwrap();

    let saved = load_project_file(&path).unwrap();
    assert_eq!(saved.id(), base.id());
    assert_eq!(saved.id(), recovery.id());
}

#[test]
fn recovery_does_not_persist_runtime_session_state() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    let (recovery, old_instance_id) = rename(&base, &["B"]);
    save_project_file_atomic(&path, &base).unwrap();
    write_recovery_checkpoint(&path, &base, &recovery).unwrap();

    let sidecar = fs::read_to_string(recovery_path(&path)).unwrap();
    assert!(!sidecar.contains(&old_instance_id));
    for runtime_field in [
        "ProjectInstanceId",
        "project_instance_id",
        "history",
        "undo",
        "redo",
    ] {
        assert!(!sidecar.contains(runtime_field));
    }
    apply_project_recovery(&path).unwrap();
    let mut reopened = ProjectSession::open(load_project_file(&path).unwrap());
    assert_ne!(reopened.project_instance_id().to_string(), old_instance_id);
    let undo = reopened.execute_command(CommandEnvelope {
        command_id: "history.undo".to_owned(),
        schema_version: 1,
        project_id: reopened.project_id(),
        project_instance_id: reopened.project_instance_id(),
        expected_project_revision: reopened.project_revision(),
        arguments: json!({}),
    });
    assert_eq!(
        undo.unwrap_err().code,
        or_core::OperationErrorCode::NothingToUndo
    );
}

#[test]
fn normal_save_makes_recovery_stale_and_explicit_discard_keeps_saved_state() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    let (recovery, _) = rename(&base, &["B"]);
    save_project_file_atomic(&path, &base).unwrap();
    write_recovery_checkpoint(&path, &base, &recovery).unwrap();
    save_project_file_atomic(&path, &recovery).unwrap();

    assert!(matches!(
        inspect_project_recovery(&path).unwrap(),
        RecoveryInspection::Stale(_)
    ));
    assert!(matches!(
        apply_project_recovery(&path),
        Err(ProjectRecoveryError::StaleCheckpoint)
    ));
    assert!(discard_project_recovery(&path).unwrap());
    assert_eq!(load_project_file(&path).unwrap(), recovery);
}

#[test]
fn canonical_revision_newer_than_recovery_is_stale() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    let (recovery, _) = rename(&base, &["B"]);
    let (newer, _) = rename(&recovery, &["C"]);
    save_project_file_atomic(&path, &base).unwrap();
    write_recovery_checkpoint(&path, &base, &recovery).unwrap();
    save_project_file_atomic(&path, &newer).unwrap();

    assert!(matches!(
        inspect_project_recovery(&path).unwrap(),
        RecoveryInspection::Stale(_)
    ));
    assert_eq!(load_project_file(&path).unwrap(), newer);
}

#[test]
fn same_base_revision_with_different_canonical_content_is_conflict() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    let (recovery, _) = rename(&base, &["B"]);
    let changed = project_at(&base, base.revision(), "External edit");
    save_project_file_atomic(&path, &base).unwrap();
    write_recovery_checkpoint(&path, &base, &recovery).unwrap();
    save_project_file_atomic(&path, &changed).unwrap();

    assert!(matches!(
        inspect_project_recovery(&path).unwrap(),
        RecoveryInspection::Conflict {
            reason: RecoveryConflictReason::ChangedLineage,
            ..
        }
    ));
    assert_eq!(load_project_file(&path).unwrap(), changed);
}

#[test]
fn canonical_revision_between_base_and_recovery_is_conflict() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let (base, _) = rename(&ProjectDocument::new("A"), &["Base revision 1"]);
    let (recovery, _) = rename(&base, &["Intermediate", "Recovery revision 3"]);
    let (external, _) = rename(&base, &["External revision 2"]);
    save_project_file_atomic(&path, &base).unwrap();
    write_recovery_checkpoint(&path, &base, &recovery).unwrap();
    save_project_file_atomic(&path, &external).unwrap();

    assert!(matches!(
        inspect_project_recovery(&path).unwrap(),
        RecoveryInspection::Conflict { .. }
    ));
    assert_eq!(load_project_file(&path).unwrap(), external);
}

#[test]
fn foreign_canonical_project_is_conflict() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    let (recovery, _) = rename(&base, &["B"]);
    let foreign = ProjectDocument::new("Foreign");
    save_project_file_atomic(&path, &base).unwrap();
    write_recovery_checkpoint(&path, &base, &recovery).unwrap();
    save_project_file_atomic(&path, &foreign).unwrap();

    assert!(matches!(
        inspect_project_recovery(&path).unwrap(),
        RecoveryInspection::Conflict {
            reason: RecoveryConflictReason::ForeignProject,
            ..
        }
    ));
    assert!(matches!(
        apply_project_recovery(&path),
        Err(ProjectRecoveryError::RecoveryConflict)
    ));
    assert_eq!(load_project_file(&path).unwrap(), foreign);
}

#[test]
fn missing_canonical_is_orphaned_conflict_and_is_not_recreated() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    let (recovery, _) = rename(&base, &["B"]);
    save_project_file_atomic(&path, &base).unwrap();
    write_recovery_checkpoint(&path, &base, &recovery).unwrap();
    fs::remove_file(&path).unwrap();

    assert!(matches!(
        inspect_project_recovery(&path).unwrap(),
        RecoveryInspection::Conflict {
            reason: RecoveryConflictReason::Orphaned,
            ..
        }
    ));
    assert!(matches!(
        apply_project_recovery(&path),
        Err(ProjectRecoveryError::RecoveryConflict)
    ));
    assert!(!path.exists());
    assert!(recovery_path(&path).exists());
}

#[test]
fn malformed_recovery_returns_controlled_error_and_canonical_remains_loadable() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    save_project_file_atomic(&path, &base).unwrap();
    fs::write(recovery_path(&path), b"{ broken").unwrap();

    assert!(matches!(
        inspect_project_recovery(&path),
        Err(ProjectRecoveryError::InvalidEnvelope)
    ));
    assert_eq!(load_project_file(&path).unwrap(), base);
}

#[test]
fn wrong_recovery_format_marker_is_rejected() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    let (recovery, _) = rename(&base, &["B"]);
    save_project_file_atomic(&path, &base).unwrap();
    let mut wire = recovery_wire(&base, &recovery);
    wire["format"] = json!("wrong-format");
    write_raw_recovery(&path, &wire);

    assert!(matches!(
        inspect_project_recovery(&path),
        Err(ProjectRecoveryError::WrongFormatMarker)
    ));
}

#[test]
fn unsupported_recovery_schema_is_rejected_without_v1_decode() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    let (recovery, _) = rename(&base, &["B"]);
    save_project_file_atomic(&path, &base).unwrap();
    let mut wire = recovery_wire(&base, &recovery);
    wire["schema_version"] = json!(CURRENT_RECOVERY_SCHEMA_VERSION + 1);
    write_raw_recovery(&path, &wire);

    assert!(matches!(
        inspect_project_recovery(&path),
        Err(ProjectRecoveryError::UnsupportedSchemaVersion(version))
            if version == u64::from(CURRENT_RECOVERY_SCHEMA_VERSION) + 1
    ));
}

#[test]
fn unknown_recovery_root_fields_are_rejected() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    let (recovery, _) = rename(&base, &["B"]);
    save_project_file_atomic(&path, &base).unwrap();
    let mut wire = recovery_wire(&base, &recovery);
    wire["unexpected"] = json!(true);
    write_raw_recovery(&path, &wire);

    assert!(matches!(
        inspect_project_recovery(&path),
        Err(ProjectRecoveryError::InvalidEnvelope)
    ));
}

#[test]
fn invalid_nested_base_uses_project_codec_validation() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    let (recovery, _) = rename(&base, &["B"]);
    save_project_file_atomic(&path, &base).unwrap();
    let mut wire = recovery_wire(&base, &recovery);
    wire["base_project"] = json!({ "invalid": true });
    write_raw_recovery(&path, &wire);

    assert!(matches!(
        inspect_project_recovery(&path),
        Err(ProjectRecoveryError::InvalidBaseProject(_))
    ));
}

#[test]
fn invalid_nested_recovery_uses_project_codec_validation() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    let (recovery, _) = rename(&base, &["B"]);
    save_project_file_atomic(&path, &base).unwrap();
    let mut wire = recovery_wire(&base, &recovery);
    wire["recovery_project"] = json!({ "invalid": true });
    write_raw_recovery(&path, &wire);

    assert!(matches!(
        inspect_project_recovery(&path),
        Err(ProjectRecoveryError::InvalidRecoveryProject(_))
    ));
}

#[test]
fn oversized_recovery_is_rejected_before_reading_the_payload() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    save_project_file_atomic(&path, &ProjectDocument::new("A")).unwrap();
    File::create(recovery_path(&path))
        .unwrap()
        .set_len(MAX_RECOVERY_FILE_BYTES + 1)
        .unwrap();

    assert!(matches!(
        inspect_project_recovery(&path),
        Err(ProjectRecoveryError::FileTooLarge { max_bytes })
            if max_bytes == MAX_RECOVERY_FILE_BYTES
    ));
}

#[test]
fn invalid_recovery_utf8_is_rejected_without_lossy_conversion() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    save_project_file_atomic(&path, &ProjectDocument::new("A")).unwrap();
    fs::write(recovery_path(&path), [0xff, 0xfe]).unwrap();

    assert!(matches!(
        inspect_project_recovery(&path),
        Err(ProjectRecoveryError::InvalidUtf8)
    ));
}

#[test]
fn discard_valid_checkpoint_is_idempotent_and_leaves_canonical_unchanged() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    let (recovery, _) = rename(&base, &["B"]);
    save_project_file_atomic(&path, &base).unwrap();
    write_recovery_checkpoint(&path, &base, &recovery).unwrap();

    assert!(discard_project_recovery(&path).unwrap());
    assert!(!discard_project_recovery(&path).unwrap());
    assert!(!recovery_path(&path).exists());
    assert_eq!(load_project_file(&path).unwrap(), base);
}

#[test]
fn discard_malformed_checkpoint_does_not_require_decode_or_change_project() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    save_project_file_atomic(&path, &base).unwrap();
    fs::write(recovery_path(&path), b"not valid recovery JSON").unwrap();

    assert!(discard_project_recovery(&path).unwrap());
    assert!(!recovery_path(&path).exists());
    assert_eq!(load_project_file(&path).unwrap(), base);
}

#[test]
fn apply_revalidates_after_prior_inspection_and_preserves_conflicting_checkpoint() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    let (recovery, _) = rename(&base, &["B"]);
    let changed = project_at(&base, base.revision(), "External");
    save_project_file_atomic(&path, &base).unwrap();
    write_recovery_checkpoint(&path, &base, &recovery).unwrap();
    assert!(matches!(
        inspect_project_recovery(&path).unwrap(),
        RecoveryInspection::Candidate(_)
    ));
    save_project_file_atomic(&path, &changed).unwrap();

    assert!(matches!(
        apply_project_recovery(&path),
        Err(ProjectRecoveryError::RecoveryConflict)
    ));
    assert_eq!(load_project_file(&path).unwrap(), changed);
    assert!(recovery_path(&path).exists());
}

#[test]
fn same_recovery_revision_with_different_content_is_conflict() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    let (recovery, _) = rename(&base, &["B"]);
    let changed = project_at(&recovery, recovery.revision(), "Different at same revision");
    save_project_file_atomic(&path, &base).unwrap();
    write_recovery_checkpoint(&path, &base, &recovery).unwrap();
    save_project_file_atomic(&path, &changed).unwrap();

    assert!(matches!(
        inspect_project_recovery(&path).unwrap(),
        RecoveryInspection::Conflict {
            reason: RecoveryConflictReason::ChangedLineage,
            ..
        }
    ));
}

#[test]
fn canonical_rollback_below_base_revision_is_conflict() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let (base, _) = rename(&ProjectDocument::new("A"), &["B", "C"]);
    let (recovery, _) = rename(&base, &["D"]);
    let rollback = project_at(&base, ProjectRevision::new(1), "Rollback");
    save_project_file_atomic(&path, &base).unwrap();
    write_recovery_checkpoint(&path, &base, &recovery).unwrap();
    save_project_file_atomic(&path, &rollback).unwrap();

    assert!(matches!(
        inspect_project_recovery(&path).unwrap(),
        RecoveryInspection::Conflict { .. }
    ));
}

#[test]
fn successful_checkpoint_replacement_and_apply_leave_no_temp_orphans() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    let (first, _) = rename(&base, &["B"]);
    let (latest, _) = rename(&first, &["C"]);
    save_project_file_atomic(&path, &base).unwrap();
    write_recovery_checkpoint(&path, &base, &first).unwrap();
    assert_no_temp_orphans(&directory.0);
    write_recovery_checkpoint(&path, &base, &latest).unwrap();
    assert_no_temp_orphans(&directory.0);
    apply_project_recovery(&path).unwrap();
    assert_no_temp_orphans(&directory.0);
}

#[test]
fn checkpoint_inspection_apply_and_discard_work_with_unicode_paths() {
    let directory = TestDirectory::new();
    let unicode_directory = directory.0.join("Tiếng Việt 🎬");
    fs::create_dir(&unicode_directory).unwrap();
    let path = unicode_directory.join("dự án.orproj");
    let base = ProjectDocument::new("A");
    let (recovery, _) = rename(&base, &["B"]);
    save_project_file_atomic(&path, &base).unwrap();
    write_recovery_checkpoint(&path, &base, &recovery).unwrap();
    assert!(matches!(
        inspect_project_recovery(&path).unwrap(),
        RecoveryInspection::Candidate(_)
    ));
    assert!(discard_project_recovery(&path).unwrap());
    assert_eq!(load_project_file(&path).unwrap(), base);

    write_recovery_checkpoint(&path, &base, &recovery).unwrap();
    apply_project_recovery(&path).unwrap();
    assert_eq!(load_project_file(&path).unwrap(), recovery);
    assert!(!recovery_path(&path).exists());
}

#[test]
fn a_held_sequence_survives_a_recovery_snapshot_and_apply() {
    // Every recovery lane above exercises the ROOT timeline. A held sequence is the part of the
    // document whose inner timeline the root does not walk, so a snapshot that lost it would come
    // back as a project whose compound clip names nothing — and `validate_sequence_registry` would
    // refuse to write it rather than say so quietly.
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = recovery_project_with_timeline_media();
    save_project_file_atomic(&path, &base).unwrap();
    let mut session = ProjectFileSession::open(&path).unwrap();
    let root_track = TrackId::from_str("22222222-2222-4222-8222-222222222222").unwrap();
    let sequence_id =
        or_core::SequenceId::from_str("55555555-5555-4555-8555-555555555555").unwrap();
    let inner_track = TrackId::from_str("66666666-6666-4666-8666-666666666666").unwrap();
    let compound_clip = ClipId::from_str("77777777-7777-4777-8777-777777777777").unwrap();

    recovery_timeline_command(
        &mut session,
        "timeline.track.add",
        json!({"track_id": root_track, "kind": "video"}),
    );
    recovery_timeline_command(
        &mut session,
        "timeline.sequences.create",
        json!({
            "sequence_id": sequence_id,
            "name": "Inner",
            "frame_rate": {"numerator": 30, "denominator": 1},
            "canvas": {"width": 1920, "height": 1080},
        }),
    );
    // The inner timeline is edited through the scoped door, which is the only one that reaches a
    // held sequence. `timeline.track.add` inside it carries NO schema version of its own, because
    // the scoped handler dispatches from the same table the root does.
    let scoped = ApplicationRequest::Command(CommandEnvelope {
        command_id: "timeline.sequences.command".to_owned(),
        schema_version: 1,
        project_id: session.session().project_id(),
        project_instance_id: session.session().project_instance_id(),
        expected_project_revision: session.session().project_revision(),
        arguments: json!({
            "sequence_id": sequence_id,
            "command": {
                "command_id": "timeline.track.add",
                "schema_version": 2,
                "arguments": {"track_id": inner_track, "kind": "text"},
            },
        }),
    });
    match session.handle_application_request(scoped) {
        ApplicationResponse::Command(result) => assert!(result.changed),
        ApplicationResponse::Error(error) => panic!("the scoped track add failed: {error}"),
        other => panic!("a command must answer a command, not {other:?}"),
    }
    recovery_timeline_command(
        &mut session,
        "timeline.clip.insert_content",
        json!({
            "clip_id": compound_clip,
            "track_id": root_track,
            "timeline_start": {"numerator": 0, "denominator": 1},
            "timeline_duration": {"numerator": 4, "denominator": 1},
            "content": {"type": "compound", "sequence": sequence_id},
            "settings": {"kind": "visual", "value": serde_json::to_value(
                VisualSettings::default()
            ).unwrap()},
        }),
    );

    let recovery = session.session().project().clone();
    assert_eq!(recovery.sequences().len(), 1);
    assert_eq!(recovery.sequences()[0].timeline().tracks().len(), 1);
    write_recovery_checkpoint(&path, &base, &recovery).unwrap();

    assert!(matches!(
        apply_project_recovery(&path).unwrap(),
        RecoveryApplyOutcome::AppliedAndCleaned
    ));
    let applied = load_project_file(&path).unwrap();
    // The registry came back WHOLE: the sequence, its own canvas and rate, and the track inside it.
    assert_eq!(applied.sequences().len(), 1);
    let held = &applied.sequences()[0];
    assert_eq!(held.id(), sequence_id);
    assert_eq!(held.name(), "Inner");
    assert_eq!(held.timeline().tracks().len(), 1);
    assert_eq!(held.timeline().tracks()[0].id(), inner_track);
    assert_eq!(held.timeline().tracks()[0].kind(), TrackKind::Text);
    // And the root still draws it: a compound clip naming the sequence, not a copy of it.
    let root_clip = &applied.timeline().tracks()[0].clips()[0];
    assert_eq!(root_clip.id(), compound_clip);
    assert_eq!(root_clip.content().sequence_id(), Some(sequence_id));
    // The writer agrees: a project whose sequences a load lost would be refused here rather than
    // saved and discovered later.
    encode_project(&applied).unwrap();
}

#[test]
fn a_recovered_project_still_refuses_to_remove_a_sequence_a_clip_draws() {
    // The in-use rule reads the WHOLE registry, and an earlier defect in this area scanned only the
    // root. A recovery round trip is the cheapest way to get a registry that was never touched by
    // the live session, so it is worth proving the rule still sees it.
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = recovery_project_with_timeline_media();
    save_project_file_atomic(&path, &base).unwrap();
    let mut session = ProjectFileSession::open(&path).unwrap();
    let root_track = TrackId::from_str("22222222-2222-4222-8222-222222222222").unwrap();
    let sequence_id =
        or_core::SequenceId::from_str("88888888-8888-4888-8888-888888888888").unwrap();

    recovery_timeline_command(
        &mut session,
        "timeline.track.add",
        json!({"track_id": root_track, "kind": "video"}),
    );
    recovery_timeline_command(
        &mut session,
        "timeline.sequences.create",
        json!({
            "sequence_id": sequence_id,
            "name": "Shot",
            "frame_rate": {"numerator": 30, "denominator": 1},
            "canvas": {"width": 1920, "height": 1080},
        }),
    );
    recovery_timeline_command(
        &mut session,
        "timeline.clip.insert_content",
        json!({
            "clip_id": "99999999-9999-4999-8999-999999999999",
            "track_id": root_track,
            "timeline_start": {"numerator": 0, "denominator": 1},
            "timeline_duration": {"numerator": 4, "denominator": 1},
            "content": {"type": "compound", "sequence": sequence_id},
            "settings": {"kind": "visual", "value": serde_json::to_value(
                VisualSettings::default()
            ).unwrap()},
        }),
    );

    let recovery = session.session().project().clone();
    write_recovery_checkpoint(&path, &base, &recovery).unwrap();
    apply_project_recovery(&path).unwrap();

    // A fresh session over the recovered file, asked the question a person asks by pressing remove.
    let mut recovered = ProjectSession::open(load_project_file(&path).unwrap());
    let envelope = CommandEnvelope {
        command_id: "timeline.sequences.remove".to_owned(),
        schema_version: 1,
        project_id: recovered.project_id(),
        project_instance_id: recovered.project_instance_id(),
        expected_project_revision: recovered.project_revision(),
        arguments: json!({"sequence_id": sequence_id}),
    };
    let error = recovered.execute_command(envelope).unwrap_err();
    assert_eq!(error.code, OperationErrorCode::TimelineSequenceInUse);
}

/// The writer emits schema 2, whose base is an identity + user-content digest
/// instead of a second copy of the project document. A project whose only size
/// is its embedded authoring bundle used to make the sidecar twice the project
/// (26.5 MB for 13.3 MB); schema 2 writes one copy of the recovery document.
/// A project whose `.orproj` is mostly its embedded authoring bundle (a
/// project-owned media file beside it, bundled by `sync_portable_data`), the
/// shape that made the schema 1 sidecar twice the project size.
fn bundled_project(path: &Path, name: &str) -> ProjectDocument {
    let directory = path.parent().unwrap();
    fs::create_dir_all(directory.join("media")).unwrap();
    let payload = vec![0x5a_u8; 512 * 1024];
    fs::write(directory.join("media/payload.bin"), &payload).unwrap();
    let mut wire: Value =
        serde_json::from_str(&encode_project(&ProjectDocument::new(name)).unwrap()).unwrap();
    wire["project"]["media"] = json!([{
        "id": "44444444-4444-4444-8444-444444444444",
        "source": {"kind": "project_file", "uri": "media/payload.bin"},
        "metadata": {
            "format_names": ["matroska"],
            "duration": null,
            "file_size_bytes": 42,
            "streams": []
        }
    }]);
    let mut document = decode_project(&wire.to_string()).unwrap();
    or_core::sync_portable_data(&mut document, path).unwrap();
    assert!(
        document
            .authoring_bundle()
            .is_some_and(|bundle| !bundle.blobs.is_empty()),
        "the fixture must carry a bundle blob"
    );
    document
}

#[test]
fn schema_v2_checkpoint_stores_one_document_and_reads_back_as_a_candidate() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = bundled_project(&path, "A");
    save_project_file_atomic(&path, &base).unwrap();
    // The saved file resolves project-owned media to absolute paths on read;
    // the base a session holds is that resolved document.
    let base = load_project_file(&path).unwrap();
    let (recovery, _) = rename(&base, &["B"]);
    assert_eq!(base.authoring_bundle(), recovery.authoring_bundle());

    let base_size = fs::metadata(&path).unwrap().len();
    write_recovery_checkpoint(&path, &base, &recovery).unwrap();
    let sidecar_size = fs::metadata(recovery_path(&path)).unwrap().len();

    // Schema 2: one recovery document, compact JSON, digest base.
    let sidecar = fs::read(recovery_path(&path)).unwrap();
    let wire: Value = serde_json::from_slice(&sidecar).unwrap();
    assert_eq!(wire["schema_version"], 2);
    assert!(
        wire.get("base_project").is_none(),
        "schema 2 does not store the base document"
    );
    assert_eq!(wire["base"]["project_id"], base.id().to_string());
    assert_eq!(wire["base"]["revision"], base.revision().value());
    assert_eq!(
        wire["base"]["user_content_digest"],
        base.user_content_digest().unwrap()
    );
    // One copy of the recovery document plus the small identity envelope.
    // The sidecar keeps the recovery document as inline JSON (base64 blobs),
    // while the `.orproj` (schema 22) stores its blobs in a binary store, so
    // the sidecar can be somewhat larger than the project file; what matters
    // is that it holds ONE copy of the document, not the base document too
    // (`base_project` is absent, asserted above), and no indentation bloat.
    assert!(
        sidecar_size < base_size * 3,
        "the schema 2 sidecar ({sidecar_size} B) must hold one copy of the project ({base_size} B), not two"
    );
    let sidecar_text = String::from_utf8_lossy(&sidecar);
    assert!(
        !sidecar_text.contains("\n  "),
        "the schema 2 sidecar is written as compact JSON (no pretty indentation)"
    );

    let RecoveryInspection::Candidate(candidate) = inspect_project_recovery(&path).unwrap() else {
        panic!("expected a candidate from the schema 2 sidecar");
    };
    assert_eq!(candidate.metadata().base_revision, base.revision());
    assert_eq!(candidate.metadata().recovery_revision, recovery.revision());
    assert_eq!(candidate.recovery_project(), &recovery);
    apply_project_recovery(&path).unwrap();
    assert_eq!(load_project_file(&path).unwrap().name(), "B");
}

/// A schema 2 sidecar whose base digest is not the canonical's user content is
/// a lineage conflict, the same answer the schema 1 full-base comparison gives.
#[test]
fn schema_v2_checkpoint_with_a_different_base_digest_is_a_changed_lineage_conflict() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    let (recovery, _) = rename(&base, &["B"]);
    save_project_file_atomic(&path, &base).unwrap();
    let wrong = ProjectDocument::new("Another base");
    let wire = json!({
        "format": "opencut-reinforced-recovery",
        "schema_version": 2,
        "base": {
            "project_id": base.id(),
            "revision": base.revision().value(),
            "user_content_digest": wrong.user_content_digest().unwrap(),
        },
        "recovery_project": serde_json::from_str::<Value>(&encode_project(&recovery).unwrap()).unwrap(),
    });
    write_raw_recovery(&path, &wire);

    assert!(matches!(
        inspect_project_recovery(&path).unwrap(),
        RecoveryInspection::Conflict {
            reason: RecoveryConflictReason::ChangedLineage,
            ..
        }
    ));
}

/// A schema 2 sidecar with malformed base identity is refused as an envelope
/// error, before any project decode.
#[test]
fn schema_v2_checkpoint_rejects_a_malformed_base_identity() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    let (recovery, _) = rename(&base, &["B"]);
    save_project_file_atomic(&path, &base).unwrap();
    let recovery_value =
        serde_json::from_str::<Value>(&encode_project(&recovery).unwrap()).unwrap();

    for base in [
        json!({"project_id": base.id(), "revision": 0, "user_content_digest": "not-a-digest"}),
        json!({"project_id": base.id(), "revision": 0}),
        json!({"project_id": base.id(), "revision": 0, "user_content_digest": base.user_content_digest().unwrap(), "extra": true}),
    ] {
        write_raw_recovery(
            &path,
            &json!({
                "format": "opencut-reinforced-recovery",
                "schema_version": 2,
                "base": base,
                "recovery_project": recovery_value,
            }),
        );
        assert!(matches!(
            inspect_project_recovery(&path),
            Err(ProjectRecoveryError::InvalidEnvelope)
        ));
    }
}

/// A schema 1 sidecar — the full base document plus the recovery document —
/// still inspects as a candidate and applies, so sidecars written before the
/// schema 2 writer keep working.
#[test]
fn schema_v1_sidecar_with_both_documents_still_reads_and_applies() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let base = ProjectDocument::new("A");
    let (recovery, _) = rename(&base, &["B"]);
    save_project_file_atomic(&path, &base).unwrap();
    let wire = json!({
        "format": "opencut-reinforced-recovery",
        "schema_version": 1,
        "base_project": serde_json::from_str::<Value>(&encode_project(&base).unwrap()).unwrap(),
        "recovery_project": serde_json::from_str::<Value>(&encode_project(&recovery).unwrap()).unwrap(),
    });
    write_raw_recovery(&path, &wire);

    let RecoveryInspection::Candidate(candidate) = inspect_project_recovery(&path).unwrap() else {
        panic!("expected the schema 1 sidecar to read as a candidate");
    };
    assert_eq!(candidate.recovery_project(), &recovery);
    assert!(matches!(
        apply_project_recovery(&path).unwrap(),
        RecoveryApplyOutcome::AppliedAndCleaned
    ));
    assert_eq!(load_project_file(&path).unwrap().name(), "B");
}
