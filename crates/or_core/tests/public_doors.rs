//! Every `pub fn` in the crates is a door somebody opens.
//!
//! Sixteen of them were not: `carries_audio`, `format_description`, `hardware_surface`,
//! `in_directory`, `into_item`, `is_backpressure`, `is_committed`, `is_confident`,
//! `is_root`, `moved_by`, `output_labels`, `pop_current`, `reset_position`,
//! `scene_canvas`, `uses_grid` and `with_source` were declared, documented and never
//! called by anything in this repository — a promise on a type that no surface keeps.
//! `without_asset_id` had already been named in a page of evidence as "how a credit is
//! dropped", while nothing asked for it; docs that cite a door make a dead one worse,
//! because the reader believes the capability exists.
//!
//! This lane counts the places each name is USED, outside comments and outside the
//! declaration itself. It is deliberately a name count rather than a call-graph: a
//! resolved graph would need a compiler plugin, and the defect this catches is
//! "nobody ever typed this name anywhere", which a count answers exactly. The cost is
//! that a same-named method on another type counts as a use — so a name declared twice
//! is skipped, and the floor below stops a broken reader from passing by scanning
//! nothing.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn crates_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/")
        .to_path_buf()
}

fn rust_files(directory: &Path, into: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name == "target") {
                continue;
            }
            rust_files(&path, into);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            into.push(path);
        }
    }
}

/// The declarations, as `name -> file it is declared in`.
///
/// Everything inside a `#[cfg(test)]` module is dropped: a test-only helper is not a
/// door. The region is tracked by BRACE DEPTH rather than by "skip everything after the
/// marker", because a crate's `lib.rs` usually ends inside its test module — with the
/// simpler rule an appended `pub fn` was never even looked at, and this lane passed on
/// a tree that had a dead door in it.
fn declarations(files: &[PathBuf]) -> BTreeMap<String, PathBuf> {
    let mut found: BTreeMap<String, PathBuf> = BTreeMap::new();
    let mut declared_twice = Vec::new();
    for path in files {
        if path
            .file_name()
            .is_some_and(|name| name == "frb_generated.rs")
        {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        let mut depth = 0usize;
        let mut tests_at: Option<usize> = None;
        let mut pending_test = false;
        for line in text.lines() {
            let trimmed = line.trim_start();
            let code = match line.find("//") {
                Some(index) => &line[..index],
                None => line,
            };
            let opening = code.matches('{').count();
            let closing = code.matches('}').count();
            let in_tests = tests_at.is_some_and(|marker| depth >= marker);
            if trimmed.starts_with("#[cfg(test)]") {
                pending_test = true;
            }
            if in_tests && !pending_test {
                // Advance the depth and leave the region when it closes.
                depth = depth.saturating_add(opening).saturating_sub(closing);
                if tests_at.is_some_and(|marker| depth < marker) {
                    tests_at = None;
                }
                continue;
            }
            if let Some(name) = declared_function(trimmed)
                && found.insert(name.clone(), path.clone()).is_some()
            {
                declared_twice.push(name);
            }
            depth = depth.saturating_add(opening).saturating_sub(closing);
            if pending_test && code.contains("mod ") && opening > closing {
                tests_at = Some(depth);
                pending_test = false;
            }
        }
    }
    for name in declared_twice {
        found.remove(&name);
    }
    found
}

/// The name a `pub fn`/`pub const fn`/`pub async fn` line declares.
fn declared_function(line: &str) -> Option<String> {
    let rest = line.strip_prefix("pub ")?;
    let rest = rest
        .strip_prefix("const ")
        .or_else(|| rest.strip_prefix("async "))
        .unwrap_or(rest);
    let rest = rest.strip_prefix("unsafe ").unwrap_or(rest);
    let rest = rest.strip_prefix("fn ")?;
    let name: String = rest
        .chars()
        .take_while(|character| character.is_alphanumeric() || *character == '_')
        .collect();
    (!name.is_empty()).then_some(name)
}

/// Every identifier-shaped word in the crates, counted once.
///
/// Reading the tree once per name took 92 seconds over 600 names, and a lane that
/// slow is a lane people skip; splitting each line into identifiers costs one pass
/// over roughly twenty megabytes and brings it to thirteen seconds.
fn word_counts(files: &[PathBuf]) -> std::collections::HashMap<String, usize> {
    let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for path in files {
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        for line in text.lines() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            let code = match line.find("//") {
                Some(index) => &line[..index],
                None => line,
            };
            for word in
                code.split(|character: char| !(character.is_alphanumeric() || character == '_'))
            {
                if !word.is_empty() {
                    *counts.entry(word.to_owned()).or_insert(0) += 1;
                }
            }
        }
    }
    counts
}

#[test]
fn every_public_function_has_a_place_that_uses_it() {
    let mut files = Vec::new();
    rust_files(&crates_root(), &mut files);
    let files: Vec<PathBuf> = files
        .into_iter()
        .filter(|path| path.components().any(|part| part.as_os_str() == "src"))
        .collect();
    let all: Vec<PathBuf> = {
        let mut every = Vec::new();
        rust_files(&crates_root(), &mut every);
        every
    };
    let declarations = declarations(&files);
    assert!(
        declarations.len() > 600,
        "the reader found {} declarations, so it is not reading the crates",
        declarations.len()
    );

    let counts = word_counts(&all);
    let mut dead = Vec::new();
    for (name, path) in &declarations {
        // The declaration itself is one occurrence of the word; anything more is a use.
        let mut total = counts.get(name).copied().unwrap_or(0);
        total = total.saturating_sub(1);
        if total == 0 {
            dead.push(format!("{} in {}", name, path.display()));
        }
    }
    assert!(
        dead.is_empty(),
        "these public functions are declared and used nowhere; either a caller is \
         missing or the door should go: {dead:?}"
    );
}
