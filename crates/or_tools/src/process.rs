//! A companion tool's background run: one record, one log, and the commands a
//! person or an agent uses to start, read and stop it.
//!
//! The app's panel and `or tools start|status|stop` share this module, so the
//! process a button started is the process a command reads. Nothing here
//! installs a tool or touches a project: it runs a catalog program inside a
//! folder OR owns, writes down which process it is, and can stop it again.
//!
//! A run is a wrapper script, not the program alone. The wrapper writes the
//! exit code into the log when the program leaves, which is how a process that
//! ended while OR was not watching is still reported honestly instead of
//! looking alive forever.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use or_core::{CommandSpec, JobOutput, Platform, ToolDescriptor, ToolJob, ToolState, tool};
use serde::{Deserialize, Serialize};

use crate::probe;

/// Overrides the folder OR keeps companion files in, so a test — or a machine
/// that keeps its state elsewhere — does not write into the home directory.
pub const COMPANION_ROOT_ENV: &str = "OR_COMPANION_ROOT";

/// The marker a finished run's log ends with.
///
/// The wrapper writes it, never the program: a process killed outright leaves
/// no marker, and the record then says so rather than pretending the run
/// succeeded.
pub const EXIT_MARKER: &str = "OR_EXIT=";
/// Set in the wrapper so a folder-installed renderer resolves its packages from
/// the folder OR installed them into, not from the person's PATH.
pub const COMPANION_DIR_ENV: &str = "OR_COMPANION_DIR";

/// How long a stop waits for the wrapper to report before it answers anyway.
const STOP_WAIT: Duration = Duration::from_secs(5);

/// How long a stop lets the wrapper write the exit code it just saw.
const STOP_REPORT_WAIT: Duration = Duration::from_secs(2);

/// The folder OR owns for companion files.
///
/// It is deliberately not the app's platform support directory: the CLI, an
/// agent and the app must agree on one path without either of them knowing a
/// bundle identifier. `~/.or/companions` is that path on every platform.
pub fn companion_root() -> PathBuf {
    if let Some(root) = std::env::var_os(COMPANION_ROOT_ENV)
        && !root.is_empty()
    {
        return PathBuf::from(root);
    }
    home_directory().join(".or").join("companions")
}

fn home_directory() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

/// The folder one companion owns: its install, its log, and its output.
pub fn companion_directory(id: &str) -> PathBuf {
    companion_root().join(id)
}

fn platform() -> Platform {
    Platform::current()
}

/// What a running companion is, as the app and the CLI both read it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompanionRun {
    pub id: String,
    pub running: bool,
    pub pid: u32,
    /// The command a person would type to repeat this run.
    pub command: String,
    /// The file the job wrote, when the job names one.
    pub output: Option<String>,
    pub log: String,
    pub elapsed_seconds: u64,
    pub exit_code: Option<i32>,
    /// The last line the tool printed, so the panel shows progress, not a spinner.
    pub last_line: String,
    /// One sentence a person reads: running, finished, or ended without a word.
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct CompanionRecord {
    id: String,
    pid: u32,
    command: String,
    log: String,
    output: Option<String>,
    started_at_ms: u64,
    /// When the wrapper left, so a finished run reports a fixed duration
    /// instead of one that keeps growing while it sits on screen.
    #[serde(default)]
    ended_at_ms: Option<u64>,
    /// True when OR ended the run because someone asked it to. A program asked
    /// to leave returns a signal number, and that number must not read as a
    /// failure the tool chose.
    #[serde(default)]
    stopped: bool,
}

/// Starts a catalog tool in the background and records the process.
///
/// With no arguments the tool's own job runs — a fixed command with a fresh
/// output file — so a button needs no command line. With arguments, they are
/// passed to the tool's own command line untouched, never through a shell.
pub fn start(id: &str, arguments: &[String]) -> Result<CompanionRun, String> {
    start_in(&companion_root(), id, arguments)
}

/// The same start, in a stated folder. The app has already resolved the folder
/// it shows, and a test states its own.
pub fn start_in(root: &Path, id: &str, arguments: &[String]) -> Result<CompanionRun, String> {
    // A tool that declares a job is started as that job, so the tokens in its
    // arguments are filled and its script is staged. Only a tool without one
    // falls through to "run the program with these arguments".
    if arguments.is_empty()
        && let Some(descriptor) = tool(id)
        && descriptor.job.is_some()
    {
        return start_job_in(root, id, None);
    }
    let descriptor = startable(root, id)?;
    let (spec, extra, output) = match (arguments.is_empty(), descriptor.job) {
        (true, Some(job)) => {
            let output = output_path(root, id, job.extension, now_ms());
            (
                CommandSpec::new(job.program, job.args),
                vec![output.display().to_string()],
                Some(output),
            )
        }
        (true, None) => {
            let spec = descriptor.run.ok_or_else(|| {
                format!(
                    "{} has no job to start; pass the command line to run after --.",
                    descriptor.name
                )
            })?;
            (spec, Vec::new(), None)
        }
        (false, _) => {
            let spec = descriptor
                .run
                .ok_or_else(|| format!("{} cannot be launched from OR.", descriptor.name))?;
            (spec, arguments.to_vec(), None)
        }
    };

    let mut argv: Vec<String> = spec
        .args
        .iter()
        .map(|argument| (*argument).to_owned())
        .collect();
    argv.extend(extra);
    let steps = vec![JobStep {
        program: spec.program.to_owned(),
        argv,
    }];
    launch(root, descriptor, &steps, output, None)
}

/// Start the tool's own job — the one its button names — rather than a command
/// line somebody typed.
///
/// `input` is the file a person picked when the job declares one; a job that
/// declares none ignores it. The file is used as given, so the person keeps
/// ownership of where the animation lives.
pub fn start_job(id: &str, input: Option<&Path>) -> Result<CompanionRun, String> {
    start_job_in(&companion_root(), id, input)
}

/// What a job should be told beyond the file it renders.
///
/// A format that holds several things to draw needs the person to say which. These are
/// the choices the CATALOG's program accepts: the helper named them, and this struct is
/// how a caller passes them through without the app building a command line.
#[derive(Clone, Debug, Default)]
pub struct JobChoices {
    /// Which artboard to draw, when the file holds more than one.
    pub artboard: Option<String>,
    /// Which state machine to run, when the artboard has one.
    pub state_machine: Option<String>,
    /// Which animation to play, when playing one is what was asked for.
    pub animation: Option<String>,
}

impl JobChoices {
    /// Whether the caller chose anything at all.
    pub fn is_empty(&self) -> bool {
        self.artboard.is_none() && self.state_machine.is_none() && self.animation.is_none()
    }

    /// The arguments these choices add, in the helper's own spelling.
    ///
    /// A state machine and an animation together are REFUSED by the helper, so they are
    /// refused here too: two ways to advance one artboard would fight, and a silent
    /// choice between them is worse than a sentence.
    pub fn arguments(&self) -> Result<Vec<String>, String> {
        if self.state_machine.is_some() && self.animation.is_some() {
            return Err(
                "a render can drive a state machine or play an animation, not both.".to_owned(),
            );
        }
        let mut arguments = Vec::new();
        for (flag, value) in [
            ("--artboard", &self.artboard),
            ("--state-machine", &self.state_machine),
            ("--animation", &self.animation),
        ] {
            if let Some(value) = value {
                let trimmed = value.trim();
                if trimmed.is_empty() {
                    return Err(format!("{flag} needs a name."));
                }
                arguments.push(flag.to_owned());
                arguments.push(trimmed.to_owned());
            }
        }
        Ok(arguments)
    }
}

/// The same job, in a stated folder.
pub fn start_job_in(root: &Path, id: &str, input: Option<&Path>) -> Result<CompanionRun, String> {
    start_job_with_choices_in(root, id, input, &JobChoices::default())
}

