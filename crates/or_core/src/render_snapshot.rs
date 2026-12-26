//! What a render actually rendered.
//!
//! The project file records what a person **chose**. A render also depends on
//! what the build **defaults to** for every field the file omits, and that is a
//! fact about the build rather than the project. Upgrading a default — the
//! opening amount of a transition, the radius of a blur, the colour a fade
//! arrives through — therefore changes the pixels of a project nobody edited.
//!
//! That is the gap this module closes, and it closes it without freezing the
//! file format: a **snapshot** is a digest over the *effective* settings, meaning
//! every omitted field resolved against the current defaults before hashing. Two
//! consequences fall out of doing it that way:
//!
//! - A render can record the digest it produced, so a later render that disagrees
//!   can say which clips moved instead of "the output looks different".
//! - A change to a runtime default is **visible** as a snapshot difference, which
//!   is the only way a person can be told that an upgrade will re-render their
//!   project before it happens.
//!
//! Deliberately not a second copy of the settings: a snapshot is a fingerprint,
//! so it cannot drift from the thing it describes the way a stored duplicate
//! would.

use crate::project_document::ProjectDocument;
use crate::timeline::{AudioSettings, ClipSettings, TimelineClip, VisualSettings};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// Schema of the snapshot envelope, so a recorded digest can be read by a later
/// build that adds fields.
pub const RENDER_SNAPSHOT_SCHEMA_VERSION: u32 = 1;

/// The defaults a render resolves every omitted field against.
///
/// A pair rather than one value because a visual clip and an audio clip have
/// different defaults, and a snapshot that resolved an audio clip against visual
/// defaults would be describing a renderer that does not exist. Held as a
/// parameter rather than read from a constant so a lane can substitute a moved
/// default — which is the entire property this module exists to make visible.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RenderDefaults {
    pub visual: VisualSettings,
    pub audio: AudioSettings,
}

impl RenderDefaults {
    /// The value the renderer uses for a clip whose kind is `kind` but whose
    /// settings do not apply to it.
    fn for_settings(&self, settings: &ClipSettings) -> ClipSettings {
        match settings {
            ClipSettings::Visual(_) => ClipSettings::Visual(self.visual.clone()),
            ClipSettings::Audio(_) => ClipSettings::Audio(self.audio.clone()),
        }
    }
}

/// One clip as the renderer saw it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClipSnapshot {
    /// The track's position in the timeline, because the order the tracks draw in
    /// is part of what a frame looks like.
    pub track: usize,
    /// The clip's position on that track.
    pub clip: usize,
    /// The clip's identity, so a difference can name a clip rather than a number.
    pub clip_id: String,
    /// The digest of the clip's **effective** settings: what the renderer used,
    /// with every omitted field resolved.
    pub digest: String,
}

/// The sequence settings a render was exposed with.
///
/// Kept apart from the clip list because they are not attached to any clip: a
/// shutter gathers light across sub-frame instants and a canvas decides the
/// geometry every clip is scaled into, so either one changes every frame of the
/// render while every clip's own digest stays identical. A receipt that digested
/// only clips answered "matches" for two deliveries that could not look more
/// different.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotSequence {
    /// Shutter width in ten-thousandths of one frame interval; 0 is closed.
    #[serde(default)]
    pub shutter_basis_points: u16,
    /// The canvas every clip is scaled into, or `None` when the sequence has one
    /// of no fixed size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas_width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas_height: Option<u32>,
}

impl SnapshotSequence {
    /// Whether two renders were exposed the same way, whatever their clips did.
    ///
    /// Split out because the answer is a SENTENCE a receipt has to print, not a
    /// boolean a caller can infer: a shutter that opened from nothing to a half
    /// frame is a different explanation from one canvas replacing another.
    pub fn differences(&self, other: &Self) -> Vec<&'static str> {
        let mut differences = Vec::new();
        if self.shutter_basis_points != other.shutter_basis_points {
            differences.push("shutter");
        }
        if self.canvas_width != other.canvas_width || self.canvas_height != other.canvas_height {
            differences.push("canvas");
        }
        differences
    }
}

/// The render state of a whole project.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenderSnapshot {
    pub schema_version: u32,
    /// The project this snapshot belongs to, so a snapshot cannot be compared
    /// against another project's by accident.
    pub project: String,
    /// The settings every frame was exposed with. Defaulted on read, because a
    /// receipt written before this field existed cannot say what the sequence was
    /// and reading it as "nothing to report" would be a claim nobody checked.
    #[serde(default)]
    pub sequence: SnapshotSequence,
    /// One entry per clip, in track order then clip order.
    pub clips: Vec<ClipSnapshot>,
    /// A digest over the whole list, so a comparison is one string before it is a
    /// list.
    pub digest: String,
}

/// Where an export publishes the snapshot it rendered with.
///
/// Beside the output, named after it: `episode.mp4.snapshot.json` beside a file and
/// `frames.snapshot.json` beside a sequence FOLDER. Beside rather than inside, because
/// the sidecar outlives the individual frames and a person cleaning a sequence folder
/// should not delete the record of how it was made.
///
/// A rule rather than a call site, because two places need the same answer: the export
/// that writes the receipt and the window that reads one back. Two spellings of a file
/// name is how a receipt becomes unreadable by the surface that promised it.
pub fn snapshot_sidecar_path(destination: &Path) -> PathBuf {
    let mut name = destination
        .file_name()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| "export".to_owned());
    name.push_str(".snapshot.json");
    destination.with_file_name(name)
}

/// A clip that renders differently between two snapshots.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotDifference {
    pub track: usize,
    pub clip: usize,
    pub clip_id: String,
    /// What changed, in the words a person needs: "changed" when the same clip is in both
    /// snapshots with a different digest, or "added"/"removed".
    ///
    /// It used to say "settings", which was accurate while the digest covered only
    /// `ClipSettings` and wrong the moment it also covered `content`: rewriting a title
    /// changes what a frame says and changes none of the settings. A label naming one of two
    /// causes is worse than a label naming the fact.
    pub kind: &'static str,
}

impl RenderSnapshot {
    /// The snapshot of a project under this build's defaults.
    pub fn of(document: &ProjectDocument) -> Self {
        Self::of_with(document, &RenderDefaults::default())
    }

