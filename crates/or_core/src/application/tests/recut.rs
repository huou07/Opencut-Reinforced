// What every re-cut edit does to a clip's keyframes, transitions and fades.
//
// These tests exist because the first form of every duration-changing edit
// copied the clip's settings verbatim onto the piece it produced. That was wrong
// twice over. It made a legal edit fail: once the piece was shorter than the
// clip's last keyframe *or* a transition *or* an audio fade, validation refused
// the whole command with `INVALID_ARGUMENTS`, so an animated clip could not be
// split, trimmed shorter than its final keyframe, sped up, or shortened as a
// title. And when it did pass, it replayed the original animation from the top
// on a piece that does not start at the clip's first frame, so a split made two
// copies of the same entrance instead of one continuous curve.
//
// The rule these pin: a keyframe, transition and fade are measured from the clip
// start, so a piece keeps the part of them its own span owns, the settings are
// rebased onto the piece, and a legal edit is never refused because of them.

use super::super::*;
use super::support::*;
use super::*;
use crate::RationalRate;
use serde_json::json;
use std::str::FromStr;

/// The clips on `track_id`, oldest first.
fn clips_on(session: &ProjectSession, track_id: &str) -> Vec<TimelineClip> {
    let tracks = session.project().timeline().tracks();
    let index = tracks
        .iter()
        .position(|track| track.id().to_string() == track_id)
        .expect("track exists");
    tracks[index].clips().to_vec()
}

fn visual_settings(clip: &TimelineClip) -> VisualSettings {
    let ClipSettings::Visual(visual) = clip.settings() else {
        panic!("a video clip carries visual settings");
    };
    visual.clone()
}

fn audio_settings(clip: &TimelineClip) -> AudioSettings {
    let ClipSettings::Audio(audio) = clip.settings() else {
        panic!("an audio clip carries audio settings");
    };
    audio.clone()
}

/// The opacity keyframe times of one clip, in seconds from its own start.
fn opacity_times(clip: &TimelineClip) -> Vec<RationalTime> {
    visual_settings(clip)
        .animation
        .opacity_basis_points
        .keyframes
        .iter()
        .map(|keyframe| keyframe.at)
        .collect()
}

fn opacity_values(clip: &TimelineClip) -> Vec<i32> {
    visual_settings(clip)
        .animation
        .opacity_basis_points
        .keyframes
        .iter()
        .map(|keyframe| keyframe.value)
        .collect()
}

fn time(seconds: i64) -> RationalTime {
    RationalTime::new(seconds, 1).unwrap()
}

/// The clip on the first track, which every test below works on.
fn only_clip(session: &ProjectSession) -> TimelineClip {
    let mut clips = clips_on(session, TRACK_A);
    assert_eq!(clips.len(), 1, "the fixture holds exactly one clip");
    clips.remove(0)
}

/// Applies a complete visual-settings payload through the production command,
/// which is the same command the inspector and `set-clip-visual` send.
fn set_visual(session: &mut ProjectSession, clip_id: &str, visual: VisualSettings) {
    // Find the clip by id rather than assuming it is the first one: a fixture
    // with several clips on one track addresses them the same way the app does.
    let clip = session
        .project()
        .timeline()
        .tracks()
        .iter()
        .flat_map(|track| track.clips())
        .find(|clip| clip.id().to_string() == clip_id)
        .cloned()
        .expect("the clip exists on some track");
    session
        .execute_command(CommandEnvelope::update_timeline_clip(
            session.project_id(),
            session.project_instance_id(),
            session.project_revision(),
            ClipId::from_str(clip_id).unwrap(),
            clip.timeline_duration(),
            clip.content().clone(),
            ClipSettings::Visual(visual),
        ))
        .expect("the clip takes the requested visual settings");
}

/// A four-second clip at 1x on one video track, with an opacity ramp from
/// transparent to opaque: 0 at 0 s, 5000 at 2 s, 10000 at 4 s.
fn animated_clip(name: &str) -> ProjectSession {
    let mut session = session_with_state(name, 0);
    seed_media_and_track(&mut session, MEDIA_A, TRACK_A);
    insert_clip_at(&mut session, CLIP_A, TRACK_A, MEDIA_A, (0, 1), (4, 1));
    let mut visual = VisualSettings::default();
    visual.animation.opacity_basis_points.keyframes =
        vec![keyframe(0, 0), keyframe(2, 5_000), keyframe(4, 10_000)];
    set_visual(&mut session, CLIP_A, visual);
    session
}

