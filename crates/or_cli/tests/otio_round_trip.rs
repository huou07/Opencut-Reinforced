// A cut walked out of the product and back in through the format the other
// editors speak.
//
// The assertion is the whole document: project B is created with the same name,
// its media arrives by the import path, and its export is compared byte for
// byte with project A's. Anything that moves a clip, loses a gap, or rewrites a
// source range shows up as a difference in text a person can read.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn spawn(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_or"))
        .args(args)
        .output()
        .expect("run or executable")
}

fn run(args: &[&str], what: &str) -> Value {
    let output = spawn(args);
    assert!(
        output.status.success(),
        "{what} failed with {}: stdout {} / stderr {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    serde_json::from_str(&text).unwrap_or_else(|_| Value::String(text))
}

fn fixture() -> PathBuf {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../or_media/tests/fixtures/tiny_h264_aac.mp4"
    ))
    .to_path_buf()
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("or-otio-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a scratch directory");
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_cut_walks_out_to_otio_and_back_unchanged() {
    let scratch = Scratch::new();
    let first = scratch.0.join("reel-a.mp4");
    let second = scratch.0.join("reel-b.mp4");
    std::fs::copy(fixture(), &first).expect("copy the first reel");
    std::fs::copy(fixture(), &second).expect("copy the second reel");

    let source_project = scratch.0.join("source.orproj");
    let target_project = scratch.0.join("target.orproj");
    let otio = scratch.0.join("cut.otio");

    run(
        &[
            "project",
            "create",
            "--file",
            source_project.to_str().unwrap(),
            "--name",
            "Interchange",
            "--json",
        ],
        "project create",
    );
    let mut media = Vec::new();
    for path in [&first, &second] {
        let added = run(
            &[
                "media",
                "add",
                "--project",
                source_project.to_str().unwrap(),
                "--source",
                path.to_str().unwrap(),
                "--json",
            ],
            "media add",
        );
        media.push(
            added["media"]["id"]
                .as_str()
                .expect("a media id")
                .to_owned(),
        );
    }

    let track = "11111111-1111-4111-8111-111111111111";
    run(
        &[
            "timeline",
            "add-track",
            "--project",
            source_project.to_str().unwrap(),
            "--kind",
            "video",
            "--id",
            track,
            "--json",
        ],
        "timeline add-track",
    );
    // A clip at the head and one five seconds in, so the tape has a hole to keep.
    run(
        &[
            "timeline",
            "insert-clip",
            "--project",
            source_project.to_str().unwrap(),
            "--track",
            track,
            "--media",
            &media[0],
            "--at",
            "0/1",
            "--source-start",
            "0/1",
            "--duration",
            "1/4",
            "--json",
        ],
        "timeline insert-clip one",
    );
    run(
        &[
            "timeline",
            "insert-clip",
            "--project",
            source_project.to_str().unwrap(),
            "--track",
            track,
            "--media",
            &media[1],
            "--at",
            "5/1",
            "--source-start",
            "0/1",
            "--duration",
            "1/4",
            "--json",
        ],
        "timeline insert-clip two",
    );

    let export = run(
        &[
            "project",
            "export-otio",
            "--file",
            source_project.to_str().unwrap(),
            "--out",
            otio.to_str().unwrap(),
            "--json",
        ],
        "project export-otio",
    );
    assert_eq!(export["clips"], 2, "both clips reached the file: {export}");
    assert_eq!(export["gaps"], 1, "the hole between them: {export}");
    assert_eq!(export["skipped"].as_array().unwrap().len(), 0);
    let written = std::fs::read_to_string(&otio).expect("the timeline file");
    let document: Value = serde_json::from_str(&written).expect("the timeline is JSON");
    assert_eq!(document["OTIO_SCHEMA"], "Timeline.1");

    // The second project starts empty: no tracks, no media at all.
    run(
        &[
            "project",
            "create",
            "--file",
            target_project.to_str().unwrap(),
            "--name",
            "Interchange",
            "--json",
        ],
        "project create target",
    );
    let import = run(
        &[
            "project",
            "import-otio",
            "--file",
            target_project.to_str().unwrap(),
            "--from",
            otio.to_str().unwrap(),
            "--json",
        ],
        "project import-otio",
    );
    assert_eq!(import["tracks"], 1, "one track: {import}");
    assert_eq!(import["clips"], 2, "two clips: {import}");
    assert_eq!(import["skipped"], 0, "nothing was dropped: {import}");
    assert!(
        import["unresolved"].as_array().unwrap().is_empty(),
        "the reels were imported along with the cut: {import}"
    );

    let again = scratch.0.join("again.otio");
    run(
        &[
            "project",
            "export-otio",
            "--file",
            target_project.to_str().unwrap(),
            "--out",
            again.to_str().unwrap(),
            "--json",
        ],
        "project export-otio again",
    );
    let second_written = std::fs::read_to_string(&again).expect("the second timeline file");
    assert_eq!(
        written, second_written,
        "the cut came back changed\nfirst:\n{written}\nsecond:\n{second_written}"
    );
}
