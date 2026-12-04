//! End-to-end coverage for `or mcp`: a real live host, a real child process,
//! and edits that must be visible in the saved project file.

use or_core::{
    JobId, JobState, MediaId, ProjectFileSession, ProjectSession, TrackKind, TranscriptionJobView,
    TranscriptionProposalView, TranscriptionRequest, TranscriptionResponse,
    TranscriptionSegmentView,
};
use or_ipc::{LiveProjectHost, TranscriptionRequestHandler};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let sequence = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("or-mcp-{}-{stamp}-{sequence}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn project_path(&self) -> PathBuf {
        self.0.join("assistant.orproj")
    }

    fn descriptor_path(&self) -> PathBuf {
        self.0.join("endpoint.json")
    }

    fn pointer_path(&self) -> PathBuf {
        self.0.join("session-pointer.json")
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct McpProcess {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

impl McpProcess {
    fn start(pointer: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_or"))
            .arg("mcp")
            .arg("--pointer")
            .arg(pointer)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn or mcp");
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdin,
            stdout,
            next_id: 0,
        }
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        let message = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        writeln!(self.stdin, "{message}").unwrap();
        self.stdin.flush().unwrap();
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        let response: Value = serde_json::from_str(&line).expect("MCP response is JSON");
        assert_eq!(response["id"], id, "response id");
        response
    }

    /// Runs one `or` verb through the `run_cli` tool and decodes its JSON.
    ///
    /// This is the whole agent surface for an edit: the MCP server deliberately
    /// keeps no per-verb tools, so a test that still called `insert_text` would
    /// be asserting against a tool the product no longer has.
    fn cli(&mut self, args: Value) -> Value {
        let text = self
            .call("run_cli", json!({"args": args}))
            .expect("the CLI verb should succeed");
        serde_json::from_str(&text).expect("the CLI verb returns JSON")
    }

    /// Runs one `or` verb expected to be refused; `Err` carries the refusal.
    ///
    /// `Ok(())` means the verb succeeded, which is the failure this helper exists
    /// to make visible to the caller.
    fn cli_error(&mut self, args: Value) -> Result<(), String> {
        match self.call("run_cli", json!({"args": args})) {
            Ok(text) => panic!("the verb should have been refused, returned: {text}"),
            Err(message) => Err(message),
        }
    }

    fn call(&mut self, name: &str, arguments: Value) -> Result<String, String> {
        let response = self.request("tools/call", json!({"name": name, "arguments": arguments}));
        let result = &response["result"];
        let text = result["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        if result["isError"].as_bool().unwrap_or(false) {
            Err(text)
        } else {
            Ok(text)
        }
    }
}

impl Drop for McpProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn write_pointer(directory: &TestDirectory) {
    let pointer = json!({
        "version": 1,
        "descriptor_path": directory.descriptor_path().display().to_string(),
        "project_path": directory.project_path().display().to_string(),
        "project_name": "Assistant test",
        "workspace_path": directory.0.display().to_string(),
        "motion_library_path": directory.0.join("library").display().to_string(),
    });
    fs::write(directory.pointer_path(), pointer.to_string()).unwrap();
}

#[test]
fn mcp_lists_tools_and_edits_the_live_project() {
    let directory = TestDirectory::new();
    let session = ProjectFileSession::create_new(directory.project_path().as_path(), "Assistant")
        .expect("create project");
    let host = LiveProjectHost::start(session, Some(directory.descriptor_path().as_path()))
        .expect("start live host");
    write_pointer(&directory);
    let mut mcp = McpProcess::start(directory.pointer_path().as_path());

    let initialized = mcp.request(
        "initialize",
        json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "or-test", "version": "0"},
        }),
    );
    assert_eq!(
        initialized["result"]["serverInfo"]["name"],
        "opencut-reinforced"
    );

    let tools = mcp.request("tools/list", json!({}));
    let mut names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    names.sort_unstable();
    // The surface is the CLI plus three readers that the CLI cannot express in
    // one call. A per-verb tool here would be a second description of a verb that
    // already exists, and the two descriptions drift.
    assert_eq!(
        names,
        vec!["project_status", "run_cli", "timeline_overview"]
    );
    for tool in tools["result"]["tools"].as_array().unwrap() {
        assert_eq!(tool["inputSchema"]["type"], "object", "{}", tool["name"]);
    }

    let status: Value =
        serde_json::from_str(&mcp.call("project_status", json!({})).unwrap()).unwrap();
    assert_eq!(status["name"], "Assistant");
    assert_eq!(status["dirty"], false, "a freshly opened project is clean");
    assert_eq!(
        status["project_path"],
        directory.project_path().display().to_string()
    );

    // Every edit runs through `run_cli`, because that is the whole surface now:
    // the CLI is the one description of a verb, and MCP is the transport.
    let added = mcp.cli(json!(["timeline", "add-track", "--kind", "text"]));
    let track_id = added["track_id"].as_str().expect("track id").to_owned();

    let inserted = mcp.cli(json!([
        "timeline",
        "insert-text",
        "--track",
        track_id,
        "--text",
        "Hello from the assistant",
        "--at",
        "3/2",
        "--duration",
        "2/1",
    ]));
    let animated_clip = inserted["clip_id"].as_str().expect("clip id").to_owned();

    mcp.cli(json!([
        "timeline",
        "add-marker",
        "--at",
        "2/1",
        "--label",
        "AI marker"
    ]));

    // The escape hatch reaches any verb, including ones without a first-class tool.
    let settings: Value = serde_json::from_str(
        &mcp.call("run_cli", json!({"args": ["timeline", "settings"]}))
            .expect("run timeline settings"),
    )
    .unwrap();
    assert!(settings["timeline_sequence_settings"].is_object());

    mcp.cli(json!([
        "timeline",
        "set-canvas",
        "--width",
        "1920",
        "--height",
        "1080"
    ]));
    let settings: Value = serde_json::from_str(
        &mcp.call("run_cli", json!({"args": ["timeline", "settings"]}))
            .expect("run timeline settings"),
    )
    .unwrap();
    assert_eq!(
        settings["timeline_sequence_settings"]["sequence_canvas"]["width"],
        1920
    );

    // Keyframes are a first-class tool so an agent can animate, not only place clips.
    let keyframe = mcp.cli(json!([
        "timeline",
        "add-keyframe",
        "--clip",
        animated_clip,
        "--channel",
        "opacity",
        "--at",
        "0/1",
        "--value",
        "0",
        "--easing",
        "ease_out",
    ]));
    assert_eq!(keyframe["clip_id"], animated_clip);
    mcp.cli(json!([
        "timeline",
        "add-keyframe",
        "--clip",
        animated_clip,
        "--channel",
        "opacity",
        "--at",
        "1/1",
        "--value",
        "10000",
    ]));
    mcp.cli(json!([
        "timeline",
        "clear-animation",
        "--clip",
        animated_clip
    ]));

    let error = mcp
        .cli_error(json!([
            "captions",
            "export",
            "--format",
            "vtt",
            "--out",
            directory.0.join("captions.vtt").to_str().unwrap(),
        ]))
        .unwrap_err();
    assert!(error.contains("CAPTION_TRACK_EMPTY"), "{error}");

    let error = mcp
        .cli_error(json!([
            "export",
            "start",
            "--destination",
            directory.0.join("export.mp4").to_str().unwrap(),
        ]))
        .unwrap_err();
    assert!(error.contains("EXPORT_RUNTIME_UNAVAILABLE"), "{error}");
    let dirty_status: Value =
        serde_json::from_str(&mcp.call("project_status", json!({})).unwrap()).unwrap();
    assert_eq!(
        dirty_status["dirty"], true,
        "an unsaved edit is visible in the status"
    );
    mcp.cli(json!(["project", "save"]));
    let saved_status: Value =
        serde_json::from_str(&mcp.call("project_status", json!({})).unwrap()).unwrap();
    assert_eq!(
        saved_status["dirty"], false,
        "an explicit save clears dirty"
    );

    // A fresh session reads the file, so the assertion is about persisted state
    // rather than the live host's cached document.
    let reopened = ProjectFileSession::open(directory.project_path().as_path()).unwrap();
    let project = reopened.session().project();
    let track = project
        .timeline()
        .tracks()
        .iter()
        .find(|track| track.kind() == TrackKind::Text)
        .expect("text track persisted");
    assert_eq!(track.clips().len(), 1);
    assert_eq!(track.clips()[0].timeline_start().numerator(), 3);
    assert_eq!(track.clips()[0].timeline_start().denominator(), 2);
    assert_eq!(project.timeline().markers().len(), 1);
    drop(host);
}