fn keyframe(at: i64, value: i32) -> Keyframe {
    Keyframe {
        at: time(at),
        value,
        easing: KeyframeEasing::Linear,
    }
}

fn split_at(session: &mut ProjectSession, at: (i64, u32)) -> (TimelineClip, TimelineClip) {
    execute(
        session,
        "timeline.clip.split",
        json!({
            "clip_id": CLIP_A,
            "new_clip_id": CLIP_B,
            "timeline_time": rational_json(at.0, at.1),
        }),
    )
    .expect("a split at a legal interior point is accepted");
    let clips = clips_on(session, TRACK_A);
    assert_eq!(clips.len(), 2, "the split produced two clips");
    (clips[0].clone(), clips[1].clone())
}

fn trim_end(session: &mut ProjectSession, clip_id: &str, to: (i64, u32)) {
    execute(
        session,
        "timeline.clip.trim",
        json!({
            "clip_id": clip_id,
            "edge": "end",
            "timeline_time": rational_json(to.0, to.1),
        }),
    )
    .expect("trimming a clip on this edge is a legal edit");
}

fn trim_start(session: &mut ProjectSession, clip_id: &str, to: (i64, u32)) {
    execute(
        session,
        "timeline.clip.trim",
        json!({
            "clip_id": clip_id,
            "edge": "start",
            "timeline_time": rational_json(to.0, to.1),
        }),
    )
    .expect("trimming a clip on this edge is a legal edit");
}

#[test]
fn a_split_rebases_the_animation_onto_each_half_instead_of_copying_it() {
    let mut session = animated_clip("recut-split-animation");

    let (left, right) = split_at(&mut session, (1, 1));

    assert_eq!(left.timeline_duration(), time(1));
    assert_eq!(right.timeline_duration(), time(3));
    // The left half owns the clip's first frame, so it starts on the curve's
    // first value and keeps the point the cut landed on.
    assert_eq!(opacity_times(&left), vec![time(0), time(1)]);
    // The original curve at 1 s is halfway from 0 to 5000; the left half ends
    // there rather than jumping straight to some whole-clip value.
    assert_eq!(opacity_values(&left), vec![0, 2_500]);
    assert!(
        left.settings()
            .is_valid_for(TrackKind::Video, left.timeline_duration())
    );

    // The right half does NOT replay the entrance: its first frame carries the
    // value the original clip showed at 1 s, and the original points that fall
    // inside it move onto its own clock.
    assert_eq!(
        opacity_times(&right),
        vec![time(0), time(1), time(3)],
        "the cut point is pinned and the original 2 s and 4 s points move to 1 s and 3 s"
    );
    assert_eq!(opacity_values(&right), vec![2_500, 5_000, 10_000]);
}

#[test]
fn a_split_keeps_the_transitions_and_fades_each_half_still_owns() {
    let mut session = session_with_state("recut-split-edges", 0);
    seed_media_and_track(&mut session, MEDIA_A, TRACK_A);
    insert_clip_at(&mut session, CLIP_A, TRACK_A, MEDIA_A, (0, 1), (4, 1));
    let visual = VisualSettings {
        transition_in: Some(TransitionReference {
            kind: TransitionKind::CrossDissolve,
            duration: RationalTime::new(1, 2).unwrap(),
            easing: crate::TransitionEasing::Linear,
        }),
        transition_out: Some(TransitionReference {
            kind: TransitionKind::FadeThroughBlack,
            duration: RationalTime::new(1, 2).unwrap(),
            easing: crate::TransitionEasing::Linear,
        }),
        audio: AudioSettings {
            fade_in: RationalTime::new(1, 2).unwrap(),
            fade_out: RationalTime::new(1, 2).unwrap(),
            ..AudioSettings::DEFAULT
        },
        ..VisualSettings::default()
    };
    set_visual(&mut session, CLIP_A, visual);

    let (left, right) = split_at(&mut session, (2, 1));

    let left = visual_settings(&left);
    let right = visual_settings(&right);
    assert!(
        left.transition_in.is_some(),
        "the left half keeps the entrance"
    );
    assert!(
        left.transition_out.is_none(),
        "the exit now belongs to the right half, not to both"
    );
    assert!(right.transition_in.is_none(), "only one clip can fade in");
    assert!(
        right.transition_out.is_some(),
        "the right half keeps the exit"
    );
    assert_eq!(left.audio.fade_in, RationalTime::new(1, 2).unwrap());
    assert_eq!(left.audio.fade_out, RationalTime::ZERO);
    assert_eq!(right.audio.fade_in, RationalTime::ZERO);
    assert_eq!(right.audio.fade_out, RationalTime::new(1, 2).unwrap());
}

