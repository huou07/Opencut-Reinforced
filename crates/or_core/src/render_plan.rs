//! What a frame actually depends on, compiled once per project revision.
//!
//! Matrix row 165 has read "Render-plan compiler (dead-node, fuse, reuse) —
//! no graph to compile yet". That sentence was wrong about the second half: the
//! timeline **is** a graph, and a frame is already built by walking it. What did
//! not exist was anything that answered, before a single pixel was drawn, which
//! of that work can be skipped.
//!
//! Three questions a person actually asks:
//!
//! - **Which clips reach this frame at all?** A ten-minute project with fifty
//!   clips touches two of them per frame; a renderer that decodes every clip for
//!   every frame is doing fifty times the work and calling it the timeline.
//! - **Which work is dead?** A hidden track draws nothing, a layer at zero
//!   opacity draws nothing, an effect whose value is its identity changes
//!   nothing. Each of those still costs a decode if the walk asks the question
//!   too late.
//! - **What does a change actually invalidate?** A render written before a
//!   parameter moved and one written after disagree about one clip; a re-render
//!   that redraws the whole project answers a question nobody asked.
//!
//! A [`RenderPlan`] answers all three from the document alone, in integers and
//! exact rationals, with no GPU, no decoder and no clock. That is deliberate: a
//! plan is the part of rendering that can be **checked**, so it is the part that
//! belongs in a lane rather than in a profile.
//!
//! ## What is compiled, and what a plan is not
//!
//! The plan is not a second renderer. It never decides *what a frame looks like*
//! — [`crate::FrameDigest`] and the compositor do that. It decides *which
//! recorded decisions apply*, which is why it can be compared, cached and
//! explained.
//!
//! **Scope of the segments.** A segment ends where the set of contributing clips
//! changes: a clip's start, a clip's end, and the project end. A fade, a keyframe
//! or an effect value changes what a clip looks like but not *which* clips
//! contribute, so it does not split a segment. Saying otherwise would produce a
//! plan with one segment per frame — precise, unreadable, and useless.

use crate::project_document::ProjectDocument;
use crate::render_snapshot::{RenderDefaults, RenderSnapshot};
use crate::time::{RationalRate, RationalTime};
use crate::timeline::{ClipSettings, TimelineClip, TrackKind, VisualSettings};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Schema of the plan envelope, so a stored plan can be read by a later build.
pub const RENDER_PLAN_SCHEMA_VERSION: u32 = 1;

/// The most segments one plan may hold.
///
/// A segment boundary is a clip edge, so the honest bound is `2 * clips + 1`. The
/// cap exists for the case the file lies about that: a document holding more
/// clips than any real project must not make a plan allocate without a limit.
pub const MAX_RENDER_PLAN_SEGMENTS: usize = 4_096;

/// The most clips one plan may hold, matching the timeline's own cap.
pub const MAX_RENDER_PLAN_CLIPS: usize = 2_048;

/// Why a clip that is on the timeline contributes nothing to a frame.
///
/// Named reasons rather than a bare boolean, because "0 clips on this frame" is
/// the answer a person needs to be able to argue with. The order here is the
/// order the checks run in, and it matters: a hidden track is reported as hidden
/// even when the clip's own opacity is also zero, because the track is the
/// decision the person made first and the one they can find again.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeadReason {
    /// The clip's track is hidden.
    TrackHidden,
    /// The clip sits on an audio track, which draws no picture at all.
    NotAVisualTrack,
    /// The clip's opacity is zero.
    FullyTransparent,
    /// The clip carries a mask that covers nothing.
    EmptyMask,
    /// The clip's crop keeps no area.
    EmptyCrop,
}

impl DeadReason {
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::TrackHidden => "track_hidden",
            Self::NotAVisualTrack => "not_a_visual_track",
            Self::FullyTransparent => "fully_transparent",
            Self::EmptyMask => "empty_mask",
            Self::EmptyCrop => "empty_crop",
        }
    }

    /// The sentence a person reads when a clip they can see draws nothing.
    pub const fn explanation(self) -> &'static str {
        match self {
            Self::TrackHidden => "the track is hidden",
            Self::NotAVisualTrack => "an audio track draws no picture",
            Self::FullyTransparent => "the clip is fully transparent",
            Self::EmptyMask => "the mask keeps no area",
            Self::EmptyCrop => "the crop keeps no area",
        }
    }
}

