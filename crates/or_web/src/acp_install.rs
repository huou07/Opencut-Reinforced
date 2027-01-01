//! In-place installer for the ACP adapters OR launches itself.
//!
//! Several harness kinds are distributed as a plain CLI plus a separate ACP
//! adapter package (`codex` -> `@agentclientprotocol/codex-acp` (the live
//! package; `@zed-industries/codex-acp` is deprecated), `claude` ->
//! `@zed-industries/claude-code-acp`, `pi` -> `pi-acp`). OR only drives the
//! adapter, so a machine that installed the CLI (or has no harness at all) sees
//! the gap as `missing_adapter` in `/api/assistant/status`.
//!
//! This module closes that gap without asking for sudo/Admin and without
//! polluting the user's global npm prefix: every adapter is installed into
//! OR's own folder under `app_data_root()`:
//!
//! ```text
//! <app_data_root>/assistant/adapters/<kind>/
//!     package.json            (the npm package installed here)
//!     node_modules/.bin/<cmd> (the adapter launcher: POSIX symlink / .cmd shim)
//! ```
//!
//! `assistant/adapters/bin/` holds one small launcher per installed adapter
//! (a symlink or shim pointing at the package's own launcher). `harness_directories()`
//! puts that bin folder first, so once an install finishes the ordinary
//! harness discovery finds the adapter — and the stale global CLI never wins.
//!
//! The install is atomic/idempotent: npm installs into a private staging folder
//! beside the target (`.staging-<pid>-<stamp>`), and the staged folder is only
//! renamed into place once its launcher exists. A failure (missing node/npm,
//! dropped network, a package with no launcher) removes the staging folder and
//! leaves the previous install exactly as it was; the caller gets the real
//! stderr tail so the UI can say why it failed.

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// One harness kind whose ACP adapter is an npm package installed beside a
/// plain CLI. `kind` matches the `Harness.kind` spelling used by `HARNESSES`.
pub struct AcpAdapterPackage {
    pub kind: &'static str,
    /// The npm package name, passed to `npm install --prefix <dir>`.
    pub package: &'static str,
    /// The launcher name the package writes into `node_modules/.bin` and that
    /// OR's harness discovery searches for (`Harness.command`).
    pub command: &'static str,
    /// The plain CLI the adapter wraps; `missing_adapter` is true when it is
    /// on this host but the adapter is not.
    pub cli: &'static str,
}

/// The official allowlist of ACP adapter packages OR can install in place.
///
/// Every row is a harness kind OR already knows in `HARNESSES`. Harnesses that
/// speak their own protocol (`dsh`, `opencode`, `command-code`) or ship their
/// adapter with the CLI are deliberately absent: there is nothing to install
/// for them.
pub(crate) const ACP_ADAPTER_PACKAGES: &[AcpAdapterPackage] = &[
    AcpAdapterPackage {
        kind: "codex",
        package: "@agentclientprotocol/codex-acp",
        command: "codex-acp",
        cli: "codex",
    },
    AcpAdapterPackage {
        kind: "claude-code",
        package: "@zed-industries/claude-code-acp",
        command: "claude-code-acp",
        cli: "claude",
    },
    AcpAdapterPackage {
        kind: "pi",
        package: "pi-acp",
        command: "pi-acp",
        cli: "pi",
    },
];

/// The allowlist as a public slice (CLI listing).
pub fn acp_adapter_packages() -> &'static [AcpAdapterPackage] {
    ACP_ADAPTER_PACKAGES
}

/// The managed adapters folder for the `or` CLI listing.
pub fn adapters_root_for_cli() -> Option<PathBuf> {
    adapters_root().ok()
}

/// Looks up the allowlisted package for a harness kind (or one of its wire
/// aliases: `claude`/`claude_code`, `codex-acp`, `pi-acp`).
pub fn acp_adapter_package(kind: &str) -> Option<&'static AcpAdapterPackage> {
    let normalized = kind.trim().to_ascii_lowercase();
    let canonical = match normalized.as_str() {
        "codex" | "codex-acp" => "codex",
        "claude-code" | "claude_code" | "claude" | "claude-code-acp" => "claude-code",
        "pi" | "pi-acp" => "pi",
        _ => return None,
    };
    ACP_ADAPTER_PACKAGES
        .iter()
        .find(|entry| entry.kind == canonical)
}

