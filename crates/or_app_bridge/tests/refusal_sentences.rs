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
            // A DIGIT is a code character, and this reader used to reject one: the
            // filter was `uppercase || '_'`, so `CODE_INVALID_UTF8` sat in the app's
            // table, was answered correctly by it, and was invisible to every lane in
            // this file. The illustration lane found it by asking for a sentence that
            // was already there. Any future code with a digit in it — a format version,
            // an encoder number — would have been equally unseen.
            if !candidate.is_empty()
                && candidate
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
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
    // A DIGIT, which the reader rejected for as long as it existed. `CODE_INVALID_UTF8`
    // is in the real table and was invisible to every lane in this file — the
    // illustration lane found it by asking for a sentence that was already there.
    assert!(
        codes.contains(&"CODE_INVALID_UTF8".to_owned()),
        "a code with a digit in it is a code; the reader did not see CODE_INVALID_UTF8; \
         got {codes:?}"
    );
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
        // And the TRACKING surface shares this table (`ProjectClipTracking.summary`
        // asks it), so its codes are not stale either. Named by reading its file
        // rather than by listing them here: `MEDIA_UNREADABLE` is one the walker
        // raises and no command returns, and adding it to the hand-written list
        // above would be the copy that drifts.
        .filter(|code| !tracking_refusal_codes().contains(code))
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

/// The user asset library's refusals, against the codes its own `code()` returns.
///
/// The library was the one surface that printed its own wire code: `_addUserAssetFile`
/// and `_removeUserAsset` answered `${result.message} (${result.errorCode})`, so a person
/// who picked a 600 MB file read
///
///     That file is larger than the library takes (512 MB). (ASSET_TOO_LARGE)
///
/// — the engine's sentence with an identifier in brackets after it — and the window's one
/// sentence table was never consulted, so six of the library's eight codes had no sentence
/// and no lane missed them: the two that DID have one (`ASSET_INVALID_FILE`,
/// `ASSET_UNKNOWN_KIND`) cannot be provoked from the panel's own dialog, which offers only
/// the extensions the library takes. The six a person can reach were the six without a
/// sentence, which is the shape hand-kept tables fail in.
///
/// The codes here are read from `UserAssetError::code()` rather than from a serde rename,
/// because that match IS the answer the bridge copies into `UserAssetResult.error_code`.
#[test]
fn every_user_asset_refusal_has_a_sentence_in_the_app_table() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/or_core/src/user_asset.rs");
    let source = fs::read_to_string(&path).expect("the library's source is readable");
    let start = source
        .find("pub const fn code(self) -> &'static str {")
        .expect("UserAssetError::code is defined in that file");
    let body = &source[start..];
    let end = body.find("\n    }").expect("the code() body is closed");
    let mut codes: Vec<String> = Vec::new();
    let mut rest = &body[..end];
    while let Some(arrow) = rest.find("=> \"") {
        let after = &rest[arrow + 4..];
        let Some(close) = after.find('"') else { break };
        codes.push(after[..close].to_owned());
        rest = &after[close + 1..];
    }
    assert!(
        codes.len() >= 8,
        "the library's codes must still be found; got {codes:?}"
    );
    let sentences = app_sentences();
    let missing: Vec<String> = codes
        .into_iter()
        .filter(|code| !sentences.contains(code))
        .collect();
    assert!(
        missing.is_empty(),
        "a person would read the engine's own words for {missing:?}; \
         add them to apps/or_app/lib/project/project_error_message.dart"
    );
}

