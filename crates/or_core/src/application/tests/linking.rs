// Clips that move together: linking, carrying, and every refusal on the way.

use super::super::*;
use super::support::*;
use super::*;
use crate::ProjectCodecError;
use serde_json::json;

/// A session with one video track and one audio track, each holding a clip that
/// the same media produced — the picture-and-its-sound a link is for.
fn paired_session(name: &str) -> (ProjectSession, String, String) {
    let mut session = session_with_state(name, 0);
    seed_media_and_track(&mut session, MEDIA_A, TRACK_A);
    add_track(&mut session, TRACK_B, "audio").unwrap();
    execute(
        &mut session,
        "media.add",
        json!({ "item": audio_media_item(MEDIA_B, "file:///missing/sound.wav") }),
    )
    .unwrap();
    insert_clip(
        &mut session,
        CLIP_A,
        TRACK_A,
        MEDIA_A,
        (0, 1),
        (0, 1),
        (4, 1),
    )
    .unwrap();
    insert_clip(
        &mut session,
        CLIP_B,
        TRACK_B,
        MEDIA_B,
        (0, 1),
        (0, 1),
        (4, 1),
    )
    .unwrap();
    (session, TRACK_A.to_owned(), TRACK_B.to_owned())
}

fn start_of(session: &ProjectSession, track_id: &str, clip_id: &str) -> RationalTime {
    clip_spans(session, track_id)
        .into_iter()
        .find(|(id, _, _)| *id == clip_id)
        .map(|(_, start, _)| start)
        .expect("the clip is on that track")
}

fn link_group(session: &ProjectSession, clip_id: &str) -> Option<LinkId> {
    session
        .project
        .timeline()
        .tracks()
        .iter()
        .flat_map(|track| track.clips())
        .find(|clip| clip.id().to_string() == clip_id)
        .and_then(|clip| clip.link())
}

#[test]
fn a_link_moves_the_picture_and_its_sound_together() {
    let (mut session, video, audio) = paired_session("link-move");
    execute(
        &mut session,
        "timeline.clips.link",
        json!({ "clip_ids": [CLIP_A, CLIP_B] }),
    )
    .unwrap();
    let link = link_group(&session, CLIP_A).expect("the pair must share a group");
    assert_eq!(link_group(&session, CLIP_B), Some(link));

    // The drag: the picture to one second. Its sound comes with it, which is the
    // whole reason the two were linked.
    execute(
        &mut session,
        "timeline.clip.move",
        json!({
            "clip_id": CLIP_A,
            "track_id": video,
            "timeline_start": rational_json(1, 1),
        }),
    )
    .unwrap();
    assert_eq!(
        start_of(&session, &video, CLIP_A),
        RationalTime::new(1, 1).unwrap()
    );
    assert_eq!(
        start_of(&session, &audio, CLIP_B),
        RationalTime::new(1, 1).unwrap(),
        "the sound must have travelled with the picture"
    );
}

#[test]
fn one_undo_puts_a_linked_move_back_on_both_tracks() {
    let (mut session, video, audio) = paired_session("link-undo");
    execute(
        &mut session,
        "timeline.clips.link",
        json!({ "clip_ids": [CLIP_A, CLIP_B] }),
    )
    .unwrap();
    let link = link_group(&session, CLIP_A).expect("a group");
    execute(
        &mut session,
        "timeline.clip.move",
        json!({
            "clip_id": CLIP_A,
            "track_id": video,
            "timeline_start": rational_json(2, 1),
        }),
    )
    .unwrap();
    execute(&mut session, "history.undo", json!({})).unwrap();
    assert_eq!(
        start_of(&session, &video, CLIP_A),
        RationalTime::ZERO,
        "one undo must restore the picture"
    );
    assert_eq!(
        start_of(&session, &audio, CLIP_B),
        RationalTime::ZERO,
        "and its sound, in the same step: they were never two edits"
    );
    assert_eq!(
        link_group(&session, CLIP_A),
        Some(link),
        "the group survives the undo: it was not what changed"
    );
}

#[test]
fn an_unlinked_clip_moves_alone() {
    let (mut session, video, audio) = paired_session("link-none");
    execute(
        &mut session,
        "timeline.clip.move",
        json!({
            "clip_id": CLIP_A,
            "track_id": video,
            "timeline_start": rational_json(1, 1),
        }),
    )
    .unwrap();
    assert_eq!(
        start_of(&session, &audio, CLIP_B),
        RationalTime::ZERO,
        "a clip nobody linked must not carry another"
    );
}

