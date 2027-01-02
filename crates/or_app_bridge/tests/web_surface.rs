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
/// How many test guards are currently active, so the isolated data root is
/// removed exactly when the last test releases its guard.
static ACTIVE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// These tests share one process-wide server by product design, so they cannot
/// run concurrently and each starts from a stopped workspace.
///
/// Every test also runs against an isolated app-support and cache root under
/// the OS temp directory (`OR_DATA_ROOT` / `OR_CACHE_ROOT`, which the shared
/// contract honours on every host). `create_project` records a recent project
/// under the app-support root and the bridge caches media artifacts; without
/// this the test would write into the developer's real
/// `~/Library/Application Support/io.github.huou07.orApp` (or its Linux twin)
/// `recent-projects.v1.json` on every `cargo test` run.
fn isolated_data_root() -> &'static std::path::Path {
    static ROOT: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| {
        let root = std::env::temp_dir().join(format!(
            "or-web-surface-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|value| value.as_nanos())
                .unwrap_or(0)
        ));
        let data = root.join("data");
        let cache = root.join("cache");
        let _ = std::fs::create_dir_all(&data);
        let _ = std::fs::create_dir_all(&cache);
        // SAFETY: every test in this file holds WEB_SURFACE_LOCK while it runs,
        // and the values are set once per process before any test uses them.
        unsafe {
            std::env::set_var("OR_DATA_ROOT", &data);
            std::env::set_var("OR_CACHE_ROOT", &cache);
        }
        root
    })
}

fn web_surface_test_guard() -> WebSurfaceGuard {
    let guard = WEB_SURFACE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let _ = isolated_data_root();
    ACTIVE.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    or_app_bridge::api::web_surface::reset_web_surface_for_tests()
        .expect("the test surface resets");
    WebSurfaceGuard { _lock: guard }
}

/// The serialised test guard; removes the isolated data root when the last
/// test releases it so a test run leaves nothing under the OS temp directory.
struct WebSurfaceGuard {
    _lock: MutexGuard<'static, ()>,
}

impl Drop for WebSurfaceGuard {
    fn drop(&mut self) {
        // Incremented on acquire; decremented here. The lock is dropped after
        // this Drop body, so the decrement is serialised with the next acquire.
        if ACTIVE.fetch_sub(1, std::sync::atomic::Ordering::SeqCst) == 1 {
            let _ = std::fs::remove_dir_all(isolated_data_root());
        }
    }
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
    let length = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("Content-Length"))
        .and_then(|(_, value)| value.parse::<usize>().ok());
    let mut body = Vec::new();
    if let Some(length) = length {
        body.resize(length, 0);
        reader.read_exact(&mut body).unwrap();
    } else {
        reader.read_to_end(&mut body).unwrap();
    }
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
    // Loopback is the default the surface binds when the person has not named an
    // interface: the stopped row reports that default instead of 0.0.0.0.
    assert_eq!(stopped.host, "127.0.0.1");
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
fn the_web_surface_answers_without_a_staged_flutter_bundle() {
    let _web = web_surface_test_guard();
    let fixture = Fixture::new("assets");
    let port = fixture.start();
    let health = request(port, "GET /api/health HTTP/1.1\r\nHost: x\r\n\r\n", b"");
    assert_eq!(health.status, 200);
    assert_eq!(
        health.header("Content-Type"),
        Some("application/json; charset=utf-8")
    );
    let page = request(port, "GET / HTTP/1.1\r\nHost: x\r\n\r\n", b"");
    assert_eq!(
        page.status, 404,
        "no second HTML editor is served when no Flutter bundle is staged"
    );
}

#[test]
fn the_export_capability_route_matches_the_native_capability() {
    let _web = web_surface_test_guard();
    let fixture = Fixture::new("export-capability");
    let port = fixture.start();
    let reply = request(
        port,
        "GET /api/export/capabilities HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    assert_eq!(
        reply.header("Content-Type"),
        Some("application/json; charset=utf-8")
    );
    let remote: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    let native = serde_json::to_value(or_app_bridge::api::project::export_capabilities()).unwrap();
    assert_eq!(
        remote, native,
        "the HTTP route must carry the same fields and values as the native bridge"
    );
    // This host's VAAPI driver has no 10-bit H.264 profile while HEVC Main10
    // opens on hevc_vaapi: the two hardware flags must not be flattened to the
    // web fallback assumption.
    if remote["h264_encoder"] == "h264_vaapi" {
        assert_eq!(remote["h264_10bit_hardware"], false);
    }
    if remote["h265_encoder"] == "hevc_vaapi" {
        assert_eq!(remote["h265_10bit_hardware"], true);
    }
}