/// Every code the illustration render can answer, from the sources that decide them.
///
/// The code-to-video dialog (`apps/or_app/lib/shell/motion_materialize_dialog.dart`)
/// printed `${outcome.errorCode}: ${outcome.message}`, and for everything the bridge
/// forwards from the rasteriser, the encoder and the scene parser the message IS the
/// code — `crates/or_app_bridge/src/api/motion.rs` answers
/// `failure(error.code(), error.code().to_owned(), …)` — so a scene with a stray key
/// reached a person as
///
///     MOTION_INVALID_SCENE: MOTION_INVALID_SCENE
///
/// in a warning-coloured line under the Render button they had just pressed. None of
/// the twenty-eight codes on this path had a sentence, which is why the dialog formatted
/// the code itself: there was nothing else to print.
///
/// The set is read from the two places that decide it, not listed by hand: the string
/// literals `api/motion.rs` raises, and the arms of every `fn code()` in the crates it
/// forwards from. A code added to any of those matches fails this lane until the window
/// can say it as a sentence.
#[test]
fn every_illustration_refusal_has_a_sentence_in_the_app_table() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut codes: Vec<String> = Vec::new();
    // The literals the bridge raises itself.
    let bridge = fs::read_to_string(root.join("crates/or_app_bridge/src/api/motion.rs"))
        .expect("the materialisation bridge is readable");
    for (index, _) in bridge.match_indices('"') {
        let after = &bridge[index + 1..];
        if let Some(close) = after.find('"') {
            let candidate = &after[..close];
            if (candidate.starts_with("MOTION_") || candidate.starts_with("CODE_"))
                && candidate
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
            {
                codes.push(candidate.to_owned());
            }
        }
    }
    // The arms of every `code()` the path can forward from. Reading the whole file and
    // taking the `=> "…"` strings inside each `code()` body is what makes a NEW arm fail
    // here without anyone editing this list.
    for relative in [
        "crates/or_motion/src/code.rs",
        "crates/or_motion/src/lib.rs",
        "crates/or_render/src/motion.rs",
        "crates/or_render/src/motion_image.rs",
    ] {
        let source = fs::read_to_string(root.join(relative)).expect("the crate is readable");
        for (start, _) in source.match_indices("pub fn code(") {
            let body = &source[start..];
            let Some(end) = body.find("\n    }") else {
                continue;
            };
            let mut rest = &body[..end];
            while let Some(arrow) = rest.find("=> \"") {
                let after = &rest[arrow + 4..];
                let Some(close) = after.find('"') else { break };
                codes.push(after[..close].to_owned());
                rest = &after[close + 1..];
            }
        }
    }
    codes.sort();
    codes.dedup();
    assert!(
        codes.len() >= 25,
        "the illustration path's codes must still be found; got {codes:?}"
    );
    let sentences = app_sentences();
    let missing: Vec<String> = codes
        .into_iter()
        .filter(|code| !sentences.contains(code))
        .collect();
    assert!(
        missing.is_empty(),
        "a person would read the engine's own words for {missing:?}; \
         add them to apps/or_app/lib/project/project_error_message.dart"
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

/// Every code the scene editor and the saved-asset reader can answer, from their own matches.
///
/// The scene editor applies a closed set of edits (`MotionSceneEditError` in
/// `crates/or_motion/src/edit.rs`) and hands each one back through
/// `crates/or_app_bridge/src/api/motion_library.rs`, which copies `error.code()` into the view
/// the panel shows. Twenty of those codes — the fifteen `MOTION_EDIT_*` arms and the five
/// `MOTION_ASSET_*` ones from `crates/or_motion/src/asset.rs` — had no sentence in the window's
/// table, so a drag that named a node the scene no longer had read
///
///     no node with id title-2
///
/// which is true, and addressed to whoever wrote the scene rather than to whoever is dragging
/// it. The controller preferred `view.message` and fell back to `view.code`, because there was
/// nothing else to print — the same shape as the twenty-eight illustration codes.
///
/// Read from the two `fn code()` matches rather than listed, so the next arm added to either
/// fails here until the window can say it as a sentence.
#[test]
fn every_scene_edit_refusal_has_a_sentence_in_the_app_table() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut codes: Vec<String> = Vec::new();
    for relative in [
        "crates/or_motion/src/edit.rs",
        "crates/or_motion/src/asset.rs",
    ] {
        let source = fs::read_to_string(root.join(relative)).expect("the crate is readable");
        for (start, _) in source.match_indices("pub fn code(") {
            let body = &source[start..];
            let Some(end) = body.find("\n    }") else {
                continue;
            };
            let mut rest = &body[..end];
            while let Some(arrow) = rest.find("=> \"") {
                let after = &rest[arrow + 4..];
                let Some(close) = after.find('"') else { break };
                codes.push(after[..close].to_owned());
                rest = &after[close + 1..];
            }
        }
    }
    codes.sort();
    codes.dedup();
    assert!(
        codes.len() >= 20,
        "the scene editor's codes must still be found; got {codes:?}"
    );
    let sentences = app_sentences();
    let missing: Vec<String> = codes
        .into_iter()
        .filter(|code| !sentences.contains(code))
        .collect();
    assert!(
        missing.is_empty(),
        "a person would read the engine's own words for {missing:?}; \
         add them to apps/or_app/lib/project/project_error_message.dart"
    );
}

