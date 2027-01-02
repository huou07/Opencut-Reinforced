//! The schema-22 `.orproj` wire layout: a compact JSON header plus a binary
//! blob store.
//!
//! Schema 21 stored every bundle blob as `zlib+base64` text inside the JSON
//! document. The 2026-12-28 survey found that this inflated already-compressed
//! sources (MP3/JPG/GLB/MP4) by 1.29–1.33x, duplicated the inline 3D scene in
//! both `media[].source.scene` and `authoring_bundle.blobs` (racing60: 5.05 MB
//! twice), stored the derived `timeline.json` animation blob and the derived
//! `agent_context`, and pretty-printed the whole document.
//!
//! Schema 22 keeps the same logical document (same media, timeline, bundle
//! manifest, assistant archive) but writes:
//!
//! - compact JSON (one line, no indent);
//! - no `agent_context` — regenerated from the document and bundle in memory
//!   when the file is decoded (`refresh_context_data`);
//! - blob payloads in a binary store appended after the JSON line
//!   (`<json bytes>\n<store bytes>`): zlib streams for compressible sources and
//!   raw bytes for sources zlib cannot shrink — no base64 layer and no
//!   re-compression of already-compressed sources;
//! - no second copy of data the document already holds: a `scene3d` bundle
//!   source whose bytes are the inline `media[].source.scene`, and the derived
//!   `sources/animation/timeline.json` source, are not written as blob +
//!   source; the decoder re-derives both in memory so decoding what was
//!   written yields the document that was encoded.
//!
//! Every reader keeps reading schema 1–21 unchanged; only the encoder moved.

use crate::digest::sha256_hex;
use crate::portable::{
    BundleBlob, BundleManifest, BundleRelationRole, BundleRelationship, BundleSourceEntry,
    BundleSourceKind, PortableError, animation_definitions, blob_from_store_payload,
    blob_store_payload, bundle_content_hash, compress_bytes,
};
use crate::{ClipContent, MediaId, MediaSourceRef, ProjectCodecError, ProjectDocument};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};

/// Project-owned media above this size is not embedded in the bundle: it
/// lives in the project's `media/` folder beside the `.orproj` (schema 22).
/// Small media stays embedded so copying just the `.orproj` still restores it.
const PROJECT_MEDIA_BUNDLE_LIMIT_BYTES: u64 = 2 * 1024 * 1024;

/// The separator between the JSON header and the binary blob store: a single
/// `\n` byte. Compact JSON escapes every newline inside strings, so the first
/// newline of the file is always this boundary.
const BLOB_STORE_SEPARATOR: u8 = b'\n';

/// Schema-22 encoder: takes the schema-21 wire value of a document and turns it
/// into the schema-22 JSON value (in place) plus the binary blob store.
///
/// Exposed for the encoder: the caller passes the serialized `ProjectFileV21`
/// value (which shares its field names with the earlier schema for media,
/// timeline and bundle) and gets back the store to append after the JSON line.
pub(crate) fn patch_value_to_v22(value: &mut Value) -> Result<Vec<u8>, ProjectCodecError> {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(22u32));
    }
    let project = value
        .get_mut("project")
        .and_then(Value::as_object_mut)
        .ok_or(ProjectCodecError::SerializationFailure)?;
    // Derived, regenerable data is never written: the decoder rebuilds the
    // context. What a person authored in it — manual notes — is content and is
    // kept (a single string) so it survives.
    if let Some(context) = project.remove("agent_context") {
        // The context is derived and not stored, but whether the document had
        // one is state: a live session's document does, a bare document does
        // not. The boolean (plus authored notes, if any) lets the decoder
        // rebuild exactly what the encoder started from.
        project.insert("agent_context_derived".to_owned(), Value::from(true));
        if let Some(notes) = context
            .get("manual_notes")
            .and_then(Value::as_str)
            .filter(|notes| !notes.is_empty())
        {
            project.insert("agent_context_notes".to_owned(), Value::from(notes));
        }
    }
    let Some(mut bundle_value) = project.get("authoring_bundle").cloned() else {
        return Ok(Vec::new());
    };
    strip_duplicate_bundle_entries(project, &mut bundle_value)?;
    let store = rewrite_blobs_to_store(&mut bundle_value)?;
    project.insert("authoring_bundle".to_owned(), bundle_value);
    Ok(store)
}