#[test]
fn the_machine_profile_route_matches_the_native_profile() {
    let _web = web_surface_test_guard();
    let fixture = Fixture::new("machine-profile");
    let port = fixture.start();
    let reply = request(
        port,
        "GET /api/machine/profile HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    assert_eq!(
        reply.header("Content-Type"),
        Some("application/json; charset=utf-8")
    );
    let remote: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    let native = serde_json::to_value(or_app_bridge::api::performance::machine_profile()).unwrap();
    assert_eq!(
        remote, native,
        "the HTTP route must carry the same fields and values as the native bridge"
    );
    // The adapter id is the installed host adapter's (`deb-x86` on Linux,
    // `mac-arm` on Apple Silicon, `win-x86` on Windows x64); the route must
    // report the same identity the native bridge does, not a hardcoded one.
    assert!(
        remote["adapter_id"]
            .as_str()
            .is_some_and(|id| id == "deb-x86"
                || id == "mac-arm"
                || id == "win-x86"
                || id == "portable-fallback"),
        "the route reports the installed host adapter id: {}",
        remote["adapter_id"]
    );
    assert_eq!(remote["adapter_id"], native["adapter_id"]);
    assert!(remote["cpu_model"].as_str().is_some());
    assert!(remote["encoders"].as_array().is_some());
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

#[test]
fn a_browser_gif_upload_converts_and_imports_on_a_real_socket() {
    let _web = web_surface_test_guard();
    let fixture = Fixture::new("gif-upload-convert");
    let port = fixture.start();
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../or_media/tests/fixtures")
        .canonicalize()
        .expect("the media fixtures are in the tree");
    let bytes = std::fs::read(fixtures.join("tiny_anim.gif")).expect("the committed GIF");
    let head = format!(
        "POST /api/media/upload?name=tiny_anim.gif&stage=1 HTTP/1.1\r\nHost: x\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\n\r\n",
        bytes.len()
    );
    let staged = request(port, &head, &bytes);
    assert_eq!(
        staged.status,
        200,
        "{}",
        String::from_utf8_lossy(&staged.body)
    );
    let staged_json: serde_json::Value = serde_json::from_slice(&staged.body).unwrap();
    assert_eq!(staged_json["succeeded"], true, "{staged_json}");
    let source = staged_json["source"]
        .as_str()
        .expect("the host path")
        .to_owned();
    assert!(
        source.contains("/media/") || source.contains("\\media\\"),
        "an upload belongs in the project's own media folder: {source}"
    );

    let inspect_body = serde_json::json!({"source_path": source}).to_string();
    let inspect = post(port, "/api/media/gif/inspect", inspect_body.as_bytes());
    assert_eq!(
        inspect.status,
        200,
        "{}",
        String::from_utf8_lossy(&inspect.body)
    );
    let info: serde_json::Value = serde_json::from_slice(&inspect.body).unwrap();
    assert_eq!(info["succeeded"], true, "{info}");
    assert_eq!(info["has_transparency"], true, "{info}");

    let convert_body = serde_json::json!({
        "source_path": source,
        "width": 32,
        "height": 32,
        "fps": 10,
        "loops": 2,
        "format": "auto",
        "background_rgb": [0, 0, 0]
    })
    .to_string();
    let converted = post(port, "/api/media/gif/convert", convert_body.as_bytes());
    assert_eq!(
        converted.status,
        200,
        "{}",
        String::from_utf8_lossy(&converted.body)
    );
    let outcome: serde_json::Value = serde_json::from_slice(&converted.body).unwrap();
    assert_eq!(outcome["succeeded"], true, "{outcome}");
    assert_eq!(outcome["transparency_preserved"], true, "{outcome}");
    let destination = outcome["destination"]
        .as_str()
        .expect("the converted output path")
        .to_owned();
    assert!(std::path::Path::new(&destination).is_file());
    assert!(
        !std::path::Path::new(&source).exists(),
        "the staged browser GIF is temporary input and should not stay beside the media"
    );

    let import_body = serde_json::json!({"path": destination}).to_string();
    let imported = post(port, "/api/media/import", import_body.as_bytes());
    assert_eq!(
        imported.status,
        200,
        "{}",
        String::from_utf8_lossy(&imported.body)
    );
    let imported_json: serde_json::Value = serde_json::from_slice(&imported.body).unwrap();
    assert_eq!(imported_json["succeeded"], true, "{imported_json}");

    let listing = request(
        port,
        "GET /api/media?offset=0&limit=50 HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    let listing_body = String::from_utf8_lossy(&listing.body).into_owned();
    assert!(
        listing_body.contains("tiny_anim-gif"),
        "the converted video must appear in the Media Bin: {listing_body}"
    );

    let saved = post(port, "/api/save", b"");
    assert_eq!(saved.status, 200);
    let project_text = or_core::project_json_text(fixture.scratch.join("remote.orproj"))
        .expect("the saved project file");
    let project: serde_json::Value = serde_json::from_str(&project_text).unwrap();
    let entries = project["project"]["media"].as_array().expect("media rows");
    assert!(
        entries.iter().any(|entry| {
            entry["source"]["kind"] == "project_file"
                && entry["source"]["uri"]
                    .as_str()
                    .is_some_and(|uri| uri.starts_with("media/tiny_anim-gif"))
        }),
        "the saved project should own the converted asset portably: {project_text}"
    );
}

/// Lists the local-IPC runtime directories that carry a descriptor for
/// `project_id`. A host that is alive owns one; a closed one owns none.
fn ipc_runtime_dirs_for(project_id: &str) -> Vec<std::path::PathBuf> {
    let root = or_platform::host()
        .paths()
        .runtime_temp_dir
        .unwrap_or_else(std::env::temp_dir);
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                return false;
            };
            if !name.starts_with("or-ipc-") {
                return false;
            }
            std::fs::read_to_string(path.join("endpoint.json"))
                .ok()
                .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
                .and_then(|value| value["project_id"].as_str().map(str::to_owned))
                .is_some_and(|id| id == project_id)
        })
        .collect()
}

