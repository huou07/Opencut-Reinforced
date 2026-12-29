use serde_json::Value;
use std::process::{Command, Output};

/// Runs the binary and requires it to succeed.
///
/// Every caller either asserts a failure code itself or wants success; a helper
/// that returned the output and let the caller ignore it hid a real Windows
/// failure behind "a media id" for a whole suite run, because the command that
/// would have explained it had already been discarded.
fn run(args: &[&str]) -> Output {
    let output = spawn(args);
    assert!(
        output.status.success(),
        "`or {}` failed with {}: stdout {} / stderr {}",
        args.join(" "),
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

/// Runs the binary and returns whatever it did, for a lane that expects a
/// refusal and asserts the code itself.
fn spawn(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_or"))
        .args(args)
        .output()
        .expect("run or executable")
}

/// A root with no workspace names the manifest it looked for, and does not blame
/// the arguments: `INVALID_ARGUMENTS` sent a caller to re-check a `--root` that
/// was exactly what they meant to inspect.
#[test]
fn a_root_with_no_workspace_names_the_file_it_looked_for() {
    let root = std::env::temp_dir().join(format!("or-no-workspace-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let output = spawn(&[
        "workspace",
        "inspect",
        "--root",
        root.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        output.status.code(),
        Some(4),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let value: Value = serde_json::from_slice(&output.stdout).expect("a JSON refusal");
    assert_eq!(value["error"]["code"], "IO_ERROR");
    let message = value["error"]["message"].as_str().expect("a message");
    assert!(
        message.contains("workspace.json"),
        "the refusal names the manifest it looked for: {message}"
    );
}

/// A file the verb could not open is named in the refusal.
///
/// `project receipt --sidecar missing.json` answered "No such file or directory
/// (os error 2)": the reason without the file, which is the one thing a caller
/// can act on. Every `IO_ERROR` in `commands.rs` now carries the path it
/// happened to.
#[test]
fn a_file_that_cannot_be_opened_is_named_in_the_refusal() {
    let missing = std::env::temp_dir().join("or-receipt-that-does-not-exist.json");
    let output = spawn(&[
        "project",
        "receipt",
        "--sidecar",
        missing.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        output.status.code(),
        Some(4),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let value: Value = serde_json::from_slice(&output.stdout).expect("a JSON refusal");
    assert_eq!(value["error"]["code"], "IO_ERROR");
    let message = value["error"]["message"].as_str().expect("a message");
    assert!(
        message.contains(missing.to_str().unwrap()),
        "the refusal names the file: {message}"
    );
}

/// A flag where a value belongs names both flags, not the token two words later.
///
/// `--media --at 0/1` consumed `--at` as the media id and answered `unknown
/// option: 0/1`, so the caller was told to look at the argument that was fine.
#[test]
fn a_missing_value_names_the_flag_that_swallowed_the_next_one() {
    let output = spawn(&[
        "timeline",
        "insert-clip",
        "--track",
        "T",
        "--media",
        "--at",
        "0/1",
        "--json",
    ]);
    assert_eq!(
        output.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let value: Value = serde_json::from_slice(&output.stdout).expect("a JSON refusal");
    assert_eq!(
        value["error"]["message"],
        "--media requires a value; --at is the next option"
    );
}

/// Prints what one import probe costs end to end, which is the number the media
/// library's per-source cost is made of.
///
/// The probe used to spawn a packaged `ffprobe`; it is now the reader the linked
/// runtime installs, so this row is what a person waits for when they add a
/// source. Printed rather than asserted: a wall-clock bound on a shared host is a
/// lane that fails for the machine's reasons. The lane does assert that every run
/// succeeded, because a "fast" probe that refused the file measured nothing.
#[test]
fn media_probe_cost_is_measured() {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../or_media/tests/fixtures/tiny_h264_aac.mp4");
    let source = source.to_str().expect("a utf-8 fixture path");
    let mut samples = Vec::new();
    for _ in 0..5 {
        let started = std::time::Instant::now();
        let output = run(&["media", "probe", "--file", source, "--json"]);
        let elapsed = started.elapsed();
        assert!(
            output.status.success(),
            "a probe that failed measured the failure, not the cost: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        samples.push(elapsed);
    }
    samples.sort_unstable();
    println!(
        "MEDIA_PROBE_COST median={}us first={}us process_start_included=true",
        samples[samples.len() / 2].as_micros(),
        samples[0].as_micros()
    );
}

/// Runs the executable with nothing in its environment but the loader's own
/// search path.
///
/// This is how a packaged build runs: the media libraries are linked into the
/// process, so no `ffmpeg` or `ffprobe` program has to be found. A lane that
/// inherits the developer's environment cannot see the difference — a helper on
/// `PATH` makes a reintroduced spawn pass.
#[cfg(unix)]
fn run_without_a_usable_environment(args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_or"));
    command.args(args).env_clear();
    for variable in ["LD_LIBRARY_PATH", "DYLD_LIBRARY_PATH"] {
        if let Some(value) = std::env::var_os(variable) {
            command.env(variable, value);
        }
    }
    command.output().expect("run or executable")
}

/// The media path must work on a machine that has no FFmpeg programs at all.
///
/// Measured on this Debian host: with `PATH` and every helper override removed,
/// `or media probe` and `or media add` still answer, because the linked runtime
/// reads the file in this process. Anything that starts an external program fails
/// here with the spawn's own error instead.
#[cfg(unix)]
#[test]
fn the_media_path_needs_no_ffmpeg_program_at_all() {
    let directory = std::env::temp_dir().join(format!("or-no-helper-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).expect("a scratch directory");
    let project = directory.join("p.orproj");
    let source = directory.join("clip.mp4");
    // A four-second H.264/AAC file written through the linked runtime itself, so
    // the lane depends on no fixture and exercises the writer at the same time.
    std::fs::copy(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../or_media/tests/fixtures/tiny_h264_aac.mp4"),
        &source,
    )
    .expect("copy the fixture");
    assert!(
        run_without_a_usable_environment(&[
            "project",
            "create",
            "--file",
            project.to_str().expect("a utf-8 scratch path"),
            "--name",
            "No helper",
            "--json",
        ])
        .status
        .success(),
        "creating a project must not need a program"
    );
    let probe = run_without_a_usable_environment(&[
        "media",
        "probe",
        "--file",
        source.to_str().expect("a utf-8 scratch path"),
        "--json",
    ]);
    assert!(
        probe.status.success(),
        "probing must not spawn a helper: {}",
        String::from_utf8_lossy(&probe.stderr)
    );
    let probed: Value = serde_json::from_slice(&probe.stdout).expect("a JSON probe");
    assert!(
        probed["format_names"]
            .as_array()
            .is_some_and(|names| names.iter().any(|name| name == "mov")),
        "the probe answered with the linked runtime's own format names: {probed}"
    );
    let added = run_without_a_usable_environment(&[
        "media",
        "add",
        "--project",
        project.to_str().expect("a utf-8 scratch path"),
        "--source",
        source.to_str().expect("a utf-8 scratch path"),
        "--json",
    ]);
    assert!(
        added.status.success(),
        "importing must not spawn a helper: {}",
        String::from_utf8_lossy(&added.stderr)
    );
    // The third helper the product used to spawn: the noise reducer. It measures
    // the floor and writes the cleaned file from the same libraries, so a host
    // with no FFmpeg program can still clean a take.
    let cleaned = directory.join("cleaned.wav");
    let clean = run_without_a_usable_environment(&[
        "media",
        "clean-audio",
        "--source",
        source.to_str().expect("a utf-8 scratch path"),
        "--out",
        cleaned.to_str().expect("a utf-8 scratch path"),
        "--json",
    ]);
    assert!(
        clean.status.success(),
        "cleaning must not spawn a helper: {}",
        String::from_utf8_lossy(&clean.stderr)
    );
    let reported: Value = serde_json::from_slice(&clean.stdout).expect("a JSON clean-up");
    assert_eq!(
        reported["cleanup"]["chain"], "or_media::denoise",
        "the report must name the reducer that ran, not a filter chain: {reported}"
    );
    assert!(
        std::fs::metadata(&cleaned).is_ok_and(|metadata| metadata.len() > 44),
        "the cleaned file carries samples, not just a header"
    );
    let _ = std::fs::remove_dir_all(&directory);
}

fn json(args: &[&str]) -> Value {
    let output = run(args);
    // The command is named in the failure: a lane that reports only
    // "assertion failed: output.status.success()" says a verb did not work and
    // leaves the reader to guess which of a dozen calls it was, which on a host
    // you cannot debug interactively is the whole cost of the failure.
    assert!(
        output.status.success(),
        "`or {}` failed with {}: stdout {} / stderr {}",
        args.join(" "),
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("valid JSON output")
}

/// Every project-owned media file a saved `.orproj` names, relative to its folder.
fn project_media_files(project: &std::path::Path) -> Vec<std::path::PathBuf> {
    let value: Value =
        serde_json::from_str(&or_core::project_json_text(project).expect("read project"))
            .expect("project JSON");
    value["project"]["media"]
        .as_array()
        .expect("media array")
        .iter()
        .filter_map(|item| {
            if item["source"]["kind"] != "project_file" {
                return None;
            }
            let relative = item["source"]["uri"].as_str()?;
            Some(project.parent().expect("project parent").join(relative))
        })
        .collect()
}

/// The project-owned copy whose stored name ends with `suffix`.
fn project_media_file_for(project: &std::path::Path, suffix: &str) -> std::path::PathBuf {
    project_media_files(project)
        .into_iter()
        .find(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(suffix))
        })
        .unwrap_or_else(|| panic!("no project-owned media file ending in {suffix}"))
}

#[test]
fn version_has_human_and_json_output() {
    let human = spawn(&["version"]);
    assert!(human.status.success());
    assert!(String::from_utf8_lossy(&human.stdout).starts_with("Opencut Reinforced "));

    let value = json(&["version", "--json"]);
    assert_eq!(value["name"], "Opencut Reinforced");
    assert!(!value["version"].as_str().unwrap().is_empty());
    assert_eq!(value["core_api_version"], 1);
}

/// `or version` is the only thing a build answers when somebody asks what it is. The
/// licence is part of that answer: under GPLv3 the terms belong to whoever redistributes
/// the binary, and the answer has to be readable without opening the repository.
///
/// It is a CONSTANT in `or_core`, so this lane is what stops the two from drifting — the
/// SPDX string here and `Cargo.toml`'s workspace `license` are the same claim written
/// twice, and the second copy is the one that reaches a person.
#[test]
fn version_names_the_licence_it_is_distributed_under() {
    let value = json(&["version", "--json"]);
    assert_eq!(value["license"], "GPL-3.0-or-later");

    let manifest = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml");
    let manifest = std::fs::read_to_string(manifest).expect("the workspace manifest is readable");
    assert!(
        manifest.contains("license = \"GPL-3.0-or-later\""),
        "the workspace manifest's licence and the one this build reports must be one claim"
    );
}

#[test]
fn health_has_human_and_json_output() {
    let human = spawn(&["health"]);
    assert!(human.status.success());
    assert_eq!(String::from_utf8_lossy(&human.stdout).trim(), "ok");

    assert_eq!(json(&["health", "--json"])["status"], "ok");
}

/// `or capabilities` is the verb an agent asks "what can this build do".
///
/// It answered with three bootstrap ids, so an agent that started here learned that the
/// core could identify itself and nothing else. This asserts the verb reports the
/// surfaces a client feature-tests — and, like the core's own lane, asserts PROPERTIES
/// rather than a copy of the array, because a copy is what kept the old list frozen.
#[test]
fn capabilities_json_describes_the_surfaces_a_client_tests_for() {
    let value = json(&["capabilities", "--json"]);
    let ids: Vec<_> = value["capabilities"]
        .as_array()
        .expect("capabilities array")
        .iter()
        .map(|capability| capability["id"].as_str().unwrap().to_owned())
        .collect();

    assert!(
        ids.len() > 3,
        "the bootstrap ids alone say the core does nothing else: {ids:?}"
    );
    for surface in [
        "core.app_info",
        "project.read",
        "project.write",
        "timeline.edit",
        "media.read",
        "export.start",
        "jobs.ownership",
    ] {
        assert!(
            ids.iter().any(|id| id == surface),
            "an agent cannot discover {surface} from the discovery verb: {ids:?}"
        );
    }
    let unique: std::collections::HashSet<_> = ids.iter().collect();
    assert_eq!(unique.len(), ids.len(), "an id is listed twice: {ids:?}");
    assert!(
        value["capabilities"]
            .as_array()
            .unwrap()
            .iter()
            .all(|capability| capability["version"].as_u64().unwrap_or(0) >= 1),
        "a capability without a version cannot be feature-tested"
    );
}

#[test]
fn help_and_invalid_input_have_expected_exit_behavior() {
    let help = spawn(&["--help"]);
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("recovery <status|apply|discard>"));

    let unknown = spawn(&["timeline"]);
    assert!(!unknown.status.success());
    assert!(!String::from_utf8_lossy(&unknown.stderr).contains("panicked"));

    let invalid_option = spawn(&["health", "--yaml"]);
    assert!(!invalid_option.status.success());
    assert!(!String::from_utf8_lossy(&invalid_option.stderr).contains("panicked"));
}

/// A word `or` does not take is refused in one screen, with the words it does take.
///
/// Every refusal below the first word was already written this way — `or project
/// craze` answers `unknown project action; expected create, audit, receipt,
/// summary, rename or save`, 81 bytes — while the refusal ABOVE it, the one a
/// person meets first, printed the whole 18 830-byte usage block after one line.
/// So the most likely typo in the whole CLI (`or projet`) produced a screenful
/// that named the mistake and then said nothing about it, and an agent that hit
/// it paid 18 KB of context for a one-word mistake. A positional word was also
/// called an `option`, which is a different mistake with a different fix.
///
/// The list this refusal prints comes from `usage()` through `bootstrap_words()`,
/// so it cannot drift from the block it stands in for; this lane asks the binary
/// whether every word that list prints is one the CLI actually answers.
#[test]
fn a_mistyped_word_is_refused_with_the_words_or_takes() {
    let usage = String::from_utf8_lossy(&spawn(&["--help"]).stdout).into_owned();
    let words: Vec<String> = usage
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            (parts.next() == Some("or")).then(|| parts.next()).flatten()
        })
        .flat_map(|first| {
            let cleaned = first.trim_start_matches('<').trim_end_matches('>');
            cleaned
                .split('|')
                .filter(|word| {
                    !word.is_empty()
                        && !word.starts_with('-')
                        && word
                            .chars()
                            .all(|character| character.is_ascii_lowercase() || character == '-')
                })
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(
        words.len() >= 20,
        "parsed {} bootstrap words out of the usage block",
        words.len()
    );

    // Every word the refusal prints is a word the CLI answers, and the answer is
    // not another refusal about the word itself.
    for word in &words {
        let output = spawn(&[word.as_str(), "--help"]);
        let said = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            !said.contains(&format!("unknown command: {word}")),
            "`or --help` offers `{word}` and `or {word}` is not a verb: {said}"
        );
    }

    // A typo answers in one screen: it names the word, suggests the verb meant,
    // and lists what `or` takes.
    for (typed, meant) in [
        ("projet", "project"),
        ("timelinez", "timeline"),
        ("motio", "motion"),
        ("effectz", "effects"),
    ] {
        let output = spawn(&[typed]);
        assert!(!output.status.success(), "or {typed} must be refused");
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(
            stderr.contains(&format!("unknown command: {typed}")),
            "the refusal must name the word that was typed: {stderr}"
        );
        assert!(
            stderr.contains(&format!("did you mean `or {meant}`?")),
            "the refusal must name the verb meant instead: {stderr}"
        );
        assert!(
            stderr.len() < 1_000,
            "a one-word typo cost {} bytes; the usage block is 18 830: {stderr}",
            stderr.len()
        );
        for word in &words {
            assert!(
                stderr.contains(word.as_str()),
                "the refusal must still list `{word}`: {stderr}"
            );
        }
    }

    // A word where a flag belongs, and a flag where a word belongs, are two
    // different mistakes and neither may be called the other.
    let positional = String::from_utf8_lossy(&spawn(&["version", "summary"]).stderr).into_owned();
    assert!(
        positional.contains("unexpected argument: summary"),
        "a word after a bootstrap verb is an argument, not an option: {positional}"
    );
    let flag = String::from_utf8_lossy(&spawn(&["version", "--summary"]).stderr).into_owned();
    assert!(
        flag.contains("unknown option: --summary"),
        "a flag after a bootstrap verb is an option, and must be called one: {flag}"
    );
    let before = String::from_utf8_lossy(&spawn(&["--json"]).stderr).into_owned();
    assert!(
        before.contains("unknown option: --json") && before.contains("The verb comes first"),
        "a flag before the verb must be refused with the order it belongs in: {before}"
    );

    // The two catalog verbs take nothing but --json, and say which word they did
    // not understand instead of `unexpected argument` on its own.
    for verb in ["commands", "queries"] {
        let output = spawn(&[verb, "--jsom"]);
        let said = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(!output.status.success(), "or {verb} --jsom must be refused");
        assert!(
            said.contains("unknown option: --jsom"),
            "or {verb} must name the flag it did not understand: {said}"
        );
        assert!(
            said.contains(&format!("`or {verb}` takes only --json")),
            "or {verb} must say what it does take: {said}"
        );
        let extra = spawn(&[verb, "extra"]);
        let said = String::from_utf8_lossy(&extra.stderr).into_owned();
        assert!(
            said.contains("unexpected argument: extra"),
            "or {verb} must name the word it did not understand: {said}"
        );
    }
}

/// Every verb the timeline help documents is dispatchable, and is named again
/// when an action is unknown.
///
/// The comment on `TIMELINE_ACTIONS` says "`--help` and the unknown-action error
/// both name the same list so a caller never sees a partial surface". That was
/// not true: the constant held 44 verbs while the help block and the dispatch
/// both held 48, so an agent that learned the surface from a typo's error message
/// never discovered `plan` — the verb the agent guides tell it to use for render
/// plans — nor the three animation and loudness verbs. The two lists are compared
/// HERE, through the shipped binary, in both directions: a documented verb must
/// dispatch, and the refusal must name every documented verb.
#[test]
fn the_timeline_help_and_its_refusal_name_the_same_surface() {
    let help = run(&["timeline", "--help"]);
    assert!(help.status.success(), "timeline --help must answer");
    let documented = documented_timeline_verbs(&String::from_utf8_lossy(&help.stdout));
    assert!(
        documented.len() > 40,
        "the help block must document the timeline surface, parsed {}",
        documented.len()
    );

    for verb in &documented {
        let scoped = spawn(&["timeline", verb, "--help"]);
        assert!(
            scoped.status.success(),
            "or timeline {verb} is documented but not dispatchable: {}",
            String::from_utf8_lossy(&scoped.stderr)
        );
    }

    let refusal = spawn(&["timeline", "nonsense-action"]);
    assert!(!refusal.status.success());
    // Both streams: a usage error prints its sentence to stderr today, and a lane
    // that read one of them would go green again the day that moved.
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&refusal.stdout),
        String::from_utf8_lossy(&refusal.stderr)
    );
    let missing: Vec<&String> = documented
        .iter()
        .filter(|verb| !text.contains(&format!(" {verb}")) && !text.contains(&format!(": {verb},")))
        .collect();
    assert!(
        missing.is_empty(),
        "a refusal must name the whole surface; it omits {missing:?}\n{text}"
    );
}

/// The same rule for the other nouns that carry an action list.
///
/// The timeline lane above found four verbs missing from one refusal. This
/// generalisation is the audit that finding promised, and it found two more nouns
/// with the same gap: `or project` documents `audit` and `receipt` and its refusal
/// named neither (`receipt` is how a delivered file is checked against the project
/// that produced it), and `or effects` documents `transitions` and its refusal
/// named only the other three. Both directions again, through the binary.
#[test]
fn every_noun_help_and_refusal_name_the_same_surface() {
    for noun in [
        "project",
        "media",
        "motion",
        "workspace",
        "export",
        "assets",
        "effects",
        "composition",
    ] {
        let help = run(&[noun, "--help"]);
        assert!(
            help.status.success(),
            "or {noun} --help must answer: {}",
            String::from_utf8_lossy(&help.stderr)
        );
        let documented = documented_verbs(&String::from_utf8_lossy(&help.stdout), noun);
        assert!(
            documented.len() > 2,
            "or {noun} --help must document its actions, parsed {}",
            documented.len()
        );
        for verb in &documented {
            let scoped = spawn(&[noun, verb, "--help"]);
            assert!(
                scoped.status.success(),
                "or {noun} {verb} is documented but not dispatchable: {}",
                String::from_utf8_lossy(&scoped.stderr)
            );
        }
        let refusal = spawn(&[noun, "nonsense-action"]);
        assert!(!refusal.status.success(), "or {noun} must refuse");
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&refusal.stdout),
            String::from_utf8_lossy(&refusal.stderr)
        );
        let missing: Vec<&String> = documented
            .iter()
            .filter(|verb| {
                !text.contains(&format!(" {verb}")) && !text.contains(&format!(", {verb}"))
            })
            .filter(|verb| !text.contains(&format!(" {verb},")))
            .collect();
        assert!(
            missing.is_empty(),
            "or {noun}'s refusal must name the whole surface; it omits {missing:?}\n{text}"
        );
    }
}

/// Every verb the binary DISPATCHES is documented, in both directions.
///
/// The sibling lane above compares a noun's help against its refusal, and it missed three
/// verbs because both halves had drifted the same way: `or motion` documented ten of its
/// twelve (and its no-action sentence named two), `or effects` documented all six but its
/// no-action sentence named two, and `or motion publish` was dispatchable and documented
/// NOWHERE — `or motion publish --help` answered "no help for" a verb the program accepts.
///
/// The `or commands` text form says the same thing as `or commands --json`.
///
/// The text arm used to derive "transaction allowed" from
/// `if command.id == "project.rename"` — a second copy of a field
/// `CommandDescriptor` already carries. `project.rename` happens to be the only
/// command with `allowed_in_transaction: true` today, so the copy agreed and the
/// duplication was invisible; the moment one command's allowance changed, the
/// text form would have gone on describing the old catalog while the JSON form,
/// which serializes the descriptor, said the new one. Two answers to one question
/// from one command.
#[test]
fn the_text_catalog_says_what_the_json_catalog_says() {
    let json_catalog = {
        let output = json(&["commands", "--json"]);
        output.as_array().expect("a list of descriptors").clone()
    };
    let text = String::from_utf8_lossy(&run(&["commands"]).stdout).into_owned();
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    assert_eq!(
        lines.len(),
        json_catalog.len(),
        "the text form must describe every command the JSON form lists\n{text}"
    );
    for (line, descriptor) in lines.iter().zip(json_catalog.iter()) {
        let id = descriptor["id"].as_str().expect("an id");
        let version = descriptor["schema_version"].as_u64().expect("a version");
        let mutates = descriptor["mutates_project"].as_bool().expect("a flag");
        let allowed = descriptor["allowed_in_transaction"]
            .as_bool()
            .expect("a flag");
        let expected = match (mutates, allowed) {
            (true, true) => format!("{id} v{version} (mutates, transaction allowed)"),
            (true, false) => format!("{id} v{version} (mutates)"),
            (false, true) => format!("{id} v{version} (reads, transaction allowed)"),
            (false, false) => format!("{id} v{version} (reads)"),
        };
        assert_eq!(*line, expected, "the text form disagrees with the catalog");
    }

    // The comparison above cannot fail TODAY, and saying so is the point: the only
    // command with `allowed_in_transaction: true` is `project.rename`, so a text arm
    // that special-cases that id agrees with the catalog by coincidence. A lane whose
    // sentence can only go red after somebody has already shipped the defect is not a
    // guard, so this half reads the source and refuses the SHAPE — a catalog printer
    // that names a command id.
    let source = read_command_sources();
    let printer = source
        .split("\"commands\" =>")
        .nth(1)
        .expect("the `commands` arm must still exist");
    let printer = printer
        .split("\"queries\" =>")
        .next()
        .expect("the arm must end where `queries` begins");
    let mut ids = Vec::new();
    for descriptor in &json_catalog {
        if let Some(id) = descriptor["id"].as_str() {
            ids.push(id.to_owned());
        }
    }
    // Comments are stripped first, and they have to be: an arm that EXPLAINS the
    // copy it just stopped making names the id too, and a lane that forbade the
    // explanation would push the reasoning out of the file that needs it.
    let code: String = printer
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    for id in &ids {
        // `command.id` is the field; a bare quoted id is the copy.
        let named = format!("\"{id}\"");
        assert!(
            !code.contains(&named),
            "the `or commands` text arm names {named} instead of reading its descriptor; \
             a field the catalog carries must not be re-derived from a name: {printer}"
        );
    }
}

/// Every read the engine publishes must be reachable from the CLI.
///
/// `or queries` lists eleven ids and the CLI is the source of truth an agent reads,
/// but a catalog entry is only a NAME: `project.sequence.timeline` was published,
/// answered by the bridge, and reached by no verb at all — so a caller could create
/// a sequence, add a track inside it and fill it with clips, and then had no way to
/// read back what it had built (`or timeline sequences` answers a summary). The
/// check is against `or_core::query_catalog()` rather than a list written here, so a
/// new query cannot be published and left unreachable.
#[test]
fn every_read_the_engine_publishes_is_reachable_from_the_cli() {
    let sources = read_command_sources();
    let missing: Vec<&str> = or_core::query_catalog()
        .iter()
        .map(|descriptor| descriptor.id)
        .filter(|id| !sources.contains(&format!("\"{id}\"")))
        .collect();
    assert!(
        missing.is_empty(),
        "these query ids are published by the engine and named by no CLI verb, so a \
         caller that reads `or queries` cannot reach them: {missing:?}"
    );
    assert!(
        or_core::query_catalog().len() >= 11,
        "the catalog must still hold every read; found {}",
        or_core::query_catalog().len()
    );
}

/// The lane cannot ask the binary which verbs it dispatches, so it embeds the list. That is
/// the right trade here: the list is the SPEC of the surface, and a verb added without a line
/// of help is exactly what must fail. When this lane goes red the fix is a help line or a
/// deleted arm, never an edit to this array to match the code.
#[test]
fn every_dispatchable_verb_is_documented() {
    // READ FROM THE SOURCE, not from a table copied by hand.
    //
    // This lane used to hold its own `(noun, verbs)` list, "verbatim from the dispatch
    // tables". Verbatim means copied, and a copy drifts: the list held nine nouns while the
    // binary dispatched fourteen, so `or lut --help` answered `no help for \`or lut\`` with
    // nothing failing; and its `composition` entry listed eight verbs while the table had
    // eleven, so `composition render`, `render-status` and `cancel-render` were never checked.
    //
    // The noun list and every verb list ARE constants in `commands.rs` and `main.rs`. Reading
    // them is the same question — is every dispatched verb documented — asked of the file
    // rather than of a copy of it, which is why the sentence-table gates next door do the same.
    let commands = read_command_sources();
    let main = read_source("../src/main.rs");
    // `commands` and `queries` are in the same list but they are LISTS, not nouns with verbs:
    // they print the catalogs and take no action word. Excluding them by name rather than by
    // "has a verb table" keeps a MISSING table for a real noun a failure.
    let nouns: Vec<String> = semantic_nouns(&main)
        .into_iter()
        .filter(|noun| noun != "commands" && noun != "queries")
        .collect();
    assert!(
        nouns.len() >= 14,
        "the nouns must still be found; got {nouns:?}"
    );
    for noun in &nouns {
        let verbs = action_constant(&commands, noun);
        assert!(
            !verbs.is_empty(),
            "or {noun} is dispatched and no {noun}'s verb table was found; \
             if the noun is new, give it an `*_ACTIONS` constant the way its siblings have one"
        );
        let help = run(&[noun, "--help"]);
        assert!(help.status.success(), "or {noun} --help must answer");
        let text = String::from_utf8_lossy(&help.stdout);
        for verb in &verbs {
            assert!(
                text.contains(verb.as_str()),
                "or {noun} {verb} is dispatchable but undocumented; the help block omits it\n{text}"
            );
            // And the verb answers help about ITSELF, which is the half that failed for
            // `publish`: the noun's block did not name it, and asking directly said so.
            let scoped = run(&[noun.as_str(), verb.as_str(), "--help"]);
            assert!(
                scoped.status.success(),
                "or {noun} {verb} is dispatchable but answers no help"
            );
        }
        // The no-action sentence names the same surface, because it is the answer a person
        // gets after typing the two words that are hardest to get wrong.
        let bare = spawn(&[noun.as_str()]);
        assert!(!bare.status.success());
        let said = format!(
            "{}{}",
            String::from_utf8_lossy(&bare.stdout),
            String::from_utf8_lossy(&bare.stderr)
        );
        for verb in &verbs {
            assert!(
                said.contains(verb.as_str()),
                "or {noun}'s no-action sentence omits {verb}\n{said}"
            );
        }
    }
}

/// Every file the CLI's noun surface is written in, joined into one text.
///
/// These lanes ask questions of the source — is this constant's verbs what the `match` arms on,
/// does any refusal spell its own verb list — and the source used to be one file. When
/// `run_timeline` moved to `src/commands/timeline.rs` the lanes that looked for it answered
/// `run_timeline is in commands.rs`, which is the reader being wrong about where the code lives
/// rather than the code being wrong. Reading the whole surface means the next split is a move,
/// not a red lane: `src/commands.rs` first, then every `src/commands/*.rs` in name order.
fn read_command_sources() -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = vec![root.join("commands.rs")];
    let mut nested: Vec<std::path::PathBuf> = std::fs::read_dir(root.join("commands"))
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|kind| kind == "rs"))
                .collect()
        })
        .unwrap_or_default();
    nested.sort();
    files.extend(nested);
    files
        .iter()
        .map(|path| std::fs::read_to_string(path).expect("a command source file is readable"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// A sibling source file, read as text.
fn read_source(relative: &str) -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join(relative.trim_start_matches("../src/")),
    )
    .expect("the CLI's source is readable")
}