    /// The snapshot of a project under *stated* defaults.
    ///
    /// The defaults are a parameter rather than a constant read from inside,
    /// because the property that matters is precisely "a different default gives a
    /// different snapshot", and a lane cannot prove that about a value it cannot
    /// substitute.
    pub fn of_with(document: &ProjectDocument, defaults: &RenderDefaults) -> Self {
        let mut clips = Vec::new();
        for (track_index, track) in document.timeline().tracks().iter().enumerate() {
            for (clip_index, clip) in track.clips().iter().enumerate() {
                clips.push(ClipSnapshot {
                    track: track_index,
                    clip: clip_index,
                    clip_id: clip.id().to_string(),
                    digest: clip_settings_digest(clip, defaults),
                });
            }
        }
        // A held sequence is drawn by a compound clip on the root timeline, and its own
        // clips are where the picture actually comes from. Walking only the root answered
        // "unchanged" for the one edit a nested project is most likely to receive — rewriting
        // a title inside a sequence — because the compound clip that draws it kept its id and
        // its settings exactly.
        //
        // The ids are namespaced by the holding sequence so a sequence's clips cannot collide
        // with a root clip's, and the sequence's own identity is folded in so two sequences
        // holding byte-identical timelines are still two different pictures when they are
        // drawn at different places on the root.
        for sequence in document.sequences() {
            // The sequence's own CANVAS is part of what it draws: its clips are scaled into
            // it, so resizing a sequence changes every pixel of the compound clip while every
            // inner clip's settings and content stay identical. It rides on the first inner
            // clip's digest rather than in a field of its own, because a sequence with no
            // clips draws nothing and needs no entry — and adding a field to `ClipSnapshot`
            // would change the sidecar's shape for a fact that is not about a clip.
            let canvas = sequence.timeline().sequence_canvas();
            let mut first = true;
            for (track_index, track) in sequence.timeline().tracks().iter().enumerate() {
                for (clip_index, clip) in track.clips().iter().enumerate() {
                    let mut digest = clip_settings_digest(clip, defaults);
                    if first {
                        digest.push_str(&sequence_canvas_digest(canvas));
                        first = false;
                    }
                    clips.push(ClipSnapshot {
                        track: track_index,
                        clip: clip_index,
                        clip_id: format!("{}/{}", sequence.id(), clip.id()),
                        digest,
                    });
                }
            }
        }
        let timeline = document.timeline();
        let canvas = timeline.sequence_canvas();
        let sequence = SnapshotSequence {
            shutter_basis_points: timeline.shutter().fraction_basis_points(),
            canvas_width: canvas.map(|canvas| canvas.width()),
            canvas_height: canvas.map(|canvas| canvas.height()),
        };
        let digest = overall_digest(document.id().to_string().as_str(), sequence, &clips);
        Self {
            schema_version: RENDER_SNAPSHOT_SCHEMA_VERSION,
            project: document.id().to_string(),
            sequence,
            clips,
            digest,
        }
    }

    /// What differs between this snapshot and another.
    ///
    /// An empty list means the two renders would produce the same picture, as far
    /// as the settings go. It cannot promise the same bytes — an encoder, a
    /// hardware path or a source file can differ — and saying so is the point of
    /// returning a list of *settings* differences rather than a boolean.
    /// What moved about how every frame was EXPOSED, as opposed to what a clip looks
    /// like.
    ///
    /// A separate answer from [`Self::differences`] because it is a separate fact: a
    /// clip list can be identical while the shutter that gathered light for every
    /// frame, or the canvas every clip was scaled into, changed. Empty when the two
    /// snapshots name different projects, for the same reason `differences` is.
    pub fn sequence_differences(&self, other: &Self) -> Vec<&'static str> {
        if self.project != other.project {
            return Vec::new();
        }
        self.sequence.differences(&other.sequence)
    }

    pub fn differences(&self, other: &Self) -> Vec<SnapshotDifference> {
        let mut differences = Vec::new();
        if self.project != other.project {
            return differences;
        }
        for old in &self.clips {
            match other
                .clips
                .iter()
                .find(|candidate| candidate.clip_id == old.clip_id)
            {
                Some(new) if new.digest == old.digest => {}
                Some(new) => differences.push(SnapshotDifference {
                    track: new.track,
                    clip: new.clip,
                    clip_id: old.clip_id.clone(),
                    kind: "changed",
                }),
                None => differences.push(SnapshotDifference {
                    track: old.track,
                    clip: old.clip,
                    clip_id: old.clip_id.clone(),
                    kind: "removed",
                }),
            }
        }
        for new in &other.clips {
            if !self
                .clips
                .iter()
                .any(|candidate| candidate.clip_id == new.clip_id)
            {
                differences.push(SnapshotDifference {
                    track: new.track,
                    clip: new.clip,
                    clip_id: new.clip_id.clone(),
                    kind: "added",
                });
            }
        }
        differences
    }
}

/// The digest of one clip's effective settings.
/// The digest of one clip's **effective** settings.
///
/// Public because a render PLAN has to agree with a snapshot about whether a clip
/// changed: two answers to "did this clip's settings move" is how a re-render skips
/// a frame one of them thinks is stale. The plan's own digest covered geometry and
/// deadness and NOT the settings, so a grade change left the plan identical and
/// `dirty_frames` could never see one.
pub fn clip_settings_digest(clip: &TimelineClip, defaults: &RenderDefaults) -> String {
    let effective = effective_settings(clip.settings(), &defaults.for_settings(clip.settings()));
    let text = serde_json::to_string(&effective).unwrap_or_default();
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    // The clip's CONTENT is hashed too, and it is the half that was missing.
    //
    // `settings` says how a picture is drawn — opacity, crop, effects, the grade. `content`
    // says WHAT is drawn: which media, which words, which sequence. Two projects that differ
    // only in content therefore kept the same digest, and every consumer of it believed the
    // frame was unchanged: render-plan reuse and the delivery record both answer "already
    // made" from this value, so rewriting a title or pointing a compound clip at another
    // sequence could return the previous export byte for byte.
    let content = serde_json::to_string(clip.content()).unwrap_or_default();
    hasher.update(client_content_separator());
    hasher.update(content.as_bytes());
    hex(&hasher.finalize())
}

/// A byte that cannot appear in the serialised settings, so appending content cannot make
/// two different pairs hash the same.
const fn client_content_separator() -> &'static [u8] {
    b"\x00content\x00"
}

/// A short digest of a held sequence's canvas, appended to its first inner clip.
///
/// Empty for a sequence that states no canvas, so a project written before this existed
/// keeps its digest and its records keep matching.
fn sequence_canvas_digest(canvas: Option<crate::SequenceCanvas>) -> String {
    let Some(canvas) = canvas else {
        return String::new();
    };
    let mut hasher = Sha256::new();
    hasher.update(b"opencut-reinforced-held-sequence-canvas");
    hasher.update(canvas.width().to_le_bytes());
    hasher.update(canvas.height().to_le_bytes());
    hex(&hasher.finalize())
}