/// A job with the choices a file's contents made necessary.
pub fn start_job_with_choices_in(
    root: &Path,
    id: &str,
    input: Option<&Path>,
    choices: &JobChoices,
) -> Result<CompanionRun, String> {
    // A tool whose program has no such flag would silently ignore it — the run's command
    // is what a person repeats, and a flag the program never reads is a promise the
    // command line does not keep. So the choice is refused HERE, by name, before anything
    // starts. `describe` is the declaration: a tool that cannot describe its file has
    // nothing to choose between.
    if !choices.is_empty() {
        // The CATALOG, not the probe: whether a tool can choose is a fact about the
        // program's interface, and it is knowable before the program is installed.
        let descriptor = crate::tool(id).ok_or_else(|| format!("unknown companion tool: {id}"))?;
        if descriptor.describe.is_none() {
            return Err(format!(
                "{} has nothing to choose between: it draws the file it is given, \
                 so --artboard/--state-machine/--animation do not apply to it.",
                descriptor.name
            ));
        }
    }
    let extra = choices.arguments()?;
    start_job_core(root, id, input, &extra)
}

/// A job started with the default choices, in the default folder.
pub fn start_job_with_choices(
    id: &str,
    input: Option<&Path>,
    choices: &JobChoices,
) -> Result<CompanionRun, String> {
    start_job_with_choices_in(&companion_root(), id, input, choices)
}

fn start_job_core(
    root: &Path,
    id: &str,
    input: Option<&Path>,
    extra: &[String],
) -> Result<CompanionRun, String> {
    let descriptor = startable(root, id)?;
    let job = descriptor.job.ok_or_else(|| {
        format!(
            "{} has no job to start; pass the command line to run after --.",
            descriptor.name
        )
    })?;
    if let Some(request) = job.input
        && input.is_none()
    {
        // Naming what is missing and what to do next, because this is the one
        // moment a button cannot finish on its own.
        return Err(format!(
            "{} needs a {} file before it can start. Choose one, then start it again.",
            descriptor.name, request.label
        ));
    }

    let input = job_input(input)?;
    let input = input.as_deref();

    let directory = root.join(id);
    fs::create_dir_all(directory.join("out"))
        .map_err(|error| format!("{}: {error}", directory.display()))?;
    let staged = stage_script(&directory, job.script)?;
    let started_at_ms = now_ms();
    let output = output_path(root, id, job.extension, started_at_ms);
    // A job that writes a sequence names the folder it writes into, and the
    // stitch command it runs afterwards turns that sequence into the one file
    // the run promises.
    let frames = match job.output {
        JobOutput::Folder => Some(frames_path(root, id, started_at_ms)),
        JobOutput::File => None,
    };
    let mut steps = vec![JobStep {
        program: job.program.to_owned(),
        argv: job_argv(
            &job,
            staged.as_deref(),
            input,
            Some(&output),
            frames.as_deref(),
            extra,
        )?,
    }];
    if let Some(stitch) = job.stitch {
        steps.push(JobStep {
            program: stitch.program.to_owned(),
            argv: expand_arguments(stitch.args, None, None, Some(&output), frames.as_deref())?,
        });
    }
    launch(root, descriptor, &steps, Some(output), frames)
}

/// The person's file, as an ABSOLUTE path for an argument vector.
///
/// The job runs with the companion folder as its working directory (`launch` sets
/// `current_dir`), so a relative path passed through unchanged is resolved there. A
/// person who typed `--input scripts/render/x.html` from the repository root had the
/// renderer answer `ERR_FILE_NOT_FOUND` for a file that was right where they said.
///
/// `std::path::absolute` rather than `canonicalize`: it does not require the file to
/// exist — a missing file is still reported by the program the person actually ran,
/// which is a better sentence than a path error from here — and it does not resolve
/// symlinks, which would make the record name a different path from the one chosen.
fn job_input(input: Option<&Path>) -> Result<Option<PathBuf>, String> {
    match input {
        Some(path) => std::path::absolute(path)
            .map(Some)
            .map_err(|error| format!("{}: {error}", path.display())),
        None => Ok(None),
    }
}

/// What the file a job would render actually holds.
///
/// A format that can carry several artboards, and on each both an animation and a state
/// machine, cannot be rendered "as the default" without choosing one of several answers
/// on the person's behalf. Where the catalog names a `describe` command, this asks it;
/// a tool without one answers `None`, which is the honest answer for a format that holds
/// exactly one thing.
///
/// The output is passed through as the JSON the program printed, so a panel does not
/// need a second definition of "what a Rive file is" — and a program that answers with
/// something else is reported rather than half-parsed here.
pub fn describe_input(id: &str, input: &Path) -> Result<Option<String>, String> {
    let descriptor = tool(id).ok_or_else(|| format!("unknown companion tool: {id}"))?;
    let Some(command) = descriptor.describe else {
        return Ok(None);
    };
    let status = probe(descriptor);
    if status.state != ToolState::Ready {
        return Err(format!(
            "{} is not ready: {}",
            descriptor.name, status.detail
        ));
    }
    let input =
        std::path::absolute(input).map_err(|error| format!("{}: {error}", input.display()))?;
    let directory = companion_directory(id);
    let runner = crate::SystemCommandRunner::new();
    let mut args: Vec<&str> = Vec::with_capacity(command.args.len());
    let placeholder = input.display().to_string();
    for argument in command.args {
        args.push(if *argument == "{input}" {
            placeholder.as_str()
        } else {
            argument
        });
    }
    // The trait has to be in scope for ; the runner itself is the product's one
    // implementation, so nothing here invents a second way to start a program.
    use or_core::CommandRunner as _;
    let output = runner.run_in(command.program, &args, Some(&directory))?;
    if !output.success {
        let text = if output.stderr.trim().is_empty() {
            output.stdout
        } else {
            output.stderr
        };
        return Err(text.trim().to_owned());
    }
    let text = output.stdout.trim().to_owned();
    // A program that answers with nothing has not described the file; saying "empty" is
    // better than handing a panel a blank document to render as though it were a shape.
    if text.is_empty() {
        return Err(format!(
            "{} described the file with nothing",
            descriptor.name
        ));
    }
    Ok(Some(text))
}

/// The descriptor, if this tool can be started right now. Both start paths ask
/// the same question, so neither can drift from the other's answer.
fn startable(root: &Path, id: &str) -> Result<&'static ToolDescriptor, String> {
    let descriptor = tool(id).ok_or_else(|| format!("unknown companion tool: {id}"))?;
    let status = probe(descriptor);
    if status.state != ToolState::Ready {
        return Err(format!(
            "{} is not ready: {}",
            descriptor.name, status.detail
        ));
    }
    if let Some(run) = status_in(root, id)?
        && run.running
    {
        return Err(format!(
            "{} is already running as process {}.",
            descriptor.name, run.pid
        ));
    }
    Ok(descriptor)
}

/// Where this run writes: one file per run, named with the start time so two
/// runs can never overwrite each other's output.
fn output_path(root: &Path, id: &str, extension: &str, started_at_ms: u64) -> PathBuf {
    root.join(id)
        .join("out")
        .join(format!("{id}-{started_at_ms}.{extension}"))
}

/// One command in a run: a program and the arguments it was given. A job is one
/// of these, or two when a folder of frames needs a second command to become the
/// clip the run promised.
struct JobStep {
    program: String,
    argv: Vec<String>,
}

/// The folder a sequence job writes its frames into, named by the same start
/// time as the file the stitch step produces, so the two cannot disagree.
fn frames_path(root: &Path, id: &str, started_at_ms: u64) -> PathBuf {
    root.join(id)
        .join("out")
        .join(format!("{id}-{started_at_ms}"))
}

