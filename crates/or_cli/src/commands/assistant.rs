//! `or assistant install-adapter` — install an ACP adapter into OR's own
//! managed folder (`<app_data_root>/assistant/adapters/<kind>`), the same
//! folder and the same npm package table the Web Remote route
//! `POST /api/assistant/install-adapter` and the desktop Assistant settings
//! dialog use.
//!
//! Installs are unprivileged (no sudo/Admin), land inside `app_data_root()` so
//! `OR_DATA_ROOT` isolates a test sandbox, and are atomic/idempotent: a failed
//! `npm install` leaves no half-installed folder behind and prints the real
//! stderr tail.

use super::{CliError, Options, json_string};
use serde_json::Value;
use std::ffi::OsString;

/// Every verb `or assistant` accepts.
pub(super) const ASSISTANT_ACTIONS: [&str; 2] = ["install-adapter", "adapters"];

pub(super) fn run_assistant(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            format!(
                "expected assistant {}",
                super::join_actions(&ASSISTANT_ACTIONS)
            ),
        ));
    };
    match action {
        "install-adapter" | "install-acp" => run_install_adapter(&args[1..], json),
        "adapters" => run_adapters(&args[1..], json),
        _ => Err(CliError::usage(
            json,
            format!(
                "unknown assistant action; expected {}",
                super::join_actions(&ASSISTANT_ACTIONS)
            ),
        )),
    }
}

fn run_install_adapter(args: &[OsString], json: bool) -> Result<String, CliError> {
    // A bare harness kind (`or assistant install-adapter codex [, --connect]`) is
    // a positional word; `--kind codex` stays accepted for symmetry with the
    // API body (`harness_kind`). Everything else is an option the shared parser
    // validates so an unknown flag is a usage refusal, never silently ignored.
    let mut positional_kind: Option<String> = None;
    let mut flag_args: Vec<OsString> = Vec::new();
    for argument in args {
        let text = argument.to_string_lossy();
        if !text.starts_with('-') && positional_kind.is_none() {
            positional_kind = Some(text.into_owned());
            continue;
        }
        flag_args.push(argument.clone());
    }
    let options = Options::parse_with(&flag_args, &["--kind"], &[], &["--connect"], json)?;
    let kind = options
        .value("--kind")
        .and_then(|value| value.to_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .or(positional_kind);
    let Some(kind) = kind else {
        return Err(CliError::usage(
            json,
            "assistant install-adapter needs a harness kind: codex | claude-code | pi".to_owned(),
        ));
    };
    match or_web::install_acp_adapter_locked(&kind) {
        Ok(value) => {
            let answer = serde_json::json!({
                "ok": true,
                "kind": kind,
                "installed": value,
                "connect": options.flag("--connect"),
            });
            if json {
                Ok(json_string(answer))
            } else {
                let directory = value
                    .get("directory")
                    .and_then(Value::as_str)
                    .unwrap_or("(unknown folder)");
                let launcher = value.get("launcher").and_then(Value::as_str).unwrap_or("");
                Ok(format!(
                    "installed {kind} ACP adapter into {directory} ({launcher})"
                ))
            }
        }
        Err(error) => Err(CliError::new(
            match &error {
                or_web::AdapterInstallError::UnknownKind(_) => 2,
                _ => 1,
            },
            json,
            "assistant",
            error.code(),
            error.message(),
        )),
    }
}

fn run_adapters(_args: &[OsString], json: bool) -> Result<String, CliError> {
    let root = or_web::adapters_root_for_cli();
    let mut rows = Vec::new();
    for entry in or_web::acp_adapter_packages() {
        rows.push(serde_json::json!({
            "kind": entry.kind,
            "package": entry.package,
            "command": entry.command,
            "cli": entry.cli,
            "installed": or_web::adapter_installed_in_place(entry.kind),
            "directory": root
                .as_ref()
                .map(|root| root.join(entry.kind).to_string_lossy().into_owned()),
        }));
    }
    let answer = serde_json::json!({
        "adapters_root": root.map(|path| path.to_string_lossy().into_owned()),
        "adapters": rows,
    });
    if json {
        Ok(json_string(answer))
    } else {
        let mut lines = Vec::new();
        if let Some(rows) = answer["adapters"].as_array() {
            for entry in rows {
                lines.push(format!(
                    "{}: {} ({})",
                    entry["kind"].as_str().unwrap_or(""),
                    entry["package"].as_str().unwrap_or(""),
                    if entry["installed"].as_bool() == Some(true) {
                        "installed"
                    } else {
                        "not installed"
                    }
                ));
            }
        }
        Ok(lines.join("\n"))
    }
}
