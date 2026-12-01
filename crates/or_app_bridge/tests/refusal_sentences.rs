//! The app's sentence tables, and the gate that reads each one.
//!
//! There are FOUR places a code becomes a sentence, and before this note existed nothing
//! said so in one place — which is how the banner table went eleven months without a gate
//! and how a page came to claim the export table was ungated when it had been gated all
//! along:
//!
//! | Surface | File | Gate |
//! |---|---|---|
//! | a command refusal | `project_error_message.dart` `projectErrorMessage` | this file |
//! | a frame the engine could not draw | `project_error_message.dart` `previewErrorMessage` | this file |
//! | a failed export | `export_flow.dart` `exportRefusalSentence` | `export_refusal_sentences.rs` |
//! | a project host refusing a command | `project_error_message.dart` | `project_refusal_sentences.rs` |
//!
//! Every timeline or media refusal a command can return has a sentence.
//!
//! The window turns a refusal code into a sentence in ONE table
//! (`apps/or_app/lib/project/project_error_message.dart`). Before this lane existed the
//! table was kept by hand, and twenty codes a timeline or media command can return were
//! simply absent: a locked track, a clip that was no longer there, a group still fed by
//! tracks and a drop that lands inside a clip all reached a person as lowercase engine
//! prose. A Dart lane covered the twenty; nothing made the TWENTY-FIRST fail.
//!
//! What makes this checkable is that the code is not a hand-written string: the enum
//! serialises with `#[serde(rename_all = "SCREAMING_SNAKE_CASE")]`, so the variant name
//! IS the code. Reading the variant list out of the source and comparing it against the
//! app's table is therefore the same question — does a code a person can be shown have
//! something to say — asked of the file rather than of a copy of it.

use std::{fs, path::Path};

/// The variant names of `OperationErrorCode` that a timeline or media command can return.
fn command_refusal_variants() -> Vec<String> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/or_core/src/application/types.rs");
    let source = fs::read_to_string(&path).expect("the error enum's source is readable");
    let start = source
        .find("pub enum OperationErrorCode {")
        .expect("OperationErrorCode is defined in that file");
    let body = &source[start..];
    let end = body.find("\n}").expect("the enum body is closed");
    body[..end]
        .lines()
        .filter_map(|line| line.strip_prefix("    "))
        .filter_map(|line| line.split([' ', '(', ',']).next())
        // Doc comments and attributes live at the same indent as the variants, and the
        // prefix filter below used to exclude them only by accident: `///` and `#[…]` do
        // not start with any variant prefix. Now that the filter accepts every code, they
        // must be excluded on purpose — the first widened run reported fifty-four "missing
        // codes" that were all `///`.
        .filter(|name| !name.starts_with("//") && !name.starts_with('#') && !name.is_empty())
        .filter(|name| {
            // EVERY code a command can return, not only the timeline and media ones. The
            // filter used to name those two prefixes, which was true of the codes that
            // existed when it was written and stopped being true as commands grew: shader
            // add/update/remove, bus edits, sequence edits, recoverable storage failures and
            // `InvalidArguments` itself all reach a person through the same table.
            //
            // `InvalidArguments` is the one that mattered most. It is the FALLBACK for a
            // malformed envelope and the commonest refusal in the engine, and it had no
            // sentence: a person read "operation arguments are invalid" and was told nothing
            // about which of nine fields was wrong. Two exclusions are real and are named
            // below rather than filtered silently.
            *name != "MediaDecodeFailed"
        })
        .map(str::to_owned)
        .collect()
}

/// `TimelineTrackLocked` → `TIMELINE_TRACK_LOCKED`, the name serde writes.
fn serialised_code(variant: &str) -> String {
    let mut code = String::with_capacity(variant.len() + 4);
    for character in variant.chars() {
        if character.is_ascii_uppercase() && !code.is_empty() {
            code.push('_');
        }
        code.push(character.to_ascii_uppercase());
    }
    code
}

/// The codes the app's one table answers, in the order they appear.
fn app_sentences() -> Vec<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/or_app/lib/project/project_error_message.dart");
    let source = fs::read_to_string(&path).expect("the app's sentence table is readable");
    codes_on_marked_lines(&source)
}

/// Every refusal code a table line opens with, including the ones behind `||`.
fn codes_on_marked_lines(source: &str) -> Vec<String> {
    // EVERY code on the line, not the first: a grouped arm (`'A' || 'B' => …`) answers both,
    // and a reader that took only the leading string left every code behind a `||` unchecked —
    // which is how three transaction codes sat in the table looking covered.
    let mut codes = Vec::new();
    for line in source.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('\'') {
            continue;
        }
        let mut rest = trimmed;
        while let Some(opening) = rest.find('\'') {
            let after = &rest[opening + 1..];
            let Some(closing) = after.find('\'') else {
                break;
            };
            let candidate = &after[..closing];
            if !candidate.is_empty()
                && candidate
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c == '_')
            {
                codes.push(candidate.to_owned());
            }
            rest = &after[closing + 1..];
        }
    }
    codes
}

#[test]
fn a_grouped_arm_answers_every_code_on_it() {
    // The table groups codes that share a sentence: `'A' || 'B' => …`. A reader that took only
    // the leading string on each line would leave every code behind a `||` unchecked — and the
    // three transaction codes sat in the table looking covered because of exactly that. The
    // helper is therefore fed a line in the grouped shape and must answer BOTH names.
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/or_app/lib/project/project_error_message.dart");
    let source = fs::read_to_string(&path).expect("the app's sentence table is readable");
    let codes = codes_on_marked_lines(&source);
    // These three are grouped in the real table, and this is the assertion the widened reader
    // exists for: the parse must see the MIDDLE and LAST names, not only the first.
    for code in [
        "COMMAND_NOT_ALLOWED_IN_TRANSACTION",
        "EMPTY_TRANSACTION",
        "UNSUPPORTED_TRANSACTION_SCHEMA",
    ] {
        assert!(
            codes.contains(&code.to_owned()),
            "a grouped arm answers {code} and the reader did not see it; got {codes:?}"
        );
    }
}