/// A digest over the whole clip list and the sequence it was exposed with.
fn overall_digest(project: &str, sequence: SnapshotSequence, clips: &[ClipSnapshot]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"opencut-reinforced-render-snapshot");
    hasher.update(project.as_bytes());
    hasher.update(sequence.shutter_basis_points.to_le_bytes());
    hasher.update(sequence.canvas_width.unwrap_or(u32::MAX).to_le_bytes());
    hasher.update(sequence.canvas_height.unwrap_or(u32::MAX).to_le_bytes());
    for clip in clips {
        hasher.update(clip.clip_id.as_bytes());
        hasher.update(clip.digest.as_bytes());
    }
    hex(&hasher.finalize())
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    crate::hex_lower(bytes)
}

/// A clip's settings with every field the file omitted written back out.
///
/// This is the whole mechanism. `ClipSettings` omits default-valued fields when
/// it serialises, so two projects that will render differently because a default
/// moved can serialise **identically** — the file says "nothing here" in both
/// cases and the meaning of "nothing" is the build's business. Serialising the
/// default and merging the clip's own values on top gives a form where the
/// meaning is written down, and a hash of that form moves when the meaning does.
fn effective_settings(settings: &ClipSettings, defaults: &ClipSettings) -> Value {
    let stated = serde_json::to_value(settings).unwrap_or(Value::Null);
    let base = serde_json::to_value(defaults).unwrap_or(Value::Null);
    merge(base, &stated)
}

