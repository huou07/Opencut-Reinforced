//! Host-side probing for the external tools `or_core` describes.
//!
//! The catalog and the decision live in `or_core::external_tools` and stay
//! pure. This crate is the only place that spawns a tool: it runs the version
//! flag with a bound, and opens a companion window when a person asks.
//!
//! It exists so the app, the CLI and an agent tool probe the same way instead
//! of each growing its own process handling.

pub mod process;

#[cfg(test)]
pub(crate) fn install_test_host() {
    #[cfg(unix)]
    {
        if !or_os_adapter_mac_arm::install_host_on_macos() {
            let _ = or_os_adapter_deb_x86::install_host();
        }
    }
}

use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use or_core::{
    CommandOutput, CommandRunner, Platform, ToolDescriptor, ToolState, ToolStatus, probe_tool_in,
    tool, tools_for,
};

/// How long a probe may take before it is killed.
///
/// A version flag is instant on a working tool. A GUI-first program that
/// ignores the flag is the case this bounds; it is not a render timeout.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(4);

/// How long a person-requested tool run may take before it is killed.
///
/// Renders and conversions legitimately take minutes, so this is a backstop
/// against a hung process, not a probe bound.
pub const RUN_TIMEOUT: Duration = Duration::from_secs(600);

/// Runs one program with a bounded wait and captured output.
pub struct SystemCommandRunner {
    timeout: Duration,
    directory: Option<std::path::PathBuf>,
}

impl SystemCommandRunner {
    pub fn new() -> Self {
        Self {
            timeout: PROBE_TIMEOUT,
            directory: None,
        }
    }

    pub fn with_timeout(timeout: Duration) -> Self {
        Self {
            timeout,
            directory: None,
        }
    }
}

impl Default for SystemCommandRunner {
    fn default() -> Self {
        Self::new()
    }
}

impl CommandRunner for SystemCommandRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<CommandOutput, String> {
        self.run_in(program, args, None)
    }

    fn run_in(
        &self,
        program: &str,
        args: &[&str],
        directory: Option<&std::path::Path>,
    ) -> Result<CommandOutput, String> {
        let directory = directory.or(self.directory.as_deref());
        let mut command = Command::new(program);
        command.args(args);
        if let Some(directory) = directory {
            command.current_dir(directory);
            // The job wrapper prepends this folder to PATH (see `script_body`), and a
            // probe must answer about the environment the job will actually run in. A
            // COMPILED companion lives here — `rive-render` in
            // `~/.or/companions/rive` — so without this the probe says "not installed"
            // for a helper that is there, which reads as a broken install and offers
            // to install something already present.
            let mut path = directory.as_os_str().to_os_string();
            if let Some(existing) = std::env::var_os("PATH") {
                path.push(if cfg!(windows) { ";" } else { ":" });
                path.push(existing);
            }
            command.env("PATH", path);
        }
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("{program}: {error}"))?;

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let (sender, receiver) = mpsc::channel();
        if let Some(stdout) = stdout {
            let sender = sender.clone();
            std::thread::spawn(move || {
                let mut reader = stdout;
                let mut text = String::new();
                let _ = reader.read_to_string(&mut text);
                let _ = sender.send(("stdout", text));
            });
        }
        if let Some(stderr) = stderr {
            let sender = sender.clone();
            std::thread::spawn(move || {
                let mut reader = stderr;
                let mut text = String::new();
                let _ = reader.read_to_string(&mut text);
                let _ = sender.send(("stderr", text));
            });
        }
        drop(sender);

        let started = Instant::now();
        let mut status = None;
        while started.elapsed() < self.timeout {
            match child.try_wait() {
                Ok(Some(exit)) => {
                    status = Some(exit);
                    break;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(10)),
                Err(error) => return Err(format!("{program}: {error}")),
            }
        }
        let Some(status) = status else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!(
                "{program} did not answer within {} seconds.",
                self.timeout.as_secs()
            ));
        };

        let mut stdout_text = String::new();
        let mut stderr_text = String::new();
        for (stream, text) in receiver.try_iter() {
            match stream {
                "stdout" => stdout_text.push_str(&text),
                _ => stderr_text.push_str(&text),
            }
        }
        Ok(CommandOutput {
            success: status.success(),
            stdout: stdout_text,
            stderr: stderr_text,
        })
    }
}

