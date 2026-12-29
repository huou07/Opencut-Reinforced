use or_core::{
    ApplicationRequest, ApplicationResponse, CURRENT_PROJECT_SCHEMA_VERSION, ClipId, ClipSettings,
    CommandEnvelope, EffectReference, JobId, JobState, KeyframeEasing, MarkerId, MediaId,
    MotionMaterializeRequest, MotionMaterializeResponse, ProjectDocument, ProjectFileSession,
    ProjectRevision, ProjectSession, QueryResult, RationalTime, SequenceCanvas, TrackId, TrackKind,
    TrackState, TranscriptionJobView, TranscriptionProposalView, TranscriptionRequest,
    TranscriptionResponse, TranscriptionSegmentView, TransitionKind, load_project_file,
    save_project_file_atomic, write_recovery_checkpoint,
};
use or_ipc::{
    LiveProjectHost, MotionMaterializeHandler, ProjectHostEventKind, ProjectSessionIdentity,
    TranscriptionRequestHandler,
};
use serde_json::Value;
use std::{
    ffi::OsString,
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "or-cli-test-{}-{}",
            std::process::id(),
            NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn project_path(&self) -> PathBuf {
        self.0.join("project with spaces.orproj")
    }

    fn media_path(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        // Probe-stub fixtures carry the EBML header so they reach the stub
        // instead of the container-matrix rejection.
        let mut contents = b"\x1a\x45\xdf\xa3".to_vec();
        contents.extend_from_slice(b"small generated CLI test input");
        fs::write(&path, contents).unwrap();
        path
    }

    /// A MotionScene file, with `extra` merged into its first node so a test can
    /// introduce exactly one defect.
    fn motion_scene_path(&self, name: &str, extra: Option<(&str, Value)>) -> PathBuf {
        let mut scene = serde_json::json!({
            "format": "opencut-reinforced-motion-scene",
            "schema_version": 1,
            "scene_id": "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f",
            "name": "Explain the parser",
            "duration": {"numerator": 6, "denominator": 1},
            "canvas": {"width": 1920, "height": 1080},
            "assets": [],
            "nodes": [
                {
                    "node_id": "code",
                    "kind": "text",
                    "text": "fn main() {}",
                    "position": {"x": 60, "y": 80},
                    "font_size": 30,
                },
            ],
            "animations": [],
        });
        if let Some((key, value)) = extra {
            scene["nodes"][0][key] = value;
        }
        let path = self.0.join(name);
        fs::write(&path, serde_json::to_vec_pretty(&scene).unwrap()).unwrap();
        path
    }

    fn probe_stub(&self) -> PathBuf {
        let executable = self.0.join(if cfg!(windows) {
            "probe-stub.exe"
        } else {
            "probe-stub"
        });
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../or_core/tests/support/media_probe_stub.rs");
        let output = Command::new("rustc")
            .arg("--edition=2024")
            .arg(source)
            .arg("-o")
            .arg(&executable)
            .output()
            .expect("run rustc to build a test-only probe helper");
        assert!(
            output.status.success(),
            "test helper compilation failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        executable
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct RunningServer {
    child: Child,
    stopped: bool,
}

impl RunningServer {
    fn wait(&mut self) {
        let status = self.child.wait().expect("wait for CLI session host");
        self.stopped = true;
        assert!(status.success(), "session host exited with {status}");
    }
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        if !self.stopped && self.child.try_wait().unwrap().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn cli(args: impl IntoIterator<Item = OsString>) -> Output {
    Command::new(env!("CARGO_BIN_EXE_or"))
        .args(args)
        .output()
        .expect("run or executable")
}

fn cli_with_probe(args: impl IntoIterator<Item = OsString>, executable: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_or"))
        .env("OR_FFPROBE_PATH", executable)
        .args(args)
        .output()
        .expect("run or executable with a test probe")
}

fn spawn_cli_with_probe_marker(
    args: impl IntoIterator<Item = OsString>,
    executable: &Path,
    marker: &Path,
) -> Child {
    Command::new(env!("CARGO_BIN_EXE_or"))
        .env("OR_FFPROBE_PATH", executable)
        .env("OR_FFPROBE_MARKER", marker)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run or executable with a marked test probe")
}

fn json_success_with_probe(
    args: impl IntoIterator<Item = OsString>,
    executable: &Path,
) -> (Value, Output) {
    let output = cli_with_probe(args, executable);
    assert!(
        output.status.success(),
        "expected success, stdout: {} stderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let value = serde_json::from_slice(&output.stdout).expect("valid JSON output");
    (value, output)
}

fn words(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

fn path_args(before: &[&str], flag: &str, path: &Path, after: &[&str]) -> Vec<OsString> {
    let mut args = words(before);
    args.push(flag.into());
    args.push(path.as_os_str().to_owned());
    args.extend(words(after));
    args
}

fn paths_args(before: &[&str], paths: &[(&str, &Path)], after: &[&str]) -> Vec<OsString> {
    let mut args = words(before);
    for (flag, path) in paths {
        args.push((*flag).into());
        args.push(path.as_os_str().to_owned());
    }
    args.extend(words(after));
    args
}

/// Runs the CLI with one environment variable set, for the tests that need a
/// store they own rather than the person's real one.
fn json_success_with_env(
    args: impl IntoIterator<Item = OsString>,
    name: &str,
    value: &Path,
) -> (Value, Output) {
    let args: Vec<OsString> = args.into_iter().collect();
    let output = Command::new(env!("CARGO_BIN_EXE_or"))
        .env(name, value)
        .args(args.clone())
        .output()
        .expect("run or executable");
    assert!(
        output.status.success(),
        "expected success for {args:?}, stdout: {}, stderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let value = serde_json::from_slice(&output.stdout).expect("valid JSON output");
    (value, output)
}

fn json_success(args: impl IntoIterator<Item = OsString>) -> (Value, Output) {
    let args: Vec<OsString> = args.into_iter().collect();
    let output = cli(args.clone());
    assert!(
        output.status.success(),
        "expected success for {args:?}, stdout: {}, stderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let value = serde_json::from_slice(&output.stdout).expect("valid JSON output");
    (value, output)
}

fn create_project(path: &Path, name: &str) -> ProjectDocument {
    let project = ProjectDocument::new(name);
    save_project_file_atomic(path, &project).unwrap();
    project
}

fn live_command(summary: &QueryResult, command_id: &str, name: Option<&str>) -> ApplicationRequest {
    ApplicationRequest::Command(CommandEnvelope {
        command_id: command_id.to_owned(),
        schema_version: 1,
        project_id: summary.summary.project_id,
        project_instance_id: summary.summary.project_instance_id,
        expected_project_revision: summary.summary.project_revision,
        arguments: match name {
            Some(name) => serde_json::json!({ "name": name }),
            None => serde_json::json!({}),
        },
    })
}

fn rename_document(project: ProjectDocument, name: &str) -> ProjectDocument {
    let mut session = ProjectSession::open(project);
    let result = session.handle_application_request(ApplicationRequest::Command(CommandEnvelope {
        command_id: "project.rename".to_owned(),
        schema_version: 1,
        project_id: session.project_id(),
        project_instance_id: session.project_instance_id(),
        expected_project_revision: session.project_revision(),
        arguments: serde_json::json!({"name": name}),
    }));
    assert!(matches!(result, ApplicationResponse::Command(result) if result.changed));
    session.project().clone()
}

fn sidecar_path(path: &Path) -> PathBuf {
    let mut name = OsString::from(".");
    name.push(path.file_name().unwrap());
    name.push(".or-recovery");
    path.parent().unwrap().join(name)
}

fn start_server(path: &Path, descriptor: &Path) -> (RunningServer, String) {
    let mut args = path_args(&["session", "serve"], "--file", path, &["--descriptor"]);
    args.push(descriptor.as_os_str().to_owned());
    args.push("--json".into());
    let child = Command::new(env!("CARGO_BIN_EXE_or"))
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start CLI session host");
    let mut server = RunningServer {
        child,
        stopped: false,
    };
    let mut startup = String::new();
    BufReader::new(server.child.stdout.take().unwrap())
        .read_line(&mut startup)
        .expect("read startup event");
    assert!(
        !startup.is_empty(),
        "session host did not print startup data"
    );
    let value: Value = serde_json::from_str(&startup).expect("startup is one JSON object");
    assert_eq!(value["status"], "session_started");
    assert_eq!(
        PathBuf::from(value["descriptor_path"].as_str().unwrap()),
        descriptor
    );
    let descriptor_json: Value = serde_json::from_slice(&fs::read(descriptor).unwrap()).unwrap();
    let token = descriptor_json["auth_token"].as_str().unwrap().to_owned();
    assert!(!startup.contains(&token));
    (server, token)
}

fn attach_args(before: &[&str], descriptor: &Path, after: &[&str]) -> Vec<OsString> {
    path_args(before, "--attach", descriptor, after)
}

fn assert_no_token(output: &Output, token: &str) {
    assert!(!String::from_utf8_lossy(&output.stdout).contains(token));
    assert!(!String::from_utf8_lossy(&output.stderr).contains(token));
}

fn without_instance_id(mut value: Value) -> Value {
    value
        .as_object_mut()
        .expect("semantic result is an object")
        .remove("project_instance_id");
    value
}

#[test]
fn discovery_and_headless_project_commands_use_core_contracts() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let original = create_project(&path, "Starter");

    let (commands, _) = json_success(words(&["commands", "--json"]));
    let expected_commands = serde_json::to_value(or_core::command_catalog()).unwrap();
    assert_eq!(commands, expected_commands);
    let (queries, _) = json_success(words(&["queries", "--json"]));
    assert_eq!(
        queries,
        serde_json::to_value(or_core::query_catalog()).unwrap()
    );

    let mut summary_args = path_args(&["project", "summary"], "--file", &path, &[]);
    summary_args.push("--json".into());
    let (summary, _) = json_success(summary_args);
    assert_eq!(summary["query_id"], "project.summary");
    assert_eq!(summary["project_id"], original.id().to_string());
    assert_eq!(summary["project_revision"], 0);
    assert_eq!(summary["name"], "Starter");

    let mut rename_args = path_args(
        &["project", "rename"],
        "--file",
        &path,
        &["--name", "Edited"],
    );
    rename_args.push("--json".into());
    let (rename, _) = json_success(rename_args);
    assert_eq!(rename["command_id"], "project.rename");
    assert_eq!(rename["changed"], true);
    assert_eq!(rename["after_revision"], 1);
    let saved = load_project_file(&path).unwrap();
    assert_eq!(saved.name(), "Edited");
    assert_eq!(saved.revision(), ProjectRevision::new(1));

    let mut no_op_args = path_args(
        &["project", "rename"],
        "--file",
        &path,
        &["--name", "Edited"],
    );
    no_op_args.push("--json".into());
    let (no_op, _) = json_success(no_op_args);
    assert_eq!(no_op["changed"], false);
    assert_eq!(no_op["before_revision"], 1);
    assert_eq!(no_op["after_revision"], 1);
    assert_eq!(load_project_file(&path).unwrap(), saved);
}

#[test]
fn recovery_cli_reports_all_states_and_requires_explicit_actions() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let original = create_project(&path, "Canonical");

    let (none, _) = json_success(path_args(
        &["recovery", "status"],
        "--file",
        &path,
        &["--json"],
    ));
    assert_eq!(none["status"], "none");

    let candidate = rename_document(original.clone(), "Recovered");
    write_recovery_checkpoint(&path, &original, &candidate).unwrap();
    let (status, _) = json_success(path_args(
        &["recovery", "status"],
        "--file",
        &path,
        &["--json"],
    ));
    assert_eq!(status["status"], "candidate");
    assert_eq!(status["metadata"]["recovery_revision"], 1);

    let blocked = cli(path_args(
        &["project", "rename"],
        "--file",
        &path,
        &["--name", "Should not save", "--json"],
    ));
    assert_eq!(blocked.status.code(), Some(4));
    let blocked_error: Value = serde_json::from_slice(&blocked.stdout).unwrap();
    assert_eq!(blocked_error["error"]["code"], "RECOVERY_REQUIRED");
    assert_eq!(load_project_file(&path).unwrap(), original);

    let (applied, _) = json_success(path_args(
        &["recovery", "apply"],
        "--file",
        &path,
        &["--json"],
    ));
    assert_eq!(applied["status"], "applied");
    assert_eq!(load_project_file(&path).unwrap(), candidate);

    let current = load_project_file(&path).unwrap();
    let next = rename_document(current.clone(), "Saved after checkpoint");
    write_recovery_checkpoint(&path, &current, &next).unwrap();
    save_project_file_atomic(&path, &next).unwrap();
    let (stale, _) = json_success(path_args(
        &["recovery", "status"],
        "--file",
        &path,
        &["--json"],
    ));
    assert_eq!(stale["status"], "stale");
    let (discarded, _) = json_success(path_args(
        &["recovery", "discard"],
        "--file",
        &path,
        &["--json"],
    ));
    assert_eq!(discarded["discarded"], true);
    assert_eq!(load_project_file(&path).unwrap(), next);

    let base = load_project_file(&path).unwrap();
    let recovery = rename_document(base.clone(), "Conflict checkpoint");
    write_recovery_checkpoint(&path, &base, &recovery).unwrap();
    let foreign = ProjectDocument::new("Foreign project");
    save_project_file_atomic(&path, &foreign).unwrap();
    let (conflict, _) = json_success(path_args(
        &["recovery", "status"],
        "--file",
        &path,
        &["--json"],
    ));
    assert_eq!(conflict["status"], "conflict");
    assert_eq!(conflict["reason"], "FOREIGN_PROJECT");
    assert_eq!(load_project_file(&path).unwrap(), foreign);
    let (discarded, _) = json_success(path_args(
        &["recovery", "discard"],
        "--file",
        &path,
        &["--json"],
    ));
    assert_eq!(discarded["discarded"], true);

    fs::write(sidecar_path(&path), b"{").unwrap();
    let malformed = cli(path_args(
        &["recovery", "status"],
        "--file",
        &path,
        &["--json"],
    ));
    assert_eq!(malformed.status.code(), Some(4));
    let malformed_error: Value = serde_json::from_slice(&malformed.stdout).unwrap();
    assert_eq!(malformed_error["error"]["category"], "recovery");
    assert_eq!(malformed_error["error"]["code"], "INVALID_ENVELOPE");
    let (discarded, _) = json_success(path_args(
        &["recovery", "discard"],
        "--file",
        &path,
        &["--json"],
    ));
    assert_eq!(discarded["discarded"], true);
}

#[test]
fn media_probe_cli_renders_human_and_or_json_for_unicode_path() {
    let directory = TestDirectory::new();
    let path = directory.media_path("cli sample café.mkv");
    let probe_stub = directory.probe_stub();

    let human = cli_with_probe(
        path_args(&["media", "probe"], "--file", &path, &[]),
        &probe_stub,
    );
    assert!(
        human.status.success(),
        "media probe failed: {}",
        String::from_utf8_lossy(&human.stderr)
    );
    assert!(human.stderr.is_empty());
    let human = String::from_utf8(human.stdout).unwrap();
    assert!(human.contains("Format: matroska, webm"));
    assert!(human.contains("Duration: 3/2 s"));
    assert!(human.contains("Streams: 2"));
    assert!(human.contains("Video #0: ffv1, 16x16, 24000/1001 fps"));
    assert!(human.contains("Audio #1: pcm_s16le, 48000 Hz, 2 channels"));

    let output = cli_with_probe(
        path_args(&["media", "probe"], "--file", &path, &["--json"]),
        &probe_stub,
    );
    assert!(
        output.status.success(),
        "media probe JSON failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let metadata: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        metadata["format_names"],
        serde_json::json!(["matroska", "webm"])
    );
    assert_eq!(metadata["duration"]["numerator"], 3);
    assert_eq!(metadata["duration"]["denominator"], 2);
    assert_eq!(metadata["streams"][0]["kind"], "video");
    assert_eq!(metadata["streams"][1]["kind"], "audio");
    assert!(metadata.get("path").is_none());
}

#[test]
fn media_probe_cli_returns_structured_backend_unavailable_error() {
    let directory = TestDirectory::new();
    let path = directory.media_path("input.mkv");
    let args = path_args(&["media", "probe"], "--file", &path, &["--json"]);
    let output = cli_with_probe(args, &directory.0.join("missing-probe"));
    assert!(!output.status.success());
    assert!(output.stderr.is_empty());
    let error: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(error["error"]["category"], "media_probe");
    assert_eq!(error["error"]["code"], "PROBE_BACKEND_UNAVAILABLE");
}

#[test]
fn media_probe_cli_reports_missing_files_and_bounded_probe_failure() {
    let directory = TestDirectory::new();
    let missing = directory.0.join("missing.mkv");
    let output = cli_with_probe(
        path_args(&["media", "probe"], "--file", &missing, &["--json"]),
        &directory.0.join("missing-probe"),
    );
    assert!(!output.status.success());
    let error: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(error["error"]["code"], "MEDIA_NOT_FOUND");

    let failure_path = directory.media_path("failure.mkv");
    let probe_stub = directory.probe_stub();
    let output = cli_with_probe(
        path_args(&["media", "probe"], "--file", &failure_path, &["--json"]),
        &probe_stub,
    );
    assert!(!output.status.success());
    let error: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(error["error"]["code"], "PROBE_FAILED");
    let diagnostic = error["error"]["details"]["diagnostic"]
        .as_str()
        .unwrap_or_else(|| panic!("expected bounded diagnostic in CLI error: {error}"));
    assert!(diagnostic.len() <= 512);
    assert!(!diagnostic.contains(&directory.0.to_string_lossy().to_string()));
}

#[test]
fn headless_media_commands_import_page_remove_and_save() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    create_project(&project_path, "Media CLI");
    let first_source = directory.media_path("cli sample café.mkv");
    let second_source = directory.media_path("path with spaces-媒体.mkv");
    let probe_stub = directory.probe_stub();

    let mut add_first_args = path_args(&["media", "add"], "--project", &project_path, &[]);
    add_first_args.extend(words(&["--source"]));
    add_first_args.push(first_source.as_os_str().to_owned());
    add_first_args.push("--json".into());
    let (add_first, _) = json_success_with_probe(add_first_args, &probe_stub);
    assert_eq!(add_first["media"]["source"]["kind"], "local_file");
    assert!(
        add_first["media"]["source"]["uri"]
            .as_str()
            .unwrap()
            .starts_with("file://")
    );
    assert_eq!(
        add_first["media"]["metadata"]["format_names"],
        serde_json::json!(["matroska", "webm"])
    );
    assert_eq!(add_first["command"]["command_id"], "media.add");
    assert_eq!(add_first["command"]["changed"], true);
    assert_eq!(add_first["command"]["after_revision"], 1);
    let first_id = add_first["media"]["id"].as_str().unwrap().to_owned();

    let mut add_second_args = path_args(&["media", "add"], "--project", &project_path, &[]);
    add_second_args.extend(words(&["--source"]));
    add_second_args.push(second_source.as_os_str().to_owned());
    add_second_args.push("--json".into());
    let (add_second, _) = json_success_with_probe(add_second_args, &probe_stub);
    let second_id = add_second["media"]["id"].as_str().unwrap().to_owned();
    assert_ne!(second_id, first_id);
    assert_eq!(
        load_project_file(&project_path)
            .unwrap()
            .media_items()
            .len(),
        2
    );
    let saved_bytes: Value =
        serde_json::from_str(&or_core::project_json_text(&project_path).unwrap()).unwrap();
    assert_eq!(
        saved_bytes["schema_version"],
        CURRENT_PROJECT_SCHEMA_VERSION
    );

    let mut first_page_args = path_args(
        &["media", "list"],
        "--project",
        &project_path,
        &["--offset", "0", "--limit", "1", "--json"],
    );
    let (first_page, _) = json_success(first_page_args.drain(..));
    assert_eq!(first_page["query_id"], "media.list");
    assert_eq!(first_page["media_page"]["total_count"], 2);
    assert_eq!(first_page["media_page"]["offset"], 0);
    assert_eq!(first_page["media_page"]["limit"], 1);
    assert_eq!(first_page["media_page"]["next_offset"], 1);
    assert_eq!(first_page["media_page"]["items"][0]["id"], first_id);

    let (second_page, _) = json_success(path_args(
        &["media", "list"],
        "--project",
        &project_path,
        &["--offset", "1", "--limit", "1", "--json"],
    ));
    assert_eq!(second_page["media_page"]["items"][0]["id"], second_id);
    assert!(second_page["media_page"]["next_offset"].is_null());

    let human = cli(path_args(
        &["media", "list"],
        "--project",
        &project_path,
        &[],
    ));
    assert!(human.status.success());
    let human = String::from_utf8(human.stdout).unwrap();
    assert!(human.contains(&first_id));
    assert!(human.contains(add_first["media"]["source"]["uri"].as_str().unwrap()));
    assert!(human.contains("matroska, webm"));
    assert!(human.contains("3/2 s"));
    assert!(human.contains("video 16x16 ffv1"));
    assert!(human.contains("audio 48000 Hz 2 ch pcm_s16le"));

    let mut duplicate_args = path_args(&["media", "add"], "--project", &project_path, &[]);
    duplicate_args.extend(words(&["--source"]));
    duplicate_args.push(first_source.as_os_str().to_owned());
    duplicate_args.push("--json".into());
    let duplicate = cli_with_probe(duplicate_args, &probe_stub);
    assert_eq!(duplicate.status.code(), Some(3));
    let duplicate_error: Value = serde_json::from_slice(&duplicate.stdout).unwrap();
    assert_eq!(
        duplicate_error["error"]["code"],
        "MEDIA_SOURCE_ALREADY_EXISTS"
    );
    assert_eq!(
        load_project_file(&project_path).unwrap().revision(),
        ProjectRevision::new(2)
    );

    let bad_limit = cli(path_args(
        &["media", "list"],
        "--project",
        &project_path,
        &["--limit", "0", "--json"],
    ));
    assert_eq!(bad_limit.status.code(), Some(2));
    let bad_limit: Value = serde_json::from_slice(&bad_limit.stdout).unwrap();
    assert_eq!(bad_limit["error"]["code"], "INVALID_ARGUMENTS");
    assert_eq!(bad_limit["error"]["category"], "usage");
    assert!(
        bad_limit["error"]["message"]
            .as_str()
            .unwrap()
            .contains("--limit must be 1 to")
    );

    let wrong_file_option = cli(words(&[
        "media",
        "list",
        "--file",
        "unused.orproj",
        "--json",
    ]));
    assert_eq!(wrong_file_option.status.code(), Some(2));
    let wrong_file_option: Value = serde_json::from_slice(&wrong_file_option.stdout).unwrap();
    assert_eq!(wrong_file_option["error"]["category"], "usage");

    let remove = json_success(path_args(
        &["media", "remove"],
        "--project",
        &project_path,
        &["--id", &first_id, "--json"],
    ))
    .0;
    assert_eq!(remove["media_id"], first_id);
    assert_eq!(remove["command"]["command_id"], "media.remove");
    assert_eq!(remove["command"]["after_revision"], 3);
    let saved = load_project_file(&project_path).unwrap();
    assert_eq!(saved.revision(), ProjectRevision::new(3));
    assert_eq!(saved.media_items().len(), 1);
    assert_eq!(saved.media_items()[0].id().to_string(), second_id);
}

#[test]
fn media_relink_preserves_identity_for_file_and_attached_sessions() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    create_project(&project_path, "Relink CLI");
    let original_source = directory.media_path("cli sample café.mkv");
    let replacement_source = directory.media_path("path with spaces-媒体.mkv");
    let probe_stub = directory.probe_stub();

    let mut add_args = path_args(&["media", "add"], "--project", &project_path, &[]);
    add_args.extend(words(&["--source"]));
    add_args.push(original_source.as_os_str().to_owned());
    add_args.push("--json".into());
    let (added, _) = json_success_with_probe(add_args, &probe_stub);
    let media_id = added["media"]["id"].as_str().unwrap();

    let mut relink_args = path_args(&["media", "relink"], "--project", &project_path, &[]);
    relink_args.extend(words(&["--id", media_id, "--source"]));
    relink_args.push(replacement_source.as_os_str().to_owned());
    relink_args.push("--json".into());
    let (relinked, _) = json_success_with_probe(relink_args, &probe_stub);
    assert_eq!(relinked["media"]["id"], media_id);
    assert_eq!(relinked["command"]["command_id"], "media.relink");
    assert_eq!(relinked["command"]["after_revision"], 2);
    assert_ne!(
        relinked["media"]["source"]["uri"],
        added["media"]["source"]["uri"]
    );

    let host =
        LiveProjectHost::start(ProjectFileSession::open(&project_path).unwrap(), None).unwrap();
    let descriptor = host.descriptor_path().unwrap();
    let mut attached_args = attach_args(&["media", "relink"], &descriptor, &[]);
    attached_args.extend(words(&["--id", media_id, "--source"]));
    attached_args.push(original_source.as_os_str().to_owned());
    attached_args.push("--json".into());
    let (attached, _) = json_success_with_probe(attached_args, &probe_stub);
    assert_eq!(attached["media"]["id"], media_id);
    assert_eq!(attached["command"]["command_id"], "media.relink");
    assert_eq!(attached["command"]["after_revision"], 3);
    assert!(host.is_dirty().unwrap());
    let (listed, _) = json_success(attach_args(&["media", "list"], &descriptor, &["--json"]));
    assert_eq!(listed["media_page"]["items"][0]["id"], media_id);
    assert_eq!(
        listed["media_page"]["items"][0]["source"]["uri"],
        attached["media"]["source"]["uri"]
    );
}

#[test]
fn attached_media_commands_share_history_and_wait_for_explicit_save() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    let session = ProjectFileSession::create_new(&project_path, "Attached media").unwrap();
    let host = LiveProjectHost::start(session, None).unwrap();
    let descriptor = host.descriptor_path().unwrap();
    let source = directory.media_path("cli sample café.mkv");
    let probe_stub = directory.probe_stub();

    let mut add_args = attach_args(&["media", "add"], &descriptor, &[]);
    add_args.extend(words(&["--source"]));
    add_args.push(source.as_os_str().to_owned());
    add_args.push("--json".into());
    let (added, _) = json_success_with_probe(add_args, &probe_stub);
    let media_id = added["media"]["id"].as_str().unwrap().to_owned();
    assert_eq!(added["command"]["after_revision"], 1);
    assert!(host.is_dirty().unwrap());
    assert!(
        load_project_file(&project_path)
            .unwrap()
            .media_items()
            .is_empty()
    );

    let (listed, _) = json_success(attach_args(
        &["media", "list"],
        &descriptor,
        &["--limit", "1", "--json"],
    ));
    assert_eq!(listed["media_page"]["items"][0]["id"], media_id);
    assert_eq!(listed["project_revision"], 1);

    let removed = json_success(attach_args(
        &["media", "remove"],
        &descriptor,
        &["--id", &media_id, "--json"],
    ))
    .0;
    assert_eq!(removed["command"]["after_revision"], 2);
    // Removing the only item leaves the library exactly as the file holds it, so
    // there is nothing unsaved even though the revision moved twice. Dirty means
    // the content differs, not that a counter moved.
    assert!(!host.is_dirty().unwrap());

    let undone = json_success(attach_args(&["history", "undo"], &descriptor, &["--json"])).0;
    assert_eq!(undone["after_revision"], 3);
    let (restored, _) = json_success(attach_args(&["media", "list"], &descriptor, &["--json"]));
    assert_eq!(restored["media_page"]["items"][0], added["media"]);
    assert!(host.is_dirty().unwrap());

    let redone = json_success(attach_args(&["history", "redo"], &descriptor, &["--json"])).0;
    assert_eq!(redone["after_revision"], 4);
    let (removed_again, _) =
        json_success(attach_args(&["media", "list"], &descriptor, &["--json"]));
    assert_eq!(removed_again["media_page"]["items"], serde_json::json!([]));
    assert!(!host.is_dirty().unwrap());

    let restored_again =
        json_success(attach_args(&["history", "undo"], &descriptor, &["--json"])).0;
    assert_eq!(restored_again["after_revision"], 5);
    assert!(host.is_dirty().unwrap());
    assert_eq!(host.save().unwrap(), ProjectRevision::new(5));
    assert!(!host.is_dirty().unwrap());
    let saved = load_project_file(&project_path).unwrap();
    assert_eq!(saved.revision(), ProjectRevision::new(5));
    assert_eq!(saved.media_items()[0].id().to_string(), media_id);
    assert_eq!(
        saved.media_items()[0].source().uri(),
        added["media"]["source"]["uri"]
    );
    host.shutdown(false).unwrap();
}

#[test]
fn headless_marker_cli_round_trips_commands_pagination_generated_ids_and_v2_snap() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    create_project(&project_path, "Marker CLI");
    let marker_id = "11111111-1111-4111-8111-111111111111";
    let added = json_success(path_args(
        &["timeline", "add-marker"],
        "--project",
        &project_path,
        &[
            "--at", "2/1", "--label", "same", "--id", marker_id, "--json",
        ],
    ))
    .0;
    assert_eq!(added["marker_id"], marker_id);
    assert_eq!(added["command"]["command_id"], "timeline.marker.add");

    let generated = json_success(path_args(
        &["timeline", "add-marker"],
        "--project",
        &project_path,
        &["--at", "1/1", "--label", "same", "--json"],
    ))
    .0;
    let generated_id = generated["marker_id"].as_str().unwrap();
    assert!(generated_id.parse::<MarkerId>().is_ok());

    let page = json_success(path_args(
        &["timeline", "markers"],
        "--project",
        &project_path,
        &["--limit", "1", "--json"],
    ))
    .0;
    assert_eq!(page["timeline_marker_page"]["total_count"], 2);
    assert_eq!(page["timeline_marker_page"]["items"][0]["label"], "same");
    assert_eq!(page["timeline_marker_page"]["next_offset"], 1);

    let moved = json_success(path_args(
        &["timeline", "move-marker"],
        "--project",
        &project_path,
        &["--id", marker_id, "--to", "3/1", "--json"],
    ))
    .0;
    assert_eq!(moved["command"]["after_revision"], 3);
    let renamed = json_success(path_args(
        &["timeline", "rename-marker"],
        "--project",
        &project_path,
        &["--id", marker_id, "--label", "renamed", "--json"],
    ))
    .0;
    assert_eq!(renamed["command"]["after_revision"], 4);
    let deleted = json_success(path_args(
        &["timeline", "delete-marker"],
        "--project",
        &project_path,
        &["--id", generated_id, "--json"],
    ))
    .0;
    assert_eq!(deleted["command"]["after_revision"], 5);
    let source = directory.media_path("cli sample café.mkv");
    let probe_stub = directory.probe_stub();
    let (media, _) = json_success_with_probe(
        path_args(
            &["media", "add"],
            "--project",
            &project_path,
            &["--source", source.to_str().unwrap(), "--json"],
        ),
        &probe_stub,
    );
    let media_id = media["media"]["id"].as_str().unwrap();
    let track_id = "22222222-2222-4222-8222-222222222222";
    let clip_id = "33333333-3333-4333-8333-333333333333";
    json_success(path_args(
        &["timeline", "add-track"],
        "--project",
        &project_path,
        &["--kind", "video", "--id", track_id, "--json"],
    ));
    json_success(path_args(
        &["timeline", "insert-clip"],
        "--project",
        &project_path,
        &[
            "--track",
            track_id,
            "--media",
            media_id,
            "--at",
            "0/1",
            "--source-start",
            "0/1",
            "--duration",
            "1/1",
            "--id",
            clip_id,
            "--json",
        ],
    ));
    let marker_b = "55555555-5555-4555-8555-555555555555";
    json_success(path_args(
        &["timeline", "add-marker"],
        "--project",
        &project_path,
        &["--at", "5/1", "--label", "snap", "--id", marker_b, "--json"],
    ));
    let snap = json_success(path_args(
        &["timeline", "snap"],
        "--project",
        &project_path,
        &[
            "--clip",
            clip_id,
            "--operation",
            "trim-end",
            "--at",
            "81/16",
            "--json",
        ],
    ))
    .0;
    assert_eq!(snap["schema_version"], 2);
    assert_eq!(snap["timeline_snap"]["target_kind"], "marker");
    assert_eq!(snap["timeline_snap"]["target_marker_id"], marker_b);

    let persisted = load_project_file(&project_path).unwrap();
    assert_eq!(persisted.timeline().markers().len(), 2);
    let renamed = persisted
        .timeline()
        .markers()
        .iter()
        .find(|marker| marker.id().to_string() == marker_id)
        .unwrap();
    assert_eq!(renamed.label(), "renamed");
    assert_eq!(renamed.timeline_time().numerator(), 3);
}

#[test]
fn attached_marker_cli_stays_dirty_until_explicit_save() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    let descriptor = directory.0.join("marker-session.json");
    create_project(&project_path, "Attached markers");
    let (mut server, _) = start_server(&project_path, &descriptor);
    let marker_id = "11111111-1111-4111-8111-111111111111";
    let added = json_success(attach_args(
        &["timeline", "add-marker"],
        &descriptor,
        &[
            "--at", "4/1", "--label", "attached", "--id", marker_id, "--json",
        ],
    ))
    .0;
    assert_eq!(added["command"]["after_revision"], 1);
    assert!(
        load_project_file(&project_path)
            .unwrap()
            .timeline()
            .markers()
            .is_empty()
    );
    let page = json_success(attach_args(
        &["timeline", "markers"],
        &descriptor,
        &["--json"],
    ))
    .0;
    assert_eq!(
        page["timeline_marker_page"]["items"][0]["marker_id"],
        marker_id
    );
    json_success(attach_args(&["project", "save"], &descriptor, &["--json"]));
    assert_eq!(
        load_project_file(&project_path)
            .unwrap()
            .timeline()
            .markers()[0]
            .id()
            .to_string(),
        marker_id
    );
    let shutdown = json_success(attach_args(
        &["session", "shutdown"],
        &descriptor,
        &["--json"],
    ))
    .0;
    assert_eq!(shutdown["status"], "shutdown");
    server.wait();
}

#[test]
fn a_session_keeps_work_it_cannot_save() {
    // The case that motivated the verb: two sessions on one file, the second loses the race and
    // cannot save. Before `session salvage` its edits died with the process, because the only
    // other door — `session checkpoint` — refuses for the same reason a save does.
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    let session = ProjectFileSession::create_new(&project_path, "Shared").unwrap();
    // The second session opens the file FIRST, while it still holds the base the first session
    // started from. Opening it after the save would give it a fresh base and nothing to refuse.
    let second =
        LiveProjectHost::start(ProjectFileSession::open(&project_path).unwrap(), None).unwrap();
    let second_descriptor = second.descriptor_path().unwrap();

    let first = LiveProjectHost::start(session, None).unwrap();
    let first_descriptor = first.descriptor_path().unwrap();
    json_success(attach_args(
        &["timeline", "add-track"],
        &first_descriptor,
        &["--kind", "video", "--json"],
    ));
    json_success(attach_args(
        &["project", "save"],
        &first_descriptor,
        &["--json"],
    ));

    json_success(attach_args(
        &["timeline", "add-track"],
        &second_descriptor,
        &["--kind", "audio", "--json"],
    ));

    // Its save is refused: it would overwrite the other's work.
    let save_refusal = cli(attach_args(
        &["project", "save"],
        &second_descriptor,
        &["--json"],
    ));
    assert!(!save_refusal.status.success());
    // A checkpoint over somebody else's save must not overwrite the canonical
    // file — but it no longer loses the edit either: it writes a salvage copy
    // beside the canonical file and reports success.
    let checkpoint = json_success(attach_args(
        &["session", "checkpoint"],
        &second_descriptor,
        &["--json"],
    ))
    .0;
    assert_eq!(checkpoint["written"], true);
    let recovered: Vec<_> = std::fs::read_dir(&directory.0)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.contains("recovered-r"))
        })
        .collect();
    assert!(
        !recovered.is_empty(),
        "the checkpoint must keep the edits as a salvage copy"
    );

    // A salvage writes the second session's LIVE document somewhere it names.
    let kept = directory.0.join("kept.orproj");
    let salvaged = json_success(attach_args(
        &["session", "salvage"],
        &second_descriptor,
        &["--destination", kept.to_str().unwrap(), "--json"],
    ))
    .0;
    assert_eq!(
        PathBuf::from(salvaged["destination"].as_str().unwrap()),
        kept
    );

    // The kept file holds the SECOND session's track and the project file holds the first's:
    // two tracks, two documents, neither overwritten.
    let kept_document = load_project_file(&kept).unwrap();
    let live_document = load_project_file(&project_path).unwrap();
    let kinds = |document: &or_core::ProjectDocument| -> Vec<String> {
        document
            .timeline()
            .tracks()
            .iter()
            .map(|track| format!("{:?}", track.kind()))
            .collect()
    };
    assert_eq!(kinds(&kept_document), vec!["Audio".to_owned()]);
    assert_eq!(kinds(&live_document), vec!["Video".to_owned()]);
}

