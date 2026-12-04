//! Every code the project HOST can refuse a command with has a sentence.
//!
//! The window has one table that turns a refusal code into a sentence
//! (`apps/or_app/lib/project/project_error_message.dart`) and one path that reaches it —
//! `_runProjectActionAtSnapshot`'s fallback branch. The codes arrive from
//! `host_error` in the bridge, which maps a `LiveProjectHostError` onto one of six
//! project-level codes plus whatever `operation_error_code` answers.
//!
//! Those six were not in the table: a window closing mid-command, a poisoned host, a
//! session replaced under an attachment and a stale revision all reached a person as
//! the engine's own fragment ("project host is closing"). A host that is going away is
//! ordinary, and the sentence is the difference between "the app broke" and "save it
//! again in a second".

use std::{fs, path::Path};

/// The project-level codes the project API can refuse a command with.
///
/// Two shapes name one: the strings `host_error` writes for a `LiveProjectHostError`,
/// and the two the transcription path writes for a session that no longer matches.
/// This scans the whole file for a project-level literal rather than modelling which
/// function writes it — the first version of the export lane modelled the shapes and
/// missed half of them, and the same mistake here would hide the two transcription
/// codes entirely.
fn host_refusal_codes() -> Vec<String> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/or_app_bridge/src/api/project.rs");
    let source = fs::read_to_string(&path).expect("the project API is readable");
    let mapping = source;
    let mut codes: Vec<String> = Vec::new();
    let mut cursor = 0;
    while let Some(found) = mapping[cursor..].find('"') {
        let after = &mapping[cursor + found + 1..];
        let Some(close) = after.find('"') else { break };
        let code = &after[..close];
        let plausible = code.starts_with("PROJECT_")
            && code.chars().all(|c| c.is_ascii_uppercase() || c == '_')
            && !codes.iter().any(|known| known == code);
        if plausible {
            codes.push(code.to_owned());
        }
        cursor += found + 1 + close + 1;
    }
    codes
}

fn app_sentences() -> Vec<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/or_app/lib/project/project_error_message.dart");
    let source = fs::read_to_string(&path).expect("the app's sentence table is readable");
    source
        .lines()
        .filter_map(|line| line.trim().strip_prefix('\''))
        .filter_map(|rest| rest.split('\'').next())
        .filter(|code| !code.is_empty() && code.chars().all(|c| c.is_ascii_uppercase() || c == '_'))
        .map(str::to_owned)
        .collect()
}

#[test]
fn every_project_host_refusal_has_a_sentence() {
    let codes = host_refusal_codes();
    // A floor: the mapping names six project codes today, and a parse that found
    // nothing must not pass.
    assert!(
        codes.len() >= 6,
        "the host's project-level refusal codes must still be found; got {codes:?}"
    );
    let sentences = app_sentences();
    let missing: Vec<&String> = codes
        .iter()
        .filter(|code| !sentences.contains(code))
        .collect();
    assert!(
        missing.is_empty(),
        "a person would read the engine's own words for {missing:?}; \
         add them to projectErrorMessage in apps/or_app/lib/project/project_error_message.dart"
    );
}
