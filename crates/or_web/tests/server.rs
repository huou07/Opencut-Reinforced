//! The web server over a real session on a real socket.
#![allow(clippy::type_complexity)]
//!
//! Everything here starts the server on port 0 and speaks to it with a plain TCP
//! client: the point of the crate is that a browser gets the project's own
//! answers, so the lanes read the wire rather than calling the routes directly.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A Windows path pasted after `file://` is not a file URI, and the fixture no
/// longer builds one that way.
///
/// This is the defect the Windows gate found in `add_media`: the pasted form has no
/// leading slash to separate the scheme from the path, so `C:\Users\…` becomes the
/// URI's HOST and `MediaSourceUri::parse` refuses it. Proving it here means the
/// failure is visible on a Linux host too, where `from_file_path` is the only shape
/// that would ever have been exercised.
#[test]
fn a_pasted_windows_path_is_not_a_file_uri() {
    let pasted = r"file://C:\Users\hp\clip.mkv";
    assert!(
        MediaSourceRef::local_file(pasted).is_err(),
        "the paste form must be refused, or the fixture's old line was never wrong"
    );
    // And the built form, when the host can build one at all, carries no drive
    // letter as a host. On a POSIX host `from_file_path` refuses a path it cannot
    // make absolute — which is correct, and why the assertion is conditional: what
    // must never happen is a URI whose HOST is `C`.
    if let Ok(source) = MediaSourceRef::from_file_path(std::path::Path::new("C:/Users/hp/clip.mkv"))
    {
        let uri = source.uri();
        assert!(
            !uri.starts_with("file://C"),
            "a drive letter must never become the URI host: {uri}"
        );
    }
}

/// A probe the import matrix accepts, so a fixture needs no ffprobe to exist.
const PROBE: &[u8] = br#"{"format":{"format_name":"matroska,webm","duration":"1.000000"},"streams":[{"index":0,"codec_type":"video","codec_name":"ffv1","width":16,"height":16,"pix_fmt":null,"avg_frame_rate":"24/1","duration":null}]}"#;

use or_core::{
    ApplicationRequest, ApplicationResponse, CommandEnvelope, MediaId, MediaSourceRef,
    ProjectFileSession, ProjectId, ProjectInstanceId, ProjectRevision, QueryEnvelope, QueryResult,
    TrackId, TrackKind, prepare_media_import_from_probe,
};
use or_ipc::LiveProjectHost;
use or_scratch::Scratch;
use or_web::{
    FrameError, FrameReply, FrameRequest, MediaArtifact, MediaArtifactHandler,
    MediaArtifactOutcome, MediaImportHandler, MediaImportOutcome, PreviewFrameHandler,
    PreviewPreset, PreviewStateSnapshot, PreviewTransitionHandler, TickFrameReply, TransportAction,
    WebProjectHosting, WebProjectSurface, WebServer, WebServerConfig,
};

struct Fixture {
    scratch: Scratch,
    host: LiveProjectHost,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let scratch = Scratch::new(name);
        let project_path = scratch.join("remote.orproj");
        let session = ProjectFileSession::create_new(&project_path, "Remote").unwrap();
        let host = LiveProjectHost::in_process_with_runtimes(session, None, None, None);
        Self { scratch, host }
    }

    fn ids(&self) -> (ProjectId, ProjectInstanceId) {
        let summary = self.host.describe().unwrap().summary;
        (summary.project_id, summary.project_instance_id)
    }

    fn add_media(&self, path: &std::path::Path, revision: u64) -> MediaId {
        let (project_id, instance_id) = self.ids();
        // Built from the native path, not by pasting one after `file://`. The
        // pasted form is a valid URI only where a path starts with `/`: on Windows
        // `C:\Users\…` becomes `file://C:\Users\…`, whose host is `C`, so
        // `MediaSourceUri::parse` refused it and six lanes of this file panicked at
        // `add_media` with `called Result::unwrap() on an Err value: Invalid`.
        // Measured on the Windows gate of 2026-12-08.
        let item = prepare_media_import_from_probe(
            MediaSourceRef::from_file_path(path).unwrap(),
            PROBE,
            std::fs::metadata(path).unwrap().len(),
        )
        .unwrap();
        let id = item.id();
        let envelope = CommandEnvelope::add_media(
            project_id,
            instance_id,
            ProjectRevision::new(revision),
            item,
        );
        let response = self
            .host
            .handle_application_request(ApplicationRequest::Command(envelope))
            .unwrap();
        assert!(
            matches!(response, ApplicationResponse::Command(_)),
            "{response:?}"
        );
        id
    }
}

struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Reply {
    fn body_as_str(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.body).expect("the reply is JSON")
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

fn request(address: std::net::SocketAddr, head: &str, body: &[u8]) -> Reply {
    let mut stream = TcpStream::connect(address).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut payload = head.as_bytes().to_vec();
    if !body.is_empty() {
        payload.extend_from_slice(body);
    }
    stream.write_all(&payload).unwrap();
    read_reply(&mut stream)
}

fn read_reply(stream: &mut TcpStream) -> Reply {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let status: u16 = line
        .split(' ')
        .nth(1)
        .expect("a status line")
        .parse()
        .expect("a status code");
    let mut headers = Vec::new();
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).unwrap();
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        let (name, value) = header.split_once(':').expect("a header");
        headers.push((name.trim().to_owned(), value.trim().to_owned()));
    }
    let content_length = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("Content-Length"))
        .and_then(|(_, value)| value.parse::<usize>().ok());
    let mut body = Vec::new();
    if let Some(length) = content_length {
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

fn start(fixture: &Fixture) -> WebServer {
    WebServer::start(
        fixture.host.shared_handle(),
        &WebServerConfig {
            host: "127.0.0.1".to_owned(),
            port: 0,
            bundle: None,
        },
        None,
    )
    .unwrap()
}

fn post(address: std::net::SocketAddr, path: &str, body: &[u8]) -> Reply {
    let head = format!(
        "POST {path} HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    request(address, &head, body)
}

#[test]
fn wildcard_bind_is_refused_and_auto_avoids_lan_interfaces() {
    let fixture = Fixture::new("web-safe-bind");
    let wildcard = WebServer::start(
        fixture.host.shared_handle(),
        &WebServerConfig {
            host: "0.0.0.0".to_owned(),
            port: 0,
            bundle: None,
        },
        None,
    );
    let error = match wildcard {
        Ok(_) => panic!("wildcard bind must be refused without explicit opt-in"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "WEB_INVALID_ADDRESS");
    let v6 = WebServer::start(
        fixture.host.shared_handle(),
        &WebServerConfig {
            host: "::".to_owned(),
            port: 0,
            bundle: None,
        },
        None,
    );
    assert!(v6.is_err(), "IPv6 wildcard bind must also be refused");
    let auto = or_web::default_web_bind_addresses();
    assert!(auto.contains(&std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)));
    for address in auto {
        if address.is_loopback() {
            continue;
        }
        let text = address.to_string();
        assert!(
            !text.starts_with("192.168.") && !text.starts_with("172.17."),
            "auto bind must only add VPN interfaces, not LAN/docker: {text}"
        );
    }
    let parsed = or_web::resolve_web_bind_addresses("127.0.0.1").unwrap();
    assert_eq!(
        parsed,
        vec![std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)]
    );
}

#[test]
fn multiple_explicit_bind_addresses_share_one_port() {
    // A second loopback alias (127.0.0.2) is routable on Linux but not on
    // every host (macOS answers EADDRNOTAVAIL unless a loopback alias is
    // configured). The policy accepts both; the bind only works where the OS
    // grants the address, so a host that refuses it is skipped rather than
    // reported as a failure of the bind-list rule.
    if std::net::TcpListener::bind("127.0.0.2:0").is_err() {
        eprintln!(
            "skipping multiple_explicit_bind_addresses_share_one_port: 127.0.0.2 is not bindable here"
        );
        return;
    }
    let fixture = Fixture::new("web-multi-bind");
    let server = WebServer::start(
        fixture.host.shared_handle(),
        &WebServerConfig {
            host: "127.0.0.1,127.0.0.2".to_owned(),
            port: 0,
            bundle: None,
        },
        None,
    )
    .unwrap();
    let port = server.address().port();
    for ip in ["127.0.0.1", "127.0.0.2"] {
        let reply = request(
            std::net::SocketAddr::new(ip.parse().unwrap(), port),
            "GET /api/health HTTP/1.1\r\nHost: x\r\n\r\n",
            b"",
        );
        assert_eq!(reply.status, 200);
    }
}

#[test]
fn the_server_answers_health_and_the_app_facts() {
    let fixture = Fixture::new("web-health");
    let server = start(&fixture);
    let address = server.address();

    let health = request(address, "GET /api/health HTTP/1.1\r\nHost: x\r\n\r\n", b"");
    assert_eq!(
        health.status,
        200,
        "{}",
        String::from_utf8_lossy(&health.body)
    );
    assert_eq!(String::from_utf8_lossy(&health.body), r#"{"status":"ok"}"#);

    // A page served by this window reads the window's own version, not one compiled
    // into the bundle: two answers to "which build is this" is one too many.
    let app_info = request(
        address,
        "GET /api/app-info HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(app_info.status, 200);
    let app_info_body = String::from_utf8_lossy(&app_info.body).to_string();
    assert!(
        app_info_body.contains(&format!(r#""version":"{}""#, or_core::app_info().version)),
        "{app_info_body}"
    );
    assert!(
        app_info_body.contains(&format!(r#""name":"{}""#, or_core::app_info().name)),
        "{app_info_body}"
    );

    let capabilities = request(
        address,
        "GET /api/capabilities HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(capabilities.status, 200);
    let capabilities_body = String::from_utf8_lossy(&capabilities.body).to_string();
    assert!(
        capabilities_body.starts_with(r#"{"capabilities":["#),
        "{capabilities_body}"
    );
    for capability in or_core::capabilities() {
        assert!(
            capabilities_body.contains(&format!(
                r#"{{"id":"{}","version":{}}}"#,
                capability.id, capability.version
            )),
            "{} is missing from {capabilities_body}",
            capability.id
        );
    }
}

#[test]
fn a_persistent_connection_serves_more_than_one_request() {
    let fixture = Fixture::new("web-keep-alive");
    let server = start(&fixture);
    let address = server.address();
    let mut stream = TcpStream::connect(address).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let head = b"GET /api/health HTTP/1.1\r\nHost: x\r\n\r\n";
    for expected in 0..3 {
        stream.write_all(head).unwrap();
        let reply = read_reply(&mut stream);
        assert_eq!(reply.status, 200);
        assert_eq!(
            reply.header("Connection"),
            Some("keep-alive"),
            "an HTTP/1.1 request without `Connection: close` keeps the socket"
        );
        assert_eq!(reply.body_as_str(), r#"{"status":"ok"}"#);
        assert_eq!(fixture.ids().0.to_string().len(), 36, "fixture {expected}");
    }
    stream
        .write_all(b"GET /api/health HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
        .unwrap();
    let closed = read_reply(&mut stream);
    assert_eq!(closed.status, 200);
    assert_eq!(closed.header("Connection"), Some("close"));
}

#[test]
fn a_query_through_the_web_route_matches_the_host_answer() {
    let fixture = Fixture::new("web-query");
    let server = start(&fixture);
    let (project_id, instance_id) = fixture.ids();

    let envelope = ApplicationRequest::Query(QueryEnvelope::media_list(
        project_id,
        instance_id,
        0,
        10,
        None,
    ));
    let body = serde_json::to_vec(&envelope).unwrap();
    let reply = post(server.address(), "/api/query", &body);
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );

    let decoded: ApplicationResponse = serde_json::from_slice(&reply.body).unwrap();
    assert!(
        matches!(decoded, ApplicationResponse::Query(_)),
        "{decoded:?}"
    );

    let direct = fixture.host.handle_application_request(envelope).unwrap();
    assert_eq!(
        direct, decoded,
        "the web route must be the host's own answer"
    );
}

/// The two shapes the served page is written against.
///
/// Both of them cost a debugging session on 2026-12-08, and neither is visible in a
/// route that only says "it answered 200": the page first read query fields off the
/// envelope instead of its `result`, so every list drew its empty state over a project
/// that had rows, and it first asked `media.list` for 500 items, which the core refuses
/// rather than truncates. The page pages now; the reason it must is asserted here.
/// The track list a browser draws, in the shape the page decodes.
///
/// The Dart lane `apps/or_app/test/remote_timeline_tracks_test.dart` decodes
/// `apps/or_app/test/fixtures/timeline-tracks-v2.json`, which is this query's answer
/// captured from `or timeline tracks --json` on 2026-12-09. This lane asserts the
/// route still answers with the keys that decoder reads, so a rename on either side
/// fails here rather than drawing an empty timeline.
#[test]
fn the_track_query_answers_the_keys_the_page_reads() {
    let fixture = Fixture::new("web-tracks-shape");
    let server = start(&fixture);
    let (project_id, instance_id) = fixture.ids();

    // The fixture starts with no tracks; the page's own command adds one, which is
    // also what proves the query and the command agree about a track's identity.
    let track_id = TrackId::generate();
    let command = CommandEnvelope::add_timeline_track(
        project_id,
        instance_id,
        ProjectRevision::new(0),
        track_id,
        TrackKind::Video,
    );
    fixture
        .host
        .handle_application_request(ApplicationRequest::Command(command))
        .unwrap();

    let envelope = serde_json::json!({
        "kind": "query",
        "request": {
            "query_id": "timeline.tracks",
            "schema_version": 2,
            "project_id": project_id,
            "project_instance_id": instance_id,
            "arguments": {},
        },
    });
    let reply = post(
        server.address(),
        "/api/query",
        &serde_json::to_vec(&envelope).unwrap(),
    );
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    let decoded: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    let result = &decoded["result"];
    assert_eq!(result["query_id"], "timeline.tracks");
    assert_eq!(result["schema_version"], 2);
    let tracks = result["timeline_tracks_v2"]
        .as_array()
        .unwrap_or_else(|| panic!("no timeline_tracks_v2 in {result}"));
    assert!(!tracks.is_empty(), "the fixture project has one track");
    for track in tracks {
        for key in ["track_id", "kind", "clip_count", "state"] {
            assert!(!track[key].is_null(), "{key} is missing from {track}");
        }
        for key in ["locked", "visible", "muted", "solo"] {
            assert!(
                !track["state"][key].is_null(),
                "{key} is missing from {}",
                track["state"]
            );
        }
    }
}

/// The clip page a browser draws, in the shape the page decodes.
///
/// The Dart lane `apps/or_app/test/remote_timeline_clips_test.dart` decodes
/// `apps/or_app/test/fixtures/timeline-clips-v2.json`, captured from
/// `or timeline clips --json` on 2026-12-09. This asserts the route still answers that
/// envelope with the keys the decoder reads.
#[test]
fn the_clip_query_answers_the_page_shape_the_page_reads() {
    let fixture = Fixture::new("web-clips-shape");
    let server = start(&fixture);
    let (project_id, instance_id) = fixture.ids();

    let track_id = TrackId::generate();
    fixture
        .host
        .handle_application_request(ApplicationRequest::Command(
            CommandEnvelope::add_timeline_track(
                project_id,
                instance_id,
                ProjectRevision::new(0),
                track_id,
                TrackKind::Video,
            ),
        ))
        .unwrap();

    let envelope = serde_json::json!({
        "kind": "query",
        "request": {
            "query_id": "timeline.clips",
            "schema_version": 2,
            "project_id": project_id,
            "project_instance_id": instance_id,
            "arguments": { "track_id": track_id, "offset": 0, "limit": 100 },
        },
    });
    let reply = post(
        server.address(),
        "/api/query",
        &serde_json::to_vec(&envelope).unwrap(),
    );
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    let decoded: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    let page = &decoded["result"]["timeline_clip_page_v2"];
    assert_eq!(page["track_id"], serde_json::json!(track_id));
    for key in ["items", "total_count", "offset", "limit"] {
        assert!(!page[key].is_null(), "{key} is missing from {page}");
    }
    assert_eq!(page["items"].as_array().map(Vec::len), Some(0));
}

/// The sequence settings a browser reads, in the shape the page decodes.
///
/// The Dart lane `apps/or_app/test/remote_timeline_settings_test.dart` decodes
/// `apps/or_app/test/fixtures/timeline-sequence-settings.json`, captured from
/// `or timeline settings --json` on 2026-12-09.
#[test]
fn the_sequence_settings_query_answers_the_shape_the_page_reads() {
    let fixture = Fixture::new("web-settings-shape");
    let server = start(&fixture);
    let (project_id, instance_id) = fixture.ids();

    let envelope = serde_json::json!({
        "kind": "query",
        "request": {
            "query_id": "timeline.sequence.settings",
            "schema_version": 1,
            "project_id": project_id,
            "project_instance_id": instance_id,
            "arguments": {},
        },
    });
    let reply = post(
        server.address(),
        "/api/query",
        &serde_json::to_vec(&envelope).unwrap(),
    );
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    let decoded: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    let settings = &decoded["result"]["timeline_sequence_settings"];
    assert!(
        settings.is_object(),
        "no timeline_sequence_settings in {decoded}"
    );
    for key in [
        "sequence_frame_rate",
        "sequence_canvas",
        "shutter",
        "master",
    ] {
        assert!(
            settings.get(key).is_some(),
            "{key} is missing from {settings}"
        );
    }
    assert!(
        !settings["shutter"]["fraction_basis_points"].is_null(),
        "the shutter's basis points are what the page displays: {settings}"
    );
}

/// The media library a browser draws, in the shape the page decodes.
///
/// The Dart lane `apps/or_app/test/remote_media_page_test.dart` decodes
/// `apps/or_app/test/fixtures/media-page.json`, captured from
/// `or media list --json` on 2026-12-09.
#[test]
fn the_media_query_answers_the_page_shape_the_page_reads() {
    let fixture = Fixture::new("web-media-shape");
    let server = start(&fixture);
    let (project_id, instance_id) = fixture.ids();

    let envelope = serde_json::json!({
        "kind": "query",
        "request": {
            "query_id": "media.list",
            "schema_version": 1,
            "project_id": project_id,
            "project_instance_id": instance_id,
            "arguments": { "offset": 0, "limit": 10 },
        },
    });
    let reply = post(
        server.address(),
        "/api/query",
        &serde_json::to_vec(&envelope).unwrap(),
    );
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    let decoded: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    let page = &decoded["result"]["media_page"];
    for key in ["items", "total_count", "offset", "limit"] {
        assert!(!page[key].is_null(), "{key} is missing from {page}");
    }
}

/// The marker page, in the shape the page decodes.
///
/// The Dart lane `apps/or_app/test/remote_timeline_markers_test.dart` decodes
/// `apps/or_app/test/fixtures/timeline-markers.json`, captured from
/// `or timeline markers --json` on 2026-12-09.
#[test]
fn the_marker_query_answers_the_page_shape_the_page_reads() {
    let fixture = Fixture::new("web-marker-shape");
    let server = start(&fixture);
    let (project_id, instance_id) = fixture.ids();

    let envelope = serde_json::json!({
        "kind": "query",
        "request": {
            "query_id": "timeline.markers",
            "schema_version": 1,
            "project_id": project_id,
            "project_instance_id": instance_id,
            "arguments": { "offset": 0, "limit": 100 },
        },
    });
    let reply = post(
        server.address(),
        "/api/query",
        &serde_json::to_vec(&envelope).unwrap(),
    );
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    let decoded: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    let page = &decoded["result"]["timeline_marker_page"];
    for key in ["items", "total_count", "offset", "limit"] {
        assert!(!page[key].is_null(), "{key} is missing from {page}");
    }
}

#[test]
fn the_query_route_answers_the_envelope_the_page_unwraps() {
    let fixture = Fixture::new("web-page-shape");
    let server = start(&fixture);
    let (project_id, instance_id) = fixture.ids();

    let envelope = ApplicationRequest::Query(QueryEnvelope::media_list(
        project_id,
        instance_id,
        0,
        or_core::MAX_MEDIA_PAGE_SIZE,
        None,
    ));
    let reply = post(
        server.address(),
        "/api/query",
        &serde_json::to_vec(&envelope).unwrap(),
    );
    assert_eq!(reply.status, 200);
    let decoded: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    assert_eq!(decoded["kind"], "query");
    assert!(
        decoded["result"]["media_page"].is_object(),
        "the page reads `result`, so the result must be the object it reads: {decoded}"
    );

    let too_large = ApplicationRequest::Query(QueryEnvelope::media_list(
        project_id,
        instance_id,
        0,
        or_core::MAX_MEDIA_PAGE_SIZE + 1,
        None,
    ));
    let refused = post(
        server.address(),
        "/api/query",
        &serde_json::to_vec(&too_large).unwrap(),
    );
    assert_eq!(
        refused.status,
        409,
        "the core refuses an oversized page rather than truncating it, which is why the \
         page asks for {MAX} at a time",
        MAX = or_core::MAX_MEDIA_PAGE_SIZE
    );
    let refusal: serde_json::Value = serde_json::from_slice(&refused.body).unwrap();
    assert_eq!(refusal["code"], "INVALID_ARGUMENTS");
}

#[test]
fn a_command_through_the_web_route_edits_the_live_project() {
    let fixture = Fixture::new("web-command");
    let server = start(&fixture);
    let (project_id, instance_id) = fixture.ids();
    let envelope = ApplicationRequest::Command(CommandEnvelope::rename_project(
        project_id,
        instance_id,
        ProjectRevision::INITIAL,
        "Renamed over the web".to_owned(),
    ));
    let body = serde_json::to_vec(&envelope).unwrap();
    let reply = post(server.address(), "/api/command", &body);
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );

    let summary = fixture.host.describe().unwrap().summary;
    assert_eq!(summary.name, "Renamed over the web");
    assert_eq!(summary.project_revision, ProjectRevision::new(1));
}

#[test]
fn closing_a_dirty_project_is_refused_until_the_caller_permits_the_loss() {
    let fixture = Fixture::new("web-close");
    let server = start(&fixture);
    // Make the project dirty through the same route a page writes with.
    let (project_id, instance_id) = fixture.ids();
    let envelope = ApplicationRequest::Command(CommandEnvelope::rename_project(
        project_id,
        instance_id,
        ProjectRevision::INITIAL,
        "Renamed but not saved".to_owned(),
    ));
    let body = serde_json::to_vec(&envelope).unwrap();
    assert_eq!(post(server.address(), "/api/command", &body).status, 200);

    // A body that says nothing asks for the safe thing.
    let reply = post(server.address(), "/api/close", b"");
    assert_eq!(reply.status, 409);
    let decoded: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    assert_eq!(decoded["code"], "WEB_UNSAVED_CHANGES");

    // Permitting the loss closes it, and a second close says so instead of closing twice.
    let reply = post(
        server.address(),
        "/api/close",
        br#"{"discard_unsaved":true}"#,
    );
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    let decoded: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    assert_eq!(decoded["closed"], true);

    let reply = post(server.address(), "/api/close", b"");
    assert_eq!(reply.status, 409);
    let decoded: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    assert_eq!(decoded["code"], "WEB_SESSION_CLOSING");

    // The session really is closing: the routes that read it now refuse.
    let reply = post(server.address(), "/api/save", b"");
    assert_eq!(reply.status, 503);
}

#[test]
fn a_stale_revision_is_refused_with_the_core_code() {
    let fixture = Fixture::new("web-stale");
    let server = start(&fixture);
    let (project_id, instance_id) = fixture.ids();
    let envelope = ApplicationRequest::Command(CommandEnvelope::rename_project(
        project_id,
        instance_id,
        ProjectRevision::new(9),
        "Too sure".to_owned(),
    ));
    let body = serde_json::to_vec(&envelope).unwrap();
    let reply = post(server.address(), "/api/command", &body);
    assert_eq!(reply.status, 409);
    let decoded: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    assert_eq!(decoded["code"], "REVISION_CONFLICT");
}

#[test]
fn a_media_byte_range_comes_back_as_partial_content() {
    let fixture = Fixture::new("web-range");
    let media_path = fixture.scratch.join("clip.bin");
    let bytes: Vec<u8> = (0..=255u8).cycle().take(4096).collect();
    std::fs::write(&media_path, &bytes).unwrap();
    let media_id = fixture.add_media(&media_path, 0);
    let server = start(&fixture);

    let head = format!(
        "GET /api/media/{media_id}/stream HTTP/1.1\r\nHost: x\r\nRange: bytes=100-199\r\n\r\n"
    );
    let reply = request(server.address(), &head, b"");
    assert_eq!(
        reply.status,
        206,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    assert_eq!(reply.header("Content-Range"), Some("bytes 100-199/4096"));
    assert_eq!(reply.header("Accept-Ranges"), Some("bytes"));
    assert_eq!(reply.body, bytes[100..=199]);
}

#[test]
fn a_suffix_range_serves_the_tail_of_the_file() {
    let fixture = Fixture::new("web-suffix");
    let media_path = fixture.scratch.join("clip.bin");
    let bytes: Vec<u8> = (0..=255u8).cycle().take(1024).collect();
    std::fs::write(&media_path, &bytes).unwrap();
    let media_id = fixture.add_media(&media_path, 0);
    let server = start(&fixture);

    let head = format!("GET /api/media/{media_id}/stream HTTP/1.1\r\nRange: bytes=-16\r\n\r\n");
    let reply = request(server.address(), &head, b"");
    assert_eq!(reply.status, 206);
    assert_eq!(reply.header("Content-Range"), Some("bytes 1008-1023/1024"));
    assert_eq!(reply.body, bytes[1008..]);
}

#[test]
fn a_whole_file_without_a_range_is_served_once() {
    let fixture = Fixture::new("web-whole");
    let media_path = fixture.scratch.join("clip.mp4");
    std::fs::write(&media_path, b"abcdefgh").unwrap();
    let media_id = fixture.add_media(&media_path, 0);
    let server = start(&fixture);

    let head = format!("GET /api/media/{media_id}/stream HTTP/1.1\r\n\r\n");
    let reply = request(server.address(), &head, b"");
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("Content-Type"), Some("video/mp4"));
    assert_eq!(reply.body, b"abcdefgh");
}

#[test]
fn a_range_past_the_end_is_refused_and_says_how_long_the_file_is() {
    let fixture = Fixture::new("web-416");
    let media_path = fixture.scratch.join("clip.bin");
    std::fs::write(&media_path, b"0123456789").unwrap();
    let media_id = fixture.add_media(&media_path, 0);
    let server = start(&fixture);

    let head = format!("GET /api/media/{media_id}/stream HTTP/1.1\r\nRange: bytes=100-200\r\n\r\n");
    let reply = request(server.address(), &head, b"");
    assert_eq!(reply.status, 416);
    assert_eq!(reply.header("Content-Range"), Some("bytes */10"));
}

/// A media item is named the way both halves of the page read it.
///
/// The page labels a clip and a library row with `source.uri`, and its first version
/// read that as an object with a `path` — the item said `"uri": "file:///…"`, so the
/// label fell through to the literal word `clip`, and the library row's second line
/// read `streams[0].type`, where a stream says `kind`. Both are shapes of the answer
/// this route gives, so they are asserted here rather than only in a browser.
#[test]
fn a_media_item_answers_the_string_and_the_kind_the_page_reads() {
    let fixture = Fixture::new("web-media-shape");
    let media_path = fixture.scratch.join("clip.mp4");
    std::fs::write(&media_path, b"not really a film").unwrap();
    fixture.add_media(&media_path, 0);
    let server = start(&fixture);
    let (project_id, instance_id) = fixture.ids();

    let envelope = ApplicationRequest::Query(QueryEnvelope::media_list(
        project_id,
        instance_id,
        0,
        or_core::MAX_MEDIA_PAGE_SIZE,
        None,
    ));
    let reply = post(
        server.address(),
        "/api/query",
        &serde_json::to_vec(&envelope).unwrap(),
    );
    assert_eq!(reply.status, 200);
    let decoded: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    let item = &decoded["result"]["media_page"]["items"][0];
    assert!(
        item["source"]["uri"].is_string(),
        "the page reads `source.uri` as a string: {item}"
    );
    assert_eq!(item["source"]["kind"], "local_file");
    assert!(
        item["metadata"]["streams"][0]["kind"].is_string(),
        "a stream names its kind, and the page prints that word: {item}"
    );
    assert!(
        item["metadata"]["format_names"]
            .as_array()
            .is_some_and(|names| !names.is_empty()),
        "the library's first fact is the format names: {item}"
    );
}

/// The page has no verb for opening or switching a project, and that absence is
/// the product's answer rather than an omission.
///
/// A browser follows the project the desktop window has open (see
/// `docs/features/remote-web-surface.md`). If a command named `project.open` ever
/// appeared in the catalogue without a host-side lifecycle behind it, the page
/// would find a verb that cannot do what it says. Pinning the absence here means
/// adding one is a deliberate change: this test fails, the docs and the gateway
/// have to be updated together.
#[test]
fn the_page_has_no_command_that_opens_a_project() {
    for id in ["project.open", "project.switch", "project.load"] {
        assert!(
            !or_core::command_catalog()
                .iter()
                .any(|descriptor| descriptor.id == id),
            "`{id}` is published, but no host lifecycle executes it yet"
        );
    }
}

/// Every command id the PAGE'S OWN GATEWAY sends is one the core publishes.
///
/// `apps/or_app/lib/project/remote_project_gateway.dart` is the browser's client, and a
/// typo there is not a compile error: the host answers `UnknownCommand` at runtime, which
/// on a page reads as "the host refused" long after the gesture. The Dart file is scanned
/// as text for the ids it names, so the two languages cannot drift apart silently.
#[test]
fn every_command_id_the_browser_gateway_sends_is_one_the_core_publishes() {
    let gateway = include_str!("../../../apps/or_app/lib/project/remote_project_gateway.dart");
    let mut checked = 0;
    for line in gateway.lines() {
        let Some(at) = line.find("_actionFromCommand('") else {
            continue;
        };
        let rest = &line[at + "_actionFromCommand('".len()..];
        let Some(id) = rest.split('\'').next() else {
            continue;
        };
        assert!(
            or_core::command_catalog()
                .iter()
                .any(|descriptor| descriptor.id == id),
            "the browser gateway sends `{id}`, which the core does not publish"
        );
        checked += 1;
    }
    assert!(
        checked >= 5,
        "the gateway's write verbs were not found in remote_project_gateway.dart (found {checked})"
    );
}

#[test]
fn an_unknown_media_id_is_not_found() {
    let fixture = Fixture::new("web-missing-media");
    let server = start(&fixture);
    let head = "GET /api/media/00000000-0000-4000-8000-0000000000ff/stream HTTP/1.1\r\n\r\n";
    let reply = request(server.address(), head, b"");
    assert_eq!(reply.status, 404);
}

#[test]
fn the_event_stream_announces_an_edit() {
    let fixture = Fixture::new("web-events");
    let server = start(&fixture);
    let mut stream = TcpStream::connect(server.address()).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream
        .write_all(b"GET /api/events HTTP/1.1\r\nHost: x\r\n\r\n")
        .unwrap();

    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut head = String::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        if line == "\r\n" || line.is_empty() {
            break;
        }
        head.push_str(&line);
    }
    assert!(head.contains("text/event-stream"), "{head}");

    // The comment frame lands before the first edit, so a waiting reader can tell
    // an open stream from a refused one.
    let mut comment = String::new();
    reader.read_line(&mut comment).unwrap();
    assert!(comment.starts_with(':'), "{comment:?}");

    let (project_id, instance_id) = fixture.ids();
    let envelope = ApplicationRequest::Command(CommandEnvelope::rename_project(
        project_id,
        instance_id,
        ProjectRevision::INITIAL,
        "Edited while watching".to_owned(),
    ));
    let _ = fixture.host.handle_application_request(envelope);

    let mut event = String::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap() == 0 {
            break;
        }
        event.push_str(&line);
        if line.trim().is_empty() && !event.trim().is_empty() {
            break;
        }
    }
    assert!(event.contains("project_changed"), "{event:?}");
}

#[test]
fn saving_through_the_web_route_clears_the_dirty_flag() {
    let fixture = Fixture::new("web-save");
    let server = start(&fixture);
    let (project_id, instance_id) = fixture.ids();
    let envelope = ApplicationRequest::Command(CommandEnvelope::rename_project(
        project_id,
        instance_id,
        ProjectRevision::INITIAL,
        "Saved from a browser".to_owned(),
    ));
    let _ = fixture.host.handle_application_request(envelope);
    assert!(fixture.host.is_dirty().unwrap());

    let reply = request(server.address(), "POST /api/save HTTP/1.1\r\n\r\n", b"");
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    assert!(!fixture.host.is_dirty().unwrap());
    let decoded: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    assert_eq!(decoded["status"], "saved");
    assert_eq!(decoded["project_revision"], 1);
}

#[test]
fn an_unknown_route_and_a_wrong_method_say_which() {
    let fixture = Fixture::new("web-404");
    let server = start(&fixture);
    let missing = request(server.address(), "GET /nope HTTP/1.1\r\n\r\n", b"");
    assert_eq!(missing.status, 404);
    let wrong = request(server.address(), "PUT /api/save HTTP/1.1\r\n\r\n", b"");
    assert_eq!(wrong.status, 405);
}

#[test]
fn the_session_route_reports_the_project_summary() {
    let fixture = Fixture::new("web-session");
    let server = start(&fixture);
    let reply = request(server.address(), "GET /api/session HTTP/1.1\r\n\r\n", b"");
    assert_eq!(reply.status, 200);
    // The route answers the summary the host itself would answer, plus one field the
    // page needs and the document does not carry: whether there is anything to save.
    // The extra field is removed before decoding because `QueryResult` is
    // `deny_unknown_fields` — that strictness is the point of decoding it here, since
    // it proves every other field really is the host's own answer.
    let mut raw: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    assert_eq!(raw["dirty"], serde_json::Value::Bool(false));
    raw.as_object_mut().unwrap().remove("dirty");
    // The page's tab names a file, so the route carries its path too. Removed for
    // the same reason as `dirty`: what remains must be exactly the host's answer.
    assert!(raw.get("path").is_some_and(serde_json::Value::is_string));
    raw.as_object_mut().unwrap().remove("path");
    // A browser workspace carries every open project, so a reload can restore
    // the strip. The fixture has one, and it is the active one.
    let tabs = raw["tabs"].as_array().expect("tabs is a list");
    assert_eq!(tabs.len(), 1);
    assert_eq!(tabs[0]["active"], serde_json::Value::Bool(true));
    raw.as_object_mut().unwrap().remove("tabs");
    let decoded: QueryResult = serde_json::from_value(raw).unwrap();
    assert_eq!(decoded.summary.name, "Remote");
}

#[test]
fn stopping_the_server_releases_the_port() {
    let fixture = Fixture::new("web-stop");
    let mut server = start(&fixture);
    let address = server.address();
    assert!(TcpStream::connect(address).is_ok());
    server.stop();
    let refused = TcpStream::connect_timeout(&address, Duration::from_millis(500));
    assert!(refused.is_err(), "the port is still answering after stop");
}

#[test]
fn a_second_target_reads_the_same_revision_as_the_first() {
    let fixture = Fixture::new("web-shared");
    let server = start(&fixture);
    let shared = fixture.host.shared_handle();
    let (project_id, instance_id) = fixture.ids();

    let envelope = ApplicationRequest::Command(CommandEnvelope::rename_project(
        project_id,
        instance_id,
        ProjectRevision::INITIAL,
        "One revision, two clients".to_owned(),
    ));
    let body = serde_json::to_vec(&envelope).unwrap();
    post(server.address(), "/api/command", &body);

    let summary = shared.describe().unwrap().summary;
    assert_eq!(summary.name, "One revision, two clients");
    assert_eq!(summary.project_revision, ProjectRevision::new(1));
}

#[test]
fn a_frame_request_without_a_preview_runtime_is_refused_clearly() {
    let fixture = Fixture::new("web-no-preview");
    let server = start(&fixture);
    let reply = request(
        server.address(),
        "GET /api/preview/frame?numerator=0&denominator=1 HTTP/1.1\r\n\r\n",
        b"",
    );
    assert_eq!(reply.status, 503);
    let decoded: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    assert_eq!(decoded["code"], "WEB_PREVIEW_UNAVAILABLE");
}

/// One snapshot, so a lane can tell the state the action produced from the one it asked for.
fn snapshot_at(playing: bool, numerator: i64, denominator: u32) -> PreviewStateSnapshot {
    PreviewStateSnapshot {
        position_numerator: numerator,
        position_denominator: denominator,
        playing,
        width: 640,
        height: 360,
        generation: 7,
        frame_sequence: 42,
        carries_sound: true,
        content_end_numerator: Some(30),
        content_end_denominator: Some(1),
        frame_rate_numerator: Some(25),
        frame_rate_denominator: Some(25),
    }
}

/// A project's credits come from the media it holds and the catalogue's own lines, in the
/// order the media appears — read the same way the window reads them.
#[test]
fn a_project_s_credits_are_the_lines_the_catalogue_owes_for_its_media() {
    let fixture = Fixture::new("web-credits");
    let server = start(&fixture);

    // A project with no catalogue-backed media owes nothing, and says so as an empty list
    // rather than as a refusal: nothing owed is not a failure.
    let empty = request(server.address(), "GET /api/credits HTTP/1.1\r\n\r\n", b"");
    assert_eq!(
        empty.status,
        200,
        "{}",
        String::from_utf8_lossy(&empty.body)
    );
    let decoded: serde_json::Value = serde_json::from_slice(&empty.body).unwrap();
    assert_eq!(
        decoded["credits"].as_array().unwrap().len(),
        0,
        "a project whose media names no catalogue entry owes no line"
    );

    // The lines themselves are `or_core::credit_lines`, whose dedupe and order are
    // asserted in `crates/or_core/src/asset_catalog.rs`: this lane is about the route
    // reaching it with the project's ids.
    let credited = or_core::ASSETS
        .iter()
        .find(|entry| !entry.attribution.is_empty())
        .expect("the catalogue carries at least one credited entry");
    assert_eq!(
        or_core::credit_lines([credited.id]),
        vec![credited.attribution.to_owned()],
        "one credited id owes exactly its line"
    );
}

/// The size bound is the engine's arithmetic, reached from the page, and its `null` is a
/// real answer rather than a refusal.
#[test]
fn a_size_bound_answers_the_engine_s_number_and_its_null() {
    let fixture = Fixture::new("web-size-bound");
    let server = start(&fixture);

    let reply = request(
        server.address(),
        "GET /api/export/size-bound?profile=mp4&width=1920&height=1080&quality=quality&frames=30&frame_rate_numerator=30&frame_rate_denominator=1 HTTP/1.1\r\n\r\n",
        b"",
    );
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    let decoded: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    let expected = or_core::export_size_bound(
        or_core::ExportProfile::Mp4H264Aac,
        1920,
        1080,
        or_core::ExportQuality::Quality,
        30,
        30,
        1,
    );
    assert_eq!(
        decoded["bound"].as_u64(),
        expected,
        "the page reads the engine's own number, not a second table"
    );

    // A shape the arithmetic cannot bound answers null, which is a fact about the shape.
    let unbounded = request(
        server.address(),
        "GET /api/export/size-bound?profile=png&width=32&height=24&frames=0&frame_rate_numerator=30&frame_rate_denominator=1 HTTP/1.1\r\n\r\n",
        b"",
    );
    let decoded: serde_json::Value = serde_json::from_slice(&unbounded.body).unwrap();
    assert!(
        decoded["bound"].is_null(),
        "zero frames cannot be bounded, and saying 0 bytes would be worse than nothing"
    );

    // The ProRes profile answers a bound like every other spelling a caller can publish.
    let prores = request(
        server.address(),
        "GET /api/export/size-bound?profile=prores&width=32&height=24&frames=30&frame_rate_numerator=30&frame_rate_denominator=1 HTTP/1.1\r\n\r\n",
        b"",
    );
    assert_eq!(prores.status, 200);
    let decoded: serde_json::Value = serde_json::from_slice(&prores.body).unwrap();
    assert_eq!(
        decoded["bound"].as_u64(),
        or_core::export_size_bound(
            or_core::ExportProfile::ProresMovPcmS16le,
            32,
            24,
            or_core::ExportQuality::Quality,
            30,
            30,
            1,
        )
    );

    // A name nobody publishes is refused by name rather than answered with a default.
    let unknown = request(
        server.address(),
        "GET /api/export/size-bound?profile=av1&width=32&height=24&frames=30&frame_rate_numerator=30&frame_rate_denominator=1 HTTP/1.1\r\n\r\n",
        b"",
    );
    assert_eq!(unknown.status, 400);
    let decoded: serde_json::Value = serde_json::from_slice(&unknown.body).unwrap();
    assert_eq!(decoded["code"], "WEB_INVALID_PROFILE");
}

/// The catalogue is a fact about the build, so the page reads it from the host that was
/// built with it rather than from a copy compiled into the page.
#[test]
fn the_catalogue_answers_the_page_with_the_entries_the_window_reads() {
    let fixture = Fixture::new("web-assets");
    let server = start(&fixture);

    let reply = request(server.address(), "GET /api/assets HTTP/1.1\r\n\r\n", b"");
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    let decoded: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    let assets = decoded["assets"].as_array().unwrap();
    assert!(
        !assets.is_empty(),
        "the bundled catalogue is never empty in a build that ships it"
    );
    let expected = or_core::search_assets(&or_core::AssetSearch {
        query: None,
        kind: None,
        commercial_only: false,
    });
    assert_eq!(
        assets.len(),
        expected.len(),
        "the route answers every entry the engine's own search does"
    );
    let first = &assets[0];
    for key in [
        "id",
        "label",
        "kind",
        "summary",
        "tags",
        "licence",
        "needs_credit",
        "commercial_use",
        "attribution",
        "sha256",
        "bytes",
        "generated",
    ] {
        assert!(!first[key].is_null(), "an entry carries {key}");
    }

    // One kind, and one word, narrow it exactly as the engine's search does.
    let sounds = request(
        server.address(),
        "GET /api/assets?kind=sound_effect HTTP/1.1\r\n\r\n",
        b"",
    );
    let decoded: serde_json::Value = serde_json::from_slice(&sounds.body).unwrap();
    let only_sounds = decoded["assets"].as_array().unwrap();
    assert!(
        only_sounds
            .iter()
            .all(|asset| asset["kind"] == "sound_effect"),
        "a kind filter answers that kind and nothing else"
    );
    assert!(
        only_sounds.len() < assets.len(),
        "and it is a filter rather than a pass-through"
    );

    // A stale spelling filters NOTHING, which is the answer a saved query needs.
    let stale = request(
        server.address(),
        "GET /api/assets?kind=noise HTTP/1.1\r\n\r\n",
        b"",
    );
    let decoded: serde_json::Value = serde_json::from_slice(&stale.body).unwrap();
    assert_eq!(
        decoded["assets"].as_array().unwrap().len(),
        assets.len(),
        "an unknown kind shows the library rather than an empty one"
    );
}

/// The distance to a target reaches the relay, and the page is told the target it asked
/// about — with the engine's sentence rather than a second wording written here.
#[test]
fn a_loudness_read_reaches_the_relay_and_names_the_target_it_was_asked_about() {
    struct Measured(std::sync::Arc<std::sync::Mutex<Vec<or_core::LoudnessTarget>>>);
    impl PreviewFrameHandler for Measured {
        fn frame_png(&self, _request: FrameRequest) -> Result<Vec<u8>, FrameError> {
            Err(FrameError {
                code: "WEB_PREVIEW_NOT_READY".to_owned(),
                message: "this lane only measures".to_owned(),
            })
        }

        fn loudness_correction(
            &self,
            target: or_core::LoudnessTarget,
        ) -> Result<Option<or_web::LoudnessCorrectionSnapshot>, FrameError> {
            self.0.lock().unwrap().push(target);
            Ok(Some(or_web::LoudnessCorrectionSnapshot {
                target,
                measured_lufs: -18.0,
                distance_lu: -5.0,
                gain_millidecibels: -5000,
                clamped: false,
                limiter_engaged: false,
                actionable: true,
                summary: or_core::correction_summary(
                    or_core::correction_for(-18.0, target, 0, None).unwrap(),
                    target,
                ),
            }))
        }
    }

    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let fixture = Fixture::new("web-preview-loudness");
    let server = WebServer::start(
        fixture.host.shared_handle(),
        &WebServerConfig {
            host: "127.0.0.1".to_owned(),
            port: 0,
            bundle: None,
        },
        Some(std::sync::Arc::new(Measured(std::sync::Arc::clone(&asked)))),
    )
    .unwrap();

    let reply = request(
        server.address(),
        "GET /api/preview/loudness?target=streaming HTTP/1.1\r\n\r\n",
        b"",
    );
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    let decoded: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    let correction = &decoded["correction"];
    assert_eq!(correction["target"], "streaming");
    assert_eq!(correction["measured_lufs"], -18.0);
    assert_eq!(correction["gain_millidecibels"], -5000);
    assert_eq!(correction["actionable"], true);
    assert!(
        correction["summary"]
            .as_str()
            .unwrap()
            .contains("Streaming"),
        "the sentence is the engine's, and it names the target it was asked about: {}",
        correction["summary"]
    );
    assert_eq!(
        *asked.lock().unwrap(),
        vec![or_core::LoudnessTarget::Streaming],
        "the page's target is the one the relay was given"
    );

    // A page that names no target is told about the one the window offers first.
    let default = request(
        server.address(),
        "GET /api/preview/loudness HTTP/1.1\r\n\r\n",
        b"",
    );
    assert_eq!(default.status, 200);
    let decoded: serde_json::Value = serde_json::from_slice(&default.body).unwrap();
    assert_eq!(decoded["correction"]["target"], "broadcast");
}

/// Nothing measured is not a failure and not a zero: the answer says so, and a target
/// nobody publishes is refused by name rather than quietly treated as broadcast.
#[test]
fn an_unmeasured_mix_and_an_unknown_target_are_two_different_answers() {
    struct Silent;
    impl PreviewFrameHandler for Silent {
        fn frame_png(&self, _request: FrameRequest) -> Result<Vec<u8>, FrameError> {
            Err(FrameError {
                code: "WEB_PREVIEW_NOT_READY".to_owned(),
                message: "this lane measures nothing".to_owned(),
            })
        }

        /// A meter that has heard nothing yet — not a host without a meter. The two are
        /// different answers on purpose: one is `null`, the other is a named refusal.
        fn loudness_correction(
            &self,
            _target: or_core::LoudnessTarget,
        ) -> Result<Option<or_web::LoudnessCorrectionSnapshot>, FrameError> {
            Ok(None)
        }
    }

    let fixture = Fixture::new("web-preview-unmeasured");
    let server = WebServer::start(
        fixture.host.shared_handle(),
        &WebServerConfig {
            host: "127.0.0.1".to_owned(),
            port: 0,
            bundle: None,
        },
        Some(std::sync::Arc::new(Silent)),
    )
    .unwrap();

    let reply = request(
        server.address(),
        "GET /api/preview/loudness HTTP/1.1\r\n\r\n",
        b"",
    );
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    let decoded: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    assert!(
        decoded["correction"].is_null(),
        "a programme nobody has measured has no distance, so the answer is null rather than zero"
    );

    let refusal = request(
        server.address(),
        "GET /api/preview/loudness?target=podcast HTTP/1.1\r\n\r\n",
        b"",
    );
    assert_eq!(refusal.status, 400);
    let decoded: serde_json::Value = serde_json::from_slice(&refusal.body).unwrap();
    assert_eq!(decoded["code"], "WEB_INVALID_TARGET");

    let bare = Fixture::new("web-preview-no-meter");
    let bare_server = start(&bare);
    let absent = request(
        bare_server.address(),
        "GET /api/preview/loudness HTTP/1.1\r\n\r\n",
        b"",
    );
    assert_eq!(absent.status, 503);
}

/// Clearing the meters is runtime activity: it reaches the relay and answers the same body
/// the state route does, so a page needs one decoder for both.
#[test]
fn a_meter_reset_reaches_the_relay_and_answers_the_state_route_s_shape() {
    struct Metered(std::sync::Arc<std::sync::atomic::AtomicUsize>);
    impl PreviewFrameHandler for Metered {
        fn frame_png(&self, _request: FrameRequest) -> Result<Vec<u8>, FrameError> {
            Err(FrameError {
                code: "WEB_PREVIEW_NOT_READY".to_owned(),
                message: "this lane only resets the meters".to_owned(),
            })
        }

        fn reset_meters(&self) -> Result<PreviewStateSnapshot, FrameError> {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            // A silent, paused transport at the same playhead: what a reset leaves behind.
            Ok(snapshot_at(false, 0, 1))
        }
    }

    let resets = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let fixture = Fixture::new("web-preview-meters");
    let server = WebServer::start(
        fixture.host.shared_handle(),
        &WebServerConfig {
            host: "127.0.0.1".to_owned(),
            port: 0,
            bundle: None,
        },
        Some(std::sync::Arc::new(Metered(std::sync::Arc::clone(&resets)))),
    )
    .unwrap();

    let reply = post(server.address(), "/api/preview/meters", b"{}");
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    let decoded: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    assert_eq!(decoded["playing"], false);
    assert_eq!(decoded["position"]["numerator"], 0);
    assert_eq!(
        decoded["content_end"]["numerator"], 30,
        "a reset answers the state route's own shape, not a second one"
    );
    assert_eq!(
        resets.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "the page's reset must reach the runtime exactly once"
    );
}

/// A harness with no meters refuses by name rather than pretending the reset happened.
#[test]
fn a_meter_reset_without_meters_is_refused_by_name() {
    struct OnlyFrames;
    impl PreviewFrameHandler for OnlyFrames {
        fn frame_png(&self, _request: FrameRequest) -> Result<Vec<u8>, FrameError> {
            Err(FrameError {
                code: "WEB_PREVIEW_NOT_READY".to_owned(),
                message: "this lane only draws frames".to_owned(),
            })
        }
    }

    let fixture = Fixture::new("web-preview-no-meters");
    let server = WebServer::start(
        fixture.host.shared_handle(),
        &WebServerConfig {
            host: "127.0.0.1".to_owned(),
            port: 0,
            bundle: None,
        },
        Some(std::sync::Arc::new(OnlyFrames)),
    )
    .unwrap();
    let reply = post(server.address(), "/api/preview/meters", b"{}");
    assert_eq!(
        reply.status,
        409,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    let decoded: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    assert_eq!(
        decoded["code"], "WEB_METERS_UNSUPPORTED",
        "a runtime without meters refuses by name; it must not claim the reset happened"
    );

    let bare = Fixture::new("web-preview-absent");
    let bare_server = start(&bare);
    let absent = post(bare_server.address(), "/api/preview/meters", b"{}");
    assert_eq!(absent.status, 503);
    let absent: serde_json::Value = serde_json::from_slice(&absent.body).unwrap();
    assert_eq!(
        absent["code"], "WEB_PREVIEW_ABSENT",
        "no runtime at all is a different answer from a runtime without meters"
    );
}

/// Pressing play, seeking and stepping reach the relay, and the answer is the state the
/// action produced rather than the one the page asked for.
#[test]
fn a_transport_action_reaches_the_relay_and_answers_where_it_now_stands() {
    struct Driven(std::sync::Arc<std::sync::Mutex<Vec<TransportAction>>>);
    impl PreviewFrameHandler for Driven {
        fn frame_png(&self, _request: FrameRequest) -> Result<Vec<u8>, FrameError> {
            Err(FrameError {
                code: "WEB_PREVIEW_NOT_READY".to_owned(),
                message: "this lane only drives the transport".to_owned(),
            })
        }

        fn transport(&self, action: TransportAction) -> Result<PreviewStateSnapshot, FrameError> {
            self.0.lock().unwrap().push(action);
            // The runtime's own answer, which the page did not choose: a seek to 7/2 is
            // reported as 5/1, exactly as a rendered frame would snap it.
            Ok(snapshot_at(matches!(action, TransportAction::Play), 5, 1))
        }
    }

    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let fixture = Fixture::new("web-preview-transport");
    let server = WebServer::start(
        fixture.host.shared_handle(),
        &WebServerConfig {
            host: "127.0.0.1".to_owned(),
            port: 0,
            bundle: None,
        },
        Some(std::sync::Arc::new(Driven(std::sync::Arc::clone(&seen)))),
    )
    .unwrap();

    let play = post(
        server.address(),
        "/api/preview/transport",
        br#"{"action":"play"}"#,
    );
    assert_eq!(play.status, 200, "{}", String::from_utf8_lossy(&play.body));
    let decoded: serde_json::Value = serde_json::from_slice(&play.body).unwrap();
    assert_eq!(decoded["playing"], true);
    assert_eq!(decoded["position"]["numerator"], 5);
    assert_eq!(decoded["position"]["denominator"], 1);
    assert_eq!(decoded["content_end"]["numerator"], 30);
    assert_eq!(
        decoded["frame_rate"]["denominator"], 25,
        "the transport's answer is the state route's own shape"
    );

    let seek = post(
        server.address(),
        "/api/preview/transport",
        br#"{"action":"seek","position":{"numerator":7,"denominator":2}}"#,
    );
    assert_eq!(seek.status, 200, "{}", String::from_utf8_lossy(&seek.body));

    let step = post(
        server.address(),
        "/api/preview/transport",
        br#"{"action":"step","forward":true}"#,
    );
    assert_eq!(step.status, 200, "{}", String::from_utf8_lossy(&step.body));

    assert_eq!(
        *seen.lock().unwrap(),
        vec![
            TransportAction::Play,
            TransportAction::Seek {
                numerator: 7,
                denominator: 2
            },
            TransportAction::Step { forward: true },
        ]
    );
}

/// A request the page could not have meant is refused by name, and a refusing host keeps
/// its own code.
#[test]
fn a_transport_request_that_names_nothing_is_refused_by_name() {
    struct Refusing;
    impl PreviewFrameHandler for Refusing {
        fn frame_png(&self, _request: FrameRequest) -> Result<Vec<u8>, FrameError> {
            Err(FrameError {
                code: "WEB_PREVIEW_NOT_READY".to_owned(),
                message: "unused".to_owned(),
            })
        }

        fn transport(&self, action: TransportAction) -> Result<PreviewStateSnapshot, FrameError> {
            match action {
                TransportAction::SetSpeed { speed } if speed > 2.0 => Err(FrameError {
                    code: "INVALID_PREVIEW_SPEED".to_owned(),
                    message: "preview speed must be 0.25, 0.5, 0.75, 1, 1.5 or 2".to_owned(),
                }),
                _ => Ok(snapshot_at(false, 0, 1)),
            }
        }
    }

    let fixture = Fixture::new("web-preview-transport-refused");
    let server = WebServer::start(
        fixture.host.shared_handle(),
        &WebServerConfig {
            host: "127.0.0.1".to_owned(),
            port: 0,
            bundle: None,
        },
        Some(std::sync::Arc::new(Refusing)),
    )
    .unwrap();

    let verb = post(
        server.address(),
        "/api/preview/transport",
        br#"{"action":"rewind"}"#,
    );
    assert_eq!(verb.status, 400);
    let decoded: serde_json::Value = serde_json::from_slice(&verb.body).unwrap();
    assert_eq!(decoded["code"], "WEB_INVALID_TRANSPORT");

    let seek = post(
        server.address(),
        "/api/preview/transport",
        br#"{"action":"seek"}"#,
    );
    assert_eq!(seek.status, 400);
    let decoded: serde_json::Value = serde_json::from_slice(&seek.body).unwrap();
    assert_eq!(decoded["code"], "WEB_INVALID_TIME");

    let speed = post(
        server.address(),
        "/api/preview/transport",
        br#"{"action":"speed"}"#,
    );
    assert_eq!(speed.status, 400);
    let decoded: serde_json::Value = serde_json::from_slice(&speed.body).unwrap();
    assert_eq!(decoded["code"], "WEB_INVALID_SPEED");

    let refused = post(
        server.address(),
        "/api/preview/transport",
        br#"{"action":"speed","speed":3.0}"#,
    );
    assert_eq!(
        refused.status, 409,
        "a host that says no keeps its own code and status"
    );
    let decoded: serde_json::Value = serde_json::from_slice(&refused.body).unwrap();
    assert_eq!(decoded["code"], "INVALID_PREVIEW_SPEED");
}

/// The transport's numbers, in the shape the page decodes.
///
/// Two lanes, because the page has two states to tell apart: a host with no preview
/// runtime at all, and one whose runtime has published nothing yet. A browser that
/// showed a playhead at zero for either would be inventing a position.
#[test]
fn the_preview_state_route_names_why_it_has_nothing_to_describe() {
    let fixture = Fixture::new("web-no-preview-state");
    let server = start(&fixture);
    let reply = request(
        server.address(),
        "GET /api/preview/state HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(reply.status, 503);
    let decoded: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    assert_eq!(decoded["code"], "WEB_PREVIEW_ABSENT");
}

#[test]
fn the_preview_state_route_answers_the_shape_the_page_reads() {
    struct Fixed;
    impl PreviewFrameHandler for Fixed {
        fn frame_png(&self, _request: FrameRequest) -> Result<Vec<u8>, FrameError> {
            Err(FrameError {
                code: "WEB_PREVIEW_NOT_READY".to_owned(),
                message: "this lane only answers state".to_owned(),
            })
        }

        fn state(&self) -> Option<PreviewStateSnapshot> {
            Some(PreviewStateSnapshot {
                position_numerator: 3,
                position_denominator: 2,
                playing: true,
                width: 640,
                height: 360,
                generation: 7,
                frame_sequence: 42,
                carries_sound: true,
                content_end_numerator: Some(30),
                content_end_denominator: Some(1),
                frame_rate_numerator: Some(25),
                frame_rate_denominator: Some(25),
            })
        }
    }

    let fixture = Fixture::new("web-preview-state");
    let server = WebServer::start(
        fixture.host.shared_handle(),
        &WebServerConfig {
            host: "127.0.0.1".to_owned(),
            port: 0,
            bundle: None,
        },
        Some(std::sync::Arc::new(Fixed)),
    )
    .unwrap();

    let reply = request(
        server.address(),
        "GET /api/preview/state HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    let decoded: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    // The fixture the Dart lane decodes is this body; the keys below are what it reads.
    let fixture_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../apps/or_app/test/fixtures/preview-state.json"
    );
    let expected: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(fixture_path).unwrap()).unwrap();
    assert_eq!(
        decoded, expected,
        "the page's fixture and the route disagree"
    );

    let tick = request(
        server.address(),
        "POST /api/preview/tick HTTP/1.1\r\nHost: x\r\nContent-Length: 0\r\n\r\n",
        b"",
    );
    assert_eq!(tick.status, 200, "{}", String::from_utf8_lossy(&tick.body));
    let ticked: serde_json::Value = serde_json::from_slice(&tick.body).unwrap();
    assert_eq!(ticked, expected, "tick answers the same state shape");
}

/// A frame the runtime draws, in the shape the page's own bytes decoder expects.
///
/// The page cannot read the window's texture, so a still is the only picture a browser
/// gets: the route's content type and body are what
/// `apps/or_app/test/remote_preview_frame_test.dart` holds against
/// `apps/or_app/test/fixtures/preview-frame.png`.
#[test]
fn a_frame_request_answers_png_bytes() {
    struct Painter;
    impl PreviewFrameHandler for Painter {
        fn frame_png(&self, request: FrameRequest) -> Result<Vec<u8>, FrameError> {
            assert_eq!(request.numerator, 3);
            assert_eq!(request.denominator, 2);
            assert_eq!(request.max_width, 1280);
            let fixture_path = concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../apps/or_app/test/fixtures/preview-frame.png"
            );
            Ok(std::fs::read(fixture_path).unwrap())
        }
    }

    let fixture = Fixture::new("web-frame-bytes");
    let server = WebServer::start(
        fixture.host.shared_handle(),
        &WebServerConfig {
            host: "127.0.0.1".to_owned(),
            port: 0,
            bundle: None,
        },
        Some(std::sync::Arc::new(Painter)),
    )
    .unwrap();

    let reply = request(
        server.address(),
        "GET /api/preview/frame?numerator=3&denominator=2 HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(reply.status, 200);
    assert!(
        reply
            .headers
            .iter()
            .any(|(name, value)| name.eq_ignore_ascii_case("content-type")
                && value.starts_with("image/png")),
        "{:?}",
        reply.headers
    );
    assert_eq!(
        reply.body,
        std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../apps/or_app/test/fixtures/preview-frame.png"
        ))
        .unwrap(),
        "the route forwards the encoder's bytes, not a re-encoding"
    );
}

#[test]
fn a_frame_preset_reaches_the_relay_and_reports_its_metadata() {
    struct Framed(std::sync::Arc<std::sync::Mutex<Vec<FrameRequest>>>);
    impl PreviewFrameHandler for Framed {
        fn frame_png(&self, _request: FrameRequest) -> Result<Vec<u8>, FrameError> {
            unreachable!("the frame reply is overridden")
        }

        fn frame(&self, request: FrameRequest) -> Result<FrameReply, FrameError> {
            self.0.lock().unwrap().push(request);
            Ok(FrameReply {
                bytes: vec![1, 2, 3],
                content_type: "image/jpeg",
                width: 1280,
                height: 720,
                frame_sequence: 42,
                cached: false,
            })
        }
    }

    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let fixture = Fixture::new("web-frame-preset");
    let server = WebServer::start(
        fixture.host.shared_handle(),
        &WebServerConfig {
            host: "127.0.0.1".to_owned(),
            port: 0,
            bundle: None,
        },
        Some(std::sync::Arc::new(Framed(std::sync::Arc::clone(&seen)))),
    )
    .unwrap();

    let reply = request(
        server.address(),
        "GET /api/preview/frame?numerator=3&denominator=2&preset=720p HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("Content-Type"), Some("image/jpeg"));
    assert_eq!(reply.header("X-OR-Preview-Preset"), Some("720p"));
    assert_eq!(reply.header("X-OR-Preview-Width"), Some("1280"));
    assert_eq!(reply.header("X-OR-Preview-Height"), Some("720"));
    assert_eq!(reply.header("X-OR-Preview-Sequence"), Some("42"));
    assert_eq!(reply.header("X-OR-Preview-Max-Fps"), Some("24"));
    assert_eq!(reply.body, vec![1, 2, 3]);
    let seen_request = seen.lock().unwrap()[0];
    assert_eq!(seen_request.preset, Some(PreviewPreset::P720));
    assert_eq!(seen_request.numerator, 3);
    assert_eq!(seen_request.denominator, 2);

    let refused = request(
        server.address(),
        "GET /api/preview/frame?numerator=3&denominator=2&preset=4k HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(refused.status, 400);
    let decoded: serde_json::Value = serde_json::from_slice(&refused.body).unwrap();
    assert_eq!(decoded["code"], "WEB_INVALID_PRESET");
}

#[test]
fn a_combined_tick_frame_request_returns_state_headers_and_the_picture() {
    struct Combined;
    impl PreviewFrameHandler for Combined {
        fn frame_png(&self, _request: FrameRequest) -> Result<Vec<u8>, FrameError> {
            unreachable!("the combined reply is overridden")
        }

        fn tick_frame(
            &self,
            preset: Option<PreviewPreset>,
            max_width: u32,
        ) -> Result<TickFrameReply, FrameError> {
            assert_eq!(preset, Some(PreviewPreset::P144));
            assert_eq!(max_width, 3840);
            Ok(TickFrameReply {
                state: PreviewStateSnapshot {
                    position_numerator: 3,
                    position_denominator: 2,
                    playing: true,
                    width: 1920,
                    height: 1080,
                    generation: 7,
                    frame_sequence: 42,
                    carries_sound: true,
                    content_end_numerator: Some(30),
                    content_end_denominator: Some(1),
                    frame_rate_numerator: Some(25),
                    frame_rate_denominator: Some(25),
                },
                frame: FrameReply {
                    bytes: vec![1, 2, 3],
                    content_type: "image/jpeg",
                    width: 256,
                    height: 144,
                    frame_sequence: 42,
                    cached: false,
                },
            })
        }
    }

    let fixture = Fixture::new("web-tick-frame");
    let server = WebServer::start(
        fixture.host.shared_handle(),
        &WebServerConfig {
            host: "127.0.0.1".to_owned(),
            port: 0,
            bundle: None,
        },
        Some(std::sync::Arc::new(Combined)),
    )
    .unwrap();

    let reply = post(
        server.address(),
        "/api/preview/tick-frame?preset=144p",
        b"{}",
    );
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("Content-Type"), Some("image/jpeg"));
    assert_eq!(reply.header("X-OR-Preview-Preset"), Some("144p"));
    assert_eq!(reply.header("X-OR-Preview-Width"), Some("256"));
    assert_eq!(reply.header("X-OR-Preview-Height"), Some("144"));
    assert_eq!(reply.header("X-OR-Preview-Sequence"), Some("42"));
    assert_eq!(reply.header("X-OR-Preview-State-Playing"), Some("1"));
    assert_eq!(reply.header("X-OR-Preview-Position-Numerator"), Some("3"));
    assert_eq!(reply.header("X-OR-Preview-Position-Denominator"), Some("2"));
    assert_eq!(reply.header("X-OR-Preview-Generation"), Some("7"));
    assert_eq!(reply.header("X-OR-Preview-Carries-Sound"), Some("1"));
    assert_eq!(
        reply.header("X-OR-Preview-Content-End-Numerator"),
        Some("30")
    );
    assert_eq!(
        reply.header("X-OR-Preview-Frame-Rate-Numerator"),
        Some("25")
    );
    assert_eq!(reply.body, vec![1, 2, 3]);

    let refused = post(server.address(), "/api/preview/tick-frame?preset=4k", b"{}");
    assert_eq!(refused.status, 400);
    let decoded: serde_json::Value = serde_json::from_slice(&refused.body).unwrap();
    assert_eq!(decoded["code"], "WEB_INVALID_PRESET");
}

#[test]
fn a_seek_frame_request_seeks_and_answers_the_picture_in_one_round_trip() {
    struct Seeker(std::sync::Arc<std::sync::Mutex<Vec<TransportAction>>>);
    impl PreviewFrameHandler for Seeker {
        fn frame_png(&self, _request: FrameRequest) -> Result<Vec<u8>, FrameError> {
            unreachable!("the shared frame reply is overridden")
        }

        fn frame(&self, _request: FrameRequest) -> Result<FrameReply, FrameError> {
            unreachable!("the shared frame reply is overridden")
        }

        fn frame_shared(
            &self,
            request: FrameRequest,
        ) -> Result<or_web::SharedFrameReply, FrameError> {
            assert_eq!(request.numerator, 3);
            assert_eq!(request.denominator, 2);
            assert_eq!(request.preset, Some(PreviewPreset::P360));
            Ok(or_web::SharedFrameReply {
                bytes: Arc::new(vec![9, 8, 7]),
                content_type: "image/jpeg",
                width: 640,
                height: 360,
                frame_sequence: 19,
                cached: true,
            })
        }

        fn state(&self) -> Option<PreviewStateSnapshot> {
            Some(PreviewStateSnapshot {
                position_numerator: 3,
                position_denominator: 2,
                playing: false,
                width: 1920,
                height: 1080,
                generation: 4,
                frame_sequence: 19,
                carries_sound: false,
                content_end_numerator: None,
                content_end_denominator: None,
                frame_rate_numerator: None,
                frame_rate_denominator: None,
            })
        }

        fn transport(&self, action: TransportAction) -> Result<PreviewStateSnapshot, FrameError> {
            self.0.lock().unwrap().push(action);
            Ok(self.state().unwrap())
        }
    }

    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let fixture = Fixture::new("web-seek-frame");
    let server = WebServer::start(
        fixture.host.shared_handle(),
        &WebServerConfig {
            host: "127.0.0.1".to_owned(),
            port: 0,
            bundle: None,
        },
        Some(Arc::new(Seeker(Arc::clone(&seen)))),
    )
    .unwrap();
    let reply = post(
        server.address(),
        "/api/preview/seek-frame?preset=360p",
        br#"{"position":{"numerator":3,"denominator":2}}"#,
    );
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    assert_eq!(reply.header("Content-Type"), Some("image/jpeg"));
    assert_eq!(reply.header("X-OR-Preview-Preset"), Some("360p"));
    assert_eq!(reply.header("X-OR-Preview-Width"), Some("640"));
    assert_eq!(reply.header("X-OR-Preview-Height"), Some("360"));
    assert_eq!(reply.header("X-OR-Preview-Position-Numerator"), Some("3"));
    assert_eq!(reply.header("X-OR-Preview-Position-Denominator"), Some("2"));
    assert_eq!(reply.header("X-OR-Preview-Cached"), Some("1"));
    assert!(reply.header("X-OR-Server-Ms").is_some());
    assert_eq!(reply.body, vec![9, 8, 7]);
    assert_eq!(
        *seen.lock().unwrap(),
        vec![TransportAction::Seek {
            numerator: 3,
            denominator: 2
        }]
    );
}

#[test]
fn a_project_snapshot_returns_tracks_clips_markers_and_media_in_one_compressed_reply() {
    let fixture = Fixture::new("web-snapshot");
    let media_path = fixture.scratch.join("clip.bin");
    std::fs::write(&media_path, b"x").unwrap();
    fixture.add_media(&media_path, 0);
    let server = start(&fixture);
    let reply = post(
        server.address(),
        "/api/project/snapshot",
        br#"{"media_limit":10,"clip_limit":10,"marker_limit":10}"#,
    );
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    let decoded: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    assert!(decoded.get("timeline_tracks").is_some());
    assert!(
        decoded
            .pointer("/timeline_tracks/timeline_tracks_v2")
            .is_some()
    );
    assert!(decoded.get("clips").is_some());
    assert!(decoded.get("timeline_markers").is_some());
    assert!(decoded.pointer("/media_page/media_page/items").is_some());
    assert!(decoded.get("media_items").is_some());
    assert!(reply.header("X-OR-Server-Ms").is_some());
}

#[test]
fn preview_audio_negotiates_opus_and_falls_back_to_wav() {
    struct Audio(Arc<std::sync::atomic::AtomicUsize>);
    impl PreviewFrameHandler for Audio {
        fn frame_png(&self, _request: FrameRequest) -> Result<Vec<u8>, FrameError> {
            unreachable!()
        }

        fn audio_wav(&self, _sn: i64, _sd: i64, _dn: i64, _dd: i64) -> Result<Vec<u8>, FrameError> {
            Ok(b"RIFFwav".to_vec())
        }

        fn audio_opus(
            &self,
            _sn: i64,
            _sd: i64,
            _dn: i64,
            _dd: i64,
        ) -> Result<Vec<u8>, FrameError> {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(vec![0x1A, 0x45, 0xDF, 0xA3, 1, 2, 3, 4])
        }
    }
    let fixture = Fixture::new("web-audio-opus");
    let encode_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let server = WebServer::start(
        fixture.host.shared_handle(),
        &WebServerConfig {
            host: "127.0.0.1".to_owned(),
            port: 0,
            bundle: None,
        },
        Some(Arc::new(Audio(Arc::clone(&encode_calls)))),
    )
    .unwrap();
    let query = "/api/preview/audio?start_numerator=0&start_denominator=1&duration_numerator=1&duration_denominator=1";
    let webm = request(
        server.address(),
        &format!("GET {query}&format=opus HTTP/1.1\r\nHost: x\r\n\r\n"),
        b"",
    );
    assert_eq!(webm.status, 200);
    assert_eq!(webm.header("Content-Type"), Some("audio/webm"));
    assert_eq!(webm.header("X-OR-Audio-Format"), Some("opus"));
    assert!(webm.header("Content-Length").is_some());
    assert_eq!(webm.body, vec![0x1A, 0x45, 0xDF, 0xA3, 1, 2, 3, 4]);
    let ranged = request(
        server.address(),
        &format!("GET {query}&format=opus HTTP/1.1\r\nHost: x\r\nRange: bytes=0-3\r\n\r\n"),
        b"",
    );
    assert_eq!(ranged.status, 206);
    assert_eq!(ranged.body, vec![0x1A, 0x45, 0xDF, 0xA3]);
    let ranged2 = request(
        server.address(),
        &format!("GET {query}&format=opus HTTP/1.1\r\nHost: x\r\nRange: bytes=2-5\r\n\r\n"),
        b"",
    );
    assert_eq!(ranged2.status, 206);
    assert_eq!(ranged2.body, vec![0xDF, 0xA3, 1, 2]);
    let ranged3 = request(
        server.address(),
        &format!("GET {query}&format=opus HTTP/1.1\r\nHost: x\r\nRange: bytes=4-7\r\n\r\n"),
        b"",
    );
    assert_eq!(ranged3.status, 206);
    assert_eq!(
        ranged3.header("Content-Range"),
        Some("bytes 4-7/8"),
        "a split range must report the full representation length"
    );
    let mut joined = ranged.body.clone();
    joined.extend_from_slice(&ranged3.body);
    assert_eq!(
        joined,
        vec![0x1A, 0x45, 0xDF, 0xA3, 1, 2, 3, 4],
        "concatenating 206 pieces must equal the 200 body byte for byte"
    );
    let wav = request(
        server.address(),
        &format!("GET {query} HTTP/1.1\r\nHost: x\r\n\r\n"),
        b"",
    );
    assert_eq!(wav.status, 200);
    assert_eq!(wav.header("Content-Type"), Some("audio/wav"));
    assert_eq!(wav.body, b"RIFFwav");
    assert_eq!(
        encode_calls.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "the same Opus window is encoded once across full and Range requests"
    );
}

#[test]
fn preview_audio_quality_tiers_have_separate_cache_keys_and_headers() {
    struct TieredAudio {
        calls: Arc<std::sync::Mutex<Vec<(String, u32, u16, u32)>>>,
    }
    impl PreviewFrameHandler for TieredAudio {
        fn frame_png(&self, _request: FrameRequest) -> Result<Vec<u8>, FrameError> {
            unreachable!()
        }

        fn audio_wav(&self, _sn: i64, _sd: i64, _dn: i64, _dd: i64) -> Result<Vec<u8>, FrameError> {
            Ok(b"RIFFwav".to_vec())
        }

        fn audio_opus(
            &self,
            _sn: i64,
            _sd: i64,
            _dn: i64,
            _dd: i64,
        ) -> Result<Vec<u8>, FrameError> {
            unreachable!("tiered handler is called with the full encoding")
        }

        fn audio_opus_with_encoding(
            &self,
            _sn: i64,
            _sd: i64,
            _dn: i64,
            _dd: i64,
            encoding: or_web::PreviewAudioEncoding,
        ) -> Result<Vec<u8>, FrameError> {
            self.calls.lock().unwrap().push((
                encoding.quality.as_str().to_owned(),
                encoding.bitrate_kbps,
                encoding.channels,
                encoding.sample_rate,
            ));
            Ok(vec![
                0x1A,
                0x45,
                0xDF,
                0xA3,
                encoding.bitrate_kbps as u8,
                encoding.channels as u8,
            ])
        }
    }
    let fixture = Fixture::new("web-audio-quality");
    let calls = Arc::new(std::sync::Mutex::new(Vec::new()));
    let server = WebServer::start(
        fixture.host.shared_handle(),
        &WebServerConfig {
            host: "127.0.0.1".to_owned(),
            port: 0,
            bundle: None,
        },
        Some(Arc::new(TieredAudio {
            calls: Arc::clone(&calls),
        })),
    )
    .unwrap();
    let base = "/api/preview/audio?start_numerator=0&start_denominator=1&duration_numerator=6&duration_denominator=1&format=opus";
    let low = request(
        server.address(),
        &format!("GET {base}&audio_quality=low HTTP/1.1\r\nHost: x\r\n\r\n"),
        b"",
    );
    assert_eq!(low.status, 200);
    assert_eq!(low.header("X-OR-Audio-Quality"), Some("low"));
    assert_eq!(low.header("X-OR-Audio-Bitrate"), Some("24"));
    assert_eq!(low.header("X-OR-Audio-Channels"), Some("1"));
    assert_eq!(low.header("X-OR-Audio-Sample-Rate"), Some("48000"));
    assert_eq!(low.body[4], 24);

    let saver = request(
        server.address(),
        &format!("GET {base}&audio_quality=saver HTTP/1.1\r\nHost: x\r\n\r\n"),
        b"",
    );
    assert_eq!(saver.status, 200);
    assert_eq!(saver.header("X-OR-Audio-Quality"), Some("saver"));
    assert_eq!(saver.body[4], 48);
    assert_ne!(low.body, saver.body, "tiers must not share cached bytes");

    let standard = request(
        server.address(),
        &format!("GET {base}&audio_quality=standard HTTP/1.1\r\nHost: x\r\n\r\n"),
        b"",
    );
    assert_eq!(standard.status, 200);
    assert_eq!(standard.body[4], 112);

    // Explicit parameters resolve to the same encoding and hit the same cache row.
    let explicit = request(
        server.address(),
        &format!("GET {base}&bitrate=48&channels=2&sample_rate=48000 HTTP/1.1\r\nHost: x\r\n\r\n"),
        b"",
    );
    assert_eq!(explicit.status, 200);
    assert_eq!(explicit.body, saver.body);
    assert_eq!(
        calls.lock().unwrap().len(),
        3,
        "low, saver and standard encode once each; explicit saver params reuse saver"
    );
    assert_eq!(calls.lock().unwrap()[0].0, "low");
    assert_eq!(calls.lock().unwrap()[1].0, "saver");
    assert_eq!(calls.lock().unwrap()[2].0, "standard");

    let duration2 = request(
        server.address(),
        "GET /api/preview/audio?start_numerator=0&start_denominator=1&duration_numerator=2&duration_denominator=1&format=opus&audio_quality=low HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(duration2.status, 200);
    assert_eq!(
        calls.lock().unwrap().len(),
        4,
        "a different duration must not reuse the six-second cache row"
    );

    let invalid = request(
        server.address(),
        &format!("GET {base}&audio_quality=tiny HTTP/1.1\r\nHost: x\r\n\r\n"),
        b"",
    );
    assert_eq!(invalid.status, 400);
    assert!(
        String::from_utf8_lossy(&invalid.body).contains("WEB_INVALID_AUDIO_QUALITY"),
        "{}",
        String::from_utf8_lossy(&invalid.body)
    );

    // Range pieces still join byte-identical per tier.
    let low_full = request(
        server.address(),
        &format!("GET {base}&audio_quality=low HTTP/1.1\r\nHost: x\r\n\r\n"),
        b"",
    );
    let first = request(
        server.address(),
        &format!("GET {base}&audio_quality=low HTTP/1.1\r\nHost: x\r\nRange: bytes=0-2\r\n\r\n"),
        b"",
    );
    let second = request(
        server.address(),
        &format!("GET {base}&audio_quality=low HTTP/1.1\r\nHost: x\r\nRange: bytes=3-5\r\n\r\n"),
        b"",
    );
    assert_eq!(first.status, 206);
    assert_eq!(second.status, 206);
    let mut joined = first.body;
    joined.extend_from_slice(&second.body);
    assert_eq!(joined, low_full.body);
}

#[test]
fn a_frame_request_needs_a_time() {
    let fixture = Fixture::new("web-bad-time");
    let server = start(&fixture);
    let reply = request(
        server.address(),
        "GET /api/preview/frame HTTP/1.1\r\n\r\n",
        b"",
    );
    assert_eq!(reply.status, 400);
}

#[test]
fn the_media_page_lists_the_library() {
    let fixture = Fixture::new("web-media-page");
    let media_path = fixture.scratch.join("clip.bin");
    std::fs::write(&media_path, b"x").unwrap();
    fixture.add_media(&media_path, 0);
    let server = start(&fixture);

    let reply = request(
        server.address(),
        "GET /api/media?offset=0&limit=10 HTTP/1.1\r\n\r\n",
        b"",
    );
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    // The page's rows carry `source_available` beside the core media item (the
    // host's own check, the same flag the window's rows get from the bridge),
    // so the strict `MediaItem` decode is done on the row minus that answer.
    let decoded: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    let page = decoded.get("media_page").expect("a media page answer");
    let items = page["items"].as_array().expect("media rows");
    assert_eq!(items.len(), 1);
    assert_eq!(page["total_count"], 1);
    assert_eq!(items[0]["source_available"], true);
    let mut row = items[0].clone();
    row.as_object_mut().unwrap().remove("source_available");
    let item: or_core::MediaItem = serde_json::from_value(row).expect("the row is a media item");
    assert_eq!(item.id().to_string(), items[0]["id"].as_str().unwrap());
}

#[test]
fn a_media_row_whose_file_is_gone_says_so_on_the_page_answer() {
    let fixture = Fixture::new("web-media-missing");
    let media_path = fixture.scratch.join("gone.wav");
    std::fs::write(&media_path, b"x").unwrap();
    fixture.add_media(&media_path, 0);
    std::fs::remove_file(&media_path).unwrap();
    let server = start(&fixture);
    let (project_id, instance_id) = fixture.ids();

    let reply = post(
        server.address(),
        "/api/query",
        format!(
            r#"{{"kind":"query","request":{{"query_id":"media.list","schema_version":1,"project_id":"{project_id}","project_instance_id":"{instance_id}","arguments":{{"offset":0,"limit":10}}}}}}"#
        )
        .as_bytes(),
    );
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    let decoded: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    let row = &decoded["result"]["media_page"]["items"][0];
    assert_eq!(row["source_available"], false, "{decoded}");

    let snapshot = post(
        server.address(),
        "/api/project/snapshot",
        format!(
            r#"{{"project_id":"{project_id}","project_instance_id":"{instance_id}","media_offset":0,"media_limit":10,"clip_limit":10,"marker_limit":10}}"#
        )
        .as_bytes(),
    );
    assert_eq!(snapshot.status, 200);
    let decoded: serde_json::Value = serde_json::from_slice(&snapshot.body).unwrap();
    assert_eq!(decoded["media_items"][0]["source_available"], false);
    assert_eq!(
        decoded["media_page"]["media_page"]["items"][0]["source_available"],
        false
    );
}

#[test]
fn the_shared_handle_survives_the_owner_handle() {
    let fixture = Fixture::new("web-arc");
    let shared = fixture.host.shared_handle();
    let clone: Arc<_> = Arc::new(shared);
    drop(fixture.host);
    // The owner went away; a handle that outlived it still answers.
    assert!(clone.describe().is_ok());
}

/// A staged browser build is the page, and its files keep their own types.
///
/// This is the seam the remote surface exists for: the server serves the editor the
/// desktop window runs, not a second page. The test stages a build the way
/// `scripts/stage_web_bundle.sh` does and reads it back over the socket.
#[test]
fn a_staged_build_is_served_with_its_own_types() {
    let fixture = Fixture::new("web-staged-build");
    let bundle = fixture.scratch.join("web");
    std::fs::create_dir_all(bundle.join("canvaskit")).unwrap();
    std::fs::write(
        bundle.join("index.html"),
        "<!doctype html><title>OR</title><script src=\"flutter_bootstrap.js\"></script><link rel=\"manifest\" href=\"manifest.json\">",
    )
    .unwrap();
    std::fs::write(bundle.join("main.dart.js"), "console.log('or');").unwrap();
    std::fs::write(bundle.join("canvaskit/canvaskit.wasm"), b"\0asm").unwrap();
    let server = WebServer::start(
        fixture.host.shared_handle(),
        &WebServerConfig {
            host: "127.0.0.1".to_owned(),
            port: 0,
            bundle: Some(bundle),
        },
        None,
    )
    .unwrap();
    let address = server.address();

    let page = request(address, "GET / HTTP/1.1\r\nHost: x\r\n\r\n", b"");
    assert_eq!(page.status, 200);
    assert_eq!(
        page.header("Content-Type"),
        Some("text/html; charset=utf-8")
    );
    // The staged Flutter web build is the page: the same widget tree the desktop
    // window runs, compiled for the browser.
    let page_body = String::from_utf8_lossy(&page.body);
    assert!(page_body.contains("flutter_bootstrap.js"), "{page_body}");
    assert!(page_body.contains("manifest.json"), "{page_body}");
    assert!(!page_body.contains("/app.js"), "{page_body}");

    let script = request(
        address,
        "GET /main.dart.js HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(script.status, 200);
    assert_eq!(
        script.header("Content-Type"),
        Some("text/javascript; charset=utf-8")
    );
    assert_eq!(
        script.header("Cache-Control"),
        Some("no-cache, must-revalidate")
    );

    let wasm = request(
        address,
        "GET /canvaskit/canvaskit.wasm HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(wasm.status, 200);
    assert_eq!(wasm.header("Content-Type"), Some("application/wasm"));
    assert_eq!(wasm.body, b"\0asm");
}

/// A request that climbs out of the build is refused, not normalised.
///
/// Answering `../Cargo.toml` with the nearest file it can find would turn the
/// surface into a reader of the host's disk.
#[test]
fn a_path_that_leaves_the_bundle_is_not_a_file() {
    let fixture = Fixture::new("web-staged-traversal");
    let bundle = fixture.scratch.join("web");
    std::fs::create_dir_all(&bundle).unwrap();
    std::fs::write(bundle.join("index.html"), "<!doctype html>").unwrap();
    // A canary beside the build, so a normalising resolver would return it.
    std::fs::write(fixture.scratch.join("secret.txt"), "not for the page").unwrap();
    let server = WebServer::start(
        fixture.host.shared_handle(),
        &WebServerConfig {
            host: "127.0.0.1".to_owned(),
            port: 0,
            bundle: Some(bundle),
        },
        None,
    )
    .unwrap();
    let address = server.address();

    for path in [
        "/../secret.txt",
        "/%2e%2e/secret.txt",
        "/a/../../secret.txt",
    ] {
        let reply = request(
            address,
            &format!("GET {path} HTTP/1.1\r\nHost: x\r\n\r\n"),
            b"",
        );
        assert_eq!(reply.status, 404, "{path} was answered");
        assert!(
            !String::from_utf8_lossy(&reply.body).contains("not for the page"),
            "{path} escaped the build"
        );
    }
}

/// Without a staged Flutter web build there is no second editor drawn to fake one.
///
/// The API still answers; the page itself is the one packaged build and a missing
/// bundle is a 404 rather than a handwritten HTML imitation.
#[test]
fn an_install_without_a_build_has_no_second_editor_page() {
    let fixture = Fixture::new("web-no-build");
    let server = start(&fixture);
    let page = request(server.address(), "GET / HTTP/1.1\r\nHost: x\r\n\r\n", b"");
    assert_eq!(page.status, 404);
    let health = request(
        server.address(),
        "GET /api/health HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(health.status, 200);
}

/// The download route answers only a destination this surface started an export for.
///
/// The surface has no authentication by design (it is a VPN-local port), so the
/// destination list is the whole guard: a page can read back the file it asked the
/// host to write and nothing else. This lane names a real file on the host and is
/// refused for not being one of those.
#[test]
fn the_download_route_serves_only_an_export_it_started() {
    let fixture = Fixture::new("web-export-download-guard");
    // A file beside the project that is not an export-shaped deliverable.
    let private = fixture.scratch.join("private-notes.txt");
    std::fs::write(&private, b"not really a video").unwrap();
    let server = WebServer::start(
        fixture.host.shared_handle(),
        &WebServerConfig {
            host: "127.0.0.1".to_owned(),
            port: 0,
            bundle: None,
        },
        None,
    )
    .unwrap();
    let address = server.address();
    let path = private.to_string_lossy().replace(' ', "%20");
    let reply = request(
        address,
        &format!("GET /api/export/download?path={path} HTTP/1.1\r\nHost: x\r\n\r\n"),
        b"",
    );
    assert_eq!(reply.status, 403);
    assert_eq!(
        reply.header("Content-Type"),
        Some("application/json; charset=utf-8")
    );
    let body = String::from_utf8_lossy(&reply.body);
    assert!(
        body.contains("WEB_EXPORT_NOT_STARTED"),
        "the refusal must name itself: {body}"
    );
    // The body is a refusal, not the file.
    assert!(!body.contains("not really a video"));

    // A path outside every permitted project/export root is also refused, even
    // when it has an export extension.
    let outside =
        std::env::temp_dir().join(format!("or-web-outside-export-{}.mp4", std::process::id()));
    std::fs::write(&outside, b"outside the permitted roots").unwrap();
    let outside_path = outside.to_string_lossy().replace(' ', "%20");
    let escaped = request(
        address,
        &format!("GET /api/export/download?path={outside_path} HTTP/1.1\r\nHost: x\r\n\r\n"),
        b"",
    );
    let _ = std::fs::remove_file(&outside);
    assert_eq!(escaped.status, 403);
    assert!(
        !String::from_utf8_lossy(&escaped.body).contains("outside the permitted roots"),
        "the path outside the roots was served"
    );
}

/// An importer that answers from a field, records what it was asked and writes
/// uploads into a scratch directory — the same contract the application crate
/// implements, with none of ffprobe in it.
struct SurfaceImporter {
    root: std::path::PathBuf,
    seen: std::sync::Mutex<Vec<String>>,
    succeeds: bool,
}

impl SurfaceImporter {
    fn new(root: std::path::PathBuf, succeeds: bool) -> Arc<Self> {
        Arc::new(Self {
            root,
            seen: std::sync::Mutex::new(Vec::new()),
            succeeds,
        })
    }

    fn seen(&self) -> Vec<String> {
        self.seen.lock().unwrap().clone()
    }
}

impl MediaImportHandler for SurfaceImporter {
    fn import(&self, source: &str) -> Result<MediaImportOutcome, FrameError> {
        self.seen.lock().unwrap().push(source.to_owned());
        Ok(MediaImportOutcome {
            succeeded: self.succeeds,
            error_code: if self.succeeds {
                String::new()
            } else {
                "MEDIA_PROBE_FAILED".to_owned()
            },
            message: if self.succeeds {
                String::new()
            } else {
                "the probe refused it".to_owned()
            },
        })
    }

    fn upload_destination(&self, name: &str) -> Result<std::path::PathBuf, FrameError> {
        let base = name.rsplit('/').next().unwrap_or("upload");
        Ok(self.root.join(base))
    }
}

fn start_with_importer(fixture: &Fixture, importer: Arc<dyn MediaImportHandler>) -> WebServer {
    WebServer::start_with_importer(
        fixture.host.shared_handle(),
        &WebServerConfig {
            host: "127.0.0.1".to_owned(),
            port: 0,
            bundle: None,
        },
        None,
        Some(importer),
    )
    .unwrap()
}

/// An install that has no importer says so, rather than pretending an upload
/// happened and dropping it.
#[test]
fn an_install_without_an_importer_refuses_an_import() {
    let fixture = Fixture::new("web-import-absent");
    let server = start(&fixture);
    let body = br#"{"path":"/tmp/clip.mp4"}"#;
    let reply = post(server.address(), "/api/media/import", body);
    assert_eq!(reply.status, 503);
    let text = String::from_utf8_lossy(&reply.body);
    assert!(text.contains("WEB_IMPORT_UNSUPPORTED"), "{text}");
}

/// The route is the window's importer answering: its code and its sentence come
/// back unchanged, so a page and a window refuse a file identically.
#[test]
fn an_import_reaches_the_importer_and_answers_its_outcome() {
    let fixture = Fixture::new("web-import-answer");
    let root = fixture.scratch.join("uploads");
    std::fs::create_dir_all(&root).unwrap();
    let importer = SurfaceImporter::new(root.clone(), false);
    let server = start_with_importer(&fixture, importer.clone());

    let body = br#"{"path":"/home/someone/clip.mp4"}"#;
    let reply = post(server.address(), "/api/media/import", body);
    assert_eq!(reply.status, 200);
    let text = String::from_utf8_lossy(&reply.body);
    assert!(text.contains(r#""succeeded":false"#), "{text}");
    assert!(text.contains("MEDIA_PROBE_FAILED"), "{text}");
    assert!(text.contains("the probe refused it"), "{text}");
    assert_eq!(
        importer.seen(),
        vec!["/home/someone/clip.mp4".to_owned()],
        "the route must hand the importer the path it was given"
    );

    let missing = post(server.address(), "/api/media/import", b"{}");
    assert_eq!(missing.status, 400, "an import needs a path");
}

/// An upload is streamed to the destination the importer chose, then imported
/// from that path: the bytes are the person's file, not a base64 envelope.
#[test]
fn an_upload_is_written_to_the_importers_destination_and_imported() {
    let fixture = Fixture::new("web-upload-stream");
    let root = fixture.scratch.join("uploads");
    std::fs::create_dir_all(&root).unwrap();
    let importer = SurfaceImporter::new(root.clone(), true);
    let server = start_with_importer(&fixture, importer.clone());

    let bytes: Vec<u8> = (0..300_000u32).map(|index| (index % 251) as u8).collect();
    let head = format!(
        "POST /api/media/upload?name=clip.mp4 HTTP/1.1\r\nHost: x\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\n\r\n",
        bytes.len()
    );
    let reply = request(server.address(), &head, &bytes);
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    let text = String::from_utf8_lossy(&reply.body);
    assert!(text.contains(r#""succeeded":true"#), "{text}");

    let written = root.join("clip.mp4");
    let written_bytes = std::fs::read(&written).unwrap();
    assert_eq!(written_bytes.len(), bytes.len());
    assert!(
        written_bytes == bytes,
        "the upload's bytes must arrive intact"
    );
    assert_eq!(
        importer.seen(),
        vec![written.to_string_lossy().into_owned()]
    );
}

/// A browser take is staged beside the project with its host path in the answer.
///
/// The page records bytes, not a path. Staging writes them where the project
/// lives and returns that path; the page then runs the ordinary import with it.
/// No importer call happens in this request, and the bytes stay intact.
#[test]
fn a_staged_upload_answers_the_host_path_without_importing() {
    let fixture = Fixture::new("web-upload-staged");
    let root = fixture.scratch.join("uploads");
    std::fs::create_dir_all(&root).unwrap();
    let importer = SurfaceImporter::new(root.clone(), true);
    let server = start_with_importer(&fixture, importer.clone());

    let bytes: Vec<u8> = (0..12_345u32).map(|index| (index % 239) as u8).collect();
    let head = format!(
        "POST /api/media/upload?name=take.webm&stage=1 HTTP/1.1\r\nHost: x\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\n\r\n",
        bytes.len()
    );
    let reply = request(server.address(), &head, &bytes);
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    let text = String::from_utf8_lossy(&reply.body);
    let written = root.join("take.webm");
    assert!(text.contains(r#""succeeded":true"#), "{text}");
    // Compare the JSON-decoded field: a raw substring test fails on Windows
    // because the JSON text escapes each `\` in `C:\Users\…` as `\\`.
    let decoded = reply.json();
    assert_eq!(
        decoded["source"].as_str(),
        Some(written.to_string_lossy().as_ref()),
        "the staged path must be in the answer: {text}"
    );
    assert_eq!(std::fs::read(&written).unwrap(), bytes);
    assert!(
        importer.seen().is_empty(),
        "a staged upload must not import before the page asks"
    );
}

/// An upload the importer refuses is not left beside the project: nothing
/// references it, and a page that retries would pile up copies.
#[test]
fn a_refused_upload_leaves_no_file() {
    let fixture = Fixture::new("web-upload-refused");
    let root = fixture.scratch.join("uploads");
    std::fs::create_dir_all(&root).unwrap();
    let importer = SurfaceImporter::new(root.clone(), false);
    let server = start_with_importer(&fixture, importer.clone());

    let body = b"not a video";
    let head = format!(
        "POST /api/media/upload?name=broken.mp4 HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    let reply = request(server.address(), &head, body);
    assert_eq!(reply.status, 200);
    let text = String::from_utf8_lossy(&reply.body);
    assert!(text.contains("MEDIA_PROBE_FAILED"), "{text}");
    assert!(
        !root.join("broken.mp4").exists(),
        "a refused upload must not survive beside the project"
    );
    assert_eq!(importer.seen().len(), 1);
}

/// The interchange route carries the host's own conversion: OTIO's version tag
/// and its report, not a copy assembled by the server.
#[test]
fn the_otio_route_writes_the_hosts_own_conversion() {
    let fixture = Fixture::new("web-otio-export");
    let server = start(&fixture);
    let reply = post(server.address(), "/api/otio/export", b"{}");
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    let body: serde_json::Value =
        serde_json::from_slice(&reply.body).expect("the route answers JSON");
    let json = body["json"].as_str().expect("the timeline text");
    assert!(
        json.contains(r#""OTIO_MAJOR_VERSION""#) || json.contains("Timeline.1"),
        "the answer must be an OTIO document: {json}"
    );
    assert_eq!(body["clips"], 0, "an empty project has no clips to write");
    assert_eq!(body["complete"], true);
    assert!(
        body["skipped"].as_array().is_some(),
        "the report is a list even when it is empty"
    );
}

/// The window's media cache, as a page sees it.
///
/// The page has no decoder of its own and is not told where the cache keeps its
/// files: it names a medium and a kind, and reads back the bytes under the key
/// the host chose. This fake stands in for the host's cache; the real one is
/// exercised by the bridge's own handler.
struct StickyArtifacts;

impl MediaArtifactHandler for StickyArtifacts {
    fn request(&self, media_id: &str, kind: &str) -> MediaArtifactOutcome {
        assert_eq!(media_id, "8ea59661-666f-4067-9ad1-e92cdeaa470b");
        assert_eq!(kind, "thumbnail", "a waveform asks for its own kind");
        MediaArtifactOutcome::ready("b71f00d2")
    }

    fn read(&self, kind: &str, cache_key: &str) -> Result<Option<MediaArtifact>, FrameError> {
        assert_eq!(kind, "thumbnail");
        if cache_key != "b71f00d2" {
            return Ok(None);
        }
        Ok(Some(MediaArtifact {
            bytes: vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a],
            mime_type: "image/png".to_owned(),
        }))
    }
}

/// A window whose transition picker can draw: the frame is the bytes the page
/// should be able to read, and a kind named `refuse` answers a refusal.
struct SteadyTransition;

impl PreviewTransitionHandler for SteadyTransition {
    fn frame_png(
        &self,
        track_id: &str,
        clip_id: &str,
        kind: &str,
        progress_basis_points: u16,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, FrameError> {
        if kind == "refuse" {
            return Err(FrameError {
                code: "TRANSITION_PREVIEW_FAILED".to_owned(),
                message: format!("no join named {kind}"),
            });
        }
        assert_eq!(track_id, "t1");
        assert_eq!(clip_id, "c1");
        assert_eq!(progress_basis_points, 2_500);
        assert_eq!((width, height), (192, 108));
        Ok(vec![0x89, b'P', b'N', b'G'])
    }
}

fn start_with_transitions(fixture: &Fixture) -> WebServer {
    WebServer::start_with_handlers_and_transition(
        fixture.host.shared_handle(),
        &WebServerConfig {
            host: "127.0.0.1".to_owned(),
            port: 0,
            bundle: None,
        },
        None,
        None,
        None,
        Some(Arc::new(SteadyTransition)),
    )
    .unwrap()
}

#[test]
fn a_page_reads_one_frame_of_a_join_over_its_own_footage() {
    let fixture = Fixture::new("web-transition-frame");
    let server = start_with_transitions(&fixture);
    let reply = request(
        server.address(),
        "GET /api/preview/transition?track_id=t1&clip_id=c1&kind=dissolve&progress_basis_points=2500 HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("content-type"), Some("image/png"));
    assert_eq!(reply.body, vec![0x89, b'P', b'N', b'G']);
}

#[test]
fn a_join_the_renderer_refuses_says_which_one() {
    let fixture = Fixture::new("web-transition-refused");
    let server = start_with_transitions(&fixture);
    let reply = request(
        server.address(),
        "GET /api/preview/transition?track_id=t1&clip_id=c1&kind=refuse HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(reply.status, 409);
    let body: serde_json::Value =
        serde_json::from_slice(&reply.body).expect("a refusal answers JSON");
    assert_eq!(body["code"], "TRANSITION_PREVIEW_FAILED");
}

#[test]
fn a_window_without_a_picker_says_so_instead_of_drawing() {
    let fixture = Fixture::new("web-transition-absent");
    let server = start_with_artifacts(&fixture);
    let reply = request(
        server.address(),
        "GET /api/preview/transition?track_id=t1&clip_id=c1&kind=dissolve HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(reply.status, 503);
    let body: serde_json::Value =
        serde_json::from_slice(&reply.body).expect("the absence answers JSON");
    assert_eq!(body["code"], "WEB_TRANSITION_UNAVAILABLE");
}

#[test]
fn a_join_asked_for_without_a_clip_is_a_bad_request() {
    let fixture = Fixture::new("web-transition-arguments");
    let server = start_with_transitions(&fixture);
    let reply = request(
        server.address(),
        "GET /api/preview/transition?kind=dissolve HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(reply.status, 400);
}
/// A server whose window has a media cache behind it.
fn start_with_artifacts(fixture: &Fixture) -> WebServer {
    WebServer::start_with_handlers(
        fixture.host.shared_handle(),
        &WebServerConfig {
            host: "127.0.0.1".to_owned(),
            port: 0,
            bundle: None,
        },
        None,
        None,
        Some(Arc::new(StickyArtifacts)),
    )
    .unwrap()
}

#[test]
fn a_page_reads_the_picture_the_window_cached() {
    let fixture = Fixture::new("web-artifact-ready");
    let server = start_with_artifacts(&fixture);
    let reply = post(
        server.address(),
        "/api/media/artifact",
        br#"{"kind":"thumbnail","media_id":"8ea59661-666f-4067-9ad1-e92cdeaa470b"}"#,
    );
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    let body: serde_json::Value =
        serde_json::from_slice(&reply.body).expect("the route answers JSON");
    assert_eq!(body["state"], "ready");
    assert_eq!(
        body["cache_key"], "b71f00d2",
        "the page reads the bytes with this key"
    );

    let bytes = request(
        server.address(),
        "GET /api/media/artifact?kind=thumbnail&key=b71f00d2 HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(bytes.status, 200);
    assert_eq!(bytes.header("content-type"), Some("image/png"));
    assert_eq!(
        bytes.header("cache-control"),
        Some("private, max-age=86400, immutable")
    );
    assert!(
        bytes.header("etag").is_some(),
        "a cached artifact is revalidated by ETag"
    );
    assert_eq!(
        bytes.body,
        vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]
    );
}

#[test]
fn a_key_the_cache_does_not_have_is_not_found() {
    let fixture = Fixture::new("web-artifact-missing");
    let server = start_with_artifacts(&fixture);
    let reply = request(
        server.address(),
        "GET /api/media/artifact?kind=thumbnail&key=00000000 HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(reply.status, 404);
    let body: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    assert_eq!(body["code"], "WEB_ARTIFACT_NOT_FOUND");
}

#[test]
fn a_window_without_a_cache_says_so() {
    let fixture = Fixture::new("web-artifact-absent");
    let server = start(&fixture);
    let reply = post(
        server.address(),
        "/api/media/artifact",
        br#"{"kind":"thumbnail","media_id":"8ea59661-666f-4067-9ad1-e92cdeaa470b"}"#,
    );
    assert_eq!(reply.status, 503);
    let body: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    assert_eq!(body["code"], "WEB_ARTIFACT_UNSUPPORTED");

    let bytes = request(
        server.address(),
        "GET /api/media/artifact?kind=thumbnail&key=b71f00d2 HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(bytes.status, 503);
}

struct SteadyWalk;

impl or_web::PreviewTrackingHandler for SteadyWalk {
    fn track(
        &self,
        track_id: &str,
        clip_id: &str,
        stabilise: bool,
        stride_frames: u32,
    ) -> Result<serde_json::Value, or_web::FrameError> {
        if clip_id == "no-picture" {
            return Err(or_web::FrameError {
                code: "TRACKING_NO_PICTURE".to_owned(),
                message: "the clip has no picture to track".to_owned(),
            });
        }
        Ok(serde_json::json!({
            "succeeded": true,
            "error_code": "",
            "message": "",
            "keyframes": 42,
            "moved_pixels_x": 3.5,
            "moved_pixels_y": -1.25,
            "measured_frames": 60,
            "source_width": 1280,
            "source_height": 720,
            "working_factor": 2,
            "gaps": 0,
            "steady": stabilise,
            "asked": format!("{track_id}|{clip_id}|{stride_frames}"),
        }))
    }
}

fn start_with_tracking(fixture: &Fixture) -> WebServer {
    WebServer::start_with_every_surface(
        fixture.host.shared_handle(),
        &WebServerConfig {
            host: "127.0.0.1".to_owned(),
            port: 0,
            bundle: None,
        },
        None,
        None,
        None,
        None,
        Some(Arc::new(SteadyWalk)),
    )
    .unwrap()
}

#[test]
fn a_page_reads_the_window_s_tracking_report() {
    let fixture = Fixture::new("web-tracking-report");
    let server = start_with_tracking(&fixture);
    let reply = request(
        server.address(),
        "GET /api/preview/track?track_id=v1&clip_id=clip-2&stabilise=true HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(reply.status, 200, "{}", reply.body_as_str());
    assert_eq!(
        reply.header("content-type"),
        Some("application/json; charset=utf-8")
    );
    let body = reply.json();
    assert_eq!(body["succeeded"], true);
    assert_eq!(body["keyframes"], 42);
    assert_eq!(body["moved_pixels_x"], 3.5);
    assert_eq!(body["measured_frames"], 60);
    assert_eq!(body["working_factor"], 2);
    assert_eq!(body["steady"], true);
    assert_eq!(body["asked"], "v1|clip-2|1");
}

#[test]
fn a_tracking_refusal_keeps_the_walk_s_own_code() {
    let fixture = Fixture::new("web-tracking-refused");
    let server = start_with_tracking(&fixture);
    let reply = request(
        server.address(),
        "GET /api/preview/track?track_id=v1&clip_id=no-picture&stabilise=false HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(reply.status, 409, "{}", reply.body_as_str());
    assert_eq!(reply.json()["code"], "TRACKING_NO_PICTURE");
    assert_eq!(reply.json()["steady"], serde_json::Value::Null);
}

#[test]
fn a_window_without_a_tracker_says_so_instead_of_measuring() {
    let fixture = Fixture::new("web-no-tracker");
    let server = start(&fixture);
    let reply = request(
        server.address(),
        "GET /api/preview/track?track_id=v1&clip_id=clip-2 HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(reply.status, 503, "{}", reply.body_as_str());
    assert_eq!(reply.json()["code"], "WEB_TRACKING_UNAVAILABLE");
}

#[test]
fn a_tracking_request_must_say_whether_it_stabilises() {
    let fixture = Fixture::new("web-tracking-bad-bool");
    let server = start_with_tracking(&fixture);
    let reply = request(
        server.address(),
        "GET /api/preview/track?track_id=v1&clip_id=clip-2&stabilise=maybe HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(reply.status, 400, "{}", reply.body_as_str());
    assert_eq!(reply.json()["code"], "WEB_INVALID_TRACKING");
}

/// A staged Flutter build is compressed, ETagged and revalidated rather than
/// downloaded again on every visit.
#[test]
fn staged_flutter_assets_are_compressed_cached_and_revalidated() {
    let fixture = Fixture::new("web-staged-cache");
    let bundle = fixture.scratch.join("web");
    std::fs::create_dir_all(&bundle).unwrap();
    let script = "console.log('or');\n".repeat(80);
    std::fs::write(
        bundle.join("index.html"),
        "<!doctype html><title>OR</title>",
    )
    .unwrap();
    std::fs::write(bundle.join("main.dart.js"), &script).unwrap();
    let server = WebServer::start(
        fixture.host.shared_handle(),
        &WebServerConfig {
            host: "127.0.0.1".to_owned(),
            port: 0,
            bundle: Some(bundle),
        },
        None,
    )
    .unwrap();
    let address = server.address();

    let first = request(
        address,
        "GET /main.dart.js HTTP/1.1\r\nHost: x\r\nAccept-Encoding: gzip\r\n\r\n",
        b"",
    );
    assert_eq!(first.status, 200);
    assert_eq!(first.header("Content-Encoding"), Some("gzip"));
    assert_eq!(
        first.header("Cache-Control"),
        Some("no-cache, must-revalidate")
    );
    let etag = first.header("ETag").expect("an ETag").to_owned();
    let second = request(
        address,
        &format!("GET /main.dart.js HTTP/1.1\r\nHost: x\r\nIf-None-Match: {etag}\r\n\r\n"),
        b"",
    );
    assert_eq!(second.status, 304);
    assert!(second.body.is_empty());

    let immutable = request(
        address,
        "GET /main.dart.js?v=1 HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(immutable.status, 200);
    assert_eq!(
        immutable.header("Cache-Control"),
        Some("public, max-age=31536000, immutable")
    );
}

/// Every web/PWA icon is generated from the canonical OR mark, not the earlier
/// placeholder circle.
#[test]
fn every_web_icon_is_the_canonical_or_mark() {
    fn png_size(bytes: &[u8]) -> (u32, u32) {
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "not a PNG");
        (
            u32::from_be_bytes(bytes[16..20].try_into().unwrap()),
            u32::from_be_bytes(bytes[20..24].try_into().unwrap()),
        )
    }

    let source = include_bytes!("../../../assets/branding/OR-logo.png").as_slice();
    assert_eq!(png_size(source), (729, 496), "the supplied OR logo");

    let manifest = include_str!("../../../apps/or_app/web/manifest.json");
    assert!(manifest.contains("\"name\": \"OR\""), "{manifest}");
    assert!(manifest.contains("icons/Icon-192.png"), "{manifest}");
    let index = include_str!("../../../apps/or_app/web/index.html");
    assert!(index.contains("<title>OR</title>"), "{index}");
    assert!(index.contains("flutter_bootstrap.js"), "{index}");

    for (bytes, size) in [
        (
            include_bytes!("../../../apps/or_app/web/icons/Icon-192.png").as_slice(),
            192,
        ),
        (
            include_bytes!("../../../apps/or_app/web/icons/Icon-512.png").as_slice(),
            512,
        ),
        (
            include_bytes!("../../../apps/or_app/web/icons/Icon-maskable-192.png").as_slice(),
            192,
        ),
        (
            include_bytes!("../../../apps/or_app/web/icons/Icon-maskable-512.png").as_slice(),
            512,
        ),
        (
            include_bytes!("../../../apps/or_app/web/icons/apple-touch-icon.png").as_slice(),
            180,
        ),
        (
            include_bytes!("../../../apps/or_app/web/favicon.png").as_slice(),
            32,
        ),
    ] {
        assert_eq!(png_size(bytes), (size, size));
    }
}

#[test]
fn the_global_export_queue_routes_reorder_cancel_and_stream_via_http_sse() {
    use or_core::{ExportQueueRequest, JobContext};
    use std::sync::{Arc, Condvar, Mutex};

    struct QueueGate {
        released: Mutex<bool>,
        cv: Condvar,
    }
    impl QueueGate {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                released: Mutex::new(false),
                cv: Condvar::new(),
            })
        }
        fn wait(&self, job: &JobContext) {
            let mut released = self.released.lock().unwrap();
            while !*released && !job.is_cancelled() {
                let (guard, _) = self
                    .cv
                    .wait_timeout(released, Duration::from_millis(10))
                    .unwrap();
                released = guard;
            }
        }
        fn release(&self) {
            *self.released.lock().unwrap() = true;
            self.cv.notify_all();
        }
    }

    let fixture = Fixture::new("web-export-queue-routes");
    let server = start(&fixture);
    let address = server.address();
    let queue = or_core::export_queue();
    let _ = queue.clear_finished();

    let unique = format!("{}-{}", std::process::id(), queue.snapshot().history.len());
    let gate = QueueGate::new();
    let gate_for_job = Arc::clone(&gate);
    let run = |project: &str, profile: &str, output: String, gate: Option<Arc<QueueGate>>| {
        ExportQueueRequest {
            project_id: format!("project-{project}"),
            project_instance_id: format!("instance-{project}"),
            project_name: format!("Project {project}"),
            sequence_name: "Main timeline".to_owned(),
            project_revision: 1,
            profile: profile.to_owned(),
            quality: "quality".to_owned(),
            resolution: "1280x720".to_owned(),
            fps: "30/1".to_owned(),
            output_path: output,
            total_frames: 30,
            initial_detail: None,
            codec: "h264".to_owned(),
            video_quality: "quality".to_owned(),
            width: 1280,
            height: 720,
            fps_numerator: 30,
            fps_denominator: 1,
            bit_depth: 8,
            audio_codec: "aac".to_owned(),
            audio_bitrate_bps: 192_000,
            audio_sample_rate: 48_000,
            audio_bit_depth: "16".to_owned(),
            audio_channels: 2,
            prores_profile: String::new(),
            run: Box::new(move |job| {
                if let Some(gate) = gate {
                    gate.wait(job);
                    if job.is_cancelled() {
                        return Err(or_core::ExportQueueFailure::cancelled("cancelled"));
                    }
                }
                job.report_progress(15, 30);
                Ok(())
            }),
        }
    };
    let j1 = queue
        .enqueue(run(
            "A",
            "mp4_h264_aac",
            format!("queue-a-{unique}.mp4"),
            Some(gate_for_job),
        ))
        .expect("J1")
        .job_id;
    let j2 = queue
        .enqueue(run(
            "B",
            "webm_vp9_opus",
            format!("queue-b-{unique}.webm"),
            None,
        ))
        .expect("J2")
        .job_id;
    let j3 = queue
        .enqueue(run(
            "C",
            "matroska_ffv1_pcm_s16le",
            format!("queue-c-{unique}.mkv"),
            None,
        ))
        .expect("J3")
        .job_id;

    // GET /api/export/queue lists the shared queue.
    let listed = request(
        address,
        "GET /api/export/queue HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(listed.status, 200, "{}", listed.body_as_str());
    let snapshot = listed.json();
    assert_eq!(snapshot["running"]["job_id"], j1.to_string());
    assert_eq!(snapshot["waiting"].as_array().unwrap().len(), 2);
    assert_eq!(snapshot["waiting"][0]["profile"], "webm_vp9_opus");
    assert_eq!(snapshot["waiting"][0]["project_name"], "Project B");

    // POST reorder moves J3 to the front of waiting.
    let reorder_body = serde_json::json!({
        "job_id": j3.to_string(),
        "new_waiting_index": 0,
    });
    let reordered = post(
        address,
        "/api/export/queue/reorder",
        &serde_json::to_vec(&reorder_body).unwrap(),
    );
    assert_eq!(reordered.status, 200, "{}", reordered.body_as_str());
    let reordered_json = reordered.json();
    assert_eq!(reordered_json["succeeded"], true);
    assert_eq!(
        reordered_json["snapshot"]["waiting"][0]["job_id"],
        j3.to_string()
    );
    assert_eq!(
        reordered_json["snapshot"]["waiting"][1]["job_id"],
        j2.to_string()
    );

    // POST cancel removes the waiting job without touching the running one.
    let cancel_body = serde_json::json!({ "job_id": j2.to_string() });
    let cancelled = post(
        address,
        "/api/export/queue/cancel",
        &serde_json::to_vec(&cancel_body).unwrap(),
    );
    assert_eq!(cancelled.status, 200, "{}", cancelled.body_as_str());
    let cancelled_json = cancelled.json();
    assert_eq!(cancelled_json["succeeded"], true);
    assert_eq!(
        cancelled_json["snapshot"]["waiting"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        cancelled_json["snapshot"]["running"]["job_id"],
        j1.to_string()
    );
    let history = cancelled_json["snapshot"]["history"].as_array().unwrap();
    assert!(
        history
            .iter()
            .any(|item| { item["job_id"] == j2.to_string() && item["status"] == "cancelled" })
    );

    // SSE stream announces the queue snapshot too.
    {
        let mut stream = TcpStream::connect(address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        stream
            .write_all(b"GET /api/events HTTP/1.1\r\nHost: x\r\n\r\n")
            .unwrap();
        let mut reader = BufReader::new(stream);
        let mut seen_queue_event = false;
        for _ in 0..40 {
            let mut line = String::new();
            match reader.read_line(&mut line) {
                Ok(0) => break,
                Ok(_) => {
                    if line.starts_with("event: export_queue") {
                        seen_queue_event = true;
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        assert!(
            seen_queue_event,
            "SSE stream must announce export_queue state"
        );
    }

    // The start route still answers valid JSON (a refusal here is fine) and
    // never fails jsonEncode on a 64-bit numeric field.
    let (project_id, instance_id) = fixture.ids();
    let start_body = serde_json::json!({
        "kind": "export",
        "request": {
            "operation": "start",
            "request": {
                "project_id": project_id,
                "project_instance_id": instance_id,
                "expected_project_revision": 0,
                "destination": format!("/tmp/queue-http-{unique}.mp4"),
                "profile": "mp4_h264_aac",
            },
        },
    });
    let start_reply = post(
        address,
        "/api/export/start",
        &serde_json::to_vec(&start_body).unwrap(),
    );
    assert_eq!(start_reply.status, 200, "{}", start_reply.body_as_str());
    let _: serde_json::Value =
        serde_json::from_slice(&start_reply.body).expect("start answer is valid JSON");

    gate.release();
    let deadline = Instant::now() + Duration::from_secs(10);
    while queue.snapshot().history.len() < 2 {
        assert!(Instant::now() < deadline, "queue did not finish");
        std::thread::sleep(Duration::from_millis(10));
    }
    let finished = request(
        address,
        "GET /api/export/queue HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    )
    .json();
    assert!(finished["running"].is_null());
    let finished_history = finished["history"].as_array().unwrap();
    assert!(
        finished_history
            .iter()
            .any(|item| { item["job_id"] == j1.to_string() && item["status"] == "succeeded" })
    );
    assert!(
        finished_history
            .iter()
            .any(|item| { item["job_id"] == j3.to_string() && item["status"] == "succeeded" })
    );
    let _ = queue.clear_finished();
}

struct HomeHosting;

impl WebProjectHosting for HomeHosting {
    fn surface(&self) -> Option<WebProjectSurface> {
        None
    }

    fn ai_models_catalog(&self) -> Result<serde_json::Value, FrameError> {
        Ok(serde_json::json!({ "models": [] }))
    }
}

fn home_server() -> WebServer {
    WebServer::start_with_projects(
        Arc::new(HomeHosting),
        &WebServerConfig {
            host: "127.0.0.1".to_owned(),
            port: 0,
            bundle: None,
        },
    )
    .unwrap()
}

#[test]
fn api_key_routes_and_the_orphan_resources_route_are_gone() {
    let server = home_server();
    let address = server.address();
    for path in ["/api/assistant/provider-key", "/api/resources"] {
        let reply = request(
            address,
            &format!("GET {path} HTTP/1.1\r\nHost: x\r\n\r\n"),
            b"",
        );
        assert_eq!(reply.status, 404, "{path} must not exist");
    }
    let reply = post(
        address,
        "/api/assistant/provider-key",
        br#"{"key":"secret"}"#,
    );
    assert_eq!(reply.status, 404);
}

#[test]
fn ai_models_catalog_answers_with_no_project_open() {
    let server = home_server();
    let reply = request(
        server.address(),
        "GET /api/ai-models HTTP/1.1\r\nHost: x\r\n\r\n",
        b"",
    );
    assert_eq!(reply.status, 200);
    let body = reply.json();
    assert!(
        body.get("models")
            .and_then(|value| value.as_array())
            .is_some()
    );
}

#[test]
fn the_transcription_catalog_at_home_asks_for_a_project_not_a_runtime() {
    // With no project open there is nothing for the speech runtime to refuse:
    // the page should be told to open a project (409 WEB_NO_PROJECT), not that
    // local transcription is unavailable on the host (503), which reads as a
    // broken installation (2026-12-30 audit).
    let server = home_server();
    for path in ["/api/transcription/models", "/api/transcription/model"] {
        let reply = request(
            server.address(),
            &format!("GET {path} HTTP/1.1\r\nHost: x\r\n\r\n"),
            b"",
        );
        assert_eq!(reply.status, 409, "{path}");
        let body = reply.json();
        assert_eq!(body["code"], "WEB_NO_PROJECT", "{path}: {body}");
        assert!(
            body["message"]
                .as_str()
                .is_some_and(|message| message.contains("project")),
            "{path}: the message names the missing project: {body}"
        );
    }
}