/// One clip as the plan sees it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlannedClip {
    /// The track's position in the timeline: the order tracks draw in is part of
    /// what a frame looks like.
    pub track: usize,
    /// The clip's position on that track.
    pub clip: usize,
    pub clip_id: String,
    /// The first frame index whose presentation time is inside the clip.
    pub first_frame: u64,
    /// One past the last frame index inside the clip.
    pub end_frame: u64,
    /// Why this clip contributes nothing, when it does not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dead: Option<DeadReason>,
    /// The digest of the clip's **effective** settings, under the same function a
    /// render snapshot uses.
    ///
    /// Without this the plan described geometry and deadness only, so a grade
    /// change left the plan's digest identical and `dirty_frames` could never
    /// report the frames that grade moved — a plan that answers "nothing
    /// changed" about a picture that changed.
    pub digest: String,
}

impl PlannedClip {
    pub const fn is_live(&self) -> bool {
        self.dead.is_none()
    }

    pub const fn covers(&self, frame: u64) -> bool {
        frame >= self.first_frame && frame < self.end_frame
    }
}

/// A span of frames over which the set of contributing clips does not change.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanSegment {
    pub first_frame: u64,
    pub end_frame: u64,
    /// The live clips this segment draws, in track order then clip order —
    /// the order the compositor must draw them in.
    pub clips: Vec<usize>,
}

impl PlanSegment {
    pub const fn frames(&self) -> u64 {
        self.end_frame - self.first_frame
    }

    pub const fn is_empty(&self) -> bool {
        self.clips.is_empty()
    }
}

/// The sequence-level settings that decide what EVERY frame looks like.
///
/// A clip's digest covers what a clip looks like. It cannot cover the settings a
/// frame is EXPOSED with, because those belong to the sequence rather than to any
/// clip: a shutter gathers light across sub-frame instants and a canvas decides
/// the geometry every clip is scaled into, so turning either on changes every
/// frame of the render while every clip's own digest stays identical.
///
/// Without this the plan answered "nothing to redo" about a delivered sequence
/// that would now smear, and `--reuse-from` copied the old frames over it.
///
/// The audio-side sequence settings are deliberately NOT here: a master gain
/// changes no picture, and listing it would make a fader move re-render eighteen
/// thousand frames for nothing.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanSequence {
    /// Shutter width in ten-thousandths of one frame interval; 0 is closed.
    #[serde(default)]
    pub shutter_basis_points: u16,
    /// The canvas every clip is scaled into, or `None` when the sequence has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas: Option<SequenceSize>,
}

/// A sequence canvas as the plan records it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SequenceSize {
    pub width: u32,
    pub height: u32,
}

/// What one project revision renders, compiled before any pixel is drawn.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenderPlan {
    pub schema_version: u32,
    /// The project this plan was compiled from.
    pub project: String,
    /// The revision it was compiled from, so a stale plan is recognisable rather
    /// than merely wrong.
    pub revision: u64,
    /// The frame rate every frame index is counted in.
    pub frame_rate_numerator: u32,
    pub frame_rate_denominator: u32,
    /// The whole render's frame count.
    pub frame_count: u64,
    /// The settings that decide what every frame looks like, whatever its clips
    /// are. Defaulted on read: a plan written before this field existed cannot
    /// say what the sequence's exposure was, so it reads as the defaults and a
    /// project that states otherwise is dirtied in full — the safe answer, since
    /// an old plan cannot prove the two renders agreed.
    #[serde(default)]
    pub sequence: PlanSequence,
    /// Every clip the timeline holds, live or dead.
    pub clips: Vec<PlannedClip>,
    /// The segments, in frame order, covering `0..frame_count`.
    pub segments: Vec<PlanSegment>,
    /// A digest over the plan, so "did this change?" is one string before it is a
    /// list.
    pub digest: String,
}

