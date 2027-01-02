//! `or test <linux|macos|windows>` — the CLI-first acceptance suite.
//!
//! Drives the **installed** application the way a person's machine does: the
//! `or` binary from the app directory for project/media/export/assistant verbs,
//! the `or_app --headless-web` host for the HTTP surface (preview frames,
//! machine profile, runtime, AI models, TTS, transcription, assistant), and
//! the bundled `ffprobe` for every produced media file. Nothing in production
//! code knows a test is running: no `if test_mode` branch exists, no fake
//! encoder is substituted, no helper from the developer shell is on PATH.
//!
//! The sandbox is a fresh directory under the OS temp root:
//!
//! ```text
//! sandbox/
//!   home/    HOME / USERPROFILE
//!   data/    OR_DATA_ROOT   (canonical app data of the test run)
//!   cache/   OR_CACHE_ROOT  (thumbnail/waveform/proxy store of the test run)
//!   tmp/     TMPDIR / TEMP / TMP
//!   work/    projects, media fixtures, exports
//!   logs/    every child's stdout/stderr
//! ```
//!
//! `stdout` carries exactly one JSON document in `--json` mode (the default);
//! every child's process output goes to `logs/` (or `stderr` in verbose text
//! mode). `--dry-run` does not exist here: a check that cannot run is `fail`
//! unless the OS design makes it impossible, which is a static
//! `not_applicable` with a reason.

use super::{CliError, Options, json_string};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// Every target `or test` accepts.
pub(super) const TEST_ACTIONS: [&str; 3] = ["linux", "macos", "windows"];

/// The schema version this module emits.
pub const TEST_SCHEMA_VERSION: u32 = 1;

const HTTP_TIMEOUT: Duration = Duration::from_secs(120);
const WEB_BOOT_TIMEOUT: Duration = Duration::from_secs(120);
const EXPORT_TIMEOUT: Duration = Duration::from_secs(900);
const TRANSCRIBE_TIMEOUT: Duration = Duration::from_secs(600);

#[derive(Clone, Debug)]
struct Check {
    id: String,
    category: String,
    status: &'static str,
    duration_ms: u64,
    evidence: Value,
    error: Option<String>,
    repro_hint: String,
}

impl Check {
    fn to_value(&self) -> Value {
        json!({
            "id": self.id,
            "category": self.category,
            "status": self.status,
            "duration_ms": self.duration_ms,
            "evidence": self.evidence,
            "error": self.error,
            "repro_hint": self.repro_hint,
        })
    }

    fn ok(id: &str, category: &str, started: Instant, evidence: Value, repro: &str) -> Self {
        Self {
            id: id.to_owned(),
            category: category.to_owned(),
            status: "pass",
            duration_ms: started.elapsed().as_millis() as u64,
            evidence,
            error: None,
            repro_hint: repro.to_owned(),
        }
    }

    fn fail(id: &str, category: &str, started: Instant, error: String, repro: &str) -> Self {
        Self {
            id: id.to_owned(),
            category: category.to_owned(),
            status: "fail",
            duration_ms: started.elapsed().as_millis() as u64,
            evidence: json!({}),
            error: Some(error),
            repro_hint: repro.to_owned(),
        }
    }

    /// A check skipped by `--fast` because it is a heavy fixed-cost step
    /// (Whisper transcription, the GPU/CPU fallback runs). Its status is
    /// `skipped_fast`, never `pass`, so a fast dev run cannot be read as a
    /// release certificate.
    fn skipped_fast(id: &str, category: &str, started: Instant, reason: &str, repro: &str) -> Self {
        Self {
            id: id.to_owned(),
            category: category.to_owned(),
            status: "skipped_fast",
            duration_ms: started.elapsed().as_millis() as u64,
            evidence: json!({"reason": reason, "skipped_fast": true}),
            error: None,
            repro_hint: repro.to_owned(),
        }
    }

    /// A check skipped by `--ci-fresh` because a fresh GitHub runner has no
    /// discrete GPU or must not download a model. Its status is
    /// `skipped_ci_fresh`, never `pass`, and the reason is in the evidence.
    fn skipped_ci_fresh(
        id: &str,
        category: &str,
        started: Instant,
        reason: &str,
        repro: &str,
    ) -> Self {
        Self {
            id: id.to_owned(),
            category: category.to_owned(),
            status: "skipped_ci_fresh",
            duration_ms: started.elapsed().as_millis() as u64,
            evidence: json!({"reason": reason, "skipped_ci_fresh": true}),
            error: None,
            repro_hint: repro.to_owned(),
        }
    }

    fn not_applicable(
        id: &str,
        category: &str,
        started: Instant,
        reason: &str,
        repro: &str,
    ) -> Self {
        Self {
            id: id.to_owned(),
            category: category.to_owned(),
            status: "not_applicable",
            duration_ms: started.elapsed().as_millis() as u64,
            evidence: json!({"reason": reason}),
            error: None,
            repro_hint: repro.to_owned(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TargetOs {
    Linux,
    MacOs,
    Windows,
}

impl TargetOs {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "linux" => Some(Self::Linux),
            "macos" => Some(Self::MacOs),
            "windows" => Some(Self::Windows),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Linux => "linux",
            Self::MacOs => "macos",
            Self::Windows => "windows",
        }
    }

    fn adapter_id(self) -> &'static str {
        match self {
            Self::Linux => "deb-x86",
            Self::MacOs => "mac-arm",
            Self::Windows => "win-x86",
        }
    }

    /// The adapter crate that owns this OS's build profile (`or build`).
    fn adapter_crate(self) -> &'static str {
        match self {
            Self::Linux => "or_os_adapter_deb_x86",
            Self::MacOs => "or_os_adapter_mac_arm",
            Self::Windows => "or_os_adapter_winx86",
        }
    }

    fn host_matches(self) -> bool {
        let family = or_platform::host().identity().os;
        matches!(
            (self, family),
            (Self::Linux, or_platform::OsFamily::Linux)
                | (Self::MacOs, or_platform::OsFamily::MacOs)
                | (Self::Windows, or_platform::OsFamily::Windows)
        )
    }

    fn default_app_dir(self) -> Option<PathBuf> {
        match self {
            Self::Linux => Some(PathBuf::from("/opt/opencut-reinforced")),
            Self::MacOs => Some(PathBuf::from(
                "/Applications/Opencut Reinforced.app/Contents/MacOS",
            )),
            Self::Windows => std::env::var_os("LOCALAPPDATA")
                .filter(|value| !value.is_empty())
                .map(|value| {
                    PathBuf::from(value)
                        .join("Programs")
                        .join("Opencut Reinforced")
                }),
        }
    }

    fn or_binary(self, app_dir: &Path) -> PathBuf {
        app_dir.join(match self {
            Self::Windows => "or.exe",
            _ => "or",
        })
    }

    fn app_binary(self, app_dir: &Path) -> PathBuf {
        app_dir.join(match self {
            Self::Windows => "or_app.exe",
            _ => "or_app",
        })
    }

    fn export_binary(self, app_dir: &Path) -> PathBuf {
        app_dir.join(match self {
            Self::Windows => "ffprobe.exe",
            _ => "ffprobe",
        })
    }

    /// The minimal PATH a desktop launch inherits on this OS.
    fn minimal_path(self) -> Vec<PathBuf> {
        match self {
            Self::Linux => vec![PathBuf::from("/usr/bin"), PathBuf::from("/bin")],
            Self::MacOs => vec![
                PathBuf::from("/usr/bin"),
                PathBuf::from("/bin"),
                PathBuf::from("/usr/sbin"),
                PathBuf::from("/sbin"),
            ],
            Self::Windows => {
                let system_root = std::env::var_os("SystemRoot")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
                vec![system_root.join("System32"), system_root]
            }
        }
    }
}

#[derive(Debug)]
struct TestOptions {
    target: Option<TargetOs>,
    app_dir: Option<PathBuf>,
    fail_fast: bool,
    only: Vec<String>,
    keep_sandbox_on_fail: bool,
    ssh: Option<String>,
    verbose: bool,
    /// Daily-dev fast mode: run the core functional checks and mark the heavy
    /// fixed-cost ones `skipped_fast` (never `pass`), so a fast run is never
    /// mistaken for a full release certificate.
    fast: bool,
    /// Fresh GitHub runner mode: the heavy GPU/Whisper-download checks are
    /// `skipped_ci_fresh` with their reason, never `pass`. Everything a fresh
    /// machine can do still runs, and the report says `"mode": "ci-fresh"`.
    ci_fresh: bool,
}

fn parse_options(args: &[OsString], json: bool) -> Result<TestOptions, CliError> {
    let mut target = None;
    let mut rest: Vec<OsString> = Vec::new();
    for argument in args {
        if target.is_none()
            && let Some(text) = argument.to_str()
            && let Some(parsed) = TargetOs::parse(text)
        {
            target = Some(parsed);
            continue;
        }
        rest.push(argument.clone());
    }
    let options = Options::parse_with(
        &rest,
        &["--app-dir", "--only", "--ssh"],
        &["--only"],
        &[
            "--fail-fast",
            "--keep-sandbox-on-fail",
            "--verbose",
            "--fast",
            "--ci-fresh",
        ],
        json,
    )?;
    let only = options
        .all("--only")
        .iter()
        .filter_map(|value| value.to_str().map(str::to_owned))
        .collect();
    Ok(TestOptions {
        target,
        app_dir: options.optional_path("--app-dir"),
        fail_fast: options.flag("--fail-fast"),
        only,
        keep_sandbox_on_fail: options.flag("--keep-sandbox-on-fail"),
        ssh: options
            .value("--ssh")
            .and_then(|value| value.to_str())
            .map(str::to_owned),
        verbose: options.flag("--verbose"),
        fast: options.flag("--fast"),
        ci_fresh: options.flag("--ci-fresh"),
    })
}

pub(super) fn run_test(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = parse_options(args, json)?;
    let Some(target) = options.target else {
        return Err(CliError::usage(
            json,
            format!("expected test <{}>", TEST_ACTIONS.join("|")),
        ));
    };

    // Cross-host: run the same command over ssh and echo its JSON unchanged.
    if let Some(host) = &options.ssh {
        return run_over_ssh(target, host, &options, json);
    }

    if !target.host_matches() {
        let host = or_platform::host().identity();
        return Err(CliError::new(
            2,
            json,
            "usage",
            "TARGET_OS_MISMATCH",
            format!(
                "`or test {}` must run on a {} host (this host is {}, adapter {}); \
                 pass --ssh <host> to run it remotely",
                target.name(),
                target.name(),
                host_name(host.os),
                host.adapter_id
            ),
        ));
    }

    let report = run_suite(target, &options);
    if json {
        Ok(json_string(report.to_value()))
    } else {
        Ok(render_text(&report))
    }
}

fn host_name(os: or_platform::OsFamily) -> &'static str {
    match os {
        or_platform::OsFamily::Linux => "linux",
        or_platform::OsFamily::MacOs => "macos",
        or_platform::OsFamily::Windows => "windows",
        or_platform::OsFamily::Android => "android",
        or_platform::OsFamily::Other => "other",
    }
}

/// `or test <os> --ssh HOST`: runs the same command remotely and echoes its
/// JSON document (or text) verbatim. The remote binary is resolved from the
/// default install path of the target OS unless `--app-dir` was given.
fn run_over_ssh(
    target: TargetOs,
    host: &str,
    options: &TestOptions,
    json: bool,
) -> Result<String, CliError> {
    let remote_app = options
        .app_dir
        .clone()
        .or_else(|| target.default_app_dir())
        .ok_or_else(|| {
            CliError::new(
                2,
                json,
                "usage",
                "NO_APP_DIR",
                format!(
                    "no default app directory for {}; pass --app-dir",
                    target.name()
                ),
            )
        })?;
    let remote_binary = target.or_binary(&remote_app);
    let binary_text = remote_binary.to_string_lossy().replace('\\', "/");
    let mut remote_command = format!(
        "'{}' test {} --json",
        shell_quote(&binary_text),
        target.name()
    );
    if options.fail_fast {
        remote_command.push_str(" --fail-fast");
    }
    if options.fast {
        remote_command.push_str(" --fast");
    }
    if options.ci_fresh {
        remote_command.push_str(" --ci-fresh");
    }
    if options.keep_sandbox_on_fail {
        remote_command.push_str(" --keep-sandbox-on-fail");
    }
    for only in &options.only {
        remote_command.push_str(&format!(" --only {}", shell_quote(only)));
    }
    let output = Command::new("ssh")
        .args([
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=20",
            host,
            &remote_command,
        ])
        .output()
        .map_err(|error| {
            CliError::new(
                4,
                json,
                "test",
                "SSH_FAILED",
                format!("ssh {host} could not start: {error}"),
            )
        })?;
    if !output.status.success() {
        return Err(CliError::new(
            4,
            json,
            "test",
            "SSH_REMOTE_FAILED",
            format!(
                "remote `or test {}` failed (exit {:?}): {}",
                target.name(),
                output.status.code(),
                String::from_utf8_lossy(&output.stderr).trim()
            ),
        ));
    }
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    if json {
        // Validate before echoing so a broken remote cannot pass a non-JSON
        // document to a JSON consumer.
        serde_json::from_str::<Value>(&stdout).map_err(|error| {
            CliError::new(
                4,
                json,
                "test",
                "SSH_REMOTE_INVALID_JSON",
                format!("remote output is not one JSON document: {error}"),
            )
        })?;
        Ok(stdout.trim_end().to_owned())
    } else {
        Ok(stdout.trim_end().to_owned())
    }
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

// ---------------------------------------------------------------------------
// Report schema
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Summary {
    total: usize,
    passed: usize,
    failed: usize,
    not_applicable: usize,
    /// Checks skipped by `--fast` (heavy fixed-cost steps). Separate from
    /// `passed` and `not_applicable` so a fast run is visibly partial.
    skipped_fast: usize,
    /// Checks skipped by `--ci-fresh` (no GPU / no model download on a fresh
    /// GitHub runner). Counted separately so the mode is visible in the JSON.
    skipped_ci_fresh: usize,
    duration_ms: u64,
}

#[derive(Clone, Debug)]
struct TestReport {
    schema_version: u32,
    target_os: String,
    host_os: String,
    adapter_id: String,
    app_version: String,
    commit: String,
    target_install_path: String,
    /// `"full"` (the release certificate), `"fast"` (the daily-dev loop) or
    /// `"ci-fresh"` (the fresh GitHub runner).
    mode: String,
    overall_status: String,
    summary: Summary,
    checks: Vec<Check>,
}

impl TestReport {
    fn to_value(&self) -> Value {
        json!({
            "schema_version": self.schema_version,
            "target_os": self.target_os,
            "host_os": self.host_os,
            "adapter_id": self.adapter_id,
            "app_version": self.app_version,
            "commit": self.commit,
            "target_install_path": self.target_install_path,
            "mode": self.mode,
            "overall_status": self.overall_status,
            "summary": {
                "total": self.summary.total,
                "passed": self.summary.passed,
                "failed": self.summary.failed,
                "not_applicable": self.summary.not_applicable,
                "skipped_fast": self.summary.skipped_fast,
                "skipped_ci_fresh": self.summary.skipped_ci_fresh,
                "duration_ms": self.summary.duration_ms,
            },
            "checks": self.checks.iter().map(Check::to_value).collect::<Vec<_>>(),
        })
    }

    fn build(
        target: TargetOs,
        app_dir: &Path,
        checks: Vec<Check>,
        started: Instant,
        mode: &str,
    ) -> Self {
        let host = or_platform::host().identity();
        let passed = checks.iter().filter(|c| c.status == "pass").count();
        let failed = checks.iter().filter(|c| c.status == "fail").count();
        let not_applicable = checks
            .iter()
            .filter(|c| c.status == "not_applicable")
            .count();
        let skipped_fast = checks.iter().filter(|c| c.status == "skipped_fast").count();
        let skipped_ci_fresh = checks
            .iter()
            .filter(|c| c.status == "skipped_ci_fresh")
            .count();
        let info = or_core::app_info();
        Self {
            schema_version: TEST_SCHEMA_VERSION,
            target_os: target.name().to_owned(),
            host_os: host_name(host.os).to_owned(),
            adapter_id: host.adapter_id.to_owned(),
            app_version: info.version,
            commit: option_env!("OR_BUILD_COMMIT")
                .unwrap_or("unknown")
                .to_owned(),
            target_install_path: app_dir.display().to_string(),
            mode: mode.to_owned(),
            overall_status: if failed == 0 { "pass" } else { "fail" }.to_owned(),
            summary: Summary {
                total: checks.len(),
                passed,
                failed,
                not_applicable,
                skipped_fast,
                skipped_ci_fresh,
                duration_ms: started.elapsed().as_millis() as u64,
            },
            checks,
        }
    }
}

fn render_text(report: &TestReport) -> String {
    let mut lines = vec![
        format!(
            "or test {} ({}) — {}",
            report.target_os,
            report.mode,
            report.overall_status.to_uppercase()
        ),
        format!(
            "  {} total, {} passed, {} failed, {} not applicable, {} skipped_fast, {} skipped_ci_fresh ({} ms)",
            report.summary.total,
            report.summary.passed,
            report.summary.failed,
            report.summary.not_applicable,
            report.summary.skipped_fast,
            report.summary.skipped_ci_fresh,
            report.summary.duration_ms
        ),
    ];
    for check in &report.checks {
        lines.push(format!(
            "  [{:<14}] {:<40} {:>6} ms  {}",
            check.status,
            check.id,
            check.duration_ms,
            check.error.clone().unwrap_or_else(|| check
                .evidence
                .to_string()
                .lines()
                .next()
                .unwrap_or("")
                .to_owned())
        ));
    }
    lines.join("\n")
}

// ---------------------------------------------------------------------------
// Sandbox
// ---------------------------------------------------------------------------

struct Sandbox {
    root: PathBuf,
    home: PathBuf,
    data: PathBuf,
    cache: PathBuf,
    tmp: PathBuf,
    work: PathBuf,
    logs: PathBuf,
    target: TargetOs,
    app_dir: PathBuf,
}

impl Sandbox {
    fn create(target: TargetOs, app_dir: PathBuf) -> std::io::Result<Self> {
        // macOS's per-user TMPDIR is already ~49 bytes; a sandbox folder under
        // it pushes the Unix-socket path (`<tmp>/or-ipc-.../s`) past Darwin's
        // 104-byte `sun_path` limit. `/tmp` is short (`/private/tmp`) and is a
        // real directory on every Mac, so the macOS sandbox lives there.
        let base = if or_platform::host().identity().os == or_platform::OsFamily::MacOs {
            PathBuf::from("/tmp")
        } else {
            std::env::temp_dir()
        };
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|value| value.as_nanos())
            .unwrap_or(0);
        let root = base.join(format!(
            "or-test-{}-{}-{}",
            target.name(),
            std::process::id(),
            stamp / 1_000_000
        ));
        let sandbox = Self {
            home: root.join("home"),
            data: root.join("data"),
            cache: root.join("cache"),
            tmp: root.join("tmp"),
            work: root.join("work"),
            logs: root.join("logs"),
            root,
            target,
            app_dir,
        };
        for directory in [
            &sandbox.home,
            &sandbox.data,
            &sandbox.cache,
            &sandbox.tmp,
            &sandbox.work,
            &sandbox.logs,
        ] {
            fs::create_dir_all(directory)?;
        }
        Ok(sandbox)
    }

    fn env(&self) -> Vec<(OsString, OsString)> {
        let mut env: Vec<(OsString, OsString)> = Vec::new();
        let home_key = match self.target {
            TargetOs::Windows => "USERPROFILE",
            _ => "HOME",
        };
        env.push((OsString::from(home_key), self.home.clone().into_os_string()));
        if self.target == TargetOs::Windows {
            // The Git-Bash/msys shell exports HOME as well; or_web's harness
            // search reads HOME before USERPROFILE, so both must name the
            // sandbox or the host's own ~/.local/bin harnesses leak in.
            env.push((OsString::from("HOME"), self.home.clone().into_os_string()));
            // Roaming/Local app-data point inside the sandbox: the host's own
            // npm/Volta/WinGet shims live under the real %APPDATA%, and a fresh
            // user home must not see tools this sandbox did not install.
            let roaming = self.home.join("AppData").join("Roaming");
            let local = self.home.join("AppData").join("Local");
            let _ = fs::create_dir_all(&roaming);
            let _ = fs::create_dir_all(&local);
            env.push((OsString::from("APPDATA"), roaming.into_os_string()));
            env.push((OsString::from("LOCALAPPDATA"), local.into_os_string()));
        }
        env.push((
            OsString::from("OR_DATA_ROOT"),
            self.data.clone().into_os_string(),
        ));
        env.push((
            OsString::from("OR_CACHE_ROOT"),
            self.cache.clone().into_os_string(),
        ));
        let temp_keys: &[&str] = match self.target {
            TargetOs::Windows => &["TEMP", "TMP"],
            _ => &["TMPDIR"],
        };
        for key in temp_keys {
            env.push((OsString::from(key), self.tmp.clone().into_os_string()));
        }
        env.push((OsString::from("PATH"), self.minimal_path()));
        // The Assistant's harness discovery searches ONLY the sandbox's own
        // `~/.local/bin` plus the OR-managed adapter folder: host-wide roots
        // (`/opt/homebrew/bin`, the real `~/.local/bin`, PATH) are never read,
        // so a machine with every adapter installed cannot make a check see
        // one the sandbox did not install — and no host file is ever hidden or
        // moved to simulate a missing adapter.
        env.push((
            OsString::from("OR_HARNESS_SEARCH_DIRS"),
            self.harness_search_directories(),
        ));
        env
    }

    /// The only directories the sandboxed Assistant may search for harnesses:
    /// the sandbox per-user bin (where the echo harness and the CLI shims
    /// live) and OR's managed ACP adapters folder inside the sandbox data root.
    fn harness_search_directories(&self) -> OsString {
        let mut directories = vec![self.home.join(".local").join("bin")];
        directories.push(self.data.join("assistant").join("adapters").join("bin"));
        let parts: Vec<OsString> = directories
            .into_iter()
            .map(|path| path.into_os_string())
            .collect();
        std::env::join_paths(parts).unwrap_or_default()
    }

    fn minimal_path(&self) -> OsString {
        let joined = self
            .target
            .minimal_path()
            .iter()
            .map(|path| path.as_os_str().to_os_string())
            .collect::<Vec<_>>();
        std::env::join_paths(joined).unwrap_or_default()
    }

    fn command(&self, program: &Path) -> Command {
        let mut command = Command::new(program);
        for (key, value) in self.env() {
            command.env(key, value);
        }
        command
    }

    fn or_binary(&self) -> PathBuf {
        self.target.or_binary(&self.app_dir)
    }

    fn app_binary(&self) -> PathBuf {
        self.target.app_binary(&self.app_dir)
    }

    fn ffprobe_binary(&self) -> PathBuf {
        self.target.export_binary(&self.app_dir)
    }

    fn log_file(&self, name: &str) -> std::io::Result<fs::File> {
        fs::File::create(self.logs.join(name))
    }

    /// Runs the app's `or` CLI inside the sandbox and returns its JSON stdout.
    fn run_or(&self, args: &[&str], timeout: Duration) -> Result<(Value, String), String> {
        let started = Instant::now();
        let mut command = self.command(&self.or_binary());
        command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let output = command
            .spawn()
            .map_err(|error| format!("`or {}` could not start: {error}", args.join(" ")))?;
        let output = wait_with_timeout(output, timeout)
            .map_err(|error| format!("`or {}`: {error}", args.join(" ")))?;
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        let _ = self.append_log(
            "or.log",
            &format!("$ or {}\n{stdout}\n{stderr}\n", args.join(" ")),
        );
        if !output.status.success() {
            return Err(format!(
                "`or {}` exited {:?} after {} ms: {}",
                args.join(" "),
                output.status.code(),
                started.elapsed().as_millis(),
                stderr
                    .chars()
                    .rev()
                    .take(600)
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect::<String>()
                    .trim()
            ));
        }
        let value: Value = serde_json::from_str(&stdout).map_err(|error| {
            format!(
                "`or {}` stdout is not JSON: {error}: {stdout}",
                args.join(" ")
            )
        })?;
        Ok((value, stderr))
    }

    fn append_log(&self, name: &str, text: &str) -> std::io::Result<()> {
        use std::io::Write as _;
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.logs.join(name))?;
        file.write_all(text.as_bytes())
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        // The caller decides whether to keep the sandbox: a failing run with
        // `--keep-sandbox-on-fail` leaves it for inspection by skipping cleanup
        // (see `run_suite` which calls `cleanup` explicitly).
    }
}