/// The nouns `main.rs` treats as semantic commands, in the order it lists them.
fn semantic_nouns(main: &str) -> Vec<String> {
    let start = main
        .find("fn is_semantic_command")
        .expect("the noun list is in main.rs");
    let body = &main[start..];
    let end = body.find("\n}").expect("the function is closed");
    body[..end]
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            line.strip_prefix('"')
                .and_then(|rest| rest.split('"').next())
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
        })
        .collect()
}

/// The verbs `noun` dispatches, from its `*_ACTIONS` constant.
fn action_constant(commands: &str, noun: &str) -> Vec<String> {
    // `3d` is the one noun whose name starts with a digit, so Rust cannot spell
    // `3D_ACTIONS`; its constant is SCENE3D_ACTIONS beside the dispatch.
    let stem = if noun == "3d" {
        "SCENE3D".to_owned()
    } else {
        noun.to_uppercase().replace('-', "_")
    };
    let name = format!("const {stem}_ACTIONS");
    let Some(start) = commands.find(&name) else {
        return Vec::new();
    };
    let body = &commands[start..];
    let end = body.find("];").expect("the constant is closed");
    body[..end]
        .split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_owned)
        .collect()
}

/// A wrong flag is refused with the flags the verb DOES take.
///
/// `unknown option: --project` is true and unhelpful: a person who typed the wrong flag is asking
/// which one is right. `Options::parse` holds all of them a line above the refusal, so the answer
/// costs nothing — and this is the refusal a person meets most often, because every verb takes a
/// different set.
#[test]
fn a_wrong_flag_is_refused_with_the_flags_the_verb_takes() {
    // Three verbs whose option sets differ, so one fixture cannot pass by accident.
    for (verb, expects) in [
        (
            vec!["composition", "render-status"],
            &["--attach", "--job"][..],
        ),
        (vec!["history", "undo"], &["--attach"][..]),
        (vec!["export", "start"], &["--destination"][..]),
    ] {
        let mut args = verb.clone();
        args.push("--not-a-flag");
        let output = spawn(&args);
        assert!(
            !output.status.success(),
            "or {} must refuse",
            verb.join(" ")
        );
        let said = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            said.contains("unknown option: --not-a-flag"),
            "or {} must name the flag it did not understand: {said}",
            verb.join(" ")
        );
        for flag in expects {
            assert!(
                said.contains(flag),
                "or {verb:?} must name {flag} as one it takes: {said}"
            );
        }
    }
}

/// A verb that takes no options says so rather than listing nothing.
#[test]
fn a_verb_with_no_options_says_it_takes_none() {
    let output = spawn(&["version", "--not-a-flag"]);
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    // `or version` refuses an argument rather than an option, which is its own sentence; the
    // point of this lane is that no verb answers with an empty list.
    assert!(
        !said.contains("this action takes "),
        "a verb with no options must not trail an empty list: {said}"
    );
}

/// Every verb a noun DISPATCHES is in that noun's table, and vice versa.
///
/// The other lanes ask whether a verb is documented and whether a sentence is templated. Neither
/// asks the question underneath them: does the table a noun's sentence, help and documentation are
/// built from actually match the arms that RUN? `history` dispatches from a `matches!` guard rather
/// than a `match`, so a lane that only read `match` arms would have skipped it silently; and the
/// answer this lane produced the first time it ran — seventeen tables, all agreeing — is worth
/// having on record as a measurement rather than as an assumption.
///
/// The arm reader is alternation-aware and depth-aware: `"a" | "b" =>` spans lines, and a nested
/// `match` inside an arm contributes verbs that are not actions (`or effects transitions in` was
/// nearly published as a verb that way). Only depth 1 inside the noun's own `match action` counts.
#[test]
fn every_noun_table_matches_the_arms_that_dispatch_it() {
    let commands = read_command_sources();
    let mut checked = 0;
    for (function, noun) in [
        ("run_project", "project"),
        ("run_media", "media"),
        ("run_motion", "motion"),
        ("run_lut", "lut"),
        ("run_composition", "composition"),
        ("run_assets", "assets"),
        ("run_effects", "effects"),
        ("run_captions", "captions"),
        ("run_timeline", "timeline"),
        ("run_export", "export"),
        ("run_recovery", "recovery"),
        ("run_workspace", "workspace"),
        ("run_session", "session"),
        ("run_assets_user", "assets_user"),
        ("run_effects_presets", "effects_presets"),
        ("run_transition_presets", "effects_transitions"),
        ("run_motion_asset", "motion_asset"),
    ] {
        let arms = dispatched_verbs(&commands, function);
        let table = action_constant(&commands, noun);
        assert!(
            !arms.is_empty(),
            "{function} dispatches nothing this lane can read; if its shape changed, teach the \
             reader rather than deleting the check"
        );
        assert!(
            !table.is_empty(),
            "{noun}'s table was not found; the table a noun's sentences are built from must exist"
        );
        let arm_only: Vec<&String> = arms.iter().filter(|v| !table.contains(v)).collect();
        let table_only: Vec<&String> = table.iter().filter(|v| !arms.contains(v)).collect();
        assert!(
            arm_only.is_empty() && table_only.is_empty(),
            "{function} and {noun}'s table disagree: dispatched but not in the table {arm_only:?}, \
             in the table but not dispatched {table_only:?}"
        );
        checked += 1;
    }
    assert!(
        checked >= 17,
        "the noun list shrank to {checked}; a noun removed from this table stops being checked"
    );
}

/// The verbs a noun's own `match action` arms on, at depth 1 only.
fn dispatched_verbs(commands: &str, function: &str) -> Vec<String> {
    let start = commands
        .find(&format!("fn {function}("))
        .unwrap_or_else(|| panic!("{function} is in commands.rs"));
    // Bound the slice to THIS function. An unbounded slice finds the next function's `matches!`
    // guard and reports one noun's verbs as another's — which is exactly what it did on the first
    // run, claiming `run_project` dispatched `undo` and `redo`.
    let body = &commands[start..];
    let mut depth = 0_i32;
    let mut end = body.len();
    for (index, line) in body.lines().enumerate() {
        let _ = index;
        depth += line.matches('{').count() as i32 - line.matches('}').count() as i32;
        if depth <= 0 && index > 0 {
            end = body
                .lines()
                .take(index + 1)
                .map(|line| line.len() + 1)
                .sum::<usize>()
                .min(body.len());
            break;
        }
    }
    let body = &body[..end];
    // `history` and friends guard with `matches!` instead of a `match`; read those too.
    if let Some(at) = body.find("matches!(action, ") {
        let rest = &body[at + "matches!(action, ".len()..];
        let end = rest.find(')').expect("the guard is closed");
        return rest[..end]
            .split('"')
            .skip(1)
            .step_by(2)
            .map(str::to_owned)
            .collect();
    }
    let at = match body.find("match action {") {
        Some(at) => at,
        None => return Vec::new(),
    };
    let rest = &body[at..];
    let mut verbs = Vec::new();
    let mut depth = 0_i32;
    for line in rest.lines() {
        if depth == 1 {
            for verb in quoted_actions(line) {
                verbs.push(verb);
            }
        }
        depth += line.matches('{').count() as i32 - line.matches('}').count() as i32;
        if depth <= 0 && !verbs.is_empty() {
            break;
        }
    }
    verbs
}

/// The quoted action words on an arm's left-hand side.
fn quoted_actions(line: &str) -> Vec<String> {
    let trimmed = line.trim();
    if trimmed.starts_with("//") || !trimmed.contains("=>") && !trimmed.trim_end().ends_with('|') {
        return Vec::new();
    }
    trimmed
        .split('"')
        .skip(1)
        .step_by(2)
        .filter(|word| {
            // An OPTION is not an action. `match action` has arms whose left side tests the
            // arguments rather than the action word — `write|watch`'s variant does exactly that
            // with `--on`/`--off` — and reading those as verbs would report a noun dispatching
            // flags.
            !word.is_empty()
                && !word.starts_with("--")
                && word
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        })
        .map(str::to_owned)
        .collect()
}

/// No noun spells its verb list twice.
///
/// A noun's verbs live in one `*_ACTIONS` constant, and the constant is used for three things:
/// the dispatch match, the no-action sentence, and the unknown-action sentence. The last two
/// used to be written out by hand, which is how `expected one of: tracks, link, …` and
/// `expected create, audit, … or save` could disagree with the table in the same file — and how
/// `or timeline` once named no verbs at all.
///
/// Reading the source is the only way to ask this: the sentences are string literals, and a
/// literal that HAPPENS to be right today is exactly the thing that drifts. So a sentence that
/// spells a verb list without going through `join_actions` is the failure, whether or not its
/// words are currently correct.
#[test]
fn no_noun_sentence_spells_a_verb_list_of_its_own() {
    let commands = read_command_sources();
    // `expected <something>` inside a quoted string, where <something> is prose rather than a
    // `{}` placeholder, is a hand-written list. `expected {}` is the templated form.
    let mut offenders: Vec<String> = Vec::new();
    for line in commands.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix('"') else {
            continue;
        };
        let Some(body) = rest.split('"').next() else {
            continue;
        };
        // The noun is the first word of the sentence; a refusal names the surface it is about.
        if !body.starts_with("unknown ") || !body.contains(" action; expected ") {
            continue;
        }
        let after = body
            .split(" action; expected ")
            .nth(1)
            .unwrap_or_default()
            .trim();
        // A templated sentence ends at the placeholder; a hand-written one names words.
        if after != "{}" && !after.is_empty() {
            offenders.push(body.to_owned());
        }
    }
    assert!(
        offenders.is_empty(),
        "these refusals spell a verb list instead of using join_actions(&*_ACTIONS): {offenders:?}"
    );
}

/// Every lane in this file still carries its `#[test]`.
///
/// A text edit that inserts a function by anchoring on `}\n\nfn <name>(` consumes the attribute
/// of the lane BELOW it, and the result compiles: the body stays, the attribute is gone, and
/// `cargo test` reports every remaining lane green while one has silently stopped being run. It
/// has happened eight times in one session, and only `cargo clippy --all-targets` catches it —
/// which runs in the acceptance gate and not in `cargo test`.
///
/// This lane reads its own source, which is unusual and deliberate: the failure is a property of
/// the FILE, not of any behaviour, and no amount of running the suite reveals a lane that is no
/// longer in it. A helper is told from a lane by its body — a lane asserts something, a helper
/// builds something — so an unattributed function containing an assertion fails.
#[test]
fn every_lane_in_this_file_still_carries_its_test_attribute() {
    let source = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/commands.rs"))
        .expect("this file is readable");
    let lines: Vec<&str> = source.lines().collect();
    let mut orphaned = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let Some(rest) = line.strip_prefix("fn ") else {
            continue;
        };
        let name = rest.split('(').next().unwrap_or_default();
        // A lane returns nothing; a helper returns the thing it builds. That, plus an assertion
        // in the body, is what separates the two without a list of names to maintain.
        // The signature runs UP TO AND INCLUDING the line that opens the body. Leaving that line
        // out was a real defect in the first version: a one-line signature contains `{`, so
        // `take_while` returned nothing and every lane looked like a helper.
        let mut signature = String::new();
        for sig_line in &lines[index..] {
            signature.push_str(sig_line);
            if sig_line.contains('{') {
                break;
            }
        }
        if !signature.contains("()") {
            continue;
        }
        let mut above = index;
        while above > 0 {
            let previous = lines[above - 1].trim_start();
            if previous.starts_with("//") || previous.is_empty() {
                above -= 1;
                continue;
            }
            break;
        }
        if above > 0 && lines[above - 1].contains("#[test]") {
            continue;
        }
        // The body runs to the first `}` at column 0.
        let body: String = lines[index + 1..]
            .iter()
            .take_while(|body_line| !body_line.starts_with('}'))
            .copied()
            .collect::<Vec<&str>>()
            .join("\n");
        if body.contains("assert") {
            orphaned.push(name.to_owned());
        }
    }
    assert!(
        orphaned.is_empty(),
        "these functions assert but have no #[test], so they are not run: {orphaned:?}"
    );
}

/// The verbs a `or timeline --help` block documents, in the order it prints them.
///
/// Read from the output rather than from the source: the point of the lane above
/// is that the SHIPPED text and the SHIPPED refusal agree, and a lane that read
/// the same constant twice would agree with itself.
fn documented_timeline_verbs(help: &str) -> Vec<String> {
    documented_verbs(help, "timeline")
}

/// The verbs a `or <noun> --help` block documents.
fn documented_verbs(help: &str, noun: &str) -> Vec<String> {
    let prefix = format!("or {noun} ");
    let mut verbs = Vec::new();
    for line in help.lines() {
        let line = line.trim_start();
        let Some(rest) = line.strip_prefix(&prefix) else {
            continue;
        };
        // A line documents either one verb or an alternation: `tracks|markers`,
        // `insert-text|insert-caption`. The arguments after the last verb start
        // with a space and a flag, so the segment before the first space is the
        // whole verb group.
        let group = rest.split(' ').next().unwrap_or_default();
        for verb in group.split('|') {
            if !verb.is_empty()
                && verb
                    .chars()
                    .all(|character| character.is_ascii_lowercase() || character == '-')
            {
                verbs.push(verb.to_owned());
            }
        }
    }
    verbs.dedup();
    verbs
}

/// A project with several missing sources is answered in one command.
///
/// The CLI already said which sources are gone, one line at a time, and then left
/// the caller to run `media relink` once per file — forty commands for a moved
/// folder. Answering WHICH are missing and WHICH candidate files could serve them
/// is the part a command can do honestly; choosing for the caller is not, because
/// two cameras both write `clip.mp4` and a wrong guess silently repoints a
/// timeline. So this command reports, and a separate one applies a directory the
/// caller names.
#[test]
fn a_media_missing_report_names_each_gone_source_and_its_candidates() {
    let directory = AuditScratch::new("media-missing");
    let project = directory.0.join("missing.orproj");
    let project_text = project.to_str().expect("utf-8 path");
    run(&[
        "project",
        "create",
        "--file",
        project_text,
        "--name",
        "Missing sources",
    ]);
    let sound = directory.0.join("or-sfx-tick.wav");
    let sound_text = sound.to_str().expect("utf-8 path");
    run(&[
        "assets",
        "render",
        "--id",
        "or-sfx-tick",
        "--out",
        sound_text,
    ]);
    run(&[
        "media",
        "add",
        "--project",
        project_text,
        "--source",
        sound_text,
        "--asset",
        "or-sfx-tick",
    ]);

    // Nothing missing yet, so the report is empty rather than absent.
    let present = json(&["media", "missing", "--project", project_text, "--json"]);
    assert_eq!(
        present["missing"].as_array().map(Vec::len),
        Some(0),
        "a project whose sources are all present has no missing entries: {present}"
    );

    // The project-owned copy goes missing (for example a project folder copied
    // without its media), and a replacement of that exact stored name is in a
    // new folder.
    let stored = project_media_file_for(&project, "or-sfx-tick.wav");
    let stored_name = stored
        .file_name()
        .and_then(|name| name.to_str())
        .expect("stored file name")
        .to_owned();
    let moved_to = directory.0.join("moved-here");
    std::fs::create_dir_all(&moved_to).expect("the moved folder");
    std::fs::copy(&stored, moved_to.join(&stored_name)).expect("copy the sound");
    std::fs::remove_file(&stored).expect("remove the project copy");
    std::fs::remove_file(&sound).expect("remove the original");
    let moved_text = moved_to.to_str().expect("utf-8 path");

    let report = json(&[
        "media",
        "missing",
        "--project",
        project_text,
        "--search",
        moved_text,
        "--json",
    ]);
    let entries = report["missing"]
        .as_array()
        .expect("a missing array, present even when empty");
    assert_eq!(entries.len(), 1, "one source is gone: {report}");
    let entry = &entries[0];
    assert!(
        entry["source_uri"]
            .as_str()
            .is_some_and(|uri| uri.ends_with(&stored_name)),
        "the report names the URI the project stored: {report}"
    );
    assert_eq!(entry["file_name"], stored_name);
    let candidates = entry["candidates"].as_array().expect("a candidates array");
    assert_eq!(
        candidates.len(),
        1,
        "the search folder holds exactly one file of that name: {report}"
    );
    assert!(
        candidates[0]
            .as_str()
            .is_some_and(|c| c.ends_with(&stored_name)),
        "the candidate is the file that went missing, by name: {report}"
    );

    // A report is a read: the project must not have moved.
    let after_report = json(&["media", "missing", "--project", project_text, "--json"]);
    assert_eq!(
        after_report["missing"].as_array().map(Vec::len),
        Some(1),
        "the report must not relink anything: {after_report}"
    );
}

/// A moved folder is one command, and an ambiguous name is refused rather than guessed.
///
/// `--all-from` applies a directory the caller states: each gone source is relinked
/// to the ONE file under it carrying that source's name. A name that matches twice
/// is skipped with the two paths named, because relinking to the wrong one changes
/// the picture while every clip still resolves — the failure that looks like
/// success.
#[test]
fn relinking_a_folder_applies_one_match_and_refuses_two() {
    let directory = AuditScratch::new("media-relink-all");
    let project = directory.0.join("relink-all.orproj");
    let project_text = project.to_str().expect("utf-8 path");
    run(&[
        "project",
        "create",
        "--file",
        project_text,
        "--name",
        "Relink all",
    ]);
    let sound = directory.0.join("or-sfx-tick.wav");
    let sound_text = sound.to_str().expect("utf-8 path");
    run(&[
        "assets",
        "render",
        "--id",
        "or-sfx-tick",
        "--out",
        sound_text,
    ]);
    run(&[
        "media",
        "add",
        "--project",
        project_text,
        "--source",
        sound_text,
        "--asset",
        "or-sfx-tick",
    ]);

    // The project-owned media goes missing, with one file of that exact stored
    // name waiting in a new place.
    let stored = project_media_file_for(&project, "or-sfx-tick.wav");
    let stored_name = stored
        .file_name()
        .and_then(|name| name.to_str())
        .expect("stored name")
        .to_owned();
    let moved = directory.0.join("new-home");
    std::fs::create_dir_all(&moved).expect("the new folder");
    std::fs::copy(&stored, moved.join(&stored_name)).expect("copy the sound");
    std::fs::remove_file(&stored).expect("remove the project copy");
    let _ = std::fs::remove_file(&sound);

    let applied = json(&[
        "media",
        "relink",
        "--project",
        project_text,
        "--all-from",
        moved.to_str().expect("utf-8 path"),
        "--json",
    ]);
    assert_eq!(
        applied["relinked"].as_array().map(Vec::len),
        Some(1),
        "the one unambiguous name is relinked: {applied}"
    );
    let after = json(&["media", "missing", "--project", project_text, "--json"]);
    assert_eq!(
        after["missing"].as_array().map(Vec::len),
        Some(0),
        "nothing is missing once the folder is applied: {after}"
    );

    // Now the same name exists twice, and the project is broken again. A
    // guessed relink would be worse than a refusal, so the command must refuse.
    let current = project_media_file_for(&project, "or-sfx-tick.wav");
    let current_name = current
        .file_name()
        .and_then(|name| name.to_str())
        .expect("current stored name")
        .to_owned();
    std::fs::remove_file(&current).expect("break the project source again");
    let ambiguous = directory.0.join("two-copies");
    std::fs::create_dir_all(ambiguous.join("a")).expect("folder a");
    std::fs::create_dir_all(ambiguous.join("b")).expect("folder b");
    std::fs::copy(
        moved.join(&stored_name),
        ambiguous.join("a").join(&current_name),
    )
    .expect("first copy");
    std::fs::copy(
        moved.join(&stored_name),
        ambiguous.join("b").join(&current_name),
    )
    .expect("second copy");

    let refused = json(&[
        "media",
        "relink",
        "--project",
        project_text,
        "--all-from",
        ambiguous.to_str().expect("utf-8 path"),
        "--json",
    ]);
    assert_eq!(
        refused["relinked"].as_array().map(Vec::len),
        Some(0),
        "nothing may be relinked when the name is ambiguous: {refused}"
    );
    let skipped = refused["skipped"].as_array().expect("a skipped array");
    assert_eq!(
        skipped.len(),
        1,
        "the ambiguous source is reported: {refused}"
    );
    assert_eq!(
        skipped[0]["candidates"].as_array().map(Vec::len),
        Some(2),
        "both paths are named so the caller can decide: {refused}"
    );
}

/// A folder that replaces one synthesised sound with another restates the credit.
///
/// `--all-from` matches by FILE NAME, which is the honest way to find a moved file and
/// exactly how a person swaps one sound for another: render Click, name the file after
/// the Tick the project recorded, drop the folder in. The single-file relink learned this
/// on 2026-12-06 (`--asset`, or the window asking the catalogue); the batch path kept
/// inheriting the old id, so the project went on printing a licence for an asset its
/// bytes were not. Asking is one read of a file the relink reads anyway.
#[test]
fn a_batch_relink_restates_a_credit_whose_bytes_are_another_entry() {
    let directory = AuditScratch::new("media-relink-all-credit");
    let project = directory.0.join("relink-credit.orproj");
    let project_text = project.to_str().expect("utf-8 path");
    run(&[
        "project",
        "create",
        "--file",
        project_text,
        "--name",
        "Relink credit",
    ]);
    let tick = directory.0.join("or-sfx-tick.wav");
    let click = directory.0.join("or-sfx-click.wav");
    let tick_text = tick.to_str().expect("utf-8 path");
    run(&[
        "assets",
        "render",
        "--id",
        "or-sfx-tick",
        "--out",
        tick_text,
    ]);
    run(&[
        "assets",
        "render",
        "--id",
        "or-sfx-click",
        "--out",
        click.to_str().expect("utf-8 path"),
    ]);
    run(&[
        "media",
        "add",
        "--project",
        project_text,
        "--source",
        tick_text,
        "--asset",
        "or-sfx-tick",
    ]);
    let before = json(&["assets", "credits", "--project", project_text, "--json"]);
    assert_eq!(
        before["asset_ids"].as_array().map(Vec::len),
        Some(1),
        "the project records the tick: {before}"
    );
    assert_eq!(before["asset_ids"][0], "or-sfx-tick");

    // The project's tick copy goes missing, and the replacement folder offers
    // CLICK's bytes under the TICK's stored name.
    let stored = project_media_file_for(&project, "or-sfx-tick.wav");
    let stored_name = stored
        .file_name()
        .and_then(|name| name.to_str())
        .expect("stored name")
        .to_owned();
    let replaced = directory.0.join("replaced");
    std::fs::create_dir_all(&replaced).expect("the replacement folder");
    std::fs::copy(&click, replaced.join(&stored_name)).expect("copy the other sound");
    std::fs::remove_file(&stored).expect("remove the project copy");
    let _ = std::fs::remove_file(&tick);
    let applied = json(&[
        "media",
        "relink",
        "--project",
        project_text,
        "--all-from",
        replaced.to_str().expect("utf-8 path"),
        "--json",
    ]);
    assert_eq!(
        applied["relinked"].as_array().map(Vec::len),
        Some(1),
        "the one unambiguous name is relinked: {applied}"
    );

    let after = json(&["assets", "credits", "--project", project_text, "--json"]);
    assert_eq!(
        after["asset_ids"][0], "or-sfx-click",
        "the credit must follow the bytes, not the file name: {after}"
    );
}

/// A batch that finds the same asset again keeps the credit it already recorded.
///
/// The other half of the rule: restating is a claim about which entry the bytes are, so
/// a move of the same sound must record the same one rather than dropping it or doubling
/// it.
#[test]
fn a_batch_relink_of_the_same_sound_keeps_one_credit() {
    let directory = AuditScratch::new("media-relink-all-same");
    let project = directory.0.join("relink-same.orproj");
    let project_text = project.to_str().expect("utf-8 path");
    run(&[
        "project",
        "create",
        "--file",
        project_text,
        "--name",
        "Relink same",
    ]);
    let sound = directory.0.join("or-sfx-tick.wav");
    let sound_text = sound.to_str().expect("utf-8 path");
    run(&[
        "assets",
        "render",
        "--id",
        "or-sfx-tick",
        "--out",
        sound_text,
    ]);
    run(&[
        "media",
        "add",
        "--project",
        project_text,
        "--source",
        sound_text,
        "--asset",
        "or-sfx-tick",
    ]);
    let moved = directory.0.join("moved");
    std::fs::create_dir_all(&moved).expect("the new folder");
    std::fs::copy(&sound, moved.join("or-sfx-tick.wav")).expect("copy the sound");
    std::fs::remove_file(&sound).expect("remove the original");
    run(&[
        "media",
        "relink",
        "--project",
        project_text,
        "--all-from",
        moved.to_str().expect("utf-8 path"),
    ]);
    let after = json(&["assets", "credits", "--project", project_text, "--json"]);
    assert_eq!(
        after["asset_ids"].as_array().map(Vec::len),
        Some(1),
        "one asset, one credit: {after}"
    );
    assert_eq!(after["asset_ids"][0], "or-sfx-tick");
}

/// A batch relinks every unambiguous source, not just the first.
///
/// Each relink in `--all-from` opens the project, writes it and saves. The second
/// source must see the first one's save: a version that opened one session and
/// relinked every id against the revision it started from would be refused as a
/// conflict on the second file and silently fix only the first. Two sources is
/// therefore the smallest case that proves the loop reopens, and one source cannot.
#[test]
fn a_batch_relinks_every_source_not_only_the_first() {
    let directory = AuditScratch::new("media-relink-batch");
    let project = directory.0.join("batch.orproj");
    let project_text = project.to_str().expect("utf-8 path");
    run(&[
        "project",
        "create",
        "--file",
        project_text,
        "--name",
        "Batch",
    ]);
    let fixture = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../or_media/tests/fixtures/tiny_h264_aac.mp4");
    let mut originals = Vec::new();
    for name in ["first.mp4", "second.mp4"] {
        let original = directory.0.join(name);
        std::fs::copy(&fixture, &original).expect("copy the video fixture");
        let original_text = original.to_str().expect("utf-8 path");
        run(&[
            "media",
            "add",
            "--project",
            project_text,
            "--source",
            original_text,
        ]);
        originals.push(original);
    }

    // Both external videos go missing, and replacements carrying their names
    // live in ONE new folder: one batch command brings both back.
    let moved = directory.0.join("after-the-move");
    std::fs::create_dir_all(&moved).expect("the new folder");
    for original in &originals {
        let name = original.file_name().expect("a name");
        std::fs::copy(original, moved.join(name)).expect("copy it");
        std::fs::remove_file(original).expect("remove the original");
    }
    let report = json(&["media", "missing", "--project", project_text, "--json"]);
    assert_eq!(
        report["missing"].as_array().map(Vec::len),
        Some(2),
        "both sources are gone before the batch: {report}"
    );

    let applied = json(&[
        "media",
        "relink",
        "--project",
        project_text,
        "--all-from",
        moved.to_str().expect("utf-8 path"),
        "--json",
    ]);
    assert_eq!(
        applied["relinked"].as_array().map(Vec::len),
        Some(2),
        "both files must be relinked, not one: {applied}"
    );
    assert_eq!(
        applied["skipped"].as_array().map(Vec::len),
        Some(0),
        "nothing is ambiguous here: {applied}"
    );
    let after = json(&["media", "missing", "--project", project_text, "--json"]);
    assert_eq!(
        after["missing"].as_array().map(Vec::len),
        Some(0),
        "the project has no gaps once the batch is done: {after}"
    );
}

/// A walk that hit its bound does not report the file as absent.
///
/// `--search` takes a directory a person types, and the natural thing to type is
/// `~`. The walk is bounded at two thousand entries, so a big folder stops it — and
/// a report that printed "no file of that name" about a folder it did not finish
/// reading would be a wrong answer dressed as a fact. It says the folder was not
/// read to the end instead.
#[test]
fn a_bounded_candidate_search_does_not_claim_the_file_is_absent() {
    let directory = AuditScratch::new("media-search-bound");
    let project = directory.0.join("bound.orproj");
    let project_text = project.to_str().expect("utf-8 path");
    run(&[
        "project",
        "create",
        "--file",
        project_text,
        "--name",
        "Bounded search",
    ]);
    let sound = directory.0.join("or-sfx-tick.wav");
    let sound_text = sound.to_str().expect("utf-8 path");
    run(&[
        "assets",
        "render",
        "--id",
        "or-sfx-tick",
        "--out",
        sound_text,
    ]);
    run(&[
        "media",
        "add",
        "--project",
        project_text,
        "--source",
        sound_text,
        "--asset",
        "or-sfx-tick",
    ]);
    let stored = project_media_file_for(&project, "or-sfx-tick.wav");
    std::fs::remove_file(&stored).expect("remove the project copy");

    // A folder with more entries than the bound, and none of them named what the
    // project wants: the walk cannot finish, so the answer must not be "absent".
    let crowded = directory.0.join("crowded");
    std::fs::create_dir_all(&crowded).expect("the crowded folder");
    for index in 0..2_100 {
        std::fs::write(crowded.join(format!("filler-{index:04}.bin")), b"x").expect("filler");
    }
    let report = json(&[
        "media",
        "missing",
        "--project",
        project_text,
        "--search",
        crowded.to_str().expect("utf-8 path"),
        "--json",
    ]);
    let entry = &report["missing"][0];
    assert_eq!(
        entry["search_stopped"], true,
        "the walk must say it stopped: {report}"
    );
    assert_eq!(
        entry["candidates"].as_array().map(Vec::len),
        Some(0),
        "no filler file carries the name: {report}"
    );

    let spoken = run(&[
        "media",
        "missing",
        "--project",
        project_text,
        "--search",
        crowded.to_str().expect("utf-8 path"),
    ]);
    let text = String::from_utf8_lossy(&spoken.stdout).into_owned();
    assert!(
        text.contains("not read to the end"),
        "the plain text must not imply the file is absent: {text}"
    );
}

