//! Project-level AI video generation settings and generated-media metadata.

use super::super::*;
use super::support::*;
use super::*;
use crate::{
    AiVideoGenerationSettings, MediaGenerationKind, MediaGenerationMetadata, RationalRate,
    decode_project, encode_project,
};
use serde_json::json;

fn rate(numerator: u32, denominator: u32) -> RationalRate {
    RationalRate::new(numerator, denominator).expect("a valid rate")
}

fn settings(
    width: u32,
    height: u32,
    numerator: u32,
    denominator: u32,
) -> AiVideoGenerationSettings {
    AiVideoGenerationSettings::new(width, height, rate(numerator, denominator))
        .expect("valid generation settings")
}

#[test]
fn ai_generation_settings_round_trip_through_command_query_history_and_file() {
    let mut session = fixed_session();
    let project_id = session.project_id();
    let instance_id = session.project_instance_id();
    let chosen = settings(1280, 720, 60, 1);

    let command = session
        .execute_command(CommandEnvelope::set_project_ai_generation(
            project_id,
            instance_id,
            ProjectRevision::new(0),
            chosen,
        ))
        .expect("the command applies");
    assert!(command.changed);
    assert_eq!(command.after_revision, ProjectRevision::new(1));
    assert_eq!(session.project().ai_generation_settings(), Some(chosen));

    let query = session
        .execute_query(QueryEnvelope::project_ai_generation(
            project_id,
            instance_id,
        ))
        .expect("the query answers");
    let state = query.project_ai_generation.expect("the state is present");
    assert!(state.settings.is_some());
    assert_eq!(state.effective, chosen);
    assert!(state.generated_assets.is_empty());

    // Stored in the project file and read back unchanged.
    let encoded = encode_project(session.project()).expect("the project encodes");
    let decoded = decode_project(&encoded).expect("the project decodes");
    assert_eq!(decoded.ai_generation_settings(), Some(chosen));

    // Undo/redo are ordinary history entries.
    let undo = session
        .execute_command(CommandEnvelope::undo(
            project_id,
            instance_id,
            ProjectRevision::new(1),
        ))
        .expect("undo applies");
    assert_eq!(undo.after_revision, ProjectRevision::new(2));
    assert_eq!(session.project().ai_generation_settings(), None);
    let redo = session
        .execute_command(CommandEnvelope::redo(
            project_id,
            instance_id,
            ProjectRevision::new(2),
        ))
        .expect("redo applies");
    assert_eq!(redo.after_revision, ProjectRevision::new(3));
    assert_eq!(session.project().ai_generation_settings(), Some(chosen));

    // A value outside the bounds is refused and leaves the project untouched.
    let refused = session.execute_command(CommandEnvelope {
        command_id: "project.ai_generation.set".to_owned(),
        schema_version: 1,
        project_id,
        project_instance_id: instance_id,
        expected_project_revision: ProjectRevision::new(3),
        arguments: json!({
            "width": 5000,
            "height": 1080,
            "frame_rate": {"numerator": 30, "denominator": 1},
        }),
    });
    assert!(refused.is_err());
    assert_eq!(session.project().ai_generation_settings(), Some(chosen));
    assert_eq!(session.project_revision(), ProjectRevision::new(3));
}

#[test]
fn a_never_configured_project_reports_the_legacy_defaults_without_writing_a_key() {
    let mut session = fixed_session();
    let query = session
        .execute_query(QueryEnvelope::project_ai_generation(
            session.project_id(),
            session.project_instance_id(),
        ))
        .expect("the query answers");
    let state = query.project_ai_generation.expect("the state is present");
    assert!(state.settings.is_none(), "old projects keep no value");
    assert_eq!(
        state.effective,
        settings(1920, 1080, 30, 1),
        "the legacy defaults are what a generator uses"
    );
    let encoded = encode_project(session.project()).expect("the project encodes");
    assert!(
        !encoded.contains("\"ai_generation\""),
        "an unset project must not gain a key: {encoded}"
    );
}

