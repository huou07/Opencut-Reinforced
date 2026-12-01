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
        .filter(|code| code != "MEDIA_SOURCE_MISSING" && code != "MEDIA_DECODE_FAILED")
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