/// Why one adapter install failed, with the real stderr tail npm printed.
#[derive(Debug)]
pub enum AdapterInstallError {
    UnknownKind(String),
    MissingTool {
        tool: &'static str,
        hint: String,
    },
    Io(String),
    NpmFailed {
        status: Option<i32>,
        stderr_tail: String,
    },
    LauncherMissing {
        package: String,
        command: String,
        staging: PathBuf,
    },
}

impl AdapterInstallError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnknownKind(_) => "ASSISTANT_ADAPTER_UNKNOWN",
            Self::MissingTool { tool, .. } if *tool == "node" => "ASSISTANT_ADAPTER_NODE_MISSING",
            Self::MissingTool { .. } => "ASSISTANT_ADAPTER_NPM_MISSING",
            Self::Io(_) => "ASSISTANT_ADAPTER_IO",
            Self::NpmFailed { .. } => "ASSISTANT_ADAPTER_INSTALL_FAILED",
            Self::LauncherMissing { .. } => "ASSISTANT_ADAPTER_LAUNCHER_MISSING",
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::UnknownKind(kind) => format!(
                "`{kind}` has no ACP adapter package OR installs in place; install its harness from the vendor instead."
            ),
            Self::MissingTool { tool, hint } => {
                format!(
                    "The `{tool}` runtime is required to install an ACP adapter, but it was not found on this host. {hint}"
                )
            }
            Self::Io(detail) => format!("The ACP adapter folder could not be prepared: {detail}"),
            Self::NpmFailed {
                status,
                stderr_tail,
            } => {
                let code = status
                    .map(|code| format!("exit code {code}"))
                    .unwrap_or_else(|| "no exit code".to_owned());
                if stderr_tail.trim().is_empty() {
                    format!("`npm install` failed ({code}) without printing a reason.")
                } else {
                    format!("`npm install` failed ({code}): {}", stderr_tail.trim())
                }
            }
            Self::LauncherMissing {
                package,
                command,
                staging,
            } => format!(
                "`npm install` finished but the package `{package}` wrote no `{command}` launcher under {}.",
                staging.join("node_modules").join(".bin").display()
            ),
        }
    }
}

/// Where every ACP adapter OR installs lives: `<app_data_root>/assistant/adapters`.
///
/// `app_data_root()` honours `OR_DATA_ROOT` on every host (Linux/macOS/Windows),
/// so a test sandbox names its own folder and the real machine is never touched.
pub(crate) fn adapters_root() -> Result<PathBuf, AdapterInstallError> {
    let data_root = or_platform::host().app_data_root().ok_or_else(|| {
        AdapterInstallError::Io("this host has no application data root".to_owned())
    })?;
    Ok(data_root.join("assistant").join("adapters"))
}

/// The bin folder holding one launcher per installed adapter. It is placed at
/// the front of `harness_directories()` so an OR-installed adapter always wins
/// over a stale copy elsewhere on the machine.
pub(crate) fn adapters_bin_directory() -> Option<PathBuf> {
    adapters_root().ok().map(|root| root.join("bin"))
}

/// Whether the adapter for `kind` is already installed in OR's managed folder.
pub fn adapter_installed_in_place(kind: &str) -> bool {
    let Some(entry) = acp_adapter_package(kind) else {
        return false;
    };
    let Ok(root) = adapters_root() else {
        return false;
    };
    let prefix = root.join(entry.kind);
    launcher_in_prefix(&prefix, entry.command).is_some()
}