#[test]
fn a_split_near_the_edge_shrinks_a_transition_that_no_longer_fits() {
    let mut session = session_with_state("recut-split-short", 0);
    seed_media_and_track(&mut session, MEDIA_A, TRACK_A);
    insert_clip_at(&mut session, CLIP_A, TRACK_A, MEDIA_A, (0, 1), (4, 1));
    let visual = VisualSettings {
        transition_in: Some(TransitionReference {
            kind: TransitionKind::Wipe,
            duration: time(1),
            easing: crate::TransitionEasing::Linear,
        }),
        ..VisualSettings::default()
    };
    set_visual(&mut session, CLIP_A, visual);

    // A half-second left half cannot hold a one-second transition. Before this
    // rule the split was refused outright; a product that cannot split a clip
    // because of a transition nobody asked about is the deficit AC2 named.
    let (left, _) = split_at(&mut session, (1, 2));

    let transition = visual_settings(&left)
        .transition_in
        .expect("the left half keeps a transition");
    assert_eq!(
        transition.duration,
        RationalTime::new(1, 2).unwrap(),
        "the transition is shortened to the half that holds it"
    );
}

#[test]
fn trimming_an_animated_clip_shorter_than_its_last_keyframe_is_accepted() {
    let mut session = animated_clip("recut-trim-keyframes");

    // The keyframe at 4 s is past the new end; the edit must still happen.
    trim_end(&mut session, CLIP_A, (1, 1));

    let clip = only_clip(&session);
    assert_eq!(clip.timeline_duration(), time(1));
    assert_eq!(
        opacity_times(&clip),
        vec![time(0), time(1)],
        "the tail keyframe is dropped and the new end is pinned on the curve"
    );
    assert_eq!(opacity_values(&clip), vec![0, 2_500]);
}

#[test]
fn trimming_the_head_of_an_animated_clip_keeps_the_motion_on_its_picture() {
    let mut session = animated_clip("recut-trim-head");

    trim_start(&mut session, CLIP_A, (1, 1));

    let clip = only_clip(&session);
    assert_eq!(
        clip.source_range().map(|range| range.start()),
        Some(time(1)),
        "R4: the trim only moves the source window"
    );
    // The clip now starts on the frame that used to be at 1 s. Its own frame
    // zero must show what the original showed there, so a head trim does not
    // replay the animation that already played.
    assert_eq!(opacity_values(&clip)[0], 2_500);
    assert_eq!(opacity_times(&clip)[0], RationalTime::ZERO);
    assert!(
        clip.settings()
            .is_valid_for(TrackKind::Video, clip.timeline_duration())
    );
}

#[test]
fn shortening_an_audio_clip_past_its_fades_is_accepted() {
    let mut session = session_with_state("recut-audio-fades", 0);
    session
        .execute_command(media_add(
            audio_media_item(MEDIA_B, "file:///missing/offline.wav"),
            0,
        ))
        .unwrap();
    add_track(&mut session, TRACK_B, "audio").unwrap();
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
    let clip = clips_on(&session, TRACK_B).remove(0);
    session
        .execute_command(CommandEnvelope::update_timeline_clip(
            session.project_id(),
            session.project_instance_id(),
            session.project_revision(),
            ClipId::from_str(CLIP_B).unwrap(),
            clip.timeline_duration(),
            clip.content().clone(),
            ClipSettings::Audio(AudioSettings {
                fade_in: time(1),
                fade_out: time(1),
                ..AudioSettings::DEFAULT
            }),
        ))
        .unwrap();

    trim_end(&mut session, CLIP_B, (1, 2));

    let audio = audio_settings(&clips_on(&session, TRACK_B).remove(0));
    assert_eq!(audio.fade_out, RationalTime::new(1, 2).unwrap());
    assert_eq!(
        audio.fade_in,
        RationalTime::new(1, 2).unwrap(),
        "the fade in is shortened to the clip rather than dropped, so the sound still comes up from silence over the frames it has"
    );
}

