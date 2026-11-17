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

/// The asset library answers with its licence facts, not just a label.
///
/// A library that printed "MIT" and stopped would leave a person shipping a
/// monetised video to work out the obligations themselves. The three facts that
/// change what may be shipped are what the JSON must carry.
#[test]
fn the_asset_library_reports_licence_facts_a_person_can_act_on() {
    let value = json(&["assets", "list", "--json"]);
    let entries = value["entries"].as_array().expect("entries");
    assert!(!entries.is_empty(), "the library must not be empty");
    for entry in entries {
        assert!(
            entry["licence"]
                .as_str()
                .is_some_and(|name| !name.is_empty()),
            "an entry with no licence name: {entry}"
        );
        assert!(
            entry["commercial_use"].is_boolean(),
            "commercial use must be answered, not omitted: {entry}"
        );
        assert!(
            entry["needs_credit"].is_boolean(),
            "whether a credit is owed must be answered: {entry}"
        );
        // An entry that requires a credit must carry the line, because the
        // credits verb is built from it.
        if entry["needs_credit"] == true {
            assert!(
                entry["attribution"]
                    .as_str()
                    .is_some_and(|line| !line.is_empty()),
                "an entry that requires credit must carry the line: {entry}"
            );
        }
    }
}

/// A search narrows, and a kind filter narrows by kind.
#[test]
fn the_asset_search_narrows_and_the_kind_filter_is_respected() {
    let everything = json(&["assets", "list", "--json"]);
    let narrowed = json(&["assets", "list", "--query", "whoosh", "--json"]);
    assert!(
        narrowed["count"].as_u64().unwrap() < everything["count"].as_u64().unwrap(),
        "a query must narrow the library"
    );
    assert_eq!(narrowed["entries"][0]["id"], "or-sfx-whoosh");

    let sounds = json(&["assets", "list", "--kind", "sound_effect", "--json"]);
    for entry in sounds["entries"].as_array().expect("entries") {
        assert_eq!(entry["kind"], "sound_effect");
    }

    let none = json(&["assets", "list", "--query", "nothing-matches", "--json"]);
    assert_eq!(none["count"], 0, "a search that finds nothing says zero");
}

/// The credits verb answers with the lines a project must print.
#[test]
fn credits_are_derived_from_the_assets_a_project_names() {
    let value = json(&[
        "assets",
        "credits",
        "--id",
        "or-sfx-tick,or-template-title-card",
        "--json",
    ]);
    let credits = value["credits"].as_array().expect("credits");
    assert_eq!(credits.len(), 2, "two assets owe two distinct lines");

    // The same asset twice owes one line, not two: a project that uses the same
    // tick in five places still prints one credit.
    let repeated = json(&[
        "assets",
        "credits",
        "--id",
        "or-sfx-tick,or-sfx-tick",
        "--json",
    ]);
    assert_eq!(
        repeated["count"], 1,
        "a repeated asset must not repeat its credit"
    );

    // An unknown id is a usage error, not a silent blank line in the credits.
    let unknown = run(&["assets", "credits", "--id", "no-such-asset", "--json"]);
    assert!(!unknown.status.success());
    assert!(
        String::from_utf8_lossy(&unknown.stdout).contains("no asset is named"),
        "the refusal must name the asset"
    );
}