/// Finds the launcher a package install wrote under `prefix/node_modules/.bin`
/// (POSIX symlink or Windows `.cmd`/`.exe`/`.ps1` shim).
fn launcher_in_prefix(prefix: &Path, command: &str) -> Option<PathBuf> {
    let bin = prefix.join("node_modules").join(".bin");
    // The runnable Windows shims first: npm on Windows writes BOTH a bare
    // POSIX shell script `codex-acp` and `codex-acp.cmd`, and picking the bare
    // script (first in the old order) made CreateProcess fail with os error 193
    // when OR launched it. On POSIX only the bare name exists.
    for suffix in [".exe", ".cmd", ".bat", ".com", ""] {
        let candidate = bin.join(format!("{command}{suffix}"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn find_npm() -> Option<PathBuf> {
    let mut directories = crate::assistant::preferred_program_directories();
    if let Some(path) = std::env::var_os("PATH") {
        directories.extend(std::env::split_paths(&path));
    }
    // npm is a JavaScript shim: Windows publishes `npm.cmd`, POSIX `npm`.
    or_platform::find_in_directories(&directories, "npm")
        .or_else(|| or_platform::find_in_directories(&directories, "npm-cli"))
}

fn find_node() -> Option<PathBuf> {
    let mut directories = crate::assistant::preferred_program_directories();
    if let Some(path) = std::env::var_os("PATH") {
        directories.extend(std::env::split_paths(&path));
    }
    or_platform::find_in_directories(&directories, "node")
}

/// The npm command invocation: POSIX runs the script directly; Windows runs
/// the `.cmd` shim through `cmd.exe` under the UTF-8 code page with the
/// command line passed verbatim (`append_shell_command_line` seam), so a
/// user folder with Vietnamese diacritics or `& ( )` survives.
fn npm_command(npm: &Path, arguments: &[String]) -> (PathBuf, Vec<String>) {
    let extension = npm
        .extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if extension == "cmd" || extension == "bat" {
        let mut command_line = format!(
            "chcp 65001>nul & call \"{}\"",
            npm.to_string_lossy().replace('%', "%%")
        );
        for argument in arguments {
            command_line.push(' ');
            command_line.push_str(&command_quote(argument));
        }
        (
            PathBuf::from("cmd.exe"),
            vec![
                "/d".to_owned(),
                "/s".to_owned(),
                "/c".to_owned(),
                command_line,
            ],
        )
    } else {
        (npm.to_path_buf(), arguments.to_vec())
    }
}

fn command_quote(argument: &str) -> String {
    format!("\"{}\"", argument.replace('"', "\"\""))
}

/// Keeps a byte-bounded tail of a child's stderr (the last `limit` bytes, on a
/// char boundary).
fn stderr_tail(bytes: &[u8], limit: usize) -> String {
    let start = bytes.len().saturating_sub(limit);
    let mut start = start;
    while start < bytes.len() && !is_char_boundary(bytes, start) {
        start += 1;
    }
    String::from_utf8_lossy(&bytes[start..]).trim().to_owned()
}

fn is_char_boundary(bytes: &[u8], index: usize) -> bool {
    index >= bytes.len() || (bytes[index] & 0xC0) != 0x80
}

fn staging_directory(root: &Path, kind: &str) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or(0);
    root.join(format!(".staging-{kind}-{}-{stamp}", std::process::id()))
}

/// Installs one adapter package into `<app_data_root>/assistant/adapters/<kind>`
/// (or reuses an existing good install: idempotent).
pub fn install_acp_adapter(kind: &str) -> Result<Value, AdapterInstallError> {
    let entry = acp_adapter_package(kind)
        .ok_or_else(|| AdapterInstallError::UnknownKind(kind.to_owned()))?;
    let root = adapters_root()?;
    fs::create_dir_all(&root).map_err(|error| AdapterInstallError::Io(error.to_string()))?;
    let target = root.join(entry.kind);
    let bin = root.join("bin");
    fs::create_dir_all(&bin).map_err(|error| AdapterInstallError::Io(error.to_string()))?;

    // Idempotent: a previous successful install is kept; only the launcher in
    // the shared bin folder is refreshed (an upgrade may have regenerated it).
    if let Some(existing) = launcher_in_prefix(&target, entry.command) {
        link_launcher(&existing, &bin, entry.command)?;
        return Ok(json!({
            "kind": entry.kind,
            "package": entry.package,
            "command": entry.command,
            "installed": true,
            "reinstalled": false,
            "directory": target.to_string_lossy(),
            "launcher": existing.to_string_lossy(),
        }));
    }

    let node = find_node().ok_or_else(|| AdapterInstallError::MissingTool {
        tool: "node",
        hint: "Install Node.js 20 or newer from nodejs.org (or your package manager), then press Install ACP & Connect again.".to_owned(),
    })?;
    let npm = find_npm().ok_or_else(|| AdapterInstallError::MissingTool {
        tool: "npm",
        hint: "npm ships with Node.js; reinstall Node.js with the npm package, then press Install ACP & Connect again.".to_owned(),
    })?;

    let staging = staging_directory(&root, entry.kind);
    if staging.exists() {
        let _ = fs::remove_dir_all(&staging);
    }
    fs::create_dir_all(&staging).map_err(|error| AdapterInstallError::Io(error.to_string()))?;
    // A package manifest beside the install so npm never walks up to an
    // unrelated `package.json` in a parent folder (and so the staging folder
    // is self-describing after a failed install is cleaned up).
    let manifest = json!({
        "name": format!("or-acp-adapter-{}", entry.kind),
        "private": true,
        "description": "ACP adapter managed by Opencut Reinforced",
        "dependencies": { entry.package: "latest" },
    });
    fs::write(
        staging.join("package.json"),
        serde_json::to_vec_pretty(&manifest).unwrap_or_default(),
    )
    .map_err(|error| AdapterInstallError::Io(error.to_string()))?;

    let arguments: Vec<String> = vec![
        "install".to_owned(),
        "--prefix".to_owned(),
        staging.to_string_lossy().into_owned(),
        "--no-audit".to_owned(),
        "--no-fund".to_owned(),
        "--loglevel=error".to_owned(),
        entry.package.to_owned(),
    ];
    let (program, args) = npm_command(&npm, &arguments);
    // Windows: the `.cmd` shim runs through `cmd.exe` and the command line is
    // passed verbatim through the adapter seam (std's argument quoting would
    // escape the embedded quotes as `\"`). POSIX runs the npm script directly.
    let mut child_command = if program == Path::new("cmd.exe") {
        let mut shell = Command::new(&program);
        shell.args(&args[..args.len().saturating_sub(1)]);
        or_platform::host().append_shell_command_line(&mut shell, &args[args.len() - 1]);
        shell
    } else {
        let mut direct = Command::new(&program);
        direct.args(&args);
        direct
    };
    // A launcher-window PATH is not the shell's: on a Finder-launched macOS app
    // `npm` is found in Homebrew's bin, but the `npm` script's `#!/usr/bin/env
    // node` resolves `node` through PATH, and `node` sits in that same folder
    // (not on Finder's `/usr/bin:/bin`). Put the folders node and npm were
    // found in first, then the inherited PATH, so the npm script's `env node`
    // and any node shebang it spawns resolve.
    let mut path_dirs: Vec<PathBuf> = Vec::new();
    for directory in [npm.parent(), node.parent()].into_iter().flatten() {
        let directory = directory.to_path_buf();
        if !path_dirs.iter().any(|existing| existing == &directory) {
            path_dirs.push(directory);
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        path_dirs.extend(std::env::split_paths(&path));
    }
    let path = std::env::join_paths(path_dirs)
        .map_err(|error| AdapterInstallError::Io(format!("PATH could not be built: {error}")))?;
    child_command
        .current_dir(&staging)
        .env_remove("NODE_OPTIONS")
        .env("PATH", path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    // Hide the console window (`CREATE_NO_WINDOW`) and put the child in its
    // own process group so a quit kills the npm tree.
    or_platform::host().configure_child_process(&mut child_command);
    let mut child = child_command
        .spawn()
        .map_err(|error| AdapterInstallError::Io(format!("npm could not start: {error}")))?;
    // Read stderr on a worker so a failing npm that fills the pipe never
    // blocks the wait below.
    let stderr_reader = child.stderr.take().map(|stderr| {
        thread::spawn(move || {
            let mut tail = Vec::new();
            let reader = BufReader::new(stderr);
            for line in reader.split(b'\n') {
                match line {
                    Ok(line) => {
                        tail.extend_from_slice(&line);
                        tail.push(b'\n');
                        if tail.len() > 64 * 1024 {
                            let keep = tail.len() - 32 * 1024;
                            tail.drain(..keep);
                        }
                    }
                    Err(_) => break,
                }
            }
            tail
        })
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => {
                if started.elapsed() > Duration::from_secs(600) {
                    let _ = or_platform::host().kill_process_tree(child.id());
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err(AdapterInstallError::Io(
                        "npm install timed out after 600 s".to_owned(),
                    ));
                }
                thread::sleep(Duration::from_millis(60));
            }
            Err(error) => break Err(AdapterInstallError::Io(error.to_string())),
        }
    };
    let stderr_bytes = stderr_reader
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    let tail = stderr_tail(&stderr_bytes, 2400);
    let status = match status {
        Ok(status) => status,
        Err(error) => {
            cleanup_staging(&staging);
            return Err(error);
        }
    };
    if !status.success() {
        cleanup_staging(&staging);
        return Err(AdapterInstallError::NpmFailed {
            status: status.code(),
            stderr_tail: tail,
        });
    }
    let Some(launcher) = launcher_in_prefix(&staging, entry.command) else {
        cleanup_staging(&staging);
        return Err(AdapterInstallError::LauncherMissing {
            package: entry.package.to_owned(),
            command: entry.command.to_owned(),
            staging,
        });
    };

    // Atomic swap: move the staged tree into place. A previous broken install
    // (a folder without a launcher) is moved aside and removed after the swap.
    let backup = root.join(format!(
        ".previous-{kind}-{}-{}",
        std::process::id(),
        started.elapsed().as_nanos()
    ));
    let had_previous = target.exists();
    if had_previous && let Err(error) = fs::rename(&target, &backup) {
        cleanup_staging(&staging);
        return Err(AdapterInstallError::Io(format!(
            "the previous adapter folder could not be moved aside: {error}"
        )));
    }
    if let Err(error) = fs::rename(&staging, &target) {
        if had_previous {
            let _ = fs::rename(&backup, &target);
        }
        cleanup_staging(&staging);
        return Err(AdapterInstallError::Io(format!(
            "the installed adapter could not be moved into place: {error}"
        )));
    }
    if had_previous {
        let _ = fs::remove_dir_all(&backup);
    }
    let installed_launcher = launcher_in_prefix(&target, entry.command).unwrap_or(launcher);
    link_launcher(&installed_launcher, &bin, entry.command)?;
    Ok(json!({
        "kind": entry.kind,
        "package": entry.package,
        "command": entry.command,
        "installed": true,
        "reinstalled": had_previous,
        "directory": target.to_string_lossy(),
        "launcher": installed_launcher.to_string_lossy(),
        "node": node.to_string_lossy(),
        "npm": npm.to_string_lossy(),
    }))
}

fn cleanup_staging(staging: &Path) {
    let _ = fs::remove_dir_all(staging);
}

/// Publishes the adapter launcher into the shared `bin/` folder that
/// `harness_directories()` searches first.
///
/// On POSIX the launcher is a symlink (or, where symlinks are unavailable, a
/// copy of the shim). On Windows the `.cmd` shim on its own is enough: it
/// already resolves `node.exe` relative to its own directory, so a tiny `.cmd`
/// wrapper that points at the installed launcher is written instead of a
/// symlink (Windows needs a privilege for symlinks).
fn link_launcher(launcher: &Path, bin: &Path, command: &str) -> Result<(), AdapterInstallError> {
    let extension = launcher
        .extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let windows = or_platform::host().identity().os == or_platform::OsFamily::Windows;
    if windows || extension == "cmd" || extension == "bat" {
        // Windows: a tiny `.cmd` wrapper that calls the package launcher (npm
        // `.cmd` shims, or the `.exe` launcher of claude-code/opencode). The
        // wrapper is what `harness_directories()` finds and what the `.cmd`
        // launch path handles; a POSIX shell script would be CreateProcess
        // error 193 here.
        let link = bin.join(format!("{command}.cmd"));
        let _ = fs::remove_file(&link);
        // A stale bare POSIX wrapper of an earlier (buggy) install must not
        // shadow the `.cmd` on a host that tries the bare name.
        let _ = fs::remove_file(bin.join(command));
        let launcher_path = launcher.to_string_lossy().replace('%', "%%");
        let call = if extension == "exe" {
            format!("\"{launcher_path}\" %*")
        } else {
            format!("call \"{launcher_path}\" %*")
        };
        let body = format!("@echo off\r\nchcp 65001>nul\r\n{call}\r\n");
        fs::write(&link, body).map_err(|error| AdapterInstallError::Io(error.to_string()))?;
        return Ok(());
    }
    if extension == "exe" {
        // A POSIX-side `.exe` launcher (not expected) falls through to the
        // symlink path below.
    }
    let link = bin.join(command);
    if link.exists() {
        let _ = fs::remove_file(&link);
    }
    match or_platform::host().recreate_symlink(launcher, &link) {
        Ok(()) => Ok(()),
        Err(_) => {
            // A host without symlink support (or a filesystem that refuses
            // them): the launcher resolves `../..` relative to its own path, so
            // write a tiny POSIX wrapper that execs the real launcher.
            let body = format!(
                "#!/bin/sh\nexec \"{}\" \"$@\"\n",
                launcher.to_string_lossy().replace('"', "\\\"")
            );
            fs::write(&link, body).map_err(|error| AdapterInstallError::Io(error.to_string()))?;
            or_platform::host()
                .set_executable(&link)
                .map_err(|error| AdapterInstallError::Io(error.to_string()))?;
            Ok(())
        }
    }
}

/// Serializes installs so two browser tabs pressing the button at once cannot
/// interleave their staging/rename steps.
pub(crate) fn install_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

/// Installs with the process-wide lock held.
pub fn install_acp_adapter_locked(kind: &str) -> Result<Value, AdapterInstallError> {
    let _guard = install_lock()
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    install_acp_adapter(kind)
}

/// The status row the `/api/assistant/status` harness list carries for a kind
/// whose adapter is an installable npm package: the package name, whether it
/// is installed in OR's folder, and where it would live.
pub(crate) fn adapter_install_info(kind: &str) -> Option<Value> {
    let entry = acp_adapter_package(kind)?;
    let installed = adapter_installed_in_place(entry.kind);
    let root = adapters_root().ok();
    let directory = root.as_ref().map(|root| root.join(entry.kind));
    let bin = root.as_ref().map(|root| root.join("bin"));
    Some(json!({
        "kind": entry.kind,
        "package": entry.package,
        "command": entry.command,
        "cli": entry.cli,
        "installed": installed,
        "directory": directory.map(|path| path.to_string_lossy().into_owned()),
        "bin": bin.map(|path| path.to_string_lossy().into_owned()),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_launcher_prefers_the_runnable_windows_shim_over_the_bare_script() {
        // npm on Windows writes BOTH `codex-acp` (a POSIX shell script) and
        // `codex-acp.cmd` into node_modules/.bin; picking the bare script made
        // CreateProcess answer os error 193 when OR launched the adapter.
        let prefix =
            std::env::temp_dir().join(format!("or-acp-launcher-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&prefix);
        let bin = prefix.join("node_modules").join(".bin");
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join("codex-acp"), "#!/bin/sh\n").unwrap();
        assert_eq!(
            launcher_in_prefix(&prefix, "codex-acp"),
            Some(bin.join("codex-acp"))
        );
        fs::write(bin.join("codex-acp.cmd"), "@echo off\r\n").unwrap();
        assert_eq!(
            launcher_in_prefix(&prefix, "codex-acp"),
            Some(bin.join("codex-acp.cmd")),
            "the .cmd shim wins once it exists"
        );
        // An .exe launcher (claude-code/opencode style) wins over both.
        fs::write(bin.join("codex-acp.exe"), b"MZ").unwrap();
        assert_eq!(
            launcher_in_prefix(&prefix, "codex-acp"),
            Some(bin.join("codex-acp.exe"))
        );
        let _ = fs::remove_dir_all(&prefix);
    }
}