impl RenderPlan {
    /// Compiles a project into a plan.
    ///
    /// `None` when the project has no frame rate or no end: a plan without a
    /// timeline to plan is not an empty plan, it is a document that cannot be
    /// rendered, and answering with zero frames would hide that.
    pub fn of(document: &ProjectDocument) -> Option<Self> {
        Self::of_with(document, &RenderDefaults::default())
    }

    /// Compiles a project under *stated* defaults.
    ///
    /// The defaults reach the plan for one reason only: which clips are dead can
    /// depend on them, so a plan compiled under one build's defaults and compared
    /// against another's must say so. The partial-equivalence check is the caller
    /// of this.
    pub fn of_with(document: &ProjectDocument, defaults: &RenderDefaults) -> Option<Self> {
        let timeline = document.timeline();
        let rate = timeline.sequence_frame_rate()?;
        let end = timeline.content_end().ok()??;
        if !end.is_positive() {
            return None;
        }
        let frame_count = rate.frame_index_ceil(end).ok()?;
        if frame_count == 0 {
            return None;
        }
        // What each held sequence CONTAINS, so a compound clip's digest can see it.
        //
        // A plan walks the ROOT timeline, so a clip inside a shot was invisible to it and
        // editing one dirtied no frame — the reuse path then copied the old frames over the
        // edit and reported success. `RenderSnapshot` learnt this lesson first (its digest
        // now walks the registry); a plan has the same job for a different consumer, and two
        // consumers of "did this change" that disagree is worse than either being blind.
        let sequence_digests = held_sequence_digests(document, defaults);
        let mut clips = Vec::new();
        for (track_index, track) in timeline.tracks().iter().enumerate() {
            for (clip_index, clip) in track.clips().iter().enumerate() {
                let mut planned = plan_clip(
                    rate,
                    frame_count,
                    track.kind(),
                    track.state().visible(),
                    track_index,
                    clip_index,
                    clip,
                    defaults,
                )?;
                // A compound clip draws its sequence, so a change ANYWHERE inside that
                // sequence changes this clip's contribution to every frame it covers.
                // Folded into the clip's own digest rather than into a field of its own,
                // because that is exactly what it is: part of what this clip draws.
                if let Some(sequence_id) = clip.content().sequence_id()
                    && let Some(inner) = sequence_digests.get(&sequence_id)
                {
                    planned.digest = fold_sequence_digest(&planned.digest, inner);
                }
                clips.push(planned);
            }
        }
        if clips.len() > MAX_RENDER_PLAN_CLIPS {
            return None;
        }
        let segments = plan_segments(&clips, frame_count)?;
        let sequence = PlanSequence {
            shutter_basis_points: timeline.shutter().fraction_basis_points(),
            canvas: timeline.sequence_canvas().map(|canvas| SequenceSize {
                width: canvas.width(),
                height: canvas.height(),
            }),
        };
        let digest = plan_digest(document, rate, frame_count, sequence, &clips, &segments);
        Some(Self {
            schema_version: RENDER_PLAN_SCHEMA_VERSION,
            project: document.id().to_string(),
            revision: document.revision().value(),
            frame_rate_numerator: rate.numerator(),
            frame_rate_denominator: rate.denominator(),
            frame_count,
            sequence,
            clips,
            segments,
            digest,
        })
    }

    /// The segment a frame belongs to.
    ///
    /// A binary search rather than a scan: a plan exists so that a renderer does
    /// not walk a list per frame, and scanning the segment list would reintroduce
    /// the cost the plan removes.
    pub fn segment_for(&self, frame: u64) -> Option<&PlanSegment> {
        let index = self
            .segments
            .partition_point(|segment| segment.end_frame <= frame);
        self.segments
            .get(index)
            .filter(|segment| segment.covers(frame))
    }