/// Write the job's script into the companion folder, so `node` runs the file the
/// app shipped rather than a copy someone has to place by hand.
fn stage_script(
    directory: &Path,
    script: Option<or_core::ToolScript>,
) -> Result<Option<PathBuf>, String> {
    let Some(script) = script else {
        return Ok(None);
    };
    let path = directory.join(script.file);
    let current = fs::read_to_string(&path).ok();
    if current.as_deref() != Some(script.contents) {
        fs::write(&path, script.contents)
            .map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(Some(path))
}

/// Replace `{input}`, `{output}` and `{script}` in the job's fixed arguments.
///
/// The tokens exist so the catalog can say where each argument comes from
/// without building a shell string; a token that was left unreplaced is an
/// error, not a literal passed to the tool.
/// The argument vector a job runs with: tokens filled, then the output path.
///
/// A job that names no `{output}` token takes its output as the last argument,
/// which is how ffmpeg, every encoder and most CLIs read it. Leaving it out ran
/// the command and wrote nothing: `ffmpeg … -pix_fmt yuv420p` answered "At least
/// one output file must be specified" and exited 1.
/// The whole first step: the catalog's arguments, then what the caller chose.
///
/// One function so the append cannot be forgotten by a caller and can be read by a lane:
/// the choices refine what the job draws, so they go AFTER the catalog's own arguments —
/// a program that reads its positionals in order must see the file and the frames folder
/// first.
fn job_argv(
    job: &ToolJob,
    script: Option<&Path>,
    input: Option<&Path>,
    output: Option<&Path>,
    frames: Option<&Path>,
    extra: &[String],
) -> Result<Vec<String>, String> {
    let mut argv = job_arguments(job, script, input, output, frames)?;
    argv.extend(extra.iter().cloned());
    Ok(argv)
}

fn job_arguments(
    job: &ToolJob,
    script: Option<&Path>,
    input: Option<&Path>,
    output: Option<&Path>,
    frames: Option<&Path>,
) -> Result<Vec<String>, String> {
    let mut argv = expand_arguments(job.args, script, input, output, frames)?;
    // A folder job names the folder it writes into; the file is the stitch
    // step's argument, so appending it here would hand the renderer a clip to
    // write into.
    if job.output == JobOutput::File
        && !job
            .args
            .iter()
            .any(|argument| argument.contains("{output}"))
        && let Some(output) = output
    {
        argv.push(output.display().to_string());
    }
    Ok(argv)
}

fn expand_arguments(
    args: &[&str],
    script: Option<&Path>,
    input: Option<&Path>,
    output: Option<&Path>,
    frames: Option<&Path>,
) -> Result<Vec<String>, String> {
    let script = script.map(|path| path.display().to_string());
    let input = input.map(|path| path.display().to_string());
    let output = output.map(|path| path.display().to_string());
    let frames = frames.map(|path| path.display().to_string());
    args.iter()
        .map(|argument| {
            let mut argument = (*argument).to_owned();
            for (token, value) in [
                ("{script}", script.as_deref()),
                ("{input}", input.as_deref()),
                ("{output}", output.as_deref()),
                ("{frames}", frames.as_deref()),
            ] {
                if !argument.contains(token) {
                    continue;
                }
                let Some(value) = value else {
                    return Err(format!("this job needs {token} but nothing filled it"));
                };
                argument = argument.replace(token, value);
            }
            Ok(argument)
        })
        .collect()
}

/// Write the log header and wrapper, spawn the run detached, and record it.
/// Every start path ends here, so the record, the wrapper and the reaper are the
/// same ones whether a button or the CLI asked.
fn launch(
    root: &Path,
    descriptor: &ToolDescriptor,
    steps: &[JobStep],
    output: Option<PathBuf>,
    cleanup: Option<PathBuf>,
) -> Result<CompanionRun, String> {
    let id = descriptor.id;
    let directory = root.join(id);
    let started_at_ms = now_ms();
    fs::create_dir_all(directory.join("out"))
        .map_err(|error| format!("{}: {error}", directory.display()))?;
    let command = steps
        .iter()
        .map(|step| display_line(&step.program, &step.argv))
        .collect::<Vec<_>>()
        .join("\n# then ");
    let log = directory.join("run.log");
    let script = directory.join(match platform() {
        Platform::Windows => "run.cmd",
        _ => "run.sh",
    });
    fs::write(
        &log,
        format!("$ {command}\n# started by OR in {}\n", directory.display()),
    )
    .map_err(|error| format!("{}: {error}", log.display()))?;
    // A folder-installed renderer resolves its packages from this folder, so the
    // wrapper states it rather than relying on the person's PATH.
    let mut env: Vec<(&str, String)> = Vec::new();
    if descriptor.project_scoped {
        env.push((COMPANION_DIR_ENV, directory.display().to_string()));
    }
    fs::write(
        &script,
        script_body(
            &directory,
            steps,
            &log,
            platform(),
            &env,
            cleanup.as_deref(),
        )?,
    )
    .map_err(|error| format!("{}: {error}", script.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&script, fs::Permissions::from_mode(0o755));
    }

    let mut process = match platform() {
        Platform::Windows => {
            let mut process = Command::new("cmd.exe");
            process.arg("/C").arg(&script);
            // A companion outlives the `or` that started it: the CLI exits at once and the
            // app keeps its own event loop, which is exactly why the run is written to a
            // record and reaped by a thread. On Windows that promise was not kept — the
            // child inherited the launcher's console, so when the launcher went away
            // Windows sent CTRL_CLOSE_EVENT to everything attached to it, and a renderer
            // holding a GPU context died at frame one or two with no exit code at all.
            //
            // DETACHED_PROCESS gives the child no console to lose. CREATE_NEW_PROCESS_GROUP
            // stops it receiving the launcher's CTRL_C_EVENT, so a stray interrupt in the
            // terminal cannot reach a job somebody asked for.
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                // CREATE_NO_WINDOW, NOT DETACHED_PROCESS, and the difference is a whole
                // feature: a detached child has no standard handles, so cmd.exe cannot
                // redirect the run's own output and EVERY log held only its header —
                // measured on this host with the same script and the same binary,
                // `"ffmpeg" "-version" >> run.log`: detached wrote 18 bytes, a plain
                // process 2 283, and CREATE_NO_WINDOW 2 295.
                //
                // CREATE_NO_WINDOW still answers what DETACHED_PROCESS was for: the child
                // gets a console of its OWN with no window, so the launcher's console
                // closing cannot reach it with CTRL_CLOSE_EVENT. CREATE_NEW_PROCESS_GROUP
                // still keeps a stray CTRL_C_EVENT from the terminal away from a job
                // somebody asked for.
                const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
                process.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
            }
            process
        }
        _ => {
            let mut process = Command::new("/bin/sh");
            process.arg(&script);
            process
        }
    };
    let child = process
        .current_dir(&directory)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("{command}: {error}"))?;
    let pid = child.id();
    // The process belongs to whoever asked for it, not to this call: the app
    // keeps running its own event loop, and the CLI may exit immediately. The
    // reaper only stops this process from collecting an unreaped child.
    let reaper_directory = directory.clone();
    std::thread::spawn(move || {
        let mut child = child;
        let _ = child.wait();
        let _ = mark_end(&reaper_directory, pid, false);
    });

    let record = CompanionRecord {
        id: id.to_owned(),
        pid,
        command,
        log: log.display().to_string(),
        output: output.map(|path| path.display().to_string()),
        started_at_ms,
        ended_at_ms: None,
        stopped: false,
    };
    write_record(&directory, &record)?;
    Ok(describe(record))
}

/// What one companion's last run is doing, when it has ever run here.
pub fn status(id: &str) -> Result<Option<CompanionRun>, String> {
    status_in(&companion_root(), id)
}