#[test]
fn attached_media_import_rejects_revision_change_during_probe_without_retry() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    let session = ProjectFileSession::create_new(&project_path, "Before probe").unwrap();
    let host = LiveProjectHost::start(session, None).unwrap();
    let descriptor = host.descriptor_path().unwrap();
    let source = directory.media_path("sleep.mkv");
    let probe_stub = directory.probe_stub();
    let marker = directory.0.join("probe-started");
    let mut args = attach_args(&["media", "add"], &descriptor, &[]);
    args.extend(words(&["--source"]));
    args.push(source.as_os_str().to_owned());
    args.push("--json".into());
    let child = spawn_cli_with_probe_marker(args, &probe_stub, &marker);

    let deadline = Instant::now() + Duration::from_secs(5);
    while !marker.exists() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    assert!(
        marker.exists(),
        "fake probe did not announce it had started"
    );

    let during_probe = host.describe().unwrap();
    let change = host
        .handle_application_request(live_command(
            &during_probe,
            "project.rename",
            Some("Changed during probe"),
        ))
        .unwrap();
    assert!(matches!(change, ApplicationResponse::Command(result) if result.changed));

    let output = child.wait_with_output().expect("wait for attached import");
    assert_eq!(output.status.code(), Some(3));
    assert!(output.stderr.is_empty());
    let error: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(error["error"]["code"], "REVISION_CONFLICT");
    let current = host.describe().unwrap();
    assert_eq!(current.summary.name, "Changed during probe");
    assert_eq!(current.summary.project_revision, ProjectRevision::new(1));
    let (list, _) = json_success(attach_args(&["media", "list"], &descriptor, &["--json"]));
    assert_eq!(list["media_page"]["items"], serde_json::json!([]));
    assert!(host.is_dirty().unwrap());
    host.shutdown(true).unwrap();
}

#[test]
fn attached_cli_uses_live_session_and_saves_only_on_request() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let descriptor = directory.0.join("session.json");
    create_project(&path, "Attached project");
    let headless_path = directory.0.join("headless.orproj");
    fs::copy(&path, &headless_path).unwrap();
    let (mut server, token) = start_server(&path, &descriptor);

    let (description, output) = json_success(attach_args(
        &["session", "describe"],
        &descriptor,
        &["--json"],
    ));
    assert_no_token(&output, &token);
    assert_eq!(description["protocol_version"], 1);
    assert_eq!(description["dirty"], false);
    assert!(
        description["commands"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["id"] == "project.rename")
    );

    let (summary, output) = json_success(attach_args(
        &["project", "summary"],
        &descriptor,
        &["--json"],
    ));
    let (headless_summary, _) = json_success(path_args(
        &["project", "summary"],
        "--file",
        &headless_path,
        &["--json"],
    ));
    assert_no_token(&output, &token);
    assert_eq!(summary["name"], "Attached project");
    assert_eq!(summary["query_id"], "project.summary");
    // An attached summary adds the live session's `dirty` flag; the project
    // state itself must match the headless read field for field.
    assert_eq!(summary["dirty"], Value::Bool(false));
    let mut attached = summary.clone();
    attached.as_object_mut().unwrap().remove("dirty");
    assert_eq!(
        without_instance_id(attached),
        without_instance_id(headless_summary)
    );

    let (headless_rename, _) = json_success(path_args(
        &["project", "rename"],
        "--file",
        &headless_path,
        &["--name", "Live edit", "--json"],
    ));

    let mut rename_args = attach_args(
        &["project", "rename"],
        &descriptor,
        &["--name", "Live edit"],
    );
    rename_args.push("--json".into());
    let (rename, output) = json_success(rename_args);
    assert_no_token(&output, &token);
    assert_eq!(rename["command_id"], "project.rename");
    assert_eq!(rename["after_revision"], 1);
    assert_eq!(
        without_instance_id(rename.clone()),
        without_instance_id(headless_rename)
    );
    assert_eq!(load_project_file(&path).unwrap().name(), "Attached project");

    let (dirty, output) = json_success(attach_args(
        &["session", "describe"],
        &descriptor,
        &["--json"],
    ));
    assert_no_token(&output, &token);
    assert_eq!(dirty["dirty"], true);

    let (undo, output) = json_success(attach_args(&["history", "undo"], &descriptor, &["--json"]));
    assert_no_token(&output, &token);
    assert_eq!(undo["command_id"], "history.undo");
    assert_eq!(undo["after_revision"], 2);

    let (redo, output) = json_success(attach_args(&["history", "redo"], &descriptor, &["--json"]));
    assert_no_token(&output, &token);
    assert_eq!(redo["command_id"], "history.redo");
    assert_eq!(redo["after_revision"], 3);

    let (saved, output) = json_success(attach_args(&["project", "save"], &descriptor, &["--json"]));
    assert_no_token(&output, &token);
    assert_eq!(saved["project_revision"], 3);
    assert_eq!(saved["dirty"], false);
    assert_eq!(load_project_file(&path).unwrap().name(), "Live edit");
    assert_eq!(
        load_project_file(&path).unwrap().revision(),
        ProjectRevision::new(3)
    );

    let (shutdown, output) = json_success(attach_args(
        &["session", "shutdown"],
        &descriptor,
        &["--json"],
    ));
    assert_no_token(&output, &token);
    assert_eq!(shutdown["status"], "shutdown");
    server.wait();
    assert!(!descriptor.exists());
}

/// The agent workspace keeps a `project.json` pointer rather than a descriptor
/// path, so `--attach` must follow it on every call.
#[test]
fn attach_follows_a_session_pointer_and_picks_up_a_new_descriptor() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let descriptor = directory.0.join("session.json");
    create_project(&path, "Pointer project");
    let (mut server, token) = start_server(&path, &descriptor);

    let pointer = directory.0.join("project.json");
    fs::write(
        &pointer,
        serde_json::json!({
            "version": 1,
            "project_name": "Pointer project",
            "project_path": path.display().to_string(),
            "descriptor_path": descriptor.display().to_string(),
        })
        .to_string(),
    )
    .unwrap();

    let (summary, output) =
        json_success(attach_args(&["project", "summary"], &pointer, &["--json"]));
    assert_no_token(&output, &token);
    assert_eq!(summary["name"], "Pointer project");

    // A relative `descriptor_path` resolves beside the pointer, so a workspace
    // keeps working when the app records the descriptor relatively.
    let relative = directory.0.join("workspace");
    fs::create_dir(&relative).unwrap();
    let relative_pointer = relative.join("project.json");
    fs::write(
        &relative_pointer,
        serde_json::json!({
            "version": 1,
            "descriptor_path": "../session.json",
        })
        .to_string(),
    )
    .unwrap();
    let (relative_summary, output) = json_success(attach_args(
        &["project", "summary"],
        &relative_pointer,
        &["--json"],
    ));
    assert_no_token(&output, &token);
    assert_eq!(relative_summary["name"], "Pointer project");

    let (shutdown, _) = json_success(attach_args(&["session", "shutdown"], &pointer, &["--json"]));
    assert_eq!(shutdown["status"], "shutdown");
    server.wait();
}

#[test]
fn attached_cli_and_direct_live_host_access_share_one_session() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let session = ProjectFileSession::create_new(&path, "Native Project").unwrap();
    let host = LiveProjectHost::start(session, None).unwrap();
    let descriptor = host.descriptor_path().unwrap();
    let events = host.subscribe_events().unwrap();
    let initial = host.describe().unwrap();

    let direct_rename = host
        .handle_application_request(live_command(
            &initial,
            "project.rename",
            Some("From Flutter"),
        ))
        .unwrap();
    assert!(matches!(direct_rename, ApplicationResponse::Command(_)));
    let (attached_after_flutter, _) = json_success(attach_args(
        &["session", "describe"],
        &descriptor,
        &["--json"],
    ));
    assert_eq!(attached_after_flutter["protocol_version"], 1);
    assert_eq!(
        attached_after_flutter["project_id"],
        initial.summary.project_id.to_string()
    );
    assert_eq!(
        attached_after_flutter["project_instance_id"],
        initial.summary.project_instance_id.to_string()
    );
    assert_eq!(attached_after_flutter["project_revision"], 1);
    assert_eq!(attached_after_flutter["dirty"], true);
    let (summary_after_flutter, _) = json_success(attach_args(
        &["project", "summary"],
        &descriptor,
        &["--json"],
    ));
    assert_eq!(summary_after_flutter["name"], "From Flutter");

    let (cli_rename, _) = json_success(attach_args(
        &["project", "rename"],
        &descriptor,
        &["--name", "From attached CLI", "--json"],
    ));
    assert_eq!(cli_rename["after_revision"], 2);
    let after_cli_rename = host.describe().unwrap();
    assert_eq!(after_cli_rename.summary.name, "From attached CLI");
    assert_eq!(
        after_cli_rename.summary.project_instance_id,
        initial.summary.project_instance_id
    );

    let (cli_undo, _) = json_success(attach_args(&["history", "undo"], &descriptor, &["--json"]));
    assert_eq!(cli_undo["after_revision"], 3);
    assert_eq!(host.describe().unwrap().summary.name, "From Flutter");

    let after_undo = host.describe().unwrap();
    let direct_redo = host
        .handle_application_request(live_command(&after_undo, "history.redo", None))
        .unwrap();
    assert!(matches!(direct_redo, ApplicationResponse::Command(_)));
    let (cli_after_redo, _) = json_success(attach_args(
        &["project", "summary"],
        &descriptor,
        &["--json"],
    ));
    assert_eq!(cli_after_redo["name"], "From attached CLI");
    assert_eq!(cli_after_redo["project_revision"], 4);
    assert_eq!(
        cli_after_redo["project_instance_id"],
        initial.summary.project_instance_id.to_string()
    );

    assert_eq!(host.save().unwrap(), ProjectRevision::new(4));
    let (saved, _) = json_success(attach_args(
        &["session", "describe"],
        &descriptor,
        &["--json"],
    ));
    assert_eq!(saved["dirty"], false);
    assert_eq!(saved["project_revision"], 4);
    assert_eq!(
        load_project_file(&path).unwrap().name(),
        "From attached CLI"
    );

    let observed_events = (0..5)
        .map(|_| {
            events
                .recv_timeout(std::time::Duration::from_secs(2))
                .unwrap()
        })
        .collect::<Vec<_>>();
    assert_eq!(
        observed_events
            .iter()
            .map(|event| event.sequence)
            .collect::<Vec<_>>(),
        [1, 2, 3, 4, 5]
    );
    assert_eq!(
        observed_events
            .iter()
            .map(|event| event.kind)
            .collect::<Vec<_>>(),
        [
            ProjectHostEventKind::ProjectChanged,
            ProjectHostEventKind::ProjectChanged,
            ProjectHostEventKind::ProjectChanged,
            ProjectHostEventKind::ProjectChanged,
            ProjectHostEventKind::ProjectSaved,
        ]
    );
    host.shutdown(false).unwrap();
}

#[test]
fn attached_save_reports_exact_disk_conflicts_without_overwriting() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let descriptor = directory.0.join("session.json");
    let original = create_project(&path, "Canonical project");
    let (mut server, token) = start_server(&path, &descriptor);

    let mut rename_args = attach_args(
        &["project", "rename"],
        &descriptor,
        &["--name", "Session edit"],
    );
    rename_args.push("--json".into());
    let (_, output) = json_success(rename_args);
    assert_no_token(&output, &token);

    let external = rename_document(original, "External edit");
    save_project_file_atomic(&path, &external).unwrap();
    let save = cli(attach_args(&["project", "save"], &descriptor, &["--json"]));
    assert_eq!(save.status.code(), Some(4));
    let save_error: Value = serde_json::from_slice(&save.stdout).unwrap();
    assert_eq!(save_error["error"]["category"], "project_file");
    assert_eq!(save_error["error"]["code"], "PROJECT_FILE_CHANGED");
    assert_eq!(load_project_file(&path).unwrap(), external);

    let (description, output) = json_success(attach_args(
        &["session", "describe"],
        &descriptor,
        &["--json"],
    ));
    assert_no_token(&output, &token);
    assert_eq!(description["dirty"], true);

    let (_, output) = json_success(attach_args(
        &["session", "shutdown"],
        &descriptor,
        &["--discard-unsaved", "--json"],
    ));
    assert_no_token(&output, &token);
    server.wait();
    assert_eq!(load_project_file(&path).unwrap(), external);
}

#[test]
fn attached_shutdown_requires_discard_and_cleans_server_resources() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    let descriptor = directory.0.join("session.json");
    create_project(&path, "Unsaved project");
    let (mut server, token) = start_server(&path, &descriptor);

    let mut rename_args = attach_args(
        &["project", "rename"],
        &descriptor,
        &["--name", "Unsaved edit"],
    );
    rename_args.push("--json".into());
    let (_, output) = json_success(rename_args);
    assert_no_token(&output, &token);

    let shutdown = cli(attach_args(
        &["session", "shutdown"],
        &descriptor,
        &["--json"],
    ));
    assert_eq!(shutdown.status.code(), Some(5));
    let shutdown_error: Value = serde_json::from_slice(&shutdown.stdout).unwrap();
    assert_eq!(shutdown_error["error"]["code"], "UNSAVED_CHANGES");
    assert!(server.child.try_wait().unwrap().is_none());

    let (shutdown, output) = json_success(attach_args(
        &["session", "shutdown"],
        &descriptor,
        &["--discard-unsaved", "--json"],
    ));
    assert_no_token(&output, &token);
    assert_eq!(shutdown["status"], "shutdown");
    server.wait();
    assert!(!descriptor.exists());
    assert_eq!(load_project_file(&path).unwrap().name(), "Unsaved project");
}

#[cfg(unix)]
#[test]
fn project_paths_remain_os_strings_and_names_require_utf8() {
    use std::os::unix::ffi::OsStringExt;

    let directory = TestDirectory::new();
    let path = directory.project_path();
    create_project(&path, "Unicode name");

    let (summary, _) = json_success(path_args(
        &["project", "summary"],
        "--file",
        &path,
        &["--json"],
    ));
    assert_eq!(summary["name"], "Unicode name");

    let invalid_name = OsString::from_vec(b"name-\xff".to_vec());
    let mut rename_args = words(&["project", "rename", "--file"]);
    rename_args.push(path.as_os_str().to_owned());
    rename_args.push("--name".into());
    rename_args.push(invalid_name);
    rename_args.push("--json".into());
    let error = cli(rename_args);
    assert_eq!(error.status.code(), Some(2));
    let value: Value = serde_json::from_slice(&error.stdout).unwrap();
    assert_eq!(value["error"]["code"], "INVALID_ARGUMENTS");
    assert_eq!(load_project_file(&path).unwrap().name(), "Unicode name");
}

#[test]
fn headless_timeline_cli_uses_commands_saves_the_current_schema_and_keeps_exact_times() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    create_project(&project_path, "Timeline CLI");
    let source = directory.media_path("cli sample café.mkv");
    let probe_stub = directory.probe_stub();
    let mut add_media_args = path_args(&["media", "add"], "--project", &project_path, &[]);
    add_media_args.extend(words(&["--source"]));
    add_media_args.push(source.as_os_str().to_owned());
    add_media_args.push("--json".into());
    let (media, _) = json_success_with_probe(add_media_args, &probe_stub);
    let media_id = media["media"]["id"].as_str().unwrap().to_owned();

    let empty_tracks = json_success(path_args(
        &["timeline", "tracks"],
        "--project",
        &project_path,
        &["--json"],
    ))
    .0;
    assert_eq!(empty_tracks["query_id"], "timeline.tracks");
    assert_eq!(empty_tracks["timeline_tracks_v2"], serde_json::json!([]));
    let track_id = "22222222-2222-4222-8222-222222222222";
    let added_track = json_success(path_args(
        &["timeline", "add-track"],
        "--project",
        &project_path,
        &["--kind", "video", "--id", track_id, "--json"],
    ))
    .0;
    assert_eq!(added_track["track_id"], track_id);
    assert_eq!(added_track["command"]["command_id"], "timeline.track.add");
    assert_eq!(added_track["command"]["after_revision"], 2);

    let generated_track = json_success(path_args(
        &["timeline", "add-track"],
        "--project",
        &project_path,
        &["--kind", "audio", "--json"],
    ))
    .0;
    let generated_track_id = generated_track["track_id"].as_str().unwrap();
    assert!(generated_track_id.parse::<TrackId>().is_ok());
    assert_eq!(generated_track["command"]["after_revision"], 3);
    let track_query = json_success(path_args(
        &["timeline", "tracks"],
        "--project",
        &project_path,
        &["--json"],
    ))
    .0;
    assert_eq!(track_query["timeline_tracks_v2"][0]["track_id"], track_id);
    assert_eq!(track_query["timeline_tracks_v2"][0]["kind"], "video");
    assert_eq!(
        track_query["timeline_tracks_v2"][1]["track_id"],
        generated_track_id
    );
    assert_eq!(track_query["timeline_tracks_v2"][1]["kind"], "audio");
    let human_tracks = cli(path_args(
        &["timeline", "tracks"],
        "--project",
        &project_path,
        &[],
    ));
    assert!(human_tracks.status.success());
    let human_tracks = String::from_utf8(human_tracks.stdout).unwrap();
    assert!(human_tracks.starts_with("Tracks at revision 3:\n"));
    assert!(human_tracks.contains(&format!(
        "{track_id} video (0 clips, locked=false, visible=true, muted=false, solo=false)"
    )));
    assert!(human_tracks.contains(&format!(
        "{generated_track_id} audio (0 clips, locked=false, visible=true, muted=false, solo=false)"
    )));

    let supplied_clip_id = "33333333-3333-4333-8333-333333333333";
    let inserted = json_success(path_args(
        &["timeline", "insert-clip"],
        "--project",
        &project_path,
        &[
            "--track",
            track_id,
            "--media",
            &media_id,
            "--at",
            "0/1",
            "--source-start",
            "1/2",
            "--duration",
            "1/2",
            "--id",
            supplied_clip_id,
            "--json",
        ],
    ))
    .0;
    assert_eq!(inserted["clip_id"], supplied_clip_id);
    assert_eq!(inserted["command"]["command_id"], "timeline.clip.insert");
    assert_eq!(inserted["command"]["after_revision"], 4);

    let snap = json_success(path_args(
        &["timeline", "snap"],
        "--project",
        &project_path,
        &[
            "--clip",
            supplied_clip_id,
            "--operation",
            "move",
            "--track",
            track_id,
            "--at",
            "1/16",
            "--json",
        ],
    ))
    .0;
    assert_eq!(snap["query_id"], "timeline.snap");
    assert_eq!(
        snap["timeline_snap"]["raw_target_time"],
        serde_json::json!({"numerator": 1, "denominator": 16})
    );
    assert_eq!(
        snap["timeline_snap"]["resolved_target_time"],
        serde_json::json!({"numerator": 0, "denominator": 1})
    );
    assert_eq!(snap["timeline_snap"]["snapped"], true);
    assert_eq!(snap["timeline_snap"]["target_kind"], "timeline_zero");

    let generated_clip = json_success(path_args(
        &["timeline", "insert-clip"],
        "--project",
        &project_path,
        &[
            "--track",
            track_id,
            "--media",
            &media_id,
            "--at",
            "4/1",
            "--source-start",
            "0/1",
            "--duration",
            "1/2",
            "--json",
        ],
    ))
    .0;
    let generated_clip_id = generated_clip["clip_id"].as_str().unwrap();
    assert!(generated_clip_id.parse::<ClipId>().is_ok());
    assert_eq!(generated_clip["command"]["after_revision"], 5);

    let moved = json_success(path_args(
        &["timeline", "move-clip"],
        "--project",
        &project_path,
        &[
            "--clip",
            supplied_clip_id,
            "--track",
            track_id,
            "--at",
            "3004/1001",
            "--json",
        ],
    ))
    .0;
    assert_eq!(moved["command"]["command_id"], "timeline.clip.move");
    assert_eq!(moved["command"]["after_revision"], 6);

    let page = json_success(path_args(
        &["timeline", "clips"],
        "--project",
        &project_path,
        &["--track", track_id, "--limit", "1", "--json"],
    ))
    .0;
    assert_eq!(page["query_id"], "timeline.clips");
    assert_eq!(page["timeline_clip_page_v2"]["total_count"], 2);
    assert_eq!(
        page["timeline_clip_page_v2"]["items"][0]["clip_id"],
        supplied_clip_id
    );
    assert_eq!(
        page["timeline_clip_page_v2"]["items"][0]["timeline_start"]["numerator"],
        3004
    );
    assert_eq!(
        page["timeline_clip_page_v2"]["items"][0]["timeline_start"]["denominator"],
        1001
    );
    assert_eq!(
        page["timeline_clip_page_v2"]["items"][0]["content"]["source_range"]["start"]["numerator"],
        1
    );
    assert_eq!(
        page["timeline_clip_page_v2"]["items"][0]["content"]["source_range"]["duration"]["denominator"],
        2
    );
    assert_eq!(page["timeline_clip_page_v2"]["next_offset"], 1);

    let saved_bytes: Value =
        serde_json::from_str(&or_core::project_json_text(&project_path).unwrap()).unwrap();
    assert_eq!(
        saved_bytes["schema_version"],
        CURRENT_PROJECT_SCHEMA_VERSION
    );
    let saved = load_project_file(&project_path).unwrap();
    assert_eq!(saved.revision(), ProjectRevision::new(6));
    assert_eq!(saved.timeline().tracks()[0].clips().len(), 2);
    assert_eq!(
        saved.timeline().tracks()[0].clips()[0].id().to_string(),
        supplied_clip_id
    );
    assert_eq!(
        saved.timeline().tracks()[0].clips()[1].id().to_string(),
        generated_clip_id
    );

    let invalid_ids = cli(path_args(
        &["timeline", "add-track"],
        "--project",
        &project_path,
        &[
            "--kind",
            "audio",
            "--id",
            "AAAAAAAA-AAAA-4AAA-8AAA-AAAAAAAAAAAA",
            "--json",
        ],
    ));
    assert_eq!(invalid_ids.status.code(), Some(2));
    let invalid_ids: Value = serde_json::from_slice(&invalid_ids.stdout).unwrap();
    assert_eq!(invalid_ids["error"]["code"], "INVALID_ARGUMENTS");
    let invalid_clip_id = cli(path_args(
        &["timeline", "insert-clip"],
        "--project",
        &project_path,
        &[
            "--track",
            track_id,
            "--media",
            &media_id,
            "--at",
            "8/1",
            "--source-start",
            "0/1",
            "--duration",
            "1/2",
            "--id",
            "33333333-3333-4333-8333-33333333333A",
            "--json",
        ],
    ));
    assert_eq!(invalid_clip_id.status.code(), Some(2));
    let invalid_clip_id: Value = serde_json::from_slice(&invalid_clip_id.stdout).unwrap();
    assert_eq!(invalid_clip_id["error"]["code"], "INVALID_ARGUMENTS");
    assert_eq!(
        load_project_file(&project_path).unwrap().revision(),
        ProjectRevision::new(6)
    );

    for clip_id in [supplied_clip_id, generated_clip_id] {
        let deleted = json_success(path_args(
            &["timeline", "delete-clip"],
            "--project",
            &project_path,
            &["--clip", clip_id, "--json"],
        ))
        .0;
        assert_eq!(deleted["command"]["command_id"], "timeline.clip.delete");
    }
    for track_id in [track_id, generated_track_id] {
        let removed = json_success(path_args(
            &["timeline", "remove-track"],
            "--project",
            &project_path,
            &["--track", track_id, "--json"],
        ))
        .0;
        assert_eq!(removed["command"]["command_id"], "timeline.track.remove");
    }
    let empty_after_delete = json_success(path_args(
        &["timeline", "tracks"],
        "--project",
        &project_path,
        &["--json"],
    ))
    .0;
    assert_eq!(
        empty_after_delete["timeline_tracks_v2"],
        serde_json::json!([])
    );
    assert_eq!(
        load_project_file(&project_path).unwrap().revision(),
        ProjectRevision::new(10)
    );
}

#[test]
fn headless_typed_timeline_cli_persists_text_captions_and_track_state() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    create_project(&project_path, "Typed timeline");
    let text_track = "22222222-2222-4222-8222-222222222222";
    let caption_track = "33333333-3333-4333-8333-333333333333";

    for (kind, track_id) in [("text", text_track), ("caption", caption_track)] {
        let result = json_success(path_args(
            &["timeline", "add-track"],
            "--project",
            &project_path,
            &["--kind", kind, "--id", track_id, "--json"],
        ))
        .0;
        assert_eq!(result["command"]["schema_version"], 2);
    }

    let title = json_success(path_args(
        &["timeline", "insert-text"],
        "--project",
        &project_path,
        &[
            "--track",
            text_track,
            "--at",
            "1/3",
            "--duration",
            "7/3",
            "--text",
            "A title",
            "--id",
            "44444444-4444-4444-8444-444444444444",
            "--json",
        ],
    ))
    .0;
    assert_eq!(
        title["command"]["command_id"],
        "timeline.clip.insert_content"
    );
    assert_eq!(title["command"]["after_revision"], 3);

    let caption = json_success(path_args(
        &["timeline", "insert-caption"],
        "--project",
        &project_path,
        &[
            "--track",
            caption_track,
            "--at",
            "3/2",
            "--duration",
            "1/2",
            "--text",
            "One cue",
            "--json",
        ],
    ))
    .0;
    let caption_id = caption["clip_id"].as_str().unwrap();
    assert!(caption_id.parse::<ClipId>().is_ok());

    let changed_state = json_success(path_args(
        &["timeline", "set-track-state"],
        "--project",
        &project_path,
        &[
            "--track",
            text_track,
            "--locked",
            "false",
            "--visible",
            "false",
            "--muted",
            "false",
            "--solo",
            "true",
            "--json",
        ],
    ))
    .0;
    assert_eq!(
        changed_state["command"]["command_id"],
        "timeline.track.set_state"
    );

    let clips = json_success(path_args(
        &["timeline", "clips"],
        "--project",
        &project_path,
        &["--track", text_track, "--json"],
    ))
    .0;
    let text_clip = &clips["timeline_clip_page_v2"]["items"][0];
    assert_eq!(text_clip["content"]["type"], "text");
    assert_eq!(text_clip["content"]["text"], "A title");
    assert!(text_clip["content"].get("media_id").is_none());
    assert!(text_clip["content"].get("source_range").is_none());
    assert_eq!(text_clip["timeline_start"]["numerator"], 1);
    assert_eq!(text_clip["timeline_start"]["denominator"], 3);
    assert_eq!(text_clip["timeline_duration"]["numerator"], 7);
    assert_eq!(text_clip["timeline_duration"]["denominator"], 3);

    let project = load_project_file(&project_path).unwrap();
    assert_eq!(project.timeline().tracks()[0].kind(), TrackKind::Text);
    assert_eq!(project.timeline().tracks()[1].kind(), TrackKind::Caption);
    assert!(project.timeline().tracks()[0].state().solo());
    assert!(!project.timeline().tracks()[0].state().visible());
    assert_eq!(project.timeline().tracks()[1].clips().len(), 1);
    assert_eq!(
        project.timeline().tracks()[1].clips()[0].content().text(),
        Some("One cue")
    );
    assert_eq!(project.timeline().tracks()[1].clips()[0].media_id(), None);
    assert_eq!(
        project.timeline().tracks()[1].clips()[0].source_range(),
        None
    );
}

#[test]
fn timeline_cli_rational_parser_rejects_rounded_or_malformed_times() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    create_project(&project_path, "Timeline rational CLI");
    let source = directory.media_path("cli sample café.mkv");
    let probe_stub = directory.probe_stub();
    let mut add_media_args = path_args(&["media", "add"], "--project", &project_path, &[]);
    add_media_args.extend(words(&["--source"]));
    add_media_args.push(source.as_os_str().to_owned());
    add_media_args.push("--json".into());
    let (media, _) = json_success_with_probe(add_media_args, &probe_stub);
    let media_id = media["media"]["id"].as_str().unwrap().to_owned();
    let track_id = "22222222-2222-4222-8222-222222222222";
    json_success(path_args(
        &["timeline", "add-track"],
        "--project",
        &project_path,
        &["--kind", "video", "--id", track_id, "--json"],
    ));
    let accepted = json_success(path_args(
        &["timeline", "insert-clip"],
        "--project",
        &project_path,
        &[
            "--track",
            track_id,
            "--media",
            &media_id,
            "--at",
            "3003/1001",
            "--source-start",
            "0/1",
            "--duration",
            "1/2",
            "--id",
            "33333333-3333-4333-8333-333333333333",
            "--json",
        ],
    ))
    .0;
    assert_eq!(accepted["command"]["changed"], true);
    let accepted_page = json_success(path_args(
        &["timeline", "clips"],
        "--project",
        &project_path,
        &["--track", track_id, "--json"],
    ))
    .0;
    assert_eq!(
        accepted_page["timeline_clip_page_v2"]["items"][0]["timeline_start"]["numerator"],
        3
    );
    assert_eq!(
        accepted_page["timeline_clip_page_v2"]["items"][0]["timeline_start"]["denominator"],
        1
    );
    let revision_before = load_project_file(&project_path).unwrap().revision();

    // Exact decimal seconds are accepted by the parser (1.5 is 3/2); the
    // malformed forms below are what must be refused without touching the file.
    for value in [
        "1/0",
        "abc",
        "1/",
        "/1",
        "9223372036854775808/1",
        "0/4294967296",
    ] {
        let output = cli(path_args(
            &["timeline", "insert-clip"],
            "--project",
            &project_path,
            &[
                "--track",
                track_id,
                "--media",
                &media_id,
                "--at",
                value,
                "--source-start",
                "0/1",
                "--duration",
                "1/2",
                "--json",
            ],
        ));
        assert_eq!(output.status.code(), Some(2), "value {value}");
        let error: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(error["error"]["code"], "INVALID_ARGUMENTS", "value {value}");
        assert_eq!(
            load_project_file(&project_path).unwrap().revision(),
            revision_before
        );
    }
}

#[test]
fn headless_advanced_timeline_cli_uses_absolute_times_and_saves_the_current_schema() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    create_project(&project_path, "Advanced timeline CLI");
    let source = directory.media_path("cli sample café.mkv");
    let probe_stub = directory.probe_stub();
    let mut add_media_args = path_args(&["media", "add"], "--project", &project_path, &[]);
    add_media_args.extend(words(&["--source"]));
    add_media_args.push(source.as_os_str().to_owned());
    add_media_args.push("--json".into());
    let (media, _) = json_success_with_probe(add_media_args, &probe_stub);
    let media_id = media["media"]["id"].as_str().unwrap().to_owned();
    let track_id = "22222222-2222-4222-8222-222222222222";
    let clip_id = "33333333-3333-4333-8333-333333333333";
    json_success(path_args(
        &["timeline", "add-track"],
        "--project",
        &project_path,
        &["--kind", "video", "--id", track_id, "--json"],
    ));
    json_success(path_args(
        &["timeline", "insert-clip"],
        "--project",
        &project_path,
        &[
            "--track",
            track_id,
            "--media",
            &media_id,
            "--at",
            "0/1",
            "--source-start",
            "0/1",
            "--duration",
            "1/1",
            "--id",
            clip_id,
            "--json",
        ],
    ));
    let second_clip_id = "55555555-5555-4555-8555-555555555555";
    json_success(path_args(
        &["timeline", "insert-clip"],
        "--project",
        &project_path,
        &[
            "--track",
            track_id,
            "--media",
            &media_id,
            "--at",
            "3/1",
            "--source-start",
            "1/1",
            "--duration",
            "1/2",
            "--id",
            second_clip_id,
            "--json",
        ],
    ));

    let trimmed = json_success(path_args(
        &["timeline", "trim-clip"],
        "--project",
        &project_path,
        &["--clip", clip_id, "--edge", "end", "--to", "3/4", "--json"],
    ))
    .0;
    assert_eq!(trimmed["command"]["command_id"], "timeline.clip.trim");
    assert_eq!(trimmed["command"]["after_revision"], 5);

    let split = json_success(path_args(
        &["timeline", "split-clip"],
        "--project",
        &project_path,
        &["--clip", clip_id, "--at", "1/2", "--json"],
    ))
    .0;
    let generated_right_id = split["clip_id"].as_str().unwrap();
    assert!(generated_right_id.parse::<ClipId>().is_ok());
    assert_eq!(split["command"]["command_id"], "timeline.clip.split");
    assert_eq!(split["command"]["after_revision"], 6);

    let ripple = json_success(path_args(
        &["timeline", "ripple-delete-clip"],
        "--project",
        &project_path,
        &["--clip", generated_right_id, "--json"],
    ))
    .0;
    assert_eq!(
        ripple["command"]["command_id"],
        "timeline.clip.ripple_delete"
    );
    assert_eq!(ripple["command"]["after_revision"], 7);

    let no_op = json_success(path_args(
        &["timeline", "trim-clip"],
        "--project",
        &project_path,
        &["--clip", clip_id, "--edge", "end", "--to", "1/2", "--json"],
    ))
    .0;
    assert_eq!(no_op["command"]["changed"], false);
    assert_eq!(no_op["command"]["after_revision"], 7);

    let clips = json_success(path_args(
        &["timeline", "clips"],
        "--project",
        &project_path,
        &["--track", track_id, "--json"],
    ))
    .0;
    assert_eq!(clips["timeline_clip_page_v2"]["total_count"], 2);
    assert_eq!(
        clips["timeline_clip_page_v2"]["items"][0]["clip_id"],
        clip_id
    );
    assert_eq!(
        clips["timeline_clip_page_v2"]["items"][0]["content"]["source_range"]["duration"]["numerator"],
        1
    );
    assert_eq!(
        clips["timeline_clip_page_v2"]["items"][1]["clip_id"],
        second_clip_id
    );
    assert_eq!(
        clips["timeline_clip_page_v2"]["items"][1]["timeline_start"]["numerator"],
        11
    );
    assert_eq!(
        clips["timeline_clip_page_v2"]["items"][1]["timeline_start"]["denominator"],
        4
    );
    assert_eq!(
        load_project_file(&project_path).unwrap().revision(),
        ProjectRevision::new(7)
    );
    assert_eq!(
        serde_json::from_str::<Value>(&or_core::project_json_text(&project_path).unwrap()).unwrap()
            ["schema_version"],
        CURRENT_PROJECT_SCHEMA_VERSION
    );
}