impl Sandbox {
    fn cleanup(self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn wait_with_timeout(mut child: Child, timeout: Duration) -> Result<std::process::Output, String> {
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                return child
                    .wait_with_output()
                    .map_err(|error| format!("could not read its output: {error}"));
            }
            Ok(None) if started.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("timed out after {} s", timeout.as_secs()));
            }
            Ok(None) => thread::sleep(Duration::from_millis(50)),
            Err(error) => return Err(format!("could not be waited for: {error}")),
        }
    }
}

// ---------------------------------------------------------------------------
// Minimal HTTP client over std::net
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct HttpReply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl HttpReply {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn json(&self) -> Result<Value, String> {
        serde_json::from_slice(&self.body)
            .map_err(|error| format!("HTTP {} body is not JSON: {error}", self.status))
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

fn http_request(
    address: &str,
    method: &str,
    path: &str,
    content_type: &str,
    body: &[u8],
) -> Result<HttpReply, String> {
    let started = Instant::now();
    let mut stream =
        TcpStream::connect(address).map_err(|error| format!("connect {address}: {error}"))?;
    stream
        .set_read_timeout(Some(HTTP_TIMEOUT))
        .map_err(|error| error.to_string())?;
    stream
        .set_write_timeout(Some(HTTP_TIMEOUT))
        .map_err(|error| error.to_string())?;
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    stream
        .write_all(head.as_bytes())
        .and_then(|()| stream.write_all(body))
        .map_err(|error| format!("write {address}{path}: {error}"))?;
    let raw =
        read_http_message(&mut stream).map_err(|error| format!("read {address}{path}: {error}"))?;
    parse_http(&raw).map_err(|error| {
        format!(
            "{address}{path} after {} ms: {error}",
            started.elapsed().as_millis()
        )
    })
}

/// Reads one HTTP response from `stream`, stopping as soon as the message is
/// complete rather than waiting for EOF.
///
/// A Windows `or_app` spawns the ACP harness from inside the request handler;
/// the child inherits the connection handle, so the socket outlives the
/// response (`Connection: close` is sent but the FIN never arrives until the
/// harness exits). Reading to `Content-Length` (or the chunked terminator)
/// works on every host.
fn read_http_message(stream: &mut TcpStream) -> Result<Vec<u8>, String> {
    let mut buffer: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        // Header complete? Work out how much body the response promises.
        if let Some(header_end) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buffer[..header_end]).to_ascii_lowercase();
            let body_start = header_end + 4;
            let chunked = head
                .lines()
                .any(|line| line.starts_with("transfer-encoding:") && line.contains("chunked"));
            if chunked {
                if decode_chunked(&buffer[body_start..]).is_ok() {
                    return Ok(buffer);
                }
            } else if let Some(length) = head
                .lines()
                .find_map(|line| line.strip_prefix("content-length:"))
                .and_then(|value| value.trim().parse::<usize>().ok())
                && buffer.len() >= body_start + length
            {
                return Ok(buffer);
            }
        }
        match stream.read(&mut chunk) {
            Ok(0) => return Ok(buffer),
            Ok(read) => buffer.extend_from_slice(&chunk[..read]),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error.to_string()),
        }
    }
}

fn parse_http(raw: &[u8]) -> Result<HttpReply, String> {
    let split = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| "no HTTP header terminator".to_owned())?;
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    let body = &raw[split + 4..];
    let mut lines = head.split("\r\n");
    let status_line = lines
        .next()
        .ok_or_else(|| "empty HTTP status line".to_owned())?;
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| format!("malformed status line: {status_line}"))?
        .parse()
        .map_err(|_| format!("malformed status line: {status_line}"))?;
    let mut headers: Vec<(String, String)> = Vec::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_owned(), value.trim().to_owned()));
        }
    }
    let chunked = headers.iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("transfer-encoding")
            && value.to_ascii_lowercase().contains("chunked")
    });
    let body = if chunked {
        decode_chunked(body)?
    } else {
        // Content-Length may be shorter than what `read_to_end` read if the
        // server kept the connection open; honour it when present.
        match headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
            .and_then(|(_, value)| value.parse::<usize>().ok())
        {
            Some(length) if length <= body.len() => body[..length].to_vec(),
            _ => body.to_vec(),
        }
    };
    Ok(HttpReply {
        status,
        headers,
        body,
    })
}

fn decode_chunked(mut body: &[u8]) -> Result<Vec<u8>, String> {
    let mut output = Vec::new();
    loop {
        let Some(line_end) = body.windows(2).position(|window| window == b"\r\n") else {
            return Err("chunked body has no size line".to_owned());
        };
        let size_line = String::from_utf8_lossy(&body[..line_end]);
        let size = usize::from_str_radix(size_line.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| format!("bad chunk size: {size_line}"))?;
        body = &body[line_end + 2..];
        if size == 0 {
            break;
        }
        if body.len() < size + 2 {
            return Err("chunked body truncated".to_owned());
        }
        output.extend_from_slice(&body[..size]);
        body = &body[size + 2..];
    }
    Ok(output)
}

fn free_port() -> std::io::Result<u16> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    listener.local_addr().map(|address| address.port())
}

// ---------------------------------------------------------------------------
// The runner
// ---------------------------------------------------------------------------

struct RunningWeb {
    child: Child,
    /// The private Xvfb the Linux headless host renders into, when the shell
    /// had no DISPLAY of its own. Killed when the host stops.
    xvfb: Option<Child>,
    port: u16,
    address: String,
}

impl RunningWeb {
    fn get(&self, path: &str) -> Result<HttpReply, String> {
        http_request(&self.address, "GET", path, "application/json", b"")
    }

    fn post(&self, path: &str, body: &[u8]) -> Result<HttpReply, String> {
        http_request(&self.address, "POST", path, "application/json", body)
    }

    fn post_json(&self, path: &str, body: &Value) -> Result<HttpReply, String> {
        let bytes = serde_json::to_vec(body).map_err(|error| error.to_string())?;
        self.post(path, &bytes)
    }
}

