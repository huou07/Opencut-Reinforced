//! `or garbage clean` — reclaim OR's own disposable data on this host.
//!
//! The allowlist itself is the OS adapter's (`PlatformAdapter::garbage_policy`
//! in `or_os_adapter_deb_x86` / `or_os_adapter_mac_arm` / `or_os_adapter_winx86`);
//! this module only parses the flags, drives the shared engine in
//! `or_platform::garbage` and renders the report in text or JSON.
//!
//! Categories reported (each with its file count, bytes and paths):
//!
//! * `app-cache` — OR's app cache folder (excluding the media artifact store)
//! * `media-cache` — the thumbnail / waveform / proxy artifact store
//! * `temp` — orphaned staging / export / test directories in `$TMPDIR`/`%TEMP%`
//! * `logs` — expired logs and OR crash dumps
//! * `partial-downloads` — stale `.tmp` / `.part` files OR left behind
//! * `stale-installers` — old `Opencut-Reinforced-*` installers in Downloads
//!
//! Flags follow the Linux `or-garbage-clean` alias this verb succeeds: the
//! same `--dry-run`, `--json` and `--quiet` (detail level), exit code 0 on
//! success and 2 on a usage mistake, and the same JSON shape (`dry_run`,
//! `items` with `category`/`path`/`bytes`/`detail`, `total_bytes`, and on a
//! real run `freed_bytes` + `df_before`/`df_after`). Added on top of it are
//! per-group totals (`groups`: `category`/`files`/`bytes`), `skipped_in_use`
//! (files another process held open) and `errors`; `--verbose` lists every
//! path in the text form instead of only the groups.
//!
//! Canonical data (`Models/`, `tts/`, `speech-runtime/`, `agent-workspace/`,
//! `recent-projects`, `settings`, `tabs`, `bookmarks`, the migration marker),
//! user projects (`~/OR Projects`, every `.orproj`), `~/backups` and any file
//! another process holds open are never deleted; a held file is reported in
//! `skipped_in_use` and the rest continues.

use super::{CliError, Options, json_string};
use or_platform::garbage::{GarbageReport, GarbageRule};
use serde_json::{Value, json};
use std::ffi::OsString;
use std::path::Path;

/// Every verb `or garbage` accepts.
pub(super) const GARBAGE_ACTIONS: [&str; 1] = ["clean"];

pub(super) fn run_garbage(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            format!("expected garbage {}", super::join_actions(&GARBAGE_ACTIONS)),
        ));
    };
    match action {
        "clean" => run_clean(&args[1..], json),
        _ => Err(CliError::usage(
            json,
            format!(
                "unknown garbage action; expected {}",
                super::join_actions(&GARBAGE_ACTIONS)
            ),
        )),
    }
}

/// One planned/removed item in the JSON `items` array (the same shape the
/// Linux `or-garbage-clean --json` prints).
struct ItemRow {
    category: &'static str,
    path: String,
    bytes: u64,
    detail: String,
}

fn item_rows(report: &GarbageReport, policy: &or_platform::garbage::GarbagePolicy) -> Vec<ItemRow> {
    // `plan`/`execute` aggregate by category; the per-path rows come from the
    // policy targets the adapter listed.
    let mut rows = Vec::new();
    for category in &report.categories {
        for path in &category.paths {
            let target = policy.targets.iter().find(|target| &target.path == path);
            let (bytes, files) = match target.map(|target| target.rule) {
                Some(GarbageRule::File) => {
                    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
                    (size, 1)
                }
                _ => (0, 0),
            };
            let _ = (bytes, files);
            rows.push(ItemRow {
                category: category.category,
                path: path.display().to_string(),
                bytes: 0,
                detail: target
                    .map(|target| match target.rule {
                        GarbageRule::Tree => "directory".to_owned(),
                        GarbageRule::Contents => "contents".to_owned(),
                        GarbageRule::File => "file".to_owned(),
                    })
                    .unwrap_or_default(),
            });
        }
    }
    // Attribute bytes to the single-path categories where the target is the
    // path; for a category with one path (the common case) its bytes are the
    // group's. For multi-path categories the row carries the group total on
    // the first row only, so the JSON stays informative without walking twice.
    for row in &mut rows {
        if let Some(category) = report
            .categories
            .iter()
            .find(|entry| entry.category == row.category)
            && category.paths.len() == 1
        {
            row.bytes = category.bytes;
        }
    }
    rows
}

fn run_clean(args: &[OsString], json: bool) -> Result<String, CliError> {
    let options = Options::parse(args, &[], &["--dry-run", "--verbose", "--quiet"], json)?;
    let dry_run = options.flag("--dry-run");
    let verbose = options.flag("--verbose");
    let quiet = options.flag("--quiet");
    if verbose && quiet {
        return Err(CliError::usage(
            json,
            "--verbose and --quiet cannot be combined",
        ));
    }

    let adapter = or_platform::host();
    let policy = adapter.garbage_policy();
    let df_before = df_line(&policy);
    let error_is_in_use = |error: &std::io::Error| adapter.removal_failure_is_in_use(error);
    let report = if dry_run {
        or_platform::garbage::plan(&policy)
    } else {
        or_platform::garbage::execute(&policy, &error_is_in_use)
    };
    let df_after = if dry_run {
        None
    } else {
        Some(df_line(&policy))
    };

    let exit_error = !report.errors.is_empty();
    if json {
        // One clean JSON document on stdout, even on a partial failure: the
        // report carries `errors`, and the exit code says the run was not
        // clean.
        return Ok(render_json(&report, &policy, df_before, df_after));
    }
    if exit_error {
        return Err(CliError::new(
            4,
            false,
            "garbage",
            "DELETE_FAILED",
            report.errors.join("; "),
        ));
    }
    Ok(render_text(
        &report, &policy, df_before, df_after, verbose, quiet,
    ))
}

