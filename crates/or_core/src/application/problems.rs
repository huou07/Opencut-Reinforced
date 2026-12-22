//! Read-only timeline diagnostics: `timeline.problems` and `project.validate`.
//!
//! The checks answer "what is wrong with this project before export" without
//! changing it. They separate a real defect from a note:
//!
//! * `error`   — a missing media reference, or two clips on the SAME track
//!               overlapping (the timeline rejects that by construction, so it
//!               only shows up in a damaged document).
//! * `warning` — a clip whose visual is drawn outside the sequence canvas.
//! * `info`    — a gap between clips, a cross-track overlap (layering is the
//!               point of multiple tracks), and transitions. These are never
//!               defects.
//!
//! Intentional cross-track overlap, layered compositing and valid transitions
//! must not be reported as errors.

use super::types::{ProjectValidateResult, TimelineProblem, TimelineProblems};
use crate::{
    ClipId, ClipSettings, MediaId, ProjectDocument, RationalTime, TimeRange, TimelineClip,
    TimelineClipState, TrackId, TrackKind, VisualSettings,
};

fn kind_name(kind: TrackKind) -> &'static str {
    match kind {
        TrackKind::Video => "video",
        TrackKind::Audio => "audio",
        TrackKind::Text => "text",
        TrackKind::Caption => "caption",
    }
}

/// Whether a clip's media reference is still present in the project library.
fn media_present(project: &ProjectDocument, clip: &TimelineClip) -> bool {
    let Some(media_id) = clip.media_id() else {
        return true;
    };
    project
        .media_items()
        .iter()
        .any(|item| item.id() == media_id)
}

fn clip_visual(clip: &TimelineClip) -> Option<&VisualSettings> {
    match clip.settings() {
        ClipSettings::Visual(visual) => Some(visual),
        ClipSettings::Audio(_) => None,
    }
}

fn clip_end(clip: &TimelineClip) -> Option<RationalTime> {
    clip.timeline_start()
        .checked_add(clip.timeline_duration())
        .ok()
}

fn clip_outside_canvas(project: &ProjectDocument, clip: &TimelineClip) -> bool {
    let (Some(visual), Some(_canvas)) = (clip_visual(clip), project.timeline().sequence_canvas())
    else {
        return false;
    };
    let transform = visual.transform;
    if transform.scale_x_milli == 0 || transform.scale_y_milli == 0 {
        return false;
    }
    // The transform position is a fraction of the canvas in milli-canvas: 0 is
    // the left/top edge, 1000 the right/bottom; a translate past one full canvas
    // puts the visual off the picture.
    let x = f64::from(transform.x_milli_canvas) / 1000.0;
    let y = f64::from(transform.y_milli_canvas) / 1000.0;
    x < -0.5 || y < -0.5 || x > 1.5 || y > 1.5
}

fn problem(level: &str, code: &str, message: String) -> TimelineProblem {
    TimelineProblem {
        level: level.to_owned(),
        code: code.to_owned(),
        track_id: None,
        clip_id: None,
        at: None,
        range: None,
        message,
    }
}

fn zero_range() -> TimeRange {
    TimeRange::new(RationalTime::ZERO, RationalTime::ZERO).expect("a zero-length range is valid")
}