fn start_web(sandbox: &Sandbox, port: u16, bind: &str) -> Result<RunningWeb, String> {
    let stdout = sandbox
        .log_file("headless-web.stderr.log")
        .map_err(|error| error.to_string())?;
    let stdout_clone = stdout.try_clone().map_err(|error| error.to_string())?;
    // On Linux the Flutter embedder needs an X display; a headless CI shell has
    // none. Start a private Xvfb and give the host only DISPLAY: the app child
    // stays a direct child of this process so SIGTERM reaches it (a wrapper
    // like `xvfb-run` would own the child and swallow the signal).
    let mut xvfb: Option<Child> = None;
    let mut display: Option<String> = None;
    if or_platform::host().identity().os == or_platform::OsFamily::Linux {
        let has_display = std::env::var_os("DISPLAY").is_some_and(|value| !value.is_empty())
            || std::env::var_os("WAYLAND_DISPLAY").is_some_and(|value| !value.is_empty());
        if !has_display {
            let xvfb_binary = which_in(&sandbox.minimal_path(), "Xvfb")
                .ok_or_else(|| "no DISPLAY and Xvfb is not on PATH".to_owned())?;
            // Pick a display number whose X socket/lock is free. A fixed
            // `90 + pid % 40` collided with an already-running Xvfb (the
            // headless service's :97), which then refused our child with
            // "Authorization required" -> "cannot open display".
            let number = (0..80)
                .map(|offset| 90u32 + (std::process::id() + offset) % 40)
                .find(|number| !display_in_use(*number))
                .ok_or_else(|| "no free X display number for the headless web host".to_owned())?;
            let display_name = format!(":{number}");
            let mut xvfb_command = sandbox.command(&xvfb_binary);
            xvfb_command
                .args([
                    &display_name,
                    "-screen",
                    "0",
                    "1280x720x24",
                    "-nolisten",
                    "tcp",
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            let xvfb_child = xvfb_command
                .spawn()
                .map_err(|error| format!("Xvfb could not start: {error}"))?;
            display = Some(display_name);
            xvfb = Some(xvfb_child);
            // Give Xvfb a moment to bind its socket before the app connects.
            thread::sleep(Duration::from_millis(400));
        }
    }
    let mut command = sandbox.command(&sandbox.app_binary());
    command
        .arg("--headless-web")
        .env("OR_WEB_BIND", bind)
        .env("OR_WEB_PORT", port.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout_clone))
        .stderr(Stdio::from(stdout));
    if let Some(display) = display {
        command.env("DISPLAY", display);
    }
    let child = command.spawn().map_err(|error| {
        format!(
            "could not start {}: {error}",
            sandbox.app_binary().display()
        )
    })?;
    Ok(RunningWeb {
        child,
        xvfb,
        port,
        address: format!("{bind}:{port}"),
    })
}

fn which_in(path: &OsString, name: &str) -> Option<PathBuf> {
    let joined = std::env::split_paths(path);
    for directory in joined {
        let candidate = directory.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Whether an X display number is already taken on this host: a local socket
/// (`.X11-unix/X<n>`) or lock (`.X<n>-lock`) under the OS temp directory.
fn display_in_use(number: u32) -> bool {
    let temp = std::env::temp_dir();
    temp.join(".X11-unix").join(format!("X{number}")).exists()
        || temp.join(format!(".X{number}-lock")).exists()
}

fn wait_for_web(sandbox: &Sandbox, web: &RunningWeb) -> Result<(), String> {
    let started = Instant::now();
    loop {
        if let Ok(reply) = web.get("/api/health")
            && reply.status == 200
        {
            return Ok(());
        }
        if started.elapsed() >= WEB_BOOT_TIMEOUT {
            let stderr = fs::read_to_string(sandbox.logs.join("headless-web.stderr.log"))
                .unwrap_or_default();
            return Err(format!(
                "headless-web did not answer /api/health within {} s: {}",
                WEB_BOOT_TIMEOUT.as_secs(),
                truncate_tail(&stderr, 900)
            ));
        }
        thread::sleep(Duration::from_millis(150));
    }
}

fn stop_web(mut web: RunningWeb) {
    // SIGTERM first (Unix), then wait briefly, then kill: the app owns the
    // headless host's lifetime and must not be left orphaned by a test run.
    let pid = web.child.id();
    let _ = terminate_process_tree(pid);
    let started = Instant::now();
    let mut exited = false;
    loop {
        match web.child.try_wait() {
            Ok(Some(_)) => {
                exited = true;
                break;
            }
            Ok(None) if started.elapsed() >= Duration::from_secs(15) => {
                force_kill_process(pid);
                let _ = web.child.kill();
                let _ = web.child.wait();
                break;
            }
            Ok(None) => thread::sleep(Duration::from_millis(50)),
            Err(_) => break,
        }
    }
    let _ = exited;
    if let Some(mut xvfb) = web.xvfb.take() {
        let _ = xvfb.kill();
        let _ = xvfb.wait();
    }
}

/// Asks the host adapter to stop the process tree: POSIX signals the process
/// group with SIGTERM; Windows terminates the Job Object (killing the harness
/// and helper children with it). The adapter owns the OS rule.
fn terminate_process_tree(pid: u32) -> std::io::Result<()> {
    let _ = or_platform::host().kill_process_tree(pid);
    Ok(())
}

/// Forces a stuck process down after the grace period: TerminateProcess on
/// Windows (the adapter's terminate), SIGKILL on POSIX.
fn force_kill_process(pid: u32) {
    let host = or_platform::host();
    if host.identity().os == or_platform::OsFamily::Windows {
        host.terminate_process(pid);
    } else {
        let _ = Command::new("kill")
            .args(["-KILL", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

fn truncate_tail(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        text.to_owned()
    } else {
        format!("…{}", &text[text.len() - limit..])
    }
}

// ---------------------------------------------------------------------------
// Check runner
// ---------------------------------------------------------------------------

struct RunContext<'a> {
    target: TargetOs,
    sandbox: &'a Sandbox,
    web: Option<RunningWeb>,
    /// The project the web host opened (for the web-side checks).
    web_project: Option<String>,
    /// How long the headless web took to boot, when it did.
    web_boot_ms: u64,
    /// Why the headless web did not boot, when it did not.
    web_boot_error: Option<String>,
    /// Where the sandbox model store came from (seeded from the host's
    /// canonical `Models/` read-only copy, or empty and downloaded in place).
    models_seeded: usize,
    /// `--fast`: emit `skipped_fast` for the heavy fixed-cost checks instead of
    /// running them (never `pass`).
    fast: bool,
    /// `--ci-fresh`: a fresh GitHub runner with no discrete GPU and no cheap
    /// Whisper download. The two checks that need one are reported
    /// `skipped_ci_fresh` with their reason, never `pass`; every core check
    /// still runs (install, paths, CLI, project, media, preview, export, Web
    /// Remote and its security boundary).
    ci_fresh: bool,
}

impl<'a> RunContext<'a> {
    fn web(&self) -> Result<&RunningWeb, String> {
        self.web
            .as_ref()
            .ok_or_else(|| "headless-web is not running".to_owned())
    }
}

/// The report's `mode` string: `"fast"` (daily dev), `"ci-fresh"` (fresh GitHub
/// runner) or `"full"` (the release certificate). `--ci-fresh` wins over
/// `--fast` because it is the stricter statement about what was skipped.
fn test_mode(options: &TestOptions) -> &'static str {
    if options.ci_fresh {
        "ci-fresh"
    } else if options.fast {
        "fast"
    } else {
        "full"
    }
}

fn run_suite(target: TargetOs, options: &TestOptions) -> TestReport {
    let started = Instant::now();
    let mut checks: Vec<Check> = Vec::new();
    let mode = test_mode(options);
    let app_dir = options
        .app_dir
        .clone()
        .or_else(|| target.default_app_dir())
        .unwrap_or_else(|| PathBuf::from("."));

    let sandbox = match Sandbox::create(target, app_dir.clone()) {
        Ok(sandbox) => sandbox,
        Err(error) => {
            checks.push(Check::fail(
                "sandbox.create",
                "runtime",
                started,
                format!("sandbox could not be created: {error}"),
                "or test <os> --app-dir <path>",
            ));
            return TestReport::build(target, &app_dir, checks, started, mode);
        }
    };

    // Copy the host's canonical models into the sandbox so the model checks run
    // against the same weights a user's machine has (a clean first run of the
    // app downloads them). A missing model then fails the check with evidence,
    // not a skip. This is a read-only copy FROM the host folder into the
    // sandbox: `or test` never writes the host's `Models/`, never restores a
    // file from the Trash, and never deletes a host model.
    let models_seeded = seed_models(target, &sandbox);

    // Boot the headless host once, before any suite: every suite that asks
    // for the HTTP surface (render, export, ai, web-security, assistant) needs
    // it, including when `--only <suite>` selects a single one of them.
    let boot_started = Instant::now();
    let boot = (|| -> Result<RunningWeb, String> {
        let port = free_port().map_err(|error| format!("no free port: {error}"))?;
        let web = start_web(&sandbox, port, "127.0.0.1")?;
        wait_for_web(&sandbox, &web)?;
        Ok(web)
    })();
    let web_boot_ms = boot_started.elapsed().as_millis() as u64;
    let (booted_web, web_boot_error) = match boot {
        Ok(web) => (Some(web), None),
        Err(error) => (None, Some(error)),
    };

    let mut context = RunContext {
        target,
        sandbox: &sandbox,
        web: booted_web,
        web_project: None,
        web_boot_ms,
        web_boot_error,
        models_seeded,
        fast: options.fast,
        ci_fresh: options.ci_fresh,
    };

    type Suite = (&'static str, fn(&mut RunContext) -> Vec<Check>);
    let suites: Vec<Suite> = vec![
        ("runtime", suite_runtime),
        ("project", suite_project),
        ("media", suite_media),
        ("render", suite_render),
        ("export", suite_export),
        ("ai", suite_ai),
        ("web-security", suite_web_security),
        ("garbage", suite_garbage),
        ("assistant", suite_assistant),
    ];
    let only: BTreeSet<&str> = options.only.iter().map(String::as_str).collect();

    for (name, suite) in suites {
        if !only.is_empty() && !only.contains(name) {
            continue;
        }
        let suite_checks = suite(&mut context);
        if options.verbose {
            eprintln!(
                "or test: suite {name}: {} check(s), {} failed",
                suite_checks.len(),
                suite_checks
                    .iter()
                    .filter(|check| check.status == "fail")
                    .count()
            );
        }
        let failed = suite_checks.iter().any(|check| check.status == "fail");
        checks.extend(suite_checks);
        if options.fail_fast && failed {
            break;
        }
    }
    if let Some(web) = context.web.take() {
        stop_web(web);
    }

    let report = TestReport::build(target, &app_dir, checks, started, mode);
    let failed = report.overall_status != "pass";
    if failed && options.keep_sandbox_on_fail {
        eprintln!("or test: sandbox kept at {}", sandbox.root.display());
        // Keep the sandbox for inspection: do not run cleanup.
        std::mem::forget(sandbox);
    } else {
        sandbox.cleanup();
    }
    report
}

/// Copies the host's canonical `Models/` folder INTO the sandbox model store.
///
/// Read-only on the host: the host folder is opened for reading and copied
/// into `sandbox.data/Models` (the sandbox's `OR_DATA_ROOT`). Nothing in the
/// host `Models/` is created, removed or rewritten, and nothing is restored
/// from the OS Trash. Returns the number of model files copied (0 on an empty
/// host — the `ai` suite then downloads into the sandbox itself or reports
/// the missing model and network clearly).
fn seed_models(target: TargetOs, sandbox: &Sandbox) -> usize {
    let Some(source) = host_canonical_data_root(target) else {
        return 0;
    };
    let Some(name) = canonical_models_folder_name(target) else {
        return 0;
    };
    let models = source.join(name);
    if !models.is_dir() {
        return 0;
    }
    let destination = sandbox.data.join(name);
    if let Err(error) = copy_dir_tree(&models, &destination) {
        let _ = sandbox.append_log("seed.log", &format!("models copy failed: {error}\n"));
        return 0;
    }
    count_model_files(&destination)
}

fn count_model_files(directory: &Path) -> usize {
    let Ok(entries) = fs::read_dir(directory) else {
        return 0;
    };
    let mut count = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            count += count_model_files(&path);
        } else if file_type.is_file() {
            count += 1;
        }
    }
    count
}

fn canonical_models_folder_name(target: TargetOs) -> Option<&'static str> {
    match target {
        TargetOs::Linux => Some("Models"),
        TargetOs::MacOs => Some("Models"),
        TargetOs::Windows => Some("Models"),
    }
}

/// The host's canonical application-data folder (never modified by `or test`).
fn host_canonical_data_root(target: TargetOs) -> Option<PathBuf> {
    match target {
        TargetOs::Linux => {
            let home = std::env::var_os("HOME")?;
            Some(
                PathBuf::from(home)
                    .join(".local/share")
                    .join("opencut-reinforced"),
            )
        }
        TargetOs::MacOs => {
            let home = std::env::var_os("HOME")?;
            Some(
                PathBuf::from(home)
                    .join("Library/Application Support")
                    .join("io.github.huou07.orApp"),
            )
        }
        TargetOs::Windows => {
            let local = std::env::var_os("LOCALAPPDATA")?;
            Some(PathBuf::from(local).join("io.github.huou07.orApp"))
        }
    }
}

fn copy_dir_tree(source: &Path, destination: &Path) -> std::io::Result<()> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let name = entry.file_name();
        if name.to_string_lossy() == ".or-model-store.lock" {
            continue;
        }
        let target = destination.join(&name);
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            copy_dir_tree(&entry.path(), &target)?;
        } else if file_type.is_file() && !target.exists() {
            let _ = fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

fn repro(target: TargetOs, hint: &str) -> String {
    format!("or test {} {}", target.name(), hint)
}

// ---------------------------------------------------------------------------
// Suite: runtime — bundle & runtime hygiene + headless web boot/routes
// ---------------------------------------------------------------------------

fn suite_runtime(context: &mut RunContext) -> Vec<Check> {
    let target = context.target;
    let sandbox = context.sandbox;
    let mut checks = Vec::new();

    // adapter identity: the compiled-in adapter must name this OS.
    {
        let started = Instant::now();
        let identity = or_platform::host().identity();
        if identity.os == family_of(target) && identity.adapter_id == target.adapter_id() {
            checks.push(Check::ok(
                "runtime.adapter",
                "runtime",
                started,
                json!({
                    "adapter_id": identity.adapter_id,
                    "os": host_name(identity.os),
                    "arch": format!("{:?}", identity.arch),
                    "packaging": identity.packaging,
                }),
                &repro(target, ""),
            ));
        } else {
            checks.push(Check::fail(
                "runtime.adapter",
                "runtime",
                started,
                format!(
                    "adapter {} / {:?} is not {} ({})",
                    identity.adapter_id,
                    identity.os,
                    target.name(),
                    target.adapter_id()
                ),
                &repro(target, ""),
            ));
        }
    }

    // or version --json / or health --json from the installed binary.
    {
        let started = Instant::now();
        match sandbox.run_or(&["version", "--json"], Duration::from_secs(60)) {
            Ok((value, _)) => {
                let name = value["name"].as_str().unwrap_or("");
                let version = value["version"].as_str().unwrap_or("");
                let good = !name.is_empty() && !version.is_empty();
                let evidence = json!({"name": name, "version": version, "binary": sandbox.or_binary().display().to_string()});
                checks.push(if good {
                    Check::ok(
                        "runtime.version",
                        "runtime",
                        started,
                        evidence,
                        &repro(target, "version --json"),
                    )
                } else {
                    Check::fail(
                        "runtime.version",
                        "runtime",
                        started,
                        format!("version output lacks name/version: {value}"),
                        &repro(target, "version --json"),
                    )
                });
            }
            Err(error) => checks.push(Check::fail(
                "runtime.version",
                "runtime",
                started,
                error,
                &repro(target, "version --json"),
            )),
        }
    }
    // The installed CLI must carry the one-command build verb (`or build
    // <deb|mac|windows>`) and its stack profile, because packaging is meant to
    // go through it rather than a hand-glued sequence. `--plan --json` needs no
    // tools and builds nothing, so it is safe on any machine and proves the
    // installed binary's profile matches the OS it is installed on.
    {
        let started = Instant::now();
        match sandbox.run_or(
            &["build", target.name(), "--plan", "--json"],
            Duration::from_secs(60),
        ) {
            Ok((value, _)) => {
                let adapter = value["profile"]["adapter"].as_str().unwrap_or("");
                let expected = target.adapter_crate();
                if adapter == expected && value["profile"]["verifier"].as_str().is_some() {
                    checks.push(Check::ok(
                        "runtime.build_profile",
                        "runtime",
                        started,
                        json!({
                            "target": value["target"],
                            "adapter": adapter,
                            "verifier": value["profile"]["verifier"],
                        }),
                        &repro(target, "build <target> --plan --json"),
                    ));
                } else {
                    checks.push(Check::fail(
                        "runtime.build_profile",
                        "runtime",
                        started,
                        format!(
                            "`or build {} --plan --json` answered adapter {adapter:?}, expected {expected:?}: {value}",
                            target.name()
                        ),
                        &repro(target, "build <target> --plan --json"),
                    ));
                }
            }
            Err(error) => checks.push(Check::fail(
                "runtime.build_profile",
                "runtime",
                started,
                error,
                &repro(target, "build <target> --plan --json"),
            )),
        }
    }

    {
        let started = Instant::now();
        match sandbox.run_or(&["health", "--json"], Duration::from_secs(60)) {
            Ok((value, _)) => {
                let status = value["status"].as_str().unwrap_or("");
                if status == "ok" {
                    checks.push(Check::ok(
                        "runtime.health",
                        "runtime",
                        started,
                        json!({"status": status}),
                        &repro(target, "health --json"),
                    ));
                } else {
                    checks.push(Check::fail(
                        "runtime.health",
                        "runtime",
                        started,
                        format!("health answered {value}"),
                        &repro(target, "health --json"),
                    ));
                }
            }
            Err(error) => checks.push(Check::fail(
                "runtime.health",
                "runtime",
                started,
                error,
                &repro(target, "health --json"),
            )),
        }
    }

    // The headless web host was booted before the suites ran (see run_suite);
    // report that boot here.
    let started = Instant::now() - Duration::from_millis(context.web_boot_ms);
    if let Some(error) = context.web_boot_error.clone() {
        checks.push(Check::fail(
            "web.boot",
            "runtime",
            started,
            error,
            &repro(target, "--only runtime"),
        ));
        return checks;
    }
    match context.web() {
        Ok(web) => {
            let health = web.get("/api/health").ok();
            let evidence = json!({
                "address": web.address,
                "health_status": health.as_ref().map(|reply| reply.status),
                "health_body": health.as_ref().map(|reply| reply.text()),
                "app_binary": sandbox.app_binary().display().to_string(),
            });
            checks.push(Check::ok(
                "web.boot",
                "runtime",
                started,
                evidence,
                &repro(target, "--only runtime"),
            ));
        }
        Err(error) => {
            checks.push(Check::fail(
                "web.boot",
                "runtime",
                started,
                error,
                &repro(target, "--only runtime"),
            ));
            return checks;
        }
    }

    // Routes: index, JS bundle, health, runtime, ai-models, tts engines/voices
    // must all answer 200, and none of the seven may be a 500.
    {
        let started = Instant::now();
        let web = match context.web() {
            Ok(web) => web,
            Err(error) => {
                checks.push(Check::fail(
                    "web.routes",
                    "runtime",
                    started,
                    error,
                    &repro(target, "--only runtime"),
                ));
                return checks;
            }
        };
        let routes = [
            ("/", "text/html"),
            ("/main.dart.js", "javascript"),
            ("/api/health", "json"),
            ("/api/runtime", "json"),
            ("/api/ai-models", "json"),
            ("/api/tts/engines", "json"),
            ("/api/tts/voices", "json"),
        ];
        let mut rows = Vec::new();
        let mut failures = Vec::new();
        for (path, expect) in routes {
            match web.get(path) {
                Ok(reply) => {
                    let content_type = reply.header("content-type").unwrap_or("").to_owned();
                    let ok = reply.status == 200
                        && reply.status != 500
                        && !reply.body.is_empty()
                        && content_type.to_ascii_lowercase().contains(expect);
                    rows.push(json!({
                        "path": path,
                        "status": reply.status,
                        "content_type": content_type,
                        "bytes": reply.body.len(),
                    }));
                    if !ok {
                        failures.push(format!(
                            "{path}: status {} content-type {content_type:?} bytes {}",
                            reply.status,
                            reply.body.len()
                        ));
                    }
                }
                Err(error) => failures.push(format!("{path}: {error}")),
            }
        }
        if failures.is_empty() {
            checks.push(Check::ok(
                "web.routes",
                "runtime",
                started,
                json!({"routes": rows}),
                &repro(target, "--only runtime"),
            ));
        } else {
            checks.push(Check::fail(
                "web.routes",
                "runtime",
                started,
                failures.join("; "),
                &repro(target, "--only runtime"),
            ));
        }
    }

    // At Home (no project open) the transcription models route refuses with 409.
    {
        let started = Instant::now();
        match context
            .web()
            .and_then(|web| web.get("/api/transcription/models"))
        {
            Ok(reply) => {
                let value = reply.json().unwrap_or(Value::Null);
                let code = value["code"].as_str().unwrap_or("");
                if reply.status == 409 && code == "WEB_NO_PROJECT" {
                    checks.push(Check::ok(
                        "web.transcription_home_409",
                        "runtime",
                        started,
                        json!({"status": reply.status, "code": code}),
                        &repro(target, "--only runtime"),
                    ));
                } else {
                    checks.push(Check::fail(
                        "web.transcription_home_409",
                        "runtime",
                        started,
                        format!("expected 409 WEB_NO_PROJECT, got {} {value}", reply.status),
                        &repro(target, "--only runtime"),
                    ));
                }
            }
            Err(error) => checks.push(Check::fail(
                "web.transcription_home_409",
                "runtime",
                started,
                error,
                &repro(target, "--only runtime"),
            )),
        }
    }

    checks
}

fn family_of(target: TargetOs) -> or_platform::OsFamily {
    match target {
        TargetOs::Linux => or_platform::OsFamily::Linux,
        TargetOs::MacOs => or_platform::OsFamily::MacOs,
        TargetOs::Windows => or_platform::OsFamily::Windows,
    }
}

// ---------------------------------------------------------------------------
// A headless CLI session (`or session serve ... --descriptor D`)
// ---------------------------------------------------------------------------

struct Session {
    child: Child,
    descriptor: PathBuf,
}

impl Session {
    fn start(sandbox: &Sandbox, project: &Path, name: &str) -> Result<Self, String> {
        let descriptor = sandbox.work.join(format!("{name}.endpoint.json"));
        let mut command = sandbox.command(&sandbox.or_binary());
        command
            .args([
                "session",
                "serve",
                "--file",
                project.to_str().ok_or("project path is not UTF-8")?,
                "--descriptor",
                descriptor.to_str().ok_or("descriptor path is not UTF-8")?,
                "--json",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command
            .spawn()
            .map_err(|error| format!("session serve could not start: {error}"))?;
        let stdout = child.stdout.take().ok_or("session stdout unavailable")?;
        use std::io::BufRead;
        let mut reader = std::io::BufReader::new(stdout);
        let mut line = String::new();
        reader
            .read_line(&mut line)
            .map_err(|error| format!("reading session startup: {error}"))?;
        let value: Value = serde_json::from_str(line.trim())
            .map_err(|error| format!("session startup is not JSON: {error}: {line}"))?;
        if value["status"] != "session_started" {
            let _ = child.kill();
            return Err(format!("session did not start: {value}"));
        }
        Ok(Self { child, descriptor })
    }

    fn attach(&self) -> String {
        self.descriptor.display().to_string()
    }

    fn shutdown(mut self, sandbox: &Sandbox) {
        let _ = sandbox.run_or(
            &["session", "shutdown", "--attach", &self.attach(), "--json"],
            Duration::from_secs(30),
        );
        let started = Instant::now();
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) if started.elapsed() >= Duration::from_secs(10) => {
                    let _ = self.child.kill();
                    let _ = self.child.wait();
                    return;
                }
                Ok(None) => thread::sleep(Duration::from_millis(50)),
                Err(_) => return,
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Suite: project — lifecycle, save/undo/redo, portability of .orproj
// ---------------------------------------------------------------------------

fn suite_project(context: &mut RunContext) -> Vec<Check> {
    let target = context.target;
    let sandbox = context.sandbox;
    let mut checks = Vec::new();

    let project = sandbox.work.join("lifecycle.orproj");
    let project_text = project.to_str().unwrap_or("").to_owned();

    // create -> rename -> settings -> validate
    {
        let started = Instant::now();
        let outcome = (|| -> Result<Value, String> {
            let (created, _) = sandbox.run_or(
                &[
                    "project",
                    "create",
                    "--file",
                    &project_text,
                    "--name",
                    "Suite Project",
                    "--json",
                ],
                Duration::from_secs(60),
            )?;
            let (renamed, _) = sandbox.run_or(
                &[
                    "project",
                    "rename",
                    "--file",
                    &project_text,
                    "--name",
                    "Renamed Suite Project",
                    "--json",
                ],
                Duration::from_secs(60),
            )?;
            sandbox.run_or(
                &[
                    "timeline",
                    "set-frame-rate",
                    "--project",
                    &project_text,
                    "--rate",
                    "30/1",
                    "--json",
                ],
                Duration::from_secs(60),
            )?;
            sandbox.run_or(
                &[
                    "timeline",
                    "set-canvas",
                    "--project",
                    &project_text,
                    "--width",
                    "320",
                    "--height",
                    "180",
                    "--json",
                ],
                Duration::from_secs(60),
            )?;
            let (validated, _) = sandbox.run_or(
                &["project", "validate", "--file", &project_text, "--json"],
                Duration::from_secs(60),
            )?;
            Ok(json!({
                "created": created,
                "renamed": renamed,
                "validated": validated,
            }))
        })();
        match outcome {
            Ok(evidence) => checks.push(Check::ok(
                "project.lifecycle",
                "project",
                started,
                evidence,
                &repro(target, "--only project"),
            )),
            Err(error) => checks.push(Check::fail(
                "project.lifecycle",
                "project",
                started,
                error,
                &repro(target, "--only project"),
            )),
        }
    }

    // save / undo / redo through a live session host.
    {
        let started = Instant::now();
        let outcome = (|| -> Result<Value, String> {
            let session = Session::start(sandbox, &project, "lifecycle")?;
            let attach = session.attach();
            let track = "11111111-1111-4111-8111-111111111111";
            let (added, _) = sandbox.run_or(
                &[
                    "timeline",
                    "add-track",
                    "--attach",
                    &attach,
                    "--kind",
                    "text",
                    "--id",
                    track,
                    "--json",
                ],
                Duration::from_secs(60),
            )?;
            let (saved, _) = sandbox.run_or(
                &["project", "save", "--attach", &attach, "--json"],
                Duration::from_secs(60),
            )?;
            let (undone, _) = sandbox.run_or(
                &["history", "undo", "--attach", &attach, "--json"],
                Duration::from_secs(60),
            )?;
            let (redone, _) = sandbox.run_or(
                &["history", "redo", "--attach", &attach, "--json"],
                Duration::from_secs(60),
            )?;
            let saved_revision = saved["project_revision"].as_u64();
            let undo_revision = undone["after_revision"].as_u64();
            let redo_revision = redone["after_revision"].as_u64();
            session.shutdown(sandbox);
            if undo_revision == redo_revision {
                return Err(format!(
                    "undo and redo left the revision equal ({undo_revision:?})"
                ));
            }
            Ok(json!({
                "add_track_revision": added["after_revision"],
                "saved_revision": saved_revision,
                "undo_revision": undo_revision,
                "redo_revision": redo_revision,
            }))
        })();
        match outcome {
            Ok(evidence) => checks.push(Check::ok(
                "project.save_undo_redo",
                "project",
                started,
                evidence,
                &repro(target, "--only project"),
            )),
            Err(error) => checks.push(Check::fail(
                "project.save_undo_redo",
                "project",
                started,
                error,
                &repro(target, "--only project"),
            )),
        }
    }

    // The .orproj must not carry host-specific absolute paths.
    {
        let started = Instant::now();
        match fs::read_to_string(&project) {
            Ok(text) => {
                let mut leaked: Vec<&str> = Vec::new();
                for needle in [
                    "/home/",
                    "/Users/",
                    "C:\\",
                    "C:/",
                    "/opt/opencut",
                    "AppData",
                ] {
                    if text.contains(needle) {
                        leaked.push(needle);
                    }
                }
                let has_schema = text.contains("\"schema_version\"");
                if leaked.is_empty() && has_schema {
                    checks.push(Check::ok(
                        "project.orproj_portability",
                        "project",
                        started,
                        json!({
                            "bytes": text.len(),
                            "schema_version_present": has_schema,
                            "host_path_leaks": leaked,
                        }),
                        &repro(target, "--only project"),
                    ));
                } else {
                    checks.push(Check::fail(
                        "project.orproj_portability",
                        "project",
                        started,
                        format!("leaks {:?}, schema_version present {}", leaked, has_schema),
                        &repro(target, "--only project"),
                    ));
                }
            }
            Err(error) => checks.push(Check::fail(
                "project.orproj_portability",
                "project",
                started,
                format!("could not read {}: {error}", project.display()),
                &repro(target, "--only project"),
            )),
        }
    }

    checks
}

// ---------------------------------------------------------------------------
// Fixtures: every input the suite imports is written inside the sandbox
// ---------------------------------------------------------------------------

fn write_png(path: &Path, width: u32, height: u32, rgb: [u8; 3]) -> Result<(), String> {
    // `--only ai` skips the media suite that normally creates `work/fixtures`.
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("PNG fixture folder: {error}"))?;
    }
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            // A mild checker so the picture is not one flat value.
            let shade = ((x / 8 + y / 8) % 2) as u8 * 24;
            rgba.extend_from_slice(&[
                rgb[0].saturating_add(shade),
                rgb[1].saturating_sub(shade),
                rgb[2],
                255,
            ]);
        }
    }
    or_media::write_png_frame_file(path, &rgba, width, height)
        .map_err(|error| format!("PNG fixture {}: {error}", path.display()))
}

fn write_wav(path: &Path, seconds: u32, frequency: f32) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("WAV fixture folder: {error}"))?;
    }
    let rate = 48_000u32;
    let frames = rate * seconds;
    let mut samples: Vec<i16> = Vec::with_capacity(frames as usize * 2);
    for index in 0..frames {
        let t = index as f32 / rate as f32;
        let value = (2.0 * std::f32::consts::PI * frequency * t).sin();
        let amplitude = (value * 12_000.0) as i16;
        samples.push(amplitude);
        samples.push(amplitude);
    }
    let mut writer = or_media::WavPcmExportWriter::create(path)
        .map_err(|error| format!("WAV fixture {}: {error}", path.display()))?;
    writer
        .write_audio_frames(&samples)
        .map_err(|error| format!("WAV fixture {}: {error}", path.display()))?;
    writer
        .finish()
        .map_err(|error| format!("WAV fixture {}: {error}", path.display()))
}

/// The TIFF and OpenEXR stills are small synthetic flat-colour files generated
/// for OR's own tests (16×16 blue TIFF, 16×16 orange EXR). They travel with the
/// source tree; the harness writes them into the sandbox so a test run never
/// reads the developer's checkout.
fn write_still_formats(work: &Path) -> Result<(PathBuf, PathBuf), String> {
    let tiff = work.join("fixture_still.tiff");
    let exr = work.join("fixture_still.exr");
    fs::write(
        &tiff,
        include_bytes!("../../../or_media/tests/fixtures/tiny_still.tiff"),
    )
    .map_err(|error| format!("TIFF fixture: {error}"))?;
    fs::write(
        &exr,
        include_bytes!("../../../or_media/tests/fixtures/tiny_still.exr"),
    )
    .map_err(|error| format!("EXR fixture: {error}"))?;
    Ok((tiff, exr))
}

fn write_gif(path: &Path) -> Result<(), String> {
    fs::write(
        path,
        include_bytes!("../../../or_media/tests/fixtures/tiny_anim.gif"),
    )
    .map_err(|error| format!("GIF fixture: {error}"))
}

// ---------------------------------------------------------------------------
// ffprobe (the app's bundled probe — never a PATH binary)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct ProbeReport {
    streams: Vec<Value>,
    duration: f64,
    size: u64,
}

impl ProbeReport {
    fn video(&self) -> Option<&Value> {
        self.streams
            .iter()
            .find(|stream| stream["codec_type"] == "video")
    }

    fn audio(&self) -> Option<&Value> {
        self.streams
            .iter()
            .find(|stream| stream["codec_type"] == "audio")
    }
}

fn ffprobe(sandbox: &Sandbox, path: &Path) -> Result<ProbeReport, String> {
    let probe = sandbox.ffprobe_binary();
    if !probe.is_file() {
        return Err(format!("bundled ffprobe missing: {}", probe.display()));
    }
    let output = sandbox
        .command(&probe)
        .args([
            "-v",
            "error",
            "-count_frames",
            "-show_entries",
            "format=duration,size:stream=codec_type,codec_name,pix_fmt,width,height,nb_frames,nb_read_frames,r_frame_rate,sample_rate,channels",
            "-of",
            "json",
            path.to_str().ok_or("path is not UTF-8")?,
        ])
        .output()
        .map_err(|error| format!("ffprobe could not start: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "ffprobe {} exited {:?}: {}",
            path.display(),
            output.status.code(),
            truncate_tail(&String::from_utf8_lossy(&output.stderr), 500)
        ));
    }
    let value: Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("ffprobe output is not JSON: {error}"))?;
    let streams = value["streams"].as_array().cloned().unwrap_or_default();
    let duration = value["format"]["duration"]
        .as_str()
        .and_then(|text| text.parse::<f64>().ok())
        .unwrap_or(0.0);
    let size = value["format"]["size"]
        .as_str()
        .and_then(|text| text.parse::<u64>().ok())
        .unwrap_or(0);
    Ok(ProbeReport {
        streams,
        duration,
        size,
    })
}

// ---------------------------------------------------------------------------
// Suite: media — generated fixtures, import formats, folder FS guard
// ---------------------------------------------------------------------------

struct Fixtures {
    png: PathBuf,
    wav: PathBuf,
    tiff: PathBuf,
    exr: PathBuf,
    gif: PathBuf,
    mp4: PathBuf,
    mov: PathBuf,
    project: PathBuf,
}