#[test]
fn a_speed_change_that_shortens_an_animated_clip_is_accepted() {
    let mut session = animated_clip("recut-speed");
    let before = only_clip(&session);

    // Four seconds of source shown in two seconds of timeline at 2x. The clip's
    // own settings are what the app resends for a speed change; the keyframe at
    // 4 s no longer fits the shorter clip, and the curve must be re-read over
    // the span the clip actually has.
    session
        .execute_command(CommandEnvelope::update_timeline_clip(
            session.project_id(),
            session.project_instance_id(),
            session.project_revision(),
            ClipId::from_str(CLIP_A).unwrap(),
            time(2),
            ClipContent::Media {
                media_id: MediaId::from_str(MEDIA_A).unwrap(),
                source_range: TimeRange::new(RationalTime::ZERO, RationalTime::new(4, 1).unwrap())
                    .unwrap(),
                playback_rate: RationalRate::new(2, 1).unwrap(),
                reversed: false,
                frozen: false,
            },
            before.settings().clone(),
        ))
        .expect("a speed change is a legal edit even when it shortens an animated clip");

    let clip = only_clip(&session);
    assert_eq!(clip.timeline_duration(), time(2));
    assert_eq!(
        opacity_times(&clip),
        vec![time(0), time(2)],
        "the curve is re-read over the two seconds the clip now lasts"
    );
    assert_eq!(opacity_values(&clip), vec![0, 5_000]);
}

#[test]
fn the_duration_field_of_a_title_follows_the_same_rule() {
    let mut session = session_with_state("recut-title", 0);
    // A Text track is schema 2; the schema-1 helper would be refused, which is
    // its own (correct) rule.
    session
        .execute_command(CommandEnvelope::add_timeline_track(
            session.project_id(),
            session.project_instance_id(),
            session.project_revision(),
            TrackId::from_str(TRACK_B).unwrap(),
            TrackKind::Text,
        ))
        .unwrap();
    let content = ClipContent::Text {
        text: "Hello".to_owned(),
        formatting: TextFormatting::default(),
    };
    session
        .execute_command(CommandEnvelope::insert_timeline_clip_content(
            session.project_id(),
            session.project_instance_id(),
            session.project_revision(),
            ClipId::from_str(CLIP_C).unwrap(),
            TrackId::from_str(TRACK_B).unwrap(),
            RationalTime::ZERO,
            time(4),
            content.clone(),
            ClipSettings::Visual(VisualSettings::default()),
        ))
        .unwrap();
    let mut visual = VisualSettings::default();
    visual.animation.opacity_basis_points.keyframes = vec![keyframe(3, 0)];
    let title = clips_on(&session, TRACK_B).remove(0);
    session
        .execute_command(CommandEnvelope::update_timeline_clip(
            session.project_id(),
            session.project_instance_id(),
            session.project_revision(),
            ClipId::from_str(CLIP_C).unwrap(),
            title.timeline_duration(),
            title.content().clone(),
            ClipSettings::Visual(visual),
        ))
        .unwrap();

    // The inspector's duration field and `set-text --duration` both resend the
    // clip's own settings with a new duration; that must not be refused because
    // the old keyframe sits past the new end.
    let title = clips_on(&session, TRACK_B).remove(0);
    session
        .execute_command(CommandEnvelope::update_timeline_clip(
            session.project_id(),
            session.project_instance_id(),
            session.project_revision(),
            ClipId::from_str(CLIP_C).unwrap(),
            time(1),
            content,
            title.settings().clone(),
        ))
        .expect("shortening a title is a legal edit");

    let title = clips_on(&session, TRACK_B).remove(0);
    assert_eq!(title.timeline_duration(), time(1));
    assert!(
        title
            .settings()
            .is_valid_for(TrackKind::Text, title.timeline_duration()),
        "the settled settings are inside the new bounds"
    );
}