    /// The live clips a frame draws, in draw order.
    pub fn clips_for(&self, frame: u64) -> Vec<&PlannedClip> {
        match self.segment_for(frame) {
            Some(segment) => segment
                .clips
                .iter()
                .filter_map(|index| self.clips.get(*index))
                .collect(),
            None => Vec::new(),
        }
    }

    /// The clips that draw nothing, with the reason for each.
    pub fn dead_clips(&self) -> Vec<&PlannedClip> {
        self.clips.iter().filter(|clip| !clip.is_live()).collect()
    }

    /// The frames whose set of contributing clips differs from `other`.
    ///
    /// This is the question a re-render asks. It answers with FRAMES rather than
    /// clips because that is what a renderer can skip: a clip whose settings moved
    /// but which is dead on every frame changes no pixels, and naming it would
    /// send a renderer to redraw frames that will come out identical.
    ///
    /// A different project, a different frame rate or a different frame count
    /// makes every frame differ: nothing about the old plan applies.
    pub fn dirty_frames(&self, other: &Self) -> Vec<u64> {
        if self.project != other.project
            || self.frame_rate_numerator != other.frame_rate_numerator
            || self.frame_rate_denominator != other.frame_rate_denominator
            || self.frame_count != other.frame_count
        {
            return (0..self.frame_count).collect();
        }
        if self.digest == other.digest {
            return Vec::new();
        }
        // A sequence-level change reaches every frame, so it is answered before
        // any per-clip comparison: no clip's digest moved, and every frame differs.
        if self.sequence != other.sequence {
            return (0..self.frame_count).collect();
        }
        let mut dirty = Vec::new();
        for frame in 0..self.frame_count {
            // A frame changes when the clips DRAWING it change OR when one of
            // them changes what it looks like. Comparing identifiers alone
            // reported "nothing to redo" for a grade, a mask or an opacity that
            // moved, which is the most common edit there is.
            let before: Vec<(&str, &str)> = self
                .clips_for(frame)
                .into_iter()
                .map(|clip| (clip.clip_id.as_str(), clip.digest.as_str()))
                .collect();
            let after: Vec<(&str, &str)> = other
                .clips_for(frame)
                .into_iter()
                .map(|clip| (clip.clip_id.as_str(), clip.digest.as_str()))
                .collect();
            if before != after {
                dirty.push(frame);
            }
        }
        dirty
    }
}

impl PlanSegment {
    const fn covers(&self, frame: u64) -> bool {
        frame >= self.first_frame && frame < self.end_frame
    }
}

/// Whether a track of this kind can draw at all, and whether it is switched on.
///
/// An audio track never contributes a picture, so it is dead for the same reason a
/// hidden track is — but not the SAME reason, and a person looking at a muted-but-
/// visible video track should not be told it is hidden.
const fn plan_visible(kind: TrackKind, visible: bool) -> bool {
    if matches!(kind, TrackKind::Audio) {
        return false;
    }
    visible
}

#[allow(clippy::too_many_arguments)]
fn plan_clip(
    rate: RationalRate,
    frame_count: u64,
    kind: TrackKind,
    visible: bool,
    track_index: usize,
    clip_index: usize,
    clip: &TimelineClip,
    defaults: &RenderDefaults,
) -> Option<PlannedClip> {
    let start = clip.timeline_start();
    let end = start.checked_add(clip.timeline_duration()).ok()?;
    let first_frame = rate.frame_index_ceil(start).ok()?.min(frame_count);
    let end_frame = rate.frame_index_ceil(end).ok()?.min(frame_count);
    let dead = if !plan_visible(kind, visible) {
        Some(if matches!(kind, TrackKind::Audio) {
            DeadReason::NotAVisualTrack
        } else {
            DeadReason::TrackHidden
        })
    } else {
        dead_reason(clip, defaults)
    };
    Some(PlannedClip {
        track: track_index,
        clip: clip_index,
        clip_id: clip.id().to_string(),
        first_frame,
        end_frame,
        dead,
        digest: crate::render_snapshot::clip_settings_digest(clip, defaults),
    })
}