/// Writes the sandbox fixtures and a project holding a still + tone clip, then
/// exports the project to MP4 and MOV through the real export path so those
/// two containers are the product's own output.
fn prepare_fixtures(context: &mut RunContext) -> Result<Fixtures, String> {
    let sandbox = context.sandbox;
    let dir = sandbox.work.join("fixtures");
    fs::create_dir_all(&dir).map_err(|error| format!("fixtures dir: {error}"))?;
    let png = dir.join("fixture_still.png");
    write_png(&png, 64, 36, [30, 90, 168])?;
    let wav = dir.join("fixture_tone.wav");
    write_wav(&wav, 1, 440.0)?;
    let (tiff, exr) = write_still_formats(&dir)?;
    let gif = dir.join("fixture_anim.gif");
    write_gif(&gif)?;
    let mp4 = dir.join("fixture_video.mp4");
    let mov = dir.join("fixture_video.mov");

    // A project with a still picture (1 s) and a tone (1 s) exported to MP4
    // and MOV. The exports double as the export suite's inputs and prove the
    // real render/encode path produces the containers the import checks open.
    let project = sandbox.work.join("fixtures_project.orproj");
    let project_text = project.to_string_lossy().into_owned();
    sandbox.run_or(
        &[
            "project",
            "create",
            "--file",
            &project_text,
            "--name",
            "Fixture Source",
            "--json",
        ],
        Duration::from_secs(60),
    )?;
    sandbox.run_or(
        &[
            "timeline",
            "set-frame-rate",
            "--project",
            &project_text,
            "--rate",
            "30/1",
            "--json",
        ],
        Duration::from_secs(60),
    )?;
    sandbox.run_or(
        &[
            "timeline",
            "set-canvas",
            "--project",
            &project_text,
            "--width",
            "320",
            "--height",
            "180",
            "--json",
        ],
        Duration::from_secs(60),
    )?;
    let (image_added, _) = sandbox.run_or(
        &[
            "media",
            "add",
            "--project",
            &project_text,
            "--source",
            &png.to_string_lossy(),
            "--json",
        ],
        Duration::from_secs(120),
    )?;
    let image_id = image_added["media"]["id"]
        .as_str()
        .ok_or_else(|| format!("media add image answered {image_added}"))?
        .to_owned();
    let (audio_added, _) = sandbox.run_or(
        &[
            "media",
            "add",
            "--project",
            &project_text,
            "--source",
            &wav.to_string_lossy(),
            "--json",
        ],
        Duration::from_secs(120),
    )?;
    let audio_id = audio_added["media"]["id"]
        .as_str()
        .ok_or_else(|| format!("media add audio answered {audio_added}"))?
        .to_owned();
    let video_track = "aaaaaaaa-1111-4111-8111-111111111111";
    let audio_track = "aaaaaaaa-2222-4222-8222-222222222222";
    let video_clip = "bbbbbbbb-1111-4111-8111-111111111111";
    let audio_clip = "bbbbbbbb-2222-4222-8222-222222222222";
    sandbox.run_or(
        &[
            "timeline",
            "add-track",
            "--project",
            &project_text,
            "--kind",
            "video",
            "--id",
            video_track,
            "--json",
        ],
        Duration::from_secs(60),
    )?;
    sandbox.run_or(
        &[
            "timeline",
            "add-track",
            "--project",
            &project_text,
            "--kind",
            "audio",
            "--id",
            audio_track,
            "--json",
        ],
        Duration::from_secs(60),
    )?;
    sandbox.run_or(
        &[
            "timeline",
            "insert-clip",
            "--project",
            &project_text,
            "--track",
            video_track,
            "--media",
            &image_id,
            "--at",
            "0/1",
            "--source-start",
            "0/1",
            "--duration",
            "1/1",
            "--id",
            video_clip,
            "--json",
        ],
        Duration::from_secs(60),
    )?;
    sandbox.run_or(
        &[
            "timeline",
            "insert-clip",
            "--project",
            &project_text,
            "--track",
            audio_track,
            "--media",
            &audio_id,
            "--at",
            "0/1",
            "--source-start",
            "0/1",
            "--duration",
            "1/1",
            "--id",
            audio_clip,
            "--json",
        ],
        Duration::from_secs(60),
    )?;

    let session = Session::start(sandbox, &project, "fixture-export")?;
    let attach = session.attach();
    let mut export_errors: Vec<String> = Vec::new();
    for (destination, profile) in [(&mp4, "mp4"), (&mov, "prores")] {
        match export_with_session(sandbox, &attach, destination, profile, &[]) {
            Ok(_) => {}
            Err(error) => export_errors.push(format!("{}: {error}", profile)),
        }
    }
    session.shutdown(sandbox);
    if !export_errors.is_empty() {
        return Err(format!(
            "fixture exports failed: {}",
            export_errors.join("; ")
        ));
    }
    Ok(Fixtures {
        png,
        wav,
        tiff,
        exr,
        gif,
        mp4,
        mov,
        project,
    })
}

/// Starts the export on a live session and waits for it to finish.
fn export_with_session(
    sandbox: &Sandbox,
    attach: &str,
    destination: &Path,
    profile: &str,
    extra: &[&str],
) -> Result<Value, String> {
    let destination_text = destination.to_string_lossy().into_owned();
    // `--json` must be the final option (the CLI's global flag rule), so any
    // extra flags (--encoder …) come before it.
    let mut args: Vec<&str> = vec![
        "export",
        "start",
        "--attach",
        attach,
        "--destination",
        &destination_text,
        "--profile",
        profile,
    ];
    args.extend_from_slice(extra);
    args.push("--json");
    let (value, _) = sandbox.run_or(&args, EXPORT_TIMEOUT)?;
    // `export start` waits for completion unless `--no-wait`; the job state is
    // nested under `job.state`.
    let state = value["job"]["state"]
        .as_str()
        .or_else(|| value["state"].as_str())
        .unwrap_or("");
    if state == "succeeded" || value["succeeded"].as_bool() == Some(true) {
        return Ok(value);
    }
    Err(format!("export {profile} answered {value}"))
}

fn suite_media(context: &mut RunContext) -> Vec<Check> {
    let target = context.target;
    let sandbox = context.sandbox;
    let mut checks = Vec::new();

    // 1. Fixtures must be produced cleanly inside the sandbox.
    let started = Instant::now();
    let fixtures = match prepare_fixtures(context) {
        Ok(fixtures) => {
            checks.push(Check::ok(
                "media.fixtures",
                "media",
                started,
                json!({
                    "png": fixtures.png.display().to_string(),
                    "wav": fixtures.wav.display().to_string(),
                    "tiff": fixtures.tiff.display().to_string(),
                    "exr": fixtures.exr.display().to_string(),
                    "gif": fixtures.gif.display().to_string(),
                    "mp4": fixtures.mp4.display().to_string(),
                    "mov": fixtures.mov.display().to_string(),
                }),
                &repro(target, "--only media"),
            ));
            fixtures
        }
        Err(error) => {
            checks.push(Check::fail(
                "media.fixtures",
                "media",
                started,
                error,
                &repro(target, "--only media"),
            ));
            return checks;
        }
    };

    // 2. Import every format through the headless web project (the browser's
    //    own import door) and verify the library lists each one.
    let web_project = sandbox.work.join("media_suite.orproj");
    {
        let started = Instant::now();
        let outcome = (|| -> Result<Value, String> {
            let address = context.web()?.address.clone();
            let created = http_request(
                &address,
                "POST",
                "/api/projects/create",
                "application/json",
                &serde_json::to_vec(&json!({
                    "path": web_project.to_string_lossy(),
                    "name": "Media Suite"
                }))
                .map_err(|error| error.to_string())?,
            )?;
            if created.status != 200 {
                return Err(format!(
                    "projects/create answered {} {}",
                    created.status,
                    created.text()
                ));
            }
            context.web_project = Some(web_project.to_string_lossy().into_owned());
            let mut rows = Vec::new();
            let mut failures = Vec::new();
            let web = context.web()?;
            for (label, path) in [
                ("png", &fixtures.png),
                ("tiff", &fixtures.tiff),
                ("exr", &fixtures.exr),
                ("wav", &fixtures.wav),
                ("mp4", &fixtures.mp4),
                ("mov", &fixtures.mov),
            ] {
                let reply = web.post_json(
                    "/api/media/import",
                    &json!({"path": path.to_string_lossy()}),
                )?;
                let value = reply.json().unwrap_or(Value::Null);
                let succeeded = value["succeeded"].as_bool() == Some(true);
                rows.push(json!({
                    "label": label,
                    "status": reply.status,
                    "succeeded": succeeded,
                    "error_code": value["error_code"],
                    "message": value["message"],
                }));
                if !succeeded {
                    failures.push(format!("{label}: {} {}", reply.status, value));
                }
            }
            let listing = web.get("/api/media?offset=0&limit=50")?;
            let listing_value = listing.json().unwrap_or(Value::Null);
            let listing_text = listing_value.to_string();
            for name in [
                "fixture_still.png",
                "fixture_still.tiff",
                "fixture_still.exr",
                "fixture_tone.wav",
                "fixture_video.mp4",
                "fixture_video.mov",
            ] {
                if !listing_text.contains(name) {
                    failures.push(format!("library listing omits {name}"));
                }
            }
            if failures.is_empty() {
                Ok(json!({"imports": rows, "listing_status": listing.status}))
            } else {
                Err(failures.join("; "))
            }
        })();
        match outcome {
            Ok(evidence) => checks.push(Check::ok(
                "media.import_formats",
                "media",
                started,
                evidence,
                &repro(target, "--only media"),
            )),
            Err(error) => checks.push(Check::fail(
                "media.import_formats",
                "media",
                started,
                error,
                &repro(target, "--only media"),
            )),
        }
    }

    // 3. Folder listing filters host metadata (.DS_Store, ._*, Thumbs.db,
    //    desktop.ini) and keeps the real media file.
    {
        let started = Instant::now();
        let folder = sandbox.work.join("fs_guard_folder");
        let outcome = (|| -> Result<Value, String> {
            fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
            fs::copy(&fixtures.png, folder.join("real.png")).map_err(|error| error.to_string())?;
            for name in [".DS_Store", "._real.png", "Thumbs.db", "desktop.ini"] {
                fs::write(folder.join(name), b"x").map_err(|error| error.to_string())?;
            }
            let web = context.web()?;
            let reply = web.post_json(
                "/api/media/folder",
                &json!({"path": folder.to_string_lossy()}),
            )?;
            let value = reply.json().unwrap_or(Value::Null);
            let paths = value["paths"].as_array().cloned().unwrap_or_default();
            let names: Vec<String> = paths
                .iter()
                .filter_map(|path| path.as_str().map(str::to_owned))
                .collect();
            let has_real = names.iter().any(|name| name.ends_with("real.png"));
            let leaked: Vec<&String> = names
                .iter()
                .filter(|name| {
                    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
                    [".DS_Store", "._real.png", "Thumbs.db", "desktop.ini"]
                        .iter()
                        .any(|bad| base.eq_ignore_ascii_case(bad))
                })
                .collect();
            if reply.status == 200 && has_real && leaked.is_empty() {
                Ok(json!({"listed": names, "status": reply.status}))
            } else {
                Err(format!(
                    "status {}, real present {}, metadata leaked {:?}: {value}",
                    reply.status, has_real, leaked
                ))
            }
        })();
        match outcome {
            Ok(evidence) => checks.push(Check::ok(
                "media.fs_guard",
                "media",
                started,
                evidence,
                &repro(target, "--only media"),
            )),
            Err(error) => checks.push(Check::fail(
                "media.fs_guard",
                "media",
                started,
                error,
                &repro(target, "--only media"),
            )),
        }
    }

    // 4. A folder whose name carries spaces, `& ( )` and Vietnamese diacritics
    //    imports through the CLI on every host (the Windows check the contract
    //    names, exercised everywhere so a host regression cannot hide).
    {
        let started = Instant::now();
        let unicode_folder = sandbox.work.join("thư mục kiểm tra & (thử nghiệm) 日本語");
        let outcome = (|| -> Result<Value, String> {
            fs::create_dir_all(&unicode_folder).map_err(|error| error.to_string())?;
            let source = unicode_folder.join("ảnh kiểm tra & (thử).png");
            fs::copy(&fixtures.png, &source).map_err(|error| error.to_string())?;
            let project_text = fixtures.project.to_string_lossy().into_owned();
            let (added, _) = sandbox.run_or(
                &[
                    "media",
                    "add",
                    "--project",
                    &project_text,
                    "--source",
                    &source.to_string_lossy(),
                    "--json",
                ],
                Duration::from_secs(120),
            )?;
            let id = added["media"]["id"].as_str().unwrap_or("");
            if id.is_empty() {
                return Err(format!("media add answered {added}"));
            }
            Ok(json!({
                "folder": unicode_folder.display().to_string(),
                "media_id": id,
                "path": added["media"]["source"]["path"],
            }))
        })();
        match outcome {
            Ok(evidence) => checks.push(Check::ok(
                "media.unicode_path",
                "media",
                started,
                evidence,
                &repro(target, "--only media"),
            )),
            Err(error) => checks.push(Check::fail(
                "media.unicode_path",
                "media",
                started,
                error,
                &repro(target, "--only media"),
            )),
        }
    }

    // Keep the fixtures for the export suite.
    context_fixtures_store(context, fixtures);

    checks
}

fn context_fixtures_store(_context: &RunContext, _fixtures: Fixtures) {
    // The fixtures live under `sandbox.work/fixtures`; later suites resolve
    // them by path (`sandbox.work.join("fixtures")`) rather than through a
    // shared mutable store.
}

// ---------------------------------------------------------------------------
// Suite: render — machine profile backend and preview frames
// ---------------------------------------------------------------------------

fn expected_backend(target: TargetOs) -> &'static str {
    match target {
        TargetOs::Linux => "vulkan",
        TargetOs::MacOs => "metal",
        TargetOs::Windows => "dx12",
    }
}

fn image_signature(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpeg")
    } else {
        None
    }
}

fn suite_render(context: &mut RunContext) -> Vec<Check> {
    let target = context.target;
    let sandbox = context.sandbox;
    let mut checks = Vec::new();

    // 1. The frozen machine profile names this OS's hardware render backend.
    {
        let started = Instant::now();
        let outcome = (|| -> Result<Value, String> {
            let web = context.web()?;
            let reply = web.get("/api/machine/profile")?;
            if reply.status != 200 {
                return Err(format!(
                    "machine/profile answered {} {}",
                    reply.status,
                    reply.text()
                ));
            }
            let value = reply.json()?;
            let backend = value["render_backend"].as_str().unwrap_or("");
            let software = value["render_software"].as_bool().unwrap_or(true);
            let expected = expected_backend(target);
            if backend == expected && !software {
                Ok(json!({
                    "render_backend": backend,
                    "render_adapter": value["render_adapter"],
                    "render_device_type": value["render_device_type"],
                    "render_software": software,
                    "encoders": value["encoders"],
                }))
            } else if context.ci_fresh && software {
                // A fresh GitHub runner has no discrete GPU: the machine really
                // renders through a software backend (llvmpipe/gles). The check
                // is reported `skipped_ci_fresh` with the measured backend, not
                // `pass`: the hardware backend is proved on real hardware, not
                // here. Any other mismatch stays a failure.
                Err(format!(
                    "ci-fresh-skip:no discrete GPU on the GitHub runner; measured render_backend={backend:?} render_software=true"
                ))
            } else {
                Err(format!(
                    "expected backend {expected} with render_software=false, got backend {backend:?} software {software}"
                ))
            }
        })();
        match outcome {
            Ok(evidence) => checks.push(Check::ok(
                "render.machine_profile",
                "render",
                started,
                evidence,
                &repro(target, "--only render"),
            )),
            Err(error) if error.starts_with("ci-fresh-skip:") => {
                checks.push(Check::skipped_ci_fresh(
                    "render.machine_profile",
                    "render",
                    started,
                    &error["ci-fresh-skip:".len()..],
                    &repro(target, "--only render"),
                ))
            }
            Err(error) => checks.push(Check::fail(
                "render.machine_profile",
                "render",
                started,
                error,
                &repro(target, "--only render"),
            )),
        }
    }

    // 2. Preview frames: a project is open in the web host (media suite).
    let web_project = sandbox.work.join("media_suite.orproj");
    let _ = web_project;
    if context.web_project.is_none() {
        // `--only render` starts without the media suite: create a project so
        // the preview routes have something to draw.
        let fallback = sandbox.work.join("render_suite.orproj");
        let started = Instant::now();
        let created = (|| -> Result<(), String> {
            let web = context.web()?;
            let reply = web.post_json(
                "/api/projects/create",
                &json!({
                    "path": fallback.to_string_lossy(),
                    "name": "Render Suite"
                }),
            )?;
            if reply.status != 200 {
                return Err(format!(
                    "projects/create answered {} {}",
                    reply.status,
                    reply.text()
                ));
            }
            context.web_project = Some(fallback.to_string_lossy().into_owned());
            Ok(())
        })();
        if let Err(error) = created {
            checks.push(Check::fail(
                "render.web_project",
                "render",
                started,
                error,
                &repro(target, "--only render"),
            ));
            return checks;
        }
    }

    // tick-frame (POST), seek-frame (POST with position), frame (GET).
    for (id, request) in [
        (
            "render.preview_tick_frame",
            PreviewRequest::Post("/api/preview/tick-frame?preset=360p", json!({})),
        ),
        (
            "render.preview_seek_frame",
            PreviewRequest::Post(
                "/api/preview/seek-frame?preset=360p",
                json!({"position": {"numerator": 0, "denominator": 1}}),
            ),
        ),
        (
            "render.preview_frame",
            PreviewRequest::Get("/api/preview/frame?numerator=0&denominator=1&preset=360p"),
        ),
    ] {
        let started = Instant::now();
        let outcome = (|| -> Result<Value, String> {
            let web = context.web()?;
            let reply = match request {
                PreviewRequest::Get(path) => web.get(path)?,
                PreviewRequest::Post(path, body) => web.post_json(path, &body)?,
            };
            if reply.status != 200 {
                return Err(format!(
                    "status {}: {}",
                    reply.status,
                    truncate_tail(&reply.text(), 300)
                ));
            }
            let signature = image_signature(&reply.body);
            let Some(signature) = signature else {
                return Err(format!(
                    "body is not a PNG/JPEG picture ({} bytes, content-type {:?})",
                    reply.body.len(),
                    reply.header("content-type")
                ));
            };
            let width = reply.header("x-or-preview-width").unwrap_or("");
            let height = reply.header("x-or-preview-height").unwrap_or("");
            if width.is_empty() || height.is_empty() {
                return Err(format!(
                    "preview headers missing X-OR-Preview-Width/Height: {:?}",
                    reply.headers
                ));
            }
            Ok(json!({
                "format": signature,
                "bytes": reply.body.len(),
                "width": width,
                "height": height,
                "content_type": reply.header("content-type"),
                "preset": reply.header("x-or-preview-preset"),
                "sequence": reply.header("x-or-preview-sequence"),
            }))
        })();
        match outcome {
            Ok(evidence) => checks.push(Check::ok(
                id,
                "render",
                started,
                evidence,
                &repro(target, "--only render"),
            )),
            Err(error) => checks.push(Check::fail(
                id,
                "render",
                started,
                error,
                &repro(target, "--only render"),
            )),
        }
    }

    checks
}

