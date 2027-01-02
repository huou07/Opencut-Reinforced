use crate::portable::{
    AuthoringBundle, ProjectAgentContext, ProjectAssistantSession, ProjectSessionArchive,
};
use crate::{
    AiGenerationState, AiVideoGenerationSettings, AudioBus, AudioSettings, AudioStreamMetadata,
    BlendMode, ChorusSettings, ChromaKey, ClipAnimation, ClipContent, ClipId, ClipSettings,
    ColourWheels, CompressorSettings, CornerPin, Crop, EchoSettings, EffectReference, EqSettings,
    KeyframeTrack, LinkId, LutReference, MAX_MEDIA_FORMAT_NAME_BYTES, MAX_MEDIA_FORMAT_NAMES,
    MAX_MEDIA_SOURCE_URI_BYTES, MAX_MEDIA_STREAMS, MAX_TIMELINE_CLIPS_PER_TRACK,
    MAX_TIMELINE_MARKER_LABEL_BYTES, MAX_TIMELINE_MARKERS, MAX_TIMELINE_TRACKS, MarkerId, Mask,
    MasterBus, MediaGenerationMetadata, MediaId, MediaItem, MediaMetadata, MediaSourceRef,
    MediaStreamMetadata, Opacity, OtherStreamMetadata, PitchShiftSettings, ProjectId,
    ProjectRevision, ProjectTimeline, RationalRate, RationalTime, ReverbSettings, SequenceCanvas,
    SequenceId, ShaderId, ShaderReference, ShutterInterval, TextFormatting, TimeRange,
    TimelineClip, TimelineMarker, TimelineTrack, ToneCurves, TrackId, TrackKind, TrackState,
    Transform, TransitionReference, VideoStreamMetadata, VisualSettings, VoiceEnhanceSettings,
};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;
use std::{
    collections::{HashMap, HashSet},
    error::Error,
    fmt,
    num::NonZeroU32,
    path::Path,
};

const PROJECT_FORMAT_MARKER: &str = "opencut-reinforced-project";
pub const CURRENT_PROJECT_SCHEMA_VERSION: u32 = 22;

/// Canonical persistent state for a project.
///
/// Runtime identity and editor state are intentionally not part of this value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectDocument {
    id: ProjectId,
    revision: ProjectRevision,
    name: String,
    media: Vec<MediaItem>,
    timeline: ProjectTimeline,
    /// Every sequence a compound clip in this project may name.
    ///
    /// Held once, here, rather than embedded in each clip: see
    /// [`crate::ClipContent::Compound`]. The order is the order the sequences were
    /// created in, which is what a picker shows; the encoder writes it as it stands
    /// rather than sorting, because two documents whose registries hold the same
    /// sequences in a different order are two different documents to whoever made
    /// them, and rewriting one into the other on save would reorder a list a person
    /// arranged.
    sequences: Vec<HeldSequence>,
    /// Every shader this project holds, in the order a person added them.
    ///
    /// Held once on the document rather than inside the effect that uses it, for the
    /// same reason a sequence is: a shader may be used by several clips, and copying
    /// it into each would let two clips drift apart while claiming to share one look.
    shaders: Vec<HeldShader>,
    /// The resolution and frame rate generated videos are produced at for this
    /// project. Absent on a project that never set one, which keeps its old
    /// generation behaviour (and keeps an old file byte-stable until edited).
    ai_generation: Option<AiVideoGenerationSettings>,
    /// The auto-generated, portable project summary read by an agent before it
    /// edits. Absent until a file session syncs or the user records notes.
    agent_context: Option<ProjectAgentContext>,
    /// The embedded authoring source bundle: compressed, content-addressed
    /// blobs plus a manifest of sources, relationships and unbundled media.
    authoring_bundle: Option<AuthoringBundle>,
    /// Neutral, project-scoped Assistant working history.
    assistant_sessions: Vec<ProjectAssistantSession>,
}

impl ProjectDocument {
    /// Creates a project with a new persistent ID and its initial revision.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: ProjectId::generate(),
            revision: ProjectRevision::INITIAL,
            name: name.into(),
            media: Vec::new(),
            timeline: ProjectTimeline::default(),
            sequences: Vec::new(),
            shaders: Vec::new(),
            ai_generation: None,
            agent_context: None,
            authoring_bundle: None,
            assistant_sessions: Vec::new(),
        }
    }

    /// The stored generated-video settings, when this project has set them.
    pub const fn ai_generation_settings(&self) -> Option<AiVideoGenerationSettings> {
        self.ai_generation
    }

    /// The generated-video settings a generator should use: the stored value,
    /// or the 1920×1080@30 default every surface already used.
    pub fn effective_ai_generation_settings(&self) -> AiVideoGenerationSettings {
        self.ai_generation
            .unwrap_or_else(AiVideoGenerationSettings::default_landscape)
    }

    pub(crate) fn set_ai_generation_for_command(
        &mut self,
        settings: Option<AiVideoGenerationSettings>,
        revision: ProjectRevision,
    ) {
        self.ai_generation = settings;
        self.revision = revision;
    }

    /// Canonical serialized user content for the portable context source hash.
    pub(crate) fn portable_source_payload(
        &self,
    ) -> Result<serde_json::Value, crate::PortableError> {
        let project = ProjectFileV20::from(self).project;
        serde_json::to_value(&project).map_err(|_| crate::PortableError::InvalidField)
    }

    pub(crate) fn portable_agent_context(&self) -> Option<&ProjectAgentContext> {
        self.agent_context.as_ref()
    }

    pub(crate) fn portable_authoring_bundle(&self) -> Option<&AuthoringBundle> {
        self.authoring_bundle.as_ref()
    }

    pub(crate) fn portable_assistant_sessions(&self) -> &[ProjectAssistantSession] {
        &self.assistant_sessions
    }

    pub(crate) fn set_portable_state(
        &mut self,
        bundle: Option<AuthoringBundle>,
        context: Option<ProjectAgentContext>,
    ) {
        self.authoring_bundle = bundle;
        self.agent_context = context;
    }

    pub(crate) fn set_assistant_session_for_command(
        &mut self,
        session: ProjectAssistantSession,
        revision: ProjectRevision,
    ) {
        if let Some(index) = self
            .assistant_sessions
            .iter()
            .position(|candidate| candidate.id == session.id)
        {
            self.assistant_sessions[index] = session;
        } else {
            self.assistant_sessions.push(session);
        }
        self.revision = revision;
    }

    pub(crate) fn remove_assistant_session_for_command(
        &mut self,
        session_id: &str,
        revision: ProjectRevision,
    ) {
        self.assistant_sessions
            .retain(|session| session.id != session_id);
        self.revision = revision;
    }

    pub(crate) fn set_notes_and_context_for_command(
        &mut self,
        notes: &str,
        revision: ProjectRevision,
    ) -> Result<(), crate::PortableError> {
        let mut candidate = self.clone();
        candidate.revision = revision;
        let bundle = candidate.authoring_bundle.clone();
        let context = crate::portable::build_context(&candidate, bundle.as_ref(), Some(notes))?;
        self.revision = revision;
        self.agent_context = Some(context);
        Ok(())
    }

    pub(crate) fn refresh_context_for_command(
        &mut self,
        revision: ProjectRevision,
    ) -> Result<bool, crate::PortableError> {
        let bundle = self.authoring_bundle.clone();
        let notes = self
            .agent_context
            .as_ref()
            .map(|context| context.manual_notes.clone())
            .unwrap_or_default();
        let mut candidate = self.clone();
        candidate.revision = revision;
        let context = crate::portable::build_context(&candidate, bundle.as_ref(), Some(&notes))?;
        let changed = self.agent_context.as_ref() != Some(&context);
        if changed {
            self.revision = revision;
            self.agent_context = Some(context);
        }
        Ok(changed)
    }

    pub(crate) fn set_portable_history_fields_for_command(
        &mut self,
        agent_context: Option<ProjectAgentContext>,
        authoring_bundle: Option<AuthoringBundle>,
        assistant_sessions: Vec<ProjectAssistantSession>,
        revision: ProjectRevision,
    ) {
        self.agent_context = agent_context;
        self.authoring_bundle = authoring_bundle;
        self.assistant_sessions = assistant_sessions;
        self.revision = revision;
    }

    /// Compares every generated media item with the project's current settings.
    ///
    /// A generated asset records the resolution, frame rate and configuration it
    /// was produced with, so this names the exact assets whose bytes no longer
    /// match the settings and carries the export-time warning when a generated
    /// source is slower than the sequence the edit will export.
    pub fn ai_generation_state(&self) -> AiGenerationState {
        let settings = self.ai_generation;
        let effective = self.effective_ai_generation_settings();
        let sequence_rate = self.timeline.sequence_frame_rate();
        let mut generated_assets = Vec::new();
        let mut slow_assets = Vec::new();
        for item in &self.media {
            let Some(metadata) = item.generation() else {
                continue;
            };
            let differences = metadata.differences_from(effective);
            let export_needs_regeneration = sequence_rate.is_some_and(|sequence_rate| {
                crate::rate_greater_than(sequence_rate, metadata.frame_rate)
            });
            if export_needs_regeneration {
                slow_assets.push(format!(
                    "{}×{} at {}/{}",
                    metadata.width,
                    metadata.height,
                    metadata.frame_rate.numerator(),
                    metadata.frame_rate.denominator()
                ));
            }
            generated_assets.push(crate::GeneratedAssetState {
                media_id: item.id(),
                kind: metadata.kind,
                source: metadata.source.clone(),
                width: metadata.width,
                height: metadata.height,
                frame_rate: metadata.frame_rate,
                settings: metadata.settings,
                compatible: differences.is_empty(),
                differences: differences.into_iter().map(str::to_owned).collect(),
                export_needs_regeneration,
            });
        }
        let export_warning = (!slow_assets.is_empty()).then(|| {
            let sequence = sequence_rate
                .map(|rate| format!("{}/{}", rate.numerator(), rate.denominator()))
                .unwrap_or_default();
            format!(
                "{} generated video source(s) (e.g. {}) were rendered below the sequence's \
                 {sequence} fps. Exporting now repeats frames; regenerate them at the sequence \
                 frame rate to get motion at that rate.",
                slow_assets.len(),
                slow_assets[0]
            )
        });
        AiGenerationState {
            settings,
            effective,
            generated_assets,
            export_warning,
        }
    }

    /// User-visible content equality, ignoring automatically generated portable
    /// metadata (context markdown/bundle). Used for dirty checks and recovery
    /// comparison so opening or saving a synced project is not mistaken for an edit.
    pub fn same_user_content(&self, other: &Self) -> bool {
        self.id == other.id
            && self.name == other.name
            && self.media == other.media
            && self.timeline == other.timeline
            && self.sequences == other.sequences
            && self.shaders == other.shaders
            && self.ai_generation == other.ai_generation
            && self.assistant_sessions == other.assistant_sessions
            && self
                .agent_context
                .as_ref()
                .map(|context| context.manual_notes.as_str())
                .unwrap_or("")
                == other
                    .agent_context
                    .as_ref()
                    .map(|context| context.manual_notes.as_str())
                    .unwrap_or("")
    }

    /// A digest of the user-visible content that [`Self::same_user_content`]
    /// compares, without the revision counter.
    ///
    /// The recovery sidecar schema 2 records this instead of a second copy of
    /// the base document: `same_user_content` ignores the authoring bundle and
    /// the generated context — the parts that make a project file large — so
    /// the base can be identified by its digest without storing it twice. Every
    /// field `same_user_content` reads is hashed (length-prefixed, each
    /// serialised by the same serde encoder the `.orproj` uses), and nothing
    /// else is.
    pub fn user_content_digest(&self) -> Result<String, ProjectCodecError> {
        use sha2::{Digest, Sha256};
        fn feed<T: Serialize>(hasher: &mut Sha256, value: &T) -> Result<(), ProjectCodecError> {
            let bytes =
                serde_json::to_vec(value).map_err(|_| ProjectCodecError::SerializationFailure)?;
            hasher.update((bytes.len() as u64).to_le_bytes());
            hasher.update(&bytes);
            Ok(())
        }
        let mut hasher = Sha256::new();
        // The wire forms the file encoder writes, minus the revision counter and
        // the portable fields (`ProjectStateV12` holds media/timeline/sequences/
        // shaders/ai_generation; `same_user_content` compares those plus the
        // id, name, sessions and manual notes).
        let wire = ProjectFileV20::from(self).project;
        feed(&mut hasher, &wire.id)?;
        feed(&mut hasher, &wire.name)?;
        feed(&mut hasher, &wire.media)?;
        feed(&mut hasher, &wire.timeline)?;
        feed(&mut hasher, &wire.sequences)?;
        feed(&mut hasher, &wire.shaders)?;
        feed(&mut hasher, &wire.ai_generation)?;
        feed(&mut hasher, &self.assistant_sessions)?;
        let notes = self
            .agent_context
            .as_ref()
            .map(|context| context.manual_notes.as_str())
            .unwrap_or("");
        feed(&mut hasher, &notes)?;
        Ok(crate::digest::hex_lower(&hasher.finalize()))
    }

    pub const fn id(&self) -> ProjectId {
        self.id
    }

    pub const fn revision(&self) -> ProjectRevision {
        self.revision
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn media_items(&self) -> &[MediaItem] {
        &self.media
    }

    /// Resolves project-relative media sources against the folder holding the
    /// `.orproj`. Called when a file is read so every live surface and decoder
    /// sees ordinary absolute `FileUri` references.
    pub(crate) fn resolve_project_media_sources(
        &mut self,
        project_dir: &Path,
    ) -> Result<(), crate::MediaMetadataValidationError> {
        let mut updates = Vec::new();
        for (index, item) in self.media.iter().enumerate() {
            if !matches!(item.source(), MediaSourceRef::ProjectFile { .. }) {
                continue;
            }
            let path = item
                .source()
                .resolve_path(project_dir)
                .ok_or(crate::MediaMetadataValidationError::Invalid)?;
            let source = MediaSourceRef::from_file_path(&path)
                .map_err(|_| crate::MediaMetadataValidationError::Invalid)?;
            updates.push((index, source));
        }
        for (index, source) in updates {
            let item = self.media[index].clone().with_source(source)?;
            self.media[index] = item;
        }
        Ok(())
    }

    /// A copy whose project-owned media sources are written as relative
    /// `project_file` references, so the saved `.orproj` names no absolute
    /// machine path.
    pub(crate) fn project_media_for_storage(
        &self,
        project_dir: &Path,
    ) -> Result<Self, crate::MediaMetadataValidationError> {
        let mut stored = self.clone();
        for item in &mut stored.media {
            if !matches!(item.source(), MediaSourceRef::FileUri { .. }) {
                continue;
            }
            let Some(relative) = item.project_owned_media_relative_path(project_dir) else {
                continue;
            };
            let source = MediaSourceRef::project_file(relative)
                .map_err(|_| crate::MediaMetadataValidationError::Invalid)?;
            *item = item.clone().with_source(source)?;
        }
        Ok(stored)
    }

    pub fn timeline(&self) -> &ProjectTimeline {
        &self.timeline
    }

    /// Every sequence a compound clip in this project may name, in creation order.
    pub fn sequences(&self) -> &[HeldSequence] {
        &self.sequences
    }

    /// The sequence with this id, if the project holds one.
    pub fn sequence(&self, id: SequenceId) -> Option<&HeldSequence> {
        self.sequences.iter().find(|sequence| sequence.id == id)
    }

    /// Every shader this project holds, in the order a person added them.
    pub fn shaders(&self) -> &[HeldShader] {
        &self.shaders
    }

    /// The shader with this id, if the project holds one.
    pub fn shader(&self, id: ShaderId) -> Option<&HeldShader> {
        self.shaders.iter().find(|shader| shader.id == id)
    }

    /// Replaces the shader list for a command that already staged its history.
    ///
    /// Used by the shader commands (`timeline.shader.create` and friends). Until they
    /// land it is exercised only through the document's own construction, which is why
    /// it is allowed to be unused here rather than removed: the command path is the next
    /// slice of this row, and a setter that exists is a setter a command can use.
    #[allow(dead_code)]
    pub(crate) fn set_shaders_for_command(
        &mut self,
        shaders: Vec<HeldShader>,
        revision: ProjectRevision,
    ) {
        self.shaders = shaders;
        self.revision = revision;
    }

    /// A copy of this project under a new identity, for a content branch.
    ///
    /// The copy keeps the name it is given, the media library and the whole
    /// timeline — a branch that dropped its content would not be a branch of
    /// anything — and takes a **fresh** `ProjectId` and the initial revision.
    ///
    /// The fresh identity is the load-bearing part. Two files sharing one
    /// `ProjectId` would be a workspace with two projects claiming to be the same
    /// project: the manifest refuses that, and every runtime check that compares a
    /// command's project id to the session's would be answering a question about
    /// the wrong file. A fork is a new project that remembers where it came from,
    /// and the memory lives in the workspace manifest's `forked_from`, not here —
    /// because a project file has to stay openable on its own, with no workspace
    /// around it.
    ///
    /// Revision starts at the initial value for the same reason: the branch's
    /// history is its own, and a revision number carried over from the parent
    /// would make an optimistic-concurrency check accept a stale edit.
    pub fn forked_as(&self, name: impl Into<String>) -> Self {
        Self {
            id: ProjectId::generate(),
            revision: ProjectRevision::INITIAL,
            name: name.into(),
            media: self.media.clone(),
            timeline: self.timeline.clone(),
            sequences: self.sequences.clone(),
            shaders: self.shaders.clone(),
            ai_generation: self.ai_generation,
            agent_context: self.agent_context.clone(),
            authoring_bundle: self.authoring_bundle.clone(),
            assistant_sessions: self.assistant_sessions.clone(),
        }
    }

    /// Refuses a sequence registry that does not describe what the timeline draws.
    ///
    /// Three things are checked, all of them about the registry rather than about a
    /// clip: ids are unique, names are present, and every reference from the root
    /// resolves and terminates. The walk starts at the ROOT timeline, so a sequence
    /// nothing names is still validated as a timeline but cannot hide a cycle —
    /// a cycle among unreferenced sequences is not reachable by a render, and
    /// refusing it would make an inert row un-editable for no gain.
    fn validate_sequences(&self) -> Result<(), crate::timeline::TimelineValidationError> {
        self.validate_sequence_registry(&self.sequences)
    }

    /// Validates a sequence registry that is about to replace this one.
    ///
    /// Takes the list rather than reading `self.sequences`, because a command that
    /// edits inside a sequence has the edited list in hand and must prove it sound
    /// BEFORE it is installed: validating after the fact would mean a refused edit
    /// had already happened.
    pub(crate) fn validate_sequence_registry(
        &self,
        sequences: &[HeldSequence],
    ) -> Result<(), crate::timeline::TimelineValidationError> {
        let mut ids = HashSet::with_capacity(sequences.len());
        for sequence in sequences {
            if sequence.name.trim().is_empty() || !ids.insert(sequence.id) {
                return Err(crate::timeline::TimelineValidationError);
            }
            sequence.timeline.validate(&self.media)?;
            // A held sequence may not state an output stage or channels of its own.
            //
            // Its sound is FLATTENED into the timeline that draws it, so the OUTER programme's
            // master applies once and a bus a track inside the sequence names is looked up in
            // the OUTER programme. A sequence with its own master would therefore sound like one
            // without, and a sequence with its own bus would send into nothing — both silently.
            //
            // Checked HERE rather than in the compound walk, because this loop is the only place
            // that knows a timeline is held: the walk is also called for the ROOT, which must be
            // allowed both. Refused rather than ignored, because an ignored value is the failure
            // shape this seam keeps paying for — somebody opens the file, sees `-600`, and cannot
            // tell whether it is applied.
            if !sequence.timeline.master().is_unity() || !sequence.timeline.buses().is_empty() {
                return Err(crate::timeline::TimelineValidationError);
            }
        }
        let by_id: HashMap<SequenceId, &ProjectTimeline> = sequences
            .iter()
            .map(|sequence| (sequence.id, &sequence.timeline))
            .collect();
        // Every sequence is walked from ITSELF, not only from the root.
        //
        // A walk that starts at the root reaches only the sequences some clip draws, so
        // a cycle nobody references yet was never seen — fine while the registry could
        // only be written whole, wrong now that a sequence's own timeline is editable:
        // `A` may be filled with a clip naming `A` before any compound clip draws `A`,
        // and the cycle would only surface later, on an unrelated edit or on save.
        for sequence in sequences {
            sequence
                .timeline
                .validate_compound_references(&by_id, 0, &mut Vec::new())?;
        }
        self.timeline
            .validate_compound_references(&by_id, 0, &mut Vec::new())
    }

    /// Replaces the sequence registry from the validated command path.
    pub(crate) fn set_sequences_for_command(
        &mut self,
        sequences: Vec<HeldSequence>,
        revision: ProjectRevision,
    ) {
        self.sequences = sequences;
        self.revision = revision;
    }

    /// Puts `timeline` in the root slot and answers the timeline it displaced.
    ///
    /// The scoped sequence command runs an ordinary timeline command against a held
    /// sequence by presenting that sequence's timeline as the project's own, so one
    /// dispatch table and one set of validation rules serve both levels. It is a swap
    /// rather than a copy because the root must come back exactly as it went out.
    ///
    /// The revision is deliberately untouched: swapping which timeline the command
    /// path can see is not itself a change to the document.
    pub(crate) fn swap_timeline_for_command(
        &mut self,
        timeline: ProjectTimeline,
    ) -> ProjectTimeline {
        std::mem::replace(&mut self.timeline, timeline)
    }

    /// Restores the revision after a scope that ran handlers against a swapped timeline.
    ///
    /// Those handlers bump the revision as usual, but the edit they made is not in the
    /// root document yet, so the bump belongs to the single change the wrapper reports
    /// rather than to each inner step.
    pub(crate) fn set_revision_for_command(&mut self, revision: ProjectRevision) {
        self.revision = revision;
    }

    #[cfg(test)]
    pub(crate) fn set_timeline_for_test(&mut self, timeline: ProjectTimeline) {
        self.timeline = timeline;
    }

    /// Applies the fully validated rename mutation from the application command path.
    pub(crate) fn rename_for_command(&mut self, name: String, revision: ProjectRevision) {
        self.name = name;
        self.revision = revision;
    }

    pub(crate) fn set_sequence_frame_rate_for_command(
        &mut self,
        sequence_frame_rate: Option<RationalRate>,
        revision: ProjectRevision,
    ) {
        self.timeline
            .set_sequence_frame_rate_for_command(sequence_frame_rate);
        self.revision = revision;
    }

    pub(crate) fn set_buses_for_command(
        &mut self,
        buses: Vec<crate::AudioBus>,
        revision: crate::ProjectRevision,
    ) {
        self.revision = revision;
        self.timeline.set_buses_for_command(buses);
    }

    pub(crate) fn set_master_for_command(
        &mut self,
        master: MasterBus,
        after_revision: ProjectRevision,
    ) {
        self.revision = after_revision;
        self.timeline.set_master_for_command(master);
    }

    pub(crate) fn set_sequence_canvas_for_command(
        &mut self,
        sequence_canvas: Option<SequenceCanvas>,
        revision: ProjectRevision,
    ) {
        self.timeline
            .set_sequence_canvas_for_command(sequence_canvas);
        self.revision = revision;
    }

    pub(crate) fn set_shutter_for_command(
        &mut self,
        shutter: ShutterInterval,
        revision: ProjectRevision,
    ) {
        self.timeline.set_shutter_for_command(shutter);
        self.revision = revision;
    }

    pub(crate) fn try_reserve_media_items(
        &mut self,
        additional: usize,
    ) -> Result<(), std::collections::TryReserveError> {
        self.media.try_reserve(additional)
    }

    /// Inserts a validated library item at an index checked by the command path.
    pub(crate) fn insert_media_for_command(
        &mut self,
        item: MediaItem,
        index: usize,
        revision: ProjectRevision,
    ) {
        self.media.insert(index, item);
        self.revision = revision;
    }

    /// Removes an item at an index checked by the command path.
    pub(crate) fn remove_media_for_command(
        &mut self,
        index: usize,
        revision: ProjectRevision,
    ) -> MediaItem {
        let item = self.media.remove(index);
        self.revision = revision;
        item
    }

    /// Replaces a media source and its probed metadata at an index checked by the command path.
    pub(crate) fn replace_media_for_command(
        &mut self,
        index: usize,
        item: MediaItem,
        revision: ProjectRevision,
    ) {
        self.media[index] = item;
        self.revision = revision;
    }

    pub(crate) fn try_reserve_timeline_tracks(
        &mut self,
        additional: usize,
    ) -> Result<(), std::collections::TryReserveError> {
        self.timeline.try_reserve_tracks(additional)
    }

    pub(crate) fn try_reserve_timeline_track_clips(
        &mut self,
        track_index: usize,
        additional: usize,
    ) -> Result<(), std::collections::TryReserveError> {
        self.timeline
            .try_reserve_track_clips(track_index, additional)
    }

    pub(crate) fn try_reserve_timeline_markers(
        &mut self,
        additional: usize,
    ) -> Result<(), std::collections::TryReserveError> {
        self.timeline.try_reserve_markers(additional)
    }

    pub(crate) fn insert_timeline_track_for_command(
        &mut self,
        index: usize,
        track: TimelineTrack,
        revision: ProjectRevision,
    ) {
        self.timeline.insert_track_for_command(index, track);
        self.revision = revision;
    }

    pub(crate) fn remove_timeline_track_for_command(
        &mut self,
        index: usize,
        revision: ProjectRevision,
    ) -> TimelineTrack {
        let track = self.timeline.remove_track_for_command(index);
        self.revision = revision;
        track
    }

    pub(crate) fn set_timeline_track_state_for_command(
        &mut self,
        index: usize,
        state: TrackState,
        revision: ProjectRevision,
    ) {
        self.timeline.set_track_state_for_command(index, state);
        self.revision = revision;
    }

    pub(crate) fn insert_timeline_clip_for_command(
        &mut self,
        track_index: usize,
        index: usize,
        clip: TimelineClip,
        revision: ProjectRevision,
    ) {
        self.timeline
            .insert_clip_for_command(track_index, index, clip);
        self.revision = revision;
    }

    pub(crate) fn remove_timeline_clip_for_command(
        &mut self,
        track_index: usize,
        index: usize,
        revision: ProjectRevision,
    ) -> TimelineClip {
        let clip = self.timeline.remove_clip_for_command(track_index, index);
        self.revision = revision;
        clip
    }

    pub(crate) fn replace_timeline_clip_for_command(
        &mut self,
        track_index: usize,
        index: usize,
        clip: TimelineClip,
        revision: ProjectRevision,
    ) {
        self.timeline
            .replace_clip_for_command(track_index, index, clip);
        self.revision = revision;
    }

    pub(crate) fn move_timeline_track_for_command(
        &mut self,
        from_index: usize,
        to_index: usize,
        revision: ProjectRevision,
    ) {
        self.timeline.move_track_for_command(from_index, to_index);
        self.revision = revision;
    }

    pub(crate) fn replace_timeline_track_clips_for_command(
        &mut self,
        track_index: usize,
        clips: Vec<TimelineClip>,
        revision: ProjectRevision,
    ) {
        self.timeline
            .replace_track_clips_for_command(track_index, clips);
        self.revision = revision;
    }

    pub(crate) fn move_timeline_clip_for_command(
        &mut self,
        from_track_index: usize,
        from_index: usize,
        to_track_index: usize,
        to_index: usize,
        timeline_start: RationalTime,
        revision: ProjectRevision,
    ) {
        let clip = self
            .timeline
            .remove_clip_for_command(from_track_index, from_index)
            .with_timeline_start_for_command(timeline_start);
        self.timeline
            .insert_clip_for_command(to_track_index, to_index, clip);
        self.revision = revision;
    }

    pub(crate) fn insert_timeline_marker_for_command(
        &mut self,
        index: usize,
        marker: TimelineMarker,
        revision: ProjectRevision,
    ) {
        self.timeline.insert_marker_for_command(index, marker);
        self.revision = revision;
    }

    pub(crate) fn remove_timeline_marker_for_command(
        &mut self,
        index: usize,
        revision: ProjectRevision,
    ) -> TimelineMarker {
        let marker = self.timeline.remove_marker_for_command(index);
        self.revision = revision;
        marker
    }

    pub(crate) fn replace_timeline_marker_for_command(
        &mut self,
        index: usize,
        marker: TimelineMarker,
        revision: ProjectRevision,
    ) {
        self.timeline.replace_marker_for_command(index, marker);
        self.revision = revision;
    }

    pub(crate) fn move_timeline_marker_for_command(
        &mut self,
        from_index: usize,
        to_index: usize,
        timeline_time: RationalTime,
        revision: ProjectRevision,
    ) {
        let marker = self
            .timeline
            .remove_marker_for_command(from_index)
            .with_timeline_time_for_command(timeline_time);
        self.timeline.insert_marker_for_command(to_index, marker);
        self.revision = revision;
    }

    fn from_v1(project: ProjectStateV1) -> Self {
        Self {
            id: project.id,
            revision: project.revision,
            name: project.name,
            media: Vec::new(),
            timeline: ProjectTimeline::default(),
            sequences: Vec::new(),
            shaders: Vec::new(),
            ai_generation: None,
            agent_context: None,
            authoring_bundle: None,
            assistant_sessions: Vec::new(),
        }
    }

    fn from_v2(project: ProjectStateV2) -> Result<Self, ProjectCodecError> {
        let media = decode_media_library(project.media, ProjectCodecError::InvalidV2Data)?;
        Ok(Self {
            id: project.id,
            revision: project.revision,
            name: project.name,
            media,
            timeline: ProjectTimeline::default(),
            sequences: Vec::new(),
            shaders: Vec::new(),
            ai_generation: None,
            agent_context: None,
            authoring_bundle: None,
            assistant_sessions: Vec::new(),
        })
    }

    fn from_v3(project: ProjectStateV3) -> Result<Self, ProjectCodecError> {
        let media = decode_media_library(project.media, ProjectCodecError::InvalidV3Data)?;
        let timeline = project
            .timeline
            .into_domain(&media)
            .map_err(|_| ProjectCodecError::InvalidV3Data)?;
        Ok(Self {
            id: project.id,
            revision: project.revision,
            name: project.name,
            media,
            timeline,
            sequences: Vec::new(),
            shaders: Vec::new(),
            ai_generation: None,
            agent_context: None,
            authoring_bundle: None,
            assistant_sessions: Vec::new(),
        })
    }

    fn from_v4(project: ProjectStateV4) -> Result<Self, ProjectCodecError> {
        let media = decode_media_library(project.media, ProjectCodecError::InvalidV4Data)?;
        let timeline = project
            .timeline
            .into_domain(&media)
            .map_err(|_| ProjectCodecError::InvalidV4Data)?;
        Ok(Self {
            id: project.id,
            revision: project.revision,
            name: project.name,
            media,
            timeline,
            sequences: Vec::new(),
            shaders: Vec::new(),
            ai_generation: None,
            agent_context: None,
            authoring_bundle: None,
            assistant_sessions: Vec::new(),
        })
    }

    fn from_v5(project: ProjectStateV5) -> Result<Self, ProjectCodecError> {
        let media = decode_media_library(project.media, ProjectCodecError::InvalidV5Data)?;
        let timeline = project
            .timeline
            .into_domain(&media)
            .map_err(|_| ProjectCodecError::InvalidV5Data)?;
        Ok(Self {
            id: project.id,
            revision: project.revision,
            name: project.name,
            media,
            timeline,
            sequences: Vec::new(),
            shaders: Vec::new(),
            ai_generation: None,
            agent_context: None,
            authoring_bundle: None,
            assistant_sessions: Vec::new(),
        })
    }

    fn from_v6(project: ProjectStateV6) -> Result<Self, ProjectCodecError> {
        let media = decode_media_library(project.media, ProjectCodecError::InvalidV6Data)?;
        let timeline = project
            .timeline
            .into_domain(&media)
            .map_err(|_| ProjectCodecError::InvalidV6Data)?;
        Ok(Self {
            id: project.id,
            revision: project.revision,
            name: project.name,
            media,
            timeline,
            sequences: Vec::new(),
            shaders: Vec::new(),
            ai_generation: None,
            agent_context: None,
            authoring_bundle: None,
            assistant_sessions: Vec::new(),
        })
    }

    fn from_v7(project: ProjectStateV7) -> Result<Self, ProjectCodecError> {
        Self::from_v7_state(project, ProjectCodecError::InvalidV7Data)
    }

    fn from_v8(project: ProjectStateV7) -> Result<Self, ProjectCodecError> {
        Self::from_v7_state(project, ProjectCodecError::InvalidV8Data)
    }

    fn from_v9(project: ProjectStateV8) -> Result<Self, ProjectCodecError> {
        let media = decode_media_library_v7(project.media, ProjectCodecError::InvalidV9Data)?;
        let timeline = project
            .timeline
            .into_domain(&media)
            .map_err(|_| ProjectCodecError::InvalidV9Data)?;
        Ok(Self {
            id: project.id,
            revision: project.revision,
            name: project.name,
            media,
            timeline,
            sequences: Vec::new(),
            shaders: Vec::new(),
            ai_generation: None,
            agent_context: None,
            authoring_bundle: None,
            assistant_sessions: Vec::new(),
        })
    }

    fn from_v10(project: ProjectStateV8) -> Result<Self, ProjectCodecError> {
        let media = decode_media_library_v7(project.media, ProjectCodecError::InvalidV10Data)?;
        let timeline = project
            .timeline
            .into_domain(&media)
            .map_err(|_| ProjectCodecError::InvalidV10Data)?;
        Ok(Self {
            id: project.id,
            revision: project.revision,
            name: project.name,
            media,
            timeline,
            sequences: Vec::new(),
            shaders: Vec::new(),
            ai_generation: None,
            agent_context: None,
            authoring_bundle: None,
            assistant_sessions: Vec::new(),
        })
    }

    fn from_v11(project: ProjectStateV8) -> Result<Self, ProjectCodecError> {
        let media = decode_media_library_v7(project.media, ProjectCodecError::InvalidV11Data)?;
        let timeline = project
            .timeline
            .into_domain(&media)
            .map_err(|_| ProjectCodecError::InvalidV11Data)?;
        Ok(Self {
            id: project.id,
            revision: project.revision,
            name: project.name,
            media,
            timeline,
            sequences: Vec::new(),
            shaders: Vec::new(),
            ai_generation: None,
            agent_context: None,
            authoring_bundle: None,
            assistant_sessions: Vec::new(),
        })
    }

    /// Version 12's payload is version 11's: every field the compositing rounds
    /// added is `serde(default)`, so a version 11 file opens as a version 12 one and
    /// the number only records which build wrote it.
    fn from_v12(project: ProjectStateV8) -> Result<Self, ProjectCodecError> {
        let media = decode_media_library_v7(project.media, ProjectCodecError::InvalidV12Data)?;
        let timeline = project
            .timeline
            .into_domain(&media)
            .map_err(|_| ProjectCodecError::InvalidV12Data)?;
        Ok(Self {
            id: project.id,
            revision: project.revision,
            name: project.name,
            media,
            timeline,
            sequences: Vec::new(),
            shaders: Vec::new(),
            ai_generation: None,
            agent_context: None,
            authoring_bundle: None,
            assistant_sessions: Vec::new(),
        })
    }

    /// Version 13's payload is version 12's plus an optional asset id on a media
    /// item, so a version 12 file opens as a version 13 one with no asset recorded.
    fn from_v13(project: ProjectStateV8) -> Result<Self, ProjectCodecError> {
        let media = decode_media_library_v7(project.media, ProjectCodecError::InvalidV13Data)?;
        let timeline = project
            .timeline
            .into_domain(&media)
            .map_err(|_| ProjectCodecError::InvalidV13Data)?;
        Ok(Self {
            id: project.id,
            revision: project.revision,
            name: project.name,
            media,
            timeline,
            sequences: Vec::new(),
            shaders: Vec::new(),
            ai_generation: None,
            agent_context: None,
            authoring_bundle: None,
            assistant_sessions: Vec::new(),
        })
    }

    /// Version 14's payload means the same thing as version 13's.
    ///
    /// It is a separate step rather than a shared one because the two differ in
    /// WHICH refusal they name: an effect row that will not parse in a version 14
    /// file is a version 14 problem, and reporting it as "version 13 data is
    /// invalid" is the same defect as naming the wrong kind of thing.
    fn from_v16(project: ProjectStateV10) -> Result<Self, ProjectCodecError> {
        // The version 15 reader names a version 15 failure, and every failure it can
        // report here was reached from a version 16 FILE. Reporting "version 15 data
        // is invalid" to someone who opened a version 16 document would name a version
        // they never wrote, so the failure is renamed at the seam. This was a real
        // defect the lanes caught: four damage lanes named the older version.
        let mut document = Self::from_v15(ProjectStateV9 {
            id: project.id,
            revision: project.revision,
            name: project.name,
            media: project.media,
            timeline: project.timeline,
            sequences: project.sequences,
        })
        .map_err(|_| ProjectCodecError::InvalidV16Data)?;
        let mut seen = std::collections::HashSet::with_capacity(project.shaders.len());
        let mut shaders = Vec::with_capacity(project.shaders.len());
        for shader in project.shaders {
            if !seen.insert(shader.id) {
                return Err(ProjectCodecError::InvalidV16Data);
            }
            // The document keeps the source as it stands and checks only what it can
            // check without a shader compiler: what a person WROTE is not this layer's
            // judgement, but an empty or oversized source is not a shader at all.
            let held = HeldShader::new(shader.id, shader.name, shader.source)
                .ok_or(ProjectCodecError::InvalidV16Data)?;
            shaders.push(held);
        }
        if shaders.len() > crate::MAX_HELD_SHADERS {
            return Err(ProjectCodecError::InvalidV16Data);
        }
        document.shaders = shaders;
        Ok(document)
    }

    /// Version 17's payload means what version 16's means, and names its own
    /// failures: the layer-level shader is a version 17 field, so a shader that
    /// cannot be held is a version 17 problem.
    fn from_v17(project: ProjectStateV11) -> Result<Self, ProjectCodecError> {
        Self::from_v16(ProjectStateV10 {
            id: project.id,
            revision: project.revision,
            name: project.name,
            media: project.media,
            timeline: project.timeline,
            sequences: project.sequences,
            shaders: project.shaders,
        })
        .map_err(|_| ProjectCodecError::InvalidV17Data)
    }

    /// Version 18 adds live 3D scene media sources; its payload shape is version
    /// 17's with the new media source variant handled by the shared media decoder.
    fn from_v18(project: ProjectStateV11) -> Result<Self, ProjectCodecError> {
        Self::from_v16(ProjectStateV10 {
            id: project.id,
            revision: project.revision,
            name: project.name,
            media: project.media,
            timeline: project.timeline,
            sequences: project.sequences,
            shaders: project.shaders,
        })
        .map_err(|_| ProjectCodecError::InvalidV18Data)
    }

    fn from_v19(project: ProjectStateV11) -> Result<Self, ProjectCodecError> {
        Self::from_v16(ProjectStateV10 {
            id: project.id,
            revision: project.revision,
            name: project.name,
            media: project.media,
            timeline: project.timeline,
            sequences: project.sequences,
            shaders: project.shaders,
        })
        .map_err(|_| ProjectCodecError::InvalidV19Data)
    }

    /// Version 20 adds the project-level AI video generation settings and the
    /// per-media generation metadata; both are optional, so a version 19 project
    /// opens unchanged with neither recorded.
    fn from_v20(project: ProjectStateV12) -> Result<Self, ProjectCodecError> {
        if project
            .ai_generation
            .is_some_and(|settings| !settings.is_valid())
        {
            return Err(ProjectCodecError::InvalidV20Data);
        }
        let mut document = Self::from_v16(ProjectStateV10 {
            id: project.id,
            revision: project.revision,
            name: project.name,
            media: project.media,
            timeline: project.timeline,
            sequences: project.sequences,
            shaders: project.shaders,
        })
        .map_err(|_| ProjectCodecError::InvalidV20Data)?;
        document.ai_generation = project.ai_generation;
        Ok(document)
    }

    /// Version 21 adds the portable authoring bundle, agent context and neutral
    /// Assistant session archive. They are validated here because a bundle can
    /// describe paths or sizes that no renderer should be asked to trust.
    fn from_v21(project: ProjectStateV13) -> Result<Self, ProjectCodecError> {
        if let Some(context) = &project.agent_context
            && context.validate().is_err()
        {
            return Err(ProjectCodecError::InvalidV21Data);
        }
        if let Some(bundle) = &project.authoring_bundle
            && bundle.validate().is_err()
        {
            return Err(ProjectCodecError::InvalidV21Data);
        }
        let assistant_sessions = match project.assistant_sessions {
            Some(archive) => archive
                .decode()
                .map_err(|_| ProjectCodecError::InvalidV21Data)?,
            None => Vec::new(),
        };
        let mut document = Self::from_v20(ProjectStateV12 {
            id: project.id,
            revision: project.revision,
            name: project.name,
            media: project.media,
            timeline: project.timeline,
            sequences: project.sequences,
            shaders: project.shaders,
            ai_generation: project.ai_generation,
        })
        .map_err(|_| ProjectCodecError::InvalidV21Data)?;
        document.agent_context = project.agent_context;
        document.authoring_bundle = project.authoring_bundle;
        document.assistant_sessions = assistant_sessions;
        Ok(document)
    }

    fn from_v15(project: ProjectStateV9) -> Result<Self, ProjectCodecError> {
        let media = decode_media_library_v7(project.media, ProjectCodecError::InvalidV15Data)?;
        let timeline = project
            .timeline
            .into_domain(&media)
            .map_err(|_| ProjectCodecError::InvalidV15Data)?;
        let mut sequences = HashMap::with_capacity(project.sequences.len());
        let mut held = Vec::with_capacity(project.sequences.len());
        for sequence in project.sequences {
            if sequence.name.trim().is_empty() {
                return Err(ProjectCodecError::InvalidV15Data);
            }
            let inner = sequence
                .timeline
                .into_domain(&media)
                .map_err(|_| ProjectCodecError::InvalidV15Data)?;
            if sequences.insert(sequence.id, ()).is_some() {
                return Err(ProjectCodecError::InvalidV15Data);
            }
            held.push(HeldSequence {
                id: sequence.id,
                name: sequence.name,
                timeline: inner,
            });
        }
        let by_id: HashMap<SequenceId, &ProjectTimeline> = held
            .iter()
            .map(|sequence| (sequence.id, &sequence.timeline))
            .collect();
        // The registry lives on the DOCUMENT, once, rather than being copied into
        // each timeline: a nested sequence is resolved against the same list whether
        // it is named from the root or from three levels down.
        // Each sequence is validated as a timeline in its own right before its
        // references are walked, so a dangling reference is reported as the
        // reference it is rather than as a property of the parent that names it.
        for sequence in &held {
            sequence
                .timeline
                .validate(&media)
                .map_err(|_| ProjectCodecError::InvalidV15Data)?;
        }
        let mut visiting = Vec::new();
        timeline
            .validate_compound_references(&by_id, 0, &mut visiting)
            .map_err(|_| ProjectCodecError::InvalidV15Data)?;
        Ok(Self {
            id: project.id,
            revision: project.revision,
            name: project.name,
            media,
            timeline,
            sequences: held,
            // Version 15 has no shaders field, so a file of that version holds none.
            shaders: Vec::new(),
            ai_generation: None,
            agent_context: None,
            authoring_bundle: None,
            assistant_sessions: Vec::new(),
        })
    }

    fn from_v14(project: ProjectStateV8) -> Result<Self, ProjectCodecError> {
        let media = decode_media_library_v7(project.media, ProjectCodecError::InvalidV14Data)?;
        let timeline = project
            .timeline
            .into_domain(&media)
            .map_err(|_| ProjectCodecError::InvalidV14Data)?;
        Ok(Self {
            id: project.id,
            revision: project.revision,
            name: project.name,
            media,
            timeline,
            sequences: Vec::new(),
            shaders: Vec::new(),
            ai_generation: None,
            agent_context: None,
            authoring_bundle: None,
            assistant_sessions: Vec::new(),
        })
    }

    fn from_v7_state(
        project: ProjectStateV7,
        invalid_data: ProjectCodecError,
    ) -> Result<Self, ProjectCodecError> {
        let media = decode_media_library_v7(project.media, invalid_data.clone())?;
        let timeline = project
            .timeline
            .into_domain(&media)
            .map_err(|_| invalid_data)?;
        Ok(Self {
            id: project.id,
            revision: project.revision,
            name: project.name,
            media,
            timeline,
            sequences: Vec::new(),
            shaders: Vec::new(),
            ai_generation: None,
            agent_context: None,
            authoring_bundle: None,
            assistant_sessions: Vec::new(),
        })
    }
}

