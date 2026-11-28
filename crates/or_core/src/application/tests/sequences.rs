// Held sequences: creation, removal, and the refusal that keeps a project saveable.

use super::super::*;
use super::support::*;
use super::*;
use crate::RationalRate;
use serde_json::json;
use std::str::FromStr;

const SEQUENCE_A: &str = "77777777-7777-4777-8777-777777777777";
const SEQUENCE_B: &str = "88888888-8888-4888-8888-888888888888";

fn create_sequence(
    session: &mut ProjectSession,
    sequence_id: &str,
    name: &str,
) -> Result<CommandResult, OperationError> {
    execute(
        session,
        "timeline.sequences.create",
        json!({
            "sequence_id": sequence_id,
            "name": name,
            "frame_rate": { "numerator": 24, "denominator": 1 },
            "canvas": { "width": 1920, "height": 1080 },
        }),
    )
}

fn remove_sequence(
    session: &mut ProjectSession,
    sequence_id: &str,
) -> Result<CommandResult, OperationError> {
    execute(
        session,
        "timeline.sequences.remove",
        json!({ "sequence_id": sequence_id }),
    )
}

#[test]
fn a_created_sequence_is_held_with_its_name_rate_and_canvas() {
    let mut session = session_with_state("sequence-create", 0);
    let before = session.project_revision();
    let result = create_sequence(&mut session, SEQUENCE_A, "  Shot A  ").unwrap();
    assert!(result.changed);
    assert_eq!(session.project_revision(), before.checked_next().unwrap());
    let sequences = session.project().sequences();
    assert_eq!(sequences.len(), 1);
    assert_eq!(sequences[0].name(), "Shot A", "the name is trimmed");
    assert_eq!(
        sequences[0].timeline().sequence_frame_rate(),
        Some(RationalRate::new(24, 1).unwrap())
    );
    assert!(sequences[0].timeline().sequence_canvas().is_some());
}

#[test]
fn a_sequence_refuses_a_name_it_cannot_show() {
    let mut session = session_with_state("sequence-name", 0);
    let blank = create_sequence(&mut session, SEQUENCE_A, "   ").unwrap_err();
    assert_eq!(blank.code, OperationErrorCode::InvalidArguments);
    let long = create_sequence(&mut session, SEQUENCE_A, &"a".repeat(201)).unwrap_err();
    assert_eq!(long.code, OperationErrorCode::InvalidArguments);
    let duplicate = create_sequence(&mut session, SEQUENCE_A, "Shot A").unwrap();
    assert!(duplicate.changed);
    let again = create_sequence(&mut session, SEQUENCE_A, "Shot B").unwrap_err();
    assert_eq!(again.code, OperationErrorCode::InvalidArguments);
    assert_eq!(session.project().sequences().len(), 1);
}

#[test]
fn creating_and_removing_a_sequence_is_one_undo_step_each() {
    let mut session = session_with_state("sequence-undo", 0);
    create_sequence(&mut session, SEQUENCE_A, "Shot A").unwrap();
    create_sequence(&mut session, SEQUENCE_B, "Shot B").unwrap();
    assert_eq!(session.project().sequences().len(), 2);

    execute(&mut session, "history.undo", json!({})).unwrap();
    assert_eq!(session.project().sequences().len(), 1);
    assert_eq!(session.project().sequences()[0].name(), "Shot A");
    execute(&mut session, "history.redo", json!({})).unwrap();
    assert_eq!(session.project().sequences().len(), 2);

    remove_sequence(&mut session, SEQUENCE_A).unwrap();
    assert_eq!(session.project().sequences().len(), 1);
    assert_eq!(session.project().sequences()[0].name(), "Shot B");
    execute(&mut session, "history.undo", json!({})).unwrap();
    assert_eq!(session.project().sequences().len(), 2);
}

#[test]
fn a_sequence_a_compound_clip_draws_cannot_be_removed() {
    let mut session = session_with_state("sequence-in-use", 0);
    seed_media_and_track(&mut session, MEDIA_A, TRACK_A);
    create_sequence(&mut session, SEQUENCE_A, "Shot A").unwrap();
    insert_compound(&mut session, TRACK_A, SEQUENCE_A).unwrap();

    // Removing the sequence would leave the clip naming nothing, which the
    // encoder refuses — so the command refuses it too, where the sentence can say
    // which of the two things is in the way.
    let error = remove_sequence(&mut session, SEQUENCE_A).unwrap_err();
    assert_eq!(error.code, OperationErrorCode::TimelineSequenceInUse);
    assert_eq!(session.project().sequences().len(), 1);
}

#[test]
fn a_compound_clip_naming_a_sequence_the_project_lacks_is_refused() {
    let mut session = session_with_state("sequence-missing", 0);
    seed_media_and_track(&mut session, MEDIA_A, TRACK_A);
    let error = insert_compound(&mut session, TRACK_A, SEQUENCE_A).unwrap_err();
    assert_eq!(error.code, OperationErrorCode::TimelineSequenceNotFound);
}

#[test]
fn a_compound_clip_may_not_sit_on_an_audio_track() {
    let mut session = session_with_state("sequence-audio", 0);
    seed_media_and_track(&mut session, MEDIA_A, TRACK_A);
    create_sequence(&mut session, SEQUENCE_A, "Shot A").unwrap();
    add_track(&mut session, TRACK_B, "audio").unwrap();
    let error = insert_compound(&mut session, TRACK_B, SEQUENCE_A).unwrap_err();
    assert!(
        error.code == OperationErrorCode::InvalidArguments
            || error.code == OperationErrorCode::TimelineMediaIncompatible,
        "a compound clip on an audio track must be refused, got {:?}",
        error.code
    );
}

/// Inserts a compound clip through the typed command, so the fixture does not have
/// to spell a clip settings envelope the way a client would.
fn insert_compound(
    session: &mut ProjectSession,
    track_id: &str,
    sequence_id: &str,
) -> Result<CommandResult, OperationError> {
    session.execute_command(CommandEnvelope::insert_timeline_clip_content(
        session.project_id(),
        session.project_instance_id(),
        session.project_revision(),
        ClipId::from_str(CLIP_A).unwrap(),
        TrackId::from_str(track_id).unwrap(),
        RationalTime::new(0, 1).unwrap(),
        RationalTime::new(2, 1).unwrap(),
        ClipContent::Compound {
            sequence_id: SequenceId::from_str(sequence_id).unwrap(),
        },
        ClipSettings::Visual(VisualSettings::default()),
    ))
}