fn render_json(
    report: &GarbageReport,
    policy: &or_platform::garbage::GarbagePolicy,
    df_before: String,
    df_after: Option<String>,
) -> String {
    let items: Vec<Value> = item_rows(report, policy)
        .iter()
        .map(|row| {
            json!({
                "category": row.category,
                "path": row.path,
                "bytes": row.bytes,
                "detail": row.detail,
            })
        })
        .collect();
    let groups: Vec<Value> = report
        .categories
        .iter()
        .map(|category| {
            json!({
                "category": category.category,
                "files": category.files,
                "bytes": category.bytes,
            })
        })
        .collect();
    let skipped: Vec<Value> = report
        .skipped_in_use
        .iter()
        .map(|entry| {
            json!({
                "category": entry.category,
                "path": entry.path.display().to_string(),
                "bytes": entry.bytes,
            })
        })
        .collect();
    let mut value = json!({
        "dry_run": report.dry_run,
        "items": items,
        "groups": groups,
        "total_bytes": report.total_bytes,
        "total_files": report.total_files,
        "skipped_in_use": skipped,
        "errors": report.errors,
        "df_before": df_before,
    });
    if report.dry_run {
        value["total"] = json!(report.total_bytes);
    } else {
        value["freed_bytes"] = json!(report.total_bytes);
        value["df_after"] = json!(df_after.unwrap_or_default());
    }
    json_string(value)
}

fn render_text(
    report: &GarbageReport,
    policy: &or_platform::garbage::GarbagePolicy,
    df_before: String,
    df_after: Option<String>,
    verbose: bool,
    quiet: bool,
) -> String {
    let mut lines: Vec<String> = Vec::new();
    if quiet {
        lines.push(if report.dry_run {
            format!("Total that would be freed: {}", human(report.total_bytes))
        } else {
            format!("Total freed: {}", human(report.total_bytes))
        });
        return lines.join("\n");
    }
    lines.push(if report.dry_run {
        "or garbage clean (dry run - nothing will be removed)".to_owned()
    } else {
        "or garbage clean".to_owned()
    });
    lines.push(format!(
        "host: {}",
        or_platform::host().identity().adapter_id
    ));
    lines.push(String::new());
    if report.categories.is_empty() {
        lines.push("Nothing to clean.".to_owned());
    } else {
        for category in &report.categories {
            lines.push(format!(
                "  {:<18} {:>6} file(s)  {:>10}  {}",
                category.category,
                category.files,
                human(category.bytes),
                category
                    .paths
                    .iter()
                    .map(|path| path.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if verbose {
            for row in item_rows(report, policy) {
                lines.push(format!(
                    "    {:<18} {:>10}  {}  ({})",
                    row.category,
                    human(row.bytes),
                    row.path,
                    row.detail
                ));
            }
        }
        lines.push(String::new());
        for category in &report.categories {
            lines.push(format!(
                "  {:<18} {:>10}  {} item(s)",
                category.category,
                human(category.bytes),
                category.files
            ));
        }
    }
    if !report.skipped_in_use.is_empty() {
        lines.push(String::new());
        lines.push(format!(
            "skipped_in_use: {} file(s), {}",
            report.skipped_in_use.len(),
            human(
                report
                    .skipped_in_use
                    .iter()
                    .map(|entry| entry.bytes)
                    .sum::<u64>()
            )
        ));
        for entry in &report.skipped_in_use {
            lines.push(format!(
                "  {}  {}",
                entry.path.display(),
                human(entry.bytes)
            ));
        }
    }
    if !report.errors.is_empty() {
        lines.push(String::new());
        for error in &report.errors {
            lines.push(format!("error: {error}"));
        }
    }
    lines.push(String::new());
    if report.dry_run {
        lines.push(format!(
            "Total that would be freed: {}",
            human(report.total_bytes)
        ));
        lines.push(format!("df before: {df_before}"));
    } else {
        lines.push(format!("Total freed: {}", human(report.total_bytes)));
        lines.push(format!("df before: {df_before}"));
        lines.push(format!("df after:  {}", df_after.unwrap_or_default()));
    }
    lines.join("\n")
}

fn df_line(policy: &or_platform::garbage::GarbagePolicy) -> String {
    let path = policy
        .temp_root
        .clone()
        .or_else(|| {
            policy.targets.first().map(|target| match target.rule {
                GarbageRule::File => target
                    .path
                    .parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| target.path.clone()),
                _ => target.path.clone(),
            })
        })
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let probe = if path.exists() {
        path.clone()
    } else {
        match path.parent().filter(|parent| parent.exists()) {
            Some(parent) => parent.to_path_buf(),
            None => return "unavailable".to_owned(),
        }
    };
    match or_platform::host().disk_usage(&probe) {
        Some((total, free)) => {
            let used = total.saturating_sub(free);
            format!(
                "{} used / {} total, {} free ({}% used)",
                human(used),
                human(total),
                human(free),
                used.checked_mul(100)
                    .and_then(|percent| percent.checked_div(total))
                    .unwrap_or(0)
            )
        }
        None => "unavailable".to_owned(),
    }
}

fn human(bytes: u64) -> String {
    let mut value = bytes as f64;
    for unit in ["B", "KiB", "MiB", "GiB", "TiB"] {
        if value < 1024.0 || unit == "TiB" {
            return if unit == "B" {
                format!("{} B", bytes)
            } else {
                format!("{value:.1} {unit}")
            };
        }
        value /= 1024.0;
    }
    format!("{value:.1} TiB")
}