#[test]
fn generated_media_records_its_actual_shape_and_identifies_what_became_outdated() {
    let mut session = fixed_session();
    let media = media_item(MEDIA_A, "file:///renders/illustration.mkv");
    let added = session
        .execute_command(media_add(media.clone(), 0))
        .expect("media adds");
    let generation = MediaGenerationMetadata::new(
        MediaGenerationKind::Code,
        Some("/tmp/counters.rs".to_owned()),
        1280,
        720,
        rate(30, 1),
        settings(1280, 720, 30, 1),
    )
    .expect("valid metadata");
    let recorded = session
        .execute_command(CommandEnvelope::set_media_generation(
            session.project_id(),
            session.project_instance_id(),
            added.after_revision,
            media.id(),
            Some(generation.clone()),
        ))
        .expect("the metadata records");
    assert!(recorded.changed);
    assert_eq!(
        session.project().media_items()[0].generation(),
        Some(&generation)
    );

    // File round trip keeps the metadata beside the media item.
    let decoded =
        decode_project(&encode_project(session.project()).expect("encodes")).expect("decodes");
    assert_eq!(
        decoded.media_items()[0].generation(),
        Some(&generation),
        "the generation metadata is part of the project file"
    );

    // A new project setting makes the old asset outdated and names both parts.
    let current = settings(1920, 1080, 60, 1);
    session
        .execute_command(CommandEnvelope::set_project_ai_generation(
            session.project_id(),
            session.project_instance_id(),
            recorded.after_revision,
            current,
        ))
        .expect("settings change");
    execute(
        &mut session,
        "timeline.sequence.set_frame_rate",
        json!({ "sequence_frame_rate": { "numerator": 60, "denominator": 1 } }),
    )
    .expect("the sequence rate changes");
    let query = session
        .execute_query(QueryEnvelope::project_ai_generation(
            session.project_id(),
            session.project_instance_id(),
        ))
        .expect("the query answers");
    let state = query.project_ai_generation.expect("state");
    assert_eq!(state.generated_assets.len(), 1);
    let asset = &state.generated_assets[0];
    assert_eq!(asset.media_id, media.id());
    assert!(!asset.compatible);
    assert_eq!(asset.differences, vec!["resolution", "frame_rate"]);
    assert!(asset.export_needs_regeneration);
    assert!(
        state
            .export_warning
            .as_deref()
            .is_some_and(|warning| warning.contains("regenerate")),
        "the export warning tells a person the source needs a fresh render: {:?}",
        state.export_warning
    );

    // The old asset stays exactly where it was: metadata never rewrites source
    // identity, probed metadata or the timeline link.
    assert_eq!(session.project().media_items()[0].source(), media.source());
    assert_eq!(
        session.project().media_items()[0].metadata(),
        media.metadata()
    );

    // Clearing the record is an ordinary command and undoable.
    let before_clear = session.project_revision();
    let cleared = session
        .execute_command(CommandEnvelope::set_media_generation(
            session.project_id(),
            session.project_instance_id(),
            before_clear,
            media.id(),
            None,
        ))
        .expect("the record clears");
    assert!(cleared.changed);
    assert!(session.project().media_items()[0].generation().is_none());
}

#[test]
fn a_matching_generated_asset_is_current_and_export_needs_no_warning() {
    let mut session = fixed_session();
    let media = media_item(MEDIA_B, "file:///renders/matching.mkv");
    let added = session
        .execute_command(media_add(media.clone(), 0))
        .expect("media adds");
    let generation = MediaGenerationMetadata::new(
        MediaGenerationKind::Scene,
        None,
        1920,
        1080,
        rate(30, 1),
        settings(1920, 1080, 30, 1),
    )
    .expect("valid metadata");
    let recorded = session
        .execute_command(CommandEnvelope::set_media_generation(
            session.project_id(),
            session.project_instance_id(),
            added.after_revision,
            media.id(),
            Some(generation.clone()),
        ))
        .expect("metadata records");
    execute(
        &mut session,
        "timeline.sequence.set_frame_rate",
        json!({ "sequence_frame_rate": { "numerator": 30, "denominator": 1 } }),
    )
    .expect("rate set");
    let _ = recorded;
    let query = session
        .execute_query(QueryEnvelope::project_ai_generation(
            session.project_id(),
            session.project_instance_id(),
        ))
        .expect("query");
    let state = query.project_ai_generation.expect("state");
    assert_eq!(state.generated_assets.len(), 1);
    assert!(state.generated_assets[0].compatible);
    assert!(state.generated_assets[0].differences.is_empty());
    assert!(!state.generated_assets[0].export_needs_regeneration);
    assert!(state.export_warning.is_none());
}

#[test]
fn two_projects_keep_independent_ai_generation_settings() {
    let mut first = fixed_session();
    let mut second = fixed_session();
    let first_settings = settings(1280, 720, 60, 1);
    let second_settings = settings(1920, 1080, 25, 1);
    first
        .execute_command(CommandEnvelope::set_project_ai_generation(
            first.project_id(),
            first.project_instance_id(),
            ProjectRevision::new(0),
            first_settings,
        ))
        .expect("the first project records its settings");
    let state = second
        .execute_query(QueryEnvelope::project_ai_generation(
            second.project_id(),
            second.project_instance_id(),
        ))
        .expect("the second project answers")
        .project_ai_generation
        .expect("state");
    assert!(
        state.settings.is_none(),
        "the first project's settings must not leak into the second"
    );
    assert_eq!(state.effective, settings(1920, 1080, 30, 1));
    second
        .execute_command(CommandEnvelope::set_project_ai_generation(
            second.project_id(),
            second.project_instance_id(),
            ProjectRevision::new(0),
            second_settings,
        ))
        .expect("the second project records its own settings");
    assert_eq!(
        first.project().ai_generation_settings(),
        Some(first_settings)
    );
    assert_eq!(
        second.project().ai_generation_settings(),
        Some(second_settings)
    );
}
