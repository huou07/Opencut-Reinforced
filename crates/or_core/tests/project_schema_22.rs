//! Schema 22: the compact/portable `.orproj` layout and its back-compat read.
//!
//! Schema 22 keeps the logical document (media, timeline, sequences, shaders,
//! bundle manifest, assistant sessions) and changes only how it is written:
//! compact JSON (one line), no derived `agent_context`, no duplicate bundle
//! entries for inline scenes / the derived timeline animation, and bundle blob
//! payloads in a binary store after the JSON line (zlib when it shrinks, raw
//! otherwise — never base64-inflated). Schema 1–21 files still read exactly as
//! before.

use or_core::{
    CURRENT_PROJECT_SCHEMA_VERSION, decode_project, decode_project_bytes, encode_project_bytes,
};
use serde_json::Value;

fn fixture(relative: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../")
        .join(relative);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("fixture {}: {error}", path.display()))
}

#[test]
fn schema_21_fixtures_still_read_and_rewrite_compact_with_the_same_media_and_timeline() {
    for relative in [
        "showcase/racing-60s/racing60.orproj",
        "showcase/last-lantern/last-lantern.orproj",
    ] {
        let legacy = fixture(relative);
        let legacy_value: Value = serde_json::from_str(&legacy).expect("legacy JSON");
        assert_eq!(
            legacy_value["schema_version"], 21,
            "{relative} is a v21 fixture"
        );
        let decoded = decode_project(&legacy).expect("a schema 21 file still reads");
        assert!(
            !decoded.media_items().is_empty(),
            "{relative}: media read back"
        );
        assert!(
            !decoded.timeline().tracks().is_empty(),
            "{relative}: timeline read back"
        );
        assert!(
            decoded.authoring_bundle().is_some(),
            "{relative}: bundle read back"
        );
        assert!(
            decoded.agent_context().is_some(),
            "{relative}: the v21 stored context is kept"
        );

        // Rewrite as schema 22: one compact JSON line, no derived context, no
        // duplicated scene3d/derived animation entries, binary blob store.
        let bytes = encode_project_bytes(&decoded).expect("rewrites as schema 22");
        let newline = bytes.iter().position(|byte| *byte == b'\n').unwrap();
        let header_text = std::str::from_utf8(&bytes[..newline]).unwrap();
        let header: Value = serde_json::from_str(header_text).unwrap();
        assert_eq!(
            header["schema_version"],
            Value::from(CURRENT_PROJECT_SCHEMA_VERSION)
        );
        assert_eq!(CURRENT_PROJECT_SCHEMA_VERSION, 22);
        assert!(header["project"].get("agent_context").is_none());
        assert!(
            !header_text.contains("\"data\""),
            "{relative}: no base64 blob payload inline"
        );
        let sources = header["project"]["authoring_bundle"]["manifest"]["sources"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(
            !sources
                .iter()
                .any(|source| source["kind"] == "scene3d" || source["kind"] == "animation"),
            "{relative}: duplicate scene3d / derived animation entries are not written"
        );
        // The store is not empty and saves space against the base64 text.
        assert!(
            bytes.len() - newline - 1 > 0,
            "{relative}: binary store written"
        );
        assert!(
            bytes.len() < legacy.len(),
            "{relative}: schema 22 ({}) smaller than schema 21 ({})",
            bytes.len(),
            legacy.len()
        );

        // And the rewritten file opens again with the same media, timeline,
        // authored notes and the re-derived bundle entries in memory.
        let reopened = decode_project_bytes(&bytes).expect("schema 22 opens");
        assert_eq!(
            reopened.media_items(),
            decoded.media_items(),
            "{relative}: media"
        );
        assert_eq!(
            reopened.timeline(),
            decoded.timeline(),
            "{relative}: timeline"
        );
        assert_eq!(reopened.revision(), decoded.revision());
        assert_eq!(
            reopened.agent_context().map(|c| c.manual_notes.clone()),
            decoded.agent_context().map(|c| c.manual_notes.clone()),
            "{relative}: authored notes survive"
        );
        let bundle = reopened.authoring_bundle().expect("bundle restored");
        if decoded
            .authoring_bundle()
            .unwrap()
            .manifest
            .sources
            .iter()
            .any(|source| source.kind == or_core::BundleSourceKind::Scene3d)
        {
            assert!(
                bundle
                    .manifest
                    .sources
                    .iter()
                    .any(|source| source.kind == or_core::BundleSourceKind::Scene3d),
                "{relative}: scene3d bundle source is re-derived in memory"
            );
        }
        for source in &bundle.manifest.sources {
            assert!(
                bundle.blobs.contains_key(&source.digest),
                "{relative}: source {} lost its blob",
                source.id
            );
        }
    }
}

#[test]
fn schema_22_round_trip_is_stable_for_small_documents() {
    let legacy = r#"{"format":"opencut-reinforced-project","schema_version":1,"project":{"id":"01234567-89ab-4def-8123-456789abcdef","revision":4,"name":"Small"}}"#;
    let decoded = decode_project(legacy).expect("reads as v1");
    let bytes = encode_project_bytes(&decoded).expect("encodes");
    let reopened = decode_project_bytes(&bytes).expect("decodes");
    assert_eq!(reopened.media_items(), decoded.media_items());
    assert_eq!(reopened.timeline(), decoded.timeline());
    assert_eq!(reopened.name(), decoded.name());
    assert_eq!(reopened.revision(), decoded.revision());
    assert!(reopened.authoring_bundle().is_none());
    assert!(reopened.agent_context().is_none());
}