#[test]
fn a_ducked_music_clip_does_not_replay_its_fade_on_every_segment() {
    let mut session = session_with_state("recut-duck", 0);
    session
        .execute_command(media_add(
            audio_media_item(MEDIA_B, "file:///missing/music.wav"),
            0,
        ))
        .unwrap();
    seed_media_and_track(&mut session, MEDIA_A, TRACK_A);
    add_track(&mut session, TRACK_B, "audio").unwrap();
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
    let music = clips_on(&session, TRACK_B).remove(0);
    session
        .execute_command(CommandEnvelope::update_timeline_clip(
            session.project_id(),
            session.project_instance_id(),
            session.project_revision(),
            ClipId::from_str(CLIP_B).unwrap(),
            music.timeline_duration(),
            music.content().clone(),
            ClipSettings::Audio(AudioSettings {
                fade_in: time(1),
                fade_out: time(1),
                ..AudioSettings::DEFAULT
            }),
        ))
        .unwrap();
    // A voice clip covering 1 s..2 s divides the music into three pieces.
    insert_clip_at(&mut session, CLIP_A, TRACK_A, MEDIA_A, (1, 1), (1, 1));
    let revision_before = session.project_revision();

    execute(
        &mut session,
        "timeline.clip.duck",
        json!({
            "track_id": TRACK_B,
            "clip_id": CLIP_B,
            "voice_track_id": TRACK_A,
            "duck_millidecibels": -12_000,
        }),
    )
    .unwrap();

    let pieces = clips_on(&session, TRACK_B);
    assert_eq!(pieces.len(), 3, "the music is cut at both voice boundaries");
    let audios: Vec<AudioSettings> = pieces.iter().map(audio_settings).collect();
    assert_eq!(
        audios[0].fade_in,
        time(1),
        "the first piece keeps the clip's real fade in"
    );
    assert_eq!(audios[0].fade_out, RationalTime::ZERO, "and owns no exit");
    assert_eq!(audios[2].fade_out, time(1));
    assert_eq!(
        audios[2].fade_in,
        RationalTime::ZERO,
        "only the first piece fades in; a copy on every piece made the music dip at each cut"
    );
    assert_eq!(
        session.project_revision().value(),
        revision_before.value() + 1,
        "ducking is one revision however many pieces it makes"
    );
    assert_eq!(
        audios[1].fade_in,
        RationalTime::ZERO,
        "the middle piece starts level: the cut it begins on is this command's own"
    );
}

#[test]
fn a_keyframe_past_the_new_end_is_still_refused_when_the_caller_sends_it() {
    // The reconcile rule applies to a timing edit that resends the clip's own
    // settings. A caller that sends a settings payload with an out-of-range
    // keyframe is still making an invalid request, and R5's bound still holds.
    let mut session = session_with_state("recut-refuse", 0);
    seed_media_and_track(&mut session, MEDIA_A, TRACK_A);
    insert_clip_at(&mut session, CLIP_A, TRACK_A, MEDIA_A, (0, 1), (4, 1));
    let mut visual = VisualSettings::default();
    visual.animation.opacity_basis_points.keyframes = vec![keyframe(3, 0)];
    let error = session
        .execute_command(CommandEnvelope::update_timeline_clip(
            session.project_id(),
            session.project_instance_id(),
            session.project_revision(),
            ClipId::from_str(CLIP_A).unwrap(),
            time(1),
            ClipContent::Media {
                media_id: MediaId::from_str(MEDIA_A).unwrap(),
                source_range: TimeRange::new(RationalTime::ZERO, time(1)).unwrap(),
                playback_rate: RationalRate::ONE,
                reversed: false,
                frozen: false,
            },
            ClipSettings::Visual(visual),
        ))
        .unwrap_err();
    assert_eq!(error.code, OperationErrorCode::InvalidArguments);
    assert_eq!(
        only_clip(&session).timeline_duration(),
        time(4),
        "a rejected command leaves the project untouched"
    );
}

// The five tests below make the claim a user actually cares about, which the
// settings-shape assertions above cannot: **a timeline edit does not change the
// picture.** They sample the transform and opacity exactly the way the preview
// and the export do (`ClipAnimation::sample`, offset from the clip's own start)
// and compare the composition before and after the edit at every instant both
// clips cover. A rebase that kept the right keyframe count but read the curve at
// the wrong offset would pass every test above and fail here.

/// The transform and opacity a clip paints at `elapsed` seconds into itself.
fn picture_at(clip: &TimelineClip, elapsed: RationalTime) -> (Transform, Opacity) {
    let ClipSettings::Visual(visual) = clip.settings() else {
        panic!("a video clip carries visual settings");
    };
    visual
        .animation
        .sample(visual.transform, visual.opacity, elapsed)
}

