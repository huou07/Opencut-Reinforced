//! Every temp path the shipping code builds is one of a small, named set.
//!
//! `docs/reference/testing.md` says a fixture must use `or_scratch::Scratch`, and three
//! separate leaks in one week were found by LOOKING at `/tmp` rather than by a gate: a lane
//! that removed its folder only on success, eight lanes that removed it before creating it,
//! and a publish path that never mentioned its folder again. Each was fixed, and after each
//! fix the next question was the same one — "how many OTHER places build a temp path?"
//!
//! Answering it by hand took four attempts. A plain `grep` found 89 uses and could not tell a
//! fixture from a product path; a line-range guess counted `tests/` files as shipping code; a
//! brace-aware pass recognised only `#[cfg(test)]` and missed nine modules gated with
//! `#[cfg(all(test, unix))]`; and one more pass still missed attributes wrapped over several
//! lines. This lane is that measurement, made repeatable.
//!
//! It does not forbid temp paths — a product genuinely needs some, and the IPC runtime
//! directory is one. It forbids UNREVIEWED ones: the set below is the whole list, and adding a
//! path means adding a line here with the reason it is not a fixture and who removes it.

use std::{fs, path::Path};

/// `(file, what the path is for)`. A file appears once however many paths it builds.
const REVIEWED: &[(&str, &str)] = &[
    (
        "crates/or_app_bridge/src/api/motion_library.rs",
        "TransientDirectory: a Drop guard removes it on every path, including a panic",
    ),
    (
        "crates/or_app_bridge/src/api/web_surface/runtime_setup.rs",
        "a temporary speech-runtime folder holds the downloaded archive and its extracted \
         tree while the runtime is installed; remove_dir_all removes it on every return \
         of the install block, success or error (a failed create_dir_all leaves nothing \
         to remove)",
    ),
    (
        "crates/or_app_bridge/src/lib.rs",
        "the panic crash-diagnostic log opencut-reinforced-errors.log, opened append-only \
         from the panic hook; the operator or OS temp cleanup removes it",
    ),
    (
        "crates/or_cli/src/commands/scene3d.rs",
        "staged downloaded or user-asset model bytes for `3d import`; the staging folder is \
         removed after the model is copied into the scene and on copy failure",
    ),
    (
        "crates/or_cli/src/commands/test.rs",
        "the or test sandbox root and the X display probe (display_in_use) both live in \
         the OS temp directory; the sandbox is removed at the end of the run (kept only \
         with --keep-sandbox-on-fail) and the X socket probe only reads",
    ),
    (
        "crates/or_core/src/audio_cleanup.rs",
        "a decoded WAV beside ffmpeg's statistics pass, removed on every return including \
         the timeout and the spawn failure",
    ),
    (
        "crates/or_ipc/src/server.rs",
        "the runtime directory itself: the endpoint a client attaches to. Removed by \
         EndpointResources on a clean exit, and swept by the next server start after a signal",
    ),
    (
        "crates/or_media/src/encoder.rs",
        "the muxer probe: it opens a real output to learn whether this build can write the \
         container, and removes the file it wrote in the same function",
    ),
    (
        "crates/or_os_adapter_deb_x86/src/lib.rs",
        "the Linux garbage-clean plan lists the OS temp directory as a candidate root \
         for the temp category; the collector reports an entry and never creates there",
    ),
    (
        "crates/or_platform/src/lib.rs",
        "PortableFallback paths: runtime dir falls back to the OS temp directory before/\
         without a concrete OS adapter; callers own their own subfolders and cleanup",
    ),
    (
        "crates/or_render/src/scene3d_import.rs",
        "persistent Blender conversion cache under or-scene3d-converter-cache; converted \
         outputs are reused by later imports while temporary outputs and logs are removed \
         in the function, and the cache is left to OS temp cleanup",
    ),
    (
        "crates/or_render/src/scene3d_usd.rs",
        "persistent USDZ extraction cache under or-scene3d-usdz-cache, keyed by archive \
         hash and reused by later renders; OS temp cleanup removes it",
    ),
    (
        "crates/or_scratch/src/lib.rs",
        "Scratch, the guard the rest of the tree uses",
    ),
    (
        "crates/or_web/src/server.rs",
        "the PNG-sequence ZIP staged before streaming; TempCleanup removes it on finish, error or drop",
    ),
];

#[test]
fn every_temp_path_in_shipping_code_is_one_of_the_reviewed_places() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found: Vec<String> = Vec::new();
    for entry in walk(&root.join("crates")) {
        // POSIX separators on every host: the exclusion of `tests/` and the `crates/`
        // prefix below are both spelled with `/`, so on Windows nothing was excluded and
        // eighteen test files were reported as shipping code on a tree that had not
        // changed. The gate was measuring the separator.
        let path = entry.to_string_lossy().replace('\\', "/");
        if !path.ends_with(".rs") || path.contains("/tests/") || path.ends_with("/build.rs") {
            continue;
        }
        let source = fs::read_to_string(&entry).expect("a source file is readable");
        if !source.contains("std::env::temp_dir()") {
            continue;
        }
        for line in shipping_lines(&source) {
            if line.contains("std::env::temp_dir()") && !line.trim_start().starts_with("//") {
                let relative = path
                    .rsplit_once("/crates/")
                    .map(|(_, rest)| format!("crates/{rest}"))
                    .unwrap_or(path.clone());
                found.push(relative);
            }
        }
    }
    found.sort();
    found.dedup();
    let reviewed: Vec<String> = REVIEWED.iter().map(|(f, _)| (*f).to_owned()).collect();
    assert_eq!(
        found, reviewed,
        "a temp path was added or removed in shipping code; \
         add it to REVIEWED with the reason it is not a fixture and who removes it, \
         or use or_scratch::Scratch"
    );
}

/// The lines that build into the shipped binary: outside every `#[cfg(test)]` / `#[test]`
/// item, counting attributes that wrap over several lines.
fn shipping_lines(source: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut stack: Vec<bool> = Vec::new();
    let mut attribute: Vec<String> = Vec::new();
    let mut in_attribute = false;
    for line in source.lines() {
        let trimmed = line.trim();
        if in_attribute {
            attribute.push(trimmed.to_owned());
            if trimmed.ends_with(")]") {
                in_attribute = false;
            }
        } else if trimmed.starts_with("#[") {
            attribute = vec![trimmed.to_owned()];
            if trimmed.matches('(').count() > trimmed.matches(')').count() {
                in_attribute = true;
            }
        }
        let test_scoped = attribute.iter().any(|part| part.contains("test"));
        if !stack.iter().any(|flag| *flag) && !test_scoped {
            lines.push(line);
        }
        for _ in 0..line.matches('{').count() {
            stack.push(test_scoped);
            attribute.clear();
        }
        for _ in 0..line.matches('}').count() {
            stack.pop();
        }
    }
    lines
}

fn walk(directory: &Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(directory) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(walk(&path));
        } else {
            out.push(path);
        }
    }
    out
}