/// Closing a browser-owned project must stop its local IPC server and drain its
/// preview runtime, not only mark the shared session closing.
///
/// The 2026-12-28 audit measured the leak: `/api/close` on a project the browser
/// opened left the IPC worker thread holding the live host — and through its
/// handlers the preview runtime and its decoder sessions — alive, so each
/// open/play/close cycle kept `av:ffv1`/`av:h264` threads and media file
/// descriptors forever. The IPC descriptor is the visible half of that: before
/// the teardown it stayed on disk and answering; after it, the server stops and
/// its runtime directory is removed.
#[test]
fn closing_a_browser_owned_project_stops_its_ipc_server() {
    let _web = web_surface_test_guard();
    let scratch = Scratch::new("web-surface-close-teardown");
    let path = scratch.join("browser-owned.orproj");
    or_app_bridge::api::web_surface::start_web_surface_detached("127.0.0.1".to_owned(), 0)
        .expect("the detached surface starts");
    let port = or_app_bridge::api::web_surface::web_surface_state_detached()
        .expect("the surface state")
        .port;
    let body = serde_json::json!({"path": path.display().to_string(), "name": "Browser Owned"});
    let created = post(port, "/api/projects/create", body.to_string().as_bytes());
    assert_eq!(
        created.status,
        200,
        "{}",
        String::from_utf8_lossy(&created.body)
    );
    let session: serde_json::Value = serde_json::from_slice(
        &request(port, "GET /api/session HTTP/1.1\r\nHost: x\r\n\r\n", b"").body,
    )
    .expect("a session");
    let project_id = session["project_id"]
        .as_str()
        .expect("project id")
        .to_owned();
    let instance_id = session["project_instance_id"]
        .as_str()
        .expect("instance id")
        .to_owned();
    assert!(
        !ipc_runtime_dirs_for(&project_id).is_empty(),
        "an open browser-owned project keeps its local IPC endpoint"
    );

    let close = post(
        port,
        "/api/close",
        serde_json::json!({"project_instance_id": instance_id, "discard_unsaved": true})
            .to_string()
            .as_bytes(),
    );
    assert_eq!(
        close.status,
        200,
        "{}",
        String::from_utf8_lossy(&close.body)
    );

    assert!(
        ipc_runtime_dirs_for(&project_id).is_empty(),
        "closing must stop the local IPC server, not leave its endpoint alive"
    );
    // The registry entry is gone too: a fresh host may open the same path.
    let reopened = or_app_bridge::api::project::open_project(path.display().to_string()).is_ok();
    assert!(
        reopened,
        "the closed project must be openable again by a new host"
    );
    let _ = or_app_bridge::api::web_surface::reset_web_surface_for_tests();
}

