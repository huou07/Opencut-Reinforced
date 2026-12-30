//! External tools as the app sees them: detected once, described fully, and
//! launched only when a person asks.
//!
//! Detection is `or_tools`; the catalog and the probe policy are
//! `or_core::external_tools`, so the CLI and an agent tool answer with the
//! same facts. This module only shapes the answer for the app. No function
//! here installs, downloads or sends anything.

use or_core::{Platform, ToolDescriptor, ToolState, tool, tools_for};
use or_tools::process::{self, CompanionRun};
use or_tools::{launch, statuses};

/// One catalog entry plus what this machine answered.
#[derive(Clone, Debug, serde::Serialize)]
pub struct ExternalToolView {
    pub id: String,
    pub name: String,
    pub category: String,
    pub summary: String,
    pub benefit: String,
    pub license: String,
    pub license_note: Option<String>,
    pub homepage: String,
    pub install_page: String,
    /// The exact command for this platform, ready to copy.
    pub install_command: Option<String>,
    pub install_note: Option<String>,
    pub size_hint: String,
    pub runtime: String,
    /// The command that opens the companion window, when it has one.
    pub gui_command: Option<String>,
    /// Output kinds, most editable first.
    pub outputs: Vec<String>,
    /// True when the tool is installed into a project, not the machine.
    pub project_scoped: bool,
    pub removable: bool,
    /// How to take it off this machine, in plain words.
    pub remove_hint: String,
    /// How to get a newer release, in plain words.
    pub update_hint: String,
    /// "ready", "missing", "failed" or "unsupported".
    pub state: String,
    pub version: Option<String>,
    pub executable: Option<String>,
    pub detail: String,
    /// True when OR may launch this tool right now.
    pub launchable: bool,
    /// The one-click job this tool offers, when it has one.
    pub job_label: Option<String>,
    /// The file that job must be given first, when it cannot run without one.
    pub job_input_label: Option<String>,
    /// Extensions the picker offers for that file, without the dot.
    pub job_input_extensions: Vec<String>,
}

/// What happened when a person asked to open a companion.
#[derive(Clone, Debug, serde::Serialize)]
pub struct ExternalToolLaunch {
    pub launched: bool,
    pub detail: String,
}

fn view(descriptor: &ToolDescriptor, platform: Platform) -> ExternalToolView {
    let status = or_tools::probe(descriptor);
    let install = descriptor.install_command(platform);
    ExternalToolView {
        id: descriptor.id.to_owned(),
        name: descriptor.name.to_owned(),
        category: descriptor.category.label().to_owned(),
        summary: descriptor.summary.to_owned(),
        benefit: descriptor.benefit.to_owned(),
        license: descriptor.license.to_owned(),
        license_note: descriptor.license_note.map(str::to_owned),
        homepage: descriptor.homepage.to_owned(),
        install_page: descriptor.install_page.to_owned(),
        install_command: install.map(|command| command.command.to_owned()),
        install_note: install.map(|command| command.note.to_owned()),
        size_hint: descriptor.size_hint.to_owned(),
        runtime: descriptor.runtime.to_owned(),
        gui_command: descriptor.gui_program.map(str::to_owned),
        outputs: descriptor
            .outputs
            .iter()
            .map(|output| output.label().to_owned())
            .collect(),
        project_scoped: descriptor.project_scoped,
        removable: descriptor.removable,
        remove_hint: descriptor.remove_hint.to_owned(),
        update_hint: descriptor.update_hint.to_owned(),
        state: match status.state {
            ToolState::Ready => "ready",
            ToolState::Missing => "missing",
            ToolState::Failed => "failed",
            ToolState::Unsupported => "unsupported",
            ToolState::ProjectScoped => "project_scoped",
        }
        .to_owned(),
        launchable: status.state == ToolState::Ready && descriptor.gui_program.is_some(),
        version: status.version,
        executable: status.executable,
        detail: status.detail,
        job_label: descriptor.job.map(|job| job.label.to_owned()),
        job_input_label: descriptor
            .job
            .and_then(|job| job.input)
            .map(|input| input.label.to_owned()),
        job_input_extensions: descriptor
            .job
            .and_then(|job| job.input)
            .map(|input| {
                input
                    .extensions
                    .iter()
                    .map(|ext| (*ext).to_owned())
                    .collect()
            })
            .unwrap_or_default(),
    }
}