#[test]
fn sequence_settings_cli_uses_the_shared_command_and_query_paths() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    create_project(&project_path, "Sequence settings CLI");

    let initial = json_success(path_args(
        &["timeline", "settings"],
        "--project",
        &project_path,
        &["--json"],
    ))
    .0;
    assert_eq!(initial["query_id"], "timeline.sequence.settings");
    assert!(initial["timeline_sequence_settings"]["sequence_frame_rate"].is_null());

    let set = json_success(path_args(
        &["timeline", "set-frame-rate"],
        "--project",
        &project_path,
        &["--rate", "30000/1001", "--json"],
    ))
    .0;
    assert_eq!(
        set["command"]["command_id"],
        "timeline.sequence.set_frame_rate"
    );
    assert_eq!(set["command"]["after_revision"], 1);
    let settings = json_success(path_args(
        &["timeline", "settings"],
        "--project",
        &project_path,
        &["--json"],
    ))
    .0;
    assert_eq!(
        settings["timeline_sequence_settings"]["sequence_frame_rate"],
        serde_json::json!({"numerator": 30_000, "denominator": 1_001})
    );
    let no_op = json_success(path_args(
        &["timeline", "set-frame-rate"],
        "--project",
        &project_path,
        &["--rate", "30000/1001", "--json"],
    ))
    .0;
    assert_eq!(no_op["command"]["changed"], false);
    assert_eq!(no_op["command"]["after_revision"], 1);

    for value in ["24", "0/1", "24/0", "not-a-rate", "24/1/2"] {
        let invalid = cli(path_args(
            &["timeline", "set-frame-rate"],
            "--project",
            &project_path,
            &["--rate", value, "--json"],
        ));
        assert_eq!(invalid.status.code(), Some(2), "rate {value}");
        assert_eq!(
            load_project_file(&project_path).unwrap().revision(),
            ProjectRevision::new(1),
            "rate {value} must not mutate the project"
        );
    }

    let cleared = json_success(path_args(
        &["timeline", "clear-frame-rate"],
        "--project",
        &project_path,
        &["--json"],
    ))
    .0;
    assert_eq!(cleared["command"]["changed"], true);
    assert_eq!(cleared["command"]["after_revision"], 2);
    let cleared_again = json_success(path_args(
        &["timeline", "clear-frame-rate"],
        "--project",
        &project_path,
        &["--json"],
    ))
    .0;
    assert_eq!(cleared_again["command"]["changed"], false);
    assert_eq!(cleared_again["command"]["after_revision"], 2);

    let host =
        LiveProjectHost::start(ProjectFileSession::open(&project_path).unwrap(), None).unwrap();
    let descriptor = host.descriptor_path().unwrap();
    let attached = json_success(attach_args(
        &["timeline", "set-frame-rate"],
        &descriptor,
        &["--rate", "24/1", "--json"],
    ))
    .0;
    assert_eq!(attached["command"]["after_revision"], 3);
    assert!(host.is_dirty().unwrap());
    let attached_settings = json_success(attach_args(
        &["timeline", "settings"],
        &descriptor,
        &["--json"],
    ))
    .0;
    assert_eq!(
        attached_settings["timeline_sequence_settings"]["sequence_frame_rate"],
        serde_json::json!({"numerator": 24, "denominator": 1})
    );
    json_success(attach_args(&["project", "save"], &descriptor, &["--json"]));
    host.shutdown(false).unwrap();
    let saved = load_project_file(&project_path).unwrap();
    assert_eq!(saved.revision(), ProjectRevision::new(3));
    assert_eq!(
        saved.timeline().sequence_frame_rate(),
        Some(or_core::RationalRate::new(24, 1).unwrap())
    );
}

/// The sequence shutter is a project setting like the frame rate: the same
/// command path, the same settings read, and a width past the bound refused
/// before it can reach the project.
#[test]
fn sequence_shutter_cli_uses_the_shared_command_and_query_paths() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    create_project(&project_path, "Sequence shutter CLI");

    let initial = json_success(path_args(
        &["timeline", "settings"],
        "--project",
        &project_path,
        &["--json"],
    ))
    .0;
    assert_eq!(
        initial["timeline_sequence_settings"]["shutter"],
        serde_json::json!({"fraction_basis_points": 0}),
        "a new project has not asked for a shutter"
    );

    let set = json_success(path_args(
        &["timeline", "set-shutter"],
        "--project",
        &project_path,
        &["--basis-points", "5000", "--json"],
    ))
    .0;
    assert_eq!(
        set["command"]["command_id"],
        "timeline.sequence.set_shutter"
    );
    assert_eq!(set["command"]["changed"], true);
    let settings = json_success(path_args(
        &["timeline", "settings"],
        "--project",
        &project_path,
        &["--json"],
    ))
    .0;
    assert_eq!(
        settings["timeline_sequence_settings"]["shutter"],
        serde_json::json!({"fraction_basis_points": 5000})
    );

    let no_op = json_success(path_args(
        &["timeline", "set-shutter"],
        "--project",
        &project_path,
        &["--basis-points", "5000", "--json"],
    ))
    .0;
    assert_eq!(no_op["command"]["changed"], false);

    // The printed settings say what the width MEANS, not only what it is: the
    // number a caller passed is in ten-thousandths of a frame and reads as
    // nothing without the angle beside it.
    let printed = cli(path_args(
        &["timeline", "settings"],
        "--project",
        &project_path,
        &[],
    ));
    assert!(printed.status.success());
    let printed = String::from_utf8_lossy(&printed.stdout).into_owned();
    assert!(
        printed.contains("180° shutter (6 samples per frame)"),
        "the settings text must name the shutter: {printed}"
    );

    for value in ["30001", "-1", "not-a-number", ""] {
        let invalid = cli(path_args(
            &["timeline", "set-shutter"],
            "--project",
            &project_path,
            &["--basis-points", value, "--json"],
        ));
        assert_eq!(invalid.status.code(), Some(2), "width {value}");
        assert_eq!(
            load_project_file(&project_path).unwrap().revision(),
            ProjectRevision::new(1),
            "width {value} must not mutate the project"
        );
    }
    let missing = cli(path_args(
        &["timeline", "set-shutter"],
        "--project",
        &project_path,
        &["--json"],
    ));
    assert_eq!(missing.status.code(), Some(2));
    let complaint = String::from_utf8_lossy(&missing.stdout).into_owned();
    assert!(
        complaint.contains("--basis-points"),
        "the refusal must name the flag: {complaint}"
    );

    // Closing the shutter is a value, not a separate verb: it is the same
    // setting at zero rather than an absence, so nothing has to special-case it.
    let closed = json_success(path_args(
        &["timeline", "set-shutter"],
        "--project",
        &project_path,
        &["--basis-points", "0", "--json"],
    ))
    .0;
    assert_eq!(closed["command"]["changed"], true);
    let project = load_project_file(&project_path).unwrap();
    assert!(project.timeline().shutter().is_closed());
}

#[test]
fn attached_advanced_timeline_cli_dispatches_shared_commands_until_explicit_save() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    create_project(&project_path, "Attached advanced timeline CLI");
    let host =
        LiveProjectHost::start(ProjectFileSession::open(&project_path).unwrap(), None).unwrap();
    let descriptor = host.descriptor_path().unwrap();
    let source = directory.media_path("cli sample café.mkv");
    let probe_stub = directory.probe_stub();
    let mut add_media_args = attach_args(&["media", "add"], &descriptor, &[]);
    add_media_args.extend(words(&["--source"]));
    add_media_args.push(source.as_os_str().to_owned());
    add_media_args.push("--json".into());
    let (media, _) = json_success_with_probe(add_media_args, &probe_stub);
    let media_id = media["media"]["id"].as_str().unwrap().to_owned();
    let track_id = "22222222-2222-4222-8222-222222222222";
    let clip_id = "33333333-3333-4333-8333-333333333333";
    let right_id = "55555555-5555-4555-8555-555555555555";
    json_success(attach_args(
        &["timeline", "add-track"],
        &descriptor,
        &["--kind", "video", "--id", track_id, "--json"],
    ));
    json_success(attach_args(
        &["timeline", "insert-clip"],
        &descriptor,
        &[
            "--track",
            track_id,
            "--media",
            &media_id,
            "--at",
            "0/1",
            "--source-start",
            "0/1",
            "--duration",
            "1/1",
            "--id",
            clip_id,
            "--json",
        ],
    ));
    let snap = json_success(attach_args(
        &["timeline", "snap"],
        &descriptor,
        &[
            "--clip",
            clip_id,
            "--operation",
            "trim-start",
            "--at",
            "0/1",
            "--json",
        ],
    ))
    .0;
    assert_eq!(snap["query_id"], "timeline.snap");
    assert_eq!(snap["timeline_snap"]["snapped"], true);
    assert_eq!(
        host.describe().unwrap().summary.project_revision,
        ProjectRevision::new(3)
    );
    // `--ripple` is a boolean flag: it must parse without a value.
    let trimmed = json_success(attach_args(
        &["timeline", "trim-clip"],
        &descriptor,
        &[
            "--clip", clip_id, "--edge", "end", "--to", "3/4", "--ripple", "--json",
        ],
    ))
    .0;
    assert_eq!(trimmed["command"]["after_revision"], 4);
    json_success(attach_args(
        &["timeline", "split-clip"],
        &descriptor,
        &["--clip", clip_id, "--at", "1/2", "--id", right_id, "--json"],
    ));
    let ripple = json_success(attach_args(
        &["timeline", "ripple-delete-clip"],
        &descriptor,
        &["--clip", right_id, "--json"],
    ))
    .0;
    assert_eq!(
        ripple["command"]["command_id"],
        "timeline.clip.ripple_delete"
    );
    assert!(host.is_dirty().unwrap());
    assert_eq!(
        load_project_file(&project_path).unwrap().revision(),
        ProjectRevision::INITIAL
    );
    let saved = json_success(attach_args(&["project", "save"], &descriptor, &["--json"])).0;
    assert_eq!(saved["project_revision"], 6);
    assert_eq!(
        load_project_file(&project_path).unwrap().revision(),
        ProjectRevision::new(6)
    );
    host.shutdown(false).unwrap();
}

#[test]
fn attached_timeline_cli_uses_the_shared_host_history_dirty_state_and_explicit_save() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    create_project(&project_path, "Attached timeline");
    let host =
        LiveProjectHost::start(ProjectFileSession::open(&project_path).unwrap(), None).unwrap();
    let descriptor = host.descriptor_path().unwrap();
    let events = host.subscribe_events().unwrap();
    let initial = host.describe().unwrap().summary;
    let source = directory.media_path("cli sample café.mkv");
    let probe_stub = directory.probe_stub();

    let mut add_media_args = attach_args(&["media", "add"], &descriptor, &[]);
    add_media_args.extend(words(&["--source"]));
    add_media_args.push(source.as_os_str().to_owned());
    add_media_args.push("--json".into());
    let (media, _) = json_success_with_probe(add_media_args, &probe_stub);
    let media_id = media["media"]["id"].as_str().unwrap().to_owned();
    assert_eq!(media["command"]["after_revision"], 1);
    assert!(host.is_dirty().unwrap());
    assert_eq!(
        events.recv().unwrap().kind,
        ProjectHostEventKind::ProjectChanged
    );
    assert!(
        load_project_file(&project_path)
            .unwrap()
            .media_items()
            .is_empty()
    );

    let track_id = "22222222-2222-4222-8222-222222222222";
    let added_track = json_success(attach_args(
        &["timeline", "add-track"],
        &descriptor,
        &["--kind", "video", "--id", track_id, "--json"],
    ))
    .0;
    assert_eq!(added_track["command"]["after_revision"], 2);
    assert_eq!(
        events.recv().unwrap().kind,
        ProjectHostEventKind::ProjectChanged
    );

    let inserted = json_success(attach_args(
        &["timeline", "insert-clip"],
        &descriptor,
        &[
            "--track",
            track_id,
            "--media",
            &media_id,
            "--at",
            "0/1",
            "--source-start",
            "1/2",
            "--duration",
            "1/2",
            "--json",
        ],
    ))
    .0;
    let clip_id = inserted["clip_id"].as_str().unwrap();
    assert!(clip_id.parse::<ClipId>().is_ok());
    assert_eq!(inserted["command"]["after_revision"], 3);
    assert_eq!(
        events.recv().unwrap().kind,
        ProjectHostEventKind::ProjectChanged
    );

    let tracks = json_success(attach_args(
        &["timeline", "tracks"],
        &descriptor,
        &["--json"],
    ))
    .0;
    assert_eq!(
        tracks["project_instance_id"],
        initial.project_instance_id.to_string()
    );
    assert_eq!(tracks["project_revision"], 3);
    assert_eq!(tracks["timeline_tracks_v2"][0]["track_id"], track_id);
    let clips = json_success(attach_args(
        &["timeline", "clips"],
        &descriptor,
        &["--track", track_id, "--json"],
    ))
    .0;
    assert_eq!(
        clips["timeline_clip_page_v2"]["items"][0]["clip_id"],
        clip_id
    );

    let moved = json_success(attach_args(
        &["timeline", "move-clip"],
        &descriptor,
        &[
            "--clip", clip_id, "--track", track_id, "--at", "2/1", "--json",
        ],
    ))
    .0;
    assert_eq!(moved["command"]["command_id"], "timeline.clip.move");
    assert_eq!(moved["command"]["after_revision"], 4);
    assert_eq!(
        events.recv().unwrap().kind,
        ProjectHostEventKind::ProjectChanged
    );

    let deleted = json_success(attach_args(
        &["timeline", "delete-clip"],
        &descriptor,
        &["--clip", clip_id, "--json"],
    ))
    .0;
    assert_eq!(deleted["command"]["command_id"], "timeline.clip.delete");
    assert_eq!(deleted["command"]["after_revision"], 5);
    assert_eq!(
        events.recv().unwrap().kind,
        ProjectHostEventKind::ProjectChanged
    );

    let undone = json_success(attach_args(&["history", "undo"], &descriptor, &["--json"])).0;
    assert_eq!(undone["after_revision"], 6);
    assert_eq!(
        events.recv().unwrap().kind,
        ProjectHostEventKind::ProjectChanged
    );
    let after_undo = json_success(attach_args(
        &["timeline", "clips"],
        &descriptor,
        &["--track", track_id, "--json"],
    ))
    .0;
    assert_eq!(
        after_undo["timeline_clip_page_v2"]["items"][0]["timeline_start"]["numerator"],
        2
    );
    let undo_move = json_success(attach_args(&["history", "undo"], &descriptor, &["--json"])).0;
    assert_eq!(undo_move["after_revision"], 7);
    assert_eq!(
        events.recv().unwrap().kind,
        ProjectHostEventKind::ProjectChanged
    );
    let back_at_start = json_success(attach_args(
        &["timeline", "clips"],
        &descriptor,
        &["--track", track_id, "--json"],
    ))
    .0;
    assert_eq!(
        back_at_start["timeline_clip_page_v2"]["items"][0]["timeline_start"]["numerator"],
        0
    );
    let redone = json_success(attach_args(&["history", "redo"], &descriptor, &["--json"])).0;
    assert_eq!(redone["after_revision"], 8);
    assert_eq!(
        events.recv().unwrap().kind,
        ProjectHostEventKind::ProjectChanged
    );
    let deleted_again = json_success(attach_args(
        &["timeline", "delete-clip"],
        &descriptor,
        &["--clip", clip_id, "--json"],
    ))
    .0;
    assert_eq!(deleted_again["command"]["after_revision"], 9);
    assert_eq!(
        events.recv().unwrap().kind,
        ProjectHostEventKind::ProjectChanged
    );
    let removed_track = json_success(attach_args(
        &["timeline", "remove-track"],
        &descriptor,
        &["--track", track_id, "--json"],
    ))
    .0;
    assert_eq!(removed_track["command"]["after_revision"], 10);
    assert_eq!(
        events.recv().unwrap().kind,
        ProjectHostEventKind::ProjectChanged
    );
    let tracks_after_remove = json_success(attach_args(
        &["timeline", "tracks"],
        &descriptor,
        &["--json"],
    ))
    .0;
    assert_eq!(
        tracks_after_remove["timeline_tracks_v2"],
        serde_json::json!([])
    );
    assert!(host.is_dirty().unwrap());
    assert_eq!(
        load_project_file(&project_path).unwrap().revision(),
        ProjectRevision::INITIAL
    );

    let saved = json_success(attach_args(&["project", "save"], &descriptor, &["--json"])).0;
    assert_eq!(saved["project_revision"], 10);
    assert_eq!(
        events.recv().unwrap().kind,
        ProjectHostEventKind::ProjectSaved
    );
    assert!(!host.is_dirty().unwrap());
    let persisted = load_project_file(&project_path).unwrap();
    assert_eq!(persisted.revision(), ProjectRevision::new(10));
    assert!(persisted.timeline().tracks().is_empty());
    assert_eq!(persisted.media_items()[0].id().to_string(), media_id);
    assert_eq!(
        host.describe().unwrap().summary.project_instance_id,
        initial.project_instance_id
    );
    host.shutdown(false).unwrap();
}

#[test]
fn motion_validate_and_inspect_read_a_scene_without_a_project() {
    let directory = TestDirectory::new();
    let scene = directory.motion_scene_path("explain.ormotion.json", None);

    let validated = cli([
        OsString::from("motion"),
        OsString::from("validate"),
        OsString::from("--file"),
        scene.clone().into_os_string(),
    ]);
    assert!(validated.status.success(), "{validated:?}");
    assert_eq!(
        String::from_utf8_lossy(&validated.stdout).trim(),
        "Explain the parser is a valid MotionScene"
    );

    let inspected = cli([
        OsString::from("motion"),
        OsString::from("inspect"),
        OsString::from("--file"),
        scene.into_os_string(),
        OsString::from("--json"),
    ]);
    assert!(inspected.status.success(), "{inspected:?}");
    let value: Value = serde_json::from_slice(&inspected.stdout).unwrap();
    assert_eq!(value["node_count"], 1);
    assert_eq!(value["duration_milliseconds"], 6000);
    assert_eq!(value["canvas_width"], 1920);
    assert_eq!(value["validation"]["ok"], true);
}

#[test]
fn motion_validate_refuses_a_scene_that_carries_an_unknown_field() {
    // The format is data, not a program: a field this version does not implement is
    // refused rather than ignored, so a scene cannot smuggle behaviour in.
    let directory = TestDirectory::new();
    let scene = directory.motion_scene_path(
        "scripted.ormotion.json",
        Some(("script", Value::String("while (true) {}".to_owned()))),
    );

    let output = cli([
        OsString::from("motion"),
        OsString::from("validate"),
        OsString::from("--file"),
        scene.into_os_string(),
        OsString::from("--json"),
    ]);
    assert_eq!(output.status.code(), Some(4), "{output:?}");
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["error"]["code"], "MOTION_INVALID_JSON");
    assert_eq!(value["error"]["category"], "motion_scene");
}

#[test]
fn motion_evaluate_resolves_animated_properties_at_an_exact_time() {
    let directory = TestDirectory::new();
    let scene = directory.motion_scene_path("animated.ormotion.json", None);
    // Give the text node an opacity track of its own so the resolved value is
    // distinguishable from its authored one.
    let mut value: Value = serde_json::from_slice(&fs::read(&scene).unwrap()).unwrap();
    value["animations"] = serde_json::json!([
        {
            "node_id": "code",
            "property": "opacity",
            "keyframes": [
                {"at": {"numerator": 0, "denominator": 1}, "value": 0.0},
                {"at": {"numerator": 1, "denominator": 1}, "value": 1.0},
            ],
            "easing": "ease_out",
        },
    ]);
    fs::write(&scene, serde_json::to_vec_pretty(&value).unwrap()).unwrap();

    let output = cli([
        OsString::from("motion"),
        OsString::from("evaluate"),
        OsString::from("--file"),
        scene.clone().into_os_string(),
        OsString::from("--at"),
        OsString::from("1/2"),
        OsString::from("--json"),
    ]);
    assert!(output.status.success(), "{output:?}");
    let frame: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(frame["instructions"][0]["node_id"], "code");
    // ease_out(0.5) is 0.75, and the track runs 0 -> 1.
    let opacity = frame["instructions"][0]["opacity"].as_f64().unwrap();
    assert!((opacity - 0.75).abs() < 1e-9, "{opacity}");

    // The half-open interval is enforced: the duration itself is out of range.
    let out_of_range = cli([
        OsString::from("motion"),
        OsString::from("evaluate"),
        OsString::from("--file"),
        scene.into_os_string(),
        OsString::from("--at"),
        OsString::from("6/1"),
        OsString::from("--json"),
    ]);
    assert_eq!(out_of_range.status.code(), Some(4), "{out_of_range:?}");
    let error: Value = serde_json::from_slice(&out_of_range.stdout).unwrap();
    assert_eq!(error["error"]["code"], "MOTION_TIME_OUT_OF_RANGE");
}

#[test]
fn motion_from_code_builds_a_highlighted_scene_from_a_sample() {
    let directory = TestDirectory::new();
    let source = directory.0.join("sample.rs");
    fs::write(
        &source,
        "// a comment\nfn main() {\n    let total = 41 + 1;\n    println!(\"total\", total);\n}\n",
    )
    .unwrap();
    let scene = directory.0.join("sample.ormotion.json");

    let output = cli([
        OsString::from("motion"),
        OsString::from("from-code"),
        OsString::from("--source"),
        source.clone().into_os_string(),
        OsString::from("--output"),
        scene.clone().into_os_string(),
        OsString::from("--title"),
        OsString::from("main.rs"),
        OsString::from("--json"),
    ]);
    assert!(output.status.success(), "{output:?}");
    let summary: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(summary["language"], "rust");
    assert_eq!(summary["validation_ok"], true);
    // Background, title and the progressive reveal steps for five source lines.
    assert_eq!(summary["node_count"], 35);

    // The scene it wrote validates through the ordinary validator, and it is the same
    // file a hand-authored scene would be.
    let validated = cli([
        OsString::from("motion"),
        OsString::from("validate"),
        OsString::from("--file"),
        scene.clone().into_os_string(),
        OsString::from("--json"),
    ]);
    assert!(validated.status.success(), "{validated:?}");
    let validation: Value = serde_json::from_slice(&validated.stdout).unwrap();
    assert_eq!(validation["ok"], true);

    // The highlighted line carries spans in the theme's colours.
    let written: Value = serde_json::from_slice(&fs::read(&scene).unwrap()).unwrap();
    let nodes = written["nodes"].as_array().unwrap();
    let line = nodes
        .iter()
        .find(|node| node["text"] == "    let total = 41 + 1;")
        .expect("the sample's line is in the scene");
    let spans = line["spans"].as_array().unwrap();
    assert!(!spans.is_empty());
    let text = line["text"].as_str().unwrap();
    for span in spans {
        let start = span["start"].as_u64().unwrap() as usize;
        let end = span["end"].as_u64().unwrap() as usize;
        assert!(start < end && end <= text.len());
        assert!(text.is_char_boundary(start) && text.is_char_boundary(end));
    }
}

/// An SVG a logo might be: one filled square and one circle, at their own size.
const LOGO_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="60">
  <rect x="4" y="4" width="50" height="52" fill="#204080"/>
  <circle cx="90" cy="30" r="26" fill="#e0a020"/>
</svg>"##;

/// A folder of frames becomes a SEQUENCE asset, which is the shape a companion produces.
///
/// The terminal had no way to say "this is a folder of frames": `import` took a single
/// picture and the window had the sequence door. The two differ only in what the source IS,
/// so `--frames N` turns the same verb into the sequence import.
/// An instantiated scene renders WITHOUT anyone copying its pictures first.
///
/// `instantiate` names its pictures relative to the scene, and the library's copies live
/// under the library root — so writing the scene alone produced a document that could not
/// render anywhere but inside the library, and `motion render` on it answered
/// `MOTION_IMAGE_MISSING_ASSET` for a picture the person could see.
/// `asset insert` stages its pictures in a temp folder and leaves nothing behind.
///
/// The folder must OUTLIVE the call that writes it — the command that follows reads the
/// scene out of it — so it cannot be a plain path that a caller remembers to delete. Before
/// the guard, every insert left `or-motion-asset-insert-<uuid>` in the temp directory with
/// a FRESH UUID each time: a leak that grows with use and never collides.
/// How many `or-scratch-motion-asset-insert-*` folders exist right now.
fn staged_folder_count() -> usize {
    let temp = std::env::temp_dir();
    let Ok(entries) = std::fs::read_dir(&temp) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("or-scratch-motion-asset-insert-")
        })
        .count()
}

#[test]
fn an_instantiated_scene_carries_the_pictures_it_names() {
    let directory = TestDirectory::new();
    let frames = directory.0.join("frames");
    std::fs::create_dir_all(&frames).unwrap();
    // A REAL PNG: `motion render` decodes what it is handed, so a file that only begins
    // with the signature is refused as MOTION_IMAGE_INVALID_PNG. The import door checks the
    // signature alone, which is why the shallow fixture passed there and failed here.
    for index in 0..2_u32 {
        let pixels = vec![40 * index as u8; 8 * 8 * 4];
        let bytes = or_render::encode_png(8, 8, &pixels).expect("a PNG is encoded");
        std::fs::write(frames.join(format!("frame-{index:04}.png")), bytes).unwrap();
    }
    let library = directory.0.join("lib");
    let (imported, _) = json_success(motion_asset_args(
        &["motion", "asset", "import"],
        &[("--library", &library), ("--source", &frames)],
        &[
            "--name",
            "Shot",
            "--frames",
            "2",
            "--width",
            "8",
            "--height",
            "8",
            "--seconds",
            "1",
            "--json",
        ],
    ));
    let asset_id = imported["motion_asset"]["asset_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let scene = directory.0.join("out").join("shot.ormotion.json");
    std::fs::create_dir_all(scene.parent().unwrap()).unwrap();
    json_success(motion_asset_args(
        &["motion", "asset", "instantiate"],
        &[("--library", &library), ("--output", &scene)],
        &["--id", &asset_id, "--json"],
    ));
    // The folder the scene points at is beside the scene, not inside the library.
    let staged = scene.parent().unwrap().join("0");
    assert!(
        staged.join("frame-0000.png").is_file(),
        "the first frame was staged beside the scene"
    );
    assert!(
        staged.join("frame-0001.png").is_file(),
        "the second frame was staged beside the scene"
    );
    // And a render of the written scene reaches the frames, which is the claim that the
    // scene is PORTABLE rather than merely well-formed.
    let first = directory.0.join("first.png");
    let (rendered, _) = json_success(motion_asset_args(
        &["motion", "render"],
        &[("--file", &scene), ("--output", &first)],
        &["--at", "0/1", "--json"],
    ));
    assert!(rendered["output"].is_string());
}

#[test]
fn motion_asset_import_takes_a_folder_of_frames_as_a_sequence() {
    let directory = TestDirectory::new();
    let frames = directory.0.join("frames");
    std::fs::create_dir_all(&frames).unwrap();
    for index in 0..3_u32 {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.extend_from_slice(&[40 * index as u8, 60, 200]);
        std::fs::write(frames.join(format!("frame-{index:04}.png")), bytes).unwrap();
    }
    let library = directory.0.join("lib");
    let (imported, _) = json_success(motion_asset_args(
        &["motion", "asset", "import"],
        &[("--library", &library), ("--source", &frames)],
        &[
            "--name",
            "Shot",
            "--frames",
            "3",
            "--width",
            "8",
            "--height",
            "8",
            "--seconds",
            "1",
            "--json",
        ],
    ));
    assert_eq!(imported["frames"], 3);
    assert_eq!(
        imported["motion_asset"]["kind"], "sequence",
        "an imported animation is a sequence, not a still"
    );
    let staged = fs::read_dir(library.join("sequences")).unwrap().count();
    assert_eq!(staged, 1, "one sequence folder was written");
}

#[test]
fn motion_from_svg_writes_a_scene_of_editable_geometry() {
    let directory = TestDirectory::new();
    let source = directory.0.join("logo.svg");
    fs::write(&source, LOGO_SVG).unwrap();
    let scene = directory.0.join("logo.ormotion.json");

    let output = cli([
        OsString::from("motion"),
        OsString::from("from-svg"),
        OsString::from("--source"),
        source.clone().into_os_string(),
        OsString::from("--output"),
        scene.clone().into_os_string(),
        OsString::from("--duration-ms"),
        OsString::from("4000"),
        OsString::from("--json"),
    ]);
    assert!(output.status.success(), "{output:?}");
    let summary: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(summary["node_count"], 2);
    assert_eq!(summary["width"], 120);
    assert_eq!(summary["height"], 60);
    assert_eq!(summary["duration_milliseconds"], 4000);
    assert_eq!(summary["validation_ok"], true);
    assert_eq!(summary["dropped"].as_array().unwrap().len(), 0);

    // The written file is a scene a person can edit: path nodes carrying numbers,
    // not a rasterised picture of the artwork.
    let written: Value = serde_json::from_slice(&fs::read(&scene).unwrap()).unwrap();
    let nodes = written["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 2);
    for node in nodes {
        assert_eq!(node["kind"], "path");
        let segments = node["path"]["segments"].as_array().unwrap();
        assert!(segments.len() >= 2, "{node}");
        assert_eq!(segments[0]["op"], "move_to");
    }
    // The square kept its own colour and its own corners.
    let square = &nodes[0];
    assert_eq!(square["fill"]["red"], 0x20);
    assert_eq!(square["fill"]["green"], 0x40);
    assert_eq!(square["fill"]["blue"], 0x80);

    // And the ordinary validator accepts what was written, so this verb cannot
    // produce a file no other command will read.
    let validated = cli([
        OsString::from("motion"),
        OsString::from("validate"),
        OsString::from("--file"),
        scene.into_os_string(),
        OsString::from("--json"),
    ]);
    assert!(validated.status.success(), "{validated:?}");
    let validation: Value = serde_json::from_slice(&validated.stdout).unwrap();
    assert_eq!(validation["ok"], true);
}

#[test]
fn motion_from_svg_reports_what_it_could_not_keep() {
    let directory = TestDirectory::new();
    let source = directory.0.join("shadowed.svg");
    fs::write(
        &source,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40">
  <defs><filter id="drop"><feGaussianBlur stdDeviation="2"/></filter></defs>
  <rect width="40" height="40" fill="#101010" filter="url(#drop)"/>
</svg>"##,
    )
    .unwrap();
    let scene = directory.0.join("shadowed.ormotion.json");
    let output = cli([
        OsString::from("motion"),
        OsString::from("from-svg"),
        OsString::from("--source"),
        source.into_os_string(),
        OsString::from("--output"),
        scene.into_os_string(),
        OsString::from("--json"),
    ]);
    assert!(output.status.success(), "{output:?}");
    let summary: Value = serde_json::from_slice(&output.stdout).unwrap();
    // The shape is still editable; what is gone is the shading, and the answer says
    // so instead of leaving a person to notice it in the picture.
    assert_eq!(summary["node_count"], 1);
    let dropped = summary["dropped"].as_array().unwrap();
    assert!(
        dropped
            .iter()
            .any(|note| note.as_str().unwrap_or_default().contains("filter")),
        "{dropped:?}"
    );
}

#[test]
fn motion_from_svg_refuses_a_file_that_is_not_a_drawing() {
    let directory = TestDirectory::new();
    let source = directory.0.join("broken.svg");
    fs::write(&source, "<svg").unwrap();
    let output = cli([
        OsString::from("motion"),
        OsString::from("from-svg"),
        OsString::from("--source"),
        source.into_os_string(),
        OsString::from("--output"),
        directory.0.join("broken.ormotion.json").into_os_string(),
        OsString::from("--json"),
    ]);
    assert_eq!(output.status.code(), Some(4), "{output:?}");
    let error: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(error["error"]["code"], "MOTION_SVG_UNREADABLE");
}

#[test]
fn motion_from_svg_refuses_a_duration_that_is_not_a_duration() {
    let directory = TestDirectory::new();
    let source = directory.0.join("logo.svg");
    fs::write(&source, LOGO_SVG).unwrap();
    let output = cli([
        OsString::from("motion"),
        OsString::from("from-svg"),
        OsString::from("--source"),
        source.into_os_string(),
        OsString::from("--output"),
        directory.0.join("logo.ormotion.json").into_os_string(),
        OsString::from("--duration-ms"),
        OsString::from("0"),
        OsString::from("--json"),
    ]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
}

/// A Lottie a motion designer might export: one rounded card that rotates in, on a
/// curve, over a second and a half at 30 fps.
const BADGE_LOTTIE: &str = r##"{
  "v": "5.7.1", "fr": 30, "ip": 0, "op": 45, "w": 640, "h": 360, "nm": "Badge",
  "layers": [
    {"ty": 4, "ind": 1, "nm": "Card", "ks": {
      "o": {"a": 0, "k": 100},
      "r": {"a": 1, "k": [
        {"t": 0, "s": [0], "e": [90], "o": {"x": [0.6], "y": [0]}, "i": {"x": [0.4], "y": [1]}},
        {"t": 45, "s": [90]}
      ]},
      "p": {"a": 0, "k": [320, 180, 0]},
      "a": {"a": 0, "k": [0, 0, 0]},
      "s": {"a": 0, "k": [100, 100, 100]}
    }, "shapes": [{"ty": "gr", "it": [
      {"ty": "rc", "s": {"a": 0, "k": [220, 220]}, "p": {"a": 0, "k": [0, 0]}, "r": {"a": 0, "k": 28}},
      {"ty": "fl", "c": {"a": 0, "k": [0.09, 0.09, 0.11, 1]}, "o": {"a": 0, "k": 100}},
      {"ty": "tr", "p": {"a": 0, "k": [0, 0]}, "a": {"a": 0, "k": [0, 0]},
       "s": {"a": 0, "k": [100, 100]}, "r": {"a": 0, "k": 0}, "o": {"a": 0, "k": 100}}
    ]}]}
  ]
}"##;

#[test]
fn motion_from_lottie_writes_a_scene_of_editable_shapes_and_tracks() {
    let directory = TestDirectory::new();
    let source = directory.0.join("badge.json");
    fs::write(&source, BADGE_LOTTIE).unwrap();
    let scene = directory.0.join("badge.ormotion.json");

    let output = cli([
        OsString::from("motion"),
        OsString::from("from-lottie"),
        OsString::from("--source"),
        source.into_os_string(),
        OsString::from("--output"),
        scene.clone().into_os_string(),
        OsString::from("--json"),
    ]);
    assert!(output.status.success(), "{output:?}");
    let summary: Value = serde_json::from_slice(&output.stdout).unwrap();
    // One card, one rotation track: the point is that the document became values a
    // person can edit rather than a rendered picture of itself.
    assert_eq!(summary["node_count"], 1);
    assert_eq!(summary["animation_count"], 1);
    assert_eq!(summary["width"], 640);
    assert_eq!(summary["height"], 360);
    // The length came from the document's own end frame (45 at 30 fps), not a guess.
    assert_eq!(summary["duration_milliseconds"], 1500);
    assert_eq!(summary["validation_ok"], true);

    let written: Value = serde_json::from_slice(&fs::read(&scene).unwrap()).unwrap();
    let node = &written["nodes"][0];
    assert_eq!(node["kind"], "rectangle");
    assert_eq!(node["size"]["width"], 220.0);
    assert_eq!(node["size"]["height"], 220.0);
    assert_eq!(node["corner_radius"], 28.0);

    let track = &written["animations"][0];
    assert_eq!(track["property"], "rotation");
    let keys = track["keyframes"].as_array().unwrap();
    assert_eq!(keys[0]["value"], 0.0);
    assert_eq!(keys[1]["value"], 90.0);
    // Times are milliseconds in a scene, whatever unit the document keyed in.
    assert_eq!(keys[1]["at"]["numerator"], 3);
    assert_eq!(keys[1]["at"]["denominator"], 2);

    let validated = cli([
        OsString::from("motion"),
        OsString::from("validate"),
        OsString::from("--file"),
        scene.into_os_string(),
        OsString::from("--json"),
    ]);
    assert!(validated.status.success(), "{validated:?}");
    let validation: Value = serde_json::from_slice(&validated.stdout).unwrap();
    assert_eq!(validation["ok"], true);
}

#[test]
fn motion_from_lottie_reports_what_it_could_not_keep() {
    let directory = TestDirectory::new();
    let source = directory.0.join("gradient.json");
    // A second shape shaded with a gradient beside the card that is still a solid: the
    // card survives as editable geometry and the shaded one is named as left behind.
    // A document where EVERYTHING is dropped is a different case — it is refused
    // rather than written empty — so this lane keeps one drawable shape.
    let document = BADGE_LOTTIE.replace(
        "\"shapes\": [",
        r#""shapes": [{"ty": "gr", "it": [
      {"ty": "el", "s": {"a": 0, "k": [40, 40]}, "p": {"a": 0, "k": [40, 40]}},
      {"ty": "gf", "o": {"a": 0, "k": 100}, "g": {"p": 2, "k": {"a": 0, "k": [0, 0, 1, 0.2, 0.2, 0.9, 1, 0.5, 0.5]}}},
      {"ty": "tr", "p": {"a": 0, "k": [0, 0]}, "a": {"a": 0, "k": [0, 0]},
       "s": {"a": 0, "k": [100, 100]}, "r": {"a": 0, "k": 0}, "o": {"a": 0, "k": 100}}
    ]}, "#,
    );
    assert!(document.contains("\"ty\": \"gf\""), "{document}");
    fs::write(&source, document).unwrap();
    let output = cli([
        OsString::from("motion"),
        OsString::from("from-lottie"),
        OsString::from("--source"),
        source.into_os_string(),
        OsString::from("--output"),
        directory.0.join("gradient.ormotion.json").into_os_string(),
        OsString::from("--json"),
    ]);
    assert!(output.status.success(), "{output:?}");
    let summary: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(summary["node_count"], 1);
    let dropped = summary["dropped"].as_array().unwrap();
    assert!(
        dropped
            .iter()
            .any(|note| note.as_str().unwrap_or_default().contains("gradient")),
        "{dropped:?}"
    );
}

