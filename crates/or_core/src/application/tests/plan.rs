// What a frame depends on: the plan compiled before any pixel is drawn.

use super::super::*;
use super::support::*;
use super::*;
use crate::render_plan::{DeadReason, PlanSequence, RenderPlan, frame_time, frames_touched_by};
use serde_json::json;

fn clip_id(index: usize) -> String {
    format!("{index:08}-0000-4000-8000-000000000000")
}

/// A 30 fps video track holding `spans` as `(start, duration)` seconds, opened
/// as a session so a lane can edit it further before asking for a plan.
fn session_with(name: &str, spans: &[(i64, i64)]) -> ProjectSession {
    let mut session = session_with_state(name, 0);
    seed_media_and_track(&mut session, MEDIA_A, TRACK_A);
    execute(
        &mut session,
        "timeline.sequence.set_frame_rate",
        json!({ "sequence_frame_rate": { "numerator": 30, "denominator": 1 } }),
    )
    .unwrap();
    for (index, (start, duration)) in spans.iter().enumerate() {
        insert_clip(
            &mut session,
            &clip_id(index),
            TRACK_A,
            MEDIA_A,
            (*start, 1),
            (0, 1),
            (*duration, 1),
        )
        .unwrap();
    }
    session
}

fn ids(plan: &RenderPlan, frame: u64) -> Vec<String> {
    plan.clips_for(frame)
        .into_iter()
        .map(|clip| clip.clip_id.clone())
        .collect()
}

#[test]
fn a_frame_names_only_the_clips_that_reach_it() {
    let session = session_with("plan-frames", &[(0, 2), (4, 2)]);
    let plan = RenderPlan::of(&session.project).expect("the project can be planned");
    assert_eq!(
        plan.frame_count, 180,
        "the render ends with the last clip, at six seconds"
    );
    assert_eq!(ids(&plan, 0), [clip_id(0)]);
    assert_eq!(
        plan.clips_for(90).len(),
        0,
        "between the clips nothing draws"
    );
    assert_eq!(ids(&plan, 130), [clip_id(1)], "two seconds into the second");
}

#[test]
fn the_segments_cover_every_frame_exactly_once() {
    let session = session_with("plan-segments", &[(0, 2), (3, 1), (5, 2)]);
    let plan = RenderPlan::of(&session.project).expect("the project can be planned");
    let mut next = 0;
    for segment in &plan.segments {
        assert_eq!(segment.first_frame, next, "segments must be contiguous");
        assert!(segment.frames() > 0, "no empty segment");
        next = segment.end_frame;
    }
    assert_eq!(next, plan.frame_count, "the last segment ends the render");
}

#[test]
fn a_hidden_track_is_dead_and_says_so() {
    let mut session = session_with("plan-dead", &[(0, 2)]);
    let plan = RenderPlan::of(&session.project).expect("planned");
    assert!(plan.dead_clips().is_empty(), "nothing is dead yet");

    execute(
        &mut session,
        "timeline.track.set_state",
        json!({
            "track_id": TRACK_A,
            "state": { "locked": false, "visible": false, "muted": false, "solo": false },
        }),
    )
    .unwrap();
    let plan = RenderPlan::of(&session.project).expect("planned");
    assert_eq!(plan.dead_clips().len(), 1);
    assert_eq!(plan.dead_clips()[0].dead, Some(DeadReason::TrackHidden));
    assert_eq!(
        plan.dead_clips()[0].dead.map(DeadReason::explanation),
        Some("the track is hidden")
    );
    assert_eq!(
        plan.clips_for(0).len(),
        0,
        "a dead clip must not be planned into a frame"
    );
}

#[test]
fn a_change_to_one_clip_dirties_only_the_frames_it_can_reach() {
    // The third clip pins the render end, so moving the middle one cannot change
    // the frame count — otherwise every frame differs and the lane would be
    // measuring the truncation rather than the reach of a change.
    let mut session = session_with("plan-dirty", &[(0, 1), (5, 1), (9, 1)]);
    let before = RenderPlan::of(&session.project).expect("planned");
    execute(
        &mut session,
        "timeline.clip.move",
        json!({
            "clip_id": clip_id(1),
            "track_id": TRACK_A,
            "timeline_start": { "numerator": 2, "denominator": 1 },
        }),
    )
    .unwrap();
    let after = RenderPlan::of(&session.project).expect("planned");
    assert_eq!(
        before.frame_count, after.frame_count,
        "the fixture must not change how long the render is"
    );
    let dirty = before.dirty_frames(&after);
    assert!(!dirty.is_empty(), "a moved clip must dirty something");
    // Two bands, and only two: the frames the clip arrived at (2–3 s) and the
    // ones it left (5–6 s). Anything else means the plan dirtied frames the change
    // cannot reach.
    let reached = |frame: &u64| (60..90).contains(frame) || (150..180).contains(frame);
    assert!(
        dirty.iter().all(reached),
        "only the frames the clip left and arrived at can differ: {dirty:?}"
    );
}