/// Every tool this build can manage on this machine, already probed.
///
/// The list is short and fixed; it is not a scan of the filesystem. Each probe
/// runs the tool's own version flag, so opening Settings costs a handful of
/// short processes and nothing else.
pub fn list_external_tools() -> Vec<ExternalToolView> {
    let platform = Platform::current();
    tools_for(platform)
        .map(|descriptor| view(descriptor, platform))
        .collect()
}

/// Re-probes one tool, e.g. after a person installed it.
pub fn check_external_tool(id: String) -> Result<ExternalToolView, String> {
    let platform = Platform::current();
    let descriptor = tool(&id).ok_or_else(|| format!("unknown external tool: {id}"))?;
    Ok(view(descriptor, platform))
}

/// Probes everything and returns only the ids that are ready.
///
/// Used by workflows that must not offer a tool that cannot run.
pub fn ready_external_tools() -> Vec<String> {
    statuses(Platform::current())
        .into_iter()
        .filter(|status| status.state == ToolState::Ready)
        .map(|status| status.id)
        .collect()
}

/// Opens a companion tool's own window.
///
/// This is the only function that launches a program without a project file.
/// It requires the tool to have answered its probe first, so a broken install
/// reports why instead of flashing a window and dying.
pub fn launch_external_tool(id: String) -> Result<ExternalToolLaunch, String> {
    let outcome = launch(&id)?;
    Ok(ExternalToolLaunch {
        launched: outcome.launched,
        detail: outcome.detail,
    })
}

/// A companion's background run, as the panel shows it.
#[derive(Clone, Debug, serde::Serialize)]
pub struct CompanionRunView {
    pub id: String,
    pub running: bool,
    pub pid: u32,
    /// The command a person would type to repeat this run.
    pub command: String,
    pub output: Option<String>,
    pub log: String,
    pub elapsed_seconds: u64,
    pub exit_code: Option<i32>,
    /// The last line the tool printed.
    pub last_line: String,
    /// One sentence: running, finished, or stopped without a word.
    pub detail: String,
}

fn run_view(run: CompanionRun) -> CompanionRunView {
    CompanionRunView {
        id: run.id,
        running: run.running,
        pid: run.pid,
        command: run.command,
        output: run.output,
        log: run.log,
        elapsed_seconds: run.elapsed_seconds,
        exit_code: run.exit_code,
        last_line: run.last_line,
        detail: run.detail,
    }
}

/// Every companion that has run on this machine, with what it is doing now.
///
/// The panel reads this on open and while a run is in flight, so a job started
/// by `or tools start` shows up in the app and a job started by a button is
/// visible to the CLI: one record, two surfaces.
pub fn companion_runs() -> Vec<CompanionRunView> {
    process::runs(&process::companion_root())
        .into_iter()
        .map(run_view)
        .collect()
}

/// Starts a companion's one-click job in the background.
///
/// The catalog states the command and the file it writes; the caller names only
/// the tool, so no screen builds a command line.
pub fn start_companion_job(id: String) -> Result<CompanionRunView, String> {
    process::start(&id, &[]).map(run_view)
}

/// What the file a job would render actually holds, when the tool can be asked.
///
/// A `.riv` may carry several artboards and, on each, both an animation and a state
/// machine, so "render it" is a choice the person has not made yet. A panel that started
/// the job anyway would render one of several answers and never say which. A format that
/// holds exactly one thing answers `None`, which is not an error.
pub fn describe_companion_input(id: String, input_path: String) -> Result<Option<String>, String> {
    process::describe_input(&id, std::path::Path::new(&input_path))
}

/// Starts a job that needs one file, with the file the person picked.
///
/// The file is passed through untouched: OR never copies or moves a source the
/// person owns. A job that declares no file ignores this and runs as usual.
pub fn start_companion_job_with_input(
    id: String,
    input_path: String,
) -> Result<CompanionRunView, String> {
    process::start_job(&id, Some(std::path::Path::new(&input_path))).map(run_view)
}

