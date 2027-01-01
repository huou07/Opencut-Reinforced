//! `or garbage clean` — CLI contract and safety lanes.
//!
//! Each lane drives the real binary with an isolated home/cache/data/downloads
//! root (passed through the same environment variables the adapter reads) so a
//! test never touches the developer's own cache or canonical data.

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Home {
    root: PathBuf,
}

impl Home {
    fn new(label: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "or-cli-garbage-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        Self { root }
    }

    fn path(&self) -> &Path {
        &self.root
    }

    fn cache_root(&self) -> PathBuf {
        self.root.join("cache").join("app-cache")
    }

    fn data_root(&self) -> PathBuf {
        self.root.join("data").join("app-data")
    }

    fn temp_root(&self) -> PathBuf {
        self.root.join("temp")
    }

    fn downloads(&self) -> PathBuf {
        self.root.join("Downloads")
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn binary() -> Command {
    Command::new(env!("CARGO_BIN_EXE_or"))
}

/// Runs `or` with the adapter's roots pointed at the scratch home.
fn run_in(home: &Home, args: &[&str]) -> Output {
    let mut command = binary();
    command
        .args(args)
        .env("HOME", home.path())
        .env("XDG_CACHE_HOME", home.path().join("cache"))
        .env("XDG_DATA_HOME", home.path().join("data"))
        .env("XDG_DOWNLOAD_DIR", home.downloads())
        .env("OR_CACHE_ROOT", home.cache_root())
        .env("OR_DATA_ROOT", home.data_root())
        // The adapter's temp env name differs per host: TMPDIR on macOS,
        // TEMP/TMP on Windows (and the Linux baseline runtime temp is /tmp).
        .env("TMPDIR", home.temp_root())
        .env("TEMP", home.temp_root())
        .env("TMP", home.temp_root());
    command.output().expect("run the or binary")
}

fn json_of(output: &Output) -> Value {
    assert!(
        output.status.success(),
        "or garbage clean --json failed ({}): stdout {} / stderr {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("stdout is one clean JSON document")
}

fn categories(report: &Value) -> Vec<String> {
    report["groups"]
        .as_array()
        .expect("groups array")
        .iter()
        .map(|entry| entry["category"].as_str().unwrap_or("").to_owned())
        .collect()
}

fn all_paths(report: &Value) -> Vec<String> {
    report["items"]
        .as_array()
        .expect("items array")
        .iter()
        .map(|entry| entry["path"].as_str().unwrap_or("").to_owned())
        .collect()
}

fn seed_garbage(home: &Home) {
    // App cache + media cache.
    let media = home.cache_root().join("media-artifacts").join("thumbnail");
    fs::create_dir_all(&media).unwrap();
    fs::write(media.join("a.cache"), vec![0_u8; 64]).unwrap();
    fs::write(home.cache_root().join("bundle-source-digests.json"), b"{}").unwrap();

    // OR temp entries, including Unicode / spaces / `& ( )` in the name.
    fs::create_dir_all(home.temp_root()).unwrap();
    let temp = home.temp_root().join("or-e2e-đặc biệt & (test)");
    fs::create_dir_all(&temp).unwrap();
    fs::write(temp.join("stage.bin"), vec![0_u8; 128]).unwrap();
    fs::write(
        home.temp_root().join("or-queue-staging-1.part"),
        vec![0_u8; 16],
    )
    .unwrap();
    // Something that is not OR's must stay untouched.
    let foreign = home.temp_root().join("someone-elses-dir");
    fs::create_dir_all(&foreign).unwrap();
    fs::write(foreign.join("keep.txt"), b"keep").unwrap();

    // Protected: canonical data, projects, backups.
    let models = home.data_root().join("Models");
    fs::create_dir_all(&models).unwrap();
    fs::write(models.join("model.onnx"), b"model").unwrap();
    fs::write(home.data_root().join("tts"), b"tts").unwrap();
    fs::create_dir_all(home.data_root().join("speech-runtime")).unwrap();
    fs::write(home.data_root().join("speech-runtime").join("bin"), b"rt").unwrap();
    fs::create_dir_all(home.data_root().join("agent-workspace")).unwrap();
    fs::write(home.data_root().join("agent-workspace").join("a.md"), b"a").unwrap();
    fs::write(home.data_root().join("recent-projects.v1.json"), b"[]").unwrap();
    fs::write(home.data_root().join("tabs.json"), b"{}").unwrap();
    fs::write(home.data_root().join("editor-settings.json"), b"{}").unwrap();
    fs::write(home.data_root().join("macos-file-bookmarks.v1.json"), b"{}").unwrap();
    fs::write(home.data_root().join(".or-macos-data-migration.v1"), b"\n").unwrap();

    let projects = home.path().join("OR Projects");
    fs::create_dir_all(&projects).unwrap();
    fs::write(projects.join("film (người dùng & test).orproj"), b"{}").unwrap();
    fs::create_dir_all(home.path().join("backups")).unwrap();
    fs::write(home.path().join("backups").join("keep"), b"backup").unwrap();
}

#[test]
fn dry_run_json_is_clean_stdout_and_removes_nothing() {
    let home = Home::new("dry-run-json");
    seed_garbage(&home);
    let output = run_in(&home, &["garbage", "clean", "--dry-run", "--json"]);
    let report = json_of(&output);
    assert_eq!(report["dry_run"], true);
    assert!(
        output.stderr.is_empty(),
        "stdout must be the only output in --json: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let cats = categories(&report);
    assert!(cats.contains(&"media-cache".to_owned()), "{cats:?}");
    assert!(cats.contains(&"app-cache".to_owned()), "{cats:?}");
    assert!(cats.contains(&"temp".to_owned()), "{cats:?}");
    assert!(cats.contains(&"partial-downloads".to_owned()), "{cats:?}");
    assert!(report["total_bytes"].as_u64().unwrap() >= 64 + 128 + 16);

    // Dry run must not remove anything.
    assert!(
        home.cache_root()
            .join("bundle-source-digests.json")
            .is_file()
    );
    assert!(
        home.temp_root()
            .join("or-e2e-đặc biệt & (test)")
            .join("stage.bin")
            .is_file()
    );
    assert!(
        home.temp_root()
            .join("someone-elses-dir")
            .join("keep.txt")
            .is_file()
    );

    // Protected content is never named and remains.
    let named = all_paths(&report);
    let protected = [
        home.data_root().join("Models"),
        home.data_root().join("tts"),
        home.data_root().join("speech-runtime"),
        home.data_root().join("agent-workspace"),
        home.data_root().join("recent-projects.v1.json"),
        home.data_root().join("tabs.json"),
        home.data_root().join("editor-settings.json"),
        home.path().join("OR Projects"),
        home.path().join("backups"),
    ];
    for path in &protected {
        let text = path.to_string_lossy();
        assert!(
            !named.iter().any(|entry| entry.contains(text.as_ref())),
            "{text} must never be listed as garbage: {named:?}"
        );
        assert!(path.exists(), "{text} must survive the dry run");
    }
}

#[test]
fn a_repeated_dry_run_reports_the_same_seeded_cache_garbage() {
    let home = Home::new("idempotent");
    // Isolate the cache root; on Linux the adapter also looks at `/tmp`, so
    // this CLI lane exercises `--dry-run` only and leaves real deletion to the
    // adapter unit tests and the explicit host runs.
    let media = home.cache_root().join("media-artifacts");
    fs::create_dir_all(&media).unwrap();
    fs::write(media.join("thumb.cache"), vec![0_u8; 256]).unwrap();
    fs::write(home.cache_root().join("vector-artifacts.json"), b"{}").unwrap();

    let first = json_of(&run_in(&home, &["garbage", "clean", "--dry-run", "--json"]));
    let second = json_of(&run_in(&home, &["garbage", "clean", "--dry-run", "--json"]));
    assert_eq!(
        first["total_bytes"], second["total_bytes"],
        "a dry run is repeatable"
    );
    let cache_paths: Vec<String> = all_paths(&first)
        .into_iter()
        .filter(|path| path.contains("app-cache") || path.contains("media-artifacts"))
        .collect();
    assert!(!cache_paths.is_empty(), "{first}");
    assert!(media.exists(), "dry run must not delete the seeded cache");
}

#[test]
fn help_and_usage_errors_use_the_standard_codes() {
    let output = binary().args(["garbage", "--help"]).output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("clean"), "{stdout}");
    assert!(stdout.contains("--dry-run"), "{stdout}");

    let output = binary()
        .args(["garbage", "clean", "--help"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("--dry-run"));

    // Unknown action: exit 2 and the expected verb is named.
    let output = binary().args(["garbage", "nope"]).output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(said.contains("clean"), "{said}");

    // Unknown flag: exit 2 and the flag is named.
    let output = binary()
        .args(["garbage", "clean", "--not-a-flag"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(said.contains("--not-a-flag"), "{said}");

    // --verbose and --quiet are mutually exclusive.
    let output = binary()
        .args(["garbage", "clean", "--verbose", "--quiet"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(said.contains("--verbose"), "{said}");
}

#[test]
fn text_output_reports_categories_totals_and_quiet_is_one_line() {
    let home = Home::new("text");
    seed_garbage(&home);

    let output = run_in(&home, &["garbage", "clean", "--dry-run"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("media-cache"), "{stdout}");
    assert!(stdout.contains("app-cache"), "{stdout}");
    assert!(stdout.contains("temp"), "{stdout}");
    assert!(stdout.contains("Total that would be freed:"), "{stdout}");
    assert!(stdout.contains("df before:"), "{stdout}");
    assert!(stdout.contains("file(s)"), "{stdout}");

    let output = run_in(&home, &["garbage", "clean", "--dry-run", "--quiet"]);
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        stdout.lines().count(),
        1,
        "quiet is one summary line: {stdout}"
    );

    let output = run_in(&home, &["garbage", "clean", "--dry-run", "--verbose"]);
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("or-e2e-đặc biệt & (test)"), "{stdout}");
}