#[test]
fn motion_materialize_reports_when_the_host_has_no_runtime() {
    let directory = TestDirectory::new();
    let session = ProjectFileSession::create_new(directory.project_path().as_path(), "Assistant")
        .expect("create project");
    let host = LiveProjectHost::start(session, Some(directory.descriptor_path().as_path()))
        .expect("start live host");
    let source = directory.0.join("sample.rs");
    fs::write(&source, "fn main() { println!(\"hi\"); }\n").unwrap();
    let output = directory.0.join("out.mkv");

    let result = Command::new(env!("CARGO_BIN_EXE_or"))
        .args(["motion", "materialize", "--attach"])
        .arg(directory.descriptor_path())
        .args(["--source"])
        .arg(&source)
        .args(["--output"])
        .arg(&output)
        .arg("--json")
        .output()
        .expect("run or motion materialize");
    assert!(!result.status.success());
    let response: Value = serde_json::from_slice(&result.stdout).expect("JSON error on stdout");
    assert_eq!(response["error"]["code"], "MOTION_RUNTIME_UNAVAILABLE");
    drop(host);
}

#[test]
fn mcp_lists_motion_assets_and_refuses_an_unknown_insert() {
    let directory = TestDirectory::new();
    let library = directory.0.join("library");
    fs::create_dir_all(library.join("assets")).unwrap();
    let catalog = json!({
        "format": "opencut-reinforced-motion-library",
        "schema_version": 1,
        "entries": [
            {
                "asset_id": "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f",
                "name": "Explainer title",
                "category": "text",
                "category_source": "explicit",
                "kind": "scene",
                "tags": [],
                "canvas": {"width": 1920, "height": 1080},
                "duration_milliseconds": 4000
            }
        ]
    });
    fs::write(library.join("catalog.json"), catalog.to_string()).unwrap();

    let session = ProjectFileSession::create_new(directory.project_path().as_path(), "Assistant")
        .expect("create project");
    let host = LiveProjectHost::start(session, Some(directory.descriptor_path().as_path()))
        .expect("start live host");
    write_pointer(&directory);
    let mut mcp = McpProcess::start(directory.pointer_path().as_path());
    mcp.request(
        "initialize",
        json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "or-test", "version": "0"},
        }),
    );

    let listed = mcp.cli(json!(["motion", "asset", "list"]));
    // The CLI names the count `count`; the MCP wrapper used to rename it `total`.
    // One surface means one shape, so the test reads what the verb actually says.
    assert_eq!(listed["count"], 1);
    assert_eq!(listed["entries"][0]["name"], "Explainer title");
    assert_eq!(listed["entries"][0]["category"], "text");

    let error = mcp
        .cli_error(json!([
            "motion",
            "asset",
            "insert",
            "--asset-id",
            "0b9d2f6e-5c1a-4f3b-9d8e-7a6b5c4d3e2f",
        ]))
        .unwrap_err();
    assert!(error.contains("MOTION_LIBRARY_NOT_FOUND"), "{error}");

    let scene_path = directory.0.join("saved.ormotion.json");
    fs::write(
        &scene_path,
        serde_json::to_vec_pretty(&json!({
            "format": "opencut-reinforced-motion-scene",
            "schema_version": 1,
            "scene_id": "7a2b3c4d-5e6f-4a1b-8c9d-0e1f2a3b4c5d",
            "name": "Authored title",
            "duration": {"numerator": 4, "denominator": 1},
            "canvas": {"width": 1920, "height": 1080},
            "assets": [],
            "nodes": [
                {
                    "node_id": "title",
                    "kind": "text",
                    "text": "Hello from MCP",
                    "position": {"x": 80, "y": 120},
                    "font_size": 64
                }
            ],
            "animations": []
        }))
        .unwrap(),
    )
    .unwrap();
    let saved = mcp.cli(json!([
        "motion",
        "asset",
        "save",
        "--file",
        scene_path.display().to_string(),
        "--category",
        "text",
    ]));
    assert_eq!(saved["motion_asset"]["category"], "text");
    assert_eq!(saved["motion_asset"]["name"], "Authored title");
    assert!(
        saved["motion_asset"]["preview"]
            .as_str()
            .is_some_and(|preview| preview.starts_with("previews/"))
    );
    let listed = mcp.cli(json!(["motion", "asset", "list"]));
    assert_eq!(listed["count"], 2);

    drop(host);
}

