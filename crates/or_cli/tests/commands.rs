use serde_json::Value;
use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_or"))
        .args(args)
        .output()
        .expect("run or executable")
}

fn json(args: &[&str]) -> Value {
    let output = run(args);
    assert!(output.status.success());
    serde_json::from_slice(&output.stdout).expect("valid JSON output")
}

#[test]
fn version_has_human_and_json_output() {
    let human = run(&["version"]);
    assert!(human.status.success());
    assert!(String::from_utf8_lossy(&human.stdout).starts_with("Opencut Reinforced "));

    let value = json(&["version", "--json"]);
    assert_eq!(value["name"], "Opencut Reinforced");
    assert!(!value["version"].as_str().unwrap().is_empty());
    assert_eq!(value["core_api_version"], 1);
}

#[test]
fn health_has_human_and_json_output() {
    let human = run(&["health"]);
    assert!(human.status.success());
    assert_eq!(String::from_utf8_lossy(&human.stdout).trim(), "ok");

    assert_eq!(json(&["health", "--json"])["status"], "ok");
}

#[test]
fn capabilities_json_contains_only_bootstrap_capabilities() {
    let value = json(&["capabilities", "--json"]);
    let ids: Vec<_> = value["capabilities"]
        .as_array()
        .expect("capabilities array")
        .iter()
        .map(|capability| capability["id"].as_str().unwrap())
        .collect();

    assert_eq!(ids, ["core.app_info", "core.health", "core.capabilities"]);
}

#[test]
fn help_and_invalid_input_have_expected_exit_behavior() {
    let help = run(&["--help"]);
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("recovery <status|apply|discard>"));

    let unknown = run(&["timeline"]);
    assert!(!unknown.status.success());
    assert!(!String::from_utf8_lossy(&unknown.stderr).contains("panicked"));

    let invalid_option = run(&["health", "--yaml"]);
    assert!(!invalid_option.status.success());
    assert!(!String::from_utf8_lossy(&invalid_option.stderr).contains("panicked"));
}

/// A nested verb answers `--help` with its own usage line.
///
/// The mission asks for help on every nested verb, and this was missing: a verb
/// path with `--help` was parsed as an option by whatever verb it belonged to and
/// answered `unknown option: --help`. The line comes from the same static block
/// `or --help` prints, so a verb cannot be documented twice.
#[test]
fn a_nested_verb_answers_help_with_its_own_line() {
    for (path, expected) in [
        (
            vec!["timeline", "insert-clip", "--help"],
            "or timeline insert-clip --project",
        ),
        (
            vec!["workspace", "group", "--help"],
            "or workspace group --root",
        ),
        (
            vec!["export", "start", "--help"],
            "or export start --attach",
        ),
        (vec!["timeline", "set-clip-audio", "--help"], "--hum-hz"),
        (vec!["media", "add", "--help"], "or media add --project"),
    ] {
        let output = run(&path);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "{path:?} was refused: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            stdout.contains(expected),
            "{path:?} must describe itself, got:\n{stdout}"
        );
        // The point of a verb-scoped help is that it is scoped: the answer must
        // not be the whole CLI block.
        //
        // The sentinel must be a line that appears LITERALLY in the block. Two
        // earlier drafts were vacuous for this reason: "or recovery apply" and
        // "or motion validate" both appear nowhere, because the block writes
        // them as "or recovery <status|apply|discard>" and
        // "or motion <validate|inspect>". `or media clean-audio` is spelled out.
        assert!(
            !stdout.contains("or media clean-audio"),
            "{path:?} printed the whole usage block instead of its own verbs"
        );
    }
}

/// A verb that does not exist says so instead of printing the whole block.
#[test]
fn help_for_a_verb_the_cli_does_not_have_is_refused() {
    let output = run(&["timeline", "frobnicate", "--help"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("no help for `or timeline frobnicate`"),
        "the refusal must name the path: {stderr}"
    );
    assert!(
        !stderr.contains("or media clean-audio"),
        "a missing verb must not print every other verb"
    );
}

/// A group's help lists every verb under it, because that is what a person
/// asking about `or export --help` wants.
#[test]
fn help_for_a_group_lists_its_verbs() {
    let output = run(&["export", "--help"]);
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    for verb in [
        "or export formats",
        "or export start",
        "or export status",
        "or export cancel",
    ] {
        assert!(stdout.contains(verb), "`or export --help` must list {verb}");
    }
}