/// Writes `stated` over `base`, recursing into objects.
///
/// Objects merge key by key, because the point is to keep the base's keys and
/// overwrite only the ones the clip actually stated. Everything else — arrays,
/// scalars, a shape change from object to scalar — is replaced whole: a list is
/// not a set of independent facts, and merging two lists element-wise would
/// invent a third that neither side meant.
fn merge(base: Value, stated: &Value) -> Value {
    match (base, stated) {
        (Value::Object(mut base), Value::Object(stated)) => {
            for (key, value) in stated {
                let merged = match base.remove(key) {
                    Some(existing) => merge(existing, value),
                    None => value.clone(),
                };
                base.insert(key.clone(), merged);
            }
            Value::Object(base)
        }
        (_, stated) => stated.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MediaId;
    use crate::time::RationalTime;
    use crate::timeline::{ClipContent, ClipId, TimelineTrack, TrackId, TrackKind, VisualSettings};
    use std::str::FromStr;

    fn media_clip(opacity: u16, start: RationalTime, duration: RationalTime) -> TimelineClip {
        let settings = match ClipSettings::Visual(VisualSettings::default()) {
            ClipSettings::Visual(mut visual) => {
                visual.opacity = crate::Opacity {
                    basis_points: opacity,
                };
                ClipSettings::Visual(visual)
            }
            ClipSettings::Audio(audio) => ClipSettings::Audio(audio),
        };
        TimelineClip::from_content_for_command(
            ClipId::generate(),
            start,
            duration,
            ClipContent::Media {
                media_id: MediaId::generate(),
                source_range: crate::TimeRange::new(start, duration).unwrap(),
                playback_rate: crate::RationalRate::ONE,
                reversed: false,
                frozen: false,
            },
            settings,
        )
    }

    /// Editing what a clip CONTAINS moves the snapshot.
    ///
    /// The digest was built from `ClipSettings` alone, so it answered "the same picture"
    /// for two projects that differ only in what a clip says. A text clip whose words were
    /// rewritten kept its settings exactly, and so did a compound clip pointed at another
    /// sequence — the second of which changes the whole frame. Everything downstream of the
    /// snapshot believed it: render-plan reuse and the delivery record both answer "already
    /// made" from this digest, so an edit to a title could return the previous export.
    #[test]
    fn rewriting_a_clip_s_words_moves_the_snapshot() {
        // ONE document, edited — not two documents built by two calls. Two calls mint two
        // PROJECT ids, and `overall_digest` folds the project id in, so comparing two fresh
        // documents proves only that two projects differ. The first version of this lane did
        // exactly that and passed while the digest was still blind to content: the probe
        // showed `same_clip_digest=true` with two different digests.
        let mut document = document_with_text("Chapter one");
        let before = RenderSnapshot::of(&document);
        document.set_timeline_for_test(crate::ProjectTimeline::from_parts_for_codec(
            vec![text_track("Chapter two")],
            Vec::new(),
        ));
        let after = RenderSnapshot::of(&document);
        assert_eq!(
            before.project, after.project,
            "the comparison must be about one project, not two"
        );
        assert_ne!(
            before.clips[0].digest, after.clips[0].digest,
            "the clip's own digest must move when its words do"
        );
        assert_ne!(
            before.digest, after.digest,
            "a text clip's words are part of what a frame looks like"
        );
    }

    /// Pointing a compound clip at ANOTHER sequence moves the snapshot.
    ///
    /// The same defect from the other side: a compound clip's settings say nothing about
    /// which sequence it draws, so swapping the sequence left the digest identical while
    /// every frame of the clip became a different picture.
    #[test]
    fn pointing_a_compound_clip_at_another_sequence_moves_the_snapshot() {
        let mut document = document_with_compound(crate::SequenceId::generate());
        let before = RenderSnapshot::of(&document);
        document.set_timeline_for_test(crate::ProjectTimeline::from_parts_for_codec(
            vec![compound_track(crate::SequenceId::generate())],
            Vec::new(),
        ));
        let after = RenderSnapshot::of(&document);
        assert_eq!(before.project, after.project);
        assert_ne!(
            before.clips[0].digest, after.clips[0].digest,
            "the sequence a compound clip names is part of what it draws"
        );
    }

    /// Editing a clip INSIDE a held sequence moves the snapshot.
    ///
    /// A sequence is drawn by a compound clip on the root timeline, and its own clips are
    /// where the picture actually comes from. A snapshot that walked only the root answered
    /// "unchanged" for the one edit a nested project is most likely to receive.
    #[test]
    fn editing_a_held_sequence_moves_the_snapshot() {
        // The root timeline is IDENTICAL in both readings — same compound clip, same id,
        // same settings. The only edit is inside the sequence, which is where the picture
        // actually comes from.
        let sequence_id = crate::SequenceId::generate();
        let mut document = document_with_held_sequence(sequence_id, "Chapter one");
        let before = RenderSnapshot::of(&document);
        document.set_sequences_for_command(
            vec![held_sequence(sequence_id, "Chapter two")],
            document.revision(),
        );
        let after = RenderSnapshot::of(&document);
        assert_eq!(before.project, after.project);
        assert_eq!(
            before.clips[0].digest, after.clips[0].digest,
            "the root compound clip itself did not change"
        );
        assert_ne!(
            before.digest, after.digest,
            "a sequence's own clips are part of what its compound clip draws"
        );
    }

    /// The SAME clip id in both documents, deliberately.
    ///
    /// `overall_digest` folds each clip's id in, so two fixtures that minted their own ids
    /// would differ before anything about their content was compared — a lane that passes
    /// whatever the digest hashes. Holding the id fixed is what makes the comparison one
    /// about content.
    fn fixed_clip_id() -> ClipId {
        ClipId::from_str("77777777-7777-4777-8777-777777777777").expect("a clip id")
    }

    fn fixed_track_id() -> TrackId {
        TrackId::from_str("88888888-8888-4888-8888-888888888888").expect("a track id")
    }

    /// One video track holding a text clip whose words are `text`.
    fn text_track(text: &str) -> TimelineTrack {
        let clip = TimelineClip::from_content_for_command(
            fixed_clip_id(),
            RationalTime::new(0, 1).expect("zero"),
            RationalTime::new(1, 1).expect("a second"),
            ClipContent::Text {
                text: text.to_owned(),
                formatting: crate::TextFormatting::default(),
            },
            ClipSettings::Visual(VisualSettings::default()),
        );
        TimelineTrack::from_parts_for_codec(fixed_track_id(), TrackKind::Video, vec![clip])
    }

    /// One video track holding a compound clip that names `sequence_id`.
    fn compound_track(sequence_id: crate::SequenceId) -> TimelineTrack {
        let clip = TimelineClip::from_content_for_command(
            fixed_clip_id(),
            RationalTime::new(0, 1).expect("zero"),
            RationalTime::new(1, 1).expect("a second"),
            ClipContent::Compound { sequence_id },
            ClipSettings::Visual(VisualSettings::default()),
        );
        TimelineTrack::from_parts_for_codec(fixed_track_id(), TrackKind::Video, vec![clip])
    }

    /// A held sequence with a STATED canvas and one text clip.
    fn held_sequence_on(
        sequence_id: crate::SequenceId,
        text: &str,
        width: u32,
        height: u32,
    ) -> crate::HeldSequence {
        let base = held_sequence(sequence_id, text);
        let mut timeline = base.timeline().clone();
        timeline.set_sequence_canvas_for_command(crate::SequenceCanvas::new(width, height));
        crate::HeldSequence::new(sequence_id, base.name().to_owned(), timeline)
    }

    /// A held sequence whose single text clip says `text`.
    fn held_sequence(sequence_id: crate::SequenceId, text: &str) -> crate::HeldSequence {
        let clip = TimelineClip::from_content_for_command(
            clipped_inner_id(),
            RationalTime::new(0, 1).expect("zero"),
            RationalTime::new(1, 1).expect("a second"),
            ClipContent::Text {
                text: text.to_owned(),
                formatting: crate::TextFormatting::default(),
            },
            ClipSettings::Visual(VisualSettings::default()),
        );
        let track = TimelineTrack::from_parts_for_codec(
            TrackId::from_str("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa").expect("a track id"),
            TrackKind::Text,
            vec![clip],
        );
        crate::HeldSequence::new(
            sequence_id,
            "Inner".to_owned(),
            crate::ProjectTimeline::from_parts_for_codec(vec![track], Vec::new()),
        )
    }

    /// Changing a held sequence's CANVAS moves the snapshot.
    ///
    /// A sequence's canvas is what its inner clips are scaled into, so it decides every
    /// pixel of the compound clip that draws it. The clip walk hashes the inner clips' own
    /// settings and content and says nothing about the canvas, so a sequence resized from
    /// 320×180 to 1920×1080 — the same clips, drawn at a different scale — kept the digest
    /// and a delivery could be published again with the old framing.
    #[test]
    fn resizing_a_held_sequence_moves_the_snapshot() {
        let sequence_id = crate::SequenceId::generate();
        let mut document = document_with_held_sequence(sequence_id, "Chapter one");
        let before = RenderSnapshot::of(&document);
        // The same clips, in a sequence twice the size. Nothing inside the sequence's
        // timeline changes: only the canvas it is composed at.
        document.set_sequences_for_command(
            vec![held_sequence_on(sequence_id, "Chapter one", 640, 360)],
            document.revision(),
        );
        let after = RenderSnapshot::of(&document);
        assert_eq!(before.project, after.project);
        assert_eq!(
            before.clips.first().map(|clip| clip.digest.clone()),
            after.clips.first().map(|clip| clip.digest.clone()),
            "the root compound clip did not change"
        );
        assert_ne!(
            before.digest, after.digest,
            "a sequence's canvas decides how its clips are scaled into the frame"
        );
    }

    fn document_with_text(text: &str) -> crate::ProjectDocument {
        wrapped_in_a_track(crate::ProjectDocument::new("text"), text_track(text))
    }

    fn document_with_compound(sequence_id: crate::SequenceId) -> crate::ProjectDocument {
        wrapped_in_a_track(
            crate::ProjectDocument::new("compound"),
            compound_track(sequence_id),
        )
    }

    fn wrapped_in_a_track(
        mut document: crate::ProjectDocument,
        track: TimelineTrack,
    ) -> crate::ProjectDocument {
        document.set_timeline_for_test(crate::ProjectTimeline::from_parts_for_codec(
            vec![track],
            Vec::new(),
        ));
        document
    }

    /// A project with one compound clip drawing a held sequence whose single clip says
    /// `text`.
    fn clipped_inner_id() -> ClipId {
        ClipId::from_str("99999999-9999-4999-8999-999999999999").expect("a clip id")
    }

    fn document_with_held_sequence(
        sequence_id: crate::SequenceId,
        text: &str,
    ) -> crate::ProjectDocument {
        let inner_clip = TimelineClip::from_content_for_command(
            clipped_inner_id(),
            RationalTime::new(0, 1).expect("zero"),
            RationalTime::new(1, 1).expect("a second"),
            ClipContent::Text {
                text: text.to_owned(),
                formatting: crate::TextFormatting::default(),
            },
            ClipSettings::Visual(VisualSettings::default()),
        );
        let inner_track = TimelineTrack::from_parts_for_codec(
            TrackId::from_str("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa").expect("a track id"),
            TrackKind::Text,
            vec![inner_clip],
        );
        let sequence = crate::HeldSequence::new(
            sequence_id,
            "Inner".to_owned(),
            crate::ProjectTimeline::from_parts_for_codec(vec![inner_track], Vec::new()),
        );
        let outer_clip = TimelineClip::from_content_for_command(
            fixed_clip_id(),
            RationalTime::new(0, 1).expect("zero"),
            RationalTime::new(1, 1).expect("a second"),
            ClipContent::Compound { sequence_id },
            ClipSettings::Visual(VisualSettings::default()),
        );
        let outer_track = TimelineTrack::from_parts_for_codec(
            fixed_track_id(),
            TrackKind::Video,
            vec![outer_clip],
        );
        let mut document = crate::ProjectDocument::new("nested");
        document.set_timeline_for_test(crate::ProjectTimeline::from_parts_for_codec(
            vec![outer_track],
            Vec::new(),
        ));
        let revision = document.revision();
        document.set_sequences_for_command(vec![sequence], revision);
        document
    }

    /// A document with one video track holding one clip that states nothing.
    ///
    /// "States nothing" is the case this module exists for: the file says the same
    /// thing under any build's defaults, and only the resolved snapshot can tell
    /// two of them apart.
    fn document_with_one_clip() -> ProjectDocument {
        let mut document = ProjectDocument::new("snapshot fixture");
        document.insert_timeline_track_for_command(
            0,
            TimelineTrack::empty_for_command(TrackId::generate(), TrackKind::Video)
                .with_state_for_command(crate::TrackState::default()),
            crate::ProjectRevision::INITIAL,
        );
        document.insert_timeline_clip_for_command(
            0,
            0,
            media_clip(
                10_000,
                RationalTime::new(0, 1).unwrap(),
                RationalTime::new(2, 1).unwrap(),
            ),
            crate::ProjectRevision::INITIAL,
        );
        document
    }

    #[test]
    fn a_snapshot_names_every_clip_and_its_project() {
        let document = document_with_one_clip();
        let snapshot = RenderSnapshot::of(&document);
        assert_eq!(snapshot.project, document.id().to_string());
        assert_eq!(snapshot.clips.len(), 1);
        assert_eq!(snapshot.digest.len(), 64, "a SHA-256 is 64 hex characters");
        assert_eq!(snapshot.schema_version, RENDER_SNAPSHOT_SCHEMA_VERSION);
    }

    /// A receipt must not say "matches" about a delivery exposed differently.
    ///
    /// The clip list is what a receipt digested, so a shutter or a canvas — which
    /// belong to the sequence and reach every frame — left the receipt identical and
    /// the window told a person the two deliveries agreed. Measured before this: a
    /// 5000-basis-point shutter added to a delivered project compared as
    /// `matches: true` with zero clip differences.
    #[test]
    fn a_shutter_or_canvas_change_is_a_difference_a_receipt_reports() {
        let base = document_with_one_clip();
        let delivered = RenderSnapshot::of(&base);

        let mut wider_shutter = base.clone();
        wider_shutter.set_shutter_for_command(
            crate::ShutterInterval::HALF,
            crate::ProjectRevision::INITIAL,
        );
        let shot = RenderSnapshot::of(&wider_shutter);
        assert_ne!(
            delivered.digest, shot.digest,
            "a shutter reaches every frame, so a receipt that ignores it is wrong"
        );
        assert_eq!(
            delivered.sequence_differences(&shot),
            vec!["shutter"],
            "the answer must name WHICH exposure setting moved"
        );
        assert!(
            delivered.differences(&shot).is_empty(),
            "no clip's own settings moved, which is exactly why the clip list alone could not see it"
        );

        let mut resized = base.clone();
        resized.set_sequence_canvas_for_command(
            Some(crate::SequenceCanvas::new(1920, 1080).expect("a valid canvas")),
            crate::ProjectRevision::INITIAL,
        );
        let canvas = RenderSnapshot::of(&resized);
        assert_eq!(delivered.sequence_differences(&canvas), vec!["canvas"]);
        assert_ne!(delivered.digest, canvas.digest);
    }

    /// A receipt written before the sequence settings existed still reads.
    ///
    /// It cannot say what the sequence was, so it reads as the defaults rather than
    /// making the file unreadable; a project that states otherwise is then reported
    /// as differing, which is the safe answer for a record that never made the claim.
    #[test]
    fn a_receipt_from_before_the_sequence_settings_reads_as_defaults() {
        let document = document_with_one_clip();
        let snapshot = RenderSnapshot::of(&document);
        let mut stored = serde_json::to_value(&snapshot).expect("encoded");
        stored
            .as_object_mut()
            .expect("an object")
            .remove("sequence");
        let old: RenderSnapshot = serde_json::from_value(stored).expect("an old receipt reads");
        assert_eq!(old.sequence, SnapshotSequence::default());
        assert_eq!(
            old.digest, snapshot.digest,
            "the digest is carried, not recomputed"
        );
        let closed = RenderSnapshot::of(&document);
        assert!(old.sequence_differences(&closed).is_empty());
    }

    /// The property the module exists for: a default that moves moves the digest.
    ///
    /// The field has to be one the **file omits** when it holds its default,
    /// because that is the only case where a project file cannot answer the
    /// question. `opacity` is written out on every clip (`VisualSettings.opacity`
    /// has no `skip_serializing_if`), so a moved opacity default can never reach a
    /// clip that stated one — correct behaviour, but it would make this lane
    /// vacuous. `blend` is `#[serde(skip_serializing_if = "blend_mode_is_default")]`,
    /// so a clip under Normal writes nothing at all, and the file says the same
    /// thing under either default. That is the gap.
    #[test]
    fn a_changed_default_changes_the_snapshot_of_an_untouched_clip() {
        let document = document_with_one_clip();
        let as_shipped = RenderSnapshot::of_with(&document, &RenderDefaults::default());
        let mut moved = RenderDefaults::default();
        moved.visual.blend = crate::BlendMode::Multiply;
        let with_moved_default = RenderSnapshot::of_with(&document, &moved);
        assert_ne!(
            as_shipped.digest, with_moved_default.digest,
            "a project that never mentioned a blend mode must hash differently when that default does"
        );
        assert_ne!(
            as_shipped.clips[0].digest, with_moved_default.clips[0].digest,
            "and the clip must carry the difference, not just the total"
        );
        let differences = as_shipped.differences(&with_moved_default);
        assert_eq!(differences.len(), 1);
        assert_eq!(differences[0].kind, "changed");
    }

    /// A field the file always writes is not affected by a moved default.
    ///
    /// The mirror of the lane above, and the reason the mechanism is a merge
    /// rather than a hash of the defaults: a clip that stated its own opacity must
    /// keep that opacity when the build's default changes. Hashing the defaults
    /// alone would move every clip in the project.
    #[test]
    fn a_field_the_file_always_writes_keeps_its_stated_value() {
        let document = document_with_one_clip();
        let mut moved = RenderDefaults::default();
        moved.visual.opacity = crate::Opacity { basis_points: 500 };
        assert_eq!(
            RenderSnapshot::of_with(&document, &RenderDefaults::default()).clips[0].digest,
            RenderSnapshot::of_with(&document, &moved).clips[0].digest,
            "opacity is written on every clip, so a moved opacity default must not move it"
        );
    }

    #[test]
    fn two_snapshots_of_one_project_agree_and_the_same_project_compares_clean() {
        let document = document_with_one_clip();
        let first = RenderSnapshot::of(&document);
        let second = RenderSnapshot::of(&document);
        assert_eq!(first, second, "a snapshot must be deterministic");
        assert!(first.differences(&second).is_empty());
    }

    #[test]
    fn a_snapshot_from_another_project_reports_no_differences_rather_than_lying() {
        let first = RenderSnapshot::of(&document_with_one_clip());
        let second = RenderSnapshot::of(&document_with_one_clip());
        assert_ne!(first.project, second.project);
        assert!(
            first.differences(&second).is_empty(),
            "comparing two different projects must not claim clip differences"
        );
    }

    #[test]
    fn an_added_clip_is_named_as_added() {
        let mut document = document_with_one_clip();
        let small = RenderSnapshot::of(&document);
        let start = RationalTime::new(3, 1).unwrap();
        let duration = RationalTime::new(1, 1).unwrap();
        document.insert_timeline_clip_for_command(
            0,
            1,
            media_clip(10_000, start, duration),
            crate::ProjectRevision::INITIAL,
        );
        let bigger = RenderSnapshot::of(&document);
        let differences = small.differences(&bigger);
        assert_eq!(differences.len(), 1);
        assert_eq!(differences[0].kind, "added");
    }

    /// A stated value that differs from the default must reach the digest.
    ///
    /// Without this the merge could be dropping the stated object entirely and
    /// every lane above would still pass, because they all move defaults.
    #[test]
    fn a_stated_value_that_differs_from_the_default_changes_the_digest() {
        let mut document = document_with_one_clip();
        let before = RenderSnapshot::of(&document);
        let stated = ClipSettings::Visual(VisualSettings {
            opacity: crate::Opacity { basis_points: 250 },
            ..VisualSettings::default()
        });
        document.replace_timeline_clip_for_command(
            0,
            0,
            TimelineClip::from_content_for_command(
                document.timeline().tracks()[0].clips()[0].id(),
                RationalTime::new(0, 1).unwrap(),
                RationalTime::new(2, 1).unwrap(),
                document.timeline().tracks()[0].clips()[0].content().clone(),
                stated,
            ),
            crate::ProjectRevision::INITIAL,
        );
        let after = RenderSnapshot::of(&document);
        assert_ne!(
            before.clips[0].digest, after.clips[0].digest,
            "a clip whose own settings changed must hash differently"
        );
    }
}

/// The encoding parameters actually used for a delivery, carried in its receipt.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DeliveryEncoding {
    pub codec: String,
    pub video_quality: String,
    pub bit_depth: u32,
    pub video_bitrate_bps: Option<u64>,
    pub video_crf: Option<u32>,
    pub encode_preset: Option<String>,
    pub prores_profile: Option<String>,
    pub audio_codec: String,
    pub audio_bitrate_bps: u32,
    pub audio_sample_rate: u32,
    pub audio_bit_depth: String,
    pub audio_channels: u32,
    pub export_frame_rate_numerator: u32,
    pub export_frame_rate_denominator: u32,
}

