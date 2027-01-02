#![recursion_limit = "512"]

mod commands;
mod renderable;

use std::ffi::{OsStr, OsString};
use std::process::ExitCode;

fn main() -> ExitCode {
    // A debug build on Windows gets a 1 MB main-thread stack, and the command
    // path (a project document plus the timeline command enums) overflows it:
    // `or timeline set-frame-rate --project …` answered STATUS_STACK_OVERFLOW
    // (0xC00000FD) on a Windows debug build while the release binary and the
    // Linux/macOS 8 MB stacks were fine. Run the whole CLI on a thread with a
    // 32 MB stack so every build and host has the same headroom; the output and
    // the exit code are the same because this is still the only main work.
    let worker = std::thread::Builder::new()
        .name("or-main".to_owned())
        .stack_size(32 * 1024 * 1024)
        .spawn(real_main);
    match worker {
        Ok(handle) => handle.join().unwrap_or_else(|_| ExitCode::from(1)),
        // A thread cannot be spawned: fall through on this thread rather than
        // refusing to work.
        Err(_) => real_main(),
    }
}

fn real_main() -> ExitCode {
    // Every verb that reads, draws or exports media uses the FFmpeg runtime
    // this binary links rather than an external `ffprobe`/`ffmpeg`. It runs
    // before the argument parse so no verb can reach a media read first.
    or_app_bridge::platform::install_active_platform();
    or_media::install_linked_runtime();
    // A catalog id is what the catalog HANDS to a planner, an MCP client and the
    // agent guides, so it has to be invocable, not merely documented. It was not:
    // `or timeline.clip.insert …` answered `unknown command` while
    // `or timeline insert-clip …` ran, so an identifier the program published was
    // refused one command later — the same defect the help half had, on the half
    // that actually edits a project. Measured 2026-12-08 by running every id.
    let args = hoist_json_flag(dispatch_catalog_id(std::env::args_os().skip(1).collect()));
    // A bare `--help` is the whole CLI's help and is handled by `run_bootstrap`.
    // This block is only for a verb path, so the empty path must fall through
    // rather than answer "no help for `or `".
    if args.len() > 1
        && args
            .iter()
            .any(|argument| is(argument, "--help") || is(argument, "-h"))
    {
        let path: Vec<String> = args
            .iter()
            .filter(|argument| !is(argument, "--help") && !is(argument, "-h"))
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect();
        // A catalog id (`timeline.clip.insert`) and the verb that answers for it
        // (`timeline insert-clip`) are spelled differently, so an id is translated
        // before the usage block is asked. Without this every one of the forty-one
        // ids answered `no help for …` even though `or <verb> --help` worked.
        let path = catalog_verb(&path).unwrap_or(path);
        return match help_lines_for(&path) {
            Some(answer) => {
                println!("{answer}");
                ExitCode::SUCCESS
            }
            None => {
                // A verb with no usage line is a verb the CLI does not have, and
                // saying so is more useful than printing the whole block.
                eprintln!(
                    "no help for `or {}`\n\nRun `or --help` for every verb.",
                    path.join(" ")
                );
                ExitCode::from(2)
            }
        };
    }
    if args
        .first()
        .is_some_and(|argument| is_semantic_command(argument))
    {
        return match commands::run(args) {
            Ok(commands::CommandOutput::Immediate(output)) => {
                println!("{output}");
                ExitCode::SUCCESS
            }
            Ok(commands::CommandOutput::Serve {
                server,
                startup,
                json,
            }) => {
                println!("{startup}");
                let _ = std::io::Write::flush(&mut std::io::stdout());
                match server.wait() {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(error) => {
                        let error = commands::CliError::ipc(error, json);
                        eprintln!("{}", error.render());
                        ExitCode::from(error.exit_code())
                    }
                }
            }
            Err(error) => {
                if error.json() {
                    println!("{}", error.render());
                } else {
                    eprintln!("{}", error.render());
                }
                ExitCode::from(error.exit_code())
            }
        };
    }

    match run_bootstrap(args) {
        Ok(output) => {
            println!("{output}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}

fn run_bootstrap(args: Vec<OsString>) -> Result<String, String> {
    if args.is_empty()
        || (args.len() == 1 && is(&args[0], "--help"))
        || (args.len() == 1 && is(&args[0], "-h"))
    {
        return Ok(usage().to_owned());
    }

    if args.first().is_some_and(|argument| is(argument, "tools")) {
        return run_tools(&args[1..]);
    }

    let command = &args[0];
    // A word `or` does not take is refused with the words it does take, and
    // nothing else. This block used to answer every one of them by printing the
    // whole usage block, 18 830 bytes of it, so `or projet`, `or timelinez --json`
    // and `or --json` each cost a screenful and named the mistake in one line at
    // the top. The words come from `usage()` itself, so this list cannot drift
    // from the block it is standing in for.
    let mut rest = args[1..].iter();
    if !is_bootstrap_word(command) {
        return Err(refuse_word(command));
    }
    let json = match (rest.next(), rest.next()) {
        (None, _) => false,
        (Some(flag), None) if is(flag, "--json") => true,
        (Some(flag), None) => {
            return Err(format!(
                "{}{}\n\n{} takes only --json.\nRun `or --help` for every verb.",
                if flag.to_string_lossy().starts_with('-') {
                    "unknown option: "
                } else {
                    "unexpected argument: "
                },
                flag.to_string_lossy(),
                command.to_string_lossy(),
            ));
        }
        (Some(_), Some(extra)) => {
            return Err(format!(
                "unexpected argument: {}\n\n{} takes at most one more word, --json.\nRun `or --help` for every verb.",
                extra.to_string_lossy(),
                command.to_string_lossy(),
            ));
        }
    };

    if is(command, "version") {
        let info = or_core::app_info();
        if json {
            serde_json::to_string_pretty(&info).map_err(|error| error.to_string())
        } else {
            Ok(format!("{} {}", info.name, info.version))
        }
    } else if is(command, "health") {
        let health = or_core::health();
        if json {
            serde_json::to_string_pretty(&health).map_err(|error| error.to_string())
        } else {
            Ok(health.status)
        }
    } else if is(command, "capabilities") {
        let capabilities = or_core::capabilities();
        if json {
            serde_json::to_string_pretty(&serde_json::json!({ "capabilities": capabilities }))
                .map_err(|error| error.to_string())
        } else {
            Ok(capabilities
                .iter()
                .map(|capability| format!("{} v{}", capability.id, capability.version))
                .collect::<Vec<_>>()
                .join("\n"))
        }
    } else {
        // Unreachable in practice: every word `is_bootstrap_word` accepts is
        // answered above. Kept so a new bootstrap verb fails loudly rather than
        // silently falling through to the usage block.
        Err(refuse_word(command))
    }
}

/// The words `or` itself takes, read out of the usage block rather than repeated.
///
/// A hand-written list here would be a second description of `usage()`, which is
/// the defect this crate has paid for twice (`TIMELINE_ACTIONS` against the help
/// block, `SEQUENCE_EDIT_COMMANDS` against the catalog). The first word after `or`
/// is the verb; `or <version|health|capabilities> [--json]` spells three on one
/// line, so a word wrapped in `<>` is split on `|`.
fn bootstrap_words() -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    for line in usage().lines() {
        let mut parts = line.split_whitespace();
        if parts.next() != Some("or") {
            continue;
        }
        let Some(first) = parts.next() else {
            continue;
        };
        if first.starts_with('<') {
            for spelling in first.trim_matches('<').trim_end_matches('>').split('|') {
                if !spelling.is_empty() && !words.iter().any(|word| word == spelling) {
                    words.push(spelling.to_owned());
                }
            }
        } else if !first.starts_with('-')
            && !first.starts_with('|')
            && !words.iter().any(|word| word == first)
        {
            words.push(first.to_owned());
        }
    }
    words
}

fn is_bootstrap_word(word: &OsStr) -> bool {
    bootstrap_words()
        .iter()
        .any(|candidate| word == OsStr::new(candidate))
}

/// `unknown command` for a whole word, with the nearest verb when there is one.
///
/// A typo is the reason this refusal exists, and the answer to a typo is the word
/// the person meant. Off by one edit, off by a trailing letter, or a prefix of a
/// longer verb are all the same mistake, so all three are tried.
fn refuse_word(command: &OsStr) -> String {
    let typed = command.to_string_lossy();
    if typed.starts_with('-') {
        return format!(
            "unknown option: {typed}\n\nThe verb comes first: `or <verb> --json`.\nRun `or --help` for every verb."
        );
    }
    let words = bootstrap_words();
    let mut answer = format!("unknown command: {typed}");
    if let Some(near) = closest_word(&typed, &words) {
        answer.push_str(&format!("\n\ndid you mean `or {near}`?"));
    }
    answer.push_str(&format!(
        "\n\nor takes: {}.\nRun `or --help` for every verb.",
        words.join(", ")
    ));
    answer
}

/// The nearest candidate within one edit, else a candidate the typed word prefixes.
fn closest_word<'a>(typed: &str, candidates: &'a [String]) -> Option<&'a String> {
    if typed.is_empty() {
        return None;
    }
    let budget = if typed.len() >= 6 { 2 } else { 1 };
    let mut best: Option<(usize, &String)> = None;
    for candidate in candidates {
        let distance = edit_distance(typed, candidate);
        if distance <= budget && best.is_none_or(|(closest, _)| distance < closest) {
            best = Some((distance, candidate));
        }
    }
    if let Some((_, candidate)) = best {
        return Some(candidate);
    }
    // `timeline` prefixes `timelinez` only in the other direction, so also accept
    // a candidate the typed word begins: `time` is on its way to `timeline`.
    candidates
        .iter()
        .filter(|candidate| candidate.starts_with(typed) || typed.starts_with(candidate.as_str()))
        .min_by_key(|candidate| candidate.len())
}

/// Levenshtein distance over characters, two rows at a time.
fn edit_distance(left: &str, right: &str) -> usize {
    let right: Vec<char> = right.chars().collect();
    let mut previous: Vec<usize> = (0..=right.len()).collect();
    let mut current = vec![0usize; right.len() + 1];
    for (row, left_char) in left.chars().enumerate() {
        current[0] = row + 1;
        for (column, right_char) in right.iter().enumerate() {
            let substitution = previous[column] + usize::from(left_char != *right_char);
            current[column + 1] = (previous[column + 1] + 1)
                .min(current[column] + 1)
                .min(substitution);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[right.len()]
}

/// `or tools` reports what this machine can actually run.
///
/// The same catalog and probe the app uses; the CLI never guesses from a file
/// being present, and it never installs anything.
/// The flags `or tools` itself takes for one action, before any `--`.
///
/// Read by `refuse_unknown_tools_flags`. A flag outside this list is a typo, and
/// `or tools list --jsonn` used to print the whole table as if nothing had been asked:
/// the only verb family in the CLI that parsed nothing and therefore refused nothing,
/// which is the same failure `every_nested_reading_verb_refuses_an_option_it_does_not_take`
/// found in `effects presets list`. Arguments after `--` are the companion's and are
/// never checked here.
fn tools_flags(action: Option<&str>, sub_action: Option<&str>) -> Option<&'static [&'static str]> {
    const PLAIN: &[&str] = &["--json"];
    const JOB: &[&str] = &[
        "--json",
        "--input",
        "--artboard",
        "--state-machine",
        "--animation",
    ];
    const PROVENANCE_WRITE: &[&str] = &[
        "--json",
        "--tool",
        "--output",
        "--version",
        "--source-project",
        "--manifest",
        "--file",
    ];
    const PROVENANCE_READ: &[&str] = &["--json", "--file"];
    match (action, sub_action) {
        (None | Some("list" | "check" | "launch" | "status" | "stop" | "setup" | "remove"), _) => {
            Some(PLAIN)
        }
        (Some("run"), _) => Some(PLAIN),
        (Some("start"), _) => Some(JOB),
        (Some("provenance"), Some("read")) => Some(PROVENANCE_READ),
        (Some("provenance"), Some("write")) => Some(PROVENANCE_WRITE),
        // Bare `or tools provenance` takes only `--json`. An UNKNOWN sub-action is left
        // to the dispatcher, whose sentence names the two that exist: refusing `--file`
        // first would answer "takes no options" to a person who only mistyped the verb.
        (Some("provenance"), None) => Some(PLAIN),
        // `None` means "this is not a shape the table knows", which the dispatcher's own
        // refusal answers; a table that guessed would refuse a valid verb.
        _ => None,
    }
}

/// Refuses an `or tools` flag the action does not take, naming the ones it does.
fn refuse_unknown_tools_flags(own: &[OsString]) -> Result<(), String> {
    let text = |argument: &OsString| argument.to_string_lossy().into_owned();
    let action = own.first().map(&text);
    let sub_action = if action.as_deref() == Some("provenance") {
        own.get(1).map(&text)
    } else {
        None
    };
    let Some(allowed) = tools_flags(action.as_deref(), sub_action.as_deref()) else {
        return Ok(());
    };
    for argument in own {
        let flag = text(argument);
        if !flag.starts_with("--") || flag == "--" {
            continue;
        }
        if allowed.contains(&flag.as_str()) {
            continue;
        }
        let described = allowed
            .iter()
            .filter(|flag| **flag != "--json")
            .copied()
            .collect::<Vec<_>>();
        let takes = if described.is_empty() {
            "no options".to_owned()
        } else {
            format!("only {}", described.join(", "))
        };
        return Err(format!(
            "unknown option: {flag}; or tools {} takes {takes}",
            action.unwrap_or_default()
        ));
    }
    Ok(())
}

fn run_tools(args: &[OsString]) -> Result<String, String> {
    // `--json` is a flag for `or`, and only up to the `--` that hands the rest to a
    // tool. The whole list used to be scanned and every `--json` stripped, so
    // `or tools run node -- script.js --json` took `--json` away from node AND answered
    // in JSON instead of the envelope the caller did not ask for: a documented
    // "arguments are passed to the process" that quietly rewrote one of them.
    let separator = args.iter().position(|argument| is(argument, "--"));
    let (own, passed) = match separator {
        Some(at) => (&args[..at], &args[at..]),
        None => (args, &args[args.len()..]),
    };
    refuse_unknown_tools_flags(own)?;
    let json = own.iter().any(|argument| is(argument, "--json"));
    let words: Vec<&OsString> = own
        .iter()
        .filter(|argument| !is(argument, "--json"))
        .chain(passed.iter())
        .collect();
    let command = words.first().map(|word| word.to_string_lossy().to_string());
    match command.as_deref() {
        None | Some("list") => {
            let statuses = or_tools::statuses(or_core::Platform::current());
            if json {
                serde_json::to_string_pretty(&serde_json::json!({ "tools": statuses }))
                    .map_err(|error| error.to_string())
            } else {
                Ok(statuses
                    .iter()
                    .map(|status| {
                        let version = status.version.as_deref().unwrap_or("-");
                        format!(
                            "{:<14} {:<18} {:<10} {}",
                            status.id,
                            format!("{:?}", status.state).to_lowercase(),
                            version,
                            status.detail
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n"))
            }
        }
        Some("check") => {
            let id = words.get(1).ok_or_else(|| {
                "tools check needs a tool id\n\nUsage: or tools check <id> [--json]".to_owned()
            })?;
            let id = id.to_string_lossy();
            let status = or_tools::status(&id)
                .ok_or_else(|| format!("unknown external tool: {id}\n\n{}", usage()))?;
            if json {
                serde_json::to_string_pretty(&status).map_err(|error| error.to_string())
            } else {
                Ok(format!(
                    "{}: {} {}{}",
                    status.id,
                    format!("{:?}", status.state).to_lowercase(),
                    status.version.as_deref().unwrap_or(""),
                    if status.detail.is_empty() {
                        String::new()
                    } else {
                        format!(" — {}", status.detail)
                    }
                ))
            }
        }
        Some("provenance") => {
            let action = words.get(1).map(|word| word.to_string_lossy().to_string());
            let flag = |name: &str| -> Option<String> {
                words
                    .iter()
                    .position(|word| is(word, name))
                    .and_then(|index| words.get(index + 1))
                    .map(|word| word.to_string_lossy().to_string())
            };
            match action.as_deref() {
                Some("read") => {
                    let file = flag("--file")
                        .ok_or_else(|| "tools provenance read needs --file PATH".to_owned())?;
                    let text = std::fs::read_to_string(&file)
                        .map_err(|error| format!("{file}: {error}"))?;
                    let record = or_core::ToolProvenance::from_json(&text)?;
                    if json {
                        record.to_json()
                    } else {
                        Ok(format!(
                            "{} {} produced {}{}",
                            record.tool_name,
                            record.tool_version.as_deref().unwrap_or(""),
                            record.output,
                            record
                                .source_project
                                .as_deref()
                                .map(|project| format!(" from {project}"))
                                .unwrap_or_default()
                        ))
                    }
                }
                Some("write") => {
                    let tool_id = flag("--tool")
                        .ok_or_else(|| "tools provenance write needs --tool ID".to_owned())?;
                    let output = flag("--output")
                        .ok_or_else(|| "tools provenance write needs --output PATH".to_owned())?;
                    let separator =
                        words
                            .iter()
                            .position(|word| is(word, "--"))
                            .ok_or_else(|| {
                                "tools provenance write needs the command after --".to_owned()
                            })?;
                    let command: Vec<String> = words
                        .iter()
                        .skip(separator + 1)
                        .map(|word| word.to_string_lossy().to_string())
                        .collect();
                    let mut record = or_core::ToolProvenance::new(&tool_id, command, &output)
                        .map_err(|error| error.to_string())?;
                    if let Some(version) = flag("--version") {
                        record = record.with_version(version);
                    }
                    if let Some(project) = flag("--source-project") {
                        record = record.with_source_project(project);
                    }
                    if let Some(manifest) = flag("--manifest") {
                        record = record.with_source_manifest(manifest);
                    }
                    let file = flag("--file").unwrap_or_else(|| {
                        or_core::ToolProvenance::sidecar_path(std::path::Path::new(&output))
                            .to_string_lossy()
                            .to_string()
                    });
                    let encoded = record.to_json()?;
                    std::fs::write(&file, &encoded).map_err(|error| format!("{file}: {error}"))?;
                    if json {
                        // A caller that asked for JSON gets the record it just
                        // wrote and the path it landed at, so an agent never
                        // has to re-read the sidecar to learn what it recorded.
                        Ok(serde_json::json!({"file": file, "record": record}).to_string())
                    } else {
                        Ok(file)
                    }
                }
                _ => Err("Usage: or tools provenance <read|write> ... [--json]".to_owned()),
            }
        }
        Some("setup") | Some("remove") => {
            let remove = command.as_deref() == Some("remove");
            let id = words.get(1).ok_or_else(|| {
                format!(
                    "tools {} needs a tool id\n\nUsage: or tools {} <id> [--json]",
                    if remove { "remove" } else { "setup" },
                    if remove { "remove" } else { "setup" }
                )
            })?;
            let id = id.to_string_lossy().to_string();
            let output = or_tools::run_setup(&id, remove, or_tools::RUN_TIMEOUT)?;
            if json {
                serde_json::to_string_pretty(&serde_json::json!({
                    "id": id,
                    "removed": remove,
                    "success": output.success,
                    "stdout": output.stdout,
                    "stderr": output.stderr,
                }))
                .map_err(|error| error.to_string())
            } else {
                let mut text = output.stdout;
                if !output.stderr.is_empty() {
                    text.push_str(&output.stderr);
                }
                if text.is_empty() {
                    text = if output.success {
                        format!("{} {}", id, if remove { "removed" } else { "set up" })
                    } else {
                        format!(
                            "{id} could not be {}",
                            if remove { "removed" } else { "set up" }
                        )
                    };
                }
                Ok(text)
            }
        }
        Some("start") => {
            let id = words.get(1).ok_or_else(|| {
                "tools start needs a tool id\n\nUsage: or tools start <id> [--input PATH] [--artboard NAME] [--state-machine NAME] [--animation NAME] [-- args...]"
                    .to_owned()
            })?;
            let id = id.to_string_lossy().to_string();
            let mut rest: Vec<String> = words
                .iter()
                .skip(2)
                .map(|word| word.to_string_lossy().to_string())
                .collect();
            if rest.first().map(String::as_str) == Some("--") {
                rest.remove(0);
            }
            // A job that needs a file is started with the file, never by typing
            // the whole command: the catalog already says what to run.
            let mut input: Option<String> = None;
            if let Some(index) = rest.iter().position(|word| word == "--input") {
                let path = rest.get(index + 1).cloned().ok_or_else(|| {
                    "tools start --input needs the file the job should use".to_owned()
                })?;
                input = Some(path);
                rest.drain(index..=index + 1);
            }
            // What to draw, when the file holds more than one thing. These are NOT a
            // second command line: they refine the file the job renders, and the panel
            // already offers them. A verb that could not express what the button can
            // would make the terminal a lesser surface.
            let mut choices = or_tools::process::JobChoices::default();
            for (flag, slot) in [
                ("--artboard", &mut choices.artboard),
                ("--state-machine", &mut choices.state_machine),
                ("--animation", &mut choices.animation),
            ] {
                if let Some(index) = rest.iter().position(|word| word == flag) {
                    let value = rest
                        .get(index + 1)
                        .cloned()
                        .ok_or_else(|| format!("{flag} needs the name it should draw"))?;
                    *slot = Some(value);
                    rest.drain(index..=index + 1);
                }
            }
            let run = match (input, rest.is_empty()) {
                (Some(path), true) => or_tools::process::start_job_with_choices(
                    &id,
                    Some(std::path::Path::new(&path)),
                    &choices,
                )?,
                (Some(_), false) => {
                    return Err(
                        "tools start takes either --input FILE or a command line after --, not both."
                            .to_owned(),
                    );
                }
                (None, _) => or_tools::process::start(&id, &rest)?,
            };
            if json {
                serde_json::to_string_pretty(&run).map_err(|error| error.to_string())
            } else {
                let mut text = format!("{} {}\n{}", id, run.detail, run.command);
                if let Some(output) = &run.output {
                    text.push_str(&format!("\nwrites: {output}"));
                }
                text.push_str(&format!("\nlog: {}", run.log));
                Ok(text)
            }
        }
        Some("status") => {
            let id = words.get(1).map(|word| word.to_string_lossy().to_string());
            match id {
                Some(id) => {
                    let run = or_tools::process::status(&id)?;
                    match run {
                        Some(run) if json => {
                            serde_json::to_string_pretty(&run).map_err(|error| error.to_string())
                        }
                        Some(run) => Ok(format!("{} {}\n{}", run.id, run.detail, run.command)),
                        None => Err(format!("{id} has not run on this machine yet.")),
                    }
                }
                None => {
                    let root = or_tools::process::companion_root();
                    let runs = or_tools::process::runs(&root);
                    if json {
                        serde_json::to_string_pretty(&serde_json::json!({ "runs": runs }))
                            .map_err(|error| error.to_string())
                    } else if runs.is_empty() {
                        Ok("no companion has run on this machine yet".to_owned())
                    } else {
                        Ok(runs
                            .iter()
                            .map(|run| {
                                format!(
                                    "{:<10} {:<8} {}",
                                    run.id,
                                    if run.running { "running" } else { "stopped" },
                                    run.detail
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("\n"))
                    }
                }
            }
        }
        Some("stop") => {
            let id = words.get(1).ok_or_else(|| {
                "tools stop needs a tool id\n\nUsage: or tools stop <id> [--json]".to_owned()
            })?;
            let run = or_tools::process::stop(&id.to_string_lossy())?;
            if json {
                serde_json::to_string_pretty(&run).map_err(|error| error.to_string())
            } else {
                Ok(format!("{} {}", run.id, run.detail))
            }
        }
        Some("run") => {
            let id = words.get(1).ok_or_else(|| {
                "tools run needs a tool id\n\nUsage: or tools run <id> [-- args...]".to_owned()
            })?;
            let id = id.to_string_lossy().to_string();
            let mut rest: Vec<String> = words
                .iter()
                .skip(2)
                .map(|word| word.to_string_lossy().to_string())
                .collect();
            if rest.first().map(String::as_str) == Some("--") {
                rest.remove(0);
            }
            let output = or_tools::run_tool(&id, &rest, or_tools::RUN_TIMEOUT)?;
            if json {
                serde_json::to_string_pretty(&serde_json::json!({
                    "id": id,
                    "success": output.success,
                    "stdout": output.stdout,
                    "stderr": output.stderr,
                }))
                .map_err(|error| error.to_string())
            } else {
                let mut text = output.stdout;
                if !output.stderr.is_empty() {
                    text.push_str(&output.stderr);
                }
                Ok(text)
            }
        }
        Some("launch") => {
            let id = words.get(1).ok_or_else(|| {
                "tools launch needs a tool id\n\nUsage: or tools launch <id> [--json]".to_owned()
            })?;
            let outcome = or_tools::launch(&id.to_string_lossy())?;
            if json {
                serde_json::to_string_pretty(&serde_json::json!({
                    "launched": outcome.launched,
                    "detail": outcome.detail,
                }))
                .map_err(|error| error.to_string())
            } else {
                Ok(outcome.detail)
            }
        }
        Some(other) => Err(format!(
            // The refusal names the same surface `or tools --help` prints, because the
            // two lists being separate is how `setup` and `remove` came to be missing
            // from the help block entirely: this arm listed three groups while the
            // dispatcher ran ten actions.
            "unknown tools command: {other}\n\n{}",
            help_lines_for(&["tools".to_owned()])
                .unwrap_or_else(|| "Run `or --help` for every verb.".to_owned())
        )),
    }
}

fn is(value: &OsStr, expected: &str) -> bool {
    value == OsStr::new(expected)
}

/// The verb that answers for each command id the catalog publishes.
///
/// `or <id> --help` used to answer `no help for …` for all forty-one ids, because the
/// ids (`timeline.clip.insert`) and the verbs (`timeline insert-clip`) are spelled
/// differently and the help is selected from the usage block by the verb. Deriving the
/// verb from the id's own words was tried twice and rejected twice: `media.add` shares
/// a word with eight add-verbs, `timeline.clip.delete` with two delete-verbs, and
/// fourteen ids — `shader.add`, `timeline.clip.update`, `timeline.sequences.command` —
/// share no suffix at all with the verb that answers them. So the pairing is written
/// down once, here, beside the block it points into.
///
/// This table is not a second description of a verb: the answer is still the usage
/// line, and `crates/or_cli/tests/commands.rs` fails if a row's verb has no line or if
/// the catalog gains an id with no row.
const CATALOG_VERBS: [(&str, &str); 49] = [
    ("history.redo", "history redo"),
    ("history.undo", "history undo"),
    ("media.add", "media add"),
    ("media.relink", "media relink"),
    ("media.remove", "media remove"),
    ("media.set_generation", "motion publish"),
    ("project.ai_generation.set", "project set-ai-generation"),
    ("project.agent_context.notes", "project context-note"),
    ("project.agent_context.refresh", "project context-sync"),
    ("project.assistant_session.upsert", "project session import"),
    ("project.assistant_session.remove", "project session remove"),
    ("project.authoring_source.write", "project source write"),
    ("project.rename", "project rename"),
    ("shader.add", "timeline add-shader"),
    ("shader.remove", "timeline remove-shader"),
    ("shader.update", "timeline set-shader"),
    ("timeline.buses.set", "timeline set-bus"),
    ("timeline.captions.import", "timeline import-captions"),
    ("timeline.clip.delete", "timeline delete-clip"),
    ("timeline.clip.duck", "timeline duck-clip"),
    ("timeline.clip.insert", "timeline insert-clip"),
    ("timeline.clip.insert_content", "timeline insert-clip"),
    ("timeline.clip.move", "timeline move-clip"),
    ("timeline.clip.ripple_delete", "timeline ripple-delete-clip"),
    ("timeline.clip.resize", "timeline resize-clip"),
    ("timeline.clip.roll", "timeline roll-clip"),
    ("timeline.clip.slide", "timeline slide-clip"),
    ("timeline.clip.slip", "timeline slip-clip"),
    ("timeline.clip.split", "timeline split-clip"),
    ("timeline.clip.trim", "timeline trim-clip"),
    ("timeline.clip.update", "timeline set-text"),
    ("timeline.clips.link", "timeline link"),
    ("timeline.clips.move", "timeline move-clips"),
    ("timeline.marker.add", "timeline add-marker"),
    ("timeline.marker.delete", "timeline delete-marker"),
    ("timeline.marker.move", "timeline move-marker"),
    ("timeline.marker.rename", "timeline rename-marker"),
    ("timeline.master.set", "timeline set-master"),
    ("timeline.sequence.set_canvas", "timeline set-canvas"),
    (
        "timeline.sequence.set_frame_rate",
        "timeline set-frame-rate",
    ),
    ("timeline.sequence.set_shutter", "timeline set-shutter"),
    ("timeline.sequences.command", "timeline in-sequence"),
    ("timeline.sequences.create", "timeline add-sequence"),
    ("timeline.sequences.remove", "timeline remove-sequence"),
    ("timeline.sequences.rename", "timeline rename-sequence"),
    ("timeline.track.add", "timeline add-track"),
    ("timeline.track.move", "timeline move-track"),
    ("timeline.track.remove", "timeline remove-track"),
    ("timeline.track.set_state", "timeline set-track-state"),
];

fn usage() -> &'static str {
    "Usage:\n  or <version|health|capabilities> [--json]
  or tools list [--json]\n  or tools check <id> [--json]\n  or tools launch <id> [--json]\n  or tools run <id> [-- args...] [--json]\n  or tools start <id> [--input PATH] [--artboard NAME] [--state-machine NAME] [--animation NAME] [-- args...] [--json]\n  or tools status [<id>] [--json]\n  or tools stop <id> [--json]\n  or tools setup <id> [--json]\n  or tools remove <id> [--json]\n  or tools provenance read --file SIDECAR [--json]\n  or tools provenance write --tool ID --output PATH [--version V] [--source-project P] [--manifest M] [--file SIDECAR] -- CMD... [--json]\n  or <commands|queries> [--json]\n  or project create --file PATH --name NAME [--json]\n  or project audit --file PROJECT [--baseline SNAPSHOT.json] [--json]
  or project receipt --sidecar SNAPSHOT.json [--project PROJECT.orproj] [--json]
  or project summary --file PATH|--attach DESCRIPTOR [--json]\n  or project validate --file PATH|--attach DESCRIPTOR [--json]\n  or project rename --file PATH|--attach DESCRIPTOR --name NAME [--json]\n  or project save --attach DESCRIPTOR [--json]\n  or project resolve-save --attach DESCRIPTOR (--take-live | --take-disk) [--json]\n  or project export-otio --file PATH --out PATH.otio [--json]\n  or project import-otio --file PATH --from PATH.otio [--json]\n  or project ai-generation --file PATH|--attach DESCRIPTOR [--json]\n  or project set-ai-generation --file PATH|--attach DESCRIPTOR (--resolution 144p|360p|720p|1080p|1440p | --width N --height N) [--rate NUM/DEN] [--json]\n  or project context --file PATH|--attach DESCRIPTOR [--json]\n  or project context-note --file PATH|--attach DESCRIPTOR (--set TEXT | --append TEXT | --from PATH | --clear) [--json]\n  or project context-sync --file PATH|--attach DESCRIPTOR [--json]\n  or project outline --file PATH|--attach DESCRIPTOR [--json]\n  or project source <list|read|write|extract|sync> ... [--json]\n  or project source list --file PATH|--attach DESCRIPTOR [--json]\n  or project source read --file PATH|--attach DESCRIPTOR (--id ID | --path PATH) [--output PATH] [--json]\n  or project source write --file PATH|--attach DESCRIPTOR (--id ID | --path PATH) --from PATH [--json]\n  or project source extract --file PATH|--attach DESCRIPTOR --to DIR [--force] [--json]\n  or project source sync --file PATH|--attach DESCRIPTOR [--json]\n  or project session <list|read|import|remove> ... [--json]\n  or project session list --file PATH|--attach DESCRIPTOR [--query TEXT] [--json]\n  or project session read --file PATH|--attach DESCRIPTOR --id ID [--json]\n  or project session import --file PATH|--attach DESCRIPTOR --from PATH [--id ID] [--title TITLE] [--replace] [--json]\n  or project session remove --file PATH|--attach DESCRIPTOR --id ID [--json]\n  or project bundle verify --file PATH|--attach DESCRIPTOR [--json]\n  or history <undo|redo> --attach DESCRIPTOR [--json]\n  or recovery <status|apply|discard> --file PATH [--json]\n  or media probe --file PATH [--json]\n  or media list --project PATH|--attach DESCRIPTOR [--query TEXT] [--offset N] [--limit N] [--json]\n  or media get --project PATH|--attach DESCRIPTOR --id MEDIA_ID [--json]\n  or media add --project PATH|--attach DESCRIPTOR --source PATH [--asset ASSET_ID] [--source-url URL] [--author TEXT] [--license TEXT] [--attribution TEXT] [--json]\n  or media relink --project PATH|--attach DESCRIPTOR --id MEDIA_ID --source PATH [--asset ASSET_ID] [--source-url URL] [--author TEXT] [--license TEXT] [--attribution TEXT] [--json]\n  or media relink --project PATH --all-from DIR [--json]\n  or media missing --project PATH [--search DIR] [--json]\n  or media remove --project PATH|--attach DESCRIPTOR --id MEDIA_ID [--json]\n  or media clean-audio --source PATH --out PATH [--noise-floor-db N] [--reduction N] [--json]\n  or media thumbnail --source PATH --out PATH.png [--cache DIR] [--json]\n  or media waveform --source PATH --out PATH.png [--cache DIR] [--json]\n  or motion <validate|inspect> --file PATH [--json]\n  or motion evaluate --file PATH --at NUM/DEN [--json]\n  or motion layout --file PATH --at NUM/DEN [--json]
  or motion audit --file PATH [--samples N] [--json]
  or motion render --file PATH --at NUM/DEN --output PATH.png [--json]\n  or motion from-code --source PATH --output PATH.ormotion.json [--title T] [--json]\n  or motion from-svg --source PATH.svg --output PATH.ormotion.json [--title T] [--duration-ms N] [--json]\n  or motion from-lottie --source PATH.json --output PATH.ormotion.json [--title T] [--duration-ms N] [--json]\n  or motion materialize --attach DESCRIPTOR (--source PATH | --scene PATH) --output PATH [--frame-rate NUM/DEN] [--width N] [--height N] [--title T] [--json]\n  or motion publish --attach DESCRIPTOR (--source PATH | --scene PATH) [--output PATH] [--library NAME --name NAME --category CATEGORY] [--title T] [--width N] [--height N] [--frame-rate NUM/DEN] [--at NUM/DEN] [--track TRACK_ID] [--no-library] [--json]\n  or motion asset <list|validate|save|instantiate|insert|remove|import> ... [--json]\n  or motion asset import --source PATH [--frames N --pattern P --frame-rate NUM/DEN --first-frame N] ... [--json]\n  or 3d scaffold --preset sunset-drive|empty --output PATH.or3d [--car-model PATH.glb] [--name T --width N --height N --fps N --duration-ms N --brief T] [--json]\n  or 3d validate --file PATH.or3d [--json]\n  or 3d inspect --file PATH.or3d [--json]\n  or 3d preview --file PATH.or3d --out PATH.png [--time-ms N|--time S] [--width N] [--height N] [--model-dir DIR] [--camera X,Y,Z] [--target X,Y,Z] [--fov N] [--json]\n  or 3d add --project PATH|--attach DESCRIPTOR --file PATH.or3d [--id MEDIA_ID] [--json]\n  or 3d update --project PATH|--attach DESCRIPTOR --id MEDIA_ID --file PATH.or3d [--json]\n  or 3d object-list --file PATH.or3d [--json]\n  or 3d object-add --file PATH.or3d (--id ID --kind KIND | --spec JSON|PATH) [--parent ID] [--model PATH] [--role TEXT] [--position X,Y,Z] [--rotation X,Y,Z] [--scale X,Y,Z] [--color R,G,B] [--metallic N] [--roughness N] [--geometry JSON|PATH] [--material JSON|PATH] [--repeat-count N --repeat-step X,Y,Z] [--json]\n  or 3d object-update --file PATH.or3d --id ID [--spec JSON|PATH] [--kind KIND] [--model PATH] [--role TEXT] [--position X,Y,Z] [--rotation X,Y,Z] [--scale X,Y,Z] [--color R,G,B] [--metallic N] [--roughness N] [--geometry JSON|PATH] [--material JSON|PATH] [--repeat-count N --repeat-step X,Y,Z] [--json]\n  or 3d object-remove --file PATH.or3d --id ID [--json]\n  or 3d material-set --file PATH.or3d --id ID [--spec JSON|PATH] [--color R,G,B] [--emissive R,G,B] [--metallic N] [--roughness N] [--alpha N] [--alpha-mode opaque|mask|blend] [--base-color-texture PATH] [--metallic-roughness-texture PATH] [--normal-texture PATH] [--emissive-texture PATH] [--normal-scale N] [--uv-scale U,V] [--double-sided] [--unlit] [--json]\n  or 3d animation-set --file PATH.or3d --id ID (--keyframes JSON|PATH | --clear) [--json]\n  or 3d environment-set --file PATH.or3d [--spec JSON|PATH] [--keyframes JSON|PATH | --clear-keyframes] [--json]\n  or 3d camera-set --file PATH.or3d [--spec JSON|PATH] [--fov N] [--near N] [--far N] [--projection perspective|orthographic] [--ortho-height N] [--position X,Y,Z --target X,Y,Z --at-ms N --easing NAME] [--json]\n  or 3d import --file PATH.or3d (--model PATH | --url URL | --asset NAME) [--id ID] [--parent ID] [--position X,Y,Z] [--rotation X,Y,Z] [--scale X,Y,Z] [--material JSON|PATH] [--scene-index N] [--author TEXT] [--license TEXT] [--source-url URL] [--attribution TEXT] [--json]\n  or 3d inspect-model --model PATH [--json]\n  or 3d render-views --file PATH.or3d --out-dir DIR [--views front,back,left,right,top,bottom,iso] [--time-ms N] [--width N] [--height N] [--json]\n  or 3d shot-add --file PATH.or3d --id ID --purpose TEXT --start-ms N --end-ms N --move tracking|dolly|orbit|crane|pan|tilt|close_up|wide|static --subject OBJECT_ID [--title T] [--focus ID,ID] [--space subject|world] [--offset X,Y,Z] [--offset-end X,Y,Z] [--target-offset X,Y,Z] [--radius N --height N --angle-start DEG --angle-end DEG] [--position X,Y,Z] [--target-height-start N --target-height-end N] [--fov N] [--sample-ms N] [--brief TEXT] [--json]\n  or 3d shot-update --file PATH.or3d --id ID --purpose TEXT --start-ms N --end-ms N --move tracking|dolly|orbit|crane|pan|tilt|close_up|wide|static --subject OBJECT_ID [--title T] [--focus ID,ID] [--space subject|world] [--offset X,Y,Z] [--offset-end X,Y,Z] [--target-offset X,Y,Z] [--radius N --height N --angle-start DEG --angle-end DEG] [--position X,Y,Z] [--target-height-start N --target-height-end N] [--fov N] [--sample-ms N] [--json]\n  or 3d shot-list --file PATH.or3d [--json]\n  or 3d preview-sheet --file PATH.or3d --out-dir DIR [--shot ID] [--width N] [--height N] [--samples 1|3] [--columns N] [--model-dir DIR] [--json]\n  or 3d review --file PATH.or3d [--manifest PATH.json] [--width N] [--height N] [--model-dir DIR] [--out PATH] [--json]\n  or 3d manifest-validate --file PATH.or3d --manifest PATH.json [--json]\n  or 3d diff --before PATH.or3d --after PATH.or3d [--json]\n  or matte models [--json]\n  or matte install --model u2netp|isnet-general --file PATH.onnx [--json]\n  or matte remove --model u2netp|isnet-general [--json]\n  or matte render --model u2netp|isnet-general --input PATH.png --out PATH.png [--edge-shift N] [--feather N] [--json]\n  or beats models [--json]\n  or beats install --file PATH.onnx [--json]\n  or beats analyze --source PATH [--detector beat-this|bananav] [--sensitivity N] [--json]\n  or effects list [--query TEXT] [--category transform|colour|detail|stylize] [--target clip|transition] [--json]\n  or effects preview --id ID --output PATH.png [--width N] [--height N] [--json]\n  or effects presets <list|save|delete> ... [--json]\n  or effects transitions <list|get|save|delete> ... [--json]\n  or effects check-shader --source PATH.wgsl [--json]\n  or effects render-shader --source PATH.wgsl --output PATH.png [--input PATH.png] [--width N] [--height N] [--parameter F]... [--json]\n  or captions transcribe --attach DESCRIPTOR --media MEDIA_ID [--srt-out PATH.srt] [--json]\n  or captions export --project PATH|--attach DESCRIPTOR [--format srt|vtt] --out PATH [--json]\n  or export formats [--json]
  or export start --attach DESCRIPTOR --destination PATH.mp4|.webm|.mkv|.mov|.wav|FOLDER [--profile mp4|webm|ffv1|prores|wav|png] [--reuse-from FOLDER] [--quality quality|speed] [--performance automatic] [--encoder NAME] [--short-side N] [--transparent-background|--opaque-background] [--no-wait] [--json]\n  or export status --attach DESCRIPTOR --job JOB_ID [--json]\n  or export cancel --attach DESCRIPTOR --job JOB_ID [--json]\n\n  Timeline reads:\n  or timeline tracks --project PATH|--attach DESCRIPTOR [--json]\n  or timeline markers --project PATH|--attach DESCRIPTOR [--offset N] [--limit N] [--json]\n  or timeline clips --project PATH|--attach DESCRIPTOR --track TRACK_ID [--offset N] [--limit N] [--json]\n  or timeline overview --project PATH|--attach DESCRIPTOR [--json]\n  or timeline clip --project PATH|--attach DESCRIPTOR --clip CLIP_ID [--json]\n  or timeline problems --project PATH|--attach DESCRIPTOR [--json]\n  or timeline settings --project PATH|--attach DESCRIPTOR [--json]\n  or timeline snap --project PATH|--attach DESCRIPTOR --clip CLIP_ID --operation move|trim-start|trim-end --at NUM/DEN [--track TRACK_ID] [--json]\n\n  Timeline sequence and tracks:\n  or timeline set-frame-rate --project PATH|--attach DESCRIPTOR --rate NUM/DEN [--json]\n  or timeline clear-frame-rate --project PATH|--attach DESCRIPTOR [--json]\n  or timeline set-shutter --project PATH|--attach DESCRIPTOR --basis-points N [--json]\n  or timeline set-canvas --project PATH|--attach DESCRIPTOR (--width N --height N | --clear) [--json]
  or timeline loudness-target --measured LUFS [--target broadcast|streaming] [--gain MILLIDECIBELS] [--ceiling MILLIDECIBELS] [--json]\n  or timeline set-master --project PATH|--attach DESCRIPTOR [--gain N] [--ceiling N | --clear-ceiling] [--json]\n  or timeline buses --project PATH|--attach DESCRIPTOR [--json]\n  or timeline plan --project PATH|--attach DESCRIPTOR [--at SECONDS] [--save FILE] [--since FILE] [--dead] [--segments] [--json]\n  or timeline add-bus --project PATH|--attach DESCRIPTOR --name NAME [--gain N] [--pan N] [--reverb-decay-ms N] [--reverb-mix N] [--reverb-size N] [--reverb-damping N] [--eq-low-hz N] [--eq-low-db N] [--eq-mid-hz N] [--eq-mid-db N] [--eq-high-hz N] [--eq-high-db N] [--compressor-threshold-db N] [--compressor-ratio N] [--noise-reduction-db N] [--json]\n  or timeline remove-bus --project PATH|--attach DESCRIPTOR --bus BUS_ID [--json]
  or timeline sequences --project PATH|--attach DESCRIPTOR [--json]
  or timeline sequence-timeline --project PATH|--attach DESCRIPTOR --id SEQUENCE_ID [--json]
  or timeline add-sequence --project PATH|--attach DESCRIPTOR --name NAME [--rate NUM/DEN] [--canvas WIDTHxHEIGHT] [--id SEQUENCE_ID] [--json]
  or timeline remove-sequence --project PATH|--attach DESCRIPTOR --id SEQUENCE_ID [--json]
  or timeline rename-sequence --project PATH|--attach DESCRIPTOR --id SEQUENCE_ID --name NAME [--json]
  or timeline shaders --project PATH|--attach DESCRIPTOR [--json]
  or timeline add-shader --project PATH|--attach DESCRIPTOR --name NAME --source PATH.wgsl [--id SHADER_ID] [--json]
  or timeline set-shader --project PATH|--attach DESCRIPTOR --id SHADER_ID --name NAME --source PATH.wgsl [--json]
  or timeline remove-shader --project PATH|--attach DESCRIPTOR --id SHADER_ID [--json]
  or timeline insert-compound --project PATH|--attach DESCRIPTOR --track TRACK_ID --sequence SEQUENCE_ID --at NUM/DEN --duration NUM/DEN [--id CLIP_ID] [--json]\n  or timeline in-sequence --project PATH|--attach DESCRIPTOR --id SEQUENCE_ID --do TIMELINE_COMMAND [--arguments JSON | --input PATH.json] [--json]\n  or timeline set-bus --project PATH|--attach DESCRIPTOR --bus BUS_ID [--name NAME] [--gain N] [--pan N] [--muted BOOL] [--solo BOOL] [--json]\n  or timeline add-track --project PATH|--attach DESCRIPTOR --kind video|audio|text|caption [--id TRACK_ID] [--json]\n  or timeline set-track-state --project PATH|--attach DESCRIPTOR --track TRACK_ID [--locked BOOL] [--visible BOOL] [--muted BOOL] [--solo BOOL] [--gain N] [--pan N] [--bus BUS_ID|none] [--send BASIS_POINTS] [--send-pre-fader BOOL] [--brightness N] [--contrast N] [--saturation N] [--blur-radius N] [--exposure N] [--temperature N] [--tint N] [--vibrance N] [--vignette N] [--sharpen-amount N] [--sharpen-radius N] [--posterize-levels N] [--hue-rotate N] [--motion-blur-distance N] [--motion-blur-angle N] [--spin-blur MILLI_DEG] [--zoom-blur BASIS_POINTS] [--glow-radius MILLI_PX] [--glow-amount BASIS_POINTS] [--grain-amount BASIS_POINTS] [--grain-size N] [--shadow-lift BASIS_POINTS] [--highlight-recover BASIS_POINTS] [--clarity BASIS_POINTS] [--clarity-radius MILLI_PX] [--pixelate MILLI_PX] [--glitch-distance MILLI_PX] [--glitch-band MILLI_OF_PICTURE] [--edge-detect BASIS_POINTS] [--sketch BASIS_POINTS] [--vhs-chroma MILLI_PX] [--vhs-scanlines BASIS_POINTS] [--bypass KIND] [--clear-effects] [--json]\n  or timeline remove-track --project PATH|--attach DESCRIPTOR --track TRACK_ID [--json]\n  or timeline move-track --project PATH|--attach DESCRIPTOR --id TRACK_ID --to INDEX [--json]\n\n  Timeline markers:\n  or timeline detect-beats --project PATH|--attach DESCRIPTOR --media MEDIA_ID [--detector beat-this|bananav] [--sensitivity N] [--min-confidence N] [--markers true|false] [--offset NUM/DEN] [--json]\n  or timeline add-marker --project PATH|--attach DESCRIPTOR --at NUM/DEN --label LABEL [--id MARKER_ID] [--json]\n  or timeline move-marker --project PATH|--attach DESCRIPTOR --id MARKER_ID --to NUM/DEN [--json]\n  or timeline rename-marker --project PATH|--attach DESCRIPTOR --id MARKER_ID --label LABEL [--json]\n  or timeline delete-marker --project PATH|--attach DESCRIPTOR --id MARKER_ID [--json]\n\n  Timeline clips:\n  or timeline insert-clip --project PATH|--attach DESCRIPTOR --track TRACK_ID --media MEDIA_ID --at NUM/DEN --source-start NUM/DEN --duration NUM/DEN [--mode insert|overwrite] [--id CLIP_ID] [--json]\n  or timeline insert-text|insert-caption --project PATH|--attach DESCRIPTOR --track TRACK_ID --at NUM/DEN --duration NUM/DEN --text TEXT [--id CLIP_ID] [--json]\n  or timeline set-text --project PATH|--attach DESCRIPTOR --track TRACK_ID --clip CLIP_ID [--text TEXT] [--duration NUM/DEN] [--font NAME] [--size-pt N] [--weight NAME] [--align left|center|right] [--color #RRGGBB] [--anchor top|center|bottom] [--offset-x N] [--offset-y N] [--opacity N] [--background #RRGGBB] [--background-padding N] [--background-opacity N] [--json]\n  or timeline import-captions --project PATH|--attach DESCRIPTOR --file PATH.srt|PATH.vtt [--json]\n  or timeline set-clip-visual --project PATH|--attach DESCRIPTOR --clip CLIP_ID [--x N] [--y N] [--scale N | --scale-x N --scale-y N] [--rotation N] [--anchor-x N] [--anchor-y N] [--opacity N] [--crop-left N] [--crop-top N] [--crop-right N] [--crop-bottom N] [--brightness N] [--contrast N] [--saturation N] [--blur-radius N] [--exposure N] [--temperature N] [--tint N] [--vibrance N] [--vignette N] [--sharpen-amount N] [--sharpen-radius N] [--posterize-levels N] [--hue-rotate N] [--motion-blur-distance N] [--motion-blur-angle N] [--spin-blur MILLI_DEG] [--zoom-blur BASIS_POINTS] [--glow-radius MILLI_PX] [--glow-amount BASIS_POINTS] [--grain-amount BASIS_POINTS] [--grain-size N] [--shadow-lift BASIS_POINTS] [--highlight-recover BASIS_POINTS] [--clarity BASIS_POINTS] [--clarity-radius MILLI_PX] [--pixelate MILLI_PX] [--glitch-distance MILLI_PX] [--glitch-band MILLI_OF_PICTURE] [--edge-detect BASIS_POINTS] [--sketch BASIS_POINTS] [--vhs-chroma MILLI_PX] [--vhs-scanlines BASIS_POINTS] [--blend MODE] [--mask SHAPE] [--mask-centre-x N] [--mask-centre-y N] [--mask-width N] [--mask-height N] [--mask-rotation N] [--mask-feather N] [--mask-inverted true|false] [--corner-pin TL|none] [--key-color #RRGGBB|none] [--key-similarity N] [--key-smoothness N] [--key-spill N] [--transition-in KIND:NUM/DEN] [--transition-out KIND:NUM/DEN] [--adjustment true|false] [--shader NAME|none] [--shader-amount BASIS_POINTS] [--shader-parameters N,N,...] [--bypass KIND] [--clear-effects] [--preset NAME] [--json]\n  or timeline link --project PATH|--attach DESCRIPTOR --clip CLIP_ID [--clip CLIP_ID ...] [--id LINK_ID] [--unlink] [--json]
  or timeline set-clip-audio --project PATH|--attach DESCRIPTOR --clip CLIP_ID [--gain-millidecibels N] [--pan-basis-points N] [--fade-in NUM/DEN] [--fade-out NUM/DEN] [--noise-reduction-db N] [--eq-low-hz N] [--eq-low-db N] [--eq-mid-hz N] [--eq-mid-db N] [--eq-mid-q N] [--eq-high-hz N] [--eq-high-db N] [--clear-eq] [--compressor-threshold-db N] [--compressor-ratio N] [--compressor-attack-ms N] [--compressor-release-ms N] [--compressor-makeup-db N] [--clear-compressor] [--echo-delay-ms N] [--echo-feedback N] [--echo-mix N] [--echo-damping-hz N] [--clear-echo] [--hum-hz 0|50|60] [--de-ess N] [--de-reverb N] [--clear-voice-enhance] [--reverb-decay-ms N] [--reverb-mix N] [--reverb-size N] [--reverb-damping N] [--clear-reverb] [--chorus-rate N] [--chorus-depth N] [--chorus-mix N] [--chorus-voices N] [--clear-chorus] [--pitch-semitones -24..24] [--pitch-mix N] [--pitch-keep-voice true|false] [--clear-pitch] [--gain-curve POINTS] [--pan-curve POINTS] [--clear-gain-curve] [--clear-pan-curve] [--json]\n  or timeline enhance-audio --project PATH|--attach DESCRIPTOR --clip CLIP_ID [--strength 0..100] [--preset voice|natural] [--mains-hz 0|50|60] [--json]
  or timeline set-clip-playback --project PATH|--attach DESCRIPTOR --clip CLIP_ID [--rate NUM/DEN] [--reversed true|false] [--frozen true|false] [--json]\n  or timeline add-keyframe --project PATH|--attach DESCRIPTOR --clip CLIP_ID --channel opacity|x|y|scale_x|scale_y|rotation|mask_centre_x|mask_centre_y|mask_width|mask_height|mask_rotation --at NUM/DEN --value N [--easing linear|ease_in|ease_out|ease_in_out|ease_out_back|ease_out_bounce|constant] [--json]\n  or timeline clear-animation --project PATH|--attach DESCRIPTOR --clip CLIP_ID [--channel CHANNEL] [--json]\n  or timeline follow-motion --project PATH|--attach DESCRIPTOR --clip CLIP_ID [--stride N] [--json]\n  or timeline steady-shot --project PATH|--attach DESCRIPTOR --clip CLIP_ID [--stride N] [--json]\n  or timeline move-clip --project PATH|--attach DESCRIPTOR --clip CLIP_ID --track TRACK_ID --at NUM/DEN [--json]\n  or timeline move-clips --project PATH|--attach DESCRIPTOR --track TRACK_ID --clips CLIP_ID[,CLIP_ID...] --delta NUM/DEN [--json]\n  or timeline trim-clip --project PATH|--attach DESCRIPTOR --clip CLIP_ID --edge start|end --to NUM/DEN [--ripple] [--json]\n  or timeline resize-clip --project PATH|--attach DESCRIPTOR --clip CLIP_ID --edge start|end --to NUM/DEN [--json]\n  or timeline split-clip --project PATH|--attach DESCRIPTOR --clip CLIP_ID --at NUM/DEN [--id NEW_CLIP_ID] [--json]\n  or timeline slip-clip --project PATH|--attach DESCRIPTOR --clip CLIP_ID --delta NUM/DEN [--json]\n  or timeline roll-clip --project PATH|--attach DESCRIPTOR --clip CLIP_ID --delta NUM/DEN [--json]\n  or timeline slide-clip --project PATH|--attach DESCRIPTOR --clip CLIP_ID --delta NUM/DEN [--json]\n  or timeline duck-clip --project PATH|--attach DESCRIPTOR --track TRACK_ID --clip CLIP_ID --voice-track TRACK_ID [--duck-db N] [--json]\n  or timeline delete-clip --project PATH|--attach DESCRIPTOR --clip CLIP_ID [--json]\n  or timeline ripple-delete-clip --project PATH|--attach DESCRIPTOR --clip CLIP_ID [--json]\n  or workspace inspect --root DIR [--json]
  or workspace scan --root DIR [--json]
  or workspace group --root DIR --name NAME [--tags a,b] [--json]
  or workspace add --root DIR --file PROJECT [--group NAME] [--json]
  or workspace fork --root DIR --file PROJECT --to PATH [--name NAME] [--group NAME] [--json]
  or workspace skills --root DIR [--json]
  or workspace skill --root DIR --name NAME [--json]
  or workspace session show --file SESSION [--json]
  or workspace session group-create --file SESSION --name NAME [--json]
  or workspace session group-rename --file SESSION --id ID --name NAME [--json]
  or workspace session group-collapse --file SESSION --id ID [--expand] [--json]
  or workspace session group-assign --file SESSION --project PROJECT_ID --id ID|--leave [--json]
  or workspace session group-delete --file SESSION --id ID [--json]
  or assets list [--query TEXT] [--kind sound_effect|music|font|model|animation|image|lut|template] [--commercial] [--json]
  or assets get --id ASSET_ID [--json]
  or assets credits (--id ID[,ID...]|--project PATH) [--json]
  or assets render --id ASSET_ID --out PATH [--force] [--json]
  or assets verify [--id ID[,ID...]] [--json]
  or assets user <list|add|remove|verify|credits> ... [--json]
  or assets user list [--root DIR] [--json]
  or assets user add --name NAME --from PATH --kind sound_effect|music|font|model|animation|image|lut [--root DIR] [--summary TEXT] [--licence TEXT] [--credit] [--commercial] [--derivatives] [--share-alike] [--attribution TEXT] [--origin TEXT] [--author TEXT] [--json]
  or assets user remove --id NAME [--root DIR] [--json]
  or assets user verify [--root DIR] [--json]
  or assets user credits [--root DIR] [--json]
  or composition list --project PATH [--stale] [--json]
  or composition status --project PATH --id LINK_ID [--json]
  or composition dependencies --project PATH --id LINK_ID [--json]
  or composition record --project PATH --source PATH --kind code|scene --media MEDIA_ID --output PATH [--id LINK_ID] [--watch|--unwatch] [--json]
  or composition watch --project PATH [--json]
  or composition watch --project PATH --id LINK_ID (--on | --off) [--json]
  or composition refresh --project PATH --attach DESCRIPTOR (--id LINK_ID | --all | --auto) [--json]\n  or composition serve --project PATH --attach DESCRIPTOR [--interval SECONDS] [--once] [--json]\n  or composition render --attach DESCRIPTOR --id LINK_ID [--json]\n  or composition render-status --attach DESCRIPTOR --job JOB_ID [--json]\n  or composition cancel-render --attach DESCRIPTOR --job JOB_ID [--json]
  or composition remove --project PATH --id LINK_ID [--json]
  or lut list --project PATH|--attach DESCRIPTOR [--json]\n  or lut import --project PATH|--attach DESCRIPTOR --file PATH.cube [--name NAME] [--json]\n  or lut remove --project PATH|--attach DESCRIPTOR --name NAME [--json]\n  or session serve --file PATH [--descriptor PATH] [--json]\n  or session describe --attach DESCRIPTOR [--json]\n  or session checkpoint --attach DESCRIPTOR [--json]\n  or session salvage --attach DESCRIPTOR --destination PATH [--json]\n  or session shutdown --attach DESCRIPTOR [--discard-unsaved] [--json]\n  or garbage clean [--dry-run] [--verbose] [--quiet] [--json]\n  or assistant adapters [--json]\n  or assistant install-adapter --kind codex|claude-code|pi [--connect] [--json]\n  or build <deb|mac|windows> [--out-dir DIR] [--plan|--dry-run] [--skip-codec-rebuild] [--ssh HOST] [--verbose] [--json]\n  or test <linux|macos|windows> [--app-dir DIR] [--only SUITE] [--fast] [--fail-fast] [--keep-sandbox-on-fail] [--ssh HOST] [--verbose] [--json]\n  or --help\n\nA DESCRIPTOR may be the endpoint descriptor itself or a session pointer the\napp keeps current, such as the workspace project.json; a pointer is followed\nthrough its descriptor_path so one command line survives a project switch.\nKIND is cross_dissolve, fade_through_black, fade_through_white, wipe,\nwipe_diagonal, iris_circle, barn_door, wipe_radial, push_left, glitch,\nwhip_pan, light_leak, film_burn or morph; pass\nnone to clear a transition. Export derives its container from the destination extension;\n--profile, when passed, must agree with it. Times and deltas are exact NUM/DEN rationals in seconds; N\nsuffixes in the visual, audio and playback verbs are the model's own units\n(milli-canvas, milli-degrees, basis points, millidecibels). A reversed clip\nplays SILENT: the mixer walks a decoded window FORWARD, so a reversed clip's\nsoundtrack would run forwards under a backwards picture. Reversing is a\npicture-only operation and the clip plays silent. The clip keeps its audio, and setting\nreversed back to false restores it. --adjustment true makes a clip grade the
picture beneath it instead of drawing one: everything below it composites, that
picture takes the clip's effects, curves, wheels and lookup table, and the graded
picture becomes the backdrop for everything above; --adjustment false turns it
back into a layer with its own picture."
}

/// The usage lines that describe one verb path, for `--help` on a nested verb.
///
/// The verb path a catalog id stands for, or `None` when the words are not an id.
///
/// See [`CATALOG_VERBS`] for why the pairing is written down rather than derived.
/// The verbs `or queries --json` publishes, each paired with the verb that reads it.
///
/// The reading half of the catalog had the same defect as the writing half and was
/// measured at the same time: every one of the eleven ids answered `no help for …`
/// while its verb worked. A query id is what a planner or an MCP client is handed, so
/// an id that answers nothing one command later is the same refusal.
const QUERY_VERBS: [(&str, &str); 21] = [
    ("media.get", "media get"),
    ("media.list", "media list"),
    ("project.ai_generation", "project ai-generation"),
    ("project.agent_context", "project context"),
    ("project.authoring_bundle", "project source list"),
    ("project.authoring_source", "project source read"),
    ("project.assistant_sessions", "project session list"),
    ("project.bundle_verify", "project bundle verify"),
    ("project.sequence.timeline", "timeline sequence-timeline"),
    ("project.sequences", "timeline sequences"),
    ("project.shaders", "timeline shaders"),
    ("project.summary", "project summary"),
    ("project.validate", "project validate"),
    ("timeline.clip", "timeline clip"),
    ("timeline.clips", "timeline clips"),
    ("timeline.markers", "timeline markers"),
    ("timeline.problems", "timeline problems"),
    ("timeline.sequence.settings", "timeline settings"),
    ("timeline.snap", "timeline snap"),
    ("timeline.overview", "timeline overview"),
    ("timeline.tracks", "timeline tracks"),
];

fn catalog_verb(path: &[String]) -> Option<Vec<String>> {
    if path.len() != 1 {
        return None;
    }
    let id = path.first()?;
    CATALOG_VERBS
        .iter()
        .chain(QUERY_VERBS.iter())
        .find(|(candidate, _)| candidate == id)
        .map(|(_, verb)| verb.split_whitespace().map(str::to_owned).collect())
}

/// The whole CLI's usage is one static block; asking for help on a verb means
/// selecting the lines that start with that verb's path. Doing it by prefix keeps
/// the help and the block in one place, so a verb whose line is edited cannot be
/// documented twice — and a verb with no line returns `None`, which the caller
/// reports as "no help" rather than printing the whole block as if it answered.
///
/// Matching is by **whole word**, not by raw prefix: `timeline set-clip-audio`
/// must not answer for `timeline set-clip-audios`, and `export` must not swallow
/// `export start`'s line when the person asked about a verb that does not exist.
/// The usage lines that describe one verb.
///
/// Matching has to understand the ALTERNATION the usage block writes, because that is
/// how a verb with two spellings is advertised: `or timeline insert-text|insert-caption`
/// is one line, and neither `or timeline insert-text --help` nor
/// `or timeline insert-caption --help` appeared in the block as a substring. Asking for
/// help on a verb the program itself printed answered `no help for …`, which is the same
/// defect as printing a group path and refusing it one command later.
fn help_lines_for(path: &[String]) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    let lines: Vec<&str> = usage()
        .lines()
        .filter(|line| line_describes(line, path))
        .collect();
    if lines.is_empty() {
        return None;
    }
    let mut answer = lines.join("\n");
    answer.push_str("\n\nRun `or --help` for every verb.");
    // The one verb whose help is INCOMPLETE without a list: `--do` takes a core
    // command id, and the ids a sequence accepts are a fact of the engine
    // (`or_core::SEQUENCE_EDIT_COMMANDS`), not of this usage block. Asked for
    // `--help` the CLI used to print `--do TIMELINE_COMMAND` and stop, so the only
    // way to learn what a sequence accepts was to read the crate; running
    // `--do timeline.nonsense` and `--do timeline.sequences.create` answered
    // `unknown command` and `that command cannot be run inside a sequence`, neither
    // naming an id. Printed from the constant so this list cannot go stale.
    if path
        .iter()
        .map(String::as_str)
        .eq(["timeline", "in-sequence"])
    {
        answer.push_str(
            "\n\nA sequence may run these commands with --do (or_core::SEQUENCE_EDIT_COMMANDS):",
        );
        for id in or_core::SEQUENCE_EDIT_COMMANDS {
            answer.push_str("\n  ");
            answer.push_str(id);
        }
    }
    Some(answer)
}

/// Whether one usage line's first `path.len()` words name `path`.
///
/// A word may list spellings separated by `|`, and `>` marks a word that leads into
/// sub-verbs (`or motion asset <list|validate|…>`), so it is trimmed before the
/// comparison. Everything after the verb is flags and is ignored.
fn line_describes(line: &str, path: &[String]) -> bool {
    let mut words = line.split_whitespace();
    if words.next() != Some("or") {
        return false;
    }
    for wanted in path {
        let Some(word) = words.next() else {
            return false;
        };
        let cleaned = word.trim_end_matches('>');
        let matches = cleaned
            .split('|')
            .any(|spelling| spelling.trim_matches('<') == wanted);
        if !matches {
            return false;
        }
    }
    true
}

/// Rewrites a one-token catalog id into the verb path that implements it.
///
/// Only the FIRST argument, and only when the whole of it is an id the catalogs
/// publish: `or media.add --project …` runs `or media add --project …`, while
/// `or media add …` is left exactly as written and a word that merely contains a
/// dot (`or version.1`) is still refused as the unknown command it is.
///
/// The pairing is the same table `--help` uses, so an id cannot be invocable and
/// undescribed, or described and inert: one table, both halves.
fn dispatch_catalog_id(args: Vec<OsString>) -> Vec<OsString> {
    let Some(first) = args.first().and_then(|value| value.to_str()) else {
        return args;
    };
    let Some(verb) = CATALOG_VERBS
        .iter()
        .chain(QUERY_VERBS.iter())
        .find(|(id, _)| *id == first)
        .map(|(_, verb)| *verb)
    else {
        return args;
    };
    let mut rewritten: Vec<OsString> = verb
        .split_whitespace()
        .map(OsString::from)
        .collect::<Vec<_>>();
    rewritten.extend(args.into_iter().skip(1));
    rewritten
}

/// `--json` is a flag for `or`: the dispatcher requires it to be the FINAL
/// argument, which is natural for `or test linux --json` but awkward for a verb
/// with flags after it (`or build deb --dry-run --json`, `or test macos
/// --only ai --json`). hoisting it to the end makes the documented position
/// optional while keeping `without_json_flag`'s ordering rule intact.
///
/// Only tokens BEFORE the `--` separator are hoisted: after `--` everything
/// belongs to the child a verb (`or tools run node -- …`) starts, so a child's
/// own `--json` must be left exactly where it was typed.
fn hoist_json_flag(args: Vec<OsString>) -> Vec<OsString> {
    let separator = args.iter().position(|argument| is(argument, "--"));
    let (own, passed) = match separator {
        Some(at) => (args[..at].to_vec(), args[at..].to_vec()),
        None => (args.clone(), Vec::new()),
    };
    let mut hoisted: Vec<OsString> = Vec::with_capacity(own.len());
    let mut seen = false;
    for argument in own {
        if is(&argument, "--json") {
            seen = true;
            continue;
        }
        hoisted.push(argument);
    }
    if seen {
        hoisted.push(OsString::from("--json"));
    }
    hoisted.extend(passed);
    hoisted
}

fn is_semantic_command(value: &OsStr) -> bool {
    [
        "commands",
        "queries",
        "project",
        "history",
        "recovery",
        "media",
        "timeline",
        "captions",
        "export",
        "motion",
        "3d",
        "matte",
        "beats",
        "effects",
        "lut",
        "session",
        "workspace",
        "assets",
        "composition",
        "garbage",
        "assistant",
        "build",
        "test",
    ]
    .iter()
    .any(|command| is(value, command))
}
