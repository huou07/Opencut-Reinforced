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

/// A link needs TWO clips, and the command says so instead of writing a broken project.
///
/// `ProjectTimeline::validate` refuses a group of one — a hand-edited file or a half-finished
/// delete would leave one — so a command that linked a single clip produced a project its own
/// writer would not accept. The failure surfaced on the NEXT save, far from the edit: found by
/// running `timeline link --clip <one id>`, which answered
/// `STORAGE_FAILURE: project document is invalid: project schema version 17 data is invalid`
/// on the command AFTER it.
///
/// The check counts over the WHOLE timeline, not over the named clips, because joining a group
/// that already has two members by naming only the third is legal — and the lane proves that
/// too, since a first version of this rule would have refused it.
#[test]
fn a_link_of_one_clip_is_refused_where_it_is_asked_for() {
    let (mut session, video, _audio) = paired_session("link-of-one");
    let before = session.project().clone();

    let refused = execute(
        &mut session,
        "timeline.clips.link",
        json!({ "clip_ids": [CLIP_A] }),
    )
    .unwrap_err();
    assert_eq!(
        refused.code,
        OperationErrorCode::TimelineLinkNeedsAnotherClip,
        "one clip has nothing to be linked to"
    );
    assert_eq!(
        session.project(),
        &before,
        "a refused link leaves the project untouched, which is the whole point of refusing it \
         here rather than at the writer"
    );

    // Two clips is legal, and so is joining that group by naming only a third: the group it
    // joins already has its second member, so counting only the NAMED clips would refuse work
    // a person asked for.
    execute(
        &mut session,
        "timeline.clips.link",
        json!({ "clip_ids": [CLIP_A, CLIP_B] }),
    )
    .unwrap();
    let link = link_group(&session, CLIP_A).expect("the pair shares a group");
    insert_clip(
        &mut session,
        CLIP_C,
        &video,
        MEDIA_A,
        (8, 1),
        (0, 1),
        (1, 1),
    )
    .unwrap();
    execute(
        &mut session,
        "timeline.clips.link",
        json!({ "clip_ids": [CLIP_C], "link": link }),
    )
    .expect("joining an existing group with one named clip is legal");
    assert_eq!(link_group(&session, CLIP_C), Some(link));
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
        matches!(error, ProjectCodecError::InvalidV17Data),
        "a group of one has nothing to move with and must not decode: {error:?}"
    );
}