/// The same read, in a stated folder.
pub fn status_in(root: &Path, id: &str) -> Result<Option<CompanionRun>, String> {
    let Some(record) = read_record(&root.join(id))? else {
        return Ok(None);
    };
    Ok(Some(describe(record)))
}

/// Every companion that has a recorded run on this machine.
pub fn runs(root: &Path) -> Vec<CompanionRun> {
    or_core::TOOLS
        .iter()
        .filter_map(|descriptor| status_in(root, descriptor.id).ok().flatten())
        .collect()
}

/// Stops the recorded run and answers with what it became.
pub fn stop(id: &str) -> Result<CompanionRun, String> {
    stop_in(&companion_root(), id)
}

/// The same stop, in a stated folder.
pub fn stop_in(root: &Path, id: &str) -> Result<CompanionRun, String> {
    let directory = root.join(id);
    let Some(record) = read_record(&directory)? else {
        return Err(format!("{id} has not run on this machine yet."));
    };
    let run = describe(record.clone());
    if !run.running {
        return Ok(run);
    }
    stop_children(record.pid)?;
    // The wrapper sees the program leave and writes its exit code, so a stop
    // gives it a moment to report before the wrapper itself is ended. Killing
    // both at once would produce a run with no exit code and no good reason.
    let reported = wait_until(STOP_REPORT_WAIT, || !is_alive(record.pid));
    if !reported {
        terminate(record.pid);
    }
    wait_until(STOP_WAIT, || !is_alive(record.pid));
    mark_end(&directory, record.pid, true)?;
    // Read back rather than describe the copy from before the stop: the end
    // time and the "stopped on request" flag are what the sentence reports.
    let record = read_record(&directory)?.unwrap_or(record);
    Ok(describe(record))
}