/// Runs a ready catalog tool with the arguments a person supplied.
///
/// The catalog is the allow-list: an id outside it is rejected, and a tool that
/// is missing or broken is reported before anything is spawned. Arguments are
/// passed through untouched, never through a shell.
pub fn run_tool(
    id: &str,
    arguments: &[String],
    timeout: Duration,
) -> Result<CommandOutput, String> {
    let descriptor = tool(id).ok_or_else(|| format!("unknown companion tool: {id}"))?;
    let status = probe(descriptor);
    if status.state != ToolState::Ready {
        return Err(format!(
            "{} is not ready: {}",
            descriptor.name, status.detail
        ));
    }
    let runner = SystemCommandRunner::with_timeout(timeout);
    let borrowed: Vec<&str> = arguments.iter().map(String::as_str).collect();
    // The probe answers "is this installed", not "how do I use it": a launcher
    // such as `npx --no-install puppeteer-lottie` keeps its prefix here, so a
    // render cannot silently become `npx <animation>`.
    match descriptor.run {
        Some(run) => {
            let mut args: Vec<&str> = run.args.to_vec();
            args.extend(borrowed);
            runner.run(run.program, &args)
        }
        // A tool without a command line is not "its probe, plus your words":
        // that is how `or tools run gltf model.gltf out/` used to become
        // `npx model.gltf` and hang for the whole timeout. Say what is true.
        None => Err(format!(
            "{} has no command line to run: {} Its setup and removal are in Settings, under Resources.",
            descriptor.name, descriptor.summary
        )),
    }
}

/// The setup command for a tool on this platform, when one exists.
pub fn setup_command(id: &str, platform: Platform) -> Result<String, String> {
    let descriptor = tool(id).ok_or_else(|| format!("unknown companion tool: {id}"))?;
    let install = descriptor.install_command(platform).ok_or_else(|| {
        format!(
            "{} has no setup command for {}",
            descriptor.name,
            platform_name(platform)
        )
    })?;
    Ok(install.command.to_owned())
}

/// The command that undoes a setup command, when one can be derived.
///
/// `npm install -g x` pairs with `npm uninstall -g x`. Anything else — a system
/// package manager, a vendor installer — is left to the tool's own removal
/// hint, because guessing an uninstall is worse than an honest instruction.
pub fn removal_command(install: &str) -> Option<String> {
    let mut words = install.split_whitespace();
    if words.next()? != "npm" {
        return None;
    }
    let verb = words.next()?;
    if !matches!(verb, "install" | "i" | "add") || words.next()? != "-g" {
        return None;
    }
    let package: Vec<&str> = words.collect();
    if package.is_empty() {
        return None;
    }
    Some(format!("npm uninstall -g {}", package.join(" ")))
}

/// The first tool a setup command needs that [present] cannot find, or `None`.
///
/// A Flatpak carries the GNOME runtime (sh, tar, curl, python3, ffmpeg) but not
/// Node.js/npm, pip, git, sudo or apt. Running the panel's "Set up here"
/// command there used to end in a raw `npm: not found` or a failing `sudo apt
/// …`; companion tools instead need the host toolchain (and often Chromium), so
/// the setup stops early with a sentence saying so (2026-12-30 audit). Pure so
/// the rule is testable with a fabricated presence check.
pub fn missing_sandbox_tool(command: &str, present: impl Fn(&str) -> bool) -> Option<String> {
    let tokens: Vec<&str> = command.split_whitespace().collect();
    let mut index = 0;
    while index < tokens.len() {
        let token = tokens[index];
        let Some((name, _)) = token.split_once('=') else {
            break;
        };
        let valid_name = !name.is_empty()
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !name.chars().next().is_some_and(|c| c.is_ascii_digit());
        if !valid_name {
            break;
        }
        index += 1;
    }
    if index >= tokens.len() {
        return None;
    }
    let mut program = tokens[index];
    if program == "sudo" {
        index += 1;
        while index < tokens.len() && tokens[index].starts_with('-') {
            index += 1;
        }
        if index >= tokens.len() {
            return Some("sudo".to_owned());
        }
        program = tokens[index];
    }
    let base = program
        .rsplit('/')
        .next()
        .unwrap_or(program)
        .to_ascii_lowercase();
    match base.as_str() {
        "npm" | "npx" | "node" | "pnpm" | "yarn" => {
            if present("node") {
                None
            } else {
                Some("Node.js (node/npm)".to_owned())
            }
        }
        "pip" | "pip3" => {
            if present("pip") || present("pip3") {
                None
            } else {
                Some("pip".to_owned())
            }
        }
        "python" | "python3" => {
            if tokens.contains(&"pip") && !(present("pip") || present("pip3")) {
                Some("pip".to_owned())
            } else {
                None
            }
        }
        "git" | "apt" | "apt-get" | "clang" | "make" | "gcc" | "cc" => {
            if present(&base) {
                None
            } else if base == "apt-get" {
                Some("apt".to_owned())
            } else {
                Some(base)
            }
        }
        "bash" | "sh" => None,
        other => {
            if present(other) {
                None
            } else {
                Some(other.to_owned())
            }
        }
    }
}