/// The picture `clip` paints at timeline instant `at`, or `None` when the clip
/// does not cover that instant (R3: a clip covers `start .. start + duration`).
fn picture_on_timeline(clip: &TimelineClip, at: RationalTime) -> Option<(Transform, Opacity)> {
    let end = clip
        .timeline_start()
        .checked_add(clip.timeline_duration())
        .ok()?;
    if at < clip.timeline_start() || at >= end {
        return None;
    }
    let elapsed = at.checked_sub(clip.timeline_start()).ok()?;
    Some(picture_at(clip, elapsed))
}

/// Every half-second instant in `from .. to`, excluding the end: a clip covers
/// `start .. start + duration` (R3), so the closing instant is the next clip's.
fn instants(from: i64, to: i64) -> Vec<RationalTime> {
    (from * 2..to * 2)
        .map(|half| RationalTime::new(half, 2).unwrap())
        .collect()
}

#[test]
fn a_split_does_not_change_the_picture_at_any_instant() {
    let mut session = animated_clip("recut-picture-split");
    let before = only_clip(&session);
    let (left, right) = split_at(&mut session, (2, 1));
    let halves = [left, right];

    for at in instants(0, 4) {
        // Exactly one half covers each instant, and it must paint what the
        // original painted there; two copies of the entrance would make the
        // second half start transparent again and flash at the cut.
        let expected = picture_on_timeline(&before, at).expect("the original covers it");
        let covering: Vec<(Transform, Opacity)> = halves
            .iter()
            .filter_map(|clip| picture_on_timeline(clip, at))
            .collect();
        assert_eq!(
            covering.len(),
            1,
            "exactly one half covers {at:?}, got {}",
            covering.len()
        );
        assert_eq!(covering[0], expected, "the picture changed at {at:?}");
    }
    assert_eq!(
        picture_on_timeline(&halves[1], time(4)),
        None,
        "the right half ends where the original ended"
    );
}

#[test]
fn a_head_trim_does_not_change_the_picture_it_keeps() {
    // R6 in the effects spec: a keyframe is an offset from the clip start, so
    // trimming the head keeps the motion attached to the picture it animates.
    // The trimmed clip must paint, at every surviving instant, what the original
    // painted at that same instant on the timeline.
    let mut session = animated_clip("recut-picture-head");
    let before = only_clip(&session);
    trim_start(&mut session, CLIP_A, (1, 1));
    let after = only_clip(&session);
    assert_eq!(after.timeline_start(), time(1));
    assert_eq!(after.timeline_duration(), time(3));

    for at in instants(1, 4) {
        let expected = picture_on_timeline(&before, at).expect("the original covers it");
        let actual = picture_on_timeline(&after, at).expect("the trimmed clip covers it");
        assert_eq!(actual, expected, "the picture changed at {at:?}");
    }
}

#[test]
fn a_tail_trim_does_not_change_the_picture_it_keeps() {
    let mut session = animated_clip("recut-picture-tail");
    let before = only_clip(&session);
    trim_end(&mut session, CLIP_A, (3, 1));
    let after = only_clip(&session);

    for at in instants(0, 3) {
        let expected = picture_on_timeline(&before, at).expect("the original covers it");
        let actual = picture_on_timeline(&after, at).expect("the shortened clip covers it");
        assert_eq!(actual, expected, "the picture changed at {at:?}");
    }
    assert_eq!(
        picture_on_timeline(&after, time(3)),
        None,
        "the shortened clip ends on its new half-open bound"
    );
}