fn decode_media_library(
    items: Vec<MediaItemV2>,
    invalid_data: ProjectCodecError,
) -> Result<Vec<MediaItem>, ProjectCodecError> {
    let mut media = Vec::with_capacity(items.len());
    for item in items {
        let source = match item.source {
            MediaSourceRefV2::LocalFile { uri } => {
                MediaSourceRef::local_file(uri).map_err(|_| invalid_data.clone())?
            }
        };
        media.push(
            MediaItem::new(item.id, source, item.metadata.into_domain())
                .map_err(|_| invalid_data.clone())?,
        );
    }
    validate_media_library(&media, invalid_data)?;
    Ok(media)
}

fn decode_media_library_v7(
    items: Vec<MediaItemV7>,
    invalid_data: ProjectCodecError,
) -> Result<Vec<MediaItem>, ProjectCodecError> {
    let mut media = Vec::with_capacity(items.len());
    for item in items {
        let metadata = item.metadata.into_domain();
        let mut decoded =
            MediaItem::new(item.id, item.source, metadata).map_err(|_| invalid_data.clone())?;
        if let Some(asset_id) = item.asset_id {
            decoded = decoded
                .with_asset_id(&asset_id)
                .map_err(|_| invalid_data.clone())?;
        }
        if let Some(generation) = item.generation {
            decoded = decoded
                .with_generation(Some(generation))
                .map_err(|_| invalid_data.clone())?;
        }
        if let Some(credit) = item.credit {
            decoded = decoded
                .with_credit(Some(credit))
                .map_err(|_| invalid_data.clone())?;
        }
        media.push(decoded);
    }
    validate_media_library(&media, invalid_data)?;
    Ok(media)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFileV1 {
    format: String,
    schema_version: u32,
    project: ProjectStateV1,
}

#[derive(Deserialize)]
struct ProjectEnvelopeProbe<'a> {
    #[serde(borrow)]
    format: Option<&'a RawValue>,
    #[serde(borrow)]
    schema_version: Option<&'a RawValue>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectStateV1 {
    id: ProjectId,
    revision: ProjectRevision,
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFileV2 {
    format: String,
    schema_version: u32,
    project: ProjectStateV2,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectStateV2 {
    id: ProjectId,
    revision: ProjectRevision,
    name: String,
    media: Vec<MediaItemV2>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFileV3 {
    format: String,
    schema_version: u32,
    project: ProjectStateV3,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectStateV3 {
    id: ProjectId,
    revision: ProjectRevision,
    name: String,
    media: Vec<MediaItemV2>,
    timeline: ProjectTimelineV3,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectTimelineV3 {
    #[serde(deserialize_with = "deserialize_v3_tracks")]
    tracks: Vec<TimelineTrackV3>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFileV4 {
    format: String,
    schema_version: u32,
    project: ProjectStateV4,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectStateV4 {
    id: ProjectId,
    revision: ProjectRevision,
    name: String,
    media: Vec<MediaItemV2>,
    timeline: ProjectTimelineV4,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectTimelineV4 {
    #[serde(deserialize_with = "deserialize_v3_tracks")]
    tracks: Vec<TimelineTrackV3>,
    #[serde(deserialize_with = "deserialize_v4_markers")]
    markers: Vec<TimelineMarkerV4>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFileV5 {
    format: String,
    schema_version: u32,
    project: ProjectStateV5,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectStateV5 {
    id: ProjectId,
    revision: ProjectRevision,
    name: String,
    media: Vec<MediaItemV2>,
    timeline: ProjectTimelineV5,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectTimelineV5 {
    #[serde(deserialize_with = "deserialize_v3_tracks")]
    tracks: Vec<TimelineTrackV3>,
    #[serde(deserialize_with = "deserialize_v4_markers")]
    markers: Vec<TimelineMarkerV4>,
    // The outer option records key presence; the inner option preserves JSON null.
    #[serde(default, deserialize_with = "deserialize_nullable_field")]
    sequence_frame_rate: Option<Option<RationalRate>>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFileV6 {
    format: String,
    schema_version: u32,
    project: ProjectStateV6,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectStateV6 {
    id: ProjectId,
    revision: ProjectRevision,
    name: String,
    media: Vec<MediaItemV2>,
    timeline: ProjectTimelineV6,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFileV7 {
    format: String,
    schema_version: u32,
    project: ProjectStateV7,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFileV8 {
    format: String,
    schema_version: u32,
    project: ProjectStateV7,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectStateV7 {
    id: ProjectId,
    revision: ProjectRevision,
    name: String,
    media: Vec<MediaItemV7>,
    timeline: ProjectTimelineV6,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MediaItemV7 {
    id: MediaId,
    source: MediaSourceRef,
    metadata: MediaMetadataV2,
    /// The catalogue asset OR produced this file from, when there is one.
    ///
    /// Absent for every imported file and for every file written before version 13,
    /// so a project that uses no catalogue asset reserialises byte for byte. The
    /// version moved to 13 because this key would otherwise make a version 12 build
    /// reject the document as damaged rather than tell a person their build is old.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    asset_id: Option<String>,
    /// The resolution, frame rate and generation configuration OR rendered this
    /// file with, when OR generated it. Absent in old files and in imported media.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    generation: Option<MediaGenerationMetadata>,
    /// Source/author/licence/attribution when the catalogue does not hold it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    credit: Option<crate::MediaCredit>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectTimelineV6 {
    #[serde(deserialize_with = "deserialize_v6_tracks")]
    tracks: Vec<TimelineTrackV6>,
    #[serde(deserialize_with = "deserialize_v4_markers")]
    markers: Vec<TimelineMarkerV4>,
    #[serde(default, deserialize_with = "deserialize_nullable_field")]
    sequence_frame_rate: Option<Option<RationalRate>>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFileV9 {
    format: String,
    schema_version: u32,
    project: ProjectStateV8,
}

/// Version 10 adds optional per-clip noise reduction to `AudioSettings`, and
/// version 11 adds audio settings to a visual clip so a video's own audio can be
/// mixed. Both keep the state shape version 9 wrote, so an older file is read
/// through the same conversion and simply defaults the newer fields.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFileV10 {
    format: String,
    schema_version: u32,
    project: ProjectStateV8,
}

/// Version 12: the clip settings the compositing rounds added.
///
/// The number moved because a version 11 file can now carry `blend`, `mask`,
/// `chroma_key`, `curves`, `wheels`, `lut` and `adjustment`, and a build from
/// before those existed parses `VisualSettings` with `deny_unknown_fields` — so it
/// rejects the file. Leaving the number at 11 made such a build answer "project
/// schema version 11 data is invalid", which sounds like a damaged file rather than
/// an older build. At 12 it answers "project schema version 12 is not supported",
/// which is true and actionable.
///
/// The payload here is the version 11 shape, because the fields are additive and
/// every one of them is `serde(default)`; the version identifies *which* build wrote
/// the file, not a different structure to migrate between. That distinction is
/// recorded in `docs/architecture/project-format.md` rather than left implied.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFileV12 {
    format: String,
    schema_version: u32,
    project: ProjectStateV8,
}

/// Version 13: a media item can record the catalogue asset its bytes are.
///
/// The payload is still `ProjectStateV8`; the one added key is
/// `MediaItemV7::asset_id`, which is absent unless OR itself produced the file.
/// The number moved because a version 12 build parses the media item with
/// `deny_unknown_fields`, so it would report this document as *damaged* rather
/// than as written by a newer build — and "schema version 13 is not supported" is
/// the sentence that tells a person what to do.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFileV13 {
    format: String,
    schema_version: u32,
    project: ProjectStateV8,
}

/// Version 14: an effect's controls are a keyed map.
///
/// The payload is still `ProjectStateV8`; the one changed key is an effect row,
/// which is now `{"kind": …, "parameters": {…}}` instead of
/// `{"kind": …, "value": {…}}`. The number moved because a version 13 build reads
/// `EffectReference` with `deny_unknown_fields` and no `value` key, so it would
/// report a version 14 document as *damaged* — and "schema version 14 is not
/// supported" is the sentence that tells a person to open it in a newer OR.
///
/// Version 14 also READS version 13 and older rows: the old spelling's keys are
/// the schema's own control names, so no migration is needed and no document
/// changed meaning. Only what this build writes moved.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFileV14 {
    format: String,
    schema_version: u32,
    project: ProjectStateV8,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFileV11 {
    format: String,
    schema_version: u32,
    project: ProjectStateV8,
}

/// A shader the project holds, by name, for a person to author and a clip to use.
///
/// The source is stored as TEXT and is deliberately NOT validated here: the checker
/// lives in `or_render`, which this crate may not depend on (the boundary in
/// `scripts/check_or_core_deps.py`), and moving the WGSL front end into the crate that
/// owns project state would put a compiler in the data layer. So the document keeps
/// what a person wrote and the renderer decides whether it can be drawn — the same
/// split as a media item, whose bytes the document stores and whose decoding the media
/// layer owns.
///
/// What the document DOES enforce is what it can see without a shader compiler: the
/// size bound, a non-empty name and a non-empty source. Everything past that is the
/// renderer's call, and it is made when the shader is drawn rather than when it is
/// saved, so a project holding a shader this build cannot compile still opens.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HeldShader {
    id: ShaderId,
    name: String,
    source: String,
}

impl HeldShader {
    /// A shader, if its name and source are worth keeping.
    ///
    /// `None` for a blank name, a name over the bound, or a source that is empty or
    /// over the size bound — the four things the document can judge without knowing
    /// WGSL.
    pub fn new(id: ShaderId, name: impl Into<String>, source: impl Into<String>) -> Option<Self> {
        let name = name.into().trim().to_owned();
        let source = source.into();
        if name.is_empty()
            || name.len() > crate::MAX_SHADER_NAME_BYTES
            || source.trim().is_empty()
            || source.len() > crate::MAX_SHADER_SOURCE_BYTES
        {
            return None;
        }
        Some(Self { id, name, source })
    }

    pub const fn id(&self) -> ShaderId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn source(&self) -> &str {
        &self.source
    }
}

/// A shader the project holds, in its durable shape.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HeldShaderV1 {
    id: ShaderId,
    name: String,
    source: String,
}

/// A sequence the project holds for a compound clip to draw.
///
/// The domain copy. It carries a NAME because a person picks a sequence from a
/// list, and an id is an internal identifier nothing may show.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HeldSequence {
    id: SequenceId,
    name: String,
    timeline: ProjectTimeline,
}

impl HeldSequence {
    pub(crate) const fn new(id: SequenceId, name: String, timeline: ProjectTimeline) -> Self {
        Self { id, name, timeline }
    }

    pub const fn id(&self) -> SequenceId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub const fn timeline(&self) -> &ProjectTimeline {
        &self.timeline
    }

    /// The same sequence under a different name, keeping its id and timeline.
    ///
    /// A name is what a person picks a shot by in the picker, so it has to be changeable:
    /// it is the one thing about a sequence that has nothing to do with what it draws.
    pub(crate) fn with_name(&self, name: String) -> Self {
        Self {
            id: self.id,
            name,
            timeline: self.timeline.clone(),
        }
    }

    /// The same sequence with a replacement timeline, keeping its id and name.
    pub(crate) fn with_timeline(&self, timeline: ProjectTimeline) -> Self {
        Self {
            id: self.id,
            name: self.name.clone(),
            timeline,
        }
    }
}

/// A sequence the project holds for a compound clip to draw.
///
/// A document-level list rather than a field on each clip, for the reason
/// [`crate::ClipContent::Compound`] records: one sequence may be drawn by several
/// compounds, and an embedded copy would let an edit inside one silently miss the
/// other.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HeldSequenceV1 {
    id: SequenceId,
    name: String,
    #[serde(flatten)]
    timeline: ProjectTimelineV7,
}

/// Version 15 payload: version 14 plus the sequences compound clips draw.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectStateV9 {
    id: ProjectId,
    revision: ProjectRevision,
    name: String,
    media: Vec<MediaItemV7>,
    timeline: ProjectTimelineV7,
    /// Every sequence a compound clip in this project may name.
    ///
    /// Omitted when there are none, so a project that never nests a sequence
    /// reserialises identically to a version 14 file — which is the same reason
    /// buses are a compatible addition. The version still moved, because a NEW
    /// CLIP KIND is not a compatible addition: an effect row's spelling could be
    /// read both ways, a clip kind an older build does not have cannot be.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sequences: Vec<HeldSequenceV1>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFileV15 {
    format: String,
    schema_version: u32,
    project: ProjectStateV9,
}

/// Version 16 payload: version 15 plus the shaders a person wrote.
///
/// A new payload type rather than a field on [`ProjectStateV9`], because a version 15
/// build has `deny_unknown_fields` on it: adding a key in place would make every
/// project holding a shader read as DAMAGED to that build instead of as a newer
/// writer's file. The version number is what lets it say "written by a newer build".
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectStateV10 {
    id: ProjectId,
    revision: ProjectRevision,
    name: String,
    media: Vec<MediaItemV7>,
    timeline: ProjectTimelineV7,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sequences: Vec<HeldSequenceV1>,
    /// Every shader a clip in this project may draw with.
    ///
    /// Omitted when there are none, so a project that never authored a shader
    /// reserialises identically to a version 15 file apart from the number itself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    shaders: Vec<HeldShaderV1>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFileV16 {
    format: String,
    schema_version: u32,
    project: ProjectStateV10,
}

/// Version 17 payload: the same shape as version 16.
///
/// The only thing that moved is a field inside a clip's visual settings — a layer may
/// now name a shader. That is a field a version 16 build does not have, and
/// `DurableVisualSettings` carries `deny_unknown_fields`, so without a new version
/// number a version 16 build would call every project holding a shader DAMAGED rather
/// than newer. The payload type is declared separately for that reason alone; the
/// document's own shape is version 16's.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectStateV11 {
    id: ProjectId,
    revision: ProjectRevision,
    name: String,
    media: Vec<MediaItemV7>,
    timeline: ProjectTimelineV7,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sequences: Vec<HeldSequenceV1>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    shaders: Vec<HeldShaderV1>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFileV17 {
    format: String,
    schema_version: u32,
    project: ProjectStateV11,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFileV18 {
    format: String,
    schema_version: u32,
    project: ProjectStateV11,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFileV19 {
    format: String,
    schema_version: u32,
    project: ProjectStateV11,
}

/// Version 20 payload: version 19 plus the project-level AI video generation
/// settings and per-generated-media generation metadata.
///
/// Both additions are optional and omitted when unset, so a version 19 project
/// opens with the same bytes as before. The version moved because a version 19
/// build carries `deny_unknown_fields` on the project state and media rows and
/// would call a file holding either key damaged rather than newer.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectStateV12 {
    id: ProjectId,
    revision: ProjectRevision,
    name: String,
    media: Vec<MediaItemV7>,
    timeline: ProjectTimelineV7,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sequences: Vec<HeldSequenceV1>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    shaders: Vec<HeldShaderV1>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ai_generation: Option<AiVideoGenerationSettings>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFileV20 {
    format: String,
    schema_version: u32,
    project: ProjectStateV12,
}

/// Version 21 payload: version 20 plus the portable authoring context, bundle
/// and compressed neutral Assistant session archive. Every field is optional
/// and omitted when unset, so older files open unchanged.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectStateV13 {
    id: ProjectId,
    revision: ProjectRevision,
    name: String,
    media: Vec<MediaItemV7>,
    timeline: ProjectTimelineV7,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sequences: Vec<HeldSequenceV1>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    shaders: Vec<HeldShaderV1>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ai_generation: Option<AiVideoGenerationSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent_context: Option<ProjectAgentContext>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    authoring_bundle: Option<AuthoringBundle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    assistant_sessions: Option<ProjectSessionArchive>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProjectFileV21 {
    format: String,
    schema_version: u32,
    project: ProjectStateV13,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectStateV8 {
    id: ProjectId,
    revision: ProjectRevision,
    name: String,
    media: Vec<MediaItemV7>,
    timeline: ProjectTimelineV7,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectTimelineV7 {
    #[serde(deserialize_with = "deserialize_v6_tracks")]
    tracks: Vec<TimelineTrackV6>,
    #[serde(deserialize_with = "deserialize_v4_markers")]
    markers: Vec<TimelineMarkerV4>,
    #[serde(default, deserialize_with = "deserialize_nullable_field")]
    sequence_frame_rate: Option<Option<RationalRate>>,
    #[serde(default, deserialize_with = "deserialize_nullable_field")]
    sequence_canvas: Option<Option<SequenceCanvas>>,
    /// How long each output frame integrates for. Omitted when the shutter is
    /// closed, so a project written before shutters existed opens with one
    /// instant per frame and reserialises identically.
    #[serde(default, skip_serializing_if = "ShutterInterval::is_default")]
    shutter: ShutterInterval,
    /// The programme's output stage. Omitted when it is at unity, so a project
    /// written before a master bus existed opens with none and reserialises
    /// identically.
    #[serde(default, skip_serializing_if = "master_bus_is_unity")]
    master: MasterBus,
    /// Named channels several tracks feed. Omitted when there are none, so a
    /// project written before buses existed opens with none and reserialises
    /// identically.
    ///
    /// This is why buses are a COMPATIBLE addition rather than a version bump: the
    /// field is absent from every older file, and a build that predates it refuses
    /// nothing because `deny_unknown_fields` never sees a key it did not write.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    buses: Vec<AudioBus>,
}

/// True when a master bus is the default, which is when it is not written.
fn master_bus_is_unity(master: &MasterBus) -> bool {
    master.is_unity()
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineTrackV6 {
    id: TrackId,
    kind: TrackKind,
    state: TrackState,
    #[serde(deserialize_with = "deserialize_v6_clips")]
    clips: Vec<TimelineClipV6>,
}

/// Whether a blend mode is the one a file omits.
///
/// Defined here rather than shared with `timeline` on purpose: the mirror must not
/// borrow the live type's predicates, because then a change to what the domain calls
/// "default" would silently move what the file omits. The three predicates below are
/// format facts, and the drift lane fails if the live type stops agreeing with them.
const fn blend_mode_is_default(mode: &BlendMode) -> bool {
    matches!(mode, BlendMode::Normal)
}

const fn is_empty_effect_bypass(mask: &u32) -> bool {
    *mask == 0
}

const fn is_false(value: &bool) -> bool {
    !*value
}

/// How a clip's settings are written to disk, independent of the live type.
///
/// Until this type existed, `TimelineClipV6.settings` was the **live**
/// `ClipSettings` — the same type the renderer, the mixer and the inspector use.
/// That made the file format and the domain a single contract with one name, so a
/// field rename, a type change or a new required field was simultaneously a
/// rendering change and a silent format break: the compiler could not tell a
/// refactor from a schema change, because there was nothing for it to be different
/// from.
///
/// The shape below is the *frozen* one. It mirrors `ClipSettings` field for field
/// today, which is the point of a mirror: it changes only when a migration is
/// written for it, and a lane
/// (`the_durable_settings_mirror_still_matches_the_live_type`) fails the moment the
/// two drift, so a refactor that should not touch the file cannot reach it.
///
/// The version is carried by the envelope, not by this type's name. A change here
/// that a previous file cannot read means bumping `CURRENT_PROJECT_SCHEMA_VERSION`
/// and adding a `from_vN` step; until then, editing this type and editing
/// `ClipSettings` are two different acts, and only the first moves the format.
///
/// Converting goes through `into_domain`/`from_domain`, not through `From`, so a
/// future version that needs a real conversion has a place to put it.
// The same reason the live type carries this allow, for a different cost model: a
// durable value exists only while a file is being read or written, never on the
// render path, so the size difference is paid a handful of times per save rather
// than once per clip per frame.
#[allow(clippy::large_enum_variant)]
#[derive(Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
enum DurableClipSettings {
    Visual(DurableVisualSettings),
    Audio(DurableAudioSettings),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DurableVisualSettings {
    transform: Transform,
    crop: Crop,
    opacity: Opacity,
    #[serde(default, skip_serializing_if = "blend_mode_is_default")]
    blend: BlendMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mask: Option<Mask>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    chroma_key: Option<ChromaKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    background_removal: Option<crate::BackgroundRemoval>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    corner_pin: Option<CornerPin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    curves: Option<ToneCurves>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    wheels: Option<ColourWheels>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lut: Option<LutReference>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shader: Option<ShaderReference>,
    #[serde(default, skip_serializing_if = "ClipAnimation::is_empty")]
    animation: ClipAnimation,
    #[serde(deserialize_with = "deserialize_effect_references")]
    effects: Vec<EffectReference>,
    #[serde(default, skip_serializing_if = "is_empty_effect_bypass")]
    bypassed: u32,
    transition_in: Option<TransitionReference>,
    transition_out: Option<TransitionReference>,
    #[serde(default)]
    audio: AudioSettings,
    #[serde(default, skip_serializing_if = "is_false")]
    adjustment: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DurableAudioSettings {
    gain_millidecibels: i32,
    pan_basis_points: i16,
    fade_in: RationalTime,
    fade_out: RationalTime,
    #[serde(default)]
    noise_reduction_decibels: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    eq: Option<EqSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    compressor: Option<CompressorSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    echo: Option<EchoSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    gain_automation: Option<KeyframeTrack>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pan_automation: Option<KeyframeTrack>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    voice_enhance: Option<VoiceEnhanceSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reverb: Option<ReverbSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    chorus: Option<ChorusSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pitch: Option<PitchShiftSettings>,
}

impl DurableClipSettings {
    /// The domain settings this file row means.
    fn into_domain(self) -> ClipSettings {
        match self {
            Self::Visual(settings) => ClipSettings::Visual(settings.into_domain()),
            Self::Audio(settings) => ClipSettings::Audio(settings.into_domain()),
        }
    }

    /// The file row these domain settings are written as.
    fn from_domain(settings: &ClipSettings) -> Self {
        match settings {
            ClipSettings::Visual(settings) => Self::Visual(DurableVisualSettings::from(settings)),
            ClipSettings::Audio(settings) => Self::Audio(DurableAudioSettings::from(settings)),
        }
    }
}

impl From<DurableClipSettings> for ClipSettings {
    fn from(settings: DurableClipSettings) -> Self {
        settings.into_domain()
    }
}

impl DurableVisualSettings {
    fn into_domain(self) -> VisualSettings {
        VisualSettings {
            transform: self.transform,
            crop: self.crop,
            opacity: self.opacity,
            blend: self.blend,
            mask: self.mask,
            chroma_key: self.chroma_key,
            background_removal: self.background_removal,
            corner_pin: self.corner_pin,
            curves: self.curves,
            wheels: self.wheels,
            lut: self.lut,
            shader: self.shader,
            animation: self.animation,
            effects: self.effects,
            bypassed: self.bypassed,
            transition_in: self.transition_in,
            transition_out: self.transition_out,
            audio: self.audio,
            adjustment: self.adjustment,
        }
    }
}

impl From<&VisualSettings> for DurableVisualSettings {
    fn from(settings: &VisualSettings) -> Self {
        Self {
            transform: settings.transform,
            crop: settings.crop,
            opacity: settings.opacity,
            blend: settings.blend,
            mask: settings.mask,
            chroma_key: settings.chroma_key,
            background_removal: settings.background_removal.clone(),
            corner_pin: settings.corner_pin,
            curves: settings.curves.clone(),
            wheels: settings.wheels,
            lut: settings.lut.clone(),
            shader: settings.shader.clone(),
            animation: settings.animation.clone(),
            effects: settings.effects.clone(),
            bypassed: settings.bypassed,
            transition_in: settings.transition_in,
            transition_out: settings.transition_out,
            audio: settings.audio.clone(),
            adjustment: settings.adjustment,
        }
    }
}

impl DurableAudioSettings {
    fn into_domain(self) -> AudioSettings {
        AudioSettings {
            gain_millidecibels: self.gain_millidecibels,
            pan_basis_points: self.pan_basis_points,
            fade_in: self.fade_in,
            fade_out: self.fade_out,
            noise_reduction_decibels: self.noise_reduction_decibels,
            eq: self.eq,
            compressor: self.compressor,
            echo: self.echo,
            gain_automation: self.gain_automation,
            pan_automation: self.pan_automation,
            voice_enhance: self.voice_enhance,
            reverb: self.reverb,
            chorus: self.chorus,
            pitch: self.pitch,
        }
    }
}

impl From<&AudioSettings> for DurableAudioSettings {
    fn from(settings: &AudioSettings) -> Self {
        Self {
            gain_millidecibels: settings.gain_millidecibels,
            pan_basis_points: settings.pan_basis_points,
            fade_in: settings.fade_in,
            fade_out: settings.fade_out,
            noise_reduction_decibels: settings.noise_reduction_decibels,
            eq: settings.eq,
            compressor: settings.compressor,
            echo: settings.echo,
            gain_automation: settings.gain_automation.clone(),
            pan_automation: settings.pan_automation.clone(),
            voice_enhance: settings.voice_enhance,
            chorus: settings.chorus,
            reverb: settings.reverb,
            pitch: settings.pitch,
        }
    }
}

/// The frozen on-disk shape of a clip's CONTENT.
///
/// Same reason as [`DurableClipSettings`]: the file format must not move when the
/// live type does. `ClipContent` is a closed enum whose reader carries
/// `deny_unknown_fields`, so reusing it here would make every new clip kind a
/// format change an older build reports as a damaged file — which is exactly the
/// defect the effect row had before its keyed map. The mirror is written out
/// instead of derived, and the drift lane proves the two still encode alike.
///
/// The predicates below are duplicated rather than imported on purpose. The mirror
/// must not borrow the live type's notion of "the default", because then moving what
/// the domain calls default would silently move what the file omits.
#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum DurableClipContent {
    Media {
        media_id: MediaId,
        source_range: TimeRange,
        #[serde(
            default = "durable_identity_rate",
            skip_serializing_if = "durable_rate_is_identity"
        )]
        playback_rate: RationalRate,
        #[serde(default, skip_serializing_if = "is_false")]
        reversed: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        frozen: bool,
    },
    Text {
        #[serde(deserialize_with = "deserialize_text_content")]
        text: String,
        formatting: TextFormatting,
    },
    Caption {
        #[serde(deserialize_with = "deserialize_caption_content")]
        text: String,
        formatting: TextFormatting,
    },
    /// A reference to a sequence the document holds. See [`ClipContent::Compound`].
    Compound {
        #[serde(rename = "sequence")]
        sequence_id: SequenceId,
    },
}

/// The playback rate a file written before rates existed omits.
fn durable_identity_rate() -> RationalRate {
    RationalRate::ONE
}

/// Whether a rate is the identity, in the file's own terms.
fn durable_rate_is_identity(rate: &RationalRate) -> bool {
    *rate == RationalRate::ONE
}

impl DurableClipContent {
    /// The domain content this row means.
    fn into_domain(self) -> ClipContent {
        match self {
            Self::Media {
                media_id,
                source_range,
                playback_rate,
                reversed,
                frozen,
            } => ClipContent::Media {
                media_id,
                source_range,
                playback_rate,
                reversed,
                frozen,
            },
            Self::Text { text, formatting } => ClipContent::Text { text, formatting },
            Self::Caption { text, formatting } => ClipContent::Caption { text, formatting },
            Self::Compound { sequence_id } => ClipContent::Compound { sequence_id },
        }
    }
}

impl From<&ClipContent> for DurableClipContent {
    fn from(content: &ClipContent) -> Self {
        match content {
            ClipContent::Media {
                media_id,
                source_range,
                playback_rate,
                reversed,
                frozen,
            } => Self::Media {
                media_id: *media_id,
                source_range: *source_range,
                playback_rate: *playback_rate,
                reversed: *reversed,
                frozen: *frozen,
            },
            ClipContent::Text { text, formatting } => Self::Text {
                text: text.clone(),
                formatting: *formatting,
            },
            ClipContent::Caption { text, formatting } => Self::Caption {
                text: text.clone(),
                formatting: *formatting,
            },
            ClipContent::Compound { sequence_id } => Self::Compound {
                sequence_id: *sequence_id,
            },
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineClipV6 {
    id: ClipId,
    timeline_start: RationalTimeV3,
    timeline_duration: RationalTimeV3,
    /// The frozen on-disk shape, not the live `ClipContent`: see
    /// `DurableClipContent` for why those are two types.
    content: DurableClipContent,
    /// The frozen on-disk shape, not the live `ClipSettings`: see
    /// `DurableClipSettings` for why those are two types.
    settings: DurableClipSettings,
    /// The group this clip moves with. Absent from a file written before links
    /// existed and from one whose clips are unlinked, so adding the key cannot
    /// change how an older project reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    link: Option<LinkId>,
}

fn deserialize_v6_clips<'de, D>(deserializer: D) -> Result<Vec<TimelineClipV6>, D::Error>
where
    D: Deserializer<'de>,
{
    crate::media::deserialize_limited_vec(
        deserializer,
        crate::MAX_TIMELINE_CLIPS_PER_TRACK,
        "timeline clips per track",
    )
}

fn deserialize_v6_tracks<'de, D>(deserializer: D) -> Result<Vec<TimelineTrackV6>, D::Error>
where
    D: Deserializer<'de>,
{
    struct TracksVisitor;

    impl<'de> serde::de::Visitor<'de> for TracksVisitor {
        type Value = Vec<TimelineTrackV6>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(
                formatter,
                "at most {} bounded timeline tracks",
                MAX_TIMELINE_TRACKS
            )
        }

        fn visit_seq<A>(self, mut sequence: A) -> Result<Self::Value, A::Error>
        where
            A: serde::de::SeqAccess<'de>,
        {
            let mut tracks =
                Vec::with_capacity(sequence.size_hint().unwrap_or(0).min(MAX_TIMELINE_TRACKS));
            let mut total_clips = 0usize;
            while tracks.len() < MAX_TIMELINE_TRACKS {
                let Some(track) = sequence.next_element::<TimelineTrackV6>()? else {
                    return Ok(tracks);
                };
                total_clips = total_clips
                    .checked_add(track.clips.len())
                    .filter(|count| *count <= crate::MAX_TIMELINE_CLIPS)
                    .ok_or_else(|| {
                        serde::de::Error::custom("timeline clips exceed configured limit")
                    })?;
                tracks.push(track);
            }
            if sequence.next_element::<serde::de::IgnoredAny>()?.is_some() {
                return Err(serde::de::Error::custom(
                    "timeline tracks exceed configured limit",
                ));
            }
            Ok(tracks)
        }
    }

    deserializer.deserialize_seq(TracksVisitor)
}

fn deserialize_nullable_field<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

pub(crate) fn deserialize_text_content<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_bounded_text(deserializer, crate::MAX_TIMELINE_TEXT_BYTES)
}

pub(crate) fn deserialize_caption_content<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_bounded_text(deserializer, crate::MAX_TIMELINE_CAPTION_BYTES)
}

fn deserialize_bounded_text<'de, D>(deserializer: D, limit: usize) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    struct TextVisitor(usize);

    impl serde::de::Visitor<'_> for TextVisitor {
        type Value = String;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(formatter, "text up to {} UTF-8 bytes", self.0)
        }

        fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
        where
            E: serde::de::Error,
        {
            if value.len() > self.0 {
                return Err(E::custom("text exceeds configured byte limit"));
            }
            Ok(value.to_owned())
        }

        fn visit_string<E>(self, value: String) -> Result<Self::Value, E>
        where
            E: serde::de::Error,
        {
            if value.len() > self.0 {
                return Err(E::custom("text exceeds configured byte limit"));
            }
            Ok(value)
        }
    }

    deserializer.deserialize_string(TextVisitor(limit))
}

pub(crate) fn deserialize_effect_references<'de, D>(
    deserializer: D,
) -> Result<Vec<crate::EffectReference>, D::Error>
where
    D: Deserializer<'de>,
{
    crate::media::deserialize_limited_vec(deserializer, crate::MAX_CLIP_EFFECTS, "clip effects")
}

impl ProjectTimelineV5 {
    fn into_domain(
        self,
        media: &[MediaItem],
    ) -> Result<ProjectTimeline, crate::timeline::TimelineValidationError> {
        let tracks = decode_timeline_tracks(self.tracks)?;
        let markers = self
            .markers
            .into_iter()
            .map(|marker| {
                Ok(TimelineMarker::from_parts_for_codec(
                    marker.id,
                    marker
                        .timeline_time
                        .into_domain()
                        .map_err(|_| crate::timeline::TimelineValidationError)?,
                    marker.label,
                ))
            })
            .collect::<Result<Vec<_>, crate::timeline::TimelineValidationError>>()?;
        let timeline = ProjectTimeline::from_parts_with_sequence_rate_for_codec(
            tracks,
            markers,
            self.sequence_frame_rate
                .ok_or(crate::timeline::TimelineValidationError)?,
        );
        timeline.validate(media)?;
        Ok(timeline)
    }
}

impl ProjectTimelineV7 {
    fn into_domain(
        self,
        media: &[MediaItem],
    ) -> Result<ProjectTimeline, crate::timeline::TimelineValidationError> {
        let tracks = self
            .tracks
            .into_iter()
            .map(|track| {
                let clips = track
                    .clips
                    .into_iter()
                    .map(|clip| {
                        Ok(TimelineClip::from_content_for_codec(
                            clip.id,
                            clip.timeline_start
                                .into_domain()
                                .map_err(|_| crate::timeline::TimelineValidationError)?,
                            clip.timeline_duration
                                .into_domain()
                                .map_err(|_| crate::timeline::TimelineValidationError)?,
                            clip.content.into_domain(),
                            clip.settings.into_domain(),
                        )
                        .with_link_for_command(clip.link))
                    })
                    .collect::<Result<Vec<_>, crate::timeline::TimelineValidationError>>()?;
                Ok(TimelineTrack::from_parts_with_state_for_codec(
                    track.id,
                    track.kind,
                    track.state,
                    clips,
                ))
            })
            .collect::<Result<Vec<_>, crate::timeline::TimelineValidationError>>()?;
        let markers = self
            .markers
            .into_iter()
            .map(|marker| {
                Ok(TimelineMarker::from_parts_for_codec(
                    marker.id,
                    marker
                        .timeline_time
                        .into_domain()
                        .map_err(|_| crate::timeline::TimelineValidationError)?,
                    marker.label,
                ))
            })
            .collect::<Result<Vec<_>, crate::timeline::TimelineValidationError>>()?;
        let sequence_canvas = self
            .sequence_canvas
            .ok_or(crate::timeline::TimelineValidationError)?;
        let mut timeline = ProjectTimeline::from_parts_with_sequence_rate_for_codec(
            tracks,
            markers,
            self.sequence_frame_rate
                .ok_or(crate::timeline::TimelineValidationError)?,
        );
        timeline.set_sequence_canvas_for_command(sequence_canvas);
        timeline.set_shutter_for_command(self.shutter);
        timeline.set_master_for_command(self.master);
        timeline.set_buses_for_command(self.buses);
        timeline.validate(media)?;
        Ok(timeline)
    }
}

impl ProjectTimelineV6 {
    fn into_domain(
        self,
        media: &[MediaItem],
    ) -> Result<ProjectTimeline, crate::timeline::TimelineValidationError> {
        let tracks = self
            .tracks
            .into_iter()
            .map(|track| {
                let clips = track
                    .clips
                    .into_iter()
                    .map(|clip| {
                        Ok(TimelineClip::from_content_for_codec(
                            clip.id,
                            clip.timeline_start
                                .into_domain()
                                .map_err(|_| crate::timeline::TimelineValidationError)?,
                            clip.timeline_duration
                                .into_domain()
                                .map_err(|_| crate::timeline::TimelineValidationError)?,
                            clip.content.into_domain(),
                            clip.settings.into_domain(),
                        )
                        .with_link_for_command(clip.link))
                    })
                    .collect::<Result<Vec<_>, crate::timeline::TimelineValidationError>>()?;
                Ok(TimelineTrack::from_parts_with_state_for_codec(
                    track.id,
                    track.kind,
                    track.state,
                    clips,
                ))
            })
            .collect::<Result<Vec<_>, crate::timeline::TimelineValidationError>>()?;
        let markers = self
            .markers
            .into_iter()
            .map(|marker| {
                Ok(TimelineMarker::from_parts_for_codec(
                    marker.id,
                    marker
                        .timeline_time
                        .into_domain()
                        .map_err(|_| crate::timeline::TimelineValidationError)?,
                    marker.label,
                ))
            })
            .collect::<Result<Vec<_>, crate::timeline::TimelineValidationError>>()?;
        let timeline = ProjectTimeline::from_parts_with_sequence_rate_for_codec(
            tracks,
            markers,
            self.sequence_frame_rate
                .ok_or(crate::timeline::TimelineValidationError)?,
        );
        timeline.validate(media)?;
        Ok(timeline)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineMarkerV4 {
    id: MarkerId,
    timeline_time: RationalTimeV3,
    #[serde(deserialize_with = "deserialize_marker_label")]
    label: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineTrackV3 {
    id: TrackId,
    kind: TrackKindV3,
    #[serde(deserialize_with = "deserialize_v3_clips")]
    clips: Vec<TimelineClipV3>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum TrackKindV3 {
    Video,
    Audio,
}

impl From<TrackKindV3> for TrackKind {
    fn from(kind: TrackKindV3) -> Self {
        match kind {
            TrackKindV3::Video => Self::Video,
            TrackKindV3::Audio => Self::Audio,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineClipV3 {
    id: ClipId,
    media_id: MediaId,
    timeline_start: RationalTimeV3,
    source_range: TimeRangeV3,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RationalTimeV3 {
    numerator: i64,
    denominator: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TimeRangeV3 {
    start: RationalTimeV3,
    duration: RationalTimeV3,
}

impl RationalTimeV3 {
    fn into_domain(self) -> Result<RationalTime, crate::TimeError> {
        RationalTime::new(self.numerator, self.denominator)
    }
}

impl TimeRangeV3 {
    fn into_domain(self) -> Result<TimeRange, crate::TimeError> {
        TimeRange::new(self.start.into_domain()?, self.duration.into_domain()?)
    }
}

impl ProjectTimelineV3 {
    fn into_domain(
        self,
        media: &[MediaItem],
    ) -> Result<ProjectTimeline, crate::timeline::TimelineValidationError> {
        let tracks = decode_timeline_tracks(self.tracks)?;
        let timeline = ProjectTimeline::from_tracks_for_codec(tracks);
        timeline.validate(media)?;
        Ok(timeline)
    }
}

impl ProjectTimelineV4 {
    fn into_domain(
        self,
        media: &[MediaItem],
    ) -> Result<ProjectTimeline, crate::timeline::TimelineValidationError> {
        let tracks = decode_timeline_tracks(self.tracks)?;
        let markers = self
            .markers
            .into_iter()
            .map(|marker| {
                Ok(TimelineMarker::from_parts_for_codec(
                    marker.id,
                    marker
                        .timeline_time
                        .into_domain()
                        .map_err(|_| crate::timeline::TimelineValidationError)?,
                    marker.label,
                ))
            })
            .collect::<Result<Vec<_>, crate::timeline::TimelineValidationError>>()?;
        let timeline = ProjectTimeline::from_parts_for_codec(tracks, markers);
        timeline.validate(media)?;
        Ok(timeline)
    }
}

fn decode_timeline_tracks(
    tracks: Vec<TimelineTrackV3>,
) -> Result<Vec<TimelineTrack>, crate::timeline::TimelineValidationError> {
    tracks
        .into_iter()
        .map(|track| {
            let kind = track.kind.into();
            let clips = track
                .clips
                .into_iter()
                .map(|clip| {
                    Ok(TimelineClip::from_media_for_codec(
                        clip.id,
                        kind,
                        clip.media_id,
                        clip.timeline_start
                            .into_domain()
                            .map_err(|_| crate::timeline::TimelineValidationError)?,
                        clip.source_range
                            .into_domain()
                            .map_err(|_| crate::timeline::TimelineValidationError)?,
                    ))
                })
                .collect::<Result<Vec<_>, crate::timeline::TimelineValidationError>>()?;
            Ok(TimelineTrack::from_parts_for_codec(track.id, kind, clips))
        })
        .collect()
}

fn deserialize_v3_tracks<'de, D>(deserializer: D) -> Result<Vec<TimelineTrackV3>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    deserialize_v3_tracks_with_limits(deserializer, MAX_TIMELINE_TRACKS, crate::MAX_TIMELINE_CLIPS)
}

fn deserialize_v3_tracks_with_limits<'de, D>(
    deserializer: D,
    max_tracks: usize,
    max_total_clips: usize,
) -> Result<Vec<TimelineTrackV3>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    struct TracksVisitor {
        max_tracks: usize,
        max_total_clips: usize,
    }

    impl<'de> serde::de::Visitor<'de> for TracksVisitor {
        type Value = Vec<TimelineTrackV3>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(
                formatter,
                "at most {} bounded timeline tracks",
                self.max_tracks
            )
        }

        fn visit_seq<A>(self, mut sequence: A) -> Result<Self::Value, A::Error>
        where
            A: serde::de::SeqAccess<'de>,
        {
            let capacity = sequence.size_hint().unwrap_or(0).min(self.max_tracks);
            let mut tracks = Vec::with_capacity(capacity);
            let mut total_clips = 0usize;
            while tracks.len() < self.max_tracks {
                let Some(track) = sequence.next_element::<TimelineTrackV3>()? else {
                    return Ok(tracks);
                };
                total_clips = total_clips
                    .checked_add(track.clips.len())
                    .filter(|count| *count <= self.max_total_clips)
                    .ok_or_else(|| {
                        serde::de::Error::custom("timeline clips exceed configured limit")
                    })?;
                tracks.push(track);
            }
            if sequence.next_element::<serde::de::IgnoredAny>()?.is_some() {
                return Err(serde::de::Error::custom(
                    "timeline tracks exceed configured limit",
                ));
            }
            Ok(tracks)
        }
    }

    deserializer.deserialize_seq(TracksVisitor {
        max_tracks,
        max_total_clips,
    })
}

fn deserialize_v3_clips<'de, D>(deserializer: D) -> Result<Vec<TimelineClipV3>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    deserialize_v3_clips_with_limit(deserializer, MAX_TIMELINE_CLIPS_PER_TRACK)
}

fn deserialize_v3_clips_with_limit<'de, D>(
    deserializer: D,
    max_clips: usize,
) -> Result<Vec<TimelineClipV3>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    struct ClipsVisitor {
        max_clips: usize,
    }

    impl<'de> serde::de::Visitor<'de> for ClipsVisitor {
        type Value = Vec<TimelineClipV3>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(
                formatter,
                "at most {} timeline clips per track",
                self.max_clips
            )
        }

        fn visit_seq<A>(self, mut sequence: A) -> Result<Self::Value, A::Error>
        where
            A: serde::de::SeqAccess<'de>,
        {
            let capacity = sequence.size_hint().unwrap_or(0).min(self.max_clips);
            let mut clips = Vec::with_capacity(capacity);
            while clips.len() < self.max_clips {
                let Some(clip) = sequence.next_element::<TimelineClipV3>()? else {
                    return Ok(clips);
                };
                clips.push(clip);
            }
            if sequence.next_element::<serde::de::IgnoredAny>()?.is_some() {
                return Err(serde::de::Error::custom(
                    "timeline clips per track exceed configured limit",
                ));
            }
            Ok(clips)
        }
    }

    deserializer.deserialize_seq(ClipsVisitor { max_clips })
}

fn deserialize_v4_markers<'de, D>(deserializer: D) -> Result<Vec<TimelineMarkerV4>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    struct MarkersVisitor {
        max_markers: usize,
    }

    impl<'de> serde::de::Visitor<'de> for MarkersVisitor {
        type Value = Vec<TimelineMarkerV4>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(formatter, "at most {} timeline markers", self.max_markers)
        }

        fn visit_seq<A>(self, mut sequence: A) -> Result<Self::Value, A::Error>
        where
            A: serde::de::SeqAccess<'de>,
        {
            let capacity = sequence.size_hint().unwrap_or(0).min(self.max_markers);
            let mut markers = Vec::with_capacity(capacity);
            while markers.len() < self.max_markers {
                let Some(marker) = sequence.next_element::<TimelineMarkerV4>()? else {
                    return Ok(markers);
                };
                markers.push(marker);
            }
            if sequence.next_element::<serde::de::IgnoredAny>()?.is_some() {
                return Err(serde::de::Error::custom(
                    "timeline markers exceed configured limit",
                ));
            }
            Ok(markers)
        }
    }

    deserializer.deserialize_seq(MarkersVisitor {
        max_markers: MAX_TIMELINE_MARKERS,
    })
}

fn deserialize_marker_label<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let label = String::deserialize(deserializer)?;
    if label.trim().is_empty() || label.len() > MAX_TIMELINE_MARKER_LABEL_BYTES {
        return Err(serde::de::Error::custom(
            "timeline marker label is blank or exceeds configured limit",
        ));
    }
    Ok(label)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MediaItemV2 {
    id: MediaId,
    source: MediaSourceRefV2,
    metadata: MediaMetadataV2,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum MediaSourceRefV2 {
    LocalFile {
        #[serde(deserialize_with = "deserialize_media_uri")]
        uri: String,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MediaMetadataV2 {
    #[serde(deserialize_with = "deserialize_v2_format_names")]
    format_names: Vec<String>,
    duration: Option<RationalTime>,
    file_size_bytes: u64,
    #[serde(deserialize_with = "deserialize_v2_streams")]
    streams: Vec<MediaStreamMetadataV2>,
}

#[derive(Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "metadata",
    rename_all = "snake_case",
    deny_unknown_fields
)]
enum MediaStreamMetadataV2 {
    Video(VideoStreamMetadataV2),
    Audio(AudioStreamMetadataV2),
    Other(OtherStreamMetadataV2),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct VideoStreamMetadataV2 {
    index: u32,
    #[serde(deserialize_with = "crate::media::deserialize_codec_name")]
    codec_name: Option<String>,
    width: NonZeroU32,
    height: NonZeroU32,
    #[serde(deserialize_with = "crate::media::deserialize_pixel_format")]
    pixel_format: Option<String>,
    average_frame_rate: Option<RationalRate>,
    duration: Option<RationalTime>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AudioStreamMetadataV2 {
    index: u32,
    #[serde(deserialize_with = "crate::media::deserialize_codec_name")]
    codec_name: Option<String>,
    sample_rate: Option<NonZeroU32>,
    channels: Option<NonZeroU32>,
    #[serde(deserialize_with = "crate::media::deserialize_channel_layout")]
    channel_layout: Option<String>,
    duration: Option<RationalTime>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OtherStreamMetadataV2 {
    index: u32,
    #[serde(deserialize_with = "crate::media::deserialize_codec_type")]
    codec_type: Option<String>,
    #[serde(deserialize_with = "crate::media::deserialize_codec_name")]
    codec_name: Option<String>,
}

fn deserialize_media_uri<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let uri = String::deserialize(deserializer)?;
    if uri.len() > MAX_MEDIA_SOURCE_URI_BYTES {
        return Err(serde::de::Error::custom(
            "media source URI exceeds byte limit",
        ));
    }
    Ok(uri)
}

fn deserialize_v2_format_names<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let values = crate::media::deserialize_limited_vec(
        deserializer,
        MAX_MEDIA_FORMAT_NAMES,
        "format names",
    )?;
    if values
        .iter()
        .any(|value: &String| value.len() > MAX_MEDIA_FORMAT_NAME_BYTES)
    {
        return Err(serde::de::Error::custom("format name exceeds byte limit"));
    }
    Ok(values)
}

fn deserialize_v2_streams<'de, D>(deserializer: D) -> Result<Vec<MediaStreamMetadataV2>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    crate::media::deserialize_limited_vec(deserializer, MAX_MEDIA_STREAMS, "media streams")
}

impl MediaMetadataV2 {
    fn into_domain(self) -> MediaMetadata {
        let streams = self
            .streams
            .into_iter()
            .map(|stream| match stream {
                MediaStreamMetadataV2::Video(stream) => {
                    MediaStreamMetadata::Video(VideoStreamMetadata::from_probe(
                        stream.index,
                        stream.codec_name,
                        stream.width,
                        stream.height,
                        stream.pixel_format,
                        stream.average_frame_rate,
                        stream.duration,
                    ))
                }
                MediaStreamMetadataV2::Audio(stream) => {
                    MediaStreamMetadata::Audio(AudioStreamMetadata::from_probe(
                        stream.index,
                        stream.codec_name,
                        stream.sample_rate,
                        stream.channels,
                        stream.channel_layout,
                        stream.duration,
                    ))
                }
                MediaStreamMetadataV2::Other(stream) => {
                    MediaStreamMetadata::Other(OtherStreamMetadata::from_probe(
                        stream.index,
                        stream.codec_type,
                        stream.codec_name,
                    ))
                }
            })
            .collect();
        MediaMetadata::from_probe(
            self.format_names,
            self.duration,
            self.file_size_bytes,
            streams,
        )
    }
}

impl From<&MediaMetadata> for MediaMetadataV2 {
    fn from(metadata: &MediaMetadata) -> Self {
        let streams = metadata
            .streams()
            .iter()
            .map(|stream| match stream {
                MediaStreamMetadata::Video(stream) => {
                    MediaStreamMetadataV2::Video(VideoStreamMetadataV2 {
                        index: stream.index(),
                        codec_name: stream.codec_name().map(str::to_owned),
                        width: NonZeroU32::new(stream.width()).expect("validated video width"),
                        height: NonZeroU32::new(stream.height()).expect("validated video height"),
                        pixel_format: stream.pixel_format().map(str::to_owned),
                        average_frame_rate: stream.average_frame_rate(),
                        duration: stream.duration(),
                    })
                }
                MediaStreamMetadata::Audio(stream) => {
                    MediaStreamMetadataV2::Audio(AudioStreamMetadataV2 {
                        index: stream.index(),
                        codec_name: stream.codec_name().map(str::to_owned),
                        sample_rate: stream.sample_rate().and_then(NonZeroU32::new),
                        channels: stream.channels().and_then(NonZeroU32::new),
                        channel_layout: stream.channel_layout().map(str::to_owned),
                        duration: stream.duration(),
                    })
                }
                MediaStreamMetadata::Other(stream) => {
                    MediaStreamMetadataV2::Other(OtherStreamMetadataV2 {
                        index: stream.index(),
                        codec_type: stream.codec_type().map(str::to_owned),
                        codec_name: stream.codec_name().map(str::to_owned),
                    })
                }
            })
            .collect();
        Self {
            format_names: metadata.format_names().to_vec(),
            duration: metadata.duration(),
            file_size_bytes: metadata.file_size_bytes(),
            streams,
        }
    }
}

impl From<&ProjectDocument> for ProjectFileV8 {
    fn from(document: &ProjectDocument) -> Self {
        Self {
            format: PROJECT_FORMAT_MARKER.to_owned(),
            schema_version: 8,
            project: ProjectStateV7 {
                id: document.id,
                revision: document.revision,
                name: document.name.clone(),
                media: document
                    .media
                    .iter()
                    .map(|item| MediaItemV7 {
                        id: item.id(),
                        source: item.source().clone(),
                        metadata: MediaMetadataV2::from(item.metadata()),
                        asset_id: item.asset_id().map(str::to_owned),
                        generation: None,
                        credit: item.credit().cloned(),
                    })
                    .collect(),
                timeline: ProjectTimelineV6 {
                    tracks: document
                        .timeline
                        .tracks()
                        .iter()
                        .map(|track| TimelineTrackV6 {
                            id: track.id(),
                            kind: track.kind(),
                            state: track.state().clone(),
                            clips: track
                                .clips()
                                .iter()
                                .map(|clip| TimelineClipV6 {
                                    id: clip.id(),
                                    timeline_start: RationalTimeV3::from(clip.timeline_start()),
                                    timeline_duration: RationalTimeV3::from(
                                        clip.timeline_duration(),
                                    ),
                                    content: DurableClipContent::from(clip.content()),
                                    settings: DurableClipSettings::from_domain(clip.settings()),
                                    link: clip.link(),
                                })
                                .collect(),
                        })
                        .collect(),
                    markers: document
                        .timeline
                        .markers()
                        .iter()
                        .map(|marker| TimelineMarkerV4 {
                            id: marker.id(),
                            timeline_time: RationalTimeV3::from(marker.timeline_time()),
                            label: marker.label().to_owned(),
                        })
                        .collect(),
                    sequence_frame_rate: Some(document.timeline.sequence_frame_rate()),
                },
            },
        }
    }
}

impl From<&ProjectDocument> for ProjectFileV18 {
    fn from(document: &ProjectDocument) -> Self {
        let previous = ProjectFileV17::from(document);
        Self {
            format: previous.format,
            schema_version: CURRENT_PROJECT_SCHEMA_VERSION,
            project: previous.project,
        }
    }
}

impl From<&ProjectDocument> for ProjectFileV20 {
    fn from(document: &ProjectDocument) -> Self {
        let previous = ProjectFileV17::from(document);
        Self {
            format: previous.format,
            schema_version: CURRENT_PROJECT_SCHEMA_VERSION,
            project: ProjectStateV12 {
                id: previous.project.id,
                revision: previous.project.revision,
                name: previous.project.name,
                media: document
                    .media
                    .iter()
                    .map(|item| MediaItemV7 {
                        id: item.id(),
                        source: item.source().clone(),
                        metadata: MediaMetadataV2::from(item.metadata()),
                        asset_id: item.asset_id().map(str::to_owned),
                        generation: item.generation().cloned(),
                        credit: item.credit().cloned(),
                    })
                    .collect(),
                timeline: previous.project.timeline,
                sequences: previous.project.sequences,
                shaders: previous.project.shaders,
                ai_generation: document.ai_generation_settings(),
            },
        }
    }
}

impl ProjectFileV21 {
    fn from_document(document: &ProjectDocument) -> Result<Self, ProjectCodecError> {
        let previous = ProjectFileV20::from(document);
        let sessions = ProjectSessionArchive::encode(&document.assistant_sessions)
            .map_err(|_| ProjectCodecError::InvalidV21Data)?;
        Ok(Self {
            format: previous.format,
            schema_version: CURRENT_PROJECT_SCHEMA_VERSION,
            project: ProjectStateV13 {
                id: previous.project.id,
                revision: previous.project.revision,
                name: previous.project.name,
                media: previous.project.media,
                timeline: previous.project.timeline,
                sequences: previous.project.sequences,
                shaders: previous.project.shaders,
                ai_generation: previous.project.ai_generation,
                agent_context: document.agent_context.clone(),
                authoring_bundle: document.authoring_bundle.clone(),
                assistant_sessions: sessions,
            },
        })
    }
}

impl From<&ProjectDocument> for ProjectFileV19 {
    fn from(document: &ProjectDocument) -> Self {
        let previous = ProjectFileV17::from(document);
        Self {
            format: previous.format,
            schema_version: CURRENT_PROJECT_SCHEMA_VERSION,
            project: previous.project,
        }
    }
}

impl From<&ProjectDocument> for ProjectFileV17 {
    /// The version 17 writer (kept for older-codec tests).
    fn from(document: &ProjectDocument) -> Self {
        Self {
            format: PROJECT_FORMAT_MARKER.to_owned(),
            schema_version: CURRENT_PROJECT_SCHEMA_VERSION,
            project: ProjectStateV11 {
                id: document.id,
                revision: document.revision,
                name: document.name.clone(),
                media: document
                    .media
                    .iter()
                    .map(|item| MediaItemV7 {
                        id: item.id(),
                        source: item.source().clone(),
                        metadata: MediaMetadataV2::from(item.metadata()),
                        asset_id: item.asset_id().map(str::to_owned),
                        generation: None,
                        credit: item.credit().cloned(),
                    })
                    .collect(),
                timeline: ProjectTimelineV7 {
                    tracks: document
                        .timeline
                        .tracks()
                        .iter()
                        .map(|track| TimelineTrackV6 {
                            id: track.id(),
                            kind: track.kind(),
                            state: track.state().clone(),
                            clips: track
                                .clips()
                                .iter()
                                .map(|clip| TimelineClipV6 {
                                    id: clip.id(),
                                    timeline_start: RationalTimeV3::from(clip.timeline_start()),
                                    timeline_duration: RationalTimeV3::from(
                                        clip.timeline_duration(),
                                    ),
                                    content: DurableClipContent::from(clip.content()),
                                    settings: DurableClipSettings::from_domain(clip.settings()),
                                    link: clip.link(),
                                })
                                .collect(),
                        })
                        .collect(),
                    markers: document
                        .timeline
                        .markers()
                        .iter()
                        .map(|marker| TimelineMarkerV4 {
                            id: marker.id(),
                            timeline_time: RationalTimeV3::from(marker.timeline_time()),
                            label: marker.label().to_owned(),
                        })
                        .collect(),
                    sequence_frame_rate: Some(document.timeline.sequence_frame_rate()),
                    sequence_canvas: Some(document.timeline.sequence_canvas()),
                    shutter: document.timeline.shutter(),
                    master: document.timeline.master().clone(),
                    buses: document.timeline.buses().to_vec(),
                },
                sequences: document
                    .sequences
                    .iter()
                    .map(|sequence| HeldSequenceV1 {
                        id: sequence.id,
                        name: sequence.name.clone(),
                        timeline: ProjectTimelineV7::from_timeline(&sequence.timeline),
                    })
                    .collect(),
                shaders: document
                    .shaders
                    .iter()
                    .map(|shader| HeldShaderV1 {
                        id: shader.id,
                        name: shader.name.clone(),
                        source: shader.source.clone(),
                    })
                    .collect(),
            },
        }
    }
}

/// The durable row for a held sequence, for a change set that must replay it.
pub(crate) fn durable_sequence(sequence: &HeldSequence) -> HeldSequenceV1 {
    HeldSequenceV1 {
        id: sequence.id,
        name: sequence.name.clone(),
        timeline: ProjectTimelineV7::from_timeline(&sequence.timeline),
    }
}

/// The domain sequence a durable row describes.
///
/// Crate-visible because undo rebuilds a deleted sequence from the row a change set
/// recorded, and that rebuild must run the same validation a load does — a second,
/// laxer path is how an unloadable state gets restored.
pub(crate) fn sequence_from_durable(
    durable: HeldSequenceV1,
) -> Result<HeldSequence, crate::timeline::TimelineValidationError> {
    if durable.name.trim().is_empty() {
        return Err(crate::timeline::TimelineValidationError);
    }
    let timeline = durable.timeline.into_domain(&[])?;
    Ok(HeldSequence::new(durable.id, durable.name, timeline))
}

impl ProjectTimelineV7 {
    /// The durable row for a domain timeline.
    ///
    /// Extracted rather than written inside the document encoder because the same
    /// conversion runs once per held sequence, and a second copy is how the inner
    /// and outer spellings drift apart.
    fn from_timeline(timeline: &ProjectTimeline) -> Self {
        Self {
            tracks: timeline
                .tracks()
                .iter()
                .map(|track| TimelineTrackV6 {
                    id: track.id(),
                    kind: track.kind(),
                    state: track.state().clone(),
                    clips: track
                        .clips()
                        .iter()
                        .map(|clip| TimelineClipV6 {
                            id: clip.id(),
                            timeline_start: RationalTimeV3::from(clip.timeline_start()),
                            timeline_duration: RationalTimeV3::from(clip.timeline_duration()),
                            content: DurableClipContent::from(clip.content()),
                            settings: DurableClipSettings::from_domain(clip.settings()),
                            link: clip.link(),
                        })
                        .collect(),
                })
                .collect(),
            markers: timeline
                .markers()
                .iter()
                .map(|marker| TimelineMarkerV4 {
                    id: marker.id(),
                    timeline_time: RationalTimeV3::from(marker.timeline_time()),
                    label: marker.label().to_owned(),
                })
                .collect(),
            sequence_frame_rate: Some(timeline.sequence_frame_rate()),
            sequence_canvas: Some(timeline.sequence_canvas()),
            shutter: timeline.shutter(),
            master: timeline.master().clone(),
            buses: timeline.buses().to_vec(),
        }
    }
}

impl From<RationalTime> for RationalTimeV3 {
    fn from(time: RationalTime) -> Self {
        Self {
            numerator: time.numerator(),
            denominator: time.denominator(),
        }
    }
}

impl From<TimeRange> for TimeRangeV3 {
    fn from(range: TimeRange) -> Self {
        Self {
            start: RationalTimeV3::from(range.start()),
            duration: RationalTimeV3::from(range.duration()),
        }
    }
}

/// Failures from encoding or validating an `.orproj` document.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProjectCodecError {
    InvalidJson,
    InvalidEnvelope,
    WrongFormatMarker,
    InvalidSchemaVersion,
    UnsupportedSchemaVersion(u64),
    InvalidV1Data,
    InvalidV2Data,
    InvalidV3Data,
    InvalidV4Data,
    InvalidV5Data,
    InvalidV6Data,
    InvalidV7Data,
    InvalidV8Data,
    InvalidV9Data,
    InvalidV10Data,
    InvalidV11Data,
    InvalidV12Data,
    InvalidV13Data,
    InvalidV14Data,
    /// Version 15 payload that fails to parse or validate.
    InvalidV15Data,
    /// The payload of a schema version 16 file, which is version 15 plus shaders.
    InvalidV16Data,
    /// Version 17 data is invalid: a layer names a shader it cannot hold, or a
    /// parameter is outside the range a device can be handed.
    InvalidV17Data,
    InvalidV18Data,
    InvalidV19Data,
    /// Version 20 data is invalid: a generation setting or media generation row
    /// is outside its bounds or fails to parse.
    InvalidV20Data,
    /// Version 21 data is invalid: the portable context, authoring bundle or
    /// Assistant session archive fails validation.
    InvalidV21Data,
    /// Version 15 or later data that names something this build does not know.
    ///
    /// A project naming a value the engine has no variant for — an effect, a track
    /// kind, a mask shape — used to fail with the same sentence as a corrupt file,
    /// "project schema version 11 data is invalid", and nothing about which name or
    /// where. The serde error already carried both; it was thrown away by a
    /// `map_err(|_| …)`. A person whose file will not open needs the difference
    /// between "this build is older than the file" and "this file is damaged",
    /// because only the first is fixable by opening it in a newer OR.
    ///
    /// Named for what it is rather than for effects: the first draft called it
    /// `UnknownEffectName` and a lane caught it reporting a bad *track kind* under
    /// that name.
    UnknownNamedValue(String),
    SerializationFailure,
}

impl ProjectCodecError {
    /// Turns a serde failure on version 11 data into a reason a person can act on.
    ///
    /// Only an **unknown enum variant** is separated out: that is the shape a newer
    /// writer produces when it adds a value to a closed set — a new effect, a new
    /// track kind, a new transition — and it is the case a person can act on by
    /// opening the file in a newer build. An unknown *field* stays a plain invalid
    /// document: strictness about fields is a separate guarantee, and a hand-edited
    /// or truncated file produces the same message, so claiming "a newer version
    /// did this" there would be a guess presented as a diagnosis.
    /// Classifies a serde failure, falling back to the version's own "invalid".
    ///
    /// The fallback is a parameter rather than a constant because it is not one:
    /// the first version of this took no fallback and the version 12 path therefore
    /// reported a version 12 file as "schema version 11 data is invalid". A lane
    /// caught it. A diagnostic that names the wrong version is the same failure as
    /// one that names the wrong kind of thing.
    fn unknown_name(error: serde_json::Error, fallback: Self) -> Self {
        let message = error.to_string();
        // Two shapes are a newer writer rather than damage: a closed set that grew
        // (an effect kind, a track kind, a font) and an effect's control set that
        // grew. Both name the thing they could not place, and both are fixed by
        // opening the file in a newer build — which is exactly what the sentence
        // says, so both belong here rather than in "this file is damaged".
        if message.contains("unknown variant") || message.contains("unknown effect parameter") {
            return Self::UnknownNamedValue(message);
        }
        fallback
    }
}

impl fmt::Display for ProjectCodecError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidJson => formatter.write_str("project document is not valid JSON"),
            Self::InvalidEnvelope => {
                formatter.write_str("project document has an invalid envelope")
            }
            Self::WrongFormatMarker => {
                formatter.write_str("project document format marker is not recognized")
            }
            Self::InvalidSchemaVersion => {
                formatter.write_str("project schema_version must be an unsigned integer")
            }
            Self::UnsupportedSchemaVersion(version) => {
                write!(
                    formatter,
                    "project schema version {version} is not supported"
                )
            }
            Self::InvalidV1Data => formatter.write_str("project schema version 1 data is invalid"),
            Self::InvalidV2Data => formatter.write_str("project schema version 2 data is invalid"),
            Self::InvalidV3Data => formatter.write_str("project schema version 3 data is invalid"),
            Self::InvalidV4Data => formatter.write_str("project schema version 4 data is invalid"),
            Self::InvalidV5Data => formatter.write_str("project schema version 5 data is invalid"),
            Self::InvalidV6Data => formatter.write_str("project schema version 6 data is invalid"),
            Self::InvalidV7Data => formatter.write_str("project schema version 7 data is invalid"),
            Self::InvalidV8Data => formatter.write_str("project schema version 8 data is invalid"),
            Self::InvalidV9Data => formatter.write_str("project schema version 9 data is invalid"),
            Self::InvalidV10Data => {
                formatter.write_str("project schema version 10 data is invalid")
            }
            Self::InvalidV11Data => {
                formatter.write_str("project schema version 11 data is invalid")
            }
            Self::InvalidV12Data => {
                formatter.write_str("project schema version 12 data is invalid")
            }
            Self::InvalidV13Data => {
                formatter.write_str("project schema version 13 data is invalid")
            }
            Self::InvalidV14Data => {
                formatter.write_str("project schema version 14 data is invalid")
            }
            Self::InvalidV15Data => {
                formatter.write_str("project schema version 15 data is invalid")
            }
            Self::InvalidV17Data => {
                formatter.write_str("project schema version 17 data is invalid")
            }
            Self::InvalidV18Data => {
                formatter.write_str("project schema version 18 data is invalid")
            }
            Self::InvalidV19Data => {
                formatter.write_str("project schema version 19 data is invalid")
            }
            Self::InvalidV20Data => {
                formatter.write_str("project schema version 20 data is invalid")
            }
            Self::InvalidV21Data => {
                formatter.write_str("project schema version 21 data is invalid")
            }
            Self::InvalidV16Data => {
                formatter.write_str("project schema version 16 data is invalid")
            }
            Self::UnknownNamedValue(detail) => {
                write!(
                    formatter,
                    "the project names something this build does not recognise ({detail}); \
                     it was probably written by a newer version of Opencut Reinforced"
                )
            }
            Self::SerializationFailure => {
                formatter.write_str("project document could not be serialized")
            }
        }
    }
}

impl Error for ProjectCodecError {}

/// Validates the invariants the encoder enforces before it serialises.
///
/// Split from [`encode_project`] so a caller that needs the validation without
/// the 13 MB pretty-printed string — `project_recovery::decode_project_value`
/// checks a decoded document it already holds — does not pay for a serialisation
/// it throws away. A document that passes this is a document `encode_project`
/// would produce.
pub(crate) fn validate_project_for_encode(
    document: &ProjectDocument,
) -> Result<(), ProjectCodecError> {
    // Every refusal here names the version this writer PRODUCES, not the version a
    // given check arrived in. A caller told "version 14 data is invalid" while writing
    // a version 16 file would be looking for a bug in a format nobody wrote — a
    // mismatch the cycle lane caught.
    validate_media_library(&document.media, ProjectCodecError::InvalidV21Data)?;
    document
        .timeline
        .validate(&document.media)
        .map_err(|_| ProjectCodecError::InvalidV21Data)?;
    document
        .validate_sequences()
        .map_err(|_| ProjectCodecError::InvalidV21Data)?;
    if document
        .ai_generation
        .is_some_and(|settings| !settings.is_valid())
    {
        return Err(ProjectCodecError::InvalidV21Data);
    }
    if let Some(context) = &document.agent_context
        && context.validate().is_err()
    {
        return Err(ProjectCodecError::InvalidV21Data);
    }
    if let Some(bundle) = &document.authoring_bundle
        && bundle.validate().is_err()
    {
        return Err(ProjectCodecError::InvalidV21Data);
    }
    if document.assistant_sessions.len() > crate::portable::MAX_ASSISTANT_SESSIONS
        || document
            .assistant_sessions
            .iter()
            .any(|session| session.validate().is_err())
    {
        return Err(ProjectCodecError::InvalidV21Data);
    }
    // A project may not hold two shaders under one id, and may not hold more of them
    // than the bound. Both are checked where they are WRITTEN, not only where they are
    // read: a file this build produced must be a file this build would accept.
    if document.shaders.len() > crate::MAX_HELD_SHADERS {
        return Err(ProjectCodecError::InvalidV21Data);
    }
    let mut shader_ids = std::collections::HashSet::with_capacity(document.shaders.len());
    for shader in &document.shaders {
        if !shader_ids.insert(shader.id) {
            return Err(ProjectCodecError::InvalidV21Data);
        }
    }
    Ok(())
}

/// Encodes canonical project state as schema-22 JSON with the blob store
/// appended after the JSON line.
///
/// This is the form a `.orproj` file carries (see [`crate::project_wire`]):
/// compact JSON, no `agent_context`, no duplicate scene/animation sources, and
/// bundle blob payloads in a binary store (zlib or raw, never base64-inflated).
pub fn encode_project_bytes(document: &ProjectDocument) -> Result<Vec<u8>, ProjectCodecError> {
    validate_project_for_encode(document)?;
    let mut value = serde_json::to_value(ProjectFileV21::from_document(document)?)
        .map_err(|_| ProjectCodecError::SerializationFailure)?;
    let store = crate::project_wire::patch_value_to_v22(&mut value)?;
    let json =
        serde_json::to_string(&value).map_err(|_| ProjectCodecError::SerializationFailure)?;
    let mut bytes = Vec::with_capacity(json.len() + 1 + store.len());
    bytes.extend_from_slice(json.as_bytes());
    bytes.push(b'\n');
    bytes.extend_from_slice(&store);
    Ok(bytes)
}

/// Encodes canonical project state as readable UTF-8 JSON with a trailing newline.
///
/// The string form is the readable representation: indented, with `agent_context`
/// and the bundle kept as the document holds them (blob payloads inline as
/// `raw` or `zlib+base64`), so a caller that only holds text — tests, wire
/// fixtures, the recovery checkpoint — can carry a complete document. The file
/// writer uses [`encode_project_bytes`], the lean stored layout (compact, no
/// regenerable fields, binary blob store).
pub fn encode_project(document: &ProjectDocument) -> Result<String, ProjectCodecError> {
    validate_project_for_encode(document)?;
    let mut encoded = serde_json::to_string_pretty(&ProjectFileV21::from_document(document)?)
        .map_err(|_| ProjectCodecError::SerializationFailure)?;
    encoded.push('\n');
    Ok(encoded)
}

/// Decodes a schema-22 file and returns the pending derived-context inputs
/// (`had_agent_context`, manual notes) so the caller can restore the context
/// after resolving project-relative media against the project folder.
pub(crate) fn decode_project_bytes_deferred(
    bytes: &[u8],
) -> Result<(ProjectDocument, bool, Option<String>), ProjectCodecError> {
    if let Some((header, store)) = crate::project_wire::split_wire(bytes)
        && let Ok(mut value) = serde_json::from_str::<serde_json::Value>(header)
        && let Some(version) = value
            .get("schema_version")
            .and_then(serde_json::Value::as_u64)
    {
        if version != u64::from(CURRENT_PROJECT_SCHEMA_VERSION) {
            return Err(ProjectCodecError::UnsupportedSchemaVersion(version));
        }
        crate::project_wire::restore_blobs_from_store(&mut value, store)?;
        let (had_agent_context, manual_notes) = crate::project_wire::take_agent_notes(&mut value);
        let file: ProjectFileV21 = serde_json::from_value(value).map_err(|error| {
            ProjectCodecError::unknown_name(error, ProjectCodecError::InvalidV21Data)
        })?;
        if file.format != PROJECT_FORMAT_MARKER
            || file.schema_version != CURRENT_PROJECT_SCHEMA_VERSION
        {
            return Err(ProjectCodecError::InvalidV21Data);
        }
        let mut document = ProjectDocument::from_v21(file.project)?;
        crate::project_wire::restore_derived_bundle_state(&mut document);
        return Ok((document, had_agent_context, manual_notes));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| ProjectCodecError::InvalidJson)?;
    Ok((decode_project(text)?, false, None))
}

/// Decodes a schema-22 file (JSON header line + binary blob store).
pub fn decode_project_bytes(bytes: &[u8]) -> Result<ProjectDocument, ProjectCodecError> {
    // Split off the schema-22 blob store first: the store follows the first `\n`
    // byte (compact JSON never contains a raw newline). A legacy file is
    // multi-line JSON, so its "header" is not a complete document; the fallback
    // below decodes it as text.
    if let Some((header, store)) = crate::project_wire::split_wire(bytes)
        && let Ok(mut value) = serde_json::from_str::<serde_json::Value>(header)
        && let Some(version) = value
            .get("schema_version")
            .and_then(serde_json::Value::as_u64)
    {
        if version != u64::from(CURRENT_PROJECT_SCHEMA_VERSION) {
            return Err(ProjectCodecError::UnsupportedSchemaVersion(version));
        }
        crate::project_wire::restore_blobs_from_store(&mut value, store)?;
        let (had_agent_context, manual_notes) = crate::project_wire::take_agent_notes(&mut value);
        let file: ProjectFileV21 = serde_json::from_value(value).map_err(|error| {
            ProjectCodecError::unknown_name(error, ProjectCodecError::InvalidV21Data)
        })?;
        if file.format != PROJECT_FORMAT_MARKER
            || file.schema_version != CURRENT_PROJECT_SCHEMA_VERSION
        {
            return Err(ProjectCodecError::InvalidV21Data);
        }
        let mut document = ProjectDocument::from_v21(file.project)?;
        crate::project_wire::restore_derived_bundle_state(&mut document);
        crate::project_wire::restore_derived_context(
            &mut document,
            had_agent_context,
            manual_notes.as_deref(),
        );
        return Ok(document);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| ProjectCodecError::InvalidJson)?;
    decode_project(text)
}

/// Decodes a versioned `.orproj` JSON document into validated canonical state.
pub fn decode_project(encoded: &str) -> Result<ProjectDocument, ProjectCodecError> {
    let raw: &RawValue =
        serde_json::from_str(encoded).map_err(|_| ProjectCodecError::InvalidJson)?;
    if !raw.get().trim_start().starts_with('{') {
        return Err(ProjectCodecError::InvalidEnvelope);
    }
    let envelope: ProjectEnvelopeProbe<'_> =
        serde_json::from_str(raw.get()).map_err(|_| ProjectCodecError::InvalidEnvelope)?;
    let format: String = envelope
        .format
        .ok_or(ProjectCodecError::InvalidEnvelope)
        .and_then(|value| {
            serde_json::from_str(value.get()).map_err(|_| ProjectCodecError::InvalidEnvelope)
        })?;
    if format != PROJECT_FORMAT_MARKER {
        return Err(ProjectCodecError::WrongFormatMarker);
    }
    let schema_version: u64 = envelope
        .schema_version
        .ok_or(ProjectCodecError::InvalidSchemaVersion)
        .and_then(|value| {
            serde_json::from_str(value.get()).map_err(|_| ProjectCodecError::InvalidSchemaVersion)
        })?;
    match schema_version {
        1 => {
            let file: ProjectFileV1 =
                serde_json::from_str(encoded).map_err(|_| ProjectCodecError::InvalidV1Data)?;
            if file.format != PROJECT_FORMAT_MARKER || file.schema_version != 1 {
                return Err(ProjectCodecError::InvalidV1Data);
            }
            Ok(ProjectDocument::from_v1(file.project))
        }
        2 => {
            let file: ProjectFileV2 =
                serde_json::from_str(encoded).map_err(|_| ProjectCodecError::InvalidV2Data)?;
            if file.format != PROJECT_FORMAT_MARKER || file.schema_version != 2 {
                return Err(ProjectCodecError::InvalidV2Data);
            }
            ProjectDocument::from_v2(file.project)
        }
        3 => {
            let file: ProjectFileV3 =
                serde_json::from_str(encoded).map_err(|_| ProjectCodecError::InvalidV3Data)?;
            if file.format != PROJECT_FORMAT_MARKER || file.schema_version != 3 {
                return Err(ProjectCodecError::InvalidV3Data);
            }
            ProjectDocument::from_v3(file.project)
        }
        4 => {
            let file: ProjectFileV4 =
                serde_json::from_str(encoded).map_err(|_| ProjectCodecError::InvalidV4Data)?;
            if file.format != PROJECT_FORMAT_MARKER || file.schema_version != 4 {
                return Err(ProjectCodecError::InvalidV4Data);
            }
            ProjectDocument::from_v4(file.project)
        }
        5 => {
            let file: ProjectFileV5 =
                serde_json::from_str(encoded).map_err(|_| ProjectCodecError::InvalidV5Data)?;
            if file.format != PROJECT_FORMAT_MARKER || file.schema_version != 5 {
                return Err(ProjectCodecError::InvalidV5Data);
            }
            ProjectDocument::from_v5(file.project)
        }
        6 => {
            let file: ProjectFileV6 =
                serde_json::from_str(encoded).map_err(|_| ProjectCodecError::InvalidV6Data)?;
            if file.format != PROJECT_FORMAT_MARKER || file.schema_version != 6 {
                return Err(ProjectCodecError::InvalidV6Data);
            }
            ProjectDocument::from_v6(file.project)
        }
        7 => {
            let file: ProjectFileV7 =
                serde_json::from_str(encoded).map_err(|_| ProjectCodecError::InvalidV7Data)?;
            if file.format != PROJECT_FORMAT_MARKER || file.schema_version != 7 {
                return Err(ProjectCodecError::InvalidV7Data);
            }
            ProjectDocument::from_v7(file.project)
        }
        8 => {
            let file: ProjectFileV8 =
                serde_json::from_str(encoded).map_err(|_| ProjectCodecError::InvalidV8Data)?;
            if file.format != PROJECT_FORMAT_MARKER || file.schema_version != 8 {
                return Err(ProjectCodecError::InvalidV8Data);
            }
            ProjectDocument::from_v8(file.project)
        }
        9 => {
            let file: ProjectFileV9 =
                serde_json::from_str(encoded).map_err(|_| ProjectCodecError::InvalidV9Data)?;
            if file.format != PROJECT_FORMAT_MARKER || file.schema_version != 9 {
                return Err(ProjectCodecError::InvalidV9Data);
            }
            ProjectDocument::from_v9(file.project)
        }
        10 => {
            let file: ProjectFileV10 =
                serde_json::from_str(encoded).map_err(|_| ProjectCodecError::InvalidV10Data)?;
            if file.format != PROJECT_FORMAT_MARKER || file.schema_version != 10 {
                return Err(ProjectCodecError::InvalidV10Data);
            }
            ProjectDocument::from_v10(file.project)
        }
        11 => {
            let file: ProjectFileV11 = serde_json::from_str(encoded).map_err(|error| {
                ProjectCodecError::unknown_name(error, ProjectCodecError::InvalidV11Data)
            })?;
            if file.format != PROJECT_FORMAT_MARKER || file.schema_version != 11 {
                return Err(ProjectCodecError::InvalidV11Data);
            }
            ProjectDocument::from_v11(file.project)
        }
        12 => {
            let file: ProjectFileV12 = serde_json::from_str(encoded).map_err(|error| {
                ProjectCodecError::unknown_name(error, ProjectCodecError::InvalidV12Data)
            })?;
            if file.format != PROJECT_FORMAT_MARKER || file.schema_version != 12 {
                return Err(ProjectCodecError::InvalidV12Data);
            }
            ProjectDocument::from_v12(file.project)
        }
        13 => {
            let file: ProjectFileV13 = serde_json::from_str(encoded).map_err(|error| {
                ProjectCodecError::unknown_name(error, ProjectCodecError::InvalidV13Data)
            })?;
            if file.format != PROJECT_FORMAT_MARKER || file.schema_version != 13 {
                return Err(ProjectCodecError::InvalidV13Data);
            }
            ProjectDocument::from_v13(file.project)
        }
        14 => {
            let file: ProjectFileV14 = serde_json::from_str(encoded).map_err(|error| {
                ProjectCodecError::unknown_name(error, ProjectCodecError::InvalidV14Data)
            })?;
            if file.format != PROJECT_FORMAT_MARKER || file.schema_version != 14 {
                return Err(ProjectCodecError::InvalidV14Data);
            }
            ProjectDocument::from_v14(file.project)
        }
        15 => {
            let file: ProjectFileV15 = serde_json::from_str(encoded).map_err(|error| {
                ProjectCodecError::unknown_name(error, ProjectCodecError::InvalidV15Data)
            })?;
            if file.format != PROJECT_FORMAT_MARKER || file.schema_version != 15 {
                return Err(ProjectCodecError::InvalidV15Data);
            }
            ProjectDocument::from_v15(file.project)
        }
        16 => {
            let file: ProjectFileV16 = serde_json::from_str(encoded).map_err(|error| {
                ProjectCodecError::unknown_name(error, ProjectCodecError::InvalidV16Data)
            })?;
            if file.format != PROJECT_FORMAT_MARKER || file.schema_version != 16 {
                return Err(ProjectCodecError::InvalidV16Data);
            }
            ProjectDocument::from_v16(file.project)
        }
        17 => {
            let file: ProjectFileV17 = serde_json::from_str(encoded).map_err(|error| {
                ProjectCodecError::unknown_name(error, ProjectCodecError::InvalidV19Data)
            })?;
            if file.format != PROJECT_FORMAT_MARKER || file.schema_version != 17 {
                return Err(ProjectCodecError::InvalidV19Data);
            }
            ProjectDocument::from_v17(file.project)
        }
        18 => {
            let file: ProjectFileV18 = serde_json::from_str(encoded).map_err(|error| {
                ProjectCodecError::unknown_name(error, ProjectCodecError::InvalidV18Data)
            })?;
            if file.format != PROJECT_FORMAT_MARKER || file.schema_version != 18 {
                return Err(ProjectCodecError::InvalidV18Data);
            }
            ProjectDocument::from_v18(file.project)
        }
        19 => {
            let file: ProjectFileV19 = serde_json::from_str(encoded).map_err(|error| {
                ProjectCodecError::unknown_name(error, ProjectCodecError::InvalidV19Data)
            })?;
            if file.format != PROJECT_FORMAT_MARKER || file.schema_version != 19 {
                return Err(ProjectCodecError::InvalidV19Data);
            }
            ProjectDocument::from_v19(file.project)
        }
        20 => {
            let file: ProjectFileV20 = serde_json::from_str(encoded).map_err(|error| {
                ProjectCodecError::unknown_name(error, ProjectCodecError::InvalidV20Data)
            })?;
            if file.format != PROJECT_FORMAT_MARKER || file.schema_version != 20 {
                return Err(ProjectCodecError::InvalidV20Data);
            }
            ProjectDocument::from_v20(file.project)
        }
        21 => {
            let file: ProjectFileV21 = serde_json::from_str(encoded).map_err(|error| {
                ProjectCodecError::unknown_name(error, ProjectCodecError::InvalidV21Data)
            })?;
            if file.format != PROJECT_FORMAT_MARKER || file.schema_version != 21 {
                return Err(ProjectCodecError::InvalidV21Data);
            }
            ProjectDocument::from_v21(file.project)
        }
        22 => {
            // The inline (string) form of schema 22: slab payloads are still in
            // each blob entry. A file carrying the binary store is read by
            // `decode_project_bytes`. The encoder writes `agent_context_derived`
            // (and the authored notes) beside the project, the same wire keys
            // the binary-store path strips with `take_agent_notes`; the inline
            // path has to strip them too, or a project `create_new` just saved
            // cannot be read back (`unknown field agent_context_derived`).
            let mut value: serde_json::Value = serde_json::from_str(encoded).map_err(|error| {
                ProjectCodecError::unknown_name(error, ProjectCodecError::InvalidV21Data)
            })?;
            let (had_agent_context, manual_notes) =
                crate::project_wire::take_agent_notes(&mut value);
            let stripped =
                serde_json::to_string(&value).map_err(|_| ProjectCodecError::InvalidV21Data)?;
            let file: ProjectFileV21 = serde_json::from_str(&stripped).map_err(|error| {
                ProjectCodecError::unknown_name(error, ProjectCodecError::InvalidV21Data)
            })?;
            if file.format != PROJECT_FORMAT_MARKER || file.schema_version != 22 {
                return Err(ProjectCodecError::InvalidV21Data);
            }
            let mut document = ProjectDocument::from_v21(file.project)?;
            crate::project_wire::restore_derived_bundle_state(&mut document);
            crate::project_wire::restore_derived_context(
                &mut document,
                had_agent_context,
                manual_notes.as_deref(),
            );
            Ok(document)
        }
        _ => Err(ProjectCodecError::UnsupportedSchemaVersion(schema_version)),
    }
}

fn validate_media_library(
    media: &[MediaItem],
    invalid_data: ProjectCodecError,
) -> Result<(), ProjectCodecError> {
    let mut ids = HashSet::with_capacity(media.len());
    let mut sources = HashSet::with_capacity(media.len());
    for item in media {
        item.validate().map_err(|_| invalid_data.clone())?;
        if !ids.insert(item.id()) || !sources.insert(item.source()) {
            return Err(invalid_data);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        CURRENT_PROJECT_SCHEMA_VERSION, DurableAudioSettings, DurableClipContent,
        DurableClipSettings, DurableVisualSettings, HeldSequence, HeldShader, ProjectCodecError,
        ProjectDocument, decode_project, deserialize_v3_clips_with_limit,
        deserialize_v3_tracks_with_limits, encode_project,
    };
    use crate::{
        AudioSettings, BlendMode, ChromaKey, ClipAnimation, CompressorSettings, EchoSettings,
        EqSettings, LutReference, MAX_SHADER_NAME_BYTES, MAX_SHADER_SOURCE_BYTES, Mask, ShaderId,
        ToneCurves, VoiceEnhanceSettings,
    };

    /// A file's version identifies the build that wrote it, so it must be reported
    /// as itself.
    ///
    /// The first version of this code bumped the version but left the classification
    /// falling back to `InvalidV11Data`, so a version 12 file with a bad value was
    /// reported as "schema version 11 data is invalid". A person reading that would
    /// go looking for a version 11 build that does not exist. A lane caught it.
    #[test]
    fn a_current_version_file_never_reports_itself_as_an_older_version() {
        let encoded = encode_project(&ProjectDocument::new("Version twelve")).expect("encode");
        let value: Value = serde_json::from_str(&encoded).expect("json");
        assert_eq!(value["schema_version"], CURRENT_PROJECT_SCHEMA_VERSION);
        assert_eq!(value["schema_version"], CURRENT_PROJECT_SCHEMA_VERSION);

        // A known value opens.
        assert!(decode_project(&encoded).is_ok());

        // An unknown value is named, and the fallback for everything else is the
        // version this file actually claims.
        let unknown = encoded.replacen(
            "\"tracks\": []",
            "\"tracks\": [{\"id\": \"00000000-0000-4000-8000-000000000002\", \
             \"kind\": \"sundial\", \"clips\": [], \"state\": {\"locked\": false, \
             \"visible\": true, \"muted\": false, \"solo\": false}}]",
            1,
        );
        assert_ne!(unknown, encoded, "the fixture must actually be patched");
        match decode_project(&unknown) {
            Err(ProjectCodecError::UnknownNamedValue(detail)) => {
                assert!(detail.contains("sundial"), "{detail}");
            }
            other => panic!("a v13 file naming an unknown kind must be named: {other:?}"),
        }

        // And damage is damage, in the CURRENT version's own words, because that
        // is the version the writer above produced.
        let damaged = encoded.replacen("\"tracks\": []", "\"tracks\": [], \"extra\": 1", 1);
        assert_ne!(damaged, encoded, "the fixture must actually be patched");
        assert_eq!(
            decode_project(&damaged),
            Err(ProjectCodecError::InvalidV21Data),
            "a damaged current-version file must not be reported against an older version"
        );
    }

    /// A project naming a value this build has no variant for says which one.
    ///
    /// Both this and a corrupt file used to answer "project schema version 11 data
    /// is invalid", which is true of neither in a way a person can act on: one is
    /// fixed by opening the file in a newer build, the other is not fixed at all.
    #[test]
    fn a_project_naming_a_value_this_build_lacks_says_which_one() {
        let project = ProjectDocument::new("Unknown value");
        let encoded = encode_project(&project).expect("encode");
        // An unknown *variant* is the shape a newer writer leaves behind when a
        // closed set grows, so that is what this injects — a track of a kind this
        // build has never heard of. An unknown field would be strictness, not a
        // version skew, and the code deliberately keeps those apart.
        let injected = encoded.replacen(
            "\"tracks\": []",
            "\"tracks\": [{\"id\": \"00000000-0000-4000-8000-000000000001\", \
             \"kind\": \"hologram\", \"clips\": [], \"state\": {\"locked\": false, \
             \"visible\": true, \"muted\": false, \"solo\": false}}]",
            1,
        );
        assert_ne!(injected, encoded, "the fixture must actually be patched");
        match decode_project(&injected) {
            Err(ProjectCodecError::UnknownNamedValue(detail)) => {
                // Both halves matter, for different reasons: the name is what a
                // person can search for, and the position is what makes a 3 MB file
                // tractable. The old message carried neither.
                assert!(
                    detail.contains("hologram"),
                    "the message must name the value it did not recognise: {detail}"
                );
                assert!(
                    detail.contains("line ") && detail.contains("column "),
                    "the message must say where: {detail}"
                );
            }
            other => panic!("expected a named refusal, got {other:?}"),
        }
    }

    /// A control a newer writer added is reported as a newer writer's work.
    ///
    /// This is the property the version bump exists for. A version 13 file could
    /// only hold the controls its struct had fields for; a version 14 row holds a
    /// MAP, so a build between then and now that meets `radius_milli` on a clarity
    /// effect has two possible readings — "this file is damaged" or "this file was
    /// written by something newer than me" — and only the second one tells a person
    /// to update. The map is what makes that distinction expressible; a struct with
    /// `deny_unknown_fields` cannot make it at all.
    #[test]
    fn a_control_a_newer_writer_added_reads_as_a_newer_writer() {
        let mut project = fixed_project();
        let clip = TimelineClip::from_content_for_codec(
            ClipId::from_str("55555555-5555-4555-8555-555555555555").unwrap(),
            RationalTime::new(0, 1).unwrap(),
            RationalTime::new(4, 1).unwrap(),
            ClipContent::Text {
                text: "caption".to_owned(),
                formatting: TextFormatting::default(),
            },
            ClipSettings::Visual(VisualSettings {
                effects: vec![crate::EffectReference::Clarity {
                    amount_basis_points: 2_000,
                    radius_milli: 2_000,
                }],
                ..VisualSettings::default()
            }),
        );
        project.timeline = ProjectTimeline::from_parts_for_codec(
            vec![TimelineTrack::from_parts_for_codec(
                TrackId::from_str("33333333-3333-4333-8333-333333333333").unwrap(),
                TrackKind::Text,
                vec![clip],
            )],
            Vec::new(),
        );
        let encoded = encode_project(&project).expect("encodes");
        assert!(
            encoded.contains("\"radius_milli\": 2000"),
            "the fixture must carry the control at all: {encoded}"
        );

        // A control the kind does not accept cannot be told from a control a newer
        // build added to it — both are "a key this build has no rule for" — so the
        // honest answer names the key rather than guessing which it is. What must
        // NOT happen is the map silently swallowing it, which is why the reader
        // refuses an unknown key at all instead of ignoring it.
        let mistyped =
            encoded.replacen("\"radius_milli\": 2000", "\"sweep_milli_degrees\": 2000", 1);
        assert_ne!(mistyped, encoded);
        match decode_project(&mistyped) {
            Err(ProjectCodecError::UnknownNamedValue(detail)) => assert!(
                detail.contains("sweep_milli_degrees"),
                "the message must name the control: {detail}"
            ),
            other => panic!("an unknown control must be named, got {other:?}"),
        }

        // And a control this build has never heard of is the version-skew case
        // itself: the row is well-formed, the kind is known, and only the key is
        // new — exactly what a newer writer leaves behind when it adds one. The
        // document is patched to say `spread_milli`, a name no build has ever
        // published, rather than patched into malformedness.
        let newer = encoded.replacen(
            "\"amount_basis_points\": 2000",
            "\"amount_basis_points\": 2000, \"spread_milli\": 5",
            1,
        );
        assert_ne!(newer, encoded, "the fixture must carry the extra control");
        match decode_project(&newer) {
            Err(ProjectCodecError::UnknownNamedValue(detail)) => {
                assert!(
                    detail.contains("spread_milli"),
                    "the message must name the control it did not recognise: {detail}"
                );
            }
            other => panic!("a newer control must read as a newer writer, got {other:?}"),
        }
    }

    use crate::{
        AudioStreamMetadata, ClipContent, ClipId, ClipSettings, MAX_TIMELINE_MARKER_LABEL_BYTES,
        MAX_TIMELINE_TEXT_BYTES, MarkerId, MediaId, MediaItem, MediaMetadata, MediaSourceRef,
        MediaStreamMetadata, ProjectId, ProjectInstanceId, ProjectRevision, ProjectTimeline,
        RationalRate, RationalTime, SequenceId, TextFormatting, TimeRange, TimelineClip,
        TimelineMarker, TimelineTrack, TrackId, TrackKind, TrackState, VideoStreamMetadata,
        VisualSettings,
    };
    use serde_json::{Value, json};
    use std::{num::NonZeroU32, str::FromStr};

    const PROJECT_ID: &str = "01234567-89ab-4def-8123-456789abcdef";
    const INSTANCE_ID: &str = "fedcba98-7654-4cba-8fed-cba987654321";
    const MARKER_A: &str = "11111111-1111-4111-8111-111111111111";
    const MARKER_B: &str = "33333333-3333-4333-8333-333333333333";

    /// A shader a person wrote survives a save and a load, and the file says which
    /// version carried it.
    ///
    /// The interesting half is the negative: the document stores the SOURCE and does
    /// not judge WGSL, because the checker lives in `or_render` and this crate may not
    /// depend on it. So a source that is not a valid shader still round-trips — and a
    /// source that is empty or oversized does not, which is the one judgement this
    /// layer can make.
    #[test]
    fn a_shader_keeps_its_source_across_a_save_and_a_load() {
        let id = ShaderId::generate();
        let shader = HeldShader::new(
            id,
            "  Warm fade  ",
            "@fragment\nfn fs_main() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }\n",
        )
        .expect("a shader");
        assert_eq!(shader.name(), "Warm fade", "the name is trimmed");
        let document = ProjectDocument {
            shaders: vec![shader.clone()],
            ..fixed_project()
        };
        let encoded = encode_project(&document).expect("a project holding a shader");
        assert!(
            encoded.contains(&format!(
                r#""schema_version": {}"#,
                CURRENT_PROJECT_SCHEMA_VERSION
            )),
            "the writer must declare the current version"
        );
        assert!(encoded.contains(r#""shaders""#), "{encoded}");
        let decoded = decode_project(&encoded).expect("a project with a shader opens");
        assert_eq!(decoded.shaders(), std::slice::from_ref(&shader));
        assert_eq!(
            decoded.shader(id).map(HeldShader::source),
            Some(shader.source())
        );
        // A project with no shaders writes no key at all, so a file that never
        // authored one is the same file a version 15 build would have written apart
        // from the number.
        let plain = encode_project(&fixed_project()).expect("a plain project");
        assert!(!plain.contains(r#""shaders""#), "{plain}");
    }

    /// A source this layer can judge is refused; the rest is the renderer's call.
    #[test]
    fn a_shader_the_document_cannot_hold_is_refused_rather_than_stored() {
        let id = ShaderId::generate();
        assert!(
            HeldShader::new(id, "", "void main() {}").is_none(),
            "a blank name"
        );
        assert!(
            HeldShader::new(id, "x".repeat(MAX_SHADER_NAME_BYTES + 1), "void main() {}").is_none(),
            "an oversized name"
        );
        assert!(
            HeldShader::new(id, "Fade", "   ").is_none(),
            "a blank source"
        );
        assert!(
            HeldShader::new(id, "Fade", "x".repeat(MAX_SHADER_SOURCE_BYTES + 1)).is_none(),
            "an oversized source"
        );
        // And a source that is not WGSL IS stored: this layer does not have a shader
        // compiler and must not pretend to.
        assert!(
            HeldShader::new(id, "Fade", "this is not wgsl at all").is_some(),
            "the document stores what a person wrote"
        );
        // A file with two shaders of one id is damage, not two shaders.
        let document = ProjectDocument {
            shaders: vec![
                HeldShader::new(id, "One", "// one").expect("one"),
                HeldShader::new(id, "Two", "// two").expect("two"),
            ],
            ..fixed_project()
        };
        assert_eq!(
            encode_project(&document).expect_err("the encoder catches nothing here"),
            ProjectCodecError::InvalidV21Data
        );
    }

    fn fixed_project() -> ProjectDocument {
        ProjectDocument {
            id: ProjectId::from_str(PROJECT_ID).unwrap(),
            revision: ProjectRevision::INITIAL,
            name: "Example".to_owned(),
            media: Vec::new(),
            timeline: ProjectTimeline::default(),
            sequences: Vec::new(),
            shaders: Vec::new(),
            ai_generation: None,
            agent_context: None,
            authoring_bundle: None,
            assistant_sessions: Vec::new(),
        }
    }

    /// One catalogue asset that does have a file, so the lanes below do not have to
    /// repeat the id. Read from the catalogue itself rather than written out, so a
    /// renamed entry fails here instead of silently detaching the fixture.
    fn a_catalogued_sound_id() -> &'static str {
        crate::ASSETS
            .iter()
            .find(|entry| entry.kind == crate::AssetKind::SoundEffect && entry.source.bytes > 0)
            .expect("the catalogue ships at least one generated sound")
            .id
    }

    fn video_media_item(
        id: &str,
        uri: &str,
        container_duration: Option<RationalTime>,
        stream_duration: Option<RationalTime>,
    ) -> MediaItem {
        MediaItem::new(
            MediaId::from_str(id).unwrap(),
            MediaSourceRef::local_file(uri).unwrap(),
            MediaMetadata::from_probe(
                vec!["mov".to_owned()],
                container_duration,
                2048,
                vec![MediaStreamMetadata::Video(VideoStreamMetadata::from_probe(
                    0,
                    Some("h264".to_owned()),
                    NonZeroU32::new(1920).unwrap(),
                    NonZeroU32::new(1080).unwrap(),
                    Some("yuv420p".to_owned()),
                    Some(RationalRate::new(24, 1).unwrap()),
                    stream_duration,
                ))],
            ),
        )
        .unwrap()
    }

    fn clip_json(
        id: &str,
        media_id: &str,
        timeline_start: (i64, u32),
        source: (i64, u32),
        duration: (i64, u32),
    ) -> Value {
        json!({
            "id": id,
            "media_id": media_id,
            "timeline_start": {"numerator": timeline_start.0, "denominator": timeline_start.1},
            "source_range": {
                "start": {"numerator": source.0, "denominator": source.1},
                "duration": {"numerator": duration.0, "denominator": duration.1}
            }
        })
    }

    fn v3_value(media: Vec<Value>, timeline: Value) -> Value {
        json!({
            "format": "opencut-reinforced-project",
            "schema_version": 3,
            "project": {
                "id": PROJECT_ID,
                "revision": 7,
                "name": "Example",
                "media": media,
                "timeline": timeline
            }
        })
    }

    fn encoded_project_with_revision(revision: &str) -> String {
        format!(
            r#"{{"format":"opencut-reinforced-project","schema_version":1,"project":{{"id":"{PROJECT_ID}","revision":{revision},"name":"Example"}}}}"#
        )
    }

    #[test]
    fn new_project_has_a_valid_id_initial_revision_and_exact_name() {
        let project = ProjectDocument::new("Example");

        assert!(ProjectId::from_str(&project.id().to_string()).is_ok());
        assert_eq!(project.revision(), ProjectRevision::INITIAL);
        assert_eq!(project.name(), "Example");
    }

    #[test]
    fn project_round_trips_through_v8_json_without_changing_revision() {
        let project = ProjectDocument::new("Example");
        let encoded = encode_project(&project).unwrap();
        let decoded = decode_project(&encoded).unwrap();

        assert_eq!(decoded.id(), project.id());
        assert_eq!(decoded.revision(), project.revision());
        assert_eq!(decoded.name(), project.name());
    }

    #[test]
    fn v8_media_rate_round_trips_and_v7_media_defaults_to_identity() {
        let media_id = MediaId::from_str("22222222-2222-4222-8222-222222222222").unwrap();
        let track_id = TrackId::from_str("33333333-3333-4333-8333-333333333333").unwrap();
        let clip_id = ClipId::from_str("44444444-4444-4444-8444-444444444444").unwrap();
        let source_range = TimeRange::new(
            RationalTime::new(1, 3).unwrap(),
            RationalTime::new(3, 2).unwrap(),
        )
        .unwrap();
        let mut project = fixed_project();
        project.media.push(video_media_item(
            &media_id.to_string(),
            "file:///missing/rate.mov",
            Some(RationalTime::new(4, 1).unwrap()),
            Some(RationalTime::new(4, 1).unwrap()),
        ));
        project.timeline =
            ProjectTimeline::from_tracks_for_codec(vec![TimelineTrack::from_parts_for_codec(
                track_id,
                TrackKind::Video,
                vec![TimelineClip::from_content_for_codec(
                    clip_id,
                    RationalTime::new(2, 1).unwrap(),
                    RationalTime::new(1, 1).unwrap(),
                    ClipContent::Media {
                        media_id,
                        source_range,
                        playback_rate: RationalRate::new(3, 2).unwrap(),
                        reversed: false,
                        frozen: false,
                    },
                    ClipSettings::Visual(VisualSettings::default()),
                )],
            )]);

        let encoded = encode_project(&project).unwrap();
        let value: Value = serde_json::from_str(&encoded).unwrap();
        assert_eq!(value["schema_version"], CURRENT_PROJECT_SCHEMA_VERSION);
        assert_eq!(
            value["project"]["timeline"]["tracks"][0]["clips"][0]["content"]["playback_rate"],
            json!({"numerator": 3, "denominator": 2})
        );
        assert_eq!(decode_project(&encoded).unwrap(), project);

        let mut identity = fixed_project();
        identity.media.push(video_media_item(
            &media_id.to_string(),
            "file:///missing/rate.mov",
            Some(RationalTime::new(4, 1).unwrap()),
            Some(RationalTime::new(4, 1).unwrap()),
        ));
        identity.timeline =
            ProjectTimeline::from_tracks_for_codec(vec![TimelineTrack::from_parts_for_codec(
                track_id,
                TrackKind::Video,
                vec![TimelineClip::from_parts_for_codec(
                    clip_id,
                    media_id,
                    RationalTime::new(2, 1).unwrap(),
                    source_range,
                )],
            )]);
        let mut legacy: Value = serde_json::from_str(&encode_project(&identity).unwrap()).unwrap();
        legacy["schema_version"] = json!(7);
        legacy["project"]["timeline"]
            .as_object_mut()
            .unwrap()
            .remove("sequence_canvas");
        assert!(
            legacy["project"]["timeline"]["tracks"][0]["clips"][0]["content"]
                .get("playback_rate")
                .is_none()
        );
        let migrated = decode_project(&legacy.to_string()).unwrap();
        let clip = &migrated.timeline().tracks()[0].clips()[0];
        assert_eq!(clip.content().playback_rate(), RationalRate::ONE);
        assert_eq!(clip.timeline_duration(), source_range.duration());
        assert_eq!(
            serde_json::from_str::<Value>(&encode_project(&migrated).unwrap()).unwrap()["schema_version"],
            CURRENT_PROJECT_SCHEMA_VERSION
        );
    }

    #[test]
    fn a_shutter_round_trips_and_a_project_without_one_opens_closed() {
        let mut project = ProjectDocument::new("Shutter");
        let closed = encode_project(&project).expect("encodes");
        assert!(
            !closed.contains("shutter"),
            "a closed shutter must not be written at all: {closed}"
        );
        // A file that predates shutters therefore means exactly what it did.
        let decoded = decode_project(&closed).expect("decodes");
        assert_eq!(decoded.timeline().shutter(), crate::ShutterInterval::CLOSED);

        let half = crate::ShutterInterval::HALF;
        project.set_shutter_for_command(half, project.revision());
        let encoded = encode_project(&project).expect("encodes");
        assert!(encoded.contains("fraction_basis_points"), "{encoded}");
        let round_tripped = decode_project(&encoded).expect("decodes");
        assert_eq!(round_tripped.timeline().shutter(), half);
    }

    #[test]
    fn v6_projects_still_load_and_upgrade_only_when_encoded() {
        let project = fixed_project();
        let mut legacy: Value = serde_json::from_str(&encode_project(&project).unwrap()).unwrap();
        legacy["schema_version"] = json!(6);
        legacy["project"]["timeline"]
            .as_object_mut()
            .unwrap()
            .remove("sequence_canvas");

        let decoded = decode_project(&legacy.to_string()).unwrap();
        assert_eq!(decoded, project);
        assert_eq!(
            serde_json::from_str::<Value>(&encode_project(&decoded).unwrap()).unwrap()["schema_version"],
            CURRENT_PROJECT_SCHEMA_VERSION
        );
    }

    #[test]
    fn v8_saf_media_source_round_trips_without_opening_or_mapping_to_a_path() {
        let mut project = ProjectDocument::new("SAF source");
        let source = MediaSourceRef::android_saf_document_uri(
            "content://com.android.providers.media.documents/document/video%3A42",
        )
        .unwrap();
        project.media.push(
            MediaItem::new(
                MediaId::generate(),
                source.clone(),
                MediaMetadata::from_probe(Vec::new(), None, 0, Vec::new()),
            )
            .unwrap(),
        );

        let encoded = encode_project(&project).unwrap();
        let value: Value = serde_json::from_str(&encoded).unwrap();
        assert_eq!(value["schema_version"], CURRENT_PROJECT_SCHEMA_VERSION);
        assert_eq!(
            value["project"]["media"][0]["source"]["kind"],
            "android_saf_document_uri"
        );
        assert_eq!(decode_project(&encoded).unwrap(), project);
        assert_eq!(
            source.to_file_path(),
            Err(crate::MediaSourceUriError::NotLocalFile)
        );

        let mut v6 = value;
        v6["schema_version"] = serde_json::json!(6);
        v6["project"]["timeline"]
            .as_object_mut()
            .unwrap()
            .remove("sequence_canvas");
        assert_eq!(
            decode_project(&v6.to_string()),
            Err(ProjectCodecError::InvalidV6Data)
        );
    }

    #[test]
    fn encoding_uses_the_v8_envelope_and_a_trailing_newline() {
        let project = ProjectDocument::new("Example");
        let encoded = encode_project(&project).unwrap();
        let value: Value = serde_json::from_str(&encoded).unwrap();

        assert_eq!(
            value,
            json!({
                "format": "opencut-reinforced-project",
                "schema_version": CURRENT_PROJECT_SCHEMA_VERSION,
                "project": {
                    "id": project.id().to_string(),
                    "revision": 0,
                    "name": "Example",
                    "media": [],
                    "timeline": {
                        "tracks": [],
                        "markers": [],
                        "sequence_frame_rate": null,
                        "sequence_canvas": null
                    }
                }
            })
        );
        assert!(encoded.ends_with('\n'));
        assert_eq!(value["schema_version"], CURRENT_PROJECT_SCHEMA_VERSION);
    }

    /// A catalogue asset id survives a save and a reopen, and an imported file
    /// records none.
    ///
    /// Both halves matter. Without the round trip, a credit is a field nothing
    /// reads; without the omission, every imported file would serialise a `null`
    /// key and no older project could be rewritten byte for byte.
    #[test]
    fn a_media_item_records_the_catalogue_asset_it_came_from() {
        let mut project = fixed_project();
        let imported = video_media_item(
            "22222222-2222-4222-8222-222222222222",
            "file:///tmp/recording.mov",
            None,
            None,
        );
        let asset_id = a_catalogued_sound_id();
        let catalogued = MediaItem::new(
            MediaId::generate(),
            MediaSourceRef::local_file("file:///tmp/or-sfx-tick.wav").unwrap(),
            MediaMetadata::from_probe(vec!["wav".to_owned()], None, 5_804, Vec::new()),
        )
        .unwrap()
        .with_asset_id(asset_id)
        .unwrap();
        project.media.push(imported.clone());
        project.media.push(catalogued.clone());

        let encoded = encode_project(&project).unwrap();
        let value: Value = serde_json::from_str(&encoded).unwrap();
        assert_eq!(
            value["project"]["media"][0].get("asset_id"),
            None,
            "an imported file records no catalogue asset"
        );
        assert_eq!(value["project"]["media"][1]["asset_id"], json!(asset_id));

        let decoded = decode_project(&encoded).unwrap();
        assert_eq!(decoded.media_items()[0], imported);
        assert_eq!(decoded.media_items()[0].asset_id(), None);
        assert_eq!(decoded.media_items()[1], catalogued);
        assert_eq!(decoded.media_items()[1].asset_id(), Some(asset_id));
    }

    /// The catalogue is the authority for which ids may be recorded.
    ///
    /// A project naming an asset this build does not ship, or a template that has
    /// no file, is refused when the file is read rather than carried as a credit
    /// nobody can look up.
    #[test]
    fn a_media_item_refuses_a_catalogue_id_no_build_can_look_up() {
        let base = MediaItem::new(
            MediaId::generate(),
            MediaSourceRef::local_file("file:///tmp/or-sfx-tick.wav").unwrap(),
            MediaMetadata::from_probe(vec!["wav".to_owned()], None, 5_804, Vec::new()),
        )
        .unwrap();

        assert_eq!(
            base.clone()
                .with_asset_id("or-sfx-nonexistent")
                .unwrap_err(),
            crate::MediaMetadataValidationError::UnknownAsset
        );
        assert_eq!(
            base.clone()
                .with_asset_id("or-template-lower-third")
                .unwrap_err(),
            crate::MediaMetadataValidationError::AssetHasNoFile,
            "a template is a recipe, not bytes this item could be"
        );
        assert_eq!(
            base.clone().with_asset_id("").unwrap_err(),
            crate::MediaMetadataValidationError::InvalidAsset
        );
        assert!(base.with_asset_id(a_catalogued_sound_id()).is_ok());

        // And the same refusal happens on the way in, from a hand-edited file.
        let mut project = fixed_project();
        project.media.push(
            MediaItem::new(
                MediaId::generate(),
                MediaSourceRef::local_file("file:///tmp/or-sfx-tick.wav").unwrap(),
                MediaMetadata::from_probe(vec!["wav".to_owned()], None, 5_804, Vec::new()),
            )
            .unwrap(),
        );
        let encoded = encode_project(&project).unwrap();
        let patched = encoded.replacen(
            "\"source\": {",
            "\"asset_id\": \"or-sfx-not-a-thing\", \"source\": {",
            1,
        );
        assert_ne!(patched, encoded, "the fixture must actually be patched");
        assert_eq!(
            decode_project(&patched),
            Err(ProjectCodecError::InvalidV21Data)
        );
    }

    /// A version 12 file opens as the current version and still rewrites as it.
    #[test]
    fn a_version_twelve_file_opens_and_rewrites_as_version_thirteen() {
        let mut project = fixed_project();
        project.media.push(video_media_item(
            "22222222-2222-4222-8222-222222222222",
            "file:///tmp/recording.mov",
            None,
            None,
        ));
        let encoded = encode_project(&project).unwrap();
        let mut older: Value = serde_json::from_str(&encoded).unwrap();
        older["schema_version"] = json!(12);

        let opened = decode_project(&older.to_string()).unwrap();
        assert_eq!(opened.media_items()[0].asset_id(), None);
        let rewritten: Value = serde_json::from_str(&encode_project(&opened).unwrap()).unwrap();
        assert_eq!(rewritten["schema_version"], CURRENT_PROJECT_SCHEMA_VERSION);
    }

    #[test]
    fn encoding_is_deterministic_for_the_same_document() {
        let project = ProjectDocument::new("Example");

        assert_eq!(
            encode_project(&project).unwrap(),
            encode_project(&project).unwrap()
        );
    }

    #[test]
    fn unicode_name_is_preserved_exactly_without_trimming_or_normalization() {
        let name = "  Tiếng Việt – cà phê 🎬  ";
        let project = ProjectDocument::new(name);
        let decoded = decode_project(&encode_project(&project).unwrap()).unwrap();

        assert_eq!(decoded.name(), name);
    }

    #[test]
    fn wrong_format_marker_is_rejected() {
        let input = encoded_project_with_revision("0")
            .replace("opencut-reinforced-project", "another-format");

        assert_eq!(
            decode_project(&input),
            Err(ProjectCodecError::WrongFormatMarker)
        );
    }

    #[test]
    fn a_version_9_envelope_is_read_and_rewritten_as_the_current_version() {
        // A version 9 file is what the previous build wrote, and its audio
        // settings carry no reduction field. The envelope must still open, and
        // the next save must name version 10 so an older build refuses the file
        // as an unsupported version instead of failing on an unknown field.
        let project = fixed_project();
        let mut legacy: Value = serde_json::from_str(&encode_project(&project).unwrap()).unwrap();
        legacy["schema_version"] = json!(9);

        let decoded = decode_project(&legacy.to_string()).unwrap();
        assert_eq!(decoded, project);
        let rewritten: Value = serde_json::from_str(&encode_project(&decoded).unwrap()).unwrap();
        assert_eq!(rewritten["schema_version"], CURRENT_PROJECT_SCHEMA_VERSION);
    }

    #[test]
    fn unsupported_schema_version_is_rejected() {
        let input = encoded_project_with_revision("0")
            .replace("\"schema_version\":1", "\"schema_version\":999");

        assert_eq!(
            decode_project(&input),
            Err(ProjectCodecError::UnsupportedSchemaVersion(999))
        );
    }

    #[test]
    fn a_version_18_scene_project_opens_and_rewrites_as_current_version() {
        let scene = crate::sunset_drive_preset().to_json();
        let media = MediaItem::scene3d(
            MediaId::from_str("55555555-5555-4555-8555-555555555555").unwrap(),
            scene.clone(),
        )
        .expect("scene media");
        let document = ProjectDocument {
            media: vec![media],
            ..fixed_project()
        };
        let encoded = encode_project(&document).expect("encodes as the current version");
        let mut value: Value = serde_json::from_str(&encoded).unwrap();
        assert_eq!(value["schema_version"], CURRENT_PROJECT_SCHEMA_VERSION);
        value["schema_version"] = json!(18);
        let decoded = decode_project(&value.to_string()).expect("a version 18 scene project opens");
        assert_eq!(decoded.media_items().len(), 1);
        assert_eq!(
            decoded.media_items()[0].source().scene_document(),
            Some(scene.as_str())
        );
        let rewritten: Value =
            serde_json::from_str(&encode_project(&decoded).expect("rewrites")).unwrap();
        assert_eq!(rewritten["schema_version"], CURRENT_PROJECT_SCHEMA_VERSION);
    }

    #[test]
    fn a_newer_file_is_refused_as_newer_rather_than_damaged() {
        let newer = u64::from(CURRENT_PROJECT_SCHEMA_VERSION) + 1;
        let input = encoded_project_with_revision("0").replace(
            "\"schema_version\":1",
            &format!("\"schema_version\":{newer}"),
        );

        assert_eq!(
            decode_project(&input),
            Err(ProjectCodecError::UnsupportedSchemaVersion(newer))
        );
    }

    #[test]
    fn v1_migration_preserves_identity_revision_and_name_then_encodes_v8() {
        let migrated = decode_project(&encoded_project_with_revision("7")).unwrap();
        assert_eq!(migrated.id().to_string(), PROJECT_ID);
        assert_eq!(migrated.revision(), ProjectRevision::new(7));
        assert_eq!(migrated.name(), "Example");
        assert!(migrated.media_items().is_empty());
        assert!(migrated.timeline().tracks().is_empty());
        assert!(migrated.timeline().markers().is_empty());

        let encoded = encode_project(&migrated).unwrap();
        let value: Value = serde_json::from_str(&encoded).unwrap();
        assert_eq!(value["schema_version"], CURRENT_PROJECT_SCHEMA_VERSION);
        assert_eq!(
            value["project"]["timeline"]["sequence_frame_rate"],
            Value::Null
        );
        assert_eq!(value["project"]["revision"], 7);
    }

    #[test]
    fn v2_migration_preserves_project_and_media_then_encodes_v8() {
        let media_json = v2_item_json(
            "22222222-2222-4222-8222-222222222222",
            "file:///offline/legacy.mov",
        );
        let migrated = decode_project(&v2_json(&media_json, "")).unwrap();
        let expected_media = MediaItem::new(
            MediaId::from_str("22222222-2222-4222-8222-222222222222").unwrap(),
            MediaSourceRef::local_file("file:///offline/legacy.mov").unwrap(),
            MediaMetadata::from_probe(Vec::new(), None, 0, Vec::new()),
        )
        .unwrap();

        assert_eq!(migrated.id().to_string(), PROJECT_ID);
        assert_eq!(migrated.revision(), ProjectRevision::new(7));
        assert_eq!(migrated.name(), "Example");
        assert_eq!(migrated.media_items(), &[expected_media]);
        assert!(migrated.timeline().tracks().is_empty());
        assert!(migrated.timeline().markers().is_empty());
        let encoded: Value = serde_json::from_str(&encode_project(&migrated).unwrap()).unwrap();
        assert_eq!(encoded["schema_version"], CURRENT_PROJECT_SCHEMA_VERSION);
        assert_eq!(
            encoded["project"]["timeline"]["sequence_frame_rate"],
            Value::Null
        );
        assert_eq!(encoded["project"]["revision"], 7);
    }

    #[test]
    fn v4_migration_preserves_markers_revision_and_unset_sequence_rate() {
        let legacy = json!({
            "format": "opencut-reinforced-project",
            "schema_version": 4,
            "project": {
                "id": PROJECT_ID,
                "revision": 19,
                "name": "Legacy v4",
                "media": [],
                "timeline": { "tracks": [], "markers": [] }
            }
        });
        let migrated = decode_project(&legacy.to_string()).unwrap();
        assert_eq!(migrated.revision(), ProjectRevision::new(19));
        assert_eq!(migrated.timeline().sequence_frame_rate(), None);

        let encoded: Value = serde_json::from_str(&encode_project(&migrated).unwrap()).unwrap();
        assert_eq!(encoded["schema_version"], CURRENT_PROJECT_SCHEMA_VERSION);
        assert_eq!(encoded["project"]["revision"], 19);
        assert_eq!(
            encoded["project"]["timeline"]["sequence_frame_rate"],
            Value::Null
        );
    }

    #[test]
    fn v5_sequence_rate_field_is_required_nullable_exact_and_strict() {
        let encoded = encode_project(&fixed_project()).unwrap();
        let mut base: Value = serde_json::from_str(&encoded).unwrap();
        base["schema_version"] = json!(5);
        base["project"]["timeline"]
            .as_object_mut()
            .unwrap()
            .remove("sequence_canvas");
        base["project"]["timeline"]
            .as_object_mut()
            .unwrap()
            .remove("sequence_frame_rate");
        assert_eq!(
            decode_project(&base.to_string()),
            Err(ProjectCodecError::InvalidV5Data)
        );

        let mut base: Value = serde_json::from_str(&encoded).unwrap();
        base["schema_version"] = json!(5);
        base["project"]["timeline"]
            .as_object_mut()
            .unwrap()
            .remove("sequence_canvas");
        for invalid in [
            json!({"numerator": 0, "denominator": 1}),
            json!({"numerator": 24, "denominator": 0}),
            json!({"numerator": 24, "denominator": 1, "extra": true}),
        ] {
            base["project"]["timeline"]["sequence_frame_rate"] = invalid;
            assert_eq!(
                decode_project(&base.to_string()),
                Err(ProjectCodecError::InvalidV5Data)
            );
        }
        base["project"]["timeline"]["sequence_frame_rate"] = Value::Null;
        assert_eq!(
            decode_project(&base.to_string())
                .unwrap()
                .timeline()
                .sequence_frame_rate(),
            None
        );
    }

    #[test]
    fn v5_media_clips_migrate_with_exact_duration_identity_and_default_track_state() {
        let mut project = fixed_project();
        let media = video_media_item(
            "22222222-2222-4222-8222-222222222222",
            "file:///missing/v5-video.mov",
            Some(RationalTime::new(30, 1).unwrap()),
            Some(RationalTime::new(30, 1).unwrap()),
        );
        let media_id = media.id();
        project.media = vec![media];
        let clip_id = ClipId::from_str("44444444-4444-4444-8444-444444444444").unwrap();
        let source_range = TimeRange::new(
            RationalTime::new(1, 7).unwrap(),
            RationalTime::new(5, 7).unwrap(),
        )
        .unwrap();
        project.timeline = ProjectTimeline::from_parts_with_sequence_rate_for_codec(
            vec![TimelineTrack::from_parts_for_codec(
                TrackId::from_str("33333333-3333-4333-8333-333333333333").unwrap(),
                TrackKind::Video,
                vec![TimelineClip::from_media_for_codec(
                    clip_id,
                    TrackKind::Video,
                    media_id,
                    RationalTime::new(2, 3).unwrap(),
                    source_range,
                )],
            )],
            vec![],
            Some(RationalRate::new(24, 1).unwrap()),
        );
        let mut legacy: Value = serde_json::from_str(&encode_project(&project).unwrap()).unwrap();
        legacy["schema_version"] = json!(5);
        legacy["project"]["timeline"]
            .as_object_mut()
            .unwrap()
            .remove("sequence_canvas");
        let track = &mut legacy["project"]["timeline"]["tracks"][0];
        let track_id = track["id"].clone();
        let kind = track["kind"].clone();
        let clips = track["clips"]
            .as_array()
            .unwrap()
            .iter()
            .map(|clip| {
                json!({
                    "id": clip["id"],
                    "media_id": clip["content"]["media_id"],
                    "timeline_start": clip["timeline_start"],
                    "source_range": clip["content"]["source_range"],
                })
            })
            .collect::<Vec<_>>();
        *track = json!({"id": track_id, "kind": kind, "clips": clips});

        let migrated = decode_project(&legacy.to_string()).unwrap();
        assert_eq!(migrated.id(), project.id());
        assert_eq!(migrated.revision(), project.revision());
        assert_eq!(migrated.media_items()[0].id(), media_id);
        let track = &migrated.timeline().tracks()[0];
        let clip = &track.clips()[0];
        assert_eq!(track.state(), &TrackState::DEFAULT);
        assert_eq!(clip.id(), clip_id);
        assert_eq!(clip.timeline_start(), RationalTime::new(2, 3).unwrap());
        assert_eq!(clip.timeline_duration(), source_range.duration());
        assert_eq!(clip.media_id(), Some(media_id));
        assert_eq!(clip.source_range(), Some(source_range));
    }

    #[test]
    fn v6_text_model_round_trips_and_rejects_open_or_out_of_bounds_values() {
        let mut project = fixed_project();
        let track_id = TrackId::from_str("33333333-3333-4333-8333-333333333333").unwrap();
        let clip_id = ClipId::from_str("44444444-4444-4444-8444-444444444444").unwrap();
        let timeline_start = RationalTime::new(3003, 1001).unwrap();
        let timeline_duration = RationalTime::new(250, 1001).unwrap();
        let state = TrackState::new(true, false, false, true);
        let text = ClipContent::Text {
            text: "Typed title 🎬".to_owned(),
            formatting: TextFormatting::default(),
        };
        project.timeline = ProjectTimeline::from_parts_with_sequence_rate_for_codec(
            vec![TimelineTrack::from_parts_with_state_for_codec(
                track_id,
                TrackKind::Text,
                state,
                vec![TimelineClip::from_content_for_codec(
                    clip_id,
                    timeline_start,
                    timeline_duration,
                    text.clone(),
                    ClipSettings::Visual(VisualSettings::default()),
                )],
            )],
            vec![],
            Some(RationalRate::new(30_000, 1_001).unwrap()),
        );

        let encoded = encode_project(&project).unwrap();
        let value: Value = serde_json::from_str(&encoded).unwrap();
        assert_eq!(value["schema_version"], CURRENT_PROJECT_SCHEMA_VERSION);
        assert_eq!(
            value["project"]["timeline"]["tracks"][0]["state"]["locked"],
            true
        );
        assert_eq!(
            value["project"]["timeline"]["tracks"][0]["clips"][0]["content"]["type"],
            "text"
        );
        assert_eq!(decode_project(&encoded).unwrap(), project,);

        let mut invalid = value.clone();
        invalid["project"]["timeline"]["tracks"][0]["kind"] = json!("motion");
        // Refused, and refused with the name and the position: an unknown *variant*
        // is the shape a newer writer leaves behind, so the message has to be one a
        // person can act on. The claim that matters is "refused"; the message is
        // asserted alongside it so a later change cannot quietly make it opaque again.
        match decode_project(&invalid.to_string()) {
            Err(ProjectCodecError::UnknownNamedValue(detail)) => {
                assert!(detail.contains("motion"), "{detail}");
            }
            other => panic!("an unknown track kind must be named: {other:?}"),
        }

        let mut invalid = value.clone();
        invalid["project"]["timeline"]["tracks"][0]["clips"][0]["content"]["type"] = json!("html");
        match decode_project(&invalid.to_string()) {
            Err(ProjectCodecError::UnknownNamedValue(detail)) => {
                assert!(detail.contains("html"), "{detail}");
            }
            other => panic!("an unknown clip content type must be named: {other:?}"),
        }

        let mut invalid = value.clone();
        invalid["project"]["timeline"]["tracks"][0]["clips"][0]["content"]["formatting"]["font"] =
            json!("host_path");
        // A font that is not one of the bundled families is exactly a newer-writer
        // value: it is a closed set, and the file says a name this build does not
        // carry. Named, not opaque.
        match decode_project(&invalid.to_string()) {
            Err(ProjectCodecError::UnknownNamedValue(detail)) => {
                assert!(detail.contains("host_path"), "{detail}");
            }
            other => panic!("an unknown font family must be named: {other:?}"),
        }

        let mut invalid = value.clone();
        invalid["project"]["timeline"]["tracks"][0]["clips"][0]["content"]["unexpected"] =
            json!(true);
        assert_eq!(
            decode_project(&invalid.to_string()),
            Err(ProjectCodecError::InvalidV21Data)
        );

        let mut invalid = value;
        invalid["project"]["timeline"]["tracks"][0]["clips"][0]["content"]["text"] =
            json!("x".repeat(MAX_TIMELINE_TEXT_BYTES + 1));
        assert_eq!(
            decode_project(&invalid.to_string()),
            Err(ProjectCodecError::InvalidV21Data)
        );
    }

    #[test]
    fn v3_migration_round_trip_preserves_video_timeline_order_ids_ranges_and_media_reuse() {
        let mut project = fixed_project();
        let media = video_media_item(
            "22222222-2222-4222-8222-222222222222",
            "file:///missing/offline-video.mov",
            Some(RationalTime::new(10, 1).unwrap()),
            Some(RationalTime::new(8, 1).unwrap()),
        );
        let media_id = media.id();
        let audio_media = MediaItem::new(
            MediaId::from_str("66666666-6666-4666-8666-666666666666").unwrap(),
            MediaSourceRef::local_file("file:///missing/offline-audio.wav").unwrap(),
            MediaMetadata::from_probe(
                vec!["wav".to_owned()],
                Some(RationalTime::new(3, 1).unwrap()),
                512,
                vec![MediaStreamMetadata::Audio(AudioStreamMetadata::from_probe(
                    0,
                    Some("pcm_s16le".to_owned()),
                    NonZeroU32::new(48_000),
                    NonZeroU32::new(2),
                    Some("stereo".to_owned()),
                    Some(RationalTime::new(3, 1).unwrap()),
                ))],
            ),
        )
        .unwrap();
        project.media = vec![media, audio_media];
        project.timeline = ProjectTimeline::from_tracks_for_codec(vec![
            TimelineTrack::from_parts_for_codec(
                TrackId::from_str("33333333-3333-4333-8333-333333333333").unwrap(),
                TrackKind::Video,
                vec![
                    TimelineClip::from_parts_for_codec(
                        crate::ClipId::from_str("44444444-4444-4444-8444-444444444444").unwrap(),
                        media_id,
                        RationalTime::ZERO,
                        TimeRange::new(RationalTime::ZERO, RationalTime::new(2, 1).unwrap())
                            .unwrap(),
                    ),
                    TimelineClip::from_parts_for_codec(
                        crate::ClipId::from_str("55555555-5555-4555-8555-555555555555").unwrap(),
                        media_id,
                        RationalTime::new(2, 1).unwrap(),
                        TimeRange::new(
                            RationalTime::new(2, 1).unwrap(),
                            RationalTime::new(2, 1).unwrap(),
                        )
                        .unwrap(),
                    ),
                ],
            ),
            TimelineTrack::from_parts_for_codec(
                TrackId::from_str("77777777-7777-4777-8777-777777777777").unwrap(),
                TrackKind::Audio,
                vec![TimelineClip::from_media_for_codec(
                    crate::ClipId::from_str("88888888-8888-4888-8888-888888888888").unwrap(),
                    TrackKind::Audio,
                    MediaId::from_str("66666666-6666-4666-8666-666666666666").unwrap(),
                    RationalTime::ZERO,
                    TimeRange::new(RationalTime::ZERO, RationalTime::new(1, 1).unwrap()).unwrap(),
                )],
            ),
        ]);

        let encoded = encode_project(&project).unwrap();
        let value: Value = serde_json::from_str(&encoded).unwrap();
        let decoded = decode_project(&encoded).unwrap();

        assert_eq!(value["schema_version"], CURRENT_PROJECT_SCHEMA_VERSION);
        assert_eq!(value["project"]["timeline"]["markers"], json!([]));
        assert_eq!(value["project"]["timeline"]["tracks"][0]["kind"], "video");
        assert_eq!(value["project"]["timeline"]["tracks"][1]["kind"], "audio");
        assert_eq!(decoded, project);
        assert_eq!(decoded.timeline().tracks().len(), 2);
        assert_eq!(decoded.timeline().tracks()[0].clips().len(), 2);
        assert_eq!(
            decoded.timeline().tracks()[0].clips()[1].media_id(),
            Some(media_id)
        );
        assert_eq!(decoded.timeline().tracks()[1].kind(), TrackKind::Audio);
    }

    #[test]
    fn v3_rejects_unknown_timeline_track_clip_and_time_fields_and_kinds() {
        let track_id = "33333333-3333-4333-8333-333333333333";
        let clip_id = "44444444-4444-4444-8444-444444444444";
        let media_id = "22222222-2222-4222-8222-222222222222";
        let cases = [
            v3_value(Vec::new(), json!({"tracks": [], "unexpected": true})),
            v3_value(
                Vec::new(),
                json!({"tracks": [{"id": track_id, "kind": "video", "clips": [], "unexpected": true}]}),
            ),
            v3_value(
                Vec::new(),
                json!({"tracks": [{"id": track_id, "kind": "video", "clips": [{"id": clip_id, "media_id": media_id, "timeline_start": {"numerator": 0, "denominator": 1}, "source_range": {"start": {"numerator": 0, "denominator": 1}, "duration": {"numerator": 1, "denominator": 1}}, "unexpected": true}]}]}),
            ),
            v3_value(
                Vec::new(),
                json!({"tracks": [{"id": track_id, "kind": "subtitle", "clips": []}]}),
            ),
            v3_value(
                Vec::new(),
                json!({"tracks": [{"id": track_id, "kind": "mixed", "clips": []}]}),
            ),
            v3_value(
                Vec::new(),
                json!({"tracks": [{"id": track_id, "kind": "video", "clips": [{"id": clip_id, "media_id": media_id, "timeline_start": {"numerator": 0, "denominator": 1, "unexpected": true}, "source_range": {"start": {"numerator": 0, "denominator": 1}, "duration": {"numerator": 1, "denominator": 1}}}]}]}),
            ),
            v3_value(
                Vec::new(),
                json!({"tracks": [{"id": track_id, "kind": "video", "clips": [{"id": clip_id, "media_id": media_id, "timeline_start": {"numerator": 0, "denominator": 1}, "source_range": {"start": {"numerator": 0, "denominator": 1}, "duration": {"numerator": 1, "denominator": 1, "unexpected": true}}}]}]}),
            ),
        ];
        for value in cases {
            assert_eq!(
                decode_project(&value.to_string()),
                Err(ProjectCodecError::InvalidV3Data)
            );
        }
    }

    #[test]
    fn v3_codec_applies_timeline_reference_range_order_and_overflow_validation() {
        let media = video_media_item(
            "22222222-2222-4222-8222-222222222222",
            "file:///missing/offline-video.mov",
            Some(RationalTime::new(10, 1).unwrap()),
            Some(RationalTime::new(8, 1).unwrap()),
        );
        let media_value = serde_json::to_value(&media).unwrap();
        let track_id = "33333333-3333-4333-8333-333333333333";
        let clip_id = "44444444-4444-4444-8444-444444444444";
        let media_id = "22222222-2222-4222-8222-222222222222";
        let valid_clip = clip_json(clip_id, media_id, (0, 1), (0, 1), (1, 1));
        let make_value = |clips: Vec<Value>, kind: &str| {
            v3_value(
                vec![media_value.clone()],
                json!({"tracks": [{"id": track_id, "kind": kind, "clips": clips}]}),
            )
        };
        let mut unknown_media = valid_clip.clone();
        unknown_media["media_id"] = json!("66666666-6666-4666-8666-666666666666");
        let mut negative_timeline = valid_clip.clone();
        negative_timeline["timeline_start"]["numerator"] = json!(-1);
        let mut negative_source = valid_clip.clone();
        negative_source["source_range"]["start"]["numerator"] = json!(-1);
        let mut zero_duration = valid_clip.clone();
        zero_duration["source_range"]["duration"]["numerator"] = json!(0);
        let mut past_stream_end = valid_clip.clone();
        past_stream_end["source_range"]["start"]["numerator"] = json!(7);
        past_stream_end["source_range"]["duration"]["numerator"] = json!(2);
        let mut timeline_overflow = valid_clip.clone();
        timeline_overflow["timeline_start"]["numerator"] = json!(i64::MAX);
        let mut source_overflow = valid_clip.clone();
        source_overflow["source_range"]["start"]["numerator"] = json!(i64::MAX);
        let out_of_order = vec![
            clip_json(
                "55555555-5555-4555-8555-555555555555",
                media_id,
                (2, 1),
                (0, 1),
                (1, 1),
            ),
            clip_json(
                "66666666-6666-4666-8666-666666666666",
                media_id,
                (0, 1),
                (1, 1),
                (1, 1),
            ),
        ];
        let duplicate_track = v3_value(
            vec![media_value.clone()],
            json!({"tracks": [
                {"id": track_id, "kind": "video", "clips": []},
                {"id": track_id, "kind": "video", "clips": []}
            ]}),
        );
        let duplicate_clip_same_track = make_value(
            vec![
                valid_clip.clone(),
                clip_json(clip_id, media_id, (1, 1), (1, 1), (1, 1)),
            ],
            "video",
        );
        let duplicate_clip_across_tracks = v3_value(
            vec![media_value.clone()],
            json!({"tracks": [
                {"id": track_id, "kind": "video", "clips": [valid_clip.clone()]},
                {"id": "77777777-7777-4777-8777-777777777777", "kind": "video", "clips": [
                    clip_json(clip_id, media_id, (4, 1), (1, 1), (1, 1))
                ]}
            ]}),
        );
        let cases = [
            make_value(vec![unknown_media], "video"),
            make_value(vec![valid_clip.clone()], "audio"),
            make_value(vec![negative_timeline], "video"),
            make_value(vec![negative_source], "video"),
            make_value(vec![zero_duration], "video"),
            make_value(vec![past_stream_end], "video"),
            make_value(vec![timeline_overflow], "video"),
            make_value(vec![source_overflow], "video"),
            make_value(out_of_order, "video"),
            duplicate_track,
            duplicate_clip_same_track,
            duplicate_clip_across_tracks,
        ];
        for value in cases {
            assert_eq!(
                decode_project(&value.to_string()),
                Err(ProjectCodecError::InvalidV3Data)
            );
        }

        let exact_end = clip_json(clip_id, media_id, (0, 1), (7, 1), (1, 1));
        assert!(decode_project(&make_value(vec![exact_end], "video").to_string()).is_ok());
    }

    #[test]
    fn bounded_timeline_track_deserialization_checks_track_and_total_clip_limits() {
        let clip_a = clip_json(
            "44444444-4444-4444-8444-444444444444",
            "22222222-2222-4222-8222-222222222222",
            (0, 1),
            (0, 1),
            (1, 1),
        );
        let clip_b = clip_json(
            "55555555-5555-4555-8555-555555555555",
            "22222222-2222-4222-8222-222222222222",
            (1, 1),
            (1, 1),
            (1, 1),
        );
        let clips = json!([clip_a, clip_b]);
        let tracks = json!([
            {"id": "33333333-3333-4333-8333-333333333333", "kind": "video", "clips": [clips[0].clone()]},
            {"id": "66666666-6666-4666-8666-666666666666", "kind": "video", "clips": [clips[1].clone()]}
        ])
        .to_string();
        let mut deserializer = serde_json::Deserializer::from_str(&tracks);
        assert!(deserialize_v3_tracks_with_limits(&mut deserializer, 2, 2).is_ok());
        let mut deserializer = serde_json::Deserializer::from_str(&tracks);
        assert!(deserialize_v3_tracks_with_limits(&mut deserializer, 1, 2).is_err());
        let mut deserializer = serde_json::Deserializer::from_str(&tracks);
        assert!(deserialize_v3_tracks_with_limits(&mut deserializer, 2, 1).is_err());

        let clips = clips.to_string();
        let mut deserializer = serde_json::Deserializer::from_str(&clips);
        assert!(deserialize_v3_clips_with_limit(&mut deserializer, 2).is_ok());
        let mut deserializer = serde_json::Deserializer::from_str(&clips);
        assert!(deserialize_v3_clips_with_limit(&mut deserializer, 1).is_err());
    }

    #[test]
    fn v3_round_trip_preserves_media_identity_metadata_and_insertion_order() {
        let mut project = fixed_project();
        let first = test_media_item(
            "22222222-2222-4222-8222-222222222222",
            "file:///tmp/a%20clip.mkv",
        );
        let second = test_media_item("33333333-3333-4333-8333-333333333333", "file:///tmp/b.mkv");
        project.media = vec![first.clone(), second.clone()];

        let decoded = decode_project(&encode_project(&project).unwrap()).unwrap();
        assert_eq!(decoded, project);
        assert_eq!(decoded.media_items(), &[first, second]);
    }

    #[test]
    fn v5_round_trip_persists_markers_and_explicit_sequence_rate_exactly() {
        let mut project = fixed_project();
        project.timeline = ProjectTimeline::from_parts_with_sequence_rate_for_codec(
            vec![],
            vec![
                TimelineMarker::from_parts_for_codec(
                    MarkerId::from_str(MARKER_A).unwrap(),
                    RationalTime::new(2, 1).unwrap(),
                    "same label 🎬".to_owned(),
                ),
                TimelineMarker::from_parts_for_codec(
                    MarkerId::from_str(MARKER_B).unwrap(),
                    RationalTime::new(2, 1).unwrap(),
                    "same label 🎬".to_owned(),
                ),
            ],
            Some(RationalRate::new(30_000, 1_001).unwrap()),
        );
        let mut value: Value = serde_json::from_str(&encode_project(&project).unwrap()).unwrap();
        value["schema_version"] = json!(5);
        value["project"]["timeline"]
            .as_object_mut()
            .unwrap()
            .remove("sequence_canvas");
        let encoded = value.to_string();
        assert_eq!(value["schema_version"], 5);
        assert_eq!(
            value["project"]["timeline"]["sequence_frame_rate"],
            json!({"numerator": 30_000, "denominator": 1_001})
        );
        assert_eq!(value["project"]["timeline"]["markers"][0]["id"], MARKER_A);
        assert_eq!(
            value["project"]["timeline"]["markers"][1]["label"],
            "same label 🎬"
        );
        assert_eq!(decode_project(&encoded).unwrap(), project);
    }

    #[test]
    fn v8_marker_codec_is_strict_and_rejects_invalid_order_and_bounds() {
        let mut project = fixed_project();
        project.timeline = ProjectTimeline::from_parts_for_codec(
            vec![],
            vec![TimelineMarker::from_parts_for_codec(
                MarkerId::from_str(MARKER_A).unwrap(),
                RationalTime::new(2, 1).unwrap(),
                "label".to_owned(),
            )],
        );
        let encoded = encode_project(&project).unwrap();
        let base: Value = serde_json::from_str(&encoded).unwrap();
        let mut cases = Vec::new();
        let mut root_extra = base.clone();
        root_extra["unexpected"] = json!(true);
        cases.push(root_extra);
        let mut project_extra = base.clone();
        project_extra["project"]["unexpected"] = json!(true);
        cases.push(project_extra);
        let mut timeline_extra = base.clone();
        timeline_extra["project"]["timeline"]["unexpected"] = json!(true);
        cases.push(timeline_extra);
        let mut marker_extra = base.clone();
        marker_extra["project"]["timeline"]["markers"][0]["unexpected"] = json!(true);
        cases.push(marker_extra);
        let mut negative_time = base.clone();
        negative_time["project"]["timeline"]["markers"][0]["timeline_time"]["numerator"] =
            json!(-1);
        cases.push(negative_time);
        let mut blank_label = base.clone();
        blank_label["project"]["timeline"]["markers"][0]["label"] = json!("  ");
        cases.push(blank_label);
        let mut oversized_label = base.clone();
        oversized_label["project"]["timeline"]["markers"][0]["label"] =
            json!("x".repeat(MAX_TIMELINE_MARKER_LABEL_BYTES + 1));
        cases.push(oversized_label);
        for case in cases {
            assert_eq!(
                decode_project(&case.to_string()),
                Err(ProjectCodecError::InvalidV21Data)
            );
        }

        let mut out_of_order = base.clone();
        out_of_order["project"]["timeline"]["markers"] = json!([
            {"id": MARKER_B, "timeline_time": {"numerator": 2, "denominator": 1}, "label": "label"},
            {"id": MARKER_A, "timeline_time": {"numerator": 2, "denominator": 1}, "label": "label"}
        ]);
        assert_eq!(
            decode_project(&out_of_order.to_string()),
            Err(ProjectCodecError::InvalidV21Data)
        );

        let too_many = (0..=crate::MAX_TIMELINE_MARKERS)
            .map(|index| {
                json!({
                    "id": MarkerId::generate(),
                    "timeline_time": {"numerator": index, "denominator": 1},
                    "label": "bounded"
                })
            })
            .collect::<Vec<_>>();
        let mut too_many_value = base;
        too_many_value["project"]["timeline"]["markers"] = json!(too_many);
        assert_eq!(
            decode_project(&too_many_value.to_string()),
            Err(ProjectCodecError::InvalidV21Data)
        );
    }

    #[test]
    fn v2_rejects_unknown_fields_bad_ids_duplicate_ids_and_duplicate_sources() {
        let item = v2_item_json("22222222-2222-4222-8222-222222222222", "file:///tmp/a.mkv");
        let duplicate_id =
            v2_item_json("22222222-2222-4222-8222-222222222222", "file:///tmp/b.mkv");
        let duplicate_source =
            v2_item_json("33333333-3333-4333-8333-333333333333", "file:///tmp/a.mkv");
        let cases = [
            v2_json(&item, "\"unexpected\":true,"),
            v2_json(&item, "").replace(
                "\"name\":\"Example\"",
                "\"name\":\"Example\",\"unexpected\":true",
            ),
            v2_json(&item, "").replace("\"media\":[{", "\"media\":[{\"unexpected\":true,"),
            v2_json(&item, "").replace("file:///tmp/a.mkv", "https://example.com/a.mkv"),
            v2_json(&item, "").replace(
                "22222222-2222-4222-8222-222222222222",
                "00000000-0000-0000-0000-000000000000",
            ),
            v2_json(&format!("{item},{duplicate_id}"), ""),
            v2_json(&format!("{item},{duplicate_source}"), ""),
            v2_json(&item, "").replace(
                "\"uri\":\"file:///tmp/a.mkv\"",
                "\"uri\":\"file:///tmp/a.mkv\",\"unexpected\":true",
            ),
            v2_json(&item, "").replace(
                "\"format_names\":[]",
                &format!("\"format_names\":[\"{}\"]", "x".repeat(257)),
            ),
        ];
        for input in cases {
            assert_eq!(
                decode_project(&input),
                Err(ProjectCodecError::InvalidV2Data)
            );
        }
    }

    #[test]
    fn v2_rejects_oversized_uri_and_excessive_metadata_collections() {
        let oversized_uri = format!("file:///{}", "a".repeat(crate::MAX_MEDIA_SOURCE_URI_BYTES));
        let input = v2_json(
            &v2_item_json("22222222-2222-4222-8222-222222222222", &oversized_uri),
            "",
        );
        assert_eq!(
            decode_project(&input),
            Err(ProjectCodecError::InvalidV2Data)
        );

        let too_many_formats =
            serde_json::to_string(&vec!["matroska"; crate::MAX_MEDIA_FORMAT_NAMES + 1]).unwrap();
        let input = v2_json(
            &v2_item_json("22222222-2222-4222-8222-222222222222", "file:///tmp/a.mkv").replace(
                "\"format_names\":[]",
                &format!("\"format_names\":{too_many_formats}"),
            ),
            "",
        );
        assert_eq!(
            decode_project(&input),
            Err(ProjectCodecError::InvalidV2Data)
        );

        let stream = json!({
            "kind": "other",
            "metadata": { "index": 0, "codec_type": null, "codec_name": null }
        });
        let too_many_streams =
            serde_json::to_string(&vec![stream; crate::MAX_MEDIA_STREAMS + 1]).unwrap();
        let input = v2_json(
            &v2_item_json("22222222-2222-4222-8222-222222222222", "file:///tmp/a.mkv")
                .replace("\"streams\":[]", &format!("\"streams\":{too_many_streams}")),
            "",
        );
        assert_eq!(
            decode_project(&input),
            Err(ProjectCodecError::InvalidV2Data)
        );
    }

    fn test_media_item(id: &str, uri: &str) -> MediaItem {
        let id = MediaId::from_str(id).unwrap();
        let source = MediaSourceRef::local_file(uri).unwrap();
        let metadata = MediaMetadata::from_probe(
            vec!["matroska".to_owned()],
            Some(RationalTime::new(3, 2).unwrap()),
            1024,
            Vec::new(),
        );
        MediaItem::new(id, source, metadata).unwrap()
    }

    fn v2_item_json(id: &str, uri: &str) -> String {
        serde_json::to_string(&json!({
            "id": id,
            "source": { "kind": "local_file", "uri": uri },
            "metadata": { "format_names": [], "duration": null, "file_size_bytes": 0, "streams": [] }
        })).unwrap()
    }

    fn v2_json(media_items: &str, extra_root: &str) -> String {
        format!(
            r#"{{"format":"opencut-reinforced-project","schema_version":2,{extra_root}"project":{{"id":"{PROJECT_ID}","revision":7,"name":"Example","media":[{media_items}]}}}}"#
        )
    }

    #[test]
    fn missing_or_non_integer_schema_version_is_rejected() {
        for version in [None, Some("\"1\""), Some("1.0"), Some("null")] {
            let input = match version {
                Some(version) => encoded_project_with_revision("0").replace(
                    "\"schema_version\":1",
                    &format!("\"schema_version\":{version}"),
                ),
                None => encoded_project_with_revision("0").replace("\"schema_version\":1,", ""),
            };
            assert_eq!(
                decode_project(&input),
                Err(ProjectCodecError::InvalidSchemaVersion)
            );
        }
    }

    #[test]
    fn malformed_json_and_missing_document_fields_are_rejected() {
        assert_eq!(
            decode_project(r#"{"format":"opencut-reinforced-project""#),
            Err(ProjectCodecError::InvalidJson)
        );
        assert_eq!(
            decode_project("not JSON"),
            Err(ProjectCodecError::InvalidJson)
        );

        for input in [
            r#"{"format":"opencut-reinforced-project","schema_version":1}"#,
            r#"{"format":"opencut-reinforced-project","schema_version":1,"project":{}}"#,
            r#"{"format":"opencut-reinforced-project","schema_version":1,"project":{"revision":0,"name":"Example"}}"#,
            r#"{"format":"opencut-reinforced-project","schema_version":1,"project":{"id":"01234567-89ab-4def-8123-456789abcdef","name":"Example"}}"#,
            r#"{"format":"opencut-reinforced-project","schema_version":1,"project":{"id":"01234567-89ab-4def-8123-456789abcdef","revision":0}}"#,
        ] {
            assert_eq!(decode_project(input), Err(ProjectCodecError::InvalidV1Data));
        }
    }

    #[test]
    fn unknown_v1_fields_are_rejected_at_root_and_project_levels() {
        for input in [
            r#"{"format":"opencut-reinforced-project","schema_version":1,"unexpected":true,"project":{"id":"01234567-89ab-4def-8123-456789abcdef","revision":0,"name":"Example"}}"#,
            r#"{"format":"opencut-reinforced-project","schema_version":1,"project":{"id":"01234567-89ab-4def-8123-456789abcdef","revision":0,"name":"Example","unexpected":true}}"#,
            r#"{"format":"opencut-reinforced-project","schema_version":1,"project":{"id":"01234567-89ab-4def-8123-456789abcdef","revision":0,"name":"Example","project_instance_id":"01234567-89ab-4def-8123-456789abcdef"}}"#,
        ] {
            assert_eq!(decode_project(input), Err(ProjectCodecError::InvalidV1Data));
        }
    }

    #[test]
    fn invalid_project_ids_are_rejected_by_the_existing_id_invariant() {
        for id in [
            "not-a-uuid",
            "00000000-0000-0000-0000-000000000000",
            "00000000-0000-1000-8000-000000000000",
        ] {
            let input = format!(
                r#"{{"format":"opencut-reinforced-project","schema_version":1,"project":{{"id":"{id}","revision":0,"name":"Example"}}}}"#
            );
            assert_eq!(
                decode_project(&input),
                Err(ProjectCodecError::InvalidV1Data)
            );
        }
    }

    #[test]
    fn nonzero_and_maximum_revisions_round_trip_unchanged() {
        for revision in ["42", "18446744073709551615"] {
            let decoded = decode_project(&encoded_project_with_revision(revision)).unwrap();
            assert_eq!(decoded.revision().to_string(), revision);

            let encoded = encode_project(&decoded).unwrap();
            let reloaded = decode_project(&encoded).unwrap();
            assert_eq!(reloaded.revision(), decoded.revision());
        }
    }

    #[test]
    fn runtime_instance_identity_never_enters_persisted_project_json() {
        let project = fixed_project();
        let instance_id = ProjectInstanceId::from_str(INSTANCE_ID).unwrap();
        let encoded = encode_project(&project).unwrap();

        assert!(!encoded.contains(&instance_id.to_string()));
        for forbidden in ["instance", "instance_id", "project_instance_id"] {
            assert!(!encoded.contains(forbidden));
        }
    }

    #[test]
    fn decoding_returns_only_canonical_project_state() {
        let project = ProjectDocument::new("Example");
        let decoded = decode_project(&encode_project(&project).unwrap()).unwrap();
        let reencoded = encode_project(&decoded).unwrap();

        assert_eq!(decoded.id(), project.id());
        assert_eq!(decoded.revision(), ProjectRevision::INITIAL);
        assert_eq!(decoded.name(), project.name());
        assert!(!reencoded.contains("instance"));
    }
    /// The on-disk settings shape and the live one must describe the same fields.
    ///
    /// This is the lane that makes `DurableClipSettings` a contract instead of a
    /// copy. Both sides are serialised and the resulting JSON compared as a value,
    /// so it holds no matter which order either struct declares its fields — only a
    /// *different set of names or values* fails it. Renaming a live field, adding one
    /// A fork keeps the content and takes a new identity.
    ///
    /// Both halves matter. A fork that dropped its timeline would be a new
    /// project rather than a branch of this one, and a fork that kept the identity
    /// would be a second file claiming to be the same project — which the
    /// workspace manifest refuses, and which every revision check would then
    /// answer about the wrong file.
    #[test]
    fn a_fork_keeps_the_content_and_takes_a_new_identity() {
        let mut original = ProjectDocument::new("Master 16:9");
        original.timeline.insert_track_for_command(
            0,
            TimelineTrack::empty_for_command(TrackId::generate(), TrackKind::Video)
                .with_state_for_command(TrackState::default()),
        );
        let original_id = original.id();
        let original_revision = original.revision();

        let branch = original.forked_as("Master 9:16");

        assert_ne!(
            branch.id(),
            original_id,
            "a branch must not wear the parent's identity"
        );
        assert_eq!(branch.name(), "Master 9:16");
        assert_eq!(
            branch.revision(),
            ProjectRevision::INITIAL,
            "a branch's history starts with the branch, not with the parent's count"
        );
        assert_eq!(
            branch.timeline().tracks().len(),
            1,
            "a branch of a project must carry that project's content"
        );
        assert_eq!(
            branch.timeline(),
            original.timeline(),
            "the content must be identical, not merely present"
        );
        assert_eq!(
            original.revision(),
            original_revision,
            "forking must not move the parent's revision"
        );
    }
    /// Live settings with **every** optional field populated.
    ///
    /// The drift lanes need this: a comparison of default values compares two
    /// objects that both omit everything optional, so a rename or a dropped field
    /// on the mirror side is invisible. This helper is the fixture that makes the
    /// lanes able to fail at all, and it must stay exhaustive as fields are added.
    fn every_visual_field_set() -> VisualSettings {
        VisualSettings {
            animation: ClipAnimation::default(),
            blend: BlendMode::Multiply,
            mask: Some(Mask::default()),
            chroma_key: Some(ChromaKey::default()),
            background_removal: Some(crate::BackgroundRemoval {
                model_id: "u2netp".to_owned(),
                edge_shift_basis_points: -250,
                feather_basis_points: 750,
            }),
            curves: Some(ToneCurves::default()),
            wheels: Some(crate::ColourWheels::default()),
            lut: Some(LutReference {
                name: "fixture.cube".to_owned(),
                amount_basis_points: LutReference::FULL,
            }),
            effects: Vec::new(),
            bypassed: 0,
            transition_in: None,
            transition_out: None,
            audio: AudioSettings::DEFAULT,
            adjustment: true,
            ..VisualSettings::default()
        }
    }

    /// Live audio settings with every optional stage engaged.
    fn every_audio_field_set() -> AudioSettings {
        AudioSettings {
            noise_reduction_decibels: 12,
            eq: Some(EqSettings::DEFAULT),
            compressor: Some(CompressorSettings::DEFAULT),
            echo: Some(EchoSettings::DEFAULT),
            voice_enhance: Some(VoiceEnhanceSettings {
                hum_hz: 50,
                de_ess_hundredths: 40,
                de_reverb_hundredths: 30,
            }),
            ..AudioSettings::DEFAULT
        }
    }

    /// Every key either side declares is a key the other declares.
    ///
    /// Adding a field to the live type without adding it to the mirror, or
    /// changing a `skip_serializing_if` on either side, turns this red.
    #[test]
    fn the_durable_settings_mirror_still_matches_the_live_type() {
        // Eagerly populated, not left at its defaults. The lane this replaces used
        // `..VisualSettings::default()` and `AudioSettings::DEFAULT`, and every
        // optional field was therefore `None` on both sides — so renaming one in
        // the mirror changed nothing the comparison could see. Proven on
        // 2026-11-17: `#[serde(rename = "voice_enhance_v2")]` left this lane green.
        let visual = ClipSettings::Visual(every_visual_field_set());
        let audio = ClipSettings::Audio(every_audio_field_set());
        for settings in [visual, audio] {
            let durable = DurableClipSettings::from_domain(&settings);
            assert_eq!(
                serde_json::to_value(&durable).expect("mirror"),
                serde_json::to_value(&settings).expect("the live type serialises"),
                "the durable mirror drifted from the live type"
            );
            assert_eq!(
                crate::ClipSettings::from(durable),
                settings,
                "a durable row no longer converts back to the same live settings"
            );
        }
    }

    /// A clip kind this build does not have reads as a newer writer's file.
    ///
    /// This is the property the mirror exists for, and it is the one an older
    /// build depends on the day a new clip kind ships: a compound clip written by
    /// a later OR must make this build say "open it in a newer build" rather than
    /// "this project is damaged". Proven by patching a real encoded document.
    #[test]
    fn a_clip_kind_a_newer_writer_added_reads_as_a_newer_writer() {
        let clip = TimelineClip::from_content_for_codec(
            ClipId::from_str("55555555-5555-4555-8555-555555555555").unwrap(),
            RationalTime::new(0, 1).unwrap(),
            RationalTime::new(4, 1).unwrap(),
            ClipContent::Text {
                text: "a clip".to_owned(),
                formatting: TextFormatting::default(),
            },
            ClipSettings::Visual(VisualSettings::default()),
        );
        // The fields are private to this module, so the fixture is built here rather
        // than through a public constructor that would have to exist only for a test.
        let document = ProjectDocument {
            timeline: ProjectTimeline::from_parts_for_codec(
                vec![TimelineTrack::from_parts_for_codec(
                    TrackId::from_str("33333333-3333-4333-8333-333333333333").unwrap(),
                    TrackKind::Text,
                    vec![clip],
                )],
                Vec::new(),
            ),
            ..fixed_project()
        };
        let encoded = encode_project(&document).expect("encode");
        assert!(
            encoded.contains("\"type\": \"text\""),
            "the fixture must hold a text clip: {encoded}"
        );
        let newer = encoded.replacen("\"type\": \"text\"", "\"type\": \"wiretap\"", 1);
        assert_ne!(newer, encoded, "the fixture must have been patched");
        match decode_project(&newer) {
            Err(ProjectCodecError::UnknownNamedValue(detail)) => assert!(
                detail.contains("wiretap"),
                "the message must name the clip kind it did not recognise: {detail}"
            ),
            other => panic!("a newer clip kind must read as a newer writer, got {other:?}"),
        }
    }

    /// A sequence's contents survive a save and a load, and a compound clip keeps
    /// pointing at the sequence it named.
    ///
    /// The reference is the whole point of the row: a compound clip must resolve to
    /// the SAME inner timeline after a round trip, not to an equal copy that a later
    /// edit would not reach. The fixture therefore compares the inner clip ids too.
    #[test]
    fn a_compound_clip_keeps_its_sequence_across_a_save_and_a_load() {
        let sequence_id = SequenceId::from_str("77777777-7777-4777-8777-777777777777").unwrap();
        let inner_clip = TimelineClip::from_content_for_codec(
            ClipId::from_str("88888888-8888-4888-8888-888888888888").unwrap(),
            RationalTime::new(0, 1).unwrap(),
            RationalTime::new(2, 1).unwrap(),
            ClipContent::Text {
                text: "inside the sequence".to_owned(),
                formatting: TextFormatting::default(),
            },
            ClipSettings::Visual(VisualSettings::default()),
        );
        let inner = ProjectTimeline::from_parts_for_codec(
            vec![TimelineTrack::from_parts_for_codec(
                TrackId::from_str("99999999-9999-4999-8999-999999999999").unwrap(),
                TrackKind::Text,
                vec![inner_clip],
            )],
            Vec::new(),
        );
        let outer_clip = TimelineClip::from_content_for_codec(
            ClipId::from_str("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa").unwrap(),
            RationalTime::new(0, 1).unwrap(),
            RationalTime::new(2, 1).unwrap(),
            ClipContent::Compound { sequence_id },
            ClipSettings::Visual(VisualSettings::default()),
        );
        let document = ProjectDocument {
            timeline: ProjectTimeline::from_parts_for_codec(
                vec![TimelineTrack::from_parts_for_codec(
                    TrackId::from_str("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb").unwrap(),
                    TrackKind::Video,
                    vec![outer_clip],
                )],
                Vec::new(),
            ),
            sequences: vec![HeldSequence::new(sequence_id, "Shot A".to_owned(), inner)],
            ..fixed_project()
        };
        let encoded = encode_project(&document).expect("a compound clip encodes");
        assert!(
            encoded.contains("\"sequence\": \"77777777-7777-4777-8777-777777777777\""),
            "the clip must name its sequence: {encoded}"
        );
        assert!(
            encoded.contains("\"name\": \"Shot A\""),
            "the sequence must carry its name: {encoded}"
        );
        let decoded = decode_project(&encoded).expect("a compound clip decodes");
        assert_eq!(decoded.sequences().len(), 1);
        let sequence = decoded
            .sequence(sequence_id)
            .expect("the sequence resolved");
        assert_eq!(sequence.name(), "Shot A");
        let inner_clips = sequence.timeline().tracks()[0].clips();
        assert_eq!(
            inner_clips[0].id(),
            ClipId::from_str("88888888-8888-4888-8888-888888888888").unwrap(),
            "the inner clip must be the one that was saved, not an equal copy"
        );
        // The domain value must be identical, which also proves the encoder and the
        // decoder agree about the registry rather than about one direction of it.
        assert_eq!(decoded, document);
        // A document holding no sequences must not grow a key for them: that is what
        // keeps a project without nesting byte-identical to the shape before it. The
        // plain fixture is used rather than clearing the registry above, because a
        // compound clip whose sequence was removed is a dangling reference and is
        // refused — which is the NEXT lane's claim, not this one's.
        let plain = encode_project(&fixed_project()).expect("a project with no sequences encodes");
        assert!(
            !plain.contains("\"sequences\""),
            "an empty registry must be omitted: {plain}"
        );
    }

    /// A compound clip naming a sequence that is not there is refused when read.
    #[test]
    fn a_compound_clip_naming_a_missing_sequence_is_refused() {
        let document = compound_fixture();
        let encoded = encode_project(&document).expect("encode");
        let patched = encoded.replace(
            "\"sequence\": \"77777777-7777-4777-8777-777777777777\"",
            "\"sequence\": \"cccccccc-cccc-4ccc-8ccc-cccccccccccc\"",
        );
        assert_ne!(patched, encoded, "the fixture must be patched");
        assert_eq!(
            decode_project(&patched).expect_err("a dangling reference must be refused"),
            ProjectCodecError::InvalidV21Data
        );
    }

    /// A filed sequence carrying its own master is refused when the FILE is read.
    ///
    /// The allow-list stops the product from being told to set one, but a hand-written file or
    /// a build that once allowed it can still hold one, and an ignored master is the failure
    /// shape this seam keeps paying for: somebody opens the file, sees `-600`, and cannot tell
    /// whether it is applied. The validator is the door a file arrives through, so it refuses.
    #[test]
    fn a_sequence_that_states_an_output_stage_cannot_be_written() {
        let mut inner = ProjectTimeline::from_parts_for_codec(Vec::new(), Vec::new());
        inner.set_master_for_command(crate::MasterBus::from_parts(-600, None));
        let sequence = HeldSequence::new(
            SequenceId::from_str("77777777-7777-4777-8777-777777777702").expect("an id"),
            "Leveled".to_owned(),
            inner,
        );
        let mut document = fixed_project();
        document.set_sequences_for_command(vec![sequence], document.revision());
        assert!(
            document.validate_sequences().is_err(),
            "a held sequence must not state a master the flattening cannot apply"
        );
    }

    /// A sequence that names itself cannot be written, and cannot be read either.
    ///
    /// The cycle is refused at the ENCODER, which is the stronger of the two gates:
    /// no command can produce one, so no file this build writes contains one. The
    /// reader runs the same walk (`ProjectTimeline::validate_compound_references`)
    /// from `from_v15`, which is what protects a file this build did not write —
    /// and that side is proven by the dangling-reference lane, since a reference
    /// that resolves to nothing and a reference that resolves to itself are the two
    /// arms of the same walk.
    #[test]
    fn a_sequence_that_contains_itself_cannot_be_written() {
        let sequence_id = SequenceId::from_str("77777777-7777-4777-8777-777777777777").unwrap();
        let self_naming = TimelineClip::from_content_for_codec(
            ClipId::from_str("dddddddd-dddd-4ddd-8ddd-dddddddddddd").unwrap(),
            RationalTime::new(0, 1).unwrap(),
            RationalTime::new(2, 1).unwrap(),
            ClipContent::Compound { sequence_id },
            ClipSettings::Visual(VisualSettings::default()),
        );
        let inner = ProjectTimeline::from_parts_for_codec(
            vec![TimelineTrack::from_parts_for_codec(
                TrackId::from_str("99999999-9999-4999-8999-999999999999").unwrap(),
                TrackKind::Video,
                vec![self_naming],
            )],
            Vec::new(),
        );
        let outer_clip = TimelineClip::from_content_for_codec(
            ClipId::from_str("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa").unwrap(),
            RationalTime::new(0, 1).unwrap(),
            RationalTime::new(2, 1).unwrap(),
            ClipContent::Compound { sequence_id },
            ClipSettings::Visual(VisualSettings::default()),
        );
        let document = ProjectDocument {
            timeline: ProjectTimeline::from_parts_for_codec(
                vec![TimelineTrack::from_parts_for_codec(
                    TrackId::from_str("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb").unwrap(),
                    TrackKind::Video,
                    vec![outer_clip],
                )],
                Vec::new(),
            ),
            sequences: vec![HeldSequence::new(
                sequence_id,
                "Ouroboros".to_owned(),
                inner,
            )],
            ..fixed_project()
        };
        assert_eq!(
            encode_project(&document).expect_err("a cycle must be refused where it is made"),
            ProjectCodecError::InvalidV21Data
        );
        // And the guard is the READER's too, because it is the same walk: patching a
        // valid file so the outer clip names the sequence that contains it produces a
        // cycle without any encoder having agreed to it.
        let valid = encode_project(&compound_fixture()).expect("the fixture encodes");
        let patched = valid.replace(
            r#""type": "text""#,
            r#""type": "compound", "sequence": "77777777-7777-4777-8777-777777777777""#,
        );
        assert_ne!(patched, valid, "the fixture must be patched");
        assert_eq!(
            decode_project(&patched).expect_err("a cycle in a file must be refused"),
            ProjectCodecError::InvalidV21Data
        );
    }

    /// The fixture the two refusal lanes share.
    fn compound_fixture() -> ProjectDocument {
        let sequence_id = SequenceId::from_str("77777777-7777-4777-8777-777777777777").unwrap();
        let inner = ProjectTimeline::from_parts_for_codec(
            vec![TimelineTrack::from_parts_for_codec(
                TrackId::from_str("99999999-9999-4999-8999-999999999999").unwrap(),
                TrackKind::Text,
                vec![TimelineClip::from_content_for_codec(
                    ClipId::from_str("88888888-8888-4888-8888-888888888888").unwrap(),
                    RationalTime::new(0, 1).unwrap(),
                    RationalTime::new(2, 1).unwrap(),
                    ClipContent::Text {
                        text: "inside".to_owned(),
                        formatting: TextFormatting::default(),
                    },
                    ClipSettings::Visual(VisualSettings::default()),
                )],
            )],
            Vec::new(),
        );
        ProjectDocument {
            timeline: ProjectTimeline::from_parts_for_codec(
                vec![TimelineTrack::from_parts_for_codec(
                    TrackId::from_str("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb").unwrap(),
                    TrackKind::Video,
                    vec![TimelineClip::from_content_for_codec(
                        ClipId::from_str("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa").unwrap(),
                        RationalTime::new(0, 1).unwrap(),
                        RationalTime::new(2, 1).unwrap(),
                        ClipContent::Compound { sequence_id },
                        ClipSettings::Visual(VisualSettings::default()),
                    )],
                )],
                Vec::new(),
            ),
            sequences: vec![HeldSequence::new(sequence_id, "Shot A".to_owned(), inner)],
            ..fixed_project()
        }
    }

    /// The clip-content mirror still encodes what the live type encodes.
    ///
    /// One arm per variant, each with every field it carries set to a value that is
    /// NOT the default, because a comparison over defaults cannot see a rename: the
    /// settings lane learned that on 2026-11-17, when `#[serde(rename = "…_v2")]`
    /// left it green. The rate arm is the one that matters most — a non-identity
    /// rate and both boolean flags set is the shape an older build must still read.
    #[test]
    fn the_durable_content_mirror_still_matches_the_live_type() {
        let media = ClipContent::Media {
            media_id: MediaId::from_str("11111111-1111-4111-8111-111111111111").unwrap(),
            source_range: TimeRange::new(
                RationalTime::new(1, 3).unwrap(),
                RationalTime::new(9, 4).unwrap(),
            )
            .unwrap(),
            playback_rate: RationalRate::new(3, 2).unwrap(),
            reversed: true,
            frozen: true,
        };
        let text = ClipContent::Text {
            text: "a line the mirror must carry".to_owned(),
            formatting: TextFormatting::default(),
        };
        let caption = ClipContent::Caption {
            text: "a cue the mirror must carry".to_owned(),
            formatting: TextFormatting::default(),
        };
        for content in [media, text, caption] {
            let durable = DurableClipContent::from(&content);
            assert_eq!(
                serde_json::to_value(&durable).expect("mirror"),
                serde_json::to_value(&content).expect("the live type serialises"),
                "the durable content mirror drifted from the live type"
            );
            assert_eq!(
                durable.into_domain(),
                content,
                "a durable content row no longer converts back to the same live content"
            );
        }
    }

    /// Every field the mirror carries is a field the live type has, and the reverse.
    ///
    /// The value comparison above can pass while one side omits a field **and** the
    /// other omits the same field, so this checks the declared key sets directly.
    #[test]
    fn the_durable_settings_mirror_declares_every_live_key() {
        let visual = serde_json::to_value(DurableVisualSettings::from(&every_visual_field_set()))
            .expect("mirror");
        let live = serde_json::to_value(every_visual_field_set()).expect("live");
        let durable_keys: Vec<&String> = visual.as_object().unwrap().keys().collect();
        let live_keys: Vec<&String> = live.as_object().unwrap().keys().collect();
        assert_eq!(durable_keys, live_keys, "durable visual settings drifted");

        let durable = serde_json::to_value(DurableAudioSettings::from(&every_audio_field_set()))
            .expect("mirror");
        let live = serde_json::to_value(every_audio_field_set()).expect("live");
        let durable_keys: Vec<&String> = durable.as_object().unwrap().keys().collect();
        let live_keys: Vec<&String> = live.as_object().unwrap().keys().collect();
        assert_eq!(durable_keys, live_keys, "durable audio settings drifted");
    }
}

/// Buses survive the FILE, and their absence is what keeps old projects open.
///
/// A compatible addition is the hardest kind to keep: the writer can forget a field
/// and every in-memory lane still passes, because nothing compares what was written
/// with what was read. These lanes go through `encode_project`/`decode_project` and
/// compare the stages a person can hear, not a count.
#[cfg(test)]
mod audio_bus_codec_tests {
    use super::{ProjectDocument, decode_project, encode_project};
    use crate::{AudioBus, AudioBusStages, BusId, ReverbSettings, TrackKind, TrackState};

    fn bus_with_a_room(name: &str, decay_milliseconds: u16) -> AudioBus {
        AudioBus::new(
            BusId::generate(),
            name.to_owned(),
            AudioBusStages {
                reverb: Some(ReverbSettings {
                    decay_milliseconds,
                    mix_hundredths: 3_500,
                    size_hundredths: 6_000,
                    damping_hundredths: 4_500,
                }),
                ..AudioBusStages::default()
            },
            0,
            0,
        )
    }

    /// A bus written to a file comes back with the same room.
    #[test]
    fn a_bus_survives_being_written_and_read() {
        let mut document = ProjectDocument::new("Buses");
        let bus = bus_with_a_room("Voice room", 900);
        let id = bus.id();
        document.set_buses_for_command(vec![bus], document.revision());
        let encoded = encode_project(&document).expect("encode");
        let decoded = decode_project(&encoded).expect("decode");
        let buses = decoded.timeline().buses();
        assert_eq!(buses.len(), 1, "one bus was written, so one must be read");
        assert_eq!(buses[0].id(), id, "the identity is what a track points at");
        assert_eq!(buses[0].name(), "Voice room");
        let reverb = buses[0]
            .stages()
            .reverb
            .as_ref()
            .expect("the room must survive the file");
        assert_eq!(
            reverb.decay_milliseconds, 900,
            "a decay that came back as the DEFAULT is a field the writer dropped: \
             the room would sound different after a save"
        );
        assert_eq!(reverb.mix_hundredths, 3_500);
        assert_eq!(reverb.damping_hundredths, 4_500);
    }

    /// A project with no buses writes no key, so a build that predates buses opens
    /// it and a project that gains one gains it only then.
    #[test]
    fn a_project_without_buses_writes_no_buses_key_at_all() {
        let document = ProjectDocument::new("No buses");
        let encoded = encode_project(&document).expect("encode");
        let value: serde_json::Value = serde_json::from_str(&encoded).expect("json");
        let timeline = &value["project"]["timeline"];
        assert!(
            timeline.get("buses").is_none(),
            "an empty bus set must not be written, or every old project would gain \
             a key its build refuses: {timeline}"
        );
        assert!(decode_project(&encoded).is_ok());
    }

    /// A track's bus reference survives too, and a dangling one is REFUSED rather
    /// than silently dropped.
    ///
    /// Dropping it would be the quiet failure: a project whose bus was deleted by
    /// hand would open with its tracks silently back on the master, and the person
    /// would hear the difference with nothing on screen to explain it.
    #[test]
    fn a_track_pointing_at_a_bus_keeps_it_and_a_dangling_one_is_refused() {
        let mut document = ProjectDocument::new("Fed");
        let bus = bus_with_a_room("Room", 700);
        let id = bus.id();
        document.set_buses_for_command(vec![bus], document.revision());
        let track_id = crate::TrackId::generate();
        let track = crate::TimelineTrack::empty_for_command(track_id, TrackKind::Audio)
            .with_state_for_command(TrackState::DEFAULT.with_bus(Some(id)));
        let revision = document.revision();
        document.insert_timeline_track_for_command(0, track, revision);
        let encoded = encode_project(&document).expect("encode");
        let decoded = decode_project(&encoded).expect("decode");
        assert_eq!(
            decoded.timeline().bus_of(track_id),
            Some(id),
            "a track must still feed the bus it was assigned to after a save"
        );

        // Now break the reference. `replace` over the whole file would rename BOTH
        // the bus and the track that points at it, leaving a file that still agrees
        // with itself — the first draft of this lane did exactly that and passed
        // with nothing broken. So the track's reference is moved on its own, which
        // is the state a hand-edited or half-merged file really holds.
        let stale = BusId::generate();
        let mut value: serde_json::Value = serde_json::from_str(&encoded).expect("json");
        let tracks = value["project"]["timeline"]["tracks"]
            .as_array_mut()
            .expect("tracks");
        let mut moved = false;
        for track in tracks {
            if track["state"]["bus"] == serde_json::json!(id) {
                track["state"]["bus"] = serde_json::json!(stale);
                moved = true;
            }
        }
        assert!(moved, "the fixture must have a track feeding the bus");
        let broken = serde_json::to_string(&value).expect("re-encode");
        assert!(
            decode_project(&broken).is_err(),
            "a track naming a bus that is not in the file must be refused, not \
             quietly returned to the master"
        );
    }
}