impl DeliveryEncoding {
    /// Whether an old delivery record written before these fields existed
    /// still describes the default encoding this build would choose now.
    pub fn is_legacy_compatible(&self) -> bool {
        let expected_depth = if self.codec == "ProRes" { 10 } else { 8 };
        let expected_audio_bitrate = match self.audio_codec.as_str() {
            "aac" => 192_000,
            "opus" => 128_000,
            "pcm" | "none" => 0,
            _ => return false,
        };
        self.video_bitrate_bps.is_none()
            && self.video_crf.is_none()
            && self.encode_preset.is_none()
            && self.prores_profile.is_none()
            && self.bit_depth == expected_depth
            && self.audio_bitrate_bps == expected_audio_bitrate
            && self.audio_sample_rate == 48_000
            && self.audio_bit_depth == "16"
            && self.audio_channels == 2
    }
}

/// What a previous encoded delivery was, so a re-export can say whether it would
/// produce the same file.
///
/// The reason this exists apart from the snapshot: a snapshot answers "would these
/// two renders draw the same PICTURES", and an encoded delivery is one inter-frame
/// stream — so the answer "same pictures" is not yet "same file". What makes the
/// two the same is everything a frame does not carry: the profile, the quality, the
/// encoder the machine chose, the size, the frame rate, and the bytes that were
/// actually published.
///
/// A file digest over the WHOLE delivery, because the reuse it enables is whole-file
/// too: an MP4 cannot take half of another MP4, so the only honest question is
/// whether ALL of it matches. The alternative — re-muxing the unchanged frames —
/// would need frame-accurate keyframe boundaries from a stream this build did not
/// write, and would produce a different file from the one a straight render makes.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeliveryRecord {
    pub schema_version: u32,
    /// The settings digest the delivery was rendered from, so a caller can compare
    /// pictures before it compares encodings.
    pub snapshot_digest: String,
    pub profile: String,
    pub quality: String,
    /// The encoder that actually wrote the file, or `None` when the profile does not
    /// name one. Recorded because the same profile can pick a hardware path on one
    /// machine and a software path on another, and the two files differ.
    pub encoder: Option<String>,
    pub width: u32,
    pub height: u32,
    pub frame_rate_numerator: u32,
    pub frame_rate_denominator: u32,
    /// How often this delivery starts a new keyframe, in frames.
    ///
    /// Recorded because it is a fact about the BUILD rather than about the container: the
    /// encoder's own default interval differs between libvpx and libx264 and changes with
    /// their versions, so a reader who finds a boundary in a file needs to know whether the
    /// build chose it. `0` means "not recorded", which is what every delivery written before
    /// this field existed answers — and a reader MUST treat that as "unknown", never as "no
    /// keyframes".
    #[serde(default)]
    pub keyframe_interval_frames: u32,
    /// The digest of the published bytes.
    pub content_digest: String,
    pub bytes: u64,
    /// Full encoding settings that produced the bytes, when recorded.
    #[serde(default)]
    pub encoding: Option<DeliveryEncoding>,
}