/// Every bridge refusal that words itself in lowercase.
///
/// The reason this lane exists: a `message` written for a log starts lowercase, and
/// the app's table's fallback is the message — so an unsentenced code reaches a person
/// as `the four corners must form a convex quad inside ten layer widths` under the
/// gesture that produced it. Sixteen codes across the bridge had that shape and five
/// had no sentence (`BUS_NOT_FOUND`, `INVALID_BUS_STATE`, `INVALID_PLAYHEAD`,
/// `INVALID_PROJECT_ID`, `TRACK_NOT_FOUND`); nothing made the seventeenth fail, because
/// the existing gates read ENUMS (`OperationErrorCode`) and this surface writes its
/// codes inline.
///
/// The test is on the SHAPE, not on a list: any `code: "…"` followed by a `message:`
/// that begins with a lowercase letter is a refusal addressed to whoever wrote the
/// bridge, not to whoever is using it.
#[test]
fn every_lowercase_bridge_refusal_has_a_sentence_in_the_app_table() {
    let mut offenders: Vec<(String, String, String)> = Vec::new();
    for relative in bridge_sources() {
        let source = fs::read_to_string(&relative).expect("a bridge source is readable");
        // Test modules hold deliberate fragments (`assert_eq!(view.code, "…")` and
        // fixtures), and a lane that reads them would fail on its own scaffolding.
        let source = match source.find("#[cfg(test)]") {
            Some(index) => source[..index].to_owned(),
            None => source,
        };
        let mut rest = source.as_str();
        while let Some(at) = rest.find("code: \"") {
            rest = &rest[at + 7..];
            let Some(close) = rest.find('"') else { break };
            let code = rest[..close].to_owned();
            let Some(message_at) = rest.find("message: ") else {
                continue;
            };
            // Only the message that belongs to THIS code: the next `code:` wins.
            let next_code = rest.find("code: \"").unwrap_or(rest.len());
            if message_at > next_code {
                continue;
            }
            // The message has to BE a literal here, not merely be followed by one
            // somewhere later in the file: `message: String::new()` and
            // `message: error.to_string()` are two shapes that are not worded at all,
            // and an earlier version of this reader picked up the next unrelated
            // string constant after them (`"group"`, `"image/png"`) and reported two
            // codes that have nothing wrong with them.
            let mut tail = rest[message_at + "message: ".len()..].trim_start();
            let Some(after_format) = tail.strip_prefix("format!(") else {
                let Some(after_quote) = tail.strip_prefix('"') else {
                    continue;
                };
                tail = after_quote;
                let Some(literal) = tail.split('"').next() else {
                    continue;
                };
                let first = literal.trim_start().chars().next();
                if first.is_some_and(char::is_lowercase) {
                    offenders.push((
                        code,
                        relative.display().to_string(),
                        literal.trim_start().chars().take(60).collect(),
                    ));
                }
                continue;
            };
            let Some(after_quote) = after_format.trim_start().strip_prefix('"') else {
                continue;
            };
            let Some(literal) = after_quote.split('"').next() else {
                continue;
            };
            let first = literal.trim_start().chars().next();
            if first.is_some_and(char::is_lowercase) {
                offenders.push((
                    code,
                    relative.display().to_string(),
                    literal.trim_start().chars().take(60).collect(),
                ));
            }
        }
    }
    assert!(
        offenders.len() >= 16,
        "the lowercase refusals must still be found; got {}",
        offenders.len()
    );
    let sentences = app_sentences();
    let missing: Vec<String> = offenders
        .iter()
        .filter(|(code, _, _)| !sentences.contains(code))
        .map(|(code, file, text)| format!("{code} ({file}: \"{text}\")"))
        .collect();
    assert!(
        missing.is_empty(),
        "these refusals are worded for a log and would reach a person verbatim; \
         add a sentence to apps/or_app/lib/project/project_error_message.dart: {missing:#?}"
    );
}