#[test]
fn motion_from_lottie_refuses_a_file_that_is_not_one() {
    let directory = TestDirectory::new();
    let source = directory.0.join("broken.json");
    fs::write(&source, "{\"v\": \"5.7.1\"}").unwrap();
    let output = cli([
        OsString::from("motion"),
        OsString::from("from-lottie"),
        OsString::from("--source"),
        source.into_os_string(),
        OsString::from("--output"),
        directory.0.join("broken.ormotion.json").into_os_string(),
        OsString::from("--json"),
    ]);
    assert_eq!(output.status.code(), Some(4), "{output:?}");
    let error: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(error["error"]["code"], "MOTION_LOTTIE_UNREADABLE");
}

#[test]
fn motion_from_lottie_refuses_a_duration_that_is_not_a_duration() {
    let directory = TestDirectory::new();
    let source = directory.0.join("badge.json");
    fs::write(&source, BADGE_LOTTIE).unwrap();
    let output = cli([
        OsString::from("motion"),
        OsString::from("from-lottie"),
        OsString::from("--source"),
        source.into_os_string(),
        OsString::from("--output"),
        directory.0.join("badge.ormotion.json").into_os_string(),
        OsString::from("--duration-ms"),
        OsString::from("0"),
        OsString::from("--json"),
    ]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
}

#[test]
fn motion_from_code_refuses_a_sample_larger_than_it_draws() {
    let directory = TestDirectory::new();
    let source = directory.0.join("huge.rs");
    fs::write(&source, "let x = 1;\n".repeat(500)).unwrap();
    let output = cli([
        OsString::from("motion"),
        OsString::from("from-code"),
        OsString::from("--source"),
        source.into_os_string(),
        OsString::from("--output"),
        directory.0.join("huge.ormotion.json").into_os_string(),
        OsString::from("--json"),
    ]);
    assert_eq!(output.status.code(), Some(4), "{output:?}");
    let error: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(error["error"]["code"], "CODE_TOO_MANY_LINES");
    // Nothing was written: a refusal does not leave a partial scene behind.
    assert!(!directory.0.join("huge.ormotion.json").exists());
}

fn motion_asset_args(before: &[&str], paths: &[(&str, &Path)], after: &[&str]) -> Vec<OsString> {
    let mut args = words(before);
    for (flag, path) in paths {
        args.push((*flag).into());
        args.push(path.as_os_str().to_owned());
    }
    args.extend(words(after));
    args
}

/// A scene asset with a text and a colour parameter, matching the P1 format.
fn write_motion_asset(
    directory: &TestDirectory,
    file_name: &str,
    asset_id: &str,
    name: &str,
    category: &str,
    source: &str,
) -> PathBuf {
    let asset = serde_json::json!({
        "format": "opencut-reinforced-motion-asset",
        "schema_version": 1,
        "asset_id": asset_id,
        "name": name,
        "category": category,
        "category_source": source,
        "tags": [],
        "kind": "scene",
        "canvas": {"width": 1920, "height": 1080},
        "duration": {"numerator": 4, "denominator": 1},
        "parameters": [
            {
                "id": "title",
                "label": "Title",
                "type": "text",
                "target": {"node_id": "title", "field": "text"},
                "default": "Hello"
            },
            {
                "id": "accent",
                "label": "Accent",
                "type": "color",
                "target": {"node_id": "title", "field": "fill"},
                "default": {"red": 220, "green": 220, "blue": 220, "alpha": 255}
            }
        ],
        "scene": {
            "assets": [],
            "nodes": [
                {
                    "node_id": "background",
                    "kind": "rectangle",
                    "position": {"x": 0, "y": 0},
                    "size": {"width": 1920, "height": 1080},
                    "fill": {"red": 20, "green": 20, "blue": 24, "alpha": 255}
                },
                {
                    "node_id": "title",
                    "kind": "text",
                    "text": "Hello",
                    "position": {"x": 80, "y": 120},
                    "font_size": 64,
                    "fill": {"red": 220, "green": 220, "blue": 220, "alpha": 255}
                }
            ],
            "animations": []
        }
    });
    let path = directory.0.join(file_name);
    fs::write(&path, serde_json::to_vec_pretty(&asset).unwrap()).unwrap();
    path
}

#[test]
fn motion_asset_library_saves_lists_instantiates_and_removes() {
    let directory = TestDirectory::new();
    let asset_id = "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f";
    let asset = write_motion_asset(
        &directory,
        "title.ormotionasset.json",
        asset_id,
        "Explainer title",
        "text",
        "explicit",
    );
    let library = directory.0.join("motion-library");

    let validated = cli(motion_asset_args(
        &["motion", "asset", "validate"],
        &[("--file", &asset)],
        &[],
    ));
    assert!(validated.status.success(), "{validated:?}");
    assert_eq!(
        String::from_utf8_lossy(&validated.stdout).trim(),
        "Explainer title is a valid MotionAsset"
    );

    let (saved, _) = json_success(motion_asset_args(
        &["motion", "asset", "save"],
        &[("--library", &library), ("--file", &asset)],
        &["--json"],
    ));
    assert_eq!(saved["motion_asset"]["asset_id"], asset_id);
    assert_eq!(saved["motion_asset"]["category"], "text");
    assert_eq!(saved["motion_asset"]["duration_milliseconds"], 4000);

    let (listed, _) = json_success(motion_asset_args(
        &["motion", "asset", "list"],
        &[("--library", &library)],
        &["--json"],
    ));
    assert_eq!(listed["count"], 1);
    assert_eq!(listed["entries"][0]["name"], "Explainer title");

    let output = directory.0.join("instantiated.ormotion.json");
    let values = r#"{"title":"Changed","accent":{"red":10,"green":20,"blue":30,"alpha":255}}"#;
    let (instantiated, _) = json_success(motion_asset_args(
        &["motion", "asset", "instantiate"],
        &[
            ("--library", &library),
            ("--id", Path::new(asset_id)),
            ("--output", &output),
        ],
        &[
            "--values",
            values,
            "--scene-id",
            "7a2b3c4d-5e6f-4a1b-8c9d-0e1f2a3b4c5d",
            "--name",
            "Changed scene",
            "--json",
        ],
    ));
    assert_eq!(
        instantiated["scene_id"],
        "7a2b3c4d-5e6f-4a1b-8c9d-0e1f2a3b4c5d"
    );
    assert_eq!(instantiated["validation_ok"], true);
    let scene: Value = serde_json::from_slice(&fs::read(&output).unwrap()).unwrap();
    assert_eq!(scene["name"], "Changed scene");
    let title = scene["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["node_id"] == "title")
        .unwrap();
    assert_eq!(title["text"], "Changed");
    assert_eq!(title["fill"]["red"], 10);

    let (removed, _) = json_success(motion_asset_args(
        &["motion", "asset", "remove"],
        &[("--library", &library), ("--id", Path::new(asset_id))],
        &["--json"],
    ));
    assert_eq!(removed["removed"], true);
    let (listed, _) = json_success(motion_asset_args(
        &["motion", "asset", "list"],
        &[("--library", &library)],
        &["--json"],
    ));
    assert_eq!(listed["count"], 0);
}

#[test]
fn motion_asset_library_resolves_from_the_attached_pointer() {
    let directory = TestDirectory::new();
    let asset_id = "9a1b2c3d-4e5f-4a6b-8c7d-0e1f2a3b4c5d";
    let asset = write_motion_asset(
        &directory,
        "pointer.ormotionasset.json",
        asset_id,
        "Pointer asset",
        "text",
        "explicit",
    );
    let library = directory.0.join("motion-library");
    let (saved, _) = json_success(motion_asset_args(
        &["motion", "asset", "save"],
        &[("--library", &library), ("--file", &asset)],
        &["--json"],
    ));
    assert_eq!(saved["motion_asset"]["asset_id"], asset_id);

    // The workspace project.json records the library, so every asset verb can
    // resolve it from the pointer instead of repeating --library.
    let pointer = directory.0.join("project.json");
    fs::write(
        &pointer,
        serde_json::to_vec(&serde_json::json!({
            "version": 1,
            "motion_library_path": library.display().to_string(),
            "app_support_path": directory.0.display().to_string(),
        }))
        .unwrap(),
    )
    .unwrap();

    let (listed, _) = json_success(motion_asset_args(
        &["motion", "asset", "list"],
        &[("--attach", &pointer)],
        &["--json"],
    ));
    assert_eq!(listed["count"], 1);
    assert_eq!(listed["entries"][0]["asset_id"], asset_id);
    assert_eq!(listed["library"], library.display().to_string());

    // Without either flag the verb refuses instead of guessing a folder.
    let output = cli(words(&["motion", "asset", "list", "--json"]));
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let error: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(
        error["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("--library"),
        "{error}"
    );
}

#[test]
fn motion_asset_save_refuses_an_invalid_document_and_writes_nothing() {
    let directory = TestDirectory::new();
    let asset = write_motion_asset(
        &directory,
        "broken.ormotionasset.json",
        "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f",
        "Broken",
        "object",
        "explicit",
    );
    let mut value: Value = serde_json::from_slice(&fs::read(&asset).unwrap()).unwrap();
    value["parameters"][0]["target"]["node_id"] = serde_json::json!("missing");
    fs::write(&asset, serde_json::to_vec(&value).unwrap()).unwrap();

    let library = directory.0.join("motion-library");
    let output = cli(motion_asset_args(
        &["motion", "asset", "save"],
        &[("--library", &library), ("--file", &asset)],
        &["--json"],
    ));
    assert_eq!(output.status.code(), Some(4), "{output:?}");
    let error: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(error["error"]["category"], "motion_library");
    assert_eq!(error["error"]["code"], "MOTION_LIBRARY_INVALID_ASSET");
    assert_eq!(
        fs::read_dir(library.join("assets")).unwrap().count(),
        0,
        "a refused save leaves no asset file"
    );
}

#[test]
fn motion_asset_classification_and_manual_override_show_in_the_catalog() {
    let directory = TestDirectory::new();
    let asset = write_motion_asset(
        &directory,
        "mountain.ormotionasset.json",
        "0b9d2f6e-5c1a-4f3b-9d8e-7a6b5c4d3e2f",
        "Mountain background",
        "object",
        "default",
    );
    let library = directory.0.join("motion-library");

    let (saved, _) = json_success(motion_asset_args(
        &["motion", "asset", "save"],
        &[("--library", &library), ("--file", &asset)],
        &["--json"],
    ));
    assert_eq!(saved["motion_asset"]["category"], "background");
    assert_eq!(saved["motion_asset"]["category_source"], "filename");

    let (saved, _) = json_success(motion_asset_args(
        &["motion", "asset", "save"],
        &[("--library", &library), ("--file", &asset)],
        &["--category", "nature", "--json"],
    ));
    assert_eq!(saved["motion_asset"]["category"], "nature");
    assert_eq!(saved["motion_asset"]["category_source"], "explicit");
}

#[test]
fn motion_asset_instantiate_refuses_an_unknown_parameter() {
    let directory = TestDirectory::new();
    let asset_id = "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f";
    let asset = write_motion_asset(
        &directory,
        "title.ormotionasset.json",
        asset_id,
        "Explainer title",
        "text",
        "explicit",
    );
    let library = directory.0.join("motion-library");
    json_success(motion_asset_args(
        &["motion", "asset", "save"],
        &[("--library", &library), ("--file", &asset)],
        &["--json"],
    ));

    let output = cli(motion_asset_args(
        &["motion", "asset", "instantiate"],
        &[
            ("--library", &library),
            ("--id", Path::new(asset_id)),
            ("--output", &directory.0.join("scene.ormotion.json")),
        ],
        &["--values", r#"{"missing":1}"#, "--json"],
    ));
    assert_eq!(output.status.code(), Some(4), "{output:?}");
    let error: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(error["error"]["category"], "motion_asset");
    assert_eq!(error["error"]["code"], "MOTION_ASSET_UNKNOWN_PARAMETER");
}

#[test]
fn motion_asset_imports_an_image_and_instantiates_it_with_parameters() {
    let directory = TestDirectory::new();
    let source = directory.0.join("background.png");
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend_from_slice(b"a bounded test payload");
    fs::write(&source, bytes).unwrap();
    let library = directory.0.join("motion-library");

    let (imported, _) = json_success(motion_asset_args(
        &["motion", "asset", "import"],
        &[("--library", &library), ("--source", &source)],
        &["--name", "Mountain background", "--json"],
    ));
    let asset_id = imported["motion_asset"]["asset_id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(imported["motion_asset"]["kind"], "image");
    assert_eq!(imported["motion_asset"]["category"], "background");
    assert_eq!(imported["motion_asset"]["category_source"], "filename");

    let output = directory.0.join("image.ormotion.json");
    let (instantiated, _) = json_success(motion_asset_args(
        &["motion", "asset", "instantiate"],
        &[
            ("--library", &library),
            ("--id", Path::new(&asset_id)),
            ("--output", &output),
        ],
        &[
            "--values",
            r#"{"opacity":0.5,"width":960}"#,
            "--scene-id",
            "7a2b3c4d-5e6f-4a1b-8c9d-0e1f2a3b4c5d",
            "--json",
        ],
    ));
    assert_eq!(instantiated["validation_ok"], true);
    let scene: Value = serde_json::from_slice(&fs::read(&output).unwrap()).unwrap();
    let image = scene["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["kind"] == "image")
        .unwrap();
    assert_eq!(image["opacity"], 0.5);
    assert_eq!(image["size"]["width"], 960.0);
    assert_eq!(
        image["asset_id"], scene["assets"][0]["asset_id"],
        "the node and the scene asset agree on identity"
    );

    let validated = cli(motion_asset_args(
        &["motion", "validate"],
        &[("--file", &output)],
        &["--json"],
    ));
    assert!(validated.status.success(), "{validated:?}");
}

struct FakeTranscriptionHandler {
    job_id: JobId,
    media_id: Mutex<Option<MediaId>>,
}

impl TranscriptionRequestHandler for FakeTranscriptionHandler {
    fn handle_transcription_request(
        &self,
        session: &ProjectSession,
        request: TranscriptionRequest,
    ) -> TranscriptionResponse {
        match request {
            TranscriptionRequest::Start {
                project_id,
                project_instance_id,
                expected_project_revision,
                media_id,
            } => {
                assert_eq!(project_id, session.project_id());
                assert_eq!(project_instance_id, session.project_instance_id());
                assert_eq!(expected_project_revision, session.project_revision());
                *self.media_id.lock().unwrap() = Some(media_id);
                TranscriptionResponse::Job(TranscriptionJobView {
                    job_id: self.job_id,
                    state: JobState::Succeeded,
                    failure_message: None,
                })
            }
            TranscriptionRequest::Status { job_id, .. } => {
                assert_eq!(job_id, self.job_id);
                TranscriptionResponse::Job(TranscriptionJobView {
                    job_id: self.job_id,
                    state: JobState::Succeeded,
                    failure_message: None,
                })
            }
            TranscriptionRequest::Proposal { job_id, .. } => {
                assert_eq!(job_id, self.job_id);
                let media_id = self
                    .media_id
                    .lock()
                    .unwrap()
                    .expect("started transcription");
                TranscriptionResponse::Proposal(TranscriptionProposalView {
                    project_id: session.project_id(),
                    project_revision: session.project_revision(),
                    media_id,
                    provider_id: "whisper.cpp".to_owned(),
                    model_id: "whisper-small-multilingual".to_owned(),
                    model_version: "1.0".to_owned(),
                    model_license: "MIT".to_owned(),
                    language: "vi".to_owned(),
                    segments: vec![TranscriptionSegmentView {
                        start_ms: 0,
                        end_ms: 1_500,
                        text: "Xin chào".to_owned(),
                    }],
                })
            }
            TranscriptionRequest::Cancel { job_id, .. } => {
                assert_eq!(job_id, self.job_id);
                TranscriptionResponse::Job(TranscriptionJobView {
                    job_id: self.job_id,
                    state: JobState::Cancelled,
                    failure_message: None,
                })
            }
        }
    }
}

#[test]
fn attached_captions_cli_transcribes_reviews_and_imports_a_subtitle_file() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    create_project(&project_path, "Captions CLI");
    let handler = Arc::new(FakeTranscriptionHandler {
        job_id: JobId::generate(),
        media_id: Mutex::new(None),
    });
    let host = LiveProjectHost::start_with_runtimes(
        ProjectFileSession::open(&project_path).unwrap(),
        None,
        None,
        None,
        Some(handler),
    )
    .unwrap();
    let descriptor = host.descriptor_path().unwrap();
    let media_id = "22222222-2222-4222-8222-222222222222";

    let (transcript, _) = json_success(attach_args(
        &["captions", "transcribe"],
        &descriptor,
        &["--media", media_id, "--json"],
    ));
    assert_eq!(transcript["transcription"]["language"], "vi");
    assert_eq!(
        transcript["transcription"]["segments"][0]["text"],
        "Xin chào"
    );
    assert_eq!(transcript["job"]["state"], "succeeded");

    let srt_path = directory.0.join("reviewed.srt");
    fs::write(
        &srt_path,
        "1\n00:00:00,000 --> 00:00:01,000\nXin chào\n\n2\n00:00:01,000 --> 00:00:02,000\nTạm biệt\n",
    )
    .unwrap();
    let (imported, _) = json_success(attach_args(
        &["timeline", "import-captions"],
        &descriptor,
        &["--file", srt_path.to_str().unwrap(), "--json"],
    ));
    assert_eq!(imported["imported"], 2);
    assert_eq!(imported["command"]["changed"], true);

    let (tracks, _) = json_success(attach_args(
        &["timeline", "tracks"],
        &descriptor,
        &["--json"],
    ));
    let tracks = tracks["timeline_tracks_v2"].as_array().unwrap();
    assert!(
        tracks.iter().any(|track| track["kind"] == "caption"),
        "captions import created a caption track"
    );
    host.shutdown(true).unwrap();
}

/// A caption track in a long film holds one clip per subtitle sentence, and a
/// page is 100 clips. `set-text` used to read only the first page and answer "the
/// clip is not on that track" for cue 101 onwards, so a caller restyling a
/// narration had to split it into tracks of 100 — which is what the production
/// script did. The command must page the track.
#[test]
fn headless_set_text_reaches_a_caption_past_the_first_page() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    create_project(&project_path, "Caption paging");

    // 130 cues, one clip each: two pages plus a partial one.
    let mut srt = String::new();
    for index in 0..130_u32 {
        let start = index * 2;
        srt.push_str(&format!(
            "{}\n00:{:02}:{:02},000 --> 00:{:02}:{:02},500\nCue number {}.\n\n",
            index + 1,
            start / 60,
            start % 60,
            start / 60,
            start % 60,
            index + 1
        ));
    }
    let srt_path = directory.0.join("long.srt");
    fs::write(&srt_path, srt).unwrap();
    let (imported, _) = json_success(path_args(
        &["timeline", "import-captions"],
        "--project",
        &project_path,
        &["--file", srt_path.to_str().unwrap(), "--json"],
    ));
    assert_eq!(imported["imported"], 130);

    let (tracks, _) = json_success(path_args(
        &["timeline", "tracks"],
        "--project",
        &project_path,
        &["--json"],
    ));
    let track = tracks["timeline_tracks_v2"]
        .as_array()
        .unwrap()
        .iter()
        .find(|track| track["kind"] == "caption" && track["clip_count"] == 130)
        .expect("the caption track holds every imported cue")
        .clone();
    let track_id = track["track_id"].as_str().unwrap().to_owned();

    let (second_page, _) = json_success(path_args(
        &["timeline", "clips"],
        "--project",
        &project_path,
        &[
            "--track", &track_id, "--offset", "100", "--limit", "100", "--json",
        ],
    ));
    let clip = second_page["timeline_clip_page_v2"]["items"][19].clone();
    let clip_id = clip["clip_id"].as_str().unwrap().to_owned();
    assert_eq!(
        clip["content"]["text"], "Cue number 120.",
        "the twentieth clip of page two is cue 120"
    );

    let (updated, _) = json_success(path_args(
        &["timeline", "set-text"],
        "--project",
        &project_path,
        &[
            "--track",
            &track_id,
            "--clip",
            &clip_id,
            "--size-pt",
            "17",
            "--offset-y",
            "-333",
            "--json",
        ],
    ));
    assert_eq!(updated["command"]["after_revision"], 2);

    // The cue on page two changed, and a cue on page one did not.
    let (all, _) = json_success(path_args(
        &["timeline", "clips"],
        "--project",
        &project_path,
        &[
            "--track", &track_id, "--offset", "100", "--limit", "100", "--json",
        ],
    ));
    let restyled = all["timeline_clip_page_v2"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|clip| clip["clip_id"] == clip_id.as_str())
        .expect("the restyled clip is still on page two");
    assert_eq!(
        restyled["content"]["formatting"]["size_milli_points"], 17_000,
        "set-text reached the clip on the second page"
    );
    assert_eq!(
        restyled["content"]["formatting"]["offset_y_basis_points"],
        -333
    );
}

#[test]
fn headless_timeline_duck_cli_lowers_music_in_one_command() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    create_project(&project_path, "Duck CLI");
    let probe_stub = directory.probe_stub();
    let music = directory.media_path("cli sample café.mkv");
    let voice = directory.media_path("path with spaces-媒体.mkv");

    let mut music_args = path_args(&["media", "add"], "--project", &project_path, &[]);
    music_args.extend(words(&["--source"]));
    music_args.push(music.as_os_str().to_owned());
    music_args.push("--json".into());
    let (music_media, _) = json_success_with_probe(music_args, &probe_stub);
    let music_media_id = music_media["media"]["id"].as_str().unwrap().to_owned();

    let mut voice_args = path_args(&["media", "add"], "--project", &project_path, &[]);
    voice_args.extend(words(&["--source"]));
    voice_args.push(voice.as_os_str().to_owned());
    voice_args.push("--json".into());
    let (voice_media, _) = json_success_with_probe(voice_args, &probe_stub);
    let voice_media_id = voice_media["media"]["id"].as_str().unwrap().to_owned();

    let music_track = "22222222-2222-4222-8222-222222222222";
    let voice_track = "33333333-3333-4333-8333-333333333333";
    let music_clip = "44444444-4444-4444-8444-444444444444";
    let voice_clip_a = "55555555-5555-4555-8555-555555555555";
    let voice_clip_b = "66666666-6666-4666-8666-666666666666";
    for (track, kind) in [(music_track, "audio"), (voice_track, "audio")] {
        json_success(path_args(
            &["timeline", "add-track"],
            "--project",
            &project_path,
            &["--kind", kind, "--id", track, "--json"],
        ));
    }
    json_success(path_args(
        &["timeline", "insert-clip"],
        "--project",
        &project_path,
        &[
            "--track",
            music_track,
            "--media",
            &music_media_id,
            "--at",
            "0/1",
            "--source-start",
            "0/1",
            "--duration",
            "3/2",
            "--id",
            music_clip,
            "--json",
        ],
    ));
    json_success(path_args(
        &["timeline", "insert-clip"],
        "--project",
        &project_path,
        &[
            "--track",
            voice_track,
            "--media",
            &voice_media_id,
            "--at",
            "1/4",
            "--source-start",
            "0/1",
            "--duration",
            "1/4",
            "--id",
            voice_clip_a,
            "--json",
        ],
    ));
    json_success(path_args(
        &["timeline", "insert-clip"],
        "--project",
        &project_path,
        &[
            "--track",
            voice_track,
            "--media",
            &voice_media_id,
            "--at",
            "3/4",
            "--source-start",
            "1/4",
            "--duration",
            "1/4",
            "--id",
            voice_clip_b,
            "--json",
        ],
    ));

    let ducked = json_success(path_args(
        &["timeline", "duck-clip"],
        "--project",
        &project_path,
        &[
            "--track",
            music_track,
            "--clip",
            music_clip,
            "--voice-track",
            voice_track,
            "--duck-db",
            "-12",
            "--json",
        ],
    ))
    .0;
    assert_eq!(ducked["command"]["changed"], true);
    assert_eq!(
        ducked["command"]["change_set"]["changes"][0]["kind"],
        "timeline_clips_overwritten"
    );

    let clips = json_success(path_args(
        &["timeline", "clips"],
        "--project",
        &project_path,
        &["--track", music_track, "--json"],
    ))
    .0;
    let items = clips["timeline_clip_page_v2"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 5);
    let gains: Vec<i64> = items
        .iter()
        .map(|clip| {
            clip["settings"]["value"]["gain_millidecibels"]
                .as_i64()
                .unwrap()
        })
        .collect();
    assert_eq!(gains, [0, -12_000, 0, -12_000, 0]);
}

/// Stands in for the app's FFmpeg encoder: it writes a real, probeable source
/// file to the destination the runtime requested.
struct FixtureMaterializer;

impl MotionMaterializeHandler for FixtureMaterializer {
    fn handle_motion_materialize_request(
        &self,
        _identity: ProjectSessionIdentity,
        request: MotionMaterializeRequest,
    ) -> MotionMaterializeResponse {
        // The scene must be READABLE here, which is the whole point of the request: a
        // fixture that ignores its input cannot catch a defect where the input was already
        // deleted, and that is exactly the defect this stand-in was hiding. `FromCode`
        // carries the CODE, not a scene, so only `FromScene` names a file.
        let (destination, scene_path) = match request {
            MotionMaterializeRequest::FromCode {
                destination,
                source_path,
                ..
            } => (destination, Some(source_path)),
            MotionMaterializeRequest::FromScene {
                destination,
                scene_path,
                ..
            } => (destination, Some(scene_path)),
        };
        if let Some(scene_path) = scene_path.as_deref() {
            let scene = fs::read(scene_path).expect("read the file the request names");
            assert!(
                !scene.is_empty(),
                "the file the request names is the one that was written"
            );
        }
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../or_media/tests/fixtures/tiny_h264_aac.mp4");
        let bytes = fs::read(&fixture).expect("read the MP4 fixture");
        fs::write(&destination, &bytes).expect("write the materialised fixture");
        MotionMaterializeResponse {
            succeeded: true,
            error_code: String::new(),
            message: String::new(),
            output_path: destination,
            scene_id: "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f".to_owned(),
            scene_name: "Publish fixture".to_owned(),
            width: 32,
            height: 24,
            frame_rate_numerator: 30,
            frame_rate_denominator: 1,
            frame_count: 30,
            duration: RationalTime::new(1, 2).unwrap(),
            bytes_written: bytes.len() as u64,
        }
    }
}

/// `motion publish --source` writes the generated scene to a scratch folder, reads it, and
/// takes the folder away again.
///
/// The guard has to live at FUNCTION scope. Held inside the match arm that builds the path,
/// it is dropped immediately — the scene is deleted before the materialiser opens it, and
/// the command answers "The scene could not be read" for a file it had just written. There
/// was also no removal at all, so every call left `or-motion-publish-<uuid>` behind with a
/// fresh id, which is a pile that only grows.
#[test]
fn motion_publish_from_source_reads_what_it_wrote_and_takes_it_away() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    create_project(&project_path, "Publish source");
    let descriptor = directory.0.join("endpoint.json");
    let session = ProjectFileSession::open(&project_path).unwrap();
    let _host = LiveProjectHost::start_with_handlers(
        session,
        Some(&descriptor),
        None,
        Some(Arc::new(FixtureMaterializer)),
    )
    .unwrap();
    let source = directory.0.join("scene.js");
    std::fs::write(
        &source,
        "const s = new Scene({ duration: 2 });\nconst r = new Rect({ width: 32, height: 18 });\ns.add(r);\n",
    )
    .unwrap();
    let library = directory.0.join("motion-library");
    let output = directory.0.join("published.mkv");
    let pointer = directory.0.join("project.json");
    fs::write(
        &pointer,
        serde_json::to_vec(&serde_json::json!({
            "version": 1,
            "descriptor_path": descriptor.display().to_string(),
            "project_path": project_path.display().to_string(),
            "motion_library_path": library.display().to_string(),
            "app_support_path": directory.0.display().to_string(),
        }))
        .unwrap(),
    )
    .unwrap();

    let staged_before = publish_scratch_count();
    let (published, _) = json_success(motion_asset_args(
        &["motion", "publish"],
        &[
            ("--source", &source),
            ("--attach", &pointer),
            ("--output", &output),
        ],
        &["--no-library", "--json"],
    ));
    assert_eq!(
        published["output_path"].as_str(),
        Some(output.display().to_string().as_str()),
        "the scene was read back and materialised: {published}"
    );
    assert!(output.is_file(), "the delivery was written");
    assert_eq!(
        publish_scratch_count(),
        staged_before,
        "the generated scene's folder was taken away"
    );
}

/// How many `or-scratch-motion-publish-*` folders exist right now.
fn publish_scratch_count() -> usize {
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("or-scratch-motion-publish-")
        })
        .count()
}

#[test]
fn motion_publish_saves_an_asset_materialises_imports_and_inserts_in_one_call() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    create_project(&project_path, "Publish");
    let descriptor = directory.0.join("endpoint.json");
    let session = ProjectFileSession::open(&project_path).unwrap();
    let _host = LiveProjectHost::start_with_handlers(
        session,
        Some(&descriptor),
        None,
        Some(Arc::new(FixtureMaterializer)),
    )
    .unwrap();

    let library = directory.0.join("motion-library");
    let scene = directory.motion_scene_path("publish.ormotion.json", None);
    let output = directory.0.join("published.mkv");
    let pointer = directory.0.join("project.json");
    fs::write(
        &pointer,
        serde_json::to_vec(&serde_json::json!({
            "version": 1,
            "descriptor_path": descriptor.display().to_string(),
            "project_path": project_path.display().to_string(),
            "motion_library_path": library.display().to_string(),
            "app_support_path": directory.0.display().to_string(),
        }))
        .unwrap(),
    )
    .unwrap();

    let mut args = words(&["motion", "publish"]);
    args.push("--attach".into());
    args.push(pointer.as_os_str().to_owned());
    args.push("--scene".into());
    args.push(scene.as_os_str().to_owned());
    args.push("--name".into());
    args.push("Explainer asset".into());
    args.push("--output".into());
    args.push(output.as_os_str().to_owned());
    args.push("--json".into());
    let (published, _) = json_success(args);

    // One command saved the asset, materialised it through the host, imported
    // the video and inserted a normal clip.
    let asset_id = published["motion_asset"]["asset_id"]
        .as_str()
        .expect("publish reports the saved asset id");
    assert_eq!(published["motion_asset"]["kind"], "scene");
    assert!(published["media_id"].is_string());
    assert!(published["track_id"].is_string());
    assert!(output.is_file());
    let catalog: Value =
        serde_json::from_slice(&fs::read(library.join("catalog.json")).unwrap()).unwrap();
    assert_eq!(catalog["entries"].as_array().unwrap().len(), 1);
    assert_eq!(catalog["entries"][0]["asset_id"], asset_id);

    let (tracks, _) = json_success(attach_args(&["timeline", "tracks"], &pointer, &["--json"]));
    let track_id = tracks["timeline_tracks_v2"][0]["track_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (clips, _) = json_success(path_args(
        &["timeline", "clips"],
        "--attach",
        &pointer,
        &["--track", &track_id, "--json"],
    ));
    assert_eq!(clips["timeline_clip_page_v2"]["total_count"], 1);

    // The stored asset inserts again with one command, without a scene file.
    //
    // `insert` stages its pictures in a temp folder that must outlive the call that writes
    // it, so it cannot be a plain path a caller remembers to delete. Before the guard every
    // insert left `or-motion-asset-insert-<uuid>` behind with a FRESH UUID each time: a leak
    // that grows with use and never collides. Asserted here because this lane already has the
    // session, project and library the verb needs.
    let staged_before = staged_folder_count();
    let second_output = directory.0.join("inserted-again.mkv");
    let mut insert_args = words(&["motion", "asset", "insert"]);
    insert_args.push("--attach".into());
    insert_args.push(pointer.as_os_str().to_owned());
    insert_args.push("--asset-id".into());
    insert_args.push(asset_id.into());
    insert_args.push("--output".into());
    insert_args.push(second_output.as_os_str().to_owned());
    insert_args.push("--json".into());
    let (inserted, _) = json_success(insert_args);
    assert_eq!(inserted["track_id"].as_str(), Some(track_id.as_str()));
    assert!(second_output.is_file());
    assert_eq!(
        staged_folder_count(),
        staged_before,
        "the insert left nothing in the temp directory after SUCCEEDING"
    );
    // And on a path that RETURNS EARLY. The happy path always had its own
    // `remove_dir_all`; the nine early returns between staging and that line did not, and a
    // relative `--output` is the cheapest of them to reach: it is refused AFTER the folder
    // is made, with a fresh UUID, so every such mistake left one behind.
    let mut refused = words(&["motion", "asset", "insert"]);
    refused.push("--attach".into());
    refused.push(pointer.as_os_str().to_owned());
    refused.push("--library".into());
    refused.push(library.as_os_str().to_owned());
    refused.push("--asset-id".into());
    refused.push(asset_id.into());
    refused.push("--output".into());
    refused.push("relative.mkv".into());
    refused.push("--json".into());
    let refused_output = cli(refused);
    assert!(
        !refused_output.status.success(),
        "a relative --output is refused"
    );
    assert_eq!(
        staged_folder_count(),
        staged_before,
        "a REFUSED insert left nothing behind either"
    );
    let (clips, _) = json_success(path_args(
        &["timeline", "clips"],
        "--attach",
        &pointer,
        &["--track", &track_id, "--json"],
    ));
    assert_eq!(clips["timeline_clip_page_v2"]["total_count"], 2);
}

#[test]
fn motion_layout_reads_the_evaluated_boxes_at_an_exact_time() {
    let directory = TestDirectory::new();
    let path = directory.0.join("layout.ormotion.json");
    let scene = serde_json::json!({
        "format": "opencut-reinforced-motion-scene",
        "schema_version": 1,
        "scene_id": "7f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f",
        "name": "Layout probe",
        "duration": {"numerator": 4, "denominator": 1},
        "canvas": {"width": 1920, "height": 1080},
        "assets": [],
        "nodes": [{
            "node_id": "title",
            "kind": "text",
            "text": "Xin chào",
            "position": {"x": 100, "y": 80},
            "font_size": 40,
        }],
        "animations": [{
            "node_id": "title",
            "property": "translation_x",
            "keyframes": [
                {"at": {"numerator": 0, "denominator": 1}, "value": 0.0},
                {"at": {"numerator": 4, "denominator": 1}, "value": 400.0},
            ],
            "easing": "linear",
        }],
    });
    fs::write(&path, serde_json::to_vec_pretty(&scene).unwrap()).unwrap();

    let (start, _) = json_success(words(&[
        "motion",
        "layout",
        "--file",
        path.to_str().unwrap(),
        "--at",
        "0/1",
        "--json",
    ]));
    let (middle, _) = json_success(words(&[
        "motion",
        "layout",
        "--file",
        path.to_str().unwrap(),
        "--at",
        "2/1",
        "--json",
    ]));
    assert_eq!(start["node_count"], 1);
    assert_eq!(start["nodes"][0]["text"], "Xin chào");
    assert_eq!(start["nodes"][0]["position"]["x"], 100.0);
    // The animation moves the anchor 0 → 400 px over four seconds, so the
    // mid-point box is where the picture puts it, not the raw anchor.
    assert_eq!(middle["nodes"][0]["position"]["x"], 300.0);
    assert_eq!(middle["nodes"][0]["animated"], true);
}