#[test]
fn a_group_reaching_a_locked_track_is_refused_rather_than_split() {
    let (mut session, video, audio) = paired_session("link-locked");
    execute(
        &mut session,
        "timeline.clips.link",
        json!({ "clip_ids": [CLIP_A, CLIP_B] }),
    )
    .unwrap();
    execute(
        &mut session,
        "timeline.track.set_state",
        json!({
            "track_id": audio,
            "state": { "locked": true, "visible": true, "muted": false, "solo": false },
        }),
    )
    .unwrap();
    let error = execute(
        &mut session,
        "timeline.clip.move",
        json!({
            "clip_id": CLIP_A,
            "track_id": video,
            "timeline_start": rational_json(1, 1),
        }),
    )
    .unwrap_err();
    assert_eq!(error.code, OperationErrorCode::TimelineTrackLocked);
    assert_eq!(
        start_of(&session, &video, CLIP_A),
        RationalTime::ZERO,
        "a refused move must leave the draggable side where it was"
    );
}

#[test]
fn unlinking_takes_the_clips_out_and_the_next_move_carries_nothing() {
    let (mut session, video, audio) = paired_session("link-unlink");
    execute(
        &mut session,
        "timeline.clips.link",
        json!({ "clip_ids": [CLIP_A, CLIP_B] }),
    )
    .unwrap();
    execute(
        &mut session,
        "timeline.clips.link",
        json!({ "clip_ids": [CLIP_A, CLIP_B], "unlink": true }),
    )
    .unwrap();
    assert_eq!(link_group(&session, CLIP_A), None);
    assert_eq!(link_group(&session, CLIP_B), None);
    execute(
        &mut session,
        "timeline.clip.move",
        json!({
            "clip_id": CLIP_A,
            "track_id": video,
            "timeline_start": rational_json(1, 1),
        }),
    )
    .unwrap();
    assert_eq!(start_of(&session, &audio, CLIP_B), RationalTime::ZERO);
}

#[test]
fn a_group_of_one_is_refused_when_the_file_is_read() {
    // The state a half-finished delete leaves: one clip claiming a group. It is
    // refused when the file is READ, so no command ever sees it and no reader
    // has to decide what a group of one would mean.
    let mut session = fixed_session();
    let track_id = TRACK_C.parse::<TrackId>().unwrap();
    session
        .execute_command(CommandEnvelope::import_timeline_captions(
            session.project_id(),
            session.project_instance_id(),
            session.project_revision(),
            track_id,
            vec![caption_clip_state(CLIP_A, (0, 1), (1, 1), "alone")],
        ))
        .unwrap();

    // The link is written BY HAND into an otherwise real file, because no
    // command can produce this state — that is the point of the rule.
    let encoded = encode_project(&session.project).unwrap();
    let marker = format!(r#""id": "{CLIP_A}""#);
    let orphan = LinkId::generate();
    assert!(
        encoded.contains(&marker),
        "the clip must be in the file: {encoded}"
    );
    let patched = encoded.replace(&marker, &format!(r#""id": "{CLIP_A}","link":"{orphan}""#));
    let error = decode_project(&patched).unwrap_err();
    assert!(
        matches!(error, ProjectCodecError::InvalidV12Data),
        "a group of one has nothing to move with and must not decode: {error:?}"
    );
}

#[test]
fn unlinking_one_of_a_pair_leaves_the_other_in_a_valid_project() {
    // The clip that stays behind names a group nobody else carries, which is the
    // state the validation rule above refuses. So unlinking must clear the WHOLE
    // group, not just the clips that were named.
    let (mut session, _video, _audio) = paired_session("link-half");
    execute(
        &mut session,
        "timeline.clips.link",
        json!({ "clip_ids": [CLIP_A, CLIP_B] }),
    )
    .unwrap();
    execute(
        &mut session,
        "timeline.clips.link",
        json!({ "clip_ids": [CLIP_A], "unlink": true }),
    )
    .unwrap();
    assert_eq!(link_group(&session, CLIP_A), None);
    assert_eq!(
        link_group(&session, CLIP_B),
        None,
        "the clip left behind must not keep a group of one"
    );
}