#[test]
fn every_command_refusal_code_has_a_sentence_in_the_app_table() {
    let variants = command_refusal_variants();
    // A FLOOR, not an equality: the point of the lane is the sentence, and a lane that
    // fails on a count first fails for the wrong reason. The floor is only here so a
    // reader of this file cannot break the enum's parse (a renamed variant, a moved
    // enum) and get a lane that passes because it found nothing to check.
    assert!(
        variants.len() >= 45,
        "the enum's command refusals must still be found; got {variants:?}"
    );
    let sentences = app_sentences();
    let missing: Vec<String> = variants
        .iter()
        .map(|variant| serialised_code(variant))
        .filter(|code| !sentences.contains(code))
        .collect();
    assert!(
        missing.is_empty(),
        "a person would read the engine's own words for {missing:?}; \
         add them to apps/or_app/lib/project/project_error_message.dart"
    );
}

#[test]
fn the_app_table_holds_no_command_code_the_enum_does_not() {
    let variants = command_refusal_variants();
    let known: Vec<String> = variants
        .iter()
        .map(|variant| serialised_code(variant))
        .collect();
    let stale: Vec<String> = app_sentences()
        .into_iter()
        .filter(|code| {
            (code.starts_with("TIMELINE_") || code.starts_with("MEDIA_")) && !known.contains(code)
        })
        // These three answer PREVIEW codes that happen to share the MEDIA_ prefix, and the
        // banner table — not this one — is where they belong. The staleness check is about
        // the COMMAND table, so the preview's names must be excluded by name rather than by
        // prefix: `MEDIA_SOURCE_BUDGET_EXCEEDED` is a frame the engine refused to decode, not
        // a command a person ran.
        .filter(|code| {
            code != "MEDIA_SOURCE_MISSING"
                && code != "MEDIA_DECODE_FAILED"
                && code != "MEDIA_SOURCE_BUDGET_EXCEEDED"
        })
        .collect();
    assert!(
        stale.is_empty(),
        "these sentences answer codes no timeline or media command returns: {stale:?}"
    );
}

#[test]
fn the_serialised_names_are_the_names_serde_writes() {
    // The lane above compares derived names with hand-written ones; that only holds if
    // the derivation matches what serde produces. Three shapes, one of each kind.
    assert_eq!(
        serialised_code("TimelineTrackLocked"),
        "TIMELINE_TRACK_LOCKED"
    );
    assert_eq!(serialised_code("MediaInUse"), "MEDIA_IN_USE");
    assert_eq!(
        serialised_code("TimelineOverwriteSplitRequiresClipId"),
        "TIMELINE_OVERWRITE_SPLIT_REQUIRES_CLIP_ID"
    );
}

/// The viewer banner's own table, against the codes the preview can hand it.
///
/// `project_error_message.dart` holds TWO tables. The first answers a command refusal; the
/// second answers a frame the engine could not draw, and until this lane existed nothing
/// checked it at all. Its fallback is the engine's own message, so a code with no sentence is
/// not a missing translation — it is a Rust debug line shown in a banner over the picture:
/// `negative time`, `clock overflow`, `preview request was superseded`.
///
/// The EXPORT_* codes are excluded on purpose: they are answered by the export panel
/// (`export_flow.dart`) and never reach the viewer banner.
#[test]
fn every_preview_code_has_a_sentence_in_the_banner_table() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/or_app_bridge/src/preview.rs");
    let source = fs::read_to_string(&path).expect("the preview's source is readable");
    let mut codes: Vec<String> = Vec::new();
    // WHOLE FILE, not line by line. `PreviewError::new(` and its code sit on different lines
    // wherever rustfmt wraps them, and a per-line reader misses every one of those — which is
    // how the shutter and nested-sequence codes escaped this lane on the first attempt.
    for needle in ["PreviewError::new(", "code: ", "=> "] {
        let mut rest: &str = &source;
        while let Some(at) = rest.find(needle) {
            let after = rest[at + needle.len()..].trim_start();
            if let Some(body) = after.strip_prefix('"')
                && let Some(end) = body.find('"')
            {
                {
                    let code = &body[..end];
                    if !code.is_empty()
                        && code.starts_with(|c: char| c.is_ascii_uppercase())
                        && code
                            .chars()
                            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
                        && !code.starts_with("EXPORT_")
                    {
                        codes.push(code.to_owned());
                    }
                }
            }
            rest = &rest[at + needle.len()..];
        }
    }
    codes.sort();
    codes.dedup();
    assert!(
        codes.len() >= 30,
        "the preview's codes must still be found; got {codes:?}"
    );
    let dart = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/or_app/lib/project/project_error_message.dart");
    let table = fs::read_to_string(&dart).expect("the app's sentences are readable");
    let banner = &table[table
        .find("String? previewErrorMessage")
        .expect("the banner table is in that file")..];
    let missing: Vec<&String> = codes
        .iter()
        .filter(|code| !banner.contains(&format!("'{code}'")))
        .collect();
    assert!(
        missing.is_empty(),
        "the viewer banner would show the engine's own words for {missing:?}; \
         add them to previewErrorMessage in apps/or_app/lib/project/project_error_message.dart"
    );
}