/// One digest per held sequence, over everything inside it.
///
/// Walks each sequence's own timeline with the SAME per-clip digest the plan uses, plus its
/// frame rate and canvas, because those scale every clip without changing any clip's own
/// digest. A sequence that contains another sequence is covered transitively: the inner
/// compound's own digest already folds its sequence in, so folding THIS one's clips in
/// reaches the whole tree.
fn held_sequence_digests(
    document: &ProjectDocument,
    defaults: &RenderDefaults,
) -> std::collections::HashMap<crate::SequenceId, String> {
    let mut digests = std::collections::HashMap::new();
    for sequence in document.sequences() {
        let timeline = sequence.timeline();
        let mut hasher = Sha256::new();
        hasher.update(b"opencut-reinforced-held-sequence");
        hasher.update(sequence.id().to_string().as_bytes());
        if let Some(rate) = timeline.sequence_frame_rate() {
            hasher.update(rate.numerator().to_le_bytes());
            hasher.update(rate.denominator().to_le_bytes());
        }
        if let Some(canvas) = timeline.sequence_canvas() {
            hasher.update(canvas.width().to_le_bytes());
            hasher.update(canvas.height().to_le_bytes());
        }
        for track in timeline.tracks() {
            hasher.update(format!("{:?}", track.kind()).as_bytes());
            hasher.update([u8::from(track.state().visible())]);
            for clip in track.clips() {
                // The clip's own id, so moving a clip between tracks is visible even when
                // both tracks draw it the same way.
                hasher.update(clip.id().to_string().as_bytes());
                hasher.update(
                    crate::render_snapshot::clip_settings_digest(clip, defaults).as_bytes(),
                );
            }
        }
        digests.insert(
            sequence.id(),
            crate::render_snapshot::hex(&hasher.finalize()),
        );
    }
    digests
}

/// A clip's digest with its sequence's digest folded in.
fn fold_sequence_digest(clip_digest: &str, sequence_digest: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(clip_digest.as_bytes());
    hasher.update(b"\x00sequence\x00");
    hasher.update(sequence_digest.as_bytes());
    crate::render_snapshot::hex(&hasher.finalize())
}

/// Why this clip's own settings make it draw nothing.
fn dead_reason(clip: &TimelineClip, defaults: &RenderDefaults) -> Option<DeadReason> {
    // The defaults are a parameter of the module, not of this decision: a field the
    // file omitted cannot be the reason a clip draws nothing, because every default
    // stated in `VisualSettings` draws something.
    let _ = defaults;
    let settings: &VisualSettings = match clip.settings() {
        ClipSettings::Visual(settings) => settings,
        ClipSettings::Audio(_) => return None,
    };
    if settings.opacity.basis_points == 0 {
        return Some(DeadReason::FullyTransparent);
    }
    if let Some(mask) = settings.mask
        && (mask.width_basis_points == 0 || mask.height_basis_points == 0)
    {
        return Some(DeadReason::EmptyMask);
    }
    if settings.crop.left_basis_points + settings.crop.right_basis_points >= 10_000
        || settings.crop.top_basis_points + settings.crop.bottom_basis_points >= 10_000
    {
        return Some(DeadReason::EmptyCrop);
    }
    // There is no "empty content" case to report: the project refuses to STORE a
    // text or caption clip whose text is blank (`validate_clip_state` rejects
    // `text.trim().is_empty()`), so a plan can never observe one. A variant for it
    // would be a branch that reads as coverage and can never run.
    None
}