/// Desktop closes a project the browser was viewing: `/api/session` must report
/// "no project" (a clean empty session), not stay stuck on the borrowed entry
/// whose shared host is closing (`503 WEB_SESSION_CLOSING`).
///
/// The borrowed entry comes from the canonical `tabs.json` the desktop writes;
/// on close the desktop marks the shared host closing and removes the tab. The
/// web workspace's sync used to keep that borrowed entry alive while the tab
/// file still named it (and its `describe()` then answered `SessionClosing`)
/// — leaving the page unable to open another project without a restart.
#[test]
fn closing_the_desktop_project_clears_the_borrowed_web_session() {
    let _web = web_surface_test_guard();
    let mut fixture = Fixture::new("desktop-close-web-session");
    // A flat directory name (not the scratch path, whose separators would make
    // `remove_dir_all` leave empty `or-web-surface-sync-<pid>-/tmp` ancestors
    // behind under the OS temp dir).
    let scratch_name = fixture
        .scratch
        .path()
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let support = std::env::temp_dir().join(format!(
        "or-web-surface-sync-{}-{scratch_name}",
        std::process::id(),
    ));
    let _ = std::fs::remove_dir_all(&support);
    // `OR_DATA_ROOT` names the app-support folder itself on every host (the
    // Linux XDG id folder and the macOS bundle-id folder both collapse to it
    // under the shared contract), so the canonical `tabs.json` this test writes
    // is the one the surface reads on either OS.
    let support_root = support.clone();
    std::fs::create_dir_all(&support_root).expect("support root");
    let previous_data_home = std::env::var_os("OR_DATA_ROOT");
    // SAFETY: this test is serialised by `WEB_SURFACE_LOCK`; the env var is set
    // for the duration of this single test.
    unsafe {
        std::env::set_var("OR_DATA_ROOT", &support);
    }
    let tabs_path = support_root.join("tabs.json");
    let session = fixture.handle.summary().expect("the project describes");
    let project_id = session.project_id.clone();
    or_app_bridge::api::workspace_session::save_workspace_session(
        tabs_path.display().to_string(),
        vec![or_app_bridge::api::workspace_session::RememberedTab {
            project_id: project_id.clone(),
            path: fixture.scratch.join("remote.orproj").display().to_string(),
            playhead: String::new(),
            selected_clip_id: None,
            selected_track_id: None,
            scroll_pixels: 0,
            zoom_per_mille: 0,
            group_id: String::new(),
        }],
        project_id.clone(),
        Vec::new(),
    )
    .expect("the canonical tab row writes");
    or_app_bridge::api::web_surface::set_canonical_workspace_sync_for_tests(true);
    let port = fixture.start();
    let opened = request(port, "GET /api/session HTTP/1.1\r\nHost: x\r\n\r\n", b"");
    assert_eq!(opened.status, 200);
    let opened_body: serde_json::Value =
        serde_json::from_slice(&opened.body).expect("a session body");
    assert_eq!(opened_body["project_id"], project_id);

    // The desktop window closes its project (clean one, no edits).
    let result = fixture.handle.close(false, false);
    assert!(result.succeeded, "{}", result.message);
    let after = request(port, "GET /api/session HTTP/1.1\r\nHost: x\r\n\r\n", b"");
    assert_eq!(
        after.status,
        200,
        "a closed desktop project must read as an empty session, not WEB_SESSION_CLOSING: {}",
        String::from_utf8_lossy(&after.body)
    );
    let after_body: serde_json::Value =
        serde_json::from_slice(&after.body).expect("a session body");
    assert_eq!(
        after_body["project_id"],
        serde_json::Value::Null,
        "the borrowed entry is gone once the desktop host closed"
    );

    // Restore the environment and the default sync state.
    // SAFETY: this test binary is single-threaded at this point and this
    // function is the only reader/writer of OR_DATA_ROOT.
    unsafe {
        match previous_data_home {
            Some(value) => std::env::set_var("OR_DATA_ROOT", value),
            None => std::env::remove_var("OR_DATA_ROOT"),
        }
    }
    or_app_bridge::api::web_surface::set_canonical_workspace_sync_for_tests(false);
    let _ = std::fs::remove_dir_all(&support);
}
