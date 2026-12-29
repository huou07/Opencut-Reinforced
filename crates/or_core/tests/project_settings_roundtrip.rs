//! Proves the durable on-disk settings shape writes the same file as before it
//! existed.
//!
//! The settings a clip carries are now a *frozen* mirror of the live
//! `ClipSettings` (`crate::project_document::DurableClipSettings`) rather than the
//! live type itself. A refactor like that is only safe if it is invisible in the
//! bytes, and a unit lane cannot show that: it compares the two types against each
//! other, not against a file an older build actually wrote.
//!
//! So this lane takes a real project, decodes it with this build, re-encodes it,
//! and compares **every clip's `settings` object** between the two files. The
//! envelope version may legitimately move; the settings must not.
//!
//! Ignored by default because it needs a project on disk:
//!
//! ```text
//! OR_PROJECT_REENCODE=/path/to/project.orproj \
//!   cargo test -p or_core --test project_settings_roundtrip -- --ignored --nocapture
//! ```

use or_core::{decode_project, encode_project};
use serde_json::Value;

/// Every clip's settings, in file order, flattened to `(track index, clip index, settings)`.
fn settings_of(value: &Value) -> Vec<((usize, usize), Value)> {
    let mut settings = Vec::new();
    let tracks = value["project"]["timeline"]["tracks"]
        .as_array()
        .expect("the fixture is a project file");
    for (track_index, track) in tracks.iter().enumerate() {
        let clips = track["clips"].as_array().expect("a track holds clips");
        for (clip_index, clip) in clips.iter().enumerate() {
            settings.push(((track_index, clip_index), clip["settings"].clone()));
        }
    }
    settings
}

#[test]
#[ignore = "needs a project on disk; set OR_PROJECT_REENCODE"]
fn re_encoding_a_real_project_leaves_every_clip_setting_untouched() {
    let path =
        std::env::var("OR_PROJECT_REENCODE").expect("set OR_PROJECT_REENCODE to a .orproj path");
    let original_text = or_core::project_json_text(&path).expect("the project is readable");
    let original: Value = serde_json::from_str(&original_text).expect("the project is JSON");
    let original_version = original["schema_version"]
        .as_u64()
        .expect("a project file has a version");

    let document = decode_project(&original_text).expect("the project opens");
    let encoded = encode_project(&document).expect("the project encodes");
    let re_encoded: Value = serde_json::from_str(&encoded).expect("the encoding is JSON");

    // Re-encoding must not lose anything: what this build writes has to open as the
    // same document, or a save would silently change the project.
    let reopened = decode_project(&encoded).expect("what we wrote opens again");
    assert_eq!(reopened, document, "a save round trip changed the document");

    let before = settings_of(&original);
    let after = settings_of(&re_encoded);
    assert_eq!(
        before.len(),
        after.len(),
        "the clip count changed across a save"
    );

    // Two different promises, because two different things are happening.
    //
    // A file already at the current version is not being migrated, so a save must
    // leave its settings **byte-identical**: any difference there is a regression in
    // how this build writes what it just read. A file from an older version *is*
    // being migrated, and the migration is allowed to add a key the old file could
    // not have written (version 8 visual settings carry no `audio`). What it may
    // never do is change a value the old file already held — that would be a silent
    // edit to somebody's project during a format change.
    let migrating = original_version != re_encoded["schema_version"].as_u64().unwrap_or_default();
    let mut changed_values = 0;
    let mut gained_keys = 0;
    for ((position, original_settings), (_, new_settings)) in before.iter().zip(after.iter()) {
        if original_settings == new_settings {
            continue;
        }
        if !migrating {
            changed_values += 1;
            if changed_values <= 3 {
                eprintln!(
                    "track {} clip {}: {} -> {}",
                    position.0,
                    position.1,
                    serde_json::to_string(original_settings).unwrap_or_default(),
                    serde_json::to_string(new_settings).unwrap_or_default()
                );
            }
            continue;
        }
        // Migrating: every leaf the old file had must still hold its old value.
        let mut kept = 0;
        let added = count_preserved(original_settings, new_settings, &mut kept);
        gained_keys += added;
        let existing = count_leaves(original_settings);
        if kept != existing {
            changed_values += 1;
            if changed_values <= 3 {
                eprintln!(
                    "track {} clip {}: {kept} of {existing} leaves survived the migration",
                    position.0, position.1
                );
            }
        }
    }

    println!(
        "OR_PROJECT_SETTINGS_ROUNDTRIP path={} version_in={original_version} version_out={} clips={} migrating={migrating} values_changed={changed_values} keys_added_by_migration={gained_keys}",
        path,
        re_encoded["schema_version"].as_u64().unwrap_or_default(),
        before.len()
    );
    assert_eq!(
        changed_values,
        0,
        "{changed_values} of {} clips changed a settings value across a save",
        before.len()
    );
}

/// Counts the leaves of `value`, so a migration can be checked for completeness.
fn count_leaves(value: &Value) -> usize {
    match value {
        Value::Object(map) => map.values().map(count_leaves).sum(),
        Value::Array(items) => items.iter().map(count_leaves).sum(),
        _ => 1,
    }
}

/// Walks `before`, requiring each leaf to exist in `after` with the same value.
///
/// Returns how many keys `after` holds that `before` did not — the fields the
/// migration added — and counts each surviving leaf into `kept`.
fn count_preserved(before: &Value, after: &Value, kept: &mut usize) -> usize {
    match (before, after) {
        (Value::Object(old), Value::Object(new)) => {
            let mut added = 0;
            for (key, old_value) in old {
                // A key the old file had and the new one dropped is a loss, and the
                // caller sees it through the leaf count coming up short, so there is
                // nothing to count here.
                if let Some(new_value) = new.get(key) {
                    added += count_preserved(old_value, new_value, kept);
                }
            }
            added + new.keys().filter(|key| !old.contains_key(*key)).count()
        }
        (Value::Array(old), Value::Array(new)) if old.len() == new.len() => old
            .iter()
            .zip(new.iter())
            .map(|(old_item, new_item)| count_preserved(old_item, new_item, kept))
            .sum(),
        _ => {
            if before == after {
                *kept += 1;
            }
            0
        }
    }
}
