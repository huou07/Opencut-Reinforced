use or_core::{
    ApplicationRequest, ApplicationResponse, ClipContent, ClipId, ClipSettings, CommandEnvelope,
    ExportRequest, ExportResponse, JobId, JobKind, JobProgress, JobSnapshot, JobState,
    MotionMaterializeRequest, MotionMaterializeResponse, OperationErrorCode, ProjectFileSession,
    ProjectRevision, QueryEnvelope, QueryResult, RationalRate, RecoveryInspection, TextFormatting,
    TrackId, TrackKind, VisualSettings, inspect_project_recovery,
};
use or_ipc::{
    ApplicationSuccess, ExportRequestHandler, IpcProtocolError, LiveProjectHost, LocalIpcClient,
    MotionMaterializeHandler, OR_LOCAL_IPC_PROTOCOL_VERSION, ProjectHostEventKind,
};
use serde_json::json;
use std::{
    fs,
    path::PathBuf,
    str::FromStr,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("or-live-host-{}", Uuid::new_v4()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn project_path(&self) -> PathBuf {
        self.0.join("sample.orproj")
    }

    fn descriptor_path(&self) -> PathBuf {
        self.0.join("session.json")
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn command(summary: &QueryResult, id: &str, name: Option<&str>) -> ApplicationRequest {
    ApplicationRequest::Command(CommandEnvelope {
        command_id: id.to_owned(),
        schema_version: 1,
        project_id: summary.summary.project_id,
        project_instance_id: summary.summary.project_instance_id,
        expected_project_revision: summary.summary.project_revision,
        arguments: match name {
            Some(name) => json!({ "name": name }),
            None => json!({}),
        },
    })
}

fn summary(client: &LocalIpcClient) -> QueryResult {
    let descriptor = client.describe().unwrap();
    match client
        .application(ApplicationRequest::Query(QueryEnvelope {
            query_id: "project.summary".to_owned(),
            schema_version: 1,
            project_id: descriptor.project_id,
            project_instance_id: descriptor.project_instance_id,
            arguments: json!({}),
        }))
        .unwrap()
    {
        ApplicationSuccess::Query(summary) => summary,
        _ => panic!("expected project.summary query"),
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
#[test]
fn export_job_requests_share_the_live_application_and_ipc_route_without_mutation() {
    #[derive(Default)]
    struct RecordingExportHandler(Mutex<Vec<ExportRequest>>);

    impl ExportRequestHandler for RecordingExportHandler {
        fn handle_export_request(
            &self,
            _session: &or_core::ProjectSession,
            _project_path: Option<&std::path::Path>,
            request: ExportRequest,
        ) -> ExportResponse {
            self.0.lock().unwrap().push(request);
            ExportResponse::success(
                "Export status.",
                JobSnapshot {
                    id: JobId::generate(),
                    kind: JobKind::Export,
                    state: JobState::Running,
                    owner: or_core::JobOwnerId::shared(),
                    priority: or_core::JobPriority::Normal,
                    sequence: 0,
                    progress: Some(JobProgress {
                        completed: 3,
                        total: 9,
                    }),
                    detail: None,
                    failure_code: None,
                    failure_message: None,
                },
            )
        }
    }

    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    let descriptor_path = directory.descriptor_path();
    let session = ProjectFileSession::create_new(&project_path, "Export").unwrap();
    let handler = Arc::new(RecordingExportHandler::default());
    let host = LiveProjectHost::start_with_export_handler(
        session,
        Some(&descriptor_path),
        handler.clone(),
    )
    .unwrap();
    let client = LocalIpcClient::open(&descriptor_path).unwrap();
    let initial = host.describe().unwrap();
    let job_id = JobId::generate();
    let start = ExportRequest::Start {
        project_id: initial.summary.project_id,
        project_instance_id: initial.summary.project_instance_id,
        expected_project_revision: initial.summary.project_revision,
        destination: directory
            .0
            .join("output.mkv")
            .to_string_lossy()
            .into_owned(),
        profile: or_core::ExportProfile::MatroskaFfv1PcmS16le,
        quality: or_core::ExportQuality::Quality,
        short_side: None,
        performance: or_core::ExportPerformance::default(),
        transparent_background: None,
        // A first export renders every frame; a re-render may name a
        // previous delivery here and copy what the project has not changed.
        reuse_from: None,
        settings: or_core::ExportSettings::default(),
    };

    let ApplicationResponse::Export(started) = host
        .handle_application_request(ApplicationRequest::Export(start.clone()))
        .unwrap()
    else {
        panic!("expected the direct export response");
    };
    assert!(started.succeeded);
    assert_eq!(started.job.unwrap().progress.unwrap().completed, 3);

    let status = ExportRequest::Status {
        project_id: initial.summary.project_id,
        project_instance_id: initial.summary.project_instance_id,
        job_id,
    };
    let cancel = ExportRequest::Cancel {
        project_id: initial.summary.project_id,
        project_instance_id: initial.summary.project_instance_id,
        job_id,
    };
    for request in [status.clone(), cancel.clone()] {
        assert!(matches!(
            client
                .application(ApplicationRequest::Export(request))
                .unwrap(),
            ApplicationSuccess::Export(response) if response.succeeded
        ));
    }

    assert_eq!(
        handler.0.lock().unwrap().as_slice(),
        &[start, status, cancel]
    );
    assert_eq!(
        host.describe().unwrap().summary.project_revision,
        ProjectRevision::new(0)
    );
    assert!(!host.is_dirty().unwrap());
    host.shutdown(false).unwrap();
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
#[test]
fn sequence_settings_use_generic_application_requests_over_ipc_v1() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    let descriptor_path = directory.descriptor_path();
    let session = ProjectFileSession::create_new(&project_path, "Sequence").unwrap();
    let host = LiveProjectHost::start(session, Some(&descriptor_path)).unwrap();
    let events = host.subscribe_events().unwrap();
    let client = LocalIpcClient::open(&descriptor_path).unwrap();
    let initial = summary(&client);

    assert_eq!(
        client.describe().unwrap().protocol_version,
        OR_LOCAL_IPC_PROTOCOL_VERSION
    );
    let settings_query = QueryEnvelope::timeline_sequence_settings(
        initial.summary.project_id,
        initial.summary.project_instance_id,
    );
    assert!(matches!(
        client
            .application(ApplicationRequest::Query(settings_query))
            .unwrap(),
        ApplicationSuccess::Query(result)
            if result.timeline_sequence_settings.as_ref().is_some_and(|settings| settings.sequence_frame_rate.is_none())
    ));

    let rate = RationalRate::new(30_000, 1_001).unwrap();
    let set_rate = CommandEnvelope::set_timeline_sequence_frame_rate(
        initial.summary.project_id,
        initial.summary.project_instance_id,
        initial.summary.project_revision,
        Some(rate),
    );
    assert!(matches!(
        client
            .application(ApplicationRequest::Command(set_rate))
            .unwrap(),
        ApplicationSuccess::Command(result)
            if result.changed && result.after_revision == ProjectRevision::new(1)
    ));
    let event = events.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(event.kind, ProjectHostEventKind::ProjectChanged);
    assert_eq!(event.project_revision, 1);
    assert!(event.dirty);

    let updated = summary(&client);
    assert!(matches!(
        client
            .application(ApplicationRequest::Query(QueryEnvelope::timeline_sequence_settings(
                updated.summary.project_id,
                updated.summary.project_instance_id,
            )))
            .unwrap(),
        ApplicationSuccess::Query(result)
            if result.timeline_sequence_settings.as_ref().is_some_and(|settings| settings.sequence_frame_rate == Some(rate))
    ));
    client.save().unwrap();
    host.shutdown(false).unwrap();
    let reloaded = ProjectFileSession::open(&project_path).unwrap();
    assert_eq!(
        reloaded
            .session()
            .project()
            .timeline()
            .sequence_frame_rate(),
        Some(rate)
    );
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
#[test]
fn typed_timeline_requests_use_generic_application_route_over_ipc_v1() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    let descriptor_path = directory.descriptor_path();
    let session = ProjectFileSession::create_new(&project_path, "Typed IPC").unwrap();
    let host = LiveProjectHost::start(session, Some(&descriptor_path)).unwrap();
    let events = host.subscribe_events().unwrap();
    let client = LocalIpcClient::open(&descriptor_path).unwrap();
    let initial = summary(&client);
    assert_eq!(
        client.describe().unwrap().protocol_version,
        OR_LOCAL_IPC_PROTOCOL_VERSION
    );

    let track_id = TrackId::from_str("22222222-2222-4222-8222-222222222222").unwrap();
    let add_track = CommandEnvelope::add_timeline_track(
        initial.summary.project_id,
        initial.summary.project_instance_id,
        initial.summary.project_revision,
        track_id,
        TrackKind::Text,
    );
    assert!(matches!(
        client
            .application(ApplicationRequest::Command(add_track))
            .unwrap(),
        ApplicationSuccess::Command(result)
            if result.changed && result.after_revision == ProjectRevision::new(1)
    ));
    assert_eq!(
        events.recv_timeout(Duration::from_secs(2)).unwrap().kind,
        ProjectHostEventKind::ProjectChanged
    );

    let clip_id = ClipId::from_str("33333333-3333-4333-8333-333333333333").unwrap();
    let insert = CommandEnvelope::insert_timeline_clip_content(
        initial.summary.project_id,
        initial.summary.project_instance_id,
        ProjectRevision::new(1),
        clip_id,
        track_id,
        or_core::RationalTime::new(3003, 1001).unwrap(),
        or_core::RationalTime::new(250, 1001).unwrap(),
        ClipContent::Text {
            text: "IPC title".to_owned(),
            formatting: TextFormatting::default(),
        },
        ClipSettings::Visual(VisualSettings::default()),
    );
    assert!(matches!(
        client
            .application(ApplicationRequest::Command(insert))
            .unwrap(),
        ApplicationSuccess::Command(result)
            if result.changed && result.after_revision == ProjectRevision::new(2)
    ));
    assert_eq!(
        events.recv_timeout(Duration::from_secs(2)).unwrap().kind,
        ProjectHostEventKind::ProjectChanged
    );

    let tracks_query = QueryEnvelope::timeline_tracks_v2(
        initial.summary.project_id,
        initial.summary.project_instance_id,
    );
    let ApplicationSuccess::Query(tracks) = client
        .application(ApplicationRequest::Query(tracks_query))
        .unwrap()
    else {
        panic!("expected the typed track query");
    };
    assert_eq!(tracks.schema_version, 2);
    assert_eq!(tracks.timeline_tracks_v2.unwrap()[0].kind, TrackKind::Text);
    let clips_query = QueryEnvelope::timeline_clips_v2(
        initial.summary.project_id,
        initial.summary.project_instance_id,
        track_id,
        0,
        10,
    );
    let ApplicationSuccess::Query(clips) = client
        .application(ApplicationRequest::Query(clips_query))
        .unwrap()
    else {
        panic!("expected the typed clip query");
    };
    let clip = &clips.timeline_clip_page_v2.unwrap().items[0];
    assert_eq!(clip.clip_id, clip_id);
    assert_eq!(
        clip.timeline_start,
        or_core::RationalTime::new(3003, 1001).unwrap()
    );
    assert_eq!(clip.content.text(), Some("IPC title"));
    assert_eq!(clip.media_id(), None);
    assert_eq!(clip.source_range(), None);

    client.save().unwrap();
    host.shutdown(false).unwrap();
    let reloaded = ProjectFileSession::open(&project_path).unwrap();
    assert_eq!(
        reloaded.session().project_revision(),
        ProjectRevision::new(2)
    );
    assert_eq!(
        reloaded.session().project().timeline().tracks()[0].clips()[0].id(),
        clip_id
    );
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
#[test]
fn direct_access_and_attached_ipc_share_one_session_history_save_and_events() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    let descriptor_path = directory.descriptor_path();
    let session = ProjectFileSession::create_new(&project_path, "A").unwrap();
    let host = LiveProjectHost::start(session, Some(&descriptor_path)).unwrap();
    let events = host.subscribe_events().unwrap();
    let client = LocalIpcClient::open(&descriptor_path).unwrap();

    let initial = host.describe().unwrap();
    let attached = client.describe().unwrap();
    assert_eq!(attached.project_id, initial.summary.project_id);
    assert_eq!(
        attached.project_instance_id,
        initial.summary.project_instance_id
    );
    assert_eq!(attached.project_revision, initial.summary.project_revision);

    assert!(matches!(
        host.handle_application_request(command(&initial, "project.rename", Some("B")))
            .unwrap(),
        ApplicationResponse::Command(_)
    ));
    let direct_change = events.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(direct_change.sequence, 1);
    assert_eq!(direct_change.kind, ProjectHostEventKind::ProjectChanged);
    assert_eq!(direct_change.project_id, attached.project_id.to_string());
    assert_eq!(
        direct_change.project_instance_id,
        attached.project_instance_id.to_string()
    );
    assert_eq!(direct_change.project_revision, 1);
    assert!(direct_change.dirty);
    assert_eq!(summary(&client).summary.name, "B");

    let direct = host.describe().unwrap();
    client
        .application(command(&direct, "project.rename", Some("C")))
        .unwrap();
    let ipc_change = events.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(ipc_change.sequence, 2);
    assert_eq!(ipc_change.kind, ProjectHostEventKind::ProjectChanged);
    assert_eq!(ipc_change.project_revision, 2);
    assert_eq!(host.describe().unwrap().summary.name, "C");

    let ipc_state = host.describe().unwrap();
    client
        .application(command(&ipc_state, "history.undo", None))
        .unwrap();
    let undo_event = events.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(undo_event.sequence, 3);
    assert_eq!(host.describe().unwrap().summary.name, "B");
    assert_eq!(
        host.describe().unwrap().summary.project_revision,
        ProjectRevision::new(3)
    );

    let direct_state = host.describe().unwrap();
    host.handle_application_request(command(&direct_state, "history.redo", None))
        .unwrap();
    let redo_event = events.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(redo_event.sequence, 4);
    assert_eq!(summary(&client).summary.name, "C");
    assert_eq!(
        summary(&client).summary.project_revision,
        ProjectRevision::new(4)
    );

    client.save().unwrap();
    let cli_save = events.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(cli_save.sequence, 5);
    assert_eq!(cli_save.kind, ProjectHostEventKind::ProjectSaved);
    assert!(!cli_save.dirty);
    assert!(!host.is_dirty().unwrap());

    let clean = host.describe().unwrap();
    host.handle_application_request(command(&clean, "project.rename", Some("D")))
        .unwrap();
    let direct_dirty = events.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(direct_dirty.sequence, 6);
    assert!(direct_dirty.dirty);
    assert_eq!(host.save().unwrap(), ProjectRevision::new(5));
    let direct_save = events.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(direct_save.sequence, 7);
    assert_eq!(direct_save.kind, ProjectHostEventKind::ProjectSaved);
    assert!(!client.describe().unwrap().dirty);
    assert_eq!(
        summary(&client).summary.project_revision,
        ProjectRevision::new(5)
    );
    assert!(
        fs::read_to_string(&project_path)
            .unwrap()
            .contains("\"name\": \"D\"")
    );

    host.shutdown(false).unwrap();
    let closing = events.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(closing.sequence, 8);
    assert_eq!(closing.kind, ProjectHostEventKind::SessionClosing);
    assert!(!descriptor_path.exists());
    assert!(matches!(
        client.describe(),
        Err(IpcProtocolError::EndpointUnavailable)
    ));
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
#[test]
fn in_process_host_keeps_the_shared_command_path_without_an_ipc_descriptor() {
    struct UnusedExportHandler;

    impl ExportRequestHandler for UnusedExportHandler {
        fn handle_export_request(
            &self,
            _session: &or_core::ProjectSession,
            _project_path: Option<&std::path::Path>,
            _request: ExportRequest,
        ) -> ExportResponse {
            ExportResponse::failure("UNUSED_TEST_HANDLER", "export is unused in this test")
        }
    }

    let directory = TestDirectory::new();
    let session = ProjectFileSession::create_new(directory.project_path(), "A").unwrap();
    let host =
        LiveProjectHost::in_process_with_export_handler(session, Arc::new(UnusedExportHandler));

    assert_eq!(host.descriptor_path(), None);
    let initial = host.describe().unwrap();
    assert!(matches!(
        host.handle_application_request(command(&initial, "project.rename", Some("B")))
            .unwrap(),
        ApplicationResponse::Command(_)
    ));
    let changed = host.describe().unwrap();
    assert_eq!(changed.summary.name, "B");
    assert_eq!(changed.summary.project_revision, ProjectRevision::new(1));
    assert!(host.is_dirty().unwrap());

    host.save().unwrap();
    host.shutdown(false).unwrap();
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
#[test]
fn dirty_host_refuses_implicit_shutdown_and_teardown_preserves_recovery_checkpoint() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    let descriptor_path = directory.descriptor_path();
    let session = ProjectFileSession::create_new(&project_path, "Saved").unwrap();
    let original = fs::read(&project_path).unwrap();
    let host = LiveProjectHost::start(session, Some(&descriptor_path)).unwrap();
    let client = LocalIpcClient::open(&descriptor_path).unwrap();
    let summary = host.describe().unwrap();
    host.handle_application_request(command(&summary, "project.rename", Some("Unsaved")))
        .unwrap();
    host.autosave_checkpoint().unwrap();
    assert!(matches!(
        inspect_project_recovery(&project_path).unwrap(),
        RecoveryInspection::Candidate(_)
    ));

    assert!(host.shutdown(false).is_err());
    assert!(client.describe().is_ok());
    assert_eq!(fs::read(&project_path).unwrap(), original);

    host.shutdown(true).unwrap();
    assert!(!descriptor_path.exists());
    assert_eq!(fs::read(&project_path).unwrap(), original);
    assert!(matches!(
        inspect_project_recovery(&project_path).unwrap(),
        RecoveryInspection::Candidate(_)
    ));
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
#[test]
fn explicit_session_discard_removes_its_checkpoint_before_shutdown() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    let descriptor_path = directory.descriptor_path();
    let session = ProjectFileSession::create_new(&project_path, "Saved").unwrap();
    let original = fs::read(&project_path).unwrap();
    let host = LiveProjectHost::start(session, Some(&descriptor_path)).unwrap();
    let summary = host.describe().unwrap();
    host.handle_application_request(command(&summary, "project.rename", Some("Unsaved")))
        .unwrap();
    host.autosave_checkpoint().unwrap();
    assert!(matches!(
        inspect_project_recovery(&project_path).unwrap(),
        RecoveryInspection::Candidate(_)
    ));

    host.shutdown_with_recovery_policy(true, true).unwrap();
    assert!(matches!(
        inspect_project_recovery(&project_path).unwrap(),
        RecoveryInspection::None
    ));
    assert_eq!(fs::read(&project_path).unwrap(), original);
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
#[test]
fn revision_conflicts_reach_the_direct_host_without_automatic_retry() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    let descriptor_path = directory.descriptor_path();
    let session = ProjectFileSession::create_new(&project_path, "A").unwrap();
    let host = LiveProjectHost::start(session, Some(&descriptor_path)).unwrap();
    let client = LocalIpcClient::open(&descriptor_path).unwrap();
    let stale = host.describe().unwrap();
    client
        .application(command(&stale, "project.rename", Some("CLI")))
        .unwrap();

    let response = host
        .handle_application_request(command(&stale, "project.rename", Some("Flutter")))
        .unwrap();
    assert!(matches!(
        response,
        ApplicationResponse::Error(error) if error.code == OperationErrorCode::RevisionConflict
    ));
    assert_eq!(host.describe().unwrap().summary.name, "CLI");
    host.shutdown(true).unwrap();
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
#[test]
fn motion_materialisation_is_a_runtime_request_that_never_moves_the_revision() {
    struct FixedMotionHandler(Mutex<Vec<MotionMaterializeRequest>>);

    impl MotionMaterializeHandler for FixedMotionHandler {
        fn handle_motion_materialize_request(
            &self,
            _identity: or_ipc::ProjectSessionIdentity,
            request: MotionMaterializeRequest,
        ) -> MotionMaterializeResponse {
            self.0.lock().unwrap().push(request.clone());
            MotionMaterializeResponse {
                succeeded: true,
                error_code: String::new(),
                message: "Rendered the fixture.".to_owned(),
                output_path: "/tmp/fixture.mkv".to_owned(),
                scene_id: "scene".to_owned(),
                scene_name: "Fixture".to_owned(),
                width: 640,
                height: 360,
                frame_rate_numerator: 12,
                frame_rate_denominator: 1,
                frame_count: 24,
                duration: or_core::RationalTime::new(2, 1).unwrap(),
                bytes_written: 1024,
            }
        }
    }

    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    let descriptor_path = directory.descriptor_path();
    let session = ProjectFileSession::create_new(&project_path, "Motion").unwrap();
    let handler = Arc::new(FixedMotionHandler(Mutex::new(Vec::new())));
    let host = LiveProjectHost::start_with_handlers(
        session,
        Some(&descriptor_path),
        None,
        Some(handler.clone()),
    )
    .unwrap();
    let client = LocalIpcClient::open(&descriptor_path).unwrap();
    let initial = host.describe().unwrap();
    let request = MotionMaterializeRequest::FromCode {
        project_id: initial.summary.project_id,
        project_instance_id: initial.summary.project_instance_id,
        source_path: "/tmp/sample.rs".to_owned(),
        destination: "/tmp/fixture.mkv".to_owned(),
        frame_rate_numerator: 12,
        frame_rate_denominator: 1,
        width: 640,
        height: 360,
        title: "Fixture".to_owned(),
    };

    let ApplicationSuccess::MotionMaterialize(response) = client
        .application(ApplicationRequest::MotionMaterialize(request.clone()))
        .unwrap()
    else {
        panic!("expected the motion materialisation response");
    };
    assert!(response.succeeded);
    assert_eq!(response.output_path, "/tmp/fixture.mkv");
    assert_eq!(response.frame_count, 24);
    assert_eq!(handler.0.lock().unwrap().as_slice(), &[request]);
    assert_eq!(
        host.describe().unwrap().summary.project_revision,
        ProjectRevision::new(0)
    );
    assert!(!host.is_dirty().unwrap());
    host.shutdown(false).unwrap();
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
#[test]
fn a_motion_render_does_not_block_queries() {
    struct BlockingMotionHandler {
        entered: mpsc::Sender<()>,
        release: Mutex<mpsc::Receiver<()>>,
    }

    impl MotionMaterializeHandler for BlockingMotionHandler {
        fn handle_motion_materialize_request(
            &self,
            _identity: or_ipc::ProjectSessionIdentity,
            _request: MotionMaterializeRequest,
        ) -> MotionMaterializeResponse {
            self.entered.send(()).unwrap();
            self.release.lock().unwrap().recv().unwrap();
            MotionMaterializeResponse {
                succeeded: true,
                error_code: String::new(),
                message: "ok".to_owned(),
                output_path: "/tmp/fixture.mkv".to_owned(),
                scene_id: "scene".to_owned(),
                scene_name: "Fixture".to_owned(),
                width: 640,
                height: 360,
                frame_rate_numerator: 30,
                frame_rate_denominator: 1,
                frame_count: 1,
                duration: or_core::RationalTime::new(1, 30).unwrap(),
                bytes_written: 1,
            }
        }
    }

    let directory = TestDirectory::new();
    let session = ProjectFileSession::create_new(directory.project_path(), "Motion").unwrap();
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let handler = Arc::new(BlockingMotionHandler {
        entered: entered_tx,
        release: Mutex::new(release_rx),
    });
    let host = Arc::new(
        LiveProjectHost::start_with_handlers(
            session,
            Some(&directory.descriptor_path()),
            None,
            Some(handler),
        )
        .unwrap(),
    );
    let client = LocalIpcClient::open(directory.descriptor_path()).unwrap();
    let summary = host.describe().unwrap().summary;
    let request = MotionMaterializeRequest::FromCode {
        project_id: summary.project_id,
        project_instance_id: summary.project_instance_id,
        source_path: "/tmp/sample.rs".to_owned(),
        destination: "/tmp/fixture.mkv".to_owned(),
        frame_rate_numerator: 30,
        frame_rate_denominator: 1,
        width: 640,
        height: 360,
        title: "Fixture".to_owned(),
    };
    let worker =
        thread::spawn(move || client.application(ApplicationRequest::MotionMaterialize(request)));
    entered_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the motion handler should start");
    let second_client = LocalIpcClient::open(directory.descriptor_path()).unwrap();
    let (query_tx, query_rx) = mpsc::channel();
    let query = thread::spawn(move || {
        let result = second_client.describe();
        let _ = query_tx.send(result);
    });
    let started = Instant::now();
    let queried = query_rx.recv_timeout(Duration::from_secs(2));
    let elapsed = started.elapsed();
    if !matches!(&queried, Ok(Ok(_))) {
        let _ = release_tx.send(());
        let _ = worker.join();
        let _ = query.join();
        panic!("an IPC query was blocked for {elapsed:?} while a motion scene rendered");
    }
    assert!(elapsed < Duration::from_secs(2));
    let _ = release_tx.send(());
    let response = worker.join().unwrap().unwrap();
    assert!(matches!(response, ApplicationSuccess::MotionMaterialize(_)));
    query.join().unwrap();
}

/// A host that was given no export handler SAYS SO, with a stable code.
///
/// This is the answer a headless `or session serve` used to give every agent: it
/// could edit a project and could not deliver it, because the server constructor
/// attached no handlers at all. The code is the contract — a caller has to be able
/// to tell "this host cannot export" from "this export failed".
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
#[test]
fn a_host_without_handlers_names_the_missing_runtime_instead_of_failing_silently() {
    let directory = TestDirectory::new();
    let session = ProjectFileSession::create_new(directory.project_path(), "A").unwrap();
    let host = LiveProjectHost::in_process_with_runtimes(session, None, None, None);
    let described = host.describe().unwrap();
    let request = ExportRequest::Start {
        project_id: described.summary.project_id,
        project_instance_id: described.summary.project_instance_id,
        expected_project_revision: described.summary.project_revision,
        destination: directory
            .0
            .join("output.mkv")
            .to_string_lossy()
            .into_owned(),
        profile: or_core::ExportProfile::MatroskaFfv1PcmS16le,
        quality: or_core::ExportQuality::Quality,
        short_side: None,
        performance: or_core::ExportPerformance::default(),
        transparent_background: None,
        reuse_from: None,
        settings: or_core::ExportSettings::default(),
    };
    let ApplicationResponse::Export(answer) = host
        .handle_application_request(ApplicationRequest::Export(request))
        .unwrap()
    else {
        panic!("expected an export response");
    };
    assert!(!answer.succeeded);
    assert_eq!(answer.error_code, "EXPORT_RUNTIME_UNAVAILABLE");
}