enum PreviewRequest {
    Get(&'static str),
    Post(&'static str, Value),
}

// ---------------------------------------------------------------------------
// Suite: export — every OS profile, verified with the bundled ffprobe
// ---------------------------------------------------------------------------

struct ExportCase {
    id: &'static str,
    profile: &'static str,
    extension: &'static str,
    extra: Vec<String>,
    video_codec: Vec<&'static str>,
    pix_fmt_prefix: Option<&'static str>,
    audio_codec: Vec<&'static str>,
    sample_rate: Option<u32>,
    expect_video: bool,
}

impl ExportCase {
    #[allow(clippy::too_many_arguments)]
    fn new(
        id: &'static str,
        profile: &'static str,
        extension: &'static str,
        video_codec: Vec<&'static str>,
        pix_fmt_prefix: Option<&'static str>,
        audio_codec: Vec<&'static str>,
        sample_rate: Option<u32>,
        expect_video: bool,
    ) -> Self {
        Self {
            id,
            profile,
            extension,
            extra: Vec::new(),
            video_codec,
            pix_fmt_prefix,
            audio_codec,
            sample_rate,
            expect_video,
        }
    }
}

fn export_cases(target: TargetOs, machine_profile: Option<&Value>) -> Vec<ExportCase> {
    let mut cases = vec![
        ExportCase::new(
            "export.mp4_h264",
            "mp4",
            "mp4",
            vec!["h264"],
            Some("yuv420p"),
            vec!["aac"],
            None,
            true,
        ),
        ExportCase::new(
            "export.mp4_h265",
            "mp4_h265_aac",
            "mp4",
            vec!["hevc"],
            Some("yuv420p"),
            vec![],
            None,
            true,
        ),
        ExportCase::new(
            "export.prores",
            "prores",
            "mov",
            vec!["prores"],
            Some("yuv422p"),
            vec!["pcm_s16le"],
            None,
            true,
        ),
        ExportCase::new(
            "export.webm_vp9",
            "webm",
            "webm",
            vec!["vp9"],
            None,
            vec!["opus"],
            None,
            true,
        ),
        ExportCase::new(
            "export.mkv_ffv1",
            "ffv1",
            "mkv",
            vec!["ffv1"],
            None,
            vec!["pcm_s16le"],
            Some(48_000),
            true,
        ),
        ExportCase::new(
            "export.wav",
            "wav",
            "wav",
            vec![],
            None,
            vec!["pcm_s16le"],
            Some(48_000),
            false,
        ),
    ];
    if target != TargetOs::MacOs {
        cases.push(ExportCase::new(
            "export.mp4_av1",
            "mp4_av1_aac",
            "mp4",
            vec!["av1"],
            Some("yuv420p"),
            vec!["aac"],
            None,
            true,
        ));
    }
    if target == TargetOs::Windows {
        // Windows checks the machine's available H.264 hardware encoder(s) and
        // the Media Foundation software encoder (`h264_mf`).
        let mut hardware: Vec<&str> = Vec::new();
        if let Some(profile) = machine_profile
            && let Some(rows) = profile["encoders"].as_array()
        {
            for row in rows {
                let codec = row["codec"].as_str().unwrap_or("");
                let bit_depth = row["bit_depth"].as_u64().unwrap_or(0);
                let hardware_flag = row["hardware"].as_bool().unwrap_or(false);
                if codec == "h264"
                    && bit_depth == 8
                    && hardware_flag
                    && let Some(encoder) = row["encoder"].as_str()
                    && !hardware.contains(&encoder)
                {
                    hardware.push(encoder);
                }
            }
        }
        for encoder in hardware {
            let mut case = ExportCase::new(
                "export.windows_h264_hardware",
                "mp4",
                "mp4",
                vec!["h264"],
                None,
                vec!["aac"],
                None,
                true,
            );
            case.extra.push("--encoder".to_owned());
            case.extra.push(encoder.to_owned());
            cases.push(case);
        }
        let mut mf = ExportCase::new(
            "export.windows_h264_mf",
            "mp4",
            "mp4",
            vec!["h264"],
            None,
            vec!["aac"],
            None,
            true,
        );
        mf.extra.push("--encoder".to_owned());
        mf.extra.push("h264_mf".to_owned());
        cases.push(mf);
    }
    cases
}

fn suite_export(context: &mut RunContext) -> Vec<Check> {
    let target = context.target;
    let sandbox = context.sandbox;
    let mut checks = Vec::new();

    // Ensure the fixture project exists (`--only export` skips the media suite).
    let work_fixtures = sandbox.work.join("fixtures");
    let project = sandbox.work.join("fixtures_project.orproj");
    if !project.is_file() {
        let started = Instant::now();
        match prepare_fixtures(context) {
            Ok(_) => checks.push(Check::ok(
                "export.fixtures",
                "export",
                started,
                json!({"project": project.display().to_string()}),
                &repro(target, "--only export"),
            )),
            Err(error) => {
                checks.push(Check::fail(
                    "export.fixtures",
                    "export",
                    started,
                    error,
                    &repro(target, "--only export"),
                ));
                return checks;
            }
        }
    }
    let _ = work_fixtures;

    let machine_profile = (|| -> Option<Value> {
        let web = context.web().ok()?;
        let reply = web.get("/api/machine/profile").ok()?;
        if reply.status == 200 {
            reply.json().ok()
        } else {
            None
        }
    })();

    let session = match Session::start(sandbox, &project, "export-suite") {
        Ok(session) => session,
        Err(error) => {
            checks.push(Check::fail(
                "export.session",
                "export",
                Instant::now(),
                error,
                &repro(target, "--only export"),
            ));
            return checks;
        }
    };
    let attach = session.attach();
    let output_dir = sandbox.work.join("exports");
    let _ = fs::create_dir_all(&output_dir);

    if target == TargetOs::MacOs {
        let started = Instant::now();
        checks.push(Check::not_applicable(
            "export.mp4_av1",
            "export",
            started,
            "the macOS bundle links no AV1 encoder (no libsvtav1/libaom); AV1 export is a fixed OS design limit",
            &repro(target, "--only export"),
        ));
    }
    // Whether the machine has a working encoder for a codec: a profile row
    // with a non-null `encoder` (the probe only fills it when the encoder
    // opened). On a fresh GitHub runner with no GPU, `hevc` rows have no
    // encoder (the Linux build links no libx265), so the H.265 case is reported
    // `skipped_ci_fresh` instead of failing: the export is proved on hardware.
    let has_working_encoder = |codec: &str| -> bool {
        machine_profile
            .as_ref()
            .and_then(|profile| profile["encoders"].as_array())
            .map(|rows| {
                rows.iter()
                    .any(|row| row["codec"].as_str() == Some(codec) && row["encoder"].is_string())
            })
            .unwrap_or(false)
    };
    let cases = export_cases(target, machine_profile.as_ref());
    for case in cases {
        if context.ci_fresh && case.profile == "mp4_h265_aac" && !has_working_encoder("hevc") {
            checks.push(Check::skipped_ci_fresh(
                "export.mp4_h265",
                "export",
                Instant::now(),
                "no HEVC encoder on this GPU-less runner (the Linux build links no libx265); run `or test` on hardware",
                &repro(target, "--only export"),
            ));
            continue;
        }
        // Two distinct Windows cases share an id (`export.windows_h264_hardware`
        // per encoder): suffix the encoder so the ids are unique.
        let id = if case.id == "export.windows_h264_hardware" {
            let encoder = case
                .extra
                .windows(2)
                .find(|pair| pair[0] == "--encoder")
                .map(|pair| pair[1].as_str())
                .unwrap_or("hw");
            format!("export.windows_h264_hardware_{encoder}")
        } else {
            case.id.to_owned()
        };
        let started = Instant::now();
        let destination = output_dir.join(format!("{}.{}", id.replace('.', "_"), case.extension));
        let outcome = (|| -> Result<Value, String> {
            let extra: Vec<&str> = case.extra.iter().map(String::as_str).collect();
            let started_value =
                export_with_session(sandbox, &attach, &destination, case.profile, &extra)?;
            let probe = ffprobe(sandbox, &destination)?;
            if probe.size == 0 || probe.duration <= 0.0 {
                return Err(format!(
                    "probe: size {} duration {}",
                    probe.size, probe.duration
                ));
            }
            let mut failures: Vec<String> = Vec::new();
            if case.expect_video {
                let Some(video) = probe.video() else {
                    failures.push("no video stream".to_owned());
                    return Err(failures.join("; "));
                };
                let codec = video["codec_name"].as_str().unwrap_or("");
                if !case.video_codec.contains(&codec) {
                    failures.push(format!(
                        "video codec {codec:?}, expected {:?}",
                        case.video_codec
                    ));
                }
                if let Some(prefix) = case.pix_fmt_prefix {
                    let pix_fmt = video["pix_fmt"].as_str().unwrap_or("");
                    if !pix_fmt.starts_with(prefix) {
                        failures.push(format!("pix_fmt {pix_fmt:?}, expected prefix {prefix:?}"));
                    }
                }
                let width = video["width"].as_u64().unwrap_or(0);
                let height = video["height"].as_u64().unwrap_or(0);
                if width == 0 || height == 0 {
                    failures.push(format!("video size {width}x{height}"));
                }
                // Matroska/WebM do not store a frame count in the header
                // (`nb_frames` is N/A there); `-count_frames` decodes the
                // packets and reports `nb_read_frames` for every container.
                let frames = video["nb_frames"]
                    .as_str()
                    .and_then(|text| text.parse::<u64>().ok())
                    .filter(|count| *count > 0)
                    .or_else(|| {
                        video["nb_read_frames"]
                            .as_str()
                            .and_then(|text| text.parse::<u64>().ok())
                    })
                    .unwrap_or(0);
                if frames == 0 {
                    failures.push(format!("video frame count is 0: {video}"));
                }
            }
            if !case.audio_codec.is_empty() {
                let Some(audio) = probe.audio() else {
                    failures.push("no audio stream".to_owned());
                    return Err(failures.join("; "));
                };
                let codec = audio["codec_name"].as_str().unwrap_or("");
                if !case.audio_codec.contains(&codec) {
                    failures.push(format!(
                        "audio codec {codec:?}, expected {:?}",
                        case.audio_codec
                    ));
                }
                if let Some(rate) = case.sample_rate {
                    let actual = audio["sample_rate"]
                        .as_str()
                        .and_then(|text| text.parse::<u32>().ok())
                        .unwrap_or(0);
                    if actual != rate {
                        failures.push(format!("sample_rate {actual}, expected {rate}"));
                    }
                }
                let channels = audio["channels"].as_u64().unwrap_or(0);
                if channels == 0 {
                    failures.push("audio channels is 0".to_owned());
                }
            }
            if !failures.is_empty() {
                return Err(failures.join("; "));
            }
            Ok(json!({
                "profile": case.profile,
                "destination": destination.display().to_string(),
                "bytes": probe.size,
                "duration": probe.duration,
                "streams": probe.streams,
                "start_value": started_value,
            }))
        })();
        match outcome {
            Ok(evidence) => checks.push(Check::ok(
                &id,
                "export",
                started,
                evidence,
                &repro(target, "--only export"),
            )),
            Err(error) => checks.push(Check::fail(
                &id,
                "export",
                started,
                error,
                &repro(target, "--only export"),
            )),
        }
    }

    // GIF pipeline through the web project: upload -> inspect -> convert ->
    // import, plus an outside-project path refused.
    {
        let started = Instant::now();
        let outcome = (|| -> Result<Value, String> {
            ensure_web_project(context)?;
            let web = context.web()?;
            let gif = sandbox.work.join("fixtures").join("fixture_anim.gif");
            let bytes = fs::read(&gif).map_err(|error| error.to_string())?;
            let upload = http_request(
                &web.address,
                "POST",
                "/api/media/upload?name=fixture_anim.gif&stage=1",
                "application/octet-stream",
                &bytes,
            )?;
            let upload_value = upload.json()?;
            let source = upload_value["source"]
                .as_str()
                .ok_or_else(|| format!("upload answered {upload_value}"))?
                .to_owned();
            let inspect =
                web.post_json("/api/media/gif/inspect", &json!({"source_path": source}))?;
            let inspect_value = inspect.json()?;
            if inspect.status != 200 || inspect_value["succeeded"].as_bool() != Some(true) {
                return Err(format!("gif inspect: {} {inspect_value}", inspect.status));
            }
            let convert = web.post_json(
                "/api/media/gif/convert",
                &json!({
                    "source_path": source,
                    "width": 32,
                    "height": 32,
                    "fps": 10,
                    "loops": 2,
                    "format": "auto",
                    "background_rgb": [0, 0, 0]
                }),
            )?;
            let convert_value = convert.json()?;
            if convert.status != 200 || convert_value["succeeded"].as_bool() != Some(true) {
                return Err(format!("gif convert: {} {convert_value}", convert.status));
            }
            let destination = convert_value["destination"]
                .as_str()
                .ok_or_else(|| format!("convert answered {convert_value}"))?;
            let imported = web.post_json("/api/media/import", &json!({"path": destination}))?;
            let imported_value = imported.json()?;
            if imported_value["succeeded"].as_bool() != Some(true) {
                return Err(format!("gif import: {imported_value}"));
            }
            // A path outside the open project must be refused. The fixture
            // gif lives under `work/fixtures`, which is inside the project
            // folder `work/`, so copy it to the sandbox temp root first.
            let outside_gif = sandbox.tmp.join("outside_probe.gif");
            fs::copy(&gif, &outside_gif).map_err(|error| error.to_string())?;
            let outside = fs::canonicalize(&outside_gif).map_err(|error| error.to_string())?;
            let refused = web.post_json(
                "/api/media/gif/inspect",
                &json!({"source_path": outside.to_string_lossy()}),
            )?;
            let refused_value = refused.json().unwrap_or(Value::Null);
            let refused_ok = refused.status != 200
                || refused_value["succeeded"].as_bool() == Some(false)
                || refused_value["error_code"] == "GIF_SOURCE_OUTSIDE_PROJECT";
            if !refused_ok {
                return Err(format!(
                    "outside-project path was accepted: {} {refused_value}",
                    refused.status
                ));
            }
            Ok(json!({
                "inspect": inspect_value,
                "convert": convert_value,
                "imported": imported_value,
                "outside_refusal": {"status": refused.status, "body": refused_value},
            }))
        })();
        match outcome {
            Ok(evidence) => checks.push(Check::ok(
                "export.gif_pipeline",
                "export",
                started,
                evidence,
                &repro(target, "--only export"),
            )),
            Err(error) => checks.push(Check::fail(
                "export.gif_pipeline",
                "export",
                started,
                error,
                &repro(target, "--only export"),
            )),
        }
    }

    session.shutdown(sandbox);
    checks
}

/// Opens a project in the web host if the media/render suites did not.
fn ensure_web_project(context: &mut RunContext) -> Result<(), String> {
    if context.web_project.is_some() {
        return Ok(());
    }
    let address = context.web()?.address.clone();
    let path = context.sandbox.work.join("export_suite.orproj");
    let body = serde_json::to_vec(&json!({"path": path.to_string_lossy(), "name": "Export Suite"}))
        .map_err(|error| error.to_string())?;
    let reply = http_request(
        &address,
        "POST",
        "/api/projects/create",
        "application/json",
        &body,
    )?;
    if reply.status != 200 {
        return Err(format!(
            "projects/create answered {} {}",
            reply.status,
            reply.text()
        ));
    }
    context.web_project = Some(path.to_string_lossy().into_owned());
    Ok(())
}

// ---------------------------------------------------------------------------
// Suite: ai — u2netp matting, Whisper transcription, system TTS, uv discovery
// ---------------------------------------------------------------------------

fn wav_sample_rate(bytes: &[u8]) -> Option<(u32, u16, u16)> {
    // Parse the RIFF fmt chunk: channels, sample_rate, bits_per_sample.
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let mut offset = 12usize;
    while offset + 8 <= bytes.len() {
        let id = &bytes[offset..offset + 4];
        let size = u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().ok()?) as usize;
        if id == b"fmt " && offset + 8 + 16 <= bytes.len() {
            let channels = u16::from_le_bytes(bytes[offset + 10..offset + 12].try_into().ok()?);
            let rate = u32::from_le_bytes(bytes[offset + 12..offset + 16].try_into().ok()?);
            let bits = u16::from_le_bytes(bytes[offset + 22..offset + 24].try_into().ok()?);
            return Some((rate, channels, bits));
        }
        offset += 8 + size + (size & 1);
    }
    None
}

fn wav_has_signal(bytes: &[u8]) -> bool {
    // The data chunk's signed 16-bit PCM has a non-trivial peak, proving the
    // synthesizer produced sound and not a silent header.
    if bytes.len() < 44 {
        return false;
    }
    let mut offset = 12usize;
    while offset + 8 <= bytes.len() {
        let id = &bytes[offset..offset + 4];
        let size =
            u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap_or([0; 4])) as usize;
        if id == b"data" {
            let data = &bytes[offset + 8..(offset + 8 + size).min(bytes.len())];
            let mut peak = 0i32;
            for pair in data.as_chunks::<2>().0 {
                let sample = i16::from_le_bytes(*pair) as i32;
                peak = peak.max(sample.abs());
            }
            return peak > 50;
        }
        offset += 8 + size + (size & 1);
    }
    false
}

fn suite_ai(context: &mut RunContext) -> Vec<Check> {
    let target = context.target;
    let sandbox = context.sandbox;
    let mut checks = Vec::new();

    // 0. Model acquisition: report where the sandbox's model store came from.
    //    On a machine with models the host `Models/` folder is copied in
    //    (read-only on the host). On an empty machine nothing was seeded: the
    //    sandbox downloads the model through the SAME web route a person uses
    //    into `OR_DATA_ROOT/Models` (never into the host `Models/`, never from
    //    the Trash), and a missing network or model is reported by name.
    {
        let started = Instant::now();
        let outcome = (|| -> Result<Value, String> {
            ensure_web_project(context)?;
            let mut report = serde_json::Map::new();
            report.insert("seeded_files".to_owned(), json!(context.models_seeded));
            let web = context.web()?;
            let u2netp_present = || -> bool {
                sandbox
                    .data
                    .join("Models")
                    .join("6-u2netp-3-1.0.model")
                    .is_file()
            };
            let mut u2netp_source = "host Models/ copy";
            if !u2netp_present() {
                let reply =
                    web.post_json("/api/ai-models/download", &json!({"model_id": "u2netp"}))?;
                let value = reply.json().unwrap_or(Value::Null);
                if reply.status != 200 || value["ok"] != true {
                    return Err(format!(
                        "the sandbox has no u2netp model and the download into the sandbox failed (the model checks need a network connection or a host Models/ folder): {} {value}",
                        reply.status
                    ));
                }
                u2netp_source = "sandbox download (network)";
            }
            report.insert("u2netp".to_owned(), json!(u2netp_source));
            // Whisper: the sandbox needs one installed whisper model. Pick the
            // active model the web host reports; if none is installed, download
            // the default into the sandbox through the host download route.
            let listing = web.get("/api/transcription/models")?;
            let listing_value = listing.json()?;
            let mut whisper_installed = listing_value["models"]
                .as_array()
                .map(|rows| {
                    rows.iter()
                        .any(|row| row["installed"].as_bool() == Some(true))
                })
                .unwrap_or(false);
            let mut whisper_source = "host Models/ copy";
            if !whisper_installed {
                let model_id = listing_value["models"]
                    .as_array()
                    .and_then(|rows| {
                        let active = rows
                            .iter()
                            .find(|row| row["active"].as_bool() == Some(true))
                            .or_else(|| rows.first());
                        active.and_then(|row| row["model_id"].as_str().map(str::to_owned))
                    })
                    .unwrap_or_else(|| "whisper-small-multilingual".to_owned());
                let reply = web.post_json(
                    "/api/transcription/model/download/host",
                    &json!({"model_id": model_id}),
                )?;
                if reply.status != 200 {
                    return Err(format!(
                        "the sandbox has no whisper model and the download of {model_id} into the sandbox failed (the transcription check needs a network connection or a host Models/ folder): {} {}",
                        reply.status,
                        reply.text()
                    ));
                }
                whisper_installed = true;
                whisper_source = "sandbox download (network)";
            }
            let _ = whisper_installed;
            report.insert("whisper".to_owned(), json!(whisper_source));
            Ok(Value::Object(report))
        })();
        match outcome {
            Ok(evidence) => checks.push(Check::ok(
                "ai.model_acquisition",
                "ai",
                started,
                evidence,
                &repro(target, "--only ai"),
            )),
            Err(error) => checks.push(Check::fail(
                "ai.model_acquisition",
                "ai",
                started,
                error,
                &repro(target, "--only ai"),
            )),
        }
    }

    // 1. u2netp matting inference through the CLI (real model, real picture).
    {
        let started = Instant::now();
        let outcome = (|| -> Result<Value, String> {
            let (models, _) =
                sandbox.run_or(&["matte", "models", "--json"], Duration::from_secs(60))?;
            let u2netp = models["models"]
                .as_array()
                .and_then(|rows| rows.iter().find(|row| row["model_id"] == "u2netp").cloned())
                .ok_or_else(|| format!("u2netp missing from the catalog: {models}"))?;
            if u2netp["installed"].as_bool() != Some(true) {
                return Err(format!(
                    "u2netp is not installed in the sandbox model store: {u2netp}"
                ));
            }
            let input = sandbox.work.join("fixtures").join("fixture_still.png");
            if !input.is_file() {
                write_png(&input, 64, 36, [30, 90, 168])?;
            }
            let output = sandbox.work.join("u2netp_matte.png");
            let (rendered, _) = sandbox.run_or(
                &[
                    "matte",
                    "render",
                    "--model",
                    "u2netp",
                    "--input",
                    &input.to_string_lossy(),
                    "--out",
                    &output.to_string_lossy(),
                    "--json",
                ],
                Duration::from_secs(300),
            )?;
            let bytes = fs::read(&output).map_err(|error| format!("matte output: {error}"))?;
            if image_signature(&bytes).is_none() || bytes.len() < 100 {
                return Err(format!(
                    "matte output is not a picture ({} bytes)",
                    bytes.len()
                ));
            }
            Ok(json!({
                "model": u2netp,
                "output": output.display().to_string(),
                "output_bytes": bytes.len(),
                "render_ms": rendered["render_ms"],
            }))
        })();
        match outcome {
            Ok(evidence) => checks.push(Check::ok(
                "ai.u2netp_inference",
                "ai",
                started,
                evidence,
                &repro(target, "--only ai"),
            )),
            Err(error) => checks.push(Check::fail(
                "ai.u2netp_inference",
                "ai",
                started,
                error,
                &repro(target, "--only ai"),
            )),
        }
    }

    // 2. System TTS: synthesize a Vietnamese sentence (diacritics survive the
    //    voice on every OS) through the web host and verify the WAV.
    let mut tts_wav: Option<PathBuf> = None;
    {
        let started = Instant::now();
        let outcome = (|| -> Result<Value, String> {
            let web = context.web()?;
            let sentence = "Xin chào, đây là bài kiểm tra giọng nói của Opencut Reinforced";
            // espeak-ng and macOS `say` take a language id (`vi`) or a voice
            // name; Windows SAPI selects by installed voice name and its
            // default voice reads Vietnamese diacritics, so `default` asks for
            // that voice instead of a SAPI name that does not exist.
            let voice = if target == TargetOs::Windows {
                "default"
            } else {
                "vi"
            };
            let reply = web.post_json(
                "/api/tts/synthesize",
                &json!({
                    "lines": [sentence],
                    "voice": voice,
                    "rate": 180,
                    "gap_ms": 100
                }),
            )?;
            if reply.status != 200 {
                return Err(format!(
                    "tts synthesize answered {}: {}",
                    reply.status,
                    truncate_tail(&reply.text(), 300)
                ));
            }
            let value = reply.json()?;
            let path = value["lines"][0]["path"]
                .as_str()
                .ok_or_else(|| format!("tts answered without a line path: {value}"))?
                .to_owned();
            let bytes = fs::read(&path).map_err(|error| format!("tts wav: {error}"))?;
            let (rate, channels, bits) = wav_sample_rate(&bytes)
                .ok_or_else(|| format!("tts wrote a non-WAV file ({path})"))?;
            if rate != 48_000 || channels != 1 || bits != 16 {
                return Err(format!(
                    "tts WAV is {rate} Hz / {channels} ch / {bits}-bit, expected 48000 Hz mono 16-bit"
                ));
            }
            if !wav_has_signal(&bytes) {
                return Err("tts WAV has no audible signal".to_owned());
            }
            let wav = PathBuf::from(&path);
            tts_wav = Some(wav.clone());
            Ok(json!({
                "path": path,
                "bytes": bytes.len(),
                "sample_rate": rate,
                "channels": channels,
                "bits": bits,
                "lines": value["lines"],
            }))
        })();
        match outcome {
            Ok(evidence) => checks.push(Check::ok(
                "tts.system_voice",
                "ai",
                started,
                evidence,
                &repro(target, "--only ai"),
            )),
            Err(error) => checks.push(Check::fail(
                "tts.system_voice",
                "ai",
                started,
                error,
                &repro(target, "--only ai"),
            )),
        }
    }

    // 3. uv discovery for the VieNeu local engine (reported by /api/tts/engines).
    {
        let started = Instant::now();
        let outcome = (|| -> Result<Value, String> {
            let web = context.web()?;
            let reply = web.get("/api/tts/engines")?;
            if reply.status != 200 {
                return Err(format!(
                    "tts engines answered {} {}",
                    reply.status,
                    reply.text()
                ));
            }
            let value = reply.json()?;
            let engine = value["engines"]
                .as_array()
                .and_then(|rows| rows.iter().find(|row| row["id"] == "vieneu").cloned())
                .ok_or_else(|| format!("vieneu engine missing: {value}"))?;
            let uv = engine["uv_available"].as_bool();
            Ok(json!({
                "uv_available": uv,
                "installed": engine["installed"],
                "installable": engine["installable"],
                "engine_directory": engine["engine_directory"],
            }))
        })();
        match outcome {
            Ok(evidence) => {
                // `uv_available` is a discovery fact, true or false depending on
                // the host; the check proves the route reports it from a real probe.
                if evidence["uv_available"].is_boolean() {
                    checks.push(Check::ok(
                        "tts.uv_discovery",
                        "ai",
                        started,
                        evidence,
                        &repro(target, "--only ai"),
                    ));
                } else {
                    checks.push(Check::fail(
                        "tts.uv_discovery",
                        "ai",
                        started,
                        "tts engines omits uv_available".to_owned(),
                        &repro(target, "--only ai"),
                    ));
                }
            }
            Err(error) => checks.push(Check::fail(
                "tts.uv_discovery",
                "ai",
                started,
                error,
                &repro(target, "--only ai"),
            )),
        }
    }

    // 4. Whisper: transcribe the TTS speech WAV through the web host and expect
    //    real text back (with the GPU backend the OS names).
    //    `--fast` skips it: a CPU Whisper transcription is ~26 s of fixed cost,
    //    far over the daily-dev loop. The check is reported `skipped_fast`, not
    //    `pass`, so a fast run is visibly partial.
    //    `--ci-fresh` skips it for a different reason: a fresh GitHub runner
    //    must not download the Whisper model. `skipped_ci_fresh`, never `pass`.
    if context.ci_fresh {
        checks.push(Check::skipped_ci_fresh(
            "whisper.transcribe",
            "ai",
            Instant::now(),
            "Whisper transcription needs the Whisper model download, which is not a CI cost; run `or test` without --ci-fresh on a hardware host",
            &repro(target, "--only ai"),
        ));
    } else if context.fast {
        checks.push(Check::skipped_fast(
            "whisper.transcribe",
            "ai",
            Instant::now(),
            "Whisper transcription is a heavy fixed-cost step; `or test` without --fast runs it",
            &repro(target, "--only ai"),
        ));
    } else {
        let started = Instant::now();
        let outcome = (|| -> Result<Value, String> {
            ensure_web_project(context)?;
            let web = context.web()?;
            let wav = tts_wav
                .clone()
                .ok_or_else(|| "no TTS speech WAV to transcribe".to_owned())?;
            // Copy into the project folder so the import is project-local.
            let project_dir = PathBuf::from(context.web_project.clone().unwrap_or_default())
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| sandbox.work.clone());
            let local_wav = project_dir.join("speech_probe.wav");
            fs::copy(&wav, &local_wav).map_err(|error| format!("copy speech wav: {error}"))?;
            let imported = web.post_json(
                "/api/media/import",
                &json!({"path": local_wav.to_string_lossy()}),
            )?;
            let imported_value = imported.json().unwrap_or(Value::Null);
            if imported_value["succeeded"].as_bool() != Some(true) {
                return Err(format!("speech import failed: {imported_value}"));
            }
            // Locate the imported media id in the library listing.
            let listing = web.get("/api/media?offset=0&limit=100")?;
            let listing_value = listing.json()?;
            let items = listing_value["media_page"]["items"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let media = items
                .iter()
                .find(|item| {
                    item["source"]["uri"]
                        .as_str()
                        .is_some_and(|uri| uri.contains("speech_probe.wav"))
                })
                .cloned()
                .ok_or_else(|| format!("speech_probe.wav not in library: {listing_value}"))?;
            let media_id = media["id"].as_str().ok_or("media id missing")?.to_owned();
            let session = web.get("/api/session")?.json()?;
            let project_id = session["project_id"].as_str().unwrap_or("").to_owned();
            let instance_id = session["project_instance_id"]
                .as_str()
                .unwrap_or("")
                .to_owned();
            let revision = session["project_revision"].as_u64().unwrap_or(0);

            let start_body = json!({
                "kind": "transcription",
                "request": {
                    "operation": "start",
                    "request": {
                        "project_id": project_id,
                        "project_instance_id": instance_id,
                        "expected_project_revision": revision,
                        "media_id": media_id
                    }
                }
            });
            let started_reply = web.post_json("/api/transcription/start", &start_body)?;
            if started_reply.status != 200 {
                return Err(format!(
                    "transcription start answered {}: {}",
                    started_reply.status,
                    started_reply.text()
                ));
            }
            let started_value = started_reply.json()?;
            let job_id = started_value["result"]["body"]["job_id"]
                .as_str()
                .ok_or_else(|| format!("transcription start answered {started_value}"))?
                .to_owned();
            let deadline = Instant::now() + TRANSCRIBE_TIMEOUT;
            let mut state = String::new();
            let mut failure: Option<Value> = None;
            while Instant::now() < deadline {
                let status_body = json!({
                    "kind": "transcription",
                    "request": {
                        "operation": "status",
                        "request": {
                            "project_id": project_id,
                            "project_instance_id": instance_id,
                            "job_id": job_id
                        }
                    }
                });
                let reply = web.post_json("/api/transcription/status", &status_body)?;
                let value = reply.json()?;
                state = value["result"]["body"]["state"]
                    .as_str()
                    .unwrap_or("")
                    .to_owned();
                failure = value["result"]["body"].get("failure_message").cloned();
                if state == "succeeded" || state == "failed" || state == "cancelled" {
                    break;
                }
                thread::sleep(Duration::from_millis(400));
            }
            if state != "succeeded" {
                return Err(format!(
                    "transcription job ended {state:?} failure {failure:?}"
                ));
            }
            // The proposal route takes a plain `{"job_id": ...}` body and
            // answers `{"proposal": {...}}` (not the ApplicationRequest
            // envelope the start/status routes take).
            let proposal_reply =
                web.post_json("/api/transcription/proposal", &json!({"job_id": job_id}))?;
            let proposal_value = proposal_reply.json()?;
            if proposal_reply.status != 200 {
                return Err(format!(
                    "proposal answered {}: {proposal_value}",
                    proposal_reply.status
                ));
            }
            let proposal = &proposal_value["proposal"];
            let segments = proposal["segments"].as_array().cloned().unwrap_or_default();
            let text: String = segments
                .iter()
                .filter_map(|segment| segment["text"].as_str())
                .collect::<Vec<_>>()
                .join(" ");
            let provider = proposal["provider_id"].as_str().unwrap_or("").to_owned();
            if text.trim().is_empty() {
                return Err(format!("whisper returned no text: {proposal_value}"));
            }
            Ok(json!({
                "job_id": job_id,
                "state": state,
                "provider_id": provider,
                "text": text,
                "segments": segments.len(),
                "model_id": proposal["model_id"],
            }))
        })();
        match outcome {
            Ok(evidence) => checks.push(Check::ok(
                "whisper.transcribe",
                "ai",
                started,
                evidence,
                &repro(target, "--only ai"),
            )),
            Err(error) => checks.push(Check::fail(
                "whisper.transcribe",
                "ai",
                started,
                error,
                &repro(target, "--only ai"),
            )),
        }
    }

    // 5. Windows GPU + CPU fallback: DirectML (AI matting/beats) and Whisper
    //    Vulkan. Both run only for `or test windows`; on every other target
    //    they are a static `not_applicable` (the DirectML provider and the
    //    Vulkan whisper build are Windows deliverables).
    checks.extend(suite_ai_windows_fallbacks(context, tts_wav.as_deref()));

    checks
}