/// Starts a job with the file the person picked AND what they chose about it.
///
/// A `.riv` holding four artboards needs to be told which one; the choices travel as the
/// names the program accepts, so a panel never builds a command line and a new choice is
/// a field here rather than a string a screen concatenates.
#[allow(clippy::too_many_arguments)]
pub fn start_companion_job_with_choices(
    id: String,
    input_path: String,
    artboard: Option<String>,
    state_machine: Option<String>,
    animation: Option<String>,
) -> Result<CompanionRunView, String> {
    let choices = process::JobChoices {
        artboard,
        state_machine,
        animation,
    };
    process::start_job_with_choices(&id, Some(std::path::Path::new(&input_path)), &choices)
        .map(run_view)
}

/// Stops whatever that tool is running here.
pub fn stop_companion_job(id: String) -> Result<CompanionRunView, String> {
    process::stop(&id).map(run_view)
}

/// Runs the catalog's setup (or removal) command for one companion on the
/// host. Used by the Web Settings page, which cannot spawn a local shell.
pub fn run_external_tool_setup(id: String, remove: bool) -> Result<serde_json::Value, String> {
    let platform = Platform::current();
    let descriptor = tool(&id).ok_or_else(|| format!("unknown external tool: {id}"))?;
    let install = descriptor
        .install_command(platform)
        .map(|command| command.command);
    let directory = if descriptor.project_scoped {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(std::path::PathBuf::from)
            .ok_or_else(|| "the host has no home folder for companion tools".to_owned())?;
        let directory = home.join(".or").join("companions").join(&id);
        std::fs::create_dir_all(&directory)
            .map_err(|error| format!("the companion folder could not be created: {error}"))?;
        Some(directory)
    } else {
        None
    };
    let command = if remove {
        removal_command(
            install.as_deref(),
            descriptor.project_scoped,
            directory.as_deref(),
        )?
    } else {
        install
            .ok_or_else(|| format!("{id} has no setup command for this platform"))?
            .to_owned()
    };
    let command = if !remove && descriptor.project_scoped {
        let Some(directory) = directory.as_deref() else {
            return Err("the companion folder is unavailable".to_owned());
        };
        project_scoped_install(&command, directory)
    } else {
        command
    };
    if !remove && let Some(refusal) = or_tools::sandbox_setup_refusal(&command) {
        return Ok(serde_json::json!({
            "succeeded": false,
            "command": command,
            "summary": refusal,
            "output": refusal,
        }));
    }
    let output = if std::env::consts::OS == "windows" {
        std::process::Command::new("cmd.exe")
            .args(["/c", &command])
            .output()
    } else {
        let mut child = std::process::Command::new("sh");
        child.args(["-lc", &command]);
        if let Some(directory) = directory.as_deref()
            && !remove
        {
            child.current_dir(directory);
        }
        child.output()
    }
    .map_err(|error| format!("the setup command could not start: {error}"))?;
    let mut text = String::new();
    text.push_str(&String::from_utf8_lossy(&output.stdout));
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    let succeeded = output.status.success();
    if remove && succeeded && descriptor.project_scoped {
        if let Some(directory) = directory.as_deref() {
            let _ = std::fs::remove_dir_all(directory);
        }
    }
    let tail: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let summary = if succeeded {
        "Setup finished.".to_owned()
    } else {
        let hint = tail.last().copied().unwrap_or("it printed nothing");
        format!(
            "Setup failed with exit code {}: {hint}",
            output.status.code().unwrap_or(-1)
        )
    };
    Ok(serde_json::json!({
        "succeeded": succeeded,
        "command": command,
        "summary": summary,
        "output": tail.iter().rev().take(200).rev().copied().collect::<Vec<_>>().join("\n"),
    }))
}

