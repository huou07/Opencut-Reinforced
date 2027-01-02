use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn spawn(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_or"))
        .args(args)
        .output()
        .expect("run or executable")
}

fn ok_json(args: &[&str]) -> Value {
    let output = spawn(args);
    assert!(
        output.status.success(),
        "`or {}` failed: {}\n{}",
        args.join(" "),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("valid JSON output")
}

fn text(args: &[&str]) -> String {
    let output = spawn(args);
    assert!(
        output.status.success(),
        "`or {}` failed: {}\n{}",
        args.join(" "),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn scratch(name: &str) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "or-portable-cli-{name}-{}-{stamp}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn create_project(directory: &Path, name: &str) -> PathBuf {
    let project = directory.join(format!("{name}.orproj"));
    let output = spawn(&[
        "project",
        "create",
        "--file",
        project.to_str().unwrap(),
        "--name",
        name,
        "--json",
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    project
}

#[test]
fn context_and_notes_follow_edits_and_survive_project_copy_and_source_extract() {
    let directory = scratch("context");
    let project = create_project(&directory, "Context Test");
    let project_path = project.to_str().unwrap();
    let shader = directory.join("demo.wgsl");
    std::fs::write(
        &shader,
        "fn fs_main() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }\n",
    )
    .unwrap();
    ok_json(&[
        "timeline",
        "add-shader",
        "--project",
        project_path,
        "--name",
        "Demo",
        "--source",
        shader.to_str().unwrap(),
        "--json",
    ]);
    ok_json(&[
        "timeline",
        "add-track",
        "--project",
        project_path,
        "--kind",
        "text",
        "--json",
    ]);
    let tracks = ok_json(&["timeline", "tracks", "--project", project_path, "--json"]);
    let track = tracks["timeline_tracks_v2"]
        .as_array()
        .unwrap()
        .iter()
        .find(|track| track["kind"] == "text")
        .unwrap()["track_id"]
        .as_str()
        .unwrap()
        .to_owned();
    ok_json(&[
        "timeline",
        "insert-text",
        "--project",
        project_path,
        "--track",
        &track,
        "--at",
        "0/1",
        "--duration",
        "2/1",
        "--text",
        "Portable title text",
        "--json",
    ]);
    ok_json(&[
        "project",
        "context-note",
        "--file",
        project_path,
        "--set",
        "Purpose: prove the portable context follows edits. Style: minimal.",
        "--json",
    ]);
    let markdown = text(&["project", "context", "--file", project_path]);
    assert!(markdown.contains("Purpose: prove the portable context follows edits."));
    assert!(markdown.contains("Portable title text"));
    assert!(
        markdown.contains("Purpose: prove"),
        "authored notes are in context"
    );
    let pointers = ok_json(&["project", "outline", "--file", project_path, "--json"]);
    assert_eq!(
        pointers["portable"]["agent_context"]["data"]["scenes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let slices = ok_json(&[
        "project",
        "source",
        "sync",
        "--file",
        project_path,
        "--json",
    ]);
    let checked = ok_json(&["project", "context", "--file", project_path, "--json"]);
    assert!(checked["portable"]["context_in_sync"].as_bool().unwrap());
    assert!(
        slices["portable"]["bundle"]["manifest"]["sources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|source| source["kind"] == "shader")
    );

    // Copy only the .orproj file; the context and bundled shader travel with it.
    let moved_dir = scratch("context-moved");
    let moved = moved_dir.join("moved.orproj");
    std::fs::copy(&project, &moved).unwrap();
    let moved_path = moved.to_str().unwrap();
    let moved_markdown = text(&["project", "context", "--file", moved_path]);
    assert!(moved_markdown.contains("Purpose: prove the portable context follows edits."));
    assert!(moved_markdown.contains("Portable title text"));
    let refused = spawn(&[
        "project",
        "source",
        "read",
        "--file",
        moved_path,
        "--path",
        "sources/shaders/Demo-",
        "--json",
    ]);
    assert!(!refused.status.success());
    let source: Value = serde_json::from_slice(&refused.stdout).expect("JSON refusal");
    assert!(
        source["error"]["code"] == "AUTHORING_SOURCE_NOT_FOUND",
        "an incomplete path is refused rather than guessed: {source}"
    );
    let listing = ok_json(&["project", "source", "list", "--file", moved_path, "--json"]);
    let shader_entry = listing["portable"]["bundle"]["manifest"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|source| source["kind"] == "shader")
        .unwrap()
        .clone();
    let shader_path = shader_entry["path"].as_str().unwrap().to_owned();
    let read_text = text(&[
        "project",
        "source",
        "read",
        "--file",
        moved_path,
        "--path",
        &shader_path,
    ]);
    assert!(read_text.contains("fs_main"));
    let extracted = scratch("context-extracted");
    let extraction = ok_json(&[
        "project",
        "source",
        "extract",
        "--file",
        moved_path,
        "--to",
        extracted.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(extraction["executed"], false);
    assert_eq!(extraction["count"], 1);
    assert!(extracted.join(&shader_path).is_file());
    let verify = ok_json(&[
        "project", "bundle", "verify", "--file", moved_path, "--json",
    ]);
    assert_eq!(verify["integrity_ok"], true);
    assert_eq!(verify["context_in_sync"], true);

    // Corrupt a stored blob in the saved project; verification reports it.
    // Schema 22 keeps blob payloads in the binary store after the JSON header
    // line: flip a byte of the first blob's payload there.
    let corrupted = moved_dir.join("corrupted.orproj");
    let stored = std::fs::read(&moved).unwrap();
    let newline = stored
        .iter()
        .position(|byte| *byte == b'\n')
        .expect("schema 22 header line");
    let header: Value = serde_json::from_slice(&stored[..newline]).unwrap();
    let first = header["project"]["authoring_bundle"]["blobs"]
        .as_object()
        .unwrap()
        .values()
        .next()
        .unwrap();
    let offset = first["offset"].as_u64().unwrap() as usize;
    let mut bytes = stored.clone();
    let index = newline + 1 + offset;
    bytes[index] = if bytes[index] == b'A' { b'B' } else { b'A' };
    std::fs::write(&corrupted, bytes).unwrap();
    let verify = ok_json(&[
        "project",
        "bundle",
        "verify",
        "--file",
        corrupted.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(verify["integrity_ok"], false);
    assert!(
        verify["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| { issue["code"].as_str().unwrap_or("").contains("BUNDLE_") })
    );
}

#[test]
fn three_d_scene_and_model_are_bundled_and_sessions_merge_without_losing_history() {
    let directory = scratch("3d-session");
    let project = create_project(&directory, "Bundle Test");
    let project_path = project.to_str().unwrap();
    let glb = directory.join("tiny.glb");
    std::fs::write(&glb, vec![9u8; 4096]).unwrap();
    let scene_source = directory.join("scene-source.or3d");
    ok_json(&[
        "3d",
        "scaffold",
        "--preset",
        "sunset-drive",
        "--output",
        scene_source.to_str().unwrap(),
        "--car-model",
        glb.to_str().unwrap(),
        "--json",
    ]);
    ok_json(&[
        "3d",
        "add",
        "--project",
        project_path,
        "--file",
        scene_source.to_str().unwrap(),
        "--json",
    ]);
    let first_session = directory.join("session-1.json");
    std::fs::write(
        &first_session,
        json!({
            "format": "or-project-assistant-session",
            "schema_version": 1,
            "id": "run-1",
            "title": "First pass",
            "entries": [
                {"role": "user", "text": "Build the 3D scene; token=abc123"},
                {"role": "thought", "text": "hidden reasoning must be dropped"},
                {"role": "assistant", "text": "Added the 3D scene."}
            ],
            "open_items": ["Verify the regenerated intro"]
        })
        .to_string(),
    )
    .unwrap();
    let imported = ok_json(&[
        "project",
        "session",
        "import",
        "--file",
        project_path,
        "--from",
        first_session.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(imported["session"]["id"], "run-1");
    assert_eq!(imported["session"]["entries"].as_array().unwrap().len(), 2);
    assert!(!imported.to_string().contains("abc123"));
    assert!(imported.to_string().contains("[redacted]"));

    let second_session = directory.join("session-2.json");
    std::fs::write(
        &second_session,
        json!({
            "format": "or-project-assistant-session",
            "schema_version": 1,
            "id": "run-1",
            "title": "Second pass",
            "entries": [
                {"role": "assistant", "text": "Checked the bundle and timeline."},
                {"role": "change", "text": "Edited the 3D scene source."}
            ],
            "open_items": ["Check export parity"]
        })
        .to_string(),
    )
    .unwrap();
    let merged = ok_json(&[
        "project",
        "session",
        "import",
        "--file",
        project_path,
        "--from",
        second_session.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(merged["session"]["entries"].as_array().unwrap().len(), 4);
    assert_eq!(merged["session"]["open_items"].as_array().unwrap().len(), 2);

    let synced = ok_json(&[
        "project",
        "source",
        "sync",
        "--file",
        project_path,
        "--json",
    ]);
    let sources = synced["portable"]["bundle"]["manifest"]["sources"]
        .as_array()
        .unwrap();
    assert!(sources.iter().any(|source| source["kind"] == "scene3d"));
    assert!(sources.iter().any(|source| source["kind"] == "model"));
    let scene_entry = sources
        .iter()
        .find(|source| source["kind"] == "scene3d")
        .unwrap();
    let scene_path = scene_entry["path"].as_str().unwrap().to_owned();
    let model_entry = sources
        .iter()
        .find(|source| source["kind"] == "model")
        .unwrap();
    let model_path = model_entry["path"].as_str().unwrap().to_owned();

    // Source write for the Scene3D document updates the linked media item too.
    let extracted = scratch("3d-extracted");
    ok_json(&[
        "project",
        "source",
        "extract",
        "--file",
        project_path,
        "--to",
        extracted.to_str().unwrap(),
        "--json",
    ]);
    let scene_file = extracted.join(&scene_path);
    let mut scene_value: Value =
        serde_json::from_str(&std::fs::read_to_string(&scene_file).unwrap()).unwrap();
    scene_value["name"] = json!("Edited 3D Scene");
    std::fs::write(
        &scene_file,
        serde_json::to_string_pretty(&scene_value).unwrap(),
    )
    .unwrap();
    let written = ok_json(&[
        "project",
        "source",
        "write",
        "--file",
        project_path,
        "--path",
        &scene_path,
        "--from",
        scene_file.to_str().unwrap(),
        "--json",
    ]);
    assert!(!written["media_updates"].as_array().unwrap().is_empty());
    let media = ok_json(&["media", "list", "--project", project_path, "--json"]);
    let media_items = media["media_page"]["items"].as_array().unwrap();
    let scene_media = media_items
        .iter()
        .find(|item| item["source"]["kind"] == "scene3d")
        .unwrap();
    let scene_doc: Value =
        serde_json::from_str(scene_media["source"]["scene"].as_str().unwrap()).unwrap();
    assert_eq!(scene_doc["name"], "Edited 3D Scene");
    assert!(
        extracted.join(&model_path).is_file(),
        "the model dependency was extractable beside the scene"
    );
    let sessions = ok_json(&[
        "project",
        "session",
        "list",
        "--file",
        project_path,
        "--query",
        "bundle",
        "--json",
    ]);
    assert_eq!(sessions["total"], 1);
    let read = text(&[
        "project",
        "session",
        "read",
        "--file",
        project_path,
        "--id",
        "run-1",
    ]);
    assert!(read.contains("Checked the bundle and timeline."));
    assert!(read.contains("OPEN: Verify the regenerated intro"));
}