/// A GRADE is the most common edit there is, and the plan used to be blind to it.
///
/// The plan described geometry and deadness and NOT the settings, so changing a
/// clip's brightness left its digest identical and `dirty_frames` answered
/// "nothing to redo" about a picture that had changed. Measured on the real
/// 10-minute fixture: a grade on one clip answered `0 of 18000 frames changed`.
#[test]
fn a_grade_change_dirties_the_frames_that_clip_covers() {
    let mut session = session_with("plan-grade", &[(0, 2), (4, 2)]);
    let before = RenderPlan::of(&session.project).expect("planned");
    execute(
        &mut session,
        "timeline.clip.update",
        json!({
            "clip_id": clip_id(1),
            "timeline_duration": rational_json(2, 1),
            "content": {
                "type": "media",
                "media_id": MEDIA_A,
                "source_range": {
                    "start": rational_json(0, 1),
                    "duration": rational_json(2, 1),
                },
            },
            "settings": {
                "kind": "visual",
                "value": {
                "transform": {
                    "x_milli_canvas": 0,
                    "y_milli_canvas": 0,
                    "scale_x_milli": 1000,
                    "scale_y_milli": 1000,
                    "rotation_milli_degrees": 0,
                    "anchor_x_basis_points": 5000,
                    "anchor_y_basis_points": 5000,
                },
                "crop": {
                    "left_basis_points": 0,
                    "top_basis_points": 0,
                    "right_basis_points": 0,
                    "bottom_basis_points": 0,
                },
                "opacity": {"basis_points": 10000},
                "effects": [{ "kind": "brightness", "value": { "amount_milli": 400 } }],
                "transition_in": null,
                "transition_out": null,
                },
            },
        }),
    )
    .unwrap();
    let after = RenderPlan::of(&session.project).expect("planned");
    assert_ne!(
        before.digest, after.digest,
        "a grade must change the plan, or nothing downstream can see it"
    );
    let dirty = before.dirty_frames(&after);
    assert!(
        !dirty.is_empty(),
        "a graded clip must dirty the frames it covers"
    );
    // The graded clip is the one starting at 4 s, so only 120..180 can change.
    assert!(
        dirty.iter().all(|frame| (120..180).contains(frame)),
        "only the graded clip's own frames can differ: {dirty:?}"
    );
}

/// The SHUTTER is a sequence setting that changes every frame's picture.
///
/// A shutter integrates several sub-frame instants, so turning it on changes what
/// every frame of the render looks like — including frames whose clips did not
/// move at all. The plan digested the frame rate and the clips and NOT the
/// sequence's exposure, so `dirty_frames` answered "nothing to redo" about a
/// delivered sequence that would now smear, and `--reuse-from` copied the old
/// frames over it.
#[test]
fn a_shutter_change_dirties_every_frame_because_it_changes_every_frame() {
    let mut session = session_with("plan-shutter", &[(0, 2), (4, 2)]);
    let before = RenderPlan::of(&session.project).expect("planned");
    let closed = before.digest.clone();
    execute(
        &mut session,
        "timeline.sequence.set_shutter",
        json!({ "fraction_basis_points": 5000 }),
    )
    .unwrap();
    let after = RenderPlan::of(&session.project).expect("planned");
    assert_ne!(
        closed, after.digest,
        "a shutter must change the plan, or nothing downstream can see it"
    );
    let dirty = before.dirty_frames(&after);
    assert_eq!(
        dirty.len(),
        before.frame_count as usize,
        "a shutter reaches every frame, not only the ones a clip covers"
    );
    // And closing it again returns the plan to what it was, so a person who tries
    // the shutter and changes their mind reuses their first delivery.
    execute(
        &mut session,
        "timeline.sequence.set_shutter",
        json!({ "fraction_basis_points": 0 }),
    )
    .unwrap();
    let reopened = RenderPlan::of(&session.project).expect("planned");
    assert_eq!(
        closed, reopened.digest,
        "closing the shutter must restore the plan"
    );
    assert!(before.dirty_frames(&reopened).is_empty());
}