fn assert_cli_error(args: impl IntoIterator<Item = OsString>, exit: i32, token: &str) {
    let output = cli(args);
    assert_eq!(
        output.status.code(),
        Some(exit),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).expect("JSON error output");
    let message = value["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains(token), "expected {token:?} in {message:?}");
}

fn timeline_args(project: &Path, action: &[&str]) -> Vec<OsString> {
    let mut args = path_args(&["timeline", action[0]], "--project", project, &action[1..]);
    args.push("--json".into());
    args
}

/// Reads a track's state from the saved project, so a lane asserts what reached
/// the file rather than what a command echoed back.
fn loaded_track_state(project: &Path, track_id: TrackId) -> TrackState {
    load_project_file(project)
        .unwrap()
        .timeline()
        .tracks()
        .iter()
        .find(|track| track.id() == track_id)
        .map(|track| track.state().clone())
        .expect("the track is on the timeline")
}

fn add_track(project: &Path, kind: &str, track_id: TrackId) {
    let (value, _) = json_success(timeline_args(
        project,
        &["add-track", "--kind", kind, "--id", &track_id.to_string()],
    ));
    assert_eq!(value["command"]["changed"], true);
}

fn insert_text_clip(
    project: &Path,
    track_id: TrackId,
    clip_id: ClipId,
    at: &str,
    duration: &str,
    text: &str,
) {
    let (value, _) = json_success(timeline_args(
        project,
        &[
            "insert-text",
            "--track",
            &track_id.to_string(),
            "--at",
            at,
            "--duration",
            duration,
            "--text",
            text,
            "--id",
            &clip_id.to_string(),
        ],
    ));
    assert_eq!(value["command"]["changed"], true);
}

#[test]
fn headless_canvas_and_clip_settings_round_trip() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    create_project(&path, "Agent toolkit");

    let (canvas, _) = json_success(timeline_args(
        &path,
        &["set-canvas", "--width", "1280", "--height", "720"],
    ));
    assert_eq!(canvas["command"]["changed"], true);
    let project = load_project_file(&path).unwrap();
    assert_eq!(
        project.timeline().sequence_canvas(),
        Some(SequenceCanvas::new(1280, 720).unwrap())
    );

    // Odd pixel counts are refused by the same invariant the app enforces.
    assert_cli_error(
        timeline_args(&path, &["set-canvas", "--width", "1279", "--height", "720"]),
        2,
        "even",
    );

    let track_id = TrackId::generate();
    let clip_id = ClipId::generate();
    add_track(&path, "text", track_id);
    insert_text_clip(&path, track_id, clip_id, "0/1", "4/1", "Tieu de");

    let (visual, _) = json_success(timeline_args(
        &path,
        &[
            "set-clip-visual",
            "--clip",
            &clip_id.to_string(),
            "--scale",
            "1500",
            "--opacity",
            "7500",
            "--rotation",
            "-9000",
            "--brightness",
            "-50",
            "--blur-radius",
            "25",
            "--transition-in",
            "cross_dissolve:1/2",
        ],
    ));
    assert_eq!(visual["clip_id"], clip_id.to_string());

    let project = load_project_file(&path).unwrap();
    let clip = project
        .timeline()
        .tracks()
        .iter()
        .find(|track| track.id() == track_id)
        .unwrap()
        .clips()
        .iter()
        .find(|clip| clip.id() == clip_id)
        .unwrap();
    let ClipSettings::Visual(visual_settings) = clip.settings() else {
        panic!("text clips carry visual settings");
    };
    assert_eq!(visual_settings.transform.scale_x_milli, 1500);
    assert_eq!(visual_settings.transform.scale_y_milli, 1500);
    assert_eq!(visual_settings.transform.rotation_milli_degrees, -9000);
    assert_eq!(visual_settings.opacity.basis_points, 7500);
    assert_eq!(
        visual_settings
            .transition_in
            .map(|transition| transition.kind),
        Some(TransitionKind::CrossDissolve)
    );
    let mut effects = visual_settings.effects.clone();
    effects.sort_by_key(|effect| format!("{effect:?}"));
    assert_eq!(effects.len(), 2);

    // A visual clip cannot accept audio settings, and a text clip cannot play back.
    assert_cli_error(
        timeline_args(
            &path,
            &[
                "set-clip-audio",
                "--clip",
                &clip_id.to_string(),
                "--gain-millidecibels",
                "-300",
            ],
        ),
        2,
        "audio settings",
    );

    assert_cli_error(
        timeline_args(
            &path,
            &[
                "set-clip-playback",
                "--clip",
                &clip_id.to_string(),
                "--rate",
                "2/1",
            ],
        ),
        2,
        "media clips",
    );

    // The effects were removed again by neutral amounts.
    let (cleared, _) = json_success(timeline_args(
        &path,
        &[
            "set-clip-visual",
            "--clip",
            &clip_id.to_string(),
            "--brightness",
            "0",
            "--blur-radius",
            "0",
            "--transition-in",
            "none",
        ],
    ));
    assert_eq!(cleared["command"]["changed"], true);
    let project = load_project_file(&path).unwrap();
    let clip = project
        .timeline()
        .tracks()
        .iter()
        .find(|track| track.id() == track_id)
        .unwrap()
        .clips()
        .iter()
        .find(|clip| clip.id() == clip_id)
        .unwrap();
    let ClipSettings::Visual(visual_settings) = clip.settings() else {
        panic!("text clips carry visual settings");
    };
    assert!(visual_settings.effects.is_empty());
    assert!(visual_settings.transition_in.is_none());
}

#[test]
fn headless_keyframes_merge_replace_and_clear() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    create_project(&path, "Keyframes");

    let track_id = TrackId::generate();
    let clip_id = ClipId::generate();
    add_track(&path, "text", track_id);
    insert_text_clip(&path, track_id, clip_id, "0/1", "4/1", "Title");

    for (at, value, easing) in [("0/1", "0", "ease_out"), ("2/1", "10000", "linear")] {
        json_success(timeline_args(
            &path,
            &[
                "add-keyframe",
                "--clip",
                &clip_id.to_string(),
                "--channel",
                "opacity",
                "--at",
                at,
                "--value",
                value,
                "--easing",
                easing,
            ],
        ));
    }
    // Re-adding the same offset replaces the value instead of duplicating it.
    json_success(timeline_args(
        &path,
        &[
            "add-keyframe",
            "--clip",
            &clip_id.to_string(),
            "--channel",
            "opacity",
            "--at",
            "2/1",
            "--value",
            "9000",
        ],
    ));

    let project = load_project_file(&path).unwrap();
    let clip = project
        .timeline()
        .tracks()
        .iter()
        .find(|track| track.id() == track_id)
        .unwrap()
        .clips()
        .iter()
        .find(|clip| clip.id() == clip_id)
        .unwrap();
    let ClipSettings::Visual(visual) = clip.settings() else {
        panic!("text clips carry visual settings");
    };
    let keyframes = &visual.animation.opacity_basis_points.keyframes;
    assert_eq!(keyframes.len(), 2);
    assert_eq!(keyframes[0].at, RationalTime::ZERO);
    assert_eq!(keyframes[0].value, 0);
    assert_eq!(keyframes[0].easing, KeyframeEasing::EaseOut);
    assert_eq!(keyframes[1].at, RationalTime::new(2, 1).unwrap());
    assert_eq!(keyframes[1].value, 9000);
    assert_eq!(keyframes[1].easing, KeyframeEasing::Linear);

    json_success(timeline_args(
        &path,
        &[
            "add-keyframe",
            "--clip",
            &clip_id.to_string(),
            "--channel",
            "scale_x",
            "--at",
            "0/1",
            "--value",
            "1000",
        ],
    ));
    json_success(timeline_args(
        &path,
        &[
            "clear-animation",
            "--clip",
            &clip_id.to_string(),
            "--channel",
            "opacity",
        ],
    ));

    let project = load_project_file(&path).unwrap();
    let clip = project
        .timeline()
        .tracks()
        .iter()
        .find(|track| track.id() == track_id)
        .unwrap()
        .clips()
        .iter()
        .find(|clip| clip.id() == clip_id)
        .unwrap();
    let ClipSettings::Visual(visual) = clip.settings() else {
        panic!("text clips carry visual settings");
    };
    assert!(visual.animation.opacity_basis_points.keyframes.is_empty());
    assert_eq!(visual.animation.scale_x_milli.keyframes.len(), 1);
    assert_eq!(visual.opacity.basis_points, 10_000);

    assert_cli_error(
        timeline_args(
            &path,
            &[
                "add-keyframe",
                "--clip",
                &clip_id.to_string(),
                "--channel",
                "bogus",
                "--at",
                "0/1",
                "--value",
                "1",
            ],
        ),
        2,
        "channel",
    );
}

/// The mask's placement is animated through the same verb as the transform, so
/// an agent that can move a clip can also open a mask over it.
/// A corner pin is four corners, and the CLI is the surface a script uses to set
/// them. This lane drives the whole shape: write a pin, read it back off the
/// file, refuse a quad that crosses, and clear it again.
#[test]
fn headless_corner_pins_are_written_refused_and_cleared() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    create_project(&path, "Corner pin");

    let track_id = TrackId::generate();
    let clip_id = ClipId::generate();
    add_track(&path, "text", track_id);
    insert_text_clip(&path, track_id, clip_id, "0/1", "2/1", "Pin");

    let (value, _) = json_success(timeline_args(
        &path,
        &[
            "set-clip-visual",
            "--clip",
            &clip_id.to_string(),
            // Percent of the layer: the top edge pulled in and up, the bottom
            // edge left on the frame.
            "--corner-pin",
            "10:10,90:0,100:100,0:100",
        ],
    ));
    assert_eq!(value["clip_id"], clip_id.to_string());

    let project = load_project_file(&path).unwrap();
    let clip = project
        .timeline()
        .tracks()
        .iter()
        .find(|track| track.id() == track_id)
        .unwrap()
        .clips()
        .iter()
        .find(|clip| clip.id() == clip_id)
        .unwrap();
    let ClipSettings::Visual(visual) = clip.settings() else {
        panic!("text clips carry visual settings");
    };
    let pin = visual.corner_pin.expect("the pin was written");
    assert_eq!(pin.top_left, or_core::Corner::new(1_000, 1_000));
    assert_eq!(pin.top_right, or_core::Corner::new(9_000, 0));
    assert_eq!(pin.bottom_right, or_core::Corner::new(10_000, 10_000));
    assert_eq!(pin.bottom_left, or_core::Corner::new(0, 10_000));
    assert!(pin.is_valid());
    assert!(
        pin.homography().is_some(),
        "a pin that validated must also solve"
    );

    // A quad whose corners cross has no transform. It is refused at the
    // command, not stored and rejected by the validator on the next load.
    assert_cli_error(
        timeline_args(
            &path,
            &[
                "set-clip-visual",
                "--clip",
                &clip_id.to_string(),
                "--corner-pin",
                "0:90,100:90,100:10,0:10",
            ],
        ),
        2,
        "corner",
    );

    // Clearing stores no pin at all rather than eight numbers that say "as shot".
    json_success(timeline_args(
        &path,
        &[
            "set-clip-visual",
            "--clip",
            &clip_id.to_string(),
            "--corner-pin",
            "none",
        ],
    ));
    let project = load_project_file(&path).unwrap();
    let clip = project
        .timeline()
        .tracks()
        .iter()
        .find(|track| track.id() == track_id)
        .unwrap()
        .clips()
        .iter()
        .find(|clip| clip.id() == clip_id)
        .unwrap();
    let ClipSettings::Visual(visual) = clip.settings() else {
        panic!("text clips carry visual settings");
    };
    assert_eq!(visual.corner_pin, None, "clearing removes the pin");
}

#[test]
fn headless_mask_channels_are_keyframed_and_cleared_by_name() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    create_project(&path, "Mask animation");

    let track_id = TrackId::generate();
    let clip_id = ClipId::generate();
    add_track(&path, "text", track_id);
    insert_text_clip(&path, track_id, clip_id, "0/1", "2/1", "Wipe");

    json_success(timeline_args(
        &path,
        &[
            "add-keyframe",
            "--clip",
            &clip_id.to_string(),
            "--channel",
            "mask_width",
            "--at",
            "0/1",
            "--value",
            "1",
        ],
    ));
    json_success(timeline_args(
        &path,
        &[
            "add-keyframe",
            "--clip",
            &clip_id.to_string(),
            "--channel",
            "mask_width",
            "--at",
            "2/1",
            "--value",
            "10000",
            "--easing",
            "ease_out",
        ],
    ));
    json_success(timeline_args(
        &path,
        &[
            "add-keyframe",
            "--clip",
            &clip_id.to_string(),
            "--channel",
            "mask_centre_x",
            "--at",
            "0/1",
            "--value",
            "5000",
        ],
    ));

    let project = load_project_file(&path).unwrap();
    let clip = project
        .timeline()
        .tracks()
        .iter()
        .find(|track| track.id() == track_id)
        .unwrap()
        .clips()
        .iter()
        .find(|clip| clip.id() == clip_id)
        .unwrap();
    let ClipSettings::Visual(visual) = clip.settings() else {
        panic!("text clips carry visual settings");
    };
    let width = &visual.animation.mask_width_basis_points.keyframes;
    assert_eq!(width.len(), 2);
    assert_eq!(width[0].value, 1);
    assert_eq!(width[1].value, 10_000);
    assert_eq!(width[1].easing, KeyframeEasing::EaseOut);
    assert_eq!(
        visual.animation.mask_centre_x_basis_points.keyframes.len(),
        1
    );
    assert!(visual.animation.animates_mask());
    assert!(
        visual
            .animation
            .mask_centre_y_basis_points
            .keyframes
            .is_empty(),
        "a channel that was never named stays empty"
    );

    json_success(timeline_args(
        &path,
        &[
            "clear-animation",
            "--clip",
            &clip_id.to_string(),
            "--channel",
            "mask_width",
        ],
    ));
    let project = load_project_file(&path).unwrap();
    let clip = project
        .timeline()
        .tracks()
        .iter()
        .find(|track| track.id() == track_id)
        .unwrap()
        .clips()
        .iter()
        .find(|clip| clip.id() == clip_id)
        .unwrap();
    let ClipSettings::Visual(visual) = clip.settings() else {
        panic!("text clips carry visual settings");
    };
    assert!(
        visual
            .animation
            .mask_width_basis_points
            .keyframes
            .is_empty()
    );
    assert_eq!(
        visual.animation.mask_centre_x_basis_points.keyframes.len(),
        1,
        "clearing one channel leaves the others"
    );
}

#[test]
fn headless_move_clips_shifts_the_whole_group() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    create_project(&path, "Group move");

    let track_id = TrackId::generate();
    let first = ClipId::generate();
    let second = ClipId::generate();
    add_track(&path, "text", track_id);
    insert_text_clip(&path, track_id, first, "0/1", "2/1", "One");
    insert_text_clip(&path, track_id, second, "4/1", "2/1", "Two");

    let (moved, _) = json_success(timeline_args(
        &path,
        &[
            "move-clips",
            "--track",
            &track_id.to_string(),
            "--clips",
            &format!("{first},{second}"),
            "--delta",
            "1/2",
        ],
    ));
    assert_eq!(moved["command"]["changed"], true);

    let project = load_project_file(&path).unwrap();
    let clips = project
        .timeline()
        .tracks()
        .iter()
        .find(|track| track.id() == track_id)
        .unwrap()
        .clips();
    let starts: Vec<_> = clips.iter().map(|clip| clip.timeline_start()).collect();
    assert!(starts.contains(&RationalTime::new(1, 2).unwrap()));
    assert!(starts.contains(&RationalTime::new(9, 2).unwrap()));
}

#[test]
fn headless_captions_export_writes_default_srt() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    create_project(&path, "Captions");

    let track_id = TrackId::generate();
    add_track(&path, "caption", track_id);
    for (clip_id, at, text) in [
        (ClipId::generate(), "0/1", "Hello"),
        (ClipId::generate(), "2/1", "World"),
    ] {
        let (value, _) = json_success(timeline_args(
            &path,
            &[
                "insert-caption",
                "--track",
                &track_id.to_string(),
                "--at",
                at,
                "--duration",
                "1/1",
                "--text",
                text,
                "--id",
                &clip_id.to_string(),
            ],
        ));
        assert_eq!(value["command"]["changed"], true);
    }

    let out = directory.0.join("captions.vtt");
    let (export, _) = json_success(path_args(
        &["captions", "export"],
        "--project",
        &path,
        &["--out", out.to_str().unwrap(), "--json"],
    ));
    assert_eq!(export["format"], "vtt");
    assert_eq!(export["cue_count"], 2);
    let contents = fs::read_to_string(&out).unwrap();
    assert!(contents.contains("WEBVTT"));
    assert!(contents.contains("Hello"));
    assert!(contents.contains("World"));
    assert_eq!(contents.matches("-->").count(), 2);

    let empty = TestDirectory::new();
    let empty_path = empty.project_path();
    create_project(&empty_path, "No captions");
    let output = cli(path_args(
        &["captions", "export"],
        "--project",
        &empty_path,
        &[
            "--out",
            empty.0.join("none.srt").to_str().unwrap(),
            "--json",
        ],
    ));
    assert_eq!(output.status.code(), Some(3));
    let value: Value = serde_json::from_slice(&output.stdout).expect("JSON error output");
    assert_eq!(value["error"]["code"], "CAPTION_TRACK_EMPTY");
}

#[test]
fn export_verbs_reject_missing_or_malformed_arguments() {
    // Absolute on every platform: a Unix-only literal makes the absolute-path
    // check fire before the check the case is about, so the test asserted the
    // wrong error on Windows.
    let dir = std::env::temp_dir();
    let attach = dir.join("never.json");
    let video = dir.join("never.mp4");
    // An extension no profile claims: `.mov` is now ProRes, so a `.mov`
    // destination without `--profile` is a format, not a missing one.
    let odd_format = dir.join("never.avi");
    assert_cli_error(
        paths_args(
            &["export", "start"],
            &[("--destination", &video)],
            &["--json"],
        ),
        2,
        "--attach requires a path",
    );
    assert_cli_error(
        paths_args(
            &["export", "status"],
            &[("--attach", &attach)],
            &["--job", "not-a-job", "--json"],
        ),
        2,
        "canonical lowercase UUIDv4",
    );
    assert_cli_error(
        words(&["export", "pause", "--json"]),
        2,
        "unknown export action",
    );
    assert_cli_error(
        paths_args(
            &["export", "start"],
            &[
                ("--attach", &attach),
                ("--destination", Path::new("relative.mp4")),
            ],
            &["--json"],
        ),
        2,
        "absolute path",
    );
    assert_cli_error(
        paths_args(
            &["export", "start"],
            &[("--attach", &attach), ("--destination", &odd_format)],
            &["--json"],
        ),
        2,
        "or --profile must name the format",
    );
    assert_cli_error(
        paths_args(
            &["export", "start"],
            &[("--attach", &attach), ("--destination", &video)],
            &["--profile", "webm", "--json"],
        ),
        2,
        "disagree",
    );
    // A previous delivery is a folder, and only a sequence can copy from one:
    // an encoded delivery is a single inter-frame stream, so asking an MP4 to
    // take part of another is a request that cannot be honoured and must not be
    // queued as one.
    let folder = dir.join(format!("earlier-frames-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&folder);
    assert_cli_error(
        {
            let mut args = paths_args(
                &["export", "start"],
                &[("--attach", &attach), ("--destination", &video)],
                &[],
            );
            args.push("--profile".into());
            args.push("mp4".into());
            args.push("--reuse-from".into());
            args.push(folder.clone().into_os_string());
            args.push("--json".into());
            args
        },
        2,
        "only copy frames into a PNG sequence",
    );
    assert_cli_error(
        paths_args(
            &["export", "start"],
            &[("--attach", &attach), ("--destination", &video)],
            &["--profile", "png", "--reuse-from", "relative", "--json"],
        ),
        2,
        "--reuse-from must be an absolute path",
    );

    // Both backgrounds in one command is a contradiction, not a preference: a
    // caller that asked for both asked for nothing in particular, and taking the
    // last one would deliver a file whose transparency nobody decided.
    assert_cli_error(
        paths_args(
            &["export", "start"],
            &[("--attach", &attach), ("--destination", &video)],
            &["--transparent-background", "--opaque-background", "--json"],
        ),
        2,
        "cannot both be given",
    );
}

/// Creation is available headlessly, refuses to replace a file, and produces a
/// project the ordinary read verbs can open.
#[test]
fn headless_project_create_refuses_to_replace_a_project() {
    let directory = TestDirectory::new();
    let path = directory.project_path();

    let mut create_args = path_args(
        &["project", "create"],
        "--file",
        &path,
        &["--name", "Scripted"],
    );
    create_args.push("--json".into());
    let (created, _) = json_success(create_args);
    assert_eq!(created["name"], "Scripted");
    assert_eq!(created["project_revision"], 0);
    assert!(path.is_file());

    let summary_args = path_args(&["project", "summary"], "--file", &path, &["--json"]);
    let (summary, _) = json_success(summary_args);
    assert_eq!(summary["project_id"], created["project_id"]);
    assert_eq!(summary["name"], "Scripted");

    let mut repeat_args = path_args(
        &["project", "create"],
        "--file",
        &path,
        &["--name", "Second"],
    );
    repeat_args.push("--json".into());
    let before = fs::read(&path).unwrap();
    let output = cli(repeat_args);
    assert!(!output.status.success());
    let error: Value = serde_json::from_slice(&output.stdout).expect("JSON error output");
    assert_eq!(error["error"]["code"], "DESTINATION_EXISTS");
    assert_eq!(
        fs::read(&path).unwrap(),
        before,
        "the existing project is left untouched"
    );
}

/// A scene audit has to answer "does this text leave the frame / sit in the
/// subtitle band / collide with another label". The declared node box cannot
/// answer it: a text box is a character-count estimate. `motion layout` now
/// measures the ink the same rasteriser draws, so the audit stops decoding PNGs.
#[test]
fn motion_layout_measures_ink_beside_the_declared_box() {
    let directory = TestDirectory::new();
    let scene_path = directory.0.join("audit.ormotion.json");
    let scene = serde_json::json!({
        "format": "opencut-reinforced-motion-scene",
        "schema_version": 1,
        "scene_id": "55555555-5555-4555-8555-555555555555",
        "name": "audit probe",
        "duration": {"numerator": 1, "denominator": 1},
        "canvas": {"width": 400, "height": 120},
        "assets": [],
        "nodes": [
            {"node_id": "inside", "kind": "text", "text": "OK",
             "position": {"x": 20, "y": 20}, "font_size": 24,
             "fill": {"red": 255, "green": 255, "blue": 255, "alpha": 255}},
            {"node_id": "band", "kind": "text", "text": "SUBTITLE",
             "position": {"x": 20, "y": 96}, "font_size": 24,
             "fill": {"red": 255, "green": 255, "blue": 255, "alpha": 255}},
            {"node_id": "clash", "kind": "text", "text": "WORLD",
             "position": {"x": 30, "y": 26}, "font_size": 24,
             "fill": {"red": 255, "green": 255, "blue": 255, "alpha": 255}},
            {"node_id": "hidden", "kind": "text", "text": "GONE",
             "position": {"x": 200, "y": 20}, "font_size": 24, "opacity": 0.0,
             "fill": {"red": 255, "green": 255, "blue": 255, "alpha": 255}}
        ],
        "animations": []
    });
    fs::write(&scene_path, serde_json::to_vec(&scene).unwrap()).unwrap();

    let (layout, _) = json_success(path_args(
        &["motion", "layout"],
        "--file",
        &scene_path,
        &["--at", "0/1", "--json"],
    ));
    let nodes = layout["nodes"].as_array().unwrap();
    let by_id = |id: &str| {
        nodes
            .iter()
            .find(|node| node["node_id"] == id)
            .unwrap_or_else(|| panic!("{id} is in the layout"))
            .clone()
    };

    let inside = by_id("inside");
    assert!(
        inside["ink"]["pixels"].as_u64().unwrap() > 0,
        "a drawn node reports its ink"
    );
    assert_eq!(inside["ink"]["clipped_pixels"], 0);
    assert_eq!(inside["ink"]["inside_canvas"], true);
    assert_eq!(inside["draws_nothing"], false);
    assert_ne!(
        inside["size"]["width"],
        inside["ink"]["right"].as_i64().unwrap() - inside["ink"]["left"].as_i64().unwrap(),
        "ink is measured, not the character-count estimate"
    );

    // A node past the bottom edge records the overflow rather than clamping to it.
    let band = by_id("band");
    assert_eq!(band["ink"]["inside_canvas"], false);
    assert!(
        band["ink"]["clipped_pixels"].as_u64().unwrap() > 0,
        "pixels below the frame are counted"
    );
    assert!(
        band["ink"]["bottom"].as_i64().unwrap() > 120,
        "the ink box reaches past the 120 px canvas"
    );

    // An intentionally transparent node is not a defect; an invisible one is.
    let hidden = by_id("hidden");
    assert!(hidden["ink"].is_null());
    assert_eq!(hidden["draws_nothing"], false);

    let findings = layout["findings"].as_array().unwrap();
    let kinds = |id: &str| -> Vec<String> {
        findings
            .iter()
            .filter(|finding| finding["node_id"] == id)
            .map(|finding| finding["kind"].as_str().unwrap().to_owned())
            .collect()
    };
    assert!(kinds("band").contains(&"text_clipped_by_frame".to_owned()));
    assert!(kinds("band").contains(&"text_in_subtitle_band".to_owned()));
    assert!(
        kinds("clash").contains(&"text_overlaps_text".to_owned()),
        "two text blocks on the same pixels are named: {findings:?}"
    );
    assert!(kinds("inside").is_empty(), "a clean node has no findings");
}

/// A character the bundled faces cannot draw is not a rendering accident to be
/// found by rendering: shaping substitutes `.notdef`, which paints nothing, so the
/// picture silently loses the character. The production scripts rasterised each
/// character separately to catch it. `motion validate` answers it directly.
#[test]
fn motion_validate_names_text_the_bundled_faces_cannot_draw() {
    let directory = TestDirectory::new();
    let scene_path = directory.0.join("glyph.ormotion.json");
    let scene = serde_json::json!({
        "format": "opencut-reinforced-motion-scene",
        "schema_version": 1,
        "scene_id": "44444444-4444-4444-8444-444444444444",
        "name": "glyph probe",
        "duration": {"numerator": 1, "denominator": 1},
        "canvas": {"width": 400, "height": 120},
        "assets": [],
        "nodes": [
            {"node_id": "formula", "kind": "text", "text": "AB\u{22ee}CD",
             "position": {"x": 20, "y": 20}, "font_size": 48,
             "fill": {"red": 255, "green": 255, "blue": 255, "alpha": 255}},
            {"node_id": "vietnamese", "kind": "text", "text": "M\u{1ed8}T C\u{c1}I T\u{ca}N",
             "position": {"x": 20, "y": 80}, "font_size": 24,
             "fill": {"red": 255, "green": 255, "blue": 255, "alpha": 255}}
        ],
        "animations": []
    });
    fs::write(&scene_path, serde_json::to_vec(&scene).unwrap()).unwrap();

    let (validation, _) = json_success(path_args(
        &["motion", "validate"],
        "--file",
        &scene_path,
        &["--json"],
    ));
    assert_eq!(
        validation["ok"], false,
        "a scene that would lose a character is not valid: {validation}"
    );
    let errors = validation["errors"].as_array().unwrap();
    let glyph_error = errors
        .iter()
        .find(|error| error["code"] == "MOTION_UNRENDERABLE_TEXT")
        .unwrap_or_else(|| panic!("the missing glyph is named: {errors:?}"));
    assert_eq!(glyph_error["path"], "nodes[formula]");
    assert!(
        glyph_error["message"].as_str().unwrap().contains("U+22EE"),
        "the message names the code point: {glyph_error}"
    );
    assert!(
        !errors
            .iter()
            .any(|error| error["path"] == "nodes[vietnamese]"),
        "Vietnamese is covered and must not be reported"
    );

    // The same scene on screen: the node that cannot draw is marked, and the ink
    // of the one that can is measured.
    let (layout, _) = json_success(path_args(
        &["motion", "layout"],
        "--file",
        &scene_path,
        &["--at", "0/1", "--json"],
    ));
    let nodes = layout["nodes"].as_array().unwrap();
    let vietnamese = nodes
        .iter()
        .find(|node| node["node_id"] == "vietnamese")
        .unwrap();
    assert!(
        vietnamese["ink"]["pixels"].as_u64().unwrap() > 0,
        "covered text draws ink"
    );
}

/// Every verb that accepts a scene for use must refuse the same content, or an
/// author validates one thing and ships another. A scene carrying a character the
/// bundled faces cannot draw used to validate, publish and materialise: shaping
/// dropped the character and every surface reported success.
#[test]
fn every_scene_authoring_verb_refuses_text_that_cannot_be_drawn() {
    let directory = TestDirectory::new();
    let scene_path = directory.0.join("unrenderable.ormotion.json");
    let scene = serde_json::json!({
        "format": "opencut-reinforced-motion-scene",
        "schema_version": 1,
        "scene_id": "33333333-3333-4333-8333-333333333333",
        "name": "unrenderable",
        "duration": {"numerator": 2, "denominator": 1},
        "canvas": {"width": 640, "height": 360},
        "assets": [],
        "nodes": [
            {"node_id": "formula", "kind": "text", "text": "2i\u{22ee}3",
             "position": {"x": 40, "y": 40}, "font_size": 48,
             "fill": {"red": 255, "green": 255, "blue": 255, "alpha": 255}}
        ],
        "animations": []
    });
    fs::write(&scene_path, serde_json::to_vec(&scene).unwrap()).unwrap();

    // `motion validate` says no.
    let (validation, _) = json_success(path_args(
        &["motion", "validate"],
        "--file",
        &scene_path,
        &["--json"],
    ));
    assert_eq!(validation["ok"], false, "{validation}");

    // `motion render` still draws a frame: a still of a scene with a missing
    // character is useful while fixing it, and refusing to draw would hide the
    // defect instead of showing it.
    let output = directory.0.join("frame.png");
    let rendered = cli(path_args(
        &["motion", "render"],
        "--file",
        &scene_path,
        &[
            "--at",
            "0/1",
            "--output",
            output.to_str().unwrap(),
            "--json",
        ],
    ));
    assert!(
        rendered.status.success(),
        "a still of an unrenderable scene is still drawn: {rendered:?}"
    );

    // `motion publish` refuses it, at the authoring gate rather than after the
    // picture is written.
    // Publish validates before it attaches, so a descriptor that does not exist
    // still reaches the gate — the refusal is about the content, not the session.
    let unpublished = directory.0.join("no-such-descriptor.json");
    let published = cli(path_args(
        &["motion", "publish"],
        "--scene",
        &scene_path,
        &[
            "--attach",
            unpublished.to_str().unwrap(),
            "--no-library",
            "--json",
        ],
    ));
    assert_eq!(
        published.status.code(),
        Some(5),
        "publish refuses unrenderable text: {published:?}"
    );
    let value: Value = serde_json::from_slice(&published.stdout).unwrap();
    assert_eq!(value["error"]["code"], "MOTION_SCENE_INVALID");
    assert!(
        value["error"]["message"]
            .as_str()
            .unwrap()
            .contains("MOTION_UNRENDERABLE_TEXT"),
        "the refusal names the diagnostic: {value}"
    );
}

/// Zeroing the live effect *below* a bypassed one must leave the bypassed effect
/// bypassed, and must not leave a bit naming an entry that no longer exists.
///
/// The mask is one bit per position. Removing an entry without shifting the bits
/// above it leaves the clip in a state validation refuses with "operation
/// arguments are invalid" — a legal edit (set the brightness to zero) reported as
/// a caller error with no explanation — and with three entries it instead
/// switches the wrong effect off and reports success.
#[test]
fn zeroing_an_effect_below_a_bypassed_one_keeps_the_bypass_on_its_effect() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    create_project(&path, "Bypass mask");

    let track_id = TrackId::generate();
    let clip_id = ClipId::generate();
    add_track(&path, "text", track_id);
    insert_text_clip(&path, track_id, clip_id, "0/1", "4/1", "Tieu de");

    let (_, _) = json_success(timeline_args(
        &path,
        &[
            "set-clip-visual",
            "--clip",
            &clip_id.to_string(),
            "--brightness",
            "10",
            "--contrast",
            "20",
        ],
    ));
    // Contrast sits at index 1 and is the effect that is switched off.
    let (_, _) = json_success(timeline_args(
        &path,
        &[
            "set-clip-visual",
            "--clip",
            &clip_id.to_string(),
            "--bypass",
            "contrast",
        ],
    ));

    // Zero brightness, at index 0, below the bypassed entry. Against the
    // mask-blind implementation this very call is refused, which is the user
    // -visible form of the defect.
    let (value, _) = json_success(timeline_args(
        &path,
        &[
            "set-clip-visual",
            "--clip",
            &clip_id.to_string(),
            "--brightness",
            "0",
        ],
    ));
    assert_eq!(value["clip_id"], clip_id.to_string());

    let project = load_project_file(&path).unwrap();
    let clip = project
        .timeline()
        .tracks()
        .iter()
        .find(|track| track.id() == track_id)
        .unwrap()
        .clips()
        .iter()
        .find(|clip| clip.id() == clip_id)
        .unwrap();
    let ClipSettings::Visual(visual) = clip.settings() else {
        panic!("a text clip has visual settings");
    };
    let kinds: Vec<&str> = visual
        .effects
        .iter()
        .map(|effect| effect.wire_name())
        .collect();
    assert_eq!(kinds, vec!["contrast"]);
    // Contrast moved from index 1 to index 0, so its bit has to move with it:
    // a stale bit 1 would name an effect that no longer exists.
    assert_eq!(visual.bypassed, 0b01);
}

/// The same arithmetic with three entries: the bypassed effect must stay the one
/// that is bypassed. A mask left alone here is worse than a refusal, because the
/// command succeeds and the wrong effect is switched off.
#[test]
fn removing_a_live_effect_does_not_switch_off_a_different_one() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    create_project(&path, "Bypass mask three");

    let track_id = TrackId::generate();
    let clip_id = ClipId::generate();
    add_track(&path, "text", track_id);
    insert_text_clip(&path, track_id, clip_id, "0/1", "4/1", "Tieu de");

    let (_, _) = json_success(timeline_args(
        &path,
        &[
            "set-clip-visual",
            "--clip",
            &clip_id.to_string(),
            "--brightness",
            "10",
            "--contrast",
            "20",
            "--saturation",
            "30",
        ],
    ));
    // Contrast (index 1) is switched off.
    let (_, _) = json_success(timeline_args(
        &path,
        &[
            "set-clip-visual",
            "--clip",
            &clip_id.to_string(),
            "--bypass",
            "contrast",
        ],
    ));
    // Zero brightness, at index 0: below the bypassed entry. A mask left alone
    // leaves bit 1 set, which now names saturation — the wrong effect, silently.
    let (_, _) = json_success(timeline_args(
        &path,
        &[
            "set-clip-visual",
            "--clip",
            &clip_id.to_string(),
            "--brightness",
            "0",
        ],
    ));

    let project = load_project_file(&path).unwrap();
    let clip = project
        .timeline()
        .tracks()
        .iter()
        .find(|track| track.id() == track_id)
        .unwrap()
        .clips()
        .iter()
        .find(|clip| clip.id() == clip_id)
        .unwrap();
    let ClipSettings::Visual(visual) = clip.settings() else {
        panic!("a text clip has visual settings");
    };
    let kinds: Vec<&str> = visual
        .effects
        .iter()
        .map(|effect| effect.wire_name())
        .collect();
    assert_eq!(kinds, vec!["contrast", "saturation"]);
    // Contrast moved from index 1 to index 0, so it is index 0 that is bypassed.
    assert_eq!(visual.bypassed, 0b01);
}