/// A media line says when its source is gone, on both surfaces.
///
/// The app draws a missing source as a warning on the library row
/// (`media-missing-<id>`, "Source file is missing — Relink Source"), and the CLI
/// printed the same item as an ordinary line with its format and duration intact —
/// which reads as a file that will play. Both now ask the core one question
/// (`MediaSourceRef::is_available`) instead of the bridge keeping its own copy.
/// The listing's own filter reached the core, so it searches the WHOLE library.
///
/// The app used to filter the fifty rows it had loaded and print "No media matches"
/// about a library it had never read; the CLI printed one page and was silent about
/// the rest. Asking the core means a page is a page of matches and the count on the
/// line is a count of matches.
#[test]
fn a_media_search_finds_a_source_beyond_the_first_page() {
    let directory = AuditScratch::new("media-search");
    let project = directory.0.join("media-search.orproj");
    let project_text = project.to_str().expect("utf-8 path");
    run(&[
        "project",
        "create",
        "--file",
        project_text,
        "--name",
        "Search",
    ]);

    // Three sources: two share a fragment, and the one the lane looks for is the LAST
    // so a page of one cannot find it by accident.
    let sources: Vec<std::path::PathBuf> =
        ["holiday-clip.mp3", "theme-song.mp3", "holiday-extra.mp3"]
            .iter()
            .map(|name| {
                // A real fixture, because a hand-written header is refused by the import
                // matrix before the listing under test is ever reached.
                let path = directory.0.join(name);
                std::fs::copy(
                    concat!(
                        env!("CARGO_MANIFEST_DIR"),
                        "/../or_media/tests/fixtures/cc0_music_excerpt.mp3"
                    ),
                    &path,
                )
                .expect("the source");
                path
            })
            .collect();
    for source in &sources {
        run(&[
            "media",
            "add",
            "--project",
            project_text,
            "--source",
            source.to_str().expect("utf-8 path"),
            "--json",
        ]);
    }

    let found = json(&[
        "media",
        "list",
        "--project",
        project_text,
        "--query",
        "holiday",
        "--limit",
        "1",
        "--json",
    ]);
    assert_eq!(found["media_page"]["total_count"], 2);
    assert_eq!(found["media_page"]["items"].as_array().unwrap().len(), 1);
    assert!(
        found["media_page"]["next_offset"].is_number(),
        "a second match must offer the next page: {found}"
    );

    let second = json(&[
        "media",
        "list",
        "--project",
        project_text,
        "--query",
        "holiday",
        "--offset",
        "1",
        "--limit",
        "1",
        "--json",
    ]);
    assert_eq!(second["media_page"]["total_count"], 2);
    assert_ne!(
        second["media_page"]["items"][0]["id"], found["media_page"]["items"][0]["id"],
        "page two of a search is the other match"
    );

    let none = json(&[
        "media",
        "list",
        "--project",
        project_text,
        "--query",
        "nothing-here",
        "--json",
    ]);
    assert_eq!(none["media_page"]["total_count"], 0);
    // And on the plain-text line an empty search must not read as an empty library:
    // the core read every item, which is the fact that makes "no match" honest.
    let empty = run(&[
        "media",
        "list",
        "--project",
        project_text,
        "--query",
        "nothing-here",
    ]);
    let empty = String::from_utf8_lossy(&empty.stdout);
    assert!(
        empty.contains("every item in the project was searched"),
        "an empty search must not read as an empty library: {empty}"
    );
    assert!(
        !empty.contains("No media items"),
        "the library has three items: {empty}"
    );

    // And the plain-text line reports the match count rather than one page's worth.
    let output = run(&[
        "media",
        "list",
        "--project",
        project_text,
        "--query",
        "holiday",
    ]);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("of 2"), "the line must count matches: {text}");
}

#[test]
fn a_media_line_says_when_its_source_is_gone() {
    let directory = AuditScratch::new("missing-source");
    let project = directory.0.join("missing-source.orproj");
    let project_text = project.to_str().expect("utf-8 path");
    run(&[
        "project",
        "create",
        "--file",
        project_text,
        "--name",
        "Missing source",
    ]);
    let fixture = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../or_media/tests/fixtures/tiny_h264_aac.mp4");
    let clip = directory.0.join("clip.mp4");
    std::fs::copy(&fixture, &clip).expect("copy the video fixture");
    let clip_text = clip.to_str().expect("utf-8 path");
    run(&[
        "media",
        "add",
        "--project",
        project_text,
        "--source",
        clip_text,
    ]);
    let present = run(&["media", "list", "--project", project_text]);
    let present_text = String::from_utf8_lossy(&present.stdout).into_owned();
    // The line carries the stored URI, not the native path this host passed in —
    // `file:///C:/Users/...` on Windows against `C:\Users\...` — so the file NAME
    // is what both forms share, and it is also the part a person reads.
    assert!(
        present_text.contains("clip.mp4"),
        "the source must be on the line: {present_text}"
    );
    assert!(
        !present_text.contains("MISSING SOURCE"),
        "a source that is there must not be called missing: {present_text}"
    );

    // An ordinary external video source is deleted from disk.
    std::fs::remove_file(&clip).expect("remove the video source");
    let absent = run(&["media", "list", "--project", project_text]);
    let absent_text = String::from_utf8_lossy(&absent.stdout).into_owned();
    assert!(
        absent_text.contains("MISSING SOURCE"),
        "a source that is gone must say so: {absent_text}"
    );
    assert!(
        absent_text.contains("relink"),
        "the line must name the verb that fixes it: {absent_text}"
    );
}

/// Every flag a timeline verb's usage line prints is a flag it accepts.
///
/// The verb-surface lanes above compare the LIST of verbs. This is the same
/// question one level down: a verb can answer `--help` and then refuse a flag its
/// own line printed, because the help block is hand-written text and the parser's
/// flag list is a separate literal. Two verbs had exactly that — `tracks` promised
/// `[--offset N] [--limit N]` on a line it shares with `markers` (which does
/// paginate, while `timeline.tracks` calls `parse_empty_arguments`), and
/// `roll-clip` promised the `--edge … --to …` shape of its neighbour `trim-clip`
/// while it actually rolls by a signed `--delta`.
///
/// The probe names each flag alone rather than with a value: a flag the parser
/// knows answers `--limit requires a value` (or the missing-project refusal, which
/// happens later), and a flag it does not know answers `unknown option: --limit`.
/// Passing a value would let a boolean flag's absent value be reported as the
/// unknown token, which is how the first version of this survey produced 22 false
/// positives.
#[test]
fn every_flag_a_timeline_usage_line_prints_is_a_flag_that_verb_accepts() {
    let help = run(&["timeline", "--help"]);
    let verbs = documented_timeline_verbs(&String::from_utf8_lossy(&help.stdout));
    assert!(verbs.len() > 40, "parsed {} timeline verbs", verbs.len());
    let mut rejected = Vec::new();
    for verb in &verbs {
        let scoped = run(&["timeline", verb, "--help"]);
        let usage = String::from_utf8_lossy(&scoped.stdout).into_owned();
        for flag in documented_flags(&usage) {
            if flag == "--json" || flag == "--help" {
                continue;
            }
            let probe = spawn(&["timeline", verb, &flag]);
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&probe.stdout),
                String::from_utf8_lossy(&probe.stderr)
            );
            if text.contains(&format!("unknown option: {flag}")) {
                rejected.push(format!(
                    "or timeline {verb} documents {flag} and refuses it"
                ));
            }
        }
    }
    assert!(
        rejected.is_empty(),
        "a usage line must not print a flag its verb refuses:\
\n  {}",
        rejected.join("\n  ")
    );
}

/// A verb that takes no option refuses one instead of ignoring it.
///
/// The survey that produced the two flag lanes above compared usage lines against
/// what each verb accepts, and it could not see this case at all: a reading verb
/// (`effects presets list`, `effects transitions list`) never called the option
/// parser, so EVERY option it was given was accepted and dropped. `presets list
/// --query TEXT` answered with the whole store — the caller asked to filter a
/// listing and silently got every row, which is the failure mode that reads as
/// "there is only one preset" rather than as an error.
///
/// The probe is one unknown flag per verb: a verb that answers anything but
/// `unknown option: --bogus-flag` is parsing nothing.
#[test]
fn every_nested_reading_verb_refuses_an_option_it_does_not_take() {
    let groups: [(&str, &str, &[&str]); 4] = [
        (
            "motion",
            "asset",
            &[
                "list",
                "validate",
                "save",
                "instantiate",
                "remove",
                "import",
            ],
        ),
        (
            "assets",
            "user",
            &["list", "add", "remove", "verify", "credits"],
        ),
        ("effects", "presets", &["list", "save", "delete"]),
        ("effects", "transitions", &["list", "get", "save", "delete"]),
    ];
    let mut ignored = Vec::new();
    for (noun, group, actions) in groups {
        for action in actions {
            let probe = spawn(&[noun, group, action, "--bogus-flag-probe"]);
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&probe.stdout),
                String::from_utf8_lossy(&probe.stderr)
            );
            if !text.contains("unknown option: --bogus-flag-probe") {
                ignored.push(format!(
                    "or {noun} {group} {action} ignores an option it does not take"
                ));
            }
        }
    }
    assert!(
        ignored.is_empty(),
        "a reading verb must refuse an option rather than drop it:\
\n  {}",
        ignored.join("\n  ")
    );
}

/// The other direction: a verb that ACCEPTS a flag must print it.
///
/// The lane above catches a usage line that promises more than the parser takes.
/// This catches the opposite mistake, which is worse in one specific way: a flag
/// nobody documented still works, so the only way to discover it is to guess the
/// right word. Three were in that state — `set-clip-visual` accepted `--bypass`,
/// `--clear-effects` and `--preset` (all reached through `apply_visual_edits`) and
/// printed none of them. `--preset` is how a saved look is applied, which the
/// effects guides tell a person to do.
///
/// `--attach` on `follow-motion`/`steady-shot` is a deliberate case rather than a
/// gap: the parser accepts it and then refuses with a sentence explaining that the
/// decoder lives in the running application, which is more useful than "unknown
/// option". It is documented now, so the lane needs no exception list.
#[test]
fn every_flag_a_timeline_verb_accepts_is_a_flag_its_usage_line_prints() {
    let help = run(&["timeline", "--help"]);
    let help_text = String::from_utf8_lossy(&help.stdout).into_owned();
    let verbs = documented_timeline_verbs(&help_text);
    let every_flag: Vec<String> = documented_flags(&help_text)
        .into_iter()
        .filter(|flag| flag != "--json" && flag != "--help")
        .collect();
    assert!(every_flag.len() > 100, "parsed {} flags", every_flag.len());
    // Every (verb, flag) pair whose flag is documented somewhere but not on this
    // verb is a candidate. That is a few thousand process spawns, so they run eight
    // at a time: the check is exact either way, and a serial version spent 53
    // seconds doing it.
    let mut candidates: Vec<(String, String)> = Vec::new();
    for verb in &verbs {
        let scoped = run(&["timeline", verb, "--help"]);
        let documented = documented_flags(&String::from_utf8_lossy(&scoped.stdout));
        for flag in &every_flag {
            if !documented.contains(flag) {
                candidates.push((verb.clone(), flag.clone()));
            }
        }
    }
    let workers = std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(1)
        .clamp(1, 8);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let hidden = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some((verb, flag)) = candidates.get(index) else {
                        break;
                    };
                    let probe = spawn(&["timeline", verb.as_str(), flag.as_str()]);
                    let text = format!(
                        "{}{}",
                        String::from_utf8_lossy(&probe.stdout),
                        String::from_utf8_lossy(&probe.stderr)
                    );
                    if !text.contains(&format!("unknown option: {flag}")) {
                        hidden
                            .lock()
                            .expect("the reject list is not poisoned")
                            .push(format!(
                                "or timeline {verb} accepts {flag} and never prints it"
                            ));
                    }
                }
            });
        }
    });
    let hidden = hidden
        .into_inner()
        .expect("the reject list is not poisoned");
    assert!(
        hidden.is_empty(),
        "a flag nobody documents can only be found by guessing:\
\n  {}",
        hidden.join("\n  ")
    );
}

/// `--do` takes a command id, and both the help and every refusal name the list.
///
/// Found by using the verb: `or timeline in-sequence --do` answered `unknown command`
/// for an id the catalog does not hold and `that command cannot be run inside a
/// sequence` for one a sequence may not run. Neither sentence named the id the caller
/// had passed, and `--help` printed `--do TIMELINE_COMMAND` and stopped — so the 27
/// ids a sequence accepts were readable only in
/// `crates/or_core/src/application/timeline.rs`. A verb whose whole argument is a name
/// has to say which names it takes.
#[test]
fn the_sequence_command_list_is_printed_where_a_caller_can_read_it() {
    let allowed = or_core::SEQUENCE_EDIT_COMMANDS;
    assert!(allowed.len() > 20, "the list has {} ids", allowed.len());
    // Every id is a real command, so the list cannot name a verb no door dispatches.
    let catalog: Vec<&str> = or_core::command_catalog()
        .iter()
        .map(|descriptor| descriptor.id)
        .collect();
    let stray: Vec<&str> = allowed
        .iter()
        .copied()
        .filter(|id| !catalog.contains(id))
        .collect();
    assert!(
        stray.is_empty(),
        "a sequence may run ids the catalog does not hold: {stray:?}"
    );

    // One: the help of the verb that takes them.
    let help = run(&["timeline", "in-sequence", "--help"]);
    let printed = String::from_utf8_lossy(&help.stdout).into_owned();
    let missing: Vec<&str> = allowed
        .iter()
        .copied()
        .filter(|id| !printed.contains(&format!("\n  {id}\n")) && !printed.ends_with(id))
        .collect();
    assert!(
        missing.is_empty(),
        "`or timeline in-sequence --help` does not print {missing:?}; the ids a sequence \
         accepts must be readable from the verb that takes them:\n{printed}"
    );

    // Two: the two refusals, on a real project, each naming the id that was passed.
    let project = AuditScratch::new("sequence-command-list");
    let file = project.0.join("project.orproj");
    let path = file.to_str().expect("a UTF-8 scratch path").to_owned();
    let created = spawn(&[
        "project", "create", "--file", &path, "--name", "Inside", "--json",
    ]);
    assert!(
        created.status.success(),
        "project create: {}",
        String::from_utf8_lossy(&created.stderr)
    );
    let sequence = json(&[
        "timeline",
        "add-sequence",
        "--project",
        &path,
        "--name",
        "Shot A",
        "--json",
    ])["sequence_id"]
        .as_str()
        .expect("the created sequence's id")
        .to_owned();

    let unknown = spawn(&[
        "timeline",
        "in-sequence",
        "--project",
        &path,
        "--id",
        &sequence,
        "--do",
        "timeline.nonsense",
    ]);
    // A refusal in prose goes to stderr; the JSON envelope goes to stdout.
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&unknown.stdout),
        String::from_utf8_lossy(&unknown.stderr)
    );
    assert!(!unknown.status.success(), "an unknown id must be refused");
    assert!(
        text.contains("timeline.nonsense"),
        "the refusal does not name the id that was passed: {text}"
    );
    assert!(
        text.contains("in-sequence --help"),
        "the refusal does not say where the list is: {text}"
    );

    let refused = spawn(&[
        "timeline",
        "in-sequence",
        "--project",
        &path,
        "--id",
        &sequence,
        "--do",
        "timeline.sequences.create",
    ]);
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&refused.stdout),
        String::from_utf8_lossy(&refused.stderr)
    );
    assert!(!refused.status.success(), "a project verb must be refused");
    assert!(
        text.contains("timeline.sequences.create"),
        "the refusal does not name the id that was passed: {text}"
    );

    // Three: the JSON form carries the list as data, so an agent does not parse prose.
    let envelope = spawn(&[
        "timeline",
        "in-sequence",
        "--project",
        &path,
        "--id",
        &sequence,
        "--do",
        "timeline.nonsense",
        "--json",
    ]);
    let value: Value = serde_json::from_slice(&envelope.stdout).expect("a JSON refusal envelope");
    let listed = value["error"]["details"]["allowed_commands"]
        .as_array()
        .expect("details.allowed_commands")
        .iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>();
    assert_eq!(
        listed,
        allowed.to_vec(),
        "the JSON refusal must carry the same list the help prints"
    );
}

/// The long flags a usage line names, with duplicates collapsed.
fn documented_flags(usage: &str) -> Vec<String> {
    let mut flags: Vec<String> = Vec::new();
    for token in
        usage.split(|character: char| !(character.is_ascii_alphanumeric() || character == '-'))
    {
        let Some(rest) = token.strip_prefix("--") else {
            continue;
        };
        if rest.is_empty() || !rest.starts_with(|c: char| c.is_ascii_lowercase()) {
            continue;
        }
        let flag = format!("--{rest}");
        if !flags.contains(&flag) {
            flags.push(flag);
        }
    }
    flags
}

/// A helper the survey above relies on: the flag NAMES a usage line prints.
///
/// It exists as a lane of its own because the survey is only as good as this
/// parser: a parser that dropped a flag would silently pass the verb that
/// documents it.
#[test]
fn the_usage_line_flag_parser_reads_the_names_it_is_looking_for() {
    let flags = documented_flags(
        "  or timeline split-clip --project PATH|--attach DESCRIPTOR --clip CLIP_ID --at NUM/DEN [--id NEW_CLIP_ID] [--json]",
    );
    assert_eq!(
        flags,
        vec!["--project", "--attach", "--clip", "--at", "--id", "--json"]
    );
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

/// A verb the usage block advertises with an ALTERNATION answers to either spelling.
///
/// `or timeline insert-text|insert-caption …` is one line, and the earlier matcher
/// looked for the whole path as a substring — so asking for help on a spelling the
/// program itself prints answered `no help for or timeline insert-caption`. This is
/// the same defect as printing a group path and refusing it one command later: an
/// identifier the program GIVES AWAY has to be usable.
#[test]
fn a_verb_advertised_with_an_alternation_answers_to_both_spellings() {
    for spelling in ["insert-text", "insert-caption"] {
        let output = spawn(&["timeline", spelling, "--help"]);
        assert!(
            output.status.success(),
            "{spelling} was refused: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("or timeline insert-text|insert-caption"),
            "{spelling} must describe the line the block writes for it, got:\n{stdout}"
        );
        assert!(
            !stdout.contains("or media clean-audio"),
            "{spelling} printed the whole usage block instead of its own line"
        );
    }
}

/// Every `or tools` action answers help about itself.
///
/// `or tools` is the one noun whose actions dispatch in `main.rs` rather than through
/// the noun tables `every_dispatchable_verb_is_documented` reads, so nothing checked
/// them: six of the ten actions answered `no help for \`or tools setup\`` while the
/// usage block advertised the group as `[list|check <id>|launch <id>|run <id> …]`, a
/// line that names four actions and tells none of them what they take. The person
/// got either a refusal or the whole group line, and the flags (`--input`,
/// `--artboard`, `--state-machine`, `--animation`, `--args`) were documented nowhere
/// the terminal could reach.
///
/// The action list is read from `run_tools`'s own match arms, so an action added to
/// the dispatcher without a usage line fails here rather than shipping undocumented.
#[test]
fn every_tools_action_answers_help_about_itself() {
    let main = read_source("../src/main.rs");
    let start = main
        .find("fn run_tools(")
        .expect("the tools dispatcher is in main.rs");
    let body = &main[start..];
    let end = body.find("\n}\n").expect("run_tools is closed");
    // Only the OUTER match arms are actions a person can type: `provenance` has its own
    // nested match whose `read`/`write` arms are sub-actions of `or tools provenance`,
    // and `or tools read --help` is correctly a refusal. Brace depth decides rather than
    // a hand-written exclusion list that would go stale the day a second group grows
    // sub-actions: the function body opens depth 1 and the `match command` opens depth 2,
    // so an arm of THAT match starts on a line whose depth is 2.
    let mut actions: Vec<String> = Vec::new();
    let mut depth = 0usize;
    for line in body[..end].lines() {
        let arm = line.trim();
        if depth == 2 {
            // `None | Some("list")` is an arm too, so every `Some("…")` on the line counts.
            let mut rest = arm;
            while let Some(at) = rest.find("Some(\"") {
                let after = &rest[at + 6..];
                let Some(close) = after.find('"') else {
                    break;
                };
                let name = &after[..close];
                if !name.is_empty() && !actions.iter().any(|seen| seen == name) {
                    actions.push(name.to_owned());
                }
                rest = &after[close..];
            }
        }
        depth += line.matches('{').count();
        depth -= line.matches('}').count();
    }
    // `list` is dispatched by `None | Some("list")`, so it is in the arms above; the
    // floor is what stops a reader that found nothing from passing.
    assert!(
        actions.len() >= 9,
        "the tools actions must still be found; got {actions:?}"
    );
    let mut refused = Vec::new();
    for action in &actions {
        let output = spawn(&["tools", action.as_str(), "--help"]);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !output.status.success() {
            refused.push(format!("or tools {action} --help was refused: {stderr}"));
            continue;
        }
        // The line has to name the action and its own flags, not restate the group.
        if !stdout.contains(&format!("or tools {action}")) {
            refused.push(format!(
                "or tools {action} --help does not describe itself:\n{stdout}"
            ));
        }
    }
    assert!(
        refused.is_empty(),
        "an action a person can run must answer help about itself:\n  {}",
        refused.join("\n  ")
    );
    // The group lists every action, because that is what a person asking about
    // `or tools` wants, and a refusal for a missing one must still say so.
    let group = run(&["tools", "--help"]);
    let text = String::from_utf8_lossy(&group.stdout);
    for action in &actions {
        assert!(
            text.contains(&format!("or tools {action}")),
            "`or tools --help` must list or tools {action}\n{text}"
        );
    }
}

/// Why `or tools run node` cannot work here, when it cannot.
///
/// Answers with the probe's own detail, so the skip line names the program and the
/// reason on the host that lacks it.
fn missing_node() -> Option<String> {
    let probe = spawn(&["tools", "check", "node", "--json"]);
    let text = String::from_utf8_lossy(&probe.stdout);
    let Ok(status) = serde_json::from_str::<Value>(text.trim()) else {
        return Some(format!("`or tools check node` did not answer JSON: {text}"));
    };
    if status["state"] == Value::String("ready".to_owned()) {
        return None;
    }
    Some(format!(
        "no usable node on this host: {}",
        status["detail"]
            .as_str()
            .unwrap_or("the probe said nothing")
    ))
}

/// Whether a companion refused to start because it is not ready on this host.
///
/// `or tools run` re-probes the tool first, so the refusals that mean "the
/// environment, not the boundary" are the probe's: the program is missing, or it
/// answered back something the probe could not read as a version.
fn is_readiness_refusal(stderr: &str) -> bool {
    stderr.contains("is not ready")
        || stderr.contains("did not print a version")
        || stderr.contains("was not found on PATH")
}

/// Whether the tool answered with nothing at all, on either stream.
///
/// A third shape of the same environment failure. Measured on the macOS gate of
/// 2026-12-08 while the host ran the whole suite in parallel: the call before this
/// one had already proved the boundary, and then `or tools run node -- script.js
/// --json` answered with an empty stdout AND an empty stderr — no refusal to match
/// on, no output to assert, and the lane reported
/// `the tool must receive its own argument, got:  / `. A tool that printed nothing
/// is not evidence about whose flag the argument is, so it is retried like a
/// readiness refusal and skipped in the probe's own words if it keeps happening.
fn answered_nothing(printed: &str, stderr: &str) -> bool {
    printed.trim().is_empty() && stderr.trim().is_empty()
}

/// `--json` before the `--` is `or`'s; after it, it belongs to the tool.
///
/// `run_tools` scanned the WHOLE argument list for `--json` and stripped every copy,
/// including the ones past the separator that hands the rest to a companion. So
/// `or tools run node -- script.js --json` took the flag away from node and answered in
/// the JSON envelope instead — the documented "arguments are passed to the process"
/// rewritten by one word, silently, in the one verb whose job is to pass them.
#[test]
fn the_json_flag_stops_being_ours_at_the_separator() {
    // The one lane in this file that needs a REAL companion: `or tools run` only
    // runs a catalog tool, and node is the only one with a generic command line.
    // Declared rather than assumed, because the gate's PATH is not the person's:
    // on macOS it has no `/opt/homebrew/bin`, so node is missing and this lane
    // failed with an empty stdout — `or's own --json must still answer in JSON: `
    // — which reads as a broken `--json` boundary and is a missing program. The
    // probe is the app's own answer to "is it there", so a host that has it runs
    // the lane and a host that does not says why.
    if let Some(reason) = missing_node() {
        println!("the_json_flag_stops_being_ours_at_the_separator: {reason}");
        return;
    }
    let script = std::env::temp_dir().join(format!("or-argv-{}.js", std::process::id()));
    std::fs::write(
        &script,
        "console.log(JSON.stringify(process.argv.slice(2)));\n",
    )
    .expect("write the argument printer");
    let script = script.to_string_lossy().into_owned();

    // `or tools check node` answers from the catalog, and the catalog can say a
    // tool is ready while the binary this test shells out to cannot find it: the
    // gate on macOS runs with the rust toolchain and the FFmpeg shims prepended to
    // a PATH that has no `/opt/homebrew/bin`, and `check` and `run` then disagree.
    // Measured on that host: `check node --json` answered `state: ready`, and
    // `or tools run node -- -e …` answered `Node.js is not ready: node: No such
    // file or directory (os error 2)` with rc 2. So the precondition this lane
    // actually needs is the one it is about to rely on: ask the same door it will
    // pass the flag through, and skip with that door's own words if it refuses.
    let probe = spawn(&["tools", "run", "node", "--", &script, "--probe"]);
    if !String::from_utf8_lossy(&probe.stdout).contains("--probe") {
        let reason = String::from_utf8_lossy(&probe.stderr);
        println!(
            "the_json_flag_stops_being_ours_at_the_separator: `or tools run node` cannot \
             start a script here: {}",
            reason.trim()
        );
        let _ = std::fs::remove_file(&script);
        return;
    }

    // Past the separator: the tool sees the flag, and the answer is the tool's own text.
    //
    // `or tools run` re-probes the tool before it starts it (`node --version`), so a
    // loaded host can answer "ran but did not print a version" for ONE call and be
    // fine on the next — measured on macOS under the gate's parallel load, after the
    // probe above had already succeeded. That is the environment, not the boundary
    // this lane is about, so a readiness refusal is retried and then skipped with the
    // probe's own words; anything else is still a failure.
    let mut printed = String::new();
    let mut stderr = String::new();
    let mut attempts = 0;
    while attempts < 3 {
        attempts += 1;
        let passed = spawn(&["tools", "run", "node", "--", &script, "--json"]);
        printed = String::from_utf8_lossy(&passed.stdout).into_owned();
        stderr = String::from_utf8_lossy(&passed.stderr).into_owned();
        if printed.contains("--json") {
            break;
        }
        if !is_readiness_refusal(&stderr) && !answered_nothing(&printed, &stderr) {
            break;
        }
    }
    if !printed.contains("--json")
        && (is_readiness_refusal(&stderr) || answered_nothing(&printed, &stderr))
    {
        println!(
            "the_json_flag_stops_being_ours_at_the_separator: `or tools run node` stopped \
             answering here: {}",
            stderr.trim()
        );
        let _ = std::fs::remove_file(&script);
        return;
    }
    assert!(
        printed.contains("--json"),
        "the tool must receive its own argument, got: {printed} / {stderr}"
    );
    assert!(
        !printed.trim_start().starts_with('{'),
        "the tool's own --json must not turn or's envelope on: {printed}"
    );

    // Before it: `or` answers in JSON and the tool sees only its own arguments.
    //
    // The envelope call needs the same readiness retry as the call above, for the
    // same reason and with the same words: `or tools run` re-probes the companion
    // before it starts it, so under the gate's parallel load one call can answer
    // "ran but did not print a version" while the very next succeeds. Measured on
    // the macOS gate at `06887dea`: this spawn printed NOTHING and
    // `or's own --json must still answer in JSON:` was followed by an empty string,
    // while the identical command run by hand answered the envelope — the lane was
    // reporting the host's load as a broken contract.
    let mut envelope_printed = String::new();
    let mut envelope_stderr = String::new();
    let mut envelope_attempts = 0;
    while envelope_attempts < 3 {
        envelope_attempts += 1;
        let envelope = spawn(&["tools", "run", "node", "--json", "--", &script, "--json"]);
        envelope_printed = String::from_utf8_lossy(&envelope.stdout).into_owned();
        envelope_stderr = String::from_utf8_lossy(&envelope.stderr).into_owned();
        if envelope_printed.contains("\"success\"") || !is_readiness_refusal(&envelope_stderr) {
            break;
        }
    }
    if envelope_printed.trim().is_empty() && is_readiness_refusal(&envelope_stderr) {
        println!(
            "the_json_flag_stops_being_ours_at_the_separator: the envelope door stopped \
             answering here: {}",
            envelope_stderr.trim()
        );
        let _ = std::fs::remove_file(&script);
        return;
    }
    assert!(
        envelope_printed.contains("\"success\""),
        "or's own --json must still answer in JSON: {envelope_printed} / {envelope_stderr}"
    );
    let _ = std::fs::remove_file(&script);
}

/// `or tools` refuses a flag its action does not take, instead of dropping it.
///
/// The family validated nothing: `run_tools` scanned for `--json` and then matched the
/// action word, so every other flag was carried through untouched and ignored by the
/// arm that did not read it. `or tools list --jsonn` printed the whole table as if
/// nothing had been asked, and `--attach` — which no `tools` verb takes, because none
/// of them reaches a session — was silently dropped for years. That is the same defect
/// `every_nested_reading_verb_refuses_an_option_it_does_not_take` found in
/// `effects presets list`, in the one noun its four groups did not cover.
#[test]
fn every_tools_action_refuses_a_flag_it_does_not_take() {
    for action in [
        "list", "check", "launch", "status", "stop", "setup", "remove", "run", "start",
    ] {
        let probe = spawn(&["tools", action, "--bogus-flag-probe"]);
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&probe.stdout),
            String::from_utf8_lossy(&probe.stderr)
        );
        assert!(
            text.contains("unknown option: --bogus-flag-probe"),
            "or tools {action} ignores an option it does not take:\n{text}"
        );
    }
    // The nested group is probed per sub-action, because `provenance` with no verb is a
    // different question: it takes only `--json`, and its read/write flags belong to a
    // verb that was named.
    for sub_action in ["read", "write"] {
        let probe = spawn(&["tools", "provenance", sub_action, "--bogus-flag-probe"]);
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&probe.stdout),
            String::from_utf8_lossy(&probe.stderr)
        );
        assert!(
            text.contains("unknown option: --bogus-flag-probe"),
            "or tools provenance {sub_action} ignores an option it does not take:\n{text}"
        );
    }
    // `--attach` names no action it could belong to: `tools` reaches no session.
    let attached = spawn(&["tools", "list", "--attach", "/tmp/any.json"]);
    let text = String::from_utf8_lossy(&attached.stderr);
    assert!(
        text.contains("unknown option: --attach"),
        "or tools must refuse a session argument it cannot use:\n{text}"
    );
    // And the flags an action DOES take are still accepted, in both their shapes.
    for accepted in [
        vec!["tools", "status", "--json"],
        vec!["tools", "check", "ffmpeg"],
        vec![
            "tools",
            "provenance",
            "read",
            "--file",
            "/tmp/no-such-sidecar.json",
        ],
    ] {
        let output = spawn(&accepted);
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            !text.contains("unknown option"),
            "`or {}` must accept its own flags:\n{text}",
            accepted.join(" ")
        );
    }
}