/// Builds `timeline.problems` for the project's timeline.
pub(crate) fn timeline_problems(project: &ProjectDocument) -> TimelineProblems {
    let mut problems = TimelineProblems {
        errors: Vec::new(),
        warnings: Vec::new(),
        info: Vec::new(),
    };

    for track in project.timeline().tracks() {
        let clips = track.clips();
        // Same-track overlap: should not exist, but a damaged document may.
        for pair in clips.windows(2) {
            let (left, right) = (&pair[0], &pair[1]);
            if let Some(left_end) = clip_end(left)
                && left_end > right.timeline_start()
            {
                let mut entry = problem(
                    "error",
                    "CLIP_OVERLAP",
                    format!(
                        "clips {} and {} overlap on the same {} track",
                        left.id(),
                        right.id(),
                        kind_name(track.kind())
                    ),
                );
                entry.track_id = Some(track.id());
                entry.clip_id = Some(right.id());
                entry.at = Some(right.timeline_start());
                problems.errors.push(entry);
            }
        }
        // Gaps between clips, and clip-level checks.
        let mut cursor: Option<RationalTime> = None;
        for clip in clips {
            let start = clip.timeline_start();
            if let Some(previous_end) = cursor
                && previous_end < start
                && let Ok(gap) = start.checked_sub(previous_end)
            {
                let mut entry = problem(
                    "info",
                    "GAP",
                    format!(
                        "gap of {}/{} s before clip {} on the {} track",
                        gap.numerator(),
                        gap.denominator(),
                        clip.id(),
                        kind_name(track.kind())
                    ),
                );
                entry.track_id = Some(track.id());
                entry.clip_id = Some(clip.id());
                entry.at = Some(previous_end);
                entry.range =
                    Some(TimeRange::new(previous_end, gap).unwrap_or_else(|_| zero_range()));
                problems.info.push(entry);
            }
            if !media_present(project, clip) {
                let mut entry = problem(
                    "error",
                    "MISSING_MEDIA",
                    format!(
                        "clip {} references a media item that is not in the project library",
                        clip.id()
                    ),
                );
                entry.track_id = Some(track.id());
                entry.clip_id = Some(clip.id());
                entry.at = Some(start);
                problems.errors.push(entry);
            }
            if clip_outside_canvas(project, clip) {
                let mut entry = problem(
                    "warning",
                    "CLIP_OUTSIDE_CANVAS",
                    format!("clip {} is placed outside the sequence canvas", clip.id()),
                );
                entry.track_id = Some(track.id());
                entry.clip_id = Some(clip.id());
                entry.at = Some(start);
                problems.warnings.push(entry);
            }
            cursor = clip_end(clip);
        }
    }

    // Cross-track overlap is INFO ONLY: multiple tracks are for layering.
    let video_tracks: Vec<_> = project
        .timeline()
        .tracks()
        .iter()
        .filter(|track| matches!(track.kind(), TrackKind::Video))
        .collect();
    for (index, left_track) in video_tracks.iter().enumerate() {
        for right_track in video_tracks.iter().skip(index + 1) {
            for left in left_track.clips() {
                for right in right_track.clips() {
                    let (Some(left_end), Some(right_end)) = (clip_end(left), clip_end(right))
                    else {
                        continue;
                    };
                    if left.timeline_start() < right_end && right.timeline_start() < left_end {
                        let mut entry = problem(
                            "info",
                            "CROSS_TRACK_OVERLAP",
                            format!(
                                "clip {} (track {}) overlaps clip {} (track {})",
                                left.id(),
                                left_track.id(),
                                right.id(),
                                right_track.id()
                            ),
                        );
                        entry.track_id = Some(right_track.id());
                        entry.clip_id = Some(right.id());
                        entry.at = Some(right.timeline_start());
                        problems.info.push(entry);
                    }
                }
            }
        }
    }

    // Transitions are valid by construction: note them as info, never defects.
    for track in project.timeline().tracks() {
        for clip in track.clips() {
            if let Some(visual) = clip_visual(clip) {
                if visual.transition_in.is_some() {
                    let mut entry = problem(
                        "info",
                        "TRANSITION_IN",
                        format!("clip {} has an entrance transition", clip.id()),
                    );
                    entry.track_id = Some(track.id());
                    entry.clip_id = Some(clip.id());
                    entry.at = Some(clip.timeline_start());
                    problems.info.push(entry);
                }
                if visual.transition_out.is_some() {
                    let mut entry = problem(
                        "info",
                        "TRANSITION_OUT",
                        format!("clip {} has an exit transition", clip.id()),
                    );
                    entry.track_id = Some(track.id());
                    entry.clip_id = Some(clip.id());
                    entry.at = Some(clip.timeline_start());
                    problems.info.push(entry);
                }
            }
        }
    }

    problems
}

/// Builds `project.validate`: problems plus overall readiness fields.
pub(crate) fn project_validate(project: &ProjectDocument) -> ProjectValidateResult {
    let problems = timeline_problems(project);
    let mut missing_media: Vec<MediaId> = Vec::new();
    for problem in &problems.errors {
        if problem.code != "MISSING_MEDIA" {
            continue;
        }
        let Some(clip_id) = problem.clip_id else {
            continue;
        };
        for track in project.timeline().tracks() {
            for clip in track.clips() {
                if clip.id() == clip_id
                    && let Some(media_id) = clip.media_id()
                    && !missing_media.contains(&media_id)
                {
                    missing_media.push(media_id);
                }
            }
        }
    }
    let duration = project
        .timeline()
        .tracks()
        .iter()
        .flat_map(|track| track.clips().iter())
        .filter_map(clip_end)
        .max();
    let canvas = project.timeline().sequence_canvas();
    ProjectValidateResult {
        ok: problems.errors.is_empty(),
        errors: problems.errors,
        warnings: problems.warnings,
        info: problems.info,
        duration,
        canvas_width: canvas.map(|canvas| canvas.width()),
        canvas_height: canvas.map(|canvas| canvas.height()),
        frame_rate: project.timeline().sequence_frame_rate(),
        missing_media,
    }
}

/// The `timeline.clip` view: find one clip across all tracks.
pub(crate) fn timeline_clip(
    project: &ProjectDocument,
    clip_id: ClipId,
) -> Option<(TrackId, TimelineClipState)> {
    project.timeline().tracks().iter().find_map(|track| {
        track
            .clips()
            .iter()
            .find(|clip| clip.id() == clip_id)
            .map(|clip| (track.id(), TimelineClipState::from(clip)))
    })
}