/// A track's grade reaches every effect a clip's does.
///
/// The inspector offers twelve effects on a track and the CLI offered four, so a
/// person could put a vignette on a clip and not on the track above it, with
/// nothing in the tree to explain why. The two readers had already drifted in a
/// second way: the clip reader cleared its stack BEFORE reading the flags beside
/// `--clear-effects`, so `--clear-effects --vignette 800` kept the vignette,
/// while the track reader cleared first and threw it away.
/// A send says where it is taken from, and the two decisions stay apart.
///
/// A pre-fader send is a parallel tap: riding the fader stops changing how much
/// reaches the group, while the fader's own output still reaches the master. The
/// CLI could name a group and a share but not this, so "keep the voice in the
/// room while I pull it down" was a thing only another program could ask for.
///
/// Two properties are pinned here, and the second is the one a naive reader
/// breaks: naming the TAP must not move the LEVEL, and naming the LEVEL must not
/// move the tap. A single option would make each write an overwrite of the other.
#[test]
fn a_track_remembers_where_its_send_is_taken_from() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    create_project(&path, "Tap");
    let track_id = TrackId::generate();
    add_track(&path, "audio", track_id);

    let (added, _) = json_success(timeline_args(&path, &["add-bus", "--name", "Voice room"]));
    let bus = added["command"]["change_set"]["changes"][0]["after"][0]["id"]
        .as_str()
        .expect("the new bus carries an id")
        .to_owned();

    // Joining a group is a post-fader, full send: the behaviour every project
    // written before this field had, and what a track routed into a group means.
    let (_, _) = json_success(timeline_args(
        &path,
        &[
            "set-track-state",
            "--track",
            &track_id.to_string(),
            "--bus",
            &bus,
        ],
    ));
    let state = loaded_track_state(&path, track_id);
    assert!(
        !state.send_is_pre_fader(),
        "a track that just joined a group sends after its fader"
    );
    assert_eq!(state.send_basis_points(), 10_000, "and all of it");

    // A partial share, still post-fader.
    let (_, _) = json_success(timeline_args(
        &path,
        &[
            "set-track-state",
            "--track",
            &track_id.to_string(),
            "--send",
            "4000",
        ],
    ));
    let state = loaded_track_state(&path, track_id);
    assert_eq!(state.send_basis_points(), 4000);
    assert!(!state.send_is_pre_fader());

    // Naming the TAP alone leaves the LEVEL exactly where it was. This is the
    // assertion that a command which rebuilt the state from defaults would fail,
    // and it is the reason the option exists apart from `--send`.
    let (_, _) = json_success(timeline_args(
        &path,
        &[
            "set-track-state",
            "--track",
            &track_id.to_string(),
            "--send-pre-fader",
            "true",
        ],
    ));
    let state = loaded_track_state(&path, track_id);
    assert!(
        state.send_is_pre_fader(),
        "the tap the caller named must be the tap that was stored"
    );
    assert_eq!(
        state.send_basis_points(),
        4000,
        "moving the tap must not move the level"
    );
    assert_eq!(
        state.bus(),
        Some(bus.parse().expect("a bus id the CLI printed"))
    );

    // And the other way round: naming the LEVEL alone leaves the tap.
    let (_, _) = json_success(timeline_args(
        &path,
        &[
            "set-track-state",
            "--track",
            &track_id.to_string(),
            "--send",
            "7000",
        ],
    ));
    let state = loaded_track_state(&path, track_id);
    assert_eq!(state.send_basis_points(), 7000);
    assert!(
        state.send_is_pre_fader(),
        "moving the level must not turn a tap into a split"
    );

    // Leaving the group clears the tap, because a tap is a place a send is taken
    // from and a track with no send has nowhere to take one from. The state
    // validation refuses that pair, so keeping the flag would write a project
    // whose next read fails.
    let (_, _) = json_success(timeline_args(
        &path,
        &[
            "set-track-state",
            "--track",
            &track_id.to_string(),
            "--bus",
            "none",
        ],
    ));
    let state = loaded_track_state(&path, track_id);
    assert!(state.bus().is_none(), "the track is back on the master");
    assert_eq!(state.send_basis_points(), 0, "and sends nothing");
    assert!(
        !state.send_is_pre_fader(),
        "a track with no send has no tap, and the state must be one the engine can hold"
    );
}

#[test]
fn a_track_takes_every_effect_a_clip_takes_and_every_flag_keeps_the_others() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    create_project(&path, "Track grade");
    let track_id = TrackId::generate();
    add_track(&path, "video", track_id);

    // Four effects no track flag could reach before this change, including two
    // that need a second number to mean anything.
    let (_, _) = json_success(timeline_args(
        &path,
        &[
            "set-track-state",
            "--track",
            &track_id.to_string(),
            "--vignette",
            "800",
            "--pixelate",
            "24000",
            "--clarity",
            "3000",
            "--clarity-radius",
            "30000",
            "--grain-amount",
            "2000",
        ],
    ));
    let state = loaded_track_state(&path, track_id);
    let kinds: Vec<&str> = state
        .effects()
        .iter()
        .map(|effect| effect.wire_name())
        .collect();
    assert_eq!(
        kinds,
        vec!["vignette", "grain", "clarity", "pixelate"],
        "a track holds the same stack a clip does"
    );
    // The second number arrived with the first rather than being defaulted.
    let clarity = state
        .effects()
        .iter()
        .find_map(|effect| match *effect {
            EffectReference::Clarity {
                amount_basis_points,
                radius_milli,
            } => Some((amount_basis_points, radius_milli)),
            _ => None,
        })
        .expect("clarity is on the track");
    assert_eq!(clarity, (3000, 30000));

    // Naming one effect leaves the others alone, and a switch beside it does not
    // reset the stack: the rule the track reader already followed for gain.
    let (_, _) = json_success(timeline_args(
        &path,
        &[
            "set-track-state",
            "--track",
            &track_id.to_string(),
            "--bypass",
            "pixelate",
            "--muted",
            "true",
        ],
    ));
    let state = loaded_track_state(&path, track_id);
    assert_eq!(state.effects().len(), 4, "bypassing one keeps all four");
    // Pixelate is last, so its bit is the fourth.
    assert_eq!(state.bypassed(), 0b1000);
    assert!(state.muted());

    // Clearing is the last word on BOTH surfaces, because a caller who asks for
    // an empty stack and a grade in one breath meant one of them, and answering
    // "empty" is what the clip path has always done. The property worth pinning
    // is that the track and the clip agree, so both are read here.
    let (_, _) = json_success(timeline_args(
        &path,
        &[
            "set-track-state",
            "--track",
            &track_id.to_string(),
            "--clear-effects",
            "--saturation",
            "250",
        ],
    ));
    let state = loaded_track_state(&path, track_id);
    assert!(
        state.effects().is_empty(),
        "a track asked to clear ends with nothing, whatever else it named"
    );
    assert_eq!(
        state.bypassed(),
        0,
        "a cleared stack carries no bypass bits"
    );

    // The clip half of the claim needs a clip, and a video track will not take a
    // text clip without media behind it.
    let text_track = TrackId::generate();
    add_track(&path, "text", text_track);
    let clip_id = ClipId::generate();
    insert_text_clip(&path, text_track, clip_id, "0/1", "2/1", "Cleared");
    let (_, _) = json_success(timeline_args(
        &path,
        &[
            "set-clip-visual",
            "--clip",
            &clip_id.to_string(),
            "--vignette",
            "500",
            "--clear-effects",
            "--saturation",
            "250",
        ],
    ));
    let project = load_project_file(&path).unwrap();
    let clip = project
        .timeline()
        .tracks()
        .iter()
        .find(|track| track.id() == text_track)
        .unwrap()
        .clips()
        .iter()
        .find(|clip| clip.id() == clip_id)
        .unwrap();
    let ClipSettings::Visual(visual) = clip.settings() else {
        panic!("a text clip has visual settings");
    };
    assert!(
        visual.effects.is_empty(),
        "a clip asked to clear ends with nothing, exactly as the track does"
    );
}

/// The four stylize looks reach the file through the same flag ladder
/// everything else uses, and each keeps the number it was given.
///
/// Read back through the SAVED file rather than the echoed result, because the
/// question is what a renderer will draw, not what the command said. The glitch
/// and the tape look each carry two numbers, and the pair is asserted whole:
/// naming one of them must not silently reset the other, which is the defect the
/// clarity pair already had a lane for.
#[test]
fn the_stylize_looks_reach_the_file_with_the_numbers_they_were_given() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    create_project(&path, "Stylize looks");
    let track_id = TrackId::generate();
    add_track(&path, "text", track_id);
    let clip_id = ClipId::generate();
    insert_text_clip(&path, track_id, clip_id, "0/1", "2/1", "Graded");

    let (_, _) = json_success(timeline_args(
        &path,
        &[
            "set-clip-visual",
            "--clip",
            &clip_id.to_string(),
            "--glitch-distance",
            "6000",
            "--glitch-band",
            "125",
            "--edge-detect",
            "8000",
            "--sketch",
            "7000",
            "--vhs-chroma",
            "2500",
            "--vhs-scanlines",
            "3000",
        ],
    ));

    let project = load_project_file(&path).unwrap();
    let clip = project
        .timeline()
        .tracks()
        .iter()
        .find(|track| track.id() == track_id)
        .unwrap()
        .clips()
        .iter()
        .find(|clip| clip.id() == clip_id)
        .unwrap();
    let ClipSettings::Visual(visual) = clip.settings() else {
        panic!("a text clip has visual settings");
    };
    let kinds: Vec<&str> = visual
        .effects
        .iter()
        .map(|effect| effect.wire_name())
        .collect();
    assert_eq!(
        kinds,
        vec!["glitch", "edge_detect", "sketch", "vhs"],
        "every look the CLI offered reached the file, in the order it was named"
    );
    let glitch = visual
        .effects
        .iter()
        .find_map(|effect| match *effect {
            EffectReference::Glitch {
                distance_milli,
                band_milli,
            } => Some((distance_milli, band_milli)),
            _ => None,
        })
        .expect("the glitch is on the clip");
    assert_eq!(glitch, (6_000, 125), "both of the glitch's numbers arrived");
    let vhs = visual
        .effects
        .iter()
        .find_map(|effect| match *effect {
            EffectReference::Vhs {
                chroma_shift_milli,
                scanline_basis_points,
            } => Some((chroma_shift_milli, scanline_basis_points)),
            _ => None,
        })
        .expect("the tape look is on the clip");
    assert_eq!(vhs, (2_500, 3_000), "and both of the tape look's");

    // Naming one number of a two-number look keeps the other, the rule the
    // clarity pair already follows: a caller that moves the band must not lose
    // the distance it set a moment ago.
    let (_, _) = json_success(timeline_args(
        &path,
        &[
            "set-clip-visual",
            "--clip",
            &clip_id.to_string(),
            "--glitch-band",
            "250",
        ],
    ));
    let project = load_project_file(&path).unwrap();
    let clip = project
        .timeline()
        .tracks()
        .iter()
        .find(|track| track.id() == track_id)
        .unwrap()
        .clips()
        .iter()
        .find(|clip| clip.id() == clip_id)
        .unwrap();
    let ClipSettings::Visual(visual) = clip.settings() else {
        panic!("a text clip has visual settings");
    };
    let glitch = visual
        .effects
        .iter()
        .find_map(|effect| match *effect {
            EffectReference::Glitch {
                distance_milli,
                band_milli,
            } => Some((distance_milli, band_milli)),
            _ => None,
        })
        .expect("the glitch is still on the clip");
    assert_eq!(
        glitch,
        (6_000, 250),
        "moving the band kept the distance it was set with"
    );
    assert_eq!(
        visual.effects.len(),
        4,
        "and the other three looks were not disturbed"
    );

    // A zero distance is the identity, so it is removed rather than stored: the
    // neutral rule every effect in the ladder follows.
    let (_, _) = json_success(timeline_args(
        &path,
        &[
            "set-clip-visual",
            "--clip",
            &clip_id.to_string(),
            "--glitch-distance",
            "0",
        ],
    ));
    let project = load_project_file(&path).unwrap();
    let clip = project
        .timeline()
        .tracks()
        .iter()
        .find(|track| track.id() == track_id)
        .unwrap()
        .clips()
        .iter()
        .find(|clip| clip.id() == clip_id)
        .unwrap();
    let ClipSettings::Visual(visual) = clip.settings() else {
        panic!("a text clip has visual settings");
    };
    let kinds: Vec<&str> = visual
        .effects
        .iter()
        .map(|effect| effect.wire_name())
        .collect();
    assert_eq!(
        kinds,
        vec!["edge_detect", "sketch", "vhs"],
        "a glitch told to travel nowhere is removed, not stored as a no-op"
    );
}

/// A saved look must travel between clips without carrying one clip's framing.
///
/// The point of a preset is the fifth time someone wants the same grade. If it
/// also wrote the position and rotation it was captured from, applying it would
/// reframe every clip it touched — so this asserts the grade arrives, the
/// compositing mode arrives, and the placement does not move.
///
/// A caption clip is used rather than a media clip so the test never needs a
/// probe: the claim is about which fields a preset carries, and a caption clip
/// is a visual clip with the same settings shape.
#[test]
fn a_saved_preset_carries_the_grade_and_never_the_framing() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    create_project(&project_path, "Preset round trip");
    let presets = directory.0.join("presets");

    let srt_path = directory.0.join("one.srt");
    fs::write(
        &srt_path,
        "1\n00:00:00,000 --> 00:00:06,000\nA caption to grade.\n\n",
    )
    .unwrap();
    let (imported, _) = json_success(path_args(
        &["timeline", "import-captions"],
        "--project",
        &project_path,
        &["--file", srt_path.to_str().unwrap(), "--json"],
    ));
    assert_eq!(imported["imported"], 1);

    let (tracks, _) = json_success(path_args(
        &["timeline", "tracks"],
        "--project",
        &project_path,
        &["--json"],
    ));
    let track = tracks["timeline_tracks_v2"]
        .as_array()
        .unwrap()
        .iter()
        .find(|track| track["kind"] == "caption")
        .expect("the caption track")["track_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (clips, _) = json_success(path_args(
        &["timeline", "clips"],
        "--project",
        &project_path,
        &["--track", &track, "--json"],
    ));
    let clip_id = clips["timeline_clip_page_v2"]["items"][0]["clip_id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Grade the clip and place it somewhere a look must not inherit.
    let (_, _) = json_success(path_args(
        &["timeline", "set-clip-visual"],
        "--project",
        &project_path,
        &[
            "--clip",
            &clip_id,
            "--exposure",
            "1000",
            "--vignette",
            "800",
            "--blend",
            "multiply",
            "--x",
            "1200",
            "--rotation",
            "30",
            "--json",
        ],
    ));

    let mut save_args = path_args(
        &["effects", "presets", "save"],
        "--project",
        &project_path,
        &[
            "--track",
            &track,
            "--from-clip",
            &clip_id,
            "--name",
            "Warm Film",
            "--json",
        ],
    );
    let (saved, _) = json_success_with_env(save_args.clone(), "OR_PRESET_ROOT", &presets);
    assert_eq!(saved["blend"], "multiply");
    assert_eq!(saved["effects"].as_array().unwrap().len(), 2);
    let written = PathBuf::from(saved["file"].as_str().unwrap());
    assert!(
        written.exists(),
        "the preset file must exist at {}",
        written.display()
    );
    assert!(
        written.starts_with(&presets),
        "the env override decides where it goes"
    );

    // Wipe the grade, move the clip, then apply the look.
    let (_, _) = json_success(path_args(
        &["timeline", "set-clip-visual"],
        "--project",
        &project_path,
        &[
            "--clip",
            &clip_id,
            "--clear-effects",
            "--blend",
            "none",
            "--json",
        ],
    ));
    let (_, _) = json_success(path_args(
        &["timeline", "set-clip-visual"],
        "--project",
        &project_path,
        &[
            "--clip",
            &clip_id,
            "--x",
            "-900",
            "--rotation",
            "-45",
            "--json",
        ],
    ));
    save_args.clear();
    let mut apply_args = path_args(
        &["timeline", "set-clip-visual"],
        "--project",
        &project_path,
        &["--clip", &clip_id, "--preset", "Warm Film", "--json"],
    );
    let (applied, _) =
        json_success_with_env(std::mem::take(&mut apply_args), "OR_PRESET_ROOT", &presets);
    assert_eq!(applied["command"]["command_id"], "timeline.clip.update");

    let (after, _) = json_success(path_args(
        &["timeline", "clips"],
        "--project",
        &project_path,
        &["--track", &track, "--json"],
    ));
    let visual = &after["timeline_clip_page_v2"]["items"][0]["settings"]["value"];
    let kinds: Vec<&str> = visual["effects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|effect| effect["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["exposure", "vignette"], "the grade arrives");
    assert_eq!(visual["blend"], "multiply", "so does the compositing mode");
    assert_eq!(
        visual["transform"]["x_milli_canvas"], -900,
        "applying a look must not move the clip"
    );
    assert_eq!(
        visual["transform"]["rotation_milli_degrees"], -45,
        "applying a look must not rotate the clip"
    );

    // And an unknown name says where to look rather than failing obscurely.
    let error = cli(path_args(
        &["timeline", "set-clip-visual"],
        "--project",
        &project_path,
        &["--clip", &clip_id, "--preset", "No Such Look", "--json"],
    ));
    assert!(!error.status.success());
    let message = String::from_utf8_lossy(&error.stdout).into_owned()
        + &String::from_utf8_lossy(&error.stderr);
    assert!(
        message.contains("presets list"),
        "the refusal must say how to see what exists: {message}"
    );
}

/// The catalogue publishes each effect's values under the NAMES its schema gives.
///
/// The three wire slots are not the effect's own shape: `glitch` carries its band
/// through the amount slot and its distance through the radius one, the exact
/// opposite of the order its schema lists. A caller building a control from the
/// listing used to have to know that, and the mistake is invisible — both numbers
/// are legal — so it draws a wrong picture rather than failing.
#[test]
fn the_catalogue_publishes_its_values_under_their_own_names() {
    let listed = cli([
        OsString::from("effects"),
        OsString::from("list"),
        OsString::from("--json"),
    ]);
    assert!(
        listed.status.success(),
        "effects list failed: {}",
        String::from_utf8_lossy(&listed.stdout)
    );
    let body: Value = serde_json::from_slice(&listed.stdout).expect("JSON");
    let entries = body["entries"].as_array().expect("entries");
    let glitch = entries
        .iter()
        .find(|entry| entry["id"] == "glitch")
        .expect("the catalogue carries a glitch");
    let parameters = glitch["parameters"].as_array().expect("parameters");
    assert_eq!(
        parameters.len(),
        2,
        "the glitch names two controls: {glitch}"
    );
    assert_eq!(
        parameters[0]["name"], "distance_milli",
        "the schema lists the displacement first, whatever slot it travels in"
    );
    assert_eq!(parameters[1]["name"], "band_milli");
    // And each one says what it would actually write, so a caller does not have to
    // fall back to a schema default that may be a no-op.
    for parameter in parameters {
        let value = parameter["value"].as_i64().expect("a value");
        let min = parameter["min"].as_i64().expect("a bound");
        let max = parameter["max"].as_i64().expect("a bound");
        assert!(
            (min..=max).contains(&value),
            "glitch.{} applies {value} outside [{min}, {max}]",
            parameter["name"]
        );
    }
    let distance = parameters[0]["value"].as_i64().expect("a value");
    let band = parameters[1]["value"].as_i64().expect("a value");
    assert_ne!(
        distance, band,
        "the two numbers differ, so a transposition would be visible in the answer"
    );
    assert!(
        band <= 1_000,
        "the band is a fraction of the picture height, not a displacement: {band}"
    );
}

/// A saved look records the licence it came under, and the verb says so.
///
/// A preset is not always the person's own work, and the obligation used to be
/// invisible: the file held the values and nothing about where they came from, so
/// a look built on a bought LUT shipped with no credit and no warning. Three
/// halves, because they can break independently — the name decides the
/// permissions, the facts reach the file, and the verb answers with the credit it
/// owes rather than a bare "Saved".
#[test]
fn a_saved_look_records_the_licence_it_came_under() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    create_project(&project_path, "Preset licence");
    let presets = directory.0.join("presets");

    let srt_path = directory.0.join("one.srt");
    fs::write(
        &srt_path,
        "1\n00:00:00,000 --> 00:00:06,000\nA caption to grade.\n\n",
    )
    .unwrap();
    let (_, _) = json_success(path_args(
        &["timeline", "import-captions"],
        "--project",
        &project_path,
        &["--file", srt_path.to_str().unwrap(), "--json"],
    ));
    let (tracks, _) = json_success(path_args(
        &["timeline", "tracks"],
        "--project",
        &project_path,
        &["--json"],
    ));
    let track = tracks["timeline_tracks_v2"]
        .as_array()
        .unwrap()
        .iter()
        .find(|track| track["kind"] == "caption")
        .expect("the caption track")["track_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (clips, _) = json_success(path_args(
        &["timeline", "clips"],
        "--project",
        &project_path,
        &["--track", &track, "--json"],
    ));
    let clip_id = clips["timeline_clip_page_v2"]["items"][0]["clip_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (_, _) = json_success(path_args(
        &["timeline", "set-clip-visual"],
        "--project",
        &project_path,
        &["--clip", &clip_id, "--exposure", "1000", "--json"],
    ));

    let (saved, output) = json_success_with_env(
        path_args(
            &["effects", "presets", "save"],
            "--project",
            &project_path,
            &[
                "--track",
                &track,
                "--from-clip",
                &clip_id,
                "--name",
                "Teal Orange",
                "--licence",
                "CC BY 4.0",
                "--author",
                "Sam Rivera",
                "--origin",
                "https://example.invalid/shop",
                "--source",
                "Teal Orange LUT",
                "--json",
            ],
        ),
        "OR_PRESET_ROOT",
        &presets,
    );
    assert_eq!(saved["licence"], "CC BY 4.0");
    assert_eq!(saved["needs_credit"], true);
    assert_eq!(saved["commercial_use"], true);
    assert_eq!(saved["author"], "Sam Rivera");
    assert_eq!(saved["source"], "Teal Orange LUT");
    assert_eq!(
        saved["attribution"], "Teal Orange LUT by Sam Rivera (CC BY 4.0)",
        "the credit line a shipping check prints"
    );

    // The file is where the obligation has to survive: a licence in memory and
    // lost on save is a licence no later read can honour.
    let written = PathBuf::from(saved["file"].as_str().unwrap());
    let text = fs::read_to_string(&written).expect("the preset file");
    assert!(
        text.contains("CC BY 4.0") && text.contains("Sam Rivera"),
        "the licence must reach the file: {text}"
    );

    // The listing answers for it too, since that is what a picker and a credits
    // page read.
    // No `--project`: the preset store is one directory per machine, chosen by
    // `OR_PRESET_ROOT`, and the listing read no project even before it enforced
    // that. This lane used to pass `--project` anyway, which is exactly the sort of
    // option a verb that parses nothing used to swallow.
    let (listed, _) = json_success_with_env(
        words(&["effects", "presets", "list", "--json"]),
        "OR_PRESET_ROOT",
        &presets,
    );
    let row = listed["presets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|preset| preset["name"] == "Teal Orange")
        .expect("the saved look");
    assert_eq!(row["licence"], "CC BY 4.0");
    assert_eq!(
        row["attribution"],
        "Teal Orange LUT by Sam Rivera (CC BY 4.0)"
    );

    // A look the person made themselves claims nothing, which is not the same as
    // claiming a restriction. The plain-text answer says no credit is owed.
    // Plain text, not `--json`, because the sentence a person reads is the whole
    // point of this half: a person who is owed a credit learns it here.
    let plain = Command::new(env!("CARGO_BIN_EXE_or"))
        .env("OR_PRESET_ROOT", &presets)
        .args(path_args(
            &["effects", "presets", "save"],
            "--project",
            &project_path,
            &[
                "--track",
                &track,
                "--from-clip",
                &clip_id,
                "--name",
                "House Look",
            ],
        ))
        .output()
        .expect("run or executable");
    assert!(
        plain.status.success(),
        "the save must succeed: {}",
        String::from_utf8_lossy(&plain.stderr)
    );
    let said = String::from_utf8_lossy(&plain.stdout).into_owned();
    assert!(
        !said.contains("Credit owed"),
        "a look nobody licensed owes no credit, and saying so would be a false claim: {said}"
    );

    // And a licensed look DOES say it, in the words a person can act on. The
    // JSON answer above carries the line as a field; this is the sentence a person
    // reads in a terminal, and it is a different code path.
    let credited = Command::new(env!("CARGO_BIN_EXE_or"))
        .env("OR_PRESET_ROOT", &presets)
        .args(path_args(
            &["effects", "presets", "save"],
            "--project",
            &project_path,
            &[
                "--track",
                &track,
                "--from-clip",
                &clip_id,
                "--name",
                "Teal Orange 2",
                "--licence",
                "CC BY 4.0",
                "--author",
                "Sam Rivera",
                "--source",
                "Teal Orange LUT",
            ],
        ))
        .output()
        .expect("run or executable");
    assert!(credited.status.success());
    let said = String::from_utf8_lossy(&credited.stdout).into_owned();
    assert!(
        said.contains("Credit owed: Teal Orange LUT by Sam Rivera (CC BY 4.0)"),
        "the verb must name the credit it owes: {said}"
    );
    let _ = &output;
}

/// A saved cut records the licence it came under, in the file and in the words.
///
/// A transition is where the other half of a licence obligation lands: a whip pan
/// pulled from a template pack has terms, and they belong to the file rather than
/// to a conversation. The lane drives the verb rather than the store, because the
/// flags are the part a person can use.
#[test]
fn a_saved_cut_records_the_licence_it_came_under() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    create_project(&project_path, "Transition licence");
    let presets = directory.0.join("presets");

    let srt_path = directory.0.join("one.srt");
    fs::write(
        &srt_path,
        "1\n00:00:00,000 --> 00:00:06,000\nA caption behind a cut.\n\n",
    )
    .unwrap();
    let (imported, _) = json_success(path_args(
        &["timeline", "import-captions"],
        "--project",
        &project_path,
        &["--file", srt_path.to_str().unwrap(), "--json"],
    ));
    let track = imported["track_id"].as_str().unwrap().to_owned();
    let (listed, _) = json_success(path_args(
        &["timeline", "clips"],
        "--project",
        &project_path,
        &["--track", &track, "--json"],
    ));
    let clip_id = listed["timeline_clip_page_v2"]["items"][0]["clip_id"]
        .as_str()
        .unwrap()
        .to_owned();
    json_success(path_args(
        &["timeline", "set-clip-visual"],
        "--project",
        &project_path,
        &[
            "--clip",
            &clip_id,
            "--transition-in",
            "whip_pan:1/3:linear",
            "--json",
        ],
    ));

    // A cut the person bought.
    let (saved, _) = json_success_with_env(
        path_args(
            &["effects", "transitions", "save"],
            "--project",
            &project_path,
            &[
                "--track",
                &track,
                "--from-clip",
                &clip_id,
                "--name",
                "Bought whip",
                "--licence",
                "CC BY 4.0",
                "--author",
                "Sam Rivera",
                "--source",
                "Template Pack vol. 2",
                "--json",
            ],
        ),
        "OR_PRESET_ROOT",
        &presets,
    );
    assert_eq!(saved["licence"], "CC BY 4.0");
    assert_eq!(saved["needs_credit"], true);
    assert_eq!(saved["commercial_use"], true);
    assert_eq!(saved["author"], "Sam Rivera");
    assert_eq!(saved["source"], "Template Pack vol. 2");
    assert_eq!(
        saved["attribution"], "Template Pack vol. 2 by Sam Rivera (CC BY 4.0)",
        "the credit line a shipping check prints"
    );

    // The listing carries it too, since that is what a picker reads.
    let (all, _) = json_success_with_env(
        words(&["effects", "transitions", "list", "--json"]),
        "OR_PRESET_ROOT",
        &presets,
    );
    assert_eq!(all["transitions"][0]["licence"], "CC BY 4.0");

    // A cut the person made writes no licence and claims none, which is not the
    // same as claiming a restriction.
    let (plain, _) = json_success_with_env(
        path_args(
            &["effects", "transitions", "save"],
            "--project",
            &project_path,
            &[
                "--track",
                &track,
                "--from-clip",
                &clip_id,
                "--name",
                "House whip",
                "--json",
            ],
        ),
        "OR_PRESET_ROOT",
        &presets,
    );
    assert_eq!(plain["licence"], "");
    assert_eq!(plain["needs_credit"], false);
    assert_eq!(
        plain["attribution"],
        serde_json::Value::Null,
        "no credit is owed, so no line is offered"
    );

    // And the sentence a person reads names the credit only where one is owed.
    // The sentence is a different code path from the JSON, so it is driven
    // separately: a verb that answered only the machine must not pass for one that
    // answers a person.
    let credited = Command::new(env!("CARGO_BIN_EXE_or"))
        .env("OR_PRESET_ROOT", &presets)
        .args(path_args(
            &["effects", "transitions", "save"],
            "--project",
            &project_path,
            &[
                "--track",
                &track,
                "--from-clip",
                &clip_id,
                "--name",
                "Bought whip 2",
                "--licence",
                "CC BY-SA 4.0",
                "--author",
                "Sam Rivera",
                "--source",
                "Template Pack vol. 2",
            ],
        ))
        .output()
        .expect("run or executable");
    assert!(credited.status.success());
    let said = String::from_utf8_lossy(&credited.stdout).into_owned();
    assert!(
        said.contains("Credit owed: Template Pack vol. 2 by Sam Rivera (CC BY-SA 4.0)"),
        "the verb must name the credit it owes: {said}"
    );
    let bare = Command::new(env!("CARGO_BIN_EXE_or"))
        .env("OR_PRESET_ROOT", &presets)
        .args(path_args(
            &["effects", "transitions", "save"],
            "--project",
            &project_path,
            &[
                "--track",
                &track,
                "--from-clip",
                &clip_id,
                "--name",
                "House whip 2",
            ],
        ))
        .output()
        .expect("run or executable");
    assert!(bare.status.success());
    let said = String::from_utf8_lossy(&bare.stdout).into_owned();
    assert!(
        !said.contains("Credit owed"),
        "a cut nobody licensed owes nothing and must not claim otherwise: {said}"
    );
}

/// A transition preset is saved from a real clip's cut and comes back with its
/// kind and its exact duration.
///
/// A transition is not an effect: it has a kind and a duration and no visual
/// settings field, so it needs its own store rather than a field on the effect
/// preset. The claim the lane holds down is that the duration is a RATIONAL: a
/// third of a second must come back as 1/3 and not as 0.333, which is the
/// difference between a cut that lands on a frame and one that lands between two.
#[test]
fn a_transition_preset_is_saved_from_a_cut_and_comes_back_exact() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    create_project(&project_path, "Transition preset");
    let presets = directory.0.join("presets");

    let srt_path = directory.0.join("one.srt");
    fs::write(
        &srt_path,
        "1
00:00:00,000 --> 00:00:06,000\nA caption behind a cut.\n\n",
    )
    .unwrap();
    let (imported, _) = json_success(path_args(
        &["timeline", "import-captions"],
        "--project",
        &project_path,
        &["--file", srt_path.to_str().unwrap(), "--json"],
    ));
    let track = imported["track_id"].as_str().unwrap().to_owned();
    let (listed, _) = json_success(path_args(
        &["timeline", "clips"],
        "--project",
        &project_path,
        &["--track", &track, "--json"],
    ));
    let clip_id = listed["timeline_clip_page_v2"]["items"][0]["clip_id"]
        .as_str()
        .unwrap()
        .to_owned();

    // A cut with a third of a second of whip pan.
    let (_, _) = json_success(path_args(
        &["timeline", "set-clip-visual"],
        "--project",
        &project_path,
        &[
            "--clip",
            &clip_id,
            "--transition-in",
            "whip_pan:1/3:ease_out",
            "--json",
        ],
    ));
    let save_args = path_args(
        &["effects", "transitions", "save"],
        "--project",
        &project_path,
        &[
            "--track",
            &track,
            "--from-clip",
            &clip_id,
            "--name",
            "Whip third",
            "--json",
        ],
    );
    let (saved, _) = json_success_with_env(save_args, "OR_PRESET_ROOT", &presets);
    assert_eq!(saved["kind"], "whip_pan");
    assert_eq!(saved["duration"]["numerator"], 1);
    assert_eq!(saved["duration"]["denominator"], 3);
    // The easing is part of what a preset is: a settling whip pan saved as a
    // steady one is a preset that does not reproduce the cut it came from.
    assert_eq!(
        saved["easing"], "ease_out",
        "the easing travels with the transition it was captured from"
    );
    assert_eq!(
        saved["side"], "in",
        "a preset captured from the incoming cut says so"
    );
    let written = PathBuf::from(saved["file"].as_str().unwrap());
    assert!(
        written.exists(),
        "the preset file must exist at {}",
        written.display()
    );
    assert!(
        written.starts_with(&presets),
        "the env override decides where it goes"
    );

    // The listing and the single read agree with what was stored.
    let (listed, _) = json_success_with_env(
        words(&["effects", "transitions", "list", "--json"]),
        "OR_PRESET_ROOT",
        &presets,
    );
    assert_eq!(listed["count"], 1);
    assert_eq!(listed["transitions"][0]["kind"], "whip_pan");

    let (got, _) = json_success_with_env(
        words(&[
            "effects",
            "transitions",
            "get",
            "--name",
            "  whip THIRD ",
            "--json",
        ]),
        "OR_PRESET_ROOT",
        &presets,
    );
    assert_eq!(
        got["duration"],
        serde_json::json!({"numerator": 1, "denominator": 3}),
        "a third of a second must come back as a third"
    );

    // Deleting reports what it did, twice.
    let (removed, _) = json_success_with_env(
        words(&[
            "effects",
            "transitions",
            "delete",
            "--name",
            "Whip third",
            "--json",
        ]),
        "OR_PRESET_ROOT",
        &presets,
    );
    assert_eq!(removed["removed"], true);
    let (again, _) = json_success_with_env(
        words(&[
            "effects",
            "transitions",
            "delete",
            "--name",
            "Whip third",
            "--json",
        ]),
        "OR_PRESET_ROOT",
        &presets,
    );
    assert_eq!(again["removed"], false, "there was nothing left to delete");

    // A clip with no transition says so rather than saving an empty one.
    let refused = cli(path_args(
        &["effects", "transitions", "save"],
        "--project",
        &project_path,
        &[
            "--track",
            &track,
            "--from-clip",
            &clip_id,
            "--name",
            "Nothing to save",
            "--which",
            "out",
            "--json",
        ],
    ));
    assert!(!refused.status.success());
    let message = String::from_utf8_lossy(&refused.stdout).into_owned()
        + &String::from_utf8_lossy(&refused.stderr);
    assert!(
        message.contains("carries no out transition"),
        "the refusal must say which cut is missing: {message}"
    );

    // The other cut. A clip has a transition on each edge and they are
    // different joins, so a preset captured from the outgoing one has to come
    // back naming that edge: the store used to take the side when saving and
    // then forget it, which made every preset apply to the incoming cut.
    json_success(path_args(
        &["timeline", "set-clip-visual"],
        "--project",
        &project_path,
        &[
            "--clip",
            &clip_id,
            "--transition-out",
            "fade_through_black:1/2:ease_in",
            "--json",
        ],
    ));
    let (out_saved, _) = json_success_with_env(
        path_args(
            &["effects", "transitions", "save"],
            "--project",
            &project_path,
            &[
                "--track",
                &track,
                "--from-clip",
                &clip_id,
                "--name",
                "Fade out",
                "--which",
                "out",
                "--json",
            ],
        ),
        "OR_PRESET_ROOT",
        &presets,
    );
    assert_eq!(out_saved["kind"], "fade_through_black");
    assert_eq!(
        out_saved["side"], "out",
        "the cut it was captured from is stored, not just used to read the clip"
    );

    // And the listing carries the side, so a picker can decide where to apply
    // it without re-reading the file.
    let (listed_again, _) = json_success_with_env(
        words(&["effects", "transitions", "list", "--json"]),
        "OR_PRESET_ROOT",
        &presets,
    );
    assert_eq!(listed_again["count"], 1);
    assert_eq!(listed_again["transitions"][0]["side"], "out");
    let (got_again, _) = json_success_with_env(
        words(&[
            "effects",
            "transitions",
            "get",
            "--name",
            "Fade out",
            "--json",
        ]),
        "OR_PRESET_ROOT",
        &presets,
    );
    assert_eq!(
        got_again["side"], "out",
        "one read of one preset names the edge it belongs to"
    );
}

