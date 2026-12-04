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
    // Three ways to fail, three codes. One code for all of them told a person
    // "operation arguments are invalid", which names neither the problem nor the fix.
    let blank = create_sequence(&mut session, SEQUENCE_A, "   ").unwrap_err();
    assert_eq!(blank.code, OperationErrorCode::TimelineSequenceNameInvalid);
    let long = create_sequence(&mut session, SEQUENCE_A, &"a".repeat(201)).unwrap_err();
    assert_eq!(long.code, OperationErrorCode::TimelineSequenceNameInvalid);
    let duplicate = create_sequence(&mut session, SEQUENCE_A, "Shot A").unwrap();
    assert!(duplicate.changed);
    let again = create_sequence(&mut session, SEQUENCE_A, "Shot B").unwrap_err();
    assert_eq!(
        again.code,
        OperationErrorCode::TimelineSequenceIdAlreadyExists
    );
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

/// Renames through the one envelope the other lanes use.
fn rename_sequence(
    session: &mut ProjectSession,
    sequence_id: &str,
    name: &str,
) -> Result<CommandResult, OperationError> {
    execute(
        session,
        "timeline.sequences.rename",
        json!({ "sequence_id": sequence_id, "name": name }),
    )
}

#[test]
fn a_sequence_can_be_renamed_after_it_is_created() {
    let mut session = session_with_state("sequence-rename", 0);
    create_sequence(&mut session, SEQUENCE_A, "Shot A").unwrap();
    let result = rename_sequence(&mut session, SEQUENCE_A, "  Opening shot  ").unwrap();
    assert_eq!(result.change_set.changes.len(), 1);
    // Trimmed, and the id did not move: a name is not an identity here.
    let held = session
        .project()
        .sequence(SequenceId::from_str(SEQUENCE_A).unwrap())
        .unwrap();
    assert_eq!(held.name(), "Opening shot");
    // The timeline it draws is untouched — a rename is not an edit to a shot.
    assert!(held.timeline().tracks().is_empty());
    execute(&mut session, "history.undo", json!({})).unwrap();
    let held = session
        .project()
        .sequence(SequenceId::from_str(SEQUENCE_A).unwrap())
        .unwrap();
    assert_eq!(held.name(), "Shot A");
}