/// The refusal a companion setup command gets inside the Flatpak sandbox when
/// it needs a tool the sandbox does not provide; `None` outside a sandbox or
/// when the tools are present.
pub fn sandbox_setup_refusal(command: &str) -> Option<String> {
    if !or_platform::is_flatpak_sandbox() {
        return None;
    }
    let missing = missing_sandbox_tool(command, |name| {
        or_platform::host().find_program(name).is_some()
    })?;
    Some(format!(
        "Setup needs \"{missing}\", which the Flatpak sandbox does not provide. Companion tools (Node.js, pip, Git, apt) install on the host: install \"{missing}\" on your machine and use the .deb build to run the setup here, or run the setup command on the host. Editing, media import/export, 3D scenes, Speech runtime and AI models keep working inside the Flatpak."
    ))
}

/// Runs a setup (or removal) command the way a terminal would.
///
/// The catalog states one shell command per platform, so this is the only place
/// in the workspace that hands a string to a shell. It is reached only from an
/// explicit user request (`or tools setup <id>`, or the panel's button), and the
/// id must name a catalog tool, so the allow-list still holds.
pub fn run_setup(id: &str, remove: bool, timeout: Duration) -> Result<CommandOutput, String> {
    let platform = Platform::current();
    let install = setup_command(id, platform)?;
    // A setup command that NAMES A SCRIPT needs that script to be there. The build
    // recipe for a COMPILED companion travels inside the product
    // (`ToolScript::contents`), exactly as a job's `render.js` does, so staging it
    // before the setup runs is what turns the catalog's command into something a shell
    // can actually execute. Without this the first compiled companion's setup was
    // `bash build_rive_companion.sh` in a folder that never received the file.
    //
    // Staged whether or not it is used: an npm setup ignores `{script}` entirely, and
    // writing one small file into a folder OR owns costs nothing.
    if !remove
        && let Some(descriptor) = tool(id)
        && let Some(script) = descriptor.job.and_then(|job| job.script)
    {
        let directory = process::companion_directory(id);
        std::fs::create_dir_all(&directory)
            .map_err(|error| format!("{}: {error}", directory.display()))?;
        // The recipe AND the files it compiles. A `render.js` needs nothing else;
        // a build recipe names `main.cpp` and its headers, and staging only the recipe
        // hands the compiler a file that does not exist — which is exactly how the
        // first real `or tools setup rive` failed.
        for file in std::iter::once(script).chain(
            descriptor
                .job
                .iter()
                .flat_map(|job| job.sources.iter().copied()),
        ) {
            let path = directory.join(file.file);
            let current = std::fs::read_to_string(&path).ok();
            if current.as_deref() != Some(file.contents) {
                std::fs::write(&path, file.contents)
                    .map_err(|error| format!("{}: {error}", path.display()))?;
            }
        }
    }
    let command = if remove {
        removal_command(&install).ok_or_else(|| {
            format!(
                "no uninstall command is known for {id}; the removal steps are: {}",
                tool(id)
                    .map(|descriptor| descriptor.remove_hint)
                    .unwrap_or("")
            )
        })?
    } else {
        install
    };
    let mut process = if platform == Platform::Windows {
        let mut process = std::process::Command::new("cmd.exe");
        process.arg("/C").arg(&command);
        process
    } else {
        if !remove && let Some(refusal) = sandbox_setup_refusal(&command) {
            return Err(refusal);
        }
        let mut process = std::process::Command::new("/bin/sh");
        process.arg("-lc").arg(&command);
        process
    };
    // The command runs where the script was staged, so `bash build_rive_companion.sh`
    // means the file this catalog entry ships. An npm install would otherwise run in
    // the person's current directory, which is also not where the package belongs.
    if tool(id).is_some_and(|descriptor| descriptor.project_scoped) {
        let directory = process::companion_directory(id);
        std::fs::create_dir_all(&directory)
            .map_err(|error| format!("{}: {error}", directory.display()))?;
        process.current_dir(&directory);
    }
    let mut child = process
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| format!("{command}: {error}"))?;
    let started = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if started.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "{command} did not finish within {} seconds.",
                        timeout.as_secs()
                    ));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(error) => return Err(format!("{command}: {error}")),
        }
    }
    // The child has exited, so both pipes reach end-of-file and the output can
    // be read without waiting on a process that would never answer.
    let output = child
        .wait_with_output()
        .map_err(|error| format!("{command}: {error}"))?;
    // A folder install is undone by npm but leaves the folder behind; that
    // folder exists only for this app, so the removal is finished here and the
    // probe can answer "not set up" instead of "not in the folder".
    if remove
        && output.status.success()
        && tool(id).is_some_and(|descriptor| descriptor.project_scoped)
    {
        let _ = std::fs::remove_dir_all(process::companion_directory(id));
    }
    Ok(CommandOutput {
        success: output.status.success(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

fn platform_name(platform: Platform) -> &'static str {
    match platform {
        Platform::MacOs => "macOS",
        Platform::Windows => "Windows",
        Platform::Linux => "Linux",
    }
}

/// Probes every catalog tool this platform supports.
pub fn statuses(platform: Platform) -> Vec<ToolStatus> {
    tools_for(platform).map(probe).collect()
}

/// Probes one tool by id.
pub fn status(id: &str) -> Option<ToolStatus> {
    let descriptor = tool(id)?;
    Some(probe(descriptor))
}

/// Probes one descriptor on the current platform.
pub fn probe(descriptor: &ToolDescriptor) -> ToolStatus {
    let directory = installed_directory(descriptor);
    probe_tool_in(
        descriptor,
        Platform::current(),
        &SystemCommandRunner::new(),
        directory.as_deref(),
    )
}

/// The folder a tool of this app's own is installed into, when it has one.
///
/// A project-scoped tool is found relative to this folder, so the probe must
/// run there: otherwise a successful one-click setup would still read as "not
/// installed", and the row would offer to install something already there.
fn installed_directory(descriptor: &ToolDescriptor) -> Option<std::path::PathBuf> {
    descriptor
        .project_scoped
        .then(|| process::companion_directory(descriptor.id))
}

/// What happened when a person asked to open a companion.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LaunchOutcome {
    pub launched: bool,
    pub detail: String,
}

/// Opens a companion tool's own window, after its probe answered.
///
/// A broken install reports why instead of flashing a window and dying.
pub fn launch(id: &str) -> Result<LaunchOutcome, String> {
    let descriptor = tool(id).ok_or_else(|| format!("unknown external tool: {id}"))?;
    let Some(program) = descriptor.gui_program else {
        return Err(format!("{} has no companion window.", descriptor.name));
    };
    let status = probe(descriptor);
    if status.state != ToolState::Ready {
        return Ok(LaunchOutcome {
            launched: false,
            detail: status.detail,
        });
    }

    let mut command = Command::new(program);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    match command.spawn() {
        Ok(child) => {
            // The child is the tool, not ours to wait for. The operating system
            // owns it from here.
            let pid = child.id();
            std::mem::forget(child);
            Ok(LaunchOutcome {
                launched: true,
                detail: format!("{} opened (process {pid}).", descriptor.name),
            })
        }
        Err(error) => Ok(LaunchOutcome {
            launched: false,
            detail: format!("{} could not be opened: {error}", descriptor.name),
        }),
    }
}

#[cfg(test)]
mod tests {
    /// A build recipe and the files it compiles travel together.
    ///
    /// The Rive helper needs `main.cpp` and two headers beside the recipe, and the
    /// first attempt staged only the recipe: `or tools setup rive` then ran
    /// `clang++ … main.cpp` in a folder that never received it, and the error named a
    /// path inside OR's own companion folder rather than anything the person could act
    /// on. A recipe that compiles is not a script that runs.
    #[test]
    fn a_build_recipe_is_shipped_with_the_files_it_compiles() {
        let descriptor = crate::tool("rive").expect("the rive entry exists");
        let job = descriptor.job.expect("rive runs a job");
        let recipe = job.script.expect("rive ships a recipe");
        assert_eq!(recipe.file, "build_rive_companion.sh");
        let names: Vec<&str> = job.sources.iter().map(|file| file.file).collect();
        assert_eq!(
            names,
            vec![
                "main.cpp",
                "surface.hpp",
                "surface.cpp",
                "surface_gl.cpp",
                "surface_metal.mm",
                "egl_context.hpp",
                "png_writer.hpp"
            ]
        );
        // The recipe names the TRANSLATION UNIT; the two headers are reachable because
        // `main.cpp` includes them, which is the pair of facts that has to agree. Assert
        // both, because a renamed header that nothing includes is a file staged for
        // nothing, and a renamed include that nothing stages is a compile error reported
        // after the whole build has run.
        for file in job.sources {
            assert!(!file.contents.is_empty(), "{} is empty", file.file);
        }
        let main = job
            .sources
            .iter()
            .find(|file| file.file == "main.cpp")
            .expect("main.cpp ships");
        assert!(
            recipe.contents.contains("main.cpp"),
            "the recipe compiles main.cpp by name"
        );
        // `main.cpp` includes the surface interface and the PNG writer; the two backends
        // are selected by `surface.cpp`, which includes neither by name.
        for header in ["surface.hpp", "png_writer.hpp"] {
            assert!(
                main.contents.contains(&format!("#include \"{header}\"")),
                "main.cpp includes {header}, which is why it has to be staged"
            );
        }
        // A platform whose backend was not staged fails at LINK time on a symbol nothing
        // defines, which is the same class of failure as `extra_objects` was: both
        // surfaces ship because both platforms are supported.
        assert!(
            names.contains(&"surface_metal.mm") && names.contains(&"surface_gl.cpp"),
            "both backends travel: a build that picked one would fail to link on the other"
        );
        // And it must not write the helper into a subfolder: the folder OR puts on PATH
        // is the one the recipe is staged into.
        assert!(
            recipe
                .contents
                .contains("OR_RIVE_OUT=\"${OR_RIVE_OUT:-$here}\""),
            "the default output is the script's own folder"
        );
    }

    /// Every other job ships no sources, and that is a fact worth pinning: a `render.js`
    /// that quietly grew a `sources` list would mean the setup step is now writing files
    /// the panel never mentions.
    #[test]
    fn a_script_that_needs_nothing_else_ships_no_sources() {
        for id in ["lottie", "gltf", "html"] {
            let descriptor = crate::tool(id).expect("the entry exists");
            let job = descriptor.job.expect("it runs a job");
            assert!(job.script.is_some(), "{id} ships a script");
            assert!(
                job.sources.is_empty(),
                "{id} is one self-contained file, so its setup stages one file"
            );
        }
    }

    /// The choices a caller makes travel as the program's own flags.
    #[test]
    fn a_choice_becomes_the_flag_the_program_names() {
        let choices = process::JobChoices {
            artboard: Some("Artboard 3".to_owned()),
            state_machine: Some("State Machine 1".to_owned()),
            animation: None,
        };
        assert_eq!(
            choices.arguments().expect("two choices are allowed"),
            vec![
                "--artboard",
                "Artboard 3",
                "--state-machine",
                "State Machine 1"
            ]
        );
        // Two ways to advance one artboard would fight; refusing is the only honest
        // answer, and a blank name is a caller's mistake rather than a choice.
        let both = process::JobChoices {
            state_machine: Some("a".to_owned()),
            animation: Some("b".to_owned()),
            ..Default::default()
        };
        assert!(both.arguments().is_err());
        let blank = process::JobChoices {
            artboard: Some("   ".to_owned()),
            ..Default::default()
        };
        assert!(blank.arguments().is_err());
        // No choice is a valid request: the program then draws what the file opens with.
        assert!(
            process::JobChoices::default()
                .arguments()
                .unwrap()
                .is_empty()
        );
    }

    /// Only a format that can hold more than one thing to draw describes itself.
    ///
    /// A `describe` command is the catalog saying "this program can be asked what the
    /// file holds". A renderer whose input is one picture — an HTML page, a glTF scene,
    /// a Lottie document — has nothing to answer, so it must NOT declare one: a panel
    /// that asked would get a JSON document of what, exactly?
    #[test]
    fn a_describe_command_is_declared_only_where_the_format_needs_it() {
        let rive = crate::tool("rive").expect("the rive entry exists");
        let describe = rive.describe.expect("rive describes its input");
        assert_eq!(describe.program, "rive-render");
        assert_eq!(describe.args, vec!["--describe", "{input}"]);
        for id in ["lottie", "gltf", "html"] {
            assert!(
                crate::tool(id)
                    .expect("the entry exists")
                    .describe
                    .is_none(),
                "{id} renders one thing, so it has nothing to describe"
            );
        }
    }

    /// The catalog's setup command must be runnable by the button that runs it.
    ///
    /// `or tools setup rive` executes the string in the entry. A shell one-liner with a
    /// semicolon in it — `A=x; export A bash y` — makes `bash y` a COMMAND whose name is
    /// the leftover word, so the setup silently does nothing and reports success. Every
    /// other command in the catalog is a single program and its arguments; this lane
    /// holds the compiled companion's to that shape.
    #[test]
    fn a_setup_command_is_one_program_with_arguments() {
        let descriptor = crate::tool("rive").expect("the rive entry exists");
        // Windows has no `bash` on PATH even with Git for Windows installed, so its
        // command must name the interpreter by path. Asserted separately because the
        // quoting is different and neither platform may borrow the other's form.
        let windows = descriptor
            .install_command(Platform::Windows)
            .expect("rive states a Windows setup command")
            .command;
        assert!(
            windows.contains("Git\\bin\\bash.exe"),
            "{windows} must name Git's bash: Windows keeps it off PATH"
        );
        assert!(
            windows.contains("build_rive_companion.sh"),
            "{windows} must run the staged recipe"
        );
        for platform in [Platform::Linux, Platform::MacOs] {
            let command = descriptor
                .install_command(platform)
                .expect("rive states a setup command")
                .command;
            assert!(
                !command.contains(';'),
                "{command} must not chain two commands: the setup runs ONE"
            );
            assert!(
                command.contains("bash build_rive_companion.sh"),
                "{command} must run the staged recipe"
            );
            assert!(
                command.contains("${RIVE_RUNTIME_SRC:-"),
                "{command} must let a person's own checkout win over the documented path"
            );
        }
    }

    use super::*;

    #[test]
    fn every_catalog_entry_answers_with_a_state() {
        let statuses = statuses(Platform::current());
        assert_eq!(
            statuses.len(),
            or_core::tools_for(Platform::current()).count()
        );
        for status in &statuses {
            assert!(!status.id.is_empty());
            assert!(!status.detail.is_empty());
            if status.state == ToolState::Ready {
                assert!(
                    status.version.is_some(),
                    "{} was ready without a version",
                    status.id
                );
            }
        }
    }

    #[test]
    fn an_unknown_tool_is_none_not_a_panic() {
        assert!(status("no-such-tool").is_none());
        assert!(launch("no-such-tool").is_err());
    }
}

#[cfg(test)]
mod run_tests {
    use super::*;

    #[test]
    fn an_unknown_id_is_rejected_without_spawning() {
        let error = run_tool("not-a-tool", &["--version".to_owned()], PROBE_TIMEOUT)
            .expect_err("unknown tools are rejected");
        assert!(error.contains("unknown companion tool"), "{error}");
    }

    /// The glTF renderer has no command line of its own, and its probe happens
    /// to be `npx --no-install three`. Falling back to the probe made
    /// `or tools run gltf model.gltf out/` run `npx model.gltf`, which is not
    /// what the person asked for and not what any message said.
    #[test]
    fn a_tool_with_no_command_line_refuses_instead_of_running_its_probe() {
        let Some(descriptor) = tool("gltf") else {
            return;
        };
        assert!(descriptor.run.is_none(), "glTF is the no-command-line tool");
        if probe(descriptor).state != ToolState::Ready {
            return;
        }
        let error = run_tool("gltf", &["model.gltf".to_owned()], PROBE_TIMEOUT)
            .expect_err("a tool with no command line cannot be run");
        assert!(error.contains("no command line to run"), "{error}");
    }
}

#[cfg(test)]
mod setup_tests {
    use super::*;

    #[test]
    fn an_npm_install_pairs_with_its_own_uninstall() {
        assert_eq!(
            removal_command("npm install -g three").as_deref(),
            Some("npm uninstall -g three")
        );
        assert_eq!(
            removal_command("npm i -g puppeteer-lottie").as_deref(),
            Some("npm uninstall -g puppeteer-lottie")
        );
        assert_eq!(removal_command("npm install puppeteer-lottie"), None);
        assert_eq!(removal_command("sudo apt install blender"), None);
        assert_eq!(removal_command(""), None);
    }

    #[test]
    fn a_catalog_tool_reports_the_setup_command_for_a_platform() {
        let command = setup_command("lottie", Platform::MacOs).expect("lottie has a setup command");
        assert!(command.contains("npm install"), "{command}");
        // The bundled tool still states the system command, for a machine
        // where the package is missing.
        let ffmpeg = setup_command("ffmpeg", Platform::Linux).expect("ffmpeg states one");
        assert!(ffmpeg.contains("ffmpeg"), "{ffmpeg}");
        assert!(setup_command("no-such-tool", Platform::Linux).is_err());
    }

    #[test]
    fn a_shell_command_runs_and_its_output_comes_back() {
        if Platform::current() == Platform::Windows {
            return;
        }
        let output = run_shell_for_test("echo setup-line; exit 4").expect("the shell answered");
        assert!(!output.success);
        assert!(output.stdout.contains("setup-line"), "{output:?}");
    }

    /// `run_setup` reads a catalog command, so this helper exercises only the
    /// shell half with an arbitrary string.
    fn run_shell_for_test(command: &str) -> Result<CommandOutput, String> {
        let output = std::process::Command::new("/bin/sh")
            .arg("-lc")
            .arg(command)
            .output()
            .map_err(|error| error.to_string())?;
        Ok(CommandOutput {
            success: output.status.success(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }

    #[test]
    fn a_flatpak_setup_command_names_the_tool_the_sandbox_lacks() {
        // Inside a Flatpak only the GNOME runtime is on PATH: node, pip, git
        // and apt are missing, so each of those setup commands reports the tool
        // by name instead of letting the shell print `npm: not found`.
        let nothing = |_name: &str| false;
        assert_eq!(
            missing_sandbox_tool("npm install --prefix \"/x\" three", nothing).as_deref(),
            Some("Node.js (node/npm)")
        );
        assert_eq!(
            missing_sandbox_tool("python3 -m pip install manim", nothing).as_deref(),
            Some("pip")
        );
        assert_eq!(
            missing_sandbox_tool("sudo apt-get install blender", nothing).as_deref(),
            Some("apt")
        );
        assert_eq!(
            missing_sandbox_tool(
                "RIVE_RUNTIME_SRC=\"$HOME/rive-runtime\" bash build_rive_companion.sh",
                nothing
            )
            .as_deref(),
            None,
            "bash is in the runtime"
        );
        // A tool that IS in the sandbox is not refused: ffmpeg/curl/tar/bash
        // commands can run inside it.
        let runtime = |name: &str| matches!(name, "ffmpeg" | "curl" | "tar" | "bash");
        assert_eq!(missing_sandbox_tool("ffmpeg -version", runtime), None);
        assert_eq!(
            missing_sandbox_tool("ffmpeg -version", nothing).as_deref(),
            Some("ffmpeg")
        );
    }

    #[test]
    fn sandbox_setup_refusal_is_silent_outside_a_sandbox() {
        // This test host is not a Flatpak, so the refusal must not fire —
        // ordinary .deb/developer machines keep their existing behaviour.
        assert_eq!(sandbox_setup_refusal("npm install three"), None);
    }
}