/// Waits by condition, never by a fixed sleep.
fn wait_until(limit: Duration, condition: impl Fn() -> bool) -> bool {
    let started = Instant::now();
    while started.elapsed() < limit {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    condition()
}

/// Records that a run ended, keeping the first end time that was written.
///
/// Both the reaper (a run that finished by itself) and a stop call come here,
/// and either can be first. The first end time wins; the "stopped on request"
/// flag is only ever raised, never cleared, so a run ended on purpose says so
/// even when the reaper got there a millisecond earlier.
fn mark_end(directory: &Path, pid: u32, stopped: bool) -> Result<(), String> {
    let Some(mut record) = read_record(directory)? else {
        return Ok(());
    };
    if record.pid != pid {
        // Another run has started since; this one's end is not its business.
        return Ok(());
    }
    if record.ended_at_ms.is_none() {
        record.ended_at_ms = Some(now_ms());
    }
    if stopped {
        record.stopped = true;
    }
    write_record(directory, &record)
}

/// Reads one run and turns the record into the sentence a person reads.
fn describe(record: CompanionRecord) -> CompanionRun {
    let running = is_alive(record.pid);
    let log_text = fs::read_to_string(&record.log).unwrap_or_default();
    let exit_code = if running {
        None
    } else {
        exit_code_from(&log_text)
    };
    let ended_at_ms = if running {
        now_ms()
    } else {
        // A finished run keeps the duration it had when it ended.
        record.ended_at_ms.unwrap_or_else(now_ms)
    };
    let elapsed_seconds = ended_at_ms.saturating_sub(record.started_at_ms) / 1000;
    let last_line = log_text
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#') && !line.starts_with(EXIT_MARKER))
        .unwrap_or("")
        .to_owned();
    let detail = if running {
        format!("Running for {elapsed_seconds}s as process {}.", record.pid)
    } else {
        match (record.stopped, exit_code) {
            // A run OR ended on request is not a failure: the signal number a
            // program returns when asked to leave would otherwise read as one.
            (true, _) => format!("Stopped after {elapsed_seconds}s."),
            (false, Some(0)) => format!("Finished successfully after {elapsed_seconds}s."),
            (false, Some(code)) => {
                format!("Failed with exit code {code} after {elapsed_seconds}s.")
            }
            (false, None) => format!(
                "Ended after {elapsed_seconds}s without reporting an exit code; the process was killed."
            ),
        }
    };
    CompanionRun {
        id: record.id,
        running,
        pid: record.pid,
        command: record.command,
        output: record.output,
        log: record.log,
        elapsed_seconds,
        exit_code,
        last_line,
        detail,
    }
}

fn exit_code_from(log_text: &str) -> Option<i32> {
    log_text
        .lines()
        .rev()
        .find_map(|line| line.trim().strip_prefix(EXIT_MARKER))
        .and_then(|code| code.trim().parse().ok())
}

fn record_path(directory: &Path) -> PathBuf {
    directory.join("process.json")
}

fn write_record(directory: &Path, record: &CompanionRecord) -> Result<(), String> {
    let path = record_path(directory);
    let text = serde_json::to_string_pretty(record).map_err(|error| error.to_string())?;
    fs::write(&path, text).map_err(|error| format!("{}: {error}", path.display()))
}

fn read_record(directory: &Path) -> Result<Option<CompanionRecord>, String> {
    let path = record_path(directory);
    match fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text)
            .map(Some)
            .map_err(|error| format!("{}: {error}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

/// True while the recorded process exists.
///
/// `kill -0` asks the kernel without touching the process; Windows has no such
/// call reachable without a library, so it asks `tasklist` instead.
fn is_alive(pid: u32) -> bool {
    match platform() {
        Platform::Windows => Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .stdin(Stdio::null())
            .output()
            .map(|output| String::from_utf8_lossy(&output.stdout).contains(&pid.to_string()))
            .unwrap_or(false),
        _ => Command::new("kill")
            .arg("-0")
            .arg(pid.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false),
    }
}

/// Stops the program the wrapper started, leaving the wrapper to report.
///
/// The wrapper is a shell that waits on the program, so stopping the shell
/// first would leave the render running with nothing left to report to.
fn stop_children(pid: u32) -> Result<(), String> {
    if platform() == Platform::Windows {
        Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|error| format!("taskkill {pid}: {error}"))?;
        return Ok(());
    }
    if let Ok(children) = Command::new("pgrep")
        .args(["-P", &pid.to_string()])
        .output()
    {
        for child in String::from_utf8_lossy(&children.stdout).split_whitespace() {
            let _ = Command::new("kill")
                .arg("-TERM")
                .arg(child)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
    Ok(())
}

/// Ends the wrapper itself, for a run that ignored the first stop.
fn terminate(pid: u32) {
    let _ = Command::new("kill")
        .arg("-TERM")
        .arg(pid.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// The wrapper that makes an exit code survive the process.
///
/// It also redirects the tool's own output into the log, so the panel reads a
/// file instead of holding a pipe that a long render would fill.
/// `cleanup` is the frames folder a sequence job leaves behind: the run removes
/// it only when the whole chain succeeded, so a failed stitch keeps its frames
/// for the person to look at.
fn script_body(
    directory: &Path,
    steps: &[JobStep],
    log: &Path,
    platform: Platform,
    env: &[(&str, String)],
    cleanup: Option<&Path>,
) -> Result<String, String> {
    let mut body = match platform {
        Platform::Windows => String::from("@echo off\r\n"),
        _ => String::from("#!/bin/sh\n"),
    };
    body.push_str(match platform {
        Platform::Windows => "rem Written by OR for one run; `or tools stop` ends it.\r\n",
        _ => "# Written by OR for one run; `or tools stop` ends it.\n",
    });
    let cd = match platform {
        Platform::Windows => format!("cd /D \"{}\"\r\n", directory.display()),
        _ => format!("cd {} || exit 1\n", quote(&directory.display().to_string())),
    };
    body.push_str(&cd);
    for (name, value) in env {
        let assignment = match platform {
            Platform::Windows => format!("set {name}={value}\r\n"),
            _ => format!("export {name}={}\n", quote(value)),
        };
        body.push_str(&assignment);
        // A COMPILED companion lives in this folder, and changing into it does not
        // make it findable: `./rive-render` works, a bare `rive-render` does not. The
        // catalog names programs the way a person would type them, so the folder the
        // program was installed into has to be on the path — for the run, and only
        // for the run.
        if *name == COMPANION_DIR_ENV {
            let prepend = match platform {
                Platform::Windows => {
                    format!("set PATH={value};%PATH%\r\n", value = directory.display())
                }
                _ => format!(
                    "PATH={}:\"$PATH\"\nexport PATH\n",
                    quote(&directory.display().to_string())
                ),
            };
            body.push_str(&prepend);
        }
    }
    // The steps are one command line joined by `&&`, so a failed renderer stops
    // before the stitch runs, and the exit code that survives is the first
    // failure's rather than the last command's.
    let lines: Vec<String> = steps
        .iter()
        .map(|step| match platform {
            Platform::Windows => batch_line(&step.program, &step.argv, log),
            _ => Ok(format!(
                "{} {} 2>&1",
                quote(&step.program),
                step.argv
                    .iter()
                    .map(|argument| quote(argument))
                    .chain(std::iter::once(format!(
                        ">> {}",
                        quote(&log.display().to_string())
                    )))
                    .collect::<Vec<_>>()
                    .join(" ")
            )),
        })
        .collect::<Result<Vec<_>, String>>()?;
    let log_path = log.display().to_string();
    // The status is captured in a variable before the marker is written: the
    // write itself would otherwise become the command whose status is read.
    match platform {
        Platform::Windows => {
            body.push_str(&format!("{}\r\n", lines.join(" && ")));
            body.push_str("set OR_RUN_EXIT=%ERRORLEVEL%\r\n");
            body.push_str(&format!(
                "echo {EXIT_MARKER}%OR_RUN_EXIT% >> \"{log_path}\"\r\n"
            ));
            if let Some(cleanup) = cleanup {
                body.push_str(&format!(
                    "if %OR_RUN_EXIT%==0 rmdir /s /q \"{}\"\r\n",
                    cleanup.display()
                ));
            }
        }
        _ => {
            body.push_str(&format!("{}\n", lines.join(" && ")));
            body.push_str("OR_RUN_EXIT=$?\n");
            body.push_str(&format!(
                "printf '{EXIT_MARKER}%s\\n' \"$OR_RUN_EXIT\" >> {}\n",
                quote(&log_path)
            ));
            if let Some(cleanup) = cleanup {
                body.push_str(&format!(
                    "if [ \"$OR_RUN_EXIT\" -eq 0 ]; then rm -rf {}; fi\n",
                    quote(&cleanup.display().to_string())
                ));
            }
        }
    }
    Ok(body)
}

/// One line for a POSIX shell, with every argument quoted so a path keeps its
/// spaces and a stray `$` stays a character.
fn quote(text: &str) -> String {
    if !text.is_empty()
        && text.chars().all(|character| {
            character.is_ascii_alphanumeric()
                || matches!(character, '-' | '_' | '.' | '/' | ':' | '=')
        })
    {
        return text.to_owned();
    }
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// One line for `cmd.exe`.
///
/// A quote inside an argument cannot be escaped reliably in a batch file and a
/// `%` would be expanded, so both are refused rather than passed on wrong: a
/// path with either is reported to the person instead of running the wrong
/// command.
fn batch_line(program: &str, args: &[String], log: &Path) -> Result<String, String> {
    let mut parts = vec![batch_argument(program)?];
    for argument in args {
        parts.push(batch_argument(argument)?);
    }
    parts.push(format!(">> \"{}\" 2>&1", log.display()));
    // No newline: the caller joins several steps on one line with `&&`.
    Ok(parts.join(" "))
}

/// One argument inside a batch file.
///
/// A literal `%` has to be written `%%` here or the batch parser opens a
/// variable reference: ffmpeg's own image pattern (`frame-%04d.png`, which the
/// glTF stitch needs) is the argument that proved it. A quote is still refused,
/// because there is no way to quote a quote inside a batch argument.
fn batch_argument(text: &str) -> Result<String, String> {
    if text.contains('"') {
        return Err(format!(
            "{text}: a Windows command cannot take a quote in an argument; rename the file and try again."
        ));
    }
    Ok(format!("\"{}\"", text.replace('%', "%%")))
}

/// The command as a person would type it, for the record and the panel.
fn display_line(program: &str, args: &[String]) -> String {
    let mut text = program.to_owned();
    for argument in args {
        text.push(' ');
        text.push_str(&quote(argument));
    }
    text
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quoted_argument_keeps_its_spaces() {
        assert_eq!(quote("/tmp/a b/c.json"), "'/tmp/a b/c.json'");
        assert_eq!(quote("plain.mp4"), "plain.mp4");
        assert_eq!(quote("it's"), "'it'\\''s'");
    }

    #[test]
    fn a_windows_argument_writes_a_percent_twice() {
        // `%%` is how a batch file passes a literal percent, and ffmpeg's
        // `frame-%04d.png` is the argument that needs it.
        assert_eq!(batch_argument("100%.mp4").unwrap(), "\"100%%.mp4\"");
        assert_eq!(
            batch_argument("frame-%04d.png").unwrap(),
            "\"frame-%%04d.png\""
        );
        assert_eq!(batch_argument("plain.mp4").unwrap(), "\"plain.mp4\"");
        let error = batch_argument("a\"b.mp4").expect_err("a quote has no batch form");
        assert!(error.contains("quote"), "{error}");
    }

    /// A compiled companion must be findable from the folder it lives in.
    ///
    /// Every npm-installed companion is launched through `node`, which resolves its
    /// packages from the companion folder and needs nothing on `PATH`. A COMPILED one
    /// is the opposite: the catalog names it the way a person would type it
    /// (`rive-render`), and a shell only finds that if the folder holding it is on the
    /// path. The wrapper changed into the folder and stopped there, so the first
    /// compiled companion would have failed with "command not found" in a log nobody
    /// reads until after the render.
    #[test]
    fn the_wrapper_puts_the_companion_folder_on_the_path_it_runs_in() {
        let directory = std::path::Path::new("/home/someone/.or/companions/rive");
        let env = vec![(COMPANION_DIR_ENV, directory.display().to_string())];
        let body = script_body(
            directory,
            &[JobStep {
                program: "rive-render".to_owned(),
                argv: vec!["a.riv".to_owned()],
            }],
            std::path::Path::new("/tmp/run.log"),
            Platform::Linux,
            &env,
            None,
        )
        .expect("a wrapper for one step");
        assert!(
            body.contains("PATH=/home/someone/.or/companions/rive:\"$PATH\""),
            "the companion folder is prepended to PATH:\n{body}"
        );
        assert!(
            body.contains("export PATH"),
            "an assignment the child cannot see is not an environment:\n{body}"
        );

        // A folder with a space is the case that decides whether ordering matters:
        // prepending a path the shell splits puts half a directory on the path and
        // turns the other half into a command.
        let spaced = std::path::Path::new("/home/some one/.or/companions/rive");
        let spaced_body = script_body(
            spaced,
            &[JobStep {
                program: "rive-render".to_owned(),
                argv: Vec::new(),
            }],
            std::path::Path::new("/tmp/run.log"),
            Platform::Linux,
            &[(COMPANION_DIR_ENV, spaced.display().to_string())],
            None,
        )
        .expect("a wrapper for a folder with a space");
        assert!(
            spaced_body.contains("'/home/some one/.or/companions/rive':\"$PATH\""),
            "a path with a space is quoted:\n{spaced_body}"
        );
    }

    /// The choices reach the COMMAND that runs, not only the struct that held them.
    ///
    /// The panel and the CLI both pass them; this is the seam where they either arrive
    /// as the program's own flags or are silently dropped. A run whose `command` omits
    /// `--artboard` renders the file's first artboard while the caller believes it chose
    /// one, and nothing in the output says so.
    #[test]
    fn a_choice_is_in_the_command_a_person_could_repeat() {
        let job = crate::tool("rive")
            .and_then(|tool| tool.job)
            .expect("the rive job");
        let input = std::path::Path::new("/tmp/in.riv");
        let frames = std::path::Path::new("/tmp/frames");
        let output = std::path::Path::new("/tmp/out.webm");
        let argv = super::job_argv(
            &job,
            None,
            Some(input),
            Some(output),
            Some(frames),
            &JobChoices {
                artboard: Some("base".to_owned()),
                ..Default::default()
            }
            .arguments()
            .expect("one choice is allowed"),
        )
        .expect("the argv");
        let joined = argv.join(" ");
        assert!(
            joined.contains("--artboard base"),
            "the run's own command must name the artboard: {joined}"
        );
        // AFTER the positional arguments: a program that reads its positions in order
        // must see the file and the frames folder first.
        let artboard = argv.iter().position(|part| part == "--artboard").unwrap();
        let frames = argv
            .iter()
            .position(|part| part == "/tmp/frames")
            .expect("the frames folder is a positional argument");
        assert!(
            artboard > frames,
            "a choice refines the job; it does not replace it"
        );
    }

    /// A tool that cannot choose refuses the choice, rather than ignoring it.
    ///
    /// lottie, glTF and HTML draw the file they are given. `--artboard` on one of them
    /// would reach a program that never reads it, the command line would print a flag a
    /// person could repeat, and the render would be the same file's default — with
    /// nothing saying the choice was dropped.
    #[test]
    fn a_choice_a_tool_cannot_honour_is_refused_by_name() {
        let scratch = or_scratch::Scratch::new("no-choice");
        let refusal = start_job_with_choices_in(
            scratch.path(),
            "lottie",
            None,
            &JobChoices {
                artboard: Some("Nope".to_owned()),
                ..Default::default()
            },
        )
        .expect_err("lottie cannot choose an artboard");
        assert!(
            refusal.contains("nothing to choose between"),
            "the sentence says the choice does not apply: {refusal}"
        );
        assert!(
            refusal.contains("Lottie"),
            "the sentence names the tool: {refusal}"
        );

        // No choice at all is not refused here — it falls through to the tool's own
        // readiness answer, which is the question the caller actually asked.
        assert!(
            start_job_with_choices_in(scratch.path(), "lottie", None, &JobChoices::default())
                .is_err(),
            "an uninstalled tool still refuses to start"
        );
    }

    #[test]
    fn a_job_input_is_turned_absolute_because_the_job_runs_elsewhere() {
        // The defect this lane exists for: a job runs with the COMPANION folder as its
        // working directory (`launch` sets `current_dir`), so a relative path passed
        // through unchanged is resolved there. A person who typed
        // `--input scripts/render/x.html` from the repository root had the renderer
        // answer `ERR_FILE_NOT_FOUND` for a file that was right where they said.
        //
        // The test does NOT change the process's working directory: that is global, and
        // every other lane in this binary runs in parallel beside it. It asks the same
        // question by comparing against the directory the process is already in.
        let here = std::env::current_dir().expect("a working directory");
        let resolved = job_input(Some(Path::new("motion/page.html")))
            .expect("a relative path resolves")
            .expect("a path");
        let expected = std::path::absolute(here.join("motion/page.html")).expect("absolute");
        assert_eq!(
            resolved, expected,
            "a relative input must reach the job joined to the folder the caller was in"
        );
        assert!(
            resolved.is_absolute(),
            "an argument vector handed to a job in another folder must not hold a relative path"
        );
    }

    #[test]
    fn a_job_input_that_is_already_absolute_is_left_alone() {
        // The other half: an absolute path must arrive unchanged, or the provenance
        // record would name a different file from the one the person chose.
        let absolute = std::path::absolute("motion").expect("absolute");
        let resolved = job_input(Some(absolute.as_path()))
            .expect("it resolves")
            .expect("a path");
        assert_eq!(resolved, absolute);
    }

    #[test]
    fn a_job_token_is_filled_from_the_file_that_was_chosen() {
        let script = Path::new("/root/lottie/render.js");
        let input = Path::new("/media/badge.json");
        let output = Path::new("/root/lottie/out/lottie-1.mp4");
        let args = expand_arguments(
            &["{script}", "{input}", "{output}", "640"],
            Some(script),
            Some(input),
            Some(output),
            None,
        )
        .expect("every token is known");
        assert_eq!(
            args,
            vec![
                "/root/lottie/render.js".to_owned(),
                "/media/badge.json".to_owned(),
                "/root/lottie/out/lottie-1.mp4".to_owned(),
                "640".to_owned(),
            ]
        );
    }

    #[test]
    fn a_job_that_names_no_output_token_takes_its_output_as_the_last_argument() {
        // The ffmpeg preset is the case that caught this: without the output
        // path the command is valid-looking, runs, and writes nothing.
        let job = ToolJob {
            program: "ffmpeg",
            args: &["-y", "-i", "testsrc2"],
            label: "Encode a test pattern",
            extension: "mp4",
            seconds_hint: 20,
            input: None,
            sources: &[],
            script: None,
            output: JobOutput::File,
            stitch: None,
        };
        let argv = job_arguments(&job, None, None, Some(Path::new("/tmp/out.mp4")), None)
            .expect("a job without tokens still fills its output");
        assert_eq!(argv.last().map(String::as_str), Some("/tmp/out.mp4"));

        // A job that places the output itself must not get a second copy.
        let placed = ToolJob {
            args: &["{script}", "{input}", "{output}"],
            ..job
        };
        let argv = job_arguments(
            &placed,
            Some(Path::new("/tmp/render.js")),
            Some(Path::new("/tmp/in.json")),
            Some(Path::new("/tmp/out.mp4")),
            None,
        )
        .expect("tokens are filled");
        assert_eq!(
            argv,
            vec!["/tmp/render.js", "/tmp/in.json", "/tmp/out.mp4"]
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_job_token_with_nothing_behind_it_is_an_error_not_a_literal() {
        let error = expand_arguments(&["{script}", "{input}", "{output}"], None, None, None, None)
            .expect_err("an unfilled token must not reach the tool");
        assert!(error.contains("{script}"), "{error}");
    }

    /// A scratch folder nobody else can be using.
    ///
    /// A FIXED path under the temp directory is shared by every process on the
    /// machine, so two cargo runs at once — or a lane re-run before its
    /// predecessor's cleanup — delete each other's folder and fail with
    /// `No such file or directory` in the middle of an assertion about a script
    /// that was just written. The panic that exposed it here was exactly that,
    /// in a lane that had nothing to do with the change under test.
    fn scratch_directory(name: &str) -> or_scratch::Scratch {
        // The guard removes the folder on the way out, including on a panic. The
        // previous version earned its uniqueness the hard way (two lanes once deleted
        // each other's folder) but still left every folder behind, which is part of how
        // this host's 7.7 GB `/tmp` tmpfs filled.
        or_scratch::Scratch::new(name)
    }

    #[test]
    fn a_staged_script_lands_in_the_companion_folder() {
        let directory = scratch_directory("stage-script");
        let directory = directory.path().to_path_buf();
        let script = or_core::ToolScript {
            file: "render.js",
            contents: "console.log('staged');\n",
        };
        let path = stage_script(&directory, Some(script))
            .expect("the folder exists")
            .expect("a script was asked for");
        assert_eq!(path, directory.join("render.js"));
        assert_eq!(fs::read_to_string(&path).unwrap(), script.contents);
        // A second start rewrites nothing it does not have to, and still answers
        // with the same path.
        let again = stage_script(&directory, Some(script)).unwrap().unwrap();
        assert_eq!(again, path);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_folder_installed_job_states_its_own_folder_in_the_wrapper() {
        let log = Path::new("/root/lottie/run.log");
        let args = vec!["render.js".to_owned(), "/media/badge.json".to_owned()];
        let env = vec![(COMPANION_DIR_ENV, "/Users/me/lottie".to_owned())];
        let steps = vec![JobStep {
            program: "node".to_owned(),
            argv: args.clone(),
        }];
        let unix = script_body(
            Path::new("/Users/me/lottie"),
            &steps,
            log,
            Platform::MacOs,
            &env,
            None,
        )
        .unwrap();
        assert!(
            unix.contains("export OR_COMPANION_DIR=/Users/me/lottie"),
            "{unix}"
        );
        let windows = script_body(
            Path::new("C:\\Users\\me\\lottie"),
            &steps,
            log,
            Platform::Windows,
            &env,
            None,
        )
        .unwrap();
        assert!(windows.contains("set OR_COMPANION_DIR="), "{windows}");
    }

    #[test]
    fn a_sequence_job_names_its_folder_and_its_file_separately() {
        // The glTF renderer writes frame-0000.png … into a folder, and ffmpeg
        // turns that folder into the one file the run promises. Handing the
        // renderer the clip path would make it write a directory named *.webm.
        let descriptor = tool("gltf").expect("the catalog names gltf");
        let job = descriptor.job.expect("gltf has a job");
        let frames = Path::new("/root/gltf/out/gltf-9");
        let file = Path::new("/root/gltf/out/gltf-9.webm");
        let argv = job_arguments(
            &job,
            Some(Path::new("/root/gltf/render.js")),
            Some(Path::new("/media/model.gltf")),
            Some(file),
            Some(frames),
        )
        .expect("every token is known");
        assert_eq!(argv[2], "/root/gltf/out/gltf-9", "{argv:?}");
        assert!(
            !argv.iter().any(|argument| argument.ends_with(".webm")),
            "{argv:?}"
        );
        let stitch = job.stitch.expect("a sequence job stitches");
        let argv = expand_arguments(stitch.args, None, None, Some(file), Some(frames))
            .expect("the stitch has both tokens");
        assert!(
            argv.iter()
                .any(|argument| argument == "/root/gltf/out/gltf-9/frame-%04d.png")
        );
        assert_eq!(
            argv.last().map(String::as_str),
            Some("/root/gltf/out/gltf-9.webm")
        );
    }

    #[test]
    fn two_steps_run_in_order_and_only_a_clean_run_removes_the_frames() {
        let steps = vec![
            JobStep {
                program: "node".to_owned(),
                argv: vec!["render.js".to_owned(), "/media/model.gltf".to_owned()],
            },
            JobStep {
                program: "ffmpeg".to_owned(),
                argv: vec!["-i".to_owned(), "frames/frame-%04d.png".to_owned()],
            },
        ];
        let frames = Path::new("/root/gltf/out/gltf-9");
        let unix = script_body(
            Path::new("/root/gltf"),
            &steps,
            Path::new("/root/gltf/run.log"),
            Platform::MacOs,
            &[],
            Some(frames),
        )
        .unwrap();
        assert!(unix.contains("node render.js /media/model.gltf"), "{unix}");
        assert!(unix.contains("2>&1 && ffmpeg -i "), "{unix}");
        assert!(unix.contains("frame-%04d.png"), "{unix}");
        assert!(unix.contains("OR_RUN_EXIT=$?"), "{unix}");
        // The marker is written from the captured status, never from the write's
        // own status, and the frames only go when the chain succeeded.
        assert!(
            unix.contains("printf 'OR_EXIT=%s\\n' \"$OR_RUN_EXIT\""),
            "{unix}"
        );
        assert!(
            unix.contains("if [ \"$OR_RUN_EXIT\" -eq 0 ]; then rm -rf /root/gltf/out/gltf-9; fi"),
            "{unix}"
        );
        let windows = script_body(
            Path::new("C:\\Users\\me\\gltf"),
            &steps,
            Path::new("C:\\Users\\me\\gltf\\run.log"),
            Platform::Windows,
            &[],
            Some(Path::new("C:\\Users\\me\\gltf\\out\\gltf-9")),
        )
        .unwrap();
        assert!(windows.contains("\"node\" \"render.js\""), "{windows}");
        assert!(windows.contains("frame-%%04d.png"), "{windows}");
        assert!(windows.contains(" && "), "{windows}");
        assert!(
            windows.contains("if %OR_RUN_EXIT%==0 rmdir /s /q"),
            "{windows}"
        );
    }

    #[test]
    fn an_unknown_tool_is_not_started() {
        let root = scratch_directory("unknown");
        let root = root.path().to_path_buf();
        let error = start_in(&root, "no-such-tool", &[]).expect_err("unknown tools are rejected");
        assert!(error.contains("unknown companion tool"), "{error}");
    }

    /// Waiting by condition, never by a fixed sleep: the run either reports or
    /// the test fails with what the log holds.
    fn wait_until<F: Fn() -> bool>(limit: Duration, condition: F) -> bool {
        let started = Instant::now();
        while started.elapsed() < limit {
            if condition() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        condition()
    }

    #[test]
    fn a_real_run_writes_its_exit_code_into_the_log() {
        if probe(tool("ffmpeg").expect("ffmpeg is in the catalog")).state != ToolState::Ready {
            return;
        }
        // The GUARD must be bound, not just its path: `scratch_directory(..).path()
        // .to_path_buf()` takes the path from a temporary that dies at the end of
        // the statement, so the folder is created and removed before the lane runs.
        let root_guard = scratch_directory("process-run");
        let root = root_guard.path().to_path_buf();
        // `start_in` RE-PROBES the tool before it starts it, so under the gate's parallel
        // load one probe can answer "ran but did not print a version" while the next is
        // fine — measured on Debian at 34dbd5fc, after the readiness check three lines above
        // had just said Ready. That is the environment, not the boundary this lane is about,
        // so a refusal is retried and then skipped with the probe's own words; the same
        // lesson `crates/or_cli/tests/commands.rs` learned on macOS.
        let mut started = Vec::new();
        let mut run = None;
        for _ in 0..3 {
            match start_in(&root, "ffmpeg", &["-version".to_owned()]) {
                Ok(started_run) => {
                    run = Some(started_run);
                    break;
                }
                Err(refusal) => started.push(refusal),
            }
        }
        let Some(run) = run else {
            eprintln!(
                "skipped: ffmpeg refused to start three times: {}",
                started.join(" | ")
            );
            return;
        };
        // Not `assert!(run.running)`: on Windows liveness is a `tasklist` spawn,
        // which can take longer than `ffmpeg -version` runs, so a command that
        // finished before the first status read is normal there. What must hold
        // is the rest of this test — the run was recorded with a process, it
        // ends, and its exit code reaches the log.
        assert!(run.pid != 0, "no process was recorded: {run:?}");
        assert!(run.command.contains("ffmpeg -version"), "{}", run.command);
        let finished = wait_until(Duration::from_secs(10), || {
            status_in(&root, "ffmpeg")
                .ok()
                .flatten()
                .is_some_and(|run| !run.running)
        });
        let run = status_in(&root, "ffmpeg")
            .expect("status")
            .expect("a record");
        assert!(finished, "ffmpeg -version did not finish: {run:?}");
        assert_eq!(run.exit_code, Some(0), "{run:?}");
        assert!(
            run.detail.contains("Finished successfully"),
            "{}",
            run.detail
        );
        // The panel shows this line, so it must be the tool's own last words and
        // not the wrapper's exit marker.
        assert!(!run.last_line.is_empty(), "{run:?}");
        assert!(!run.last_line.starts_with(EXIT_MARKER), "{}", run.last_line);
        let log = fs::read_to_string(&run.log).expect("the log is readable");
        assert!(
            log.contains("ffmpeg version"),
            "{}",
            &log[..log.len().min(400)]
        );
    }

    #[test]
    fn a_stop_ends_a_run_that_would_otherwise_keep_going() {
        if Platform::current() == Platform::Windows {
            // Liveness on Windows is a `tasklist` spawn; a stand-in process
            // there would test the query, not the stop. The journey
            // `companion-background-run.json` drives the real stop on Windows.
            return;
        }
        // A tool job's length is the length of the work it was given, so this
        // test uses a process that cannot finish on its own instead of a
        // catalogue job whose runtime depends on the host's encoder speed.
        // The real path — a job started from the panel and stopped with the
        // button — is the journey's job.
        // The GUARD must be bound, not just its path: `scratch_directory(..).path()
        // .to_path_buf()` takes the path from a temporary that dies at the end of
        // the statement, so the folder is created and removed before the lane runs.
        let root_guard = scratch_directory("process-stop");
        let root = root_guard.path().to_path_buf();
        let directory = root.join("ffmpeg");
        fs::create_dir_all(&directory).expect("scratch folder");
        let log = directory.join("run.log");
        fs::write(&log, "$ sleep 30\n").expect("log");
        let mut child = Command::new("sleep")
            .arg("30")
            .spawn()
            .expect("a process that outlives the test's first look");
        let pid = child.id();
        // Reap it the way the real run does. A child nobody waits on stays a
        // zombie after the signal, and `kill -0` still answers for a zombie, so
        // a test that never reaps would report a stopped run as running.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        write_record(
            &directory,
            &CompanionRecord {
                id: "ffmpeg".to_owned(),
                pid,
                command: "sleep 30".to_owned(),
                log: log.display().to_string(),
                output: None,
                started_at_ms: now_ms(),
                ended_at_ms: None,
                stopped: false,
            },
        )
        .expect("record");
        let stopped = stop_in(&root, "ffmpeg").expect("stopped");
        assert!(!stopped.running, "{stopped:?}");
        assert!(
            stopped.detail.starts_with("Stopped after"),
            "{}",
            stopped.detail
        );
    }

    #[test]
    fn a_finished_run_reports_its_exit_code_and_last_line() {
        // The GUARD must be bound, not just its path: `scratch_directory(..).path()
        // .to_path_buf()` takes the path from a temporary that dies at the end of
        // the statement, so the folder is created and removed before the lane runs.
        let root_guard = scratch_directory("process-finished");
        let root = root_guard.path().to_path_buf();
        let directory = root.join("ffmpeg");
        fs::create_dir_all(&directory).expect("scratch folder");
        let log = directory.join("run.log");
        fs::write(&log, "$ ffmpeg\n\nframe=42\nOR_EXIT=0\n").expect("log");
        write_record(
            &directory,
            &CompanionRecord {
                id: "ffmpeg".to_owned(),
                // A process id that is not running: init is never our child.
                pid: 999_999,
                command: "ffmpeg -version".to_owned(),
                log: log.display().to_string(),
                output: None,
                started_at_ms: now_ms().saturating_sub(3_000),
                ended_at_ms: None,
                stopped: false,
            },
        )
        .expect("record");
        let run = status_in(&root, "ffmpeg")
            .expect("status")
            .expect("a record");
        assert!(!run.running);
        assert_eq!(run.exit_code, Some(0));
        assert_eq!(run.last_line, "frame=42");
        assert!(
            run.detail.contains("Finished successfully"),
            "{}",
            run.detail
        );
    }

    #[test]
    fn a_finished_run_keeps_the_duration_it_ended_with() {
        // The GUARD must be bound, not just its path: `scratch_directory(..).path()
        // .to_path_buf()` takes the path from a temporary that dies at the end of
        // the statement, so the folder is created and removed before the lane runs.
        let root_guard = scratch_directory("process-frozen");
        let root = root_guard.path().to_path_buf();
        let directory = root.join("ffmpeg");
        fs::create_dir_all(&directory).expect("scratch folder");
        let log = directory.join("run.log");
        fs::write(&log, "frame=42\nOR_EXIT=0\n").expect("log");
        let started = now_ms().saturating_sub(60_000);
        write_record(
            &directory,
            &CompanionRecord {
                id: "ffmpeg".to_owned(),
                pid: 999_999,
                command: "ffmpeg".to_owned(),
                log: log.display().to_string(),
                output: None,
                started_at_ms: started,
                ended_at_ms: Some(started + 5_000),
                stopped: false,
            },
        )
        .expect("record");
        let run = status_in(&root, "ffmpeg")
            .expect("status")
            .expect("a record");
        // The record is a minute old; the run took five seconds. A row that
        // kept counting would claim a minute, and a person would believe it.
        assert_eq!(run.elapsed_seconds, 5, "{run:?}");
        assert_eq!(run.detail, "Finished successfully after 5s.");
    }

    #[test]
    fn a_run_or_stopped_is_not_reported_as_a_failure() {
        // The GUARD must be bound, not just its path: `scratch_directory(..).path()
        // .to_path_buf()` takes the path from a temporary that dies at the end of
        // the statement, so the folder is created and removed before the lane runs.
        let root_guard = scratch_directory("process-requested");
        let root = root_guard.path().to_path_buf();
        let directory = root.join("ffmpeg");
        fs::create_dir_all(&directory).expect("scratch folder");
        let log = directory.join("run.log");
        // This is what ffmpeg writes when asked to leave: a signal number that
        // must not be shown as a code the tool chose.
        fs::write(&log, "Exiting normally, received signal 15.\nOR_EXIT=255\n").expect("log");
        let started = now_ms().saturating_sub(4_000);
        write_record(
            &directory,
            &CompanionRecord {
                id: "ffmpeg".to_owned(),
                pid: 999_999,
                command: "ffmpeg".to_owned(),
                log: log.display().to_string(),
                output: None,
                started_at_ms: started,
                ended_at_ms: Some(started + 4_000),
                stopped: true,
            },
        )
        .expect("record");
        let run = status_in(&root, "ffmpeg")
            .expect("status")
            .expect("a record");
        assert_eq!(run.exit_code, Some(255));
        assert_eq!(run.detail, "Stopped after 4s.");
    }

    #[test]
    fn a_killed_run_says_so_instead_of_claiming_success() {
        // The GUARD must be bound, not just its path: `scratch_directory(..).path()
        // .to_path_buf()` takes the path from a temporary that dies at the end of
        // the statement, so the folder is created and removed before the lane runs.
        let root_guard = scratch_directory("process-killed");
        let root = root_guard.path().to_path_buf();
        let directory = root.join("ffmpeg");
        fs::create_dir_all(&directory).expect("scratch folder");
        let log = directory.join("run.log");
        fs::write(&log, "$ ffmpeg\nframe=9\n").expect("log");
        write_record(
            &directory,
            &CompanionRecord {
                id: "ffmpeg".to_owned(),
                pid: 999_999,
                command: "ffmpeg".to_owned(),
                log: log.display().to_string(),
                output: None,
                started_at_ms: now_ms(),
                ended_at_ms: None,
                stopped: false,
            },
        )
        .expect("record");
        let run = status_in(&root, "ffmpeg")
            .expect("status")
            .expect("a record");
        assert_eq!(run.exit_code, None);
        assert!(
            run.detail.contains("without reporting an exit code"),
            "{}",
            run.detail
        );
    }
}