fn project_scoped_install(command: &str, directory: &std::path::Path) -> String {
    let trimmed = command.trim();
    let lower = trimmed.to_ascii_lowercase();
    let rest = if let Some(rest) = lower.strip_prefix("npm install ") {
        Some(trimmed[trimmed.len() - rest.len()..].to_owned())
    } else if let Some(rest) = lower.strip_prefix("npm i ") {
        Some(trimmed[trimmed.len() - rest.len()..].to_owned())
    } else {
        None
    };
    let Some(rest) = rest else {
        return trimmed.to_owned();
    };
    if rest.trim_start().starts_with("-g") {
        return trimmed.to_owned();
    }
    format!(
        "npm install --prefix \"{}\" {}",
        directory.display(),
        rest.trim()
    )
}

fn removal_command(
    install: Option<&str>,
    project_scoped: bool,
    directory: Option<&std::path::Path>,
) -> Result<String, String> {
    let command = install
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "this tool has no recorded setup command to undo".to_owned())?;
    let lower = command.to_ascii_lowercase();
    let strip_versions = |packages: &str| -> String {
        packages
            .split_whitespace()
            .filter(|token| !token.is_empty())
            .map(|token| match token.rfind('@') {
                Some(0) | None => token.to_owned(),
                Some(at) => token[..at].to_owned(),
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    for prefix in ["npm install -g ", "npm i -g ", "npm add -g "] {
        if lower.starts_with(prefix) {
            let packages = command[prefix.len()..].trim();
            return Ok(format!("npm uninstall -g {}", strip_versions(packages)));
        }
    }
    if project_scoped {
        let Some(directory) = directory else {
            return Err("the companion folder is unavailable".to_owned());
        };
        for prefix in ["npm install ", "npm i ", "npm add "] {
            if lower.starts_with(prefix) {
                let packages = command[prefix.len()..].trim();
                if packages.starts_with("-g") {
                    continue;
                }
                return Ok(format!(
                    "npm uninstall --prefix \"{}\" {}",
                    directory.display(),
                    strip_versions(packages)
                ));
            }
        }
    }
    Err("this tool has no automatic removal command; follow its removal hint".to_owned())
}

#[cfg(test)]
mod tests {
    use super::{check_external_tool, list_external_tools};

    #[test]
    fn the_catalog_is_listed_with_a_state_for_every_entry() {
        let tools = list_external_tools();
        assert!(!tools.is_empty());
        for tool in &tools {
            assert!(!tool.name.is_empty());
            assert!(!tool.summary.is_empty());
            assert!(!tool.license.is_empty());
            assert!(
                matches!(
                    tool.state.as_str(),
                    "ready" | "missing" | "failed" | "unsupported" | "project_scoped"
                ),
                "{} had state {}",
                tool.id,
                tool.state
            );
            if tool.state != "ready" {
                assert!(
                    !tool.detail.is_empty(),
                    "{} was not ready and had no detail",
                    tool.id
                );
            }
        }
    }

    #[test]
    fn a_job_says_which_file_it_needs_and_a_jobless_tool_says_nothing() {
        let tools = list_external_tools();
        let lottie = tools
            .iter()
            .find(|tool| tool.id == "lottie")
            .expect("the Lottie renderer is in the catalog");
        assert_eq!(
            lottie.job_input_label.as_deref(),
            Some("Lottie animation"),
            "the row must ask for the animation by name"
        );
        assert_eq!(lottie.job_input_extensions, vec!["json".to_owned()]);
        // The FFmpeg job compresses a clip the user picks, so it must ask for
        // one; a tool with no job at all must not.
        let ffmpeg = tools
            .iter()
            .find(|tool| tool.id == "ffmpeg")
            .expect("ffmpeg is in the catalog");
        assert_eq!(
            ffmpeg.job_input_label.as_deref(),
            Some("Video"),
            "the compress job must ask for the clip it compresses"
        );
        assert!(
            ffmpeg
                .job_input_extensions
                .iter()
                .any(|extension| extension == "mp4"),
            "the clip picker must offer the formats the job accepts"
        );
        let node = tools
            .iter()
            .find(|tool| tool.id == "node")
            .expect("Node.js is in the catalog");
        assert!(
            node.job_label.is_none() && node.job_input_label.is_none(),
            "a tool with no job must not describe one or ask for a file"
        );
    }

    #[test]
    fn an_unknown_id_is_an_error_not_a_panic() {
        assert!(check_external_tool("no-such-tool".to_owned()).is_err());
    }
}
