//! The embedded web surface, over a real project, on a real socket.
//!
//! The crate under test is the wiring: a `ProjectHostHandle` starts the surface,
//! a browser-shaped client edits through it, and the project the desktop window
//! would read is the one that changed.

#![cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use or_app_bridge::api::project::{ProjectHostHandle, create_project};
use or_scratch::Scratch;

static WEB_SURFACE_LOCK: Mutex<()> = Mutex::new(());

/// These tests share one process-wide server by product design, so they cannot
/// run concurrently and each starts from a stopped workspace.
fn web_surface_test_guard() -> MutexGuard<'static, ()> {
    let guard = WEB_SURFACE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    or_app_bridge::api::web_surface::reset_web_surface_for_tests()
        .expect("the test surface resets");
    guard
}

struct Fixture {
    scratch: Scratch,
    handle: ProjectHostHandle,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let scratch = Scratch::new(&format!("web-surface-{name}"));
        let path = scratch.join("remote.orproj");
        let handle = create_project(path.display().to_string(), "Remote".to_owned())
            .expect("a project opens");
        Self { scratch, handle }
    }

    /// Starts the surface on an ephemeral port and returns the port it got.
    fn start(&self) -> u16 {
        self.handle
            .start_web_surface("127.0.0.1".to_owned(), 0)
            .expect("the surface starts")
            .port
    }
}

struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

fn request(port: u16, head: &str, body: &[u8]) -> Reply {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("the surface accepts");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut payload = head.as_bytes().to_vec();
    payload.extend_from_slice(body);
    stream.write_all(&payload).unwrap();
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let status: u16 = line.split(' ').nth(1).unwrap().parse().unwrap();
    let mut headers = Vec::new();
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).unwrap();
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        let (name, value) = header.split_once(':').unwrap();
        headers.push((name.trim().to_owned(), value.trim().to_owned()));
    }
    let mut body = Vec::new();
    reader.read_to_end(&mut body).unwrap();
    Reply {
        status,
        headers,
        body,
    }
}

fn post(port: u16, path: &str, body: &[u8]) -> Reply {
    let head = format!(
        "POST {path} HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    request(port, &head, body)
}

#[test]
fn the_bridge_starts_and_stops_the_surface_and_reports_where_it_is() {
    let _web = web_surface_test_guard();
    let fixture = Fixture::new("lifecycle");
    let stopped = fixture.handle.web_surface_state().unwrap();
    assert!(!stopped.running);
    assert_eq!(stopped.host, "0.0.0.0");
    assert_eq!(stopped.port, 8737);

    let port = fixture.start();
    let running = fixture.handle.web_surface_state().unwrap();
    assert!(running.running);
    assert_eq!(running.port, port);
    assert_eq!(
        running.address.as_deref(),
        Some(format!("127.0.0.1:{port}").as_str())
    );

    let stopped = fixture.handle.stop_web_surface().unwrap();
    assert!(!stopped.running);
    assert_eq!(stopped.address, None);
    // The port is free again, so the next toggle can reuse it.
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
}

#[test]
fn starting_twice_returns_the_running_surface_rather_than_binding_again() {
    let _web = web_surface_test_guard();
    let fixture = Fixture::new("twice");
    let state = fixture
        .handle
        .start_web_surface("127.0.0.1".to_owned(), 0)
        .unwrap();
    let again = fixture
        .handle
        .start_web_surface("127.0.0.1".to_owned(), 0)
        .unwrap();
    assert_eq!(state.port, again.port);
    assert!(again.running);
}

#[test]
fn a_bind_to_an_unusable_address_is_refused_with_a_code() {
    let _web = web_surface_test_guard();
    let fixture = Fixture::new("bad-host");
    let error = fixture
        .handle
        .start_web_surface("not-an-address".to_owned(), 0)
        .unwrap_err();
    assert_eq!(error.code, "WEB_INVALID_ADDRESS");
}

#[test]
fn an_edit_over_http_changes_the_project_the_handle_reads() {
    let _web = web_surface_test_guard();
    let fixture = Fixture::new("edit");
    let port = fixture.start();
    let before = fixture.handle.summary().expect("the host answers");

    let envelope = serde_json::json!({
        "kind": "command",
        "request": {
            "command_id": "project.rename",
            "schema_version": 1,
            "project_id": before.project_id,
            "project_instance_id": before.project_instance_id,
            "expected_project_revision": before.revision,
            "arguments": { "name": "Renamed from a browser" }
        }
    });
    let reply = post(port, "/api/command", envelope.to_string().as_bytes());
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );

    let summary = fixture.handle.summary().unwrap();
    assert_eq!(summary.name, "Renamed from a browser");
    assert_eq!(summary.revision, before.revision + 1);
    assert!(summary.dirty);
}