/// The CANVAS is the other sequence setting that reaches every frame.
///
/// A canvas decides the geometry every clip is scaled into, so changing it
/// changes every frame of the render. It is not a clip setting, so no clip digest
/// moves — the same blindness the shutter had, and the same consequence.
#[test]
fn a_canvas_change_dirties_every_frame_because_it_resizes_every_frame() {
    let mut session = session_with("plan-canvas", &[(0, 2), (4, 2)]);
    let before = RenderPlan::of(&session.project).expect("planned");
    assert_eq!(before.sequence.canvas, None);
    execute(
        &mut session,
        "timeline.sequence.set_canvas",
        json!({ "sequence_canvas": { "width": 1920, "height": 1080 } }),
    )
    .unwrap();
    let after = RenderPlan::of(&session.project).expect("planned");
    assert_ne!(before.digest, after.digest, "a canvas must change the plan");
    assert_eq!(
        after
            .sequence
            .canvas
            .map(|canvas| (canvas.width, canvas.height)),
        Some((1920, 1080))
    );
    assert_eq!(
        before.dirty_frames(&after).len(),
        before.frame_count as usize,
        "a canvas reaches every frame"
    );
}

/// A plan written before the sequence settings existed still reads, and dirties
/// everything against a project that states them.
///
/// The old plan cannot prove the two renders agreed, so the safe answer is "redo
/// it". A read that REFUSED the file would make every stored plan unreadable; a
/// read that silently assumed agreement would reuse frames across a change it
/// never saw.
#[test]
fn a_plan_from_before_the_sequence_settings_reads_as_defaults() {
    let session = session_with("plan-old", &[(0, 2)]);
    let plan = RenderPlan::of(&session.project).expect("planned");
    let mut stored = serde_json::to_value(&plan).expect("encoded");
    // What a build before this field wrote.
    stored
        .as_object_mut()
        .expect("an object")
        .remove("sequence");
    let old: RenderPlan = serde_json::from_value(stored).expect("an old plan must still read");
    assert_eq!(old.sequence, PlanSequence::default());
    assert_eq!(
        old.digest, plan.digest,
        "the digest is carried, not recomputed"
    );
}

#[test]
fn an_unchanged_project_dirties_nothing() {
    let session = session_with("plan-clean", &[(0, 2), (4, 2)]);
    let plan = RenderPlan::of(&session.project).expect("planned");
    let again = RenderPlan::of(&session.project).expect("planned");
    assert_eq!(plan.digest, again.digest);
    assert!(plan.dirty_frames(&again).is_empty());
}

#[test]
fn a_project_with_no_frame_rate_cannot_be_planned() {
    let mut session = session_with_state("plan-no-rate", 0);
    seed_media_and_track(&mut session, MEDIA_A, TRACK_A);
    assert!(
        RenderPlan::of(&session.project).is_none(),
        "a plan without a clock is not an empty plan"
    );
}

#[test]
fn a_project_with_no_end_cannot_be_planned() {
    let mut session = session_with("plan-no-end", &[(0, 2)]);
    execute(
        &mut session,
        "timeline.clip.delete",
        json!({ "clip_id": clip_id(0) }),
    )
    .unwrap();
    assert!(RenderPlan::of(&session.project).is_none());
}

#[test]
fn a_frame_time_is_derived_from_the_plans_own_rate() {
    let session = session_with("plan-time", &[(0, 2)]);
    let plan = RenderPlan::of(&session.project).expect("planned");
    assert_eq!(frame_time(&plan, 0), Some(RationalTime::ZERO));
    assert_eq!(frame_time(&plan, 30), RationalTime::new(1, 1).ok());
}

#[test]
fn a_plan_round_trips_through_json() {
    let session = session_with("plan-json", &[(0, 2), (3, 2)]);
    let plan = RenderPlan::of(&session.project).expect("planned");
    let text = serde_json::to_string(&plan).expect("serialises");
    let back: RenderPlan = serde_json::from_str(&text).expect("reads back");
    assert_eq!(back, plan);
}

#[test]
fn the_frames_a_clip_touches_are_the_ones_a_rerender_must_redo() {
    let session = session_with("plan-touched", &[(0, 2), (4, 2)]);
    let plan = RenderPlan::of(&session.project).expect("planned");
    let touched = frames_touched_by(&plan, &clip_id(1));
    assert_eq!(
        touched.first(),
        Some(&120),
        "the second clip starts at four"
    );
    assert_eq!(touched.last(), Some(&179), "and ends at six");
    assert!(
        frames_touched_by(&plan, "nothing").is_empty(),
        "an unknown clip touches nothing rather than everything"
    );
}