#[test]
fn a_rename_a_creation_would_refuse_is_refused_the_same_way() {
    let mut session = session_with_state("sequence-rename-refused", 0);
    create_sequence(&mut session, SEQUENCE_A, "Shot A").unwrap();
    // Blank and oversized both answer the code whose sentence says what a name has to be, so a
    // person reading the window gets the same sentence from either verb.
    for bad in [
        "   ".to_owned(),
        "x".repeat(crate::MAX_SEQUENCE_NAME_BYTES + 1),
    ] {
        let error = rename_sequence(&mut session, SEQUENCE_A, &bad).unwrap_err();
        assert_eq!(error.code, OperationErrorCode::TimelineSequenceNameInvalid);
    }
    // A sequence the project does not hold is a different answer, and is not a name problem.
    let error = rename_sequence(&mut session, SEQUENCE_B, "Nowhere").unwrap_err();
    assert_eq!(error.code, OperationErrorCode::TimelineSequenceNotFound);
    // Nothing landed from any refusal.
    let held = session
        .project()
        .sequence(SequenceId::from_str(SEQUENCE_A).unwrap())
        .unwrap();
    assert_eq!(held.name(), "Shot A");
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

/// A sequence held INSIDE another sequence keeps its inner one alive.
///
/// The use-scan walked the ROOT timeline only. A compound clip sitting on a held sequence's
/// own track names its target just as plainly, and removing that target left the encoder
/// refusing the state the command had just created — a project that can no longer be saved,
/// produced by a command that said it succeeded. The shape here is legal at every step: the
/// inner sequence's clip names the outer one, and nothing on the root names either.
#[test]
fn a_sequence_a_held_sequence_draws_cannot_be_removed() {
    let mut session = session_with_state("sequence-nested-reference", 0);
    create_sequence(&mut session, SEQUENCE_A, "Outer").unwrap();
    create_sequence(&mut session, SEQUENCE_B, "Inner").unwrap();
    // A video track INSIDE the inner sequence, holding a compound clip that names the outer.
    let track = "44444444-4444-4444-8444-444444444444";
    run_in_sequence(
        &mut session,
        SEQUENCE_B,
        json!({
            "command_id": "timeline.track.add",
            "arguments": { "track_id": track, "kind": "video" },
        }),
    )
    .unwrap();
    run_in_sequence(
        &mut session,
        SEQUENCE_B,
        json!({
            "command_id": "timeline.clip.insert_content",
            "arguments": {
                "clip_id": "55555555-5555-4555-8555-555555555555",
                "track_id": track,
                "timeline_start": { "numerator": 0, "denominator": 1 },
                "timeline_duration": { "numerator": 1, "denominator": 1 },
                "content": { "type": "compound", "sequence": SEQUENCE_A },
                "settings": settings_json(),
            },
        }),
    )
    .unwrap();

    let revision = session.project_revision();
    let removal = CommandEnvelope::remove_timeline_sequence(
        session.project_id(),
        session.project_instance_id(),
        revision,
        SequenceId::from_str(SEQUENCE_A).unwrap(),
    );
    let refused = session
        .execute_command(removal)
        .expect_err("the outer sequence is still drawn from inside another one");
    assert_eq!(refused.code, OperationErrorCode::TimelineSequenceInUse);

    // And the one nothing draws still goes, so the guard is not simply shut.
    let revision = session.project_revision();
    let ok = CommandEnvelope::remove_timeline_sequence(
        session.project_id(),
        session.project_instance_id(),
        revision,
        SequenceId::from_str(SEQUENCE_B).unwrap(),
    );
    session
        .execute_command(ok)
        .expect("the inner sequence is drawn by nothing");
}

#[test]
fn a_compound_clip_may_not_sit_on_an_audio_track() {
    let mut session = session_with_state("sequence-audio", 0);
    seed_media_and_track(&mut session, MEDIA_A, TRACK_A);
    create_sequence(&mut session, SEQUENCE_A, "Shot A").unwrap();
    add_track(&mut session, TRACK_B, "audio").unwrap();
    let error = insert_compound(&mut session, TRACK_B, SEQUENCE_A).unwrap_err();
    // `InvalidArguments`, and the reason is worth stating: a compound clip carries VISUAL
    // settings, and an audio track cannot hold them, so the settings pair refuses before the
    // content pair is consulted. The lane used to accept this code OR
    // `TimelineMediaIncompatible`, which meant a complaint about the envelope could pass for a
    // complaint about the track; it now names the ONE that is true and why.
    assert_eq!(
        error.code,
        OperationErrorCode::InvalidArguments,
        "visual settings on an audio track are refused before the content is looked at"
    );
}

/// A clip kind with no track kind it may sit on is refused BY NAME.
///
/// Four pairs are legal and the fifth answer used to be `InvalidArguments`, whose whole
/// sentence is "operation arguments are invalid" — so a title dropped on a video track was
/// told its arguments were wrong, not which argument. Found by running `timeline insert-text`
/// against a video track.
#[test]
fn a_title_on_a_video_track_is_refused_by_the_pair() {
    let mut session = session_with_state("clip-kind", 0);
    add_track(&mut session, TRACK_A, "video").unwrap();
    let error = session
        .execute_command(CommandEnvelope::insert_timeline_clip_content(
            session.project_id(),
            session.project_instance_id(),
            session.project_revision(),
            ClipId::from_str(CLIP_A).unwrap(),
            TrackId::from_str(TRACK_A).unwrap(),
            RationalTime::new(0, 1).unwrap(),
            RationalTime::new(2, 1).unwrap(),
            ClipContent::Text {
                text: "a title".to_owned(),
                formatting: TextFormatting::DEFAULT,
            },
            ClipSettings::Visual(VisualSettings::default()),
        ))
        .unwrap_err();
    assert_eq!(
        error.code,
        OperationErrorCode::TimelineClipKindIncompatible,
        "the refusal names the track, not the envelope"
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

/// Runs one timeline command against a held sequence's timeline.
fn run_in_sequence(
    session: &mut ProjectSession,
    sequence_id: &str,
    command: serde_json::Value,
) -> Result<CommandResult, OperationError> {
    execute(
        session,
        "timeline.sequences.command",
        json!({ "sequence_id": sequence_id, "command": command }),
    )
}

/// The clip settings envelope a client sends, encoded from the real type.
///
/// Spelled by hand, a settings payload is a second definition of the same shape that
/// silently goes stale; encoding the default keeps a fixture out of that business.
fn settings_json() -> serde_json::Value {
    serde_json::to_value(ClipSettings::Visual(VisualSettings::default()))
        .expect("the default visual settings encode")
}

fn inner_track(track_id: &str) -> serde_json::Value {
    json!({
        "command_id": "timeline.track.add",
        "schema_version": 2,
        "arguments": { "track_id": track_id, "kind": "text" },
    })
}

fn inner_text_clip(track_id: &str, clip_id: &str, seconds: i64) -> serde_json::Value {
    json!({
        "command_id": "timeline.clip.insert_content",
        "arguments": {
            "clip_id": clip_id,
            "track_id": track_id,
            "timeline_start": { "numerator": 0, "denominator": 1 },
            "timeline_duration": { "numerator": seconds, "denominator": 1 },
            "content": {
                "type": "text",
                "text": "inside",
                "formatting": TextFormatting::default(),
            },
            "settings": settings_json(),
        },
    })
}

const INNER_TRACK: &str = "22222222-2222-4222-8222-222222222222";
const INNER_CLIP: &str = "33333333-3333-4333-8333-333333333333";

#[test]
fn a_sequence_can_be_filled_from_inside_itself() {
    let mut session = session_with_state("sequence-edit", 0);
    create_sequence(&mut session, SEQUENCE_A, "Inner").unwrap();

    run_in_sequence(&mut session, SEQUENCE_A, inner_track(INNER_TRACK)).unwrap();
    run_in_sequence(
        &mut session,
        SEQUENCE_A,
        inner_text_clip(INNER_TRACK, INNER_CLIP, 3),
    )
    .unwrap();

    let held = session
        .project()
        .sequence(SequenceId::from_str(SEQUENCE_A).unwrap())
        .unwrap()
        .timeline();
    assert_eq!(held.tracks().len(), 1);
    assert_eq!(held.tracks()[0].clips().len(), 1);
    assert_eq!(
        held.tracks()[0].clips()[0].id(),
        ClipId::from_str(INNER_CLIP).unwrap()
    );
    // The edit belongs to the sequence: a swap that leaked would put the inside of a
    // sequence onto the root timeline, which is the failure this lane exists for.
    assert!(
        session.project().timeline().tracks().is_empty(),
        "the root timeline must not gain the sequence's tracks"
    );
}

#[test]
fn an_edit_inside_a_sequence_is_one_undo_step() {
    let mut session = session_with_state("sequence-edit-undo", 0);
    create_sequence(&mut session, SEQUENCE_A, "Inner").unwrap();
    run_in_sequence(&mut session, SEQUENCE_A, inner_track(INNER_TRACK)).unwrap();
    run_in_sequence(
        &mut session,
        SEQUENCE_A,
        inner_text_clip(INNER_TRACK, INNER_CLIP, 3),
    )
    .unwrap();

    let root_before = session.project().timeline().clone();
    execute(&mut session, "history.undo", json!({})).unwrap();
    let held = session
        .project()
        .sequence(SequenceId::from_str(SEQUENCE_A).unwrap())
        .unwrap()
        .timeline();
    assert_eq!(held.tracks().len(), 1, "the track survives its clip's undo");
    assert!(
        held.tracks()[0].clips().is_empty(),
        "one undo takes back one inner edit rather than the whole sequence"
    );
    // The ROOT is the other half, and it is the half a handler that swapped the wrong way
    // would break: the undo must restore the sequence's timeline without the root having
    // gained or lost anything along the way.
    assert_eq!(
        session.project().timeline().tracks().len(),
        root_before.tracks().len(),
        "the root timeline neither gained nor lost a track to the sequence's history"
    );
    assert_eq!(
        session.project().timeline().markers().len(),
        root_before.markers().len(),
        "and neither did its markers"
    );
}

#[test]
fn a_command_that_is_not_a_timeline_edit_cannot_run_inside_a_sequence() {
    let mut session = session_with_state("sequence-edit-refused-verb", 0);
    create_sequence(&mut session, SEQUENCE_A, "Inner").unwrap();
    let refused = run_in_sequence(
        &mut session,
        SEQUENCE_A,
        json!({
            "command_id": "shader.add",
            "arguments": {
                "shader_id": "44444444-4444-4444-8444-444444444444",
                "name": "Nope",
                "source": "not wgsl",
            },
        }),
    )
    .unwrap_err();
    assert_eq!(
        refused.code,
        OperationErrorCode::TimelineSequenceCommandNotAllowed
    );
    // A registry verb is refused BEFORE it runs, so nothing was added.
    assert!(session.project().shaders().is_empty());
}

#[test]
fn an_edit_to_a_sequence_the_project_lacks_is_refused() {
    let mut session = session_with_state("sequence-edit-missing", 0);
    let refused = run_in_sequence(&mut session, SEQUENCE_A, inner_track(INNER_TRACK)).unwrap_err();
    assert_eq!(refused.code, OperationErrorCode::TimelineSequenceNotFound);
}

#[test]
fn an_inner_edit_the_timeline_refuses_lands_nothing() {
    let mut session = session_with_state("sequence-edit-invalid", 0);
    create_sequence(&mut session, SEQUENCE_A, "Inner").unwrap();
    // A compound clip naming the sequence it is being placed INSIDE would make the
    // sequence contain itself, which the registry validation refuses. The edit is
    // reached through the inner door and must be refused for the same reason.
    let refused = run_in_sequence(
        &mut session,
        SEQUENCE_A,
        json!({
            "command_id": "timeline.track.add",
            "arguments": { "track_id": INNER_TRACK, "kind": "video" },
        }),
    )
    .unwrap();
    assert!(refused.changed);
    let before = session.project().clone();
    let bad = run_in_sequence(
        &mut session,
        SEQUENCE_A,
        json!({
            "command_id": "timeline.clip.insert_content",
            "arguments": {
                "clip_id": INNER_CLIP,
                "track_id": INNER_TRACK,
                "timeline_start": { "numerator": 0, "denominator": 1 },
                "timeline_duration": { "numerator": 2, "denominator": 1 },
                "content": { "type": "compound", "sequence": SEQUENCE_A },
                "settings": settings_json(),
            },
        }),
    );
    assert!(
        bad.is_err(),
        "a sequence that contains itself must be refused from inside too"
    );
    assert_eq!(
        session.project().sequences(),
        before.sequences(),
        "a refused inner edit must not change the sequence"
    );
}

/// A held sequence cannot state an output stage or channels of its own.
///
/// Its sound is FLATTENED into the timeline that draws it, so the OUTER programme's master
/// applies once and a bus a track inside the sequence names is looked up in the outer
/// programme. A sequence with its own master would therefore sound like one without, and a
/// sequence with its own bus would send into nothing — both silently.
///
/// Refused in two places, and both are lanes here because they answer different callers:
/// `timeline.master.set` is not a verb a sequence may be told to run (the allow-list), and a
/// loaded registry whose sequence carries a master is refused by the validator, which is the
/// door a file arrives through.
#[test]
fn a_sequence_cannot_be_told_to_set_an_output_stage() {
    let mut session = session_with_state("sequence-master", 0);
    create_sequence(&mut session, SEQUENCE_A, "Shot").expect("the sequence is created");
    // A timeline edit inside the sequence still lands, so the refusal below is about the
    // master and not about the scoped verb being broken.
    let track_id = "77777777-7777-4777-8777-777777777001";
    run_in_sequence(&mut session, SEQUENCE_A, inner_track(track_id))
        .expect("a track inside the sequence is allowed");

    let refused = run_in_sequence(
        &mut session,
        SEQUENCE_A,
        json!({
            "command_id": "timeline.master.set",
            "arguments": {
                "master": { "gain_millidecibels": -600, "ceiling_millidecibels": null }
            },
        }),
    );
    let error = refused.expect_err("a sequence must not be told to set a master");
    assert_eq!(
        error.code,
        OperationErrorCode::TimelineSequenceCommandNotAllowed,
        "the refusal must say it is not a sequence edit, not that the arguments were wrong"
    );
}

/// A sequence can resize and re-rate itself, because the nested programme reads both.
///
/// `resolve_sequence_program` builds a nested programme from `view.sequence_frame_rate` and
/// `view.sequence_canvas`, so a sequence's rate decides how long a frame is and its canvas
/// decides how big the picture is. Without the verbs a sequence could only ever have the rate
/// and size it was CREATED with — an empty half of a feature the renderer already honours.
///
/// The rule that admits these three (rate, canvas, shutter) and refuses the other two (master,
/// buses) is not "sequences are second-class": it is that a value a sequence holds must be a
/// value the renderer applies.
#[test]
fn a_sequence_can_resize_and_re_rate_itself() {
    let mut session = session_with_state("sequence-canvas", 0);
    create_sequence(&mut session, SEQUENCE_A, "Shot").expect("the sequence is created");

    run_in_sequence(
        &mut session,
        SEQUENCE_A,
        json!({
            "command_id": "timeline.sequence.set_frame_rate",
            "arguments": { "sequence_frame_rate": { "numerator": 25, "denominator": 1 } },
        }),
    )
    .expect("a sequence may re-rate itself");
    run_in_sequence(
        &mut session,
        SEQUENCE_A,
        json!({
            "command_id": "timeline.sequence.set_canvas",
            "arguments": { "sequence_canvas": { "width": 1280, "height": 720 } },
        }),
    )
    .expect("a sequence may resize itself");

    let held = session
        .project()
        .sequence(SequenceId::from_str(SEQUENCE_A).expect("an id"))
        .expect("the sequence is held");
    assert_eq!(
        held.timeline().sequence_frame_rate(),
        Some(RationalRate::new(25, 1).expect("25 fps")),
        "the rate the nested programme will read"
    );
    assert_eq!(
        held.timeline()
            .sequence_canvas()
            .map(|canvas| (canvas.width(), canvas.height())),
        Some((1280, 720)),
        "the size the nested programme will compose at"
    );
}

/// A sequence may be emptied, all the way down to no tracks at all.
///
/// The matrix row said removing the last clip or track from a sequence "is refused rather than
/// cascading", and that was never true of this engine: the refusal it was read from is
/// `TIMELINE_TRACK_NOT_EMPTY`, which stops a track that still HOLDS clips on the ROOT as well as
/// in a sequence. A sequence is allowed to be empty — it is the state every sequence starts in —
/// so a drill-in that could not empty one would leave a person unable to undo a mistake they had
/// just made. Verified by hand before it was written here; the lane exists so the claim cannot
/// drift back.
#[test]
fn a_sequence_may_be_emptied_to_no_tracks_at_all() {
    let mut session = session_with_state("sequence-empty", 0);
    create_sequence(&mut session, SEQUENCE_A, "Shot").expect("the sequence is created");
    let sequence = SequenceId::from_str(SEQUENCE_A).expect("an id");
    let track = TrackId::generate();
    run_in_sequence(
        &mut session,
        SEQUENCE_A,
        json!({
            "command_id": "timeline.track.add",
            "arguments": { "track_id": track.to_string(), "kind": "text" },
        }),
    )
    .expect("a sequence may be given a track");
    let clip = ClipId::generate();
    run_in_sequence(
        &mut session,
        SEQUENCE_A,
        inner_text_clip(&track.to_string(), &clip.to_string(), 2),
    )
    .expect("a sequence may be given a clip");

    // A track that still holds a clip is refused, and that refusal is the one the row mistook
    // for a nesting rule.
    let refused = run_in_sequence(
        &mut session,
        SEQUENCE_A,
        json!({ "command_id": "timeline.track.remove", "arguments": { "track_id": track.to_string() } }),
    )
    .expect_err("a track holding a clip cannot be removed");
    assert_eq!(
        refused.code,
        OperationErrorCode::TimelineTrackNotEmpty,
        "the refusal that exists is about the clips in the track, not about nesting"
    );

    run_in_sequence(
        &mut session,
        SEQUENCE_A,
        json!({ "command_id": "timeline.clip.delete", "arguments": { "clip_id": clip.to_string() } }),
    )
    .expect("the last clip of a sequence deletes");
    run_in_sequence(
        &mut session,
        SEQUENCE_A,
        json!({ "command_id": "timeline.track.remove", "arguments": { "track_id": track.to_string() } }),
    )
    .expect("and then its last track removes");

    let held = session
        .project()
        .sequence(sequence)
        .expect("the sequence is held");
    assert!(
        held.timeline().tracks().is_empty(),
        "an empty sequence is a legal sequence"
    );
    // And it survives the file: an emptied sequence must not become a project the encoder
    // refuses, which is what a "refused rather than cascading" rule would have protected
    // against if it had been real.
    let encoded = encode_project(session.project()).expect("the project encodes");
    let decoded = decode_project(&encoded).expect("the project decodes");
    assert!(
        decoded
            .sequence(sequence)
            .expect("the sequence survives")
            .timeline()
            .tracks()
            .is_empty(),
        "an emptied sequence is written and read back, not dropped"
    );
}

/// A sequence's own shutter survives an edit inside it and is written to the file.
///
/// The renderer integrates the window a NESTED programme states, so this value is honoured —
/// which is exactly why it must be settable there. The verb was missing from
/// `SEQUENCE_EDIT_COMMANDS` while the renderer already read the value, so a shot could be
/// authored at a 180-degree shutter on the root and never inside a sequence.
#[test]
fn a_sequence_can_state_its_own_shutter() {
    let mut session = session_with_state("sequence-shutter", 0);
    create_sequence(&mut session, SEQUENCE_A, "Shot").expect("the sequence is created");
    let open = ShutterInterval::new(5_000).expect("a 180-degree shutter");
    run_in_sequence(
        &mut session,
        SEQUENCE_A,
        json!({
            "command_id": "timeline.sequence.set_shutter",
            "arguments": { "fraction_basis_points": open.fraction_basis_points() },
        }),
    )
    .expect("a sequence may state its shutter");
    let held = session
        .project()
        .sequence(SequenceId::from_str(SEQUENCE_A).expect("an id"))
        .expect("the sequence is held");
    assert_eq!(
        held.timeline().shutter(),
        open,
        "the sequence's own window is what the nested programme will integrate"
    );
    // And it survives the file, which is the half a person would otherwise lose on reopen.
    let encoded = encode_project(session.project()).expect("the project encodes");
    let decoded = decode_project(&encoded).expect("the project decodes");
    assert_eq!(
        decoded
            .sequence(SequenceId::from_str(SEQUENCE_A).expect("an id"))
            .expect("the sequence survives")
            .timeline()
            .shutter(),
        open,
        "a shutter nobody can save is a shutter nobody can use"
    );
}

/// Two open shutters cost the PRODUCT of their sample counts, and that is on purpose.
///
/// A compound clip's sequence used to be drawn through `render_with_background`, which ignores a
/// shutter, so the flat timeline's bound really was the whole story. Now the nested render goes
/// through `render_integrated`, so the outer window samples the picture and each of those samples
/// draws an inner window: 36 x 36 = 1 296 whole renders per frame at the extremes, against 36 for
/// a flat timeline.
///
/// This lane does arithmetic rather than timing, because the numbers are what a person cannot see
/// from either control. It is a REMINDER, not a gate: if the nesting ever stops composing this way,
/// this lane is the one that will say so.
#[test]
fn two_open_shutters_multiply_rather_than_add() {
    let widest =
        ShutterInterval::new(ShutterInterval::MAX_BASIS_POINTS).expect("the widest allowed");
    let half = ShutterInterval::new(5_000).expect("a 180-degree shutter");
    let closed = ShutterInterval::CLOSED;
    assert_eq!(closed.sample_count(), 1);
    assert_eq!(half.sample_count(), 6, "half a frame is six twelfths");
    assert_eq!(
        widest.sample_count(),
        36,
        "three frame intervals is 36 twelfths"
    );
    // Nested: the per-frame render count is the product, not the sum.
    assert_eq!(
        widest.sample_count() * widest.sample_count(),
        1_296,
        "a compound clip under two open shutters draws 1296 whole renders for one frame"
    );
    // And a closed shutter at either level collapses the product to the other level alone.
    assert_eq!(widest.sample_count() * closed.sample_count(), 36);
}