/// Where a delivery records what it was.
///
/// Beside the output, named after it: `episode.mp4.delivery.json`. A separate file
/// from the snapshot because the two answer different questions and are read at
/// different times — the snapshot describes the PICTURE and outlives one encoder,
/// while this describes the BYTES of one delivery.
pub fn delivery_sidecar_path(destination: &Path) -> PathBuf {
    let mut name = destination
        .file_name()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| "export".to_owned());
    name.push_str(".delivery.json");
    destination.with_file_name(name)
}

/// The digest of a file's bytes, in the same shape the plan and snapshot use.
///
/// Read in bounded chunks rather than through `std::fs::read`: a delivery can be
/// gigabytes, and deciding whether to reuse it must not cost the memory of
/// re-rendering it.
pub fn file_digest(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)
        .map_err(|error| format!("{} could not be read: {error}", path.display()))?;
    let mut hasher = Sha256::new();
    hasher.update(b"opencut-reinforced-delivery");
    let mut chunk = vec![0_u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut chunk)
            .map_err(|error| format!("{} could not be read: {error}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&chunk[..read]);
    }
    Ok(crate::hex_lower(&hasher.finalize()))
}

#[cfg(test)]
mod delivery_record_tests {
    use super::{DeliveryRecord, delivery_sidecar_path, file_digest};
    use std::path::Path;