struct FakeTranscriptionHandler {
    job_id: JobId,
}

impl TranscriptionRequestHandler for FakeTranscriptionHandler {
    fn handle_transcription_request(
        &self,
        session: &ProjectSession,
        request: TranscriptionRequest,
    ) -> TranscriptionResponse {
        match request {
            TranscriptionRequest::Start { .. } => {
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
                TranscriptionResponse::Proposal(TranscriptionProposalView {
                    project_id: session.project_id(),
                    project_revision: session.project_revision(),
                    media_id: MediaId::generate(),
                    provider_id: "whisper.cpp".to_owned(),
                    model_id: "whisper-small-multilingual".to_owned(),
                    model_version: "1.0".to_owned(),
                    model_license: "MIT".to_owned(),
                    language: "vi".to_owned(),
                    segments: vec![TranscriptionSegmentView {
                        start_ms: 0,
                        end_ms: 1_200,
                        text: "Xin chào".to_owned(),
                    }],
                })
            }
            TranscriptionRequest::Cancel { .. } => {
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
fn mcp_captions_transcribe_returns_a_proposal_without_changing_the_project() {
    let directory = TestDirectory::new();
    let session = ProjectFileSession::create_new(directory.project_path().as_path(), "Assistant")
        .expect("create project");
    let handler = Arc::new(FakeTranscriptionHandler {
        job_id: JobId::generate(),
    });
    let host = LiveProjectHost::start_with_runtimes(
        session,
        Some(directory.descriptor_path().as_path()),
        None,
        None,
        Some(handler),
    )
    .expect("start live host");
    write_pointer(&directory);
    let mut mcp = McpProcess::start(directory.pointer_path().as_path());
    mcp.request(
        "initialize",
        json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "or-test", "version": "0"},
        }),
    );

    let transcript = mcp.cli(json!([
        "captions",
        "transcribe",
        "--media",
        "22222222-2222-4222-8222-222222222222",
    ]));
    assert_eq!(transcript["transcription"]["language"], "vi");
    assert_eq!(
        transcript["transcription"]["segments"][0]["text"],
        "Xin chào"
    );
    assert_eq!(host.describe().unwrap().summary.project_revision.value(), 0);
    drop(host);
}

/// An agent records a companion result through the same server it reads it
/// from. `tools_provenance_write` shells out to `or tools provenance write`,
/// which used to answer with a bare path even when asked for JSON, so the call
/// failed as invalid JSON before the record was ever visible.
#[test]
fn mcp_records_and_reads_a_companion_result() {
    let directory = TestDirectory::new();
    let session = ProjectFileSession::create_new(directory.project_path().as_path(), "Provenance")
        .expect("create project");
    let host = LiveProjectHost::start(session, Some(directory.descriptor_path().as_path()))
        .expect("start live host");
    write_pointer(&directory);
    let mut mcp = McpProcess::start(directory.pointer_path().as_path());
    mcp.request(
        "initialize",
        json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "or-test", "version": "0"},
        }),
    );

    let output = directory.0.join("companion-shot.mp4");
    let written = mcp.cli(json!([
        "tools",
        "provenance",
        "write",
        "--tool",
        "ffmpeg",
        "--output",
        output.display().to_string(),
        "--version",
        "9.0.1",
        "--manifest",
        "shot.filtergraph",
        "--",
        "ffmpeg",
        "-i",
        "in.mov",
        output.display().to_string(),
    ]));
    let sidecar = PathBuf::from(format!("{}.orprovenance.json", output.display()));
    assert_eq!(
        written["file"].as_str(),
        Some(sidecar.to_string_lossy().as_ref())
    );
    assert_eq!(written["record"]["schema"], "or.tool-provenance/1");

    let read = mcp.cli(json!([
        "tools",
        "provenance",
        "read",
        "--file",
        sidecar.display().to_string(),
    ]));
    assert_eq!(read["tool_name"], "FFmpeg");
    assert_eq!(read["tool_version"], "9.0.1");
    assert_eq!(read["source_manifest"], "shot.filtergraph");
    assert!(read["record"].is_null());
    drop(host);
}