#[test]
fn linking_a_clip_that_is_already_in_a_group_does_not_strand_its_old_partner() {
    // A clip holds one id, so re-linking it is a MOVE from one group to
    // another. The clip that stays behind would name a group of one - the state
    // the file reader refuses - so the command has to reach it too, or a link
    // writes a project that cannot be opened again.
    let mut session = session_with_state("link-relink", 0);
    seed_media_and_track(&mut session, MEDIA_A, TRACK_A);
    add_track(&mut session, TRACK_B, "audio").unwrap();
    add_track(&mut session, TRACK_C, "audio").unwrap();
    execute(
        &mut session,
        "media.add",
        json!({ "item": audio_media_item(MEDIA_B, "file:///missing/sound.wav") }),
    )
    .unwrap();
    execute(
        &mut session,
        "media.add",
        json!({ "item": audio_media_item(MEDIA_C, "file:///missing/other.wav") }),
    )
    .unwrap();
    for (clip, track, media) in [
        (CLIP_A, TRACK_A, MEDIA_A),
        (CLIP_B, TRACK_B, MEDIA_B),
        (CLIP_C, TRACK_C, MEDIA_C),
    ] {
        insert_clip(&mut session, clip, track, media, (0, 1), (0, 1), (4, 1)).unwrap();
    }
    execute(
        &mut session,
        "timeline.clips.link",
        json!({ "clip_ids": [CLIP_A, CLIP_B] }),
    )
    .unwrap();
    let first = link_group(&session, CLIP_A).expect("the pair must share a group");

    execute(
        &mut session,
        "timeline.clips.link",
        json!({ "clip_ids": [CLIP_A, CLIP_C] }),
    )
    .unwrap();
    let second = link_group(&session, CLIP_A).expect("the new pair must share a group");
    assert_ne!(first, second, "the clip must have MOVED to the new group");
    assert_eq!(link_group(&session, CLIP_C), Some(second));
    let stranded = link_group(&session, CLIP_B);
    assert_ne!(
        stranded,
        Some(first),
        "the clip left in the old group would name a group of one, which the file reader refuses"
    );
    // The real proof is that the project can still be read: encoding and
    // decoding runs the whole-timeline validation the command does not.
    let encoded = encode_project(&session.project).unwrap();
    decode_project(&encoded).expect("a link must not write a project that cannot be opened");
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

#[test]
fn deleting_one_of_a_pair_unlinks_the_other_in_the_same_change() {
    let (mut session, video, audio) = paired_session("delete-member");
    execute(
        &mut session,
        "timeline.clips.link",
        json!({ "clip_ids": [CLIP_A, CLIP_B] }),
    )
    .unwrap();
    let link = link_group(&session, CLIP_A).expect("the pair must share a group");

    let deleted = execute(
        &mut session,
        "timeline.clip.delete",
        json!({ "clip_id": CLIP_A }),
    )
    .expect("deleting one member must succeed");
    assert_eq!(
        deleted.change_set.changes.len(),
        1,
        "one gesture is one change, or undo would need two presses"
    );
    assert!(
        matches!(
            deleted.change_set.changes[0],
            ProjectChange::TimelineClipDeletedFromGroup { .. }
        ),
        "the change must say a group lost a member"
    );

    // The survivor must not still name the group. A group of one is a document
    // the file refuses to read, so leaving it would make this delete write a
    // project nothing can open — measured as `STORAGE_FAILURE: project document
    // is invalid` from the real verb, which names neither the link nor the clip.
    assert_eq!(
        link_group(&session, CLIP_B),
        None,
        "the clip left behind must not keep a group of one"
    );
    assert!(
        clip_spans(&session, &video).is_empty(),
        "the deleted clip's track must be empty"
    );
    assert_eq!(
        clip_spans(&session, &audio).len(),
        1,
        "the sound stays where it is"
    );
    // And the project it produced is one the encoder accepts, which is the
    // property the real verb was failing.
    let encoded = crate::encode_project(&session.project).expect("the file must encode");
    crate::decode_project(&encoded).expect("and read back");

    // One undo puts the clip back AND re-forms the group.
    execute(&mut session, "history.undo", json!({})).unwrap();
    assert_eq!(
        clip_spans(&session, &video).len(),
        1,
        "the deleted clip must come back"
    );
    assert_eq!(
        link_group(&session, CLIP_A),
        Some(link),
        "the picture must be in its group again: {link}"
    );
    assert_eq!(
        link_group(&session, CLIP_B),
        Some(link),
        "and so must the sound"
    );
}

#[test]
fn a_ripple_delete_of_a_group_member_closes_the_gap_and_unlinks_the_rest() {
    let (mut session, video, audio) = paired_session("ripple-member");
    // A second clip on the picture's track, so the gap the ripple closes is
    // visible: without it, "closed" and "left a hole" look the same.
    insert_clip(
        &mut session,
        CLIP_C,
        TRACK_A,
        MEDIA_A,
        (6, 1),
        (0, 1),
        (1, 1),
    )
    .unwrap();
    execute(
        &mut session,
        "timeline.clips.link",
        json!({ "clip_ids": [CLIP_A, CLIP_B] }),
    )
    .unwrap();
    let link = link_group(&session, CLIP_A).expect("the pair must share a group");

    let deleted = execute(
        &mut session,
        "timeline.clip.ripple_delete",
        json!({ "clip_id": CLIP_A }),
    )
    .expect("rippling one member out must succeed");
    assert!(
        matches!(
            deleted.change_set.changes[0],
            ProjectChange::TimelineClipRippleDeletedFromGroup { .. }
        ),
        "the change must say a group lost a member to a ripple"
    );

    // The clip after the hole moved BACK by the deleted clip's length...
    assert_eq!(
        start_of(&session, &video, CLIP_C),
        RationalTime::new(2, 1).expect("two seconds"),
        "the gap on the picture's own track must close: 6 s minus the 4 s member"
    );
    // ...and the sound stayed where it was, because a ripple on one track must
    // not drag the other half of a group out of sync.
    assert_eq!(
        start_of(&session, &audio, CLIP_B),
        RationalTime::new(0, 1).expect("zero"),
        "the sound must not be pulled early by the picture's ripple"
    );
    assert_eq!(
        link_group(&session, CLIP_B),
        None,
        "the survivor must not keep a group of one"
    );
    let _ = link;
    let encoded = crate::encode_project(&session.project).expect("the file must encode");
    crate::decode_project(&encoded).expect("and read back");
}

#[test]
fn undoing_a_group_delete_puts_the_group_back_with_one_press() {
    let (mut session, video, _audio) = paired_session("undo-member");
    execute(
        &mut session,
        "timeline.clips.link",
        json!({ "clip_ids": [CLIP_A, CLIP_B] }),
    )
    .unwrap();
    let link = link_group(&session, CLIP_A).expect("the pair must share a group");
    execute(
        &mut session,
        "timeline.clip.delete",
        json!({ "clip_id": CLIP_A }),
    )
    .unwrap();
    execute(&mut session, "history.undo", json!({})).unwrap();
    assert_eq!(
        link_group(&session, CLIP_A),
        Some(link),
        "one undo must put the picture back in its group"
    );
    assert_eq!(
        link_group(&session, CLIP_B),
        Some(link),
        "and re-link the sound, or the pair would come back half-joined"
    );
    assert_eq!(clip_spans(&session, &video).len(), 1);
}

#[test]
fn trimming_one_member_shortens_the_other_to_the_same_edge() {
    let (mut session, video, audio) = paired_session("link-trim");
    execute(
        &mut session,
        "timeline.clips.link",
        json!({ "clip_ids": [CLIP_A, CLIP_B] }),
    )
    .unwrap();

    // The gesture: drag the picture's end to two seconds. A link says these two
    // clips are one take, so leaving the sound at four seconds would desync the
    // very pair the link exists to keep together.
    execute(
        &mut session,
        "timeline.clip.trim",
        json!({ "clip_id": CLIP_A, "edge": "end", "timeline_time": { "numerator": 2, "denominator": 1 } }),
    )
    .unwrap();

    let picture = clip_spans(&session, &video);
    let sound = clip_spans(&session, &audio);
    assert_eq!(picture[0].1, RationalTime::ZERO);
    assert_eq!(picture[0].2, RationalTime::new(2, 1).expect("a valid time"));
    assert_eq!(
        sound[0].2,
        RationalTime::new(2, 1).expect("a valid time"),
        "the sound must be trimmed to the same end, not left running past it"
    );
}

#[test]
fn undoing_a_linked_trim_restores_every_member_in_one_press() {
    let (mut session, video, audio) = paired_session("undo-linked-trim");
    execute(
        &mut session,
        "timeline.clips.link",
        json!({ "clip_ids": [CLIP_A, CLIP_B] }),
    )
    .unwrap();
    execute(
        &mut session,
        "timeline.clip.trim",
        json!({ "clip_id": CLIP_A, "edge": "end", "timeline_time": { "numerator": 3, "denominator": 1 } }),
    )
    .unwrap();
    assert_eq!(
        clip_spans(&session, &audio)[0].2,
        RationalTime::new(3, 1).expect("a valid time")
    );
    execute(&mut session, "history.undo", json!({})).unwrap();
    assert_eq!(
        clip_spans(&session, &video)[0].2,
        RationalTime::new(4, 1).expect("a valid time"),
        "one press must put the picture back"
    );
    assert_eq!(
        clip_spans(&session, &audio)[0].2,
        RationalTime::new(4, 1).expect("a valid time"),
        "and the sound with it, or undo would leave the pair desynced"
    );
}

#[test]
fn a_linked_trim_lands_on_the_edge_whatever_the_members_started_at() {
    let (mut session, video, audio) = paired_session("link-trim-absolute");
    // One member starts a frame late, which is legal for a link: the group claims
    // they belong together, not that they begin together.
    execute(
        &mut session,
        "timeline.clip.move",
        json!({ "clip_id": CLIP_B, "track_id": TRACK_B, "timeline_start": { "numerator": 1, "denominator": 30 } }),
    )
    .unwrap();
    execute(
        &mut session,
        "timeline.clips.link",
        json!({ "clip_ids": [CLIP_A, CLIP_B] }),
    )
    .unwrap();
    execute(
        &mut session,
        "timeline.clip.trim",
        json!({ "clip_id": CLIP_A, "edge": "end", "timeline_time": { "numerator": 2, "denominator": 1 } }),
    )
    .unwrap();
    // An ABSOLUTE edge, not a delta: a member that started late must end on the
    // same frame, or the pair keeps its one-frame offset forever.
    let picture = clip_spans(&session, &video);
    let sound = clip_spans(&session, &audio);
    let end = |(_, start, duration): (String, RationalTime, RationalTime)| {
        start.checked_add(duration).expect("an end")
    };
    assert_eq!(
        end(picture[0].clone()),
        RationalTime::new(2, 1).expect("a valid time")
    );
    assert_eq!(
        end(sound[0].clone()),
        RationalTime::new(2, 1).expect("a valid time"),
        "a trim names an edge time, so every member must reach it, even one that started late"
    );
}

#[test]
fn a_linked_trim_reaching_a_locked_track_is_refused_rather_than_half_applied() {
    let (mut session, video, _audio) = paired_session("link-trim-locked");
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
            "track_id": TRACK_B,
            "state": { "locked": true, "visible": true, "muted": false, "solo": false },
        }),
    )
    .unwrap();
    let refused = execute(
        &mut session,
        "timeline.clip.trim",
        json!({ "clip_id": CLIP_A, "edge": "end", "timeline_time": { "numerator": 2, "denominator": 1 } }),
    )
    .expect_err("a group reaching a locked track cannot be edited");
    assert_eq!(refused.code, OperationErrorCode::TimelineTrackLocked);
    assert_eq!(
        clip_spans(&session, &video)[0].2,
        RationalTime::new(4, 1).expect("a valid time"),
        "the picture must be untouched when its sound could not move"
    );
}