/// A tone curve must reach the frame, and it must reach it as the shape the
/// caller drew.
///
/// The curve is authored on the command line as the pairs a person types, so the
/// claim is end to end: the text becomes points, the points become a spline, and
/// the spline's value at a level is what the project holds. An identity curve
/// must be stored as absent, because a project that never graded should carry
/// nothing and pay nothing.
#[test]
fn a_lookup_table_is_imported_and_a_name_the_folder_lacks_is_refused() {
    // A table is a file beside the project, so the round trip that matters is:
    // import writes it into that folder, the clip stores its name, and a name
    // the folder does not hold is refused where it is written rather than
    // stored as a grade that renders nothing.
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    create_project(&project_path, "LUT round trip");
    let srt_path = directory.0.join("one.srt");
    fs::write(
        &srt_path,
        "1\n00:00:00,000 --> 00:00:06,000\nA caption to grade.\n\n",
    )
    .unwrap();
    let (imported_captions, _) = json_success(path_args(
        &["timeline", "import-captions"],
        "--project",
        &project_path,
        &["--file", srt_path.to_str().unwrap(), "--json"],
    ));
    assert_eq!(imported_captions["imported"], 1);
    let (tracks, _) = json_success(path_args(
        &["timeline", "tracks"],
        "--project",
        &project_path,
        &["--json"],
    ));
    let track = tracks["timeline_tracks_v2"]
        .as_array()
        .unwrap()
        .iter()
        .find(|track| track["kind"] == "caption")
        .expect("caption track")["track_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (clips, _) = json_success(path_args(
        &["timeline", "clips"],
        "--project",
        &project_path,
        &["--track", &track, "--json"],
    ));
    let clip_id = clips["timeline_clip_page_v2"]["items"][0]["clip_id"]
        .as_str()
        .unwrap()
        .to_owned();

    let cube_path = directory.0.join("warm-film.cube");
    fs::write(
        &cube_path,
        "TITLE \"warm-film\"\nLUT_1D_SIZE 3\n0 0 0.05\n0.55 0.5 0.5\n1 0.95 0.95\n",
    )
    .unwrap();
    let (imported, _) = json_success(path_args(
        &["lut", "import"],
        "--project",
        &project_path,
        &["--file", cube_path.to_str().unwrap(), "--json"],
    ));
    assert_eq!(imported["name"], "warm-film");
    assert_eq!(imported["size"], 3);
    assert_eq!(imported["is_3d"], false);

    let (listed, _) = json_success(path_args(
        &["lut", "list"],
        "--project",
        &project_path,
        &["--json"],
    ));
    assert_eq!(listed["count"], 1);
    assert_eq!(listed["luts"][0]["name"], "warm-film");

    let (_, _) = json_success(path_args(
        &["timeline", "set-clip-visual"],
        "--project",
        &project_path,
        &[
            "--clip",
            &clip_id,
            "--lut",
            "warm-film",
            "--lut-amount",
            "60",
            "--json",
        ],
    ));
    let (after, _) = json_success(path_args(
        &["timeline", "clips"],
        "--project",
        &project_path,
        &["--track", &track, "--json"],
    ));
    let lut = &after["timeline_clip_page_v2"]["items"][0]["settings"]["value"]["lut"];
    assert_eq!(lut["name"], "warm-film");
    assert_eq!(
        lut["amount_basis_points"], 6000,
        "the flag is a percentage and the project stores basis points"
    );

    // A name the folder does not hold is refused, with a message that says where
    // the file has to go, and the table that was already there survives.
    let missing = cli(path_args(
        &["timeline", "set-clip-visual"],
        "--project",
        &project_path,
        &["--clip", &clip_id, "--lut", "not-here", "--json"],
    ));
    assert!(!missing.status.success(), "a missing table must be refused");
    let message = format!(
        "{}{}",
        String::from_utf8_lossy(&missing.stdout),
        String::from_utf8_lossy(&missing.stderr)
    );
    assert!(
        message.contains("lut folder"),
        "the refusal must say where the file belongs: {message}"
    );
    let (unchanged, _) = json_success(path_args(
        &["timeline", "clips"],
        "--project",
        &project_path,
        &["--track", &track, "--json"],
    ));
    assert_eq!(
        unchanged["timeline_clip_page_v2"]["items"][0]["settings"]["value"]["lut"]["name"],
        "warm-film",
        "a refused write must not clear the table that was already there"
    );
}

#[test]
fn a_tone_curve_is_stored_as_the_shape_that_was_drawn() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    create_project(&project_path, "Curve round trip");
    let srt_path = directory.0.join("one.srt");
    fs::write(
        &srt_path,
        "1\n00:00:00,000 --> 00:00:06,000\nA caption to grade.\n\n",
    )
    .unwrap();
    let (imported, _) = json_success(path_args(
        &["timeline", "import-captions"],
        "--project",
        &project_path,
        &["--file", srt_path.to_str().unwrap(), "--json"],
    ));
    assert_eq!(imported["imported"], 1);
    let (tracks, _) = json_success(path_args(
        &["timeline", "tracks"],
        "--project",
        &project_path,
        &["--json"],
    ));
    let track = tracks["timeline_tracks_v2"]
        .as_array()
        .unwrap()
        .iter()
        .find(|track| track["kind"] == "caption")
        .expect("caption track")["track_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (clips, _) = json_success(path_args(
        &["timeline", "clips"],
        "--project",
        &project_path,
        &["--track", &track, "--json"],
    ));
    let clip_id = clips["timeline_clip_page_v2"]["items"][0]["clip_id"]
        .as_str()
        .unwrap()
        .to_owned();

    let (_, _) = json_success(path_args(
        &["timeline", "set-clip-visual"],
        "--project",
        &project_path,
        &[
            "--clip",
            &clip_id,
            "--curve-master",
            "0:0,128:150,255:255",
            "--curve-blue",
            "0:0,255:200",
            "--json",
        ],
    ));

    let (after, _) = json_success(path_args(
        &["timeline", "clips"],
        "--project",
        &project_path,
        &["--track", &track, "--json"],
    ));
    let visual = &after["timeline_clip_page_v2"]["items"][0]["settings"]["value"];
    let master = visual["curves"]["master"]["points"].as_array().unwrap();
    assert_eq!(master.len(), 3);
    assert_eq!(master[1]["input"], 128);
    assert_eq!(master[1]["output"], 150);
    assert_eq!(
        visual["curves"]["blue"]["points"].as_array().unwrap()[1]["output"],
        200,
        "the blue channel keeps its own shape"
    );
    assert_eq!(
        visual["curves"]["red"]["points"].as_array().unwrap()[1]["output"],
        255,
        "a channel that was not named stays linear"
    );

    // A curve that changes nothing is stored as absent rather than as two points
    // that happen to be diagonal.
    let (_, _) = json_success(path_args(
        &["timeline", "set-clip-visual"],
        "--project",
        &project_path,
        &[
            "--clip",
            &clip_id,
            "--curve-master",
            "0:0,255:255",
            "--curve-blue",
            "0:0,255:255",
            "--json",
        ],
    ));
    let (after, _) = json_success(path_args(
        &["timeline", "clips"],
        "--project",
        &project_path,
        &["--track", &track, "--json"],
    ));
    assert!(
        after["timeline_clip_page_v2"]["items"][0]["settings"]["value"]
            .get("curves")
            .is_none_or(|curves| curves.is_null()),
        "an identity curve set must not be stored"
    );

    // A malformed curve says what it wanted, not that arguments were invalid.
    let bad = cli(path_args(
        &["timeline", "set-clip-visual"],
        "--project",
        &project_path,
        &["--clip", &clip_id, "--curve-master", "0:0,128", "--json"],
    ));
    assert!(!bad.status.success());
    let message =
        String::from_utf8_lossy(&bad.stdout).into_owned() + &String::from_utf8_lossy(&bad.stderr);
    assert!(
        message.contains("input:output"),
        "the refusal must say the shape it wanted: {message}"
    );
}

/// A group, its projects and a content branch, as one workflow.
///
/// The workspace manifest could already *hold* groups and lineage; nothing could
/// create them. This walks the whole way a person makes a series: a group, a master
/// inside it, two branches of that master (a vertical cut and an episode), and then
/// checks the four promises the design makes — the branches are independent files
/// with their own identities, the master is untouched by forking, the workspace
/// A workspace can be CREATED by its own verbs, starting from an empty folder.
///
/// The lane below hand-writes `workspace.json` before it calls anything, which is
/// why this defect survived it: a person pointing `or workspace group` at a new
/// folder was told "the workspace file could not be reached", so the only way to
/// create a workspace was to hand-write the file that describes it. Reading must not
/// invent state, but a verb that writes may start one.
#[test]
fn a_workspace_can_be_created_from_an_empty_folder() {
    let directory = TestDirectory::new();
    let root = &directory.0;
    // Nothing here: no manifest, no folders.
    assert!(!root.join("workspace.json").exists());

    let (created, _) = json_success(path_args(
        &["workspace", "group", "--name", "Series B"],
        "--root",
        root,
        &["--json"],
    ));
    assert_eq!(created["created"], "group");
    assert_eq!(created["name"], "Series B");
    assert_eq!(created["path"], "groups/series-b");
    let manifest = root.join("workspace.json");
    assert!(
        manifest.is_file(),
        "a group must create the manifest it writes its record into"
    );
    let written: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&manifest).unwrap()).unwrap();
    assert_eq!(written["workspace"]["groups"][0]["name"], "Series B");
    // The workspace is named after the folder, because the only true name is one a
    // person has not given yet. The assertion names the rule, not this fixture's
    // temporary directory.
    let folder = root.file_name().unwrap().to_str().unwrap();
    assert_eq!(
        written["workspace"]["name"], folder,
        "a created workspace takes the folder's name until someone renames it"
    );
}

/// A group holds a master and two branches that stay independent: the workspace
/// survives being moved, and an edit in a branch does not reach the master.
#[test]
fn a_group_holds_a_master_and_two_branches_that_stay_independent() {
    let directory = TestDirectory::new();
    let root = &directory.0;
    fs::write(
        root.join("workspace.json"),
        r#"{"format":"opencut-reinforced-workspace","schema_version":1,"workspace":{"id":"3f9a2b1c-4d5e-4f6a-8b7c-9d0e1f2a3b4c","name":"Series A","groups":[],"projects":[]}}"#,
    )
    .unwrap();

    let (group, _) = json_success(path_args(
        &[
            "workspace",
            "group",
            "--name",
            "Geometry Series",
            "--tags",
            "series,math",
        ],
        "--root",
        root,
        &["--json"],
    ));
    assert_eq!(group["created"], "group");
    assert_eq!(group["path"], "groups/geometry-series");
    assert!(
        root.join("groups/geometry-series").is_dir(),
        "a group whose folder was not created is one `scan` reports as missing"
    );

    let master = root.join("groups/geometry-series/projects/master/project.orproj");
    let (master_project, _) = json_success(path_args(
        &["project", "create", "--name", "Master 16:9"],
        "--file",
        &master,
        &["--json"],
    ));
    let master_id = master_project["project_id"].as_str().unwrap().to_owned();

    // `--json` must be final, so the root is placed before it rather than after.
    let add_args = paths_args(
        &["workspace", "add", "--group", "Geometry Series"],
        &[("--file", &master), ("--root", root)],
        &["--json"],
    );
    let (added, _) = json_success(add_args);
    assert_eq!(added["added"], "project");
    assert_eq!(
        added["path"], "groups/geometry-series/projects/master/project.orproj",
        "the manifest stores a path relative to itself, which is what makes it movable"
    );

    let portrait = root.join("groups/geometry-series/projects/portrait/project.orproj");
    let episode = root.join("groups/geometry-series/projects/episode-01/project.orproj");
    for (destination, name) in [(&portrait, "Master 9:16"), (&episode, "Episode 01")] {
        let fork_args = paths_args(
            &[
                "workspace",
                "fork",
                "--group",
                "Geometry Series",
                "--name",
                name,
            ],
            &[("--file", &master), ("--to", destination), ("--root", root)],
            &["--json"],
        );
        let (fork, _) = json_success(fork_args);
        assert_eq!(fork["parent"], master_id);
        assert_eq!(fork["parent_revision"], 0);
        assert_ne!(
            fork["project_id"].as_str().unwrap(),
            master_id,
            "a branch must not wear the parent's identity"
        );
        assert!(destination.is_file(), "the branch file must exist");
    }

    let (inspect, _) = json_success(path_args(
        &["workspace", "inspect"],
        "--root",
        root,
        &["--json"],
    ));
    assert_eq!(inspect["project_count"], 3);
    assert_eq!(inspect["groups"][0]["projects"], 3);
    let branches: Vec<_> = inspect["projects"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|project| !project["forked_from"].is_null())
        .collect();
    assert_eq!(
        branches.len(),
        2,
        "both branches record where they came from"
    );

    // The scan is the audit: it re-reads the files and compares recorded identity.
    let (scan, _) = json_success(path_args(
        &["workspace", "scan"],
        "--root",
        root,
        &["--json"],
    ));
    assert_eq!(
        scan["finding_count"], 0,
        "the manifest and the folder must agree, got {}",
        scan["findings"]
    );

    // A branch edits its own file only. This is the promise that separates a
    // content branch from a shared document, so it is asserted rather than assumed.
    let rename = path_args(
        &["project", "rename", "--name", "Portrait short"],
        "--file",
        &portrait,
        &["--json"],
    );
    json_success(rename);
    let (portrait_now, _) = json_success(path_args(
        &["project", "summary"],
        "--file",
        &portrait,
        &["--json"],
    ));
    let (master_now, _) = json_success(path_args(
        &["project", "summary"],
        "--file",
        &master,
        &["--json"],
    ));
    assert_eq!(portrait_now["name"], "Portrait short");
    assert_eq!(
        master_now["name"], "Master 16:9",
        "editing a branch must not reach the master"
    );
    assert_eq!(master_now["project_revision"], 0);

    // A fork never overwrites: the file there may be somebody's work.
    let again = paths_args(
        &["workspace", "fork", "--name", "Again"],
        &[("--file", &master), ("--to", &portrait), ("--root", root)],
        &["--json"],
    );
    assert_cli_error(again, 2, "already exists");

    // The whole workspace is movable, because every path is relative.
    let moved = root.join("moved");
    fs::create_dir_all(&moved).unwrap();
    for entry in fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        if entry.file_name() == "moved" {
            continue;
        }
        let target = moved.join(entry.file_name());
        if entry.path().is_dir() {
            fs::create_dir_all(&target).unwrap();
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).unwrap();
        }
    }
    let (moved_scan, _) = json_success(path_args(
        &["workspace", "scan"],
        "--root",
        &moved,
        &["--json"],
    ));
    assert_eq!(
        moved_scan["finding_count"], 0,
        "a moved workspace must still find its projects, got {}",
        moved_scan["findings"]
    );
}

/// A group is reachable by every name this program gives it.
///
/// Found by an acceptance run: `workspace group --name "Geometry Series"` prints
/// `path: groups/geometry-series`, and `workspace add --group geometry-series` then
/// answered "no group called geometry-series". The program handed out an identifier
/// and refused it one command later. A person holding either string must be able to
/// proceed, and a refusal must name what exists so the next attempt is not a guess.
#[test]
fn a_group_answers_to_the_folder_and_the_id_it_was_printed_with() {
    let directory = TestDirectory::new();
    let root = directory.path();
    json_success(path_args(
        &["workspace", "group", "--name", "Geometry Series"],
        "--root",
        root,
        &["--json"],
    ));
    let (inspect, _) = json_success(path_args(
        &["workspace", "inspect"],
        "--root",
        root,
        &["--json"],
    ));
    let folder = inspect["groups"][0]["path"].as_str().unwrap().to_owned();
    let id = inspect["groups"][0]["id"].as_str().unwrap().to_owned();
    let name = inspect["groups"][0]["name"].as_str().unwrap().to_owned();

    for spelling in [folder.clone(), name.clone(), id.clone()] {
        let project = root
            .join(&folder)
            .join("projects")
            .join(format!("{}.orproj", spelling.replace([' ', '/'], "-")));
        std::fs::create_dir_all(project.parent().unwrap()).unwrap();
        json_success(path_args(
            &["project", "create", "--name", "P"],
            "--file",
            &project,
            &["--json"],
        ));
        let (added, _) = json_success(paths_args(
            &["workspace", "add", "--group", &spelling],
            &[("--file", &project), ("--root", root)],
            &["--json"],
        ));
        assert_eq!(
            added["added"], "project",
            "a group printed as {spelling:?} must be usable as {spelling:?}"
        );
    }

    // A name nobody has must say what does exist, or the next attempt is a guess.
    let missing = cli(paths_args(
        &["workspace", "add", "--group", "No Such Group"],
        &[
            (
                "--file",
                &root.join(&folder).join("projects").join("P.orproj"),
            ),
            ("--root", root),
        ],
        &["--json"],
    ));
    assert!(
        !missing.status.success(),
        "an unknown group must be refused"
    );
    let text = String::from_utf8_lossy(&missing.stdout).to_string()
        + &String::from_utf8_lossy(&missing.stderr);
    assert!(
        text.contains("Geometry Series") && text.contains(&folder),
        "a refusal must name the groups that exist, got {text}"
    );
}

fn copy_tree(from: &Path, to: &Path) {
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            fs::create_dir_all(&target).unwrap();
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// `or export formats` must ask the FFmpeg the product would spawn, and must
/// report its answer rather than a table written from memory.
///
/// The test points `OR_FFMPEG_PATH` at a shell script that answers with a known
/// listing, because the point is not what this machine's FFmpeg carries — it is
/// that the verb reports what it was TOLD by the helper. A hard-coded capability
/// table would pass a check against the real build on a developer machine and lie
/// on a host whose package is narrower, which is exactly the failure the mission
/// warns about.
///
/// **Unix only.** The fake helper is a `/bin/sh` script, and Windows cannot
/// execute one as a program — the verb would report "the helper could not be
/// run", which is a true answer to a different question. Gating the lane is
/// honest about what it covers; the Windows host still exercises the real
/// helper by hand, and that observation is what the evidence page records.
///
/// A code render watches its imports, and the LOOP closes through the real verbs.
///
/// The unit lanes prove the walk; this proves the walk is what `composition record`
/// calls, which is the part that can silently drift back to "the file the person
/// named". It also pins the sentence a person reads, because "palette.py changed since
/// this was rendered" names the file — an answer of "the source changed" would send
/// them to the file that did not change.
#[test]
fn a_code_render_watches_the_files_its_source_imports() {
    let directory = TestDirectory::new();
    let root = directory.0.clone();
    let project = root.join("p.orproj");
    create_project(&project, "Imports");
    // A real clip, because a link names the media item the render went into.
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../or_media/tests/fixtures/tiny.mkv");
    std::fs::copy(&fixture, root.join("out.mp4")).expect("the media fixture");
    let clip = root.join("out.mp4");
    let (added, _) = json_success(paths_args(
        &["media", "add"],
        &[("--project", &project), ("--source", &clip)],
        &["--json"],
    ));
    let media = added["media"]["id"]
        .as_str()
        .expect("the media id")
        .to_owned();
    let source = root.join("render.py");
    std::fs::write(&source, "import palette\n").expect("the source");
    std::fs::write(root.join("palette.py"), "COLOUR = 1\n").expect("the import");

    let output = root.join("link.mp4");
    let (recorded, _) = json_success(paths_args(
        &["composition", "record"],
        &[
            ("--project", &project),
            ("--source", &source),
            ("--output", &output),
        ],
        &["--kind", "code", "--media", &media, "--json"],
    ));
    let id = recorded["id"].as_str().expect("the link id").to_owned();

    let read_state = || {
        let (status, _) = json_success(path_args(
            &["composition", "status"],
            "--project",
            &project,
            &["--id", &id, "--json"],
        ));
        status
    };
    assert_eq!(read_state()["state"], "current");

    // The edit is in the IMPORTED file, so the file the person named is byte-identical.
    std::fs::write(root.join("palette.py"), "COLOUR = 2\n").expect("the edit");
    let stale = read_state();
    assert_eq!(
        stale["state"], "stale",
        "an edit to an imported file must move the row: {}",
        stale["detail"]
    );
    assert!(
        stale["detail"]
            .as_str()
            .unwrap_or_default()
            .contains("palette.py"),
        "the sentence names the file that changed, not the one that did not: {}",
        stale["detail"]
    );
}

#[cfg(unix)]
#[test]
fn export_formats_reports_what_the_ffmpeg_helper_actually_says() {
    let directory = TestDirectory::new();
    let helper = directory.0.join("fake-ffmpeg");
    // A minimal POSIX script: `-muxers` and `-encoders` must each print their own
    // table, which is also how the shipped build behaves.
    let script = "\
#!/bin/sh
case \"$2\" in
  -muxers)
    printf 'Formats:\\n D.. = Demuxing supported\\n .E. = Muxing supported\\n ..d = Is a device\\n ---\\n  E  matroska        Matroska\\n  E  wav             WAV\\n'
    ;;
  -encoders)
    printf 'Encoders:\\n V..... = Video\\n A..... = Audio\\n ------\\n V....D ffv1              FFmpeg codec #1\\n A....D pcm_s16le         PCM\\n'
    ;;
esac
";
    fs::write(&helper, script).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(&helper).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&helper, permissions).unwrap();
    }
    let output = Command::new(env!("CARGO_BIN_EXE_or"))
        .env("OR_FFMPEG_PATH", &helper)
        .args(["export", "formats", "--json"])
        .output()
        .expect("run or export formats");
    assert!(
        output.status.success(),
        "export formats refused: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).expect("json");
    // Schema 2 added provenance: a report that does not say WHICH program answered
    // describes a build nobody can identify.
    assert_eq!(report["schema_version"], 2);
    assert_eq!(
        report["provenance"], "override",
        "the lane named the helper through OR_FFMPEG_PATH, so that is the provenance"
    );
    assert_eq!(report["packaged"], false);
    assert_eq!(
        report["muxers"],
        serde_json::json!(["matroska", "wav"]),
        "the verb must report the helper's own container list"
    );
    assert_eq!(
        report["video_encoders"],
        serde_json::json!(["ffv1"]),
        "a helper with one video encoder must report one"
    );
    assert_eq!(report["audio_encoders"], serde_json::json!(["pcm_s16le"]));
    // The three shipped profiles are named even when this helper cannot serve
    // them: a caller asking "can I export WebM" needs "no, missing libvpx-vp9"
    // rather than silence.
    let profiles = report["profiles"].as_array().expect("profiles");
    assert_eq!(profiles.len(), 3);
    let lossless = profiles
        .iter()
        .find(|row| row["profile"] == "matroska_ffv1_pcm_s16le")
        .expect("lossless row");
    assert_eq!(lossless["available"], true, "ffv1 + pcm_s16le are present");
    let webm = profiles
        .iter()
        .find(|row| row["profile"] == "webm_vp9_opus")
        .expect("webm row");
    assert_eq!(webm["available"], false);
    assert!(
        webm["missing"]
            .as_array()
            .unwrap()
            .iter()
            .any(|name| name == "libvpx-vp9"),
        "an unavailable profile must name what it is missing: {webm}"
    );
}

/// A helper that cannot be run is a reported failure with its own code, not a
/// capability table full of `false`.
#[test]
fn export_formats_reports_a_missing_helper_as_its_own_failure() {
    let directory = TestDirectory::new();
    let missing = directory.0.join("no-such-ffmpeg");
    let output = Command::new(env!("CARGO_BIN_EXE_or"))
        .env("OR_FFMPEG_PATH", &missing)
        .args(["export", "formats", "--json"])
        .output()
        .expect("run or export formats");
    assert!(!output.status.success());
    let error: Value = serde_json::from_slice(&output.stdout).expect("json error");
    let error = &error["error"];
    assert_eq!(error["category"], "ffmpeg_build");
    assert_eq!(
        error["code"], "CLEANUP_BACKEND_UNAVAILABLE",
        "a missing helper must not be reported as a codec gap"
    );
}

/// A sequence is chosen by NAME, because the folder it writes carries no
/// extension for the destination rule to read.
///
/// This lane exists for a real disagreement: the GUI suggested
/// `episode-frames`, and the CLI refused it for not ending in `.png`. Two rules
/// about one destination meant the format was reachable from one surface and
/// not the other, and the surface that refused it was the one an agent drives.
#[test]
fn a_sequence_destination_is_named_rather_than_given_a_dotted_folder() {
    let directory = TestDirectory::new();
    let project = directory.project_path();
    assert!(
        cli(paths_args(
            &["project", "create"],
            &[("--file", &project)],
            &["--name", "Sequence", "--json"],
        ))
        .status
        .success()
    );
    let attach = std::env::temp_dir().join("never.json");
    // Built from the scratch folder rather than written as a Unix literal: a
    // `/tmp/...` path is RELATIVE on Windows, so the absolute-path check fired
    // before the check this lane exists for and the assertion passed for the
    // wrong reason on that host.
    let folder = directory.project_path().with_file_name("episode-frames");
    // A folder name with no dot at all: naming the profile is what makes it
    // legal, and the refusal that follows is about the DESCRIPTOR, not the
    // destination, which is how this lane proves the destination was accepted.
    assert_cli_error(
        paths_args(
            &["export", "start"],
            &[("--attach", &attach), ("--destination", &folder)],
            &["--profile", "png", "--json"],
        ),
        5,
        "endpoint",
    );
    // And the same destination without a profile is still a usage error that
    // names the way out.
    assert_cli_error(
        paths_args(
            &["export", "start"],
            &[("--attach", &attach), ("--destination", &folder)],
            &["--json"],
        ),
        2,
        "--profile must name the format",
    );
}

/// A real clip on a video track, from a fixture the decoder can actually read.
///
/// The probe stub the other lanes use answers with a 16 by 16 ffv1 document it
/// never writes, which is fine for a project-shaped assertion and useless here:
/// following a picture decodes it, so this lane needs a file with pixels in it.
fn decodable_clip(project: &Path, fixture: &str) -> (MediaId, TrackId, ClipId) {
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../or_media/tests/fixtures")
        .join(fixture);
    // A frame rate is what the walk samples at; without one there is nothing to
    // sample and the verb refuses rather than inventing 24.
    json_success(timeline_args(
        project,
        &["set-frame-rate", "--rate", "24/1"],
    ));
    let (media, _) = json_success(path_args(
        &["media", "add"],
        "--project",
        project,
        &["--source", source.to_str().unwrap(), "--json"],
    ));
    let media_id: MediaId = media["media"]["id"]
        .as_str()
        .expect("an imported media id")
        .parse()
        .expect("a media id");
    let track_id = TrackId::generate();
    add_track(project, "video", track_id);
    let (clip, _) = json_success(timeline_args(
        project,
        &[
            "insert-clip",
            "--track",
            &track_id.to_string(),
            "--media",
            &media_id.to_string(),
            "--at",
            "0/1",
            "--source-start",
            "0/1",
            "--duration",
            "1/2",
        ],
    ));
    let clip_id: ClipId = clip["clip_id"]
        .as_str()
        .expect("an inserted clip id")
        .parse()
        .expect("a clip id");
    (media_id, track_id, clip_id)
}

/// The position channel the walk wrote, read from the saved file.
fn followed_channel(project: &Path, track_id: TrackId, clip_id: ClipId) -> ClipSettings {
    let project = load_project_file(project).unwrap();
    let clip = project
        .timeline()
        .tracks()
        .iter()
        .find(|track| track.id() == track_id)
        .unwrap()
        .clips()
        .iter()
        .find(|clip| clip.id() == clip_id)
        .unwrap();
    clip.settings().clone()
}

#[test]
fn headless_follow_motion_writes_position_keyframes_to_the_file() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    create_project(&path, "Follow");
    let (_, track_id, clip_id) = decodable_clip(&path, "long720_h264_aac.mp4");

    let (value, _) = json_success(timeline_args(
        &path,
        &["follow-motion", "--clip", &clip_id.to_string()],
    ));
    assert_eq!(value["clip_id"], clip_id.to_string());
    assert_eq!(value["steady"], false);
    assert_eq!(value["source_width"], 1280);
    assert_eq!(value["source_height"], 720);
    assert_eq!(value["gaps"], 0);
    // Twelve frames of a half-second clip at 24 fps, plus the sample at its end:
    // the walk measures the frame after the first against the first, so a clip
    // of thirteen instants has thirteen measurements.
    assert_eq!(value["measured_frames"], 13);
    // The fixture is a still graphic, so the honest answer is a flat channel —
    // and it is written as one rather than refused. A verb that treated "the
    // picture did not move" as a failure would make a locked-off shot unusable.
    assert!(value["moved_pixels_x"].as_f64().unwrap().abs() < 2.0);

    let ClipSettings::Visual(visual) = followed_channel(&path, track_id, clip_id) else {
        panic!("a video clip carries visual settings");
    };
    assert!(
        !visual.animation.x_milli_canvas.keyframes.is_empty(),
        "the walk must reach the file, not just the reply"
    );
    assert_eq!(visual.animation.x_milli_canvas.keyframes.len(), 13);
    assert_eq!(
        visual.animation.x_milli_canvas.keyframes[0].at,
        RationalTime::ZERO
    );
    // Only position is animated: the walk has nothing to say about scale, and a
    // channel it left empty is a channel `sample_at` still takes from settings.
    assert!(visual.animation.opacity_basis_points.keyframes.is_empty());
    assert!(visual.animation.scale_x_milli.keyframes.is_empty());
}

#[test]
fn headless_steady_shot_marks_the_walk_as_a_stabilisation() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    create_project(&path, "Steady");
    let (_, track_id, clip_id) = decodable_clip(&path, "long720_h264_aac.mp4");

    let (value, _) = json_success(timeline_args(
        &path,
        &[
            "steady-shot",
            "--clip",
            &clip_id.to_string(),
            "--stride",
            "2",
        ],
    ));
    assert_eq!(value["steady"], true);
    // A stride of two samples every other frame; the reply says how many the
    // walk actually took rather than how many the clip holds.
    assert_eq!(value["measured_frames"], 7);

    let ClipSettings::Visual(visual) = followed_channel(&path, track_id, clip_id) else {
        panic!("a video clip carries visual settings");
    };
    assert!(!visual.animation.y_milli_canvas.keyframes.is_empty());
}

#[test]
fn headless_follow_motion_refuses_an_attached_project() {
    // The decoder lives in the application process, and `ApplicationRequest`
    // has no "measure this clip" variant: a verb that quietly opened its own
    // host beside a running app would be two writers on one file.
    let directory = TestDirectory::new();
    let path = directory.project_path();
    create_project(&path, "Attached");
    let clip_id = ClipId::generate();
    assert_cli_error(
        path_args(
            &["timeline", "follow-motion"],
            "--attach",
            &path,
            &["--clip", &clip_id.to_string(), "--json"],
        ),
        2,
        "needs the decoder",
    );
}

#[test]
fn headless_follow_motion_refuses_a_clip_with_no_picture() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    create_project(&path, "No picture");
    let track_id = TrackId::generate();
    let clip_id = ClipId::generate();
    add_track(&path, "text", track_id);
    insert_text_clip(&path, track_id, clip_id, "0/1", "2/1", "Title");
    assert_cli_error(
        timeline_args(&path, &["follow-motion", "--clip", &clip_id.to_string()]),
        2,
        "applies to video clips",
    );
}

/// A real, probeable one-second WAV, so `media add` accepts the clip a render lands in.
fn write_refresh_wav(path: &Path) {
    let rate = 48_000u32;
    let frames = rate;
    let data_bytes = frames * 4;
    let mut bytes = Vec::with_capacity(44 + data_bytes as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&(rate * 4).to_le_bytes());
    bytes.extend_from_slice(&4u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_bytes.to_le_bytes());
    for _ in 0..frames {
        bytes.extend_from_slice(&0i16.to_le_bytes());
        bytes.extend_from_slice(&0i16.to_le_bytes());
    }
    fs::write(path, bytes).expect("write the wav");
}

#[test]
fn motion_publish_refreshes_a_render_whose_source_moved() {
    let directory = TestDirectory::new();
    let project_path = directory.project_path();
    create_project(&project_path, "Refresh");
    // A media item for the render to land in, added through the verb and BEFORE the
    // host opens the project: a render names a clip, and the render into a clip this
    // project does not hold is refused.
    let clip_source = directory.0.join("clip.wav");
    write_refresh_wav(&clip_source);
    let mut add_args = path_args(&["media", "add"], "--project", &project_path, &[]);
    add_args.extend(words(&["--source"]));
    add_args.push(clip_source.as_os_str().to_owned());
    add_args.push("--json".into());
    let (added, _) = json_success(add_args);
    let media_id = added["media"]["id"]
        .as_str()
        .or_else(|| added["media"]["media_id"].as_str())
        .expect("the import answers the item it created")
        .to_owned();

    let descriptor = directory.0.join("endpoint.json");
    let session = ProjectFileSession::open(&project_path).unwrap();
    let _host = LiveProjectHost::start_with_handlers(
        session,
        Some(&descriptor),
        None,
        Some(Arc::new(FixtureMaterializer)),
    )
    .unwrap();

    let source = directory.0.join("motion/scene.js");
    fs::create_dir_all(directory.0.join("motion")).unwrap();
    fs::write(&source, b"draw(1);\n").unwrap();
    let output = directory.0.join("out/scene.mkv");
    fs::create_dir_all(directory.0.join("out")).unwrap();
    let mut record_args = path_args(&["composition", "record"], "--project", &project_path, &[]);
    record_args.extend(words(&["--source"]));
    record_args.push(source.as_os_str().to_owned());
    record_args.extend(words(&["--kind", "code", "--media", &media_id, "--output"]));
    record_args.push(output.as_os_str().to_owned());
    record_args.push("--json".into());
    let (recorded, _) = json_success(record_args);
    let link_id = recorded["id"].as_str().unwrap().to_owned();

    // Nothing has moved, so a refresh has nothing to render — and it SAYS so rather
    // than writing the same file again and reporting a change.
    let mut current_args = path_args(&["composition", "refresh"], "--project", &project_path, &[]);
    current_args.extend(words(&["--attach"]));
    current_args.push(descriptor.as_os_str().to_owned());
    current_args.extend(words(&["--id", &link_id, "--json"]));
    let current = cli(current_args);
    assert!(
        !current.status.success(),
        "refreshing a current render must be refused: {}",
        String::from_utf8_lossy(&current.stdout)
    );
    let refusal: Value = serde_json::from_slice(&current.stdout).expect("a JSON refusal");
    let message = refusal["error"]["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("has not moved"),
        "the refusal must say why there is nothing to render: {message}"
    );
    assert!(!output.exists(), "a refused refresh must write no file");

    // Edit the source: the row goes stale, and a refresh renders it again.
    fs::write(&source, b"draw(2);\n").unwrap();
    let mut stale_args = path_args(&["composition", "status"], "--project", &project_path, &[]);
    stale_args.extend(words(&["--id", &link_id, "--json"]));
    let (stale, _) = json_success(stale_args.clone());
    assert_eq!(stale["state"], serde_json::json!("stale"));

    let mut refresh_args = path_args(&["composition", "refresh"], "--project", &project_path, &[]);
    refresh_args.extend(words(&["--attach"]));
    refresh_args.push(descriptor.as_os_str().to_owned());
    refresh_args.extend(words(&["--id", &link_id, "--json"]));
    let (refreshed, _) = json_success(refresh_args);
    assert_eq!(refreshed["refreshed"][0]["id"], serde_json::json!(link_id));
    assert!(
        output.is_file(),
        "the refresh must have written the render the link names"
    );

    // The row is CURRENT again, and it is current about the file that was just
    // written: a refresh that rendered but did not re-record would report stale
    // forever, which is the failure mode that makes a refresh button useless.
    let (after, _) = json_success(stale_args.clone());
    assert_eq!(
        after["state"],
        serde_json::json!("current"),
        "a refreshed link must be current again: {after}"
    );

    // And the ledger records that the render happened: editing again goes stale,
    // which proves the digest was recomputed rather than left alone.
    fs::write(&source, b"draw(3);\n").unwrap();
    let (stale_again, _) = json_success(stale_args);
    assert_eq!(stale_again["state"], serde_json::json!("stale"));

    // A SWEEP re-renders everything that moved and leaves the rest alone, which is
    // the shape `--all` has to have: a project with one stale link and one current
    // one must render the first and account for the second, not fail on it.
    // A link is keyed by the media item it renders into, so a second link needs a
    // second clip: recording two renders into one clip replaces the first, which is
    // the rule that keeps a re-record from adding a row.
    let second_clip = directory.0.join("clip-two.wav");
    write_refresh_wav(&second_clip);
    let mut second_add = path_args(&["media", "add"], "--project", &project_path, &[]);
    second_add.extend(words(&["--source"]));
    second_add.push(second_clip.as_os_str().to_owned());
    second_add.push("--json".into());
    let (second_media, _) = json_success(second_add);
    let second_media_id = second_media["media"]["id"]
        .as_str()
        .or_else(|| second_media["media"]["media_id"].as_str())
        .expect("the import answers the item it created")
        .to_owned();

    let resting = directory.0.join("motion/resting.js");
    fs::write(&resting, b"draw(9);\n").unwrap();
    let resting_output = directory.0.join("out/resting.mkv");
    let mut second_args = path_args(&["composition", "record"], "--project", &project_path, &[]);
    second_args.extend(words(&["--source"]));
    second_args.push(resting.as_os_str().to_owned());
    second_args.extend(words(&[
        "--kind",
        "code",
        "--media",
        &second_media_id,
        "--output",
    ]));
    second_args.push(resting_output.as_os_str().to_owned());
    second_args.push("--json".into());
    let (second, _) = json_success(second_args);
    assert_eq!(second["composition_count"], serde_json::json!(2));

    let mut sweep_args = path_args(&["composition", "refresh"], "--project", &project_path, &[]);
    sweep_args.extend(words(&["--attach"]));
    sweep_args.push(descriptor.as_os_str().to_owned());
    sweep_args.extend(words(&["--all", "--json"]));
    let (swept, _) = json_success(sweep_args);
    assert_eq!(
        swept["refreshed"].as_array().map(Vec::len),
        Some(1),
        "a sweep must render the link that moved, and only that one: {swept}"
    );
    assert_eq!(
        swept["refreshed"][0]["id"],
        serde_json::json!(link_id),
        "and it must be the one whose source moved"
    );
    assert_eq!(
        swept["skipped"].as_array().map(Vec::len),
        Some(1),
        "the link that did not move must be accounted for rather than rendered: {swept}"
    );
    let skipped_message = swept["skipped"][0]["detail"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(
        skipped_message.contains("has not moved"),
        "a skipped row must say why it was left alone, and it reads {skipped_message:?}"
    );
    assert!(
        !resting_output.is_file(),
        "a sweep must not write a file for a link that needed no render"
    );

    // A sweep over a project where nothing moved is a sweep with nothing to do, not a
    // failure: that is the only moment a person reaches for it.
    let (swept_again, _) = json_success(
        path_args(&["composition", "refresh"], "--project", &project_path, &[])
            .into_iter()
            .chain(words(&["--attach"]))
            .chain(std::iter::once(descriptor.as_os_str().to_owned()))
            .chain(words(&["--all", "--json"]))
            .collect::<Vec<OsString>>(),
    );
    assert_eq!(
        swept_again["refreshed"].as_array().map(Vec::len),
        Some(0),
        "a second sweep has nothing to render: {swept_again}"
    );
    assert!(
        swept_again["message"]
            .as_str()
            .unwrap_or_default()
            .contains("No render has moved on"),
        "and it says so: {swept_again}"
    );
}

#[test]
fn a_compound_clip_can_be_placed_and_is_refused_when_it_names_nothing() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    create_project(&path, "Compound");

    let mut track_args = path_args(
        &["timeline", "add-track"],
        "--project",
        &path,
        &["--kind", "video"],
    );
    track_args.push("--json".into());
    let (track, _) = json_success(track_args);
    let track_id = track["track_id"]
        .as_str()
        .expect("the track is named")
        .to_owned();

    let mut create_args = path_args(
        &["timeline", "add-sequence"],
        "--project",
        &path,
        &["--name", "Inner"],
    );
    create_args.push("--json".into());
    let (created, _) = json_success(create_args);
    let sequence_id = created["sequence_id"]
        .as_str()
        .expect("the sequence is named")
        .to_owned();

    let mut insert_args = path_args(
        &["timeline", "insert-compound"],
        "--project",
        &path,
        &[
            "--track",
            &track_id,
            "--sequence",
            &sequence_id,
            "--at",
            "0/1",
            "--duration",
            "2/1",
        ],
    );
    insert_args.push("--json".into());
    let (inserted, _) = json_success(insert_args);
    assert_eq!(
        inserted["command"]["command_id"],
        "timeline.clip.insert_content"
    );
    let clip_id = inserted["clip_id"]
        .as_str()
        .expect("the clip is named")
        .to_owned();

    // The sequence a compound clip draws cannot be removed. The refusal names the
    // clip rather than leaving a project the encoder would reject.
    let mut remove_args = path_args(
        &["timeline", "remove-sequence"],
        "--project",
        &path,
        &["--id", &sequence_id],
    );
    remove_args.push("--json".into());
    let output = cli(remove_args);
    assert!(!output.status.success());
    let failure: Value = serde_json::from_slice(&output.stdout).expect("a JSON refusal");
    assert_eq!(failure["error"]["code"], "TIMELINE_SEQUENCE_IN_USE");
    // The refusal says a clip still draws the sequence. It cannot say WHICH clip:
    // `OperationError` carries a code and a revision conflict and nothing else, so a
    // per-refusal payload would be a change to the error type every command shares.
    // The person has the clip on screen, and the sequence cannot be removed until it
    // is deleted or re-pointed either way.
    assert!(
        failure["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("compound clip")),
        "the refusal must say what is in the way: {failure}"
    );
    assert!(!clip_id.is_empty(), "the inserted clip was named");
}

#[test]
fn timeline_sequences_are_created_listed_and_removed() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    create_project(&path, "Sequences");

    let mut create_args = path_args(
        &["timeline", "add-sequence"],
        "--project",
        &path,
        &[
            "--name",
            "Shot A",
            "--rate",
            "24/1",
            "--canvas",
            "1920x1080",
        ],
    );
    create_args.push("--json".into());
    let (created, _) = json_success(create_args);
    assert_eq!(
        created["command"]["command_id"],
        "timeline.sequences.create"
    );
    let sequence_id = created["sequence_id"]
        .as_str()
        .expect("the answer names the sequence")
        .to_owned();

    let mut list_args = path_args(&["timeline", "sequences"], "--project", &path, &[]);
    list_args.push("--json".into());
    let (listed, _) = json_success(list_args);
    let rows = listed["project_sequences"]
        .as_array()
        .or_else(|| listed["sequences"].as_array())
        .expect("a list of sequences");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["id"], sequence_id.as_str());
    assert_eq!(rows[0]["name"], "Shot A");
    assert_eq!(rows[0]["tracks"], 0);
    assert_eq!(rows[0]["clips"], 0);

    let mut remove_args = path_args(
        &["timeline", "remove-sequence"],
        "--project",
        &path,
        &["--id", &sequence_id],
    );
    remove_args.push("--json".into());
    let (removed, _) = json_success(remove_args);
    assert_eq!(
        removed["command"]["command_id"],
        "timeline.sequences.remove"
    );

    let mut after_args = path_args(&["timeline", "sequences"], "--project", &path, &[]);
    after_args.push("--json".into());
    let (after, _) = json_success(after_args);
    let rows = after["project_sequences"]
        .as_array()
        .or_else(|| after["sequences"].as_array())
        .expect("a list of sequences");
    assert!(rows.is_empty());
}