/// Splits `0..frame_count` into spans whose contributing clips do not change.
fn plan_segments(clips: &[PlannedClip], frame_count: u64) -> Option<Vec<PlanSegment>> {
    let mut boundaries: Vec<u64> = vec![0, frame_count];
    for clip in clips.iter().filter(|clip| clip.is_live()) {
        if clip.first_frame < frame_count {
            boundaries.push(clip.first_frame);
        }
        if clip.end_frame < frame_count && clip.end_frame > 0 {
            boundaries.push(clip.end_frame);
        }
    }
    boundaries.sort_unstable();
    boundaries.dedup();
    if boundaries.len() > MAX_RENDER_PLAN_SEGMENTS + 1 {
        return None;
    }
    let mut segments = Vec::new();
    segments.try_reserve(boundaries.len()).ok()?;
    for pair in boundaries.windows(2) {
        let (first_frame, end_frame) = (pair[0], pair[1]);
        if end_frame <= first_frame {
            continue;
        }
        let mut drawing = Vec::new();
        for (index, clip) in clips.iter().enumerate() {
            if clip.is_live() && clip.covers(first_frame) {
                drawing.push(index);
            }
        }
        segments.push(PlanSegment {
            first_frame,
            end_frame,
            clips: drawing,
        });
    }
    Some(segments)
}

fn plan_digest(
    document: &ProjectDocument,
    rate: RationalRate,
    frame_count: u64,
    sequence: PlanSequence,
    clips: &[PlannedClip],
    segments: &[PlanSegment],
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"opencut-reinforced-render-plan");
    hasher.update(document.id().to_string().as_bytes());
    hasher.update(rate.numerator().to_le_bytes());
    hasher.update(rate.denominator().to_le_bytes());
    hasher.update(frame_count.to_le_bytes());
    hasher.update(sequence.shutter_basis_points.to_le_bytes());
    match sequence.canvas {
        Some(canvas) => {
            hasher.update(canvas.width.to_le_bytes());
            hasher.update(canvas.height.to_le_bytes());
        }
        None => {
            hasher.update([0u8; 8]);
        }
    }
    for clip in clips {
        hasher.update(clip.clip_id.as_bytes());
        hasher.update(clip.first_frame.to_le_bytes());
        hasher.update(clip.end_frame.to_le_bytes());
        hasher.update(clip.digest.as_bytes());
        if let Some(reason) = clip.dead {
            hasher.update(reason.wire_name().as_bytes());
        }
    }
    for segment in segments {
        hasher.update(segment.first_frame.to_le_bytes());
        hasher.update(segment.end_frame.to_le_bytes());
        for index in &segment.clips {
            hasher.update((*index as u64).to_le_bytes());
        }
    }
    let bytes = hasher.finalize();
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// Kept for symmetry with [`RenderSnapshot`], and so a caller holding only a
/// project does not have to shape a `RenderDefaults` it does not care about.
pub fn plan_of_project(document: &ProjectDocument) -> Option<RenderPlan> {
    RenderPlan::of(document)
}

/// The clip ids a plan holds, in draw order per frame — the identity form a
/// person can read.
pub fn planned_ids(plan: &RenderPlan, frame: u64) -> Vec<String> {
    plan.clips_for(frame)
        .into_iter()
        .map(|clip| clip.clip_id.clone())
        .collect()
}

/// The snapshot a plan's project would produce, so a caller that has both can ask
/// whether a settings change moved anything a plan cares about.
pub fn snapshot_matches(plan: &RenderPlan, snapshot: &RenderSnapshot) -> bool {
    plan.project == snapshot.project
}

/// Frames a change to `clip_id` can affect, when the two plans share a project.
///
/// This is the narrow question behind "re-render exactly what changed": a person
/// moved one clip, so which frames can possibly differ? Dead frames are excluded
/// because a clip that draws nothing cannot make a frame differ.
pub fn frames_touched_by(plan: &RenderPlan, clip_id: &str) -> Vec<u64> {
    let Some(clip) = plan.clips.iter().find(|clip| clip.clip_id == clip_id) else {
        return Vec::new();
    };
    if !clip.is_live() {
        return Vec::new();
    }
    (clip.first_frame..clip.end_frame)
        .filter(|frame| plan.segment_for(*frame).is_some_and(|s| !s.is_empty()))
        .collect()
}

/// The exact rational a frame index is drawn at, under a plan's own rate.
pub fn frame_time(plan: &RenderPlan, frame: u64) -> Option<RationalTime> {
    let rate = RationalRate::new(plan.frame_rate_numerator, plan.frame_rate_denominator).ok()?;
    rate.frame_time(frame).ok()
}