/// Every Rust file that can answer a person with a code.
fn bridge_sources() -> Vec<std::path::PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/or_app_bridge/src");
    let mut files = Vec::new();
    let mut pending = vec![root];
    while let Some(directory) = pending.pop() {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            let is_generated = path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("frb_generated"));
            if path.extension().is_some_and(|kind| kind == "rs") && !is_generated {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

/// Every code the tracking surface can answer.
///
/// Read from the whole file rather than from `tracking_error`'s `match`, because two
/// of the seven are raised BEFORE that match is reached: `NOT_A_MEDIA_CLIP` and
/// `NO_VIDEO_STREAM` are decided by `track_clip_inner` when the clip is not a media
/// clip or its file carries no picture. A reader scoped to the match found five and
/// called the list complete.
fn tracking_refusal_codes() -> Vec<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("crates/or_app_bridge/src/api/project_tracking.rs");
    let source = fs::read_to_string(&path).expect("the tracking surface is readable");
    let mut codes: Vec<String> = Vec::new();
    for piece in source.split("code: \"").skip(1) {
        let Some(close) = piece.find('"') else {
            continue;
        };
        codes.push(piece[..close].to_owned());
    }
    codes.sort();
    codes.dedup();
    codes
}

/// Every code a tracking walk can answer, from the match that decides them.
///
/// `tracking_error` in `crates/or_app_bridge/src/api/project_tracking.rs` is one
/// `match` over `AnalysisError`, and six of its seven codes reach a person through
/// `ProjectClipTracking.summary` — which used to print `message` verbatim, so a
/// refused walk put `the tracked patch is too small to measure` under the Follow
/// button. The panel now asks the app's table (see `summary` in
/// `apps/or_app/lib/project/project_gateway.dart`), and this lane is what keeps the
/// table complete: the codes are read out of the bridge, not written down here.
#[test]
fn every_tracking_refusal_has_a_sentence_in_the_app_table() {
    let codes = tracking_refusal_codes();
    assert!(
        codes.len() >= 7,
        "the walk's codes must all be found; got {codes:?}"
    );
    let sentences = app_sentences();
    let missing: Vec<String> = codes
        .into_iter()
        .filter(|code| !sentences.contains(code))
        .collect();
    assert!(
        missing.is_empty(),
        "a person would read the engine's own words for {missing:?}; \
         add them to apps/or_app/lib/project/project_error_message.dart"
    );
}

/// Every code noise reduction can answer, from the enum that decides them.
///
/// `crates/or_app_bridge/src/api/project_media.rs` answered every cleanup failure with
/// `format!("noise reduction failed: {}", error.code().as_str())`, so a person who pressed
/// "Clean up audio" on a silent recording read
///
///     noise reduction failed: CLEANUP_SILENT_SOURCE
///
/// — the engine apologising in its own voice and then naming a wire code, in one line. The
/// window's table had none of the four `CLEANUP_*` codes, which is why the bridge wrote its
/// own sentence: there was nothing else to hand it.
///
/// Read from `AudioCleanupErrorCode::as_str`, and the `INVALID_ARGUMENTS` arm is left out
/// because the table has answered that code since the first version of it.
#[test]
fn every_audio_cleanup_refusal_has_a_sentence_in_the_app_table() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/or_core/src/audio_cleanup.rs");
    let source = fs::read_to_string(&path).expect("the cleanup's source is readable");
    let mut codes: Vec<String> = Vec::new();
    for (start, _) in source.match_indices("    pub fn as_str(self)") {
        let body = &source[start..];
        let Some(end) = body.find("\n    }") else {
            continue;
        };
        let mut rest = &body[..end];
        while let Some(arrow) = rest.find("=> \"") {
            let after = &rest[arrow + 4..];
            let Some(close) = after.find('"') else { break };
            let code = &after[..close];
            if code.starts_with("CLEANUP_") {
                codes.push(code.to_owned());
            }
            rest = &after[close + 1..];
        }
    }
    codes.sort();
    codes.dedup();
    assert_eq!(
        codes.len(),
        4,
        "the cleanup's codes must still be found; got {codes:?}"
    );
    let sentences = app_sentences();
    let missing: Vec<String> = codes
        .into_iter()
        .filter(|code| !sentences.contains(code))
        .collect();
    assert!(
        missing.is_empty(),
        "a person would read the engine's own words for {missing:?}; \
         add them to apps/or_app/lib/project/project_error_message.dart"
    );
}