#[test]
fn a_speed_change_rereads_the_curve_over_the_span_the_clip_now_has() {
    // A 2x speed change shows the same four seconds of source in two seconds of
    // timeline. A keyframe is measured from the clip start, so the shortened clip
    // keeps the part of the curve its span still owns: the picture at every
    // surviving instant is exactly what it painted there before. The alternative
    // — rescaling the curve to fill the new span — would repaint the whole clip
    // as a side effect of a speed change, which is not what the control says.
    let mut session = animated_clip("recut-picture-rate");
    let before = only_clip(&session);
    assert_eq!(
        picture_at(&before, time(1)).1.basis_points,
        2_500,
        "the fixture ramps 0 to 10 000 over four seconds"
    );

    session
        .execute_command(CommandEnvelope::update_timeline_clip(
            session.project_id(),
            session.project_instance_id(),
            session.project_revision(),
            ClipId::from_str(CLIP_A).unwrap(),
            time(2),
            ClipContent::Media {
                media_id: MediaId::from_str(MEDIA_A).unwrap(),
                source_range: TimeRange::new(RationalTime::ZERO, time(4)).unwrap(),
                playback_rate: RationalRate::new(2, 1).unwrap(),
                reversed: false,
                frozen: false,
            },
            before.settings().clone(),
        ))
        .expect("a speed change is a legal edit on an animated clip");
    let after = only_clip(&session);
    assert_eq!(after.timeline_duration(), time(2));

    for at in instants(0, 2) {
        assert_eq!(
            picture_at(&after, at),
            picture_at(&before, at),
            "the picture changed at {at:?} into the clip"
        );
    }
    assert!(
        after
            .settings()
            .is_valid_for(TrackKind::Video, after.timeline_duration()),
        "the shortened clip carries settings that fit its own span"
    );
}

#[test]
fn a_slide_does_not_change_the_picture_of_the_neighbour_it_shortens() {
    // A slide borrows span from one neighbour and gives it to the other. The
    // neighbour that loses time must not flicker: before the recut rule its
    // animation was copied verbatim onto a shorter piece, so the curve it was
    // painting jumped back to the original clip's first value.
    let mut session = session_with_state("recut-picture-slide", 0);
    seed_media_and_track(&mut session, MEDIA_A, TRACK_A);
    // Three adjacent two-second clips. Sliding the middle one a second later
    // lengthens the first to three seconds and shortens the third to one.
    insert_clip_at(&mut session, CLIP_A, TRACK_A, MEDIA_A, (0, 1), (2, 1));
    insert_clip_at(&mut session, CLIP_B, TRACK_A, MEDIA_A, (2, 1), (2, 1));
    insert_clip_at(&mut session, CLIP_C, TRACK_A, MEDIA_A, (4, 1), (2, 1));
    let mut ramp = VisualSettings::default();
    ramp.animation.opacity_basis_points.keyframes = vec![keyframe(0, 0), keyframe(2, 10_000)];
    set_visual(&mut session, CLIP_C, ramp);
    let before = clips_on(&session, TRACK_A);
    assert_eq!(before.len(), 3);
    assert_eq!(before[2].timeline_start(), time(4));

    execute(
        &mut session,
        "timeline.clip.slide",
        json!({ "clip_id": CLIP_B, "delta": rational_json(1, 1) }),
    )
    .expect("a slide that keeps both neighbours legal is accepted");
    let after = clips_on(&session, TRACK_A);
    assert_eq!(
        after.len(),
        3,
        "a slide moves a clip, it does not merge one"
    );
    assert_eq!(after[0].timeline_duration(), time(3));
    assert_eq!(after[2].timeline_start(), time(5));
    assert_eq!(after[2].timeline_duration(), time(1));

    // The third clip lost its first second. The one second it still covers is
    // its original second second, so it must paint what the original painted
    // one second into itself — not restart its ramp from transparent.
    for at in instants(5, 6) {
        let expected = picture_on_timeline(&before[2], at).expect("the original covers it");
        let actual = picture_on_timeline(&after[2], at).expect("the shortened clip covers it");
        assert_eq!(actual, expected, "the shortened picture changed at {at:?}");
    }
    assert_eq!(
        picture_at(&after[2], RationalTime::ZERO).1.basis_points,
        5_000,
        "the surviving piece starts on the value the original painted at one second"
    );
}

/// A keyframe at `at` seconds with the given value and easing.
fn eased_keyframe(at: i64, value: i32, easing: KeyframeEasing) -> Keyframe {
    Keyframe {
        at: time(at),
        value,
        easing,
    }
}

/// The opacity `clip` paints at `at` seconds into itself.
fn opacity_at(clip: &TimelineClip, at: RationalTime) -> i32 {
    i32::from(picture_at(clip, at).1.basis_points)
}