/// A sequence's name is what a person picks a shot by, so it is changeable after creation.
///
/// The verb exists because a name typed once was permanent: a project with three attempts at
/// the same shot held "Shot A", "Shot A" and "Shot A", and a picker cannot tell them apart.
#[test]
fn timeline_a_sequence_can_be_renamed_after_it_is_created() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    create_project(&path, "Renamed");

    let mut create_args = path_args(
        &["timeline", "add-sequence"],
        "--project",
        &path,
        &[
            "--name",
            "Shot A",
            "--rate",
            "24/1",
            "--canvas",
            "1920x1080",
        ],
    );
    create_args.push("--json".into());
    let (created, _) = json_success(create_args);
    let sequence_id = created["sequence_id"]
        .as_str()
        .expect("the answer names the sequence")
        .to_owned();

    let mut rename_args = path_args(
        &["timeline", "rename-sequence"],
        "--project",
        &path,
        &["--id", &sequence_id, "--name", "  Opening shot  "],
    );
    rename_args.push("--json".into());
    let (renamed, _) = json_success(rename_args);
    assert_eq!(
        renamed["command"]["command_id"],
        "timeline.sequences.rename"
    );

    let mut list_args = path_args(&["timeline", "sequences"], "--project", &path, &[]);
    list_args.push("--json".into());
    let (listed, _) = json_success(list_args);
    let rows = listed["project_sequences"]
        .as_array()
        .or_else(|| listed["sequences"].as_array())
        .expect("a list of sequences");
    // Trimmed, and the id did not move: a name is not an identity here.
    assert_eq!(rows[0]["name"], "Opening shot");
    assert_eq!(rows[0]["id"], sequence_id.as_str());

    // A blank name answers the sentence that says what a name has to be, not the shared one.
    let mut blank_args = path_args(
        &["timeline", "rename-sequence"],
        "--project",
        &path,
        &["--id", &sequence_id, "--name", "   "],
    );
    blank_args.push("--json".into());
    let output = cli(blank_args);
    assert!(!output.status.success());
    assert!(output.stderr.is_empty());
    let failure: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        failure["error"]["code"], "TIMELINE_SEQUENCE_NAME_INVALID",
        "a blank rename: {failure}"
    );
}

/// A WGSL shader a person writes is checked before it can reach a project.
///
/// The check is a verb rather than a GUI-only path because the refusal has to be
/// inspectable: a person writing a shader needs the reason and an agent needs the
/// code. This walks both ends — an accepted shader reports what it binds, and a
/// refused one answers exit 4 with a `USER_SHADER_*` code rather than a render
/// failure discovered later.
#[test]
fn effects_check_shader_accepts_a_drawing_and_refuses_the_rest() {
    let directory = TestDirectory::new();
    let accepted = directory.path().join("tint.wgsl");
    fs::write(
        &accepted,
        r#"
@group(0) @binding(0) var picture: texture_2d<f32>;
struct Params { amount: vec4<f32> }
@group(0) @binding(1) var<uniform> params: Params;
@fragment
fn fs_main(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let texel = textureLoad(picture, vec2<i32>(i32(at.x), i32(at.y)), 0);
    return vec4<f32>(texel.rgb * params.amount.x, texel.a);
}
"#,
    )
    .unwrap();
    let mut args = vec![
        "effects".into(),
        "check-shader".into(),
        "--source".into(),
        accepted.clone().into(),
        "--json".into(),
    ];
    let (answer, _) = json_success(args.clone());
    assert_eq!(answer["accepted"], true);
    let bindings = answer["bindings"].as_array().expect("bindings");
    assert_eq!(bindings.len(), 2);
    assert_eq!(bindings[0]["kind"], "texture");
    assert_eq!(bindings[1]["kind"], "uniform");

    // A shader that writes memory is not a shader that draws, and the refusal says
    // which rule it broke rather than that the render failed.
    let refusing = directory.path().join("writes.wgsl");
    fs::write(
        &refusing,
        "@group(0) @binding(0) var<storage, read_write> scratch: array<f32>;\n\
         @fragment\n\
         fn fs_main() -> @location(0) vec4<f32> { scratch[0] = 1.0; return vec4<f32>(1.0); }\n",
    )
    .unwrap();
    args[3] = refusing.into();
    let output = cli(args);
    assert_eq!(output.status.code(), Some(4), "{output:?}");
    let failure: Value = serde_json::from_slice(&output.stdout).expect("a JSON refusal");
    assert_eq!(
        failure["error"]["code"], "USER_SHADER_OUTSIDE_CONTRACT",
        "{failure}"
    );
}

/// A shader can be drawn over a picture, and what comes back is a PNG of the same size.
///
/// The check verb proves a source is legal; only a draw proves the renderer can run it.
/// The picture is deliberately the renderer's own reference, so the lane needs no fixture
/// file and no host-specific image.
#[test]
fn effects_render_shader_writes_a_picture_of_the_requested_size() {
    let directory = TestDirectory::new();
    let source = directory.path().join("half-green.wgsl");
    fs::write(
        &source,
        "@group(0) @binding(0) var picture: texture_2d<f32>;\n\
         @fragment\n\
         fn fs_main(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {\n\
             let texel = textureLoad(picture, vec2<i32>(i32(at.x), i32(at.y)), 0);\n\
             return vec4<f32>(texel.r, texel.g * 0.5, texel.b, texel.a);\n\
         }\n",
    )
    .unwrap();
    let output_path = directory.path().join("drawn.png");
    let args = vec![
        "effects".into(),
        "render-shader".into(),
        "--source".into(),
        source.clone().into(),
        "--output".into(),
        output_path.clone().into(),
        "--width".into(),
        "48".into(),
        "--height".into(),
        "32".into(),
        "--json".into(),
    ];
    // Not `json_success`: the device writes `error: XDG_RUNTIME_DIR is invalid or not set
    // in the environment.` to stderr on a headless host, and that assertion is about OUR
    // output rather than wgpu's. The exit status and the JSON body are checked here.
    let drawn = cli(args.clone());
    assert!(
        drawn.status.success(),
        "stdout: {}, stderr: {}",
        String::from_utf8_lossy(&drawn.stdout),
        String::from_utf8_lossy(&drawn.stderr)
    );
    let answer: Value = serde_json::from_slice(&drawn.stdout).expect("a JSON answer");
    assert_eq!(answer["width"], 48);
    assert_eq!(answer["height"], 32);
    let written = fs::read(&output_path).expect("the picture was written");
    assert_eq!(
        written.len(),
        answer["bytes_written"].as_u64().unwrap() as usize
    );
    // A PNG, and one a decoder accepts: the bytes start with the signature and the
    // decoded size matches what the verb promised.
    assert!(written.starts_with(&[0x89, b'P', b'N', b'G']), "not a PNG");
    let decoded = or_render::decode_png(&output_path).expect("the drawn picture");
    assert_eq!((decoded.width(), decoded.height()), (48, 32));

    // And a shader the contract refuses is refused BY THIS VERB, with the shader's own
    // code — a person debugging a shader sees the same reason here as in the check.
    let bad = directory.path().join("bad.wgsl");
    fs::write(&bad, "@fragment fn fs_main() -> @location(0) vec4<f32> {").unwrap();
    let mut refusing = args;
    refusing[3] = bad.into();
    refusing[5] = directory.path().join("never.png").into();
    let output = cli(refusing);
    assert_eq!(output.status.code(), Some(4), "{output:?}");
    let failure: Value = serde_json::from_slice(&output.stdout).expect("a JSON refusal");
    assert_eq!(
        failure["error"]["code"], "USER_SHADER_UNREADABLE",
        "{failure}"
    );
}

/// A shader that declares a uniform must be drawable WITH values, through the verb.
///
/// The verb passed an empty parameter slice for its first year: every parameterised
/// shader drew with all zeros and the verb reported success, which is the shape of bug
/// that no amount of "the file was written" can see. A shader whose output depends on a
/// uniform is the only fixture that catches it, so this lane pairs two draws that differ
/// only in `--parameter` and requires the pictures to differ.
#[test]
fn effects_render_shader_passes_its_parameters_to_the_shader() {
    let directory = TestDirectory::new();
    let shader_path = directory.path().join("gain.wgsl");
    fs::write(
        &shader_path,
        // A STRUCT, not a bare `f32`: the checker classifies a binding by its type, and
        // only a struct is a uniform block. A scalar there is refused as outside the
        // contract, which is the right answer — the buffer holds sixteen floats and a
        // shader that wants one of them addresses it as a member.
        "struct Gains { gain: f32 }\n\
         @group(0) @binding(0) var picture: texture_2d<f32>;\n\
         @group(0) @binding(1) var<uniform> params: Gains;\n\
         @fragment fn fs_main(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {\n\
           let texel = textureLoad(picture, vec2<i32>(i32(at.x), i32(at.y)), 0);\n\
           return vec4<f32>(clamp(texel.rgb * params.gain, vec3<f32>(0.0), vec3<f32>(1.0)), texel.a);\n\
         }\n",
    )
    .expect("the shader was written");

    let draw = |gain: &str, name: &str| -> Vec<u8> {
        let output_path = directory.path().join(name);
        let args: Vec<std::ffi::OsString> = vec![
            "effects".into(),
            "render-shader".into(),
            "--source".into(),
            shader_path.display().to_string().into(),
            "--output".into(),
            output_path.display().to_string().into(),
            "--width".into(),
            "24".into(),
            "--height".into(),
            "16".into(),
            "--parameter".into(),
            gain.into(),
            "--json".into(),
        ];
        let drawn = cli(args);
        assert!(
            drawn.status.success(),
            "--parameter {gain} failed: {}",
            String::from_utf8_lossy(&drawn.stderr)
        );
        fs::read(&output_path).expect("the picture was written")
    };

    // Run twice with the same value first: the fixture has to be stable before a
    // difference between two values can mean anything.
    let dark = draw("0.25", "dark.png");
    let dark_again = draw("0.25", "dark-again.png");
    assert_eq!(
        dark, dark_again,
        "the same parameter must draw the same picture"
    );

    // A gain of one draws the reference picture; a quarter draws it darker. If the verb
    // dropped the parameter, BOTH would draw as a zero gain — a black frame — and the
    // two files would be identical.
    let full = draw("1.0", "full.png");
    assert_ne!(
        full, dark,
        "a gain of 1.0 and a gain of 0.25 drew the same bytes, so --parameter never reached the shader"
    );
}

/// A shader can be added, listed, edited and removed from the command line.
///
/// The library is the project's, not the file's: a shader added here is what a layer
/// names, so the verbs have to reach the same registry the renderer reads.
#[test]
fn timeline_shaders_are_added_listed_edited_and_removed() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    create_project(&path, "Shaders");
    let source = directory.path().join("fade.wgsl");
    fs::write(
        &source,
        "@fragment\nfn fs_main() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }\n",
    )
    .unwrap();

    let mut add_args = path_args(
        &["timeline", "add-shader"],
        "--project",
        &path,
        &[
            "--name",
            "Warm fade",
            "--source",
            source.to_str().expect("a UTF-8 path"),
        ],
    );
    add_args.push("--json".into());
    let (added, _) = json_success(add_args);
    assert_eq!(added["command"]["command_id"], "shader.add");
    let shader_id = added["shader_id"]
        .as_str()
        .expect("the answer names the shader")
        .to_owned();

    let mut list_args = path_args(&["timeline", "shaders"], "--project", &path, &[]);
    list_args.push("--json".into());
    let (listed, _) = json_success(list_args);
    let rows = listed["shaders"].as_array().expect("a list of shaders");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["name"], "Warm fade");
    assert_eq!(
        rows[0]["source"],
        "@fragment\nfn fs_main() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }\n"
    );

    let edited = directory.path().join("cool.wgsl");
    fs::write(
        &edited,
        "@fragment\nfn fs_main() -> @location(0) vec4<f32> { return vec4<f32>(0.0); }\n",
    )
    .unwrap();
    let mut set_args = path_args(
        &["timeline", "set-shader"],
        "--project",
        &path,
        &[
            "--id",
            &shader_id,
            "--name",
            "Cool fade",
            "--source",
            edited.to_str().expect("a UTF-8 path"),
        ],
    );
    set_args.push("--json".into());
    let (updated, _) = json_success(set_args);
    assert_eq!(updated["command"]["command_id"], "shader.update");

    let mut remove_args = path_args(
        &["timeline", "remove-shader"],
        "--project",
        &path,
        &["--id", &shader_id],
    );
    remove_args.push("--json".into());
    let (removed, _) = json_success(remove_args);
    assert_eq!(removed["command"]["command_id"], "shader.remove");

    let mut after_args = path_args(&["timeline", "shaders"], "--project", &path, &[]);
    after_args.push("--json".into());
    let (after, _) = json_success(after_args);
    assert!(after["shaders"].as_array().expect("a list").is_empty());
}

/// A shader source that is not UTF-8 is refused rather than stored as bytes.
#[test]
fn timeline_add_shader_refuses_a_source_it_cannot_read() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    create_project(&path, "Shaders");
    let source = directory.path().join("broken.wgsl");
    fs::write(&source, [0xff_u8, 0xfe, 0xfd]).unwrap();
    let mut args = path_args(
        &["timeline", "add-shader"],
        "--project",
        &path,
        &[
            "--name",
            "Broken",
            "--source",
            source.to_str().expect("a UTF-8 path"),
        ],
    );
    args.push("--json".into());
    let output = cli(args);
    assert_eq!(
        output.status.code(),
        Some(2),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let failure: Value = serde_json::from_slice(&output.stdout).expect("a JSON error");
    assert!(
        failure["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("not UTF-8")),
        "{failure}"
    );
}

/// The payload a text clip is placed with, encoded from the real types.
///
/// Spelled by hand this is a second definition of two shapes that a change to either
/// one would leave stale — and the settings envelope in particular carries fields no
/// fixture should have to know about.
fn inner_clip_arguments() -> String {
    serde_json::json!({
        "clip_id": "33333333-3333-4333-8333-333333333333",
        "track_id": "22222222-2222-4222-8222-222222222222",
        "timeline_start": { "numerator": 0, "denominator": 1 },
        "timeline_duration": { "numerator": 2, "denominator": 1 },
        "content": {
            "type": "text",
            "text": "inside",
            "formatting": or_core::TextFormatting::DEFAULT,
        },
        "settings": serde_json::to_value(ClipSettings::Visual(or_core::VisualSettings::default()))
            .expect("the default visual settings encode"),
    })
    .to_string()
}

#[test]
fn a_sequence_can_be_filled_without_leaving_the_sequence() {
    let directory = TestDirectory::new();
    let path = directory.project_path();
    create_project(&path, "Inside");
    let (created, _) = json_success(path_args(
        &["timeline", "add-sequence"],
        "--project",
        &path,
        &["--name", "Inner", "--json"],
    ));
    let sequence_id = created["sequence_id"]
        .as_str()
        .expect("the created sequence's id")
        .to_owned();

    // A track, then a clip, both placed through the sequence rather than through the
    // root timeline. The verb takes the ordinary command and its own arguments, so
    // there is one rule set for both levels instead of a second family of verbs.
    let (_, added) = json_success(path_args(
        &["timeline", "in-sequence"],
        "--project",
        &path,
        &[
            "--id",
            &sequence_id,
            "--do",
            "timeline.track.add",
            "--arguments",
            r#"{"track_id":"22222222-2222-4222-8222-222222222222","kind":"text"}"#,
            "--json",
        ],
    ));
    assert!(added.status.success());
    let (_, placed) = json_success(path_args(
        &["timeline", "in-sequence"],
        "--project",
        &path,
        &[
            "--id",
            &sequence_id,
            "--do",
            "timeline.clip.insert_content",
            "--arguments",
            inner_clip_arguments().as_str(),
            "--json",
        ],
    ));
    assert!(placed.status.success());

    // The sequence holds the clip, and the ROOT timeline is still empty: the edit went
    // inside, which is the whole claim this verb makes.
    let (detail, _) = json_success(path_args(
        &["timeline", "sequences"],
        "--project",
        &path,
        &["--json"],
    ));
    let listed = detail["sequences"]
        .as_array()
        .or_else(|| detail.as_array())
        .expect("a list of sequences");
    let inner = listed
        .iter()
        .find(|row| row["id"].as_str() == Some(sequence_id.as_str()))
        .expect("the sequence we made");
    assert_eq!(
        inner["clips"].as_u64(),
        Some(1),
        "the sequence holds a clip"
    );
    assert_eq!(inner["tracks"].as_u64(), Some(1));

    let (root, _) = json_success(path_args(
        &["timeline", "tracks"],
        "--project",
        &path,
        &["--json"],
    ));
    let tracks = root["tracks"].as_array().cloned().unwrap_or_default();
    assert!(
        tracks.is_empty(),
        "the root timeline must not gain the sequence's track"
    );

    // And the sequence can be READ BACK. `or timeline sequences` answers a summary, so
    // before this verb existed the only surface that could see the track and clip just
    // placed was the window: the CLI could create, fill and never verify.
    let (read, _) = json_success(path_args(
        &["timeline", "sequence-timeline"],
        "--project",
        &path,
        &["--id", &sequence_id, "--json"],
    ));
    let inner_timeline = read["sequence_timeline"]
        .as_object()
        .expect("the sequence's own timeline");
    assert_eq!(
        inner_timeline["sequence_id"].as_str(),
        Some(sequence_id.as_str())
    );
    let inner_tracks = inner_timeline["tracks"]
        .as_array()
        .expect("the sequence's tracks");
    assert_eq!(inner_tracks.len(), 1, "the track added inside the sequence");
    let inner_clips = inner_tracks[0]["clips"]
        .as_array()
        .expect("the track's clips");
    assert_eq!(inner_clips.len(), 1, "the clip placed inside the sequence");
    assert_eq!(
        inner_clips[0]["clip_id"].as_str(),
        Some("33333333-3333-4333-8333-333333333333")
    );

    // The plain-text answer carries the same facts, because a person reading a terminal
    // is the other caller of this verb: the track, the clip and the sequence's own rate.
    let text = cli(path_args(
        &["timeline", "sequence-timeline"],
        "--project",
        &path,
        &["--id", &sequence_id],
    ));
    assert!(text.status.success());
    let said = String::from_utf8_lossy(&text.stdout).into_owned();
    assert!(said.contains("\"Inner\""), "the sequence's name: {said}");
    assert!(
        said.contains("22222222-2222-4222-8222-222222222222"),
        "the track: {said}"
    );
    assert!(
        said.contains("33333333-3333-4333-8333-333333333333"),
        "the clip: {said}"
    );

    // The refusal for a sequence the project does not hold names the reason rather than
    // answering an empty document.
    assert_cli_error(
        path_args(
            &["timeline", "sequence-timeline"],
            "--project",
            &path,
            &["--id", "99999999-9999-4999-8999-999999999999", "--json"],
        ),
        3,
        "not held by the project",
    );
}

/// A cut on a real clip, delivered by a headless host: import, insert, split,
/// ripple-delete the tail, export, read the result back.
///
/// Each verb has its own lane; this one is the chain a person actually performs,
/// so a duration that survives split but not ripple (or a delivery whose audio is
/// longer than its picture) fails here rather than in a project. The source is the
/// tracked 720p24 fixture, decoded by the in-process reader and encoded by the
/// linked writer, so the whole path an edit takes is exercised.
#[test]
fn a_cut_on_a_real_clip_is_delivered_through_a_headless_host() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../or_media/tests/fixtures/long720_h264_aac.mp4");
    if !fixture.is_file() {
        eprintln!("skipping: the cut lane needs the tracked 720p fixture");
        return;
    }
    let directory = TestDirectory::new();
    let project = directory.0.join("cut.orproj");
    let descriptor = directory.0.join("endpoint.json");
    let destination = directory.0.join("cut.mkv");
    create_project(&project, "A cut");
    let json = |output: Output| -> Value {
        assert!(
            output.status.success(),
            "`or` failed: {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).expect("one JSON result")
    };

    json(cli(path_args(
        &["timeline", "set-frame-rate"],
        "--project",
        &project,
        &["--rate", "24/1", "--json"],
    )));
    json(cli(path_args(
        &["timeline", "set-canvas"],
        "--project",
        &project,
        &["--width", "1280", "--height", "720", "--json"],
    )));
    let added = json(cli(path_args(
        &["media", "add"],
        "--project",
        &project,
        &["--source", fixture.to_str().unwrap(), "--json"],
    )));
    let media = added["command"]["change_set"]["changes"][0]["item"]["id"]
        .as_str()
        .expect("a media id")
        .to_owned();
    let track = json(cli(path_args(
        &["timeline", "add-track"],
        "--project",
        &project,
        &["--kind", "video", "--json"],
    )))["command"]["change_set"]["changes"][0]["track_id"]
        .as_str()
        .expect("a track id")
        .to_owned();
    const HEAD: &str = "11111111-2222-4333-8444-555555555555";
    const TAIL: &str = "99999999-8888-4777-8666-555555555555";
    json(cli(path_args(
        &["timeline", "insert-clip"],
        "--project",
        &project,
        &[
            "--track",
            &track,
            "--media",
            &media,
            "--at",
            "0/1",
            "--source-start",
            "0/1",
            "--duration",
            "6/1",
            "--id",
            HEAD,
            "--json",
        ],
    )));
    json(cli(path_args(
        &["timeline", "split-clip"],
        "--project",
        &project,
        &["--clip", HEAD, "--at", "2/1", "--id", TAIL, "--json"],
    )));
    json(cli(path_args(
        &["timeline", "ripple-delete-clip"],
        "--project",
        &project,
        &["--clip", TAIL, "--json"],
    )));
    let clips = json(cli(path_args(
        &["timeline", "clips"],
        "--project",
        &project,
        &["--track", &track, "--json"],
    )));
    let items = clips["timeline_clip_page_v2"]["items"]
        .as_array()
        .expect("clip items");
    assert_eq!(items.len(), 1, "ripple delete leaves one clip: {clips}");
    assert_eq!(
        items[0]["timeline_duration"]["numerator"], 2,
        "the remaining clip is the first two seconds: {clips}"
    );
    assert_eq!(
        items[0]["timeline_duration"]["denominator"], 1,
        "and it is two whole seconds: {clips}"
    );

    let (server, _token) = start_server(&project, &descriptor);
    let output = cli(attach_args(
        &["export", "start"],
        &descriptor,
        &[
            "--destination",
            destination.to_str().unwrap(),
            "--profile",
            "matroska_ffv1_pcm_s16le",
            "--json",
        ],
    ));
    drop(server);
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    if stdout.contains("no Vulkan device") || stdout.contains("adapter") {
        eprintln!("skipping: this host offers no Vulkan device to render with");
        return;
    }
    assert!(
        output.status.success(),
        "the delivery failed: {stdout} {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_str(&stdout).expect("one JSON export report");
    assert_eq!(report["job"]["state"], "succeeded", "{report}");

    let probed = json(cli(path_args(
        &["media", "probe"],
        "--file",
        &destination,
        &["--json"],
    )));
    let seconds = |time: &Value| -> f64 {
        let numerator = time["numerator"].as_f64().unwrap_or(0.0);
        let denominator = time["denominator"].as_f64().unwrap_or(1.0);
        numerator / denominator
    };
    let duration = seconds(&probed["duration"]);
    assert!(
        (duration - 2.0).abs() <= 0.06,
        "the delivery is the length of the cut, not the source: {duration} s"
    );
    let streams = probed["streams"].as_array().expect("streams");
    let video = streams
        .iter()
        .find(|stream| stream["kind"] == "video")
        .expect("a picture");
    assert_eq!(video["metadata"]["codec_name"], "ffv1");
    assert_eq!(video["metadata"]["width"], 1280);
    assert_eq!(video["metadata"]["height"], 720);
    assert_eq!(video["metadata"]["average_frame_rate"]["numerator"], 24);
    let audio = streams
        .iter()
        .find(|stream| stream["kind"] == "audio")
        .expect("the source's audio survives the cut");
    assert_eq!(audio["metadata"]["codec_name"], "pcm_s16le");
    assert_eq!(audio["metadata"]["sample_rate"], 48000);
    // A Matroska stream carries no duration tag, so only a container that reports
    // one per stream is measured here; the delivery's own length was already
    // compared with the cut above.
    if audio["metadata"]["duration"].is_object() {
        let audio_seconds = seconds(&audio["metadata"]["duration"]);
        assert!(
            (audio_seconds - duration).abs() <= 0.1,
            "the audio is the picture's length within a tenth: {audio_seconds} s against {duration} s"
        );
    }
}

/// A headless host delivers: `session serve` plus `export start --attach` writes a
/// playable file with no app open.
///
/// This is the claim an agent depends on — it edits and delivers without a window —
/// and it was documented as impossible for a while after it became possible. The
/// export runs the app's own runtimes, so the lane validates the artifact by
/// reading it back through the same probe a person's import uses, not by trusting
/// the job's own success.
#[test]
fn a_headless_session_delivers_an_export() {
    let directory = TestDirectory::new();
    let project = directory.0.join("headless.orproj");
    let descriptor = directory.0.join("endpoint.json");
    let destination = directory.0.join("delivery.mkv");
    create_project(&project, "Headless delivery");

    // A title on a text track, at a small canvas and a whole-number rate: the
    // cheapest content that still goes through the real renderer, the real text
    // rasteriser and the real encoder.
    let track = "9f3e1a2b-4c5d-4e6f-8a9b-0c1d2e3f4a5b";
    let clip = "1a2b3c4d-5e6f-4a8b-9c0d-1e2f3a4b5c6d";
    for args in [
        vec![
            "timeline",
            "set-frame-rate",
            "--project",
            project.to_str().unwrap(),
            "--rate",
            "30/1",
            "--json",
        ],
        vec![
            "timeline",
            "set-canvas",
            "--project",
            project.to_str().unwrap(),
            "--width",
            "320",
            "--height",
            "180",
            "--json",
        ],
        vec![
            "timeline",
            "add-track",
            "--project",
            project.to_str().unwrap(),
            "--kind",
            "text",
            "--id",
            track,
            "--json",
        ],
        vec![
            "timeline",
            "insert-text",
            "--project",
            project.to_str().unwrap(),
            "--track",
            track,
            "--at",
            "0/1",
            "--duration",
            "1/1",
            "--text",
            "Headless",
            "--id",
            clip,
            "--json",
        ],
    ] {
        let output = cli(words(&args));
        assert!(
            output.status.success(),
            "`or {}` failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let (server, _token) = start_server(&project, &descriptor);
    let output = cli(attach_args(
        &["export", "start"],
        &descriptor,
        &[
            "--destination",
            destination.to_str().unwrap(),
            "--profile",
            "ffv1",
            "--json",
        ],
    ));
    drop(server);
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    if stdout.contains("no Vulkan device")
        || stdout.contains("adapter")
        || stdout.contains("EXPORT_RENDERER_UNAVAILABLE")
    {
        eprintln!("skipping: this host offers no Vulkan device to render with");
        return;
    }
    assert!(
        output.status.success(),
        "a headless export failed: {stdout} {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_str(&stdout).expect("one JSON export report");
    assert_eq!(
        report["job"]["state"], "succeeded",
        "the job did not finish: {report}"
    );
    assert!(
        fs::metadata(&destination).is_ok_and(|metadata| metadata.len() > 1024),
        "the delivery carries frames, not just a header"
    );

    // Read the file back the way an import does, so a delivery that the encoder
    // wrote but this build cannot open fails here instead of in a person's hands.
    let probed = cli(path_args(
        &["media", "probe"],
        "--file",
        &destination,
        &["--json"],
    ));
    assert!(
        probed.status.success(),
        "the delivery could not be read back: {}",
        String::from_utf8_lossy(&probed.stderr)
    );
    let readback: Value = serde_json::from_slice(&probed.stdout).expect("a JSON probe");
    let formats: Vec<&str> = readback["format_names"]
        .as_array()
        .expect("format names")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        formats.contains(&"matroska"),
        "the delivery is the container that was asked for: {formats:?}"
    );
    let codecs: Vec<String> = readback["streams"]
        .as_array()
        .expect("streams")
        .iter()
        .filter_map(|stream| stream["metadata"]["codec_name"].as_str().map(str::to_owned))
        .collect();
    assert!(
        codecs.iter().any(|codec| codec == "ffv1"),
        "the picture is the profile that was asked for: {codecs:?}"
    );
    assert!(
        codecs.iter().any(|codec| codec == "pcm_s16le"),
        "the delivery carries the project's audio: {codecs:?}"
    );
}

/// The skills installed in a folder are listed and readable from the CLI.
///
/// The verb exists for a caller that wants to know what is installed without
/// walking the tree: a model choosing a skill, or a person checking what the app
/// put in the workspace. The name of a skill is a folder name, so a path-shaped
/// one must find nothing rather than escape the folder, and a name that is not
/// installed must name the code and the listing command instead of blaming the
/// arguments.
#[test]
fn the_installed_skills_are_listed_and_a_missing_one_is_named() {
    let directory = TestDirectory::new();
    let root = directory.path();
    let skills = root.join(".agents").join("skills");
    std::fs::create_dir_all(skills.join("or-one")).unwrap();
    std::fs::write(
        skills.join("or-one").join("SKILL.md"),
        "---\nname: or-one\ndescription: \"Do one thing.\"\n---\n\n# One\n",
    )
    .unwrap();

    let (list, _) = json_success(path_args(
        &["workspace", "skills"],
        "--root",
        root,
        &["--json"],
    ));
    assert_eq!(list["skill_count"], 1);
    assert_eq!(list["skills"][0]["name"], "or-one");
    assert_eq!(list["skills"][0]["description"], "Do one thing.");

    let (one, _) = json_success(paths_args(
        &["workspace", "skill", "--name", "or-one"],
        &[("--root", root)],
        &["--json"],
    ));
    assert!(
        one["text"].as_str().unwrap().contains("# One"),
        "the whole skill file is what a loader needs, got {}",
        one["text"]
    );

    let missing = cli(paths_args(
        &["workspace", "skill", "--name", "nope"],
        &[("--root", root)],
        &["--json"],
    ));
    assert_eq!(missing.status.code(), Some(4), "{missing:?}");
    let refusal: Value = serde_json::from_slice(&missing.stdout).unwrap();
    assert_eq!(refusal["error"]["code"], "SKILL_NOT_FOUND");
    assert!(
        refusal["error"]["message"]
            .as_str()
            .unwrap()
            .contains("or workspace skills"),
        "a refusal has to say where the real names are: {refusal}"
    );

    let escaped = cli(paths_args(
        &["workspace", "skill", "--name", "../../etc"],
        &[("--root", root)],
        &["--json"],
    ));
    assert_eq!(escaped.status.code(), Some(4));
}