#[test]
fn an_audio_track_is_dead_for_its_own_reason_not_because_it_is_hidden() {
    let mut session = session_with_state("plan-audio", 0);
    seed_media_and_track(&mut session, MEDIA_A, TRACK_A);
    execute(
        &mut session,
        "timeline.sequence.set_frame_rate",
        json!({ "sequence_frame_rate": { "numerator": 30, "denominator": 1 } }),
    )
    .unwrap();
    add_track(&mut session, TRACK_B, "audio").unwrap();
    execute(
        &mut session,
        "media.add",
        json!({ "item": audio_media_item(MEDIA_B, "file:///missing/sound.wav") }),
    )
    .unwrap();
    insert_clip(
        &mut session,
        &clip_id(1),
        TRACK_B,
        MEDIA_B,
        (0, 1),
        (0, 1),
        (2, 1),
    )
    .unwrap();
    let plan = RenderPlan::of(&session.project).expect("planned");
    assert_eq!(plan.dead_clips().len(), 1);
    assert_eq!(
        plan.dead_clips()[0].dead,
        Some(DeadReason::NotAVisualTrack),
        "a VISIBLE audio track draws no picture, and must not be reported as hidden"
    );
}

/// A clip edited INSIDE a sequence dirties the frames its compound clip covers.
///
/// The plan walks the ROOT timeline, so a clip inside a shot was invisible to it: editing one
/// dirtied no frame, the reuse path copied the old frames over the edit, and the export
/// reported success. `RenderSnapshot` learnt this first — its digest walks the registry — and
/// two consumers of "did this change" that disagree is worse than either being blind.
#[test]
fn an_edit_inside_a_sequence_dirties_the_frames_its_compound_clip_covers() {
    let sequence_id = "99999999-9999-4999-8999-999999999999";
    // An EMPTY root timeline: the compound clip is the only content, so the frames it
    // covers are the whole plan and nothing else can overlap it.
    let mut session = session_with("sequence-plan", &[]);
    // A sequence holding one title, and a compound clip on the root drawing it for 0..4 s.
    execute(
        &mut session,
        "timeline.sequences.create",
        json!({
            "sequence_id": sequence_id,
            "name": "Shot",
            "frame_rate": { "numerator": 30, "denominator": 1 },
            "canvas": { "width": 640, "height": 360 },
        }),
    )
    .unwrap();
    let inner_track = "aaaaaaa1-0000-4000-8000-000000000000";
    execute(
        &mut session,
        "timeline.sequences.command",
        json!({
            "sequence_id": sequence_id,
            "command": {
                "command_id": "timeline.track.add",
                "arguments": { "track_id": inner_track, "kind": "text" },
            },
        }),
    )
    .unwrap();
    let inner_clip = "aaaaaaa2-0000-4000-8000-000000000000";
    let insert = |text: &str| {
        json!({
            "sequence_id": sequence_id,
            "command": {
                "command_id": "timeline.clip.insert_content",
                "arguments": {
                    "clip_id": inner_clip,
                    "track_id": inner_track,
                    "timeline_start": { "numerator": 0, "denominator": 1 },
                    "timeline_duration": { "numerator": 4, "denominator": 1 },
                    "content": {
                        "type": "text",
                        "text": text,
                        "formatting": crate::TextFormatting::DEFAULT,
                    },
                    "settings": serde_json::to_value(crate::ClipSettings::Visual(
                        crate::VisualSettings::default()
                    ))
                    .expect("the settings encode"),
                },
            },
        })
    };
    execute(&mut session, "timeline.sequences.command", insert("One")).unwrap();
    execute(
        &mut session,
        "timeline.clip.insert_content",
        json!({
            "clip_id": clip_id(9),
            "track_id": TRACK_A,
            "timeline_start": { "numerator": 0, "denominator": 1 },
            "timeline_duration": { "numerator": 4, "denominator": 1 },
            "content": { "type": "compound", "sequence": sequence_id },
            "settings": serde_json::to_value(crate::ClipSettings::Visual(
                crate::VisualSettings::default()
            ))
            .expect("the settings encode"),
        }),
    )
    .unwrap();

    let before = RenderPlan::of(&session.project).expect("planned");
    // The root compound clip exists and is live, so its frames are planned.
    assert!(
        before.clips.iter().any(|clip| clip.clip_id == clip_id(9)),
        "the compound clip is in the plan"
    );

    // Retype the title INSIDE the sequence: nothing on the root timeline changes.
    execute(
        &mut session,
        "timeline.sequences.command",
        json!({
            "sequence_id": sequence_id,
            "command": {
                "command_id": "timeline.clip.delete",
                "arguments": { "clip_id": inner_clip },
            },
        }),
    )
    .unwrap();
    execute(&mut session, "timeline.sequences.command", insert("Two")).unwrap();

    let after = RenderPlan::of(&session.project).expect("planned");
    let touched = frames_touched_by(&after, &clip_id(9));
    let dirty = after.dirty_frames(&before);
    assert!(
        !touched.is_empty(),
        "the compound clip still covers frames after the edit"
    );
    assert_eq!(
        dirty, touched,
        "an edit inside the sequence must dirty every frame the compound clip covers"
    );
    assert_eq!(dirty.len(), 120, "four seconds at 30 fps is 120 frames");
}
