//! `or build <deb|mac|windows>` — argument parsing, the clean JSON document,
//! host-OS preflight refusal, and the three build profiles staying apart.
//!
//! Every assertion here is about the verb's CONTRACT, not about a builder machine:
//! `--plan` works from any host, so these run on Linux, macOS and Windows alike.

use serde_json::Value;
use std::process::{Command, Output};

fn spawn(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_or"))
        .args(args)
        .output()
        .expect("run or executable")
}

fn parse_stdout(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "stdout is not one JSON document: {error}\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

/// Every `--plan --json` document carries exactly the contract fields, and it is
/// the ONLY thing on stdout (no logs, no second object).
#[test]
fn every_target_plan_is_one_clean_json_document_with_the_contract_fields() {
    for target in ["deb", "mac", "windows"] {
        let output = spawn(&["build", target, "--plan", "--json"]);
        assert!(
            output.status.success(),
            "`or build {target} --plan --json` failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let document = parse_stdout(&output);
        for field in [
            "target",
            "adapter_id",
            "commit",
            "status",
            "duration_ms",
            "stages",
            "artifacts",
            "error",
        ] {
            assert!(
                document.get(field).is_some(),
                "`or build {target} --plan --json` is missing `{field}`: {document}"
            );
        }
        assert_eq!(document["target"], target);
        assert_eq!(document["status"], "plan");
        assert!(document["error"].is_null());
        assert!(document["stages"].is_array());
        assert!(document["artifacts"].is_array());
        assert_eq!(document["schema_version"], 1);
    }
}

/// The three profiles stay apart: each target names its own adapter crate, its
/// own verifier platform, and the encoder sets are not shared.
#[test]
fn the_three_plans_describe_three_apart_stacks() {
    let plans: Vec<Value> = ["deb", "mac", "windows"]
        .iter()
        .map(|target| parse_stdout(&spawn(&["build", target, "--plan", "--json"])))
        .collect();
    assert_eq!(plans[0]["profile"]["adapter"], "or_os_adapter_deb_x86");
    assert_eq!(plans[1]["profile"]["adapter"], "or_os_adapter_mac_arm");
    assert_eq!(plans[2]["profile"]["adapter"], "or_os_adapter_winx86");
    assert_eq!(plans[0]["adapter_id"], "deb-x86");
    assert_eq!(plans[1]["adapter_id"], "mac-arm");
    assert_eq!(plans[2]["adapter_id"], "win-x86");
    for (index, platform) in ["linux", "macos", "windows"].iter().enumerate() {
        let verifier = plans[index]["profile"]["verifier"].as_str().unwrap();
        assert!(
            verifier.contains(platform),
            "plan {index} verifier must name {platform}: {verifier}"
        );
    }
    // The `[SHARED]` core is identical on all three; the adapter is not.
    assert_eq!(plans[0]["shared_core"], plans[1]["shared_core"]);
    assert_eq!(plans[1]["shared_core"], plans[2]["shared_core"]);
    // x264 is a Linux-only GPL encoder: never required on the two LGPL targets.
    let linux_encoders = plans[0]["profile"]["required_encoders"].as_array().unwrap();
    let mac_encoders = plans[1]["profile"]["required_encoders"].as_array().unwrap();
    let win_encoders = plans[2]["profile"]["required_encoders"].as_array().unwrap();
    assert!(linux_encoders.iter().any(|value| value == "libx264"));
    assert!(!mac_encoders.iter().any(|value| value == "libx264"));
    assert!(!win_encoders.iter().any(|value| value == "libx264"));
    assert!(
        mac_encoders
            .iter()
            .any(|value| value == "h264_videotoolbox")
    );
    assert!(win_encoders.iter().any(|value| value == "h264_mf"));
    assert!(win_encoders.iter().any(|value| value == "h264_amf"));
    // Whisper backend is the sensible per-OS choice, never one shared word.
    assert_ne!(
        plans[1]["profile"]["whisper_backend"],
        plans[2]["profile"]["whisper_backend"]
    );
}

/// `--plan` refuses no host, but a real build of a wrong-OS target fails in
/// preflight with a non-zero exit and a clear JSON error.
#[test]
fn a_target_that_does_not_match_the_host_is_refused_by_preflight() {
    // Pick the target that cannot be this host.
    let wrong = if cfg!(target_os = "linux") {
        "mac"
    } else if cfg!(target_os = "macos") {
        "windows"
    } else {
        "deb"
    };
    let output = spawn(&["build", wrong, "--json"]);
    assert!(
        !output.status.success(),
        "`or build {wrong} --json` must fail on this host, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let document = parse_stdout(&output);
    assert_eq!(document["error"]["code"], "TARGET_OS_MISMATCH");
}

/// A missing target is a usage refusal; the message names the three targets it
/// takes, so a caller cannot guess only one of them.
#[test]
fn a_build_without_a_target_names_the_three_targets() {
    let output = spawn(&["build", "--json"]);
    assert!(!output.status.success());
    let document = parse_stdout(&output);
    let message = document["error"]["message"].as_str().unwrap_or("");
    for target in ["deb", "mac", "windows"] {
        assert!(message.contains(target), "missing `{target}` in: {message}");
    }
}

/// `--json` is accepted in either position: the dispatcher hoists it to the end.
#[test]
fn json_flag_position_is_not_a_refusal() {
    let trailing = spawn(&["build", "deb", "--plan", "--json"]);
    let leading = spawn(&["build", "deb", "--json", "--plan"]);
    assert!(
        trailing.status.success(),
        "{}",
        String::from_utf8_lossy(&trailing.stderr)
    );
    assert!(
        leading.status.success(),
        "{}",
        String::from_utf8_lossy(&leading.stderr)
    );
    assert_eq!(parse_stdout(&trailing)["status"], "plan");
    assert_eq!(parse_stdout(&leading)["status"], "plan");
}

/// `--plan` in text mode prints the profile the JSON form carries (no flags on
/// top of a single object).
#[test]
fn plan_text_renders_the_stack_without_json() {
    let output = spawn(&["build", "deb", "--plan"]);
    assert!(output.status.success());
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("or build deb — plan"), "text: {text}");
    assert!(text.contains("or_os_adapter_deb_x86"), "text: {text}");
    assert!(text.contains("shared core"), "text: {text}");
}

/// An unknown flag is refused naming the flags the verb takes, never accepted
/// as a positional word.
#[test]
fn an_unknown_option_is_refused() {
    let output = spawn(&["build", "deb", "--nonsense", "--json"]);
    assert!(!output.status.success());
    let document = parse_stdout(&output);
    let message = document["error"]["message"].as_str().unwrap_or("");
    assert!(message.contains("--nonsense"), "{message}");
    assert!(message.contains("--plan"), "{message}");
}

/// A stale or missing FFmpeg prefix must fail `--dry-run` with the encoders it
/// lacks named — the 2026-12 Windows minimal-FFmpeg incident must not ship.
#[test]
fn dry_run_names_the_encoders_a_thin_ffmpeg_prefix_lacks() {
    // Point the verb at an empty prefix so no real build prefix is consulted.
    let empty = std::env::temp_dir().join(format!("or-build-thin-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&empty);
    std::fs::create_dir_all(empty.join("bin")).unwrap();
    // A fake ffmpeg that lists only one encoder, and an ffprobe so the codec
    // scan is what fails.
    let fake = empty.join("bin").join(if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    });
    let probe = empty.join("bin").join(if cfg!(windows) {
        "ffprobe.exe"
    } else {
        "ffprobe"
    });
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(&fake, "#!/bin/sh\necho ' V..... h264    fake'\n").unwrap();
        std::fs::write(&probe, "#!/bin/sh\nexit 0\n").unwrap();
        let _ = std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755));
        let _ = std::fs::set_permissions(&probe, std::fs::Permissions::from_mode(0o755));
    }
    #[cfg(windows)]
    {
        std::fs::write(&fake, "echo V..... h264 fake\r\n").unwrap();
        std::fs::write(&probe, "exit /b 0\r\n").unwrap();
    }
    // The target must be the host's own: `--dry-run` is the preflight gate that
    // refuses a wrong-OS target before any codec scan.
    let host_target = if cfg!(target_os = "linux") {
        "deb"
    } else if cfg!(target_os = "macos") {
        "mac"
    } else {
        "windows"
    };
    let output = Command::new(env!("CARGO_BIN_EXE_or"))
        .args(["build", host_target, "--dry-run", "--json"])
        .env("FFMPEG_INSTALL_PREFIX", &empty)
        .output()
        .expect("run or");
    let _ = std::fs::remove_dir_all(&empty);
    // The codec scan is the check under test: a thin prefix must name the
    // encoders it lacks, and preflight must fail on it even when every tool is
    // present. The exit code depends on which other tools the test machine has,
    // so the assertion is on the preflight message itself.
    let document = parse_stdout(&output);
    let message = document["error"].as_str().unwrap_or("");
    // The prefix is thin either way: preflight must fail on it. On Unix the fake
    // ffmpeg really runs and the message names the missing encoder set; on
    // Windows a text file cannot be a `.exe` (os error 216), so the failure is
    // the prefix being rejected — the codec-list parse itself is pinned by the
    // unit test `missing_encoder_is_reported_and_forbidden_encoder_is_refused`.
    #[cfg(not(windows))]
    {
        assert!(
            message.contains("lacks the encoders"),
            "the thin prefix must name the missing encoders: {message}\n{}",
            String::from_utf8_lossy(&output.stdout)
        );
        let expected_encoder = match host_target {
            "deb" => "libx264",
            "mac" => "h264_videotoolbox",
            _ => "h264_mf",
        };
        assert!(message.contains(expected_encoder), "{message}");
    }
    #[cfg(windows)]
    {
        assert!(
            message.contains("preflight failed"),
            "a thin prefix must fail preflight: {message}"
        );
    }
    assert_eq!(document["status"], "fail");
    // A failed preflight must not exit 0: a consumer that only reads the exit
    // code must not mistake the failure for a pass.
    assert!(
        !output.status.success(),
        "a failed --dry-run preflight must exit non-zero, got success with: {document}"
    );
    let stages = document["stages"].as_array().unwrap();
    assert_eq!(stages[0]["status"], "fail");
    // The verb reported failure in its own document; that is the refusal a
    // caller (and `or_build_and_test.py`) acts on, whatever the shell saw.
    assert_eq!(document["status"], "fail");
}