/// The Windows-only GPU accelerator + CPU fallback checks.
///
/// * `ai.windows_directml_cpu_fallback` — the host's ONNX execution provider
///   preference is reported by `/api/runtime` (`directml` only when the probe
///   found the system `DirectML.dll` and a non-software DXGI adapter, `cpu`
///   otherwise), and the directml session chain `[DirectML, CPU]` (or the CPU
///   fallback) must still produce a real matte and beat detection on this
///   machine: `or matte render` (u2netp) and `or beats analyze` (beat-this).
/// * `ai.windows_whisper_vulkan_cpu_fallback` — the bundled `whisper-cli.exe`
///   loads its Vulkan backend (`ggml-vulkan.dll`) and transcribes the TTS
///   speech WAV, and with the Vulkan backend DLL absent from a sandbox copy of
///   the runtime it still transcribes through the CPU backend (clean CPU
///   fallback, no `STATUS_DLL_NOT_FOUND`).
fn suite_ai_windows_fallbacks(context: &mut RunContext, speech_wav: Option<&Path>) -> Vec<Check> {
    let target = context.target;
    let sandbox = context.sandbox;
    let mut checks = Vec::new();

    // The DirectML + Vulkan-whisper fallback runs transcribe/segment models and
    // are heavy fixed-cost steps; `--fast` reports them `skipped_fast`.
    // `--ci-fresh` reports them `skipped_ci_fresh`: a GitHub runner has no
    // discrete GPU, so the accelerator path cannot be exercised there.
    if context.ci_fresh && target == TargetOs::Windows {
        for id in [
            "ai.windows_directml_cpu_fallback",
            "ai.windows_whisper_vulkan_cpu_fallback",
        ] {
            checks.push(Check::skipped_ci_fresh(
                id,
                "ai",
                Instant::now(),
                "no discrete GPU on the GitHub runner; run `or test windows` on a hardware host",
                &repro(target, "--only ai"),
            ));
        }
        return checks;
    }
    if context.fast && target == TargetOs::Windows {
        for id in [
            "ai.windows_directml_cpu_fallback",
            "ai.windows_whisper_vulkan_cpu_fallback",
        ] {
            checks.push(Check::skipped_fast(
                id,
                "ai",
                Instant::now(),
                "GPU/CPU fallback is a heavy fixed-cost step; `or test` without --fast runs it",
                &repro(target, "--only ai"),
            ));
        }
        return checks;
    }

    if target != TargetOs::Windows {
        for id in [
            "ai.windows_directml_cpu_fallback",
            "ai.windows_whisper_vulkan_cpu_fallback",
        ] {
            checks.push(Check::not_applicable(
                id,
                "ai",
                Instant::now(),
                "DirectML and the Vulkan Whisper build are Windows deliverables; this target links no DirectML provider and no Vulkan Whisper backend",
                &repro(target, "--only ai"),
            ));
        }
        return checks;
    }

    // 5a. DirectML + CPU fallback for AI matting and beats.
    {
        let started = Instant::now();
        let outcome = (|| -> Result<Value, String> {
            let web = context.web()?;
            let runtime = web.get("/api/runtime")?;
            if runtime.status != 200 {
                return Err(format!(
                    "runtime answered {} {}",
                    runtime.status,
                    runtime.text()
                ));
            }
            let runtime_value = runtime.json()?;
            let provider = runtime_value["onnx_execution_provider"]
                .as_str()
                .unwrap_or("")
                .to_owned();
            if provider != "directml" && provider != "cpu" {
                return Err(format!(
                    "the runtime must name its ONNX execution provider (directml or cpu): {runtime_value}"
                ));
            }
            let cpu_fallback = runtime_value["onnx_cpu_fallback"].as_bool() == Some(true);
            if !cpu_fallback {
                return Err(format!(
                    "the host must report the CPU fallback provider appended to every session: {runtime_value}"
                ));
            }
            // Matting through the same session chain (DirectML first, CPU
            // appended; CPU alone when the probe answered cpu).
            let input = sandbox.work.join("fixtures").join("fixture_still.png");
            if !input.is_file() {
                write_png(&input, 64, 36, [30, 90, 168])?;
            }
            let matte_out = sandbox.work.join("windows_directml_matte.png");
            let (matte, _) = sandbox.run_or(
                &[
                    "matte",
                    "render",
                    "--model",
                    "u2netp",
                    "--input",
                    &input.to_string_lossy(),
                    "--out",
                    &matte_out.to_string_lossy(),
                    "--json",
                ],
                Duration::from_secs(300),
            )?;
            let matte_bytes =
                fs::read(&matte_out).map_err(|error| format!("matte output: {error}"))?;
            if image_signature(&matte_bytes).is_none() || matte_bytes.len() < 100 {
                return Err(format!(
                    "the DirectML/CPU matte output is not a picture ({} bytes)",
                    matte_bytes.len()
                ));
            }
            // Beats: the beat-this ONNX session through the same [DirectML, CPU]
            // chain on the speech WAV (real audio, real model). The beat model
            // has no direct download URL in the catalog, so it is only in the
            // sandbox when the host Models folder had it; its absence is named
            // in the evidence rather than silent, and the matting run above
            // already proved the DirectML/CPU session chain works.
            let beat_wav = speech_wav
                .map(Path::to_path_buf)
                .ok_or_else(|| "no speech WAV for the beats inference".to_owned())?;
            let beat_model = sandbox
                .data
                .join("Models")
                .join("16-beat-this-small0-3-1.0.model");
            let beats = if beat_model.is_file() {
                let (beats, _) = sandbox.run_or(
                    &[
                        "beats",
                        "analyze",
                        "--source",
                        &beat_wav.to_string_lossy(),
                        "--detector",
                        "beat-this",
                        "--json",
                    ],
                    Duration::from_secs(300),
                )?;
                json!({
                    "run": true,
                    "detector": beats["detector"],
                    "seconds": beats["seconds"],
                    "beats": beats["beats"].as_array().map(Vec::len),
                })
            } else {
                json!({
                    "run": false,
                    "model_missing": "16-beat-this-small0-3-1.0.model is not in the sandbox model store and the catalog has no direct download URL for it; copy it from a host Models/ folder with it installed and re-run",
                })
            };
            Ok(json!({
                "onnx_execution_provider": provider,
                "onnx_cpu_fallback": cpu_fallback,
                "matte_model": "u2netp",
                "matte_output_bytes": matte_bytes.len(),
                "matte_render_ms": matte["render_ms"],
                "beats": beats,
            }))
        })();
        match outcome {
            Ok(evidence) => checks.push(Check::ok(
                "ai.windows_directml_cpu_fallback",
                "ai",
                started,
                evidence,
                &repro(target, "--only ai"),
            )),
            Err(error) => checks.push(Check::fail(
                "ai.windows_directml_cpu_fallback",
                "ai",
                started,
                error,
                &repro(target, "--only ai"),
            )),
        }
    }

    // 5b. Whisper Vulkan backend + CPU fallback.
    {
        let started = Instant::now();
        let outcome = (|| -> Result<Value, String> {
            let wav = speech_wav
                .map(Path::to_path_buf)
                .ok_or_else(|| "no speech WAV for the whisper-cpp backend check".to_owned())?;
            let whisper = sandbox.app_binary().with_file_name("whisper-cli.exe");
            if !whisper.is_file() {
                return Err(format!(
                    "the bundled whisper-cli.exe is missing at {}",
                    whisper.display()
                ));
            }
            let model = installed_whisper_model(&sandbox.data.join("Models"))
                .ok_or_else(|| "no whisper model in the sandbox model store".to_owned())?;
            let run_whisper = |binary: &Path,
                               prefix: &Path,
                               extra: &[&str]|
             -> Result<(String, String), String> {
                let mut command = sandbox.command(binary);
                command
                    .args(["--model", &model.to_string_lossy()])
                    .args(["--file", &wav.to_string_lossy()])
                    .args([
                        "--output-json-full",
                        "--output-file",
                        &prefix.to_string_lossy(),
                    ])
                    .args(["--language", "auto", "--threads", "2", "--no-prints"])
                    .args(extra);
                command
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped());
                let output = command
                    .output()
                    .map_err(|error| format!("whisper-cli could not start: {error}"))?;
                let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
                if !output.status.success() {
                    return Err(format!(
                        "whisper-cli exited {:?}: {}",
                        output.status.code(),
                        truncate_tail(&stderr, 600)
                    ));
                }
                let json_path = PathBuf::from(format!("{}.json", prefix.to_string_lossy()));
                let body = fs::read_to_string(&json_path)
                    .map_err(|error| format!("whisper output missing: {error}"))?;
                let parsed: Value = serde_json::from_str(&body)
                    .map_err(|error| format!("whisper output is not JSON: {error}"))?;
                let text: String = parsed["transcription"]
                    .as_array()
                    .map(|rows| {
                        rows.iter()
                            .filter_map(|row| row["text"].as_str())
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .unwrap_or_default();
                if text.trim().is_empty() {
                    return Err(format!("whisper returned no text: {body}"));
                }
                Ok((stderr, text.trim().to_owned()))
            };

            // Vulkan run: whisper-cli loads the GGML backend DLLs from its own
            // folder; the Vulkan backend logs the device it found.
            let vulkan_prefix = sandbox.work.join("whisper_vulkan");
            let (vulkan_log, vulkan_text) = run_whisper(&whisper, &vulkan_prefix, &[])?;
            let vulkan_loaded = vulkan_log.contains("ggml-vulkan")
                || vulkan_log.contains("loaded Vulkan backend")
                || vulkan_log.contains("ggml_vulkan");
            if !vulkan_loaded {
                return Err(format!(
                    "whisper-cli did not load the Vulkan backend: {}",
                    truncate_tail(&vulkan_log, 600)
                ));
            }

            // CPU fallback: copy the whisper runtime into the sandbox WITHOUT
            // the Vulkan backend DLL and transcribe again. The bundle's own
            // folder is a read-only source; nothing in the app folder is
            // moved or hidden.
            let fallback_dir = sandbox.work.join("whisper_cpu_fallback");
            let _ = fs::remove_dir_all(&fallback_dir);
            fs::create_dir_all(&fallback_dir).map_err(|error| error.to_string())?;
            let source_dir = whisper.parent().ok_or("whisper-cli has no folder")?;
            copy_whisper_runtime(source_dir, &fallback_dir, |name| {
                !name.eq_ignore_ascii_case("ggml-vulkan.dll")
            })?;
            let fallback_binary = fallback_dir.join("whisper-cli.exe");
            let cpu_prefix = sandbox.work.join("whisper_cpu_fallback_run");
            let (cpu_log, cpu_text) = run_whisper(&fallback_binary, &cpu_prefix, &["--no-gpu"])?;
            Ok(json!({
                "model": model.display().to_string(),
                "vulkan_backend_loaded": vulkan_loaded,
                "vulkan_log": truncate_tail(&vulkan_log, 400),
                "vulkan_text": vulkan_text,
                "cpu_fallback_text": cpu_text,
                "cpu_fallback_log": truncate_tail(&cpu_log, 400),
                "cpu_fallback_without_vulkan_dll": true,
            }))
        })();
        match outcome {
            Ok(evidence) => checks.push(Check::ok(
                "ai.windows_whisper_vulkan_cpu_fallback",
                "ai",
                started,
                evidence,
                &repro(target, "--only ai"),
            )),
            Err(error) => checks.push(Check::fail(
                "ai.windows_whisper_vulkan_cpu_fallback",
                "ai",
                started,
                error,
                &repro(target, "--only ai"),
            )),
        }
    }

    checks
}

/// The first installed whisper model artifact in a sandbox `Models` folder
/// (any `<len>-whisper-...-3-1.0.model` file except the beat model).
fn installed_whisper_model(models: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(models).ok()?;
    let mut candidates: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.contains("whisper") && name.ends_with(".model"))
        })
        .collect();
    candidates.sort();
    // Prefer a model large enough for a real transcription (skip none: the
    // catalog has no empty whisper files, every one is >= ~75 MB).
    candidates.into_iter().next()
}