/// Drops bundle sources that duplicate data the document already carries:
///
/// - a `scene3d` source whose bytes are the inline `media[].source.scene`
///   text (`sources/scene3d/<media_id>.or3d.json`);
/// - the derived `sources/animation/timeline.json` source.
///
/// Their relationships go with them and the manifest content hash is
/// recomputed, because the hash names the manifest that is actually stored.
fn strip_duplicate_bundle_entries(
    project: &serde_json::Map<String, Value>,
    bundle_value: &mut Value,
) -> Result<(), ProjectCodecError> {
    let mut inline_scenes: HashMap<String, String> = HashMap::new();
    if let Some(media) = project.get("media").and_then(Value::as_array) {
        for item in media {
            let Some(id) = item.get("id").and_then(Value::as_str) else {
                continue;
            };
            if let Some(scene) = item
                .get("source")
                .and_then(|source| source.get("scene"))
                .and_then(Value::as_str)
            {
                inline_scenes.insert(id.to_owned(), scene.to_owned());
            }
        }
    }
    let Some(bundle) = bundle_value.as_object_mut() else {
        return Ok(());
    };
    let Some(mut manifest) = bundle.remove("manifest") else {
        return Ok(());
    };
    let Some(manifest_object) = manifest.as_object_mut() else {
        bundle.insert("manifest".to_owned(), manifest);
        return Ok(());
    };
    let mut removed_ids: Vec<String> = Vec::new();
    let mut removed_digests: Vec<String> = Vec::new();
    if let Some(sources) = manifest_object
        .get_mut("sources")
        .and_then(Value::as_array_mut)
    {
        sources.retain(|source| {
            let id = source.get("id").and_then(Value::as_str).unwrap_or("");
            let kind = source.get("kind").and_then(Value::as_str).unwrap_or("");
            let digest = source.get("digest").and_then(Value::as_str).unwrap_or("");
            let duplicate_scene = kind == "scene3d"
                && id
                    .strip_prefix("scene3d:")
                    .and_then(|media_id| inline_scenes.get(media_id))
                    .is_some_and(|scene| sha256_hex(scene.as_bytes()) == digest);
            let derived_animation = kind == "animation" && id == "animation:timeline";
            // A LARGE project-owned media file (a file in the project's own
            // `media/` folder) travels with the project folder: the media item
            // names it by its project-relative path. Embedding a second copy in
            // the bundle blob was the bulk of `Minh hoạ về AI.orproj` (~90% of
            // the file was one 14.7 MB WAV embedded beside its own `media/`
            // file). Such a file is dropped from the blob store here;
            // `sync_portable_data` re-adds it on open when it is present, and a
            // missing file stays a missing dependency. Small media stays
            // embedded so a single `.orproj` still carries it (the portability
            // promise for small assets is unchanged).
            let large_project_owned_media = kind == "media"
                && id.starts_with("media:")
                && source
                    .get("path")
                    .and_then(Value::as_str)
                    .is_some_and(|path| path.starts_with("sources/media/"))
                && source
                    .get("size_bytes")
                    .and_then(Value::as_u64)
                    .is_some_and(|size| size > PROJECT_MEDIA_BUNDLE_LIMIT_BYTES);
            if duplicate_scene || derived_animation || large_project_owned_media {
                removed_ids.push(id.to_owned());
                removed_digests.push(digest.to_owned());
                false
            } else {
                true
            }
        });
    }
    if let Some(relationships) = manifest_object
        .get_mut("relationships")
        .and_then(Value::as_array_mut)
    {
        relationships.retain(|relationship| {
            relationship
                .get("source_id")
                .and_then(Value::as_str)
                .is_none_or(|id| !removed_ids.iter().any(|removed| removed == id))
        });
    }
    let parsed: BundleManifest = serde_json::from_value(manifest.clone())
        .map_err(|_| ProjectCodecError::SerializationFailure)?;
    let hash = bundle_content_hash(&parsed).map_err(|_| ProjectCodecError::SerializationFailure)?;
    if let Some(object) = manifest.as_object_mut() {
        object.insert("content_hash".to_owned(), Value::from(hash));
    }
    bundle.insert("manifest".to_owned(), manifest);
    let remaining: BTreeSet<String> = bundle
        .get("manifest")
        .and_then(|manifest| manifest.get("sources"))
        .and_then(Value::as_array)
        .map(|sources| {
            sources
                .iter()
                .filter_map(|source| source.get("digest").and_then(Value::as_str))
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    if let Some(blobs) = bundle.get_mut("blobs").and_then(Value::as_object_mut) {
        blobs.retain(|digest, _| remaining.contains(digest) || !removed_digests.contains(digest));
    }
    Ok(())
}

/// Replaces every blob's inline base64 payload with a reference into the blob
/// store and returns the store bytes. Each blob entry keeps its digest key, the
/// original `bytes` length, the storage `compression` (`zlib` or `raw`) and the
/// `offset`/`length` of its payload in the store.
fn rewrite_blobs_to_store(bundle_value: &mut Value) -> Result<Vec<u8>, ProjectCodecError> {
    let Some(blobs) = bundle_value.get_mut("blobs").and_then(Value::as_object_mut) else {
        return Ok(Vec::new());
    };
    let mut names: Vec<String> = blobs.keys().cloned().collect();
    names.sort();
    let mut store: Vec<u8> = Vec::new();
    let mut out = serde_json::Map::new();
    for digest in names {
        let entry = blobs
            .remove(&digest)
            .ok_or(ProjectCodecError::SerializationFailure)?;
        let parsed: BundleBlob =
            serde_json::from_value(entry).map_err(|_| ProjectCodecError::SerializationFailure)?;
        let (stored_compression, payload) =
            blob_store_payload(&parsed).map_err(|_| ProjectCodecError::SerializationFailure)?;
        let offset = store.len() as u64;
        let length = payload.len() as u64;
        store.extend_from_slice(&payload);
        out.insert(
            digest,
            serde_json::json!({
                "compression": stored_compression,
                "bytes": parsed.bytes,
                "offset": offset,
                "length": length,
            }),
        );
    }
    *blobs = out;
    Ok(store)
}

/// Splits a schema-22 file into its JSON header text and the blob store bytes.
pub(crate) fn split_wire(bytes: &[u8]) -> Option<(&str, &[u8])> {
    let position = bytes
        .iter()
        .position(|byte| *byte == BLOB_STORE_SEPARATOR)?;
    let header = std::str::from_utf8(&bytes[..position]).ok()?;
    Some((header, &bytes[position + 1..]))
}

/// Reads the preserved `agent_context_notes` from a schema-22 header value and
/// removes the key so the value deserializes as the schema-21 project state.
pub(crate) fn take_agent_notes(target: &mut Value) -> (bool, Option<String>) {
    let Some(project) = target.get_mut("project").and_then(Value::as_object_mut) else {
        return (false, None);
    };
    let derived = project
        .remove("agent_context_derived")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    let notes = project
        .remove("agent_context_notes")
        .and_then(|notes| notes.as_str().map(str::to_owned));
    (derived, notes)
}

/// Rebuilds the inline blob form in a schema-22 JSON header value from the
/// binary store, so the value decodes through the same `ProjectStateV13` path
/// as schema 21.
pub(crate) fn restore_blobs_from_store(
    target: &mut Value,
    store: &[u8],
) -> Result<(), ProjectCodecError> {
    let Some(blobs) = target
        .get_mut("project")
        .and_then(|project| project.get_mut("authoring_bundle"))
        .and_then(|bundle| bundle.get_mut("blobs"))
        .and_then(Value::as_object_mut)
    else {
        return Ok(());
    };
    let mut rebuilt = serde_json::Map::new();
    for (digest, entry) in blobs.iter() {
        let compression = entry
            .get("compression")
            .and_then(Value::as_str)
            .unwrap_or("");
        let bytes = entry.get("bytes").and_then(Value::as_u64).unwrap_or(0);
        let offset = entry.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
        let length = entry.get("length").and_then(Value::as_u64).unwrap_or(0) as usize;
        let end = offset
            .checked_add(length)
            .filter(|end| *end <= store.len())
            .ok_or(ProjectCodecError::InvalidV21Data)?;
        let payload = store[offset..end].to_vec();
        let blob = blob_from_store_payload(compression, payload, bytes)
            .map_err(|_| ProjectCodecError::InvalidV21Data)?;
        rebuilt.insert(
            digest.clone(),
            serde_json::json!({
                "compression": blob.compression,
                "data": blob.data,
                "bytes": blob.bytes,
            }),
        );
    }
    *blobs = rebuilt;
    Ok(())
}

/// Re-derives the bundle entries and the `agent_context` a schema-22 encoder
/// left out, so decoding what was written yields the document that was encoded.
pub(crate) fn restore_derived_bundle_state(document: &mut ProjectDocument) {
    restore_derived_bundle_entries(document);
}

/// Rebuilds the derived `agent_context` a schema-22 encoder left out.
///
/// Must run AFTER the project's media sources are resolved against the project
/// folder (`resolve_project_media_sources`): the context's `source_hash` hashes
/// the resolved media payload, and `load_project_file` resolves the paths right
/// after decoding. If the document that was saved carried a context, rebuild
/// it (with the preserved manual notes) so decoding yields the document the
/// session saved; a bare document has neither and stays that way.
pub(crate) fn restore_derived_context(
    document: &mut ProjectDocument,
    had_agent_context: bool,
    manual_notes: Option<&str>,
) {
    if !had_agent_context && manual_notes.is_none() {
        return;
    }
    let notes = manual_notes.unwrap_or("");
    let bundle = document.authoring_bundle().cloned();
    if let Ok(context) = crate::portable::build_context(document, bundle.as_ref(), Some(notes)) {
        document.apply_portable_state(bundle, Some(context));
    }
}

/// Re-adds the bundle entries the encoder dropped as duplicates of document
/// data: a `scene3d` source per inline scene and the `animation:timeline`
/// source. A schema-21 bundle already carries them and the checks are no-ops.
fn restore_derived_bundle_entries(document: &mut ProjectDocument) {
    let Some(mut bundle) = document.authoring_bundle().cloned() else {
        return;
    };
    let clips = clips_by_media(document);
    let mut changed = false;
    for item in document.media_items() {
        let MediaSourceRef::Scene3d { scene } = item.source() else {
            continue;
        };
        let media_id = item.id();
        let source_id = format!("scene3d:{media_id}");
        if bundle
            .manifest
            .sources
            .iter()
            .any(|source| source.id == source_id)
        {
            continue;
        }
        let digest = sha256_hex(scene.as_bytes());
        bundle.manifest.sources.push(BundleSourceEntry {
            id: source_id.clone(),
            kind: BundleSourceKind::Scene3d,
            path: format!("sources/scene3d/{media_id}.or3d.json"),
            digest: digest.clone(),
            size_bytes: scene.len() as u64,
        });
        bundle.manifest.relationships.push(BundleRelationship {
            source_id,
            media_id: Some(media_id),
            clip_ids: clips.get(&media_id).cloned().unwrap_or_default(),
            role: BundleRelationRole::Scene3dDocument,
        });
        if !bundle.blobs.contains_key(&digest)
            && let Ok(blob) = compress_bytes(scene.as_bytes())
        {
            bundle.blobs.insert(digest, blob);
        }
        changed = true;
    }
    if !bundle
        .manifest
        .sources
        .iter()
        .any(|source| source.id == "animation:timeline")
        && let Ok(Some(bytes)) = animation_definitions(document)
    {
        let digest = sha256_hex(&bytes);
        bundle.manifest.sources.push(BundleSourceEntry {
            id: "animation:timeline".to_owned(),
            kind: BundleSourceKind::Animation,
            path: "sources/animation/timeline.json".to_owned(),
            digest: digest.clone(),
            size_bytes: bytes.len() as u64,
        });
        if !bundle.blobs.contains_key(&digest)
            && let Ok(blob) = compress_bytes(&bytes)
        {
            bundle.blobs.insert(digest, blob);
        }
        changed = true;
    }
    if changed {
        bundle
            .manifest
            .sources
            .sort_by(|left, right| left.id.cmp(&right.id));
        bundle.manifest.relationships.sort_by(|left, right| {
            left.source_id
                .cmp(&right.source_id)
                .then_with(|| {
                    left.media_id
                        .map(|id| id.to_string())
                        .cmp(&right.media_id.map(|id| id.to_string()))
                })
                .then_with(|| left.role.wire_name().cmp(right.role.wire_name()))
        });
        if let Ok(hash) = bundle_content_hash(&bundle.manifest) {
            bundle.manifest.content_hash = hash;
        }
    }
    // Keep whatever context the document carried: the inline schema-22 form
    // still holds `agent_context` (the binary-store form stripped it and
    // `restore_derived_context` rebuilds it later), so a bundle refresh here
    // must not clear it.
    let context = document.portable_agent_context().cloned();
    document.apply_portable_state(Some(bundle), context);
}

fn clips_by_media(document: &ProjectDocument) -> HashMap<MediaId, Vec<crate::ClipId>> {
    let mut map: HashMap<MediaId, Vec<crate::ClipId>> = HashMap::new();
    for track in document.timeline().tracks() {
        for clip in track.clips() {
            if let ClipContent::Media { media_id, .. } = clip.content() {
                map.entry(*media_id).or_default().push(clip.id());
            }
        }
    }
    map
}

#[allow(dead_code)]
fn _portable_error_marker(_: Option<PortableError>) {}