#[test]
fn the_page_and_its_two_assets_are_served_from_the_binary() {
    let _web = web_surface_test_guard();
    let fixture = Fixture::new("assets");
    let port = fixture.start();
    for (path, content_type) in [
        ("/", "text/html; charset=utf-8"),
        ("/app.css", "text/css; charset=utf-8"),
        ("/app.js", "text/javascript; charset=utf-8"),
    ] {
        let reply = request(
            port,
            &format!("GET {path} HTTP/1.1\r\nHost: x\r\n\r\n"),
            b"",
        );
        assert_eq!(reply.status, 200, "{path}");
        assert_eq!(reply.header("Content-Type"), Some(content_type), "{path}");
        assert!(!reply.body.is_empty(), "{path}");
    }
}

#[test]
fn saving_over_http_writes_the_project_file() {
    let _web = web_surface_test_guard();
    let fixture = Fixture::new("save");
    let port = fixture.start();
    let summary = fixture.handle.summary().unwrap();
    let envelope = serde_json::json!({
        "kind": "command",
        "request": {
            "command_id": "project.rename",
            "schema_version": 1,
            "project_id": summary.project_id,
            "project_instance_id": summary.project_instance_id,
            "expected_project_revision": summary.revision,
            "arguments": { "name": "Saved remotely" }
        }
    });
    let reply = post(port, "/api/command", envelope.to_string().as_bytes());
    assert_eq!(reply.status, 200);

    let saved = post(port, "/api/save", b"");
    assert_eq!(
        saved.status,
        200,
        "{}",
        String::from_utf8_lossy(&saved.body)
    );
    let project_path = fixture.scratch.join("remote.orproj");
    let text = std::fs::read_to_string(&project_path).expect("the project file");
    assert!(
        text.contains("Saved remotely"),
        "the rename reached the file"
    );
}

#[test]
fn the_frame_relay_answers_for_a_real_project() {
    let _web = web_surface_test_guard();
    let fixture = Fixture::new("frame");
    let port = fixture.start();
    // Revision zero with no clips: the runtime has nothing to draw, which it says
    // with a code rather than an empty 200.
    let reply = request(
        port,
        "GET /api/preview/frame?numerator=0&denominator=24000&max_width=320 HTTP/1.1\r\n\r\n",
        b"",
    );
    assert!(
        reply.status == 200 || reply.status == 409 || reply.status == 503,
        "unexpected status {}",
        reply.status
    );
    if reply.status != 200 {
        let decoded: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
        assert!(decoded["code"].is_string(), "{decoded}");
    }
}

#[test]
fn a_malformed_request_is_refused_rather_than_dropped() {
    let _web = web_surface_test_guard();
    let fixture = Fixture::new("malformed");
    let port = fixture.start();
    let reply = request(
        port,
        "POST /api/command HTTP/1.1\r\nContent-Length: 4\r\n\r\nnope",
        b"",
    );
    assert_eq!(reply.status, 400);
    let decoded: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    assert_eq!(decoded["code"], "WEB_INVALID_BODY");
}

#[test]
fn a_tiff_and_an_exr_upload_become_library_media() {
    let _web = web_surface_test_guard();
    // The page's import door is this route: the browser streams the bytes, the
    // host writes them beside the project and runs the window's own import. TIFF
    // and OpenEXR joined the import profile with the FFmpeg decoders, so this
    // pins the door rather than the dialog around it.
    let fixture = Fixture::new("stills-upload");
    let port = fixture.start();
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../or_media/tests/fixtures")
        .canonicalize()
        .expect("the media fixtures are in the tree");
    for name in ["tiny_still.tiff", "tiny_still.exr"] {
        let bytes = std::fs::read(fixtures.join(name)).expect("the committed fixture");
        let head = format!(
            "POST /api/media/upload?name={name} HTTP/1.1\r\nHost: x\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\n\r\n",
            bytes.len()
        );
        let reply = request(port, &head, &bytes);
        let body = String::from_utf8_lossy(&reply.body).into_owned();
        assert_eq!(reply.status, 200, "{name}: {body}");
        assert!(
            body.contains("\"succeeded\":true"),
            "{name} was refused by the page's import door: {body}"
        );
    }
    let listing = request(
        port,
        "GET /api/media?offset=0&limit=50 HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    let body = String::from_utf8_lossy(&listing.body).into_owned();
    for name in ["tiny_still.tiff", "tiny_still.exr"] {
        assert!(
            body.contains(name),
            "{name} did not reach the library page: {body}"
        );
    }
}