    /// The digest is over the bytes, so two files that differ anywhere differ here.
    #[test]
    fn a_files_digest_changes_when_one_byte_does() {
        let directory = or_scratch::Scratch::new("delivery-digest");
        let one = directory.join("one.mp4");
        let two = directory.join("two.mp4");
        std::fs::write(&one, b"a delivery").expect("write");
        std::fs::write(&two, b"a deliverx").expect("write");
        let first = file_digest(&one).expect("digest");
        assert_eq!(first, file_digest(&one).expect("digest again"));
        assert_ne!(
            first,
            file_digest(&two).expect("digest"),
            "one byte changed and the digest did not"
        );
        assert_eq!(first.len(), 64, "a digest is a full sha-256 in hex");
    }

    /// A file that is not there is an error, not an empty digest: a reuse decision made
    /// on "no bytes to compare" would copy a delivery nothing vouches for.
    #[test]
    fn a_file_that_is_not_there_cannot_be_digested() {
        let directory = or_scratch::Scratch::new("delivery-missing");
        let missing = directory.join("never-written.mp4");
        let error = file_digest(&missing).expect_err("a missing file has no digest");
        assert!(error.contains("could not be read"), "{error}");
    }

    /// The record sits beside its delivery, named after it, so two exports in one
    /// folder cannot overwrite each other's answer.
    #[test]
    fn a_record_sits_beside_the_delivery_it_describes() {
        let path = Path::new("/projects/take/episode.mp4");
        let beside = delivery_sidecar_path(path);
        assert_eq!(beside.parent(), path.parent());
        assert_eq!(
            beside.file_name().and_then(|name| name.to_str()),
            Some("episode.mp4.delivery.json")
        );
    }

    /// A record round-trips through JSON, and an unknown key is refused rather than
    /// dropped: a newer writer's field silently ignored would let this build claim a
    /// delivery matched when it did not read everything that decided the bytes.
    #[test]
    fn a_record_round_trips_and_refuses_a_field_it_does_not_know() {
        let record = DeliveryRecord {
            keyframe_interval_frames: 30,
            schema_version: 1,
            snapshot_digest: "abc".to_owned(),
            profile: "mp4_h264_aac".to_owned(),
            quality: "high".to_owned(),
            encoder: Some("h264_vaapi".to_owned()),
            width: 1920,
            height: 1080,
            frame_rate_numerator: 30,
            frame_rate_denominator: 1,
            content_digest: "def".to_owned(),
            bytes: 4096,
            encoding: None,
        };
        let encoded = serde_json::to_string(&record).expect("encode");
        let read: DeliveryRecord = serde_json::from_str(&encoded).expect("decode");
        assert_eq!(read, record);

        let mut value: serde_json::Value = serde_json::from_str(&encoded).expect("value");
        value["chapters"] = serde_json::json!(12);
        let refused = serde_json::from_value::<DeliveryRecord>(value)
            .expect_err("a field this build does not know is a field it cannot vouch for");
        assert!(refused.to_string().contains("chapters"), "{refused}");
    }
}

/// Why a previous delivery cannot be reused, in the words a person reads.
///
/// A refusal carries a sentence because it is REPORTED: every branch of this is a
/// thing that changed, and "could not reuse" with no reason is the answer that makes
/// a person re-render and hope.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DeliveryReuse {
    /// The delivery is the file this render would produce, so it can be published
    /// again without encoding anything.
    Whole,
    /// The delivery cannot stand in. The sentence says which part moved.
    Refused(String),
}

impl DeliveryReuse {
    pub fn refused(reason: impl Into<String>) -> Self {
        Self::Refused(reason.into())
    }

    /// Whether the delivery can be published as it stands.
    pub const fn is_whole(&self) -> bool {
        matches!(self, Self::Whole)
    }

    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Whole => None,
            Self::Refused(reason) => Some(reason.as_str()),
        }
    }
}

/// What this render would produce, as far as a previous delivery can be compared to it.
///
/// Everything an encoded file depends on besides the pictures, gathered in one value so
/// the comparison is a function of two structs rather than of seven parameters a caller
/// could pass in the wrong order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeliveryTarget {
    pub snapshot_digest: String,
    pub profile: String,
    pub quality: String,
    pub encoder: Option<String>,
    pub width: u32,
    pub height: u32,
    pub frame_rate_numerator: u32,
    pub frame_rate_denominator: u32,
    pub encoding: Option<DeliveryEncoding>,
}

impl DeliveryTarget {
    /// Decides whether `record` describes the file this render would write.
    ///
    /// Whole-file or nothing, and that is not a simplification: an encoded delivery is
    /// ONE inter-frame stream, so "copy the unchanged frames" would mean re-muxing
    /// packets across a boundary this build did not choose, and the result would differ
    /// from what a straight render produces. The honest question for a stream is whether
    /// all of it matches.
    ///
    /// The ORDER of the refusals matters for the sentence a person reads: the pictures
    /// are named first, because "the project changed" is the reason somebody expects,
    /// and an encoder difference is the surprising one.
    pub fn accepts(&self, record: &DeliveryRecord) -> DeliveryReuse {
        if record.snapshot_digest != self.snapshot_digest {
            return DeliveryReuse::refused(
                "the project changed since this delivery, so its pictures are not the pictures \
                 this render would make",
            );
        }
        if record.profile != self.profile {
            return DeliveryReuse::refused(format!(
                "this delivery is {} and this render is {}, so one file cannot stand for the other",
                record.profile, self.profile
            ));
        }
        if record.quality != self.quality {
            return DeliveryReuse::refused(format!(
                "this delivery was written at {} quality and this render is {}, so the bytes \
                 would differ even with the same pictures",
                record.quality, self.quality
            ));
        }
        if record.width != self.width || record.height != self.height {
            return DeliveryReuse::refused(format!(
                "this delivery is {}x{} and this render is {}x{}",
                record.width, record.height, self.width, self.height
            ));
        }
        if record.frame_rate_numerator != self.frame_rate_numerator
            || record.frame_rate_denominator != self.frame_rate_denominator
        {
            return DeliveryReuse::refused(format!(
                "this delivery runs at {}/{} and this render at {}/{}",
                record.frame_rate_numerator,
                record.frame_rate_denominator,
                self.frame_rate_numerator,
                self.frame_rate_denominator
            ));
        }
        if record.encoder != self.encoder {
            return DeliveryReuse::refused(match (&record.encoder, &self.encoder) {
                (Some(written), Some(chosen)) => format!(
                    "this delivery was encoded by {written} and this render would settle on \
                     {chosen}, which writes a different file"
                ),
                (Some(written), None) => format!(
                    "this delivery was encoded by {written} and this profile does not name one, \
                     so the files are not comparable"
                ),
                (None, Some(chosen)) => format!(
                    "this delivery does not record its encoder and this render would settle on \
                     {chosen}, so the files are not comparable"
                ),
                (None, None) => "the encoder could not be compared".to_owned(),
            });
        }
        match (&record.encoding, &self.encoding) {
            (Some(recorded), Some(target)) if recorded != target => {
                return DeliveryReuse::refused(
                    "this delivery used different video or audio encoding settings from this render",
                );
            }
            (None, Some(target)) if !target.is_legacy_compatible() => {
                return DeliveryReuse::refused(
                    "this delivery has no extended encoding record, so it cannot stand for these custom video or audio settings",
                );
            }
            _ => {}
        }
        DeliveryReuse::Whole
    }
}

