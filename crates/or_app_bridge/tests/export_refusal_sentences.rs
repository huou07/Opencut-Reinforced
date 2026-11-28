//! Every code a failed EXPORT request can carry has a sentence in the app's table.
//!
//! `export_flow.dart` states the rule in a comment: "Every code the export bridge can
//! return has a sentence here". That was true by inspection and false by audit — the
//! three submit failures (a full queue, a full job history, a shutting-down runtime)
//! and a cancellation all fell through to the engine's text, which is written for a log:
//! "export job history is full; wait for active work to finish".
//!
//! The rule is checkable because every code is a string literal in one file. This lane
//! reads those literals and the app's table and compares them, so the next refusal
//! added to the bridge fails here instead of reaching a person as engine prose.

use std::{fs, path::Path};

fn bridge_source() -> String {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/or_app_bridge/src/preview.rs");
    fs::read_to_string(&path).expect("the export request's source is readable")
}

/// The codes an export request can fail with, as the bridge writes them.
///
/// Every one of them is an ALL-CAPS string literal that names an export, in one of three
/// shapes: `ExportResponse::failure("CODE", ...)` for a request refused before a job
/// exists, the `("CODE", "message")` table the job submit returns, and
/// `ExportFailure::new("CODE", ...)` once a job is running. Rather than model the three
/// shapes — the first attempt at that missed two, because the literal sits on the line
/// AFTER the call — this reads every literal that looks like a code. A refusal code is
/// all capitals and underscores; a message in this file never is, so the shape is the
/// filter.
fn export_refusal_codes() -> Vec<String> {
    let source = bridge_source();
    let mut codes: Vec<String> = Vec::new();
    let mut rest = source.as_str();
    while let Some(start) = rest.find('"') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('"') else { break };
        let code = &after[..end];
        let named_export = code.contains("EXPORT") || code.starts_with("FFMPEG_");
        let looks_like_code = !code.is_empty()
            && code.chars().all(|c| c.is_ascii_uppercase() || c == '_')
            // The trace and worker environment settings live in the same file.
            && !code.starts_with("OR_");
        if named_export && looks_like_code && !codes.iter().any(|known| known == code) {
            codes.push(code.to_owned());
        }
        rest = &after[end + 1..];
    }
    codes
}

fn app_sentences() -> Vec<String> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/or_app/lib/shell/export_flow.dart");
    let source = fs::read_to_string(&path).expect("the export sentence table is readable");
    source
        .lines()
        .filter_map(|line| line.trim().strip_prefix('\''))
        .filter_map(|rest| rest.split('\'').next())
        .filter(|code| !code.is_empty() && code.chars().all(|c| c.is_ascii_uppercase() || c == '_'))
        .map(str::to_owned)
        .collect()
}

#[test]
fn every_export_refusal_code_has_a_sentence() {
    let codes = export_refusal_codes();
    // A floor: a broken parse must not pass by finding nothing.
    assert!(
        codes.len() >= 18,
        "the export request's refusal codes must still be found; got {codes:?}"
    );
    let sentences = app_sentences();
    let missing: Vec<&String> = codes
        .iter()
        .filter(|code| !sentences.contains(code))
        .collect();
    assert!(
        missing.is_empty(),
        "a person would read the engine's own words for {missing:?}; \
         add them to exportRefusalSentence in apps/or_app/lib/shell/export_flow.dart"
    );
}