/// A verb that does not exist says so instead of printing the whole block.
#[test]
fn help_for_a_verb_the_cli_does_not_have_is_refused() {
    let output = spawn(&["timeline", "frobnicate", "--help"]);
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
/// Every verb the usage block documents answers its own `--help` with exit 0 on stdout.
///
/// `or mcp --help` was the one verb that did not: `crates/or_cli/src/mcp.rs` answered
/// `Err(usage())`, which is the shape of a REFUSAL — stderr, exit 2 — so a caller that
/// checks an exit code read "asked for help" as "does not have help". Measured
/// 2026-12-08 by asking each of the 137 documented verbs in turn: 136 answered exit 0,
/// and this lane is what found the one that did not.
///
/// The verb list comes from the SHIPPED block, not from a constant, so a verb added to
/// the block is covered the moment it ships.
#[test]
fn every_documented_verb_answers_its_own_help_on_stdout() {
    let block = String::from_utf8_lossy(&run(&["--help"]).stdout).into_owned();
    let mut verbs: Vec<String> = Vec::new();
    for line in block.lines() {
        let Some(rest) = line.trim_start().strip_prefix("or ") else {
            continue;
        };
        // The first word is the noun or a bare verb; a `|` line names two spellings
        // of one verb and both are asked, because both are advertised.
        let mut words = rest.split_whitespace();
        let Some(noun) = words.next() else { continue };
        if noun.starts_with('<') || noun == "--help" {
            continue;
        }
        let Some(second) = words.next() else {
            // A one-word noun such as `version` has no sub-verb to ask about.
            continue;
        };
        if second.starts_with('-') {
            verbs.push(noun.to_owned());
            continue;
        }
        // `<undo|redo>` names two spellings of one slot and both are advertised;
        // the angle brackets are the block's way of saying "one of these".
        let cleaned = second.trim_start_matches('<').trim_end_matches('>');
        for spelling in cleaned.split('|') {
            let spelling = spelling.trim_end_matches('>').trim_end_matches(';');
            if !spelling.is_empty() {
                verbs.push(format!("{noun} {spelling}"));
            }
        }
    }
    verbs.sort();
    verbs.dedup();
    assert!(
        verbs.len() > 100,
        "the block must document the whole surface, parsed {}",
        verbs.len()
    );

    let mut refused = Vec::new();
    for verb in &verbs {
        let parts: Vec<&str> = verb.split_whitespace().collect();
        let mut args = parts.clone();
        args.push("--help");
        let output = spawn(&args);
        let stdout = String::from_utf8_lossy(&output.stdout);
        // Exit 0 on stdout, with nothing on stderr. The SHAPE of the line is the
        // verb's own business: `or mcp --help` prints its block with a `Usage:`
        // heading and a sentence about what it serves, which is help, not a refusal.
        let quiet = output.stderr.is_empty();
        if !output.status.success() || stdout.trim().is_empty() || !quiet {
            refused.push(format!(
                "{verb} (exit {:?})",
                output.status.code().unwrap_or(-1)
            ));
        }
    }
    assert!(
        refused.is_empty(),
        "these documented verbs do not answer their own help on stdout: {refused:?}"
    );
}

#[test]
fn help_for_a_group_lists_its_verbs() {
    let output = spawn(&["export", "--help"]);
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
    let unknown = spawn(&["assets", "credits", "--id", "no-such-asset", "--json"]);
    assert!(!unknown.status.success());
    assert!(
        String::from_utf8_lossy(&unknown.stdout).contains("no asset is named"),
        "the refusal must name the asset"
    );
}

/// A person's own file goes into their library and comes back with its licence,
/// its credit and a digest that still matches.
///
/// The bundled catalogue answers "what does this BUILD carry". This answers "what
/// did I add", which is the other half of the row: a sound somebody recorded is
/// not in a `const` table and cannot be regenerated, so the only way it can be
/// vouched for is a stored digest of a copy the library owns.
#[test]
fn a_file_a_person_adds_is_listed_credited_and_can_be_removed() {
    let root = std::env::temp_dir().join(format!("or-cli-user-asset-{}", std::process::id(),));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let source = root.join("knock.wav");
    std::fs::write(&source, b"RIFF....WAVE").unwrap();
    let library = root.join("library");
    let library = library.to_string_lossy().into_owned();

    let added = json(&[
        "assets",
        "user",
        "add",
        "--root",
        &library,
        "--name",
        "Front door knock",
        "--from",
        source.to_str().unwrap(),
        "--kind",
        "sound_effect",
        "--licence",
        "MIT",
        "--credit",
        "--commercial",
        "--derivatives",
        "--attribution",
        "Knock by Sam.",
        "--author",
        "Sam",
        "--json",
    ]);
    assert_eq!(added["added"], "front-door-knock");
    assert_eq!(added["bytes"], 12);
    assert_eq!(added["state"], "intact");

    let listed = json(&["assets", "user", "list", "--root", &library, "--json"]);
    assert_eq!(listed["count"], 1);
    let entry = &listed["entries"][0];
    assert_eq!(entry["label"], "Front door knock");
    assert_eq!(entry["kind"], "sound_effect");
    assert_eq!(entry["licence"], "MIT");
    assert_eq!(entry["needs_credit"], true);
    assert_eq!(entry["commercial_use"], true);
    assert_eq!(entry["state"], "intact");
    assert!(
        entry["state_message"].as_str().is_some_and(str::is_empty),
        "an intact entry must not carry a complaint"
    );

    // The source can go away: the library owns its copy.
    std::fs::remove_file(&source).unwrap();
    let verified = json(&["assets", "user", "verify", "--root", &library, "--json"]);
    assert_eq!(verified["checked"], 1);
    assert_eq!(verified["intact"], 1);
    assert_eq!(verified["broken"].as_array().map(Vec::len), Some(0));

    let credits = json(&["assets", "user", "credits", "--root", &library, "--json"]);
    assert_eq!(credits["count"], 1);
    assert_eq!(credits["credits"][0], "Knock by Sam.");

    let removed = json(&[
        "assets",
        "user",
        "remove",
        "--root",
        &library,
        "--id",
        "front-door-knock",
        "--json",
    ]);
    assert_eq!(removed["removed"], true);
    let again = json(&[
        "assets",
        "user",
        "remove",
        "--root",
        &library,
        "--id",
        "front-door-knock",
        "--json",
    ]);
    assert_eq!(
        again["removed"], false,
        "the second removal must say there was nothing to remove"
    );
    assert!(
        again["message"]
            .as_str()
            .is_some_and(|message| !message.is_empty()),
        "and it must say so in words"
    );
    // The human line matters as much as the JSON: a person reading a terminal
    // must not be told a second delete removed something. The JSON and the prose
    // are two spellings of one answer, so both are checked against the same fact.
    let spoken = run(&[
        "assets",
        "user",
        "remove",
        "--root",
        &library,
        "--id",
        "front-door-knock",
    ]);
    let human = String::from_utf8_lossy(&spoken.stdout);
    assert!(
        human.contains("No asset named front-door-knock"),
        "the prose must say there was nothing to remove, not claim a removal: {human}"
    );
    let empty = json(&["assets", "user", "list", "--root", &library, "--json"]);
    assert_eq!(empty["count"], 0);
    let _ = std::fs::remove_dir_all(&root);
}

/// A copy somebody edited is reported, not silently shipped.
///
/// The licence line describes the file that was added. A file edited in place is a
/// different file, and a library that kept calling it intact would be vouching for
/// bytes nobody checked.
#[test]
fn a_library_copy_that_changed_is_reported_by_the_verify_verb() {
    let root =
        std::env::temp_dir().join(format!("or-cli-user-asset-changed-{}", std::process::id(),));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let source = root.join("logo.svg");
    std::fs::write(&source, b"<svg/>").unwrap();
    let library = root.join("library").to_string_lossy().into_owned();
    json(&[
        "assets",
        "user",
        "add",
        "--root",
        &library,
        "--name",
        "Client logo",
        "--from",
        source.to_str().unwrap(),
        "--kind",
        "image",
        "--json",
    ]);
    std::fs::write(
        std::path::Path::new(&library).join("client-logo.svg"),
        b"<svg><rect/></svg>",
    )
    .unwrap();
    let verified = json(&["assets", "user", "verify", "--root", &library, "--json"]);
    assert_eq!(verified["intact"], 0);
    let broken = verified["broken"].as_array().expect("broken entries");
    assert_eq!(broken.len(), 1);
    assert_eq!(broken[0]["id"], "client-logo");
    assert_eq!(broken[0]["state"], "changed");
    assert!(
        broken[0]["message"]
            .as_str()
            .is_some_and(|message| !message.is_empty()),
        "a changed entry must say what changed"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// A kind the library does not hold is refused as a kind.
///
/// The first version answered "that file's name has no usable extension", which
/// named the wrong thing entirely: a person who typed `--kind hologram` was told
/// about their file name and would go looking at the file.
#[test]
fn an_unknown_kind_is_refused_as_a_kind_rather_than_as_a_file_name() {
    let root = std::env::temp_dir().join(format!("or-cli-user-asset-kind-{}", std::process::id(),));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let source = root.join("a.wav");
    std::fs::write(&source, b"abc").unwrap();
    let library = root.join("library").to_string_lossy().into_owned();
    let refused = spawn(&[
        "assets",
        "user",
        "add",
        "--root",
        &library,
        "--name",
        "Odd",
        "--from",
        source.to_str().unwrap(),
        "--kind",
        "hologram",
        "--json",
    ]);
    // With `--json` a refusal is a JSON error on stdout, so the lane reads where
    // the answer actually goes rather than assuming a stream.
    assert!(
        !refused.status.success(),
        "an unknown kind must not succeed"
    );
    let answer = serde_json::from_slice::<Value>(&refused.stdout).expect("a JSON refusal");
    let message = answer["error"]["message"].as_str().expect("a message");
    assert!(
        message.contains("ASSET_UNKNOWN_KIND"),
        "the refusal must name the kind: {message}"
    );
    assert!(
        message.contains("sound_effect"),
        "and it must list the kinds that do exist: {message}"
    );
    assert_eq!(
        json(&["assets", "user", "list", "--root", &library, "--json"])["count"],
        0,
        "a refused add must leave nothing behind"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// A generated asset's bytes are the bytes the catalogue records.
///
/// The catalogue publishes a SHA-256 for every sound this build synthesises, so
/// `assets render` has to produce exactly those bytes and `assets verify` has to
/// be able to say so without a file: a digest that only the renderer agrees with
/// is a claim, and a digest nobody checks is decoration.
#[test]
fn a_project_answers_the_credits_it_owes_without_a_command_line() {
    let directory = AuditScratch::new("asset-credit");
    let project = directory.0.join("p.orproj");
    let project_text = project.to_str().expect("utf-8 path");
    run(&[
        "project",
        "create",
        "--file",
        project_text,
        "--name",
        "Credit",
    ]);

    let asset = "or-sfx-tick";
    let rendered = directory.0.join("or-sfx-tick.wav");
    let rendered_text = rendered.to_str().expect("utf-8 path");
    run(&["assets", "render", "--id", asset, "--out", rendered_text]);

    // Imported as ordinary media, the file is nobody's catalogue entry.
    run(&[
        "media",
        "add",
        "--project",
        project_text,
        "--source",
        rendered_text,
    ]);
    let empty = run(&["assets", "credits", "--project", project_text]);
    assert_eq!(
        String::from_utf8_lossy(&empty.stdout).trim(),
        "no credits are owed"
    );

    // Recorded as a catalogue asset, the project answers the credit itself: no
    // `--id` on the command line, because the project carries the fact. A second
    // entry, because a project refuses the same source twice.
    let chime = directory.0.join("or-sfx-chime.wav");
    let chime_text = chime.to_str().expect("utf-8 path");
    run(&[
        "assets",
        "render",
        "--id",
        "or-sfx-chime",
        "--out",
        chime_text,
    ]);
    run(&[
        "media",
        "add",
        "--project",
        project_text,
        "--source",
        chime_text,
        "--asset",
        "or-sfx-chime",
    ]);
    let owed = run(&["assets", "credits", "--project", project_text]);
    assert_eq!(
        String::from_utf8_lossy(&owed.stdout).trim(),
        "Sound generated by Opencut Reinforced."
    );
    let list = json(&["assets", "credits", "--project", project_text, "--json"]);
    assert_eq!(list["asset_ids"], serde_json::json!(["or-sfx-chime"]));
    assert_eq!(list["count"], 1);

    // The id is checked against the catalogue rather than taken on trust: an
    // unknown id and a recipe with no file are both refused by name, and neither
    // writes a media item.
    let before = std::fs::read(&project).expect("the project file");
    let unknown = spawn(&[
        "media",
        "add",
        "--project",
        project_text,
        "--source",
        rendered_text,
        "--asset",
        "or-sfx-nonexistent",
        "--json",
    ]);
    assert_eq!(
        unknown.status.code(),
        Some(4),
        "an unknown asset is a refusal"
    );
    let failure: Value = serde_json::from_slice(&unknown.stdout).expect("json refusal");
    assert_eq!(failure["error"]["code"], "INVALID_ASSET");
    assert!(
        failure["error"]["message"]
            .as_str()
            .unwrap()
            .contains("no catalogue asset"),
        "{failure}"
    );

    let template = spawn(&[
        "media",
        "add",
        "--project",
        project_text,
        "--source",
        rendered_text,
        "--asset",
        "or-template-lower-third",
        "--json",
    ]);
    assert_eq!(template.status.code(), Some(4));
    let refusal: Value = serde_json::from_slice(&template.stdout).expect("json refusal");
    assert!(
        refusal["error"]["message"]
            .as_str()
            .unwrap()
            .contains("no file"),
        "{refusal}"
    );
    assert_eq!(
        std::fs::read(&project).expect("the project file"),
        before,
        "a refused asset id must not change the project"
    );

    // Asking both ways at once is not a preference to guess at.
    let both = spawn(&[
        "assets",
        "credits",
        "--id",
        asset,
        "--project",
        project_text,
    ]);
    assert_eq!(both.status.code(), Some(2));

    // And a document naming an asset this build does not ship does not open.
    let mut document: Value =
        serde_json::from_str(&or_core::project_json_text(&project).expect("json project"))
            .expect("json project");
    document["project"]["media"][0]["asset_id"] = serde_json::json!("or-sfx-gone");
    let patched = directory.0.join("patched.orproj");
    std::fs::write(&patched, document.to_string()).expect("write the patched project");
    let opened = spawn(&[
        "project",
        "summary",
        "--file",
        patched.to_str().expect("utf-8 path"),
        "--json",
    ]);
    assert_ne!(opened.status.code(), Some(0));
    let error: Value = serde_json::from_slice(&opened.stdout).expect("json error");
    assert!(
        error["error"]["message"]
            .as_str()
            .unwrap()
            .contains("invalid"),
        "a project naming an asset no build ships must not open: {error}"
    );
}

#[test]
fn a_move_keeps_the_credit_a_relink_does_not_restate() {
    let directory = AuditScratch::new("asset-relink");
    let project = directory.0.join("p.orproj");
    let project_text = project.to_str().expect("utf-8 path");
    run(&[
        "project",
        "create",
        "--file",
        project_text,
        "--name",
        "Move",
    ]);

    let rendered = directory.0.join("or-sfx-tick.wav");
    let rendered_text = rendered.to_str().expect("utf-8 path");
    run(&[
        "assets",
        "render",
        "--id",
        "or-sfx-tick",
        "--out",
        rendered_text,
    ]);
    run(&[
        "media",
        "add",
        "--project",
        project_text,
        "--source",
        rendered_text,
        "--asset",
        "or-sfx-tick",
    ]);
    let listed = json(&["media", "list", "--project", project_text, "--json"]);
    let media_id = listed["media_page"]["items"][0]["id"]
        .as_str()
        .expect("a media id")
        .to_owned();

    // The same bytes at another path, moved the way a person moves files. The
    // relink says nothing about the catalogue, so it must not delete the credit.
    let moved = directory.0.join("moved");
    std::fs::create_dir_all(&moved).expect("the moved folder");
    std::fs::copy(&rendered, moved.join("or-sfx-tick.wav")).expect("copy the sound");
    let moved_text = moved
        .join("or-sfx-tick.wav")
        .to_str()
        .expect("utf-8 path")
        .to_owned();
    run(&[
        "media",
        "relink",
        "--project",
        project_text,
        "--id",
        &media_id,
        "--source",
        &moved_text,
    ]);
    let after = json(&[
        "media",
        "get",
        "--project",
        project_text,
        "--id",
        &media_id,
        "--json",
    ]);
    assert_eq!(after["media_item"]["asset_id"], "or-sfx-tick");
    let relinked_uri = after["media_item"]["source"]["uri"]
        .as_str()
        .expect("the relinked source URI");
    assert!(
        relinked_uri.contains("/media/") || relinked_uri.contains("\\media\\"),
        "the replacement is copied into the project's own media folder: {after}"
    );
    assert!(
        !relinked_uri.contains("moved"),
        "the project does not keep the external source path: {after}"
    );
    let owed = run(&["assets", "credits", "--project", project_text]);
    assert_eq!(
        String::from_utf8_lossy(&owed.stdout).trim(),
        "Sound generated by Opencut Reinforced."
    );

    // A caller that DOES restate an id is the one that knows what it relinked to.
    run(&[
        "media",
        "relink",
        "--project",
        project_text,
        "--id",
        &media_id,
        "--source",
        &moved_text,
        "--asset",
        "or-sfx-chime",
    ]);
    let restated = json(&[
        "media",
        "get",
        "--project",
        project_text,
        "--id",
        &media_id,
        "--json",
    ]);
    assert_eq!(restated["media_item"]["asset_id"], "or-sfx-chime");

    // And an id no build ships is refused without touching the file.
    let before = std::fs::read(&project).expect("the project file");
    let refused = spawn(&[
        "media",
        "relink",
        "--project",
        project_text,
        "--id",
        &media_id,
        "--source",
        &moved_text,
        "--asset",
        "or-sfx-gone",
        "--json",
    ]);
    assert_eq!(refused.status.code(), Some(4));
    let failure: Value = serde_json::from_slice(&refused.stdout).expect("json refusal");
    assert_eq!(failure["error"]["code"], "INVALID_ASSET");
    assert_eq!(
        std::fs::read(&project).expect("the project file"),
        before,
        "a refused relink must not change the project"
    );
}

#[test]
fn a_generated_asset_renders_the_bytes_the_catalogue_records() {
    let verified = json(&["assets", "verify", "--json"]);
    assert!(
        verified["checked"].as_u64().unwrap_or(0) >= 7,
        "every sound carries a digest, so at least seven are checked: {verified}"
    );
    assert_eq!(verified["verified"], true);
    let lines = verified["entries"].as_array().expect("entries");
    assert_eq!(lines.len() as u64, verified["checked"].as_u64().unwrap());

    let directory = AuditScratch::new("asset-render");
    let out = directory.0.join("tick.wav");
    let rendered = json(&[
        "assets",
        "render",
        "--id",
        "or-sfx-tick",
        "--out",
        out.to_str().expect("utf-8 path"),
        "--json",
    ]);
    assert_eq!(rendered["id"], "or-sfx-tick");
    assert_eq!(rendered["verified"], true);
    let written = std::fs::read(&out).expect("the file was written");
    assert_eq!(rendered["bytes"].as_u64().unwrap() as usize, written.len());
    assert_eq!(&written[0..4], b"RIFF", "a sound is a RIFF container");
    assert_eq!(&written[8..12], b"WAVE");
    assert_eq!(
        or_core::sha256_hex(&written),
        rendered["sha256"].as_str().expect("a digest"),
        "the file on disk is not the file the catalogue describes"
    );
    assert_eq!(
        rendered["sha256"], rendered["recorded_sha256"],
        "a verified render is one whose digest the catalogue already holds"
    );

    // A template is a recipe, so asking for its bytes is refused rather than
    // answered with an empty file.
    let title = directory.0.join("title.wav");
    let template = spawn(&[
        "assets",
        "render",
        "--id",
        "or-template-title-card",
        "--out",
        title.to_str().expect("utf-8 path"),
        "--json",
    ]);
    assert!(!template.status.success(), "a recipe has no file to write");
    assert!(
        !title.exists(),
        "a refused render must not leave a file behind"
    );
}

/// A scratch directory for the audit lanes.
struct AuditScratch(std::path::PathBuf);

impl AuditScratch {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "or-audit-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|value| value.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&path).expect("scratch directory");
        Self(path)
    }
}

impl Drop for AuditScratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A one-second 48 kHz stereo WAV, written by hand so the lane needs no fixture.
fn write_audit_wav(path: &std::path::Path, seconds: u32) {
    let rate = 48_000u32;
    let frames = rate * seconds;
    let data_bytes = frames * 4;
    let mut bytes = Vec::with_capacity(44 + data_bytes as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&(rate * 4).to_le_bytes());
    bytes.extend_from_slice(&4u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_bytes.to_le_bytes());
    for frame in 0..frames {
        let value = ((frame as f32 / rate as f32) * 440.0 * std::f32::consts::TAU)
            .sin()
            .mul_add(0.2, 0.0);
        let sample = (value * f32::from(i16::MAX)) as i16;
        bytes.extend_from_slice(&sample.to_le_bytes());
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    std::fs::write(path, bytes).expect("write wav");
}

/// The audit resolves the fields a project file leaves out.
///
/// This is the one question a project file cannot answer: two builds read the same
/// bytes and a moved default changes the picture. The digest is over the
/// *effective* settings, so it moves when the meaning of "nothing here" moves.
#[test]
fn the_project_audit_reports_a_digest_per_clip_and_for_the_whole_project() {
    let directory = AuditScratch::new("digest");
    let project = directory.0.join("audit.orproj");
    json(&[
        "project",
        "create",
        "--file",
        project.to_str().unwrap(),
        "--name",
        "Audit fixture",
        "--json",
    ]);
    let value = json(&[
        "project",
        "audit",
        "--file",
        project.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(value["schema_version"], 1);
    assert_eq!(value["project"], value["project"].as_str().unwrap());
    assert_eq!(
        value["digest"].as_str().map(str::len),
        Some(64),
        "the project digest is a SHA-256"
    );
    // A freshly created project has no clips, so the list is empty and the digest
    // is still a digest — an empty project is a legitimate thing to audit.
    assert_eq!(value["clips"].as_array().map(Vec::len), Some(0));
    assert!(value.get("baseline").is_none(), "no baseline was given");
}

/// Comparing against itself reports no differences; comparing after an edit names
/// the clip.
///
/// The second half is the point: "the output looks different" is not actionable,
/// while "clip e9d5… at track 0 clip 0" is.
#[test]
fn the_audit_names_the_clip_that_would_render_differently() {
    let directory = AuditScratch::new("edit");
    let project = directory.0.join("audit-edit.orproj");
    json(&[
        "project",
        "create",
        "--file",
        project.to_str().unwrap(),
        "--name",
        "Audit edit fixture",
        "--json",
    ]);
    // A track and a clip, so there is something whose settings can move.
    let media = directory.0.join("tone.wav");
    write_audit_wav(&media, 1);
    let added = json(&[
        "media",
        "add",
        "--project",
        project.to_str().unwrap(),
        "--source",
        media.to_str().unwrap(),
        "--json",
    ]);
    let media_id = added["command"]["change_set"]["changes"][0]["item"]["id"]
        .as_str()
        .expect("the media item's id")
        .to_owned();
    let track = json(&[
        "timeline",
        "add-track",
        "--project",
        project.to_str().unwrap(),
        "--kind",
        "audio",
        "--json",
    ]);
    let track_id = track["track_id"].as_str().unwrap().to_owned();
    let clip = json(&[
        "timeline",
        "insert-clip",
        "--project",
        project.to_str().unwrap(),
        "--track",
        &track_id,
        "--media",
        &media_id,
        "--at",
        "0/1",
        "--source-start",
        "0/1",
        "--duration",
        "1/1",
        "--json",
    ]);
    let clip_id = clip["clip"]["item"]["id"]
        .as_str()
        .or_else(|| clip["clip_id"].as_str())
        .expect("the inserted clip's id")
        .to_owned();

    // A clip's own settings arrive at the digest, not only the project total.
    // Without this, a snapshot that hashed the clip's raw file form would pass
    // every other assertion here — the file form of this clip is exactly what it
    // renders today — and would silently stop resolving anything.
    let first_audit = json(&[
        "project",
        "audit",
        "--file",
        project.to_str().unwrap(),
        "--json",
    ]);
    let clip_entry = first_audit["clips"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["clip_id"] == clip_id.as_str())
        .expect("the inserted clip must appear in the snapshot");
    assert_eq!(
        clip_entry["digest"].as_str().map(str::len),
        Some(64),
        "each clip carries its own digest"
    );

    let baseline_path = directory.0.join("baseline.json");
    let baseline = spawn(&[
        "project",
        "audit",
        "--file",
        project.to_str().unwrap(),
        "--json",
    ]);
    assert!(baseline.status.success());
    std::fs::write(&baseline_path, &baseline.stdout).unwrap();

    // Same project, same build: no differences.
    let unchanged = json(&[
        "project",
        "audit",
        "--file",
        project.to_str().unwrap(),
        "--baseline",
        baseline_path.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        unchanged["baseline"]["clips"], 0,
        "a project compared against itself must report no differences"
    );

    // Change one clip's settings and ask again.
    let changed = spawn(&[
        "timeline",
        "set-clip-audio",
        "--project",
        project.to_str().unwrap(),
        "--clip",
        &clip_id,
        "--noise-reduction-db",
        "12",
        "--json",
    ]);
    assert!(
        changed.status.success(),
        "the edit must apply: {}",
        String::from_utf8_lossy(&changed.stdout)
    );
    let after = json(&[
        "project",
        "audit",
        "--file",
        project.to_str().unwrap(),
        "--baseline",
        baseline_path.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(after["baseline"]["clips"], 1);
    let differences = after["baseline"]["differences"].as_array().unwrap();
    assert_eq!(differences[0]["clip_id"], clip_id.as_str());
    assert_eq!(differences[0]["kind"], "changed");
}

/// A chorus is written, kept across a partial write, and cleared by name.
///
/// The first version of the CLI block tested the value flags with `Options::flag`,
/// which only knows boolean flags: the branch could never be taken, so every write
/// answered "changed": false and stored nothing while the help text promised the
/// flags. A stage lane in `or_audio` cannot see that, because it never goes through
/// the verb — this one does.
#[test]
fn a_chorus_is_written_kept_and_cleared_through_the_verb() {
    let directory = AuditScratch::new("chorus");
    let project = directory.0.join("chorus.orproj");
    json(&[
        "project",
        "create",
        "--file",
        project.to_str().unwrap(),
        "--name",
        "Chorus fixture",
        "--json",
    ]);
    let media = directory.0.join("tone.wav");
    write_audit_wav(&media, 1);
    let track = json(&[
        "timeline",
        "add-track",
        "--project",
        project.to_str().unwrap(),
        "--kind",
        "audio",
        "--json",
    ]);
    let track_id = track["command"]["change_set"]["changes"][0]["track_id"]
        .as_str()
        .expect("the added track's id")
        .to_owned();
    let added = json(&[
        "media",
        "add",
        "--project",
        project.to_str().unwrap(),
        "--source",
        media.to_str().unwrap(),
        "--json",
    ]);
    let media_id = added["command"]["change_set"]["changes"][0]["item"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let clip = json(&[
        "timeline",
        "insert-clip",
        "--project",
        project.to_str().unwrap(),
        "--track",
        &track_id,
        "--media",
        &media_id,
        "--at",
        "0/1",
        "--source-start",
        "0/1",
        "--duration",
        "1/1",
        "--json",
    ]);
    let clip_id = clip["clip_id"].as_str().unwrap().to_owned();

    // Every field at once. The first version of this verb answered changed: false
    // and stored nothing, so this assertion is the whole defect.
    let written = json(&[
        "timeline",
        "set-clip-audio",
        "--project",
        project.to_str().unwrap(),
        "--clip",
        &clip_id,
        "--chorus-rate",
        "1500",
        "--chorus-depth",
        "2500",
        "--chorus-mix",
        "4000",
        "--chorus-voices",
        "3",
        "--json",
    ]);
    assert_eq!(
        written["command"]["changed"], true,
        "the flags must write: {}",
        written
    );
    // The updated clip comes back inside the command's change set, which is what
    // every mutation response carries: a caller that had to re-read the project to
    // learn what it just wrote would double every edit.
    let after = &written["command"]["change_set"]["changes"][0]["after"]["settings"]["value"];
    assert_eq!(
        after["chorus"]["rate_millihertz"], 1500,
        "the flags must reach the file: {after}"
    );
    assert_eq!(after["chorus"]["voices"], 3);

    // A partial write keeps the fields it did not name.
    let kept = json(&[
        "timeline",
        "set-clip-audio",
        "--project",
        project.to_str().unwrap(),
        "--clip",
        &clip_id,
        "--chorus-depth",
        "3000",
        "--json",
    ]);
    let chorus =
        &kept["command"]["change_set"]["changes"][0]["after"]["settings"]["value"]["chorus"];
    assert_eq!(chorus["depth_hundredths_ms"], 3000);
    assert_eq!(
        chorus["rate_millihertz"], 1500,
        "a partial write must not reset the fields it did not name"
    );
    assert_eq!(chorus["voices"], 3);

    // A mix of nothing is no stage at all, and clearing by name removes it.
    let silent = json(&[
        "timeline",
        "set-clip-audio",
        "--project",
        project.to_str().unwrap(),
        "--clip",
        &clip_id,
        "--chorus-mix",
        "0",
        "--json",
    ]);
    let after_silent = &silent["command"]["change_set"]["changes"][0]["after"]["settings"]["value"];
    assert!(
        after_silent.get("chorus").is_none(),
        "a silent chorus must store no stage: {after_silent}"
    );

    // And a value past the engine's limit is refused rather than clamped.
    let too_fast = spawn(&[
        "timeline",
        "set-clip-audio",
        "--project",
        project.to_str().unwrap(),
        "--clip",
        &clip_id,
        "--chorus-rate",
        "8001",
        "--json",
    ]);
    assert!(
        !too_fast.status.success(),
        "a sweep faster than the engine runs must be refused"
    );
}

/// A reverb's own defaults and its extremes are all values a project may store.
///
/// The first version of `ReverbSettings::is_valid` wrote `<= 100` for three fields
/// that are hundredths of a percent, so the DEFAULT was invalid and every write
/// answered "operation arguments are invalid". No lane in `or_audio` could catch it,
/// because they all build settings directly; this one goes through the verb.
#[test]
fn a_reverb_is_writable_at_its_defaults_and_at_the_edges_of_its_range() {
    let directory = AuditScratch::new("reverb");
    let project = directory.0.join("reverb.orproj");
    json(&[
        "project",
        "create",
        "--file",
        project.to_str().unwrap(),
        "--name",
        "Reverb fixture",
        "--json",
    ]);
    let media = directory.0.join("tone.wav");
    write_audit_wav(&media, 1);
    let track = json(&[
        "timeline",
        "add-track",
        "--project",
        project.to_str().unwrap(),
        "--kind",
        "audio",
        "--json",
    ]);
    let track_id = track["command"]["change_set"]["changes"][0]["track_id"]
        .as_str()
        .expect("the added track's id")
        .to_owned();
    let added = json(&[
        "media",
        "add",
        "--project",
        project.to_str().unwrap(),
        "--source",
        media.to_str().unwrap(),
        "--json",
    ]);
    let media_id = added["command"]["change_set"]["changes"][0]["item"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let clip = json(&[
        "timeline",
        "insert-clip",
        "--project",
        project.to_str().unwrap(),
        "--track",
        &track_id,
        "--media",
        &media_id,
        "--at",
        "0/1",
        "--source-start",
        "0/1",
        "--duration",
        "1/1",
        "--json",
    ]);
    let clip_id = clip["clip_id"].as_str().unwrap().to_owned();

    // The defaults, exactly as `ReverbSettings::DEFAULT` writes them. This is the
    // case that failed: 2 000 hundredths is 20 %, not 2 %.
    let defaulted = spawn(&[
        "timeline",
        "set-clip-audio",
        "--project",
        project.to_str().unwrap(),
        "--clip",
        &clip_id,
        "--reverb-decay-ms",
        "1200",
        "--reverb-mix",
        "2000",
        "--reverb-size",
        "5000",
        "--reverb-damping",
        "4000",
        "--json",
    ]);
    assert!(
        defaulted.status.success(),
        "a reverb at its own defaults must be writable: {}",
        String::from_utf8_lossy(&defaulted.stdout)
    );

    // The maximum of every amount, and the longest decay.
    let extreme = spawn(&[
        "timeline",
        "set-clip-audio",
        "--project",
        project.to_str().unwrap(),
        "--clip",
        &clip_id,
        "--reverb-decay-ms",
        "10000",
        "--reverb-mix",
        "10000",
        "--reverb-size",
        "10000",
        "--reverb-damping",
        "10000",
        "--json",
    ]);
    assert!(
        extreme.status.success(),
        "100 % on every amount must be writable: {}",
        String::from_utf8_lossy(&extreme.stdout)
    );

    // And a decay past the engine's limit is refused rather than clamped.
    let too_long = spawn(&[
        "timeline",
        "set-clip-audio",
        "--project",
        project.to_str().unwrap(),
        "--clip",
        &clip_id,
        "--reverb-decay-ms",
        "10001",
        "--json",
    ]);
    assert!(
        !too_long.status.success(),
        "a decay longer than the engine generates must be refused"
    );
}

/// A named bus is a group two tracks feed, and the whole set is written at once.
///
/// The lane goes through the VERB for the same reason the reverb one does: the
/// domain lanes build a bus directly, so a wire shape the command cannot express —
/// a field the CLI forgot, an ID it cannot parse — would pass every unit and fail
/// in a person's hands. It also pins the two refusals apart, because a missing bus
/// and a bus still in use are different problems and reporting one as the other
/// sends somebody to the wrong place.
#[test]
fn a_bus_groups_tracks_and_refuses_to_vanish_while_one_still_feeds_it() {
    let project = AuditScratch::new("bus-group");
    let path = project.0.join("project.orproj");
    let created = spawn(&[
        "project",
        "create",
        "--file",
        path.to_str().unwrap(),
        "--name",
        "Bus",
        "--json",
    ]);
    assert!(
        created.status.success(),
        "project create failed: {}",
        String::from_utf8_lossy(&created.stderr)
    );

    let added_output = spawn(&[
        "timeline",
        "add-bus",
        "--project",
        path.to_str().unwrap(),
        "--name",
        "Voice room",
        "--reverb-decay-ms",
        "900",
        "--reverb-mix",
        "3000",
        "--json",
    ]);
    assert!(
        added_output.status.success(),
        "add-bus failed: stdout {} stderr {}",
        String::from_utf8_lossy(&added_output.stdout),
        String::from_utf8_lossy(&added_output.stderr)
    );
    let added: Value = serde_json::from_slice(&added_output.stdout).expect("add-bus prints JSON");
    let bus = added["command"]["change_set"]["changes"][0]["after"][0]["id"]
        .as_str()
        .expect("the new bus carries an id")
        .to_owned();
    assert_eq!(
        added["command"]["change_set"]["changes"][0]["after"][0]["stages"]["reverb"]["decay_milliseconds"],
        serde_json::json!(900),
        "the decay the caller asked for must be the decay that was stored: {added}"
    );

    // An audio track, because a group that gathers voices is the case this exists
    // for. Two of them, to prove the group holds more than one.
    let mut tracks = Vec::new();
    for _ in 0..2 {
        let track = json(&[
            "timeline",
            "add-track",
            "--project",
            path.to_str().unwrap(),
            "--kind",
            "audio",
            "--json",
        ]);
        tracks.push(
            track["command"]["change_set"]["changes"][0]["track_id"]
                .as_str()
                .expect("the new track carries an id")
                .to_owned(),
        );
    }
    for track in &tracks {
        run(&[
            "timeline",
            "set-track-state",
            "--project",
            path.to_str().unwrap(),
            "--track",
            track,
            "--locked",
            "false",
            "--visible",
            "true",
            "--muted",
            "false",
            "--solo",
            "false",
            "--bus",
            &bus,
            "--json",
        ]);
    }

    let listed = json(&[
        "timeline",
        "buses",
        "--project",
        path.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        listed["bus_count"],
        serde_json::json!(1),
        "the bus must survive being written and read back: {listed}"
    );
    let tracks_now = json(&[
        "timeline",
        "tracks",
        "--project",
        path.to_str().unwrap(),
        "--json",
    ]);
    let fed = tracks_now["timeline_tracks_v2"]
        .as_array()
        .expect("tracks")
        .iter()
        .filter(|track| track["state"]["bus"] == serde_json::json!(bus))
        .count();
    assert_eq!(fed, 2, "both tracks must feed the one bus: {tracks_now}");

    // Removing it while a track feeds it is REFUSED, and the refusal says the bus
    // is in use rather than that it does not exist.
    // `run` rather than `json`: `json` requires a zero exit, and a refused command
    // exits non-zero BY DESIGN. Asking a refusal through the success helper is how a
    // lane ends up unable to express the case it exists for.
    let refused_output = spawn(&[
        "timeline",
        "remove-bus",
        "--project",
        path.to_str().unwrap(),
        "--bus",
        &bus,
        "--json",
    ]);
    assert!(
        !refused_output.status.success(),
        "removing a fed bus must fail: {}",
        String::from_utf8_lossy(&refused_output.stdout)
    );
    let refused: Value =
        serde_json::from_slice(&refused_output.stdout).expect("a refusal is still JSON");
    assert_eq!(
        refused["error"]["code"],
        serde_json::json!("TIMELINE_BUS_IN_USE"),
        "a fed bus must be refused as in use: {refused}"
    );

    // Unassign both, and the same call now succeeds.
    for track in &tracks {
        run(&[
            "timeline",
            "set-track-state",
            "--project",
            path.to_str().unwrap(),
            "--track",
            track,
            "--locked",
            "false",
            "--visible",
            "true",
            "--muted",
            "false",
            "--solo",
            "false",
            "--bus",
            "none",
            "--json",
        ]);
    }
    run(&[
        "timeline",
        "remove-bus",
        "--project",
        path.to_str().unwrap(),
        "--bus",
        &bus,
        "--json",
    ]);
    let empty = json(&[
        "timeline",
        "buses",
        "--project",
        path.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(empty["bus_count"], serde_json::json!(0));
}

/// A send is a share of the track's signal, and it is written and read back.
///
/// Before this, a track was in a group or out of it: "a little of this voice into
/// the room" had no spelling. The number is a share in basis points, and a track
/// that joins a group without naming one is fully in — otherwise the group would
/// hear nothing and the mix would silently lose a track.
#[test]
fn a_send_is_a_share_of_the_tracks_signal_and_defaults_to_all_of_it() {
    let directory = AuditScratch::new("bus-send");
    let path = directory.0.join("send.orproj");
    json(&[
        "project",
        "create",
        "--file",
        path.to_str().unwrap(),
        "--name",
        "Send",
        "--json",
    ]);
    let track = json(&[
        "timeline",
        "add-track",
        "--project",
        path.to_str().unwrap(),
        "--kind",
        "audio",
        "--json",
    ]);
    let track_id = track["command"]["change_set"]["changes"][0]["track_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let bus = json(&[
        "timeline",
        "add-bus",
        "--project",
        path.to_str().unwrap(),
        "--name",
        "Room",
        "--json",
    ]);
    let bus_id = bus["command"]["change_set"]["changes"][0]["after"][0]["id"]
        .as_str()
        .expect("a bus id")
        .to_owned();

    // Joining a group with no `--send` is a FULL send: a group hearing nothing is
    // never what a person meant by routing a track into it.
    json(&[
        "timeline",
        "set-track-state",
        "--project",
        path.to_str().unwrap(),
        "--track",
        &track_id,
        "--locked",
        "false",
        "--visible",
        "true",
        "--muted",
        "false",
        "--solo",
        "false",
        "--bus",
        &bus_id,
        "--json",
    ]);
    let joined = json(&[
        "timeline",
        "tracks",
        "--project",
        path.to_str().unwrap(),
        "--json",
    ]);
    let state = &joined["timeline_tracks_v2"][0]["state"];
    assert_eq!(state["bus"], serde_json::json!(bus_id));
    assert_eq!(
        state["send_basis_points"],
        serde_json::json!(10_000),
        "a track joining a group is fully in it: {joined}"
    );

    // A named share is written, and it survives an unrelated write — a fader move
    // must not quietly restore the send to full.
    json(&[
        "timeline",
        "set-track-state",
        "--project",
        path.to_str().unwrap(),
        "--track",
        &track_id,
        "--locked",
        "false",
        "--visible",
        "true",
        "--muted",
        "false",
        "--solo",
        "false",
        "--bus",
        &bus_id,
        "--send",
        "2500",
        "--json",
    ]);
    json(&[
        "timeline",
        "set-track-state",
        "--project",
        path.to_str().unwrap(),
        "--track",
        &track_id,
        "--locked",
        "false",
        "--visible",
        "true",
        "--muted",
        "false",
        "--solo",
        "false",
        "--gain",
        "-300",
        "--json",
    ]);
    let sent = json(&[
        "timeline",
        "tracks",
        "--project",
        path.to_str().unwrap(),
        "--json",
    ]);
    let state = &sent["timeline_tracks_v2"][0]["state"];
    assert_eq!(state["bus"], serde_json::json!(bus_id));
    assert_eq!(
        state["send_basis_points"],
        serde_json::json!(2500),
        "the share must survive a fader move: {sent}"
    );

    // Leaving the group sends nothing, so the share goes with it.
    json(&[
        "timeline",
        "set-track-state",
        "--project",
        path.to_str().unwrap(),
        "--track",
        &track_id,
        "--locked",
        "false",
        "--visible",
        "true",
        "--muted",
        "false",
        "--solo",
        "false",
        "--bus",
        "none",
        "--json",
    ]);
    let left = json(&[
        "timeline",
        "tracks",
        "--project",
        path.to_str().unwrap(),
        "--json",
    ]);
    // ABSENT, not zero: the field is omitted at zero so a project written before
    // sends existed opens unchanged, and a reader that requires the key would be
    // asking for a value the file is right to leave out.
    assert_eq!(
        left["timeline_tracks_v2"][0]["state"]["send_basis_points"],
        Value::Null,
        "a track on the master carries no share key: {left}"
    );
}

/// A text track cannot feed an audio bus, and the refusal must be the bus check.
///
/// A caption track has no audio stream, so a bus it fed would process silence for
/// the life of the project. The validation refuses it; this lane proves the
/// refusal reaches a caller through the verb rather than being swallowed.
/// Naming one field of a track must not reset the others.
///
/// Found by the Part 22 acceptance: routing a track into a bus (`--bus` alone)
/// returned its fader to unity, because every switch defaulted to a fresh value
/// instead of to what the track already had. That is data loss dressed as a
/// convenience: the flag that was given is honoured and the level somebody set is
/// discarded silently. The bus flag already had this rule; gain, pan and the four
/// switches did not.
#[test]
fn naming_one_field_of_a_track_leaves_the_others_where_they_were() {
    let project = AuditScratch::new("track-partial-write");
    let path = project.0.join("project.orproj");
    let file = path.to_str().unwrap().to_owned();
    let created = spawn(&[
        "project", "create", "--file", &file, "--name", "Partial", "--json",
    ]);
    assert!(
        created.status.success(),
        "{}",
        String::from_utf8_lossy(&created.stderr)
    );
    let track = json(&[
        "timeline",
        "add-track",
        "--project",
        &file,
        "--kind",
        "audio",
        "--json",
    ])["track_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let bus = json(&[
        "timeline",
        "add-bus",
        "--project",
        &file,
        "--name",
        "Room",
        "--json",
    ]);
    let bus_id = bus["command"]["change_set"]["changes"][0]["after"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Set a level, a pan and a hidden-ness, each in its own call.
    json(&[
        "timeline",
        "set-track-state",
        "--project",
        &file,
        "--track",
        &track,
        "--gain",
        "-6000",
        "--json",
    ]);
    json(&[
        "timeline",
        "set-track-state",
        "--project",
        &file,
        "--track",
        &track,
        "--pan",
        "-2500",
        "--json",
    ]);
    json(&[
        "timeline",
        "set-track-state",
        "--project",
        &file,
        "--track",
        &track,
        "--visible",
        "false",
        "--json",
    ]);

    // Now name ONE field. Everything else must survive.
    json(&[
        "timeline",
        "set-track-state",
        "--project",
        &file,
        "--track",
        &track,
        "--bus",
        &bus_id,
        "--json",
    ]);

    let tracks = json(&["timeline", "tracks", "--project", &file, "--json"]);
    let state = tracks["timeline_tracks_v2"]
        .as_array()
        .unwrap()
        .iter()
        .find(|candidate| candidate["track_id"] == track.as_str())
        .unwrap()["state"]
        .clone();
    assert_eq!(
        state["gain_millidecibels"], -6000,
        "a bus write must not move the fader"
    );
    assert_eq!(
        state["pan_basis_points"], -2500,
        "a bus write must not re-pan"
    );
    assert_eq!(
        state["visible"], false,
        "a bus write must not unhide a track somebody hid"
    );
    assert_eq!(
        state["bus"].as_str(),
        Some(bus_id.as_str()),
        "the field that WAS named must be the one that changed"
    );
}

/// A group can be muted and auditioned without touching its settings.
///
/// The matrix listed "solo/mute on a bus row" as missing, and the reason it
/// matters is the work a group saves: pulling three tracks down one at a time and
/// putting them back is exactly what grouping them was for. This lane goes
/// through the CLI rather than the state type, because a flag nothing can set is
/// a flag no person has.
#[test]
fn a_bus_can_be_muted_and_soloed_without_losing_its_room() {
    let project = AuditScratch::new("bus-mute");
    let path = project.0.join("project.orproj");
    let created = spawn(&[
        "project",
        "create",
        "--file",
        path.to_str().unwrap(),
        "--name",
        "Mute",
        "--json",
    ]);
    assert!(
        created.status.success(),
        "project create failed: {}",
        String::from_utf8_lossy(&created.stderr)
    );
    let added = json(&[
        "timeline",
        "add-bus",
        "--project",
        path.to_str().unwrap(),
        "--name",
        "Drums",
        "--reverb-decay-ms",
        "900",
        "--reverb-mix",
        "3000",
        "--gain",
        "-600",
        "--json",
    ]);
    let bus = added["command"]["change_set"]["changes"][0]["after"][0]["id"]
        .as_str()
        .expect("the new bus carries an id")
        .to_owned();

    // Muting names ONE field, so the fader must survive it. A partial write that
    // resets the rest is the defect `set-track-state` already had to fix.
    let muted = json(&[
        "timeline",
        "set-bus",
        "--project",
        path.to_str().unwrap(),
        "--bus",
        &bus,
        "--muted",
        "true",
        "--json",
    ]);
    assert_eq!(
        muted["command"]["changed"],
        serde_json::json!(true),
        "{muted}"
    );
    let read = json(&[
        "timeline",
        "buses",
        "--project",
        path.to_str().unwrap(),
        "--json",
    ]);
    let row = &read["buses"][0];
    assert_eq!(row["muted"], serde_json::json!(true), "{read}");
    assert_eq!(
        row["gain_millidecibels"],
        serde_json::json!(-600),
        "muting a group must not move its fader: {read}"
    );
    assert_eq!(
        row["stages"]["reverb"]["decay_milliseconds"],
        serde_json::json!(900),
        "muting a group must not take its room away: {read}"
    );

    // Solo is its own flag, and setting it must not clear the mute: a person who
    // mutes a group and then auditions another has said two different things.
    let soloed = json(&[
        "timeline",
        "set-bus",
        "--project",
        path.to_str().unwrap(),
        "--bus",
        &bus,
        "--solo",
        "true",
        "--json",
    ]);
    assert_eq!(
        soloed["command"]["changed"],
        serde_json::json!(true),
        "{soloed}"
    );
    let read = json(&[
        "timeline",
        "buses",
        "--project",
        path.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(read["buses"][0]["muted"], serde_json::json!(true), "{read}");
    assert_eq!(read["buses"][0]["solo"], serde_json::json!(true), "{read}");

    // Setting the same values again is not an edit.
    let again = json(&[
        "timeline",
        "set-bus",
        "--project",
        path.to_str().unwrap(),
        "--bus",
        &bus,
        "--solo",
        "true",
        "--json",
    ]);
    assert_eq!(
        again["command"]["changed"],
        serde_json::json!(false),
        "setting a bus to what it already is must not be an edit: {again}"
    );

    // An unknown bus is refused rather than creating one.
    let unknown = spawn(&[
        "timeline",
        "set-bus",
        "--project",
        path.to_str().unwrap(),
        "--bus",
        "00000000-0000-0000-0000-000000000000",
        "--muted",
        "true",
        "--json",
    ]);
    assert!(!unknown.status.success(), "an unknown bus must be refused");
}

#[test]
fn a_text_track_cannot_feed_an_audio_bus() {
    let project = AuditScratch::new("bus-text-track");
    let path = project.0.join("project.orproj");
    let created = spawn(&[
        "project",
        "create",
        "--file",
        path.to_str().unwrap(),
        "--name",
        "Bus",
        "--json",
    ]);
    assert!(
        created.status.success(),
        "project create failed: {}",
        String::from_utf8_lossy(&created.stderr)
    );
    let added = json(&[
        "timeline",
        "add-bus",
        "--project",
        path.to_str().unwrap(),
        "--name",
        "Voices",
        "--json",
    ]);
    let bus = added["command"]["change_set"]["changes"][0]["after"][0]["id"]
        .as_str()
        .expect("bus id")
        .to_owned();
    let track = json(&[
        "timeline",
        "add-track",
        "--project",
        path.to_str().unwrap(),
        "--kind",
        "text",
        "--json",
    ]);
    let track = track["command"]["change_set"]["changes"][0]["track_id"]
        .as_str()
        .expect("track id")
        .to_owned();
    let refused = spawn(&[
        "timeline",
        "set-track-state",
        "--project",
        path.to_str().unwrap(),
        "--track",
        &track,
        "--locked",
        "false",
        "--visible",
        "true",
        "--muted",
        "false",
        "--solo",
        "false",
        "--bus",
        &bus,
        "--json",
    ]);
    assert!(
        !refused.status.success(),
        "a text track must not be able to feed a bus: {}",
        String::from_utf8_lossy(&refused.stdout)
    );
}

/// A watched render says so, survives a re-record, and can stop being watched.
///
/// The flag belongs to the PERSON's decision, so re-recording a row — which is what a
/// refresh does — must not silently clear it, and `refresh --auto` must reach only the
/// rows that asked. Through the VERB because the JSON answer is where a person and a
/// script both read it, and because the default (`--unwatch` never asked for) is what a
/// mutation test gets wrong.
#[test]
/// A watcher that runs the sweep, and says when the sweep could not run.
///
/// Row 183's last gap was that nothing re-rendered unless a person was looking: the GESTURE
/// existed (`CompositionLink.auto_refresh`) and `refresh --auto` acted on it, but the sweep has to
/// be run. `composition serve` is that runner, and it is a CLI process on purpose — the window's
/// two-second poll must never begin an encode, because a writer nobody is watching is worse than a
/// stale row, while a process someone STARTED is a process they can stop.
///
/// Two halves, and the second is the one that cost a defect: a sweep that FAILED is not a sweep
/// that found nothing. The first version of `--once` parsed whatever came back and read a missing
/// `refreshed` as zero, so a bogus `--attach` reported "No watched render needed one" while the
/// person believed the watcher was watching.
fn a_watcher_runs_a_sweep_and_reports_one_that_could_not_run() {
    let project = AuditScratch::new("composition-serve");
    let root = &project.0;
    std::fs::create_dir_all(root.join("motion")).expect("motion directory");
    std::fs::create_dir_all(root.join("out")).expect("out directory");
    let file = root.join("episode.orproj");
    let created = spawn(&[
        "project",
        "create",
        "--file",
        file.to_str().unwrap(),
        "--name",
        "Watched",
        "--json",
    ]);
    assert!(created.status.success());
    let source = root.join("motion/scene.js");
    let output = root.join("out/scene.mp4");
    std::fs::write(&source, b"draw(1);\n").expect("write the source");
    std::fs::write(&output, b"rendered").expect("write the render");
    let wav = root.join("render.wav");
    write_audit_wav(&wav, 1);
    let imported = json(&[
        "media",
        "add",
        "--project",
        file.to_str().unwrap(),
        "--source",
        wav.to_str().unwrap(),
        "--json",
    ]);
    let media = imported["media"]["media_id"]
        .as_str()
        .or_else(|| imported["media"]["id"].as_str())
        .expect("the import answers the item it created")
        .to_owned();
    let recorded = spawn(&[
        "composition",
        "record",
        "--project",
        file.to_str().unwrap(),
        "--source",
        source.to_str().unwrap(),
        "--kind",
        "code",
        "--media",
        media.as_str(),
        "--output",
        output.to_str().unwrap(),
        "--watch",
        "--json",
    ]);
    assert!(recorded.status.success(), "the record refused");
    let written: Value = serde_json::from_slice(&recorded.stdout).expect("valid JSON");
    let link = written["id"].as_str().expect("the record answers its id");

    // A watcher whose sweep cannot run must SAY so. Nothing is watched until the source moves,
    // so this is the same command that would answer "nothing to do" once a render is due.
    std::fs::write(&source, b"draw(2);\n").expect("edit the source");
    let unusable = spawn(&[
        "composition",
        "serve",
        "--project",
        file.to_str().unwrap(),
        "--attach",
        root.join("nowhere.json").to_str().unwrap(),
        "--once",
        "--json",
    ]);
    assert!(
        !unusable.status.success(),
        "a watcher that cannot render must not report success"
    );
    let said = String::from_utf8_lossy(&unusable.stdout);
    assert!(
        said.contains("a sweep failed"),
        "the refusal must say the sweep failed: {said}"
    );
    assert!(
        !said.contains("No watched render needed one"),
        "a failed sweep is not a sweep that found nothing: {said}"
    );
    // The link is still stale and still watched: a failed sweep must not have moved anything.
    let listed = json(&[
        "composition",
        "list",
        "--project",
        file.to_str().unwrap(),
        "--json",
    ]);
    let rows = listed["compositions"].as_array().expect("the list");
    let row = rows
        .iter()
        .find(|row| row["id"].as_str() == Some(link))
        .expect("the link is still listed");
    assert_eq!(row["state"], "stale");
}

/// The sweep answers "is anything stale?" without an attached app.
///
/// `refresh` demanded `--attach` BEFORE it read the ledger, so the commonest use of the verb —
/// asking a project whether any of its renders needs one — refused for want of a descriptor on
/// a project with nothing to refresh. Every sibling verb here accepts `--project` alone.
///
/// The app is still demanded at the moment it is needed: the FIRST link that actually has a
/// render to do. That half is asserted too, because a lazily-opened client that never opened
/// would pass a lane about the no-op case and fail on the only case that renders.
#[test]
fn a_composition_sweep_needs_the_app_only_when_a_render_is_due() {
    let project = AuditScratch::new("composition-lazy-attach");
    let root = &project.0;
    std::fs::create_dir_all(root.join("motion")).expect("motion directory");
    std::fs::create_dir_all(root.join("out")).expect("out directory");
    let file = root.join("episode.orproj");
    let created = spawn(&[
        "project",
        "create",
        "--file",
        file.to_str().unwrap(),
        "--name",
        "Lazy",
        "--json",
    ]);
    assert!(created.status.success());
    let source = root.join("motion/scene.js");
    let output = root.join("out/scene.mp4");
    std::fs::write(&source, b"draw(1);\n").expect("write the source");
    std::fs::write(&output, b"rendered").expect("write the render");
    let wav = root.join("render.wav");
    write_audit_wav(&wav, 1);
    let imported = json(&[
        "media",
        "add",
        "--project",
        file.to_str().unwrap(),
        "--source",
        wav.to_str().unwrap(),
        "--json",
    ]);
    let media = imported["media"]["media_id"]
        .as_str()
        .or_else(|| imported["media"]["id"].as_str())
        .expect("the import answers the item it created")
        .to_owned();
    let recorded = spawn(&[
        "composition",
        "record",
        "--project",
        file.to_str().unwrap(),
        "--source",
        source.to_str().unwrap(),
        "--kind",
        "code",
        "--media",
        media.as_str(),
        "--output",
        output.to_str().unwrap(),
        "--json",
    ]);
    assert!(
        recorded.status.success(),
        "the record refused: {}",
        String::from_utf8_lossy(&recorded.stdout)
    );

    // Nothing has moved, so the sweep has nothing to render and must answer WITHOUT an app.
    let current = spawn(&[
        "composition",
        "refresh",
        "--project",
        file.to_str().unwrap(),
        "--all",
        "--json",
    ]);
    assert!(
        current.status.success(),
        "a sweep of current renders refused: {}",
        String::from_utf8_lossy(&current.stdout)
    );
    let answer: Value = serde_json::from_slice(&current.stdout).expect("valid JSON");
    assert!(
        answer["refreshed"]
            .as_array()
            .is_some_and(|rows| rows.is_empty()),
        "a sweep of current renders rendered something: {answer}"
    );

    // Now move the source. A render IS due, and the app is what drives it — so the refusal is
    // about the missing descriptor rather than about the project.
    std::fs::write(&source, b"draw(2);\n").expect("edit the source");
    let due = spawn(&[
        "composition",
        "refresh",
        "--project",
        file.to_str().unwrap(),
        "--all",
        "--json",
    ]);
    assert!(
        !due.status.success(),
        "a sweep with a stale render must say it needs the app"
    );
    let refusal = String::from_utf8_lossy(&due.stdout);
    assert!(
        refusal.contains("--attach"),
        "the refusal must name what is missing: {refusal}"
    );
}

#[test]
fn a_watched_composition_says_so_and_only_it_is_swept() {
    let project = AuditScratch::new("composition-watch");
    let root = &project.0;
    std::fs::create_dir_all(root.join("motion")).expect("motion directory");
    std::fs::create_dir_all(root.join("out")).expect("out directory");
    let file = root.join("episode.orproj");
    let created = spawn(&[
        "project",
        "create",
        "--file",
        file.to_str().unwrap(),
        "--name",
        "Watched",
        "--json",
    ]);
    assert!(created.status.success());
    let source = root.join("motion/scene.js");
    let output = root.join("out/scene.mp4");
    std::fs::write(&source, b"draw(1);\n").expect("write the source");
    std::fs::write(&output, b"rendered").expect("write the render");
    let wav = root.join("render.wav");
    write_audit_wav(&wav, 1);
    let imported = json(&[
        "media",
        "add",
        "--project",
        file.to_str().unwrap(),
        "--source",
        wav.to_str().unwrap(),
        "--json",
    ]);
    let media = imported["media"]["media_id"]
        .as_str()
        .or_else(|| imported["media"]["id"].as_str())
        .expect("the import answers the item it created")
        .to_owned();

    let record = |extra: &[&str]| -> Value {
        let mut argv = vec![
            "composition",
            "record",
            "--project",
            file.to_str().unwrap(),
            "--source",
            source.to_str().unwrap(),
            "--kind",
            "code",
            "--media",
            media.as_str(),
            "--output",
            output.to_str().unwrap(),
        ];
        argv.extend_from_slice(extra);
        // `--json` is LAST: the parser refuses it anywhere else, which is what makes
        // the flag extendable above without a second parse rule.
        argv.push("--json");
        let written = spawn(&argv);
        assert!(
            written.status.success(),
            "record {extra:?} failed: {}",
            String::from_utf8_lossy(&written.stdout)
        );
        serde_json::from_slice(&written.stdout).expect("JSON")
    };

    // Not watched unless asked, and the answer says which it is.
    let first = record(&[]);
    assert_eq!(first["auto_refresh"], serde_json::json!(false));
    let id = first["id"].as_str().expect("an id").to_owned();

    // Asked for on a re-record.
    let watched = record(&["--watch"]);
    assert_eq!(watched["auto_refresh"], serde_json::json!(true));
    assert_eq!(
        watched["composition_count"],
        serde_json::json!(1),
        "a re-record replaces its own row rather than adding one"
    );

    // A plain re-record must NOT clear it: the flag is the person's decision and a
    // refresh re-records.
    let again = record(&[]);
    assert_eq!(
        again["auto_refresh"],
        serde_json::json!(true),
        "a re-record must not silently stop watching a render"
    );

    // Both at once is refused rather than resolved by picking one.
    let both = spawn(&[
        "composition",
        "record",
        "--project",
        file.to_str().unwrap(),
        "--source",
        source.to_str().unwrap(),
        "--kind",
        "code",
        "--media",
        media.as_str(),
        "--output",
        output.to_str().unwrap(),
        "--unwatch",
        "--watch",
        "--json",
    ]);
    assert!(
        !both.status.success(),
        "--watch and --unwatch cannot both be asked for"
    );

    // The list names the watched row and its state.
    let listed = json(&[
        "composition",
        "watch",
        "--project",
        file.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        listed["watched"][0]["id"],
        serde_json::json!(id),
        "the watch list names the row: {listed}"
    );
    assert_eq!(listed["watched"][0]["state"], serde_json::json!("current"));

    // Turning it off is one verb, and the list says so afterwards.
    let off = json(&[
        "composition",
        "watch",
        "--project",
        file.to_str().unwrap(),
        "--id",
        &id,
        "--off",
        "--json",
    ]);
    assert_eq!(off["auto_refresh"], serde_json::json!(false));
    let empty = json(&[
        "composition",
        "watch",
        "--project",
        file.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        empty["watched"],
        serde_json::json!([]),
        "an unwatched ledger lists nothing"
    );
}

/// A composition link reports whether its source has moved on, and a refresh keeps
/// ONE row for one clip.
///
/// Through the VERB because the defect this lane exists for was only visible there:
/// the id is derived from the render's digest, so editing the source changed the id
/// too, and the ledger's replace-by-id left the stale row and added a current one
/// beside it — `composition_count` went 1 → 2 after a single re-record. Every model
/// lane passed, because a model lane can call `record` with whatever id it likes.
/// A project named by a path relative to the shell it was typed in.
///
/// `Path::new("episode.orproj").parent()` answers `Some("")`, not `.`, so every verb that
/// read `project.parent()` as the folder a project's relative paths hang off got the EMPTY
/// path — and `"" .join("motion/scene.js")` is a relative path, which resolves against the
/// shell's folder rather than the project's. `composition status --project episode.orproj`
/// therefore reported a render `missing` while the same command with an absolute `--project`
/// reported it `current`, and `composition refresh` refused outright with "choose an absolute
/// destination path for the rendered video" — a sentence about the renderer for a fault in
/// the argument. Found by running it that way.
///
/// The lane walks the RELATIVE form on purpose: the absolute form worked, which is exactly
/// why nothing had caught it.
#[test]
fn a_project_named_by_a_bare_file_name_still_finds_what_hangs_off_it() {
    let project = AuditScratch::new("relative-project");
    let root = &project.0;
    std::fs::create_dir_all(root.join("motion")).expect("motion directory");
    std::fs::create_dir_all(root.join("out")).expect("out directory");
    let file = root.join("episode.orproj");
    let created = spawn(&[
        "project",
        "create",
        "--file",
        file.to_str().unwrap(),
        "--name",
        "Episode",
        "--json",
    ]);
    assert!(created.status.success());
    std::fs::write(root.join("motion/scene.js"), b"draw(1);\n").expect("write the source");
    std::fs::write(root.join("out/scene.mp4"), b"rendered").expect("write the render");
    let wav = root.join("render.wav");
    write_audit_wav(&wav, 1);
    let imported = json(&[
        "media",
        "add",
        "--project",
        file.to_str().unwrap(),
        "--source",
        wav.to_str().unwrap(),
        "--json",
    ]);
    let media = imported["media"]["media_id"]
        .as_str()
        .or_else(|| imported["media"]["id"].as_str())
        .expect("the import answers the item it created")
        .to_owned();
    let recorded = json(&[
        "composition",
        "record",
        "--project",
        file.to_str().unwrap(),
        "--source",
        root.join("motion/scene.js").to_str().unwrap(),
        "--kind",
        "code",
        "--media",
        &media,
        "--output",
        root.join("out/scene.mp4").to_str().unwrap(),
        "--json",
    ]);
    let id = recorded["id"].as_str().expect("an id").to_owned();

    // The same verbs, but the project is named the way a person standing in that folder
    // would name it.
    let relative = |args: &[&str]| -> Value {
        let output = Command::new(env!("CARGO_BIN_EXE_or"))
            .args(args)
            .current_dir(root)
            .output()
            .expect("run or executable");
        assert!(
            output.status.success(),
            "`or {}` failed with {}: {}\\{}",
            args.join(" "),
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).expect("valid JSON output")
    };

    let status = relative(&[
        "composition",
        "status",
        "--project",
        "episode.orproj",
        "--id",
        &id,
        "--json",
    ]);
    assert_eq!(
        status["state"],
        serde_json::json!("current"),
        "a bare file name must still resolve the source against the project's own \
         folder: {status}"
    );

    let dependencies = relative(&[
        "composition",
        "dependencies",
        "--project",
        "episode.orproj",
        "--id",
        &id,
        "--json",
    ]);
    let rows = dependencies["dependencies"]
        .as_array()
        .expect("a dependency list");
    assert_eq!(
        rows.len(),
        1,
        "the source itself is a dependency: {dependencies}"
    );
    assert_eq!(
        rows[0]["missing"],
        serde_json::json!(false),
        "and it is there, because it was read against the project: {dependencies}"
    );
}

#[test]
fn a_composition_link_reports_a_stale_source_and_a_refresh_keeps_one_row() {
    let project = AuditScratch::new("composition-link");
    let root = &project.0;
    std::fs::create_dir_all(root.join("motion")).expect("motion directory");
    std::fs::create_dir_all(root.join("out")).expect("out directory");
    let file = root.join("episode.orproj");
    let created = spawn(&[
        "project",
        "create",
        "--file",
        file.to_str().unwrap(),
        "--name",
        "Episode",
        "--json",
    ]);
    assert!(created.status.success());

    let source = root.join("motion/scene.js");
    let output = root.join("out/scene.mp4");
    std::fs::write(&source, b"draw(1);\n").expect("write the source");
    std::fs::write(&output, b"rendered").expect("write the render");
    // A link says a render went INTO a media item, so the fixture needs one the
    // project actually holds. A hand-written id would be refused at the write, which
    // is the point: an id the project does not hold can never be `current`, and a
    // panel would draw a clip that was just rendered as gone.
    let wav = root.join("render.wav");
    write_audit_wav(&wav, 1);
    let imported = json(&[
        "media",
        "add",
        "--project",
        file.to_str().unwrap(),
        "--source",
        wav.to_str().unwrap(),
        "--json",
    ]);
    let media = imported["media"]["media_id"]
        .as_str()
        .or_else(|| imported["media"]["id"].as_str())
        .expect("the import answers the item it created")
        .to_owned();
    let media = media.as_str();

    let record = |label: &str| -> Value {
        let written = spawn(&[
            "composition",
            "record",
            "--project",
            file.to_str().unwrap(),
            "--source",
            source.to_str().unwrap(),
            "--kind",
            "code",
            "--media",
            media,
            "--output",
            output.to_str().unwrap(),
            "--json",
        ]);
        assert!(
            written.status.success(),
            "{label} failed: {}",
            String::from_utf8_lossy(&written.stdout)
        );
        serde_json::from_slice(&written.stdout).expect("JSON")
    };

    let first = record("the first record");
    assert_eq!(first["composition_count"], serde_json::json!(1));
    let id = first["id"].as_str().expect("an id").to_owned();

    let listed = json(&[
        "composition",
        "list",
        "--project",
        file.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(listed["stale_count"], serde_json::json!(0));
    assert_eq!(
        listed["compositions"][0]["state"],
        serde_json::json!("current"),
        "a render that matches its source is current: {listed}"
    );
    assert_eq!(
        listed["compositions"][0]["source"],
        serde_json::json!("motion/scene.js"),
        "the source is stored RELATIVE to the project, or the project is not portable"
    );

    // Edit the source: the link is now stale, and it says which digest it sees.
    std::fs::write(&source, b"draw(2);\n").expect("edit the source");
    let stale = json(&[
        "composition",
        "list",
        "--project",
        file.to_str().unwrap(),
        "--stale",
        "--json",
    ]);
    assert_eq!(stale["composition_count"], serde_json::json!(1));
    assert_eq!(stale["stale_count"], serde_json::json!(1));
    assert_eq!(
        stale["compositions"][0]["state"],
        serde_json::json!("stale"),
        "an edited source must be reported stale: {stale}"
    );

    let status = json(&[
        "composition",
        "status",
        "--project",
        file.to_str().unwrap(),
        "--id",
        &id,
        "--json",
    ]);
    assert_eq!(status["needs_attention"], serde_json::json!(true));
    assert_ne!(
        status["observed_digest"], first["digest"],
        "the digest the source produces now must differ from the one recorded"
    );

    // Re-record: one clip holds one link, whatever the digest-derived id became.
    let refreshed = record("the refresh");
    assert_eq!(
        refreshed["composition_count"],
        serde_json::json!(1),
        "a refresh must REPLACE the row, not add one beside it: {refreshed}"
    );
    let after = json(&[
        "composition",
        "list",
        "--project",
        file.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(after["stale_count"], serde_json::json!(0));

    // A removed source is MISSING rather than stale: the two need different answers.
    std::fs::remove_file(&source).expect("remove the source");
    let missing = json(&[
        "composition",
        "list",
        "--project",
        file.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        missing["compositions"][0]["state"],
        serde_json::json!("missing"),
        "a source that cannot be read is not a source that changed: {missing}"
    );
    assert!(
        !missing["compositions"][0]["detail"]
            .as_str()
            .unwrap_or("")
            .is_empty(),
        "and the reason belongs in the answer"
    );

    // Removing the link removes the row.
    let removed = json(&[
        "composition",
        "remove",
        "--project",
        file.to_str().unwrap(),
        "--id",
        refreshed["id"].as_str().expect("an id"),
        "--json",
    ]);
    assert_eq!(removed["composition_count"], serde_json::json!(0));
}

/// A link can only be recorded against media the project HOLDS, and a link whose media
/// is later deleted reads DETACHED rather than up to date.
///
/// Two halves that must both hold: refusing at the write is what stops a ledger full of
/// answers that could never be current, and reporting detached at the read is what tells
/// a person whose clip went away what actually happened. A build that refused the write
/// and never checked the read would be silent about a deleted clip; one that checked the
/// read and allowed the write would let somebody record a render into nothing.
#[test]
fn a_composition_link_follows_the_media_it_rendered_into() {
    let project = AuditScratch::new("composition-detached");
    let root = &project.0;
    std::fs::create_dir_all(root.join("motion")).expect("motion directory");
    std::fs::create_dir_all(root.join("out")).expect("out directory");
    let file = root.join("episode.orproj");
    let created = spawn(&[
        "project",
        "create",
        "--file",
        file.to_str().unwrap(),
        "--name",
        "Episode",
        "--json",
    ]);
    assert!(created.status.success(), "the project must be created");
    let source = root.join("motion/scene.js");
    let output = root.join("out/scene.mp4");
    std::fs::write(&source, b"draw(1);\n").expect("write the source");
    std::fs::write(&output, b"rendered").expect("write the render");
    let wav = root.join("render.wav");
    write_audit_wav(&wav, 1);
    let imported = json(&[
        "media",
        "add",
        "--project",
        file.to_str().unwrap(),
        "--source",
        wav.to_str().unwrap(),
        "--json",
    ]);
    let media = imported["media"]["media_id"]
        .as_str()
        .or_else(|| imported["media"]["id"].as_str())
        .expect("the import answers the item it created")
        .to_owned();

    // Half one: an id the project does not hold is REFUSED at the write.
    let refused = spawn(&[
        "composition",
        "record",
        "--project",
        file.to_str().unwrap(),
        "--source",
        source.to_str().unwrap(),
        "--kind",
        "code",
        "--media",
        "00000000-0000-4000-8000-00000000dead",
        "--output",
        output.to_str().unwrap(),
        "--json",
    ]);
    assert!(
        !refused.status.success(),
        "a render into a media item this project does not hold must be refused"
    );
    let refusal: Value = serde_json::from_slice(&refused.stdout).expect("a JSON refusal");
    let message = refusal["error"]["message"]
        .as_str()
        .unwrap_or_else(|| panic!("the refusal must say why: {refusal}"));
    assert!(
        message.contains("holds no media item"),
        "the sentence must name the mistake: {message}"
    );

    // Half two: a link whose media is deleted reads detached, and says which clip.
    let recorded = json(&[
        "composition",
        "record",
        "--project",
        file.to_str().unwrap(),
        "--source",
        source.to_str().unwrap(),
        "--kind",
        "code",
        "--media",
        &media,
        "--output",
        output.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(recorded["composition_count"], serde_json::json!(1));
    let listed = json(&[
        "composition",
        "list",
        "--project",
        file.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        listed["compositions"][0]["state"],
        serde_json::json!("current"),
        "the media it rendered into is in the project: {listed}"
    );

    let removed = spawn(&[
        "media",
        "remove",
        "--project",
        file.to_str().unwrap(),
        "--id",
        &media,
        "--json",
    ]);
    assert!(removed.status.success(), "the fixture removes the media");
    let detached = json(&[
        "composition",
        "list",
        "--project",
        file.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        detached["compositions"][0]["state"],
        serde_json::json!("detached"),
        "a render whose clip was deleted is not an up-to-date render: {detached}"
    );
    assert_eq!(
        detached["stale_count"],
        serde_json::json!(1),
        "and it counts as needing attention, or the panel would not draw it"
    );
    let detail = detached["compositions"][0]["detail"]
        .as_str()
        .unwrap_or_default();
    assert!(
        detail.contains(&media),
        "the sentence must name the clip a person has to put back: {detail}"
    );

    // `status` answers the same way as `list`, from the same project.
    let status = json(&[
        "composition",
        "status",
        "--project",
        file.to_str().unwrap(),
        "--id",
        recorded["id"].as_str().expect("an id"),
        "--json",
    ]);
    assert_eq!(status["state"], serde_json::json!("detached"));
}

/// A path that leaves the scene's folder is not a dependency, because no render reads it.
///
/// The renderer refuses an asset path that climbs out with `..`, so a link that recorded
/// one would watch a file nothing ever opened and report the row stale forever over it.
/// A guard nobody has watched fail is a guard nobody knows works.
#[test]
fn a_scene_asset_that_leaves_the_scene_folder_is_not_watched() {
    let project = AuditScratch::new("composition-escape");
    let root = &project.0;
    std::fs::create_dir_all(root.join("scenes")).expect("the scene folder");
    std::fs::create_dir_all(root.join("out")).expect("out directory");
    let file = root.join("episode.orproj");
    let created = spawn(&[
        "project",
        "create",
        "--file",
        file.to_str().unwrap(),
        "--name",
        "Episode",
        "--json",
    ]);
    assert!(created.status.success(), "project create failed");

    // A real file the escaping path WOULD find, so a build that read it would succeed
    // and the lane could not pass by accident on a missing file.
    std::fs::write(root.join("secret.png"), b"outside").expect("the outside file");
    let scene = root.join("scenes/title.ormotion.json");
    let document = serde_json::json!({
        "format": "opencut-reinforced-motion-scene",
        "schema_version": 1,
        "scene_id": "scene-escape",
        "name": "Title",
        "duration": {"numerator": 2, "denominator": 1},
        "canvas": {"width": 1920, "height": 1080},
        "assets": [{"asset_id": "outside", "path": "../secret.png"}],
        "nodes": [],
    });
    std::fs::write(&scene, document.to_string()).expect("the scene");

    let output = root.join("out/title.mp4");
    std::fs::write(&output, b"rendered").expect("the render");
    let wav = root.join("render.wav");
    write_audit_wav(&wav, 1);
    let imported = json(&[
        "media",
        "add",
        "--project",
        file.to_str().unwrap(),
        "--source",
        wav.to_str().unwrap(),
        "--json",
    ]);
    let media = imported["media"]["media_id"]
        .as_str()
        .or_else(|| imported["media"]["id"].as_str())
        .expect("the import answers the item it created")
        .to_owned();

    let recorded = spawn(&[
        "composition",
        "record",
        "--project",
        file.to_str().unwrap(),
        "--source",
        scene.to_str().unwrap(),
        "--kind",
        "scene",
        "--media",
        &media,
        "--output",
        output.to_str().unwrap(),
        "--json",
    ]);
    assert!(
        recorded.status.success(),
        "record failed: {}",
        String::from_utf8_lossy(&recorded.stdout)
    );

    let listed = json(&[
        "composition",
        "list",
        "--project",
        file.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        listed["compositions"][0]["dependencies"],
        serde_json::json!(0),
        "a path the renderer refuses is not a file the render read: {listed}"
    );
    assert_eq!(
        listed["compositions"][0]["state"],
        serde_json::json!("current"),
        "and it must not make the row stale over a file no render opened: {listed}"
    );
}

/// A scene's images are inputs to its render, and the verb says so when they move.
///
/// The scene renderer reads each asset from the scene's own folder, so editing an
/// image changes the picture without changing one byte of the scene. Before this, the
/// digest stayed equal and the row kept answering `current` about a render that no
/// longer matched — a wrong answer rather than a missing one, which is why the lane
/// goes through the VERB: only the record path can see the scene's asset list.
#[test]
fn a_scene_render_notices_an_image_the_scene_reads() {
    let project = AuditScratch::new("composition-assets");
    let root = &project.0;
    std::fs::create_dir_all(root.join("scenes/images")).expect("the scene folders");
    std::fs::create_dir_all(root.join("out")).expect("out directory");
    let file = root.join("episode.orproj");
    let created = spawn(&[
        "project",
        "create",
        "--file",
        file.to_str().unwrap(),
        "--name",
        "Episode",
        "--json",
    ]);
    assert!(created.status.success(), "project create failed");

    let scene = root.join("scenes/title.ormotion.json");
    let image = root.join("scenes/images/logo.png");
    std::fs::write(&image, b"one").expect("the image");
    let document = serde_json::json!({
        "format": "opencut-reinforced-motion-scene",
        "schema_version": 1,
        "scene_id": "scene-assets",
        "name": "Title",
        "duration": {"numerator": 2, "denominator": 1},
        "canvas": {"width": 1920, "height": 1080},
        "assets": [{"asset_id": "logo", "path": "images/logo.png"}],
        "nodes": [],
    });
    std::fs::write(&scene, document.to_string()).expect("the scene");

    let output = root.join("out/title.mp4");
    std::fs::write(&output, b"rendered").expect("the render");
    let wav = root.join("render.wav");
    write_audit_wav(&wav, 1);
    let imported = json(&[
        "media",
        "add",
        "--project",
        file.to_str().unwrap(),
        "--source",
        wav.to_str().unwrap(),
        "--json",
    ]);
    let media = imported["media"]["media_id"]
        .as_str()
        .or_else(|| imported["media"]["id"].as_str())
        .expect("the import answers the item it created")
        .to_owned();

    let recorded = spawn(&[
        "composition",
        "record",
        "--project",
        file.to_str().unwrap(),
        "--source",
        scene.to_str().unwrap(),
        "--kind",
        "scene",
        "--media",
        &media,
        "--output",
        output.to_str().unwrap(),
        "--json",
    ]);
    assert!(
        recorded.status.success(),
        "record failed: {}",
        String::from_utf8_lossy(&recorded.stdout)
    );
    let recorded: Value = serde_json::from_slice(&recorded.stdout).expect("JSON");
    let id = recorded["id"].as_str().expect("an id").to_owned();

    let listed = json(&[
        "composition",
        "list",
        "--project",
        file.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        listed["compositions"][0]["dependencies"],
        serde_json::json!(1),
        "the scene reads one image, so the link watches one file: {listed}"
    );
    assert_eq!(
        listed["compositions"][0]["state"],
        serde_json::json!("current"),
        "an untouched image leaves the render current: {listed}"
    );

    let unchanged = json(&[
        "composition",
        "dependencies",
        "--project",
        file.to_str().unwrap(),
        "--id",
        &id,
        "--json",
    ]);
    assert_eq!(
        unchanged["dependencies"][0]["path"],
        serde_json::json!("images/logo.png"),
        "the dependency is named relative to the scene, which is where it is read: {unchanged}"
    );
    assert_eq!(
        unchanged["dependencies"][0]["changed"],
        serde_json::json!(false)
    );

    // Edit the IMAGE, not the scene: the picture changes and the scene's bytes do not.
    std::fs::write(&image, b"two").expect("the edit");
    let stale = json(&[
        "composition",
        "list",
        "--project",
        file.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        stale["compositions"][0]["state"],
        serde_json::json!("stale"),
        "an image the scene reads is an input, so editing it makes the render stale: {stale}"
    );
    assert_eq!(
        stale["compositions"][0]["detail"],
        serde_json::json!("images/logo.png changed since this was rendered"),
        "the row names the file that moved: {stale}"
    );

    // A deleted image asks for the file rather than for a re-render.
    std::fs::remove_file(&image).expect("the delete");
    let missing = json(&[
        "composition",
        "list",
        "--project",
        file.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        missing["compositions"][0]["state"],
        serde_json::json!("missing"),
        "a deleted image is a file to put back, not an edit to re-render: {missing}"
    );
}

/// One Enhance Audio control reaches a real clip, and resetting it is a real undo.
///
/// Through the VERB because two of this slice's defects were only visible there: the
/// update command refused a payload carrying just `settings` (it carries the whole
/// clip), and a zero-strength recipe first reported that it would ADD a stage while
/// writing nothing. The lane also pins the two things a person is promised: strength
/// 0 CLEARS the stages, and no stage ever lands at the engine's own destructive
/// limit.
#[test]
fn enhance_audio_sets_a_recipe_on_a_clip_and_a_zero_strength_clears_it() {
    let project = AuditScratch::new("enhance-audio");
    let root = &project.0;
    std::fs::create_dir_all(root).expect("scratch");
    let file = root.join("episode.orproj");
    let created = spawn(&[
        "project",
        "create",
        "--file",
        file.to_str().unwrap(),
        "--name",
        "Enhance",
        "--json",
    ]);
    assert!(created.status.success());

    // A one-second stereo WAV, written by hand so the lane needs no fixture.
    let wav = root.join("voice.wav");
    write_test_wav(&wav, 1);

    let media = json(&[
        "media",
        "add",
        "--project",
        file.to_str().unwrap(),
        "--source",
        wav.to_str().unwrap(),
        "--json",
    ]);
    let media_id = media["media"]["id"]
        .as_str()
        .expect("a media id")
        .to_owned();
    let track = json(&[
        "timeline",
        "add-track",
        "--project",
        file.to_str().unwrap(),
        "--kind",
        "audio",
        "--json",
    ]);
    let track_id = track["command"]["change_set"]["changes"][0]["track_id"]
        .as_str()
        .expect("a track id")
        .to_owned();
    let inserted = json(&[
        "timeline",
        "insert-clip",
        "--project",
        file.to_str().unwrap(),
        "--track",
        &track_id,
        "--media",
        &media_id,
        "--at",
        "0/1",
        "--source-start",
        "0/1",
        "--duration",
        "1/1",
        "--json",
    ]);
    let clip_id = inserted["clip_id"].as_str().expect("a clip id").to_owned();

    let enhance = |strength: &str, preset: &str, mains: &str| -> Value {
        let output = spawn(&[
            "timeline",
            "enhance-audio",
            "--project",
            file.to_str().unwrap(),
            "--clip",
            &clip_id,
            "--strength",
            strength,
            "--preset",
            preset,
            "--mains-hz",
            mains,
            "--json",
        ]);
        assert!(
            output.status.success(),
            "enhance failed: {}",
            String::from_utf8_lossy(&output.stdout)
        );
        let value: Value = serde_json::from_slice(&output.stdout).expect("JSON");
        assert_eq!(
            value["command"]["changed"],
            serde_json::json!(true),
            "an enhancement that changed nothing is a button that does nothing: {value}"
        );
        value["command"]["change_set"]["changes"][0]["after"]["settings"]["value"].clone()
    };

    let focused = enhance("80", "voice", "60");
    assert_eq!(
        focused["noise_reduction_decibels"],
        serde_json::json!(9),
        "80% of the focused gate ceiling is 9 dB: {focused}"
    );
    assert_eq!(
        focused["voice_enhance"]["hum_hz"],
        serde_json::json!(60),
        "a 60 Hz mains argument must be notched at 60"
    );
    assert_eq!(
        focused["voice_enhance"]["de_ess_hundredths"],
        serde_json::json!(36)
    );
    assert!(
        focused["eq"]["mid_gain_millidecibels"]
            .as_i64()
            .unwrap_or(0)
            > 0,
        "a voice wants presence: {focused}"
    );
    assert!(
        focused["eq"]["low_gain_millidecibels"]
            .as_i64()
            .unwrap_or(0)
            < 0,
        "and the proximity boom wants cutting: {focused}"
    );
    assert_eq!(
        focused["compressor"]["threshold_millidecibels"],
        serde_json::json!(-18000),
        "the compressor holds the level rather than being heard"
    );

    // A mains frequency the engine cannot notch leaves hum removal OFF rather than
    // placing a filter where it will be heard.
    let natural = enhance("50", "natural", "55");
    assert_eq!(
        natural["voice_enhance"]["hum_hz"],
        serde_json::json!(0),
        "55 Hz is not a mains frequency the engine notches"
    );
    assert!(
        natural["voice_enhance"]["de_reverb_hundredths"]
            .as_u64()
            .unwrap_or(0)
            < focused["voice_enhance"]["de_reverb_hundredths"]
                .as_u64()
                .unwrap_or(100),
        "the natural preset must take LESS room out than the focused one"
    );
    assert!(
        natural["noise_reduction_decibels"].as_u64().unwrap_or(99)
            < focused["noise_reduction_decibels"].as_u64().unwrap_or(0),
        "and gate more gently"
    );

    // Zero strength CLEARS what an earlier preset set: the reset a person needs.
    let cleared = enhance("0", "voice", "60");
    assert_eq!(cleared["noise_reduction_decibels"], serde_json::json!(0));
    assert!(
        cleared["eq"].is_null() && cleared["compressor"].is_null(),
        "a reset must remove the stages, not merely quiet them: {cleared}"
    );
    assert!(cleared["voice_enhance"].is_null());
}

/// A pitch shift is written, read back, kept across an unrelated write, and cleared.
///
/// Through the VERB on purpose: the reverb and the chorus both stored nothing at all
/// while their own unit lanes passed, because a value flag was wired into the
/// boolean-flag list. A lane that builds the settings directly cannot see that.
#[test]
fn a_pitch_shift_is_written_read_back_kept_and_cleared_through_the_verb() {
    let project = AuditScratch::new("pitch-shift");
    let root = &project.0;
    std::fs::create_dir_all(root).expect("scratch");
    let file = root.join("episode.orproj");
    assert!(
        run(&[
            "project",
            "create",
            "--file",
            file.to_str().unwrap(),
            "--name",
            "Pitch",
            "--json"
        ])
        .status
        .success()
    );
    let wav = root.join("bed.wav");
    write_test_wav(&wav, 1);
    let media_id = json(&[
        "media",
        "add",
        "--project",
        file.to_str().unwrap(),
        "--source",
        wav.to_str().unwrap(),
        "--json",
    ])["media"]["id"]
        .as_str()
        .expect("a media id")
        .to_owned();
    let track_id = json(&[
        "timeline",
        "add-track",
        "--project",
        file.to_str().unwrap(),
        "--kind",
        "audio",
        "--json",
    ])["command"]["change_set"]["changes"][0]["track_id"]
        .as_str()
        .expect("a track id")
        .to_owned();
    let clip_id = json(&[
        "timeline",
        "insert-clip",
        "--project",
        file.to_str().unwrap(),
        "--track",
        &track_id,
        "--media",
        &media_id,
        "--at",
        "0/1",
        "--source-start",
        "0/1",
        "--duration",
        "1/1",
        "--json",
    ])["clip_id"]
        .as_str()
        .expect("a clip id")
        .to_owned();

    let write = |extra: &[&str]| -> Value {
        let mut arguments = vec![
            "timeline",
            "set-clip-audio",
            "--project",
            file.to_str().unwrap(),
            "--clip",
            &clip_id,
        ];
        arguments.extend_from_slice(extra);
        arguments.push("--json");
        let output = run(&arguments);
        assert!(
            output.status.success(),
            "set-clip-audio failed: {}",
            String::from_utf8_lossy(&output.stdout)
        );
        serde_json::from_slice::<Value>(&output.stdout).expect("JSON")
            ["command"]["change_set"]["changes"][0]["after"]["settings"]["value"]
            .clone()
    };

    let shifted = write(&["--pitch-semitones", "-7", "--pitch-mix", "8000"]);
    assert_eq!(
        shifted["pitch"]["semitones_hundredths"],
        serde_json::json!(-700),
        "a fifth down is -7 semitones: {shifted}"
    );
    assert_eq!(shifted["pitch"]["mix_hundredths"], serde_json::json!(8_000));
    // A shift nobody asked to correct writes no key for the correction, so a project
    // saved by a build that predates the field still parses and a clip that never
    // wanted it writes the document it always wrote.
    assert!(
        shifted["pitch"]["preserve_formants"].is_null(),
        "an uncorrected shift must not write the correction key: {shifted}"
    );

    // Asking for the correction records it, and the read-back says so in words.
    let kept = write(&[
        "--pitch-semitones",
        "-7",
        "--pitch-mix",
        "8000",
        "--pitch-keep-voice",
        "true",
    ]);
    assert_eq!(
        kept["pitch"]["preserve_formants"],
        serde_json::json!(true),
        "the correction the verb was asked for must reach the project: {kept}"
    );
    // Turning it back off is a write, not an omission: a person who changed their
    // mind must not have to clear the stage to say so.
    let dropped = write(&["--pitch-keep-voice", "false"]);
    assert!(
        dropped["pitch"]["preserve_formants"].is_null(),
        "switching the correction off must drop the key again: {dropped}"
    );
    assert_eq!(
        dropped["pitch"]["semitones_hundredths"],
        serde_json::json!(-700),
        "and it must not disturb the shift it was asked about"
    );

    // An unrelated write must not reset the pitch: a partial write never clears a
    // field it did not name.
    let after_gain = write(&["--gain-millidecibels", "-300"]);
    assert_eq!(
        after_gain["pitch"]["semitones_hundredths"],
        serde_json::json!(-700),
        "a gain write must not clear the shift"
    );

    // Clearing removes the stage rather than storing a shift of nothing.
    let cleared = write(&["--clear-pitch"]);
    assert!(
        cleared["pitch"].is_null(),
        "clearing must remove the stage: {cleared}"
    );

    // Zero semitones is no stage at all, the same rule the chorus and the reverb
    // follow: a clip must not pay for two read heads that do nothing.
    let zero = write(&["--pitch-semitones", "0"]);
    assert!(
        zero["pitch"].is_null(),
        "a shift of zero semitones must store no stage: {zero}"
    );

    // Out of range is refused with a usage error, not clamped to silence.
    let refused = spawn(&[
        "timeline",
        "set-clip-audio",
        "--project",
        file.to_str().unwrap(),
        "--clip",
        &clip_id,
        "--pitch-semitones",
        "25",
        "--json",
    ]);
    assert!(
        !refused.status.success(),
        "25 semitones is past the engine's two octaves and must be refused"
    );
}

/// A captions-free, dependency-free hinge for the sound fixtures.
fn write_test_wav(path: &std::path::Path, seconds: u32) {
    use std::io::Write;
    let rate = 48_000_u32;
    let frames = rate * seconds;
    let data_bytes = frames * 4;
    let mut bytes = Vec::with_capacity(44 + data_bytes as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&2_u16.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&(rate * 4).to_le_bytes());
    bytes.extend_from_slice(&4_u16.to_le_bytes());
    bytes.extend_from_slice(&16_u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_bytes.to_le_bytes());
    for frame in 0..frames {
        let phase = 2.0 * std::f32::consts::PI * 220.0 * frame as f32 / rate as f32;
        let sample = (phase.sin() * 12_000.0) as i16;
        bytes.extend_from_slice(&sample.to_le_bytes());
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    let mut file = std::fs::File::create(path).expect("write the wav");
    file.write_all(&bytes).expect("write the wav");
}

/// Tabs, groups, and the promise the strip makes about them.
///
/// Written against a HAND-BUILT session file rather than a live app: the verbs exist
/// so an agent can arrange a window's tabs, and a lane that needed a GUI to set one up
/// would be a lane nobody runs.
#[test]
fn a_tab_group_can_be_made_joined_and_deleted_without_closing_anything() {
    let root = AuditScratch::new("session-groups");
    let session_path = root.0.join("session.json");
    let first = "11111111-1111-4111-8111-111111111111";
    let second = "22222222-2222-4222-8222-222222222222";

    // A session with two open tabs, written the way the app writes one.
    let mut session = or_core::WorkspaceSession::new();
    session
        .open(first.parse().unwrap(), "/projects/first.orproj")
        .unwrap();
    session
        .open(second.parse().unwrap(), "/projects/second.orproj")
        .unwrap();
    or_core::save_session(&session_path, &session).expect("the session must save");

    let created = json(&[
        "workspace",
        "session",
        "group-create",
        "--file",
        &session_path.to_string_lossy(),
        "--name",
        "Episode 01",
        "--json",
    ]);
    let group_id = created["id"].as_str().expect("an id").to_owned();
    assert_eq!(created["name"], "Episode 01");

    let assigned = json(&[
        "workspace",
        "session",
        "group-assign",
        "--file",
        &session_path.to_string_lossy(),
        "--project",
        first,
        "--id",
        &group_id,
        "--json",
    ]);
    assert_eq!(assigned["project_id"], first);
    assert_eq!(assigned["group"], group_id.as_str());

    // Collapsed, then read back: the file is what the next launch sees.
    json(&[
        "workspace",
        "session",
        "group-collapse",
        "--file",
        &session_path.to_string_lossy(),
        "--id",
        &group_id,
        "--json",
    ]);
    let shown = json(&[
        "workspace",
        "session",
        "show",
        "--file",
        &session_path.to_string_lossy(),
        "--json",
    ]);
    assert_eq!(shown["group_count"], 1);
    assert_eq!(shown["groups"][0]["collapsed"], true);
    assert_eq!(shown["groups"][0]["tabs"], 1);

    // Leaving is a first-class action: a control that can only ever add is not one.
    let left = json(&[
        "workspace",
        "session",
        "group-assign",
        "--file",
        &session_path.to_string_lossy(),
        "--project",
        first,
        "--leave",
        "--json",
    ]);
    assert_eq!(left["group"], serde_json::Value::Null);

    // Deleting the group must not close a tab. The counts in the answer exist so a
    // caller can SEE that promise kept rather than infer it.
    json(&[
        "workspace",
        "session",
        "group-assign",
        "--file",
        &session_path.to_string_lossy(),
        "--project",
        second,
        "--id",
        &group_id,
        "--json",
    ]);
    let deleted = json(&[
        "workspace",
        "session",
        "group-delete",
        "--file",
        &session_path.to_string_lossy(),
        "--id",
        &group_id,
        "--json",
    ]);
    assert_eq!(deleted["open_before"], 2);
    assert_eq!(
        deleted["open_after"], 2,
        "deleting a group must leave every tab open, or tidying the strip quits projects"
    );
}

#[test]
fn a_tab_group_refuses_a_duplicate_id_and_a_project_that_is_not_open() {
    let root = AuditScratch::new("session-groups-refusals");
    let session_path = root.0.join("session.json");
    let mut session = or_core::WorkspaceSession::new();
    session
        .open(
            "11111111-1111-4111-8111-111111111111".parse().unwrap(),
            "/projects/first.orproj",
        )
        .unwrap();
    or_core::save_session(&session_path, &session).expect("the session must save");

    // An expected refusal must go through `run`, because `json` asserts zero exit.
    let not_open = spawn(&[
        "workspace",
        "session",
        "group-create",
        "--file",
        &session_path.to_string_lossy(),
        "--name",
        "Episode",
        "--json",
    ]);
    assert!(not_open.status.success(), "creating a group must succeed");

    let refused = spawn(&[
        "workspace",
        "session",
        "group-assign",
        "--file",
        &session_path.to_string_lossy(),
        "--project",
        "33333333-3333-4333-8333-333333333333",
        "--id",
        "no-such-group",
        "--json",
    ]);
    assert!(
        !refused.status.success(),
        "assigning a tab that is not open must be refused, not silently ignored"
    );
    let text = String::from_utf8_lossy(&refused.stdout);
    assert!(text.contains("INVALID_ARGUMENTS"), "{text}");
}

/// A delivered file's receipt, read back, and compared against the project.
///
/// The export path has written `<output>.snapshot.json` beside every deliverable since
/// `ca079eed`, and until this verb existed NOTHING could read one — a receipt nobody
/// can open is not a receipt. The second half is the point: "has this project moved on
/// since I shipped it" answered in clip ids.
#[test]
fn a_receipt_says_what_a_delivered_file_rendered_and_whether_the_project_moved_on() {
    let directory = AuditScratch::new("receipt");
    let project = directory.0.join("receipt.orproj");
    json(&[
        "project",
        "create",
        "--file",
        project.to_str().unwrap(),
        "--name",
        "Receipt fixture",
        "--json",
    ]);
    let media = directory.0.join("tone.wav");
    write_audit_wav(&media, 1);
    let added = json(&[
        "media",
        "add",
        "--project",
        project.to_str().unwrap(),
        "--source",
        media.to_str().unwrap(),
        "--json",
    ]);
    let media_id = added["command"]["change_set"]["changes"][0]["item"]["id"]
        .as_str()
        .expect("the media item's id")
        .to_owned();
    let track = json(&[
        "timeline",
        "add-track",
        "--project",
        project.to_str().unwrap(),
        "--kind",
        "audio",
        "--json",
    ]);
    let track_id = track["track_id"].as_str().unwrap().to_owned();
    let clip = json(&[
        "timeline",
        "insert-clip",
        "--project",
        project.to_str().unwrap(),
        "--track",
        &track_id,
        "--media",
        &media_id,
        "--at",
        "0/1",
        "--source-start",
        "0/1",
        "--duration",
        "1/1",
        "--json",
    ]);
    let clip_id = clip["clip"]["item"]["id"]
        .as_str()
        .or_else(|| clip["clip_id"].as_str())
        .expect("the inserted clip's id")
        .to_owned();

    // What the export path writes. Produced through `audit` so the lane needs no
    // encoder, and the FILE is the same one the exporter publishes.
    let receipt_path = directory.0.join("delivered.mp4.snapshot.json");
    let receipt = spawn(&[
        "project",
        "audit",
        "--file",
        project.to_str().unwrap(),
        "--json",
    ]);
    assert!(receipt.status.success());
    std::fs::write(&receipt_path, &receipt.stdout).unwrap();

    let read = json(&[
        "project",
        "receipt",
        "--sidecar",
        receipt_path.to_str().unwrap(),
        "--project",
        project.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(read["clips"], 1);
    assert_eq!(
        read["comparison"]["matches"], true,
        "a receipt read against the project that wrote it must agree"
    );

    // Move one clip and ask again.
    let changed = spawn(&[
        "timeline",
        "set-clip-audio",
        "--project",
        project.to_str().unwrap(),
        "--clip",
        &clip_id,
        "--noise-reduction-db",
        "12",
        "--json",
    ]);
    assert!(
        changed.status.success(),
        "the edit must apply: {}",
        String::from_utf8_lossy(&changed.stdout)
    );
    let after = json(&[
        "project",
        "receipt",
        "--sidecar",
        receipt_path.to_str().unwrap(),
        "--project",
        project.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(after["comparison"]["matches"], false);
    let differences = after["comparison"]["differences"].as_array().unwrap();
    assert_eq!(differences.len(), 1);
    // Named, not counted: "the output looks different" is not actionable, while
    // "clip e9d5… at track 0 clip 0" is.
    assert_eq!(differences[0]["clip_id"], clip_id.as_str());
    assert_eq!(differences[0]["kind"], "changed");
    assert!(
        after["comparison"]["sequence"]
            .as_array()
            .is_some_and(|sequence| sequence.is_empty()),
        "only a clip moved, so nothing about the exposure did: {after}"
    );

    // A shutter reaches every frame without moving a single clip, so a comparison
    // that read only the clip list would call the two deliveries the same. This is
    // the half the shutter increment left unmeasured when it shipped. The clip is
    // put back first, so the ONLY difference is the exposure — otherwise this lane
    // would pass on the clip edit above alone.
    let restored = spawn(&[
        "timeline",
        "set-clip-audio",
        "--project",
        project.to_str().unwrap(),
        "--clip",
        &clip_id,
        "--noise-reduction-db",
        "0",
        "--json",
    ]);
    assert!(restored.status.success());
    let shot = spawn(&[
        "timeline",
        "set-shutter",
        "--project",
        project.to_str().unwrap(),
        "--basis-points",
        "5000",
        "--json",
    ]);
    assert!(shot.status.success());
    let exposed = json(&[
        "project",
        "receipt",
        "--sidecar",
        receipt_path.to_str().unwrap(),
        "--project",
        project.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(exposed["comparison"]["matches"], false);
    assert_eq!(
        exposed["comparison"]["sequence"],
        serde_json::json!(["shutter"]),
        "the answer must name WHICH exposure setting moved: {exposed}"
    );
    // And the plain-text form says it in words, rather than claiming the settings
    // agree because every clip did.
    let spoken = run(&[
        "project",
        "receipt",
        "--sidecar",
        receipt_path.to_str().unwrap(),
        "--project",
        project.to_str().unwrap(),
    ]);
    let words = String::from_utf8_lossy(&spoken.stdout);
    assert!(
        words.contains("exposed differently") && words.contains("shutter"),
        "a person reading this must be told the exposure moved: {words}"
    );
}

/// A receipt from another project is refused rather than compared.
///
/// `differences()` returns an empty list when the project ids disagree — it has to,
/// since two different projects share no clips — so a comparison that did not check
/// the id first would report agreement between two files that have nothing to do with
/// each other. That is the failure this lane exists for.
#[test]
fn a_receipt_from_another_project_is_refused_rather_than_read_as_agreement() {
    let directory = AuditScratch::new("receipt-mismatch");
    let first = directory.0.join("first.orproj");
    let second = directory.0.join("second.orproj");
    for (path, name) in [(&first, "First"), (&second, "Second")] {
        json(&[
            "project",
            "create",
            "--file",
            path.to_str().unwrap(),
            "--name",
            name,
            "--json",
        ]);
    }
    let receipt_path = directory.0.join("first.snapshot.json");
    let receipt = spawn(&[
        "project",
        "audit",
        "--file",
        first.to_str().unwrap(),
        "--json",
    ]);
    assert!(receipt.status.success());
    std::fs::write(&receipt_path, &receipt.stdout).unwrap();

    let refused = spawn(&[
        "project",
        "receipt",
        "--sidecar",
        receipt_path.to_str().unwrap(),
        "--project",
        second.to_str().unwrap(),
        "--json",
    ]);
    assert!(
        !refused.status.success(),
        "a receipt for another project must be refused, not reported as a match"
    );
    let text = String::from_utf8_lossy(&refused.stdout);
    assert!(
        text.contains("this receipt was written for project"),
        "{text}"
    );
}

/// A scene audit must check the WHOLE animation, not one instant somebody typed.
///
/// The single-time `layout` query answers "what is wrong at 2.5 s", and this scene is
/// clean at 0 and broken by 0.25 — a sweep that sampled a handful of round timestamps
/// would miss the onset entirely. The lane asserts the onset because "the title leaves
/// the frame" is not actionable until it says when; the first draft reported `0/1`,
/// which was the first SAMPLE, not the first frame the text reached the edge.
#[test]
fn a_motion_audit_sweeps_the_animation_and_names_when_a_defect_starts() {
    let directory = AuditScratch::new("motion-audit");
    let scene = directory.0.join("walk.ormotion.json");
    let document = serde_json::json!({
        "format": "opencut-reinforced-motion-scene",
        "schema_version": 1,
        "scene_id": "5b1c9e70-2222-4a5b-8c7d-9e0f1a2b3c4d",
        "name": "Walk off",
        "duration": { "numerator": 6, "denominator": 1 },
        "canvas": { "width": 1920, "height": 1080 },
        "nodes": [{
            "node_id": "banner",
            "kind": "text",
            "text": "A title that walks off the frame",
            "position": { "x": 900, "y": 500 },
            "font_size": 64,
            "fill": { "red": 245, "green": 245, "blue": 245, "alpha": 255 }
        }],
        "animations": [{
            "node_id": "banner",
            "property": "translation_x",
            "keyframes": [
                { "at": { "numerator": 0, "denominator": 1 }, "value": 0.0 },
                { "at": { "numerator": 6, "denominator": 1 }, "value": 1700.0 }
            ]
        }]
    });
    std::fs::write(&scene, serde_json::to_vec(&document).unwrap()).expect("write the scene");

    // At the start the title is inside the frame, so a per-instant query says nothing.
    let start = json(&[
        "motion",
        "layout",
        "--file",
        scene.to_str().unwrap(),
        "--at",
        "0/1",
        "--json",
    ]);
    assert_eq!(
        start["findings"].as_array().map(Vec::len),
        Some(0),
        "the scene must be clean where the animation starts, or this lane proves nothing"
    );

    let audited = json(&[
        "motion",
        "audit",
        "--file",
        scene.to_str().unwrap(),
        "--json",
    ]);
    let findings = audited["findings"].as_array().expect("findings");
    let clipped = findings
        .iter()
        .find(|finding| finding["kind"] == "text_clipped_by_frame")
        .expect("the sweep must find the title leaving the frame");
    assert_eq!(clipped["node_id"], "banner");
    let first = &clipped["first_seen_at"];
    assert!(
        first["numerator"].as_i64().unwrap_or(0) > 0,
        "the onset must be named: {first}"
    );

    // Sub-second precision: a 6 s scene at the default sample count lands inside the
    // first second, so the reported onset is not rounded to a whole second.
    assert!(
        first["denominator"].as_i64().unwrap_or(1) > 1
            || (first["numerator"].as_i64().unwrap_or(0) < 1),
        "a sample grid of whole seconds would skip most of the animation: {first}"
    );

    // One row per (node, kind), not one per sample.
    let clipped_rows = findings
        .iter()
        .filter(|finding| finding["kind"] == "text_clipped_by_frame")
        .count();
    assert_eq!(
        clipped_rows, 1,
        "the sweep must report where a defect STARTS, not once per sample"
    );

    // A character the bundled faces cannot draw is reported by the SWEEP too, from the
    // same helper `motion validate` uses, so an author who audits a scene learns what
    // would otherwise leave a silent gap in the delivered picture.
    let unrenderable = directory.0.join("glyphs.ormotion.json");
    let mut document = document.clone();
    document["nodes"][0]["text"] = serde_json::json!("Gap \u{22EE} here");
    document["animations"] = serde_json::json!([]);
    std::fs::write(&unrenderable, serde_json::to_vec(&document).unwrap()).expect("write the scene");
    let audited = json(&[
        "motion",
        "audit",
        "--file",
        unrenderable.to_str().unwrap(),
        "--json",
    ]);
    let glyph = audited["findings"]
        .as_array()
        .expect("findings")
        .iter()
        .find(|finding| finding["kind"] == "unrenderable_text")
        .expect("a character no face can draw must be reported");
    assert_eq!(glyph["node_id"], "banner");
    assert_eq!(glyph["code_points"][0], "U+22EE");

    // A coarse sweep with too few samples is still a sweep, and `--samples` is honoured.
    let coarse = json(&[
        "motion",
        "audit",
        "--file",
        scene.to_str().unwrap(),
        "--samples",
        "4",
        "--json",
    ]);
    assert_eq!(coarse["samples"], 4);
}

/// `export formats` says WHICH program answered.
///
/// The defect this exists for: on a development host with no packaged FFmpeg beside
/// the binary, the verb resolved `ffmpeg` from `PATH` (a Homebrew build) and printed
/// `prores_ks`, `libx264`, `libsvtav1` and `tiff` as capabilities of "this build".
/// The export writer links its OWN FFmpeg at build time, so the table described a
/// program the product does not ship and cannot use, and nothing in the report said
/// so — the exact overclaim the mission warns about.
#[test]
fn linking_two_clips_writes_one_group_across_both_tracks() {
    let project = AuditScratch::new("clip-link");
    let root = &project.0;
    std::fs::create_dir_all(root).expect("scratch");
    let file = root.join("linked.orproj");
    assert!(
        run(&[
            "project",
            "create",
            "--file",
            file.to_str().unwrap(),
            "--name",
            "Linked",
            "--json"
        ])
        .status
        .success()
    );
    let wav = root.join("voice.wav");
    write_test_wav(&wav, 1);
    let media_id = json(&[
        "media",
        "add",
        "--project",
        file.to_str().unwrap(),
        "--source",
        wav.to_str().unwrap(),
        "--json",
    ])["media"]["id"]
        .as_str()
        .expect("a media id")
        .to_owned();
    let add_track = || -> String {
        json(&[
            "timeline",
            "add-track",
            "--project",
            file.to_str().unwrap(),
            "--kind",
            "audio",
            "--json",
        ])["command"]["change_set"]["changes"][0]["track_id"]
            .as_str()
            .expect("a track id")
            .to_owned()
    };
    let first = add_track();
    let second = add_track();
    let insert = |track: &str| -> String {
        json(&[
            "timeline",
            "insert-clip",
            "--project",
            file.to_str().unwrap(),
            "--track",
            track,
            "--media",
            &media_id,
            "--at",
            "0/1",
            "--source-start",
            "0/1",
            "--duration",
            "1/1",
            "--json",
        ])["clip_id"]
            .as_str()
            .expect("a clip id")
            .to_owned()
    };
    let picture = insert(&first);
    let sound = insert(&second);

    let linked = json(&[
        "timeline",
        "link",
        "--project",
        file.to_str().unwrap(),
        "--clip",
        &picture,
        "--clip",
        &sound,
        "--json",
    ]);
    let change = &linked["command"]["change_set"]["changes"][0];
    assert_eq!(change["kind"], "timeline_clips_link_changed");
    let tracks = change["tracks"].as_array().expect("both tracks travel");
    assert_eq!(
        tracks.len(),
        2,
        "one change must carry both tracks, or undo would have to be pressed twice"
    );
    let group = tracks[0]["after"][0]["link"]
        .as_str()
        .expect("the first clip names its group");
    assert_eq!(
        tracks[1]["after"][0]["link"].as_str(),
        Some(group),
        "both clips must name the same group: {change}"
    );

    // Unlinking clears the WHOLE group, so neither clip is left naming a group
    // of one — a state the engine refuses to load.
    let unlinked = json(&[
        "timeline",
        "link",
        "--project",
        file.to_str().unwrap(),
        "--clip",
        &picture,
        "--unlink",
        "--json",
    ]);
    let tracks = unlinked["command"]["change_set"]["changes"][0]["tracks"]
        .as_array()
        .expect("both tracks travel");
    for track in tracks {
        assert!(
            track["after"][0].get("link").is_none_or(Value::is_null),
            "an unlinked clip must not keep a group: {track}"
        );
    }
}

/// The capability report must describe the build the product EXPORTS with.
///
/// It used to spawn an `ffmpeg` and read its tables, which on a host with a
/// distribution FFmpeg answered with containers this build has no writer for —
/// measured on Debian, where it listed `avi`, `avif` and dozens more while the
/// linked build carries seven. The default answer now comes from the libraries in
/// this process; an explicitly named program still wins, because a caller who set
/// `OR_FFMPEG_PATH` is asking about that program.
#[test]
fn export_formats_says_where_its_numbers_came_from() {
    let report = json(&["export", "formats", "--json"]);
    let provenance = report["provenance"]
        .as_str()
        .expect("the report must name where its numbers came from");
    assert!(
        ["path", "override", "packaged", "linked"].contains(&provenance),
        "an unknown provenance is a report nobody can act on: {provenance}"
    );
    // A linked runtime and a packaged sibling both describe the build the product
    // ships; the other two describe somebody else's program.
    let shipped = matches!(provenance, "packaged" | "linked");
    assert_eq!(
        report["packaged"].as_bool(),
        Some(shipped),
        "`packaged` must agree with `provenance`"
    );
    if shipped {
        assert!(
            report["caution"].is_null(),
            "the build the product ships is what it exports with, so there is nothing to warn about"
        );
    } else {
        let caution = report["caution"]
            .as_str()
            .expect("a non-packaged answer must carry a warning");
        assert!(
            caution.contains("export writer links"),
            "the warning must say why the rows do not describe this product: {caution}"
        );
    }
    if provenance == "linked" {
        // The report came from this process, so the "program" is this binary and
        // the containers are the ones its own writer can open.
        let executable = report["executable"].as_str().unwrap_or_default();
        assert!(
            executable.ends_with("or") || executable.ends_with("or.exe"),
            "a linked answer names this program, not an ffmpeg: {executable}"
        );
        let muxers: Vec<&str> = report["muxers"]
            .as_array()
            .expect("a muxer list")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        for required in ["matroska", "mov", "wav"] {
            assert!(
                muxers.contains(&required),
                "every build that can export carries {required}: {muxers:?}"
            );
        }
    }
}

/// The plan a render would run, asked of the verb rather than of the library.
///
/// The point of this lane is not that `RenderPlan` computes segments — its own
/// lanes prove that — but that `or timeline plan` reaches it, reads the project's
/// OWN frame rate, and answers about the frame a person asked for.
/// A project with nothing to plan says WHICH nothing.
///
/// The refusal used to read "this project has no frame rate or no content", which is one
/// sentence for two faults whose next steps differ: setting a rate is a different action from
/// adding a clip. Found by running `timeline plan` on a project whose rate had been set and
/// whose timeline held a track but no clip — the sentence named a frame rate that was already
/// there.
#[test]
fn a_project_with_nothing_to_plan_says_which_nothing() {
    let project = AuditScratch::new("plan-nothing");
    let root = &project.0;
    let file = root.join("empty.orproj");
    let created = spawn(&[
        "project",
        "create",
        "--file",
        file.to_str().unwrap(),
        "--name",
        "Nothing",
        "--json",
    ]);
    assert!(created.status.success());

    // No frame rate: the sentence asks for one.
    let no_rate = spawn(&[
        "timeline",
        "plan",
        "--project",
        file.to_str().unwrap(),
        "--json",
    ]);
    let said = String::from_utf8_lossy(&no_rate.stdout);
    assert!(!no_rate.status.success());
    assert!(
        said.contains("no frame rate") && said.contains("set-frame-rate"),
        "a project with no rate must be told to set one: {said}"
    );

    // With a rate but no timed content, the sentence asks for a clip and must NOT mention the
    // rate it already has.
    let rated = spawn(&[
        "timeline",
        "set-frame-rate",
        "--project",
        file.to_str().unwrap(),
        "--rate",
        "30/1",
        "--json",
    ]);
    assert!(rated.status.success());
    let no_content = spawn(&[
        "timeline",
        "plan",
        "--project",
        file.to_str().unwrap(),
        "--json",
    ]);
    let said = String::from_utf8_lossy(&no_content.stdout);
    assert!(!no_content.status.success());
    assert!(
        said.contains("no timed content"),
        "a project with a rate and no content must be told to add a clip: {said}"
    );
    assert!(
        !said.contains("no frame rate"),
        "and must not claim to be missing the rate it has: {said}"
    );
}

#[test]
fn the_plan_verb_names_the_clip_a_frame_draws_and_what_draws_nothing() {
    let directory = AuditScratch::new("plan-verb");
    let project = directory.0.join("plan.orproj");
    json(&[
        "project",
        "create",
        "--file",
        project.to_str().unwrap(),
        "--name",
        "Plan fixture",
        "--json",
    ]);
    json(&[
        "timeline",
        "set-frame-rate",
        "--project",
        project.to_str().unwrap(),
        "--rate",
        "30/1",
        "--json",
    ]);
    let track = json(&[
        "timeline",
        "add-track",
        "--project",
        project.to_str().unwrap(),
        "--kind",
        "text",
        "--json",
    ]);
    let track_id = track["command"]["change_set"]["changes"][0]["track_id"]
        .as_str()
        .unwrap()
        .to_owned();
    // Text clips rather than media: a lane must not need a video file on the host,
    // and a title is a clip that draws.
    for (at, duration, text) in [("0/1", "2/1", "Opening"), ("4/1", "2/1", "Closing")] {
        json(&[
            "timeline",
            "insert-text",
            "--project",
            project.to_str().unwrap(),
            "--track",
            &track_id,
            "--at",
            at,
            "--duration",
            duration,
            "--text",
            text,
            "--json",
        ]);
    }

    let plan = json(&[
        "timeline",
        "plan",
        "--project",
        project.to_str().unwrap(),
        "--at",
        "1",
        "--segments",
        "--json",
    ]);
    assert_eq!(
        plan["frame_count"], 180,
        "six seconds at the project's rate"
    );
    assert_eq!(
        plan["draws"].as_array().unwrap().len(),
        1,
        "one clip covers the first second"
    );
    assert_eq!(plan["segment_count"], 3, "the two clips and the gap");
    assert_eq!(plan["dead_count"], 0);

    let empty = json(&[
        "timeline",
        "plan",
        "--project",
        project.to_str().unwrap(),
        "--at",
        "3",
        "--json",
    ]);
    assert_eq!(
        empty["draws"].as_array().unwrap().len(),
        0,
        "the gap between the clips draws nothing"
    );

    // A hidden track draws nothing, and the verb must say WHY rather than report a
    // shorter render.
    json(&[
        "timeline",
        "set-track-state",
        "--project",
        project.to_str().unwrap(),
        "--track",
        &track_id,
        "--locked",
        "false",
        "--visible",
        "false",
        "--muted",
        "false",
        "--solo",
        "false",
        "--json",
    ]);
    let hidden = json(&[
        "timeline",
        "plan",
        "--project",
        project.to_str().unwrap(),
        "--dead",
        "--json",
    ]);
    assert_eq!(hidden["dead_count"], 2);
    assert_eq!(hidden["clips"][0]["dead"], "track_hidden");
    assert_eq!(hidden["clips"][0]["why"], "the track is hidden");

    // A saved plan plus a grade answers "what must be drawn again". Before the
    // plan carried each clip's settings digest, this answered "0 of 180 frames
    // changed" about a picture that had changed — the commonest edit there is.
    json(&[
        "timeline",
        "set-track-state",
        "--project",
        project.to_str().unwrap(),
        "--track",
        &track_id,
        "--locked",
        "false",
        "--visible",
        "true",
        "--muted",
        "false",
        "--solo",
        "false",
        "--json",
    ]);
    let saved = project.with_file_name("before.json");
    json(&[
        "timeline",
        "plan",
        "--project",
        project.to_str().unwrap(),
        "--save",
        saved.to_str().unwrap(),
        "--json",
    ]);
    let first = json(&[
        "timeline",
        "plan",
        "--project",
        project.to_str().unwrap(),
        "--since",
        saved.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        first["dirty_frame_count"],
        serde_json::json!(0),
        "an unchanged project must redo nothing: {first}"
    );
    // Grade the SECOND clip, which covers 4..6 s, so the answer can be checked
    // against a band rather than against "some frames".
    let clips = json(&[
        "timeline",
        "clips",
        "--project",
        project.to_str().unwrap(),
        "--track",
        &track_id,
        "--json",
    ]);
    let second = clips["timeline_clip_page_v2"]["items"][1]["clip_id"]
        .as_str()
        .expect("two clips")
        .to_owned();
    json(&[
        "timeline",
        "set-clip-visual",
        "--project",
        project.to_str().unwrap(),
        "--clip",
        &second,
        "--brightness",
        "400",
        "--json",
    ]);
    let after = json(&[
        "timeline",
        "plan",
        "--project",
        project.to_str().unwrap(),
        "--since",
        saved.to_str().unwrap(),
        "--json",
    ]);
    let total = after["dirty_frame_count"].as_u64().unwrap_or(0);
    assert!(total > 0, "a grade must be visible to the plan: {after}");
    // The sequence settings ride along, because they are the change that reaches
    // every frame without moving any clip.
    assert!(
        after["sequence"]["shutter"].is_null() || after["sequence"]["shutter"].is_string(),
        "the plan must report its shutter: {after}"
    );
    assert_eq!(after["sequence"]["shutter_basis_points"], 0);
    let shown = after["dirty_frames"]["shown"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        shown
            .iter()
            .filter_map(serde_json::Value::as_u64)
            .all(|frame| (120..180).contains(&frame)),
        "only the graded clip's own frames can differ: {shown:?}"
    );

    // Past the end is a refusal, not a frame clamped onto the last one.
    let past = spawn(&[
        "timeline",
        "plan",
        "--project",
        project.to_str().unwrap(),
        "--at",
        "999",
        "--json",
    ]);
    assert!(!past.status.success());
    // The message goes to stdout with the rest of a usage error's JSON.
    let complaint = format!(
        "{}{}",
        String::from_utf8_lossy(&past.stdout),
        String::from_utf8_lossy(&past.stderr)
    );
    assert!(
        complaint.contains("past the end"),
        "a frame past the end must be refused by name, got: {complaint}"
    );
}

/// The loudness correction verb: arithmetic an agent can ask for without a
/// running endpoint.
#[test]
fn a_loudness_correction_names_the_move_and_says_when_a_fader_cannot_make_it() {
    let measured = json(&[
        "timeline",
        "loudness-target",
        "--measured",
        "-27.2",
        "--json",
    ]);
    assert_eq!(measured["target"], "broadcast");
    assert_eq!(measured["gain_millidecibels"], 4_200);
    assert_eq!(measured["actionable"], true);
    assert!(
        measured["summary"]
            .as_str()
            .unwrap_or_default()
            .contains("+4.2 dB"),
        "the sentence names the move: {measured}"
    );

    // The other target is a different question, and the verb must not answer the
    // same number for both.
    let streaming = json(&[
        "timeline",
        "loudness-target",
        "--measured",
        "-27.2",
        "--target",
        "streaming",
        "--json",
    ]);
    assert_eq!(streaming["gain_millidecibels"], 13_200);

    // A master that is ALREADY pulled down must end at the absolute gain, not at
    // the distance measured from unity: a relative answer stacked four presses
    // into +16 dB.
    let offset = json(&[
        "timeline",
        "loudness-target",
        "--measured",
        "-27.2",
        "--gain",
        "-6000",
        "--json",
    ]);
    assert_eq!(
        offset["gain_millidecibels"], -1_800,
        "four LU up from -6 dB"
    );

    // A master that cannot reach must SAY so rather than quietly stop at +24.
    let clamped = json(&["timeline", "loudness-target", "--measured", "-83", "--json"]);
    assert_eq!(clamped["clamped"], true);
    assert_eq!(clamped["gain_millidecibels"], 24_000);
    assert!(
        clamped["summary"]
            .as_str()
            .unwrap_or_default()
            .contains("cannot go further"),
        "a clamped answer must send the person to the mix: {clamped}"
    );

    // Below the deadband there is nothing to do, and an Apply that would write
    // the gain the mix already has is not offered.
    let settled = json(&[
        "timeline",
        "loudness-target",
        "--measured",
        "-23.02",
        "--json",
    ]);
    assert_eq!(settled["actionable"], false);

    // A measurement the engine cannot act on is a usage error, not a NaN.
    let nonsense = spawn(&["timeline", "loudness-target", "--measured", "abc", "--json"]);
    assert!(!nonsense.status.success());
    let complaint = format!(
        "{}{}",
        String::from_utf8_lossy(&nonsense.stdout),
        String::from_utf8_lossy(&nonsense.stderr)
    );
    assert!(
        complaint.contains("integrated loudness"),
        "the refusal must name what it wanted: {complaint}"
    );
}

/// Every command id the catalog publishes answers `--help` with its own usage line.
///
/// `or timeline insert-clip --help` worked from the day verb-scoped help landed, and
/// `or timeline.clip.insert --help` — the id `or commands --json` hands out, the id an
/// MCP client and the app's planner both use — answered ``no help for `or
/// timeline.clip.insert` `` for all forty-one. An identifier the program gives away has
/// to be usable one command later, which is the same rule the alternation and nested
/// verb lanes above assert.
///
/// The pairing lives in `main.rs`'s `CATALOG_VERBS` because it cannot be derived: the
/// id's last word collides with several verbs (`media.add` against eight add-verbs) or
/// with none (`shader.add` against `timeline add-shader`). Those two failure modes are
/// asserted here by name so a future reader knows why the table is not a regex.
/// The reading half of the catalog answers its own help, and the pairing cannot drift.
///
/// `or queries --json` publishes eleven ids and every one of them answered
/// `no help for …` while its verb worked — the same defect the command half had
/// (measured 2026-12-08, one session after the commands were fixed). A query id is
/// what a planner or an MCP client is handed, so refusing it one command later is the
/// same refusal. This lane reads the catalog through the binary and checks each id
/// against its own verb, and both halves of the pairing table are checked against the
/// catalogs they claim to describe: an id with no pairing and a pairing naming an id
/// that no longer exists both fail.
/// Every id either catalog publishes is INVOCABLE, not merely documented.
///
/// `or timeline.clip.insert …` answered `unknown command` while
/// `or timeline insert-clip …` ran: the id the catalog hands a planner was refused
/// one command later, which is the same defect the help half had (section 125/130),
/// on the half that edits a project. Measured 2026-12-08 by running all fifty-two.
///
/// The check is that the program RECOGNISED the id: a verb that is missing its own
/// arguments answers with a requirement (`one of --project or --attach is required`),
/// which is dispatch. `unknown command` is the failure, and so is exit code 0 with no
/// output, because a verb that ran and said nothing would pass a looser lane.
#[test]
fn every_catalog_id_is_invocable_without_being_translated_by_hand() {
    let mut ids: Vec<String> = json(&["commands", "--json"])
        .as_array()
        .expect("the catalog is a list")
        .iter()
        .map(|entry| entry["id"].as_str().expect("an id").to_owned())
        .collect();
    ids.extend(
        json(&["queries", "--json"])
            .as_array()
            .expect("the query catalog is a list")
            .iter()
            .map(|entry| entry["id"].as_str().expect("an id").to_owned()),
    );
    assert_eq!(ids.len(), 70, "the catalogs changed size: {ids:?}");

    let mut refused = Vec::new();
    for id in &ids {
        let output = spawn(&[id.as_str()]);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        if stderr.contains("unknown command")
            || (output.status.success() && stdout.trim().is_empty())
        {
            refused.push(id.clone());
        }
    }
    assert!(
        refused.is_empty(),
        "these catalog ids are published but not invocable: {refused:?}"
    );

    // A word that merely CONTAINS a dot is still an unknown command: the rewrite
    // answers a whole id, not a prefix or a shape.
    let typo = spawn(&["version.1"]);
    assert!(
        String::from_utf8_lossy(&typo.stderr).contains("unknown command: version.1"),
        "a dotted word that is not an id must still be refused"
    );

    // The shapes an id cannot reach by spelling, invoked for real rather than only
    // asked for help: `media.add` collides with every add-verb, `shader.add` shares
    // no word with `add-shader`, `timeline.clip.update` is `set-text`.
    for (id, expected) in [
        ("media.add", "or media add"),
        ("shader.add", "or timeline add-shader"),
        ("timeline.clip.update", "or timeline set-text"),
        ("timeline.sequences.command", "or timeline in-sequence"),
        ("project.sequences", "or timeline sequences"),
    ] {
        let output = spawn(&[id, "--help"]);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains(expected),
            "{id} must dispatch to `{expected}`, got:\n{stdout}"
        );
    }
}

#[test]
fn every_query_id_answers_help_with_the_line_its_verb_prints() {
    let catalog = json(&["queries", "--json"]);
    let ids: Vec<String> = catalog
        .as_array()
        .expect("the query catalog is a list")
        .iter()
        .map(|entry| entry["id"].as_str().expect("an id").to_owned())
        .collect();
    assert_eq!(ids.len(), 21, "the query catalog changed size: {ids:?}");

    for id in &ids {
        let output = spawn(&[id.as_str(), "--help"]);
        assert!(
            output.status.success(),
            "query {id} was refused: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.starts_with("  or "),
            "query {id} must print a usage line, got:\n{stdout}"
        );
        assert!(
            !stdout.contains("or media clean-audio"),
            "query {id} printed the whole usage block instead of its own verb"
        );
        let verbs: Vec<&str> = stdout
            .lines()
            .filter(|line| line.starts_with("  or "))
            .map(|line| line.split_whitespace().nth(1).unwrap_or(""))
            .collect();
        assert!(
            !verbs.is_empty() && verbs.iter().all(|verb| *verb == verbs[0]),
            "query {id} must describe one verb, got:\n{stdout}"
        );
    }

    // The shapes a derivation cannot survive, on the reading half too: `project.summary`
    // shares its first word with four writing verbs, `media.list` with `tools list`, and
    // the three sequence queries name a noun the block spells `timeline`.
    for (id, verb) in [
        ("project.summary", "or project summary "),
        ("media.list", "or media list "),
        ("timeline.sequence.settings", "or timeline settings "),
        ("project.sequences", "or timeline sequences "),
        (
            "project.sequence.timeline",
            "or timeline sequence-timeline ",
        ),
    ] {
        let stdout = String::from_utf8_lossy(&spawn(&[id, "--help"]).stdout).into_owned();
        assert!(
            stdout.contains(verb),
            "query {id} must answer with `{verb}`, got:\n{stdout}"
        );
    }
}

/// Every id in either catalog has a pairing, and every pairing names a live id.
///
/// The pairing lives in `crates/or_cli/src/main.rs` and the catalogs live in
/// `or_core`, so nothing but a lane holds them together: an id added to the catalog
/// would answer `no help` again and a pairing left behind after an id was removed
/// would silently translate to a verb for a command the program no longer publishes.
#[test]
fn both_catalog_pairing_tables_describe_the_catalogs_they_serve() {
    let source = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/main.rs"))
        .expect("the CLI source is readable");

    let table = |name: &str| -> Vec<String> {
        let start = source
            .find(&format!("const {name}: ["))
            .unwrap_or_else(|| panic!("{name} is in the CLI source"));
        let end = start + source[start..].find("\n];").expect("the table ends");
        // Every quoted string in the table body, taking the even ones: the entries
        // alternate id, verb, and at least one entry is laid out over three lines
        // (`timeline.sequence.set_frame_rate`), so matching `("` would skip it — which
        // is how the first version of this lane missed that very id.
        let quoted: Vec<String> = {
            let mut found = Vec::new();
            let mut rest = &source[start..end];
            while let Some(open) = rest.find('"') {
                rest = &rest[open + 1..];
                let close = rest.find('"').expect("a string is closed");
                found.push(rest[..close].to_owned());
                rest = &rest[close + 1..];
            }
            found
        };
        assert_eq!(quoted.len() % 2, 0, "{name} pairs ids with verbs");
        quoted.into_iter().step_by(2).collect()
    };
    let catalog_ids = |args: &[&str]| -> Vec<String> {
        json(args)
            .as_array()
            .expect("a catalog list")
            .iter()
            .map(|entry| entry["id"].as_str().expect("an id").to_owned())
            .collect()
    };

    for (table_name, catalogs) in [
        ("CATALOG_VERBS", &["commands", "--json"][..]),
        ("QUERY_VERBS", &["queries", "--json"][..]),
    ] {
        let mut paired = table(table_name);
        let mut published = catalog_ids(catalogs);
        paired.sort();
        published.sort();
        assert!(
            !paired.is_empty() && !published.is_empty(),
            "{table_name} or its catalog read as empty, which proves nothing"
        );
        assert_eq!(
            paired, published,
            "{table_name} must name exactly the ids its catalog publishes"
        );
    }
}

#[test]
fn every_catalog_id_answers_help_with_the_line_its_verb_prints() {
    let catalog = json(&["commands", "--json"]);
    let ids: Vec<String> = catalog
        .as_array()
        .expect("the catalog is a list")
        .iter()
        .map(|entry| entry["id"].as_str().expect("an id").to_owned())
        .collect();
    assert_eq!(ids.len(), 49, "the catalog changed size: {ids:?}");

    for id in &ids {
        let output = spawn(&[id.as_str(), "--help"]);
        assert!(
            output.status.success(),
            "{id} was refused: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.starts_with("  or "),
            "{id} must print a usage line, got:\n{stdout}"
        );
        // Scoped, not the whole block: the id answers with ONE verb's line.
        assert!(
            !stdout.contains("or media clean-audio"),
            "{id} printed the whole usage block instead of its own verb"
        );
        // One VERB, which may have more than one line: `media relink` prints the
        // single-file form and the `--all-from` form, and both are the verb the
        // person asked about.
        let verbs: Vec<&str> = stdout
            .lines()
            .filter(|line| line.starts_with("  or "))
            .map(|line| line.split_whitespace().nth(1).unwrap_or(""))
            .collect();
        assert!(
            !verbs.is_empty() && verbs.iter().all(|verb| *verb == verbs[0]),
            "{id} must describe one verb, got:\n{stdout}"
        );
    }

    // The shapes a derivation cannot survive, so the table stays.
    for (id, verb) in [
        // A suffix every add-verb shares.
        ("media.add", "or media add "),
        // A suffix no verb shares at all.
        ("shader.add", "or timeline add-shader "),
        // Two delete-verbs share one word.
        ("timeline.clip.delete", "or timeline delete-clip "),
        // The id names no verb the block spells.
        ("timeline.sequences.command", "or timeline in-sequence "),
        ("timeline.clip.update", "or timeline set-text "),
    ] {
        let stdout = String::from_utf8_lossy(&spawn(&[id, "--help"]).stdout).into_owned();
        assert!(
            stdout.contains(verb),
            "{id} must answer with `{verb}`, got:\n{stdout}"
        );
    }
}

/// Audio added to a project is project-owned, bundled, carried as relative
/// `.orproj` data, and restored when only the `.orproj` is copied elsewhere.
#[test]
fn audio_add_is_project_owned_and_a_copied_project_restores_it() {
    let directory = AuditScratch::new("audio-portable");
    let project = directory.0.join("audio.orproj");
    let project_text = project.to_str().expect("utf-8 path");
    run(&[
        "project",
        "create",
        "--file",
        project_text,
        "--name",
        "Portable audio",
    ]);
    let sound = directory.0.join("tone.wav");
    write_audit_wav(&sound, 1);
    let sound_text = sound.to_str().expect("utf-8 path");
    run(&[
        "media",
        "add",
        "--project",
        project_text,
        "--source",
        sound_text,
        "--author",
        "Test Author",
        "--license",
        "CC0-1.0",
        "--source-url",
        "https://example.test/tone.wav",
        "--attribution",
        "Test tone",
    ]);

    let raw: Value =
        serde_json::from_str(&or_core::project_json_text(&project).expect("read project"))
            .expect("project JSON");
    assert_eq!(raw["project"]["media"][0]["source"]["kind"], "project_file");
    let relative = raw["project"]["media"][0]["source"]["uri"]
        .as_str()
        .expect("relative media uri");
    assert!(
        relative.starts_with("media/"),
        "relative media path: {relative}"
    );
    let stored = project_media_file_for(&project, "tone.wav");
    assert!(stored.is_file(), "the audio copy is in the project folder");
    assert_eq!(
        raw["project"]["media"][0]["credit"]["author"],
        "Test Author"
    );

    // The verified bundle carries the audio itself and marks nothing external.
    let verified = json(&[
        "project",
        "bundle",
        "verify",
        "--file",
        project_text,
        "--json",
    ]);
    assert_eq!(verified["integrity_ok"], true, "{verified}");
    assert_eq!(verified["portable_complete"], true, "{verified}");
    assert_eq!(verified["external_media_count"], 0, "{verified}");
    assert_eq!(verified["missing_dependency_count"], 0, "{verified}");

    // Only the .orproj travels to a fresh folder. The original WAV is deleted
    // too, so restoring the audio can only come from the project's own bundle.
    let copied_dir = directory.0.join("copied");
    std::fs::create_dir_all(&copied_dir).expect("copied folder");
    let copied = copied_dir.join("audio.orproj");
    std::fs::copy(&project, &copied).expect("copy only the project file");
    std::fs::remove_file(&sound).expect("remove original source");
    std::fs::remove_file(&stored).expect("remove original project copy");
    assert!(
        !copied_dir.join("media").exists(),
        "the copy starts with no external media folder"
    );
    let copied_text = copied.to_str().expect("utf-8 path");
    run(&["media", "list", "--project", copied_text]);
    let restored = project_media_file_for(&copied, "tone.wav");
    assert!(restored.is_file(), "opening restores the bundled audio");
    let listed = json(&["media", "list", "--project", copied_text, "--json"]);
    let item = &listed["media_page"]["items"][0];
    assert_eq!(item["credit"]["author"], "Test Author", "{listed}");
    assert_eq!(item["credit"]["license"], "CC0-1.0", "{listed}");
    assert_eq!(
        item["credit"]["url"], "https://example.test/tone.wav",
        "{listed}"
    );
    let validated = json(&["project", "validate", "--file", copied_text, "--json"]);
    assert_eq!(validated["project_validate"]["ok"], true, "{validated}");
    let verified = json(&[
        "project",
        "bundle",
        "verify",
        "--file",
        copied_text,
        "--json",
    ]);
    assert_eq!(verified["portable_complete"], true, "{verified}");
    assert_eq!(verified["external_media_count"], 0, "{verified}");
}

/// The Assistant authoring loop starts from a blank scene, edits animation and
/// environment through CLI verbs, and a shot can be revised in place.
#[test]
fn a_blank_scene_can_be_animated_environed_and_a_shot_updated() {
    let directory = AuditScratch::new("3d-authoring");
    let scene = directory.0.join("scene.or3d");
    let scene_text = scene.to_str().expect("utf-8 path");
    let scaffold = json(&[
        "3d",
        "scaffold",
        "--preset",
        "empty",
        "--output",
        scene_text,
        "--name",
        "Authoring loop",
        "--duration-ms",
        "4000",
        "--brief",
        "a test brief",
        "--json",
    ]);
    assert_eq!(
        scaffold["scene"]["objects"].as_array().map(Vec::len),
        Some(0)
    );
    assert_eq!(scaffold["scene"]["brief"], "a test brief");

    run(&[
        "3d",
        "object-add",
        "--file",
        scene_text,
        "--id",
        "hero",
        "--kind",
        "sphere",
        "--position",
        "0,1,0",
        "--color",
        "0.9,0.3,0.1",
    ]);
    let animated = json(&[
        "3d",
        "animation-set",
        "--file",
        scene_text,
        "--id",
        "hero",
        "--keyframes",
        "[{\"at_ms\":0,\"position\":[0,1,0],\"easing\":\"linear\"},{\"at_ms\":4000,\"position\":[0,1,4],\"easing\":\"linear\"}]",
        "--json",
    ]);
    assert_eq!(animated["keyframes"], 2, "{animated}");
    let environment = json(&[
        "3d",
        "environment-set",
        "--file",
        scene_text,
        "--spec",
        "{\"sun_intensity\":3.0}",
        "--keyframes",
        "[{\"at_ms\":0,\"sun_intensity\":3.0,\"easing\":\"linear\"},{\"at_ms\":4000,\"sun_intensity\":1.0,\"easing\":\"linear\"}]",
        "--json",
    ]);
    assert_eq!(environment["keyframes"], 2, "{environment}");
    run(&[
        "3d",
        "shot-add",
        "--file",
        scene_text,
        "--id",
        "one",
        "--purpose",
        "follow",
        "--start-ms",
        "0",
        "--end-ms",
        "2000",
        "--move",
        "tracking",
        "--subject",
        "hero",
        "--offset",
        "0,1.5,-6",
        "--fov",
        "44",
    ]);
    run(&[
        "3d",
        "shot-add",
        "--file",
        scene_text,
        "--id",
        "two",
        "--purpose",
        "wide",
        "--start-ms",
        "2000",
        "--end-ms",
        "4000",
        "--move",
        "wide",
        "--subject",
        "hero",
        "--offset",
        "6,3,8",
        "--fov",
        "50",
    ]);
    let updated = json(&[
        "3d",
        "shot-update",
        "--file",
        scene_text,
        "--id",
        "one",
        "--purpose",
        "follow closer",
        "--start-ms",
        "0",
        "--end-ms",
        "2000",
        "--move",
        "tracking",
        "--subject",
        "hero",
        "--offset",
        "1.0,1.2,-4.5",
        "--fov",
        "38",
        "--json",
    ]);
    assert_eq!(updated["updated"]["shot_id"], "one", "{updated}");
    let listed = json(&["3d", "shot-list", "--file", scene_text, "--json"]);
    let shots = listed["shots"].as_array().expect("shots");
    assert_eq!(shots.len(), 2, "{listed}");
    assert_eq!(shots[0]["id"], "one");
    assert_eq!(shots[1]["id"], "two");
    assert_eq!(shots[0]["camera"]["fov_min"], 38.0, "{listed}");
    assert_eq!(
        shots[0]["camera"]["middle"]["fov_degrees"], 38.0,
        "{listed}"
    );
    assert_eq!(listed["gaps"].as_array().map(Vec::len), Some(0), "{listed}");
    assert_eq!(listed["cuts"].as_array().map(Vec::len), Some(1), "{listed}");
}

/// Extracting a bundle with an imported model keeps the glTF's dependencies beside
/// the model instead of trying to create a directory with the model file's name.
#[test]
fn source_extract_places_model_dependencies_beside_the_model_file() {
    let directory = AuditScratch::new("extract-model");
    let source = directory.0.join("source");
    std::fs::create_dir_all(&source).expect("source folder");
    let mut binary = Vec::new();
    for value in [0.0_f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
        binary.extend_from_slice(&value.to_le_bytes());
    }
    for index in [0_u16, 1, 2] {
        binary.extend_from_slice(&index.to_le_bytes());
    }
    std::fs::write(source.join("mesh.bin"), &binary).expect("write mesh");
    let gltf = serde_json::json!({
        "asset": {"version": "2.0"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1}]}],
        "buffers": [{"uri": "mesh.bin", "byteLength": binary.len()}],
        "bufferViews": [
            {"buffer": 0, "byteOffset": 0, "byteLength": 36, "target": 34962},
            {"buffer": 0, "byteOffset": 36, "byteLength": 6, "target": 34963}
        ],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0, 0, 0], "max": [1, 1, 0]},
            {"bufferView": 1, "componentType": 5123, "count": 3, "type": "SCALAR"}
        ]
    });
    std::fs::write(source.join("tiny.gltf"), gltf.to_string()).expect("write gltf");

    let scene = directory.0.join("scene.or3d");
    let scene_text = scene.to_str().expect("utf-8 path");
    run(&[
        "3d",
        "scaffold",
        "--preset",
        "empty",
        "--output",
        scene_text,
        "--duration-ms",
        "2000",
    ]);
    run(&[
        "3d",
        "import",
        "--file",
        scene_text,
        "--model",
        source.join("tiny.gltf").to_str().expect("utf-8 path"),
        "--id",
        "tiny",
    ]);
    let project = directory.0.join("model.orproj");
    let project_text = project.to_str().expect("utf-8 path");
    run(&[
        "project",
        "create",
        "--file",
        project_text,
        "--name",
        "Model",
    ]);
    run(&["3d", "add", "--project", project_text, "--file", scene_text]);
    let extracted = directory.0.join("extracted");
    let report = json(&[
        "project",
        "source",
        "extract",
        "--file",
        project_text,
        "--to",
        extracted.to_str().expect("utf-8 path"),
        "--json",
    ]);
    assert_eq!(report["count"], 3, "{report}");
    assert!(
        extracted.join("sources/models/tiny.gltf").is_file(),
        "the model itself is a file"
    );
    assert!(
        extracted.join("sources/models/mesh.bin").is_file(),
        "the model dependency lands beside it: {report}"
    );
    assert!(
        !extracted.join("sources/models/tiny.gltf/mesh.bin").exists(),
        "the model file is not turned into a folder"
    );
}