#[test]
fn a_trim_through_an_eased_segment_keeps_the_curve_it_was_painting() {
    let mut session = session_with_state("recut-eased-trim", 0);
    seed_media_and_track(&mut session, MEDIA_A, TRACK_A);
    insert_clip_at(&mut session, CLIP_A, TRACK_A, MEDIA_A, (0, 1), (4, 1));
    let mut visual = VisualSettings::default();
    visual.animation.opacity_basis_points.keyframes = vec![
        eased_keyframe(0, 0, KeyframeEasing::EaseIn),
        eased_keyframe(4, 10_000, KeyframeEasing::Linear),
    ];
    set_visual(&mut session, CLIP_A, visual);

    let before = only_clip(&session);
    trim_start(&mut session, CLIP_A, (2, 1));
    let after = only_clip(&session);

    // Re-anchoring a cubic ease over the second half of its span is a different
    // curve, so the piece has to subdivide the link it cut through: the values it
    // paints must stay within the tolerance the rule states, at every instant.
    for step in 1..8 {
        let elapsed = RationalTime::new(step, 8).unwrap();
        let shown = opacity_at(&before, time(2).checked_add(elapsed).unwrap());
        let kept = opacity_at(&after, elapsed);
        assert!(
            (shown - kept).abs() <= 10,
            "at {step}/8 the trim changed the opacity from {shown} to {kept}"
        );
    }
    let kept = &visual_settings(&after).animation.opacity_basis_points;
    assert!(
        kept.keyframes.len() > 2,
        "a cut through an eased segment needs intermediate points, not one chord"
    );
}

#[test]
fn a_split_through_an_overshooting_easing_is_still_accepted() {
    let mut session = session_with_state("recut-overshoot", 0);
    seed_media_and_track(&mut session, MEDIA_A, TRACK_A);
    insert_clip_at(&mut session, CLIP_A, TRACK_A, MEDIA_A, (0, 1), (4, 1));
    let mut visual = VisualSettings::default();
    visual.animation.opacity_basis_points.keyframes = vec![
        eased_keyframe(0, 0, KeyframeEasing::EaseOutBack),
        eased_keyframe(4, 10_000, KeyframeEasing::Linear),
    ];
    set_visual(&mut session, CLIP_A, visual);

    // EaseOutBack peaks past 10 000 inside its segment. A pin sampled there is
    // outside the range a keyframe may hold, and shipping it would make the clip
    // its own validator rejects — the defect this rule set out to end.
    let (left, right) = split_at(&mut session, (1, 1));
    for clip in [left, right] {
        for keyframe in &visual_settings(&clip)
            .animation
            .opacity_basis_points
            .keyframes
        {
            assert!(
                (0..=10_000).contains(&keyframe.value),
                "a pin left the opacity range: {}",
                keyframe.value
            );
        }
    }
}

#[test]
fn a_full_channel_follows_its_own_rule_instead_of_dropping_its_last_value() {
    let mut session = session_with_state("recut-bounded-channel", 0);
    seed_media_and_track(&mut session, MEDIA_A, TRACK_A);
    insert_clip_at(&mut session, CLIP_A, TRACK_A, MEDIA_A, (0, 1), (64, 1));
    let mut visual = VisualSettings::default();
    visual.animation.opacity_basis_points.keyframes = (0..64)
        .map(|index| {
            let value = i32::try_from(index * 100).unwrap_or(10_000);
            eased_keyframe(index, value.min(10_000), KeyframeEasing::EaseInOut)
        })
        .collect();
    set_visual(&mut session, CLIP_A, visual);

    // The channel is exactly at the bound, and every segment is eased, so a cut
    // through any of them wants interior points it has no room for. The rule is
    // that the piece keeps the value it ends on: dropping the tail would change
    // the last frame the clip paints without saying so.
    let before = only_clip(&session);
    let shown_end = opacity_at(
        &before,
        time(62)
            .checked_add(RationalTime::new(1, 2).unwrap())
            .unwrap(),
    );
    trim_end(&mut session, CLIP_A, (62, 1));
    let after = only_clip(&session);

    let kept = &visual_settings(&after).animation.opacity_basis_points;
    assert!(kept.keyframes.len() <= MAX_KEYFRAMES_PER_CHANNEL);
    let kept_end = opacity_at(&after, time(62));
    assert!(
        (kept_end - shown_end).abs() <= 200,
        "the piece ends on {kept_end} but the clip painted {shown_end} there"
    );
}