#[test]
fn a_ripple_trim_of_a_linked_clip_is_refused_rather_than_moving_other_peoples_clips() {
    let (mut session, video, _audio) = paired_session("link-trim-ripple");
    execute(
        &mut session,
        "timeline.clips.link",
        json!({ "clip_ids": [CLIP_A, CLIP_B] }),
    )
    .unwrap();
    let refused = execute(
        &mut session,
        "timeline.clip.trim",
        json!({
            "clip_id": CLIP_A,
            "edge": "end",
            "timeline_time": { "numerator": 2, "denominator": 1 },
            "ripple": true,
        }),
    )
    .expect_err("closing the gap on every member's track is not one gesture");
    assert_eq!(
        refused.code,
        OperationErrorCode::TimelineLinkedRippleUnsupported
    );
    assert_eq!(
        clip_spans(&session, &video)[0].2,
        RationalTime::new(4, 1).expect("a valid time")
    );
}

#[test]
fn an_unlinked_clip_still_trims_alone() {
    let (mut session, video, audio) = paired_session("trim-alone");
    execute(
        &mut session,
        "timeline.clip.trim",
        json!({ "clip_id": CLIP_A, "edge": "end", "timeline_time": { "numerator": 2, "denominator": 1 } }),
    )
    .unwrap();
    assert_eq!(
        clip_spans(&session, &video)[0].2,
        RationalTime::new(2, 1).expect("a valid time")
    );
    assert_eq!(
        clip_spans(&session, &audio)[0].2,
        RationalTime::new(4, 1).expect("a valid time"),
        "an unlinked clip's neighbour must not move"
    );
}