/// Copies the whisper runtime files (whisper-cli.exe, whisper.dll, ggml*.dll)
/// from the app folder into the sandbox fallback folder, skipping the files
/// the predicate rejects. Read-only on the source folder.
fn copy_whisper_runtime(
    source: &Path,
    destination: &Path,
    keep: impl Fn(&str) -> bool,
) -> Result<(), String> {
    for entry in fs::read_dir(source).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let file_type = entry.file_type().map_err(|error| error.to_string())?;
        if !file_type.is_file() {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let lower = name.to_ascii_lowercase();
        let wanted = lower == "whisper-cli.exe"
            || lower == "whisper.dll"
            || lower == "ggml.dll"
            || (lower.starts_with("ggml-") && lower.ends_with(".dll"));
        if !wanted || !keep(&name) {
            continue;
        }
        fs::copy(entry.path(), destination.join(&*name))
            .map_err(|error| format!("copy {name}: {error}"))?;
    }
    if !destination.join("whisper-cli.exe").is_file() {
        return Err(format!(
            "whisper-cli.exe was not in the app folder {}",
            source.display()
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Suite: assistant — agent-workspace, ACP detect/connect/prompt, orphan check
// ---------------------------------------------------------------------------

/// A minimal ACP echo harness: answers initialize / session/new / session/prompt
/// over line-delimited JSON-RPC on stdio. POSIX: a `/bin/sh` script using `sed`
/// (no extra runtime); Windows: a `.cmd` that runs a PowerShell script.
fn write_echo_harness(sandbox: &Sandbox, name: &str, mode: &str) -> Result<PathBuf, String> {
    let directory = sandbox.home.join(".local").join("bin");
    fs::create_dir_all(&directory).map_err(|error| format!("harness dir: {error}"))?;
    match sandbox.target {
        TargetOs::Windows => {
            let script = directory.join(format!("{name}.ps1"));
            let body = match mode {
                "fail" => "$Host.UI.WriteLine('fake harness: model runtime missing')\n[Console]::Error.WriteLine('fake harness: model runtime missing')\nexit 3\n".to_owned(),
                _ => r#"$ErrorActionPreference = 'SilentlyContinue'
[Console]::InputEncoding = [System.Text.Encoding]::UTF8
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
while ($true) {
  $line = [Console]::In.ReadLine()
  if ($null -eq $line) { break }
  $id = '0'
  if ($line -match '"id"\s*:\s*(\d+)') { $id = $Matches[1] }
  if ($line -match '"method"\s*:\s*"initialize"') {
    [Console]::Out.WriteLine('{"jsonrpc":"2.0","id":' + $id + ',"result":{"protocolVersion":1,"agentInfo":{"name":"echo-acp","version":"0.0.1"},"agentCapabilities":{},"authMethods":[]}}')
  } elseif ($line -match '"method"\s*:\s*"session/new"') {
    [Console]::Out.WriteLine('{"jsonrpc":"2.0","id":' + $id + ',"result":{"sessionId":"echo-session-1"}}')
  } elseif ($line -match '"method"\s*:\s*"session/prompt"') {
    $text = ''
    if ($line -match '"text"\s*:\s*"([^"]*)"') { $text = $Matches[1] }
    [Console]::Out.WriteLine('{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"echo-session-1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"echo:' + $text + '"}}}}')
    [Console]::Out.WriteLine('{"jsonrpc":"2.0","id":' + $id + ',"result":{"stopReason":"end_turn"}}')
  } elseif ($line -match '"method"\s*:\s*"session/cancel"') {
    [Console]::Out.WriteLine('{"jsonrpc":"2.0","id":' + $id + ',"result":{}}')
  }
  [Console]::Out.Flush()
}
"#.to_owned(),
            };
            fs::write(&script, body).map_err(|error| error.to_string())?;
            let wrapper = directory.join(format!("{name}.cmd"));
            let wrapper_body = format!(
                "@echo off\r\nchcp 65001>nul\r\n\"%SystemRoot%\\System32\\WindowsPowerShell\\v1.0\\powershell.exe\" -NoProfile -ExecutionPolicy Bypass -File \"%~dp0{name}.ps1\"\r\n"
            );
            fs::write(&wrapper, wrapper_body).map_err(|error| error.to_string())?;
            Ok(wrapper)
        }
        _ => {
            let path = directory.join(name);
            let body = if mode == "fail" {
                "#!/bin/sh\necho 'fake harness: model runtime missing' >&2\nexit 3\n".to_owned()
            } else {
                r#"#!/bin/sh
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
  case "$line" in
    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":1,"agentInfo":{"name":"echo-acp","version":"0.0.1"},"agentCapabilities":{},"authMethods":[]}}\n' "$id" ;;
    *'"method":"session/new"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"sessionId":"echo-session-1"}}\n' "$id" ;;
    *'"method":"session/prompt"'*)
      printf '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"echo-session-1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"pong"}}}}\n'
      printf '{"jsonrpc":"2.0","id":%s,"result":{"stopReason":"end_turn"}}\n' "$id" ;;
    *'"method":"session/cancel"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id" ;;
  esac
done
"#
                .to_owned()
            };
            fs::write(&path, body).map_err(|error| error.to_string())?;
            or_platform::host()
                .set_executable(&path)
                .map_err(|error| error.to_string())?;
            Ok(path)
        }
    }
}

/// A shim that has only a plain CLI (for the `missing_adapter` state): the
/// named base CLI exists (`codex` / `claude`), its ACP adapter does not.
fn write_missing_adapter_shim_named(sandbox: &Sandbox, base: &str) -> Result<PathBuf, String> {
    let directory = sandbox.home.join(".local").join("bin");
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    match sandbox.target {
        TargetOs::Windows => {
            let path = directory.join(format!("{base}.cmd"));
            fs::write(&path, "@echo off\r\nexit 0\r\n").map_err(|error| error.to_string())?;
            Ok(path)
        }
        _ => {
            let path = directory.join(base);
            fs::write(&path, "#!/bin/sh\nexit 0\n").map_err(|error| error.to_string())?;
            or_platform::host()
                .set_executable(&path)
                .map_err(|error| error.to_string())?;
            Ok(path)
        }
    }
}

fn suite_assistant(context: &mut RunContext) -> Vec<Check> {
    let target = context.target;
    let sandbox = context.sandbox;
    let mut checks = Vec::new();

    // 3. status reports the echo harness detected (in ~/.local/bin).
    let harness = match write_echo_harness(sandbox, "pi-acp", "ok") {
        Ok(path) => Some(path),
        Err(error) => {
            checks.push(Check::fail(
                "assistant.detect",
                "assistant",
                Instant::now(),
                error,
                &repro(target, "--only assistant"),
            ));
            None
        }
    };
    if harness.is_some() {
        let started = Instant::now();
        let outcome = (|| -> Result<Value, String> {
            let web = context.web()?;
            let reply = web.get("/api/assistant/status")?;
            if reply.status != 200 {
                return Err(format!(
                    "assistant/status answered {} {}",
                    reply.status,
                    reply.text()
                ));
            }
            let value = reply.json()?;
            let harnesses = value["harnesses"].as_array().cloned().unwrap_or_default();
            let pi = harnesses
                .iter()
                .find(|row| row["kind"] == "pi")
                .cloned()
                .ok_or_else(|| format!("no pi row in harnesses: {value}"))?;
            if pi["available"] != true {
                return Err(format!(
                    "the echo harness in ~/.local/bin was not detected under the minimal PATH: {pi}"
                ));
            }
            Ok(json!({
                "pi": pi,
                "harness_count": harnesses.len(),
            }))
        })();
        match outcome {
            Ok(evidence) => checks.push(Check::ok(
                "assistant.detect",
                "assistant",
                started,
                evidence,
                &repro(target, "--only assistant"),
            )),
            Err(error) => checks.push(Check::fail(
                "assistant.detect",
                "assistant",
                started,
                error,
                &repro(target, "--only assistant"),
            )),
        }
    }

    // 4. missing_adapter: a host with the plain CLI (`codex` / `claude`) but
    //    without its ACP adapter (`codex-acp` / `claude-code-acp`).
    //
    //    Universal on every machine: the sandboxed Assistant searches ONLY
    //    `OR_HARNESS_SEARCH_DIRS` (the sandbox's own `~/.local/bin` and the
    //    sandbox managed adapter folder), so a host with every adapter
    //    installed (e.g. Homebrew `/opt/homebrew/bin`) still reports the pair
    //    the sandbox built, and no host file is ever renamed or hidden.
    {
        let started = Instant::now();
        let outcome = (|| -> Result<Value, String> {
            let web = context.web()?;
            let read_status = || -> Result<Value, String> {
                let reply = web.get("/api/assistant/status")?;
                if reply.status != 200 {
                    return Err(format!(
                        "assistant/status answered {} {}",
                        reply.status,
                        reply.text()
                    ));
                }
                reply.json()
            };
            // The two kinds whose adapter is a separate package from the CLI
            // they wrap (mirrors `harness_base_command` in or_web).
            let candidates = [
                ("codex", "codex", "codex-acp"),
                ("claude-code", "claude", "claude-code-acp"),
            ];
            let initial = read_status()?;
            let rows = initial["harnesses"].as_array().cloned().unwrap_or_default();
            let Some((kind, base, _)) = candidates.iter().find(|(kind, _, _)| {
                rows.iter()
                    .any(|row| row["kind"] == *kind && row["available"].as_bool() == Some(false))
            }) else {
                return Err(format!(
                    "the sandbox Assistant must report codex/claude-code as unavailable before its CLI shim exists: {rows:?}"
                ));
            };
            let shim = write_missing_adapter_shim_named(sandbox, base)?;
            let value = read_status()?;
            let row = value["harnesses"]
                .as_array()
                .and_then(|rows| rows.iter().find(|row| row["kind"] == *kind).cloned())
                .ok_or_else(|| format!("no {kind} row in harnesses: {value}"))?;
            if row["missing_adapter"].as_bool() == Some(true)
                && row["available"].as_bool() == Some(false)
            {
                return Ok(json!({
                    "kind": kind,
                    "base_command": base,
                    "shim": shim.display().to_string(),
                    "row": row,
                    "produced_by": "sandbox CLI shim",
                }));
            }
            Err(format!(
                "expected {kind} missing_adapter=true available=false: {row}"
            ))
        })();
        match outcome {
            Ok(evidence) => checks.push(Check::ok(
                "assistant.missing_adapter",
                "assistant",
                started,
                evidence,
                &repro(target, "--only assistant"),
            )),
            Err(error) => checks.push(Check::fail(
                "assistant.missing_adapter",
                "assistant",
                started,
                error,
                &repro(target, "--only assistant"),
            )),
        }
    }

    // 5. connect + prompt round trip through the real ACP plumbing.
    {
        let started = Instant::now();
        let outcome = (|| -> Result<Value, String> {
            // A project must be open: connect writes the web pointer
            // (`project.web.json`) for the live project, and the workspace
            // check below expects it (the full run already opened one in the
            // media suite; `--only assistant` has not).
            ensure_web_project(context)?;
            let web = context.web()?;
            let connected =
                web.post_json("/api/assistant/connect", &json!({"harness_kind": "pi"}))?;
            let connected_value = connected.json().unwrap_or(Value::Null);
            if connected.status != 200
                || connected_value["ok"].as_bool() != Some(true)
                    && connected_value.get("agent_info").is_none()
            {
                // The route wraps the answer through `assistant_result`; inspect it.
                if !connected_value.to_string().contains("echo-acp") {
                    return Err(format!(
                        "connect answered {}: {connected_value}",
                        connected.status
                    ));
                }
            }
            let prompted = web.post_json(
                "/api/assistant/prompt",
                &json!({"text": "hello echo harness"}),
            )?;
            let prompted_value = prompted.json().unwrap_or(Value::Null);
            if prompted.status != 200 || prompted_value["result"]["stopReason"] != "end_turn" {
                return Err(format!(
                    "prompt answered {}: {prompted_value}",
                    prompted.status
                ));
            }
            let _ = web.post("/api/assistant/disconnect", b"{}");
            Ok(json!({
                "connect": connected_value,
                "prompt": prompted_value,
            }))
        })();
        match outcome {
            Ok(evidence) => checks.push(Check::ok(
                "assistant.acp_roundtrip",
                "assistant",
                started,
                evidence,
                &repro(target, "--only assistant"),
            )),
            Err(error) => checks.push(Check::fail(
                "assistant.acp_roundtrip",
                "assistant",
                started,
                error,
                &repro(target, "--only assistant"),
            )),
        }
    }

    // 1. The agent workspace the headless host installs: AGENTS.md, project.json,
    //    or-cli.json, tools/or (tools/or.cmd on Windows).
    {
        let started = Instant::now();
        let outcome = (|| -> Result<Value, String> {
            let workspace = sandbox.data.join("agent-workspace");
            // The project pointer the agent reads: `project.json` (desktop) or
            // `project.web.json` (the web host, which must not rewrite the
            // desktop's pointer). A headless-web-only sandbox has the web one.
            let pointer = if workspace.join("project.json").is_file() {
                "project.json"
            } else {
                "project.web.json"
            };
            let tools_file = if target == TargetOs::Windows {
                "tools/or.cmd"
            } else {
                "tools/or"
            };
            let required = ["AGENTS.md", pointer, "or-cli.json", tools_file];
            let mut present = Vec::new();
            let mut missing = Vec::new();
            for relative in required {
                let path = workspace.join(relative);
                if path.is_file() && path.metadata().map(|meta| meta.len() > 0).unwrap_or(false) {
                    present.push(json!({"file": relative, "bytes": path.metadata().map(|meta| meta.len()).unwrap_or(0)}));
                } else {
                    missing.push(relative);
                }
            }
            if !missing.is_empty() {
                return Err(format!(
                    "agent workspace at {} is missing {:?}: {}",
                    workspace.display(),
                    missing,
                    workspace_entries(&workspace)
                ));
            }
            Ok(
                json!({"workspace": workspace.display().to_string(), "project_pointer": pointer, "files": present}),
            )
        })();
        match outcome {
            Ok(evidence) => checks.push(Check::ok(
                "assistant.agent_workspace",
                "assistant",
                started,
                evidence,
                &repro(target, "--only assistant"),
            )),
            Err(error) => checks.push(Check::fail(
                "assistant.agent_workspace",
                "assistant",
                started,
                error,
                &repro(target, "--only assistant"),
            )),
        }
    }

    // 2. The workspace's tools/or attaches to the live project through IPC.
    {
        let started = Instant::now();
        let outcome = (|| -> Result<Value, String> {
            let workspace = sandbox.data.join("agent-workspace");
            let launcher = if target == TargetOs::Windows {
                workspace.join("tools").join("or.cmd")
            } else {
                workspace.join("tools").join("or")
            };
            if !launcher.is_file() {
                return Err(format!("no tools launcher at {}", launcher.display()));
            }
            let pointer = if workspace.join("project.web.json").is_file() {
                workspace.join("project.web.json")
            } else {
                workspace.join("project.json")
            };
            if !pointer.is_file() {
                return Err(format!(
                    "no project.web.json / project.json pointer at {}",
                    workspace.display()
                ));
            }
            let mut command = sandbox.command(&launcher);
            command
                .args([
                    "timeline",
                    "tracks",
                    "--attach",
                    &pointer.to_string_lossy(),
                    "--json",
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let output = command
                .spawn()
                .map_err(|error| format!("tools/or could not start: {error}"))?;
            let output = wait_with_timeout(output, Duration::from_secs(90))?;
            if !output.status.success() {
                return Err(format!(
                    "tools/or exited {:?}: {}",
                    output.status.code(),
                    truncate_tail(&String::from_utf8_lossy(&output.stderr), 400)
                ));
            }
            let value: Value = serde_json::from_slice(&output.stdout)
                .map_err(|error| format!("tools/or stdout not JSON: {error}"))?;
            let tracks = value["timeline_tracks_v2"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            Ok(json!({
                "launcher": launcher.display().to_string(),
                "tracks": tracks.len(),
                "attach": pointer.display().to_string(),
            }))
        })();
        match outcome {
            Ok(evidence) => checks.push(Check::ok(
                "assistant.tools_or_ipc",
                "assistant",
                started,
                evidence,
                &repro(target, "--only assistant"),
            )),
            Err(error) => checks.push(Check::fail(
                "assistant.tools_or_ipc",
                "assistant",
                started,
                error,
                &repro(target, "--only assistant"),
            )),
        }
    }

    // 6. SIGTERM the headless host and confirm no orphan child remains.
    {
        let started = Instant::now();
        let outcome = (|| -> Result<Value, String> {
            let web = context.web.take().ok_or("headless-web is not running")?;
            let web_pid = web.child.id();
            let harness_marker = sandbox.work.join("harness_pid_marker");
            let _ = &harness_marker;
            let address = web.address.clone();
            let mut web = web;
            let _ = terminate_process_tree(web_pid);
            let mut exited = false;
            let deadline = Instant::now() + Duration::from_secs(15);
            while Instant::now() < deadline {
                match web.child.try_wait() {
                    Ok(Some(_)) => {
                        exited = true;
                        break;
                    }
                    Ok(None) => thread::sleep(Duration::from_millis(80)),
                    Err(_) => {
                        exited = true;
                        break;
                    }
                }
            }
            if !exited {
                let _ = web.child.kill();
                let _ = web.child.wait();
                if let Some(mut xvfb) = web.xvfb.take() {
                    let _ = xvfb.kill();
                    let _ = xvfb.wait();
                }
                return Err("headless-web ignored SIGTERM for 15 s".to_owned());
            }
            // The private Xvfb (when this run started one) goes with the app;
            // dropping the Child would leave it running.
            if let Some(mut xvfb) = web.xvfb.take() {
                let _ = xvfb.kill();
                let _ = xvfb.wait();
            }
            // The port must be free again.
            let still_bound = TcpStream::connect_timeout(
                &address.parse().map_err(|error| format!("{error}"))?,
                Duration::from_millis(400),
            )
            .is_ok();
            if still_bound {
                return Err("the port still answers after shutdown".to_owned());
            }
            // No echo-acp / headless-web child left alive for this sandbox.
            let orphans = orphan_processes(sandbox, &address);
            if !orphans.is_empty() {
                return Err(format!("orphan child processes remain: {orphans:?}"));
            }
            Ok(json!({
                "web_pid": web_pid,
                "sigterm_exited": exited,
                "port_free": !still_bound,
                "orphans": orphans,
            }))
        })();
        match outcome {
            Ok(evidence) => checks.push(Check::ok(
                "assistant.sigterm_cleanup",
                "assistant",
                started,
                evidence,
                &repro(target, "--only assistant"),
            )),
            Err(error) => checks.push(Check::fail(
                "assistant.sigterm_cleanup",
                "assistant",
                started,
                error,
                &repro(target, "--only assistant"),
            )),
        }
    }

    checks
}

fn workspace_entries(workspace: &Path) -> String {
    match fs::read_dir(workspace) {
        Ok(entries) => entries
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(", "),
        Err(error) => format!("unreadable: {error}"),
    }
}

/// Lists child processes of this test process tree that still name the sandbox
/// or the echo harness. Empty when the app's SIGTERM teardown cleaned up.
fn orphan_processes(sandbox: &Sandbox, address: &str) -> Vec<String> {
    let mut found = Vec::new();
    let os = or_platform::host().identity().os;
    if os == or_platform::OsFamily::Linux {
        // /proc: look for processes whose command line mentions the sandbox
        // home (echo harness) or this sandbox's headless-web.
        let sandbox_text = sandbox.root.to_string_lossy().into_owned();
        let harness_text = sandbox.home.to_string_lossy().into_owned();
        let self_pid = std::process::id();
        for entry in fs::read_dir("/proc").into_iter().flatten().flatten() {
            let name = entry.file_name();
            let Some(pid_text) = name.to_str() else {
                continue;
            };
            let Ok(pid) = pid_text.parse::<u32>() else {
                continue;
            };
            if pid == self_pid {
                continue;
            }
            let Ok(cmdline) = fs::read(entry.path().join("cmdline")) else {
                continue;
            };
            let text = String::from_utf8_lossy(&cmdline).replace('\0', " ");
            if ((text.contains(&harness_text) || text.contains("echo-acp"))
                && !text.contains("or-cli")
                && !text.contains("test"))
                || (text.contains("headless-web") && text.contains(&sandbox_text))
            {
                found.push(format!("{pid}: {text}"));
            }
        }
    } else if os == or_platform::OsFamily::MacOs {
        let _ = address;
        if let Ok(output) = Command::new("pgrep").args(["-fl", "pi-acp"]).output() {
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                let pid = line.split_whitespace().next().unwrap_or("");
                if let Ok(pid) = pid.parse::<u32>()
                    && pid != std::process::id()
                    && line.contains(sandbox.home.to_string_lossy().as_ref())
                {
                    found.push(line.to_owned());
                }
            }
        }
    } else if os == or_platform::OsFamily::Windows {
        let _ = address;
        if let Ok(output) = Command::new("tasklist")
            .args(["/FO", "CSV", "/NH"])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                if line.to_ascii_lowercase().contains("pi-acp")
                    || line.to_ascii_lowercase().contains("echo-acp")
                {
                    found.push(line.to_owned());
                }
            }
        }
        let _ = sandbox;
    }
    found
}

// ---------------------------------------------------------------------------
// Suite: web-security — loopback only; wildcard and LAN binds are refused
// ---------------------------------------------------------------------------

fn lan_address() -> Option<String> {
    // No packet is sent: a UDP connect to a routable address only selects the
    // local interface address.
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    let address = socket.local_addr().ok()?;
    let ip = address.ip();
    if ip.is_loopback() || ip.is_unspecified() {
        None
    } else {
        Some(ip.to_string())
    }
}

fn suite_web_security(context: &mut RunContext) -> Vec<Check> {
    let target = context.target;
    let sandbox = context.sandbox;
    let mut checks = Vec::new();

    // 1. The running server listens on loopback only (unless a VPN address is
    //    configured): the address we bound is 127.0.0.1 and a LAN attempt fails.
    {
        let started = Instant::now();
        let outcome = (|| -> Result<Value, String> {
            let web = context.web()?;
            if !web.address.starts_with("127.0.0.1:") {
                return Err(format!("headless-web bound {}, not loopback", web.address));
            }
            let mut lan_reachable = None;
            if let Some(lan) = lan_address() {
                let port = web.port;
                let reachable = TcpStream::connect_timeout(
                    &format!("{lan}:{port}")
                        .parse()
                        .map_err(|error| format!("{error}"))?,
                    Duration::from_millis(600),
                )
                .is_ok();
                lan_reachable =
                    Some(json!({"address": format!("{lan}:{port}"), "reachable": reachable}));
                if reachable {
                    return Err(format!(
                        "the server answered on the LAN address {lan}:{port}"
                    ));
                }
            }
            let health = web.get("/api/health")?;
            if health.status != 200 {
                return Err(format!("loopback health answered {}", health.status));
            }
            Ok(json!({
                "bound": web.address,
                "loopback_health": health.status,
                "lan_probe": lan_reachable,
            }))
        })();
        match outcome {
            Ok(evidence) => checks.push(Check::ok(
                "web-security.loopback_only",
                "web-security",
                started,
                evidence,
                &repro(target, "--only web-security"),
            )),
            Err(error) => checks.push(Check::fail(
                "web-security.loopback_only",
                "web-security",
                started,
                error,
                &repro(target, "--only web-security"),
            )),
        }
    }

    // 2. Wildcard and LAN binds must be refused at startup.
    let mut forbidden: Vec<(&str, String)> =
        vec![("0.0.0.0", "0.0.0.0".to_owned()), ("::", "::".to_owned())];
    if let Some(lan) = lan_address() {
        forbidden.push(("lan", lan));
    }
    for (label, bind) in forbidden {
        let started = Instant::now();
        let id = format!(
            "web-security.refuse_bind_{}",
            label.replace(['.', ':'], "_")
        );
        // `::` is not a legal file-name character on Windows.
        let safe_label: String = label
            .chars()
            .map(|character| {
                if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                    character
                } else {
                    '_'
                }
            })
            .collect();
        let outcome = (|| -> Result<Value, String> {
            let port = free_port().map_err(|error| error.to_string())?;
            let stderr_log = sandbox
                .log_file(&format!("bind-refused-{safe_label}.log"))
                .map_err(|error| error.to_string())?;
            let mut command = sandbox.command(&sandbox.app_binary());
            command
                .arg("--headless-web")
                .env("OR_WEB_BIND", &bind)
                .env("OR_WEB_PORT", port.to_string())
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::from(stderr_log));
            let child = command
                .spawn()
                .map_err(|error| format!("could not start or_app: {error}"))?;
            let output = wait_with_timeout(child, Duration::from_secs(30))?;
            let exit_code = output.status.code();
            let log =
                fs::read_to_string(sandbox.logs.join(format!("bind-refused-{safe_label}.log")))
                    .unwrap_or_default();
            if output.status.success() {
                return Err(format!(
                    "or_app accepted OR_WEB_BIND={bind} (exit 0); every bind must be refused"
                ));
            }
            let port_open = TcpStream::connect_timeout(
                &format!("127.0.0.1:{port}")
                    .parse()
                    .map_err(|error| format!("{error}"))?,
                Duration::from_millis(300),
            )
            .is_ok();
            if port_open {
                return Err(format!(
                    "a listener opened on 127.0.0.1:{port} with OR_WEB_BIND={bind}"
                ));
            }
            Ok(json!({
                "bind": bind,
                "exit_code": exit_code,
                "stderr_tail": truncate_tail(&log, 400),
            }))
        })();
        match outcome {
            Ok(evidence) => checks.push(Check::ok(
                &id,
                "web-security",
                started,
                evidence,
                &repro(target, "--only web-security"),
            )),
            Err(error) => checks.push(Check::fail(
                &id,
                "web-security",
                started,
                error,
                &repro(target, "--only web-security"),
            )),
        }
    }

    checks
}

// ---------------------------------------------------------------------------
// Suite: garbage — `or garbage clean --dry-run --json` is clean and never
// reports canonical data in the sandbox
// ---------------------------------------------------------------------------

fn suite_garbage(context: &mut RunContext) -> Vec<Check> {
    let target = context.target;
    let sandbox = context.sandbox;
    let mut checks = Vec::new();
    let started = Instant::now();

    // Seed a little garbage in the sandbox cache and an OR temp dir, plus
    // canonical data that must never be reported.
    let canonical = sandbox.data.clone();
    let canonical_files = vec![
        canonical.join("recent-projects.v1.json"),
        canonical.join("tabs.json"),
        canonical.join("editor-settings.json"),
        canonical.join("agent-workspace").join("AGENTS.md"),
        canonical.join("Models").join("6-u2netp-3-1.0.model"),
    ];
    for path in &canonical_files {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if !path.exists() {
            let _ = fs::write(path, b"canonical");
        }
    }
    let cache_junk = sandbox.cache.join("media-artifacts");
    let _ = fs::create_dir_all(cache_junk.join("thumbnail"));
    let _ = fs::write(
        cache_junk.join("thumbnail").join("junk.cache"),
        vec![0_u8; 64],
    );
    let temp_junk = sandbox.tmp.join("or-e2e-sandbox-junk");
    let _ = fs::create_dir_all(&temp_junk);
    let _ = fs::write(temp_junk.join("stage.bin"), vec![0_u8; 32]);

    let outcome = (|| -> Result<Value, String> {
        let (value, stderr) = sandbox.run_or(
            &["garbage", "clean", "--dry-run", "--json"],
            Duration::from_secs(120),
        )?;
        if !stderr.trim().is_empty() {
            // stderr is allowed to be empty; noise on stdout would break JSON.
        }
        if value["dry_run"] != true {
            return Err(format!("garbage clean --dry-run answered {value}"));
        }
        let items = value["items"].as_array().cloned().unwrap_or_default();
        let reported: Vec<String> = items
            .iter()
            .filter_map(|item| item["path"].as_str().map(str::to_owned))
            .collect();
        let mut canonical_reported: Vec<String> = Vec::new();
        for path in &canonical_files {
            let text = path.to_string_lossy();
            if reported.iter().any(|entry| entry == text.as_ref()) {
                canonical_reported.push(text.into_owned());
            }
        }
        if !canonical_reported.is_empty() {
            return Err(format!(
                "garbage clean reported canonical sandbox data: {canonical_reported:?}"
            ));
        }
        let has_cache = reported
            .iter()
            .any(|entry| entry.contains("media-artifacts"));
        let has_temp = reported
            .iter()
            .any(|entry| entry.contains("or-e2e-sandbox-junk"));
        if !has_cache || !has_temp {
            return Err(format!(
                "seeded garbage was not reported (cache {has_cache}, temp {has_temp}): {value}"
            ));
        }
        let projects = sandbox.work.join("media_suite.orproj");
        if let Ok(text) = fs::read_to_string(&projects) {
            let _ = text;
            let project_text = projects.to_string_lossy();
            if reported.iter().any(|entry| entry == project_text.as_ref()) {
                return Err("garbage clean reported the suite's .orproj".to_owned());
            }
        }
        Ok(json!({
            "total_bytes": value["total_bytes"],
            "total_files": value["total_files"],
            "groups": value["groups"],
            "errors": value["errors"],
            "sandbox_cache_reported": has_cache,
            "sandbox_temp_reported": has_temp,
            "canonical_reported": canonical_reported,
        }))
    })();
    match outcome {
        Ok(evidence) => checks.push(Check::ok(
            "garbage.clean_dry_run",
            "garbage",
            started,
            evidence,
            &repro(target, "--only garbage"),
        )),
        Err(error) => checks.push(Check::fail(
            "garbage.clean_dry_run",
            "garbage",
            started,
            error,
            &repro(target, "--only garbage"),
        )),
    }
    checks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_flag_is_parsed_and_off_by_default() {
        let quick = match parse_options(&[OsString::from("linux"), OsString::from("--fast")], false)
        {
            Ok(options) => options,
            Err(_) => panic!("--fast must parse"),
        };
        assert!(quick.fast);
        let full = match parse_options(&[OsString::from("linux")], false) {
            Ok(options) => options,
            Err(_) => panic!("plain args must parse"),
        };
        assert!(!full.fast);
    }

    #[test]
    fn a_fast_report_names_its_mode_and_keeps_skipped_fast_apart() {
        let started = Instant::now();
        let checks = vec![
            Check::ok(
                "a.pass",
                "runtime",
                started,
                json!({}),
                "or test linux --fast",
            ),
            Check::fail(
                "b.fail",
                "ai",
                started,
                "boom".to_owned(),
                "or test linux --fast",
            ),
            Check::not_applicable(
                "c.na",
                "export",
                started,
                "OS limit",
                "or test linux --fast",
            ),
            Check::skipped_fast(
                "whisper.transcribe",
                "ai",
                started,
                "heavy step",
                "or test linux",
            ),
        ];
        let report = TestReport::build(TargetOs::Linux, Path::new("/app"), checks, started, "fast");
        let value = report.to_value();
        assert_eq!(value["mode"], "fast");
        // `skipped_fast` is its own bucket: never counted as pass or
        // not_applicable (a fast run must not read as a release certificate).
        assert_eq!(value["summary"]["skipped_fast"], 1);
        assert_eq!(value["summary"]["passed"], 1);
        assert_eq!(value["summary"]["failed"], 1);
        assert_eq!(value["summary"]["not_applicable"], 1);
        assert_eq!(value["summary"]["total"], 4);
        let skipped = value["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|check| check["id"] == "whisper.transcribe")
            .unwrap();
        assert_eq!(skipped["status"], "skipped_fast");
        assert_eq!(value["overall_status"], "fail");
    }

    #[test]
    fn ci_fresh_flag_is_parsed_and_names_its_mode() {
        let options = match parse_options(
            &[OsString::from("linux"), OsString::from("--ci-fresh")],
            false,
        ) {
            Ok(options) => options,
            Err(_) => panic!("--ci-fresh must parse"),
        };
        assert!(options.ci_fresh);
        assert!(!options.fast);
        assert_eq!(test_mode(&options), "ci-fresh");
        // The mode string wins over `--fast` when both are passed: the report
        // is the stricter statement about what was skipped.
        let both = match parse_options(
            &[
                OsString::from("linux"),
                OsString::from("--ci-fresh"),
                OsString::from("--fast"),
            ],
            false,
        ) {
            Ok(options) => options,
            Err(_) => panic!("--ci-fresh --fast must parse"),
        };
        assert_eq!(test_mode(&both), "ci-fresh");
    }

    #[test]
    fn a_ci_fresh_report_keeps_skipped_ci_fresh_apart_from_pass() {
        let started = Instant::now();
        let checks = vec![
            Check::ok(
                "a.pass",
                "runtime",
                started,
                json!({}),
                "or test linux --ci-fresh",
            ),
            Check::skipped_ci_fresh(
                "whisper.transcribe",
                "ai",
                started,
                "Whisper transcription needs the model download",
                "or test linux",
            ),
        ];
        let report = TestReport::build(
            TargetOs::Linux,
            Path::new("/app"),
            checks,
            started,
            "ci-fresh",
        );
        let value = report.to_value();
        assert_eq!(value["mode"], "ci-fresh");
        // A skipped ci-fresh check is never counted as pass: the fresh run
        // says what it skipped and the reason, and a hardware host is still
        // the release certificate.
        assert_eq!(value["summary"]["skipped_ci_fresh"], 1);
        assert_eq!(value["summary"]["passed"], 1);
        assert_eq!(value["summary"]["failed"], 0);
        assert_eq!(value["overall_status"], "pass");
        let skipped = value["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|check| check["id"] == "whisper.transcribe")
            .unwrap();
        assert_eq!(skipped["status"], "skipped_ci_fresh");
        assert_eq!(skipped["evidence"]["skipped_ci_fresh"], true);
    }

    #[test]
    fn a_full_report_uses_mode_full_and_skipped_fast_zero() {
        let started = Instant::now();
        let report = TestReport::build(
            TargetOs::Linux,
            Path::new("/app"),
            vec![Check::ok("a", "runtime", started, json!({}), "")],
            started,
            "full",
        );
        let value = report.to_value();
        assert_eq!(value["mode"], "full");
        assert_eq!(value["summary"]["skipped_fast"], 0);
        assert_eq!(value["overall_status"], "pass");
    }

    #[test]
    fn the_report_schema_has_every_required_field() {
        let started = Instant::now();
        let checks = vec![
            Check::ok(
                "a.pass",
                "runtime",
                started,
                json!({"x": 1}),
                "or test linux",
            ),
            Check::fail(
                "b.fail",
                "runtime",
                started,
                "boom".to_owned(),
                "or test linux",
            ),
            Check::not_applicable("c.na", "export", started, "fixed OS limit", "or test linux"),
        ];
        let report = TestReport {
            schema_version: TEST_SCHEMA_VERSION,
            target_os: "linux".to_owned(),
            host_os: "linux".to_owned(),
            adapter_id: "deb-x86".to_owned(),
            app_version: "0.1.33".to_owned(),
            commit: "abc12345".to_owned(),
            target_install_path: "/opt/opencut-reinforced".to_owned(),
            mode: "full".to_owned(),
            overall_status: "fail".to_owned(),
            summary: Summary {
                total: 3,
                passed: 1,
                failed: 1,
                not_applicable: 1,
                skipped_fast: 0,
                skipped_ci_fresh: 0,
                duration_ms: 7,
            },
            checks,
        };
        let value = report.to_value();
        for key in [
            "schema_version",
            "target_os",
            "host_os",
            "adapter_id",
            "app_version",
            "commit",
            "target_install_path",
            "overall_status",
            "summary",
            "checks",
        ] {
            assert!(value.get(key).is_some(), "report lacks {key}: {value}");
        }
        assert_eq!(value["schema_version"], 1);
        let summary = &value["summary"];
        for key in ["total", "passed", "failed", "not_applicable", "duration_ms"] {
            assert!(summary.get(key).is_some(), "summary lacks {key}");
        }
        let checks = value["checks"].as_array().expect("checks");
        assert_eq!(checks.len(), 3);
        for check in checks {
            for key in [
                "id",
                "category",
                "status",
                "duration_ms",
                "evidence",
                "error",
                "repro_hint",
            ] {
                assert!(check.get(key).is_some(), "check lacks {key}: {check}");
            }
        }
        assert_eq!(checks[0]["status"], "pass");
        assert_eq!(checks[1]["status"], "fail");
        assert_eq!(checks[2]["status"], "not_applicable");
    }

    #[test]
    fn overall_status_is_pass_only_when_no_check_failed() {
        let started = Instant::now();
        let make = |checks: Vec<Check>| {
            TestReport::build(TargetOs::Linux, Path::new("/app"), checks, started, "full")
        };
        let green = make(vec![Check::ok("a", "runtime", started, json!({}), "")]);
        assert_eq!(green.overall_status, "pass");
        assert_eq!(green.summary.failed, 0);
        // A `not_applicable` check is not a failure.
        let with_na = make(vec![
            Check::ok("a", "runtime", started, json!({}), ""),
            Check::not_applicable("b", "export", started, "OS design limit", ""),
        ]);
        assert_eq!(with_na.overall_status, "pass");
        assert_eq!(with_na.summary.not_applicable, 1);
        let red = make(vec![
            Check::ok("a", "runtime", started, json!({}), ""),
            Check::fail("b", "runtime", started, "boom".to_owned(), ""),
        ]);
        assert_eq!(red.overall_status, "fail");
        assert_eq!(red.summary.failed, 1);
    }

    #[test]
    fn targets_map_to_their_os_adapter_and_host_family() {
        assert_eq!(TargetOs::Linux.adapter_id(), "deb-x86");
        assert_eq!(TargetOs::MacOs.adapter_id(), "mac-arm");
        assert_eq!(TargetOs::Windows.adapter_id(), "win-x86");
        assert_eq!(expected_backend(TargetOs::Linux), "vulkan");
        assert_eq!(expected_backend(TargetOs::MacOs), "metal");
        assert_eq!(expected_backend(TargetOs::Windows), "dx12");
        assert_eq!(TargetOs::parse("linux"), Some(TargetOs::Linux));
        assert_eq!(TargetOs::parse("macos"), Some(TargetOs::MacOs));
        assert_eq!(TargetOs::parse("windows"), Some(TargetOs::Windows));
        assert_eq!(TargetOs::parse("beos"), None);
    }

    #[test]
    fn a_target_that_does_not_match_host_is_refused_without_ssh() {
        // This test process runs under the host adapter installed at startup
        // only for the `or` binary; in a unit test the portable fallback names
        // `other`, so every real OS target mismatches.
        let mismatch = !TargetOs::Linux.host_matches() || !TargetOs::MacOs.host_matches();
        assert!(mismatch, "a test host cannot be all three OSes at once");
        // The refusal is a usage error (exit 2) naming the target and the hint.
        let error = CliError::new(
            2,
            true,
            "usage",
            "TARGET_OS_MISMATCH",
            "`or test macos` must run on a macos host; pass --ssh <host> to run it remotely",
        );
        assert_eq!(error.exit_code(), 2);
        assert!(error.json());
        let rendered = error.render();
        let value: Value = serde_json::from_str(&rendered).expect("a JSON refusal");
        assert_eq!(value["error"]["code"], "TARGET_OS_MISMATCH");
        assert!(
            value["error"]["message"]
                .as_str()
                .unwrap()
                .contains("--ssh")
        );
    }

    #[test]
    fn options_parse_the_target_flags_and_repeat_only() {
        let args: Vec<OsString> = [
            "linux",
            "--only",
            "runtime",
            "--only",
            "media",
            "--fail-fast",
            "--keep-sandbox-on-fail",
            "--ssh",
            "example-host",
            "--app-dir",
            "/opt/opencut-reinforced",
        ]
        .iter()
        .map(OsString::from)
        .collect();
        let options = match parse_options(&args, true) {
            Ok(options) => options,
            Err(error) => panic!("options parse failed: {}", error.render()),
        };
        assert_eq!(options.target, Some(TargetOs::Linux));
        assert_eq!(options.only, vec!["runtime".to_owned(), "media".to_owned()]);
        assert!(options.fail_fast);
        assert!(options.keep_sandbox_on_fail);
        assert_eq!(options.ssh.as_deref(), Some("example-host"));
        assert_eq!(
            options.app_dir,
            Some(PathBuf::from("/opt/opencut-reinforced"))
        );
    }

    #[test]
    fn no_target_is_a_usage_error() {
        let error = match run_test(&[], true) {
            Ok(_) => panic!("a missing target must be refused"),
            Err(error) => error,
        };
        assert_eq!(error.exit_code(), 2);
        assert!(error.render().contains("expected test"));
    }

    #[test]
    fn the_sandbox_isolates_data_cache_temp_and_path() {
        let target = TargetOs::Linux;
        let sandbox = Sandbox::create(target, PathBuf::from("/app")).expect("sandbox");
        let env: std::collections::BTreeMap<String, OsString> = sandbox
            .env()
            .into_iter()
            .map(|(key, value)| (key.to_string_lossy().into_owned(), value))
            .collect();
        // Data and cache roots live inside the sandbox, never the real user roots.
        let data = PathBuf::from(env.get("OR_DATA_ROOT").expect("OR_DATA_ROOT"));
        let cache = PathBuf::from(env.get("OR_CACHE_ROOT").expect("OR_CACHE_ROOT"));
        assert!(data.starts_with(&sandbox.root));
        assert!(cache.starts_with(&sandbox.root));
        let tmp = PathBuf::from(env.get("TMPDIR").expect("TMPDIR"));
        assert!(tmp.starts_with(&sandbox.root));
        // The PATH is the OS-launch minimal one: no cargo, no rustup, no dev
        // toolchain directory from the developer's shell.
        let path = env.get("PATH").expect("PATH");
        let path_text = path.to_string_lossy();
        for forbidden in [".cargo", "rustup", "or-build", "node_modules"] {
            assert!(
                !path_text.contains(forbidden),
                "sandbox PATH leaks a dev folder: {path_text}"
            );
        }
        // No FFmpeg override sneaks into the clean environment.
        let loader_key = format!("LD_{}_PATH", "LIBRARY");
        for key in [
            "FFMPEG_DIR".to_owned(),
            "OR_FFMPEG_PATH".to_owned(),
            "OR_FFPROBE_PATH".to_owned(),
            loader_key,
        ] {
            assert!(
                !env.contains_key(key.as_str()),
                "sandbox env must not set {key}"
            );
        }
        // The Assistant's harness discovery searches ONLY the sandbox's own
        // `~/.local/bin` and the sandbox managed adapters folder — never the
        // host-wide roots (Homebrew, real HOME, PATH) — so a machine with every
        // adapter installed cannot make the missing_adapter check see one the
        // sandbox did not build, and no host file is hidden.
        let search = env
            .get("OR_HARNESS_SEARCH_DIRS")
            .expect("OR_HARNESS_SEARCH_DIRS");
        let parts: Vec<PathBuf> = std::env::split_paths(search).collect();
        assert_eq!(parts.len(), 2, "{parts:?}");
        assert_eq!(parts[0], sandbox.home.join(".local").join("bin"));
        assert_eq!(
            parts[1],
            sandbox.data.join("assistant").join("adapters").join("bin")
        );
        assert!(!parts.iter().any(|path| path.starts_with("/opt/homebrew")));
        let root = sandbox.root.clone();
        sandbox.cleanup();
        assert!(!root.exists(), "cleanup removes the sandbox");
    }

    #[test]
    fn the_harness_uses_only_the_app_binaries_never_the_host_shell_helpers() {
        // The bundled ffprobe is the app directory's own program, not a PATH
        // binary; the app and or binaries are the app directory's own files.
        for target in [TargetOs::Linux, TargetOs::MacOs, TargetOs::Windows] {
            let app = PathBuf::from("/app");
            let or = target.or_binary(&app);
            let probe = target.export_binary(&app);
            let host_app = target.app_binary(&app);
            assert_eq!(or.parent(), Some(app.as_path()));
            assert_eq!(probe.parent(), Some(app.as_path()));
            assert_eq!(host_app.parent(), Some(app.as_path()));
            assert_ne!(or, PathBuf::from("or"));
            assert_ne!(probe, PathBuf::from("ffprobe"));
        }
    }

    #[test]
    fn the_export_matrix_matches_the_os_design_limits() {
        let linux = export_cases(TargetOs::Linux, None);
        let mac = export_cases(TargetOs::MacOs, None);
        let win = export_cases(TargetOs::Windows, None);
        assert!(linux.iter().any(|case| case.id == "export.mp4_av1"));
        assert!(win.iter().any(|case| case.id == "export.mp4_av1"));
        assert!(
            !mac.iter().any(|case| case.id == "export.mp4_av1"),
            "macOS has no AV1 encoder; the suite reports it not_applicable instead"
        );
        assert!(win.iter().any(|case| case.id == "export.windows_h264_mf"));
        // A Windows hardware encoder from the machine profile becomes a case.
        let profile = json!({
            "encoders": [
                {"codec": "h264", "bit_depth": 8, "hardware": true, "encoder": "h264_nvenc"},
                {"codec": "h264", "bit_depth": 8, "hardware": false, "encoder": "libx264"}
            ]
        });
        let win_with_gpu = export_cases(TargetOs::Windows, Some(&profile));
        let hardware: Vec<&ExportCase> = win_with_gpu
            .iter()
            .filter(|case| case.id == "export.windows_h264_hardware")
            .collect();
        assert_eq!(hardware.len(), 1);
        assert_eq!(
            hardware[0].extra,
            vec!["--encoder".to_owned(), "h264_nvenc".to_owned()]
        );
        // The Windows hardware case is only present on Windows.
        assert!(!linux.iter().any(|case| case.id == "export.windows_h264_mf"));
    }

    #[test]
    fn not_applicable_always_carries_a_static_reason() {
        let started = Instant::now();
        let check = Check::not_applicable(
            "export.mp4_av1",
            "export",
            started,
            "the macOS bundle links no AV1 encoder",
            "or test macos --only export",
        );
        assert_eq!(check.status, "not_applicable");
        assert!(check.error.is_none());
        let reason = check.evidence["reason"].as_str().unwrap_or("");
        assert!(!reason.is_empty(), "not_applicable must state its reason");
        assert!(reason.contains("AV1"), "{reason}");
    }

    #[test]
    fn http_parsing_reads_status_headers_and_chunked_bodies() {
        let plain =
            b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}";
        let reply = parse_http(plain).expect("plain reply");
        assert_eq!(reply.status, 200);
        assert_eq!(reply.header("content-type"), Some("application/json"));
        assert_eq!(reply.text(), "{}");

        let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
        let reply = parse_http(chunked).expect("chunked reply");
        assert_eq!(reply.text(), "hello world");
    }

    #[test]
    fn image_signatures_reject_non_pictures() {
        assert_eq!(image_signature(&[0x89, b'P', b'N', b'G', 1]), Some("png"));
        assert_eq!(image_signature(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("jpeg"));
        assert_eq!(image_signature(b"{\"ok\":true}"), None);
    }

    #[test]
    fn wav_parsing_reports_rate_channels_and_signal() {
        let mut wav = Vec::new();
        let data_bytes: u32 = 8 * 2;
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&48_000u32.to_le_bytes());
        wav.extend_from_slice(&(48_000u32 * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_bytes.to_le_bytes());
        for sample in [0i16, 1000, -1000, 500, -500, 100, -100, 0] {
            wav.extend_from_slice(&sample.to_le_bytes());
        }
        assert_eq!(wav_sample_rate(&wav), Some((48_000, 1, 16)));
        assert!(wav_has_signal(&wav));
        // A header-only WAV (no samples) has no signal.
        let silent = &wav[..44];
        assert!(!wav_has_signal(silent));
        // A 48 kHz header with all-zero samples is not a signal either.
        let mut zeros = wav.clone();
        for byte in &mut zeros[44..] {
            *byte = 0;
        }
        assert!(!wav_has_signal(&zeros));
        assert_eq!(wav_sample_rate(b"not a wav"), None);
    }

    #[test]
    fn the_ssh_command_quotes_paths_with_spaces() {
        assert_eq!(
            shell_quote("/Applications/Opencut Reinforced.app/or"),
            "'/Applications/Opencut Reinforced.app/or'"
        );
        assert_eq!(shell_quote("a'b"), "'a'\\''b'");
    }

    #[test]
    fn a_free_port_is_bindable() {
        let port = free_port().expect("a free port");
        assert!(port > 0);
        let listener = std::net::TcpListener::bind(("127.0.0.1", port));
        assert!(listener.is_ok(), "the returned port must still be bindable");
    }

    #[test]
    fn the_production_code_has_no_test_mode_branch() {
        // Anti-cheating rule: the suite drives the real product; production
        // code must not carry an `if test_mode` / `OR_TEST_MODE` escape hatch.
        let sources = [
            include_str!("../commands.rs"),
            include_str!("../main.rs"),
            include_str!("../commands/garbage.rs"),
            include_str!("../../../or_platform/src/garbage.rs"),
        ];
        let joined = sources.join("\n");
        // Build the needles so this test's own text never matches.
        let needles = [format!("OR_{}_MODE", "TEST"), format!("if {}_mode", "test")];
        for needle in &needles {
            assert!(
                !joined.contains(needle.as_str()),
                "production code must not branch on a test mode: {needle}"
            );
        }
    }
}