#[cfg(test)]
mod delivery_target_tests {
    use super::{DeliveryRecord, DeliveryReuse, DeliveryTarget};

    fn target() -> DeliveryTarget {
        DeliveryTarget {
            snapshot_digest: "pictures".to_owned(),
            profile: "mp4_h264_aac".to_owned(),
            quality: "high".to_owned(),
            encoder: Some("h264_vaapi".to_owned()),
            width: 1920,
            height: 1080,
            frame_rate_numerator: 30,
            frame_rate_denominator: 1,
            encoding: None,
        }
    }

    fn record() -> DeliveryRecord {
        DeliveryRecord {
            keyframe_interval_frames: 30,
            schema_version: 1,
            snapshot_digest: "pictures".to_owned(),
            profile: "mp4_h264_aac".to_owned(),
            quality: "high".to_owned(),
            encoder: Some("h264_vaapi".to_owned()),
            width: 1920,
            height: 1080,
            frame_rate_numerator: 30,
            frame_rate_denominator: 1,
            content_digest: "bytes".to_owned(),
            bytes: 4096,
            encoding: None,
        }
    }

    /// Everything equal is the ONLY way a delivery stands in for a render.
    #[test]
    fn a_delivery_that_matches_every_part_is_published_as_it_stands() {
        assert_eq!(target().accepts(&record()), DeliveryReuse::Whole);
    }

    /// Each part of the answer names ITSELF when it moves, because the reason is what a
    /// person reads before deciding to re-render.
    #[test]
    fn every_difference_names_the_part_that_moved() {
        /// One named reason and the edit that produces it.
        type Case = (&'static str, fn(&mut DeliveryRecord));
        let cases: [Case; 6] = [
            ("the project changed", |record| {
                record.snapshot_digest = "other pictures".to_owned();
            }),
            ("this delivery is webm_vp9_opus", |record| {
                record.profile = "webm_vp9_opus".to_owned();
            }),
            ("written at draft quality", |record| {
                record.quality = "draft".to_owned();
            }),
            ("1280x720", |record| {
                record.width = 1280;
                record.height = 720;
            }),
            ("runs at 24/1", |record| {
                record.frame_rate_numerator = 24;
            }),
            ("encoded by h264_nvenc", |record| {
                record.encoder = Some("h264_nvenc".to_owned());
            }),
        ];
        for (expected, mutate) in cases {
            let mut changed = record();
            mutate(&mut changed);
            let answer = target().accepts(&changed);
            assert!(!answer.is_whole(), "a changed delivery was accepted");
            let reason = answer.reason().expect("a refusal has a reason");
            assert!(
                reason.contains(expected),
                "the refusal should say {expected:?}, and said {reason:?}"
            );
        }
    }

    /// The pictures are named before the encoding, because "the project changed" is the
    /// reason somebody expects and an encoder difference is the surprising one.
    #[test]
    fn the_pictures_are_named_before_the_encoding() {
        let mut changed = record();
        changed.snapshot_digest = "other pictures".to_owned();
        changed.encoder = Some("h264_nvenc".to_owned());
        let reason = target().accepts(&changed);
        let reason = reason.reason().expect("a refusal");
        assert!(
            reason.contains("the project changed"),
            "the expected reason came first: {reason}"
        );
        assert!(!reason.contains("nvenc"), "one reason is enough: {reason}");
    }

    /// An encoder the record does not name cannot be compared, and saying so is
    /// different from saying the encoders differ.
    #[test]
    fn an_encoder_that_was_never_recorded_cannot_be_vouched_for() {
        let mut changed = record();
        changed.encoder = None;
        let answer = target().accepts(&changed);
        let reason = answer.reason().expect("a refusal");
        assert!(reason.contains("does not record its encoder"), "{reason}");
    }
}

/// A delivery records the keyframe interval its encoder was given.
#[cfg(test)]
mod delivery_interval_tests {

    fn sample() -> super::DeliveryRecord {
        super::DeliveryRecord {
            schema_version: 1,
            snapshot_digest: "0000000000000000".to_owned(),
            profile: "webm".to_owned(),
            quality: "speed".to_owned(),
            encoder: Some("libvpx-vp9".to_owned()),
            width: 320,
            height: 180,
            frame_rate_numerator: 30,
            frame_rate_denominator: 1,
            keyframe_interval_frames: 30,
            content_digest: "0123456789abcdef".to_owned(),
            bytes: 1234,
            encoding: None,
        }
    }

    #[test]
    fn a_delivery_records_the_interval_its_encoder_was_given() {
        let record = super::DeliveryRecord {
            keyframe_interval_frames: 30,
            ..sample()
        };
        let encoded = serde_json::to_value(&record).expect("a record encodes");
        assert_eq!(encoded["keyframe_interval_frames"], 30);
        let decoded: super::DeliveryRecord =
            serde_json::from_value(encoded).expect("a record decodes");
        assert_eq!(decoded.keyframe_interval_frames, 30);
    }

    /// An older record without the field reads as zero, and zero is "not recorded".
    #[test]
    fn a_record_written_before_the_field_existed_reads_as_unknown() {
        let encoded = serde_json::to_value(sample()).expect("a record encodes");
        let mut object = encoded.as_object().cloned().expect("an object");
        object.remove("keyframe_interval_frames");
        let decoded: super::DeliveryRecord =
            serde_json::from_value(serde_json::Value::Object(object)).expect("a record decodes");
        assert_eq!(
            decoded.keyframe_interval_frames, 0,
            "an old record must answer `not recorded`, which is a different thing from `no keyframes`"
        );
    }
}
